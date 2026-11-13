//! Actual retained callers. Only the stream's original preclaimed issuer is
//! consumed. Native records stay in the original intrusive Job list; no legacy
//! Session map, late ledger open, decoded Status or peer-created owner is used.
use super::*;
use crate::retained_current::{
    Error, NativeCallSource, NativeRetainedCodec,
    codec::{RequestView, ResultView},
};
use std::{alloc::Layout, mem::ManuallyDrop};

fn canonical_job<'a>(
    state: &'a RuntimeState,
    session: &str,
    claimed: bool,
) -> Result<&'a JobRecord, Error> {
    let mut found = None;
    for job in state.jobs.values() {
        let Some(native) = job.native_execution.as_ref() else {
            continue;
        };
        let Some(result) = job.result.as_ref() else {
            continue;
        };
        if result.published_session_id.as_deref() != Some(session) {
            continue;
        }
        if found.is_some()
            || job.owner_released
            || native.session_destroyed
            || result.orphan_session_released
            || !native.truly_joined()
            || (claimed && !native.session_claimed)
            || job
                .source
                .as_ref()
                .is_none_or(|source| source.authorize_live().is_err())
            || job.native_store_original().is_none()
        {
            return Err(Error::Identity);
        }
        found = Some(job);
    }
    found.ok_or(Error::Identity)
}
impl JobRuntime {
    /// SAME existing metadata pre-read/Prepare branch, called under its already
    /// held state guard. Native Session authority comes from the actual result
    /// record, including before a FetchResult's ACK has claimed that Session.
    pub(super) fn prepare_native_retained_locked(
        &self,
        state: &mut RuntimeState,
        frame: prisena_format_plugin_contract::retained_current::Frame<'_>,
        frozen: &[u8],
        profile: Option<crate::NativeCurrentResourceProfile>,
    ) -> Result<(), Error> {
        let epilogue = self
            .metadata_epilogue_permit_locked(state)
            .map_err(|_| Error::CodecUnavailable)?;
        drop(epilogue);
        if state.retirement_control.is_some() {
            return Err(Error::Accounting);
        }
        let fresh = state.native_currents.begin_fresh(
            frame,
            frozen,
            self.context
                .worker_epoch
                .as_deref()
                .ok_or(Error::Identity)?,
            self.context.connection_epoch,
        )?;
        let admitted = (|| {
            if state.shutting_down
                || state.retained_projection_active >= state.policy.retained_projection_concurrency
            {
                return Err(Error::Capacity);
            }
            let profile = profile.ok_or(Error::CodecUnavailable)?;
            let codec = profile.codec.ok_or(Error::CodecUnavailable)?;
            let job = canonical_job(
                state,
                frame.session,
                codec == NativeRetainedCodec::Projection,
            )?;
            if job.owner.window_id.as_deref() != Some(frame.window)
                || (codec == NativeRetainedCodec::FetchResult
                    && job.declaration.operation_key != frame.operation)
            {
                return Err(Error::Identity);
            }
            Ok(profile)
        })();
        let profile = match admitted {
            Ok(profile) => profile,
            Err(_) => return self.stage_no_import_locked(state, fresh.refuse()),
        };
        let RuntimeState {
            jobs,
            native_currents,
            ..
        } = state;
        let actual_job = jobs
            .values()
            .find(|job| {
                job.result.as_ref().is_some_and(|result| {
                    result.published_session_id.as_deref() == Some(frame.session)
                })
            })
            .ok_or(Error::Accounting)?;
        let outcome = native_currents.install_fresh(
            fresh,
            crate::retained_current::ActualCurrent {
                worker_epoch: self
                    .context
                    .worker_epoch
                    .as_deref()
                    .ok_or(Error::Identity)?,
                connection_epoch: self.context.connection_epoch,
                window: actual_job
                    .owner
                    .window_id
                    .as_deref()
                    .ok_or(Error::Accounting)?,
                session: frame.session,
                operation: profile.operation_key,
            },
            profile,
            &self.payload_memory,
            &self.worker_shutdown,
        );
        match outcome {
            Ok(()) => {
                state.retained_projection_active = state
                    .retained_projection_active
                    .checked_add(1)
                    .ok_or(Error::Accounting)?;
                state.native_currents.ready(&frame.current_nonce)?;
                self.retirement_pending.store(true, Ordering::Release);
                state.native_currents.flush_ready(&self.descriptors)
            }
            Err(refusal) => {
                if let Some(physical) = refusal.physical {
                    self.stage_no_import_locked(state, physical)
                } else {
                    Err(refusal.error)
                }
            }
        }
    }
    fn stage_no_import_locked(
        &self,
        state: &mut RuntimeState,
        proof: crate::retained_current::preparation::NoImportProof<'_>,
    ) -> Result<(), Error> {
        use prisena_format_plugin_contract::connection_control_base::{
            MetadataEpilogueSlotStorage as Slot, MetadataEpilogueWorkingStorage as Work,
        };
        if state.retirement_control.is_some() {
            return Err(Error::Accounting);
        }
        let channel = state
            .raw_job_channel
            .as_ref()
            .ok_or(Error::Identity)?
            .metadata_channel();
        let mut work = Work {
            proof_frame: [0; 1024],
            encoded: [0; 1024],
        };
        proof.encode_prepare(&mut work.proof_frame)?;
        state.retirement_control = Some(Slot::NoImportAwaitPing {
            channel,
            frame: work.proof_frame,
        });
        self.retirement_pending.store(true, Ordering::Release);
        self.state_changed.notify_waiters();
        Ok(())
    }
    pub(crate) fn native_retained_route(
        &self,
        scope: &bytes::native_funding::ScopeRef,
        codec: NativeRetainedCodec,
    ) -> Result<NativeCallSource, Error> {
        let state = self.state.lock().map_err(|_| Error::Accounting)?;
        if state.shutting_down {
            return Err(Error::Identity);
        }
        let source = state.native_currents.route_for_scope(scope, codec)?;
        source.check_live()?;
        let frame = source.frame()?;
        let job = canonical_job(
            &state,
            frame.session,
            codec == NativeRetainedCodec::Projection,
        )?;
        if job.owner.window_id.as_deref() != Some(frame.window) {
            return Err(Error::Identity);
        }
        Ok(source)
    }
    pub(crate) fn check_native_retained_source(
        &self,
        source: &NativeCallSource,
        claimed: bool,
    ) -> Result<(), Error> {
        source.check_live()?;
        let state = self.state.lock().map_err(|_| Error::Accounting)?;
        if state.shutting_down {
            return Err(Error::Identity);
        }
        let frame = source.frame()?;
        let job = canonical_job(&state, frame.session, claimed)?;
        if job.owner.window_id.as_deref() != Some(frame.window) {
            return Err(Error::Identity);
        }
        Ok(())
    }
    fn claim_native_retained_locked(
        &self,
        state: &mut RuntimeState,
        source: &NativeCallSource,
    ) -> Result<crate::projection_memory::ProjectionMemoryOwner, Error> {
        let frame = source.frame()?;
        if frame.worker_epoch
            != self
                .context
                .worker_epoch
                .as_deref()
                .ok_or(Error::Identity)?
            || frame.connection_epoch != self.context.connection_epoch
        {
            return Err(Error::Identity);
        }
        let cancellation =
            crate::retained_current::ProjectionCancellation::Native(source.cancellation.clone());
        state.native_currents.claim_for_callback(
            crate::retained_current::ActualCurrent {
                worker_epoch: self
                    .context
                    .worker_epoch
                    .as_deref()
                    .ok_or(Error::Identity)?,
                connection_epoch: self.context.connection_epoch,
                window: frame.window,
                session: frame.session,
                operation: frame.operation,
            },
            frame.transfer,
            cancellation,
        )
    }
    pub(crate) fn begin_native_retained_fetch(
        self: &Arc<Self>,
        source: &NativeCallSource,
        view: &RequestView<'_>,
    ) -> Result<NativeFetch, Error> {
        source.check_live()?;
        let frame = source.frame()?;
        view.validate_frame(&frame)?;
        let RequestView::Fetch {
            result: reference, ..
        } = view
        else {
            return Err(Error::RawBody);
        };
        let mut state = self.state.lock().map_err(|_| Error::Accounting)?;
        if state.shutting_down {
            return Err(Error::Identity);
        }
        let actual = canonical_job(&state, frame.session, false)?;
        if actual.id != reference.job
            || actual.owner.window_id.as_deref() != Some(frame.window)
            || actual.declaration.operation_key != frame.operation
        {
            return Err(Error::Identity);
        }
        let policy = borrowed_policy(reference)?;
        if policy.document_revision > state.admission_revision {
            return Err(Error::Identity);
        }
        let job = state.jobs.get(reference.job).ok_or(Error::Identity)?;
        let result = job.result.as_ref().ok_or(Error::Identity)?;
        if job.result_disposition != ResultDisposition::Available
            || !matches_result(result, reference)
        {
            return Err(Error::Identity);
        }
        let now = Instant::now();
        let allowance = Duration::from_secs(
            policy
                .values
                .transfer_timeout_seconds
                .checked_add(policy.values.control_timeout_seconds)
                .ok_or(Error::Deadline)?,
        );
        let deadline = result.transfer_allowance_deadline.unwrap_or(
            result
                .expires_at
                .checked_add(allowance)
                .ok_or(Error::Deadline)?,
        );
        if now >= result.expires_at || now >= deadline {
            return Err(Error::Deadline);
        }
        let transfers = result.transfers.checked_add(1).ok_or(Error::Capacity)?;
        let bytes = result.bytes.as_ref().ok_or(Error::Identity)?;
        if !matches!(bytes, SharedResultBytes::HdfsOpen(_)) {
            return Err(Error::Identity);
        }
        let payment = source.reserve(Layout::new::<NativeFetch>(), 0)?;
        let mut pin = NativeResultPin::new(
            self,
            reference.job,
            reference.result,
            true,
            frame.current_nonce,
        )?;
        // All fallible validation/payment precedes both the one-use issuer MOVE
        // and the actual transfer mutation. Source payload clone is Arc-only.
        let current = self.claim_native_retained_locked(&mut state, source)?;
        let result = state
            .jobs
            .get_mut(reference.job)
            .and_then(|job| job.result.as_mut())
            .expect("validated native result");
        let bytes = result
            .bytes
            .as_ref()
            .expect("validated native payload")
            .clone();
        if result.transfers == 0 {
            result.receipt_deadline = None;
            result.transfer_completed = false;
        }
        result.transfers = transfers;
        pin.armed = true;
        result.transfer_allowance_deadline = Some(deadline);
        result
            .receipt_allowance
            .get_or_insert(Duration::from_secs(policy.values.control_timeout_seconds));
        Ok(NativeFetch {
            bytes: Some(bytes),
            current: Some(current),
            pin: Some(pin),
            payment: ManuallyDrop::new(Some(payment)),
        })
    }
    pub(crate) fn begin_native_retained_projection(
        self: &Arc<Self>,
        source: &NativeCallSource,
        view: &RequestView<'_>,
    ) -> Result<NativeProjectionWork, Error> {
        source.check_live()?;
        let frame = source.frame()?;
        view.validate_frame(&frame)?;
        let RequestView::Projection {
            session,
            operation,
            private,
            ..
        } = view
        else {
            return Err(Error::RawBody);
        };
        let mut state = self.state.lock().map_err(|_| Error::Accounting)?;
        if state.shutting_down {
            return Err(Error::Identity);
        }
        let job = canonical_job(&state, session, true)?;
        if job.owner.window_id.as_deref() != Some(frame.window) {
            return Err(Error::Identity);
        }
        let resolved = self
            .declarations
            .get(*operation)
            .filter(|resolved| resolved.declaration.class == OperationClassV1::RetainedProjection)
            .ok_or(Error::Identity)?;
        if private.len() > resolved.declaration.max_request_bytes as usize {
            return Err(Error::Capacity);
        }
        let alias_drop =
            crate::hdfs_session_alias_drop_working_layout().map_err(|_| Error::Accounting)?;
        let bytes = Layout::new::<NativeProjectionWork>()
            .size()
            .checked_add(alias_drop.size())
            .ok_or(Error::Capacity)?
            .checked_add(Layout::new::<RetainedProjectionRequest>().size())
            .and_then(|n| n.checked_add(session.len()))
            .and_then(|n| n.checked_add(operation.len()))
            .and_then(|n| n.checked_add(private.len()))
            .ok_or(Error::Capacity)?;
        let payment = source.reserve(
            Layout::from_size_align(bytes, Layout::new::<NativeProjectionWork>().align())
                .map_err(|_| Error::Capacity)?,
            0,
        )?;
        let result = job.result.as_ref().ok_or(Error::Identity)?;
        let transfers = result.transfers.checked_add(1).ok_or(Error::Capacity)?;
        let mut pin =
            NativeResultPin::new(self, &job.id, &result.result_id, false, frame.current_nonce)?;
        let max_response = resolved.declaration.max_response_bytes as usize;
        let current = self.claim_native_retained_locked(&mut state, source)?;
        let memory = current.context();
        let hdfs_session =
            crate::RetainedHdfsProjection::for_actual_retained_session(session, memory.clone())
                .expect("validated native Session");
        let request = RetainedProjectionRequest {
            operation_key: exact_string(operation),
            session_id: exact_string(session),
            private_request: exact_bytes(private),
            memory: Some(memory),
            hdfs_session: Some(hdfs_session),
            native_base: None,
        };
        // The SAME transfers counter also pins a claimed Session between this
        // locked validation and actual adapter get/callback/true Join. Release
        // waits it; no new list, counter, Session alias or old Open payment.
        let job = state
            .jobs
            .values_mut()
            .find(|job| {
                job.result
                    .as_ref()
                    .is_some_and(|result| result.published_session_id.as_deref() == Some(*session))
            })
            .expect("validated native Session record");
        job.result
            .as_mut()
            .expect("validated native result")
            .transfers = transfers;
        pin.armed = true;
        Ok(NativeProjectionWork {
            request: Some(request),
            current: Some(current),
            pin: Some(pin),
            adapter: self.adapter.clone(),
            source: source.clone(),
            max_response,
            entered: false,
            payment: ManuallyDrop::new(Some(payment)),
        })
    }
    fn finish_native_retained_pin(&self, job: &str, result: &str, fetched: bool, completed: bool) {
        let Ok(mut state) = self.state.lock() else {
            self.worker_shutdown.cancel();
            return;
        };
        let Some(job) = state.jobs.get_mut(job) else {
            self.worker_shutdown.cancel();
            return;
        };
        let Some(result) = job
            .result
            .as_mut()
            .filter(|actual| actual.result_id == result)
        else {
            self.worker_shutdown.cancel();
            return;
        };
        let Some(transfers) = result.transfers.checked_sub(1) else {
            self.worker_shutdown.cancel();
            return;
        };
        result.transfers = transfers;
        if fetched {
            result.transfer_completed |= completed;
            result.results_fetched |= completed;
        }
        drop(state);
        self.state_changed.notify_waiters();
    }
    #[cfg(test)]
    pub(crate) fn metadata_runtime_test_ledger(&self) -> Arc<PayloadMemoryLedger> {
        self.payload_memory.clone()
    }
    #[cfg(test)]
    pub(crate) fn metadata_runtime_test_warm(&self) {
        drop(self.state.lock().unwrap());
    }
    pub(crate) fn stop_after_native_transport(&self) {
        self.worker_shutdown.cancel();
        self.payload_memory.stop();
        self.state_changed.notify_waiters();
    }
    pub(crate) fn metadata_runtime_context(&self) -> &CallContext {
        &self.context
    }
    pub(crate) async fn drain_native_retained_currents(
        self: &Arc<Self>,
        channel: u64,
    ) -> Result<(), crate::NativeJobEventError> {
        loop {
            let changed = self.state_changed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            std::future::poll_fn(|cx| std::task::Poll::Ready(self.poll_native_retained_joins(cx)))
                .await?;
            self.drive_native_retirements(channel)?;
            let live = {
                let state = self
                    .state
                    .lock()
                    .map_err(|_| crate::NativeJobEventError::Invariant)?;
                state.native_currents.has_currents()||matches!(state.retirement_control.as_ref(),Some(prisena_format_plugin_contract::connection_control_base::MetadataEpilogueSlotStorage::CurrentBusy{..}|prisena_format_plugin_contract::connection_control_base::MetadataEpilogueSlotStorage::CurrentValues{..}|prisena_format_plugin_contract::connection_control_base::MetadataEpilogueSlotStorage::CurrentControl{..}|prisena_format_plugin_contract::connection_control_base::MetadataEpilogueSlotStorage::NoImportAwaitPing{..}|prisena_format_plugin_contract::connection_control_base::MetadataEpilogueSlotStorage::NoImportRejected{..}|prisena_format_plugin_contract::connection_control_base::MetadataEpilogueSlotStorage::NoImportValues{..}|prisena_format_plugin_contract::connection_control_base::MetadataEpilogueSlotStorage::NoImportControl{..}))
            };
            if !live {
                return Ok(());
            }
            // SAME original raw actor and its existing 25ms pending cadence;
            // only this state_changed future and one inline recheck are live.
            tokio::select! {_=&mut changed=>{},_=tokio::time::sleep(Duration::from_millis(25))=>{}}
        }
    }
    pub(crate) fn native_retained_work_quiescent_for_job(
        &self,
        id: &str,
    ) -> Result<bool, crate::NativeJobEventError> {
        let state = self
            .state
            .lock()
            .map_err(|_| crate::NativeJobEventError::Invariant)?;
        let job = state
            .jobs
            .get(id)
            .ok_or(crate::NativeJobEventError::Original)?;
        if job.native_store_original().is_none() {
            return Err(crate::NativeJobEventError::Original);
        }
        let Some(session) = job
            .result
            .as_ref()
            .and_then(|result| result.published_session_id.as_deref())
        else {
            return Ok(true);
        };
        let window = job
            .owner
            .window_id
            .as_deref()
            .ok_or(crate::NativeJobEventError::Original)?;
        state
            .native_currents
            .session_work_quiescent(window, session)
            .map_err(|_| crate::NativeJobEventError::Invariant)
    }
    pub(crate) fn cancel_native_retained_for_job(
        &self,
        id: &str,
    ) -> Result<(), crate::NativeJobEventError> {
        let state = self
            .state
            .lock()
            .map_err(|_| crate::NativeJobEventError::Invariant)?;
        let job = state
            .jobs
            .get(id)
            .ok_or(crate::NativeJobEventError::Original)?;
        if job.native_store_original().is_none() || !job.owner_released {
            return Err(crate::NativeJobEventError::Original);
        }
        if let Some(session) = job
            .result
            .as_ref()
            .and_then(|result| result.published_session_id.as_deref())
        {
            state
                .native_currents
                .cancel_session(
                    job.owner
                        .window_id
                        .as_deref()
                        .ok_or(crate::NativeJobEventError::Original)?,
                    session,
                )
                .map_err(|_| crate::NativeJobEventError::Invariant)?;
        }
        Ok(())
    }
    pub(crate) fn park_native_retained_join(
        &self,
        source: &NativeCallSource,
        join: tokio::task::JoinHandle<NativeProjectionJoined>,
    ) {
        match self.state.lock() {
            Ok(mut state) => {
                if let Err(join) = state.native_currents.park_join(source, join) {
                    source.poison();
                    std::mem::forget(join);
                }
            }
            Err(_) => {
                source.poison();
                std::mem::forget(join);
            }
        }
        self.state_changed.notify_waiters();
    }
    pub(crate) fn poll_native_retained_joins(
        &self,
        cx: &mut std::task::Context<'_>,
    ) -> Result<(), crate::NativeJobEventError> {
        loop {
            let joined = {
                let mut state = self
                    .state
                    .lock()
                    .map_err(|_| crate::NativeJobEventError::Invariant)?;
                state
                    .native_currents
                    .flush_ready(&self.descriptors)
                    .map_err(|_| crate::NativeJobEventError::Invariant)?;
                state
                    .native_currents
                    .poll_parked_join(cx)
                    .map_err(|_| crate::NativeJobEventError::Invariant)?
            };
            let Some(mut joined) = joined else {
                return Ok(());
            };
            if let Some(pin) = joined.pin.as_mut() {
                pin.joined_callback();
            }
            // Every output/pin is consumed outside RuntimeState. No callback or
            // Session destructor executes while its lock is held.
            drop(joined);
        }
    }
    pub(crate) fn native_retained_callback_closed(&self, nonce: &[u8; 32]) {
        if let Ok(mut state) = self.state.lock() {
            if state.native_currents.mark_work_quiescent(nonce).is_err() {
                self.worker_shutdown.cancel();
                return;
            }
            if let Some(active) = state.retained_projection_active.checked_sub(1) {
                state.retained_projection_active = active;
            } else {
                self.worker_shutdown.cancel();
            }
        } else {
            self.worker_shutdown.cancel();
        }
        self.state_changed.notify_waiters();
    }
}
fn borrowed_policy(reference: &ResultView<'_>) -> Result<AcceptedCallPolicy, Error> {
    let policy = reference.policy;
    let document_revision =
        native_policy::canonical_revision(policy.revision).map_err(|_| Error::Identity)?;
    if policy.schema != native_policy::SCHEMA_SHA256
        || !(1..=60).contains(&policy.control_seconds)
        || !(1..=300).contains(&policy.transfer_seconds)
    {
        return Err(Error::Identity);
    }
    Ok(AcceptedCallPolicy {
        document_revision,
        values: WorkerCallPolicyV1 {
            control_timeout_seconds: policy.control_seconds,
            transfer_timeout_seconds: policy.transfer_seconds,
        },
    })
}
fn matches_result(result: &ResultData, reference: &ResultView<'_>) -> bool {
    result.result_id == reference.result
        && result.encoded_bytes == reference.encoded_bytes
        && result.object_sha256.as_slice() == reference.sha
        && result.published_session_id.as_deref() == Some(reference.session)
        && result.query_run_envelope_json.is_none()
        && result.generation_result_envelope_json.is_none()
        && result.evidence.is_none()
        && !result.orphan_session_released
}
fn exact_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    out.push_str(value);
    out
}
fn exact_bytes(value: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(value.len());
    out.extend_from_slice(value);
    out
}

/// Fixed actual record pin; it owns no Source or Open account. Its bookkeeping
/// is already paid inside the surrounding current constructor's exact layout.
pub(crate) struct NativeResultPin {
    runtime: std::sync::Weak<JobRuntime>,
    job: [u8; 128],
    job_len: u8,
    result: [u8; 128],
    result_len: u8,
    fetched: bool,
    completed: bool,
    armed: bool,
    joined: bool,
    current_nonce: [u8; 32],
}
impl NativeResultPin {
    fn new(
        runtime: &Arc<JobRuntime>,
        job: &str,
        result: &str,
        fetched: bool,
        current_nonce: [u8; 32],
    ) -> Result<Self, Error> {
        if job.len() > 128 || result.len() > 128 {
            return Err(Error::Identity);
        }
        let mut value = Self {
            runtime: Arc::downgrade(runtime),
            job: [0; 128],
            job_len: job.len() as u8,
            result: [0; 128],
            result_len: result.len() as u8,
            fetched,
            completed: false,
            armed: false,
            joined: fetched,
            current_nonce,
        };
        value.job[..job.len()].copy_from_slice(job.as_bytes());
        value.result[..result.len()].copy_from_slice(result.as_bytes());
        Ok(value)
    }
    pub(crate) fn completed(&mut self) {
        self.completed = true;
    }
    pub(crate) fn joined_callback(&mut self) {
        if !self.joined {
            self.joined = true;
            self.close_callback();
        }
    }
    pub(crate) fn close_callback(&self) {
        if let Some(runtime) = self.runtime.upgrade() {
            runtime.native_retained_callback_closed(&self.current_nonce);
        }
    }
}
impl Drop for NativeResultPin {
    fn drop(&mut self) {
        if !self.armed || !self.joined {
            return;
        }
        if let Some(runtime) = self.runtime.upgrade() {
            if std::thread::panicking() {
                runtime.worker_shutdown.cancel();
                return;
            }
            runtime.finish_native_retained_pin(
                std::str::from_utf8(&self.job[..usize::from(self.job_len)]).expect("native Job"),
                std::str::from_utf8(&self.result[..usize::from(self.result_len)])
                    .expect("native result"),
                self.fetched,
                self.completed,
            );
        }
    }
}
pub(crate) struct NativeFetch {
    pub(crate) bytes: Option<SharedResultBytes>,
    current: Option<crate::projection_memory::ProjectionMemoryOwner>,
    pub(crate) pin: Option<NativeResultPin>,
    payment: ManuallyDrop<Option<crate::RetainedProjectionFutureLoan>>,
}
impl NativeFetch {
    pub(crate) fn close_producer(&mut self) {
        if let Some(current) = self.current.take() {
            drop(current);
            if let Some(pin) = &self.pin {
                pin.close_callback();
            }
        }
    }
}
impl Drop for NativeFetch {
    fn drop(&mut self) {
        drop(self.bytes.take());
        if self.current.is_some() {
            self.close_producer();
        }
        drop(self.pin.take());
        drop(unsafe { ManuallyDrop::take(&mut self.payment) });
    }
}
pub(crate) struct NativeProjectionWork {
    request: Option<RetainedProjectionRequest>,
    current: Option<crate::projection_memory::ProjectionMemoryOwner>,
    pin: Option<NativeResultPin>,
    adapter: Arc<dyn FormatWorkerAdapter>,
    source: NativeCallSource,
    max_response: usize,
    entered: bool,
    payment: ManuallyDrop<Option<crate::RetainedProjectionFutureLoan>>,
}
pub(crate) struct NativeProjectionJoined {
    pub(crate) payload: Result<AdapterPayload, Error>,
    pub(crate) pin: Option<NativeResultPin>,
}
impl NativeProjectionWork {
    pub(crate) fn run(mut self) -> NativeProjectionJoined {
        self.entered = true;
        let current = self.current.as_ref().expect("actual current").context();
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.adapter
                .project_hdfs_retained(self.request.take().expect("single native request"))
        }));
        let payload = match outcome {
            Ok(outcome) if outcome.validate_current_issuer(&current).is_ok() => match outcome {
                crate::OwnedHdfsProjectionOutcome::Success(success) => {
                    let payload = success.into_native_payload();
                    if payload.len() > self.max_response {
                        Err(Error::Capacity)
                    } else {
                        current
                            .checkpoint()
                            .map_err(|_| Error::Identity)
                            .map(|()| payload)
                    }
                }
                crate::OwnedHdfsProjectionOutcome::Failure(_) => Err(Error::Identity),
            },
            _ => {
                self.source.poison();
                Err(Error::Accounting)
            }
        };
        drop(current);
        drop(self.current.take()); // Actual callback end seals new reservations.
        // Admission and Session pin end only when the actual Join is observed
        // by the outer native call future, never from callback-return alone.
        NativeProjectionJoined {
            payload,
            pin: self.pin.take(),
        }
    }
}
impl Drop for NativeProjectionWork {
    fn drop(&mut self) {
        drop(self.request.take());
        if std::thread::panicking() {
            self.source.poison();
        }
        drop(self.current.take());
        // An uncalled/cold-pool refusal owns this same work; its pin closes the
        // original active slot once. Running callback transfers pin to Join.
        if let Some(mut pin) = self.pin.take() {
            if pin.armed && !self.entered {
                pin.joined_callback();
            }
            drop(pin);
        }
        drop(unsafe { ManuallyDrop::take(&mut self.payment) });
    }
}

/// Actual fixed retained caller/work/join/control layouts; no constructor,
/// context or current can be minted by reading this source quantity.
pub(crate) fn native_retained_caller_source_layouts() -> [Layout; 5] {
    [
        Layout::new::<NativeFetch>(),
        Layout::new::<NativeProjectionWork>(),
        Layout::new::<RetainedProjectionRequest>(),
        Layout::new::<NativeResultPin>(),
        Layout::new::<NativeProjectionJoined>(),
    ]
}
