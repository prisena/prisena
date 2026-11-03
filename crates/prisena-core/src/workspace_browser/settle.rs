//! Owned async runner. Pending prepare/next/finish futures are never selected
//! away or aborted; cancellation only signals the independent StopHandle.
use super::authority::Authority;
use super::contract::*;
use super::policy::{Policy, after, failure};
use super::scheduler::Reservation;
use super::wire::{BrowserErrorCode, BrowserLimitReason};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Wake, Waker};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;

pub(crate) enum Message<C> {
    Ready {
        deadline: Tick,
        cleanup_deadline: Tick,
    },
    Step {
        step: DriverStep,
        resume: oneshot::Sender<()>,
    },
    Paused {
        reason: BrowserLimitReason,
    },
    Finished {
        result: DriverSettlement<C>,
        reason: FinishReason,
    },
    PreparationFailed(Box<PreparationFailure>),
}
#[derive(Clone)]
pub(crate) struct Reaper(super::scheduler::Scheduler);
impl Reaper {
    pub fn new(scheduler: super::scheduler::Scheduler) -> Self {
        Self(scheduler)
    }
    pub fn retain(&self, payment: Reservation, retained: Box<dyn RetainedOwnership>) {
        self.0
            .retain_until_released(payment, retained, ResourceSettlement::Quarantined);
    }
    pub fn settle(&self, payment: Reservation, settlement: Settlement) {
        if let Some(retained) = settlement.remaining {
            self.0
                .retain_until_released(payment, retained, settlement.facts.resources);
        }
    }
    pub fn collect(&self) {
        self.0.collect_retired();
    }
    pub fn len(&self) -> usize {
        self.0.retired_count()
    }
}

pub(crate) struct Running<D: NamespaceDriver> {
    pub id: OperationId,
    pub pass: PassId,
    pub purpose: OperationPurpose,
    pub unstarted: Arc<Mutex<Option<NamespaceWork<D::Continuation>>>>,
    pub stop: D::Stop,
    reason: Arc<Mutex<Option<StopReason>>>,
    pub messages: mpsc::Receiver<Message<D::Continuation>>,
    pub join: JoinHandle<()>,
    exited: bool,
    exit_waker: Waker,
    pub payment: Reservation,
    pub deadline: Tick,
    pub cleanup_deadline: Tick,
    pub terminal_received: bool,
    pub observation_transferred: bool,
    pub transferred_live: Option<LiveResources>,
    pub projection: Arc<Mutex<ProjectionSettlement>>,
    /// A delivered batch/probe that the core did not commit poisons the
    /// operation's continuation: its cursor may already be past those rows.
    pub uncommitted_delivery: bool,
    pub state: OperationState,
}
impl<D: NamespaceDriver> Running<D> {
    pub fn next_deadline(&self, now: Tick) -> Option<Tick> {
        if !self.messages.is_empty() {
            return Some(now);
        }
        if self.join.is_finished() && !self.exited {
            return Some(now);
        }
        if self.terminal_received && self.exited {
            // A retained dispatch/cleanup ticket can still refuse retirement.
            // Keep its payment, but use the resource retry floor instead of
            // spinning on a permanently ready terminal (C4(a), B12).
            return Some(if self.state == OperationState::Quarantined {
                after(now, super::policy::IDLE_PUMP_INTERVAL)
            } else {
                now
            });
        }
        match self.state {
            OperationState::Authorizing | OperationState::Running => Some(self.deadline.max(now)),
            OperationState::Quarantined => None,
            _ => Some(self.cleanup_deadline.max(now)),
        }
    }
    /// Register the pump directly with the JoinHandle. Task exit wakes it,
    /// including panic/cancellation, without a polling task or self-wake loop.
    fn poll_exit(&mut self) {
        if !self.exited
            && matches!(
                Pin::new(&mut self.join).poll(&mut Context::from_waker(&self.exit_waker)),
                Poll::Ready(_)
            )
        {
            self.exited = true;
        }
    }
    pub fn exited(&self) -> bool {
        self.exited
    }
    /// Unwinding dropped the task's values, but outstanding authority tickets
    /// still fence retirement and retain the original payment. No panic text
    /// or driver payload becomes a diagnostic.
    pub fn settle_unreported_exit(
        &mut self,
        authority: &Authority,
        reaper: &Reaper,
    ) -> Option<WorkCost> {
        if !self.exited || self.terminal_received || !self.messages.is_empty() {
            return None;
        }
        self.terminal_received = true;
        authority.stop(self.id, BrowserErrorCode::Protocol);
        let cost = authority.cost(self.id).unwrap_or_default();
        if authority.cost(self.id).is_some() {
            let result = authority.settle_operation(
                self.id,
                SettlementFacts {
                    cost,
                    omissions: OmissionCounts::default(),
                    capability: None,
                    enumeration: None,
                    projection: *self.projection.lock().unwrap_or_else(|p| p.into_inner()),
                    resources: ResourceSettlement::Released,
                    live: LiveResources::default(),
                },
                None,
            );
            reaper.settle(self.payment.clone(), result);
        }
        Some(cost)
    }
    /// Close before draining: a later send goes to the runner's same reaper
    /// path, while a queued finish is settled here instead of being dropped.
    pub fn close_receiver(&mut self, authority: &Authority, reaper: &Reaper) {
        self.messages.close();
        while let Ok(message) = self.messages.try_recv() {
            retain_message(
                message,
                self.payment.clone(),
                reaper,
                authority,
                *self.projection.lock().unwrap_or_else(|p| p.into_inner()),
            );
        }
    }
    pub fn stop(&mut self, reason: StopReason, authority: &Authority) {
        let reason = signal_stop(&self.stop, &self.reason, reason);
        authority.stop(
            self.id,
            match reason {
                StopReason::Revoked => BrowserErrorCode::Revoked,
                StopReason::Deadline => BrowserErrorCode::OperationExpired,
                StopReason::Capacity => BrowserErrorCode::Limit,
                _ => BrowserErrorCode::Cancelled,
            },
        );
        self.state = OperationState::Stopping;
    }
    pub fn reason(&self) -> Option<StopReason> {
        *self.reason.lock().unwrap_or_else(|p| p.into_inner())
    }
    pub fn tick(&mut self, now: Tick, authority: &Authority) {
        self.poll_exit();
        if now >= self.deadline
            && matches!(
                self.state,
                OperationState::Authorizing | OperationState::Running
            )
        {
            self.stop(StopReason::Deadline, authority);
        }
        if self.state == OperationState::Stopping {
            self.state = OperationState::Draining;
        }
        if now >= self.cleanup_deadline && !self.join.is_finished() {
            self.payment.quarantine();
            self.state = OperationState::Quarantined;
        }
    }
}

pub(crate) struct Launch<D: NamespaceDriver> {
    pub driver: Arc<D>,
    pub authority: Arc<Authority>,
    pub clock: Arc<dyn BrowserClock>,
    pub policy: Policy,
    pub request: PreparationRequest,
    pub credential_debit: Option<Tick>,
    pub work: Arc<Mutex<Option<NamespaceWork<D::Continuation>>>>,
    pub previous_payment: Option<Reservation>,
    pub payment: Reservation,
    pub reaper: Reaper,
    /// The installed pump's wake. Notified only after a message is in the
    /// channel: a Driver-side notification can precede the enqueue, and a
    /// pump turn in between could otherwise miss the queued handoff (WP-P).
    pub wake: Option<Arc<tokio::sync::Notify>>,
}
fn woken(wake: &Option<Arc<tokio::sync::Notify>>) {
    if let Some(wake) = wake {
        wake.notify_one();
    }
}
struct PumpWake(Option<Arc<tokio::sync::Notify>>);
impl Wake for PumpWake {
    fn wake(self: Arc<Self>) {
        woken(&self.0);
    }
    fn wake_by_ref(self: &Arc<Self>) {
        woken(&self.0);
    }
}
impl<D: NamespaceDriver + 'static> Launch<D> {
    pub fn spawn(self) -> Running<D> {
        let stop = self.driver.new_stop_handle(self.request.id);
        let reason = Arc::new(Mutex::new(None));
        // Exactly one outstanding handoff is intrinsic to the single writer;
        // its owned native batch is covered by Policy.native_batch.
        let (sender, receiver) = mpsc::channel(1);
        let running_stop = stop.clone();
        let running_reason = reason.clone();
        let payment = self.payment.clone();
        let id = self.request.id;
        let pass = self.request.pass;
        let purpose = self.request.purpose;
        let unstarted = self.work.clone();
        let deadline = self.request.reservation_deadline;
        let cleanup_deadline = after(deadline, self.policy.cleanup.grace);
        let projection = Arc::new(Mutex::new(ProjectionSettlement::Refused));
        let runner_projection = projection.clone();
        let exit_waker = Waker::from(Arc::new(PumpWake(self.wake.clone())));
        let join = tokio::spawn(async move {
            self.run(stop, reason, sender, runner_projection).await;
        });
        Running {
            id,
            pass,
            purpose,
            unstarted,
            stop: running_stop,
            reason: running_reason,
            messages: receiver,
            join,
            exited: false,
            exit_waker,
            payment,
            deadline,
            cleanup_deadline,
            terminal_received: false,
            observation_transferred: false,
            transferred_live: None,
            projection,
            uncommitted_delivery: false,
            state: OperationState::Authorizing,
        }
    }
    async fn run(
        self,
        stop: D::Stop,
        reason: Arc<Mutex<Option<StopReason>>>,
        sender: mpsc::Sender<Message<D::Continuation>>,
        projection: Arc<Mutex<ProjectionSettlement>>,
    ) {
        let prepared = self
            .driver
            .prepare(self.request.clone(), stop.clone())
            .await;
        if let Some(admitted_at) = self.credential_debit {
            let authentications = match &prepared {
                Ok(ready) => ready.preparation_cost.authentications,
                Err(error) => error.cost.authentications,
            };
            if authentications == 0 {
                self.reaper.0.refund_s3_acquisition(
                    &super::scheduler::Account::directory(
                        &self.request.directory,
                        self.request.binding.as_ref(),
                        self.request.pass,
                    ),
                    self.request.scheduling_class,
                    admitted_at,
                );
            }
        }
        let prepared = match prepared {
            Ok(prepared) => prepared,
            Err(error) => {
                self.preparation_failed(error, sender).await;
                return;
            }
        };
        let admission = admit_preparation(&self.request, &prepared.request);
        let resources_fit = super::scheduler::fits(
            prepared.reservations.live_resources(),
            self.payment.resources(),
        );
        let prepared = match prepared.into_operation() {
            Ok(prepared) => prepared,
            Err(error) => {
                self.preparation_failed(error, sender).await;
                return;
            }
        };
        let stopped = reason.lock().unwrap_or_else(|p| p.into_inner()).is_some();
        let rejection = admission.err().or_else(|| {
            if !resources_fit {
                Some(failure(BrowserErrorCode::Limit))
            } else if stopped {
                Some(failure(BrowserErrorCode::Cancelled))
            } else if self.clock.now() >= prepared.slice.deadline {
                Some(failure(BrowserErrorCode::OperationExpired))
            } else {
                None
            }
        });
        if let Some(error) = rejection {
            self.preparation_failed(prepared.reject(error), sender)
                .await;
            return;
        }
        let effective_limits = prepared.slice.limits;
        if let Err(error) = self.authority.register(
            &prepared.slice,
            self.request.scheduling_class,
            prepared.preparation_cost,
        ) {
            self.preparation_failed(prepared.reject(error), sender)
                .await;
            return;
        }
        // Close the stop/register race before begin can dispatch anything.
        if reason.lock().unwrap_or_else(|p| p.into_inner()).is_some() {
            self.authority
                .stop(prepared.slice.id, BrowserErrorCode::Cancelled);
        }
        let deadline = prepared.slice.deadline;
        let cleanup_deadline = prepared.slice.cleanup.deadline;
        let authority: Arc<dyn OperationAuthority> = self.authority.clone();
        let work = self.work.lock().unwrap_or_else(|p| p.into_inner()).take();
        let Some(work) = work else {
            self.preparation_failed(prepared.reject(failure(BrowserErrorCode::Protocol)), sender)
                .await;
            return;
        };
        let mut operation = match self.driver.begin(prepared, work, stop.clone(), authority) {
            Ok(operation) => operation,
            Err(error) => {
                if let Some(retained) = error.retained.as_ref() {
                    let _live = retained.live_resources();
                }
                let sent = sender.send(Message::PreparationFailed(error)).await;
                woken(&self.wake);
                if let Err(error) = sent {
                    retain_message(
                        error.0,
                        self.payment.clone(),
                        &self.reaper,
                        &self.authority,
                        ProjectionSettlement::Refused,
                    );
                }
                return;
            }
        };
        if sender
            .send(Message::Ready {
                deadline,
                cleanup_deadline,
            })
            .await
            .is_err()
        {
            signal_stop(&stop, &reason, StopReason::OwnerReleased);
        }
        woken(&self.wake);
        let _previous_payment = self.previous_payment;
        let mut batches = 0u64;
        let mut entries = 0u64;
        let finish = loop {
            if self.clock.now() >= deadline {
                signal_stop(&stop, &reason, StopReason::Deadline);
            }
            let demand = BatchDemand {
                entries: self.policy.projection.native_batch.count,
                retained_bytes: self.policy.projection.native_batch.bytes,
                backpressure_budget: self.policy.calibration.stream_backpressure,
            };
            let mut step = operation.next(demand).await;
            if matches!(
                &step,
                DriverStep::Failed(error) if error.code == BrowserErrorCode::OperationExpired
            ) {
                signal_stop(&stop, &reason, StopReason::Deadline);
            }
            // A Slice's finite request/attempt or entry budget running out is
            // found before the next dispatch: a batch boundary, not a failure,
            // so a resumable source keeps its checkpoint for the next Slice.
            // Other limits (protocol input, bytes, capacity) stay failures.
            if matches!(
                &step,
                DriverStep::Failed(error)
                    if error.code == BrowserErrorCode::Limit
                        && matches!(
                            error.limiting_axis,
                            Some(BrowserLimitReason::Requests | BrowserLimitReason::Entries)
                        )
            ) {
                signal_stop(&stop, &reason, StopReason::Capacity);
            }
            let terminal = match &step {
                DriverStep::End(_) | DriverStep::ProbesFinished { .. } => Some(FinishReason::End),
                DriverStep::Failed(error) => Some(FinishReason::Failed(error.clone())),
                DriverStep::Stopped => Some(FinishReason::Stopped(
                    reason
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .unwrap_or(StopReason::Cancelled),
                )),
                DriverStep::Batch(batch) => {
                    batches = batches.saturating_add(1);
                    entries = entries.saturating_add(batch.entries.len() as u64);
                    None
                }
                DriverStep::Probe { .. } | DriverStep::Capability(_) => None,
                DriverStep::Directory(observation) => (!observation
                    .admits(&self.request.directory))
                .then(|| FinishReason::Failed(failure(BrowserErrorCode::ContinuationInvalid))),
            };
            let terminal = terminal.map(|finish| {
                finish_reason(finish, *reason.lock().unwrap_or_else(|p| p.into_inner()))
            });
            // A drained soft pause retains the Pass while finish decides
            // whether its last committed checkpoint can actually transfer.
            if matches!(terminal, Some(FinishReason::Partial { .. }))
                && matches!(step, DriverStep::Failed(_))
            {
                step = DriverStep::Stopped;
            }
            let (resume, wait) = oneshot::channel();
            // The clock is monotonic; Tokio's timer enforces the idle budget
            // even when the core stops polling. Never cancel next/finish I/O.
            let bounded_handoff = matches!(step, DriverStep::Batch(_) | DriverStep::Probe { .. });
            let idle = tokio::time::Instant::now() + demand.backpressure_budget;
            let permit = if bounded_handoff {
                match tokio::time::timeout_at(idle, sender.reserve()).await {
                    Ok(result) => result,
                    Err(_) => {
                        signal_stop(&stop, &reason, StopReason::Capacity);
                        // Nothing was delivered: the cursor is already beyond
                        // this result, so it cannot be transferred.
                        break FinishReason::Partial {
                            reason: BrowserLimitReason::Backpressure,
                            restart_required: true,
                        };
                    }
                }
            } else {
                sender.reserve().await
            };
            if let Ok(permit) = permit {
                permit.send(Message::Step { step, resume });
                woken(&self.wake);
                let resumed = if bounded_handoff {
                    match tokio::time::timeout_at(idle, wait).await {
                        Ok(result) => result,
                        Err(_) => {
                            signal_stop(&stop, &reason, StopReason::Capacity);
                            // The complete batch is in the core's handoff. Its
                            // eventual refusal still vetoes transfer in Running.
                            break FinishReason::Partial {
                                reason: BrowserLimitReason::Backpressure,
                                restart_required: false,
                            };
                        }
                    }
                } else {
                    wait.await
                };
                if resumed.is_err() {
                    signal_stop(&stop, &reason, StopReason::OwnerReleased);
                }
            } else {
                signal_stop(&stop, &reason, StopReason::OwnerReleased);
            }
            if let Some(finish) = terminal {
                break finish_reason(finish, *reason.lock().unwrap_or_else(|p| p.into_inner()));
            }
            if batches >= effective_limits.batches || entries >= effective_limits.entries {
                latch_stop(
                    &mut reason.lock().unwrap_or_else(|p| p.into_inner()),
                    StopReason::Capacity,
                );
                // next has completed and its owned result was consumed. Finish
                // at this finite boundary without cancelling an idle Driver;
                // cancelling would invalidate otherwise transferable cursors.
                let finish = finish_reason(
                    FinishReason::Stopped(StopReason::Capacity),
                    *reason.lock().unwrap_or_else(|p| p.into_inner()),
                );
                if matches!(finish, FinishReason::Partial { .. }) {
                    let _ = sender
                        .send(Message::Paused {
                            reason: BrowserLimitReason::Entries,
                        })
                        .await;
                    woken(&self.wake);
                }
                break finish;
            }
        };
        // A hard fence received while handing off the last result wins over
        // an earlier capacity/deadline pause.
        let finish = finish_reason(finish, *reason.lock().unwrap_or_else(|p| p.into_inner()));
        let settlement = operation.finish(finish.clone()).await;
        let sent = sender
            .send(Message::Finished {
                result: settlement,
                reason: finish,
            })
            .await;
        woken(&self.wake);
        if let Err(error) = sent {
            retain_message(
                error.0,
                self.payment.clone(),
                &self.reaper,
                &self.authority,
                *projection.lock().unwrap_or_else(|p| p.into_inner()),
            );
        }
    }
    async fn preparation_failed(
        self,
        error: Box<PreparationFailure>,
        sender: mpsc::Sender<Message<D::Continuation>>,
    ) {
        let sent = sender.send(Message::PreparationFailed(error)).await;
        woken(&self.wake);
        if let Err(error) = sent {
            retain_message(
                error.0,
                self.payment,
                &self.reaper,
                &self.authority,
                ProjectionSettlement::Refused,
            );
        }
    }
}

fn retain_message<C>(
    message: Message<C>,
    payment: Reservation,
    reaper: &Reaper,
    authority: &Authority,
    projection: ProjectionSettlement,
) {
    match message {
        Message::Finished { mut result, .. } => {
            result.settlement.facts.projection = projection;
            discard_continuation(&mut result);
            result.settlement = authority.settle_operation(
                result.settlement.operation,
                result.settlement.facts,
                result.settlement.remaining,
            );
            reaper.settle(payment, result.settlement);
        }
        Message::PreparationFailed(mut error) => {
            retain_preparation_failure(&mut error, payment, reaper, authority);
        }
        _ => {}
    }
}

pub(super) fn retain_preparation_failure(
    error: &mut PreparationFailure,
    payment: Reservation,
    reaper: &Reaper,
    authority: &Authority,
) {
    let remaining = error.retained.take();
    if authority.cost(error.operation).is_some() {
        // begin may reject after registration. No projection was published,
        // but this registered operation still has exactly one settlement.
        let facts = SettlementFacts {
            enumeration: None,
            projection: ProjectionSettlement::Refused,
            resources: if remaining.is_some() {
                ResourceSettlement::Quarantined
            } else {
                ResourceSettlement::Released
            },
            live: remaining
                .as_ref()
                .map_or(LiveResources::default(), |owner| owner.live_resources()),
            cost: error.cost,
            omissions: error.failure.omissions,
            capability: None,
        };
        reaper.settle(
            payment,
            authority.settle_operation(error.operation, facts, remaining),
        );
    } else if let Some(remaining) = remaining {
        reaper.retain(payment, remaining);
    }
}

fn latch_stop(current: &mut Option<StopReason>, requested: StopReason) -> StopReason {
    let reason = match (*current, requested) {
        (Some(StopReason::Revoked), _) | (_, StopReason::Revoked) => StopReason::Revoked,
        (
            Some(
                hard @ (StopReason::Cancelled | StopReason::OwnerReleased | StopReason::Rebinding),
            ),
            _,
        ) => hard,
        (Some(soft), StopReason::Capacity | StopReason::Deadline) => soft,
        _ => requested,
    };
    *current = Some(reason);
    reason
}

fn signal_stop(
    stop: &impl StopHandle,
    current: &Mutex<Option<StopReason>>,
    requested: StopReason,
) -> StopReason {
    let mut current = current.lock().unwrap_or_else(|p| p.into_inner());
    let reason = latch_stop(&mut current, requested);
    stop.request_stop(reason);
    reason
}

fn finish_reason(finish: FinishReason, stop: Option<StopReason>) -> FinishReason {
    match stop {
        Some(
            reason @ (StopReason::Cancelled
            | StopReason::OwnerReleased
            | StopReason::Revoked
            | StopReason::Rebinding),
        ) => FinishReason::Stopped(reason),
        Some(reason @ (StopReason::Capacity | StopReason::Deadline))
            if match &finish {
                FinishReason::Stopped(_) | FinishReason::Partial { .. } => true,
                FinishReason::Failed(error) => matches!(
                    (reason, error.code),
                    (StopReason::Deadline, BrowserErrorCode::OperationExpired)
                        | (StopReason::Capacity, BrowserErrorCode::Limit)
                ),
                FinishReason::End => false,
            } =>
        {
            FinishReason::Partial {
                reason: match &finish {
                    // Converting twice keeps the axis the first pass found.
                    FinishReason::Partial { reason, .. } => *reason,
                    FinishReason::Failed(BrowserFailure {
                        limiting_axis: Some(axis),
                        ..
                    }) => *axis,
                    _ if reason == StopReason::Deadline => BrowserLimitReason::Deadline,
                    _ => BrowserLimitReason::Entries,
                },
                restart_required: matches!(
                    finish,
                    FinishReason::Partial {
                        restart_required: true,
                        ..
                    }
                ),
            }
        }
        _ => finish,
    }
}

/// Decide ownership before authority observes it. A rejected checkpoint must
/// not be reported as transferred merely because finish proposed a transfer.
pub(super) fn discard_continuation<C>(result: &mut DriverSettlement<C>) {
    drop(result.continuation.take());
    result.settlement.facts.live = result
        .settlement
        .remaining
        .as_ref()
        .map_or(LiveResources::default(), |owner| owner.live_resources());
    if result.settlement.facts.resources == ResourceSettlement::TransferredToObservation {
        result.settlement.facts.resources =
            if result.settlement.facts.live == LiveResources::default() {
                ResourceSettlement::Released
            } else {
                ResourceSettlement::Draining
            };
    }
}

/// Drivers may lower the effective envelope, never change the authorized work.
/// Keep malformed intent, changed binding and exhausted wall time distinct.
pub(crate) fn admit_preparation(
    original: &PreparationRequest,
    effective: &PreparationRequest,
) -> Result<(), BrowserFailure> {
    if original.owner != effective.owner
        || original.binding != effective.binding
        || original.directory != effective.directory
        || original.capability_epoch != effective.capability_epoch
    {
        return Err(failure(BrowserErrorCode::ContinuationInvalid));
    }
    if original.id != effective.id
        || original.pass != effective.pass
        || original.scope != effective.scope
        || original.query != effective.query
        || original.purpose != effective.purpose
        || original.native_retry_origin != effective.native_retry_origin
        || original.policy_epoch != effective.policy_epoch
        || original.completion_rule != effective.completion_rule
        || original.acquisition != effective.acquisition
        || original.scheduling_class != effective.scheduling_class
    {
        return Err(failure(BrowserErrorCode::Protocol));
    }
    let a = effective.limits;
    let b = original.limits;
    let c = effective.cleanup;
    let d = original.cleanup;
    if a.logical_requests > b.logical_requests
        || a.physical_attempts > b.physical_attempts
        || a.batches > b.batches
        || a.entries > b.entries
        || a.source_bytes > b.source_bytes
        || a.retained_bytes > b.retained_bytes
        || a.wall > b.wall
        || a.connect > b.connect
        || a.handshake_input_bytes > b.handshake_input_bytes
        || c.calls > d.calls
        || c.bytes > d.bytes
        || c.tasks > d.tasks
        || c.grace > d.grace
        || effective.reservation_deadline > original.reservation_deadline
    {
        return Err(failure(BrowserErrorCode::Limit));
    }
    Ok(())
}
