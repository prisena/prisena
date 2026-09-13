//! Immutable, zero-source-I/O Current Revision Account projections.
//!
//! The arena owns the format-native explanation retained by one Paimon
//! Session. Callers receive only a bounded root or a bounded page; paths and
//! source capabilities never cross this interface.

use std::borrow::Borrow;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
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
    DataFileFormat, DrillIn, EntryAvailability, FileIdentity, ManifestOccurrence, ManifestRole,
    PaimonManifestEntryPage, PaimonManifestPage, PaimonOverview, PaimonRetainedValueWindow,
    ProviderInventoryStatus, RetainedValue, ValidatedWalk, WalkedManifest,
};

pub const PAIMON_CURRENT_REVISION_ACCOUNT_SCHEMA_VERSION: u32 = 2;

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

/// Which window of one retained collection holds one exact reference.
///
/// A caller that holds a reference but not an ordinal cannot ask for its page,
/// and walking the collection window by window to find it costs one request
/// per window while the arena already knows the answer. This request names the
/// collection, its parent and the window length the caller reads in, and is
/// answered with the very page [`PaimonAccountPageRequest`] would have been
/// answered with at the aligned offset — no other reading, and no ordinal the
/// caller could have invented.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaimonAccountItemLocationRequest {
    pub kind: PaimonAccountPageKind,
    pub parent: Option<PaimonAccountPageParent>,
    pub reference: String,
    pub limit: usize,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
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

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PaimonIdentityMetadataStatus {
    Available,
    Conflict,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
enum PaimonDataFileStructureAvailability {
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
    NotApplicable { reason: String },
    #[serde(rename_all = "camelCase")]
    Rejected { reason: String },
}

const DATA_FILE_STRUCTURE_UNAVAILABLE_REASON: &str =
    "Open-time structure capture was unavailable; no child structure is exposed.";

impl From<DrillIn> for PaimonDataFileStructureAvailability {
    fn from(value: DrillIn) -> Self {
        match value {
            DrillIn::Available { file_reference } => Self::Available { file_reference },
            DrillIn::Unavailable {
                file_reference,
                reason: _,
            } => Self::Unavailable {
                file_reference,
                reason: DATA_FILE_STRUCTURE_UNAVAILABLE_REASON.to_owned(),
            },
            DrillIn::NotImplemented { reason } => Self::NotImplemented { reason },
            DrillIn::Rejected { reason } => Self::Rejected { reason },
        }
    }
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
    Conflict {
        reason: PaimonStatisticsReason,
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

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaimonGlobalIndexMetadata {
    pub row_range_start: String,
    pub row_range_end: String,
    pub index_field_id: i32,
    pub extra_field_ids: Vec<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub index_meta_bytes: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_meta_bytes: Option<usize>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PaimonStatisticsReason {
    WriteSchemaNotRetained,
    TypedBoundsIncomplete,
    ConflictingIdentityMetadata,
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

/// One retained Manifest entry kind, as the wire spells it.
///
/// `Unknown` is not a third kind Paimon writes. It marks an entry whose
/// `_KIND` this Session could not read, which is the same evidence the walk
/// already refuses to derive an active set from; publishing it as a kind keeps
/// the inconsistency visible instead of quietly reading it as an add.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PaimonManifestEntryKind {
    Add,
    Delete,
    Unknown,
}

impl PaimonManifestEntryKind {
    /// Every kind the wire may carry, in the order a set publishes them.
    const ORDER: [Self; 3] = [Self::Add, Self::Delete, Self::Unknown];

    /// The kind the walk read on one occurrence, as this account's own type.
    ///
    /// The walk stores what it read from the entry's `_KIND`, and anything it
    /// could not name is already its own word there; this is the one place the
    /// two vocabularies meet.
    fn of(word: &str) -> Self {
        match word {
            "add" => Self::Add,
            "delete" => Self::Delete,
            _ => Self::Unknown,
        }
    }

    const fn bit(self) -> u8 {
        match self {
            Self::Add => 1,
            Self::Delete => 1 << 1,
            Self::Unknown => 1 << 2,
        }
    }
}

/// The distinct Manifest entry kinds one retained identity was declared under.
///
/// A set of at most three values, held as three bits: an identity carries one
/// account-page slot per retained file, and a three-element `Vec` would spend a
/// heap allocation and twenty-four bytes per identity on a reading that is one
/// byte wide. It serializes as the ordered subset of `["add", "delete",
/// "unknown"]`, which is exactly what the strict frontend decoder already
/// accepts — distinct, at most three, and never more than the entry references
/// they were read from.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(into = "Vec<PaimonManifestEntryKind>")]
pub struct PaimonManifestEntryKinds(u8);

impl PaimonManifestEntryKinds {
    fn insert(&mut self, kind: PaimonManifestEntryKind) {
        self.0 |= kind.bit();
    }

    fn contains(self, kind: PaimonManifestEntryKind) -> bool {
        self.0 & kind.bit() != 0
    }

    /// The kinds in the one order the wire publishes them in.
    fn iter(self) -> impl Iterator<Item = PaimonManifestEntryKind> {
        PaimonManifestEntryKind::ORDER
            .into_iter()
            .filter(move |kind| self.contains(*kind))
    }
}

impl From<PaimonManifestEntryKinds> for Vec<PaimonManifestEntryKind> {
    fn from(kinds: PaimonManifestEntryKinds) -> Self {
        kinds.iter().collect()
    }
}

impl FromIterator<PaimonManifestEntryKind> for PaimonManifestEntryKinds {
    fn from_iter<T: IntoIterator<Item = PaimonManifestEntryKind>>(kinds: T) -> Self {
        let mut set = Self::default();
        for kind in kinds {
            set.insert(kind);
        }
        set
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaimonDataFileIdentityAccountItem {
    data_file_identity_reference: String,
    manifest_entry_references: Vec<String>,
    /// Distinct source entry kinds, not inferred from current membership.
    manifest_entry_kinds: PaimonManifestEntryKinds,
    membership: PaimonMembershipOutcome,
    metadata_status: PaimonIdentityMetadataStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    partition_reference: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    bucket_coordinate_reference: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    file_reference: Option<String>,
    file_name: String,
    file_format: &'static str,
    /// The LSM level the entry declared this file at. A bucket's own file
    /// window is ordered by it (see [`PaimonAccountPage`]); the unparented
    /// inventory is not.
    level: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    file_size: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    physical_records: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    delete_records: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    min_sequence_number: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_sequence_number: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    write_schema_id: Option<String>,
    statistics: Box<PaimonStatisticsDisposition>,
    provider_readability: PaimonProviderReadability,
    structure_availability: PaimonDataFileStructureAvailability,
    provenance: PaimonEvidenceProvenance,
    membership_provenance: PaimonEvidenceProvenance,
    file_metadata_provenance: PaimonEvidenceProvenance,
    provider_readability_provenance: PaimonEvidenceProvenance,
    structure_provenance: PaimonEvidenceProvenance,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaimonManifestOccurrenceAccountItem {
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
    added_files: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    deleted_files: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    retained_value_reference: Option<String>,
    provenance: PaimonEvidenceProvenance,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaimonManifestArtifactAccountItem {
    manifest_artifact_reference: String,
    file_name: String,
    occurrence_count: usize,
    entry_count: usize,
    observed_file_size: u64,
    provenance: PaimonEvidenceProvenance,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaimonManifestEntryAccountItem {
    manifest_entry_reference: String,
    manifest_artifact_reference: String,
    source_ordinal: usize,
    role: &'static str,
    kind: PaimonManifestEntryKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    data_file_identity_reference: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    membership: Option<PaimonMembershipOutcome>,
    file_name: String,
    file_format: &'static str,
    retained_value_reference: String,
    provenance: PaimonEvidenceProvenance,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaimonPartitionAccountItem {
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
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaimonBucketCoordinateAccountItem {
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
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaimonChangelogEntryAccountItem {
    manifest_entry_reference: String,
    manifest_artifact_reference: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    artifact_reference: Option<String>,
    source_ordinal: usize,
    kind: PaimonManifestEntryKind,
    file_name: String,
    file_format: &'static str,
    physical_records: String,
    provenance: PaimonEvidenceProvenance,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaimonIndexEntryAccountItem {
    index_entry_reference: String,
    index_manifest_artifact_reference: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    artifact_reference: Option<String>,
    index_manifest_file_name: String,
    index_manifest_observed_bytes: u64,
    source_ordinal: usize,
    kind: PaimonManifestEntryKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    partition_reference: Option<String>,
    bucket: i32,
    version: i32,
    index_type: String,
    file_name: String,
    file_size: String,
    row_count: String,
    provider_visible: bool,
    declaration_count: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    global_index_metadata: Option<PaimonGlobalIndexMetadata>,
    retained_value_reference: String,
    provenance: PaimonEvidenceProvenance,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaimonDeletionVectorAccountItem {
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
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "itemKind", rename_all = "camelCase")]
pub enum PaimonAccountItem {
    ManifestOccurrence(Box<PaimonManifestOccurrenceAccountItem>),
    ManifestArtifact(Box<PaimonManifestArtifactAccountItem>),
    ManifestEntry(Box<PaimonManifestEntryAccountItem>),
    DataFileIdentity(Box<PaimonDataFileIdentityAccountItem>),
    Partition(Box<PaimonPartitionAccountItem>),
    BucketCoordinate(Box<PaimonBucketCoordinateAccountItem>),
    ChangelogEntry(Box<PaimonChangelogEntryAccountItem>),
    IndexEntry(Box<PaimonIndexEntryAccountItem>),
    DeletionVector(Box<PaimonDeletionVectorAccountItem>),
}

impl PaimonAccountItem {
    /// The one opaque reference this item is addressed by.
    ///
    /// Every variant carries several references — the parent it hangs from, the
    /// identity it names, the retained value it was read out of — and only one
    /// of them is the item itself. That one is what a caller holding a lineage
    /// member or an Outline id has, so it is the only reference a location
    /// request may be resolved against.
    pub(crate) fn reference(&self) -> &str {
        match self {
            Self::ManifestOccurrence(item) => &item.manifest_occurrence_reference,
            Self::ManifestArtifact(item) => &item.manifest_artifact_reference,
            Self::ManifestEntry(item) => &item.manifest_entry_reference,
            Self::DataFileIdentity(item) => &item.data_file_identity_reference,
            Self::Partition(item) => &item.partition_reference,
            Self::BucketCoordinate(item) => &item.bucket_coordinate_reference,
            Self::ChangelogEntry(item) => &item.manifest_entry_reference,
            Self::IndexEntry(item) => &item.index_entry_reference,
            Self::DeletionVector(item) => &item.deletion_vector_declaration_reference,
        }
    }
}

// ---------------------------------------------------------------------------
// Readings the Quick Look projection crosses (ADR-0087)
// ---------------------------------------------------------------------------
//
// The account items stay opaque on purpose: their fields are the published
// payload, and a sibling module that could build one could publish evidence the
// capture never witnessed. What a picture needs is a *reading* of a retained
// item, so each one is named here and nothing else is reachable.

impl PaimonBucketMode {
    /// The word this mode is published under, which is also the word the Quick
    /// Look identity carries. Held beside the serde rename it must equal.
    pub(crate) const fn word(self) -> &'static str {
        match self {
            Self::Fixed => "fixed",
            Self::Dynamic => "dynamic",
            Self::Unaware => "unaware",
            Self::Postpone => "postpone",
        }
    }
}

impl PaimonPartitionAccountItem {
    pub(crate) fn partition_reference(&self) -> &str {
        &self.partition_reference
    }

    pub(crate) fn typed_values(&self) -> &PaimonTypedPartitionValues {
        &self.typed_values
    }

    pub(crate) fn raw_binary_row_hex(&self) -> &str {
        &self.raw_binary_row.preview_hex
    }
}

impl PaimonBucketCoordinateAccountItem {
    pub(crate) fn bucket_coordinate_reference(&self) -> &str {
        &self.bucket_coordinate_reference
    }

    pub(crate) fn partition_reference(&self) -> &str {
        &self.partition_reference
    }

    pub(crate) fn mode(&self) -> PaimonBucketMode {
        self.mode
    }

    pub(crate) fn bucket_id(&self) -> i32 {
        self.bucket_id
    }

    pub(crate) fn active_files(&self) -> usize {
        self.active_files
    }

    pub(crate) fn physical_bytes(&self) -> &str {
        &self.physical_bytes
    }

    pub(crate) fn physical_records(&self) -> &str {
        &self.physical_records
    }

    pub(crate) fn delete_records(&self) -> &str {
        &self.delete_records
    }
}

impl PaimonDataFileIdentityAccountItem {
    pub(crate) fn data_file_identity_reference(&self) -> &str {
        &self.data_file_identity_reference
    }

    pub(crate) fn file_name(&self) -> &str {
        &self.file_name
    }

    pub(crate) fn level(&self) -> i32 {
        self.level
    }

    pub(crate) fn file_size(&self) -> Option<&str> {
        self.file_size.as_deref()
    }

    pub(crate) fn physical_records(&self) -> Option<&str> {
        self.physical_records.as_deref()
    }

    pub(crate) fn delete_records(&self) -> Option<&str> {
        self.delete_records.as_deref()
    }

    pub(crate) fn bucket_coordinate_reference(&self) -> Option<&str> {
        self.bucket_coordinate_reference.as_deref()
    }

    pub(crate) fn is_active(&self) -> bool {
        self.membership == PaimonMembershipOutcome::Active
    }
}

impl PaimonDeletionVectorAccountItem {
    pub(crate) fn data_file_identity_reference(&self) -> Option<&str> {
        self.data_file_identity_reference.as_deref()
    }
}

impl PaimonManifestOccurrenceAccountItem {
    pub(crate) fn manifest_occurrence_reference(&self) -> &str {
        &self.manifest_occurrence_reference
    }

    pub(crate) fn declaring_manifest_list(&self) -> &str {
        &self.declaring_manifest_list
    }

    pub(crate) fn role(&self) -> &'static str {
        self.role
    }

    pub(crate) fn file_name(&self) -> &str {
        &self.file_name
    }

    pub(crate) fn entry_count(&self) -> usize {
        self.entry_count
    }

    pub(crate) fn observed_file_size(&self) -> u64 {
        self.observed_file_size
    }
}

impl PaimonIndexEntryAccountItem {
    pub(crate) fn index_entry_reference(&self) -> &str {
        &self.index_entry_reference
    }

    pub(crate) fn index_manifest_file_name(&self) -> &str {
        &self.index_manifest_file_name
    }

    pub(crate) fn index_manifest_observed_bytes(&self) -> u64 {
        self.index_manifest_observed_bytes
    }

    pub(crate) fn index_type(&self) -> &str {
        &self.index_type
    }

    pub(crate) fn file_name(&self) -> &str {
        &self.file_name
    }

    pub(crate) fn file_size(&self) -> &str {
        &self.file_size
    }
}

/// One bounded window over one retained collection.
///
/// **Order.** A page publishes the retained order of its collection, with one
/// stated exception: a `dataFileIdentities` page under a
/// `bucketCoordinate` parent walks that bucket's LSM, so its items are ordered
/// by `level` ascending with ties left in the retained order (ADR-0128). One
/// bucket's window is the only place a level is a reading of the whole subject
/// rather than of a file, and a reader paging through it should meet level 0
/// before level 1 rather than meet each level scattered across every window.
/// The ordering is applied when the window is projected, for that parent only:
/// the retained list is untouched, and `parent: null` — the revision's whole
/// file inventory — and every other collection keep their own order.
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

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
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

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaimonLayoutPopulations {
    pub partition_identities: Option<usize>,
    pub bucket_coordinates: Option<usize>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaimonCurrentRevisionRoot {
    pub account_schema_version: u32,
    pub policy_version: String,
    pub origin: PaimonEvidenceOrigin,
    pub target_revision: PaimonCurrentTargetRevision,
    pub sections: PaimonCurrentRevisionSections,
    pub layout_populations: PaimonLayoutPopulations,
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
    artifact_registry: ArenaMap<String, PaimonArtifactSubject>,
    page_terminal: ArenaMap<PageKey, PaimonPageTerminal>,
    layout_retained_references: ArenaSet<String>,
    index_retained_references: ArenaSet<String>,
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

#[derive(Clone, Debug)]
struct PaimonArtifactSubject {
    family: PaimonArtifactFamily,
    owner_references: Vec<String>,
    file_name: String,
    retained_path: PathBuf,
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

    fn len(&self) -> usize {
        self.0.len()
    }

    fn clear(&mut self) {
        self.0.clear();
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

type IdentityLocations = BTreeMap<FileIdentity, Vec<(usize, usize)>>;
type BucketKey = (Vec<u8>, i32, i32);

struct OccurrenceLookup<'a> {
    by_position: BTreeMap<(usize, usize), &'a ManifestOccurrence>,
    #[cfg(test)]
    probes: std::cell::Cell<usize>,
}

impl<'a> OccurrenceLookup<'a> {
    fn of(walk: &'a ValidatedWalk) -> Result<Self, String> {
        let mut by_position = BTreeMap::new();
        for occurrence in &walk.occurrences {
            let position = (occurrence.manifest, occurrence.entry);
            if by_position.insert(position, occurrence).is_some() {
                return Err(format!(
                    "Paimon occurrence position ({}, {}) is not unique",
                    position.0, position.1
                ));
            }
        }
        Ok(Self {
            by_position,
            #[cfg(test)]
            probes: std::cell::Cell::new(0),
        })
    }

    fn get(&self, manifest: usize, entry: usize) -> Option<&'a ManifestOccurrence> {
        #[cfg(test)]
        self.probes.set(self.probes.get().saturating_add(1));
        self.by_position.get(&(manifest, entry)).copied()
    }

    #[cfg(test)]
    fn probe_count(&self) -> usize {
        self.probes.get()
    }
}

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
    pub(crate) fn preview_coordinate(
        &self,
        scope: &crate::PaimonPreviewScope,
    ) -> Result<Option<crate::preview::PreviewCoordinate>, String> {
        use crate::PaimonPreviewScope;
        let (partition_reference, bucket) = match scope {
            PaimonPreviewScope::Table => return Ok(None),
            PaimonPreviewScope::Partition {
                partition_reference,
            } => (partition_reference.as_str(), None),
            PaimonPreviewScope::Bucket { bucket_reference } => {
                let item = self
                    .retained_items(PaimonAccountPageKind::BucketCoordinates)
                    .iter()
                    .find_map(|item| match item {
                        PaimonAccountItem::BucketCoordinate(item)
                            if &item.bucket_coordinate_reference == bucket_reference =>
                        {
                            Some(item)
                        }
                        _ => None,
                    })
                    .ok_or_else(|| {
                        "Preview Bucket Reference is not retained in this Session".to_owned()
                    })?;
                (
                    item.partition_reference.as_str(),
                    Some((item.bucket_id, item.file_written_total_buckets)),
                )
            }
        };
        let item = self
            .retained_items(PaimonAccountPageKind::Partitions)
            .iter()
            .find_map(|item| match item {
                PaimonAccountItem::Partition(item)
                    if item.partition_reference == partition_reference =>
                {
                    Some(item)
                }
                _ => None,
            })
            .ok_or_else(|| {
                "Preview Partition Reference is not retained in this Session".to_owned()
            })?;
        let raw = self
            .incremental_retained_values
            .get(&item.raw_binary_row.retained_value_reference)
            .ok_or_else(|| "Preview partition bytes are not retained in this Session".to_owned())?;
        Ok(Some(crate::preview::PreviewCoordinate {
            partition: raw.bytes.to_vec(),
            bucket,
        }))
    }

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
            .filter(|manifest| {
                manifest.is_manifest_artifact && manifest.summary.role != ManifestRole::Index
            })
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
            manifest_occurrences.push(PaimonAccountItem::ManifestOccurrence(Box::new(
                PaimonManifestOccurrenceAccountItem {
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
                    added_files: manifest.summary.num_added_files,
                    deleted_files: manifest.summary.num_deleted_files,
                    retained_value_reference,
                    provenance: PaimonEvidenceProvenance::decoder_native(),
                },
            )));
        }

        let mut pages = BTreeMap::<PageKey, Vec<PaimonAccountItem>>::new();
        let mut page_terminal = BTreeMap::<PageKey, PaimonPageTerminal>::new();
        let manifest_occurrence_count = manifest_occurrences.len();
        pages.insert(
            PageKey::root(PaimonAccountPageKind::ManifestOccurrences),
            manifest_occurrences,
        );

        let mut artifact_occurrences = BTreeMap::<String, usize>::new();
        for manifest in walk.manifests.iter().filter(|manifest| {
            manifest.is_manifest_artifact && manifest.summary.role != ManifestRole::Index
        }) {
            *artifact_occurrences
                .entry(manifest.summary.file_name.clone())
                .or_default() += 1;
        }
        let mut manifest_artifacts = Vec::with_capacity(artifact_references.len());
        let mut all_manifest_entries = Vec::new();
        let mut changelog_entries = Vec::new();
        let mut artifact_subject_references =
            BTreeMap::<(PaimonArtifactFamily, PathBuf), String>::new();
        let mut artifact_registry = BTreeMap::<String, PaimonArtifactSubject>::new();
        let mut artifact_reference_count = 0_usize;
        let mut seen_artifacts = BTreeSet::new();
        let mut entry_references = BTreeMap::<(usize, usize), String>::new();
        let active_membership_unavailable = walk
            .manifests
            .iter()
            .find_map(|manifest| {
                if !matches!(
                    manifest.summary.role,
                    ManifestRole::Base | ManifestRole::Delta
                ) {
                    return None;
                }
                match &manifest.summary.entries {
                    EntryAvailability::Unavailable { reason } => Some(reason.clone()),
                    EntryAvailability::Decoded => None,
                }
            })
            .or_else(|| walk.artifact_capture_failure.clone());
        let identity_locations = if active_membership_unavailable.is_none() {
            identity_locations(walk)
        } else {
            IdentityLocations::default()
        };
        let occurrence_lookup = OccurrenceLookup::of(walk)?;
        let identity_references = identity_references(&identity_locations, &arena);
        let membership = membership_outcomes(walk, &identity_locations, &occurrence_lookup);
        for (manifest_index, manifest) in walk.manifests.iter().enumerate() {
            if !manifest.is_manifest_artifact
                || manifest.summary.role == ManifestRole::Index
                || !seen_artifacts.insert(manifest.summary.file_name.clone())
            {
                continue;
            }
            let artifact_reference = artifact_references[&manifest.summary.file_name].clone();
            manifest_artifacts.push(PaimonAccountItem::ManifestArtifact(Box::new(
                PaimonManifestArtifactAccountItem {
                    manifest_artifact_reference: artifact_reference.clone(),
                    file_name: manifest.summary.file_name.clone(),
                    occurrence_count: artifact_occurrences[&manifest.summary.file_name],
                    entry_count: manifest.native_entries.len(),
                    observed_file_size: manifest.summary.observed_file_size,
                    provenance: PaimonEvidenceProvenance::decoder_native(),
                },
            )));
            for (source_ordinal, native) in manifest.native_entries.iter().enumerate() {
                let entry_reference = format!(
                    "paimon-manifest-entry-{arena}-{:x}",
                    all_manifest_entries.len()
                );
                entry_references.insert((manifest_index, source_ordinal), entry_reference.clone());
                let occurrence = occurrence_lookup.get(manifest_index, source_ordinal);
                let identity_reference = occurrence
                    .and_then(|occurrence| occurrence.identity.as_ref())
                    .and_then(|identity| identity_references.get(identity))
                    .cloned();
                let membership_outcome = occurrence
                    .and_then(|occurrence| occurrence.identity.as_ref())
                    .and_then(|identity| membership.get(identity))
                    .copied();
                let projected = manifest.entries.get(source_ordinal);
                let item =
                    PaimonAccountItem::ManifestEntry(Box::new(PaimonManifestEntryAccountItem {
                        manifest_entry_reference: entry_reference.clone(),
                        manifest_artifact_reference: artifact_reference.clone(),
                        source_ordinal,
                        role: manifest.summary.role.label(),
                        kind: occurrence.map_or(PaimonManifestEntryKind::Unknown, |occurrence| {
                            PaimonManifestEntryKind::of(occurrence.kind)
                        }),
                        data_file_identity_reference: identity_reference,
                        membership: membership_outcome,
                        file_name: native.file().file_name.clone(),
                        file_format: DataFileFormat::of(&native.file().file_name).label(),
                        retained_value_reference: projected
                            .map(|entry| entry.retained_value_reference.clone())
                            .unwrap_or_default(),
                        provenance: PaimonEvidenceProvenance::decoder_native(),
                    }));
                if manifest.summary.role == ManifestRole::Changelog {
                    let physical_artifact_reference = occurrence.and_then(|occurrence| {
                        occurrence.identity.as_ref()?;
                        let retained_path = retained_artifact_path(
                            walk,
                            occurrence.path.as_ref(),
                            &occurrence.file_name,
                        )?;
                        let family = changelog_family(occurrence.format);
                        let subject_key = (family, retained_path.clone());
                        if let Some(reference) = artifact_subject_references.get(&subject_key) {
                            if let Some(subject) = artifact_registry.get_mut(reference)
                                && !subject.owner_references.contains(&entry_reference)
                            {
                                subject.owner_references.push(entry_reference.clone());
                            }
                            return Some(reference.clone());
                        }
                        let reference =
                            format!("paimon-artifact-{arena}-{:x}", artifact_reference_count);
                        artifact_reference_count = artifact_reference_count.saturating_add(1);
                        artifact_subject_references.insert(subject_key, reference.clone());
                        artifact_registry.insert(
                            reference.clone(),
                            PaimonArtifactSubject {
                                family,
                                owner_references: vec![entry_reference.clone()],
                                file_name: occurrence.file_name.clone(),
                                retained_path,
                            },
                        );
                        Some(reference)
                    });
                    changelog_entries.push(PaimonAccountItem::ChangelogEntry(Box::new(
                        PaimonChangelogEntryAccountItem {
                            manifest_entry_reference: entry_reference,
                            manifest_artifact_reference: artifact_reference.clone(),
                            artifact_reference: physical_artifact_reference,
                            source_ordinal,
                            kind: occurrence
                                .map_or(PaimonManifestEntryKind::Unknown, |occurrence| {
                                    PaimonManifestEntryKind::of(occurrence.kind)
                                }),
                            file_name: native.file().file_name.clone(),
                            file_format: DataFileFormat::of(&native.file().file_name).label(),
                            physical_records: native.file().row_count.to_string(),
                            provenance: PaimonEvidenceProvenance::decoder_native(),
                        },
                    )));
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
            manifest_artifacts,
        );
        pages.insert(
            PageKey::root(PaimonAccountPageKind::ManifestEntries),
            all_manifest_entries,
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
        let changelog_entry_count = changelog_entries.len();
        pages.insert(
            PageKey::root(PaimonAccountPageKind::ChangelogEntries),
            changelog_entries,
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
        let partition_identity_count = partitions.len();
        pages.insert(PageKey::root(PaimonAccountPageKind::Partitions), partitions);
        let buckets = bucket_items(
            walk,
            &identity_locations,
            &membership,
            &partition_references,
            &bucket_references,
            bucket_mode,
        );
        let bucket_coordinate_count = buckets.len();
        pages.insert(
            PageKey::root(PaimonAccountPageKind::BucketCoordinates),
            buckets,
        );

        let data_file_identities = data_file_identity_items(&DataIdentityProjectionContext {
            walk,
            schema,
            locations: &identity_locations,
            identity_references: &identity_references,
            membership: &membership,
            partition_references: &partition_references,
            bucket_references: &bucket_references,
            entry_references: &entry_references,
            occurrence_lookup: &occurrence_lookup,
        });
        pages.insert(
            PageKey::root(PaimonAccountPageKind::DataFileIdentities),
            data_file_identities,
        );
        let mut index_retained_references = BTreeSet::new();
        let (index_entries, deletion_vectors) = index_and_dv_items(&mut IndexProjectionContext {
            walk,
            partition_references: &partition_references,
            identity_references: &identity_references,
            arena: &arena,
            retained_values: &mut retained_values,
            retained_value_ordinal: &mut retained_value_ordinal,
            artifact_reference_count: &mut artifact_reference_count,
            index_retained_references: &mut index_retained_references,
            artifact_registry: &mut artifact_registry,
            artifact_subject_references: &mut artifact_subject_references,
        });
        let index_entry_count = index_entries.len();
        let deletion_vector_count = deletion_vectors.len();
        pages.insert(
            PageKey::root(PaimonAccountPageKind::IndexEntries),
            index_entries,
        );
        pages.insert(
            PageKey::root(PaimonAccountPageKind::DeletionVectors),
            deletion_vectors,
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
        if let Some(reason) = &active_membership_unavailable {
            for kind in [
                PaimonAccountPageKind::DataFileIdentities,
                PaimonAccountPageKind::Partitions,
                PaimonAccountPageKind::BucketCoordinates,
            ] {
                page_terminal.insert(
                    PageKey::root(kind),
                    unavailable_page_terminal(reason.clone()),
                );
            }
        }
        let manifest_ledger_unavailable = walk.manifests.iter().find_map(|manifest| {
            if manifest.is_manifest_artifact {
                return None;
            }
            match &manifest.summary.entries {
                EntryAvailability::Unavailable { reason } => Some(reason.clone()),
                EntryAvailability::Decoded => None,
            }
        });
        if let Some(reason) = &manifest_ledger_unavailable {
            for kind in [
                PaimonAccountPageKind::ManifestOccurrences,
                PaimonAccountPageKind::ManifestArtifacts,
            ] {
                page_terminal.insert(
                    PageKey::root(kind),
                    unavailable_page_terminal(reason.clone()),
                );
            }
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
        let active_files = if let Some(reason) = &active_membership_unavailable {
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
            PaimonSectionSummary::decoder_available(changelog_entry_count)
        };
        let layout_section = if let Some(reason) = &active_membership_unavailable {
            PaimonSectionSummary::Unavailable {
                total: 0,
                coverage: PaimonCollectionCoverage {
                    status: PaimonCollectionCoverageStatus::Unavailable,
                    examined: 0,
                    retained: 0,
                    omitted: 0,
                },
                reason: reason.clone(),
                provenance: PaimonEvidenceProvenance::account_derived(),
            }
        } else {
            PaimonSectionSummary::available(bucket_coordinate_count)
        };
        let layout_populations = if active_membership_unavailable.is_some() {
            PaimonLayoutPopulations {
                partition_identities: None,
                bucket_coordinates: None,
            }
        } else {
            PaimonLayoutPopulations {
                partition_identities: Some(partition_identity_count),
                bucket_coordinates: Some(bucket_coordinate_count),
            }
        };
        let manifest_ledger_section = if let Some(reason) = manifest_ledger_unavailable {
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
            PaimonSectionSummary::decoder_available(manifest_occurrence_count)
        };
        let index_section = index_section_summary(walk, index_entry_count);
        let deletion_vector_section = match &index_section {
            PaimonSectionSummary::Available { .. } => {
                PaimonSectionSummary::decoder_available(deletion_vector_count)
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
                manifest_ledger: manifest_ledger_section,
                active_files,
                layout: layout_section,
                changelog: changelog_section,
                indexes: index_section,
                deletion_vectors: deletion_vector_section,
                provider_inventory,
            },
            layout_populations,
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
            artifact_registry: artifact_registry.into(),
            page_terminal: page_terminal.into(),
            layout_retained_references: layout_retained_references.into(),
            index_retained_references: index_retained_references.into(),
            resources: PaimonResourceVector::default(),
            retained_breakdown: PaimonRetainedBreakdown::default(),
        };
        arena.shrink_candidate_layout();
        arena.apply_policy(policy)?;
        arena.freeze_layout();
        arena.resources = arena.remeasure_resource_vector()?;
        arena.retained_breakdown = arena.measure_retained_breakdown()?;
        Ok(arena)
    }

    pub(crate) fn root_projection(&self) -> PaimonCurrentRevisionRoot {
        self.root.clone()
    }

    /// The retained root, borrowed rather than cloned.
    ///
    /// A projection that only reads the sections and the target revision has no
    /// business allocating a copy of every capability cell to do it.
    pub(crate) fn root(&self) -> &PaimonCurrentRevisionRoot {
        &self.root
    }

    /// Every retained item of one collection, in the arena's own order.
    ///
    /// A collection the Open budget terminalized was cleared rather than
    /// truncated, so the empty slice here is the same statement its page makes:
    /// this Session retains none of it.
    pub(crate) fn retained_items(&self, kind: PaimonAccountPageKind) -> &[PaimonAccountItem] {
        self.pages
            .get(&PageKey::root(kind))
            .map_or(&[], Vec::as_slice)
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
                PaimonAccountItem::ManifestOccurrence(item)
                    if item.manifest_occurrence_reference == manifest =>
                {
                    Some(item.manifest_artifact_reference.clone())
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
                    PaimonAccountItem::ManifestEntry(item)
                        if item.manifest_artifact_reference == artifact_reference
                )
            })
            .count();
        let (start, end, effective_limit) = page_bounds(total, offset, limit);
        let items = account_entries
            .iter()
            .filter(|item| {
                matches!(
                    item,
                    PaimonAccountItem::ManifestEntry(item)
                        if item.manifest_artifact_reference == artifact_reference
                )
            })
            .skip(start)
            .take(end.saturating_sub(start))
            .map(|item| {
                let PaimonAccountItem::ManifestEntry(item) = item else {
                    return Err("Manifest entry collection contains another item kind".to_owned());
                };
                let retained = self
                    .required_retained_values
                    .get(&item.retained_value_reference)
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
                    .get(&(manifest.to_owned(), item.source_ordinal))
                    .cloned()
                    .unwrap_or_else(|| DrillIn::NotImplemented {
                        reason: "This retained occurrence owns no nested child authority."
                            .to_owned(),
                    });
                let mut projected = super::render_entry(
                    item.source_ordinal,
                    kind,
                    bucket,
                    &native,
                    native.file(),
                    DataFileFormat::of(&native.file().file_name),
                    drill_in,
                );
                projected.retained_value_reference = item.retained_value_reference.clone();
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

    /// The ordered window one request reads, or the terminal reading that
    /// stands in for the whole collection.
    ///
    /// Held apart from [`Self::page`] because a location request has to read
    /// the very same window to find a reference's ordinal in it: two callers
    /// resolving one collection differently is how a located page could stop
    /// being the page the caller would have asked for.
    fn window(
        &self,
        kind: PaimonAccountPageKind,
        parent: Option<&PaimonAccountPageParent>,
    ) -> Result<RetainedWindow<'_>, String> {
        if !valid_parent(kind, parent) {
            return Err(
                "The Current Revision page parent does not match its collection kind".to_owned(),
            );
        }
        let key = PageKey {
            kind,
            parent: parent.map(parent_reference),
        };
        let terminal = self.page_terminal.get(&key).or_else(|| {
            parent.and_then(|_| {
                self.page_terminal
                    .get(&PageKey::root(kind))
                    .filter(|terminal| terminal.status == PaimonAccountPageStatus::NotRetained)
            })
        });
        if let Some(terminal) = terminal {
            return Ok(RetainedWindow::Terminal(terminal));
        }
        if let Some(parent) = parent
            && !self.parent_reference_exists(parent)
        {
            return Err(
                "That Current Revision parent reference was not produced by this Paimon Session"
                    .to_owned(),
            );
        }
        let items = self
            .pages
            .get(&PageKey::root(kind))
            .ok_or_else(|| "That Current Revision collection is not retained".to_owned())?;
        Ok(RetainedWindow::Items(window_items(items, kind, parent)))
    }

    pub(crate) fn page(
        &self,
        request: PaimonAccountPageRequest,
    ) -> Result<PaimonAccountPage, String> {
        let belonging = match self.window(request.kind, request.parent.as_ref())? {
            RetainedWindow::Terminal(terminal) => {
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
            RetainedWindow::Items(belonging) => belonging,
        };
        let total = belonging.len();
        let (start, end, effective_limit) = page_bounds(total, request.offset, request.limit);
        let selected = belonging[start..end]
            .iter()
            .map(|item| (*item).clone())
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

    /// The window of one retained collection that holds one exact reference.
    ///
    /// The answer is literally [`Self::page`]'s own answer at the aligned
    /// offset — the same order, the same bounds, the same shape — because that
    /// is what the caller would have asked for had it known the ordinal, and
    /// because a second projection here could publish a window no page command
    /// agrees with. It reads only the retained arena and retains nothing new.
    ///
    /// A collection this Session could not retain has no reference to find and
    /// answers with its own terminal page, exactly as every offset of it does.
    /// A reference this collection does not hold under this parent is a
    /// contextual error rather than an empty window, because an empty window
    /// would read as "the collection ends here".
    pub(crate) fn locate_item(
        &self,
        request: PaimonAccountItemLocationRequest,
    ) -> Result<PaimonAccountPage, String> {
        let offset = match self.window(request.kind, request.parent.as_ref())? {
            RetainedWindow::Terminal(_) => 0,
            RetainedWindow::Items(belonging) => {
                let ordinal = belonging
                    .iter()
                    .position(|item| item.reference() == request.reference)
                    .ok_or_else(|| {
                        format!(
                            "That reference is not part of this Paimon Session's retained {} collection",
                            collection_word(request.kind)
                        )
                    })?;
                // The caller reads in windows of one length, so the window
                // holding an ordinal is the one that starts on its multiple.
                let (_, _, effective_limit) = page_bounds(belonging.len(), 0, request.limit);
                ordinal - ordinal % effective_limit
            }
        };
        self.page(PaimonAccountPageRequest {
            kind: request.kind,
            parent: request.parent,
            offset,
            limit: request.limit,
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

    pub(crate) fn artifact_family(&self, reference: &str) -> Result<PaimonArtifactFamily, String> {
        self.artifact_registry
            .get(reference)
            .map(|subject| subject.family)
            .ok_or_else(|| {
                "That Paimon Artifact Reference was not produced by this Session".to_owned()
            })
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
        if self.artifact_registry.len() > artifact_limit {
            let attempted = self.artifact_registry.len();
            let capacity = self.capacity(
                PaimonResourceAxis::ArtifactReferences,
                attempted,
                artifact_limit,
                ResourceUnit::Items,
            );
            self.drop_artifact_reference_layer(capacity);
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
            self.drop_artifact_reference_layer(capacity.clone());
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
        self.artifact_registry.shrink_to_fit();
        for subject in self.artifact_registry.values_mut() {
            subject.owner_references.shrink_to_fit();
        }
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
        u64::try_from(self.artifact_registry.len()).unwrap_or(u64::MAX)
    }

    pub(crate) fn remeasure_resource_vector(&self) -> Result<PaimonResourceVector, String> {
        Ok(PaimonResourceVector {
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
        })
    }

    pub(crate) fn remeasure_retained_breakdown(&self) -> Result<PaimonRetainedBreakdown, String> {
        self.measure_retained_breakdown()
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
                    PaimonAccountItem::ManifestEntry(item) => {
                        item.data_file_identity_reference = None;
                        item.membership = None;
                    }
                    PaimonAccountItem::DeletionVector(item) => {
                        if item.data_file_identity_reference.take().is_some()
                            && item.association == PaimonDeclarationAssociation::Exact
                        {
                            item.association = PaimonDeclarationAssociation::WeakNameOnly;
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
                    PaimonAccountItem::DataFileIdentity(item) => {
                        item.partition_reference = None;
                        item.bucket_coordinate_reference = None;
                    }
                    PaimonAccountItem::IndexEntry(item) => item.partition_reference = None,
                    _ => {}
                }
            }
        }
        self.remove_retained_references(self.layout_retained_references.clone());
        self.root.sections.layout = PaimonSectionSummary::not_retained(attempted, capacity);
        self.root.layout_populations = PaimonLayoutPopulations {
            partition_identities: None,
            bucket_coordinates: None,
        };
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

    fn drop_artifact_reference_layer(
        &mut self,
        capacity: CapacityLimit<PaimonCapacityPhase, PaimonResourceAxis>,
    ) {
        let changelog_attempted = self.page_len(PaimonAccountPageKind::ChangelogEntries);
        let index_attempted = self.page_len(PaimonAccountPageKind::IndexEntries);
        let deletion_vector_attempted = self.page_len(PaimonAccountPageKind::DeletionVectors);
        let changelog_affected = self
            .pages
            .get(&PageKey::root(PaimonAccountPageKind::ChangelogEntries))
            .is_some_and(|items| {
                items.iter().any(|item| {
                    matches!(
                        item,
                        PaimonAccountItem::ChangelogEntry(item)
                            if item.artifact_reference.is_some()
                    )
                })
            });
        let index_affected = self
            .pages
            .get(&PageKey::root(PaimonAccountPageKind::IndexEntries))
            .is_some_and(|items| {
                items.iter().any(|item| {
                    matches!(
                        item,
                        PaimonAccountItem::IndexEntry(item)
                            if item.artifact_reference.is_some()
                    )
                })
            });

        if changelog_affected {
            self.drop_changelog_projection(changelog_attempted, capacity.clone());
        }
        if index_affected {
            self.drop_index_projection(
                index_attempted,
                deletion_vector_attempted,
                capacity.clone(),
            );
        }
        for items in self.pages.values_mut() {
            for item in items {
                match item {
                    PaimonAccountItem::ChangelogEntry(item) => item.artifact_reference = None,
                    PaimonAccountItem::IndexEntry(item) => item.artifact_reference = None,
                    PaimonAccountItem::DeletionVector(item) => item.artifact_reference = None,
                    _ => {}
                }
            }
        }
        self.artifact_registry.clear();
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
            total.fixed::<(PageKey, Vec<PaimonAccountItem>)>(1)?;
            if let Some(parent) = &key.parent {
                total.string(parent)?;
            }
            if !self.page_terminal.contains_key(key) {
                for item in items {
                    measure_account_item(&mut total, item)?;
                }
            }
        }
        for (key, terminal) in &self.page_terminal {
            total.fixed::<(PageKey, PaimonPageTerminal)>(1)?;
            if let Some(parent) = &key.parent {
                total.string(parent)?;
            }
            if let Some(reason) = &terminal.reason {
                total.string(reason)?;
            }
        }
        for (reference, value) in &self.incremental_retained_values {
            measure_retained_value(&mut total, reference, value)?;
        }
        for (reference, subject) in &self.artifact_registry {
            total.fixed::<(String, PaimonArtifactSubject)>(1)?;
            total.string(reference)?;
            total.fixed::<String>(subject.owner_references.capacity())?;
            for owner in &subject.owner_references {
                total.string(owner)?;
            }
            total.string(&subject.file_name)?;
            total.bytes(subject.retained_path.as_os_str().len())?;
            let _ = subject.family;
        }
        measure_root_incremental(&mut total, &self.root)?;
        Ok(total.finish())
    }

    fn measure_retained_breakdown(&self) -> Result<PaimonRetainedBreakdown, String> {
        let mut required = RetainedCounter::default();
        required.fixed::<CurrentRevisionArena>(1)?;
        measure_root(&mut required, &self.root)?;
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

    pub(crate) fn retained_breakdown(&self) -> PaimonRetainedBreakdown {
        self.retained_breakdown
    }

    /// The exact selected Schema JSON already owned and measured by this
    /// immutable Current Revision arena. Query reconstruction borrows these
    /// bytes instead of retaining a second decoded `TableSchema` beside the
    /// arena.
    pub(crate) fn selected_schema_json(&self) -> Result<&[u8], String> {
        let descriptor = &self.root.target_revision.schema_value;
        if descriptor.kind != "schemaJson" {
            return Err(
                "The retained selected Paimon Schema has the wrong evidence kind".to_owned(),
            );
        }
        let value = self
            .required_retained_values
            .get(&descriptor.retained_value_reference)
            .ok_or_else(|| "The retained selected Paimon Schema JSON is missing".to_owned())?;
        if value.kind != descriptor.kind || value.bytes.len() != descriptor.total_bytes {
            return Err(
                "The retained selected Paimon Schema JSON disagrees with its retained descriptor"
                    .to_owned(),
            );
        }
        Ok(&value.bytes)
    }

    #[cfg(test)]
    pub(crate) fn replace_selected_schema_json_for_test(&mut self, bytes: Vec<u8>) {
        let descriptor = &mut self.root.target_revision.schema_value;
        let value = self
            .required_retained_values
            .get_mut(&descriptor.retained_value_reference)
            .expect("test Current Revision retains selected Schema JSON");
        descriptor.total_bytes = bytes.len();
        value.bytes = Arc::from(bytes);
    }

    #[cfg(test)]
    pub(crate) fn remove_selected_schema_json_for_test(&mut self) {
        let reference = self
            .root
            .target_revision
            .schema_value
            .retained_value_reference
            .clone();
        self.required_retained_values
            .remove(&reference)
            .expect("test Current Revision retains selected Schema JSON");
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
        PaimonAccountItem::DataFileIdentity(item) => {
            item.manifest_entry_references.shrink_to_fit();
            // The entry kinds are a three-bit set inside the item, so there is
            // no heap term here to give back.
            match item.statistics.as_mut() {
                PaimonStatisticsDisposition::Available { typed_fields, .. }
                | PaimonStatisticsDisposition::Unknown { typed_fields, .. } => {
                    typed_fields.shrink_to_fit();
                }
                _ => {}
            }
        }
        PaimonAccountItem::Partition(item) => {
            item.typed_values.values.shrink_to_fit();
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
    total.fixed::<String>(overview.primary_keys.capacity())?;
    for value in &overview.primary_keys {
        total.string(value)?;
    }
    total.fixed::<String>(overview.partition_keys.capacity())?;
    for value in &overview.partition_keys {
        total.string(value)?;
    }
    total.fixed::<super::PaimonField>(overview.fields.capacity())?;
    for field in &overview.fields {
        total.string(&field.name)?;
        total.string(&field.data_type)?;
        if let Some(value) = &field.description {
            total.string(value)?;
        }
    }
    total.fixed::<super::PaimonOption>(overview.options.capacity())?;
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
    total.fixed::<super::ContainmentRejection>(overview.containment.rejections.capacity())?;
    for rejection in &overview.containment.rejections {
        total.string(&rejection.origin)?;
        total.string(&rejection.rejected_path)?;
        total.string(&rejection.reason)?;
    }
    if let super::QueryAvailability::Disabled { reason } = &overview.query {
        total.string(reason)?;
    }
    total.fixed::<String>(overview.warnings.capacity())?;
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
    Ok(())
}

fn measure_root_incremental(
    total: &mut RetainedCounter,
    root: &PaimonCurrentRevisionRoot,
) -> Result<(), String> {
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
    total.fixed::<PhysicalArtifactCapability>(root.capabilities.capacity())?;
    total.fixed::<PaimonCausalLimit>(root.causal_limits.capacity())?;
    if let PaimonProviderInventoryOutcome::Unavailable { reason, .. } = &root.provider_inventory {
        total.string(reason)?;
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
        PaimonAccountItem::ManifestOccurrence(item) => {
            total.fixed::<PaimonManifestOccurrenceAccountItem>(1)?;
            total.string(&item.manifest_occurrence_reference)?;
            total.string(&item.manifest_artifact_reference)?;
            total.string(&item.declaring_manifest_list)?;
            total.string(&item.file_name)?;
            if let Some(value) = &item.declared_file_size {
                total.string(value)?;
            }
            if let Some(reference) = &item.retained_value_reference {
                total.string(reference)?;
            }
        }
        PaimonAccountItem::ManifestArtifact(item) => {
            total.fixed::<PaimonManifestArtifactAccountItem>(1)?;
            total.string(&item.manifest_artifact_reference)?;
            total.string(&item.file_name)?;
        }
        PaimonAccountItem::ManifestEntry(item) => {
            total.fixed::<PaimonManifestEntryAccountItem>(1)?;
            total.string(&item.manifest_entry_reference)?;
            total.string(&item.manifest_artifact_reference)?;
            if let Some(reference) = &item.data_file_identity_reference {
                total.string(reference)?;
            }
            total.string(&item.file_name)?;
            total.string(&item.retained_value_reference)?;
        }
        PaimonAccountItem::DataFileIdentity(item) => {
            total.fixed::<PaimonDataFileIdentityAccountItem>(1)?;
            total.string(&item.data_file_identity_reference)?;
            total.fixed::<String>(item.manifest_entry_references.capacity())?;
            // `manifest_entry_kinds` is a `Copy` set inside the item, already
            // counted by the fixed term above.
            for reference in &item.manifest_entry_references {
                total.string(reference)?;
            }
            if let Some(reference) = &item.partition_reference {
                total.string(reference)?;
            }
            if let Some(reference) = &item.bucket_coordinate_reference {
                total.string(reference)?;
            }
            if let Some(reference) = &item.file_reference {
                total.string(reference)?;
            }
            total.string(&item.file_name)?;
            if let Some(value) = &item.file_size {
                total.string(value)?;
            }
            if let Some(value) = &item.physical_records {
                total.string(value)?;
            }
            if let Some(value) = &item.delete_records {
                total.string(value)?;
            }
            if let Some(value) = &item.min_sequence_number {
                total.string(value)?;
            }
            if let Some(value) = &item.max_sequence_number {
                total.string(value)?;
            }
            if let Some(value) = &item.write_schema_id {
                total.string(value)?;
            }
            measure_statistics_dynamic(total, &item.statistics)?;
            measure_data_file_structure_availability(total, &item.structure_availability)?;
        }
        PaimonAccountItem::Partition(item) => {
            total.fixed::<PaimonPartitionAccountItem>(1)?;
            total.string(&item.partition_reference)?;
            total.string(&item.raw_binary_row.preview_hex)?;
            total.string(&item.raw_binary_row.retained_value_reference)?;
            total.fixed::<PaimonTypedPartitionValue>(item.typed_values.values.capacity())?;
            for value in &item.typed_values.values {
                total.string(&value.field_name)?;
                total.string(&value.field_type)?;
                total.string(&value.value)?;
            }
            if let Some(reason) = &item.typed_values.reason {
                total.string(reason)?;
            }
            total.string(&item.physical_bytes)?;
            total.string(&item.physical_records)?;
        }
        PaimonAccountItem::BucketCoordinate(item) => {
            total.fixed::<PaimonBucketCoordinateAccountItem>(1)?;
            total.string(&item.bucket_coordinate_reference)?;
            total.string(&item.partition_reference)?;
            total.string(&item.physical_bytes)?;
            total.string(&item.physical_records)?;
            total.string(&item.delete_records)?;
        }
        PaimonAccountItem::ChangelogEntry(item) => {
            total.fixed::<PaimonChangelogEntryAccountItem>(1)?;
            total.string(&item.manifest_entry_reference)?;
            total.string(&item.manifest_artifact_reference)?;
            if let Some(reference) = &item.artifact_reference {
                total.string(reference)?;
            }
            total.string(&item.file_name)?;
            total.string(&item.physical_records)?;
        }
        PaimonAccountItem::IndexEntry(item) => {
            total.fixed::<PaimonIndexEntryAccountItem>(1)?;
            total.string(&item.index_entry_reference)?;
            total.string(&item.index_manifest_artifact_reference)?;
            if let Some(reference) = &item.artifact_reference {
                total.string(reference)?;
            }
            total.string(&item.index_manifest_file_name)?;
            if let Some(reference) = &item.partition_reference {
                total.string(reference)?;
            }
            total.string(&item.index_type)?;
            total.string(&item.file_name)?;
            total.string(&item.file_size)?;
            total.string(&item.row_count)?;
            total.string(&item.retained_value_reference)?;
            if let Some(metadata) = &item.global_index_metadata {
                total.fixed::<PaimonGlobalIndexMetadata>(1)?;
                total.string(&metadata.row_range_start)?;
                total.string(&metadata.row_range_end)?;
                total.fixed::<i32>(metadata.extra_field_ids.capacity())?;
            }
        }
        PaimonAccountItem::DeletionVector(item) => {
            total.fixed::<PaimonDeletionVectorAccountItem>(1)?;
            total.string(&item.deletion_vector_declaration_reference)?;
            total.string(&item.index_entry_reference)?;
            if let Some(reference) = &item.artifact_reference {
                total.string(reference)?;
            }
            total.string(&item.declared_data_file_name)?;
            total.string(&item.offset)?;
            total.string(&item.length)?;
            if let Some(value) = &item.cardinality {
                total.string(value)?;
            }
            if let Some(reference) = &item.data_file_identity_reference {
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
    total.fixed::<PaimonStatisticsDisposition>(1)?;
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
            total.fixed::<PaimonTypedStatistic>(typed_fields.capacity())?;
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
        PaimonStatisticsDisposition::Conflict { .. } => Ok(()),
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

fn measure_data_file_structure_availability(
    total: &mut RetainedCounter,
    availability: &PaimonDataFileStructureAvailability,
) -> Result<(), String> {
    match availability {
        PaimonDataFileStructureAvailability::Available { file_reference } => {
            total.string(file_reference)
        }
        PaimonDataFileStructureAvailability::Unavailable {
            file_reference,
            reason,
        } => {
            total.string(file_reference)?;
            total.string(reason)
        }
        PaimonDataFileStructureAvailability::NotImplemented { reason }
        | PaimonDataFileStructureAvailability::NotApplicable { reason }
        | PaimonDataFileStructureAvailability::Rejected { reason } => total.string(reason),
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

fn retained_artifact_path(
    walk: &ValidatedWalk,
    occurrence_path: Option<&PathBuf>,
    file_name: &str,
) -> Option<PathBuf> {
    let witnessed = |path: &PathBuf| {
        walk.witnesses.contains_key(path)
            || walk.child_witnesses.contains_key(path)
            || walk.provider_witnesses.contains_key(path)
    };
    let mut candidates = BTreeSet::new();
    if let Some(path) = occurrence_path.filter(|path| witnessed(path)) {
        candidates.insert(path.clone());
    }
    for path in walk
        .provider_witnesses
        .keys()
        .chain(walk.child_witnesses.keys())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name == file_name)
        })
    {
        candidates.insert(path.clone());
    }
    (candidates.len() == 1)
        .then(|| candidates.into_iter().next())
        .flatten()
}

fn changelog_family(format: DataFileFormat) -> PaimonArtifactFamily {
    match format {
        DataFileFormat::Parquet => PaimonArtifactFamily::ParquetChangelog,
        DataFileFormat::Orc => PaimonArtifactFamily::OrcChangelog,
        DataFileFormat::Avro => PaimonArtifactFamily::AvroChangelog,
        DataFileFormat::Unknown => PaimonArtifactFamily::UnclassifiedExtraFile,
    }
}

fn index_family(index_type: &str) -> PaimonArtifactFamily {
    match index_type.to_ascii_uppercase().as_str() {
        "HASH" => PaimonArtifactFamily::DynamicHash,
        "DELETION_VECTOR" => PaimonArtifactFamily::DeletionVector,
        _ => PaimonArtifactFamily::FileIndexFamilyPayload,
    }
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

pub(super) fn provider_inventory_outcome(walk: &ValidatedWalk) -> PaimonProviderInventoryOutcome {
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
    occurrences: &OccurrenceLookup<'_>,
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
            let occurrence = occurrences.get(*manifest, *entry);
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
            PaimonAccountItem::Partition(Box::new(PaimonPartitionAccountItem {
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
            }))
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
            PaimonAccountItem::BucketCoordinate(Box::new(PaimonBucketCoordinateAccountItem {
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
            }))
        })
        .collect()
}

struct DataIdentityProjectionContext<'a> {
    walk: &'a ValidatedWalk,
    schema: &'a TableSchema,
    locations: &'a IdentityLocations,
    identity_references: &'a BTreeMap<FileIdentity, String>,
    membership: &'a BTreeMap<FileIdentity, PaimonMembershipOutcome>,
    partition_references: &'a BTreeMap<Vec<u8>, String>,
    bucket_references: &'a BTreeMap<BucketKey, String>,
    entry_references: &'a BTreeMap<(usize, usize), String>,
    occurrence_lookup: &'a OccurrenceLookup<'a>,
}

fn data_file_identity_items(context: &DataIdentityProjectionContext<'_>) -> Vec<PaimonAccountItem> {
    let DataIdentityProjectionContext {
        walk,
        schema,
        locations,
        identity_references,
        membership,
        partition_references,
        bucket_references,
        entry_references,
        occurrence_lookup,
    } = context;
    locations
        .iter()
        .filter_map(|(identity, positions)| {
            let (manifest_index, entry_index) = positions.first().copied()?;
            let occurrence = occurrence_lookup.get(manifest_index, entry_index)?;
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
                PaimonMembershipOutcome::Active => projected.drill_in.clone().into(),
                PaimonMembershipOutcome::Inactive => {
                    PaimonDataFileStructureAvailability::NotApplicable {
                        reason: "Inactive identities do not receive child read authority."
                            .to_owned(),
                    }
                },
                PaimonMembershipOutcome::Conflict => {
                    PaimonDataFileStructureAvailability::Rejected {
                        reason: "This identity has conflicting retained metadata and owns no child authority."
                            .to_owned(),
                    }
                },
            };
            let metadata_available = membership_outcome != PaimonMembershipOutcome::Conflict;
            Some(PaimonAccountItem::DataFileIdentity(Box::new(
                PaimonDataFileIdentityAccountItem {
                data_file_identity_reference: identity_references[identity].clone(),
                manifest_entry_references: positions
                    .iter()
                    .filter_map(|position| entry_references.get(position).cloned())
                    .collect(),
                // Every position here came out of the same walk the lookup was
                // built from, and that build rejects a duplicate position, so a
                // miss is unreachable; `Unknown` is the typed fallback that
                // would mark the inconsistency rather than read it as an add.
                manifest_entry_kinds: positions
                    .iter()
                    .map(|(manifest, entry)| {
                        occurrence_lookup
                            .get(*manifest, *entry)
                            .map_or(PaimonManifestEntryKind::Unknown, |item| {
                                PaimonManifestEntryKind::of(item.kind)
                            })
                    })
                    .collect(),
                membership: membership_outcome,
                metadata_status: if metadata_available {
                    PaimonIdentityMetadataStatus::Available
                } else {
                    PaimonIdentityMetadataStatus::Conflict
                },
                partition_reference: Some(partition_references[&identity.partition].clone()),
                bucket_coordinate_reference: bucket_reference,
                file_reference,
                file_name: identity.file_name.clone(),
                file_format: occurrence.format.label(),
                level: identity.level,
                file_size: metadata_available.then(|| native.file_size.to_string()),
                physical_records: metadata_available.then(|| native.row_count.to_string()),
                delete_records: metadata_available
                    .then(|| native.delete_row_count.map(|value| value.to_string()))
                    .flatten(),
                min_sequence_number: metadata_available
                    .then(|| native.min_sequence_number.to_string()),
                max_sequence_number: metadata_available
                    .then(|| native.max_sequence_number.to_string()),
                write_schema_id: metadata_available.then(|| native.schema_id.to_string()),
                statistics: Box::new(if metadata_available {
                    statistics_disposition(native, projected, schema)
                } else {
                    PaimonStatisticsDisposition::Conflict {
                        reason: PaimonStatisticsReason::ConflictingIdentityMetadata,
                        provenance: PaimonEvidenceProvenance::decoder_native(),
                    }
                }),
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
                },
            )))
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

struct IndexProjectionContext<'a> {
    walk: &'a ValidatedWalk,
    partition_references: &'a BTreeMap<Vec<u8>, String>,
    identity_references: &'a BTreeMap<FileIdentity, String>,
    arena: &'a str,
    retained_values: &'a mut BTreeMap<String, RetainedValue>,
    retained_value_ordinal: &'a mut usize,
    artifact_reference_count: &'a mut usize,
    index_retained_references: &'a mut BTreeSet<String>,
    artifact_registry: &'a mut BTreeMap<String, PaimonArtifactSubject>,
    artifact_subject_references: &'a mut BTreeMap<(PaimonArtifactFamily, PathBuf), String>,
}

fn index_and_dv_items(context: &mut IndexProjectionContext<'_>) -> IndexAndDeletionItems {
    let IndexProjectionContext {
        walk,
        partition_references,
        identity_references,
        arena,
        retained_values,
        retained_value_ordinal,
        artifact_reference_count,
        index_retained_references,
        artifact_registry,
        artifact_subject_references,
    } = context;
    let Some(index_manifest) = &walk.index_manifest else {
        return (Vec::new(), Vec::new());
    };
    let artifact_reference = format!("paimon-index-manifest-artifact-{arena}-0");
    let mut indexes = Vec::with_capacity(index_manifest.entries.len());
    let mut declarations = Vec::new();
    for (source_ordinal, entry) in index_manifest.entries.iter().enumerate() {
        let index_reference = format!("paimon-index-entry-{arena}-{source_ordinal:x}");
        let physical_artifact_reference =
            retained_artifact_path(walk, None, &entry.index_file.file_name)
                .filter(|_| super::plain_name(&entry.index_file.file_name))
                .map(|retained_path| {
                    let family = index_family(&entry.index_file.index_type);
                    let subject_key = (family, retained_path.clone());
                    if let Some(reference) = artifact_subject_references.get(&subject_key) {
                        let reference = reference.clone();
                        let subject = artifact_registry
                            .get_mut(&reference)
                            .expect("the shared artifact reference came from this registry");
                        if !subject.owner_references.contains(&index_reference) {
                            subject.owner_references.push(index_reference.clone());
                        }
                        return reference;
                    }
                    let reference =
                        format!("paimon-artifact-{arena}-{:x}", **artifact_reference_count);
                    **artifact_reference_count = (**artifact_reference_count).saturating_add(1);
                    artifact_subject_references.insert(subject_key, reference.clone());
                    artifact_registry.insert(
                        reference.clone(),
                        PaimonArtifactSubject {
                            family,
                            owner_references: vec![index_reference.clone()],
                            file_name: entry.index_file.file_name.clone(),
                            retained_path,
                        },
                    );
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
            FileKind::Add => PaimonManifestEntryKind::Add,
            FileKind::Delete => PaimonManifestEntryKind::Delete,
        };
        indexes.push(PaimonAccountItem::IndexEntry(Box::new(
            PaimonIndexEntryAccountItem {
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
                declaration_count: entry
                    .index_file
                    .deletion_vectors_ranges
                    .as_ref()
                    .map_or(0, |ranges| ranges.len()),
                global_index_metadata: entry.index_file.global_index_meta.as_ref().map(
                    |metadata| PaimonGlobalIndexMetadata {
                        row_range_start: metadata.row_range_start.to_string(),
                        row_range_end: metadata.row_range_end.to_string(),
                        index_field_id: metadata.index_field_id,
                        extra_field_ids: metadata.extra_field_ids.clone().unwrap_or_default(),
                        index_meta_bytes: metadata.index_meta.as_ref().map(Vec::len),
                        source_meta_bytes: metadata.source_meta.as_ref().map(Vec::len),
                    },
                ),
                retained_value_reference: retained_reference,
                provenance: PaimonEvidenceProvenance::decoder_native(),
            },
        )));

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
                let declaration =
                    PaimonAccountItem::DeletionVector(Box::new(PaimonDeletionVectorAccountItem {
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
                    }));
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
            (Self::ManifestArtifact(expected), PaimonAccountItem::ManifestArtifact(item)) => {
                item.manifest_artifact_reference == *expected
            }
            (Self::Partition(expected), PaimonAccountItem::Partition(item)) => {
                item.partition_reference == *expected
            }
            (Self::Bucket(expected), PaimonAccountItem::BucketCoordinate(item)) => {
                item.bucket_coordinate_reference == *expected
            }
            (Self::Index(expected), PaimonAccountItem::IndexEntry(item)) => {
                item.index_entry_reference == *expected
            }
            _ => false,
        }
    }
}

/// What one retained collection answers a windowed request with: either the
/// ordered items the window is cut from, or the one terminal reading that
/// stands for the whole collection at every offset.
enum RetainedWindow<'a> {
    Terminal(&'a PaimonPageTerminal),
    Items(Vec<&'a PaimonAccountItem>),
}

/// The collection word an error names, so a rejected reference says which
/// collection refused it.
///
/// Deliberately not the caller's reference: an error that crosses the command
/// boundary and can reach a reader should not echo an unbounded string the
/// caller chose, and the caller already knows what it asked for.
const fn collection_word(kind: PaimonAccountPageKind) -> &'static str {
    match kind {
        PaimonAccountPageKind::ManifestOccurrences => "Manifest occurrence",
        PaimonAccountPageKind::ManifestArtifacts => "Manifest artifact",
        PaimonAccountPageKind::ManifestEntries => "Manifest entry",
        PaimonAccountPageKind::DataFileIdentities => "data file identity",
        PaimonAccountPageKind::Partitions => "partition",
        PaimonAccountPageKind::BucketCoordinates => "bucket coordinate",
        PaimonAccountPageKind::ChangelogEntries => "changelog entry",
        PaimonAccountPageKind::IndexEntries => "index entry",
        PaimonAccountPageKind::DeletionVectors => "deletion vector",
    }
}

/// One collection's items that belong to this parent, in the order the page
/// publishes them, before any offset or limit is applied.
///
/// The retained list is never reordered: the order is a property of the window,
/// so two different parents read the same retained evidence in the order each
/// of them is read in.
fn window_items<'a>(
    items: &'a [PaimonAccountItem],
    kind: PaimonAccountPageKind,
    parent: Option<&PaimonAccountPageParent>,
) -> Vec<&'a PaimonAccountItem> {
    let mut belonging: Vec<&PaimonAccountItem> = items
        .iter()
        .filter(|item| item_belongs_to_parent(item, parent))
        .collect();
    if walks_the_lsm(kind, parent) {
        // Stable, so files at one level keep the retained order they were
        // walked in.
        belonging.sort_by_key(|item| match item {
            PaimonAccountItem::DataFileIdentity(item) => item.level,
            _ => i32::MAX,
        });
    }
    belonging
}

/// Whether this page is one bucket's own file window, which walks the LSM.
///
/// Only there: the unparented data-file collection is the revision's whole
/// inventory and keeps the retained order, and no other collection has a level
/// to walk. See [`PaimonAccountPage`] for what the order means to a reader.
fn walks_the_lsm(kind: PaimonAccountPageKind, parent: Option<&PaimonAccountPageParent>) -> bool {
    matches!(
        (kind, parent),
        (
            PaimonAccountPageKind::DataFileIdentities,
            Some(PaimonAccountPageParent::BucketCoordinate { .. }),
        )
    )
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
            PaimonAccountItem::ManifestEntry(item),
        ) => item.manifest_artifact_reference == *manifest_artifact_reference,
        (
            Some(PaimonAccountPageParent::Partition {
                partition_reference,
            }),
            PaimonAccountItem::BucketCoordinate(item),
        ) => item.partition_reference == *partition_reference,
        (
            Some(PaimonAccountPageParent::BucketCoordinate {
                bucket_coordinate_reference,
            }),
            PaimonAccountItem::DataFileIdentity(item),
        ) => item.bucket_coordinate_reference.as_ref() == Some(bucket_coordinate_reference),
        (
            Some(PaimonAccountPageParent::IndexEntry {
                index_entry_reference,
            }),
            PaimonAccountItem::DeletionVector(item),
        ) => item.index_entry_reference == *index_entry_reference,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn occurrence_projection_probe_count_stays_linear_at_scale() {
        const OCCURRENCES: usize = 20_000;
        let walk = ValidatedWalk {
            occurrences: (0..OCCURRENCES)
                .map(|entry| ManifestOccurrence {
                    manifest: entry / 100,
                    entry: entry % 100,
                    kind: "add",
                    role: ManifestRole::Base,
                    identity: None,
                    path: None,
                    file_name: format!("data-{entry}.parquet"),
                    format: DataFileFormat::Parquet,
                    declared_bytes: 1,
                })
                .collect(),
            ..ValidatedWalk::default()
        };

        let lookup = OccurrenceLookup::of(&walk).expect("positions are unique");
        for occurrence in &walk.occurrences {
            assert!(lookup.get(occurrence.manifest, occurrence.entry).is_some());
            assert!(lookup.get(occurrence.manifest, occurrence.entry).is_some());
        }
        assert_eq!(lookup.by_position.len(), OCCURRENCES);
        assert_eq!(lookup.probe_count(), OCCURRENCES * 2);
    }

    /// One retained identity, with only the fields this ordering reads spelled
    /// out and the rest at their terminal readings.
    fn identity(reference: &str, bucket: &str, level: i32) -> PaimonAccountItem {
        PaimonAccountItem::DataFileIdentity(Box::new(PaimonDataFileIdentityAccountItem {
            data_file_identity_reference: reference.to_owned(),
            manifest_entry_references: vec![format!("{reference}-entry")],
            manifest_entry_kinds: [PaimonManifestEntryKind::Add].into_iter().collect(),
            membership: PaimonMembershipOutcome::Active,
            metadata_status: PaimonIdentityMetadataStatus::Available,
            partition_reference: None,
            bucket_coordinate_reference: Some(bucket.to_owned()),
            file_reference: None,
            file_name: format!("{reference}.parquet"),
            file_format: "parquet",
            level,
            file_size: None,
            physical_records: None,
            delete_records: None,
            min_sequence_number: None,
            max_sequence_number: None,
            write_schema_id: None,
            statistics: Box::new(PaimonStatisticsDisposition::Conflict {
                reason: PaimonStatisticsReason::ConflictingIdentityMetadata,
                provenance: PaimonEvidenceProvenance::decoder_native(),
            }),
            provider_readability: PaimonProviderReadability::NotApplicable,
            structure_availability: PaimonDataFileStructureAvailability::NotApplicable {
                reason: "synthetic".to_owned(),
            },
            provenance: PaimonEvidenceProvenance::account_derived(),
            membership_provenance: PaimonEvidenceProvenance::account_derived(),
            file_metadata_provenance: PaimonEvidenceProvenance::decoder_native(),
            provider_readability_provenance: PaimonEvidenceProvenance::provider_derived(),
            structure_provenance: PaimonEvidenceProvenance::account_derived(),
        }))
    }

    /// The ordering rule itself, proven on a retained order that is not already
    /// the LSM's: only the bucket's own window walks the levels, ties keep the
    /// retained order, and the collection the window was cut from is untouched.
    #[test]
    fn only_a_bucket_window_reorders_a_retained_collection() {
        let retained = vec![
            identity("second-at-two", "bucket-a", 2),
            identity("first-at-zero", "bucket-a", 0),
            identity("elsewhere", "bucket-b", 0),
            identity("second-at-zero", "bucket-a", 0),
            identity("first-at-one", "bucket-a", 1),
        ];
        let references = |items: &[&PaimonAccountItem]| -> Vec<String> {
            items
                .iter()
                .map(|item| match item {
                    PaimonAccountItem::DataFileIdentity(item) => {
                        item.data_file_identity_reference.clone()
                    }
                    other => panic!("only identities here: {other:?}"),
                })
                .collect()
        };
        let bucket = PaimonAccountPageParent::BucketCoordinate {
            bucket_coordinate_reference: "bucket-a".to_owned(),
        };

        assert_eq!(
            references(&window_items(
                &retained,
                PaimonAccountPageKind::DataFileIdentities,
                Some(&bucket),
            )),
            vec![
                "first-at-zero".to_owned(),
                "second-at-zero".to_owned(),
                "first-at-one".to_owned(),
                "second-at-two".to_owned(),
            ],
            "a bucket's window walks its levels, ties in the retained order"
        );

        // The revision's whole inventory is not one bucket's window.
        assert_eq!(
            references(&window_items(
                &retained,
                PaimonAccountPageKind::DataFileIdentities,
                None,
            )),
            vec![
                "second-at-two".to_owned(),
                "first-at-zero".to_owned(),
                "elsewhere".to_owned(),
                "second-at-zero".to_owned(),
                "first-at-one".to_owned(),
            ]
        );
        assert!(walks_the_lsm(
            PaimonAccountPageKind::DataFileIdentities,
            Some(&bucket)
        ));
        assert!(!walks_the_lsm(
            PaimonAccountPageKind::DataFileIdentities,
            None
        ));
        assert!(!walks_the_lsm(
            PaimonAccountPageKind::BucketCoordinates,
            Some(&PaimonAccountPageParent::Partition {
                partition_reference: "partition-a".to_owned(),
            })
        ));
    }

    /// A bucket's file window walks the LSM: every window of every bucket of
    /// the two partitioned fixtures is level-monotonic across its whole range,
    /// holds exactly the files the unordered filter holds, and states the same
    /// total as before the ordering (ADR-0128).
    #[tokio::test]
    async fn a_bucket_file_window_walks_its_levels_and_changes_no_other_page() {
        for table in ["partitioned_buckets", "showcase_pk_dv"] {
            let session = crate::open_paimon_table(
                std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../../test-data/paimon")
                    .join(table),
                1,
            )
            .await
            .expect("the tracked fixture should open");

            let levels = |page: &PaimonAccountPage| -> Vec<i32> {
                page.items
                    .iter()
                    .map(|item| match item {
                        PaimonAccountItem::DataFileIdentity(item) => item.level,
                        other => panic!("a file window holds only identities: {other:?}"),
                    })
                    .collect()
            };
            let names = |page: &PaimonAccountPage| -> BTreeSet<String> {
                page.items
                    .iter()
                    .map(|item| match item {
                        PaimonAccountItem::DataFileIdentity(item) => {
                            item.data_file_identity_reference.clone()
                        }
                        other => panic!("a file window holds only identities: {other:?}"),
                    })
                    .collect()
            };

            let whole = session
                .current_account_page(PaimonAccountPageRequest {
                    kind: PaimonAccountPageKind::DataFileIdentities,
                    parent: None,
                    offset: 0,
                    limit: 500,
                })
                .expect("the whole inventory slices");
            let coordinates = session
                .current_account_page(PaimonAccountPageRequest {
                    kind: PaimonAccountPageKind::BucketCoordinates,
                    parent: None,
                    offset: 0,
                    limit: 500,
                })
                .expect("the layout slices");
            assert!(!coordinates.items.is_empty(), "{table} retains a bucket");

            for coordinate in &coordinates.items {
                let PaimonAccountItem::BucketCoordinate(coordinate) = coordinate else {
                    panic!("the layout page holds only bucket coordinates");
                };
                let parent = PaimonAccountPageParent::BucketCoordinate {
                    bucket_coordinate_reference: coordinate.bucket_coordinate_reference.clone(),
                };
                let window = |offset: usize, limit: usize| {
                    session
                        .current_account_page(PaimonAccountPageRequest {
                            kind: PaimonAccountPageKind::DataFileIdentities,
                            parent: Some(parent.clone()),
                            offset,
                            limit,
                        })
                        .expect("a bucket's file window slices")
                };

                // The window's set is the unordered filter's set, and its total
                // is that filter's length — ordering moves files inside the
                // window and never in or out of it.
                let expected: BTreeSet<String> = whole
                    .items
                    .iter()
                    .filter(|item| item_belongs_to_parent(item, Some(&parent)))
                    .map(|item| match item {
                        PaimonAccountItem::DataFileIdentity(item) => {
                            item.data_file_identity_reference.clone()
                        }
                        other => panic!("the inventory holds only identities: {other:?}"),
                    })
                    .collect();
                let complete = window(0, 500);
                assert_eq!(complete.total, expected.len());
                assert_eq!(names(&complete), expected);

                // Level-monotonic across the whole range, one file at a time:
                // a level's files never scatter across two windows with another
                // level's files between them.
                let mut walked = Vec::new();
                for offset in 0..complete.total {
                    let one = window(offset, 1);
                    assert_eq!(one.total, complete.total, "paging never changes the total");
                    walked.extend(levels(&one));
                }
                assert_eq!(walked, levels(&complete));
                assert!(
                    walked.windows(2).all(|pair| pair[0] <= pair[1]),
                    "{table} bucket {} walks its levels out of order: {walked:?}",
                    coordinate.bucket_coordinate_reference
                );
            }

            // The revision's own inventory is not this bucket's window, so it
            // keeps the retained order it always published.
            let again = session
                .current_account_page(PaimonAccountPageRequest {
                    kind: PaimonAccountPageKind::DataFileIdentities,
                    parent: None,
                    offset: 0,
                    limit: 500,
                })
                .expect("the whole inventory slices again");
            assert_eq!(names(&again), names(&whole));
            assert_eq!(levels(&again), levels(&whole));
        }
    }

    /// Locating a reference answers with the page the page command answers
    /// with (Phase 13).
    ///
    /// The ordinal is walked here rather than asked for, so the test proves the
    /// alignment arithmetic and the per-variant reference accessor rather than
    /// restating the implementation: for every item of every collection, at
    /// three window lengths, the located page equals `current_account_page` at
    /// `offset − offset mod limit` by serde value, and the aligned offset is
    /// where the located page says it is. A bucket-parented file window is
    /// included, because it is the one window whose order is not the retained
    /// order, and a foreign reference is refused rather than answered with an
    /// empty window.
    #[tokio::test]
    async fn locating_a_reference_answers_with_the_page_command_s_own_window() {
        for table in ["partitioned_buckets", "showcase_pk_dv", "pk_dv"] {
            let session = crate::open_paimon_table(
                std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../../test-data/paimon")
                    .join(table),
                1,
            )
            .await
            .expect("the tracked fixture should open");

            let page = |kind, parent: Option<&PaimonAccountPageParent>, offset, limit| {
                session
                    .current_account_page(PaimonAccountPageRequest {
                        kind,
                        parent: parent.cloned(),
                        offset,
                        limit,
                    })
                    .expect("a retained collection slices")
            };
            let locate =
                |kind, parent: Option<&PaimonAccountPageParent>, reference: &str, limit| {
                    session.locate_current_account_item(PaimonAccountItemLocationRequest {
                        kind,
                        parent: parent.cloned(),
                        reference: reference.to_owned(),
                        limit,
                    })
                };
            let value =
                |page: &PaimonAccountPage| serde_json::to_value(page).expect("a page serializes");

            // Every bucket coordinate the fixture retains becomes a parent, so
            // the LSM-ordered window is covered wherever one exists.
            let mut collections: Vec<(PaimonAccountPageKind, Option<PaimonAccountPageParent>)> = vec![
                (PaimonAccountPageKind::ManifestOccurrences, None),
                (PaimonAccountPageKind::IndexEntries, None),
                (PaimonAccountPageKind::DataFileIdentities, None),
            ];
            for coordinate in &page(PaimonAccountPageKind::BucketCoordinates, None, 0, 500).items {
                collections.push((
                    PaimonAccountPageKind::DataFileIdentities,
                    Some(PaimonAccountPageParent::BucketCoordinate {
                        bucket_coordinate_reference: coordinate.reference().to_owned(),
                    }),
                ));
            }
            assert!(
                collections.len() > 3,
                "{table} should retain at least one bucket coordinate"
            );

            let mut located_any = false;
            for (kind, parent) in &collections {
                let parent = parent.as_ref();
                let complete = page(*kind, parent, 0, 500);
                for (ordinal, item) in complete.items.iter().enumerate() {
                    for limit in [1, 2, 500] {
                        let aligned = ordinal - ordinal % limit;
                        let expected = page(*kind, parent, aligned, limit);
                        let found = locate(*kind, parent, item.reference(), limit)
                            .expect("a retained reference locates");
                        assert_eq!(
                            found.offset, aligned,
                            "{table} {kind:?} located {ordinal} at the wrong window"
                        );
                        assert_eq!(
                            value(&found),
                            value(&expected),
                            "{table} {kind:?} located page differs from the page command's"
                        );
                        assert!(
                            found
                                .items
                                .iter()
                                .any(|held| held.reference() == item.reference()),
                            "{table} {kind:?} located a window without its own target"
                        );
                        located_any = true;
                    }
                }

                // A reference of the right shape that this collection does not
                // hold is a contextual refusal, not an empty window.
                let foreign = locate(*kind, parent, "paimon-forged-reference-0", 100)
                    .expect_err("a foreign reference is refused");
                assert!(
                    foreign.contains("not part of this Paimon Session's retained"),
                    "{table} {kind:?} refused a foreign reference with: {foreign}"
                );

                // The page rule's own clamping, not a second one: a zero limit
                // reads the default window and an unbounded one the maximum.
                if let Some(item) = complete.items.first() {
                    for (requested, effective) in [(0_usize, 100_usize), (usize::MAX, 500)] {
                        let clamped = locate(*kind, parent, item.reference(), requested)
                            .expect("the first item locates at any limit");
                        assert_eq!(clamped.limit, effective);
                        assert_eq!(
                            value(&clamped),
                            value(&page(*kind, parent, 0, requested)),
                            "{table} {kind:?} clamped a limit differently from the page command"
                        );
                    }
                }
            }
            assert!(located_any, "{table} retains nothing to locate");

            // Only the item's own reference addresses it: a parent reference or
            // a retained-value reference carried by the same item is not it.
            let occurrences = page(PaimonAccountPageKind::ManifestOccurrences, None, 0, 500);
            let PaimonAccountItem::ManifestOccurrence(occurrence) =
                occurrences.items.first().expect("a retained occurrence")
            else {
                panic!("the occurrence page holds only occurrences");
            };
            assert!(
                locate(
                    PaimonAccountPageKind::ManifestOccurrences,
                    None,
                    &occurrence.manifest_artifact_reference,
                    100,
                )
                .is_err(),
                "{table} located an occurrence by the artifact it hangs from"
            );
        }
    }

    /// The typed set publishes exactly the list the frontend decoder accepts:
    /// distinct, at most three, in one fixed order, and never empty for an
    /// identity that was read from at least one entry.
    #[test]
    fn retained_entry_kinds_serialize_as_the_ordered_distinct_wire_list() {
        let list = |kinds: PaimonManifestEntryKinds| {
            serde_json::to_value(kinds).expect("a kind set serializes")
        };

        assert_eq!(
            list([PaimonManifestEntryKind::Add].into_iter().collect()),
            serde_json::json!(["add"])
        );
        // A repeated kind is one kind, and the order is the contract's rather
        // than the order the entries happened to be walked in.
        assert_eq!(
            list(
                [
                    PaimonManifestEntryKind::Unknown,
                    PaimonManifestEntryKind::Delete,
                    PaimonManifestEntryKind::Add,
                    PaimonManifestEntryKind::Delete,
                ]
                .into_iter()
                .collect()
            ),
            serde_json::json!(["add", "delete", "unknown"])
        );
        assert_eq!(
            PaimonManifestEntryKinds::from_iter([
                PaimonManifestEntryKind::Delete,
                PaimonManifestEntryKind::Delete,
            ])
            .iter()
            .count(),
            1,
            "a set counts kinds, never the entries that declared them"
        );
        assert_eq!(
            list(PaimonManifestEntryKinds::default()),
            serde_json::json!([]),
            "an empty set is only reachable where no entry was read at all"
        );

        // The walk's own word is the one vocabulary this type reads, and
        // anything it could not name stays named as unreadable.
        assert_eq!(
            PaimonManifestEntryKind::of("add"),
            PaimonManifestEntryKind::Add
        );
        assert_eq!(
            PaimonManifestEntryKind::of("delete"),
            PaimonManifestEntryKind::Delete
        );
        assert_eq!(
            PaimonManifestEntryKind::of("compact"),
            PaimonManifestEntryKind::Unknown
        );
        assert_eq!(
            serde_json::to_value(PaimonManifestEntryKind::Unknown).expect("a kind serializes"),
            serde_json::json!("unknown")
        );
    }

    #[test]
    fn account_page_slots_box_the_largest_identity_payload() {
        assert_eq!(
            std::mem::size_of::<Box<PaimonDataFileIdentityAccountItem>>(),
            std::mem::size_of::<usize>()
        );
        assert!(
            std::mem::size_of::<PaimonDataFileIdentityAccountItem>()
                > std::mem::size_of::<Box<PaimonDataFileIdentityAccountItem>>()
        );
        assert!(
            std::mem::size_of::<PaimonAccountItem>() <= 256,
            "one contiguous account-page slot unexpectedly grew to {} bytes",
            std::mem::size_of::<PaimonAccountItem>()
        );
    }

    #[test]
    fn data_file_structure_terminal_never_projects_a_source_path() {
        let availability = PaimonDataFileStructureAvailability::from(DrillIn::Unavailable {
            file_reference: "paimon-file-arena-0".to_owned(),
            reason: "Active child /Users/example/private/data.parquet changed".to_owned(),
        });
        let PaimonDataFileStructureAvailability::Unavailable { reason, .. } = availability else {
            panic!("unavailable drill-in should remain unavailable");
        };
        assert_eq!(reason, DATA_FILE_STRUCTURE_UNAVAILABLE_REASON);
        assert!(!reason.contains("/Users/"));
    }
}
