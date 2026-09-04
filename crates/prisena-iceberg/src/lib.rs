//! Revision-bound Apache Iceberg inspection over native local or caller-owned
//! remote authority.
//!
//! The module interface deliberately starts from one explicitly named metadata
//! JSON file and one caller-expected Snapshot ID. It never enumerates an
//! Iceberg metadata directory and never guesses which metadata file is latest.
//! Open validates the complete v1/v2 manifest graph under one authorized local
//! root before publishing an immutable [`IcebergTable`]. Structure routes are
//! projections over that retained arena and perform no source I/O.
//!
//! Remote Open accepts one explicit metadata object and byte value plus a
//! narrow revision-aware store, an authorized prefix, and an exact positive /
//! negative object closure. It performs no catalog lookup, listing, credential
//! construction, or payload scan. Its second exact Open and Query guard both
//! revalidate that caller-owned closure.
//!
//! Query uses the exact static-Snapshot provider selected by ADR-0084. The
//! provider is built from the already-retained metadata bytes and a frozen,
//! caller-owned local storage inventory; it never refreshes through a catalog
//! and never substitutes a plain file listing for Iceberg delete semantics.

mod local;
mod query;
pub mod quick_look;
mod remote;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{Display, Formatter};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use iceberg::spec::{
    DataContentType, DataFile, DataFileFormat, FormatVersion, Literal, Manifest, ManifestList,
    ManifestStatus, PrimitiveLiteral, Schema, Snapshot, TableMetadata,
};
use serde::Serialize;
use sha2::{Digest, Sha256};
use url::Url;

use local::{IcebergLocalReadError, IcebergLocalRoot};

pub use query::{
    IcebergProviderInventory, IcebergQueryAudit, IcebergQueryError, IcebergQueryProvider,
};
pub use remote::{
    IcebergCurrentRemoteOpen, IcebergRemoteAbsence, IcebergRemoteActiveMemberSubject,
    IcebergRemoteClosureResourceVector, IcebergRemoteClosureRetainedAudit, IcebergRemoteMemberFile,
    IcebergRemoteObject, IcebergRemoteObservation, IcebergRemoteRead, IcebergRemoteSelection,
    IcebergRemoteStageOpen, IcebergRemoteStageSelection, IcebergRemoteStore,
    IcebergRemoteStoreError, IcebergStagedRemoteOpen, is_remote_iceberg_metadata_candidate,
};

const ICEBERG_PROVIDER_REVISION: &str = "1203f2c43166fbc3c0b28114aaec8a927e2a706e";
const MAX_PAGE_SIZE: usize = 256;
const MAX_RETAINED_WINDOW_BYTES: usize = 64 * 1024;
static NEXT_NAMESPACE: AtomicU64 = AtomicU64::new(1);

/// Safety and retained-resource ceilings for one local Open.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct IcebergOpenLimits {
    pub metadata_bytes: u64,
    pub manifest_list_bytes: u64,
    pub manifest_bytes_each: u64,
    pub total_manifest_bytes: u64,
    pub manifest_count: usize,
    pub entry_count: usize,
    pub schema_fields: usize,
    pub partition_specs: usize,
    pub partition_spec_fields: usize,
    pub sort_orders: usize,
    pub sort_fields: usize,
    pub snapshot_summary_entries: usize,
}

impl Default for IcebergOpenLimits {
    fn default() -> Self {
        Self {
            metadata_bytes: 8 * 1024 * 1024,
            manifest_list_bytes: 32 * 1024 * 1024,
            manifest_bytes_each: 64 * 1024 * 1024,
            total_manifest_bytes: 256 * 1024 * 1024,
            manifest_count: 16_384,
            entry_count: 1_000_000,
            schema_fields: 100_000,
            partition_specs: 10_000,
            partition_spec_fields: 100_000,
            sort_orders: 10_000,
            sort_fields: 100_000,
            snapshot_summary_entries: 10_000,
        }
    }
}

/// Exact local authority and revision selection supplied by native core.
#[derive(Clone, Debug)]
pub struct IcebergLocalOpen {
    pub authorized_root: PathBuf,
    pub metadata_json: PathBuf,
    pub expected_snapshot_id: i64,
    pub limits: IcebergOpenLimits,
}

/// Native current-Snapshot selection for one explicitly picked metadata JSON.
///
/// This request contains no Snapshot ID. Selection reads only this exact file;
/// it never lists the containing metadata directory.
#[derive(Clone, Debug)]
pub struct IcebergCurrentLocalOpen {
    pub authorized_root: PathBuf,
    pub metadata_json: PathBuf,
    pub limits: IcebergOpenLimits,
}

impl IcebergCurrentLocalOpen {
    pub fn new(authorized_root: impl Into<PathBuf>, metadata_json: impl Into<PathBuf>) -> Self {
        Self {
            authorized_root: authorized_root.into(),
            metadata_json: metadata_json.into(),
            limits: IcebergOpenLimits::default(),
        }
    }
}

/// Opaque native selection retained between metadata preflight and exact Open.
///
/// Its fields are private so neither core nor a serialized caller can replace
/// the selected Snapshot ID or metadata revision. Consuming it performs a
/// second bounded read and rejects any current-Snapshot or metadata drift.
#[derive(Debug)]
pub struct IcebergLocalSelection {
    authorized_root: PathBuf,
    metadata_json: PathBuf,
    selected_snapshot_id: i64,
    metadata_sha256: String,
    limits: IcebergOpenLimits,
}

impl IcebergLocalSelection {
    pub fn selected_snapshot_id(&self) -> i64 {
        self.selected_snapshot_id
    }

    pub fn metadata_sha256(&self) -> &str {
        &self.metadata_sha256
    }
}

impl IcebergLocalOpen {
    pub fn new(
        authorized_root: impl Into<PathBuf>,
        metadata_json: impl Into<PathBuf>,
        expected_snapshot_id: i64,
    ) -> Self {
        Self {
            authorized_root: authorized_root.into(),
            metadata_json: metadata_json.into(),
            expected_snapshot_id,
            limits: IcebergOpenLimits::default(),
        }
    }
}

#[derive(Debug)]
pub enum IcebergOpenError {
    InvalidLimits(String),
    AuthorizedRoot(String),
    MetadataLocation(String),
    Read {
        scope: &'static str,
        location: String,
        reason: String,
    },
    BoundExceeded {
        scope: &'static str,
        observed: u64,
        limit: u64,
    },
    MetadataDecode(String),
    UnsupportedV3,
    MissingCurrentSnapshot,
    SnapshotMismatch {
        expected: i64,
        actual: i64,
    },
    MainReferenceMismatch {
        current: i64,
        main: i64,
    },
    EncryptionUnsupported {
        scope: &'static str,
    },
    ReferencedLocation {
        scope: &'static str,
        location: String,
        reason: String,
    },
    ManifestListDecode(String),
    ManifestDecode {
        manifest: String,
        reason: String,
    },
    ManifestContract {
        manifest: String,
        reason: String,
    },
    ConflictingIdentity {
        location: String,
    },
    MetadataRevisionMismatch {
        selected_sha256: String,
        opened_sha256: String,
    },
    RemoteAuthority(String),
    RemoteClosure(String),
    RemoteStore {
        location: String,
        reason: String,
    },
    RemoteRevision {
        location: String,
        expected: String,
        observed: String,
    },
    RemoteAbsenceChanged {
        location: String,
    },
    RetainedMeasurementOverflow,
}

impl Display for IcebergOpenError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidLimits(reason) => write!(f, "invalid Iceberg Open limits: {reason}"),
            Self::AuthorizedRoot(reason) => write!(f, "invalid authorized root: {reason}"),
            Self::MetadataLocation(reason) => write!(f, "invalid metadata JSON location: {reason}"),
            Self::Read {
                scope,
                location,
                reason,
            } => write!(f, "failed to read {scope} at {location}: {reason}"),
            Self::BoundExceeded {
                scope,
                observed,
                limit,
            } => write!(
                f,
                "{scope} bound exceeded: observed {observed}, limit {limit}"
            ),
            Self::MetadataDecode(reason) => write!(f, "invalid Iceberg metadata JSON: {reason}"),
            Self::UnsupportedV3 => write!(
                f,
                "Iceberg v3 is rejected until deletion vectors are captured and applied by the exact query reader"
            ),
            Self::MissingCurrentSnapshot => write!(f, "metadata has no current Snapshot"),
            Self::SnapshotMismatch { expected, actual } => write!(
                f,
                "metadata current Snapshot {actual} does not match expected Snapshot {expected}"
            ),
            Self::MainReferenceMismatch { current, main } => write!(
                f,
                "metadata current Snapshot {current} does not match main reference Snapshot {main}"
            ),
            Self::EncryptionUnsupported { scope } => {
                write!(
                    f,
                    "encrypted {scope} is not admitted by the local Iceberg slice"
                )
            }
            Self::ReferencedLocation {
                scope,
                location,
                reason,
            } => write!(f, "rejected {scope} location {location}: {reason}"),
            Self::ManifestListDecode(reason) => {
                write!(f, "failed to decode the bound manifest list: {reason}")
            }
            Self::ManifestDecode { manifest, reason } => {
                write!(f, "failed to decode Manifest {manifest}: {reason}")
            }
            Self::ManifestContract { manifest, reason } => {
                write!(
                    f,
                    "Manifest {manifest} violates the bound table contract: {reason}"
                )
            }
            Self::ConflictingIdentity { location } => {
                write!(f, "conflicting Iceberg file declarations for {location}")
            }
            Self::MetadataRevisionMismatch {
                selected_sha256,
                opened_sha256,
            } => write!(
                f,
                "metadata JSON changed between selection ({selected_sha256}) and exact Open ({opened_sha256})"
            ),
            Self::RemoteAuthority(reason) => {
                write!(f, "invalid Iceberg remote authority: {reason}")
            }
            Self::RemoteClosure(reason) => {
                write!(f, "invalid Iceberg remote object closure: {reason}")
            }
            Self::RemoteStore { location, reason } => {
                write!(f, "Iceberg remote read failed at {location}: {reason}")
            }
            Self::RemoteRevision {
                location,
                expected,
                observed,
            } => write!(
                f,
                "Iceberg remote object revision changed at {location}: expected {expected}, observed {observed}"
            ),
            Self::RemoteAbsenceChanged { location } => write!(
                f,
                "Iceberg remote path expected to remain absent is now present: {location}"
            ),
            Self::RetainedMeasurementOverflow => {
                write!(f, "Iceberg retained-resource measurement overflow")
            }
        }
    }
}

impl std::error::Error for IcebergOpenError {}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IcebergBoundSnapshot {
    pub metadata_sha256: String,
    pub table_uuid: String,
    pub reference: String,
    pub snapshot_id: String,
    pub parent_snapshot_id: Option<String>,
    pub sequence_number: String,
    pub timestamp_ms: String,
    pub schema_id: i32,
    pub manifest_list_location: String,
    pub operation: String,
    pub summary_entries: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IcebergKeyValue {
    pub key: String,
    pub value: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IcebergSchemaSummary {
    pub schema_id: i32,
    pub field_count: String,
    pub identifier_field_count: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IcebergSchemaField {
    pub field_id: i32,
    pub name: String,
    pub required: bool,
    pub field_type: serde_json::Value,
    pub doc: Option<String>,
    pub identifier: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IcebergPartitionSpecEvidence {
    pub spec_id: i32,
    pub is_default: bool,
    pub fields: Vec<IcebergPartitionField>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IcebergPartitionField {
    pub source_id: i32,
    pub field_id: i32,
    pub name: String,
    pub transform: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IcebergSortOrderEvidence {
    pub order_id: String,
    pub is_default: bool,
    pub fields: Vec<IcebergSortField>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IcebergSortField {
    pub source_id: i32,
    pub transform: String,
    pub direction: String,
    pub null_order: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(
    tag = "status",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum IcebergQueryAvailability {
    Available {
        provider_revision: String,
        workspace_datafusion: String,
        exact_snapshot: bool,
        position_deletes: bool,
        equality_deletes: bool,
    },
    Disabled {
        code: String,
        reason: String,
    },
}

impl IcebergQueryAvailability {
    fn for_members(identities: &[IdentityArena]) -> Self {
        let unsupported = identities
            .iter()
            .filter_map(IdentityArena::active_format)
            .find(|format| **format != IcebergMemberFormat::Parquet);
        if let Some(member_format) = unsupported {
            let format = match member_format {
                IcebergMemberFormat::Parquet => "Parquet",
                IcebergMemberFormat::Orc => "ORC",
                IcebergMemberFormat::Avro => "Avro",
                IcebergMemberFormat::Puffin => "Puffin",
            };
            return Self::Disabled {
                code: "icebergNonParquetQueryUnsupported".to_owned(),
                reason: format!(
                    "the bound Snapshot contains an active {format} member; this Iceberg Query slice admits only Parquet data and delete files"
                ),
            };
        }
        Self::Available {
            provider_revision: ICEBERG_PROVIDER_REVISION.to_owned(),
            workspace_datafusion: "54.1.0".to_owned(),
            exact_snapshot: true,
            position_deletes: true,
            equality_deletes: true,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IcebergOverview {
    pub format_version: u8,
    pub metadata_location: String,
    pub table_location: String,
    pub bound_snapshot: IcebergBoundSnapshot,
    pub manifest_occurrences: String,
    pub manifest_artifacts: String,
    pub manifest_entries: String,
    pub file_identities: String,
    pub active_data_files: String,
    pub active_delete_files: String,
    pub query: IcebergQueryAvailability,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IcebergRevisionRoot {
    pub bound_snapshot: IcebergBoundSnapshot,
    pub selected_schema: IcebergSchemaSummary,
    pub partition_spec_count: String,
    pub sort_order_count: String,
    pub sections: Vec<IcebergSectionSummary>,
    pub retained_value_count: String,
    pub query: IcebergQueryAvailability,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IcebergSectionSummary {
    pub kind: IcebergPageKind,
    pub count: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum IcebergPageKind {
    SnapshotSummary,
    SchemaFields,
    PartitionSpecs,
    SortOrders,
    ManifestOccurrences,
    ManifestArtifacts,
    ManifestEntries,
    FileIdentities,
    RetainedValues,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IcebergPageRequest {
    pub kind: IcebergPageKind,
    pub parent_ref: Option<String>,
    pub offset: usize,
    pub limit: usize,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IcebergPage {
    pub kind: IcebergPageKind,
    pub parent_ref: Option<String>,
    pub offset: String,
    pub next_offset: Option<String>,
    pub total: String,
    pub items: Vec<IcebergPageItem>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum IcebergPageItem {
    SnapshotSummary(IcebergKeyValue),
    SchemaField(IcebergSchemaField),
    PartitionSpec(IcebergPartitionSpecEvidence),
    SortOrder(IcebergSortOrderEvidence),
    ManifestOccurrence(IcebergManifestOccurrence),
    ManifestArtifact(IcebergManifestArtifact),
    ManifestEntry(IcebergManifestEntry),
    FileIdentity(IcebergFileIdentity),
    RetainedValue(IcebergRetainedValueSummary),
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IcebergManifestOccurrence {
    pub occurrence_ref: String,
    pub ordinal: String,
    pub manifest_ref: String,
    pub manifest_location: String,
    pub manifest_length: String,
    pub partition_spec_id: i32,
    pub content: String,
    pub sequence_number: String,
    pub min_sequence_number: String,
    pub added_snapshot_id: String,
    pub added_files_count: Option<String>,
    pub existing_files_count: Option<String>,
    pub deleted_files_count: Option<String>,
    pub added_rows_count: Option<String>,
    pub existing_rows_count: Option<String>,
    pub deleted_rows_count: Option<String>,
    pub partitions: Vec<IcebergManifestPartitionSummary>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IcebergManifestPartitionSummary {
    pub ordinal: String,
    pub contains_null: bool,
    pub contains_nan: Option<bool>,
    pub lower_bound_base64: Option<String>,
    pub upper_bound_base64: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IcebergManifestArtifact {
    pub manifest_ref: String,
    pub manifest_location: String,
    pub sha256: String,
    pub byte_length: String,
    pub schema_id: i32,
    pub partition_spec_id: i32,
    pub content: String,
    pub entry_count: String,
    pub retained_value_ref: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IcebergManifestEntry {
    pub entry_ref: String,
    pub manifest_ref: String,
    pub ordinal: String,
    pub status: String,
    pub snapshot_id: Option<String>,
    pub sequence_number: Option<String>,
    pub file_sequence_number: Option<String>,
    pub file_identity_ref: String,
    pub content: String,
    pub file_format: String,
    pub record_count: String,
    pub file_size_in_bytes: String,
    pub partition: Vec<IcebergPartitionValue>,
    pub metrics: IcebergMetricSummary,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IcebergPartitionValue {
    pub field_id: i32,
    pub name: String,
    pub value: IcebergTypedValue,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum IcebergTypedValue {
    Null,
    Boolean(bool),
    Decimal(String),
    Float(String),
    Text(String),
    BinaryBase64(String),
    AboveMax,
    BelowMin,
    Unsupported(String),
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IcebergMetricSummary {
    pub column_sizes: Vec<IcebergColumnCount>,
    pub value_counts: Vec<IcebergColumnCount>,
    pub null_value_counts: Vec<IcebergColumnCount>,
    pub nan_value_counts: Vec<IcebergColumnCount>,
    pub lower_bounds: Vec<IcebergColumnBound>,
    pub upper_bounds: Vec<IcebergColumnBound>,
    pub split_offsets: Vec<String>,
    pub equality_ids: Vec<i32>,
    pub sort_order_id: Option<i32>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IcebergColumnCount {
    pub field_id: i32,
    pub count: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IcebergColumnBound {
    pub field_id: i32,
    pub bytes_base64: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IcebergFileIdentity {
    pub file_identity_ref: String,
    pub file_ref: Option<String>,
    pub location: String,
    pub content: String,
    pub file_format: String,
    pub membership: String,
    pub live_occurrences: String,
    pub deleted_occurrences: String,
    pub record_count: String,
    pub file_size_in_bytes: String,
    pub referenced_data_file: Option<String>,
    pub content_offset: Option<String>,
    pub content_size_in_bytes: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IcebergRetainedValueSummary {
    pub value_ref: String,
    pub label: String,
    pub media_type: String,
    pub byte_length: String,
    pub sha256: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IcebergRetainedValueRequest {
    pub value_ref: String,
    pub offset: usize,
    pub length: usize,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IcebergRetainedValueWindow {
    pub value_ref: String,
    pub label: String,
    pub media_type: String,
    pub offset: String,
    pub next_offset: Option<String>,
    pub total_bytes: String,
    pub bytes_base64: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IcebergResourceVector {
    pub metadata_bytes: String,
    pub manifest_list_bytes: String,
    pub manifest_bytes: String,
    pub manifest_occurrences: String,
    pub manifest_artifacts: String,
    pub manifest_entries: String,
    pub file_identities: String,
    pub active_file_references: String,
    pub retained_values: String,
    pub snapshot_summary_entries: String,
    pub schema_fields: String,
    pub partition_specs: String,
    pub partition_spec_fields: String,
    pub sort_orders: String,
    pub sort_fields: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IcebergRetainedAudit {
    pub status: String,
    pub recorded: IcebergResourceVector,
    pub measured: IcebergResourceVector,
}

/// Numeric retained resources for native capture sealing. No field is derived
/// by parsing a serialized projection.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct IcebergNumericResourceVector {
    pub metadata_bytes: u64,
    pub manifest_list_bytes: u64,
    pub manifest_bytes: u64,
    pub manifest_occurrences: u64,
    pub manifest_artifacts: u64,
    pub manifest_entries: u64,
    pub file_identities: u64,
    pub active_file_references: u64,
    pub retained_values: u64,
    pub snapshot_summary_entries: u64,
    pub schema_fields: u64,
    pub partition_specs: u64,
    pub partition_spec_fields: u64,
    pub sort_orders: u64,
    pub sort_fields: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct IcebergNumericRetainedAudit {
    pub agrees: bool,
    pub recorded: IcebergNumericResourceVector,
    pub measured: IcebergNumericResourceVector,
    pub retained_bytes: u64,
    pub witnessed_subjects: u64,
    pub provider_paths: u64,
    pub opaque_handles: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum IcebergMemberContent {
    Data,
    PositionDeletes,
    EqualityDeletes,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum IcebergMemberFormat {
    Parquet,
    Orc,
    Avro,
    Puffin,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IcebergMemberFile {
    pub canonical_path: PathBuf,
    pub content: IcebergMemberContent,
    pub format: IcebergMemberFormat,
}

/// One complete live subject inventory item for core leaf capture and later
/// exact-provider qualification. The iterator exposing these items walks only
/// the already-retained arena and performs no source I/O.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IcebergActiveMemberSubject {
    pub file_ref: String,
    pub file_identity_ref: String,
    pub member: IcebergMemberFile,
    pub record_count: u64,
    pub file_size_in_bytes: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum IcebergLookupError {
    UnknownReference,
    ParentRequired,
    ParentNotAllowed,
    InvalidPageSize,
    InvalidWindow,
}

impl Display for IcebergLookupError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownReference => write!(f, "unknown or stale Iceberg reference"),
            Self::ParentRequired => write!(f, "this Iceberg page requires a parent reference"),
            Self::ParentNotAllowed => {
                write!(f, "this Iceberg page does not accept a parent reference")
            }
            Self::InvalidPageSize => {
                write!(f, "Iceberg page size must be between 1 and {MAX_PAGE_SIZE}")
            }
            Self::InvalidWindow => write!(
                f,
                "retained value window length must be between 1 and {MAX_RETAINED_WINDOW_BYTES}"
            ),
        }
    }
}

impl std::error::Error for IcebergLookupError {}

#[derive(Clone)]
pub struct IcebergTable {
    arena: Arc<IcebergArena>,
}

struct IcebergArena {
    local_root: Option<Arc<IcebergLocalRoot>>,
    metadata_path: PathBuf,
    manifest_list_path: PathBuf,
    overview: IcebergOverview,
    root: IcebergRevisionRoot,
    snapshot_summary: Vec<IcebergKeyValue>,
    schema_fields: Vec<IcebergSchemaField>,
    partition_specs: Vec<IcebergPartitionSpecEvidence>,
    sort_orders: Vec<IcebergSortOrderEvidence>,
    occurrences: Vec<IcebergManifestOccurrence>,
    artifacts: Vec<ArtifactArena>,
    entries: Vec<IcebergManifestEntry>,
    identities: Vec<IdentityArena>,
    retained_values: Vec<RetainedValue>,
    recorded: MeasuredResources,
    remote_source: Option<Arc<remote::IcebergRemoteArenaSource>>,
}

struct ArtifactArena {
    canonical_path: PathBuf,
    remote_location: Option<String>,
    evidence: IcebergManifestArtifact,
    entry_indices: Vec<usize>,
    listed_contract: iceberg::spec::ManifestFile,
}

struct IdentityArena {
    evidence: IcebergFileIdentity,
    subject: Option<IcebergActiveMemberSubject>,
    remote_subject: Option<IcebergRemoteActiveMemberSubject>,
}

impl IdentityArena {
    fn is_active(&self) -> bool {
        self.subject.is_some() || self.remote_subject.is_some()
    }

    fn active_format(&self) -> Option<&IcebergMemberFormat> {
        self.subject
            .as_ref()
            .map(|subject| &subject.member.format)
            .or_else(|| {
                self.remote_subject
                    .as_ref()
                    .map(|subject| &subject.member.format)
            })
    }
}

struct RetainedValue {
    summary: IcebergRetainedValueSummary,
    bytes: Arc<[u8]>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct MeasuredResources {
    metadata_bytes: u64,
    manifest_list_bytes: u64,
    manifest_bytes: u64,
    manifest_occurrences: usize,
    manifest_artifacts: usize,
    manifest_entries: usize,
    file_identities: usize,
    active_file_references: usize,
    retained_values: usize,
    snapshot_summary_entries: usize,
    schema_fields: usize,
    partition_specs: usize,
    partition_spec_fields: usize,
    sort_orders: usize,
    sort_fields: usize,
}

#[derive(Clone, Copy)]
struct EvidenceCounts {
    snapshot_summary_entries: usize,
    schema_fields: usize,
    partition_specs: usize,
    partition_spec_fields: usize,
    sort_orders: usize,
    sort_fields: usize,
    manifest_occurrences: usize,
    manifest_artifacts: usize,
    manifest_entries: usize,
    file_identities: usize,
    active_file_references: usize,
}

impl IcebergTable {
    /// Select the current Snapshot from one explicit metadata JSON without
    /// following its manifest graph. The returned selection is native-only and
    /// cannot be forged through its public interface.
    pub fn select_current_local(
        request: IcebergCurrentLocalOpen,
    ) -> Result<IcebergLocalSelection, IcebergOpenError> {
        let preflight = preflight_local_metadata(
            &request.authorized_root,
            &request.metadata_json,
            request.limits,
        )?;
        Ok(IcebergLocalSelection {
            authorized_root: request.authorized_root,
            metadata_json: preflight.metadata_path,
            selected_snapshot_id: preflight.snapshot_id,
            metadata_sha256: preflight.metadata_sha256,
            limits: request.limits,
        })
    }

    /// Complete an earlier native selection. This deliberately rereads the
    /// explicit metadata JSON and checks both the selected Snapshot ID and raw
    pub fn open_selected_local(selection: IcebergLocalSelection) -> Result<Self, IcebergOpenError> {
        Self::open_local_internal(
            IcebergLocalOpen {
                authorized_root: selection.authorized_root,
                metadata_json: selection.metadata_json,
                expected_snapshot_id: selection.selected_snapshot_id,
                limits: selection.limits,
            },
            Some(&selection.metadata_sha256),
        )
    }

    /// Native picker route: preflight one explicit metadata JSON, select its
    /// current Snapshot, then reopen exactly that revision. No caller supplies
    /// a Snapshot ID and no metadata directory is enumerated.
    pub fn open_current_local(request: IcebergCurrentLocalOpen) -> Result<Self, IcebergOpenError> {
        let selection = Self::select_current_local(request)?;
        Self::open_selected_local(selection)
    }

    /// Open one exact local Iceberg metadata JSON and retain its complete v1/v2
    /// manifest graph. Publication happens only after every live member path is
    /// authorized and the retained account remeasures successfully.
    pub fn open_local(request: IcebergLocalOpen) -> Result<Self, IcebergOpenError> {
        Self::open_local_internal(request, None)
    }

    fn open_local_internal(
        request: IcebergLocalOpen,
        expected_metadata_sha256: Option<&str>,
    ) -> Result<Self, IcebergOpenError> {
        let preflight = preflight_local_metadata(
            &request.authorized_root,
            &request.metadata_json,
            request.limits,
        )?;
        let LocalMetadataPreflight {
            root: local_root,
            metadata_path,
            metadata_raw,
            metadata,
            snapshot_id: _,
            metadata_sha256,
        } = preflight;
        let snapshot = metadata
            .current_snapshot()
            .expect("preflight requires a current Snapshot");
        if snapshot.snapshot_id() != request.expected_snapshot_id {
            return Err(IcebergOpenError::SnapshotMismatch {
                expected: request.expected_snapshot_id,
                actual: snapshot.snapshot_id(),
            });
        }
        if let Some(selected_sha256) = expected_metadata_sha256
            && selected_sha256 != metadata_sha256
        {
            return Err(IcebergOpenError::MetadataRevisionMismatch {
                selected_sha256: selected_sha256.to_owned(),
                opened_sha256: metadata_sha256,
            });
        }
        if let Some(main) = metadata.snapshot_for_ref("main")
            && main.snapshot_id() != snapshot.snapshot_id()
        {
            return Err(IcebergOpenError::MainReferenceMismatch {
                current: snapshot.snapshot_id(),
                main: main.snapshot_id(),
            });
        }
        if snapshot.encryption_key_id().is_some() {
            return Err(IcebergOpenError::EncryptionUnsupported {
                scope: "manifest list",
            });
        }

        let selected_schema = snapshot
            .schema(&metadata)
            .map_err(|error| IcebergOpenError::MetadataDecode(error.to_string()))?;
        if snapshot.summary().additional_properties.len() > request.limits.snapshot_summary_entries
        {
            return Err(IcebergOpenError::BoundExceeded {
                scope: "Snapshot summary entry count",
                observed: usize_to_u64(snapshot.summary().additional_properties.len())?,
                limit: usize_to_u64(request.limits.snapshot_summary_entries)?,
            });
        }
        let (bound_snapshot, snapshot_summary) = bound_snapshot(
            snapshot,
            metadata.uuid().to_string(),
            metadata_sha256,
            &selected_schema,
        );
        let (schema_evidence, schema_fields) =
            schema_evidence(&selected_schema, request.limits.schema_fields)?;
        let partition_spec_count = metadata.partition_specs_iter().len();
        if partition_spec_count > request.limits.partition_specs {
            return Err(IcebergOpenError::BoundExceeded {
                scope: "partition spec count",
                observed: usize_to_u64(partition_spec_count)?,
                limit: usize_to_u64(request.limits.partition_specs)?,
            });
        }
        let partition_field_count =
            metadata
                .partition_specs_iter()
                .try_fold(0_usize, |total, spec| {
                    total
                        .checked_add(spec.fields().len())
                        .ok_or(IcebergOpenError::RetainedMeasurementOverflow)
                })?;
        if partition_field_count > request.limits.partition_spec_fields {
            return Err(IcebergOpenError::BoundExceeded {
                scope: "partition spec field count",
                observed: usize_to_u64(partition_field_count)?,
                limit: usize_to_u64(request.limits.partition_spec_fields)?,
            });
        }
        let mut partition_specs = metadata
            .partition_specs_iter()
            .map(|spec| IcebergPartitionSpecEvidence {
                spec_id: spec.spec_id(),
                is_default: spec.spec_id() == metadata.default_partition_spec_id(),
                fields: spec
                    .fields()
                    .iter()
                    .map(|field| IcebergPartitionField {
                        source_id: field.source_id,
                        field_id: field.field_id,
                        name: field.name.clone(),
                        transform: field.transform.to_string(),
                    })
                    .collect(),
            })
            .collect::<Vec<_>>();
        partition_specs.sort_by_key(|spec| spec.spec_id);
        let sort_order_count = metadata.sort_orders_iter().len();
        if sort_order_count > request.limits.sort_orders {
            return Err(IcebergOpenError::BoundExceeded {
                scope: "sort order count",
                observed: usize_to_u64(sort_order_count)?,
                limit: usize_to_u64(request.limits.sort_orders)?,
            });
        }
        let sort_field_count = metadata
            .sort_orders_iter()
            .try_fold(0_usize, |total, order| {
                total
                    .checked_add(order.fields.len())
                    .ok_or(IcebergOpenError::RetainedMeasurementOverflow)
            })?;
        if sort_field_count > request.limits.sort_fields {
            return Err(IcebergOpenError::BoundExceeded {
                scope: "sort field count",
                observed: usize_to_u64(sort_field_count)?,
                limit: usize_to_u64(request.limits.sort_fields)?,
            });
        }
        let mut sort_orders = metadata
            .sort_orders_iter()
            .map(|order| IcebergSortOrderEvidence {
                order_id: order.order_id.to_string(),
                is_default: order.order_id == metadata.default_sort_order_id(),
                fields: order
                    .fields
                    .iter()
                    .map(|field| IcebergSortField {
                        source_id: field.source_id,
                        transform: field.transform.to_string(),
                        direction: field.direction.to_string(),
                        null_order: field.null_order.to_string(),
                    })
                    .collect(),
            })
            .collect::<Vec<_>>();
        sort_orders.sort_by_key(|order| {
            order
                .order_id
                .parse::<i64>()
                .expect("Iceberg SortOrder ID projection is canonical decimal")
        });

        let namespace = make_namespace(metadata.uuid().to_string().as_str(), &metadata_raw);
        let manifest_list_path =
            authorize_existing_reference(&local_root, snapshot.manifest_list(), "manifest list")?;
        let manifest_list_raw = read_bounded(
            &local_root,
            &manifest_list_path,
            request.limits.manifest_list_bytes,
            "manifest list",
        )?;
        let manifest_list =
            ManifestList::parse_with_version(&manifest_list_raw, metadata.format_version())
                .map_err(|error| IcebergOpenError::ManifestListDecode(error.to_string()))?;
        if manifest_list.entries().len() > request.limits.manifest_count {
            return Err(IcebergOpenError::BoundExceeded {
                scope: "manifest occurrence count",
                observed: usize_to_u64(manifest_list.entries().len())?,
                limit: usize_to_u64(request.limits.manifest_count)?,
            });
        }

        let mut retained_values = Vec::new();
        let metadata_value_ref = value_ref(&namespace, retained_values.len());
        retained_values.push(retained_value(
            metadata_value_ref,
            "metadata JSON",
            "application/json",
            metadata_raw,
        ));
        let manifest_list_value_ref = value_ref(&namespace, retained_values.len());
        retained_values.push(retained_value(
            manifest_list_value_ref,
            "manifest list Avro",
            "application/avro",
            manifest_list_raw,
        ));

        let mut occurrences = Vec::with_capacity(manifest_list.entries().len());
        let mut artifact_by_path = BTreeMap::<PathBuf, usize>::new();
        let mut artifacts = Vec::<ArtifactArena>::new();
        let mut entries = Vec::<IcebergManifestEntry>::new();
        let mut identities = BTreeMap::<String, IdentityBuild>::new();
        let mut total_manifest_bytes = 0_u64;

        for (occurrence_index, manifest_file) in manifest_list.entries().iter().enumerate() {
            if manifest_file.key_metadata.is_some() {
                return Err(IcebergOpenError::EncryptionUnsupported { scope: "Manifest" });
            }
            let manifest_path = authorize_existing_reference(
                &local_root,
                &manifest_file.manifest_path,
                "Manifest",
            )?;
            let artifact_index = if let Some(index) = artifact_by_path.get(&manifest_path) {
                if artifacts[*index].listed_contract != *manifest_file {
                    return Err(IcebergOpenError::ManifestContract {
                        manifest: manifest_file.manifest_path.clone(),
                        reason: "the same Manifest path has conflicting manifest-list declarations"
                            .to_owned(),
                    });
                }
                *index
            } else {
                let raw = read_bounded(
                    &local_root,
                    &manifest_path,
                    request.limits.manifest_bytes_each,
                    "Manifest",
                )?;
                if manifest_file.manifest_length < 0
                    || u64::try_from(manifest_file.manifest_length).ok()
                        != Some(usize_to_u64(raw.len())?)
                {
                    return Err(IcebergOpenError::ManifestContract {
                        manifest: manifest_file.manifest_path.clone(),
                        reason: format!(
                            "manifest-list length {} differs from observed length {}",
                            manifest_file.manifest_length,
                            raw.len()
                        ),
                    });
                }
                total_manifest_bytes = total_manifest_bytes
                    .checked_add(usize_to_u64(raw.len())?)
                    .ok_or(IcebergOpenError::RetainedMeasurementOverflow)?;
                if total_manifest_bytes > request.limits.total_manifest_bytes {
                    return Err(IcebergOpenError::BoundExceeded {
                        scope: "total Manifest bytes",
                        observed: total_manifest_bytes,
                        limit: request.limits.total_manifest_bytes,
                    });
                }
                let manifest = Manifest::parse_avro(&raw).map_err(|error| {
                    IcebergOpenError::ManifestDecode {
                        manifest: manifest_file.manifest_path.clone(),
                        reason: error.to_string(),
                    }
                })?;
                validate_manifest_contract(manifest_file, &manifest)?;
                let new_index = artifacts.len();
                let manifest_ref = manifest_ref(&namespace, new_index);
                let retained_value_ref = value_ref(&namespace, retained_values.len());
                let sha256 = sha256_hex(&raw);
                let byte_length = raw.len().to_string();
                retained_values.push(retained_value(
                    retained_value_ref.clone(),
                    format!("Manifest {new_index} Avro"),
                    "application/avro",
                    raw,
                ));
                let mut artifact_entry_indices = Vec::with_capacity(manifest.entries().len());
                for (entry_ordinal, entry) in manifest.entries().iter().enumerate() {
                    if entries.len() >= request.limits.entry_count {
                        return Err(IcebergOpenError::BoundExceeded {
                            scope: "Manifest entry count",
                            observed: usize_to_u64(entries.len() + 1)?,
                            limit: usize_to_u64(request.limits.entry_count)?,
                        });
                    }
                    let data_file = entry.data_file();
                    validate_data_file_contract(
                        data_file,
                        manifest.metadata().schema(),
                        &selected_schema,
                    )?;
                    let identity_key = data_file.file_path().to_owned();
                    let identity_index = identities.len();
                    let build = identities.entry(identity_key.clone()).or_insert_with(|| {
                        IdentityBuild::new(identity_index, data_file, &namespace)
                    });
                    build.observe(entry.status(), data_file)?;
                    let partition = partition_values(&manifest, data_file)?;
                    let evidence = IcebergManifestEntry {
                        entry_ref: entry_ref(&namespace, entries.len()),
                        manifest_ref: manifest_ref.clone(),
                        ordinal: entry_ordinal.to_string(),
                        status: status_label(entry.status()).to_owned(),
                        snapshot_id: Some(
                            entry
                                .snapshot_id()
                                .unwrap_or(manifest_file.added_snapshot_id)
                                .to_string(),
                        ),
                        sequence_number: effective_sequence(entry, manifest_file)
                            .map(|value| value.to_string()),
                        file_sequence_number: effective_file_sequence(entry, manifest_file)
                            .map(|value| value.to_string()),
                        file_identity_ref: build.identity_ref.clone(),
                        content: content_label(data_file.content_type()).to_owned(),
                        file_format: data_file.file_format().to_string(),
                        record_count: data_file.record_count().to_string(),
                        file_size_in_bytes: data_file.file_size_in_bytes().to_string(),
                        partition,
                        metrics: metric_summary(data_file)?,
                    };
                    artifact_entry_indices.push(entries.len());
                    entries.push(evidence);
                }
                artifacts.push(ArtifactArena {
                    canonical_path: manifest_path.clone(),
                    remote_location: None,
                    evidence: IcebergManifestArtifact {
                        manifest_ref,
                        manifest_location: manifest_file.manifest_path.clone(),
                        sha256,
                        byte_length,
                        schema_id: manifest.metadata().schema_id(),
                        partition_spec_id: manifest.metadata().partition_spec().spec_id(),
                        content: manifest.metadata().content().to_string(),
                        entry_count: manifest.entries().len().to_string(),
                        retained_value_ref,
                    },
                    entry_indices: artifact_entry_indices,
                    listed_contract: manifest_file.clone(),
                });
                artifact_by_path.insert(manifest_path, new_index);
                new_index
            };

            occurrences.push(IcebergManifestOccurrence {
                occurrence_ref: occurrence_ref(&namespace, occurrence_index),
                ordinal: occurrence_index.to_string(),
                manifest_ref: artifacts[artifact_index].evidence.manifest_ref.clone(),
                manifest_location: manifest_file.manifest_path.clone(),
                manifest_length: manifest_file.manifest_length.to_string(),
                partition_spec_id: manifest_file.partition_spec_id,
                content: manifest_file.content.to_string(),
                sequence_number: manifest_file.sequence_number.to_string(),
                min_sequence_number: manifest_file.min_sequence_number.to_string(),
                added_snapshot_id: manifest_file.added_snapshot_id.to_string(),
                added_files_count: manifest_file.added_files_count.map(|v| v.to_string()),
                existing_files_count: manifest_file.existing_files_count.map(|v| v.to_string()),
                deleted_files_count: manifest_file.deleted_files_count.map(|v| v.to_string()),
                added_rows_count: manifest_file.added_rows_count.map(|v| v.to_string()),
                existing_rows_count: manifest_file.existing_rows_count.map(|v| v.to_string()),
                deleted_rows_count: manifest_file.deleted_rows_count.map(|v| v.to_string()),
                partitions: manifest_file
                    .partitions
                    .as_deref()
                    .unwrap_or_default()
                    .iter()
                    .enumerate()
                    .map(|(ordinal, summary)| IcebergManifestPartitionSummary {
                        ordinal: ordinal.to_string(),
                        contains_null: summary.contains_null,
                        contains_nan: summary.contains_nan,
                        lower_bound_base64: summary
                            .lower_bound
                            .as_deref()
                            .map(|value| BASE64.encode(value)),
                        upper_bound_base64: summary
                            .upper_bound
                            .as_deref()
                            .map(|value| BASE64.encode(value)),
                    })
                    .collect(),
            });
        }

        let mut identity_arenas = Vec::with_capacity(identities.len());
        for (_, build) in identities {
            identity_arenas.push(build.finish(&local_root)?);
        }
        identity_arenas.sort_by(|a, b| {
            a.evidence
                .file_identity_ref
                .cmp(&b.evidence.file_identity_ref)
        });

        let active_data_files = identity_arenas
            .iter()
            .filter(|identity| identity.is_active() && identity.evidence.content == "data")
            .count();
        let active_delete_files = identity_arenas
            .iter()
            .filter(|identity| identity.is_active() && identity.evidence.content != "data")
            .count();
        let query = IcebergQueryAvailability::for_members(&identity_arenas);
        let overview = IcebergOverview {
            format_version: match metadata.format_version() {
                FormatVersion::V1 => 1,
                FormatVersion::V2 => 2,
                FormatVersion::V3 => unreachable!("v3 rejected before publication"),
            },
            metadata_location: metadata_path.to_string_lossy().into_owned(),
            table_location: metadata.location().to_owned(),
            bound_snapshot: bound_snapshot.clone(),
            manifest_occurrences: occurrences.len().to_string(),
            manifest_artifacts: artifacts.len().to_string(),
            manifest_entries: entries.len().to_string(),
            file_identities: identity_arenas.len().to_string(),
            active_data_files: active_data_files.to_string(),
            active_delete_files: active_delete_files.to_string(),
            query: query.clone(),
        };
        let root_projection = IcebergRevisionRoot {
            bound_snapshot,
            selected_schema: schema_evidence,
            partition_spec_count: partition_specs.len().to_string(),
            sort_order_count: sort_orders.len().to_string(),
            sections: vec![
                section(IcebergPageKind::SnapshotSummary, snapshot_summary.len()),
                section(IcebergPageKind::SchemaFields, schema_fields.len()),
                section(IcebergPageKind::PartitionSpecs, partition_specs.len()),
                section(IcebergPageKind::SortOrders, sort_orders.len()),
                section(IcebergPageKind::ManifestOccurrences, occurrences.len()),
                section(IcebergPageKind::ManifestArtifacts, artifacts.len()),
                section(IcebergPageKind::ManifestEntries, entries.len()),
                section(IcebergPageKind::FileIdentities, identity_arenas.len()),
                section(IcebergPageKind::RetainedValues, retained_values.len()),
            ],
            retained_value_count: retained_values.len().to_string(),
            query,
        };
        let recorded = measure(
            &retained_values,
            EvidenceCounts {
                snapshot_summary_entries: snapshot_summary.len(),
                schema_fields: schema_fields.len(),
                partition_specs: partition_specs.len(),
                partition_spec_fields: partition_specs.iter().try_fold(
                    0_usize,
                    |total, spec| {
                        total
                            .checked_add(spec.fields.len())
                            .ok_or(IcebergOpenError::RetainedMeasurementOverflow)
                    },
                )?,
                sort_orders: sort_orders.len(),
                sort_fields: sort_orders.iter().try_fold(0_usize, |total, order| {
                    total
                        .checked_add(order.fields.len())
                        .ok_or(IcebergOpenError::RetainedMeasurementOverflow)
                })?,
                manifest_occurrences: occurrences.len(),
                manifest_artifacts: artifacts.len(),
                manifest_entries: entries.len(),
                file_identities: identity_arenas.len(),
                active_file_references: identity_arenas.iter().filter(|x| x.is_active()).count(),
            },
        )?;
        let arena = IcebergArena {
            local_root: Some(local_root),
            metadata_path,
            manifest_list_path,
            overview,
            root: root_projection,
            snapshot_summary,
            schema_fields,
            partition_specs,
            sort_orders,
            occurrences,
            artifacts,
            entries,
            identities: identity_arenas,
            retained_values,
            recorded,
            remote_source: None,
        };
        let measured = arena.measure()?;
        if recorded != measured {
            return Err(IcebergOpenError::RetainedMeasurementOverflow);
        }
        Ok(Self {
            arena: Arc::new(arena),
        })
    }

    pub fn overview(&self) -> IcebergOverview {
        self.arena.overview.clone()
    }

    pub fn revision_root(&self) -> IcebergRevisionRoot {
        self.arena.root.clone()
    }

    pub fn page(&self, request: IcebergPageRequest) -> Result<IcebergPage, IcebergLookupError> {
        if request.limit == 0 || request.limit > MAX_PAGE_SIZE {
            return Err(IcebergLookupError::InvalidPageSize);
        }
        let (total, items) = match request.kind {
            IcebergPageKind::SnapshotSummary => {
                reject_parent(&request.parent_ref)?;
                let (start, end) = slice_bounds(
                    self.arena.snapshot_summary.len(),
                    request.offset,
                    request.limit,
                );
                (
                    self.arena.snapshot_summary.len(),
                    self.arena.snapshot_summary[start..end]
                        .iter()
                        .cloned()
                        .map(IcebergPageItem::SnapshotSummary)
                        .collect(),
                )
            }
            IcebergPageKind::SchemaFields => {
                reject_parent(&request.parent_ref)?;
                let (start, end) = slice_bounds(
                    self.arena.schema_fields.len(),
                    request.offset,
                    request.limit,
                );
                (
                    self.arena.schema_fields.len(),
                    self.arena.schema_fields[start..end]
                        .iter()
                        .cloned()
                        .map(IcebergPageItem::SchemaField)
                        .collect(),
                )
            }
            IcebergPageKind::PartitionSpecs => {
                reject_parent(&request.parent_ref)?;
                let (start, end) = slice_bounds(
                    self.arena.partition_specs.len(),
                    request.offset,
                    request.limit,
                );
                (
                    self.arena.partition_specs.len(),
                    self.arena.partition_specs[start..end]
                        .iter()
                        .cloned()
                        .map(IcebergPageItem::PartitionSpec)
                        .collect(),
                )
            }
            IcebergPageKind::SortOrders => {
                reject_parent(&request.parent_ref)?;
                let (start, end) =
                    slice_bounds(self.arena.sort_orders.len(), request.offset, request.limit);
                (
                    self.arena.sort_orders.len(),
                    self.arena.sort_orders[start..end]
                        .iter()
                        .cloned()
                        .map(IcebergPageItem::SortOrder)
                        .collect(),
                )
            }
            IcebergPageKind::ManifestOccurrences => {
                reject_parent(&request.parent_ref)?;
                let (start, end) =
                    slice_bounds(self.arena.occurrences.len(), request.offset, request.limit);
                (
                    self.arena.occurrences.len(),
                    self.arena.occurrences[start..end]
                        .iter()
                        .cloned()
                        .map(IcebergPageItem::ManifestOccurrence)
                        .collect::<Vec<_>>(),
                )
            }
            IcebergPageKind::ManifestArtifacts => {
                reject_parent(&request.parent_ref)?;
                let (start, end) =
                    slice_bounds(self.arena.artifacts.len(), request.offset, request.limit);
                (
                    self.arena.artifacts.len(),
                    self.arena.artifacts[start..end]
                        .iter()
                        .map(|artifact| {
                            IcebergPageItem::ManifestArtifact(artifact.evidence.clone())
                        })
                        .collect::<Vec<_>>(),
                )
            }
            IcebergPageKind::ManifestEntries => {
                let parent = request
                    .parent_ref
                    .as_deref()
                    .ok_or(IcebergLookupError::ParentRequired)?;
                let artifact = self
                    .arena
                    .artifacts
                    .iter()
                    .find(|artifact| artifact.evidence.manifest_ref == parent)
                    .ok_or(IcebergLookupError::UnknownReference)?;
                let (start, end) =
                    slice_bounds(artifact.entry_indices.len(), request.offset, request.limit);
                (
                    artifact.entry_indices.len(),
                    artifact.entry_indices[start..end]
                        .iter()
                        .map(|index| {
                            IcebergPageItem::ManifestEntry(self.arena.entries[*index].clone())
                        })
                        .collect::<Vec<_>>(),
                )
            }
            IcebergPageKind::FileIdentities => {
                reject_parent(&request.parent_ref)?;
                let (start, end) =
                    slice_bounds(self.arena.identities.len(), request.offset, request.limit);
                (
                    self.arena.identities.len(),
                    self.arena.identities[start..end]
                        .iter()
                        .map(|identity| IcebergPageItem::FileIdentity(identity.evidence.clone()))
                        .collect::<Vec<_>>(),
                )
            }
            IcebergPageKind::RetainedValues => {
                reject_parent(&request.parent_ref)?;
                let (start, end) = slice_bounds(
                    self.arena.retained_values.len(),
                    request.offset,
                    request.limit,
                );
                (
                    self.arena.retained_values.len(),
                    self.arena.retained_values[start..end]
                        .iter()
                        .map(|value| IcebergPageItem::RetainedValue(value.summary.clone()))
                        .collect(),
                )
            }
        };
        Ok(project_page(
            request.kind,
            request.parent_ref,
            request.offset,
            total,
            items,
        ))
    }

    pub fn retained_value(
        &self,
        request: IcebergRetainedValueRequest,
    ) -> Result<IcebergRetainedValueWindow, IcebergLookupError> {
        if request.length == 0 || request.length > MAX_RETAINED_WINDOW_BYTES {
            return Err(IcebergLookupError::InvalidWindow);
        }
        let value = self
            .arena
            .retained_values
            .iter()
            .find(|value| value.summary.value_ref == request.value_ref)
            .ok_or(IcebergLookupError::UnknownReference)?;
        let start = request.offset.min(value.bytes.len());
        let end = start.saturating_add(request.length).min(value.bytes.len());
        Ok(IcebergRetainedValueWindow {
            value_ref: value.summary.value_ref.clone(),
            label: value.summary.label.clone(),
            media_type: value.summary.media_type.clone(),
            offset: start.to_string(),
            next_offset: (end < value.bytes.len()).then(|| end.to_string()),
            total_bytes: value.bytes.len().to_string(),
            bytes_base64: BASE64.encode(&value.bytes[start..end]),
        })
    }

    /// Resolve only a walk-minted live file reference. Paths from manifests or
    /// a future WebView cannot be supplied to this interface.
    pub fn resolve_member(&self, file_ref: &str) -> Result<IcebergMemberFile, IcebergLookupError> {
        self.arena
            .identities
            .iter()
            .find_map(|identity| {
                (identity.evidence.file_ref.as_deref() == Some(file_ref))
                    .then(|| {
                        identity
                            .subject
                            .as_ref()
                            .map(|subject| subject.member.clone())
                    })
                    .flatten()
            })
            .ok_or(IcebergLookupError::UnknownReference)
    }

    /// Iterate the complete retained live-member inventory once. Core uses
    /// this for leaf capture and provider-path qualification; it need not page
    /// through presentation evidence or reconstruct identities.
    pub fn active_member_subjects(&self) -> impl Iterator<Item = &IcebergActiveMemberSubject> {
        self.arena
            .identities
            .iter()
            .filter_map(|identity| identity.subject.as_ref())
    }

    /// Iterate only walk-minted remote member identities. The caller receives
    /// no credentials or arbitrary-path read interface.
    pub fn active_remote_member_subjects(
        &self,
    ) -> impl Iterator<Item = &IcebergRemoteActiveMemberSubject> {
        self.arena
            .identities
            .iter()
            .filter_map(|identity| identity.remote_subject.as_ref())
    }

    pub fn resolve_remote_member(
        &self,
        file_ref: &str,
    ) -> Result<IcebergRemoteMemberFile, IcebergLookupError> {
        self.arena
            .identities
            .iter()
            .find_map(|identity| {
                (identity.evidence.file_ref.as_deref() == Some(file_ref))
                    .then(|| {
                        identity
                            .remote_subject
                            .as_ref()
                            .map(|subject| subject.member.clone())
                    })
                    .flatten()
            })
            .ok_or(IcebergLookupError::UnknownReference)
    }

    pub fn query_availability(&self) -> IcebergQueryAvailability {
        self.arena.root.query.clone()
    }

    /// Build one exact-Snapshot provider over the frozen retained/local read
    /// inventory. The returned guard must remain alive through execution and
    /// be validated before a successful Run is published.
    pub async fn query_provider(&self) -> Result<IcebergQueryProvider, IcebergQueryError> {
        query::build_query_provider(self).await
    }

    /// Independently remeasure native numeric resources for CaptureRuntime.
    /// This never parses the decimal-string presentation projection.
    pub fn remeasure_retained_audit(
        &self,
    ) -> Result<IcebergNumericRetainedAudit, IcebergOpenError> {
        let recorded = self.arena.recorded;
        let measured = self.arena.measure()?;
        let retained_bytes = measured
            .metadata_bytes
            .checked_add(measured.manifest_list_bytes)
            .and_then(|value| value.checked_add(measured.manifest_bytes))
            .ok_or(IcebergOpenError::RetainedMeasurementOverflow)?;
        let witnessed_subjects = checked_sum_counts(&[
            1,
            1,
            measured.snapshot_summary_entries,
            measured.schema_fields,
            measured.partition_specs,
            measured.partition_spec_fields,
            measured.sort_orders,
            measured.sort_fields,
            measured.manifest_artifacts,
            measured.manifest_entries,
            measured.file_identities,
        ])?;
        let provider_paths = checked_sum_counts(&[
            1,
            measured.manifest_artifacts,
            measured.active_file_references,
        ])?;
        let opaque_handles = checked_sum_counts(&[
            measured.manifest_occurrences,
            measured.manifest_artifacts,
            measured.manifest_entries,
            measured.file_identities,
            measured.active_file_references,
            measured.retained_values,
        ])?;
        Ok(IcebergNumericRetainedAudit {
            agrees: recorded == measured,
            recorded: recorded.numeric()?,
            measured: measured.numeric()?,
            retained_bytes,
            witnessed_subjects,
            provider_paths,
            opaque_handles,
        })
    }

    pub fn retained_audit(&self) -> IcebergRetainedAudit {
        let measured = self.arena.measure();
        match measured {
            Ok(measured) => IcebergRetainedAudit {
                status: if measured == self.arena.recorded {
                    "agrees"
                } else {
                    "disagrees"
                }
                .to_owned(),
                recorded: self.arena.recorded.project(),
                measured: measured.project(),
            },
            Err(_) => IcebergRetainedAudit {
                status: "measurementFailed".to_owned(),
                recorded: self.arena.recorded.project(),
                measured: MeasuredResources::zero().project(),
            },
        }
    }
}

impl IcebergArena {
    fn measure(&self) -> Result<MeasuredResources, IcebergOpenError> {
        measure(
            &self.retained_values,
            EvidenceCounts {
                snapshot_summary_entries: self.snapshot_summary.len(),
                schema_fields: self.schema_fields.len(),
                partition_specs: self.partition_specs.len(),
                partition_spec_fields: self.partition_specs.iter().try_fold(
                    0_usize,
                    |total, spec| {
                        total
                            .checked_add(spec.fields.len())
                            .ok_or(IcebergOpenError::RetainedMeasurementOverflow)
                    },
                )?,
                sort_orders: self.sort_orders.len(),
                sort_fields: self.sort_orders.iter().try_fold(0_usize, |total, order| {
                    total
                        .checked_add(order.fields.len())
                        .ok_or(IcebergOpenError::RetainedMeasurementOverflow)
                })?,
                manifest_occurrences: self.occurrences.len(),
                manifest_artifacts: self.artifacts.len(),
                manifest_entries: self.entries.len(),
                file_identities: self.identities.len(),
                active_file_references: self.identities.iter().filter(|x| x.is_active()).count(),
            },
        )
    }
}

#[derive(Clone)]
struct IdentityBuild {
    declaration: DataFile,
    identity_ref: String,
    location: String,
    content: DataContentType,
    format: DataFileFormat,
    record_count: u64,
    file_size: u64,
    referenced_data_file: Option<String>,
    content_offset: Option<i64>,
    content_size: Option<i64>,
    live: usize,
    deleted: usize,
}

impl IdentityBuild {
    fn new(index: usize, file: &DataFile, namespace: &str) -> Self {
        Self {
            declaration: file.clone(),
            identity_ref: identity_ref(namespace, index),
            location: file.file_path().to_owned(),
            content: file.content_type(),
            format: file.file_format(),
            record_count: file.record_count(),
            file_size: file.file_size_in_bytes(),
            referenced_data_file: file.referenced_data_file(),
            content_offset: file.content_offset(),
            content_size: file.content_size_in_bytes(),
            live: 0,
            deleted: 0,
        }
    }

    fn observe(&mut self, status: ManifestStatus, file: &DataFile) -> Result<(), IcebergOpenError> {
        if self.declaration != *file {
            return Err(IcebergOpenError::ConflictingIdentity {
                location: self.location.clone(),
            });
        }
        if matches!(status, ManifestStatus::Added | ManifestStatus::Existing) {
            self.live += 1;
        } else {
            self.deleted += 1;
        }
        Ok(())
    }

    fn finish(self, root: &IcebergLocalRoot) -> Result<IdentityArena, IcebergOpenError> {
        if self.live > 0 && self.deleted > 0 {
            return Err(IcebergOpenError::ConflictingIdentity {
                location: self.location,
            });
        }
        if self.format == DataFileFormat::Puffin {
            return Err(IcebergOpenError::ManifestContract {
                manifest: self.location,
                reason: "Puffin member files are a v3 deletion-vector surface and are not admitted"
                    .to_owned(),
            });
        }
        let membership = match (self.live, self.deleted) {
            (0, _) => "deletedOnly",
            (_, 0) => "active",
            _ => unreachable!("live/deleted conflict rejected above"),
        };
        let member = if self.live > 0 {
            let canonical = authorize_existing_reference(root, &self.location, "live member file")?;
            let observed_size = root
                .metadata(&canonical)
                .map_err(|error| IcebergOpenError::Read {
                    scope: "live member file metadata",
                    location: self.location.clone(),
                    reason: error,
                })?
                .len();
            if observed_size != self.file_size {
                return Err(IcebergOpenError::ManifestContract {
                    manifest: self.location,
                    reason: format!(
                        "declared file size {} differs from observed size {observed_size}",
                        self.file_size
                    ),
                });
            }
            if let Some(referenced) = self.referenced_data_file.as_deref() {
                authorize_existing_reference(root, referenced, "referenced data file")?;
            }
            Some(IcebergMemberFile {
                canonical_path: canonical,
                content: member_content(self.content),
                format: member_format(self.format),
            })
        } else {
            authorize_nonreading_reference(root, &self.location, "deleted member file")?;
            if let Some(referenced) = self.referenced_data_file.as_deref() {
                authorize_nonreading_reference(root, referenced, "deleted referenced data file")?;
            }
            None
        };
        let file_ref = member
            .as_ref()
            .map(|_| format!("{}:file", self.identity_ref));
        let subject = member.map(|member| IcebergActiveMemberSubject {
            file_ref: file_ref
                .clone()
                .expect("live member always receives a file reference"),
            file_identity_ref: self.identity_ref.clone(),
            member,
            record_count: self.record_count,
            file_size_in_bytes: self.file_size,
        });
        Ok(IdentityArena {
            evidence: IcebergFileIdentity {
                file_identity_ref: self.identity_ref,
                file_ref,
                location: self.location,
                content: content_label(self.content).to_owned(),
                file_format: self.format.to_string(),
                membership: membership.to_owned(),
                live_occurrences: self.live.to_string(),
                deleted_occurrences: self.deleted.to_string(),
                record_count: self.record_count.to_string(),
                file_size_in_bytes: self.file_size.to_string(),
                referenced_data_file: self.referenced_data_file,
                content_offset: self.content_offset.map(|value| value.to_string()),
                content_size_in_bytes: self.content_size.map(|value| value.to_string()),
            },
            subject,
            remote_subject: None,
        })
    }
}

struct LocalMetadataPreflight {
    root: Arc<IcebergLocalRoot>,
    metadata_path: PathBuf,
    metadata_raw: Vec<u8>,
    metadata: TableMetadata,
    snapshot_id: i64,
    metadata_sha256: String,
}

fn preflight_local_metadata(
    authorized_root: &Path,
    metadata_json: &Path,
    limits: IcebergOpenLimits,
) -> Result<LocalMetadataPreflight, IcebergOpenError> {
    validate_limits(limits)?;
    let root = Arc::new(
        IcebergLocalRoot::open(authorized_root).map_err(IcebergOpenError::AuthorizedRoot)?,
    );
    let metadata_path = authorize_metadata(&root, metadata_json)?;
    let metadata_raw = read_bounded(
        &root,
        &metadata_path,
        limits.metadata_bytes,
        "metadata JSON",
    )?;
    let metadata: TableMetadata = serde_json::from_slice(&metadata_raw)
        .map_err(|error| IcebergOpenError::MetadataDecode(error.to_string()))?;
    if metadata.format_version() == FormatVersion::V3 {
        return Err(IcebergOpenError::UnsupportedV3);
    }
    authorize_nonreading_reference(&root, metadata.location(), "table location")?;
    let snapshot = metadata
        .current_snapshot()
        .ok_or(IcebergOpenError::MissingCurrentSnapshot)?;
    let snapshot_id = snapshot.snapshot_id();
    if let Some(main) = metadata.snapshot_for_ref("main")
        && main.snapshot_id() != snapshot_id
    {
        return Err(IcebergOpenError::MainReferenceMismatch {
            current: snapshot_id,
            main: main.snapshot_id(),
        });
    }
    if snapshot.encryption_key_id().is_some() {
        return Err(IcebergOpenError::EncryptionUnsupported {
            scope: "manifest list",
        });
    }
    validate_metadata_evidence_limits(&metadata, snapshot, limits)?;
    let metadata_sha256 = sha256_hex(&metadata_raw);
    Ok(LocalMetadataPreflight {
        root,
        metadata_path,
        metadata_raw,
        metadata,
        snapshot_id,
        metadata_sha256,
    })
}

fn validate_metadata_evidence_limits(
    metadata: &TableMetadata,
    snapshot: &Snapshot,
    limits: IcebergOpenLimits,
) -> Result<(), IcebergOpenError> {
    if snapshot.summary().additional_properties.len() > limits.snapshot_summary_entries {
        return Err(IcebergOpenError::BoundExceeded {
            scope: "Snapshot summary entry count",
            observed: usize_to_u64(snapshot.summary().additional_properties.len())?,
            limit: usize_to_u64(limits.snapshot_summary_entries)?,
        });
    }
    let schema = snapshot
        .schema(metadata)
        .map_err(|error| IcebergOpenError::MetadataDecode(error.to_string()))?;
    if schema.field_id_to_fields().len() > limits.schema_fields {
        return Err(IcebergOpenError::BoundExceeded {
            scope: "selected schema field count",
            observed: usize_to_u64(schema.field_id_to_fields().len())?,
            limit: usize_to_u64(limits.schema_fields)?,
        });
    }
    let spec_count = metadata.partition_specs_iter().len();
    if spec_count > limits.partition_specs {
        return Err(IcebergOpenError::BoundExceeded {
            scope: "partition spec count",
            observed: usize_to_u64(spec_count)?,
            limit: usize_to_u64(limits.partition_specs)?,
        });
    }
    let spec_fields = metadata
        .partition_specs_iter()
        .try_fold(0_usize, |total, spec| {
            total
                .checked_add(spec.fields().len())
                .ok_or(IcebergOpenError::RetainedMeasurementOverflow)
        })?;
    if spec_fields > limits.partition_spec_fields {
        return Err(IcebergOpenError::BoundExceeded {
            scope: "partition spec field count",
            observed: usize_to_u64(spec_fields)?,
            limit: usize_to_u64(limits.partition_spec_fields)?,
        });
    }
    let sort_count = metadata.sort_orders_iter().len();
    if sort_count > limits.sort_orders {
        return Err(IcebergOpenError::BoundExceeded {
            scope: "sort order count",
            observed: usize_to_u64(sort_count)?,
            limit: usize_to_u64(limits.sort_orders)?,
        });
    }
    let sort_fields = metadata
        .sort_orders_iter()
        .try_fold(0_usize, |total, order| {
            total
                .checked_add(order.fields.len())
                .ok_or(IcebergOpenError::RetainedMeasurementOverflow)
        })?;
    if sort_fields > limits.sort_fields {
        return Err(IcebergOpenError::BoundExceeded {
            scope: "sort field count",
            observed: usize_to_u64(sort_fields)?,
            limit: usize_to_u64(limits.sort_fields)?,
        });
    }
    Ok(())
}

fn validate_limits(limits: IcebergOpenLimits) -> Result<(), IcebergOpenError> {
    if limits.metadata_bytes == 0
        || limits.manifest_list_bytes == 0
        || limits.manifest_bytes_each == 0
        || limits.total_manifest_bytes == 0
        || limits.manifest_count == 0
        || limits.entry_count == 0
        || limits.schema_fields == 0
        || limits.partition_specs == 0
        || limits.partition_spec_fields == 0
        || limits.sort_orders == 0
        || limits.sort_fields == 0
        || limits.snapshot_summary_entries == 0
    {
        return Err(IcebergOpenError::InvalidLimits(
            "all limits must be positive".to_owned(),
        ));
    }
    if limits.manifest_bytes_each > limits.total_manifest_bytes {
        return Err(IcebergOpenError::InvalidLimits(
            "per-Manifest bytes cannot exceed total Manifest bytes".to_owned(),
        ));
    }
    Ok(())
}

fn authorize_metadata(root: &IcebergLocalRoot, path: &Path) -> Result<PathBuf, IcebergOpenError> {
    if path.extension().and_then(|value| value.to_str()) != Some("json") {
        return Err(IcebergOpenError::MetadataLocation(
            "explicit metadata file must have a .json extension".to_owned(),
        ));
    }
    root.authorize_file(path)
        .map(|(canonical, _)| canonical)
        .map_err(IcebergOpenError::MetadataLocation)
}

fn reference_to_path(location: &str) -> Result<PathBuf, String> {
    if let Ok(url) = Url::parse(location) {
        if url.scheme() != "file" {
            return Err(format!(
                "scheme {} is not admitted by local Open",
                url.scheme()
            ));
        }
        return url
            .to_file_path()
            .map_err(|_| "file URI cannot be converted to a local path".to_owned());
    }
    let path = PathBuf::from(location);
    if !path.is_absolute() {
        return Err("Iceberg location must be an absolute path or file URI".to_owned());
    }
    Ok(path)
}

fn authorize_existing_reference(
    root: &IcebergLocalRoot,
    location: &str,
    scope: &'static str,
) -> Result<PathBuf, IcebergOpenError> {
    let path =
        reference_to_path(location).map_err(|reason| IcebergOpenError::ReferencedLocation {
            scope,
            location: location.to_owned(),
            reason,
        })?;
    root.authorize_file(&path)
        .map(|(canonical, _)| canonical)
        .map_err(|reason| IcebergOpenError::ReferencedLocation {
            scope,
            location: location.to_owned(),
            reason,
        })
}

fn authorize_nonreading_reference(
    root: &IcebergLocalRoot,
    location: &str,
    scope: &'static str,
) -> Result<(), IcebergOpenError> {
    let path =
        reference_to_path(location).map_err(|reason| IcebergOpenError::ReferencedLocation {
            scope,
            location: location.to_owned(),
            reason,
        })?;
    root.authorize_nonreading(&path)
        .map(|_| ())
        .map_err(|reason| IcebergOpenError::ReferencedLocation {
            scope,
            location: location.to_owned(),
            reason,
        })
}

fn read_bounded(
    root: &IcebergLocalRoot,
    path: &Path,
    limit: u64,
    scope: &'static str,
) -> Result<Vec<u8>, IcebergOpenError> {
    root.read_bounded(path, limit).map_err(|error| match error {
        IcebergLocalReadError::Io(reason) => IcebergOpenError::Read {
            scope,
            location: path.to_string_lossy().into_owned(),
            reason,
        },
        IcebergLocalReadError::BoundExceeded { observed, limit } => {
            IcebergOpenError::BoundExceeded {
                scope,
                observed,
                limit,
            }
        }
    })
}

fn schema_evidence(
    schema: &Schema,
    field_limit: usize,
) -> Result<(IcebergSchemaSummary, Vec<IcebergSchemaField>), IcebergOpenError> {
    if schema.field_id_to_fields().len() > field_limit {
        return Err(IcebergOpenError::BoundExceeded {
            scope: "selected schema field count",
            observed: usize_to_u64(schema.field_id_to_fields().len())?,
            limit: usize_to_u64(field_limit)?,
        });
    }
    let identifiers = schema.identifier_field_ids().collect::<BTreeSet<_>>();
    let mut fields = schema
        .field_id_to_fields()
        .values()
        .map(|field| {
            let field_type = serde_json::to_value(field.field_type.as_ref())
                .map_err(|error| IcebergOpenError::MetadataDecode(error.to_string()))?;
            Ok(IcebergSchemaField {
                field_id: field.id,
                name: schema
                    .name_by_field_id(field.id)
                    .unwrap_or(field.name.as_str())
                    .to_owned(),
                required: field.required,
                field_type,
                doc: field.doc.clone(),
                identifier: identifiers.contains(&field.id),
            })
        })
        .collect::<Result<Vec<_>, IcebergOpenError>>()?;
    fields.sort_by_key(|field| field.field_id);
    Ok((
        IcebergSchemaSummary {
            schema_id: schema.schema_id(),
            field_count: fields.len().to_string(),
            identifier_field_count: identifiers.len().to_string(),
        },
        fields,
    ))
}

fn validate_manifest_contract(
    listed: &iceberg::spec::ManifestFile,
    manifest: &Manifest,
) -> Result<(), IcebergOpenError> {
    let actual = manifest.metadata();
    if actual.partition_spec().spec_id() != listed.partition_spec_id {
        return Err(IcebergOpenError::ManifestContract {
            manifest: listed.manifest_path.clone(),
            reason: format!(
                "manifest-list spec {} differs from Manifest spec {}",
                listed.partition_spec_id,
                actual.partition_spec().spec_id()
            ),
        });
    }
    if *actual.content() != listed.content {
        return Err(IcebergOpenError::ManifestContract {
            manifest: listed.manifest_path.clone(),
            reason: format!(
                "manifest-list content {} differs from Manifest content {}",
                listed.content,
                actual.content()
            ),
        });
    }
    Ok(())
}

fn bound_snapshot(
    snapshot: &Snapshot,
    table_uuid: String,
    metadata_sha256: String,
    schema: &Schema,
) -> (IcebergBoundSnapshot, Vec<IcebergKeyValue>) {
    let mut summary = snapshot
        .summary()
        .additional_properties
        .iter()
        .map(|(key, value)| IcebergKeyValue {
            key: key.clone(),
            value: value.clone(),
        })
        .collect::<Vec<_>>();
    summary.sort_by(|a, b| a.key.cmp(&b.key));
    let evidence = IcebergBoundSnapshot {
        metadata_sha256,
        table_uuid,
        reference: "main".to_owned(),
        snapshot_id: snapshot.snapshot_id().to_string(),
        parent_snapshot_id: snapshot.parent_snapshot_id().map(|value| value.to_string()),
        sequence_number: snapshot.sequence_number().to_string(),
        timestamp_ms: snapshot.timestamp_ms().to_string(),
        schema_id: schema.schema_id(),
        manifest_list_location: snapshot.manifest_list().to_owned(),
        operation: snapshot.summary().operation.as_str().to_owned(),
        summary_entries: summary.len().to_string(),
    };
    (evidence, summary)
}

fn partition_values(
    manifest: &Manifest,
    data_file: &DataFile,
) -> Result<Vec<IcebergPartitionValue>, IcebergOpenError> {
    let spec = manifest.metadata().partition_spec();
    if spec.fields().len() != data_file.partition().fields().len() {
        return Err(IcebergOpenError::ManifestContract {
            manifest: data_file.file_path().to_owned(),
            reason: "partition tuple width does not match the Manifest partition spec".to_owned(),
        });
    }
    Ok(spec
        .fields()
        .iter()
        .zip(data_file.partition().iter())
        .map(|(field, value)| IcebergPartitionValue {
            field_id: field.field_id,
            name: field.name.clone(),
            value: value.map(typed_value).unwrap_or(IcebergTypedValue::Null),
        })
        .collect())
}

fn typed_value(value: &Literal) -> IcebergTypedValue {
    match value.as_primitive_literal() {
        Some(PrimitiveLiteral::Boolean(value)) => IcebergTypedValue::Boolean(value),
        Some(PrimitiveLiteral::Int(value)) => IcebergTypedValue::Decimal(value.to_string()),
        Some(PrimitiveLiteral::Long(value)) => IcebergTypedValue::Decimal(value.to_string()),
        Some(PrimitiveLiteral::Float(value)) => IcebergTypedValue::Float(value.to_string()),
        Some(PrimitiveLiteral::Double(value)) => IcebergTypedValue::Float(value.to_string()),
        Some(PrimitiveLiteral::String(value)) => IcebergTypedValue::Text(value),
        Some(PrimitiveLiteral::Binary(value)) => {
            IcebergTypedValue::BinaryBase64(BASE64.encode(value))
        }
        Some(PrimitiveLiteral::Int128(value)) => IcebergTypedValue::Decimal(value.to_string()),
        Some(PrimitiveLiteral::UInt128(value)) => IcebergTypedValue::Decimal(value.to_string()),
        Some(PrimitiveLiteral::AboveMax) => IcebergTypedValue::AboveMax,
        Some(PrimitiveLiteral::BelowMin) => IcebergTypedValue::BelowMin,
        None => IcebergTypedValue::Unsupported(format!("{value:?}")),
    }
}

fn metric_summary(file: &DataFile) -> Result<IcebergMetricSummary, IcebergOpenError> {
    Ok(IcebergMetricSummary {
        column_sizes: sorted_counts(file.column_sizes()),
        value_counts: sorted_counts(file.value_counts()),
        null_value_counts: sorted_counts(file.null_value_counts()),
        nan_value_counts: sorted_counts(file.nan_value_counts()),
        lower_bounds: sorted_bounds(file.lower_bounds())?,
        upper_bounds: sorted_bounds(file.upper_bounds())?,
        split_offsets: file
            .split_offsets()
            .unwrap_or_default()
            .iter()
            .map(|value| value.to_string())
            .collect(),
        equality_ids: file.equality_ids().unwrap_or_default(),
        sort_order_id: file.sort_order_id(),
    })
}

fn validate_data_file_contract(
    file: &DataFile,
    manifest_schema: &Schema,
    selected_schema: &Schema,
) -> Result<(), IcebergOpenError> {
    for (label, counts) in [
        ("null count", file.null_value_counts()),
        ("NaN count", file.nan_value_counts()),
    ] {
        for (field_id, count) in counts {
            if let Some(value_count) = file.value_counts().get(field_id)
                && count > value_count
            {
                return Err(IcebergOpenError::ManifestContract {
                    manifest: file.file_path().to_owned(),
                    reason: format!(
                        "{label} {count} for field ID {field_id} exceeds value count {value_count}"
                    ),
                });
            }
        }
    }
    for (field_id, null_count) in file.null_value_counts() {
        if let (Some(nan_count), Some(value_count)) = (
            file.nan_value_counts().get(field_id),
            file.value_counts().get(field_id),
        ) {
            let absent_count = null_count.checked_add(*nan_count).ok_or_else(|| {
                IcebergOpenError::ManifestContract {
                    manifest: file.file_path().to_owned(),
                    reason: format!(
                        "combined null and NaN count overflows for field ID {field_id}"
                    ),
                }
            })?;
            if absent_count > *value_count {
                return Err(IcebergOpenError::ManifestContract {
                    manifest: file.file_path().to_owned(),
                    reason: format!(
                        "combined null and NaN count {absent_count} for field ID {field_id} exceeds value count {value_count}"
                    ),
                });
            }
        }
    }

    if let Some(offsets) = file.split_offsets() {
        let mut previous = None;
        for offset in offsets {
            let offset =
                u64::try_from(*offset).map_err(|_| IcebergOpenError::ManifestContract {
                    manifest: file.file_path().to_owned(),
                    reason: format!("split offset {offset} is negative"),
                })?;
            if offset >= file.file_size_in_bytes() {
                return Err(IcebergOpenError::ManifestContract {
                    manifest: file.file_path().to_owned(),
                    reason: format!(
                        "split offset {offset} is outside declared file size {}",
                        file.file_size_in_bytes()
                    ),
                });
            }
            if previous.is_some_and(|previous| offset <= previous) {
                return Err(IcebergOpenError::ManifestContract {
                    manifest: file.file_path().to_owned(),
                    reason: "split offsets are not strictly increasing and unique".to_owned(),
                });
            }
            previous = Some(offset);
        }
    }

    if file.content_type() == DataContentType::EqualityDeletes {
        let equality_ids = file
            .equality_ids()
            .filter(|ids| !ids.is_empty())
            .ok_or_else(|| IcebergOpenError::ManifestContract {
                manifest: file.file_path().to_owned(),
                reason: "equality delete file has no equality field IDs".to_owned(),
            })?;
        for field_id in equality_ids {
            if manifest_schema.field_by_id(field_id).is_none()
                || selected_schema.field_by_id(field_id).is_none()
            {
                return Err(IcebergOpenError::ManifestContract {
                    manifest: file.file_path().to_owned(),
                    reason: format!(
                        "equality field ID {field_id} does not resolve in both the Manifest and selected Snapshot schemas"
                    ),
                });
            }
        }
    }

    for (field_id, lower) in file.lower_bounds() {
        if let Some(upper) = file.upper_bounds().get(field_id)
            && lower.partial_cmp(upper) == Some(std::cmp::Ordering::Greater)
        {
            return Err(IcebergOpenError::ManifestContract {
                manifest: file.file_path().to_owned(),
                reason: format!("typed lower bound exceeds upper bound for field ID {field_id}"),
            });
        }
    }
    Ok(())
}

fn sorted_counts(values: &std::collections::HashMap<i32, u64>) -> Vec<IcebergColumnCount> {
    let mut values = values
        .iter()
        .map(|(field_id, count)| IcebergColumnCount {
            field_id: *field_id,
            count: count.to_string(),
        })
        .collect::<Vec<_>>();
    values.sort_by_key(|value| value.field_id);
    values
}

fn sorted_bounds(
    values: &std::collections::HashMap<i32, iceberg::spec::Datum>,
) -> Result<Vec<IcebergColumnBound>, IcebergOpenError> {
    let mut values = values
        .iter()
        .map(|(field_id, value)| {
            value
                .to_bytes()
                .map(|bytes| IcebergColumnBound {
                    field_id: *field_id,
                    bytes_base64: BASE64.encode(bytes),
                })
                .map_err(|error| IcebergOpenError::ManifestContract {
                    manifest: "column metric bound".to_owned(),
                    reason: error.to_string(),
                })
        })
        .collect::<Result<Vec<_>, _>>()?;
    values.sort_by_key(|value| value.field_id);
    Ok(values)
}

fn effective_sequence(
    entry: &iceberg::spec::ManifestEntry,
    manifest: &iceberg::spec::ManifestFile,
) -> Option<i64> {
    entry.sequence_number().or_else(|| {
        (entry.status() == ManifestStatus::Added || manifest.sequence_number == 0)
            .then_some(manifest.sequence_number)
    })
}

fn effective_file_sequence(
    entry: &iceberg::spec::ManifestEntry,
    manifest: &iceberg::spec::ManifestFile,
) -> Option<i64> {
    entry.file_sequence_number.or_else(|| {
        (entry.status() == ManifestStatus::Added || manifest.sequence_number == 0)
            .then_some(manifest.sequence_number)
    })
}

fn retained_value(
    value_ref: String,
    label: impl Into<String>,
    media_type: impl Into<String>,
    bytes: Vec<u8>,
) -> RetainedValue {
    let summary = IcebergRetainedValueSummary {
        value_ref,
        label: label.into(),
        media_type: media_type.into(),
        byte_length: bytes.len().to_string(),
        sha256: sha256_hex(&bytes),
    };
    RetainedValue {
        summary,
        bytes: bytes.into(),
    }
}

fn measure(
    values: &[RetainedValue],
    counts: EvidenceCounts,
) -> Result<MeasuredResources, IcebergOpenError> {
    let metadata_bytes = values
        .first()
        .map(|value| usize_to_u64(value.bytes.len()))
        .transpose()?
        .unwrap_or(0);
    let manifest_list_bytes = values
        .get(1)
        .map(|value| usize_to_u64(value.bytes.len()))
        .transpose()?
        .unwrap_or(0);
    let manifest_bytes = values.iter().skip(2).try_fold(0_u64, |total, value| {
        total
            .checked_add(usize_to_u64(value.bytes.len())?)
            .ok_or(IcebergOpenError::RetainedMeasurementOverflow)
    })?;
    Ok(MeasuredResources {
        metadata_bytes,
        manifest_list_bytes,
        manifest_bytes,
        manifest_occurrences: counts.manifest_occurrences,
        manifest_artifacts: counts.manifest_artifacts,
        manifest_entries: counts.manifest_entries,
        file_identities: counts.file_identities,
        active_file_references: counts.active_file_references,
        retained_values: values.len(),
        snapshot_summary_entries: counts.snapshot_summary_entries,
        schema_fields: counts.schema_fields,
        partition_specs: counts.partition_specs,
        partition_spec_fields: counts.partition_spec_fields,
        sort_orders: counts.sort_orders,
        sort_fields: counts.sort_fields,
    })
}

impl MeasuredResources {
    fn zero() -> Self {
        Self {
            metadata_bytes: 0,
            manifest_list_bytes: 0,
            manifest_bytes: 0,
            manifest_occurrences: 0,
            manifest_artifacts: 0,
            manifest_entries: 0,
            file_identities: 0,
            active_file_references: 0,
            retained_values: 0,
            snapshot_summary_entries: 0,
            schema_fields: 0,
            partition_specs: 0,
            partition_spec_fields: 0,
            sort_orders: 0,
            sort_fields: 0,
        }
    }

    fn project(self) -> IcebergResourceVector {
        IcebergResourceVector {
            metadata_bytes: self.metadata_bytes.to_string(),
            manifest_list_bytes: self.manifest_list_bytes.to_string(),
            manifest_bytes: self.manifest_bytes.to_string(),
            manifest_occurrences: self.manifest_occurrences.to_string(),
            manifest_artifacts: self.manifest_artifacts.to_string(),
            manifest_entries: self.manifest_entries.to_string(),
            file_identities: self.file_identities.to_string(),
            active_file_references: self.active_file_references.to_string(),
            retained_values: self.retained_values.to_string(),
            snapshot_summary_entries: self.snapshot_summary_entries.to_string(),
            schema_fields: self.schema_fields.to_string(),
            partition_specs: self.partition_specs.to_string(),
            partition_spec_fields: self.partition_spec_fields.to_string(),
            sort_orders: self.sort_orders.to_string(),
            sort_fields: self.sort_fields.to_string(),
        }
    }

    fn numeric(self) -> Result<IcebergNumericResourceVector, IcebergOpenError> {
        Ok(IcebergNumericResourceVector {
            metadata_bytes: self.metadata_bytes,
            manifest_list_bytes: self.manifest_list_bytes,
            manifest_bytes: self.manifest_bytes,
            manifest_occurrences: usize_to_u64(self.manifest_occurrences)?,
            manifest_artifacts: usize_to_u64(self.manifest_artifacts)?,
            manifest_entries: usize_to_u64(self.manifest_entries)?,
            file_identities: usize_to_u64(self.file_identities)?,
            active_file_references: usize_to_u64(self.active_file_references)?,
            retained_values: usize_to_u64(self.retained_values)?,
            snapshot_summary_entries: usize_to_u64(self.snapshot_summary_entries)?,
            schema_fields: usize_to_u64(self.schema_fields)?,
            partition_specs: usize_to_u64(self.partition_specs)?,
            partition_spec_fields: usize_to_u64(self.partition_spec_fields)?,
            sort_orders: usize_to_u64(self.sort_orders)?,
            sort_fields: usize_to_u64(self.sort_fields)?,
        })
    }
}

fn checked_sum_counts(values: &[usize]) -> Result<u64, IcebergOpenError> {
    values.iter().try_fold(0_u64, |total, value| {
        total
            .checked_add(usize_to_u64(*value)?)
            .ok_or(IcebergOpenError::RetainedMeasurementOverflow)
    })
}

fn slice_bounds(total: usize, offset: usize, limit: usize) -> (usize, usize) {
    let start = offset.min(total);
    let end = start.saturating_add(limit).min(total);
    (start, end)
}

fn project_page(
    kind: IcebergPageKind,
    parent_ref: Option<String>,
    offset: usize,
    total: usize,
    items: Vec<IcebergPageItem>,
) -> IcebergPage {
    let start = offset.min(total);
    let end = start.saturating_add(items.len()).min(total);
    IcebergPage {
        kind,
        parent_ref,
        offset: start.to_string(),
        next_offset: (end < total).then(|| end.to_string()),
        total: total.to_string(),
        items,
    }
}

fn reject_parent(parent: &Option<String>) -> Result<(), IcebergLookupError> {
    if parent.is_some() {
        Err(IcebergLookupError::ParentNotAllowed)
    } else {
        Ok(())
    }
}

fn section(kind: IcebergPageKind, count: usize) -> IcebergSectionSummary {
    IcebergSectionSummary {
        kind,
        count: count.to_string(),
    }
}

fn make_namespace(table_uuid: &str, metadata: &[u8]) -> String {
    let nonce = NEXT_NAMESPACE.fetch_add(1, Ordering::Relaxed);
    let mut digest = Sha256::new();
    digest.update(table_uuid.as_bytes());
    digest.update(metadata);
    digest.update(nonce.to_le_bytes());
    format!(
        "iceberg-{}",
        &hex_digest(digest.finalize().as_slice())[..24]
    )
}

fn occurrence_ref(namespace: &str, index: usize) -> String {
    format!("{namespace}:manifest-occurrence:{index}")
}

fn manifest_ref(namespace: &str, index: usize) -> String {
    format!("{namespace}:manifest:{index}")
}

fn entry_ref(namespace: &str, index: usize) -> String {
    format!("{namespace}:entry:{index}")
}

fn identity_ref(namespace: &str, index: usize) -> String {
    format!("{namespace}:identity:{index}")
}

fn value_ref(namespace: &str, index: usize) -> String {
    format!("{namespace}:retained-value:{index}")
}

fn sha256_hex(bytes: &[u8]) -> String {
    hex_digest(Sha256::digest(bytes).as_slice())
}

fn hex_digest(bytes: &[u8]) -> String {
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        write!(&mut output, "{byte:02x}").expect("writing to String cannot fail");
    }
    output
}

fn usize_to_u64(value: usize) -> Result<u64, IcebergOpenError> {
    u64::try_from(value).map_err(|_| IcebergOpenError::RetainedMeasurementOverflow)
}

fn status_label(status: ManifestStatus) -> &'static str {
    match status {
        ManifestStatus::Added => "added",
        ManifestStatus::Existing => "existing",
        ManifestStatus::Deleted => "deleted",
    }
}

fn content_label(content: DataContentType) -> &'static str {
    match content {
        DataContentType::Data => "data",
        DataContentType::PositionDeletes => "positionDeletes",
        DataContentType::EqualityDeletes => "equalityDeletes",
    }
}

fn member_content(content: DataContentType) -> IcebergMemberContent {
    match content {
        DataContentType::Data => IcebergMemberContent::Data,
        DataContentType::PositionDeletes => IcebergMemberContent::PositionDeletes,
        DataContentType::EqualityDeletes => IcebergMemberContent::EqualityDeletes,
    }
}

fn member_format(format: DataFileFormat) -> IcebergMemberFormat {
    match format {
        DataFileFormat::Parquet => IcebergMemberFormat::Parquet,
        DataFileFormat::Orc => IcebergMemberFormat::Orc,
        DataFileFormat::Avro => IcebergMemberFormat::Avro,
        DataFileFormat::Puffin => IcebergMemberFormat::Puffin,
    }
}

#[cfg(test)]
mod tests;
