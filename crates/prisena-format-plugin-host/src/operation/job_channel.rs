//! The Host end of a connection's Job channel (ADR-0168). Requests go out in
//! order on one `RunJobs` stream; a reader thread matches the Worker's
//! in-order answers to them and routes each pushed snapshot to its Job's
//! handle. The channel lives as long as the connection: its loss fails the
//! connection, and a request the Worker does not answer within the control
//! timeout does too, since every later request waits behind it.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use prisena_format_plugin_contract::grpc::valid_wire_id;
use prisena_format_plugin_contract::grpc_wire::{
    AckDisposition, CallContext, CancelJobRequest, ControlAck, JobEvent, JobReference, JobRequest,
    JobSnapshot, JobState, ResultDisposition, ResultReference, SupplyCredentialsRequest, job_ack,
    job_event, job_request,
};
use tokio::runtime::Runtime;
use tokio::sync::{mpsc, oneshot, watch};
use tokio_stream::wrappers::UnboundedReceiverStream;
use tonic::{Code, Status};

use super::{
    WorkerConnection, WorkerConnectionError, decode_ack, map_rpc_status, random_nonce,
    valid_job_snapshot,
};

pub(super) struct JobChannel {
    runtime: Arc<Runtime>,
    /// Unbounded: every request is a Host action, and each but a release
    /// waits for its answer.
    requests: mpsc::UnboundedSender<JobRequest>,
    state: Mutex<ChannelState>,
    retirement_changed: tokio::sync::Notify,
}

#[derive(Default)]
struct ChannelState {
    next_request: u64,
    /// Requests awaiting their answers, which arrive in request order.
    pending: BTreeMap<u64, Pending>,
    /// The view of each unsettled Job, by Worker Job id.
    jobs: BTreeMap<String, watch::Sender<JobView>>,
    ended: Option<WorkerConnectionError>,
    physically_reaped: bool,
    // Independent of Job views/Pending; settlement and ordinary map removal
    // cannot discard original Source/WORK/VALUES notification ownership.
    retirements: super::retirement::Registry,
    retained_currents: super::retained_current::Registry,
}

struct Pending {
    /// The Job the request names; a submit names none.
    job: Option<String>,
    reply: oneshot::Sender<Answer>,
}

/// The Worker's answer to one request; an accepted submit's also carries
/// the new Job's id and view.
pub(super) struct Answer {
    pub(super) outcome: Result<ControlAck, Status>,
    pub(super) submitted: Option<(String, watch::Receiver<JobView>)>,
}

/// What a channel Job's handle sees.
#[derive(Clone, Debug, Default)]
pub(super) struct JobView {
    snapshot: Option<JobSnapshot>,
    /// The channel ended before the Job settled.
    lost: Option<WorkerConnectionError>,
}

impl JobView {
    pub(super) fn has_snapshot_or_loss(&self) -> bool {
        self.snapshot.is_some() || self.lost.is_some()
    }

    pub(super) fn is_settled(&self) -> bool {
        self.snapshot.as_ref().is_some_and(settled)
    }
    pub(super) fn loss(&self) -> Option<WorkerConnectionError> {
        self.lost
    }
    pub(super) fn reader_cannot_become_ready(&self) -> bool {
        self.snapshot.as_ref().is_some_and(|snapshot| {
            matches!(
                JobState::try_from(snapshot.state),
                Ok(JobState::Succeeded
                    | JobState::Failed
                    | JobState::Canceled
                    | JobState::Canceling)
            )
        })
    }
    pub(super) fn reader_readiness(
        &self,
    ) -> Option<&prisena_format_plugin_contract::grpc_wire::ReaderReadiness> {
        self.snapshot.as_ref()?.reader_readiness.as_ref()
    }
}

impl JobChannel {
    /// Open the channel on `connection`'s control lane and start its reader.
    pub(super) fn open(connection: &WorkerConnection) -> Result<Arc<Self>, WorkerConnectionError> {
        let inner = &connection.inner;
        let timeout = connection.control_timeout()?;
        let mut client = inner
            .control
            .lock()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?
            .clone();
        let (requests, receiver) = mpsc::unbounded_channel();
        let mut stream = inner
            .runtime
            .block_on(async {
                tokio::time::timeout(
                    timeout,
                    client.run_jobs(UnboundedReceiverStream::new(receiver)),
                )
                .await
            })
            .map_err(|_| WorkerConnectionError::ControlTimeout)?
            .map_err(map_rpc_status)?
            .into_inner();
        let channel = Arc::new(Self {
            runtime: Arc::clone(&inner.runtime),
            requests,
            state: Mutex::default(),
            retirement_changed: tokio::sync::Notify::new(),
        });
        let reader = Arc::clone(&channel);
        let runtime = Arc::clone(&inner.runtime);
        let context = inner.call_context.clone();
        let stop = inner.monitor_stop.clone();
        let changes = Arc::clone(&inner.job_changes);
        let connection = Arc::downgrade(inner);
        // A thread, as for the lane monitors: the last connection runtime
        // reference must not be dropped inside that runtime.
        inner
            .native_host_threads
            .start(super::HostThreadRole::Jobs, move || {
                let ended = runtime.block_on(async {
                    loop {
                        let changed = reader.retirement_changed.notified();
                        tokio::pin!(changed);
                        changed.as_mut().enable();
                        let control_wait = match reader.drain_retirements(&connection) {
                            Ok(wait) => wait,
                            Err(error) => return Some(error),
                        };
                        let recheck = async {
                            if control_wait {
                                tokio::time::sleep(Duration::from_millis(25)).await;
                            } else {
                                std::future::pending::<()>().await;
                            }
                        };
                        let event = tokio::select! {
                            () = stop.cancelled() => return None,
                            () = changed => continue,
                            () = recheck => continue,
                            event = stream.message() => event,
                        };
                        match event {
                            Ok(Some(event)) => match reader.deliver(event, &context) {
                                Ok(true) => changes.send_modify(|count| *count += 1),
                                Ok(false) => {}
                                Err(error) => return Some(error),
                            },
                            Ok(None) | Err(_) => return Some(WorkerConnectionError::WorkerLost),
                        }
                    }
                });
                // The channel ended without the Host retiring the lanes: fail the
                // connection before anyone waiting on the channel learns of it.
                if ended.is_some()
                    && let Some(connection) = connection.upgrade()
                {
                    connection
                        .live
                        .store(false, std::sync::atomic::Ordering::Release);
                    connection.retire_lanes();
                }
                reader.end(ended.unwrap_or(WorkerConnectionError::WorkerLost));
                changes.send_modify(|count| *count += 1);
            })?;
        Ok(channel)
    }

    pub(super) fn try_send_retained_current(
        &self,
        current: &super::retained_current::State,
        connection: &super::ConnectionInner,
    ) -> Result<bool, WorkerConnectionError> {
        let state = self
            .state
            .lock()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?;
        if state.ended.is_some() || state.physically_reaped {
            return Err(WorkerConnectionError::WorkerLost);
        }
        let lane = connection
            .descriptors
            .lock()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?;
        state.retained_currents.try_send(
            current,
            lane.as_ref()
                .ok_or(WorkerConnectionError::FailedPrecondition)?,
        )
    }
    pub(super) fn install_retained_current(
        &self,
        node: Box<dyn super::retained_current::Pending>,
    ) -> Result<
        (),
        (
            WorkerConnectionError,
            Box<dyn super::retained_current::Pending>,
        ),
    > {
        let mut state = match self.state.lock() {
            Ok(state) => state,
            Err(_) => return Err((WorkerConnectionError::ProtocolFailure, node)),
        };
        if state.ended.is_some() || state.physically_reaped {
            return Err((WorkerConnectionError::WorkerLost, node));
        }
        state.retained_currents.install(node)?;
        drop(state);
        self.retirement_changed.notify_one();
        Ok(())
    }
    pub(super) fn install_retained_scope_keeper(
        &self,
        current: &super::retained_current::State,
        keeper: Box<dyn super::retained_current::NativeRetainedCurrentScopeKeeper>,
    ) -> Result<
        (),
        (
            WorkerConnectionError,
            Box<dyn super::retained_current::NativeRetainedCurrentScopeKeeper>,
        ),
    > {
        // Retention-only poisoned-lock recovery, never dispatch/retirement proof.
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        state
            .retained_currents
            .install_scope_keeper(current, keeper)
    }
    pub(super) fn quarantine_retained_current(
        &self,
        node: Box<dyn super::retained_current::Pending>,
    ) {
        // Retention-only recovery: poison cannot discard an already paid owning
        // node, dispatch another request or claim any physical retirement.
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        state.retained_currents.quarantine(node);
        drop(state);
        self.retirement_changed.notify_one();
    }
    pub(super) fn install_retirement<S: super::retirement::NativeRetirementSink>(
        &self,
        prepared: &super::PreparedHostJob,
        node: Box<super::retirement::RetirementNode<S>>,
    ) -> Result<(), super::NativeRetirementInstallRefused<S>> {
        let state = self.state.lock();
        let mut state = match state {
            Ok(state) => state,
            Err(_) => {
                return Err(super::NativeRetirementInstallRefused {
                    error: WorkerConnectionError::ProtocolFailure,
                    node,
                });
            }
        };
        let error = state.ended.or(state
            .physically_reaped
            .then_some(WorkerConnectionError::WorkerLost));
        if let Some(error) = error {
            return Err(super::NativeRetirementInstallRefused { error, node });
        }
        let result = state.retirements.install(node, prepared);
        drop(state);
        if result.is_ok() {
            self.retirement_changed.notify_one();
        }
        result
    }
    pub(super) fn install_format_retirement<S: super::retirement::NativeRetirementSink>(
        &self,
        job: &HostChannelJob,
        node: Box<super::retirement::RetirementNode<S>>,
    ) -> Result<super::NativeFormatRegistration, super::NativeRetirementInstallRefused<S>> {
        let state = self.state.lock();
        let mut state = match state {
            Ok(state) => state,
            Err(_) => {
                return Err(super::NativeRetirementInstallRefused {
                    error: WorkerConnectionError::ProtocolFailure,
                    node,
                });
            }
        };
        let error = state.ended.or(state
            .physically_reaped
            .then_some(WorkerConnectionError::WorkerLost));
        if let Some(error) = error {
            return Err(super::NativeRetirementInstallRefused { error, node });
        }
        if job
            .reader_supply_state
            .load(std::sync::atomic::Ordering::Acquire)
            != super::reader_delivery::SUPPLY_UNUSED
        {
            return Err(super::NativeRetirementInstallRefused {
                error: WorkerConnectionError::Conflict,
                node,
            });
        }
        let registration = state.retirements.install_format(node, job)?;
        drop(state);
        self.retirement_changed.notify_one();
        Ok(registration)
    }
    pub(super) fn take_never_supplied(
        &self,
        job: &HostChannelJob,
        original: &prisena_format_plugin_contract::reader_partition::FormatPartitionGrant,
    ) -> Result<super::retirement::Delivery, WorkerConnectionError> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?;
        state.retirements.take_never_supplied(job, original)
    }
    pub(super) fn retire_never_attempted(
        &self,
        prepared: u64,
    ) -> Result<(), WorkerConnectionError> {
        let failure = WorkerConnectionError::ProtocolFailure;
        let mut state = self.state.lock().map_err(|_| failure)?;
        state.retirements.check_never_attempted(prepared)?;
        let mut failed = false;
        while let Some(delivery) = state.retirements.take_never_attempted(prepared)? {
            drop(state);
            failed |= delivery.finish().is_err();
            state = self.state.lock().map_err(|_| failure)?;
        }
        if failed { Err(failure) } else { Ok(()) }
    }
    pub(super) fn actual_reap(
        &self,
        actual: &WorkerConnection,
    ) -> Result<(), WorkerConnectionError> {
        let failure = WorkerConnectionError::ProtocolFailure;
        let mut state = self.state.lock().map_err(|_| failure)?;
        state.physically_reaped = true;
        state.retained_currents.reaped();
        state.retirements.reaped(actual)?;
        let mut failed = false;
        while let Some(mut delivery) = state.retirements.take_delivery() {
            drop(state);
            failed |= delivery.deliver().is_err();
            state = self.state.lock().map_err(|_| failure)?;
            state.retirements.restore(delivery);
        }
        while let Some(delivery) = state.retirements.take_complete() {
            drop(state);
            failed |= delivery.finish().is_err();
            state = self.state.lock().map_err(|_| failure)?;
        }
        // Each original role receives its own fact even if another sink fails.
        drop(state);
        self.end(WorkerConnectionError::WorkerLost);
        if failed { Err(failure) } else { Ok(()) }
    }
    fn drain_retirements(
        &self,
        connection: &std::sync::Weak<super::ConnectionInner>,
    ) -> Result<bool, WorkerConnectionError> {
        self.drain_retirements_inner(
            connection,
            #[cfg(test)]
            None,
        )
    }
    fn drain_retirements_inner(
        &self,
        connection: &std::sync::Weak<super::ConnectionInner>,
        #[cfg(test)] before_receive: Option<&dyn Fn()>,
    ) -> Result<bool, WorkerConnectionError> {
        let failure = WorkerConnectionError::ProtocolFailure;
        let mut state = self.state.lock().map_err(|_| failure)?;
        // DONTWAIT only, bounded per turn; never hold the native descriptor
        // mutex across an await, and never duplicate the lane or a right.
        let connection = connection
            .upgrade()
            .ok_or(WorkerConnectionError::WorkerLost)?;
        let ended = || {
            connection
                .closing
                .load(std::sync::atomic::Ordering::Acquire)
                || !connection.live.load(std::sync::atomic::Ordering::Acquire)
                || connection.monitor_stop.is_cancelled()
        };
        if ended() {
            return Err(WorkerConnectionError::WorkerLost);
        }
        {
            for _ in 0..8 {
                #[cfg(test)]
                if let Some(before_receive) = before_receive {
                    before_receive();
                }
                let frame = {
                    let lane = connection.descriptors.lock().map_err(|_| failure)?;
                    match lane.as_ref() {
                        Some(lane) => crate::descriptor_lane::control_retired::receive_any(lane)
                            .map_err(|_| {
                                // The explicit abort/connection-loss flag is
                                // published BEFORE socket shutdown. A read
                                // already in progress can observe its EOF/error
                                // before the driver's stop select is polled.
                                // This is loss, never a retirement/reap fact.
                                if ended() {
                                    WorkerConnectionError::WorkerLost
                                } else {
                                    failure
                                }
                            })?,
                        None => None,
                    }
                };
                let Some(frame) = frame else {
                    break;
                };
                match frame {
                    crate::descriptor_lane::control_retired::ReverseFrame::Retirement(frame) => {
                        state.retirements.reverse(&frame)?
                    }
                    crate::descriptor_lane::control_retired::ReverseFrame::Current(frame) => {
                        state.retained_currents.reverse(&frame)?
                    }
                }
            }
        }
        while let Some(mut delivery) = state.retirements.take_delivery() {
            drop(state);
            let result = delivery.deliver();
            state = self.state.lock().map_err(|_| failure)?;
            if state.physically_reaped {
                delivery.reaped()?;
            }
            state.retirements.restore(delivery);
            if result.is_err() && !state.physically_reaped {
                result?;
            }
        }
        while let Some(delivery) = state.retirements.take_complete() {
            drop(state);
            delivery.finish()?;
            state = self.state.lock().map_err(|_| failure)?;
        }
        while let Some(node) = state.retained_currents.take_complete() {
            drop(state);
            node.finish()?;
            state = self.state.lock().map_err(|_| failure)?;
        }
        Ok(state.retirements.control_wait() || state.retained_currents.pending())
    }
    pub(super) fn require_reader_retirement(
        &self,
        prepared: &super::PreparedHostJob,
    ) -> Result<(), WorkerConnectionError> {
        if matches!(
            prepared
                .request
                .source_authority
                .as_ref()
                .and_then(|s| s.scope.as_ref()),
            Some(
                prisena_format_plugin_contract::grpc_wire::source_authority::Scope::ReaderRange(_)
            )
        ) {
            self.state
                .lock()
                .map_err(|_| WorkerConnectionError::ProtocolFailure)?
                .retirements
                .require(prepared.sequence())?;
        }
        Ok(())
    }

    /// Fail with the channel's ending once it has ended.
    pub(super) fn usable(&self) -> Result<(), WorkerConnectionError> {
        match self.state.lock() {
            Ok(state) => state.ended.map_or(Ok(()), Err),
            Err(_) => Err(WorkerConnectionError::ProtocolFailure),
        }
    }

    /// Send one request and wait up to `timeout` for its answer.
    pub(super) fn call(
        &self,
        body: job_request::Body,
        job: Option<String>,
        timeout: Duration,
    ) -> Result<Answer, WorkerConnectionError> {
        self.call_inner(body, job, timeout, None)
    }

    pub(super) fn call_prepared(
        &self,
        body: job_request::Body,
        timeout: Duration,
        prepared: u64,
    ) -> Result<Answer, WorkerConnectionError> {
        self.call_inner(body, None, timeout, Some(prepared))
    }

    fn call_inner(
        &self,
        body: job_request::Body,
        job: Option<String>,
        timeout: Duration,
        prepared: Option<u64>,
    ) -> Result<Answer, WorkerConnectionError> {
        let answer = {
            let mut state = self
                .state
                .lock()
                .map_err(|_| WorkerConnectionError::ProtocolFailure)?;
            self.request_locked(&mut state, body, job, prepared)?
        };
        match self
            .runtime
            .block_on(async { tokio::time::timeout(timeout, answer).await })
        {
            Ok(Ok(answer)) => Ok(answer),
            Ok(Err(_)) => Err(self
                .usable()
                .err()
                .unwrap_or(WorkerConnectionError::WorkerLost)),
            Err(_) => Err(WorkerConnectionError::ControlTimeout),
        }
    }

    /// Send one request; its answer arrives on the returned receiver.
    fn request(
        &self,
        body: job_request::Body,
        job: Option<String>,
    ) -> Result<oneshot::Receiver<Answer>, WorkerConnectionError> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?;
        self.request_locked(&mut state, body, job, None)
    }

    /// Number and send a request under the state lock, so request numbers
    /// increase in sending order.
    fn request_locked(
        &self,
        state: &mut ChannelState,
        body: job_request::Body,
        job: Option<String>,
        prepared: Option<u64>,
    ) -> Result<oneshot::Receiver<Answer>, WorkerConnectionError> {
        if let Some(error) = state.ended {
            return Err(error);
        }
        if state.physically_reaped {
            return Err(WorkerConnectionError::WorkerLost);
        }
        let request = state
            .next_request
            .checked_add(1)
            .ok_or(WorkerConnectionError::ProtocolFailure)?;
        if let Some(prepared) = prepared {
            state.retirements.request(prepared, request)?;
        }
        self.requests
            .send(JobRequest {
                request,
                body: Some(body),
            })
            .map_err(|_| WorkerConnectionError::WorkerLost)?;
        state.next_request = request;
        let (reply, answer) = oneshot::channel();
        state.pending.insert(request, Pending { job, reply });
        Ok(answer)
    }

    /// Apply one Worker event: whether it was a snapshot. An error is a
    /// protocol failure that ends the channel.
    fn deliver(
        &self,
        event: JobEvent,
        context: &CallContext,
    ) -> Result<bool, WorkerConnectionError> {
        let failure = WorkerConnectionError::ProtocolFailure;
        let mut state = self.state.lock().map_err(|_| failure)?;
        if state.physically_reaped {
            return Err(WorkerConnectionError::WorkerLost);
        }
        match event.event.ok_or(failure)? {
            job_event::Event::Ack(acknowledgement) => {
                // Answers arrive in request order. The request stays pending
                // until its answer proves valid, so a protocol failure fails
                // the connection before its requester learns of it.
                let (&oldest, pending) = state.pending.first_key_value().ok_or(failure)?;
                if acknowledgement.request != oldest {
                    return Err(failure);
                }
                let named = pending.job.clone();
                let outcome = match acknowledgement.outcome.ok_or(failure)? {
                    job_ack::Outcome::Accepted(accepted) => {
                        decode_ack(accepted.clone())?;
                        Ok(accepted)
                    }
                    job_ack::Outcome::Rejected(rejected) => match Code::from(rejected.code) {
                        Code::Ok => return Err(failure),
                        code => Err(Status::new(code, rejected.message)),
                    },
                };
                let answered = acknowledgement.job.and_then(|job| job.job_id);
                let submitted = match (&named, &outcome) {
                    (None, Ok(_)) => Some(
                        answered
                            .filter(|job_id| {
                                valid_wire_id(job_id, 128) && !state.jobs.contains_key(job_id)
                            })
                            .ok_or(failure)?,
                    ),
                    (None, Err(_)) if answered.is_some() => return Err(failure),
                    (Some(named), _) if answered.as_ref() != Some(named) => return Err(failure),
                    _ => None,
                };
                // Bind the actual authenticated accepted Job before replying,
                // publishing any view or allowing an early retirement fact.
                if named.is_none() {
                    state.retirements.ack(oldest, submitted.as_deref())?;
                }
                let pending = state.pending.remove(&oldest).ok_or(failure)?;
                // A released Job sends no further snapshot.
                if let Some(named) = &named
                    && outcome.as_ref().is_ok_and(|accepted| {
                        accepted.disposition == AckDisposition::Released as i32
                    })
                {
                    state.jobs.remove(named);
                }
                let submitted = submitted.map(|job_id| {
                    let (view, receiver) = watch::channel(JobView::default());
                    state.jobs.insert(job_id.clone(), view);
                    (job_id, receiver)
                });
                let abandoned = submitted.as_ref().map(|(job_id, _)| job_id.clone());
                if pending.reply.send(Answer { outcome, submitted }).is_err()
                    && let Some(job_id) = abandoned
                {
                    // Its submitter stopped waiting: give the Job up.
                    let release = job_request::Body::Release(JobReference {
                        job_id: Some(job_id.clone()),
                    });
                    self.request_locked(&mut state, release, Some(job_id), None)?;
                }
                Ok(false)
            }
            job_event::Event::Snapshot(snapshot) => {
                let job_id = snapshot
                    .job
                    .as_ref()
                    .and_then(|job| job.job_id.clone())
                    .ok_or(failure)?;
                let view = state.jobs.get(&job_id).ok_or(failure)?;
                if !valid_job_snapshot(&snapshot, context) {
                    return Err(failure);
                }
                let settled = settled(&snapshot);
                view.send_replace(JobView {
                    snapshot: Some(*snapshot),
                    lost: None,
                });
                if settled {
                    state.jobs.remove(&job_id);
                }
                Ok(true)
            } // Reserved old3–6 fields decode with no event and are rejected by
              // event.event.ok_or above; no compatibility/refund route exists.
        }
    }

    /// The channel ended: fail every waiting request and every unsettled
    /// Job's view.
    fn end(&self, error: WorkerConnectionError) {
        if let Ok(mut state) = self.state.lock() {
            state.ended.get_or_insert(error);
            state.pending.clear();
            for (_, view) in std::mem::take(&mut state.jobs) {
                view.send_modify(|view| view.lost = Some(error));
            }
        }
    }
}

/// A Job submitted on a connection's Job channel: the latest snapshot the
/// Worker pushed, and the requests that steer the Job. Dropping the handle
/// before the Job settles releases it.
pub struct HostChannelJob {
    pub(super) connection: WorkerConnection,
    pub(super) channel: Arc<JobChannel>,
    pub(super) job: JobReference,
    pub(super) job_id: String,
    pub(super) view: watch::Receiver<JobView>,
    pub(super) released: bool,
    // Native Host preparation identity, never an id echoed by the Worker.
    pub(super) prepared_sequence: u64,
    // Distinct terminal unused cleanup can never masquerade as dispatch.
    pub(super) reader_supply_state: std::sync::atomic::AtomicU8,
}

impl HostChannelJob {
    /// Native object identity, not a Worker id/epoch echoed in a request.
    /// This observes no balance and grants no source or Reader readiness.
    pub fn belongs_to_connection(&self, connection: &WorkerConnection) -> bool {
        Arc::ptr_eq(&self.connection.inner, &connection.inner)
    }

    pub fn was_submitted_from(&self, prepared: &super::PreparedHostJob) -> bool {
        self.prepared_sequence == prepared.sequence()
            && std::sync::Weak::ptr_eq(
                &prepared.connection,
                &Arc::downgrade(&self.connection.inner),
            )
    }

    pub fn job(&self) -> &JobReference {
        &self.job
    }

    /// The latest snapshot the Worker pushed. A handle has one from the
    /// moment `submit_on_channel` returns it.
    pub fn snapshot(&self) -> Option<JobSnapshot> {
        self.view.borrow().snapshot.clone()
    }

    /// The latest snapshot, unless the connection was lost before the Job
    /// settled. A settled Job keeps its last snapshot.
    pub fn current(&self) -> Result<Option<JobSnapshot>, WorkerConnectionError> {
        let view = self.view.borrow();
        if let Some(error) = view.lost {
            return Err(error);
        }
        // The channel may not have noticed a connection the Host already
        // fenced.
        if !self.connection.is_live() && !view.snapshot.as_ref().is_some_and(settled) {
            return Err(WorkerConnectionError::WorkerLost);
        }
        Ok(view.snapshot.clone())
    }

    /// Whether the Worker sent the Job's last snapshot: the Job finished and
    /// has no result left to claim or discard.
    pub fn settled(&self) -> bool {
        self.view.borrow().snapshot.as_ref().is_some_and(settled)
    }

    /// Wait up to `timeout` for a snapshot newer than the last this handle
    /// saw; whether one arrived. Fails with the channel's loss if the
    /// channel ended before the Job settled.
    pub fn wait_changed(&mut self, timeout: Duration) -> Result<bool, WorkerConnectionError> {
        let runtime = Arc::clone(&self.channel.runtime);
        let outcome =
            runtime.block_on(async { tokio::time::timeout(timeout, self.view.changed()).await });
        self.observe(outcome.ok().map(|changed| changed.is_ok()))
    }

    /// Wait for a snapshot newer than the last this handle saw; `false` once
    /// none can arrive (the Job settled or was released).
    pub async fn changed(&mut self) -> Result<bool, WorkerConnectionError> {
        let changed = self.view.changed().await.is_ok();
        self.observe(Some(changed))
    }

    fn observe(&mut self, changed: Option<bool>) -> Result<bool, WorkerConnectionError> {
        if let Some(error) = self.view.borrow_and_update().lost {
            return Err(error);
        }
        Ok(changed == Some(true))
    }

    pub fn supply_credentials(
        &self,
        mut request: SupplyCredentialsRequest,
    ) -> Result<AckDisposition, WorkerConnectionError> {
        request.context = Some(self.connection.inner.call_context.clone());
        request.job = Some(self.job.clone());
        let timeout = self.connection.control_timeout()?;
        let outcome = self.call(job_request::Body::Credentials(request), timeout)?;
        decode_ack(outcome.map_err(map_rpc_status)?)
    }

    /// Cancel the Job; one that settled ignores it.
    pub fn cancel(&self) -> Result<AckDisposition, WorkerConnectionError> {
        if self.settled() {
            return Ok(AckDisposition::AlreadyApplied);
        }
        let nonce = format!(
            "cancel-{}",
            random_nonce().map_err(|_| WorkerConnectionError::InvalidConfiguration)?
        );
        let request = CancelJobRequest {
            context: Some(self.connection.inner.call_context.clone()),
            job: Some(self.job.clone()),
            cancellation_nonce: Some(nonce),
        };
        let timeout = self.connection.control_timeout()?;
        let disposition = match self.call(job_request::Body::Cancel(request), timeout)? {
            Ok(acknowledgement) => decode_ack(acknowledgement)?,
            Err(status) => {
                return match map_rpc_status(status) {
                    error @ (WorkerConnectionError::InvalidRequest
                    | WorkerConnectionError::Conflict
                    | WorkerConnectionError::NotFound
                    | WorkerConnectionError::FailedPrecondition
                    | WorkerConnectionError::PermissionDenied) => Err(error),
                    _ => Err(self.fail()),
                };
            }
        };
        // A Job that settled meanwhile may already be gone.
        if matches!(
            disposition,
            AckDisposition::Fenced | AckDisposition::AlreadyApplied | AckDisposition::NotFound
        ) {
            Ok(disposition)
        } else {
            Err(self.fail())
        }
    }

    /// Claim the fetched result, as `WorkerConnection::acknowledge_result`.
    pub fn acknowledge_result(
        &self,
        reference: ResultReference,
    ) -> Result<AckDisposition, WorkerConnectionError> {
        self.settle_result(reference, true)
    }

    /// Discard the result, as `WorkerConnection::discard_result`.
    pub fn discard_result(
        &self,
        reference: ResultReference,
    ) -> Result<AckDisposition, WorkerConnectionError> {
        self.settle_result(reference, false)
    }

    fn settle_result(
        &self,
        mut reference: ResultReference,
        acknowledge: bool,
    ) -> Result<AckDisposition, WorkerConnectionError> {
        reference.context = Some(self.connection.inner.call_context.clone());
        let call_policy = self.connection.attach_call_policy(&mut reference)?;
        let body = if acknowledge {
            job_request::Body::Acknowledge(reference)
        } else {
            job_request::Body::Discard(reference)
        };
        let outcome = self.call(
            body,
            Duration::from_secs(call_policy.control_timeout_seconds),
        )?;
        decode_ack(outcome.map_err(map_rpc_status)?)
    }

    /// Give the Job up and wait for the Worker to confirm: it cancels the Job
    /// if unfinished, discards its available result, and sends no more
    /// snapshots. A settled Job has nothing to give up.
    pub fn release(mut self) -> Result<(), WorkerConnectionError> {
        self.released = true;
        if self.settled() {
            return Ok(());
        }
        let timeout = self.connection.control_timeout()?;
        let outcome = self.call(job_request::Body::Release(self.job.clone()), timeout)?;
        match decode_ack(outcome.map_err(map_rpc_status)?)? {
            AckDisposition::Released => Ok(()),
            _ => Err(self.fail()),
        }
    }

    pub(super) fn call(
        &self,
        body: job_request::Body,
        timeout: Duration,
    ) -> Result<Result<ControlAck, Status>, WorkerConnectionError> {
        match self.channel.call(body, Some(self.job_id.clone()), timeout) {
            Ok(answer) => Ok(answer.outcome),
            Err(error @ WorkerConnectionError::ControlTimeout) => {
                self.connection.fail_protocol();
                Err(error)
            }
            Err(error) => Err(error),
        }
    }

    fn fail(&self) -> WorkerConnectionError {
        self.connection.fail_protocol();
        WorkerConnectionError::WorkerLost
    }
}

impl Drop for HostChannelJob {
    fn drop(&mut self) {
        let unsettled = {
            let view = self.view.borrow();
            view.lost.is_none() && !view.snapshot.as_ref().is_some_and(settled)
        };
        if !self.released && unsettled {
            // Without waiting: a handle may be dropped anywhere.
            let release = job_request::Body::Release(self.job.clone());
            let _ = self.channel.request(release, Some(self.job_id.clone()));
        }
    }
}

/// Finished with no result left to claim or discard: a Job's last snapshot.
/// A failed or canceled Query that kept partial Run Evidence finishes with
/// an available result (ADR-0181), so its last snapshot is the one after
/// that result's claim, discard or expiry.
fn settled(snapshot: &JobSnapshot) -> bool {
    matches!(
        JobState::try_from(snapshot.state),
        Ok(JobState::Succeeded | JobState::Failed | JobState::Canceled)
    ) && snapshot.result_disposition != ResultDisposition::Available as i32
}

#[cfg(test)]
mod tests;
