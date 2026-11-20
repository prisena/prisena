//! One-use admission of a range descriptor after Job readiness.

use prisena_format_plugin_contract::grpc_wire::SupplyRangeChannelRequest;
use prisena_format_plugin_contract::range_channel::valid_source_facts;

use super::*;
use crate::source_range::RangeReadError;

impl JobRuntime {
    /// Authenticate the Job channel before claiming a descriptor. The claim
    /// precedes ordering, ownership and supply admission checks.
    pub(crate) fn claim_range_descriptor(
        &self,
        request: &SupplyRangeChannelRequest,
    ) -> Result<OwnedFd, Status> {
        let ticket = request.descriptor_ticket.as_deref().unwrap_or_default();
        let descriptor = self.descriptors.claim(ticket);
        if descriptor
            .as_ref()
            .is_err_and(|error| *error == DescriptorClaimError::LaneFailed)
        {
            self.worker_shutdown.cancel();
        }
        if !valid_descriptor_ticket(ticket) {
            return Err(Status::invalid_argument(
                "Range Channel descriptor ticket is required",
            ));
        }
        descriptor
            .map_err(|_| Status::failed_precondition("Range Channel descriptor is unavailable"))
    }

    pub(crate) fn supply_range_channel(
        self: &Arc<Self>,
        request: SupplyRangeChannelRequest,
        descriptor: Result<OwnedFd, Status>,
    ) -> Result<ControlAck, Status> {
        let mut state = self.lock()?;
        let job_id = request
            .job
            .as_ref()
            .and_then(|job| job.job_id.clone())
            .ok_or_else(|| Status::invalid_argument("Job id is required"))?;
        let job = state
            .jobs
            .get_mut(&job_id)
            .ok_or_else(|| Status::not_found("unknown Job"))?;
        if job.range_supply_attempted || job.terminal() || job.owner_released {
            return Err(Status::failed_precondition(
                "Range Channel supply was already consumed",
            ));
        }
        let Some(source) = job
            .source
            .as_ref()
            .filter(|source| source.is_remote_range())
        else {
            return Err(Status::failed_precondition(
                "Job has no remote-range authority",
            ));
        };
        job.range_supply_attempted = true;
        let (outcome, launches) = match install(job, source, request, descriptor) {
            Ok(channel) => {
                job.range_channel = Some(channel);
                job.credential_request = None;
                job.supply_expires_at = None;
                job.state = JobState::Running;
                let launch = take_execution_locked(&mut state, &job_id)?;
                (
                    Ok(ack(AckDisposition::Installed, "range-supply")),
                    vec![launch],
                )
            }
            Err(failure) => {
                let (status, failure) = match failure {
                    SupplyError::Refused(status) => (
                        status,
                        AdapterFailure::new("sourceUnavailable", "range-supply"),
                    ),
                    SupplyError::Changed => (
                        Status::failed_precondition("Range Channel source Revision changed"),
                        AdapterFailure::new("sourceChanged", "revision"),
                    ),
                };
                self.finish_failure_locked(&mut state, &job_id, failure);
                (Err(status), self.select_launches_locked(&mut state)?)
            }
        };
        drop(state);
        self.spawn_launches(launches);
        self.state_changed.notify_waiters();
        outcome
    }
}

enum SupplyError {
    Refused(Status),
    Changed,
}

impl From<Status> for SupplyError {
    fn from(value: Status) -> Self {
        Self::Refused(value)
    }
}

fn install(
    job: &JobRecord,
    source: &AdapterSourceAuthority,
    request: SupplyRangeChannelRequest,
    descriptor: Result<OwnedFd, Status>,
) -> Result<RangeChannel, SupplyError> {
    let descriptor = descriptor?;
    if job
        .supply_expires_at
        .is_some_and(|deadline| Instant::now() >= deadline)
    {
        return Err(Status::deadline_exceeded("Range Channel supply wait expired").into());
    }
    let ready = job
        .credential_request
        .as_ref()
        .filter(|_| job.state == JobState::AwaitingCredentials)
        .ok_or_else(|| Status::failed_precondition("Job has not requested a Range Channel"))?;
    if request.job != ready.job
        || request.readiness_nonce != ready.readiness_nonce
        || request.source_reference != ready.source_reference
        || job.cancellation.is_cancelled()
        || source.authorize_live().is_err()
    {
        return Err(
            Status::failed_precondition("Range Channel readiness correlation mismatch").into(),
        );
    }
    let facts = request
        .source
        .filter(valid_source_facts)
        .ok_or_else(|| Status::invalid_argument("Range Channel source facts are invalid"))?;
    let length = facts
        .source_length
        .ok_or_else(|| Status::invalid_argument("Range Channel source length is required"))?;
    if source.range_facts().is_some_and(|retained| {
        retained.source_length != Some(length) || retained.source_revision != facts.source_revision
    }) {
        return Err(SupplyError::Changed);
    }
    let channel = RangeChannel::from_descriptor(
        descriptor,
        length,
        request.deadline_ns,
        job.cancellation.clone(),
    )
    .map_err(|_| Status::failed_precondition("Range Channel descriptor or deadline is invalid"))?;
    source.retain_range_facts(facts);
    Ok(channel)
}

pub(super) fn range_completion_failure(job: &JobRecord) -> Option<AdapterFailure> {
    let (code, subject) = match job.range_channel.as_ref()?.completion_error()? {
        RangeReadError::Canceled => return None,
        RangeReadError::Deadline => ("readDeadlineExceeded", "source"),
        RangeReadError::Protocol => ("sourceProtocolError", "range-channel"),
        _ => ("sourceUnavailable", "range-channel"),
    };
    Some(AdapterFailure::new(code, subject))
}
