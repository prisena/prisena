//! Owning native Submit admission. The exact decoded DTO invoice moves into
//! the SAME original prejob Node's JobRecord; no ordinary admission/queue,
//! BTree insertion, policy decoder or generic execution constructor is called.
use super::*;
use crate::{NativeJobAckOutcome, NativeJobEventOriginal};
use prisena_format_plugin_contract::{
    grpc_wire::{JobRequest, job_request},
    native_job_request_decode::DecodedRequest,
};
use std::{alloc::Layout, mem::ManuallyDrop};

#[derive(Clone, Copy)]
enum Refusal {
    Identity,
    Policy,
    Capacity,
    Closed,
    Unavailable,
}
impl Refusal {
    fn outcome(self) -> NativeJobAckOutcome {
        let (code, message) = match self {
            Self::Identity => (
                tonic::Code::FailedPrecondition,
                "native Reader request identity is invalid",
            ),
            Self::Policy => (
                tonic::Code::InvalidArgument,
                "Job policy values are invalid",
            ),
            Self::Capacity => (
                tonic::Code::ResourceExhausted,
                "Reader original resource share exhausted",
            ),
            Self::Closed => (
                tonic::Code::FailedPrecondition,
                "Reader original authority ended",
            ),
            Self::Unavailable => (
                tonic::Code::FailedPrecondition,
                "native Reader admission is unavailable",
            ),
        };
        NativeJobAckOutcome::Rejected {
            code: code as i32,
            message,
        }
    }
}
/// Declared before every moved DTO child. On refusal, those locals disappear
/// first, then any unconsumed DTO, then its ONE actual original invoice.
struct OwnedSubmit {
    request: Option<JobRequest>,
    payment: ManuallyDrop<Option<crate::native_job_events::NativeRequestPayment>>,
}
impl OwnedSubmit {
    fn new(decoded: DecodedRequest<crate::native_job_events::NativeRequestPayment>) -> Self {
        // SAFETY: payment stays here through every early return, or moves LAST
        // into the SAME original native JobRecord below. Adapter clones retain
        // strong aliases of this invoice, never an unowned DTO/storage clone.
        let (request, payment) = unsafe { decoded.into_source_parts() };
        Self {
            request: Some(request),
            payment: ManuallyDrop::new(Some(payment)),
        }
    }

    fn take_payment(&mut self) -> Option<crate::native_job_events::NativeRequestPayment> {
        self.payment.take()
    }
}
impl Drop for OwnedSubmit {
    fn drop(&mut self) {
        drop(self.request.take());
        drop(self.take_payment());
    }
}
pub(super) fn native_record_constructor_working_layout() -> Layout {
    Layout::new::<NativeRecordWork>()
}
struct NativeRecordWork {
    job: [u8; 24],
    revision: [u8; 29],
    digits: [u8; 20],
}
fn numbered<'a>(
    prefix: &[u8],
    value: u64,
    storage: &'a mut [u8],
    digits: &mut [u8; 20],
) -> Result<&'a str, Refusal> {
    let mut value = value;
    let mut begin = digits.len();
    loop {
        begin -= 1;
        digits[begin] = b'0' + (value % 10) as u8;
        value /= 10;
        if value == 0 {
            break;
        }
    }
    let end = prefix
        .len()
        .checked_add(digits.len() - begin)
        .filter(|n| *n <= storage.len())
        .ok_or(Refusal::Capacity)?;
    storage[..prefix.len()].copy_from_slice(prefix);
    storage[prefix.len()..end].copy_from_slice(&digits[begin..]);
    std::str::from_utf8(&storage[..end]).map_err(|_| Refusal::Identity)
}
fn add_size(total: &mut usize, bytes: usize) -> Result<(), Refusal> {
    *total = total.checked_add(bytes).ok_or(Refusal::Capacity)?;
    Ok(())
}
/// No new account. These are the concrete extra children of the SAME record,
/// independently paid before String/Vec/target Clone constructors.
fn record_quote(
    owner: &OwnerReference,
    declaration: &OperationDeclarationV1,
    fields: [&str; 5],
) -> Result<Layout, Refusal> {
    let mut bytes = Layout::new::<JobRecord>().size();
    for value in [owner.window_id.as_deref(), owner.owner_id.as_deref()]
        .into_iter()
        .flatten()
    {
        add_size(&mut bytes, value.len())?;
    }
    for value in fields {
        add_size(&mut bytes, value.len())?;
    }
    add_size(
        &mut bytes,
        Layout::array::<OperationAuthorityKindV1>(declaration.required_authority.len())
            .map_err(|_| Refusal::Capacity)?
            .size(),
    )?;
    if let Some(layout) = declaration
        .opened_target_kind
        .as_ref()
        .and_then(InspectionTargetKindV1::clone_requested_layout)
    {
        // One clone in the declaration and one retained record target.
        add_size(
            &mut bytes,
            layout.size().checked_mul(2).ok_or(Refusal::Capacity)?,
        )?;
    }
    Layout::from_size_align(
        bytes,
        Layout::new::<JobRecord>()
            .align()
            .max(Layout::new::<OperationAuthorityKindV1>().align()),
    )
    .map_err(|_| Refusal::Capacity)
}
impl JobRuntime {
    pub(crate) fn native_raw_admission_outcome(
        self: &Arc<Self>,
        channel: u64,
        decoded: DecodedRequest<crate::native_job_events::NativeRequestPayment>,
        original: &NativeJobEventOriginal,
    ) -> NativeJobAckOutcome {
        let _owned_working = match original.reserve_request_input(Layout::new::<OwnedSubmit>(), 0) {
            Ok(payment) => payment,
            Err(_) => return Refusal::Capacity.outcome(),
        };
        let mut owned = OwnedSubmit::new(decoded);
        let result = self.admit_native_owned(channel, &mut owned, original);
        match result {
            Ok(()) => {
                self.state_changed.notify_waiters();
                NativeJobAckOutcome::Accepted {
                    disposition: AckDisposition::Accepted as i32,
                    revision: "job",
                }
            }
            Err(error) => error.outcome(),
        }
    }
    fn admit_native_owned(
        self: &Arc<Self>,
        channel: u64,
        owned: &mut OwnedSubmit,
        original: &NativeJobEventOriginal,
    ) -> Result<(), Refusal> {
        let request = owned.request.as_ref().ok_or(Refusal::Identity)?;
        original
            .check_request_current()
            .map_err(|_| Refusal::Closed)?;
        if !owned
            .payment
            .as_ref()
            .is_some_and(|payment| payment.belongs_to(original))
        {
            return Err(Refusal::Identity);
        }
        let Some(job_request::Body::Submit(submit)) = request.body.as_ref() else {
            return Err(Refusal::Unavailable);
        };
        let actual = self
            .native_event_original_before_submit(request.request, submit)
            .map_err(|_| Refusal::Identity)?
            .ok_or(Refusal::Identity)?;
        if !actual.is_same_original(original) || channel == 0 {
            return Err(Refusal::Identity);
        }
        let policy = submit.policy.as_ref().ok_or(Refusal::Policy)?;
        let working = original
            .reserve_request_input(super::native_policy::PolicyWork::requested_layout(), 0)
            .map_err(|_| Refusal::Capacity)?;
        let (document_revision, values) = super::native_policy::PolicyWork::new()
            .decode(policy)
            .map_err(|_| Refusal::Policy)?;
        let operation = submit
            .operation_key
            .as_deref()
            .and_then(|key| self.declarations.get(key))
            .ok_or(Refusal::Identity)?;
        let declaration = &operation.declaration;
        let profile = operation.hdfs_profile.ok_or(Refusal::Unavailable)?;
        if declaration.class != OperationClassV1::Open
            || submit.function_id.as_deref() != Some(declaration.function_id.as_str())
            || !declaration
                .required_authority
                .contains(&OperationAuthorityKindV1::ReaderRangeRead)
            || declaration.query.is_some()
            || declaration.local_file_read_lease.is_some()
            || declaration.requires_execution_permit
            || submit.staged_input.is_some()
            || submit.inline_private_json.len() > declaration.max_request_bytes as usize
        {
            return Err(Refusal::Identity);
        }
        let owner = submit.owner.as_ref().ok_or(Refusal::Identity)?;
        let window = owner
            .window_id
            .as_deref()
            .filter(|id| valid_wire_id(id, 128))
            .ok_or(Refusal::Identity)?;
        let owner_id = owner
            .owner_id
            .as_deref()
            .filter(|id| valid_wire_id(id, 128))
            .ok_or(Refusal::Identity)?;
        if owner.kind != OwnerKind::Open as i32 {
            return Err(Refusal::Identity);
        }
        let epoch = self
            .context
            .worker_epoch
            .as_deref()
            .ok_or(Refusal::Identity)?;
        let Some(source_authority::Scope::ReaderRange(reader)) = submit
            .source_authority
            .as_ref()
            .and_then(|a| a.scope.as_ref())
        else {
            return Err(Refusal::Identity);
        };
        let ticket = reader
            .metadata_descriptor_ticket
            .as_deref()
            .ok_or(Refusal::Identity)?;
        let mut state = self.state.lock().map_err(|_| Refusal::Closed)?;
        if state.shutting_down {
            return Err(Refusal::Closed);
        }
        if document_revision > state.admission_revision {
            return Err(Refusal::Policy);
        }
        if !state
            .jobs
            .native_prejobs
            .native_submit_was_claimed(channel, request.request, ticket)
        {
            return Err(Refusal::Identity);
        }
        let queued = state
            .jobs
            .values()
            .filter(|job| job.state == JobState::Queued)
            .count();
        let queued_window = state
            .jobs
            .values()
            .filter(|job| job.state == JobState::Queued && job.owner_key.window_id == window)
            .count();
        let allowance = result_allowance(declaration, values.result_payload_mib);
        let parameters = submit.inline_private_json.len() as u64;
        if queued >= state.policy.queued_jobs
            || queued_window >= state.policy.queued_jobs_per_window
            || state.terminal_reservations >= state.policy.unclaimed_results
            || state
                .result_reserved_bytes
                .checked_add(allowance)
                .is_none_or(|n| n > state.policy.unclaimed_result_bytes)
            || state
                .queued_parameter_bytes
                .checked_add(parameters)
                .is_none_or(|n| n > state.policy.queued_parameter_bytes)
        {
            return Err(Refusal::Capacity);
        }
        let next_job = state.next_job.checked_add(1).ok_or(Refusal::Capacity)?;
        let retirement_group = state
            .reader_retirements
            .iter()
            .position(Option::is_none)
            .ok_or(Refusal::Capacity)?;
        let work_payment = original
            .reserve_request_input(Layout::new::<NativeRecordWork>(), 0)
            .map_err(|_| Refusal::Capacity)?;
        let mut work = NativeRecordWork {
            job: [0; 24],
            revision: [0; 29],
            digits: [0; 20],
        };
        let job_id = numbered(b"job-", state.next_job, &mut work.job, &mut work.digits)?;
        let revision = numbered(
            b"settings-",
            state.admission_revision,
            &mut work.revision,
            &mut work.digits,
        )?;
        let connection = state
            .jobs
            .native_prejobs
            .prepared_connection_revision(ticket)
            .ok_or(Refusal::Identity)?;
        if state.revoked_connection_revisions.contains(connection) {
            return Err(Refusal::Closed);
        }
        if state
            .jobs
            .values()
            .any(|job| job.source_reference.as_deref() == submit.source_reference.as_deref())
        {
            return Err(Refusal::Identity);
        }
        let metadata_payment = original
            .reserve_request_input(
                record_quote(
                    owner,
                    declaration,
                    [&self.worker_group_id, epoch, connection, job_id, revision],
                )?,
                0,
            )
            .map_err(|_| Refusal::Capacity)?;
        // Every constructor below has its exact additional original invoice.
        let owner_key = OwnerKey {
            kind: OwnerKind::Open,
            window_id: window.to_owned(),
            owner_id: owner_id.to_owned(),
        };
        let connection_revision = connection.to_owned();
        let worker_group_id = self.worker_group_id.clone();
        let process_epoch = epoch.to_owned();
        let id = job_id.to_owned();
        let admission_policy_revision = revision.to_owned();
        let required_authority = declaration.required_authority.clone();
        let opened_target_kind = declaration.opened_target_kind.clone();
        let target_kind = declaration.opened_target_kind.clone();
        let mut fault = NativeAdmissionFault {
            original: original.clone(),
            armed: true,
        };
        let prepared = state
            .jobs
            .native_prejobs
            .claim_for_submit(ticket)
            .map_err(|_| Refusal::Closed)?
            .ok_or(Refusal::Identity)?;
        let admitted = prepared
            .bind(
                submit
                    .source_reference
                    .as_deref()
                    .ok_or(Refusal::Identity)?,
                window,
                epoch,
                &declaration.operation_key,
                profile,
                &id,
            )
            .map_err(|_| Refusal::Closed)?;
        // From the one-use bind onward, an invariant failure keeps this original
        // faulted. It may never be laundered into an ordinary retry/fresh Node.
        let crate::source_metadata::AdmittedPlan {
            plan,
            execution,
            cancellation_control,
            native_events,
        } = admitted;
        execution
            .prepare_retirements(channel, &plan.info, &self.state_changed)
            .map_err(|_| Refusal::Capacity)?;
        let control = execution
            .handle()
            .reserve_open_control(
                crate::reader_job::ReaderGate::control_layout().map_err(|_| Refusal::Capacity)?,
            )
            .map_err(|_| Refusal::Capacity)?;
        let gate = crate::reader_job::ReaderGateRef::new(&execution.handle(), control)
            .map_err(|_| Refusal::Capacity)?;
        let source = execution
            .take_prepared_retirement(
                prisena_format_plugin_contract::reader_retirement::Role::SourceRoot,
            )
            .map_err(|_| Refusal::Closed)?;
        let import = execution
            .take_prepared_retirement(
                prisena_format_plugin_contract::reader_retirement::Role::OpenImport,
            )
            .map_err(|_| Refusal::Closed)?;
        let (event, keeper) = native_events.ok_or(Refusal::Identity)?.into_owners();
        if !event.is_same_original(original) || !event.belongs_to(&execution.handle()) {
            return Err(Refusal::Identity);
        }
        import
            .as_ref()
            .ok_or(Refusal::Closed)?
            .retain_native_events(keeper)
            .map_err(|(_, keeper)| {
                std::mem::forget(keeper);
                Refusal::Closed
            })?;
        if let Some(control) = cancellation_control {
            import
                .as_ref()
                .ok_or(Refusal::Closed)?
                .retain_initial_cancellation(control)
                .map_err(|_| Refusal::Closed)?;
        }
        let cancellation = execution.prejob_cancellation();
        let reader = crate::reader_job::ReaderJob {
            retirement_group,
            plan: Some(plan),
            execution,
            gate: Some(gate),
            native_events: Some(event),
            readiness: None,
            readiness_payment: None,
        };
        let mut request = owned.request.take().ok_or(Refusal::Identity)?;
        let Some(job_request::Body::Submit(submit)) = request.body.take() else {
            return Err(Refusal::Identity);
        };
        let SubmitJobRequest {
            owner,
            operation_key,
            function_id,
            source_reference,
            inline_private_json,
            mut policy,
            ..
        } = *submit;
        let policy_revision = policy
            .as_mut()
            .and_then(|policy| policy.settings_revision.take())
            .ok_or(Refusal::Policy)?;
        let declaration = OperationDeclarationV1 {
            operation_key: operation_key.ok_or(Refusal::Identity)?,
            function_id: function_id.ok_or(Refusal::Identity)?,
            class: declaration.class,
            max_request_bytes: declaration.max_request_bytes,
            max_response_bytes: declaration.max_response_bytes,
            cancellable: declaration.cancellable,
            requires_execution_permit: declaration.requires_execution_permit,
            required_authority,
            local_file_read_lease: None,
            opened_target_kind,
            query: None,
        };
        let record = JobRecord {
            raw_request: None,
            id,
            owner: owner.ok_or(Refusal::Identity)?,
            owner_key,
            worker_group_id,
            process_epoch,
            admission_policy_revision,
            target_kind,
            session_id: None,
            source_reference,
            connection_revision: Some(connection_revision),
            source: None,
            output_authority: None,
            publication: None,
            capture: None,
            credential_generation: None,
            declaration,
            class: ScheduleClass::Open,
            private_request: Some(inline_private_json),
            query_settings: None,
            query_resources: None,
            query_memory: None,
            local_profile: None,
            local_execution: None,
            reader: Some(reader),
            units_reserved: false,
            parameter_bytes: parameters,
            result_reservation: allowance,
            policy: AcceptedJobPolicy {
                revision: policy_revision,
                document_revision,
                values,
            },
            state: JobState::Queued,
            result_disposition: ResultDisposition::Unspecified,
            progress: None,
            pending_progress: None,
            progress_updated_at: None,
            progress_flush_scheduled: false,
            failure: None,
            result: None,
            credential_request: None,
            credential: None,
            cancellation,
            cancel_cause: None,
            slot_reserved: false,
            terminal_reserved: true,
            owner_released: false,
            channel,
            channel_open: true,
            reader_range_attempted: false,
            terminal_at: None,
            received_at: Instant::now(),
            execution_micros: None,
            finalization_micros: None,
            phase_timing: WorkerJobTiming::default(),
            diagnostic_admission_generation: 0,
            diagnostic_peak: None,
            diagnostic_cohort_peak: None,
            diagnostic_queue: None,
            diagnostic_reasons: 0,
            native_last_snapshot: None,
            native_execution: None,
            native_failure: None,
            _native_metadata_payment: Some(metadata_payment),
            _native_dto_payment: owned.take_payment(),
        };
        state
            .jobs
            .insert_native(record)
            .map_err(|_| Refusal::Closed)?;
        state.reader_retirements[retirement_group] = Some(retirement_group::RetirementGroup {
            channel,
            source,
            import,
            format: None,
            format_reserved: true,
        });
        self.retirement_pending.store(true, Ordering::Release);
        state.next_job = next_job;
        state.terminal_reservations += 1;
        state.result_reserved_bytes += allowance;
        state.queued_parameter_bytes += parameters;
        fault.armed = false;
        drop(state);
        drop(work_payment);
        drop(working);
        Ok(())
    }
}
struct NativeAdmissionFault {
    original: NativeJobEventOriginal,
    armed: bool,
}
impl Drop for NativeAdmissionFault {
    fn drop(&mut self) {
        if self.armed && (std::thread::panicking() || !self.original.normally_ended_without_fault())
        {
            self.original.mark_original_fault();
        }
    }
}

/// Each adapter copy gets its OWN concrete heap/working invoice and a strong
/// alias of the ONE moved decoder invoice. No cloned DTO strings are credited
/// when the retained record or another adapter context remains alive.
pub(super) struct NativeAdapterPayment {
    _metadata: crate::native_job_events::NativeInputPayment,
    _dto: crate::native_job_events::NativeRequestPayment,
}
impl NativeAdapterPayment {
    pub(super) fn prepare(job: &JobRecord) -> Result<Option<Self>, crate::NativeJobEventError> {
        let Some(dto) = job._native_dto_payment.as_ref() else {
            return Ok(None);
        };
        let original = job
            .native_store_event_original()
            .ok_or(crate::NativeJobEventError::Original)?;
        if !dto.belongs_to(original)
            || job.class != ScheduleClass::Open
            || job.session_id.is_some()
            || job.source.is_some()
            || job.output_authority.is_some()
            || job.query_settings.is_some()
            || job.query_resources.is_some()
            || job.query_memory.is_some()
            || job.credential.is_some()
            || job.local_execution.is_some()
        {
            return Err(crate::NativeJobEventError::Original);
        }
        let mut bytes = Layout::new::<AdapterJob>().size();
        for value in [
            &job.id,
            &job.declaration.operation_key,
            &job.declaration.function_id,
            &job.worker_group_id,
            &job.process_epoch,
            &job.policy.revision,
            &job.admission_policy_revision,
        ] {
            bytes = bytes
                .checked_add(value.len())
                .ok_or(crate::NativeJobEventError::Capacity)?;
        }
        for value in [
            job.owner.window_id.as_deref(),
            job.owner.owner_id.as_deref(),
        ]
        .into_iter()
        .flatten()
        {
            bytes = bytes
                .checked_add(value.len())
                .ok_or(crate::NativeJobEventError::Capacity)?;
        }
        if let Some(layout) = job
            .target_kind
            .as_ref()
            .and_then(InspectionTargetKindV1::clone_requested_layout)
        {
            bytes = bytes
                .checked_add(layout.size())
                .ok_or(crate::NativeJobEventError::Capacity)?;
        }
        let layout = Layout::from_size_align(bytes, Layout::new::<AdapterJob>().align())
            .map_err(|_| crate::NativeJobEventError::Capacity)?;
        let metadata = original.reserve_request_input(layout, 0)?;
        Ok(Some(Self {
            _metadata: metadata,
            _dto: dto.clone(),
        }))
    }
}

/// Fixed actual working frames plus accepted text/clone source bounds. These
/// match record_quote/NativeAdapterPayment above and create no record/owner.
pub(super) fn native_admission_source_layouts() -> Result<[Layout; 5], crate::HdfsExecutionError> {
    use prisena_format_plugin_contract::{
        MAX_FORMAT_IDENTIFIER_BYTES, MAX_FUNCTION_ID_BYTES, MAX_ID_BYTES,
    };
    let bounds = |base: Layout, bytes: usize| {
        Layout::from_size_align(
            base.size()
                .checked_add(bytes)
                .ok_or(crate::HdfsExecutionError::Capacity)?,
            base.align(),
        )
        .map_err(|_| crate::HdfsExecutionError::Capacity)
    };
    // Accepted owner IDs use128; config/revision IDs have their original
    // bounded contracts. Six authority enum cases are the complete source enum;
    // Open target clone text is bounded by the existing format identifier64.
    let record = 2 * 128
        + 3 * MAX_ID_BYTES
        + 24
        + 29
        + 6 * size_of::<OperationAuthorityKindV1>()
        + 2 * MAX_FORMAT_IDENTIFIER_BYTES;
    let adapter = 24
        + prisena_format_plugin_contract::MAX_OPERATION_KEY_BYTES
        + MAX_FUNCTION_ID_BYTES
        + 2 * MAX_ID_BYTES
        + 2 * 29
        + 2 * 128
        + MAX_FORMAT_IDENTIFIER_BYTES;
    Ok([
        Layout::new::<OwnedSubmit>(),
        super::native_policy::PolicyWork::requested_layout(),
        Layout::new::<NativeRecordWork>(),
        bounds(Layout::new::<JobRecord>(), record)?,
        bounds(Layout::new::<AdapterJob>(), adapter)?,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn moved_submit_invoice_survives_the_owned_request_drop() {
        use super::super::tests::ReaderJoinFixture;
        use prisena_format_plugin_contract::native_job_request_prefix::PREFIX_BYTES;

        let fixture = ReaderJoinFixture::new();
        let (mut keeper, cancellation_control) = fixture.bind_component_record_a();
        let original = fixture
            .runtime
            .lock()
            .unwrap()
            .jobs
            .get("job-a")
            .unwrap()
            .native_store_event_original()
            .unwrap()
            .clone();
        let first = &fixture.phase_one;
        let body_end = 5 + u32::from_be_bytes(first[1..5].try_into().unwrap()) as usize;
        let decoded = original
            .decode_request(&first[5 + PREFIX_BYTES..body_end])
            .unwrap();
        assert!(matches!(
            decoded.request().body.as_ref(),
            Some(job_request::Body::Submit(_))
        ));
        let mut owned = OwnedSubmit::new(decoded);
        let payment = owned.take_payment().unwrap();
        if owned.payment.is_some() {
            // Keep the failing case from running a second destructor on a moved invoice.
            std::mem::forget(owned);
            panic!("moving the actual Submit invoice must clear its original slot");
        }
        drop(owned);
        assert!(payment.belongs_to(&original));
        drop(payment);
        drop(original);
        fixture.remove_component_record_a();
        drop(cancellation_control);
        assert!(keeper.try_retire());
    }

    #[test]
    fn native_record_ids_use_complete_stack_decimal_without_heap_or_truncation() {
        let mut work = NativeRecordWork {
            job: [0; 24],
            revision: [0; 29],
            digits: [0; 20],
        };
        assert_eq!(
            numbered(b"job-", 0, &mut work.job, &mut work.digits).ok(),
            Some("job-0")
        );
        assert_eq!(
            numbered(b"job-", u64::MAX, &mut work.job, &mut work.digits).ok(),
            Some("job-18446744073709551615")
        );
        assert_eq!(
            numbered(b"settings-", u64::MAX, &mut work.revision, &mut work.digits).ok(),
            Some("settings-18446744073709551615")
        );
        assert!(numbered(b"job-", u64::MAX, &mut [0; 23], &mut work.digits).is_err());
    }
}
