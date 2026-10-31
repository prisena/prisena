//! Native-only FTPS vault acquisition and certificate trust transitions
//! (WP11b; owner D7 on map #912).
//!
//! Acquisition is per finite Browser operation (recommended default, as for
//! SFTP): `begin_ftps_acquisition` checks the exact Binding under the
//! registry lock, then `resolve` reads the vault outside it. No secret is
//! retained for a Mount's lifetime, so a locked vault refuses every later
//! pinned FTPS operation (gestures and background alike) as
//! CredentialUnavailable, while an operation that already acquired its
//! password finishes. A first contact (no trusted certificate yet) reads no
//! secret at all (WP11b review P2-6): `admit_ftps_first_contact` checks the
//! same Binding and trust facts, so a locked vault or a missing password
//! does not stop it from showing the server's certificate. Trust
//! transitions take only an opaque native observation reference from the
//! WebView; the pinned certificate always comes from the native observation.

use super::*;
use crate::ftps_certificate::{FtpsCertificateObservation, FtpsCertificateObservationKind};
use crate::ftps_credential::{ftps_password_from_payload, validate_ftps_credential_payload};
use crate::ftps_settings::FtpsCertificateFactsV1;
use crate::workspace_browser::driver::ftp::FtpCredentials;

/// The exact original Binding a Browser operation acquires for. Correlation
/// only: no field authorizes anything until the registry accepts it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FtpsBindingRequest {
    pub connection_id: String,
    pub connection_revision: String,
    pub credential_binding_id: String,
    pub trust_epoch: u64,
}

/// Why an FTPS acquisition was refused; never a value or vault diagnostic.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FtpsAcquisitionError {
    /// The Connection, Revision, Binding or trust epoch is no longer current:
    /// the Browser Root rebinds and waits for a gesture (D4).
    ConfigurationChanged,
    /// A current first-contact or changed-certificate observation is
    /// unresolved: no connection is attempted until it is confirmed/cleared.
    TrustUnresolved,
    /// Missing, locked, unavailable or invalid vault material.
    CredentialUnavailable(ConnectionAvailability),
    /// The certificate observation store could not keep this Connection's
    /// next observation without evicting one under review: no connection.
    ObservationCapacity,
}

/// One reserved acquisition, awaited without the registry lock.
pub struct FtpsCredentialResolution {
    store: Option<NativeCredentialStore>,
    binding_id: String,
    username: String,
    pin: Option<[u8; 32]>,
}

/// The Driver's material for one operation and the pin the registry holds
/// for its trust epoch. Opaque outside the core: no secret getter, Debug,
/// Clone or serde.
pub struct FtpsAcquiredMaterial {
    pub(crate) credentials: FtpCredentials,
    pub(crate) pin: Option<[u8; 32]>,
}

impl fmt::Debug for FtpsAcquiredMaterial {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("FtpsAcquiredMaterial([REDACTED])")
    }
}

impl fmt::Debug for FtpsCredentialResolution {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("FtpsCredentialResolution([REDACTED])")
    }
}

impl FtpsCredentialResolution {
    /// Read and decode the exact envelope. Lock/absence is a typed refusal;
    /// background resolution never opens an unlock sheet.
    pub async fn resolve(self) -> Result<FtpsAcquiredMaterial, FtpsAcquisitionError> {
        let store = self
            .store
            .ok_or(FtpsAcquisitionError::CredentialUnavailable(
                ConnectionAvailability::Unavailable,
            ))?;
        let payload = store.read(self.binding_id).await.map_err(|error| {
            FtpsAcquisitionError::CredentialUnavailable(native_store_availability(error))
        })?;
        let password = ftps_password_from_payload(&payload).map_err(|_| {
            FtpsAcquisitionError::CredentialUnavailable(ConnectionAvailability::Misconfigured)
        })?;
        Ok(FtpsAcquiredMaterial {
            credentials: FtpCredentials::new(self.username.into_bytes(), password.to_vec()),
            pin: self.pin,
        })
    }
}

/// The facts a native certificate sheet shows; all from native state.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FtpsCertificateConfirmationFacts {
    pub connection_name: String,
    pub host: String,
    pub port: u16,
    pub mode: FtpsModeV1,
    pub username: String,
    pub kind: FtpsCertificateObservationKind,
    pub fingerprint: String,
    pub facts: FtpsCertificateFactsV1,
    /// The trusted certificate a changed observation would replace.
    pub previous_fingerprint: Option<String>,
    pub previous_facts: Option<FtpsCertificateFactsV1>,
}

/// One frozen confirmation. Applying it rechecks every fact it froze.
pub struct PreparedFtpsCertificateConfirmation {
    expected_document_revision: u64,
    connection_id: String,
    connection_revision: String,
    expected_trust_epoch: u64,
    observation: FtpsCertificateObservation,
    facts: FtpsCertificateConfirmationFacts,
}

impl PreparedFtpsCertificateConfirmation {
    pub fn facts(&self) -> &FtpsCertificateConfirmationFacts {
        &self.facts
    }
}

impl fmt::Debug for PreparedFtpsCertificateConfirmation {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("PreparedFtpsCertificateConfirmation")
    }
}

pub(crate) fn current_certificate_epoch(connection: &ConnectionRecord) -> u64 {
    connection
        .certificate_trust
        .as_deref()
        .map_or(0, FtpsCertificateTrustV1::trust_epoch)
}

fn unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| {
            u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
        })
        .min(crate::sftp_settings::MAX_TRUST_EPOCH)
}

impl ConnectionAuthority {
    /// The process-wide store every FTPS Driver reporter records into.
    pub fn ftps_certificates(&self) -> Arc<FtpsCertificateObservations> {
        Arc::clone(&self.ftps_certificates)
    }

    /// Tell the store each FTPS Connection's current Binding after a
    /// committed change; it drops what no longer describes one.
    pub(super) fn sync_ftps_certificates(&self) {
        let settings = self.settings.snapshot();
        self.ftps_certificates
            .sync_current(settings.connections().iter().filter_map(|connection| {
                connection.access.ftps().map(|_| {
                    (
                        connection.connection_id.clone(),
                        connection.connection_revision.clone(),
                        current_certificate_epoch(connection),
                    )
                })
            }));
    }

    #[cfg(test)]
    pub(crate) fn replace_ftps_certificates_for_test(
        &mut self,
        store: Arc<FtpsCertificateObservations>,
    ) {
        self.ftps_certificates = store;
        self.sync_ftps_certificates();
    }

    /// Attach only observations about the Connection as it is now.
    pub(super) fn project_ftps_certificate(
        &self,
        connection: &ConnectionRecord,
        projection: &mut ConnectionProjection,
    ) {
        let Some(access) = connection.access.ftps() else {
            return;
        };
        let epoch = current_certificate_epoch(connection);
        projection.certificate_observation = self
            .ftps_certificates
            .pending(&connection.connection_id)
            .filter(|observation| {
                observation.is_current(
                    &connection.connection_revision,
                    access.host(),
                    access.port(),
                    epoch,
                )
            })
            .map(|observation| observation.projection());
        projection.certificate_matched_at_unix_ms = (epoch != 0)
            .then(|| {
                self.ftps_certificates
                    .matched_at(&connection.connection_id, epoch)
            })
            .flatten();
    }

    pub(super) async fn check_ftps_construction(&self, binding_id: &str) -> ConnectionAvailability {
        let Some(store) = self.native_credential_store.clone() else {
            return ConnectionAvailability::Unavailable;
        };
        match store.read(binding_id.to_owned()).await {
            Ok(payload) => match validate_ftps_credential_payload(&payload) {
                Ok(()) => ConnectionAvailability::Ready,
                Err(_) => ConnectionAvailability::Misconfigured,
            },
            Err(error) => native_store_availability(error),
        }
    }

    /// Check the exact Binding and reserve its acquisition. No vault I/O.
    pub fn begin_ftps_acquisition(
        &self,
        request: &FtpsBindingRequest,
    ) -> Result<FtpsCredentialResolution, FtpsAcquisitionError> {
        let connection = self
            .find_connection(&request.connection_id)
            .ok_or(FtpsAcquisitionError::ConfigurationChanged)?;
        let access = connection
            .access
            .ftps()
            .ok_or(FtpsAcquisitionError::ConfigurationChanged)?;
        let epoch = current_certificate_epoch(connection);
        if connection.connection_revision != request.connection_revision
            || connection.credential_binding.binding_id != request.credential_binding_id
            || connection.credential_binding.source != (CredentialSource::VaultStatic {})
            || epoch != request.trust_epoch
        {
            return Err(FtpsAcquisitionError::ConfigurationChanged);
        }
        if self
            .ftps_certificates
            .pending(&connection.connection_id)
            .is_some_and(|observation| {
                observation.is_current(
                    &connection.connection_revision,
                    access.host(),
                    access.port(),
                    epoch,
                )
            })
        {
            return Err(FtpsAcquisitionError::TrustUnresolved);
        }
        // Never connect when the observation this connection may produce
        // could not be kept for review (unreachable within the registry's
        // 256 Connections, kept as a bound).
        if !self.ftps_certificates.can_record(&connection.connection_id) {
            return Err(FtpsAcquisitionError::ObservationCapacity);
        }
        let pin = match &connection.certificate_trust {
            Some(trust) => Some(
                trust
                    .sha256()
                    .ok_or(FtpsAcquisitionError::ConfigurationChanged)?,
            ),
            None => None,
        };
        Ok(FtpsCredentialResolution {
            store: self.native_credential_store.clone(),
            binding_id: connection.credential_binding.binding_id.clone(),
            username: access.username().to_owned(),
            pin,
        })
    }

    /// First contact: the same Binding, trust and observation-capacity
    /// checks as `begin_ftps_acquisition`, with no vault access. Only a
    /// Connection without a trusted certificate is admitted.
    pub fn admit_ftps_first_contact(
        &self,
        request: &FtpsBindingRequest,
    ) -> Result<(), FtpsAcquisitionError> {
        let resolution = self.begin_ftps_acquisition(request)?;
        if resolution.pin.is_some() {
            return Err(FtpsAcquisitionError::ConfigurationChanged);
        }
        Ok(())
    }

    fn confirmable_certificate(
        &self,
        connection_id: &str,
        observation_id: &str,
    ) -> Result<(&ConnectionRecord, FtpsCertificateObservation), ConnectionAuthorityError> {
        let connection = self.require_connection(connection_id)?;
        let access = connection
            .access
            .ftps()
            .ok_or(ConnectionAuthorityError::UnsupportedProtocol)?;
        let epoch = current_certificate_epoch(connection);
        let observation = self
            .ftps_certificates
            .pending(connection_id)
            .filter(|observation| {
                observation.id == observation_id
                    && observation.is_current(
                        &connection.connection_revision,
                        access.host(),
                        access.port(),
                        epoch,
                    )
            })
            .ok_or(ConnectionAuthorityError::FtpsCertificateObservationStale)?;
        match (observation.kind, &connection.certificate_trust) {
            (FtpsCertificateObservationKind::FirstContact, None)
            | (FtpsCertificateObservationKind::Changed, Some(_)) => Ok((connection, observation)),
            _ => Err(ConnectionAuthorityError::FtpsCertificateObservationStale),
        }
    }

    /// Freeze one native observation for the owner-Window confirmation
    /// sheet. The WebView supplied only its reference and the revisions.
    pub fn prepare_ftps_certificate_confirmation(
        &self,
        expected_document_revision: u64,
        connection_id: &str,
        observation_id: &str,
    ) -> Result<PreparedFtpsCertificateConfirmation, ConnectionAuthorityError> {
        self.ensure_document_revision(expected_document_revision)?;
        let (connection, observation) =
            self.confirmable_certificate(connection_id, observation_id)?;
        let access = connection
            .access
            .ftps()
            .ok_or(ConnectionAuthorityError::UnsupportedProtocol)?;
        let previous = connection.certificate_trust.as_deref();
        Ok(PreparedFtpsCertificateConfirmation {
            expected_document_revision,
            connection_id: connection.connection_id.clone(),
            connection_revision: connection.connection_revision.clone(),
            expected_trust_epoch: current_certificate_epoch(connection),
            facts: FtpsCertificateConfirmationFacts {
                connection_name: connection.display_name.clone(),
                host: access.host().to_owned(),
                port: access.port(),
                mode: access.mode(),
                username: access.username().to_owned(),
                kind: observation.kind,
                fingerprint: observation.fingerprint.clone(),
                facts: observation.facts.clone(),
                previous_fingerprint: previous.map(|trust| trust.fingerprint().to_owned()),
                previous_facts: previous.map(|trust| trust.facts().clone()),
            },
            observation,
        })
    }

    /// Commit an explicitly confirmed certificate after the native sheet:
    /// every frozen fact must still hold. The new trust epoch rebinds Roots.
    pub fn apply_ftps_certificate_confirmation(
        &mut self,
        prepared: PreparedFtpsCertificateConfirmation,
    ) -> Result<ConnectionMutationOutcome, ConnectionAuthorityError> {
        self.ensure_document_revision(prepared.expected_document_revision)?;
        let (connection, observation) =
            self.confirmable_certificate(&prepared.connection_id, &prepared.observation.id)?;
        if observation != prepared.observation
            || connection.connection_revision != prepared.connection_revision
            || current_certificate_epoch(connection) != prepared.expected_trust_epoch
        {
            return Err(ConnectionAuthorityError::FtpsCertificateObservationStale);
        }
        let trust_epoch = prepared
            .expected_trust_epoch
            .checked_add(1)
            .ok_or(ConnectionAuthorityError::FtpsCertificateObservationStale)?;
        let trust = FtpsCertificateTrustV1::new(
            &observation.host,
            observation.port,
            observation.sha256,
            observation.facts.clone(),
            trust_epoch,
            unix_ms(),
        )
        .map_err(|_| ConnectionAuthorityError::FtpsCertificateObservationStale)?;
        let receipt = self.settings.apply(
            prepared.expected_document_revision,
            SettingsMutation::SetFtpsCertificateTrust {
                connection_id: prepared.connection_id.clone(),
                expected_connection_revision: prepared.connection_revision,
                expected_trust_epoch: prepared.expected_trust_epoch,
                trust,
            },
        )?;
        self.ftps_certificates
            .take(&prepared.connection_id, &observation.id);
        self.sync_ftps_certificates();
        let current = self.require_connection(&prepared.connection_id)?;
        Ok(applied(receipt, connection_target(current)))
    }

    /// Clear one unresolved observation without trusting it, so the next
    /// gesture checks the server's certificate again against the same (or
    /// no) pin.
    pub fn clear_ftps_certificate_observation(
        &mut self,
        connection_id: &str,
        observation_id: &str,
    ) -> Result<(), ConnectionAuthorityError> {
        let connection = self.require_connection(connection_id)?;
        if connection.access.ftps().is_none() {
            return Err(ConnectionAuthorityError::UnsupportedProtocol);
        }
        self.ftps_certificates
            .take(connection_id, observation_id)
            .map(drop)
            .ok_or(ConnectionAuthorityError::FtpsCertificateObservationStale)
    }
}
