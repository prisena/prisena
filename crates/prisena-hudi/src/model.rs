use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HudiOpenPolicy {
    pub max_objects: u64,
    pub max_evidence_bytes: u64,
    pub max_single_evidence_object_bytes: u64,
    pub max_timeline_occurrences: u64,
    pub max_file_slices: u64,
    pub max_log_files: u64,
    pub max_log_blocks: u64,
    pub max_log_metadata_entries: u64,
    pub max_log_metadata_value_bytes: u64,
    pub max_log_metadata_bytes: u64,
    pub max_compacted_block_times: u64,
    pub max_raw_value_bytes: u64,
    pub max_page_size: u64,
}

impl Default for HudiOpenPolicy {
    fn default() -> Self {
        Self {
            max_objects: 20_000,
            max_evidence_bytes: 32 * 1024 * 1024,
            max_single_evidence_object_bytes: 8 * 1024 * 1024,
            max_timeline_occurrences: 20_000,
            max_file_slices: 20_000,
            max_log_files: 40_000,
            max_log_blocks: 100_000,
            max_log_metadata_entries: 256,
            max_log_metadata_value_bytes: 64 * 1024,
            max_log_metadata_bytes: 256 * 1024,
            max_compacted_block_times: 10_000,
            max_raw_value_bytes: 64 * 1024,
            max_page_size: 500,
        }
    }
}

impl HudiOpenPolicy {
    pub(crate) fn validate(&self) -> Result<(), HudiFailure> {
        for (axis, value) in [
            ("maxObjects", self.max_objects),
            ("maxEvidenceBytes", self.max_evidence_bytes),
            (
                "maxSingleEvidenceObjectBytes",
                self.max_single_evidence_object_bytes,
            ),
            ("maxTimelineOccurrences", self.max_timeline_occurrences),
            ("maxFileSlices", self.max_file_slices),
            ("maxLogFiles", self.max_log_files),
            ("maxLogBlocks", self.max_log_blocks),
            ("maxLogMetadataEntries", self.max_log_metadata_entries),
            (
                "maxLogMetadataValueBytes",
                self.max_log_metadata_value_bytes,
            ),
            ("maxLogMetadataBytes", self.max_log_metadata_bytes),
            ("maxCompactedBlockTimes", self.max_compacted_block_times),
            ("maxRawValueBytes", self.max_raw_value_bytes),
            ("maxPageSize", self.max_page_size),
        ] {
            if value == 0 {
                return Err(HudiFailure::InvalidConfiguration {
                    message: format!("{axis} must be greater than zero"),
                });
            }
        }
        if self.max_single_evidence_object_bytes > self.max_evidence_bytes {
            return Err(HudiFailure::InvalidConfiguration {
                message: "maxSingleEvidenceObjectBytes cannot exceed maxEvidenceBytes".to_string(),
            });
        }
        for (axis, value, hard_maximum) in [
            ("maxObjects", self.max_objects, 1_000_000),
            (
                "maxEvidenceBytes",
                self.max_evidence_bytes,
                64 * 1024 * 1024,
            ),
            (
                "maxSingleEvidenceObjectBytes",
                self.max_single_evidence_object_bytes,
                8 * 1024 * 1024,
            ),
            (
                "maxTimelineOccurrences",
                self.max_timeline_occurrences,
                100_000,
            ),
            ("maxFileSlices", self.max_file_slices, 100_000),
            ("maxLogFiles", self.max_log_files, 100_000),
            ("maxLogBlocks", self.max_log_blocks, 1_000_000),
            (
                "maxLogMetadataEntries",
                self.max_log_metadata_entries,
                4_096,
            ),
            (
                "maxLogMetadataValueBytes",
                self.max_log_metadata_value_bytes,
                1024 * 1024,
            ),
            (
                "maxLogMetadataBytes",
                self.max_log_metadata_bytes,
                8 * 1024 * 1024,
            ),
            (
                "maxCompactedBlockTimes",
                self.max_compacted_block_times,
                100_000,
            ),
            (
                "maxRawValueBytes",
                self.max_raw_value_bytes,
                8 * 1024 * 1024,
            ),
            ("maxPageSize", self.max_page_size, 500),
        ] {
            if value > hard_maximum {
                return Err(HudiFailure::InvalidConfiguration {
                    message: format!("{axis} exceeds fixed interface maximum {hard_maximum}"),
                });
            }
        }
        if self.max_log_metadata_value_bytes > self.max_log_metadata_bytes {
            return Err(HudiFailure::InvalidConfiguration {
                message: "maxLogMetadataValueBytes cannot exceed maxLogMetadataBytes".to_string(),
            });
        }
        if self.max_raw_value_bytes > self.max_evidence_bytes {
            return Err(HudiFailure::InvalidConfiguration {
                message: "maxRawValueBytes cannot exceed maxEvidenceBytes".to_string(),
            });
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OpaqueHudiSelection(pub(crate) String);

impl OpaqueHudiSelection {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct HudiNodeRef(pub(crate) String);

impl HudiNodeRef {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HudiBoundInstant {
    pub requested_time: String,
    pub completion_time: Option<String>,
    pub action: String,
    pub table_version: String,
    pub timeline_layout_version: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HudiFingerprints {
    pub properties_sha256: String,
    pub timeline_sha256: String,
    pub log_sha256: String,
    pub closure_sha256: String,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TimelineOccurrenceSource {
    Active,
    History,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TimelineOccurrenceState {
    Requested,
    Inflight,
    Completed,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineOccurrence {
    pub node_ref: String,
    pub relative_path: String,
    pub requested_time: String,
    pub completion_time: Option<String>,
    pub action: String,
    pub state: TimelineOccurrenceState,
    pub source: TimelineOccurrenceSource,
    pub bytes: String,
    pub sha256: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstantMetadataEvidence {
    pub occurrence_ref: String,
    pub operation_type: Option<String>,
    pub total_records_written: Option<String>,
    pub total_records_deleted: Option<String>,
    pub partition_write_stat_groups: String,
    pub raw_value_ref: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HudiTableContract {
    pub table_name: String,
    pub database_name: Option<String>,
    pub table_type: String,
    pub table_version: String,
    pub timeline_layout_version: String,
    pub base_file_format: String,
    pub record_keys: Vec<String>,
    pub partition_fields: Vec<String>,
    pub precombine_field: Option<String>,
    pub record_merge_mode: Option<String>,
    pub key_generator: Option<String>,
    pub create_schema_sha256: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PartitionEvidence {
    pub node_ref: String,
    pub path: String,
    pub file_group_count: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileGroupEvidence {
    pub node_ref: String,
    pub partition_path: String,
    pub file_id: String,
    pub active_slice_ref: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileSliceEvidence {
    pub node_ref: String,
    pub partition_path: String,
    pub file_id: String,
    pub creation_instant: String,
    pub base_artifact_ref: Option<String>,
    pub log_artifact_refs: Vec<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum HudiArtifactKind {
    BaseFile,
    LogFile,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HudiArtifactEvidence {
    pub node_ref: String,
    #[serde(rename = "artifactKind")]
    pub kind: HudiArtifactKind,
    pub relative_path: String,
    pub file_id: String,
    pub extension: String,
    pub bytes: String,
    pub revision: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HudiLogBlockSummary {
    pub node_ref: String,
    pub log_artifact_ref: String,
    pub ordinal: String,
    pub file_format_version: String,
    pub block_type: String,
    pub instant_time: Option<String>,
    pub target_instant_time: Option<String>,
    pub compacted_block_times: Vec<String>,
    pub block_identifier: Option<String>,
    pub is_partial: Option<String>,
    pub content_bytes: String,
    pub header_entries: String,
    pub footer_entries: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HudiOperationEvidence {
    pub commits: String,
    pub delta_commits: String,
    pub replace_commits: String,
    pub rollbacks: String,
    pub cleans: String,
    pub compactions: String,
    pub log_compactions: String,
    pub clusterings: String,
    pub rollback_command_blocks: String,
    pub compacted_source_references: String,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CapabilityDisposition {
    Supported,
    Conditional,
    Unsupported,
    NotApplicable,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HudiCapability {
    pub family: String,
    pub disposition: CapabilityDisposition,
    pub reason: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RawRetainedValue {
    pub value_ref: String,
    pub label: String,
    pub utf8_prefix: String,
    pub retained_bytes: String,
    pub source_bytes: String,
    pub truncated: bool,
    pub sha256: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveBaseFileSubject {
    pub file_ref: String,
    pub artifact_ref: String,
    pub relative_path: String,
    pub bytes: String,
    pub format: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderInventoryEntry {
    pub relative_path: String,
    pub bytes: String,
    pub revision: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderInventory {
    pub closure_sha256: String,
    pub entries: Vec<ProviderInventoryEntry>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderInventoryAudit {
    pub observed_reads: String,
    pub unique_observed_objects: String,
    pub unexpected_paths: Vec<String>,
    pub mutation_attempts: String,
    pub complete: bool,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HudiNumericResourceVector {
    pub retained_bytes: u64,
    pub retained_string_bytes: u64,
    pub collection_allocation_bytes: u64,
    pub raw_value_bytes: u64,
    pub witnessed_subjects: u64,
    pub provider_paths: u64,
    pub opaque_handles: u64,
    pub timeline_occurrences: u64,
    pub file_slices: u64,
    pub log_blocks: u64,
    pub active_base_files: u64,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HudiResourceAccount {
    pub numeric: HudiNumericResourceVector,
    pub agrees: bool,
    pub values: BTreeMap<String, String>,
    pub vector_sha256: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(
    tag = "status",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum HudiQueryAvailability {
    Available {
        provider_revision: String,
        workspace_datafusion: String,
        table_type: String,
        reader_version: String,
        exact_instant: bool,
        mor_execution: bool,
    },
    Disabled {
        code: String,
        reason: String,
    },
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HudiArenaRoot {
    pub arena_id: String,
    pub bound_instant: HudiBoundInstant,
    pub fingerprints: HudiFingerprints,
    pub table_contract: HudiTableContract,
    pub operations: HudiOperationEvidence,
    pub capabilities: Vec<HudiCapability>,
    pub provider_inventory: ProviderInventory,
    pub resource_account: HudiResourceAccount,
    pub metadata_source_read_bytes: String,
    pub sections: Vec<HudiSectionSummary>,
    pub query: HudiQueryAvailability,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HudiSectionSummary {
    pub kind: HudiPageKind,
    pub count: String,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum HudiPageKind {
    TimelineOccurrences,
    InstantMetadata,
    Partitions,
    FileGroups,
    FileSlices,
    Artifacts,
    LogBlocks,
    ActiveBaseFiles,
    RawValues,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HudiPageRequest {
    pub kind: HudiPageKind,
    pub parent_ref: Option<String>,
    pub offset: usize,
    pub limit: usize,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HudiAccountPage {
    pub kind: HudiPageKind,
    pub parent_ref: Option<String>,
    pub offset: String,
    pub next_offset: Option<String>,
    pub total: String,
    pub items: Vec<HudiPageItem>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum HudiPageItem {
    TimelineOccurrence(TimelineOccurrence),
    InstantMetadata(InstantMetadataEvidence),
    Partition(PartitionEvidence),
    FileGroup(FileGroupEvidence),
    FileSlice(FileSliceEvidence),
    Artifact(HudiArtifactEvidence),
    LogBlock(HudiLogBlockSummary),
    ActiveBaseFile(ActiveBaseFileSubject),
    RawValue(RawRetainedValue),
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HudiRetainedRawRequest {
    pub value_ref: String,
    pub offset: usize,
    pub length: usize,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HudiRetainedRawWindow {
    pub value_ref: String,
    pub label: String,
    pub offset: String,
    pub returned_bytes: String,
    pub retained_bytes: String,
    pub source_bytes: String,
    pub next_offset: Option<String>,
    pub truncated: bool,
    pub utf8: String,
    pub sha256: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum HudiNodeAddress {
    TimelineOccurrence { index: String },
    Partition { index: String },
    FileGroup { index: String },
    FileSlice { index: String },
    Artifact { index: String },
    LogBlock { index: String },
    RawValue { index: String },
    ActiveBaseFile { index: String },
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HudiPage<T> {
    pub items: Vec<T>,
    pub offset: String,
    pub total: String,
    pub next_offset: Option<String>,
}

#[derive(Clone, Debug, Error, Eq, PartialEq)]
pub enum HudiFailure {
    #[error("invalid Hudi module configuration: {message}")]
    InvalidConfiguration { message: String },
    #[error("unsupported local Hudi source scheme: {scheme}")]
    UnsupportedScheme { scheme: String },
    #[error("Hudi selection reference is unknown or expired")]
    UnknownSelection,
    #[error("Hudi source drifted for {dimension}: selected {selected}, current {current}")]
    SourceDrift {
        dimension: String,
        selected: String,
        current: String,
    },
    #[error("Hudi source path escaped its contained table root: {path}")]
    ContainmentViolation { path: String },
    #[error("Hudi object has no stable version or ETag revision: {path}")]
    UnstableObjectRevision { path: String },
    #[error("Hudi source is read-only; mutation {operation} is denied")]
    MutationDenied { operation: String },
    #[error("Hudi bound exceeded on {axis}: attempted {attempted}, limit {limit}")]
    BoundExceeded {
        axis: String,
        attempted: String,
        limit: String,
    },
    #[error("unsupported Hudi evidence/query contract {code}: {message}")]
    Unsupported { code: String, message: String },
    #[error("Hudi reference is forged or belongs to another arena")]
    ForgedReference,
    #[error("Hudi retained resource audit mismatch")]
    ResourceAuditMismatch,
    #[error("Hudi provider inventory observed paths outside the frozen closure")]
    ProviderInventoryViolation,
    #[error("invalid Hudi page request: {message}")]
    InvalidPage { message: String },
    #[error("Hudi query is unavailable: {reason}")]
    QueryUnavailable { reason: String },
    #[error("upstream Hudi failure: {message}")]
    Upstream { message: String },
    #[error("Hudi structural decode failed: {message}")]
    Decode { message: String },
}

impl HudiFailure {
    pub(crate) fn upstream(error: impl std::fmt::Display) -> Self {
        Self::Upstream {
            message: error.to_string(),
        }
    }
}
