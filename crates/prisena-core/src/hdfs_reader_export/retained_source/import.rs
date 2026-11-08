//! The actual original-payer entrance. Its move-only custody can only come
//! from the native accepted Open after the complete source/profile selection.
use super::*;
use crate::hdfs_account::reading::ReadingOperationAccount;
use crate::host::OriginalHdfsSourceCustody;
use prisena_format_plugin_contract::reader_open_requirements::ImportQuote;

/// The original Open import has its own debt; it never retains a SourceRoot,
/// a Source execution owner or a later Format partition.
struct ImportIdentity {
    source: String,
    worker: String,
    pregrant: [u8; 32],
}
pub(super) struct ImportState {
    pub(super) attempted: bool,
    pub(super) work_retired: bool,
    bootstrap_values_retired: bool,
    pub(super) receiver_retired: bool,
    pub(super) fault: bool,
    pub(super) supervision_lost: bool,
    pub(super) epoch_reaped: bool,
    pub(super) capture_taken: bool,
    work: Option<Permit>,
    _bootstrap_values: Option<Permit>,
    notification: Option<Permit>,
    pub(super) producer: crate::hdfs_account::reading::OriginalFormatProducer,
}
struct ImportDebt {
    identity: ImportIdentity,
    state: Option<Mutex<ImportState>>,
    original: OperationAccount,
    payment: Option<Permit>,
}
impl ImportDebt {
    fn state(&self) -> std::sync::MutexGuard<'_, ImportState> {
        match self.state.as_ref().expect("original import state").lock() {
            Ok(state) => state,
            Err(poison) => {
                let mut state = poison.into_inner();
                state.fault = true;
                state
            }
        }
    }
}
impl Drop for ImportDebt {
    fn drop(&mut self) {
        let mutex = self.state.take().expect("original import state");
        let mut state = match mutex.into_inner() {
            Ok(state) => state,
            Err(poison) => {
                let mut state = poison.into_inner();
                state.fault = true;
                state
            }
        };
        if state.fault
            || (state.attempted
                && !(state.work_retired
                    && state.bootstrap_values_retired
                    && state.receiver_retired
                    && (!state.supervision_lost || state.epoch_reaped)))
        {
            state.producer.unresolved();
            std::mem::forget(state.work.take());
            std::mem::forget(state._bootstrap_values.take());
            std::mem::forget(state.notification.take());
            std::mem::forget(self.payment.take());
        }
    }
}
pub(crate) struct SourceImportControl(ControlArc<ImportDebt>);
impl SourceImportControl {
    pub(super) fn state(&self) -> std::sync::MutexGuard<'_, ImportState> {
        self.0.state()
    }
    pub(super) fn original_account(&self) -> &OperationAccount {
        &self.0.original
    }
    pub(crate) fn retain(&self) -> Self {
        Self(self.0.clone())
    }
    pub(super) fn matches(&self, source: &str, worker: &str, pregrant: &[u8; 32]) -> bool {
        self.0.identity.source == source
            && self.0.identity.worker == worker
            && &self.0.identity.pregrant == pregrant
    }
    pub(super) fn reserve_notification(
        &self,
    ) -> std::result::Result<(), prisena_format_plugin_host::WorkerConnectionError> {
        let mut state = self.0.state();
        if state.fault || state.supervision_lost || state.attempted || state.notification.is_some()
        {
            return Err(prisena_format_plugin_host::WorkerConnectionError::InvalidRequest);
        }
        let payment = self
            .0
            .original
            .reserve_import_retirement_notification()
            .map_err(|_| prisena_format_plugin_host::WorkerConnectionError::CapacityExceeded)?;
        if !self
            .0
            .original
            .matches_import_retirement_notification(&payment)
        {
            return Err(prisena_format_plugin_host::WorkerConnectionError::InvalidRequest);
        }
        state.notification = Some(payment);
        Ok(())
    }
    pub(super) fn unresolved(&self) {
        let mut state = self.0.state();
        state.supervision_lost = true;
        state.producer.unresolved();
    }
    pub(super) fn import_retired(
        &self,
        proof: prisena_format_plugin_host::AuthenticatedOpenImportWorkRetired,
    ) -> std::result::Result<(), prisena_format_plugin_host::WorkerConnectionError> {
        let failure = prisena_format_plugin_host::WorkerConnectionError::ProtocolFailure;
        if !self.matches(
            proof.source_reference(),
            proof.worker_epoch(),
            proof.pregrant_nonce(),
        ) {
            return Err(failure);
        }
        let mut state = self.0.state();
        if state.fault || state.supervision_lost || !state.attempted || state.work_retired {
            return Err(failure);
        }
        state
            .producer
            .retired_after_import(proof)
            .map_err(|_| failure)?;
        state.work_retired = true;
        Ok(())
    }
    pub(super) fn bootstrap_values_retired(
        &self,
        proof: prisena_format_plugin_host::AuthenticatedOpenImportBootstrapValuesRetired,
    ) -> std::result::Result<(), prisena_format_plugin_host::WorkerConnectionError> {
        let failure = prisena_format_plugin_host::WorkerConnectionError::ProtocolFailure;
        if !self.matches(
            proof.source_reference(),
            proof.worker_epoch(),
            proof.pregrant_nonce(),
        ) {
            return Err(failure);
        }
        let mut state = self.0.state();
        if state.fault
            || state.supervision_lost
            || !state.attempted
            || !state.work_retired
            || state.bootstrap_values_retired
        {
            return Err(failure);
        }
        state.bootstrap_values_retired = true;
        // The opaque fact follows physical retirement of the original remote
        // buffers and controls. Import WORK/join never returns this share.
        drop(state._bootstrap_values.take());
        Ok(())
    }
    pub(super) fn no_accepted_job(
        &self,
        proof: prisena_format_plugin_host::AuthenticatedNoAcceptedJobRetired,
    ) -> std::result::Result<(), prisena_format_plugin_host::WorkerConnectionError> {
        let failure = prisena_format_plugin_host::WorkerConnectionError::ProtocolFailure;
        if proof.role() != prisena_format_plugin_host::RetirementRole::OpenImport
            || !self.matches(
                proof.source_reference(),
                proof.worker_epoch(),
                proof.pregrant_nonce(),
            )
        {
            return Err(failure);
        }
        let mut state = self.0.state();
        if state.fault || state.supervision_lost || !state.attempted || state.work_retired {
            return Err(failure);
        }
        state
            .producer
            .retired_after_no_accepted(proof)
            .map_err(|_| failure)?;
        state.work_retired = true;
        Ok(())
    }
    pub(super) fn epoch_reaped(
        &self,
        proof: Box<prisena_format_plugin_host::AuthenticatedSubscriptionEpochReaped>,
    ) -> std::result::Result<(), prisena_format_plugin_host::WorkerConnectionError> {
        let failure = prisena_format_plugin_host::WorkerConnectionError::ProtocolFailure;
        if proof.role() != prisena_format_plugin_host::RetirementRole::OpenImport
            || !self.matches(
                proof.source_reference(),
                proof.worker_epoch(),
                proof.pregrant_nonce(),
            )
        {
            return Err(failure);
        }
        let mut state = self.0.state();
        if state.fault || !state.attempted || state.epoch_reaped {
            return Err(failure);
        }
        // The sealed conversion destroys the exact future Box backing before
        // yielding the physical waiter fact. Do not move the large payload
        // out and allow its allocation to outlive a ledger refund.
        let epoch = proof.into_import_epoch().ok_or(failure)?;
        state
            .producer
            .retired_after_epoch(epoch)
            .map_err(|_| failure)?;
        state.work_retired = true;
        state.bootstrap_values_retired = true;
        drop(state._bootstrap_values.take());
        state.epoch_reaped = true;
        Ok(())
    }
    pub(super) fn receiver_retired(
        &self,
        proof: prisena_format_plugin_host::NativeReceiverRetired,
    ) -> std::result::Result<(), prisena_format_plugin_host::WorkerConnectionError> {
        let failure = prisena_format_plugin_host::WorkerConnectionError::ProtocolFailure;
        if proof.role() != prisena_format_plugin_host::RetirementRole::OpenImport
            || !self.matches(
                proof.source_reference(),
                proof.worker_epoch(),
                proof.pregrant_nonce(),
            )
        {
            return Err(failure);
        }
        let mut state = self.0.state();
        if proof.uninstalled() {
            if state.fault || state.supervision_lost || state.attempted || state.receiver_retired {
                return Err(failure);
            }
            // Only this unused observer is gone. No FD/producer/source proof is
            // fabricated; their independent owners still govern their loans.
            state.receiver_retired = true;
            drop(state.notification.take());
            return Ok(());
        }
        if proof.never_attempted() {
            if state.fault || state.supervision_lost || state.receiver_retired || state.work_retired
            {
                return Err(failure);
            }
            state
                .producer
                .prepared_never_attempted(&proof)
                .map_err(|_| failure)?;
            state.attempted = false;
            state.bootstrap_values_retired = true;
            drop(state._bootstrap_values.take());
            state.receiver_retired = true;
            return Ok(());
        }
        if state.fault
            || !state.work_retired
            || !state.bootstrap_values_retired
            || state.receiver_retired
            || (state.supervision_lost && !state.epoch_reaped)
        {
            return Err(failure);
        }
        state.receiver_retired = true;
        Ok(())
    }
    fn reserve(
        original: &OperationAccount,
        identity: &Identity,
        quote: ImportQuote,
        producer: crate::hdfs_account::reading::OriginalFormatProducer,
        bootstrap_values: Permit,
    ) -> Result<Self> {
        if !bootstrap_values.belongs_to(original)
            || bootstrap_values.claim()
                != (crate::hdfs_account::Live {
                    bytes: quote
                        .bootstrap_values_bytes
                        .checked_add(std::mem::size_of::<Permit>())
                        .ok_or(SourceRetirementFailure::Funding)?,
                    ipc_bytes: quote.bootstrap_ipc_bytes,
                    ..crate::hdfs_account::Live::default()
                })
        {
            return Err(SourceRetirementFailure::Funding);
        }
        let bytes = shared_layout::<ImportDebt>()?
            .checked_add(MUTEX_BACKING_BYTES)
            .and_then(|n| n.checked_add(std::mem::size_of::<NativeSourceImport>()))
            .and_then(|n| n.checked_add(identity.source_reference.len()))
            .and_then(|n| n.checked_add(identity.worker_epoch.len()))
            .ok_or(SourceRetirementFailure::Funding)?;
        let payment = original
            .reserve_owned(bytes)
            .map_err(|_| SourceRetirementFailure::Funding)?;
        // The future Format sender was independently prepaid in the SAME
        // original producer and moves to SETTLEMENT_CONTROL. Import owns only
        // its own gate/readiness/sender; its join cannot refund Format control.
        let import_bytes = quote
            .open_control_bytes
            .checked_sub(quote.format_retirement_bytes)
            .filter(|bytes| *bytes >= quote.import_retirement_bytes)
            .ok_or(SourceRetirementFailure::Funding)?;
        let work = original
            .reserve_ipc_owned(import_bytes)
            .map_err(|_| SourceRetirementFailure::Funding)?;
        let copy = |value: &str| -> Result<String> {
            let mut copied = String::new();
            copied
                .try_reserve_exact(value.len())
                .map_err(|_| SourceRetirementFailure::Funding)?;
            if copied.capacity() != value.len() {
                return Err(SourceRetirementFailure::Funding);
            }
            copied.push_str(value);
            Ok(copied)
        };
        let debt = ControlArc::new(ImportDebt {
            identity: ImportIdentity {
                source: copy(&identity.source_reference)?,
                worker: copy(&identity.worker_epoch)?,
                pregrant: identity.pregrant_nonce,
            },
            state: Some(Mutex::new(ImportState {
                attempted: false,
                work_retired: false,
                bootstrap_values_retired: false,
                receiver_retired: false,
                fault: false,
                supervision_lost: false,
                epoch_reaped: false,
                capture_taken: false,
                work: Some(work),
                _bootstrap_values: Some(bootstrap_values),
                notification: None,
                producer,
            })),
            original: original.clone(),
            payment: Some(payment),
        });
        drop(debt.state());
        Ok(Self(debt))
    }
}

#[must_use = "install the independently paid source/import receiver before any FD or Submit"]
pub(crate) struct NativeSourceImport {
    source: HdfsRetainedSourceOwner,
    retirement: HdfsSourceRetirement,
    reading: ReadingOperationAccount,
    quote: ImportQuote,
    control: SourceImportControl,
}
impl NativeSourceImport {
    pub(crate) fn source(&self) -> &HdfsRetainedSourceOwner {
        &self.source
    }
    pub(crate) fn original_deadline(&self) -> std::time::Instant {
        self.reading.frozen().deadline()
    }
    pub(crate) fn from_original(custody: OriginalHdfsSourceCustody<'_>) -> Result<Self> {
        custody
            .check_current()
            .map_err(|_| SourceRetirementFailure::Unavailable)?;
        let parts = custody.into_parts();
        let source_epoch = parts.identity.source_epoch();
        let readiness = parts.identity.readiness();
        let release_nonce = parts.identity.release_nonce();
        let pregrant_nonce = parts.identity.pregrant_nonce();
        let metadata_profile_digest = parts.identity.metadata_profile_digest();
        let witness_fingerprint = parts.identity.witness_fingerprint();
        let (source_reference, worker_epoch) = parts.identity.into_ids();
        let observation = parts.observation;
        let mut reading = parts.reading;
        let source_account = parts.source_account;
        let original_job = parts.original_job;
        let quote = parts.quote;
        let identity = Identity {
            source_reference,
            worker_epoch,
            source_epoch,
            readiness,
            release_nonce,
            pregrant_nonce,
            metadata_profile_digest,
            witness_fingerprint,
        };
        let host_bytes = observation
            .retained_requested_bytes()
            .and_then(|n| n.checked_add(shared_layout::<LocalSource>().ok()?))
            .ok_or(SourceRetirementFailure::Funding)?;
        let control_bytes = shared_layout::<Debt>()?
            .checked_add(MUTEX_BACKING_BYTES)
            .and_then(|n| n.checked_add(identity.source_reference.capacity()))
            .and_then(|n| n.checked_add(identity.worker_epoch.capacity()))
            .ok_or(SourceRetirementFailure::Funding)?;
        let host_payment = source_account
            .reserve_owned(host_bytes)
            .map_err(|_| SourceRetirementFailure::Funding)?;
        let worker_payment = source_account
            .reserve_ipc_owned(quote.witness_bytes)
            .map_err(|_| SourceRetirementFailure::Funding)?;
        let control_payment = source_account
            .reserve_owned(control_bytes)
            .map_err(|_| SourceRetirementFailure::Funding)?;
        let retirement_queue = original_job
            .reserve_queue(std::mem::size_of::<HdfsSourceRetirement>())
            .map_err(|_| SourceRetirementFailure::Funding)?;
        let bootstrap_values = reading
            .reserve_bootstrap_values(quote.bootstrap_values_bytes, quote.bootstrap_ipc_bytes)
            .map_err(|_| SourceRetirementFailure::Funding)?;
        let control = SourceImportControl::reserve(
            &original_job,
            &identity,
            quote,
            parts.producer,
            bootstrap_values,
        )?;
        original_job
            .checkpoint()
            .map_err(|_| SourceRetirementFailure::Unavailable)?;
        let (source, retirement) = HdfsRetainedSourceOwner::from_open(HdfsSourceOpenAdmission {
            identity,
            observation,
            source_account,
            original_open_account: original_job,
            host_payment,
            worker_payment,
            control_payment,
            retirement_queue,
            worker_requested_backing: quote.witness_bytes,
        })?;
        // The retained debt now owns the same identity backing under its own
        // earlier payment. No allocation or payment was moved into a new pool.
        drop(parts.custody_payment);
        Ok(Self {
            source,
            retirement,
            reading,
            quote,
            control,
        })
    }
    pub(crate) fn quote(&self) -> ImportQuote {
        self.quote
    }
    pub(crate) fn into_parts(
        self,
    ) -> (
        HdfsRetainedSourceOwner,
        HdfsSourceRetirement,
        ReadingOperationAccount,
        SourceImportControl,
    ) {
        (self.source, self.retirement, self.reading, self.control)
    }
}
