//! Native controls consume the actual paid decoded request, or the source's
//! already-paid complete known-ended body receipt. No ordinary Status handler,
//! BTree Session owner, cleanup spawn, new queue or replacement original.
use super::*;
use crate::{
    NativeHdfsSessionReleaseError, NativeJobAckOutcome, NativeJobEventAck, NativeJobEventError,
    NativeJobEventOriginal,
};
use prisena_format_plugin_contract::{
    grpc_wire::{JobRequest, job_request, policy_value},
    native_job_request_decode::DecodedRequest,
};
use std::{future::poll_fn, mem::ManuallyDrop, task::Poll};

struct ControlInput {
    request: Option<JobRequest>,
    payment: ManuallyDrop<Option<crate::native_job_events::NativeRequestPayment>>,
}
impl Drop for ControlInput {
    fn drop(&mut self) {
        drop(self.request.take());
        drop(unsafe { ManuallyDrop::take(&mut self.payment) });
    }
}
/// Minted only after the actual native state transition below. Released means
/// the real Job/source/Session children drained; it is not whole-account zero,
/// EventSourceEnd, Task Cell lastref or a producer seal.
pub(crate) struct NativeControlReceipt {
    original: NativeJobEventOriginal,
    job: [u8; 24],
    len: u8,
    request: u64,
    outcome: NativeJobAckOutcome,
}
impl NativeControlReceipt {
    fn new(
        original: &NativeJobEventOriginal,
        id: &str,
        request: u64,
        outcome: NativeJobAckOutcome,
    ) -> Result<Self, NativeJobEventError> {
        if request == 0 || id.len() > 24 || !original.has_actual_job(id) {
            return Err(NativeJobEventError::Original);
        }
        let mut job = [0; 24];
        job[..id.len()].copy_from_slice(id.as_bytes());
        Ok(Self {
            original: original.clone(),
            job,
            len: id.len() as u8,
            request,
            outcome,
        })
    }
    pub(crate) fn authorizes(&self, actual: &NativeJobEventOriginal) -> bool {
        self.request != 0
            && actual.is_same_original(&self.original)
            && std::str::from_utf8(&self.job[..usize::from(self.len)])
                .is_ok_and(|id| actual.has_actual_job(id))
    }
    pub(crate) fn into_ack(self) -> Result<NativeJobEventAck, NativeJobEventError> {
        let original = self.original.clone();
        original.prepare_completed_control_ack(self)
    }
    pub(crate) fn into_source_parts(self) -> (u64, NativeJobAckOutcome) {
        (self.request, self.outcome)
    }
}
fn accepted(disposition: AckDisposition, revision: &'static str) -> NativeJobAckOutcome {
    NativeJobAckOutcome::Accepted {
        disposition: disposition as i32,
        revision,
    }
}
fn refused() -> NativeJobAckOutcome {
    NativeJobAckOutcome::Rejected {
        code: tonic::Code::FailedPrecondition as i32,
        message: "native Reader control refused",
    }
}
fn body_id(body: &job_request::Body) -> Option<&str> {
    match body {
        job_request::Body::Release(job) => job.job_id.as_deref(),
        job_request::Body::Cancel(value) => value.job.as_ref()?.job_id.as_deref(),
        job_request::Body::Acknowledge(value) | job_request::Body::Discard(value) => {
            value.job.as_ref()?.job_id.as_deref()
        }
        job_request::Body::ReaderPartition(value) => value.job.as_ref()?.job_id.as_deref(),
        job_request::Body::ReaderRange(value) => value.job.as_ref()?.job_id.as_deref(),
        job_request::Body::ReaderCompletion(value) => value.job.as_ref()?.job_id.as_deref(),
        _ => None,
    }
}
pub(super) fn fence_native_management(job: &mut JobRecord, cause: CancelCause) {
    job.owner_released = true;
    job.cancel_cause = Some(cause);
    job.cancel_native_owner();
    if let Some(source) = &job.source {
        if cause == CancelCause::Revoked {
            source.install_revocation();
        }
        source.release();
    }
    if let Some(reader) = &job.reader
        && let Some(gate) = &reader.gate
    {
        gate.burn();
    }
    if !job.terminal() {
        job.state = JobState::Canceling;
    }
    if let Some(record) = job.native_execution.as_mut() {
        record.drain_deadline.get_or_insert(
            Instant::now() + Duration::from_secs(job.policy.values.cancel_drain_seconds),
        );
    }
}
pub(super) fn native_owner_matches(job: &JobRecord, owner: &OwnerKey) -> bool {
    if job.native_store_event_original().is_none() || job.owner_key.window_id != owner.window_id {
        return false;
    }
    match owner.kind {
        OwnerKind::Process => true,
        OwnerKind::Session => {
            job.result
                .as_ref()
                .and_then(|result| result.published_session_id.as_deref())
                .is_some_and(|actual| {
                    actual == owner.owner_id
                        && job
                            .native_store_original()
                            .is_some_and(|original| original.matches_actual_session_id(actual))
                        && job.native_execution.as_ref().is_some_and(|native| {
                            native.session_claimed && !native.session_destroyed
                        })
                })
        }
        _ => job.owner_key == *owner,
    }
}
pub(super) fn native_release_settled(job: &JobRecord) -> bool {
    job.owner_released
        && job.terminal()
        && !job.terminal_reserved
        && matches!(
            job.result_disposition,
            ResultDisposition::Discarded | ResultDisposition::Expired
        )
        && job
            .result
            .as_ref()
            .is_none_or(|result| result.transfers == 0 && result.orphan_session_released)
}
impl JobRuntime {
    /// Borrowed existing-record scan only. Expiry and management release share
    /// the SAME actual raw role/joins/SDK consuming receipt as explicit Release.
    pub(super) fn drive_native_owned_releases(
        self: &Arc<Self>,
        channel: u64,
    ) -> Result<(), NativeJobEventError> {
        {
            let mut state = self
                .state
                .lock()
                .map_err(|_| NativeJobEventError::Invariant)?;
            let now = Instant::now();
            for job in state.jobs.values_mut() {
                if job.channel != channel || job.native_store_event_original().is_none() {
                    continue;
                }
                let expired = job.result_disposition == ResultDisposition::Available
                    && job.result.as_ref().is_some_and(|result| {
                        now >= result.expires_at
                            && if result.transfers > 0 {
                                result
                                    .transfer_allowance_deadline
                                    .is_some_and(|deadline| now >= deadline)
                            } else {
                                result
                                    .receipt_deadline
                                    .is_none_or(|deadline| now >= deadline)
                            }
                    });
                if expired {
                    job.result_disposition = ResultDisposition::Expired;
                    fence_native_management(job, CancelCause::Released);
                }
            }
        }
        // One stack cursor through the SAME sorted record projection; a slow
        // paid alias never prevents another released Job's cancellation/drain.
        let mut after = [0u8; 24];
        let mut after_len = 0;
        loop {
            let next = {
                let state = self
                    .state
                    .lock()
                    .map_err(|_| NativeJobEventError::Invariant)?;
                state
                    .jobs
                    .values()
                    .find(|job| {
                        job.channel == channel
                            && job.native_store_event_original().is_some()
                            && job.owner_released
                            && !native_release_settled(job)
                            && job.id.as_bytes() > &after[..after_len]
                    })
                    .map(|job| {
                        let mut id = [0u8; 24];
                        let len = job.id.len();
                        if len <= id.len() {
                            id[..len].copy_from_slice(job.id.as_bytes());
                        }
                        (
                            id,
                            len,
                            job.native_store_event_original()
                                .expect("native scan")
                                .clone(),
                        )
                    })
            };
            let Some((id, len, original)) = next else {
                return Ok(());
            };
            if len > id.len() {
                return Err(NativeJobEventError::Invariant);
            }
            let id_str =
                std::str::from_utf8(&id[..len]).map_err(|_| NativeJobEventError::Invariant)?;
            self.cancel_native_retained_for_job(id_str)?;
            self.retire_native_unlaunched(id_str)?;
            let _actually_released = self.try_native_release(channel, id_str, &original)?;
            after = id;
            after_len = len;
        }
    }
    pub(crate) async fn native_raw_owned_ack(
        self: &Arc<Self>,
        channel: u64,
        decoded: DecodedRequest<crate::native_job_events::NativeRequestPayment>,
        original: &NativeJobEventOriginal,
    ) -> Result<NativeJobEventAck, NativeJobEventError> {
        if matches!(
            decoded.request().body.as_ref(),
            Some(job_request::Body::Submit(_))
        ) {
            let request = decoded.request().request;
            let outcome = self.native_raw_admission_outcome(channel, decoded, original);
            return original.prepare_ack(request, outcome);
        }
        // Exact current-source working is prepaid before ControlInput or its
        // eventual receipt exists. Cancellation below cannot remint this fee.
        let _control_working = original.reserve_request_input(
            native_control_source_working_layout().map_err(|_| NativeJobEventError::Capacity)?,
            0,
        )?;
        // SAME original invoice stays after the actual DTO's last owned field.
        let (request, payment) = unsafe { decoded.into_source_parts() };
        let input = ControlInput {
            request: Some(request),
            payment: ManuallyDrop::new(Some(payment)),
        };
        if !input
            .payment
            .as_ref()
            .is_some_and(|payment| payment.belongs_to(original))
        {
            return Err(NativeJobEventError::Original);
        }
        let request = input
            .request
            .as_ref()
            .ok_or(NativeJobEventError::Original)?;
        let body = request.body.as_ref().ok_or(NativeJobEventError::Original)?;
        let id = body_id(body).ok_or(NativeJobEventError::Original)?;
        self.validate_native_control(channel, id, original)?;
        let outcome = match body {
            job_request::Body::Release(_) => {
                self.begin_native_release(channel, id, original)?;
                self.await_native_release(channel, id, original).await?;
                accepted(AckDisposition::Released, "job")
            }
            job_request::Body::Cancel(value) => self.native_cancel(channel, id, value, original)?,
            job_request::Body::ReaderPartition(value) => {
                self.native_partition(channel, id, value, original)?
            }
            job_request::Body::ReaderRange(value) => {
                self.native_range(channel, id, value, original)?
            }
            job_request::Body::ReaderCompletion(value) => {
                self.native_completion(channel, id, value, original)?
            }
            job_request::Body::Acknowledge(reference) => {
                self.native_result_ack(channel, id, reference, original)?
            }
            job_request::Body::Discard(reference) => {
                self.validate_native_result_control(channel, id, reference, original)?;
                self.begin_native_release(channel, id, original)?;
                self.await_native_release(channel, id, original).await?;
                accepted(AckDisposition::Discarded, "result")
            }
            _ => refused(),
        };
        NativeControlReceipt::new(original, id, request.request, outcome)?.into_ack()
    }
    fn validate_native_control(
        &self,
        channel: u64,
        id: &str,
        original: &NativeJobEventOriginal,
    ) -> Result<(), NativeJobEventError> {
        let state = self
            .state
            .lock()
            .map_err(|_| NativeJobEventError::Invariant)?;
        let job = state.jobs.get(id).ok_or(NativeJobEventError::Original)?;
        if channel == 0
            || job.channel != channel
            || !job.channel_open
            || !job
                .native_store_event_original()
                .is_some_and(|actual| actual.is_same_original(original))
            || !original.has_actual_job(id)
        {
            return Err(NativeJobEventError::Original);
        }
        Ok(())
    }
    fn native_cancel(
        &self,
        channel: u64,
        id: &str,
        request: &CancelJobRequest,
        original: &NativeJobEventOriginal,
    ) -> Result<NativeJobAckOutcome, NativeJobEventError> {
        if request.context.as_ref() != Some(&self.context)
            || !request
                .cancellation_nonce
                .as_deref()
                .is_some_and(|nonce| valid_wire_id(nonce, 128))
        {
            return Ok(refused());
        }
        self.validate_native_control(channel, id, original)?;
        let mut state = self
            .state
            .lock()
            .map_err(|_| NativeJobEventError::Invariant)?;
        let job = state
            .jobs
            .get_mut(id)
            .ok_or(NativeJobEventError::Original)?;
        if job.terminal() {
            return Ok(accepted(AckDisposition::AlreadyApplied, "terminal"));
        }
        if !job.declaration.cancellable {
            return Ok(refused());
        }
        job.cancel_native_owner();
        job.cancel_cause = Some(CancelCause::Requested);
        if let Some(reader) = &job.reader
            && let Some(gate) = &reader.gate
        {
            gate.burn();
        }
        job.state = JobState::Canceling;
        if let Some(record) = job.native_execution.as_mut() {
            record.drain_deadline.get_or_insert(
                Instant::now() + Duration::from_secs(job.policy.values.cancel_drain_seconds),
            );
        }
        drop(state);
        // Cancel keeps the Job owner. Retained Sessions are fenced by Release.
        self.retire_native_unlaunched(id)?;
        self.state_changed.notify_waiters();
        Ok(accepted(AckDisposition::Fenced, "job"))
    }
    fn native_partition(
        &self,
        channel: u64,
        id: &str,
        request: &SupplyReaderPartitionRequest,
        original: &NativeJobEventOriginal,
    ) -> Result<NativeJobAckOutcome, NativeJobEventError> {
        if request.context.as_ref() != Some(&self.context) {
            return Ok(refused());
        }
        self.validate_native_control(channel, id, original)?;
        let mut state = self
            .state
            .lock()
            .map_err(|_| NativeJobEventError::Invariant)?;
        let job = state
            .jobs
            .get_mut(id)
            .ok_or(NativeJobEventError::Original)?;
        if job.reader_range_attempted {
            return Ok(refused());
        }
        job.reader_range_attempted = true;
        let result = (|| {
            if job.terminal() || job.owner_released || job.cancellation.is_cancelled() {
                return Err(());
            }
            let source = job.source.as_ref().ok_or(())?;
            source.authorize_live().map_err(|_| ())?;
            let reader = job.reader.as_mut().ok_or(())?;
            let readiness = reader.readiness.as_ref().ok_or(())?;
            let nonce: [u8; 32] = request
                .readiness_nonce
                .as_slice()
                .try_into()
                .map_err(|_| ())?;
            if readiness.readiness_nonce != nonce {
                return Err(());
            }
            let grant =
                prisena_format_plugin_contract::reader_partition::FormatPartitionGrant::decode(
                    &request.partition_grant,
                    crate::source_range::monotonic_ns().map_err(|_| ())?,
                )
                .map_err(|_| ())?;
            let length = source.reader_content_length().map_err(|_| ())?;
            reader
                .execution
                .import_partition(grant, &nonce, length)
                .map_err(|_| ())?;
            reader
                .gate
                .as_ref()
                .ok_or(())?
                .install_partition(grant)
                .map_err(|_| ())?;
            Ok(())
        })();
        let reader = job.reader.as_ref().ok_or(NativeJobEventError::Original)?;
        let index = reader.retirement_group;
        let actor = reader
            .execution
            .take_prepared_retirement(
                prisena_format_plugin_contract::reader_retirement::Role::Format,
            )
            .map_err(|_| NativeJobEventError::Invariant)?;
        if result.is_err() {
            reader.execution.burn();
            if let Some(gate) = &reader.gate {
                gate.burn();
            }
        }
        if let Some(actor) = actor {
            let group = state.reader_retirements[index]
                .as_mut()
                .ok_or(NativeJobEventError::Invariant)?;
            if group.format.is_some() {
                return Err(NativeJobEventError::Invariant);
            }
            group.format = Some(actor);
            group.format_reserved = false;
        }
        drop(state);
        self.state_changed.notify_waiters();
        Ok(if result.is_ok() {
            accepted(AckDisposition::Installed, "reader-partition")
        } else {
            refused()
        })
    }
    fn native_range(
        &self,
        channel: u64,
        id: &str,
        request: &SupplyReaderRangeRequest,
        original: &NativeJobEventOriginal,
    ) -> Result<NativeJobAckOutcome, NativeJobEventError> {
        // Claim the actual already delivered right even when another request
        // field is malformed, then let its real owner close outside the lock.
        let ticket = request.descriptor_ticket.as_deref().unwrap_or("");
        let claimed = self.descriptors.claim_pending_only(ticket);
        if request.context.as_ref() != Some(&self.context) || !valid_descriptor_ticket(ticket) {
            drop(claimed);
            return Ok(refused());
        }
        let descriptor = claimed
            .map_err(|_| NativeJobEventError::Original)
            .and_then(|claimed| {
                crate::source_range::PendingDescriptorLease::decode_claimed(claimed, request)
                    .map_err(|_| NativeJobEventError::Original)
            });
        self.validate_native_control(channel, id, original)?;
        let mut state = self
            .state
            .lock()
            .map_err(|_| NativeJobEventError::Invariant)?;
        let job = state
            .jobs
            .get_mut(id)
            .ok_or(NativeJobEventError::Original)?;
        let result = (|| {
            let reader = job.reader.as_ref().ok_or(())?;
            if !job.reader_range_attempted
                || job.terminal()
                || job.owner_released
                || job.cancellation.is_cancelled()
            {
                return Err(());
            }
            let partition = reader
                .gate
                .as_ref()
                .ok_or(())?
                .partition()
                .map_err(|_| ())?;
            let readiness = reader.readiness.as_ref().ok_or(())?;
            if request.readiness_nonce != readiness.readiness_nonce {
                return Err(());
            }
            let descriptor = descriptor.map_err(|_| ())?;
            descriptor
                .verify_actual_job(
                    &job.id,
                    &job.process_epoch,
                    job.source_reference.as_deref().ok_or(())?,
                )
                .map_err(|_| ())?;
            descriptor
                .verify_source(&partition.source)
                .map_err(|_| ())?;
            job.source
                .as_ref()
                .ok_or(())?
                .authorize_live()
                .map_err(|_| ())?;
            reader.execution.descriptor_ready().map_err(|_| ())?;
            Ok((reader.gate.as_ref().ok_or(())?.clone(), descriptor))
        })();
        job.reader_range_attempted = true;
        if result.is_err()
            && let Some(reader) = &job.reader
        {
            reader.execution.burn();
            if let Some(gate) = &reader.gate {
                gate.burn();
            }
        }
        drop(state);
        let installed = match result {
            Ok((gate, descriptor)) => gate.install_descriptor(descriptor).is_ok(),
            Err(()) => false,
        };
        if !installed {
            let state = self
                .state
                .lock()
                .map_err(|_| NativeJobEventError::Invariant)?;
            if let Some(reader) = state.jobs.get(id).and_then(|job| job.reader.as_ref()) {
                reader.execution.burn();
                if let Some(gate) = &reader.gate {
                    gate.burn();
                }
            }
        }
        self.state_changed.notify_waiters();
        Ok(if installed {
            accepted(AckDisposition::Installed, "reader-range")
        } else {
            refused()
        })
    }
    fn native_completion(
        &self,
        channel: u64,
        id: &str,
        request: &SupplyReaderCompletionRequest,
        original: &NativeJobEventOriginal,
    ) -> Result<NativeJobAckOutcome, NativeJobEventError> {
        if request.context.as_ref() != Some(&self.context) {
            return Ok(refused());
        }
        self.validate_native_control(channel, id, original)?;
        let state = self
            .state
            .lock()
            .map_err(|_| NativeJobEventError::Invariant)?;
        let job = state.jobs.get(id).ok_or(NativeJobEventError::Original)?;
        if job.terminal() || job.owner_released || job.cancellation.is_cancelled() {
            return Ok(refused());
        }
        let Some(source) = job.source.as_ref() else {
            return Ok(refused());
        };
        if source.authorize_live().is_err() {
            return Ok(refused());
        }
        let reader = job.reader.as_ref().ok_or(NativeJobEventError::Original)?;
        let gate = reader.gate.as_ref().ok_or(NativeJobEventError::Original)?;
        Ok(
            if gate
                .install_completion(&reader.execution.handle(), &request.completion_receipt)
                .is_ok()
            {
                accepted(AckDisposition::Installed, "reader-completion")
            } else {
                refused()
            },
        )
    }
    fn validate_native_result_control(
        &self,
        channel: u64,
        id: &str,
        reference: &ResultReference,
        original: &NativeJobEventOriginal,
    ) -> Result<(), NativeJobEventError> {
        self.validate_native_control(channel, id, original)?;
        if reference.context.as_ref() != Some(&self.context)
            || reference.evidence_segment.is_some()
            || reference.query_run_envelope_json.is_some()
            || reference.generation_result_envelope_json.is_some()
        {
            return Err(NativeJobEventError::Original);
        }
        let state = self
            .state
            .lock()
            .map_err(|_| NativeJobEventError::Invariant)?;
        if let Some(policy) = &reference.call_policy {
            if policy.policy_schema_sha256.as_deref() != Some(native_policy::SCHEMA_SHA256)
                || native_policy::canonical_revision(
                    policy
                        .settings_revision
                        .as_deref()
                        .ok_or(NativeJobEventError::Original)?,
                )
                .map_err(|_| NativeJobEventError::Original)?
                    > state.admission_revision
                || policy.values.len() != 2
            {
                return Err(NativeJobEventError::Original);
            }
            let mut values = [None; 2];
            for value in &policy.values {
                let index = match value.key.as_deref() {
                    Some("controlTimeoutSeconds") => 0,
                    Some("transferTimeoutSeconds") => 1,
                    _ => return Err(NativeJobEventError::Original),
                };
                if values[index].is_some() {
                    return Err(NativeJobEventError::Original);
                }
                values[index] = match value.value {
                    Some(policy_value::Value::UnsignedInteger(value)) => Some(value),
                    _ => return Err(NativeJobEventError::Original),
                };
            }
            let policy = WorkerCallPolicyV1 {
                control_timeout_seconds: values[0].ok_or(NativeJobEventError::Original)?,
                transfer_timeout_seconds: values[1].ok_or(NativeJobEventError::Original)?,
            };
            if !(1..=prisena_format_plugin_contract::MAX_CONTROL_TIMEOUT_SECONDS)
                .contains(&policy.control_timeout_seconds)
                || !(1..=prisena_format_plugin_contract::MAX_TRANSFER_TIMEOUT_SECONDS)
                    .contains(&policy.transfer_timeout_seconds)
            {
                return Err(NativeJobEventError::Original);
            }
        }
        let job = state.jobs.get(id).ok_or(NativeJobEventError::Original)?;
        let result = job.result.as_ref().ok_or(NativeJobEventError::Original)?;
        if !result_reference_matches(result, reference)
            || !job
                .native_execution
                .as_ref()
                .is_some_and(|record| record.truly_joined())
        {
            return Err(NativeJobEventError::Original);
        }
        Ok(())
    }
    fn native_result_ack(
        &self,
        channel: u64,
        id: &str,
        reference: &ResultReference,
        original: &NativeJobEventOriginal,
    ) -> Result<NativeJobAckOutcome, NativeJobEventError> {
        self.validate_native_result_control(channel, id, reference, original)?;
        let mut state = self
            .state
            .lock()
            .map_err(|_| NativeJobEventError::Invariant)?;
        let job = state
            .jobs
            .get_mut(id)
            .ok_or(NativeJobEventError::Original)?;
        let disposition = match job.result_disposition {
            ResultDisposition::Available => {
                if job.owner_released {
                    return Ok(refused());
                }
                job.result_disposition = ResultDisposition::Claimed;
                job.native_execution
                    .as_mut()
                    .ok_or(NativeJobEventError::Original)?
                    .session_claimed = true;
                AckDisposition::Claimed
            }
            ResultDisposition::Claimed => AckDisposition::AlreadyApplied,
            _ => AckDisposition::Unavailable,
        };
        // Claim frees only this result's byte alias, and never the published
        // Session or the original execution/Task/Event invoice.
        let (released, bytes) = if job
            .result
            .as_ref()
            .is_some_and(|result| result.transfers == 0)
        {
            let bytes = job.result.as_mut().and_then(|result| result.bytes.take());
            (std::mem::take(&mut job.result_reservation), bytes)
        } else {
            (0, None)
        };
        state.result_reserved_bytes = state
            .result_reserved_bytes
            .checked_sub(released)
            .ok_or(NativeJobEventError::Invariant)?;
        let job = state
            .jobs
            .get_mut(id)
            .ok_or(NativeJobEventError::Original)?;
        if job.terminal_reserved {
            job.terminal_reserved = false;
            state.terminal_reservations = state
                .terminal_reservations
                .checked_sub(1)
                .ok_or(NativeJobEventError::Invariant)?;
        }
        drop(state);
        drop(bytes);
        self.state_changed.notify_waiters();
        Ok(accepted(disposition, "result"))
    }
    fn begin_native_release(
        &self,
        channel: u64,
        id: &str,
        original: &NativeJobEventOriginal,
    ) -> Result<(), NativeJobEventError> {
        self.validate_native_control(channel, id, original)?;
        let mut state = self
            .state
            .lock()
            .map_err(|_| NativeJobEventError::Invariant)?;
        let job = state
            .jobs
            .get_mut(id)
            .ok_or(NativeJobEventError::Original)?;
        job.owner_released = true;
        job.cancel_cause = Some(CancelCause::Released);
        job.cancel_native_owner();
        if let Some(source) = &job.source {
            source.release();
        }
        if let Some(reader) = &job.reader
            && let Some(gate) = &reader.gate
        {
            gate.burn();
        }
        if !job.terminal() {
            job.state = JobState::Canceling;
        }
        if let Some(record) = job.native_execution.as_mut() {
            record.drain_deadline.get_or_insert(
                Instant::now() + Duration::from_secs(job.policy.values.cancel_drain_seconds),
            );
        }
        drop(state);
        self.cancel_native_retained_for_job(id)?;
        self.retire_native_unlaunched(id)?;
        self.state_changed.notify_waiters();
        Ok(())
    }
    fn retire_native_unlaunched(&self, id: &str) -> Result<(), NativeJobEventError> {
        let controls = {
            let mut state = self
                .state
                .lock()
                .map_err(|_| NativeJobEventError::Invariant)?;
            let job = state
                .jobs
                .get_mut(id)
                .ok_or(NativeJobEventError::Original)?;
            if job.native_execution.is_some() {
                return Ok(());
            }
            let reader = job.reader.as_mut().ok_or(NativeJobEventError::Original)?;
            if reader.plan.is_none() {
                return Ok(());
            }
            reader
                .execution
                .begin_unlaunched_retirement()
                .map_err(|_| NativeJobEventError::Invariant)?;
            job.reader_range_attempted = true;
            if let Some(gate) = &reader.gate {
                gate.burn();
            }
            let controls = (
                reader.plan.take(),
                reader.gate.take(),
                reader.readiness_payment.take(),
                job.private_request.take(),
            );
            let parameters = std::mem::take(&mut job.parameter_bytes);
            state.queued_parameter_bytes = state
                .queued_parameter_bytes
                .checked_sub(parameters)
                .ok_or(NativeJobEventError::Invariant)?;
            controls
        };
        // Actual metadata FD, gate backend, private DTO bytes and their source
        // invoices physically disappear before NeverRegistered retirement.
        drop(controls.0);
        drop(controls.1);
        drop(controls.2);
        drop(controls.3);
        let mut state = self
            .state
            .lock()
            .map_err(|_| NativeJobEventError::Invariant)?;
        let job = state
            .jobs
            .get_mut(id)
            .ok_or(NativeJobEventError::Original)?;
        job.reader
            .as_ref()
            .ok_or(NativeJobEventError::Original)?
            .execution
            .finish_unlaunched_retirement()
            .map_err(|_| NativeJobEventError::Invariant)?;
        job.state = JobState::Canceled;
        job.terminal_at = Some(Instant::now());
        let reserved = std::mem::take(&mut job.result_reservation);
        state.result_reserved_bytes = state
            .result_reserved_bytes
            .checked_sub(reserved)
            .ok_or(NativeJobEventError::Invariant)?;
        Ok(())
    }
    fn try_native_release(
        &self,
        channel: u64,
        id: &str,
        original: &NativeJobEventOriginal,
    ) -> Result<bool, NativeJobEventError> {
        self.validate_native_control(channel, id, original)?;
        let (source, bytes, evidence, session, execution) = {
            let mut state = self
                .state
                .lock()
                .map_err(|_| NativeJobEventError::Invariant)?;
            let job = state
                .jobs
                .get_mut(id)
                .ok_or(NativeJobEventError::Original)?;
            if !job.owner_released {
                return Err(NativeJobEventError::Original);
            }
            let execution = job
                .native_store_original()
                .ok_or(NativeJobEventError::Original)?;
            let usage = execution.usage();
            if usage.fault {
                return Err(NativeJobEventError::Invariant);
            }
            let joined = job
                .native_execution
                .as_ref()
                .map_or(usage.never_started_retired, |record| record.truly_joined());
            if !job.terminal()
                || !joined
                || job
                    .result
                    .as_ref()
                    .is_some_and(|result| result.transfers != 0)
            {
                return Ok(false);
            }
            let mut session = [0u8; 128];
            let mut len = 0;
            let (bytes, evidence) = if let Some(result) = job.result.as_mut() {
                if !result.orphan_session_released
                    && let Some(id) = result.published_session_id.as_deref()
                {
                    if id.len() > session.len() {
                        return Err(NativeJobEventError::Invariant);
                    }
                    session[..id.len()].copy_from_slice(id.as_bytes());
                    len = id.len();
                }
                (result.bytes.take(), result.evidence.take())
            } else {
                (None, None)
            };
            let source = job.source.take();
            let reserved = std::mem::take(&mut job.result_reservation);
            state.result_reserved_bytes = state
                .result_reserved_bytes
                .checked_sub(reserved)
                .ok_or(NativeJobEventError::Invariant)?;
            (source, bytes, evidence, (session, len), execution)
        };
        // No Runtime/Store/account guard around source quiescence, physical FD
        // and result destruction or the SDK's consuming Session unlink.
        if let Some(source) = &source {
            source.release();
        }
        drop(source);
        drop(bytes);
        drop(evidence);
        if session.1 != 0 {
            let session = std::str::from_utf8(&session.0[..session.1])
                .map_err(|_| NativeJobEventError::Invariant)?;
            match self.adapter.release_hdfs_session(session, &execution) {
                Ok(()) => {
                    let mut state = self
                        .state
                        .lock()
                        .map_err(|_| NativeJobEventError::Invariant)?;
                    let job = state
                        .jobs
                        .get_mut(id)
                        .ok_or(NativeJobEventError::Original)?;
                    if let Some(result) = job.result.as_mut() {
                        result.orphan_session_released = true;
                    }
                    if let Some(record) = job.native_execution.as_mut() {
                        record.session_destroyed = true;
                        record.session_claimed = false;
                    }
                }
                Err(NativeHdfsSessionReleaseError::Busy) => return Ok(false),
                Err(_) => {
                    execution.poison_account();
                    self.worker_shutdown.cancel();
                    return Err(NativeJobEventError::Invariant);
                }
            }
        }
        // Explicit Discard/Release is awaited on the raw channel's own
        // driver. Advance this Job's keeper here while that driver is waiting.
        execution
            .reap_values_for_release()
            .map_err(|_| NativeJobEventError::Invariant)?;
        if !execution
            .release_payload_retired()
            .map_err(|_| NativeJobEventError::Invariant)?
        {
            return Ok(false);
        }
        let mut state = self
            .state
            .lock()
            .map_err(|_| NativeJobEventError::Invariant)?;
        let job = state
            .jobs
            .get_mut(id)
            .ok_or(NativeJobEventError::Original)?;
        if let Some(result) = job.result.as_mut() {
            result.orphan_session_released = true;
        }
        if let Some(record) = job.native_execution.as_mut() {
            record.session_destroyed = true;
            record.session_claimed = false;
            record.drain_deadline = None;
        }
        if job.result_disposition != ResultDisposition::Expired {
            job.result_disposition = ResultDisposition::Discarded;
        }
        if job.terminal_reserved {
            job.terminal_reserved = false;
            state.terminal_reservations = state
                .terminal_reservations
                .checked_sub(1)
                .ok_or(NativeJobEventError::Invariant)?;
        }
        Ok(true)
    }
    pub(crate) async fn native_known_ended_ack(
        self: &Arc<Self>,
        channel: u64,
        receipt: request_registration::CompletedDiscard,
    ) -> Result<NativeJobEventAck, NativeJobEventError> {
        if !receipt.is_release() {
            return receipt.into_ack();
        }
        let original = receipt.original().clone();
        let id = receipt.job();
        self.begin_native_release(channel, id, &original)?;
        self.await_native_release(channel, id, &original).await?;
        NativeControlReceipt::new(
            &original,
            id,
            receipt.request(),
            accepted(AckDisposition::Released, "job"),
        )?
        .into_ack()
    }
    async fn await_native_release(
        self: &Arc<Self>,
        channel: u64,
        id: &str,
        original: &NativeJobEventOriginal,
    ) -> Result<(), NativeJobEventError> {
        let drain = {
            let state = self
                .state
                .lock()
                .map_err(|_| NativeJobEventError::Invariant)?;
            Duration::from_secs(
                state
                    .jobs
                    .get(id)
                    .ok_or(NativeJobEventError::Original)?
                    .policy
                    .values
                    .cancel_drain_seconds,
            )
        };
        let deadline = tokio::time::Instant::now() + drain;
        match wait_native_release(
            deadline,
            &self.state_changed,
            |cx| {
                self.poll_native_executions(channel, cx)?;
                self.try_native_release(channel, id, original)
            },
            || self.native_release_work_quiescent(id),
        )
        .await
        {
            Ok(()) => Ok(()),
            Err(ReleaseWaitError::State(error)) => Err(error),
            Err(ReleaseWaitError::ActiveSourceDeadline) => {
                original.mark_original_fault();
                self.worker_shutdown.cancel();
                Err(NativeJobEventError::Invariant)
            }
        }
    }

    fn native_release_work_quiescent(&self, id: &str) -> Result<bool, NativeJobEventError> {
        let open = {
            let state = self
                .state
                .lock()
                .map_err(|_| NativeJobEventError::Invariant)?;
            let job = state.jobs.get(id).ok_or(NativeJobEventError::Original)?;
            let original = job
                .native_store_original()
                .ok_or(NativeJobEventError::Original)?;
            let usage = original.usage();
            if usage.fault {
                return Err(NativeJobEventError::Invariant);
            }
            job.native_execution
                .as_ref()
                .map_or(usage.never_started_retired, |record| {
                    record.work_quiescent()
                })
        };
        Ok(open && self.native_retained_work_quiescent_for_job(id)?)
    }

    pub(crate) async fn drain_native_channel(
        self: &Arc<Self>,
        channel: u64,
    ) -> Result<(), NativeJobEventError> {
        loop {
            let next = {
                let state = self
                    .state
                    .lock()
                    .map_err(|_| NativeJobEventError::Invariant)?;
                let next = state.jobs.values().find(|job| {
                    job.channel == channel
                        && job.native_store_event_original().is_some()
                        && !native_release_settled(job)
                });
                next.map(|job| {
                    let mut id = [0u8; 24];
                    let len = job.id.len();
                    if len <= id.len() {
                        id[..len].copy_from_slice(job.id.as_bytes());
                    }
                    (
                        id,
                        len,
                        job.native_store_event_original()
                            .expect("native scan")
                            .clone(),
                    )
                })
            };
            let Some((id, len, original)) = next else {
                self.drain_native_retained_currents(channel).await?;
                return Ok(());
            };
            if len > id.len() {
                return Err(NativeJobEventError::Invariant);
            }
            let id = std::str::from_utf8(&id[..len]).map_err(|_| NativeJobEventError::Invariant)?;
            self.begin_native_release(channel, id, &original)?;
            self.await_native_release(channel, id, &original).await?;
        }
    }
}

/// Timer policy only; source/financial facts still come from the real fixed
/// caller above. This creates no task, Scope, queue, account or issuer.
#[derive(Debug)]
enum ReleaseWaitError {
    State(NativeJobEventError),
    ActiveSourceDeadline,
}
async fn wait_native_release(
    deadline: tokio::time::Instant,
    changed: &Notify,
    mut attempt: impl FnMut(&mut std::task::Context<'_>) -> Result<bool, NativeJobEventError>,
    mut quiescent: impl FnMut() -> Result<bool, NativeJobEventError>,
) -> Result<(), ReleaseWaitError> {
    loop {
        let notified = changed.notified();
        tokio::pin!(notified);
        let future = poll_fn(|cx| {
            let signaled = std::future::Future::poll(notified.as_mut(), cx).is_ready();
            match attempt(cx) {
                Ok(true) => Poll::Ready(Ok(true)),
                Ok(false) if signaled => Poll::Ready(Ok(false)),
                Ok(false) => Poll::Pending,
                Err(error) => Poll::Ready(Err(error)),
            }
        });
        if quiescent().map_err(ReleaseWaitError::State)? {
            if future.await.map_err(ReleaseWaitError::State)? {
                return Ok(());
            }
            continue;
        }
        match tokio::time::timeout_at(deadline, future).await {
            Ok(Ok(true)) => return Ok(()),
            Ok(Ok(false)) => continue,
            Ok(Err(error)) => return Err(ReleaseWaitError::State(error)),
            Err(_) => {
                // A simultaneous real Join ends the timed phase. A callback
                // return, terminal snapshot or elapsed timer does not do so.
                if quiescent().map_err(ReleaseWaitError::State)? {
                    continue;
                }
                return Err(ReleaseWaitError::ActiveSourceDeadline);
            }
        }
    }
}

pub(super) fn native_control_source_working_layout()
-> Result<std::alloc::Layout, crate::HdfsExecutionError> {
    std::alloc::Layout::new::<ControlInput>()
        .extend(std::alloc::Layout::new::<NativeControlReceipt>())
        .map(|p| p.0.pad_to_align())
        .map_err(|_| crate::HdfsExecutionError::Capacity)
}

#[cfg(test)]
mod release_wait_tests {
    use super::*;
    use std::{
        alloc::Layout,
        future::Future,
        sync::atomic::AtomicUsize,
        task::{Context, Wake, Waker},
    };
    struct LateValue {
        bytes: Box<[u8; 32]>,
        payment: crate::HdfsAllocationLoan,
    }
    struct LateOwner(Option<Arc<LateValue>>);
    impl Drop for LateOwner {
        fn drop(&mut self) {
            let Some(value) = self.0.take().and_then(Arc::into_inner) else {
                return;
            };
            // Actual Arc shell and bytes physically leave before original fee.
            drop(value.bytes);
            drop(value.payment);
        }
    }

    struct KeeperAlias(Option<LateOwner>);

    impl crate::OriginalValueRetirement for KeeperAlias {
        fn try_retire(&mut self) -> bool {
            let value = self.0.as_ref().and_then(|owner| owner.0.as_ref());
            if value.is_some_and(|value| Arc::strong_count(value) != 1) {
                return false;
            }
            drop(self.0.take());
            true
        }
    }

    #[test]
    fn native_release_waits_for_file_witness_but_keeps_the_original_for_its_receipt() {
        let fixture = crate::job::tests::ReaderJoinFixture::new();
        let (mut keeper, cancellation_control) = fixture.bind_component_record_a();
        let runtime = &fixture.runtime;
        let (original, witness) = {
            let mut state = runtime.state.lock().unwrap();
            let job = state.jobs.get_mut("job-a").unwrap();
            job.terminal_reserved = false;
            let reader = job.reader.as_ref().unwrap();
            let plan = reader.plan.as_ref().unwrap();
            reader
                .execution
                .prepare_retirements(1, &plan.info, &runtime.state_changed)
                .unwrap();
            let witness =
                crate::reader_job::WitnessBuffer::allocate(256, &fixture.handle_a).unwrap();
            (reader.native_events.as_ref().unwrap().clone(), witness)
        };
        runtime.begin_native_release(1, "job-a", &original).unwrap();
        {
            let wakes = Arc::new(Wakes(AtomicUsize::new(0)));
            let waker = Waker::from(wakes.clone());
            let mut cx = Context::from_waker(&waker);
            let mut release = std::pin::pin!(wait_native_release(
                tokio::time::Instant::now(),
                &runtime.state_changed,
                |_| runtime.try_native_release(1, "job-a", &original),
                || runtime.native_release_work_quiescent("job-a"),
            ));
            assert!(release.as_mut().poll(&mut cx).is_pending());
            drop(witness);
            assert!(
                matches!(release.as_mut().poll(&mut cx), Poll::Ready(Ok(()))),
                "file witness has retired and the original still owes the receipt"
            );
            assert!(
                wakes.0.load(Ordering::Acquire) > 0,
                "last witness drop wakes Release"
            );
        }

        assert!(fixture.handle_a.usage().witness_bytes > 0);
        assert!(native_release_settled(
            runtime.state.lock().unwrap().jobs.get("job-a").unwrap()
        ));
        let frame = NativeControlReceipt::new(
            &original,
            "job-a",
            8,
            accepted(AckDisposition::Released, "job"),
        )
        .unwrap()
        .into_ack()
        .unwrap()
        .into_encoded()
        .unwrap();
        drop(frame);
        original.seal_producer();
        fixture.remove_component_record_a();
        drop(original);
        drop(cancellation_control);
        assert!(keeper.try_retire());
        assert!(!fixture.handle_a.usage().fault);
    }

    #[test]
    fn channel_drain_skips_a_settled_expired_job() {
        let fixture = crate::job::tests::ReaderJoinFixture::new();
        let (mut keeper, cancellation_control) = fixture.bind_component_record_a();
        let runtime = &fixture.runtime;
        let original = {
            let mut state = runtime.state.lock().unwrap();
            let job = state.jobs.get_mut("job-a").unwrap();
            job.terminal_reserved = false;
            job.result_disposition = ResultDisposition::Expired;
            job.native_store_event_original().unwrap().clone()
        };
        runtime.begin_native_release(1, "job-a", &original).unwrap();
        assert!(runtime.try_native_release(1, "job-a", &original).unwrap());
        // A settled Job may stop reporting. If the close scan selects it again,
        // the genuine control path rejects that closed route instead of draining.
        {
            let mut state = runtime.state.lock().unwrap();
            let job = state.jobs.get_mut("job-a").unwrap();
            assert!(native_release_settled(job));
            assert_eq!(job.result_disposition, ResultDisposition::Expired);
            job.channel_open = false;
        }
        let executor = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        executor.block_on(runtime.drain_native_channel(1)).unwrap();

        fixture.remove_component_record_a();
        drop(original);
        drop(cancellation_control);
        assert!(keeper.try_retire());
        assert!(!fixture.handle_a.usage().fault);
    }

    #[test]
    fn an_explicit_release_advances_the_same_original_value_keeper() {
        use prisena_format_plugin_contract::reader_retirement::Role;

        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        runtime.block_on(async {
            let ((owner, handle, changed), actor, alias) = tokio::task::spawn_blocking(|| {
                let original = crate::hdfs_execution::tests::executing_with_changed(
                    &crate::hdfs_execution::tests::info(),
                );
                let payment = original
                    .1
                    .reserve_retained(Layout::new::<LateValue>())
                    .unwrap();
                let value = Arc::new(LateValue {
                    bytes: Box::new([7; 32]),
                    payment,
                });
                let alias = LateOwner(Some(value.clone()));
                let actor = original
                    .0
                    .take_prepared_retirement(Role::Format)
                    .unwrap()
                    .unwrap();
                original
                    .1
                    .retain_original_value(KeeperAlias(Some(LateOwner(Some(value)))))
                    .unwrap();
                (original, actor, alias)
            })
            .await
            .unwrap();
            owner.close_after_actual_join().unwrap();
            owner.producer_joined().unwrap();

            let deadline = tokio::time::Instant::now() - Duration::from_millis(1);
            let mut alias = Some(alias);
            let result = tokio::time::timeout(
                Duration::from_millis(100),
                wait_native_release(
                    deadline,
                    &changed,
                    |_| {
                        drop(alias.take());
                        handle
                            .reap_values_for_release()
                            .map_err(|_| NativeJobEventError::Invariant)?;
                        Ok(handle.usage().values_bytes == 0)
                    },
                    || Ok(handle.usage().producer_joined),
                ),
            )
            .await;
            let settled = matches!(result, Ok(Ok(())));
            // Always consume the real keeper, including on the red path.
            assert!(!actor.reap_value().unwrap());
            assert_eq!(handle.usage().values_bytes, 0);
            assert!(!handle.usage().fault);
            assert!(
                settled,
                "the explicit Release loop must advance its own value keeper"
            );
        });
    }

    struct CallbackResult {
        owner: crate::hdfs_execution::HdfsExecutionOwner,
        handle: crate::HdfsExecutionHandle,
        changed: Arc<Notify>,
        late: LateOwner,
    }
    struct Wakes(AtomicUsize);
    impl Wake for Wakes {
        fn wake(self: Arc<Self>) {
            self.0.fetch_add(1, Ordering::AcqRel);
        }
        fn wake_by_ref(self: &Arc<Self>) {
            self.0.fetch_add(1, Ordering::AcqRel);
        }
    }
    #[test]
    fn real_callback_join_then_paid_immutable_alias_crosses_deadline_and_last_drop_wakes_same_waiter_without_fault()
     {
        // Ordinary test runtime owns its bootstrap; this is real wait/loan/Join
        // behavior, never Source8/native task billing/application acceptance.
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        runtime.block_on(async {
            let CallbackResult {
                owner,
                handle,
                changed,
                late,
            } = tokio::task::spawn_blocking(|| {
                // Producer registers INSIDE this actual callback, not before
                // the real queue/Task. Every existing identity/partition check runs.
                let (owner, handle, changed) = crate::hdfs_execution::tests::executing_with_changed(
                    &crate::hdfs_execution::tests::info(),
                );
                let arc = Layout::new::<[usize; 2]>()
                    .extend(Layout::new::<LateValue>())
                    .unwrap()
                    .0
                    .pad_to_align();
                let paid = arc
                    .extend(Layout::new::<[u8; 32]>())
                    .unwrap()
                    .0
                    .pad_to_align();
                let payment = handle.reserve_retained(paid).unwrap();
                let late = LateOwner(Some(Arc::new(LateValue {
                    bytes: Box::new([5; 32]),
                    payment,
                })));
                CallbackResult {
                    owner,
                    handle,
                    changed,
                    late,
                }
            })
            .await
            .unwrap();
            // This marker is set ONLY after the actual callback Join above.
            owner.close_after_actual_join().unwrap();
            owner.producer_joined().unwrap();
            assert!(handle.usage().producer_joined);
            assert!(handle.usage().values_bytes > 0);
            assert_eq!(late.0.as_ref().unwrap().bytes[0], 5);
            let debt = handle.usage().values_bytes;
            let deadline = tokio::time::Instant::now() - Duration::from_millis(1);
            let mut waiting = std::pin::pin!(wait_native_release(
                deadline,
                &changed,
                |_| Ok(handle.usage().values_bytes == 0),
                || Ok(handle.usage().producer_joined)
            ));
            let wakes = Arc::new(Wakes(AtomicUsize::new(0)));
            let waker = Waker::from(wakes.clone());
            let mut cx = Context::from_waker(&waker);
            assert!(waiting.as_mut().poll(&mut cx).is_pending());
            tokio::time::sleep(Duration::from_millis(5)).await;
            assert!(
                waiting.as_mut().poll(&mut cx).is_pending(),
                "already joined paid immutable alias is not an active drain timeout"
            );
            assert_eq!(handle.usage().values_bytes, debt);
            assert!(!handle.usage().fault);
            drop(late);
            assert!(
                wakes.0.load(Ordering::Acquire) > 0,
                "real last original loan Drop wakes the SAME existing actor waiter"
            );
            waiting.await.unwrap();
            assert_eq!(handle.usage().values_bytes, 0);
            assert!(!handle.usage().fault);
            // Source control/end/account-zero remain separate from this domain.
        });
    }
}
