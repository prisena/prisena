//! Actual ordinary management registration in the existing staged-input map.
//! No native grant/account/allowance is imported by these records or wire tags.
use super::*;
use prisena_format_plugin_contract::grpc_wire::{JobRequest, job_request};
use prisena_format_plugin_contract::native_job_request_prefix::{
    self as wire, OrdinaryRole, Prefix, Registration, Selector,
};
use std::sync::Weak;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum RequestAuthorityError {
    Identity,
    Absent,
    Replay,
    Closed,
    Invariant,
    Busy,
}
/// One actually consumed management record. Its original payload Vec, digest
/// and map reservation remain owned until decoding/validation finishes.
pub(crate) struct OrdinaryRequestAuthority {
    jobs: Weak<JobRuntime>,
    id: [u8; 96],
    id_len: u8,
    request: u64,
    sha: [u8; 32],
    channel: u64,
}
impl OrdinaryRequestAuthority {
    fn id(&self) -> &str {
        std::str::from_utf8(&self.id[..usize::from(self.id_len)])
            .expect("source-validated transfer ID")
    }
    /// Verify the actual owned message still describes the already selected
    /// ordinary role. It cannot import ReaderRange or replace this certificate
    /// with a field in the newly decoded body.
    pub(crate) fn matches_request(&self, request: &JobRequest) -> bool {
        let Some(jobs) = self.jobs.upgrade() else {
            return false;
        };
        let Ok(state) = jobs.state.lock() else {
            return false;
        };
        let Some(staged) = state.staged_inputs.get(self.id()) else {
            return false;
        };
        let StagedInputState::OrdinaryRequest {
            channel,
            bytes,
            reader_claimed: true,
            ..
        } = &staged.state
        else {
            return false;
        };
        let Ok(role) = Registration::decode(bytes) else {
            return false;
        };
        if *channel != self.channel
            || role.request != self.request
            || role.body_sha256 != self.sha
            || state.shutting_down
            || !jobs.ordinary_registration_allowed(&state, self.channel, &role)
        {
            return false;
        }
        if request.request != role.request {
            return false;
        }
        let Some(job_request::Body::Submit(submit)) = request.body.as_ref() else {
            return false;
        };
        if submit.context.as_ref() != Some(&jobs.context)
            || submit.operation_key.as_deref() != role.operation_key
            || submit.owner.as_ref().and_then(|o| o.window_id.as_deref()) != role.window
            || matches!(
                submit
                    .source_authority
                    .as_ref()
                    .and_then(|s| s.scope.as_ref()),
                Some(source_authority::Scope::ReaderRange(_))
            )
        {
            return false;
        }
        if submit
            .source_authority
            .as_ref()
            .is_some_and(|authority| authority.source_reference.as_deref() != role.source_reference)
            || submit
                .source_reference
                .as_deref()
                .is_some_and(|source| Some(source) != role.source_reference)
        {
            return false;
        }
        if matches!(
            role.role,
            OrdinaryRole::LocalDescriptor | OrdinaryRole::CapturedCopyDescriptor
        ) && submit.connection_revision.is_some()
        {
            return false;
        }
        match role.role {
            OrdinaryRole::LocalDescriptor => {
                matches!(submit.source_authority.as_ref().and_then(|a|a.scope.as_ref()),Some(source_authority::Scope::Local(local)) if local.descriptor_ticket.as_deref()==role.selector)
            }
            OrdinaryRole::CapturedCopyDescriptor => {
                matches!(submit.source_authority.as_ref().and_then(|a|a.scope.as_ref()),Some(source_authority::Scope::CapturedCopy(copy)) if copy.descriptor_ticket.as_deref()==role.selector)
            }
            OrdinaryRole::RemoteGrant => {
                matches!(submit.source_authority.as_ref().and_then(|a|a.scope.as_ref()),Some(source_authority::Scope::Remote(remote)) if remote.connection_revision.as_deref()==role.selector)
                    && submit
                        .connection_revision
                        .as_deref()
                        .is_none_or(|revision| Some(revision) == role.selector)
            }
            OrdinaryRole::ExistingSession => {
                submit.source_authority.is_none()
                    && submit
                        .session
                        .as_ref()
                        .and_then(|s| s.session_id.as_deref())
                        == role.selector
                    && submit.source_reference.as_deref() == role.source_reference
            }
            OrdinaryRole::SourceFree => {
                submit.source_authority.is_none()
                    && submit.source_reference.is_none()
                    && submit.session.is_none()
                    && submit
                        .output_authority
                        .as_ref()
                        .and_then(|output| output.descriptor_ticket.as_deref())
                        == role.selector
            }
            OrdinaryRole::ExistingJob => false, // direct KnownJob never waits on management
        }
    }
}
impl Drop for OrdinaryRequestAuthority {
    fn drop(&mut self) {
        let Some(jobs) = self.jobs.upgrade() else {
            return;
        };
        let staged = {
            let Ok(mut state) = jobs.state.lock() else {
                jobs.worker_shutdown.cancel();
                return;
            };
            let matched =
                state
                    .staged_inputs
                    .get(self.id())
                    .is_some_and(|staged| match &staged.state {
                        StagedInputState::OrdinaryRequest {
                            channel,
                            bytes,
                            reader_claimed: true,
                            ..
                        } => {
                            *channel == self.channel
                                && Registration::decode(bytes).is_ok_and(|role| {
                                    role.request == self.request && role.body_sha256 == self.sha
                                })
                        }
                        _ => false,
                    });
            if !matched {
                jobs.worker_shutdown.cancel();
                return;
            }
            state.staged_inputs.remove(self.id())
        };
        let Some(staged) = staged else {
            jobs.worker_shutdown.cancel();
            return;
        };
        let total = staged.total;
        drop(staged); // real SAME payload/digest freed OUTSIDE RuntimeState
        if let Ok(mut state) = jobs.state.lock() {
            state.queued_parameter_bytes = state.queued_parameter_bytes.saturating_sub(total);
        } else {
            jobs.worker_shutdown.cancel();
        }
        jobs.state_changed.notify_waiters();
    }
}
impl JobRuntime {
    pub(crate) fn context_connection_epoch(&self) -> u64 {
        self.context.connection_epoch
    }
    pub(crate) fn send_raw_job_event_prelude(
        &self,
        frame: &[u8; prisena_format_plugin_contract::native_job_event_prelude::FRAME_BYTES],
    ) -> std::io::Result<bool> {
        self.descriptors.send_native_reply(frame)
    }
    fn ordinary_registration_allowed(
        &self,
        state: &RuntimeState,
        channel: u64,
        registration: &Registration<'_>,
    ) -> bool {
        if channel == 0 || registration.connection_epoch != self.context.connection_epoch {
            return false;
        }
        if let Some(source) = registration.source_reference
            && (state.jobs.native_prejobs.contains_source_reference(source)
                || state.jobs.values().any(|job| {
                    job.reader.is_some() && job.source_reference.as_deref() == Some(source)
                })
                || state.session_owners.values().any(|session| {
                    session.source.is_reader_range() && session.source.source_reference() == source
                })
                || state.reader_retirements.iter().flatten().any(|group| {
                    group
                        .actor(prisena_format_plugin_contract::reader_retirement::Role::SourceRoot)
                        .is_some_and(|actor| actor.source_reference() == source)
                }))
        {
            return false;
        }
        let Some(operation) = registration
            .operation_key
            .and_then(|key| self.declarations.get(key))
        else {
            return false;
        };
        let declaration = &operation.declaration;
        match registration.role {
            OrdinaryRole::LocalDescriptor => {
                declaration.required_authority.iter().any(|a| {
                    matches!(
                        a,
                        OperationAuthorityKindV1::LocalFileRead
                            | OperationAuthorityKindV1::LocalDirectoryRead
                    )
                }) && registration
                    .selector
                    .is_some_and(|ticket| self.descriptors.has_pending_ordinary_ticket(ticket))
            }
            OrdinaryRole::CapturedCopyDescriptor => {
                declaration
                    .required_authority
                    .contains(&OperationAuthorityKindV1::CapturedCopyRead)
                    && registration
                        .selector
                        .is_some_and(|ticket| self.descriptors.has_pending_ordinary_ticket(ticket))
            }
            OrdinaryRole::RemoteGrant => declaration
                .required_authority
                .contains(&OperationAuthorityKindV1::RemoteRead),
            OrdinaryRole::ExistingSession => registration
                .selector
                .and_then(|id| state.session_owners.get(id))
                .is_some_and(|session| {
                    session.claimed
                        && !session.source.is_reader_range()
                        && registration.window == Some(session.window_id.as_str())
                        && registration
                            .source_reference
                            .is_none_or(|reference| reference == session.source.source_reference())
                }),
            OrdinaryRole::SourceFree => {
                !declaration.required_authority.iter().any(|a| {
                    matches!(
                        a,
                        OperationAuthorityKindV1::LocalFileRead
                            | OperationAuthorityKindV1::LocalDirectoryRead
                            | OperationAuthorityKindV1::CapturedCopyRead
                            | OperationAuthorityKindV1::RemoteRead
                            | OperationAuthorityKindV1::ReaderRangeRead
                    )
                }) && registration
                    .selector
                    .is_none_or(|ticket| self.descriptors.has_pending_ordinary_ticket(ticket))
            }
            OrdinaryRole::ExistingJob => false,
        }
    }
    pub(crate) fn commit_ordinary_request_registration(
        &self,
        channel: u64,
        reference: &TransferReference,
        bytes: Vec<u8>,
    ) -> Result<(), Status> {
        let role = Registration::decode(&bytes)
            .map_err(|_| Status::invalid_argument("ordinary request registration is invalid"))?;
        let transfer_id = required_id(&reference.transfer_id, "transfer id")?;
        // The ordinary management caller already authenticated require_call.
        // Freeze THIS actual channel, not a received ordinary/native label.
        let mut state = self.lock()?;
        if state.shutting_down || !self.ordinary_registration_allowed(&state, channel, &role) {
            return Err(Status::failed_precondition(
                "ordinary request source role is not registered",
            ));
        }
        let count = state
            .staged_inputs
            .values()
            .filter(|staged| matches!(staged.state, StagedInputState::OrdinaryRequest { .. }))
            .count();
        if count >= prisena_format_plugin_contract::grpc::MAX_PENDING_DESCRIPTORS {
            return Err(Status::resource_exhausted(
                "ordinary request registration slots are full",
            ));
        }
        if state
            .staged_inputs
            .values()
            .any(|staged| match &staged.state {
                StagedInputState::OrdinaryRequest {
                    channel: old,
                    bytes,
                    ..
                } if *old == channel => {
                    Registration::decode(bytes).is_ok_and(|old| old.request == role.request)
                }
                _ => false,
            })
        {
            return Err(Status::already_exists(
                "ordinary request sequence is already registered",
            ));
        }
        let ttl = state.policy.staged_input_ttl;
        let staged = state.staged_inputs.get_mut(transfer_id).ok_or_else(|| {
            Status::not_found("ordinary request management reservation is absent")
        })?;
        if !matches!(staged.state, StagedInputState::Receiving)
            || staged.total != wire::REGISTRATION_BYTES as u64
            || reference.encoded_bytes != staged.total
            || staged.digest != reference.object_sha256
            || <[u8; 32]>::from(sha2::Sha256::digest(&bytes)).as_slice() != staged.digest.as_slice()
        {
            return Err(Status::failed_precondition(
                "ordinary request management receipt changed",
            ));
        }
        staged.state = StagedInputState::OrdinaryRequest {
            channel,
            bytes,
            source_issued: false,
            reader_claimed: false,
        };
        staged.expires_at = Instant::now() + ttl;
        state.staged_transfer_active = state.staged_transfer_active.saturating_sub(1);
        drop(state);
        self.state_changed.notify_waiters();
        Ok(())
    }
    pub(crate) fn claim_ordinary_request_registration(
        self: &Arc<Self>,
        channel: u64,
        last_request: u64,
        prefix: &Prefix<'_>,
    ) -> Result<OrdinaryRequestAuthority, RequestAuthorityError> {
        if prefix.selector != Selector::OrdinaryRegistered
            || prefix.connection_epoch != self.context.connection_epoch
            || prefix.request <= last_request
        {
            return Err(RequestAuthorityError::Identity);
        }
        let id = prefix
            .registered_id
            .ok_or(RequestAuthorityError::Identity)?;
        let mut state = self
            .state
            .lock()
            .map_err(|_| RequestAuthorityError::Invariant)?;
        if state.shutting_down {
            return Err(RequestAuthorityError::Closed);
        }
        let staged = state
            .staged_inputs
            .get(id)
            .ok_or(RequestAuthorityError::Absent)?;
        let StagedInputState::OrdinaryRequest {
            channel: registered,
            bytes,
            reader_claimed,
            ..
        } = &staged.state
        else {
            return Err(RequestAuthorityError::Identity);
        };
        let registration =
            Registration::decode(bytes).map_err(|_| RequestAuthorityError::Invariant)?;
        if *registered != channel
            || *reader_claimed
            || staged.expires_at <= Instant::now()
            || !registration.matches_prefix(prefix)
            || !self.ordinary_registration_allowed(&state, channel, &registration)
        {
            return Err(RequestAuthorityError::Identity);
        }
        if id.len() > 96 {
            return Err(RequestAuthorityError::Identity);
        }
        let mut fixed_id = [0; 96];
        fixed_id[..id.len()].copy_from_slice(id.as_bytes());
        let staged = state
            .staged_inputs
            .get_mut(id)
            .ok_or(RequestAuthorityError::Absent)?;
        let StagedInputState::OrdinaryRequest { reader_claimed, .. } = &mut staged.state else {
            return Err(RequestAuthorityError::Invariant);
        };
        *reader_claimed = true;
        Ok(OrdinaryRequestAuthority {
            jobs: Arc::downgrade(self),
            id: fixed_id,
            id_len: id.len() as u8,
            request: prefix.request,
            sha: prefix.body_sha256,
            channel,
        })
    }
}

/// Actual classification from the SAME RuntimeState and channel. Native
/// ownership cannot be inferred from a wire Selector/KnownJob tag.
pub(crate) enum PreparedRawRequest {
    RegisteredOrdinary,
    Bound(bytes::native_funding::ScopeRef),
    KnownEnded,
}
pub(crate) enum RawRequestAuthority {
    Native(crate::NativeJobEventOriginal),
    OrdinaryRegistration(OrdinaryRequestAuthority),
    OrdinaryJob,
}
impl JobRuntime {
    /// The fixed source binding, rather than received stream/channel numbers,
    /// calls this after Router claims the actual sole RunJobs slot. One inline
    /// existing RuntimeState field replaces any extra per-stream registry.
    pub(crate) fn bind_raw_job_channel(
        &self,
        actual_origin: &tonic::transport::server::NativeConnectionOrigin,
        actual_stream_id: u32,
        actual_channel: u64,
    ) -> Result<(), RequestAuthorityError> {
        self.check_native_server_origin(tonic::transport::server::NativeServerLane::Control)
            .map_err(|_| RequestAuthorityError::Identity)?;
        let sink = self
            .state
            .lock()
            .map_err(|_| RequestAuthorityError::Invariant)?
            .native_origin_sink
            .as_ref()
            .and_then(std::sync::Weak::upgrade)
            .ok_or(RequestAuthorityError::Identity)?;
        sink.check_raw_job_origin(actual_origin)
            .map_err(|_| RequestAuthorityError::Identity)?;
        if actual_stream_id == 0 || actual_stream_id & 0x80000001 != 1 || actual_channel == 0 {
            return Err(RequestAuthorityError::Identity);
        }
        let mut state = self
            .state
            .lock()
            .map_err(|_| RequestAuthorityError::Invariant)?;
        if state.shutting_down || state.raw_job_channel.is_some() {
            return Err(RequestAuthorityError::Closed);
        }
        state.raw_job_channel = Some(RawJobChannelBinding {
            stream_id: actual_stream_id,
            channel: actual_channel,
            last_request: 0,
            completed_discard: None,
        });
        Ok(())
    }
    /// H2's literal source-owned stream and complete fixed request prefix enter
    /// here before any native payload constructor. Prefix is borrowed data only.
    #[cfg(test)]
    pub(crate) fn raw_header_fixture_registered_stream(&self, id: u32) -> bool {
        self.state.lock().is_ok_and(|state| {
            !state.shutting_down
                && state
                    .raw_job_channel
                    .as_ref()
                    .is_some_and(|raw| raw.stream_id == id)
        })
    }
    pub(super) fn process_raw_response_header_write_scope(
        &self,
        id: u32,
    ) -> Result<
        Option<bytes::native_funding::ScopeRef>,
        tonic::transport::server::NativeCurrentReadError,
    > {
        use tonic::transport::server::NativeCurrentReadError as E;
        let state = self.state.lock().map_err(|_| E)?;
        if state.shutting_down {
            return Err(E);
        }
        if state
            .raw_job_channel
            .as_ref()
            .is_some_and(|raw| raw.stream_id == id)
        {
            return self
                .process_source
                .as_ref()
                .map(|source| Some(source.scope()))
                .ok_or(E);
        }
        Ok(None)
    }

    pub(crate) fn bind_process_raw_response_headers(
        &self,
        binding: &tonic::transport::server::NativeRawJobStreamBinding,
        scope: &bytes::native_funding::ScopeRef,
    ) -> Result<(), RequestAuthorityError> {
        self.check_native_server_origin(tonic::transport::server::NativeServerLane::Control)
            .map_err(|_| RequestAuthorityError::Identity)?;
        let sink = {
            let state = self
                .state
                .lock()
                .map_err(|_| RequestAuthorityError::Invariant)?;
            if state.shutting_down
                || !state
                    .raw_job_channel
                    .as_ref()
                    .is_some_and(|raw| raw.stream_id == binding.stream_id())
            {
                return Err(RequestAuthorityError::Identity);
            }
            let canonical = self
                .process_source
                .as_ref()
                .ok_or(RequestAuthorityError::Absent)?
                .scope();
            if !canonical.is_same_scope(scope) {
                return Err(RequestAuthorityError::Identity);
            }
            state
                .native_origin_sink
                .as_ref()
                .and_then(std::sync::Weak::upgrade)
                .ok_or(RequestAuthorityError::Identity)?
        };
        sink.check_raw_job_origin(binding.origin())
            .map_err(|_| RequestAuthorityError::Identity)?;
        let base = sink
            .process_raw_response_control_base(binding.origin())
            .map_err(|_| RequestAuthorityError::Identity)?;
        // Runtime and binding locks have ended BEFORE taking the actual H2 lock.
        unsafe { binding.install_process_response_header_scope(binding.origin(), scope, &base) }
            .map_err(|_| RequestAuthorityError::Identity)
    }

    pub(crate) fn prepare_raw_request_on_stream(
        &self,
        actual_stream_id: u32,
        raw: &[u8; wire::PREFIX_BYTES],
    ) -> Result<PreparedRawRequest, RequestAuthorityError> {
        let prefix = Prefix::decode(raw).map_err(|_| RequestAuthorityError::Identity)?;
        let (channel, last_request) = {
            let state = self
                .state
                .lock()
                .map_err(|_| RequestAuthorityError::Invariant)?;
            let bound = state
                .raw_job_channel
                .as_ref()
                .ok_or(RequestAuthorityError::Absent)?;
            if bound.stream_id != actual_stream_id {
                return Err(RequestAuthorityError::Identity);
            }
            if bound.completed_discard.is_some() {
                return Err(RequestAuthorityError::Busy);
            }
            (bound.channel, bound.last_request)
        };
        let scope = self.prepare_raw_request_prefix(channel, last_request, &prefix)?;
        let mut state = self
            .state
            .lock()
            .map_err(|_| RequestAuthorityError::Invariant)?;
        let bound = state
            .raw_job_channel
            .as_mut()
            .ok_or(RequestAuthorityError::Closed)?;
        if bound.stream_id != actual_stream_id
            || bound.channel != channel
            || bound.last_request != last_request
        {
            return Err(RequestAuthorityError::Invariant);
        }
        bound.last_request = prefix.request;
        Ok(scope)
    }
    /// Called by the fixed H2 structural stage, BEFORE a body backing exists.
    /// Only this source-issued result may select a body scope. The actual
    /// authority stays inline in its original existing owner for the reader.
    pub(crate) fn prepare_raw_request_prefix(
        &self,
        channel: u64,
        last_request: u64,
        prefix: &Prefix<'_>,
    ) -> Result<PreparedRawRequest, RequestAuthorityError> {
        if channel == 0
            || prefix.request <= last_request
            || prefix.connection_epoch != self.context.connection_epoch
        {
            return Err(RequestAuthorityError::Identity);
        }
        let mut state = self
            .state
            .lock()
            .map_err(|_| RequestAuthorityError::Invariant)?;
        if state.shutting_down {
            return Err(RequestAuthorityError::Closed);
        }
        match prefix.selector {
            Selector::NativeSubmit => state
                .jobs
                .native_prejobs
                .bind_raw_submit(channel, prefix, &self.context)
                .map(|original| PreparedRawRequest::Bound(original.native_scope()))
                .map_err(|_| RequestAuthorityError::Identity),
            Selector::KnownJob => {
                let id = prefix
                    .registered_id
                    .ok_or(RequestAuthorityError::Identity)?;
                let (original, ended) = {
                    let job = state.jobs.get(id).ok_or(RequestAuthorityError::Absent)?;
                    if job.channel != channel {
                        return Err(RequestAuthorityError::Identity);
                    }
                    if let Some(old) = job.raw_request.as_ref() {
                        if prefix.request <= old.request {
                            return Err(RequestAuthorityError::Replay);
                        }
                        if !old.completed {
                            return Err(RequestAuthorityError::Busy);
                        }
                    }
                    match &job.reader {
                        Some(reader) => {
                            let original = reader
                                .native_events
                                .as_ref()
                                .ok_or(RequestAuthorityError::Identity)?;
                            let ended = original
                                .known_request_original_ended()
                                .map_err(|_| RequestAuthorityError::Invariant)?;
                            (Some(original.clone()), ended)
                        }
                        None => (None, false),
                    }
                };
                if ended {
                    // Only this actual same-original pre-cancel owner can
                    // accept a drain. No fresh reserve or DTO is made here.
                    state
                        .jobs
                        .native_prejobs
                        .ended_body_for_job_mut(id)
                        .ok_or(RequestAuthorityError::Closed)?
                        .begin(prefix)
                        .map_err(|_| RequestAuthorityError::Invariant)?;
                }
                let job = state
                    .jobs
                    .get_mut(id)
                    .ok_or(RequestAuthorityError::Absent)?;
                job.raw_request = Some(RawKnownBinding::new(prefix, last_request, ended));
                match original {
                    Some(_) if ended => Ok(PreparedRawRequest::KnownEnded),
                    Some(original) => Ok(PreparedRawRequest::Bound(original.native_scope())),
                    None => Ok(PreparedRawRequest::RegisteredOrdinary),
                }
            }
            Selector::OrdinaryRegistered => {
                let id = prefix
                    .registered_id
                    .ok_or(RequestAuthorityError::Identity)?;
                let staged = state
                    .staged_inputs
                    .get(id)
                    .ok_or(RequestAuthorityError::Absent)?;
                let StagedInputState::OrdinaryRequest {
                    channel: registered,
                    bytes,
                    source_issued,
                    ..
                } = &staged.state
                else {
                    return Err(RequestAuthorityError::Identity);
                };
                let registration =
                    Registration::decode(bytes).map_err(|_| RequestAuthorityError::Invariant)?;
                if *registered != channel
                    || *source_issued
                    || staged.expires_at <= Instant::now()
                    || !registration.matches_prefix(prefix)
                    || !self.ordinary_registration_allowed(&state, channel, &registration)
                {
                    return Err(RequestAuthorityError::Identity);
                }
                let staged = state
                    .staged_inputs
                    .get_mut(id)
                    .ok_or(RequestAuthorityError::Absent)?;
                let StagedInputState::OrdinaryRequest { source_issued, .. } = &mut staged.state
                else {
                    return Err(RequestAuthorityError::Invariant);
                };
                *source_issued = true;
                Ok(PreparedRawRequest::RegisteredOrdinary)
            }
        }
    }
    pub(crate) fn claim_raw_request_authority(
        self: &Arc<Self>,
        channel: u64,
        last_request: u64,
        prefix: &Prefix<'_>,
    ) -> Result<RawRequestAuthority, RequestAuthorityError> {
        if channel == 0
            || prefix.request <= last_request
            || prefix.connection_epoch != self.context.connection_epoch
        {
            return Err(RequestAuthorityError::Identity);
        }
        let mut state = self
            .state
            .lock()
            .map_err(|_| RequestAuthorityError::Invariant)?;
        if state.shutting_down {
            return Err(RequestAuthorityError::Closed);
        }
        match prefix.selector {
            Selector::NativeSubmit => state
                .jobs
                .native_prejobs
                .claim_raw_submit(channel, prefix)
                .map(RawRequestAuthority::Native)
                .map_err(|_| RequestAuthorityError::Identity),
            Selector::KnownJob => {
                let id = prefix
                    .registered_id
                    .ok_or(RequestAuthorityError::Identity)?;
                let job = state
                    .jobs
                    .get_mut(id)
                    .ok_or(RequestAuthorityError::Absent)?;
                if job.channel != channel {
                    return Err(RequestAuthorityError::Identity);
                }
                let binding = job
                    .raw_request
                    .as_mut()
                    .ok_or(RequestAuthorityError::Absent)?;
                if !binding.matches(prefix) || binding.reader_claimed || binding.ended {
                    return Err(RequestAuthorityError::Replay);
                }
                let authority = match &job.reader {
                    Some(reader) => {
                        let original = reader
                            .native_events
                            .as_ref()
                            .ok_or(RequestAuthorityError::Identity)?;
                        original
                            .check_request_current()
                            .map_err(|_| RequestAuthorityError::Closed)?;
                        RawRequestAuthority::Native(original.clone())
                    }
                    None => RawRequestAuthority::OrdinaryJob,
                };
                binding.reader_claimed = true;
                Ok(authority)
            }
            Selector::OrdinaryRegistered => {
                let id = prefix
                    .registered_id
                    .ok_or(RequestAuthorityError::Identity)?;
                if !state.staged_inputs.get(id).is_some_and(|s|matches!(s.state,
                    StagedInputState::OrdinaryRequest{channel:registered,source_issued:true,..} if registered==channel)) {
                    return Err(RequestAuthorityError::Identity);
                }
                drop(state);
                self.claim_ordinary_request_registration(channel, last_request, prefix)
                    .map(RawRequestAuthority::OrdinaryRegistration)
            }
        }
    }
    pub(crate) fn raw_request_matches(
        &self,
        channel: u64,
        prefix: &Prefix<'_>,
        request: &JobRequest,
        authority: &RawRequestAuthority,
    ) -> bool {
        if request.request != prefix.request {
            return false;
        }
        match authority {
            RawRequestAuthority::OrdinaryRegistration(role) => role.matches_request(request),
            RawRequestAuthority::Native(original) if prefix.selector == Selector::NativeSubmit => {
                let Some(job_request::Body::Submit(submit)) = request.body.as_ref() else {
                    return false;
                };
                let Ok(state) = self.state.lock() else {
                    return false;
                };
                if !state
                    .jobs
                    .native_prejobs
                    .matches_raw_submit(channel, prefix)
                {
                    return false;
                }
                state
                    .jobs
                    .native_prejobs
                    .native_event_for_submit(request.request, submit, &self.context)
                    .ok()
                    .flatten()
                    .is_some_and(|actual| actual.is_same_original(original))
            }
            RawRequestAuthority::Native(_) | RawRequestAuthority::OrdinaryJob => {
                if prefix.selector != Selector::KnownJob {
                    return false;
                }
                let (job, context) = match request.body.as_ref() {
                    Some(job_request::Body::Credentials(v)) => (v.job.as_ref(), v.context.as_ref()),
                    Some(job_request::Body::Cancel(v)) => (v.job.as_ref(), v.context.as_ref()),
                    Some(job_request::Body::Acknowledge(v))
                    | Some(job_request::Body::Discard(v)) => (v.job.as_ref(), v.context.as_ref()),
                    Some(job_request::Body::ReaderRange(v)) => (v.job.as_ref(), v.context.as_ref()),
                    Some(job_request::Body::ReaderPartition(v)) => {
                        (v.job.as_ref(), v.context.as_ref())
                    }
                    Some(job_request::Body::ReaderCompletion(v)) => {
                        (v.job.as_ref(), v.context.as_ref())
                    }
                    Some(job_request::Body::Release(v)) => (Some(v), Some(&self.context)),
                    _ => return false,
                };
                if context != Some(&self.context)
                    || job.and_then(|v| v.job_id.as_deref()) != prefix.registered_id
                {
                    return false;
                }
                let Ok(mut state) = self.state.lock() else {
                    return false;
                };
                let Some(record) = prefix.registered_id.and_then(|id| state.jobs.get_mut(id))
                else {
                    return false;
                };
                if record.channel != channel {
                    return false;
                }
                let Some(binding) = record.raw_request.as_ref() else {
                    return false;
                };
                if !binding.matches(prefix) || !binding.reader_claimed || binding.completed {
                    return false;
                }
                let valid = match authority {
                    RawRequestAuthority::Native(original) => record
                        .reader
                        .as_ref()
                        .and_then(|r| r.native_events.as_ref())
                        .is_some_and(|actual| actual.is_same_original(original)),
                    RawRequestAuthority::OrdinaryJob => record.reader.is_none(),
                    _ => false,
                };
                if valid {
                    record
                        .raw_request
                        .as_mut()
                        .expect("actual source binding")
                        .completed = true;
                    // SourcePending holds the next complete prefix in the
                    // existing h2 driver. Take only the existing outer owner;
                    // never call the driver while RuntimeState is locked.
                    let sink = state.native_origin_sink.as_ref().and_then(Weak::upgrade);
                    drop(state);
                    self.state_changed.notify_waiters();
                    if sink.is_none_or(|sink| sink.notify_raw_read_ready().is_err()) {
                        self.worker_shutdown.cancel();
                        return false;
                    }
                }
                valid
            }
        }
    }
}

/// One inline source binding in the SAME actual JobRecord. It is not a queue:
/// the H2 fixed stage waits on existing state_changed until this body validates.
pub(super) struct RawKnownBinding {
    request: u64,
    body_bytes: u32,
    body_sha256: [u8; 32],
    reader_claimed: bool,
    completed: bool,
    ended: bool,
    source_previous_request: u64,
    drained_verified: bool,
}
impl RawKnownBinding {
    pub(super) fn in_flight(&self) -> bool {
        !self.completed
    }
    fn new(prefix: &Prefix<'_>, source_previous_request: u64, ended: bool) -> Self {
        Self {
            request: prefix.request,
            body_bytes: prefix.body_bytes,
            body_sha256: prefix.body_sha256,
            reader_claimed: false,
            completed: false,
            ended,
            source_previous_request,
            drained_verified: false,
        }
    }
    fn matches(&self, prefix: &Prefix<'_>) -> bool {
        self.request == prefix.request
            && self.body_bytes == prefix.body_bytes
            && self.body_sha256 == prefix.body_sha256
    }
}

/// No mutex/heap/waker/queue: SAME existing RuntimeState is its sole owner.
pub(super) struct RawJobChannelBinding {
    stream_id: u32,
    channel: u64,
    last_request: u64,
    pub(super) completed_discard: Option<CompletedDiscard>,
}

impl RawJobChannelBinding {
    pub(super) fn metadata_channel(&self) -> u64 {
        self.channel
    }
}

impl JobRuntime {
    pub(crate) fn raw_request_stream_matches(
        &self,
        actual_stream_id: u32,
    ) -> Result<bool, RequestAuthorityError> {
        let state = self
            .state
            .lock()
            .map_err(|_| RequestAuthorityError::Invariant)?;
        if state.shutting_down {
            return Err(RequestAuthorityError::Closed);
        }
        Ok(state
            .raw_job_channel
            .as_ref()
            .is_some_and(|raw| raw.stream_id == actual_stream_id))
    }
}

impl JobRuntime {
    /// Source pure resume fence: never prepares/claims/reserves/constructs an
    /// owned body or substitutes a wire role/amount for an actual source owner.
    pub(crate) fn check_prepared_raw_request_current(
        &self,
        stream: u32,
        raw: &[u8],
        expected: Option<&bytes::native_funding::ScopeRef>,
    ) -> Result<(), RequestAuthorityError> {
        let prefix = Prefix::decode(raw).map_err(|_| RequestAuthorityError::Identity)?;
        if prefix.connection_epoch != self.context.connection_epoch {
            return Err(RequestAuthorityError::Identity);
        }
        let state = self
            .state
            .lock()
            .map_err(|_| RequestAuthorityError::Invariant)?;
        if state.shutting_down || self.worker_shutdown.is_cancelled() {
            return Err(RequestAuthorityError::Closed);
        }
        let channel = state
            .raw_job_channel
            .as_ref()
            .filter(|raw| raw.stream_id == stream && raw.last_request == prefix.request)
            .ok_or(RequestAuthorityError::Identity)?
            .channel;
        match prefix.selector {
            Selector::NativeSubmit => {
                let original = state
                    .jobs
                    .native_prejobs
                    .check_prepared_raw_submit_current(
                        channel,
                        &prefix,
                        expected.ok_or(RequestAuthorityError::Identity)?,
                    )
                    .map_err(|_| RequestAuthorityError::Identity)?;
                drop(state);
                original
                    .check_request_current()
                    .map_err(|_| RequestAuthorityError::Closed)
            }
            Selector::KnownJob => {
                let job = prefix
                    .registered_id
                    .and_then(|id| state.jobs.get(id))
                    .ok_or(RequestAuthorityError::Absent)?;
                if job.channel != channel {
                    return Err(RequestAuthorityError::Identity);
                }
                let binding = job
                    .raw_request
                    .as_ref()
                    .ok_or(RequestAuthorityError::Absent)?;
                if !binding.matches(&prefix) || binding.completed {
                    return Err(RequestAuthorityError::Identity);
                }
                match (job.reader.as_ref(), expected) {
                    (Some(reader), Some(expected)) => {
                        let original = reader
                            .native_events
                            .as_ref()
                            .ok_or(RequestAuthorityError::Identity)?
                            .clone();
                        if !original.native_scope().is_same_scope(expected) {
                            return Err(RequestAuthorityError::Identity);
                        }
                        drop(state);
                        original
                            .check_request_current()
                            .map_err(|_| RequestAuthorityError::Closed)
                    }
                    (None, None) => Ok(()),
                    _ => Err(RequestAuthorityError::Identity),
                }
            }
            Selector::OrdinaryRegistered => {
                if expected.is_some() {
                    return Err(RequestAuthorityError::Identity);
                }
                let staged = prefix
                    .registered_id
                    .and_then(|id| state.staged_inputs.get(id))
                    .ok_or(RequestAuthorityError::Absent)?;
                let StagedInputState::OrdinaryRequest {
                    channel: registered,
                    bytes,
                    source_issued: true,
                    ..
                } = &staged.state
                else {
                    return Err(RequestAuthorityError::Identity);
                };
                let role =
                    Registration::decode(bytes).map_err(|_| RequestAuthorityError::Invariant)?;
                if *registered != channel
                    || !role.matches_prefix(&prefix)
                    || !self.ordinary_registration_allowed(&state, channel, &role)
                {
                    return Err(RequestAuthorityError::Identity);
                }
                Ok(())
            }
        }
    }
}

#[cfg(test)]
impl RawJobChannelBinding {
    /// Test correlation fixture only: actual Node/ordinary authority still
    /// enters through the real production prepare/claim/current methods.
    pub(super) fn test_existing_stream(stream_id: u32, channel: u64) -> Self {
        Self {
            stream_id,
            channel,
            last_request: 0,
            completed_discard: None,
        }
    }
}

/// Produced only by the actual source complete-body verifier, then consumed
/// once at the application's prior stream position. No caller can construct it.
pub(crate) struct CompletedDiscard {
    request: u64,
    previous_request: u64,
    original: crate::NativeJobEventOriginal,
    release: bool,
    job: [u8; 128],
    job_len: u8,
}
impl CompletedDiscard {
    pub(crate) fn is_release(&self) -> bool {
        self.release
    }
    pub(crate) fn original(&self) -> &crate::NativeJobEventOriginal {
        &self.original
    }
    pub(crate) fn job(&self) -> &str {
        std::str::from_utf8(&self.job[..usize::from(self.job_len)]).expect("verified actual job")
    }
    pub(crate) fn request(&self) -> u64 {
        self.request
    }
    pub(crate) fn authorizes_no_effect(&self, original: &crate::NativeJobEventOriginal) -> bool {
        !self.release
            && self.request != 0
            && self.original.is_same_original(original)
            && original.has_actual_job(self.job())
    }
    pub(crate) fn into_ack(self) -> Result<crate::NativeJobEventAck, crate::NativeJobEventError> {
        // Release owns real session/task retirement; it cannot be fabricated
        // as a no-effect ACK by this bounded cancellation drain.
        self.original.prepare_known_ended_ack(&self)
    }
}
impl JobRuntime {
    pub(crate) fn append_raw_known_discard(
        &self,
        stream: u32,
        raw: &[u8],
        chunk: &[u8],
    ) -> Result<(), RequestAuthorityError> {
        let prefix = Prefix::decode(raw).map_err(|_| RequestAuthorityError::Identity)?;
        if prefix.connection_epoch != self.context.connection_epoch {
            return Err(RequestAuthorityError::Identity);
        }
        let id = prefix
            .registered_id
            .ok_or(RequestAuthorityError::Identity)?;
        let mut state = self
            .state
            .lock()
            .map_err(|_| RequestAuthorityError::Invariant)?;
        let channel = state
            .raw_job_channel
            .as_ref()
            .filter(|raw| raw.stream_id == stream && raw.last_request == prefix.request)
            .ok_or(RequestAuthorityError::Identity)?
            .channel;
        let job = state.jobs.get(id).ok_or(RequestAuthorityError::Absent)?;
        let binding = job
            .raw_request
            .as_ref()
            .ok_or(RequestAuthorityError::Absent)?;
        if job.channel != channel
            || !binding.matches(&prefix)
            || !binding.ended
            || binding.drained_verified
        {
            return Err(RequestAuthorityError::Identity);
        }
        state
            .jobs
            .native_prejobs
            .ended_body_for_job_mut(id)
            .ok_or(RequestAuthorityError::Closed)?
            .append(chunk)
            .map_err(|_| RequestAuthorityError::Invariant)
    }
    pub(crate) fn finish_raw_known_discard(
        &self,
        stream: u32,
        raw: &[u8],
    ) -> Result<(), RequestAuthorityError> {
        let prefix = Prefix::decode(raw).map_err(|_| RequestAuthorityError::Identity)?;
        if prefix.connection_epoch != self.context.connection_epoch {
            return Err(RequestAuthorityError::Identity);
        }
        let id = prefix
            .registered_id
            .ok_or(RequestAuthorityError::Identity)?;
        let mut state = self
            .state
            .lock()
            .map_err(|_| RequestAuthorityError::Invariant)?;
        let raw_channel = state
            .raw_job_channel
            .as_ref()
            .filter(|raw| raw.stream_id == stream && raw.last_request == prefix.request)
            .ok_or(RequestAuthorityError::Identity)?;
        if raw_channel.completed_discard.is_some() {
            return Err(RequestAuthorityError::Busy);
        }
        let channel = raw_channel.channel;
        let job = state.jobs.get(id).ok_or(RequestAuthorityError::Absent)?;
        let binding = job
            .raw_request
            .as_ref()
            .ok_or(RequestAuthorityError::Absent)?;
        if job.channel != channel
            || !binding.matches(&prefix)
            || !binding.ended
            || binding.drained_verified
        {
            return Err(RequestAuthorityError::Identity);
        }
        let previous_request = binding.source_previous_request;
        let original = job
            .native_store_event_original()
            .ok_or(RequestAuthorityError::Identity)?
            .clone();
        let owner = state
            .jobs
            .native_prejobs
            .ended_body_for_job_mut(id)
            .ok_or(RequestAuthorityError::Closed)?;
        let descriptor = owner
            .verify(&prefix, &self.context)
            .map_err(|_| RequestAuthorityError::Identity)?;
        if let Some(ticket) = descriptor {
            if !prisena_format_plugin_contract::grpc::valid_descriptor_ticket(ticket) {
                return Err(RequestAuthorityError::Identity);
            }
            // Only a previously delivered right is claimed and physically
            // closed. This callback performs no receive, new grant or Reader.
            drop(
                self.descriptors
                    .claim_pending_only(ticket)
                    .map_err(|_| RequestAuthorityError::Identity)?,
            );
        }
        let release = owner
            .is_release()
            .map_err(|_| RequestAuthorityError::Invariant)?;
        owner
            .consume()
            .map_err(|_| RequestAuthorityError::Invariant)?;
        let mut job = [0; 128];
        if id.is_empty() || id.len() > job.len() {
            return Err(RequestAuthorityError::Identity);
        }
        job[..id.len()].copy_from_slice(id.as_bytes());
        state
            .jobs
            .get_mut(id)
            .ok_or(RequestAuthorityError::Absent)?
            .raw_request
            .as_mut()
            .ok_or(RequestAuthorityError::Absent)?
            .drained_verified = true;
        state
            .raw_job_channel
            .as_mut()
            .ok_or(RequestAuthorityError::Closed)?
            .completed_discard = Some(CompletedDiscard {
            request: prefix.request,
            previous_request,
            original,
            release,
            job,
            job_len: id.len() as u8,
        });
        drop(state);
        self.state_changed.notify_waiters();
        Ok(())
    }
    pub(crate) fn claim_raw_known_discard(
        &self,
        channel: u64,
        last_request: u64,
    ) -> Result<Option<CompletedDiscard>, RequestAuthorityError> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| RequestAuthorityError::Invariant)?;
        let raw = state
            .raw_job_channel
            .as_mut()
            .filter(|raw| raw.channel == channel)
            .ok_or(RequestAuthorityError::Identity)?;
        if raw
            .completed_discard
            .as_ref()
            .is_none_or(|receipt| receipt.previous_request != last_request)
        {
            return Ok(None);
        }
        let receipt = raw
            .completed_discard
            .take()
            .ok_or(RequestAuthorityError::Invariant)?;
        let job = state
            .jobs
            .get_mut(receipt.job())
            .ok_or(RequestAuthorityError::Absent)?;
        let binding = job
            .raw_request
            .as_mut()
            .ok_or(RequestAuthorityError::Absent)?;
        if job.channel != channel
            || !binding.ended
            || binding.request != receipt.request
            || !binding.drained_verified
            || binding.reader_claimed
            || !job
                .native_store_event_original()
                .is_some_and(|actual| actual.is_same_original(&receipt.original))
        {
            return Err(RequestAuthorityError::Identity);
        }
        let binding = job
            .raw_request
            .as_mut()
            .ok_or(RequestAuthorityError::Absent)?;
        binding.reader_claimed = true;
        binding.completed = true;
        let sink = state.native_origin_sink.as_ref().and_then(Weak::upgrade);
        drop(state);
        if sink.is_none_or(|sink| sink.notify_raw_read_ready().is_err()) {
            self.worker_shutdown.cancel();
            return Err(RequestAuthorityError::Closed);
        }
        Ok(Some(receipt))
    }
}

#[cfg(test)]
impl JobRuntime {
    pub(crate) fn test_actual_raw_known_completed(&self, id: &str, request: u64) -> bool {
        self.state.lock().is_ok_and(|state| {
            state
                .jobs
                .get(id)
                .and_then(|job| job.raw_request.as_ref())
                .is_some_and(|binding| binding.request == request && binding.completed)
        })
    }
}
