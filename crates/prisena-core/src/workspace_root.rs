//! Process-local discovery for bounded local Workspace Roots.
//!
//! A Workspace Root is deliberately not an inspection session and is not a
//! directory dataset. It exposes opaque references to lazily discovered
//! structural entries, recognizes targets independently in bounded batches,
//! and permits only a recognized candidate to create an inspection session.

use crate::{OpenRequest, register_open_request};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tokio::sync::RwLock;

use crate::connection_registry::MountedRootProjection;
use crate::remote_access::{
    RemoteDirectoryContinuation, RemoteDirectoryEntryKind, RemoteDirectoryPage, RemoteReadPurpose,
    S3ObjectScope,
};

use super::{
    CommandResult, FileOverview, FileStamp, InspectionSession, PublicationAudit,
    RemoteFormatStageRequest, RemoteOperationErrorCode, RemotePaimonStageRequest,
    RemoteParquetStageRequest, RemoteSessionOperation, RemoteStandaloneFormat, SessionCommandError,
    Workbench, begin_delta_open_attempt, begin_open_attempt, delta_open_limits, file_stamp,
    make_scoped_id, next_internal_open_request_id, publish_open, remote_operation_error,
    remote_operation_error_from_access, settle_open_result, source_revision, stage_avro_session,
    stage_csv_session, stage_delta_session, stage_orc_session, stage_paimon_session,
    stage_remote_format_session_with_typed_error, stage_remote_paimon_session_with_typed_error,
    stage_remote_parquet_session_with_typed_error, stage_standalone_parquet_session,
};
use prisena_delta::DeltaCurrentLocalOpen;

pub const DEFAULT_WORKSPACE_PAGE_LIMIT: usize = 100;
pub const MAX_WORKSPACE_PAGE_LIMIT: usize = 500;
pub const MAX_DIRECTORY_SCAN_ENTRIES: usize = 10_000;
pub const MAX_VISIBLE_ENTRIES_PER_DIRECTORY: usize = 5_000;
pub const MAX_CACHED_DIRECTORIES_PER_ROOT: usize = 256;
pub const MAX_CACHED_ENTRIES_PER_ROOT: usize = 20_000;
const MAX_ACTIVE_CURSORS_PER_ROOT: usize = 1_024;

#[derive(Default)]
pub(super) struct WorkspaceRootRegistry {
    roots: BTreeMap<String, WorkspaceRoot>,
    reference_sequence: u64,
}

struct WorkspaceRoot {
    summary: WorkspaceRootSummary,
    source: WorkspaceRootSource,
    generation: u64,
    entries: BTreeMap<String, WorkspaceEntryRecord>,
    listings: BTreeMap<Option<String>, DirectoryListing>,
    listing_sequence: u64,
    listing_epochs: BTreeMap<Option<String>, u64>,
    active_listings: BTreeSet<Option<String>>,
    cursors: BTreeMap<String, CursorRecord>,
}

#[derive(Clone)]
enum WorkspaceRootSource {
    Local {
        path: PathBuf,
    },
    Remote {
        mount_id: String,
        scope: S3ObjectScope,
    },
}

#[derive(Clone)]
struct WorkspaceEntryRecord {
    summary: WorkspaceEntry,
    source: WorkspaceEntrySource,
    generation: u64,
    published: bool,
}

#[derive(Clone)]
enum WorkspaceEntrySource {
    Local { path: PathBuf },
    Remote { relative_path: String },
}

struct DirectoryListing {
    generation: u64,
    entry_ids: Vec<String>,
    truncated: bool,
    complete: bool,
}

enum CursorRecord {
    Cached {
        generation: u64,
        listing_epoch: u64,
        parent_entry_id: Option<String>,
        offset: usize,
    },
    Remote {
        generation: u64,
        listing_epoch: u64,
        parent_entry_id: Option<String>,
        continuation: RemoteDirectoryContinuation,
    },
    Local {
        generation: u64,
        listing_epoch: u64,
        parent_entry_id: Option<String>,
        continuation: Box<LocalDirectoryContinuation>,
    },
    InFlight {
        generation: u64,
        listing_epoch: u64,
        parent_entry_id: Option<String>,
    },
}

struct LocalDirectoryContinuation {
    root_path: PathBuf,
    directory_path: PathBuf,
    entries: fs::ReadDir,
    pending: Option<fs::DirEntry>,
    inspected: usize,
    retained: usize,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PickLocalWorkspaceRootResponse {
    canceled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    root: Option<WorkspaceRootSummary>,
}

impl PickLocalWorkspaceRootResponse {
    pub fn canceled() -> Self {
        Self {
            canceled: true,
            root: None,
        }
    }

    pub fn selected(root: WorkspaceRootSummary) -> Self {
        Self {
            canceled: false,
            root: Some(root),
        }
    }

    /// The registered Root, when the shell's picker was not dismissed.
    pub fn root(&self) -> Option<&WorkspaceRootSummary> {
        self.root.as_ref()
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceRootSummary {
    kind: WorkspaceRootKind,
    pub root_id: String,
    display_name: String,
    display_path: String,
}

/// Compatibility name retained while local-only call sites migrate to the
/// shared local/object-store Root projection.
pub type LocalWorkspaceRoot = WorkspaceRootSummary;

/// Canonical native-only identity used to prevent one local path from being
/// bound to two native Windows. It has no serialization or path accessor.
#[derive(Clone, Eq, Ord, PartialEq, PartialOrd)]
pub struct LocalWorkspaceRootIdentity(PathBuf);

/// One picker-selected directory after no-follow type checks and
/// canonicalization, but before any Window Workbench adopts it.
#[derive(Clone)]
pub struct PreparedLocalWorkspaceRoot {
    path: PathBuf,
    display_name: String,
}

/// One registry-derived Mounted Root after its exact Connection Revision has
/// produced an opaque object-store scope. No endpoint, credential, or raw
/// object key is exposed through this value.
#[derive(Clone)]
pub struct PreparedMountedWorkspaceRoot {
    mount_id: String,
    display_name: String,
    display_path: String,
    scope: S3ObjectScope,
}

impl PreparedMountedWorkspaceRoot {
    pub fn identity(&self) -> MountedWorkspaceRootIdentity {
        MountedWorkspaceRootIdentity(self.mount_id.clone())
    }

    pub(super) async fn check_bucket(
        &self,
    ) -> Result<crate::remote_access::RemoteReadSummary, crate::remote_access::RemoteAccessError>
    {
        self.scope.check_mounted_root().await
    }
}

impl std::fmt::Debug for PreparedMountedWorkspaceRoot {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("PreparedMountedWorkspaceRoot([native mount])")
    }
}

#[derive(Clone, Eq, Ord, PartialEq, PartialOrd)]
pub struct MountedWorkspaceRootIdentity(String);

impl MountedWorkspaceRootIdentity {
    pub fn matches_mount_id(&self, mount_id: &str) -> bool {
        self.0 == mount_id
    }
}

impl PreparedLocalWorkspaceRoot {
    pub fn identity(&self) -> LocalWorkspaceRootIdentity {
        LocalWorkspaceRootIdentity(self.path.clone())
    }
}

impl std::fmt::Debug for PreparedLocalWorkspaceRoot {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("PreparedLocalWorkspaceRoot([native path])")
    }
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
enum WorkspaceRootKind {
    LocalDirectory,
    ObjectStore,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceEntryPage {
    root_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    parent_entry_id: Option<String>,
    generation: u64,
    items: Vec<WorkspaceEntry>,
    #[serde(skip_serializing_if = "Option::is_none")]
    next_cursor: Option<String>,
    truncated: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct WorkspaceEntry {
    entry_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    parent_entry_id: Option<String>,
    structural_kind: WorkspaceStructuralKind,
    recognition: WorkspaceEntryRecognition,
    #[serde(skip)]
    kind: WorkspaceEntryKind,
    name: String,
    relative_display_path: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
enum WorkspaceStructuralKind {
    Directory,
    File,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
enum WorkspaceCandidateKind {
    Parquet,
    Orc,
    Avro,
    Csv,
    Paimon,
    Iceberg,
    Delta,
    Hudi,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
enum WorkspaceEntryRecognition {
    Checking,
    Candidate {
        #[serde(rename = "targetKind")]
        target_kind: WorkspaceCandidateKind,
    },
    NotTarget,
    Unavailable {
        code: String,
        retryable: bool,
    },
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceEntryRecognitionBatch {
    root_id: String,
    generation: u64,
    items: Vec<WorkspaceEntry>,
    remaining: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
enum WorkspaceEntryKind {
    Directory,
    /// A directory that is also one Inspection Target: activating the row opens
    /// the table, while a separate control still discloses its contents.
    PaimonTableCandidate,
    IcebergMetadataCandidate,
    DeltaTableCandidate,
    HudiTableCandidate,
    ParquetCandidate,
    OrcCandidate,
    AvroCandidate,
    CsvCandidate,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkspaceActivationMode {
    FocusOrOpen,
    Fresh,
}

/// Startup selection for the format recognizers currently managed by the
/// plugin inventory. Legacy format recognizers remain available while their
/// own plugin cohorts have not migrated.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ManagedFormatRecognitionSelection {
    pub parquet: bool,
    pub paimon: bool,
}

pub trait WorkspaceFormatRecognizer: Send + Sync {
    fn bind_local_root(
        &self,
        root: &Path,
    ) -> CommandResult<Arc<dyn BoundWorkspaceFormatRecognizer>>;
}

pub trait BoundWorkspaceFormatRecognizer: Send + Sync {
    fn recognize(&self, candidate_relative_path: &Path) -> WorkspaceFormatRecognition;
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum WorkspaceFormatRecognition {
    NotTarget,
    Candidate { format_id: String },
    Unavailable { code: String, retryable: bool },
}

impl ManagedFormatRecognitionSelection {
    pub const ALL: Self = Self {
        parquet: true,
        paimon: true,
    };
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum WorkspaceEntryActivation {
    Existing {
        #[serde(rename = "sessionIds")]
        session_ids: Vec<String>,
        #[serde(rename = "sourceRevision")]
        source_revision: String,
    },
    Opened {
        overview: Box<FileOverview>,
    },
}

impl std::fmt::Debug for WorkspaceEntryActivation {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Existing {
                session_ids,
                source_revision,
            } => formatter
                .debug_struct("Existing")
                .field("session_ids", session_ids)
                .field("source_revision", source_revision)
                .finish(),
            Self::Opened { overview } => formatter
                .debug_struct("Opened")
                .field("session_id", &overview.session_id())
                .finish(),
        }
    }
}

#[derive(Clone)]
struct EntrySnapshot {
    root_id: String,
    entry_id: String,
    generation: u64,
    kind: WorkspaceEntryKind,
    source: EntrySnapshotSource,
}

#[derive(Clone)]
enum EntrySnapshotSource {
    Local {
        root_path: PathBuf,
        entry_path: PathBuf,
    },
    Remote {
        scope: S3ObjectScope,
        relative_path: String,
    },
}

struct ValidatedWorkspaceFile {
    path: PathBuf,
    stamp: FileStamp,
}

struct ScannedDirectory {
    entries: Vec<ScannedEntry>,
    truncated: bool,
}

struct ScannedEntry {
    name: String,
    path: PathBuf,
    structural_kind: WorkspaceStructuralKind,
    kind: WorkspaceEntryKind,
    relative_display_path: String,
}

pub(super) fn prepare_local_workspace_root(
    path: PathBuf,
) -> CommandResult<PreparedLocalWorkspaceRoot> {
    let selected_metadata = fs::symlink_metadata(&path)
        .map_err(|error| format!("Could not inspect selected Workspace Root: {error}"))?;
    if selected_metadata.file_type().is_symlink() || !selected_metadata.is_dir() {
        return Err("The selected Workspace Root is not a regular local directory".to_string());
    }
    let path = path
        .canonicalize()
        .map_err(|error| format!("Could not resolve selected Workspace Root: {error}"))?;
    let metadata = fs::symlink_metadata(&path)
        .map_err(|error| format!("Could not inspect selected Workspace Root: {error}"))?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err("The selected Workspace Root is not a local directory".to_string());
    }
    let display_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| path.display().to_string());
    Ok(PreparedLocalWorkspaceRoot { path, display_name })
}

pub(super) fn prepare_mounted_workspace_root(
    mounted_root: MountedRootProjection,
    scope: S3ObjectScope,
) -> CommandResult<PreparedMountedWorkspaceRoot> {
    if !scope.matches_mount_id(&mounted_root.mount_id) {
        return Err("The Mounted Root capability does not match its registry identity".to_owned());
    }
    let display_path = if mounted_root.prefix.is_empty() {
        format!("s3://{}", mounted_root.bucket)
    } else {
        format!("s3://{}/{}", mounted_root.bucket, mounted_root.prefix)
    };
    Ok(PreparedMountedWorkspaceRoot {
        mount_id: mounted_root.mount_id,
        display_name: mounted_root.display_name,
        display_path,
        scope,
    })
}

pub(super) async fn register_local_workspace_root(
    roots: &RwLock<WorkspaceRootRegistry>,
    prepared: &PreparedLocalWorkspaceRoot,
) -> CommandResult<LocalWorkspaceRoot> {
    let path = prepared.path.clone();
    let display_name = prepared.display_name.clone();
    let mut registry = roots.write().await;

    if let Some(existing) = registry
        .roots
        .values()
        .find(|root| {
            matches!(
                &root.source,
                WorkspaceRootSource::Local { path: existing_path } if existing_path == &path
            )
        })
        .map(|root| root.summary.clone())
    {
        return Ok(existing);
    }

    // One Root is open at a time, so a new one supersedes it. The references
    // the outgoing Root minted stop resolving, which is the same thing that
    // happens when it is closed outright — open Sessions hold their own file
    // handles and keep working either way.
    registry.roots.clear();

    let root_id = allocate_reference(&mut registry, "workspace-root")?;
    let summary = WorkspaceRootSummary {
        kind: WorkspaceRootKind::LocalDirectory,
        root_id: root_id.clone(),
        display_name,
        display_path: path.display().to_string(),
    };
    registry.roots.insert(
        root_id,
        WorkspaceRoot {
            summary: summary.clone(),
            source: WorkspaceRootSource::Local { path },
            generation: 0,
            entries: BTreeMap::new(),
            listings: BTreeMap::new(),
            listing_sequence: 0,
            listing_epochs: BTreeMap::new(),
            active_listings: BTreeSet::new(),
            cursors: BTreeMap::new(),
        },
    );
    Ok(summary)
}

pub(super) async fn register_mounted_workspace_root(
    roots: &RwLock<WorkspaceRootRegistry>,
    prepared: &PreparedMountedWorkspaceRoot,
) -> CommandResult<WorkspaceRootSummary> {
    let mut registry = roots.write().await;
    if let Some(existing) = registry
        .roots
        .values()
        .find(|root| {
            matches!(
                &root.source,
                WorkspaceRootSource::Remote { mount_id, .. } if mount_id == &prepared.mount_id
            )
        })
        .map(|root| root.summary.clone())
    {
        return Ok(existing);
    }
    registry.roots.clear();
    let root_id = allocate_reference(&mut registry, "workspace-root")?;
    let summary = WorkspaceRootSummary {
        kind: WorkspaceRootKind::ObjectStore,
        root_id: root_id.clone(),
        display_name: prepared.display_name.clone(),
        display_path: prepared.display_path.clone(),
    };
    registry.roots.insert(
        root_id,
        WorkspaceRoot {
            summary: summary.clone(),
            source: WorkspaceRootSource::Remote {
                mount_id: prepared.mount_id.clone(),
                scope: prepared.scope.clone(),
            },
            generation: 0,
            entries: BTreeMap::new(),
            listings: BTreeMap::new(),
            listing_sequence: 0,
            listing_epochs: BTreeMap::new(),
            active_listings: BTreeSet::new(),
            cursors: BTreeMap::new(),
        },
    );
    Ok(summary)
}

pub(super) async fn list_workspace_entries_inner(
    state: &Workbench,
    root_id: &str,
    parent_entry_id: Option<&str>,
    cursor: Option<&str>,
    requested_limit: Option<usize>,
) -> CommandResult<WorkspaceEntryPage> {
    let effective_limit = workspace_page_limit(requested_limit);

    if let Some(cursor_id) = cursor {
        let mut registry = state.workspace_roots.write().await;
        let cursor_record = registry
            .roots
            .get(root_id)
            .ok_or_else(|| workspace_root_not_open(root_id))?
            .cursors
            .get(cursor_id)
            .ok_or_else(|| {
                format!(
                    "Workspace cursor `{cursor_id}` is unknown or stale. Restart the directory listing."
                )
            })?;
        let (cursor_generation, cursor_listing_epoch, cursor_parent) = match cursor_record {
            CursorRecord::Cached {
                generation,
                listing_epoch,
                parent_entry_id,
                ..
            }
            | CursorRecord::Remote {
                generation,
                listing_epoch,
                parent_entry_id,
                ..
            }
            | CursorRecord::Local {
                generation,
                listing_epoch,
                parent_entry_id,
                ..
            } => (*generation, *listing_epoch, parent_entry_id.clone()),
            CursorRecord::InFlight { .. } => {
                return Err(format!(
                    "Workspace cursor `{cursor_id}` is already in use. Wait for the current Load more request."
                ));
            }
        };
        validate_cursor_binding(
            &registry,
            root_id,
            cursor_generation,
            cursor_listing_epoch,
            cursor_parent.as_deref(),
            parent_entry_id,
        )?;
        let cursor_record = {
            let root = registry
                .roots
                .get_mut(root_id)
                .expect("cursor binding validation checked the root");
            if root.active_listings.contains(&cursor_parent) {
                return Err(
                    "This Workspace directory is already being listed. Wait for it to finish."
                        .to_owned(),
                );
            }
            root.active_listings.insert(cursor_parent.clone());
            let record = root
                .cursors
                .get_mut(cursor_id)
                .expect("cursor binding validation checked the cursor");
            std::mem::replace(
                record,
                CursorRecord::InFlight {
                    generation: cursor_generation,
                    listing_epoch: cursor_listing_epoch,
                    parent_entry_id: cursor_parent,
                },
            )
        };
        return match cursor_record {
            CursorRecord::Cached {
                generation,
                listing_epoch,
                parent_entry_id: cursor_parent,
                offset,
            } => {
                let outcome = page_cached_listing(
                    &mut registry,
                    root_id,
                    cursor_parent.clone(),
                    offset,
                    Some(effective_limit),
                );
                let root = registry
                    .roots
                    .get_mut(root_id)
                    .expect("cursor binding validation checked the root");
                finish_directory_listing(root, &cursor_parent, listing_epoch);
                if outcome.is_ok() {
                    root.cursors.remove(cursor_id);
                } else {
                    root.cursors.insert(
                        cursor_id.to_owned(),
                        CursorRecord::Cached {
                            generation,
                            listing_epoch,
                            parent_entry_id: cursor_parent,
                            offset,
                        },
                    );
                }
                outcome
            }
            CursorRecord::Remote {
                generation,
                listing_epoch,
                parent_entry_id: cursor_parent,
                continuation,
            } => {
                let retry_continuation = continuation.clone();
                drop(registry);
                let page = match continuation.next_page().await {
                    Ok(page) => page,
                    Err(error) => {
                        if error.retryable() {
                            let mut registry = state.workspace_roots.write().await;
                            if validate_listing_epoch(
                                &registry,
                                root_id,
                                generation,
                                &cursor_parent,
                                listing_epoch,
                            )
                            .is_ok()
                                && validate_cursor_binding(
                                    &registry,
                                    root_id,
                                    generation,
                                    listing_epoch,
                                    cursor_parent.as_deref(),
                                    parent_entry_id,
                                )
                                .is_ok()
                            {
                                registry
                                    .roots
                                    .get_mut(root_id)
                                    .expect("generation validation checked the root")
                                    .cursors
                                    .insert(
                                        cursor_id.to_owned(),
                                        CursorRecord::Remote {
                                            generation,
                                            listing_epoch,
                                            parent_entry_id: cursor_parent.clone(),
                                            continuation: retry_continuation,
                                        },
                                    );
                                let root = registry
                                    .roots
                                    .get_mut(root_id)
                                    .expect("listing epoch validation checked the root");
                                finish_directory_listing(root, &cursor_parent, listing_epoch);
                            }
                        } else {
                            let mut registry = state.workspace_roots.write().await;
                            if let Some(root) = registry.roots.get_mut(root_id) {
                                root.cursors.remove(cursor_id);
                                finish_directory_listing(root, &cursor_parent, listing_epoch);
                            }
                        }
                        return Err(remote_listing_error(error));
                    }
                };
                let mut registry = state.workspace_roots.write().await;
                validate_listing_epoch(
                    &registry,
                    root_id,
                    generation,
                    &cursor_parent,
                    listing_epoch,
                )?;
                let outcome = store_remote_page(
                    &mut registry,
                    root_id,
                    cursor_parent.clone(),
                    generation,
                    listing_epoch,
                    page,
                );
                if let Some(root) = registry.roots.get_mut(root_id) {
                    root.cursors.remove(cursor_id);
                    finish_directory_listing(root, &cursor_parent, listing_epoch);
                }
                outcome
            }
            CursorRecord::Local {
                generation,
                listing_epoch,
                parent_entry_id: cursor_parent,
                continuation,
            } => {
                drop(registry);
                let scanned = tokio::task::spawn_blocking(move || {
                    scan_local_directory_page(*continuation, effective_limit)
                })
                .await
                .map_err(|error| format!("Workspace directory worker failed: {error}"))?;
                let mut registry = state.workspace_roots.write().await;
                validate_listing_epoch(
                    &registry,
                    root_id,
                    generation,
                    &cursor_parent,
                    listing_epoch,
                )?;
                let outcome = match scanned {
                    Ok((page, next)) => store_local_page(
                        &mut registry,
                        root_id,
                        cursor_parent.clone(),
                        generation,
                        listing_epoch,
                        page,
                        next,
                    ),
                    Err(error) => Err(error),
                };
                if let Some(root) = registry.roots.get_mut(root_id) {
                    root.cursors.remove(cursor_id);
                    finish_directory_listing(root, &cursor_parent, listing_epoch);
                }
                outcome
            }
            CursorRecord::InFlight { .. } => {
                unreachable!("an in-flight Cursor was rejected before replacement")
            }
        };
    }

    enum ListingPlan {
        Cached {
            generation: u64,
            parent_id: Option<String>,
        },
        Local {
            root_path: PathBuf,
            directory_path: PathBuf,
            generation: u64,
            listing_epoch: u64,
            parent_id: Option<String>,
        },
        Remote {
            scope: S3ObjectScope,
            relative_prefix: String,
            generation: u64,
            listing_epoch: u64,
            parent_id: Option<String>,
            root_candidate_name: Option<String>,
        },
    }

    let plan = {
        let mut registry = state.workspace_roots.write().await;
        let root = registry
            .roots
            .get_mut(root_id)
            .ok_or_else(|| workspace_root_not_open(root_id))?;
        let source = root.source.clone();

        if let Some(parent_id) = parent_entry_id {
            let entry = root.entries.get(parent_id).ok_or_else(|| {
                format!(
                    "Workspace entry `{parent_id}` is unknown or stale. Refresh the Workspace Root."
                )
            })?;
            if entry.generation != root.generation {
                return Err(format!(
                    "Workspace entry `{parent_id}` belongs to an older root generation. Refresh the Workspace Root."
                ));
            }
            // A table candidate is still a directory on disk, and its files are
            // exactly what a reader expands it to see. Only a file has nothing
            // beneath it.
            if entry.summary.structural_kind == WorkspaceStructuralKind::File {
                return Err(format!(
                    "Workspace entry `{parent_id}` is a file and cannot be listed"
                ));
            }
            let parent_key = Some(parent_id.to_string());
            let entry_source = entry.source.clone();
            if root.active_listings.contains(&parent_key) {
                return Err(
                    "This Workspace directory is already being listed. Wait for it to finish."
                        .to_owned(),
                );
            }
            match (source, entry_source) {
                (
                    WorkspaceRootSource::Local { path: root_path },
                    WorkspaceEntrySource::Local {
                        path: directory_path,
                    },
                ) => {
                    if root
                        .listings
                        .get(&parent_key)
                        .is_some_and(|listing| listing.complete)
                    {
                        ListingPlan::Cached {
                            generation: root.generation,
                            parent_id: parent_key,
                        }
                    } else {
                        discard_directory_listing(root, &parent_key);
                        let listing_epoch = begin_directory_listing(root, parent_key.clone())?;
                        ListingPlan::Local {
                            root_path,
                            directory_path,
                            generation: root.generation,
                            listing_epoch,
                            parent_id: parent_key,
                        }
                    }
                }
                (
                    WorkspaceRootSource::Remote { scope, .. },
                    WorkspaceEntrySource::Remote { relative_path },
                ) => {
                    if root
                        .listings
                        .get(&parent_key)
                        .is_some_and(|listing| listing.complete)
                    {
                        ListingPlan::Cached {
                            generation: root.generation,
                            parent_id: parent_key,
                        }
                    } else {
                        discard_directory_listing(root, &parent_key);
                        let listing_epoch = begin_directory_listing(root, parent_key.clone())?;
                        ListingPlan::Remote {
                            scope,
                            relative_prefix: relative_path,
                            generation: root.generation,
                            listing_epoch,
                            parent_id: parent_key,
                            root_candidate_name: None,
                        }
                    }
                }
                _ => {
                    return Err(
                        "The Workspace entry does not belong to the Root's source adapter"
                            .to_owned(),
                    );
                }
            }
        } else {
            if root.active_listings.contains(&None) {
                return Err(
                    "This Workspace directory is already being listed. Wait for it to finish."
                        .to_owned(),
                );
            }
            root.generation = root.generation.checked_add(1).ok_or_else(|| {
                "The Workspace Root generation counter is exhausted; remove and add the root again."
                    .to_string()
            })?;
            root.entries.clear();
            root.listings.clear();
            root.listing_epochs.clear();
            root.active_listings.clear();
            root.cursors.clear();
            let listing_epoch = begin_directory_listing(root, None)?;
            match source {
                WorkspaceRootSource::Local { path } => ListingPlan::Local {
                    root_path: path.clone(),
                    directory_path: path,
                    generation: root.generation,
                    listing_epoch,
                    parent_id: None,
                },
                WorkspaceRootSource::Remote { scope, .. } => ListingPlan::Remote {
                    scope,
                    relative_prefix: String::new(),
                    generation: root.generation,
                    listing_epoch,
                    parent_id: None,
                    root_candidate_name: Some(root.summary.display_name.clone()),
                },
            }
        }
    };

    match plan {
        ListingPlan::Cached {
            generation,
            parent_id,
        } => {
            let mut registry = state.workspace_roots.write().await;
            ensure_generation(&registry, root_id, generation)?;
            page_cached_listing(&mut registry, root_id, parent_id, 0, None)
        }
        ListingPlan::Local {
            root_path,
            directory_path,
            generation,
            listing_epoch,
            parent_id,
        } => {
            let scanned = tokio::task::spawn_blocking(move || {
                open_local_directory_page(root_path, directory_path, effective_limit)
            })
            .await
            .map_err(|error| format!("Workspace directory worker failed: {error}"))?;
            let mut registry = state.workspace_roots.write().await;
            validate_listing_epoch(&registry, root_id, generation, &parent_id, listing_epoch)?;
            let outcome = match scanned {
                Ok((page, next)) => store_local_page(
                    &mut registry,
                    root_id,
                    parent_id.clone(),
                    generation,
                    listing_epoch,
                    page,
                    next,
                ),
                Err(error) => Err(error),
            };
            if let Some(root) = registry.roots.get_mut(root_id) {
                finish_directory_listing(root, &parent_id, listing_epoch);
            }
            outcome
        }
        ListingPlan::Remote {
            scope,
            relative_prefix,
            generation,
            listing_epoch,
            parent_id,
            root_candidate_name,
        } => {
            let mut page = match scope
                .list_directory(&relative_prefix, effective_limit)
                .await
            {
                Ok(page) => page,
                Err(error) => {
                    let mut registry = state.workspace_roots.write().await;
                    if let Some(root) = registry.roots.get_mut(root_id) {
                        finish_directory_listing(root, &parent_id, listing_epoch);
                    }
                    return Err(remote_listing_error(error));
                }
            };
            let root_lists_paimon_shape = parent_id.is_none()
                && ["manifest", "schema", "snapshot"].into_iter().all(|name| {
                    page.entries.iter().any(|entry| {
                        entry.kind == RemoteDirectoryEntryKind::Directory && entry.name == name
                    })
                });
            if root_lists_paimon_shape && let Some(name) = root_candidate_name {
                page.entries.insert(
                    0,
                    crate::remote_access::RemoteDirectoryEntry {
                        relative_path: String::new(),
                        name,
                        kind: RemoteDirectoryEntryKind::PaimonTableCandidate,
                    },
                );
            } else if parent_id.is_none()
                && page.entries.iter().any(|entry| {
                    entry.kind == RemoteDirectoryEntryKind::Directory
                        && matches!(entry.name.as_str(), "_delta_log" | ".hoodie")
                })
                && let Some(name) = root_candidate_name
            {
                page.entries.insert(
                    0,
                    crate::remote_access::RemoteDirectoryEntry {
                        relative_path: String::new(),
                        name,
                        kind: RemoteDirectoryEntryKind::Directory,
                    },
                );
            }
            let mut registry = state.workspace_roots.write().await;
            validate_listing_epoch(&registry, root_id, generation, &parent_id, listing_epoch)?;
            let outcome = store_remote_page(
                &mut registry,
                root_id,
                parent_id.clone(),
                generation,
                listing_epoch,
                page,
            );
            if let Some(root) = registry.roots.get_mut(root_id) {
                finish_directory_listing(root, &parent_id, listing_epoch);
            }
            outcome
        }
    }
}

const DEFAULT_RECOGNITION_BATCH_LIMIT: usize = 16;
const MAX_RECOGNITION_BATCH_LIMIT: usize = 64;
const MAX_RECOGNITION_CONCURRENCY: usize = 4;

#[derive(Clone)]
struct RecognitionPlan {
    ordinal: usize,
    entry_id: String,
    structural_kind: WorkspaceStructuralKind,
    source: RecognitionSource,
    managed_formats: ManagedFormatRecognitionSelection,
    bound_format_recognizer: Option<Arc<dyn BoundWorkspaceFormatRecognizer>>,
}

#[derive(Clone)]
enum RecognitionSource {
    Local {
        root_path: PathBuf,
        path: PathBuf,
    },
    Remote {
        scope: S3ObjectScope,
        relative_path: String,
    },
}

pub(super) async fn recognize_workspace_entries_inner(
    state: &Workbench,
    root_id: &str,
    generation: u64,
    requested_limit: usize,
) -> CommandResult<WorkspaceEntryRecognitionBatch> {
    recognize_workspace_entries_inner_with_selection(
        state,
        root_id,
        generation,
        requested_limit,
        ManagedFormatRecognitionSelection::ALL,
    )
    .await
}

pub(super) async fn recognize_workspace_entries_inner_with_selection(
    state: &Workbench,
    root_id: &str,
    generation: u64,
    requested_limit: usize,
    managed_formats: ManagedFormatRecognitionSelection,
) -> CommandResult<WorkspaceEntryRecognitionBatch> {
    let limit = if requested_limit == 0 {
        DEFAULT_RECOGNITION_BATCH_LIMIT
    } else {
        requested_limit.min(MAX_RECOGNITION_BATCH_LIMIT)
    };
    let plans = {
        let registry = state.workspace_roots.read().await;
        let root = registry
            .roots
            .get(root_id)
            .ok_or_else(|| workspace_root_not_open(root_id))?;
        if root.generation != generation {
            return Err(
                "The Workspace recognition request belongs to an older root generation. Refresh the Root."
                    .to_owned(),
            );
        }
        let root_source = root.source.clone();
        let bound_format_recognizer =
            match (&root_source, state.workspace_format_recognizer.as_ref()) {
                (WorkspaceRootSource::Local { path }, Some(recognizer)) => {
                    Some(recognizer.bind_local_root(path)?)
                }
                _ => None,
            };
        ordered_published_entry_ids(root, generation)
            .into_iter()
            .filter_map(|entry_id| root.entries.get(&entry_id))
            .filter(|entry| entry.summary.recognition == WorkspaceEntryRecognition::Checking)
            .take(limit)
            .filter_map(|entry| {
                let source = match (&root_source, &entry.source) {
                    (
                        WorkspaceRootSource::Local { path: root_path },
                        WorkspaceEntrySource::Local { path },
                    ) => RecognitionSource::Local {
                        root_path: root_path.clone(),
                        path: path.clone(),
                    },
                    (
                        WorkspaceRootSource::Remote { scope, .. },
                        WorkspaceEntrySource::Remote { relative_path },
                    ) => RecognitionSource::Remote {
                        scope: scope.clone(),
                        relative_path: relative_path.clone(),
                    },
                    _ => return None,
                };
                Some(RecognitionPlan {
                    ordinal: 0,
                    entry_id: entry.summary.entry_id.clone(),
                    structural_kind: entry.summary.structural_kind,
                    source,
                    managed_formats,
                    bound_format_recognizer: bound_format_recognizer.clone(),
                })
            })
            .enumerate()
            .map(|(ordinal, mut plan)| {
                plan.ordinal = ordinal;
                plan
            })
            .collect::<Vec<_>>()
    };

    let mut pending = plans.into_iter();
    let mut running = tokio::task::JoinSet::new();
    for _ in 0..MAX_RECOGNITION_CONCURRENCY {
        let Some(plan) = pending.next() else { break };
        running.spawn(recognize_workspace_entry(plan));
    }
    let mut outcomes = Vec::new();
    while let Some(joined) = running.join_next().await {
        let outcome =
            joined.map_err(|error| format!("Workspace recognition worker failed: {error}"))?;
        outcomes.push(outcome);
        if let Some(plan) = pending.next() {
            running.spawn(recognize_workspace_entry(plan));
        }
    }
    outcomes.sort_by_key(|(ordinal, _, _)| *ordinal);

    let mut registry = state.workspace_roots.write().await;
    let root = registry
        .roots
        .get_mut(root_id)
        .ok_or_else(|| workspace_root_not_open(root_id))?;
    if root.generation != generation {
        return Err(
            "The Workspace Root changed while entry recognition was in flight. Discarding the stale batch."
                .to_owned(),
        );
    }
    let mut items = Vec::with_capacity(outcomes.len());
    for (_, entry_id, recognition) in outcomes {
        let Some(entry) = root.entries.get_mut(&entry_id) else {
            continue;
        };
        if entry.generation != generation
            || entry.summary.recognition != WorkspaceEntryRecognition::Checking
        {
            continue;
        }
        entry.summary.kind = match &recognition {
            WorkspaceEntryRecognition::Candidate {
                target_kind: WorkspaceCandidateKind::Paimon,
            } => WorkspaceEntryKind::PaimonTableCandidate,
            WorkspaceEntryRecognition::Candidate {
                target_kind: WorkspaceCandidateKind::Iceberg,
            } => WorkspaceEntryKind::IcebergMetadataCandidate,
            WorkspaceEntryRecognition::Candidate {
                target_kind: WorkspaceCandidateKind::Delta,
            } => WorkspaceEntryKind::DeltaTableCandidate,
            WorkspaceEntryRecognition::Candidate {
                target_kind: WorkspaceCandidateKind::Hudi,
            } => WorkspaceEntryKind::HudiTableCandidate,
            WorkspaceEntryRecognition::Candidate {
                target_kind: WorkspaceCandidateKind::Parquet,
            } => WorkspaceEntryKind::ParquetCandidate,
            WorkspaceEntryRecognition::Candidate {
                target_kind: WorkspaceCandidateKind::Orc,
            } => WorkspaceEntryKind::OrcCandidate,
            WorkspaceEntryRecognition::Candidate {
                target_kind: WorkspaceCandidateKind::Avro,
            } => WorkspaceEntryKind::AvroCandidate,
            WorkspaceEntryRecognition::Candidate {
                target_kind: WorkspaceCandidateKind::Csv,
            } => WorkspaceEntryKind::CsvCandidate,
            WorkspaceEntryRecognition::Checking
            | WorkspaceEntryRecognition::NotTarget
            | WorkspaceEntryRecognition::Unavailable { .. } => WorkspaceEntryKind::Directory,
        };
        entry.summary.recognition = recognition;
        items.push(entry.summary.clone());
    }
    let remaining = root
        .entries
        .values()
        .filter(|entry| {
            entry.generation == generation
                && entry.published
                && entry.summary.recognition == WorkspaceEntryRecognition::Checking
        })
        .count();
    Ok(WorkspaceEntryRecognitionBatch {
        root_id: root_id.to_owned(),
        generation,
        items,
        remaining,
    })
}

fn ordered_published_entry_ids(root: &WorkspaceRoot, generation: u64) -> Vec<String> {
    fn append_listing(
        root: &WorkspaceRoot,
        generation: u64,
        parent_entry_id: Option<String>,
        visited: &mut BTreeSet<String>,
        ordered: &mut Vec<String>,
    ) {
        let Some(listing) = root.listings.get(&parent_entry_id) else {
            return;
        };
        for entry_id in listing.entry_ids.clone() {
            if !visited.insert(entry_id.clone()) {
                continue;
            }
            let Some(entry) = root.entries.get(&entry_id) else {
                continue;
            };
            if entry.generation != generation || !entry.published {
                continue;
            }
            ordered.push(entry_id.clone());
            append_listing(root, generation, Some(entry_id), visited, ordered);
        }
    }

    let mut ordered = Vec::new();
    append_listing(root, generation, None, &mut BTreeSet::new(), &mut ordered);
    ordered
}

async fn recognize_workspace_entry(
    plan: RecognitionPlan,
) -> (usize, String, WorkspaceEntryRecognition) {
    let recognition = match plan.source {
        RecognitionSource::Local { root_path, path } => {
            let structural_kind = plan.structural_kind;
            let managed_formats = plan.managed_formats;
            let bound_format_recognizer = plan.bound_format_recognizer;
            match tokio::task::spawn_blocking(move || {
                recognize_local_workspace_entry(
                    &root_path,
                    &path,
                    structural_kind,
                    managed_formats,
                    bound_format_recognizer.as_deref(),
                )
            })
            .await
            {
                Ok(recognition) => recognition,
                Err(_) => WorkspaceEntryRecognition::Unavailable {
                    code: "workerFailed".to_owned(),
                    retryable: true,
                },
            }
        }
        RecognitionSource::Remote {
            scope,
            relative_path,
        } => {
            let result = match plan.structural_kind {
                WorkspaceStructuralKind::Directory => {
                    match scope.is_hudi_table(&relative_path).await {
                        Ok(true) => Ok(Some(WorkspaceCandidateKind::Hudi)),
                        Ok(false) => match scope.is_delta_table(&relative_path).await {
                            Ok(true) => Ok(Some(WorkspaceCandidateKind::Delta)),
                            Ok(false) if plan.managed_formats.paimon => scope
                                .is_paimon_table(&relative_path)
                                .await
                                .map(|candidate| {
                                    candidate.then_some(WorkspaceCandidateKind::Paimon)
                                }),
                            Ok(false) => Ok(None),
                            Err(error) => Err(error),
                        },
                        Err(error) => Err(error),
                    }
                }
                WorkspaceStructuralKind::File => {
                    recognize_remote_file(&scope, &relative_path, plan.managed_formats).await
                }
            };
            match result {
                Ok(Some(target_kind)) => WorkspaceEntryRecognition::Candidate { target_kind },
                Ok(None) => WorkspaceEntryRecognition::NotTarget,
                Err(error) => WorkspaceEntryRecognition::Unavailable {
                    code: remote_recognition_error_code(error.code()).to_owned(),
                    retryable: error.retryable(),
                },
            }
        }
    };
    (plan.ordinal, plan.entry_id, recognition)
}

async fn recognize_remote_file(
    scope: &S3ObjectScope,
    relative_path: &str,
    managed_formats: ManagedFormatRecognitionSelection,
) -> Result<Option<WorkspaceCandidateKind>, crate::remote_access::RemoteAccessError> {
    if scope.is_iceberg_metadata_file(relative_path).await? {
        Ok(Some(WorkspaceCandidateKind::Iceberg))
    } else if scope.is_orc_file(relative_path).await? {
        Ok(Some(WorkspaceCandidateKind::Orc))
    } else if scope.is_avro_file(relative_path).await? {
        Ok(Some(WorkspaceCandidateKind::Avro))
    } else if scope.is_csv_file(relative_path).await? {
        Ok(Some(WorkspaceCandidateKind::Csv))
    } else if managed_formats.parquet {
        scope
            .is_parquet_file(relative_path)
            .await
            .map(|candidate| candidate.then_some(WorkspaceCandidateKind::Parquet))
    } else {
        Ok(None)
    }
}

fn remote_recognition_error_code(
    code: crate::remote_access::RemoteAccessErrorCode,
) -> &'static str {
    use crate::remote_access::RemoteAccessErrorCode;
    match code {
        RemoteAccessErrorCode::ObjectNotFound => "objectNotFound",
        RemoteAccessErrorCode::PermissionDenied => "permissionDenied",
        RemoteAccessErrorCode::AuthenticationFailed => "authenticationFailed",
        RemoteAccessErrorCode::CredentialExpired => "credentialExpired",
        RemoteAccessErrorCode::Revoked => "revoked",
        RemoteAccessErrorCode::EndpointUnavailable => "endpointUnavailable",
        RemoteAccessErrorCode::ObjectChanged => "objectChanged",
        RemoteAccessErrorCode::Canceled => "canceled",
        _ => "remoteProbeFailed",
    }
}

fn recognize_local_workspace_entry(
    root_path: &Path,
    path: &Path,
    structural_kind: WorkspaceStructuralKind,
    managed_formats: ManagedFormatRecognitionSelection,
    bound_format_recognizer: Option<&dyn BoundWorkspaceFormatRecognizer>,
) -> WorkspaceEntryRecognition {
    match structural_kind {
        WorkspaceStructuralKind::Directory => {
            if is_hudi_table_candidate(path) {
                WorkspaceEntryRecognition::Candidate {
                    target_kind: WorkspaceCandidateKind::Hudi,
                }
            } else if is_delta_table_candidate(path) {
                WorkspaceEntryRecognition::Candidate {
                    target_kind: WorkspaceCandidateKind::Delta,
                }
            } else if let Some(recognition) =
                recognize_bound_format(root_path, path, bound_format_recognizer)
            {
                recognition
            } else if bound_format_recognizer.is_none()
                && managed_formats.paimon
                && prisena_paimon::is_paimon_table_directory(path)
            {
                WorkspaceEntryRecognition::Candidate {
                    target_kind: WorkspaceCandidateKind::Paimon,
                }
            } else {
                WorkspaceEntryRecognition::NotTarget
            }
        }
        WorkspaceStructuralKind::File => {
            if is_iceberg_metadata_candidate(path) {
                let request = prisena_iceberg::IcebergCurrentLocalOpen::new(root_path, path);
                return if prisena_iceberg::IcebergTable::select_current_local(request).is_ok() {
                    WorkspaceEntryRecognition::Candidate {
                        target_kind: WorkspaceCandidateKind::Iceberg,
                    }
                } else {
                    WorkspaceEntryRecognition::NotTarget
                };
            }
            if let Some(recognition) =
                recognize_bound_format(root_path, path, bound_format_recognizer)
            {
                return recognition;
            }
            let (candidate, probe): (WorkspaceCandidateKind, fn(&Path) -> std::io::Result<bool>) =
                if bound_format_recognizer.is_none()
                    && managed_formats.parquet
                    && is_parquet_candidate(path)
                {
                    (WorkspaceCandidateKind::Parquet, parquet_magic_matches)
                } else if is_orc_candidate(path) {
                    (WorkspaceCandidateKind::Orc, orc_magic_matches)
                } else if is_avro_candidate(path) {
                    (WorkspaceCandidateKind::Avro, avro_magic_matches)
                } else if is_csv_candidate(path) {
                    (WorkspaceCandidateKind::Csv, csv_candidate_matches)
                } else {
                    return WorkspaceEntryRecognition::NotTarget;
                };
            match probe(path) {
                Ok(true) => WorkspaceEntryRecognition::Candidate {
                    target_kind: candidate,
                },
                Ok(false) => WorkspaceEntryRecognition::NotTarget,
                Err(_) => WorkspaceEntryRecognition::Unavailable {
                    code: "localReadFailed".to_owned(),
                    retryable: true,
                },
            }
        }
    }
}

fn recognize_bound_format(
    root_path: &Path,
    path: &Path,
    recognizer: Option<&dyn BoundWorkspaceFormatRecognizer>,
) -> Option<WorkspaceEntryRecognition> {
    let recognizer = recognizer?;
    let relative = match path.strip_prefix(root_path) {
        Ok(relative) if !relative.as_os_str().is_empty() => relative,
        _ => {
            return Some(WorkspaceEntryRecognition::Unavailable {
                code: "invalidFormatCandidate".into(),
                retryable: false,
            });
        }
    };
    match recognizer.recognize(relative) {
        WorkspaceFormatRecognition::NotTarget => None,
        WorkspaceFormatRecognition::Candidate { format_id } => {
            let target_kind = match format_id.as_str() {
                "parquet" => WorkspaceCandidateKind::Parquet,
                "paimon" => WorkspaceCandidateKind::Paimon,
                _ => {
                    return Some(WorkspaceEntryRecognition::Unavailable {
                        code: "invalidFormatRecognizer".into(),
                        retryable: false,
                    });
                }
            };
            Some(WorkspaceEntryRecognition::Candidate { target_kind })
        }
        WorkspaceFormatRecognition::Unavailable { code, retryable } => {
            Some(WorkspaceEntryRecognition::Unavailable { code, retryable })
        }
    }
}

fn is_delta_table_candidate(path: &Path) -> bool {
    let log = path.join("_delta_log");
    let Ok(entries) = fs::read_dir(log) else {
        return false;
    };
    entries.take(64).flatten().any(|entry| {
        let Ok(file_type) = entry.file_type() else {
            return false;
        };
        if !file_type.is_file() || file_type.is_symlink() {
            return false;
        }
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let Some(version) = name.strip_suffix(".json") else {
            return false;
        };
        version.len() == 20 && version.bytes().all(|byte| byte.is_ascii_digit())
    })
}

fn is_hudi_table_candidate(path: &Path) -> bool {
    let properties = path.join(".hoodie/hoodie.properties");
    fs::symlink_metadata(properties)
        .is_ok_and(|metadata| metadata.is_file() && !metadata.file_type().is_symlink())
}

fn is_iceberg_metadata_candidate(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("json"))
}

fn parquet_magic_matches(path: &Path) -> std::io::Result<bool> {
    use std::io::{Read, Seek, SeekFrom};

    let mut file = fs::File::open(path)?;
    let len = file.metadata()?.len();
    if len < 8 {
        return Ok(false);
    }
    let mut head = [0_u8; 4];
    let mut tail = [0_u8; 4];
    file.read_exact(&mut head)?;
    file.seek(SeekFrom::End(-4))?;
    file.read_exact(&mut tail)?;
    Ok(&head == b"PAR1" && &tail == b"PAR1")
}

fn orc_magic_matches(path: &Path) -> std::io::Result<bool> {
    use std::io::Read;

    let mut file = fs::File::open(path)?;
    let mut head = [0_u8; 3];
    if file.metadata()?.len() < 4 {
        return Ok(false);
    }
    file.read_exact(&mut head)?;
    Ok(&head == b"ORC")
}

fn avro_magic_matches(path: &Path) -> std::io::Result<bool> {
    use std::io::Read;
    let mut file = fs::File::open(path)?;
    let mut head = [0_u8; 4];
    if file.metadata()?.len() < 21 {
        return Ok(false);
    }
    file.read_exact(&mut head)?;
    Ok(&head == b"Obj\x01")
}

fn csv_candidate_matches(path: &Path) -> std::io::Result<bool> {
    Ok(path.metadata()?.is_file())
}

pub(super) async fn activate_workspace_entry_inner(
    state: &Workbench,
    root_id: &str,
    entry_id: &str,
    mode: WorkspaceActivationMode,
) -> CommandResult<WorkspaceEntryActivation> {
    activate_workspace_entry_inner_with_request(state, root_id, entry_id, mode, None).await
}

pub(super) async fn activate_workspace_entry_inner_with_request(
    state: &Workbench,
    root_id: &str,
    entry_id: &str,
    mode: WorkspaceActivationMode,
    open_request_id: Option<String>,
) -> CommandResult<WorkspaceEntryActivation> {
    activate_workspace_entry_inner_with_typed_error(state, root_id, entry_id, mode, open_request_id)
        .await
        .map_err(|e| e.to_string())
}

pub(super) async fn activate_workspace_entry_inner_with_typed_error(
    state: &Workbench,
    root_id: &str,
    entry_id: &str,
    mode: WorkspaceActivationMode,
    open_request_id: Option<String>,
) -> Result<WorkspaceEntryActivation, SessionCommandError> {
    let request = register_open_request(
        state,
        open_request_id.unwrap_or_else(|| next_internal_open_request_id(state)),
    )
    .map_err(SessionCommandError::Local)?;
    let result = async {
        let snapshot = entry_snapshot(&state.workspace_roots, root_id, entry_id)
            .await
            .map_err(SessionCommandError::Local)?;
        let name = match &snapshot.source {
            EntrySnapshotSource::Local { entry_path, .. } => entry_path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned()),
            EntrySnapshotSource::Remote { relative_path, .. } => relative_path
                .rsplit('/')
                .find(|p| !p.is_empty())
                .map(str::to_owned),
        };
        if let Some(name) = name {
            request.set_source_name(&name);
        }
        request
            .admit(state)
            .await
            .map_err(SessionCommandError::Local)?;
        activate_prepared_entry_with_typed_error(state, snapshot, mode, request.clone()).await
    }
    .await;
    request.finish(&result).await;
    result
}

/// An accepted Explorer target owns only its native source binding, not its Root.
pub struct PreparedWorkspaceOpen {
    root_id: String,
    entry_id: String,
    generation: u64,
    kind: WorkspaceEntryKind,
    source: PreparedEntrySource,
}
enum PreparedEntrySource {
    Local {
        root_path: PathBuf,
        entry_path: PathBuf,
    },
    Remote {
        binding: Box<crate::remote_access::DeferredS3Binding>,
        relative_path: String,
    },
}
impl PreparedWorkspaceOpen {
    /// The startup-managed top-level format, where this accepted Explorer
    /// entry already has one. The shell uses this before it creates an Open
    /// request; other formats remain on their existing static path.
    pub fn startup_format_id(&self) -> Option<&'static str> {
        match self.kind {
            WorkspaceEntryKind::ParquetCandidate => Some("parquet"),
            WorkspaceEntryKind::PaimonTableCandidate => Some("paimon"),
            _ => None,
        }
    }

    pub fn access_intent(&self) -> Option<crate::connection_registry::SessionAccessIntent> {
        match &self.source {
            PreparedEntrySource::Local { .. } => None,
            PreparedEntrySource::Remote { binding, .. } => Some(binding.access_intent()),
        }
    }
    pub fn source_name(&self) -> String {
        match &self.source {
            PreparedEntrySource::Local { entry_path, .. } => entry_path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            PreparedEntrySource::Remote { relative_path, .. } => relative_path
                .rsplit('/')
                .find(|v| !v.is_empty())
                .unwrap_or_default()
                .to_owned(),
        }
    }
}
pub async fn prepare_workspace_open(
    state: &Workbench,
    root_id: &str,
    entry_id: &str,
) -> CommandResult<PreparedWorkspaceOpen> {
    let snapshot = entry_snapshot(&state.workspace_roots, root_id, entry_id).await?;
    let source = match snapshot.source {
        EntrySnapshotSource::Local {
            root_path,
            entry_path,
        } => PreparedEntrySource::Local {
            root_path,
            entry_path,
        },
        EntrySnapshotSource::Remote {
            scope,
            relative_path,
        } => PreparedEntrySource::Remote {
            binding: Box::new(scope.defer_open()),
            relative_path,
        },
    };
    Ok(PreparedWorkspaceOpen {
        root_id: snapshot.root_id,
        entry_id: snapshot.entry_id,
        generation: snapshot.generation,
        kind: snapshot.kind,
        source,
    })
}
pub async fn open_prepared_workspace_entry(
    state: &Workbench,
    prepared: PreparedWorkspaceOpen,
    mode: WorkspaceActivationMode,
    request: OpenRequest,
    lease: Option<crate::connection_registry::AccessLease>,
) -> Result<WorkspaceEntryActivation, SessionCommandError> {
    let result = async {
        request
            .admit(state)
            .await
            .map_err(SessionCommandError::Local)?;
        let source = match prepared.source {
            PreparedEntrySource::Local {
                root_path,
                entry_path,
            } => EntrySnapshotSource::Local {
                root_path,
                entry_path,
            },
            PreparedEntrySource::Remote {
                binding,
                relative_path,
            } => {
                let lease = lease.ok_or_else(|| {
                    SessionCommandError::Local("Remote Open requires fresh access".into())
                })?;
                let scope = binding
                    .bind(lease)
                    .map_err(|e| SessionCommandError::Local(e.to_string()))?;
                EntrySnapshotSource::Remote {
                    scope,
                    relative_path,
                }
            }
        };
        let snapshot = EntrySnapshot {
            root_id: prepared.root_id,
            entry_id: prepared.entry_id,
            generation: prepared.generation,
            kind: prepared.kind,
            source,
        };
        activate_prepared_entry_with_typed_error(state, snapshot, mode, request.clone()).await
    }
    .await;
    request.finish(&result).await;
    result
}

async fn activate_prepared_entry(
    state: &Workbench,
    mut snapshot: EntrySnapshot,
    mode: WorkspaceActivationMode,
    open_request_id: OpenRequest,
) -> CommandResult<WorkspaceEntryActivation> {
    promote_remote_paimon_candidate(&state.workspace_roots, &mut snapshot).await?;
    if snapshot.kind == WorkspaceEntryKind::PaimonTableCandidate {
        if matches!(snapshot.source, EntrySnapshotSource::Remote { .. }) {
            return activate_remote_paimon_with_typed_error(state, snapshot, mode, open_request_id)
                .await
                .map_err(|error| error.to_string());
        }
        return activate_paimon_table(state, snapshot, mode, open_request_id).await;
    }
    if snapshot.kind == WorkspaceEntryKind::DeltaTableCandidate {
        if matches!(snapshot.source, EntrySnapshotSource::Remote { .. }) {
            return activate_remote_delta_with_typed_error(state, snapshot, mode, open_request_id)
                .await
                .map_err(|error| error.to_string());
        }
        return activate_delta_table(state, snapshot, mode, open_request_id).await;
    }
    if snapshot.kind == WorkspaceEntryKind::HudiTableCandidate {
        if matches!(snapshot.source, EntrySnapshotSource::Remote { .. }) {
            return activate_remote_hudi_with_typed_error(state, snapshot, mode, open_request_id)
                .await
                .map_err(|error| error.to_string());
        }
        return activate_hudi_table(state, snapshot, mode, open_request_id).await;
    }
    if snapshot.kind == WorkspaceEntryKind::IcebergMetadataCandidate
        && matches!(snapshot.source, EntrySnapshotSource::Remote { .. })
    {
        return activate_remote_iceberg_with_typed_error(state, snapshot, mode, open_request_id)
            .await
            .map_err(|error| error.to_string());
    }
    if matches!(&snapshot.source, EntrySnapshotSource::Remote { .. }) {
        return match snapshot.kind {
            WorkspaceEntryKind::ParquetCandidate => {
                activate_remote_parquet(state, snapshot, mode, open_request_id).await
            }
            WorkspaceEntryKind::OrcCandidate
            | WorkspaceEntryKind::AvroCandidate
            | WorkspaceEntryKind::CsvCandidate => {
                activate_remote_format_with_typed_error(state, snapshot, mode, open_request_id)
                    .await
                    .map_err(|error| error.to_string())
            }
            WorkspaceEntryKind::IcebergMetadataCandidate => {
                unreachable!("remote Iceberg activation returned above")
            }
            WorkspaceEntryKind::DeltaTableCandidate => {
                activate_remote_delta_with_typed_error(state, snapshot, mode, open_request_id)
                    .await
                    .map_err(|error| error.to_string())
            }
            WorkspaceEntryKind::HudiTableCandidate => {
                Err("Remote Hudi activation is not implemented".to_owned())
            }
            _ => Err("The remote Workspace entry is not an inspectable file".to_owned()),
        };
    }
    let (local_root_path, entry_path) = match &snapshot.source {
        EntrySnapshotSource::Local {
            root_path,
            entry_path,
        } => (root_path.clone(), entry_path.clone()),
        EntrySnapshotSource::Remote { .. } => unreachable!("remote activation returned above"),
    };
    let validation_snapshot = snapshot.clone();
    let validated =
        tokio::task::spawn_blocking(move || validate_workspace_file(&validation_snapshot))
            .await
            .map_err(|error| format!("Workspace activation worker failed: {error}"))??;

    if matches!(mode, WorkspaceActivationMode::FocusOrOpen) {
        let existing = state
            .sessions
            .read()
            .await
            .iter()
            .filter_map(|(session_id, session)| match session {
                InspectionSession::Parquet(parquet)
                    if parquet
                        .subject
                        .matches_revision(&validated.path, validated.stamp) =>
                {
                    Some((
                        session_id.clone(),
                        source_revision(&validated.path, validated.stamp),
                    ))
                }
                InspectionSession::Orc(orc)
                    if orc.source.matches_local(&validated.path, validated.stamp) =>
                {
                    Some((
                        session_id.clone(),
                        source_revision(&validated.path, validated.stamp),
                    ))
                }
                InspectionSession::Avro(avro)
                    if avro.source.matches_local(&validated.path, validated.stamp) =>
                {
                    Some((
                        session_id.clone(),
                        source_revision(&validated.path, validated.stamp),
                    ))
                }
                InspectionSession::Csv(csv)
                    if csv.source.matches_local(&validated.path, validated.stamp) =>
                {
                    Some((
                        session_id.clone(),
                        source_revision(&validated.path, validated.stamp),
                    ))
                }
                InspectionSession::Iceberg(iceberg)
                    if matches!(
                        &iceberg.source,
                        super::IcebergSessionSource::Local {
                            metadata_json,
                            metadata_stamp,
                            ..
                        } if metadata_json == &validated.path
                            && *metadata_stamp == validated.stamp
                    ) =>
                {
                    Some((session_id.clone(), iceberg.overview.source_revision.clone()))
                }
                // A Paimon table Session that happens to contain this file is a
                // different Inspection Target, not this one (ADR-0021).
                _ => None,
            })
            .collect::<Vec<_>>();
        if let Some((_, existing_revision)) = existing.first() {
            return Ok(WorkspaceEntryActivation::Existing {
                session_ids: existing
                    .iter()
                    .map(|(session_id, _)| session_id.clone())
                    .collect(),
                source_revision: existing_revision.clone(),
            });
        }
    }

    let path = validated.path;
    let policy = state.open_budget_policy().await;
    let request_id = open_request_id;
    let (attempt, staged) = match snapshot.kind {
        WorkspaceEntryKind::ParquetCandidate => {
            let attempt =
                super::begin_local_parquet_open_attempt(state, request_id, policy).await?;
            let session_number = state
                .session_sequence
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
                + 1;
            let staged = stage_standalone_parquet_session(path, session_number, &attempt)
                .await
                .map(|(current, audit)| {
                    let opened_path = current.subject.path().to_path_buf();
                    (
                        InspectionSession::Parquet(Box::new(current)),
                        PublicationAudit::parquet(audit),
                        opened_path,
                    )
                });
            (attempt.into_attempt(), staged)
        }
        WorkspaceEntryKind::OrcCandidate => {
            let attempt = begin_open_attempt(state, request_id, policy).await?;
            let session_number = state
                .session_sequence
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
                + 1;
            let staged = async {
                let (current, audit) =
                    stage_orc_session(path, session_number, &attempt.policy, &attempt.runtime)
                        .await?;
                let opened_path = current.source.local_path()?;
                Ok((
                    InspectionSession::Orc(Arc::new(current)),
                    PublicationAudit::parquet(audit),
                    opened_path,
                ))
            }
            .await;
            (attempt, staged)
        }
        WorkspaceEntryKind::AvroCandidate => {
            let attempt = begin_open_attempt(state, request_id, policy).await?;
            let session_number = state
                .session_sequence
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
                + 1;
            let staged = async {
                let (current, audit) =
                    stage_avro_session(path, session_number, &attempt.policy, &attempt.runtime)
                        .await?;
                let opened_path = current.source.local_path()?;
                Ok((
                    InspectionSession::Avro(Arc::new(current)),
                    PublicationAudit::parquet(audit),
                    opened_path,
                ))
            }
            .await;
            (attempt, staged)
        }
        WorkspaceEntryKind::CsvCandidate => {
            let attempt = begin_open_attempt(state, request_id, policy).await?;
            let session_number = state
                .session_sequence
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
                + 1;
            let staged = async {
                let (current, audit) =
                    stage_csv_session(path, session_number, &attempt.policy, &attempt.runtime)
                        .await?;
                let opened_path = current.source.local_path()?;
                Ok((
                    InspectionSession::Csv(Arc::new(current)),
                    PublicationAudit::parquet(audit),
                    opened_path,
                ))
            }
            .await;
            (attempt, staged)
        }
        WorkspaceEntryKind::IcebergMetadataCandidate => {
            let attempt = super::begin_iceberg_open_attempt(state, request_id, policy).await?;
            let session_number = state
                .session_sequence
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
                + 1;
            let staged = async {
                let (current, audit) = super::stage_iceberg_session(
                    local_root_path,
                    path,
                    session_number,
                    &attempt.policy,
                    &attempt.runtime,
                )
                .await?;
                let (_, opened_path, _) = current.source.local_source()?;
                Ok((
                    InspectionSession::Iceberg(Arc::new(current)),
                    audit,
                    opened_path,
                ))
            }
            .await;
            (attempt, staged)
        }
        _ => {
            let attempt = begin_open_attempt(state, request_id, policy).await?;
            state
                .session_sequence
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            (
                attempt,
                Err("The Workspace file is not an inspectable candidate".to_owned()),
            )
        }
    };
    let result = async {
        let (opened, audit, opened_path) = staged?;
        if opened_path != entry_path {
            return Err(
                "The Workspace file resolved to a different location while it was being opened. Try again."
                    .to_string(),
            );
        }
        publish_open(state, &attempt, opened, audit).await
    }
    .await;
    let overview = settle_open_result(state, &attempt, result).await?;
    Ok(WorkspaceEntryActivation::Opened {
        overview: Box::new(overview),
    })
}

async fn activate_prepared_entry_with_typed_error(
    state: &Workbench,
    mut snapshot: EntrySnapshot,
    mode: WorkspaceActivationMode,
    open_request_id: OpenRequest,
) -> Result<WorkspaceEntryActivation, SessionCommandError> {
    promote_remote_paimon_candidate(&state.workspace_roots, &mut snapshot)
        .await
        .map_err(SessionCommandError::Local)?;
    if matches!(snapshot.source, EntrySnapshotSource::Remote { .. }) {
        if snapshot.kind == WorkspaceEntryKind::PaimonTableCandidate {
            return activate_remote_paimon_with_typed_error(state, snapshot, mode, open_request_id)
                .await;
        }
        if snapshot.kind == WorkspaceEntryKind::HudiTableCandidate {
            return activate_remote_hudi_with_typed_error(state, snapshot, mode, open_request_id)
                .await;
        }
        if snapshot.kind == WorkspaceEntryKind::DeltaTableCandidate {
            return activate_remote_delta_with_typed_error(state, snapshot, mode, open_request_id)
                .await;
        }
        if snapshot.kind == WorkspaceEntryKind::IcebergMetadataCandidate {
            return activate_remote_iceberg_with_typed_error(
                state,
                snapshot,
                mode,
                open_request_id,
            )
            .await;
        }
        return match snapshot.kind {
            WorkspaceEntryKind::ParquetCandidate => {
                activate_remote_parquet_with_typed_error(state, snapshot, mode, open_request_id)
                    .await
            }
            WorkspaceEntryKind::OrcCandidate
            | WorkspaceEntryKind::AvroCandidate
            | WorkspaceEntryKind::CsvCandidate => {
                activate_remote_format_with_typed_error(state, snapshot, mode, open_request_id)
                    .await
            }
            _ => Err(remote_operation_error(
                RemoteSessionOperation::Open,
                snapshot.entry_id,
                RemoteOperationErrorCode::InvalidScope,
                None,
            )),
        };
    }
    activate_prepared_entry(state, snapshot, mode, open_request_id)
        .await
        .map_err(SessionCommandError::Local)
}

async fn activate_remote_parquet(
    state: &Workbench,
    snapshot: EntrySnapshot,
    mode: WorkspaceActivationMode,
    open_request_id: OpenRequest,
) -> CommandResult<WorkspaceEntryActivation> {
    activate_remote_parquet_with_typed_error(state, snapshot, mode, open_request_id)
        .await
        .map_err(|error| error.to_string())
}

async fn activate_remote_format_with_typed_error(
    state: &Workbench,
    snapshot: EntrySnapshot,
    mode: WorkspaceActivationMode,
    open_request_id: OpenRequest,
) -> Result<WorkspaceEntryActivation, SessionCommandError> {
    let operation_kind = RemoteSessionOperation::Open;
    let operation_scope = snapshot.entry_id.clone();
    let format = match snapshot.kind {
        WorkspaceEntryKind::OrcCandidate => RemoteStandaloneFormat::Orc,
        WorkspaceEntryKind::AvroCandidate => RemoteStandaloneFormat::Avro,
        WorkspaceEntryKind::CsvCandidate => RemoteStandaloneFormat::Csv,
        _ => {
            return Err(remote_operation_error(
                operation_kind,
                operation_scope,
                RemoteOperationErrorCode::InvalidScope,
                None,
            ));
        }
    };
    let (scope, relative_path) = match &snapshot.source {
        EntrySnapshotSource::Remote {
            scope,
            relative_path,
        } => (scope.clone(), relative_path.clone()),
        EntrySnapshotSource::Local { .. } => {
            return Err(remote_operation_error(
                operation_kind,
                operation_scope,
                RemoteOperationErrorCode::InvalidScope,
                None,
            ));
        }
    };
    if matches!(mode, WorkspaceActivationMode::FocusOrOpen) {
        let observation = scope.begin_read(crate::remote_access::RemoteReadPurpose::LiveRead);
        let observed = observation.observe(&relative_path).await.map_err(|error| {
            remote_operation_error_from_access(
                operation_kind,
                operation_scope.clone(),
                error.code(),
                Some(observation.failed_summary()),
            )
        })?;
        let existing = state
            .sessions
            .read()
            .await
            .iter()
            .filter_map(|(session_id, session)| {
                let (matches_format, overview_revision, source) = match session {
                    InspectionSession::Orc(session) => (
                        matches!(format, RemoteStandaloneFormat::Orc),
                        session.overview.source_revision.as_str(),
                        &session.source,
                    ),
                    InspectionSession::Avro(session) => (
                        matches!(format, RemoteStandaloneFormat::Avro),
                        session.overview.source_revision.as_str(),
                        &session.source,
                    ),
                    InspectionSession::Csv(session) => (
                        matches!(format, RemoteStandaloneFormat::Csv),
                        session.overview.source_revision.as_str(),
                        &session.source,
                    ),
                    _ => return None,
                };
                let super::FormatFileSessionSource::Remote {
                    scope: session_scope,
                    relative_key,
                    object,
                    ..
                } = source
                else {
                    return None;
                };
                (matches_format
                    && relative_key == &relative_path
                    && scope.same_binding(session_scope)
                    && observed.same_revision_as(object))
                .then(|| (session_id.clone(), overview_revision.to_owned()))
            })
            .collect::<Vec<_>>();
        if let Some((_, source_revision)) = existing.first().cloned() {
            return Ok(WorkspaceEntryActivation::Existing {
                session_ids: existing.into_iter().map(|(id, _)| id).collect(),
                source_revision,
            });
        }
    }
    let policy = state.open_budget_policy().await;
    let request_id = open_request_id;
    let attempt = begin_open_attempt(state, request_id, policy)
        .await
        .map_err(SessionCommandError::Local)?;
    let session_number = state
        .session_sequence
        .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        + 1;
    let result = async {
        let (opened, audit) =
            stage_remote_format_session_with_typed_error(RemoteFormatStageRequest {
                expected: None,
                scope,
                relative_key: relative_path,
                session_number,
                format,
                policy: &attempt.policy,
                runtime: &attempt.runtime,
                cancellation: attempt.remote_cancellation.clone(),
                remote_progress: &attempt.remote_progress,
                error_scope: operation_scope.clone(),
            })
            .await?;
        publish_open(state, &attempt, opened, PublicationAudit::parquet(audit))
            .await
            .map_err(SessionCommandError::Local)
    }
    .await;
    match result {
        Ok(overview) => settle_open_result(state, &attempt, Ok(overview))
            .await
            .map(|overview| WorkspaceEntryActivation::Opened {
                overview: Box::new(overview),
            })
            .map_err(SessionCommandError::Local),
        Err(error) => {
            let _ =
                settle_open_result::<FileOverview>(state, &attempt, Err(error.to_string())).await;
            Err(error)
        }
    }
}

async fn activate_remote_parquet_with_typed_error(
    state: &Workbench,
    snapshot: EntrySnapshot,
    mode: WorkspaceActivationMode,
    open_request_id: OpenRequest,
) -> Result<WorkspaceEntryActivation, SessionCommandError> {
    let operation_kind = RemoteSessionOperation::Open;
    let operation_scope = snapshot.entry_id.clone();
    if snapshot.kind != WorkspaceEntryKind::ParquetCandidate {
        return Err(remote_operation_error(
            operation_kind,
            operation_scope,
            RemoteOperationErrorCode::InvalidScope,
            None,
        ));
    }
    let (scope, relative_path) = match &snapshot.source {
        EntrySnapshotSource::Remote {
            scope,
            relative_path,
        } => (scope.clone(), relative_path.clone()),
        EntrySnapshotSource::Local { .. } => {
            return Err(remote_operation_error(
                operation_kind,
                operation_scope,
                RemoteOperationErrorCode::InvalidScope,
                None,
            ));
        }
    };

    if matches!(mode, WorkspaceActivationMode::FocusOrOpen) {
        let observation = scope.begin_read(crate::remote_access::RemoteReadPurpose::LiveRead);
        let observed = observation.observe(&relative_path).await.map_err(|error| {
            remote_operation_error_from_access(
                operation_kind,
                operation_scope.clone(),
                error.code(),
                Some(observation.failed_summary()),
            )
        })?;
        let existing = state
            .sessions
            .read()
            .await
            .iter()
            .filter_map(|(session_id, session)| match session {
                InspectionSession::Parquet(parquet) => match &parquet.source {
                    super::ParquetSessionSource::Remote {
                        scope: session_scope,
                        relative_key,
                        object,
                        ..
                    } if relative_key == &relative_path
                        && scope.same_binding(session_scope)
                        && observed.same_revision_as(object) =>
                    {
                        Some((
                            session_id.clone(),
                            parquet.overview.source_revision().to_owned(),
                        ))
                    }
                    _ => None,
                },
                InspectionSession::Paimon(_) => None,
                InspectionSession::Orc(_) => None,
                InspectionSession::Avro(_) => None,
                InspectionSession::Csv(_) => None,
                InspectionSession::Iceberg(_) => None,
                InspectionSession::Delta(_) => None,
                InspectionSession::Hudi(_) => None,
            })
            .collect::<Vec<_>>();
        if let Some((_, source_revision)) = existing.first().cloned() {
            return Ok(WorkspaceEntryActivation::Existing {
                session_ids: existing.into_iter().map(|(id, _)| id).collect(),
                source_revision,
            });
        }
    }

    let policy = state.open_budget_policy().await;
    let request_id = open_request_id;
    let attempt = begin_open_attempt(state, request_id, policy)
        .await
        .map_err(|_| {
            remote_operation_error(
                operation_kind,
                operation_scope.clone(),
                RemoteOperationErrorCode::AdmissionFailed,
                None,
            )
        })?;
    let session_number = state
        .session_sequence
        .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        + 1;
    let result = async {
        let (opened, audit) =
            stage_remote_parquet_session_with_typed_error(RemoteParquetStageRequest {
                expected: None,
                scope,
                relative_key: relative_path.clone(),
                session_number,
                policy: &attempt.policy,
                runtime: &attempt.runtime,
                cancellation: attempt.remote_cancellation.clone(),
                remote_progress: &attempt.remote_progress,
                error_scope: operation_scope.clone(),
            })
            .await?;
        match &opened.source {
            super::ParquetSessionSource::Remote { relative_key, .. }
                if relative_key == &relative_path => {}
            _ => {
                return Err(remote_operation_error(
                    operation_kind,
                    operation_scope.clone(),
                    RemoteOperationErrorCode::InvalidScope,
                    None,
                ));
            }
        }
        publish_open(
            state,
            &attempt,
            InspectionSession::Parquet(Box::new(opened)),
            PublicationAudit::parquet(audit),
        )
        .await
        .map_err(|_| {
            remote_operation_error(
                operation_kind,
                operation_scope,
                RemoteOperationErrorCode::AdmissionFailed,
                None,
            )
        })
    }
    .await;
    let overview = match result {
        Ok(overview) => settle_open_result(state, &attempt, Ok(overview))
            .await
            .map_err(|_| {
                remote_operation_error(
                    operation_kind,
                    snapshot.entry_id,
                    RemoteOperationErrorCode::AdmissionFailed,
                    None,
                )
            })?,
        Err(error) => {
            let _ =
                settle_open_result::<FileOverview>(state, &attempt, Err(error.to_string())).await;
            return Err(error);
        }
    };
    Ok(WorkspaceEntryActivation::Opened {
        overview: Box::new(overview),
    })
}

async fn activate_remote_paimon_with_typed_error(
    state: &Workbench,
    snapshot: EntrySnapshot,
    mode: WorkspaceActivationMode,
    open_request_id: OpenRequest,
) -> Result<WorkspaceEntryActivation, SessionCommandError> {
    let operation_kind = RemoteSessionOperation::Open;
    let operation_scope = snapshot.entry_id.clone();
    if snapshot.kind != WorkspaceEntryKind::PaimonTableCandidate {
        return Err(remote_operation_error(
            operation_kind,
            operation_scope,
            RemoteOperationErrorCode::InvalidScope,
            None,
        ));
    }
    let (scope, table_relative_prefix) = match &snapshot.source {
        EntrySnapshotSource::Remote {
            scope,
            relative_path,
        } => (scope.clone(), relative_path.clone()),
        EntrySnapshotSource::Local { .. } => {
            return Err(remote_operation_error(
                operation_kind,
                operation_scope,
                RemoteOperationErrorCode::InvalidScope,
                None,
            ));
        }
    };

    if matches!(mode, WorkspaceActivationMode::FocusOrOpen) {
        let existing = state
            .sessions
            .read()
            .await
            .iter()
            .filter_map(|(session_id, session)| match session {
                InspectionSession::Paimon(paimon) => match &paimon.source {
                    super::PaimonSessionSource::Remote {
                        table_relative_prefix: existing_prefix,
                        closure,
                        ..
                    } if existing_prefix == &table_relative_prefix
                        && scope.same_binding(&closure.scope()) =>
                    {
                        Some((
                            session_id.clone(),
                            paimon.format.overview().source_revision.clone(),
                        ))
                    }
                    _ => None,
                },
                InspectionSession::Parquet(_) => None,
                InspectionSession::Orc(_) => None,
                InspectionSession::Avro(_) => None,
                InspectionSession::Csv(_) => None,
                InspectionSession::Iceberg(_) => None,
                InspectionSession::Delta(_) => None,
                InspectionSession::Hudi(_) => None,
            })
            .collect::<Vec<_>>();
        if let Some((_, source_revision)) = existing.first().cloned() {
            return Ok(WorkspaceEntryActivation::Existing {
                session_ids: existing.into_iter().map(|(id, _)| id).collect(),
                source_revision,
            });
        }
    }

    let policy = state.open_budget_policy().await;
    let request_id = open_request_id;
    let attempt = begin_open_attempt(state, request_id, policy)
        .await
        .map_err(SessionCommandError::Local)?;
    let session_number = state
        .session_sequence
        .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        + 1;
    let result = async {
        let (opened, audit) =
            stage_remote_paimon_session_with_typed_error(RemotePaimonStageRequest {
                scope,
                table_relative_prefix: table_relative_prefix.clone(),
                session_number,
                policy: &attempt.policy,
                runtime: &attempt.runtime,
                cancellation: attempt.remote_cancellation.clone(),
                remote_progress: &attempt.remote_progress,
                error_scope: operation_scope.clone(),
            })
            .await?;
        match &opened.source {
            super::PaimonSessionSource::Remote {
                table_relative_prefix: opened_prefix,
                ..
            } if opened_prefix == &table_relative_prefix => {}
            _ => {
                return Err(remote_operation_error(
                    operation_kind,
                    operation_scope.clone(),
                    RemoteOperationErrorCode::InvalidScope,
                    None,
                ));
            }
        }
        publish_open(
            state,
            &attempt,
            InspectionSession::Paimon(std::sync::Arc::new(opened)),
            audit,
        )
        .await
        .map_err(|_| {
            remote_operation_error(
                operation_kind,
                operation_scope,
                RemoteOperationErrorCode::AdmissionFailed,
                None,
            )
        })
    }
    .await;
    let overview = match result {
        Ok(overview) => settle_open_result(state, &attempt, Ok(overview))
            .await
            .map_err(SessionCommandError::Local)?,
        Err(error) => {
            let _ =
                settle_open_result::<FileOverview>(state, &attempt, Err(error.to_string())).await;
            return Err(error);
        }
    };
    Ok(WorkspaceEntryActivation::Opened {
        overview: Box::new(overview),
    })
}

async fn activate_remote_iceberg_with_typed_error(
    state: &Workbench,
    snapshot: EntrySnapshot,
    mode: WorkspaceActivationMode,
    open_request_id: OpenRequest,
) -> Result<WorkspaceEntryActivation, SessionCommandError> {
    let operation = RemoteSessionOperation::Open;
    let error_scope = snapshot.entry_id.clone();
    let (scope, metadata_relative_key) = match &snapshot.source {
        EntrySnapshotSource::Remote {
            scope,
            relative_path,
        } if snapshot.kind == WorkspaceEntryKind::IcebergMetadataCandidate => {
            (scope.clone(), relative_path.clone())
        }
        _ => {
            return Err(remote_operation_error(
                operation,
                error_scope,
                RemoteOperationErrorCode::InvalidScope,
                None,
            ));
        }
    };
    if matches!(mode, WorkspaceActivationMode::FocusOrOpen) {
        let existing = state
            .sessions
            .read()
            .await
            .iter()
            .filter_map(|(id, session)| match session {
                InspectionSession::Iceberg(iceberg) => match &iceberg.source {
                    super::IcebergSessionSource::Remote {
                        metadata_relative_key: current,
                        closure,
                        ..
                    } if current == &metadata_relative_key
                        && scope.same_binding(&closure.scope()) =>
                    {
                        Some((id.clone(), iceberg.overview.source_revision.clone()))
                    }
                    _ => None,
                },
                _ => None,
            })
            .collect::<Vec<_>>();
        if let Some((_, source_revision)) = existing.first().cloned() {
            return Ok(WorkspaceEntryActivation::Existing {
                session_ids: existing.into_iter().map(|(id, _)| id).collect(),
                source_revision,
            });
        }
    }
    let policy = state.open_budget_policy().await;
    let request_id = open_request_id;
    let attempt = super::begin_iceberg_open_attempt(state, request_id, policy)
        .await
        .map_err(SessionCommandError::Local)?;
    let session_number = state
        .session_sequence
        .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        + 1;
    let result = async {
        let (opened, audit) = super::stage_remote_iceberg_session_with_typed_error(
            super::RemoteIcebergStageRequest {
                scope,
                metadata_relative_key,
                session_number,
                policy: &attempt.policy,
                runtime: &attempt.runtime,
                cancellation: attempt.remote_cancellation.clone(),
                remote_progress: &attempt.remote_progress,
                error_scope: error_scope.clone(),
            },
        )
        .await?;
        publish_open(
            state,
            &attempt,
            InspectionSession::Iceberg(Arc::new(opened)),
            audit,
        )
        .await
        .map_err(SessionCommandError::Local)
    }
    .await;
    let overview = match result {
        Ok(overview) => settle_open_result(state, &attempt, Ok(overview))
            .await
            .map_err(SessionCommandError::Local)?,
        Err(error) => {
            let _ =
                settle_open_result::<FileOverview>(state, &attempt, Err(error.to_string())).await;
            return Err(error);
        }
    };
    Ok(WorkspaceEntryActivation::Opened {
        overview: Box::new(overview),
    })
}

async fn activate_remote_hudi_with_typed_error(
    state: &Workbench,
    snapshot: EntrySnapshot,
    mode: WorkspaceActivationMode,
    open_request_id: OpenRequest,
) -> Result<WorkspaceEntryActivation, SessionCommandError> {
    let operation = RemoteSessionOperation::Open;
    let error_scope = snapshot.entry_id.clone();
    let (scope, table_relative_prefix) = match &snapshot.source {
        EntrySnapshotSource::Remote {
            scope,
            relative_path,
        } if snapshot.kind == WorkspaceEntryKind::HudiTableCandidate => {
            (scope.clone(), relative_path.clone())
        }
        _ => {
            return Err(remote_operation_error(
                operation,
                error_scope,
                RemoteOperationErrorCode::InvalidScope,
                None,
            ));
        }
    };
    if matches!(mode, WorkspaceActivationMode::FocusOrOpen) {
        let existing = state
            .sessions
            .read()
            .await
            .iter()
            .filter_map(|(id, session)| match session {
                InspectionSession::Hudi(hudi) => match &hudi.source {
                    super::HudiSessionSource::Remote {
                        table_relative_prefix: current,
                        closure,
                        ..
                    } if current == &table_relative_prefix
                        && scope.same_binding(&closure.scope()) =>
                    {
                        Some((id.clone(), hudi.overview.source_revision.clone()))
                    }
                    _ => None,
                },
                _ => None,
            })
            .collect::<Vec<_>>();
        if let Some((_, source_revision)) = existing.first().cloned() {
            return Ok(WorkspaceEntryActivation::Existing {
                session_ids: existing.into_iter().map(|(id, _)| id).collect(),
                source_revision,
            });
        }
    }
    let policy = state.open_budget_policy().await;
    let request_id = open_request_id;
    let attempt = super::begin_hudi_open_attempt(state, request_id, policy)
        .await
        .map_err(SessionCommandError::Local)?;
    let session_number = state
        .session_sequence
        .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        + 1;
    let result = async {
        let (opened, audit) =
            super::stage_remote_hudi_session_with_typed_error(super::RemoteHudiStageRequest {
                scope,
                table_relative_prefix: table_relative_prefix.clone(),
                session_number,
                policy: &attempt.policy,
                runtime: &attempt.runtime,
                cancellation: attempt.remote_cancellation.clone(),
                remote_progress: &attempt.remote_progress,
                error_scope: error_scope.clone(),
            })
            .await?;
        publish_open(
            state,
            &attempt,
            InspectionSession::Hudi(Arc::new(opened)),
            audit,
        )
        .await
        .map_err(SessionCommandError::Local)
    }
    .await;
    let overview = match result {
        Ok(overview) => settle_open_result(state, &attempt, Ok(overview))
            .await
            .map_err(SessionCommandError::Local)?,
        Err(error) => {
            let _ =
                settle_open_result::<FileOverview>(state, &attempt, Err(error.to_string())).await;
            return Err(error);
        }
    };
    Ok(WorkspaceEntryActivation::Opened {
        overview: Box::new(overview),
    })
}

async fn activate_remote_delta_with_typed_error(
    state: &Workbench,
    snapshot: EntrySnapshot,
    mode: WorkspaceActivationMode,
    open_request_id: OpenRequest,
) -> Result<WorkspaceEntryActivation, SessionCommandError> {
    let operation_kind = RemoteSessionOperation::Open;
    let error_scope = snapshot.entry_id.clone();
    let (scope, table_relative_prefix) = match &snapshot.source {
        EntrySnapshotSource::Remote {
            scope,
            relative_path,
        } if snapshot.kind == WorkspaceEntryKind::DeltaTableCandidate => {
            (scope.clone(), relative_path.clone())
        }
        _ => {
            return Err(remote_operation_error(
                operation_kind,
                error_scope,
                RemoteOperationErrorCode::InvalidScope,
                None,
            ));
        }
    };
    if matches!(mode, WorkspaceActivationMode::FocusOrOpen) {
        let existing = state
            .sessions
            .read()
            .await
            .iter()
            .filter_map(|(id, session)| match session {
                InspectionSession::Delta(delta) => match &delta.source {
                    super::DeltaSessionSource::Remote {
                        table_relative_prefix: current,
                        closure,
                        ..
                    } if current == &table_relative_prefix
                        && scope.same_binding(&closure.scope()) =>
                    {
                        Some((
                            id.clone(),
                            delta.overview.source_revision.clone(),
                            closure.clone(),
                        ))
                    }
                    _ => None,
                },
                _ => None,
            })
            .collect::<Vec<_>>();
        for (session_id, source_revision, closure) in existing {
            let observation = scope.begin_read(RemoteReadPurpose::LiveRead);
            match closure.validate_with_operation(&observation).await {
                Ok(()) => {
                    return Ok(WorkspaceEntryActivation::Existing {
                        session_ids: vec![session_id],
                        source_revision,
                    });
                }
                Err(error)
                    if matches!(
                        error.code(),
                        crate::remote_access::RemoteAccessErrorCode::ObjectChanged
                            | crate::remote_access::RemoteAccessErrorCode::ObjectNotFound
                    ) => {}
                Err(error) => {
                    return Err(remote_operation_error_from_access(
                        operation_kind,
                        error_scope,
                        error.code(),
                        Some(observation.failed_summary()),
                    ));
                }
            }
        }
    }
    let policy = state.open_budget_policy().await;
    let request_id = open_request_id;
    let attempt = super::begin_delta_open_attempt(state, request_id, policy)
        .await
        .map_err(SessionCommandError::Local)?;
    let session_number = state
        .session_sequence
        .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        + 1;
    let result = async {
        let (opened, audit) =
            super::stage_remote_delta_session_with_typed_error(super::RemoteDeltaStageRequest {
                scope,
                table_relative_prefix,
                session_number,
                policy: &attempt.policy,
                runtime: &attempt.runtime,
                cancellation: attempt.remote_cancellation.clone(),
                remote_progress: &attempt.remote_progress,
                error_scope: error_scope.clone(),
            })
            .await?;
        publish_open(
            state,
            &attempt,
            InspectionSession::Delta(Arc::new(opened)),
            audit,
        )
        .await
        .map_err(SessionCommandError::Local)
    }
    .await;
    let overview = match result {
        Ok(overview) => settle_open_result(state, &attempt, Ok(overview))
            .await
            .map_err(SessionCommandError::Local)?,
        Err(error) => {
            let _ =
                settle_open_result::<FileOverview>(state, &attempt, Err(error.to_string())).await;
            return Err(error);
        }
    };
    Ok(WorkspaceEntryActivation::Opened {
        overview: Box::new(overview),
    })
}

async fn activate_delta_table(
    state: &Workbench,
    snapshot: EntrySnapshot,
    mode: WorkspaceActivationMode,
    open_request_id: OpenRequest,
) -> CommandResult<WorkspaceEntryActivation> {
    let (root_path, entry_path) = match &snapshot.source {
        EntrySnapshotSource::Local {
            root_path,
            entry_path,
        } => (root_path.clone(), entry_path.clone()),
        EntrySnapshotSource::Remote { .. } => {
            return Err("Remote Delta activation is not implemented".to_owned());
        }
    };
    let table_root =
        tokio::task::spawn_blocking(move || validate_workspace_directory(&root_path, &entry_path))
            .await
            .map_err(|error| format!("Workspace activation worker failed: {error}"))??;
    let policy = open_request_id.admit(state).await?;

    if matches!(mode, WorkspaceActivationMode::FocusOrOpen) {
        let observation = prisena_delta::select_current_local(DeltaCurrentLocalOpen {
            table_root: table_root.clone(),
            limits: delta_open_limits(&policy)?,
        })
        .await
        .map_err(|error| error.to_string())?;
        let version = observation.version().as_str().to_owned();
        let fingerprint = observation.log_fingerprint().to_owned();
        let existing = state
            .sessions
            .read()
            .await
            .iter()
            .filter_map(|(session_id, session)| match session {
                InspectionSession::Delta(delta)
                    if matches!(
                        &delta.source,
                        super::DeltaSessionSource::Local { table_root: current }
                            if current == &table_root
                    ) && delta.overview.format.bound_version.version.as_str() == version
                        && delta.overview.format.bound_version.log_fingerprint == fingerprint =>
                {
                    Some((session_id.clone(), delta.overview.source_revision.clone()))
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        if let Some((_, source_revision)) = existing.first().cloned() {
            return Ok(WorkspaceEntryActivation::Existing {
                session_ids: existing.into_iter().map(|(id, _)| id).collect(),
                source_revision,
            });
        }
    }

    let request_id = open_request_id;
    let attempt = begin_delta_open_attempt(state, request_id, policy).await?;
    let session_number = state
        .session_sequence
        .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        + 1;
    let result = async {
        let (opened, audit) = stage_delta_session(
            table_root.clone(),
            session_number,
            &attempt.policy,
            &attempt.runtime,
        )
        .await?;
        if !matches!(
            &opened.source,
            super::DeltaSessionSource::Local { table_root: current } if current == &table_root
        ) {
            return Err(
                "The Workspace Delta table resolved to a different location while it was being opened. Try again."
                    .to_owned(),
            );
        }
        publish_open(
            state,
            &attempt,
            InspectionSession::Delta(std::sync::Arc::new(opened)),
            audit,
        )
        .await
    }
    .await;
    let overview = settle_open_result(state, &attempt, result).await?;
    Ok(WorkspaceEntryActivation::Opened {
        overview: Box::new(overview),
    })
}

async fn activate_hudi_table(
    state: &Workbench,
    snapshot: EntrySnapshot,
    mode: WorkspaceActivationMode,
    open_request_id: OpenRequest,
) -> CommandResult<WorkspaceEntryActivation> {
    let (root_path, entry_path) = match &snapshot.source {
        EntrySnapshotSource::Local {
            root_path,
            entry_path,
        } => (root_path.clone(), entry_path.clone()),
        EntrySnapshotSource::Remote { .. } => {
            return Err("Remote Hudi activation is not implemented".to_owned());
        }
    };
    let table_root =
        tokio::task::spawn_blocking(move || validate_workspace_directory(&root_path, &entry_path))
            .await
            .map_err(|error| format!("Workspace activation worker failed: {error}"))??;
    if !is_hudi_table_candidate(&table_root) {
        return Err("The Workspace directory is no longer a Hudi table candidate".to_owned());
    }

    if matches!(mode, WorkspaceActivationMode::FocusOrOpen) {
        let candidates = state
            .sessions
            .read()
            .await
            .iter()
            .filter_map(|(session_id, session)| match session {
                InspectionSession::Hudi(hudi)
                    if matches!(&hudi.source, super::HudiSessionSource::Local { table_root: root } if root == &table_root) => {
                    Some((session_id.clone(), Arc::clone(hudi)))
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        let mut existing = Vec::new();
        for (session_id, hudi) in candidates {
            if hudi.ensure_query_sources_unchanged().await.is_ok() {
                existing.push((session_id, hudi.overview.source_revision.clone()));
            }
        }
        if let Some((_, source_revision)) = existing.first().cloned() {
            return Ok(WorkspaceEntryActivation::Existing {
                session_ids: existing.into_iter().map(|(id, _)| id).collect(),
                source_revision,
            });
        }
    }

    let policy = state.open_budget_policy().await;
    let request_id = open_request_id;
    let attempt = super::begin_hudi_open_attempt(state, request_id, policy).await?;
    let session_number = state
        .session_sequence
        .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        + 1;
    let result = async {
        let (opened, audit) = super::stage_hudi_session(
            table_root.clone(),
            session_number,
            &attempt.policy,
            &attempt.runtime,
        )
        .await?;
        if !matches!(&opened.source, super::HudiSessionSource::Local { table_root: root } if root == &table_root) {
            return Err(
                "The Workspace Hudi table resolved to a different location while it was being opened. Try again."
                    .to_owned(),
            );
        }
        publish_open(
            state,
            &attempt,
            InspectionSession::Hudi(Arc::new(opened)),
            audit,
        )
        .await
    }
    .await;
    let overview = settle_open_result(state, &attempt, result).await?;
    Ok(WorkspaceEntryActivation::Opened {
        overview: Box::new(overview),
    })
}

/// Activate a discovered Paimon table directory.
///
/// A table directory is revalidated as a directory rather than as a file, and
/// its identity is the canonical directory path. Two Sessions on the same
/// directory can still hold different snapshots, so focus-or-open matches on
/// the directory alone and lets the caller see the Revision each one bound.
async fn activate_paimon_table(
    state: &Workbench,
    snapshot: EntrySnapshot,
    mode: WorkspaceActivationMode,
    open_request_id: OpenRequest,
) -> CommandResult<WorkspaceEntryActivation> {
    let (root_path, entry_path) = match &snapshot.source {
        EntrySnapshotSource::Local {
            root_path,
            entry_path,
        } => (root_path.clone(), entry_path.clone()),
        EntrySnapshotSource::Remote { .. } => {
            return Err("Remote Paimon activation is not implemented".to_owned());
        }
    };
    let validation_snapshot = snapshot.clone();
    let table_dir = tokio::task::spawn_blocking(move || {
        let _ = validation_snapshot;
        validate_workspace_directory(&root_path, &entry_path)
    })
    .await
    .map_err(|error| format!("Workspace activation worker failed: {error}"))??;

    if matches!(mode, WorkspaceActivationMode::FocusOrOpen) {
        let existing = state
            .sessions
            .read()
            .await
            .iter()
            .filter_map(|(session_id, session)| match session {
                InspectionSession::Paimon(paimon)
                    if matches!(paimon.source, super::PaimonSessionSource::Local)
                        && paimon.format.table_dir() == table_dir =>
                {
                    Some((
                        session_id.clone(),
                        paimon.format.overview().source_revision.clone(),
                    ))
                }
                // A Parquet Session on a file inside this table is a different
                // Inspection Target, not this one (ADR-0021).
                _ => None,
            })
            .collect::<Vec<_>>();
        if let Some((_, source_revision)) = existing.first().cloned() {
            return Ok(WorkspaceEntryActivation::Existing {
                session_ids: existing.into_iter().map(|(id, _)| id).collect(),
                source_revision,
            });
        }
    }

    let policy = state.open_budget_policy().await;
    let request_id = open_request_id;
    let attempt = begin_open_attempt(state, request_id, policy).await?;
    let session_number = state
        .session_sequence
        .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        + 1;
    let result = async {
        let (opened, audit) = stage_paimon_session(
            table_dir.clone(),
            session_number,
            &attempt.policy,
            &attempt.runtime,
        )
        .await?;
        if opened.format.table_dir() != table_dir {
            return Err(
                "The Workspace table resolved to a different location while it was being opened. Try again."
                    .to_string(),
            );
        }
        publish_open(
            state,
            &attempt,
            InspectionSession::Paimon(std::sync::Arc::new(opened)),
            audit,
        )
        .await
    }
    .await;
    let overview = settle_open_result(state, &attempt, result).await?;
    Ok(WorkspaceEntryActivation::Opened {
        overview: Box::new(overview),
    })
}

pub(super) async fn remove_workspace_root_inner(
    roots: &RwLock<WorkspaceRootRegistry>,
    root_id: &str,
) -> bool {
    roots.write().await.roots.remove(root_id).is_some()
}

pub(super) async fn close_workspace_path_inner(roots: &RwLock<WorkspaceRootRegistry>) -> bool {
    !std::mem::take(&mut roots.write().await.roots).is_empty()
}

pub(super) async fn has_open_workspace_root(roots: &RwLock<WorkspaceRootRegistry>) -> bool {
    !roots.read().await.roots.is_empty()
}

pub(super) async fn mounted_root_generation_matches(
    roots: &RwLock<WorkspaceRootRegistry>,
    mount_id: &str,
    generation: u64,
) -> bool {
    roots.read().await.roots.values().any(|root| {
        root.generation == generation
            && matches!(
                &root.source,
                WorkspaceRootSource::Remote {
                    mount_id: current,
                    ..
                } if current == mount_id
            )
    })
}

pub(super) async fn current_workspace_root(
    roots: &RwLock<WorkspaceRootRegistry>,
) -> Option<LocalWorkspaceRoot> {
    roots
        .read()
        .await
        .roots
        .values()
        .next()
        .map(|root| root.summary.clone())
}

/// Called only by explicit native generation, never by discovery itself. A
/// Root remains a read-only discovery scope; the returned authority admits
/// creation solely through the generator's new-child output contract.
pub(super) async fn authorize_generation_output(
    roots: &RwLock<WorkspaceRootRegistry>,
    root_id: &str,
) -> Result<
    prisena_generator::runtime::OutputDirectoryAuthorization,
    prisena_generator::GenerationError,
> {
    use prisena_generator::GenerationError;
    let path = {
        let registry = roots.read().await;
        let root = registry.roots.get(root_id).ok_or_else(|| {
            GenerationError::new(
                "notFound",
                "The current Workspace directory is no longer open.",
            )
        })?;
        match &root.source {
            WorkspaceRootSource::Local { path } => path.clone(),
            WorkspaceRootSource::Remote { .. } => {
                return Err(GenerationError::new(
                    "invalidRequest",
                    "Choose a local output directory when the Workspace is remote.",
                ));
            }
        }
    };
    tokio::task::spawn_blocking(move || {
        prisena_generator::runtime::OutputDirectoryAuthorization::new(path)
    })
    .await
    .map_err(|_| {
        GenerationError::new(
            "directoryUnavailable",
            "Could not inspect the output directory.",
        )
    })?
}

fn open_local_directory_page(
    root_path: PathBuf,
    directory_path: PathBuf,
    limit: usize,
) -> CommandResult<(ScannedDirectory, Option<LocalDirectoryContinuation>)> {
    let directory_path = validate_workspace_directory(&root_path, &directory_path)?;
    let entries = fs::read_dir(&directory_path).map_err(|error| {
        format!(
            "Could not list Workspace directory `{}`: {error}",
            directory_path.display()
        )
    })?;
    scan_local_directory_page(
        LocalDirectoryContinuation {
            root_path: root_path.to_path_buf(),
            directory_path,
            entries,
            pending: None,
            inspected: 0,
            retained: 0,
        },
        limit,
    )
}

fn scan_local_directory_page(
    mut continuation: LocalDirectoryContinuation,
    limit: usize,
) -> CommandResult<(ScannedDirectory, Option<LocalDirectoryContinuation>)> {
    validate_workspace_directory(&continuation.root_path, &continuation.directory_path)?;
    let mut candidates = Vec::with_capacity(limit);
    let mut truncated = false;

    while candidates.len() < limit && continuation.retained < MAX_VISIBLE_ENTRIES_PER_DIRECTORY {
        let Some(entry) = next_local_structural_entry(&mut continuation, &mut truncated)? else {
            return Ok((
                ScannedDirectory {
                    entries: candidates,
                    truncated,
                },
                None,
            ));
        };
        let scanned = scanned_local_entry(&continuation.root_path, entry)?;
        continuation.retained += 1;
        candidates.push(scanned);
    }

    if continuation.retained >= MAX_VISIBLE_ENTRIES_PER_DIRECTORY
        || continuation.inspected >= MAX_DIRECTORY_SCAN_ENTRIES
    {
        truncated = true;
        return Ok((
            ScannedDirectory {
                entries: candidates,
                truncated,
            },
            None,
        ));
    }

    continuation.pending = next_local_structural_entry(&mut continuation, &mut truncated)?;
    if continuation.pending.is_none() {
        Ok((
            ScannedDirectory {
                entries: candidates,
                truncated,
            },
            None,
        ))
    } else {
        Ok((
            ScannedDirectory {
                entries: candidates,
                truncated: false,
            },
            Some(continuation),
        ))
    }
}

fn next_local_structural_entry(
    continuation: &mut LocalDirectoryContinuation,
    truncated: &mut bool,
) -> CommandResult<Option<fs::DirEntry>> {
    if let Some(entry) = continuation.pending.take() {
        return Ok(Some(entry));
    }
    loop {
        if continuation.inspected >= MAX_DIRECTORY_SCAN_ENTRIES {
            *truncated = true;
            return Ok(None);
        }
        let Some(result) = continuation.entries.next() else {
            return Ok(None);
        };
        continuation.inspected += 1;
        let entry = match result {
            Ok(entry) => entry,
            Err(_) => continue,
        };
        let file_type = match entry.file_type() {
            Ok(file_type) => file_type,
            Err(_) => continue,
        };
        if file_type.is_symlink() || (!file_type.is_dir() && !file_type.is_file()) {
            continue;
        }
        return Ok(Some(entry));
    }
}

fn scanned_local_entry(root_path: &Path, entry: fs::DirEntry) -> CommandResult<ScannedEntry> {
    let file_type = entry
        .file_type()
        .map_err(|error| format!("Could not inspect a Workspace directory entry: {error}"))?;
    let (structural_kind, kind) = if file_type.is_dir() {
        (
            WorkspaceStructuralKind::Directory,
            WorkspaceEntryKind::Directory,
        )
    } else {
        (
            WorkspaceStructuralKind::File,
            WorkspaceEntryKind::ParquetCandidate,
        )
    };
    let path = entry.path();
    let relative_display_path = path
        .strip_prefix(root_path)
        .unwrap_or(&path)
        .to_string_lossy()
        .into_owned();
    Ok(ScannedEntry {
        name: entry.file_name().to_string_lossy().into_owned(),
        path,
        structural_kind,
        kind,
        relative_display_path,
    })
}

fn validate_workspace_directory(root_path: &Path, directory_path: &Path) -> CommandResult<PathBuf> {
    let root_metadata = fs::symlink_metadata(root_path)
        .map_err(|error| format!("The Workspace Root is no longer accessible: {error}"))?;
    if root_metadata.file_type().is_symlink() || !root_metadata.is_dir() {
        return Err("The Workspace Root is no longer a regular directory".to_string());
    }
    let canonical_root = root_path
        .canonicalize()
        .map_err(|error| format!("Could not revalidate Workspace Root: {error}"))?;
    if canonical_root != root_path {
        return Err("The Workspace Root now resolves to a different location".to_string());
    }

    let metadata = fs::symlink_metadata(directory_path)
        .map_err(|error| format!("The Workspace directory is no longer accessible: {error}"))?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err("The Workspace entry is no longer a regular directory".to_string());
    }
    let canonical_directory = directory_path
        .canonicalize()
        .map_err(|error| format!("Could not revalidate Workspace directory: {error}"))?;
    if canonical_directory != directory_path {
        return Err(
            "The Workspace directory now resolves through a symlink or to a different location"
                .to_string(),
        );
    }
    if canonical_directory != root_path && !canonical_directory.starts_with(root_path) {
        return Err("The Workspace directory resolves outside its selected root".to_string());
    }
    Ok(canonical_directory)
}

fn validate_workspace_file(snapshot: &EntrySnapshot) -> CommandResult<ValidatedWorkspaceFile> {
    let (root_path, entry_path) = match &snapshot.source {
        EntrySnapshotSource::Local {
            root_path,
            entry_path,
        } => (root_path, entry_path),
        EntrySnapshotSource::Remote { .. } => {
            return Err(
                "A remote Workspace entry cannot enter the local file validator".to_owned(),
            );
        }
    };
    validate_workspace_directory(root_path, root_path)?;
    let metadata = fs::symlink_metadata(entry_path)
        .map_err(|error| format!("The Workspace file is no longer accessible: {error}"))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err("The Workspace entry is no longer a regular file".to_string());
    }
    let expected_candidate = match snapshot.kind {
        WorkspaceEntryKind::ParquetCandidate => is_parquet_candidate(entry_path),
        WorkspaceEntryKind::OrcCandidate => is_orc_candidate(entry_path),
        WorkspaceEntryKind::AvroCandidate => is_avro_candidate(entry_path),
        WorkspaceEntryKind::CsvCandidate => is_csv_candidate(entry_path),
        WorkspaceEntryKind::IcebergMetadataCandidate => is_iceberg_metadata_candidate(entry_path),
        WorkspaceEntryKind::DeltaTableCandidate => is_delta_table_candidate(entry_path),
        _ => false,
    };
    if !expected_candidate {
        return Err("The Workspace entry is no longer a recognized file candidate".to_string());
    }
    let canonical = entry_path
        .canonicalize()
        .map_err(|error| format!("Could not revalidate Workspace file: {error}"))?;
    if canonical != *entry_path {
        return Err(
            "The Workspace file now resolves through a symlink or to a different location"
                .to_string(),
        );
    }
    if canonical == *root_path || !canonical.starts_with(root_path) {
        return Err("The Workspace file resolves outside its selected root".to_string());
    }
    let canonical_metadata = fs::symlink_metadata(&canonical)
        .map_err(|error| format!("Could not inspect revalidated Workspace file: {error}"))?;
    if canonical_metadata.file_type().is_symlink() || !canonical_metadata.is_file() {
        return Err("The Workspace entry is no longer a regular file".to_string());
    }
    let stamp = file_stamp(&canonical_metadata)?;
    Ok(ValidatedWorkspaceFile {
        path: canonical,
        stamp,
    })
}

fn store_local_page(
    registry: &mut WorkspaceRootRegistry,
    root_id: &str,
    parent_entry_id: Option<String>,
    generation: u64,
    listing_epoch: u64,
    mut scanned: ScannedDirectory,
    continuation: Option<LocalDirectoryContinuation>,
) -> CommandResult<WorkspaceEntryPage> {
    let (cached_directories, cached_entries, listing_entries, replace_listing) = {
        let root = registry
            .roots
            .get(root_id)
            .ok_or_else(|| workspace_root_not_open(root_id))?;
        (
            root.listings.len(),
            root.entries.len(),
            root.listings
                .get(&parent_entry_id)
                .map_or(0, |listing| listing.entry_ids.len()),
            !root.listings.contains_key(&parent_entry_id),
        )
    };
    if replace_listing && cached_directories >= MAX_CACHED_DIRECTORIES_PER_ROOT {
        return Err(directory_cache_limit_error());
    }
    if !replace_listing && listing_entries == 0 {
        return Err(
            "The local Workspace continuation no longer has a current directory listing".to_owned(),
        );
    }
    enforce_entry_cache_limit(&mut scanned, cached_entries);
    let remaining_visible = MAX_VISIBLE_ENTRIES_PER_DIRECTORY.saturating_sub(listing_entries);
    if scanned.entries.len() > remaining_visible {
        scanned.entries.truncate(remaining_visible);
        scanned.truncated = true;
    }

    let ids = allocate_references(registry, "workspace-entry", scanned.entries.len())?;
    let can_continue = continuation.is_some() && !scanned.truncated;
    let items = {
        let root = registry
            .roots
            .get_mut(root_id)
            .ok_or_else(|| workspace_root_not_open(root_id))?;
        if root.generation != generation
            || root.listing_epochs.get(&parent_entry_id) != Some(&listing_epoch)
        {
            return Err(
                "The Workspace directory was refreshed while its listing was in flight. Retry."
                    .to_owned(),
            );
        }
        let mut items = Vec::with_capacity(scanned.entries.len());
        let mut entry_ids = Vec::with_capacity(scanned.entries.len());
        for (scanned_entry, entry_id) in scanned.entries.into_iter().zip(ids) {
            let summary = WorkspaceEntry {
                entry_id: entry_id.clone(),
                parent_entry_id: parent_entry_id.clone(),
                structural_kind: scanned_entry.structural_kind,
                recognition: WorkspaceEntryRecognition::Checking,
                kind: scanned_entry.kind,
                name: scanned_entry.name,
                relative_display_path: scanned_entry.relative_display_path,
            };
            items.push(summary.clone());
            root.entries.insert(
                entry_id.clone(),
                WorkspaceEntryRecord {
                    summary,
                    source: WorkspaceEntrySource::Local {
                        path: scanned_entry.path,
                    },
                    generation,
                    published: true,
                },
            );
            entry_ids.push(entry_id);
        }
        let listing = root
            .listings
            .entry(parent_entry_id.clone())
            .or_insert_with(|| DirectoryListing {
                generation,
                entry_ids: Vec::new(),
                truncated: false,
                complete: false,
            });
        if listing.generation != generation {
            return Err("The local Workspace listing belongs to an older generation".to_owned());
        }
        listing.entry_ids.extend(entry_ids);
        listing.truncated |= scanned.truncated;
        listing.complete = listing.truncated || !can_continue;
        items
    };

    let next_cursor = if can_continue {
        let cursor_id = allocate_reference(registry, "workspace-cursor")?;
        let root = registry
            .roots
            .get_mut(root_id)
            .ok_or_else(|| workspace_root_not_open(root_id))?;
        evict_idle_cursor_for_capacity(root)?;
        root.cursors.insert(
            cursor_id.clone(),
            CursorRecord::Local {
                generation,
                listing_epoch,
                parent_entry_id: parent_entry_id.clone(),
                continuation: Box::new(continuation.expect("continuation was checked above")),
            },
        );
        Some(cursor_id)
    } else {
        None
    };
    let truncated = registry
        .roots
        .get(root_id)
        .and_then(|root| root.listings.get(&parent_entry_id))
        .is_some_and(|listing| listing.truncated);
    Ok(WorkspaceEntryPage {
        root_id: root_id.to_owned(),
        parent_entry_id,
        generation,
        items,
        next_cursor,
        truncated,
    })
}

fn store_remote_page(
    registry: &mut WorkspaceRootRegistry,
    root_id: &str,
    parent_entry_id: Option<String>,
    generation: u64,
    listing_epoch: u64,
    mut page: RemoteDirectoryPage,
) -> CommandResult<WorkspaceEntryPage> {
    let replace_listing = registry
        .roots
        .get(root_id)
        .is_some_and(|root| !root.listings.contains_key(&parent_entry_id));
    {
        let root = registry
            .roots
            .get_mut(root_id)
            .ok_or_else(|| workspace_root_not_open(root_id))?;
        if root.generation != generation {
            return Err(
                "The Workspace Root changed while its directory was being listed. Retry the listing."
                    .to_owned(),
            );
        }
        if root.listing_epochs.get(&parent_entry_id) != Some(&listing_epoch) {
            return Err(
                "The Workspace directory was refreshed while its listing was in flight. Retry."
                    .to_owned(),
            );
        }
        if !matches!(root.source, WorkspaceRootSource::Remote { .. }) {
            return Err("The Workspace Root no longer uses the object-store adapter".to_owned());
        }
        if replace_listing {
            if !root.listings.contains_key(&parent_entry_id)
                && root.listings.len() >= MAX_CACHED_DIRECTORIES_PER_ROOT
            {
                return Err(directory_cache_limit_error());
            }
        } else if !root.listings.contains_key(&parent_entry_id) {
            return Err(
                "The remote Workspace continuation no longer has a current directory listing"
                    .to_owned(),
            );
        }
    }

    let (cached_entries, listing_entries) = {
        let root = registry
            .roots
            .get(root_id)
            .expect("the remote Workspace Root was validated above");
        (
            root.entries.len(),
            root.listings
                .get(&parent_entry_id)
                .map_or(0, |listing| listing.entry_ids.len()),
        )
    };
    let remaining_visible = MAX_VISIBLE_ENTRIES_PER_DIRECTORY.saturating_sub(listing_entries);
    let remaining_cached = MAX_CACHED_ENTRIES_PER_ROOT.saturating_sub(cached_entries);
    let retained = page
        .entries
        .len()
        .min(remaining_visible)
        .min(remaining_cached);
    let bounds_truncated = retained < page.entries.len();
    page.entries.truncate(retained);
    let ids = allocate_references(registry, "workspace-entry", page.entries.len())?;
    let root = registry
        .roots
        .get_mut(root_id)
        .ok_or_else(|| workspace_root_not_open(root_id))?;
    let mut items = Vec::with_capacity(page.entries.len());
    let mut entry_ids = Vec::with_capacity(page.entries.len());
    for (remote, entry_id) in page.entries.into_iter().zip(ids) {
        let summary = WorkspaceEntry {
            entry_id: entry_id.clone(),
            parent_entry_id: parent_entry_id.clone(),
            structural_kind: match remote.kind {
                RemoteDirectoryEntryKind::Directory
                | RemoteDirectoryEntryKind::PaimonTableCandidate => {
                    WorkspaceStructuralKind::Directory
                }
                RemoteDirectoryEntryKind::File | RemoteDirectoryEntryKind::ParquetCandidate => {
                    WorkspaceStructuralKind::File
                }
            },
            recognition: WorkspaceEntryRecognition::Checking,
            kind: match remote.kind {
                RemoteDirectoryEntryKind::Directory => WorkspaceEntryKind::Directory,
                RemoteDirectoryEntryKind::PaimonTableCandidate => {
                    WorkspaceEntryKind::PaimonTableCandidate
                }
                RemoteDirectoryEntryKind::File | RemoteDirectoryEntryKind::ParquetCandidate => {
                    WorkspaceEntryKind::ParquetCandidate
                }
            },
            name: remote.name,
            relative_display_path: remote.relative_path.clone(),
        };
        items.push(summary.clone());
        root.entries.insert(
            entry_id.clone(),
            WorkspaceEntryRecord {
                summary,
                source: WorkspaceEntrySource::Remote {
                    relative_path: remote.relative_path,
                },
                generation,
                published: true,
            },
        );
        entry_ids.push(entry_id);
    }
    let has_continuation = page.continuation.is_some();
    let listing = root
        .listings
        .entry(parent_entry_id.clone())
        .or_insert_with(|| DirectoryListing {
            generation,
            entry_ids: Vec::new(),
            truncated: false,
            complete: false,
        });
    if listing.generation != generation {
        return Err("The remote Workspace listing belongs to an older generation".to_owned());
    }
    listing.entry_ids.extend(entry_ids);
    listing.truncated |= page.truncated || bounds_truncated;
    listing.complete = listing.truncated || !has_continuation;

    let next_cursor = if !listing.truncated {
        if let Some(continuation) = page.continuation {
            let cursor_id = allocate_reference(registry, "workspace-cursor")?;
            let root = registry
                .roots
                .get_mut(root_id)
                .expect("the remote Workspace Root remains present");
            evict_idle_cursor_for_capacity(root)?;
            root.cursors.insert(
                cursor_id.clone(),
                CursorRecord::Remote {
                    generation,
                    listing_epoch,
                    parent_entry_id: parent_entry_id.clone(),
                    continuation,
                },
            );
            Some(cursor_id)
        } else {
            None
        }
    } else {
        None
    };
    let truncated = registry
        .roots
        .get(root_id)
        .and_then(|root| root.listings.get(&parent_entry_id))
        .is_some_and(|listing| listing.truncated);
    if let Some(root) = registry.roots.get_mut(root_id) {
        finish_directory_listing(root, &parent_entry_id, listing_epoch);
    }
    Ok(WorkspaceEntryPage {
        root_id: root_id.to_owned(),
        parent_entry_id,
        generation,
        items,
        next_cursor,
        truncated,
    })
}

/// Serves a directory already listed in the current generation. `limit` bounds
/// a page a Cursor is resuming; `None` means serve the remainder, which is what
/// a cursor-less re-visit asks for. Within one generation such a re-visit
/// re-aligns the caller with the whole resident listing rather than restarting
/// it — every entry is already in memory and bounded by
/// `MAX_VISIBLE_ENTRIES_PER_DIRECTORY`, so there is nothing left to page.
fn page_cached_listing(
    registry: &mut WorkspaceRootRegistry,
    root_id: &str,
    parent_entry_id: Option<String>,
    offset: usize,
    limit: Option<usize>,
) -> CommandResult<WorkspaceEntryPage> {
    let (generation, listing_epoch, items, next_offset, truncated) = {
        let root = registry
            .roots
            .get(root_id)
            .ok_or_else(|| workspace_root_not_open(root_id))?;
        let listing = root.listings.get(&parent_entry_id).ok_or_else(|| {
            "The requested Workspace directory has not been listed in the current generation"
                .to_string()
        })?;
        if listing.generation != root.generation {
            return Err(
                "The requested Workspace directory belongs to an older generation".to_string(),
            );
        }
        let start = offset.min(listing.entry_ids.len());
        let end = limit
            .map_or(listing.entry_ids.len(), |limit| start.saturating_add(limit))
            .min(listing.entry_ids.len());
        let items = listing.entry_ids[start..end]
            .iter()
            .filter_map(|entry_id| root.entries.get(entry_id))
            .map(|entry| entry.summary.clone())
            .collect::<Vec<_>>();
        (
            root.generation,
            *root.listing_epochs.get(&parent_entry_id).ok_or_else(|| {
                "The requested Workspace directory has no current listing epoch".to_owned()
            })?,
            items,
            (end < listing.entry_ids.len()).then_some(end),
            listing.truncated,
        )
    };

    if let Some(root) = registry.roots.get_mut(root_id) {
        for item in &items {
            if let Some(entry) = root.entries.get_mut(&item.entry_id) {
                entry.published = true;
            }
        }
    }

    let next_cursor = if let Some(next_offset) = next_offset {
        let cursor_id = allocate_reference(registry, "workspace-cursor")?;
        let root = registry
            .roots
            .get_mut(root_id)
            .ok_or_else(|| workspace_root_not_open(root_id))?;
        evict_idle_cursor_for_capacity(root)?;
        root.cursors.insert(
            cursor_id.clone(),
            CursorRecord::Cached {
                generation,
                listing_epoch,
                parent_entry_id: parent_entry_id.clone(),
                offset: next_offset,
            },
        );
        Some(cursor_id)
    } else {
        None
    };

    Ok(WorkspaceEntryPage {
        root_id: root_id.to_string(),
        parent_entry_id,
        generation,
        items,
        next_cursor,
        truncated,
    })
}

fn validate_cursor_binding(
    registry: &WorkspaceRootRegistry,
    root_id: &str,
    generation: u64,
    listing_epoch: u64,
    cursor_parent: Option<&str>,
    requested_parent: Option<&str>,
) -> CommandResult<()> {
    if cursor_parent != requested_parent {
        return Err("The Workspace cursor does not belong to the requested directory".to_owned());
    }
    let root = registry
        .roots
        .get(root_id)
        .ok_or_else(|| workspace_root_not_open(root_id))?;
    if generation != root.generation {
        return Err(
            "The Workspace cursor belongs to an older root generation. Restart the directory listing."
                .to_owned(),
        );
    }
    let parent_key = cursor_parent.map(str::to_owned);
    if root.listing_epochs.get(&parent_key) != Some(&listing_epoch) {
        return Err(
            "The Workspace cursor belongs to an older directory listing. Refresh the directory."
                .to_owned(),
        );
    }
    Ok(())
}

fn evict_idle_cursor_for_capacity(root: &mut WorkspaceRoot) -> CommandResult<()> {
    while root.cursors.len() >= MAX_ACTIVE_CURSORS_PER_ROOT {
        let Some(idle) = root.cursors.iter().find_map(|(id, cursor)| {
            (!matches!(cursor, CursorRecord::InFlight { .. })).then(|| id.clone())
        }) else {
            return Err(
                "All Workspace cursor slots are currently in use. Wait for an active listing."
                    .to_owned(),
            );
        };
        root.cursors.remove(&idle);
    }
    Ok(())
}

fn begin_directory_listing(
    root: &mut WorkspaceRoot,
    parent_entry_id: Option<String>,
) -> CommandResult<u64> {
    if root.active_listings.contains(&parent_entry_id) {
        return Err(
            "This Workspace directory is already being listed. Wait for it to finish.".to_owned(),
        );
    }
    root.listing_sequence = root.listing_sequence.checked_add(1).ok_or_else(|| {
        "The Workspace directory listing counter is exhausted; remove and add the Root again."
            .to_owned()
    })?;
    let epoch = root.listing_sequence;
    root.listing_epochs.insert(parent_entry_id.clone(), epoch);
    root.active_listings.insert(parent_entry_id);
    Ok(epoch)
}

fn validate_listing_epoch(
    registry: &WorkspaceRootRegistry,
    root_id: &str,
    generation: u64,
    parent_entry_id: &Option<String>,
    listing_epoch: u64,
) -> CommandResult<()> {
    ensure_generation(registry, root_id, generation)?;
    let root = registry
        .roots
        .get(root_id)
        .expect("generation validation checked the root");
    if root.listing_epochs.get(parent_entry_id) != Some(&listing_epoch) {
        return Err(
            "The Workspace directory was refreshed while its listing was in flight. Retry."
                .to_owned(),
        );
    }
    Ok(())
}

fn finish_directory_listing(
    root: &mut WorkspaceRoot,
    parent_entry_id: &Option<String>,
    listing_epoch: u64,
) {
    if root.listing_epochs.get(parent_entry_id) == Some(&listing_epoch) {
        root.active_listings.remove(parent_entry_id);
    }
}

fn discard_directory_listing(root: &mut WorkspaceRoot, parent_entry_id: &Option<String>) {
    let mut removed_parents = BTreeSet::from([parent_entry_id.clone()]);
    let mut pending_entries = root
        .listings
        .remove(parent_entry_id)
        .map_or_else(Vec::new, |listing| listing.entry_ids);
    while let Some(entry_id) = pending_entries.pop() {
        let child_parent = Some(entry_id.clone());
        if let Some(child_listing) = root.listings.remove(&child_parent) {
            pending_entries.extend(child_listing.entry_ids);
        }
        removed_parents.insert(child_parent);
        root.entries.remove(&entry_id);
    }
    for removed_parent in &removed_parents {
        root.listing_epochs.remove(removed_parent);
        root.active_listings.remove(removed_parent);
    }
    let generation = root.generation;
    let listing_epochs = root.listing_epochs.clone();
    root.cursors.retain(|_, cursor| match cursor {
        CursorRecord::Cached {
            generation: cursor_generation,
            listing_epoch,
            parent_entry_id: cursor_parent,
            ..
        }
        | CursorRecord::Remote {
            generation: cursor_generation,
            listing_epoch,
            parent_entry_id: cursor_parent,
            ..
        }
        | CursorRecord::Local {
            generation: cursor_generation,
            listing_epoch,
            parent_entry_id: cursor_parent,
            ..
        }
        | CursorRecord::InFlight {
            generation: cursor_generation,
            listing_epoch,
            parent_entry_id: cursor_parent,
            ..
        } => {
            *cursor_generation == generation
                && listing_epochs.get(cursor_parent) == Some(listing_epoch)
                && !removed_parents.contains(cursor_parent)
        }
    });
}

fn remote_listing_error(error: crate::remote_access::RemoteAccessError) -> String {
    format!("Remote Workspace listing failed ({:?})", error.code())
}

async fn entry_snapshot(
    roots: &RwLock<WorkspaceRootRegistry>,
    root_id: &str,
    entry_id: &str,
) -> CommandResult<EntrySnapshot> {
    let registry = roots.read().await;
    let root = registry
        .roots
        .get(root_id)
        .ok_or_else(|| workspace_root_not_open(root_id))?;
    let entry = root.entries.get(entry_id).ok_or_else(|| {
        format!("Workspace entry `{entry_id}` is unknown or stale. Refresh the Workspace Root.")
    })?;
    if entry.generation != root.generation {
        return Err(format!(
            "Workspace entry `{entry_id}` belongs to an older root generation. Refresh the Workspace Root."
        ));
    }
    let source = match (&root.source, &entry.source) {
        (
            WorkspaceRootSource::Local { path: root_path },
            WorkspaceEntrySource::Local { path: entry_path },
        ) => EntrySnapshotSource::Local {
            root_path: root_path.clone(),
            entry_path: entry_path.clone(),
        },
        (
            WorkspaceRootSource::Remote { scope, .. },
            WorkspaceEntrySource::Remote { relative_path },
        ) => EntrySnapshotSource::Remote {
            scope: scope.clone(),
            relative_path: relative_path.clone(),
        },
        _ => {
            return Err("The Workspace entry no longer belongs to its Root adapter".to_owned());
        }
    };
    let kind = match entry.summary.recognition {
        WorkspaceEntryRecognition::Candidate {
            target_kind: WorkspaceCandidateKind::Paimon,
        } => WorkspaceEntryKind::PaimonTableCandidate,
        WorkspaceEntryRecognition::Candidate {
            target_kind: WorkspaceCandidateKind::Iceberg,
        } => WorkspaceEntryKind::IcebergMetadataCandidate,
        WorkspaceEntryRecognition::Candidate {
            target_kind: WorkspaceCandidateKind::Delta,
        } => WorkspaceEntryKind::DeltaTableCandidate,
        WorkspaceEntryRecognition::Candidate {
            target_kind: WorkspaceCandidateKind::Hudi,
        } => WorkspaceEntryKind::HudiTableCandidate,
        WorkspaceEntryRecognition::Candidate {
            target_kind: WorkspaceCandidateKind::Parquet,
        } => WorkspaceEntryKind::ParquetCandidate,
        WorkspaceEntryRecognition::Candidate {
            target_kind: WorkspaceCandidateKind::Orc,
        } => WorkspaceEntryKind::OrcCandidate,
        WorkspaceEntryRecognition::Candidate {
            target_kind: WorkspaceCandidateKind::Avro,
        } => WorkspaceEntryKind::AvroCandidate,
        WorkspaceEntryRecognition::Candidate {
            target_kind: WorkspaceCandidateKind::Csv,
        } => WorkspaceEntryKind::CsvCandidate,
        WorkspaceEntryRecognition::Checking => {
            return Err(format!(
                "Workspace entry `{entry_id}` is still being recognized. Try again when its status settles."
            ));
        }
        WorkspaceEntryRecognition::NotTarget => {
            return Err(format!(
                "Workspace entry `{entry_id}` is not an inspectable target."
            ));
        }
        WorkspaceEntryRecognition::Unavailable { .. } => {
            return Err(format!(
                "Workspace entry `{entry_id}` could not be recognized. Retry recognition first."
            ));
        }
    };
    Ok(EntrySnapshot {
        root_id: root_id.to_string(),
        entry_id: entry_id.to_string(),
        generation: root.generation,
        kind,
        source,
    })
}

async fn promote_remote_paimon_candidate(
    roots: &RwLock<WorkspaceRootRegistry>,
    snapshot: &mut EntrySnapshot,
) -> CommandResult<()> {
    if snapshot.kind != WorkspaceEntryKind::Directory {
        return Ok(());
    }
    let EntrySnapshotSource::Remote {
        scope,
        relative_path,
    } = &snapshot.source
    else {
        return Ok(());
    };
    let candidate = if scope
        .is_hudi_table(relative_path)
        .await
        .map_err(remote_listing_error)?
    {
        WorkspaceEntryKind::HudiTableCandidate
    } else if scope
        .is_delta_table(relative_path)
        .await
        .map_err(remote_listing_error)?
    {
        WorkspaceEntryKind::DeltaTableCandidate
    } else if scope
        .is_paimon_table(relative_path)
        .await
        .map_err(remote_listing_error)?
    {
        WorkspaceEntryKind::PaimonTableCandidate
    } else {
        return Err(format!(
            "Workspace entry `{}` is a plain remote directory. Only inspectable candidates can be activated.",
            snapshot.entry_id
        ));
    };
    let mut registry = roots.write().await;
    let root = registry
        .roots
        .get_mut(&snapshot.root_id)
        .ok_or_else(|| workspace_root_not_open(&snapshot.root_id))?;
    if root.generation != snapshot.generation {
        return Err(
            "The Workspace Root changed while the remote table was being recognized. Retry."
                .to_owned(),
        );
    }
    let entry = root.entries.get_mut(&snapshot.entry_id).ok_or_else(|| {
        format!(
            "Workspace entry `{}` is unknown or stale. Refresh the Workspace Root.",
            snapshot.entry_id
        )
    })?;
    entry.summary.kind = candidate;
    snapshot.kind = candidate;
    Ok(())
}

fn ensure_generation(
    registry: &WorkspaceRootRegistry,
    root_id: &str,
    generation: u64,
) -> CommandResult<()> {
    let root = registry
        .roots
        .get(root_id)
        .ok_or_else(|| workspace_root_not_open(root_id))?;
    if root.generation != generation {
        return Err(
            "The Workspace Root changed while its directory was being listed. Retry the listing."
                .to_string(),
        );
    }
    Ok(())
}

fn workspace_page_limit(requested: Option<usize>) -> usize {
    match requested {
        None | Some(0) => DEFAULT_WORKSPACE_PAGE_LIMIT,
        Some(limit) => limit.min(MAX_WORKSPACE_PAGE_LIMIT),
    }
}

fn enforce_entry_cache_limit(scanned: &mut ScannedDirectory, cached_entries: usize) {
    let remaining = MAX_CACHED_ENTRIES_PER_ROOT.saturating_sub(cached_entries);
    if scanned.entries.len() > remaining {
        scanned.entries.truncate(remaining);
        scanned.truncated = true;
    }
}

fn directory_cache_limit_error() -> String {
    format!(
        "This Workspace Root has reached its cache limit of {MAX_CACHED_DIRECTORIES_PER_ROOT} listed directories. Refresh the root before opening more directories."
    )
}

fn allocate_reference(registry: &mut WorkspaceRootRegistry, prefix: &str) -> CommandResult<String> {
    registry.reference_sequence = registry.reference_sequence.checked_add(1).ok_or_else(|| {
        "The Workspace reference counter is exhausted; restart the application.".to_string()
    })?;
    Ok(make_scoped_id(prefix, registry.reference_sequence))
}

fn allocate_references(
    registry: &mut WorkspaceRootRegistry,
    prefix: &str,
    count: usize,
) -> CommandResult<Vec<String>> {
    (0..count)
        .map(|_| allocate_reference(registry, prefix))
        .collect()
}

fn workspace_root_not_open(root_id: &str) -> String {
    format!("Workspace Root `{root_id}` is not open")
}

fn is_parquet_candidate(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            extension.eq_ignore_ascii_case("parquet") || extension.eq_ignore_ascii_case("pq")
        })
}

fn is_orc_candidate(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("orc"))
}

fn is_avro_candidate(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("avro"))
}

fn is_csv_candidate(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("csv"))
}

#[cfg(test)]
mod tests {
    use std::fs::{self, File};
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::*;
    use crate::{inspection_session, make_scoped_id};

    static TEST_SEQUENCE: AtomicU64 = AtomicU64::new(0);

    struct DeclaredTestRecognizer;
    struct BoundDeclaredTestRecognizer;

    impl WorkspaceFormatRecognizer for DeclaredTestRecognizer {
        fn bind_local_root(
            &self,
            _root: &Path,
        ) -> CommandResult<Arc<dyn BoundWorkspaceFormatRecognizer>> {
            Ok(Arc::new(BoundDeclaredTestRecognizer))
        }
    }

    impl BoundWorkspaceFormatRecognizer for BoundDeclaredTestRecognizer {
        fn recognize(&self, candidate_relative_path: &Path) -> WorkspaceFormatRecognition {
            if candidate_relative_path == Path::new("declared.target") {
                WorkspaceFormatRecognition::Candidate {
                    format_id: "paimon".into(),
                }
            } else {
                WorkspaceFormatRecognition::NotTarget
            }
        }
    }

    struct TestDirectory {
        path: PathBuf,
    }

    impl TestDirectory {
        fn new(label: &str) -> Self {
            let sequence = TEST_SEQUENCE.fetch_add(1, Ordering::Relaxed) + 1;
            let path = std::env::temp_dir().join(format!(
                "prisena-workspace-root-{label}-{}",
                make_scoped_id("test", sequence)
            ));
            fs::create_dir(&path).expect("test Workspace Root should be created");
            Self { path }
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let temp_root = std::env::temp_dir();
            if self.path.starts_with(&temp_root) && self.path != temp_root {
                let _ = fs::remove_dir_all(&self.path);
            }
        }
    }

    async fn add_test_root(state: &Workbench, path: &Path) -> LocalWorkspaceRoot {
        let prepared = prepare_local_workspace_root(path.to_path_buf())
            .expect("test Workspace Root should validate");
        register_local_workspace_root(&state.workspace_roots, &prepared)
            .await
            .expect("test Workspace Root should register")
    }

    async fn list_root(state: &Workbench, root_id: &str, limit: usize) -> WorkspaceEntryPage {
        list_workspace_entries_inner(state, root_id, None, None, Some(limit))
            .await
            .expect("root directory should list")
    }

    async fn recognize_page(
        state: &Workbench,
        root_id: &str,
        generation: u64,
    ) -> WorkspaceEntryRecognitionBatch {
        recognize_workspace_entries_inner(state, root_id, generation, 64)
            .await
            .expect("published Workspace entries should recognize")
    }

    #[tokio::test]
    async fn registering_a_root_replaces_the_one_already_open() {
        let state = Workbench::default();
        let first_directory = TestDirectory::new("root-first");
        let second_directory = TestDirectory::new("root-second");

        let first = add_test_root(&state, &first_directory.path).await;
        let duplicate = add_test_root(&state, &first_directory.path).await;
        assert_eq!(
            first.root_id, duplicate.root_id,
            "re-opening the same folder should keep its Root"
        );

        let second = add_test_root(&state, &second_directory.path).await;
        assert_ne!(first.root_id, second.root_id);
        assert_eq!(
            state.workspace_roots.read().await.roots.len(),
            1,
            "only the newly opened Root should remain"
        );
        let error = list_workspace_entries_inner(&state, &first.root_id, None, None, None)
            .await
            .expect_err("the superseded Root should no longer resolve");
        assert!(error.contains(&first.root_id));
    }

    #[tokio::test]
    async fn a_cursorless_relist_serves_the_whole_cached_listing() {
        let state = Workbench::default();
        let directory = TestDirectory::new("relist");
        let inner = directory.path.join("inner");
        let nested = inner.join("nested");
        fs::create_dir(&inner).expect("inner directory should exist");
        fs::create_dir(&nested).expect("nested directory should exist");
        for ordinal in 0..25 {
            File::create(inner.join(format!("inner-{ordinal:03}.parquet")))
                .expect("candidate should be created");
        }
        for ordinal in 0..12 {
            File::create(nested.join(format!("nested-{ordinal:03}.parquet")))
                .expect("candidate should be created");
        }
        let root = add_test_root(&state, &directory.path).await;
        let root_page = list_root(&state, &root.root_id, 100).await;
        let inner_id = root_page
            .items
            .iter()
            .find(|entry| entry.name == "inner")
            .expect("inner directory should be listed")
            .entry_id
            .clone();

        // Page the directory to the end, the way a reader clicking Load more
        // does, and keep what each page served.
        let mut served: Vec<WorkspaceEntry> = Vec::new();
        let mut page =
            list_workspace_entries_inner(&state, &root.root_id, Some(&inner_id), None, Some(10))
                .await
                .expect("inner directory should list");
        assert_eq!(page.items.len(), 10, "a first page stays within its limit");
        assert!(page.next_cursor.is_some(), "more entries remain to page");
        let generation = page.generation;
        while let Some(cursor) = page.next_cursor.clone() {
            served.extend(page.items.iter().cloned());
            page = list_workspace_entries_inner(
                &state,
                &root.root_id,
                Some(&inner_id),
                Some(&cursor),
                Some(10),
            )
            .await
            .expect("a cursor page should list");
            assert!(
                page.items.len() <= 10,
                "a cursor page stays within its limit"
            );
        }
        served.extend(page.items.iter().cloned());
        assert_eq!(served.len(), 26, "25 candidates and the nested directory");

        let nested_id = served
            .iter()
            .find(|entry| entry.name == "nested")
            .expect("the nested directory should be listed")
            .entry_id
            .clone();
        let mut nested_page =
            list_workspace_entries_inner(&state, &root.root_id, Some(&nested_id), None, Some(5))
                .await
                .expect("nested directory should list");
        while let Some(cursor) = nested_page.next_cursor.clone() {
            nested_page = list_workspace_entries_inner(
                &state,
                &root.root_id,
                Some(&nested_id),
                Some(&cursor),
                Some(5),
            )
            .await
            .expect("a nested cursor page should list");
        }

        // Re-visiting a listed directory without a Cursor must re-align the
        // caller with everything already listed, not restart it at page one.
        let relisted =
            list_workspace_entries_inner(&state, &root.root_id, Some(&inner_id), None, Some(10))
                .await
                .expect("inner directory should re-list");
        assert_eq!(
            relisted.items.len(),
            26,
            "a cursor-less re-visit serves the whole cached listing"
        );
        assert!(
            relisted.next_cursor.is_none(),
            "nothing is left to page, so no Cursor is minted"
        );
        assert_eq!(
            relisted.generation, generation,
            "a re-visit does not bump the generation"
        );
        assert_eq!(
            relisted
                .items
                .iter()
                .map(|entry| entry.entry_id.clone())
                .collect::<Vec<_>>(),
            served
                .iter()
                .map(|entry| entry.entry_id.clone())
                .collect::<Vec<_>>(),
            "the same Entry references come back in the same order"
        );

        // The parent's re-visit leaves the descendant's own cache intact.
        let nested_relisted =
            list_workspace_entries_inner(&state, &root.root_id, Some(&nested_id), None, Some(5))
                .await
                .expect("nested directory should re-list");
        assert_eq!(nested_relisted.items.len(), 12);
        assert!(nested_relisted.next_cursor.is_none());
    }

    #[tokio::test]
    async fn directory_pages_are_incremental_bounded_and_cursor_scoped() {
        let state = Workbench::default();
        let directory = TestDirectory::new("paging");
        for ordinal in (0..205).rev() {
            File::create(directory.path.join(format!("item-{ordinal:03}.parquet")))
                .expect("candidate should be created");
        }
        File::create(directory.path.join("ignored.csv")).expect("unsupported file should exist");
        fs::create_dir(directory.path.join("folder-a")).expect("directory should exist");
        let root = add_test_root(&state, &directory.path).await;

        let first = list_workspace_entries_inner(&state, &root.root_id, None, None, None)
            .await
            .expect("first page should list");
        assert_eq!(first.items.len(), DEFAULT_WORKSPACE_PAGE_LIMIT);
        assert!(!first.truncated);
        let cursor = first.next_cursor.expect("first page should continue");

        let second =
            list_workspace_entries_inner(&state, &root.root_id, None, Some(&cursor), Some(500))
                .await
                .expect("cursor page should list");
        assert_eq!(second.items.len(), 107);
        assert!(second.next_cursor.is_none());
        assert_eq!(second.generation, first.generation);
        let names = first
            .items
            .iter()
            .chain(&second.items)
            .map(|entry| entry.name.as_str())
            .collect::<BTreeSet<_>>();
        assert_eq!(names.len(), 207);
        assert!(names.contains("folder-a"));
        assert!(names.contains("ignored.csv"));

        let error =
            list_workspace_entries_inner(&state, &root.root_id, None, Some(&cursor), Some(10))
                .await
                .expect_err("consumed cursor must be stale");
        assert!(error.contains("unknown or stale"));
        assert_eq!(
            workspace_page_limit(Some(usize::MAX)),
            MAX_WORKSPACE_PAGE_LIMIT
        );
    }

    #[tokio::test]
    async fn directory_page_publishes_structure_before_target_recognition() {
        let state = Workbench::default();
        let directory = TestDirectory::new("recognition-page");
        let fixture =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../test-data/prisena-demo.parquet");
        fs::copy(&fixture, directory.path.join("sample.parquet"))
            .expect("Parquet fixture should copy");
        File::create(directory.path.join("notes.txt")).expect("ordinary file should exist");
        fs::create_dir(directory.path.join("folder")).expect("ordinary directory should exist");
        let root = add_test_root(&state, &directory.path).await;

        let page = list_root(&state, &root.root_id, 100).await;
        let page_json = serde_json::to_value(&page).expect("serialize structural page");
        assert_eq!(page_json["items"].as_array().unwrap().len(), 3);
        for item in page_json["items"].as_array().unwrap() {
            assert!(matches!(
                item["structuralKind"].as_str(),
                Some("directory" | "file")
            ));
            assert_eq!(item["recognition"]["status"], "checking");
            assert!(item.get("kind").is_none());
        }

        let recognized =
            recognize_workspace_entries_inner(&state, &root.root_id, page.generation, 16)
                .await
                .expect("one bounded recognition batch should complete");
        assert_eq!(
            recognized
                .items
                .iter()
                .map(|item| item.entry_id.as_str())
                .collect::<Vec<_>>(),
            page.items
                .iter()
                .map(|item| item.entry_id.as_str())
                .collect::<Vec<_>>(),
            "recognition outcomes must preserve the published visual order"
        );
        let recognized = serde_json::to_value(recognized).expect("serialize recognition batch");
        assert_eq!(recognized["items"].as_array().unwrap().len(), 3);
        let statuses = recognized["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| {
                (
                    item["name"].as_str().unwrap().to_owned(),
                    item["recognition"]["status"].as_str().unwrap().to_owned(),
                )
            })
            .collect::<BTreeMap<_, _>>();
        assert_eq!(statuses["sample.parquet"], "candidate");
        assert_eq!(statuses["notes.txt"], "notTarget");
        assert_eq!(statuses["folder"], "notTarget");
    }

    #[tokio::test]
    async fn startup_selection_leaves_an_unselected_parquet_entry_generic() {
        let state = Workbench::default();
        let directory = TestDirectory::new("recognition-selection");
        let fixture =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../test-data/prisena-demo.parquet");
        fs::copy(&fixture, directory.path.join("sample.parquet"))
            .expect("Parquet fixture should copy");
        let root = add_test_root(&state, &directory.path).await;
        let page = list_root(&state, &root.root_id, 16).await;

        let recognized = recognize_workspace_entries_inner_with_selection(
            &state,
            &root.root_id,
            page.generation,
            16,
            ManagedFormatRecognitionSelection {
                parquet: false,
                paimon: true,
            },
        )
        .await
        .expect("selected recognition batch should complete");
        let wire = serde_json::to_value(recognized).unwrap();
        assert_eq!(wire["items"][0]["name"], "sample.parquet");
        assert_eq!(wire["items"][0]["recognition"]["status"], "notTarget");
    }

    #[tokio::test]
    async fn installed_recognizer_owns_managed_local_format_detection() {
        let state = crate::ProcessWorkbenchRuntime::default()
            .new_window_workbench_with_policy_and_format_recognizer(
                crate::model::OpenBudgetPolicy::default(),
                Arc::new(DeclaredTestRecognizer),
            )
            .unwrap();
        let directory = TestDirectory::new("declared-recognition");
        File::create(directory.path.join("declared.target")).unwrap();
        let root = add_test_root(&state, &directory.path).await;
        let page = list_root(&state, &root.root_id, 16).await;

        let recognized = recognize_workspace_entries_inner_with_selection(
            &state,
            &root.root_id,
            page.generation,
            16,
            ManagedFormatRecognitionSelection {
                parquet: false,
                paimon: false,
            },
        )
        .await
        .unwrap();
        let wire = serde_json::to_value(recognized).unwrap();
        assert_eq!(wire["items"][0]["recognition"]["status"], "candidate");
        assert_eq!(wire["items"][0]["recognition"]["targetKind"], "paimon");
    }

    #[test]
    fn directory_and_entry_cache_caps_are_explicit_and_truncate_safely() {
        assert!(
            directory_cache_limit_error().contains(&MAX_CACHED_DIRECTORIES_PER_ROOT.to_string())
        );

        let candidate = |name: &str| ScannedEntry {
            name: name.to_string(),
            path: PathBuf::from(name),
            structural_kind: WorkspaceStructuralKind::File,
            kind: WorkspaceEntryKind::ParquetCandidate,
            relative_display_path: name.to_string(),
        };
        let mut scanned = ScannedDirectory {
            entries: vec![candidate("first.parquet"), candidate("second.parquet")],
            truncated: false,
        };
        enforce_entry_cache_limit(&mut scanned, MAX_CACHED_ENTRIES_PER_ROOT - 1);
        assert_eq!(scanned.entries.len(), 1);
        assert!(scanned.truncated);
    }

    #[tokio::test]
    async fn refreshing_root_invalidates_entries_but_child_listing_keeps_generation() {
        let state = Workbench::default();
        let directory = TestDirectory::new("generation");
        fs::create_dir(directory.path.join("nested")).expect("nested directory should exist");
        File::create(directory.path.join("nested/child.parquet"))
            .expect("nested candidate should exist");
        File::create(directory.path.join("root.parquet")).expect("root candidate should exist");
        let root = add_test_root(&state, &directory.path).await;

        let first = list_root(&state, &root.root_id, 100).await;
        let directory_entry = first
            .items
            .iter()
            .find(|entry| entry.kind == WorkspaceEntryKind::Directory)
            .expect("directory entry should be visible")
            .entry_id
            .clone();
        let stale_file = first
            .items
            .iter()
            .find(|entry| entry.kind == WorkspaceEntryKind::ParquetCandidate)
            .expect("file entry should be visible")
            .entry_id
            .clone();
        let child = list_workspace_entries_inner(
            &state,
            &root.root_id,
            Some(&directory_entry),
            None,
            Some(100),
        )
        .await
        .expect("child should list lazily");
        assert_eq!(child.generation, first.generation);

        let refreshed = list_root(&state, &root.root_id, 100).await;
        assert!(refreshed.generation > first.generation);
        let error = activate_workspace_entry_inner(
            &state,
            &root.root_id,
            &stale_file,
            WorkspaceActivationMode::Fresh,
        )
        .await
        .expect_err("entry from older generation must be invalid");
        assert!(error.contains("unknown or stale"));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn listing_ignores_symlinks_and_recognizes_unsupported_files_without_hiding_them() {
        use std::os::unix::fs::symlink;

        let state = Workbench::default();
        let first_directory = TestDirectory::new("filters-a");
        let second_directory = TestDirectory::new("filters-b");
        File::create(first_directory.path.join("visible.PQ")).expect("candidate should be created");
        File::create(first_directory.path.join("ignored.txt"))
            .expect("unsupported file should be created");
        fs::create_dir(first_directory.path.join("visible-dir"))
            .expect("directory should be created");
        symlink(
            first_directory.path.join("visible.PQ"),
            first_directory.path.join("linked.parquet"),
        )
        .expect("file symlink should be created");
        symlink(
            first_directory.path.join("visible-dir"),
            first_directory.path.join("linked-dir"),
        )
        .expect("directory symlink should be created");
        let root_link = second_directory.path.join("linked-root");
        symlink(&first_directory.path, &root_link).expect("root symlink should be created");
        let root_link_error = prepare_local_workspace_root(root_link)
            .expect_err("a symlink cannot become a Workspace Root");
        assert!(root_link_error.contains("regular local directory"));
        let first_root = add_test_root(&state, &first_directory.path).await;
        let page = list_root(&state, &first_root.root_id, 100).await;
        assert_eq!(
            page.items
                .iter()
                .map(|item| item.name.as_str())
                .collect::<BTreeSet<_>>(),
            BTreeSet::from(["visible.PQ", "visible-dir", "ignored.txt"])
        );
        assert!(
            fs::symlink_metadata(first_directory.path.join("linked.parquet"))
                .expect("symlink metadata should exist")
                .file_type()
                .is_symlink()
        );
        let candidate = page
            .items
            .first()
            .expect("an opaque entry should be listed");

        // Opening a different folder supersedes the first, and the references
        // it minted must not resolve against the Root that replaced it.
        let second_root = add_test_root(&state, &second_directory.path).await;
        let error = activate_workspace_entry_inner(
            &state,
            &second_root.root_id,
            &candidate.entry_id,
            WorkspaceActivationMode::Fresh,
        )
        .await
        .expect_err("entry references must not cross roots");
        assert!(error.contains("unknown or stale"));
    }

    #[tokio::test]
    async fn activation_modes_focus_exact_revision_and_root_removal_keeps_sessions() {
        let state = Workbench::default();
        let directory = TestDirectory::new("activation");
        let fixture =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../test-data/prisena-demo.parquet");
        fs::copy(&fixture, directory.path.join("sample.parquet"))
            .expect("fixture should copy into Workspace Root");
        let root = add_test_root(&state, &directory.path).await;
        let page = list_root(&state, &root.root_id, 100).await;
        let entry_id = page.items[0].entry_id.clone();
        recognize_page(&state, &root.root_id, page.generation).await;

        let first = activate_workspace_entry_inner(
            &state,
            &root.root_id,
            &entry_id,
            WorkspaceActivationMode::Fresh,
        )
        .await
        .expect("fresh activation should open");
        let first_overview = match first {
            WorkspaceEntryActivation::Opened { overview } => overview,
            WorkspaceEntryActivation::Existing { .. } => panic!("fresh activation must open"),
        };

        let focused = activate_workspace_entry_inner(
            &state,
            &root.root_id,
            &entry_id,
            WorkspaceActivationMode::FocusOrOpen,
        )
        .await
        .expect("focus-or-open should focus exact revision");
        match focused {
            WorkspaceEntryActivation::Existing {
                session_ids,
                source_revision,
            } => {
                assert_eq!(session_ids, vec![first_overview.session_id().to_string()]);
                assert_eq!(source_revision, first_overview.source_revision());
            }
            WorkspaceEntryActivation::Opened { .. } => {
                panic!("focus-or-open should reuse exact revision")
            }
        }

        let second = activate_workspace_entry_inner(
            &state,
            &root.root_id,
            &entry_id,
            WorkspaceActivationMode::Fresh,
        )
        .await
        .expect("fresh activation should always open");
        let second_session_id = match second {
            WorkspaceEntryActivation::Opened { overview } => overview.session_id().to_string(),
            WorkspaceEntryActivation::Existing { .. } => panic!("fresh activation must open"),
        };
        assert_ne!(second_session_id, first_overview.session_id());
        assert_eq!(state.sessions.read().await.len(), 2);

        assert!(remove_workspace_root_inner(&state.workspace_roots, &root.root_id).await);
        assert!(!remove_workspace_root_inner(&state.workspace_roots, &root.root_id).await);
        assert!(
            inspection_session(&state, first_overview.session_id())
                .await
                .is_ok()
        );
        assert!(inspection_session(&state, &second_session_id).await.is_ok());
        let error = activate_workspace_entry_inner(
            &state,
            &root.root_id,
            &entry_id,
            WorkspaceActivationMode::Fresh,
        )
        .await
        .expect_err("removed root must reject activation");
        assert!(error.contains("is not open"));
    }

    #[test]
    fn serialized_contracts_use_camel_case_and_discriminated_activation_kinds() {
        let root = LocalWorkspaceRoot {
            kind: WorkspaceRootKind::LocalDirectory,
            root_id: "root-ref".to_string(),
            display_name: "Data".to_string(),
            display_path: "/tmp/Data".to_string(),
        };
        let root_json = serde_json::to_value(PickLocalWorkspaceRootResponse::selected(root))
            .expect("root response should serialize");
        assert_eq!(root_json["root"]["kind"], "localDirectory");
        assert_eq!(root_json["root"]["rootId"], "root-ref");
        assert!(root_json["root"].get("root_id").is_none());

        let activation = WorkspaceEntryActivation::Existing {
            session_ids: vec!["session-ref".to_string()],
            source_revision: "rev-ref".to_string(),
        };
        let activation_json =
            serde_json::to_value(activation).expect("activation response should serialize");
        assert_eq!(activation_json["kind"], "existing");
        assert_eq!(activation_json["sessionIds"][0], "session-ref");
        assert_eq!(activation_json["sourceRevision"], "rev-ref");
        assert!(activation_json.get("session_ids").is_none());
    }

    fn copy_tree_into(source: &Path, destination: &Path) {
        fs::create_dir_all(destination).expect("fixture copy target should be creatable");
        for entry in fs::read_dir(source).expect("fixture should be readable") {
            let entry = entry.expect("fixture entry should be readable");
            let target = destination.join(entry.file_name());
            if entry.file_type().expect("file type should read").is_dir() {
                copy_tree_into(&entry.path(), &target);
            } else {
                fs::copy(entry.path(), target).expect("fixture file should copy");
            }
        }
    }

    #[tokio::test]
    async fn a_paimon_table_directory_is_discovered_and_activates_as_a_table() {
        let state = Workbench::default();
        let directory = TestDirectory::new("paimon-discovery");
        copy_tree_into(
            &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../test-data/paimon/pk_mor"),
            &directory.path.join("pk_mor"),
        );
        fs::create_dir(directory.path.join("plain")).expect("plain directory should be created");

        let root = add_test_root(&state, &directory.path).await;
        let page = list_root(&state, &root.root_id, 100).await;
        let recognized = recognize_page(&state, &root.root_id, page.generation).await;

        let table = recognized
            .items
            .iter()
            .find(|item| item.name == "pk_mor")
            .expect("the table directory should be listed");
        assert_eq!(table.kind, WorkspaceEntryKind::PaimonTableCandidate);
        // A directory that is not a table stays a plain directory: discovery
        // must not promote every folder it cannot rule out.
        let plain = recognized
            .items
            .iter()
            .find(|item| item.name == "plain")
            .expect("the plain directory should be listed");
        assert_eq!(plain.kind, WorkspaceEntryKind::Directory);

        let opened = activate_workspace_entry_inner(
            &state,
            &root.root_id,
            &table.entry_id,
            WorkspaceActivationMode::Fresh,
        )
        .await
        .expect("a discovered table should activate");
        let overview = match opened {
            WorkspaceEntryActivation::Opened { overview } => overview,
            WorkspaceEntryActivation::Existing { .. } => panic!("fresh activation must open"),
        };
        let json = serde_json::to_value(&*overview).expect("overview should serialize");
        assert_eq!(json["targetKind"], "paimonTable");
        assert_eq!(json["snapshotId"], 4);

        // Focus-or-open finds the Session already bound to this directory
        // rather than opening a second one.
        let focused = activate_workspace_entry_inner(
            &state,
            &root.root_id,
            &table.entry_id,
            WorkspaceActivationMode::FocusOrOpen,
        )
        .await
        .expect("focus-or-open should find the open table");
        match focused {
            WorkspaceEntryActivation::Existing {
                session_ids,
                source_revision,
            } => {
                assert_eq!(session_ids, vec![overview.session_id().to_string()]);
                assert_eq!(source_revision, "main@snapshot-4·schema-0");
            }
            WorkspaceEntryActivation::Opened { .. } => {
                panic!("focus-or-open must not open a second Session on the same table")
            }
        }
        assert_eq!(state.sessions.read().await.len(), 1);
    }

    #[tokio::test]
    async fn a_plain_directory_still_cannot_be_activated() {
        let state = Workbench::default();
        let directory = TestDirectory::new("paimon-plain");
        fs::create_dir(directory.path.join("plain")).expect("plain directory should be created");
        let root = add_test_root(&state, &directory.path).await;
        let page = list_root(&state, &root.root_id, 100).await;
        let entry_id = page.items[0].entry_id.clone();
        recognize_page(&state, &root.root_id, page.generation).await;

        let error = activate_workspace_entry_inner(
            &state,
            &root.root_id,
            &entry_id,
            WorkspaceActivationMode::Fresh,
        )
        .await
        .expect_err("a plain directory is not an inspection target");
        assert!(error.contains("not an inspectable target"), "{error}");
    }

    #[tokio::test]
    async fn a_paimon_table_directory_still_expands_to_its_own_files() {
        let state = Workbench::default();
        let directory = TestDirectory::new("paimon-expand");
        copy_tree_into(
            &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../test-data/paimon/pk_mor"),
            &directory.path.join("pk_mor"),
        );
        let root = add_test_root(&state, &directory.path).await;
        let page = list_root(&state, &root.root_id, 100).await;
        let table = recognize_page(&state, &root.root_id, page.generation)
            .await
            .items
            .into_iter()
            .find(|item| item.name == "pk_mor")
            .expect("the table directory should be listed");
        assert_eq!(table.kind, WorkspaceEntryKind::PaimonTableCandidate);

        // Being a Target does not stop it being a directory: a reader expands
        // it to see the files the table is made of.
        let children = list_workspace_entries_inner(
            &state,
            &root.root_id,
            Some(&table.entry_id),
            None,
            Some(100),
        )
        .await
        .expect("a table candidate should list its own files");
        let names: Vec<&str> = children
            .items
            .iter()
            .map(|item| item.name.as_str())
            .collect();
        assert!(names.contains(&"schema"), "{names:?}");
        assert!(names.contains(&"snapshot"), "{names:?}");
        assert!(names.contains(&"manifest"), "{names:?}");
        assert!(names.contains(&"bucket-0"), "{names:?}");

        // And the Parquet files beneath it stay individually openable.
        let bucket = children
            .items
            .iter()
            .find(|item| item.name == "bucket-0")
            .expect("the bucket directory should be listed");
        let data_files = list_workspace_entries_inner(
            &state,
            &root.root_id,
            Some(&bucket.entry_id),
            None,
            Some(100),
        )
        .await
        .expect("the bucket should list its data files");
        let recognized_data = recognize_page(&state, &root.root_id, data_files.generation).await;
        assert!(
            recognized_data
                .items
                .iter()
                .any(|item| item.kind == WorkspaceEntryKind::ParquetCandidate),
            "a bucket holds Parquet candidates"
        );
    }

    #[tokio::test]
    async fn a_parquet_candidate_still_cannot_be_listed() {
        let state = Workbench::default();
        let directory = TestDirectory::new("paimon-file-listing");
        let fixture =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../test-data/prisena-demo.parquet");
        fs::copy(&fixture, directory.path.join("sample.parquet"))
            .expect("fixture should copy into Workspace Root");
        let root = add_test_root(&state, &directory.path).await;
        let entry_id = list_root(&state, &root.root_id, 100).await.items[0]
            .entry_id
            .clone();

        let error =
            list_workspace_entries_inner(&state, &root.root_id, Some(&entry_id), None, Some(100))
                .await
                .expect_err("a file has nothing beneath it");
        assert!(error.contains("is a file"), "{error}");
    }
}
