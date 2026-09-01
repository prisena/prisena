use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaimonResourceVector {
    pub current_revision_retained_bytes: u64,
    pub data_file_identity_references: u64,
    pub partition_identities: u64,
    pub bucket_coordinates: u64,
    pub index_entry_occurrences: u64,
    pub deletion_vector_declarations: u64,
    pub artifact_references: u64,
    pub history_retained_bytes: u64,
    pub history_raw_root_bytes: u64,
    pub history_branches: u64,
    pub history_snapshots: u64,
    pub history_schemas: u64,
    pub history_tags: u64,
    pub history_gap_intervals: u64,
    pub history_selector_references: u64,
    pub remote_closure_retained_bytes: u64,
    pub positive_object_revisions: u64,
    pub negative_observations: u64,
    pub closure_members: u64,
    pub physical_structure_retained_bytes: u64,
    pub orc_normalized_records: u64,
    pub avro_blocks: u64,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PaimonResourceAxis {
    CurrentRevisionRetainedBytes,
    DataFileIdentityReferences,
    PartitionIdentities,
    BucketCoordinates,
    IndexEntryOccurrences,
    DeletionVectorDeclarations,
    ArtifactReferences,
    HistoryRetainedBytes,
    HistoryRawRootBytes,
    HistoryBranches,
    HistorySnapshots,
    HistorySchemas,
    HistoryTags,
    HistoryGapIntervals,
    HistorySelectorReferences,
    RemoteClosureRetainedBytes,
    PositiveObjectRevisions,
    NegativeObservations,
    ClosureMembers,
    PhysicalStructureRetainedBytes,
    OrcNormalizedRecords,
    AvroBlocks,
}

/// Iceberg-native resources retained by one exact metadata/Snapshot arena.
///
/// These axes deliberately mirror Iceberg's own evidence graph rather than a
/// generic lakehouse vocabulary. Physical Parquet/ORC/Avro child arenas remain
/// part of the common retained account composed by core.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IcebergResourceVector {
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
    pub remote_closure_retained_bytes: u64,
    pub positive_object_revisions: u64,
    pub negative_observations: u64,
    pub closure_members: u64,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum IcebergResourceAxis {
    MetadataBytes,
    ManifestListBytes,
    ManifestBytes,
    ManifestOccurrences,
    ManifestArtifacts,
    ManifestEntries,
    FileIdentities,
    ActiveFileReferences,
    RetainedValues,
    SnapshotSummaryEntries,
    SchemaFields,
    PartitionSpecs,
    PartitionSpecFields,
    SortOrders,
    SortFields,
    RemoteClosureRetainedBytes,
    PositiveObjectRevisions,
    NegativeObservations,
    ClosureMembers,
}

/// Delta-native resources retained by one exact bound Log Version arena.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeltaResourceVector {
    pub retained_bytes: u64,
    pub log_artifacts: u64,
    pub action_occurrences: u64,
    pub active_files: u64,
    pub tombstones: u64,
    pub deletion_vectors: u64,
    pub provider_inventory_entries: u64,
    pub provider_inventory_bytes: u64,
    pub remote_closure_retained_bytes: u64,
    pub positive_object_revisions: u64,
    pub negative_observations: u64,
    pub closure_members: u64,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DeltaResourceAxis {
    RetainedBytes,
    LogArtifacts,
    ActionOccurrences,
    ActiveFiles,
    Tombstones,
    DeletionVectors,
    ProviderInventoryEntries,
    ProviderInventoryBytes,
    RemoteClosureRetainedBytes,
    PositiveObjectRevisions,
    NegativeObservations,
    ClosureMembers,
}

/// Hudi-native resources retained by one exact completed-Instant arena.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HudiResourceVector {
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
    pub remote_closure_retained_bytes: u64,
    pub positive_object_revisions: u64,
    pub negative_observations: u64,
    pub closure_members: u64,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum HudiResourceAxis {
    RetainedBytes,
    RetainedStringBytes,
    CollectionAllocationBytes,
    RawValueBytes,
    WitnessedSubjects,
    ProviderPaths,
    OpaqueHandles,
    TimelineOccurrences,
    FileSlices,
    LogBlocks,
    ActiveBaseFiles,
    RemoteClosureRetainedBytes,
    PositiveObjectRevisions,
    NegativeObservations,
    ClosureMembers,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableFormatResourceAxis {
    Paimon(PaimonResourceAxis),
    Iceberg(IcebergResourceAxis),
    Delta(DeltaResourceAxis),
    Hudi(HudiResourceAxis),
}

/// The one table-format resource namespace carried by a capture transaction.
///
/// `None` is the additive identity for file-format-only captures. The enum is
/// deliberately closed: a future table format adds one variant and implements
/// its arithmetic here instead of teaching every capture caller about another
/// parallel vector. With only Paimon implemented, a mixed-format value is
/// unrepresentable; adding a second format makes the exhaustive arithmetic
/// matches fail to compile until mixed pairs are explicitly rejected.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TableFormatResourceVector {
    #[default]
    None,
    Paimon(PaimonResourceVector),
    Iceberg(IcebergResourceVector),
    Delta(DeltaResourceVector),
    Hudi(HudiResourceVector),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableFormatResourceError {
    Paimon { axis: PaimonResourceAxis },
    Iceberg { axis: IcebergResourceAxis },
    Delta { axis: DeltaResourceAxis },
    Hudi { axis: HudiResourceAxis },
    MixedFormats,
}

macro_rules! vector_arithmetic {
    ($left:ident, $right:ident, $operation:ident) => {
        Ok(Self {
            current_revision_retained_bytes: $left
                .current_revision_retained_bytes
                .$operation($right.current_revision_retained_bytes)
                .ok_or(PaimonResourceAxis::CurrentRevisionRetainedBytes)?,
            data_file_identity_references: $left
                .data_file_identity_references
                .$operation($right.data_file_identity_references)
                .ok_or(PaimonResourceAxis::DataFileIdentityReferences)?,
            partition_identities: $left
                .partition_identities
                .$operation($right.partition_identities)
                .ok_or(PaimonResourceAxis::PartitionIdentities)?,
            bucket_coordinates: $left
                .bucket_coordinates
                .$operation($right.bucket_coordinates)
                .ok_or(PaimonResourceAxis::BucketCoordinates)?,
            index_entry_occurrences: $left
                .index_entry_occurrences
                .$operation($right.index_entry_occurrences)
                .ok_or(PaimonResourceAxis::IndexEntryOccurrences)?,
            deletion_vector_declarations: $left
                .deletion_vector_declarations
                .$operation($right.deletion_vector_declarations)
                .ok_or(PaimonResourceAxis::DeletionVectorDeclarations)?,
            artifact_references: $left
                .artifact_references
                .$operation($right.artifact_references)
                .ok_or(PaimonResourceAxis::ArtifactReferences)?,
            history_retained_bytes: $left
                .history_retained_bytes
                .$operation($right.history_retained_bytes)
                .ok_or(PaimonResourceAxis::HistoryRetainedBytes)?,
            history_raw_root_bytes: $left
                .history_raw_root_bytes
                .$operation($right.history_raw_root_bytes)
                .ok_or(PaimonResourceAxis::HistoryRawRootBytes)?,
            history_branches: $left
                .history_branches
                .$operation($right.history_branches)
                .ok_or(PaimonResourceAxis::HistoryBranches)?,
            history_snapshots: $left
                .history_snapshots
                .$operation($right.history_snapshots)
                .ok_or(PaimonResourceAxis::HistorySnapshots)?,
            history_schemas: $left
                .history_schemas
                .$operation($right.history_schemas)
                .ok_or(PaimonResourceAxis::HistorySchemas)?,
            history_tags: $left
                .history_tags
                .$operation($right.history_tags)
                .ok_or(PaimonResourceAxis::HistoryTags)?,
            history_gap_intervals: $left
                .history_gap_intervals
                .$operation($right.history_gap_intervals)
                .ok_or(PaimonResourceAxis::HistoryGapIntervals)?,
            history_selector_references: $left
                .history_selector_references
                .$operation($right.history_selector_references)
                .ok_or(PaimonResourceAxis::HistorySelectorReferences)?,
            remote_closure_retained_bytes: $left
                .remote_closure_retained_bytes
                .$operation($right.remote_closure_retained_bytes)
                .ok_or(PaimonResourceAxis::RemoteClosureRetainedBytes)?,
            positive_object_revisions: $left
                .positive_object_revisions
                .$operation($right.positive_object_revisions)
                .ok_or(PaimonResourceAxis::PositiveObjectRevisions)?,
            negative_observations: $left
                .negative_observations
                .$operation($right.negative_observations)
                .ok_or(PaimonResourceAxis::NegativeObservations)?,
            closure_members: $left
                .closure_members
                .$operation($right.closure_members)
                .ok_or(PaimonResourceAxis::ClosureMembers)?,
            physical_structure_retained_bytes: $left
                .physical_structure_retained_bytes
                .$operation($right.physical_structure_retained_bytes)
                .ok_or(PaimonResourceAxis::PhysicalStructureRetainedBytes)?,
            orc_normalized_records: $left
                .orc_normalized_records
                .$operation($right.orc_normalized_records)
                .ok_or(PaimonResourceAxis::OrcNormalizedRecords)?,
            avro_blocks: $left
                .avro_blocks
                .$operation($right.avro_blocks)
                .ok_or(PaimonResourceAxis::AvroBlocks)?,
        })
    };
}

impl PaimonResourceVector {
    pub fn checked_add(self, other: Self) -> Result<Self, PaimonResourceAxis> {
        vector_arithmetic!(self, other, checked_add)
    }

    pub fn checked_sub(self, other: Self) -> Result<Self, PaimonResourceAxis> {
        vector_arithmetic!(self, other, checked_sub)
    }

    pub fn first_exceeded(self, limits: Self) -> Option<(PaimonResourceAxis, u64, u64)> {
        self.entries().into_iter().zip(limits.entries()).find_map(
            |((axis, attempted), (limit_axis, limit))| {
                debug_assert_eq!(axis, limit_axis);
                (attempted > limit).then_some((axis, attempted, limit))
            },
        )
    }

    fn entries(self) -> [(PaimonResourceAxis, u64); 22] {
        [
            (
                PaimonResourceAxis::CurrentRevisionRetainedBytes,
                self.current_revision_retained_bytes,
            ),
            (
                PaimonResourceAxis::DataFileIdentityReferences,
                self.data_file_identity_references,
            ),
            (
                PaimonResourceAxis::PartitionIdentities,
                self.partition_identities,
            ),
            (
                PaimonResourceAxis::BucketCoordinates,
                self.bucket_coordinates,
            ),
            (
                PaimonResourceAxis::IndexEntryOccurrences,
                self.index_entry_occurrences,
            ),
            (
                PaimonResourceAxis::DeletionVectorDeclarations,
                self.deletion_vector_declarations,
            ),
            (
                PaimonResourceAxis::ArtifactReferences,
                self.artifact_references,
            ),
            (
                PaimonResourceAxis::HistoryRetainedBytes,
                self.history_retained_bytes,
            ),
            (
                PaimonResourceAxis::HistoryRawRootBytes,
                self.history_raw_root_bytes,
            ),
            (PaimonResourceAxis::HistoryBranches, self.history_branches),
            (PaimonResourceAxis::HistorySnapshots, self.history_snapshots),
            (PaimonResourceAxis::HistorySchemas, self.history_schemas),
            (PaimonResourceAxis::HistoryTags, self.history_tags),
            (
                PaimonResourceAxis::HistoryGapIntervals,
                self.history_gap_intervals,
            ),
            (
                PaimonResourceAxis::HistorySelectorReferences,
                self.history_selector_references,
            ),
            (
                PaimonResourceAxis::RemoteClosureRetainedBytes,
                self.remote_closure_retained_bytes,
            ),
            (
                PaimonResourceAxis::PositiveObjectRevisions,
                self.positive_object_revisions,
            ),
            (
                PaimonResourceAxis::NegativeObservations,
                self.negative_observations,
            ),
            (PaimonResourceAxis::ClosureMembers, self.closure_members),
            (
                PaimonResourceAxis::PhysicalStructureRetainedBytes,
                self.physical_structure_retained_bytes,
            ),
            (
                PaimonResourceAxis::OrcNormalizedRecords,
                self.orc_normalized_records,
            ),
            (PaimonResourceAxis::AvroBlocks, self.avro_blocks),
        ]
    }
}

macro_rules! iceberg_vector_arithmetic {
    ($left:ident, $right:ident, $operation:ident) => {
        Ok(Self {
            metadata_bytes: $left
                .metadata_bytes
                .$operation($right.metadata_bytes)
                .ok_or(IcebergResourceAxis::MetadataBytes)?,
            manifest_list_bytes: $left
                .manifest_list_bytes
                .$operation($right.manifest_list_bytes)
                .ok_or(IcebergResourceAxis::ManifestListBytes)?,
            manifest_bytes: $left
                .manifest_bytes
                .$operation($right.manifest_bytes)
                .ok_or(IcebergResourceAxis::ManifestBytes)?,
            manifest_occurrences: $left
                .manifest_occurrences
                .$operation($right.manifest_occurrences)
                .ok_or(IcebergResourceAxis::ManifestOccurrences)?,
            manifest_artifacts: $left
                .manifest_artifacts
                .$operation($right.manifest_artifacts)
                .ok_or(IcebergResourceAxis::ManifestArtifacts)?,
            manifest_entries: $left
                .manifest_entries
                .$operation($right.manifest_entries)
                .ok_or(IcebergResourceAxis::ManifestEntries)?,
            file_identities: $left
                .file_identities
                .$operation($right.file_identities)
                .ok_or(IcebergResourceAxis::FileIdentities)?,
            active_file_references: $left
                .active_file_references
                .$operation($right.active_file_references)
                .ok_or(IcebergResourceAxis::ActiveFileReferences)?,
            retained_values: $left
                .retained_values
                .$operation($right.retained_values)
                .ok_or(IcebergResourceAxis::RetainedValues)?,
            snapshot_summary_entries: $left
                .snapshot_summary_entries
                .$operation($right.snapshot_summary_entries)
                .ok_or(IcebergResourceAxis::SnapshotSummaryEntries)?,
            schema_fields: $left
                .schema_fields
                .$operation($right.schema_fields)
                .ok_or(IcebergResourceAxis::SchemaFields)?,
            partition_specs: $left
                .partition_specs
                .$operation($right.partition_specs)
                .ok_or(IcebergResourceAxis::PartitionSpecs)?,
            partition_spec_fields: $left
                .partition_spec_fields
                .$operation($right.partition_spec_fields)
                .ok_or(IcebergResourceAxis::PartitionSpecFields)?,
            sort_orders: $left
                .sort_orders
                .$operation($right.sort_orders)
                .ok_or(IcebergResourceAxis::SortOrders)?,
            sort_fields: $left
                .sort_fields
                .$operation($right.sort_fields)
                .ok_or(IcebergResourceAxis::SortFields)?,
            remote_closure_retained_bytes: $left
                .remote_closure_retained_bytes
                .$operation($right.remote_closure_retained_bytes)
                .ok_or(IcebergResourceAxis::RemoteClosureRetainedBytes)?,
            positive_object_revisions: $left
                .positive_object_revisions
                .$operation($right.positive_object_revisions)
                .ok_or(IcebergResourceAxis::PositiveObjectRevisions)?,
            negative_observations: $left
                .negative_observations
                .$operation($right.negative_observations)
                .ok_or(IcebergResourceAxis::NegativeObservations)?,
            closure_members: $left
                .closure_members
                .$operation($right.closure_members)
                .ok_or(IcebergResourceAxis::ClosureMembers)?,
        })
    };
}

impl IcebergResourceVector {
    pub fn checked_add(self, other: Self) -> Result<Self, IcebergResourceAxis> {
        iceberg_vector_arithmetic!(self, other, checked_add)
    }

    pub fn checked_sub(self, other: Self) -> Result<Self, IcebergResourceAxis> {
        iceberg_vector_arithmetic!(self, other, checked_sub)
    }

    pub fn first_exceeded(self, limits: Self) -> Option<(IcebergResourceAxis, u64, u64)> {
        self.entries().into_iter().zip(limits.entries()).find_map(
            |((axis, attempted), (limit_axis, limit))| {
                debug_assert_eq!(axis, limit_axis);
                (attempted > limit).then_some((axis, attempted, limit))
            },
        )
    }

    fn entries(self) -> [(IcebergResourceAxis, u64); 19] {
        [
            (IcebergResourceAxis::MetadataBytes, self.metadata_bytes),
            (
                IcebergResourceAxis::ManifestListBytes,
                self.manifest_list_bytes,
            ),
            (IcebergResourceAxis::ManifestBytes, self.manifest_bytes),
            (
                IcebergResourceAxis::ManifestOccurrences,
                self.manifest_occurrences,
            ),
            (
                IcebergResourceAxis::ManifestArtifacts,
                self.manifest_artifacts,
            ),
            (IcebergResourceAxis::ManifestEntries, self.manifest_entries),
            (IcebergResourceAxis::FileIdentities, self.file_identities),
            (
                IcebergResourceAxis::ActiveFileReferences,
                self.active_file_references,
            ),
            (IcebergResourceAxis::RetainedValues, self.retained_values),
            (
                IcebergResourceAxis::SnapshotSummaryEntries,
                self.snapshot_summary_entries,
            ),
            (IcebergResourceAxis::SchemaFields, self.schema_fields),
            (IcebergResourceAxis::PartitionSpecs, self.partition_specs),
            (
                IcebergResourceAxis::PartitionSpecFields,
                self.partition_spec_fields,
            ),
            (IcebergResourceAxis::SortOrders, self.sort_orders),
            (IcebergResourceAxis::SortFields, self.sort_fields),
            (
                IcebergResourceAxis::RemoteClosureRetainedBytes,
                self.remote_closure_retained_bytes,
            ),
            (
                IcebergResourceAxis::PositiveObjectRevisions,
                self.positive_object_revisions,
            ),
            (
                IcebergResourceAxis::NegativeObservations,
                self.negative_observations,
            ),
            (IcebergResourceAxis::ClosureMembers, self.closure_members),
        ]
    }
}

macro_rules! delta_vector_arithmetic {
    ($left:ident, $right:ident, $operation:ident) => {
        Ok(Self {
            retained_bytes: $left
                .retained_bytes
                .$operation($right.retained_bytes)
                .ok_or(DeltaResourceAxis::RetainedBytes)?,
            log_artifacts: $left
                .log_artifacts
                .$operation($right.log_artifacts)
                .ok_or(DeltaResourceAxis::LogArtifacts)?,
            action_occurrences: $left
                .action_occurrences
                .$operation($right.action_occurrences)
                .ok_or(DeltaResourceAxis::ActionOccurrences)?,
            active_files: $left
                .active_files
                .$operation($right.active_files)
                .ok_or(DeltaResourceAxis::ActiveFiles)?,
            tombstones: $left
                .tombstones
                .$operation($right.tombstones)
                .ok_or(DeltaResourceAxis::Tombstones)?,
            deletion_vectors: $left
                .deletion_vectors
                .$operation($right.deletion_vectors)
                .ok_or(DeltaResourceAxis::DeletionVectors)?,
            provider_inventory_entries: $left
                .provider_inventory_entries
                .$operation($right.provider_inventory_entries)
                .ok_or(DeltaResourceAxis::ProviderInventoryEntries)?,
            provider_inventory_bytes: $left
                .provider_inventory_bytes
                .$operation($right.provider_inventory_bytes)
                .ok_or(DeltaResourceAxis::ProviderInventoryBytes)?,
            remote_closure_retained_bytes: $left
                .remote_closure_retained_bytes
                .$operation($right.remote_closure_retained_bytes)
                .ok_or(DeltaResourceAxis::RemoteClosureRetainedBytes)?,
            positive_object_revisions: $left
                .positive_object_revisions
                .$operation($right.positive_object_revisions)
                .ok_or(DeltaResourceAxis::PositiveObjectRevisions)?,
            negative_observations: $left
                .negative_observations
                .$operation($right.negative_observations)
                .ok_or(DeltaResourceAxis::NegativeObservations)?,
            closure_members: $left
                .closure_members
                .$operation($right.closure_members)
                .ok_or(DeltaResourceAxis::ClosureMembers)?,
        })
    };
}

impl DeltaResourceVector {
    pub fn checked_add(self, other: Self) -> Result<Self, DeltaResourceAxis> {
        delta_vector_arithmetic!(self, other, checked_add)
    }

    pub fn checked_sub(self, other: Self) -> Result<Self, DeltaResourceAxis> {
        delta_vector_arithmetic!(self, other, checked_sub)
    }

    pub fn first_exceeded(self, limits: Self) -> Option<(DeltaResourceAxis, u64, u64)> {
        self.entries().into_iter().zip(limits.entries()).find_map(
            |((axis, attempted), (limit_axis, limit))| {
                debug_assert_eq!(axis, limit_axis);
                (attempted > limit).then_some((axis, attempted, limit))
            },
        )
    }

    fn entries(self) -> [(DeltaResourceAxis, u64); 12] {
        [
            (DeltaResourceAxis::RetainedBytes, self.retained_bytes),
            (DeltaResourceAxis::LogArtifacts, self.log_artifacts),
            (
                DeltaResourceAxis::ActionOccurrences,
                self.action_occurrences,
            ),
            (DeltaResourceAxis::ActiveFiles, self.active_files),
            (DeltaResourceAxis::Tombstones, self.tombstones),
            (DeltaResourceAxis::DeletionVectors, self.deletion_vectors),
            (
                DeltaResourceAxis::ProviderInventoryEntries,
                self.provider_inventory_entries,
            ),
            (
                DeltaResourceAxis::ProviderInventoryBytes,
                self.provider_inventory_bytes,
            ),
            (
                DeltaResourceAxis::RemoteClosureRetainedBytes,
                self.remote_closure_retained_bytes,
            ),
            (
                DeltaResourceAxis::PositiveObjectRevisions,
                self.positive_object_revisions,
            ),
            (
                DeltaResourceAxis::NegativeObservations,
                self.negative_observations,
            ),
            (DeltaResourceAxis::ClosureMembers, self.closure_members),
        ]
    }
}

macro_rules! hudi_vector_arithmetic {
    ($left:ident, $right:ident, $operation:ident) => {
        Ok(Self {
            retained_bytes: $left
                .retained_bytes
                .$operation($right.retained_bytes)
                .ok_or(HudiResourceAxis::RetainedBytes)?,
            retained_string_bytes: $left
                .retained_string_bytes
                .$operation($right.retained_string_bytes)
                .ok_or(HudiResourceAxis::RetainedStringBytes)?,
            collection_allocation_bytes: $left
                .collection_allocation_bytes
                .$operation($right.collection_allocation_bytes)
                .ok_or(HudiResourceAxis::CollectionAllocationBytes)?,
            raw_value_bytes: $left
                .raw_value_bytes
                .$operation($right.raw_value_bytes)
                .ok_or(HudiResourceAxis::RawValueBytes)?,
            witnessed_subjects: $left
                .witnessed_subjects
                .$operation($right.witnessed_subjects)
                .ok_or(HudiResourceAxis::WitnessedSubjects)?,
            provider_paths: $left
                .provider_paths
                .$operation($right.provider_paths)
                .ok_or(HudiResourceAxis::ProviderPaths)?,
            opaque_handles: $left
                .opaque_handles
                .$operation($right.opaque_handles)
                .ok_or(HudiResourceAxis::OpaqueHandles)?,
            timeline_occurrences: $left
                .timeline_occurrences
                .$operation($right.timeline_occurrences)
                .ok_or(HudiResourceAxis::TimelineOccurrences)?,
            file_slices: $left
                .file_slices
                .$operation($right.file_slices)
                .ok_or(HudiResourceAxis::FileSlices)?,
            log_blocks: $left
                .log_blocks
                .$operation($right.log_blocks)
                .ok_or(HudiResourceAxis::LogBlocks)?,
            active_base_files: $left
                .active_base_files
                .$operation($right.active_base_files)
                .ok_or(HudiResourceAxis::ActiveBaseFiles)?,
            remote_closure_retained_bytes: $left
                .remote_closure_retained_bytes
                .$operation($right.remote_closure_retained_bytes)
                .ok_or(HudiResourceAxis::RemoteClosureRetainedBytes)?,
            positive_object_revisions: $left
                .positive_object_revisions
                .$operation($right.positive_object_revisions)
                .ok_or(HudiResourceAxis::PositiveObjectRevisions)?,
            negative_observations: $left
                .negative_observations
                .$operation($right.negative_observations)
                .ok_or(HudiResourceAxis::NegativeObservations)?,
            closure_members: $left
                .closure_members
                .$operation($right.closure_members)
                .ok_or(HudiResourceAxis::ClosureMembers)?,
        })
    };
}

impl HudiResourceVector {
    pub fn checked_add(self, other: Self) -> Result<Self, HudiResourceAxis> {
        hudi_vector_arithmetic!(self, other, checked_add)
    }

    pub fn checked_sub(self, other: Self) -> Result<Self, HudiResourceAxis> {
        hudi_vector_arithmetic!(self, other, checked_sub)
    }

    pub fn first_exceeded(self, limits: Self) -> Option<(HudiResourceAxis, u64, u64)> {
        self.entries().into_iter().zip(limits.entries()).find_map(
            |((axis, attempted), (limit_axis, limit))| {
                debug_assert_eq!(axis, limit_axis);
                (attempted > limit).then_some((axis, attempted, limit))
            },
        )
    }

    fn entries(self) -> [(HudiResourceAxis, u64); 15] {
        [
            (HudiResourceAxis::RetainedBytes, self.retained_bytes),
            (
                HudiResourceAxis::RetainedStringBytes,
                self.retained_string_bytes,
            ),
            (
                HudiResourceAxis::CollectionAllocationBytes,
                self.collection_allocation_bytes,
            ),
            (HudiResourceAxis::RawValueBytes, self.raw_value_bytes),
            (HudiResourceAxis::WitnessedSubjects, self.witnessed_subjects),
            (HudiResourceAxis::ProviderPaths, self.provider_paths),
            (HudiResourceAxis::OpaqueHandles, self.opaque_handles),
            (
                HudiResourceAxis::TimelineOccurrences,
                self.timeline_occurrences,
            ),
            (HudiResourceAxis::FileSlices, self.file_slices),
            (HudiResourceAxis::LogBlocks, self.log_blocks),
            (HudiResourceAxis::ActiveBaseFiles, self.active_base_files),
            (
                HudiResourceAxis::RemoteClosureRetainedBytes,
                self.remote_closure_retained_bytes,
            ),
            (
                HudiResourceAxis::PositiveObjectRevisions,
                self.positive_object_revisions,
            ),
            (
                HudiResourceAxis::NegativeObservations,
                self.negative_observations,
            ),
            (HudiResourceAxis::ClosureMembers, self.closure_members),
        ]
    }
}

impl TableFormatResourceVector {
    /// Normalizes an empty Paimon vector to `None`, so zero resources never
    /// create a second representation of the no-table-format state.
    pub fn paimon(resources: PaimonResourceVector) -> Self {
        if resources == PaimonResourceVector::default() {
            Self::None
        } else {
            Self::Paimon(resources)
        }
    }

    pub fn paimon_or_default(self) -> PaimonResourceVector {
        match self {
            Self::None => PaimonResourceVector::default(),
            Self::Paimon(resources) => resources,
            Self::Iceberg(_) | Self::Delta(_) | Self::Hudi(_) => PaimonResourceVector::default(),
        }
    }

    pub fn iceberg(resources: IcebergResourceVector) -> Self {
        if resources == IcebergResourceVector::default() {
            Self::None
        } else {
            Self::Iceberg(resources)
        }
    }

    pub fn iceberg_or_default(self) -> IcebergResourceVector {
        match self {
            Self::None => IcebergResourceVector::default(),
            Self::Iceberg(resources) => resources,
            Self::Paimon(_) | Self::Delta(_) | Self::Hudi(_) => IcebergResourceVector::default(),
        }
    }

    pub fn delta(resources: DeltaResourceVector) -> Self {
        if resources == DeltaResourceVector::default() {
            Self::None
        } else {
            Self::Delta(resources)
        }
    }

    pub fn delta_or_default(self) -> DeltaResourceVector {
        match self {
            Self::None => DeltaResourceVector::default(),
            Self::Delta(resources) => resources,
            Self::Paimon(_) | Self::Iceberg(_) | Self::Hudi(_) => DeltaResourceVector::default(),
        }
    }

    pub fn hudi(resources: HudiResourceVector) -> Self {
        if resources == HudiResourceVector::default() {
            Self::None
        } else {
            Self::Hudi(resources)
        }
    }

    pub fn hudi_or_default(self) -> HudiResourceVector {
        match self {
            Self::None => HudiResourceVector::default(),
            Self::Hudi(resources) => resources,
            Self::Paimon(_) | Self::Iceberg(_) | Self::Delta(_) => HudiResourceVector::default(),
        }
    }

    pub fn checked_add(self, other: Self) -> Result<Self, TableFormatResourceError> {
        match (self, other) {
            (Self::None, resources) | (resources, Self::None) => Ok(resources),
            (Self::Paimon(left), Self::Paimon(right)) => left
                .checked_add(right)
                .map(Self::paimon)
                .map_err(|axis| TableFormatResourceError::Paimon { axis }),
            (Self::Iceberg(left), Self::Iceberg(right)) => left
                .checked_add(right)
                .map(Self::iceberg)
                .map_err(|axis| TableFormatResourceError::Iceberg { axis }),
            (Self::Delta(left), Self::Delta(right)) => left
                .checked_add(right)
                .map(Self::delta)
                .map_err(|axis| TableFormatResourceError::Delta { axis }),
            (Self::Hudi(left), Self::Hudi(right)) => left
                .checked_add(right)
                .map(Self::hudi)
                .map_err(|axis| TableFormatResourceError::Hudi { axis }),
            _ => Err(TableFormatResourceError::MixedFormats),
        }
    }

    pub fn checked_sub(self, other: Self) -> Result<Self, TableFormatResourceError> {
        match (self, other) {
            (resources, Self::None) => Ok(resources),
            (Self::Paimon(left), Self::Paimon(right)) => left
                .checked_sub(right)
                .map(Self::paimon)
                .map_err(|axis| TableFormatResourceError::Paimon { axis }),
            (Self::None, Self::Paimon(right)) => PaimonResourceVector::default()
                .checked_sub(right)
                .map(Self::paimon)
                .map_err(|axis| TableFormatResourceError::Paimon { axis }),
            (Self::Iceberg(left), Self::Iceberg(right)) => left
                .checked_sub(right)
                .map(Self::iceberg)
                .map_err(|axis| TableFormatResourceError::Iceberg { axis }),
            (Self::None, Self::Iceberg(right)) => IcebergResourceVector::default()
                .checked_sub(right)
                .map(Self::iceberg)
                .map_err(|axis| TableFormatResourceError::Iceberg { axis }),
            (Self::Delta(left), Self::Delta(right)) => left
                .checked_sub(right)
                .map(Self::delta)
                .map_err(|axis| TableFormatResourceError::Delta { axis }),
            (Self::None, Self::Delta(right)) => DeltaResourceVector::default()
                .checked_sub(right)
                .map(Self::delta)
                .map_err(|axis| TableFormatResourceError::Delta { axis }),
            (Self::Hudi(left), Self::Hudi(right)) => left
                .checked_sub(right)
                .map(Self::hudi)
                .map_err(|axis| TableFormatResourceError::Hudi { axis }),
            (Self::None, Self::Hudi(right)) => HudiResourceVector::default()
                .checked_sub(right)
                .map(Self::hudi)
                .map_err(|axis| TableFormatResourceError::Hudi { axis }),
            _ => Err(TableFormatResourceError::MixedFormats),
        }
    }

    pub fn first_exceeded(self, limits: Self) -> Option<(TableFormatResourceAxis, u64, u64)> {
        match (self, limits) {
            (Self::None, _) => None,
            (Self::Paimon(candidate), Self::None) => candidate
                .first_exceeded(PaimonResourceVector::default())
                .map(|(axis, attempted, limit)| {
                    (TableFormatResourceAxis::Paimon(axis), attempted, limit)
                }),
            (Self::Paimon(candidate), Self::Paimon(limits)) => candidate
                .first_exceeded(limits)
                .map(|(axis, attempted, limit)| {
                    (TableFormatResourceAxis::Paimon(axis), attempted, limit)
                }),
            (Self::Iceberg(candidate), Self::None) => candidate
                .first_exceeded(IcebergResourceVector::default())
                .map(|(axis, attempted, limit)| {
                    (TableFormatResourceAxis::Iceberg(axis), attempted, limit)
                }),
            (Self::Iceberg(candidate), Self::Iceberg(limits)) => candidate
                .first_exceeded(limits)
                .map(|(axis, attempted, limit)| {
                    (TableFormatResourceAxis::Iceberg(axis), attempted, limit)
                }),
            (Self::Delta(candidate), Self::None) => candidate
                .first_exceeded(DeltaResourceVector::default())
                .map(|(axis, attempted, limit)| {
                    (TableFormatResourceAxis::Delta(axis), attempted, limit)
                }),
            (Self::Delta(candidate), Self::Delta(limits)) => {
                candidate
                    .first_exceeded(limits)
                    .map(|(axis, attempted, limit)| {
                        (TableFormatResourceAxis::Delta(axis), attempted, limit)
                    })
            }
            (Self::Hudi(candidate), Self::None) => candidate
                .first_exceeded(HudiResourceVector::default())
                .map(|(axis, attempted, limit)| {
                    (TableFormatResourceAxis::Hudi(axis), attempted, limit)
                }),
            (Self::Hudi(candidate), Self::Hudi(limits)) => {
                candidate
                    .first_exceeded(limits)
                    .map(|(axis, attempted, limit)| {
                        (TableFormatResourceAxis::Hudi(axis), attempted, limit)
                    })
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paimon_resource_vector_uses_checked_axis_specific_arithmetic() {
        let left = PaimonResourceVector {
            current_revision_retained_bytes: 7,
            negative_observations: 2,
            ..PaimonResourceVector::default()
        };
        let right = PaimonResourceVector {
            current_revision_retained_bytes: 5,
            negative_observations: 3,
            ..PaimonResourceVector::default()
        };
        let added = left.checked_add(right).expect("in-range sum");
        assert_eq!(added.current_revision_retained_bytes, 12);
        assert_eq!(added.negative_observations, 5);
        assert_eq!(added.checked_sub(right).expect("inverse"), left);

        let overflow = PaimonResourceVector {
            negative_observations: u64::MAX,
            ..PaimonResourceVector::default()
        }
        .checked_add(PaimonResourceVector {
            negative_observations: 1,
            ..PaimonResourceVector::default()
        });
        assert_eq!(overflow, Err(PaimonResourceAxis::NegativeObservations));

        assert_eq!(
            added.first_exceeded(PaimonResourceVector {
                current_revision_retained_bytes: 11,
                negative_observations: 5,
                ..PaimonResourceVector {
                    data_file_identity_references: u64::MAX,
                    partition_identities: u64::MAX,
                    bucket_coordinates: u64::MAX,
                    index_entry_occurrences: u64::MAX,
                    deletion_vector_declarations: u64::MAX,
                    artifact_references: u64::MAX,
                    history_retained_bytes: u64::MAX,
                    history_raw_root_bytes: u64::MAX,
                    history_branches: u64::MAX,
                    history_snapshots: u64::MAX,
                    history_schemas: u64::MAX,
                    history_tags: u64::MAX,
                    history_gap_intervals: u64::MAX,
                    history_selector_references: u64::MAX,
                    remote_closure_retained_bytes: u64::MAX,
                    positive_object_revisions: u64::MAX,
                    closure_members: u64::MAX,
                    physical_structure_retained_bytes: u64::MAX,
                    orc_normalized_records: u64::MAX,
                    avro_blocks: u64::MAX,
                    ..PaimonResourceVector::default()
                }
            }),
            Some((PaimonResourceAxis::CurrentRevisionRetainedBytes, 12, 11))
        );
    }

    #[test]
    fn table_format_vector_has_one_normalized_tag_and_checked_arithmetic() {
        let paimon = PaimonResourceVector {
            history_snapshots: 7,
            ..PaimonResourceVector::default()
        };
        let increment = PaimonResourceVector {
            history_snapshots: 2,
            ..PaimonResourceVector::default()
        };

        assert_eq!(
            TableFormatResourceVector::paimon(PaimonResourceVector::default()),
            TableFormatResourceVector::None
        );
        assert_eq!(
            TableFormatResourceVector::None
                .checked_add(TableFormatResourceVector::paimon(paimon))
                .expect("None is the additive identity"),
            TableFormatResourceVector::Paimon(paimon)
        );
        let added = TableFormatResourceVector::paimon(paimon)
            .checked_add(TableFormatResourceVector::paimon(increment))
            .expect("same-format addition");
        assert_eq!(added.paimon_or_default().history_snapshots, 9);
        assert_eq!(
            added
                .checked_sub(TableFormatResourceVector::paimon(increment))
                .expect("same-format subtraction"),
            TableFormatResourceVector::Paimon(paimon)
        );
        assert_eq!(
            TableFormatResourceVector::paimon(paimon)
                .checked_sub(TableFormatResourceVector::paimon(paimon))
                .expect("subtract to the normalized identity"),
            TableFormatResourceVector::None
        );

        let underflow = TableFormatResourceVector::None
            .checked_sub(TableFormatResourceVector::paimon(increment));
        assert_eq!(
            underflow,
            Err(TableFormatResourceError::Paimon {
                axis: PaimonResourceAxis::HistorySnapshots
            })
        );
    }

    #[test]
    fn iceberg_resources_are_axis_checked_and_cannot_mix_with_paimon() {
        let iceberg = IcebergResourceVector {
            metadata_bytes: 7,
            manifest_entries: 11,
            ..IcebergResourceVector::default()
        };
        let increment = IcebergResourceVector {
            metadata_bytes: 5,
            manifest_entries: 2,
            ..IcebergResourceVector::default()
        };
        let added = TableFormatResourceVector::iceberg(iceberg)
            .checked_add(TableFormatResourceVector::iceberg(increment))
            .expect("same-format addition");
        assert_eq!(added.iceberg_or_default().metadata_bytes, 12);
        assert_eq!(added.iceberg_or_default().manifest_entries, 13);
        assert_eq!(
            added
                .checked_sub(TableFormatResourceVector::iceberg(increment))
                .expect("same-format subtraction"),
            TableFormatResourceVector::Iceberg(iceberg)
        );
        assert_eq!(
            TableFormatResourceVector::iceberg(iceberg).checked_add(
                TableFormatResourceVector::paimon(PaimonResourceVector {
                    history_snapshots: 1,
                    ..PaimonResourceVector::default()
                }),
            ),
            Err(TableFormatResourceError::MixedFormats)
        );
        assert_eq!(
            IcebergResourceVector {
                manifest_entries: u64::MAX,
                ..IcebergResourceVector::default()
            }
            .checked_add(IcebergResourceVector {
                manifest_entries: 1,
                ..IcebergResourceVector::default()
            }),
            Err(IcebergResourceAxis::ManifestEntries)
        );
    }

    #[test]
    fn delta_resources_are_axis_checked_and_reject_every_mixed_format() {
        let delta = DeltaResourceVector {
            retained_bytes: 17,
            active_files: 3,
            ..DeltaResourceVector::default()
        };
        let increment = DeltaResourceVector {
            retained_bytes: 5,
            active_files: 2,
            ..DeltaResourceVector::default()
        };
        let added = TableFormatResourceVector::delta(delta)
            .checked_add(TableFormatResourceVector::delta(increment))
            .expect("same-format addition");
        assert_eq!(added.delta_or_default().retained_bytes, 22);
        assert_eq!(added.delta_or_default().active_files, 5);
        assert_eq!(
            TableFormatResourceVector::delta(delta).checked_add(
                TableFormatResourceVector::iceberg(IcebergResourceVector {
                    manifest_entries: 1,
                    ..IcebergResourceVector::default()
                })
            ),
            Err(TableFormatResourceError::MixedFormats)
        );
        assert_eq!(
            TableFormatResourceVector::delta(delta).checked_add(TableFormatResourceVector::paimon(
                PaimonResourceVector {
                    history_snapshots: 1,
                    ..PaimonResourceVector::default()
                }
            )),
            Err(TableFormatResourceError::MixedFormats)
        );
        assert_eq!(
            DeltaResourceVector {
                provider_inventory_bytes: u64::MAX,
                ..DeltaResourceVector::default()
            }
            .checked_add(DeltaResourceVector {
                provider_inventory_bytes: 1,
                ..DeltaResourceVector::default()
            }),
            Err(DeltaResourceAxis::ProviderInventoryBytes)
        );
    }

    #[test]
    fn hudi_resources_are_axis_checked_and_reject_every_mixed_format() {
        let hudi = HudiResourceVector {
            retained_bytes: 17,
            log_blocks: 3,
            ..HudiResourceVector::default()
        };
        let increment = HudiResourceVector {
            retained_bytes: 5,
            log_blocks: 2,
            ..HudiResourceVector::default()
        };
        let added = TableFormatResourceVector::hudi(hudi)
            .checked_add(TableFormatResourceVector::hudi(increment))
            .expect("same-format addition");
        assert_eq!(added.hudi_or_default().retained_bytes, 22);
        assert_eq!(added.hudi_or_default().log_blocks, 5);
        for other in [
            TableFormatResourceVector::paimon(PaimonResourceVector {
                history_snapshots: 1,
                ..PaimonResourceVector::default()
            }),
            TableFormatResourceVector::iceberg(IcebergResourceVector {
                manifest_entries: 1,
                ..IcebergResourceVector::default()
            }),
            TableFormatResourceVector::delta(DeltaResourceVector {
                active_files: 1,
                ..DeltaResourceVector::default()
            }),
        ] {
            assert_eq!(
                TableFormatResourceVector::hudi(hudi).checked_add(other),
                Err(TableFormatResourceError::MixedFormats)
            );
        }
        assert_eq!(
            HudiResourceVector {
                provider_paths: u64::MAX,
                ..HudiResourceVector::default()
            }
            .checked_add(HudiResourceVector {
                provider_paths: 1,
                ..HudiResourceVector::default()
            }),
            Err(HudiResourceAxis::ProviderPaths)
        );
    }
}
