use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use opendal::{EntryMode, Operator};
use paimon::catalog::Identifier;
use paimon::io::{FileIO, FileIOBuilder};
use paimon::spec::{
    FileKind, IndexManifest, Manifest, ManifestEntry, ManifestFileMeta, ManifestList, Snapshot,
    TableSchema,
};
use paimon::table::{SnapshotManager, Table};
use serde::de::DeserializeOwned;

use prisena_model::{CommandResult, FileStamp, OpenBudgetPolicy, PaimonOpenBudget};
use prisena_parquet::{
    ParquetRandomAccess, ParquetRangeFuture, RemoteParquetOverviewProvenance,
    inspect_parquet_file_from_random_access_in_optional_pool,
};

use super::*;

mod read_accounting;

const REMOTE_LOCATION: &str = "file:/";

#[derive(Clone)]
pub(super) struct RemotePaimonDescriptor {
    schema: TableSchema,
    snapshot_id: i64,
}

pub async fn open_remote_paimon_table_with_policy(
    operator: Operator,
    source_name: String,
    source_path: String,
    session_number: u64,
    policy: &OpenBudgetPolicy,
) -> CommandResult<PaimonSession> {
    let runtime = standalone_capture_runtime(policy)?;
    let session = open_remote_paimon_table_with_optional_capture(
        operator,
        source_name,
        source_path,
        session_number,
        policy,
        &runtime,
    )
    .await?;
    finish_standalone_capture(&runtime, &session)?;
    Ok(session)
}

pub async fn open_remote_paimon_table_with_capture(
    operator: Operator,
    source_name: String,
    source_path: String,
    session_number: u64,
    policy: &OpenBudgetPolicy,
    runtime: &CaptureRuntime,
) -> CommandResult<PaimonSession> {
    open_remote_paimon_table_with_optional_capture(
        operator,
        source_name,
        source_path,
        session_number,
        policy,
        runtime,
    )
    .await
}

async fn open_remote_paimon_table_with_optional_capture(
    operator: Operator,
    source_name: String,
    source_path: String,
    session_number: u64,
    policy: &OpenBudgetPolicy,
    runtime: &CaptureRuntime,
) -> CommandResult<PaimonSession> {
    policy.validate()?;
    validate_source_projection(&source_name, &source_path)?;
    let read_accounting = read_accounting::ReadAccounting::default();
    let operator = operator.layer(read_accounting.clone());
    let file_io = FileIOBuilder::new("file")
        .with_fs_operator(operator.clone())
        .build()
        .map_err(|error| format!("Could not construct contained Paimon input: {error}"))?;

    let selected = SnapshotManager::new(file_io.clone(), REMOTE_LOCATION.to_owned())
        .get_latest_snapshot()
        .await
        .map_err(|error| format!("Could not read this table's latest snapshot: {error}"))?
        .ok_or_else(|| {
            "Remote Paimon tables without a committed snapshot are not supported in this slice"
                .to_owned()
        })?;
    let snapshot_key = PathBuf::from("snapshot").join(format!("snapshot-{}", selected.id()));
    let (snapshot, snapshot_json, snapshot_stamp, _) = read_remote_json::<Snapshot>(
        &operator,
        &snapshot_key,
        policy.paimon.snapshot_json_bytes,
        "selected snapshot",
    )
    .await?;
    if snapshot != selected {
        return Err(format!(
            "Selected snapshot {} changed or decoded differently while Open was binding it",
            selected.id()
        ));
    }

    let schema_key = PathBuf::from("schema").join(format!("schema-{}", snapshot.schema_id()));
    let (schema, schema_json, schema_stamp, _) = read_remote_json::<TableSchema>(
        &operator,
        &schema_key,
        policy.paimon.schema_json_bytes,
        "bound schema",
    )
    .await?;
    if schema.id() != snapshot.schema_id() {
        return Err(format!(
            "Schema file `schema-{}` declares schema ID {}",
            snapshot.schema_id(),
            schema.id()
        ));
    }

    let table = Table::from_resolved_schema(
        file_io.clone(),
        Identifier::new("prisena", "data"),
        REMOTE_LOCATION.to_owned(),
        schema.clone(),
        BRANCH,
    )
    .map_err(|error| format!("Could not construct the contained Paimon table: {error}"))?;

    let mut walk = walk_remote_snapshot(
        &operator,
        &file_io,
        &snapshot,
        !schema.partition_keys().is_empty(),
        &policy.paimon,
    )
    .await?;
    walk.witnesses.insert(snapshot_key, snapshot_stamp);
    walk.witnesses.insert(schema_key, schema_stamp);
    intern_native_entries(&mut walk, &policy.paimon)?;
    finalize_active_membership(&mut walk, policy)?;

    let pinned = pin_snapshot(&table, snapshot.id()).await?;
    if pinned.travel_snapshot() != Some(&snapshot)
        || !pinned_schema_matches(pinned.schema(), &schema)
    {
        return Err(format!(
            "Pinned table did not resolve the exact snapshot/schema pair selected by Open: snapshot {}, schema {}",
            snapshot.id(),
            schema.id()
        ));
    }
    if walk.can_capture_provider_inventory() {
        capture_remote_provider_inventory(&mut walk, &operator, &pinned, policy).await?;
    }
    capture_remote_active_files(&mut walk, &operator, &source_path, session_number, policy).await?;

    let query_block = walk.query_block();
    let mut warnings = vec![
        "Remote Paimon structure was captured through one revision-guarded, table-rooted, read-only object closure. Later Preview and Query reacquire fresh purpose budgets but cannot add an object that Open did not admit."
            .to_owned(),
    ];
    if let Some(reason) = &walk.bound_exceeded {
        warnings.push(reason.clone());
    }
    let mut overview = build_overview(
        session_number,
        Path::new(&source_path),
        Some(&snapshot),
        &schema,
        &walk,
        Some(snapshot_json),
        Some(schema_json),
        query_block.clone(),
        warnings,
    );
    overview.source_name = source_name;
    overview.source_path = source_path;

    let current_revision_reservation = reserve_current_revision_candidate(runtime, policy)?;
    let current_revision = current_revision::CurrentRevisionArena::capture(
        &mut overview,
        &schema,
        policy.policy_version.clone(),
        &mut walk,
        &policy.paimon,
    )?;
    commit_current_revision_candidate(current_revision_reservation, &current_revision)?;
    let retained_bytes = measure_paimon_retained_bytes(&overview, &walk, &current_revision)?;
    if retained_bytes > policy.common.session_retained_bytes {
        return Err(format!(
            "Open budget exceeded for Paimon Session retained bytes: attempted {retained_bytes}, limit {}",
            policy.common.session_retained_bytes
        ));
    }
    // Includes revision binding, both metadata traversals, and Parquet children
    // exactly as delivered by the Operator. Core accounts its ORC/Avro readers
    // separately. Never substitute a Stat length for a decoder's source read.
    let metadata_source_read_bytes = read_accounting.bytes()?;

    Ok(PaimonSession {
        table_dir: PathBuf::new(),
        snapshot_id: Some(snapshot.id()),
        overview,
        current_revision,
        walk,
        pinned: None,
        remote_descriptor: Some(RemotePaimonDescriptor {
            schema,
            snapshot_id: snapshot.id(),
        }),
        query_block,
        retained_bytes,
        metadata_source_read_bytes,
        retained_value_window_bytes: usize::try_from(policy.paimon.retained_value_window_bytes)
            .map_err(|_| "Paimon retained-value window does not fit this platform".to_owned())?,
        all_live_reads_invalid: AtomicBool::new(false),
        query_live_reads_invalid: AtomicBool::new(false),
    })
}

pub(super) async fn queryable_with_operator(
    descriptor: &RemotePaimonDescriptor,
    operator: Operator,
) -> CommandResult<Table> {
    let file_io = FileIOBuilder::new("file")
        .with_fs_operator(operator)
        .build()
        .map_err(|error| format!("Could not construct remote Paimon Query input: {error}"))?;
    let table = Table::from_resolved_schema(
        file_io,
        Identifier::new("prisena", "data"),
        REMOTE_LOCATION.to_owned(),
        descriptor.schema.clone(),
        BRANCH,
    )
    .map_err(|error| format!("Could not reconstruct the remote Paimon table: {error}"))?;
    let pinned = pin_snapshot(&table, descriptor.snapshot_id).await?;
    if pinned.travel_snapshot().map(Snapshot::id) != Some(descriptor.snapshot_id)
        || !pinned_schema_matches(pinned.schema(), &descriptor.schema)
    {
        return Err(
            "The remote Paimon Query input did not preserve the Session's selected snapshot/schema"
                .to_owned(),
        );
    }
    Ok(pinned)
}

fn validate_source_projection(source_name: &str, source_path: &str) -> CommandResult<()> {
    if source_name.is_empty()
        || source_name.len() > 512
        || source_name.chars().any(char::is_control)
        || !source_path.starts_with("s3://")
        || source_path.len() > 4_096
        || source_path.chars().any(char::is_control)
    {
        return Err("The remote Paimon source projection is invalid".to_owned());
    }
    Ok(())
}

pub(super) fn validate_relative_path(path: &str) -> CommandResult<()> {
    if path.is_empty()
        || path.starts_with('/')
        || path.ends_with('/')
        || path.contains("//")
        || path.contains("://")
        || path.contains(['\\', '%', '?', '#'])
        || path
            .chars()
            .any(|character| character <= '\u{001f}' || character == '\u{007f}')
        || path
            .split('/')
            .any(|segment| segment.is_empty() || matches!(segment, "." | ".."))
    {
        return Err("The remote Paimon path is outside the table-rooted input".to_owned());
    }
    Ok(())
}

fn relative_string(path: &Path) -> CommandResult<String> {
    let value = path
        .to_str()
        .ok_or_else(|| "A remote Paimon path is not valid UTF-8".to_owned())?;
    validate_relative_path(value)?;
    Ok(value.to_owned())
}

fn file_io_path(path: &Path) -> CommandResult<String> {
    Ok(format!("file:/{}", relative_string(path)?))
}

async fn read_remote_json<T: DeserializeOwned>(
    operator: &Operator,
    path: &Path,
    byte_limit: u64,
    label: &str,
) -> CommandResult<(T, String, FileStamp, u64)> {
    let path = relative_string(path)?;
    let metadata = operator
        .stat(&path)
        .await
        .map_err(|error| format!("Could not inspect {label}: {error}"))?;
    if metadata.mode() != EntryMode::FILE {
        return Err(format!("The {label} is not a regular object"));
    }
    let bytes = metadata.content_length();
    if bytes > byte_limit {
        return Err(format!(
            "Open budget exceeded for {label}: attempted {bytes}, limit {byte_limit}"
        ));
    }
    let content = operator
        .read(&path)
        .await
        .map_err(|error| format!("Could not read {label}: {error}"))?
        .to_bytes();
    if u64::try_from(content.len()).unwrap_or(u64::MAX) != bytes {
        return Err(format!(
            "The {label} changed length while Open was reading it"
        ));
    }
    let raw = std::str::from_utf8(&content)
        .map_err(|error| format!("The {label} is not UTF-8 JSON: {error}"))?
        .to_owned();
    let decoded = serde_json::from_slice(&content)
        .map_err(|error| format!("Could not decode {label}: {error}"))?;
    Ok((
        decoded,
        raw,
        FileStamp {
            bytes,
            modified_nanos: 0,
        },
        bytes,
    ))
}

struct RemoteManifestDecoder<'a> {
    file_io: &'a FileIO,
    manifest_lists: BTreeMap<PathBuf, Result<Vec<ManifestFileMeta>, String>>,
    manifests: BTreeMap<PathBuf, Result<Arc<[ManifestEntry]>, String>>,
}

impl<'a> RemoteManifestDecoder<'a> {
    fn new(file_io: &'a FileIO) -> Self {
        Self {
            file_io,
            manifest_lists: BTreeMap::new(),
            manifests: BTreeMap::new(),
        }
    }

    async fn manifest_list(&mut self, path: &Path) -> Result<Vec<ManifestFileMeta>, String> {
        if let Some(decoded) = self.manifest_lists.get(path) {
            return decoded.clone();
        }
        let io_path = file_io_path(path)?;
        let decoded = ManifestList::read(self.file_io, &io_path)
            .await
            .map_err(|error| error.to_string());
        self.manifest_lists
            .insert(path.to_path_buf(), decoded.clone());
        decoded
    }

    async fn manifest(&mut self, path: &Path) -> Result<Arc<[ManifestEntry]>, String> {
        if let Some(decoded) = self.manifests.get(path) {
            return decoded.clone();
        }
        let io_path = file_io_path(path)?;
        let decoded = Manifest::read(self.file_io, &io_path)
            .await
            .map(Arc::<[ManifestEntry]>::from)
            .map_err(|error| error.to_string());
        self.manifests.insert(path.to_path_buf(), decoded.clone());
        decoded
    }
}

async fn walk_remote_snapshot(
    operator: &Operator,
    file_io: &FileIO,
    snapshot: &Snapshot,
    partitioned: bool,
    policy: &PaimonOpenBudget,
) -> CommandResult<ValidatedWalk> {
    let mut walk = ValidatedWalk::of(Path::new(""), partitioned);
    let mut decoder = RemoteManifestDecoder::new(file_io);
    let manifest_dir = PathBuf::from("manifest");
    let origin = format!("snapshot {}", snapshot.id());
    let mut lists: Vec<(ManifestRole, &str)> = vec![
        (ManifestRole::Base, snapshot.base_manifest_list()),
        (ManifestRole::Delta, snapshot.delta_manifest_list()),
    ];
    if let Some(changelog) = snapshot.changelog_manifest_list() {
        lists.push((ManifestRole::Changelog, changelog));
    }

    for (role, name) in lists {
        if walk.bound_exceeded.is_some() {
            break;
        }
        let field = format!("{origin} {}ManifestList", role.label());
        let Some(path) = accept_name(&mut walk, "manifestList", &field, &manifest_dir, name) else {
            continue;
        };
        let Some(bytes) = charge_remote_bytes(
            &mut walk,
            operator,
            "manifestList",
            &field,
            name,
            &path,
            policy,
        )
        .await
        else {
            continue;
        };
        let metas = match decoder.manifest_list(&path).await {
            Ok(metas) => metas,
            Err(error) => {
                let summary = unavailable_manifest(
                    walk.next_manifest_reference(),
                    name,
                    role,
                    bytes,
                    format!("This manifest list could not be decoded: {error}"),
                );
                let manifest = walk.push_manifest_list_terminal(summary);
                walk.link_artifact_to_manifest(&path, manifest);
                walk.reject(
                    "manifestList",
                    &field,
                    name,
                    "This manifest list could not be decoded, so its manifest closure is unavailable",
                );
                continue;
            }
        };
        for (source_list_ordinal, meta) in metas.into_iter().enumerate() {
            if u64::try_from(walk.manifests.len()).unwrap_or(u64::MAX)
                >= policy.manifest_occurrences
            {
                walk.bound_exceeded = Some(format!(
                    "Open budget exceeded for Paimon manifest occurrences: limit {}",
                    policy.manifest_occurrences
                ));
                break;
            }
            walk_remote_manifest(
                &mut walk,
                operator,
                &mut decoder,
                role,
                &meta,
                name,
                source_list_ordinal,
                &path,
                policy,
            )
            .await;
        }
    }

    if let Some(index_manifest) = snapshot.index_manifest() {
        let field = format!("{origin} indexManifest");
        if let Some(path) = accept_name(
            &mut walk,
            "manifestList",
            &field,
            &manifest_dir,
            index_manifest,
        ) && let Some(bytes) = charge_remote_bytes(
            &mut walk,
            operator,
            "manifestList",
            &field,
            index_manifest,
            &path,
            policy,
        )
        .await
        {
            walk_remote_index_manifest(&mut walk, file_io, index_manifest, &path, bytes, policy)
                .await;
        }
    }

    if let Some(reason) = &walk.bound_exceeded {
        Err(reason.clone())
    } else {
        Ok(walk)
    }
}

#[allow(clippy::too_many_arguments)]
async fn walk_remote_manifest(
    walk: &mut ValidatedWalk,
    operator: &Operator,
    decoder: &mut RemoteManifestDecoder<'_>,
    role: ManifestRole,
    meta: &ManifestFileMeta,
    list_name: &str,
    source_list_ordinal: usize,
    list_path: &Path,
    policy: &PaimonOpenBudget,
) {
    let name = meta.file_name();
    let field = format!("manifest list {list_name}");
    let manifest_dir = list_path
        .parent()
        .expect("an accepted remote Manifest List has one parent");
    let Some(path) = accept_name(walk, "manifest", &field, manifest_dir, name) else {
        return;
    };
    let Some(observed_bytes) =
        charge_remote_bytes(walk, operator, "manifest", &field, name, &path, policy).await
    else {
        if walk.bound_exceeded.is_none() {
            let summary = unavailable_manifest(
                walk.next_manifest_reference(),
                name,
                role,
                0,
                "This manifest could not be read as one stable object during Open.".to_owned(),
            );
            let manifest = walk.push_manifest(summary, Vec::new(), Vec::new());
            walk.set_manifest_occurrence_evidence(manifest, list_name, source_list_ordinal, meta);
            walk.link_artifact_to_manifest(list_path, manifest);
        }
        return;
    };
    let mut summary = PaimonManifest {
        reference: walk.next_manifest_reference(),
        file_name: name.to_owned(),
        role,
        declared_file_size: Some(meta.file_size()),
        observed_file_size: observed_bytes,
        num_added_files: Some(meta.num_added_files()),
        num_deleted_files: Some(meta.num_deleted_files()),
        schema_id: Some(meta.schema_id()),
        version: Some(meta.version()),
        min_bucket: meta.min_bucket(),
        max_bucket: meta.max_bucket(),
        min_level: meta.min_level(),
        max_level: meta.max_level(),
        entry_count: 0,
        entries: EntryAvailability::Decoded,
    };
    let entries = match decoder.manifest(&path).await {
        Ok(entries) => entries,
        Err(error) => {
            summary.entries = EntryAvailability::Unavailable {
                reason: format!("This manifest could not be decoded: {error}"),
            };
            let manifest = walk.push_manifest(summary, Vec::new(), Vec::new());
            walk.set_manifest_occurrence_evidence(manifest, list_name, source_list_ordinal, meta);
            walk.link_artifact_to_manifest(list_path, manifest);
            walk.link_artifact_to_manifest(&path, manifest);
            walk.reject(
                "manifest",
                field,
                name,
                "This manifest could not be decoded, so its paths could not be validated",
            );
            return;
        }
    };
    let mut rendered = Vec::with_capacity(entries.len());
    for (ordinal, entry) in entries.iter().enumerate() {
        if u64::try_from(walk.validated_entries).unwrap_or(u64::MAX) >= policy.manifest_entries {
            walk.bound_exceeded = Some(format!(
                "Open budget exceeded for Paimon manifest entries: limit {}",
                policy.manifest_entries
            ));
            break;
        }
        walk.validated_entries += 1;
        rendered.push(walk_entry(walk, ordinal, entry, name, role));
    }
    summary.entry_count = rendered.len();
    let manifest = walk.push_manifest(summary, rendered, entries);
    walk.set_manifest_occurrence_evidence(manifest, list_name, source_list_ordinal, meta);
    walk.link_artifact_to_manifest(list_path, manifest);
    walk.link_artifact_to_manifest(&path, manifest);
}

async fn walk_remote_index_manifest(
    walk: &mut ValidatedWalk,
    file_io: &FileIO,
    name: &str,
    path: &Path,
    observed_bytes: u64,
    policy: &PaimonOpenBudget,
) {
    let mut summary = PaimonManifest {
        reference: walk.next_manifest_reference(),
        file_name: name.to_owned(),
        role: ManifestRole::Index,
        declared_file_size: None,
        observed_file_size: observed_bytes,
        num_added_files: None,
        num_deleted_files: None,
        schema_id: None,
        version: None,
        min_bucket: None,
        max_bucket: None,
        min_level: None,
        max_level: None,
        entry_count: 0,
        entries: EntryAvailability::Decoded,
    };
    let io_path = match file_io_path(path) {
        Ok(path) => path,
        Err(error) => {
            summary.entries = EntryAvailability::Unavailable { reason: error };
            walk.push_manifest(summary, Vec::new(), Vec::new());
            return;
        }
    };
    match IndexManifest::read(file_io, &io_path).await {
        Ok(entries) => {
            if u64::try_from(entries.len()).unwrap_or(u64::MAX) > policy.manifest_entries {
                walk.bound_exceeded = Some(format!(
                    "Open budget exceeded for Paimon index manifest entries: attempted {}, limit {}",
                    entries.len(),
                    policy.manifest_entries
                ));
                return;
            }
            summary.entry_count = entries.len();
            let index_dir = PathBuf::from("index");
            for (ordinal, entry) in entries.iter().enumerate() {
                let field = format!("index manifest {name} entry {ordinal}");
                if let Some(index_path) = accept_name(
                    walk,
                    "indexFile",
                    &field,
                    &index_dir,
                    &entry.index_file.file_name,
                ) && entry.kind == FileKind::Add
                {
                    walk.provider_path_candidates.insert(index_path);
                }
            }
            walk.index_manifest = Some(WalkedIndexManifest {
                file_name: name.to_owned(),
                observed_file_size: observed_bytes,
                entries,
                availability: EntryAvailability::Decoded,
            });
        }
        Err(error) => {
            let availability = EntryAvailability::Unavailable {
                reason: format!("This index manifest could not be decoded: {error}"),
            };
            summary.entries = availability.clone();
            walk.index_manifest = Some(WalkedIndexManifest {
                file_name: name.to_owned(),
                observed_file_size: observed_bytes,
                entries: Vec::new(),
                availability,
            });
            walk.reject(
                "manifest",
                format!("index manifest {name}"),
                name,
                "This index manifest could not be decoded, so its referenced paths are unavailable",
            );
        }
    }
    let manifest = walk.push_manifest(summary, Vec::new(), Vec::new());
    walk.link_artifact_to_manifest(path, manifest);
}

#[allow(clippy::too_many_arguments)]
async fn charge_remote_bytes(
    walk: &mut ValidatedWalk,
    operator: &Operator,
    scope: &'static str,
    origin: &str,
    name: &str,
    path: &Path,
    policy: &PaimonOpenBudget,
) -> Option<u64> {
    let relative = match relative_string(path) {
        Ok(path) => path,
        Err(error) => {
            walk.reject(scope, origin, name, error);
            return None;
        }
    };
    let metadata = match operator.stat(&relative).await {
        Ok(metadata) if metadata.mode() == EntryMode::FILE => metadata,
        Ok(_) => {
            walk.reject(scope, origin, name, "This path is not a regular object");
            return None;
        }
        Err(error) => {
            walk.reject(
                scope,
                origin,
                name,
                format!("This object could not be revision-bound: {error}"),
            );
            return None;
        }
    };
    let bytes = metadata.content_length();
    let stamp = FileStamp {
        bytes,
        modified_nanos: 0,
    };
    if let Some(existing) = walk.witnesses.get(path) {
        if existing != &stamp {
            walk.artifact_capture_failure.get_or_insert_with(|| {
                format!("Manifest artifact `{name}` changed between repeated declarations")
            });
            return None;
        }
        return Some(bytes);
    }
    if u64::try_from(walk.witnesses.len()).unwrap_or(u64::MAX) >= policy.manifest_artifacts {
        walk.bound_exceeded = Some(format!(
            "Open budget exceeded for unique Paimon manifest artifacts: limit {}",
            policy.manifest_artifacts
        ));
        return None;
    }
    if bytes > policy.manifest_artifact_bytes {
        walk.bound_exceeded = Some(format!(
            "Open budget exceeded for one Paimon manifest artifact: `{name}` has {bytes} bytes, limit {}",
            policy.manifest_artifact_bytes
        ));
        return None;
    }
    let attempted = walk.validated_bytes.saturating_add(bytes);
    if attempted > policy.all_manifest_artifact_bytes {
        walk.bound_exceeded = Some(format!(
            "Open budget exceeded for all Paimon manifest artifacts: attempted {attempted}, limit {}",
            policy.all_manifest_artifact_bytes
        ));
        return None;
    }
    walk.validated_bytes = attempted;
    walk.witnesses.insert(path.to_path_buf(), stamp);
    Some(bytes)
}

async fn retain_remote_witness(
    operator: &Operator,
    witnesses: &mut BTreeMap<PathBuf, FileStamp>,
    path: &Path,
) -> CommandResult<(u64, String)> {
    let relative = relative_string(path)?;
    let metadata = operator.stat(&relative).await.map_err(|error| {
        format!("active data object `{relative}` could not be inspected: {error}")
    })?;
    if metadata.mode() != EntryMode::FILE {
        return Err(format!(
            "active data object `{relative}` is not a regular object"
        ));
    }
    let bytes = metadata.content_length();
    witnesses.insert(
        path.to_path_buf(),
        FileStamp {
            bytes,
            modified_nanos: 0,
        },
    );
    let modified_at = metadata
        .last_modified()
        .map(|value| value.to_string())
        .unwrap_or_else(|| "1970-01-01T00:00:00Z".to_owned());
    Ok((bytes, modified_at))
}

#[derive(Clone)]
struct OperatorParquetReader {
    operator: Operator,
    relative_path: String,
    len: u64,
}

impl ParquetRandomAccess for OperatorParquetReader {
    fn len(&self) -> u64 {
        self.len
    }

    fn read_range(&self, range: std::ops::Range<u64>) -> ParquetRangeFuture<'_> {
        Box::pin(async move {
            self.operator
                .read_with(&self.relative_path)
                .range(range)
                .await
                .map(|buffer| buffer.to_bytes())
                .map_err(|error| format!("Remote Paimon Parquet range failed: {error}"))
        })
    }
}

async fn capture_remote_active_files(
    walk: &mut ValidatedWalk,
    operator: &Operator,
    source_path: &str,
    session_number: u64,
    policy: &OpenBudgetPolicy,
) -> CommandResult<()> {
    let active = walk.active_occurrences.clone();
    let path_conflicts = walk.active_path_conflicts.clone();
    let mut decisions = BTreeMap::<FileIdentity, DrillIn>::new();
    let mut child_failures = 0_usize;
    let mut child_row_groups = 0_u64;
    let mut child_column_chunks = 0_u64;
    let mut child_pages = 0_u64;
    let mut offset_index_bytes = 0_u64;
    for (identity, occurrence_ordinal) in &active {
        let occurrence = walk.occurrences[*occurrence_ordinal].clone();
        if path_conflicts.contains(identity) || walk.intrinsic_identity_conflicts.contains(identity)
        {
            decisions.insert(
                identity.clone(),
                DrillIn::Rejected {
                    reason: "This active identity has no unique provider object binding, so Open minted no usable File Reference."
                        .to_owned(),
                },
            );
            continue;
        }
        let Some(path) = occurrence
            .path
            .clone()
            .or_else(|| walk.provider_data_paths.get(identity).cloned())
        else {
            decisions.insert(
                identity.clone(),
                DrillIn::NotImplemented {
                    reason: "The exact pinned provider did not produce one validated object binding for this active file identity."
                        .to_owned(),
                },
            );
            continue;
        };
        let witness = retain_remote_witness(operator, &mut walk.child_witnesses, &path).await;
        if occurrence.format != DataFileFormat::Parquet {
            if u64::try_from(walk.data_files.len()).unwrap_or(u64::MAX)
                >= policy.paimon.file_references
            {
                return Err(format!(
                    "Open budget exceeded for Paimon File References: limit {}",
                    policy.paimon.file_references
                ));
            }
            let reference = walk.mint_reference("file", walk.data_files.len());
            let capture = match witness {
                Ok(_)
                    if matches!(
                        occurrence.format,
                        DataFileFormat::Orc | DataFileFormat::Avro
                    ) =>
                {
                    ParquetCapture::External(occurrence.format)
                }
                Ok(_) => ParquetCapture::Unavailable(
                    "This remote data-file format is not inspectable".to_owned(),
                ),
                Err(reason) => {
                    child_failures += 1;
                    ParquetCapture::Unavailable(reason)
                }
            };
            let decision = match &capture {
                ParquetCapture::External(_) => DrillIn::Available {
                    file_reference: reference.clone(),
                },
                ParquetCapture::Unavailable(reason) => DrillIn::Unavailable {
                    file_reference: reference.clone(),
                    reason: reason.clone(),
                },
                ParquetCapture::Available(_) => unreachable!("non-Parquet remote branch"),
            };
            walk.data_files.insert(
                reference,
                WalkedDataFile {
                    path,
                    file_name: occurrence.file_name.clone(),
                    capture,
                },
            );
            decisions.insert(identity.clone(), decision);
            continue;
        }
        if u64::try_from(walk.data_files.len()).unwrap_or(u64::MAX) >= policy.paimon.file_references
        {
            return Err(format!(
                "Open budget exceeded for Paimon File References: limit {}",
                policy.paimon.file_references
            ));
        }
        let reference = walk.mint_reference("file", walk.data_files.len());
        let capture = match witness {
            Ok((len, modified_at)) => {
                let relative_path = relative_string(&path)?;
                let pool_remaining = policy
                    .parquet
                    .offset_index_bytes_per_session
                    .saturating_sub(offset_index_bytes);
                let reader = OperatorParquetReader {
                    operator: operator.clone(),
                    relative_path: relative_path.clone(),
                    len,
                };
                let provenance = RemoteParquetOverviewProvenance {
                    source_name: occurrence.file_name.clone(),
                    source_path: format!("{source_path}/{relative_path}"),
                    source_revision: format!("{BRANCH}@remote-child-{session_number}"),
                    modified_at,
                };
                match inspect_parquet_file_from_random_access_in_optional_pool(
                    &reader,
                    provenance,
                    session_number,
                    &policy.parquet,
                    pool_remaining,
                )
                .await
                {
                    Ok((subject, _)) => {
                        let counts = subject.structure_counts();
                        child_row_groups = checked_child_total(
                            "Paimon child Row Groups",
                            child_row_groups,
                            counts.row_groups,
                            policy.paimon.child_row_groups,
                        )?;
                        child_column_chunks = checked_child_total(
                            "Paimon child Column Chunks",
                            child_column_chunks,
                            counts.column_chunks,
                            policy.paimon.child_column_chunks,
                        )?;
                        child_pages = checked_child_total(
                            "Paimon child Pages",
                            child_pages,
                            counts.pages,
                            policy.paimon.child_pages,
                        )?;
                        offset_index_bytes = offset_index_bytes
                            .checked_add(subject.offset_index_retained_bytes())
                            .ok_or_else(|| {
                                "Paimon child Offset Index accounting overflowed".to_owned()
                            })?;
                        ParquetCapture::Available(subject)
                    }
                    Err(reason) => {
                        child_failures += 1;
                        ParquetCapture::Unavailable(reason)
                    }
                }
            }
            Err(reason) => {
                child_failures += 1;
                ParquetCapture::Unavailable(reason)
            }
        };
        walk.data_files.insert(
            reference.clone(),
            WalkedDataFile {
                path: path.clone(),
                file_name: occurrence.file_name.clone(),
                capture,
            },
        );
        let decision = match &walk.data_files[&reference].capture {
            ParquetCapture::Available(_) => DrillIn::Available {
                file_reference: reference,
            },
            ParquetCapture::External(_) => DrillIn::Available {
                file_reference: reference,
            },
            ParquetCapture::Unavailable(reason) => DrillIn::Unavailable {
                file_reference: reference,
                reason: reason.clone(),
            },
        };
        decisions.insert(identity.clone(), decision);
    }
    if child_failures > 0 {
        walk.child_capture_failure = Some(format!(
            "{child_failures} active remote data file(s) could not produce stable Open-time structure. Query is disabled."
        ));
    }
    for occurrence in &walk.occurrences {
        let entry = &mut walk.manifests[occurrence.manifest].entries[occurrence.entry];
        if occurrence.kind == "delete" {
            entry.drill_in = DrillIn::NotImplemented {
                reason: "DELETE occurrences are evidence, not active drill-in targets".to_owned(),
            };
        } else if let Some(identity) = &occurrence.identity {
            if !active.contains_key(identity) {
                entry.drill_in = DrillIn::NotImplemented {
                    reason: "This ADD occurrence is not part of the merged active set".to_owned(),
                };
            } else if let Some(decision) = decisions.get(identity) {
                entry.drill_in = decision.clone();
            }
        }
    }
    Ok(())
}

async fn capture_remote_provider_inventory(
    walk: &mut ValidatedWalk,
    operator: &Operator,
    pinned: &Table,
    policy: &OpenBudgetPolicy,
) -> CommandResult<()> {
    let plan = match pinned
        .new_read_builder()
        .new_scan()
        .with_scan_all_files()
        .plan()
        .await
    {
        Ok(plan) => plan,
        Err(error) => {
            let reason = format!(
                "The exact pinned provider could not enumerate its live-read closure: {error}. Query is disabled."
            );
            walk.provider_capture_failure = Some(reason.clone());
            walk.provider_inventory_status = ProviderInventoryStatus::Unavailable { reason };
            return Ok(());
        }
    };
    let mut candidates = std::mem::take(&mut walk.provider_path_candidates);
    let mut planned_identities = BTreeSet::new();
    for split in plan.splits() {
        let partition = split.partition().to_serialized_bytes();
        for (file_ordinal, file) in split.data_files().iter().enumerate() {
            let identity = FileIdentity {
                bucket: split.bucket(),
                partition: partition.clone(),
                level: file.level,
                file_name: file.file_name.clone(),
                extra_files: file.extra_files.clone(),
                embedded_index: file.embedded_index.clone(),
                external_path: file.external_path.clone(),
            };
            planned_identities.insert(identity.clone());
            if let Some(deletion) = split
                .data_deletion_files()
                .and_then(|files| files.get(file_ordinal))
                .and_then(Option::as_ref)
            {
                retain_provider_dv_association(
                    walk,
                    (
                        file.file_name.clone(),
                        deletion.offset(),
                        deletion.length(),
                        deletion.cardinality(),
                    ),
                    identity.clone(),
                );
            }
            match remote_provider_path(&file.data_file_path(split.bucket_path())) {
                Ok(path) => {
                    retain_provider_data_path(walk, identity.clone(), path);
                }
                Err(reason) => walk.reject(
                    "providerPath",
                    format!("active data file {}", file.file_name),
                    file.data_file_path(split.bucket_path()),
                    reason,
                ),
            }
            for raw_path in file.collect_files(split.bucket_path()) {
                match remote_provider_path(&raw_path) {
                    Ok(path) => {
                        candidates.insert(path);
                    }
                    Err(reason) => walk.reject(
                        "providerPath",
                        format!("active data file {}", file.file_name),
                        raw_path,
                        reason,
                    ),
                }
            }
        }
        if let Some(deletion_files) = split.data_deletion_files() {
            for deletion in deletion_files.iter().flatten() {
                match remote_provider_path(deletion.path()) {
                    Ok(path) => {
                        candidates.insert(path);
                    }
                    Err(reason) => walk.reject(
                        "providerPath",
                        "active deletion-vector file",
                        deletion.path(),
                        reason,
                    ),
                }
            }
        }
    }
    if u64::try_from(candidates.len()).unwrap_or(u64::MAX) > policy.common.provider_paths {
        return Err(format!(
            "Open budget exceeded for provider-readable paths: attempted {}, limit {}",
            candidates.len(),
            policy.common.provider_paths
        ));
    }
    let mut unavailable = 0_usize;
    for path in candidates {
        if let Err(reason) =
            retain_remote_witness(operator, &mut walk.provider_witnesses, &path).await
        {
            unavailable += 1;
            walk.provider_capture_failure.get_or_insert(reason);
        }
    }
    if unavailable > 1 {
        let first_failure = walk
            .provider_capture_failure
            .as_deref()
            .unwrap_or("unknown");
        walk.provider_capture_failure = Some(format!(
            "{unavailable} provider-readable paths were unavailable during Open. Query is disabled. First failure: {first_failure}"
        ));
    }
    update_provider_path_conflicts(walk);
    settle_provider_inventory(walk, planned_identities);
    Ok(())
}

fn remote_provider_path(raw_path: &str) -> CommandResult<PathBuf> {
    let relative = raw_path
        .strip_prefix("file:/")
        .ok_or_else(|| "The Paimon provider resolved a non-contained storage path".to_owned())?;
    validate_relative_path(relative)?;
    let path = PathBuf::from(relative);
    if path.is_absolute()
        || path.components().any(|component| {
            matches!(
                component,
                Component::RootDir | Component::Prefix(_) | Component::ParentDir
            )
        })
    {
        return Err("The Paimon provider resolved a path outside the table root".to_owned());
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use datafusion::prelude::SessionContext;

    fn fixture_files(name: &str) -> Vec<(String, PathBuf)> {
        fn visit(root: &Path, directory: &Path, files: &mut Vec<(String, PathBuf)>) {
            for entry in std::fs::read_dir(directory).expect("read Paimon fixture directory") {
                let entry = entry.expect("read Paimon fixture entry");
                let path = entry.path();
                if path.is_dir() {
                    visit(root, &path, files);
                } else {
                    files.push((
                        path.strip_prefix(root)
                            .expect("fixture stays below root")
                            .to_string_lossy()
                            .replace('\\', "/"),
                        path,
                    ));
                }
            }
        }
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../test-data/paimon")
            .join(name);
        let mut files = Vec::new();
        visit(&root, &root, &mut files);
        files.sort_by(|left, right| left.0.cmp(&right.0));
        files
    }

    async fn fixture_operator(name: &str) -> Operator {
        let operator = Operator::new(opendal::services::Memory::default())
            .expect("construct fixture operator");
        for (relative, path) in fixture_files(name) {
            operator
                .write(&relative, std::fs::read(path).expect("read fixture object"))
                .await
                .expect("seed fixture object");
        }
        operator
    }

    #[tokio::test]
    async fn remote_metadata_budget_excludes_stat_only_data_payloads() {
        let operator = fixture_operator("orc_append").await;
        let (data_path, _) = fixture_files("orc_append")
            .into_iter()
            .find(|(path, _)| path.ends_with(".orc"))
            .expect("ORC fixture has a data member");
        // This leaf only witnesses ORC members; core owns their later capture.
        // A large opaque payload therefore must not spend the leaf's read budget.
        let data_bytes = 1024 * 1024;
        operator
            .write(&data_path, vec![0_u8; data_bytes])
            .await
            .expect("seed large stat-only member");
        let policy = OpenBudgetPolicy::default();
        let runtime = standalone_capture_runtime(&policy).unwrap();
        let remaining = 64 * 1024;
        runtime
            .charge_metadata_source_read(policy.common.metadata_source_read_bytes - remaining)
            .unwrap();
        let session = open_remote_paimon_table_with_capture(
            operator.clone(),
            "orc_append".to_owned(),
            "s3://warehouse/tables/orc_append".to_owned(),
            40,
            &policy,
            &runtime,
        )
        .await
        .expect("capture fixture structure");
        finish_standalone_capture(&runtime, &session)
            .expect("stat-only payload size must not exhaust metadata capture");
        assert!(session.query_block.is_none());
        assert_eq!(
            session.walk.provider_witnesses[Path::new(&data_path)].bytes,
            data_bytes as u64,
            "the complete object size still belongs to its revision witness"
        );
        let delivered = session.metadata_source_read_bytes();
        assert!(delivered > 0 && delivered < remaining);

        let smaller_runtime = standalone_capture_runtime(&policy).unwrap();
        smaller_runtime
            .charge_metadata_source_read(policy.common.metadata_source_read_bytes - (delivered - 1))
            .unwrap();
        let error = finish_standalone_capture(&smaller_runtime, &session)
            .expect_err("actual metadata reads still exhaust a smaller budget");
        assert!(error.contains("MetadataSourceReadBytes"), "{error}");
    }

    #[tokio::test]
    async fn injected_operator_builds_complete_remote_structure_and_query_descriptor() {
        let operator = fixture_operator("append_only").await;
        let session = open_remote_paimon_table_with_policy(
            operator.clone(),
            "append_only".to_owned(),
            "s3://warehouse/tables/append_only".to_owned(),
            41,
            &OpenBudgetPolicy::default(),
        )
        .await
        .expect("open remote Paimon fixture through injected input");

        assert!(session.is_remote());
        assert_eq!(session.overview.source_name, "append_only");
        assert_eq!(
            session.overview.source_path,
            "s3://warehouse/tables/append_only"
        );
        assert_eq!(session.overview.snapshot_id, Some(2));
        assert_eq!(session.overview.schema_id, 0);
        assert_eq!(session.walk.data_files.len(), 4);
        assert!(session.query_block.is_none());

        let table = session
            .remote_queryable_with_operator(operator)
            .await
            .expect("rebuild exact pinned table for one remote Query");
        let context = SessionContext::new();
        context
            .register_table(
                "data",
                Arc::new(
                    paimon_datafusion::PaimonTableProvider::try_new(table)
                        .expect("construct Paimon provider"),
                ),
            )
            .expect("register Paimon provider");
        let rows: usize = context
            .sql("SELECT id, name FROM data ORDER BY id")
            .await
            .expect("plan remote Paimon query")
            .collect()
            .await
            .expect("execute remote Paimon query")
            .iter()
            .map(|batch| batch.num_rows())
            .sum();
        assert_eq!(rows, 5);
    }

    #[tokio::test]
    async fn remote_external_paths_retain_terminal_structure_but_never_query() {
        let operator = fixture_operator("adversarial_data_file").await;
        let session = open_remote_paimon_table_with_policy(
            operator.clone(),
            "adversarial_data_file".to_owned(),
            "s3://warehouse/tables/adversarial_data_file".to_owned(),
            42,
            &OpenBudgetPolicy::default(),
        )
        .await
        .expect("peer structure remains publishable for a rejected closure");
        assert!(session.query_block.is_some());
        assert_eq!(session.walk.status(), ContainmentStatus::Rejected);
        let manifests = serde_json::to_value(session.manifests_page(0, 500))
            .expect("serialize adversarial manifests");
        let mut entries = Vec::new();
        for manifest in manifests["items"].as_array().expect("manifest items") {
            let reference = manifest["reference"].as_str().expect("manifest reference");
            let page = serde_json::to_value(
                session
                    .manifest_entries_page(reference, 0, 500)
                    .expect("project adversarial entries"),
            )
            .expect("serialize adversarial entries");
            entries.extend(
                page["items"]
                    .as_array()
                    .expect("entry items")
                    .iter()
                    .cloned(),
            );
        }
        let rejected = entries
            .iter()
            .find(|entry| entry["drillIn"]["status"] == "rejected")
            .expect("fixture contains one rejected path");
        assert_eq!(rejected["drillIn"]["status"], "rejected");
        assert!(rejected["drillIn"].get("fileReference").is_none());
        assert!(
            session
                .remote_queryable_with_operator(operator)
                .await
                .is_err(),
            "a rejected external path cannot produce a Query table"
        );
    }

    #[tokio::test]
    async fn remote_query_matrix_covers_pk_dv_schema_evolution_and_orc() {
        for (ordinal, (name, sql, expected_rows)) in [
            ("pk_mor", "SELECT id, name FROM data ORDER BY id", 3_usize),
            ("pk_dv", "SELECT id, name FROM data ORDER BY id", 3_usize),
            (
                "schema_evo",
                "SELECT id, age FROM data ORDER BY id",
                3_usize,
            ),
            ("orc_append", "SELECT id FROM data ORDER BY id", 3_usize),
        ]
        .into_iter()
        .enumerate()
        {
            let operator = fixture_operator(name).await;
            let session = open_remote_paimon_table_with_policy(
                operator.clone(),
                name.to_owned(),
                format!("s3://warehouse/tables/{name}"),
                100 + ordinal as u64,
                &OpenBudgetPolicy::default(),
            )
            .await
            .unwrap_or_else(|error| panic!("open remote {name}: {error}"));
            assert!(session.query_block.is_none(), "{name} query block");
            let table = session
                .remote_queryable_with_operator(operator)
                .await
                .unwrap_or_else(|error| panic!("rebuild remote {name}: {error}"));
            let context = SessionContext::new();
            context
                .register_table(
                    "data",
                    Arc::new(
                        paimon_datafusion::PaimonTableProvider::try_new(table)
                            .unwrap_or_else(|error| panic!("provider for {name}: {error}")),
                    ),
                )
                .expect("register matrix provider");
            let rows: usize = context
                .sql(sql)
                .await
                .unwrap_or_else(|error| panic!("plan {name}: {error}"))
                .collect()
                .await
                .unwrap_or_else(|error| panic!("execute {name}: {error}"))
                .iter()
                .map(|batch| batch.num_rows())
                .sum();
            assert_eq!(rows, expected_rows, "{name}");
        }
    }
}
