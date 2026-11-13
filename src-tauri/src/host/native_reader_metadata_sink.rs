//! Concrete same-Task fixed metadata capture, installed by the actual App
//! builder. The before-owned affine receipt and complete compiled source
//! qualification gate every original. Reached/Release stay feature-only.
use super::native_reader_metadata_producer::{Observer, Projection};
use super::*;
use prisena_core::connection_registry::hdfs_access::HdfsReaderRunners;
use prisena_core::hdfs_account::{
    BudgetFailure, NativeReaderTestChannelAdoptionPayer, NativeReaderTestChannelOriginal,
    NativeReaderTestLoan,
};
use prisena_core::{
    NativeHdfsInputFailure, NativeHdfsMetadataAcceptedJob, NativeHdfsMetadataCloseOwner,
    NativeHdfsMetadataInputHandoff,
};
use prisena_core::{
    NativeHdfsMetadataDispatchSink, NativeHdfsMetadataTaskContext, SelectedHostErrorCode,
};
use std::{
    alloc::Layout,
    any::Any,
    mem::ManuallyDrop,
    sync::{
        Weak,
        atomic::{AtomicBool, Ordering},
    },
};
use tauri::ipc::reader_metadata_input::{
    PreparedMetadataInput, ReaderMetadataInputIdentity, ReaderMetadataInputOutcome,
};
use tauri::ipc::reader_test_channel_source::ReaderTestChannelScope;
use tauri::ipc::reader_test_native_response::{
    NativeResponseError as E, NativeResponseLoan, NativeResponsePayer,
};
use tauri::ipc::{Channel, InvokeResponseBody, native_ingress::NativeReaderMetadataContext};
struct Payer(NativeReaderTestChannelAdoptionPayer);
struct Loan(NativeReaderTestLoan);
impl NativeResponseLoan for Loan {
    fn poison_original(&self) {
        self.0.poison_original();
    }
}
impl NativeResponsePayer for Payer {
    type Loan = Loan;
    fn reserve(&self, layout: Layout, ipc: usize) -> Result<Loan, E> {
        self.0
            .reserve_live(layout, ipc)
            .map(Loan)
            .map_err(|error| match error {
                BudgetFailure::Limit => E::Capacity,
                BudgetFailure::Closed | BudgetFailure::Deadline => E::Closed,
                BudgetFailure::Accounting | BudgetFailure::InvalidClaim => E::Invariant,
            })
    }
    fn poison_original(&self) {
        self.0.poison_original();
    }
}
struct Scope {
    workbench: Weak<Workbench>,
    runners: HdfsReaderRunners,
    original: NativeReaderTestChannelOriginal,
    producer: Projection,
    release_enabled: bool,
    withhold_dispatch_ack: bool,
}
#[cfg(feature = "hdfs-reader-test-barriers")]
fn cleanup_caller_layout() -> Layout {
    Layout::new::<CleanupCallerWorking>()
}
#[cfg(feature = "hdfs-reader-test-barriers")]
struct CleanupCallerWorking {
    actual: prisena_core::connection_registry::hdfs_access::NativeWithheldAckCleanup,
    projected: tauri::ipc::reader_test_channel_source::ReaderWithheldAckCleanup,
}
impl ReaderTestChannelScope for Scope {
    fn cleanup_caller_working_layout(&self) -> Option<Layout> {
        #[cfg(feature = "hdfs-reader-test-barriers")]
        {
            self.withhold_dispatch_ack
                .then_some(cleanup_caller_layout())
        }
        #[cfg(not(feature = "hdfs-reader-test-barriers"))]
        {
            None
        }
    }
    fn release_caller_working_layout(&self) -> Option<Layout> {
        #[cfg(feature = "hdfs-reader-test-barriers")]
        {
            self.release_enabled
                .then_some(Layout::new::<ReleaseApplicationWork<'static, tauri::Wry>>())
        }
        #[cfg(not(feature = "hdfs-reader-test-barriers"))]
        {
            let _ = self.release_enabled;
            None
        }
    }
    fn evidence_enabled(&self) -> bool {
        self.release_enabled || self.withhold_dispatch_ack
    }
    fn withhold_dispatch_ack(&self) -> bool {
        self.withhold_dispatch_ack
    }
    fn post_submitted_withheld_ack_cut(&self, job: &str) -> Result<(), E> {
        #[cfg(feature = "hdfs-reader-test-barriers")]
        {
            if !self.withhold_dispatch_ack || !self.current_job(job) {
                return Err(E::Closed);
            }
            self.runners
                .post_submitted_withheld_ack_cut(&self.original)
                .map_err(|_| E::Invariant)
        }
        #[cfg(not(feature = "hdfs-reader-test-barriers"))]
        {
            let _ = job;
            Err(E::Closed)
        }
    }
    fn withheld_ack_terminal_retired(&self, _job: &str) -> Result<(), E> {
        #[cfg(feature = "hdfs-reader-test-barriers")]
        {
            self.runners
                .mark_withheld_ack_terminal_retired(&self.original)
                .map_err(|_| E::Invariant)
        }
        #[cfg(not(feature = "hdfs-reader-test-barriers"))]
        {
            Err(E::Closed)
        }
    }
    fn withheld_ack_cleanup(
        &self,
        _job: &str,
    ) -> tauri::ipc::reader_test_channel_source::ReaderWithheldAckCleanup {
        use tauri::ipc::reader_test_channel_source::ReaderWithheldAckCleanup as W;
        #[cfg(feature = "hdfs-reader-test-barriers")]
        {
            use prisena_core::connection_registry::hdfs_access::NativeWithheldAckCleanup as C;
            let mut work = CleanupCallerWorking {
                actual: self.runners.withheld_ack_cleanup_status(&self.original),
                projected: W::Unknown,
            };
            work.projected = match &work.actual {
                C::Pending => W::Pending,
                C::Confirmed {
                    succeeded_observed,
                    request,
                    original_live_at_released_confirmation,
                } => W::Confirmed {
                    succeeded_observed: *succeeded_observed,
                    request: *request,
                    original:
                        tauri::ipc::reader_test_channel_source::ReaderOriginalAccountSnapshot {
                            live: original_live_at_released_confirmation.live,
                            admission_closed: original_live_at_released_confirmation
                                .admission_closed,
                            accounting_fault: original_live_at_released_confirmation
                                .accounting_fault,
                        },
                },
                C::Inactive | C::Unknown => W::Unknown,
            };
            work.projected
        }
        #[cfg(not(feature = "hdfs-reader-test-barriers"))]
        {
            W::Unknown
        }
    }
    fn pump_evidence(&self) -> Result<(), E> {
        #[cfg(feature = "hdfs-reader-test-barriers")]
        {
            self.producer
                .pump_evidence(&self.runners, &self.original)
                .map_err(|_| E::Invariant)
        }
        #[cfg(not(feature = "hdfs-reader-test-barriers"))]
        {
            Ok(())
        }
    }
    fn current_job(&self, job: &str) -> bool {
        self.workbench
            .upgrade()
            .is_some_and(|owner| owner.native_hdfs_metadata_channel_is_current(job, &self.original))
    }
    fn reached_pending(&self) -> bool {
        self.producer.reached_pending()
    }
    #[cfg(feature = "hdfs-reader-test-barriers")]
    fn prepare_reached(
        &self,
        job: &str,
        callback: u32,
        index: usize,
    ) -> Result<Option<tauri::ipc::reader_test_channel_source::PreparedSameSourceReached>, E> {
        if !self.producer.take_reached_request() {
            return Ok(None);
        }
        let Some(owner) = self.workbench.upgrade() else {
            return Ok(None);
        };
        if !owner.native_hdfs_metadata_channel_is_current(job, &self.original) {
            return Ok(None);
        }
        // Existing active acquisition checks are intentionally stronger than
        // paid terminal-output checks. Closed/canceled/deadline is a known
        // no-new-Reached refusal; Controller still owns its undelivered fact.
        let reached = match owner.take_hdfs_reader_test_reached(job, &self.runners) {
            Ok(Some(reached)) => reached,
            Ok(None) | Err(_) => return Ok(None),
        };
        if !reached.matches_channel_original(&self.original) {
            self.producer.poison_original();
            std::mem::forget(reached);
            return Err(E::Invariant);
        }
        let payer = ReachedPayer(reached.native_response_payer().map_err(|_| E::Closed)?);
        let work = payer.reserve(Layout::new::<ReachedOwner>(), 0)?;
        let mut name = [0; 96];
        if job.is_empty() || job.len() > name.len() || !job.is_ascii() {
            payer.poison_original();
            std::mem::forget(reached);
            return Err(E::Invariant);
        }
        name[..job.len()].copy_from_slice(job.as_bytes());
        let result = tauri::ipc::reader_test_channel_source::PreparedSameSourceReached::prepare(
            callback,
            index,
            ReachedOwner {
                reached,
                job: name,
                job_len: job.len(),
            },
            payer,
        )
        .map(Some);
        drop(work);
        result
    }
    #[cfg(not(feature = "hdfs-reader-test-barriers"))]
    fn prepare_reached(
        &self,
        _job: &str,
        _callback: u32,
        _index: usize,
    ) -> Result<Option<tauri::ipc::reader_test_channel_source::PreparedSameSourceReached>, E> {
        Ok(None)
    }
    fn wake_existing_watch(&self, _job: &str) {
        self.producer.on_native_wake();
        let _ = self.runners.wake_native_metadata_source(&self.original);
    }
    fn metadata_close_requested(&self) -> bool {
        self.producer.close_requested()
    }
    fn close_metadata_source(&self) {
        #[cfg(feature = "hdfs-reader-test-barriers")]
        {
            self.runners
                .mark_withheld_ack_recipient_closed(&self.original);
            self.runners
                .discard_test_evidence_for_original(&self.original);
        }
        self.producer.close();
    }
    fn channel_end_performed(&self) {
        if let Some(owner) = self.workbench.upgrade() {
            let _ = owner.retire_native_hdfs_metadata_close_signal(&self.original);
        }
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}
impl Drop for Scope {
    fn drop(&mut self) {
        #[cfg(feature = "hdfs-reader-test-barriers")]
        {
            self.runners
                .mark_withheld_ack_recipient_closed(&self.original);
            self.runners
                .discard_test_evidence_for_original(&self.original);
        }
        self.producer.close();
        if let Some(owner) = self.workbench.upgrade() {
            let _ = owner.retire_native_hdfs_reader_input(&self.original);
        }
        let _ = self.runners.wake_native_metadata_source(&self.original);
        // Missing ordinary WB is no free/join receipt. Its real shutdown owns
        // pending cancellation; registry still joins and retains original debt.
    }
}

#[cfg(feature = "hdfs-reader-test-barriers")]
struct ReachedPayer(prisena_core::connection_registry::hdfs_access::NativeReaderTestResponsePayer);
#[cfg(feature = "hdfs-reader-test-barriers")]
impl NativeResponsePayer for ReachedPayer {
    type Loan = Loan;
    fn reserve(&self, layout: Layout, ipc: usize) -> Result<Loan, E> {
        self.0
            .reserve_live(layout, ipc)
            .map(Loan)
            .map_err(|error| match error {
                BudgetFailure::Limit => E::Capacity,
                BudgetFailure::Closed | BudgetFailure::Deadline => E::Closed,
                BudgetFailure::Accounting | BudgetFailure::InvalidClaim => E::Invariant,
            })
    }
    fn poison_original(&self) {
        self.0.poison_original();
    }
}
#[cfg(feature = "hdfs-reader-test-barriers")]
struct ReachedOwner {
    reached: prisena_core::connection_registry::hdfs_access::ReaderTestReached,
    job: [u8; 96],
    job_len: usize,
}
#[cfg(feature = "hdfs-reader-test-barriers")]
impl tauri::ipc::reader_test_channel_source::ReaderTestMetadataOwner for ReachedOwner {
    fn metadata(&self) -> tauri::ipc::reader_test_channel_source::ReaderTestMetadata {
        use tauri::ipc::reader_test_channel_source::{ReaderTestMetadata, ReaderTestPhase};
        let e = self.reached.echo();
        ReaderTestMetadata {
            job: self.job,
            job_len: self.job_len as u8,
            correlation: e.correlation,
            connection_revision: e.connection_revision,
            phase: match e.phase {
                prisena_core::host_api::HdfsReaderTestPhase::AfterInitial => {
                    ReaderTestPhase::AfterInitial
                }
                prisena_core::host_api::HdfsReaderTestPhase::AfterData => {
                    ReaderTestPhase::AfterData
                }
                prisena_core::host_api::HdfsReaderTestPhase::BeforeFinal => {
                    ReaderTestPhase::BeforeFinal
                }
                prisena_core::host_api::HdfsReaderTestPhase::C2Isolation => {
                    ReaderTestPhase::C2Isolation
                }
            },
            bootstrap_digest: e.bootstrap_digest,
            supply_nonce: e.supply_nonce,
            barrier_nonce: e.barrier_nonce,
            range_ordinal: e.range_ordinal,
            event_ordinal: e.event_ordinal,
            hold_deadline_ns: e.hold_deadline_ns,
        }
    }
    // The real DeliveryGuard wakes the SAME runner drain on its actual last
    // owner Drop. No Scope/Workbench/Channel/source back-edge lives in this body.
    fn wake_existing_watch(&self) {}
}

struct Sink {
    channel: Option<Channel<InvokeResponseBody>>,
    runtime: format_plugin_runtime::NativeMetadataRuntimeRoute,
    original: NativeReaderTestChannelOriginal,
    producer: Projection,
    observer: std::sync::Mutex<Option<Box<Observer>>>,
    close_signal: std::sync::Mutex<Option<NativeHdfsMetadataCloseOwner>>,
    installed: AtomicBool,
    acknowledged: AtomicBool,
    refusal_offered: AtomicBool,
    fee: ManuallyDrop<NativeReaderTestLoan>,
    mutex_fees: ManuallyDrop<[NativeReaderTestLoan; 2]>,
}
impl Sink {
    #[inline(never)]
    #[allow(clippy::boxed_local)]
    fn unbox_actual_owner(owner: Box<Self>) -> Self {
        *owner
    }
}
impl NativeHdfsMetadataDispatchSink for Sink {
    fn prepared_original(&self) -> &NativeReaderTestChannelOriginal {
        &self.original
    }
    fn take_close_signal(&self) -> Option<NativeHdfsMetadataCloseOwner> {
        self.close_signal
            .lock()
            .ok()
            .and_then(|mut signal| signal.take())
    }
    fn acquire_and_register(
        &self,
        owner: &Arc<Workbench>,
        selection: &prisena_format_plugin_host::ValidatedOperationSelection,
        context: &NativeHdfsMetadataTaskContext<'_, '_>,
    ) -> Result<(), SelectedHostError> {
        self.runtime.acquire_registered(owner, selection, context)
    }
    fn acknowledged(&self, job: &str) -> Result<(), SelectedHostError> {
        // Core invoked this only after the REAL accepted Job/source record.
        // Original admission may already be cancelled; this is paid output.
        self.acknowledged.store(true, Ordering::Release);
        self.producer.bind_job(job).map_err(|_| {
            SelectedHostError::new(SelectedHostErrorCode::WorkerFailure, "native-metadata-job")
        })?;
        self.channel
            .as_ref()
            .expect("actual prepaid Channel")
            .submit_reader_test_actual_job(job)
            .map_err(|_| {
                SelectedHostError::new(SelectedHostErrorCode::InvalidState, "native-metadata-ack")
            })?;
        Ok(())
    }
    fn attach_actual_job(
        &self,
        job: &str,
        actual: &NativeHdfsMetadataAcceptedJob<'_>,
    ) -> Result<(), SelectedHostError> {
        let typed = self
            .observer
            .lock()
            .map_err(|_| {
                SelectedHostError::new(
                    SelectedHostErrorCode::WorkerFailure,
                    "native-observer-owner",
                )
            })?
            .take();
        let Some(mut typed) = typed else {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::RequestConflict,
                "native-observer-owner",
            ));
        };
        if typed.bind_job(job).is_err() {
            use prisena_format_plugin_host::NativeJobSnapshotObserver;
            typed.destroy();
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::WorkerFailure,
                "native-observer-job",
            ));
        }
        let mut owner =
            Some(typed as Box<dyn prisena_format_plugin_host::NativeJobSnapshotObserver>);
        match actual.install_observer(&self.original, &mut owner) {
            Ok(()) => {
                self.installed.store(true, Ordering::Release);
                Ok(())
            }
            Err(_) => {
                let error = SelectedHostError::new(
                    SelectedHostErrorCode::WorkerFailure,
                    "native-observer-install",
                );
                let _ = self.producer.host_failed(&error);
                if let Some(owner) = owner.take() {
                    owner.destroy();
                }
                Err(error)
            }
        }
    }
    fn refused(&self, error: &SelectedHostError) {
        if self.acknowledged.load(Ordering::Acquire) {
            if self.producer.recipient_fenced() {
                self.producer.close();
            } else if self.producer.host_failed(error).is_err() {
                self.poison_original();
            }
        } else if !self.refusal_offered.swap(true, Ordering::AcqRel) {
            let _ = self
                .channel
                .as_ref()
                .expect("actual prepaid Channel")
                .refuse_reader_metadata_before_ack();
        }
    }
    fn poison_original(&self) {
        self.fee.poison_original();
        self.producer.poison_original();
    }
    fn destroy(self: Box<Self>) {
        // Move-out consumes/deallocates this ACTUAL Box before any destination
        // field or its loan is destroyed. There is no automatic Box-field Drop.
        let mut value = Self::unbox_actual_owner(self);
        if std::thread::panicking() {
            value.poison_original();
            std::mem::forget(value);
            return;
        }
        // A poisoned actual observer/close owner is not an empty slot. Never
        // let automatic Box Drop bypass its consuming destructor and then
        // credit this Sink's invoice. Keep the complete moved owner/debt.
        if value.observer.is_poisoned() || value.close_signal.is_poisoned() {
            value.poison_original();
            std::mem::forget(value);
            return;
        }
        let post_ack = value.acknowledged.load(Ordering::Acquire);
        if !post_ack || value.producer.recipient_fenced() {
            value.producer.close();
        } else if !value.installed.load(Ordering::Acquire)
            && !value.producer.terminal_pending_or_queued()
        {
            value.poison_original();
            std::mem::forget(value);
            return;
        }
        // True Host Node owns the prepaid observer now, or a truthful terminal
        // is already retained by the original Source. It keeps actual Channel
        // until terminal enqueue; no replacement Task/Hub/future is spawned.
        if !value.acknowledged.load(Ordering::Acquire)
            && !value.refusal_offered.swap(true, Ordering::AcqRel)
        {
            let _ = value
                .channel
                .as_ref()
                .expect("actual prepaid Channel")
                .refuse_reader_metadata_before_ack();
        }
        let fee = ManuallyDrop::new(unsafe { ManuallyDrop::take(&mut value.fee) });
        let mutex_fees = ManuallyDrop::new(unsafe { ManuallyDrop::take(&mut value.mutex_fees) });
        let dropped = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let observer = value.observer.get_mut().ok().and_then(Option::take);
            if let Some(observer) = observer {
                use prisena_format_plugin_host::NativeJobSnapshotObserver;
                observer.destroy();
            }
            drop(value.channel.take());
            drop(value);
        }));
        if let Err(panic) = dropped {
            fee.poison_original();
            for fee in mutex_fees.iter() {
                fee.poison_original();
            }
            std::panic::resume_unwind(panic);
        }
        drop(ManuallyDrop::into_inner(fee));
        drop(ManuallyDrop::into_inner(mutex_fees));
    }
}

struct MinimumPayer(prisena_core::hdfs_account::NativeInputMinimumPayer);
impl NativeResponsePayer for MinimumPayer {
    type Loan = Loan;
    fn reserve(&self, layout: Layout, ipc: usize) -> Result<Loan, E> {
        self.0
            .take_reserved(layout, ipc)
            .map(Loan)
            .map_err(|error| match error {
                BudgetFailure::Limit => E::Capacity,
                BudgetFailure::Closed | BudgetFailure::Deadline => E::Closed,
                BudgetFailure::Accounting | BudgetFailure::InvalidClaim => E::Invariant,
            })
    }
    fn poison_original(&self) {
        self.0.poison_original();
    }
}
struct InputIdentity {
    workbench: Weak<Workbench>,
    runners: HdfsReaderRunners,
    original: NativeReaderTestChannelOriginal,
}
impl ReaderMetadataInputIdentity for InputIdentity {
    type Accepted = NativeHdfsMetadataInputHandoff;
    fn matches_source(&self, scope: &dyn ReaderTestChannelScope) -> bool {
        scope.as_any().downcast_ref::<Scope>().is_some_and(|scope| {
            Weak::ptr_eq(&self.workbench, &scope.workbench)
                && self.original.is_same_task_source(&scope.original)
        })
    }
    fn matches_accepted(&self, accepted: &Self::Accepted) -> bool {
        accepted.matches_prepaid_original(&self.original)
    }
    fn cancel_unused(&self) {
        if let Some(owner) = self.workbench.upgrade() {
            let _ = owner.retire_native_hdfs_reader_input(&self.original);
        }
        let _ = self.runners.cancel_native_metadata_source(&self.original);
    }
}
/// The actual builder registers this source callback before owned decoding.
/// Complete compiled source selection still precedes any original issue.
pub fn input_policy<R: Runtime>() -> tauri::ipc::native_ingress::NativeReaderMetadataInput<R> {
    // Pure type/quantity inspection occurs at policy installation, before any
    // HDFS-owned request. No recipe array is newly built in prepare_input.
    super::native_reader_source_census::initialize_source_quantities();
    tauri::ipc::native_ingress::NativeReaderMetadataInput {
        command: "dispatch_format_operation",
        prepare: prepare_input::<R>,
    }
}
fn prepare_input<R: Runtime>(
    context: NativeReaderMetadataContext<'_, R>,
) -> Option<ReaderMetadataInputOutcome> {
    if std::any::TypeId::of::<R>() != std::any::TypeId::of::<tauri::Wry>() {
        return None;
    }
    #[cfg(not(feature = "hdfs-reader-test-barriers"))]
    if context.phase().is_some() || context.withhold_dispatch_ack() {
        return None;
    }
    if !super::native_reader_source_census::source_quantities_initialized() {
        return None;
    }
    // Before issuing any Task/native currency, unsupported/unqualified source
    // stays ordinary. These lookups never manufacture an owned error DTO.
    let state = context.webview().try_state::<SelectedHostState>()?;
    let registry = context
        .webview()
        .try_state::<connection_runtime::ApplicationRegistryState>()?;
    let formats = context
        .webview()
        .try_state::<format_plugin_runtime::FormatPluginRuntime>()?;
    let window = context.webview().window_ref();
    let workbench = {
        let windows = state.inner.windows.lock().ok()?;
        windows.workbenches.get(window.label()).cloned()?
    };
    if !workbench.native_metadata_input_source_qualified() {
        return None;
    }
    let policy = registry.native_frozen_worker_job_policy().ok()?;
    let runners = registry.hdfs_reader_runners().ok()?;
    let source = PreparedMetadataInput::<InputIdentity>::minimum_recipe::<MinimumPayer>().ok()?;
    let minimum = prisena_core::hdfs_account::NativeInputMinimumQuote::from_selected_source(
        source.requests(),
    )
    .ok()?;
    let phase = context.phase().map(|phase| match phase {
        tauri::ipc::NativeReaderTestPhase::AfterInitial => {
            prisena_core::host_api::HdfsReaderTestPhase::AfterInitial
        }
        tauri::ipc::NativeReaderTestPhase::AfterData => {
            prisena_core::host_api::HdfsReaderTestPhase::AfterData
        }
        tauri::ipc::NativeReaderTestPhase::BeforeFinal => {
            prisena_core::host_api::HdfsReaderTestPhase::BeforeFinal
        }
        tauri::ipc::NativeReaderTestPhase::C2Isolation => {
            prisena_core::host_api::HdfsReaderTestPhase::C2Isolation
        }
    });
    let mut pending: Option<PreparedMetadataInput<InputIdentity>> = None;
    let mut unknown = None;
    let result = workbench.dispatch_native_hdfs_metadata_input(
        (
            |open| context.matches_open(open),
            |operation| context.matches_operation(operation),
        ),
        (phase, context.withhold_dispatch_ack()),
        minimum,
        policy,
        (&runners, registry.inner().clone()),
        |prepaid, payer| {
            // All fourteen minimum reservations already exist on this SAME original
            // BEFORE Task issuance. Callee checks each actual ordered Layout/IPC;
            // static refusal remains paid after close or ordinary finance refusal.
            let identity = InputIdentity {
                workbench: Arc::downgrade(&workbench),
                runners: runners.clone(),
                original: prepaid
                    .original_reference()
                    .expect("fixed minimum is bound to the same actual issued Task"),
            };
            let (promise, error) = context.promise_callbacks();
            let prepared = match unsafe {
                PreparedMetadataInput::prepare(
                    (context.channel_callback(), promise, error),
                    identity,
                    MinimumPayer(prepaid),
                )
            } {
                Ok(prepared) => prepared,
                Err((_error, body)) => {
                    unknown = Some(body);
                    return Err(NativeHdfsInputFailure::Unavailable);
                }
            };
            pending = Some(prepared);
            let Some(payer) = payer else {
                return Ok(None);
            };
            let capacity = |_| NativeHdfsInputFailure::Capacity;
            let fee = payer
                .reserve_live(Layout::new::<Sink>(), 0)
                .map_err(capacity)?;
            let mutex_layout =
                Layout::from_size_align(64, 8).map_err(|_| NativeHdfsInputFailure::Capacity)?;
            let mutex_fees = [
                payer.reserve_live(mutex_layout, 0).map_err(capacity)?,
                payer.reserve_live(mutex_layout, 0).map_err(capacity)?,
            ];
            #[cfg(feature = "hdfs-reader-test-barriers")]
            if phase.is_some() {
                let _recipe_work = payer
                    .reserve_live(evidence_recipe_working_layout(), 0)
                    .map_err(|_| NativeHdfsInputFailure::Capacity)?;
                let _actual_recipe = evidence_native_source_requests()
                    .map_err(|_| NativeHdfsInputFailure::Capacity)?;
            }
            let producer = Projection::new_for_evidence(
                &payer,
                &workbench,
                context.channel_callback(),
                phase.is_some() || context.withhold_dispatch_ack(),
            )?;
            let observer_plan = Projection::observer_plan(&payer)?;
            let _scope_work = payer
                .reserve_live(Layout::new::<Scope>(), 0)
                .map_err(capacity)?;
            let _original_work = payer
                .reserve_live(Layout::new::<[NativeReaderTestChannelOriginal; 2]>(), 0)
                .map_err(capacity)?;
            let original = payer
                .original_reference()
                .map_err(|_| NativeHdfsInputFailure::OwnerMismatch)?;
            let scope = Scope {
                workbench: Arc::downgrade(&workbench),
                runners: runners.clone(),
                original: payer
                    .original_reference()
                    .map_err(|_| NativeHdfsInputFailure::OwnerMismatch)?,
                producer: producer.clone(),
                release_enabled: phase.is_some(),
                withhold_dispatch_ack: context.withhold_dispatch_ack(),
            };
            let payer_for_signal = payer
                .retain_for_fixed_metadata_construction()
                .map_err(|_| NativeHdfsInputFailure::Unavailable)?;
            let runtime = formats.native_metadata_route();
            let channel = unsafe {
                context.channel_id().reader_metadata_channel_on_prepaid(
                    context.webview(),
                    promise,
                    error,
                    Payer(payer),
                    scope,
                    |slot| context.bind_channel(slot),
                )
            }
            .map_err(|_| NativeHdfsInputFailure::Unavailable)?;
            channel
                .bind_reader_metadata_input(pending.as_mut().expect("actual paid input receipt"))
                .map_err(|_| NativeHdfsInputFailure::OwnerMismatch)?;
            let close_signal = producer.make_close_signal(&payer_for_signal, &channel)?;
            let observer = observer_plan.finish(&producer);
            producer
                .bind_channel(channel.clone())
                .map_err(|_| NativeHdfsInputFailure::Unavailable)?;
            Ok(Some(Box::new(Sink {
                channel: Some(channel),
                runtime,
                original,
                producer,
                observer: std::sync::Mutex::new(Some(observer)),
                close_signal: std::sync::Mutex::new(Some(close_signal)),
                installed: AtomicBool::new(false),
                acknowledged: AtomicBool::new(false),
                refusal_offered: AtomicBool::new(false),
                fee: ManuallyDrop::new(fee),
                mutex_fees: ManuallyDrop::new(mutex_fees),
            })
                as Box<dyn NativeHdfsMetadataDispatchSink>))
        },
    );
    if let Some(body) = unknown {
        return Some(ReaderMetadataInputOutcome::RetainUnknown(body));
    }
    // No prepared value means the callback was never reached: the REAL affine
    // minimum reserve or original Task admission failed before issuance. The
    // selected unsafe constructor's first four admissions are guaranteed by
    // that held source-exact debit; every later native failure returns its body.
    let mut pending = pending?;
    let outcome = match result {
        Ok(Some(accepted)) => {
            let mut accepted = Some(accepted);
            pending.commit(&mut accepted)
        }
        Ok(None) | Err(_) => {
            if pending.has_bound_source() {
                pending.refuse_before_submit()
            } else if context.recipient_current() {
                match context.bind_channel(pending.refusal_binding_slot()) {
                    Ok(()) => pending.refuse_on_ui(),
                    Err(error) => Err(error),
                }
            } else {
                pending.cancel_without_recipient()
            }
        }
    };
    Some(match outcome {
        Ok(receipt) => ReaderMetadataInputOutcome::Committed(receipt),
        Err(_) => pending.retain_unknown(),
    })
}

/// This concrete App callback span is source-quoted and prepaid in the actual
/// Channel Plan while live. Its storage persists independently of event body
/// guard lifetime, so even a first exact Release quota refusal has paid output.
#[cfg(feature = "hdfs-reader-test-barriers")]
struct ReleaseApplicationWork<'a, R: Runtime> {
    context: tauri::ipc::native_ingress::NativeReaderReleaseContext<'a, R>,
    workbench: Option<Arc<Workbench>>,
    runners: Option<HdfsReaderRunners>,
    outcome: Option<ReaderMetadataInputOutcome>,
    _echo: Option<tauri::ipc::reader_test_channel_source::ReaderTestEchoView<'a>>,
}
/// Registered only in the explicit barrier App cohort. Generic owned decoding
/// remains a hard refusal and cannot release a Reader barrier.
#[cfg(feature = "hdfs-reader-test-barriers")]
pub fn release_input_policy<R: Runtime>() -> tauri::ipc::native_ingress::NativeReaderReleaseInput<R>
{
    tauri::ipc::native_ingress::NativeReaderReleaseInput {
        command: "release_hdfs_reader_test_barrier",
        prepare: prepare_release_input::<R>,
    }
}
#[cfg(feature = "hdfs-reader-test-barriers")]
fn prepare_release_input<R: Runtime>(
    context: tauri::ipc::native_ingress::NativeReaderReleaseContext<'_, R>,
) -> Option<ReaderMetadataInputOutcome> {
    if std::any::TypeId::of::<R>() != std::any::TypeId::of::<tauri::Wry>() {
        return None;
    }
    if !super::native_reader_source_census::source_quantities_initialized() {
        return None;
    }
    let mut work = ReleaseApplicationWork {
        context,
        workbench: None,
        runners: None,
        outcome: None,
        _echo: None,
    };
    let state = work.context.webview().try_state::<SelectedHostState>()?;
    let registry = work
        .context
        .webview()
        .try_state::<connection_runtime::ApplicationRegistryState>()?;
    let window = work.context.webview().window_ref();
    work.workbench = Some({
        let windows = state.inner.windows.lock().ok()?;
        windows.workbenches.get(window.label()).cloned()?
    });
    let owner = work.workbench.as_ref()?;
    if !owner.native_metadata_input_source_qualified() {
        return None;
    }
    work.runners = Some(registry.hdfs_reader_runners().ok()?);
    let result = owner.with_native_hdfs_reader_release(
        work.runners.as_ref()?,
        |job| work.context.matches_job(job),
        |echo| {
            use tauri::ipc::reader_test_channel_source::{ReaderTestEchoView, ReaderTestPhase};
            work.context.matches_echo(ReaderTestEchoView {
                correlation: &echo.correlation,
                connection_revision: &echo.connection_revision,
                phase: match echo.phase {
                    prisena_core::host_api::HdfsReaderTestPhase::AfterInitial => {
                        ReaderTestPhase::AfterInitial
                    }
                    prisena_core::host_api::HdfsReaderTestPhase::AfterData => {
                        ReaderTestPhase::AfterData
                    }
                    prisena_core::host_api::HdfsReaderTestPhase::BeforeFinal => {
                        ReaderTestPhase::BeforeFinal
                    }
                    prisena_core::host_api::HdfsReaderTestPhase::C2Isolation => {
                        ReaderTestPhase::C2Isolation
                    }
                },
                bootstrap_digest: &echo.bootstrap_digest,
                supply_nonce: &echo.supply_nonce,
                barrier_nonce: &echo.barrier_nonce,
                range_ordinal: &echo.range_ordinal,
                event_ordinal: &echo.event_ordinal,
                hold_deadline_ns: &echo.hold_deadline_ns,
            })
        },
        |signal| {
            signal
                .as_any()
                .is::<super::native_reader_metadata_producer::CloseSignal>()
        },
        |payer, reply, signal| {
            let source = signal
                .as_any()
                .downcast_ref::<super::native_reader_metadata_producer::CloseSignal>()
                .expect("same existing source owner checked before actual Task release finance");
            Some(
                source.finish_release_input(work.context.callbacks(), reply, || {
                    payer.is_some_and(|payer| payer.try_release(work.context.abort()).is_ok())
                }),
            )
        },
    );
    work.outcome = result.ok().flatten().flatten();
    work.outcome.take()
}

/// Exact source data only. It creates no payer, Task, current or native owner.
/// The parent collector must add these ordered requests and App working rows
/// to its barrier cohort before selecting that artifact.
#[cfg(feature = "hdfs-reader-test-barriers")]
pub(super) fn evidence_native_source_requests() -> Result<[(Layout, usize); 12], E> {
    tauri::ipc::reader_test_channel_source::ReaderTestChannelPlan::evidence_preparation_requests::<
        Payer,
    >()
}

#[cfg(feature = "hdfs-reader-test-barriers")]
pub(super) fn evidence_recipe_working_layout() -> Layout {
    Layout::new::<[(Layout, usize); 12]>()
}

/// Concrete Promise working plus nested invoices/body/UTF16; data only.
#[cfg(feature = "hdfs-reader-test-barriers")]
pub(super) fn cleanup_native_source_requests() -> Result<[(Layout, usize); 20], E> {
    tauri::ipc::reader_test_channel_source::ReaderTestChannelPlan::cleanup_preparation_requests::<
        Payer,
    >(cleanup_caller_layout())
}

#[cfg(all(test, feature = "hdfs-reader-test-barriers"))]
mod cleanup_serde_tests {
    use prisena_core::host_api::*;
    use tauri::ipc::reader_test_channel_source::{
        self as native, ReaderGenerationObservation as G,
    };
    fn compare(job: &str, words: [[u8; 8]; 12], fault: bool, generations: [G; 3]) -> usize {
        let original = native::ReaderOriginalAccountSnapshot {
            live: words,
            admission_closed: false,
            accounting_fault: fault,
        };
        let view = native::ReaderWithheldAckRejectionView {
            job,
            request: &[255; 8],
            succeeded_observed: false,
            original: &original,
            generations,
        };
        let mut storage = [0; native::READER_CLEANUP_REPLY_UNITS];
        let len = native::write_reader_cleanup_rejection(&mut storage, u32::MAX, &view).unwrap();
        let script = String::from_utf16(&storage[..len]).unwrap();
        let raw = script
            .strip_prefix("window.__TAURI_INTERNALS__.runCallback(4294967295,")
            .unwrap()
            .strip_suffix(')')
            .unwrap();
        let dto = HdfsReaderTestWithheldAckRejection {
            code: HdfsReaderTestWithheldAckCode::PostSubmittedWithheldAck,
            job_id: job.into(),
            released_request_ordinal: [255; 8],
            succeeded_observed_before_release: false,
            original_live_at_released_confirmation: HdfsReaderTestOriginalAccountSnapshot {
                live: words,
                admission_closed: false,
                accounting_fault: fault,
            },
            output_generations: generations.map(|g| match g {
                G::Unused => HdfsReaderTestGenerationObservation::Unused,
                G::Retired => HdfsReaderTestGenerationObservation::Retired,
                G::Unavailable => HdfsReaderTestGenerationObservation::Unavailable,
            }),
            host_runner_joined: None,
            last_native_alias_retired: None,
            source_physical_retired: None,
            whole_original_zero: None,
        };
        assert_eq!(
            raw,
            serde_json::to_string(&dto).unwrap(),
            "native fixed grammar must match the sole Rust wire DTO byte for byte"
        );
        assert_eq!(script.len(), len, "ASCII UTF8 bytes equal UTF16 units");
        len
    }
    #[test]
    fn actual_cleanup_formatter_matches_rust_serde_at_exact_maximum_and_all_states() {
        let job = "a".repeat(96);
        assert_eq!(
            compare(&job, [[255; 8]; 12], false, [G::Unavailable; 3]),
            native::READER_CLEANUP_REPLY_UNITS
        );
        compare(
            "job-real",
            [[255; 8]; 12],
            true,
            [G::Unused, G::Retired, G::Unavailable],
        );
        compare("job-real", [[0; 8]; 12], true, [G::Retired; 3]);
    }
}
