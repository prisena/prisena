//! Fallible copies of the actual native record graph. The private custody is
//! issued by the real Task/Job/Window/source path. A readonly metadata original
//! cannot construct it. Each copy obtains new original permits before Clone;
//! neither the custody nor its loans keep a joined Task-count debt alive.
use super::native_records::{JobRef, SessionRef};
use super::*;
use crate::hdfs_account::reading::OriginalReaderHostTask;
use prisena_format_plugin_contract::grpc_wire as w;
use std::ops::Deref;

pub(super) struct NativeRecordCustody {
    original: OperationAccount,
    sequence: u64,
    source_epoch: u64,
    connection: std::sync::Weak<WorkerConnection>,
}
impl NativeRecordCustody {
    pub(super) fn matches_native_source(
        &self,
        sequence: u64,
        connection: &Arc<WorkerConnection>,
    ) -> bool {
        self.sequence == sequence
            && std::sync::Weak::ptr_eq(&self.connection, &Arc::downgrade(connection))
    }

    pub(super) fn issue(
        task: &OriginalReaderHostTask,
        funding: &HdfsOpenFundingOwner,
        prepared: &PreparedHostJob,
        route: &RoutedOperation,
    ) -> Result<Self, SelectedHostError> {
        task.checkpoint()
            .map_err(|_| funding_error(SelectedHostErrorCode::InvalidState))?;
        if !task.belongs_to(funding.0.original_job()) {
            return Err(funding_error(SelectedHostErrorCode::OwnerMismatch));
        }
        let state = funding.0.state()?;
        let Phase::Prepared {
            sequence,
            worker,
            epoch,
        } = &state.phase
        else {
            return Err(funding_error(SelectedHostErrorCode::InvalidState));
        };
        if state.stopped
            || *sequence != prepared.sequence()
            || !prepared.belongs_to_connection(&route.connection)
            || !std::sync::Weak::ptr_eq(worker, &Arc::downgrade(&route.connection))
            || route.connection.process_epoch() != Some(epoch.as_str())
        {
            return Err(funding_error(SelectedHostErrorCode::OwnerMismatch));
        }
        Ok(Self {
            original: task.original().clone(),
            sequence: *sequence,
            source_epoch: identity::correlation(funding.identity()).source_epoch(),
            connection: Arc::downgrade(&route.connection),
        })
    }
    fn reserve(&self, quote: CopyQuote) -> Result<CopyPayment, SelectedHostError> {
        // reserve_* preserves the SAME original cap/deadline/closed fence.
        // No replacement Task/account or post-cancellation credit exists.
        self.original
            .checkpoint()
            .map_err(|_| funding_error(SelectedHostErrorCode::InvalidState))?;
        let wire = self
            .original
            .reserve_ipc_owned(quote.ipc)
            .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        let owned = self
            .original
            .reserve_owned(
                quote
                    .bytes
                    .checked_sub(quote.ipc)
                    .ok_or_else(|| funding_error(SelectedHostErrorCode::InvalidState))?,
            )
            .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        Ok(CopyPayment {
            wire: Some(wire),
            owned: Some(owned),
            original: Some(self.original.clone()),
        })
    }
    pub(super) fn prepare_record(
        &self,
        route: &RoutedOperation,
        open: &str,
        policy_bytes: usize,
        host_id_bytes: usize,
    ) -> Result<CopyPayment, SelectedHostError> {
        let _work = self
            .original
            .reserve_owned(copy_quote_work_bytes()?)
            .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        let mut quote = CopyQuote::new::<PreparedRecord>();
        // PreparedRecord and the existing Opening's bound Box each own a
        // separate route. No source/connection/Task graph is deep-copied.
        quote.route(route)?;
        quote.route(route)?;
        quote.add(Layout::new::<RoutedOperation>().size())?;
        for bytes in [open.len(), policy_bytes, host_id_bytes] {
            quote.add(bytes)?;
        }
        self.reserve(quote)
    }
    pub(super) fn submit_record(
        &self,
        record: &PreparedRecord,
        worker_job_id: &str,
    ) -> Result<CopyPayment, SelectedHostError> {
        let _work = self
            .original
            .reserve_owned(copy_quote_work_bytes()?)
            .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        if record.worker_session_id.is_some()
            || record.session_handle.is_some()
            || record.query_settings.is_some()
            || record.generation.is_some()
            || record.capture.is_some()
        {
            return Err(funding_error(SelectedHostErrorCode::InvalidAuthority));
        }
        if record.prepared.sequence() != self.sequence {
            return Err(funding_error(SelectedHostErrorCode::OwnerMismatch));
        }
        CopyQuote::source(record.source.as_ref())?;
        let mut quote = CopyQuote::new::<super::native_records::NativeStoredJob>();
        quote.route(&record.route)?;
        quote.text(worker_job_id)?;
        quote.text(&record.job_policy_revision)?;
        quote.optional_text(&record.open_request_id)?;
        // Actual stored id, the existing opening's Job id and the dispatch's
        // returned id are three independently copied String backings.
        for _ in 0..3 {
            quote.text(&record.host_job_id)?;
        }
        let gate = Layout::new::<[usize; 2]>()
            .extend(Layout::new::<Mutex<()>>())
            .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?
            .0
            .pad_to_align();
        quote.add(gate.size())?;
        quote.add(MUTEX_BACKING_BYTES)?;
        self.reserve(quote)
    }
}
pub(in crate::host) struct CopyPayment {
    wire: Option<Permit>,
    owned: Option<Permit>,
    original: Option<OperationAccount>,
}
impl CopyPayment {
    pub(super) fn from_current(
        original: &OperationAccount,
        bytes: usize,
    ) -> Result<Self, SelectedHostError> {
        let owned = original
            .reserve_owned(bytes)
            .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        Ok(Self {
            wire: None,
            owned: Some(owned),
            original: Some(original.clone()),
        })
    }
    pub(super) fn belongs_to(&self, original: &OperationAccount) -> bool {
        self.owned
            .as_ref()
            .is_some_and(|loan| loan.belongs_to(original))
    }
}
impl Drop for CopyPayment {
    fn drop(&mut self) {
        if std::thread::panicking() {
            if let Some(original) = &self.original {
                original.close_admission();
            }
            std::mem::forget(self.wire.take());
            std::mem::forget(self.owned.take());
            std::mem::forget(self.original.take());
            return;
        }
        drop(self.wire.take());
        drop(self.owned.take());
        drop(self.original.take());
    }
}
pub(in crate::host) struct OwnedJobRecord {
    record: Option<JobRecord>,
    payment: Option<CopyPayment>,
}
impl Deref for OwnedJobRecord {
    type Target = JobRecord;
    fn deref(&self) -> &JobRecord {
        self.record.as_ref().expect("one copied record")
    }
}
impl OwnedJobRecord {
    pub(in crate::host) fn prepay_native_session(
        &self,
        owner: &Workbench,
        worker_session_id: &str,
        handle: &str,
        job_id: &str,
    ) -> Result<Option<(HdfsOpenFundingOwner, CopyPayment)>, SelectedHostError> {
        if self.payment.is_none() {
            return Ok(None);
        }
        let funding = self
            .hdfs_funding
            .as_ref()
            .ok_or_else(|| funding_error(SelectedHostErrorCode::OwnerMismatch))?;
        let state = funding.0.state()?;
        native_copy_current(owner, funding, &state, &self.route.connection)?;
        if state
            .native_job
            .as_ref()
            .is_none_or(|job| job.id != job_id || job.record.is_none())
            || state.native_session.is_some()
        {
            return Err(funding_error(SelectedHostErrorCode::RequestConflict));
        }
        let custody = state
            .native_record_custody
            .as_ref()
            .ok_or_else(|| funding_error(SelectedHostErrorCode::InvalidState))?;
        let _work = custody
            .original
            .reserve_owned(copy_quote_work_bytes()?)
            .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        let mut quote = CopyQuote::new::<super::native_records::NativeStoredSession>();
        quote.route(&self.route)?;
        quote.text(
            self.route
                .declaration
                .opened_target_kind
                .as_ref()
                .ok_or_else(|| funding_error(SelectedHostErrorCode::InvalidCatalog))?
                .as_str(),
        )?;
        // Stored id + canonical presentation handle are separate allocations.
        quote.text(handle)?;
        quote.text(handle)?;
        quote.text(job_id)?;
        quote.text(worker_session_id)?;
        let WorkerPresentationBinding {
            worker_group_id,
            entry_reference,
            epoch_reference,
        } = &self.route.worker;
        for text in [worker_group_id, entry_reference, epoch_reference] {
            quote.text(text)?;
        }
        quote.text(
            self.source
                .as_ref()
                .ok_or_else(|| funding_error(SelectedHostErrorCode::InvalidAuthority))?
                .source_reference(),
        )?;
        let payment = custody.reserve(quote)?;
        drop(state);
        Ok(Some((funding.clone(), payment)))
    }
}
impl Drop for OwnedJobRecord {
    fn drop(&mut self) {
        if std::thread::panicking() {
            std::mem::forget(self.record.take());
            std::mem::forget(self.payment.take());
            return;
        }
        let record = self.record.take();
        if let Err(panic) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(record)))
        {
            std::mem::forget(self.payment.take());
            std::panic::resume_unwind(panic);
        }
        drop(self.payment.take());
    }
}
pub(in crate::host) struct OwnedSessionRecord {
    record: Option<SessionRecord>,
    payment: Option<CopyPayment>,
}
impl Deref for OwnedSessionRecord {
    type Target = SessionRecord;
    fn deref(&self) -> &SessionRecord {
        self.record.as_ref().expect("one copied Session")
    }
}
impl OwnedSessionRecord {
    pub(in crate::host) fn into_ordinary(mut self) -> Result<SessionRecord, SelectedHostError> {
        if self.payment.is_some() {
            return Err(funding_error(SelectedHostErrorCode::InvalidAuthority));
        }
        Ok(self.record.take().expect("one ordinary copied Session"))
    }
}
impl Drop for OwnedSessionRecord {
    fn drop(&mut self) {
        if std::thread::panicking() {
            std::mem::forget(self.record.take());
            std::mem::forget(self.payment.take());
            return;
        }
        let record = self.record.take();
        if let Err(panic) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(record)))
        {
            std::mem::forget(self.payment.take());
            std::panic::resume_unwind(panic);
        }
        drop(self.payment.take());
    }
}

#[derive(Clone, Copy)]
struct CopyQuote {
    bytes: usize,
    ipc: usize,
}
impl CopyQuote {
    fn new<T>() -> Self {
        Self {
            bytes: std::mem::size_of::<T>(),
            ipc: 0,
        }
    }
    fn add(&mut self, bytes: usize) -> Result<(), SelectedHostError> {
        self.bytes = self
            .bytes
            .checked_add(bytes)
            .ok_or_else(|| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        Ok(())
    }
    fn text(&mut self, text: &str) -> Result<(), SelectedHostError> {
        self.add(text.len())
    }
    fn optional_text(&mut self, text: &Option<String>) -> Result<(), SelectedHostError> {
        if let Some(text) = text {
            self.text(text)?;
        }
        Ok(())
    }
    fn bytes(&mut self, bytes: &[u8]) -> Result<(), SelectedHostError> {
        self.add(bytes.len())
    }
    fn optional_bytes(&mut self, bytes: &Option<Vec<u8>>) -> Result<(), SelectedHostError> {
        if let Some(bytes) = bytes {
            self.bytes(bytes)?;
        }
        Ok(())
    }
    fn route(&mut self, route: &RoutedOperation) -> Result<(), SelectedHostError> {
        self.add(super::native_route::deep_copy_bytes(route)?)
    }
    fn context(&mut self, context: &w::CallContext) -> Result<(), SelectedHostError> {
        let w::CallContext {
            worker_epoch,
            connection_epoch: _,
        } = context;
        self.optional_text(worker_epoch)
    }
    fn job_id(&mut self, job: &w::JobReference) -> Result<(), SelectedHostError> {
        let w::JobReference { job_id } = job;
        self.optional_text(job_id)
    }
    fn reference(&mut self, result: &ResultReference) -> Result<(), SelectedHostError> {
        self.reference_operand(result, true)
    }
    fn reference_operand(
        &mut self,
        result: &ResultReference,
        include_policy: bool,
    ) -> Result<(), SelectedHostError> {
        let ResultReference {
            context,
            job,
            result_id,
            encoded_bytes: _,
            object_sha256,
            published_session,
            call_policy,
            query_run_envelope_json,
            generation_result_envelope_json,
            evidence_segment,
        } = result;
        if let Some(context) = context {
            self.context(context)?;
        }
        if let Some(job) = job {
            self.job_id(job)?;
        }
        self.optional_text(result_id)?;
        self.bytes(object_sha256)?;
        if let Some(w::SessionReference { session_id }) = published_session {
            self.optional_text(session_id)?;
        }
        if include_policy
            && let Some(w::CallPolicySnapshot {
                settings_revision,
                policy_schema_sha256,
                values,
            }) = call_policy
        {
            self.optional_text(settings_revision)?;
            self.optional_text(policy_schema_sha256)?;
            self.add(
                Layout::array::<w::PolicyValue>(values.len())
                    .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?
                    .size(),
            )?;
            for w::PolicyValue { key, value } in values {
                self.optional_text(key)?;
                match value {
                    Some(
                        w::policy_value::Value::Decimal(text) | w::policy_value::Value::Text(text),
                    ) => self.text(text)?,
                    Some(
                        w::policy_value::Value::UnsignedInteger(_)
                        | w::policy_value::Value::Boolean(_)
                        | w::policy_value::Value::Unset(_),
                    )
                    | None => {}
                }
            }
        }
        self.optional_bytes(query_run_envelope_json)?;
        self.optional_bytes(generation_result_envelope_json)?;
        if let Some(w::EvidenceSegmentReference {
            encoded_bytes: _,
            chunks: _,
            segment_sha256,
        }) = evidence_segment
        {
            self.bytes(segment_sha256)?;
        }
        Ok(())
    }
    fn snapshot(&mut self, snapshot: &JobSnapshot) -> Result<(), SelectedHostError> {
        let JobSnapshot {
            job,
            state: _,
            result_disposition: _,
            progress,
            failure,
            result,
            credential_request,
            job_policy_revision,
            admission_policy_revision,
            generation_output_disposition: _,
            worker_timing,
            reader_readiness,
        } = snapshot;
        if let Some(job) = job {
            self.job_id(job)?;
        }
        if let Some(w::JobProgress {
            phase,
            completed,
            total,
            current_table,
            current_format,
            acknowledged_rows: _,
            completed_outputs: _,
            total_outputs: _,
        }) = progress
        {
            for text in [phase, completed, total, current_table, current_format] {
                self.optional_text(text)?;
            }
        }
        if let Some(w::JobFailure {
            code,
            subject,
            diagnostic,
            detail_omitted: _,
        }) = failure
        {
            self.optional_text(code)?;
            self.optional_text(subject)?;
            if let Some(w::OperationDiagnostic {
                stage: _,
                message,
                truncated: _,
            }) = diagnostic
            {
                self.text(message)?;
            }
        }
        if let Some(result) = result {
            self.reference(result)?;
        }
        if let Some(w::CredentialRequest {
            job,
            readiness_nonce,
            source_reference,
            connection_revision,
        }) = credential_request
        {
            if let Some(job) = job {
                self.job_id(job)?;
            }
            for text in [readiness_nonce, source_reference, connection_revision] {
                self.optional_text(text)?;
            }
        }
        if let Some(w::WorkerJobTiming {
            execution_micros: _,
            finalization_micros: _,
            private_result_bytes: _,
            open_source_micros: _,
            open_read_micros: _,
            open_decode_micros: _,
            open_capture_micros: _,
            open_document_micros: _,
            query_queue_wait_micros: _,
            query_plan_micros: _,
            query_execute_micros: _,
            query_encode_micros: _,
            query_metrics_micros: _,
        }) = worker_timing
        {}
        self.optional_text(job_policy_revision)?;
        self.optional_text(admission_policy_revision)?;
        if let Some(w::ReaderReadiness {
            job,
            readiness_nonce,
            source_reference,
            connection_revision,
            worker_epoch,
            source_readiness,
            witness_fingerprint,
            metadata_profile_digest,
            requirements,
        }) = reader_readiness
        {
            if let Some(job) = job {
                self.job_id(job)?;
            }
            for text in [source_reference, connection_revision, worker_epoch] {
                self.optional_text(text)?;
            }
            for bytes in [
                readiness_nonce,
                source_readiness,
                witness_fingerprint,
                metadata_profile_digest,
            ] {
                self.bytes(bytes)?;
            }
            if let Some(w::ReaderFormatRequirements {
                execution_profile_digest,
                planning_bytes: _,
                working_bytes: _,
                quarantine_bytes: _,
                control_bytes: _,
                control_ipc_bytes: _,
                output_ipc_bytes: _,
            }) = requirements
            {
                self.bytes(execution_profile_digest)?;
            }
        }
        Ok(())
    }
    fn result(&mut self, result: &HostJobResult) -> Result<(), SelectedHostError> {
        let HostJobResult {
            reference,
            private_result,
            query_run,
            generation_result,
        } = result;
        if query_run.is_some() || generation_result.is_some() {
            return Err(funding_error(SelectedHostErrorCode::InvalidAuthority));
        }
        self.reference(reference)?;
        self.bytes(private_result)?;
        self.ipc = self
            .ipc
            .checked_add(private_result.len())
            .ok_or_else(|| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        Ok(())
    }
    fn source(source: Option<&DelegatedSource>) -> Result<(), SelectedHostError> {
        // Only the actual retained Reader variant is shallow. A new source
        // family must provide its own complete quote before this copier.
        if source.is_none_or(|source| !source.native_reader_clone_is_shallow()) {
            return Err(funding_error(SelectedHostErrorCode::InvalidAuthority));
        }
        Ok(())
    }
    fn job(record: &JobRecord) -> Result<Self, SelectedHostError> {
        // Exhaustive owning graph. All accepted optional non-native families
        // remain rejected instead of guessing their hidden allocations.
        let JobRecord {
            #[cfg(target_os = "macos")]
                native_metadata: _,
            #[cfg(all(feature = "hdfs-reader-test-barriers", target_os = "macos"))]
                reader_test_controller: _,
            worker_job_id,
            route,
            channel_job: _,
            settled: _,
            terminal_observed_at: _,
            last_snapshot,
            generation_publication_fenced: _,
            fetched_result,
            evidence,
            result_validated: _,
            result_settled: _,
            settlement_in_flight: _,
            settlement_gate: _,
            worker_session_id,
            session_handle,
            open_request_id,
            pending_session_handle,
            source,
            credential_readiness,
            query_settings,
            job_policy_revision,
            job_policy: _,
            generation,
            capture,
            hdfs_funding: _,
        } = record;
        if evidence.is_some()
            || query_settings.is_some()
            || generation.is_some()
            || capture.is_some()
        {
            return Err(funding_error(SelectedHostErrorCode::InvalidAuthority));
        }
        Self::source(source.as_ref())?;
        let mut quote = Self::new::<OwnedJobRecord>();
        quote.add(std::mem::size_of::<JobRecord>())?;
        quote.route(route)?;
        quote.text(worker_job_id)?;
        quote.text(job_policy_revision)?;
        for text in [
            worker_session_id,
            session_handle,
            open_request_id,
            pending_session_handle,
        ] {
            quote.optional_text(text)?;
        }
        match credential_readiness {
            CredentialReadiness::Unclaimed => {}
            CredentialReadiness::Resolving(text) | CredentialReadiness::Answered(text) => {
                quote.text(text)?
            }
        }
        if let Some(snapshot) = last_snapshot {
            quote.snapshot(snapshot)?;
        }
        if let Some(result) = fetched_result {
            quote.result(result)?;
        }
        Ok(quote)
    }
    fn session(record: &SessionRecord) -> Result<Self, SelectedHostError> {
        let SessionRecord {
            route,
            target_kind,
            worker_session_id,
            opening_job_id,
            source,
            presentation,
            capture,
            native_open_job: _,
            hdfs_funding: _,
        } = record;
        if capture.is_some() {
            return Err(funding_error(SelectedHostErrorCode::InvalidAuthority));
        }
        Self::source(Some(source))?;
        let mut quote = Self::new::<OwnedSessionRecord>();
        quote.add(std::mem::size_of::<SessionRecord>())?;
        quote.route(route)?;
        quote.text(target_kind.as_str())?;
        quote.text(worker_session_id)?;
        quote.text(opening_job_id)?;
        let SessionPresentationRecord {
            attachment,
            state: _,
            file_references: _,
            run_references: _,
        } = presentation;
        let HostSessionAttachment {
            session_handle,
            worker,
            source_reference,
            source_access: _,
        } = attachment;
        quote.text(session_handle)?;
        quote.text(source_reference)?;
        let WorkerPresentationBinding {
            worker_group_id,
            entry_reference,
            epoch_reference,
        } = worker;
        for text in [worker_group_id, entry_reference, epoch_reference] {
            quote.text(text)?;
        }
        Ok(quote)
    }
}

impl JobRef<'_> {
    pub(in crate::host) fn native_result_issuer_current(
        &self,
        owner: &Workbench,
    ) -> Result<bool, SelectedHostError> {
        let Self::Native { funding, state } = self else {
            return Ok(false);
        };
        native_copy_current(owner, funding, state, &self.route.connection)?;
        Ok(true)
    }

    /// Private custody/source proof precedes NEW per-call admission. Echoed
    /// Job IDs and readonly Original account views cannot issue this proof.
    pub(in crate::host) fn native_result_source_quote(
        &self,
        owner: &Workbench,
        reference: &ResultReference,
    ) -> Result<Option<usize>, SelectedHostError> {
        let Self::Native { funding, state } = self else {
            return Ok(None);
        };
        native_copy_current(owner, funding, state, &self.route.connection)?;
        let actual = state
            .native_job
            .as_ref()
            .ok_or_else(|| funding_error(SelectedHostErrorCode::OwnerMismatch))?;
        if actual.id != self.id()
            || self.open_request_id.as_deref() != Some(funding.identity().open.as_str())
            || self
                .source
                .as_ref()
                .is_none_or(|source| source.source_reference() != funding.identity().source)
            || self.worker_job_id
                != reference
                    .job
                    .as_ref()
                    .and_then(|job| job.job_id.as_deref())
                    .unwrap_or_default()
            || self.result_settled
        {
            return Err(funding_error(SelectedHostErrorCode::OwnerMismatch));
        }
        let mut quote = CopyQuote { bytes: 0, ipc: 0 };
        quote.reference(reference)?;
        Ok(Some(quote.bytes))
    }
    pub(in crate::host) fn copy_for(
        &self,
        owner: &Workbench,
    ) -> Result<OwnedJobRecord, SelectedHostError> {
        match self {
            Self::Ordinary { record, .. } => Ok(OwnedJobRecord {
                record: Some((*record).clone()),
                payment: None,
            }),
            Self::Native { funding, state } => {
                native_copy_current(owner, funding, state, &self.route.connection)?;
                let custody = state
                    .native_record_custody
                    .as_ref()
                    .ok_or_else(|| funding_error(SelectedHostErrorCode::InvalidState))?;
                let _work = custody
                    .original
                    .reserve_owned(copy_quote_work_bytes()?)
                    .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
                let quote = CopyQuote::job(self)?;
                let payment = custody.reserve(quote)?;
                let mut owned = OwnedJobRecord {
                    record: None,
                    payment: Some(payment),
                };
                let mut record = self.deref().clone();
                record.hdfs_funding = Some((*funding).clone());
                #[cfg(target_os = "macos")]
                {
                    record.native_metadata =
                        self.native_metadata().map(|native| NativeMetadataRecord {
                            funding: (*funding).clone(),
                            sequence: native.sequence,
                            close: native.close.cloned(),
                        });
                }
                owned.record = Some(record);
                Ok(owned)
            }
        }
    }
}

pub(super) fn native_receipt_reference_quote(
    reference: &ResultReference,
) -> Result<usize, SelectedHostError> {
    let mut quote = CopyQuote { bytes: 0, ipc: 0 };
    // Replay reconstructs the actual selected policy with its separate exact
    // seven-layout loan; the Ref copy itself never clones that policy graph.
    quote.reference_operand(reference, false)?;
    Ok(quote.bytes)
}
impl SessionRef<'_> {
    pub(in crate::host) fn copy_for(
        &self,
        owner: &Workbench,
    ) -> Result<OwnedSessionRecord, SelectedHostError> {
        match self {
            Self::Ordinary(record) => Ok(OwnedSessionRecord {
                record: Some((*record).clone()),
                payment: None,
            }),
            Self::Native { funding, state } => {
                native_copy_current(owner, funding, state, &self.route.connection)?;
                let custody = state
                    .native_record_custody
                    .as_ref()
                    .ok_or_else(|| funding_error(SelectedHostErrorCode::InvalidState))?;
                let _work = custody
                    .original
                    .reserve_owned(copy_quote_work_bytes()?)
                    .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
                let payment = custody.reserve(CopyQuote::session(self)?)?;
                let mut owned = OwnedSessionRecord {
                    record: None,
                    payment: Some(payment),
                };
                let mut record = self.deref().clone();
                record.hdfs_funding = Some((*funding).clone());
                owned.record = Some(record);
                Ok(owned)
            }
        }
    }
}
fn native_copy_current(
    owner: &Workbench,
    funding: &HdfsOpenFundingOwner,
    state: &State,
    connection: &Arc<WorkerConnection>,
) -> Result<(), SelectedHostError> {
    if owner.closed.load(Ordering::Acquire)
        || owner.window_id != funding.identity().window
        || state.stopped
    {
        return Err(funding_error(SelectedHostErrorCode::InvalidState));
    }
    let Phase::Submitted { worker, epoch, .. } = &state.phase else {
        return Err(funding_error(SelectedHostErrorCode::InvalidState));
    };
    let custody = state
        .native_record_custody
        .as_ref()
        .ok_or_else(|| funding_error(SelectedHostErrorCode::InvalidState))?;
    let Phase::Submitted { sequence, .. } = &state.phase else {
        unreachable!("checked submitted phase");
    };
    if custody.sequence != *sequence
        || custody.source_epoch != identity::correlation(funding.identity()).source_epoch()
        || !std::sync::Weak::ptr_eq(&custody.connection, &Arc::downgrade(connection))
    {
        return Err(funding_error(SelectedHostErrorCode::OwnerMismatch));
    }
    if !connection.is_live()
        || connection.process_epoch() != Some(epoch.as_str())
        || worker
            .upgrade()
            .is_none_or(|actual| !Arc::ptr_eq(&actual, connection))
    {
        return Err(funding_error(SelectedHostErrorCode::WorkerEpochFailed));
    }
    Ok(())
}

impl HdfsOpenFundingOwner {
    pub(in crate::host) fn install_native_session(
        &self,
        id: String,
        mut record: SessionRecord,
        payment: CopyPayment,
    ) -> Result<(), SelectedHostError> {
        let mut state = self.0.state()?;
        if state.stopped || state.native_session.is_some() {
            return Err(funding_error(SelectedHostErrorCode::RequestConflict));
        }
        state
            .native_record_custody
            .as_ref()
            .ok_or_else(|| funding_error(SelectedHostErrorCode::InvalidState))?
            .original
            .checkpoint()
            .map_err(|_| funding_error(SelectedHostErrorCode::InvalidState))?;
        record.hdfs_funding = None;
        state.native_session = Some(super::native_records::NativeStoredSession {
            id,
            record: Some(record),
            _payment: Some(payment),
        });
        Ok(())
    }
}

fn copy_quote_work_bytes() -> Result<usize, SelectedHostError> {
    Layout::new::<CopyQuote>()
        .size()
        .checked_add(super::native_route::deep_copy_work_layout().size())
        .ok_or_else(|| funding_error(SelectedHostErrorCode::CapacityExceeded))
}
