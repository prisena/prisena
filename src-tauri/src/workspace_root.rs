//! Process-local discovery for bounded local Workspace Roots.
//!
//! A Workspace Root is deliberately not an inspection session and is not a
//! directory dataset. It exposes opaque references to lazily discovered local
//! directories and Parquet candidates; activating a candidate is the only
//! operation that can create an inspection session.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tokio::sync::RwLock;

use super::{
    AppState, CommandResult, FileOverview, FileStamp, InspectionSession, file_stamp,
    insert_session, load_parquet, make_scoped_id, source_revision,
};

pub(super) const DEFAULT_WORKSPACE_PAGE_LIMIT: usize = 100;
pub(super) const MAX_WORKSPACE_PAGE_LIMIT: usize = 500;
pub(super) const MAX_DIRECTORY_SCAN_ENTRIES: usize = 10_000;
pub(super) const MAX_VISIBLE_ENTRIES_PER_DIRECTORY: usize = 5_000;
pub(super) const MAX_CACHED_DIRECTORIES_PER_ROOT: usize = 256;
pub(super) const MAX_CACHED_ENTRIES_PER_ROOT: usize = 20_000;
const MAX_ACTIVE_CURSORS_PER_ROOT: usize = 1_024;

#[derive(Default)]
pub(super) struct WorkspaceRootRegistry {
    roots: BTreeMap<String, WorkspaceRoot>,
    reference_sequence: u64,
}

struct WorkspaceRoot {
    summary: LocalWorkspaceRoot,
    path: PathBuf,
    generation: u64,
    entries: BTreeMap<String, WorkspaceEntryRecord>,
    listings: BTreeMap<Option<String>, DirectoryListing>,
    cursors: BTreeMap<String, CursorRecord>,
}

#[derive(Clone)]
struct WorkspaceEntryRecord {
    summary: WorkspaceEntry,
    path: PathBuf,
    generation: u64,
}

struct DirectoryListing {
    generation: u64,
    entry_ids: Vec<String>,
    truncated: bool,
}

struct CursorRecord {
    generation: u64,
    parent_entry_id: Option<String>,
    offset: usize,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PickLocalWorkspaceRootResponse {
    canceled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    root: Option<LocalWorkspaceRoot>,
}

impl PickLocalWorkspaceRootResponse {
    pub(super) fn canceled() -> Self {
        Self {
            canceled: true,
            root: None,
        }
    }

    pub(super) fn selected(root: LocalWorkspaceRoot) -> Self {
        Self {
            canceled: false,
            root: Some(root),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct LocalWorkspaceRoot {
    kind: WorkspaceRootKind,
    root_id: String,
    display_name: String,
    display_path: String,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
enum WorkspaceRootKind {
    LocalDirectory,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct WorkspaceEntryPage {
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
    kind: WorkspaceEntryKind,
    name: String,
    relative_display_path: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
enum WorkspaceEntryKind {
    Directory,
    /// A directory that is also one Inspection Target: activating the row opens
    /// the table, while a separate control still discloses its contents.
    PaimonTableCandidate,
    ParquetCandidate,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum WorkspaceActivationMode {
    FocusOrOpen,
    Fresh,
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(super) enum WorkspaceEntryActivation {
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
    root_path: PathBuf,
    entry_path: PathBuf,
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
    kind: WorkspaceEntryKind,
    relative_display_path: String,
}

pub(super) fn prepare_local_workspace_root(path: PathBuf) -> CommandResult<(PathBuf, String)> {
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
    Ok((path, display_name))
}

pub(super) async fn register_local_workspace_root(
    roots: &RwLock<WorkspaceRootRegistry>,
    path: PathBuf,
    display_name: String,
) -> CommandResult<LocalWorkspaceRoot> {
    let mut registry = roots.write().await;

    if let Some(existing) = registry
        .roots
        .values()
        .find(|root| root.path == path)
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
    let summary = LocalWorkspaceRoot {
        kind: WorkspaceRootKind::LocalDirectory,
        root_id: root_id.clone(),
        display_name,
        display_path: path.display().to_string(),
    };
    registry.roots.insert(
        root_id,
        WorkspaceRoot {
            summary: summary.clone(),
            path,
            generation: 0,
            entries: BTreeMap::new(),
            listings: BTreeMap::new(),
            cursors: BTreeMap::new(),
        },
    );
    Ok(summary)
}

pub(super) async fn list_workspace_entries_inner(
    state: &AppState,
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
            .get_mut(root_id)
            .ok_or_else(|| workspace_root_not_open(root_id))?
            .cursors
            .remove(cursor_id)
            .ok_or_else(|| {
                format!(
                    "Workspace cursor `{cursor_id}` is unknown or stale. Restart the directory listing."
                )
            })?;
        if cursor_record.parent_entry_id.as_deref() != parent_entry_id {
            return Err(
                "The Workspace cursor does not belong to the requested directory".to_string(),
            );
        }
        let root = registry
            .roots
            .get(root_id)
            .expect("root existence was checked above");
        if cursor_record.generation != root.generation {
            return Err(
                "The Workspace cursor belongs to an older root generation. Restart the directory listing."
                    .to_string(),
            );
        }
        return page_cached_listing(
            &mut registry,
            root_id,
            cursor_record.parent_entry_id,
            cursor_record.offset,
            effective_limit,
        );
    }

    let (root_path, directory_path, generation, parent_id, needs_scan) = {
        let mut registry = state.workspace_roots.write().await;
        let root = registry
            .roots
            .get_mut(root_id)
            .ok_or_else(|| workspace_root_not_open(root_id))?;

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
            if entry.summary.kind == WorkspaceEntryKind::ParquetCandidate {
                return Err(format!(
                    "Workspace entry `{parent_id}` is a file and cannot be listed"
                ));
            }
            let parent_key = Some(parent_id.to_string());
            (
                root.path.clone(),
                entry.path.clone(),
                root.generation,
                parent_key.clone(),
                !root.listings.contains_key(&parent_key),
            )
        } else {
            root.generation = root.generation.checked_add(1).ok_or_else(|| {
                "The Workspace Root generation counter is exhausted; remove and add the root again."
                    .to_string()
            })?;
            root.entries.clear();
            root.listings.clear();
            root.cursors.clear();
            (
                root.path.clone(),
                root.path.clone(),
                root.generation,
                None,
                true,
            )
        }
    };

    if needs_scan {
        let scanned = tauri::async_runtime::spawn_blocking(move || {
            scan_directory(&root_path, &directory_path)
        })
        .await
        .map_err(|error| format!("Workspace directory worker failed: {error}"))??;

        let mut registry = state.workspace_roots.write().await;
        ensure_generation(&registry, root_id, generation)?;
        if !registry
            .roots
            .get(root_id)
            .expect("generation validation checked the root")
            .listings
            .contains_key(&parent_id)
        {
            store_listing(
                &mut registry,
                root_id,
                parent_id.clone(),
                generation,
                scanned,
            )?;
        }
    }

    let mut registry = state.workspace_roots.write().await;
    ensure_generation(&registry, root_id, generation)?;
    page_cached_listing(&mut registry, root_id, parent_id, 0, effective_limit)
}

pub(super) async fn activate_workspace_entry_inner(
    state: &AppState,
    root_id: &str,
    entry_id: &str,
    mode: WorkspaceActivationMode,
) -> CommandResult<WorkspaceEntryActivation> {
    let snapshot = entry_snapshot(&state.workspace_roots, root_id, entry_id).await?;
    if snapshot.kind == WorkspaceEntryKind::PaimonTableCandidate {
        return activate_paimon_table(state, snapshot, mode).await;
    }
    let validation_snapshot = snapshot.clone();
    let validated =
        tauri::async_runtime::spawn_blocking(move || validate_workspace_file(&validation_snapshot))
            .await
            .map_err(|error| format!("Workspace activation worker failed: {error}"))??;
    ensure_snapshot_current(&state.workspace_roots, &snapshot).await?;

    if matches!(mode, WorkspaceActivationMode::FocusOrOpen) {
        let session_ids = state
            .sessions
            .read()
            .await
            .iter()
            .filter(|(_, session)| match session {
                InspectionSession::Parquet(parquet) => {
                    parquet.subject.path == validated.path
                        && parquet.subject.stamp == validated.stamp
                }
                // A Paimon table Session that happens to contain this file is a
                // different Inspection Target, not this one (ADR-0021).
                InspectionSession::Paimon(_) => false,
            })
            .map(|(session_id, _)| session_id.clone())
            .collect::<Vec<_>>();
        if !session_ids.is_empty() {
            ensure_snapshot_current(&state.workspace_roots, &snapshot).await?;
            return Ok(WorkspaceEntryActivation::Existing {
                session_ids,
                source_revision: source_revision(&validated.path, validated.stamp),
            });
        }
    }

    let session_number = state
        .session_sequence
        .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        + 1;
    let path = validated.path;
    let current = tauri::async_runtime::spawn_blocking(move || load_parquet(path, session_number))
        .await
        .map_err(|error| format!("Parquet inspection worker failed: {error}"))??;
    ensure_snapshot_current(&state.workspace_roots, &snapshot).await?;
    if current.subject.path != snapshot.entry_path {
        return Err(
            "The Workspace file resolved to a different location while it was being opened. Try again."
                .to_string(),
        );
    }
    let overview = insert_session(state, InspectionSession::Parquet(current)).await;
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
    state: &AppState,
    snapshot: EntrySnapshot,
    mode: WorkspaceActivationMode,
) -> CommandResult<WorkspaceEntryActivation> {
    let validation_snapshot = snapshot.clone();
    let table_dir = tauri::async_runtime::spawn_blocking(move || {
        validate_workspace_directory(
            &validation_snapshot.root_path,
            &validation_snapshot.entry_path,
        )
    })
    .await
    .map_err(|error| format!("Workspace activation worker failed: {error}"))??;
    ensure_snapshot_current(&state.workspace_roots, &snapshot).await?;

    if matches!(mode, WorkspaceActivationMode::FocusOrOpen) {
        let existing = state
            .sessions
            .read()
            .await
            .iter()
            .filter_map(|(session_id, session)| match session {
                InspectionSession::Paimon(paimon) if paimon.table_dir() == table_dir => Some((
                    session_id.clone(),
                    paimon.overview().source_revision.clone(),
                )),
                // A Parquet Session on a file inside this table is a different
                // Inspection Target, not this one (ADR-0021).
                _ => None,
            })
            .collect::<Vec<_>>();
        if let Some((_, source_revision)) = existing.first().cloned() {
            ensure_snapshot_current(&state.workspace_roots, &snapshot).await?;
            return Ok(WorkspaceEntryActivation::Existing {
                session_ids: existing.into_iter().map(|(id, _)| id).collect(),
                source_revision,
            });
        }
    }

    let session_number = state
        .session_sequence
        .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        + 1;
    let opened = super::paimon_table::open_paimon_table(table_dir.clone(), session_number).await?;
    ensure_snapshot_current(&state.workspace_roots, &snapshot).await?;
    if opened.table_dir() != table_dir {
        return Err(
            "The Workspace table resolved to a different location while it was being opened. Try again."
                .to_string(),
        );
    }
    let overview = insert_session(
        state,
        InspectionSession::Paimon(std::sync::Arc::new(opened)),
    )
    .await;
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

fn scan_directory(root_path: &Path, directory_path: &Path) -> CommandResult<ScannedDirectory> {
    let directory_path = validate_workspace_directory(root_path, directory_path)?;
    let mut candidates = Vec::new();
    let mut truncated = false;
    let entries = fs::read_dir(&directory_path).map_err(|error| {
        format!(
            "Could not list Workspace directory `{}`: {error}",
            directory_path.display()
        )
    })?;

    for (inspected, result) in entries.enumerate() {
        if inspected >= MAX_DIRECTORY_SCAN_ENTRIES {
            truncated = true;
            break;
        }
        let entry = match result {
            Ok(entry) => entry,
            Err(_) => {
                truncated = true;
                continue;
            }
        };
        let file_type = match entry.file_type() {
            Ok(file_type) => file_type,
            Err(_) => {
                truncated = true;
                continue;
            }
        };
        if file_type.is_symlink() {
            continue;
        }
        let kind = if file_type.is_dir() {
            if super::paimon_table::is_paimon_table_directory(&entry.path()) {
                WorkspaceEntryKind::PaimonTableCandidate
            } else {
                WorkspaceEntryKind::Directory
            }
        } else if file_type.is_file() && is_parquet_candidate(&entry.path()) {
            WorkspaceEntryKind::ParquetCandidate
        } else {
            continue;
        };
        let path = entry.path();
        let relative_display_path = path
            .strip_prefix(root_path)
            .unwrap_or(&path)
            .to_string_lossy()
            .into_owned();
        candidates.push(ScannedEntry {
            name: entry.file_name().to_string_lossy().into_owned(),
            path,
            kind,
            relative_display_path,
        });
    }

    candidates.sort_by(|left, right| {
        left.name
            .cmp(&right.name)
            .then_with(|| entry_kind_order(left.kind).cmp(&entry_kind_order(right.kind)))
            .then_with(|| left.relative_display_path.cmp(&right.relative_display_path))
    });
    if candidates.len() > MAX_VISIBLE_ENTRIES_PER_DIRECTORY {
        candidates.truncate(MAX_VISIBLE_ENTRIES_PER_DIRECTORY);
        truncated = true;
    }
    Ok(ScannedDirectory {
        entries: candidates,
        truncated,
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
    validate_workspace_directory(&snapshot.root_path, &snapshot.root_path)?;
    let metadata = fs::symlink_metadata(&snapshot.entry_path)
        .map_err(|error| format!("The Workspace file is no longer accessible: {error}"))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err("The Workspace entry is no longer a regular file".to_string());
    }
    if !is_parquet_candidate(&snapshot.entry_path) {
        return Err("The Workspace entry is no longer a .parquet or .pq candidate".to_string());
    }
    let canonical = snapshot
        .entry_path
        .canonicalize()
        .map_err(|error| format!("Could not revalidate Workspace file: {error}"))?;
    if canonical != snapshot.entry_path {
        return Err(
            "The Workspace file now resolves through a symlink or to a different location"
                .to_string(),
        );
    }
    if canonical == snapshot.root_path || !canonical.starts_with(&snapshot.root_path) {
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

fn store_listing(
    registry: &mut WorkspaceRootRegistry,
    root_id: &str,
    parent_entry_id: Option<String>,
    generation: u64,
    mut scanned: ScannedDirectory,
) -> CommandResult<()> {
    let (cached_directories, cached_entries) = {
        let root = registry
            .roots
            .get(root_id)
            .ok_or_else(|| workspace_root_not_open(root_id))?;
        (root.listings.len(), root.entries.len())
    };
    if cached_directories >= MAX_CACHED_DIRECTORIES_PER_ROOT {
        return Err(directory_cache_limit_error());
    }
    enforce_entry_cache_limit(&mut scanned, cached_entries);

    let ids = allocate_references(registry, "workspace-entry", scanned.entries.len())?;
    let root = registry
        .roots
        .get_mut(root_id)
        .ok_or_else(|| workspace_root_not_open(root_id))?;
    if root.generation != generation {
        return Err(
            "The Workspace Root changed while its directory was being listed. Retry the listing."
                .to_string(),
        );
    }

    let mut entry_ids = Vec::with_capacity(scanned.entries.len());
    for (scanned_entry, entry_id) in scanned.entries.into_iter().zip(ids) {
        let summary = WorkspaceEntry {
            entry_id: entry_id.clone(),
            parent_entry_id: parent_entry_id.clone(),
            kind: scanned_entry.kind,
            name: scanned_entry.name,
            relative_display_path: scanned_entry.relative_display_path,
        };
        root.entries.insert(
            entry_id.clone(),
            WorkspaceEntryRecord {
                summary,
                path: scanned_entry.path,
                generation,
            },
        );
        entry_ids.push(entry_id);
    }
    root.listings.insert(
        parent_entry_id,
        DirectoryListing {
            generation,
            entry_ids,
            truncated: scanned.truncated,
        },
    );
    Ok(())
}

fn page_cached_listing(
    registry: &mut WorkspaceRootRegistry,
    root_id: &str,
    parent_entry_id: Option<String>,
    offset: usize,
    limit: usize,
) -> CommandResult<WorkspaceEntryPage> {
    let (generation, items, next_offset, truncated) = {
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
        let end = start.saturating_add(limit).min(listing.entry_ids.len());
        let items = listing.entry_ids[start..end]
            .iter()
            .filter_map(|entry_id| root.entries.get(entry_id))
            .map(|entry| entry.summary.clone())
            .collect::<Vec<_>>();
        (
            root.generation,
            items,
            (end < listing.entry_ids.len()).then_some(end),
            listing.truncated,
        )
    };

    let next_cursor = if let Some(next_offset) = next_offset {
        let cursor_id = allocate_reference(registry, "workspace-cursor")?;
        let root = registry
            .roots
            .get_mut(root_id)
            .ok_or_else(|| workspace_root_not_open(root_id))?;
        while root.cursors.len() >= MAX_ACTIVE_CURSORS_PER_ROOT {
            root.cursors.pop_first();
        }
        root.cursors.insert(
            cursor_id.clone(),
            CursorRecord {
                generation,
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
    if entry.summary.kind == WorkspaceEntryKind::Directory {
        return Err(format!(
            "Workspace entry `{entry_id}` is a plain directory. Only inspectable candidates can be activated."
        ));
    }
    Ok(EntrySnapshot {
        root_id: root_id.to_string(),
        entry_id: entry_id.to_string(),
        generation: root.generation,
        kind: entry.summary.kind,
        root_path: root.path.clone(),
        entry_path: entry.path.clone(),
    })
}

async fn ensure_snapshot_current(
    roots: &RwLock<WorkspaceRootRegistry>,
    snapshot: &EntrySnapshot,
) -> CommandResult<()> {
    let registry = roots.read().await;
    let root = registry
        .roots
        .get(&snapshot.root_id)
        .ok_or_else(|| workspace_root_not_open(&snapshot.root_id))?;
    if root.generation != snapshot.generation {
        return Err(
            "The Workspace Root was refreshed while the entry was being activated. Try again."
                .to_string(),
        );
    }
    let entry = root.entries.get(&snapshot.entry_id).ok_or_else(|| {
        format!(
            "Workspace entry `{}` is no longer valid. Refresh the Workspace Root.",
            snapshot.entry_id
        )
    })?;
    if entry.generation != snapshot.generation || entry.path != snapshot.entry_path {
        return Err(
            "The Workspace entry changed while it was being activated. Try again.".to_string(),
        );
    }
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

fn entry_kind_order(kind: WorkspaceEntryKind) -> u8 {
    match kind {
        WorkspaceEntryKind::Directory => 0,
        WorkspaceEntryKind::PaimonTableCandidate => 1,
        WorkspaceEntryKind::ParquetCandidate => 2,
    }
}

fn is_parquet_candidate(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            extension.eq_ignore_ascii_case("parquet") || extension.eq_ignore_ascii_case("pq")
        })
}

#[cfg(test)]
mod tests {
    use std::fs::{self, File};
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::*;
    use crate::{inspection_session, make_scoped_id};

    static TEST_SEQUENCE: AtomicU64 = AtomicU64::new(0);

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

    async fn add_test_root(state: &AppState, path: &Path) -> LocalWorkspaceRoot {
        let (canonical, name) = prepare_local_workspace_root(path.to_path_buf())
            .expect("test Workspace Root should validate");
        register_local_workspace_root(&state.workspace_roots, canonical, name)
            .await
            .expect("test Workspace Root should register")
    }

    async fn list_root(state: &AppState, root_id: &str, limit: usize) -> WorkspaceEntryPage {
        list_workspace_entries_inner(state, root_id, None, None, Some(limit))
            .await
            .expect("root directory should list")
    }

    #[tokio::test]
    async fn registering_a_root_replaces_the_one_already_open() {
        let state = AppState::default();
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
    async fn directory_pages_are_sorted_bounded_and_cursor_scoped() {
        let state = AppState::default();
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
        assert_eq!(first.items[0].name, "folder-a");
        assert_eq!(first.items[1].name, "item-000.parquet");
        assert!(!first.truncated);
        let cursor = first.next_cursor.expect("first page should continue");

        let second =
            list_workspace_entries_inner(&state, &root.root_id, None, Some(&cursor), Some(500))
                .await
                .expect("cursor page should list");
        assert_eq!(second.items.len(), 106);
        assert!(second.next_cursor.is_none());
        assert_eq!(second.generation, first.generation);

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

    #[test]
    fn directory_and_entry_cache_caps_are_explicit_and_truncate_safely() {
        assert!(
            directory_cache_limit_error().contains(&MAX_CACHED_DIRECTORIES_PER_ROOT.to_string())
        );

        let candidate = |name: &str| ScannedEntry {
            name: name.to_string(),
            path: PathBuf::from(name),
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
        let state = AppState::default();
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
    async fn listing_ignores_symlinks_and_unsupported_files_and_scopes_entries_to_roots() {
        use std::os::unix::fs::symlink;

        let state = AppState::default();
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
                .collect::<Vec<_>>(),
            vec!["visible-dir", "visible.PQ"]
        );
        assert!(
            fs::symlink_metadata(first_directory.path.join("linked.parquet"))
                .expect("symlink metadata should exist")
                .file_type()
                .is_symlink()
        );
        let candidate = page
            .items
            .iter()
            .find(|item| item.kind == WorkspaceEntryKind::ParquetCandidate)
            .expect("candidate should be listed");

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
        let state = AppState::default();
        let directory = TestDirectory::new("activation");
        let fixture =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../test-data/prisena-demo.parquet");
        fs::copy(&fixture, directory.path.join("sample.parquet"))
            .expect("fixture should copy into Workspace Root");
        let root = add_test_root(&state, &directory.path).await;
        let page = list_root(&state, &root.root_id, 100).await;
        let entry_id = page.items[0].entry_id.clone();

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

    #[tokio::test]
    async fn tauri_facades_accept_camel_case_refs_and_activation_mode() {
        use serde_json::json;
        use tauri::ipc::{CallbackFn, InvokeBody};
        use tauri::test::{INVOKE_KEY, get_ipc_response, mock_builder, mock_context, noop_assets};
        use tauri::webview::InvokeRequest;
        use tauri::{WebviewUrl, WebviewWindowBuilder};

        let state = AppState::default();
        let directory = TestDirectory::new("ipc");
        let fixture =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../test-data/prisena-demo.parquet");
        fs::copy(&fixture, directory.path.join("ipc.parquet"))
            .expect("fixture should copy into Workspace Root");
        let root = add_test_root(&state, &directory.path).await;
        let root_id = root.root_id;

        let app = mock_builder()
            .manage(state)
            .invoke_handler(tauri::generate_handler![
                crate::list_workspace_entries,
                crate::activate_workspace_entry,
                crate::remove_workspace_root
            ])
            .build(mock_context(noop_assets()))
            .expect("mock Tauri app should build");
        let webview = WebviewWindowBuilder::new(&app, "main", WebviewUrl::default())
            .build()
            .expect("mock Tauri WebView should build");
        let request = |cmd: &str, body: serde_json::Value| InvokeRequest {
            cmd: cmd.to_string(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: "tauri://localhost".parse().expect("test URL should parse"),
            body: InvokeBody::Json(body),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.to_string(),
        };

        let page = get_ipc_response(
            &webview,
            request(
                "list_workspace_entries",
                json!({ "rootId": root_id, "limit": 1 }),
            ),
        )
        .expect("list command should accept camelCase rootId")
        .deserialize::<serde_json::Value>()
        .expect("list response should deserialize");
        assert_eq!(page["rootId"], root_id);
        assert_eq!(page["items"][0]["kind"], "parquetCandidate");
        assert!(page["items"][0].get("entryId").is_some());
        assert!(page["items"][0].get("entry_id").is_none());
        let entry_id = page["items"][0]["entryId"]
            .as_str()
            .expect("entryId should be a string")
            .to_string();

        let opened = get_ipc_response(
            &webview,
            request(
                "activate_workspace_entry",
                json!({
                    "rootId": root_id,
                    "entryId": entry_id,
                    "mode": "fresh"
                }),
            ),
        )
        .expect("fresh command should accept camelCase refs and mode")
        .deserialize::<serde_json::Value>()
        .expect("activation response should deserialize");
        assert_eq!(opened["kind"], "opened");
        assert!(opened["overview"].get("sessionId").is_some());

        let existing = get_ipc_response(
            &webview,
            request(
                "activate_workspace_entry",
                json!({
                    "rootId": root_id,
                    "entryId": entry_id,
                    "mode": "focusOrOpen"
                }),
            ),
        )
        .expect("focus-or-open command should deserialize")
        .deserialize::<serde_json::Value>()
        .expect("focus response should deserialize");
        assert_eq!(existing["kind"], "existing");
        assert_eq!(existing["sessionIds"].as_array().unwrap().len(), 1);
        assert!(existing.get("sourceRevision").is_some());

        let removed = get_ipc_response(
            &webview,
            request("remove_workspace_root", json!({ "rootId": root_id })),
        )
        .expect("remove command should accept camelCase rootId")
        .deserialize::<bool>()
        .expect("remove response should deserialize");
        assert!(removed);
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
        let state = AppState::default();
        let directory = TestDirectory::new("paimon-discovery");
        copy_tree_into(
            &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../test-data/paimon/pk_mor"),
            &directory.path.join("pk_mor"),
        );
        fs::create_dir(directory.path.join("plain")).expect("plain directory should be created");

        let root = add_test_root(&state, &directory.path).await;
        let page = list_root(&state, &root.root_id, 100).await;

        let table = page
            .items
            .iter()
            .find(|item| item.name == "pk_mor")
            .expect("the table directory should be listed");
        assert_eq!(table.kind, WorkspaceEntryKind::PaimonTableCandidate);
        // A directory that is not a table stays a plain directory: discovery
        // must not promote every folder it cannot rule out.
        let plain = page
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
        let state = AppState::default();
        let directory = TestDirectory::new("paimon-plain");
        fs::create_dir(directory.path.join("plain")).expect("plain directory should be created");
        let root = add_test_root(&state, &directory.path).await;
        let page = list_root(&state, &root.root_id, 100).await;
        let entry_id = page.items[0].entry_id.clone();

        let error = activate_workspace_entry_inner(
            &state,
            &root.root_id,
            &entry_id,
            WorkspaceActivationMode::Fresh,
        )
        .await
        .expect_err("a plain directory is not an inspection target");
        assert!(error.contains("plain directory"), "{error}");
    }

    #[tokio::test]
    async fn a_paimon_table_directory_still_expands_to_its_own_files() {
        let state = AppState::default();
        let directory = TestDirectory::new("paimon-expand");
        copy_tree_into(
            &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../test-data/paimon/pk_mor"),
            &directory.path.join("pk_mor"),
        );
        let root = add_test_root(&state, &directory.path).await;
        let table = list_root(&state, &root.root_id, 100)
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
        assert!(
            data_files
                .items
                .iter()
                .any(|item| item.kind == WorkspaceEntryKind::ParquetCandidate),
            "a bucket holds Parquet candidates"
        );
    }

    #[tokio::test]
    async fn a_parquet_candidate_still_cannot_be_listed() {
        let state = AppState::default();
        let directory = TestDirectory::new("paimon-file-listing");
        let fixture =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../test-data/prisena-demo.parquet");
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
