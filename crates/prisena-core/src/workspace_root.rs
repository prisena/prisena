#[cfg(any(feature = "sftp", feature = "ftps"))]
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::application_settings::TransportSecurity;
use crate::{SelectedHostError, SelectedHostErrorCode};

#[cfg(feature = "ftps")]
mod ftps;
#[cfg(feature = "ftps")]
pub use crate::ftps_settings::{
    FtpsCertificateFactsV1, FtpsCertificateTrustV1, FtpsConnectionSettingsV1, FtpsModeV1,
    FtpsMountedRootSettingsV1,
};
#[cfg(feature = "ftps")]
pub use ftps::{FtpsConnectionBinding, FtpsWorkspaceMount};
#[cfg(feature = "ftps")]
pub use prisena_storage_access::FtpsFailure;
#[cfg(feature = "ftps")]
pub use prisena_storage_access::ftps::{
    CertificateDecision, FtpsBindingSource, FtpsPassword, MAX_FTPS_PASSWORD_BYTES,
    ObservedCertificate,
};

#[cfg(feature = "hdfs")]
mod hdfs;
#[cfg(feature = "hdfs")]
pub use hdfs::{HdfsConnectionBinding, HdfsWorkspaceMount};
#[cfg(feature = "s3")]
mod s3;
#[cfg(feature = "sftp")]
mod sftp;
#[cfg(feature = "sftp")]
pub use crate::sftp_settings::{
    SftpAuthenticationMethodV1, SftpConnectionSettingsV1, SftpHostKeyTrustV1,
    SftpMountedRootSettingsV1, escape_for_native_display,
};
#[cfg(feature = "hdfs-kerberos")]
pub use prisena_storage_access::hdfs::{HdfsKeytabSource, HdfsVaultKeytab};
#[cfg(feature = "s3")]
pub use prisena_storage_access::s3::{S3CredentialSource, S3StaticCredential};
#[cfg(feature = "sftp")]
pub use prisena_storage_access::sftp::{
    HostKeyDecision, HostKeyPin, MAX_PRIVATE_KEY_TEXT, MAX_SECRET_TEXT, ObservedHostKey,
    SftpBindingSource, SftpKeyHeader, SftpKeyImportError, SftpSecret, inspect_sftp_key,
};
#[cfg(any(
    feature = "hdfs-kerberos",
    feature = "s3",
    feature = "sftp",
    feature = "ftps"
))]
pub use prisena_storage_access::{StorageFailure, StorageSessionKey};
#[cfg(feature = "s3")]
pub use s3::{S3ConnectionBinding, S3WorkspaceMount};
#[cfg(feature = "sftp")]
pub use sftp::{SftpConnectionBinding, SftpWorkspaceMount};

macro_rules! count_browser_io {
    ($op:ident) => {
        #[cfg(feature = "storage-browser-measurements")]
        prisena_format_plugin_host::storage_browser_measurements::record(
            prisena_format_plugin_host::storage_browser_measurements::Operation::$op,
        );
    };
}

// Local Browser endpoint accounts use the native Root reference. It must be
// process-unique so independent Windows cannot share a quarantine/budget key.
static NEXT_ROOT_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum WorkspaceFormatRecognition {
    NotTarget,
    Candidate { format_id: String },
    Unavailable { code: String, retryable: bool },
}

pub trait BoundWorkspaceFormatRecognizer: Send + Sync {
    fn recognize(&self, candidate_relative_path: &Path) -> WorkspaceFormatRecognition;
    fn rule_version(&self) -> [u8; 32] {
        [1; 32]
    }
    /// Native compiled-rule bound, never a renderer or user-supplied quote.
    /// Implementations without a catalog retain the bounded contract maximum.
    fn max_marker_fds(&self) -> u32 {
        (prisena_format_plugin_contract::MAX_RECOGNITION_MARKERS
            * prisena_format_plugin_contract::MAX_RECOGNITION_MARKER_DEPTH) as u32
    }
    fn recognize_held(
        &self,
        _candidate: &prisena_format_plugin_host::root_handle::HeldCandidate,
    ) -> WorkspaceFormatRecognition {
        WorkspaceFormatRecognition::Unavailable {
            code: "localReadFailed".into(),
            retryable: false,
        }
    }
}

pub trait WorkspaceFormatRecognizer: Send + Sync {
    fn bind_shared_root(
        &self,
        root: Arc<prisena_format_plugin_host::root_handle::RootHandle>,
    ) -> Result<Arc<dyn BoundWorkspaceFormatRecognizer>, String> {
        self.bind_local_root(root.path())
    }

    fn bind_local_root(
        &self,
        root: &Path,
    ) -> Result<Arc<dyn BoundWorkspaceFormatRecognizer>, String>;
}

/// Extension-only recognition of an observed remote file. The Host supplies
/// the extension rules of admitted Opens for that source mode.
#[cfg(any(feature = "sftp", feature = "ftps"))]
#[derive(Clone)]
pub struct RemoteRecognition {
    extensions: Arc<BTreeMap<String, BTreeSet<String>>>,
    rule_version: [u8; 32],
}

#[cfg(any(feature = "sftp", feature = "ftps"))]
impl RemoteRecognition {
    pub fn new(extensions: BTreeMap<String, BTreeSet<String>>) -> Self {
        use sha2::{Digest, Sha256};

        let mut hash = Sha256::new();
        for (format, suffixes) in &extensions {
            hash.update((format.len() as u64).to_le_bytes());
            hash.update(format);
            for suffix in suffixes {
                hash.update((suffix.len() as u64).to_le_bytes());
                hash.update(suffix);
            }
            hash.update([0]);
        }
        Self {
            extensions: Arc::new(extensions),
            rule_version: hash.finalize().into(),
        }
    }

    pub(crate) fn rule_version(&self) -> [u8; 32] {
        self.rule_version
    }

    pub(crate) fn recognize_file(&self, name: &[u8]) -> WorkspaceFormatRecognition {
        let mut formats = self.extensions.iter().filter(|(_, suffixes)| {
            suffixes.iter().any(|suffix| {
                name.len() >= suffix.len()
                    && name[name.len() - suffix.len()..].eq_ignore_ascii_case(suffix.as_bytes())
            })
        });
        match (formats.next(), formats.next()) {
            (Some((format_id, _)), None) => WorkspaceFormatRecognition::Candidate {
                format_id: format_id.clone(),
            },
            (Some(_), Some(_)) => WorkspaceFormatRecognition::Unavailable {
                code: "ambiguousFormatRecognition".into(),
                retryable: false,
            },
            (None, _) => WorkspaceFormatRecognition::NotTarget,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceRootSummary {
    pub kind: WorkspaceRootKind,
    #[schemars(regex = "prisena_model::wire::NON_EMPTY_PATTERN")]
    pub root_id: String,
    #[schemars(regex = "prisena_model::wire::NON_EMPTY_PATTERN")]
    pub display_name: String,
    #[schemars(regex = "prisena_model::wire::NON_EMPTY_PATTERN")]
    pub display_path: String,
    /// The Connection facts an object-store Root was mounted under; absent
    /// for a local directory. Never a credential or an endpoint secret.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote: Option<RemoteRootFacts>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OpenS3MountedRootRequest {
    #[schemars(regex = "crate::connection_registry::REGISTRY_ID_PATTERN")]
    pub mount_id: String,
    pub expected_document_revision: u64,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SftpMountedRootRequest {
    #[schemars(regex = "crate::connection_registry::REGISTRY_ID_PATTERN")]
    pub mount_id: String,
    pub expected_document_revision: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum SftpPathCheckStatus {
    Directory,
    NotDirectory,
    Indeterminate,
    TrustChanged,
    CredentialUnavailable,
    PermissionDenied,
    Unauthorized,
    Deadline,
    EndpointUnavailable,
    Throttled,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SftpPathCheck {
    pub mount_id: String,
    pub connection_revision: String,
    pub trust_epoch: u64,
    pub path: String,
    pub status: SftpPathCheckStatus,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FtpsMountedRootRequest {
    #[schemars(regex = "crate::connection_registry::REGISTRY_ID_PATTERN")]
    pub mount_id: String,
    pub expected_document_revision: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum FtpsPathCheckStatus {
    Directory,
    KnownTruncated,
    FirstBatchOnly,
    File,
    Symlink,
    NotDirectory,
    Indeterminate,
    Interrupted,
    MachineListingUnavailable,
    TlsRefused,
    DataProtectionRefused,
    DataCertificateMismatch,
    CertificateKeyNotProven,
    CertificateUnusable,
    CertificateAwaitingReview,
    CertificateObservationCapacity,
    TrustChanged,
    CredentialUnavailable,
    VaultLocked,
    UnlockCanceled,
    PermissionDenied,
    Unauthorized,
    Deadline,
    EndpointUnavailable,
    Throttled,
    Capacity,
    ProtocolLimit,
    ConnectionChanged,
    Unavailable,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FtpsPathCheck {
    pub mount_id: String,
    pub connection_revision: String,
    pub trust_epoch: u64,
    pub path: String,
    pub status: FtpsPathCheckStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub listing: Option<FtpsPathCheckListing>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FtpsPathCheckListing {
    #[schemars(range(min = 0, max = 500))]
    pub observed_entries: u32,
    #[schemars(range(min = 0, max = 10000))]
    pub omitted_entries: u32,
    pub reported_truncation: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum WorkspaceRootKind {
    LocalDirectory,
    ObjectStore,
    /// A directory on a remote file server (SFTP, WP10b; FTPS, WP11b) that
    /// only the opt-in Storage Browser lists; no legacy listing, recognition
    /// or Open path. Its transport names the protocol.
    RemoteDirectory,
}

/// How a mounted Root's connection is protected, for presentation only.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum RemoteRootTransport {
    HttpsSystemTrust,
    HttpCleartext,
    /// SSH with the Connection's natively confirmed, pinned host key.
    SshPinnedHostKey,
    /// FTPS (TLS only) with the Connection's natively confirmed, pinned
    /// end-entity certificate (WP11b).
    FtpsPinnedCertificate,
    /// HDFS SIMPLE without transport protection.
    HdfsSimple,
    /// HDFS Kerberos with NameNode protection observed at runtime.
    HdfsKerberos,
    /// HDFS mutual GSSAPI with the configured enctype-20 privacy policy.
    HdfsGssapiPrivacy,
}

impl From<TransportSecurity> for RemoteRootTransport {
    fn from(transport: TransportSecurity) -> Self {
        match transport {
            TransportSecurity::HttpsSystemTrust => Self::HttpsSystemTrust,
            TransportSecurity::HttpCleartext => Self::HttpCleartext,
        }
    }
}

/// How files in a mounted Root can be opened. This is presentation, not
/// source authority; native acceptance revalidates the selected Root.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum RemoteRootFileOpen {
    Direct,
    #[serde(rename_all = "camelCase")]
    Copy {
        /// D8: 已按 owner 授权委托采纳（2026-10-31），WP-P 测量可修正。
        /// Reuses the capture policy's per-copy cap (ADR-0242 item 7).
        #[schemars(range(
            min = 1,
            max = "crate::workspace_browser::policy::captured_copy::MAX_COPY_BYTES"
        ))]
        limit_bytes: u64,
    },
    None,
}

impl RemoteRootFileOpen {
    pub const fn captured_copy() -> Self {
        Self::Copy {
            limit_bytes: crate::workspace_browser::policy::captured_copy::MAX_COPY_BYTES,
        }
    }
}

/// The registry identity one Mounted Root Window was opened from (ADR-0140).
#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RemoteRootFacts {
    #[schemars(regex = "prisena_model::wire::NON_EMPTY_PATTERN")]
    pub mount_id: String,
    #[schemars(regex = "prisena_model::wire::NON_EMPTY_PATTERN")]
    pub connection_id: String,
    #[schemars(regex = "prisena_model::wire::NON_EMPTY_PATTERN")]
    pub connection_name: String,
    #[schemars(regex = "prisena_model::wire::NON_EMPTY_PATTERN")]
    pub connection_revision: String,
    pub transport: RemoteRootTransport,
    pub file_open: RemoteRootFileOpen,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum WorkspaceStructuralKind {
    Directory,
    File,
}

pub(crate) struct BrowserRootSource {
    pub(crate) handle: Arc<prisena_format_plugin_host::root_handle::RootHandle>,
    pub(crate) volume: prisena_format_plugin_host::root_handle::VolumeFacts,
    pub(crate) recognizer: Arc<dyn BoundWorkspaceFormatRecognizer>,
}

struct RootBinding {
    path: PathBuf,
    handle: Arc<prisena_format_plugin_host::root_handle::RootHandle>,
    volume: prisena_format_plugin_host::root_handle::VolumeFacts,
    recognizer: Arc<dyn BoundWorkspaceFormatRecognizer>,
}

enum SelectedRootSource {
    Local(Arc<RootBinding>),
    #[cfg(feature = "hdfs")]
    Hdfs(Arc<HdfsWorkspaceMount>),
    #[cfg(feature = "s3")]
    S3(Arc<S3WorkspaceMount>),
    #[cfg(feature = "sftp")]
    Sftp(Arc<SftpWorkspaceMount>),
    #[cfg(feature = "ftps")]
    Ftps(Arc<FtpsWorkspaceMount>),
}

struct RootRecord {
    source: SelectedRootSource,
    summary: WorkspaceRootSummary,
}

impl RootRecord {
    fn local_source(&self) -> Result<&RootBinding, SelectedHostError> {
        match &self.source {
            SelectedRootSource::Local(source) => Ok(source),
            #[cfg(feature = "hdfs")]
            SelectedRootSource::Hdfs(_) => Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidAuthority,
                "local-workspace-root",
            )),
            #[cfg(feature = "s3")]
            SelectedRootSource::S3(_) => Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidAuthority,
                "local-workspace-root",
            )),
            #[cfg(feature = "sftp")]
            SelectedRootSource::Sftp(_) => Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidAuthority,
                "local-workspace-root",
            )),
            #[cfg(feature = "ftps")]
            SelectedRootSource::Ftps(_) => Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidAuthority,
                "local-workspace-root",
            )),
        }
    }
}

pub struct SelectedWorkspaceRegistry {
    // In-memory native selection only. Browser owns operation scheduling,
    // cancellation and drain; Session/Run source ownership is independent.
    root: Mutex<Option<RootRecord>>,
}

#[cfg(any(feature = "sftp", feature = "ftps"))]
pub(crate) struct CopyRootFence<'a> {
    _selected: MutexGuard<'a, Option<RootRecord>>,
}

#[cfg(any(feature = "sftp", feature = "ftps"))]
impl SelectedWorkspaceRegistry {
    pub(crate) fn hold_copy_root(
        &self,
        id: &str,
        expected: &crate::CopyMount,
    ) -> Result<CopyRootFence<'_>, SelectedHostError> {
        let selected = lock(&self.root)?;
        let matches = selected.as_ref().is_some_and(|record| {
            record.summary.root_id == id
                && match (&record.source, expected) {
                    #[cfg(feature = "sftp")]
                    (SelectedRootSource::Sftp(current), crate::CopyMount::Sftp(expected)) => {
                        current.same_source(expected)
                    }
                    #[cfg(feature = "ftps")]
                    (SelectedRootSource::Ftps(current), crate::CopyMount::Ftps(expected)) => {
                        current.same_source(expected)
                    }
                    _ => false,
                }
        });
        if !matches {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidAuthority,
                "workspace-root",
            ));
        }
        Ok(CopyRootFence {
            _selected: selected,
        })
    }
}

impl Default for SelectedWorkspaceRegistry {
    fn default() -> Self {
        Self {
            root: Mutex::new(None),
        }
    }
}

/// Prepared outside the Host's windows lock; installation performs no I/O.
pub struct PreparedWorkspaceRoot {
    source: RootBinding,
    display_name: String,
    display_path: String,
}
pub struct DetachedWorkspaceRoot {
    _root: RootRecord,
}

impl SelectedWorkspaceRegistry {
    pub fn canonical_local_path(selected_path: &Path) -> Result<PathBuf, SelectedHostError> {
        count_browser_io!(Stat);
        let metadata = fs::symlink_metadata(selected_path).map_err(|_| {
            SelectedHostError::new(SelectedHostErrorCode::InvalidAuthority, "workspace-root")
        })?;
        if !metadata.is_dir() || metadata.file_type().is_symlink() {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidAuthority,
                "workspace-root",
            ));
        }
        selected_path.canonicalize().map_err(|_| {
            SelectedHostError::new(SelectedHostErrorCode::InvalidAuthority, "workspace-root")
        })
    }

    pub fn bind_local(
        &self,
        selected_path: PathBuf,
        recognizer: &dyn WorkspaceFormatRecognizer,
    ) -> Result<WorkspaceRootSummary, SelectedHostError> {
        self.bind_prepared(Self::prepare_local(selected_path, recognizer)?)
    }

    pub fn prepare_local(
        selected_path: PathBuf,
        recognizer: &dyn WorkspaceFormatRecognizer,
    ) -> Result<PreparedWorkspaceRoot, SelectedHostError> {
        Self::prepare_local_after_selection(selected_path, recognizer, || {})
    }
    fn prepare_local_after_selection(
        selected_path: PathBuf,
        recognizer: &dyn WorkspaceFormatRecognizer,
        after_selection: impl FnOnce(),
    ) -> Result<PreparedWorkspaceRoot, SelectedHostError> {
        let path = Self::canonical_local_path(&selected_path)?;
        after_selection();
        let handle =
            prisena_format_plugin_host::root_handle::RootHandle::open(&path).map_err(|_| {
                SelectedHostError::new(SelectedHostErrorCode::InvalidAuthority, "recognizer")
            })?;
        let volume = handle
            .open_directory(Path::new(""))
            .map_err(|_| {
                SelectedHostError::new(SelectedHostErrorCode::InvalidAuthority, "recognizer")
            })?
            .volume();
        let bound = recognizer.bind_shared_root(handle.clone()).map_err(|_| {
            SelectedHostError::new(SelectedHostErrorCode::InvalidAuthority, "recognizer")
        })?;
        let display_name = path
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| !name.is_empty())
            .unwrap_or("Workspace")
            .to_owned();
        Ok(PreparedWorkspaceRoot {
            display_name,
            display_path: path.to_string_lossy().into_owned(),
            source: RootBinding {
                path,
                handle,
                volume,
                recognizer: bound,
            },
        })
    }

    pub fn bind_prepared(
        &self,
        prepared: PreparedWorkspaceRoot,
    ) -> Result<WorkspaceRootSummary, SelectedHostError> {
        let summary = WorkspaceRootSummary {
            kind: WorkspaceRootKind::LocalDirectory,
            root_id: next_root_id()?,
            display_name: prepared.display_name,
            display_path: prepared.display_path,
            remote: None,
        };
        let record = RootRecord {
            source: SelectedRootSource::Local(Arc::new(prepared.source)),
            summary: summary.clone(),
        };
        let previous = {
            let mut root = lock(&self.root)?;
            root.replace(record)
        };
        drop(previous);
        Ok(summary)
    }

    /// An in-memory snapshot, never a filesystem/endpoint liveness probe.
    pub fn current(&self) -> Result<Option<WorkspaceRootSummary>, SelectedHostError> {
        Ok(lock(&self.root)?.as_ref().map(|root| root.summary.clone()))
    }

    /// In-memory handoff of the original native selection, never new I/O.
    pub(crate) fn browser_source(
        &self,
        root_id: &str,
    ) -> Result<BrowserRootSource, SelectedHostError> {
        let state = lock(&self.root)?;
        let root = state
            .as_ref()
            .filter(|r| r.summary.root_id == root_id)
            .ok_or_else(|| {
                SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "workspace-root")
            })?;
        let local = root.local_source()?;
        Ok(BrowserRootSource {
            handle: Arc::clone(&local.handle),
            volume: local.volume,
            recognizer: Arc::clone(&local.recognizer),
        })
    }

    pub(crate) fn authorized_local_root_path(
        &self,
        root_id: &str,
    ) -> Result<PathBuf, SelectedHostError> {
        self.authorized_local_root_path_checked(root_id, |path| {
            if path.canonicalize().ok().as_deref() != Some(path)
                || fs::symlink_metadata(path).map_or(true, |metadata| {
                    !metadata.is_dir() || metadata.file_type().is_symlink()
                })
            {
                return Err(SelectedHostError::new(
                    SelectedHostErrorCode::InvalidAuthority,
                    "workspace-root",
                ));
            }
            Ok(())
        })
    }

    fn authorized_local_root_path_checked(
        &self,
        root_id: &str,
        check: impl FnOnce(&Path) -> Result<(), SelectedHostError>,
    ) -> Result<PathBuf, SelectedHostError> {
        let state = lock(&self.root)?;
        let root = state
            .as_ref()
            .filter(|root| root.summary.root_id == root_id)
            .ok_or_else(|| {
                SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "workspace-root")
            })?;
        let path = root.local_source()?.path.clone();
        drop(state);
        check(&path)?;
        // A discovery refresh changes entries/generation, not this root-path
        // authority. Removal or replacement must still invalidate the result.
        if !lock(&self.root)?
            .as_ref()
            .is_some_and(|root| root.summary.root_id == root_id)
        {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::OwnerMismatch,
                "workspace-root",
            ));
        }
        Ok(path)
    }

    pub fn remove(&self, root_id: &str) -> Result<bool, SelectedHostError> {
        Ok(self.detach(root_id)?.is_some())
    }

    /// Detach under the Host ownership lock, then drop the returned resources
    /// after releasing it. Browser work retains its original source until drain.
    pub fn detach(
        &self,
        root_id: &str,
    ) -> Result<Option<DetachedWorkspaceRoot>, SelectedHostError> {
        let mut root = lock(&self.root)?;
        if root
            .as_ref()
            .is_some_and(|root| root.summary.root_id == root_id)
        {
            Ok(root
                .take()
                .map(|root| DetachedWorkspaceRoot { _root: root }))
        } else {
            Ok(None)
        }
    }
}

fn next_root_id() -> Result<String, SelectedHostError> {
    let id = NEXT_ROOT_ID
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
        .map_err(|_| {
            SelectedHostError::new(SelectedHostErrorCode::CapacityExceeded, "workspace-root-id")
        })?;
    Ok(format!("root-{id}"))
}

fn lock<T>(value: &Mutex<T>) -> Result<MutexGuard<'_, T>, SelectedHostError> {
    value.lock().map_err(|_| {
        SelectedHostError::new(SelectedHostErrorCode::WorkerFailure, "workspace-state")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Recognizer;
    struct Bound;

    impl WorkspaceFormatRecognizer for Recognizer {
        fn bind_local_root(
            &self,
            _root: &Path,
        ) -> Result<Arc<dyn BoundWorkspaceFormatRecognizer>, String> {
            Ok(Arc::new(Bound))
        }
    }

    impl BoundWorkspaceFormatRecognizer for Bound {
        fn recognize(&self, path: &Path) -> WorkspaceFormatRecognition {
            if path
                .extension()
                .is_some_and(|extension| extension == "test")
            {
                WorkspaceFormatRecognition::Candidate {
                    format_id: "parquet".into(),
                }
            } else {
                WorkspaceFormatRecognition::NotTarget
            }
        }
    }
    #[test]
    fn local_prepare_preserves_contextual_recognizer_error_subject() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().canonicalize().unwrap().join("selected");
        std::fs::create_dir(&root).unwrap();
        let result = SelectedWorkspaceRegistry::prepare_local_after_selection(
            root.clone(),
            &Recognizer,
            || std::fs::remove_dir(&root).unwrap(),
        );
        let error = match result {
            Err(error) => error,
            Ok(_) => panic!("removed root"),
        };
        assert_eq!(error.subject, "recognizer");
    }

    #[test]
    fn local_root_handoff_preserves_descriptor_and_rename_fence_through_detach() {
        let directory = tempfile::tempdir().unwrap();
        let selected = directory.path().join("selected");
        fs::create_dir(&selected).unwrap();
        let registry = SelectedWorkspaceRegistry::default();
        let root = registry.bind_local(selected.clone(), &Recognizer).unwrap();
        let BrowserRootSource {
            handle,
            volume,
            recognizer,
        } = registry.browser_source(&root.root_id).unwrap();
        let BrowserRootSource {
            handle: again,
            volume: same_volume,
            recognizer: same_recognizer,
        } = registry.browser_source(&root.root_id).unwrap();
        assert!(Arc::ptr_eq(&handle, &again));
        assert!(Arc::ptr_eq(&recognizer, &same_recognizer));
        assert_eq!(volume, same_volume);
        let renamed = directory.path().join("renamed");
        fs::rename(&selected, &renamed).unwrap();
        assert!(handle.open_directory(Path::new("")).is_err());
        fs::rename(&renamed, &selected).unwrap();
        assert!(handle.open_directory(Path::new("")).is_ok());
        let detached = registry.detach(&root.root_id).unwrap().unwrap();
        assert!(registry.current().unwrap().is_none());
        assert!(registry.browser_source(&root.root_id).is_err());
        drop(detached);
        assert!(handle.open_directory(Path::new("")).is_ok());
    }

    #[test]
    fn root_path_authorization_refuses_removal_and_rebinding() {
        for remove in [false, true] {
            let directory = tempfile::tempdir().unwrap();
            let registry = SelectedWorkspaceRegistry::default();
            let root = registry
                .bind_local(directory.path().to_owned(), &Recognizer)
                .unwrap();
            let expected = directory.path().canonicalize().unwrap();
            assert_eq!(
                registry.authorized_local_root_path(&root.root_id).unwrap(),
                expected
            );
            let error = registry
                .authorized_local_root_path_checked(&root.root_id, |_| {
                    if remove {
                        registry.remove(&root.root_id)?;
                    } else {
                        registry.bind_local(directory.path().to_owned(), &Recognizer)?;
                    }
                    Ok(())
                })
                .unwrap_err();
            assert_eq!(error.code, SelectedHostErrorCode::OwnerMismatch);
        }
    }
}
