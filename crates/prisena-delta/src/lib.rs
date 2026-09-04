//! Revision-bound local and caller-owned ObjectStore Delta Lake inspection.
//!
//! The module interface binds one exact Log Version, retains a bounded
//! format-native evidence arena, freezes the complete provider inventory, and
//! returns only delta-rs's exact
//! [`DeltaScanNext`](deltalake::delta_datafusion::DeltaScanNext) provider. The
//! remote interface accepts only a caller-owned read-only ObjectStore plus an
//! explicit credential-free URL/root prefix; it creates no catalog, credentials,
//! default chain, or storage backend. Neither path substitutes a Parquet
//! ListingTable.

mod local_store;
mod open;
pub mod quick_look;
mod remote;
mod remote_store;

use std::collections::BTreeMap;
use std::fmt::{Display, Formatter};
use std::path::PathBuf;
use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use datafusion::catalog::TableProvider;
use deltalake::DeltaTable;
use serde::Serialize;

use local_store::LocalReadOnlyStore;

pub use open::{open_exact_local, open_selected_local, select_current_local};
pub use remote::{
    DeltaBoundObjectStoreTable, DeltaCurrentObjectStoreOpen, DeltaExactObjectStoreOpen,
    DeltaObjectStoreMemberSubject, DeltaObjectStoreSelection, open_exact_object_store,
    open_selected_object_store, select_current_object_store,
};

const MAX_PAGE_SIZE: usize = 500;

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(transparent)]
pub struct DeltaDecimal(String);

impl DeltaDecimal {
    pub fn from_u64(value: u64) -> Self {
        Self(value.to_string())
    }

    pub fn from_i64(value: i64) -> Self {
        Self(value.to_string())
    }

    pub fn from_u128(value: u128) -> Self {
        Self(value.to_string())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DeltaOpenLimits {
    pub log_artifacts: usize,
    pub log_bytes: u64,
    pub raw_artifact_bytes_each: u64,
    pub action_occurrences: usize,
    pub active_files: usize,
    pub tombstones: usize,
    pub deletion_vectors: usize,
    pub provider_inventory_entries: usize,
    pub provider_inventory_bytes: u64,
    pub retained_bytes: u64,
    pub page_size: usize,
}

impl Default for DeltaOpenLimits {
    fn default() -> Self {
        Self {
            log_artifacts: 20_000,
            log_bytes: 256 * 1024 * 1024,
            raw_artifact_bytes_each: 32 * 1024 * 1024,
            action_occurrences: 1_000_000,
            active_files: 1_000_000,
            tombstones: 1_000_000,
            deletion_vectors: 1_000_000,
            provider_inventory_entries: 2_000_000,
            provider_inventory_bytes: 512 * 1024 * 1024,
            retained_bytes: 512 * 1024 * 1024,
            page_size: 100,
        }
    }
}

#[derive(Clone, Debug)]
pub struct DeltaCurrentLocalOpen {
    pub table_root: PathBuf,
    pub limits: DeltaOpenLimits,
}

impl DeltaCurrentLocalOpen {
    pub fn new(table_root: impl Into<PathBuf>) -> Self {
        Self {
            table_root: table_root.into(),
            limits: DeltaOpenLimits::default(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct DeltaExactLocalOpen {
    pub table_root: PathBuf,
    pub version: u64,
    pub limits: DeltaOpenLimits,
}

impl DeltaExactLocalOpen {
    pub fn new(table_root: impl Into<PathBuf>, version: u64) -> Self {
        Self {
            table_root: table_root.into(),
            version,
            limits: DeltaOpenLimits::default(),
        }
    }
}

/// Opaque native selection consumed by the exact second Open.
#[derive(Debug)]
pub struct DeltaLocalSelection {
    pub(crate) table_root: PathBuf,
    pub(crate) version: u64,
    pub(crate) log_fingerprint: String,
    pub(crate) limits: DeltaOpenLimits,
}

impl DeltaLocalSelection {
    pub fn version(&self) -> DeltaDecimal {
        DeltaDecimal::from_u64(self.version)
    }

    pub fn log_fingerprint(&self) -> &str {
        &self.log_fingerprint
    }
}

#[derive(Debug)]
pub enum DeltaOpenError {
    InvalidLimits(String),
    TableRoot(String),
    LogRead(String),
    LogDecode(String),
    BoundExceeded {
        scope: &'static str,
        observed: DeltaDecimal,
        limit: DeltaDecimal,
    },
    Delta(String),
    UnsupportedReaderFeature(String),
    CatalogManaged,
    VersionMismatch {
        expected: DeltaDecimal,
        actual: DeltaDecimal,
    },
    SelectionDrift {
        selected_fingerprint: String,
        opened_fingerprint: String,
    },
    ReferencedPath {
        scope: &'static str,
        path: String,
        reason: String,
    },
    ProviderInventory(String),
    RetainedMeasurementOverflow,
}

impl Display for DeltaOpenError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidLimits(reason) => write!(formatter, "invalid Delta Open limits: {reason}"),
            Self::TableRoot(reason) => write!(formatter, "invalid Delta table root: {reason}"),
            Self::LogRead(reason) => write!(formatter, "could not read Delta log: {reason}"),
            Self::LogDecode(reason) => write!(formatter, "could not decode Delta log: {reason}"),
            Self::BoundExceeded {
                scope,
                observed,
                limit,
            } => write!(
                formatter,
                "Delta {scope} bound exceeded: observed {}, limit {}",
                observed.as_str(),
                limit.as_str()
            ),
            Self::Delta(reason) => write!(formatter, "Delta reader rejected the table: {reason}"),
            Self::UnsupportedReaderFeature(feature) => {
                write!(formatter, "unsupported Delta reader feature: {feature}")
            }
            Self::CatalogManaged => write!(
                formatter,
                "catalog-managed Delta tables require a catalog authority and cannot be opened by path"
            ),
            Self::VersionMismatch { expected, actual } => write!(
                formatter,
                "Delta reader opened version {}, expected {}",
                actual.as_str(),
                expected.as_str()
            ),
            Self::SelectionDrift {
                selected_fingerprint,
                opened_fingerprint,
            } => write!(
                formatter,
                "Delta log changed between current selection ({selected_fingerprint}) and exact Open ({opened_fingerprint})"
            ),
            Self::ReferencedPath {
                scope,
                path,
                reason,
            } => write!(formatter, "rejected Delta {scope} path {path}: {reason}"),
            Self::ProviderInventory(reason) => {
                write!(
                    formatter,
                    "Delta provider inventory is incomplete: {reason}"
                )
            }
            Self::RetainedMeasurementOverflow => {
                write!(formatter, "Delta retained-resource measurement overflow")
            }
        }
    }
}

impl std::error::Error for DeltaOpenError {}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeltaBoundVersion {
    pub version: DeltaDecimal,
    pub log_fingerprint: String,
    pub table_id: String,
    pub table_name: Option<String>,
    pub created_time_ms: Option<DeltaDecimal>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeltaProtocolEvidence {
    pub min_reader_version: DeltaDecimal,
    pub min_writer_version: DeltaDecimal,
    pub reader_features: Vec<String>,
    pub writer_features: Vec<String>,
    pub raw: serde_json::Value,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeltaMetadataEvidence {
    pub description: Option<String>,
    pub partition_columns: Vec<String>,
    pub configuration: Vec<DeltaKeyValue>,
    pub schema: serde_json::Value,
    pub raw: serde_json::Value,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeltaKeyValue {
    pub key: String,
    pub value: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DeltaCapabilityStatus {
    Available,
    NotPresent,
    Unsupported,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeltaCapabilities {
    pub query: DeltaCapabilityStatus,
    pub deletion_vectors: DeltaCapabilityStatus,
    pub column_mapping: DeltaCapabilityStatus,
    pub change_data_feed: DeltaCapabilityStatus,
    pub catalog_managed: DeltaCapabilityStatus,
}

/// Exact native Change Data Feed leaf available beside, never in place of, the
/// bound snapshot's fixed `data` table.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeltaCdfQualification {
    pub status: DeltaCapabilityStatus,
    pub minimum_version: Option<DeltaDecimal>,
    pub maximum_version: Option<DeltaDecimal>,
    pub registered_as_default_table: bool,
    pub reason: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DeltaCdfRequest {
    pub starting_version: u64,
    pub ending_version: u64,
}

impl DeltaCdfRequest {
    pub fn new(starting_version: u64, ending_version: u64) -> Self {
        Self {
            starting_version,
            ending_version,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DeltaCdfError {
    NotAvailable(DeltaCdfQualification),
    InvalidRange {
        starting_version: DeltaDecimal,
        ending_version: DeltaDecimal,
    },
    UnsupportedStart {
        requested: DeltaDecimal,
        admitted: DeltaDecimal,
    },
    AboveBound {
        requested: DeltaDecimal,
        bound: DeltaDecimal,
    },
    ProviderInventory(String),
    Delta(String),
}

impl Display for DeltaCdfError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotAvailable(qualification) => write!(
                formatter,
                "Delta Change Data Feed is not available: {}",
                qualification
                    .reason
                    .as_deref()
                    .unwrap_or("the exact native scanner was not admitted")
            ),
            Self::InvalidRange {
                starting_version,
                ending_version,
            } => write!(
                formatter,
                "invalid Delta Change Data Feed range {}..={}",
                starting_version.as_str(),
                ending_version.as_str()
            ),
            Self::UnsupportedStart {
                requested,
                admitted,
            } => write!(
                formatter,
                "Delta Change Data Feed start {} is unsupported; the admitted metadata boundary is {}",
                requested.as_str(),
                admitted.as_str()
            ),
            Self::AboveBound { requested, bound } => write!(
                formatter,
                "Delta Change Data Feed end {} exceeds bound version {}",
                requested.as_str(),
                bound.as_str()
            ),
            Self::ProviderInventory(reason) => {
                write!(
                    formatter,
                    "Delta Change Data Feed inventory rejected the read: {reason}"
                )
            }
            Self::Delta(reason) => write!(formatter, "Delta Change Data Feed failed: {reason}"),
        }
    }
}

impl std::error::Error for DeltaCdfError {}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DeltaLogArtifactKind {
    JsonCommit,
    Checkpoint,
    LogCompaction,
    LastCheckpoint,
    Checksum,
    Other,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeltaLogArtifact {
    pub reference: String,
    pub path: String,
    pub kind: DeltaLogArtifactKind,
    pub version: Option<DeltaDecimal>,
    pub observed_bytes: DeltaDecimal,
    pub sha256: String,
    pub raw_encoding: String,
    #[serde(skip)]
    pub retained_raw: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DeltaActionKind {
    Protocol,
    Metadata,
    Add,
    Remove,
    AddCdcFile,
    Transaction,
    CommitInfo,
    DomainMetadata,
    Unknown,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeltaActionOccurrence {
    pub reference: String,
    pub version: DeltaDecimal,
    pub ordinal: DeltaDecimal,
    pub kind: DeltaActionKind,
    pub path: Option<String>,
    pub logical_file_reference: Option<String>,
    pub raw: serde_json::Value,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DeltaActionCoverageStatus {
    JsonComplete,
    CheckpointOccurrencesUnavailable,
    LogCompactionOccurrencesUnavailable,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeltaActionCoverage {
    pub status: DeltaActionCoverageStatus,
    pub json_versions: DeltaDecimal,
    pub checkpoint_artifacts: DeltaDecimal,
    pub reason: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeltaDeletionVectorEvidence {
    pub storage_type: String,
    pub path_or_inline_dv: String,
    pub offset: Option<DeltaDecimal>,
    pub size_in_bytes: DeltaDecimal,
    pub cardinality: DeltaDecimal,
    pub inventory_path: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeltaLogicalFile {
    pub file_reference: String,
    pub path: String,
    pub declared_bytes: DeltaDecimal,
    pub modification_time_ms: DeltaDecimal,
    pub num_records: Option<DeltaDecimal>,
    pub partition_values: serde_json::Value,
    pub statistics: Option<serde_json::Value>,
    pub deletion_vector: Option<DeltaDeletionVectorEvidence>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeltaTombstone {
    pub reference: String,
    pub path: String,
    pub deletion_timestamp_ms: Option<DeltaDecimal>,
    pub data_change: bool,
    pub declared_bytes: Option<DeltaDecimal>,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DeltaInventoryRole {
    Log,
    Data,
    ChangeDataFeed,
    DeletionVector,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum DeltaMemberRole {
    Data,
    ChangeDataFeed,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeltaMemberSubject {
    pub file_reference: String,
    pub canonical_path: PathBuf,
    pub role: DeltaMemberRole,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct DeltaNumericResourceVector {
    pub retained_bytes: u64,
    pub log_artifacts: u64,
    pub action_occurrences: u64,
    pub active_files: u64,
    pub tombstones: u64,
    pub deletion_vectors: u64,
    pub provider_inventory_entries: u64,
    pub provider_inventory_bytes: u64,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct DeltaNumericRetainedAudit {
    pub measured: DeltaNumericResourceVector,
    pub retained_bytes: u64,
    pub witnessed_subjects: u64,
    pub provider_paths: u64,
    pub opaque_handles: u64,
    pub agrees: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeltaProviderInventoryEntry {
    pub reference: String,
    pub path: String,
    pub role: DeltaInventoryRole,
    pub observed_bytes: DeltaDecimal,
    pub revision: DeltaInventoryRevision,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum DeltaInventoryRevision {
    ContentSha256 {
        sha256: String,
    },
    LocalFileStamp {
        modified_nanos: DeltaDecimal,
    },
    ObjectMeta {
        e_tag: Option<String>,
        version: Option<String>,
        content_sha256: Option<String>,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeltaArenaSections {
    pub log_artifacts: String,
    pub action_occurrences: String,
    pub active_files: String,
    pub tombstones: String,
    pub provider_inventory: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeltaArenaRoot {
    pub bound_version: DeltaBoundVersion,
    pub protocol: DeltaProtocolEvidence,
    pub metadata: DeltaMetadataEvidence,
    pub capabilities: DeltaCapabilities,
    pub action_coverage: DeltaActionCoverage,
    pub sections: DeltaArenaSections,
    pub audit: DeltaRetainedAudit,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeltaRetainedAudit {
    pub retained_bytes: DeltaDecimal,
    pub log_artifacts: DeltaDecimal,
    pub action_occurrences: DeltaDecimal,
    pub active_files: DeltaDecimal,
    pub tombstones: DeltaDecimal,
    pub deletion_vectors: DeltaDecimal,
    pub provider_inventory_entries: DeltaDecimal,
    pub provider_inventory_bytes: DeltaDecimal,
    pub read_operations: DeltaDecimal,
    pub distinct_read_paths: DeltaDecimal,
    pub observed_read_bytes: DeltaDecimal,
    pub denied_mutations: DeltaDecimal,
    pub denied_unadmitted_reads: DeltaDecimal,
    pub denied_revision_drifts: DeltaDecimal,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DeltaPageKind {
    LogArtifacts,
    ActionOccurrences,
    ActiveFiles,
    Tombstones,
    ProviderInventory,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeltaPageRequest {
    pub parent_reference: String,
    pub cursor: Option<String>,
    /**
    Where the window starts, when the caller addresses it by position.

    A cursor is opaque and checksum-guarded because it encodes which arena and
    which section it belongs to; a caller cannot mint one, and must not. An
    offset carries no such authority — it is an index into a vector this arena
    already retained, and `resolve_parent` has already decided which vector
    that is — so a caller that knows where it wants to stand can simply say so.
    Without it a reader could only ever walk forward one page at a time, which
    is why the frontend had no Pager.

    Ignored when `cursor` is present: the cursor is the more specific address.
    */
    pub offset: Option<usize>,
    pub limit: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum DeltaPageItem {
    LogArtifact(DeltaLogArtifact),
    ActionOccurrence(DeltaActionOccurrence),
    ActiveFile(DeltaLogicalFile),
    Tombstone(DeltaTombstone),
    ProviderInventory(DeltaProviderInventoryEntry),
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeltaPage {
    pub kind: DeltaPageKind,
    pub items: Vec<DeltaPageItem>,
    /**
    Where this window actually starts, after clamping to what the arena holds.

    Reported rather than left for the caller to remember, because the caller's
    requested offset and the window it got back are not the same number when the
    request ran past the end. A Pager that drew the request would place the
    reader somewhere the rows are not.
    */
    pub offset: DeltaDecimal,
    pub next_cursor: Option<String>,
    pub total_items: DeltaDecimal,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeltaRetainedRawWindow {
    pub artifact_reference: String,
    pub source_encoding: String,
    pub offset: DeltaDecimal,
    pub length: DeltaDecimal,
    pub total_bytes: DeltaDecimal,
    pub data_base64: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DeltaReferenceError {
    UnknownParent,
    ForgedCursor,
    UnknownMember,
    UnknownRawReference,
    InvalidRawWindow,
}

impl Display for DeltaReferenceError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownParent => formatter.write_str("unknown Delta arena parent reference"),
            Self::ForgedCursor => formatter.write_str("forged or stale Delta arena cursor"),
            Self::UnknownMember => formatter.write_str("unknown Delta member File Reference"),
            Self::UnknownRawReference => {
                formatter.write_str("unknown Delta retained raw artifact reference")
            }
            Self::InvalidRawWindow => formatter.write_str("invalid Delta retained raw window"),
        }
    }
}

impl std::error::Error for DeltaReferenceError {}

pub struct DeltaBoundTable {
    pub(crate) table: Arc<DeltaTable>,
    pub(crate) store: LocalReadOnlyStore,
    pub(crate) bound_version: DeltaBoundVersion,
    pub(crate) protocol: DeltaProtocolEvidence,
    pub(crate) metadata: DeltaMetadataEvidence,
    pub(crate) capabilities: DeltaCapabilities,
    pub(crate) action_coverage: DeltaActionCoverage,
    pub(crate) sections: DeltaArenaSections,
    pub(crate) log_artifacts: Vec<DeltaLogArtifact>,
    pub(crate) action_occurrences: Vec<DeltaActionOccurrence>,
    pub(crate) active_files: Vec<DeltaLogicalFile>,
    pub(crate) tombstones: Vec<DeltaTombstone>,
    pub(crate) provider_inventory: Vec<DeltaProviderInventoryEntry>,
    pub(crate) members: BTreeMap<String, DeltaMemberSubject>,
    pub(crate) retained_bytes: u64,
    pub(crate) cdf_qualification: DeltaCdfQualification,
    pub(crate) namespace: String,
    pub(crate) max_page_size: usize,
}

impl DeltaBoundTable {
    pub fn cdf_qualification(&self) -> DeltaCdfQualification {
        self.cdf_qualification.clone()
    }

    /// The two collections one Quick Look Account is projected from
    /// (ADR-0087). Zero source I/O: both were sealed at Open.
    pub fn quick_look_inventory(&self) -> quick_look::DeltaRetainedInventory<'_> {
        quick_look::DeltaRetainedInventory {
            log_artifacts: &self.log_artifacts,
            active_files: &self.active_files,
        }
    }

    /// Build delta-rs's exact native CDF execution plan for the retained,
    /// revision-closed range. This leaf never changes what `provider()`
    /// registers as the fixed current-snapshot `data` table.
    pub async fn cdf_plan(
        &self,
        context: &datafusion::prelude::SessionContext,
        request: DeltaCdfRequest,
    ) -> Result<Arc<dyn datafusion::physical_plan::ExecutionPlan>, DeltaCdfError> {
        if self.cdf_qualification.status != DeltaCapabilityStatus::Available {
            return Err(DeltaCdfError::NotAvailable(self.cdf_qualification.clone()));
        }
        if request.starting_version > request.ending_version {
            return Err(DeltaCdfError::InvalidRange {
                starting_version: DeltaDecimal::from_u64(request.starting_version),
                ending_version: DeltaDecimal::from_u64(request.ending_version),
            });
        }
        let admitted_start = self
            .cdf_qualification
            .minimum_version
            .as_ref()
            .and_then(|value| value.as_str().parse::<u64>().ok())
            .ok_or_else(|| DeltaCdfError::NotAvailable(self.cdf_qualification.clone()))?;
        if request.starting_version != admitted_start {
            return Err(DeltaCdfError::UnsupportedStart {
                requested: DeltaDecimal::from_u64(request.starting_version),
                admitted: DeltaDecimal::from_u64(admitted_start),
            });
        }
        let bound = self
            .bound_version
            .version
            .as_str()
            .parse::<u64>()
            .expect("bound Delta version is internally canonical");
        if request.ending_version > bound {
            return Err(DeltaCdfError::AboveBound {
                requested: DeltaDecimal::from_u64(request.ending_version),
                bound: DeltaDecimal::from_u64(bound),
            });
        }
        self.store
            .validate_frozen_inventory()
            .map_err(DeltaCdfError::ProviderInventory)?;
        self.table
            .as_ref()
            .clone()
            .scan_cdf()
            .with_starting_version(request.starting_version)
            .with_ending_version(request.ending_version)
            .build(&context.state(), None)
            .await
            .map_err(|error| DeltaCdfError::Delta(error.to_string()))
    }

    pub fn validate_provider_inventory(&self) -> Result<(), String> {
        self.store.validate_frozen_inventory()?;
        let audit = self.store.audit();
        if audit.denied_mutations != 0
            || audit.denied_unadmitted_reads != 0
            || audit.denied_revision_drifts != 0
        {
            return Err(format!(
                "Delta read audit contains denied operations: mutations={}, unadmittedReads={}, revisionDrifts={}",
                audit.denied_mutations, audit.denied_unadmitted_reads, audit.denied_revision_drifts
            ));
        }
        Ok(())
    }

    pub fn member_subjects(&self) -> impl Iterator<Item = &DeltaMemberSubject> {
        self.members.values()
    }

    pub fn resolve_member(
        &self,
        file_reference: &str,
    ) -> Result<DeltaMemberSubject, DeltaReferenceError> {
        self.members
            .get(file_reference)
            .cloned()
            .ok_or(DeltaReferenceError::UnknownMember)
    }

    pub fn remeasure_retained_audit(&self) -> Result<DeltaNumericRetainedAudit, DeltaOpenError> {
        let retained_bytes = remeasure_serialized_bytes(self)?;
        let provider_inventory_bytes = guarded_inventory_bytes(&self.provider_inventory)?;
        let measured = DeltaNumericResourceVector {
            retained_bytes,
            log_artifacts: self.log_artifacts.len() as u64,
            action_occurrences: self.action_occurrences.len() as u64,
            active_files: self.active_files.len() as u64,
            tombstones: self.tombstones.len() as u64,
            deletion_vectors: self
                .active_files
                .iter()
                .filter(|file| file.deletion_vector.is_some())
                .count() as u64,
            provider_inventory_entries: self.provider_inventory.len() as u64,
            provider_inventory_bytes,
        };
        Ok(DeltaNumericRetainedAudit {
            measured,
            retained_bytes,
            witnessed_subjects: self.members.len() as u64,
            provider_paths: self.provider_inventory.len() as u64,
            opaque_handles: checked_opaque_handles(measured)?,
            agrees: retained_bytes == self.retained_bytes,
        })
    }

    pub fn root(&self) -> DeltaArenaRoot {
        DeltaArenaRoot {
            bound_version: self.bound_version.clone(),
            protocol: self.protocol.clone(),
            metadata: self.metadata.clone(),
            capabilities: self.capabilities.clone(),
            action_coverage: self.action_coverage.clone(),
            sections: self.sections.clone(),
            audit: self.audit(),
        }
    }

    pub fn retained_raw(
        &self,
        artifact_reference: &str,
        offset: usize,
        length: usize,
    ) -> Result<DeltaRetainedRawWindow, DeltaReferenceError> {
        const MAX_WINDOW: usize = 64 * 1024;
        if length == 0 || length > MAX_WINDOW {
            return Err(DeltaReferenceError::InvalidRawWindow);
        }
        let artifact = self
            .log_artifacts
            .iter()
            .find(|artifact| artifact.reference == artifact_reference)
            .ok_or(DeltaReferenceError::UnknownRawReference)?;
        let decoded;
        let bytes = if artifact.raw_encoding == "base64" {
            decoded = BASE64
                .decode(&artifact.retained_raw)
                .map_err(|_| DeltaReferenceError::InvalidRawWindow)?;
            decoded.as_slice()
        } else {
            artifact.retained_raw.as_bytes()
        };
        let start = offset.min(bytes.len());
        let end = start.saturating_add(length).min(bytes.len());
        Ok(DeltaRetainedRawWindow {
            artifact_reference: artifact_reference.to_owned(),
            source_encoding: artifact.raw_encoding.clone(),
            offset: DeltaDecimal::from_u64(start as u64),
            length: DeltaDecimal::from_u64((end - start) as u64),
            total_bytes: DeltaDecimal::from_u64(bytes.len() as u64),
            data_base64: BASE64.encode(&bytes[start..end]),
        })
    }

    pub fn audit(&self) -> DeltaRetainedAudit {
        let store = self.store.audit();
        let deletion_vectors = self
            .active_files
            .iter()
            .filter(|file| file.deletion_vector.is_some())
            .count();
        let inventory_bytes = self
            .provider_inventory
            .iter()
            .filter(|item| matches!(item.revision, DeltaInventoryRevision::ContentSha256 { .. }))
            .fold(0_u64, |total, item| {
                total.saturating_add(
                    item.observed_bytes
                        .as_str()
                        .parse::<u64>()
                        .unwrap_or(u64::MAX),
                )
            });
        DeltaRetainedAudit {
            retained_bytes: DeltaDecimal::from_u64(self.retained_bytes),
            log_artifacts: DeltaDecimal::from_u64(self.log_artifacts.len() as u64),
            action_occurrences: DeltaDecimal::from_u64(self.action_occurrences.len() as u64),
            active_files: DeltaDecimal::from_u64(self.active_files.len() as u64),
            tombstones: DeltaDecimal::from_u64(self.tombstones.len() as u64),
            deletion_vectors: DeltaDecimal::from_u64(deletion_vectors as u64),
            provider_inventory_entries: DeltaDecimal::from_u64(self.provider_inventory.len() as u64),
            provider_inventory_bytes: DeltaDecimal::from_u64(inventory_bytes),
            read_operations: DeltaDecimal::from_u64(store.read_operations),
            distinct_read_paths: DeltaDecimal::from_u64(store.read_paths.len() as u64),
            observed_read_bytes: DeltaDecimal::from_u64(store.observed_read_bytes),
            denied_mutations: DeltaDecimal::from_u64(store.denied_mutations),
            denied_unadmitted_reads: DeltaDecimal::from_u64(store.denied_unadmitted_reads),
            denied_revision_drifts: DeltaDecimal::from_u64(store.denied_revision_drifts),
        }
    }

    pub async fn provider(
        &self,
    ) -> Result<Arc<dyn TableProvider>, datafusion::error::DataFusionError> {
        let provider = self.table.table_provider().await?;
        if provider
            .downcast_ref::<deltalake::delta_datafusion::DeltaScanNext>()
            .is_none()
        {
            return Err(datafusion::error::DataFusionError::Plan(
                "delta-rs did not return DeltaScanNext for the bound table".to_owned(),
            ));
        }
        Ok(provider)
    }

    pub fn page(&self, request: DeltaPageRequest) -> Result<DeltaPage, DeltaReferenceError> {
        let (kind, total) = self.resolve_parent(&request.parent_reference)?;
        let offset = match request.cursor.as_deref() {
            Some(cursor) => self.decode_cursor(kind, cursor)?,
            None => request.offset.unwrap_or(0),
        };
        let limit = if request.limit == 0 {
            self.max_page_size.min(100)
        } else {
            request.limit.min(self.max_page_size).min(MAX_PAGE_SIZE)
        };
        let start = offset.min(total);
        let end = start.saturating_add(limit).min(total);
        let items = (start..end)
            .map(|index| match kind {
                DeltaPageKind::LogArtifacts => {
                    DeltaPageItem::LogArtifact(self.log_artifacts[index].clone())
                }
                DeltaPageKind::ActionOccurrences => {
                    DeltaPageItem::ActionOccurrence(self.action_occurrences[index].clone())
                }
                DeltaPageKind::ActiveFiles => {
                    DeltaPageItem::ActiveFile(self.active_files[index].clone())
                }
                DeltaPageKind::Tombstones => {
                    DeltaPageItem::Tombstone(self.tombstones[index].clone())
                }
                DeltaPageKind::ProviderInventory => {
                    DeltaPageItem::ProviderInventory(self.provider_inventory[index].clone())
                }
            })
            .collect();
        Ok(DeltaPage {
            kind,
            items,
            offset: DeltaDecimal::from_u64(start as u64),
            next_cursor: (end < total).then(|| self.encode_cursor(kind, end)),
            total_items: DeltaDecimal::from_u64(total as u64),
        })
    }

    fn resolve_parent(&self, parent: &str) -> Result<(DeltaPageKind, usize), DeltaReferenceError> {
        let pairs = [
            (
                &self.sections.log_artifacts,
                DeltaPageKind::LogArtifacts,
                self.log_artifacts.len(),
            ),
            (
                &self.sections.action_occurrences,
                DeltaPageKind::ActionOccurrences,
                self.action_occurrences.len(),
            ),
            (
                &self.sections.active_files,
                DeltaPageKind::ActiveFiles,
                self.active_files.len(),
            ),
            (
                &self.sections.tombstones,
                DeltaPageKind::Tombstones,
                self.tombstones.len(),
            ),
            (
                &self.sections.provider_inventory,
                DeltaPageKind::ProviderInventory,
                self.provider_inventory.len(),
            ),
        ];
        pairs
            .into_iter()
            .find_map(|(reference, kind, total)| (reference == parent).then_some((kind, total)))
            .ok_or(DeltaReferenceError::UnknownParent)
    }

    fn encode_cursor(&self, kind: DeltaPageKind, offset: usize) -> String {
        let body = format!("{}:{kind:?}:{offset}", self.namespace);
        format!("{body}:{:016x}", checksum(body.as_bytes()))
    }

    fn decode_cursor(
        &self,
        kind: DeltaPageKind,
        cursor: &str,
    ) -> Result<usize, DeltaReferenceError> {
        let (body, supplied_checksum) = cursor
            .rsplit_once(':')
            .ok_or(DeltaReferenceError::ForgedCursor)?;
        let expected_body_prefix = format!("{}:{kind:?}:", self.namespace);
        if !body.starts_with(&expected_body_prefix)
            || supplied_checksum != format!("{:016x}", checksum(body.as_bytes()))
        {
            return Err(DeltaReferenceError::ForgedCursor);
        }
        body[expected_body_prefix.len()..]
            .parse()
            .map_err(|_| DeltaReferenceError::ForgedCursor)
    }
}

fn checksum(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf29ce484222325_u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn guarded_inventory_bytes(
    inventory: &[DeltaProviderInventoryEntry],
) -> Result<u64, DeltaOpenError> {
    inventory
        .iter()
        .filter(|entry| {
            matches!(entry.revision, DeltaInventoryRevision::ContentSha256 { .. })
                || matches!(
                    entry.revision,
                    DeltaInventoryRevision::ObjectMeta {
                        content_sha256: Some(_),
                        ..
                    }
                )
        })
        .try_fold(0_u64, |total, entry| {
            let bytes = entry
                .observed_bytes
                .as_str()
                .parse::<u64>()
                .map_err(|_| DeltaOpenError::RetainedMeasurementOverflow)?;
            total
                .checked_add(bytes)
                .ok_or(DeltaOpenError::RetainedMeasurementOverflow)
        })
}

fn checked_opaque_handles(measured: DeltaNumericResourceVector) -> Result<u64, DeltaOpenError> {
    measured
        .log_artifacts
        .checked_add(measured.action_occurrences)
        .and_then(|value| value.checked_add(measured.active_files))
        .and_then(|value| value.checked_add(measured.tombstones))
        .and_then(|value| value.checked_add(measured.provider_inventory_entries))
        .and_then(|value| value.checked_add(5))
        .ok_or(DeltaOpenError::RetainedMeasurementOverflow)
}

fn remeasure_serialized_bytes(table: &DeltaBoundTable) -> Result<u64, DeltaOpenError> {
    let values = [
        serde_json::to_vec(&table.bound_version),
        serde_json::to_vec(&table.protocol),
        serde_json::to_vec(&table.metadata),
        serde_json::to_vec(&table.capabilities),
        serde_json::to_vec(&table.cdf_qualification),
        serde_json::to_vec(&table.action_coverage),
        serde_json::to_vec(&table.log_artifacts),
        serde_json::to_vec(&table.action_occurrences),
        serde_json::to_vec(&table.active_files),
        serde_json::to_vec(&table.tombstones),
        serde_json::to_vec(&table.provider_inventory),
    ];
    let serialized = values.into_iter().try_fold(0_u64, |total, value| {
        let value = value.map_err(|_| DeltaOpenError::RetainedMeasurementOverflow)?;
        total
            .checked_add(u64::try_from(value.len()).unwrap_or(u64::MAX))
            .ok_or(DeltaOpenError::RetainedMeasurementOverflow)
    })?;
    table
        .log_artifacts
        .iter()
        .try_fold(serialized, |total, artifact| {
            total
                .checked_add(u64::try_from(artifact.retained_raw.len()).unwrap_or(u64::MAX))
                .ok_or(DeltaOpenError::RetainedMeasurementOverflow)
        })
}

#[cfg(test)]
mod remote_tests;
#[cfg(test)]
mod tests;
