//! UI source-only early entry into the SAME accepted original Task. Real
//! source qualification remains mandatory. No native binding, decoder, queue,
//! registry or Worker request is constructed by this module.
use super::*;
use crate::hdfs_account::{NativeReaderTestChannelAdoptionPayer, NativeReaderTestChannelOriginal};
pub(super) fn native_metadata_selection<'a>(
    route: &'a OpeningRoute,
    retained: Option<&'a NativeBoundSelection>,
    matches_operation: &dyn Fn(&str) -> bool,
) -> Option<&'a ValidatedOperationSelection> {
    let actual = match route {
        OpeningRoute::AwaitingProvider(provider) if retained.is_none() => {
            provider.validated_selection.as_ref().filter(|actual| {
                actual.class() == provider.class
                    && actual.operation_key() == provider.operation_key
                    && actual.worker_group_id() == provider.worker_group_id
                    && actual.entry_reference() == provider.entry_reference
                    && actual.function_id() == provider.function_id
                    && actual.local_file_read_lease() == provider.local_file_read_lease.as_ref()
            })?
        }
        OpeningRoute::Bound(bound) => {
            let actual = &retained?.selection;
            if !bound.connection.is_live()
                || actual.class() != bound.declaration.class
                || actual.operation_key() != bound.declaration.operation_key
                || actual.worker_group_id() != bound.worker.worker_group_id
                || actual.entry_reference() != bound.worker.entry_reference
                || actual.function_id() != bound.declaration.function_id
                || actual.local_file_read_lease()
                    != bound.declaration.local_file_read_lease.as_ref()
            {
                return None;
            }
            actual
        }
        _ => return None,
    };
    (actual.class() == OperationClassV1::Open && matches_operation(actual.operation_key()))
        .then_some(actual)
}

impl Workbench {
    /// Actual normal-metadata Channel gate, independent of test barriers. The
    /// true recorded ACK and original pending Open/source/connection are all
    /// checked; copied IDs/echoes cannot stand in for that same Task original.
    pub fn native_hdfs_metadata_channel_is_current(
        &self,
        job_id: &str,
        original: &NativeReaderTestChannelOriginal,
    ) -> bool {
        if self.closed.load(Ordering::Acquire) || !self.hdfs_owner_current() {
            return false;
        }
        let Ok(state) = self.state.lock() else {
            return false;
        };
        let Some(job) = state.job(job_id) else {
            return false;
        };
        if job.generation_publication_fenced
            || job
                .source
                .as_ref()
                .and_then(DelegatedSource::connection_revision)
                .is_some_and(|revision| state.revoked_connection_revisions.contains(revision))
        {
            return false;
        }
        job.native_channel_is_current(&self.window_id, original)
    }
    /// Actual recipient/source fence only, for closing paid native projections.
    /// Weak upgrade or an absence is never task/source-free credit.
    pub fn native_hdfs_metadata_recipient_fenced(
        &self,
        original: &NativeReaderTestChannelOriginal,
    ) -> bool {
        if self.closed.load(Ordering::Acquire) || !self.hdfs_owner_current() {
            return true;
        }
        let Ok(state) = self.state.lock() else {
            return false;
        };
        state.jobs().any(|job| {
            job.native_metadata().is_some_and(|native| {
                original.belongs_to(native.funding.0.original_job())
                    && (job.generation_publication_fenced
                        || job
                            .source
                            .as_ref()
                            .and_then(DelegatedSource::connection_revision)
                            .is_some_and(|revision| {
                                state.revoked_connection_revisions.contains(revision)
                            }))
            })
        })
    }

    /// The selected UI source has already checked actual invoke key/local frame
    /// URL/Window ACL. Its predicate compares borrowed native input units with
    /// actual stored Open ids; an echo by itself can never mint a Task/current.
    /// This synchronous entrance takes short existing locks/CPU only: no IO,
    /// network, async actor wait or Worker dispatch. The new Channel constructor
    /// must prepay from this genuine payer before retaining native input owners.
    #[cfg(feature = "hdfs-reader-test-barriers")]
    pub fn with_native_hdfs_reader_input<T>(
        &self,
        matches_open: impl Fn(&str) -> bool,
        phase: crate::host_api::HdfsReaderTestPhase,
        build: impl FnOnce(NativeReaderTestChannelAdoptionPayer) -> Result<T, SelectedHostError>,
    ) -> Result<T, SelectedHostError> {
        self.with_native_hdfs_reader_input_checked(matches_open, None, Some(phase), build)
    }
    /// Fixed native metadata profile: the UI passes only borrowed comparisons.
    /// The actual authoritative pending provider must be an Open operation and
    /// its privately validated selection must match, before any original Task.
    pub fn with_native_hdfs_reader_metadata_input<T>(
        &self,
        matches_open: impl Fn(&str) -> bool,
        matches_operation: impl Fn(&str) -> bool,
        phase: Option<crate::host_api::HdfsReaderTestPhase>,
        build: impl FnOnce(NativeReaderTestChannelAdoptionPayer) -> Result<T, SelectedHostError>,
    ) -> Result<T, SelectedHostError> {
        self.with_native_hdfs_reader_input_checked(
            matches_open,
            Some(&matches_operation),
            phase,
            build,
        )
    }
    fn with_native_hdfs_reader_input_checked<T>(
        &self,
        matches_open: impl Fn(&str) -> bool,
        matches_operation: Option<&dyn Fn(&str) -> bool>,
        phase: Option<crate::host_api::HdfsReaderTestPhase>,
        build: impl FnOnce(NativeReaderTestChannelAdoptionPayer) -> Result<T, SelectedHostError>,
    ) -> Result<T, SelectedHostError> {
        #[cfg(not(feature = "hdfs-reader-test-barriers"))]
        if phase.is_some() {
            return Err(funding_error(SelectedHostErrorCode::InvalidAuthority));
        }
        native_ensure_open(self)?;
        if !self.hdfs_owner_current() {
            return Err(funding_error(SelectedHostErrorCode::InvalidAuthority));
        }
        let qualification = crate::hdfs_reader_startup::inspect_selected()
            .require_complete()
            .map_err(|_| funding_error(SelectedHostErrorCode::InvalidAuthority))?;
        let funding = {
            let state = lock(&self.state)?;
            let mut candidate = None;
            for (open, record) in &state.openings {
                if !matches_open(open) {
                    continue;
                }
                if candidate.is_some() || record.source.is_some() {
                    return Err(funding_error(SelectedHostErrorCode::OwnerMismatch));
                }
                let funding = record
                    .hdfs_funding
                    .as_ref()
                    .filter(|f| f.identity().window == self.window_id && f.identity().open == *open)
                    .ok_or_else(|| funding_error(SelectedHostErrorCode::OwnerMismatch))?;
                if let Some(matches_operation) = matches_operation {
                    let pending = funding.0.state()?;
                    native_metadata_selection(
                        &record.route,
                        pending.bound_selection.as_ref(),
                        matches_operation,
                    )
                    .ok_or_else(|| funding_error(SelectedHostErrorCode::OwnerMismatch))?;
                }
                candidate = Some(funding.clone());
            }
            candidate.ok_or_else(|| funding_error(SelectedHostErrorCode::OwnerMismatch))?
        };
        funding.current()?;
        let task = {
            let mut state = funding.0.state()?;
            if state.stopped
                || state.remote_attempted
                || !matches!(state.custody, Custody::Pending)
                || !matches!(state.phase, Phase::Accepted)
                || state.early_reader_input.is_some()
            {
                return Err(funding_error(SelectedHostErrorCode::RequestConflict));
            }
            let task = state
                .reading
                .as_mut()
                .ok_or_else(|| funding_error(SelectedHostErrorCode::RequestConflict))?
                .reserve_reader_intention_task(&qualification)
                .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
            state.early_reader_input = Some(EarlyReaderInput {
                task: Some(task.retain()),
                phase,
                withhold_dispatch_ack: false,
                prepared: false,
                cancellation: None,
                acknowledged: false,
                native_metadata_close: None,
                channel_ended: false,
            });
            task
        };
        let result = (|| {
            let scope = task
                .begin_reader_test_channel_before_attempt()
                .map_err(|_| funding_error(SelectedHostErrorCode::InvalidState))?;
            let payer = task
                .reader_test_channel_adoption_payer(None)
                .map_err(|_| funding_error(SelectedHostErrorCode::InvalidState))?;
            let result = build(payer);
            drop(scope); // same one-shot finance scope; escaped payer is closed
            result
        })();
        match result {
            Ok(value) => {
                let mut state = funding.0.state()?;
                if state.stopped {
                    return Err(funding_error(SelectedHostErrorCode::InvalidState));
                }
                let early = state
                    .early_reader_input
                    .as_mut()
                    .filter(|e| {
                        e.phase == phase
                            && e.task
                                .as_ref()
                                .is_some_and(|t| t.belongs_to(task.original()))
                    })
                    .ok_or_else(|| funding_error(SelectedHostErrorCode::RequestConflict))?;
                early.prepared = true;
                Ok(value)
            }
            Err(error) => {
                funding.cancel();
                if let Ok(mut state) = funding.0.state()
                    && let Some(early) = state.early_reader_input.as_mut()
                    && early
                        .task
                        .as_ref()
                        .is_some_and(|t| t.belongs_to(task.original()))
                {
                    drop(early.task.take());
                    early.prepared = false;
                }
                // Keep the burned typed slot: this exact Open never starts a
                // second task, refreshes a deadline or wraps one-attempt state.
                Err(error)
            }
        }
    }
    /// Finalizer of an actual same-original already-funded Channel source.
    /// Before a real Submit this aborts the accepted input and clears its typed
    /// slot. A registered producer's own Task payment still requires its actual
    /// join/reap; this method grants no retirement proof or native credit.
    pub fn retire_native_hdfs_reader_input(
        &self,
        original: &NativeReaderTestChannelOriginal,
    ) -> Result<bool, SelectedHostError> {
        let funding = {
            let state = lock(&self.state)?;
            state
                .openings
                .values()
                .filter_map(|record| record.hdfs_funding.as_ref())
                .find(|f| {
                    f.identity().window == self.window_id && original.belongs_to(f.0.original_job())
                })
                .cloned()
        };
        let Some(funding) = funding else {
            return Ok(false);
        };
        let (task, cancellation) = {
            let mut state = funding.0.state()?;
            if state
                .early_reader_input
                .as_ref()
                .is_none_or(|early| early.acknowledged)
            {
                return Ok(false);
            }
            state.stopped = true;
            let early = state
                .early_reader_input
                .as_mut()
                .expect("checked same original early slot");
            early.prepared = false;
            (early.task.take(), early.cancellation.take())
        };
        funding.0.original_job().close_admission();
        drop(cancellation); // cancel/wake only; registry retains real join debt
        drop(task); // actual Task Debt still owns all issued producer obligations
        Ok(true)
    }
}

/// Static source-stack refusal. Never constructs a String/DTO before the
/// independent minimum receipt has been prepaid and the original Task issued.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeHdfsInputFailure {
    Unavailable,
    OwnerMismatch,
    Conflict,
    Capacity,
}
impl Workbench {
    /// Side-effect-free source qualification only; no grant/Task/payment.
    pub fn native_metadata_input_source_qualified(&self) -> bool {
        crate::hdfs_reader_startup::inspect_selected()
            .require_complete()
            .is_ok()
    }
    pub(super) fn prepare_fixed_metadata_input(
        &self,
        matches_open: &dyn Fn(&str) -> bool,
        matches_operation: &dyn Fn(&str) -> bool,
        phase: Option<crate::host_api::HdfsReaderTestPhase>,
        withhold_dispatch_ack: bool,
        minimum: crate::hdfs_account::NativeInputMinimumQuote,
        build: impl FnOnce(
            crate::hdfs_account::NativeInputMinimumPayer,
            Option<NativeReaderTestChannelAdoptionPayer>,
        ) -> Result<
            Option<Box<dyn NativeHdfsMetadataDispatchSink>>,
            NativeHdfsInputFailure,
        >,
    ) -> Result<
        (
            HdfsOpenFundingOwner,
            Option<Box<dyn NativeHdfsMetadataDispatchSink>>,
        ),
        NativeHdfsInputFailure,
    > {
        use NativeHdfsInputFailure as E;
        #[cfg(not(feature = "hdfs-reader-test-barriers"))]
        if phase.is_some() || withhold_dispatch_ack {
            return Err(E::Unavailable);
        }
        if phase.is_some() && withhold_dispatch_ack {
            return Err(E::Unavailable);
        }
        if self.closed.load(Ordering::Acquire) || !self.hdfs_owner_current() {
            return Err(E::Unavailable);
        }
        let qualification = crate::hdfs_reader_startup::inspect_selected()
            .require_complete()
            .map_err(|_| E::Unavailable)?;
        let funding = {
            let state = self.state.lock().map_err(|_| E::Unavailable)?;
            let mut found = None;
            for (open, record) in &state.openings {
                if !matches_open(open) {
                    continue;
                }
                if found.is_some() || record.source.is_some() {
                    return Err(E::OwnerMismatch);
                }
                let actual = record
                    .hdfs_funding
                    .as_ref()
                    .filter(|funding| {
                        funding.identity().window == self.window_id
                            && funding.identity().open == *open
                    })
                    .ok_or(E::OwnerMismatch)?;
                {
                    let pending = actual.0.state().map_err(|_| E::Unavailable)?;
                    native_metadata_selection(
                        &record.route,
                        pending.bound_selection.as_ref(),
                        matches_operation,
                    )
                    .ok_or(E::OwnerMismatch)?;
                }
                found = Some(actual.clone());
            }
            found.ok_or(E::OwnerMismatch)?
        };
        if funding.0.original_job().checkpoint().is_err() {
            return Err(E::Unavailable);
        }
        let mut state = funding
            .0
            .state
            .as_ref()
            .expect("actual original state")
            .lock()
            .map_err(|_| E::Unavailable)?;
        if state.stopped
            || state.remote_attempted
            || !matches!(state.custody, Custody::Pending)
            || !matches!(state.phase, Phase::Accepted)
            || state.early_reader_input.is_some()
        {
            return Err(E::Conflict);
        }
        // REAL debit before issuing any Task. No remaining-balance comparison,
        // replacement current or refund/re-reserve gap crosses this boundary.
        let minimum = crate::hdfs_account::NativeInputMinimumPrepayment::reserve(
            funding.0.original_job(),
            minimum,
        )
        .map_err(|_| E::Capacity)?;
        let task = state
            .reading
            .as_mut()
            .ok_or(E::Conflict)?
            .reserve_reader_intention_task(&qualification)
            .map_err(|_| E::Capacity)?;
        state.early_reader_input = Some(EarlyReaderInput {
            task: Some(task.retain()),
            phase,
            withhold_dispatch_ack,
            prepared: false,
            cancellation: None,
            acknowledged: false,
            native_metadata_close: None,
            channel_ended: false,
        });
        drop(state);
        let prepaid = minimum
            .bind_task(&task)
            .expect("pre-Task minimum and issued Task share the same original account");
        // A late original close may stop ordinary admission, but cannot erase
        // its affine already-paid minimal static refusal. Never fall back to
        // owned decoding after this genuine Task has been issued.
        let finance = task.begin_reader_test_channel_before_attempt().ok();
        let payer = finance
            .as_ref()
            .and_then(|_| task.reader_test_channel_adoption_payer(None).ok());
        let result = build(prepaid, payer);
        drop(finance);
        match result {
            Ok(Some(sink)) => {
                // The source-owned Box was already paid/created on UI. Take it
                // before any state lock; only its atomic signal runs in a fence.
                let close = sink.take_close_signal();
                let mut state = match funding
                    .0
                    .state
                    .as_ref()
                    .expect("actual original state")
                    .lock()
                {
                    Ok(state) => state,
                    Err(_) => {
                        sink.poison_original();
                        std::mem::forget(close);
                        std::mem::forget(sink);
                        return Err(E::Unavailable);
                    }
                };
                if state.stopped {
                    drop(state);
                    if let Some(signal) = &close {
                        signal.request_close();
                    }
                    drop(close);
                    sink.destroy();
                    return Err(E::Unavailable);
                }
                let valid = state.early_reader_input.as_ref().is_some_and(|early| {
                    early.phase == phase
                        && early
                            .task
                            .as_ref()
                            .is_some_and(|actual| actual.same_task(&task))
                });
                if !valid {
                    drop(state);
                    if let Some(signal) = &close {
                        signal.request_close();
                    }
                    drop(close);
                    sink.destroy();
                    return Err(E::Conflict);
                }
                let early = state
                    .early_reader_input
                    .as_mut()
                    .expect("same original early slot");
                early.native_metadata_close = close;
                early.prepared = true;
                drop(state);
                Ok((funding, Some(sink)))
            }
            Ok(None) => {
                funding.cancel();
                if let Ok(mut state) = funding
                    .0
                    .state
                    .as_ref()
                    .expect("actual original state")
                    .lock()
                    && let Some(early) = state.early_reader_input.as_mut()
                {
                    drop(early.task.take());
                    early.prepared = false;
                }
                Ok((funding, None))
            }
            Err(error) => {
                funding.cancel();
                if let Ok(mut state) = funding
                    .0
                    .state
                    .as_ref()
                    .expect("actual original state")
                    .lock()
                    && let Some(early) = state.early_reader_input.as_mut()
                {
                    drop(early.task.take());
                    early.prepared = false;
                }
                Err(error)
            }
        }
    }
}
