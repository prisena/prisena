//! Original-paid blocking runner on the existing closed Host runtime.
//! No Source/Job capture constructor or production Reader dispatch is installed.
//! Actual task join is separate from process reap and every publication receipt.
use super::{ControlArc, HdfsAccessFailure, control_arc_layout, ledger};
use crate::Workbench;
use crate::hdfs_account::reading::{
    NativeReaderRunnerPayment, NativeReaderStartupHold, OriginalReaderHostTask,
    ReadingOperationAccount,
};
use crate::hdfs_reader_export::HdfsRetainedSourceOwner;
use prisena_format_plugin_contract::hdfs_reader::Correlation;
use prisena_format_plugin_host::HostChannelJob;
use std::{
    alloc::Layout,
    future::{Future, poll_fn},
    marker::PhantomData,
    pin::Pin,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context, Poll, Waker},
    thread::ThreadId,
};
use tokio::{
    runtime::{Handle, RuntimeFlavor},
    sync::Notify,
    task::JoinHandle,
};

#[cfg(all(feature = "hdfs-reader-test-barriers", target_os = "macos"))]
mod test_controller;
#[cfg(all(feature = "hdfs-reader-test-barriers", target_os = "macos"))]
pub use test_controller::{
    NativeReaderTestReleasePayer, NativeReaderTestResponsePayer, NativeWithheldAckCleanup,
    ReaderTestEvidenceData, ReaderTestJobRef, ReaderTestReached,
};
pub(crate) const RUNNER_SLOTS: usize = 4;

/// Exact existing infrastructure types, not the missing Reader execution body
/// or a complete runner/backing quote. Only the Core census consumes these.
pub(crate) struct RunnerControlLayouts {
    pub(crate) control: Layout,
    pub(crate) registry: Layout,
    pub(crate) context: Layout,
}
pub(crate) const fn selected_runner_control_layouts() -> RunnerControlLayouts {
    RunnerControlLayouts {
        control: Layout::new::<RunnerControl>(),
        registry: Layout::new::<Registry>(),
        context: Layout::new::<ReaderRunnerContext<'static>>(),
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReaderRunnerFailure {
    Unavailable,
    Funding,
    Canceled,
    Deadline,
    Runtime,
    Panicked,
}
type Result<T> = std::result::Result<T, ReaderRunnerFailure>;

/// Original native ownership, not IDs/amounts supplied by a renderer. There is
/// deliberately no constructor: HD15 must bind the real HDFS Source and Host
/// Job/current authority before its application caller can produce this value.
pub struct NativeReaderJobCapture {
    source: HdfsRetainedSourceOwner,
    job: HostChannelJob,
    reading: ReadingOperationAccount,
    startup: NativeReaderStartupHold,
    owner: Arc<Workbench>,
}

/// Only this Core producer creates these after actual observed task completion
/// and after the last private control/Box/JoinHandle backing has been destroyed.
pub(crate) struct ReaderRunnerJoined {
    correlation: Correlation,
}
impl ReaderRunnerJoined {
    pub(crate) fn correlation(&self) -> &Correlation {
        &self.correlation
    }
}
/// Distinct no-submit fact; never a task-join or Reader-reap report.
pub(crate) struct ReaderRunnerUnsubmitted {
    correlation: Correlation,
}
/// The original-intention task has no future Job identity. Only this sole
/// registry emits its retirement after physical local destruction/join.
pub(crate) struct ReaderOriginalTaskRetired {
    original: ledger::OperationAccount,
    joined: bool,
}
impl ReaderOriginalTaskRetired {
    pub(crate) fn original(&self) -> &ledger::OperationAccount {
        &self.original
    }
    pub(crate) fn joined(&self) -> bool {
        self.joined
    }
}
impl ReaderRunnerUnsubmitted {
    pub(crate) fn correlation(&self) -> &Correlation {
        &self.correlation
    }
}

/// Source-owned task Box was prepaid by its genuine current before construct.
/// run/cancel must consume/unbox that exact Box before its controller fact and
/// keep original outcome/URI through all native aliases. No new Source/Job.
pub trait NativeRetainedBlockingWork: Send + 'static {
    fn reserve_runner(
        &self,
        actual: Layout,
    ) -> ledger::BudgetResult<crate::host::NativeRetainedRunnerPayment>;
    fn run(self: Box<Self>, context: NativeRetainedBlockingContext<'_>) -> Result<()>;
    fn cancel(self: Box<Self>, error: crate::host::NativeRetainedUiError);
}
struct RetainedWork {
    task: Option<Box<dyn NativeRetainedBlockingWork>>,
}
impl Drop for RetainedWork {
    fn drop(&mut self) {
        if let Some(task) = self.task.take() {
            if std::thread::panicking() {
                std::mem::forget(task);
            } else {
                task.cancel(crate::host::NativeRetainedUiError::Cancelled);
            }
        }
    }
}
/// The real selected blocking thread alone creates this context. No Handle,
/// nonce, amount or UI thread can construct it; it is thread-affine.
pub struct NativeRetainedBlockingContext<'a> {
    control: &'a RunnerControl,
    runtime: tokio::runtime::Id,
    thread: ThreadId,
    _affinity: PhantomData<*mut ()>,
}
impl NativeRetainedBlockingContext<'_> {
    fn retained_payment(&self) -> Result<&crate::host::NativeRetainedRunnerPayment> {
        if std::thread::current().id() != self.thread
            || Handle::try_current().map(|h| h.id()).ok() != Some(self.runtime)
            || self.control.canceled.load(Ordering::Acquire)
        {
            return Err(ReaderRunnerFailure::Canceled);
        }
        self.control
            .payment
            .as_ref()
            .and_then(RunnerPayment::retained_payment)
            .ok_or(ReaderRunnerFailure::Funding)
    }

    pub fn checkpoint(&self) -> Result<()> {
        self.retained_payment()?
            .checkpoint()
            .map_err(|_| ReaderRunnerFailure::Canceled)
    }

    pub(crate) fn check_response_delivery(&self) -> Result<()> {
        self.retained_payment()?
            .check_response_delivery()
            .map_err(|_| ReaderRunnerFailure::Canceled)?;
        if self.control.canceled.load(Ordering::Acquire) {
            return Err(ReaderRunnerFailure::Canceled);
        }
        Ok(())
    }
    pub fn retain_current_controls(
        &self,
        hold: Option<prisena_format_plugin_host::NativeRetainedCurrentControlHold>,
    ) -> Result<()> {
        let mut state = self.control.state();
        if state.retained_scope.is_some() {
            return Err(ReaderRunnerFailure::Funding);
        }
        state.retained_scope = hold;
        Ok(())
    }
}
#[allow(
    clippy::large_enum_variant,
    reason = "the complete capture stays in the original measured Box, not an unpriced secondary allocation"
)]
enum Work {
    Native(NativeReaderJobCapture),
    Retained(RetainedWork),
    Intention(crate::host::NativeReaderIntentionCapture),
    #[cfg(test)]
    AckProbe(crate::host::NativeAckProbe),
    #[cfg(test)]
    Probe(tests::Probe),
    #[cfg(test)]
    IntentionProbe(tests::IntentionProbe),
}

struct RunnerState {
    work: Option<Work>,
    handle: Handle,
}
struct RunningState {
    boxed: Option<Box<RunnerState>>,
    control: ControlArc<RunnerControl>,
}
impl Drop for RunningState {
    fn drop(&mut self) {
        // The Box and ALL its actual captures are freed before this signal.
        drop(self.boxed.take());
        self.control.record_local_retirement();
    }
}

struct CompletionState {
    join: Option<JoinHandle<()>>,
    submitted: bool,
    joined: bool,
    outcome: Option<Result<()>>,
    fault: bool,
    started: bool,
    pending: Option<Box<RunnerState>>,
    drain_waker: Option<Waker>,
    retained_scope: Option<prisena_format_plugin_host::NativeRetainedCurrentControlHold>,
    #[cfg(all(feature = "hdfs-reader-test-barriers", target_os = "macos"))]
    test_controller: Option<test_controller::Controller>,
}
struct RunnerControl {
    canceled: AtomicBool,
    #[cfg(all(feature = "hdfs-reader-test-barriers", target_os = "macos"))]
    withheld_signal: prisena_format_plugin_host::NativeMetadataLifecycleSignal,
    local_retired: AtomicBool,
    state: Option<Mutex<CompletionState>>,
    changed: Option<Notify>,
    // Last: all actual control/notification backing must die before this hold.
    payment: Option<RunnerPayment>,
}
// Keep the actual large retained owner inline in the already-paid control.
// Only private constructors select one lane; no unpriced indirection is added.
mod task_scope;
use task_scope::RunnerPayment;
pub(crate) use task_scope::selected_native_runner_task_source_layouts;

enum ReaderPayment {
    Native(NativeReaderRunnerPayment),
    Intention(OriginalReaderHostTask),
}
struct RunnerOriginalPayment {
    reader: Option<ReaderPayment>,
    retained: Option<crate::host::NativeRetainedRunnerPayment>,
}
impl RunnerOriginalPayment {
    fn native(payment: NativeReaderRunnerPayment) -> Self {
        Self {
            reader: Some(ReaderPayment::Native(payment)),
            retained: None,
        }
    }
    fn intention(payment: OriginalReaderHostTask) -> Self {
        Self {
            reader: Some(ReaderPayment::Intention(payment)),
            retained: None,
        }
    }
    fn retained(payment: crate::host::NativeRetainedRunnerPayment) -> Self {
        Self {
            reader: None,
            retained: Some(payment),
        }
    }
    fn intention_task(&self) -> Option<&OriginalReaderHostTask> {
        match (&self.reader, &self.retained) {
            (Some(ReaderPayment::Intention(task)), None) => Some(task),
            _ => None,
        }
    }
    fn retained_payment(&self) -> Option<&crate::host::NativeRetainedRunnerPayment> {
        match (&self.reader, &self.retained) {
            (None, Some(payment)) => Some(payment),
            _ => None,
        }
    }
    fn checkpoint(&self) -> ledger::BudgetResult<()> {
        match (&self.reader, &self.retained) {
            (Some(ReaderPayment::Native(payment)), None) => payment.checkpoint(),
            (Some(ReaderPayment::Intention(payment)), None) => payment.checkpoint(),
            (None, Some(payment)) => payment.checkpoint(),
            _ => Err(ledger::BudgetFailure::Accounting),
        }
    }
    fn deadline(&self) -> std::time::Instant {
        match (&self.reader, &self.retained) {
            (Some(ReaderPayment::Native(payment)), None) => payment.deadline(),
            (Some(ReaderPayment::Intention(payment)), None) => payment.deadline(),
            (None, Some(payment)) => payment.deadline(),
            // Invalid private lane state is closed immediately, never a new
            // deadline extension. checkpoint reports the accounting failure.
            _ => std::time::Instant::now(),
        }
    }
    fn belongs_to(&self, original: &ledger::OperationAccount) -> bool {
        match (&self.reader, &self.retained) {
            (Some(ReaderPayment::Native(payment)), None) => payment.belongs_to(original),
            (Some(ReaderPayment::Intention(payment)), None) => payment.belongs_to(original),
            (None, Some(payment)) => payment.belongs_to(original),
            _ => false,
        }
    }
    fn retired(self, joined: bool) -> ledger::BudgetResult<()> {
        match (self.reader, self.retained) {
            (Some(ReaderPayment::Native(payment)), None) => {
                let correlation = *payment.correlation();
                if joined {
                    payment.joined(ReaderRunnerJoined { correlation })
                } else {
                    payment.unsubmitted(ReaderRunnerUnsubmitted { correlation })
                }
            }
            (Some(ReaderPayment::Intention(payment)), None) => {
                let proof = ReaderOriginalTaskRetired {
                    original: payment.original().clone(),
                    joined,
                };
                payment.physical_retired(proof)
            }
            (None, Some(payment)) => {
                payment.physically_retired();
                Ok(())
            }
            invalid => {
                // A corrupted lane cannot mint a physical retirement or drop
                // a different actual original while reporting a small error.
                std::mem::forget(invalid);
                Err(ledger::BudgetFailure::Accounting)
            }
        }
    }
}
impl RunnerControl {
    fn state(&self) -> MutexGuard<'_, CompletionState> {
        match self.state.as_ref().expect("live runner state").lock() {
            Ok(state) => state,
            Err(poison) => {
                let mut state = poison.into_inner();
                state.fault = true;
                state
            }
        }
    }
    fn changed(&self) -> &Notify {
        self.changed.as_ref().expect("live runner notification")
    }
    fn record_local_retirement(&self) {
        self.local_retired.store(true, Ordering::Release);
        let wake = self.state().drain_waker.take();
        if let Some(wake) = wake {
            wake.wake();
        }
        self.changed().notify_waiters();
    }
    /// No capture destruction here: a pending Opening/Window fence may call
    /// this while holding its state mutex. The actual runner still consumes
    /// the queued Box and the registry still owns and joins the real task.
    #[cfg(target_os = "macos")]
    fn request_native_metadata_cancel(&self) {
        if self.canceled.swap(true, Ordering::AcqRel) {
            return;
        }
        if let Some(task) = self
            .payment
            .as_ref()
            .and_then(RunnerPayment::intention_task)
        {
            task.original().close_admission();
        }
        self.changed().notify_waiters();
    }
    fn cancel(&self) {
        self.canceled.store(true, Ordering::Release);
        if let Some(payment) = self
            .payment
            .as_ref()
            .and_then(RunnerPayment::retained_payment)
        {
            payment.cancel();
        }

        // A queued closure owns only the control handle. Reclaiming its not-yet
        // claimed paid Box makes future execution incapable of doing Reader or
        // prep work, even if spawn panicked before returning a JoinHandle.
        let pending = {
            let mut state = self.state();
            if !state.started {
                let pending = state.pending.take();
                if pending.is_some() {
                    state.outcome = Some(Err(ReaderRunnerFailure::Canceled));
                }
                pending
            } else {
                None
            }
        };
        if let Some(pending) = pending {
            drop(pending);
            self.record_local_retirement();
        }
        self.changed().notify_waiters();
    }
}
impl Drop for RunnerControl {
    fn drop(&mut self) {
        let mut state = match self.state.take().expect("one runner mutex").into_inner() {
            Ok(state) => state,
            Err(poison) => {
                let mut state = poison.into_inner();
                state.fault = true;
                state
            }
        };
        drop(state.pending.take());
        drop(state.drain_waker.take());
        {
            let _changed = self.changed.take();
        }
        #[cfg(all(feature = "hdfs-reader-test-barriers", target_os = "macos"))]
        if let Some(controller) = state.test_controller.take() {
            if controller.writer_live() {
                state.fault = true;
            }
            // Every copied identity, wake alias and writer goes before payment.
            drop(controller);
        }
        let retained_scope = state.retained_scope.take();
        let payment = self.payment.take().expect("one original runner payment");
        drop(retained_scope); // actual last copied control alias precedes Task source fact
        if !state.fault && !state.submitted && state.join.is_none() {
            let _ = payment.retired(false);
        } else if !state.fault
            && state.joined
            && state.join.is_none()
            && self.local_retired.load(Ordering::Acquire)
        {
            let _ = payment.retired(true);
        } else {
            // Lost/ambiguous task ownership is not a completed join. Retain the
            // real original hold and any unobserved handle, not copied amounts.
            std::mem::forget(state.join.take());
            std::mem::forget(payment);
        }
    }
}

struct RegistryState {
    slots: [Option<ControlArc<RunnerControl>>; RUNNER_SLOTS],
    closed: bool,
    fault: bool,
}
struct Registry {
    handle: Option<Handle>,
    state: Option<Mutex<RegistryState>>,
    changed: Option<Notify>,
    payment: Option<ledger::PersistentReservation>,
}
impl Registry {
    fn state(&self) -> MutexGuard<'_, RegistryState> {
        match self.state.as_ref().expect("live runner registry").lock() {
            Ok(state) => state,
            Err(poison) => {
                let mut state = poison.into_inner();
                state.fault = true;
                state.closed = true;
                state
            }
        }
    }
    fn changed(&self) -> &Notify {
        self.changed.as_ref().expect("live registry notification")
    }
    fn handle(&self) -> &Handle {
        self.handle.as_ref().expect("live selected runtime handle")
    }
}
impl Drop for Registry {
    fn drop(&mut self) {
        let state = match self.state.take().expect("one registry mutex").into_inner() {
            Ok(state) => state,
            Err(poison) => {
                let mut state = poison.into_inner();
                state.fault = true;
                state
            }
        };
        let mut payment = self.payment.take().expect("one registry payment");
        if state.fault || state.slots.iter().any(Option::is_some) {
            payment.abandon();
        }
        drop(state);
        {
            let _changed = self.changed.take();
        }
        drop(self.handle.take());
        payment.retired_after_owned_drop();
        drop(payment);
    }
}

/// Opaque handle to the one selected closed runtime. Cloning shares the same
/// fixed registry/payment; it creates no queue, task, runtime or new allowance.
#[derive(Clone)]
pub struct HdfsReaderRunners(ControlArc<Registry>);
fn registry_owned_layout() -> super::Result<Layout> {
    let bytes = control_arc_layout::<Registry>()?
        .checked_add(ledger::MUTEX_BACKING_BYTES)
        .and_then(|n| {
            n.checked_add(std::mem::size_of::<
                [Option<ControlArc<RunnerControl>>; RUNNER_SLOTS],
            >())
        })
        .and_then(|n| n.checked_add(notification_backing()))
        .ok_or(HdfsAccessFailure::Funding)?;
    Layout::from_size_align(bytes, std::mem::align_of::<Registry>())
        .map_err(|_| HdfsAccessFailure::Funding)
}

impl HdfsReaderRunners {
    #[cfg(test)]
    pub(in crate::connection_registry::hdfs_access) fn test_registry_requested_bytes() -> usize {
        registry_owned_layout().unwrap().size()
    }
    /// Same actual original Task notification, including normal metadata mode
    /// with no test controller. No new watch, Arc backing, queue or task exists.
    #[cfg(target_os = "macos")]
    pub fn wake_native_metadata_source(
        &self,
        original: &crate::hdfs_account::NativeReaderTestChannelOriginal,
    ) -> Result<bool> {
        let registry = self.0.state();
        if registry.fault {
            return Err(ReaderRunnerFailure::Runtime);
        }
        for control in registry.slots.iter().flatten() {
            if control
                .payment
                .as_ref()
                .and_then(RunnerPayment::intention_task)
                .is_some_and(|task| original.matches_actual_task(task))
            {
                control.changed().notify_waiters();
                return Ok(true);
            }
        }
        Ok(false) // no live slot is not join/reap/native retirement proof
    }
    /// Exact same original slot only. Mark/close/wake without synchronously
    /// destroying a queued native capture under any Window/funding lock.
    #[cfg(target_os = "macos")]
    pub fn cancel_native_metadata_source(
        &self,
        original: &crate::hdfs_account::NativeReaderTestChannelOriginal,
    ) -> Result<bool> {
        let registry = self.0.state();
        for control in registry.slots.iter().flatten() {
            if control
                .payment
                .as_ref()
                .and_then(RunnerPayment::intention_task)
                .is_some_and(|task| original.matches_actual_task(task))
            {
                control.request_native_metadata_cancel();
                return Ok(true);
            }
        }
        Ok(false) // absence is not a task-join or source-free proof
    }
    pub fn dispatch_retained(&self, task: Box<dyn NativeRetainedBlockingWork>) -> Result<()> {
        let mut request = self.submit_work(
            Work::Retained(RetainedWork { task: Some(task) }),
            None,
            #[cfg(test)]
            tests::SubmitFault::None,
        )?;
        // Actual fixed registry now owns the sole real JoinHandle. This is only
        // requester handoff, never a Reader ACK or producer/join receipt.
        drop(request.control.take());
        Ok(())
    }
    pub fn cancel_retained_window(&self, window: &str) {
        let controls: [Option<ControlArc<RunnerControl>>; RUNNER_SLOTS] = {
            let registry = self.0.state();
            std::array::from_fn(|at| {
                registry.slots[at]
                    .as_ref()
                    .filter(|control| {
                        control
                            .payment
                            .as_ref()
                            .and_then(RunnerPayment::retained_payment)
                            .is_some_and(|payment| payment.window_matches(window))
                    })
                    .cloned()
            })
        };
        for control in controls.into_iter().flatten() {
            control.cancel();
        }
    }

    #[cfg(test)]
    pub(crate) fn dispatch_ack_probe(
        &self,
        capture: crate::host::NativeAckProbe,
    ) -> Result<ReaderRunnerRequest> {
        self.submit_work(Work::AckProbe(capture), None, tests::SubmitFault::None)
    }
    pub(crate) fn dispatch_intention(
        &self,
        capture: crate::host::NativeReaderIntentionCapture,
    ) -> Result<ReaderRunnerRequest> {
        self.submit_work(
            Work::Intention(capture),
            None,
            #[cfg(test)]
            tests::SubmitFault::None,
        )
    }
    pub(in crate::connection_registry::hdfs_access) fn new(handle: &Handle) -> super::Result<Self> {
        if handle.runtime_flavor() != RuntimeFlavor::CurrentThread {
            return Err(HdfsAccessFailure::Funding);
        }
        let layout = registry_owned_layout()?;
        let payment = ledger::HdfsAggregate::global()
            .reserve_persistent_owned(layout)
            .map_err(|_| HdfsAccessFailure::Funding)?;
        let inner = ControlArc::new(Registry {
            handle: Some(handle.clone()),
            state: Some(Mutex::new(RegistryState {
                slots: std::array::from_fn(|_| None),
                closed: false,
                fault: false,
            })),
            // SAFETY: this exact containing Registry/RunnerControl Arc was
            // original-paid above, including the actual inline Notify. The
            // selected source NativeGate has no lazy heap mutex allocation.
            changed: Some(unsafe { Notify::from_prepaid_native_control() }),
            payment: Some(payment),
        });
        drop(inner.state());
        Ok(Self(inner))
    }

    pub fn dispatch(&self, capture: Option<NativeReaderJobCapture>) -> Result<ReaderRunnerRequest> {
        let capture = capture.ok_or(ReaderRunnerFailure::Unavailable)?;
        let correlation = *capture.startup.debit().correlation();
        if !capture
            .startup
            .debit()
            .matches(capture.reading.preparation_account(), &correlation)
        {
            return Err(ReaderRunnerFailure::Funding);
        }
        // No constructor currently supplies this capture. Even a future native
        // caller gets no read/publication success from this infrastructure slice.
        self.submit(Work::Native(capture), correlation)
    }

    fn submit(&self, work: Work, correlation: Correlation) -> Result<ReaderRunnerRequest> {
        #[cfg(test)]
        {
            self.submit_inner(work, correlation, tests::SubmitFault::None)
        }
        #[cfg(not(test))]
        {
            self.submit_inner(work, correlation)
        }
    }
    fn submit_inner(
        &self,
        work: Work,
        correlation: Correlation,
        #[cfg(test)] fault: tests::SubmitFault,
    ) -> Result<ReaderRunnerRequest> {
        self.submit_work(
            work,
            Some(correlation),
            #[cfg(test)]
            fault,
        )
    }
    fn submit_work(
        &self,
        work: Work,
        correlation: Option<Correlation>,
        #[cfg(test)] fault: tests::SubmitFault,
    ) -> Result<ReaderRunnerRequest> {
        let bytes = if matches!(&work, Work::Retained(_)) {
            selected_retained_runner_bytes().map_err(|_| ReaderRunnerFailure::Funding)?
        } else {
            selected_runner_bytes().map_err(|_| ReaderRunnerFailure::Funding)?
        };
        let startup = match &work {
            Work::Native(capture) => Some(&capture.startup),
            Work::Intention(_) => None,
            Work::Retained(_) => None,
            #[cfg(test)]
            Work::AckProbe(_) => None,
            #[cfg(test)]
            Work::Probe(probe) => Some(&probe.startup),
            #[cfg(test)]
            Work::IntentionProbe(_) => None,
        };
        if let Some(startup) = startup {
            startup
                .check_runner_layout(&correlation.ok_or(ReaderRunnerFailure::Funding)?, bytes)
                .map_err(|_| ReaderRunnerFailure::Funding)?;
        }
        let mut registry = self.0.state();
        if registry.closed || registry.fault {
            return Err(ReaderRunnerFailure::Unavailable);
        }
        let slot = registry
            .slots
            .iter()
            .position(Option::is_none)
            .ok_or(ReaderRunnerFailure::Funding)?;
        let payment = match &work {
            Work::Retained(task) => RunnerPayment::retained(
                task.task
                    .as_ref()
                    .expect("actual retained task")
                    .reserve_runner(
                        Layout::from_size_align(bytes, 128)
                            .map_err(|_| ReaderRunnerFailure::Funding)?,
                    )
                    .map_err(|_| ReaderRunnerFailure::Funding)?,
            ),

            #[cfg(test)]
            Work::AckProbe(probe) => {
                if correlation.is_some() {
                    return Err(ReaderRunnerFailure::Funding);
                }
                probe
                    .task
                    .begin(bytes)
                    .map_err(|_| ReaderRunnerFailure::Funding)?;
                RunnerPayment::intention(probe.task.retain())
            }
            Work::Intention(capture) => {
                if correlation.is_some() {
                    return Err(ReaderRunnerFailure::Funding);
                }
                capture
                    .task
                    .begin(bytes)
                    .map_err(|_| ReaderRunnerFailure::Funding)?;
                RunnerPayment::intention(capture.task.retain())
            }
            #[cfg(test)]
            Work::IntentionProbe(probe) => {
                if correlation.is_some() {
                    return Err(ReaderRunnerFailure::Funding);
                }
                RunnerPayment::intention(probe.begin_task(bytes)?)
            }
            _ => {
                let payment = startup
                    .expect("correlated runner hold")
                    .begin_runner()
                    .map_err(|_| ReaderRunnerFailure::Funding)?;
                if Some(payment.correlation()) != correlation.as_ref() {
                    return Err(ReaderRunnerFailure::Funding);
                }
                RunnerPayment::native(payment)
            }
        };
        let control = ControlArc::new(RunnerControl {
            canceled: AtomicBool::new(false),
            #[cfg(all(feature = "hdfs-reader-test-barriers", target_os = "macos"))]
            withheld_signal: prisena_format_plugin_host::NativeMetadataLifecycleSignal::new(),
            local_retired: AtomicBool::new(false),
            state: Some(Mutex::new(CompletionState {
                join: None,
                submitted: false,
                joined: false,
                outcome: None,
                fault: false,
                started: false,
                pending: None,
                drain_waker: None,
                retained_scope: None,
                #[cfg(all(feature = "hdfs-reader-test-barriers", target_os = "macos"))]
                test_controller: match &work {
                    Work::Intention(capture) => {
                        if capture.reader_test_withhold_dispatch_ack {
                            if capture.reader_test_barrier.is_some() {
                                return Err(ReaderRunnerFailure::Funding);
                            }
                            Some(test_controller::Controller::withheld_ack(
                                capture.reader_test_channel_prepared,
                            ))
                        } else {
                            capture.reader_test_barrier.map(|phase| {
                                test_controller::Controller::selected_with_channel(
                                    phase,
                                    capture.reader_test_channel_prepared,
                                )
                            })
                        }
                    }
                    _ => None,
                },
            })),
            // SAFETY: this exact containing Registry/RunnerControl Arc was
            // original-paid above, including the actual inline Notify. The
            // selected source NativeGate has no lazy heap mutex allocation.
            changed: Some(unsafe { Notify::from_prepaid_native_control() }),
            payment: Some(payment),
        });
        drop(control.state());
        let state = Box::new(RunnerState {
            work: Some(work),
            handle: self.0.handle().clone(),
        });
        control.state().pending = Some(state);
        registry.slots[slot] = Some(control.clone());
        drop(registry);
        // Never hold the IO driver's registry mutex across OS/pool submission.
        // A close after slot admission cancels this already-paid attempt; its
        // first blocking checkpoint will refuse work before any Reader action.
        if control.canceled.load(Ordering::Acquire) {
            control.cancel();
            let mut registry = self.0.state();
            if registry.slots[slot]
                .as_ref()
                .is_some_and(|current| current.same(&control))
            {
                drop(registry.slots[slot].take());
            } else {
                registry.fault = true;
                control.state().fault = true;
            }
            drop(registry);
            self.0.changed().notify_waiters();
            return Err(ReaderRunnerFailure::Canceled);
        }
        // Before the first possible submission, including a panicking spawn.
        // A panic cannot safely assert that Tokio created no task.
        control.state().submitted = true;
        let join = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            #[cfg(test)]
            if matches!(fault, tests::SubmitFault::BeforeSubmit) {
                panic!("injected ambiguous before-submit panic");
            }
            let scope = control
                .payment
                .as_ref()
                .expect("actual prepaid runner")
                .scope();
            let handle = self.0.handle();
            let entered = handle.enter();
            // SAFETY: this exact fixed runner_closure source/Task family was
            // paid by the SAME original Runner before Scope/control/Box. The
            // runtime's separate structural source owns its fixed cold pool.
            let result = unsafe {
                tokio::native_current_funding::spawn_blocking_native(
                    runner_closure(control.clone()),
                    &scope,
                    bytes::native_funding::IpcCharge::Control,
                )
            };
            drop(entered);
            drop(scope);
            let join = match result {
                Ok(join) => join,
                Err((_error, uncalled)) => {
                    // The source returned the SAME uncalled F and constructed
                    // no Task. Physically discard F and pending captures first.
                    drop(uncalled);
                    control.state().submitted = false;
                    control.cancel();
                    return Err(ReaderRunnerFailure::Funding);
                }
            };
            #[cfg(test)]
            if matches!(fault, tests::SubmitFault::AfterSubmit) {
                drop(join); // actual accepted task; its handle was lost before publication
                panic!("injected ambiguous after-submit panic");
            }
            Ok(join)
        })) {
            Ok(Ok(join)) => join,
            Ok(Err(error)) => {
                let mut registry = self.0.state();
                if registry.slots[slot]
                    .as_ref()
                    .is_some_and(|current| current.same(&control))
                {
                    drop(registry.slots[slot].take());
                } else {
                    registry.fault = true;
                    control.state().fault = true;
                }
                drop(registry);
                self.0.changed().notify_waiters();
                return Err(error);
            }
            Err(_) => {
                control.state().fault = true;
                let mut registry = self.0.state();
                registry.fault = true;
                registry.closed = true;
                drop(registry);
                self.close(); // cancel ALL already-admitted work, not only this slot
                return Err(ReaderRunnerFailure::Panicked);
            }
        };
        control.state().join = Some(join);
        self.0.changed().notify_waiters();
        Ok(ReaderRunnerRequest {
            control: Some(control),
        })
    }

    pub fn close(&self) {
        let mut registry = self.0.state();
        registry.closed = true;
        let admitted = registry.slots.clone();
        drop(registry);
        for control in admitted.into_iter().flatten() {
            control.cancel();
        }
        self.0.changed().notify_waiters();
    }
    pub fn is_drained(&self) -> bool {
        let registry = self.0.state();
        !registry.fault && registry.slots.iter().all(Option::is_none)
    }
    /// No application capture/producer remains and every obtainable handle has
    /// actually joined. Ambiguous handle-less tasks may remain quarantined;
    /// this permits runtime teardown, NEVER a per-task join/refund receipt.
    pub(crate) fn ready_for_runtime_shutdown(&self) -> bool {
        let registry = self.0.state();
        registry.slots.iter().flatten().all(|control| {
            let state = control.state();
            state.fault && state.join.is_none() && control.local_retired.load(Ordering::Acquire)
        })
    }
    /// Polled by the continuously driven original IO thread, never a detached
    /// reaper. Every real JoinHandle is consumed here once, even after cancel.
    pub async fn drive_one(&self) -> super::Result<()> {
        loop {
            let faulted = self.0.state().fault;
            if faulted {
                self.close();
            }
            let changed = self.0.changed().notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            tokio::select! {
                _ = &mut changed => {},
                result = poll_fn(|cx| self.poll_join(cx)) => return result,
            }
        }
    }
    pub async fn shutdown(&self) -> super::Result<()> {
        self.close();
        while !self.is_drained() {
            self.drive_one().await?;
        }
        Ok(())
    }
    fn poll_join(&self, cx: &mut Context<'_>) -> Poll<super::Result<()>> {
        let mut registry = self.0.state();
        let faulted = registry.fault;
        let RegistryState { slots, fault, .. } = &mut *registry;
        let mut undrained = false;
        for slot in slots {
            let Some(control) = slot else {
                continue;
            };
            let mut state = control.state();
            state.drain_waker = Some(cx.waker().clone());
            #[cfg(all(feature = "hdfs-reader-test-barriers", target_os = "macos"))]
            if state.joined && state.join.is_none() {
                if state
                    .test_controller
                    .as_ref()
                    .is_some_and(|c| c.writer_live())
                {
                    // A surviving writer is unknown close/reuse ownership. Keep
                    // this whole real slot/payment; never free it for a new Job.
                    state.fault = true;
                    *fault = true;
                    return Poll::Ready(Err(HdfsAccessFailure::TaskFailed));
                }
                if state
                    .test_controller
                    .as_ref()
                    .is_some_and(|c| c.delivery_live() || c.evidence_pending())
                {
                    undrained = true;
                    continue;
                }
                if !state.fault && control.local_retired.load(Ordering::Acquire) {
                    drop(state.drain_waker.take());
                    drop(state);
                    let retired = slot.take();
                    drop(registry);
                    drop(retired);
                    return Poll::Ready(Ok(()));
                }
            }
            let Some(join) = state.join.as_mut() else {
                if !state.fault || !control.local_retired.load(Ordering::Acquire) {
                    undrained = true;
                } else {
                    drop(state.drain_waker.take());
                }
                continue;
            };
            undrained = true;
            let Poll::Ready(result) = Pin::new(join).poll(cx) else {
                continue;
            };
            drop(state.join.take());
            drop(state.drain_waker.take());
            if !control.local_retired.load(Ordering::Acquire) {
                state.fault = true;
                *fault = true;
                return Poll::Ready(Err(HdfsAccessFailure::TaskFailed));
            }
            if result.is_err() {
                state.outcome = Some(Err(ReaderRunnerFailure::Panicked));
            }
            state.joined = true;
            #[cfg(all(feature = "hdfs-reader-test-barriers", target_os = "macos"))]
            if state
                .test_controller
                .as_ref()
                .is_some_and(|c| c.writer_live() || c.delivery_live() || c.evidence_pending())
            {
                drop(state);
                control.changed().notify_waiters();
                // Physical task join is real, but the SAME slot still owns the
                // event/control aliases. Existing drive_one resumes on guard Drop.
                return Poll::Ready(Ok(()));
            }
            drop(state);
            control.changed().notify_waiters();
            let retired = slot.take();
            drop(registry);
            drop(retired);
            return Poll::Ready(Ok(()));
        }
        if faulted && !undrained {
            return Poll::Ready(Err(HdfsAccessFailure::TaskFailed));
        }
        Poll::Pending
    }
}

/// This requester owns no JoinHandle. Its cancellation wakes the real producer;
/// the fixed registry still joins it and retains every original payment.
pub struct ReaderRunnerRequest {
    control: Option<ControlArc<RunnerControl>>,
}
impl ReaderRunnerRequest {
    /// Non-ACK responsibility transfer for the actual fixed metadata source.
    /// The private source proof exists only after the same early Task was
    /// consumed and its paid sink was checked. This creates no Job or credit.
    #[cfg(target_os = "macos")]
    pub(crate) fn transfer_native_metadata_cancel(
        mut self,
        proof: &crate::host::NativeReaderMetadataHandoff<'_>,
    ) -> Result<NativeReaderMetadataCancellationOwner> {
        let control = self.control.as_ref().ok_or(ReaderRunnerFailure::Runtime)?;
        let task = control
            .payment
            .as_ref()
            .and_then(RunnerPayment::intention_task)
            .ok_or(ReaderRunnerFailure::Funding)?;
        if !proof.matches(task) {
            return Err(ReaderRunnerFailure::Funding);
        }
        Ok(NativeReaderMetadataCancellationOwner {
            control: self.control.take(),
        })
    }
    pub async fn finish(self) -> Result<()> {
        let control = self.control.as_ref().expect("live runner request");
        loop {
            let changed = control.changed().notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            {
                let mut state = control.state();
                if state.fault {
                    return Err(ReaderRunnerFailure::Runtime);
                }
                if state.joined {
                    return state
                        .outcome
                        .take()
                        .unwrap_or(Err(ReaderRunnerFailure::Runtime));
                }
            }
            changed.await;
        }
    }
}
impl Drop for ReaderRunnerRequest {
    fn drop(&mut self) {
        if let Some(control) = self.control.take() {
            control.cancel();
        }
    }
}

/// Move-only pre-ACK cancellation obligation. This aliases the existing paid
/// control, never owns a JoinHandle or claims retirement/Ready/accepted Job.
/// Pending Opening/Source owns it; only a genuine recorded ACK may disarm it.
#[cfg(target_os = "macos")]
pub(crate) struct NativeReaderMetadataCancellationOwner {
    control: Option<ControlArc<RunnerControl>>,
}
#[cfg(target_os = "macos")]
impl NativeReaderMetadataCancellationOwner {
    pub(crate) fn acknowledge(
        mut self,
        ack: &crate::host::NativeReaderMetadataAcknowledged<'_>,
    ) -> Result<()> {
        let control = self.control.as_ref().ok_or(ReaderRunnerFailure::Runtime)?;
        let task = control
            .payment
            .as_ref()
            .and_then(RunnerPayment::intention_task)
            .ok_or(ReaderRunnerFailure::Funding)?;
        if !ack.matches(task) {
            return Err(ReaderRunnerFailure::Funding);
        }
        drop(self.control.take());
        Ok(())
    }
}
#[cfg(target_os = "macos")]
impl Drop for NativeReaderMetadataCancellationOwner {
    fn drop(&mut self) {
        if let Some(control) = self.control.take() {
            // Exact once request/wake. It deliberately leaves queued capture
            // destruction and genuine join/reap to the existing fixed runner.
            control.request_native_metadata_cancel();
        }
    }
}

/// Thread-affine bridge, created only in the actual selected blocking closure.
/// It cannot be sent, cloned, decoded or made from an arbitrary caller Handle.
pub(crate) struct ReaderRunnerContext<'a> {
    handle: &'a Handle,
    runtime: tokio::runtime::Id,
    thread: ThreadId,
    control: &'a RunnerControl,
    _thread_affinity: PhantomData<*mut ()>,
}
impl ReaderRunnerContext<'_> {
    pub(crate) fn reserve_reader(
        &self,
        registry: &super::reader_registry::ReaderRegistry,
        request: super::reader_registry::ReaderReservationRequest,
    ) -> super::Result<super::reader_registry::ReaderReservationReady> {
        self.checkpoint().map_err(|_| HdfsAccessFailure::Canceled)?;
        let result = self.handle.block_on(registry.reserve(request)?);
        self.checkpoint().map_err(|_| HdfsAccessFailure::Canceled)?;
        result
    }
    pub(crate) fn prepare_reader(
        &self,
        registry: &super::reader_registry::ReaderRegistry,
        request: super::reader_registry::ReaderPreparationRequest,
    ) -> super::Result<super::reader_registry::ReaderPreparationReady> {
        self.checkpoint().map_err(|_| HdfsAccessFailure::Canceled)?;
        let result = self.handle.block_on(registry.prepare(request)?);
        self.checkpoint().map_err(|_| HdfsAccessFailure::Canceled)?;
        result
    }
    #[cfg(test)]
    pub(crate) fn test_wait<F: Future>(&self, future: F) -> F::Output {
        self.handle.block_on(future)
    }
    #[cfg(test)]
    pub(crate) fn test_actual_send_task_origin(
        &self,
    ) -> Result<tokio::native_current_funding::NativeSendTaskOrigin> {
        // The private context exists only inside the actual fixed runner.
        // Verify its unchanged runtime/thread, cancellation and prior original
        // payment before retaining a real Task reference at this source seam.
        self.checkpoint()?;
        // SAFETY: run_owned creates this thread-affine context only in the
        // concrete Send runner_closure whose output is (). No caller Handle,
        // layout, ID or fake Scope can construct this context or a Task origin.
        unsafe { tokio::native_current_funding::capture_current_send_task_origin() }
            .map_err(|_| ReaderRunnerFailure::Runtime)
    }
    pub(crate) fn check_original(&self, original: &ledger::OperationAccount) -> Result<()> {
        self.checkpoint()?;
        if !self
            .control
            .payment
            .as_ref()
            .is_some_and(|payment| payment.belongs_to(original))
        {
            return Err(ReaderRunnerFailure::Funding);
        }
        Ok(())
    }
    fn checkpoint(&self) -> Result<()> {
        if std::thread::current().id() != self.thread
            || self.handle.id() != self.runtime
            || Handle::try_current().map(|h| h.id()).ok() != Some(self.runtime)
        {
            return Err(ReaderRunnerFailure::Runtime);
        }
        if self.control.canceled.load(Ordering::Acquire) {
            return Err(ReaderRunnerFailure::Canceled);
        }
        #[cfg(all(feature = "hdfs-reader-test-barriers", target_os = "macos"))]
        self.test_barrier_checkpoint()?;
        self.control
            .payment
            .as_ref()
            .ok_or(ReaderRunnerFailure::Runtime)?
            .checkpoint()
            .map_err(|e| match e {
                ledger::BudgetFailure::Deadline => ReaderRunnerFailure::Deadline,
                ledger::BudgetFailure::Closed => ReaderRunnerFailure::Canceled,
                _ => ReaderRunnerFailure::Funding,
            })?;
        Ok(())
    }
    fn bridge(&self, work: &Work) -> Result<()> {
        self.checkpoint()?;
        // Only the same source-fixed future measured before dispatch enters
        // here. No arbitrary caller F or late size-based payment is accepted.
        let value = self.handle.block_on(bridge_request(work, self.control));
        self.checkpoint()?;
        value
    }
    fn run(&self, work: Work) -> Result<()> {
        self.checkpoint()?;
        match work {
            Work::Intention(capture) => capture.run(self).map_err(|_| ReaderRunnerFailure::Runtime),
            Work::Retained(mut task) => task.task.take().expect("one actual retained task").run(
                NativeRetainedBlockingContext {
                    control: self.control,
                    runtime: self.runtime,
                    thread: self.thread,
                    _affinity: PhantomData,
                },
            ),

            #[cfg(test)]
            Work::AckProbe(probe) => probe.run(self).map_err(|_| ReaderRunnerFailure::Runtime),
            other => self.bridge(&other),
        }
    }
}

async fn bridge_request(work: &Work, control: &RunnerControl) -> Result<()> {
    let canceled = control.changed().notified();
    tokio::pin!(canceled);
    canceled.as_mut().enable();
    if control.canceled.load(Ordering::Acquire) {
        return Err(ReaderRunnerFailure::Canceled);
    }
    let deadline = control
        .payment
        .as_ref()
        .ok_or(ReaderRunnerFailure::Runtime)?
        .deadline();
    tokio::select! {
        biased;
        _ = &mut canceled => Err(ReaderRunnerFailure::Canceled),
        _ = tokio::time::sleep_until(deadline.into()) => Err(ReaderRunnerFailure::Deadline),
        result = bridge_body(work, control) => result,
    }
}
async fn bridge_body(work: &Work, control: &RunnerControl) -> Result<()> {
    match work {
        Work::Native(capture) => {
            let _held = (
                &capture.source,
                &capture.job,
                &capture.owner,
                &capture.reading,
            );
            let _cancellation = &control.canceled;
            // No real Source/Job constructor or reading preparation is installed.
            // A completed infrastructure task never claims Reader/read success.
            Err(ReaderRunnerFailure::Unavailable)
        }
        Work::Intention(_) => Err(ReaderRunnerFailure::Runtime),
        Work::Retained(_) => Err(ReaderRunnerFailure::Runtime),

        #[cfg(test)]
        Work::AckProbe(_) => Err(ReaderRunnerFailure::Runtime),
        #[cfg(test)]
        Work::Probe(probe) => probe.run_async(control).await,
        #[cfg(test)]
        Work::IntentionProbe(probe) => probe.run_async(control).await,
    }
}

fn selected_retained_runner_bytes() -> super::Result<usize> {
    selected_runner_bytes()?
        .checked_add(Layout::new::<NativeRetainedBlockingContext<'static>>().size())
        .and_then(|v| v.checked_add(Layout::new::<([u8; 128], usize)>().size()))
        .ok_or(HdfsAccessFailure::Funding)
}

fn bridge_layout() -> Layout {
    fn of<F>(_: fn(&'static Work, &'static RunnerControl) -> F) -> Layout {
        Layout::new::<F>()
    }
    of(bridge_request)
}

fn runner_closure(control: ControlArc<RunnerControl>) -> impl FnOnce() + Send + 'static {
    move || run_owned(control)
}
fn run_owned(control: ControlArc<RunnerControl>) {
    let boxed = {
        let mut state = control.state();
        let boxed = state.pending.take();
        if boxed.is_some() {
            state.started = true;
        }
        boxed
    };
    let Some(boxed) = boxed else {
        return;
    }; // canceled before claim; no application work
    let mut owned = RunningState {
        boxed: Some(boxed),
        control: control.clone(),
    };
    let outcome = {
        let state = owned.boxed.as_mut().expect("one claimed runner Box");
        let work = state.work.take().expect("one actual work capture");
        let context = ReaderRunnerContext {
            handle: &state.handle,
            runtime: state.handle.id(),
            thread: std::thread::current().id(),
            control: &control,
            _thread_affinity: PhantomData,
        };
        match context.checkpoint() {
            Err(error) => Err(error),
            Ok(()) => context.run(work),
        }
    };
    drop(owned.boxed.take());
    control.record_local_retirement();
    control.state().outcome = Some(outcome);
}

/// Measured from the exact production closure constructor, not an external F.
pub(crate) fn selected_runner_bytes() -> super::Result<usize> {
    fn closure<A, F>(_: fn(A) -> F) -> Layout {
        Layout::new::<F>()
    }
    let capture = closure(runner_closure);
    let bridge = bridge_layout();
    let request = closure(ReaderRunnerRequest::finish);
    if capture.size() > 2048 || capture.align() > 16 || bridge.size() > 2048 || bridge.align() > 16
    {
        return Err(HdfsAccessFailure::Funding);
    }
    let bytes = control_arc_layout::<RunnerControl>()?
        .checked_add(ledger::MUTEX_BACKING_BYTES)
        .and_then(|n| n.checked_add(notification_backing()))
        .and_then(|n| n.checked_add(std::mem::size_of::<RunnerState>()))
        .and_then(|n| n.checked_add(std::mem::size_of::<RunningState>()))
        .and_then(|n| n.checked_add(std::mem::size_of::<ReaderRunnerContext<'static>>()))
        .and_then(|n| {
            n.checked_add(
                std::mem::size_of::<ReaderRunnerJoined>()
                    .max(std::mem::size_of::<ReaderRunnerUnsubmitted>()),
            )
        })
        .and_then(|n| n.checked_add(capture.size()))
        .and_then(|n| n.checked_add(std::mem::size_of::<ReaderRunnerRequest>()))
        .and_then(|n| n.checked_add(request.size()))
        .and_then(|n| n.checked_add(bridge.size()));
    #[cfg(all(feature = "hdfs-reader-test-barriers", target_os = "macos"))]
    let bytes = bytes.and_then(|n| n.checked_add(test_controller::ephemeral_bytes()));
    bytes
        .and_then(|n| {
            task_scope::requested_bytes()
                .ok()
                .and_then(|source| n.checked_add(source))
        })
        .ok_or(HdfsAccessFailure::Funding)
}

/// Both production callers select the inventoried inline NativeGate Notify
/// after their complete actual containing allocation has been original-paid.
/// Its linked waiters are embedded in the caller's separately paid futures;
/// there is no std-Mutex lazy backing to infer from public type-size pairs.
pub(crate) const fn notification_backing() -> usize {
    0
}

#[cfg(test)]
mod tests;
