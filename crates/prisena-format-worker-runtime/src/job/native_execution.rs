//! The native Open's actual two existing execution roles: a fixed unit monitor
//! and the original blocking callback. The raw channel joins the monitor. No
//! ordinary scheduler queue, PreparedResult, generic execute or cleanup task is
//! involved. Source8 and the cold blocking-pool gate remain independent.
use super::*;
use crate::{
    HdfsExecutionError, HdfsExecutionHandle, NativeJobEventError, NativeJobEventOriginal,
    OwnedHdfsOpenFailure, OwnedHdfsOpenOutcome,
};
use bytes::native_funding::{
    AllocationOwner, AllocationRequest, AllocationScope, Charge, Error, IpcCharge, RequestedLayout,
    ScopeRef, SourceAllocationRequest, SourceOperation,
};
use std::{
    alloc::Layout,
    future::Future,
    mem::ManuallyDrop,
    pin::Pin,
    task::{Context, Poll},
};

/// Closed actual source families used by THIS native Open driver. Readonly
/// quantities only: no payer, Source/profile qualification, total/subtotal,
/// reserve, native constructor or arbitrary generic F/layout acceptance.
pub struct NativeOpenExecutionSourceLayouts {
    pub prejob_node: Layout,
    pub record_working: Layout,
    pub record_id_working: Layout,
    pub adapter_job_working: Layout,
    pub context_working: Layout,
    pub execution_record_working: Layout,
    pub scope_arc: Layout,
    pub task_charge_owner: Layout,
    pub monitor_working: Layout,
    pub callback_working: Layout,
    pub timing_arc: Layout,
    pub progress_arc: Layout,
    pub digest_working: Layout,
    pub result_data_working: Layout,
    pub request_invoice_arc: Layout,
    pub request_validation_working: Layout,
    pub request_construction_working: Layout,
    pub ended_body: [Layout; 3],
    pub unit_current: tokio::native_current_funding::NativeUnitTaskLayouts,
    pub unit_multi: tokio::native_current_funding::NativeUnitTaskLayouts,
    pub blocking: tokio::native_current_funding::NativeBlockingTaskLayouts,
    /// Complete concrete numeric identifiers, not arbitrary max-id allowances.
    pub max_actual_job_id_bytes: usize,
    pub max_actual_result_id_bytes: usize,
    pub max_actual_session_id_bytes: usize,
    pub actual_result_sha256_bytes: usize,
}
pub fn native_open_execution_source_layouts()
-> Result<NativeOpenExecutionSourceLayouts, HdfsExecutionError> {
    use prisena_format_plugin_contract::native_job_request_decode as decode;
    Ok(NativeOpenExecutionSourceLayouts {
        prejob_node: crate::source_metadata::PendingPredecodedOpens::native_node_source_layout(),
        record_working: Layout::new::<JobRecord>(),
        record_id_working: native_admission::native_record_constructor_working_layout(),
        adapter_job_working: Layout::new::<AdapterJob>(),
        context_working: Layout::new::<JobExecutionContext>(),
        execution_record_working: Layout::new::<NativeExecutionRecord>(),
        scope_arc: arc_layout::<NativeTaskScope>().map_err(|_| HdfsExecutionError::Capacity)?,
        task_charge_owner: Layout::new::<NativeTaskCharge>(),
        monitor_working: Layout::new::<NativeMonitor>(),
        callback_working: Layout::new::<NativeWork>(),
        timing_arc: arc_layout::<WorkerStageTiming>().map_err(|_| HdfsExecutionError::Capacity)?,
        progress_arc: progress_layout(make_progress).map_err(|_| HdfsExecutionError::Capacity)?,
        digest_working: Layout::new::<Sha256>(),
        result_data_working: Layout::new::<ResultData>(),
        request_invoice_arc:
            crate::native_job_events::NativeRequestPayment::requested_control_layout()
                .map_err(|_| HdfsExecutionError::Capacity)?,
        request_validation_working: decode::validation_working_layout(),
        request_construction_working: decode::construction_working_layout(),
        ended_body: super::ended_body::EndedBodyOwner::requested_layouts(),
        unit_current: tokio::native_current_funding::unit_task_requested_layouts::<NativeMonitor>(),
        unit_multi: tokio::native_current_funding::unit_task_multi_thread_requested_layouts::<
            NativeMonitor,
        >(),
        blocking: callback_layouts(make_callback),
        max_actual_job_id_bytes: 24,
        max_actual_result_id_bytes: 7 + 24,
        max_actual_session_id_bytes: 8 + 24,
        actual_result_sha256_bytes: 32,
    })
}

/// Data only. In particular this invoice has no Runtime/Job/Node back-edge.
/// The Task source retains this same owner beyond Future/output destruction,
/// through its actual last Cell/invoice/Waker reference.
pub(crate) struct NativeExecutionControl(Option<Arc<NativeTaskScope>>);
struct NativeTaskScope {
    original: NativeJobEventOriginal,
    bank: crate::HdfsBootstrapScope,
    dto: ManuallyDrop<crate::native_job_events::NativeRequestPayment>,
    metadata: ManuallyDrop<Option<crate::native_job_events::NativeInputPayment>>,
    unit: [RequestedLayout; 3],
    unit_count: usize,
    unit_multi: [RequestedLayout; 3],
    unit_multi_count: usize,
    blocking: [RequestedLayout; 3],
    blocking_count: usize,
}
impl Clone for NativeExecutionControl {
    fn clone(&self) -> Self {
        Self(Some(
            self.0.as_ref().expect("native execution invoice").clone(),
        ))
    }
}
impl NativeExecutionControl {
    fn scope(&self) -> ScopeRef {
        // Fixed native execution source only; neither this erased alias nor the
        // underlying Arc can be returned to an adapter or DTO caller.
        unsafe {
            ScopeRef::from_prepaid_scope(self.0.as_ref().expect("native execution invoice").clone())
        }
    }
    fn original(&self) -> &NativeJobEventOriginal {
        &self.0.as_ref().expect("native execution invoice").original
    }
}
impl Drop for NativeExecutionControl {
    fn drop(&mut self) {
        if std::thread::panicking()
            && let Some(scope) = &self.0
        {
            scope.original.mark_original_fault();
        }
        if let Some(scope) = &self.0
            && Arc::weak_count(scope) != 0
        {
            scope.original.mark_original_fault();
            std::mem::forget(self.0.take());
            return;
        }
        let Some(scope) = self.0.take().and_then(Arc::into_inner) else {
            return;
        };
        // Actual Arc shell is now System-freed. No Weak is ever issued. All
        // contexts, receivers and Task typed owners have already freed children.
        let NativeTaskScope {
            original,
            bank,
            dto,
            metadata,
            ..
        } = scope;
        if std::thread::panicking() {
            original.mark_original_fault();
            let _retained_unknown_dto = dto; // ManuallyDrop retains the original envelope.
            let _retained_unknown_metadata = metadata; // No unknown credit on unwind.
        } else {
            drop(bank);
            drop(original);
            drop(ManuallyDrop::into_inner(dto));
            #[cfg(test)]
            tests::before_metadata_credit();
            drop(ManuallyDrop::into_inner(metadata));
        }
    }
}
struct NativeTaskCharge {
    control: NativeExecutionControl,
    payment: ManuallyDrop<Option<crate::HdfsBootstrapLoan>>,
}
#[inline(never)]
#[allow(clippy::boxed_local)]
fn unbox_charge(owner: Box<NativeTaskCharge>) -> NativeTaskCharge {
    *owner
}
unsafe impl AllocationOwner for NativeTaskCharge {
    fn destroy(self: Box<Self>) {
        #[cfg(test)]
        let pointer = (&*self as *const NativeTaskCharge) as usize;
        let NativeTaskCharge { control, payment } = unbox_charge(self);
        // Tokio has already physically freed Cell/optional Box/invoice/Scope.
        // Unbox this exact owning shell before returning any original credit.
        drop(control);
        #[cfg(test)]
        tests::before_task_credit(pointer);
        drop(ManuallyDrop::into_inner(payment));
    }
}
fn same_layouts(actual: &[RequestedLayout], expected: &[RequestedLayout]) -> bool {
    actual.len() == expected.len()
        && actual
            .iter()
            .zip(expected)
            .all(|(a, b)| a.role == b.role && a.layout == b.layout)
}
impl NativeTaskScope {
    fn charge(self: Arc<Self>, request: AllocationRequest<'_>) -> Result<Charge, Error> {
        self.original
            .check_request_current()
            .map_err(|_| Error::Refused)?;
        let mut bytes = Layout::new::<NativeTaskCharge>().size();
        let mut align = Layout::new::<NativeTaskCharge>().align();
        for part in request.actual {
            bytes = bytes
                .checked_add(part.layout.size())
                .ok_or(Error::Capacity)?;
            align = align.max(part.layout.align());
        }
        let payment = self
            .bank
            .reserve(
                Layout::from_size_align(bytes, align).map_err(|_| Error::Capacity)?,
                0,
            )
            .map_err(|_| Error::Refused)?;
        let owner = Box::new(NativeTaskCharge {
            control: NativeExecutionControl(Some(self)),
            payment: ManuallyDrop::new(Some(payment)),
        });
        #[cfg(test)]
        tests::observe_charge((&*owner as *const NativeTaskCharge) as usize);
        Ok(unsafe { Charge::from_prepaid_owner(owner) })
    }
}
unsafe impl AllocationScope for NativeTaskScope {
    fn mark_source_fault(&self) -> Result<(), Error> {
        self.original.mark_original_fault();
        Ok(())
    }
    fn reserve(&self, _: &[RequestedLayout]) -> Result<Charge, Error> {
        Err(Error::ScopeMismatch)
    }
    fn reserve_request(self: Arc<Self>, request: AllocationRequest<'_>) -> Result<Charge, Error> {
        // Only the one fixed blocking callback's source requests use this
        // original legacy entry. Matching any other F/layout is refused.
        if request.ipc != IpcCharge::Control
            || !same_layouts(request.actual, &self.blocking[..self.blocking_count])
        {
            return Err(Error::ScopeMismatch);
        }
        self.charge(request)
    }
    fn reserve_source_request(
        self: Arc<Self>,
        source: SourceAllocationRequest<'_>,
    ) -> Result<Charge, Error> {
        if source.operation() != SourceOperation::TokioUnitTask {
            return Err(Error::ScopeMismatch);
        }
        let request = source.request();
        if request.ipc != IpcCharge::Control
            || !(same_layouts(request.actual, &self.unit[..self.unit_count])
                || same_layouts(request.actual, &self.unit_multi[..self.unit_multi_count]))
        {
            return Err(Error::ScopeMismatch);
        }
        self.charge(request)
    }
}

pub(super) struct NativeExecutionRecord {
    monitor: Option<tokio::task::JoinHandle<()>>,
    pending: Option<NativeCallbackOutcome>,
    joined: bool,
    producer_closed: bool,
    pub(super) session_claimed: bool,
    pub(super) session_destroyed: bool,
    pub(super) drain_deadline: Option<Instant>,
    // These actual result metadata constructors run before launching either
    // role, under the original quote; finalization merely moves these children.
    result_id: Option<String>,
    session_id: Option<String>,
    digest: Option<Vec<u8>>,
    control: NativeExecutionControl,
}
struct NativeCallbackOutcome {
    outcome: OwnedHdfsOpenOutcome,
    entered: bool,
    completion_valid: bool,
    execution_micros: u64,
}
struct NativeWork {
    runtime: Arc<JobRuntime>,
    adapter: Arc<dyn FormatWorkerAdapter>,
    job: AdapterJob,
    reader: crate::reader_job::ReaderLaunch,
    context: JobExecutionContext,
    control: NativeExecutionControl,
}
/// Exact named closure family. Layout quotation takes this function item,
/// without constructing captures or granting arbitrary F caller authority.
fn make_callback(work: NativeWork) -> impl FnOnce() -> NativeCallbackOutcome + Send + 'static {
    move || run_callback(work)
}
fn callback_layouts<F>(
    _: fn(NativeWork) -> F,
) -> tokio::native_current_funding::NativeBlockingTaskLayouts
where
    F: FnOnce() -> NativeCallbackOutcome + Send + 'static,
{
    tokio::native_current_funding::blocking_task_requested_layouts::<F, NativeCallbackOutcome>()
}
fn make_progress(
    runtime: std::sync::Weak<JobRuntime>,
    job: String,
) -> impl Fn(JobProgress) + Send + Sync + 'static {
    move |progress| {
        if let Some(runtime) = runtime.upgrade() {
            runtime.update_progress(&job, progress);
        }
    }
}
fn progress_layout<F>(
    _: fn(std::sync::Weak<JobRuntime>, String) -> F,
) -> Result<Layout, NativeJobEventError>
where
    F: Fn(JobProgress) + Send + Sync + 'static,
{
    arc_layout::<F>()
}
fn arc_layout<T>() -> Result<Layout, NativeJobEventError> {
    Layout::new::<[usize; 2]>()
        .extend(Layout::new::<T>())
        .map(|(layout, _)| layout.pad_to_align())
        .map_err(|_| NativeJobEventError::Capacity)
}
/// Replacement for the old execution-duration Arc + anonymous monitor Future.
/// Its state contains the real callback JoinHandle; callback return alone
/// cannot publish, retire or return the original Task/FD/source debt.
struct NativeMonitor {
    runtime: Arc<JobRuntime>,
    job_id: String,
    work: Option<NativeWork>,
    callback: Option<tokio::task::JoinHandle<NativeCallbackOutcome>>,
    original: HdfsExecutionHandle,
    control: NativeExecutionControl,
}
impl Future for NativeMonitor {
    type Output = ();
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        #[cfg(test)]
        if tests::observe_monitor_poll(self.as_ref().get_ref() as *const NativeMonitor as usize, cx)
        {
            return Poll::Pending;
        }
        let this = self.get_mut();
        if let Some(work) = this.work.take() {
            let scope = this.control.scope();
            // This same blocking source hard-refuses cold/no-idle/full queues.
            // No ordinary spawn fallback, fake Some, pool warmup or new role.
            match unsafe {
                tokio::native_current_funding::spawn_blocking_native(
                    make_callback(work),
                    &scope,
                    IpcCharge::Control,
                )
            } {
                Ok(callback) => this.callback = Some(callback),
                Err((_, uncalled)) => {
                    drop(uncalled); // real unentered Plan/FD/captures destruction
                    let outcome = NativeCallbackOutcome {
                        outcome: OwnedHdfsOpenOutcome::Failure(OwnedHdfsOpenFailure::for_original(
                            this.original.clone(),
                            "nativeBlockingUnavailable",
                        )),
                        entered: false,
                        completion_valid: false,
                        execution_micros: 0,
                    };
                    this.runtime.store_native_callback(&this.job_id, outcome);
                    return Poll::Ready(());
                }
            }
        }
        let Some(callback) = this.callback.as_mut() else {
            this.control.original().mark_original_fault();
            return Poll::Ready(());
        };
        match Pin::new(callback).poll(cx) {
            Poll::Pending => Poll::Pending,
            Poll::Ready(Ok(outcome)) => {
                drop(this.callback.take()); // consume actual callback Join owner
                this.runtime.store_native_callback(&this.job_id, outcome);
                Poll::Ready(())
            }
            Poll::Ready(Err(_)) => {
                this.control.original().mark_original_fault();
                this.runtime.worker_shutdown.cancel();
                // No invented callback outcome or producer-end receipt.
                Poll::Ready(())
            }
        }
    }
}
fn run_callback(mut work: NativeWork) -> NativeCallbackOutcome {
    #[cfg(test)]
    tests::observe_callback_entry();
    let started = Instant::now();
    let execution = work.reader.execution.clone();
    let entered = work
        .runtime
        .native_callback_enter(&work.job.job_id, &execution)
        .is_ok();
    let mut completion_valid = true;
    let outcome = if !entered {
        OwnedHdfsOpenOutcome::Failure(
            work.context
                .owned_hdfs_open_failure("readerAuthorityEnded", "reader"),
        )
    } else {
        let result = (|| {
            let source = work
                .runtime
                .import_native_reader_source(&work.job.job_id, work.reader.plan, &execution)
                .map_err(|error| error.code())?;
            work.job.source = Some(source.clone());
            work.context.source = Some(source.clone());
            let (descriptor, partition) = work
                .reader
                .gate
                .take_descriptor(&execution)
                .map_err(native_error_code)?;
            work.job.reader_input = Some(
                crate::source_range::HdfsReaderInput::bind(
                    descriptor,
                    partition,
                    execution.clone(),
                    source,
                    work.reader.gate.clone(),
                )
                .map_err(|_| "readerSourceRefused")?,
            );
            let (owner, mut receiver) = work
                .runtime
                .payload_memory
                .open_native_hdfs_result_receiver(
                    work.control.original(),
                    &execution,
                    work.context.cancellation.clone(),
                    work.context.timing.clone(),
                )
                .map_err(|_| "nativeReceiverRefused")?;
            receiver.retain_native_execution(work.control.clone());
            work.context.open_result_receiver = Some(receiver);
            let result = work
                .adapter
                .execute_hdfs_open(work.job, work.context.clone());
            drop(owner); // closes growth; surviving payload/receiver aliases stay paid
            if let OwnedHdfsOpenOutcome::Success(success) = &result
                && (execution
                    .validate_completion_fence(success.completion())
                    .is_err()
                    || work.reader.gate.require_completion(&execution).is_err())
            {
                completion_valid = false;
                work.runtime.native_callback_block_publication(&execution);
            }
            Ok(result)
        })();
        match result {
            Ok(result) => result,
            Err(code) => {
                OwnedHdfsOpenOutcome::Failure(work.context.owned_hdfs_open_failure(code, "reader"))
            }
        }
    };
    NativeCallbackOutcome {
        outcome,
        entered,
        completion_valid,
        execution_micros: saturating_micros(started.elapsed()),
    }
}
fn native_error_code(error: HdfsExecutionError) -> &'static str {
    match error {
        HdfsExecutionError::Authority => "readerAuthorityEnded",
        HdfsExecutionError::Deadline => "readerDeadline",
        HdfsExecutionError::Capacity => "readerResourceLimit",
        HdfsExecutionError::Invariant => "readerAccountingFault",
    }
}

/// Same Open window cursor, projected from the existing records. This borrows
/// native Nodes rather than putting IDs/windows in the ordinary queue/tree.
pub(super) fn fair_open_head(state: &RuntimeState) -> Option<&JobRecord> {
    let queued = || {
        state
            .jobs
            .values()
            .filter(|job| job.class == ScheduleClass::Open && job.state == JobState::Queued)
    };
    let last = state.window_turns[ScheduleClass::Open.index()]
        .last_started
        .as_deref();
    let another = queued().any(|job| Some(job.owner_key.window_id.as_str()) != last);
    queued()
        .filter(|job| !another || Some(job.owner_key.window_id.as_str()) != last)
        .min_by_key(|job| job.received_at)
}
impl NativeExecutionRecord {
    pub(super) fn work_quiescent(&self) -> bool {
        self.joined && self.producer_closed && self.monitor.is_none()
    }
    pub(super) fn truly_joined(&self) -> bool {
        self.work_quiescent() && self.pending.is_none()
    }
}
impl JobRuntime {
    fn native_callback_block_publication(&self, actual: &HdfsExecutionHandle) {
        if let Ok(state) = self.state.lock() {
            for job in state.jobs.values() {
                if let Some(reader) = &job.reader
                    && reader.execution.handle().is_same_original(actual)
                {
                    reader.execution.block_native_publication();
                    return;
                }
            }
        }
        actual.poison_account();
        self.worker_shutdown.cancel();
    }
    fn native_callback_enter(
        &self,
        id: &str,
        actual: &HdfsExecutionHandle,
    ) -> Result<(), HdfsExecutionError> {
        let state = self
            .state
            .lock()
            .map_err(|_| HdfsExecutionError::Invariant)?;
        let job = state.jobs.get(id).ok_or(HdfsExecutionError::Authority)?;
        if job.state != JobState::Running
            || job.owner_released
            || job.cancellation.is_cancelled()
            || !job
                .native_store_original()
                .is_some_and(|original| original.is_same_original(actual))
        {
            return Err(HdfsExecutionError::Authority);
        }
        // Actual callback entry, never admission/queue/monitor construction.
        job.reader
            .as_ref()
            .ok_or(HdfsExecutionError::Authority)?
            .execution
            .begin_import()?;
        Ok(())
    }
    fn store_native_callback(&self, id: &str, outcome: NativeCallbackOutcome) {
        #[cfg(test)]
        let outcome = match tests::observe_callback_join(outcome) {
            Ok(()) => return,
            Err(outcome) => outcome,
        };
        let Ok(mut state) = self.state.lock() else {
            self.worker_shutdown.cancel();
            std::mem::forget(outcome);
            return;
        };
        let Some(record) = state
            .jobs
            .get_mut(id)
            .and_then(|job| job.native_execution.as_mut())
        else {
            self.worker_shutdown.cancel();
            std::mem::forget(outcome);
            return;
        };
        if record.pending.is_some() || record.joined {
            record.control.original().mark_original_fault();
            self.worker_shutdown.cancel();
            std::mem::forget(outcome);
            return;
        }
        record.pending = Some(outcome);
        self.state_changed.notify_waiters();
    }
    /// Called by the existing raw channel Future with its real task Context.
    /// The callback and monitor have separate true Join observations. A terminal
    /// snapshot, callback return or notify never substitutes for either Join.
    pub(crate) fn poll_native_executions(
        self: &Arc<Self>,
        channel: u64,
        cx: &mut Context<'_>,
    ) -> Result<(), NativeJobEventError> {
        self.poll_native_retained_joins(cx)?;
        loop {
            let joined = {
                let mut state = self
                    .state
                    .lock()
                    .map_err(|_| NativeJobEventError::Invariant)?;
                let mut joined = None;
                for job in state.jobs.values_mut() {
                    if job.channel != channel {
                        continue;
                    }
                    let Some(record) = job.native_execution.as_mut() else {
                        continue;
                    };
                    if record
                        .drain_deadline
                        .is_some_and(|deadline| Instant::now() >= deadline)
                        && !record.joined
                    {
                        record.control.original().mark_original_fault();
                        self.worker_shutdown.cancel();
                        return Err(NativeJobEventError::Invariant);
                    }
                    if record.monitor.is_none() && record.joined && record.pending.is_some() {
                        let outcome = record
                            .pending
                            .take()
                            .ok_or(NativeJobEventError::Invariant)?;
                        let mut id = [0u8; 24];
                        if job.id.len() > id.len() {
                            return Err(NativeJobEventError::Invariant);
                        }
                        id[..job.id.len()].copy_from_slice(job.id.as_bytes());
                        joined = Some((id, job.id.len(), outcome));
                        break;
                    }
                    let Some(monitor) = record.monitor.as_mut() else {
                        continue;
                    };
                    match Pin::new(monitor).poll(cx) {
                        Poll::Pending => {}
                        Poll::Ready(Ok(())) => {
                            drop(record.monitor.take());
                            record.joined = true;
                            let Some(outcome) = record.pending.take() else {
                                record.control.original().mark_original_fault();
                                self.worker_shutdown.cancel();
                                return Err(NativeJobEventError::Invariant);
                            };
                            // Stack-only exact actual ID; no new String/registry.
                            let mut id = [0u8; 24];
                            if job.id.len() > id.len() {
                                record.control.original().mark_original_fault();
                                return Err(NativeJobEventError::Invariant);
                            }
                            id[..job.id.len()].copy_from_slice(job.id.as_bytes());
                            joined = Some((id, job.id.len(), outcome));
                            break;
                        }
                        Poll::Ready(Err(_)) => {
                            record.control.original().mark_original_fault();
                            self.worker_shutdown.cancel();
                            return Err(NativeJobEventError::Invariant);
                        }
                    }
                }
                joined
            };
            let Some((id, len, outcome)) = joined else {
                break;
            };
            let id = std::str::from_utf8(&id[..len]).map_err(|_| NativeJobEventError::Invariant)?;
            if !self.finish_native_joined(id, outcome)? {
                break;
            }
        }
        loop {
            if !tokio::native_current_funding::blocking_pool_can_accept_native() {
                break;
            }
            let mut state = self
                .state
                .lock()
                .map_err(|_| NativeJobEventError::Invariant)?;
            if state.shutting_down
                || self.worker_shutdown.is_cancelled()
                || state.active.open >= state.policy.open_concurrency
            {
                break;
            }
            let Some(head) = fair_open_head(&state) else {
                break;
            };
            if head.channel != channel || head.native_store_event_original().is_none() {
                break;
            }
            let mut id = [0u8; 24];
            let len = head.id.len();
            if len > id.len() {
                return Err(NativeJobEventError::Invariant);
            }
            id[..len].copy_from_slice(head.id.as_bytes());
            let id = std::str::from_utf8(&id[..len]).map_err(|_| NativeJobEventError::Invariant)?;
            self.launch_native_locked(&mut state, id)?;
        }
        self.drive_native_owned_releases(channel)?;
        Ok(())
    }
    fn launch_native_locked(
        self: &Arc<Self>,
        state: &mut RuntimeState,
        id: &str,
    ) -> Result<(), NativeJobEventError> {
        let job = state
            .jobs
            .get_mut(id)
            .ok_or(NativeJobEventError::Original)?;
        if job.native_execution.is_some() || job.state != JobState::Queued {
            return Err(NativeJobEventError::Invariant);
        }
        let original = job
            .native_store_event_original()
            .ok_or(NativeJobEventError::Original)?
            .clone();
        let (bank, execution) = original.raw_epoch_control_payer()?;
        let dto = job
            ._native_dto_payment
            .as_ref()
            .filter(|dto| dto.belongs_to(&original))
            .ok_or(NativeJobEventError::Original)?;
        let adapter_payment = native_admission::NativeAdapterPayment::prepare(job)?
            .ok_or(NativeJobEventError::Original)?;
        let unit = tokio::native_current_funding::unit_task_requested_layouts::<NativeMonitor>();
        let multi = tokio::native_current_funding::unit_task_multi_thread_requested_layouts::<
            NativeMonitor,
        >();
        let blocking = callback_layouts(make_callback);
        // Quote exact additional timing/progress/scope Arcs, concrete Future /
        // callback working containers and deep metadata BEFORE any constructor.
        let mut bytes = arc_layout::<NativeTaskScope>()?.size();
        let mut align = arc_layout::<NativeTaskScope>()?.align();
        for layout in [
            arc_layout::<WorkerStageTiming>()?,
            progress_layout(make_progress)?,
            Layout::new::<NativeWork>(),
            Layout::new::<NativeMonitor>(),
            Layout::new::<Sha256>(),
            Layout::new::<JobExecutionContext>(),
            Layout::new::<NativeExecutionRecord>(),
            Layout::new::<ResultData>(),
            crate::hdfs_session_alias_drop_working_layout()
                .map_err(|_| NativeJobEventError::Capacity)?,
        ] {
            bytes = bytes
                .checked_add(layout.size())
                .ok_or(NativeJobEventError::Capacity)?;
            align = align.max(layout.align());
        }
        // Monitor ID, progress ID, actual result-/session- IDs and SHA Vec32.
        bytes = bytes
            .checked_add(
                job.id
                    .len()
                    .checked_mul(4)
                    .ok_or(NativeJobEventError::Capacity)?,
            )
            .and_then(|n| n.checked_add(7 + 8 + 32))
            .ok_or(NativeJobEventError::Capacity)?;
        let metadata = original.reserve_request_input(
            Layout::from_size_align(bytes, align).map_err(|_| NativeJobEventError::Capacity)?,
            0,
        )?;
        let control = NativeExecutionControl(Some(Arc::new(NativeTaskScope {
            original: original.clone(),
            bank,
            dto: ManuallyDrop::new(dto.clone()),
            metadata: ManuallyDrop::new(Some(metadata)),
            unit: [
                unit.cell,
                unit.invoice,
                unit.future_box.unwrap_or(unit.invoice),
            ],
            unit_count: if unit.future_box.is_some() { 3 } else { 2 },
            unit_multi: [
                multi.cell,
                multi.invoice,
                multi.future_box.unwrap_or(multi.invoice),
            ],
            unit_multi_count: if multi.future_box.is_some() { 3 } else { 2 },
            blocking: [
                blocking.cell,
                blocking.invoice,
                blocking.closure_box.unwrap_or(blocking.invoice),
            ],
            blocking_count: if blocking.closure_box.is_some() { 3 } else { 2 },
        })));
        let monitor_id = job.id.clone();
        let progress_id = job.id.clone();
        let mut result_id = String::with_capacity(7 + job.id.len());
        result_id.push_str("result-");
        result_id.push_str(&job.id);
        let mut session_id = String::with_capacity(8 + job.id.len());
        session_id.push_str("session-");
        session_id.push_str(&job.id);
        let digest = Vec::with_capacity(32);
        let timing = Arc::new(WorkerStageTiming::default());
        let progress = Arc::new(make_progress(Arc::downgrade(self), progress_id));
        let plan = job
            .reader
            .as_mut()
            .and_then(|reader| reader.plan.take())
            .ok_or(NativeJobEventError::Original)?;
        let gate = job
            .reader
            .as_ref()
            .and_then(|reader| reader.gate.clone())
            .ok_or(NativeJobEventError::Original)?;
        let private_request = job
            .private_request
            .take()
            .ok_or(NativeJobEventError::Original)?;
        let adapter_job = AdapterJob {
            job_id: job.id.clone(),
            operation_key: job.declaration.operation_key.clone(),
            function_id: job.declaration.function_id.clone(),
            worker_group_id: job.worker_group_id.clone(),
            process_epoch: job.process_epoch.clone(),
            owner: job.owner.clone(),
            session_id: None,
            private_request,
            query_settings: None,
            query_resources: None,
            query_memory: None,
            local_execution: None,
            hdfs_execution: Some(execution.clone()),
            hdfs_native_bases: None,
            reader_input: None,
            policy_revision: job.policy.revision.clone(),
            job_policy: job.policy.values,
            admission_policy_revision: job.admission_policy_revision.clone(),
            target_kind: job.target_kind.clone(),
            result_policy: AdapterResultPolicy {
                rows: job.policy.values.result_rows,
                batch_summaries: job.policy.values.result_batch_summaries,
                cell_characters: job.policy.values.result_cell_characters,
                payload_bytes: result_allowance(
                    &job.declaration,
                    job.policy.values.result_payload_mib,
                ),
            },
            read_policy: AdapterReadPolicy {
                session_retained_mib: job.policy.values.open_read.session_retained_mib,
                process_retained_mib: job.policy.values.open_read.process_retained_mib,
                process_sessions: job.policy.values.open_read.process_sessions,
                open_deadline_seconds: job.policy.values.open_read.open_deadline_seconds,
                evidence_window_rows: job.policy.values.open_read.evidence_window_rows,
            },
            source: None,
            credential: None,
            output_authority: None,
            _native_payment: Some(adapter_payment),
        };
        let context = JobExecutionContext {
            cancellation: job.cancellation.clone(),
            progress,
            source: None,
            credential_expiry: None,
            unix_clock: self.unix_clock.clone(),
            publication: None,
            timing,
            diagnostics: None,
            diagnostic_job: 0,
            diagnostic_generation: 0,
            run_evidence: None,
            capture: None,
            open_result_receiver: None,
            live_read_result_receiver: None,
            hdfs_execution: Some(execution.clone()),
            _native_control: Some(control.clone()),
        };
        let work = NativeWork {
            runtime: self.clone(),
            adapter: self.adapter.clone(),
            job: adapter_job,
            reader: crate::reader_job::ReaderLaunch {
                plan,
                execution: execution.clone(),
                gate,
            },
            context,
            control: control.clone(),
        };
        let monitor = NativeMonitor {
            runtime: self.clone(),
            job_id: monitor_id,
            work: Some(work),
            callback: None,
            original: execution,
            control: control.clone(),
        };
        let scope = control.scope();
        job.native_execution = Some(NativeExecutionRecord {
            monitor: None,
            pending: None,
            joined: false,
            producer_closed: false,
            session_claimed: false,
            session_destroyed: false,
            drain_deadline: None,
            result_id: Some(result_id),
            session_id: Some(session_id),
            digest: Some(digest),
            control,
        });
        job.state = JobState::Running;
        job.slot_reserved = true;
        state.active.open = state
            .active
            .open
            .checked_add(1)
            .ok_or(NativeJobEventError::Invariant)?;
        state.queued_parameter_bytes = state
            .queued_parameter_bytes
            .checked_sub(job.parameter_bytes)
            .ok_or(NativeJobEventError::Invariant)?;
        job.parameter_bytes = 0;
        state.window_turns[ScheduleClass::Open.index()].started_borrowed(&job.owner_key.window_id);
        match unsafe { tokio::native_current_funding::spawn_unit_native(monitor, &scope) } {
            Ok(monitor) => {
                job.native_execution
                    .as_mut()
                    .ok_or(NativeJobEventError::Invariant)?
                    .monitor = Some(monitor)
            }
            Err((_, monitor)) => {
                // SAME unpolled Future returned: this is NeverRegistered, not a
                // fake Join. Preserve actual plan/private DTO for future scan.
                let mut monitor = monitor;
                let work = monitor.work.take().ok_or(NativeJobEventError::Invariant)?;
                let NativeWork {
                    job: adapter,
                    reader,
                    ..
                } = work;
                job.private_request = Some(adapter.private_request);
                job.parameter_bytes = job
                    .private_request
                    .as_ref()
                    .map_or(0, |bytes| bytes.len() as u64);
                job.reader
                    .as_mut()
                    .ok_or(NativeJobEventError::Invariant)?
                    .plan = Some(reader.plan);
                job.native_execution = None;
                job.state = JobState::Queued;
                job.slot_reserved = false;
                state.active.open = state
                    .active
                    .open
                    .checked_sub(1)
                    .ok_or(NativeJobEventError::Invariant)?;
                state.queued_parameter_bytes = state
                    .queued_parameter_bytes
                    .checked_add(job.parameter_bytes)
                    .ok_or(NativeJobEventError::Invariant)?;
                return Err(NativeJobEventError::Capacity);
            }
        }
        Ok(())
    }
    fn finish_native_joined(
        self: &Arc<Self>,
        id: &str,
        callback: NativeCallbackOutcome,
    ) -> Result<bool, NativeJobEventError> {
        let NativeCallbackOutcome {
            mut outcome,
            entered,
            completion_valid,
            execution_micros,
        } = callback;
        // Value-only hashing precedes the final post-Join source/deadline fence;
        // its actual Sha256 scratch was quoted before native capture/Task ctor.
        let digest_value = match &outcome {
            OwnedHdfsOpenOutcome::Success(success) => {
                Some(Sha256::digest(success.payload().as_slice()))
            }
            _ => None,
        };
        let (controls, original, canceled, was_closed) = {
            let mut state = self
                .state
                .lock()
                .map_err(|_| NativeJobEventError::Invariant)?;
            let shutting_down = state.shutting_down;
            let job = state
                .jobs
                .get_mut(id)
                .ok_or(NativeJobEventError::Original)?;
            let original = job
                .native_store_original()
                .ok_or(NativeJobEventError::Original)?;
            if !job
                .native_execution
                .as_ref()
                .is_some_and(|record| record.joined && record.monitor.is_none())
            {
                original.poison_account();
                return Err(NativeJobEventError::Invariant);
            }
            outcome
                .validate_cleanup_identity(&original)
                .map_err(|_| NativeJobEventError::Original)?;
            let was_closed = job
                .native_execution
                .as_ref()
                .ok_or(NativeJobEventError::Invariant)?
                .producer_closed;
            let canceled = job.owner_released
                || job.state == JobState::Canceling
                || job.cancellation.is_cancelled()
                || shutting_down;
            let job = state
                .jobs
                .get_mut(id)
                .ok_or(NativeJobEventError::Original)?;
            let reader = job.reader.as_mut().ok_or(NativeJobEventError::Original)?;
            if !was_closed && entered {
                reader
                    .execution
                    .close_after_actual_join()
                    .map_err(|_| NativeJobEventError::Invariant)?;
            } else if !was_closed {
                reader
                    .execution
                    .begin_unlaunched_retirement()
                    .map_err(|_| NativeJobEventError::Invariant)?;
            }
            job.reader_range_attempted = true;
            if let Some(gate) = &reader.gate {
                gate.burn();
            }
            reader.readiness = None;
            (
                (reader.gate.take(), reader.readiness_payment.take()),
                original,
                canceled,
                was_closed,
            )
        };
        drop(controls.0);
        drop(controls.1);
        // Actual callback AND monitor joins preceded source/gate destruction.
        // Late Task/Waker aliases keep the invoice; Joined is not account-zero.
        if !was_closed {
            let state = self
                .state
                .lock()
                .map_err(|_| NativeJobEventError::Invariant)?;
            let reader = state
                .jobs
                .get(id)
                .and_then(|job| job.reader.as_ref())
                .ok_or(NativeJobEventError::Original)?;
            if entered {
                reader
                    .execution
                    .producer_joined()
                    .map_err(|_| NativeJobEventError::Invariant)?;
            } else {
                reader
                    .execution
                    .finish_unlaunched_retirement()
                    .map_err(|_| NativeJobEventError::Invariant)?;
            }
        }
        let mut state = self
            .state
            .lock()
            .map_err(|_| NativeJobEventError::Invariant)?;
        state
            .jobs
            .get_mut(id)
            .and_then(|job| job.native_execution.as_mut())
            .ok_or(NativeJobEventError::Invariant)?
            .producer_closed = true;
        let job = state
            .jobs
            .get_mut(id)
            .ok_or(NativeJobEventError::Original)?;
        let source_current = job
            .source
            .as_ref()
            .is_some_and(AdapterSourceAuthority::admit_completion);
        if matches!(&outcome, OwnedHdfsOpenOutcome::Success(_))
            && !canceled
            && completion_valid
            && source_current
            && !original.usage().work_retired
        {
            // Actual callback and monitor joined, but a separately paid Work
            // alias still owes its real Drop. Never publish/retire it by time.
            job.native_execution
                .as_mut()
                .ok_or(NativeJobEventError::Invariant)?
                .pending = Some(NativeCallbackOutcome {
                outcome,
                entered,
                completion_valid,
                execution_micros,
            });
            return Ok(false);
        }
        let publish = !canceled
            && completion_valid
            && source_current
            && match &outcome {
                OwnedHdfsOpenOutcome::Success(success) => original
                    .validate_joined_completion_fence(success.completion())
                    .is_ok(),
                OwnedHdfsOpenOutcome::Failure(_) => false,
            };
        if let OwnedHdfsOpenOutcome::Success(success) = &outcome
            && !publish
        {
            // Actual callback and monitor have joined. The actual SDK consumes
            // only this original's published node/model outside RuntimeState.
            drop(state);
            match self
                .adapter
                .release_hdfs_session(success.session_id(), &original)
            {
                Ok(()) => {
                    drop(outcome);
                    outcome = OwnedHdfsOpenOutcome::Failure(OwnedHdfsOpenFailure::for_original(
                        original.clone(),
                        "readerAuthorityEnded",
                    ));
                    state = self
                        .state
                        .lock()
                        .map_err(|_| NativeJobEventError::Invariant)?;
                    state
                        .jobs
                        .get_mut(id)
                        .and_then(|job| job.native_execution.as_mut())
                        .ok_or(NativeJobEventError::Invariant)?
                        .session_destroyed = true;
                }
                Err(crate::NativeHdfsSessionReleaseError::Busy) => {
                    state = self
                        .state
                        .lock()
                        .map_err(|_| NativeJobEventError::Invariant)?;
                    state
                        .jobs
                        .get_mut(id)
                        .and_then(|job| job.native_execution.as_mut())
                        .ok_or(NativeJobEventError::Invariant)?
                        .pending = Some(NativeCallbackOutcome {
                        outcome,
                        entered,
                        completion_valid,
                        execution_micros,
                    });
                    return Ok(false);
                }
                Err(_) => {
                    original.poison_account();
                    self.worker_shutdown.cancel();
                    std::mem::forget(outcome);
                    return Err(NativeJobEventError::Invariant);
                }
            }
        }
        let job = state
            .jobs
            .get_mut(id)
            .ok_or(NativeJobEventError::Original)?;
        if job.slot_reserved {
            state.active.open = state
                .active
                .open
                .checked_sub(1)
                .ok_or(NativeJobEventError::Invariant)?;
        }
        let job = state
            .jobs
            .get_mut(id)
            .ok_or(NativeJobEventError::Original)?;
        job.slot_reserved = false;
        job.execution_micros = Some(execution_micros);
        job.terminal_at = Some(Instant::now());
        flush_pending_progress(job, Instant::now());
        match outcome {
            OwnedHdfsOpenOutcome::Success(success) => {
                let (payload, session, fence) = success.into_native_parts();
                original
                    .validate_joined_completion_fence(&fence)
                    .map_err(|_| NativeJobEventError::Original)?;
                let record = job
                    .native_execution
                    .as_mut()
                    .ok_or(NativeJobEventError::Invariant)?;
                if record.session_id.as_deref() != Some(session.as_str())
                    || payload.len() as u64 > job.result_reservation
                {
                    original.poison_account();
                    std::mem::forget(payload);
                    return Err(NativeJobEventError::Invariant);
                }
                let mut digest = record.digest.take().ok_or(NativeJobEventError::Invariant)?;
                digest.extend_from_slice(
                    digest_value
                        .as_ref()
                        .ok_or(NativeJobEventError::Invariant)?
                        .as_ref(),
                );
                job.result = Some(ResultData {
                    result_id: record
                        .result_id
                        .take()
                        .ok_or(NativeJobEventError::Invariant)?,
                    encoded_bytes: payload.len() as u64,
                    bytes: Some(payload.into_shared()),
                    object_sha256: digest,
                    results_frame: true,
                    results_fetched: false,
                    expires_at: Instant::now()
                        + Duration::from_secs(job.policy.values.unclaimed_result_seconds),
                    transfer_allowance_deadline: None,
                    receipt_allowance: None,
                    receipt_deadline: None,
                    transfers: 0,
                    transfer_completed: false,
                    published_session_id: record.session_id.take(),
                    query_run_envelope_json: None,
                    generation_result_envelope_json: None,
                    orphan_session_released: false,
                    evidence: None,
                });
                job.state = JobState::Succeeded;
                job.result_disposition = ResultDisposition::Available;
            }
            OwnedHdfsOpenOutcome::Failure(failure) => {
                job.state = if canceled {
                    JobState::Canceled
                } else {
                    JobState::Failed
                };
                if !canceled {
                    job.native_failure = Some(failure);
                }
                if let Some(source) = &job.source {
                    source.release();
                }
                let reserved = std::mem::take(&mut job.result_reservation);
                state.result_reserved_bytes = state
                    .result_reserved_bytes
                    .checked_sub(reserved)
                    .ok_or(NativeJobEventError::Invariant)?;
            }
        }
        drop(state);
        self.state_changed.notify_waiters();
        Ok(true)
    }
}

#[cfg(test)]
#[path = "native_execution/tests.rs"]
pub(crate) mod tests;

/// Additional actual admission/control source working shapes. Closed data,
/// not a constructor accepting generic F/T, source Role or caller amounts.
pub fn native_open_admission_source_layouts() -> Result<[Layout; 5], HdfsExecutionError> {
    native_admission::native_admission_source_layouts()
}

pub fn native_open_control_source_working_layout() -> Result<Layout, HdfsExecutionError> {
    super::native_controls::native_control_source_working_layout()
}
