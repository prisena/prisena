//! The initial caller's actual request is paid BEFORE its strings/owner DTO.
//! Its currency stays separate from the metadata/Worker original. Only the
//! actual caller Task can issue this loan; adoption never creates another Task.
use super::*;
use crate::hdfs_account::reading::OriginalReaderHostTask;

struct NativeHostRequestBacking {
    payment: Option<Permit>,
    original: Option<OperationAccount>,
    source_epoch: u64,
}
impl NativeHostRequestBacking {
    fn poison(&self) {
        if let Some(original) = &self.original {
            original.poison_retained_current();
            original.close_admission();
        }
    }
}
impl Drop for NativeHostRequestBacking {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.poison();
            std::mem::forget(self.payment.take());
            std::mem::forget(self.original.take());
            return;
        }
        drop(self.payment.take());
        drop(self.original.take());
    }
}
#[derive(Clone)]
pub(super) struct NativeHostRequestLoan(ControlArc<NativeHostRequestBacking>);
impl NativeHostRequestLoan {
    fn poison(&self) {
        self.0.poison();
    }
}
pub(super) struct NativeOwnedHostJobRequest {
    request: Option<HostJobRequest>,
    loan: Option<NativeHostRequestLoan>,
}
impl NativeOwnedHostJobRequest {
    pub(super) fn new(
        task: &OriginalReaderHostTask,
        owner: &Workbench,
        route: &RoutedOperation,
        open: &str,
        source: HdfsSourceCorrelation<'_>,
        payload: PrivateFormatPayload,
    ) -> Result<Self, SelectedHostError> {
        task.checkpoint()
            .map_err(|_| funding_error(SelectedHostErrorCode::InvalidState))?;
        if !fixed_open_payload(payload.as_bytes())
            || owner.closed.load(Ordering::Acquire)
            || !route.connection.is_live()
            || route.declaration.class != OperationClassV1::Open
        {
            return Err(funding_error(SelectedHostErrorCode::InvalidAuthority));
        }
        let state = lock(&owner.state)?;
        let opening = state
            .openings
            .get(open)
            .ok_or_else(|| funding_error(SelectedHostErrorCode::OwnerMismatch))?;
        let funding = opening
            .hdfs_funding
            .as_ref()
            .ok_or_else(|| funding_error(SelectedHostErrorCode::OwnerMismatch))?;
        let identity = funding.identity();
        if !opening.route.can_bind(route)
            || opening.prepared_sequence.is_some()
            || opening.source.is_some()
            || !funding.matches_open(&owner.window_id, open, source.source_reference())
            || identity.connection != source.connection_id()
            || identity.revision != source.connection_revision()
            || identity.binding != source.credential_binding_id()
            || identity::correlation(identity).source_epoch() != source.source_epoch()
            || state
                .revoked_connection_revisions
                .contains(source.connection_revision())
        {
            return Err(funding_error(SelectedHostErrorCode::OwnerMismatch));
        }
        funding.current()?;
        // Source-defined full wrapper/controller layouts and the four exact
        // String backings. The canonical two-byte JSON payload is MOVED,
        // never cloned. Its existing NativeReaderIntentionCapture._capture
        // ticket includes those two bytes and outlives the actual Prepared
        // request's destruction; this new request invoice does not charge it
        // again or pay any separate Host-created request clone. This actual
        // caller account is NOT obtained from MetadataOwner or wire amounts.
        let shell = Layout::new::<[usize; 2]>()
            .extend(Layout::new::<NativeHostRequestBacking>())
            .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?
            .0
            .pad_to_align();
        let fixed = Layout::new::<Self>()
            .size()
            .checked_add(shell.size())
            .and_then(|bytes| bytes.checked_add(Layout::new::<NativeHostRequestLoan>().size()))
            .ok_or_else(|| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        let bytes = [
            route.declaration.operation_key.len(),
            owner.window_id.len(),
            open.len(),
            source.source_reference().len(),
        ]
        .into_iter()
        .try_fold(fixed, usize::checked_add)
        .ok_or_else(|| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        let payment = task
            .original()
            .reserve_owned(bytes)
            .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        let mut owned = Self {
            request: None,
            loan: Some(NativeHostRequestLoan(ControlArc::new(
                NativeHostRequestBacking {
                    payment: Some(payment),
                    original: Some(task.original().clone()),
                    source_epoch: source.source_epoch(),
                },
            ))),
        };
        owned.request = Some(HostJobRequest {
            operation_key: copy_id(&route.declaration.operation_key)?,
            owner: OwnerReference {
                kind: OwnerKind::Open as i32,
                window_id: Some(copy_id(&owner.window_id)?),
                owner_id: Some(copy_id(open)?),
            },
            session_id: None,
            private_request: payload.into_bytes(),
            source_reference: Some(copy_id(source.source_reference())?),
            connection_revision: None,
            source_authority: None,
            output_authority: None,
        });
        drop(state);
        Ok(owned)
    }
    pub(super) fn adopt(
        mut self,
        context: &crate::connection_registry::hdfs_access::reader_runner::ReaderRunnerContext<'_>,
        source: HdfsSourceCorrelation<'_>,
        window: &str,
        open: &str,
        operation: &str,
    ) -> Result<(HostJobRequest, NativeHostRequestLoan), SelectedHostError> {
        let loan = self.loan.as_ref().expect("one actual caller loan");
        // The actual running caller A authenticates its OWN invoice. Metadata
        // B is used only for independent identity checks, never as A's payer.
        context
            .check_original(loan.0.original.as_ref().expect("actual caller account"))
            .map_err(|_| funding_error(SelectedHostErrorCode::OwnerMismatch))?;
        let request = self.request.as_ref().expect("one actual caller request");
        if loan.0.source_epoch != source.source_epoch()
            || request.operation_key != operation
            || request.owner.kind != OwnerKind::Open as i32
            || request.owner.window_id.as_deref() != Some(window)
            || request.owner.owner_id.as_deref() != Some(open)
            || request.source_reference.as_deref() != Some(source.source_reference())
        {
            return Err(funding_error(SelectedHostErrorCode::OwnerMismatch));
        }
        Ok((
            self.request.take().expect("actual request move"),
            self.loan.take().expect("actual loan move"),
        ))
    }
}
impl Drop for NativeOwnedHostJobRequest {
    fn drop(&mut self) {
        if std::thread::panicking() {
            if let Some(loan) = &self.loan {
                loan.poison();
            }
            std::mem::forget(self.request.take());
            std::mem::forget(self.loan.take());
            return;
        }
        let request = self.request.take();
        if let Err(panic) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(request)))
        {
            if let Some(loan) = &self.loan {
                loan.poison();
            }
            std::mem::forget(self.loan.take());
            std::panic::resume_unwind(panic);
        }
        drop(self.loan.take());
    }
}

// This is the actual selected Worker Open contract, not arbitrary JSON or an
// empty byte request. Keep the predicate on the real constructor path.
fn fixed_open_payload(bytes: &[u8]) -> bool {
    bytes == b"{}"
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_request_requires_actual_canonical_two_byte_open_payload() {
        assert!(fixed_open_payload(b"{}"));
        for bytes in [
            &b""[..],
            &b"null"[..],
            &b"[]"[..],
            &b"{ }"[..],
            &b" {}"[..],
            &b"{}\n"[..],
            &b"{\"unfunded\":[]}"[..],
        ] {
            assert!(!fixed_open_payload(bytes));
        }
    }
}
