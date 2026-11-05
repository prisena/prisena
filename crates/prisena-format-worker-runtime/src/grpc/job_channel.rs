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

/// A connection has at most one open Job channel.
#[derive(Default)]
pub(super) struct JobChannelSlot {
    open: AtomicBool,
    opened: AtomicU64,
}

impl JobChannelSlot {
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
    events: mpsc::Sender<Result<JobEvent, Status>>,
) {
    let _vacate = Vacate(Arc::clone(&shared));
    let mut served = Channel {
        shared,
        channel,
        events,
        reported: BTreeMap::new(),
        last_request: 0,
        rejected: [None, None],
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

struct Channel {
    shared: Arc<SharedState>,
    channel: u64,
    events: mpsc::Sender<Result<JobEvent, Status>>,
    /// The channel's unsettled Jobs and the snapshot last sent of each.
    reported: BTreeMap<String, Option<JobSnapshot>>,
    last_request: u64,
    rejected: [Option<crate::job::RejectedRole>; 2],
}

impl Channel {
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
        let rejection_pending = self.reap_rejected()?;
        let retirement_pending = rejection_pending
            || self
                .shared
                .jobs
                .drive_retirements(self.channel)
                .map_err(End::Failed)?;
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
                self.shared.jobs.close_channel_job(&job_id);
            } else {
                self.reported.insert(job_id, Some(snapshot));
            }
        }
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

    async fn send(&self, event: JobEvent) -> Result<(), End> {
        self.events.send(Ok(event)).await.map_err(|_| End::Closed)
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
