//! One original reading Job's service-only Host preparation. Reservation owns
//! no credential. The only runnable form consumes a genuine confined Hello/
//! Start proof and the same original startup debit before entering the existing
//! process-owned driver. Check/discovery retain their NN-only path.
use super::*;
use crate::hdfs_account::reading::{ReaderStartupDebit, ReadingOperationAccount};
use crate::hdfs_reader_export::{
    HdfsRetainedSourceOwner, ObservedReaderEndpoints, VerifiedReaderProfile,
};
use prisena_format_plugin_contract::{
    hdfs_reader::{Budget, Correlation},
    reader_grant::{NativeIdentity, native_identity_fingerprint},
};
use prisena_format_plugin_host::hdfs_reader_startup::ConfinedReader;
use sha2::{Digest, Sha256};
mod capsule;
#[cfg(test)]
mod tests;
pub(crate) use capsule::PreparedReaderCapsule;

pub(crate) struct ReservedReaderPreparation {
    operation: HdfsCheckOperation,
    source: HdfsRetainedSourceOwner,
    budget: Budget,
    _payment: ledger::Permit,
}
pub(crate) struct ReaderPreparationFence(ControlArc<AuthorityControl>);
impl ReaderPreparationFence {
    pub(crate) fn check(&self) -> Result<()> {
        self.0.publication_current().map(|_| ())
    }
    pub(crate) fn deadline(&self) -> Instant {
        self.0.deadline
    }
}
pub(crate) struct BoundReaderPreparation {
    pub(super) operation: HdfsCheckOperation,
    pub(super) request: ReaderPreparationRequest,
}
pub(super) struct ReaderPreparationRequest {
    source: HdfsRetainedSourceOwner,
    correlation: Correlation,
    bootstrap_digest: [u8; 32],
    supply_nonce: [u8; 32],
    profile: VerifiedReaderProfile,
    _payment: ledger::Permit,
}
impl ConnectionAuthority {
    /// Private native caller only: the actual Job capture reserves before
    /// starting its Reader so its unique acquisition identity can enter that
    /// Reader's Bootstrap. Vault/AS/TGS work cannot run until bind_confined.
    pub(crate) fn reserve_reader_preparation(
        &mut self,
        original: &ReadingOperationAccount,
        source: &HdfsRetainedSourceOwner,
    ) -> Result<ReservedReaderPreparation> {
        original
            .preparation_account()
            .checkpoint()
            .map_err(|_| HdfsAccessFailure::Funding)?;
        let observation = source.observation();
        if observation
            .content()
            .map_err(|_| HdfsAccessFailure::Authority)?
            .is_none()
        {
            return Err(HdfsAccessFailure::Authority);
        }
        let identity = observation.identity();
        let deadline = original
            .frozen()
            .deadline()
            .min(Instant::now() + Duration::from_secs(15));
        let mut operation = self.reserve_hdfs_operation_until(
            &identity.connection_id,
            &identity.connection_revision,
            HdfsAcquisitionKind::ForegroundDirect,
            original.preparation_account().clone(),
            deadline,
        )?;
        operation.close_account_on_drain = false;
        if operation.identity.credential_binding_id != identity.credential_binding_id
            || &operation.config != observation.configuration()
        {
            return Err(HdfsAccessFailure::Authority);
        }
        let payment = original
            .preparation_account()
            .reserve_kerberos_owned(
                std::mem::size_of::<ReservedReaderPreparation>()
                    + std::mem::size_of::<BoundReaderPreparation>()
                    + std::mem::size_of::<ReaderPreparationRequest>()
                    + prisena_hdfs_auth::MAX_SELECTED_BINDINGS
                        * std::mem::size_of::<&prisena_hdfs_contract::ServiceBinding>(),
            )
            .map_err(|_| HdfsAccessFailure::Funding)?;
        Ok(ReservedReaderPreparation {
            operation,
            source: source.clone(),
            budget: original.frozen().requested_reader_budget(),
            _payment: payment,
        })
    }
}
impl ReservedReaderPreparation {
    pub(crate) fn fence(&self) -> ReaderPreparationFence {
        ReaderPreparationFence(self.operation.control.clone())
    }
    /// Correlates this unique planned acquisition, never the earlier Activation
    /// observation. No keytab read, AS/TGS, credential cache or refresh occurs.
    pub(crate) fn credential_generation(&self) -> [u8; 32] {
        let mut hash = Sha256::new();
        hash.update(b"prisena-hdfs-reader-acquisition-generation-v1\0");
        hash.update(self.operation.identity.generation);
        hash.finalize().into()
    }
    pub(crate) fn bind_confined(
        self,
        original: &ReadingOperationAccount,
        startup: &ReaderStartupDebit,
        reader: &ConfinedReader<'_>,
    ) -> Result<BoundReaderPreparation> {
        self.operation.control.check()?;
        let correlation = reader.bootstrap().correlation();
        if !startup.matches(original.preparation_account(), correlation)
            || !startup.matches(&self.operation.account, correlation)
            || reader.bootstrap().budget() != self.budget
            || self.budget != original.frozen().requested_reader_budget()
            || correlation.credential_generation != self.credential_generation()
        {
            return Err(HdfsAccessFailure::Authority);
        }
        let observation = self.source.observation();
        let fingerprint = |kind, actual: &str| {
            native_identity_fingerprint(kind, actual).map_err(|_| HdfsAccessFailure::Authority)
        };
        if correlation.source
            != fingerprint(
                NativeIdentity::RetainedSource,
                self.source.source_reference(),
            )?
            || correlation.format_worker_epoch
                != fingerprint(
                    NativeIdentity::FormatWorkerEpoch,
                    self.source.worker_epoch(),
                )?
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
            || correlation.connection_revision != self.source.source_epoch()
            || correlation.source_readiness != self.source.readiness()
            || correlation.witness_fingerprint
                != crate::hdfs_reader_export::observed_content_fingerprint(
                    original.preparation_account(),
                    observation,
                )
                .map_err(|_| HdfsAccessFailure::Authority)?
        {
            return Err(HdfsAccessFailure::Authority);
        }
        let endpoints =
            ObservedReaderEndpoints::from_observation(original.preparation_account(), observation)
                .map_err(|_| HdfsAccessFailure::Authority)?;
        if !endpoints.matches_bootstrap(reader.bootstrap()) {
            return Err(HdfsAccessFailure::Authority);
        }
        let profile = crate::hdfs_reader_export::verify_reader_profile(reader, original)
            .map_err(|_| HdfsAccessFailure::Funding)?;
        Ok(BoundReaderPreparation {
            operation: self.operation,
            request: ReaderPreparationRequest {
                source: self.source,
                correlation: *correlation,
                bootstrap_digest: reader.bootstrap().digest(),
                supply_nonce: reader.supply_nonce(),
                profile,
                _payment: self._payment,
            },
        })
    }
}

/// Only checked, exact selected service owners escape the acquisition body.
/// No keytab/TGT, raw principal strings from a ticket or new allowance survives.
pub(crate) struct PreparedReaderServices {
    pub(super) identity: HdfsOperationIdentity,
    source: HdfsRetainedSourceOwner,
    services: prisena_hdfs_auth::OwnedAuthServices<ledger::Permit>,
    correlation: Correlation,
    bootstrap_digest: [u8; 32],
    supply_nonce: [u8; 32],
    profile: VerifiedReaderProfile,
    control: ControlArc<AuthorityControl>,
    pub(super) expires_at: i64,
    _payment: ledger::Permit,
    _request_payment: ledger::Permit,
}
impl PreparedReaderServices {
    pub(crate) fn source(&self) -> &HdfsRetainedSourceOwner {
        &self.source
    }
    pub(crate) fn profile(&self) -> &VerifiedReaderProfile {
        &self.profile
    }
    pub(crate) fn identity(&self) -> &HdfsOperationIdentity {
        &self.identity
    }
    pub(crate) fn service_count(&self) -> usize {
        self.services.len()
    }
    pub(crate) fn credential(
        &self,
        ordinal: usize,
    ) -> Option<&krb5::checked::CheckedServiceCredential> {
        self.services.credential(ordinal)
    }
    pub(crate) fn matches_confined(&self, reader: &ConfinedReader<'_>) -> bool {
        self.correlation == *reader.bootstrap().correlation()
            && self.bootstrap_digest == reader.bootstrap().digest()
            && self.supply_nonce == reader.supply_nonce()
    }
}
impl HdfsCheckOperation {
    pub(super) async fn run_reader_preparation(
        &mut self,
        request: ReaderPreparationRequest,
    ) -> Result<PreparedReaderServices> {
        let _config_payment = self
            .account
            .reserve_kerberos_owned(256 * 1024)
            .map_err(|_| HdfsAccessFailure::Funding)?;
        let config = self.config.clone();
        #[cfg(test)]
        if let Some(backend) = self.backend.take() {
            return self
                .run_reader_preparation_with(request, &backend.io, &config)
                .await;
        }
        let control = self.control.clone();
        let account = self.account.clone();
        let _io_payment = account
            .reserve_kerberos_owned(std::mem::size_of::<kdc::KdcIo<'_>>())
            .map_err(|_| HdfsAccessFailure::Funding)?;
        let io = kdc::KdcIo::new(config.config(), &control, &account)?;
        self.run_reader_preparation_with(request, &io, &config)
            .await
    }
    async fn run_reader_preparation_with<I: dispatch::TrackedIo>(
        &mut self,
        request: ReaderPreparationRequest,
        io: &I,
        config: &HdfsConnectionSettingsV1,
    ) -> Result<PreparedReaderServices> {
        self.control.check()?;
        let services = self
            .acquire_reader_services(request.source.observation(), io, config)
            .await?;
        let expires_at = (0..services.len()).try_fold(i64::MAX, |earliest, n| {
            services
                .credential(n)
                .map(|c| earliest.min(c.endtime()))
                .ok_or(HdfsAccessFailure::Authority)
        })?;
        if self.control.check()?.seconds() >= expires_at {
            return Err(HdfsAccessFailure::Credential(
                crate::connection_registry::ConnectionAvailability::Expired,
            ));
        }
        let owner = self
            .account
            .reserve_kerberos_owned(
                std::mem::size_of::<PreparedReaderServices>()
                    + self.identity.connection_id.len()
                    + self.identity.connection_revision.len()
                    + self.identity.credential_binding_id.len(),
            )
            .map_err(|_| HdfsAccessFailure::Funding)?;
        Ok(PreparedReaderServices {
            identity: self.identity.clone(),
            source: request.source,
            services,
            correlation: request.correlation,
            bootstrap_digest: request.bootstrap_digest,
            supply_nonce: request.supply_nonce,
            profile: request.profile,
            expires_at,
            control: self.control.clone(),
            _payment: owner,
            _request_payment: request._payment,
        })
    }
    /// The confined-only request body calls this shared acquisition kernel.
    /// Unit peers can test protocol/funding/drain without manufacturing a
    /// successful native qualification or a confined process proof.
    async fn acquire_reader_services<I: dispatch::TrackedIo>(
        &mut self,
        observation: &HdfsFileObservation,
        io: &I,
        config: &HdfsConnectionSettingsV1,
    ) -> Result<prisena_hdfs_auth::OwnedAuthServices<ledger::Permit>> {
        self.control.check()?;
        let _subset_payment = self
            .account
            .reserve_kerberos_owned(std::mem::size_of::<
                [&prisena_hdfs_contract::ServiceBinding; prisena_hdfs_auth::MAX_SELECTED_BINDINGS],
            >())
            .map_err(|_| HdfsAccessFailure::Funding)?;
        if observation.configuration() != config
            || observation.identity().credential_binding_id != self.identity.credential_binding_id
        {
            return Err(HdfsAccessFailure::Authority);
        }
        let mut subset = [config.config().namenode(); prisena_hdfs_auth::MAX_SELECTED_BINDINGS];
        let mut count = 1;
        for (index, numeric, service) in observation.datanodes() {
            let mapping = config
                .config()
                .datanode_mappings()
                .get(index)
                .ok_or(HdfsAccessFailure::Authority)?;
            if mapping.service() != service
                || service.endpoint().ip_addr() != Some(numeric.ip())
                || service.endpoint().port() != numeric.port()
            {
                return Err(HdfsAccessFailure::Authority);
            }
            *subset.get_mut(count).ok_or(HdfsAccessFailure::Authority)? = mapping.service();
            count += 1;
        }
        let services = self
            .acquire_selected_services(config, io, &subset[..count], Duration::from_secs(60))
            .await?
            .into_owned();
        if services.len() != count {
            return Err(HdfsAccessFailure::Authority);
        }
        Ok(services)
    }
}
