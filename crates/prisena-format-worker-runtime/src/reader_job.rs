//! Actual original Open's one-use Reader import gate. No public constructor,
//! replacement attempt, runtime, thread, pool or credentials are created here.

use std::alloc::{Layout, alloc_zeroed};
use std::ptr::NonNull;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use prisena_format_plugin_contract::grpc_wire::ReaderReadiness;
use prisena_format_plugin_contract::reader_partition::{
    FormatPartitionGrant, HostCompletionReceipt,
};

use crate::hdfs_execution::{
    HdfsAllocationLoan, HdfsExecutionError, HdfsExecutionHandle, HdfsExecutionOwner,
};
use crate::source_metadata::{Plan, SourceInfo};
use crate::source_range::PendingDescriptorLease;

pub(crate) struct ReaderJob {
    pub(crate) retirement_group: usize,
    pub(crate) plan: Option<Plan>,
    pub(crate) execution: HdfsExecutionOwner,
    pub(crate) gate: Option<Arc<ReaderGate>>,
    pub(crate) readiness: Option<ReaderReadiness>,
    pub(crate) readiness_payment: Option<HdfsAllocationLoan>,
    pub(crate) control: Option<HdfsAllocationLoan>,
}

/// Shared with the pre-Submit read-only description. Actual readiness payload
/// cloning still pays its exact requested string/buffer extents before cloning.
pub(crate) fn readiness_layout(job: &str, info: &SourceInfo) -> Result<Layout, HdfsExecutionError> {
    use prisena_format_plugin_contract::reader_open_requirements::JOB_ID_CAPACITY_BOUND;
    if job.len() > JOB_ID_CAPACITY_BOUND {
        return Err(HdfsExecutionError::Capacity);
    }
    info.validate_capacities()
        .map_err(|_| HdfsExecutionError::Capacity)?;
    let bytes = size_of::<ReaderReadiness>()
        .checked_add(job.len())
        .and_then(|n| n.checked_add(info.source_reference.len()))
        .and_then(|n| n.checked_add(info.connection_revision.len()))
        .and_then(|n| n.checked_add(info.worker_epoch.len()))
        .and_then(|n| n.checked_add(5 * 32))
        .ok_or(HdfsExecutionError::Capacity)?;
    Layout::from_size_align(bytes, align_of::<ReaderReadiness>())
        .map_err(|_| HdfsExecutionError::Capacity)
}

/// Moved only into the originally registered blocking callback.
pub(crate) struct ReaderLaunch {
    pub(crate) plan: Plan,
    pub(crate) execution: HdfsExecutionHandle,
    pub(crate) gate: Arc<ReaderGate>,
}

pub(crate) struct ReaderGate {
    state: Mutex<GateState>,
    changed: Condvar,
}
#[derive(Default)]
struct GateState {
    burned: bool,
    partition: Option<FormatPartitionGrant>,
    descriptor: Option<PendingDescriptorLease>,
    descriptor_taken: bool,
    reader_done: bool,
    completion: Option<HostCompletionReceipt>,
}
impl ReaderGate {
    pub(crate) fn new() -> Self {
        let gate = Self {
            state: Mutex::new(GateState::default()),
            changed: Condvar::new(),
        };
        // The original Open control invoice includes both platform backends.
        // A zero-duration wait initializes the actual Condvar/Mutex pair before
        // any strong gate alias is published, without a producer or new clock.
        let state = gate
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        drop(
            gate.changed
                .wait_timeout(state, Duration::ZERO)
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        );
        gate
    }
    pub(crate) fn control_layout() -> Result<Layout, HdfsExecutionError> {
        // The selected Darwin Mutex and Condvar each own platform backing;
        // reserve their complete selected requested Layouts before construction.
        let bytes = Layout::new::<Self>()
            .size()
            .checked_add(2 * size_of::<usize>())
            .and_then(|bytes| bytes.checked_add(2 * 71))
            .ok_or(HdfsExecutionError::Capacity)?;
        Layout::from_size_align(bytes, align_of::<Self>()).map_err(|_| HdfsExecutionError::Capacity)
    }
    pub(crate) fn install_partition(
        &self,
        grant: FormatPartitionGrant,
    ) -> Result<(), HdfsExecutionError> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| HdfsExecutionError::Invariant)?;
        if state.burned || state.partition.is_some() {
            return Err(HdfsExecutionError::Authority);
        }
        state.partition = Some(grant);
        drop(state);
        self.changed.notify_all();
        Ok(())
    }
    pub(crate) fn partition(&self) -> Result<FormatPartitionGrant, HdfsExecutionError> {
        self.state
            .lock()
            .map_err(|_| HdfsExecutionError::Invariant)?
            .partition
            .ok_or(HdfsExecutionError::Authority)
    }
    pub(crate) fn install_descriptor(
        &self,
        descriptor: PendingDescriptorLease,
    ) -> Result<(), HdfsExecutionError> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| HdfsExecutionError::Invariant)?;
        if state.burned
            || state.partition.is_none()
            || state.descriptor.is_some()
            || state.descriptor_taken
        {
            return Err(HdfsExecutionError::Authority);
        }
        state.descriptor = Some(descriptor);
        drop(state);
        self.changed.notify_all();
        Ok(())
    }
    pub(crate) fn take_descriptor(
        &self,
        execution: &HdfsExecutionHandle,
    ) -> Result<(PendingDescriptorLease, FormatPartitionGrant), HdfsExecutionError> {
        loop {
            execution.check_current()?;
            let mut state = self
                .state
                .lock()
                .map_err(|_| HdfsExecutionError::Invariant)?;
            if state.burned || state.descriptor_taken {
                return Err(HdfsExecutionError::Authority);
            }
            if let Some(descriptor) = state.descriptor.take() {
                state.descriptor_taken = true;
                return Ok((
                    descriptor,
                    state.partition.ok_or(HdfsExecutionError::Invariant)?,
                ));
            }
            let (state, _) = self
                .changed
                .wait_timeout(state, Duration::from_millis(25))
                .map_err(|_| HdfsExecutionError::Invariant)?;
            drop(state);
        }
    }
    pub(crate) fn reader_done(&self) -> Result<(), HdfsExecutionError> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| HdfsExecutionError::Invariant)?;
        if state.burned || !state.descriptor_taken || state.reader_done {
            return Err(HdfsExecutionError::Authority);
        }
        state.reader_done = true;
        drop(state);
        self.changed.notify_all();
        Ok(())
    }
    pub(crate) fn install_completion(
        &self,
        receipt: HostCompletionReceipt,
    ) -> Result<(), HdfsExecutionError> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| HdfsExecutionError::Invariant)?;
        if state.burned || state.partition.is_none() || state.completion.is_some() {
            return Err(HdfsExecutionError::Authority);
        }
        state.completion = Some(receipt);
        drop(state);
        self.changed.notify_all();
        Ok(())
    }
    pub(crate) fn require_completion(
        &self,
        execution: &HdfsExecutionHandle,
    ) -> Result<(), HdfsExecutionError> {
        loop {
            execution.check_host_wait()?;
            let state = self
                .state
                .lock()
                .map_err(|_| HdfsExecutionError::Invariant)?;
            if state.burned || !state.reader_done {
                return Err(HdfsExecutionError::Authority);
            }
            if let Some(receipt) = state.completion {
                return if receipt.failure.is_none() {
                    execution.accept_host_completion()
                } else {
                    Err(HdfsExecutionError::Authority)
                };
            }
            let (state, _) = self
                .changed
                .wait_timeout(state, Duration::from_millis(25))
                .map_err(|_| HdfsExecutionError::Invariant)?;
            drop(state);
        }
    }
    pub(crate) fn burn(&self) {
        if let Ok(mut state) = self.state.lock() {
            state.burned = true;
            // Close the physical right before any gate/control retirement.
            drop(state.descriptor.take());
        }
        self.changed.notify_all();
    }
}

/// Exact initialized metadata frame; its backing is destroyed before the
/// same original SourceRoot debit, independently of Job completion or ACK.
pub(crate) struct WitnessBuffer {
    pub(crate) bytes: Box<[u8]>,
    _payment: HdfsAllocationLoan,
}
impl WitnessBuffer {
    pub(crate) fn allocate(
        bytes: usize,
        execution: &HdfsExecutionHandle,
    ) -> Result<Self, HdfsExecutionError> {
        let layout = Layout::array::<u8>(bytes).map_err(|_| HdfsExecutionError::Capacity)?;
        if bytes == 0 {
            return Err(HdfsExecutionError::Capacity);
        }
        let payment = execution.reserve_witness(layout)?;
        // SAFETY: nonzero exact prepaid Layout. Null is a recoverable refusal;
        // the Box exclusively owns and deallocates this very extent.
        let pointer =
            NonNull::new(unsafe { alloc_zeroed(layout) }).ok_or(HdfsExecutionError::Capacity)?;
        let raw = std::ptr::slice_from_raw_parts_mut(pointer.as_ptr(), bytes);
        let bytes = unsafe { Box::from_raw(raw) };
        Ok(Self {
            bytes,
            _payment: payment,
        })
    }
}

pub(crate) struct ReaderWitness {
    pub(crate) info: SourceInfo,
    pub(crate) buffer: WitnessBuffer,
    pub(crate) length: u64,
    pub(crate) _control: HdfsAllocationLoan,
    pub(crate) _info_payment: Option<HdfsAllocationLoan>,
}

pub(crate) struct MetadataControl {
    pub(crate) execution: HdfsExecutionHandle,
}
impl crate::source_metadata::Control for MetadataControl {
    fn checkpoint(&mut self) -> Result<(), crate::source_metadata::ControlFailure> {
        use crate::source_metadata::ControlFailure;
        self.execution.check_current().map_err(|error| match error {
            HdfsExecutionError::Deadline => ControlFailure::Deadline,
            HdfsExecutionError::Authority => ControlFailure::Canceled,
            HdfsExecutionError::Capacity | HdfsExecutionError::Invariant => {
                ControlFailure::Accounting
            }
        })
    }
    fn record_delivered(
        &mut self,
        bytes: usize,
    ) -> Result<(), crate::source_metadata::ControlFailure> {
        self.execution
            .record_metadata(bytes)
            .map_err(|_| crate::source_metadata::ControlFailure::Accounting)
    }
}
