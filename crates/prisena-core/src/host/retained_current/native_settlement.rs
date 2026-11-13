use super::native_result::NativeResultAction;
use super::*;
use crate::host::hdfs_open_funding::NativeOwnedOutputDto;
use prisena_format_plugin_host::NativeRetainedCurrentFunding;

pub(in crate::host) struct NativeOwnedReceipt {
    current: Option<PreparedRetainedProjectionIngress>,
    dto: Option<NativeOwnedOutputDto>,
}
impl NativeOwnedReceipt {
    pub(in crate::host) fn borrow(&self) -> &FormatResultReceipt {
        self.dto.as_ref().expect("paid receipt DTO").borrow()
    }
    pub(in crate::host) fn uri(&self) -> &str {
        self.current
            .as_ref()
            .and_then(|current| current.native_uri())
            .expect("paid original native URI")
    }
    pub(in crate::host) fn reserve(
        &self,
        layout: Layout,
        ipc: usize,
    ) -> Result<
        crate::hdfs_account::CurrentNativeLoan,
        prisena_format_plugin_host::WorkerConnectionError,
    > {
        self.current
            .as_ref()
            .expect("one current")
            .reserve_future_host(layout, ipc)
    }
    pub(in crate::host) fn poison(&self) {
        if let Some(current) = self.current.as_ref() {
            current.poison_original();
        }
    }
    pub(in crate::host) fn retain_unknown(self) {
        self.poison();
        std::mem::forget(self);
    }
}
impl Drop for NativeOwnedReceipt {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.poison();
            std::mem::forget(self.dto.take());
            std::mem::forget(self.current.take());
            return;
        }
        drop(self.dto.take());
        drop(self.current.take());
    }
}
struct NativeSettlementAttempt {
    funding: HdfsOpenFundingOwner,
    committed: bool,
    reference: Option<super::native_result::NativeReceiptReference>,
}
impl Drop for NativeSettlementAttempt {
    fn drop(&mut self) {
        if !self.committed {
            self.funding.native_mark_unknown_result();
            if let Some(reference) = self.reference.take() {
                drop(self.funding.native_preserve_unknown_reference(reference));
            }
        }
    }
}
impl Workbench {
    pub(in crate::host) fn settle_retained_native(
        &self,
        mut current: PreparedRetainedProjectionIngress,
        context: &crate::connection_registry::hdfs_access::NativeRetainedBlockingContext<'_>,
    ) -> NativeRetainedDispatchOutcome {
        let reject = |current, error| {
            NativeRetainedDispatchOutcome::from_error(NativeErrorRefused::before_dispatch(
                current, error,
            ))
        };
        if context.checkpoint().is_err() {
            return reject(current, NativeRetainedUiError::Cancelled);
        }
        if current
            .result
            .as_ref()
            .is_some_and(|input| input.action == NativeResultAction::SessionPresentation)
        {
            return self.present_retained_native(current, context);
        }
        if current.result.as_ref().is_some_and(|input| input.replay) {
            return self.replay_retained_native(current, context);
        }
        let permit = match current.native_output_copy_permit() {
            Ok(permit) => permit,
            Err(_) => return reject(current, NativeRetainedUiError::Unqualified),
        };
        let Some(input) = current.result.as_ref() else {
            return reject(current, NativeRetainedUiError::Unqualified);
        };
        let acknowledge = input.action == NativeResultAction::Acknowledge;
        let Some((_, id)) = current.native_dispatch_ids() else {
            return reject(current, NativeRetainedUiError::Unqualified);
        };
        let mut id_copy = [0u8; ID_BYTES];
        let id_len = id.len();
        id_copy[..id_len].copy_from_slice(id.as_bytes());
        let id = std::str::from_utf8(&id_copy[..id_len]).expect("source checked id");
        let gate = {
            let Ok(state) = self.state.lock() else {
                return reject(current, NativeRetainedUiError::Unqualified);
            };
            let Some(job) = state.job(id) else {
                return reject(current, NativeRetainedUiError::Unqualified);
            };
            Arc::clone(&job.settlement_gate)
        };
        let Ok(_settling) = gate.lock() else {
            return reject(current, NativeRetainedUiError::Unqualified);
        };
        let (mut candidate, mut dto, mut handle, mut funding) = (None, None, None, None);
        let prepared = (|| -> Result<(), SelectedHostError> {
            let mut state = self
                .state
                .lock()
                .map_err(|_| current_error(SelectedHostErrorCode::InvalidState))?;
            let job = state
                .job(id)
                .ok_or_else(|| current_error(SelectedHostErrorCode::OwnerMismatch))?;
            if self.closed.load(Ordering::Acquire)
                || job
                    .source
                    .as_ref()
                    .and_then(DelegatedSource::connection_revision)
                    .is_some_and(|revision| state.revoked_connection_revisions.contains(revision))
            {
                return Err(current_error(SelectedHostErrorCode::InvalidState));
            }
            ensure_live_opening(&state, &job, id)
                .map_err(|_| current_error(SelectedHostErrorCode::OwnerMismatch))?;
            let reference = current
                .result
                .as_ref()
                .expect("source selected action")
                .reference();
            let session = reference
                .published_session
                .as_ref()
                .and_then(|session| session.session_id.as_deref())
                .ok_or_else(|| current_error(SelectedHostErrorCode::InvalidIdentity))?;
            let pending = if acknowledge {
                job.native_pending_dto(&permit)?
            } else {
                None
            };
            if let Some(pending) = pending {
                dto = Some(pending);
            } else {
                candidate = if acknowledge {
                    Some(job.native_session_candidate(self, &permit, reference, session)?)
                } else {
                    None
                };
                dto = Some(match candidate.as_ref() {
                    Some(candidate) => candidate.returned_dto(&permit)?,
                    None => NativeOwnedOutputDto::empty(&permit)?,
                });
            }
            handle = Some(job.channel_job.clone());
            funding = job.funding().cloned();
            drop(job);
            if candidate
                .as_ref()
                .is_some_and(|candidate| state.native_candidate_publication_conflicts(candidate))
            {
                return Err(current_error(SelectedHostErrorCode::OwnerMismatch));
            }
            state
                .job_mut(id)
                .ok_or_else(|| current_error(SelectedHostErrorCode::OwnerMismatch))?
                .native_begin_settlement(acknowledge, &mut candidate, &permit)?;
            Ok(())
        })();
        if prepared.is_err() {
            drop(candidate);
            drop(dto);
            return reject(current, NativeRetainedUiError::Unqualified);
        }
        let (mut dto, handle, funding) = (
            dto.expect("paid prepared DTO"),
            handle.expect("same Job alias"),
            funding.expect("same source funding"),
        );
        let mut attempt = NativeSettlementAttempt {
            funding: funding.clone(),
            committed: false,
            reference: None,
        };
        // All canonical and returned DTO constructors/loans are complete before ACK.
        let reference = current
            .result
            .as_ref()
            .expect("source selected action")
            .reference();
        let disposition = if acknowledge {
            handle.native_acknowledge_result(reference)
        } else {
            handle.native_discard_result(reference)
        };
        // Every post-control branch owns the exact operand and its two real
        // invoices. A lost ACK/late revocation cannot fall back to a now-empty
        // terminal snapshot or drop the only retry source.
        attempt.reference = current.take_native_receipt_reference();
        let disposition = match disposition {
            Ok(disposition) => disposition,
            Err(error) => {
                if let Ok(mut state) = self.state.lock()
                    && let Some(mut job) = state.job_mut(id)
                {
                    job.native_unknown_settlement();
                }
                drop(candidate);
                drop(dto);
                return reject(current, NativeRetainedUiError::Transport(error));
            }
        };
        let attached = acknowledge
            && matches!(
                disposition,
                AckDisposition::Claimed | AckDisposition::AlreadyApplied
            );
        let committed = {
            let Ok(state) = self.state.lock() else {
                drop(candidate);
                drop(dto);
                return reject(current, NativeRetainedUiError::Unqualified);
            };
            let valid = !self.closed.load(Ordering::Acquire)
                && state.job(id).is_some_and(|job| {
                    job.source
                        .as_ref()
                        .and_then(DelegatedSource::connection_revision)
                        .is_none_or(|revision| {
                            !state.revoked_connection_revisions.contains(revision)
                        })
                });
            if !valid {
                drop(state);
                drop(candidate);
                drop(dto);
                return reject(current, NativeRetainedUiError::Cancelled);
            }
            let moved = attempt
                .reference
                .take()
                .expect("one paid reference moves with both loans");
            let result = funding.commit_native_current_result(
                &permit,
                moved,
                acknowledge,
                disposition,
                attached,
            );
            drop(state);
            result
        };
        if let Err(mut refused) = committed {
            let _code = refused.error.code;
            attempt.reference = refused.take_reference();
            drop(refused);
            drop(dto);
            return reject(current, NativeRetainedUiError::Cancelled);
        }
        attempt.committed = true;
        drop(attempt);
        drop(_settling);
        dto.set_disposition(disposition, attached);
        current.seal_new_reservations();
        let receipt = NativeOwnedReceipt {
            current: Some(current),
            dto: Some(dto),
        };
        match NativeRetainedFramedResponse::from_native_receipt(receipt) {
            Ok(frame) => NativeRetainedDispatchOutcome::Success(frame),
            Err(receipt) => {
                receipt.retain_unknown();
                NativeRetainedDispatchOutcome::SilentUnsent
            }
        }
    }
}

impl Workbench {
    fn replay_retained_native(
        &self,
        mut current: PreparedRetainedProjectionIngress,
        context: &crate::connection_registry::hdfs_access::NativeRetainedBlockingContext<'_>,
    ) -> NativeRetainedDispatchOutcome {
        let dto = (|| -> Result<NativeOwnedOutputDto, SelectedHostError> {
            current
                .check_current()
                .map_err(|_| current_error(SelectedHostErrorCode::InvalidState))?;
            let state = self
                .state
                .lock()
                .map_err(|_| current_error(SelectedHostErrorCode::InvalidState))?;
            let input = current
                .result
                .as_ref()
                .ok_or_else(|| current_error(SelectedHostErrorCode::InvalidAuthority))?;
            let funding = input
                .funding
                .as_ref()
                .ok_or_else(|| current_error(SelectedHostErrorCode::InvalidAuthority))?;
            if self.closed.load(Ordering::Acquire)
                || context.checkpoint().is_err()
                || state
                    .revoked_connection_revisions
                    .contains(funding.native_receipt_revision())
            {
                return Err(current_error(SelectedHostErrorCode::OwnerMismatch));
            }
            funding.native_replay_dto(input.reference(), &current.original)
        })();
        let dto = match dto {
            Ok(dto) => dto,
            Err(_) => {
                return NativeRetainedDispatchOutcome::from_error(
                    NativeErrorRefused::before_dispatch(current, NativeRetainedUiError::Cancelled),
                );
            }
        };
        current.seal_new_reservations();
        let receipt = NativeOwnedReceipt {
            current: Some(current),
            dto: Some(dto),
        };
        match NativeRetainedFramedResponse::from_native_receipt(receipt) {
            Ok(frame) => NativeRetainedDispatchOutcome::Success(frame),
            Err(receipt) => {
                receipt.retain_unknown();
                NativeRetainedDispatchOutcome::SilentUnsent
            }
        }
    }
}

pub(in crate::host) struct NativeOwnedPresentation {
    current: Option<PreparedRetainedProjectionIngress>,
    dto: Option<crate::host::hdfs_open_funding::NativeOwnedSessionPresentation>,
}
impl NativeOwnedPresentation {
    pub(in crate::host) fn borrow(&self) -> &crate::host_api::SessionPresentationResponse {
        self.dto.as_ref().expect("paid presentation").borrow()
    }
    pub(in crate::host) fn uri(&self) -> &str {
        self.current
            .as_ref()
            .and_then(|current| current.native_uri())
            .expect("original paid URI")
    }
    pub(in crate::host) fn reserve(
        &self,
        layout: Layout,
        ipc: usize,
    ) -> Result<
        crate::hdfs_account::CurrentNativeLoan,
        prisena_format_plugin_host::WorkerConnectionError,
    > {
        self.current
            .as_ref()
            .expect("one current")
            .reserve_future_host(layout, ipc)
    }
    fn retain_unknown(self) {
        if let Some(current) = self.current.as_ref() {
            current.poison_original();
        }
        std::mem::forget(self);
    }
}
impl Drop for NativeOwnedPresentation {
    fn drop(&mut self) {
        if std::thread::panicking() {
            if let Some(current) = self.current.as_ref() {
                current.poison_original();
            }
            std::mem::forget(self.dto.take());
            std::mem::forget(self.current.take());
            return;
        }
        drop(self.dto.take());
        drop(self.current.take());
    }
}
impl Workbench {
    fn present_retained_native(
        &self,
        mut current: PreparedRetainedProjectionIngress,
        context: &crate::connection_registry::hdfs_access::NativeRetainedBlockingContext<'_>,
    ) -> NativeRetainedDispatchOutcome {
        let dto = (|| -> Result<_, SelectedHostError> {
            let permit = current.native_output_copy_permit()?;
            let backing = current
                .backing
                .as_ref()
                .ok_or_else(|| current_error(SelectedHostErrorCode::InvalidIdentity))?;
            let handle = std::str::from_utf8(&backing.ids[3][..backing.id_lengths[3]])
                .map_err(|_| current_error(SelectedHostErrorCode::InvalidIdentity))?;
            let state = self
                .state
                .lock()
                .map_err(|_| current_error(SelectedHostErrorCode::InvalidState))?;
            let session = state
                .session(handle)
                .ok_or_else(|| current_error(SelectedHostErrorCode::OwnerMismatch))?;
            let funding = session
                .funding()
                .ok_or_else(|| current_error(SelectedHostErrorCode::InvalidAuthority))?;
            if self.closed.load(Ordering::Acquire)
                || context.checkpoint().is_err()
                || state
                    .revoked_connection_revisions
                    .contains(funding.native_receipt_revision())
            {
                return Err(current_error(SelectedHostErrorCode::OwnerMismatch));
            }
            session.paid_native_presentation(self, &permit)
        })();
        let dto = match dto {
            Ok(dto) => dto,
            Err(_) => {
                return NativeRetainedDispatchOutcome::from_error(
                    NativeErrorRefused::before_dispatch(current, NativeRetainedUiError::Cancelled),
                );
            }
        };
        current.seal_new_reservations();
        let presentation = NativeOwnedPresentation {
            current: Some(current),
            dto: Some(dto),
        };
        match NativeRetainedFramedResponse::from_native_presentation(presentation) {
            Ok(frame) => NativeRetainedDispatchOutcome::Success(frame),
            Err(presentation) => {
                presentation.retain_unknown();
                NativeRetainedDispatchOutcome::SilentUnsent
            }
        }
    }
}
