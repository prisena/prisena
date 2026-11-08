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
    pub(crate) gate: Option<ReaderGateRef>,
    pub(crate) native_events: Option<crate::NativeJobEventOriginal>,
    pub(crate) readiness: Option<ReaderReadiness>,
    pub(crate) readiness_payment: Option<HdfsAllocationLoan>,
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
    pub(crate) gate: ReaderGateRef,
}

/// Strong-only actual Gate owner. No Weak, raw Arc or mutable extraction can
/// escape. Every late native alias retains the SAME original control invoice.
pub(crate) struct ReaderGateRef(Option<Arc<GateStorage>>);
struct GateStorage {
    gate: ReaderGate,
    control: std::mem::ManuallyDrop<Option<HdfsAllocationLoan>>,
}
impl ReaderGateRef {
    pub(crate) fn actual_requested_layouts() -> Result<[Layout; 3], HdfsExecutionError> {
        let arc = Layout::new::<[usize; 2]>()
            .extend(Layout::new::<GateStorage>())
            .map_err(|_| HdfsExecutionError::Capacity)?
            .0
            .pad_to_align();
        if !cfg!(all(target_os = "macos", target_pointer_width = "64")) {
            return Err(HdfsExecutionError::Authority);
        }
        Ok([
            arc,
            crate::source_range::hdfs_native_mutex_layout()?,
            Layout::new::<libc::pthread_cond_t>(),
        ])
    }
    pub(crate) fn new(
        execution: &HdfsExecutionHandle,
        control: HdfsAllocationLoan,
    ) -> Result<Self, HdfsExecutionError> {
        if !control.matches_open_control(execution, ReaderGate::control_layout()?) {
            return Err(HdfsExecutionError::Authority);
        }
        #[cfg(test)]
        let observe = tests::observe_gate_constructor(
            execution.original_identity(),
            Self::actual_requested_layouts()?,
        );
        let gate = ReaderGate::new(execution)?;
        #[cfg(test)]
        let _keep_capture = &observe;
        Ok(Self(Some(Arc::new(GateStorage {
            gate,
            control: std::mem::ManuallyDrop::new(Some(control)),
        }))))
    }
}
impl Clone for ReaderGateRef {
    fn clone(&self) -> Self {
        Self(Some(self.0.as_ref().expect("live original Gate").clone()))
    }
}
impl std::ops::Deref for ReaderGateRef {
    type Target = ReaderGate;
    fn deref(&self) -> &ReaderGate {
        &self.0.as_ref().expect("live original Gate").gate
    }
}
impl Drop for ReaderGateRef {
    fn drop(&mut self) {
        let Some(storage) = self.0.take().and_then(Arc::into_inner) else {
            return;
        };
        // Actual ArcInner is physically free before either native backend and
        // before the real original control loan. No external Weak exists.
        let GateStorage { gate, control } = storage;
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(gate))).is_err() {
            let original = std::mem::ManuallyDrop::into_inner(control);
            if let Some(original) = &original {
                original.poison_account();
            }
            std::mem::forget(original);
            return;
        }
        drop(std::mem::ManuallyDrop::into_inner(control));
    }
}
pub(crate) struct ReaderGate {
    original_identity: usize,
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
    completion: Option<BoundHostCompletion>,
    completion_consumed: bool,
}
/// Private same-original receipt accepted from the existing authenticated Job
/// endpoint. Only this Gate's once-only decode can construct it. It is DATA,
/// not money/Source authority, and has no account/Scope strong back-edge.
pub(crate) struct BoundHostCompletion {
    original_identity: usize,
    receipt: HostCompletionReceipt,
}
impl BoundHostCompletion {
    pub(crate) fn is_success_for(&self, execution: &HdfsExecutionHandle) -> bool {
        self.original_identity == execution.original_identity()
            && self.receipt.failure.is_none()
            && execution
                .imported_correlation()
                .is_ok_and(|actual| actual == &self.receipt.correlation)
    }
}
impl ReaderGate {
    fn new(execution: &HdfsExecutionHandle) -> Result<Self, HdfsExecutionError> {
        execution.profile()?; // funding-only preparation cannot construct a Reading gate
        execution.check_current()?;
        if !execution.usage().has_accepted_job {
            return Err(HdfsExecutionError::Authority);
        }
        let gate = Self {
            original_identity: execution.original_identity(),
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
        Ok(gate)
    }
    pub(crate) fn control_layout() -> Result<Layout, HdfsExecutionError> {
        // Budget sum of THREE independently source-described actual requests;
        // not a claim of one synthetic allocation or two identical backends.
        let bytes = ReaderGateRef::actual_requested_layouts()?.iter().try_fold(
            0usize,
            |total, layout| {
                total
                    .checked_add(layout.size())
                    .ok_or(HdfsExecutionError::Capacity)
            },
        )?;
        Layout::from_size_align(bytes, align_of::<GateStorage>())
            .map_err(|_| HdfsExecutionError::Capacity)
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
        execution: &HdfsExecutionHandle,
        frame: &[u8],
    ) -> Result<(), HdfsExecutionError> {
        // Before copying/decoding a new receipt, select this actual original,
        // not an equal amount, Role, received digest or a different account.
        if self.original_identity != execution.original_identity() {
            return Err(HdfsExecutionError::Authority);
        }
        let partition = {
            let state = self
                .state
                .lock()
                .map_err(|_| HdfsExecutionError::Invariant)?;
            if state.burned || state.completion.is_some() || state.completion_consumed {
                return Err(HdfsExecutionError::Authority);
            }
            state.partition.ok_or(HdfsExecutionError::Authority)?
        };
        execution.validate_imported_partition(&partition)?;
        // SAME existing single decode, moved from JobRuntime's outer caller.
        // No extra encoded frame/cache/hash or receipt constructor is added.
        let receipt = HostCompletionReceipt::decode(
            frame,
            &partition,
            crate::source_range::monotonic_ns().map_err(|_| HdfsExecutionError::Invariant)?,
        )
        .map_err(|_| HdfsExecutionError::Authority)?;
        let mut state = self
            .state
            .lock()
            .map_err(|_| HdfsExecutionError::Invariant)?;
        if state.burned
            || state.partition != Some(partition)
            || state.completion.is_some()
            || state.completion_consumed
        {
            return Err(HdfsExecutionError::Authority);
        }
        state.completion = Some(BoundHostCompletion {
            original_identity: self.original_identity,
            receipt,
        });
        drop(state);
        self.changed.notify_all();
        Ok(())
    }
    pub(crate) fn require_completion(
        &self,
        execution: &HdfsExecutionHandle,
    ) -> Result<(), HdfsExecutionError> {
        if self.original_identity != execution.original_identity() {
            return Err(HdfsExecutionError::Authority);
        }
        loop {
            execution.check_host_wait()?;
            let mut state = self
                .state
                .lock()
                .map_err(|_| HdfsExecutionError::Invariant)?;
            if state.burned || !state.reader_done {
                return Err(HdfsExecutionError::Authority);
            }
            if state.completion_consumed {
                drop(state);
                // Repeated Runtime final fences validate the established phase;
                // they never consume/reissue another receipt or success token.
                return execution.check_completed_current();
            }
            if let Some(receipt) = state.completion.take() {
                state.completion_consumed = true;
                drop(state); // never Gate->Account while transferring the receipt
                return execution.accept_host_completion(receipt);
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

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::cell::Cell;
    use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
    static SERIAL: Mutex<()> = Mutex::new(());
    static GENERATION: AtomicU64 = AtomicU64::new(0);
    static POINTERS: [AtomicUsize; 3] = [const { AtomicUsize::new(0) }; 3];
    static FREED: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];
    static WATCH_ACCOUNT: AtomicUsize = AtomicUsize::new(0);
    static WATCH_BYTES: AtomicUsize = AtomicUsize::new(0);
    static WATCH_CREDIT: AtomicBool = AtomicBool::new(false);
    thread_local! {static CONSTRUCT:Cell<Option<[Layout;3]>>=const{Cell::new(None)};}
    pub(crate) struct ConstructorWatch(Option<[Layout; 3]>);
    impl Drop for ConstructorWatch {
        fn drop(&mut self) {
            CONSTRUCT.with(|target| target.set(self.0));
        }
    }
    pub(crate) fn observe_gate_constructor(
        original: usize,
        layouts: [Layout; 3],
    ) -> ConstructorWatch {
        let capture = (WATCH_ACCOUNT.load(Ordering::Acquire) == original).then_some(layouts);
        ConstructorWatch(CONSTRUCT.with(|target| target.replace(capture)))
    }
    pub(crate) fn observe_actual_allocation(pointer: *mut u8, layout: Layout) {
        if pointer.is_null() {
            return;
        }
        let _ = CONSTRUCT.try_with(|target| {
            if let Some(expected) = target.get() {
                for (index, expected) in expected.iter().enumerate() {
                    if *expected == layout {
                        let _ = POINTERS[index].compare_exchange(
                            0,
                            pointer as usize,
                            Ordering::AcqRel,
                            Ordering::Acquire,
                        );
                    }
                }
            }
        });
    }
    pub(crate) struct ActualFree {
        generation: u64,
        slots: [bool; 3],
    }
    pub(crate) fn capture_before_system_free(pointer: usize, layout: Layout) -> ActualFree {
        let generation = GENERATION.load(Ordering::Acquire);
        let active = generation != 0 && generation.is_multiple_of(2) && pointer != 0;
        let expected = ReaderGateRef::actual_requested_layouts().ok();
        let slots = std::array::from_fn(|index| {
            active
                && POINTERS[index].load(Ordering::Acquire) == pointer
                && expected.is_some_and(|expected| expected[index] == layout)
        });
        if GENERATION.load(Ordering::Acquire) != generation {
            return ActualFree {
                generation: 0,
                slots: [false; 3],
            };
        }
        ActualFree { generation, slots }
    }
    pub(crate) fn record_after_system_free(actual: ActualFree) {
        if actual.generation == 0
            || !actual.generation.is_multiple_of(2)
            || GENERATION.load(Ordering::Acquire) != actual.generation
        {
            return;
        }
        for (index, freed) in actual.slots.iter().enumerate() {
            if *freed {
                FREED[index].fetch_max(actual.generation, Ordering::AcqRel);
            }
        }
    }
    fn all_freed() -> bool {
        let generation = GENERATION.load(Ordering::Acquire);
        generation != 0
            && generation.is_multiple_of(2)
            && (0..3).all(|index| {
                POINTERS[index].load(Ordering::Acquire) != 0
                    && FREED[index].load(Ordering::Acquire) == generation
            })
    }
    fn reset() {
        WATCH_CREDIT.store(false, Ordering::Release);
        WATCH_ACCOUNT.store(0, Ordering::Release);
        WATCH_BYTES.store(0, Ordering::Release);
        GENERATION.fetch_add(1, Ordering::AcqRel);
        for index in 0..3 {
            POINTERS[index].store(0, Ordering::Release);
            FREED[index].store(0, Ordering::Release);
        }
        GENERATION.fetch_add(1, Ordering::Release);
    }
    pub(crate) fn before_original_control_credit(account: usize, bytes: usize) {
        if WATCH_CREDIT.load(Ordering::Acquire)
            && account == WATCH_ACCOUNT.load(Ordering::Acquire)
            && bytes == WATCH_BYTES.load(Ordering::Acquire)
        {
            assert!(
                all_freed(),
                "actual Gate Arc AND Mutex64/8 AND independent Condvar48/8 System.free must precede original control credit"
            );
        }
    }
    fn owner() -> crate::hdfs_execution::HdfsExecutionOwner {
        crate::hdfs_execution::HdfsExecutionOwner::import_original_open(
            crate::hdfs_execution::tests::profile(),
            &crate::hdfs_execution::tests::info(),
            "job-original",
            tokio_util::sync::CancellationToken::new(),
            tokio_util::sync::CancellationToken::new(),
        )
        .unwrap()
    }
    #[test]
    fn actual_gate_three_allocations_and_last_alias_free_before_same_original_control_credit() {
        let _serial = SERIAL.lock().unwrap();
        reset();
        let original = owner();
        let execution = original.handle();
        let before = execution.usage();
        WATCH_ACCOUNT.store(execution.original_identity(), Ordering::Release);
        let actual = ReaderGateRef::actual_requested_layouts().unwrap();
        assert_eq!(actual[1], Layout::from_size_align(64, 8).unwrap());
        assert_eq!(actual[2], Layout::from_size_align(48, 8).unwrap());
        let control = execution
            .reserve_open_control(ReaderGate::control_layout().unwrap())
            .unwrap();
        let gate = ReaderGateRef::new(&execution, control).unwrap();
        assert!(
            (0..3).all(|index| POINTERS[index].load(Ordering::Acquire) != 0),
            "exact three real System constructor allocations captured"
        );
        WATCH_ACCOUNT.store(execution.original_identity(), Ordering::Release);
        WATCH_BYTES.store(
            ReaderGate::control_layout().unwrap().size(),
            Ordering::Release,
        );
        WATCH_CREDIT.store(true, Ordering::Release);
        let late = gate.clone();
        drop(gate);
        assert!(!all_freed());
        assert!(execution.usage().open_control_bytes > before.open_control_bytes);
        drop(late);
        assert!(all_freed());
        assert_eq!(
            execution.usage().open_control_bytes,
            before.open_control_bytes
        );
        assert!(!execution.usage().fault);
        reset();
    }
    #[test]
    fn gate_foreign_same_type_or_incomplete_quote_refuses_before_any_actual_constructor() {
        let _serial = SERIAL.lock().unwrap();
        reset();
        let original = owner();
        let execution = original.handle();
        let foreign = owner();
        let foreign_handle = foreign.handle();
        let before = execution.usage();
        let foreign_before = foreign_handle.usage();
        let loan = foreign_handle
            .reserve_open_control(ReaderGate::control_layout().unwrap())
            .unwrap();
        assert!(matches!(
            ReaderGateRef::new(&execution, loan),
            Err(HdfsExecutionError::Authority)
        ));
        assert_eq!(execution.usage(), before);
        assert_eq!(
            foreign_handle.usage().open_control_bytes,
            foreign_before.open_control_bytes
        );
        let quote = ReaderGate::control_layout().unwrap();
        let smaller = Layout::from_size_align(quote.size() - 1, quote.align()).unwrap();
        let loan = execution.reserve_open_control(smaller).unwrap();
        assert!(matches!(
            ReaderGateRef::new(&execution, loan),
            Err(HdfsExecutionError::Authority)
        ));
        assert_eq!(
            execution.usage().open_control_bytes,
            before.open_control_bytes
        );
        assert!((0..3).all(|index| POINTERS[index].load(Ordering::Acquire) == 0));
        reset();
    }
    #[test]
    fn genuine_never_dispatched_fact_is_not_a_join_and_late_gate_control_is_not_refunded() {
        let _serial = SERIAL.lock().unwrap();
        reset();
        let original = owner();
        let execution = original.handle();
        let before = execution.usage();
        WATCH_ACCOUNT.store(execution.original_identity(), Ordering::Release);
        let loan = execution
            .reserve_open_control(ReaderGate::control_layout().unwrap())
            .unwrap();
        let gate = ReaderGateRef::new(&execution, loan).unwrap();
        let late = gate.clone();
        original.begin_unlaunched_retirement().unwrap();
        drop(gate);
        original.finish_unlaunched_retirement().unwrap();
        assert!(execution.usage().never_started_retired);
        assert!(!execution.usage().producer_joined);
        assert!(execution.usage().open_control_bytes > before.open_control_bytes);
        assert!(!all_freed());
        drop(late);
        assert!(all_freed());
        assert_eq!(execution.usage().open_control_bytes, 0);
        assert!(!execution.usage().fault);
        reset();
    }
}
