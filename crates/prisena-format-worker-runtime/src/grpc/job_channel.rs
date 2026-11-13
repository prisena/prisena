//! The connection's Job channel (`RunJobs`): one ordered stream on which the
//! Host submits and steers Jobs. The Worker answers each request in order
//! and pushes the snapshot of each of the channel's Jobs when it changes,
//! until the snapshot that shows the Job settled (finished, and no result
//! available). Jobs still reported when the channel ends are released.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

use futures_util::{Stream, StreamExt};
use prisena_format_plugin_contract::bound_job_snapshot_event;
use prisena_format_plugin_contract::grpc_wire::{
    AckDisposition, CallContext, ControlAck, JobAck, JobEvent, JobReference, JobRequest,
    JobSnapshot, JobState, RejectedJobRequest, ResultDisposition, job_ack, job_event, job_request,
};
use tokio::sync::mpsc;
use tonic::Status;

use super::SharedState;

#[cfg(test)]
#[path = "job_channel_descriptor_tests.rs"]
mod descriptor_tests;

/// Events the Worker buffers ahead of the Host's reads.
pub(super) const JOB_CHANNEL_EVENTS: usize = 8;

pub(super) enum ChannelEvent {
    Ordinary(JobEvent),
    Native(crate::NativeJobEventFrame),
}
impl std::fmt::Debug for ChannelEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Ordinary(_) => "ChannelEvent::Ordinary",
            Self::Native(_) => "ChannelEvent::Native",
        })
    }
}
/// Legacy generated streaming only unwraps actual ordinary queue items.
pub(super) struct OrdinaryEventStream(
    pub(super) tokio_stream::wrappers::ReceiverStream<Result<ChannelEvent, Status>>,
);
impl Stream for OrdinaryEventStream {
    type Item = Result<JobEvent, Status>;
    fn poll_next(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Self::Item>> {
        match std::pin::Pin::new(&mut self.get_mut().0).poll_next(cx) {
            std::task::Poll::Ready(Some(Ok(ChannelEvent::Ordinary(event)))) => {
                std::task::Poll::Ready(Some(Ok(event)))
            }
            std::task::Poll::Ready(Some(Ok(ChannelEvent::Native(_)))) => {
                std::task::Poll::Ready(None)
            }
            std::task::Poll::Ready(Some(Err(status))) => std::task::Poll::Ready(Some(Err(status))),
            std::task::Poll::Ready(None) => std::task::Poll::Ready(None),
            std::task::Poll::Pending => std::task::Poll::Pending,
        }
    }
}

/// A connection has at most one open Job channel.
#[derive(Default)]
pub(super) struct JobChannelSlot {
    open: AtomicBool,
    opened: AtomicU64,
}

impl JobChannelSlot {
    pub(super) fn claim_raw(&self) -> Result<u64, ()> {
        if self.open.swap(true, Ordering::AcqRel) {
            return Err(());
        }
        match self
            .opened
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |old| {
                old.checked_add(1)
            }) {
            Ok(old) => Ok(old + 1),
            Err(_) => {
                self.open.store(false, Ordering::Release);
                Err(())
            }
        }
    }
    pub(super) fn release_raw(&self) {
        self.open.store(false, Ordering::Release);
    }
    pub(super) fn current_channel(&self) -> Option<u64> {
        self.open
            .load(Ordering::Acquire)
            .then(|| self.opened.load(Ordering::Acquire))
            .filter(|id| *id != 0)
    }
    /// Claim the slot for a new channel and number it.
    pub(super) fn claim(&self) -> Result<u64, Status> {
        if self.open.swap(true, Ordering::AcqRel) {
            return Err(Status::failed_precondition("a Job channel is already open"));
        }
        Ok(self.opened.fetch_add(1, Ordering::AcqRel) + 1)
    }
}

/// Vacates the slot when the channel's task ends, however it ends.
struct Vacate(Arc<SharedState>);

impl Drop for Vacate {
    fn drop(&mut self) {
        self.0.job_channel.open.store(false, Ordering::Release);
    }
}

/// Why a channel ended.
enum End {
    /// The Host closed its requests or stopped reading.
    Closed,
    /// The channel ends with this status.
    Failed(Status),
}

/// Serve the claimed channel `channel` until it ends, then release the Jobs
/// it still reports.
pub(super) async fn serve(
    shared: Arc<SharedState>,
    channel: u64,
    requests: impl Stream<Item = Result<JobRequest, Status>> + Unpin,
    events: mpsc::Sender<Result<ChannelEvent, Status>>,
) {
    let _vacate = Vacate(Arc::clone(&shared));
    let mut served = Channel {
        shared,
        channel,
        events,
        reported: BTreeMap::new(),
        last_request: 0,
        rejected: [None, None],
        raw: false,
        raw_control: None,
    };
    let end = served.run(requests).await;
    let unsettled = std::mem::take(&mut served.reported)
        .into_keys()
        .collect::<Vec<_>>();
    if !unsettled.is_empty() {
        let _ = served.shared.jobs.release_channel_jobs(unsettled);
    }
    // One persistent Job channel owns descriptor delivery for this epoch.
    // Once it ends, even a not-yet-submitted right has no future consumer.
    served.shared.jobs.close_descriptor_lane();
    served.shared.shutdown.cancel();
    if let End::Failed(status) = end {
        let _ = served.events.send(Err(status)).await;
    }
}

/// SAME old one Job-channel task/queue. The raw request reader validates and
/// pays native DTOs before this consumer can observe them. Accepted native
/// admission remains closed until its independent constructors are installed.
pub(super) async fn serve_raw(
    shared: Arc<SharedState>,
    channel: u64,
    body: hyper::body::Incoming,
    events: mpsc::Sender<Result<ChannelEvent, Status>>,
    raw_control: super::raw_control::RawControl,
    payment: super::raw_control::RawControlLoan,
) {
    let _vacate = Vacate(shared.clone());
    #[cfg(test)]
    super::raw_control::tests::entered(&raw_control).await;
    let mut requests = super::raw_request::RawRequestReader::new_source_control(
        body,
        shared.jobs.clone(),
        channel,
        payment,
    );
    let mut served = Channel {
        shared,
        channel,
        events,
        reported: BTreeMap::new(),
        last_request: 0,
        rejected: [None, None],
        raw: true,
        raw_control: Some(raw_control),
    };
    let end = served.run_raw(&mut requests).await;
    let _native_drained = served.shared.jobs.drain_native_channel(channel).await;
    let unsettled = std::mem::take(&mut served.reported)
        .into_keys()
        .collect::<Vec<_>>();
    if !unsettled.is_empty() {
        let _ = served.shared.jobs.release_channel_jobs(unsettled);
    }
    served.shared.jobs.close_descriptor_lane();
    served.shared.shutdown.cancel();
    // Native transport close carries no generic owned Status allocation.
    drop(end);
}
struct Channel {
    shared: Arc<SharedState>,
    channel: u64,
    events: mpsc::Sender<Result<ChannelEvent, Status>>,
    /// The channel's unsettled Jobs and the snapshot last sent of each.
    reported: BTreeMap<String, Option<JobSnapshot>>,
    last_request: u64,
    rejected: [Option<crate::job::RejectedRole>; 2],
    raw: bool,
    raw_control: Option<super::raw_control::RawControl>,
}

impl Channel {
    async fn run_raw(&mut self, requests: &mut super::raw_request::RawRequestReader) -> End {
        let jobs = self.shared.jobs.clone();
        let shutdown = self.shared.shutdown.clone();
        loop {
            let reading = requests.next_request();
            tokio::pin!(reading);
            let request = loop {
                let changed = jobs.state_changed().notified();
                tokio::pin!(changed);
                changed.as_mut().enable();
                let recheck_at = match self.report().await {
                    Ok(at) => at,
                    Err(end) => return end,
                };
                let recheck = async move {
                    match recheck_at {
                        Some(at) => tokio::time::sleep_until(at.into()).await,
                        None => std::future::pending().await,
                    }
                };
                tokio::select! {
                    biased;
                    ()=shutdown.cancelled()=>return End::Closed,
                    ()=self.events.closed()=>return End::Closed,
                    request=&mut reading, if self.rejected.iter().all(Option::is_none)=>break request,
                    ()=&mut changed=>{},
                    ()=recheck=>{},
                }
            };
            match request {
                Ok(Some(super::raw_request::VerifiedRequest::Ordinary(request))) => {
                    let ack = match self.answer(request).await {
                        Ok(ack) => ack,
                        Err(end) => return end,
                    };
                    if let Err(end) = self
                        .send(JobEvent {
                            event: Some(job_event::Event::Ack(ack)),
                        })
                        .await
                    {
                        return end;
                    }
                }
                Ok(Some(super::raw_request::VerifiedRequest::Native { request, original })) => {
                    let ack = match self
                        .shared
                        .jobs
                        .native_raw_owned_ack(self.channel, request, &original)
                        .await
                    {
                        Ok(ack) => ack,
                        Err(_) => return End::Closed,
                    };
                    let frame = match ack.into_encoded() {
                        Ok(frame) => frame,
                        Err(_) => return End::Closed,
                    };
                    if self
                        .send_channel_event(Ok(ChannelEvent::Native(frame)))
                        .await
                        .is_err()
                    {
                        return End::Closed;
                    }
                }
                Ok(Some(super::raw_request::VerifiedRequest::KnownEnded(receipt))) => {
                    let ack = match self
                        .shared
                        .jobs
                        .native_known_ended_ack(self.channel, receipt)
                        .await
                    {
                        Ok(ack) => ack,
                        Err(_) => return End::Closed,
                    };
                    let frame = match ack.into_encoded() {
                        Ok(frame) => frame,
                        Err(_) => return End::Closed,
                    };
                    if self
                        .send_channel_event(Ok(ChannelEvent::Native(frame)))
                        .await
                        .is_err()
                    {
                        return End::Closed;
                    }
                }
                Ok(None) | Err(_) => return End::Closed,
            }
        }
    }
    async fn run(
        &mut self,
        mut requests: impl Stream<Item = Result<JobRequest, Status>> + Unpin,
    ) -> End {
        let jobs = Arc::clone(&self.shared.jobs);
        let shutdown = self.shared.shutdown.clone();
        loop {
            // Registered before reading, so no change is missed.
            let changed = jobs.state_changed().notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            let recheck_at = match self.report().await {
                Ok(recheck_at) => recheck_at,
                Err(end) => return end,
            };
            let recheck = async move {
                match recheck_at {
                    Some(at) => tokio::time::sleep_until(at.into()).await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                biased;
                () = shutdown.cancelled() => {
                    return End::Failed(Status::unavailable("Worker is shutting down"));
                }
                () = self.events.closed() => return End::Closed,
                request = requests.next(), if self.rejected.iter().all(Option::is_none) => match request {
                    Some(Ok(request)) => {
                        let acknowledgement = match self.answer(request).await {
                            Ok(acknowledgement) => acknowledgement,
                            Err(end) => return end,
                        };
                        let event = JobEvent {
                            event: Some(job_event::Event::Ack(acknowledgement)),
                        };
                        if let Err(end) = self.send(event).await {
                            return end;
                        }
                    }
                    None | Some(Err(_)) => return End::Closed,
                },
                () = &mut changed => {}
                () = recheck => {}
            }
        }
    }

    /// Send the snapshot of each reported Job that changed and stop
    /// reporting each that settled. Returns when an available result may
    /// expire next.
    async fn report(&mut self) -> Result<Option<Instant>, End> {
        if self.raw {
            std::future::poll_fn(|cx| {
                std::task::Poll::Ready(self.shared.jobs.poll_native_executions(self.channel, cx))
            })
            .await
            .map_err(|_| End::Closed)?;
        }
        let rejection_pending = self.reap_rejected()?;
        let retirement_pending = rejection_pending
            || if self.raw {
                self.shared
                    .jobs
                    .drive_native_retirements(self.channel)
                    .map_err(|_| End::Closed)?
            } else {
                self.shared
                    .jobs
                    .drive_retirements(self.channel)
                    .map_err(End::Failed)?
            };
        let native = crate::NativeJobEventProducer::new(self.shared.jobs.clone(), self.channel);
        for job in self.reported.keys() {
            if native.contains(job).map_err(|_| End::Closed)? {
                // Generated Prost output cannot carry affine native ownership.
                // The fixed raw same-route producer must consume NativeFrame;
                // never clone a native Snapshot through an ordinary scopeNone.
                return Err(End::Closed);
            }
        }
        if self.raw {
            while let Some(frame) = self
                .shared
                .jobs
                .next_native_channel_report(self.channel)
                .map_err(|_| End::Closed)?
            {
                self.send_channel_event(Ok(ChannelEvent::Native(frame)))
                    .await
                    .map_err(|_| End::Closed)?;
            }
        }
        let job_ids = self.reported.keys().cloned().collect::<Vec<_>>();
        let (snapshots, recheck_at) = self
            .shared
            .jobs
            .channel_view(&job_ids)
            .map_err(End::Failed)?;
        for (job_id, snapshot) in job_ids.into_iter().zip(snapshots) {
            // The runtime keeps a Job its channel reports.
            let snapshot =
                snapshot.ok_or_else(|| End::Failed(Status::internal("a reported Job vanished")))?;
            if self.reported.get(&job_id).and_then(Option::as_ref) == Some(&snapshot) {
                continue;
            }
            let settled = settled(&snapshot);
            let event = bound_job_snapshot_event(snapshot.clone()).map_err(End::Failed)?;
            self.send(event).await?;
            if settled {
                self.reported.remove(&job_id);
                if !self.raw {
                    self.shared.jobs.close_channel_job(&job_id);
                }
            } else {
                self.reported.insert(job_id, Some(snapshot));
            }
        }
        let recheck_at = if self.raw {
            match self
                .shared
                .jobs
                .native_channel_recheck_at(self.channel)
                .map_err(|_| End::Closed)?
            {
                Some(native) => Some(recheck_at.map_or(native, |ordinary| ordinary.min(native))),
                None => recheck_at,
            }
        } else {
            recheck_at
        };
        let recheck_at = if retirement_pending {
            let at = Instant::now() + std::time::Duration::from_millis(25);
            Some(recheck_at.map_or(at, |other| other.min(at)))
        } else {
            recheck_at
        };
        Ok(recheck_at)
    }

    /// A fixed native epilogue only, after actual unpublished owners retired.
    /// Take its original slot before Control send; restore on WouldBlock.
    fn reap_rejected(&mut self) -> Result<bool, End> {
        for index in 0..self.rejected.len() {
            let Some(mut role) = self.rejected[index].take() else {
                continue;
            };
            let frame = role.frame().map_err(End::Failed)?;
            match self.shared.jobs.send_native_retirement(&frame) {
                Ok(true) if role.control() => {}
                Ok(true) => {
                    role.fact_sent();
                    self.rejected[index] = Some(role);
                }
                Ok(false) => {
                    self.rejected[index] = Some(role);
                    return Ok(true);
                }
                Err(status) => {
                    self.rejected[index] = Some(role);
                    return Err(End::Failed(status));
                }
            }
        }
        Ok(self.rejected.iter().any(Option::is_some))
    }

    /// Apply one request and say how it went. A request that breaks the
    /// channel's protocol, or whose call context is wrong, ends the channel.
    async fn answer(&mut self, request: JobRequest) -> Result<JobAck, End> {
        if let Some(job_request::Body::Submit(submit)) = request.body.as_ref()
            && self
                .shared
                .jobs
                .native_event_original_before_submit(request.request, submit)
                .map_err(|_| End::Closed)?
                .is_some()
        {
            // This legacy generated response has no affine native frame slot.
            // Native raw source uses the canonical owner before any generic
            // authorization/claim/Status constructor; never fall through here.
            return Err(End::Closed);
        }
        // Authenticate before touching delivered authority. Claim before any
        // protocol/admission rejection so even a repeated Submit retires its
        // own rights. Ordinary claim failures remain rejected acknowledgements.
        let descriptors = match request.body.as_ref() {
            Some(job_request::Body::Submit(submit)) => {
                self.authorize(submit.context.as_ref()).await?;
                Some(self.shared.jobs.claim_submission_descriptors(submit))
            }
            _ => None,
        };
        let reader_descriptor = match request.body.as_ref() {
            Some(job_request::Body::ReaderRange(supply)) => {
                self.authorize(supply.context.as_ref()).await?;
                Some(self.shared.jobs.claim_reader_range_descriptor(supply))
            }
            _ => None,
        };
        if request.request <= self.last_request {
            return Err(End::Failed(Status::invalid_argument(
                "Job channel requests must increase",
            )));
        }
        self.last_request = request.request;
        let body = request
            .body
            .ok_or_else(|| End::Failed(Status::invalid_argument("Job channel request is empty")))?;
        let jobs = Arc::clone(&self.shared.jobs);
        let (job, outcome) = match body {
            job_request::Body::Submit(submit) => {
                let admitted = match descriptors
                    .expect("an authenticated Submit claimed its descriptors")
                {
                    Ok(descriptors) => {
                        let (outcome, rejected) =
                            jobs.submit_claimed_with_retirement(self.channel, *submit, descriptors);
                        if let Some([source, import]) = rejected {
                            if self.rejected.iter().any(Option::is_some) {
                                return Err(End::Failed(Status::internal(
                                    "original rejected-source epilogue is occupied",
                                )));
                            }
                            self.rejected = [Some(source), Some(import)];
                        }
                        outcome
                    }
                    Err(status) => Err(status), // Unknown claim cannot mint cleanup
                };
                match admitted {
                    Ok(job_id) => {
                        self.reported.insert(job_id.clone(), None);
                        (Some(job_id), Ok(ack(AckDisposition::Accepted, "job")))
                    }
                    Err(status) => (None, Err(status)),
                }
            }
            job_request::Body::ReaderRange(request) => {
                let named = named(request.job.as_ref());
                let descriptor = reader_descriptor
                    .expect("an authenticated Reader supply claimed its descriptor");
                let outcome = self
                    .owned(request.job.as_ref())
                    .and_then(|_| jobs.supply_reader_range(request, descriptor));
                (named, outcome)
            }
            job_request::Body::ReaderPartition(request) => {
                self.authorize(request.context.as_ref()).await?;
                let named = named(request.job.as_ref());
                let outcome = self
                    .owned(request.job.as_ref())
                    .and_then(|_| jobs.supply_reader_partition(request));
                (named, outcome)
            }
            job_request::Body::ReaderCompletion(request) => {
                self.authorize(request.context.as_ref()).await?;
                let named = named(request.job.as_ref());
                let outcome = self
                    .owned(request.job.as_ref())
                    .and_then(|_| jobs.supply_reader_completion(request));
                (named, outcome)
            }
            job_request::Body::Credentials(request) => {
                self.authorize(request.context.as_ref()).await?;
                let named = named(request.job.as_ref());
                let outcome = self
                    .owned(request.job.as_ref())
                    .and_then(|_| jobs.supply_credentials(request));
                (named, outcome)
            }
            job_request::Body::Cancel(request) => {
                self.authorize(request.context.as_ref()).await?;
                let named = named(request.job.as_ref());
                let outcome = self
                    .owned(request.job.as_ref())
                    .and_then(|_| jobs.cancel(request));
                (named, outcome)
            }
            job_request::Body::Acknowledge(reference) => {
                self.authorize(reference.context.as_ref()).await?;
                let named = named(reference.job.as_ref());
                let outcome = if reference.call_policy.is_none() {
                    Err(Status::invalid_argument("Call policy is required"))
                } else {
                    self.owned(reference.job.as_ref())
                        .and_then(|_| jobs.acknowledge_result(reference))
                };
                (named, outcome)
            }
            job_request::Body::Discard(reference) => {
                self.authorize(reference.context.as_ref()).await?;
                let named = named(reference.job.as_ref());
                let outcome = if reference.call_policy.is_none() {
                    Err(Status::invalid_argument("Call policy is required"))
                } else {
                    self.owned(reference.job.as_ref())
                        .and_then(|_| jobs.discard_result(reference))
                };
                (named, outcome)
            }
            job_request::Body::Release(job) => {
                let named = named(Some(&job));
                let outcome = self.owned(Some(&job)).and_then(|job_id| {
                    self.reported.remove(&job_id);
                    jobs.release_channel_jobs(vec![job_id])
                        .map(|()| ack(AckDisposition::Released, "job"))
                });
                (named, outcome)
            }
        };
        Ok(JobAck {
            request: request.request,
            job: job.map(|job_id| JobReference {
                job_id: Some(job_id),
            }),
            outcome: Some(match outcome {
                Ok(acknowledgement) => job_ack::Outcome::Accepted(acknowledgement),
                Err(status) => job_ack::Outcome::Rejected(RejectedJobRequest {
                    code: status.code() as i32,
                    message: status.message().to_owned(),
                }),
            }),
        })
    }

    /// Check a request's call context as every control call does; a wrong
    /// one fences the Worker and ends the channel.
    async fn authorize(&self, context: Option<&CallContext>) -> Result<(), End> {
        self.shared.require_call(context).await.map_err(End::Failed)
    }

    /// The id of the Job a request names, unless another channel submitted
    /// it. A Job that is gone, as a settled one soon is, is left to the
    /// runtime to answer.
    fn owned(&self, job: Option<&JobReference>) -> Result<String, Status> {
        let job_id = job
            .and_then(|job| job.job_id.as_deref())
            .ok_or_else(|| Status::invalid_argument("Job id is required"))?;
        if self.shared.jobs.channel_foreign(self.channel, job_id)? {
            Err(Status::not_found("Job is not on this channel"))
        } else {
            Ok(job_id.to_owned())
        }
    }

    async fn send_channel_event(&self, event: Result<ChannelEvent, Status>) -> Result<(), ()> {
        if let Some(control) = &self.raw_control {
            let scope = control.source();
            unsafe { self.events.send_source_native(event, &scope) }
                .await
                .map_err(|_| ())
        } else {
            self.events.send(event).await.map_err(|_| ())
        }
    }
    async fn send(&self, event: JobEvent) -> Result<(), End> {
        self.send_channel_event(Ok(ChannelEvent::Ordinary(event)))
            .await
            .map_err(|_| End::Closed)
    }
}

fn named(job: Option<&JobReference>) -> Option<String> {
    job.and_then(|job| job.job_id.clone())
}

fn ack(disposition: AckDisposition, revision: &str) -> ControlAck {
    ControlAck {
        disposition: disposition as i32,
        state_revision: Some(revision.to_owned()),
    }
}

/// Finished with no result left to settle: the Job's last snapshot. A
/// failed or canceled Query that kept partial Run Evidence finishes with an
/// available result (ADR-0181), so its claim, discard or expiry comes first.
fn settled(snapshot: &JobSnapshot) -> bool {
    matches!(
        JobState::try_from(snapshot.state),
        Ok(JobState::Succeeded | JobState::Failed | JobState::Canceled)
    ) && snapshot.result_disposition != ResultDisposition::Available as i32
}
