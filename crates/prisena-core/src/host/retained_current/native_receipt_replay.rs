//! Receipt replay uses the SAME committed inline actual source. A new explicit
//! call pays all of its own request, Ref/policy and returned DTO before copying.
use super::native_result::{NativeResultAction, NativeResultInput};
use super::*;
use prisena_format_plugin_host::NativeRetainedCurrentFunding;

impl Workbench {
    pub(super) fn prepare_native_receipt_replay(
        &self,
        job_id: &str,
        action: NativeResultAction,
        evidence_chunk: Option<u32>,
        uri: &dyn NativeBorrowedResultUri,
    ) -> Result<Option<PreparedRetainedProjectionIngress>, SelectedHostError> {
        if evidence_chunk.is_some() || uri.is_empty() || uri.len() > NATIVE_URI_BYTES {
            return Err(current_error(SelectedHostErrorCode::InvalidIdentity));
        }
        let selected = {
            let state = self
                .state
                .lock()
                .map_err(|_| current_error(SelectedHostErrorCode::InvalidState))?;
            if self.closed.load(Ordering::Acquire) {
                return Err(current_error(SelectedHostErrorCode::InvalidState));
            }
            let mut selected = None;
            for funding in state
                .openings
                .values()
                .filter_map(|opening| opening.hdfs_funding.as_ref())
            {
                let quote = funding.with_native_receipt_source(
                    &self.window_id,
                    job_id,
                    action == NativeResultAction::Acknowledge,
                    |reference, quote, known| {
                        Ok((reference.source, quote, reference.connection.clone(), known))
                    },
                )?;
                if let Some((source, quote, connection, known)) = quote {
                    if state
                        .revoked_connection_revisions
                        .contains(funding.native_receipt_revision())
                    {
                        return Err(current_error(SelectedHostErrorCode::OwnerMismatch));
                    }
                    selected = Some((funding.clone(), source, quote, connection, known));
                    break;
                }
            }
            selected
        };
        let Some((funding, source, quote, connection, known)) = selected else {
            return Ok(None);
        };
        // All Workbench/funding borrows have ended before new call admission.
        let now = prisena_format_plugin_host::diagnostic_monotonic_ns();
        let deadline = now
            .checked_add(15_000_000_000)
            .filter(|_| now != 0)
            .ok_or_else(|| current_error(SelectedHostErrorCode::InvalidState))?;
        let capacity = |_| current_error(SelectedHostErrorCode::CapacityExceeded);
        let original = HdfsAggregate::global()
            .begin_host_operation(Instant::now() + Duration::from_secs(15))
            .map_err(capacity)?;
        let control_payment = original
            .reserve_owned(
                Layout::new::<RequestBacking>().size()
                    - CONTROL_ENCODED_MESSAGE_BYTES
                    - NATIVE_URI_BYTES,
            )
            .map_err(capacity)?;
        let ipc_payment = original
            .reserve_ipc_owned(CONTROL_ENCODED_MESSAGE_BYTES + NATIVE_URI_BYTES)
            .map_err(capacity)?;
        let reference_payment = original.reserve_owned(quote).map_err(capacity)?;
        let policy_bytes = source
            .policy
            .constructor_requested_layouts_for_loan::<crate::hdfs_account::CurrentNativeLoan>()
            .into_iter()
            .try_fold(0usize, |total, layout| total.checked_add(layout.size()))
            .ok_or_else(|| current_error(SelectedHostErrorCode::CapacityExceeded))?;
        let layout = Layout::from_size_align(policy_bytes, 1)
            .map_err(|_| current_error(SelectedHostErrorCode::CapacityExceeded))?;
        let policy_payment = original
            .reserve_retained_current(layout, 0)
            .map_err(capacity)?;
        let policy = source.policy.construct_with_loan(policy_payment);
        let mut ingress = PreparedRetainedProjectionIngress {
            backing: Some(Box::new(RequestBacking {
                ids: source.ids,
                id_lengths: source.lengths,
                json: [0; CONTROL_ENCODED_MESSAGE_BYTES],
                json_length: 0,
                native_uri: [0; NATIVE_URI_BYTES],
                native_uri_length: 0,
            })),
            control_payment: Some(control_payment),
            ipc_payment: Some(ipc_payment),
            original,
            absolute_deadline_ns: deadline,
            source_future: Some(source.plan),
            result_profile: Some(source.profile),
            projection: None,
            result: None,
            #[cfg(test)]
            before_credit: None,
        };
        // Second actual immutable source visit. No readonly quantity/default or
        // peer echo can substitute for the stored actual source stamp+policy.
        let reference = {
            let state = self
                .state
                .lock()
                .map_err(|_| current_error(SelectedHostErrorCode::InvalidState))?;
            if self.closed.load(Ordering::Acquire)
                || state
                    .revoked_connection_revisions
                    .contains(funding.native_receipt_revision())
            {
                return Err(current_error(SelectedHostErrorCode::OwnerMismatch));
            }
            funding
                .with_native_receipt_source(
                    &self.window_id,
                    job_id,
                    action == NativeResultAction::Acknowledge,
                    |paid, actual_quote, actual_known| {
                        if actual_known != known
                            || !std::sync::Weak::ptr_eq(&connection, &paid.connection)
                            || paid.source.stamp != source.stamp
                            || paid.source.policy != source.policy
                            || actual_quote != quote
                        {
                            return Err(current_error(SelectedHostErrorCode::RequestConflict));
                        }
                        let ResultReference {
                            context,
                            job,
                            result_id,
                            encoded_bytes,
                            object_sha256,
                            published_session,
                            call_policy: _,
                            query_run_envelope_json,
                            generation_result_envelope_json,
                            evidence_segment,
                        } = paid.borrow();
                        Ok(ResultReference {
                            context: context.clone(),
                            job: job.clone(),
                            result_id: result_id.clone(),
                            encoded_bytes: *encoded_bytes,
                            object_sha256: object_sha256.clone(),
                            published_session: published_session.clone(),
                            call_policy: None,
                            query_run_envelope_json: query_run_envelope_json.clone(),
                            generation_result_envelope_json: generation_result_envelope_json
                                .clone(),
                            evidence_segment: evidence_segment.clone(),
                        })
                    },
                )?
                .ok_or_else(|| current_error(SelectedHostErrorCode::OwnerMismatch))?
        };
        let (selected_policy, policy_payment) = policy.into_parts();
        ingress.result = Some(NativeResultInput::replay(
            (reference, reference_payment),
            source,
            funding,
            action,
            (selected_policy, policy_payment),
            connection,
            known,
        ));
        let backing = ingress.backing.as_mut().expect("one paid replay backing");
        for index in 0..uri.len() {
            backing.native_uri[index] = uri
                .ascii(index)
                .filter(u8::is_ascii)
                .ok_or_else(|| current_error(SelectedHostErrorCode::InvalidIdentity))?;
        }
        backing.native_uri_length = uri.len();
        ingress
            .check_current()
            .map_err(|_| current_error(SelectedHostErrorCode::InvalidState))?;
        Ok(Some(ingress))
    }
}

impl Workbench {
    pub(super) fn prepare_native_session_presentation(
        &self,
        session_handle: &str,
        uri: &dyn NativeBorrowedResultUri,
    ) -> Result<Option<PreparedRetainedProjectionIngress>, SelectedHostError> {
        let mut job = [0u8; ID_BYTES];
        let job_len = {
            let state = self
                .state
                .lock()
                .map_err(|_| current_error(SelectedHostErrorCode::InvalidState))?;
            let Some(session) = state.session(session_handle) else {
                return Ok(None);
            };
            if !session.requires_native_output_custody() {
                return Ok(None);
            }
            let funding = session
                .funding()
                .ok_or_else(|| current_error(SelectedHostErrorCode::InvalidAuthority))?;
            if self.closed.load(Ordering::Acquire)
                || !valid_wire_id(session_handle, ID_BYTES)
                || !valid_wire_id(&session.opening_job_id, ID_BYTES)
                || state
                    .revoked_connection_revisions
                    .contains(funding.native_receipt_revision())
            {
                return Err(current_error(SelectedHostErrorCode::OwnerMismatch));
            }
            let id = session.opening_job_id.as_bytes();
            job[..id.len()].copy_from_slice(id);
            id.len()
        };
        let id = std::str::from_utf8(&job[..job_len]).expect("actual canonical Job id");
        let mut ingress = self
            .prepare_native_receipt_replay(id, NativeResultAction::Acknowledge, None, uri)?
            .ok_or_else(|| current_error(SelectedHostErrorCode::InvalidAuthority))?;
        ingress
            .result
            .as_mut()
            .expect("actual owning receipt source")
            .action = NativeResultAction::SessionPresentation;
        let backing = ingress.backing.as_mut().expect("one paid request");
        backing.ids[3].fill(0);
        backing.ids[3][..session_handle.len()].copy_from_slice(session_handle.as_bytes());
        backing.id_lengths[3] = session_handle.len();
        Ok(Some(ingress))
    }
}
