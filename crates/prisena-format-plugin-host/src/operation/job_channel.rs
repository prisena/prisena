//! The Host end of a connection's Job channel (ADR-0168). Requests go out in
//! order on one `RunJobs` stream; a reader thread matches the Worker's
//! in-order answers to them and routes each pushed snapshot to its Job's
//! handle. The channel lives as long as the connection: its loss fails the
//! connection, and a request the Worker does not answer within the control
//! timeout does too, since every later request waits behind it.

use std::collections::BTreeMap;
use std::os::unix::net::UnixStream as StdUnixStream;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};

use crate::HostRangeService;
use crate::worker_log::{PendingLogJob, WorkerLog};
use prisena_format_plugin_contract::grpc::valid_wire_id;
use prisena_format_plugin_contract::grpc_wire::{
    AckDisposition, CallContext, CancelJobRequest, ControlAck, CredentialRequest, JobEvent,
    JobReference, JobRequest, JobSnapshot, JobState, RangeSourceFacts, ResultDisposition,
    ResultReference, SupplyCredentialsRequest, SupplyRangeChannelRequest, job_ack, job_event,
    job_request,
};
use prisena_storage_access::{BoundFile, RequestScope, StorageAccess};
use tokio::runtime::Runtime;
use tokio::sync::{mpsc, oneshot, watch};
use tokio_stream::wrappers::UnboundedReceiverStream;
use tokio_util::sync::CancellationToken;
use tonic::{Code, Status};

use super::{
    WorkerConnection, WorkerConnectionError, decode_ack, map_rpc_status, random_nonce,
    valid_job_snapshot,
};

pub(super) struct JobChannel {
    runtime: Arc<Runtime>,
    development_log: Option<Arc<WorkerLog>>,
    /// Unbounded: every request is a Host action, and each but a release
    /// waits for its answer.
    requests: mpsc::UnboundedSender<JobRequest>,
    state: Mutex<ChannelState>,
}

#[derive(Default)]
struct ChannelState {
    next_request: u64,
    /// Requests awaiting their answers, which arrive in request order.
    pending: BTreeMap<u64, Pending>,
    /// The view of each unsettled Job, by Worker Job id.
    jobs: BTreeMap<String, watch::Sender<JobView>>,
    ended: Option<WorkerConnectionError>,
}

struct Pending {
    /// The Job the request names; a submit names none.
    job: Option<String>,
    retains_unclassified: bool,
    log_job: Option<PendingLogJob>,
    reply: oneshot::Sender<Answer>,
}

/// The Worker's answer to one request; an accepted submit's also carries
/// the new Job's id and view.
pub(super) struct Answer {
    pub(super) outcome: Result<ControlAck, Status>,
    pub(super) submitted: Option<(String, watch::Receiver<JobView>)>,
    pub(super) log_job: Option<PendingLogJob>,
}

/// What a channel Job's handle sees.
#[derive(Clone, Debug, Default)]
pub(super) struct JobView {
    snapshot: Option<JobSnapshot>,
    received_at: Option<Instant>,
    retains_unclassified: bool,
    /// The channel ended before the Job settled.
    lost: Option<WorkerConnectionError>,
}

impl JobView {
    pub(super) fn has_snapshot_or_loss(&self) -> bool {
        self.snapshot.is_some() || self.lost.is_some()
    }

    pub(super) fn loss(&self) -> Option<WorkerConnectionError> {
        self.lost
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
            development_log: inner.development_log.get().cloned(),
            requests,
            state: Mutex::default(),
        });
        let reader = Arc::clone(&channel);
        let runtime = Arc::clone(&inner.runtime);
        let context = inner.call_context.clone();
        let developer_detail = inner.developer_detail;
        let stop = inner.monitor_stop.clone();
        let changes = Arc::clone(&inner.job_changes);
        let connection = Arc::downgrade(inner);
        // A thread, as for the lane monitors: the last connection runtime
        // reference must not be dropped inside that runtime.
        std::thread::spawn(move || {
            let ended = runtime.block_on(async {
                loop {
                    let event = tokio::select! {
                        () = stop.cancelled() => return None,
                        event = stream.message() => event,
                    };
                    match event {
                        Ok(Some(event)) => {
                            match reader.deliver(event, &context, developer_detail) {
                                Ok(true) => changes.send_modify(|count| *count += 1),
                                Ok(false) => {}
                                Err(error) => return Some(error),
                            }
                        }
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
        });
        Ok(channel)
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
        retains_unclassified: bool,
        timeout: Duration,
    ) -> Result<Answer, WorkerConnectionError> {
        let deadline = Instant::now()
            .checked_add(timeout)
            .ok_or(WorkerConnectionError::InvalidRequest)?;
        self.call_until(body, job, retains_unclassified, deadline)
    }

    fn call_until(
        &self,
        body: job_request::Body,
        job: Option<String>,
        retains_unclassified: bool,
        deadline: Instant,
    ) -> Result<Answer, WorkerConnectionError> {
        let answer = self.request(body, job, retains_unclassified)?;
        match self
            .runtime
            .block_on(async { tokio::time::timeout_at(deadline.into(), answer).await })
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
        retains_unclassified: bool,
    ) -> Result<oneshot::Receiver<Answer>, WorkerConnectionError> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?;
        self.request_locked(&mut state, body, job, retains_unclassified)
    }

    /// Number and send a request under the state lock, so request numbers
    /// increase in sending order.
    fn request_locked(
        &self,
        state: &mut ChannelState,
        body: job_request::Body,
        job: Option<String>,
        retains_unclassified: bool,
    ) -> Result<oneshot::Receiver<Answer>, WorkerConnectionError> {
        if let Some(error) = state.ended {
            return Err(error);
        }
        let request = state
            .next_request
            .checked_add(1)
            .ok_or(WorkerConnectionError::ProtocolFailure)?;
        let log_job = if retains_unclassified
            && let Some(log) = &self.development_log
            && let job_request::Body::Submit(submit) = &body
            && let Some(operation) = submit.operation_key.as_deref()
        {
            log.admit_local_job(request, operation)
        } else {
            None
        };
        self.requests
            .send(JobRequest {
                request,
                body: Some(body),
            })
            .map_err(|_| WorkerConnectionError::WorkerLost)?;
        state.next_request = request;
        let (reply, answer) = oneshot::channel();
        state.pending.insert(
            request,
            Pending {
                job,
                retains_unclassified,
                log_job,
                reply,
            },
        );
        Ok(answer)
    }

    /// Apply one Worker event: whether it was a snapshot. An error is a
    /// protocol failure that ends the channel.
    fn deliver(
        &self,
        event: JobEvent,
        context: &CallContext,
        developer_detail: bool,
    ) -> Result<bool, WorkerConnectionError> {
        let failure = WorkerConnectionError::ProtocolFailure;
        let mut state = self.state.lock().map_err(|_| failure)?;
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
                    let (view, receiver) = watch::channel(JobView {
                        retains_unclassified: pending.retains_unclassified,
                        ..JobView::default()
                    });
                    state.jobs.insert(job_id.clone(), view);
                    (job_id, receiver)
                });
                let abandoned = submitted.as_ref().map(|(job_id, _)| job_id.clone());
                if pending
                    .reply
                    .send(Answer {
                        outcome,
                        submitted,
                        log_job: pending.log_job,
                    })
                    .is_err()
                    && let Some(job_id) = abandoned
                {
                    // Its submitter stopped waiting: give the Job up.
                    let release = job_request::Body::Release(JobReference {
                        job_id: Some(job_id.clone()),
                    });
                    self.request_locked(&mut state, release, Some(job_id), false)?;
                }
                Ok(false)
            }
            job_event::Event::Snapshot(mut snapshot) => {
                let job_id = snapshot
                    .job
                    .as_ref()
                    .and_then(|job| job.job_id.clone())
                    .ok_or(failure)?;
                let view = state.jobs.get(&job_id).ok_or(failure)?;
                if !valid_job_snapshot(&snapshot, context) {
                    return Err(failure);
                }
                let (retains_unclassified, received_at) = {
                    let previous = view.borrow();
                    let received_at = snapshot
                        .credential_request
                        .as_ref()
                        .filter(|ready| {
                            ready.connection_revision.is_none()
                                && previous
                                    .snapshot
                                    .as_ref()
                                    .and_then(|reading| reading.credential_request.as_ref())
                                    == Some(*ready)
                        })
                        .and(previous.received_at)
                        .unwrap_or_else(Instant::now);
                    (previous.retains_unclassified, received_at)
                };
                if let Some(failure) = &mut snapshot.failure {
                    if !developer_detail {
                        failure.developer_detail = None;
                        failure.developer_detail_omitted = false;
                    } else if !retains_unclassified
                        && failure
                            .developer_detail
                            .as_ref()
                            .is_some_and(|detail| detail.unclassified)
                    {
                        failure.developer_detail = None;
                    }
                }
                let settled = settled(&snapshot);
                view.send_replace(JobView {
                    snapshot: Some(*snapshot),
                    received_at: Some(received_at),
                    retains_unclassified,
                    lost: None,
                });
                if settled {
                    state.jobs.remove(&job_id);
                }
                Ok(true)
            }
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
    pub(super) log_job: Option<PendingLogJob>,
    pub(super) view: watch::Receiver<JobView>,
    pub(super) released: AtomicBool,
}

impl HostChannelJob {
    /// The owning Workbench may retain this Job's log correlation after
    /// settlement because it submitted a verified local or source-free grant.
    pub fn retains_development_diagnostics(&self) -> bool {
        self.log_job.is_some()
    }

    /// Publish the log association only after the owning Workbench has
    /// recorded this acknowledged Job in its Window.
    pub fn bind_development_log(&self) {
        if let Some(grant) = &self.log_job {
            grant.accept(&self.job_id);
        }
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
        Ok(self.live_view()?.snapshot.clone())
    }

    /// Read the Worker event with its receipt instant. Repeated notices for a
    /// remote readiness keep the first receipt of that request.
    pub fn timed_snapshot(&self) -> Result<Option<(JobSnapshot, Instant)>, WorkerConnectionError> {
        let view = self.live_view()?;
        Ok(view.snapshot.clone().zip(view.received_at))
    }

    pub fn changes(&self) -> watch::Receiver<u64> {
        self.connection.job_changes()
    }

    pub fn spawn_host_watch(
        &self,
        task: impl std::future::Future<Output = ()> + Send + 'static,
    ) -> Result<(), WorkerConnectionError> {
        let runtime = self.channel.runtime.clone();
        std::thread::Builder::new()
            .name("prisena-range-watch".into())
            .spawn(move || runtime.block_on(task))
            .map(|_| ())
            .map_err(|_| WorkerConnectionError::FailedPrecondition)
    }

    pub fn notify_host_change(&self) {
        self.connection
            .inner
            .job_changes
            .send_modify(|count| *count += 1);
    }

    fn live_view(&self) -> Result<watch::Ref<'_, JobView>, WorkerConnectionError> {
        if !self.settled() {
            self.connection.check_memory_limit()?;
        }
        let view = self.view.borrow();
        if let Some(error) = view.lost {
            return Err(error);
        }
        // The channel may not have noticed a connection the Host already fenced.
        if !self.connection.is_live() && !view.snapshot.as_ref().is_some_and(settled) {
            return Err(self.connection.lost_error());
        }
        Ok(view)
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
        if !self.settled() {
            self.connection.check_memory_limit()?;
        }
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

    /// Supply one ready remote-range Job. Run on a blocking Host thread.
    /// The sender's endpoint is retained until acknowledgement or epoch loss,
    /// including a Job cancel that races the send. A stale or refused supply
    /// leaves the terminal to the Worker snapshot.
    /// The read deadline also bounds descriptor delivery and acknowledgement.
    #[allow(clippy::too_many_arguments)]
    pub fn supply_ranges(
        &self,
        readiness: &CredentialRequest,
        facts: RangeSourceFacts,
        storage: Arc<StorageAccess>,
        scope: RequestScope,
        file: BoundFile,
        owner_released: CancellationToken,
        read_deadline: Instant,
    ) -> Result<Option<HostRangeService>, WorkerConnectionError> {
        if readiness.connection_revision.is_some()
            || readiness.job.as_ref() != Some(&self.job)
            || !prisena_format_plugin_contract::range_channel::valid_source_facts(&facts)
            || facts.source_length != Some(file.witness.file_len())
        {
            return Err(WorkerConnectionError::FailedPrecondition);
        }
        if owner_released.is_cancelled()
            || self
                .current()?
                .and_then(|snapshot| snapshot.credential_request)
                .as_ref()
                != Some(readiness)
        {
            return Ok(None);
        }
        let timeout = self.connection.control_timeout()?;
        let deadline = read_deadline.min(scope.operation.deadline());
        if Instant::now() >= deadline {
            return Err(WorkerConnectionError::ControlTimeout);
        }
        // The Worker range envelope uses the operation deadline. The Host
        // separately ends its credential-bound control waits by deadline.
        let remaining = scope
            .operation
            .deadline()
            .saturating_duration_since(Instant::now());
        let deadline_ns = crate::diagnostic_monotonic_ns()
            .checked_add(
                u64::try_from(remaining.as_nanos())
                    .map_err(|_| WorkerConnectionError::InvalidRequest)?,
            )
            .ok_or(WorkerConnectionError::InvalidRequest)?;
        let nonce = random_nonce().map_err(|_| WorkerConnectionError::InvalidConfiguration)?;
        let ticket =
            nonce[..prisena_format_plugin_contract::grpc::DESCRIPTOR_TICKET_BYTES].to_owned();
        let (host_end, worker_end) =
            StdUnixStream::pair().map_err(|_| WorkerConnectionError::FailedPrecondition)?;
        host_end
            .set_nonblocking(true)
            .map_err(|_| WorkerConnectionError::FailedPrecondition)?;
        let service = {
            let _entered = self.channel.runtime.enter();
            let host_end = tokio::net::UnixStream::from_std(host_end)
                .map_err(|_| WorkerConnectionError::FailedPrecondition)?;
            // An owner release closes this endpoint while the sending copy
            // remains with the blocking call until the Worker answers.
            HostRangeService::spawn(host_end, storage, scope, file, deadline_ns, owner_released)
        };
        let request = SupplyRangeChannelRequest {
            context: Some(self.connection.inner.call_context.clone()),
            job: Some(self.job.clone()),
            descriptor_ticket: Some(ticket.clone()),
            source_reference: readiness.source_reference.clone(),
            deadline_ns,
            readiness_nonce: readiness.readiness_nonce.clone(),
            source: Some(facts),
        };
        let answer = retain_range_end(
            worker_end,
            |end| {
                self.connection
                    .deliver_range_descriptor(&ticket, end, deadline)
            },
            || {
                let control_deadline = Instant::now().checked_add(timeout).unwrap_or(deadline);
                // Always name the right after it entered the descriptor lane.
                self.channel
                    .call_until(
                        job_request::Body::RangeChannel(Box::new(request)),
                        Some(self.job_id.clone()),
                        false,
                        control_deadline.min(deadline),
                    )
                    .inspect_err(|_| self.connection.fail_protocol())
            },
        )?;
        let Ok(ack) = answer.outcome else {
            return Ok(None);
        };
        if decode_ack(ack)? != AckDisposition::Installed {
            return Err(self.fail());
        }
        Ok(Some(service))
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
    pub fn release(self) -> Result<(), WorkerConnectionError> {
        self.release_job()
    }

    /// Explicitly release a Job even while Core is holding its last reading.
    pub fn release_job(&self) -> Result<(), WorkerConnectionError> {
        if self.released.swap(true, Ordering::AcqRel) || self.settled() {
            return Ok(());
        }
        let timeout = self.connection.control_timeout()?;
        let outcome = self.call(job_request::Body::Release(self.job.clone()), timeout)?;
        match decode_ack(outcome.map_err(map_rpc_status)?)? {
            AckDisposition::Released => Ok(()),
            _ => Err(self.fail()),
        }
    }

    pub fn release_without_waiting(&self) {
        let unsettled = {
            let view = self.view.borrow();
            view.lost.is_none() && !view.snapshot.as_ref().is_some_and(settled)
        };
        if unsettled && !self.released.swap(true, Ordering::AcqRel) {
            let release = job_request::Body::Release(self.job.clone());
            let _ = self
                .channel
                .request(release, Some(self.job_id.clone()), false);
        }
    }

    fn call(
        &self,
        body: job_request::Body,
        timeout: Duration,
    ) -> Result<Result<ControlAck, Status>, WorkerConnectionError> {
        match self
            .channel
            .call(body, Some(self.job_id.clone()), false, timeout)
        {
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

fn retain_range_end<T>(
    worker_end: StdUnixStream,
    deliver: impl FnOnce(&StdUnixStream) -> Result<(), WorkerConnectionError>,
    acknowledge: impl FnOnce() -> Result<T, WorkerConnectionError>,
) -> Result<T, WorkerConnectionError> {
    deliver(&worker_end)?;
    let answer = acknowledge();
    drop(worker_end);
    answer
}

impl Drop for HostChannelJob {
    fn drop(&mut self) {
        self.release_without_waiting();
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
