//! Immutable, zero-source-I/O Current Revision Account projections.
//!
//! The arena owns the format-native explanation retained by one Paimon
//! Session. Callers receive only a bounded root or a bounded page; paths and
//! source capabilities never cross this interface.

use std::borrow::Borrow;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use base64::Engine as _;
use paimon::spec::{BinaryRow, Datum, FileKind, TableSchema};
use serde::{Deserialize, Serialize};

use prisena_model::{
    CapabilityBasis, CapabilityDisposition, CapabilityReason, CapabilitySupport, CapacityLimit,
    EvidenceProvenance, PaimonOpenBudget, PaimonResourceAxis, PaimonResourceVector, ResourceUnit,
    page_bounds,
};

use super::{
    DataFileFormat, DrillIn, EntryAvailability, FileIdentity, ManifestRole,
    PaimonManifestEntryPage, PaimonManifestPage, PaimonOverview, PaimonRetainedValueWindow,
    ProviderInventoryStatus, RetainedValue, ValidatedWalk, WalkedManifest,
};

pub const PAIMON_CURRENT_REVISION_ACCOUNT_SCHEMA_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PaimonAccountPageKind {
    ManifestOccurrences,
    ManifestArtifacts,
    ManifestEntries,
    DataFileIdentities,
    Partitions,
    BucketCoordinates,
    ChangelogEntries,
    IndexEntries,
    DeletionVectors,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum PaimonAccountPageParent {
    ManifestArtifact { manifest_artifact_reference: String },
    Partition { partition_reference: String },
    BucketCoordinate { bucket_coordinate_reference: String },
    IndexEntry { index_entry_reference: String },
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaimonAccountPageRequest {
    pub kind: PaimonAccountPageKind,
    pub parent: Option<PaimonAccountPageParent>,
    pub offset: usize,
    pub limit: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PaimonCollectionCoverageStatus {
    Complete,
    Unavailable,
    Conflict,
    NotRetained,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaimonCollectionCoverage {
    pub status: PaimonCollectionCoverageStatus,
    pub examined: usize,
    pub retained: usize,
    pub omitted: usize,
}

impl PaimonCollectionCoverage {
    fn complete(total: usize) -> Self {
        Self {
            status: PaimonCollectionCoverageStatus::Complete,
            examined: total,
            retained: total,
            omitted: 0,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PaimonAccountPageStatus {
    Available,
    Unavailable,
    Conflict,
    NotRetained,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PaimonMembershipOutcome {
    Active,
    Inactive,
    Conflict,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PaimonProviderReadability {
    Readable,
    NotApplicable,
    Unavailable,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(
    tag = "status",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum PaimonProviderInventoryOutcome {
    Agrees {
        manifest_identities: usize,
        provider_identities: usize,
        coverage: PaimonCollectionCoverage,
    },
    Disagrees {
        manifest_identities: usize,
        provider_identities: usize,
        manifest_only_identities: usize,
        provider_only_identities: usize,
        coverage: PaimonCollectionCoverage,
    },
    Unavailable {
        reason: String,
        coverage: PaimonCollectionCoverage,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PaimonDeclarationAssociation {
    Exact,
    WeakNameOnly,
    Conflict,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PaimonBucketMode {
    Fixed,
    Dynamic,
    Unaware,
    Postpone,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PaimonTypedValueStatus {
    Available,
    Unavailable,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaimonTypedPartitionValue {
    pub field_id: i32,
    pub field_name: String,
    pub field_type: String,
    pub value: String,
    pub is_null: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaimonTypedPartitionValues {
    pub status: PaimonTypedValueStatus,
    pub values: Vec<PaimonTypedPartitionValue>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaimonRawBinaryRow {
    pub bytes: usize,
    pub preview_hex: String,
    pub preview_truncated: bool,
    pub retained_value_reference: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(
    tag = "status",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum PaimonStatisticsDisposition {
    Available {
        write_schema_id: String,
        raw_retained_value_reference: String,
        typed_field_count: usize,
        typed_fields: Vec<PaimonTypedStatistic>,
        provenance: PaimonEvidenceProvenance,
    },
    Absent {
        write_schema_id: String,
        raw_retained_value_reference: String,
        provenance: PaimonEvidenceProvenance,
    },
    Unknown {
        write_schema_id: String,
        raw_retained_value_reference: String,
        decoded_field_count: usize,
        typed_fields: Vec<PaimonTypedStatistic>,
        reason: PaimonStatisticsReason,
        provenance: PaimonEvidenceProvenance,
    },
    Unavailable {
        write_schema_id: String,
        raw_retained_value_reference: String,
        reason: PaimonStatisticsReason,
        provenance: PaimonEvidenceProvenance,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaimonTypedStatistic {
    pub field_id: i32,
    pub field_name: String,
    pub field_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_value: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_value: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub null_count: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PaimonStatisticsReason {
    WriteSchemaNotRetained,
    TypedBoundsIncomplete,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaimonEvidenceProvenance {
    pub kind: EvidenceProvenance,
    pub producer: &'static str,
    pub version: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub immutable_revision: Option<&'static str>,
}

impl PaimonEvidenceProvenance {
    fn decoder_native() -> Self {
        Self {
            kind: EvidenceProvenance::DecoderNative,
            producer: "paimon-rust",
            version: "0.4.0",
            immutable_revision: Some("403a2b2e9bfc4ea66cd7e633619f1460efd18bc8"),
        }
    }

    fn account_derived() -> Self {
        Self {
            kind: EvidenceProvenance::AccountDerived,
            producer: "prisena-paimon",
            version: "current-revision-account-v1",
            immutable_revision: None,
        }
    }

    fn provider_derived() -> Self {
        Self {
            kind: EvidenceProvenance::ProviderDerived,
            producer: "paimon-rust pinned provider",
            version: "0.4.0",
            immutable_revision: Some("403a2b2e9bfc4ea66cd7e633619f1460efd18bc8"),
        }
    }

    fn source_artifact() -> Self {
        Self {
            kind: EvidenceProvenance::SourceArtifact,
            producer: "bound Paimon revision roots",
            version: "current-revision-account-v1",
            immutable_revision: None,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(
    tag = "itemKind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum PaimonAccountItem {
    ManifestOccurrence {
        manifest_occurrence_reference: String,
        manifest_artifact_reference: String,
        role: &'static str,
        declaring_manifest_list: String,
        source_list_ordinal: usize,
        file_name: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        declared_file_size: Option<String>,
        observed_file_size: u64,
        entry_count: usize,
        #[serde(skip_serializing_if = "Option::is_none")]
        retained_value_reference: Option<String>,
        provenance: PaimonEvidenceProvenance,
    },
    ManifestArtifact {
        manifest_artifact_reference: String,
        file_name: String,
        occurrence_count: usize,
        entry_count: usize,
        provenance: PaimonEvidenceProvenance,
    },
    ManifestEntry {
        manifest_entry_reference: String,
        manifest_artifact_reference: String,
        source_ordinal: usize,
        role: &'static str,
        kind: &'static str,
        #[serde(skip_serializing_if = "Option::is_none")]
        data_file_identity_reference: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        membership: Option<PaimonMembershipOutcome>,
        file_name: String,
        retained_value_reference: String,
        provenance: PaimonEvidenceProvenance,
    },
    DataFileIdentity {
        data_file_identity_reference: String,
        manifest_entry_references: Vec<String>,
        membership: PaimonMembershipOutcome,
        #[serde(skip_serializing_if = "Option::is_none")]
        partition_reference: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        bucket_coordinate_reference: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        file_reference: Option<String>,
        file_name: String,
        file_format: &'static str,
        level: i32,
        file_size: String,
        physical_records: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        delete_records: Option<String>,
        write_schema_id: String,
        statistics: Box<PaimonStatisticsDisposition>,
        provider_readability: PaimonProviderReadability,
        structure_availability: DrillIn,
        provenance: PaimonEvidenceProvenance,
        membership_provenance: PaimonEvidenceProvenance,
        file_metadata_provenance: PaimonEvidenceProvenance,
        provider_readability_provenance: PaimonEvidenceProvenance,
        structure_provenance: PaimonEvidenceProvenance,
    },
    Partition {
        partition_reference: String,
        raw_binary_row: PaimonRawBinaryRow,
        typed_values: PaimonTypedPartitionValues,
        active_files: usize,
        physical_bytes: String,
        physical_records: String,
        provenance: PaimonEvidenceProvenance,
        raw_provenance: PaimonEvidenceProvenance,
        typed_provenance: PaimonEvidenceProvenance,
        aggregate_provenance: PaimonEvidenceProvenance,
    },
    BucketCoordinate {
        bucket_coordinate_reference: String,
        partition_reference: String,
        mode: PaimonBucketMode,
        bucket_id: i32,
        file_written_total_buckets: i32,
        active_files: usize,
        physical_bytes: String,
        physical_records: String,
        delete_records: String,
        provenance: PaimonEvidenceProvenance,
    },
    ChangelogEntry {
        manifest_entry_reference: String,
        manifest_artifact_reference: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        artifact_reference: Option<String>,
        source_ordinal: usize,
        kind: &'static str,
        file_name: String,
        file_format: &'static str,
        physical_records: String,
        provenance: PaimonEvidenceProvenance,
    },
    IndexEntry {
        index_entry_reference: String,
        index_manifest_artifact_reference: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        artifact_reference: Option<String>,
        index_manifest_file_name: String,
        index_manifest_observed_bytes: u64,
        source_ordinal: usize,
        kind: &'static str,
        #[serde(skip_serializing_if = "Option::is_none")]
        partition_reference: Option<String>,
        bucket: i32,
        version: i32,
        index_type: String,
        file_name: String,
        file_size: String,
        row_count: String,
        provider_visible: bool,
        retained_value_reference: String,
        provenance: PaimonEvidenceProvenance,
    },
    DeletionVector {
        deletion_vector_declaration_reference: String,
        index_entry_reference: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        artifact_reference: Option<String>,
        range_ordinal: usize,
        declared_data_file_name: String,
        offset: String,
        length: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        cardinality: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        data_file_identity_reference: Option<String>,
        association: PaimonDeclarationAssociation,
        provenance: PaimonEvidenceProvenance,
    },
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaimonAccountPage {
    pub kind: PaimonAccountPageKind,
    pub parent: Option<PaimonAccountPageParent>,
    pub status: PaimonAccountPageStatus,
    pub offset: usize,
    pub limit: usize,
    pub total: usize,
    pub items: Vec<PaimonAccountItem>,
    pub coverage: PaimonCollectionCoverage,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PaimonCapacityPhase {
    CurrentRevision,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(
    tag = "status",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum PaimonSectionSummary {
    Available {
        total: usize,
        coverage: PaimonCollectionCoverage,
        provenance: PaimonEvidenceProvenance,
    },
    Unavailable {
        total: usize,
        coverage: PaimonCollectionCoverage,
        reason: String,
        provenance: PaimonEvidenceProvenance,
    },
    Conflict {
        total: usize,
        coverage: PaimonCollectionCoverage,
        reason: String,
        provenance: PaimonEvidenceProvenance,
    },
    NotRetained {
        total: usize,
        coverage: PaimonCollectionCoverage,
        capacity: CapacityLimit<PaimonCapacityPhase, PaimonResourceAxis>,
        provenance: PaimonEvidenceProvenance,
    },
}

impl PaimonSectionSummary {
    fn available(total: usize) -> Self {
        Self::Available {
            total,
            coverage: PaimonCollectionCoverage::complete(total),
            provenance: PaimonEvidenceProvenance::account_derived(),
        }
    }

    fn decoder_available(total: usize) -> Self {
        Self::Available {
            total,
            coverage: PaimonCollectionCoverage::complete(total),
            provenance: PaimonEvidenceProvenance::decoder_native(),
        }
    }

    fn provider_available(total: usize) -> Self {
        Self::Available {
            total,
            coverage: PaimonCollectionCoverage::complete(total),
            provenance: PaimonEvidenceProvenance::provider_derived(),
        }
    }

    fn source_available(total: usize) -> Self {
        Self::Available {
            total,
            coverage: PaimonCollectionCoverage::complete(total),
            provenance: PaimonEvidenceProvenance::source_artifact(),
        }
    }

    fn not_retained(
        attempted: usize,
        capacity: CapacityLimit<PaimonCapacityPhase, PaimonResourceAxis>,
    ) -> Self {
        Self::NotRetained {
            total: 0,
            coverage: PaimonCollectionCoverage {
                status: PaimonCollectionCoverageStatus::NotRetained,
                examined: attempted,
                retained: 0,
                omitted: attempted,
            },
            capacity,
            provenance: PaimonEvidenceProvenance::account_derived(),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaimonCurrentRevisionSections {
    pub revision_roots: PaimonSectionSummary,
    pub manifest_ledger: PaimonSectionSummary,
    pub active_files: PaimonSectionSummary,
    pub layout: PaimonSectionSummary,
    pub changelog: PaimonSectionSummary,
    pub indexes: PaimonSectionSummary,
    pub deletion_vectors: PaimonSectionSummary,
    pub provider_inventory: PaimonSectionSummary,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PaimonEvidenceOriginKind {
    Native,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaimonEvidenceOrigin {
    pub kind: PaimonEvidenceOriginKind,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaimonCurrentTargetRevision {
    pub branch: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snapshot_id: Option<String>,
    pub schema_id: String,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snapshot_value: Option<PaimonRetainedTextValue>,
    pub schema_value: PaimonRetainedTextValue,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaimonRetainedTextValue {
    pub retained_value_reference: String,
    pub kind: &'static str,
    pub total_bytes: usize,
    pub preview_utf8: String,
    pub preview_truncated: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PaimonArtifactFamily {
    ActiveParquetData,
    OrcData,
    AvroData,
    ParquetChangelog,
    OrcChangelog,
    AvroChangelog,
    IndexManifestOccurrence,
    DeletionVector,
    DynamicHash,
    FileIndexContainer,
    FileIndexFamilyPayload,
    DedicatedBlob,
    DedicatedVectorVortex,
    UnclassifiedExtraFile,
    PrimaryKeyVector,
    PrimaryKeyFullText,
    SortedGlobalBtree,
    SortedGlobalBitmap,
    GlobalVectorLumina,
    GlobalVectorIvf,
    GlobalFullText,
    GlobalMultivalue,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PaimonArtifactSurface {
    Semantic,
    RetainedStructure,
    LiveDetail,
    PhysicalPreview,
    ArtifactQuery,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PhysicalArtifactCapability {
    pub family: PaimonArtifactFamily,
    pub surface: PaimonArtifactSurface,
    pub support: CapabilitySupport,
    pub basis: CapabilityBasis,
    pub reason: Option<CapabilityReason>,
    pub dependency_revision: &'static str,
}

impl PhysicalArtifactCapability {
    /// Validate one cell against the complete Phase 1 build-capability matrix.
    /// Generic support/basis/reason validation cannot decide which disposition
    /// belongs to one exact Paimon family and surface.
    pub fn validate_phase_one(&self) -> Result<(), String> {
        CapabilityDisposition {
            support: self.support,
            basis: self.basis,
            reason: self.reason,
        }
        .validate()?;
        if self.dependency_revision != PAIMON_DEPENDENCY_REVISION {
            return Err("Paimon capability dependency revision is not the accepted pin".to_owned());
        }
        let expected = capability_disposition(self.family, self.surface);
        if (self.support, self.basis, self.reason) != expected {
            return Err("Paimon capability disposition does not match its Phase 1 cell".to_owned());
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PaimonCausalLimit {
    CurrentMeansBoundRevision,
    PhysicalRecordsAreNotLogicalRows,
    IndexPresenceIsNotIndexUse,
    NoExactCompactionLineage,
    ProviderInventoryIsNotQueryExecution,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaimonCurrentRevisionRoot {
    pub account_schema_version: u32,
    pub policy_version: String,
    pub origin: PaimonEvidenceOrigin,
    pub target_revision: PaimonCurrentTargetRevision,
    pub sections: PaimonCurrentRevisionSections,
    pub provider_inventory: PaimonProviderInventoryOutcome,
    pub capabilities: Vec<PhysicalArtifactCapability>,
    pub causal_limits: Vec<PaimonCausalLimit>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaimonRetainedBreakdown {
    pub required_native_bytes: u64,
    pub current_revision_incremental_bytes: u64,
    pub retained_large_value_bytes: u64,
    pub total_arena_bytes: u64,
}

/// One immutable explanation arena owned by one Paimon Session.
pub(crate) struct CurrentRevisionArena {
    root: PaimonCurrentRevisionRoot,
    pages: ArenaMap<PageKey, Vec<PaimonAccountItem>>,
    incremental_retained_values: ArenaMap<String, RetainedValue>,
    required_retained_values: ArenaMap<String, RetainedValue>,
    legacy_manifests: Vec<WalkedManifest>,
    legacy_by_reference: ArenaMap<String, usize>,
    legacy_entry_drill_ins: ArenaMap<(String, usize), DrillIn>,
    page_terminal: ArenaMap<PageKey, PaimonPageTerminal>,
    layout_retained_references: ArenaSet<String>,
    index_retained_references: ArenaSet<String>,
    artifact_reference_count: usize,
    resources: PaimonResourceVector,
    retained_breakdown: PaimonRetainedBreakdown,
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct PageKey {
    kind: PaimonAccountPageKind,
    parent: Option<String>,
}

#[derive(Clone, Debug)]
struct PaimonPageTerminal {
    status: PaimonAccountPageStatus,
    coverage: PaimonCollectionCoverage,
    reason: Option<String>,
}

/// Sorted, contiguous retained registry. Capture may assemble with a tree, but
/// the published arena never retains allocator-private tree nodes whose size
/// cannot be independently remeasured.
#[derive(Clone, Debug, Default)]
struct ArenaMap<K, V>(Vec<(K, V)>);

impl<K: Ord, V> From<BTreeMap<K, V>> for ArenaMap<K, V> {
    fn from(value: BTreeMap<K, V>) -> Self {
        let mut entries = value.into_iter().collect::<Vec<_>>();
        entries.shrink_to_fit();
        Self(entries)
    }
}

impl<K: Ord, V> ArenaMap<K, V> {
    fn position<Q>(&self, key: &Q) -> Result<usize, usize>
    where
        K: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        self.0
            .binary_search_by(|(candidate, _)| candidate.borrow().cmp(key))
    }

    fn get<Q>(&self, key: &Q) -> Option<&V>
    where
        K: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        self.position(key).ok().map(|index| &self.0[index].1)
    }

    fn get_mut<Q>(&mut self, key: &Q) -> Option<&mut V>
    where
        K: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        let index = self.position(key).ok()?;
        Some(&mut self.0[index].1)
    }

    fn contains_key<Q>(&self, key: &Q) -> bool
    where
        K: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        self.position(key).is_ok()
    }

    fn insert(&mut self, key: K, value: V) -> Option<V> {
        match self.position(&key) {
            Ok(index) => Some(std::mem::replace(&mut self.0[index].1, value)),
            Err(index) => {
                self.0.insert(index, (key, value));
                None
            }
        }
    }

    fn remove<Q>(&mut self, key: &Q) -> Option<V>
    where
        K: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        self.position(key).ok().map(|index| self.0.remove(index).1)
    }

    fn keys(&self) -> impl Iterator<Item = &K> {
        self.0.iter().map(|(key, _)| key)
    }

    fn values_mut(&mut self) -> impl Iterator<Item = &mut V> {
        self.0.iter_mut().map(|(_, value)| value)
    }

    fn shrink_to_fit(&mut self) {
        self.0.shrink_to_fit();
    }
}

impl<'a, K, V> IntoIterator for &'a ArenaMap<K, V> {
    type Item = (&'a K, &'a V);
    type IntoIter = std::iter::Map<std::slice::Iter<'a, (K, V)>, fn(&(K, V)) -> (&K, &V)>;

    fn into_iter(self) -> Self::IntoIter {
        fn pair_refs<K, V>((key, value): &(K, V)) -> (&K, &V) {
            (key, value)
        }
        self.0.iter().map(pair_refs::<K, V>)
    }
}

#[derive(Clone, Debug, Default)]
struct ArenaSet<K>(Vec<K>);

impl<K: Ord> From<BTreeSet<K>> for ArenaSet<K> {
    fn from(value: BTreeSet<K>) -> Self {
        let mut entries = value.into_iter().collect::<Vec<_>>();
        entries.shrink_to_fit();
        Self(entries)
    }
}

impl<K: Ord> ArenaSet<K> {
    fn remove<Q>(&mut self, key: &Q) -> bool
    where
        K: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        let Ok(index) = self
            .0
            .binary_search_by(|candidate| candidate.borrow().cmp(key))
        else {
            return false;
        };
        self.0.remove(index);
        true
    }

    fn clear(&mut self) {
        self.0.clear();
        self.0.shrink_to_fit();
    }
}

impl<'a, K> IntoIterator for &'a ArenaSet<K> {
    type Item = &'a K;
    type IntoIter = std::slice::Iter<'a, K>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}

type IdentityLocations = BTreeMap<FileIdentity, Vec<(usize, usize)>>;
type BucketKey = (Vec<u8>, i32, i32);

impl PageKey {
    fn root(kind: PaimonAccountPageKind) -> Self {
        Self { kind, parent: None }
    }

    fn with_parent(kind: PaimonAccountPageKind, parent: String) -> Self {
        Self {
            kind,
            parent: Some(parent),
        }
    }
}

fn mint_retained_value_reference(arena: &str, ordinal: &mut usize) -> String {
    let reference = format!("paimon-retained-value-{arena}-{:x}", *ordinal);
    *ordinal = (*ordinal).saturating_add(1);
    reference
}

fn unavailable_page_terminal(reason: String) -> PaimonPageTerminal {
    PaimonPageTerminal {
        status: PaimonAccountPageStatus::Unavailable,
        coverage: PaimonCollectionCoverage {
            status: PaimonCollectionCoverageStatus::Unavailable,
            examined: 0,
            retained: 0,
            omitted: 0,
        },
        reason: Some(reason),
    }
}

fn retain_root_text(
    retained_values: &mut BTreeMap<String, RetainedValue>,
    arena: &str,
    ordinal: &mut usize,
    kind: &'static str,
    value: String,
) -> PaimonRetainedTextValue {
    const PREVIEW_CHARS: usize = 4_096;
    let reference = mint_retained_value_reference(arena, ordinal);
    let total_bytes = value.len();
    let preview_utf8 = value.chars().take(PREVIEW_CHARS).collect::<String>();
    let preview_truncated = preview_utf8.len() < total_bytes;
    retained_values.insert(
        reference.clone(),
        RetainedValue {
            kind,
            bytes: Arc::from(value.into_bytes()),
        },
    );
    PaimonRetainedTextValue {
        retained_value_reference: reference,
        kind,
        total_bytes,
        preview_utf8,
        preview_truncated,
    }
}

impl CurrentRevisionArena {
    pub(crate) fn capture(
        overview: &mut PaimonOverview,
        schema: &TableSchema,
        policy_version: String,
        walk: &mut ValidatedWalk,
        policy: &PaimonOpenBudget,
    ) -> Result<Self, String> {
        let arena = walk.reference_arena.clone();
        let mut retained_value_ordinal = walk.retained_values.len();
        let mut required_retained_values = BTreeMap::new();
        let snapshot_value = overview.snapshot_json.take().map(|value| {
            retain_root_text(
                &mut required_retained_values,
                &arena,
                &mut retained_value_ordinal,
                "snapshotJson",
                value,
            )
        });
        let schema_json = overview.schema_json.take().ok_or_else(|| {
            "A published Paimon Current Revision requires retained selected Schema JSON".to_owned()
        })?;
        let schema_value = retain_root_text(
            &mut required_retained_values,
            &arena,
            &mut retained_value_ordinal,
            "schemaJson",
            schema_json,
        );
        let mut artifact_references = BTreeMap::<String, String>::new();
        let mut retained_values = BTreeMap::new();
        let mut manifest_occurrences = Vec::new();
        for (ordinal, manifest) in walk
            .manifests
            .iter()
            .filter(|manifest| manifest.summary.role != ManifestRole::Index)
            .enumerate()
        {
            let artifact_reference = match artifact_references.get(&manifest.summary.file_name) {
                Some(reference) => reference.clone(),
                None => {
                    let reference = format!(
                        "paimon-manifest-artifact-{arena}-{:x}",
                        artifact_references.len()
                    );
                    artifact_references
                        .insert(manifest.summary.file_name.clone(), reference.clone());
                    reference
                }
            };
            let retained_value_reference = if let Some(meta) = &manifest.manifest_file_meta {
                let reference = mint_retained_value_reference(&arena, &mut retained_value_ordinal);
                let bytes = serde_json::to_vec(meta).map_err(|error| {
                    format!("Could not retain complete ManifestFileMeta evidence: {error}")
                })?;
                retained_values.insert(
                    reference.clone(),
                    RetainedValue {
                        kind: "paimonManifestFileMetaJson",
                        bytes: Arc::from(bytes),
                    },
                );
                Some(reference)
            } else {
                None
            };
            manifest_occurrences.push(PaimonAccountItem::ManifestOccurrence {
                manifest_occurrence_reference: format!(
                    "paimon-manifest-occurrence-{arena}-{ordinal:x}"
                ),
                manifest_artifact_reference: artifact_reference,
                role: manifest.summary.role.label(),
                declaring_manifest_list: manifest.declaring_list.clone(),
                source_list_ordinal: manifest.source_list_ordinal,
                file_name: manifest.summary.file_name.clone(),
                declared_file_size: manifest
                    .summary
                    .declared_file_size
                    .map(|value| value.to_string()),
                observed_file_size: manifest.summary.observed_file_size,
                entry_count: manifest.summary.entry_count,
                retained_value_reference,
                provenance: PaimonEvidenceProvenance::decoder_native(),
            });
        }

        let mut pages = BTreeMap::<PageKey, Vec<PaimonAccountItem>>::new();
        let mut page_terminal = BTreeMap::<PageKey, PaimonPageTerminal>::new();
        pages.insert(
            PageKey::root(PaimonAccountPageKind::ManifestOccurrences),
            manifest_occurrences.clone(),
        );

        let mut artifact_occurrences = BTreeMap::<String, usize>::new();
        for manifest in walk
            .manifests
            .iter()
            .filter(|manifest| manifest.summary.role != ManifestRole::Index)
        {
            *artifact_occurrences
                .entry(manifest.summary.file_name.clone())
                .or_default() += 1;
        }
        let mut manifest_artifacts = Vec::with_capacity(artifact_references.len());
        let mut all_manifest_entries = Vec::new();
        let mut changelog_entries = Vec::new();
        let mut artifact_capability_references = BTreeMap::<FileIdentity, String>::new();
        let mut artifact_reference_count = 0_usize;
        let mut seen_artifacts = BTreeSet::new();
        let mut entry_references = BTreeMap::<(usize, usize), String>::new();
        let identity_locations = identity_locations(walk);
        let identity_references = identity_references(&identity_locations, &arena);
        let membership = membership_outcomes(walk, &identity_locations);
        for (manifest_index, manifest) in walk.manifests.iter().enumerate() {
            if manifest.summary.role == ManifestRole::Index
                || !seen_artifacts.insert(manifest.summary.file_name.clone())
            {
                continue;
            }
            let artifact_reference = artifact_references[&manifest.summary.file_name].clone();
            manifest_artifacts.push(PaimonAccountItem::ManifestArtifact {
                manifest_artifact_reference: artifact_reference.clone(),
                file_name: manifest.summary.file_name.clone(),
                occurrence_count: artifact_occurrences[&manifest.summary.file_name],
                entry_count: manifest.native_entries.len(),
                provenance: PaimonEvidenceProvenance::decoder_native(),
            });
            for (source_ordinal, native) in manifest.native_entries.iter().enumerate() {
                let entry_reference = format!(
                    "paimon-manifest-entry-{arena}-{:x}",
                    all_manifest_entries.len()
                );
                entry_references.insert((manifest_index, source_ordinal), entry_reference.clone());
                let occurrence = walk.occurrences.iter().find(|occurrence| {
                    occurrence.manifest == manifest_index && occurrence.entry == source_ordinal
                });
                let identity_reference = occurrence
                    .and_then(|occurrence| occurrence.identity.as_ref())
                    .and_then(|identity| identity_references.get(identity))
                    .cloned();
                let membership_outcome = occurrence
                    .and_then(|occurrence| occurrence.identity.as_ref())
                    .and_then(|identity| membership.get(identity))
                    .copied();
                let projected = manifest.entries.get(source_ordinal);
                let item = PaimonAccountItem::ManifestEntry {
                    manifest_entry_reference: entry_reference.clone(),
                    manifest_artifact_reference: artifact_reference.clone(),
                    source_ordinal,
                    role: manifest.summary.role.label(),
                    kind: occurrence.map_or("unknown", |occurrence| occurrence.kind),
                    data_file_identity_reference: identity_reference,
                    membership: membership_outcome,
                    file_name: native.file().file_name.clone(),
                    retained_value_reference: projected
                        .map(|entry| entry.retained_value_reference.clone())
                        .unwrap_or_default(),
                    provenance: PaimonEvidenceProvenance::decoder_native(),
                };
                if manifest.summary.role == ManifestRole::Changelog {
                    let physical_artifact_reference = occurrence
                        .and_then(|occurrence| occurrence.identity.as_ref())
                        .map(|identity| {
                            artifact_capability_references
                                .entry(identity.clone())
                                .or_insert_with(|| {
                                    let reference = format!(
                                        "paimon-artifact-{arena}-{:x}",
                                        artifact_reference_count
                                    );
                                    artifact_reference_count =
                                        artifact_reference_count.saturating_add(1);
                                    reference
                                })
                                .clone()
                        });
                    changelog_entries.push(PaimonAccountItem::ChangelogEntry {
                        manifest_entry_reference: entry_reference,
                        manifest_artifact_reference: artifact_reference.clone(),
                        artifact_reference: physical_artifact_reference,
                        source_ordinal,
                        kind: occurrence.map_or("unknown", |occurrence| occurrence.kind),
                        file_name: native.file().file_name.clone(),
                        file_format: DataFileFormat::of(&native.file().file_name).label(),
                        physical_records: native.file().row_count.to_string(),
                        provenance: PaimonEvidenceProvenance::decoder_native(),
                    });
                }
                all_manifest_entries.push(item);
            }
            if let EntryAvailability::Unavailable { reason } = &manifest.summary.entries {
                page_terminal.insert(
                    PageKey::with_parent(
                        PaimonAccountPageKind::ManifestEntries,
                        artifact_references[&manifest.summary.file_name].clone(),
                    ),
                    unavailable_page_terminal(reason.clone()),
                );
            }
        }
        pages.insert(
            PageKey::root(PaimonAccountPageKind::ManifestArtifacts),
            manifest_artifacts.clone(),
        );
        pages.insert(
            PageKey::root(PaimonAccountPageKind::ManifestEntries),
            all_manifest_entries.clone(),
        );
        if let Some(reason) =
            walk.manifests
                .iter()
                .find_map(|manifest| match &manifest.summary.entries {
                    EntryAvailability::Unavailable { reason } => Some(reason.clone()),
                    EntryAvailability::Decoded => None,
                })
        {
            page_terminal.insert(
                PageKey::root(PaimonAccountPageKind::ManifestEntries),
                unavailable_page_terminal(reason),
            );
        }
        pages.insert(
            PageKey::root(PaimonAccountPageKind::ChangelogEntries),
            changelog_entries.clone(),
        );

        let partition_references = partition_references(&identity_references, &arena);
        let bucket_mode = bucket_mode(schema);
        let bucket_references = bucket_references(
            walk,
            &identity_locations,
            &membership,
            &partition_references,
            bucket_mode,
            &arena,
        );
        let mut layout_retained_references = BTreeSet::new();
        let partitions = partition_items(
            walk,
            schema,
            &identity_locations,
            &membership,
            &partition_references,
            &arena,
            &mut retained_value_ordinal,
            &mut retained_values,
            &mut layout_retained_references,
        );
        pages.insert(PageKey::root(PaimonAccountPageKind::Partitions), partitions);
        let buckets = bucket_items(
            walk,
            &identity_locations,
            &membership,
            &partition_references,
            &bucket_references,
            bucket_mode,
        );
        pages.insert(
            PageKey::root(PaimonAccountPageKind::BucketCoordinates),
            buckets.clone(),
        );

        let data_file_identities = data_file_identity_items(DataFileIdentityInputs {
            walk,
            schema,
            locations: &identity_locations,
            identity_references: &identity_references,
            membership: &membership,
            partition_references: &partition_references,
            bucket_references: &bucket_references,
            entry_references: &entry_references,
        });
        pages.insert(
            PageKey::root(PaimonAccountPageKind::DataFileIdentities),
            data_file_identities.clone(),
        );
        let mut index_retained_references = BTreeSet::new();
        let (index_entries, deletion_vectors) = index_and_dv_items(IndexAndDvInputs {
            walk,
            partition_references: &partition_references,
            identity_references: &identity_references,
            arena: &arena,
            retained_values: &mut retained_values,
            retained_value_ordinal: &mut retained_value_ordinal,
            artifact_reference_count: &mut artifact_reference_count,
            index_retained_references: &mut index_retained_references,
        });
        pages.insert(
            PageKey::root(PaimonAccountPageKind::IndexEntries),
            index_entries.clone(),
        );
        pages.insert(
            PageKey::root(PaimonAccountPageKind::DeletionVectors),
            deletion_vectors.clone(),
        );
        if let Some(EntryAvailability::Unavailable { reason }) = walk
            .index_manifest
            .as_ref()
            .map(|manifest| &manifest.availability)
        {
            page_terminal.insert(
                PageKey::root(PaimonAccountPageKind::IndexEntries),
                unavailable_page_terminal(reason.clone()),
            );
            page_terminal.insert(
                PageKey::root(PaimonAccountPageKind::DeletionVectors),
                unavailable_page_terminal(reason.clone()),
            );
        }

        let provider_outcome = provider_inventory_outcome(walk);
        let provider_inventory = match &provider_outcome {
            PaimonProviderInventoryOutcome::Agrees {
                manifest_identities, ..
            } => PaimonSectionSummary::provider_available(*manifest_identities),
            PaimonProviderInventoryOutcome::Disagrees {
                manifest_identities,
                provider_identities,
                ..
            } => PaimonSectionSummary::Conflict {
                total: *manifest_identities,
                coverage: PaimonCollectionCoverage {
                    status: PaimonCollectionCoverageStatus::Conflict,
                    examined: manifest_identities.saturating_add(*provider_identities),
                    retained: 0,
                    omitted: manifest_identities.saturating_add(*provider_identities),
                },
                reason: "The pinned provider inventory disagrees with the Manifest-derived active identities."
                    .to_owned(),
                provenance: PaimonEvidenceProvenance::provider_derived(),
            },
            PaimonProviderInventoryOutcome::Unavailable { reason, .. } => PaimonSectionSummary::Unavailable {
                total: 0,
                coverage: PaimonCollectionCoverage {
                    status: PaimonCollectionCoverageStatus::Unavailable,
                    examined: 0,
                    retained: 0,
                    omitted: 0,
                },
                reason: reason.clone(),
                provenance: PaimonEvidenceProvenance::provider_derived(),
            },
        };
        let active_files = if let Some(reason) = &walk.artifact_capture_failure {
            PaimonSectionSummary::Unavailable {
                total: 0,
                coverage: PaimonCollectionCoverage {
                    status: PaimonCollectionCoverageStatus::Unavailable,
                    examined: 0,
                    retained: 0,
                    omitted: 0,
                },
                reason: reason.clone(),
                provenance: PaimonEvidenceProvenance::decoder_native(),
            }
        } else if let Some(reason) = &walk.merge_conflict {
            PaimonSectionSummary::Conflict {
                total: walk.active_identities.len(),
                coverage: PaimonCollectionCoverage {
                    status: PaimonCollectionCoverageStatus::Conflict,
                    examined: walk.occurrences.len(),
                    retained: walk.active_identities.len(),
                    omitted: 0,
                },
                reason: reason.clone(),
                provenance: PaimonEvidenceProvenance::account_derived(),
            }
        } else {
            PaimonSectionSummary::available(walk.active_identities.len())
        };
        let changelog_section = if let Some(reason) = walk.manifests.iter().find_map(|manifest| {
            if manifest.summary.role != ManifestRole::Changelog {
                return None;
            }
            match &manifest.summary.entries {
                EntryAvailability::Unavailable { reason } => Some(reason.clone()),
                EntryAvailability::Decoded => None,
            }
        }) {
            page_terminal.insert(
                PageKey::root(PaimonAccountPageKind::ChangelogEntries),
                unavailable_page_terminal(reason.clone()),
            );
            PaimonSectionSummary::Unavailable {
                total: 0,
                coverage: PaimonCollectionCoverage {
                    status: PaimonCollectionCoverageStatus::Unavailable,
                    examined: 0,
                    retained: 0,
                    omitted: 0,
                },
                reason,
                provenance: PaimonEvidenceProvenance::decoder_native(),
            }
        } else {
            PaimonSectionSummary::decoder_available(changelog_entries.len())
        };
        let index_section = index_section_summary(walk, index_entries.len());
        let deletion_vector_section = match &index_section {
            PaimonSectionSummary::Available { .. } => {
                PaimonSectionSummary::decoder_available(deletion_vectors.len())
            }
            _ => index_section.clone(),
        };
        let root = PaimonCurrentRevisionRoot {
            account_schema_version: PAIMON_CURRENT_REVISION_ACCOUNT_SCHEMA_VERSION,
            policy_version,
            origin: PaimonEvidenceOrigin {
                kind: PaimonEvidenceOriginKind::Native,
            },
            target_revision: PaimonCurrentTargetRevision {
                branch: overview.branch.clone(),
                snapshot_id: overview.snapshot_id.map(|value| value.to_string()),
                schema_id: overview.schema_id.to_string(),
                label: overview.source_revision.clone(),
                snapshot_value,
                schema_value,
            },
            sections: PaimonCurrentRevisionSections {
                revision_roots: PaimonSectionSummary::source_available(2),
                manifest_ledger: PaimonSectionSummary::decoder_available(
                    manifest_occurrences.len(),
                ),
                active_files,
                layout: PaimonSectionSummary::available(bucket_references.len()),
                changelog: changelog_section,
                indexes: index_section,
                deletion_vectors: deletion_vector_section,
                provider_inventory,
            },
            provider_inventory: provider_outcome,
            capabilities: physical_capabilities(),
            causal_limits: vec![
                PaimonCausalLimit::CurrentMeansBoundRevision,
                PaimonCausalLimit::PhysicalRecordsAreNotLogicalRows,
                PaimonCausalLimit::IndexPresenceIsNotIndexUse,
                PaimonCausalLimit::NoExactCompactionLineage,
                PaimonCausalLimit::ProviderInventoryIsNotQueryExecution,
            ],
        };
        required_retained_values.extend(std::mem::take(&mut walk.retained_values));
        let mut legacy_manifests = std::mem::take(&mut walk.manifests);
        let legacy_entry_drill_ins = legacy_manifests
            .iter()
            .flat_map(|manifest| {
                manifest.entries.iter().map(|entry| {
                    (
                        (manifest.summary.reference.clone(), entry.ordinal),
                        entry.drill_in.clone(),
                    )
                })
            })
            .collect::<BTreeMap<_, _>>();
        for manifest in &mut legacy_manifests {
            manifest.entries.clear();
            manifest.entries.shrink_to_fit();
            manifest.native_entries = Arc::from([]);
            manifest.manifest_file_meta = None;
        }
        let legacy_by_reference = std::mem::take(&mut walk.by_reference);
        walk.index_manifest = None;
        walk.occurrences.clear();
        walk.active_identities.clear();
        walk.active_occurrences.clear();
        walk.active_path_conflicts.clear();
        walk.intrinsic_identity_conflicts.clear();
        walk.provider_dv_associations.clear();
        walk.provider_dv_conflicts.clear();

        let mut arena = Self {
            root,
            pages: pages.into(),
            incremental_retained_values: retained_values.into(),
            required_retained_values: required_retained_values.into(),
            legacy_manifests,
            legacy_by_reference: legacy_by_reference.into(),
            legacy_entry_drill_ins: legacy_entry_drill_ins.into(),
            page_terminal: page_terminal.into(),
            layout_retained_references: layout_retained_references.into(),
            index_retained_references: index_retained_references.into(),
            artifact_reference_count,
            resources: PaimonResourceVector::default(),
            retained_breakdown: PaimonRetainedBreakdown::default(),
        };
        arena.shrink_candidate_layout();
        arena.apply_policy(policy)?;
        arena.freeze_layout();
        arena.retained_breakdown = arena.measure_retained_breakdown()?;
        Ok(arena)
    }

    pub(crate) fn root_projection(&self) -> PaimonCurrentRevisionRoot {
        self.root.clone()
    }

    pub(crate) fn legacy_manifests_page(&self, offset: usize, limit: usize) -> PaimonManifestPage {
        let total = self.legacy_manifests.len();
        let (start, end, effective_limit) = page_bounds(total, offset, limit);
        PaimonManifestPage {
            status: "available",
            offset: start,
            limit: effective_limit,
            total,
            items: self.legacy_manifests[start..end]
                .iter()
                .map(|manifest| manifest.summary.clone())
                .collect(),
        }
    }

    pub(crate) fn legacy_manifest_entries_page(
        &self,
        manifest: &str,
        offset: usize,
        limit: usize,
    ) -> Result<PaimonManifestEntryPage, String> {
        let index = self
            .legacy_by_reference
            .get(manifest)
            .copied()
            .ok_or_else(|| format!("Manifest `{manifest}` is not part of the bound snapshot"))?;
        let walked = &self.legacy_manifests[index];
        let artifact_reference = self
            .pages
            .get(&PageKey::root(PaimonAccountPageKind::ManifestOccurrences))
            .into_iter()
            .flatten()
            .find_map(|item| match item {
                PaimonAccountItem::ManifestOccurrence {
                    manifest_occurrence_reference,
                    manifest_artifact_reference,
                    ..
                } if manifest_occurrence_reference == manifest => {
                    Some(manifest_artifact_reference.clone())
                }
                _ => None,
            })
            .ok_or_else(|| "Manifest occurrence lost its retained artifact relation".to_owned())?;
        let account_entries = self
            .pages
            .get(&PageKey::root(PaimonAccountPageKind::ManifestEntries))
            .ok_or_else(|| "Manifest artifact lost its retained entry collection".to_owned())?;
        let total = account_entries
            .iter()
            .filter(|item| {
                matches!(
                    item,
                    PaimonAccountItem::ManifestEntry {
                        manifest_artifact_reference,
                        ..
                    } if manifest_artifact_reference == &artifact_reference
                )
            })
            .count();
        let (start, end, effective_limit) = page_bounds(total, offset, limit);
        let items = account_entries
            .iter()
            .filter(|item| {
                matches!(
                    item,
                    PaimonAccountItem::ManifestEntry {
                        manifest_artifact_reference,
                        ..
                    } if manifest_artifact_reference == &artifact_reference
                )
            })
            .skip(start)
            .take(end.saturating_sub(start))
            .map(|item| {
                let PaimonAccountItem::ManifestEntry {
                    source_ordinal,
                    retained_value_reference,
                    ..
                } = item
                else {
                    return Err("Manifest entry collection contains another item kind".to_owned());
                };
                let retained = self
                    .required_retained_values
                    .get(retained_value_reference)
                    .ok_or_else(|| {
                        "Manifest entry lost its complete retained native value".to_owned()
                    })?;
                let native = serde_json::from_slice::<paimon::spec::ManifestEntry>(&retained.bytes)
                    .map_err(|error| {
                        format!("Could not project retained Manifest entry evidence: {error}")
                    })?;
                let (kind, bucket) = super::entry_kind_and_bucket(&native);
                let drill_in = self
                    .legacy_entry_drill_ins
                    .get(&(manifest.to_owned(), *source_ordinal))
                    .cloned()
                    .unwrap_or_else(|| DrillIn::NotImplemented {
                        reason: "This retained occurrence owns no nested child authority."
                            .to_owned(),
                    });
                let mut projected = super::render_entry(
                    *source_ordinal,
                    kind,
                    bucket,
                    &native,
                    native.file(),
                    DataFileFormat::of(&native.file().file_name),
                    drill_in,
                );
                projected.retained_value_reference = retained_value_reference.clone();
                projected.native_entry_bytes = retained.bytes.len();
                projected.native_entry_preview_hex =
                    super::hex_prefix(&retained.bytes, super::MAX_NATIVE_ENTRY_PREVIEW_BYTES);
                projected.native_entry_preview_truncated =
                    retained.bytes.len() > super::MAX_NATIVE_ENTRY_PREVIEW_BYTES;
                Ok(projected)
            })
            .collect::<Result<Vec<_>, String>>()?;
        Ok(PaimonManifestEntryPage {
            status: "available",
            manifest: manifest.to_owned(),
            manifest_file_name: walked.summary.file_name.clone(),
            offset: start,
            limit: effective_limit,
            total,
            items,
            entries: walked.summary.entries.clone(),
        })
    }

    pub(crate) fn page(
        &self,
        request: PaimonAccountPageRequest,
    ) -> Result<PaimonAccountPage, String> {
        if !valid_parent(request.kind, request.parent.as_ref()) {
            return Err(
                "The Current Revision page parent does not match its collection kind".to_owned(),
            );
        }
        let parent_key = request.parent.as_ref().map(parent_reference);
        let key = PageKey {
            kind: request.kind,
            parent: parent_key,
        };
        if let Some(terminal) = self.page_terminal.get(&key) {
            let (_, _, effective_limit) = page_bounds(0, request.offset, request.limit);
            return Ok(PaimonAccountPage {
                kind: request.kind,
                parent: request.parent,
                status: terminal.status,
                offset: 0,
                limit: effective_limit,
                total: 0,
                items: Vec::new(),
                coverage: terminal.coverage.clone(),
                reason: terminal.reason.clone(),
            });
        }
        if let Some(parent) = request.parent.as_ref()
            && !self.parent_reference_exists(parent)
        {
            return Err(
                "That Current Revision parent reference was not produced by this Paimon Session"
                    .to_owned(),
            );
        }
        let items = self
            .pages
            .get(&PageKey::root(request.kind))
            .ok_or_else(|| "That Current Revision collection is not retained".to_owned())?;
        let total = items
            .iter()
            .filter(|item| item_belongs_to_parent(item, request.parent.as_ref()))
            .count();
        let (start, end, effective_limit) = page_bounds(total, request.offset, request.limit);
        let selected = items
            .iter()
            .filter(|item| item_belongs_to_parent(item, request.parent.as_ref()))
            .skip(start)
            .take(end.saturating_sub(start))
            .cloned()
            .collect();
        Ok(PaimonAccountPage {
            kind: request.kind,
            parent: request.parent,
            status: PaimonAccountPageStatus::Available,
            offset: start,
            limit: effective_limit,
            total,
            items: selected,
            coverage: PaimonCollectionCoverage::complete(total),
            reason: None,
        })
    }

    fn parent_reference_exists(&self, parent: &PaimonAccountPageParent) -> bool {
        let (kind, matches) = match parent {
            PaimonAccountPageParent::ManifestArtifact {
                manifest_artifact_reference,
            } => (
                PaimonAccountPageKind::ManifestArtifacts,
                ParentReferenceMatch::ManifestArtifact(manifest_artifact_reference),
            ),
            PaimonAccountPageParent::Partition {
                partition_reference,
            } => (
                PaimonAccountPageKind::Partitions,
                ParentReferenceMatch::Partition(partition_reference),
            ),
            PaimonAccountPageParent::BucketCoordinate {
                bucket_coordinate_reference,
            } => (
                PaimonAccountPageKind::BucketCoordinates,
                ParentReferenceMatch::Bucket(bucket_coordinate_reference),
            ),
            PaimonAccountPageParent::IndexEntry {
                index_entry_reference,
            } => (
                PaimonAccountPageKind::IndexEntries,
                ParentReferenceMatch::Index(index_entry_reference),
            ),
        };
        self.pages
            .get(&PageKey::root(kind))
            .is_some_and(|items| items.iter().any(|item| matches.matches(item)))
    }

    pub(crate) fn resource_vector(&self) -> PaimonResourceVector {
        self.resources
    }

    fn apply_policy(&mut self, policy: &PaimonOpenBudget) -> Result<(), String> {
        let identity_count = self.page_len(PaimonAccountPageKind::DataFileIdentities);
        let partition_count = self.page_len(PaimonAccountPageKind::Partitions);
        let bucket_count = self.page_len(PaimonAccountPageKind::BucketCoordinates);
        let index_count = self.page_len(PaimonAccountPageKind::IndexEntries);
        let dv_count = self.page_len(PaimonAccountPageKind::DeletionVectors);

        let identity_limit = usize::try_from(policy.current_revision.data_file_identity_references)
            .unwrap_or(usize::MAX);
        let partition_limit =
            usize::try_from(policy.current_revision.partition_identities).unwrap_or(usize::MAX);
        let bucket_limit =
            usize::try_from(policy.current_revision.bucket_coordinates).unwrap_or(usize::MAX);
        if identity_count > identity_limit {
            let capacity = self.capacity(
                PaimonResourceAxis::DataFileIdentityReferences,
                identity_count,
                identity_limit,
                ResourceUnit::Items,
            );
            self.drop_identity_projection();
            self.drop_layout_projection(identity_count, capacity);
        } else if partition_count > partition_limit {
            let capacity = self.capacity(
                PaimonResourceAxis::PartitionIdentities,
                partition_count,
                partition_limit,
                ResourceUnit::Items,
            );
            self.drop_layout_projection(partition_count, capacity);
        } else if bucket_count > bucket_limit {
            let capacity = self.capacity(
                PaimonResourceAxis::BucketCoordinates,
                bucket_count,
                bucket_limit,
                ResourceUnit::Items,
            );
            self.drop_layout_projection(bucket_count, capacity);
        }

        let index_limit =
            usize::try_from(policy.current_revision.index_entry_occurrences).unwrap_or(usize::MAX);
        if index_count > index_limit {
            let capacity = self.capacity(
                PaimonResourceAxis::IndexEntryOccurrences,
                index_count,
                index_limit,
                ResourceUnit::Items,
            );
            self.drop_index_projection(index_count, dv_count, capacity);
        } else {
            let dv_limit = usize::try_from(policy.current_revision.deletion_vector_declarations)
                .unwrap_or(usize::MAX);
            if dv_count > dv_limit {
                let capacity = self.capacity(
                    PaimonResourceAxis::DeletionVectorDeclarations,
                    dv_count,
                    dv_limit,
                    ResourceUnit::Items,
                );
                self.drop_deletion_vector_projection(dv_count, capacity);
            }
        }

        let artifact_limit =
            usize::try_from(policy.current_revision.artifact_references).unwrap_or(usize::MAX);
        if self.artifact_reference_count > artifact_limit {
            let attempted = self.artifact_reference_count;
            let _capacity = self.capacity(
                PaimonResourceAxis::ArtifactReferences,
                attempted,
                artifact_limit,
                ResourceUnit::Items,
            );
            self.drop_artifact_references();
        }

        let attempted_bytes = self.incremental_retained_bytes()?;
        let byte_limit = policy.current_revision.incremental_retained_bytes;
        if attempted_bytes > byte_limit {
            let capacity = CapacityLimit {
                policy_version: self.root.policy_version.clone(),
                phase: PaimonCapacityPhase::CurrentRevision,
                axis: PaimonResourceAxis::CurrentRevisionRetainedBytes,
                attempted: attempted_bytes,
                limit: byte_limit,
                unit: ResourceUnit::Bytes,
            };
            self.drop_artifact_references();
            if self.incremental_retained_bytes()? > byte_limit {
                self.drop_deletion_vector_projection(dv_count, capacity.clone());
            }
            if self.incremental_retained_bytes()? > byte_limit {
                self.drop_index_projection(index_count, dv_count, capacity.clone());
            }
            if self.incremental_retained_bytes()? > byte_limit {
                self.drop_changelog_projection(
                    self.page_len(PaimonAccountPageKind::ChangelogEntries),
                    capacity.clone(),
                );
            }
            if self.incremental_retained_bytes()? > byte_limit {
                self.drop_layout_projection(partition_count, capacity.clone());
            }
            if self.incremental_retained_bytes()? > byte_limit {
                self.drop_identity_projection();
            }
            let required_attempted = self.incremental_retained_bytes()?;
            if required_attempted > byte_limit {
                return Err(format!(
                    "Required Current Revision root, Manifest ledger, and active-set projection exceed the Open budget: attempted {required_attempted}, limit {byte_limit}"
                ));
            }
        }

        self.resources = PaimonResourceVector {
            current_revision_retained_bytes: self.incremental_retained_bytes()?,
            data_file_identity_references: self
                .available_page_len(PaimonAccountPageKind::DataFileIdentities),
            partition_identities: self.available_page_len(PaimonAccountPageKind::Partitions),
            bucket_coordinates: self.available_page_len(PaimonAccountPageKind::BucketCoordinates),
            index_entry_occurrences: self.available_page_len(PaimonAccountPageKind::IndexEntries),
            deletion_vector_declarations: self
                .available_page_len(PaimonAccountPageKind::DeletionVectors),
            artifact_references: self.available_artifact_reference_count(),
            ..PaimonResourceVector::default()
        };
        Ok(())
    }

    fn shrink_candidate_layout(&mut self) {
        for items in self.pages.values_mut() {
            for item in items.iter_mut() {
                shrink_account_item(item);
            }
            items.shrink_to_fit();
        }
        self.pages.shrink_to_fit();
        self.incremental_retained_values.shrink_to_fit();
        self.required_retained_values.shrink_to_fit();
        self.legacy_manifests.shrink_to_fit();
        for manifest in &mut self.legacy_manifests {
            manifest.entries.shrink_to_fit();
        }
        self.legacy_by_reference.shrink_to_fit();
        self.legacy_entry_drill_ins.shrink_to_fit();
        self.page_terminal.shrink_to_fit();
        self.root.capabilities.shrink_to_fit();
        self.root.causal_limits.shrink_to_fit();
    }

    fn freeze_layout(&mut self) {
        self.layout_retained_references.clear();
        self.index_retained_references.clear();
        self.shrink_candidate_layout();
    }

    fn page_len(&self, kind: PaimonAccountPageKind) -> usize {
        self.pages.get(&PageKey::root(kind)).map_or(0, Vec::len)
    }

    fn available_page_len(&self, kind: PaimonAccountPageKind) -> u64 {
        let key = PageKey::root(kind);
        if self.page_terminal.contains_key(&key) {
            0
        } else {
            u64::try_from(self.pages.get(&key).map_or(0, Vec::len)).unwrap_or(u64::MAX)
        }
    }

    fn available_artifact_reference_count(&self) -> u64 {
        let mut references = BTreeSet::new();
        for kind in [
            PaimonAccountPageKind::ChangelogEntries,
            PaimonAccountPageKind::IndexEntries,
            PaimonAccountPageKind::DeletionVectors,
        ] {
            let key = PageKey::root(kind);
            if self.page_terminal.contains_key(&key) {
                continue;
            }
            for item in self.pages.get(&key).into_iter().flatten() {
                let reference = match item {
                    PaimonAccountItem::ChangelogEntry {
                        artifact_reference, ..
                    }
                    | PaimonAccountItem::IndexEntry {
                        artifact_reference, ..
                    }
                    | PaimonAccountItem::DeletionVector {
                        artifact_reference, ..
                    } => artifact_reference.as_ref(),
                    _ => None,
                };
                if let Some(reference) = reference {
                    references.insert(reference);
                }
            }
        }
        u64::try_from(references.len()).unwrap_or(u64::MAX)
    }

    fn capacity(
        &self,
        axis: PaimonResourceAxis,
        attempted: usize,
        limit: usize,
        unit: ResourceUnit,
    ) -> CapacityLimit<PaimonCapacityPhase, PaimonResourceAxis> {
        CapacityLimit {
            policy_version: self.root.policy_version.clone(),
            phase: PaimonCapacityPhase::CurrentRevision,
            axis,
            attempted: u64::try_from(attempted).unwrap_or(u64::MAX),
            limit: u64::try_from(limit).unwrap_or(u64::MAX),
            unit,
        }
    }

    fn drop_identity_projection(&mut self) {
        self.terminalize_kind(PaimonAccountPageKind::DataFileIdentities);
        for items in self.pages.values_mut() {
            for item in items {
                match item {
                    PaimonAccountItem::ManifestEntry {
                        data_file_identity_reference,
                        membership,
                        ..
                    } => {
                        *data_file_identity_reference = None;
                        *membership = None;
                    }
                    PaimonAccountItem::DeletionVector {
                        data_file_identity_reference,
                        association,
                        ..
                    } => {
                        if data_file_identity_reference.take().is_some()
                            && *association == PaimonDeclarationAssociation::Exact
                        {
                            *association = PaimonDeclarationAssociation::WeakNameOnly;
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    fn drop_layout_projection(
        &mut self,
        attempted: usize,
        capacity: CapacityLimit<PaimonCapacityPhase, PaimonResourceAxis>,
    ) {
        self.terminalize_kind(PaimonAccountPageKind::Partitions);
        self.terminalize_kind(PaimonAccountPageKind::BucketCoordinates);
        for items in self.pages.values_mut() {
            for item in items {
                match item {
                    PaimonAccountItem::DataFileIdentity {
                        partition_reference,
                        bucket_coordinate_reference,
                        ..
                    } => {
                        *partition_reference = None;
                        *bucket_coordinate_reference = None;
                    }
                    PaimonAccountItem::IndexEntry {
                        partition_reference,
                        ..
                    } => *partition_reference = None,
                    _ => {}
                }
            }
        }
        self.remove_retained_references(self.layout_retained_references.clone());
        self.root.sections.layout = PaimonSectionSummary::not_retained(attempted, capacity);
    }

    fn drop_changelog_projection(
        &mut self,
        attempted: usize,
        capacity: CapacityLimit<PaimonCapacityPhase, PaimonResourceAxis>,
    ) {
        self.terminalize_kind(PaimonAccountPageKind::ChangelogEntries);
        self.root.sections.changelog = PaimonSectionSummary::not_retained(attempted, capacity);
    }

    fn drop_index_projection(
        &mut self,
        index_attempted: usize,
        dv_attempted: usize,
        capacity: CapacityLimit<PaimonCapacityPhase, PaimonResourceAxis>,
    ) {
        self.terminalize_kind(PaimonAccountPageKind::IndexEntries);
        self.terminalize_kind(PaimonAccountPageKind::DeletionVectors);
        self.remove_retained_references(self.index_retained_references.clone());
        self.root.sections.indexes =
            PaimonSectionSummary::not_retained(index_attempted, capacity.clone());
        self.root.sections.deletion_vectors =
            PaimonSectionSummary::not_retained(dv_attempted, capacity);
    }

    fn drop_deletion_vector_projection(
        &mut self,
        attempted: usize,
        capacity: CapacityLimit<PaimonCapacityPhase, PaimonResourceAxis>,
    ) {
        self.terminalize_kind(PaimonAccountPageKind::DeletionVectors);
        self.root.sections.deletion_vectors =
            PaimonSectionSummary::not_retained(attempted, capacity);
    }

    fn drop_artifact_references(&mut self) {
        for items in self.pages.values_mut() {
            for item in items {
                match item {
                    PaimonAccountItem::ChangelogEntry {
                        artifact_reference, ..
                    }
                    | PaimonAccountItem::IndexEntry {
                        artifact_reference, ..
                    }
                    | PaimonAccountItem::DeletionVector {
                        artifact_reference, ..
                    } => *artifact_reference = None,
                    _ => {}
                }
            }
        }
        self.artifact_reference_count = 0;
    }

    fn terminalize_kind(&mut self, kind: PaimonAccountPageKind) {
        let keys = self
            .pages
            .keys()
            .filter(|key| key.kind == kind)
            .cloned()
            .collect::<Vec<_>>();
        for key in keys {
            let attempted = self.pages.get(&key).map_or(0, Vec::len);
            self.page_terminal.insert(
                key.clone(),
                PaimonPageTerminal {
                    status: PaimonAccountPageStatus::NotRetained,
                    coverage: PaimonCollectionCoverage {
                        status: PaimonCollectionCoverageStatus::NotRetained,
                        examined: attempted,
                        retained: 0,
                        omitted: attempted,
                    },
                    reason: None,
                },
            );
            if let Some(items) = self.pages.get_mut(&key) {
                items.clear();
                items.shrink_to_fit();
            }
        }
    }

    fn remove_retained_references(&mut self, references: ArenaSet<String>) {
        for reference in references.0 {
            self.layout_retained_references.remove(&reference);
            self.index_retained_references.remove(&reference);
            self.incremental_retained_values.remove(&reference);
        }
    }

    fn incremental_retained_bytes(&self) -> Result<u64, String> {
        let mut total = RetainedCounter::default();
        for (key, items) in &self.pages {
            if items.is_empty() || self.page_terminal.contains_key(key) {
                continue;
            }
            total.fixed::<(PageKey, Vec<PaimonAccountItem>)>(1)?;
            if let Some(parent) = &key.parent {
                total.string(parent)?;
            }
            for item in items {
                measure_account_item(&mut total, item)?;
            }
        }
        for (reference, value) in &self.incremental_retained_values {
            measure_retained_value(&mut total, reference, value)?;
        }
        Ok(total.finish())
    }

    fn measure_retained_breakdown(&self) -> Result<PaimonRetainedBreakdown, String> {
        let mut required = RetainedCounter::default();
        required.fixed::<CurrentRevisionArena>(1)?;
        measure_root(&mut required, &self.root)?;
        for (key, terminal) in &self.page_terminal {
            required.fixed::<(PageKey, PaimonPageTerminal)>(1)?;
            if let Some(parent) = &key.parent {
                required.string(parent)?;
            }
            if let Some(reason) = &terminal.reason {
                required.string(reason)?;
            }
        }
        for (key, items) in &self.pages {
            if !self.page_terminal.contains_key(key) {
                continue;
            }
            required.fixed::<(PageKey, Vec<PaimonAccountItem>)>(1)?;
            if let Some(parent) = &key.parent {
                required.string(parent)?;
            }
            // A terminal root collection can coexist with decoded items that
            // remain addressable through a healthy parent-specific page. The
            // root projects no items, but those retained parent items still
            // belong to the arena and must be measured rather than hidden.
            for item in items {
                measure_account_item(&mut required, item)?;
            }
        }
        let mut measured_manifest_artifacts = BTreeSet::new();
        for manifest in &self.legacy_manifests {
            let include_native =
                measured_manifest_artifacts.insert(manifest.summary.file_name.clone());
            measure_walked_manifest(&mut required, manifest, include_native)?;
        }
        for reference in self.legacy_by_reference.keys() {
            required.fixed::<(String, usize)>(1)?;
            required.string(reference)?;
        }
        for ((manifest_reference, _), drill_in) in &self.legacy_entry_drill_ins {
            required.fixed::<((String, usize), DrillIn)>(1)?;
            required.string(manifest_reference)?;
            measure_drill_in_dynamic(&mut required, drill_in)?;
        }

        let mut retained_values = RetainedCounter::default();
        for (reference, value) in &self.required_retained_values {
            measure_retained_value(&mut retained_values, reference, value)?;
        }
        let current_revision_incremental_bytes = self.incremental_retained_bytes()?;
        let total_arena_bytes = required
            .finish()
            .checked_add(current_revision_incremental_bytes)
            .and_then(|value| value.checked_add(retained_values.finish()))
            .ok_or_else(|| {
                "Current Revision total retained-byte accounting overflowed".to_owned()
            })?;
        Ok(PaimonRetainedBreakdown {
            required_native_bytes: required.finish(),
            current_revision_incremental_bytes,
            retained_large_value_bytes: retained_values.finish(),
            total_arena_bytes,
        })
    }

    pub(crate) fn retained_bytes(&self) -> Result<u64, String> {
        Ok(self.retained_breakdown.total_arena_bytes)
    }

    pub(crate) fn retained_breakdown(&self) -> PaimonRetainedBreakdown {
        self.retained_breakdown
    }

    pub(crate) fn retained_value_window(
        &self,
        reference: &str,
        offset: usize,
        requested_limit: usize,
        default_limit: usize,
    ) -> Option<PaimonRetainedValueWindow> {
        let value = self
            .incremental_retained_values
            .get(reference)
            .or_else(|| self.required_retained_values.get(reference))?;
        let limit = if requested_limit == 0 {
            default_limit
        } else {
            requested_limit.min(default_limit)
        };
        let start = offset.min(value.bytes.len());
        let end = start.saturating_add(limit).min(value.bytes.len());
        Some(PaimonRetainedValueWindow {
            reference: reference.to_owned(),
            kind: value.kind,
            offset: start,
            limit,
            total: value.bytes.len(),
            bytes_base64: base64::engine::general_purpose::STANDARD
                .encode(&value.bytes[start..end]),
        })
    }
}

#[derive(Default)]
struct RetainedCounter(u64);

fn shrink_account_item(item: &mut PaimonAccountItem) {
    match item {
        PaimonAccountItem::DataFileIdentity {
            manifest_entry_references,
            statistics,
            ..
        } => {
            manifest_entry_references.shrink_to_fit();
            match statistics.as_mut() {
                PaimonStatisticsDisposition::Available { typed_fields, .. }
                | PaimonStatisticsDisposition::Unknown { typed_fields, .. } => {
                    typed_fields.shrink_to_fit();
                }
                _ => {}
            }
        }
        PaimonAccountItem::Partition { typed_values, .. } => {
            typed_values.values.shrink_to_fit();
        }
        _ => {}
    }
}

trait RetainedString {
    fn retained_string_bytes(&self) -> usize;
}

impl RetainedString for String {
    fn retained_string_bytes(&self) -> usize {
        self.capacity()
    }
}

impl RetainedString for str {
    fn retained_string_bytes(&self) -> usize {
        self.len()
    }
}

impl RetainedCounter {
    fn fixed<T>(&mut self, count: usize) -> Result<(), String> {
        self.bytes(
            std::mem::size_of::<T>()
                .checked_mul(count)
                .ok_or_else(|| "Current Revision fixed-record accounting overflowed".to_owned())?,
        )
    }

    fn string<Value: RetainedString + ?Sized>(&mut self, value: &Value) -> Result<(), String> {
        self.bytes(value.retained_string_bytes())
    }

    fn bytes(&mut self, bytes: usize) -> Result<(), String> {
        self.0 = self
            .0
            .checked_add(u64::try_from(bytes).unwrap_or(u64::MAX))
            .ok_or_else(|| "Current Revision retained-byte accounting overflowed".to_owned())?;
        Ok(())
    }

    fn finish(&self) -> u64 {
        self.0
    }
}

pub(crate) fn overview_retained_bytes(overview: &PaimonOverview) -> Result<u64, String> {
    let mut total = RetainedCounter::default();
    total.fixed::<PaimonOverview>(1)?;
    for value in [
        &overview.session_id,
        &overview.source_name,
        &overview.source_path,
        &overview.source_revision,
        &overview.modified_at,
        &overview.branch,
    ] {
        total.string(value)?;
    }
    if let Some(value) = &overview.commit_kind {
        total.string(value)?;
    }
    if let Some(value) = &overview.commit_user {
        total.string(value)?;
    }
    total.fixed::<String>(overview.primary_keys.len())?;
    for value in &overview.primary_keys {
        total.string(value)?;
    }
    total.fixed::<String>(overview.partition_keys.len())?;
    for value in &overview.partition_keys {
        total.string(value)?;
    }
    total.fixed::<super::PaimonField>(overview.fields.len())?;
    for field in &overview.fields {
        total.string(&field.name)?;
        total.string(&field.data_type)?;
        if let Some(value) = &field.description {
            total.string(value)?;
        }
    }
    total.fixed::<super::PaimonOption>(overview.options.len())?;
    for option in &overview.options {
        total.string(&option.key)?;
        total.string(&option.value)?;
    }
    if let Some(value) = &overview.snapshot_json {
        total.string(value)?;
    }
    if let Some(value) = &overview.schema_json {
        total.string(value)?;
    }
    total.fixed::<super::ContainmentRejection>(overview.containment.rejections.len())?;
    for rejection in &overview.containment.rejections {
        total.string(&rejection.origin)?;
        total.string(&rejection.rejected_path)?;
        total.string(&rejection.reason)?;
    }
    if let super::QueryAvailability::Disabled { reason } = &overview.query {
        total.string(reason)?;
    }
    total.fixed::<String>(overview.warnings.len())?;
    for warning in &overview.warnings {
        total.string(warning)?;
    }
    Ok(total.finish())
}

fn measure_root(
    total: &mut RetainedCounter,
    root: &PaimonCurrentRevisionRoot,
) -> Result<(), String> {
    total.string(&root.policy_version)?;
    total.string(&root.target_revision.branch)?;
    if let Some(snapshot) = &root.target_revision.snapshot_id {
        total.string(snapshot)?;
    }
    total.string(&root.target_revision.schema_id)?;
    total.string(&root.target_revision.label)?;
    if let Some(value) = &root.target_revision.snapshot_value {
        measure_retained_text_dynamic(total, value)?;
    }
    measure_retained_text_dynamic(total, &root.target_revision.schema_value)?;
    for section in [
        &root.sections.revision_roots,
        &root.sections.manifest_ledger,
        &root.sections.active_files,
        &root.sections.layout,
        &root.sections.changelog,
        &root.sections.indexes,
        &root.sections.deletion_vectors,
        &root.sections.provider_inventory,
    ] {
        measure_section_dynamic(total, section)?;
    }
    total.fixed::<PhysicalArtifactCapability>(root.capabilities.len())?;
    total.fixed::<PaimonCausalLimit>(root.causal_limits.len())?;
    match &root.provider_inventory {
        PaimonProviderInventoryOutcome::Agrees { .. } => {}
        PaimonProviderInventoryOutcome::Disagrees { .. } => {}
        PaimonProviderInventoryOutcome::Unavailable { reason, .. } => total.string(reason)?,
    }
    Ok(())
}

fn measure_retained_text_dynamic(
    total: &mut RetainedCounter,
    value: &PaimonRetainedTextValue,
) -> Result<(), String> {
    total.string(&value.retained_value_reference)?;
    total.string(&value.preview_utf8)
}

fn measure_section_dynamic(
    total: &mut RetainedCounter,
    section: &PaimonSectionSummary,
) -> Result<(), String> {
    match section {
        PaimonSectionSummary::Available { .. } => Ok(()),
        PaimonSectionSummary::Unavailable { reason, .. }
        | PaimonSectionSummary::Conflict { reason, .. } => total.string(reason),
        PaimonSectionSummary::NotRetained { capacity, .. } => {
            total.string(&capacity.policy_version)
        }
    }
}

fn measure_account_item(
    total: &mut RetainedCounter,
    item: &PaimonAccountItem,
) -> Result<(), String> {
    total.fixed::<PaimonAccountItem>(1)?;
    match item {
        PaimonAccountItem::ManifestOccurrence {
            manifest_occurrence_reference,
            manifest_artifact_reference,
            declaring_manifest_list,
            file_name,
            declared_file_size,
            retained_value_reference,
            ..
        } => {
            total.string(manifest_occurrence_reference)?;
            total.string(manifest_artifact_reference)?;
            total.string(declaring_manifest_list)?;
            total.string(file_name)?;
            if let Some(value) = declared_file_size {
                total.string(value)?;
            }
            if let Some(reference) = retained_value_reference {
                total.string(reference)?;
            }
        }
        PaimonAccountItem::ManifestArtifact {
            manifest_artifact_reference,
            file_name,
            ..
        } => {
            total.string(manifest_artifact_reference)?;
            total.string(file_name)?;
        }
        PaimonAccountItem::ManifestEntry {
            manifest_entry_reference,
            manifest_artifact_reference,
            data_file_identity_reference,
            file_name,
            retained_value_reference,
            ..
        } => {
            total.string(manifest_entry_reference)?;
            total.string(manifest_artifact_reference)?;
            if let Some(reference) = data_file_identity_reference {
                total.string(reference)?;
            }
            total.string(file_name)?;
            total.string(retained_value_reference)?;
        }
        PaimonAccountItem::DataFileIdentity {
            data_file_identity_reference,
            manifest_entry_references,
            partition_reference,
            bucket_coordinate_reference,
            file_reference,
            file_name,
            file_size,
            physical_records,
            delete_records,
            write_schema_id,
            statistics,
            structure_availability,
            ..
        } => {
            total.string(data_file_identity_reference)?;
            total.fixed::<String>(manifest_entry_references.capacity())?;
            for reference in manifest_entry_references {
                total.string(reference)?;
            }
            if let Some(reference) = partition_reference {
                total.string(reference)?;
            }
            if let Some(reference) = bucket_coordinate_reference {
                total.string(reference)?;
            }
            if let Some(reference) = file_reference {
                total.string(reference)?;
            }
            total.string(file_name)?;
            total.string(file_size)?;
            total.string(physical_records)?;
            if let Some(value) = delete_records {
                total.string(value)?;
            }
            total.string(write_schema_id)?;
            measure_statistics_dynamic(total, statistics)?;
            measure_drill_in_dynamic(total, structure_availability)?;
        }
        PaimonAccountItem::Partition {
            partition_reference,
            raw_binary_row,
            typed_values,
            physical_bytes,
            physical_records,
            ..
        } => {
            total.string(partition_reference)?;
            total.string(&raw_binary_row.preview_hex)?;
            total.string(&raw_binary_row.retained_value_reference)?;
            total.fixed::<PaimonTypedPartitionValue>(typed_values.values.len())?;
            for value in &typed_values.values {
                total.string(&value.field_name)?;
                total.string(&value.field_type)?;
                total.string(&value.value)?;
            }
            if let Some(reason) = &typed_values.reason {
                total.string(reason)?;
            }
            total.string(physical_bytes)?;
            total.string(physical_records)?;
        }
        PaimonAccountItem::BucketCoordinate {
            bucket_coordinate_reference,
            partition_reference,
            physical_bytes,
            physical_records,
            delete_records,
            ..
        } => {
            total.string(bucket_coordinate_reference)?;
            total.string(partition_reference)?;
            total.string(physical_bytes)?;
            total.string(physical_records)?;
            total.string(delete_records)?;
        }
        PaimonAccountItem::ChangelogEntry {
            manifest_entry_reference,
            manifest_artifact_reference,
            artifact_reference,
            file_name,
            physical_records,
            ..
        } => {
            total.string(manifest_entry_reference)?;
            total.string(manifest_artifact_reference)?;
            if let Some(reference) = artifact_reference {
                total.string(reference)?;
            }
            total.string(file_name)?;
            total.string(physical_records)?;
        }
        PaimonAccountItem::IndexEntry {
            index_entry_reference,
            index_manifest_artifact_reference,
            artifact_reference,
            index_manifest_file_name,
            partition_reference,
            index_type,
            file_name,
            file_size,
            row_count,
            retained_value_reference,
            ..
        } => {
            total.string(index_entry_reference)?;
            total.string(index_manifest_artifact_reference)?;
            if let Some(reference) = artifact_reference {
                total.string(reference)?;
            }
            total.string(index_manifest_file_name)?;
            if let Some(reference) = partition_reference {
                total.string(reference)?;
            }
            total.string(index_type)?;
            total.string(file_name)?;
            total.string(file_size)?;
            total.string(row_count)?;
            total.string(retained_value_reference)?;
        }
        PaimonAccountItem::DeletionVector {
            deletion_vector_declaration_reference,
            index_entry_reference,
            artifact_reference,
            declared_data_file_name,
            offset,
            length,
            cardinality,
            data_file_identity_reference,
            ..
        } => {
            total.string(deletion_vector_declaration_reference)?;
            total.string(index_entry_reference)?;
            if let Some(reference) = artifact_reference {
                total.string(reference)?;
            }
            total.string(declared_data_file_name)?;
            total.string(offset)?;
            total.string(length)?;
            if let Some(value) = cardinality {
                total.string(value)?;
            }
            if let Some(reference) = data_file_identity_reference {
                total.string(reference)?;
            }
        }
    }
    Ok(())
}

fn measure_statistics_dynamic(
    total: &mut RetainedCounter,
    statistics: &PaimonStatisticsDisposition,
) -> Result<(), String> {
    match statistics {
        PaimonStatisticsDisposition::Available {
            write_schema_id,
            raw_retained_value_reference,
            ..
        }
        | PaimonStatisticsDisposition::Absent {
            write_schema_id,
            raw_retained_value_reference,
            ..
        }
        | PaimonStatisticsDisposition::Unknown {
            write_schema_id,
            raw_retained_value_reference,
            ..
        }
        | PaimonStatisticsDisposition::Unavailable {
            write_schema_id,
            raw_retained_value_reference,
            ..
        } => {
            total.string(write_schema_id)?;
            total.string(raw_retained_value_reference)?;
            let typed_fields = match statistics {
                PaimonStatisticsDisposition::Available { typed_fields, .. }
                | PaimonStatisticsDisposition::Unknown { typed_fields, .. } => typed_fields,
                _ => return Ok(()),
            };
            total.fixed::<PaimonTypedStatistic>(typed_fields.len())?;
            for field in typed_fields {
                total.string(&field.field_name)?;
                total.string(&field.field_type)?;
                if let Some(value) = &field.min_value {
                    total.string(value)?;
                }
                if let Some(value) = &field.max_value {
                    total.string(value)?;
                }
                if let Some(value) = &field.null_count {
                    total.string(value)?;
                }
            }
            Ok(())
        }
    }
}

fn measure_drill_in_dynamic(total: &mut RetainedCounter, drill_in: &DrillIn) -> Result<(), String> {
    match drill_in {
        DrillIn::Available { file_reference } => total.string(file_reference),
        DrillIn::Unavailable {
            file_reference,
            reason,
        } => {
            total.string(file_reference)?;
            total.string(reason)
        }
        DrillIn::NotImplemented { reason } | DrillIn::Rejected { reason } => total.string(reason),
    }
}

fn measure_retained_value(
    total: &mut RetainedCounter,
    reference: &str,
    value: &RetainedValue,
) -> Result<(), String> {
    total.fixed::<(String, RetainedValue)>(1)?;
    total.string(reference)?;
    total.bytes(value.bytes.len())
}

fn measure_walked_manifest(
    total: &mut RetainedCounter,
    manifest: &WalkedManifest,
    include_native: bool,
) -> Result<(), String> {
    total.fixed::<WalkedManifest>(1)?;
    total.string(&manifest.declaring_list)?;
    if let Some(meta) = &manifest.manifest_file_meta {
        total.string(meta.file_name())?;
        let stats = meta.partition_stats();
        total.bytes(stats.min_values().len())?;
        total.bytes(stats.max_values().len())?;
        total.fixed::<Option<i64>>(stats.null_counts().len())?;
    }
    measure_manifest_summary_dynamic(total, &manifest.summary)?;
    total.fixed::<super::PaimonManifestEntry>(manifest.entries.len())?;
    for entry in &manifest.entries {
        measure_manifest_entry_dynamic(total, entry)?;
    }
    if include_native {
        total.fixed::<paimon::spec::ManifestEntry>(manifest.native_entries.len())?;
        for entry in manifest.native_entries.iter() {
            measure_native_manifest_entry_dynamic(total, entry)?;
        }
    }
    Ok(())
}

fn measure_manifest_summary_dynamic(
    total: &mut RetainedCounter,
    manifest: &super::PaimonManifest,
) -> Result<(), String> {
    total.string(&manifest.reference)?;
    total.string(&manifest.file_name)?;
    if let EntryAvailability::Unavailable { reason } = &manifest.entries {
        total.string(reason)?;
    }
    Ok(())
}

fn measure_manifest_entry_dynamic(
    total: &mut RetainedCounter,
    entry: &super::PaimonManifestEntry,
) -> Result<(), String> {
    total.string(&entry.file_name)?;
    if let Some(value) = &entry.external_path {
        total.string(value)?;
    }
    total.fixed::<String>(entry.extra_files.len())?;
    for value in &entry.extra_files {
        total.string(value)?;
    }
    if let Some(values) = &entry.value_stats_cols {
        total.fixed::<String>(values.len())?;
        for value in values {
            total.string(value)?;
        }
    }
    total.string(&entry.partition_binary_row)?;
    total.string(&entry.retained_value_reference)?;
    total.string(&entry.native_entry_preview_hex)?;
    measure_drill_in_dynamic(total, &entry.drill_in)
}

fn measure_native_manifest_entry_dynamic(
    total: &mut RetainedCounter,
    entry: &paimon::spec::ManifestEntry,
) -> Result<(), String> {
    total.bytes(entry.partition().len())?;
    measure_data_file_dynamic(total, entry.file())
}

fn measure_data_file_dynamic(
    total: &mut RetainedCounter,
    file: &paimon::spec::DataFileMeta,
) -> Result<(), String> {
    total.string(&file.file_name)?;
    total.bytes(file.min_key.len())?;
    total.bytes(file.max_key.len())?;
    for stats in [&file.key_stats, &file.value_stats] {
        total.bytes(stats.min_values().len())?;
        total.bytes(stats.max_values().len())?;
        total.fixed::<Option<i64>>(stats.null_counts().len())?;
    }
    total.fixed::<String>(file.extra_files.len())?;
    for value in &file.extra_files {
        total.string(value)?;
    }
    if let Some(value) = &file.embedded_index {
        total.bytes(value.len())?;
    }
    if let Some(values) = &file.value_stats_cols {
        total.fixed::<String>(values.len())?;
        for value in values {
            total.string(value)?;
        }
    }
    if let Some(value) = &file.external_path {
        total.string(value)?;
    }
    if let Some(values) = &file.write_cols {
        total.fixed::<String>(values.len())?;
        for value in values {
            total.string(value)?;
        }
    }
    Ok(())
}

fn identity_locations(walk: &ValidatedWalk) -> IdentityLocations {
    let mut locations = BTreeMap::<FileIdentity, Vec<(usize, usize)>>::new();
    for occurrence in &walk.occurrences {
        let ordinary_membership_role =
            walk.manifests
                .get(occurrence.manifest)
                .is_some_and(|manifest| {
                    matches!(
                        manifest.summary.role,
                        ManifestRole::Base | ManifestRole::Delta
                    )
                });
        if !ordinary_membership_role {
            continue;
        }
        if let Some(identity) = &occurrence.identity {
            locations
                .entry(identity.clone())
                .or_default()
                .push((occurrence.manifest, occurrence.entry));
        }
    }
    locations
}

fn index_section_summary(walk: &ValidatedWalk, total: usize) -> PaimonSectionSummary {
    match walk
        .index_manifest
        .as_ref()
        .map(|manifest| &manifest.availability)
    {
        None | Some(EntryAvailability::Decoded) => PaimonSectionSummary::decoder_available(total),
        Some(EntryAvailability::Unavailable { reason }) => PaimonSectionSummary::Unavailable {
            total: 0,
            coverage: PaimonCollectionCoverage {
                status: PaimonCollectionCoverageStatus::Unavailable,
                examined: 0,
                retained: 0,
                omitted: 0,
            },
            reason: reason.clone(),
            provenance: PaimonEvidenceProvenance::decoder_native(),
        },
    }
}

fn provider_inventory_outcome(walk: &ValidatedWalk) -> PaimonProviderInventoryOutcome {
    match &walk.provider_inventory_status {
        ProviderInventoryStatus::Agrees {
            provider_identities,
        } => PaimonProviderInventoryOutcome::Agrees {
            manifest_identities: walk.active_identities.len(),
            provider_identities: *provider_identities,
            coverage: PaimonCollectionCoverage::complete(*provider_identities),
        },
        ProviderInventoryStatus::Disagrees {
            provider_only,
            manifest_only,
        } => PaimonProviderInventoryOutcome::Disagrees {
            manifest_identities: walk.active_identities.len(),
            provider_identities: walk
                .active_identities
                .len()
                .saturating_sub(manifest_only.len())
                .saturating_add(provider_only.len()),
            manifest_only_identities: manifest_only.len(),
            provider_only_identities: provider_only.len(),
            coverage: PaimonCollectionCoverage {
                status: PaimonCollectionCoverageStatus::Conflict,
                examined: walk
                    .active_identities
                    .len()
                    .saturating_add(provider_only.len()),
                retained: 0,
                omitted: manifest_only.len().saturating_add(provider_only.len()),
            },
        },
        ProviderInventoryStatus::Unavailable { reason } => {
            PaimonProviderInventoryOutcome::Unavailable {
                reason: reason.clone(),
                coverage: PaimonCollectionCoverage {
                    status: PaimonCollectionCoverageStatus::Unavailable,
                    examined: 0,
                    retained: 0,
                    omitted: 0,
                },
            }
        }
        ProviderInventoryStatus::NotAttempted => PaimonProviderInventoryOutcome::Unavailable {
            reason: "The pinned provider inventory was not reached for this retained Revision."
                .to_owned(),
            coverage: PaimonCollectionCoverage {
                status: PaimonCollectionCoverageStatus::Unavailable,
                examined: 0,
                retained: 0,
                omitted: 0,
            },
        },
    }
}

fn identity_references(
    locations: &IdentityLocations,
    arena: &str,
) -> BTreeMap<FileIdentity, String> {
    locations
        .keys()
        .enumerate()
        .map(|(ordinal, identity)| {
            (
                identity.clone(),
                format!("paimon-data-file-identity-{arena}-{ordinal:x}"),
            )
        })
        .collect()
}

fn membership_outcomes(
    walk: &ValidatedWalk,
    locations: &IdentityLocations,
) -> BTreeMap<FileIdentity, PaimonMembershipOutcome> {
    let mut outcomes = BTreeMap::new();
    for (identity, positions) in locations {
        let mut outcome = if walk.active_identities.contains(identity) {
            PaimonMembershipOutcome::Active
        } else {
            PaimonMembershipOutcome::Inactive
        };
        let mut first_meta = None;
        for (manifest, entry) in positions {
            let occurrence = walk
                .occurrences
                .iter()
                .find(|candidate| candidate.manifest == *manifest && candidate.entry == *entry);
            if occurrence.is_some_and(|occurrence| occurrence.kind == "unknown") {
                outcome = PaimonMembershipOutcome::Conflict;
            }
            let native = walk
                .manifests
                .get(*manifest)
                .and_then(|manifest| manifest.native_entries.get(*entry))
                .map(|entry| entry.file());
            if let Some(native) = native {
                if first_meta.is_some_and(|first| first != native) {
                    outcome = PaimonMembershipOutcome::Conflict;
                } else {
                    first_meta = Some(native);
                }
            }
        }
        outcomes.insert(identity.clone(), outcome);
    }

    let mut path_owner = BTreeMap::new();
    for occurrence in &walk.occurrences {
        let (Some(identity), Some(path)) = (&occurrence.identity, &occurrence.path) else {
            continue;
        };
        if !walk.active_identities.contains(identity) {
            continue;
        }
        if let Some(prior) = path_owner.insert(path.clone(), identity.clone())
            && prior != *identity
        {
            outcomes.insert(prior, PaimonMembershipOutcome::Conflict);
            outcomes.insert(identity.clone(), PaimonMembershipOutcome::Conflict);
        }
    }
    for identity in &walk.active_path_conflicts {
        outcomes.insert(identity.clone(), PaimonMembershipOutcome::Conflict);
    }
    for identity in &walk.intrinsic_identity_conflicts {
        outcomes.insert(identity.clone(), PaimonMembershipOutcome::Conflict);
    }
    outcomes
}

fn partition_references(
    identity_references: &BTreeMap<FileIdentity, String>,
    arena: &str,
) -> BTreeMap<Vec<u8>, String> {
    identity_references
        .keys()
        .map(|identity| identity.partition.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .enumerate()
        .map(|(ordinal, partition)| (partition, format!("paimon-partition-{arena}-{ordinal:x}")))
        .collect()
}

fn bucket_mode(schema: &TableSchema) -> PaimonBucketMode {
    match schema.options().get("bucket").map(String::as_str) {
        Some("-1") if schema.primary_keys().is_empty() => PaimonBucketMode::Unaware,
        Some("-1") => PaimonBucketMode::Dynamic,
        Some("-2") => PaimonBucketMode::Postpone,
        _ => PaimonBucketMode::Fixed,
    }
}

fn bucket_references(
    walk: &ValidatedWalk,
    locations: &IdentityLocations,
    membership: &BTreeMap<FileIdentity, PaimonMembershipOutcome>,
    _partitions: &BTreeMap<Vec<u8>, String>,
    _mode: PaimonBucketMode,
    arena: &str,
) -> BTreeMap<BucketKey, String> {
    locations
        .iter()
        .filter(|(identity, _)| membership.get(*identity) == Some(&PaimonMembershipOutcome::Active))
        .filter_map(|(identity, positions)| {
            let (manifest, entry) = positions.first().copied()?;
            let total_buckets = walk
                .manifests
                .get(manifest)?
                .entries
                .get(entry)?
                .total_buckets;
            Some((identity.partition.clone(), identity.bucket, total_buckets))
        })
        .collect::<BTreeSet<_>>()
        .into_iter()
        .enumerate()
        .map(|(ordinal, key)| (key, format!("paimon-bucket-coordinate-{arena}-{ordinal:x}")))
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn partition_items(
    walk: &ValidatedWalk,
    schema: &TableSchema,
    locations: &IdentityLocations,
    membership: &BTreeMap<FileIdentity, PaimonMembershipOutcome>,
    partition_references: &BTreeMap<Vec<u8>, String>,
    arena: &str,
    retained_value_ordinal: &mut usize,
    retained_values: &mut BTreeMap<String, RetainedValue>,
    layout_retained_references: &mut BTreeSet<String>,
) -> Vec<PaimonAccountItem> {
    partition_references
        .iter()
        .map(|(partition, reference)| {
            let raw_reference = mint_retained_value_reference(arena, retained_value_ordinal);
            retained_values.insert(
                raw_reference.clone(),
                RetainedValue {
                    kind: "paimonPartitionBinaryRow",
                    bytes: Arc::from(partition.clone()),
                },
            );
            layout_retained_references.insert(raw_reference.clone());
            let mut active_files = 0_usize;
            let mut physical_bytes = 0_i128;
            let mut physical_records = 0_i128;
            for (identity, positions) in locations {
                if &identity.partition != partition
                    || membership.get(identity) != Some(&PaimonMembershipOutcome::Active)
                {
                    continue;
                }
                let Some((manifest, entry)) = positions.first().copied() else {
                    continue;
                };
                let Some(native) = walk
                    .manifests
                    .get(manifest)
                    .and_then(|manifest| manifest.native_entries.get(entry))
                else {
                    continue;
                };
                active_files = active_files.saturating_add(1);
                physical_bytes = physical_bytes.saturating_add(i128::from(native.file().file_size));
                physical_records =
                    physical_records.saturating_add(i128::from(native.file().row_count));
            }
            PaimonAccountItem::Partition {
                partition_reference: reference.clone(),
                raw_binary_row: PaimonRawBinaryRow {
                    bytes: partition.len(),
                    preview_hex: hex_preview(partition, 32),
                    preview_truncated: partition.len() > 32,
                    retained_value_reference: raw_reference,
                },
                typed_values: decode_partition_values(partition, schema),
                active_files,
                physical_bytes: physical_bytes.to_string(),
                physical_records: physical_records.to_string(),
                provenance: PaimonEvidenceProvenance::account_derived(),
                raw_provenance: PaimonEvidenceProvenance::decoder_native(),
                typed_provenance: PaimonEvidenceProvenance::account_derived(),
                aggregate_provenance: PaimonEvidenceProvenance::account_derived(),
            }
        })
        .collect()
}

fn bucket_items(
    walk: &ValidatedWalk,
    locations: &IdentityLocations,
    membership: &BTreeMap<FileIdentity, PaimonMembershipOutcome>,
    partition_references: &BTreeMap<Vec<u8>, String>,
    bucket_references: &BTreeMap<BucketKey, String>,
    mode: PaimonBucketMode,
) -> Vec<PaimonAccountItem> {
    bucket_references
        .iter()
        .map(|((partition, bucket_id, total_buckets), reference)| {
            let mut active_files = 0_usize;
            let mut physical_bytes = 0_i128;
            let mut physical_records = 0_i128;
            let mut delete_records = 0_i128;
            for (identity, positions) in locations {
                if &identity.partition != partition
                    || identity.bucket != *bucket_id
                    || membership.get(identity) != Some(&PaimonMembershipOutcome::Active)
                {
                    continue;
                }
                let Some((manifest, entry)) = positions.first().copied() else {
                    continue;
                };
                let Some(projected) = walk
                    .manifests
                    .get(manifest)
                    .and_then(|manifest| manifest.entries.get(entry))
                else {
                    continue;
                };
                if projected.total_buckets != *total_buckets {
                    continue;
                }
                active_files = active_files.saturating_add(1);
                physical_bytes = physical_bytes.saturating_add(i128::from(projected.file_size));
                physical_records = physical_records.saturating_add(i128::from(projected.row_count));
                delete_records = delete_records
                    .saturating_add(i128::from(projected.delete_row_count.unwrap_or(0)));
            }
            PaimonAccountItem::BucketCoordinate {
                bucket_coordinate_reference: reference.clone(),
                partition_reference: partition_references[partition].clone(),
                mode,
                bucket_id: *bucket_id,
                file_written_total_buckets: *total_buckets,
                active_files,
                physical_bytes: physical_bytes.to_string(),
                physical_records: physical_records.to_string(),
                delete_records: delete_records.to_string(),
                provenance: PaimonEvidenceProvenance::account_derived(),
            }
        })
        .collect()
}

struct DataFileIdentityInputs<'a> {
    walk: &'a ValidatedWalk,
    schema: &'a TableSchema,
    locations: &'a IdentityLocations,
    identity_references: &'a BTreeMap<FileIdentity, String>,
    membership: &'a BTreeMap<FileIdentity, PaimonMembershipOutcome>,
    partition_references: &'a BTreeMap<Vec<u8>, String>,
    bucket_references: &'a BTreeMap<BucketKey, String>,
    entry_references: &'a BTreeMap<(usize, usize), String>,
}

fn data_file_identity_items(inputs: DataFileIdentityInputs<'_>) -> Vec<PaimonAccountItem> {
    let DataFileIdentityInputs {
        walk,
        schema,
        locations,
        identity_references,
        membership,
        partition_references,
        bucket_references,
        entry_references,
    } = inputs;
    locations
        .iter()
        .filter_map(|(identity, positions)| {
            let (manifest_index, entry_index) = positions.first().copied()?;
            let occurrence = walk.occurrences.iter().find(|occurrence| {
                occurrence.manifest == manifest_index && occurrence.entry == entry_index
            })?;
            let manifest = walk.manifests.get(manifest_index)?;
            let projected = manifest.entries.get(entry_index)?;
            let native = manifest.native_entries.get(entry_index)?.file();
            let membership_outcome = membership[identity];
            let file_reference = match &projected.drill_in {
                DrillIn::Available { file_reference }
                | DrillIn::Unavailable { file_reference, .. }
                    if membership_outcome == PaimonMembershipOutcome::Active =>
                {
                    Some(file_reference.clone())
                }
                _ => None,
            };
            let bucket_reference = (membership_outcome == PaimonMembershipOutcome::Active)
                .then(|| {
                    bucket_references
                        .get(&(
                            identity.partition.clone(),
                            identity.bucket,
                            projected.total_buckets,
                        ))
                        .cloned()
                })
                .flatten();
            let structure_availability = match membership_outcome {
                PaimonMembershipOutcome::Active => projected.drill_in.clone(),
                PaimonMembershipOutcome::Inactive => DrillIn::NotImplemented {
                    reason: "This identity is inactive in the selected Revision and owns no child authority."
                        .to_owned(),
                },
                PaimonMembershipOutcome::Conflict => DrillIn::Rejected {
                    reason: "This identity has conflicting retained metadata and owns no child authority."
                        .to_owned(),
                },
            };
            Some(PaimonAccountItem::DataFileIdentity {
                data_file_identity_reference: identity_references[identity].clone(),
                manifest_entry_references: positions
                    .iter()
                    .filter_map(|position| entry_references.get(position).cloned())
                    .collect(),
                membership: membership_outcome,
                partition_reference: Some(partition_references[&identity.partition].clone()),
                bucket_coordinate_reference: bucket_reference,
                file_reference,
                file_name: identity.file_name.clone(),
                file_format: occurrence.format.label(),
                level: identity.level,
                file_size: native.file_size.to_string(),
                physical_records: native.row_count.to_string(),
                delete_records: native.delete_row_count.map(|value| value.to_string()),
                write_schema_id: native.schema_id.to_string(),
                statistics: Box::new(statistics_disposition(native, projected, schema)),
                provider_readability: match (
                    membership_outcome,
                    matches!(
                        &walk.provider_inventory_status,
                        ProviderInventoryStatus::Agrees { .. }
                    ),
                ) {
                    (PaimonMembershipOutcome::Active, true) => {
                        PaimonProviderReadability::Readable
                    }
                    (PaimonMembershipOutcome::Active, false) => {
                        PaimonProviderReadability::Unavailable
                    }
                    _ => PaimonProviderReadability::NotApplicable,
                },
                structure_availability,
                provenance: PaimonEvidenceProvenance::account_derived(),
                membership_provenance: PaimonEvidenceProvenance::account_derived(),
                file_metadata_provenance: PaimonEvidenceProvenance::decoder_native(),
                provider_readability_provenance: PaimonEvidenceProvenance::provider_derived(),
                structure_provenance: PaimonEvidenceProvenance::account_derived(),
            })
        })
        .collect()
}

fn statistics_disposition(
    file: &paimon::spec::DataFileMeta,
    projected: &super::PaimonManifestEntry,
    schema: &TableSchema,
) -> PaimonStatisticsDisposition {
    let write_schema_id = file.schema_id.to_string();
    let raw_retained_value_reference = projected.retained_value_reference.clone();
    if file.schema_id != schema.id() {
        return PaimonStatisticsDisposition::Unavailable {
            write_schema_id,
            raw_retained_value_reference,
            reason: PaimonStatisticsReason::WriteSchemaNotRetained,
            provenance: PaimonEvidenceProvenance::decoder_native(),
        };
    }
    let stats = &file.value_stats;
    let empty = stats.null_counts().is_empty()
        && [stats.min_values(), stats.max_values()]
            .into_iter()
            .all(|bytes| BinaryRow::from_serialized_bytes(bytes).is_ok_and(|row| row.arity() == 0));
    if empty {
        return PaimonStatisticsDisposition::Absent {
            write_schema_id,
            raw_retained_value_reference,
            provenance: PaimonEvidenceProvenance::decoder_native(),
        };
    }
    let typed_fields = schema
        .fields()
        .iter()
        .filter_map(|field| {
            let stats = file.value_stats_for_field(schema.id(), schema.fields(), field)?;
            Some(PaimonTypedStatistic {
                field_id: field.id(),
                field_name: field.name().to_owned(),
                field_type: format!("{:?}", field.data_type()),
                min_value: stats.min_value.as_ref().map(datum_value),
                max_value: stats.max_value.as_ref().map(datum_value),
                null_count: stats.null_count.map(|value| value.to_string()),
            })
        })
        .collect::<Vec<_>>();
    let decoded_field_count = typed_fields.len();
    if decoded_field_count == schema.fields().len() {
        PaimonStatisticsDisposition::Available {
            write_schema_id,
            raw_retained_value_reference,
            typed_field_count: decoded_field_count,
            typed_fields,
            provenance: PaimonEvidenceProvenance::decoder_native(),
        }
    } else {
        PaimonStatisticsDisposition::Unknown {
            write_schema_id,
            raw_retained_value_reference,
            decoded_field_count,
            typed_fields,
            reason: PaimonStatisticsReason::TypedBoundsIncomplete,
            provenance: PaimonEvidenceProvenance::decoder_native(),
        }
    }
}

type IndexAndDeletionItems = (Vec<PaimonAccountItem>, Vec<PaimonAccountItem>);

struct IndexAndDvInputs<'a> {
    walk: &'a ValidatedWalk,
    partition_references: &'a BTreeMap<Vec<u8>, String>,
    identity_references: &'a BTreeMap<FileIdentity, String>,
    arena: &'a str,
    retained_values: &'a mut BTreeMap<String, RetainedValue>,
    retained_value_ordinal: &'a mut usize,
    artifact_reference_count: &'a mut usize,
    index_retained_references: &'a mut BTreeSet<String>,
}

fn index_and_dv_items(inputs: IndexAndDvInputs<'_>) -> IndexAndDeletionItems {
    let IndexAndDvInputs {
        walk,
        partition_references,
        identity_references,
        arena,
        retained_values,
        retained_value_ordinal,
        artifact_reference_count,
        index_retained_references,
    } = inputs;
    let Some(index_manifest) = &walk.index_manifest else {
        return (Vec::new(), Vec::new());
    };
    let artifact_reference = format!("paimon-index-manifest-artifact-{arena}-0");
    let mut indexes = Vec::with_capacity(index_manifest.entries.len());
    let mut declarations = Vec::new();
    for (source_ordinal, entry) in index_manifest.entries.iter().enumerate() {
        let index_reference = format!("paimon-index-entry-{arena}-{source_ordinal:x}");
        let physical_artifact_reference =
            super::plain_name(&entry.index_file.file_name).then(|| {
                let reference = format!("paimon-artifact-{arena}-{:x}", *artifact_reference_count);
                *artifact_reference_count = (*artifact_reference_count).saturating_add(1);
                reference
            });
        let retained_reference = mint_retained_value_reference(arena, retained_value_ordinal);
        if let Ok(bytes) = serde_json::to_vec(entry) {
            retained_values.insert(
                retained_reference.clone(),
                RetainedValue {
                    kind: "paimonIndexManifestEntryJson",
                    bytes: Arc::from(bytes),
                },
            );
            index_retained_references.insert(retained_reference.clone());
        }
        let kind = match entry.kind {
            FileKind::Add => "add",
            FileKind::Delete => "delete",
        };
        indexes.push(PaimonAccountItem::IndexEntry {
            index_entry_reference: index_reference.clone(),
            index_manifest_artifact_reference: artifact_reference.clone(),
            artifact_reference: physical_artifact_reference.clone(),
            index_manifest_file_name: index_manifest.file_name.clone(),
            index_manifest_observed_bytes: index_manifest.observed_file_size,
            source_ordinal,
            kind,
            partition_reference: partition_references.get(&entry.partition).cloned(),
            bucket: entry.bucket,
            version: entry.version,
            index_type: entry.index_file.index_type.clone(),
            file_name: entry.index_file.file_name.clone(),
            file_size: entry.index_file.file_size.to_string(),
            row_count: entry.index_file.row_count.to_string(),
            provider_visible: entry.kind == FileKind::Add,
            retained_value_reference: retained_reference,
            provenance: PaimonEvidenceProvenance::decoder_native(),
        });

        if let Some(ranges) = &entry.index_file.deletion_vectors_ranges {
            for (range_ordinal, (declared_data_file_name, range)) in ranges.iter().enumerate() {
                let key = (
                    declared_data_file_name.clone(),
                    i64::from(range.offset),
                    i64::from(range.length),
                    range.cardinality,
                );
                let exact_identity = walk.provider_dv_associations.get(&key);
                let exact_reference = exact_identity
                    .and_then(|identity| identity_references.get(identity))
                    .cloned();
                let same_name_count = identity_references
                    .keys()
                    .filter(|identity| identity.file_name == *declared_data_file_name)
                    .count();
                let association = if walk.provider_dv_conflicts.contains(&key) {
                    PaimonDeclarationAssociation::Conflict
                } else if exact_reference.is_some() {
                    PaimonDeclarationAssociation::Exact
                } else if same_name_count <= 1 {
                    PaimonDeclarationAssociation::WeakNameOnly
                } else {
                    PaimonDeclarationAssociation::Conflict
                };
                let declaration = PaimonAccountItem::DeletionVector {
                    deletion_vector_declaration_reference: format!(
                        "paimon-deletion-vector-{arena}-{:x}",
                        declarations.len()
                    ),
                    index_entry_reference: index_reference.clone(),
                    artifact_reference: physical_artifact_reference.clone(),
                    range_ordinal,
                    declared_data_file_name: declared_data_file_name.clone(),
                    offset: range.offset.to_string(),
                    length: range.length.to_string(),
                    cardinality: range.cardinality.map(|value| value.to_string()),
                    data_file_identity_reference: exact_reference,
                    association,
                    provenance: PaimonEvidenceProvenance::decoder_native(),
                };
                declarations.push(declaration);
            }
        }
    }
    (indexes, declarations)
}

fn decode_partition_values(partition: &[u8], schema: &TableSchema) -> PaimonTypedPartitionValues {
    let fields = schema.partition_fields();
    if fields.is_empty() {
        return PaimonTypedPartitionValues {
            status: PaimonTypedValueStatus::Available,
            values: Vec::new(),
            reason: None,
        };
    }
    let row = match BinaryRow::from_serialized_bytes(partition) {
        Ok(row) => row,
        Err(error) => {
            return PaimonTypedPartitionValues {
                status: PaimonTypedValueStatus::Unavailable,
                values: Vec::new(),
                reason: Some(format!("Partition BinaryRow could not be decoded: {error}")),
            };
        }
    };
    if usize::try_from(row.arity()).ok() != Some(fields.len()) {
        return PaimonTypedPartitionValues {
            status: PaimonTypedValueStatus::Unavailable,
            values: Vec::new(),
            reason: Some("Partition BinaryRow arity does not match the selected Schema".to_owned()),
        };
    }
    let mut values = Vec::with_capacity(fields.len());
    for (ordinal, field) in fields.iter().enumerate() {
        let datum = match row.get_datum(ordinal, field.data_type()) {
            Ok(datum) => datum,
            Err(error) => {
                return PaimonTypedPartitionValues {
                    status: PaimonTypedValueStatus::Unavailable,
                    values: Vec::new(),
                    reason: Some(format!(
                        "Partition field {} could not be decoded: {error}",
                        field.id()
                    )),
                };
            }
        };
        let is_null = datum.is_none();
        values.push(PaimonTypedPartitionValue {
            field_id: field.id(),
            field_name: field.name().to_owned(),
            field_type: format!("{:?}", field.data_type()),
            value: datum.as_ref().map_or_else(String::new, datum_value),
            is_null,
        });
    }
    PaimonTypedPartitionValues {
        status: PaimonTypedValueStatus::Available,
        values,
        reason: None,
    }
}

fn datum_value(value: &Datum) -> String {
    match value {
        Datum::Bool(value) => value.to_string(),
        Datum::TinyInt(value) => value.to_string(),
        Datum::SmallInt(value) => value.to_string(),
        Datum::Int(value) => value.to_string(),
        Datum::Long(value) => value.to_string(),
        Datum::Float(value) => value.to_string(),
        Datum::Double(value) => value.to_string(),
        Datum::String(value) => value.clone(),
        Datum::Date(value) => value.to_string(),
        Datum::Time(value) => value.to_string(),
        Datum::Timestamp { millis, nanos } => format!("{millis}:{nanos}"),
        Datum::LocalZonedTimestamp { millis, nanos } => format!("{millis}:{nanos}"),
        Datum::Decimal {
            unscaled,
            precision,
            scale,
        } => format!("{unscaled}:{precision}:{scale}"),
        Datum::Bytes(value) => hex_preview(value, value.len()),
        Datum::Variant { value, metadata } => {
            format!(
                "{}:{}",
                hex_preview(value, value.len()),
                hex_preview(metadata, metadata.len())
            )
        }
    }
}

fn hex_preview(bytes: &[u8], limit: usize) -> String {
    let mut out = String::with_capacity(bytes.len().min(limit).saturating_mul(2));
    for byte in bytes.iter().take(limit) {
        use std::fmt::Write as _;
        let _ = write!(out, "{byte:02x}");
    }
    out
}

fn parent_reference(parent: &PaimonAccountPageParent) -> String {
    match parent {
        PaimonAccountPageParent::ManifestArtifact {
            manifest_artifact_reference,
        } => manifest_artifact_reference.clone(),
        PaimonAccountPageParent::Partition {
            partition_reference,
        } => partition_reference.clone(),
        PaimonAccountPageParent::BucketCoordinate {
            bucket_coordinate_reference,
        } => bucket_coordinate_reference.clone(),
        PaimonAccountPageParent::IndexEntry {
            index_entry_reference,
        } => index_entry_reference.clone(),
    }
}

enum ParentReferenceMatch<'a> {
    ManifestArtifact(&'a str),
    Partition(&'a str),
    Bucket(&'a str),
    Index(&'a str),
}

impl ParentReferenceMatch<'_> {
    fn matches(&self, item: &PaimonAccountItem) -> bool {
        match (self, item) {
            (
                Self::ManifestArtifact(expected),
                PaimonAccountItem::ManifestArtifact {
                    manifest_artifact_reference,
                    ..
                },
            ) => manifest_artifact_reference == expected,
            (
                Self::Partition(expected),
                PaimonAccountItem::Partition {
                    partition_reference,
                    ..
                },
            ) => partition_reference == expected,
            (
                Self::Bucket(expected),
                PaimonAccountItem::BucketCoordinate {
                    bucket_coordinate_reference,
                    ..
                },
            ) => bucket_coordinate_reference == expected,
            (
                Self::Index(expected),
                PaimonAccountItem::IndexEntry {
                    index_entry_reference,
                    ..
                },
            ) => index_entry_reference == expected,
            _ => false,
        }
    }
}

fn item_belongs_to_parent(
    item: &PaimonAccountItem,
    parent: Option<&PaimonAccountPageParent>,
) -> bool {
    match (parent, item) {
        (None, _) => true,
        (
            Some(PaimonAccountPageParent::ManifestArtifact {
                manifest_artifact_reference,
            }),
            PaimonAccountItem::ManifestEntry {
                manifest_artifact_reference: candidate,
                ..
            },
        ) => candidate == manifest_artifact_reference,
        (
            Some(PaimonAccountPageParent::Partition {
                partition_reference,
            }),
            PaimonAccountItem::BucketCoordinate {
                partition_reference: candidate,
                ..
            },
        ) => candidate == partition_reference,
        (
            Some(PaimonAccountPageParent::BucketCoordinate {
                bucket_coordinate_reference,
            }),
            PaimonAccountItem::DataFileIdentity {
                bucket_coordinate_reference: Some(candidate),
                ..
            },
        ) => candidate == bucket_coordinate_reference,
        (
            Some(PaimonAccountPageParent::IndexEntry {
                index_entry_reference,
            }),
            PaimonAccountItem::DeletionVector {
                index_entry_reference: candidate,
                ..
            },
        ) => candidate == index_entry_reference,
        _ => false,
    }
}

const PAIMON_DEPENDENCY_REVISION: &str = "403a2b2e9bfc4ea66cd7e633619f1460efd18bc8";

fn physical_capabilities() -> Vec<PhysicalArtifactCapability> {
    const FAMILIES: [PaimonArtifactFamily; 22] = [
        PaimonArtifactFamily::ActiveParquetData,
        PaimonArtifactFamily::OrcData,
        PaimonArtifactFamily::AvroData,
        PaimonArtifactFamily::ParquetChangelog,
        PaimonArtifactFamily::OrcChangelog,
        PaimonArtifactFamily::AvroChangelog,
        PaimonArtifactFamily::IndexManifestOccurrence,
        PaimonArtifactFamily::DeletionVector,
        PaimonArtifactFamily::DynamicHash,
        PaimonArtifactFamily::FileIndexContainer,
        PaimonArtifactFamily::FileIndexFamilyPayload,
        PaimonArtifactFamily::DedicatedBlob,
        PaimonArtifactFamily::DedicatedVectorVortex,
        PaimonArtifactFamily::UnclassifiedExtraFile,
        PaimonArtifactFamily::PrimaryKeyVector,
        PaimonArtifactFamily::PrimaryKeyFullText,
        PaimonArtifactFamily::SortedGlobalBtree,
        PaimonArtifactFamily::SortedGlobalBitmap,
        PaimonArtifactFamily::GlobalVectorLumina,
        PaimonArtifactFamily::GlobalVectorIvf,
        PaimonArtifactFamily::GlobalFullText,
        PaimonArtifactFamily::GlobalMultivalue,
    ];
    const SURFACES: [PaimonArtifactSurface; 5] = [
        PaimonArtifactSurface::Semantic,
        PaimonArtifactSurface::RetainedStructure,
        PaimonArtifactSurface::LiveDetail,
        PaimonArtifactSurface::PhysicalPreview,
        PaimonArtifactSurface::ArtifactQuery,
    ];
    FAMILIES
        .into_iter()
        .flat_map(|family| {
            SURFACES.into_iter().map(move |surface| {
                let (support, basis, reason) = capability_disposition(family, surface);
                let capability = PhysicalArtifactCapability {
                    family,
                    surface,
                    support,
                    basis,
                    reason,
                    dependency_revision: PAIMON_DEPENDENCY_REVISION,
                };
                capability
                    .validate_phase_one()
                    .expect("the compiled Paimon Phase 1 capability matrix is valid");
                capability
            })
        })
        .collect()
}

fn capability_disposition(
    family: PaimonArtifactFamily,
    surface: PaimonArtifactSurface,
) -> (CapabilitySupport, CapabilityBasis, Option<CapabilityReason>) {
    use PaimonArtifactFamily as Family;
    use PaimonArtifactSurface as Surface;

    if family == Family::GlobalMultivalue {
        return not_implemented(
            CapabilityBasis::NewerUpstreamVocabulary,
            CapabilityReason::NewerUpstreamVocabulary,
        );
    }
    if matches!(
        family,
        Family::DedicatedVectorVortex | Family::PrimaryKeyFullText | Family::GlobalFullText
    ) && surface != Surface::Semantic
    {
        return not_implemented(
            CapabilityBasis::DependencyFeatureDisabled,
            CapabilityReason::DependencyFeatureDisabled,
        );
    }
    if surface == Surface::ArtifactQuery {
        return if matches!(
            family,
            Family::PrimaryKeyVector
                | Family::SortedGlobalBtree
                | Family::SortedGlobalBitmap
                | Family::GlobalVectorLumina
                | Family::GlobalVectorIvf
        ) {
            not_implemented(
                CapabilityBasis::PinnedDependency,
                CapabilityReason::ProductCut,
            )
        } else {
            not_implemented(
                CapabilityBasis::PinnedDependency,
                CapabilityReason::WholeTableQueryOnly,
            )
        };
    }
    if surface == Surface::Semantic {
        return implemented(CapabilityBasis::PinnedDependency);
    }

    match family {
        Family::ActiveParquetData => implemented(CapabilityBasis::PinnedDependency),
        Family::OrcData | Family::AvroData | Family::OrcChangelog | Family::AvroChangelog => {
            not_implemented(
                CapabilityBasis::PrisenaOwnedPinnedFormat,
                CapabilityReason::DecoderAndFixtureMissing,
            )
        }
        Family::ParquetChangelog => not_implemented(
            CapabilityBasis::PinnedDependency,
            CapabilityReason::ProductCut,
        ),
        Family::IndexManifestOccurrence => match surface {
            Surface::RetainedStructure => implemented(CapabilityBasis::PinnedDependency),
            Surface::LiveDetail | Surface::PhysicalPreview => not_implemented(
                CapabilityBasis::PinnedDependency,
                CapabilityReason::SurfaceNotApplicable,
            ),
            Surface::Semantic | Surface::ArtifactQuery => unreachable!(),
        },
        Family::DeletionVector | Family::DynamicHash => match surface {
            Surface::RetainedStructure | Surface::PhysicalPreview => not_implemented(
                CapabilityBasis::PinnedDependency,
                CapabilityReason::SurfaceNotApplicable,
            ),
            Surface::LiveDetail => not_implemented(
                CapabilityBasis::PrisenaOwnedPinnedFormat,
                CapabilityReason::DecoderAndFixtureMissing,
            ),
            Surface::Semantic | Surface::ArtifactQuery => unreachable!(),
        },
        Family::FileIndexContainer => match surface {
            Surface::RetainedStructure | Surface::LiveDetail => not_implemented(
                CapabilityBasis::PrisenaOwnedPinnedFormat,
                CapabilityReason::DecoderAndFixtureMissing,
            ),
            Surface::PhysicalPreview => not_implemented(
                CapabilityBasis::PinnedDependency,
                CapabilityReason::SurfaceNotApplicable,
            ),
            Surface::Semantic | Surface::ArtifactQuery => unreachable!(),
        },
        Family::FileIndexFamilyPayload => match surface {
            Surface::RetainedStructure => not_implemented(
                CapabilityBasis::PinnedDependency,
                CapabilityReason::ProductCut,
            ),
            Surface::LiveDetail => not_implemented(
                CapabilityBasis::PinnedDependency,
                CapabilityReason::DecoderAndFixtureMissing,
            ),
            Surface::PhysicalPreview => not_implemented(
                CapabilityBasis::PinnedDependency,
                CapabilityReason::SurfaceNotApplicable,
            ),
            Surface::Semantic | Surface::ArtifactQuery => unreachable!(),
        },
        Family::DedicatedBlob => not_implemented(
            CapabilityBasis::PrisenaOwnedPinnedFormat,
            CapabilityReason::DecoderAndFixtureMissing,
        ),
        Family::DedicatedVectorVortex | Family::PrimaryKeyFullText | Family::GlobalFullText => {
            unreachable!("feature-disabled non-semantic cells return above")
        }
        Family::UnclassifiedExtraFile => match surface {
            Surface::RetainedStructure | Surface::LiveDetail => not_implemented(
                CapabilityBasis::PinnedDependency,
                CapabilityReason::UnclassifiedExtraFile,
            ),
            Surface::PhysicalPreview => not_implemented(
                CapabilityBasis::PinnedDependency,
                CapabilityReason::SurfaceNotApplicable,
            ),
            Surface::Semantic | Surface::ArtifactQuery => unreachable!(),
        },
        Family::PrimaryKeyVector => match surface {
            Surface::RetainedStructure => not_implemented(
                CapabilityBasis::PinnedDependency,
                CapabilityReason::DecoderAndFixtureMissing,
            ),
            Surface::LiveDetail => not_implemented(
                CapabilityBasis::PinnedDependency,
                CapabilityReason::ProductCut,
            ),
            Surface::PhysicalPreview => not_implemented(
                CapabilityBasis::PinnedDependency,
                CapabilityReason::SurfaceNotApplicable,
            ),
            Surface::Semantic | Surface::ArtifactQuery => unreachable!(),
        },
        Family::SortedGlobalBtree | Family::SortedGlobalBitmap => match surface {
            Surface::RetainedStructure | Surface::LiveDetail => not_implemented(
                CapabilityBasis::PinnedDependency,
                CapabilityReason::DecoderAndFixtureMissing,
            ),
            Surface::PhysicalPreview => not_implemented(
                CapabilityBasis::PinnedDependency,
                CapabilityReason::SurfaceNotApplicable,
            ),
            Surface::Semantic | Surface::ArtifactQuery => unreachable!(),
        },
        Family::GlobalVectorLumina | Family::GlobalVectorIvf => match surface {
            Surface::RetainedStructure => not_implemented(
                CapabilityBasis::PinnedDependency,
                CapabilityReason::DecoderAndFixtureMissing,
            ),
            Surface::LiveDetail => not_implemented(
                CapabilityBasis::PinnedDependency,
                CapabilityReason::ProductCut,
            ),
            Surface::PhysicalPreview => not_implemented(
                CapabilityBasis::PinnedDependency,
                CapabilityReason::SurfaceNotApplicable,
            ),
            Surface::Semantic | Surface::ArtifactQuery => unreachable!(),
        },
        Family::GlobalMultivalue => unreachable!("newer vocabulary returns above"),
    }
}

fn implemented(
    basis: CapabilityBasis,
) -> (CapabilitySupport, CapabilityBasis, Option<CapabilityReason>) {
    (CapabilitySupport::Implemented, basis, None)
}

fn not_implemented(
    basis: CapabilityBasis,
    reason: CapabilityReason,
) -> (CapabilitySupport, CapabilityBasis, Option<CapabilityReason>) {
    (CapabilitySupport::NotImplemented, basis, Some(reason))
}

fn valid_parent(kind: PaimonAccountPageKind, parent: Option<&PaimonAccountPageParent>) -> bool {
    matches!(
        (kind, parent),
        (
            PaimonAccountPageKind::ManifestOccurrences
                | PaimonAccountPageKind::ManifestArtifacts
                | PaimonAccountPageKind::Partitions
                | PaimonAccountPageKind::ChangelogEntries
                | PaimonAccountPageKind::IndexEntries,
            None,
        ) | (
            PaimonAccountPageKind::DataFileIdentities,
            None | Some(PaimonAccountPageParent::BucketCoordinate { .. }),
        ) | (
            PaimonAccountPageKind::ManifestEntries,
            None | Some(PaimonAccountPageParent::ManifestArtifact { .. }),
        ) | (
            PaimonAccountPageKind::BucketCoordinates,
            None | Some(PaimonAccountPageParent::Partition { .. }),
        ) | (
            PaimonAccountPageKind::DeletionVectors,
            None | Some(PaimonAccountPageParent::IndexEntry { .. }),
        )
    )
}

#[allow(dead_code)]
fn _provenance_shape_guard() -> PaimonEvidenceProvenance {
    PaimonEvidenceProvenance::account_derived()
}
