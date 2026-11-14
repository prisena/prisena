//! Independent SourceRoot, Open-import and per-reading Format subscriptions.
//! Each sink retains only its own original debt, never an execution Source/Job.
use super::*;
use crate::hdfs_account::reading::{NativeReaderValueSettlement, OriginalFormatProducer};
use crate::hdfs_reader_startup::SelectedNativeStartupQualification;
use prisena_format_plugin_contract::{
    reader_grant::{NativeIdentity, native_identity_fingerprint},
    reader_partition::FormatPartitionGrant,
};
use prisena_format_plugin_host::{
    HostChannelJob, HostReaderReadiness, NativeReceiverRetired, NativeRetirementSink,
    PreparedHostJob, ReaderRetirementSource, RetirementFact, RetirementNode, RetirementRole,
    WorkerConnection, WorkerConnectionError,
};

const FAILURE: WorkerConnectionError = WorkerConnectionError::ProtocolFailure;
fn node_bytes<S: NativeRetirementSink>() -> std::result::Result<usize, WorkerConnectionError> {
    RetirementNode::<S>::requested_layout()
        .size()
        .checked_add(RetirementNode::<S>::keeper_layout().size())
        // The sole-waiter path may later allocate exactly this Box. Prepay
        // that actual backing from this SAME role before FD/Submit, and keep
        // it covered through proof consumption and physical deallocation.
        .and_then(|n| n.checked_add(RetirementNode::<S>::epoch_proof_layout().size()))
        .ok_or(WorkerConnectionError::CapacityExceeded)
}
fn same_source(identity: &Identity, source: &str, worker: &str, pregrant: &[u8; 32]) -> bool {
    identity.source_reference == source
        && identity.worker_epoch == worker
        && &identity.pregrant_nonce == pregrant
}

pub(crate) struct SourceTransferController {
    retirement: HdfsSourceRetirement,
    import: SourceImportControl,
}
impl SourceTransferController {
    /// Both role receivers were installed before this controller was returned.
    /// Atomically burn the original Source/import/producer possibilities before
    /// the actual native Submit/metadata delivery entrance can send any right.
    pub(crate) fn begin_metadata_delivery(
        &mut self,
        source: &HdfsRetainedSourceOwner,
    ) -> Result<HdfsSourceTransfer> {
        if !self.retirement.debt.same(&source.0.debt) {
            return Err(SourceRetirementFailure::Identity);
        }
        let identity = &self.retirement.debt.identity;
        if !self.import.matches(
            &identity.source_reference,
            &identity.worker_epoch,
            &identity.pregrant_nonce,
        ) {
            return Err(SourceRetirementFailure::Identity);
        }
        let mut source_state = self.retirement.debt.state();
        let mut import_state = self.import.state();
        if source_state.fault
            || source_state.supervision_lost
            || source_state.local_retired
            || source_state.remote.attempted
            || source_state.remote.worker_reaped
            || import_state.fault
            || import_state.supervision_lost
            || import_state.attempted
        {
            return Err(SourceRetirementFailure::AlreadyAttempted);
        }
        import_state
            .producer
            .dispatch_possible()
            .map_err(|_| SourceRetirementFailure::Unavailable)?;
        source_state.remote.attempted = true;
        import_state.attempted = true;
        Ok(HdfsSourceTransfer {
            source: source.clone(),
        })
    }
}

pub(crate) struct SourceRetirementSink {
    retirement: HdfsSourceRetirement,
    notification: Option<RootReservation>,
    receiver_known: bool,
}
impl Drop for SourceRetirementSink {
    fn drop(&mut self) {
        if !self.receiver_known {
            self.retirement.unresolved();
            std::mem::forget(self.notification.take());
        }
    }
}
impl SourceRetirementSink {
    pub(crate) fn install(
        retirement: HdfsSourceRetirement,
        control: SourceImportControl,
        prepared: &PreparedHostJob,
        connection: &WorkerConnection,
    ) -> std::result::Result<SourceTransferController, WorkerConnectionError> {
        let identity = &retirement.debt.identity;
        if !control.matches(
            &identity.source_reference,
            &identity.worker_epoch,
            &identity.pregrant_nonce,
        ) {
            return Err(WorkerConnectionError::InvalidRequest);
        }
        let source_payment = retirement
            .debt
            .source_account
            .reserve_source_retirement_notification()
            .map_err(|_| WorkerConnectionError::CapacityExceeded)?;
        if !retirement
            .debt
            .source_account
            .matches_source_retirement_notification(&source_payment)
        {
            return Err(WorkerConnectionError::InvalidRequest);
        }
        control.reserve_notification()?;
        let controller = SourceTransferController {
            retirement: HdfsSourceRetirement {
                debt: retirement.debt.clone(),
            },
            import: control.retain(),
        };
        let source = RetirementNode::for_prepared_source(
            prepared,
            Self {
                retirement,
                notification: Some(source_payment),
                receiver_known: false,
            },
        )?;
        let import =
            RetirementNode::for_prepared_import(prepared, ImportRetirementSink { control })?;
        let source = Box::new(source);
        let import = Box::new(import);
        if let Err(refusal) = connection.install_reader_retirement(prepared, source) {
            let error = refusal.error;
            let _ = refusal.node.discard_uninstalled();
            let _ = import.discard_uninstalled();
            return Err(error);
        }
        if let Err(refusal) = connection.install_reader_retirement(prepared, import) {
            let error = refusal.error;
            let _ = refusal.node.discard_uninstalled();
            return Err(error);
        }
        Ok(controller)
    }
}
impl NativeRetirementSink for SourceRetirementSink {
    fn observed(&mut self, fact: RetirementFact) -> std::result::Result<(), WorkerConnectionError> {
        match fact {
            RetirementFact::Source(proof) => {
                self.retirement.source_released(proof).map_err(|_| FAILURE)
            }
            RetirementFact::NoAcceptedJob(proof) => {
                if proof.role() != RetirementRole::SourceRoot
                    || !same_source(
                        &self.retirement.debt.identity,
                        proof.source_reference(),
                        proof.worker_epoch(),
                        proof.pregrant_nonce(),
                    )
                {
                    return Err(FAILURE);
                }
                let mut state = self.retirement.debt.state();
                if state.fault || !state.remote.attempted || state.remote.source_released {
                    return Err(FAILURE);
                }
                state.remote.source_released = true;
                Ok(())
            }
            RetirementFact::EpochReaped(proof) => {
                if proof.role() != RetirementRole::SourceRoot
                    || !same_source(
                        &self.retirement.debt.identity,
                        proof.source_reference(),
                        proof.worker_epoch(),
                        proof.pregrant_nonce(),
                    )
                {
                    return Err(FAILURE);
                }
                self.retirement
                    .worker_reaped(proof.into_source_epoch().ok_or(FAILURE)?)
                    .map_err(|_| FAILURE)
            }
            _ => Err(FAILURE),
        }
    }
    fn unresolved(&mut self) {
        self.retirement.unresolved();
    }
    fn receiver_retired(
        mut self,
        proof: NativeReceiverRetired,
    ) -> std::result::Result<(), WorkerConnectionError> {
        if proof.role() != RetirementRole::SourceRoot {
            return Err(FAILURE);
        }
        if proof.uninstalled() {
            let identity = &self.retirement.debt.identity;
            if !same_source(
                identity,
                proof.source_reference(),
                proof.worker_epoch(),
                proof.pregrant_nonce(),
            ) {
                return Err(FAILURE);
            }
            let mut state = self.retirement.debt.state();
            if state.fault
                || state.supervision_lost
                || state.remote.attempted
                || state.remote.receiver_retired
            {
                return Err(FAILURE);
            }
            state.remote.receiver_retired = true;
            self.receiver_known = true;
            return Ok(());
        }
        if proof.never_attempted() {
            let identity = &self.retirement.debt.identity;
            if !same_source(
                identity,
                proof.source_reference(),
                proof.worker_epoch(),
                proof.pregrant_nonce(),
            ) {
                return Err(FAILURE);
            }
            let mut state = self.retirement.debt.state();
            if state.fault || state.supervision_lost || state.remote.receiver_retired {
                return Err(FAILURE);
            }
            // Only this consuming native proof can distinguish a deliberately
            // early Core possibility marker from an actual published right.
            state.remote.attempted = false;
            state.remote.receiver_retired = true;
            self.receiver_known = true;
            return Ok(());
        }
        self.retirement
            .record_receiver_retired(
                proof.source_reference(),
                proof.worker_epoch(),
                proof.pregrant_nonce(),
            )
            .map_err(|_| FAILURE)?;
        self.receiver_known = true;
        Ok(())
    }
}

struct ImportRetirementSink {
    control: SourceImportControl,
}
impl NativeRetirementSink for ImportRetirementSink {
    fn observed(&mut self, fact: RetirementFact) -> std::result::Result<(), WorkerConnectionError> {
        match fact {
            RetirementFact::ImportWork(proof) => self.control.import_retired(proof),
            RetirementFact::ImportBootstrapValues(proof) => {
                self.control.bootstrap_values_retired(proof)
            }
            RetirementFact::NoAcceptedJob(proof) => self.control.no_accepted_job(proof),
            RetirementFact::EpochReaped(proof) => self.control.epoch_reaped(proof),
            _ => Err(FAILURE),
        }
    }
    fn unresolved(&mut self) {
        self.control.unresolved();
    }
    fn receiver_retired(
        self,
        proof: NativeReceiverRetired,
    ) -> std::result::Result<(), WorkerConnectionError> {
        self.control.receiver_retired(proof)
    }
}

/// Per-reading operation only. This is the actual native settlement, with no
/// SourceRoot/import controller or Source/Job/Task execution owner retained.
pub(crate) struct FormatRetirementSink {
    settlement: NativeReaderValueSettlement,
}
impl FormatRetirementSink {
    /// Actual selected Core receiver storage, including its future waiter
    /// proof allocation. Read-only requirement; this creates no credit or
    /// successful source qualification.
    pub(crate) fn requested_control_bytes() -> std::result::Result<usize, WorkerConnectionError> {
        node_bytes::<Self>()?
            .checked_add(HostReaderReadiness::requested_layout().size())
            .and_then(|n| n.checked_add(ReaderRetirementSource::requested_layout().size()))
            .ok_or(WorkerConnectionError::CapacityExceeded)
    }
    pub(crate) fn node(
        source: &HdfsRetainedSourceOwner,
        original: &OperationAccount,
        settlement: NativeReaderValueSettlement,
        readonly: &ReaderRetirementSource,
        job: &HostChannelJob,
        partition: FormatPartitionGrant,
    ) -> std::result::Result<Box<RetirementNode<Self>>, WorkerConnectionError> {
        if !settlement.belongs_to(original)
            || settlement.correlation() != &partition.source.correlation
        {
            return Err(WorkerConnectionError::InvalidRequest);
        }
        let bytes = Self::requested_control_bytes()?;
        let ready = job.reader_readiness(readonly)?;
        source.check_readiness(&ready, job)?;
        source
            .check_reader_correlation(original, settlement.correlation())
            .map_err(|_| FAILURE)?;
        let node = RetirementNode::for_format_job(
            readonly,
            job,
            partition,
            Self {
                settlement: settlement.retain_for_receiver(),
            },
            || {
                settlement
                    .begin_receiver(bytes, RetirementNode::<Self>::early_ipc_capacity_bytes())
                    .map_err(|_| WorkerConnectionError::CapacityExceeded)
            },
        )?;
        Ok(Box::new(node))
    }
}
impl NativeRetirementSink for FormatRetirementSink {
    fn observed(&mut self, fact: RetirementFact) -> std::result::Result<(), WorkerConnectionError> {
        match fact {
            RetirementFact::Values(proof) => self.settlement.released(proof).map_err(|_| FAILURE),
            RetirementFact::Work(proof) => self.settlement.work_retired(proof).map_err(|_| FAILURE),
            RetirementFact::EpochReaped(proof) => {
                if proof.role() != RetirementRole::Format {
                    return Err(FAILURE);
                }
                self.settlement
                    .format_epoch_reaped(proof.into_format_epoch().ok_or(FAILURE)?)
                    .map_err(|_| FAILURE)
            }
            _ => Err(FAILURE),
        }
    }
    fn unresolved(&mut self) { /* actual control-attempt debt remains with its sealed native owner */
    }
    fn receiver_retired(
        self,
        proof: NativeReceiverRetired,
    ) -> std::result::Result<(), WorkerConnectionError> {
        if proof.role() != RetirementRole::Format
            || proof.format_correlation() != Some(self.settlement.correlation())
        {
            return Err(FAILURE);
        }
        if proof.uninstalled() || proof.never_supplied() {
            return self
                .settlement
                .local_unused_receiver_retired(proof)
                .map_err(|_| FAILURE);
        }
        self.settlement
            .local_control_retired(proof.into_format_control().ok_or(FAILURE)?)
            .map_err(|_| FAILURE)
    }
}

impl HdfsRetainedSourceOwner {
    pub(crate) fn check_reader_correlation(
        &self,
        original: &OperationAccount,
        correlation: &prisena_format_plugin_contract::hdfs_reader::Correlation,
    ) -> Result<()> {
        let identity = &self.0.debt.identity;
        let observation = self.observation();
        let fingerprint = |kind, actual: &str| {
            native_identity_fingerprint(kind, actual).map_err(|_| SourceRetirementFailure::Identity)
        };
        let witness =
            crate::hdfs_reader_export::observed_content_fingerprint(original, observation)
                .map_err(|_| SourceRetirementFailure::Identity)?;
        if correlation.source
            != fingerprint(NativeIdentity::RetainedSource, &identity.source_reference)?
            || correlation.format_worker_epoch
                != fingerprint(NativeIdentity::FormatWorkerEpoch, &identity.worker_epoch)?
            || correlation.connection
                != fingerprint(
                    NativeIdentity::Connection,
                    &observation.identity().connection_id,
                )?
            || correlation.binding
                != fingerprint(
                    NativeIdentity::CredentialBinding,
                    &observation.identity().credential_binding_id,
                )?
            || correlation.connection_revision != identity.source_epoch
            || correlation.source_readiness != identity.readiness
            || correlation.witness_fingerprint != witness
        {
            return Err(SourceRetirementFailure::Identity);
        }
        Ok(())
    }
    pub(crate) fn check_readiness(
        &self,
        ready: &HostReaderReadiness,
        job: &HostChannelJob,
    ) -> std::result::Result<(), WorkerConnectionError> {
        let observation = self.observation();
        if !ready.belongs_to_job(job)
            || ready.source_reference() != self.source_reference()
            || ready.worker_epoch() != self.worker_epoch()
            || ready.connection_revision() != observation.identity().connection_revision
            || ready.source_readiness() != &self.readiness()
        {
            return Err(FAILURE);
        }
        Ok(())
    }
}
impl SourceImportControl {
    pub(crate) fn producer_for_readiness(
        &self,
        source: &HdfsRetainedSourceOwner,
        selected: &SelectedNativeStartupQualification,
        ready: &HostReaderReadiness,
        job: &HostChannelJob,
    ) -> std::result::Result<OriginalFormatProducer, WorkerConnectionError> {
        source.check_readiness(ready, job)?;
        selected.check_readiness(ready).map_err(|_| FAILURE)?;
        if !self.matches(
            ready.source_reference(),
            ready.worker_epoch(),
            ready.pregrant_nonce(),
        ) {
            return Err(FAILURE);
        }
        let mut state = self.state();
        if state.fault
            || state.supervision_lost
            || !state.attempted
            || state.work_retired
            || state.capture_taken
        {
            return Err(FAILURE);
        }
        let witness = crate::hdfs_reader_export::observed_content_fingerprint(
            self.original_account(),
            source.observation(),
        )
        .map_err(|_| FAILURE)?;
        if ready.witness_fingerprint() != &witness {
            return Err(FAILURE);
        }
        state.capture_taken = true;
        Ok(state.producer.retain())
    }
}

mod source_requirements;
pub use source_requirements::{
    NativeInitialRetirementSourceRequirements, native_initial_retirement_source_requirements,
    visit_native_initial_retirement_source_rows,
};
