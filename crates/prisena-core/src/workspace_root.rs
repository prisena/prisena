use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::application_settings::TransportSecurity;
use crate::remote_discovery::S3DiscoveryClient;
use crate::{SelectedHostError, SelectedHostErrorCode};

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

pub(crate) enum BrowserRootSource {
    Local {
        handle: Arc<prisena_format_plugin_host::root_handle::RootHandle>,
        volume: prisena_format_plugin_host::root_handle::VolumeFacts,
        recognizer: Arc<dyn BoundWorkspaceFormatRecognizer>,
    },
    S3 {
        lease: Arc<crate::connection_registry::AccessLease>,
        recognition: RemoteRecognition,
    },
    /// No mounted credential exists: every SFTP operation acquires its own.
    Sftp { recognition: RemoteRecognition },
    /// No mounted credential exists: every FTPS operation acquires its own.
    Ftps { recognition: RemoteRecognition },
    /// Host-only namespace discovery; file reads remain a separate Reader gate.
    Hdfs { recognition: RemoteRecognition },
}

/// Original native Root ownership retained for Browser and source handoff.
enum RootBinding {
    Local {
        path: PathBuf,
        handle: Arc<prisena_format_plugin_host::root_handle::RootHandle>,
        volume: prisena_format_plugin_host::root_handle::VolumeFacts,
        recognizer: Arc<dyn BoundWorkspaceFormatRecognizer>,
    },
    Remote {
        lease: Arc<crate::connection_registry::AccessLease>,
        facts: RemoteRootFacts,
        recognition: RemoteRecognition,
    },
    /// An SFTP (WP10b) or FTPS (WP11b) Mounted Root: registry facts only,
    /// for the opt-in Storage Browser. It holds no client, lease or secret.
    BrowserRemote {
        facts: RemoteRootFacts,
        recognition: RemoteRecognition,
    },
}

struct RootRecord {
    source: Arc<RootBinding>,
    summary: WorkspaceRootSummary,
    generation: u64,
    browser_mount_activation: bool,
    hdfs_activation: Option<crate::workspace_browser::application::BoundHdfsActivationSeed>,
}

impl RootRecord {
    fn local_path(&self) -> Result<&Path, SelectedHostError> {
        match self.source.as_ref() {
            RootBinding::Local { path, .. } => Ok(path),
            RootBinding::Remote { .. } | RootBinding::BrowserRemote { .. } => Err(
                SelectedHostError::new(SelectedHostErrorCode::InvalidAuthority, "workspace-root"),
            ),
        }
    }
}

pub struct SelectedWorkspaceRegistry {
    // In-memory native selection only. Browser owns operation scheduling,
    // cancellation and drain; Session/Run source ownership is independent.
    root: Mutex<Option<RootRecord>>,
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
    hdfs_activation: Option<crate::workspace_browser::application::HdfsRootActivationSeed>,
}
impl PreparedWorkspaceRoot {
    /// A typed, original native Open Root scope. Presentation text is never
    /// parsed or compared to reconstruct this authorization.
    pub fn with_hdfs_activation(
        mut self,
        seed: crate::workspace_browser::application::HdfsRootActivationSeed,
    ) -> Result<Self, SelectedHostError> {
        let RootBinding::BrowserRemote { facts, .. } = &self.source else {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidAuthority,
                "hdfs-root-activation",
            ));
        };
        if facts.transport != RemoteRootTransport::HdfsGssapiPrivacy || !seed.matches_facts(facts) {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidAuthority,
                "hdfs-root-activation",
            ));
        }
        self.hdfs_activation = Some(seed);
        Ok(self)
    }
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
            hdfs_activation: None,
            display_name,
            display_path: path.to_string_lossy().into_owned(),
            source: RootBinding::Local {
                path,
                handle,
                volume,
                recognizer: bound,
            },
        })
    }

    /// Bind one Mounted Root, retaining its original native AccessLease for
    /// the Browser's deferred factory. No listing runs in this registry.
    pub fn bind_remote(
        &self,
        facts: RemoteRootFacts,
        display_name: String,
        display_path: String,
        client: Arc<S3DiscoveryClient>,
        recognition: RemoteRecognition,
    ) -> Result<WorkspaceRootSummary, SelectedHostError> {
        self.bind_prepared(Self::prepare_remote(
            facts,
            display_name,
            display_path,
            client,
            recognition,
        )?)
    }

    pub fn prepare_remote(
        facts: RemoteRootFacts,
        display_name: String,
        display_path: String,
        client: Arc<S3DiscoveryClient>,
        recognition: RemoteRecognition,
    ) -> Result<PreparedWorkspaceRoot, SelectedHostError> {
        let lease = client.mounted_access_lease().ok_or_else(|| {
            SelectedHostError::new(SelectedHostErrorCode::InvalidAuthority, "workspace-lease")
        })?;
        Ok(PreparedWorkspaceRoot {
            hdfs_activation: None,
            display_name,
            display_path,
            source: RootBinding::Remote {
                lease,
                facts,
                recognition,
            },
        })
    }

    /// Prepare one SFTP Mounted Root for the opt-in Storage Browser. It
    /// performs no I/O and holds no credential: each Browser operation
    /// acquires its own from the original Binding.
    pub fn prepare_browser_remote(
        facts: RemoteRootFacts,
        display_name: String,
        display_path: String,
        recognition: RemoteRecognition,
    ) -> PreparedWorkspaceRoot {
        PreparedWorkspaceRoot {
            hdfs_activation: None,
            display_name,
            display_path,
            source: RootBinding::BrowserRemote { facts, recognition },
        }
    }

    pub fn bind_prepared(
        &self,
        prepared: PreparedWorkspaceRoot,
    ) -> Result<WorkspaceRootSummary, SelectedHostError> {
        let (kind, remote) = match &prepared.source {
            RootBinding::Local { .. } => (WorkspaceRootKind::LocalDirectory, None),
            RootBinding::Remote { facts, .. } => {
                (WorkspaceRootKind::ObjectStore, Some(facts.clone()))
            }
            RootBinding::BrowserRemote { facts, .. } => {
                (WorkspaceRootKind::RemoteDirectory, Some(facts.clone()))
            }
        };
        let summary = WorkspaceRootSummary {
            kind,
            root_id: format!(
                "root-{}",
                NEXT_ROOT_ID
                    .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
                    .map_err(|_| SelectedHostError::new(
                        SelectedHostErrorCode::CapacityExceeded,
                        "workspace-root-id"
                    ))?
            ),
            display_name: prepared.display_name,
            display_path: prepared.display_path,
            remote,
        };
        let hdfs = summary
            .remote
            .as_ref()
            .is_some_and(|facts| facts.transport == RemoteRootTransport::HdfsGssapiPrivacy);
        let hdfs_activation = prepared
            .hdfs_activation
            .map(|seed| seed.bind(&summary.root_id, 1))
            .transpose()
            .map_err(|_| {
                SelectedHostError::new(
                    SelectedHostErrorCode::InvalidAuthority,
                    "hdfs-root-activation",
                )
            })?;
        let record = RootRecord {
            source: Arc::new(prepared.source),
            summary: summary.clone(),
            generation: 1,
            browser_mount_activation: !hdfs,
            hdfs_activation,
        };
        let previous = {
            let mut root = lock(&self.root)?;
            root.replace(record)
        };
        drop(previous);
        Ok(summary)
    }

    /// The Connection facts of the bound Root when it is an object store.
    pub fn remote_root(&self, root_id: &str) -> Result<Option<RemoteRootFacts>, SelectedHostError> {
        let root = lock(&self.root)?;
        let root = root
            .as_ref()
            .filter(|root| root.summary.root_id == root_id)
            .ok_or_else(|| {
                SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "workspace-root")
            })?;
        Ok(match root.source.as_ref() {
            RootBinding::Remote { facts, .. } | RootBinding::BrowserRemote { facts, .. } => {
                Some(facts.clone())
            }
            RootBinding::Local { .. } => None,
        })
    }

    /// An in-memory snapshot, never a filesystem/endpoint liveness probe.
    pub fn current(&self) -> Result<Option<WorkspaceRootSummary>, SelectedHostError> {
        Ok(lock(&self.root)?.as_ref().map(|root| root.summary.clone()))
    }

    /// Native presentation after Browser reauthorization. Legacy source and
    /// already accepted Session authorities retain their original bindings.
    pub(crate) fn publish_browser_remote_presentation(
        &self,
        root_id: &str,
        facts: RemoteRootFacts,
        display_name: String,
        display_path: String,
    ) -> Result<(), SelectedHostError> {
        let mut state = lock(&self.root)?;
        let root = state
            .as_mut()
            .filter(|root| {
                root.summary.root_id == root_id
                    && root
                        .summary
                        .remote
                        .as_ref()
                        .is_some_and(|old| old.mount_id == facts.mount_id)
            })
            .ok_or_else(|| {
                SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "workspace-root")
            })?;
        root.summary.remote = Some(facts);
        root.summary.display_name = display_name;
        root.summary.display_path = display_path;
        Ok(())
    }

    pub(crate) fn take_browser_mount_activation(&self, root_id: &str) -> bool {
        let Ok(mut state) = lock(&self.root) else {
            return false;
        };
        state
            .as_mut()
            .filter(|r| r.summary.root_id == root_id)
            .is_some_and(|r| std::mem::take(&mut r.browser_mount_activation))
    }
    pub(crate) fn hdfs_activation_context(
        &self,
        root_id: &str,
    ) -> Result<
        (
            u64,
            Option<crate::workspace_browser::application::HdfsSeedContext>,
        ),
        SelectedHostError,
    > {
        let state = lock(&self.root)?;
        let root = state
            .as_ref()
            .filter(|root| root.summary.root_id == root_id)
            .ok_or_else(|| {
                SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "workspace-root")
            })?;
        Ok((
            root.generation,
            root.hdfs_activation.as_ref().map(|seed| seed.context()),
        ))
    }
    pub(crate) fn browser_root_generation(&self, root_id: &str) -> Result<u64, SelectedHostError> {
        let state = lock(&self.root)?;
        state
            .as_ref()
            .filter(|root| root.summary.root_id == root_id)
            .map(|root| root.generation)
            .ok_or_else(|| {
                SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "workspace-root")
            })
    }
    pub(crate) fn take_hdfs_activation(
        &self,
        root_id: &str,
        generation: u64,
        scope: &crate::connection_registry::hdfs_access::HdfsMountScope,
    ) -> Option<crate::workspace_browser::application::BoundHdfsActivationSeed> {
        let mut state = lock(&self.root).ok()?;
        let root = state
            .as_mut()
            .filter(|root| root.summary.root_id == root_id && root.generation == generation)?;
        root.hdfs_activation
            .take()
            .filter(|seed| seed.matches(root_id, generation, scope))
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
        Ok(match root.source.as_ref() {
            RootBinding::Local {
                handle,
                volume,
                recognizer,
                ..
            } => BrowserRootSource::Local {
                handle: handle.clone(),
                volume: *volume,
                recognizer: recognizer.clone(),
            },
            RootBinding::Remote {
                lease, recognition, ..
            } => BrowserRootSource::S3 {
                lease: lease.clone(),
                recognition: recognition.clone(),
            },
            // The transport the Root was mounted with names its protocol.
            RootBinding::BrowserRemote { facts, recognition }
                if facts.transport == RemoteRootTransport::HdfsGssapiPrivacy =>
            {
                BrowserRootSource::Hdfs {
                    recognition: recognition.clone(),
                }
            }
            RootBinding::BrowserRemote { facts, recognition }
                if facts.transport == RemoteRootTransport::FtpsPinnedCertificate =>
            {
                BrowserRootSource::Ftps {
                    recognition: recognition.clone(),
                }
            }
            RootBinding::BrowserRemote { recognition, .. } => BrowserRootSource::Sftp {
                recognition: recognition.clone(),
            },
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
        let path = root.local_path()?.to_path_buf();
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

/// Recognition of object-store entries without reading object bytes: a file
/// is recognized by an extension its format declares (ADR-0140), for every
/// described plugin whose Open accepts remote sources.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct RemoteRecognition {
    /// Lowercase extensions, with their dot, by format.
    extensions: BTreeMap<String, BTreeSet<String>>,
    layout_catalog: Option<prisena_format_plugin_host::RecognitionCatalog>,
}

impl RemoteRecognition {
    pub(crate) fn rule_version(&self) -> [u8; 32] {
        // Preserve file recognition's existing extension-only cohort. Layout
        // rules use their admitted catalog's own version independently, so a
        // marker-only change cannot reset or schedule file recognition.
        use sha2::{Digest, Sha256};
        let mut hash = Sha256::new();
        for (format, extensions) in &self.extensions {
            hash.update((format.len() as u64).to_le_bytes());
            hash.update(format);
            for extension in extensions {
                hash.update((extension.len() as u64).to_le_bytes());
                hash.update(extension);
            }
            hash.update([0]);
        }
        hash.finalize().into()
    }

    pub fn new(extensions: BTreeMap<String, BTreeSet<String>>) -> Self {
        Self {
            extensions: extensions
                .into_iter()
                .map(|(format, extensions)| {
                    (
                        format,
                        extensions
                            .iter()
                            .map(|extension| extension.to_ascii_lowercase())
                            .collect(),
                    )
                })
                .collect(),
            layout_catalog: None,
        }
    }

    /// Retain only the admitted catalog's offline directory declarations. This
    /// does not make any directory recognizable or openable on this source.
    pub fn with_directory_layout_rules(
        mut self,
        catalog: &prisena_format_plugin_host::RecognitionCatalog,
    ) -> Self {
        // Clone only the shared admitted catalog owner, not its declarations.
        self.layout_catalog = Some(catalog.clone());
        self
    }

    pub(crate) fn directory_layout_catalog(
        &self,
    ) -> Option<&prisena_format_plugin_host::RecognitionCatalog> {
        self.layout_catalog.as_ref()
    }

    pub(crate) fn recognize(
        &self,
        relative_path: &str,
        structural_kind: WorkspaceStructuralKind,
    ) -> WorkspaceFormatRecognition {
        if structural_kind != WorkspaceStructuralKind::File {
            return WorkspaceFormatRecognition::NotTarget;
        }
        let name = relative_path.to_ascii_lowercase();
        let mut formats = self.extensions.iter().filter(|(_, extensions)| {
            extensions
                .iter()
                .any(|extension| name.ends_with(extension.as_str()))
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

fn lock<T>(value: &Mutex<T>) -> Result<MutexGuard<'_, T>, SelectedHostError> {
    value.lock().map_err(|_| {
        SelectedHostError::new(SelectedHostErrorCode::WorkerFailure, "workspace-state")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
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

    fn bind_test_remote(
        registry: &SelectedWorkspaceRegistry,
        client: S3DiscoveryClient,
    ) -> WorkspaceRootSummary {
        registry
            .bind_remote(
                RemoteRootFacts {
                    mount_id: "mount-test".into(),
                    connection_id: "connection-test".into(),
                    connection_name: "Test".into(),
                    connection_revision: "revision-test".into(),
                    transport: TransportSecurity::HttpCleartext.into(),
                    file_open: RemoteRootFileOpen::Direct,
                },
                "Test".into(),
                "s3://bucket/".into(),
                Arc::new(client),
                RemoteRecognition::default(),
            )
            .unwrap()
    }

    fn leased_client(
        endpoint: url::Url,
    ) -> (
        tempfile::TempDir,
        crate::connection_registry::ConnectionAuthority,
        S3DiscoveryClient,
    ) {
        use crate::application_settings::{
            Addressing, ConnectionEndpoint, NativeSettings, RegionBinding, SettingsStartup,
        };
        use crate::connection_registry::{
            AccessIntent, ConnectionAuthority, ConnectionChangeIntent, CredentialSourceIntent,
            RegistryDerivedTarget,
        };
        let directory = tempfile::tempdir().unwrap();
        let SettingsStartup::FirstRun(settings) = NativeSettings::open(directory.path()).unwrap()
        else {
            panic!("expected empty settings");
        };
        let mut authority = ConnectionAuthority::new(settings);
        authority
            .apply(ConnectionChangeIntent::CreateConnection {
                expected_document_revision: 0,
                display_name: "Test".into(),
                presentation_order: 0,
                endpoint: ConnectionEndpoint::Custom {
                    base_url: endpoint.to_string(),
                    signing_region: "us-east-1".into(),
                    default_bucket_region: "us-east-1".into(),
                },
                addressing: Addressing::PathStyle,
                transport: TransportSecurity::HttpCleartext,
                credential_source: CredentialSourceIntent::Anonymous,
            })
            .unwrap();
        let connection = authority.snapshot().connections.remove(0);
        authority
            .apply(ConnectionChangeIntent::CreateMountedRoot {
                expected_document_revision: 1,
                connection_id: connection.connection_id.clone(),
                display_name: "Test".into(),
                bucket: "bucket".into(),
                prefix: String::new(),
                region_binding: RegionBinding::ConnectionDefault,
            })
            .unwrap();
        let mount_id = authority.snapshot().mounted_roots.remove(0).mount_id;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let lease = runtime
            .block_on(authority.acquire(AccessIntent {
                connection_id: connection.connection_id,
                connection_revision: connection.connection_revision,
                target: RegistryDerivedTarget::MountedRoot { mount_id },
            }))
            .unwrap();
        (
            directory,
            authority,
            S3DiscoveryClient::from_access_lease(Arc::new(lease)).unwrap(),
        )
    }

    #[test]
    fn remote_recognition_uses_declared_extensions_without_probing() {
        let declared = |pairs: &[(&str, &[&str])]| {
            RemoteRecognition::new(
                pairs
                    .iter()
                    .map(|(format, extensions)| {
                        (
                            (*format).to_owned(),
                            extensions.iter().map(|value| (*value).to_owned()).collect(),
                        )
                    })
                    .collect(),
            )
        };
        let parquet = declared(&[("parquet", &[".parquet", ".pq"])]);
        for name in ["sample.parquet", "UPPER.PARQUET", "short.pq"] {
            assert_eq!(
                parquet.recognize(name, WorkspaceStructuralKind::File),
                WorkspaceFormatRecognition::Candidate {
                    format_id: "parquet".into()
                },
                "{name}"
            );
        }
        assert_eq!(
            RemoteRecognition::default().recognize("sample.parquet", WorkspaceStructuralKind::File),
            WorkspaceFormatRecognition::NotTarget
        );
        assert_eq!(
            parquet.recognize("sample.json", WorkspaceStructuralKind::File),
            WorkspaceFormatRecognition::NotTarget
        );
        assert_eq!(
            parquet.recognize("table", WorkspaceStructuralKind::Directory),
            WorkspaceFormatRecognition::NotTarget
        );
        let rivals = declared(&[("parquet", &[".bin"]), ("csvProbe", &[".BIN"])]);
        assert!(matches!(
            rivals.recognize("data.bin", WorkspaceStructuralKind::File),
            WorkspaceFormatRecognition::Unavailable { .. }
        ));
    }

    #[test]
    fn passive_layout_catalog_does_not_change_the_file_recognition_version() {
        use prisena_format_plugin_host::{FormatCapabilitySupervisor, WorkerDescription};
        let catalog =
            FormatCapabilitySupervisor::new(WorkerDescription::unlocated()).recognition_catalog();
        let files = RemoteRecognition::new(BTreeMap::from([(
            "parquet".into(),
            BTreeSet::from([".parquet".into()]),
        )]));
        let version = files.rule_version();
        let with_layout = files.clone().with_directory_layout_rules(&catalog);
        assert_eq!(with_layout.rule_version(), version);
        assert_eq!(
            with_layout
                .directory_layout_catalog()
                .unwrap()
                .rule_version(),
            catalog.rule_version()
        );
        assert_eq!(
            with_layout.recognize("a.parquet", WorkspaceStructuralKind::File),
            files.recognize("a.parquet", WorkspaceStructuralKind::File)
        );
    }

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
    fn local_root_handoff_preserves_descriptor_and_rename_fence_through_detach() {
        let directory = tempfile::tempdir().unwrap();
        let selected = directory.path().join("selected");
        fs::create_dir(&selected).unwrap();
        let registry = SelectedWorkspaceRegistry::default();
        let root = registry.bind_local(selected.clone(), &Recognizer).unwrap();
        let BrowserRootSource::Local {
            handle,
            volume,
            recognizer,
        } = registry.browser_source(&root.root_id).unwrap()
        else {
            panic!("local native Root");
        };
        let BrowserRootSource::Local {
            handle: again,
            volume: same_volume,
            recognizer: same_recognizer,
        } = registry.browser_source(&root.root_id).unwrap()
        else {
            panic!("same local native Root");
        };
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
    fn s3_handoff_retains_exact_original_mounted_lease_after_detach() {
        let (_settings, _authority, client) = leased_client("http://127.0.0.1:9/".parse().unwrap());
        let original = client.mounted_access_lease().unwrap();
        let registry = SelectedWorkspaceRegistry::default();
        let root = bind_test_remote(&registry, client);
        let BrowserRootSource::S3 { lease, .. } = registry.browser_source(&root.root_id).unwrap()
        else {
            panic!("mounted S3 native Root");
        };
        assert!(Arc::ptr_eq(&original, &lease));
        assert!(registry.remove(&root.root_id).unwrap());
        assert!(registry.browser_source(&root.root_id).is_err());
        assert!(lease.authorize_request().is_ok());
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
