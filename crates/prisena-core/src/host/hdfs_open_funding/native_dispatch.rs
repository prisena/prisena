//! One original-paid registered task prepares, submits and continues the SAME
//! actual Worker Job. One selected metadata source owns input and ACK output.
use super::*;
#[cfg(target_os = "macos")]
use crate::connection_registry::hdfs_access::reader_registry::ReaderRegistryAccess;
use crate::connection_registry::hdfs_access::{
    reader_registry::ReaderRegistry,
    reader_runner::{HdfsReaderRunners, ReaderRunnerContext},
};
use crate::hdfs_account::reading::OriginalReaderHostTask;
use crate::hdfs_reader_startup::SelectedNativeStartupQualification;
use crate::source_authority::DelegatedSource;
#[cfg(test)]
use tokio::sync::Notify;

#[cfg(test)]
struct ReplyState<T> {
    outcome: Option<Result<T, SelectedHostError>>,
    receiver: bool,
    published: bool,
}
#[cfg(test)]
struct ReplyInner<T> {
    state: Option<Mutex<ReplyState<T>>>,
    changed: Option<Notify>,
    task: Option<OriginalReaderHostTask>,
    _payment: Permit,
}
#[cfg(test)]
impl<T> ReplyInner<T> {
    fn state(&self) -> Result<MutexGuard<'_, ReplyState<T>>, SelectedHostError> {
        self.state
            .as_ref()
            .expect("live native reply")
            .lock()
            .map_err(|_| funding_error(SelectedHostErrorCode::WorkerFailure))
    }
    fn stop(&self) {
        self.task
            .as_ref()
            .expect("original task")
            .original()
            .close_admission();
        self.changed
            .as_ref()
            .expect("live reply notification")
            .notify_waiters();
    }
}
#[cfg(test)]
impl<T> Drop for ReplyInner<T> {
    fn drop(&mut self) {
        // ControlArc already freed its shell; free the mutex/notification
        // before the outcome's real original task alias and this cell's loan.
        let state = self.state.take().expect("one reply mutex").into_inner();
        {
            let _changed = self.changed.take();
        }
        drop(state);
        drop(self.task.take());
    }
}
/// Sealed exact source quote, minted only by the actual Reply<T> constructor.
/// Other modules may inspect it but cannot make a quote or choose its price.
#[cfg(test)]
pub(in crate::host) struct NativeReplyQuote {
    bytes: usize,
    arc: std::alloc::Layout,
}
#[cfg(test)]
impl NativeReplyQuote {
    pub(in crate::host) fn bytes(&self) -> usize {
        self.bytes
    }
    pub(in crate::host) fn arc(&self) -> std::alloc::Layout {
        self.arc
    }
}
#[cfg(test)]
struct Reply<T>(ControlArc<ReplyInner<T>>);
#[cfg(test)]
impl<T> Reply<T> {
    fn new(task: &OriginalReaderHostTask) -> Result<Self, SelectedHostError> {
        let arc = std::alloc::Layout::new::<[usize; 2]>()
            .extend(std::alloc::Layout::new::<ReplyInner<T>>())
            .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?
            .0
            .pad_to_align();
        let bytes = arc
            .size()
            .checked_add(MUTEX_BACKING_BYTES)
            .and_then(|n| {
                n.checked_add(
                    crate::connection_registry::hdfs_access::reader_runner::notification_backing(),
                )
            })
            .and_then(|n| n.checked_add(ID_BYTES))
            .ok_or_else(|| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        let payment = task
            .original()
            .reserve_owned(bytes)
            .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        let quote = NativeReplyQuote { bytes, arc };
        let changed = super::super::native_preparation_bridge::prepaid_reader_reply_notify(
            task, &payment, &quote,
        )?;
        let reply = Self(ControlArc::new(ReplyInner {
            state: Some(Mutex::new(ReplyState {
                outcome: None,
                receiver: true,
                published: false,
            })),
            changed: Some(changed),
            task: Some(task.retain()),
            _payment: payment,
        }));
        drop(reply.0.state()?);
        Ok(reply)
    }
    fn retain(&self) -> Self {
        Self(self.0.clone())
    }
    fn publish(&self, outcome: Result<T, SelectedHostError>) -> Result<bool, SelectedHostError> {
        let mut state = self.0.state()?;
        if state.published {
            return Err(funding_error(SelectedHostErrorCode::RequestConflict));
        }
        state.published = true;
        if !state.receiver {
            return Ok(false);
        }
        state.outcome = Some(outcome);
        drop(state);
        self.0
            .changed
            .as_ref()
            .expect("live reply notification")
            .notify_waiters();
        Ok(true)
    }
    async fn wait(&self) -> Result<T, SelectedHostError> {
        loop {
            let changed = self
                .0
                .changed
                .as_ref()
                .expect("live reply notification")
                .notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            {
                let mut state = self.0.state()?;
                if let Some(outcome) = state.outcome.take() {
                    return outcome;
                }
                if !state.receiver {
                    return Err(funding_error(SelectedHostErrorCode::InvalidState));
                }
            }
            let deadline = self.0.task.as_ref().expect("original task").deadline();
            tokio::select! {
                _ = changed => {},
                _ = tokio::time::sleep_until(deadline.into()) => return Err(funding_error(SelectedHostErrorCode::InvalidState)),
            }
        }
    }
}
#[cfg(test)]
struct ReplySender<T>(Reply<T>);
#[cfg(test)]
impl<T> Drop for ReplySender<T> {
    fn drop(&mut self) {
        let unpublished = self.0.0.state().is_ok_and(|state| !state.published);
        if unpublished {
            let _ = self.0.publish(Err(SelectedHostError::new(
                SelectedHostErrorCode::WorkerFailure,
                "hdfs-native-task-ended",
            )));
        }
    }
}
#[cfg(test)]
struct CallerGuard<T> {
    reply: Reply<T>,
    accepted: bool,
}
#[cfg(test)]
impl<T> Drop for CallerGuard<T> {
    fn drop(&mut self) {
        if !self.accepted {
            if let Ok(mut state) = self.reply.0.state() {
                state.receiver = false;
            }
            self.reply.0.stop();
        }
    }
}

/// Borrow-only view of the actual already registered original Intention task.
/// Its constructor is private to that source; no queue, task, payer or current
/// can be minted from this view. It is not the private Runner context type.
pub struct NativeHdfsMetadataTaskContext<'context, 'task> {
    context: &'context ReaderRunnerContext<'task>,
    original: &'context OperationAccount,
    #[cfg(target_os = "macos")]
    task: &'context OriginalReaderHostTask,
}
impl NativeHdfsMetadataTaskContext<'_, '_> {
    /// Recheck this exact actual original and task liveness before native work.
    pub fn checkpoint(&self) -> Result<(), SelectedHostError> {
        self.context
            .check_original(self.original)
            .map_err(|_| funding_error(SelectedHostErrorCode::InvalidState))
    }
}
/// Same actual registered Task pays this sealed callee quote; no ID/Role or
/// caller byte amount can create an original. The wrapper keeps this debt until
/// its actual ReadyCell Box and all three real String fields are physically free.
#[cfg(target_os = "macos")]
struct NativeTaskReadyLoan {
    #[cfg(all(test, not(feature = "storage-browser-measurements")))]
    constructor_generation: usize,
    payment: Option<Permit>,
    task: Option<OriginalReaderHostTask>,
}
#[cfg(target_os = "macos")]
impl prisena_format_plugin_host::NativeReadyWorkerLoan for NativeTaskReadyLoan {
    fn poison_original(&self) {
        if let Some(task) = &self.task {
            task.poison_reader_test_native();
        }
    }
}
#[cfg(target_os = "macos")]
impl Drop for NativeTaskReadyLoan {
    fn drop(&mut self) {
        let Some(task) = self.task.take() else {
            return;
        };
        if std::thread::panicking() || task.original().snapshot().accounting_fault {
            task.poison_reader_test_native();
            std::mem::forget(self.payment.take());
            std::mem::forget(task);
        } else {
            #[cfg(all(test, not(feature = "storage-browser-measurements")))]
            crate::retained_ingress_allocator::ready_before_loan_return(
                self.constructor_generation,
            );
            drop(self.payment.take());
            drop(task);
        }
    }
}
#[cfg(all(
    test,
    target_os = "macos",
    not(feature = "storage-browser-measurements")
))]
static READY_PAYMENT_FAILURE_STAGE: std::sync::atomic::AtomicU8 =
    std::sync::atomic::AtomicU8::new(0);
#[cfg(target_os = "macos")]
struct NativeTaskReadyPayer<'a, 'context, 'task> {
    context: &'a NativeHdfsMetadataTaskContext<'context, 'task>,
    selection: &'a ValidatedOperationSelection,
    work: &'a Permit,
}
#[cfg(target_os = "macos")]
impl prisena_format_plugin_host::NativeReadyWorkerPayer for NativeTaskReadyPayer<'_, '_, '_> {
    type Loan = NativeTaskReadyLoan;
    fn reserve(
        &self,
        quote: &prisena_format_plugin_host::NativeReadyWorkerQuote<'_>,
    ) -> Result<Self::Loan, prisena_format_plugin_host::AvailabilityError> {
        #[cfg(all(test, not(feature = "storage-browser-measurements")))]
        READY_PAYMENT_FAILURE_STAGE.store(0, Ordering::SeqCst);
        let fail = |stage: u8| {
            #[cfg(all(test, not(feature = "storage-browser-measurements")))]
            READY_PAYMENT_FAILURE_STAGE.store(stage, Ordering::SeqCst);
            #[cfg(not(all(test, not(feature = "storage-browser-measurements"))))]
            let _ = stage;
            quote.payment_refused()
        };
        self.context.checkpoint().map_err(|_| fail(1))?;
        type ActualReady = prisena_format_plugin_host::NativePaidReadyWorker<NativeTaskReadyLoan>;
        let layouts = quote.backing_layouts();
        let expected = [
            std::alloc::Layout::array::<u8>(quote.entry_reference().len()).map_err(|_| fail(2))?,
            std::alloc::Layout::array::<u8>(quote.worker_group_id().len()).map_err(|_| fail(2))?,
            std::alloc::Layout::array::<u8>(quote.epoch_reference().len()).map_err(|_| fail(2))?,
            ActualReady::requested_cell_layout(),
        ];
        if *layouts != expected
            || quote.temporary_layout() != ActualReady::requested_temporary_layout()
        {
            return Err(fail(3));
        }
        if quote.entry_reference() != self.selection.entry_reference()
            || quote.worker_group_id() != self.selection.worker_group_id()
            || !quote.connection().is_live()
        {
            return Err(fail(4));
        }
        // reserve_owned delegates the actual reserve_live constructor, which
        // independently adds THIS real Permit bookkeeping to its claim. Do not
        // mistake that already-paid control for an invented larger Work span.
        let expected_work = crate::hdfs_account::Live {
            bytes: quote
                .temporary_layout()
                .size()
                .checked_add(std::mem::size_of::<Permit>())
                .ok_or_else(|| fail(5))?,
            ..crate::hdfs_account::Live::default()
        };
        if !self.work.belongs_to(self.context.original) || self.work.claim() != expected_work {
            return Err(fail(5));
        }
        let backing = layouts
            .iter()
            .try_fold(0usize, |bytes, layout| bytes.checked_add(layout.size()))
            .ok_or_else(|| fail(6))?;
        if quote.total_bytes() != backing.checked_add(quote.temporary_layout().size()) {
            return Err(fail(6));
        }
        // Work/quote is independently paid BEFORE the actual source getter;
        // only new heap owners enter this affine returned-cell loan.
        let payment = self
            .context
            .original
            .reserve_owned(backing)
            .map_err(|_| fail(7))?;
        Ok(NativeTaskReadyLoan {
            #[cfg(all(test, not(feature = "storage-browser-measurements")))]
            constructor_generation: crate::retained_ingress_allocator::ready_constructor_generation(
            ),
            payment: Some(payment),
            task: Some(self.context.task.retain()),
        })
    }
}
#[cfg(target_os = "macos")]
impl NativeHdfsMetadataTaskContext<'_, '_> {
    /// Actual finite ready/registered branch. Cold directory startup and first
    /// registration need their own complete original-paid source paths; they
    /// cannot fall back to the generic allocating helper from this entrance.
    pub fn acquire_already_registered_ready(
        &self,
        owner: &Arc<Workbench>,
        selection: &ValidatedOperationSelection,
        supervisor: &prisena_format_plugin_host::FormatCapabilitySupervisor,
    ) -> Result<(), SelectedHostError> {
        self.checkpoint()?;
        native_ensure_open(owner)?;
        supervisor
            .validate_reader_range_source(selection)
            .map_err(|_| funding_error(SelectedHostErrorCode::InvalidAuthority))?;
        let _payer_work = self
            .original
            .reserve_owned(std::mem::size_of::<NativeTaskReadyPayer<'_, '_, '_>>())
            .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        let source_work=self.original.reserve_owned(prisena_format_plugin_host::NativePaidReadyWorker::<NativeTaskReadyLoan>::requested_temporary_layout().size())
            .map_err(|_|funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        let payer = NativeTaskReadyPayer {
            context: self,
            selection,
            work: &source_work,
        };
        let ready = supervisor
            .acquire_native_ready_operation(selection, &payer)
            .map_err(|_| funding_error(SelectedHostErrorCode::InvalidState))?;
        self.checkpoint()?;
        // Borrow actual registered identity/route only. No tuple lookup clones,
        // ReadyWorker clone, operation Vec or second handshake is constructed.
        let state = lock(&owner.process.workers.state)?;
        let worker = state
            .workers
            .get(ready.worker_group_id())
            .filter(|worker| {
                worker.binding.worker_group_id == ready.worker_group_id()
                    && worker.binding.entry_reference == ready.entry_reference()
                    && worker.binding.epoch_reference == ready.epoch_reference()
                    && Arc::ptr_eq(&worker.connection, ready.connection())
                    && worker.connection.is_live()
            })
            .ok_or_else(|| funding_error(SelectedHostErrorCode::OwnerMismatch))?;
        let route = state
            .operations
            .values()
            .find(|route| {
                Arc::ptr_eq(&route.connection, &worker.connection)
                    && route.worker.worker_group_id == selection.worker_group_id()
                    && route.worker.entry_reference == selection.entry_reference()
                    && route.declaration.operation_key == selection.operation_key()
                    && route.declaration.function_id == selection.function_id()
                    && route.declaration.class == selection.class()
                    && route.declaration.local_file_read_lease.as_ref()
                        == selection.local_file_read_lease()
            })
            .ok_or_else(|| funding_error(SelectedHostErrorCode::OwnerMismatch))?;
        ensure_worker_policy(&state, route)?;
        drop(state);
        drop(ready); // D's source consumes real Box/fields BEFORE this Task loan
        Ok(())
    }
}

/// Borrowed ONLY after actual canonical Host ACK and same WB Job record. This
/// grants no new current/Source/Job; it binds one already-prepaid native push
/// owner to the actual Host Node outside any WB/funding/watch/payer lock.
#[cfg(target_os = "macos")]
pub struct NativeHdfsMetadataAcceptedJob<'a> {
    job: &'a HostJobHold,
    task: &'a OriginalReaderHostTask,
}
#[cfg(target_os = "macos")]
impl NativeHdfsMetadataAcceptedJob<'_> {
    pub fn requested_layout() -> std::alloc::Layout {
        std::alloc::Layout::new::<Self>()
    }
    pub fn install_observer(
        &self,
        original: &crate::hdfs_account::NativeReaderTestChannelOriginal,
        observer: &mut Option<Box<dyn prisena_format_plugin_host::NativeJobSnapshotObserver>>,
    ) -> Result<(), WorkerConnectionError> {
        super::super::native_preparation_bridge::install_native_metadata_observer(
            self.job, self.task, original, observer,
        )
    }
    pub fn detach_observer(
        &self,
    ) -> Result<prisena_format_plugin_host::NativeJobSnapshotObserverDetach, WorkerConnectionError>
    {
        self.job.detach_native_snapshot_observer()
    }
}

/// Native-private fixed metadata completion on the SAME registered Intention
/// task. Not an IPC DTO, queue, actor, arbitrary Future quote or Source token.
/// The selected concrete source must prepay its full Box/captured graph before
/// construction and unbox/free its actual outer allocation before its loan.
pub trait NativeHdfsMetadataDispatchSink: Send + Sync + 'static {
    /// Real source original retained by the prepaid concrete Channel scope.
    /// A DTO, copied echo, JobRef or a borrowed account cannot supply it.
    #[cfg(target_os = "macos")]
    fn prepared_original(&self) -> &crate::hdfs_account::NativeReaderTestChannelOriginal;
    #[cfg(target_os = "macos")]
    fn take_close_signal(&self) -> Option<NativeHdfsMetadataCloseOwner>;

    /// Existing availability/registration stage on the already registered task;
    /// the callback performs no UI work and may not redispatch a second task.
    fn acquire_and_register(
        &self,
        owner: &Arc<Workbench>,
        selection: &ValidatedOperationSelection,
        context: &NativeHdfsMetadataTaskContext<'_, '_>,
    ) -> Result<(), SelectedHostError>;
    /// The genuine ACK has already installed this exact Job/source/original.
    /// Fill only prepaid fixed PromiseReply/Submitted storage; never make an id.
    fn acknowledged(&self, job: &str) -> Result<(), SelectedHostError>;
    #[cfg(target_os = "macos")]
    fn attach_actual_job(
        &self,
        job: &str,
        actual: &NativeHdfsMetadataAcceptedJob<'_>,
    ) -> Result<(), SelectedHostError>;
    /// Before ACK or after a real producer failure, preserve the real fixed
    /// original-owned outcome. Returning a code is not a retirement proof.
    fn refused(&self, error: &SelectedHostError);
    /// Unknown destruction/callback must poison this same actual original.
    fn poison_original(&self);
    /// Physically consume the concrete Box FIRST, then all actual owned fields,
    /// finally its original loan. This is not an ordinary Box field destructor.
    fn destroy(self: Box<Self>);
}
#[derive(Default)]
struct MetadataSink(Option<Box<dyn NativeHdfsMetadataDispatchSink>>);
impl Drop for MetadataSink {
    fn drop(&mut self) {
        if let Some(sink) = self.0.take() {
            if std::thread::panicking() {
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    sink.poison_original()
                }));
                std::mem::forget(sink);
            } else {
                sink.destroy();
            }
        }
    }
}

/// Affine actual same-input handoff after successful fixed-registry submission
/// AND installation of its original cancellation obligation (or real ACK race
/// disarm). Not an ACK, Job, Ready, Source qualifier, payer or refund receipt.
/// The native input custodian keeps this real Task debt through its consumption.
#[cfg(target_os = "macos")]
pub struct NativeHdfsMetadataInputHandoff {
    task: Option<OriginalReaderHostTask>,
    return_work: Option<crate::hdfs_account::NativeReaderTestLoan>,
}
#[cfg(target_os = "macos")]
impl NativeHdfsMetadataInputHandoff {
    pub fn matches_prepaid_original(
        &self,
        original: &crate::hdfs_account::NativeReaderTestChannelOriginal,
    ) -> bool {
        self.task
            .as_ref()
            .is_some_and(|task| original.matches_actual_task(task))
    }
    pub fn current(&self) -> bool {
        self.task
            .as_ref()
            .is_some_and(|task| task.checkpoint().is_ok())
    }
}
#[cfg(target_os = "macos")]
impl Drop for NativeHdfsMetadataInputHandoff {
    fn drop(&mut self) {
        // The actual returned affine value keeps its own paid control span
        // until the outside receipt custodian frees its Cell. No gap at Core
        // function return, and no returned-value loan hidden in local Work.
        drop(self.task.take());
        drop(self.return_work.take());
    }
}

/// Source-private evidence: actual early Task consumed, actual paid same-source
/// sink checked; created before submission, usable only after registry success.
#[cfg(target_os = "macos")]
pub(crate) struct NativeReaderMetadataHandoff<'a> {
    task: &'a OriginalReaderHostTask,
}
#[cfg(target_os = "macos")]
impl NativeReaderMetadataHandoff<'_> {
    pub(crate) fn matches(&self, task: &OriginalReaderHostTask) -> bool {
        self.task.same_task(task)
    }
    #[cfg(test)]
    pub(crate) fn for_runner_ownership_test(
        task: &OriginalReaderHostTask,
    ) -> NativeReaderMetadataHandoff<'_> {
        NativeReaderMetadataHandoff { task }
    }
}
/// Source-private genuine ACK fact, created only inside the actual Job record
/// installation while the Window/pending owner fence remains locked.
#[cfg(target_os = "macos")]
pub(crate) struct NativeReaderMetadataAcknowledged<'a> {
    task: &'a OriginalReaderHostTask,
}
#[cfg(target_os = "macos")]
impl NativeReaderMetadataAcknowledged<'_> {
    pub(crate) fn matches(&self, task: &OriginalReaderHostTask) -> bool {
        self.task.same_task(task)
    }
    #[cfg(test)]
    pub(crate) fn for_runner_ownership_test(
        task: &OriginalReaderHostTask,
    ) -> NativeReaderMetadataAcknowledged<'_> {
        NativeReaderMetadataAcknowledged { task }
    }
}

pub(crate) struct NativeReaderIntentionCapture {
    pub(crate) task: OriginalReaderHostTask,
    #[cfg(all(feature = "hdfs-reader-test-barriers", target_os = "macos"))]
    pub(crate) reader_test_barrier: Option<crate::host_api::HdfsReaderTestPhase>,
    #[cfg(all(feature = "hdfs-reader-test-barriers", target_os = "macos"))]
    pub(crate) reader_test_withhold_dispatch_ack: bool,
    #[cfg(all(feature = "hdfs-reader-test-barriers", target_os = "macos"))]
    pub(crate) reader_test_channel_prepared: bool,
    owner: std::sync::Weak<Workbench>,
    policy: FrozenHostJobPolicy,
    qualification: SelectedNativeStartupQualification,
    registry: ReaderRegistry,
    metadata: MetadataSink,
    input: NativeReaderIntentionInput,
}

/// Carries the actual values and their original debits through all fallible
/// handoff steps. Declaration order releases values before crediting permits.
struct NativeReaderIntentionInput {
    selection: ValidatedOperationSelection,
    open: String,
    payload: PrivateFormatPayload,
    _bound_selection_backing: Option<Permit>,
    _capture: Permit,
}
#[repr(u8)]
enum SubmittedState {
    Pending,
    FailureOffered,
    Completed,
}

struct SubmittedGuard {
    job: HostJobHold,
    funding: HdfsOpenFundingOwner,
    waiter: Option<prisena_format_plugin_host::NativeReaderReadinessWaiter>,
    deadline: Instant,
    _waiter: Permit,
    state: SubmittedState,
}
struct PreparedGuard(Option<PreparedRecord>);
impl std::ops::Deref for PreparedGuard {
    type Target = PreparedRecord;
    fn deref(&self) -> &Self::Target {
        self.0.as_ref().expect("one actual preparation")
    }
}
impl std::ops::DerefMut for PreparedGuard {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.0.as_mut().expect("one actual preparation")
    }
}
impl Drop for PreparedGuard {
    fn drop(&mut self) {
        if let Some(record) = self.0.take() {
            // The Host consumes actual request/descriptor/custody before any
            // unused native receiver can return its original control payment.
            // Attempted/unknown preparations reject this local-only entrance.
            let _ = record.prepared.retire_never_attempted();
        }
    }
}
impl Drop for SubmittedGuard {
    fn drop(&mut self) {
        match self.state {
            SubmittedState::Completed => return,
            SubmittedState::Pending => self.funding.cancel(),
            SubmittedState::FailureOffered => {}
        }
        let _ = self.job.cancel();
        // Observe the existing pushed terminal/drain event. Deadline/loss is
        // Unknown; independent native role nodes keep every unresolved debit.
        if let (Some(waiter), Some(remaining)) = (
            &mut self.waiter,
            self.deadline.checked_duration_since(Instant::now()),
        ) {
            let _ = waiter.wait_settled(remaining);
        }
    }
}
impl NativeReaderIntentionCapture {
    pub(crate) fn run(
        mut self,
        context: &ReaderRunnerContext<'_>,
    ) -> Result<(), SelectedHostError> {
        let metadata = std::mem::take(&mut self.metadata);
        let sink = metadata
            .0
            .as_deref()
            .ok_or_else(|| funding_error(SelectedHostErrorCode::InvalidState))?;
        let mut failure_offered = false;
        let result = self.run_owned(context, sink, &mut failure_offered);
        if !failure_offered {
            // The descriptive missing result stays separate from reap/zero.
            #[cfg(all(feature = "hdfs-reader-test-barriers", target_os = "macos"))]
            context.finish_test_evidence_if_missing();
            if let Err(error) = result {
                sink.refused(&error);
            }
        }
        // MetadataSink's consuming source destructor frees its actual Box before
        // the same original loan; no extra reply cell/task exists in fixed mode.
        drop(metadata);
        Ok(())
    }
    fn run_owned(
        self,
        context: &ReaderRunnerContext<'_>,
        metadata: &dyn NativeHdfsMetadataDispatchSink,
        failure_offered: &mut bool,
    ) -> Result<(), SelectedHostError> {
        // Upgrade only on the SAME registered Task stack. A missing owner is
        // refusal, never proof that cancellation, join or native debt retired.
        let owner = self
            .owner
            .upgrade()
            .ok_or_else(|| funding_error(SelectedHostErrorCode::InvalidState))?;
        context
            .check_original(self.task.original())
            .map_err(|_| funding_error(SelectedHostErrorCode::OwnerMismatch))?;
        {
            let _view_fee = self
                .task
                .original()
                .reserve_owned(std::mem::size_of::<NativeHdfsMetadataTaskContext<'_, '_>>())
                .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
            let view = NativeHdfsMetadataTaskContext {
                context,
                original: self.task.original(),
                #[cfg(target_os = "macos")]
                task: &self.task,
            };
            metadata.acquire_and_register(&owner, &self.input.selection, &view)?;
        }
        let route = owner
            .process
            .workers
            .native_route_provider_open(&self.input.selection, &self.task)?;
        let input = owner
            .prepare_native_hdfs_source_qualified(
                &self.input.selection,
                &route,
                &self.input.open,
                self.qualification,
                context,
            )?
            .into_metadata()?;
        let captures = owner
            .process
            .captures
            .get()
            .and_then(|result| result.as_ref().ok())
            .ok_or_else(|| funding_error(SelectedHostErrorCode::InvalidState))?;
        let sealed = input.seal(captures.kernel.store(), context)?;
        let request = super::native_request::NativeOwnedHostJobRequest::new(
            &self.task,
            &owner,
            &route,
            &self.input.open,
            sealed.request_correlation(),
            self.input.payload,
        )?;
        let mut native = sealed.prepare(request, self.policy, &route.connection, context)?;
        let source = DelegatedSource::reader(native.source.clone());
        let prepared = native
            .prepared
            .take()
            .ok_or_else(|| funding_error(SelectedHostErrorCode::RequestConflict))?;
        let mut record = PreparedGuard(Some(owner.native_prepared_record(
            &self.input.open,
            &route,
            (prepared, source),
            &native.funding,
            self.policy,
            &self.task,
        )?));
        let _transfer = native
            .transfer
            .begin_metadata_delivery(&native.source)
            .map_err(|_| funding_error(SelectedHostErrorCode::OwnerMismatch))?;
        let _submission = native
            .funding
            .begin_submission(&record.prepared, &route.connection)?;
        context
            .check_original(self.task.original())
            .map_err(|_| funding_error(SelectedHostErrorCode::InvalidState))?;
        #[cfg(target_os = "macos")]
        let _accepted_view_work = self
            .task
            .original()
            .reserve_owned(
                NativeHdfsMetadataAcceptedJob::requested_layout()
                    .size()
                    .checked_add(std::mem::size_of::<
                        prisena_format_plugin_host::NativeJobSnapshotObserverInstallRefused,
                    >())
                    .ok_or_else(|| funding_error(SelectedHostErrorCode::CapacityExceeded))?,
            )
            .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        #[cfg(all(feature = "hdfs-reader-test-barriers", target_os = "macos"))]
        let cleanup_plan = self
            .reader_test_withhold_dispatch_ack
            .then(|| super::native_cleanup::NativeMetadataCleanupPlan::prepare(&self.task))
            .transpose()?;
        let job_payment = HostJobHold::prepay(self.task.original())?;
        let waiter_payment = self
            .task
            .original()
            .reserve_owned(
                prisena_format_plugin_host::NativeReaderReadinessWaiter::requested_layout().size(),
            )
            .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        let job = HostJobHold::native(
            route
                .connection
                .submit_on_channel(&record.prepared)
                .map_err(native_worker_error)?,
            job_payment,
        );
        let mut submitted = SubmittedGuard {
            job: job.clone(),
            funding: native.funding.clone(),
            waiter: None,
            deadline: self.task.deadline(),
            _waiter: waiter_payment,
            state: SubmittedState::Pending,
        };
        submitted.waiter = Some(
            job.reader_readiness_waiter(&native.retirement_source)
                .map_err(native_worker_error)?,
        );
        native
            .funding
            .submitted(&record.prepared, &route.connection, &job)?;
        // The actual ACK has bound the native receiver before this record or
        // response exposes the SAME Job. Native custody is no Session payer.
        record.hdfs_funding = None;
        let id = owner.record_native_submission(
            &record,
            job.clone(),
            &native.funding,
            Some(&self.task),
        )?;
        #[cfg(all(feature = "hdfs-reader-test-barriers", target_os = "macos"))]
        if let Some(reference) = context
            .test_job_reference(self.task.original())
            .map_err(|_| funding_error(SelectedHostErrorCode::InvalidAuthority))?
        {
            let mut state = lock(&owner.state)?;
            let mut actual = state
                .job_mut(&id)
                .filter(|actual| actual.channel_job.same(&job))
                .ok_or_else(|| funding_error(SelectedHostErrorCode::OwnerMismatch))?;
            actual.reader_test_controller = Some(reference);
        }
        // Historical Worker/Host acceptance precedes native ACK delivery.
        // A later canceled/closed/failed WebView cannot un-mint this real Job.
        #[cfg(all(feature = "hdfs-reader-test-barriers", target_os = "macos"))]
        context
            .mark_test_evidence_job_submitted(self.task.original())
            .map_err(|_| funding_error(SelectedHostErrorCode::InvalidAuthority))?;
        #[cfg(all(feature = "hdfs-reader-test-barriers", target_os = "macos"))]
        let cleanup_owner = cleanup_plan.as_ref().map(|_| owner.clone());
        let mut ack_prepared = false;
        let result = (|| {
            metadata.acknowledged(&id)?;
            ack_prepared = true;
            #[cfg(target_os = "macos")]
            metadata.attach_actual_job(
                &id,
                &NativeHdfsMetadataAcceptedJob {
                    job: &job,
                    task: &self.task,
                },
            )?;
            // Continue on this SAME registered blocking task; only real reap
            // and current source can permit the ordinary metadata completion.
            super::native_execution::run(owner, native, job, self.task, self.registry, context)
        })();
        match &result {
            Ok(()) => submitted.state = SubmittedState::Completed,
            Err(error) if ack_prepared => {
                submitted.funding.stop_after_accepted_failure();
                #[cfg(all(feature = "hdfs-reader-test-barriers", target_os = "macos"))]
                context.finish_test_evidence_if_missing();
                // The live recipient must receive the paid failure before
                // withheld-ACK cleanup can wait for its terminal generation to
                // retire. On the ordinary path this also precedes Worker cancel.
                metadata.refused(error);
                submitted.state = SubmittedState::FailureOffered;
                *failure_offered = true;
            }
            Err(_) => {}
        }
        #[cfg(all(feature = "hdfs-reader-test-barriers", target_os = "macos"))]
        if let (Some(plan), Some(owner)) = (cleanup_plan, cleanup_owner) {
            match plan.finish(&owner, &submitted.job, context, ack_prepared) {
                Ok(()) => {
                    // The actual Released response already discarded even a
                    // fast completed result/Session. Do not enqueue a second
                    // unfunded DTO-cloning Drop release/cancel.
                    submitted.state = SubmittedState::Completed;
                    return result;
                }
                Err(error) => {
                    context.withheld_ack_cleanup_unknown();
                    let _ = owner.signal_native_hdfs_reader_test_reached(plan.original_account());
                    // Retain the real Job/funding/waiter and issued cleanup
                    // debt intact. Existing epoch failure drives actual reap;
                    // neither timeout nor a queue reply is called Released.
                    submitted.job.fence_native_cleanup_epoch();
                    std::mem::forget(submitted);
                    std::mem::forget(plan);
                    return Err(error);
                }
            }
        }
        result
    }
}

impl Workbench {
    fn native_prepared_record(
        &self,
        open: &str,
        route: &RoutedOperation,
        (prepared, source): (PreparedHostJob, DelegatedSource),
        funding: &HdfsOpenFundingOwner,
        policy: FrozenHostJobPolicy,
        task: &OriginalReaderHostTask,
    ) -> Result<PreparedRecord, SelectedHostError> {
        let prepared = super::native_metadata::UnusedPrepared::new(prepared);
        funding.current()?;
        let mut state = lock(&self.state)?;
        if self.closed.load(Ordering::Acquire)
            || state
                .revoked_connection_revisions
                .contains(funding.revision())
        {
            return Err(funding_error(SelectedHostErrorCode::InvalidState));
        }
        let _custody_work = task
            .original()
            .reserve_owned(Layout::new::<super::native_record_copy::NativeRecordCustody>().size())
            .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        let custody =
            super::native_record_copy::NativeRecordCustody::issue(task, funding, &prepared, route)?;
        // Exact native constructors replace formatting's unspecified growth.
        let policy_bytes = policy_revision_len(policy.document_revision());
        let host_id_bytes = "job-handle".len() + 1 + 36;
        let payment = custody.prepare_record(route, open, policy_bytes, host_id_bytes)?;
        let host_job_id = native_private_identity("job-handle")?;
        let open_request_id = Some(copy_id(open)?);
        let copied_route = super::native_route::copy_route(route)?;
        let copied_source = source.clone();
        let job_policy_revision = native_policy_revision(policy.document_revision(), policy_bytes)?;
        let opening = state
            .openings
            .get_mut(open)
            .filter(|opening| {
                opening.source.is_none()
                    && opening.prepared_sequence.is_none()
                    && opening.route.can_bind(route)
                    && opening
                        .hdfs_funding
                        .as_ref()
                        .is_some_and(|actual| actual.0.same(&funding.0))
                    && opening.source_reference == source.source_reference()
            })
            .ok_or_else(|| funding_error(SelectedHostErrorCode::OwnerMismatch))?;
        // Install the actual invoice/custody before publishing either copied
        // graph. The opening keeps the same funding root through attachment.
        let mut pending = funding.0.state()?;
        if pending.native_record_custody.is_some() || pending.native_preparation_payment.is_some() {
            return Err(funding_error(SelectedHostErrorCode::RequestConflict));
        }
        pending.native_record_custody = Some(custody);
        pending.native_preparation_payment = Some(payment);
        let opening_route = Box::new(super::native_route::copy_route(route)?);
        opening.route = OpeningRoute::Bound(opening_route);
        opening.source = Some(copied_source);
        opening.prepared_sequence = Some(prepared.sequence());
        Ok(PreparedRecord {
            host_job_id,
            route: copied_route,
            prepared: prepared.take(),
            worker_session_id: None,
            session_handle: None,
            open_request_id,
            source: Some(source),
            query_settings: None,
            job_policy_revision,
            job_policy: policy.values(),
            generation: None,
            capture: None,
            hdfs_funding: Some(funding.clone()),
        })
    }
    fn record_native_submission(
        &self,
        record: &PreparedRecord,
        job: HostJobHold,
        funding: &HdfsOpenFundingOwner,
        metadata_task: Option<&OriginalReaderHostTask>,
    ) -> Result<String, SelectedHostError> {
        if !job.belongs_to_connection(&record.route.connection)
            || !job.was_submitted_from(&record.prepared)
        {
            return Err(funding_error(SelectedHostErrorCode::OwnerMismatch));
        }
        let mut state = lock(&self.state)?;
        ensure_source_not_revoked(record.source.as_ref(), &state.revoked_connection_revisions)?;
        let open = record
            .open_request_id
            .as_deref()
            .ok_or_else(|| funding_error(SelectedHostErrorCode::OwnerMismatch))?;
        if self.closed.load(Ordering::Acquire)
            || !state.openings.get(open).is_some_and(|opening| {
                opening.prepared_sequence == Some(record.prepared.sequence())
                    && opening.route.is_bound_to(&record.route)
                    && opening.source_reference
                        == record
                            .source
                            .as_ref()
                            .map(DelegatedSource::source_reference)
                            .unwrap_or_default()
            })
        {
            return Err(funding_error(SelectedHostErrorCode::InvalidState));
        }
        let task =
            metadata_task.ok_or_else(|| funding_error(SelectedHostErrorCode::InvalidAuthority))?;
        if !task.belongs_to(funding.0.original_job()) {
            return Err(funding_error(SelectedHostErrorCode::OwnerMismatch));
        }
        let worker_job_id = job
            .job()
            .job_id
            .as_deref()
            .filter(|id| valid_id(id))
            .ok_or_else(|| funding_error(SelectedHostErrorCode::OwnerMismatch))?;
        // Check all existing ordinary and native Jobs before taking this same
        // funding mutex. A native record never needs an ordinary map node.
        if state.job_contains(&record.host_job_id)
            || state.jobs().any(|existing| {
                existing.worker_job_id == worker_job_id
                    && same_worker_epoch(&existing.route, &record.route)
            })
        {
            return Err(funding_error(SelectedHostErrorCode::RequestConflict));
        }
        let mut pending = funding.0.state()?;
        if pending.native_job.is_some() || pending.stopped {
            return Err(funding_error(SelectedHostErrorCode::RequestConflict));
        }
        #[cfg(target_os = "macos")]
        if pending
            .early_reader_input
            .as_ref()
            .is_none_or(|early| !early.prepared || early.task.is_some() || early.acknowledged)
        {
            return Err(funding_error(SelectedHostErrorCode::InvalidState));
        }
        let custody = pending
            .native_record_custody
            .as_ref()
            .ok_or_else(|| funding_error(SelectedHostErrorCode::InvalidState))?;
        let payment = custody.submit_record(record, worker_job_id)?;
        let id = copy_id(&record.host_job_id)?;
        let stored_id = copy_id(&record.host_job_id)?;
        let opening_id = copy_id(&record.host_job_id)?;
        let actual_record = JobRecord {
            #[cfg(target_os = "macos")]
            native_metadata: None,
            #[cfg(all(feature = "hdfs-reader-test-barriers", target_os = "macos"))]
            reader_test_controller: None,
            worker_job_id: copy_id(worker_job_id)?,
            route: super::native_route::copy_route(&record.route)?,
            channel_job: job,
            settled: false,
            terminal_observed_at: None,
            last_snapshot: None,
            generation_publication_fenced: false,
            fetched_result: None,
            evidence: None,
            result_validated: false,
            result_settled: false,
            settlement_in_flight: false,
            settlement_gate: Arc::new(Mutex::new(())),
            worker_session_id: None,
            session_handle: None,
            open_request_id: record.open_request_id.as_deref().map(copy_id).transpose()?,
            pending_session_handle: None,
            source: record.source.clone(),
            credential_readiness: CredentialReadiness::Unclaimed,
            query_settings: None,
            job_policy_revision: copy_id(&record.job_policy_revision)?,
            job_policy: record.job_policy,
            generation: None,
            capture: None,
            // These MUST stay empty inside their own funding State.
            hdfs_funding: None,
        };
        #[cfg(target_os = "macos")]
        let (facts, cancellation) = {
            let early = pending
                .early_reader_input
                .as_mut()
                .expect("checked original early slot");
            early.acknowledged = true;
            (
                Some(super::native_records::NativeJobFacts {
                    sequence: record.prepared.sequence(),
                    channel_ended: early.channel_ended,
                    close: early.native_metadata_close.take(),
                }),
                early.cancellation.take(),
            )
        };
        #[cfg(not(target_os = "macos"))]
        let facts = Some(super::native_records::NativeJobFacts {
            sequence: record.prepared.sequence(),
            channel_ended: false,
        });
        pending.native_job = Some(super::native_records::NativeStoredJob {
            id: stored_id,
            record: Some(actual_record),
            facts,
            output: Default::default(),
            _payment: Some(payment),
        });
        if let Some(opening) = state.openings.get_mut(open) {
            opening.job_id = Some(opening_id);
            opening.capture_preparation.take();
        }
        drop(pending);
        drop(state);
        #[cfg(target_os = "macos")]
        if let Some(cancellation) = cancellation {
            cancellation
                .acknowledge(&NativeReaderMetadataAcknowledged { task })
                .map_err(|_| funding_error(SelectedHostErrorCode::OwnerMismatch))?;
        }
        Ok(id)
    }
    pub fn is_pending_hdfs_target(
        &self,
        target: &FormatJobTarget,
    ) -> Result<bool, SelectedHostError> {
        let state = lock(&self.state)?;
        Ok(match target {
            FormatJobTarget::Opening { open_request_id } => state
                .openings
                .get(open_request_id)
                .is_some_and(|opening| opening.hdfs_funding.is_some() && opening.source.is_none()),
            _ => false,
        })
    }
    /// Finite native empty-payload Open. Borrowed predicates came from the
    /// actual authorized native input; no owned dispatch DTO/macro Task exists.
    /// The factory must prepay its concrete sink/Channel graph from this exact
    /// early Task. All acquisition/registration runs on the existing Intention.
    #[cfg(target_os = "macos")]
    pub fn dispatch_native_hdfs_metadata_input<R: ReaderRegistryAccess>(
        self: &Arc<Self>,
        (matches_open, matches_operation): (impl Fn(&str) -> bool, impl Fn(&str) -> bool),
        (phase, withhold_dispatch_ack): (Option<crate::host_api::HdfsReaderTestPhase>, bool),
        minimum: crate::hdfs_account::NativeInputMinimumQuote,
        policy: FrozenHostJobPolicy,
        (runners, registry): (&HdfsReaderRunners, R),
        build: impl FnOnce(
            crate::hdfs_account::NativeInputMinimumPayer,
            Option<crate::hdfs_account::NativeReaderTestChannelAdoptionPayer>,
        ) -> Result<
            Option<Box<dyn NativeHdfsMetadataDispatchSink>>,
            NativeHdfsInputFailure,
        >,
    ) -> Result<Option<NativeHdfsMetadataInputHandoff>, NativeHdfsInputFailure> {
        let (_prepared_funding, sink) = self.prepare_fixed_metadata_input(
            &matches_open,
            &matches_operation,
            phase,
            withhold_dispatch_ack,
            minimum,
            build,
        )?;
        let Some(sink) = sink else {
            return Ok(None);
        };
        let mut metadata = MetadataSink(Some(sink));
        (|| {
            if self.closed.load(Ordering::Acquire) {
                return Err(NativeHdfsInputFailure::Unavailable);
            }
            let qualification = crate::hdfs_reader_startup::inspect_selected()
                .require_complete()
                .map_err(|_| NativeHdfsInputFailure::Unavailable)?;
            // The sink is already paid. Take only this real pending record and
            // the same burned early Task; do not clone its validated selection.
            let (funding, task, input) = {
                let mut state = self
                    .state
                    .lock()
                    .map_err(|_| NativeHdfsInputFailure::Unavailable)?;
                let mut candidates = state
                    .openings
                    .iter_mut()
                    .filter(|(open, _)| matches_open(open));
                let (open, opening) = candidates
                    .next()
                    .ok_or(NativeHdfsInputFailure::OwnerMismatch)?;
                if candidates.next().is_some() || opening.source.is_some() {
                    return Err(NativeHdfsInputFailure::OwnerMismatch);
                }
                let funding = opening
                    .hdfs_funding
                    .as_ref()
                    .filter(|funding| {
                        funding.identity().window == self.window_id
                            && funding.identity().open == *open
                    })
                    .cloned()
                    .ok_or(NativeHdfsInputFailure::OwnerMismatch)?;
                if funding.0.original_job().checkpoint().is_err() {
                    return Err(NativeHdfsInputFailure::Unavailable);
                }
                let mut pending = funding
                    .0
                    .state
                    .as_ref()
                    .expect("actual original state")
                    .lock()
                    .map_err(|_| NativeHdfsInputFailure::Unavailable)?;
                if pending.stopped
                    || pending.remote_attempted
                    || !matches!(pending.custody, Custody::Pending)
                    || !matches!(pending.phase, Phase::Accepted)
                {
                    return Err(NativeHdfsInputFailure::Unavailable);
                }
                let State {
                    early_reader_input,
                    bound_selection,
                    ..
                } = &mut *pending;
                let early = early_reader_input
                    .as_mut()
                    .filter(|early| {
                        early.phase == phase
                            && early.withhold_dispatch_ack == withhold_dispatch_ack
                            && early.prepared
                            && early.cancellation.is_none()
                            && !early.acknowledged
                    })
                    .ok_or(NativeHdfsInputFailure::Conflict)?;
                let task = early
                    .task
                    .as_ref()
                    .ok_or(NativeHdfsInputFailure::Conflict)?;
                let _original_work = task
                    .original()
                    .reserve_owned(std::mem::size_of::<
                        crate::hdfs_account::NativeReaderTestChannelOriginal,
                    >())
                    .map_err(|_| NativeHdfsInputFailure::Capacity)?;
                let actual_original =
                    crate::hdfs_account::NativeReaderTestChannelOriginal::from_actual_task(task);
                if !metadata
                    .0
                    .as_ref()
                    .expect("one paid native sink")
                    .prepared_original()
                    .is_same_task_source(&actual_original)
                {
                    return Err(NativeHdfsInputFailure::OwnerMismatch);
                }
                let selection = super::native_input::native_metadata_selection(
                    &opening.route,
                    bound_selection.as_ref(),
                    &matches_operation,
                )
                .ok_or(NativeHdfsInputFailure::OwnerMismatch)?;
                let backing_bytes = if let Some(retained) = bound_selection.as_ref() {
                    if !retained.backing.belongs_to(task.original()) {
                        return Err(NativeHdfsInputFailure::OwnerMismatch);
                    }
                    0
                } else {
                    let _quote_work = task
                        .original()
                        .reserve_owned(
                            ValidatedOperationSelection::native_ownership_quote_layout().size(),
                        )
                        .map_err(|_| NativeHdfsInputFailure::Capacity)?;
                    selection
                        .native_ownership_quote()
                        .ok()
                        .and_then(|quote| quote.backing_bytes())
                        .ok_or(NativeHdfsInputFailure::Capacity)?
                };
                let bytes = std::mem::size_of::<NativeReaderIntentionCapture>()
                    .checked_add(backing_bytes)
                    .and_then(|bytes| bytes.checked_add(open.len()))
                    .and_then(|bytes| bytes.checked_add(2))
                    .ok_or(NativeHdfsInputFailure::Capacity)?;
                let capture = task
                    .original()
                    .reserve_owned(bytes)
                    .map_err(|_| NativeHdfsInputFailure::Capacity)?;
                let mut open_bytes = vec![0; open.len()];
                open_bytes.copy_from_slice(open.as_bytes());
                let open = String::from_utf8(open_bytes)
                    .map_err(|_| NativeHdfsInputFailure::Unavailable)?;
                let payload = PrivateFormatPayload(vec![b'{', b'}']);
                let (selection, selection_backing) = if let Some(retained) = bound_selection.take()
                {
                    (retained.selection, Some(retained.backing))
                } else {
                    let OpeningRoute::AwaitingProvider(provider) = &mut opening.route else {
                        return Err(NativeHdfsInputFailure::OwnerMismatch);
                    };
                    (
                        provider
                            .validated_selection
                            .take()
                            .ok_or(NativeHdfsInputFailure::OwnerMismatch)?,
                        None,
                    )
                };
                let input = NativeReaderIntentionInput {
                    selection,
                    open,
                    payload,
                    _bound_selection_backing: selection_backing,
                    _capture: capture,
                };
                let task = early.task.take().expect("same actual early Task");
                drop(pending);
                (funding, task, input)
            };
            let _handoff_work = task
                .original()
                .reserve_owned(std::mem::size_of::<(
                    OriginalReaderHostTask,
                    NativeReaderMetadataHandoff<'_>,
                )>())
                .map_err(|_| NativeHdfsInputFailure::Capacity)?;
            let handoff_task = task.retain();
            let return_work = task
                .reserve_reader_test_native(
                    std::alloc::Layout::new::<NativeHdfsMetadataInputHandoff>(),
                    0,
                )
                .map_err(|_| NativeHdfsInputFailure::Capacity)?;
            let registry = ReaderRegistry::new(registry, task.original())
                .map_err(|_| NativeHdfsInputFailure::Capacity)?;
            // No Workbench/funding lock crosses submission. Refusal can destroy
            // its real queued sink/Scope, which may reenter native finalization.
            let request = runners
                .dispatch_intention(NativeReaderIntentionCapture {
                    task,
                    #[cfg(feature = "hdfs-reader-test-barriers")]
                    reader_test_barrier: phase,
                    #[cfg(feature = "hdfs-reader-test-barriers")]
                    reader_test_withhold_dispatch_ack: withhold_dispatch_ack,
                    #[cfg(feature = "hdfs-reader-test-barriers")]
                    reader_test_channel_prepared: true,
                    owner: Arc::downgrade(self),
                    input,
                    policy,
                    qualification,
                    registry,
                    metadata: MetadataSink(metadata.0.take()),
                })
                .map_err(|_| NativeHdfsInputFailure::Unavailable)?;
            let cancellation = request
                .transfer_native_metadata_cancel(&NativeReaderMetadataHandoff {
                    task: &handoff_task,
                })
                .map_err(|_| NativeHdfsInputFailure::OwnerMismatch)?;
            let mut pending = funding
                .0
                .state
                .as_ref()
                .expect("actual original state")
                .lock()
                .map_err(|_| NativeHdfsInputFailure::Unavailable)?;
            if pending.stopped {
                drop(pending);
                drop(cancellation);
                return Err(NativeHdfsInputFailure::Unavailable);
            }
            let early = pending
                .early_reader_input
                .as_mut()
                .filter(|early| {
                    early.task.is_none() && early.prepared && early.cancellation.is_none()
                })
                .ok_or(NativeHdfsInputFailure::Conflict)?;
            if early.acknowledged {
                // The real task won the race and already stored its genuine
                // ACK fact; never fabricate a Job for a mere queue transfer.
                drop(pending);
                cancellation
                    .acknowledge(&NativeReaderMetadataAcknowledged {
                        task: &handoff_task,
                    })
                    .map_err(|_| NativeHdfsInputFailure::OwnerMismatch)?;
            } else {
                early.cancellation = Some(cancellation);
            }
            Ok(Some(NativeHdfsMetadataInputHandoff {
                task: Some(handoff_task),
                return_work: Some(return_work),
            }))
        })()
    }
}

#[cfg(test)]
enum ProbeMode {
    #[cfg(all(
        feature = "hdfs-reader-test-barriers",
        target_os = "macos",
        not(feature = "storage-browser-measurements")
    ))]
    ReadyPayment {
        supervisor: Arc<prisena_format_plugin_host::FormatCapabilitySupervisor>,
        selection: ValidatedOperationSelection,
    },
    Refusal,
    CallerGone,
    Panic {
        actual_task: Arc<Mutex<Option<tokio::native_current_funding::NativeSendTaskOrigin>>>,
        release: Arc<std::sync::atomic::AtomicBool>,
    },
    WindowClosed,
}
#[cfg(test)]
pub(crate) struct NativeAckProbe {
    pub(crate) task: OriginalReaderHostTask,
    _reading: ReadingOperationAccount,
    sender: ReplySender<()>,
    started: Arc<Notify>,
    owner: Arc<Workbench>,
    mode: ProbeMode,
}
#[cfg(test)]
impl NativeAckProbe {
    pub(crate) fn run(self, context: &ReaderRunnerContext<'_>) -> Result<(), SelectedHostError> {
        context
            .check_original(self.task.original())
            .map_err(|_| funding_error(SelectedHostErrorCode::OwnerMismatch))?;
        if let ProbeMode::Panic { actual_task, .. } = &self.mode {
            // Safe test-only source adapter verifies the actual registered
            // runtime/thread and prior payment; this forbid(unsafe_code) caller
            // receives only the real retained Task reference, never a receipt.
            let actual = context
                .test_actual_send_task_origin()
                .expect("actual native ACK blocking Task");
            *actual_task.lock().unwrap() = Some(actual);
        }
        self.started.notify_one();
        match self.mode {
            #[cfg(all(
                feature = "hdfs-reader-test-barriers",
                target_os = "macos",
                not(feature = "storage-browser-measurements")
            ))]
            ProbeMode::ReadyPayment {
                supervisor,
                selection,
            } => {
                type Ready = prisena_format_plugin_host::NativePaidReadyWorker<NativeTaskReadyLoan>;
                let account = self.task.original();
                let _view_fee = account
                    .reserve_owned(std::mem::size_of::<NativeHdfsMetadataTaskContext<'_, '_>>())
                    .unwrap();
                let view = NativeHdfsMetadataTaskContext {
                    context,
                    original: account,
                    task: &self.task,
                };
                let work_size = Ready::requested_temporary_layout().size();
                assert!(work_size > 1);
                let actual_work = account.reserve_owned(work_size).unwrap();
                let under_work = account.reserve_owned(work_size - 1).unwrap();
                let foreign = tests::original();
                let foreign_work = foreign
                    .preparation_account()
                    .reserve_owned(work_size)
                    .unwrap();
                for work in [&under_work, &foreign_work] {
                    let payer = NativeTaskReadyPayer {
                        context: &view,
                        selection: &selection,
                        work,
                    };
                    let before = account.snapshot().live;
                    let generation =
                        crate::retained_ingress_allocator::begin_ready_constructor_watch();
                    let allocations = crate::retained_ingress_allocator::allocations();
                    assert!(
                        supervisor
                            .acquire_native_ready_operation(&selection, &payer)
                            .is_err()
                    );
                    assert_eq!(
                        crate::retained_ingress_allocator::allocations(),
                        allocations,
                        "foreign/underpaid prior Work refuses before any new String/ReadyCell/loan constructor"
                    );
                    assert_eq!(
                        account.snapshot().live,
                        before,
                        "refusal creates no Job, newReady fee or credit"
                    );
                    crate::retained_ingress_allocator::end_ready_constructor_watch(generation, 0);
                }
                let payer = NativeTaskReadyPayer {
                    context: &view,
                    selection: &selection,
                    work: &actual_work,
                };
                let before = account.snapshot().live;
                let generation = crate::retained_ingress_allocator::begin_ready_constructor_watch();
                let ready=supervisor.acquire_native_ready_operation(&selection,&payer).unwrap_or_else(|error|panic!("actual Ready payment rejected at static stage {} (1=context,2=array,3=shape,4=entry,5=priorWork,6=sum,7=reserve): {error:?}",READY_PAYMENT_FAILURE_STAGE.load(Ordering::SeqCst)));
                assert_eq!(ready.entry_reference(), selection.entry_reference());
                assert_eq!(ready.worker_group_id(), selection.worker_group_id());
                assert!(
                    account.snapshot().live.bytes > before.bytes,
                    "real three Strings/Cell hold genuine original Task fee"
                );
                drop(ready);
                assert_eq!(
                    account.snapshot().live,
                    before,
                    "actual returned Ready is consumed before its loan returns"
                );
                crate::retained_ingress_allocator::end_ready_constructor_watch(generation, 4);
                let generation = crate::retained_ingress_allocator::begin_ready_constructor_watch();
                let ready=supervisor.acquire_native_ready_operation(&selection,&payer).unwrap_or_else(|error|panic!("actual Ready payment rejected at static stage {} (1=context,2=array,3=shape,4=entry,5=priorWork,6=sum,7=reserve): {error:?}",READY_PAYMENT_FAILURE_STAGE.load(Ordering::SeqCst)));
                account.close_admission();
                let held = account.snapshot().live;
                assert!(
                    supervisor
                        .acquire_native_ready_operation(&selection, &payer)
                        .is_err()
                );
                assert_eq!(
                    account.snapshot().live,
                    held,
                    "closed original cannot reprice or retire issued Ready"
                );
                drop(ready);
                assert_eq!(account.snapshot().live, before);
                crate::retained_ingress_allocator::end_ready_constructor_watch(generation, 4);
                drop(foreign_work);
                drop(foreign);
                drop(under_work);
                drop(actual_work);
                self.sender.0.publish(Ok(()))?;
            }
            ProbeMode::Refusal => {
                self.sender
                    .0
                    .publish(Err(funding_error(SelectedHostErrorCode::OwnerMismatch)))?;
            }
            ProbeMode::CallerGone => {
                let _ = context.test_wait(self.sender.0.wait());
            }
            ProbeMode::Panic { release, .. } => {
                while !release.load(Ordering::Acquire) {
                    std::thread::yield_now();
                }
                panic!("injected native ACK producer panic");
            }
            ProbeMode::WindowClosed => {
                self.owner.shutdown()?;
                assert!(!self.owner.hdfs_owner_current());
                self.sender
                    .0
                    .publish(Err(funding_error(SelectedHostErrorCode::InvalidState)))?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection_registry::hdfs_access::{
        reader_runner::selected_runner_bytes, supervisor::process::HdfsHostRuntime,
        tests::TEST_LOCK,
    };
    use prisena_format_plugin_contract::hdfs_reader::Budget;
    pub(super) fn original() -> ReadingOperationAccount {
        let start = Instant::now();
        HdfsAggregate::global()
            .begin_reading_operation(
                FrozenReadingOperation::freeze(
                    start,
                    start + Duration::from_secs(60),
                    Budget {
                        operation: Operation::Open,
                        live_bytes: 8 * 1024 * 1024,
                        kerberos_bytes: 1024 * 1024,
                        decoded_dn_bytes: 1024,
                        socket_stream_bytes: 4096,
                        final_control_stream_bytes: 1024,
                        ipc_live_bytes: 1024 * 1024,
                        logical_calls_and_segments: 4,
                        physical_attempts: 4,
                        namenode_channels: 1,
                        datanode_attempts: 1,
                        queued_operations: 2,
                        owned_tasks: 2,
                        final_control_calls: 1,
                        final_control_attempts: 1,
                    },
                )
                .unwrap(),
            )
            .unwrap()
    }
    #[test]
    fn actual_registered_ack_producer_refusal_panic_window_close_and_caller_gone_wake_and_join() {
        // This is a verified unsupported-backend contract branch, not positive native evidence.
        let supported = {
            let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
            crate::connection_registry::hdfs_access::supervisor::process::HdfsHostRuntime::test_native_backend_or_verify_unsupported()
        };
        if !supported {
            println!(
                "NATIVE_COMPONENT_UNSUPPORTED_VERIFIED test=actual_registered_ack_producer_refusal_panic_window_close_and_caller_gone_wake_and_join"
            );
            return;
        }
        const CASE: &str = "PRISENA_NATIVE_ACK_FINANCIAL_MODE";
        let Ok(case) = std::env::var(CASE) else {
            let name = concat!(
                module_path!(),
                "::actual_registered_ack_producer_refusal_panic_window_close_and_caller_gone_wake_and_join"
            );
            let name = name.split_once("::").unwrap().1;
            for mode in ["refusal", "panic", "window-closed", "caller-gone"] {
                let log_path = std::env::temp_dir().join(format!(
                    "prisena-native-ack-{}-{mode}.log",
                    std::process::id()
                ));
                let log = std::fs::File::create(&log_path).unwrap();
                let mut child = std::process::Command::new(std::env::current_exe().unwrap())
                    .args(["--exact", name, "--nocapture", "--test-threads=1"])
                    .env(CASE, mode)
                    .stdout(log.try_clone().unwrap())
                    .stderr(log)
                    .spawn()
                    .unwrap();
                assert!(child.id() > 0);
                let deadline = Instant::now() + Duration::from_secs(10);
                let status = loop {
                    if let Some(status) = child.try_wait().unwrap() {
                        break status;
                    }
                    if Instant::now() >= deadline {
                        child.kill().unwrap();
                        let _ = child.wait().unwrap(); // real timed-out PID reap
                        let output = std::fs::read_to_string(&log_path).unwrap();
                        let _ = std::fs::remove_file(&log_path);
                        panic!("actual ACK {mode} exceeded child deadline: {output}");
                    }
                    std::thread::sleep(Duration::from_millis(5));
                };
                let output = std::fs::read_to_string(&log_path).unwrap();
                std::fs::remove_file(&log_path).unwrap();
                assert!(status.success(), "actual ACK {mode}: {output}");
                assert!(
                    output.contains(&format!("ACK_FINANCIAL_MODE_VERIFIED mode={mode}")),
                    "no zero-filter/unfinished child success: {output}"
                );
            }
            return;
        };
        // A genuine owning panic deliberately preserves unknown whole Task
        // debt in its own real process; all three clean modes still must refund.
        let _serial = TEST_LOCK.blocking_lock();
        let runtime = HdfsHostRuntime::test_new_prepaid_native_component().unwrap();
        let runners = runtime.reader_runners();
        let panic_task = Arc::new(Mutex::new(None));
        let panic_release = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let panicking = case == "panic";
        let gone = case == "caller-gone";
        let mode = match case.as_str() {
            "refusal" => ProbeMode::Refusal,
            "panic" => ProbeMode::Panic {
                actual_task: panic_task.clone(),
                release: panic_release.clone(),
            },
            "window-closed" => ProbeMode::WindowClosed,
            "caller-gone" => ProbeMode::CallerGone,
            _ => panic!("unknown isolated ACK financial mode"),
        };
        let (account, expected) = runtime
            .block_on(async {
                let mut reading = original();
                let account = reading.preparation_account().clone();
                let baseline = account.snapshot().live;
                let task = reading.test_reserve_reader_intention_task(selected_runner_bytes().unwrap()).unwrap();
                let original_task_debt = account.snapshot().live;
                assert_eq!(original_task_debt.tasks, baseline.tasks + 1);
                assert_eq!(original_task_debt.queued_operations, baseline.queued_operations + 1);
                let reply = Reply::new(&task).unwrap();
                let mut caller = CallerGuard { reply: reply.retain(), accepted: false };
                let started = Arc::new(Notify::new());
                let process = Arc::new(ProcessWorkbenchRuntime::default());
                let owner = Arc::new(process.create_workbench("native-ack-cell-test").unwrap());
                let request = runners.dispatch_ack_probe(NativeAckProbe {
                    task, _reading: reading, sender: ReplySender(reply.retain()),
                    started: started.clone(), owner, mode,
                }).unwrap();
                started.notified().await;
                let actual = if panicking { Some(panic_task.lock().unwrap().take().unwrap()) } else { None };
                let late = actual.as_ref().cloned();
                #[cfg(not(feature = "storage-browser-measurements"))]
                if let Some(actual) = &actual {
                    let allocations = actual.allocation_observations().unwrap();
                    crate::retained_ingress_allocator::watch_all(&allocations);
                }
                // Real Task identity and prior debt are held before the actual
                // producer is allowed to panic; no test poison is synthesized.
                panic_release.store(true, Ordering::Release);
                if gone {
                    drop(caller);
                    assert!(tokio::time::timeout(Duration::from_secs(5), reply.wait()).await.unwrap().is_err());
                } else {
                    assert!(tokio::time::timeout(Duration::from_secs(5), caller.reply.wait()).await.unwrap().is_err());
                    caller.accepted = true; // cell-only obligation; no accepted Job
                    drop(caller);
                }
                runners.drive_one().await.unwrap(); // actual sole JoinHandle consumed
                let outcome = request.finish().await;
                if panicking {
                    assert_eq!(outcome, Err(crate::connection_registry::hdfs_access::reader_runner::ReaderRunnerFailure::Panicked));
                }
                assert!(runners.is_drained());
                assert_eq!(account.snapshot().live.tasks, baseline.tasks + 1,
                    "the actual reply control still owns its original task invoice");
                drop(reply); // actual Reply Arc/mutex/Notify/Permit and task alias free
                if panicking {
                    assert_eq!(account.snapshot().live, original_task_debt,
                        "real reply free refunds only its own clean control; owning panic retains WHOLE original Task debt");
                    #[cfg(not(feature = "storage-browser-measurements"))]
                    assert!(!crate::retained_ingress_allocator::watched_allocation_freed());
                    drop(actual);
                    #[cfg(not(feature = "storage-browser-measurements"))]
                    assert!(!crate::retained_ingress_allocator::watched_allocation_freed(), "second real late Task origin still retains Cell and invoice");
                    drop(late);
                    #[cfg(not(feature = "storage-browser-measurements"))]
                    {
                        assert!(crate::retained_ingress_allocator::watched_allocation_freed(), "actual final Task alias physically frees Cell AND invoice");
                        crate::retained_ingress_allocator::clear();
                    }
                    assert_eq!(account.snapshot().live, original_task_debt,
                        "Task backing free cannot turn faulted Scope/Charge custody into a clean credit");
                    (account, original_task_debt)
                } else {
                    assert_eq!(account.snapshot().live, baseline);
                    assert!(!account.snapshot().accounting_fault);
                    (account, baseline)
                }
            }).unwrap();
        drop(runners);
        drop(runtime); // real same pool shutdown/worker joins
        assert_eq!(account.snapshot().live, expected);
        println!("ACK_FINANCIAL_MODE_VERIFIED mode={case}");
    }
}

#[cfg(all(
    test,
    feature = "hdfs-reader-test-barriers",
    target_os = "macos",
    not(feature = "storage-browser-measurements")
))]
mod actual_ready_task_tests {
    use super::*;
    use crate::connection_registry::hdfs_access::reader_runner::selected_runner_bytes;
    use crate::connection_registry::hdfs_access::supervisor::process::HdfsHostRuntime;
    use crate::connection_registry::hdfs_access::tests::TEST_LOCK;
    #[test]
    #[ignore = "real matching described Worker; Core warm HDFS source admission only"]
    fn warm_hdfs_acceptance_keeps_native_selection_for_prepare() {
        let _serial = TEST_LOCK.blocking_lock();
        let binary = std::path::PathBuf::from(
            std::env::var_os("PRISENA_SMOKE_WORKER").expect("set exact matching Worker"),
        );
        let platform = prisena_format_plugin_host::contract::PlatformIdentity {
            operating_system: std::env::consts::OS.into(),
            architecture: std::env::consts::ARCH.into(),
        };
        let description = prisena_format_plugin_host::describe_worker_binary(&binary, &platform);
        assert!(description.is_usable(), "{}", description.message());
        struct Shutdown(prisena_format_plugin_host::FormatCapabilitySupervisor);
        impl Drop for Shutdown {
            fn drop(&mut self) {
                self.0.shutdown();
            }
        }
        let supervisor = Shutdown(
            prisena_format_plugin_host::FormatCapabilitySupervisor::new(description)
                .with_native_process_source_factory(crate::native_worker_process_source_factory()),
        );
        let selection = supervisor
            .0
            .resolve_function_for_provider("prisena.plugin.parquet.v1", "parquet.open")
            .unwrap();
        let request = supervisor
            .0
            .begin_validated_operation_request(&selection, "warm-hdfs-admission")
            .unwrap();
        let ready = supervisor.0.wait_for_request(&request).unwrap();
        let process = Arc::new(ProcessWorkbenchRuntime::default());
        process
            .worker_registry()
            .register_connection(
                ready.worker_group_id.clone(),
                ready.entry_reference.clone(),
                ready.epoch_reference.clone(),
                Arc::clone(&ready.connection),
            )
            .unwrap();
        let workbench = process.create_workbench("warm-hdfs-admission").unwrap();
        let (observation, observation_account) =
            crate::connection_registry::hdfs_access::retained_source_metadata_fixture();
        let operation = selection.operation_key().to_owned();
        let frozen = super::super::tests::frozen(std::time::Duration::from_secs(60));
        let aggregate = HdfsAggregate::global();
        let control = aggregate
            .begin_reading_operation(frozen)
            .unwrap()
            .preparation_account()
            .snapshot()
            .live;
        assert!(control.bytes > 0);
        workbench
            .accept_hdfs_open_funding(selection, "warm-hdfs-open", observation, frozen)
            .unwrap();
        let (preserved, original) = {
            let state = lock(&workbench.state).unwrap();
            let opening = &state.openings["warm-hdfs-open"];
            let route = &opening.route;
            let funding = opening.hdfs_funding.as_ref().unwrap();
            let pending = funding.0.state().unwrap();
            let bound = route.bound().expect("accept-time Ready binding");
            assert_eq!(bound.worker.epoch_reference, ready.epoch_reference);
            assert!(Arc::ptr_eq(&bound.connection, &ready.connection));
            assert!(route.can_bind(bound));
            let mut replacement = bound.clone();
            replacement.worker.epoch_reference.push_str("-replacement");
            assert!(!route.can_bind(&replacement));
            assert!(
                pending
                    .bound_selection
                    .as_ref()
                    .unwrap()
                    .backing
                    .belongs_to(funding.0.original_job())
            );
            let preserved = super::super::native_input::native_metadata_selection(
                route,
                pending.bound_selection.as_ref(),
                &|candidate| candidate == operation,
            )
            .is_some();
            (preserved, funding.0.original_job().clone())
        };
        assert!(workbench.close_pending_opening("warm-hdfs-open").unwrap());
        drop(observation_account);
        let closed = original.snapshot();
        assert_eq!(
            closed.live, control,
            "closing the unsubmitted opening releases every debit except the observed account's own control"
        );
        assert!(closed.admission_closed && !closed.accounting_fault);
        let before_last_drop = aggregate.snapshot();
        drop(original);
        let after_last_drop = aggregate.snapshot();
        assert_eq!(
            before_last_drop.live,
            crate::hdfs_account::Live {
                bytes: after_last_drop.live.bytes + control.bytes,
                ..after_last_drop.live
            },
            "dropping the last original account handle also retires its control"
        );
        assert!(!after_last_drop.accounting_fault);
        assert!(
            preserved,
            "warm acceptance discarded its validated selection before native preparation"
        );
        workbench.shutdown().unwrap();
    }

    #[test]
    #[ignore = "real matching described Worker with the production process source factory"]
    fn production_process_factory_accepts_first_ordinary_local_open() {
        let _serial = TEST_LOCK.blocking_lock();
        let binary = std::path::PathBuf::from(
            std::env::var_os("PRISENA_SMOKE_WORKER").expect("set matching Worker"),
        );
        let platform = prisena_format_plugin_host::contract::PlatformIdentity {
            operating_system: std::env::consts::OS.into(),
            architecture: std::env::consts::ARCH.into(),
        };
        let description = prisena_format_plugin_host::describe_worker_binary(&binary, &platform);
        assert!(
            description.is_usable(),
            "matching Worker description: {}",
            description.message()
        );
        struct Shutdown(prisena_format_plugin_host::FormatCapabilitySupervisor);
        impl Drop for Shutdown {
            fn drop(&mut self) {
                self.0.shutdown();
            }
        }
        let supervisor = Shutdown(
            prisena_format_plugin_host::FormatCapabilitySupervisor::new(description)
                .with_native_process_source_factory(crate::native_worker_process_source_factory()),
        );
        let selection = supervisor
            .0
            .resolve_function_for_provider("prisena.plugin.parquet.v1", "parquet.open")
            .unwrap();
        let operation = selection.operation_key().to_owned();
        let request = supervisor
            .0
            .begin_validated_operation_request(&selection, "ordinary-first-production-factory")
            .unwrap();
        let ready = supervisor.0.wait_for_request(&request).unwrap();
        let process = Arc::new(ProcessWorkbenchRuntime::default());
        process
            .worker_registry()
            .register_connection(
                ready.worker_group_id,
                ready.entry_reference,
                ready.epoch_reference,
                ready.connection,
            )
            .unwrap();
        let workbench = process
            .create_workbench("ordinary-first-production-factory")
            .unwrap();
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../test-data/prisena-demo.parquet");
        workbench
            .accept_local_source(
                &operation,
                "ordinary-first-open",
                crate::host::LocalSourceSelection::StandaloneFile(&path),
            )
            .unwrap();
        let policy = prisena_format_plugin_host::FrozenHostJobPolicy::new(
            0,
            prisena_format_plugin_contract::WorkerJobSettingsV1::default(),
            prisena_format_plugin_contract::WorkerOpenReadPolicyV1::default(),
        )
        .unwrap();
        let job = workbench
            .submit_job(
                &operation,
                &crate::FormatJobTarget::Opening {
                    open_request_id: "ordinary-first-open".into(),
                },
                crate::PrivateFormatPayload::new(b"{}".to_vec()).unwrap(),
                policy,
            )
            .unwrap();
        let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
        let snapshot = loop {
            let snapshot = workbench.poll_job(&job).unwrap().unwrap();
            if matches!(
                prisena_format_plugin_contract::grpc_wire::JobState::try_from(snapshot.state)
                    .unwrap(),
                prisena_format_plugin_contract::grpc_wire::JobState::Succeeded
                    | prisena_format_plugin_contract::grpc_wire::JobState::Failed
                    | prisena_format_plugin_contract::grpc_wire::JobState::Canceled
            ) {
                break snapshot;
            }
            assert!(
                std::time::Instant::now() < until,
                "first local Open deadline"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        assert_eq!(
            prisena_format_plugin_contract::grpc_wire::JobState::try_from(snapshot.state).unwrap(),
            prisena_format_plugin_contract::grpc_wire::JobState::Succeeded,
            "{snapshot:?}"
        );
        let result = workbench.fetch_result(&job).unwrap().unwrap();
        assert!(!result.private_result.is_empty());
        let accepted = workbench
            .accept_decoded_result(&job, snapshot.result.unwrap())
            .unwrap();
        assert!(
            accepted.attachment.is_some(),
            "first local Open publishes its Session"
        );
        workbench.shutdown().unwrap();
    }

    #[test]
    #[ignore = "real described/supervised Worker; requires PRISENA_SMOKE_WORKER; tests only paid Ready slice, no HDFS Source/profile"]
    fn native_ready_actual_original_task_prior_work_foreign_underpaid_and_closed_refuse() {
        // This is a verified unsupported-backend contract branch, not positive native evidence.
        let supported = {
            let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
            crate::connection_registry::hdfs_access::supervisor::process::HdfsHostRuntime::test_native_backend_or_verify_unsupported()
        };
        if !supported {
            println!(
                "NATIVE_COMPONENT_UNSUPPORTED_VERIFIED test=native_ready_actual_original_task_prior_work_foreign_underpaid_and_closed_refuse"
            );
            return;
        }
        let _serial = TEST_LOCK.blocking_lock();
        let binary = std::path::PathBuf::from(
            std::env::var_os("PRISENA_SMOKE_WORKER")
                .expect("set exact source-bound Worker artifact"),
        );
        let platform = prisena_format_plugin_host::contract::PlatformIdentity {
            operating_system: std::env::consts::OS.into(),
            architecture: std::env::consts::ARCH.into(),
        };
        let described = prisena_format_plugin_host::describe_worker_binary(&binary, &platform);
        assert!(
            described.is_usable(),
            "actual described Worker refused before paid Ready: {}",
            described.message()
        );
        let supervisor = Arc::new(prisena_format_plugin_host::FormatCapabilitySupervisor::new(
            described,
        ));
        // This Parquet-specific fixture selects its real semantic Function;
        // the actual described operation key remains source-owned (currently
        // parquet.open.v1), never rewritten in the production matching path.
        let selection = supervisor
            .resolve_function_for_provider("prisena.plugin.parquet.v1", "parquet.open")
            .unwrap();
        assert_eq!(selection.class(), OperationClassV1::Open);
        assert_eq!(selection.function_id(), "parquet.open");
        // Start a real ordinary Worker before HDFS-owned acquisition. This
        // explicitly does not qualify/pay the still-missing cold HDFS path.
        let request = supervisor
            .begin_validated_operation_request(&selection, "native-ready-real-core-test")
            .unwrap();
        drop(supervisor.wait_for_request(&request).unwrap());
        let runtime = HdfsHostRuntime::test_new_prepaid_native_component().unwrap();
        let runners = runtime.reader_runners();
        runtime
            .block_on(async {
                let mut reading = tests::original();
                let account = reading.preparation_account().clone();
                let baseline = account.snapshot().live;
                let task = reading
                    .test_reserve_reader_intention_task(selected_runner_bytes().unwrap())
                    .unwrap();
                let reply = Reply::new(&task).unwrap();
                let alias = task.retain();
                let process = Arc::new(ProcessWorkbenchRuntime::default());
                let owner = Arc::new(
                    process
                        .create_workbench("native-ready-source-task")
                        .unwrap(),
                );
                let request = runners
                    .dispatch_ack_probe(NativeAckProbe {
                        task,
                        _reading: reading,
                        sender: ReplySender(reply.retain()),
                        started: Arc::new(Notify::new()),
                        owner,
                        mode: ProbeMode::ReadyPayment {
                            supervisor: supervisor.clone(),
                            selection,
                        },
                    })
                    .unwrap();
                runners.drive_one().await.unwrap();
                assert_eq!(request.finish().await, Ok(()));
                reply.wait().await.unwrap();
                assert!(runners.is_drained());
                assert_eq!(
                    account.snapshot().live.tasks,
                    baseline.tasks + 1,
                    "actual reply/task alias keeps genuine joined debt"
                );
                drop(reply);
                drop(alias);
                assert_eq!(account.snapshot().live, baseline);
                assert!(!account.snapshot().accounting_fault);
            })
            .unwrap();
        supervisor.shutdown();
    }
}
