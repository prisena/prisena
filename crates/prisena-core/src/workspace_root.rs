use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use schemars::JsonSchema;
use serde::Serialize;

use crate::application_settings::TransportSecurity;
use crate::remote_discovery::{
    RemoteDirectoryEntryKind, RemoteDiscoveryError, RemoteDiscoveryErrorCode, S3DiscoveryClient,
};
use crate::{SelectedHostError, SelectedHostErrorCode};

const DEFAULT_WORKSPACE_PAGE_LIMIT: usize = 100;
const MAX_WORKSPACE_PAGE_LIMIT: usize = 500;
const MAX_DIRECTORY_SCAN_ENTRIES: usize = 10_000;
const MAX_VISIBLE_ENTRIES_PER_DIRECTORY: usize = 5_000;
const MAX_ACTIVE_CURSORS: usize = 1_024;
const MAX_CACHED_DIRECTORIES_PER_ROOT: usize = 256;
const MAX_CACHED_ENTRIES_PER_ROOT: usize = 20_000;
const MAX_RECOGNITION_ITEMS: usize = 64;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum WorkspaceFormatRecognition {
    NotTarget,
    Candidate { format_id: String },
    Unavailable { code: String, retryable: bool },
}

pub trait BoundWorkspaceFormatRecognizer: Send + Sync {
    fn recognize(&self, candidate_relative_path: &Path) -> WorkspaceFormatRecognition;
}

pub trait WorkspaceFormatRecognizer: Send + Sync {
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
    pub transport: TransportSecurity,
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

enum RootSource {
    Local {
        path: PathBuf,
        recognizer: Arc<dyn BoundWorkspaceFormatRecognizer>,
    },
    Remote {
        client: Arc<S3DiscoveryClient>,
        runtime: Arc<tokio::runtime::Runtime>,
        facts: RemoteRootFacts,
        recognition: RemoteRecognition,
    },
}

struct RootRecord {
    source: RootSource,
    summary: WorkspaceRootSummary,
    generation: u64,
    root_listed: bool,
    entries: BTreeMap<String, EntryRecord>,
    cursors: BTreeMap<u64, CursorRecord>,
    listed_directories: BTreeSet<Option<String>>,
}

impl RootRecord {
    fn local_path(&self) -> Result<&Path, SelectedHostError> {
        match &self.source {
            RootSource::Local { path, .. } => Ok(path),
            RootSource::Remote { .. } => Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidAuthority,
                "workspace-root",
            )),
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
    root: Mutex<Option<RootRecord>>,
    next_identity: AtomicU64,
}

impl Default for SelectedWorkspaceRegistry {
    fn default() -> Self {
        Self {
            root: Mutex::new(None),
            next_identity: AtomicU64::new(1),
        }
    }
}

impl SelectedWorkspaceRegistry {
    pub fn canonical_local_path(selected_path: &Path) -> Result<PathBuf, SelectedHostError> {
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
        let path = Self::canonical_local_path(&selected_path)?;
        let bound = recognizer.bind_local_root(&path).map_err(|_| {
            SelectedHostError::new(SelectedHostErrorCode::InvalidAuthority, "recognizer")
        })?;
        let root_id = self.mint("root")?;
        let display_name = path
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| !name.is_empty())
            .unwrap_or("Workspace")
            .to_owned();
        let summary = WorkspaceRootSummary {
            kind: WorkspaceRootKind::LocalDirectory,
            root_id,
            display_name,
            display_path: path.to_string_lossy().into_owned(),
            remote: None,
        };
        *lock(&self.root)? = Some(RootRecord {
            source: RootSource::Local {
                path,
                recognizer: bound,
            },
            summary: summary.clone(),
            generation: 1,
            root_listed: false,
            entries: BTreeMap::new(),
            cursors: BTreeMap::new(),
            listed_directories: BTreeSet::new(),
        });
        Ok(summary)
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
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|_| {
                SelectedHostError::new(SelectedHostErrorCode::WorkerFailure, "workspace-runtime")
            })?;
        let root_id = self.mint("root")?;
        let summary = WorkspaceRootSummary {
            kind: WorkspaceRootKind::ObjectStore,
            root_id,
            display_name,
            display_path,
            remote: Some(facts.clone()),
        };
        *lock(&self.root)? = Some(RootRecord {
            source: RootSource::Remote {
                client,
                runtime: Arc::new(runtime),
                facts,
                recognition,
            },
            summary: summary.clone(),
            generation: 1,
            root_listed: false,
            entries: BTreeMap::new(),
            cursors: BTreeMap::new(),
            listed_directories: BTreeSet::new(),
        });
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
        Ok(match &root.source {
            RootSource::Remote { facts, .. } => Some(facts.clone()),
            RootSource::Local { .. } => None,
        })
    }

    pub fn current(&self) -> Result<Option<WorkspaceRootSummary>, SelectedHostError> {
        Ok(lock(&self.root)?.as_ref().map(|root| root.summary.clone()))
    }

    pub(crate) fn authorized_local_root_path(
        &self,
        root_id: &str,
    ) -> Result<PathBuf, SelectedHostError> {
        let root = lock(&self.root)?;
        let root = root
            .as_ref()
            .filter(|root| root.summary.root_id == root_id)
            .ok_or_else(|| {
                SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "workspace-root")
            })?;
        let path = root.local_path()?;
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
        Ok(path.to_path_buf())
    }

    pub fn list(
        &self,
        root_id: &str,
        parent_entry_id: Option<&str>,
        cursor: Option<&str>,
        requested_limit: Option<usize>,
    ) -> Result<WorkspaceEntryPage, SelectedHostError> {
        let mut root = lock(&self.root)?;
        let root = root.as_mut().ok_or_else(|| {
            SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "workspace-root")
        })?;
        if root.summary.root_id != root_id {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::OwnerMismatch,
                "workspace-root",
            ));
        }
        let limit = requested_limit
            .unwrap_or(DEFAULT_WORKSPACE_PAGE_LIMIT)
            .clamp(1, MAX_WORKSPACE_PAGE_LIMIT);
        let fresh_listing = cursor.is_none();
        let parent_key = parent_entry_id.map(str::to_owned);
        if fresh_listing
            && !root.listed_directories.contains(&parent_key)
            && root.listed_directories.len() >= MAX_CACHED_DIRECTORIES_PER_ROOT
        {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::CapacityExceeded,
                "workspace-directories",
            ));
        }
        let (mut continuation, consumed_cursor) = if let Some(cursor_id) = cursor {
            let cursor_sequence = parse_cursor_sequence(cursor_id).ok_or_else(|| {
                SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "workspace-cursor")
            })?;
            let record = root.cursors.remove(&cursor_sequence).ok_or_else(|| {
                SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "workspace-cursor")
            })?;
            if record.generation != root.generation
                || record.parent_entry_id.as_deref() != parent_entry_id
            {
                return Err(SelectedHostError::new(
                    SelectedHostErrorCode::OwnerMismatch,
                    "workspace-cursor",
                ));
            }
            (record.continuation, Some(cursor_sequence))
        } else {
            let parent_relative = workspace_relative_directory(root, parent_entry_id)?;
            match &root.source {
                RootSource::Local { path, .. } => {
                    let directory = path.join(&parent_relative);
                    validate_workspace_directory(path, &directory)?;
                    let entries = fs::read_dir(&directory).map_err(|_| {
                        SelectedHostError::new(
                            SelectedHostErrorCode::InvalidAuthority,
                            "workspace-directory",
                        )
                    })?;
                    (
                        Continuation::Local(LocalDirectoryContinuation {
                            root_path: path.clone(),
                            directory_path: directory,
                            parent_relative,
                            entries,
                            pending: None,
                            inspected: 0,
                            retained: 0,
                        }),
                        None,
                    )
                }
                RootSource::Remote { .. } => (
                    Continuation::Remote {
                        relative_prefix: parent_relative.to_string_lossy().into_owned(),
                        token: String::new(),
                    },
                    None,
                ),
            }
        };
        let (mut entries, mut has_more, mut truncated) = match &mut continuation {
            Continuation::Local(local) => scan_local_directory_page(local, limit)?,
            Continuation::Remote {
                relative_prefix,
                token,
            } => {
                let RootSource::Remote {
                    client, runtime, ..
                } = &root.source
                else {
                    return Err(SelectedHostError::new(
                        SelectedHostErrorCode::InvalidAuthority,
                        "workspace-root",
                    ));
                };
                let page = runtime
                    .block_on(client.list_directory(
                        relative_prefix,
                        limit,
                        (!token.is_empty()).then_some(token.as_str()),
                    ))
                    .map_err(remote_listing_error)?;
                let scanned = page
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
                        (scanned, true, false)
                    }
                    None => (scanned, false, false),
                }
            }
        };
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
            remove_listing_descendants(root, parent_entry_id);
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
                root.cursors.pop_first();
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
        if let Some(cursor_sequence) = consumed_cursor {
            debug_assert!(!root.cursors.contains_key(&cursor_sequence));
        }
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
        let mut root = lock(&self.root)?;
        let root = root.as_mut().ok_or_else(|| {
            SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "workspace-root")
        })?;
        if root.summary.root_id != root_id || root.generation != generation {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::OwnerMismatch,
                "workspace-generation",
            ));
        }
        let limit = limit.unwrap_or(16).clamp(1, MAX_RECOGNITION_ITEMS);
        let pending = root
            .entries
            .iter()
            .filter(|(_, record)| record.entry.recognition == WorkspaceEntryRecognition::Checking)
            .map(|(id, record)| (id.clone(), record.relative_path.clone()))
            .take(limit)
            .collect::<Vec<_>>();
        let mut items = Vec::with_capacity(pending.len());
        for (entry_id, relative_path) in pending {
            let structural_kind = root
                .entries
                .get(&entry_id)
                .map(|record| record.entry.structural_kind)
                .expect("pending entry exists");
            let recognized = match &root.source {
                RootSource::Local { recognizer, .. } => recognizer.recognize(&relative_path),
                RootSource::Remote { recognition, .. } => {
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
            let record = root
                .entries
                .get_mut(&entry_id)
                .expect("pending entry exists");
            record.entry.recognition = recognition;
            items.push(record.entry.clone());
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
        let mut root = lock(&self.root)?;
        if root
            .as_ref()
            .is_some_and(|root| root.summary.root_id == root_id)
        {
            root.take();
            Ok(true)
        } else {
            Ok(false)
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
        let base = root.local_path()?;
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
        if !path.starts_with(base) || path == base {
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
        Ok(path)
    }

    pub(crate) fn resolve_entry(
        &self,
        root_id: &str,
        entry_id: &str,
    ) -> Result<ResolvedWorkspaceEntry, SelectedHostError> {
        let root = lock(&self.root)?;
        let root = root.as_ref().ok_or_else(|| {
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
        let root_path = root.local_path()?;
        let expected = root_path.join(&record.relative_path);
        let metadata = fs::symlink_metadata(&expected).map_err(|_| {
            SelectedHostError::new(SelectedHostErrorCode::InvalidAuthority, "workspace-entry")
        })?;
        let valid_kind = match record.entry.structural_kind {
            WorkspaceStructuralKind::Directory => metadata.is_dir(),
            WorkspaceStructuralKind::File => metadata.is_file(),
        };
        let canonical = expected.canonicalize().map_err(|_| {
            SelectedHostError::new(SelectedHostErrorCode::InvalidAuthority, "workspace-entry")
        })?;
        if metadata.file_type().is_symlink()
            || !valid_kind
            || canonical != expected
            || !canonical.starts_with(root_path)
        {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidAuthority,
                "workspace-entry",
            ));
        }
        Ok(ResolvedWorkspaceEntry {
            path: canonical,
            structural_kind: record.entry.structural_kind,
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
        if !matches!(root.source, RootSource::Remote { .. }) {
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
}

impl RemoteRecognition {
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
        }
    }

    fn recognize(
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

fn remove_listing_descendants(root: &mut RootRecord, parent_entry_id: Option<&str>) {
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
    root.cursors.retain(|_, cursor| {
        cursor.parent_entry_id.as_deref() != parent_entry_id
            && !cursor
                .parent_entry_id
                .as_ref()
                .is_some_and(|parent| removed.contains(parent))
    });
    root.listed_directories.retain(|listed| {
        listed
            .as_ref()
            .is_none_or(|parent| !removed.contains(parent))
    });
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
) -> Result<(Vec<ScannedEntry>, bool, bool), SelectedHostError> {
    validate_workspace_directory(&continuation.root_path, &continuation.directory_path)?;
    let mut entries = Vec::with_capacity(limit);
    let mut truncated = false;
    while entries.len() < limit && continuation.retained < MAX_VISIBLE_ENTRIES_PER_DIRECTORY {
        let Some(entry) = next_local_structural_entry(continuation, &mut truncated)? else {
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
    continuation.pending = next_local_structural_entry(continuation, &mut truncated)?;
    Ok((entries, continuation.pending.is_some(), truncated))
}

fn next_local_structural_entry(
    continuation: &mut LocalDirectoryContinuation,
    truncated: &mut bool,
) -> Result<Option<ScannedEntry>, SelectedHostError> {
    if let Some(entry) = continuation.pending.take() {
        return Ok(Some(entry));
    }
    loop {
        if continuation.inspected >= MAX_DIRECTORY_SCAN_ENTRIES {
            *truncated = true;
            return Ok(None);
        }
        let Some(entry) = continuation.entries.next() else {
            return Ok(None);
        };
        continuation.inspected += 1;
        let Ok(entry) = entry else { continue };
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
