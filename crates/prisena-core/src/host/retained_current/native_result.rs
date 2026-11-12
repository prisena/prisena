//! Actual native Job/result source issuer into the SAME retained current and
//! bounded UI Controller. Private custody is checked before per-call admission.
use super::*;
use prisena_format_plugin_host::{NativeRetainedCurrentFunding, WorkerConnectionError as E};

/// Actual borrowed HTTP URI units. No http::Uri/String/owned JSON is required.
pub trait NativeBorrowedResultUri {
    fn len(&self) -> usize;
    fn ascii(&self, index: usize) -> Option<u8>;
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
}
pub(super) struct NativeResultInput {
    pub(super) reference: Option<ResultReference>,
    pub(super) payment: Option<Permit>,
    pub(super) policy_payment: Option<crate::hdfs_account::CurrentNativeLoan>,
    stamp: prisena_format_plugin_host::NativeSnapshotStamp,
    policy: prisena_format_plugin_host::NativeSelectedCallPolicy,
    pub(super) funding: Option<HdfsOpenFundingOwner>,
    connection: std::sync::Weak<WorkerConnection>,
    pub(super) chunk: Option<u32>,
    pub(super) action: NativeResultAction,
    pub(super) replay: bool,
    pub(super) retry: bool,
}
impl NativeResultInput {
    pub(super) fn replay(
        (mut reference, payment): (ResultReference, Permit),
        source: NativeReplaySource,
        funding: HdfsOpenFundingOwner,
        action: NativeResultAction,
        (selected_policy, policy_payment): (
            prisena_format_plugin_contract::grpc_wire::CallPolicySnapshot,
            crate::hdfs_account::CurrentNativeLoan,
        ),
        connection: std::sync::Weak<WorkerConnection>,
        known: bool,
    ) -> Self {
        reference.call_policy = Some(selected_policy);
        Self {
            reference: Some(reference),
            payment: Some(payment),
            policy_payment: Some(policy_payment),
            stamp: source.stamp,
            policy: source.policy,
            funding: Some(funding),
            connection,
            chunk: None,
            action,
            replay: known,
            retry: !known,
        }
    }
    pub(super) fn reference(&self) -> &ResultReference {
        self.reference
            .as_ref()
            .expect("one original-paid reference")
    }
    pub(super) fn check_reference(&self, reference: &ResultReference) -> Result<(), E> {
        if self.reference.as_ref() != Some(reference) {
            return Err(E::PermissionDenied);
        }
        if self.replay || self.retry {
            return self
                .funding
                .as_ref()
                .ok_or(E::FailedPrecondition)?
                .native_replay_reference_current(reference, self.stamp, self.policy)
                .map_err(|_| E::FailedPrecondition);
        }
        let connection = self.connection.upgrade().ok_or(E::FailedPrecondition)?;
        self.funding
            .as_ref()
            .ok_or(E::FailedPrecondition)?
            .native_result_reference_current(&connection, reference, self.stamp, self.policy)
            .map_err(|_| E::FailedPrecondition)
    }
}
impl Drop for NativeResultInput {
    fn drop(&mut self) {
        if std::thread::panicking() {
            std::mem::forget(self.reference.take());
            std::mem::forget(self.payment.take());
            std::mem::forget(self.policy_payment.take());
            std::mem::forget(self.funding.take());
            return;
        }
        drop(self.reference.take());
        drop(self.policy_payment.take());
        drop(self.payment.take());
    }
}
impl PreparedRetainedProjectionIngress {
    pub fn is_native_result(&self) -> bool {
        self.result.is_some()
    }
    /// Same-source original reservation for actual framework transport owners.
    pub fn reserve_native_http_transport(
        &self,
        actual: Layout,
        ipc: usize,
    ) -> crate::hdfs_account::BudgetResult<crate::hdfs_account::CurrentNativeLoan> {
        self.original.reserve_retained_current(actual, ipc)
    }
}
impl Workbench {
    /// Actual source issuer. An input Job id is lookup only; private issued
    /// custody, source/phase/owner/Worker/current/profile precede new currency.
    pub fn prepare_native_result_ingress(
        &self,
        job_id: &str,
        evidence_chunk: Option<u32>,
        uri: &dyn NativeBorrowedResultUri,
    ) -> Result<Option<PreparedRetainedProjectionIngress>, SelectedHostError> {
        self.prepare_native_result_action_ingress(
            job_id,
            NativeResultAction::Fetch,
            evidence_chunk,
            uri,
        )
    }
    pub fn prepare_native_result_action_ingress(
        &self,
        job_id: &str,
        action: NativeResultAction,
        evidence_chunk: Option<u32>,
        uri: &dyn NativeBorrowedResultUri,
    ) -> Result<Option<PreparedRetainedProjectionIngress>, SelectedHostError> {
        if action == NativeResultAction::SessionPresentation {
            return self.prepare_native_session_presentation(job_id, uri);
        }
        if action != NativeResultAction::Fetch
            && let Some(replay) =
                self.prepare_native_receipt_replay(job_id, action, evidence_chunk, uri)?
        {
            return Ok(Some(replay));
        }
        // Private source-role proof and actual native producer visit. No Value,
        // account, DTO clone or new native owner exists in this first pass.
        let (handle, funding, connection, stamp, policy, quote, profile, plan) = {
            let state = self
                .state
                .lock()
                .map_err(|_| current_error(SelectedHostErrorCode::InvalidState))?;
            let Some(job) = state.job(job_id) else {
                return Ok(None);
            };
            // Ordinary records remain on the ordinary route before source selection.
            if !job.native_result_issuer_current(self)? {
                return Ok(None);
            }
            let operation = job.route.declaration.operation_key.as_str();
            let Some(profile) = job
                .route
                .connection
                .native_retained_result_profile(operation)
            else {
                return Ok(None);
            };
            let Some(plan) = selected_native_ui_future_plan(prisena_format_plugin_contract::retained_current::NativeRetainedOperationKind::FetchResult, operation) else {
                return Ok(None);
            };
            if self.closed.load(Ordering::Acquire)
                || uri.is_empty()
                || uri.len() > NATIVE_URI_BYTES
                || evidence_chunk.is_some()
                || job.route.declaration.class != OperationClassV1::Open
                || job.result_settled
                || job.settlement_in_flight
                    && !job
                        .native_settlement_retry_allowed(action == NativeResultAction::Acknowledge)
                || job
                    .source
                    .as_ref()
                    .and_then(DelegatedSource::connection_revision)
                    .is_some_and(|revision| state.revoked_connection_revisions.contains(revision))
            {
                return Err(current_error(SelectedHostErrorCode::InvalidState));
            }
            ensure_live_opening(&state, &job, job_id)
                .map_err(|_| current_error(SelectedHostErrorCode::OwnerMismatch))?;
            let selected = job
                .channel_job
                .with_native_snapshot_source(|source| -> Result<_, SelectedHostError> {
                    let Some((stamp, snapshot, policy)) = source else {
                        return Err(current_error(SelectedHostErrorCode::InvalidAuthority));
                    };
                    let reference = snapshot
                        .result
                        .as_ref()
                        .ok_or_else(|| current_error(SelectedHostErrorCode::InvalidState))?;
                    if !snapshot_is_terminal(snapshot)
                        || reference.context.is_none()
                        || reference.call_policy.is_some()
                        || reference.object_sha256.len() != 32
                        || reference
                            .result_id
                            .as_deref()
                            .is_none_or(|id| !valid_wire_id(id, ID_BYTES))
                        || reference.query_run_envelope_json.is_some()
                        || reference.generation_result_envelope_json.is_some()
                        || reference.evidence_segment.is_some()
                        || reference
                            .published_session
                            .as_ref()
                            .and_then(|session| session.session_id.as_deref())
                            .is_none_or(|id| !valid_wire_id(id, ID_BYTES))
                    {
                        return Err(current_error(SelectedHostErrorCode::OwnerMismatch));
                    }
                    let quote = job
                        .native_result_source_quote(self, reference)?
                        .ok_or_else(|| current_error(SelectedHostErrorCode::InvalidAuthority))?;
                    Ok((*stamp, policy, quote))
                })
                .map_err(|_| current_error(SelectedHostErrorCode::WorkerEpochFailed))??;
            (
                job.channel_job.clone(),
                job.funding()
                    .ok_or_else(|| current_error(SelectedHostErrorCode::InvalidAuthority))?
                    .clone(),
                Arc::clone(&job.route.connection),
                selected.0,
                selected.1,
                selected.2,
                profile,
                plan,
            )
        };
        // Actual watch Ref, Workbench mutex and funding guard are all GONE.
        // The SAME existing aggregate admits this new explicit call only now.
        let absolute_start = prisena_format_plugin_host::diagnostic_monotonic_ns();
        let absolute_deadline_ns = absolute_start
            .checked_add(15_000_000_000)
            .filter(|_| absolute_start != 0)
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
        let reference_payment = original
            .reserve_owned(quote)
            .map_err(|_| current_error(SelectedHostErrorCode::CapacityExceeded))?;
        let policy_bytes = policy
            .constructor_requested_layouts_for_loan::<crate::hdfs_account::CurrentNativeLoan>()
            .into_iter()
            .try_fold(0usize, |n, layout| n.checked_add(layout.size()))
            .ok_or_else(|| current_error(SelectedHostErrorCode::CapacityExceeded))?;
        let policy_layout = Layout::from_size_align(policy_bytes, 1)
            .map_err(|_| current_error(SelectedHostErrorCode::CapacityExceeded))?;
        let policy_payment = original
            .reserve_retained_current(policy_layout, 0)
            .map_err(|_| current_error(SelectedHostErrorCode::CapacityExceeded))?;
        let mut ingress = PreparedRetainedProjectionIngress {
            backing: Some(Box::new(RequestBacking {
                ids: [[0; ID_BYTES]; IDS],
                id_lengths: [0; IDS],
                json: [0; CONTROL_ENCODED_MESSAGE_BYTES],
                json_length: 0,
                native_uri: [0; NATIVE_URI_BYTES],
                native_uri_length: 0,
            })),
            control_payment: Some(control_payment),
            ipc_payment: Some(ipc_payment),
            original,
            absolute_deadline_ns,
            source_future: Some(plan),
            result: None,
            result_profile: Some(profile),
            projection: None,
            #[cfg(test)]
            before_credit: None,
        };
        ingress.result = Some(NativeResultInput {
            reference: None,
            payment: Some(reference_payment),
            policy_payment: None,
            stamp,
            policy,
            funding: Some(funding),
            connection: Arc::downgrade(&connection),
            chunk: evidence_chunk,
            action,
            replay: false,
            retry: false,
        });
        // Actual source policy constructor, NEVER a schema default or request
        // echo. Its independent loan stays owned through full Ref destruction.
        let owned_policy = policy.construct_with_loan(policy_payment);
        {
            let state = self
                .state
                .lock()
                .map_err(|_| current_error(SelectedHostErrorCode::InvalidState))?;
            let job = state
                .job(job_id)
                .ok_or_else(|| current_error(SelectedHostErrorCode::OwnerMismatch))?;
            if self.closed.load(Ordering::Acquire)
                || !job.channel_job.same(&handle)
                || !Arc::ptr_eq(&job.route.connection, &connection)
                || job
                    .source
                    .as_ref()
                    .and_then(DelegatedSource::connection_revision)
                    .is_some_and(|revision| state.revoked_connection_revisions.contains(revision))
            {
                return Err(current_error(SelectedHostErrorCode::OwnerMismatch));
            }
            ensure_live_opening(&state, &job, job_id)
                .map_err(|_| current_error(SelectedHostErrorCode::OwnerMismatch))?;
            // This second short watch visit performs NO finance or Job reentry.
            // Same actual stamp+selected source policy precedes the paid clone.
            handle
                .with_native_snapshot_source(|source| -> Result<(), SelectedHostError> {
                    let Some((actual_stamp, snapshot, actual_policy)) = source else {
                        return Err(current_error(SelectedHostErrorCode::OwnerMismatch));
                    };
                    if *actual_stamp != stamp || actual_policy != policy {
                        return Err(current_error(SelectedHostErrorCode::RequestConflict));
                    }
                    let reference = snapshot
                        .result
                        .as_ref()
                        .ok_or_else(|| current_error(SelectedHostErrorCode::OwnerMismatch))?;
                    if job.native_result_source_quote(self, reference)? != Some(quote) {
                        return Err(current_error(SelectedHostErrorCode::OwnerMismatch));
                    }
                    let session = reference
                        .published_session
                        .as_ref()
                        .and_then(|session| session.session_id.as_deref())
                        .ok_or_else(|| current_error(SelectedHostErrorCode::InvalidIdentity))?;
                    let ids = retained_request_ids(
                        [
                            self.window_id.as_str(),
                            job.route.declaration.operation_key.as_str(),
                            job_id,
                            session,
                        ],
                        &job.route,
                    )?;
                    let backing = ingress.backing.as_deref_mut().expect("one paid request");
                    for (index, id) in ids.into_iter().enumerate() {
                        backing.ids[index][..id.len()].copy_from_slice(id.as_bytes());
                        backing.id_lengths[index] = id.len();
                    }
                    ingress
                        .result
                        .as_mut()
                        .expect("one paid Ref owner")
                        .reference = Some(reference.clone());
                    Ok(())
                })
                .map_err(|_| current_error(SelectedHostErrorCode::WorkerEpochFailed))??;
        }
        let (selected_policy, policy_loan) = owned_policy.into_parts();
        let input = ingress.result.as_mut().expect("one paid Ref owner");
        input.policy_payment = Some(policy_loan);
        input
            .reference
            .as_mut()
            .expect("same actual source copied")
            .call_policy = Some(selected_policy);
        let backing = ingress.backing.as_deref_mut().expect("one paid request");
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
    pub(in crate::host) fn fetch_retained_native(
        &self,
        current: PreparedRetainedProjectionIngress,
        context: &crate::connection_registry::hdfs_access::NativeRetainedBlockingContext<'_>,
    ) -> NativeRetainedDispatchOutcome {
        if current
            .result
            .as_ref()
            .is_some_and(|input| input.action != NativeResultAction::Fetch)
        {
            return self.settle_retained_native(current, context);
        }
        let reject = |current, error| {
            NativeRetainedDispatchOutcome::from_error(NativeErrorRefused::before_dispatch(
                current, error,
            ))
        };
        if context.checkpoint().is_err() || current.check_current().is_err() {
            return reject(current, NativeRetainedUiError::Cancelled);
        }
        let Some((_, job_id)) = current.native_dispatch_ids() else {
            return reject(current, NativeRetainedUiError::Unqualified);
        };
        let mut saved = [0u8; ID_BYTES];
        let saved_len = job_id.len();
        saved[..saved_len].copy_from_slice(job_id.as_bytes());
        let connection = {
            let Ok(state) = self.state.lock() else {
                return reject(current, NativeRetainedUiError::Unqualified);
            };
            let Some(job) = state.job(job_id) else {
                return reject(current, NativeRetainedUiError::Unqualified);
            };
            let Some(input) = current.result.as_ref() else {
                return reject(current, NativeRetainedUiError::Unqualified);
            };
            if self.closed.load(Ordering::Acquire)
                || job
                    .native_result_source_quote(self, input.reference())
                    .is_err()
            {
                return reject(current, NativeRetainedUiError::Unqualified);
            }
            Arc::clone(&job.route.connection)
        };
        let response = match connection.prepare_retained_current(current) {
            Ok(prepared) => match prepared.send(&connection) {
                Ok(response) => response,
                Err(error) => {
                    return NativeRetainedDispatchOutcome::from_error(
                        NativeErrorRefused::from_host(error),
                    );
                }
            },
            Err(error) => {
                return NativeRetainedDispatchOutcome::from_error(NativeErrorRefused::from_host(
                    error,
                ));
            }
        };
        let live = self.state.lock().ok().is_some_and(|state| {
            let id = std::str::from_utf8(&saved[..saved_len]).expect("copied validated id");
            state.job(id).is_some_and(|job| {
                job.route.connection.is_live()
                    && Arc::ptr_eq(&job.route.connection, &connection)
                    && !job.result_settled
                    && job
                        .source
                        .as_ref()
                        .and_then(DelegatedSource::connection_revision)
                        .is_none_or(|revision| {
                            !state.revoked_connection_revisions.contains(revision)
                        })
            })
        });
        if self.closed.load(Ordering::Acquire)
            || !live
            || context.check_response_delivery().is_err()
        {
            return NativeRetainedDispatchOutcome::from_error(NativeErrorRefused::after_response(
                response,
                NativeRetainedUiError::Cancelled,
            ));
        }
        let noted = (|| -> Result<(), SelectedHostError> {
            let reference = match response.original_retained_request() {
                prisena_format_plugin_host::NativeRetainedCurrentInput::FetchResult {
                    result,
                    ..
                } => result,
                _ => return Err(current_error(SelectedHostErrorCode::InvalidAuthority)),
            };
            let mut state = self
                .state
                .lock()
                .map_err(|_| current_error(SelectedHostErrorCode::InvalidState))?;
            let id = std::str::from_utf8(&saved[..saved_len]).expect("source checked id");
            state
                .job_mut(id)
                .ok_or_else(|| current_error(SelectedHostErrorCode::OwnerMismatch))?
                .native_note_fetched(reference)
        })();
        if noted.is_err() {
            return NativeRetainedDispatchOutcome::from_error(NativeErrorRefused::after_response(
                response,
                NativeRetainedUiError::Cancelled,
            ));
        }
        let mut frame = NativeFrameRefused::new(response);
        match frame.try_encode() {
            Ok(frame) => NativeRetainedDispatchOutcome::Success(frame),
            Err(_) => {
                NativeRetainedDispatchOutcome::from_error(NativeErrorRefused::after_response(
                    frame.response.take().expect("one owning response"),
                    NativeRetainedUiError::Capacity,
                ))
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeResultAction {
    Fetch,
    Acknowledge,
    Discard,
    SessionPresentation,
}
pub(in crate::host) struct NativeResultCopyPermit {
    original: OperationAccount,
    funding: HdfsOpenFundingOwner,
    connection: std::sync::Weak<WorkerConnection>,
    window: [u8; ID_BYTES],
    window_len: usize,
    job: [u8; ID_BYTES],
    job_len: usize,
}
impl NativeResultCopyPermit {
    pub(in crate::host) fn original(&self) -> &OperationAccount {
        &self.original
    }
    pub(in crate::host) fn matches_actual(
        &self,
        window: &str,
        job: &str,
        funding: &HdfsOpenFundingOwner,
        connection: &Arc<WorkerConnection>,
    ) -> bool {
        &self.window[..self.window_len] == window.as_bytes()
            && &self.job[..self.job_len] == job.as_bytes()
            && self.funding.same_source(funding)
            && std::sync::Weak::ptr_eq(&self.connection, &Arc::downgrade(connection))
    }
}
impl PreparedRetainedProjectionIngress {
    pub(super) fn native_output_copy_permit(
        &self,
    ) -> Result<NativeResultCopyPermit, SelectedHostError> {
        self.check_current()
            .map_err(|_| current_error(SelectedHostErrorCode::InvalidState))?;
        let input = self
            .result
            .as_ref()
            .ok_or_else(|| current_error(SelectedHostErrorCode::InvalidAuthority))?;
        let backing = self
            .backing
            .as_ref()
            .ok_or_else(|| current_error(SelectedHostErrorCode::InvalidState))?;
        Ok(NativeResultCopyPermit {
            original: self.original.clone(),
            funding: input
                .funding
                .as_ref()
                .ok_or_else(|| current_error(SelectedHostErrorCode::InvalidState))?
                .clone(),
            connection: input.connection.clone(),
            window: backing.ids[0],
            window_len: backing.id_lengths[0],
            job: backing.ids[2],
            job_len: backing.id_lengths[2],
        })
    }
}
/// The already paid actual source reference MOVES with both independent loans.
/// This long-lived record retains no Task or funding/metadata back-edge.
pub(in crate::host) struct NativeReceiptReference {
    reference: Option<ResultReference>,
    payment: Option<Permit>,
    policy_payment: Option<crate::hdfs_account::CurrentNativeLoan>,
    original: Option<OperationAccount>,
    pub(in crate::host) source: NativeReplaySource,
    pub(in crate::host) connection: std::sync::Weak<WorkerConnection>,
}
/// Actual source facts MOVE from the original issuer together with its paid
/// reference. Fixed arrays allocate nothing and retain no Job/Task/root alias.
#[derive(Clone, Copy)]
pub(in crate::host) struct NativeReplaySource {
    pub(in crate::host) ids: [[u8; ID_BYTES]; IDS],
    pub(in crate::host) lengths: [usize; IDS],
    pub(in crate::host) stamp: prisena_format_plugin_host::NativeSnapshotStamp,
    pub(in crate::host) policy: prisena_format_plugin_host::NativeSelectedCallPolicy,
    pub(in crate::host) profile: prisena_format_plugin_host::NativeRetainedCurrentProfile,
    pub(in crate::host) plan: crate::hdfs_account::RetainedFuturePlan,
}
impl NativeReceiptReference {
    pub(in crate::host) fn has_complete_owned_operand(&self) -> bool {
        self.reference.is_some()
            && self.payment.is_some()
            && self.policy_payment.is_some()
            && self.original.is_some()
    }
    pub(in crate::host) fn borrow(&self) -> &ResultReference {
        self.reference
            .as_ref()
            .expect("one moved paid receipt reference")
    }
}
impl Drop for NativeReceiptReference {
    fn drop(&mut self) {
        if std::thread::panicking() {
            std::mem::forget(self.reference.take());
            std::mem::forget(self.policy_payment.take());
            std::mem::forget(self.payment.take());
            std::mem::forget(self.original.take());
            return;
        }
        drop(self.reference.take());
        drop(self.policy_payment.take());
        drop(self.payment.take());
        drop(self.original.take());
    }
}
impl PreparedRetainedProjectionIngress {
    pub(super) fn take_native_receipt_reference(&mut self) -> Option<NativeReceiptReference> {
        // Validate the COMPLETE non-owning shape before moving any field.
        // No fallible `?` or constructor remains after the first actual MOVE.
        let profile = self.result_profile?;
        let plan = self.source_future?;
        let backing = self.backing.as_ref()?;
        let input = self.result.as_mut()?;
        if input.reference.is_none() || input.payment.is_none() || input.policy_payment.is_none() {
            return None;
        }
        let source = NativeReplaySource {
            ids: backing.ids,
            lengths: backing.id_lengths,
            stamp: input.stamp,
            policy: input.policy,
            profile,
            plan,
        };
        let connection = input.connection.clone();
        Some(NativeReceiptReference {
            reference: input.reference.take(),
            payment: input.payment.take(),
            policy_payment: input.policy_payment.take(),
            original: Some(self.original.clone()),
            source,
            connection,
        })
    }
}
