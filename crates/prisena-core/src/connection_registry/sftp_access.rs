//! Native-only SFTP vault acquisition and host-key trust transitions (WP10b).
//!
//! Acquisition is per finite Browser operation (recommended default, owner
//! D6): `begin_sftp_acquisition` checks the exact Binding under the registry
//! lock, then `resolve` reads the vault outside it. No secret is retained for
//! a Mount's lifetime, so a locked vault refuses every later SFTP operation
//! (gestures and background alike) as CredentialUnavailable, while an
//! operation that already acquired its material finishes. Trust transitions
//! take only an opaque native observation reference from the WebView; the
//! pinned key always comes from the native observation itself.

use super::*;
use crate::sftp_credential::{sftp_secret_from_payload, validate_sftp_credential_payload};
use crate::sftp_host_key::{SftpHostKeyObservation, SftpHostKeyObservationKind};
use crate::workspace_browser::driver::sftp::{HostKeyPin, SftpEndpoint, SftpMaterial};

/// The exact original Binding a Browser operation acquires for. Correlation
/// only: no field authorizes anything until the registry accepts it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SftpBindingRequest {
    pub connection_id: String,
    pub connection_revision: String,
    pub credential_binding_id: String,
    pub trust_epoch: u64,
}

/// Why an SFTP acquisition was refused; never a value or vault diagnostic.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SftpAcquisitionError {
    /// The Connection, Revision, Binding or trust epoch is no longer current:
    /// the Browser Root rebinds and waits for a gesture (D4).
    ConfigurationChanged,
    /// A current first-contact, changed-key or certificate observation is
    /// unresolved: no connection is attempted until it is confirmed/cleared.
    TrustUnresolved,
    /// Missing, locked, unavailable or invalid vault material.
    CredentialUnavailable(ConnectionAvailability),
    /// The host-key observation store could not keep this Connection's next
    /// observation without evicting one under review: no connection (Limit).
    ObservationCapacity,
}

/// One reserved acquisition, awaited without the registry lock.
pub struct SftpCredentialResolution {
    store: Option<NativeCredentialStore>,
    binding_id: String,
    method: SftpAuthenticationMethodV1,
    endpoint: SftpEndpoint,
    username: String,
    pin: Option<HostKeyPin>,
}

/// The Driver's material for one operation. Opaque outside the core: no
/// secret getter, Debug, Clone or serde.
pub struct SftpAcquiredMaterial(pub(crate) SftpMaterial);

impl fmt::Debug for SftpAcquiredMaterial {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SftpAcquiredMaterial([REDACTED])")
    }
}

impl fmt::Debug for SftpCredentialResolution {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SftpCredentialResolution([REDACTED])")
    }
}

impl SftpCredentialResolution {
    /// Read and decode the exact envelope. Lock/absence is a typed refusal;
    /// background resolution never opens an unlock sheet.
    pub async fn resolve(self) -> Result<SftpAcquiredMaterial, SftpAcquisitionError> {
        let store = self
            .store
            .ok_or(SftpAcquisitionError::CredentialUnavailable(
                ConnectionAvailability::Unavailable,
            ))?;
        let payload = store.read(self.binding_id).await.map_err(|error| {
            SftpAcquisitionError::CredentialUnavailable(native_store_availability(error))
        })?;
        let secret = sftp_secret_from_payload(self.method, &payload).map_err(|_| {
            SftpAcquisitionError::CredentialUnavailable(ConnectionAvailability::Misconfigured)
        })?;
        Ok(SftpAcquiredMaterial(SftpMaterial {
            endpoint: self.endpoint,
            username: self.username,
            secret,
            host_key: self.pin,
        }))
    }
}

/// The facts a native host-key sheet shows; all from native state.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SftpHostKeyConfirmationFacts {
    pub connection_name: String,
    pub host: String,
    pub port: u16,
    pub username: String,
    pub kind: SftpHostKeyObservationKind,
    pub algorithm: String,
    pub fingerprint: String,
    /// The trusted key a changed observation would replace.
    pub previous_algorithm: Option<String>,
    pub previous_fingerprint: Option<String>,
}

/// One frozen confirmation. Applying it rechecks every fact it froze.
pub struct PreparedSftpHostKeyConfirmation {
    expected_document_revision: u64,
    connection_id: String,
    connection_revision: String,
    expected_trust_epoch: u64,
    observation: SftpHostKeyObservation,
    facts: SftpHostKeyConfirmationFacts,
}

impl PreparedSftpHostKeyConfirmation {
    pub fn facts(&self) -> &SftpHostKeyConfirmationFacts {
        &self.facts
    }
}

impl fmt::Debug for PreparedSftpHostKeyConfirmation {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("PreparedSftpHostKeyConfirmation")
    }
}

fn current_trust_epoch(connection: &ConnectionRecord) -> u64 {
    connection
        .host_key_trust
        .as_ref()
        .map_or(0, SftpHostKeyTrustV1::trust_epoch)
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
    /// The process-wide store every SFTP Driver source reports into.
    pub fn sftp_host_keys(&self) -> Arc<SftpHostKeyObservations> {
        Arc::clone(&self.sftp_host_keys)
    }

    /// Tell the store each SFTP Connection's current Binding after a
    /// committed change; it drops what no longer describes one.
    pub(super) fn sync_sftp_host_keys(&self) {
        let settings = self.settings.snapshot();
        self.sftp_host_keys
            .sync_current(settings.connections().iter().filter_map(|connection| {
                connection.access.sftp().map(|_| {
                    (
                        connection.connection_id.clone(),
                        connection.connection_revision.clone(),
                        current_trust_epoch(connection),
                    )
                })
            }));
    }

    #[cfg(test)]
    pub(crate) fn replace_sftp_host_keys_for_test(&mut self, store: Arc<SftpHostKeyObservations>) {
        self.sftp_host_keys = store;
        self.sync_sftp_host_keys();
    }

    /// Attach only observations about the Connection as it is now.
    pub(super) fn project_sftp_host_key(
        &self,
        connection: &ConnectionRecord,
        projection: &mut ConnectionProjection,
    ) {
        let Some(access) = connection.access.sftp() else {
            return;
        };
        let epoch = current_trust_epoch(connection);
        projection.host_key_observation = self
            .sftp_host_keys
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
        projection.host_key_matched_at_unix_ms = (epoch != 0)
            .then(|| {
                self.sftp_host_keys
                    .matched_at(&connection.connection_id, epoch)
            })
            .flatten();
    }

    pub(super) async fn check_sftp_construction(
        &self,
        binding_id: &str,
        method: SftpAuthenticationMethodV1,
    ) -> ConnectionAvailability {
        let Some(store) = self.native_credential_store.clone() else {
            return ConnectionAvailability::Unavailable;
        };
        match store.read(binding_id.to_owned()).await {
            Ok(payload) => match validate_sftp_credential_payload(method, &payload) {
                Ok(()) => ConnectionAvailability::Ready,
                Err(_) => ConnectionAvailability::Misconfigured,
            },
            Err(error) => native_store_availability(error),
        }
    }

    /// Check the exact Binding and reserve its acquisition. No vault I/O.
    pub fn begin_sftp_acquisition(
        &self,
        request: &SftpBindingRequest,
    ) -> Result<SftpCredentialResolution, SftpAcquisitionError> {
        let connection = self
            .find_connection(&request.connection_id)
            .ok_or(SftpAcquisitionError::ConfigurationChanged)?;
        let access = connection
            .access
            .sftp()
            .ok_or(SftpAcquisitionError::ConfigurationChanged)?;
        let epoch = current_trust_epoch(connection);
        if connection.connection_revision != request.connection_revision
            || connection.credential_binding.binding_id != request.credential_binding_id
            || connection.credential_binding.source != (CredentialSource::VaultStatic {})
            || epoch != request.trust_epoch
        {
            return Err(SftpAcquisitionError::ConfigurationChanged);
        }
        if self
            .sftp_host_keys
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
            return Err(SftpAcquisitionError::TrustUnresolved);
        }
        // Never connect when the observation this connection may produce
        // could not be kept for review (WP10b; unreachable within the
        // registry's 256 Connections, kept as a bound).
        if !self.sftp_host_keys.can_record(&connection.connection_id) {
            return Err(SftpAcquisitionError::ObservationCapacity);
        }
        let pin = match &connection.host_key_trust {
            Some(trust) => Some(
                trust
                    .sha256()
                    .and_then(|sha256| HostKeyPin::new(trust.algorithm(), sha256))
                    .ok_or(SftpAcquisitionError::ConfigurationChanged)?,
            ),
            None => None,
        };
        Ok(SftpCredentialResolution {
            store: self.native_credential_store.clone(),
            binding_id: connection.credential_binding.binding_id.clone(),
            method: access.authentication(),
            endpoint: SftpEndpoint {
                host: access.host().to_owned(),
                port: access.port(),
            },
            username: access.username().to_owned(),
            pin,
        })
    }

    fn confirmable_observation(
        &self,
        connection_id: &str,
        observation_id: &str,
    ) -> Result<(&ConnectionRecord, SftpHostKeyObservation), ConnectionAuthorityError> {
        let connection = self.require_connection(connection_id)?;
        let access = connection
            .access
            .sftp()
            .ok_or(ConnectionAuthorityError::UnsupportedProtocol)?;
        let epoch = current_trust_epoch(connection);
        let observation = self
            .sftp_host_keys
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
            .ok_or(ConnectionAuthorityError::SftpHostKeyObservationStale)?;
        match (observation.kind, &connection.host_key_trust) {
            (SftpHostKeyObservationKind::FirstContact, None)
            | (SftpHostKeyObservationKind::Changed, Some(_)) => Ok((connection, observation)),
            (SftpHostKeyObservationKind::CertificateRefused, _) => {
                Err(ConnectionAuthorityError::SftpHostKeyNotConfirmable)
            }
            _ => Err(ConnectionAuthorityError::SftpHostKeyObservationStale),
        }
    }

    /// Freeze one native observation for the owner-Window confirmation
    /// sheet. The WebView supplied only its reference and the revisions.
    pub fn prepare_sftp_host_key_confirmation(
        &self,
        expected_document_revision: u64,
        connection_id: &str,
        observation_id: &str,
    ) -> Result<PreparedSftpHostKeyConfirmation, ConnectionAuthorityError> {
        self.ensure_document_revision(expected_document_revision)?;
        let (connection, observation) =
            self.confirmable_observation(connection_id, observation_id)?;
        let access = connection
            .access
            .sftp()
            .ok_or(ConnectionAuthorityError::UnsupportedProtocol)?;
        let previous = connection.host_key_trust.as_ref();
        Ok(PreparedSftpHostKeyConfirmation {
            expected_document_revision,
            connection_id: connection.connection_id.clone(),
            connection_revision: connection.connection_revision.clone(),
            expected_trust_epoch: current_trust_epoch(connection),
            facts: SftpHostKeyConfirmationFacts {
                connection_name: connection.display_name.clone(),
                host: access.host().to_owned(),
                port: access.port(),
                username: access.username().to_owned(),
                kind: observation.kind,
                algorithm: observation.algorithm.clone(),
                fingerprint: observation.fingerprint.clone(),
                previous_algorithm: previous.map(|trust| trust.algorithm().to_owned()),
                previous_fingerprint: previous.map(|trust| trust.fingerprint().to_owned()),
            },
            observation,
        })
    }

    /// Commit an explicitly confirmed key after the native sheet: every
    /// frozen fact must still hold. The new trust epoch rebinds Browser Roots.
    pub fn apply_sftp_host_key_confirmation(
        &mut self,
        prepared: PreparedSftpHostKeyConfirmation,
    ) -> Result<ConnectionMutationOutcome, ConnectionAuthorityError> {
        self.ensure_document_revision(prepared.expected_document_revision)?;
        let (connection, observation) =
            self.confirmable_observation(&prepared.connection_id, &prepared.observation.id)?;
        if observation != prepared.observation
            || connection.connection_revision != prepared.connection_revision
            || current_trust_epoch(connection) != prepared.expected_trust_epoch
        {
            return Err(ConnectionAuthorityError::SftpHostKeyObservationStale);
        }
        let trust_epoch = prepared
            .expected_trust_epoch
            .checked_add(1)
            .ok_or(ConnectionAuthorityError::SftpHostKeyObservationStale)?;
        let trust = SftpHostKeyTrustV1::new(
            &observation.host,
            observation.port,
            &observation.algorithm,
            observation.sha256,
            trust_epoch,
            unix_ms(),
        )
        .map_err(|_| ConnectionAuthorityError::SftpHostKeyObservationStale)?;
        let receipt = self.settings.apply(
            prepared.expected_document_revision,
            SettingsMutation::SetSftpHostKeyTrust {
                connection_id: prepared.connection_id.clone(),
                expected_connection_revision: prepared.connection_revision,
                expected_trust_epoch: prepared.expected_trust_epoch,
                trust,
            },
        )?;
        self.sftp_host_keys
            .take(&prepared.connection_id, &observation.id);
        self.sync_sftp_host_keys();
        let current = self.require_connection(&prepared.connection_id)?;
        Ok(applied(receipt, connection_target(current)))
    }

    /// Clear one unresolved observation without trusting it, so the next
    /// gesture checks the server's key again against the same (or no) pin.
    pub fn clear_sftp_host_key_observation(
        &mut self,
        connection_id: &str,
        observation_id: &str,
    ) -> Result<(), ConnectionAuthorityError> {
        let connection = self.require_connection(connection_id)?;
        if connection.access.sftp().is_none() {
            return Err(ConnectionAuthorityError::UnsupportedProtocol);
        }
        self.sftp_host_keys
            .take(connection_id, observation_id)
            .map(drop)
            .ok_or(ConnectionAuthorityError::SftpHostKeyObservationStale)
    }
}
