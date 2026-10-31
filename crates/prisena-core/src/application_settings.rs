//! Application-wide, non-secret settings ownership.
//!
//! This module recognizes first run, holds one process-lifetime settings lock,
//! classifies the fixed mirrors, and strictly validates the document's
//! Connection, Mount, and tombstone records together with its typed preference
//! sections. Typed Connection, Mount, cleanup, and preference mutations use one
//! optimistic-concurrency and atomic current-mirror commit boundary. A V1
//! document migrates through its legacy versions to V8 on read. Non-secret
//! configuration survives while legacy credentials are retired; V8 is written
//! at the next explicit commit. V7 added the SFTP access/root variants and the
//! local-only SFTP host-key trust record (WP10b); V8 adds the FTPS variants
//! and the local-only FTPS certificate trust record (WP11b). An older document
//! cannot carry what a later version added and is read unchanged.

use crate::application_preferences::{
    AppearanceMode, AppearanceSection, ApplicationSettingsView, CodeTheme, EvidenceSection,
    EvidenceSetting, OpenBudgetSection, OpenBudgetSetting, PluginDefaultCandidate,
    PluginDefaultsSection, PreferenceValidationError, QueryEngineSection, QueryEngineSetting,
    SettingsDomain, WorkerJobSetting, WorkerJobsSection,
};
use crate::ftps_settings::{
    FtpsCertificateTrustV1, FtpsConnectionSettingsV1, FtpsMountedRootSettingsV1,
};
use crate::hdfs_settings::{HdfsConnectionSettingsV1, HdfsMountedRootSettingsV1};
use crate::sftp_settings::{
    SftpConnectionSettingsV1, SftpHostKeyTrustV1, SftpMountedRootSettingsV1,
};
use rustix::fs::{AtFlags, FileType, Mode, OFlags, RenameFlags};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::fs::{DirBuilder, File, TryLockError};
use std::io::{self, Read, Seek, Write};
use std::net::Ipv4Addr;
use std::os::unix::fs::DirBuilderExt;
use std::path::Path;
use url::Url;

const PRIMARY_FILE_NAME: &str = "application-settings.json";
const BACKUP_FILE_NAME: &str = "application-settings.backup.json";
const LOCK_FILE_NAME: &str = "application-settings.lock";
const UNREADABLE_FILE_PREFIX: &str = "application-settings.unreadable.";
const MAX_SETTINGS_BYTES: u64 = 8 * 1024 * 1024;
pub const PORTABLE_SETTINGS_MAX_BYTES: u64 = MAX_SETTINGS_BYTES;
const SETTINGS_FORMAT: &str = "prisena.application-settings";
const CURRENT_SCHEMA_VERSION: u64 = 8;
const V7_SCHEMA_VERSION: u64 = 7;
const V6_SCHEMA_VERSION: u64 = 6;
const V5_SCHEMA_VERSION: u64 = 5;
const V4_SCHEMA_VERSION: u64 = 4;
const V3_SCHEMA_VERSION: u64 = 3;
const V2_SCHEMA_VERSION: u64 = 2;
const LEGACY_SCHEMA_VERSION: u64 = 1;
const PORTABLE_SETTINGS_FORMAT: &str = "prisena.portable-connection-settings";
const PORTABLE_SETTINGS_SCHEMA_VERSION: u64 = 7;
const PORTABLE_V6_SCHEMA_VERSION: u64 = 6;
const PORTABLE_V5_SCHEMA_VERSION: u64 = 5;
const MAX_CONNECTIONS: usize = 256;
const MAX_MOUNTS_PER_CONNECTION: usize = 32;
const MAX_MOUNTED_ROOTS: usize = 1_024;
const MAX_COMBINED_TOMBSTONES: usize = 256;
const MAX_REGISTRY_ID_BYTES: usize = 128;
const MAX_DISPLAY_NAME_BYTES: usize = 256;
const MAX_PROFILE_NAME_BYTES: usize = 128;
const MAX_REGION_BYTES: usize = 128;
const MAX_ENDPOINT_BYTES: usize = 2_048;
const MAX_PATH_STYLE_BUCKET_BYTES: usize = 255;
const MAX_VIRTUAL_HOSTED_BUCKET_BYTES: usize = 63;
const MAX_PREFIX_BYTES: usize = 1_024;

/// The concrete owner of one process's application settings snapshot.
#[derive(Debug)]
pub struct NativeSettings {
    app_config_directory: File,
    _lifetime_lock: File,
    snapshot: SettingsSnapshot,
    write_state: SettingsWriteState,
    #[cfg(test)]
    commit_failpoint: SettingsCommitFailpoint,
}

/// An exclusive settings owner that cannot interpret a future document.
#[derive(Debug)]
pub struct UnsupportedSettings {
    _app_config_directory: File,
    _lifetime_lock: File,
    schema_version: u64,
}

/// An exclusive settings owner that requires an explicit mirror recovery.
#[derive(Debug)]
pub struct RecoverableSettings {
    app_config_directory: File,
    lifetime_lock: File,
    snapshot: SettingsSnapshot,
    primary: RecoveryPrimary,
}

/// An exclusive settings owner preserving mirrors that cannot be validated.
#[derive(Debug)]
pub struct DamagedSettings {
    _app_config_directory: File,
    _lifetime_lock: File,
}

/// The explicit result of opening the application settings directory.
#[derive(Debug)]
#[non_exhaustive]
pub enum SettingsStartup {
    /// Neither committed mirror exists, so the registry begins empty.
    FirstRun(NativeSettings),
    /// Another settings owner holds the process-lifetime lock.
    SecondProcessLock,
    /// The authoritative supported document is ready for projection.
    Ready(NativeSettings),
    /// The authoritative document belongs to a future schema.
    UnsupportedVersion(UnsupportedSettings),
    /// The primary is unavailable but the committed backup is supported.
    RecoveryRequired(RecoverableSettings),
    /// Neither existing mirror can establish a supported committed snapshot.
    Damaged(DamagedSettings),
}

/// One semantic change to the non-secret settings document.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum SettingsMutation {
    /// Introduces one native-identified non-secret Connection record.
    CreateConnection { connection: ConnectionRecord },
    /// Changes only presentation fields and preserves Connection Revision.
    UpdateConnectionPresentation {
        connection_id: String,
        display_name: String,
        presentation_order: u32,
    },
    /// Replaces access-affecting fields and creates one fresh Revision.
    ReplaceConnectionAccess {
        connection_id: String,
        expected_connection_revision: String,
        connection_revision: String,
        access: ConnectionAccessV1,
        credential_binding: CredentialBinding,
    },
    /// Records one natively confirmed SFTP host key. It never changes the
    /// Connection Revision or Credential Binding; its trust epoch is exactly
    /// one more than the expected one (0 when no key was trusted yet).
    SetSftpHostKeyTrust {
        connection_id: String,
        expected_connection_revision: String,
        expected_trust_epoch: u64,
        trust: SftpHostKeyTrustV1,
    },
    /// Records one natively confirmed FTPS end-entity certificate. It never
    /// changes the Connection Revision or Credential Binding; its trust epoch
    /// is exactly one more than the expected one (0 when none was trusted).
    SetFtpsCertificateTrust {
        connection_id: String,
        expected_connection_revision: String,
        expected_trust_epoch: u64,
        trust: FtpsCertificateTrustV1,
    },
    /// Removes one Connection and all of its Mounted Root Specifications.
    DeleteConnection {
        connection_id: String,
        expected_connection_revision: String,
    },
    /// Introduces one native-identified Mounted Root Specification.
    CreateMountedRoot { mounted_root: MountedRootRecord },
    /// Updates one Mount while preserving its stable identity and Connection.
    UpdateMountedRoot {
        mount_id: String,
        display_name: String,
        root: MountedRootScopeV1,
    },
    /// Removes discovery configuration without touching a Connection or Session.
    ForgetMountedRoot { mount_id: String },
    /// Atomically replaces desired Connection/Mount configuration while
    /// preserving every existing cleanup/deletion obligation. All supplied
    /// identities must already be freshly minted by the native authority.
    ReplaceDesiredConfiguration {
        connections: Vec<ConnectionRecord>,
        mounted_roots: Vec<MountedRootRecord>,
        preferences: Box<PortablePreferenceSections>,
    },
    /// Removes a deletion tombstone after every cleanup obligation is gone.
    CompleteConnectionDeletion { connection_id: String },
    /// Records that one exact superseded vault item has already been removed.
    CompleteCredentialCleanup {
        connection_id: String,
        vault_binding_id: String,
    },
    /// Assigns the shell appearance. `None` restores the registered default.
    SetAppearanceMode { mode: Option<AppearanceMode> },
    /// Assigns the code syntax palette. `None` restores the default.
    SetCodeTheme { theme: Option<CodeTheme> },
    /// Requests the higher-refresh policy. `false` or `None` restores default.
    SetHighRefreshRate { value: Option<bool> },
    /// Assigns one Query Engine field. A default value unsets the field.
    SetQueryEngineSetting { setting: QueryEngineSetting },
    /// Assigns one Opening & Resources field. A default value unsets the field.
    SetOpenBudgetSetting { setting: OpenBudgetSetting },
    /// Assigns one Evidence field.
    SetEvidenceSetting { setting: EvidenceSetting },
    /// Assigns one schema-v3 Worker Job field.
    SetWorkerJobSetting { setting: WorkerJobSetting },
    /// Selects the whole plugin of one format for new independent
    /// Open/Generate requests. `None`, or the format's registered default
    /// among the described `plugins`, removes the stored choice.
    SetPluginDefault {
        format_id: String,
        plugin_id: Option<String>,
        plugins: Vec<PluginDefaultCandidate>,
    },
    /// Restores every field of one Settings Domain to its registered default.
    ResetSettingsDomain { domain: SettingsDomain },
}

/// The durable result of applying one settings mutation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MutationReceipt {
    document_revision: u64,
    changed: bool,
}

/// A settings mutation that was not durably and unambiguously published.
#[derive(Debug)]
#[non_exhaustive]
pub enum SettingsApplyError {
    StaleDocumentRevision {
        expected: u64,
        actual: u64,
    },
    InvalidMutation,
    /// One preference value fell outside the registered schema. The rejected
    /// value is never clamped into range.
    InvalidPreference(PreferenceValidationError),
    DocumentRevisionExhausted,
    Io(io::Error),
    CommitIndeterminate(io::Error),
}

/// An explicit mirror recovery that could not establish one committed primary.
#[derive(Debug)]
#[non_exhaustive]
pub enum SettingsRecoveryError {
    /// The fixed primary child no longer identifies the file classified at open.
    PrimaryChanged,
    /// Recovery failed before replacing the primary commit point.
    Io(io::Error),
    /// Recovery replaced the primary but could not prove final durability.
    CommitIndeterminate(io::Error),
}

/// A credential-free portable desired-settings document was invalid.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum PortableSettingsError {
    TooLarge,
    Invalid,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SettingsWriteState {
    Writable,
    CommitIndeterminate,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SettingsCommitFailpoint {
    None,
    #[cfg(test)]
    AfterBackupSync,
    #[cfg(test)]
    AfterPrimaryReplace,
}

#[derive(Debug)]
enum RecoveryPrimary {
    Missing,
    Unreadable(File),
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SettingsDocumentProbe {
    format: String,
    schema_version: u64,
}

/// The legacy document shape, retained only to read a V1 mirror. It admits no
/// preference section, so a mirror that claims V1 while carrying one was not
/// written by any released build and is preserved as damaged rather than read.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SettingsDocumentV1 {
    format: String,
    schema_version: u64,
    document_revision: u64,
    connections: Vec<LegacyConnectionRecord>,
    mounted_roots: Vec<MountedRootRecordV5>,
    connection_deletion_tombstones: Vec<ConnectionDeletionTombstoneV1>,
    credential_cleanup_tombstones: Vec<LegacyCredentialCleanupTombstone>,
}

/// Schema v2 adds the baseline preference sections to V1 by
/// structural addition; an absent section carries no field and means every
/// registered default.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SettingsDocumentV2 {
    format: String,
    schema_version: u64,
    document_revision: u64,
    connections: Vec<LegacyConnectionRecord>,
    mounted_roots: Vec<MountedRootRecordV5>,
    connection_deletion_tombstones: Vec<ConnectionDeletionTombstoneV1>,
    credential_cleanup_tombstones: Vec<LegacyCredentialCleanupTombstone>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    appearance: Option<AppearanceSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    query_engine: Option<QueryEngineSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    open_budget: Option<OpenBudgetSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    evidence: Option<EvidenceSection>,
}

/// Strict schema-v3 input, admitted only for retirement of legacy sources.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SettingsDocumentV3 {
    format: String,
    schema_version: u64,
    document_revision: u64,
    connections: Vec<LegacyConnectionRecord>,
    mounted_roots: Vec<MountedRootRecordV5>,
    connection_deletion_tombstones: Vec<ConnectionDeletionTombstoneV1>,
    credential_cleanup_tombstones: Vec<LegacyCredentialCleanupTombstone>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    appearance: Option<AppearanceSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    query_engine: Option<QueryEngineSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    open_budget: Option<OpenBudgetSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    evidence: Option<EvidenceSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    worker_jobs: Option<WorkerJobsSection>,
}

/// Schema v4 stores only vault/anonymous sources and vault cleanup obligations.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SettingsDocumentV4 {
    format: String,
    schema_version: u64,
    document_revision: u64,
    connections: Vec<ConnectionRecordV5>,
    mounted_roots: Vec<MountedRootRecordV5>,
    connection_deletion_tombstones: Vec<ConnectionDeletionTombstoneV1>,
    credential_cleanup_tombstones: Vec<CredentialCleanupTombstoneV4>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    appearance: Option<AppearanceSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    query_engine: Option<QueryEngineSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    open_budget: Option<OpenBudgetSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    evidence: Option<EvidenceSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    worker_jobs: Option<WorkerJobsSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    plugin_defaults: Option<PluginDefaultsSection>,
}

/// V6 stores protocol-qualified access/root records after the V5 plugin
/// default; V7 adds the SFTP variants and the local SFTP host-key trust
/// record; V8 (this shape) adds the FTPS variants and the local FTPS
/// certificate trust record. V6 and V7 mirrors are read through this same
/// shape and admitted only when they carry nothing a later version added
/// (`migrate_v6`, `migrate_v7`).
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SettingsDocumentV8 {
    format: String,
    schema_version: u64,
    document_revision: u64,
    connections: Vec<ConnectionRecord>,
    mounted_roots: Vec<MountedRootRecord>,
    connection_deletion_tombstones: Vec<ConnectionDeletionTombstoneV1>,
    credential_cleanup_tombstones: Vec<CredentialCleanupTombstoneV4>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    appearance: Option<AppearanceSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    query_engine: Option<QueryEngineSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    open_budget: Option<OpenBudgetSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    evidence: Option<EvidenceSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    worker_jobs: Option<WorkerJobsSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    plugin_defaults: Option<PluginDefaultsSection>,
}

/// A debug #405 V4 document could still carry pre-vault Connection records.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SettingsDocumentV4Legacy {
    format: String,
    schema_version: u64,
    document_revision: u64,
    connections: Vec<LegacyConnectionRecord>,
    mounted_roots: Vec<MountedRootRecordV5>,
    connection_deletion_tombstones: Vec<ConnectionDeletionTombstoneV1>,
    credential_cleanup_tombstones: Vec<LegacyCredentialCleanupTombstone>,
    #[serde(default)]
    appearance: Option<AppearanceSection>,
    #[serde(default)]
    query_engine: Option<QueryEngineSection>,
    #[serde(default)]
    open_budget: Option<OpenBudgetSection>,
    #[serde(default)]
    evidence: Option<EvidenceSection>,
    #[serde(default)]
    worker_jobs: Option<WorkerJobsSection>,
    #[serde(default)]
    plugin_defaults: Option<PluginDefaultsSection>,
}

impl SettingsDocumentV1 {
    /// Migrates one read V1 document by structural addition. The migration is
    /// lossless and transforms no existing record.
    fn migrate(self) -> SettingsDocumentV2 {
        SettingsDocumentV2 {
            format: self.format,
            schema_version: V2_SCHEMA_VERSION,
            document_revision: self.document_revision,
            connections: self.connections,
            mounted_roots: self.mounted_roots,
            connection_deletion_tombstones: self.connection_deletion_tombstones,
            credential_cleanup_tombstones: self.credential_cleanup_tombstones,
            appearance: None,
            query_engine: None,
            open_budget: None,
            evidence: None,
        }
    }
}

impl SettingsDocumentV2 {
    fn migrate(self) -> SettingsDocumentV3 {
        SettingsDocumentV3 {
            format: self.format,
            schema_version: V3_SCHEMA_VERSION,
            document_revision: self.document_revision,
            connections: self.connections,
            mounted_roots: self.mounted_roots,
            connection_deletion_tombstones: self.connection_deletion_tombstones,
            credential_cleanup_tombstones: self.credential_cleanup_tombstones,
            appearance: self.appearance,
            query_engine: self.query_engine,
            open_budget: self.open_budget,
            evidence: self.evidence,
            worker_jobs: None,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LegacyConnectionRecord {
    connection_id: String,
    display_name: String,
    presentation_order: u32,
    connection_revision: String,
    endpoint: ConnectionEndpoint,
    addressing: Addressing,
    transport: TransportSecurity,
    credential_binding: LegacyCredentialBinding,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LegacyCredentialBinding {
    binding_id: String,
    source: LegacyCredentialSource,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
enum LegacyCredentialSource {
    KeychainStatic {},
    EnvironmentOnly {},
    SharedStaticProfile {
        #[serde(rename = "profileName")]
        profile_name: String,
    },
    Anonymous {},
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LegacyCredentialCleanupTombstone {
    connection_id: String,
    keychain_binding_id: String,
}

impl SettingsDocumentV3 {
    fn migrate(self) -> io::Result<Option<SettingsDocumentV8>> {
        if self.schema_version != V3_SCHEMA_VERSION {
            return Ok(None);
        }
        let mut connections = Vec::with_capacity(self.connections.len());
        for connection in self.connections {
            let source = match connection.credential_binding.source {
                LegacyCredentialSource::SharedStaticProfile { profile_name } => {
                    if !is_valid_profile_name(&profile_name) {
                        return Ok(None);
                    }
                    CredentialSource::VaultStatic {}
                }
                LegacyCredentialSource::KeychainStatic {}
                | LegacyCredentialSource::EnvironmentOnly {} => CredentialSource::VaultStatic {},
                LegacyCredentialSource::Anonymous {} => CredentialSource::Anonymous {},
            };
            connections.push(ConnectionRecord {
                connection_id: connection.connection_id,
                display_name: connection.display_name,
                presentation_order: connection.presentation_order,
                connection_revision: connection.connection_revision,
                access: ConnectionAccessV1::S3(S3ConnectionAccessV1 {
                    endpoint: connection.endpoint,
                    addressing: connection.addressing,
                    transport: connection.transport,
                }),
                credential_binding: CredentialBinding {
                    binding_id: connection.credential_binding.binding_id,
                    source,
                },
                host_key_trust: None,
                certificate_trust: None,
            });
        }
        let mut document = SettingsDocumentV8 {
            format: self.format,
            schema_version: CURRENT_SCHEMA_VERSION,
            document_revision: self.document_revision,
            connections,
            mounted_roots: self
                .mounted_roots
                .into_iter()
                .map(MountedRootRecord::from)
                .collect(),
            connection_deletion_tombstones: self.connection_deletion_tombstones,
            credential_cleanup_tombstones: self
                .credential_cleanup_tombstones
                .into_iter()
                .map(|item| CredentialCleanupTombstoneV4 {
                    connection_id: item.connection_id,
                    vault_binding_id: item.keychain_binding_id,
                })
                .collect(),
            appearance: self.appearance,
            query_engine: self.query_engine,
            open_budget: self.open_budget,
            evidence: self.evidence,
            worker_jobs: self.worker_jobs,
            plugin_defaults: None,
        };
        // Validate every old reference and bound before discarding any obligation.
        if !is_valid_settings_document(&document) {
            return Ok(None);
        }
        for connection in &mut document.connections {
            if matches!(
                connection.credential_binding.source,
                CredentialSource::VaultStatic {}
            ) {
                let mut random = [0_u8; 16];
                getrandom::fill(&mut random)
                    .map_err(|error| io::Error::other(error.to_string()))?;
                connection.credential_binding.binding_id =
                    format!("binding.{:032x}", u128::from_be_bytes(random));
            }
        }
        // Retired Keychain entries are never read, migrated, or deleted. Their
        // old cleanup obligations must never target the new vault backend.
        document.credential_cleanup_tombstones.clear();
        document.connection_deletion_tombstones.clear();
        Ok(Some(document))
    }
}

impl SettingsDocumentV4 {
    fn migrate(self) -> SettingsDocumentV8 {
        SettingsDocumentV8 {
            format: self.format,
            schema_version: CURRENT_SCHEMA_VERSION,
            document_revision: self.document_revision,
            connections: self
                .connections
                .into_iter()
                .map(ConnectionRecord::from)
                .collect(),
            mounted_roots: self
                .mounted_roots
                .into_iter()
                .map(MountedRootRecord::from)
                .collect(),
            connection_deletion_tombstones: self.connection_deletion_tombstones,
            credential_cleanup_tombstones: self.credential_cleanup_tombstones,
            appearance: self.appearance,
            query_engine: self.query_engine,
            open_budget: self.open_budget,
            evidence: self.evidence,
            worker_jobs: self.worker_jobs,
            plugin_defaults: self.plugin_defaults,
        }
    }
}

impl SettingsDocumentV4Legacy {
    fn migrate(self) -> io::Result<Option<SettingsDocumentV8>> {
        if self.schema_version != V4_SCHEMA_VERSION {
            return Ok(None);
        }
        let plugin_defaults = self.plugin_defaults;
        let old = SettingsDocumentV3 {
            format: self.format,
            schema_version: V3_SCHEMA_VERSION,
            document_revision: self.document_revision,
            connections: self.connections,
            mounted_roots: self.mounted_roots,
            connection_deletion_tombstones: self.connection_deletion_tombstones,
            credential_cleanup_tombstones: self.credential_cleanup_tombstones,
            appearance: self.appearance,
            query_engine: self.query_engine,
            open_budget: self.open_budget,
            evidence: self.evidence,
            worker_jobs: self.worker_jobs,
        };
        let Some(mut document) = old.migrate()? else {
            return Ok(None);
        };
        document.plugin_defaults = plugin_defaults;
        Ok(is_valid_settings_document(&document).then_some(document))
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct PortableSettingsDocumentV1 {
    format: String,
    schema_version: u64,
    pub(crate) connections: Vec<PortableConnectionV1>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PortableSettingsDocumentV2 {
    format: String,
    schema_version: u64,
    connections: Vec<PortableConnectionV1>,
    #[serde(default)]
    appearance: Option<AppearanceSection>,
    #[serde(default)]
    query_engine: Option<QueryEngineSection>,
    #[serde(default)]
    open_budget: Option<OpenBudgetSection>,
    #[serde(default)]
    evidence: Option<EvidenceSection>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct PortableSettingsDocumentV7 {
    format: String,
    schema_version: u64,
    pub(crate) connections: Vec<PortableConnectionV7>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) appearance: Option<AppearanceSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) query_engine: Option<QueryEngineSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) open_budget: Option<OpenBudgetSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) evidence: Option<EvidenceSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) worker_jobs: Option<WorkerJobsSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) plugin_defaults: Option<PluginDefaultsSection>,
}

impl PortableSettingsDocumentV7 {
    fn carries(
        &self,
        access: fn(&ConnectionAccessV1) -> bool,
        root: fn(&MountedRootScopeV1) -> bool,
    ) -> bool {
        self.connections.iter().any(|connection| {
            access(&connection.access)
                || connection
                    .mounted_roots
                    .iter()
                    .any(|mounted| root(&mounted.root))
        })
    }

    fn carries_sftp(&self) -> bool {
        self.carries(
            |access| access.sftp().is_some(),
            |root| root.sftp().is_some(),
        )
    }

    fn carries_ftps(&self) -> bool {
        self.carries(
            |access| access.ftps().is_some(),
            |root| root.ftps().is_some(),
        )
    }

    /// Portable V5 has V7's shape without an SFTP or FTPS Connection or Mount.
    fn migrate_v5(mut self) -> Option<Self> {
        if self.schema_version != PORTABLE_V5_SCHEMA_VERSION
            || self.carries_sftp()
            || self.carries_ftps()
        {
            return None;
        }
        self.schema_version = PORTABLE_SETTINGS_SCHEMA_VERSION;
        Some(self)
    }

    /// Portable V6 has V7's shape without an FTPS Connection or Mount.
    fn migrate_v6(mut self) -> Option<Self> {
        if self.schema_version != PORTABLE_V6_SCHEMA_VERSION || self.carries_ftps() {
            return None;
        }
        self.schema_version = PORTABLE_SETTINGS_SCHEMA_VERSION;
        Some(self)
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct PortableSettingsDocumentV3 {
    format: String,
    schema_version: u64,
    pub(crate) connections: Vec<PortableConnectionV1>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) appearance: Option<AppearanceSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) query_engine: Option<QueryEngineSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) open_budget: Option<OpenBudgetSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) evidence: Option<EvidenceSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) worker_jobs: Option<WorkerJobsSection>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
/// Preference sections replaced atomically with imported desired configuration.
///
/// The fields remain crate-owned so callers cannot bypass the portable-settings
/// parser and validation boundary.
#[doc(hidden)]
pub struct PortablePreferenceSections {
    pub(crate) appearance: AppearanceSection,
    pub(crate) query_engine: QueryEngineSection,
    pub(crate) open_budget: OpenBudgetSection,
    pub(crate) evidence: EvidenceSection,
    pub(crate) worker_jobs: WorkerJobsSection,
    pub(crate) plugin_defaults: PluginDefaultsSection,
}

impl PortableSettingsDocumentV1 {
    fn migrate(self) -> PortableSettingsDocumentV2 {
        PortableSettingsDocumentV2 {
            format: self.format,
            schema_version: 2,
            connections: self.connections,
            appearance: None,
            query_engine: None,
            open_budget: None,
            evidence: None,
        }
    }
}

impl PortableSettingsDocumentV2 {
    fn migrate(self) -> PortableSettingsDocumentV3 {
        PortableSettingsDocumentV3 {
            format: self.format,
            schema_version: 3,
            connections: self.connections,
            appearance: self.appearance,
            query_engine: self.query_engine,
            open_budget: self.open_budget,
            evidence: self.evidence,
            worker_jobs: None,
        }
    }
}

impl PortableSettingsDocumentV3 {
    fn migrate(self) -> PortableSettingsDocumentV7 {
        PortableSettingsDocumentV7 {
            format: self.format,
            schema_version: PORTABLE_SETTINGS_SCHEMA_VERSION,
            connections: self
                .connections
                .into_iter()
                .map(PortableConnectionV7::from)
                .collect(),
            appearance: self.appearance,
            query_engine: self.query_engine,
            open_budget: self.open_budget,
            evidence: self.evidence,
            worker_jobs: self.worker_jobs,
            plugin_defaults: None,
        }
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct PortableConnectionV1 {
    pub(crate) display_name: String,
    pub(crate) presentation_order: u32,
    pub(crate) endpoint: ConnectionEndpoint,
    pub(crate) addressing: Addressing,
    pub(crate) transport: TransportSecurity,
    pub(crate) mounted_roots: Vec<PortableMountedRootV1>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct PortableMountedRootV1 {
    pub(crate) display_name: String,
    pub(crate) bucket: String,
    pub(crate) prefix: String,
    pub(crate) region_binding: RegionBinding,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ConnectionRecord {
    pub connection_id: String,
    pub display_name: String,
    pub presentation_order: u32,
    pub connection_revision: String,
    pub access: ConnectionAccessV1,
    pub credential_binding: CredentialBinding,
    /// V7, SFTP only: the natively confirmed host key of the current
    /// endpoint. Local state: portable export and import never carry it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_key_trust: Option<SftpHostKeyTrustV1>,
    /// V8, FTPS only: the natively confirmed end-entity certificate of the
    /// current endpoint. Local state: portable export and import never carry
    /// it. Boxed: its display facts would otherwise triple the record.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub certificate_trust: Option<Box<FtpsCertificateTrustV1>>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ConnectionRecordV5 {
    pub connection_id: String,
    pub display_name: String,
    pub presentation_order: u32,
    pub connection_revision: String,
    pub endpoint: ConnectionEndpoint,
    pub addressing: Addressing,
    pub transport: TransportSecurity,
    pub credential_binding: CredentialBinding,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum ConnectionEndpoint {
    AwsRegional {
        #[schemars(regex = "prisena_model::wire::NON_EMPTY_PATTERN")]
        region: String,
    },
    Custom {
        #[serde(rename = "baseUrl")]
        #[schemars(regex = "prisena_model::wire::NON_EMPTY_PATTERN")]
        base_url: String,
        #[serde(rename = "signingRegion")]
        #[schemars(regex = "prisena_model::wire::NON_EMPTY_PATTERN")]
        signing_region: String,
        #[serde(rename = "defaultBucketRegion")]
        #[schemars(regex = "prisena_model::wire::NON_EMPTY_PATTERN")]
        default_bucket_region: String,
    },
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Addressing {
    PathStyle,
    VirtualHostedStyle,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum TransportSecurity {
    HttpsSystemTrust,
    HttpCleartext,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CredentialBinding {
    pub binding_id: String,
    pub source: CredentialSource,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum CredentialSource {
    VaultStatic {},
    Anonymous {},
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MountedRootRecord {
    pub mount_id: String,
    pub connection_id: String,
    pub display_name: String,
    pub root: MountedRootScopeV1,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct MountedRootRecordV5 {
    pub mount_id: String,
    pub connection_id: String,
    pub display_name: String,
    pub bucket: String,
    pub prefix: String,
    pub region_binding: RegionBinding,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum RegionBinding {
    Fixed {
        #[schemars(regex = "prisena_model::wire::NON_EMPTY_PATTERN")]
        region: String,
    },
    ConnectionDefault,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ConnectionDeletionTombstoneV1 {
    connection_id: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CredentialCleanupTombstoneV4 {
    connection_id: String,
    vault_binding_id: String,
}

enum SettingsMirrorClassification {
    Future(u64),
    Ready(Box<SettingsSnapshot>),
    Damaged,
}

/// A non-secret projection of the committed application registry.
#[derive(Clone, Debug)]
pub struct SettingsSnapshot {
    document_revision: u64,
    connections: Vec<ConnectionRecord>,
    mounted_roots: Vec<MountedRootRecord>,
    connection_deletion_tombstones: Vec<ConnectionDeletionTombstoneV1>,
    credential_cleanup_tombstones: Vec<CredentialCleanupTombstoneV4>,
    appearance: AppearanceSection,
    query_engine: QueryEngineSection,
    open_budget: OpenBudgetSection,
    evidence: EvidenceSection,
    worker_jobs: WorkerJobsSection,
    plugin_defaults: PluginDefaultsSection,
}

impl NativeSettings {
    /// Reads one committed primary mirror for local-only work in a second
    /// process. This path does not take the lifetime lock, repair permissions,
    /// recover a backup, or grant Connection/credential authority. A primary
    /// opened before an atomic replacement remains a coherent old revision.
    pub fn read_secondary_local_snapshot(
        app_config_directory: impl AsRef<Path>,
    ) -> io::Result<SettingsSnapshot> {
        let directory = File::from(
            rustix::fs::open(
                app_config_directory.as_ref(),
                OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::empty(),
            )
            .map_err(io::Error::from)?,
        );
        let Some(mut primary) =
            open_optional_settings_mirror_readonly(&directory, PRIMARY_FILE_NAME)?
        else {
            if open_optional_settings_mirror_readonly(&directory, BACKUP_FILE_NAME)?.is_some() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "application settings primary is missing",
                ));
            }
            return Ok(SettingsSnapshot::empty());
        };
        match classify_settings_mirror(&mut primary)? {
            SettingsMirrorClassification::Ready(snapshot) => Ok(*snapshot),
            SettingsMirrorClassification::Future(_) | SettingsMirrorClassification::Damaged => {
                Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "application settings primary is not a supported committed snapshot",
                ))
            }
        }
    }

    /// Classifies the two fixed settings mirrors without creating settings,
    /// acquiring credentials, performing recovery, or doing remote I/O.
    pub fn open(app_config_directory: impl AsRef<Path>) -> io::Result<SettingsStartup> {
        let app_config_directory = app_config_directory.as_ref();
        let app_config_directory = open_app_config_directory(app_config_directory)?;
        let Some(lifetime_lock) = acquire_lifetime_lock(&app_config_directory)? else {
            return Ok(SettingsStartup::SecondProcessLock);
        };
        let mut primary = open_optional_settings_mirror(&app_config_directory, PRIMARY_FILE_NAME)?;
        let primary_classification = match primary.as_mut() {
            Some(primary) => Some(classify_settings_mirror(primary)?),
            None => None,
        };
        let recovery_primary = match primary_classification {
            Some(SettingsMirrorClassification::Future(schema_version)) => {
                return Ok(SettingsStartup::UnsupportedVersion(UnsupportedSettings {
                    _app_config_directory: app_config_directory,
                    _lifetime_lock: lifetime_lock,
                    schema_version,
                }));
            }
            Some(SettingsMirrorClassification::Ready(snapshot)) => {
                return Ok(SettingsStartup::Ready(Self {
                    app_config_directory,
                    _lifetime_lock: lifetime_lock,
                    snapshot: *snapshot,
                    write_state: SettingsWriteState::Writable,
                    #[cfg(test)]
                    commit_failpoint: SettingsCommitFailpoint::None,
                }));
            }
            Some(SettingsMirrorClassification::Damaged) => {
                RecoveryPrimary::Unreadable(primary.take().ok_or_else(|| {
                    io::Error::other("classified application settings primary was not retained")
                })?)
            }
            None => RecoveryPrimary::Missing,
        };
        let mut backup = open_optional_settings_mirror(&app_config_directory, BACKUP_FILE_NAME)?;
        let backup_classification = match backup.as_mut() {
            Some(backup) => Some(classify_settings_mirror(backup)?),
            None => None,
        };
        match backup_classification {
            Some(SettingsMirrorClassification::Future(schema_version)) => {
                return Ok(SettingsStartup::UnsupportedVersion(UnsupportedSettings {
                    _app_config_directory: app_config_directory,
                    _lifetime_lock: lifetime_lock,
                    schema_version,
                }));
            }
            Some(SettingsMirrorClassification::Ready(snapshot)) => {
                return Ok(SettingsStartup::RecoveryRequired(RecoverableSettings {
                    app_config_directory,
                    lifetime_lock,
                    snapshot: *snapshot,
                    primary: recovery_primary,
                }));
            }
            Some(SettingsMirrorClassification::Damaged) | None => {}
        }

        if matches!(&recovery_primary, RecoveryPrimary::Missing) && backup.is_none() {
            return Ok(SettingsStartup::FirstRun(Self {
                app_config_directory,
                _lifetime_lock: lifetime_lock,
                snapshot: SettingsSnapshot::empty(),
                write_state: SettingsWriteState::Writable,
                #[cfg(test)]
                commit_failpoint: SettingsCommitFailpoint::None,
            }));
        }

        Ok(SettingsStartup::Damaged(DamagedSettings {
            _app_config_directory: app_config_directory,
            _lifetime_lock: lifetime_lock,
        }))
    }

    /// Returns the current non-secret registry projection.
    pub fn snapshot(&self) -> &SettingsSnapshot {
        &self.snapshot
    }

    /// Serializes portable non-secret preferences and desired Connection/Mount
    /// configuration. Local identity, bindings and tombstones never enter it.
    pub(crate) fn export_portable_settings(&self) -> Result<Vec<u8>, PortableSettingsError> {
        let mut connections = self.snapshot.connections.iter().collect::<Vec<_>>();
        connections.sort_by(|left, right| {
            left.presentation_order
                .cmp(&right.presentation_order)
                .then_with(|| left.connection_id.cmp(&right.connection_id))
        });
        let connections = connections
            .into_iter()
            .map(|connection| {
                let mut mounted_roots = self
                    .snapshot
                    .mounted_roots
                    .iter()
                    .filter(|mounted| mounted.connection_id == connection.connection_id)
                    .collect::<Vec<_>>();
                mounted_roots.sort_by(|left, right| left.mount_id.cmp(&right.mount_id));
                PortableConnectionV7 {
                    display_name: connection.display_name.clone(),
                    presentation_order: connection.presentation_order,
                    access: connection.access.clone(),
                    mounted_roots: mounted_roots
                        .into_iter()
                        .map(|mounted| PortableMountedRootV7 {
                            display_name: mounted.display_name.clone(),
                            root: mounted.root.clone(),
                        })
                        .collect(),
                }
            })
            .collect();
        let document = PortableSettingsDocumentV7 {
            format: PORTABLE_SETTINGS_FORMAT.to_owned(),
            schema_version: PORTABLE_SETTINGS_SCHEMA_VERSION,
            connections,
            appearance: Some(self.snapshot.appearance.clone())
                .filter(|section| !section.is_default()),
            query_engine: Some(self.snapshot.query_engine.clone())
                .filter(|section| !section.is_default()),
            open_budget: Some(self.snapshot.open_budget.clone())
                .filter(|section| !section.is_default()),
            evidence: Some(self.snapshot.evidence).filter(|section| !section.is_default()),
            worker_jobs: Some(self.snapshot.worker_jobs.clone())
                .filter(|section| !section.is_default()),
            plugin_defaults: Some(self.snapshot.plugin_defaults.clone())
                .filter(|section| !section.is_default()),
        };
        let serialized =
            serde_json::to_vec_pretty(&document).map_err(|_| PortableSettingsError::Invalid)?;
        if serialized.len() as u64 > MAX_SETTINGS_BYTES {
            return Err(PortableSettingsError::TooLarge);
        }
        Ok(serialized)
    }

    pub(crate) fn decode_portable_settings(
        bytes: &[u8],
    ) -> Result<PortableSettingsDocumentV7, PortableSettingsError> {
        if bytes.len() as u64 > MAX_SETTINGS_BYTES {
            return Err(PortableSettingsError::TooLarge);
        }
        let probe: SettingsDocumentProbe =
            serde_json::from_slice(bytes).map_err(|_| PortableSettingsError::Invalid)?;
        if probe.format != PORTABLE_SETTINGS_FORMAT
            || probe.schema_version > PORTABLE_SETTINGS_SCHEMA_VERSION
        {
            return Err(PortableSettingsError::Invalid);
        }
        let document = match probe.schema_version {
            PORTABLE_SETTINGS_SCHEMA_VERSION => {
                serde_json::from_slice(bytes).map_err(|_| PortableSettingsError::Invalid)?
            }
            PORTABLE_V6_SCHEMA_VERSION => {
                serde_json::from_slice::<PortableSettingsDocumentV7>(bytes)
                    .map_err(|_| PortableSettingsError::Invalid)?
                    .migrate_v6()
                    .ok_or(PortableSettingsError::Invalid)?
            }
            PORTABLE_V5_SCHEMA_VERSION => {
                serde_json::from_slice::<PortableSettingsDocumentV7>(bytes)
                    .map_err(|_| PortableSettingsError::Invalid)?
                    .migrate_v5()
                    .ok_or(PortableSettingsError::Invalid)?
            }
            4 => serde_json::from_slice::<PortableSettingsDocumentV4>(bytes)
                .map_err(|_| PortableSettingsError::Invalid)?
                .migrate(),
            3 => serde_json::from_slice::<PortableSettingsDocumentV3>(bytes)
                .map_err(|_| PortableSettingsError::Invalid)?
                .migrate(),
            2 => {
                let document = serde_json::from_slice::<PortableSettingsDocumentV2>(bytes)
                    .map_err(|_| PortableSettingsError::Invalid)?;
                if document.schema_version != 2 || document.format != PORTABLE_SETTINGS_FORMAT {
                    return Err(PortableSettingsError::Invalid);
                }
                document.migrate().migrate()
            }
            1 => serde_json::from_slice::<PortableSettingsDocumentV1>(bytes)
                .map_err(|_| PortableSettingsError::Invalid)?
                .migrate()
                .migrate()
                .migrate(),
            _ => return Err(PortableSettingsError::Invalid),
        };
        if !is_valid_portable_settings_document(&document) {
            return Err(PortableSettingsError::Invalid);
        }
        Ok(document)
    }

    #[cfg(test)]
    pub(crate) fn set_commit_failpoint_for_test(&mut self, failpoint: SettingsCommitFailpoint) {
        self.commit_failpoint = failpoint;
    }

    /// Validates one candidate without publishing it. The Connection
    /// Authority uses this before presenting/staging a native credential so an
    /// invalid non-secret draft cannot create a credential-store side effect.
    pub(crate) fn validate_mutation(
        &self,
        expected_document_revision: u64,
        mutation: &SettingsMutation,
    ) -> Result<(), SettingsApplyError> {
        if self.write_state == SettingsWriteState::CommitIndeterminate {
            return Err(SettingsApplyError::CommitIndeterminate(io::Error::other(
                "application settings writes remain frozen after an indeterminate commit",
            )));
        }
        let actual_document_revision = self.snapshot.document_revision;
        if expected_document_revision != actual_document_revision {
            return Err(SettingsApplyError::StaleDocumentRevision {
                expected: expected_document_revision,
                actual: actual_document_revision,
            });
        }
        let mut candidate = self.snapshot.clone().into_document();
        if !apply_settings_mutation(&mut candidate, mutation.clone())? {
            return Ok(());
        }
        candidate.document_revision = actual_document_revision
            .checked_add(1)
            .ok_or(SettingsApplyError::DocumentRevisionExhausted)?;
        if !is_valid_settings_document(&candidate) {
            return Err(SettingsApplyError::InvalidMutation);
        }
        let serialized =
            serde_json::to_vec(&candidate).map_err(|_| SettingsApplyError::InvalidMutation)?;
        if serialized.len() as u64 > MAX_SETTINGS_BYTES {
            return Err(SettingsApplyError::InvalidMutation);
        }
        Ok(())
    }

    /// Applies one semantic mutation against the exact current document
    /// revision and publishes it only after both mirrors are durably committed.
    pub fn apply(
        &mut self,
        expected_document_revision: u64,
        mutation: SettingsMutation,
    ) -> Result<MutationReceipt, SettingsApplyError> {
        if self.write_state == SettingsWriteState::CommitIndeterminate {
            return Err(SettingsApplyError::CommitIndeterminate(io::Error::other(
                "application settings writes remain frozen after an indeterminate commit",
            )));
        }
        let actual_document_revision = self.snapshot.document_revision;
        if expected_document_revision != actual_document_revision {
            return Err(SettingsApplyError::StaleDocumentRevision {
                expected: expected_document_revision,
                actual: actual_document_revision,
            });
        }

        let mut candidate = self.snapshot.clone().into_document();
        if !apply_settings_mutation(&mut candidate, mutation)? {
            return Ok(MutationReceipt {
                document_revision: actual_document_revision,
                changed: false,
            });
        }
        candidate.document_revision = actual_document_revision
            .checked_add(1)
            .ok_or(SettingsApplyError::DocumentRevisionExhausted)?;
        if !is_valid_settings_document(&candidate) {
            return Err(SettingsApplyError::InvalidMutation);
        }
        let serialized =
            serde_json::to_vec(&candidate).map_err(|_| SettingsApplyError::InvalidMutation)?;
        if serialized.len() as u64 > MAX_SETTINGS_BYTES {
            return Err(SettingsApplyError::InvalidMutation);
        }

        let commit_failpoint = {
            #[cfg(test)]
            {
                std::mem::replace(&mut self.commit_failpoint, SettingsCommitFailpoint::None)
            }
            #[cfg(not(test))]
            {
                SettingsCommitFailpoint::None
            }
        };
        match commit_settings_document(&self.app_config_directory, &serialized, commit_failpoint) {
            Ok(()) => {
                self.snapshot = SettingsSnapshot::from_document(candidate);
                Ok(MutationReceipt {
                    document_revision: self.snapshot.document_revision,
                    changed: true,
                })
            }
            Err(SettingsCommitError::BeforeCommit(error)) => Err(SettingsApplyError::Io(error)),
            Err(SettingsCommitError::AfterCommit(error)) => {
                self.write_state = SettingsWriteState::CommitIndeterminate;
                Err(SettingsApplyError::CommitIndeterminate(error))
            }
        }
    }
}

impl MutationReceipt {
    pub const fn document_revision(&self) -> u64 {
        self.document_revision
    }

    pub const fn changed(&self) -> bool {
        self.changed
    }
}

impl fmt::Display for SettingsApplyError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::StaleDocumentRevision { expected, actual } => write!(
                formatter,
                "stale application settings revision: expected {expected}, actual {actual}"
            ),
            Self::InvalidMutation => formatter.write_str("invalid application settings mutation"),
            Self::InvalidPreference(error) => write!(formatter, "{error}"),
            Self::DocumentRevisionExhausted => {
                formatter.write_str("application settings document revision is exhausted")
            }
            Self::Io(_) => formatter.write_str("application settings commit failed before commit"),
            Self::CommitIndeterminate(_) => {
                formatter.write_str("application settings commit is indeterminate")
            }
        }
    }
}

impl std::error::Error for SettingsApplyError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) | Self::CommitIndeterminate(error) => Some(error),
            Self::InvalidPreference(error) => Some(error),
            Self::StaleDocumentRevision { .. }
            | Self::InvalidMutation
            | Self::DocumentRevisionExhausted => None,
        }
    }
}

impl fmt::Display for SettingsRecoveryError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PrimaryChanged => {
                formatter.write_str("application settings primary changed during recovery")
            }
            Self::Io(_) => {
                formatter.write_str("application settings recovery failed before commit")
            }
            Self::CommitIndeterminate(_) => {
                formatter.write_str("application settings recovery commit is indeterminate")
            }
        }
    }
}

impl std::error::Error for SettingsRecoveryError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) | Self::CommitIndeterminate(error) => Some(error),
            Self::PrimaryChanged => None,
        }
    }
}

impl fmt::Display for PortableSettingsError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge => formatter.write_str("portable settings exceed the 8 MiB limit"),
            Self::Invalid => formatter.write_str("portable settings are invalid"),
        }
    }
}

impl std::error::Error for PortableSettingsError {}

impl UnsupportedSettings {
    pub const fn schema_version(&self) -> u64 {
        self.schema_version
    }
}

impl RecoverableSettings {
    pub fn snapshot(&self) -> &SettingsSnapshot {
        &self.snapshot
    }

    /// Explicitly restores the supported backup at its same committed revision.
    /// An unreadable primary is first moved to a random, non-authoritative
    /// quarantine child; no temporary file is ever considered a recovery source.
    pub fn recover(self) -> Result<NativeSettings, SettingsRecoveryError> {
        let Self {
            app_config_directory,
            lifetime_lock,
            snapshot,
            primary,
        } = self;
        if !recovery_primary_is_unchanged(&app_config_directory, &primary)
            .map_err(SettingsRecoveryError::Io)?
        {
            return Err(SettingsRecoveryError::PrimaryChanged);
        }
        if matches!(&primary, RecoveryPrimary::Unreadable(_)) {
            quarantine_unreadable_primary(&app_config_directory)
                .map_err(SettingsRecoveryError::Io)?;
            app_config_directory
                .sync_all()
                .map_err(SettingsRecoveryError::Io)?;
        }

        let document = snapshot.clone().into_document();
        if !is_valid_settings_document(&document) {
            return Err(SettingsRecoveryError::Io(io::Error::new(
                io::ErrorKind::InvalidData,
                "recovery snapshot failed application settings validation",
            )));
        }
        let serialized = serde_json::to_vec(&document).map_err(|error| {
            SettingsRecoveryError::Io(io::Error::new(io::ErrorKind::InvalidData, error))
        })?;
        if serialized.len() as u64 > MAX_SETTINGS_BYTES {
            return Err(SettingsRecoveryError::Io(io::Error::new(
                io::ErrorKind::InvalidData,
                "recovery snapshot exceeds the 8 MiB application settings limit",
            )));
        }

        match commit_settings_document(
            &app_config_directory,
            &serialized,
            SettingsCommitFailpoint::None,
        ) {
            Ok(()) => Ok(NativeSettings {
                app_config_directory,
                _lifetime_lock: lifetime_lock,
                snapshot,
                write_state: SettingsWriteState::Writable,
                #[cfg(test)]
                commit_failpoint: SettingsCommitFailpoint::None,
            }),
            Err(SettingsCommitError::BeforeCommit(error)) => Err(SettingsRecoveryError::Io(error)),
            Err(SettingsCommitError::AfterCommit(error)) => {
                Err(SettingsRecoveryError::CommitIndeterminate(error))
            }
        }
    }
}

fn recovery_primary_is_unchanged(
    app_config_directory: &File,
    primary: &RecoveryPrimary,
) -> io::Result<bool> {
    let current = match rustix::fs::statat(
        app_config_directory,
        PRIMARY_FILE_NAME,
        AtFlags::SYMLINK_NOFOLLOW,
    ) {
        Ok(current) => Some(current),
        Err(error) if error == rustix::io::Errno::NOENT => None,
        Err(error) => return Err(io::Error::from(error)),
    };
    match (primary, current) {
        (RecoveryPrimary::Missing, None) => Ok(true),
        (RecoveryPrimary::Unreadable(opened), Some(current)) => {
            let opened = rustix::fs::fstat(opened).map_err(io::Error::from)?;
            Ok(opened.st_dev == current.st_dev
                && opened.st_ino == current.st_ino
                && FileType::from_raw_mode(current.st_mode).is_file())
        }
        (RecoveryPrimary::Missing, Some(_)) | (RecoveryPrimary::Unreadable(_), None) => Ok(false),
    }
}

fn quarantine_unreadable_primary(app_config_directory: &File) -> io::Result<()> {
    const MAX_NAME_ATTEMPTS: usize = 16;

    for _ in 0..MAX_NAME_ATTEMPTS {
        let quarantine_name = format!("{UNREADABLE_FILE_PREFIX}{}.json", random_file_identity()?);
        match rustix::fs::renameat_with(
            app_config_directory,
            PRIMARY_FILE_NAME,
            app_config_directory,
            quarantine_name.as_str(),
            RenameFlags::NOREPLACE,
        ) {
            Ok(()) => return Ok(()),
            Err(error) if error == rustix::io::Errno::EXIST => continue,
            Err(error) => return Err(io::Error::from(error)),
        }
    }

    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "could not allocate an unreadable application settings quarantine name",
    ))
}

fn apply_settings_mutation(
    document: &mut SettingsDocumentV8,
    mutation: SettingsMutation,
) -> Result<bool, SettingsApplyError> {
    match mutation {
        SettingsMutation::CreateConnection { connection } => {
            // Trust is established only by SetSftpHostKeyTrust or
            // SetFtpsCertificateTrust, never with a record.
            if connection.host_key_trust.is_some()
                || connection.certificate_trust.is_some()
                || document
                    .connections
                    .iter()
                    .any(|current| current.connection_id == connection.connection_id)
            {
                return Err(SettingsApplyError::InvalidMutation);
            }
            document.connections.push(connection);
            Ok(true)
        }
        SettingsMutation::UpdateConnectionPresentation {
            connection_id,
            display_name,
            presentation_order,
        } => {
            if !is_valid_registry_id(&connection_id) || !is_valid_display_name(&display_name) {
                return Err(SettingsApplyError::InvalidMutation);
            }
            let Some(connection) = document
                .connections
                .iter_mut()
                .find(|connection| connection.connection_id == connection_id)
            else {
                return Err(SettingsApplyError::InvalidMutation);
            };
            if connection.display_name == display_name
                && connection.presentation_order == presentation_order
            {
                return Ok(false);
            }
            connection.display_name = display_name;
            connection.presentation_order = presentation_order;
            Ok(true)
        }
        SettingsMutation::ReplaceConnectionAccess {
            connection_id,
            expected_connection_revision,
            connection_revision,
            access,
            credential_binding,
        } => {
            if !is_valid_registry_id(&connection_id)
                || !is_valid_registry_id(&expected_connection_revision)
                || !is_valid_registry_id(&connection_revision)
                || !is_valid_registry_id(&credential_binding.binding_id)
                || !is_valid_connection_access(&access, &credential_binding.source)
            {
                return Err(SettingsApplyError::InvalidMutation);
            }
            let Some(connection) = document
                .connections
                .iter_mut()
                .find(|connection| connection.connection_id == connection_id)
            else {
                return Err(SettingsApplyError::InvalidMutation);
            };
            if connection.connection_revision != expected_connection_revision {
                return Err(SettingsApplyError::InvalidMutation);
            }
            if !connection.access.same_protocol(&access) {
                return Err(SettingsApplyError::InvalidMutation);
            }
            let access_is_unchanged =
                connection.access == access && connection.credential_binding == credential_binding;
            if access_is_unchanged {
                return Ok(false);
            }
            if connection.connection_revision == connection_revision
                || (connection.credential_binding.source != credential_binding.source
                    && connection.credential_binding.binding_id == credential_binding.binding_id)
            {
                return Err(SettingsApplyError::InvalidMutation);
            }
            if connection.credential_binding.source == (CredentialSource::VaultStatic {})
                && connection.credential_binding.binding_id != credential_binding.binding_id
            {
                document
                    .credential_cleanup_tombstones
                    .push(CredentialCleanupTombstoneV4 {
                        connection_id: connection_id.clone(),
                        vault_binding_id: connection.credential_binding.binding_id.clone(),
                    });
            }
            // A host key belongs to one endpoint: another host or port starts
            // untrusted. The same endpoint keeps its confirmed key and epoch.
            if let (ConnectionAccessV1::Sftp(next), Some(trust)) =
                (&access, connection.host_key_trust.as_ref())
                && !next.same_endpoint(trust.host(), trust.port())
            {
                connection.host_key_trust = None;
            }
            // A certificate pin belongs to one endpoint in the same way.
            if let (ConnectionAccessV1::Ftps(next), Some(trust)) =
                (&access, connection.certificate_trust.as_deref())
                && !next.same_endpoint(trust.host(), trust.port())
            {
                connection.certificate_trust = None;
            }
            connection.connection_revision = connection_revision;
            connection.access = access;
            connection.credential_binding = credential_binding;
            Ok(true)
        }
        SettingsMutation::SetSftpHostKeyTrust {
            connection_id,
            expected_connection_revision,
            expected_trust_epoch,
            trust,
        } => {
            let Some(connection) = document
                .connections
                .iter_mut()
                .find(|connection| connection.connection_id == connection_id)
            else {
                return Err(SettingsApplyError::InvalidMutation);
            };
            let current_epoch = connection
                .host_key_trust
                .as_ref()
                .map_or(0, SftpHostKeyTrustV1::trust_epoch);
            let Some(access) = connection.access.sftp() else {
                return Err(SettingsApplyError::InvalidMutation);
            };
            if connection.connection_revision != expected_connection_revision
                || current_epoch != expected_trust_epoch
                || expected_trust_epoch.checked_add(1) != Some(trust.trust_epoch())
                || !access.same_endpoint(trust.host(), trust.port())
            {
                return Err(SettingsApplyError::InvalidMutation);
            }
            connection.host_key_trust = Some(trust);
            Ok(true)
        }
        SettingsMutation::SetFtpsCertificateTrust {
            connection_id,
            expected_connection_revision,
            expected_trust_epoch,
            trust,
        } => {
            let Some(connection) = document
                .connections
                .iter_mut()
                .find(|connection| connection.connection_id == connection_id)
            else {
                return Err(SettingsApplyError::InvalidMutation);
            };
            let current_epoch = connection
                .certificate_trust
                .as_deref()
                .map_or(0, FtpsCertificateTrustV1::trust_epoch);
            let Some(access) = connection.access.ftps() else {
                return Err(SettingsApplyError::InvalidMutation);
            };
            if connection.connection_revision != expected_connection_revision
                || current_epoch != expected_trust_epoch
                || expected_trust_epoch.checked_add(1) != Some(trust.trust_epoch())
                || !access.same_endpoint(trust.host(), trust.port())
            {
                return Err(SettingsApplyError::InvalidMutation);
            }
            connection.certificate_trust = Some(Box::new(trust));
            Ok(true)
        }
        SettingsMutation::DeleteConnection {
            connection_id,
            expected_connection_revision,
        } => {
            if !is_valid_registry_id(&connection_id)
                || !is_valid_registry_id(&expected_connection_revision)
            {
                return Err(SettingsApplyError::InvalidMutation);
            }
            let Some(connection_index) = document
                .connections
                .iter()
                .position(|connection| connection.connection_id == connection_id)
            else {
                if document
                    .connection_deletion_tombstones
                    .iter()
                    .any(|tombstone| tombstone.connection_id == connection_id)
                {
                    return Ok(false);
                }
                return Err(SettingsApplyError::InvalidMutation);
            };
            if document.connections[connection_index].connection_revision
                != expected_connection_revision
            {
                return Err(SettingsApplyError::InvalidMutation);
            }
            let connection = document.connections.remove(connection_index);
            document
                .mounted_roots
                .retain(|mounted_root| mounted_root.connection_id != connection_id);
            document
                .connection_deletion_tombstones
                .push(ConnectionDeletionTombstoneV1 {
                    connection_id: connection_id.clone(),
                });
            if connection.credential_binding.source == (CredentialSource::VaultStatic {}) {
                document
                    .credential_cleanup_tombstones
                    .push(CredentialCleanupTombstoneV4 {
                        connection_id,
                        vault_binding_id: connection.credential_binding.binding_id,
                    });
            }
            Ok(true)
        }
        SettingsMutation::CreateMountedRoot { mounted_root } => {
            if document
                .mounted_roots
                .iter()
                .any(|current| current.mount_id == mounted_root.mount_id)
            {
                return Err(SettingsApplyError::InvalidMutation);
            }
            document.mounted_roots.push(mounted_root);
            Ok(true)
        }
        SettingsMutation::UpdateMountedRoot {
            mount_id,
            display_name,
            root,
        } => {
            if !is_valid_registry_id(&mount_id) || !is_valid_display_name(&display_name) {
                return Err(SettingsApplyError::InvalidMutation);
            }
            let Some(index) = document
                .mounted_roots
                .iter()
                .position(|item| item.mount_id == mount_id)
            else {
                return Err(SettingsApplyError::InvalidMutation);
            };
            let Some(connection) = document.connections.iter().find(|connection| {
                connection.connection_id == document.mounted_roots[index].connection_id
            }) else {
                return Err(SettingsApplyError::InvalidMutation);
            };
            if !is_valid_mounted_scope(&root, &connection.access) {
                return Err(SettingsApplyError::InvalidMutation);
            }
            let mounted = &mut document.mounted_roots[index];
            if mounted.display_name == display_name && mounted.root == root {
                return Ok(false);
            }
            mounted.display_name = display_name;
            mounted.root = root;
            Ok(true)
        }
        SettingsMutation::ForgetMountedRoot { mount_id } => {
            if !is_valid_registry_id(&mount_id) {
                return Err(SettingsApplyError::InvalidMutation);
            }
            let retained = document.mounted_roots.len();
            document
                .mounted_roots
                .retain(|mounted_root| mounted_root.mount_id != mount_id);
            Ok(document.mounted_roots.len() != retained)
        }
        SettingsMutation::ReplaceDesiredConfiguration {
            connections,
            mounted_roots,
            preferences,
        } => {
            let PortablePreferenceSections {
                appearance,
                query_engine,
                open_budget,
                evidence,
                worker_jobs,
                plugin_defaults,
            } = *preferences;
            let changed = !document.connections.is_empty()
                || !document.mounted_roots.is_empty()
                || !connections.is_empty()
                || !mounted_roots.is_empty()
                || document
                    .appearance
                    .as_ref()
                    .unwrap_or(&AppearanceSection::default())
                    != &appearance
                || document
                    .query_engine
                    .as_ref()
                    .unwrap_or(&QueryEngineSection::default())
                    != &query_engine
                || document
                    .open_budget
                    .as_ref()
                    .unwrap_or(&OpenBudgetSection::default())
                    != &open_budget
                || document.evidence.unwrap_or_default() != evidence
                || document
                    .worker_jobs
                    .as_ref()
                    .unwrap_or(&WorkerJobsSection::default())
                    != &worker_jobs
                || document
                    .plugin_defaults
                    .as_ref()
                    .unwrap_or(&PluginDefaultsSection::default())
                    != &plugin_defaults;
            if !changed {
                return Ok(false);
            }
            // Desired configuration is portable: it never carries local trust.
            if connections.iter().any(|connection| {
                connection.host_key_trust.is_some() || connection.certificate_trust.is_some()
            }) {
                return Err(SettingsApplyError::InvalidMutation);
            }
            for connection in &document.connections {
                document
                    .connection_deletion_tombstones
                    .push(ConnectionDeletionTombstoneV1 {
                        connection_id: connection.connection_id.clone(),
                    });
                if connection.credential_binding.source == (CredentialSource::VaultStatic {}) {
                    document
                        .credential_cleanup_tombstones
                        .push(CredentialCleanupTombstoneV4 {
                            connection_id: connection.connection_id.clone(),
                            vault_binding_id: connection.credential_binding.binding_id.clone(),
                        });
                }
            }
            document.connections = connections;
            document.mounted_roots = mounted_roots;
            document.appearance = Some(appearance);
            document.query_engine = Some(query_engine);
            document.open_budget = Some(open_budget);
            document.evidence = Some(evidence);
            document.worker_jobs = Some(worker_jobs);
            document.plugin_defaults = Some(plugin_defaults);
            prune_empty_preference_sections(document);
            Ok(true)
        }
        SettingsMutation::CompleteConnectionDeletion { connection_id } => {
            if !is_valid_registry_id(&connection_id) {
                return Err(SettingsApplyError::InvalidMutation);
            }
            if document
                .credential_cleanup_tombstones
                .iter()
                .any(|tombstone| tombstone.connection_id == connection_id)
            {
                return Err(SettingsApplyError::InvalidMutation);
            }
            let retained = document.connection_deletion_tombstones.len();
            document
                .connection_deletion_tombstones
                .retain(|tombstone| tombstone.connection_id != connection_id);
            Ok(document.connection_deletion_tombstones.len() != retained)
        }
        SettingsMutation::CompleteCredentialCleanup {
            connection_id,
            vault_binding_id,
        } => {
            if !is_valid_registry_id(&connection_id) || !is_valid_registry_id(&vault_binding_id) {
                return Err(SettingsApplyError::InvalidMutation);
            }
            let Some(cleanup_index) =
                document
                    .credential_cleanup_tombstones
                    .iter()
                    .position(|tombstone| {
                        tombstone.connection_id == connection_id
                            && tombstone.vault_binding_id == vault_binding_id
                    })
            else {
                return Ok(false);
            };
            document.credential_cleanup_tombstones.remove(cleanup_index);
            let connection_is_deleted = document
                .connection_deletion_tombstones
                .iter()
                .any(|tombstone| tombstone.connection_id == connection_id);
            let cleanup_remains = document
                .credential_cleanup_tombstones
                .iter()
                .any(|tombstone| tombstone.connection_id == connection_id);
            if connection_is_deleted && !cleanup_remains {
                document
                    .connection_deletion_tombstones
                    .retain(|tombstone| tombstone.connection_id != connection_id);
            }
            Ok(true)
        }
        SettingsMutation::SetAppearanceMode { mode } => {
            let mut section = document.appearance.clone().unwrap_or_default();
            let changed = section.set_mode(mode);
            document.appearance = Some(section);
            prune_empty_preference_sections(document);
            Ok(changed)
        }
        SettingsMutation::SetCodeTheme { theme } => {
            let mut section = document.appearance.clone().unwrap_or_default();
            let changed = section.set_code_theme(theme);
            document.appearance = Some(section);
            prune_empty_preference_sections(document);
            Ok(changed)
        }
        SettingsMutation::SetHighRefreshRate { value } => {
            let mut section = document.appearance.clone().unwrap_or_default();
            let changed = section.set_high_refresh_rate(value);
            document.appearance = Some(section);
            prune_empty_preference_sections(document);
            Ok(changed)
        }
        SettingsMutation::SetQueryEngineSetting { setting } => {
            let mut section = document.query_engine.clone().unwrap_or_default();
            let changed = section.set(setting);
            section
                .validate()
                .map_err(SettingsApplyError::InvalidPreference)?;
            document.query_engine = Some(section);
            prune_empty_preference_sections(document);
            Ok(changed)
        }
        SettingsMutation::SetOpenBudgetSetting { setting } => {
            let mut section = document.open_budget.clone().unwrap_or_default();
            let changed = section.set(setting);
            section
                .validate()
                .map_err(SettingsApplyError::InvalidPreference)?;
            document.open_budget = Some(section);
            prune_empty_preference_sections(document);
            Ok(changed)
        }
        SettingsMutation::SetEvidenceSetting { setting } => {
            // No `.clone()` here, unlike the arms above: this section is one
            // `Option<u32>` and so derives `Copy`.
            let mut section = document.evidence.unwrap_or_default();
            let changed = section.set(setting);
            section
                .validate()
                .map_err(SettingsApplyError::InvalidPreference)?;
            document.evidence = Some(section);
            prune_empty_preference_sections(document);
            Ok(changed)
        }
        SettingsMutation::SetWorkerJobSetting { setting } => {
            let mut section = document.worker_jobs.clone().unwrap_or_default();
            let changed = section.set(setting);
            section
                .validate_assignment(setting)
                .map_err(SettingsApplyError::InvalidPreference)?;
            document.worker_jobs = Some(section);
            prune_empty_preference_sections(document);
            Ok(changed)
        }
        SettingsMutation::SetPluginDefault {
            format_id,
            plugin_id,
            plugins,
        } => {
            let mut section = document.plugin_defaults.clone().unwrap_or_default();
            let changed = section.set(&format_id, plugin_id, &plugins);
            section
                .validate()
                .map_err(SettingsApplyError::InvalidPreference)?;
            document.plugin_defaults = Some(section);
            prune_empty_preference_sections(document);
            Ok(changed)
        }
        SettingsMutation::ResetSettingsDomain { domain } => {
            let changed = match domain {
                SettingsDomain::Appearance => document.appearance.take().is_some(),
                SettingsDomain::QueryEngine => document.query_engine.take().is_some(),
                SettingsDomain::OpenBudget => {
                    let open_budget = document.open_budget.take().is_some();
                    let worker_jobs = document.worker_jobs.take().is_some();
                    open_budget || worker_jobs
                }
                SettingsDomain::Evidence => document.evidence.take().is_some(),
                SettingsDomain::PluginDefaults => document.plugin_defaults.take().is_some(),
            };
            Ok(changed)
        }
    }
}

enum SettingsCommitError {
    BeforeCommit(io::Error),
    AfterCommit(io::Error),
}

/// A fully written, synchronized same-directory candidate that replaces one
/// fixed child by rename, or unlinks itself when dropped unused. The Workbench
/// State document (`workbench_state`) commits through the same discipline.
pub(crate) struct SettingsCandidate<'a> {
    directory: &'a File,
    name: String,
    file: File,
    unlink_on_drop: bool,
}

impl SettingsCandidate<'_> {
    pub(crate) fn replace(mut self, target_name: &str) -> io::Result<()> {
        rustix::fs::renameat(
            self.directory,
            self.name.as_str(),
            self.directory,
            target_name,
        )
        .map_err(io::Error::from)?;
        self.unlink_on_drop = false;
        Ok(())
    }
}

impl Drop for SettingsCandidate<'_> {
    fn drop(&mut self) {
        if self.unlink_on_drop {
            let _ = rustix::fs::unlinkat(self.directory, self.name.as_str(), AtFlags::empty());
        }
    }
}

fn commit_settings_document(
    app_config_directory: &File,
    serialized: &[u8],
    failpoint: SettingsCommitFailpoint,
) -> Result<(), SettingsCommitError> {
    let backup_candidate =
        write_settings_candidate(app_config_directory, BACKUP_FILE_NAME, serialized)
            .map_err(SettingsCommitError::BeforeCommit)?;
    let primary_candidate =
        write_settings_candidate(app_config_directory, PRIMARY_FILE_NAME, serialized)
            .map_err(SettingsCommitError::BeforeCommit)?;

    backup_candidate
        .replace(BACKUP_FILE_NAME)
        .map_err(SettingsCommitError::BeforeCommit)?;
    app_config_directory
        .sync_all()
        .map_err(SettingsCommitError::BeforeCommit)?;
    #[cfg(test)]
    if failpoint == SettingsCommitFailpoint::AfterBackupSync {
        return Err(SettingsCommitError::BeforeCommit(io::Error::other(
            "injected failure after backup synchronization",
        )));
    }
    primary_candidate
        .replace(PRIMARY_FILE_NAME)
        .map_err(SettingsCommitError::BeforeCommit)?;
    #[cfg(test)]
    if failpoint == SettingsCommitFailpoint::AfterPrimaryReplace {
        return Err(SettingsCommitError::AfterCommit(io::Error::other(
            "injected failure after primary replacement",
        )));
    }
    let _ = failpoint;
    app_config_directory
        .sync_all()
        .map_err(SettingsCommitError::AfterCommit)?;
    Ok(())
}

pub(crate) fn write_settings_candidate<'a>(
    app_config_directory: &'a File,
    target_name: &str,
    serialized: &[u8],
) -> io::Result<SettingsCandidate<'a>> {
    const MAX_NAME_ATTEMPTS: usize = 16;

    for _ in 0..MAX_NAME_ATTEMPTS {
        let candidate_name = format!(".{target_name}.tmp.{}", random_file_identity()?);
        let file = match rustix::fs::openat(
            app_config_directory,
            candidate_name.as_str(),
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
        ) {
            Ok(file) => File::from(file),
            Err(error) if error == rustix::io::Errno::EXIST => continue,
            Err(error) => return Err(io::Error::from(error)),
        };
        let mut candidate = SettingsCandidate {
            directory: app_config_directory,
            name: candidate_name,
            file,
            unlink_on_drop: true,
        };
        rustix::fs::fchmod(&candidate.file, Mode::RUSR | Mode::WUSR).map_err(io::Error::from)?;
        candidate.file.write_all(serialized)?;
        candidate.file.sync_all()?;
        return Ok(candidate);
    }

    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "could not allocate an application settings candidate name",
    ))
}

fn random_file_identity() -> io::Result<String> {
    let mut random = [0u8; 16];
    getrandom::fill(&mut random).map_err(|error| io::Error::other(error.to_string()))?;
    Ok(format!("{:032x}", u128::from_be_bytes(random)))
}

pub(crate) fn open_app_config_directory(app_config_directory: &Path) -> io::Result<File> {
    let mut builder = DirBuilder::new();
    builder.mode(0o700);
    match builder.create(app_config_directory) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error),
    }

    let directory = File::from(
        rustix::fs::open(
            app_config_directory,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(io::Error::from)?,
    );
    rustix::fs::fchmod(&directory, Mode::RWXU).map_err(io::Error::from)?;
    Ok(directory)
}

fn open_optional_settings_mirror(
    app_config_directory: &File,
    name: &str,
) -> io::Result<Option<File>> {
    let mirror = open_optional_settings_mirror_readonly(app_config_directory, name)?;
    if let Some(ref mirror) = mirror {
        rustix::fs::fchmod(mirror, Mode::RUSR | Mode::WUSR).map_err(io::Error::from)?;
    }
    Ok(mirror)
}

fn open_optional_settings_mirror_readonly(
    app_config_directory: &File,
    name: &str,
) -> io::Result<Option<File>> {
    let mirror = match rustix::fs::openat(
        app_config_directory,
        name,
        OFlags::RDONLY | OFlags::NONBLOCK | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    ) {
        Ok(file) => File::from(file),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) if error == rustix::io::Errno::LOOP => {
            return Err(invalid_settings_child(name));
        }
        Err(error) => return Err(io::Error::from(error)),
    };
    let metadata = rustix::fs::fstat(&mirror).map_err(io::Error::from)?;
    if !FileType::from_raw_mode(metadata.st_mode).is_file() {
        return Err(invalid_settings_child(name));
    }
    let size = u64::try_from(metadata.st_size).map_err(|_| invalid_settings_child(name))?;
    if size > MAX_SETTINGS_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("application settings child {name} exceeds the 8 MiB limit"),
        ));
    }
    Ok(Some(mirror))
}

fn classify_settings_mirror(mirror: &mut File) -> io::Result<SettingsMirrorClassification> {
    let bytes = read_settings_mirror(mirror)?;
    let Ok(probe) = serde_json::from_slice::<SettingsDocumentProbe>(&bytes) else {
        return Ok(SettingsMirrorClassification::Damaged);
    };
    if probe.format != SETTINGS_FORMAT {
        return Ok(SettingsMirrorClassification::Damaged);
    }
    if probe.schema_version > CURRENT_SCHEMA_VERSION {
        return Ok(SettingsMirrorClassification::Future(probe.schema_version));
    }
    let document = match probe.schema_version {
        CURRENT_SCHEMA_VERSION => {
            let Ok(document) = serde_json::from_slice::<SettingsDocumentV8>(&bytes) else {
                return Ok(SettingsMirrorClassification::Damaged);
            };
            document
        }
        V7_SCHEMA_VERSION => {
            let Some(document) = serde_json::from_slice::<SettingsDocumentV8>(&bytes)
                .ok()
                .and_then(SettingsDocumentV8::migrate_v7)
            else {
                return Ok(SettingsMirrorClassification::Damaged);
            };
            document
        }
        V6_SCHEMA_VERSION => {
            let Some(document) = serde_json::from_slice::<SettingsDocumentV8>(&bytes)
                .ok()
                .and_then(SettingsDocumentV8::migrate_v6)
            else {
                return Ok(SettingsMirrorClassification::Damaged);
            };
            document
        }
        V5_SCHEMA_VERSION => {
            let Ok(document) = serde_json::from_slice::<SettingsDocumentV5>(&bytes) else {
                return Ok(SettingsMirrorClassification::Damaged);
            };
            document.migrate()
        }
        V4_SCHEMA_VERSION => {
            let migrated = if let Ok(document) =
                serde_json::from_slice::<SettingsDocumentV4>(&bytes)
            {
                Some(document.migrate())
            } else if let Ok(document) = serde_json::from_slice::<SettingsDocumentV4Legacy>(&bytes)
            {
                document.migrate()?
            } else {
                None
            };
            let Some(document) = migrated else {
                return Ok(SettingsMirrorClassification::Damaged);
            };
            document
        }
        V3_SCHEMA_VERSION => {
            let Ok(document) = serde_json::from_slice::<SettingsDocumentV3>(&bytes) else {
                return Ok(SettingsMirrorClassification::Damaged);
            };
            let Some(document) = document.migrate()? else {
                return Ok(SettingsMirrorClassification::Damaged);
            };
            document
        }
        V2_SCHEMA_VERSION => {
            let Ok(document) = serde_json::from_slice::<SettingsDocumentV2>(&bytes) else {
                return Ok(SettingsMirrorClassification::Damaged);
            };
            if document.schema_version != V2_SCHEMA_VERSION {
                return Ok(SettingsMirrorClassification::Damaged);
            }
            let Some(document) = document.migrate().migrate()? else {
                return Ok(SettingsMirrorClassification::Damaged);
            };
            document
        }
        LEGACY_SCHEMA_VERSION => {
            let Ok(document) = serde_json::from_slice::<SettingsDocumentV1>(&bytes) else {
                return Ok(SettingsMirrorClassification::Damaged);
            };
            if document.schema_version != LEGACY_SCHEMA_VERSION {
                return Ok(SettingsMirrorClassification::Damaged);
            }
            let Some(document) = document.migrate().migrate().migrate()? else {
                return Ok(SettingsMirrorClassification::Damaged);
            };
            document
        }
        _ => return Ok(SettingsMirrorClassification::Damaged),
    };
    if document.format != SETTINGS_FORMAT || document.schema_version != CURRENT_SCHEMA_VERSION {
        return Ok(SettingsMirrorClassification::Damaged);
    }
    if !is_valid_settings_document(&document) {
        return Ok(SettingsMirrorClassification::Damaged);
    }
    Ok(SettingsMirrorClassification::Ready(Box::new(
        SettingsSnapshot::from_document(document),
    )))
}

fn is_valid_settings_document(document: &SettingsDocumentV8) -> bool {
    if !are_valid_preference_sections(document) {
        return false;
    }
    if document.connections.len() > MAX_CONNECTIONS
        || document.mounted_roots.len() > MAX_MOUNTED_ROOTS
        || document
            .connection_deletion_tombstones
            .len()
            .saturating_add(document.credential_cleanup_tombstones.len())
            > MAX_COMBINED_TOMBSTONES
    {
        return false;
    }

    let mut connections = HashMap::new();
    let mut revisions = HashSet::new();
    let mut current_bindings = HashSet::new();
    for connection in &document.connections {
        if !is_valid_registry_id(&connection.connection_id)
            || !is_valid_display_name(&connection.display_name)
            || !is_valid_sftp_connection_name(&connection.access, &connection.display_name)
            || !is_valid_ftps_connection_name(&connection.access, &connection.display_name)
            || !is_valid_registry_id(&connection.connection_revision)
            || !revisions.insert(connection.connection_revision.as_str())
            || !is_valid_registry_id(&connection.credential_binding.binding_id)
            || !current_bindings.insert(connection.credential_binding.binding_id.as_str())
            || !is_valid_connection_access(
                &connection.access,
                &connection.credential_binding.source,
            )
            || !is_valid_host_key_trust(&connection.access, connection.host_key_trust.as_ref())
            || !is_valid_certificate_trust(
                &connection.access,
                connection.certificate_trust.as_deref(),
            )
            || connections
                .insert(connection.connection_id.as_str(), &connection.access)
                .is_some()
        {
            return false;
        }
        let _ = connection.presentation_order;
    }

    let mut deleted_connections = HashSet::new();
    for tombstone in &document.connection_deletion_tombstones {
        if !is_valid_registry_id(&tombstone.connection_id)
            || connections.contains_key(tombstone.connection_id.as_str())
            || !deleted_connections.insert(tombstone.connection_id.as_str())
        {
            return false;
        }
    }

    let mut mounts = HashSet::new();
    let mut mount_counts = HashMap::new();
    for mounted_root in &document.mounted_roots {
        let Some(access) = connections.get(mounted_root.connection_id.as_str()) else {
            return false;
        };
        let mount_count = mount_counts
            .entry(mounted_root.connection_id.as_str())
            .or_insert(0usize);
        *mount_count += 1;
        if *mount_count > MAX_MOUNTS_PER_CONNECTION
            || !is_valid_registry_id(&mounted_root.mount_id)
            || !mounts.insert(mounted_root.mount_id.as_str())
            || !is_valid_display_name(&mounted_root.display_name)
            || !is_valid_mounted_scope(&mounted_root.root, access)
        {
            return false;
        }
    }

    let mut cleanup_bindings = HashSet::new();
    for tombstone in &document.credential_cleanup_tombstones {
        if !is_valid_registry_id(&tombstone.connection_id)
            || !is_valid_registry_id(&tombstone.vault_binding_id)
            || (!connections.contains_key(tombstone.connection_id.as_str())
                && !deleted_connections.contains(tombstone.connection_id.as_str()))
            || current_bindings.contains(tombstone.vault_binding_id.as_str())
            || !cleanup_bindings.insert(tombstone.vault_binding_id.as_str())
        {
            return false;
        }
    }

    true
}

/// Rejects any preference section whose stored fields fall outside the
/// registered schema. Absent sections are always valid.
fn are_valid_preference_sections(document: &SettingsDocumentV8) -> bool {
    if let Some(query_engine) = &document.query_engine
        && query_engine.validate().is_err()
    {
        return false;
    }
    if let Some(evidence) = &document.evidence
        && evidence.validate().is_err()
    {
        return false;
    }
    if let Some(open_budget) = &document.open_budget
        && open_budget.validate().is_err()
    {
        return false;
    }
    if let Some(worker_jobs) = &document.worker_jobs
        && worker_jobs.validate().is_err()
    {
        return false;
    }
    document
        .plugin_defaults
        .as_ref()
        .is_none_or(|section| section.validate().is_ok())
}

/// Drops a section that carries no field, so an emptied section never persists
/// as a redundant empty object.
fn prune_empty_preference_sections(document: &mut SettingsDocumentV8) {
    if document
        .appearance
        .as_ref()
        .is_some_and(AppearanceSection::is_default)
    {
        document.appearance = None;
    }
    if document
        .query_engine
        .as_ref()
        .is_some_and(QueryEngineSection::is_default)
    {
        document.query_engine = None;
    }
    if document
        .open_budget
        .as_ref()
        .is_some_and(OpenBudgetSection::is_default)
    {
        document.open_budget = None;
    }
    if document
        .evidence
        .as_ref()
        .is_some_and(EvidenceSection::is_default)
    {
        document.evidence = None;
    }
    if document
        .worker_jobs
        .as_ref()
        .is_some_and(WorkerJobsSection::is_default)
    {
        document.worker_jobs = None;
    }
    if document
        .plugin_defaults
        .as_ref()
        .is_some_and(PluginDefaultsSection::is_default)
    {
        document.plugin_defaults = None;
    }
}

fn is_valid_portable_settings_document(document: &PortableSettingsDocumentV7) -> bool {
    if document
        .plugin_defaults
        .as_ref()
        .is_some_and(|section| section.validate().is_err())
    {
        return false;
    }
    if document.format != PORTABLE_SETTINGS_FORMAT
        || document.schema_version != PORTABLE_SETTINGS_SCHEMA_VERSION
        || document.connections.len() > MAX_CONNECTIONS
    {
        return false;
    }
    if document
        .query_engine
        .as_ref()
        .is_some_and(|section| section.validate().is_err())
        || document
            .open_budget
            .as_ref()
            .is_some_and(|section| section.validate().is_err())
        || document
            .evidence
            .as_ref()
            .is_some_and(|section| section.validate().is_err())
        || document
            .worker_jobs
            .as_ref()
            .is_some_and(|section| section.validate().is_err())
    {
        return false;
    }
    let mut total_mounted_roots = 0usize;
    for connection in &document.connections {
        if !is_valid_display_name(&connection.display_name)
            || !is_valid_sftp_connection_name(&connection.access, &connection.display_name)
            || !is_valid_ftps_connection_name(&connection.access, &connection.display_name)
            || !match &connection.access {
                ConnectionAccessV1::S3(config) => {
                    is_valid_endpoint(&config.endpoint, config.transport)
                }
                ConnectionAccessV1::Hdfs(_)
                | ConnectionAccessV1::Sftp(_)
                | ConnectionAccessV1::Ftps(_) => true,
            }
            || connection.mounted_roots.len() > MAX_MOUNTS_PER_CONNECTION
        {
            return false;
        }
        total_mounted_roots = match total_mounted_roots.checked_add(connection.mounted_roots.len())
        {
            Some(total) if total <= MAX_MOUNTED_ROOTS => total,
            _ => return false,
        };
        for mounted_root in &connection.mounted_roots {
            if !is_valid_display_name(&mounted_root.display_name)
                || !is_valid_mounted_scope(&mounted_root.root, &connection.access)
            {
                return false;
            }
        }
    }
    true
}

fn is_valid_display_name(name: &str) -> bool {
    is_valid_bounded_text(name, MAX_DISPLAY_NAME_BYTES)
}

/// An SFTP Connection's name is shown in native sheets beside native facts:
/// no line, paragraph, bidi or other format/control character (WP10b
/// review). A local document or portable file carrying one is refused.
fn is_valid_sftp_connection_name(access: &ConnectionAccessV1, name: &str) -> bool {
    access.sftp().is_none() || crate::sftp_settings::valid_sftp_display_name(name)
}

/// An FTPS Connection's name is shown in native sheets beside native facts,
/// under the same rule as SFTP (WP11b). A document carrying one is refused.
fn is_valid_ftps_connection_name(access: &ConnectionAccessV1, name: &str) -> bool {
    access.ftps().is_none() || crate::ftps_settings::valid_ftps_display_name(name)
}

fn is_valid_profile_name(name: &str) -> bool {
    is_valid_bounded_text(name, MAX_PROFILE_NAME_BYTES)
}

fn is_valid_bounded_text(value: &str, max_bytes: usize) -> bool {
    !value.is_empty()
        && value.len() <= max_bytes
        && value.trim() == value
        && !value.chars().any(is_forbidden_control)
}

pub(crate) fn is_valid_region(region: &str) -> bool {
    !region.is_empty()
        && region.len() <= MAX_REGION_BYTES
        && region
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

fn is_valid_endpoint(endpoint: &ConnectionEndpoint, transport: TransportSecurity) -> bool {
    match endpoint {
        ConnectionEndpoint::AwsRegional { region } => is_valid_region(region),
        ConnectionEndpoint::Custom {
            base_url,
            signing_region,
            default_bucket_region,
        } => {
            is_valid_custom_endpoint(base_url, transport)
                && is_valid_region(signing_region)
                && is_valid_region(default_bucket_region)
        }
    }
}

fn is_valid_custom_endpoint(base_url: &str, transport: TransportSecurity) -> bool {
    if base_url.is_empty()
        || base_url.len() > MAX_ENDPOINT_BYTES
        || base_url.trim() != base_url
        || base_url.chars().any(is_forbidden_control)
    {
        return false;
    }
    let Ok(url) = Url::parse(base_url) else {
        return false;
    };
    let scheme_matches = matches!(
        (transport, url.scheme()),
        (TransportSecurity::HttpsSystemTrust, "https") | (TransportSecurity::HttpCleartext, "http")
    );
    let root_path_only = base_url
        .split_once("://")
        .map(|(_, authority_and_path)| {
            authority_and_path
                .find('/')
                .is_none_or(|path_start| &authority_and_path[path_start..] == "/")
        })
        .unwrap_or(false);
    scheme_matches
        && root_path_only
        && url.path() == "/"
        && url.host_str().is_some_and(|host| !host.is_empty())
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
}

fn is_valid_credential_source(source: &CredentialSource) -> bool {
    matches!(
        source,
        CredentialSource::VaultStatic {} | CredentialSource::Anonymous {}
    )
}

fn is_valid_region_binding(region_binding: &RegionBinding) -> bool {
    match region_binding {
        RegionBinding::Fixed { region } => is_valid_region(region),
        RegionBinding::ConnectionDefault => true,
    }
}

pub(crate) fn is_valid_bucket(bucket: &str, addressing: Addressing) -> bool {
    if bucket.is_empty()
        || matches!(bucket, "." | "..")
        || bucket.len() > MAX_PATH_STYLE_BUCKET_BYTES
        || !bucket
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
    {
        return false;
    }
    match addressing {
        Addressing::PathStyle => true,
        Addressing::VirtualHostedStyle => {
            bucket.len() >= 3
                && bucket.len() <= MAX_VIRTUAL_HOSTED_BUCKET_BYTES
                && bucket.bytes().all(|byte| {
                    byte.is_ascii_lowercase()
                        || byte.is_ascii_digit()
                        || matches!(byte, b'.' | b'-')
                })
                && bucket.split('.').all(|label| {
                    label
                        .as_bytes()
                        .first()
                        .is_some_and(u8::is_ascii_alphanumeric)
                        && label
                            .as_bytes()
                            .last()
                            .is_some_and(u8::is_ascii_alphanumeric)
                })
                && bucket.parse::<Ipv4Addr>().is_err()
        }
    }
}

fn is_valid_prefix(prefix: &str) -> bool {
    prefix.is_empty()
        || (prefix.len() <= MAX_PREFIX_BYTES
            && !prefix.starts_with('/')
            && !prefix.ends_with('/')
            && !prefix.contains("//")
            && !prefix.contains("://")
            && !prefix.contains(['\\', '%', '?', '#'])
            && !prefix.chars().any(is_forbidden_control)
            && prefix
                .split('/')
                .all(|segment| !segment.is_empty() && segment != "." && segment != ".."))
}

fn is_forbidden_control(character: char) -> bool {
    character <= '\u{001f}' || character == '\u{007f}'
}

fn is_valid_registry_id(identity: &str) -> bool {
    !identity.is_empty()
        && identity.len() <= MAX_REGISTRY_ID_BYTES
        && identity
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b':' | b'-'))
}

fn read_settings_mirror(mirror: &mut File) -> io::Result<Vec<u8>> {
    mirror.rewind()?;
    let mut bytes = Vec::new();
    mirror
        .take(MAX_SETTINGS_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_SETTINGS_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "application settings mirror exceeds the 8 MiB limit while reading",
        ));
    }
    Ok(bytes)
}

fn invalid_settings_child(name: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("application settings child {name} must be a regular file"),
    )
}

fn acquire_lifetime_lock(app_config_directory: &File) -> io::Result<Option<File>> {
    let lock_file = File::from(
        rustix::fs::openat(
            app_config_directory,
            LOCK_FILE_NAME,
            OFlags::RDWR | OFlags::CREATE | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
        )
        .map_err(io::Error::from)?,
    );
    rustix::fs::fchmod(&lock_file, Mode::RUSR | Mode::WUSR).map_err(io::Error::from)?;

    match lock_file.try_lock() {
        Ok(()) => Ok(Some(lock_file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(error)) => Err(error),
    }
}

impl SettingsSnapshot {
    fn empty() -> Self {
        Self {
            document_revision: 0,
            connections: Vec::new(),
            mounted_roots: Vec::new(),
            connection_deletion_tombstones: Vec::new(),
            credential_cleanup_tombstones: Vec::new(),
            appearance: AppearanceSection::default(),
            query_engine: QueryEngineSection::default(),
            open_budget: OpenBudgetSection::default(),
            evidence: EvidenceSection::default(),
            worker_jobs: WorkerJobsSection::default(),
            plugin_defaults: PluginDefaultsSection::default(),
        }
    }

    fn from_document(document: SettingsDocumentV8) -> Self {
        Self {
            document_revision: document.document_revision,
            connections: document.connections,
            mounted_roots: document.mounted_roots,
            connection_deletion_tombstones: document.connection_deletion_tombstones,
            credential_cleanup_tombstones: document.credential_cleanup_tombstones,
            appearance: document.appearance.unwrap_or_default(),
            query_engine: document.query_engine.unwrap_or_default(),
            open_budget: document.open_budget.unwrap_or_default(),
            evidence: document.evidence.unwrap_or_default(),
            worker_jobs: document.worker_jobs.unwrap_or_default(),
            plugin_defaults: document.plugin_defaults.unwrap_or_default(),
        }
    }

    fn into_document(self) -> SettingsDocumentV8 {
        SettingsDocumentV8 {
            format: SETTINGS_FORMAT.to_owned(),
            schema_version: CURRENT_SCHEMA_VERSION,
            document_revision: self.document_revision,
            connections: self.connections,
            mounted_roots: self.mounted_roots,
            connection_deletion_tombstones: self.connection_deletion_tombstones,
            credential_cleanup_tombstones: self.credential_cleanup_tombstones,
            appearance: Some(self.appearance).filter(|section| !section.is_default()),
            query_engine: Some(self.query_engine).filter(|section| !section.is_default()),
            open_budget: Some(self.open_budget).filter(|section| !section.is_default()),
            evidence: Some(self.evidence).filter(|section| !section.is_default()),
            worker_jobs: Some(self.worker_jobs).filter(|section| !section.is_default()),
            plugin_defaults: Some(self.plugin_defaults).filter(|section| !section.is_default()),
        }
    }

    /// The stored Appearance section, where a present field means "modified".
    pub const fn appearance(&self) -> &AppearanceSection {
        &self.appearance
    }

    /// The stored Query Engine section, where a present field means "modified".
    pub const fn query_engine(&self) -> &QueryEngineSection {
        &self.query_engine
    }

    /// The stored Opening & Resources section, where a present field means
    /// "modified".
    pub const fn open_budget(&self) -> &OpenBudgetSection {
        &self.open_budget
    }

    /// The stored Evidence section, where a present field means "modified".
    pub const fn evidence(&self) -> &EvidenceSection {
        &self.evidence
    }

    pub const fn plugin_defaults(&self) -> &PluginDefaultsSection {
        &self.plugin_defaults
    }

    pub const fn worker_jobs(&self) -> &WorkerJobsSection {
        &self.worker_jobs
    }

    /// Projects every application-wide setting with its effective value,
    /// modified flag, registered default, and the revision a mutation must
    /// present; whole-plugin defaults are projected for the formats of the
    /// described `plugins`. This carries no Connection, Mount, or secret
    /// material.
    pub fn application_settings_view(
        &self,
        plugins: &[PluginDefaultCandidate],
    ) -> ApplicationSettingsView {
        ApplicationSettingsView {
            document_revision: self.document_revision,
            appearance: self.appearance.project(),
            query_engine: self.query_engine.project(),
            open_budget: self.open_budget.project(),
            evidence: self.evidence.project(),
            worker_jobs: self.worker_jobs.project(),
            plugin_defaults: self.plugin_defaults.project(plugins),
        }
    }

    pub const fn document_revision(&self) -> u64 {
        self.document_revision
    }

    pub const fn connection_count(&self) -> usize {
        self.connections.len()
    }

    pub fn connections(&self) -> &[ConnectionRecord] {
        &self.connections
    }

    pub const fn mounted_root_count(&self) -> usize {
        self.mounted_roots.len()
    }

    pub fn mounted_roots(&self) -> &[MountedRootRecord] {
        &self.mounted_roots
    }

    pub const fn connection_deletion_tombstone_count(&self) -> usize {
        self.connection_deletion_tombstones.len()
    }

    pub const fn credential_cleanup_tombstone_count(&self) -> usize {
        self.credential_cleanup_tombstones.len()
    }

    pub(crate) fn credential_cleanup_obligations(&self) -> impl Iterator<Item = (&str, &str)> {
        self.credential_cleanup_tombstones.iter().map(|tombstone| {
            (
                tombstone.connection_id.as_str(),
                tombstone.vault_binding_id.as_str(),
            )
        })
    }

    pub(crate) fn deletion_reconciliation_candidates(&self) -> impl Iterator<Item = &str> {
        self.connection_deletion_tombstones
            .iter()
            .filter(|deleted| {
                !self
                    .credential_cleanup_tombstones
                    .iter()
                    .any(|cleanup| cleanup.connection_id == deleted.connection_id)
            })
            .map(|deleted| deleted.connection_id.as_str())
    }

    pub(crate) fn has_connection_deletion_tombstone(&self, connection_id: &str) -> bool {
        self.connection_deletion_tombstones
            .iter()
            .any(|tombstone| tombstone.connection_id == connection_id)
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(
    tag = "protocol",
    content = "config",
    rename_all = "camelCase",
    deny_unknown_fields
)]
pub enum ConnectionAccessV1 {
    S3(S3ConnectionAccessV1),
    Hdfs(HdfsConnectionSettingsV1),
    /// V7: SFTP over SSH (WP10b). Its credential is always vault-static.
    Sftp(SftpConnectionSettingsV1),
    /// V8: FTP over TLS only (WP11b, D7): explicit or implicit FTPS, never
    /// plaintext or anonymous. Its credential is always vault-static.
    Ftps(FtpsConnectionSettingsV1),
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct S3ConnectionAccessV1 {
    pub endpoint: ConnectionEndpoint,
    pub addressing: Addressing,
    pub transport: TransportSecurity,
}

impl ConnectionAccessV1 {
    pub fn s3(&self) -> Option<&S3ConnectionAccessV1> {
        match self {
            Self::S3(access) => Some(access),
            Self::Hdfs(_) | Self::Sftp(_) | Self::Ftps(_) => None,
        }
    }

    pub fn sftp(&self) -> Option<&SftpConnectionSettingsV1> {
        match self {
            Self::Sftp(access) => Some(access),
            Self::S3(_) | Self::Hdfs(_) | Self::Ftps(_) => None,
        }
    }

    pub fn ftps(&self) -> Option<&FtpsConnectionSettingsV1> {
        match self {
            Self::Ftps(access) => Some(access),
            Self::S3(_) | Self::Hdfs(_) | Self::Sftp(_) => None,
        }
    }

    fn same_protocol(&self, other: &Self) -> bool {
        matches!(
            (self, other),
            (Self::S3(_), Self::S3(_))
                | (Self::Hdfs(_), Self::Hdfs(_))
                | (Self::Sftp(_), Self::Sftp(_))
                | (Self::Ftps(_), Self::Ftps(_))
        )
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(
    tag = "protocol",
    content = "config",
    rename_all = "camelCase",
    deny_unknown_fields
)]
pub enum MountedRootScopeV1 {
    S3(S3MountedRootV1),
    Hdfs(HdfsMountedRootSettingsV1),
    /// V7: one absolute server path of an SFTP Connection.
    Sftp(SftpMountedRootSettingsV1),
    /// V8: one absolute server path of an FTPS Connection.
    Ftps(FtpsMountedRootSettingsV1),
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct S3MountedRootV1 {
    #[schemars(regex = "prisena_model::wire::NON_EMPTY_PATTERN")]
    pub bucket: String,
    pub prefix: String,
    pub region_binding: RegionBinding,
}

impl MountedRootScopeV1 {
    pub fn s3(&self) -> Option<&S3MountedRootV1> {
        match self {
            Self::S3(root) => Some(root),
            Self::Hdfs(_) | Self::Sftp(_) | Self::Ftps(_) => None,
        }
    }

    pub fn sftp(&self) -> Option<&SftpMountedRootSettingsV1> {
        match self {
            Self::Sftp(root) => Some(root),
            Self::S3(_) | Self::Hdfs(_) | Self::Ftps(_) => None,
        }
    }

    pub fn ftps(&self) -> Option<&FtpsMountedRootSettingsV1> {
        match self {
            Self::Ftps(root) => Some(root),
            Self::S3(_) | Self::Hdfs(_) | Self::Sftp(_) => None,
        }
    }
}

impl From<ConnectionRecordV5> for ConnectionRecord {
    fn from(old: ConnectionRecordV5) -> Self {
        Self {
            connection_id: old.connection_id,
            display_name: old.display_name,
            presentation_order: old.presentation_order,
            connection_revision: old.connection_revision,
            access: ConnectionAccessV1::S3(S3ConnectionAccessV1 {
                endpoint: old.endpoint,
                addressing: old.addressing,
                transport: old.transport,
            }),
            credential_binding: old.credential_binding,
            host_key_trust: None,
            certificate_trust: None,
        }
    }
}

impl From<MountedRootRecordV5> for MountedRootRecord {
    fn from(old: MountedRootRecordV5) -> Self {
        Self {
            mount_id: old.mount_id,
            connection_id: old.connection_id,
            display_name: old.display_name,
            root: MountedRootScopeV1::S3(S3MountedRootV1 {
                bucket: old.bucket,
                prefix: old.prefix,
                region_binding: old.region_binding,
            }),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SettingsDocumentV5 {
    format: String,
    schema_version: u64,
    document_revision: u64,
    connections: Vec<ConnectionRecordV5>,
    mounted_roots: Vec<MountedRootRecordV5>,
    connection_deletion_tombstones: Vec<ConnectionDeletionTombstoneV1>,
    credential_cleanup_tombstones: Vec<CredentialCleanupTombstoneV4>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    appearance: Option<AppearanceSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    query_engine: Option<QueryEngineSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    open_budget: Option<OpenBudgetSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    evidence: Option<EvidenceSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    worker_jobs: Option<WorkerJobsSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    plugin_defaults: Option<PluginDefaultsSection>,
}
impl SettingsDocumentV5 {
    fn migrate(self) -> SettingsDocumentV8 {
        SettingsDocumentV8 {
            format: self.format,
            schema_version: CURRENT_SCHEMA_VERSION,
            document_revision: self.document_revision,
            connections: self
                .connections
                .into_iter()
                .map(ConnectionRecord::from)
                .collect(),
            mounted_roots: self
                .mounted_roots
                .into_iter()
                .map(MountedRootRecord::from)
                .collect(),
            connection_deletion_tombstones: self.connection_deletion_tombstones,
            credential_cleanup_tombstones: self.credential_cleanup_tombstones,
            appearance: self.appearance,
            query_engine: self.query_engine,
            open_budget: self.open_budget,
            evidence: self.evidence,
            worker_jobs: self.worker_jobs,
            plugin_defaults: self.plugin_defaults,
        }
    }
}

impl SettingsDocumentV8 {
    /// Whether any record holds an SFTP shape or host-key trust (V7+).
    fn carries_sftp(&self) -> bool {
        self.connections.iter().any(|connection| {
            connection.access.sftp().is_some() || connection.host_key_trust.is_some()
        }) || self
            .mounted_roots
            .iter()
            .any(|mounted| mounted.root.sftp().is_some())
    }

    /// Whether any record holds an FTPS shape or certificate trust (V8).
    fn carries_ftps(&self) -> bool {
        self.connections.iter().any(|connection| {
            connection.access.ftps().is_some() || connection.certificate_trust.is_some()
        }) || self
            .mounted_roots
            .iter()
            .any(|mounted| mounted.root.ftps().is_some())
    }

    /// V6 has V8's shape without the SFTP or FTPS variants or trust records.
    /// A V6 mirror that carries one was not written by any released build and
    /// is preserved as damaged rather than read. The upgrade is lossless.
    fn migrate_v6(mut self) -> Option<Self> {
        if self.schema_version != V6_SCHEMA_VERSION || self.carries_sftp() || self.carries_ftps() {
            return None;
        }
        self.schema_version = CURRENT_SCHEMA_VERSION;
        Some(self)
    }

    /// V7 has V8's shape without the FTPS variants or certificate trust
    /// records. A V7 mirror that carries one was not written by any released
    /// build and is preserved as damaged. The upgrade is lossless.
    fn migrate_v7(mut self) -> Option<Self> {
        if self.schema_version != V7_SCHEMA_VERSION || self.carries_ftps() {
            return None;
        }
        self.schema_version = CURRENT_SCHEMA_VERSION;
        Some(self)
    }
}

fn is_valid_connection_access(access: &ConnectionAccessV1, source: &CredentialSource) -> bool {
    match access {
        ConnectionAccessV1::S3(config) => {
            is_valid_endpoint(&config.endpoint, config.transport)
                && is_valid_credential_source(source)
        }
        ConnectionAccessV1::Hdfs(_) | ConnectionAccessV1::Sftp(_) | ConnectionAccessV1::Ftps(_) => {
            matches!(source, CredentialSource::VaultStatic {})
        }
    }
}

/// A trust record belongs to an SFTP Connection and pins its current
/// endpoint; any other endpoint is untrusted, never matched.
fn is_valid_host_key_trust(
    access: &ConnectionAccessV1,
    trust: Option<&SftpHostKeyTrustV1>,
) -> bool {
    match (access, trust) {
        (_, None) => true,
        (ConnectionAccessV1::Sftp(access), Some(trust)) => {
            access.same_endpoint(trust.host(), trust.port())
        }
        _ => false,
    }
}

/// A certificate trust record belongs to an FTPS Connection and pins its
/// current endpoint; any other endpoint is untrusted, never matched.
fn is_valid_certificate_trust(
    access: &ConnectionAccessV1,
    trust: Option<&FtpsCertificateTrustV1>,
) -> bool {
    match (access, trust) {
        (_, None) => true,
        (ConnectionAccessV1::Ftps(access), Some(trust)) => {
            access.same_endpoint(trust.host(), trust.port())
        }
        _ => false,
    }
}

fn is_valid_mounted_scope(root: &MountedRootScopeV1, access: &ConnectionAccessV1) -> bool {
    match (root, access) {
        (MountedRootScopeV1::S3(root), ConnectionAccessV1::S3(access)) => {
            is_valid_bucket(&root.bucket, access.addressing)
                && is_valid_prefix(&root.prefix)
                && is_valid_region_binding(&root.region_binding)
        }
        (MountedRootScopeV1::Hdfs(_), ConnectionAccessV1::Hdfs(_))
        | (MountedRootScopeV1::Sftp(_), ConnectionAccessV1::Sftp(_))
        | (MountedRootScopeV1::Ftps(_), ConnectionAccessV1::Ftps(_)) => true,
        _ => false,
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct PortableSettingsDocumentV4 {
    format: String,
    schema_version: u64,
    pub(crate) connections: Vec<PortableConnectionV1>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) appearance: Option<AppearanceSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) query_engine: Option<QueryEngineSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) open_budget: Option<OpenBudgetSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) evidence: Option<EvidenceSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) worker_jobs: Option<WorkerJobsSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) plugin_defaults: Option<PluginDefaultsSection>,
}
impl PortableSettingsDocumentV4 {
    fn migrate(self) -> PortableSettingsDocumentV7 {
        PortableSettingsDocumentV7 {
            format: self.format,
            schema_version: PORTABLE_SETTINGS_SCHEMA_VERSION,
            connections: self
                .connections
                .into_iter()
                .map(PortableConnectionV7::from)
                .collect(),
            appearance: self.appearance,
            query_engine: self.query_engine,
            open_budget: self.open_budget,
            evidence: self.evidence,
            worker_jobs: self.worker_jobs,
            plugin_defaults: self.plugin_defaults,
        }
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct PortableConnectionV7 {
    pub(crate) display_name: String,
    pub(crate) presentation_order: u32,
    pub(crate) access: ConnectionAccessV1,
    pub(crate) mounted_roots: Vec<PortableMountedRootV7>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct PortableMountedRootV7 {
    pub(crate) display_name: String,
    pub(crate) root: MountedRootScopeV1,
}

impl From<PortableConnectionV1> for PortableConnectionV7 {
    fn from(old: PortableConnectionV1) -> Self {
        Self {
            display_name: old.display_name,
            presentation_order: old.presentation_order,
            access: ConnectionAccessV1::S3(S3ConnectionAccessV1 {
                endpoint: old.endpoint,
                addressing: old.addressing,
                transport: old.transport,
            }),
            mounted_roots: old
                .mounted_roots
                .into_iter()
                .map(|root| PortableMountedRootV7 {
                    display_name: root.display_name,
                    root: MountedRootScopeV1::S3(S3MountedRootV1 {
                        bucket: root.bucket,
                        prefix: root.prefix,
                        region_binding: root.region_binding,
                    }),
                })
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failure_after_primary_replace_freezes_writes_until_disk_reload() {
        let app_config_directory =
            tempfile::tempdir().expect("create isolated app config directory");
        std::fs::write(
            app_config_directory
                .path()
                .join("application-settings.json"),
            br#"{
              "format": "prisena.application-settings",
              "schemaVersion": 4,
              "documentRevision": 18,
              "connections": [],
              "mountedRoots": [],
              "connectionDeletionTombstones": [
                {"connectionId": "connection-deleted-1"}
              ],
              "credentialCleanupTombstones": [
                {
                  "connectionId": "connection-deleted-1",
                  "vaultBindingId": "binding-static-7"
                }
              ]
            }"#,
        )
        .expect("create a committed cleanup obligation");
        let mut settings = match NativeSettings::open(app_config_directory.path())
            .expect("open the committed cleanup obligation")
        {
            SettingsStartup::Ready(settings) => settings,
            _ => panic!("the valid V1 primary must be ready"),
        };
        settings.commit_failpoint = SettingsCommitFailpoint::AfterPrimaryReplace;

        let error = settings
            .apply(
                18,
                SettingsMutation::CompleteCredentialCleanup {
                    connection_id: "connection-deleted-1".to_owned(),
                    vault_binding_id: "binding-static-7".to_owned(),
                },
            )
            .expect_err("a post-commit failure must be indeterminate");

        assert!(matches!(error, SettingsApplyError::CommitIndeterminate(_)));
        assert_eq!(settings.snapshot().document_revision(), 18);
        assert_eq!(settings.snapshot().credential_cleanup_tombstone_count(), 1);
        assert!(matches!(
            settings.apply(
                18,
                SettingsMutation::CompleteCredentialCleanup {
                    connection_id: "connection-deleted-1".to_owned(),
                    vault_binding_id: "binding-static-7".to_owned(),
                },
            ),
            Err(SettingsApplyError::CommitIndeterminate(_))
        ));

        drop(settings);
        let reloaded = match NativeSettings::open(app_config_directory.path())
            .expect("reload the authoritative post-commit primary")
        {
            SettingsStartup::Ready(settings) => settings,
            _ => panic!("disk reload must reconcile the replaced primary"),
        };
        assert_eq!(reloaded.snapshot().document_revision(), 19);
        assert_eq!(reloaded.snapshot().credential_cleanup_tombstone_count(), 0);
    }

    #[test]
    fn failure_before_primary_replace_keeps_the_old_primary_authoritative() {
        let app_config_directory =
            tempfile::tempdir().expect("create isolated app config directory");
        std::fs::write(
            app_config_directory
                .path()
                .join("application-settings.json"),
            br#"{
              "format": "prisena.application-settings",
              "schemaVersion": 4,
              "documentRevision": 18,
              "connections": [],
              "mountedRoots": [],
              "connectionDeletionTombstones": [
                {"connectionId": "connection-deleted-1"}
              ],
              "credentialCleanupTombstones": [
                {
                  "connectionId": "connection-deleted-1",
                  "vaultBindingId": "binding-static-7"
                }
              ]
            }"#,
        )
        .expect("create a committed cleanup obligation");
        let mut settings = match NativeSettings::open(app_config_directory.path())
            .expect("open the committed cleanup obligation")
        {
            SettingsStartup::Ready(settings) => settings,
            _ => panic!("the valid V1 primary must be ready"),
        };
        settings.commit_failpoint = SettingsCommitFailpoint::AfterBackupSync;

        let error = settings
            .apply(
                18,
                SettingsMutation::CompleteCredentialCleanup {
                    connection_id: "connection-deleted-1".to_owned(),
                    vault_binding_id: "binding-static-7".to_owned(),
                },
            )
            .expect_err("a pre-commit failure must not publish the candidate");

        assert!(matches!(error, SettingsApplyError::Io(_)));
        assert_eq!(settings.snapshot().document_revision(), 18);
        drop(settings);

        let mut reloaded = match NativeSettings::open(app_config_directory.path())
            .expect("reload after the failed pre-commit attempt")
        {
            SettingsStartup::Ready(settings) => settings,
            _ => panic!("the old primary must remain authoritative"),
        };
        assert_eq!(reloaded.snapshot().document_revision(), 18);
        let receipt = reloaded
            .apply(
                18,
                SettingsMutation::CompleteCredentialCleanup {
                    connection_id: "connection-deleted-1".to_owned(),
                    vault_binding_id: "binding-static-7".to_owned(),
                },
            )
            .expect("a pre-commit failure must remain retryable");
        assert_eq!(receipt.document_revision(), 19);
    }

    fn open_ready(directory: &Path) -> NativeSettings {
        match NativeSettings::open(directory).expect("open the settings directory") {
            SettingsStartup::Ready(settings) => settings,
            SettingsStartup::FirstRun(settings) => settings,
            other => panic!("expected a readable document, got {other:?}"),
        }
    }

    fn primary_json(directory: &Path) -> serde_json::Value {
        let bytes = std::fs::read(directory.join(PRIMARY_FILE_NAME)).expect("read the primary");
        serde_json::from_slice(&bytes).expect("the primary parses as JSON")
    }

    const LEGACY_DOCUMENT: &str = r#"{
      "format": "prisena.application-settings",
      "schemaVersion": 1,
      "documentRevision": 4,
      "connections": [],
      "mountedRoots": [],
      "connectionDeletionTombstones": [],
      "credentialCleanupTombstones": []
    }"#;

    #[test]
    fn high_refresh_rate_extends_v5_without_a_read_time_write_and_survives_reload() {
        let directory = tempfile::tempdir().expect("create isolated app config directory");
        let path = directory.path().join(PRIMARY_FILE_NAME);
        let old = LEGACY_DOCUMENT.replace("\"schemaVersion\": 1", "\"schemaVersion\": 5");
        std::fs::write(&path, old.as_bytes()).unwrap();
        let mut settings = open_ready(directory.path());
        assert!(
            !settings
                .snapshot()
                .appearance()
                .effective()
                .high_refresh_rate
        );
        assert_eq!(settings.snapshot().document_revision(), 4);
        assert_eq!(std::fs::read(&path).unwrap(), old.as_bytes());
        assert!(!directory.path().join(BACKUP_FILE_NAME).exists());

        let unchanged = settings
            .apply(
                4,
                SettingsMutation::SetHighRefreshRate { value: Some(false) },
            )
            .unwrap();
        assert!(!unchanged.changed());
        assert_eq!(std::fs::read(&path).unwrap(), old.as_bytes());
        settings
            .apply(
                4,
                SettingsMutation::SetHighRefreshRate { value: Some(true) },
            )
            .unwrap();
        let stored = primary_json(directory.path());
        assert_eq!(stored["schemaVersion"], 8);
        assert_eq!(stored["documentRevision"], 5);
        assert_eq!(
            stored["appearance"],
            serde_json::json!({"highRefreshRate": true})
        );
        drop(settings);

        let mut settings = open_ready(directory.path());
        assert!(
            settings
                .snapshot()
                .appearance()
                .effective()
                .high_refresh_rate
        );
        assert_eq!(settings.snapshot().document_revision(), 5);
        settings
            .apply(5, SettingsMutation::SetHighRefreshRate { value: None })
            .unwrap();
        assert!(primary_json(directory.path()).get("appearance").is_none());
    }

    #[test]
    fn high_refresh_rate_is_preserved_through_explicit_backup_recovery() {
        let directory = tempfile::tempdir().expect("create isolated app config directory");
        let mut backup: serde_json::Value = serde_json::from_str(LEGACY_DOCUMENT).unwrap();
        backup["schemaVersion"] = 5.into();
        backup["appearance"] = serde_json::json!({"mode": "dark", "highRefreshRate": true});
        std::fs::write(directory.path().join(PRIMARY_FILE_NAME), b"{damaged").unwrap();
        std::fs::write(
            directory.path().join(BACKUP_FILE_NAME),
            serde_json::to_vec(&backup).unwrap(),
        )
        .unwrap();
        let recovery = match NativeSettings::open(directory.path()).unwrap() {
            SettingsStartup::RecoveryRequired(recovery) => recovery,
            other => panic!("expected recoverable backup, got {other:?}"),
        };
        assert!(
            recovery
                .snapshot()
                .appearance()
                .effective()
                .high_refresh_rate
        );
        assert_eq!(
            std::fs::read(directory.path().join(PRIMARY_FILE_NAME)).unwrap(),
            b"{damaged"
        );
        let recovered = recovery.recover().unwrap();
        assert_eq!(recovered.snapshot().document_revision(), 4);
        assert!(
            recovered
                .snapshot()
                .appearance()
                .effective()
                .high_refresh_rate
        );
        assert_eq!(
            primary_json(directory.path())["appearance"],
            backup["appearance"]
        );
    }

    /// ADR-0183: a V5 document saved while the metrics budget only had to fit
    /// the staged pool opens Ready and unchanged, hands the Host the budget
    /// the pool leaves room for, keeps both stored values through other
    /// commits, and takes an assignment of either value only when it meets
    /// the current rule. An older portable export reads the same way.
    #[test]
    fn a_staged_pool_saved_without_its_headroom_opens_and_keeps_its_values() {
        let directory = tempfile::tempdir().expect("create isolated app config directory");
        let path = directory.path().join(PRIMARY_FILE_NAME);
        let mut document: serde_json::Value = serde_json::from_str(LEGACY_DOCUMENT).unwrap();
        document["schemaVersion"] = 5.into();
        document["workerJobs"] = serde_json::json!({"stagedEvidenceMib": 64});
        let original = serde_json::to_vec(&document).unwrap();
        std::fs::write(&path, &original).unwrap();

        let mut settings = match NativeSettings::open(directory.path()).unwrap() {
            SettingsStartup::Ready(settings) => settings,
            other => panic!("expected the saved document to read, got {other:?}"),
        };
        assert_eq!(std::fs::read(&path).unwrap(), original);
        let worker_jobs = settings.snapshot().worker_jobs();
        assert_eq!(worker_jobs.run_metrics_mib_in_effect(), Some(48));
        let effective = worker_jobs.effective();
        assert_eq!(
            (effective.run_metrics_mib, effective.staged_evidence_mib),
            (48, 64)
        );
        prisena_format_plugin_contract::validate_worker_job_settings_v1(&effective)
            .expect("the Host's policy meets the current catalog");
        let view = settings.snapshot().application_settings_view(&[]);
        assert_eq!(view.worker_jobs.run_metrics_mib.value, 64);
        assert!(!view.worker_jobs.run_metrics_mib.modified);
        assert_eq!(view.worker_jobs.staged_evidence_mib.value, 64);
        assert!(view.worker_jobs.staged_evidence_mib.modified);
        assert_eq!(view.worker_jobs.run_metrics_mib_in_effect, Some(48));

        // Other commits keep the stored pool as it is.
        settings
            .apply(
                4,
                SettingsMutation::SetAppearanceMode {
                    mode: Some(AppearanceMode::Dark),
                },
            )
            .unwrap();
        settings
            .apply(
                5,
                SettingsMutation::SetWorkerJobSetting {
                    setting: WorkerJobSetting::ResultRows(Some(600)),
                },
            )
            .unwrap();
        assert_eq!(
            primary_json(directory.path())["workerJobs"],
            serde_json::json!({"resultRows": 600, "stagedEvidenceMib": 64})
        );
        // Assigning the pool or the budget is new input: it meets the
        // current rule or is refused, never lowered.
        for setting in [
            WorkerJobSetting::StagedEvidenceMib(Some(79)),
            WorkerJobSetting::RunMetricsMib(Some(49)),
        ] {
            assert!(matches!(
                settings.apply(6, SettingsMutation::SetWorkerJobSetting { setting }),
                Err(SettingsApplyError::InvalidPreference(
                    PreferenceValidationError::Incoherent {
                        field: "workerJobs.stagedEvidenceMib"
                    }
                ))
            ));
        }
        assert_eq!(settings.snapshot().document_revision(), 6);
        settings
            .apply(
                6,
                SettingsMutation::SetWorkerJobSetting {
                    setting: WorkerJobSetting::StagedEvidenceMib(Some(80)),
                },
            )
            .unwrap();
        drop(settings);
        let settings = open_ready(directory.path());
        assert_eq!(
            settings
                .snapshot()
                .worker_jobs()
                .run_metrics_mib_in_effect(),
            None
        );
        assert_eq!(
            settings
                .snapshot()
                .worker_jobs()
                .effective()
                .run_metrics_mib,
            64
        );
        assert_eq!(
            primary_json(directory.path())["workerJobs"]["stagedEvidenceMib"],
            80
        );

        let portable = serde_json::json!({
            "format": PORTABLE_SETTINGS_FORMAT,
            "schemaVersion": PORTABLE_SETTINGS_SCHEMA_VERSION,
            "connections": [],
            "workerJobs": {"runMetricsMib": 512, "stagedEvidenceMib": 512},
        });
        let decoded =
            NativeSettings::decode_portable_settings(&serde_json::to_vec(&portable).unwrap())
                .expect("an older export still imports");
        let worker_jobs = decoded.worker_jobs.expect("its Worker Job section");
        assert_eq!(worker_jobs.run_metrics_mib, Some(512));
        assert_eq!(worker_jobs.run_metrics_mib_in_effect(), Some(496));
    }

    #[test]
    fn invalid_high_refresh_rate_documents_are_preserved_as_damaged() {
        for appearance in [
            serde_json::json!({"highRefreshRate": "true"}),
            serde_json::json!({"highRefreshRate": 1}),
            serde_json::json!({"highRefreshRateApplication": "applied"}),
        ] {
            let directory = tempfile::tempdir().unwrap();
            let path = directory.path().join(PRIMARY_FILE_NAME);
            let mut document: serde_json::Value = serde_json::from_str(LEGACY_DOCUMENT).unwrap();
            document["schemaVersion"] = 5.into();
            document["appearance"] = appearance;
            let bytes = serde_json::to_vec(&document).unwrap();
            std::fs::write(&path, &bytes).unwrap();
            assert!(matches!(
                NativeSettings::open(directory.path()).unwrap(),
                SettingsStartup::Damaged(_)
            ));
            assert_eq!(std::fs::read(&path).unwrap(), bytes);
        }
    }

    #[test]
    fn a_legacy_document_chains_to_v8_and_writes_only_on_commit() {
        let directory = tempfile::tempdir().expect("create isolated app config directory");
        std::fs::write(directory.path().join(PRIMARY_FILE_NAME), LEGACY_DOCUMENT)
            .expect("commit a legacy document");

        let mut settings = open_ready(directory.path());
        assert_eq!(settings.snapshot().document_revision(), 4);
        assert!(settings.snapshot().appearance().is_default());
        assert!(settings.snapshot().query_engine().is_default());
        assert!(settings.snapshot().open_budget().is_default());
        assert_eq!(
            primary_json(directory.path())["schemaVersion"],
            1,
            "reading alone must not rewrite the committed mirror"
        );

        settings
            .apply(
                4,
                SettingsMutation::SetAppearanceMode {
                    mode: Some(AppearanceMode::Dark),
                },
            )
            .expect("commit one appearance change");
        let committed = primary_json(directory.path());
        assert_eq!(committed["schemaVersion"], 8);
        assert_eq!(committed["documentRevision"], 5);
        assert_eq!(committed["appearance"]["mode"], "dark");
    }

    #[test]
    fn a_v2_document_migrates_retiring_legacy_credentials_to_v8() {
        let directory = tempfile::tempdir().expect("create isolated app config directory");
        let v2 = r#"{
          "format": "prisena.application-settings",
          "schemaVersion": 2,
          "documentRevision": 4,
          "connections": [{
            "connectionId": "connection.current",
            "displayName": "Current",
            "presentationOrder": 0,
            "connectionRevision": "revision.current.1",
            "endpoint": {"kind": "awsRegional", "region": "us-east-1"},
            "addressing": "virtualHostedStyle",
            "transport": "httpsSystemTrust",
            "credentialBinding": {
              "bindingId": "binding.current.1",
              "source": {"kind": "environmentOnly"}
            }
          }],
          "mountedRoots": [{
            "mountId": "mount.current",
            "connectionId": "connection.current",
            "displayName": "Warehouse",
            "bucket": "warehouse",
            "prefix": "tables",
            "regionBinding": {"kind": "connectionDefault"}
          }],
          "connectionDeletionTombstones": [{"connectionId": "connection.deleted"}],
          "credentialCleanupTombstones": [{
            "connectionId": "connection.deleted",
            "keychainBindingId": "binding.deleted.1"
          }],
          "appearance": {"mode": "dark"}
        }"#;
        std::fs::write(directory.path().join(PRIMARY_FILE_NAME), v2).expect("commit a v2 document");
        let mut settings = open_ready(directory.path());
        assert_eq!(
            settings.snapshot().appearance().effective().mode,
            AppearanceMode::Dark
        );
        assert_eq!(settings.snapshot().connection_count(), 1);
        assert_eq!(settings.snapshot().mounted_root_count(), 1);
        assert_eq!(settings.snapshot().connection_deletion_tombstone_count(), 0);
        assert_eq!(settings.snapshot().credential_cleanup_tombstone_count(), 0);
        assert!(settings.snapshot().worker_jobs().is_default());
        assert_eq!(primary_json(directory.path())["schemaVersion"], 2);
        settings
            .apply(
                4,
                SettingsMutation::SetWorkerJobSetting {
                    setting: WorkerJobSetting::OpenConcurrency(Some(4)),
                },
            )
            .expect("commit a worker setting");
        let committed = primary_json(directory.path());
        assert_eq!(committed["schemaVersion"], 8);
        assert_eq!(committed["appearance"]["mode"], "dark");
        assert_eq!(committed["workerJobs"]["openConcurrency"], 4);
        assert_eq!(committed["connections"].as_array().map(Vec::len), Some(1));
        assert_eq!(committed["mountedRoots"].as_array().map(Vec::len), Some(1));
        assert_eq!(
            committed["connectionDeletionTombstones"]
                .as_array()
                .map(Vec::len),
            Some(0)
        );
        assert_eq!(
            committed["credentialCleanupTombstones"]
                .as_array()
                .map(Vec::len),
            Some(0)
        );
    }

    #[test]
    fn v3_sources_retire_to_missing_vault_bindings_without_losing_preferences_or_mounts() {
        for source in [
            serde_json::json!({"kind": "keychainStatic"}),
            serde_json::json!({"kind": "environmentOnly"}),
            serde_json::json!({"kind": "sharedStaticProfile", "profileName": "analytics"}),
            serde_json::json!({"kind": "anonymous"}),
        ] {
            let directory = tempfile::tempdir().unwrap();
            let anonymous = source["kind"] == "anonymous";
            let document = serde_json::json!({
                "format": SETTINGS_FORMAT, "schemaVersion": 3, "documentRevision": 12,
                "connections": [{
                    "connectionId": "connection.kept", "connectionRevision": "revision.kept", "displayName": "Kept", "presentationOrder": 7,
                    "endpoint": {"kind": "awsRegional", "region": "us-east-1"}, "addressing": "virtualHostedStyle", "transport": "httpsSystemTrust",
                    "credentialBinding": {"bindingId": "binding.retired", "source": source},
                }],
                "mountedRoots": [{"mountId": "mount.kept", "connectionId": "connection.kept", "displayName": "Kept mount", "bucket": "warehouse", "prefix": "data", "regionBinding": {"kind": "connectionDefault"}}],
                "connectionDeletionTombstones": [{"connectionId": "connection.deleted"}],
                "credentialCleanupTombstones": [{"connectionId": "connection.deleted", "keychainBindingId": "binding.deleted"}],
                "appearance": {"mode": "dark"}, "workerJobs": {"openConcurrency": 4},
            });
            let original = serde_json::to_vec(&document).unwrap();
            std::fs::write(directory.path().join(PRIMARY_FILE_NAME), &original).unwrap();
            let mut settings = open_ready(directory.path());
            let restored = settings.snapshot().connections().first().unwrap();
            assert_eq!(restored.connection_id, "connection.kept");
            assert_eq!(restored.connection_revision, "revision.kept");
            assert_eq!(restored.presentation_order, 7);
            if anonymous {
                assert_eq!(
                    restored.credential_binding.source,
                    CredentialSource::Anonymous {}
                );
                assert_eq!(restored.credential_binding.binding_id, "binding.retired");
            } else {
                assert_eq!(
                    restored.credential_binding.source,
                    CredentialSource::VaultStatic {}
                );
                assert_ne!(restored.credential_binding.binding_id, "binding.retired");
            }
            assert_eq!(settings.snapshot().mounted_root_count(), 1);
            assert_eq!(settings.snapshot().credential_cleanup_tombstone_count(), 0);
            assert_eq!(settings.snapshot().connection_deletion_tombstone_count(), 0);
            assert_eq!(
                std::fs::read(directory.path().join(PRIMARY_FILE_NAME)).unwrap(),
                original,
                "opening never rewrites user files"
            );
            settings
                .apply(
                    12,
                    SettingsMutation::SetAppearanceMode {
                        mode: Some(AppearanceMode::Light),
                    },
                )
                .unwrap();
            let committed = primary_json(directory.path());
            assert_eq!(committed["schemaVersion"], 8);
            assert_eq!(committed["workerJobs"]["openConcurrency"], 4);
            assert_eq!(committed["mountedRoots"][0]["root"]["protocol"], "s3");
            for key in ["mountId", "connectionId", "displayName"] {
                assert_eq!(
                    committed["mountedRoots"][0][key],
                    document["mountedRoots"][0][key]
                );
            }
            for key in ["bucket", "prefix", "regionBinding"] {
                assert_eq!(
                    committed["mountedRoots"][0]["root"]["config"][key],
                    document["mountedRoots"][0][key]
                );
            }
        }
    }

    #[test]
    fn current_schema_rejects_every_retired_source_without_fallback() {
        for source in [
            serde_json::json!({"kind": "keychainStatic"}),
            serde_json::json!({"kind": "environmentOnly"}),
            serde_json::json!({"kind": "sharedStaticProfile", "profileName": "analytics"}),
        ] {
            assert!(serde_json::from_value::<CredentialSource>(source).is_err());
        }
    }

    #[test]
    fn a_supported_v2_backup_keeps_the_recovery_classification_and_revision() {
        let directory = tempfile::tempdir().expect("create isolated app config directory");
        let v2 = LEGACY_DOCUMENT
            .replace("\"schemaVersion\": 1", "\"schemaVersion\": 2")
            .replace(
                "\"credentialCleanupTombstones\": []",
                "\"credentialCleanupTombstones\": [], \"appearance\": {\"mode\": \"light\"}",
            );
        std::fs::write(directory.path().join(PRIMARY_FILE_NAME), b"{damaged")
            .expect("commit a damaged primary");
        std::fs::write(directory.path().join(BACKUP_FILE_NAME), v2)
            .expect("commit a supported v2 backup");

        let recovery = match NativeSettings::open(directory.path()).expect("classify the mirrors") {
            SettingsStartup::RecoveryRequired(recovery) => recovery,
            other => panic!("v2 backup must remain recoverable, got {other:?}"),
        };
        assert_eq!(recovery.snapshot().document_revision(), 4);
        assert_eq!(
            recovery.snapshot().appearance().effective().mode,
            AppearanceMode::Light
        );
        let settings = recovery.recover().expect("restore the supported v2 backup");
        assert_eq!(settings.snapshot().document_revision(), 4);
        assert_eq!(primary_json(directory.path())["schemaVersion"], 8);
    }

    #[test]
    fn a_legacy_document_carrying_v2_sections_is_preserved_as_damaged() {
        let directory = tempfile::tempdir().expect("create isolated app config directory");
        std::fs::write(
            directory.path().join(PRIMARY_FILE_NAME),
            r#"{
              "format": "prisena.application-settings",
              "schemaVersion": 1,
              "documentRevision": 4,
              "connections": [],
              "mountedRoots": [],
              "connectionDeletionTombstones": [],
              "credentialCleanupTombstones": [],
              "appearance": {"mode": "dark"}
            }"#,
        )
        .expect("commit an internally inconsistent document");

        assert!(matches!(
            NativeSettings::open(directory.path()).expect("classify the mirror"),
            SettingsStartup::Damaged(_)
        ));
        assert!(
            directory.path().join(PRIMARY_FILE_NAME).exists(),
            "a damaged mirror is preserved rather than replaced"
        );
    }

    #[test]
    fn a_future_document_is_still_refused_rather_than_downgraded() {
        let directory = tempfile::tempdir().expect("create isolated app config directory");
        std::fs::write(
            directory.path().join(PRIMARY_FILE_NAME),
            LEGACY_DOCUMENT.replace("\"schemaVersion\": 1", "\"schemaVersion\": 9"),
        )
        .expect("commit a future document");

        match NativeSettings::open(directory.path()).expect("classify the mirror") {
            SettingsStartup::UnsupportedVersion(unsupported) => {
                assert_eq!(unsupported.schema_version(), 9);
            }
            other => panic!("expected an unsupported version, got {other:?}"),
        }
    }

    #[test]
    fn committing_a_default_value_unsets_the_key_and_drops_the_section() {
        let directory = tempfile::tempdir().expect("create isolated app config directory");
        let mut settings = open_ready(directory.path());

        let receipt = settings
            .apply(
                0,
                SettingsMutation::SetQueryEngineSetting {
                    setting: QueryEngineSetting::BatchSize(Some(4_096)),
                },
            )
            .expect("commit a non-default batch size");
        assert_eq!(
            primary_json(directory.path())["queryEngine"]["batchSize"],
            4_096
        );

        settings
            .apply(
                receipt.document_revision(),
                SettingsMutation::SetQueryEngineSetting {
                    setting: QueryEngineSetting::BatchSize(Some(8_192)),
                },
            )
            .expect("commit the registered default");
        let committed = primary_json(directory.path());
        assert!(
            committed.get("queryEngine").is_none(),
            "an emptied section must not persist as a redundant object"
        );
    }

    #[test]
    fn an_out_of_range_preference_is_rejected_and_commits_nothing() {
        let directory = tempfile::tempdir().expect("create isolated app config directory");
        let mut settings = open_ready(directory.path());

        let error = settings
            .apply(
                0,
                SettingsMutation::SetOpenBudgetSetting {
                    setting: OpenBudgetSetting::OpenDeadlineSeconds(Some(1)),
                },
            )
            .expect_err("an out-of-range deadline must be refused");
        assert!(matches!(error, SettingsApplyError::InvalidPreference(_)));
        assert_eq!(
            settings.snapshot().document_revision(),
            0,
            "a rejected mutation must not advance the document revision"
        );
        assert!(settings.snapshot().open_budget().is_default());
    }

    #[test]
    fn a_stale_revision_is_rejected_before_any_preference_is_applied() {
        let directory = tempfile::tempdir().expect("create isolated app config directory");
        let mut settings = open_ready(directory.path());
        settings
            .apply(
                0,
                SettingsMutation::SetAppearanceMode {
                    mode: Some(AppearanceMode::Light),
                },
            )
            .expect("commit the first change");

        let error = settings
            .apply(
                0,
                SettingsMutation::SetAppearanceMode {
                    mode: Some(AppearanceMode::Dark),
                },
            )
            .expect_err("a stale writer must be refused");
        assert!(matches!(
            error,
            SettingsApplyError::StaleDocumentRevision {
                expected: 0,
                actual: 1
            }
        ));
        assert_eq!(
            settings.snapshot().appearance().effective().mode,
            AppearanceMode::Light
        );
    }

    #[test]
    fn the_code_theme_shares_the_appearance_section_with_the_mode() {
        let directory = tempfile::tempdir().expect("create isolated app config directory");
        let mut settings = open_ready(directory.path());

        let receipt = settings
            .apply(
                0,
                SettingsMutation::SetCodeTheme {
                    theme: Some(CodeTheme::Gruvbox),
                },
            )
            .expect("commit a code theme");
        assert_eq!(
            primary_json(directory.path())["appearance"]["codeTheme"],
            "gruvbox"
        );

        settings
            .apply(
                receipt.document_revision(),
                SettingsMutation::SetAppearanceMode {
                    mode: Some(AppearanceMode::Dark),
                },
            )
            .expect("commit a mode alongside it");
        let committed = primary_json(directory.path());
        assert_eq!(committed["appearance"]["codeTheme"], "gruvbox");
        assert_eq!(committed["appearance"]["mode"], "dark");

        // Restoring the default theme unsets only that field.
        settings
            .apply(2, SettingsMutation::SetCodeTheme { theme: None })
            .expect("restore the default theme");
        let committed = primary_json(directory.path());
        assert!(committed["appearance"].get("codeTheme").is_none());
        assert_eq!(committed["appearance"]["mode"], "dark");
    }

    #[test]
    fn resetting_a_domain_clears_only_its_own_section() {
        let directory = tempfile::tempdir().expect("create isolated app config directory");
        let mut settings = open_ready(directory.path());
        let mut revision = settings
            .apply(
                0,
                SettingsMutation::SetAppearanceMode {
                    mode: Some(AppearanceMode::Dark),
                },
            )
            .expect("commit an appearance change")
            .document_revision();
        revision = settings
            .apply(
                revision,
                SettingsMutation::SetQueryEngineSetting {
                    setting: QueryEngineSetting::TargetPartitions(Some(4)),
                },
            )
            .expect("commit a query engine change")
            .document_revision();

        settings
            .apply(
                revision,
                SettingsMutation::ResetSettingsDomain {
                    domain: SettingsDomain::QueryEngine,
                },
            )
            .expect("reset one domain");

        let committed = primary_json(directory.path());
        assert!(committed.get("queryEngine").is_none());
        assert_eq!(committed["appearance"]["mode"], "dark");
        assert!(settings.snapshot().query_engine().is_default());
        assert_eq!(
            settings.snapshot().appearance().effective().mode,
            AppearanceMode::Dark
        );
    }

    /// A schema-V5 document written before plugin defaults were keyed by any
    /// format stored `pluginDefaults.parquet`; it decodes unchanged, and a
    /// later commit keeps the same object.
    #[test]
    fn a_v5_parquet_plugin_default_decodes_unchanged_under_the_format_keyed_map() {
        let directory = tempfile::tempdir().expect("create isolated app config directory");
        let v5 = r#"{
          "format": "prisena.application-settings",
          "schemaVersion": 5,
          "documentRevision": 7,
          "connections": [],
          "mountedRoots": [],
          "connectionDeletionTombstones": [],
          "credentialCleanupTombstones": [],
          "pluginDefaults": { "parquet": "parquet-second" }
        }"#;
        std::fs::write(directory.path().join(PRIMARY_FILE_NAME), v5).expect("commit a V5 document");
        let mut settings = open_ready(directory.path());
        let defaults = settings.snapshot().plugin_defaults().clone();
        assert_eq!(defaults.stored("parquet"), Some("parquet-second"));
        let plugins = [
            PluginDefaultCandidate {
                plugin_id: "parquet".into(),
                format_id: "parquet".into(),
                open_order: 10,
            },
            PluginDefaultCandidate {
                plugin_id: "parquet-second".into(),
                format_id: "parquet".into(),
                open_order: 40,
            },
        ];
        let view = settings.snapshot().application_settings_view(&plugins);
        assert_eq!(view.plugin_defaults["parquet"].value, "parquet-second");
        assert_eq!(view.plugin_defaults["parquet"].default, "parquet");
        assert!(view.plugin_defaults["parquet"].modified);
        // A view projected without described plugins lists no format.
        assert!(
            settings
                .snapshot()
                .application_settings_view(&[])
                .plugin_defaults
                .is_empty()
        );

        let revision = settings
            .apply(
                7,
                SettingsMutation::SetPluginDefault {
                    format_id: "csv".into(),
                    plugin_id: Some("csv-second".into()),
                    plugins: plugins.to_vec(),
                },
            )
            .expect("store a second format's choice")
            .document_revision();
        assert_eq!(
            primary_json(directory.path())["pluginDefaults"],
            serde_json::json!({ "csv": "csv-second", "parquet": "parquet-second" })
        );
        settings
            .apply(
                revision,
                SettingsMutation::SetPluginDefault {
                    format_id: "parquet".into(),
                    plugin_id: Some("parquet".into()),
                    plugins: plugins.to_vec(),
                },
            )
            .expect("choose the registered default");
        assert_eq!(
            primary_json(directory.path())["pluginDefaults"],
            serde_json::json!({ "csv": "csv-second" })
        );

        // A stored identity outside the grammar makes the document damaged.
        let invalid = tempfile::tempdir().expect("create isolated app config directory");
        std::fs::write(
            invalid.path().join(PRIMARY_FILE_NAME),
            v5.replace(
                r#""parquet": "parquet-second""#,
                r#""Parquet file": "parquet""#,
            ),
        )
        .expect("commit an invalid choice");
        assert!(matches!(
            NativeSettings::open(invalid.path()).expect("classify the mirror"),
            SettingsStartup::Damaged(_)
        ));
    }

    #[test]
    fn preferences_survive_a_reload_from_the_committed_mirror() {
        let directory = tempfile::tempdir().expect("create isolated app config directory");
        let mut settings = open_ready(directory.path());
        let revision = settings
            .apply(
                0,
                SettingsMutation::SetOpenBudgetSetting {
                    setting: OpenBudgetSetting::ProcessSessions(Some(8)),
                },
            )
            .expect("commit a budget change")
            .document_revision();
        drop(settings);

        let reloaded = open_ready(directory.path());
        assert_eq!(reloaded.snapshot().document_revision(), revision);
        assert_eq!(
            reloaded
                .snapshot()
                .open_budget()
                .effective()
                .process_sessions,
            8
        );
    }
}
