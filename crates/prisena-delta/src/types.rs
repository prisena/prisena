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
#[derive(Clone, Debug, PartialEq)]
pub struct DeltaJsonValue(Value);
impl DeltaJsonValue {
    pub(crate) fn admitted(value: Value) -> Self {
        Self(value)
    }
    /// An allocation-free JSON null, also useful for native Document fixtures.
    pub fn null() -> Self {
        Self(Value::Null)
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

#[derive(Clone, Debug, PartialEq)]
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
#[derive(Clone, Debug, PartialEq)]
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
    pub added_version: u64,
    pub size: u64,
    pub modification_time: Option<i64>,
    pub data_change: bool,
    pub partition_values: BTreeMap<String, Option<String>>,
    pub deletion_vector: Option<DeltaDeletionVector>,
    pub stats_raw: Option<String>,
    pub stats: Option<DeltaJsonValue>,
    pub declared_records: Option<u64>,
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
}
#[derive(Clone, Debug)]
pub struct DeltaInspection {
    pub version: u64,
    pub latest_observed_version: u64,
    pub requested_version: Option<u64>,
    pub recipe: DeltaJsonRecipe,
    pub protocol: DeltaProtocol,
    pub metadata: DeltaMetadata,
    pub history: Vec<DeltaCommit>,
    pub active_files: Vec<DeltaFile>,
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
