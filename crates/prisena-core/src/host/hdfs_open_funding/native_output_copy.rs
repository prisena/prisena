//! Independent canonical Session and returned DTO ownership. Every actual copy
//! obtains its own current loan before constructors; neither invoice owns Task.
use super::native_record_copy::CopyPayment;
use super::native_records::JobRef;
use super::*;
use crate::hdfs_account::CurrentNativeLoan;
use crate::host::retained_current::native_result::NativeResultCopyPermit;

const HANDLE_PREFIX: &str = "session-handle";
const HANDLE_BYTES: usize = HANDLE_PREFIX.len() + 1 + 36;
fn sum(values: impl IntoIterator<Item = usize>) -> Result<usize, SelectedHostError> {
    values
        .into_iter()
        .try_fold(0usize, usize::checked_add)
        .ok_or_else(|| funding_error(SelectedHostErrorCode::CapacityExceeded))
}
fn attachment_quote(value: &HostSessionAttachment) -> Result<usize, SelectedHostError> {
    if value.source_access != HostSessionSourceAccess::Direct {
        return Err(funding_error(SelectedHostErrorCode::InvalidAuthority));
    }
    sum([
        value.session_handle.len(),
        value.worker.worker_group_id.len(),
        value.worker.entry_reference.len(),
        value.worker.epoch_reference.len(),
        value.source_reference.len(),
    ])
}
/// A concrete new canonical Session, never a bare DTO paired with an external
/// permit that can be dropped first on a failed call's parameter cleanup.
pub(in crate::host) struct NativeSessionCandidate {
    id: Option<String>,
    record: Option<SessionRecord>,
    payment: Option<CopyPayment>,
}
impl Drop for NativeSessionCandidate {
    fn drop(&mut self) {
        if std::thread::panicking() {
            std::mem::forget(self.id.take());
            std::mem::forget(self.record.take());
            std::mem::forget(self.payment.take());
            return;
        }
        let values = (self.id.take(), self.record.take());
        if let Err(panic) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(values)))
        {
            std::mem::forget(self.payment.take());
            std::panic::resume_unwind(panic);
        }
        drop(self.payment.take());
    }
}
/// Actual returned DTO and its independent new-call invoice. It never exposes
/// an owning DTO or serializes its invoice into the WebView wire shape.
pub(in crate::host) struct NativeOwnedOutputDto {
    value: Option<FormatResultReceipt>,
    payment: Option<CurrentNativeLoan>,
}
impl NativeOwnedOutputDto {
    pub(super) fn replay(
        original: &OperationAccount,
        disposition: AckDisposition,
        attachment: Option<&HostSessionAttachment>,
    ) -> Result<Self, SelectedHostError> {
        let bytes = sum([
            Layout::new::<FormatResultReceipt>().size(),
            attachment.map(attachment_quote).transpose()?.unwrap_or(0),
        ])?;
        let layout = Layout::from_size_align(bytes, Layout::new::<FormatResultReceipt>().align())
            .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        let payment = original
            .reserve_retained_current(layout, 0)
            .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        let mut owned = Self {
            value: None,
            payment: Some(payment),
        };
        owned.value = Some(FormatResultReceipt {
            disposition,
            attachment: attachment.cloned(),
            published_generation: None,
        });
        Ok(owned)
    }
    pub(in crate::host) fn borrow(&self) -> &FormatResultReceipt {
        self.value.as_ref().expect("one paid receipt DTO")
    }
    pub(in crate::host) fn set_disposition(&mut self, disposition: AckDisposition, attached: bool) {
        let value = self.value.as_mut().expect("one paid receipt DTO");
        value.disposition = disposition;
        if !attached {
            drop(value.attachment.take());
        }
    }
    pub(in crate::host) fn empty(
        permit: &NativeResultCopyPermit,
    ) -> Result<Self, SelectedHostError> {
        let original = permit.original();
        let payment = original
            .reserve_retained_current(Layout::new::<FormatResultReceipt>(), 0)
            .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        let mut owned = Self {
            value: None,
            payment: Some(payment),
        };
        owned.value = Some(FormatResultReceipt {
            disposition: AckDisposition::Unspecified,
            attachment: None,
            published_generation: None,
        });
        Ok(owned)
    }
}
impl Drop for NativeOwnedOutputDto {
    fn drop(&mut self) {
        if std::thread::panicking() {
            std::mem::forget(self.value.take());
            std::mem::forget(self.payment.take());
            return;
        }
        drop(self.value.take());
        drop(self.payment.take());
    }
}
impl NativeSessionCandidate {
    pub(in crate::host) fn returned_dto(
        &self,
        permit: &NativeResultCopyPermit,
    ) -> Result<NativeOwnedOutputDto, SelectedHostError> {
        let original = permit.original();
        let attachment = &self
            .record
            .as_ref()
            .expect("one paid Session candidate")
            .presentation
            .attachment;
        let bytes = sum([
            Layout::new::<FormatResultReceipt>().size(),
            attachment_quote(attachment)?,
        ])?;
        let layout = Layout::from_size_align(bytes, Layout::new::<FormatResultReceipt>().align())
            .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        let payment = original
            .reserve_retained_current(layout, 0)
            .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        let mut owned = NativeOwnedOutputDto {
            value: None,
            payment: Some(payment),
        };
        // Canonical payment never finances this independent returned copy.
        owned.value = Some(FormatResultReceipt {
            disposition: AckDisposition::Unspecified,
            attachment: Some(attachment.clone()),
            published_generation: None,
        });
        Ok(owned)
    }
}
impl JobRef<'_> {
    pub(in crate::host) fn native_session_candidate(
        &self,
        owner: &Workbench,
        permit: &NativeResultCopyPermit,
        reference: &ResultReference,
        worker_session: &str,
    ) -> Result<NativeSessionCandidate, SelectedHostError> {
        let funding = self
            .funding()
            .ok_or_else(|| funding_error(SelectedHostErrorCode::InvalidAuthority))?;
        if !self.native_result_issuer_current(owner)?
            || !permit.matches_actual(&owner.window_id, self.id(), funding, &self.route.connection)
            || self.native_result_source_quote(owner, reference)?.is_none()
            || self.route.declaration.class != OperationClassV1::Open
            || self.capture.is_some()
            || self
                .source
                .as_ref()
                .is_none_or(|source| !source.native_reader_clone_is_shallow())
            || !valid_wire_id(worker_session, 128)
        {
            return Err(funding_error(SelectedHostErrorCode::InvalidAuthority));
        }
        let original = permit.original();
        let target = self
            .route
            .declaration
            .opened_target_kind
            .as_ref()
            .ok_or_else(|| funding_error(SelectedHostErrorCode::InvalidCatalog))?;
        let source = self
            .source
            .as_ref()
            .ok_or_else(|| funding_error(SelectedHostErrorCode::InvalidAuthority))?;
        // Exhaustive actual canonical graph: SAME existing State slot, route
        // backings, separate target, two handles, Job/worker Session, presentation.
        let bytes = sum([
            Layout::new::<super::native_records::NativeStoredSession>().size(),
            super::native_route::deep_copy_bytes(&self.route)?,
            target.as_str().len(),
            HANDLE_BYTES,
            HANDLE_BYTES,
            self.id().len(),
            worker_session.len(),
            self.route.worker.worker_group_id.len(),
            self.route.worker.entry_reference.len(),
            self.route.worker.epoch_reference.len(),
            source.source_reference().len(),
        ])?;
        let payment = CopyPayment::from_current(original, bytes)?;
        let mut candidate = NativeSessionCandidate {
            id: None,
            record: None,
            payment: Some(payment),
        };
        let mut random = [0u8; 18];
        getrandom::fill(&mut random)
            .map_err(|_| funding_error(SelectedHostErrorCode::WorkerFailure))?;
        let mut handle = String::with_capacity(HANDLE_BYTES);
        handle.push_str(HANDLE_PREFIX);
        handle.push('-');
        const HEX: &[u8; 16] = b"0123456789abcdef";
        for byte in random {
            handle.push(char::from(HEX[usize::from(byte >> 4)]));
            handle.push(char::from(HEX[usize::from(byte & 15)]));
        }
        candidate.id = Some(handle);
        let attachment = HostSessionAttachment {
            session_handle: candidate.id.as_ref().expect("paid exact id").clone(),
            worker: self.route.worker.clone(),
            source_reference: source.source_reference().into(),
            source_access: HostSessionSourceAccess::Direct,
        };
        candidate.record = Some(SessionRecord {
            route: self.route.clone(),
            target_kind: target.clone(),
            worker_session_id: worker_session.into(),
            opening_job_id: self.id().into(),
            source: source.clone(),
            capture: None,
            native_open_job: Some(self.channel_job.clone()),
            hdfs_funding: None,
            presentation: SessionPresentationRecord {
                attachment,
                state: SessionPresentationState::Live,
                file_references: 1,
                run_references: 0,
            },
        });
        Ok(candidate)
    }
}
impl NativeSessionCandidate {
    pub(super) fn record(&self) -> &SessionRecord {
        self.record.as_ref().expect("one paid canonical candidate")
    }
    pub(super) fn belongs_to(&self, original: &OperationAccount) -> bool {
        self.payment
            .as_ref()
            .is_some_and(|payment| payment.belongs_to(original))
    }
    pub(super) fn into_stored(mut self) -> super::native_records::NativeStoredSession {
        super::native_records::NativeStoredSession {
            id: self.id.take().expect("paid exact id"),
            record: self.record.take(),
            _payment: self.payment.take(),
        }
    }
}

/// Independent new-call presentation DTO. It cannot escape as an unfinanced
/// plain value; child Strings die before its exact current loan.
pub(in crate::host) struct NativeOwnedSessionPresentation {
    value: Option<crate::host_api::SessionPresentationResponse>,
    payment: Option<CurrentNativeLoan>,
}
impl NativeOwnedSessionPresentation {
    // Production calls this private copier only after actual canonical source
    // and per-call permit validation. Financial fixtures confer no Source.
    fn copy_from(
        original: &OperationAccount,
        presentation: &SessionPresentationRecord,
        state: SessionPresentationState,
    ) -> Result<Self, SelectedHostError> {
        if presentation.attachment.source_access != HostSessionSourceAccess::Direct {
            return Err(funding_error(SelectedHostErrorCode::InvalidAuthority));
        }
        let attachment = &presentation.attachment;
        // The finite integer writer's explicit ten-byte working span is also
        // paid before construction and retained through the actual writer.
        let bytes = sum([
            Layout::new::<crate::host_api::SessionPresentationResponse>().size(),
            Layout::new::<[u8; 10]>().size(),
            attachment.worker.worker_group_id.len(),
            attachment.worker.entry_reference.len(),
            attachment.worker.epoch_reference.len(),
            attachment.source_reference.len(),
        ])?;
        let layout = Layout::from_size_align(
            bytes,
            Layout::new::<crate::host_api::SessionPresentationResponse>().align(),
        )
        .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        let payment = original
            .reserve_retained_current(layout, 0)
            .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        let mut result = NativeOwnedSessionPresentation {
            value: None,
            payment: Some(payment),
        };
        result.value = Some(crate::host_api::SessionPresentationResponse {
            state,
            worker: attachment.worker.clone(),
            source_reference: attachment.source_reference.clone(),
            source_access: HostSessionSourceAccess::Direct,
            file_references: presentation.file_references,
            run_references: presentation.run_references,
        });
        Ok(result)
    }
    pub(in crate::host) fn borrow(&self) -> &crate::host_api::SessionPresentationResponse {
        self.value
            .as_ref()
            .expect("one paid Session presentation DTO")
    }
}
impl Drop for NativeOwnedSessionPresentation {
    fn drop(&mut self) {
        if std::thread::panicking() {
            std::mem::forget(self.value.take());
            std::mem::forget(self.payment.take());
            return;
        }
        drop(self.value.take());
        drop(self.payment.take());
    }
}
impl super::native_records::SessionRef<'_> {
    pub(in crate::host) fn requires_native_output_custody(&self) -> bool {
        matches!(self, Self::Native { .. })
    }
    pub(in crate::host) fn paid_native_presentation(
        &self,
        owner: &Workbench,
        permit: &NativeResultCopyPermit,
    ) -> Result<NativeOwnedSessionPresentation, SelectedHostError> {
        let Self::Native { funding, .. } = self else {
            return Err(funding_error(SelectedHostErrorCode::InvalidAuthority));
        };
        if !permit.matches_actual(
            &owner.window_id,
            &self.opening_job_id,
            funding,
            &self.route.connection,
        ) || self.source.source_reference() != funding.identity().source
            || self.presentation.attachment.source_access != HostSessionSourceAccess::Direct
        {
            return Err(funding_error(SelectedHostErrorCode::OwnerMismatch));
        }
        NativeOwnedSessionPresentation::copy_from(
            permit.original(),
            &self.presentation,
            if self.route.connection.is_live() {
                self.presentation.state
            } else {
                SessionPresentationState::Lost
            },
        )
    }
}

#[cfg(all(test, not(feature = "storage-browser-measurements")))]
mod actual_presentation_copy_tests {
    use super::*;
    use crate::hdfs_account::HdfsAggregate;
    use crate::retained_ingress_allocator as system;
    fn fixture() -> SessionPresentationRecord {
        SessionPresentationRecord {
            attachment: HostSessionAttachment {
                session_handle: "session-handle-fixture".into(),
                worker: WorkerPresentationBinding {
                    worker_group_id: "worker-group-fixture".into(),
                    entry_reference: "entry-fixture".into(),
                    epoch_reference: "epoch-fixture".into(),
                },
                source_reference: "source-fixture".into(),
                source_access: HostSessionSourceAccess::Direct,
            },
            state: SessionPresentationState::Live,
            file_references: 1,
            run_references: 0,
        }
    }
    fn actual_children(dto: &NativeOwnedSessionPresentation) -> [(usize, Layout); 4] {
        let dto = dto.borrow();
        [
            &dto.worker.worker_group_id,
            &dto.worker.entry_reference,
            &dto.worker.epoch_reference,
            &dto.source_reference,
        ]
        .map(|text| {
            (
                text.as_ptr() as usize,
                Layout::array::<u8>(text.capacity()).unwrap(),
            )
        })
    }
    #[test]
    fn actual_two_returned_dtos_have_independent_currents_and_systemfree_before_each_real_credit() {
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        let source = fixture();
        let aggregate = HdfsAggregate::global();
        let a = aggregate
            .begin_host_operation(Instant::now() + Duration::from_secs(15))
            .unwrap();
        let b = aggregate
            .begin_host_operation(Instant::now() + Duration::from_secs(15))
            .unwrap();
        let a_base = a.snapshot().live;
        let b_base = b.snapshot().live;
        let first = NativeOwnedSessionPresentation::copy_from(&a, &source, source.state).unwrap();
        let second =
            NativeOwnedSessionPresentation::copy_from(&b, &source, SessionPresentationState::Lost)
                .unwrap();
        assert!(first.payment.as_ref().unwrap().belongs_to(&a));
        assert!(!first.payment.as_ref().unwrap().belongs_to(&b));
        assert!(second.payment.as_ref().unwrap().belongs_to(&b));
        for (left, right) in actual_children(&first)
            .into_iter()
            .zip(actual_children(&second))
        {
            assert_ne!(left.0, right.0);
        }
        let b_held = b.snapshot().live;
        a.close_admission();
        b.close_admission();
        system::watch_all(&actual_children(&first));
        system::watch_current_loan_credit(&a);
        drop(first); // Actual production DTO Drop and actual CurrentNativeLoan Drop.
        system::finish_current_loan_credit_watch();
        assert_eq!(a.snapshot().live, a_base);
        assert_eq!(
            b.snapshot().live,
            b_held,
            "another returned DTO keeps its independent current debt"
        );
        assert_eq!(
            second.borrow().source_reference,
            source.attachment.source_reference
        );
        assert_eq!(second.borrow().state, SessionPresentationState::Lost);
        system::watch_all(&actual_children(&second));
        system::watch_current_loan_credit(&b);
        drop(second);
        system::finish_current_loan_credit_watch();
        assert_eq!(b.snapshot().live, b_base);
    }
    #[test]
    fn actual_closed_current_refuses_the_real_dto_copier_before_any_constructor() {
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        let source = fixture();
        let original = HdfsAggregate::global()
            .begin_host_operation(Instant::now() + Duration::from_secs(15))
            .unwrap();
        let baseline = original.snapshot().live;
        original.close_admission();
        let before = system::allocations();
        assert!(
            NativeOwnedSessionPresentation::copy_from(&original, &source, source.state).is_err()
        );
        assert_eq!(
            system::allocations(),
            before,
            "no DTO child/working/error allocation on original refusal"
        );
        assert_eq!(original.snapshot().live, baseline);
    }
}
