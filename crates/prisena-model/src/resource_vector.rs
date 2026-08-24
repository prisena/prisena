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
}
