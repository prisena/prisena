//! Revision-bound Apache Paimon table inspection.
//!
//! One Paimon table directory is one Inspection Target (ADR-0021). Opening it
//! binds the latest `main`-branch snapshot and walks that snapshot's closed
//! manifest set exactly once. That single walk both enforces containment
//! (ADR-0023) and produces the structure evidence the routes render (ADR-0024),
//! so evidence cannot exist for a path the walk never validated.
//!
//! Containment here is temporal, not physical. The dependency follows
//! manifest-supplied paths without confinement and cannot be confined at the
//! filesystem layer, so this module validates every name the pinned snapshot can
//! cause to be opened, before the name is joined onto a directory. Do not
//! describe it as a sandbox.
//!
//! One refinement worth stating, because it is easy to mistake for safety. The
//! dependency's local storage operator is rooted at `/` and its object-store
//! layer rejects any operation path containing `..`, so a parent-segment name
//! happens to fail on its way through. That is incidental normalisation in a
//! transitive dependency, not a guarantee, and it does nothing about the
//! dangerous case: an absolute path such as `/etc/passwd` contains no `..`,
//! resolves inside the root, and is read without complaint. The gate below is
//! what refuses it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use chrono::{SecondsFormat, TimeZone, Utc};
use paimon::catalog::Identifier;
use paimon::io::FileIO;
use paimon::spec::{
    DataFileMeta, IndexManifest, Manifest, ManifestEntry, ManifestFileMeta, ManifestList, Snapshot,
    TableSchema,
};
use paimon::table::{SchemaManager, Table};
use serde::Serialize;

use super::{CommandResult, ParquetSubject, make_scoped_id, page_bounds, truncate_chars};

/// Only `main` is reachable in this slice. The selector exists so branch and tag
/// support can be added without changing the Revision's shape (ADR-0028).
const BRANCH: &str = "main";

/// First-slice walk bounds. Exceeding either disables query and marks the
/// structure validated-through-N; neither refuses the open.
const MAX_VALIDATED_ENTRIES: usize = 20_000;
const MAX_WALK_BYTES: u64 = 64 * 1_024 * 1_024;

/// Snapshot and schema files are the authoritative raw evidence, but they are
/// still untrusted input, so the retained text is bounded.
const MAX_RETAINED_JSON_CHARS: usize = 256 * 1_024;
const MAX_PARTITION_HEX_BYTES: usize = 32;
const MAX_REJECTIONS: usize = 64;

/// A physical file the validated walk authorized reads of.
///
/// The reference is opaque and process-local, and only [`ValidatedWalk`] mints
/// one. Because no other code path can produce a reference, containment extends
/// to Parquet drill-in by construction rather than by discipline (ADR-0026).
#[derive(Clone, Debug)]
struct WalkedDataFile {
    path: PathBuf,
    file_name: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
enum DataFileFormat {
    Parquet,
    Orc,
    Avro,
    Unknown,
}

impl DataFileFormat {
    fn of(file_name: &str) -> Self {
        match Path::new(file_name)
            .extension()
            .and_then(|value| value.to_str())
        {
            Some("parquet") => Self::Parquet,
            Some("orc") => Self::Orc,
            Some("avro") => Self::Avro,
            _ => Self::Unknown,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
enum ManifestRole {
    Base,
    Delta,
    Changelog,
    Index,
}

impl ManifestRole {
    fn label(self) -> &'static str {
        match self {
            Self::Base => "base",
            Self::Delta => "delta",
            Self::Changelog => "changelog",
            Self::Index => "index",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
enum ContainmentStatus {
    Clean,
    Rejected,
    BoundExceeded,
}

/// One name the walk refused to follow, kept verbatim so the reader sees what
/// the table actually asked for (ADR-0023).
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ContainmentRejection {
    scope: &'static str,
    origin: String,
    rejected_path: String,
    reason: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ContainmentReport {
    status: ContainmentStatus,
    validated_entries: usize,
    validated_bytes: u64,
    truncated_rejections: bool,
    rejections: Vec<ContainmentRejection>,
}

/// Query availability is a property of the table, known at open time, not a
/// failure of a particular query (ADR-0027).
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub(super) enum QueryAvailability {
    Enabled,
    #[serde(rename_all = "camelCase")]
    Disabled {
        reason: String,
    },
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PaimonField {
    id: i32,
    name: String,
    data_type: String,
    nullable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    primary_key: bool,
    partition_key: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PaimonOption {
    key: String,
    value: String,
}

/// Evidence provenance differs by field and must be labelled: snapshot and
/// schema JSON is the file's own text, while every manifest-derived number is
/// decoder output at the crate's pinned version (ADR-0024).
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PaimonOverview {
    pub(super) session_id: String,
    pub(super) source_name: String,
    pub(super) source_path: String,
    pub(super) source_revision: String,
    file_size: u64,
    modified_at: String,
    pub(super) branch: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) snapshot_id: Option<i64>,
    pub(super) schema_id: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    snapshot_version: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    commit_kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    commit_user: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    commit_identifier: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    total_record_count: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    delta_record_count: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    changelog_record_count: Option<i64>,
    manifest_count: usize,
    manifest_entry_count: usize,
    data_file_count: usize,
    index_file_count: usize,
    primary_keys: Vec<String>,
    partition_keys: Vec<String>,
    fields: Vec<PaimonField>,
    options: Vec<PaimonOption>,
    /// The snapshot file's own JSON text. Authoritative raw evidence.
    #[serde(skip_serializing_if = "Option::is_none")]
    snapshot_json: Option<String>,
    /// The schema file's own JSON text. Authoritative raw evidence.
    #[serde(skip_serializing_if = "Option::is_none")]
    schema_json: Option<String>,
    containment: ContainmentReport,
    query: QueryAvailability,
    warnings: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PaimonManifest {
    reference: String,
    file_name: String,
    role: ManifestRole,
    #[serde(skip_serializing_if = "Option::is_none")]
    declared_file_size: Option<i64>,
    observed_file_size: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    num_added_files: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    num_deleted_files: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    schema_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    version: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    min_bucket: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_bucket: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    min_level: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_level: Option<i32>,
    entry_count: usize,
    entries: EntryAvailability,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub(super) enum EntryAvailability {
    Decoded,
    /// A manifest that fails to decode degrades this part of the structure
    /// rather than failing the open; query is refused whole-table instead.
    #[serde(rename_all = "camelCase")]
    Unavailable {
        reason: String,
    },
}

/// Whether one manifest entry's data file can be opened as a nested Parquet
/// route. The File Reference exists only in the `available` case.
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub(super) enum DrillIn {
    #[serde(rename_all = "camelCase")]
    Available { file_reference: String },
    #[serde(rename_all = "camelCase")]
    NotImplemented { reason: String },
    #[serde(rename_all = "camelCase")]
    Rejected { reason: String },
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PaimonManifestEntry {
    ordinal: usize,
    kind: &'static str,
    bucket: i32,
    total_buckets: i32,
    level: i32,
    file_name: String,
    file_format: DataFileFormat,
    file_size: i64,
    row_count: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    delete_row_count: Option<i64>,
    min_sequence_number: i64,
    max_sequence_number: i64,
    schema_id: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    creation_time: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    embedded_index_bytes: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    external_path: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    extra_files: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    first_row_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    value_stats_cols: Option<Vec<String>>,
    /// Raw `BinaryRow` bytes as hex. Not decoded partition values.
    partition_binary_row: String,
    partition_bytes: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    min_key_bytes: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_key_bytes: Option<usize>,
    drill_in: DrillIn,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PaimonManifestPage {
    offset: usize,
    limit: usize,
    total: usize,
    items: Vec<PaimonManifest>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PaimonManifestEntryPage {
    manifest: String,
    manifest_file_name: String,
    offset: usize,
    limit: usize,
    total: usize,
    items: Vec<PaimonManifestEntry>,
    entries: EntryAvailability,
}

#[derive(Debug)]
struct WalkedManifest {
    summary: PaimonManifest,
    entries: Vec<PaimonManifestEntry>,
}

/// The single traversal of the pinned snapshot's closed manifest set.
#[derive(Debug, Default)]
struct ValidatedWalk {
    table_dir: PathBuf,
    /// A partitioned table's data files live one level deeper, under escaped
    /// `key=value` segments this slice does not compute, so their layout is not
    /// resolvable here even though the table opens, walks, and queries.
    partitioned: bool,
    manifests: Vec<WalkedManifest>,
    by_reference: BTreeMap<String, usize>,
    data_files: BTreeMap<String, WalkedDataFile>,
    rejections: Vec<ContainmentRejection>,
    truncated_rejections: bool,
    validated_entries: usize,
    validated_bytes: u64,
    bound_exceeded: Option<String>,
    declared_data_bytes: u64,
    data_file_count: usize,
    index_file_count: usize,
}

impl ValidatedWalk {
    fn of(table_dir: &Path, partitioned: bool) -> Self {
        Self {
            table_dir: table_dir.to_path_buf(),
            partitioned,
            ..Self::default()
        }
    }

    /// Mint the reference for the manifest that [`Self::push_manifest`] will
    /// store next, so a summary can carry its own reference.
    fn next_manifest_reference(&self) -> String {
        mint_reference("mf", self.manifests.len())
    }

    fn push_manifest(&mut self, summary: PaimonManifest, entries: Vec<PaimonManifestEntry>) {
        self.by_reference
            .insert(summary.reference.clone(), self.manifests.len());
        self.manifests.push(WalkedManifest { summary, entries });
    }

    fn reject(
        &mut self,
        scope: &'static str,
        origin: impl Into<String>,
        rejected_path: impl Into<String>,
        reason: impl Into<String>,
    ) {
        if self.rejections.len() >= MAX_REJECTIONS {
            self.truncated_rejections = true;
            return;
        }
        self.rejections.push(ContainmentRejection {
            scope,
            origin: origin.into(),
            rejected_path: truncate_chars(rejected_path.into(), 512),
            reason: reason.into(),
        });
    }

    fn status(&self) -> ContainmentStatus {
        if !self.rejections.is_empty() {
            ContainmentStatus::Rejected
        } else if self.bound_exceeded.is_some() {
            ContainmentStatus::BoundExceeded
        } else {
            ContainmentStatus::Clean
        }
    }

    fn report(&self) -> ContainmentReport {
        ContainmentReport {
            status: self.status(),
            validated_entries: self.validated_entries,
            validated_bytes: self.validated_bytes,
            truncated_rejections: self.truncated_rejections,
            rejections: self.rejections.clone(),
        }
    }

    /// The one reason query is withheld, or `None` when the table is queryable.
    ///
    /// Excluding the offending files and querying the rest is not offered: a
    /// partial read returns quietly wrong rows (ADR-0023).
    fn query_block(&self) -> Option<String> {
        if !self.rejections.is_empty() {
            return Some(format!(
                "This table's metadata references {} path{} outside its own directory, so it cannot be read as a whole. Query is disabled; the rejected paths are listed under Overview.",
                self.rejections.len(),
                if self.rejections.len() == 1 { "" } else { "s" }
            ));
        }
        self.bound_exceeded.clone()
    }
}

/// One opened Paimon table, bound to one snapshot for the Session's lifetime.
pub(super) struct PaimonSession {
    table_dir: PathBuf,
    snapshot_id: Option<i64>,
    overview: PaimonOverview,
    walk: ValidatedWalk,
    /// `Some` only when a snapshot exists and the walk found nothing to reject.
    /// A table that failed containment never gets a pinned handle at all.
    pinned: Option<Table>,
    query_block: Option<String>,
    /// The most recently resolved data-file footer. Drill-in walks one file at a
    /// time, so a single slot gives a high hit rate with no eviction policy.
    parquet_cache: Mutex<Option<(String, ParquetSubject)>>,
}

impl PaimonSession {
    pub(super) fn overview(&self) -> &PaimonOverview {
        &self.overview
    }

    pub(super) fn table_dir(&self) -> &Path {
        &self.table_dir
    }

    /// Later native calls check only that the bound snapshot still exists.
    ///
    /// A committed snapshot is immutable, so a concurrent writer committing a
    /// new one does not invalidate this Session. Expiration does, and is named
    /// as the cause (ADR-0028).
    pub(super) fn ensure_snapshot_present(&self) -> CommandResult<()> {
        let Some(snapshot_id) = self.snapshot_id else {
            return Ok(());
        };
        let path = self
            .table_dir
            .join("snapshot")
            .join(format!("snapshot-{snapshot_id}"));
        if path.exists() {
            return Ok(());
        }
        Err(format!(
            "Snapshot {snapshot_id} is no longer present in this table; it was expired after this session was opened. Use Open Latest Revision to bind the current snapshot."
        ))
    }

    /// The pinned table, or the reason query is unavailable.
    pub(super) fn queryable(&self) -> Result<&Table, String> {
        if let Some(reason) = &self.query_block {
            return Err(reason.clone());
        }
        self.pinned.as_ref().ok_or_else(|| {
            "This table has no snapshot yet, so there is nothing to query.".to_string()
        })
    }

    pub(super) fn manifests_page(&self, offset: usize, limit: usize) -> PaimonManifestPage {
        let total = self.walk.manifests.len();
        let (start, end, effective_limit) = page_bounds(total, offset, limit);
        PaimonManifestPage {
            offset: start,
            limit: effective_limit,
            total,
            items: self.walk.manifests[start..end]
                .iter()
                .map(|manifest| manifest.summary.clone())
                .collect(),
        }
    }

    pub(super) fn manifest_entries_page(
        &self,
        manifest: &str,
        offset: usize,
        limit: usize,
    ) -> CommandResult<PaimonManifestEntryPage> {
        let index = self
            .walk
            .by_reference
            .get(manifest)
            .copied()
            .ok_or_else(|| format!("Manifest `{manifest}` is not part of the bound snapshot"))?;
        let walked = &self.walk.manifests[index];
        let total = walked.entries.len();
        let (start, end, effective_limit) = page_bounds(total, offset, limit);
        Ok(PaimonManifestEntryPage {
            manifest: manifest.to_string(),
            manifest_file_name: walked.summary.file_name.clone(),
            offset: start,
            limit: effective_limit,
            total,
            items: walked.entries[start..end].to_vec(),
            entries: walked.summary.entries.clone(),
        })
    }

    /// Resolve an opaque File Reference to a Parquet subject.
    ///
    /// A reference the walk did not mint is rejected here; that rejection is
    /// what makes containment on the drill-in path structural.
    pub(super) fn parquet_subject(&self, file_reference: &str) -> CommandResult<ParquetSubject> {
        let walked = self.walk.data_files.get(file_reference).ok_or_else(|| {
            "That file reference was not produced by this session's validated walk".to_string()
        })?;

        if let Some((cached_reference, subject)) = self
            .parquet_cache
            .lock()
            .ok()
            .and_then(|cache| cache.clone())
            && cached_reference == file_reference
        {
            return Ok(subject);
        }

        let (subject, _footer_bytes, _warning) = super::load_parquet_subject(&walked.path)
            .map_err(|error| {
                format!(
                    "Data file `{}` could not be read as Parquet: {error}",
                    walked.file_name
                )
            })?;
        if let Ok(mut cache) = self.parquet_cache.lock() {
            *cache = Some((file_reference.to_string(), subject.clone()));
        }
        Ok(subject)
    }
}

/// Probe, open, walk, and pin one table directory.
pub(super) async fn open_paimon_table(
    table_dir: PathBuf,
    session_number: u64,
) -> CommandResult<PaimonSession> {
    let table_dir = table_dir
        .canonicalize()
        .map_err(|error| format!("Could not resolve selected directory: {error}"))?;
    if !table_dir.is_dir() {
        return Err("The selected path is not a directory".to_string());
    }
    let location = table_dir
        .to_str()
        .ok_or_else(|| "The selected directory path is not valid UTF-8".to_string())?
        .to_string();

    probe_schema_directory(&table_dir)?;

    // `rest_env` is always None: this path constructs no REST catalog and no
    // cloud-backed FileIO (ADR-0022).
    let file_io = FileIO::from_path(&location)
        .and_then(|builder| builder.build())
        .map_err(|error| format!("Could not open the selected directory: {error}"))?;
    let schema_manager = SchemaManager::new(file_io.clone(), location.clone());
    let schema = schema_manager
        .latest()
        .await
        .map_err(|error| format!("Could not read this table's schema: {error}"))?
        .ok_or_else(|| {
            "The selected directory has a schema directory but no readable schema file, so it is not a Paimon table"
                .to_string()
        })?;
    let table = Table::new(
        file_io.clone(),
        Identifier::new("prisena", "data"),
        location.clone(),
        (*schema).clone(),
        None,
    );

    let snapshot = table
        .snapshot_manager()
        .get_latest_snapshot()
        .await
        .map_err(|error| format!("Could not read this table's latest snapshot: {error}"))?;

    let mut warnings = vec![
        "Prototype mode reads the selected table directory directly. The bound snapshot is immutable, so a concurrent writer committing a new snapshot does not invalidate this session; expiring the bound snapshot does."
            .to_string(),
    ];

    let walk = match snapshot.as_ref() {
        Some(snapshot) => {
            walk_snapshot(
                &file_io,
                &table_dir,
                snapshot,
                !schema.partition_keys().is_empty(),
            )
            .await
        }
        None => ValidatedWalk::default(),
    };

    let query_block = match snapshot.as_ref() {
        None => Some("This table has no snapshot yet, so there is nothing to query.".to_string()),
        Some(_) => walk.query_block(),
    };

    // Pinning only happens for a table that passed containment, so a violating
    // table never holds a handle a query could be built from.
    let pinned = match (snapshot.as_ref(), query_block.as_ref()) {
        (Some(snapshot), None) => Some(pin_snapshot(&table, snapshot.id()).await?),
        _ => None,
    };

    if let Some(reason) = &walk.bound_exceeded {
        warnings.push(reason.clone());
    }
    if walk.data_file_count > 0 && walk.data_files.is_empty() {
        warnings.push(
            "No data file in this snapshot is a Parquet file, so drill-in is not offered."
                .to_string(),
        );
    }

    let snapshot_json = snapshot
        .as_ref()
        .and_then(|snapshot| read_bounded_text(&snapshot_path(&table_dir, snapshot.id())));
    let schema_json = read_bounded_text(&schema_path(&table_dir, schema.id()));
    if snapshot.is_some() && snapshot_json.is_none() {
        warnings.push(
            "The snapshot file's own JSON text could not be retained as raw evidence.".to_string(),
        );
    }

    let overview = build_overview(
        session_number,
        &table_dir,
        snapshot.as_ref(),
        &schema,
        &walk,
        snapshot_json,
        schema_json,
        query_block.clone(),
        warnings,
    );

    Ok(PaimonSession {
        table_dir,
        snapshot_id: snapshot.as_ref().map(Snapshot::id),
        overview,
        walk,
        pinned,
        query_block,
        parquet_cache: Mutex::new(None),
    })
}

/// Whether a directory looks like a Paimon table, for Workspace discovery.
///
/// Discovery only needs the yes-or-no answer, and must stay cheap enough to run
/// once per directory in a listing, so it reuses the same probe the open path
/// runs rather than a second rule that could drift from it.
pub(super) fn is_paimon_table_directory(directory: &Path) -> bool {
    probe_schema_directory(directory).is_ok()
}

/// A directory is a Paimon table if it holds `schema/schema-N`.
fn probe_schema_directory(table_dir: &Path) -> CommandResult<()> {
    let schema_dir = table_dir.join("schema");
    let entries = std::fs::read_dir(&schema_dir).map_err(|_| {
        "The selected directory is not a Paimon table: it has no schema directory".to_string()
    })?;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if let Some(suffix) = name.strip_prefix("schema-")
            && !suffix.is_empty()
            && suffix.chars().all(|value| value.is_ascii_digit())
        {
            return Ok(());
        }
    }
    Err(
        "The selected directory is not a Paimon table: its schema directory holds no schema file"
            .to_string(),
    )
}

async fn pin_snapshot(table: &Table, snapshot_id: i64) -> CommandResult<Table> {
    let pinned = table
        .copy_with_time_travel(
            [("scan.snapshot-id".to_string(), snapshot_id.to_string())]
                .into_iter()
                .collect(),
        )
        .await
        .map_err(|error| format!("Could not pin snapshot {snapshot_id}: {error}"))?;
    if !pinned.has_resolved_travel_snapshot() {
        return Err(format!(
            "Snapshot {snapshot_id} could not be pinned, so this session's revision label would not describe what a query reads"
        ));
    }
    Ok(pinned)
}

/// Reject by allowlist, never by blocklist.
///
/// A name that passes is joined onto the directory the snapshot's own structure
/// predicts, so the fourth rule of the containment gate — that the name resolve
/// where the structure says — holds by construction rather than by a check.
fn plain_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains('/')
        && !name.contains('\\')
        && name
            .chars()
            .all(|value| value.is_ascii_alphanumeric() || matches!(value, '.' | '_' | '-'))
}

fn snapshot_path(table_dir: &Path, snapshot_id: i64) -> PathBuf {
    table_dir
        .join("snapshot")
        .join(format!("snapshot-{snapshot_id}"))
}

fn schema_path(table_dir: &Path, schema_id: i64) -> PathBuf {
    table_dir.join("schema").join(format!("schema-{schema_id}"))
}

async fn walk_snapshot(
    file_io: &FileIO,
    table_dir: &Path,
    snapshot: &Snapshot,
    partitioned: bool,
) -> ValidatedWalk {
    let mut walk = ValidatedWalk::of(table_dir, partitioned);
    let manifest_dir = table_dir.join("manifest");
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
        let Some(bytes) = charge_bytes(&mut walk, "manifestList", &field, name, &path) else {
            continue;
        };
        let metas = match ManifestList::read(file_io, &path_string(&path)).await {
            Ok(metas) => metas,
            Err(error) => {
                let summary = unavailable_manifest(
                    walk.next_manifest_reference(),
                    name,
                    role,
                    bytes,
                    format!("This manifest list could not be decoded: {error}"),
                );
                walk.push_manifest(summary, Vec::new());
                walk.reject(
                    "manifestList",
                    &field,
                    name,
                    "This manifest list could not be decoded, so the manifests it authorizes could not be validated",
                );
                continue;
            }
        };
        for meta in metas {
            if walk.bound_exceeded.is_some() {
                break;
            }
            walk_manifest(&mut walk, file_io, &manifest_dir, role, &meta, name).await;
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
        ) && let Some(bytes) =
            charge_bytes(&mut walk, "manifestList", &field, index_manifest, &path)
        {
            walk_index_manifest(&mut walk, file_io, table_dir, index_manifest, &path, bytes).await;
        }
    }

    walk
}

async fn walk_manifest(
    walk: &mut ValidatedWalk,
    file_io: &FileIO,
    manifest_dir: &Path,
    role: ManifestRole,
    meta: &ManifestFileMeta,
    list_name: &str,
) {
    let name = meta.file_name();
    let field = format!("manifest list {list_name}");
    let Some(path) = accept_name(walk, "manifest", &field, manifest_dir, name) else {
        return;
    };
    let Some(observed_bytes) = charge_bytes(walk, "manifest", &field, name, &path) else {
        return;
    };

    let mut summary = PaimonManifest {
        reference: walk.next_manifest_reference(),
        file_name: name.to_string(),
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

    let entries = match Manifest::read(file_io, &path_string(&path)).await {
        Ok(entries) => entries,
        Err(error) => {
            summary.entries = EntryAvailability::Unavailable {
                reason: format!("This manifest could not be decoded: {error}"),
            };
            walk.push_manifest(summary, Vec::new());
            // An undecodable manifest cannot be validated, so the whole table
            // is refused for query even though the structure degrades gracefully.
            walk.reject(
                "manifest",
                field,
                name,
                "This manifest could not be decoded, so the paths it authorizes could not be validated",
            );
            return;
        }
    };

    let mut rendered = Vec::with_capacity(entries.len());
    for (ordinal, entry) in entries.iter().enumerate() {
        if walk.validated_entries >= MAX_VALIDATED_ENTRIES {
            walk.bound_exceeded = Some(format!(
                "This snapshot references more than {MAX_VALIDATED_ENTRIES} manifest entries. Structure is shown for the entries validated so far and query is disabled, because a partial validation cannot support a whole-table read."
            ));
            break;
        }
        walk.validated_entries += 1;
        rendered.push(walk_entry(walk, ordinal, entry, name));
    }

    summary.entry_count = rendered.len();
    walk.push_manifest(summary, rendered);
}

fn walk_entry(
    walk: &mut ValidatedWalk,
    ordinal: usize,
    entry: &ManifestEntry,
    manifest_name: &str,
) -> PaimonManifestEntry {
    let file = entry.file();
    let origin = format!("manifest {manifest_name} entry {ordinal}");
    let format = DataFileFormat::of(&file.file_name);
    let mut accepted = true;

    // An external path is a violation in this slice: it names a location the
    // snapshot's own structure does not predict, so the allowlist cannot place it.
    if let Some(external) = &file.external_path {
        walk.reject(
            "externalPath",
            &origin,
            external,
            "This data file declares an external path; reads outside the table directory are not authorized",
        );
        accepted = false;
    }
    if !plain_name(&file.file_name) {
        walk.reject(
            "dataFile",
            &origin,
            &file.file_name,
            "This data file name is not a plain name inside its bucket directory",
        );
        accepted = false;
    }
    for extra in &file.extra_files {
        if !plain_name(extra) {
            walk.reject(
                "extraFile",
                &origin,
                extra,
                "This sidecar file name is not a plain name inside its bucket directory",
            );
            accepted = false;
        }
    }

    let (kind, bucket) = entry_kind_and_bucket(entry);
    let drill_in = if !accepted {
        DrillIn::Rejected {
            reason: "This entry names a path outside the table directory, so it is not opened."
                .to_string(),
        }
    } else if walk.partitioned {
        // Offering drill-in and then failing to find the file would be a broken
        // promise; an explicit unavailable state is the honest answer.
        DrillIn::NotImplemented {
            reason:
                "Opening a data file inside a partitioned table is not implemented in this slice."
                    .to_string(),
        }
    } else if format == DataFileFormat::Parquet {
        let reference = mint_reference("df", walk.data_files.len());
        walk.data_files.insert(
            reference.clone(),
            WalkedDataFile {
                path: bucket_dir(walk, bucket).join(&file.file_name),
                file_name: file.file_name.clone(),
            },
        );
        DrillIn::Available {
            file_reference: reference,
        }
    } else {
        DrillIn::NotImplemented {
            reason: "Opening this data file's internal structure is not implemented in this slice."
                .to_string(),
        }
    };

    if accepted {
        walk.data_file_count += 1;
        walk.declared_data_bytes = walk
            .declared_data_bytes
            .saturating_add(u64::try_from(file.file_size).unwrap_or(0));
    }

    render_entry(ordinal, kind, bucket, entry, file, format, drill_in)
}

/// `ManifestEntry::kind` and `bucket` are `pub(crate)`, so they are read through
/// the type's derived serde model. Parsing `Debug` output would not be evidence.
fn entry_kind_and_bucket(entry: &ManifestEntry) -> (&'static str, i32) {
    let value = serde_json::to_value(entry).unwrap_or(serde_json::Value::Null);
    let kind = match value.get("_KIND").and_then(serde_json::Value::as_i64) {
        Some(0) => "add",
        Some(1) => "delete",
        _ => "unknown",
    };
    let bucket = value
        .get("_BUCKET")
        .and_then(serde_json::Value::as_i64)
        .and_then(|value| i32::try_from(value).ok())
        .unwrap_or(-1);
    (kind, bucket)
}

/// The bucket directory name is derived from the entry's bucket number, not
/// taken from a name in the file, so it cannot carry a traversal.
///
/// A partitioned table's data lives one level deeper, under escaped `key=value`
/// segments. Those segments are produced by the dependency from partition
/// values with `/`, `\` and `%` percent-escaped and always carry a `key=`
/// prefix, so a partition value cannot introduce a separator or a bare parent
/// segment. This slice does not compute them, so a partitioned table's entries
/// report drill-in as not implemented rather than minting a reference that
/// could not be resolved.
fn bucket_dir(walk: &ValidatedWalk, bucket: i32) -> PathBuf {
    walk.table_dir.join(format!("bucket-{bucket}"))
}

#[allow(clippy::too_many_arguments)]
fn render_entry(
    ordinal: usize,
    kind: &'static str,
    bucket: i32,
    entry: &ManifestEntry,
    file: &DataFileMeta,
    format: DataFileFormat,
    drill_in: DrillIn,
) -> PaimonManifestEntry {
    PaimonManifestEntry {
        ordinal,
        kind,
        bucket,
        total_buckets: entry.total_buckets(),
        level: file.level,
        file_name: truncate_chars(file.file_name.clone(), 512),
        file_format: format,
        file_size: file.file_size,
        row_count: file.row_count,
        delete_row_count: file.delete_row_count,
        min_sequence_number: file.min_sequence_number,
        max_sequence_number: file.max_sequence_number,
        schema_id: file.schema_id,
        creation_time: file
            .creation_time
            .map(|value| value.to_rfc3339_opts(SecondsFormat::Millis, true)),
        embedded_index_bytes: file.embedded_index.as_ref().map(Vec::len),
        external_path: file
            .external_path
            .clone()
            .map(|value| truncate_chars(value, 512)),
        extra_files: file
            .extra_files
            .iter()
            .map(|value| truncate_chars(value.clone(), 512))
            .collect(),
        first_row_id: file.first_row_id,
        value_stats_cols: file.value_stats_cols.clone(),
        partition_binary_row: hex_preview(entry.partition()),
        partition_bytes: entry.partition().len(),
        min_key_bytes: (!file.min_key.is_empty()).then_some(file.min_key.len()),
        max_key_bytes: (!file.max_key.is_empty()).then_some(file.max_key.len()),
        drill_in,
    }
}

async fn walk_index_manifest(
    walk: &mut ValidatedWalk,
    file_io: &FileIO,
    table_dir: &Path,
    name: &str,
    path: &Path,
    observed_bytes: u64,
) {
    let mut summary = PaimonManifest {
        reference: walk.next_manifest_reference(),
        file_name: name.to_string(),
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

    match IndexManifest::read(file_io, &path_string(path)).await {
        Ok(entries) => {
            summary.entry_count = entries.len();
            let index_dir = table_dir.join("index");
            for (ordinal, entry) in entries.iter().enumerate() {
                let field = format!("index manifest {name} entry {ordinal}");
                if accept_name(
                    walk,
                    "indexFile",
                    &field,
                    &index_dir,
                    &entry.index_file.file_name,
                )
                .is_some()
                {
                    walk.index_file_count += 1;
                }
            }
        }
        Err(error) => {
            summary.entries = EntryAvailability::Unavailable {
                reason: format!("This index manifest could not be decoded: {error}"),
            };
            walk.reject(
                "manifest",
                format!("index manifest {name}"),
                name,
                "This index manifest could not be decoded, so the deletion-vector and index paths it authorizes could not be validated",
            );
        }
    }

    walk.push_manifest(summary, Vec::new());
}

fn unavailable_manifest(
    reference: String,
    file_name: &str,
    role: ManifestRole,
    observed_bytes: u64,
    reason: String,
) -> PaimonManifest {
    PaimonManifest {
        reference,
        file_name: file_name.to_string(),
        role,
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
        entries: EntryAvailability::Unavailable { reason },
    }
}

/// Validate a name, then join it onto the directory the structure predicts.
fn accept_name(
    walk: &mut ValidatedWalk,
    scope: &'static str,
    origin: &str,
    directory: &Path,
    name: &str,
) -> Option<PathBuf> {
    if plain_name(name) {
        return Some(directory.join(name));
    }
    walk.reject(
        scope,
        origin,
        name,
        "This name is not a plain name inside the directory this snapshot's structure predicts",
    );
    None
}

/// Charge a file's real on-disk size against the walk's byte budget.
///
/// The declared sizes in the snapshot and the manifest lists are attacker
/// supplied, so the budget is charged from `stat` instead. This bounds ordinary
/// work; it does not stop a decompression bomb, which is a recorded limitation.
fn charge_bytes(
    walk: &mut ValidatedWalk,
    scope: &'static str,
    origin: &str,
    name: &str,
    path: &Path,
) -> Option<u64> {
    let bytes = match std::fs::metadata(path) {
        Ok(metadata) => metadata.len(),
        Err(error) => {
            // A name the snapshot declares but that cannot be read leaves the
            // paths behind it unvalidated, so the table is refused for query.
            walk.reject(
                scope,
                origin,
                name,
                format!("This file is named by the bound snapshot but could not be read: {error}"),
            );
            return None;
        }
    };
    if walk.validated_bytes.saturating_add(bytes) > MAX_WALK_BYTES {
        walk.bound_exceeded = Some(format!(
            "This snapshot's manifests exceed the {MAX_WALK_BYTES}-byte per-session validation budget. Structure is shown for the manifests validated so far and query is disabled, because a partial validation cannot support a whole-table read."
        ));
        return None;
    }
    walk.validated_bytes = walk.validated_bytes.saturating_add(bytes);
    Some(bytes)
}

fn mint_reference(prefix: &str, ordinal: usize) -> String {
    format!("{prefix}-{ordinal:x}")
}

fn path_string(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn hex_preview(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().min(MAX_PARTITION_HEX_BYTES) * 2 + 1);
    for byte in bytes.iter().take(MAX_PARTITION_HEX_BYTES) {
        out.push_str(&format!("{byte:02x}"));
    }
    if bytes.len() > MAX_PARTITION_HEX_BYTES {
        out.push('…');
    }
    out
}

fn read_bounded_text(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    Some(truncate_chars(text, MAX_RETAINED_JSON_CHARS))
}

#[allow(clippy::too_many_arguments)]
fn build_overview(
    session_number: u64,
    table_dir: &Path,
    snapshot: Option<&Snapshot>,
    schema: &TableSchema,
    walk: &ValidatedWalk,
    snapshot_json: Option<String>,
    schema_json: Option<String>,
    query_block: Option<String>,
    warnings: Vec<String>,
) -> PaimonOverview {
    let source_name = table_dir
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| table_dir.display().to_string());
    let primary_keys = schema.primary_keys().to_vec();
    let partition_keys = schema.partition_keys().to_vec();
    let fields = schema
        .fields()
        .iter()
        .map(|field| PaimonField {
            id: field.id(),
            name: field.name().to_string(),
            data_type: format!("{:?}", field.data_type()),
            nullable: field.data_type().is_nullable(),
            description: field.description().map(str::to_string),
            primary_key: primary_keys.iter().any(|key| key == field.name()),
            partition_key: partition_keys.iter().any(|key| key == field.name()),
        })
        .collect();
    let mut options: Vec<PaimonOption> = schema
        .options()
        .iter()
        .map(|(key, value)| PaimonOption {
            key: key.clone(),
            value: truncate_chars(value.clone(), 512),
        })
        .collect();
    options.sort_by(|left, right| left.key.cmp(&right.key));

    let modified_at = snapshot
        .and_then(|snapshot| i64::try_from(snapshot.time_millis()).ok())
        .and_then(|millis| Utc.timestamp_millis_opt(millis).single())
        .map(|value| value.to_rfc3339_opts(SecondsFormat::Millis, true))
        .unwrap_or_default();

    PaimonOverview {
        session_id: make_scoped_id("session", session_number),
        source_name,
        source_path: table_dir.display().to_string(),
        source_revision: revision_label(snapshot.map(Snapshot::id), schema.id()),
        file_size: walk.declared_data_bytes,
        modified_at,
        branch: BRANCH.to_string(),
        snapshot_id: snapshot.map(Snapshot::id),
        schema_id: schema.id(),
        snapshot_version: snapshot.map(Snapshot::version),
        commit_kind: snapshot.map(|snapshot| snapshot.commit_kind().to_string()),
        commit_user: snapshot.map(|snapshot| snapshot.commit_user().to_string()),
        commit_identifier: snapshot.map(Snapshot::commit_identifier),
        total_record_count: snapshot.and_then(Snapshot::total_record_count),
        delta_record_count: snapshot.and_then(Snapshot::delta_record_count),
        changelog_record_count: snapshot.and_then(Snapshot::changelog_record_count),
        manifest_count: walk.manifests.len(),
        manifest_entry_count: walk.validated_entries,
        data_file_count: walk.data_file_count,
        index_file_count: walk.index_file_count,
        primary_keys,
        partition_keys,
        fields,
        options,
        snapshot_json,
        schema_json,
        containment: walk.report(),
        query: match query_block {
            Some(reason) => QueryAvailability::Disabled { reason },
            None => QueryAvailability::Enabled,
        },
        warnings,
    }
}

/// A composite identity, not a content digest. Never describe it as a hash.
fn revision_label(snapshot_id: Option<i64>, schema_id: i64) -> String {
    match snapshot_id {
        Some(snapshot_id) => format!("{BRANCH}@snapshot-{snapshot_id}·schema-{schema_id}"),
        None => format!("{BRANCH}@no-snapshot·schema-{schema_id}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_names_reject_every_traversal_shape() {
        assert!(plain_name("data-1234-0.parquet"));
        assert!(plain_name("manifest-list-abc-0"));
        assert!(plain_name("bucket-0"));

        assert!(!plain_name(""));
        assert!(!plain_name("."));
        assert!(!plain_name(".."));
        assert!(!plain_name("../etc/passwd"));
        assert!(!plain_name("..\\windows"));
        assert!(!plain_name("/etc/passwd"));
        assert!(!plain_name("nested/name"));
        assert!(!plain_name("name with space"));
        assert!(!plain_name("naïve"));
        assert!(!plain_name("name\0"));
        assert!(!plain_name("name%2f"));
    }

    #[test]
    fn revision_labels_name_the_snapshot_and_schema() {
        assert_eq!(revision_label(Some(7), 2), "main@snapshot-7·schema-2");
        assert_eq!(revision_label(None, 0), "main@no-snapshot·schema-0");
    }

    #[test]
    fn data_file_formats_follow_the_extension() {
        assert_eq!(
            DataFileFormat::of("data-a-0.parquet"),
            DataFileFormat::Parquet
        );
        assert_eq!(DataFileFormat::of("data-a-0.orc"), DataFileFormat::Orc);
        assert_eq!(DataFileFormat::of("data-a-0.avro"), DataFileFormat::Avro);
        assert_eq!(DataFileFormat::of("data-a-0"), DataFileFormat::Unknown);
    }

    #[test]
    fn rejections_are_bounded_and_report_truncation() {
        let mut walk = ValidatedWalk::default();
        for ordinal in 0..(MAX_REJECTIONS + 5) {
            walk.reject("dataFile", format!("entry {ordinal}"), "../escape", "test");
        }
        assert_eq!(walk.rejections.len(), MAX_REJECTIONS);
        assert!(walk.truncated_rejections);
        assert_eq!(walk.status(), ContainmentStatus::Rejected);
        assert!(walk.query_block().is_some());
    }

    fn fixture_table() -> PathBuf {
        // Canonicalized on purpose: the dependency's local operator is rooted at
        // `/` and rejects any operation path containing `..`, so an uncanonical
        // fixture path fails for a reason that has nothing to do with the test.
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../test-data/paimon/append_only")
            .canonicalize()
            .expect("the fixture table should exist")
    }

    /// One real manifest entry from a fixture, with its data file rewritten.
    ///
    /// `BinaryTableStats` is `pub(crate)` even though `DataFileMeta` exposes it
    /// publicly, so a synthetic entry cannot be built from nothing. Starting
    /// from a real one is also the more honest test: only the field under test
    /// differs from what the reference writer produced.
    async fn fixture_entry(rewrite: impl FnOnce(&mut DataFileMeta)) -> ManifestEntry {
        let table_dir = fixture_table();
        let file_io = FileIO::from_path(table_dir.to_str().expect("fixture path is UTF-8"))
            .and_then(|builder| builder.build())
            .expect("fixture FileIO should build");
        let manifest = std::fs::read_dir(table_dir.join("manifest"))
            .expect("fixture manifests should list")
            .flatten()
            .map(|entry| entry.path())
            .find(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| {
                        name.starts_with("manifest-") && !name.starts_with("manifest-list-")
                    })
            })
            .expect("the fixture should hold a manifest");
        let entries = Manifest::read(&file_io, &path_string(&manifest))
            .await
            .expect("the fixture manifest should decode");
        let entry = entries.into_iter().next().expect("manifest has an entry");
        let mut file = entry.file().clone();
        rewrite(&mut file);
        ManifestEntry::new(paimon::spec::FileKind::Add, Vec::new(), 0, 1, file, 2)
    }

    /// `_EXTERNAL_PATH` is the one containment violation no fixture can carry:
    /// Paimon writes it as the null branch of a union, and switching a union
    /// branch changes the record's encoded length, which changes the enclosing
    /// Avro block's declared byte count. So it is covered here, against the
    /// same function the walk calls.
    #[tokio::test]
    async fn an_external_path_is_a_violation_even_when_the_file_name_is_plain() {
        let entry = fixture_entry(|file| {
            file.file_name = "data-abc-0.parquet".to_string();
            file.external_path = Some("/var/other/data-abc-0.parquet".to_string());
        })
        .await;
        let mut walk = ValidatedWalk::of(Path::new("/tmp/table"), false);
        let rendered = walk_entry(&mut walk, 0, &entry, "manifest-abc-0");

        assert_eq!(walk.status(), ContainmentStatus::Rejected);
        let rejection = walk
            .rejections
            .iter()
            .find(|rejection| rejection.scope == "externalPath")
            .expect("an external path must be rejected on its own");
        assert_eq!(rejection.rejected_path, "/var/other/data-abc-0.parquet");
        assert!(matches!(rendered.drill_in, DrillIn::Rejected { .. }));
        assert!(
            walk.data_files.is_empty(),
            "a rejected entry must not mint a file reference"
        );
    }

    #[tokio::test]
    async fn a_plain_entry_mints_a_reference_under_its_own_bucket() {
        let entry = fixture_entry(|file| {
            file.file_name = "data-abc-0.parquet".to_string();
        })
        .await;
        let mut walk = ValidatedWalk::of(Path::new("/tmp/table"), false);
        let rendered = walk_entry(&mut walk, 0, &entry, "manifest-abc-0");

        assert_eq!(walk.status(), ContainmentStatus::Clean);
        let DrillIn::Available { file_reference } = &rendered.drill_in else {
            panic!("a plain Parquet entry should offer drill-in");
        };
        assert_eq!(
            walk.data_files[file_reference].path,
            Path::new("/tmp/table/bucket-0/data-abc-0.parquet"),
            "the bucket directory comes from the entry's bucket number, never from a name in the file"
        );
    }

    #[tokio::test]
    async fn a_partitioned_table_reports_drill_in_as_not_implemented() {
        let entry = fixture_entry(|file| {
            file.file_name = "data-abc-0.parquet".to_string();
        })
        .await;
        let mut walk = ValidatedWalk::of(Path::new("/tmp/table"), true);
        let rendered = walk_entry(&mut walk, 0, &entry, "manifest-abc-0");

        // The name is fine; the layout is what this slice cannot resolve. The
        // table still opens and queries, so this is a capability gap on one
        // axis, not a rejection.
        assert_eq!(walk.status(), ContainmentStatus::Clean);
        let DrillIn::NotImplemented { reason } = &rendered.drill_in else {
            panic!("a partitioned table must not mint a reference it cannot resolve");
        };
        assert!(reason.contains("not implemented in this slice"), "{reason}");
        assert!(walk.data_files.is_empty());
    }

    #[tokio::test]
    async fn a_traversal_in_a_data_file_name_is_rejected_before_any_join() {
        let entry = fixture_entry(|file| {
            file.file_name = "../../etc/passwd".to_string();
        })
        .await;
        let mut walk = ValidatedWalk::of(Path::new("/tmp/table"), false);
        walk_entry(&mut walk, 0, &entry, "manifest-abc-0");

        assert_eq!(walk.status(), ContainmentStatus::Rejected);
        assert!(walk.data_files.is_empty());
    }

    #[test]
    fn a_clean_walk_leaves_query_available() {
        let walk = ValidatedWalk::default();
        assert_eq!(walk.status(), ContainmentStatus::Clean);
        assert!(walk.query_block().is_none());
    }

    #[test]
    fn an_exceeded_bound_disables_query_without_a_rejection() {
        let walk = ValidatedWalk {
            bound_exceeded: Some("too large".to_string()),
            ..ValidatedWalk::default()
        };
        assert_eq!(walk.status(), ContainmentStatus::BoundExceeded);
        assert_eq!(walk.query_block().as_deref(), Some("too large"));
    }
}
