use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::application_settings::TransportSecurity;
use crate::remote_discovery::{
    RemoteDirectoryEntryKind, RemoteDiscoveryError, RemoteDiscoveryErrorCode, S3DiscoveryClient,
};
use crate::{SelectedHostError, SelectedHostErrorCode};

macro_rules! count_browser_io {
    ($op:ident) => {
        #[cfg(feature = "storage-browser-measurements")]
        prisena_format_plugin_host::storage_browser_measurements::record(
            prisena_format_plugin_host::storage_browser_measurements::Operation::$op,
        );
    };
}

const DEFAULT_WORKSPACE_PAGE_LIMIT: usize = 100;
const MAX_WORKSPACE_PAGE_LIMIT: usize = 500;
const MAX_DIRECTORY_SCAN_ENTRIES: usize = 10_000;
const MAX_VISIBLE_ENTRIES_PER_DIRECTORY: usize = 5_000;
const MAX_ACTIVE_CURSORS: usize = 1_024;
const MAX_CACHED_DIRECTORIES_PER_ROOT: usize = 256;
const MAX_CACHED_ENTRIES_PER_ROOT: usize = 20_000;
const MAX_RECOGNITION_ITEMS: usize = 64;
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

#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceEntryPage {
    #[schemars(regex = "prisena_model::wire::NON_EMPTY_PATTERN")]
    pub root_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(regex = "prisena_model::wire::NON_EMPTY_PATTERN")]
    pub parent_entry_id: Option<String>,
    pub generation: u64,
    pub items: Vec<WorkspaceEntry>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(regex = "prisena_model::wire::NON_EMPTY_PATTERN")]
    pub next_cursor: Option<String>,
    pub truncated: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceEntry {
    #[schemars(regex = "prisena_model::wire::NON_EMPTY_PATTERN")]
    pub entry_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(regex = "prisena_model::wire::NON_EMPTY_PATTERN")]
    pub parent_entry_id: Option<String>,
    pub structural_kind: WorkspaceStructuralKind,
    pub recognition: WorkspaceEntryRecognition,
    #[schemars(regex = "prisena_model::wire::NON_EMPTY_PATTERN")]
    pub name: String,
    pub relative_display_path: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum WorkspaceStructuralKind {
    Directory,
    File,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum WorkspaceEntryRecognition {
    Checking,
    Candidate {
        #[serde(rename = "targetKind")]
        target_kind: String,
    },
    NotTarget,
    Unavailable {
        #[schemars(regex = "prisena_model::wire::NON_EMPTY_PATTERN")]
        code: String,
        retryable: bool,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceEntryRecognitionBatch {
    #[schemars(regex = "prisena_model::wire::NON_EMPTY_PATTERN")]
    pub root_id: String,
    pub generation: u64,
    pub items: Vec<WorkspaceEntry>,
    pub remaining: usize,
}

struct EntryRecord {
    entry: WorkspaceEntry,
    relative_path: PathBuf,
}

pub(crate) struct ResolvedWorkspaceEntry {
    pub(crate) path: PathBuf,
    pub(crate) structural_kind: WorkspaceStructuralKind,
}

/// One contained object-store entry, named relative to the mounted prefix.
pub struct ResolvedRemoteEntry {
    pub relative_path: String,
    pub structural_kind: WorkspaceStructuralKind,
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
    Hdfs,
}

enum RootSource {
    Local {
        path: PathBuf,
        handle: Arc<prisena_format_plugin_host::root_handle::RootHandle>,
        volume: prisena_format_plugin_host::root_handle::VolumeFacts,
        recognizer: Arc<dyn BoundWorkspaceFormatRecognizer>,
    },
    Remote {
        client: Arc<S3DiscoveryClient>,
        runtime: RemoteRootRuntime,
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

/// Created lazily by a blocking listing, never while preparing a mount in an
/// async command. The shared RootSource keeps the same HTTP driver across pages.
#[derive(Default)]
struct RemoteRootRuntime(OnceLock<tokio::runtime::Runtime>);

impl RemoteRootRuntime {
    fn get(&self) -> Result<&tokio::runtime::Runtime, SelectedHostError> {
        if let Some(runtime) = self.0.get() {
            return Ok(runtime);
        }
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|_| {
                SelectedHostError::new(SelectedHostErrorCode::WorkerFailure, "workspace-runtime")
            })?;
        // The registry's operation slot serializes this initialization.
        Ok(self.0.get_or_init(|| runtime))
    }
}

impl Drop for RemoteRootRuntime {
    fn drop(&mut self) {
        if let Some(runtime) = self.0.take() {
            // Active operations retain the RootSource until their I/O returns.
            // Its last owner may nevertheless be an async caller; never perform
            // a blocking Runtime drop there (including unused/retired bindings).
            runtime.shutdown_background();
        }
    }
}

struct RootRecord {
    source: Arc<RootSource>,
    summary: WorkspaceRootSummary,
    generation: u64,
    root_listed: bool,
    browser_mount_activation: bool,
    hdfs_activation: Option<crate::workspace_browser::application::BoundHdfsActivationSeed>,
    entries: BTreeMap<String, EntryRecord>,
    cursors: BTreeMap<u64, CursorRecord>,
    listed_directories: BTreeSet<Option<String>>,
}

impl RootRecord {
    fn local_path(&self) -> Result<&Path, SelectedHostError> {
        match self.source.as_ref() {
            RootSource::Local { path, .. } => Ok(path),
            RootSource::Remote { .. } | RootSource::BrowserRemote { .. } => Err(
                SelectedHostError::new(SelectedHostErrorCode::InvalidAuthority, "workspace-root"),
            ),
        }
    }
}

struct CursorRecord {
    generation: u64,
    parent_entry_id: Option<String>,
    continuation: Continuation,
}

enum Continuation {
    Local(LocalDirectoryContinuation),
    Remote {
        relative_prefix: String,
        token: String,
    },
}

struct LocalDirectoryContinuation {
    root_path: PathBuf,
    directory_path: PathBuf,
    parent_relative: PathBuf,
    entries: fs::ReadDir,
    pending: Option<ScannedEntry>,
    inspected: usize,
    retained: usize,
}

struct ScannedEntry {
    name: String,
    relative_path: PathBuf,
    structural_kind: WorkspaceStructuralKind,
}

pub struct SelectedWorkspaceRegistry {
    // Lock order: Host windows -> Workbench -> root -> operation. These locks
    // protect only in-memory state; I/O, callbacks and resource drops run
    // outside them. An operation keeps its slot until its actual I/O drains,
    // including after remove/rebind, so stopping cannot create extra work.
    root: Mutex<Option<RootRecord>>,
    operation: Mutex<Option<Arc<AtomicBool>>>,
    operation_changed: Condvar,
    next_identity: AtomicU64,
}

impl Default for SelectedWorkspaceRegistry {
    fn default() -> Self {
        Self {
            root: Mutex::new(None),
            operation: Mutex::new(None),
            operation_changed: Condvar::new(),
            next_identity: AtomicU64::new(1),
        }
    }
}

/// Prepared outside the Host's windows lock; installation performs no I/O.
pub struct PreparedWorkspaceRoot {
    source: RootSource,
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
        let RootSource::BrowserRemote { facts, .. } = &self.source else {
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

struct WorkspaceOperation<'a> {
    registry: &'a SelectedWorkspaceRegistry,
    stop: Arc<AtomicBool>,
    root_id: String,
    generation: u64,
    source: Option<Arc<RootSource>>,
}

impl WorkspaceOperation<'_> {
    fn check_live(&self) -> Result<(), SelectedHostError> {
        if self.stop.load(Ordering::Acquire) {
            Err(SelectedHostError::new(
                SelectedHostErrorCode::OwnerMismatch,
                "workspace-generation",
            ))
        } else {
            Ok(())
        }
    }

    fn source(&self) -> &RootSource {
        self.source
            .as_deref()
            .expect("operation retains its source until drain")
    }
}

impl Drop for WorkspaceOperation<'_> {
    fn drop(&mut self) {
        // The blocking caller has returned and dropped its iterator.
        // Release the retained source before admitting another operation.
        drop(self.source.take());
        if let Ok(mut operation) = self.registry.operation.lock() {
            *operation = None;
            self.registry.operation_changed.notify_all();
        }
    }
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
            source: RootSource::Local {
                path,
                handle,
                volume,
                recognizer: bound,
            },
        })
    }

    /// Bind one Mounted Root: a contained bucket prefix listed through the
    /// engine-free discovery client. Listing and recognition run remote
    /// requests, so they must be called off the async runtime's threads.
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
        ))
    }

    pub fn prepare_remote(
        facts: RemoteRootFacts,
        display_name: String,
        display_path: String,
        client: Arc<S3DiscoveryClient>,
        recognition: RemoteRecognition,
    ) -> PreparedWorkspaceRoot {
        PreparedWorkspaceRoot {
            hdfs_activation: None,
            display_name,
            display_path,
            source: RootSource::Remote {
                client,
                runtime: RemoteRootRuntime::default(),
                facts,
                recognition,
            },
        }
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
            source: RootSource::BrowserRemote { facts, recognition },
        }
    }

    pub fn bind_prepared(
        &self,
        prepared: PreparedWorkspaceRoot,
    ) -> Result<WorkspaceRootSummary, SelectedHostError> {
        let (kind, remote) = match &prepared.source {
            RootSource::Local { .. } => (WorkspaceRootKind::LocalDirectory, None),
            RootSource::Remote { facts, .. } => {
                (WorkspaceRootKind::ObjectStore, Some(facts.clone()))
            }
            RootSource::BrowserRemote { facts, .. } => {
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
            root_listed: false,
            browser_mount_activation: !hdfs,
            hdfs_activation,
            entries: BTreeMap::new(),
            cursors: BTreeMap::new(),
            listed_directories: BTreeSet::new(),
        };
        let previous = {
            let mut root = lock(&self.root)?;
            self.request_stop()?;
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
            RootSource::Remote { facts, .. } | RootSource::BrowserRemote { facts, .. } => {
                Some(facts.clone())
            }
            RootSource::Local { .. } => None,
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
            RootSource::Local {
                handle,
                volume,
                recognizer,
                ..
            } => BrowserRootSource::Local {
                handle: handle.clone(),
                volume: *volume,
                recognizer: recognizer.clone(),
            },
            RootSource::Remote {
                client,
                recognition,
                ..
            } => BrowserRootSource::S3 {
                lease: client.mounted_access_lease().ok_or_else(|| {
                    SelectedHostError::new(
                        SelectedHostErrorCode::InvalidAuthority,
                        "workspace-lease",
                    )
                })?,
                recognition: recognition.clone(),
            },
            // The transport the Root was mounted with names its protocol.
            RootSource::BrowserRemote { facts, .. }
                if facts.transport == RemoteRootTransport::HdfsGssapiPrivacy =>
            {
                BrowserRootSource::Hdfs
            }
            RootSource::BrowserRemote { facts, recognition }
                if facts.transport == RemoteRootTransport::FtpsPinnedCertificate =>
            {
                BrowserRootSource::Ftps {
                    recognition: recognition.clone(),
                }
            }
            RootSource::BrowserRemote { recognition, .. } => BrowserRootSource::Sftp {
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

    pub fn list(
        &self,
        root_id: &str,
        parent_entry_id: Option<&str>,
        cursor: Option<&str>,
        requested_limit: Option<usize>,
    ) -> Result<WorkspaceEntryPage, SelectedHostError> {
        let limit = requested_limit
            .unwrap_or(DEFAULT_WORKSPACE_PAGE_LIMIT)
            .clamp(1, MAX_WORKSPACE_PAGE_LIMIT);
        let fresh_listing = cursor.is_none();
        let parent_key = parent_entry_id.map(str::to_owned);
        // Reserve one operation before moving any single-use continuation.
        // The slot remains occupied through stop/drain, even across rebind.
        let operation = self.reserve_operation(root_id, None)?;
        let (continuation, parent_relative) = {
            let mut state = lock(&self.root)?;
            let root = self.admit_operation(&mut state, &operation)?;
            if fresh_listing
                && !root.listed_directories.contains(&parent_key)
                && root.listed_directories.len() >= MAX_CACHED_DIRECTORIES_PER_ROOT
            {
                return Err(SelectedHostError::new(
                    SelectedHostErrorCode::CapacityExceeded,
                    "workspace-directories",
                ));
            }
            let parent_relative = workspace_relative_directory(root, parent_entry_id)?;
            let sequence = cursor
                .map(|cursor| {
                    let sequence = parse_cursor_sequence(cursor).ok_or_else(|| {
                        SelectedHostError::new(
                            SelectedHostErrorCode::OwnerMismatch,
                            "workspace-cursor",
                        )
                    })?;
                    root.cursors
                        .get(&sequence)
                        .filter(|record| {
                            record.generation == root.generation
                                && record.parent_entry_id.as_deref() == parent_entry_id
                        })
                        .ok_or_else(|| {
                            SelectedHostError::new(
                                SelectedHostErrorCode::OwnerMismatch,
                                "workspace-cursor",
                            )
                        })?;
                    Ok::<_, SelectedHostError>(sequence)
                })
                .transpose()?;
            let continuation = sequence
                .and_then(|sequence| root.cursors.remove(&sequence))
                .map(|record| record.continuation);
            (continuation, parent_relative)
        };
        operation.check_live()?;
        // Opening, advancing and dropping a ReadDir, remote retries and format
        // recognition never run under a Root or process/window state lock.
        let mut continuation = match continuation {
            Some(continuation) => continuation,
            None => match operation.source() {
                RootSource::Local { path, .. } => {
                    let directory = path.join(&parent_relative);
                    validate_workspace_directory(path, &directory)?;
                    operation.check_live()?;
                    count_browser_io!(DirectoryOpen);
                    let entries = fs::read_dir(&directory).map_err(|_| {
                        SelectedHostError::new(
                            SelectedHostErrorCode::InvalidAuthority,
                            "workspace-directory",
                        )
                    })?;
                    Continuation::Local(LocalDirectoryContinuation {
                        root_path: path.clone(),
                        directory_path: directory,
                        parent_relative,
                        entries,
                        pending: None,
                        inspected: 0,
                        retained: 0,
                    })
                }
                RootSource::Remote { .. } => Continuation::Remote {
                    relative_prefix: parent_relative.to_string_lossy().into_owned(),
                    token: String::new(),
                },
                // Only the opt-in Storage Browser lists an SFTP Root.
                RootSource::BrowserRemote { .. } => {
                    return Err(SelectedHostError::new(
                        SelectedHostErrorCode::InvalidAuthority,
                        "workspace-root",
                    ));
                }
            },
        };
        let scanned = match &mut continuation {
            Continuation::Local(local) => scan_local_directory_page(local, limit, &operation),
            Continuation::Remote {
                relative_prefix,
                token,
            } => {
                let RootSource::Remote {
                    client, runtime, ..
                } = operation.source()
                else {
                    return Err(SelectedHostError::new(
                        SelectedHostErrorCode::InvalidAuthority,
                        "workspace-root",
                    ));
                };
                runtime
                    .get()?
                    .block_on(client.list_directory_until_stopped(
                        relative_prefix,
                        limit,
                        (!token.is_empty()).then_some(token.as_str()),
                        &|| operation.stop.load(Ordering::Acquire),
                    ))
                    .map_err(remote_listing_error)
                    .map(|page| {
                        let entries = page
                            .entries
                            .into_iter()
                            .map(|entry| ScannedEntry {
                                name: entry.name,
                                relative_path: PathBuf::from(entry.relative_path),
                                structural_kind: match entry.kind {
                                    RemoteDirectoryEntryKind::Directory => {
                                        WorkspaceStructuralKind::Directory
                                    }
                                    RemoteDirectoryEntryKind::File => WorkspaceStructuralKind::File,
                                },
                            })
                            .collect::<Vec<_>>();
                        match page.continuation_token {
                            Some(next) => {
                                *token = next;
                                (entries, true, false)
                            }
                            None => (entries, false, false),
                        }
                    })
            }
        };
        // Keep discarded iterators alive until the commit lock is released.
        let mut discarded_cursors = Vec::new();
        let mut state = lock(&self.root)?;
        let root = self.admit_operation(&mut state, &operation)?;
        let (mut entries, mut has_more, mut truncated) = scanned?;
        if fresh_listing {
            if parent_entry_id.is_none() {
                if root.root_listed {
                    root.generation = root.generation.checked_add(1).ok_or_else(|| {
                        SelectedHostError::new(
                            SelectedHostErrorCode::CapacityExceeded,
                            "workspace-generation",
                        )
                    })?;
                } else {
                    root.root_listed = true;
                }
            }
            discarded_cursors = remove_listing_descendants(root, parent_entry_id);
            root.listed_directories.insert(parent_key);
        }
        truncate_to_cache_capacity(
            &mut entries,
            root.entries.len(),
            &mut has_more,
            &mut truncated,
        );
        let mut items = Vec::with_capacity(entries.len());
        for entry in entries {
            let entry_id = self.mint("entry")?;
            let item = WorkspaceEntry {
                entry_id: entry_id.clone(),
                parent_entry_id: parent_entry_id.map(str::to_owned),
                structural_kind: entry.structural_kind,
                recognition: WorkspaceEntryRecognition::Checking,
                name: entry.name,
                relative_display_path: entry.relative_path.to_string_lossy().into_owned(),
            };
            root.entries.insert(
                entry_id,
                EntryRecord {
                    entry: item.clone(),
                    relative_path: entry.relative_path,
                },
            );
            items.push(item);
        }
        let next_cursor = if has_more {
            while root.cursors.len() >= MAX_ACTIVE_CURSORS {
                if let Some((_, cursor)) = root.cursors.pop_first() {
                    discarded_cursors.push(cursor);
                }
            }
            let sequence = self.next_sequence()?;
            let next = format!("cursor-{sequence}");
            root.cursors.insert(
                sequence,
                CursorRecord {
                    generation: root.generation,
                    parent_entry_id: parent_entry_id.map(str::to_owned),
                    continuation,
                },
            );
            Some(next)
        } else {
            None
        };
        Ok(WorkspaceEntryPage {
            root_id: root_id.into(),
            parent_entry_id: parent_entry_id.map(str::to_owned),
            generation: root.generation,
            items,
            next_cursor,
            truncated,
        })
    }

    pub fn recognize(
        &self,
        root_id: &str,
        generation: u64,
        limit: Option<usize>,
    ) -> Result<WorkspaceEntryRecognitionBatch, SelectedHostError> {
        let limit = limit.unwrap_or(16).clamp(1, MAX_RECOGNITION_ITEMS);
        let operation = self.reserve_operation(root_id, Some(generation))?;
        let pending = {
            let mut state = lock(&self.root)?;
            let root = self.admit_operation(&mut state, &operation)?;
            root.entries
                .iter()
                .filter(|(_, record)| {
                    record.entry.recognition == WorkspaceEntryRecognition::Checking
                })
                .map(|(id, record)| {
                    (
                        id.clone(),
                        record.relative_path.clone(),
                        record.entry.structural_kind,
                    )
                })
                .take(limit)
                .collect::<Vec<_>>()
        };
        let mut recognized_items = Vec::with_capacity(pending.len());
        for (entry_id, relative_path, structural_kind) in pending {
            operation.check_live()?;
            let recognized = match operation.source() {
                RootSource::Local { recognizer, .. } => recognizer.recognize(&relative_path),
                RootSource::Remote { recognition, .. }
                | RootSource::BrowserRemote { recognition, .. } => {
                    recognition.recognize(&relative_path.to_string_lossy(), structural_kind)
                }
            };
            let recognition = match recognized {
                WorkspaceFormatRecognition::NotTarget => WorkspaceEntryRecognition::NotTarget,
                WorkspaceFormatRecognition::Candidate { format_id } => {
                    WorkspaceEntryRecognition::Candidate {
                        target_kind: format_id,
                    }
                }
                WorkspaceFormatRecognition::Unavailable { code, retryable } => {
                    WorkspaceEntryRecognition::Unavailable { code, retryable }
                }
            };
            recognized_items.push((entry_id, recognition));
        }
        let mut state = lock(&self.root)?;
        let root = self.admit_operation(&mut state, &operation)?;
        let mut items = Vec::with_capacity(recognized_items.len());
        for (entry_id, recognition) in recognized_items {
            if let Some(record) = root.entries.get_mut(&entry_id) {
                record.entry.recognition = recognition;
                items.push(record.entry.clone());
            }
        }
        let remaining = root
            .entries
            .values()
            .filter(|record| record.entry.recognition == WorkspaceEntryRecognition::Checking)
            .count();
        Ok(WorkspaceEntryRecognitionBatch {
            root_id: root_id.into(),
            generation,
            items,
            remaining,
        })
    }

    pub fn remove(&self, root_id: &str) -> Result<bool, SelectedHostError> {
        Ok(self.detach(root_id)?.is_some())
    }

    /// Detach under the Host ownership lock, then drop the returned resources
    /// after releasing it. The active operation owns its own source until drain.
    pub fn detach(
        &self,
        root_id: &str,
    ) -> Result<Option<DetachedWorkspaceRoot>, SelectedHostError> {
        let mut root = lock(&self.root)?;
        if root
            .as_ref()
            .is_some_and(|root| root.summary.root_id == root_id)
        {
            self.request_stop()?;
            Ok(root
                .take()
                .map(|root| DetachedWorkspaceRoot { _root: root }))
        } else {
            Ok(None)
        }
    }

    /// Resolve an actual listed local directory for an explicit native metadata
    /// chooser. The Workspace Root itself has no invented child Entry identity.
    /// Re-run this check after the dialog, immediately before source acceptance.
    pub fn resolve_local_picker_directory(
        &self,
        root_id: &str,
        entry_id: &str,
        generation: u64,
    ) -> Result<PathBuf, SelectedHostError> {
        let state = lock(&self.root)?;
        let root = state
            .as_ref()
            .filter(|root| root.summary.root_id == root_id && root.generation == generation)
            .ok_or_else(|| {
                SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "workspace-generation")
            })?;
        let base = root.local_path()?.to_path_buf();
        let record = root
            .entries
            .get(entry_id)
            .filter(|record| record.entry.structural_kind == WorkspaceStructuralKind::Directory)
            .ok_or_else(|| {
                SelectedHostError::new(
                    SelectedHostErrorCode::InvalidAuthority,
                    "workspace-table-root",
                )
            })?;
        let path = base.join(&record.relative_path);
        drop(state);
        if !path.starts_with(&base) || path == base {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidAuthority,
                "workspace-table-root",
            ));
        }
        prisena_format_plugin_host::open_without_links(&path, true).map_err(|_| {
            SelectedHostError::new(
                SelectedHostErrorCode::InvalidAuthority,
                "workspace-table-root",
            )
        })?;
        self.validate_reference(root_id, generation, Some(entry_id))?;
        Ok(path)
    }

    pub(crate) fn resolve_entry(
        &self,
        root_id: &str,
        entry_id: &str,
    ) -> Result<ResolvedWorkspaceEntry, SelectedHostError> {
        let state = lock(&self.root)?;
        let root = state.as_ref().ok_or_else(|| {
            SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "workspace-root")
        })?;
        if root.summary.root_id != root_id {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::OwnerMismatch,
                "workspace-root",
            ));
        }
        let record = root.entries.get(entry_id).ok_or_else(|| {
            SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "workspace-entry")
        })?;
        let root_path = root.local_path()?.to_path_buf();
        let expected = root_path.join(&record.relative_path);
        let structural_kind = record.entry.structural_kind;
        let generation = root.generation;
        drop(state);
        count_browser_io!(Stat);
        let metadata = fs::symlink_metadata(&expected).map_err(|_| {
            SelectedHostError::new(SelectedHostErrorCode::InvalidAuthority, "workspace-entry")
        })?;
        let valid_kind = match structural_kind {
            WorkspaceStructuralKind::Directory => metadata.is_dir(),
            WorkspaceStructuralKind::File => metadata.is_file(),
        };
        let canonical = expected.canonicalize().map_err(|_| {
            SelectedHostError::new(SelectedHostErrorCode::InvalidAuthority, "workspace-entry")
        })?;
        if metadata.file_type().is_symlink()
            || !valid_kind
            || canonical != expected
            || !canonical.starts_with(&root_path)
        {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidAuthority,
                "workspace-entry",
            ));
        }
        self.validate_reference(root_id, generation, Some(entry_id))?;
        Ok(ResolvedWorkspaceEntry {
            path: canonical,
            structural_kind,
        })
    }

    /// One listed entry of an object-store Root as the Worker addresses it:
    /// a key or a prefix relative to the mounted prefix.
    pub fn resolve_remote_entry(
        &self,
        root_id: &str,
        entry_id: &str,
    ) -> Result<ResolvedRemoteEntry, SelectedHostError> {
        let root = lock(&self.root)?;
        let root = root
            .as_ref()
            .filter(|root| root.summary.root_id == root_id)
            .ok_or_else(|| {
                SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "workspace-root")
            })?;
        if !matches!(root.source.as_ref(), RootSource::Remote { .. }) {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidAuthority,
                "workspace-root",
            ));
        }
        let record = root.entries.get(entry_id).ok_or_else(|| {
            SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "workspace-entry")
        })?;
        Ok(ResolvedRemoteEntry {
            relative_path: record.relative_path.to_string_lossy().into_owned(),
            structural_kind: record.entry.structural_kind,
        })
    }

    fn mint(&self, prefix: &str) -> Result<String, SelectedHostError> {
        Ok(format!("{prefix}-{}", self.next_sequence()?))
    }

    fn validate_reference(
        &self,
        root_id: &str,
        generation: u64,
        entry_id: Option<&str>,
    ) -> Result<(), SelectedHostError> {
        if lock(&self.root)?.as_ref().is_some_and(|root| {
            root.summary.root_id == root_id
                && root.generation == generation
                && entry_id.is_none_or(|id| root.entries.contains_key(id))
        }) {
            Ok(())
        } else {
            Err(SelectedHostError::new(
                SelectedHostErrorCode::OwnerMismatch,
                "workspace-generation",
            ))
        }
    }

    fn reserve_operation(
        &self,
        root_id: &str,
        generation: Option<u64>,
    ) -> Result<WorkspaceOperation<'_>, SelectedHostError> {
        loop {
            let state = lock(&self.root)?;
            let root = state
                .as_ref()
                .filter(|root| {
                    root.summary.root_id == root_id
                        && generation.is_none_or(|generation| root.generation == generation)
                })
                .ok_or_else(|| {
                    SelectedHostError::new(
                        SelectedHostErrorCode::OwnerMismatch,
                        "workspace-generation",
                    )
                })?;
            let mut active = lock(&self.operation)?;
            if active.is_none() {
                let stop = Arc::new(AtomicBool::new(false));
                *active = Some(Arc::clone(&stop));
                return Ok(WorkspaceOperation {
                    registry: self,
                    stop,
                    root_id: root.summary.root_id.clone(),
                    generation: root.generation,
                    source: Some(Arc::clone(&root.source)),
                });
            }
            // Preserve serialization of pages/recognition without holding any
            // state lock during the wait. Remove/rebind also wakes queued work
            // so it can reject its old Root identity without waiting for I/O.
            drop(state);
            drop(self.operation_changed.wait(active).map_err(|_| {
                SelectedHostError::new(SelectedHostErrorCode::WorkerFailure, "workspace-operation")
            })?);
        }
    }

    fn request_stop(&self) -> Result<(), SelectedHostError> {
        if let Some(stop) = lock(&self.operation)?.as_ref() {
            stop.store(true, Ordering::Release);
        }
        self.operation_changed.notify_all();
        Ok(())
    }

    fn admit_operation<'a>(
        &self,
        state: &'a mut Option<RootRecord>,
        operation: &WorkspaceOperation<'_>,
    ) -> Result<&'a mut RootRecord, SelectedHostError> {
        operation.check_live()?;
        if !lock(&self.operation)?
            .as_ref()
            .is_some_and(|active| Arc::ptr_eq(active, &operation.stop))
        {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::OwnerMismatch,
                "workspace-operation",
            ));
        }
        let root = state
            .as_mut()
            .filter(|root| {
                root.summary.root_id == operation.root_id && root.generation == operation.generation
            })
            .ok_or_else(|| {
                SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "workspace-generation")
            })?;
        if let RootSource::Remote { client, .. } = operation.source()
            && !client.admit_completion()
        {
            operation.stop.store(true, Ordering::Release);
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::PermissionDenied,
                "workspace-remote",
            ));
        }
        Ok(root)
    }

    fn next_sequence(&self) -> Result<u64, SelectedHostError> {
        self.next_identity
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |current| {
                current.checked_add(1)
            })
            .map_err(|_| {
                SelectedHostError::new(SelectedHostErrorCode::CapacityExceeded, "workspace-id")
            })
    }
}

fn parse_cursor_sequence(value: &str) -> Option<u64> {
    let sequence = value.strip_prefix("cursor-")?.parse::<u64>().ok()?;
    (sequence > 0 && value == format!("cursor-{sequence}")).then_some(sequence)
}

fn workspace_relative_directory(
    root: &RootRecord,
    parent_entry_id: Option<&str>,
) -> Result<PathBuf, SelectedHostError> {
    match parent_entry_id {
        Some(parent) => {
            let record = root.entries.get(parent).ok_or_else(|| {
                SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "workspace-entry")
            })?;
            if record.entry.structural_kind != WorkspaceStructuralKind::Directory {
                return Err(SelectedHostError::new(
                    SelectedHostErrorCode::InvalidAuthority,
                    "workspace-entry",
                ));
            }
            Ok(record.relative_path.clone())
        }
        None => Ok(PathBuf::new()),
    }
}

/// Which host error one failed remote listing or probe becomes. The code
/// names the scope that failed; the discovery module's sanitized code is the
/// only detail carried.
fn remote_listing_error(error: RemoteDiscoveryError) -> SelectedHostError {
    let code = match error.code() {
        RemoteDiscoveryErrorCode::InvalidRequest => SelectedHostErrorCode::InvalidIdentity,
        RemoteDiscoveryErrorCode::CredentialUnavailable
        | RemoteDiscoveryErrorCode::Unauthorized
        | RemoteDiscoveryErrorCode::Revoked
        | RemoteDiscoveryErrorCode::Expired => SelectedHostErrorCode::PermissionDenied,
        RemoteDiscoveryErrorCode::NotFound => SelectedHostErrorCode::ReferenceNotFound,
        RemoteDiscoveryErrorCode::EndpointUnavailable
        | RemoteDiscoveryErrorCode::Throttled
        | RemoteDiscoveryErrorCode::OperationExpired => SelectedHostErrorCode::WorkerFailure,
        RemoteDiscoveryErrorCode::ProtocolViolation
        | RemoteDiscoveryErrorCode::ResponseTooLarge
        | RemoteDiscoveryErrorCode::Unsupported => SelectedHostErrorCode::InvalidCatalog,
    };
    SelectedHostError::new(code, "workspace-remote")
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

fn validate_workspace_directory(root: &Path, directory: &Path) -> Result<(), SelectedHostError> {
    count_browser_io!(Stat);
    let metadata = fs::symlink_metadata(directory).map_err(|_| {
        SelectedHostError::new(
            SelectedHostErrorCode::InvalidAuthority,
            "workspace-directory",
        )
    })?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Err(SelectedHostError::new(
            SelectedHostErrorCode::InvalidAuthority,
            "workspace-directory",
        ));
    }
    let canonical = directory.canonicalize().map_err(|_| {
        SelectedHostError::new(
            SelectedHostErrorCode::InvalidAuthority,
            "workspace-directory",
        )
    })?;
    if canonical != directory || !canonical.starts_with(root) {
        return Err(SelectedHostError::new(
            SelectedHostErrorCode::InvalidAuthority,
            "workspace-directory",
        ));
    }
    Ok(())
}

fn remove_listing_descendants(
    root: &mut RootRecord,
    parent_entry_id: Option<&str>,
) -> Vec<CursorRecord> {
    let mut removed = root
        .entries
        .iter()
        .filter(|(_, record)| record.entry.parent_entry_id.as_deref() == parent_entry_id)
        .map(|(entry_id, _)| entry_id.clone())
        .collect::<std::collections::BTreeSet<_>>();
    loop {
        let before = removed.len();
        for (entry_id, record) in &root.entries {
            if record
                .entry
                .parent_entry_id
                .as_ref()
                .is_some_and(|parent| removed.contains(parent))
            {
                removed.insert(entry_id.clone());
            }
        }
        if removed.len() == before {
            break;
        }
    }
    root.entries
        .retain(|entry_id, _| !removed.contains(entry_id));
    let discarded = root
        .cursors
        .extract_if(.., |_, cursor| {
            cursor.parent_entry_id.as_deref() == parent_entry_id
                || cursor
                    .parent_entry_id
                    .as_ref()
                    .is_some_and(|parent| removed.contains(parent))
        })
        .map(|(_, cursor)| cursor)
        .collect();
    root.listed_directories.retain(|listed| {
        listed
            .as_ref()
            .is_none_or(|parent| !removed.contains(parent))
    });
    discarded
}

fn truncate_to_cache_capacity<T>(
    entries: &mut Vec<T>,
    retained: usize,
    has_more: &mut bool,
    truncated: &mut bool,
) {
    let available = MAX_CACHED_ENTRIES_PER_ROOT.saturating_sub(retained);
    if entries.len() > available {
        entries.truncate(available);
        *has_more = false;
        *truncated = true;
    } else if *has_more && entries.len() == available {
        *has_more = false;
        *truncated = true;
    }
}

fn scan_local_directory_page(
    continuation: &mut LocalDirectoryContinuation,
    limit: usize,
    operation: &WorkspaceOperation<'_>,
) -> Result<(Vec<ScannedEntry>, bool, bool), SelectedHostError> {
    operation.check_live()?;
    validate_workspace_directory(&continuation.root_path, &continuation.directory_path)?;
    let mut entries = Vec::with_capacity(limit);
    let mut truncated = false;
    while entries.len() < limit && continuation.retained < MAX_VISIBLE_ENTRIES_PER_DIRECTORY {
        let Some(entry) = next_local_structural_entry(continuation, &mut truncated, operation)?
        else {
            return Ok((entries, false, truncated));
        };
        continuation.retained += 1;
        entries.push(entry);
    }
    if continuation.retained >= MAX_VISIBLE_ENTRIES_PER_DIRECTORY
        || continuation.inspected >= MAX_DIRECTORY_SCAN_ENTRIES
    {
        return Ok((entries, false, true));
    }
    continuation.pending = next_local_structural_entry(continuation, &mut truncated, operation)?;
    Ok((entries, continuation.pending.is_some(), truncated))
}

fn next_local_structural_entry(
    continuation: &mut LocalDirectoryContinuation,
    truncated: &mut bool,
    operation: &WorkspaceOperation<'_>,
) -> Result<Option<ScannedEntry>, SelectedHostError> {
    operation.check_live()?;
    if let Some(entry) = continuation.pending.take() {
        return Ok(Some(entry));
    }
    loop {
        operation.check_live()?;
        if continuation.inspected >= MAX_DIRECTORY_SCAN_ENTRIES {
            *truncated = true;
            return Ok(None);
        }
        count_browser_io!(ReadCall);
        let Some(entry) = continuation.entries.next() else {
            return Ok(None);
        };
        count_browser_io!(Entry);
        continuation.inspected += 1;
        let Ok(entry) = entry else { continue };
        count_browser_io!(TypeQuery);
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_symlink() || (!file_type.is_file() && !file_type.is_dir()) {
            continue;
        }
        let file_name = entry.file_name();
        let relative_path = continuation.parent_relative.join(&file_name);
        return Ok(Some(ScannedEntry {
            name: file_name.to_string_lossy().into_owned(),
            relative_path,
            structural_kind: if file_type.is_dir() {
                WorkspaceStructuralKind::Directory
            } else {
                WorkspaceStructuralKind::File
            },
        }));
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
    use std::io::{Read, Write};
    use std::sync::mpsc;
    use std::time::Duration;

    struct BlockedEndpoint {
        url: url::Url,
        request: mpsc::Receiver<()>,
        release: mpsc::Sender<()>,
        finish: mpsc::Sender<()>,
        server: Option<std::thread::JoinHandle<usize>>,
    }

    impl BlockedEndpoint {
        fn new(first_page: Option<&'static str>, status: u16, body: &'static str) -> Self {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let url = format!("http://{}/", listener.local_addr().unwrap())
                .parse()
                .unwrap();
            let (entered, request) = mpsc::channel();
            let (release, response) = mpsc::channel();
            let (finish, finished) = mpsc::channel();
            listener.set_nonblocking(true).unwrap();
            let server = std::thread::spawn(move || {
                let mut count = 0;
                loop {
                    if !matches!(finished.try_recv(), Err(mpsc::TryRecvError::Empty)) {
                        return count;
                    }
                    let (mut stream, _) = match listener.accept() {
                        Ok(socket) => socket,
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                            std::thread::sleep(Duration::from_millis(2));
                            continue;
                        }
                        Err(error) => panic!("test endpoint accept failed: {error}"),
                    };
                    stream.set_nonblocking(false).unwrap();
                    stream
                        .set_read_timeout(Some(Duration::from_secs(5)))
                        .unwrap();
                    let mut headers = Vec::new();
                    let mut byte = [0];
                    while !headers.ends_with(b"\r\n\r\n") {
                        stream.read_exact(&mut byte).unwrap();
                        headers.push(byte[0]);
                        assert!(headers.len() < 16_384);
                    }
                    count += 1;
                    let (status, body) = if let (1, Some(first_page)) = (count, first_page) {
                        (200, first_page)
                    } else {
                        if count == 1 + usize::from(first_page.is_some()) {
                            entered.send(()).unwrap();
                            response.recv_timeout(Duration::from_secs(10)).unwrap();
                        }
                        (status, body)
                    };
                    write!(stream, "HTTP/1.1 {status} Test\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
                }
            });
            Self {
                url,
                request,
                release,
                finish,
                server: Some(server),
            }
        }

        fn finish(mut self) -> usize {
            self.finish.send(()).unwrap();
            self.server.take().unwrap().join().unwrap()
        }
    }

    impl Drop for BlockedEndpoint {
        fn drop(&mut self) {
            let _ = self.release.send(());
            let _ = self.finish.send(());
            if let Some(server) = self.server.take() {
                let _ = server.join();
            }
        }
    }

    const OBJECT_PAGE: &str = "<ListBucketResult><IsTruncated>false</IsTruncated><Contents><Key>part.parquet</Key></Contents></ListBucketResult>";

    #[test]
    fn review_local_prepare_keeps_legacy_recognizer_error_subject() {
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/wp7-checks");
        fs::create_dir_all(&fixtures).unwrap();
        let directory = tempfile::tempdir_in(fixtures).unwrap();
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
    fn remote_pages_reuse_one_keep_alive_connection() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap())
            .parse()
            .unwrap();
        let registry = SelectedWorkspaceRegistry::default();
        let root = bind_test_remote(
            &registry,
            S3DiscoveryClient::for_test(url, Some("bucket"), ""),
        );
        let stop = Arc::new(AtomicBool::new(false));
        let finished = Arc::clone(&stop);
        let server = std::thread::spawn(move || {
            // A regression that opens a second connection while the first
            // stays open would leave this one-connection server reading the
            // first forever; the deadline drops the listener so the client
            // fails instead of hanging.
            let deadline = std::time::Instant::now() + Duration::from_secs(10);
            let live = || !finished.load(Ordering::Acquire) && std::time::Instant::now() < deadline;
            let mut accepts = 0;
            let mut requests = 0;
            while live() {
                let (mut stream, _) = match listener.accept() {
                    Ok(stream) => stream,
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(2));
                        continue;
                    }
                    Err(error) => panic!("test endpoint accept failed: {error}"),
                };
                accepts += 1;
                stream.set_nonblocking(false).unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_millis(100)))
                    .unwrap();
                let mut headers = Vec::new();
                let mut byte = [0];
                while live() {
                    match stream.read(&mut byte) {
                        Ok(0) => break,
                        Ok(_) => headers.push(byte[0]),
                        Err(error)
                            if matches!(
                                error.kind(),
                                std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                            ) =>
                        {
                            continue;
                        }
                        Err(error) if error.kind() == std::io::ErrorKind::ConnectionReset => break,
                        Err(error) => panic!("test endpoint read failed: {error}"),
                    }
                    assert!(headers.len() < 16_384);
                    if !headers.ends_with(b"\r\n\r\n") {
                        continue;
                    }
                    requests += 1;
                    let body = if requests == 1 {
                        "<ListBucketResult><IsTruncated>true</IsTruncated><NextContinuationToken>next</NextContinuationToken><Contents><Key>first.parquet</Key></Contents></ListBucketResult>"
                    } else {
                        OBJECT_PAGE
                    };
                    write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: keep-alive\r\n\r\n{body}", body.len()).unwrap();
                    headers.clear();
                    if requests == 2 {
                        return accepts;
                    }
                }
            }
            accepts
        });
        let pages = (|| -> Result<_, SelectedHostError> {
            let first = registry.list(&root.root_id, None, None, None)?;
            let second = registry.list(&root.root_id, None, first.next_cursor.as_deref(), None)?;
            Ok((first, second))
        })();
        stop.store(true, Ordering::Release);
        let accepts = server.join().unwrap();
        let (first, second) = pages.unwrap();
        assert_eq!(first.items[0].name, "first.parquet");
        assert_eq!(second.items[0].name, "part.parquet");
        assert_eq!(accepts, 1, "one Root lost its HTTP pool between pages");
        // Both unused preparations and an initialized Root may be dropped by
        // an async caller; runtime cleanup must never panic there.
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let prepared = SelectedWorkspaceRegistry::prepare_remote(
                root.remote.clone().unwrap(),
                root.display_name.clone(),
                root.display_path.clone(),
                Arc::new(S3DiscoveryClient::for_test(
                    "http://127.0.0.1:9".parse().unwrap(),
                    Some("bucket"),
                    "",
                )),
                RemoteRecognition::default(),
            );
            drop(prepared);
            assert!(registry.remove(&root.root_id).unwrap());
        });
    }

    #[test]
    fn root_path_authorization_survives_refresh_but_refuses_rebinding() {
        let directory = tempfile::tempdir().unwrap();
        let registry = SelectedWorkspaceRegistry::default();
        let root = registry
            .bind_local(directory.path().to_owned(), &Recognizer)
            .unwrap();
        let first = registry.list(&root.root_id, None, None, None).unwrap();
        let path = registry
            .authorized_local_root_path_checked(&root.root_id, |path| {
                assert_eq!(path, directory.path().canonicalize().unwrap());
                let refreshed = registry.list(&root.root_id, None, None, None)?;
                assert_eq!(refreshed.generation, first.generation + 1);
                Ok(())
            })
            .unwrap();
        assert_eq!(path, directory.path().canonicalize().unwrap());
        let rebound = registry
            .authorized_local_root_path_checked(&root.root_id, |_| {
                registry.bind_local(directory.path().to_owned(), &Recognizer)?;
                Ok(())
            })
            .unwrap_err();
        assert_eq!(rebound.code, SelectedHostErrorCode::OwnerMismatch);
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

    #[test]
    fn slow_listing_does_not_block_current_or_remove() {
        let endpoint = BlockedEndpoint::new(None, 200, OBJECT_PAGE);
        let process = Arc::new(crate::ProcessWorkbenchRuntime::default());
        let workbench = Arc::new(process.create_workbench("slow").unwrap());
        let root = bind_test_remote(
            workbench.workspace(),
            S3DiscoveryClient::for_test(endpoint.url.clone(), Some("bucket"), ""),
        );
        let listing_workbench = Arc::clone(&workbench);
        let root_id = root.root_id.clone();
        let listing = std::thread::spawn(move || {
            listing_workbench
                .workspace()
                .list(&root_id, None, None, None)
        });
        endpoint
            .request
            .recv_timeout(Duration::from_secs(5))
            .unwrap();
        let (returned, result) = mpsc::channel();
        let action_workbench = Arc::clone(&workbench);
        let action = std::thread::spawn(move || {
            let peer = process.create_workbench("peer").unwrap();
            assert!(peer.workspace().current().unwrap().is_none());
            let current = action_workbench.workspace().current().unwrap();
            let removed = action_workbench.workspace().remove(&root.root_id).unwrap();
            returned.send((current, removed)).unwrap();
        });
        let responsive = result.recv_timeout(Duration::from_secs(1));
        endpoint.release.send(()).unwrap();
        let listing_result = listing.join().unwrap();
        assert_eq!(endpoint.finish(), 1);
        action.join().unwrap();
        assert!(responsive.is_ok(), "current/remove waited for listing I/O");
        assert!(responsive.unwrap().1);
        assert!(listing_result.is_err(), "removed Root admitted a late page");
        assert!(workbench.workspace().current().unwrap().is_none());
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
    fn revoked_listing_does_not_publish_entries_or_cache() {
        let endpoint = BlockedEndpoint::new(None, 200, OBJECT_PAGE);
        let (_settings, mut authority, client) = leased_client(endpoint.url.clone());
        let registry = Arc::new(SelectedWorkspaceRegistry::default());
        let root = bind_test_remote(&registry, client);
        let listing_registry = Arc::clone(&registry);
        let listing =
            std::thread::spawn(move || listing_registry.list(&root.root_id, None, None, None));
        endpoint
            .request
            .recv_timeout(Duration::from_secs(5))
            .unwrap();
        authority.reset_settings(2).unwrap();
        endpoint.release.send(()).unwrap();
        let outcome = listing.join().unwrap();
        assert_eq!(endpoint.finish(), 1);
        let state = registry.root.lock().unwrap();
        let root = state.as_ref().unwrap();
        assert!(
            root.entries.is_empty(),
            "revoked response populated entries"
        );
        assert!(root.cursors.is_empty());
        assert!(root.listed_directories.is_empty());
        assert!(!root.root_listed);
        assert_eq!(
            outcome.unwrap_err().code,
            SelectedHostErrorCode::PermissionDenied
        );
    }

    #[test]
    fn remove_stops_retries_and_holds_the_slot_until_drain() {
        let endpoint = BlockedEndpoint::new(None, 503, "");
        let registry = Arc::new(SelectedWorkspaceRegistry::default());
        let root = bind_test_remote(
            &registry,
            S3DiscoveryClient::for_test(endpoint.url.clone(), Some("bucket"), ""),
        );
        let listing_registry = Arc::clone(&registry);
        let listing =
            std::thread::spawn(move || listing_registry.list(&root.root_id, None, None, None));
        endpoint
            .request
            .recv_timeout(Duration::from_secs(5))
            .unwrap();
        let old_root = registry.current().unwrap().unwrap();
        registry.remove(&old_root.root_id).unwrap();
        let directory = tempfile::tempdir().unwrap();
        fs::write(directory.path().join("new.test"), b"new").unwrap();
        let rebound = registry
            .bind_local(directory.path().to_owned(), &Recognizer)
            .unwrap();
        assert_ne!(rebound.root_id, old_root.root_id);
        let next_registry = Arc::clone(&registry);
        let next_id = rebound.root_id.clone();
        let (sent, queued_result) = mpsc::channel();
        let next_listing = std::thread::spawn(move || {
            sent.send(next_registry.list(&next_id, None, None, None))
                .unwrap();
        });
        assert!(
            queued_result
                .recv_timeout(Duration::from_millis(100))
                .is_err(),
            "replacement dispatched before drain"
        );
        assert!(
            registry.operation.lock().unwrap().is_some(),
            "stop released undrained work"
        );
        endpoint.release.send(()).unwrap();
        let outcome = listing.join().unwrap();
        assert_eq!(endpoint.finish(), 1, "stop dispatched another HTTP attempt");
        assert_eq!(
            outcome.unwrap_err().code,
            SelectedHostErrorCode::OwnerMismatch
        );
        let page = queued_result
            .recv_timeout(Duration::from_secs(5))
            .unwrap()
            .unwrap();
        next_listing.join().unwrap();
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].name, "new.test");
        assert_eq!(page.generation, 1);
    }

    #[test]
    fn revoked_refresh_preserves_the_committed_page_and_cursor() {
        const FIRST: &str = "<ListBucketResult><IsTruncated>true</IsTruncated><NextContinuationToken>next</NextContinuationToken><Contents><Key>old.parquet</Key></Contents></ListBucketResult>";
        let endpoint = BlockedEndpoint::new(Some(FIRST), 200, OBJECT_PAGE);
        let (_settings, mut authority, client) = leased_client(endpoint.url.clone());
        let registry = Arc::new(SelectedWorkspaceRegistry::default());
        let root = bind_test_remote(&registry, client);
        let first = registry.list(&root.root_id, None, None, None).unwrap();
        let cursor = parse_cursor_sequence(first.next_cursor.as_ref().unwrap()).unwrap();
        let listing_registry = Arc::clone(&registry);
        let listing =
            std::thread::spawn(move || listing_registry.list(&root.root_id, None, None, None));
        endpoint
            .request
            .recv_timeout(Duration::from_secs(5))
            .unwrap();
        authority.reset_settings(2).unwrap();
        endpoint.release.send(()).unwrap();
        let outcome = listing.join().unwrap();
        assert_eq!(endpoint.finish(), 2);
        assert_eq!(
            outcome.unwrap_err().code,
            SelectedHostErrorCode::PermissionDenied
        );
        let state = registry.root.lock().unwrap();
        let root = state.as_ref().unwrap();
        assert_eq!(root.entries.len(), 1);
        assert_eq!(root.entries.values().next().unwrap().entry, first.items[0]);
        assert_eq!(root.generation, first.generation);
        assert_eq!(root.cursors.len(), 1);
        assert!(root.cursors.contains_key(&cursor));
        assert_eq!(root.listed_directories, BTreeSet::from([None]));
    }

    #[test]
    fn local_scan_observes_stop_before_advancing_the_iterator() {
        let directory = tempfile::tempdir().unwrap();
        fs::write(directory.path().join("item.test"), b"data").unwrap();
        let registry = SelectedWorkspaceRegistry::default();
        let root = registry
            .bind_local(directory.path().to_owned(), &Recognizer)
            .unwrap();
        let operation = registry.reserve_operation(&root.root_id, None).unwrap();
        let path = directory.path().canonicalize().unwrap();
        let mut continuation = LocalDirectoryContinuation {
            entries: fs::read_dir(&path).unwrap(),
            root_path: path.clone(),
            directory_path: path,
            parent_relative: PathBuf::new(),
            pending: None,
            inspected: 0,
            retained: 0,
        };
        registry.remove(&root.root_id).unwrap();
        assert!(scan_local_directory_page(&mut continuation, 100, &operation).is_err());
        assert_eq!(continuation.inspected, 0);
        assert_eq!(continuation.retained, 0);
    }

    #[test]
    fn connection_access_edit_does_not_revoke_an_issued_listing() {
        use crate::application_settings::ConnectionEndpoint;
        use crate::connection_registry::{ConnectionChangeIntent, CredentialChangeIntent};
        let endpoint = BlockedEndpoint::new(None, 200, OBJECT_PAGE);
        let (_settings, mut authority, client) = leased_client(endpoint.url.clone());
        let registry = Arc::new(SelectedWorkspaceRegistry::default());
        let root = bind_test_remote(&registry, client);
        let listing_registry = Arc::clone(&registry);
        let listing =
            std::thread::spawn(move || listing_registry.list(&root.root_id, None, None, None));
        endpoint
            .request
            .recv_timeout(Duration::from_secs(5))
            .unwrap();
        let old = authority.snapshot().connections.remove(0);
        let access = old.access.s3().unwrap();
        authority
            .apply(ConnectionChangeIntent::ReplaceConnectionAccess {
                expected_document_revision: 2,
                connection_id: old.connection_id,
                expected_connection_revision: old.connection_revision.clone(),
                endpoint: ConnectionEndpoint::Custom {
                    base_url: "http://127.0.0.1:1".into(),
                    signing_region: "us-east-1".into(),
                    default_bucket_region: "us-east-1".into(),
                },
                addressing: access.addressing,
                transport: access.transport,
                credential: CredentialChangeIntent::KeepCurrent,
            })
            .unwrap();
        assert_ne!(
            authority.snapshot().connections[0].connection_revision,
            old.connection_revision
        );
        endpoint.release.send(()).unwrap();
        let page = listing.join().unwrap().unwrap();
        assert_eq!(endpoint.finish(), 1);
        assert_eq!(page.items[0].name, "part.parquet");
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
    fn local_workspace_keeps_paths_native_and_publishes_only_opaque_entries() {
        let directory = tempfile::tempdir().unwrap();
        fs::write(directory.path().join("target.test"), b"data").unwrap();
        fs::write(directory.path().join("notes.txt"), b"notes").unwrap();
        fs::create_dir(directory.path().join("nested")).unwrap();
        let registry = SelectedWorkspaceRegistry::default();
        let root = registry
            .bind_local(directory.path().to_path_buf(), &Recognizer)
            .unwrap();
        let page = registry.list(&root.root_id, None, None, None).unwrap();
        assert_eq!(page.items.len(), 3);
        assert!(page.items.iter().all(|entry| !entry.entry_id.contains('/')));
        let recognized = registry
            .recognize(&root.root_id, page.generation, Some(64))
            .unwrap();
        assert_eq!(recognized.remaining, 0);
        assert!(recognized.items.iter().any(|entry| {
            matches!(
                &entry.recognition,
                WorkspaceEntryRecognition::Candidate { target_kind } if target_kind == "parquet"
            )
        }));
        assert!(registry.remove(&root.root_id).unwrap());
        assert!(registry.current().unwrap().is_none());
    }

    #[test]
    fn metadata_picker_directory_is_a_real_local_entry_of_the_live_generation() {
        let directory = tempfile::tempdir().unwrap();
        fs::create_dir(directory.path().join("table")).unwrap();
        fs::write(directory.path().join("metadata.json"), b"{}").unwrap();
        let registry = SelectedWorkspaceRegistry::default();
        let root = registry
            .bind_local(directory.path().to_owned(), &Recognizer)
            .unwrap();
        let page = registry.list(&root.root_id, None, None, None).unwrap();
        let table = page
            .items
            .iter()
            .find(|entry| entry.name == "table")
            .unwrap();
        let file = page
            .items
            .iter()
            .find(|entry| entry.name == "metadata.json")
            .unwrap();
        assert_eq!(
            registry
                .resolve_local_picker_directory(&root.root_id, &table.entry_id, page.generation)
                .unwrap(),
            directory.path().canonicalize().unwrap().join("table")
        );
        assert!(
            registry
                .resolve_local_picker_directory(&root.root_id, &file.entry_id, page.generation)
                .is_err()
        );
        assert!(
            registry
                .resolve_local_picker_directory(&root.root_id, &root.root_id, page.generation)
                .is_err()
        );
        registry.list(&root.root_id, None, None, None).unwrap();
        assert!(
            registry
                .resolve_local_picker_directory(&root.root_id, &table.entry_id, page.generation)
                .is_err()
        );
    }

    #[test]
    fn local_workspace_cursors_are_single_use_and_bound_to_their_directory() {
        let directory = tempfile::tempdir().unwrap();
        for index in 0..5 {
            fs::write(directory.path().join(format!("item-{index}.test")), b"data").unwrap();
        }
        let registry = SelectedWorkspaceRegistry::default();
        let root = registry
            .bind_local(directory.path().to_path_buf(), &Recognizer)
            .unwrap();
        let first = registry.list(&root.root_id, None, None, Some(2)).unwrap();
        assert_eq!(first.items.len(), 2);
        assert!(!first.truncated);
        let cursor = first.next_cursor.expect("first page has a continuation");
        let second = registry
            .list(&root.root_id, None, Some(&cursor), Some(2))
            .unwrap();
        assert_eq!(second.items.len(), 2);
        let second_cursor = second.next_cursor.expect("second page has a continuation");
        assert_eq!(
            registry
                .list(&root.root_id, None, Some(&cursor), Some(2))
                .unwrap_err()
                .code,
            SelectedHostErrorCode::OwnerMismatch
        );
        let refreshed = registry.list(&root.root_id, None, None, Some(2)).unwrap();
        assert_eq!(refreshed.generation, first.generation + 1);
        assert_eq!(
            registry
                .list(&root.root_id, None, Some(&second_cursor), Some(2))
                .unwrap_err()
                .code,
            SelectedHostErrorCode::OwnerMismatch
        );
    }

    #[test]
    fn aggregate_workspace_entry_capacity_truncates_before_retention() {
        let mut entries = vec![1, 2];
        let mut has_more = true;
        let mut truncated = false;
        truncate_to_cache_capacity(
            &mut entries,
            MAX_CACHED_ENTRIES_PER_ROOT - 1,
            &mut has_more,
            &mut truncated,
        );
        assert_eq!(entries, [1]);
        assert!(!has_more);
        assert!(truncated);
    }
}
