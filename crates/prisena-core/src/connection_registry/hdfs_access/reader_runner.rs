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

#[allow(
    clippy::large_enum_variant,
    reason = "the complete capture stays in the original measured Box, not an unpriced secondary allocation"
)]
enum Work {
    Native(NativeReaderJobCapture),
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
}
struct RunnerControl {
    canceled: AtomicBool,
    local_retired: AtomicBool,
    state: Option<Mutex<CompletionState>>,
    changed: Option<Notify>,
    // Last: all actual control/notification backing must die before this hold.
    payment: Option<RunnerPayment>,
}
enum RunnerPayment {
    Native(NativeReaderRunnerPayment),
    Intention(OriginalReaderHostTask),
}
impl RunnerPayment {
    fn checkpoint(&self) -> ledger::BudgetResult<()> {
        match self {
            Self::Native(payment) => payment.checkpoint(),
            Self::Intention(payment) => payment.checkpoint(),
        }
    }
    fn deadline(&self) -> std::time::Instant {
        match self {
            Self::Native(payment) => payment.deadline(),
            Self::Intention(payment) => payment.deadline(),
        }
    }
    fn belongs_to(&self, original: &ledger::OperationAccount) -> bool {
        match self {
            Self::Native(payment) => payment.belongs_to(original),
            Self::Intention(payment) => payment.belongs_to(original),
        }
    }
    fn retired(self, joined: bool) -> ledger::BudgetResult<()> {
        match self {
            Self::Native(payment) => {
                let correlation = *payment.correlation();
                if joined {
                    payment.joined(ReaderRunnerJoined { correlation })
                } else {
                    payment.unsubmitted(ReaderRunnerUnsubmitted { correlation })
                }
            }
            Self::Intention(payment) => {
                let proof = ReaderOriginalTaskRetired {
                    original: payment.original().clone(),
                    joined,
                };
                payment.physical_retired(proof)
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
    fn cancel(&self) {
        self.canceled.store(true, Ordering::Release);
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
        drop(self.changed.take());
        let payment = self.payment.take().expect("one original runner payment");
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
        drop(self.changed.take());
        drop(self.handle.take());
        payment.retired_after_owned_drop();
        drop(payment);
    }
}

/// Opaque handle to the one selected closed runtime. Cloning shares the same
/// fixed registry/payment; it creates no queue, task, runtime or new allowance.
#[derive(Clone)]
pub struct HdfsReaderRunners(ControlArc<Registry>);
impl HdfsReaderRunners {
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
        let bytes = control_arc_layout::<Registry>()?
            .checked_add(ledger::MUTEX_BACKING_BYTES)
            .and_then(|n| {
                n.checked_add(std::mem::size_of::<
                    [Option<ControlArc<RunnerControl>>; RUNNER_SLOTS],
                >())
            })
            .and_then(|n| n.checked_add(notification_backing().ok()?))
            .ok_or(HdfsAccessFailure::Funding)?;
        let layout = Layout::from_size_align(bytes, std::mem::align_of::<Registry>())
            .map_err(|_| HdfsAccessFailure::Funding)?;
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
            changed: Some(Notify::new()),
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
        let bytes = selected_runner_bytes().map_err(|_| ReaderRunnerFailure::Funding)?;
        let startup = match &work {
            Work::Native(capture) => Some(&capture.startup),
            Work::Intention(_) => None,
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
            #[cfg(test)]
            Work::AckProbe(probe) => {
                if correlation.is_some() {
                    return Err(ReaderRunnerFailure::Funding);
                }
                probe
                    .task
                    .begin(bytes)
                    .map_err(|_| ReaderRunnerFailure::Funding)?;
                RunnerPayment::Intention(probe.task.retain())
            }
            Work::Intention(capture) => {
                if correlation.is_some() {
                    return Err(ReaderRunnerFailure::Funding);
                }
                capture
                    .task
                    .begin(bytes)
                    .map_err(|_| ReaderRunnerFailure::Funding)?;
                RunnerPayment::Intention(capture.task.retain())
            }
            #[cfg(test)]
            Work::IntentionProbe(probe) => {
                if correlation.is_some() {
                    return Err(ReaderRunnerFailure::Funding);
                }
                RunnerPayment::Intention(probe.begin_task(bytes)?)
            }
            _ => {
                let payment = startup
                    .expect("correlated runner hold")
                    .begin_runner()
                    .map_err(|_| ReaderRunnerFailure::Funding)?;
                if Some(payment.correlation()) != correlation.as_ref() {
                    return Err(ReaderRunnerFailure::Funding);
                }
                RunnerPayment::Native(payment)
            }
        };
        let control = ControlArc::new(RunnerControl {
            canceled: AtomicBool::new(false),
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
            })),
            changed: Some(Notify::new()),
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
            let join = self
                .0
                .handle()
                .spawn_blocking(runner_closure(control.clone()));
            #[cfg(test)]
            if matches!(fault, tests::SubmitFault::AfterSubmit) {
                drop(join); // actual accepted task; its handle was lost before publication
                panic!("injected ambiguous after-submit panic");
            }
            join
        })) {
            Ok(join) => join,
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
    pub(crate) fn handoff(mut self, ack: &crate::host::NativeReaderDispatchAck) -> Result<()> {
        let control = self.control.as_ref().ok_or(ReaderRunnerFailure::Runtime)?;
        if !matches!(control.payment.as_ref(), Some(RunnerPayment::Intention(task)) if ack.belongs_to(task.original()))
        {
            return Err(ReaderRunnerFailure::Funding);
        }
        // The SAME registry still owns its real JoinHandle and control. Only a
        // genuine already-recorded native ACK disarms requester cancellation.
        drop(self.control.take());
        Ok(())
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
        #[cfg(test)]
        Work::AckProbe(_) => Err(ReaderRunnerFailure::Runtime),
        #[cfg(test)]
        Work::Probe(probe) => probe.run_async(control).await,
        #[cfg(test)]
        Work::IntentionProbe(probe) => probe.run_async(control).await,
    }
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
    control_arc_layout::<RunnerControl>()?
        .checked_add(ledger::MUTEX_BACKING_BYTES)
        .and_then(|n| n.checked_add(notification_backing().ok()?))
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
        .and_then(|n| n.checked_add(bridge.size()))
        .ok_or(HdfsAccessFailure::Funding)
}

pub(crate) fn notification_backing() -> super::Result<usize> {
    match (
        std::mem::size_of::<Notify>(),
        std::mem::size_of::<tokio::sync::Semaphore>(),
    ) {
        (40, 48) => Ok(ledger::MUTEX_BACKING_BYTES),
        (32, 40) => Ok(0),
        _ => Err(HdfsAccessFailure::Funding),
    }
}

#[cfg(test)]
mod tests;
