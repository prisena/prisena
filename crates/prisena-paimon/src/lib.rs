//! Revision-bound Apache Paimon table inspection.
//!
//! One Paimon table directory is one Inspection Target (ADR-0021). Opening it
//! binds the latest `main`-branch snapshot and decodes each artifact once for
//! one retained structural walk. That walk both enforces containment (ADR-0023)
//! and produces the structure evidence the routes render (ADR-0024), so
//! evidence cannot exist for a path the walk never validated. Still inside
//! Open, the exact pinned provider separately enumerates the live-read paths a
//! later Query may touch; no post-publication structure route repeats either
//! traversal.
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

mod current_revision;
mod preview;
mod quick_look;
mod remote;

pub use current_revision::{
    PaimonAccountItem, PaimonAccountItemLocationRequest, PaimonAccountPage, PaimonAccountPageKind,
    PaimonAccountPageParent, PaimonAccountPageRequest, PaimonAccountPageStatus,
    PaimonArtifactFamily, PaimonArtifactSurface, PaimonCapacityPhase, PaimonCausalLimit,
    PaimonCollectionCoverage, PaimonCollectionCoverageStatus, PaimonCurrentRevisionRoot,
    PaimonCurrentRevisionSections, PaimonCurrentTargetRevision, PaimonDeclarationAssociation,
    PaimonEvidenceOrigin, PaimonEvidenceOriginKind, PaimonEvidenceProvenance,
    PaimonGlobalIndexMetadata, PaimonIdentityMetadataStatus, PaimonMembershipOutcome,
    PaimonProviderInventoryOutcome, PaimonProviderReadability, PaimonRetainedBreakdown,
    PaimonRetainedTextValue, PaimonSectionSummary, PaimonStatisticsDisposition,
    PaimonStatisticsReason, PaimonTypedPartitionValue, PaimonTypedPartitionValues,
    PaimonTypedStatistic, PaimonTypedValueStatus, PhysicalArtifactCapability,
};
pub use preview::{PaimonPreviewRead, PaimonPreviewScope};
pub use remote::{
    PaimonOperatorProvenance, PaimonOperatorSource, PaimonOperatorSourceKind,
    PaimonParquetChildFile, PaimonParquetChildFileResolver,
    open_paimon_table_from_operator_with_capture, open_paimon_table_from_operator_with_policy,
    open_remote_paimon_table_with_capture, open_remote_paimon_table_with_policy,
};

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use chrono::{SecondsFormat, TimeZone, Utc};
use paimon::catalog::Identifier;
use paimon::io::FileIO;
use paimon::spec::{
    DataFileMeta, DataType, FileKind, IndexManifest, IndexManifestEntry, Manifest, ManifestEntry,
    ManifestFileMeta, ManifestList, Snapshot, TableSchema,
};
use paimon::table::{SchemaManager, SnapshotManager, Table};
use serde::Serialize;
use serde::de::DeserializeOwned;

use prisena_capture::{
    CaptureLimits, CaptureRuntime, OptionalCaptureSection, OptionalSectionScope,
    PaimonCaptureLimits, ResourceDelta, RetainedAudit,
};
use prisena_model::quick_look::{QuickLookAccount, QuickLookRequest};
use prisena_model::{
    CommandResult, DataTypeFamily, FileStamp, OpenBudgetPolicy, PaimonOpenBudget,
    PaimonResourceVector, file_stamp, fnv1a, make_scoped_id, truncate_chars,
};
use prisena_parquet::ParquetSubject;

/// Only `main` is reachable in this slice. The selector exists so branch and tag
/// support can be added without changing the Revision's shape (ADR-0028).
const BRANCH: &str = "main";

const MAX_PARTITION_HEX_BYTES: usize = 32;
const MAX_NATIVE_ENTRY_PREVIEW_BYTES: usize = 64;
const MAX_REJECTIONS: usize = 64;

/// A physical file the validated walk authorized reads of.
///
/// The reference is opaque and process-local, and only [`ValidatedWalk`] mints
/// one. Because no other code path can produce a reference, containment extends
/// to Parquet drill-in by construction rather than by discipline (ADR-0026).
#[derive(Clone)]
struct WalkedDataFile {
    path: PathBuf,
    file_name: String,
    capture: ParquetCapture,
}

#[derive(Clone)]
enum ParquetCapture {
    Available(ParquetSubject),
    External(DataFileFormat),
    Unavailable(String),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PaimonExternalDataFormat {
    Orc,
    Avro,
}

#[derive(Clone, Debug)]
pub struct PaimonExternalDataFile {
    pub path: PathBuf,
    pub format: PaimonExternalDataFormat,
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct FileIdentity {
    bucket: i32,
    partition: Vec<u8>,
    level: i32,
    file_name: String,
    extra_files: Vec<String>,
    embedded_index: Option<Vec<u8>>,
    external_path: Option<String>,
}

#[derive(Clone, Debug)]
struct ManifestOccurrence {
    manifest: usize,
    entry: usize,
    kind: &'static str,
    role: ManifestRole,
    identity: Option<FileIdentity>,
    path: Option<PathBuf>,
    file_name: String,
    format: DataFileFormat,
    declared_bytes: u64,
}

#[derive(Default)]
enum ProviderInventoryStatus {
    #[default]
    NotAttempted,
    Agrees {
        provider_identities: usize,
    },
    Disagrees {
        provider_only: BTreeSet<FileIdentity>,
        manifest_only: BTreeSet<FileIdentity>,
    },
    Unavailable {
        reason: String,
    },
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

    fn label(self) -> &'static str {
        match self {
            Self::Parquet => "parquet",
            Self::Orc => "orc",
            Self::Avro => "avro",
            Self::Unknown => "unknown",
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
pub struct ContainmentRejection {
    scope: &'static str,
    origin: String,
    rejected_path: String,
    reason: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContainmentReport {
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
pub enum QueryAvailability {
    Enabled,
    #[serde(rename_all = "camelCase")]
    Disabled {
        reason: String,
    },
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaimonField {
    id: i32,
    name: String,
    data_type: String,
    type_family: DataTypeFamily,
    nullable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    primary_key: bool,
    partition_key: bool,
}

/// The Data Type family of a Paimon field, from the typed `DataType` the
/// schema decoded rather than from the `data_type` label printed from it
/// (ADR-0098).
///
/// Matched without a wildcard so a type the dependency adds is a compile
/// error here rather than a field that silently lands in `Other`.
fn type_family_of(data_type: &DataType) -> DataTypeFamily {
    match data_type {
        DataType::Boolean(_) => DataTypeFamily::Boolean,
        DataType::TinyInt(_)
        | DataType::SmallInt(_)
        | DataType::Int(_)
        | DataType::BigInt(_)
        | DataType::Decimal(_)
        | DataType::Double(_)
        | DataType::Float(_) => DataTypeFamily::Number,
        DataType::Binary(_) | DataType::VarBinary(_) | DataType::Blob(_) => DataTypeFamily::Binary,
        DataType::Char(_) | DataType::VarChar(_) => DataTypeFamily::Text,
        DataType::Date(_)
        | DataType::LocalZonedTimestamp(_)
        | DataType::Time(_)
        | DataType::Timestamp(_) => DataTypeFamily::Temporal,
        // A Variant carries typed values with their own metadata, so it sits
        // with the containers rather than with the byte strings it is stored as.
        DataType::Array(_)
        | DataType::Map(_)
        | DataType::Multiset(_)
        | DataType::Row(_)
        | DataType::Vector(_)
        | DataType::Variant(_) => DataTypeFamily::Nested,
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaimonOption {
    key: String,
    value: String,
}

/// Evidence provenance differs by field and must be labelled: snapshot and
/// schema JSON is the file's own text, while every manifest-derived number is
/// decoder output at the crate's pinned version (ADR-0024).
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaimonOverview {
    pub session_id: String,
    pub source_name: String,
    pub source_path: String,
    pub source_revision: String,
    file_size: u64,
    modified_at: String,
    pub branch: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snapshot_id: Option<i64>,
    pub schema_id: i64,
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
pub struct PaimonManifest {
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
pub enum EntryAvailability {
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
pub enum DrillIn {
    #[serde(rename_all = "camelCase")]
    Available { file_reference: String },
    #[serde(rename_all = "camelCase")]
    Unavailable {
        file_reference: String,
        reason: String,
    },
    #[serde(rename_all = "camelCase")]
    NotImplemented { reason: String },
    #[serde(rename_all = "camelCase")]
    Rejected { reason: String },
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaimonManifestEntry {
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
    retained_value_reference: String,
    native_entry_bytes: usize,
    native_entry_preview_hex: String,
    native_entry_preview_truncated: bool,
    drill_in: DrillIn,
}

#[derive(Clone)]
struct RetainedValue {
    kind: &'static str,
    bytes: Arc<[u8]>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaimonRetainedValueWindow {
    reference: String,
    kind: &'static str,
    offset: usize,
    limit: usize,
    total: usize,
    bytes_base64: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaimonManifestPage {
    status: &'static str,
    offset: usize,
    limit: usize,
    total: usize,
    items: Vec<PaimonManifest>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaimonManifestEntryPage {
    status: &'static str,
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
    is_manifest_artifact: bool,
    declaring_list: String,
    source_list_ordinal: usize,
    manifest_file_meta: Option<ManifestFileMeta>,
    entries: Vec<PaimonManifestEntry>,
    /// Complete decoder-native entries retained for bounded later projections.
    /// No structure route reopens the manifest artifact.
    native_entries: Arc<[ManifestEntry]>,
}

#[derive(Debug)]
struct WalkedIndexManifest {
    file_name: String,
    observed_file_size: u64,
    entries: Vec<IndexManifestEntry>,
    availability: EntryAvailability,
}

/// The single traversal of the pinned snapshot's closed manifest set.
#[derive(Default)]
struct ValidatedWalk {
    reference_arena: String,
    table_dir: PathBuf,
    /// A partitioned table's data files live one level deeper, under escaped
    /// `key=value` segments this slice does not compute, so their layout is not
    /// resolvable here even though the table opens, walks, and queries.
    partitioned: bool,
    manifests: Vec<WalkedManifest>,
    index_manifest: Option<WalkedIndexManifest>,
    by_reference: BTreeMap<String, usize>,
    data_files: BTreeMap<String, WalkedDataFile>,
    occurrences: Vec<ManifestOccurrence>,
    active_identities: BTreeSet<FileIdentity>,
    active_occurrences: BTreeMap<FileIdentity, usize>,
    active_path_conflicts: BTreeSet<FileIdentity>,
    intrinsic_identity_conflicts: BTreeSet<FileIdentity>,
    witnesses: BTreeMap<PathBuf, FileStamp>,
    artifact_manifest_indices: BTreeMap<PathBuf, BTreeSet<usize>>,
    child_witnesses: BTreeMap<PathBuf, FileStamp>,
    /// Every local path the pinned provider may read for this snapshot. This
    /// includes primary data files, their sidecars, referenced schemas, and
    /// active index/deletion-vector files. Structure routes never consult it;
    /// live Query validates it before and after execution.
    provider_witnesses: BTreeMap<PathBuf, FileStamp>,
    /// Paths named by the Index Manifest are collected while decoding and
    /// witnessed only after the exact pinned provider has produced its plan.
    provider_path_candidates: BTreeSet<PathBuf>,
    provider_data_paths: BTreeMap<FileIdentity, PathBuf>,
    provider_dv_associations: BTreeMap<(String, i64, i64, Option<i64>), FileIdentity>,
    provider_dv_conflicts: BTreeSet<(String, i64, i64, Option<i64>)>,
    retained_values: BTreeMap<String, RetainedValue>,
    rejections: Vec<ContainmentRejection>,
    truncated_rejections: bool,
    validated_entries: usize,
    validated_bytes: u64,
    bound_exceeded: Option<String>,
    declared_data_bytes: u64,
    data_file_count: usize,
    child_capture_failure: Option<String>,
    provider_capture_failure: Option<String>,
    provider_inventory_status: ProviderInventoryStatus,
    artifact_capture_failure: Option<String>,
    merge_conflict: Option<String>,
    provider_inventory_source_read_bytes: u64,
}

impl ValidatedWalk {
    fn of(table_dir: &Path, partitioned: bool) -> Self {
        Self {
            reference_arena: make_scoped_id("arena", 0),
            table_dir: table_dir.to_path_buf(),
            partitioned,
            ..Self::default()
        }
    }

    /// Mint the reference for the manifest that [`Self::push_manifest`] will
    /// store next, so a summary can carry its own reference.
    fn next_manifest_reference(&self) -> String {
        self.mint_reference("manifest-occurrence", self.manifests.len())
    }

    fn mint_reference(&self, namespace: &str, ordinal: usize) -> String {
        format!("paimon-{namespace}-{}-{ordinal:x}", self.reference_arena)
    }

    fn push_manifest(
        &mut self,
        summary: PaimonManifest,
        entries: Vec<PaimonManifestEntry>,
        native_entries: impl Into<Arc<[ManifestEntry]>>,
    ) -> usize {
        let index = self.manifests.len();
        self.by_reference.insert(summary.reference.clone(), index);
        self.manifests.push(WalkedManifest {
            summary,
            is_manifest_artifact: true,
            declaring_list: String::new(),
            source_list_ordinal: 0,
            manifest_file_meta: None,
            entries,
            native_entries: native_entries.into(),
        });
        index
    }

    fn push_manifest_list_terminal(&mut self, summary: PaimonManifest) -> usize {
        let index = self.manifests.len();
        self.by_reference.insert(summary.reference.clone(), index);
        self.manifests.push(WalkedManifest {
            summary,
            is_manifest_artifact: false,
            declaring_list: String::new(),
            source_list_ordinal: 0,
            manifest_file_meta: None,
            entries: Vec::new(),
            native_entries: Arc::from([]),
        });
        index
    }

    fn set_manifest_occurrence_evidence(
        &mut self,
        index: usize,
        declaring_list: &str,
        source_list_ordinal: usize,
        meta: &ManifestFileMeta,
    ) {
        if let Some(manifest) = self.manifests.get_mut(index) {
            manifest.declaring_list = declaring_list.to_owned();
            manifest.source_list_ordinal = source_list_ordinal;
            manifest.manifest_file_meta = Some(meta.clone());
        }
    }

    fn link_artifact_to_manifest(&mut self, path: &Path, manifest: usize) {
        self.artifact_manifest_indices
            .entry(path.to_path_buf())
            .or_default()
            .insert(manifest);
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
        self.bound_exceeded
            .clone()
            .or_else(|| self.artifact_capture_failure.clone())
            .or_else(|| self.merge_conflict.clone())
            .or_else(|| self.provider_capture_failure.clone())
            .or_else(|| self.child_capture_failure.clone())
    }

    fn can_capture_provider_inventory(&self) -> bool {
        self.rejections.is_empty()
            && self.bound_exceeded.is_none()
            && self.artifact_capture_failure.is_none()
            && self.merge_conflict.is_none()
    }
}

/// One opened Paimon table, bound to one snapshot for the Session's lifetime.
pub struct PaimonSession {
    table_dir: PathBuf,
    snapshot_id: Option<i64>,
    overview: PaimonOverview,
    current_revision: current_revision::CurrentRevisionArena,
    walk: ValidatedWalk,
    /// `Some` only when a snapshot exists and the walk found nothing to reject.
    /// A table that failed containment never gets a pinned handle at all.
    pinned: Option<Table>,
    operator_descriptor: Option<remote::OperatorPaimonDescriptor>,
    query_block: Option<String>,
    retained_bytes: u64,
    metadata_source_read_bytes: u64,
    retained_value_window_bytes: usize,
    all_live_reads_invalid: AtomicBool,
    query_live_reads_invalid: AtomicBool,
}

/// One fallible, zero-source-I/O publication audit measured from the retained
/// Session owners. It deliberately does not reuse the construction-time byte
/// or resource caches so a caller can compare independent admission and seal
/// observations before publication.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PaimonSessionRetainedAudit {
    pub retained_bytes: u64,
    pub witnessed_subjects: u64,
    pub provider_paths: u64,
    pub opaque_handles: u64,
    pub paimon_resources: PaimonResourceVector,
    pub current_revision_breakdown: PaimonRetainedBreakdown,
}

impl PaimonSession {
    pub fn overview(&self) -> &PaimonOverview {
        &self.overview
    }

    /// Fixed-size, zero-source-I/O projection of this Session's immutable
    /// Current Revision Account.
    pub fn current_revision_root(&self) -> PaimonCurrentRevisionRoot {
        self.current_revision.root_projection()
    }

    /// One bounded page from this Session's immutable Current Revision arena.
    pub fn current_account_page(
        &self,
        request: PaimonAccountPageRequest,
    ) -> CommandResult<PaimonAccountPage> {
        self.current_revision.page(request)
    }

    /// The one bounded page of this Session's immutable Current Revision arena
    /// that holds one exact reference (Phase 13).
    ///
    /// A caller that holds a lineage member's reference but not its ordinal
    /// asked one page command per window before this existed. The answer is
    /// the page [`Self::current_account_page`] returns at the aligned offset,
    /// with the same zero source I/O.
    pub fn locate_current_account_item(
        &self,
        request: PaimonAccountItemLocationRequest,
    ) -> CommandResult<PaimonAccountPage> {
        self.current_revision.locate_item(request)
    }

    /// One bounded Quick Look Account for one node of this table (ADR-0087).
    ///
    /// Zero source I/O, like every other reading of the arena: the picture
    /// crosses partitions, bucket coordinates and data-file identities the
    /// walk already retained, so it stays answerable after the table has been
    /// committed to.
    pub fn quick_look_account(
        &self,
        request: &QuickLookRequest,
    ) -> CommandResult<QuickLookAccount> {
        quick_look::quick_look_account(&self.current_revision, request)
    }

    /// Independently remeasured Paimon-namespaced resources owned by the
    /// immutable Current Revision arena. Core composes remote-closure axes.
    pub fn retained_resource_vector(&self) -> PaimonResourceVector {
        self.current_revision.resource_vector()
    }

    pub fn current_revision_retained_breakdown(&self) -> PaimonRetainedBreakdown {
        self.current_revision.retained_breakdown()
    }

    /// Rewalks the immutable Current Revision arena and the complete retained
    /// Paimon Session. This is the publication/seal interface; the infallible
    /// accessors above remain presentation diagnostics only.
    pub fn remeasure_retained_audit(&self) -> CommandResult<PaimonSessionRetainedAudit> {
        let paimon_resources = self.current_revision.remeasure_resource_vector()?;
        let current_revision_breakdown = self.current_revision.remeasure_retained_breakdown()?;
        if paimon_resources.current_revision_retained_bytes
            != current_revision_breakdown.current_revision_incremental_bytes
        {
            return Err(format!(
                "Current Revision resource and retained-byte remeasurements disagree: vector {}, breakdown {}",
                paimon_resources.current_revision_retained_bytes,
                current_revision_breakdown.current_revision_incremental_bytes
            ));
        }
        let retained_bytes =
            measure_paimon_retained_bytes(&self.overview, &self.walk, &self.current_revision)?;
        Ok(PaimonSessionRetainedAudit {
            retained_bytes,
            witnessed_subjects: self.witnessed_subjects(),
            provider_paths: self.provider_paths(),
            opaque_handles: self.opaque_handles(),
            paimon_resources,
            current_revision_breakdown,
        })
    }

    /// Resolves only a Session-owned opaque Artifact Reference to its retained
    /// capability family. It performs no source I/O and exposes no locator.
    pub fn artifact_capability_family(
        &self,
        artifact_reference: &str,
    ) -> CommandResult<PaimonArtifactFamily> {
        self.current_revision.artifact_family(artifact_reference)
    }

    pub fn table_dir(&self) -> &Path {
        &self.table_dir
    }

    /// Whether this Session was opened through a caller-owned Operator.
    pub fn is_operator_backed(&self) -> bool {
        self.operator_descriptor.is_some()
    }

    pub fn operator_source_kind(&self) -> Option<PaimonOperatorSourceKind> {
        self.operator_descriptor
            .as_ref()
            .map(|descriptor| descriptor.source_kind)
    }

    /// Compatibility predicate for the existing contained-remote wrappers.
    /// A brokered-local Operator Session deliberately returns `false`.
    pub fn is_remote(&self) -> bool {
        self.operator_source_kind() == Some(PaimonOperatorSourceKind::ContainedRemote)
    }

    /// Resolve an opaque File Reference to the relative path already admitted
    /// by this Operator-backed Session. The path is an Operator key, not local
    /// filesystem authority.
    pub fn operator_file_path(&self, file_reference: &str) -> CommandResult<String> {
        if self.operator_descriptor.is_none() {
            return Err("This Paimon Session is not Operator-backed".to_owned());
        }
        let walked = self.walk.data_files.get(file_reference).ok_or_else(|| {
            "That file reference was not produced by this session's validated walk".to_string()
        })?;
        let path = walked.path.to_str().ok_or_else(|| {
            "The retained Operator-backed Paimon path is not valid UTF-8".to_owned()
        })?;
        remote::validate_relative_path(path)?;
        Ok(path.to_owned())
    }

    pub fn remote_file_path(&self, file_reference: &str) -> CommandResult<String> {
        if !self.is_remote() {
            return Err("This Paimon Session is not remote".to_owned());
        }
        self.operator_file_path(file_reference)
    }

    /// Rebuild the exact selected table over a fresh Operator supplied by the
    /// same external authority that opened this Session.
    pub async fn queryable_with_operator(
        &self,
        operator: opendal::Operator,
    ) -> CommandResult<Table> {
        let descriptor = self
            .operator_descriptor
            .as_ref()
            .ok_or_else(|| "This Paimon Session is not Operator-backed".to_owned())?;
        if let Some(reason) = &self.query_block {
            return Err(reason.clone());
        }
        if self.all_live_reads_invalid.load(Ordering::Acquire)
            || self.query_live_reads_invalid.load(Ordering::Acquire)
        {
            return Err(query_live_read_invalid_message());
        }
        if self.snapshot_id != Some(descriptor.snapshot_id)
            || self.overview.snapshot_id != Some(descriptor.snapshot_id)
        {
            return Err(
                "The Operator-backed Paimon Query descriptor disagrees with the Session's exact selected snapshot"
                    .to_owned(),
            );
        }
        let schema_json = self.current_revision.selected_schema_json()?;
        let schema = serde_json::from_slice::<TableSchema>(schema_json).map_err(|error| {
            format!("Could not decode retained selected Paimon Schema JSON for Query: {error}")
        })?;
        if schema.id() != self.overview.schema_id {
            return Err(format!(
                "Retained selected Paimon Schema JSON declares schema ID {}, but this Session is bound to schema ID {}",
                schema.id(),
                self.overview.schema_id
            ));
        }
        remote::queryable_with_operator(descriptor, &schema, operator).await
    }

    pub async fn remote_queryable_with_operator(
        &self,
        operator: opendal::Operator,
    ) -> CommandResult<Table> {
        if !self.is_remote() {
            return Err("This Paimon Session is not remote".to_owned());
        }
        self.queryable_with_operator(operator).await
    }

    pub fn retained_bytes(&self) -> u64 {
        self.retained_bytes
    }

    pub fn metadata_source_read_bytes(&self) -> u64 {
        self.metadata_source_read_bytes
    }

    pub fn witnessed_subjects(&self) -> u64 {
        let unique = self
            .walk
            .witnesses
            .keys()
            .chain(self.walk.child_witnesses.keys())
            .chain(self.walk.provider_witnesses.keys())
            .collect::<BTreeSet<_>>();
        u64::try_from(unique.len()).unwrap_or(u64::MAX)
    }

    pub fn provider_paths(&self) -> u64 {
        u64::try_from(self.walk.provider_witnesses.len()).unwrap_or(u64::MAX)
    }

    pub fn opaque_handles(&self) -> u64 {
        u64::from(self.pinned.is_some() || self.operator_descriptor.is_some())
    }

    pub fn retained_value_window(
        &self,
        reference: &str,
        offset: usize,
        requested_limit: usize,
    ) -> CommandResult<PaimonRetainedValueWindow> {
        if let Some(window) = self.current_revision.retained_value_window(
            reference,
            offset,
            requested_limit,
            self.retained_value_window_bytes,
        ) {
            return Ok(window);
        }
        Err("That Retained Value Reference was not produced by this Paimon Session".to_string())
    }

    /// Live Query admission checks that the bound snapshot still exists.
    /// Structure and Retained Value routes never call this: their immutable
    /// Open-time arena remains available after expiration. A newer committed
    /// snapshot also does not invalidate this Session (ADR-0028/ADR-0050).
    pub fn ensure_snapshot_present(&self) -> CommandResult<()> {
        if self.operator_descriptor.is_some() {
            return Err(
                "Operator-backed Paimon live validation must be performed by its external source authority"
                    .to_owned(),
            );
        }
        if self.all_live_reads_invalid.load(Ordering::Acquire) {
            return Err(snapshot_live_read_invalid_message(self.snapshot_id));
        }
        let Some(snapshot_id) = self.snapshot_id else {
            return Ok(());
        };
        let path = self
            .table_dir
            .join("snapshot")
            .join(format!("snapshot-{snapshot_id}"));
        let observed = match path.metadata() {
            Ok(metadata) if metadata.is_file() => file_stamp(&metadata)?,
            Ok(_) => {
                self.invalidate_all_live_reads();
                return Err(snapshot_live_read_invalid_message(Some(snapshot_id)));
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                self.invalidate_all_live_reads();
                return Err(snapshot_live_read_invalid_message(Some(snapshot_id)));
            }
            Err(error) => {
                return Err(format!(
                    "Snapshot {snapshot_id} could not be checked for this live read: {error}"
                ));
            }
        };
        if self.walk.witnesses.get(&path) == Some(&observed) {
            Ok(())
        } else {
            self.invalidate_all_live_reads();
            Err(snapshot_live_read_invalid_message(Some(snapshot_id)))
        }
    }

    /// Best-effort live-read pre/post witness validation. Structure routes do
    /// not call this; only operations that will touch source bytes do.
    pub fn ensure_live_sources_unchanged(&self) -> CommandResult<()> {
        if self.operator_descriptor.is_some() {
            return Err(
                "Operator-backed Paimon live validation must be performed by its external source authority"
                    .to_owned(),
            );
        }
        if self.all_live_reads_invalid.load(Ordering::Acquire) {
            return Err(snapshot_live_read_invalid_message(self.snapshot_id));
        }
        if self.query_live_reads_invalid.load(Ordering::Acquire) {
            return Err(query_live_read_invalid_message());
        }
        for (path, expected) in self
            .walk
            .witnesses
            .iter()
            .chain(self.walk.child_witnesses.iter())
            .chain(self.walk.provider_witnesses.iter())
        {
            let metadata = match path.metadata() {
                Ok(metadata) if metadata.is_file() => metadata,
                Ok(_) => {
                    self.invalidate_query_for_path(path);
                    return Err(query_live_read_invalid_message());
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    self.invalidate_query_for_path(path);
                    return Err(query_live_read_invalid_message());
                }
                Err(error) => {
                    return Err(format!(
                        "A source required for this Paimon live read could not be checked (`{}`): {error}",
                        path.display()
                    ));
                }
            };
            let observed = file_stamp(&metadata)?;
            if &observed != expected {
                self.invalidate_query_for_path(path);
                return Err(query_live_read_invalid_message());
            }
        }
        Ok(())
    }

    /// Validate one child Live Source Read without touching retained structure.
    /// Confirmed child drift also closes whole-table Query for this Session.
    pub fn ensure_child_live(&self, file_reference: &str) -> CommandResult<()> {
        if self.operator_descriptor.is_some() {
            return Err(
                "Operator-backed Paimon child validation must be performed by its external source authority"
                    .to_owned(),
            );
        }
        self.ensure_snapshot_present()?;
        let walked = self.walk.data_files.get(file_reference).ok_or_else(|| {
            "That file reference was not produced by this session's validated walk".to_string()
        })?;
        let subject = match &walked.capture {
            ParquetCapture::Available(subject) => subject,
            ParquetCapture::External(_) => {
                let expected = self.walk.child_witnesses.get(&walked.path).ok_or_else(|| {
                    "The external data file has no retained path witness".to_owned()
                })?;
                let observed =
                    file_stamp(&walked.path.metadata().map_err(|error| error.to_string())?)?;
                if &observed != expected {
                    self.query_live_reads_invalid.store(true, Ordering::Release);
                    return Err(query_live_read_invalid_message());
                }
                return Ok(());
            }
            ParquetCapture::Unavailable(reason) => {
                return Err(format!(
                    "Data file `{}` has terminal unavailable structure from Open: {reason}",
                    walked.file_name
                ));
            }
        };
        if let Err(error) = prisena_parquet::ensure_unchanged(subject) {
            self.query_live_reads_invalid.store(true, Ordering::Release);
            return Err(error);
        }
        Ok(())
    }

    pub fn invalidate_child_live(&self, file_reference: &str) -> CommandResult<()> {
        let walked = self.walk.data_files.get(file_reference).ok_or_else(|| {
            "That file reference was not produced by this session's validated walk".to_string()
        })?;
        if let ParquetCapture::Available(subject) = &walked.capture {
            subject.invalidate_live_reads();
        }
        self.query_live_reads_invalid.store(true, Ordering::Release);
        Ok(())
    }

    fn invalidate_query_for_path(&self, path: &Path) {
        self.query_live_reads_invalid.store(true, Ordering::Release);
        for file in self.walk.data_files.values() {
            if file.path == path
                && let ParquetCapture::Available(subject) = &file.capture
            {
                subject.invalidate_live_reads();
            }
        }
    }

    fn invalidate_all_live_reads(&self) {
        self.all_live_reads_invalid.store(true, Ordering::Release);
        self.query_live_reads_invalid.store(true, Ordering::Release);
        for file in self.walk.data_files.values() {
            if let ParquetCapture::Available(subject) = &file.capture {
                subject.invalidate_live_reads();
            }
        }
    }

    pub fn invalidate_operator_live_reads(&self) {
        if self.operator_descriptor.is_some() {
            self.invalidate_all_live_reads();
        }
    }

    pub fn invalidate_remote_live_reads(&self) {
        if self.is_remote() {
            self.invalidate_operator_live_reads();
        }
    }

    /// The pinned table, or the reason query is unavailable.
    pub fn queryable(&self) -> Result<&Table, String> {
        if let Some(reason) = &self.query_block {
            return Err(reason.clone());
        }
        if self.all_live_reads_invalid.load(Ordering::Acquire) {
            return Err(snapshot_live_read_invalid_message(self.snapshot_id));
        }
        if self.query_live_reads_invalid.load(Ordering::Acquire) {
            return Err(query_live_read_invalid_message());
        }
        if self.operator_descriptor.is_some() {
            return Err(
                "Operator-backed Paimon Query requires a fresh Operator from its external source authority"
                    .to_owned(),
            );
        }
        self.pinned.as_ref().ok_or_else(|| {
            "This table has no snapshot yet, so there is nothing to query.".to_string()
        })
    }

    pub fn manifests_page(&self, offset: usize, limit: usize) -> PaimonManifestPage {
        self.current_revision.legacy_manifests_page(offset, limit)
    }

    pub fn manifest_entries_page(
        &self,
        manifest: &str,
        offset: usize,
        limit: usize,
    ) -> CommandResult<PaimonManifestEntryPage> {
        self.current_revision
            .legacy_manifest_entries_page(manifest, offset, limit)
    }

    /// Resolve an opaque File Reference to a Parquet subject.
    ///
    /// A reference the walk did not mint is rejected here; that rejection is
    /// what makes containment on the drill-in path structural.
    pub fn parquet_subject(&self, file_reference: &str) -> CommandResult<ParquetSubject> {
        let walked = self.walk.data_files.get(file_reference).ok_or_else(|| {
            "That file reference was not produced by this session's validated walk".to_string()
        })?;

        match &walked.capture {
            ParquetCapture::Available(subject) => Ok(subject.clone()),
            ParquetCapture::External(_) => {
                Err(format!("Data file `{}` is not Parquet", walked.file_name))
            }
            ParquetCapture::Unavailable(reason) => Err(format!(
                "Data file `{}` has terminal unavailable structure from Open: {reason}",
                walked.file_name
            )),
        }
    }

    pub fn external_data_file(
        &self,
        file_reference: &str,
    ) -> CommandResult<PaimonExternalDataFile> {
        let walked = self.walk.data_files.get(file_reference).ok_or_else(|| {
            "That file reference was not produced by this session's validated walk".to_string()
        })?;
        let format = match walked.capture {
            ParquetCapture::External(DataFileFormat::Orc) => PaimonExternalDataFormat::Orc,
            ParquetCapture::External(DataFileFormat::Avro) => PaimonExternalDataFormat::Avro,
            ParquetCapture::External(_) => {
                return Err("That external data-file format is not inspectable".to_owned());
            }
            ParquetCapture::Available(_) => return Err("That data file is Parquet".to_owned()),
            ParquetCapture::Unavailable(ref reason) => return Err(reason.clone()),
        };
        Ok(PaimonExternalDataFile {
            path: walked.path.clone(),
            format,
        })
    }

    pub fn external_data_files(&self) -> Vec<(String, PaimonExternalDataFile)> {
        self.walk
            .data_files
            .iter()
            .filter_map(|(reference, walked)| {
                let format = match walked.capture {
                    ParquetCapture::External(DataFileFormat::Orc) => PaimonExternalDataFormat::Orc,
                    ParquetCapture::External(DataFileFormat::Avro) => {
                        PaimonExternalDataFormat::Avro
                    }
                    _ => return None,
                };
                Some((
                    reference.clone(),
                    PaimonExternalDataFile {
                        path: walked.path.clone(),
                        format,
                    },
                ))
            })
            .collect()
    }
}

/// Probe, open, walk, and pin one table directory.
pub async fn open_paimon_table(
    table_dir: PathBuf,
    session_number: u64,
) -> CommandResult<PaimonSession> {
    let policy = OpenBudgetPolicy::default();
    open_paimon_table_with_policy(table_dir, session_number, &policy).await
}

/// Probe, select one snapshot, capture its complete format-native structure,
/// and retain every active Parquet child under one frozen Open policy.
pub async fn open_paimon_table_with_policy(
    table_dir: PathBuf,
    session_number: u64,
    policy: &OpenBudgetPolicy,
) -> CommandResult<PaimonSession> {
    let runtime = standalone_capture_runtime(policy)?;
    let session =
        open_paimon_table_with_optional_capture(table_dir, session_number, policy, &runtime)
            .await?;
    finish_standalone_capture(&runtime, &session)?;
    Ok(session)
}

/// Production Open path. The Current Revision optional representation is
/// reserved before its arena is allocated and committed only after an
/// independent final remeasurement.
pub async fn open_paimon_table_with_capture(
    table_dir: PathBuf,
    session_number: u64,
    policy: &OpenBudgetPolicy,
    runtime: &CaptureRuntime,
) -> CommandResult<PaimonSession> {
    open_paimon_table_with_optional_capture(table_dir, session_number, policy, runtime).await
}

async fn open_paimon_table_with_optional_capture(
    table_dir: PathBuf,
    session_number: u64,
    policy: &OpenBudgetPolicy,
    runtime: &CaptureRuntime,
) -> CommandResult<PaimonSession> {
    policy.validate()?;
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
    // This call is the explicit selection point. A later concurrent commit is
    // ignored. Snapshot selection requires no Schema projection, so a schema
    // evolution racing Open cannot mix `latest schema` with an older selected
    // snapshot. The exact selected snapshot and its exact schema are then read
    // from their named root files below.
    let selected_snapshot = SnapshotManager::new(file_io.clone(), location.clone())
        .get_latest_snapshot()
        .await
        .map_err(|error| format!("Could not read this table's latest snapshot: {error}"))?;

    let (snapshot, snapshot_json, snapshot_stamp, snapshot_json_bytes) = match selected_snapshot
        .as_ref()
    {
        Some(selected) => {
            let path = snapshot_path(&table_dir, selected.id());
            let (decoded, raw, stamp, bytes) = read_json_root::<Snapshot>(
                &path,
                policy.paimon.snapshot_json_bytes,
                "selected snapshot",
            )?;
            if decoded.id() != selected.id() || &decoded != selected {
                return Err(format!(
                    "Selected snapshot {} changed or decoded differently while Open was binding it",
                    selected.id()
                ));
            }
            (Some(decoded), Some(raw), Some((path, stamp)), bytes)
        }
        None => (None, None, None, 0),
    };

    let latest_no_snapshot_schema = if snapshot.is_none() {
        Some(
            SchemaManager::new(file_io.clone(), location.clone())
                .latest()
                .await
                .map_err(|error| format!("Could not read this table's schema: {error}"))?
                .ok_or_else(|| {
                    "The selected directory has a schema directory but no readable schema file, so it is not a Paimon table"
                        .to_string()
                })?,
        )
    } else {
        None
    };
    let exact_schema_id = snapshot
        .as_ref()
        .map(Snapshot::schema_id)
        .or_else(|| latest_no_snapshot_schema.as_ref().map(|schema| schema.id()))
        .expect("a no-snapshot table selected its latest schema above");
    let exact_schema_path = schema_path(&table_dir, exact_schema_id);
    let (schema, schema_json, schema_stamp, schema_json_bytes) = read_json_root::<TableSchema>(
        &exact_schema_path,
        policy.paimon.schema_json_bytes,
        "bound schema",
    )?;
    if schema.id() != exact_schema_id {
        return Err(format!(
            "Schema file `schema-{exact_schema_id}` declares schema ID {}",
            schema.id()
        ));
    }
    if let Some(latest) = latest_no_snapshot_schema
        && schema != *latest
    {
        return Err(
            "The latest schema changed while the no-snapshot table was being bound".to_string(),
        );
    }

    let table = Table::new(
        file_io.clone(),
        Identifier::new("prisena", "data"),
        location,
        schema.clone(),
        None,
    );

    let mut warnings = vec![
        "Prototype mode reads live data through selected paths. Retained structure remains available after later source mutation; Preview, Page Detail, standalone refresh, and Query may fail until Open Latest Revision. A newer snapshot does not alter this Session's selected snapshot/schema pair."
            .to_string(),
    ];

    let mut walk = match snapshot.as_ref() {
        Some(snapshot) => {
            walk_snapshot(
                &file_io,
                &table_dir,
                snapshot,
                !schema.partition_keys().is_empty(),
                &policy.paimon,
            )
            .await?
        }
        None => ValidatedWalk::of(&table_dir, !schema.partition_keys().is_empty()),
    };
    let mut root_witnesses = BTreeMap::new();
    if let Some((path, stamp)) = snapshot_stamp {
        root_witnesses.insert(path.clone(), stamp);
        walk.witnesses.insert(path, stamp);
    }
    root_witnesses.insert(exact_schema_path.clone(), schema_stamp);
    walk.witnesses
        .insert(exact_schema_path.clone(), schema_stamp);

    intern_native_entries(&mut walk, &policy.paimon)?;
    finalize_active_membership(&mut walk, policy)?;
    // Snapshot and exact Schema are binding roots: drift rejects the whole
    // Open. Manifest artifacts are descendants: drift settles those artifacts
    // unavailable and disables Query without discarding stable peer evidence.
    validate_witnesses(&root_witnesses)?;
    downgrade_drifted_artifacts(&mut walk, &root_witnesses);

    // Temporarily pin an otherwise coherent closure even when one live child
    // was unavailable: the exact provider is needed to enumerate partitioned
    // paths, sidecars, old schemas, and deletion-vector/index inputs. The
    // staged handle is retained only if the final Query admission remains
    // clean; a rejected or incomplete containment closure never gets one.
    let mut staged_pinned = match (snapshot.as_ref(), walk.can_capture_provider_inventory()) {
        (Some(snapshot), true) => {
            let pinned = pin_snapshot(&table, snapshot.id()).await?;
            if pinned.travel_snapshot() != Some(snapshot)
                || !pinned_schema_matches(pinned.schema(), &schema)
            {
                return Err(format!(
                    "Pinned table did not resolve the exact snapshot/schema pair selected by Open: snapshot {}, schema {}",
                    snapshot.id(),
                    schema.id()
                ));
            }
            Some(pinned)
        }
        _ => None,
    };
    if let Some(pinned) = staged_pinned.as_ref() {
        capture_provider_inventory(&mut walk, pinned, policy).await?;
    }
    capture_active_files(&mut walk, policy)?;

    // Provider planning is itself part of Open and may race expiration or
    // replacement. Revalidate every binding root and downgrade only unstable
    // descendants before the one publication boundary.
    validate_witnesses(&root_witnesses)?;
    downgrade_drifted_artifacts(&mut walk, &root_witnesses);
    downgrade_drifted_children(&mut walk);
    downgrade_drifted_provider_paths(&mut walk);
    walk.provider_path_candidates.clear();

    let query_block = match snapshot.as_ref() {
        None => Some("This table has no snapshot yet, so there is nothing to query.".to_string()),
        Some(_) => walk.query_block(),
    };
    let pinned = if query_block.is_none() {
        staged_pinned.take()
    } else {
        None
    };

    if let Some(reason) = &walk.bound_exceeded {
        warnings.push(reason.clone());
    }
    let mut overview = build_overview(
        session_number,
        &table_dir,
        snapshot.as_ref(),
        &schema,
        &walk,
        snapshot_json,
        Some(schema_json),
        query_block.clone(),
        warnings,
    );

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
    let child_metadata_bytes = walk.data_files.values().try_fold(0_u64, |total, file| {
        let bytes = match &file.capture {
            ParquetCapture::Available(subject) => subject.metadata_source_read_bytes(),
            ParquetCapture::External(_) => 0,
            ParquetCapture::Unavailable(_) => 0,
        };
        total
            .checked_add(bytes)
            .ok_or_else(|| "Paimon child metadata source-read accounting overflowed".to_string())
    })?;
    let metadata_source_read_bytes = snapshot_json_bytes
        .checked_add(schema_json_bytes)
        .and_then(|bytes| bytes.checked_add(walk.validated_bytes))
        .and_then(|bytes| bytes.checked_add(walk.provider_inventory_source_read_bytes))
        .and_then(|bytes| bytes.checked_add(child_metadata_bytes))
        .ok_or_else(|| "Paimon metadata source-read accounting overflowed".to_string())?;

    Ok(PaimonSession {
        table_dir,
        snapshot_id: snapshot.as_ref().map(Snapshot::id),
        overview,
        current_revision,
        walk,
        pinned,
        operator_descriptor: None,
        query_block,
        retained_bytes,
        metadata_source_read_bytes,
        retained_value_window_bytes: usize::try_from(policy.paimon.retained_value_window_bytes)
            .map_err(|_| "Paimon retained-value window does not fit this platform".to_string())?,
        all_live_reads_invalid: AtomicBool::new(false),
        query_live_reads_invalid: AtomicBool::new(false),
    })
}

fn reserve_current_revision_candidate(
    runtime: &CaptureRuntime,
    policy: &OpenBudgetPolicy,
) -> CommandResult<OptionalCaptureSection> {
    let current = &policy.paimon.current_revision;
    let paimon = PaimonResourceVector {
        current_revision_retained_bytes: current.incremental_retained_bytes,
        data_file_identity_references: current.data_file_identity_references,
        partition_identities: current.partition_identities,
        bucket_coordinates: current.bucket_coordinates,
        index_entry_occurrences: current.index_entry_occurrences,
        deletion_vector_declarations: current.deletion_vector_declarations,
        artifact_references: current.artifact_references,
        ..PaimonResourceVector::default()
    };
    let working_headroom = policy
        .common
        .attempt_accounted_high_water_bytes
        .checked_sub(current.incremental_retained_bytes)
        .ok_or_else(|| "Current Revision working headroom underflowed".to_owned())?;
    // Required Paimon evidence is already resident when this optional
    // projection starts, but core cannot commit its exact base audit until the
    // arena has transferred the selected roots and sealed its final layout.
    // Reserving every non-Current byte in the joint attempt envelope as
    // working shadow prevents that ordering from under-reporting the true
    // base + candidate high-water. Commit releases the shadow; core then
    // retains the independently measured base bytes.
    let mut section = runtime
        .begin_optional_section(OptionalSectionScope::PaimonCurrentRevision)
        .map_err(|error| error.to_string())?;
    section
        .reserve(
            ResourceDelta::default()
                .retained_bytes(current.incremental_retained_bytes)
                .working_bytes(working_headroom)
                .paimon(paimon),
        )
        .map_err(|error| error.to_string())?;
    Ok(section)
}

fn commit_current_revision_candidate(
    reservation: OptionalCaptureSection,
    arena: &current_revision::CurrentRevisionArena,
) -> CommandResult<()> {
    let resources = arena.resource_vector();
    reservation
        .commit_within_reservation(
            RetainedAudit {
                retained_bytes: resources.current_revision_retained_bytes,
                witnessed_subjects: 0,
                provider_paths: 0,
                opaque_handles: 0,
            },
            resources,
        )
        .map_err(|error| error.to_string())?;
    Ok(())
}

fn standalone_capture_runtime(policy: &OpenBudgetPolicy) -> CommandResult<CaptureRuntime> {
    CaptureRuntime::new_with_paimon(
        policy.policy_version.clone(),
        CaptureLimits {
            retained_bytes: policy.common.session_retained_bytes,
            accounted_high_water_bytes: policy.common.attempt_accounted_high_water_bytes,
            metadata_source_read_bytes: policy.common.metadata_source_read_bytes,
            witnessed_subjects: policy.common.witnessed_subjects,
            provider_paths: policy.common.provider_paths,
            opaque_handles: policy.common.opaque_handles,
            deadline_millis: policy.common.deadline_millis,
            max_blocking_tasks: policy.common.max_blocking_tasks,
            max_open_subjects: policy.common.max_open_subjects,
        },
        PaimonCaptureLimits::from_open_policy(policy),
    )
    .map_err(|error| error.to_string())
}

fn finish_standalone_capture(
    runtime: &CaptureRuntime,
    session: &PaimonSession,
) -> CommandResult<()> {
    runtime
        .charge_metadata_source_read(session.metadata_source_read_bytes())
        .map_err(|error| error.to_string())?;
    let admission = session.remeasure_retained_audit()?;
    let resources = admission.paimon_resources;
    let current = PaimonResourceVector {
        current_revision_retained_bytes: resources.current_revision_retained_bytes,
        data_file_identity_references: resources.data_file_identity_references,
        partition_identities: resources.partition_identities,
        bucket_coordinates: resources.bucket_coordinates,
        index_entry_occurrences: resources.index_entry_occurrences,
        deletion_vector_declarations: resources.deletion_vector_declarations,
        artifact_references: resources.artifact_references,
        ..PaimonResourceVector::default()
    };
    let remaining = resources
        .checked_sub(current)
        .map_err(|axis| format!("Standalone Paimon resource subtraction failed for {axis:?}"))?;
    let audit = RetainedAudit {
        retained_bytes: admission.retained_bytes,
        witnessed_subjects: admission.witnessed_subjects,
        provider_paths: admission.provider_paths,
        opaque_handles: admission.opaque_handles,
    };
    let remaining_bytes = audit
        .retained_bytes
        .checked_sub(current.current_revision_retained_bytes)
        .ok_or_else(|| "Current Revision retained bytes exceed the Session audit".to_owned())?;
    runtime
        .reserve(
            ResourceDelta::default()
                .retained_bytes(remaining_bytes)
                .witnessed_subjects(audit.witnessed_subjects)
                .provider_paths(audit.provider_paths)
                .opaque_handles(audit.opaque_handles)
                .paimon(remaining),
        )
        .map_err(|error| error.to_string())?
        .commit()
        .map_err(|error| error.to_string())?;
    let final_measurement = session.remeasure_retained_audit()?;
    if final_measurement != admission {
        return Err(
            "Paimon retained evidence changed between admission reservation and final seal"
                .to_owned(),
        );
    }
    runtime
        .seal_with_paimon(
            RetainedAudit {
                retained_bytes: final_measurement.retained_bytes,
                witnessed_subjects: final_measurement.witnessed_subjects,
                provider_paths: final_measurement.provider_paths,
                opaque_handles: final_measurement.opaque_handles,
            },
            final_measurement.paimon_resources,
        )
        .map_err(|error| error.to_string())?;
    Ok(())
}

fn snapshot_live_read_invalid_message(snapshot_id: Option<i64>) -> String {
    match snapshot_id {
        Some(snapshot_id) => format!(
            "Snapshot {snapshot_id} changed or expired after this Session opened. Retained structure remains available; use Open Latest Revision to bind the current snapshot."
        ),
        None => "This table has no bound snapshot for a live read.".to_string(),
    }
}

fn query_live_read_invalid_message() -> String {
    "A source required by the pinned Paimon provider changed after Open or disappeared. Retained structure remains available; use Open Latest Revision before querying again."
        .to_string()
}

fn pinned_schema_matches(observed: &TableSchema, selected: &TableSchema) -> bool {
    let Ok(mut observed) = serde_json::to_value(observed) else {
        return false;
    };
    let Ok(selected) = serde_json::to_value(selected) else {
        return false;
    };
    // `copy_with_time_travel` materializes the selector as one dynamic schema
    // option even when the selected schema ID already matches. Remove only
    // that selector before comparing every value from the exact schema file.
    if let Some(options) = observed
        .get_mut("options")
        .and_then(serde_json::Value::as_object_mut)
    {
        options.remove("scan.snapshot-id");
    }
    observed == selected
}

/// Whether a directory looks like a Paimon table, for Workspace discovery.
///
/// Discovery only needs the yes-or-no answer, and must stay cheap enough to run
/// once per directory in a listing, so it reuses the same probe the open path
/// runs rather than a second rule that could drift from it.
pub fn is_paimon_table_directory(directory: &Path) -> bool {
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

fn read_json_root<T: DeserializeOwned>(
    path: &Path,
    limit: u64,
    label: &str,
) -> CommandResult<(T, String, FileStamp, u64)> {
    let before_metadata = path
        .metadata()
        .map_err(|error| format!("Could not inspect {label} `{}`: {error}", path.display()))?;
    if !before_metadata.is_file() {
        return Err(format!(
            "{label} `{}` is not a regular file",
            path.display()
        ));
    }
    let before = file_stamp(&before_metadata)?;
    if before.bytes > limit {
        return Err(format!(
            "Open budget exceeded for {label} bytes: attempted {}, limit {limit}",
            before.bytes
        ));
    }
    let bytes = std::fs::read(path)
        .map_err(|error| format!("Could not read {label} `{}`: {error}", path.display()))?;
    let after =
        file_stamp(&path.metadata().map_err(|error| {
            format!("Could not recheck {label} `{}`: {error}", path.display())
        })?)?;
    if before != after || u64::try_from(bytes.len()).ok() != Some(before.bytes) {
        return Err(format!(
            "{label} `{}` changed while Open was reading it",
            path.display()
        ));
    }
    let decoded = serde_json::from_slice(&bytes).map_err(|error| {
        format!(
            "Could not decode {label} `{}` from its retained bytes: {error}",
            path.display()
        )
    })?;
    let raw = String::from_utf8(bytes).map_err(|error| {
        format!(
            "{label} `{}` is not valid UTF-8 JSON: {error}",
            path.display()
        )
    })?;
    Ok((decoded, raw, before, after.bytes))
}

fn validate_witnesses(witnesses: &BTreeMap<PathBuf, FileStamp>) -> CommandResult<()> {
    for (path, expected) in witnesses {
        let observed = file_stamp(&path.metadata().map_err(|error| {
            format!(
                "Captured path `{}` disappeared before Session publication: {error}",
                path.display()
            )
        })?)?;
        if &observed != expected {
            return Err(format!(
                "Captured path `{}` changed before Session publication; Open published nothing",
                path.display()
            ));
        }
    }
    Ok(())
}

fn downgrade_drifted_artifacts(
    walk: &mut ValidatedWalk,
    root_witnesses: &BTreeMap<PathBuf, FileStamp>,
) {
    let drifted = walk
        .witnesses
        .iter()
        .filter(|(path, _)| !root_witnesses.contains_key(*path))
        .filter_map(|(path, expected)| {
            let observed = path
                .metadata()
                .ok()
                .and_then(|value| file_stamp(&value).ok());
            (observed.as_ref() != Some(expected)).then_some(path.clone())
        })
        .collect::<BTreeSet<_>>();
    if drifted.is_empty() {
        return;
    }

    let affected = drifted
        .iter()
        .filter_map(|path| walk.artifact_manifest_indices.get(path))
        .flatten()
        .copied()
        .collect::<BTreeSet<_>>();
    for index in &affected {
        let Some(manifest) = walk.manifests.get_mut(*index) else {
            continue;
        };
        manifest.summary.entry_count = 0;
        manifest.summary.entries = EntryAvailability::Unavailable {
            reason: "This manifest occurrence or its authorizing Manifest List changed during Open. Its decoded descendants were discarded before publication."
                .to_string(),
        };
        manifest.entries.clear();
        manifest.native_entries = Arc::from([]);
    }
    walk.occurrences
        .retain(|occurrence| !affected.contains(&occurrence.manifest));

    // Once any artifact needed by the selected closure drifts, the active set
    // is incomplete. Stable peer occurrences remain inspectable, but none may
    // keep an active label or usable child reference derived from the earlier
    // incomplete merge.
    for manifest in &mut walk.manifests {
        for entry in &mut manifest.entries {
            if matches!(
                entry.drill_in,
                DrillIn::Available { .. } | DrillIn::Unavailable { .. }
            ) {
                entry.drill_in = DrillIn::NotImplemented {
                    reason: "The complete active file set became unavailable during Open because a required manifest artifact changed."
                        .to_string(),
                };
            }
        }
    }
    let retained_references = walk
        .manifests
        .iter()
        .flat_map(|manifest| manifest.entries.iter())
        .map(|entry| entry.retained_value_reference.as_str())
        .collect::<BTreeSet<_>>();
    walk.retained_values
        .retain(|reference, _| retained_references.contains(reference.as_str()));
    walk.data_files.clear();
    walk.active_identities.clear();
    walk.active_occurrences.clear();
    walk.active_path_conflicts.clear();
    walk.intrinsic_identity_conflicts.clear();
    walk.child_witnesses.clear();
    walk.provider_witnesses.clear();
    walk.provider_path_candidates.clear();
    walk.provider_data_paths.clear();
    walk.provider_dv_associations.clear();
    walk.data_file_count = 0;
    walk.declared_data_bytes = 0;
    walk.validated_entries = walk
        .manifests
        .iter()
        .map(|manifest| manifest.entries.len())
        .sum();
    walk.artifact_capture_failure = Some(format!(
        "{} required manifest artifact{} changed during Open-time capture. Affected decoded descendants and all derived active-file references were discarded; Query is disabled while stable peer structure remains inspectable.",
        drifted.len(),
        if drifted.len() == 1 { "" } else { "s" }
    ));
}

fn downgrade_drifted_children(walk: &mut ValidatedWalk) {
    let drifted = walk
        .child_witnesses
        .iter()
        .filter_map(|(path, expected)| {
            let observed = path
                .metadata()
                .ok()
                .and_then(|value| file_stamp(&value).ok());
            (observed.as_ref() != Some(expected)).then_some(path.clone())
        })
        .collect::<BTreeSet<_>>();
    if drifted.is_empty() {
        return;
    }

    let mut changed_references = BTreeMap::new();
    for (reference, file) in &mut walk.data_files {
        if drifted.contains(&file.path) {
            let reason = format!(
                "Active Parquet child `{}` changed during Open-time capture; partial child evidence was discarded.",
                file.path.display()
            );
            file.capture = ParquetCapture::Unavailable(reason.clone());
            changed_references.insert(reference.clone(), reason);
        }
    }
    for manifest in &mut walk.manifests {
        for entry in &mut manifest.entries {
            let reference = match &entry.drill_in {
                DrillIn::Available { file_reference } => Some(file_reference.clone()),
                _ => None,
            };
            if let Some(reference) = reference
                && let Some(reason) = changed_references.get(&reference)
            {
                entry.drill_in = DrillIn::Unavailable {
                    file_reference: reference,
                    reason: reason.clone(),
                };
            }
        }
    }
    walk.child_capture_failure = Some(format!(
        "{} active data file{} changed during Open-time capture. Query is disabled; stable peer structure remains inspectable.",
        drifted.len(),
        if drifted.len() == 1 { "" } else { "s" }
    ));
}

fn downgrade_drifted_provider_paths(walk: &mut ValidatedWalk) {
    let drifted = walk
        .provider_witnesses
        .iter()
        .filter_map(|(path, expected)| {
            let observed = path
                .metadata()
                .ok()
                .and_then(|value| file_stamp(&value).ok());
            (observed.as_ref() != Some(expected)).then_some(path.clone())
        })
        .collect::<BTreeSet<_>>();
    if drifted.is_empty() {
        return;
    }
    let reason = format!(
        "{} provider-readable path{} changed during Open-time capture. Query is disabled; retained structure remains inspectable.",
        drifted.len(),
        if drifted.len() == 1 { "" } else { "s" }
    );
    walk.provider_capture_failure = Some(reason.clone());
    walk.provider_inventory_status = ProviderInventoryStatus::Unavailable { reason };
}

fn measure_paimon_retained_bytes(
    overview: &PaimonOverview,
    walk: &ValidatedWalk,
    current_revision: &current_revision::CurrentRevisionArena,
) -> CommandResult<u64> {
    let mut total = current_revision::overview_retained_bytes(overview)?;
    for (reference, file) in &walk.data_files {
        let identity_bytes = reference
            .len()
            .saturating_add(file.file_name.len())
            .saturating_add(file.path.as_os_str().len());
        total = total
            .checked_add(u64::try_from(identity_bytes).unwrap_or(u64::MAX))
            .ok_or_else(|| "Paimon retained-resource measurement overflowed".to_string())?;
        if let ParquetCapture::Available(subject) = &file.capture {
            total = total
                .checked_add(subject.retained_bytes())
                .ok_or_else(|| "Paimon retained-resource measurement overflowed".to_string())?;
        }
    }
    for witnesses in [
        &walk.witnesses,
        &walk.child_witnesses,
        &walk.provider_witnesses,
    ] {
        for path in witnesses.keys() {
            let bytes = path
                .as_os_str()
                .len()
                .saturating_add(std::mem::size_of::<FileStamp>());
            total = total
                .checked_add(u64::try_from(bytes).unwrap_or(u64::MAX))
                .ok_or_else(|| "Paimon retained-resource measurement overflowed".to_string())?;
        }
    }
    let independently_remeasured_arena = current_revision.remeasure_retained_breakdown()?;
    total = total
        .checked_add(independently_remeasured_arena.total_arena_bytes)
        .ok_or_else(|| "Paimon retained-resource measurement overflowed".to_string())?;
    total = total
        .checked_add(u64::try_from(std::mem::size_of::<AtomicBool>() * 2).unwrap_or(u64::MAX))
        .ok_or_else(|| "Paimon retained-resource measurement overflowed".to_string())?;
    Ok(total)
}

struct ManifestArtifactDecoder<'a> {
    file_io: &'a FileIO,
    manifest_lists: BTreeMap<PathBuf, Result<Vec<ManifestFileMeta>, String>>,
    manifests: BTreeMap<PathBuf, Result<Arc<[ManifestEntry]>, String>>,
}

impl<'a> ManifestArtifactDecoder<'a> {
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
        let decoded = ManifestList::read(self.file_io, &path_string(path))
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
        let decoded = Manifest::read(self.file_io, &path_string(path))
            .await
            .map(Arc::<[ManifestEntry]>::from)
            .map_err(|error| error.to_string());
        self.manifests.insert(path.to_path_buf(), decoded.clone());
        decoded
    }
}

async fn walk_snapshot(
    file_io: &FileIO,
    table_dir: &Path,
    snapshot: &Snapshot,
    partitioned: bool,
    policy: &PaimonOpenBudget,
) -> CommandResult<ValidatedWalk> {
    let mut walk = ValidatedWalk::of(table_dir, partitioned);
    let mut decoder = ManifestArtifactDecoder::new(file_io);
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
        let Some(bytes) = charge_bytes(&mut walk, "manifestList", &field, name, &path, policy)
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
                    "This manifest list could not be decoded, so the manifests it authorizes could not be validated",
                );
                continue;
            }
        };
        for (source_list_ordinal, meta) in metas.into_iter().enumerate() {
            if walk.bound_exceeded.is_some() {
                break;
            }
            if u64::try_from(walk.manifests.len()).unwrap_or(u64::MAX)
                >= policy.manifest_occurrences
            {
                walk.bound_exceeded = Some(format!(
                    "Open budget exceeded for Paimon manifest occurrences: limit {}",
                    policy.manifest_occurrences
                ));
                break;
            }
            walk_manifest(
                &mut walk,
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
        ) && let Some(bytes) = charge_bytes(
            &mut walk,
            "manifestList",
            &field,
            index_manifest,
            &path,
            policy,
        ) {
            walk_index_manifest(
                &mut walk,
                file_io,
                table_dir,
                index_manifest,
                &path,
                bytes,
                policy,
            )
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
async fn walk_manifest(
    walk: &mut ValidatedWalk,
    decoder: &mut ManifestArtifactDecoder<'_>,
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
        .expect("an accepted Manifest List always has its manifest directory parent");
    let Some(path) = accept_name(walk, "manifest", &field, manifest_dir, name) else {
        return;
    };
    let Some(observed_bytes) = charge_bytes(walk, "manifest", &field, name, &path, policy) else {
        // An artifact this Open could not read or that drifted between repeated
        // declarations stays visible as terminal unavailable evidence; only a
        // budget breach, which refuses the whole Open, publishes nothing.
        if walk.bound_exceeded.is_none() {
            let summary = unavailable_manifest(
                walk.next_manifest_reference(),
                name,
                role,
                0,
                "This manifest could not be read as one stable artifact during Open, so its entries were never decoded.".to_string(),
            );
            let manifest = walk.push_manifest(summary, Vec::new(), Vec::new());
            walk.set_manifest_occurrence_evidence(manifest, list_name, source_list_ordinal, meta);
            walk.link_artifact_to_manifest(list_path, manifest);
        }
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

fn walk_entry(
    walk: &mut ValidatedWalk,
    ordinal: usize,
    entry: &ManifestEntry,
    manifest_name: &str,
    role: ManifestRole,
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
    let identity = accepted.then(|| FileIdentity {
        bucket,
        partition: entry.partition().to_vec(),
        level: file.level,
        file_name: file.file_name.clone(),
        extra_files: file.extra_files.clone(),
        embedded_index: file.embedded_index.clone(),
        external_path: file.external_path.clone(),
    });
    let path =
        (accepted && !walk.partitioned).then(|| bucket_dir(walk, bucket).join(&file.file_name));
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
        DrillIn::NotImplemented {
            reason: "This occurrence is resolved against the complete active file set before Open publishes."
                .to_string(),
        }
    } else {
        DrillIn::NotImplemented {
            reason: "Opening this data file's internal structure is not implemented in this slice."
                .to_string(),
        }
    };

    walk.occurrences.push(ManifestOccurrence {
        manifest: walk.manifests.len(),
        entry: ordinal,
        kind,
        role,
        identity,
        path,
        file_name: file.file_name.clone(),
        format,
        declared_bytes: u64::try_from(file.file_size).unwrap_or(0),
    });

    render_entry(ordinal, kind, bucket, entry, file, format, drill_in)
}

fn intern_native_entries(walk: &mut ValidatedWalk, policy: &PaimonOpenBudget) -> CommandResult<()> {
    let mut by_fingerprint = BTreeMap::<(u64, usize), Vec<String>>::new();
    let mut retained_bytes = 0_u64;

    for manifest in 0..walk.manifests.len() {
        let native_entries = walk.manifests[manifest].native_entries.clone();
        for (entry, native) in native_entries.iter().enumerate() {
            let bytes = serde_json::to_vec(&native).map_err(|error| {
                format!(
                    "Could not normalize native Paimon manifest entry {entry} for retained evidence: {error}"
                )
            })?;
            let fingerprint = (fnv1a(&bytes), bytes.len());
            let existing = by_fingerprint.get(&fingerprint).and_then(|references| {
                references.iter().find(|reference| {
                    walk.retained_values
                        .get(*reference)
                        .is_some_and(|value| value.bytes.as_ref() == bytes.as_slice())
                })
            });
            let reference = if let Some(existing) = existing {
                existing.clone()
            } else {
                let attempted = retained_bytes
                    .checked_add(u64::try_from(bytes.len()).unwrap_or(u64::MAX))
                    .ok_or_else(|| {
                        "Paimon retained-value byte accounting overflowed".to_string()
                    })?;
                if attempted > policy.retained_large_value_bytes {
                    return Err(format!(
                        "Open budget exceeded for complete retained Paimon native values: attempted {attempted}, limit {}",
                        policy.retained_large_value_bytes
                    ));
                }
                retained_bytes = attempted;
                let reference = walk.mint_reference("retained-value", walk.retained_values.len());
                walk.retained_values.insert(
                    reference.clone(),
                    RetainedValue {
                        kind: "manifestEntryJson",
                        bytes: Arc::from(bytes.clone()),
                    },
                );
                by_fingerprint
                    .entry(fingerprint)
                    .or_default()
                    .push(reference.clone());
                reference
            };

            let projected = walk.manifests[manifest]
                .entries
                .get_mut(entry)
                .ok_or_else(|| {
                    format!(
                        "Native Paimon manifest entry {entry} has no matching retained occurrence"
                    )
                })?;
            projected.retained_value_reference = reference;
            projected.native_entry_bytes = bytes.len();
            projected.native_entry_preview_hex = hex_prefix(&bytes, MAX_NATIVE_ENTRY_PREVIEW_BYTES);
            projected.native_entry_preview_truncated = bytes.len() > MAX_NATIVE_ENTRY_PREVIEW_BYTES;
        }
    }
    Ok(())
}

fn finalize_active_membership(
    walk: &mut ValidatedWalk,
    policy: &OpenBudgetPolicy,
) -> CommandResult<()> {
    let identities = walk
        .occurrences
        .iter()
        .filter(|occurrence| matches!(occurrence.role, ManifestRole::Base | ManifestRole::Delta))
        .filter_map(|occurrence| occurrence.identity.as_ref())
        .collect::<BTreeSet<_>>();
    if u64::try_from(identities.len()).unwrap_or(u64::MAX) > policy.paimon.file_identities {
        return Err(format!(
            "Open budget exceeded for unique Paimon data-file identities: attempted {}, limit {}",
            identities.len(),
            policy.paimon.file_identities
        ));
    }

    // Match Paimon's scan semantics exactly: collect the complete DELETE set
    // first, then retain ADD identities that are absent from it. Sequential
    // insert/remove is wrong when a compaction emits DELETE before a later ADD
    // for the same identity in another artifact.
    let (active, merge_conflict) = merged_active_occurrences(&walk.occurrences);
    if walk.merge_conflict.is_none() {
        walk.merge_conflict = merge_conflict;
    }

    if u64::try_from(active.len()).unwrap_or(u64::MAX) > policy.paimon.active_files {
        return Err(format!(
            "Open budget exceeded for Paimon active files: attempted {}, limit {}",
            active.len(),
            policy.paimon.active_files
        ));
    }
    walk.active_identities = active.keys().cloned().collect();
    walk.data_file_count = active.len();
    walk.declared_data_bytes = active.values().fold(0_u64, |total, occurrence| {
        total.saturating_add(walk.occurrences[*occurrence].declared_bytes)
    });

    let path_conflicts = active_path_conflicts(&active, &walk.occurrences);
    if !path_conflicts.is_empty() {
        walk.merge_conflict.get_or_insert_with(|| {
            format!(
                "{} distinct active Paimon file identit{} resolve to the same physical path. They are retained as conflicting manifest evidence, no File Reference is minted for them, and Query is disabled.",
                path_conflicts.len(),
                if path_conflicts.len() == 1 { "y" } else { "ies" }
            )
        });
    }

    let intrinsic_conflicts = conflicting_identity_metadata(walk);
    if !intrinsic_conflicts.is_empty() {
        walk.merge_conflict.get_or_insert_with(|| {
            format!(
                "{} Paimon data-file identit{} have conflicting complete DataFileMeta evidence. No reconciliation is attempted and Query is disabled.",
                intrinsic_conflicts.len(),
                if intrinsic_conflicts.len() == 1 { "y" } else { "ies" }
            )
        });
    }

    // Query planning and data-evolution readers may reopen the schema named by
    // each active file, not only the snapshot's current schema. Retain those
    // exact paths in the provider inventory even when several files share one.
    for occurrence_ordinal in active.values() {
        let occurrence = &walk.occurrences[*occurrence_ordinal];
        let retained_entry = walk
            .manifests
            .get(occurrence.manifest)
            .and_then(|manifest| manifest.entries.get(occurrence.entry))
            .ok_or_else(|| {
                format!(
                    "Active Paimon occurrence {}:{} lost its retained entry before provider capture",
                    occurrence.manifest, occurrence.entry
                )
            })?;
        walk.provider_path_candidates
            .insert(schema_path(&walk.table_dir, retained_entry.schema_id));
    }

    walk.active_occurrences = active;
    walk.active_path_conflicts = path_conflicts;
    walk.intrinsic_identity_conflicts = intrinsic_conflicts;
    Ok(())
}

fn capture_active_files(walk: &mut ValidatedWalk, policy: &OpenBudgetPolicy) -> CommandResult<()> {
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
                    reason: "This active file identity has no unique provider path binding, so Open minted no usable File Reference."
                        .to_string(),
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
                    reason: "The exact pinned provider did not produce one validated path binding for this active file identity."
                        .to_owned(),
                },
            );
            continue;
        };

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
            let capture = match retain_path_witness(&mut walk.child_witnesses, &path) {
                Ok(())
                    if matches!(
                        occurrence.format,
                        DataFileFormat::Orc | DataFileFormat::Avro
                    ) =>
                {
                    ParquetCapture::External(occurrence.format)
                }
                Ok(()) => {
                    child_failures = child_failures.saturating_add(1);
                    ParquetCapture::Unavailable(
                        "This data-file format is not inspectable".to_owned(),
                    )
                }
                Err(reason) => {
                    child_failures = child_failures.saturating_add(1);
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
                ParquetCapture::Available(_) => unreachable!("non-Parquet branch"),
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
        // One reference belongs to one complete active Paimon identity. Repeated
        // occurrences of that identity reuse this decision through `decisions`;
        // a coincident path alone is never grounds for sharing a reference.
        let reference = walk.mint_reference("file", walk.data_files.len());
        let capture = match retain_path_witness(&mut walk.child_witnesses, &path) {
            Ok(()) => {
                // Children draw the Session-wide optional Offset Index pool in
                // stable active-identity order. A child that no longer fits
                // records its content as not retained instead of failing Open.
                let pool_remaining = policy
                    .parquet
                    .offset_index_bytes_per_session
                    .saturating_sub(offset_index_bytes);
                match prisena_parquet::load_parquet_subject_in_optional_pool(
                    &path,
                    &policy.parquet,
                    pool_remaining,
                ) {
                    Ok(subject) => {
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
                                "Paimon child Offset Index accounting overflowed".to_string()
                            })?;
                        ParquetCapture::Available(subject)
                    }
                    Err(reason) => {
                        child_failures = child_failures.saturating_add(1);
                        ParquetCapture::Unavailable(reason)
                    }
                }
            }
            Err(reason) => {
                child_failures = child_failures.saturating_add(1);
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
            ParquetCapture::External(_) => unreachable!("Parquet branch"),
            ParquetCapture::Unavailable(reason) => DrillIn::Unavailable {
                file_reference: reference,
                reason: reason.clone(),
            },
        };
        decisions.insert(identity.clone(), decision);
    }

    if child_failures > 0 {
        walk.child_capture_failure.get_or_insert_with(|| {
            format!(
                "{child_failures} unique active data file{} could not produce stable Open-time structure. Query is disabled; peer structure remains inspectable.",
                if child_failures == 1 { "" } else { "s" }
            )
        });
    }

    for occurrence in &walk.occurrences {
        let entry = &mut walk.manifests[occurrence.manifest].entries[occurrence.entry];
        if occurrence.kind == "delete" {
            entry.drill_in = DrillIn::NotImplemented {
                reason: "DELETE occurrences are retained as manifest evidence but do not name an active drill-in target."
                    .to_string(),
            };
            continue;
        }
        let Some(identity) = &occurrence.identity else {
            continue;
        };
        if !active.contains_key(identity) {
            entry.drill_in = DrillIn::NotImplemented {
                reason: "This ADD occurrence is not part of the merged active file set for the selected snapshot."
                    .to_string(),
            };
        } else if let Some(decision) = decisions.get(identity) {
            entry.drill_in = decision.clone();
        }
    }
    Ok(())
}

fn merged_active_occurrences(
    occurrences: &[ManifestOccurrence],
) -> (BTreeMap<FileIdentity, usize>, Option<String>) {
    let mut deleted = BTreeSet::<FileIdentity>::new();
    let mut conflict = None;
    for occurrence in occurrences {
        if !matches!(occurrence.role, ManifestRole::Base | ManifestRole::Delta) {
            continue;
        }
        let Some(identity) = &occurrence.identity else {
            continue;
        };
        match occurrence.kind {
            "delete" => {
                deleted.insert(identity.clone());
            }
            "add" => {}
            _ => {
                conflict.get_or_insert_with(|| {
                    format!(
                        "Manifest occurrence for `{}` has an unknown ADD/DELETE kind, so the active file set is ambiguous and Query is disabled.",
                        occurrence.file_name
                    )
                });
            }
        }
    }
    let mut active = BTreeMap::<FileIdentity, usize>::new();
    for (ordinal, occurrence) in occurrences.iter().enumerate() {
        if !matches!(occurrence.role, ManifestRole::Base | ManifestRole::Delta)
            || occurrence.kind != "add"
        {
            continue;
        }
        let Some(identity) = &occurrence.identity else {
            continue;
        };
        if !deleted.contains(identity) {
            // Duplicate occurrences of one active identity deliberately share
            // one decision and one File Reference.
            active.entry(identity.clone()).or_insert(ordinal);
        }
    }
    (active, conflict)
}

fn conflicting_identity_metadata(walk: &ValidatedWalk) -> BTreeSet<FileIdentity> {
    let mut first = BTreeMap::<FileIdentity, (DataFileMeta, i32)>::new();
    let mut conflicts = BTreeSet::new();
    for occurrence in &walk.occurrences {
        if !matches!(occurrence.role, ManifestRole::Base | ManifestRole::Delta) {
            continue;
        }
        let Some(identity) = &occurrence.identity else {
            continue;
        };
        if occurrence.kind == "unknown" {
            conflicts.insert(identity.clone());
            continue;
        }
        let Some(entry) = walk
            .manifests
            .get(occurrence.manifest)
            .and_then(|manifest| manifest.native_entries.get(occurrence.entry))
        else {
            conflicts.insert(identity.clone());
            continue;
        };
        let observed = (entry.file().clone(), entry.total_buckets());
        if let Some(prior) = first.get(identity) {
            if prior != &observed {
                conflicts.insert(identity.clone());
            }
        } else {
            first.insert(identity.clone(), observed);
        }
    }
    conflicts
}

/// Ask the exact pinned provider for the active snapshot plan, then retain a
/// witness for every path a later SQL statement may open. This second metadata
/// traversal happens inside Open; after publication Query only validates the
/// resulting inventory and structure routes never consult the source.
async fn capture_provider_inventory(
    walk: &mut ValidatedWalk,
    pinned: &Table,
    policy: &OpenBudgetPolicy,
) -> CommandResult<()> {
    // The dependency does not expose byte counters for planning. Charge the
    // complete already-observed root/artifact closure once more as a
    // conservative deterministic upper bound for this required re-traversal.
    // This cannot undercount those known reads and keeps the value governed by
    // the frozen Open policy instead of a hidden constant.
    walk.provider_inventory_source_read_bytes = walk
        .witnesses
        .values()
        .try_fold(0_u64, |total, stamp| total.checked_add(stamp.bytes))
        .ok_or_else(|| "Paimon provider-inventory source-read accounting overflowed".to_string())?;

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
                "The exact pinned provider could not enumerate its complete live-read path inventory during Open: {error}. Query is disabled; retained structure remains inspectable."
            );
            walk.provider_capture_failure = Some(reason.clone());
            walk.provider_inventory_status = ProviderInventoryStatus::Unavailable { reason };
            return Ok(());
        }
    };

    let mut candidates = BTreeSet::new();
    for candidate in std::mem::take(&mut walk.provider_path_candidates) {
        insert_provider_candidate(&mut candidates, candidate, policy)?;
    }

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
            match local_provider_path(&walk.table_dir, &file.data_file_path(split.bucket_path())) {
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
                match local_provider_path(&walk.table_dir, &raw_path) {
                    Ok(path) => insert_provider_candidate(&mut candidates, path, policy)?,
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
                match local_provider_path(&walk.table_dir, deletion.path()) {
                    Ok(path) => insert_provider_candidate(&mut candidates, path, policy)?,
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

    let schema_dir = walk.table_dir.join("schema");
    for path in candidates
        .iter()
        .filter(|path| path.parent() == Some(&schema_dir))
    {
        if walk.witnesses.contains_key(path) {
            continue;
        }
        if let Ok(metadata) = path.metadata() {
            walk.provider_inventory_source_read_bytes = walk
                .provider_inventory_source_read_bytes
                .checked_add(metadata.len())
                .ok_or_else(|| {
                    "Paimon provider-inventory source-read accounting overflowed".to_string()
                })?;
        }
    }

    let mut unavailable = 0_usize;
    for path in candidates {
        if let Err(reason) = retain_path_witness(&mut walk.provider_witnesses, &path) {
            unavailable = unavailable.saturating_add(1);
            walk.provider_capture_failure.get_or_insert_with(|| {
                format!(
                    "A path the exact pinned provider may read was unavailable during Open: {reason}. Query is disabled; retained structure remains inspectable."
                )
            });
        }
    }
    if unavailable > 1 {
        walk.provider_capture_failure = Some(format!(
            "{unavailable} paths the exact pinned provider may read were unavailable during Open. Query is disabled; retained structure remains inspectable."
        ));
    }
    update_provider_path_conflicts(walk);
    settle_provider_inventory(walk, planned_identities);
    Ok(())
}

fn update_provider_path_conflicts(walk: &mut ValidatedWalk) {
    let mut owner_by_path = BTreeMap::<PathBuf, FileIdentity>::new();
    let mut conflicts = BTreeSet::new();
    for (identity, path) in &walk.provider_data_paths {
        if let Some(owner) = owner_by_path.insert(path.clone(), identity.clone())
            && owner != *identity
        {
            conflicts.insert(owner);
            conflicts.insert(identity.clone());
        }
    }
    if conflicts.is_empty() {
        return;
    }
    walk.active_path_conflicts.extend(conflicts.iter().cloned());
    let reason = format!(
        "{} distinct active Paimon identities resolve to the same provider path. Membership is conflict and Query is disabled.",
        conflicts.len()
    );
    walk.merge_conflict.get_or_insert_with(|| reason.clone());
    walk.provider_capture_failure.get_or_insert(reason);
}

fn settle_provider_inventory(walk: &mut ValidatedWalk, planned_identities: BTreeSet<FileIdentity>) {
    let provider_only = planned_identities
        .difference(&walk.active_identities)
        .cloned()
        .collect::<BTreeSet<_>>();
    let manifest_only = walk
        .active_identities
        .difference(&planned_identities)
        .cloned()
        .collect::<BTreeSet<_>>();
    if !provider_only.is_empty() || !manifest_only.is_empty() {
        walk.provider_capture_failure.get_or_insert_with(|| {
            format!(
                "The exact pinned provider planned {} unique active identities, but the retained Manifest closure resolved {}. Query is disabled rather than reconciling a partial set.",
                planned_identities.len(),
                walk.active_identities.len()
            )
        });
        walk.provider_inventory_status = ProviderInventoryStatus::Disagrees {
            provider_only,
            manifest_only,
        };
    } else if let Some(reason) = &walk.provider_capture_failure {
        walk.provider_inventory_status = ProviderInventoryStatus::Unavailable {
            reason: reason.clone(),
        };
    } else {
        walk.provider_inventory_status = ProviderInventoryStatus::Agrees {
            provider_identities: planned_identities.len(),
        };
    }
}

fn retain_provider_data_path(walk: &mut ValidatedWalk, identity: FileIdentity, path: PathBuf) {
    if walk.active_path_conflicts.contains(&identity) {
        return;
    }
    match walk.provider_data_paths.get(&identity) {
        None => {
            walk.provider_data_paths.insert(identity, path);
        }
        Some(prior) if *prior == path => {}
        Some(_) => {
            walk.provider_data_paths.remove(&identity);
            walk.active_path_conflicts.insert(identity);
            walk.provider_capture_failure = Some(
                "The exact pinned provider resolved one active identity to more than one physical path. Query is disabled and no File Reference is minted for that identity."
                    .to_owned(),
            );
        }
    }
}

fn retain_provider_dv_association(
    walk: &mut ValidatedWalk,
    key: (String, i64, i64, Option<i64>),
    identity: FileIdentity,
) {
    if walk.provider_dv_conflicts.contains(&key) {
        return;
    }
    match walk.provider_dv_associations.get(&key) {
        None => {
            walk.provider_dv_associations.insert(key, identity);
        }
        Some(prior) if *prior == identity => {}
        Some(_) => {
            walk.provider_dv_associations.remove(&key);
            walk.provider_dv_conflicts.insert(key);
            walk.provider_capture_failure = Some(
                "One deletion-vector range tuple resolved to more than one active identity. Query is disabled and the declaration remains conflict evidence."
                    .to_owned(),
            );
        }
    }
}

fn insert_provider_candidate(
    candidates: &mut BTreeSet<PathBuf>,
    path: PathBuf,
    policy: &OpenBudgetPolicy,
) -> CommandResult<()> {
    if candidates.contains(&path) {
        return Ok(());
    }
    if u64::try_from(candidates.len()).unwrap_or(u64::MAX) >= policy.common.provider_paths {
        return Err(format!(
            "Open budget exceeded for provider-readable paths: limit {}",
            policy.common.provider_paths
        ));
    }
    candidates.insert(path);
    Ok(())
}

fn local_provider_path(table_dir: &Path, raw_path: &str) -> CommandResult<PathBuf> {
    let local = raw_path
        .strip_prefix("file://")
        .or_else(|| raw_path.strip_prefix("file:"))
        .unwrap_or(raw_path);
    if local.contains("://") {
        return Err(
            "The provider resolved a non-local path; this local-table slice does not authorize it"
                .to_string(),
        );
    }
    let path = PathBuf::from(local);
    if !path.is_absolute() {
        return Err("The provider resolved a non-absolute path outside the table's structural addressing rules".to_string());
    }
    // `starts_with` compares components, so an unresolved `..` would otherwise
    // satisfy a prefix it actually escapes.
    if path
        .components()
        .any(|component| matches!(component, Component::ParentDir))
    {
        return Err(
            "The provider resolved a path with traversal components this local-table slice does not authorize"
                .to_string(),
        );
    }
    if !path.starts_with(table_dir) {
        return Err(format!(
            "The provider resolved a path outside the selected table directory `{}`",
            table_dir.display()
        ));
    }
    Ok(path)
}

fn active_path_conflicts(
    active: &BTreeMap<FileIdentity, usize>,
    occurrences: &[ManifestOccurrence],
) -> BTreeSet<FileIdentity> {
    let mut owner_by_path = BTreeMap::<PathBuf, FileIdentity>::new();
    let mut conflicts = BTreeSet::new();
    for (identity, occurrence) in active {
        let Some(path) = occurrences
            .get(*occurrence)
            .and_then(|occurrence| occurrence.path.as_ref())
        else {
            continue;
        };
        if let Some(owner) = owner_by_path.get(path) {
            if owner != identity {
                conflicts.insert(owner.clone());
                conflicts.insert(identity.clone());
            }
        } else {
            owner_by_path.insert(path.clone(), identity.clone());
        }
    }
    conflicts
}

fn checked_child_total(label: &str, current: u64, added: usize, limit: u64) -> CommandResult<u64> {
    let attempted = current
        .checked_add(u64::try_from(added).unwrap_or(u64::MAX))
        .ok_or_else(|| format!("{label} accounting overflowed"))?;
    if attempted > limit {
        Err(format!(
            "Open budget exceeded for {label}: attempted {attempted}, limit {limit}"
        ))
    } else {
        Ok(attempted)
    }
}

fn retain_path_witness(
    witnesses: &mut BTreeMap<PathBuf, FileStamp>,
    path: &Path,
) -> CommandResult<()> {
    let metadata = path.metadata().map_err(|error| {
        format!(
            "active data path `{}` could not be inspected: {error}",
            path.display()
        )
    })?;
    if !metadata.is_file() {
        return Err(format!(
            "active data path `{}` is not a regular file",
            path.display()
        ));
    }
    witnesses.insert(path.to_path_buf(), file_stamp(&metadata)?);
    Ok(())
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
        retained_value_reference: String::new(),
        native_entry_bytes: 0,
        native_entry_preview_hex: String::new(),
        native_entry_preview_truncated: false,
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
    policy: &PaimonOpenBudget,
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
            if u64::try_from(entries.len()).unwrap_or(u64::MAX) > policy.manifest_entries {
                walk.bound_exceeded = Some(format!(
                    "Open budget exceeded for Paimon index manifest entries: attempted {}, limit {}",
                    entries.len(),
                    policy.manifest_entries
                ));
                return;
            }
            summary.entry_count = entries.len();
            let index_dir = table_dir.join("index");
            for (ordinal, entry) in entries.iter().enumerate() {
                let field = format!("index manifest {name} entry {ordinal}");
                if let Some(index_path) = accept_name(
                    walk,
                    "indexFile",
                    &field,
                    &index_dir,
                    &entry.index_file.file_name,
                ) {
                    // Paimon's provider scanners may open any active ADD index
                    // depending on the later SQL predicate (including a
                    // deletion-vector container). DELETE entries are not read.
                    if entry.kind == FileKind::Add {
                        walk.provider_path_candidates.insert(index_path);
                    }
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
                "This index manifest could not be decoded, so the deletion-vector and index paths it authorizes could not be validated",
            );
        }
    }

    let manifest = walk.push_manifest(summary, Vec::new(), Vec::new());
    walk.link_artifact_to_manifest(path, manifest);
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
    policy: &PaimonOpenBudget,
) -> Option<u64> {
    let (bytes, stamp) = match std::fs::metadata(path) {
        Ok(metadata) => match file_stamp(&metadata) {
            Ok(stamp) => (metadata.len(), stamp),
            Err(error) => {
                walk.reject(scope, origin, name, error);
                return None;
            }
        },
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
    if let Some(existing) = walk.witnesses.get(path) {
        if existing != &stamp {
            walk.artifact_capture_failure.get_or_insert_with(|| {
                format!(
                    "Manifest artifact `{name}` changed between repeated declarations during Open; its derived closure is unavailable and Query is disabled."
                )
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

fn path_string(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn hex_preview(bytes: &[u8]) -> String {
    hex_prefix(bytes, MAX_PARTITION_HEX_BYTES)
}

fn hex_prefix(bytes: &[u8], limit: usize) -> String {
    let mut out = String::with_capacity(bytes.len().min(limit) * 2 + 1);
    for byte in bytes.iter().take(limit) {
        out.push_str(&format!("{byte:02x}"));
    }
    if bytes.len() > limit {
        out.push('…');
    }
    out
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
            type_family: type_family_of(field.data_type()),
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

    #[tokio::test]
    async fn an_active_unknown_local_child_is_terminal_and_blocks_query() {
        let file_name = "data-unknown-0.bin";
        let entry = fixture_entry(|file| {
            file.file_name = file_name.to_owned();
        })
        .await;
        let table_dir = std::env::temp_dir().join(format!(
            "prisena-paimon-unknown-child-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let bucket_dir = table_dir.join("bucket-0");
        std::fs::create_dir_all(&bucket_dir).expect("create synthetic table bucket");
        std::fs::write(bucket_dir.join(file_name), b"unsupported child")
            .expect("write synthetic unknown child");

        let mut walk = ValidatedWalk::of(&table_dir, false);
        let rendered = walk_entry(
            &mut walk,
            0,
            &entry,
            "manifest-unknown-0",
            ManifestRole::Base,
        );
        let mut summary = unavailable_manifest(
            "manifest-ref-0".to_owned(),
            "manifest-unknown-0",
            ManifestRole::Base,
            1,
            String::new(),
        );
        summary.entries = EntryAvailability::Decoded;
        summary.entry_count = 1;
        walk.push_manifest(summary, vec![rendered], vec![entry]);
        let policy = OpenBudgetPolicy::default();
        finalize_active_membership(&mut walk, &policy).expect("finalize one active identity");
        capture_active_files(&mut walk, &policy).expect("retain terminal child outcome");

        assert!(walk.child_capture_failure.is_some());
        assert!(walk.query_block().is_some());
        assert_eq!(walk.data_files.len(), 1);
        assert!(
            walk.data_files
                .values()
                .all(|file| matches!(&file.capture, ParquetCapture::Unavailable(_)))
        );
        assert!(matches!(
            &walk.manifests[0].entries[0].drill_in,
            DrillIn::Unavailable { .. }
        ));
        std::fs::remove_dir_all(&table_dir).expect("remove synthetic table");
    }

    #[tokio::test]
    async fn local_orc_and_avro_children_remain_query_admitted_external_files() {
        for (name, expected) in [
            ("orc_append", PaimonExternalDataFormat::Orc),
            ("avro_append", PaimonExternalDataFormat::Avro),
        ] {
            let session = open_paimon_table(fixture_named_table(name), 70)
                .await
                .unwrap_or_else(|error| panic!("open local {name}: {error}"));
            assert!(session.query_block.is_none(), "{name}");
            let children = session.external_data_files();
            assert!(!children.is_empty(), "{name}");
            assert!(children.iter().all(|(_, child)| child.format == expected));
        }
    }

    #[test]
    fn distinct_active_identities_are_not_merged_by_coincident_path() {
        let identity = |level| FileIdentity {
            bucket: 0,
            partition: Vec::new(),
            level,
            file_name: "data-a-0.parquet".to_string(),
            extra_files: Vec::new(),
            embedded_index: None,
            external_path: None,
        };
        let path = PathBuf::from("/table/bucket-0/data-a-0.parquet");
        let occurrence = |identity| ManifestOccurrence {
            manifest: 0,
            entry: 0,
            kind: "add",
            role: ManifestRole::Base,
            identity: Some(identity),
            path: Some(path.clone()),
            file_name: "data-a-0.parquet".to_string(),
            format: DataFileFormat::Parquet,
            declared_bytes: 1,
        };
        let occurrences = vec![occurrence(identity(0)), occurrence(identity(1))];
        let active = BTreeMap::from([(identity(0), 0), (identity(1), 1)]);

        let conflicts = active_path_conflicts(&active, &occurrences);

        assert_eq!(conflicts, BTreeSet::from([identity(0), identity(1)]));
    }

    #[test]
    fn active_merge_collects_deletes_before_adds_and_deduplicates_occurrences() {
        let identity = FileIdentity {
            bucket: 0,
            partition: Vec::new(),
            level: 0,
            file_name: "data-a-0.parquet".to_string(),
            extra_files: Vec::new(),
            embedded_index: None,
            external_path: None,
        };
        let occurrence = |kind: &'static str, entry| ManifestOccurrence {
            manifest: 0,
            entry,
            kind,
            role: ManifestRole::Base,
            identity: Some(identity.clone()),
            path: Some(PathBuf::from("/table/bucket-0/data-a-0.parquet")),
            file_name: "data-a-0.parquet".to_string(),
            format: DataFileFormat::Parquet,
            declared_bytes: 1,
        };

        for occurrences in [
            vec![occurrence("add", 0), occurrence("delete", 1)],
            vec![occurrence("delete", 0), occurrence("add", 1)],
        ] {
            let (active, conflict) = merged_active_occurrences(&occurrences);
            assert!(active.is_empty());
            assert!(conflict.is_none());
        }

        let occurrences = vec![occurrence("add", 0), occurrence("add", 1)];
        let (active, conflict) = merged_active_occurrences(&occurrences);
        assert_eq!(active.len(), 1);
        assert_eq!(active.get(&identity), Some(&0));
        assert!(conflict.is_none());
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

    fn fixture_named_table(name: &str) -> PathBuf {
        // Canonicalized on purpose: the dependency's local operator is rooted at
        // `/` and rejects any operation path containing `..`, so an uncanonical
        // fixture path fails for a reason that has nothing to do with the test.
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../test-data/paimon")
            .join(name)
            .canonicalize()
            .expect("the fixture table should exist")
    }

    fn fixture_table() -> PathBuf {
        fixture_named_table("append_only")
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
        let rendered = walk_entry(&mut walk, 0, &entry, "manifest-abc-0", ManifestRole::Base);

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
    async fn a_plain_entry_waits_for_active_set_finalization_before_minting() {
        let entry = fixture_entry(|file| {
            file.file_name = "data-abc-0.parquet".to_string();
        })
        .await;
        let mut walk = ValidatedWalk::of(Path::new("/tmp/table"), false);
        let rendered = walk_entry(&mut walk, 0, &entry, "manifest-abc-0", ManifestRole::Base);

        assert_eq!(walk.status(), ContainmentStatus::Clean);
        assert!(matches!(rendered.drill_in, DrillIn::NotImplemented { .. }));
        assert!(walk.data_files.is_empty());
        assert_eq!(
            walk.occurrences[0].path.as_deref(),
            Some(Path::new("/tmp/table/bucket-0/data-abc-0.parquet")),
            "the bucket directory comes from the entry's bucket number, never from a name in the file"
        );
    }

    #[tokio::test]
    async fn a_drifted_manifest_artifact_discards_only_derived_closure_evidence() {
        let entry = fixture_entry(|file| {
            file.file_name = "data-abc-0.parquet".to_string();
        })
        .await;
        let artifact = std::env::temp_dir().join(format!(
            "prisena-paimon-artifact-drift-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        std::fs::write(&artifact, b"a").expect("artifact should be writable");

        let mut walk = ValidatedWalk::of(Path::new("/tmp/table"), false);
        let mut rendered = walk_entry(&mut walk, 0, &entry, "manifest-a", ManifestRole::Base);
        rendered.retained_value_reference = "rv-0".to_string();
        rendered.drill_in = DrillIn::Available {
            file_reference: "df-0".to_string(),
        };
        let mut summary = unavailable_manifest(
            "mf-0".to_string(),
            "manifest-a",
            ManifestRole::Base,
            1,
            String::new(),
        );
        summary.entries = EntryAvailability::Decoded;
        summary.entry_count = 1;
        let manifest = walk.push_manifest(summary, vec![rendered], vec![entry]);
        walk.link_artifact_to_manifest(&artifact, manifest);
        retain_path_witness(&mut walk.witnesses, &artifact)
            .expect("artifact witness should be retained");
        walk.retained_values.insert(
            "rv-0".to_string(),
            RetainedValue {
                kind: "manifestEntryJson",
                bytes: Arc::from(&b"{}"[..]),
            },
        );
        std::fs::write(&artifact, b"changed").expect("artifact should drift");

        downgrade_drifted_artifacts(&mut walk, &BTreeMap::new());

        assert!(matches!(
            walk.manifests[0].summary.entries,
            EntryAvailability::Unavailable { .. }
        ));
        assert!(walk.manifests[0].entries.is_empty());
        assert!(walk.occurrences.is_empty());
        assert!(walk.retained_values.is_empty());
        assert!(walk.artifact_capture_failure.is_some());
        assert!(walk.query_block().is_some());
        let _ = std::fs::remove_file(artifact);
    }

    #[tokio::test]
    async fn a_partitioned_table_reports_drill_in_as_not_implemented() {
        let entry = fixture_entry(|file| {
            file.file_name = "data-abc-0.parquet".to_string();
        })
        .await;
        let mut walk = ValidatedWalk::of(Path::new("/tmp/table"), true);
        let rendered = walk_entry(&mut walk, 0, &entry, "manifest-abc-0", ManifestRole::Base);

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
        walk_entry(&mut walk, 0, &entry, "manifest-abc-0", ManifestRole::Base);

        assert_eq!(walk.status(), ContainmentStatus::Rejected);
        assert!(walk.data_files.is_empty());
    }

    #[tokio::test]
    async fn an_exhausted_child_offset_index_pool_still_publishes_every_child() {
        let full = open_paimon_table(fixture_table(), 1)
            .await
            .expect("the fixture table should open under the default policy");
        let references: Vec<String> = full.walk.data_files.keys().cloned().collect();
        assert!(
            references.len() > 1,
            "this fixture needs several active children to allocate a pool across"
        );
        let retained_by_default: u64 = references
            .iter()
            .filter_map(|reference| full.parquet_subject(reference).ok())
            .map(|subject| subject.offset_index_retained_bytes())
            .sum();
        assert!(
            retained_by_default > 0,
            "the fixture children declare Offset Index content"
        );

        // A pool that cannot cover every child must leave the later children in
        // stable order without optional content, never refuse the Open.
        let mut policy = OpenBudgetPolicy::default();
        policy.parquet.offset_index_bytes_per_session = 1;
        policy.parquet.offset_index_bytes_per_subject = 1;
        let bounded = open_paimon_table_with_policy(fixture_table(), 2, &policy)
            .await
            .expect("an exhausted optional pool must not refuse a Paimon Open");

        assert_eq!(
            bounded.walk.data_files.len(),
            full.walk.data_files.len(),
            "every active child still receives its File Reference"
        );
        let bounded_references = bounded.walk.data_files.keys().cloned().collect::<Vec<_>>();
        assert_ne!(
            references, bounded_references,
            "reopening an equal Revision mints an independent reference namespace"
        );
        for reference in &bounded_references {
            let subject = bounded
                .parquet_subject(reference)
                .expect("every child keeps its complete required structure");
            assert_eq!(subject.offset_index_retained_bytes(), 0);
        }
        assert!(bounded.walk.query_block().is_none());
    }

    #[test]
    fn a_provider_path_with_traversal_components_is_refused() {
        let table = Path::new("/tmp/table");
        let inside = local_provider_path(table, "/tmp/table/bucket-0/data-0.parquet")
            .expect("an ordinary path inside the table is authorized");
        assert!(inside.starts_with(table));

        let escaping = local_provider_path(table, "/tmp/table/../other/data-0.parquet")
            .expect_err("an unresolved traversal must not satisfy the containment prefix");
        assert!(escaping.contains("traversal components"), "{escaping}");

        // A `.` component is dropped by component comparison itself, so it
        // neither escapes the prefix nor needs its own refusal.
        let dotted = local_provider_path(table, "/tmp/table/./bucket-0/data-0.parquet")
            .expect("a redundant component still addresses inside the table");
        assert_eq!(dotted, inside);
    }

    #[test]
    fn provider_disagreement_preserves_membership_disables_query_and_projects_counts_only() {
        let identity = |file_name: &str| FileIdentity {
            bucket: 0,
            partition: Vec::new(),
            level: 0,
            file_name: file_name.to_owned(),
            extra_files: Vec::new(),
            embedded_index: None,
            external_path: None,
        };
        let manifest_identity = identity("manifest-only.parquet");
        let provider_identity = identity("provider-only.parquet");
        let mut walk = ValidatedWalk::default();
        walk.active_identities.insert(manifest_identity.clone());
        settle_provider_inventory(&mut walk, BTreeSet::from([provider_identity]));

        assert_eq!(walk.active_identities, BTreeSet::from([manifest_identity]));
        assert!(walk.query_block().is_some());
        assert!(matches!(
            &walk.provider_inventory_status,
            ProviderInventoryStatus::Disagrees {
                provider_only,
                manifest_only,
            } if provider_only.len() == 1 && manifest_only.len() == 1
        ));
        let projection = serde_json::to_value(current_revision::provider_inventory_outcome(&walk))
            .expect("provider disagreement projection serializes");
        assert_eq!(projection["status"], "disagrees");
        assert_eq!(projection["manifestOnlyIdentities"], 1);
        assert_eq!(projection["providerOnlyIdentities"], 1);
        assert!(projection.get("manifestOnlyIdentityReferences").is_none());
    }

    #[test]
    fn a_clean_walk_leaves_query_available() {
        let walk = ValidatedWalk::default();
        assert_eq!(walk.status(), ContainmentStatus::Clean);
        assert!(walk.query_block().is_none());
    }

    #[test]
    fn a_recorded_bound_breach_is_distinct_from_a_containment_rejection() {
        let walk = ValidatedWalk {
            bound_exceeded: Some("too large".to_string()),
            ..ValidatedWalk::default()
        };
        assert_eq!(walk.status(), ContainmentStatus::BoundExceeded);
        assert_eq!(walk.query_block().as_deref(), Some("too large"));
    }

    /// One type per family Paimon can express, plus the two whose family is
    /// not obvious from the name: a Blob is bytes and a Variant is a container.
    #[test]
    fn paimon_data_types_classify_by_their_typed_variant() {
        use paimon::spec::{
            ArrayType, BinaryType, BlobType, BooleanType, DateType, IntType, VarCharType,
            VariantType,
        };
        let element = DataType::Int(IntType::new());
        for (data_type, family) in [
            (
                DataType::Boolean(BooleanType::new()),
                DataTypeFamily::Boolean,
            ),
            (DataType::Int(IntType::new()), DataTypeFamily::Number),
            (
                DataType::VarChar(VarCharType::new(16).expect("a length")),
                DataTypeFamily::Text,
            ),
            (DataType::Date(DateType::new()), DataTypeFamily::Temporal),
            (
                DataType::Array(ArrayType::new(element)),
                DataTypeFamily::Nested,
            ),
            (
                DataType::Binary(BinaryType::new(8).expect("a length")),
                DataTypeFamily::Binary,
            ),
            (DataType::Blob(BlobType::new()), DataTypeFamily::Binary),
            (
                DataType::Variant(VariantType::new()),
                DataTypeFamily::Nested,
            ),
        ] {
            assert_eq!(type_family_of(&data_type), family, "{data_type:?}");
        }
    }

    /// The family travels under the name the frontend contract reads, and
    /// the exact `dataType` label beside it is untouched.
    #[test]
    fn a_field_serialises_its_family_beside_the_exact_label() {
        let field = PaimonField {
            id: 4,
            name: "created_at".to_string(),
            data_type: "Timestamp(TimestampType { nullable: true, precision: 6 })".to_string(),
            type_family: DataTypeFamily::Temporal,
            nullable: true,
            description: None,
            primary_key: false,
            partition_key: false,
        };
        let json = serde_json::to_value(&field).expect("a field serialises");
        assert_eq!(
            json["dataType"],
            "Timestamp(TimestampType { nullable: true, precision: 6 })"
        );
        assert_eq!(json["typeFamily"], "temporal");
    }
}
