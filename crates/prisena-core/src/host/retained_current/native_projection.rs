//! Actual canonical retained-Session source before any owned HTTP/JSON input.
//! Original borrowed JSON is copied only into the SAME paid fixed backing.
use super::*;
use prisena_format_plugin_host::{NativeRetainedCurrentFunding, WorkerConnectionError as E};

pub(super) struct NativeProjectionInput {
    funding: HdfsOpenFundingOwner,
    connection: std::sync::Weak<WorkerConnection>,
}
impl NativeProjectionInput {
    pub(super) fn check(&self, current: &PreparedRetainedProjectionIngress) -> Result<(), E> {
        let backing = current.backing.as_ref().ok_or(E::FailedPrecondition)?;
        let id = |at: usize| {
            std::str::from_utf8(&backing.ids[at][..backing.id_lengths[at]])
                .map_err(|_| E::FailedPrecondition)
        };
        self.funding
            .native_projection_current(id(0)?, id(1)?, id(2)?, id(3)?, id(4)?, &self.connection)
            .map_err(|_| E::FailedPrecondition)
    }
}
impl Workbench {
    pub fn prepare_borrowed_native_projection_ingress(
        &self,
        operation: &str,
        handle: &str,
        payload: &[u8],
        uri: &dyn NativeBorrowedResultUri,
    ) -> Result<Option<PreparedRetainedProjectionIngress>, SelectedHostError> {
        let (funding, connection, profile, plan) = {
            let state = self
                .state
                .lock()
                .map_err(|_| current_error(SelectedHostErrorCode::InvalidState))?;
            let Some(session) = state.session(handle) else {
                return Ok(None);
            };
            if !session.requires_native_output_custody() {
                return Ok(None);
            }
            if self.closed.load(Ordering::Acquire)
                || !session.native_projection_source_ready(self)
                || payload.is_empty()
                || payload.len() > CONTROL_ENCODED_MESSAGE_BYTES
                || uri.is_empty()
                || uri.len() > NATIVE_URI_BYTES
            {
                return Err(current_error(SelectedHostErrorCode::InvalidAuthority));
            }
            let funding = session
                .funding()
                .ok_or_else(|| current_error(SelectedHostErrorCode::InvalidAuthority))?;
            if state
                .revoked_connection_revisions
                .contains(funding.native_receipt_revision())
            {
                return Err(current_error(SelectedHostErrorCode::OwnerMismatch));
            }
            let profile = session
                .route
                .connection
                .native_retained_current_profile(operation)
                .ok_or_else(|| current_error(SelectedHostErrorCode::InvalidAuthority))?;
            let plan = selected_native_ui_future_plan(prisena_format_plugin_contract::retained_current::NativeRetainedOperationKind::Projection, operation)
                .ok_or_else(|| current_error(SelectedHostErrorCode::InvalidAuthority))?;
            (
                funding.clone(),
                Arc::downgrade(&session.route.connection),
                profile,
                plan,
            )
        };
        // No Workbench/funding/source borrow survives new per-call admission.
        let now = prisena_format_plugin_host::diagnostic_monotonic_ns();
        let deadline = now
            .checked_add(15_000_000_000)
            .filter(|_| now != 0)
            .ok_or_else(|| current_error(SelectedHostErrorCode::InvalidState))?;
        let original = HdfsAggregate::global()
            .begin_host_operation(Instant::now() + Duration::from_secs(15))
            .map_err(|_| current_error(SelectedHostErrorCode::CapacityExceeded))?;
        let control_payment = original
            .reserve_owned(
                Layout::new::<RequestBacking>().size()
                    - CONTROL_ENCODED_MESSAGE_BYTES
                    - NATIVE_URI_BYTES,
            )
            .map_err(|_| current_error(SelectedHostErrorCode::CapacityExceeded))?;
        let ipc_payment = original
            .reserve_ipc_owned(CONTROL_ENCODED_MESSAGE_BYTES + NATIVE_URI_BYTES)
            .map_err(|_| current_error(SelectedHostErrorCode::CapacityExceeded))?;
        let mut ingress = PreparedRetainedProjectionIngress {
            backing: Some(Box::new(RequestBacking {
                ids: [[0; ID_BYTES]; IDS],
                id_lengths: [0; IDS],
                json: [0; CONTROL_ENCODED_MESSAGE_BYTES],
                json_length: payload.len(),
                native_uri: [0; NATIVE_URI_BYTES],
                native_uri_length: 0,
            })),
            control_payment: Some(control_payment),
            ipc_payment: Some(ipc_payment),
            original,
            absolute_deadline_ns: deadline,
            source_future: Some(plan),
            result: None,
            result_profile: Some(profile),
            projection: Some(NativeProjectionInput {
                funding,
                connection,
            }),
            #[cfg(test)]
            before_credit: None,
        };
        {
            let state = self
                .state
                .lock()
                .map_err(|_| current_error(SelectedHostErrorCode::InvalidState))?;
            let session = state
                .session(handle)
                .ok_or_else(|| current_error(SelectedHostErrorCode::OwnerMismatch))?;
            let source = ingress.projection.as_ref().expect("same selected source");
            if !session.native_projection_source_ready(self)
                || !session
                    .funding()
                    .is_some_and(|funding| funding.same_source(&source.funding))
                || !std::sync::Weak::ptr_eq(
                    &source.connection,
                    &Arc::downgrade(&session.route.connection),
                )
                || self.closed.load(Ordering::Acquire)
                || state
                    .revoked_connection_revisions
                    .contains(source.funding.native_receipt_revision())
            {
                return Err(current_error(SelectedHostErrorCode::OwnerMismatch));
            }
            let ids = [
                self.window_id.as_str(),
                operation,
                handle,
                session.worker_session_id.as_str(),
                session.route.worker.epoch_reference.as_str(),
            ];
            if ids.iter().any(|id| !valid_wire_id(id, ID_BYTES)) {
                return Err(current_error(SelectedHostErrorCode::InvalidIdentity));
            }
            let backing = ingress.backing.as_mut().expect("one paid request");
            for (at, id) in ids.into_iter().enumerate() {
                backing.ids[at][..id.len()].copy_from_slice(id.as_bytes());
                backing.id_lengths[at] = id.len();
            }
        }
        ingress
            .check_current()
            .map_err(|_| current_error(SelectedHostErrorCode::OwnerMismatch))?;
        let backing = ingress.backing.as_mut().expect("one paid borrowed request");
        backing.json[..payload.len()].copy_from_slice(payload);
        for at in 0..uri.len() {
            backing.native_uri[at] = uri
                .ascii(at)
                .filter(u8::is_ascii)
                .ok_or_else(|| current_error(SelectedHostErrorCode::InvalidIdentity))?;
        }
        backing.native_uri_length = uri.len();
        Ok(Some(ingress))
    }
}
