use prisena_storage_access::ftps::{
    CheckedPath, FtpsEndpoint, FtpsMode, PATH_CHECK_VISIBLE_ENTRIES,
};
use prisena_storage_access::{
    EntryKind, FtpsFailure, LIST_DIRECTORY_ENVELOPE, LimitAxis, OperationId, RemoteLocator,
    RequestScope, StorageAccess, StorageError, StorageSessionHandle,
};

use crate::application_settings::{CredentialSource, SettingsSnapshot};

use super::*;

#[derive(Clone)]
pub struct FtpsConnectionBinding {
    pub key: StorageSessionKey,
    pub display_name: String,
    pub configuration: FtpsConnectionSettingsV1,
    pub pin: Option<[u8; 32]>,
}

impl FtpsConnectionBinding {
    pub fn select(snapshot: &SettingsSnapshot, id: &str) -> Result<Self, SelectedHostError> {
        let saved = snapshot
            .connections()
            .iter()
            .find(|row| row.connection_id == id)
            .ok_or_else(|| invalid("ftps-connection"))?;
        let configuration = saved
            .access
            .ftps()
            .ok_or_else(|| invalid("ftps-connection"))?;
        if !matches!(
            saved.credential_binding.source,
            CredentialSource::VaultStatic {}
        ) {
            return Err(invalid("ftps-binding"));
        }
        let pin = saved
            .certificate_trust
            .as_ref()
            .map(|trust| trust.sha256().ok_or_else(|| invalid("ftps-certificate")))
            .transpose()?;
        Ok(Self {
            key: StorageSessionKey {
                connection_id: saved.connection_id.clone(),
                connection_revision: saved.connection_revision.clone(),
                credential_binding: saved.credential_binding.binding_id.clone(),
                trust_epoch: saved
                    .certificate_trust
                    .as_ref()
                    .map_or(0, |trust| trust.trust_epoch()),
            },
            display_name: saved.display_name.clone(),
            configuration: configuration.clone(),
            pin,
        })
    }

    fn session(
        &self,
        storage: &StorageAccess,
        source: Arc<dyn FtpsBindingSource>,
    ) -> Result<StorageSessionHandle, StorageError> {
        let options = &self.configuration;
        let endpoint = FtpsEndpoint::new(
            options.host().into(),
            options.port(),
            options.username().into(),
            match options.mode() {
                FtpsModeV1::Explicit => FtpsMode::Explicit,
                FtpsModeV1::Implicit => FtpsMode::Implicit,
            },
        )?;
        storage.ftps_session(self.key.clone(), endpoint, self.pin, source)
    }
}

#[derive(Clone)]
pub struct FtpsWorkspaceMount {
    pub mount_id: String,
    pub display_name: String,
    pub root: FtpsMountedRootSettingsV1,
    pub connection: FtpsConnectionBinding,
    pub binding_source: Arc<dyn FtpsBindingSource>,
}

impl FtpsWorkspaceMount {
    pub fn select(
        snapshot: &SettingsSnapshot,
        mount_id: &str,
        binding_source: Arc<dyn FtpsBindingSource>,
    ) -> Result<Self, SelectedHostError> {
        let mount = snapshot
            .mounted_roots()
            .iter()
            .find(|row| row.mount_id == mount_id)
            .ok_or_else(|| invalid("ftps-mount"))?;
        let root = mount.root.ftps().ok_or_else(|| invalid("ftps-mount"))?;
        Ok(Self {
            mount_id: mount.mount_id.clone(),
            display_name: mount.display_name.clone(),
            root: root.clone(),
            connection: FtpsConnectionBinding::select(snapshot, &mount.connection_id)?,
            binding_source,
        })
    }

    pub fn same_source(&self, other: &Self) -> bool {
        self.mount_id == other.mount_id
            && self.root == other.root
            && self.connection.key == other.connection.key
    }

    pub(crate) fn session(
        &self,
        storage: &StorageAccess,
    ) -> Result<StorageSessionHandle, StorageError> {
        self.connection
            .session(storage, Arc::clone(&self.binding_source))
    }

    pub(crate) fn directory(&self, relative: &Path) -> Result<RemoteLocator, StorageFailure> {
        let root = Path::new(self.root.absolute_path())
            .strip_prefix("/")
            .map_err(|_| StorageFailure::PermissionDenied)?;
        RemoteLocator::relative(root.join(relative))
    }

    pub async fn check_path(&self, storage: &StorageAccess) -> FtpsPathCheck {
        let result = self.probe_path(storage).await;
        let listing = if let Ok(CheckedPath::Directory(listing)) = &result {
            Some(FtpsPathCheckListing {
                observed_entries: (listing.entries.len() as u32).min(PATH_CHECK_VISIBLE_ENTRIES),
                omitted_entries: listing.unrepresentable_entries,
                reported_truncation: listing.ftps.is_some_and(|facts| facts.reported_truncation),
            })
        } else {
            None
        };
        let status = match result {
            Ok(CheckedPath::Other(EntryKind::File)) => FtpsPathCheckStatus::File,
            Ok(CheckedPath::Other(EntryKind::Symlink)) => FtpsPathCheckStatus::Symlink,
            Ok(CheckedPath::Other(_)) => FtpsPathCheckStatus::NotDirectory,
            Ok(CheckedPath::Directory(listing)) => match listing.partial_limit {
                Some(LimitAxis::DirectoryEntries)
                    if listing.entries.len() > PATH_CHECK_VISIBLE_ENTRIES as usize =>
                {
                    FtpsPathCheckStatus::FirstBatchOnly
                }
                Some(_) => FtpsPathCheckStatus::Interrupted,
                None if listing.unrepresentable_entries != 0
                    || listing.ftps.is_some_and(|facts| facts.reported_truncation) =>
                {
                    FtpsPathCheckStatus::KnownTruncated
                }
                None => FtpsPathCheckStatus::Directory,
            },
            Err(StorageFailure::Ftps(failure)) => match failure {
                FtpsFailure::TlsRefused => FtpsPathCheckStatus::TlsRefused,
                FtpsFailure::DataProtectionRefused => FtpsPathCheckStatus::DataProtectionRefused,
                FtpsFailure::DataCertificateMismatch => {
                    FtpsPathCheckStatus::DataCertificateMismatch
                }
                FtpsFailure::CertificateKeyNotProven => {
                    FtpsPathCheckStatus::CertificateKeyNotProven
                }
                FtpsFailure::CertificateUnusable => FtpsPathCheckStatus::CertificateUnusable,
                FtpsFailure::CertificateAwaitingReview => {
                    FtpsPathCheckStatus::CertificateAwaitingReview
                }
                FtpsFailure::CertificateObservationCapacity => {
                    FtpsPathCheckStatus::CertificateObservationCapacity
                }
                FtpsFailure::VaultLocked => FtpsPathCheckStatus::VaultLocked,
                FtpsFailure::MachineListingUnavailable => {
                    FtpsPathCheckStatus::MachineListingUnavailable
                }
                FtpsFailure::ListingInterrupted => FtpsPathCheckStatus::Interrupted,
            },
            Err(StorageFailure::TrustChanged) => FtpsPathCheckStatus::TrustChanged,
            Err(StorageFailure::CredentialUnavailable | StorageFailure::CredentialExpired) => {
                FtpsPathCheckStatus::CredentialUnavailable
            }
            Err(StorageFailure::PermissionDenied) => FtpsPathCheckStatus::PermissionDenied,
            Err(StorageFailure::Unauthorized { .. }) => FtpsPathCheckStatus::Unauthorized,
            Err(StorageFailure::Deadline) => FtpsPathCheckStatus::Deadline,
            Err(StorageFailure::EndpointUnavailable) => FtpsPathCheckStatus::EndpointUnavailable,
            Err(StorageFailure::Throttled | StorageFailure::Limit(LimitAxis::SignInAttempts)) => {
                FtpsPathCheckStatus::Throttled
            }
            Err(StorageFailure::Limit(_)) => FtpsPathCheckStatus::ProtocolLimit,
            Err(StorageFailure::Revoked) => FtpsPathCheckStatus::ConnectionChanged,
            Err(StorageFailure::PathIndeterminate | StorageFailure::NotFound) => {
                FtpsPathCheckStatus::Indeterminate
            }
            Err(_) => FtpsPathCheckStatus::Unavailable,
        };
        self.check_result(status, listing)
    }

    pub fn refused_check(&self, status: FtpsPathCheckStatus) -> FtpsPathCheck {
        self.check_result(status, None)
    }

    fn check_result(
        &self,
        status: FtpsPathCheckStatus,
        listing: Option<FtpsPathCheckListing>,
    ) -> FtpsPathCheck {
        FtpsPathCheck {
            mount_id: self.mount_id.clone(),
            connection_revision: self.connection.key.connection_revision.clone(),
            trust_epoch: self.connection.key.trust_epoch,
            path: self.root.absolute_path().into(),
            status,
            listing,
        }
    }

    async fn probe_path(&self, storage: &StorageAccess) -> Result<CheckedPath, StorageFailure> {
        let locator = self.directory(Path::new(""))?;
        let session = self.session(storage).map_err(|error| error.reason)?;
        let operation = storage
            .begin_operation(session, LIST_DIRECTORY_ENVELOPE, None)
            .map_err(|error| error.reason)?;
        let _stop = PathCheckStop { storage, operation };
        let result = storage
            .check_ftps_path(RequestScope { session, operation }, locator)
            .await;
        storage.finish_operation(operation);
        result
            .map(|reply| reply.value)
            .map_err(|error| error.reason)
    }
}

struct PathCheckStop<'a> {
    storage: &'a StorageAccess,
    operation: OperationId,
}

impl Drop for PathCheckStop<'_> {
    fn drop(&mut self) {
        self.storage.cancel_operation(self.operation);
    }
}

fn invalid(subject: &str) -> SelectedHostError {
    SelectedHostError::new(SelectedHostErrorCode::InvalidAuthority, subject)
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use crate::application_settings::{NativeSettings, SettingsStartup};
    use crate::connection_registry::{
        ConnectionMutation, ConnectionMutationRequest, FtpsCertificateRequest,
        apply_connection_mutation, prepare_ftps_credential_mutation,
    };
    use crate::ftps_certificate::FtpsCertificateObservations;

    use super::*;

    struct FixtureSource {
        settings: Arc<Mutex<NativeSettings>>,
        observations: Arc<FtpsCertificateObservations>,
        password: String,
    }

    impl FtpsBindingSource for FixtureSource {
        fn authorize_connect(
            &self,
            key: &StorageSessionKey,
            expected_pin: Option<[u8; 32]>,
        ) -> Result<(), StorageFailure> {
            let settings = self.settings.lock().unwrap();
            let binding = self.observations.authorize(settings.snapshot(), key)?;
            if binding.pin != expected_pin {
                return Err(StorageFailure::Revoked);
            }
            Ok(())
        }

        fn acquire(&self, key: &StorageSessionKey) -> Result<FtpsPassword, StorageFailure> {
            let settings = self.settings.lock().unwrap();
            let binding = self.observations.authorize(settings.snapshot(), key)?;
            FtpsPassword::new(
                self.password.clone().into(),
                binding.pin.ok_or(StorageFailure::Revoked)?,
            )
        }

        fn observe_certificate(
            &self,
            key: &StorageSessionKey,
            observed: ObservedCertificate,
            decision: CertificateDecision,
        ) -> Result<(), StorageFailure> {
            self.observations.report(
                self.settings.lock().unwrap().snapshot(),
                key,
                observed,
                decision,
                1234,
            )
        }
    }

    #[tokio::test]
    #[ignore = "requires an owned stock FTPS fixture"]
    async fn saved_ftps_path_checks_the_original_binding_and_confirmed_certificate() {
        let port = std::env::var("PRISENA_FTPS_TEST_PORT")
            .unwrap()
            .parse()
            .unwrap();
        let mode = match std::env::var("PRISENA_FTPS_TEST_MODE").unwrap().as_str() {
            "explicit" => FtpsModeV1::Explicit,
            "implicit" => FtpsModeV1::Implicit,
            _ => panic!("fixture TLS mode"),
        };
        let supports_mlsd = std::env::var("PRISENA_FTPS_TEST_MLSD").unwrap() == "yes";
        let file = PathBuf::from(std::env::var_os("PRISENA_FTPS_TEST_PASSWORD_FILE").unwrap());
        let password = std::fs::read_to_string(file).unwrap();
        let directory = tempfile::tempdir().unwrap();
        let SettingsStartup::FirstRun(mut settings) =
            NativeSettings::open(directory.path()).unwrap()
        else {
            panic!("fixture must start with fresh Settings");
        };
        let saved = prepare_ftps_credential_mutation(
            &settings,
            ConnectionMutationRequest {
                expected_document_revision: 0,
                mutation: ConnectionMutation::CreateFtpsConnection {
                    display_name: "FTPS fixture".into(),
                    config: FtpsConnectionSettingsV1::new("127.0.0.1", port, mode, "spike")
                        .unwrap(),
                },
            },
        )
        .unwrap()
        .commit(&mut settings)
        .unwrap();
        let mounted = apply_connection_mutation(
            &mut settings,
            ConnectionMutationRequest {
                expected_document_revision: saved.registry.document_revision,
                mutation: ConnectionMutation::CreateFtpsMountedRoot {
                    connection_id: saved.connection_id.clone(),
                    display_name: "Small fixture".into(),
                    root: FtpsMountedRootSettingsV1::new("/small").unwrap(),
                },
            },
        )
        .unwrap();
        let mount_id = &mounted.registry.mounted_roots[0].mount_id;
        let settings = Arc::new(Mutex::new(settings));
        let observations = FtpsCertificateObservations::new();
        let source: Arc<dyn FtpsBindingSource> = Arc::new(FixtureSource {
            settings: Arc::clone(&settings),
            observations: Arc::clone(&observations),
            password: password.trim_end_matches(['\r', '\n']).into(),
        });
        let mount = || {
            FtpsWorkspaceMount::select(
                settings.lock().unwrap().snapshot(),
                mount_id,
                Arc::clone(&source),
            )
            .unwrap()
        };
        let storage = StorageAccess::new().unwrap();
        storage.set_vault_locked(true);
        assert_eq!(
            mount().check_path(&storage).await.status,
            FtpsPathCheckStatus::TrustChanged
        );
        assert_eq!(
            mount().check_path(&storage).await.status,
            FtpsPathCheckStatus::CertificateAwaitingReview
        );
        {
            let mut settings = settings.lock().unwrap();
            let view = observations
                .view(settings.snapshot(), &saved.connection_id)
                .unwrap();
            let pending = view.pending.unwrap();
            assert_eq!(pending.mode, mode);
            assert!(view.trusted.is_none());
            let request = FtpsCertificateRequest {
                connection_id: saved.connection_id.clone(),
                observation_id: pending.observation_id,
                expected_document_revision: settings.snapshot().document_revision(),
            };
            let review = observations.review(settings.snapshot(), &request).unwrap();
            let confirmation = observations
                .confirmation_mutation(settings.snapshot(), &request, &review, 1_500)
                .unwrap();
            settings
                .apply(request.expected_document_revision, confirmation)
                .unwrap();
            observations.sync_settings(settings.snapshot());
            assert!(observations.review(settings.snapshot(), &request).is_none());
        }
        assert_eq!(
            mount().check_path(&storage).await.status,
            FtpsPathCheckStatus::VaultLocked
        );
        storage.set_vault_locked(false);
        let checked = mount().check_path(&storage).await;
        assert_eq!(checked.trust_epoch, 1);
        assert_eq!(checked.path, "/small");
        if supports_mlsd {
            assert!(matches!(
                checked.status,
                FtpsPathCheckStatus::Directory | FtpsPathCheckStatus::KnownTruncated
            ));
            assert!(checked.listing.unwrap().observed_entries > 0);
        } else {
            assert_eq!(
                checked.status,
                FtpsPathCheckStatus::MachineListingUnavailable
            );
        }
    }
}
