//! Versioned, shell-adjustable defaults for future Open attempts.
//!
//! Values live here rather than in capture loops. A caller may replace the
//! policy when it constructs a Workbench; each Open attempt clones one policy
//! and therefore cannot change underneath an in-progress or published Session.

use serde::{Deserialize, Serialize};

const MEBIBYTE: u64 = 1024 * 1024;
const GIBIBYTE: u64 = 1024 * MEBIBYTE;

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenBudgetPolicy {
    pub schema_version: u32,
    pub policy_version: String,
    pub common: CommonOpenBudget,
    pub process: ProcessOpenBudget,
    pub parquet: ParquetOpenBudget,
    pub orc: OrcOpenBudget,
    pub avro: AvroOpenBudget,
    pub csv: CsvOpenBudget,
    pub paimon: PaimonOpenBudget,
    #[serde(default)]
    pub iceberg: Box<IcebergOpenBudget>,
    #[serde(default)]
    pub delta: Box<DeltaOpenBudget>,
    #[serde(default)]
    pub hudi: Box<HudiOpenBudget>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommonOpenBudget {
    pub session_retained_bytes: u64,
    pub attempt_accounted_high_water_bytes: u64,
    pub metadata_source_read_bytes: u64,
    pub witnessed_subjects: u64,
    pub provider_paths: u64,
    pub opaque_handles: u64,
    pub deadline_millis: u64,
    pub max_blocking_tasks: u32,
    pub max_open_subjects: u32,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessOpenBudget {
    pub retained_bytes: u64,
    pub sessions: u32,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ParquetOpenBudget {
    pub subject_retained_bytes: u64,
    pub footer_bytes: u64,
    pub schema_fields: u64,
    pub row_groups: u64,
    pub column_chunks: u64,
    pub pages: u64,
    pub page_header_bytes: u64,
    pub offset_index_bytes_per_subject: u64,
    pub offset_index_bytes_per_session: u64,
}

/// Standalone ORC Open limits. Paimon keeps its own aggregate family limits;
/// one ORC child is still captured through this same per-subject contract.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrcOpenBudget {
    pub subject_retained_bytes: u64,
    pub compression_block_bytes: u64,
    pub types: u64,
    pub stripes: u64,
    pub streams_per_stripe: u64,
    pub stored_section_bytes: u64,
    pub decoded_section_bytes: u64,
    pub protobuf_fields: u64,
    pub protobuf_length_bytes: u64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AvroOpenBudget {
    pub subject_retained_bytes: u64,
    pub header_bytes: u64,
    pub metadata_entries: u64,
    pub schema_nodes: u64,
    pub blocks: u64,
    pub stored_block_bytes: u64,
    pub decompressed_block_bytes: u64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CsvOpenBudget {
    pub subject_retained_bytes: u64,
    pub source_bytes: u64,
    pub header_fields: u64,
    pub records: u64,
    pub field_bytes: u64,
}

/// Limits for one exact local Iceberg metadata/Snapshot graph. File-format
/// child arenas additionally remain subject to their ordinary Parquet/ORC/Avro
/// limits and the common Session envelope.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct IcebergOpenBudget {
    pub metadata_bytes: u64,
    pub manifest_list_bytes: u64,
    pub manifest_bytes_each: u64,
    pub total_manifest_bytes: u64,
    pub manifest_occurrences: u64,
    pub manifest_artifacts: u64,
    pub manifest_entries: u64,
    pub file_identities: u64,
    pub active_file_references: u64,
    pub retained_values: u64,
    pub schema_fields: u64,
    pub partition_specs: u64,
    pub partition_fields: u64,
    pub sort_orders: u64,
    pub sort_fields: u64,
    pub snapshot_summary_entries: u64,
    pub remote_closure_retained_bytes: u64,
    pub positive_object_revisions: u64,
    pub negative_observations: u64,
    pub closure_members: u64,
}

impl Default for IcebergOpenBudget {
    fn default() -> Self {
        Self {
            metadata_bytes: 8 * MEBIBYTE,
            manifest_list_bytes: 32 * MEBIBYTE,
            manifest_bytes_each: 64 * MEBIBYTE,
            total_manifest_bytes: 192 * MEBIBYTE,
            manifest_occurrences: 16_384,
            manifest_artifacts: 16_384,
            manifest_entries: 1_000_000,
            file_identities: 1_000_000,
            active_file_references: 20_000,
            retained_values: 16_386,
            schema_fields: 8_192,
            partition_specs: 1_024,
            partition_fields: 8_192,
            sort_orders: 1_024,
            sort_fields: 8_192,
            snapshot_summary_entries: 10_000,
            remote_closure_retained_bytes: 16 * MEBIBYTE,
            positive_object_revisions: 2_046,
            negative_observations: 2,
            closure_members: 2_048,
        }
    }
}

/// Limits for one exact local Delta Log Version arena and its complete
/// provider inventory. Parquet leaf arenas remain subject to their ordinary
/// file-format and common Session limits.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct DeltaOpenBudget {
    pub retained_bytes: u64,
    pub log_artifacts: u64,
    pub log_bytes: u64,
    pub raw_artifact_bytes_each: u64,
    pub action_occurrences: u64,
    pub active_files: u64,
    pub tombstones: u64,
    pub deletion_vectors: u64,
    pub provider_inventory_entries: u64,
    pub provider_inventory_bytes: u64,
    pub page_size: u64,
    pub remote_closure_retained_bytes: u64,
    pub positive_object_revisions: u64,
    pub negative_observations: u64,
    pub closure_members: u64,
}

impl Default for DeltaOpenBudget {
    fn default() -> Self {
        Self {
            retained_bytes: 192 * MEBIBYTE,
            log_artifacts: 20_000,
            log_bytes: 128 * MEBIBYTE,
            raw_artifact_bytes_each: 32 * MEBIBYTE,
            action_occurrences: 500_000,
            active_files: 20_000,
            tombstones: 100_000,
            deletion_vectors: 20_000,
            provider_inventory_entries: 32_768,
            provider_inventory_bytes: 384 * MEBIBYTE,
            page_size: 100,
            remote_closure_retained_bytes: 16 * MEBIBYTE,
            positive_object_revisions: 2_046,
            negative_observations: 2,
            closure_members: 2_048,
        }
    }
}

/// Limits for one exact local Hudi completed-Instant arena and its guarded
/// provider inventory. Base/log payload bytes are not retained at Open.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HudiOpenBudget {
    pub retained_bytes: u64,
    pub retained_string_bytes: u64,
    pub collection_allocation_bytes: u64,
    pub raw_value_bytes: u64,
    pub witnessed_subjects: u64,
    pub provider_paths: u64,
    pub opaque_handles: u64,
    pub timeline_occurrences: u64,
    pub file_slices: u64,
    pub log_files: u64,
    pub log_blocks: u64,
    pub active_base_files: u64,
    pub evidence_bytes: u64,
    pub single_evidence_object_bytes: u64,
    pub log_metadata_entries: u64,
    pub log_metadata_value_bytes: u64,
    pub log_metadata_bytes: u64,
    pub compacted_block_times: u64,
    pub page_size: u64,
    pub remote_closure_retained_bytes: u64,
    pub positive_object_revisions: u64,
    pub negative_observations: u64,
    pub closure_members: u64,
}

impl Default for HudiOpenBudget {
    fn default() -> Self {
        Self {
            retained_bytes: 192 * MEBIBYTE,
            retained_string_bytes: 64 * MEBIBYTE,
            collection_allocation_bytes: 128 * MEBIBYTE,
            raw_value_bytes: 64 * 1024,
            witnessed_subjects: 32_768,
            provider_paths: 32_768,
            opaque_handles: 20_001,
            timeline_occurrences: 20_000,
            file_slices: 20_000,
            log_files: 40_000,
            log_blocks: 100_000,
            active_base_files: 20_000,
            evidence_bytes: 32 * MEBIBYTE,
            single_evidence_object_bytes: 8 * MEBIBYTE,
            log_metadata_entries: 256,
            log_metadata_value_bytes: 64 * 1024,
            log_metadata_bytes: 256 * 1024,
            compacted_block_times: 10_000,
            page_size: 100,
            remote_closure_retained_bytes: 16 * MEBIBYTE,
            positive_object_revisions: 2_046,
            negative_observations: 2,
            closure_members: 2_048,
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaimonOpenBudget {
    pub snapshot_json_bytes: u64,
    pub schema_json_bytes: u64,
    pub manifest_artifact_bytes: u64,
    pub all_manifest_artifact_bytes: u64,
    pub manifest_occurrences: u64,
    pub manifest_artifacts: u64,
    pub manifest_entries: u64,
    pub file_identities: u64,
    pub active_files: u64,
    pub file_references: u64,
    pub retained_large_value_bytes: u64,
    pub retained_value_window_bytes: u64,
    pub child_row_groups: u64,
    pub child_column_chunks: u64,
    pub child_pages: u64,
    pub pinned_table_handles: u64,
    pub current_revision: PaimonCurrentRevisionBudget,
    pub history: PaimonHistoryBudget,
    pub remote_closure: PaimonRemoteClosureBudget,
    pub physical_structure: PaimonPhysicalStructureBudget,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaimonCurrentRevisionBudget {
    pub incremental_retained_bytes: u64,
    pub data_file_identity_references: u64,
    pub partition_identities: u64,
    pub bucket_coordinates: u64,
    pub index_entry_occurrences: u64,
    pub deletion_vector_declarations: u64,
    pub artifact_references: u64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaimonHistoryBudget {
    pub branches: u64,
    pub snapshots: u64,
    pub schemas: u64,
    pub tags: u64,
    pub gap_intervals: u64,
    pub selector_references: u64,
    pub one_snapshot_root_bytes: u64,
    pub one_schema_root_bytes: u64,
    pub one_tag_root_bytes: u64,
    pub all_raw_root_bytes: u64,
    pub incremental_retained_bytes: u64,
    pub metadata_source_read_bytes: u64,
    pub capture_deadline_millis: u64,
    pub final_validation_reserve_millis: u64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaimonRemoteClosureBudget {
    pub positive_object_revisions: u64,
    pub negative_observations: u64,
    pub closure_members: u64,
    pub retained_bytes: u64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaimonPhysicalStructureBudget {
    pub retained_bytes: u64,
    pub working_high_water_bytes: u64,
    pub metadata_source_read_bytes: u64,
    pub remote_wire_body_bytes: u64,
    pub capture_deadline_millis: u64,
    pub final_validation_reserve_millis: u64,
    pub orc: PaimonOrcStructureBudget,
    pub avro: PaimonAvroStructureBudget,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaimonOrcStructureBudget {
    pub normalized_records: u64,
    pub normalized_records_per_subject: u64,
    pub logical_type_nodes_per_subject: u64,
    pub user_metadata_entries_per_subject: u64,
    pub user_metadata_entries_per_family: u64,
    pub string_bytes: u64,
    pub string_bytes_per_subject: u64,
    pub string_bytes_per_family: u64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaimonAvroStructureBudget {
    pub blocks: u64,
    pub blocks_per_subject: u64,
    pub schema_nodes_per_subject: u64,
    pub schema_nodes_per_family: u64,
    pub metadata_entries_per_subject: u64,
    pub metadata_entries_per_family: u64,
    pub warnings_per_subject: u64,
    pub warnings_per_family: u64,
    pub string_bytes: u64,
    pub string_bytes_per_subject: u64,
    pub string_bytes_per_family: u64,
}

impl Default for OpenBudgetPolicy {
    fn default() -> Self {
        Self {
            schema_version: 2,
            policy_version: "open-budget-v2".to_string(),
            common: CommonOpenBudget {
                session_retained_bytes: 256 * MEBIBYTE,
                attempt_accounted_high_water_bytes: 512 * MEBIBYTE,
                metadata_source_read_bytes: 512 * MEBIBYTE,
                witnessed_subjects: 32_768,
                provider_paths: 32_768,
                opaque_handles: 20_001,
                deadline_millis: 60_000,
                max_blocking_tasks: 4,
                max_open_subjects: 4,
            },
            process: ProcessOpenBudget {
                retained_bytes: GIBIBYTE,
                sessions: 32,
            },
            parquet: ParquetOpenBudget {
                subject_retained_bytes: 192 * MEBIBYTE,
                footer_bytes: 64 * MEBIBYTE,
                schema_fields: 8_192,
                row_groups: 16_384,
                column_chunks: 262_144,
                pages: 500_000,
                page_header_bytes: 64 * 1024,
                offset_index_bytes_per_subject: 16 * MEBIBYTE,
                offset_index_bytes_per_session: 64 * MEBIBYTE,
            },
            orc: OrcOpenBudget {
                subject_retained_bytes: 192 * MEBIBYTE,
                compression_block_bytes: 128 * MEBIBYTE,
                types: 65_536,
                stripes: 100_000,
                streams_per_stripe: 1_000_000,
                stored_section_bytes: 128 * MEBIBYTE,
                decoded_section_bytes: 128 * MEBIBYTE,
                protobuf_fields: 65_536,
                protobuf_length_bytes: 128 * MEBIBYTE,
            },
            avro: AvroOpenBudget {
                subject_retained_bytes: 192 * MEBIBYTE,
                header_bytes: 8 * MEBIBYTE,
                metadata_entries: 4_096,
                schema_nodes: 8_192,
                blocks: 100_000,
                stored_block_bytes: 128 * MEBIBYTE,
                decompressed_block_bytes: 128 * MEBIBYTE,
            },
            csv: CsvOpenBudget {
                subject_retained_bytes: 64 * MEBIBYTE,
                source_bytes: 24 * MEBIBYTE,
                header_fields: 8_192,
                records: 1_000_000,
                field_bytes: MEBIBYTE,
            },
            paimon: PaimonOpenBudget {
                snapshot_json_bytes: 8 * MEBIBYTE,
                schema_json_bytes: 8 * MEBIBYTE,
                manifest_artifact_bytes: 64 * MEBIBYTE,
                all_manifest_artifact_bytes: 128 * MEBIBYTE,
                manifest_occurrences: 8_192,
                manifest_artifacts: 8_192,
                manifest_entries: 20_000,
                file_identities: 20_000,
                active_files: 20_000,
                file_references: 20_000,
                retained_large_value_bytes: 64 * MEBIBYTE,
                retained_value_window_bytes: 64 * 1024,
                child_row_groups: 65_536,
                child_column_chunks: 262_144,
                child_pages: 500_000,
                pinned_table_handles: 1,
                current_revision: PaimonCurrentRevisionBudget {
                    incremental_retained_bytes: 16 * MEBIBYTE,
                    data_file_identity_references: 20_000,
                    partition_identities: 20_000,
                    bucket_coordinates: 20_000,
                    index_entry_occurrences: 8_192,
                    deletion_vector_declarations: 20_000,
                    artifact_references: 20_000,
                },
                history: PaimonHistoryBudget {
                    branches: 64,
                    snapshots: 128,
                    schemas: 128,
                    tags: 256,
                    gap_intervals: 256,
                    selector_references: 512,
                    one_snapshot_root_bytes: MEBIBYTE,
                    one_schema_root_bytes: MEBIBYTE,
                    one_tag_root_bytes: MEBIBYTE,
                    all_raw_root_bytes: 16 * MEBIBYTE,
                    incremental_retained_bytes: 16 * MEBIBYTE,
                    metadata_source_read_bytes: 16 * MEBIBYTE,
                    capture_deadline_millis: 15_000,
                    final_validation_reserve_millis: 10_000,
                },
                remote_closure: PaimonRemoteClosureBudget {
                    positive_object_revisions: 2_048,
                    negative_observations: 512,
                    closure_members: 2_048,
                    retained_bytes: 16 * MEBIBYTE,
                },
                physical_structure: PaimonPhysicalStructureBudget {
                    retained_bytes: 64 * MEBIBYTE,
                    working_high_water_bytes: 128 * MEBIBYTE,
                    metadata_source_read_bytes: 64 * MEBIBYTE,
                    remote_wire_body_bytes: 128 * MEBIBYTE,
                    capture_deadline_millis: 15_000,
                    final_validation_reserve_millis: 10_000,
                    orc: PaimonOrcStructureBudget {
                        normalized_records: 100_000,
                        normalized_records_per_subject: 100_000,
                        logical_type_nodes_per_subject: 8_192,
                        user_metadata_entries_per_subject: 4_096,
                        user_metadata_entries_per_family: 16_384,
                        string_bytes: MEBIBYTE,
                        string_bytes_per_subject: 8 * MEBIBYTE,
                        string_bytes_per_family: 16 * MEBIBYTE,
                    },
                    avro: PaimonAvroStructureBudget {
                        blocks: 100_000,
                        blocks_per_subject: 100_000,
                        schema_nodes_per_subject: 8_192,
                        schema_nodes_per_family: 65_536,
                        metadata_entries_per_subject: 4_096,
                        metadata_entries_per_family: 16_384,
                        warnings_per_subject: 256,
                        warnings_per_family: 1_024,
                        string_bytes: MEBIBYTE,
                        string_bytes_per_subject: 8 * MEBIBYTE,
                        string_bytes_per_family: 16 * MEBIBYTE,
                    },
                },
            },
            iceberg: Box::new(IcebergOpenBudget::default()),
            delta: Box::new(DeltaOpenBudget::default()),
            hudi: Box::new(HudiOpenBudget::default()),
        }
    }
}

impl OpenBudgetPolicy {
    /// Validates a policy supplied by a future settings panel or another shell.
    /// The runtime never silently clamps an invalid value.
    pub fn validate(&self) -> Result<(), String> {
        if self.schema_version != 2 {
            return Err(format!(
                "Unsupported Open budget schema version `{}`",
                self.schema_version
            ));
        }
        if self.policy_version.trim().is_empty() {
            return Err("Open budget policyVersion must not be empty".to_string());
        }

        let positive = [
            (
                "common.sessionRetainedBytes",
                self.common.session_retained_bytes,
            ),
            (
                "common.attemptAccountedHighWaterBytes",
                self.common.attempt_accounted_high_water_bytes,
            ),
            (
                "common.metadataSourceReadBytes",
                self.common.metadata_source_read_bytes,
            ),
            ("common.witnessedSubjects", self.common.witnessed_subjects),
            ("common.providerPaths", self.common.provider_paths),
            ("common.opaqueHandles", self.common.opaque_handles),
            ("common.deadlineMillis", self.common.deadline_millis),
            ("process.retainedBytes", self.process.retained_bytes),
            ("process.sessions", u64::from(self.process.sessions)),
            (
                "parquet.subjectRetainedBytes",
                self.parquet.subject_retained_bytes,
            ),
            ("parquet.footerBytes", self.parquet.footer_bytes),
            ("parquet.schemaFields", self.parquet.schema_fields),
            ("parquet.rowGroups", self.parquet.row_groups),
            ("parquet.columnChunks", self.parquet.column_chunks),
            ("parquet.pages", self.parquet.pages),
            ("parquet.pageHeaderBytes", self.parquet.page_header_bytes),
            (
                "parquet.offsetIndexBytesPerSubject",
                self.parquet.offset_index_bytes_per_subject,
            ),
            (
                "parquet.offsetIndexBytesPerSession",
                self.parquet.offset_index_bytes_per_session,
            ),
            ("orc.subjectRetainedBytes", self.orc.subject_retained_bytes),
            (
                "orc.compressionBlockBytes",
                self.orc.compression_block_bytes,
            ),
            ("orc.types", self.orc.types),
            ("orc.stripes", self.orc.stripes),
            ("orc.streamsPerStripe", self.orc.streams_per_stripe),
            ("orc.storedSectionBytes", self.orc.stored_section_bytes),
            ("orc.decodedSectionBytes", self.orc.decoded_section_bytes),
            ("orc.protobufFields", self.orc.protobuf_fields),
            ("orc.protobufLengthBytes", self.orc.protobuf_length_bytes),
            (
                "avro.subjectRetainedBytes",
                self.avro.subject_retained_bytes,
            ),
            ("avro.headerBytes", self.avro.header_bytes),
            ("avro.metadataEntries", self.avro.metadata_entries),
            ("avro.schemaNodes", self.avro.schema_nodes),
            ("avro.blocks", self.avro.blocks),
            ("avro.storedBlockBytes", self.avro.stored_block_bytes),
            (
                "avro.decompressedBlockBytes",
                self.avro.decompressed_block_bytes,
            ),
            ("csv.subjectRetainedBytes", self.csv.subject_retained_bytes),
            ("csv.sourceBytes", self.csv.source_bytes),
            ("csv.headerFields", self.csv.header_fields),
            ("csv.records", self.csv.records),
            ("csv.fieldBytes", self.csv.field_bytes),
            ("iceberg.metadataBytes", self.iceberg.metadata_bytes),
            (
                "iceberg.manifestListBytes",
                self.iceberg.manifest_list_bytes,
            ),
            (
                "iceberg.manifestBytesEach",
                self.iceberg.manifest_bytes_each,
            ),
            (
                "iceberg.totalManifestBytes",
                self.iceberg.total_manifest_bytes,
            ),
            (
                "iceberg.manifestOccurrences",
                self.iceberg.manifest_occurrences,
            ),
            ("iceberg.manifestArtifacts", self.iceberg.manifest_artifacts),
            ("iceberg.manifestEntries", self.iceberg.manifest_entries),
            ("iceberg.fileIdentities", self.iceberg.file_identities),
            (
                "iceberg.activeFileReferences",
                self.iceberg.active_file_references,
            ),
            ("iceberg.retainedValues", self.iceberg.retained_values),
            ("iceberg.schemaFields", self.iceberg.schema_fields),
            ("iceberg.partitionSpecs", self.iceberg.partition_specs),
            ("iceberg.partitionFields", self.iceberg.partition_fields),
            ("iceberg.sortOrders", self.iceberg.sort_orders),
            ("iceberg.sortFields", self.iceberg.sort_fields),
            (
                "iceberg.snapshotSummaryEntries",
                self.iceberg.snapshot_summary_entries,
            ),
            (
                "iceberg.remoteClosureRetainedBytes",
                self.iceberg.remote_closure_retained_bytes,
            ),
            (
                "iceberg.positiveObjectRevisions",
                self.iceberg.positive_object_revisions,
            ),
            (
                "iceberg.negativeObservations",
                self.iceberg.negative_observations,
            ),
            ("iceberg.closureMembers", self.iceberg.closure_members),
            ("delta.retainedBytes", self.delta.retained_bytes),
            ("delta.logArtifacts", self.delta.log_artifacts),
            ("delta.logBytes", self.delta.log_bytes),
            (
                "delta.rawArtifactBytesEach",
                self.delta.raw_artifact_bytes_each,
            ),
            ("delta.actionOccurrences", self.delta.action_occurrences),
            ("delta.activeFiles", self.delta.active_files),
            ("delta.tombstones", self.delta.tombstones),
            ("delta.deletionVectors", self.delta.deletion_vectors),
            (
                "delta.providerInventoryEntries",
                self.delta.provider_inventory_entries,
            ),
            (
                "delta.providerInventoryBytes",
                self.delta.provider_inventory_bytes,
            ),
            ("delta.pageSize", self.delta.page_size),
            (
                "delta.remoteClosureRetainedBytes",
                self.delta.remote_closure_retained_bytes,
            ),
            (
                "delta.positiveObjectRevisions",
                self.delta.positive_object_revisions,
            ),
            (
                "delta.negativeObservations",
                self.delta.negative_observations,
            ),
            ("delta.closureMembers", self.delta.closure_members),
            ("hudi.retainedBytes", self.hudi.retained_bytes),
            ("hudi.retainedStringBytes", self.hudi.retained_string_bytes),
            (
                "hudi.collectionAllocationBytes",
                self.hudi.collection_allocation_bytes,
            ),
            ("hudi.rawValueBytes", self.hudi.raw_value_bytes),
            ("hudi.witnessedSubjects", self.hudi.witnessed_subjects),
            ("hudi.providerPaths", self.hudi.provider_paths),
            ("hudi.opaqueHandles", self.hudi.opaque_handles),
            ("hudi.timelineOccurrences", self.hudi.timeline_occurrences),
            ("hudi.fileSlices", self.hudi.file_slices),
            ("hudi.logFiles", self.hudi.log_files),
            ("hudi.logBlocks", self.hudi.log_blocks),
            ("hudi.activeBaseFiles", self.hudi.active_base_files),
            ("hudi.evidenceBytes", self.hudi.evidence_bytes),
            (
                "hudi.singleEvidenceObjectBytes",
                self.hudi.single_evidence_object_bytes,
            ),
            ("hudi.logMetadataEntries", self.hudi.log_metadata_entries),
            (
                "hudi.logMetadataValueBytes",
                self.hudi.log_metadata_value_bytes,
            ),
            ("hudi.logMetadataBytes", self.hudi.log_metadata_bytes),
            ("hudi.compactedBlockTimes", self.hudi.compacted_block_times),
            ("hudi.pageSize", self.hudi.page_size),
            (
                "hudi.remoteClosureRetainedBytes",
                self.hudi.remote_closure_retained_bytes,
            ),
            (
                "hudi.positiveObjectRevisions",
                self.hudi.positive_object_revisions,
            ),
            ("hudi.negativeObservations", self.hudi.negative_observations),
            ("hudi.closureMembers", self.hudi.closure_members),
            ("paimon.snapshotJsonBytes", self.paimon.snapshot_json_bytes),
            ("paimon.schemaJsonBytes", self.paimon.schema_json_bytes),
            (
                "paimon.manifestArtifactBytes",
                self.paimon.manifest_artifact_bytes,
            ),
            (
                "paimon.allManifestArtifactBytes",
                self.paimon.all_manifest_artifact_bytes,
            ),
            (
                "paimon.manifestOccurrences",
                self.paimon.manifest_occurrences,
            ),
            ("paimon.manifestArtifacts", self.paimon.manifest_artifacts),
            ("paimon.manifestEntries", self.paimon.manifest_entries),
            ("paimon.fileIdentities", self.paimon.file_identities),
            ("paimon.activeFiles", self.paimon.active_files),
            ("paimon.fileReferences", self.paimon.file_references),
            (
                "paimon.retainedLargeValueBytes",
                self.paimon.retained_large_value_bytes,
            ),
            (
                "paimon.retainedValueWindowBytes",
                self.paimon.retained_value_window_bytes,
            ),
            ("paimon.childRowGroups", self.paimon.child_row_groups),
            ("paimon.childColumnChunks", self.paimon.child_column_chunks),
            ("paimon.childPages", self.paimon.child_pages),
            (
                "paimon.pinnedTableHandles",
                self.paimon.pinned_table_handles,
            ),
        ];
        if let Some((field, _)) = positive.into_iter().find(|(_, value)| *value == 0) {
            return Err(format!("Open budget `{field}` must be greater than zero"));
        }
        let v2_positive = [
            (
                "paimon.currentRevision.incrementalRetainedBytes",
                self.paimon.current_revision.incremental_retained_bytes,
            ),
            (
                "paimon.currentRevision.dataFileIdentityReferences",
                self.paimon.current_revision.data_file_identity_references,
            ),
            (
                "paimon.currentRevision.partitionIdentities",
                self.paimon.current_revision.partition_identities,
            ),
            (
                "paimon.currentRevision.bucketCoordinates",
                self.paimon.current_revision.bucket_coordinates,
            ),
            (
                "paimon.currentRevision.indexEntryOccurrences",
                self.paimon.current_revision.index_entry_occurrences,
            ),
            (
                "paimon.currentRevision.deletionVectorDeclarations",
                self.paimon.current_revision.deletion_vector_declarations,
            ),
            (
                "paimon.currentRevision.artifactReferences",
                self.paimon.current_revision.artifact_references,
            ),
            ("paimon.history.branches", self.paimon.history.branches),
            ("paimon.history.snapshots", self.paimon.history.snapshots),
            ("paimon.history.schemas", self.paimon.history.schemas),
            ("paimon.history.tags", self.paimon.history.tags),
            (
                "paimon.history.gapIntervals",
                self.paimon.history.gap_intervals,
            ),
            (
                "paimon.history.selectorReferences",
                self.paimon.history.selector_references,
            ),
            (
                "paimon.history.oneSnapshotRootBytes",
                self.paimon.history.one_snapshot_root_bytes,
            ),
            (
                "paimon.history.oneSchemaRootBytes",
                self.paimon.history.one_schema_root_bytes,
            ),
            (
                "paimon.history.oneTagRootBytes",
                self.paimon.history.one_tag_root_bytes,
            ),
            (
                "paimon.history.allRawRootBytes",
                self.paimon.history.all_raw_root_bytes,
            ),
            (
                "paimon.history.incrementalRetainedBytes",
                self.paimon.history.incremental_retained_bytes,
            ),
            (
                "paimon.history.metadataSourceReadBytes",
                self.paimon.history.metadata_source_read_bytes,
            ),
            (
                "paimon.history.captureDeadlineMillis",
                self.paimon.history.capture_deadline_millis,
            ),
            (
                "paimon.history.finalValidationReserveMillis",
                self.paimon.history.final_validation_reserve_millis,
            ),
            (
                "paimon.remoteClosure.positiveObjectRevisions",
                self.paimon.remote_closure.positive_object_revisions,
            ),
            (
                "paimon.remoteClosure.negativeObservations",
                self.paimon.remote_closure.negative_observations,
            ),
            (
                "paimon.remoteClosure.closureMembers",
                self.paimon.remote_closure.closure_members,
            ),
            (
                "paimon.remoteClosure.retainedBytes",
                self.paimon.remote_closure.retained_bytes,
            ),
            (
                "paimon.physicalStructure.retainedBytes",
                self.paimon.physical_structure.retained_bytes,
            ),
            (
                "paimon.physicalStructure.workingHighWaterBytes",
                self.paimon.physical_structure.working_high_water_bytes,
            ),
            (
                "paimon.physicalStructure.metadataSourceReadBytes",
                self.paimon.physical_structure.metadata_source_read_bytes,
            ),
            (
                "paimon.physicalStructure.remoteWireBodyBytes",
                self.paimon.physical_structure.remote_wire_body_bytes,
            ),
            (
                "paimon.physicalStructure.captureDeadlineMillis",
                self.paimon.physical_structure.capture_deadline_millis,
            ),
            (
                "paimon.physicalStructure.finalValidationReserveMillis",
                self.paimon
                    .physical_structure
                    .final_validation_reserve_millis,
            ),
        ];
        if let Some((field, _)) = v2_positive.into_iter().find(|(_, value)| *value == 0) {
            return Err(format!("Open budget `{field}` must be greater than zero"));
        }
        for (field, value) in [
            ("common.maxBlockingTasks", self.common.max_blocking_tasks),
            ("common.maxOpenSubjects", self.common.max_open_subjects),
        ] {
            if !(1..=32).contains(&value) {
                return Err(format!("Open budget `{field}` must be between 1 and 32"));
            }
        }

        if self.parquet.subject_retained_bytes > self.common.session_retained_bytes {
            return Err(
                "Parquet subject retained bytes cannot exceed Session retained bytes".to_string(),
            );
        }
        if self.orc.subject_retained_bytes > self.common.session_retained_bytes {
            return Err(
                "ORC subject retained bytes cannot exceed Session retained bytes".to_string(),
            );
        }
        if self.avro.subject_retained_bytes > self.common.session_retained_bytes {
            return Err(
                "Avro subject retained bytes cannot exceed Session retained bytes".to_string(),
            );
        }
        if self.csv.subject_retained_bytes > self.common.session_retained_bytes
            || self.csv.source_bytes > self.common.metadata_source_read_bytes
        {
            return Err("CSV limits exceed the common Open envelope".to_string());
        }
        if self.avro.decompressed_block_bytes > self.common.attempt_accounted_high_water_bytes
            || self.avro.header_bytes > self.common.metadata_source_read_bytes
        {
            return Err("Avro byte limits exceed the common Open envelope".to_string());
        }
        if self.orc.decoded_section_bytes > self.common.attempt_accounted_high_water_bytes
            || self.orc.stored_section_bytes > self.common.metadata_source_read_bytes
        {
            return Err("ORC section limits exceed the common Open envelope".to_string());
        }
        if self.common.session_retained_bytes > self.common.attempt_accounted_high_water_bytes {
            return Err(
                "Session retained bytes cannot exceed attempt accounted high-water bytes"
                    .to_string(),
            );
        }
        if self.common.session_retained_bytes > self.process.retained_bytes {
            return Err("Session retained bytes cannot exceed process retained bytes".to_string());
        }
        if self.parquet.footer_bytes > self.parquet.subject_retained_bytes {
            return Err("Parquet footer bytes cannot exceed subject retained bytes".to_string());
        }
        if self.parquet.offset_index_bytes_per_subject > self.parquet.offset_index_bytes_per_session
        {
            return Err(
                "Per-subject Offset Index bytes cannot exceed per-Session Offset Index bytes"
                    .to_string(),
            );
        }
        if self.paimon.manifest_artifact_bytes > self.paimon.all_manifest_artifact_bytes {
            return Err(
                "One manifest artifact cannot exceed the all-artifact byte budget".to_string(),
            );
        }
        if self.iceberg.manifest_bytes_each > self.iceberg.total_manifest_bytes {
            return Err(
                "One Iceberg Manifest cannot exceed the all-Manifest byte budget".to_string(),
            );
        }
        if self.iceberg.active_file_references > self.iceberg.file_identities
            || self.iceberg.manifest_artifacts > self.iceberg.manifest_occurrences
            || self.iceberg.positive_object_revisions > self.iceberg.closure_members
            || self.iceberg.negative_observations > self.iceberg.closure_members
            || self
                .iceberg
                .positive_object_revisions
                .checked_add(self.iceberg.negative_observations)
                .is_none_or(|total| total > self.iceberg.closure_members)
            || self.iceberg.remote_closure_retained_bytes > self.common.session_retained_bytes
            || self.iceberg.closure_members > self.common.witnessed_subjects
        {
            return Err("Iceberg limits exceed their format owner limits".to_string());
        }
        if self.delta.raw_artifact_bytes_each > self.delta.log_bytes
            || self.delta.active_files > self.delta.provider_inventory_entries
            || self.delta.deletion_vectors > self.delta.provider_inventory_entries
            || self.delta.log_artifacts > self.delta.provider_inventory_entries
            || self.delta.page_size > 500
            || self.delta.positive_object_revisions > self.delta.closure_members
            || self.delta.negative_observations > self.delta.closure_members
            || self
                .delta
                .positive_object_revisions
                .checked_add(self.delta.negative_observations)
                .is_none_or(|total| total > self.delta.closure_members)
            || self.delta.remote_closure_retained_bytes > self.common.session_retained_bytes
            || self.delta.closure_members > self.common.witnessed_subjects
        {
            return Err("Delta limits exceed their format owner or common limits".to_string());
        }
        let delta_source_bytes = self
            .delta
            .log_bytes
            .checked_add(self.delta.provider_inventory_bytes)
            .ok_or_else(|| "Delta source-read byte limits overflowed".to_string())?;
        if delta_source_bytes > self.common.metadata_source_read_bytes {
            return Err("Delta source-read limits exceed the common Open envelope".to_string());
        }
        if self.hudi.retained_bytes > self.common.session_retained_bytes
            || self.hudi.evidence_bytes > self.common.metadata_source_read_bytes
            || self.hudi.single_evidence_object_bytes > self.hudi.evidence_bytes
            || self.hudi.raw_value_bytes > self.hudi.evidence_bytes
            || self.hudi.log_metadata_value_bytes > self.hudi.log_metadata_bytes
            || self.hudi.active_base_files > self.hudi.file_slices
            || self.hudi.page_size > 500
            || self.hudi.positive_object_revisions > self.hudi.closure_members
            || self.hudi.negative_observations > self.hudi.closure_members
        {
            return Err("Hudi limits exceed their format owner or common limits".to_string());
        }
        if self
            .hudi
            .positive_object_revisions
            .checked_add(self.hudi.negative_observations)
            != Some(self.hudi.closure_members)
        {
            return Err(
                "Hudi positive and negative observations must equal closureMembers".to_owned(),
            );
        }
        if self.paimon.active_files > self.paimon.file_identities
            || self.paimon.active_files > self.paimon.file_references
        {
            return Err(
                "Paimon active files cannot exceed identities or File References".to_string(),
            );
        }
        if self.paimon.current_revision.incremental_retained_bytes
            > self.common.session_retained_bytes
        {
            return Err(
                "Current Revision incremental retained bytes cannot exceed Session retained bytes"
                    .to_string(),
            );
        }
        if self.paimon.current_revision.data_file_identity_references > self.paimon.file_identities
            || self.paimon.current_revision.partition_identities > self.paimon.file_identities
            || self.paimon.current_revision.bucket_coordinates > self.paimon.file_identities
        {
            return Err(
                "Current Revision ordinary identity and layout limits cannot exceed the Paimon file-identity owner"
                    .to_string(),
            );
        }

        let selector_population = self
            .paimon
            .history
            .branches
            .checked_add(self.paimon.history.snapshots)
            .and_then(|value| value.checked_add(self.paimon.history.tags))
            .ok_or_else(|| "Paimon History selector population overflowed".to_string())?;
        if selector_population > self.paimon.history.selector_references {
            return Err(
                "Paimon History branches, snapshots, and tags cannot exceed selector references"
                    .to_string(),
            );
        }
        if self.paimon.history.incremental_retained_bytes > self.common.session_retained_bytes
            || self.paimon.history.metadata_source_read_bytes
                > self.common.metadata_source_read_bytes
            || self.paimon.history.one_snapshot_root_bytes > self.paimon.history.all_raw_root_bytes
            || self.paimon.history.one_schema_root_bytes > self.paimon.history.all_raw_root_bytes
            || self.paimon.history.one_tag_root_bytes > self.paimon.history.all_raw_root_bytes
        {
            return Err("Paimon History byte limits exceed their owning Open limits".to_string());
        }
        validate_optional_deadline(
            "Paimon History",
            self.paimon.history.capture_deadline_millis,
            self.paimon.history.final_validation_reserve_millis,
            self.common.deadline_millis,
        )?;

        if self.paimon.remote_closure.positive_object_revisions
            > self.paimon.remote_closure.closure_members
            || self.paimon.remote_closure.negative_observations
                > self.paimon.remote_closure.closure_members
            || self.paimon.remote_closure.closure_members > self.common.witnessed_subjects
            || self.paimon.remote_closure.retained_bytes > self.common.session_retained_bytes
        {
            return Err(
                "Paimon remote closure limits exceed their combined or common owner limits"
                    .to_string(),
            );
        }

        let physical = &self.paimon.physical_structure;
        if physical.retained_bytes > self.common.session_retained_bytes
            || physical.working_high_water_bytes > self.common.attempt_accounted_high_water_bytes
            || physical.metadata_source_read_bytes > self.common.metadata_source_read_bytes
        {
            return Err(
                "Paimon physical-structure limits exceed the common Open envelope".to_string(),
            );
        }
        validate_optional_deadline(
            "Paimon physical structure",
            physical.capture_deadline_millis,
            physical.final_validation_reserve_millis,
            self.common.deadline_millis,
        )?;
        validate_orc_budget(&physical.orc)?;
        validate_avro_budget(&physical.avro)?;
        Ok(())
    }
}

fn validate_optional_deadline(
    label: &str,
    capture_millis: u64,
    reserve_millis: u64,
    open_millis: u64,
) -> Result<(), String> {
    let available = open_millis
        .checked_sub(reserve_millis)
        .filter(|_| reserve_millis < open_millis)
        .ok_or_else(|| format!("{label} final-validation reserve must be below Open deadline"))?;
    if capture_millis > available {
        return Err(format!(
            "{label} capture deadline cannot consume the final-validation reserve"
        ));
    }
    Ok(())
}

fn validate_orc_budget(budget: &PaimonOrcStructureBudget) -> Result<(), String> {
    let values = [
        budget.normalized_records,
        budget.normalized_records_per_subject,
        budget.logical_type_nodes_per_subject,
        budget.user_metadata_entries_per_subject,
        budget.user_metadata_entries_per_family,
        budget.string_bytes,
        budget.string_bytes_per_subject,
        budget.string_bytes_per_family,
    ];
    if values.contains(&0) {
        return Err("Paimon ORC structure limits must be greater than zero".to_string());
    }
    if budget.normalized_records_per_subject > budget.normalized_records
        || budget.user_metadata_entries_per_subject > budget.user_metadata_entries_per_family
        || budget.string_bytes > budget.string_bytes_per_subject
        || budget.string_bytes_per_subject > budget.string_bytes_per_family
    {
        return Err("Paimon ORC subject limits cannot exceed family limits".to_string());
    }
    Ok(())
}

fn validate_avro_budget(budget: &PaimonAvroStructureBudget) -> Result<(), String> {
    let values = [
        budget.blocks,
        budget.blocks_per_subject,
        budget.schema_nodes_per_subject,
        budget.schema_nodes_per_family,
        budget.metadata_entries_per_subject,
        budget.metadata_entries_per_family,
        budget.warnings_per_subject,
        budget.warnings_per_family,
        budget.string_bytes,
        budget.string_bytes_per_subject,
        budget.string_bytes_per_family,
    ];
    if values.contains(&0) {
        return Err("Paimon Avro structure limits must be greater than zero".to_string());
    }
    if budget.blocks_per_subject > budget.blocks
        || budget.schema_nodes_per_subject > budget.schema_nodes_per_family
        || budget.metadata_entries_per_subject > budget.metadata_entries_per_family
        || budget.warnings_per_subject > budget.warnings_per_family
        || budget.string_bytes > budget.string_bytes_per_subject
        || budget.string_bytes_per_subject > budget.string_bytes_per_family
    {
        return Err("Paimon Avro subject limits cannot exceed family limits".to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepted_defaults_are_valid_and_serializable() {
        let policy = OpenBudgetPolicy::default();
        policy.validate().expect("accepted defaults");
        assert_eq!(policy.schema_version, 2);
        assert_eq!(policy.policy_version, "open-budget-v2");
        assert_eq!(policy.common.session_retained_bytes, 256 * MEBIBYTE);
        assert_eq!(policy.parquet.pages, 500_000);
        assert_eq!(policy.paimon.active_files, 20_000);
        assert_eq!(
            policy.paimon.current_revision.incremental_retained_bytes,
            16 * MEBIBYTE
        );
        assert_eq!(policy.paimon.history.selector_references, 512);
        assert_eq!(policy.paimon.remote_closure.negative_observations, 512);
        assert_eq!(
            policy.paimon.physical_structure.orc.normalized_records,
            100_000
        );
    }

    #[test]
    fn rejects_cross_limit_contradictions_without_clamping() {
        let mut policy = OpenBudgetPolicy::default();
        policy.parquet.subject_retained_bytes = policy.common.session_retained_bytes + 1;
        assert!(policy.validate().is_err());

        let mut policy = OpenBudgetPolicy::default();
        policy.common.max_open_subjects = 33;
        assert!(policy.validate().is_err());
    }

    #[test]
    fn rejects_v2_paimon_relationship_contradictions() {
        let mut policy = OpenBudgetPolicy::default();
        policy.paimon.current_revision.incremental_retained_bytes =
            policy.common.session_retained_bytes + 1;
        assert!(policy.validate().is_err());

        let mut policy = OpenBudgetPolicy::default();
        policy.paimon.history.selector_references = 447;
        assert!(policy.validate().is_err());

        let mut policy = OpenBudgetPolicy::default();
        policy.paimon.history.capture_deadline_millis = 50_001;
        assert!(policy.validate().is_err());

        let mut policy = OpenBudgetPolicy::default();
        policy.paimon.remote_closure.negative_observations =
            policy.paimon.remote_closure.closure_members + 1;
        assert!(policy.validate().is_err());

        let mut policy = OpenBudgetPolicy::default();
        policy.paimon.physical_structure.working_high_water_bytes =
            policy.common.attempt_accounted_high_water_bytes + 1;
        assert!(policy.validate().is_err());
    }

    #[test]
    fn iceberg_remote_closure_fields_are_backward_compatible_and_bounded() {
        let policy = OpenBudgetPolicy::default();
        let mut wire = serde_json::to_value(&policy).unwrap();
        let iceberg = wire["iceberg"].as_object_mut().unwrap();
        for field in [
            "remoteClosureRetainedBytes",
            "positiveObjectRevisions",
            "negativeObservations",
            "closureMembers",
        ] {
            iceberg.remove(field);
        }
        let decoded: OpenBudgetPolicy = serde_json::from_value(wire).unwrap();
        assert_eq!(decoded.iceberg.as_ref(), policy.iceberg.as_ref());
        decoded.validate().unwrap();

        let mut invalid = policy;
        invalid.iceberg.positive_object_revisions = invalid.iceberg.closure_members;
        invalid.iceberg.negative_observations = 1;
        assert!(invalid.validate().is_err());
    }

    #[test]
    fn delta_remote_closure_fields_are_backward_compatible_and_bounded() {
        let policy = OpenBudgetPolicy::default();
        let mut wire = serde_json::to_value(&policy).unwrap();
        let delta = wire["delta"].as_object_mut().unwrap();
        for field in [
            "remoteClosureRetainedBytes",
            "positiveObjectRevisions",
            "negativeObservations",
            "closureMembers",
        ] {
            delta.remove(field);
        }
        let decoded: OpenBudgetPolicy = serde_json::from_value(wire).unwrap();
        assert_eq!(decoded.delta.as_ref(), policy.delta.as_ref());
        decoded.validate().unwrap();

        let mut invalid = policy;
        invalid.delta.positive_object_revisions = invalid.delta.closure_members;
        invalid.delta.negative_observations = 1;
        assert!(invalid.validate().is_err());
    }

    #[test]
    fn current_index_dv_and_artifact_axes_are_independent_of_ordinary_manifest_owners() {
        let mut policy = OpenBudgetPolicy::default();
        policy.paimon.manifest_occurrences = 1;
        policy.paimon.manifest_entries = 1;
        policy.paimon.file_identities = 1;
        policy.paimon.active_files = 1;
        policy.paimon.file_references = 1;
        policy.paimon.current_revision.data_file_identity_references = 1;
        policy.paimon.current_revision.partition_identities = 1;
        policy.paimon.current_revision.bucket_coordinates = 1;
        policy
            .validate()
            .expect("index, DV, changelog and artifact caps own independent populations");
        assert!(policy.paimon.current_revision.index_entry_occurrences > 1);
        assert!(policy.paimon.current_revision.deletion_vector_declarations > 1);
        assert!(policy.paimon.current_revision.artifact_references > 1);
    }
}
