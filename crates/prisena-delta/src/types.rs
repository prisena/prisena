use serde_json::Value;
use std::collections::BTreeMap;
use std::fmt;
use std::ops::Deref;
use std::sync::Arc;

/// An admitted, immutable serde tree. Objects are fresh from deserialization,
/// with no key removal, clear or external spare-capacity reservation. This
/// invariant bounds serde_json's private IndexMap capacity when preserve_order
/// is unified by the native engine graph. Arrays and strings retain measurable
/// capacities. Cloning preserves the invariant; no mutable Value escapes.
///
/// ```compile_fail
/// let mut value = prisena_delta::DeltaJsonValue::null();
/// value.as_object_mut(); // A hidden IndexMap capacity cannot be mutated.
/// ```
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeltaJsonValue(Value);
impl DeltaJsonValue {
    pub(crate) fn admitted(value: Value) -> Self {
        Self(value)
    }
    /// An allocation-free JSON null, also useful for native Document fixtures.
    pub fn null() -> Self {
        Self(Value::Null)
    }
    /// A typed string cell has directly measurable capacity and no hidden map.
    /// This does not turn a typed Parquet row into original JSON evidence.
    #[cfg(any(feature = "checkpoints", test))]
    pub(crate) fn string(value: String) -> Self {
        Self(Value::String(value))
    }
}
impl Deref for DeltaJsonValue {
    type Target = Value;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
impl serde::Serialize for DeltaJsonValue {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeltaProtocol {
    pub min_reader_version: u32,
    pub min_writer_version: u32,
    pub reader_features: Vec<String>,
    pub writer_features: Vec<String>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct DeltaSchemaNode {
    pub ordinal: usize,
    pub parent: Option<usize>,
    pub name: String,
    pub data_type: String,
    pub nullable: Option<bool>,
    pub mapping_id: Option<u64>,
    pub physical_name: Option<String>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct DeltaSchema {
    pub raw: String,
    pub json: DeltaJsonValue,
    pub nodes: Vec<DeltaSchemaNode>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct DeltaMetadata {
    pub id: String,
    pub name: Option<String>,
    pub description: Option<String>,
    pub format_provider: String,
    pub format_options: BTreeMap<String, DeltaJsonValue>,
    pub schema: DeltaSchema,
    pub partition_columns: Vec<String>,
    pub configuration: BTreeMap<String, Option<String>>,
    pub created_time: Option<i64>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeltaMetadataChange {
    pub id: String,
    pub schema_string: String,
    pub partition_columns: Vec<String>,
}
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct DeltaActionCounts {
    pub add: u64,
    pub remove: u64,
    pub metadata: u64,
    pub protocol: u64,
    pub commit_info: u64,
    pub txn: u64,
    pub cdc: u64,
    pub domain_metadata: u64,
}
/// One accepted action in an original JSON commit. Its zero-based ordinal is
/// its index in `DeltaCommit.actions`; its Version belongs to that commit.
/// The raw span indexes the matching immutable `DeltaCapturedLog.bytes` and
/// includes original whitespace/CR, excluding only the LF separator. No action
/// body is copied, and blank physical lines do not create occurrences.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DeltaActionOccurrence {
    pub kind: DeltaActionKind,
    /// Actual Add/Remove declaration only; other action kinds remain absent.
    pub data_change: Option<bool>,
    /// Whether this original Add/Remove declares a DV, independent of later
    /// active/tombstone state. Other action kinds remain absent.
    pub deletion_vector: Option<bool>,
    /// Original one-based physical NDJSON line, including blank lines.
    pub line: usize,
    pub offset: usize,
    pub len: usize,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DeltaActionKind {
    Add,
    Remove,
    Metadata,
    Protocol,
    CommitInfo,
    Transaction,
    DomainMetadata,
    ChangeData,
}
impl DeltaActionKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Add => "add",
            Self::Remove => "remove",
            Self::Metadata => "metaData",
            Self::Protocol => "protocol",
            Self::CommitInfo => "commitInfo",
            Self::Transaction => "txn",
            Self::DomainMetadata => "domainMetadata",
            Self::ChangeData => "cdc",
        }
    }
}
/// Retained metadata declaration only; this grants no CDF execution authority.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DeltaCdfEnablement {
    Enabled,
    Disabled,
    Unrecognized,
    /// No metadata state is known at this completed commit.
    Unknown,
}
impl DeltaCdfEnablement {
    /// A known Metadata without this property disables CDF. This pure helper
    /// classifies null/unknown strings as Unrecognized; bounded capture keeps
    /// its existing refusal of null configuration values. Matching Boolean
    /// text is case-insensitive for inspection only.
    pub fn from_configuration(configuration: &BTreeMap<String, Option<String>>) -> Self {
        match configuration.get("delta.enableChangeDataFeed") {
            None => Self::Disabled,
            Some(Some(value)) if value.eq_ignore_ascii_case("true") => Self::Enabled,
            Some(Some(value)) if value.eq_ignore_ascii_case("false") => Self::Disabled,
            Some(_) => Self::Unrecognized,
        }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct DeltaCommit {
    pub version: u64,
    pub counts: DeltaActionCounts,
    pub commit_info: Option<DeltaJsonValue>,
    /// Only a real commitInfo.timestamp, never file mtime or a zero fallback.
    pub timestamp: Option<i64>,
    pub operation: Option<String>,
    pub metadata_change: Option<DeltaMetadataChange>,
    pub protocol_change: Option<DeltaProtocol>,
    pub actions: Vec<DeltaActionOccurrence>,
    /// Original CDC declarations, including repeated paths, never active rows.
    pub change_data: Vec<DeltaChangeData>,
    /// Present only when this actual JSON commit contains Metadata.
    pub cdf_configuration_change: Option<DeltaCdfEnablement>,
    /// Effective known Metadata configuration after the whole commit.
    pub cdf_enabled: DeltaCdfEnablement,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum DeltaDvStorage {
    Inline,
    UuidRelative,
}
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct DeltaDvIdentity {
    pub storage: DeltaDvStorage,
    pub path_or_inline: String,
    pub offset: Option<u64>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeltaDeletionVector {
    /// Identity is storageType + pathOrInlineDv + optional offset. Size and
    /// cardinality do not redefine Add/Remove identity (Delta protocol).
    pub identity: DeltaDvIdentity,
    pub size_in_bytes: u64,
    pub cardinality: u64,
    pub max_row_index: Option<u64>,
}
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct DeltaFileIdentity {
    pub path: String,
    pub deletion_vector: Option<DeltaDvIdentity>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct DeltaFile {
    pub identity: DeltaFileIdentity,
    /// Decoded once and validated; only this spelling may be used for future I/O.
    pub relative_path: String,
    pub added_version: Option<u64>,
    pub origin: DeltaActionOrigin,
    pub size: u64,
    pub modification_time: Option<i64>,
    pub data_change: bool,
    pub partition_values: BTreeMap<String, Option<String>>,
    pub deletion_vector: Option<DeltaDeletionVector>,
    pub stats_raw: Option<String>,
    pub stats: Option<DeltaJsonValue>,
    pub declared_records: Option<u64>,
    /// Original optional map: absent/null is None; a present empty map is Some(empty).
    pub tags: Option<BTreeMap<String, Option<String>>>,
    pub base_row_id: Option<u64>,
    pub default_row_commit_version: Option<u64>,
    pub clustering_provider: Option<String>,
}
/// JSON tail line numbers are one-based, including blank NDJSON lines.
/// Checkpoint member ordinals index recipe.members followed by recipe.sidecars.
/// Member/row ordinals are zero-based; JSON-root rows are actual
/// NDJSON line ordinals including blanks, and Parquet rows are actual row ordinals.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DeltaActionOrigin {
    Json {
        version: u64,
        line: usize,
    },
    Checkpoint {
        version: u64,
        member: usize,
        row: u64,
    },
}
impl DeltaActionOrigin {
    pub fn added_version(&self) -> Option<u64> {
        match self {
            Self::Json { version, .. } => Some(*version),
            Self::Checkpoint { .. } => None,
        }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct DeltaTombstone {
    pub identity: DeltaFileIdentity,
    pub relative_path: String,
    pub deletion_vector: Option<DeltaDeletionVector>,
    pub deletion_timestamp: Option<i64>,
    pub data_change: Option<bool>,
    pub extended_file_metadata: Option<bool>,
    pub size: Option<u64>,
    pub stats_raw: Option<String>,
    pub stats: Option<DeltaJsonValue>,
    pub declared_records: Option<u64>,
    pub partition_values: BTreeMap<String, Option<String>>,
    pub tags: BTreeMap<String, Option<String>>,
    pub base_row_id: Option<u64>,
    pub default_row_commit_version: Option<u64>,
    pub origin: DeltaActionOrigin,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeltaTransaction {
    pub app_id: String,
    /// Application transaction version is signed, independent of table Version.
    pub version: i64,
    pub last_updated: Option<i64>,
    pub origin: DeltaActionOrigin,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeltaDomainMetadata {
    pub domain: String,
    pub configuration: String,
    pub removed: bool,
    pub origin: DeltaActionOrigin,
}
#[derive(Clone, Debug, PartialEq)]
pub struct DeltaChangeData {
    pub raw_path: String,
    pub relative_path: String,
    pub size: u64,
    pub partition_values: BTreeMap<String, Option<String>>,
    pub origin: DeltaActionOrigin,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum DeltaReferenceKind {
    Data,
    ChangeData,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeltaReference {
    pub raw_path: String,
    pub relative_path: String,
    pub kind: DeltaReferenceKind,
}
#[derive(Clone)]
pub struct DeltaCapturedLog {
    pub version: u64,
    pub relative_path: String,
    pub bytes: Arc<[u8]>,
    pub action_count: usize,
}
impl fmt::Debug for DeltaCapturedLog {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeltaCapturedLog")
            .field("version", &self.version)
            .field("relative_path", &self.relative_path)
            .field("bytes", &self.bytes.len())
            .field("action_count", &self.action_count)
            .finish()
    }
}
#[derive(Clone)]
pub struct DeltaCheckpointHint {
    pub version: u64,
    pub bytes: Arc<[u8]>,
    pub value: DeltaJsonValue,
}
impl fmt::Debug for DeltaCheckpointHint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeltaCheckpointHint")
            .field("version", &self.version)
            .field("bytes", &self.bytes.len())
            .finish_non_exhaustive()
    }
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeltaJsonRecipe {
    pub first_version: u64,
    pub last_version: u64,
}
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum DeltaCheckpointInstance {
    Classic,
    Multipart { parts: u32 },
    Uuid { filename: String },
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DeltaCheckpointFormat {
    V1,
    V2Json,
    V2Parquet,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DeltaCheckpointEncoding {
    Json,
    Parquet,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DeltaCheckpointMemberRole {
    Root,
    Part,
    Sidecar,
}
#[derive(Clone, Eq, PartialEq)]
pub struct DeltaCheckpointMember {
    pub relative_path: String,
    pub bytes: Arc<[u8]>,
    pub declared_size: u64,
    pub role: DeltaCheckpointMemberRole,
    pub part: Option<u32>,
    pub encoding: DeltaCheckpointEncoding,
    pub action_count: usize,
    pub physical_stats: Option<DeltaCheckpointPhysicalStats>,
    pub unprojected_fields: Vec<String>,
}
impl fmt::Debug for DeltaCheckpointMember {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeltaCheckpointMember")
            .field("relative_path", &self.relative_path)
            .field("bytes", &self.bytes.len())
            .field("declared_size", &self.declared_size)
            .field("role", &self.role)
            .field("part", &self.part)
            .field("encoding", &self.encoding)
            .field("action_count", &self.action_count)
            .field("physical_stats", &self.physical_stats)
            .field("unprojected_fields", &self.unprojected_fields)
            .finish()
    }
}
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct DeltaCheckpointPhysicalStats {
    pub rows: usize,
    pub batches: usize,
    pub row_groups: usize,
    pub column_chunks: usize,
    pub pages: usize,
    pub physical_values: usize,
    pub decoded_bytes: u64,
    pub dictionary_bytes: u64,
    pub expanded_binary_bytes: u64,
    pub work_steps: usize,
    pub peak_working_bytes_upper_bound: u64,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeltaCheckpointMetadata {
    pub version: u64,
    pub tags: BTreeMap<String, Option<String>>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeltaSidecarDeclaration {
    pub raw_path: String,
    pub relative_path: String,
    pub size_in_bytes: u64,
    pub modification_time: Option<i64>,
    pub tags: BTreeMap<String, Option<String>>,
}
/// Original pre-tail schema/protocol identity and format/configuration inputs.
/// This is a metadata SUBSET, not complete Metadata (name/description/time are
/// not copied). Values are evidence, not a caller/source/row admission token.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeltaCheckpointState {
    pub protocol: DeltaProtocol,
    pub metadata: DeltaMetadataChange,
    pub format_provider: String,
    pub format_options: BTreeMap<String, DeltaJsonValue>,
    pub configuration: BTreeMap<String, Option<String>>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeltaCheckpointRecipe {
    pub version: u64,
    pub state: DeltaCheckpointState,
    pub instance: DeltaCheckpointInstance,
    pub format: DeltaCheckpointFormat,
    pub members: Vec<DeltaCheckpointMember>,
    pub sidecars: Vec<DeltaCheckpointMember>,
    pub checkpoint_metadata: Option<DeltaCheckpointMetadata>,
    pub sidecar_declarations: Vec<DeltaSidecarDeclaration>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeltaReplayRecipe {
    pub base: Option<DeltaCheckpointRecipe>,
    pub tail: Option<DeltaJsonRecipe>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DeltaRowUnadmitted {
    MetadataOnly,
    ReaderVersion(u32),
    ReaderFeature(String),
    ColumnMapping(String),
    DeletionVectors,
    ChangeData,
    NonParquet(String),
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DeltaCoverage {
    /// Every action of every commit 0..=Version was admitted and replayed.
    /// This says nothing about checkpoint, data, DV or CDF payload validity.
    CompleteJsonActionReplay,
    CompleteCheckpointReplay {
        checkpoint_version: u64,
    },
}
#[derive(Clone, Debug)]
pub struct DeltaInspection {
    pub version: u64,
    pub latest_observed_version: u64,
    pub requested_version: Option<u64>,
    pub recipe: DeltaReplayRecipe,
    pub protocol: DeltaProtocol,
    pub metadata: DeltaMetadata,
    pub history: Vec<DeltaCommit>,
    pub active_files: Vec<DeltaFile>,
    pub tombstones: Vec<DeltaTombstone>,
    pub transactions: Vec<DeltaTransaction>,
    /// Latest domainMetadata action per domain, including JSON-tail removal
    /// evidence. This is not a claim that removed domains remain active.
    /// Checkpoint bases contain only non-removed domain state.
    pub domains: Vec<DeltaDomainMetadata>,
    pub referenced_files: Vec<DeltaReference>,
    pub captured_logs: Vec<DeltaCapturedLog>,
    pub last_checkpoint: Option<DeltaCheckpointHint>,
    pub checkpoint_versions: Vec<u64>,
    pub coverage: DeltaCoverage,
    pub rows_unadmitted: Vec<DeltaRowUnadmitted>,
    /// Conservative cumulative allowances, not RSS or allocator measurements.
    pub retained_bytes_upper_bound: u64,
    pub peak_working_bytes_upper_bound: u64,
    pub metadata_source_bytes: u64,
    pub action_count: usize,
}
