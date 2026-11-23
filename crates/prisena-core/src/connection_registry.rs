//! Protocol-neutral projections and mutations over the committed Settings owner.

use crate::application_settings::{
    ConnectionAccess, ConnectionRecord, CredentialBinding, CredentialSource, MountedRootRecord,
    MountedRootScopeV1, NativeSettings, PortablePreferenceSections, PortableSettingsError,
    S3ConnectionAccess, S3MountedRootV1, SettingsApplyError, SettingsMutation, SettingsSnapshot,
};
use crate::ftps_settings::{
    FtpsCertificateFactsV1, FtpsCertificateTrustV1, FtpsConnectionSettingsV1, FtpsModeV1,
    FtpsMountedRootSettingsV1,
};
use crate::hdfs_settings::{
    HdfsConnectionSettings, HdfsConnectionSettingsV2, HdfsMountedRootSettingsV1,
};
use crate::sftp_settings::{SftpConnectionSettingsV1, SftpMountedRootSettingsV1};
use prisena_hdfs_contract::{HdfsAuthenticationV2, HdfsConnectionConfigV2, Principal};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

mod ftps;
mod s3;
mod sftp;

pub use ftps::{
    FTPS_CREDENTIAL_BINDING_PREFIX, FtpsCertificateActionResponse, FtpsCertificateObservationKind,
    FtpsCertificateObservationProjection, FtpsCertificateRequest, FtpsConnectionCheck,
    FtpsConnectionCheckScope, FtpsTrustChanged, FtpsTrustView, prepare_ftps_credential_mutation,
};
pub use s3::{
    S3_CREDENTIAL_BINDING_PREFIX, parse_s3_credential_expiry, prepare_s3_credential_mutation,
};
pub use sftp::{
    SFTP_CREDENTIAL_BINDING_PREFIX, SftpConnectionCheck, SftpConnectionCheckScope,
    SftpHostKeyActionResponse, SftpHostKeyObservationKind, SftpHostKeyObservationProjection,
    SftpHostKeyRequest, SftpTrustChanged, SftpTrustView, prepare_sftp_credential_mutation,
};

/// A committed, non-secret registry projection without runtime access authority.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ConnectionRegistrySnapshot {
    pub document_revision: u64,
    #[schemars(length(max = 256))]
    pub connections: Vec<ConnectionProjection>,
    #[schemars(length(max = 1024))]
    pub mounted_roots: Vec<MountedRootProjection>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ConnectionProjection {
    #[schemars(regex = "REGISTRY_ID_PATTERN")]
    pub connection_id: String,
    #[schemars(length(min = 1, max = 256))]
    pub display_name: String,
    pub presentation_order: u32,
    #[schemars(regex = "REGISTRY_ID_PATTERN")]
    pub connection_revision: String,
    pub access: ConnectionAccess,
    #[schemars(regex = "REGISTRY_ID_PATTERN")]
    pub credential_binding_id: String,
    pub credential_source: CredentialSource,
    pub availability: ConnectionAvailability,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum ConnectionAvailability {
    Unchecked,
    UpdateRequired,
    Unsupported,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MountedRootProjection {
    #[schemars(regex = "REGISTRY_ID_PATTERN")]
    pub mount_id: String,
    #[schemars(regex = "REGISTRY_ID_PATTERN")]
    pub connection_id: String,
    #[schemars(length(min = 1, max = 256))]
    pub display_name: String,
    pub root: MountedRootScopeV1,
}

pub(crate) const REGISTRY_ID_PATTERN: &str = "^[A-Za-z0-9._:-]{1,128}$";
/// Vault Binding prefix reserved for native HDFS keytab staging and cleanup.
pub const HDFS_KEYTAB_BINDING_PREFIX: &str = "hdfs-keytab.";

impl ConnectionRegistrySnapshot {
    pub fn from_settings(settings: &SettingsSnapshot) -> Self {
        let mut connections = settings
            .connections()
            .iter()
            .map(ConnectionProjection::from)
            .collect::<Vec<_>>();
        connections.sort_by(|left, right| {
            left.presentation_order
                .cmp(&right.presentation_order)
                .then_with(|| left.connection_id.cmp(&right.connection_id))
        });
        let mut mounted_roots = settings
            .mounted_roots()
            .iter()
            .map(MountedRootProjection::from)
            .collect::<Vec<_>>();
        mounted_roots.sort_by(|left, right| left.mount_id.cmp(&right.mount_id));
        Self {
            document_revision: settings.document_revision(),
            connections,
            mounted_roots,
        }
    }
}

impl From<&ConnectionRecord> for ConnectionProjection {
    fn from(connection: &ConnectionRecord) -> Self {
        let availability = match &connection.access {
            ConnectionAccess::Hdfs(HdfsConnectionSettings::V1(_)) => {
                ConnectionAvailability::UpdateRequired
            }
            ConnectionAccess::Hdfs(HdfsConnectionSettings::V2(config))
                if supports_hdfs_metadata(
                    config.config(),
                    &connection.credential_binding.source,
                ) =>
            {
                ConnectionAvailability::Unchecked
            }
            ConnectionAccess::S3(_) if cfg!(feature = "s3") => ConnectionAvailability::Unchecked,
            ConnectionAccess::Sftp(_) if cfg!(feature = "sftp") => {
                ConnectionAvailability::Unchecked
            }
            ConnectionAccess::Ftps(_) if cfg!(feature = "ftps") => {
                ConnectionAvailability::Unchecked
            }
            _ => ConnectionAvailability::Unsupported,
        };
        Self {
            connection_id: connection.connection_id.clone(),
            display_name: connection.display_name.clone(),
            presentation_order: connection.presentation_order,
            connection_revision: connection.connection_revision.clone(),
            access: connection.access.clone(),
            credential_binding_id: connection.credential_binding.binding_id.clone(),
            credential_source: connection.credential_binding.source.clone(),
            availability,
        }
    }
}

impl From<&MountedRootRecord> for MountedRootProjection {
    fn from(mount: &MountedRootRecord) -> Self {
        Self {
            mount_id: mount.mount_id.clone(),
            connection_id: mount.connection_id.clone(),
            display_name: mount.display_name.clone(),
            root: mount.root.clone(),
        }
    }
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum ConnectionRegistryRuntime {
    Ready {
        registry: ConnectionRegistrySnapshot,
    },
    SecondProcessLock,
    #[serde(rename_all = "camelCase")]
    UnsupportedVersion {
        schema_version: u64,
    },
    #[serde(rename_all = "camelCase")]
    RecoveryRequired {
        document_revision: u64,
    },
    Damaged,
    Unavailable,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ConnectionMutationRequest {
    pub expected_document_revision: u64,
    pub mutation: ConnectionMutation,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum ConnectionMutation {
    #[serde(rename_all = "camelCase")]
    CreateS3Connection {
        #[schemars(length(min = 1, max = 256))]
        display_name: String,
        config: S3ConnectionAccess,
        credential: S3CredentialChange,
    },
    #[serde(rename_all = "camelCase")]
    UpdateS3Connection {
        #[schemars(regex = "REGISTRY_ID_PATTERN")]
        connection_id: String,
        #[schemars(regex = "REGISTRY_ID_PATTERN")]
        expected_connection_revision: String,
        #[schemars(length(min = 1, max = 256))]
        display_name: String,
        config: S3ConnectionAccess,
        credential: S3CredentialChange,
    },
    #[serde(rename_all = "camelCase")]
    CreateSftpConnection {
        #[schemars(length(min = 1, max = 256))]
        display_name: String,
        config: SftpConnectionSettingsV1,
    },
    #[serde(rename_all = "camelCase")]
    UpdateSftpConnection {
        #[schemars(regex = "REGISTRY_ID_PATTERN")]
        connection_id: String,
        #[schemars(regex = "REGISTRY_ID_PATTERN")]
        expected_connection_revision: String,
        #[schemars(length(min = 1, max = 256))]
        display_name: String,
        config: SftpConnectionSettingsV1,
    },
    #[serde(rename_all = "camelCase")]
    CreateFtpsConnection {
        #[schemars(length(min = 1, max = 256))]
        display_name: String,
        config: FtpsConnectionSettingsV1,
    },
    #[serde(rename_all = "camelCase")]
    UpdateFtpsConnection {
        #[schemars(regex = "REGISTRY_ID_PATTERN")]
        connection_id: String,
        #[schemars(regex = "REGISTRY_ID_PATTERN")]
        expected_connection_revision: String,
        #[schemars(length(min = 1, max = 256))]
        display_name: String,
        config: FtpsConnectionSettingsV1,
    },

    #[serde(rename_all = "camelCase")]
    CreateHdfsConnection {
        #[schemars(length(min = 1, max = 256))]
        display_name: String,
        config: HdfsConnectionSettingsV2,
    },
    #[serde(rename_all = "camelCase")]
    UpdateHdfsConnection {
        #[schemars(regex = "REGISTRY_ID_PATTERN")]
        connection_id: String,
        #[schemars(regex = "REGISTRY_ID_PATTERN")]
        expected_connection_revision: String,
        #[schemars(length(min = 1, max = 256))]
        display_name: String,
        config: HdfsConnectionSettingsV2,
    },
    #[serde(rename_all = "camelCase")]
    DeleteConnection {
        #[schemars(regex = "REGISTRY_ID_PATTERN")]
        connection_id: String,
        #[schemars(regex = "REGISTRY_ID_PATTERN")]
        expected_connection_revision: String,
    },
    #[serde(rename_all = "camelCase")]
    CreateS3MountedRoot {
        #[schemars(regex = "REGISTRY_ID_PATTERN")]
        connection_id: String,
        #[schemars(length(min = 1, max = 256))]
        display_name: String,
        root: S3MountedRootV1,
    },
    #[serde(rename_all = "camelCase")]
    UpdateS3MountedRoot {
        #[schemars(regex = "REGISTRY_ID_PATTERN")]
        mount_id: String,
        #[schemars(length(min = 1, max = 256))]
        display_name: String,
        root: S3MountedRootV1,
    },
    #[serde(rename_all = "camelCase")]
    CreateSftpMountedRoot {
        #[schemars(regex = "REGISTRY_ID_PATTERN")]
        connection_id: String,
        #[schemars(length(min = 1, max = 256))]
        display_name: String,
        root: SftpMountedRootSettingsV1,
    },
    #[serde(rename_all = "camelCase")]
    UpdateSftpMountedRoot {
        #[schemars(regex = "REGISTRY_ID_PATTERN")]
        mount_id: String,
        #[schemars(length(min = 1, max = 256))]
        display_name: String,
        root: SftpMountedRootSettingsV1,
    },
    #[serde(rename_all = "camelCase")]
    CreateFtpsMountedRoot {
        #[schemars(regex = "REGISTRY_ID_PATTERN")]
        connection_id: String,
        #[schemars(length(min = 1, max = 256))]
        display_name: String,
        root: FtpsMountedRootSettingsV1,
    },
    #[serde(rename_all = "camelCase")]
    UpdateFtpsMountedRoot {
        #[schemars(regex = "REGISTRY_ID_PATTERN")]
        mount_id: String,
        #[schemars(length(min = 1, max = 256))]
        display_name: String,
        root: FtpsMountedRootSettingsV1,
    },

    #[serde(rename_all = "camelCase")]
    CreateHdfsMountedRoot {
        #[schemars(regex = "REGISTRY_ID_PATTERN")]
        connection_id: String,
        #[schemars(length(min = 1, max = 256))]
        display_name: String,
        root: HdfsMountedRootSettingsV1,
    },
    #[serde(rename_all = "camelCase")]
    UpdateHdfsMountedRoot {
        #[schemars(regex = "REGISTRY_ID_PATTERN")]
        mount_id: String,
        #[schemars(length(min = 1, max = 256))]
        display_name: String,
        root: HdfsMountedRootSettingsV1,
    },
    #[serde(rename_all = "camelCase")]
    ForgetMountedRoot {
        #[schemars(regex = "REGISTRY_ID_PATTERN")]
        mount_id: String,
    },
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum S3CredentialChange {
    Anonymous,
    KeepCurrent,
    VaultStatic,
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ConnectionMutationResponse {
    pub registry: ConnectionRegistrySnapshot,
    pub changed: bool,
    #[schemars(regex = "REGISTRY_ID_PATTERN")]
    pub connection_id: String,
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum HdfsKeytabSaveResponse {
    Canceled,
    Saved {
        response: ConnectionMutationResponse,
    },
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum S3CredentialSaveResponse {
    Canceled,
    Saved {
        response: ConnectionMutationResponse,
    },
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum SftpCredentialSaveResponse {
    Canceled,
    Saved {
        response: ConnectionMutationResponse,
    },
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum FtpsCredentialSaveResponse {
    Canceled,
    Saved {
        response: ConnectionMutationResponse,
    },
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ConnectionRegistryChanged {
    pub document_revision: u64,
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum PortableSettingsTransferResponse {
    Canceled,
    #[serde(rename_all = "camelCase")]
    Exported {
        document_revision: u64,
    },
    #[serde(rename_all = "camelCase")]
    Imported {
        document_revision: u64,
        connection_count: usize,
    },
}

#[derive(Debug)]
pub enum ConnectionMutationError {
    Settings(SettingsApplyError),
    StaleConnectionRevision,
    UnknownConnection,
    UnknownMountedRoot,
    UnsupportedProtocol,
    IdentityGeneration(getrandom::Error),
    PortableSettings(PortableSettingsError),
}

/// Non-secret settings changes for one native credential import or replacement.
/// The Host inserts the validated Vault payload under `binding_id` before
/// committing these settings. This preparation does not change either store.
pub struct PreparedCredentialMutation<T> {
    expected_document_revision: u64,
    connection_id: String,
    previous: Option<(String, CredentialBinding)>,
    binding_id: String,
    input: T,
    mutation: SettingsMutation,
}

pub type PreparedHdfsKeytabMutation = PreparedCredentialMutation<Principal>;
pub type PreparedS3CredentialMutation = PreparedCredentialMutation<()>;
pub type PreparedSftpCredentialMutation = PreparedCredentialMutation<SftpConnectionSettingsV1>;
pub type PreparedFtpsCredentialMutation = PreparedCredentialMutation<FtpsConnectionSettingsV1>;

impl PreparedCredentialMutation<Principal> {
    pub fn client(&self) -> &Principal {
        &self.input
    }
}

impl PreparedSftpCredentialMutation {
    pub fn configuration(&self) -> &SftpConnectionSettingsV1 {
        &self.input
    }
}

impl PreparedFtpsCredentialMutation {
    pub fn configuration(&self) -> &FtpsConnectionSettingsV1 {
        &self.input
    }
}

impl<T> PreparedCredentialMutation<T> {
    pub fn binding_id(&self) -> &str {
        &self.binding_id
    }

    pub fn previous_vault_binding(&self) -> Option<&str> {
        self.previous
            .as_ref()
            .map(|(_, binding)| binding)
            .filter(|binding| matches!(binding.source, CredentialSource::VaultStatic {}))
            .map(|binding| binding.binding_id.as_str())
    }

    /// Check the owner snapshot again after native entry and before writing the Vault.
    pub fn ensure_current(&self, settings: &NativeSettings) -> Result<(), ConnectionMutationError> {
        self.check_identity(settings.snapshot())?;
        settings
            .validate_mutation(self.expected_document_revision, &self.mutation)
            .map_err(ConnectionMutationError::Settings)
    }

    fn check_identity(&self, snapshot: &SettingsSnapshot) -> Result<(), ConnectionMutationError> {
        ensure_document_revision(snapshot, self.expected_document_revision)?;
        if let Some((revision, binding)) = &self.previous {
            let current = snapshot
                .connections()
                .iter()
                .find(|record| record.connection_id == self.connection_id)
                .ok_or(ConnectionMutationError::UnknownConnection)?;
            ensure_connection_revision(current, revision)?;
            if &current.credential_binding != binding {
                return Err(ConnectionMutationError::StaleConnectionRevision);
            }
        }
        Ok(())
    }

    /// Publish the prepared settings after storing the new Vault row durably.
    /// A write error can leave the staged Binding in a recoverable mirror.
    pub fn commit(
        self,
        settings: &mut NativeSettings,
    ) -> Result<ConnectionMutationResponse, ConnectionMutationError> {
        self.check_identity(settings.snapshot())?;
        commit_connection_mutation(
            settings,
            self.expected_document_revision,
            self.connection_id,
            self.mutation,
        )
    }
}

/// Prepare one explicit native keytab action for a configured nameservice.
/// The client identity comes from the checked Connection configuration.
pub fn prepare_hdfs_keytab_mutation(
    settings: &NativeSettings,
    request: ConnectionMutationRequest,
) -> Result<PreparedHdfsKeytabMutation, ConnectionMutationError> {
    use ConnectionMutationError as Error;

    let snapshot = settings.snapshot();
    let expected_document_revision = request.expected_document_revision;
    ensure_document_revision(snapshot, expected_document_revision)?;
    let (previous, display_name, config) = match request.mutation {
        ConnectionMutation::CreateHdfsConnection {
            display_name,
            config,
        } => (None, display_name, config),
        ConnectionMutation::UpdateHdfsConnection {
            connection_id,
            expected_connection_revision,
            display_name,
            config,
        } => {
            let current = snapshot
                .connections()
                .iter()
                .find(|record| record.connection_id == connection_id)
                .ok_or(Error::UnknownConnection)?;
            ensure_connection_revision(current, &expected_connection_revision)?;
            if !matches!(&current.access, ConnectionAccess::Hdfs(_)) {
                return Err(Error::UnsupportedProtocol);
            }
            (Some(current), display_name, config)
        }
        _ => return Err(Error::UnsupportedProtocol),
    };
    let HdfsAuthenticationV2::Kerberos {
        client_principal, ..
    } = config.config().authentication()
    else {
        return Err(Error::UnsupportedProtocol);
    };
    let client = client_principal.clone();
    let binding_id = native_identity("hdfs-keytab")?;
    let binding = CredentialBinding {
        binding_id: binding_id.clone(),
        source: CredentialSource::VaultStatic {},
    };
    let (connection_id, mutation) = if let Some(current) = previous {
        let connection_id = current.connection_id.clone();
        let mutation = SettingsMutation::ReplaceConnectionAccess {
            connection_id: connection_id.clone(),
            expected_connection_revision: current.connection_revision.clone(),
            connection_revision: native_identity("revision")?,
            display_name: Some(display_name),
            access: ConnectionAccess::Hdfs(HdfsConnectionSettings::V2(config)),
            credential_binding: binding,
        };
        (connection_id, mutation)
    } else {
        create_connection_mutation(
            snapshot,
            display_name,
            ConnectionAccess::Hdfs(HdfsConnectionSettings::V2(config)),
            binding,
        )?
    };
    let prepared = PreparedHdfsKeytabMutation {
        expected_document_revision,
        connection_id,
        previous: previous.map(|record| {
            (
                record.connection_revision.clone(),
                record.credential_binding.clone(),
            )
        }),
        binding_id,
        input: client,
        mutation,
    };
    prepared.ensure_current(settings)?;
    Ok(prepared)
}

/// Replaces desired configuration with fresh local identities and keeps all
/// existing cleanup obligations under the same settings commit.
pub fn import_portable_settings(
    settings: &mut NativeSettings,
    expected_document_revision: u64,
    bytes: &[u8],
) -> Result<PortableSettingsTransferResponse, ConnectionMutationError> {
    use ConnectionMutationError as Error;
    ensure_document_revision(settings.snapshot(), expected_document_revision)?;
    let document =
        NativeSettings::decode_portable_settings(bytes).map_err(Error::PortableSettings)?;
    let mut connections = Vec::with_capacity(document.connections.len());
    let mut mounted_roots = Vec::new();
    for desired in document.connections {
        let connection_id = native_identity("connection")?;
        for mount in desired.mounted_roots {
            mounted_roots.push(MountedRootRecord {
                mount_id: native_identity("mount")?,
                connection_id: connection_id.clone(),
                display_name: mount.display_name,
                root: mount.root,
            });
        }
        connections.push(ConnectionRecord {
            connection_id,
            display_name: desired.display_name,
            presentation_order: desired.presentation_order,
            connection_revision: native_identity("revision")?,
            access: desired.access,
            credential_binding: CredentialBinding {
                binding_id: native_identity("binding")?,
                source: CredentialSource::VaultStatic {},
            },
            host_key_trust: None,
            certificate_trust: None,
        });
    }
    let receipt = settings
        .apply(
            expected_document_revision,
            SettingsMutation::ReplaceDesiredConfiguration {
                connections,
                mounted_roots,
                preferences: Box::new(PortablePreferenceSections {
                    appearance: document.appearance.unwrap_or_default(),
                    query_engine: document.query_engine.unwrap_or_default(),
                    open_budget: document.open_budget.unwrap_or_default(),
                    evidence: document.evidence.unwrap_or_default(),
                    worker_jobs: document.worker_jobs.unwrap_or_default(),
                    plugin_defaults: document.plugin_defaults.unwrap_or_default(),
                }),
            },
        )
        .map_err(Error::Settings)?;
    Ok(PortableSettingsTransferResponse::Imported {
        document_revision: receipt.document_revision(),
        connection_count: settings.snapshot().connection_count(),
    })
}

/// Applies one user intent using the same durable OCC boundary as preferences.
pub fn apply_connection_mutation(
    settings: &mut NativeSettings,
    request: ConnectionMutationRequest,
) -> Result<ConnectionMutationResponse, ConnectionMutationError> {
    use ConnectionMutationError as Error;
    let snapshot = settings.snapshot();
    let expected = request.expected_document_revision;
    ensure_document_revision(snapshot, expected)?;
    let connection = |id: &str| {
        snapshot
            .connections()
            .iter()
            .find(|item| item.connection_id == id)
            .ok_or(Error::UnknownConnection)
    };
    let mounted_root = |id: &str| {
        snapshot
            .mounted_roots()
            .iter()
            .find(|item| item.mount_id == id)
            .ok_or(Error::UnknownMountedRoot)
    };
    let (connection_id, mutation) = match request.mutation {
        mutation @ (ConnectionMutation::CreateS3Connection { .. }
        | ConnectionMutation::UpdateS3Connection { .. }) => {
            return s3::plan_connection(snapshot, expected, mutation, false)?.commit(settings);
        }
        ConnectionMutation::CreateSftpConnection { .. }
        | ConnectionMutation::UpdateSftpConnection { .. }
        | ConnectionMutation::CreateFtpsConnection { .. }
        | ConnectionMutation::UpdateFtpsConnection { .. } => {
            return Err(Error::UnsupportedProtocol);
        }
        ConnectionMutation::CreateHdfsConnection {
            display_name,
            config,
        } => {
            require_simple_hdfs(&config)?;
            create_connection_mutation(
                snapshot,
                display_name,
                ConnectionAccess::Hdfs(HdfsConnectionSettings::V2(config)),
                anonymous_binding()?,
            )?
        }
        ConnectionMutation::UpdateHdfsConnection {
            connection_id,
            expected_connection_revision,
            display_name,
            config,
        } => {
            let current = connection(&connection_id)?;
            ensure_connection_revision(current, &expected_connection_revision)?;
            require_simple_hdfs(&config)?;
            let ConnectionAccess::Hdfs(previous) = &current.access else {
                return Err(Error::UnsupportedProtocol);
            };
            let credential_binding = match previous {
                HdfsConnectionSettings::V1(_) => anonymous_binding()?,
                HdfsConnectionSettings::V2(previous) => {
                    require_simple_hdfs(previous)?;
                    current.credential_binding.clone()
                }
            };
            let mutation = match previous {
                HdfsConnectionSettings::V2(previous) if previous == &config => {
                    SettingsMutation::UpdateConnectionPresentation {
                        connection_id: connection_id.clone(),
                        display_name,
                        presentation_order: current.presentation_order,
                    }
                }
                _ => SettingsMutation::ReplaceConnectionAccess {
                    connection_id: connection_id.clone(),
                    expected_connection_revision,
                    connection_revision: native_identity("revision")?,
                    display_name: Some(display_name),
                    access: ConnectionAccess::Hdfs(HdfsConnectionSettings::V2(config)),
                    credential_binding,
                },
            };
            (connection_id, mutation)
        }
        ConnectionMutation::DeleteConnection {
            connection_id,
            expected_connection_revision,
        } => {
            let current = connection(&connection_id)?;
            ensure_connection_revision(current, &expected_connection_revision)?;
            if matches!(current.access, ConnectionAccess::Sftp(_)) {
                sftp::require_connection(current)?;
            }
            if matches!(current.access, ConnectionAccess::Ftps(_)) {
                ftps::require_connection(current)?;
            }
            let mutation = SettingsMutation::DeleteConnection {
                connection_id: connection_id.clone(),
                expected_connection_revision,
            };
            (connection_id, mutation)
        }
        ConnectionMutation::CreateS3MountedRoot {
            connection_id,
            display_name,
            root,
        } => {
            s3::require_connection(connection(&connection_id)?)?;
            let mutation = SettingsMutation::CreateMountedRoot {
                mounted_root: MountedRootRecord {
                    mount_id: native_identity("mount")?,
                    connection_id: connection_id.clone(),
                    display_name,
                    root: MountedRootScopeV1::S3(root),
                },
            };
            (connection_id, mutation)
        }
        ConnectionMutation::UpdateS3MountedRoot {
            mount_id,
            display_name,
            root,
        } => {
            let mount = mounted_root(&mount_id)?;
            s3::require_connection(connection(&mount.connection_id)?)?;
            (
                mount.connection_id.clone(),
                SettingsMutation::UpdateMountedRoot {
                    mount_id,
                    display_name,
                    root: MountedRootScopeV1::S3(root),
                },
            )
        }
        ConnectionMutation::CreateSftpMountedRoot {
            connection_id,
            display_name,
            root,
        } => {
            sftp::require_connection(connection(&connection_id)?)?;
            let mutation = SettingsMutation::CreateMountedRoot {
                mounted_root: MountedRootRecord {
                    mount_id: native_identity("mount")?,
                    connection_id: connection_id.clone(),
                    display_name,
                    root: MountedRootScopeV1::Sftp(root),
                },
            };
            (connection_id, mutation)
        }
        ConnectionMutation::UpdateSftpMountedRoot {
            mount_id,
            display_name,
            root,
        } => {
            let mount = mounted_root(&mount_id)?;
            sftp::require_connection(connection(&mount.connection_id)?)?;
            (
                mount.connection_id.clone(),
                SettingsMutation::UpdateMountedRoot {
                    mount_id,
                    display_name,
                    root: MountedRootScopeV1::Sftp(root),
                },
            )
        }
        ConnectionMutation::CreateFtpsMountedRoot {
            connection_id,
            display_name,
            root,
        } => {
            ftps::require_connection(connection(&connection_id)?)?;
            let mutation = SettingsMutation::CreateMountedRoot {
                mounted_root: MountedRootRecord {
                    mount_id: native_identity("mount")?,
                    connection_id: connection_id.clone(),
                    display_name,
                    root: MountedRootScopeV1::Ftps(root),
                },
            };
            (connection_id, mutation)
        }
        ConnectionMutation::UpdateFtpsMountedRoot {
            mount_id,
            display_name,
            root,
        } => {
            let mount = mounted_root(&mount_id)?;
            ftps::require_connection(connection(&mount.connection_id)?)?;
            (
                mount.connection_id.clone(),
                SettingsMutation::UpdateMountedRoot {
                    mount_id,
                    display_name,
                    root: MountedRootScopeV1::Ftps(root),
                },
            )
        }

        ConnectionMutation::CreateHdfsMountedRoot {
            connection_id,
            display_name,
            root,
        } => {
            require_mountable(connection(&connection_id)?)?;
            let mutation = SettingsMutation::CreateMountedRoot {
                mounted_root: MountedRootRecord {
                    mount_id: native_identity("mount")?,
                    connection_id: connection_id.clone(),
                    display_name,
                    root: MountedRootScopeV1::Hdfs(root),
                },
            };
            (connection_id, mutation)
        }
        ConnectionMutation::UpdateHdfsMountedRoot {
            mount_id,
            display_name,
            root,
        } => {
            let mount = mounted_root(&mount_id)?;
            require_mountable(connection(&mount.connection_id)?)?;
            (
                mount.connection_id.clone(),
                SettingsMutation::UpdateMountedRoot {
                    mount_id,
                    display_name,
                    root: MountedRootScopeV1::Hdfs(root),
                },
            )
        }
        ConnectionMutation::ForgetMountedRoot { mount_id } => {
            let mount = mounted_root(&mount_id)?;
            if matches!(mount.root, MountedRootScopeV1::Sftp(_)) {
                sftp::require_connection(connection(&mount.connection_id)?)?;
            }
            if matches!(mount.root, MountedRootScopeV1::Ftps(_)) {
                ftps::require_connection(connection(&mount.connection_id)?)?;
            }
            (
                mount.connection_id.clone(),
                SettingsMutation::ForgetMountedRoot { mount_id },
            )
        }
    };
    commit_connection_mutation(settings, expected, connection_id, mutation)
}

fn create_connection_mutation(
    snapshot: &SettingsSnapshot,
    display_name: String,
    access: ConnectionAccess,
    credential_binding: CredentialBinding,
) -> Result<(String, SettingsMutation), ConnectionMutationError> {
    let connection_id = native_identity("connection")?;
    let presentation_order = snapshot
        .connections()
        .iter()
        .map(|connection| connection.presentation_order)
        .max()
        .map_or(0, |last| last.saturating_add(1));
    let mutation = SettingsMutation::CreateConnection {
        connection: ConnectionRecord {
            connection_id: connection_id.clone(),
            display_name,
            presentation_order,
            connection_revision: native_identity("revision")?,
            access,
            credential_binding,
            host_key_trust: None,
            certificate_trust: None,
        },
    };
    Ok((connection_id, mutation))
}

fn commit_connection_mutation(
    settings: &mut NativeSettings,
    expected: u64,
    connection_id: String,
    mutation: SettingsMutation,
) -> Result<ConnectionMutationResponse, ConnectionMutationError> {
    let receipt = settings
        .apply(expected, mutation)
        .map_err(ConnectionMutationError::Settings)?;
    Ok(ConnectionMutationResponse {
        registry: ConnectionRegistrySnapshot::from_settings(settings.snapshot()),
        changed: receipt.changed(),
        connection_id,
    })
}

fn ensure_document_revision(
    snapshot: &SettingsSnapshot,
    expected: u64,
) -> Result<(), ConnectionMutationError> {
    let actual = snapshot.document_revision();
    if expected == actual {
        Ok(())
    } else {
        Err(ConnectionMutationError::Settings(
            SettingsApplyError::StaleDocumentRevision { expected, actual },
        ))
    }
}

fn require_simple_hdfs(settings: &HdfsConnectionSettingsV2) -> Result<(), ConnectionMutationError> {
    if matches!(
        settings.config().authentication(),
        HdfsAuthenticationV2::Simple { .. }
    ) {
        Ok(())
    } else {
        Err(ConnectionMutationError::UnsupportedProtocol)
    }
}

fn require_mountable(connection: &ConnectionRecord) -> Result<(), ConnectionMutationError> {
    let config = connection
        .access
        .hdfs_v2()
        .ok_or(ConnectionMutationError::UnsupportedProtocol)?;
    if supports_hdfs_metadata(config.config(), &connection.credential_binding.source) {
        Ok(())
    } else {
        Err(ConnectionMutationError::UnsupportedProtocol)
    }
}

pub(crate) fn supports_hdfs_metadata(
    configuration: &HdfsConnectionConfigV2,
    credential: &CredentialSource,
) -> bool {
    matches!(
        (
            configuration.authentication(),
            credential,
            cfg!(feature = "hdfs-kerberos")
        ),
        (
            HdfsAuthenticationV2::Simple { .. },
            CredentialSource::Anonymous {},
            _
        ) | (
            HdfsAuthenticationV2::Kerberos { .. },
            CredentialSource::VaultStatic {},
            true
        )
    )
}

fn ensure_connection_revision(
    connection: &ConnectionRecord,
    expected: &str,
) -> Result<(), ConnectionMutationError> {
    if connection.connection_revision == expected {
        Ok(())
    } else {
        Err(ConnectionMutationError::StaleConnectionRevision)
    }
}

fn anonymous_binding() -> Result<CredentialBinding, ConnectionMutationError> {
    Ok(CredentialBinding {
        binding_id: native_identity("binding")?,
        source: CredentialSource::Anonymous {},
    })
}

fn native_identity(kind: &str) -> Result<String, ConnectionMutationError> {
    let mut random = [0u8; 16];
    getrandom::fill(&mut random).map_err(ConnectionMutationError::IdentityGeneration)?;
    Ok(format!("{kind}.{:032x}", u128::from_be_bytes(random)))
}
