//! The Quick Look Account for one retained Paimon subject (ADR-0087).
//!
//! A picture is a *projection*, never a read: everything below comes from the
//! Current Revision arena this Session already retained at Open — its
//! partitions, its bucket coordinates, its data-file identities, its
//! deletion-vector ledger and its manifest lineage — so the module performs no
//! stat, no open and no read, and answers just as well after the table has been
//! committed to underneath it.
//!
//! Three subjects cross something. The table itself crosses **partitions ×
//! bucket ids**, and a cell is one Bucket Coordinate: both axes are layers
//! Paimon actually wrote. A partition crosses **its bucket coordinates × the
//! LSM levels its files were written at**, and a bucket is the same picture with
//! one row, because a bucket's children *are* leaves (ADR-0087). The level axis
//! is this account's own reading of the files rather than a layer of the format,
//! which is what `columnsNative: false` says and what the notes repeat.
//!
//! Every head weighs the cells it stands for and never the item's own declared
//! aggregate. A Bucket Coordinate publishes its own byte and record totals, and
//! those are facts of the bucket's page: a row margin that printed them beside a
//! column margin summed from files would be two totals of two different things
//! drawn as one grid, and the two would disagree the moment one file was left
//! out of the picture.

use std::collections::{BTreeMap, BTreeSet};

use prisena_model::CommandResult;
use prisena_model::PaimonResourceAxis;
use prisena_model::quick_look::{
    AxisHead, NoteBook, Projection, QUICK_LOOK_MAX_LABEL_BYTES, QUICK_LOOK_MAX_LEAD_BYTES,
    QUICK_LOOK_MAX_RIBBON_HEADS, QuickLookAccount, QuickLookAxisKind, QuickLookFlag,
    QuickLookIdentity, QuickLookLeafKind, QuickLookLoad, QuickLookNestedCount, QuickLookRecordWord,
    QuickLookRequest, QuickLookRibbonHead, QuickLookRibbonHeadKind, QuickLookSubject, SourceCell,
    SourceRibbonMember, bounded_utf8, ribbon_members,
};

use crate::current_revision::{
    CurrentRevisionArena, PaimonAccountItem, PaimonAccountPageKind,
    PaimonBucketCoordinateAccountItem, PaimonDataFileIdentityAccountItem,
    PaimonIndexEntryAccountItem, PaimonManifestOccurrenceAccountItem, PaimonPartitionAccountItem,
    PaimonSectionSummary, PaimonTypedValueStatus,
};

/// A partition with no fields still has to print something the reader can point
/// at, and its raw row is empty rather than absent.
const EMPTY_PARTITION_LABEL: &str = "()";

// ---------------------------------------------------------------------------
// Projection
// ---------------------------------------------------------------------------

/// Project one bounded Quick Look Account from a retained Paimon subject.
///
/// Pure: the arena was sealed at Open, so nothing here touches the table.
pub(crate) fn quick_look_account(
    arena: &CurrentRevisionArena,
    request: &QuickLookRequest,
) -> CommandResult<QuickLookAccount> {
    match &request.subject {
        QuickLookSubject::Target { .. } => target_account(arena, request),
        QuickLookSubject::PaimonPartition {
            partition_reference,
        } => layout_account(arena, LayoutSubject::Partition(partition_reference), request),
        QuickLookSubject::PaimonBucket {
            bucket_coordinate_reference,
        } => layout_account(arena, LayoutSubject::Bucket(bucket_coordinate_reference), request),
        QuickLookSubject::ParquetRowGroup { .. } | QuickLookSubject::ParquetColumnChunk { .. } => {
            Err(
                "This subject is a Paimon table, so a Parquet node needs the data file it belongs to before it has a Quick Look Account"
                    .to_string(),
            )
        }
        QuickLookSubject::OrcStripe { .. } | QuickLookSubject::OrcColumn { .. } => Err(
            "This subject is a Paimon table, so it has no ORC node to draw a Quick Look Account for"
                .to_string(),
        ),
    }
}

/// Partitions × bucket ids, one cell per Bucket Coordinate.
fn target_account(
    arena: &CurrentRevisionArena,
    request: &QuickLookRequest,
) -> CommandResult<QuickLookAccount> {
    let mut notes = NoteBook::default();
    let partitions = partitions(arena);
    let coordinates = bucket_coordinates(arena);
    let deletion_vectors = coordinates_declaring_deletion_vectors(arena);

    let row_of: BTreeMap<&str, usize> = partitions
        .iter()
        .enumerate()
        .map(|(row, partition)| (partition.partition_reference(), row))
        .collect();
    // One ascending union across every partition, so the same bucket id stands
    // in the same column wherever it was written.
    let bucket_ids: Vec<i32> = coordinates
        .iter()
        .map(|coordinate| coordinate.bucket_id())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let column_of: BTreeMap<i32, usize> = bucket_ids
        .iter()
        .enumerate()
        .map(|(column, id)| (*id, column))
        .collect();

    // The distinct LSM levels each coordinate's own active files were written
    // at, counted from the same retained identities the bucket's own picture
    // crosses, in one pass and before any cell is built. A coordinate with no
    // active file counts zero levels, which is a reading and not an absence.
    let mut levels_by_bucket: BTreeMap<&str, BTreeSet<i32>> = BTreeMap::new();
    for file in data_file_identities(arena).filter(|file| file.is_active()) {
        if let Some(reference) = file.bucket_coordinate_reference() {
            levels_by_bucket
                .entry(reference)
                .or_default()
                .insert(file.level());
        }
    }

    let mut unaddressed = 0_usize;
    let mut cells = Vec::with_capacity(coordinates.len());
    for coordinate in &coordinates {
        let (Some(row), Some(column)) = (
            row_of.get(coordinate.partition_reference()).copied(),
            column_of.get(&coordinate.bucket_id()).copied(),
        ) else {
            unaddressed = unaddressed.saturating_add(1);
            continue;
        };
        let identity = bucket_identity(coordinate, &mut notes);
        cells.push(SourceCell {
            row,
            column,
            load: QuickLookLoad {
                bytes: reading(coordinate.physical_bytes(), "bucket coordinate file bytes")?,
                records: Some(reading(
                    coordinate.physical_records(),
                    "bucket coordinate physical records",
                )?),
                delete_records: Some(reading(
                    coordinate.delete_records(),
                    "bucket coordinate delete records",
                )?),
                leaves: coordinate.active_files() as u64,
            },
            flags: if deletion_vectors.contains(coordinate.bucket_coordinate_reference()) {
                vec![QuickLookFlag::DeletionVector]
            } else {
                Vec::new()
            },
            // A distinct level count is non-additive, so an unaddressable
            // coordinate carries none (ADR-0128) and the shared assembly drops
            // it wherever it drops the identity — under a fold, or where a
            // second source cell lands in the same slot.
            nested: identity.as_ref().map(|_| QuickLookNestedCount {
                kind: QuickLookAxisKind::Level,
                count: levels_by_bucket
                    .get(coordinate.bucket_coordinate_reference())
                    .map_or(0, |levels| levels.len() as u64),
            }),
            identity,
        });
    }
    if unaddressed > 0 {
        notes.state(format!(
            "{unaddressed} bucket coordinates name a partition this Session did not retain and are not drawn"
        ));
    }
    if partitions.is_empty() {
        notes.state(
            "This revision holds no partition with an active file, so the picture is empty rather than unknown."
                .to_string(),
        );
    }

    let rows = partitions
        .iter()
        .map(|partition| {
            let label = partition_label(partition);
            AxisHead {
                key: format!("partition:{}", partition.partition_reference()),
                short: short_label(&label, &mut notes),
                identity: Some(QuickLookIdentity::PaimonPartition {
                    partition_reference: partition.partition_reference().to_string(),
                    // The identity carries the same verbatim label the head
                    // prints, because a Bucket Route holds no typed partition
                    // values of its own to print instead.
                    label: notes.bounded(label.clone(), QUICK_LOOK_MAX_LABEL_BYTES),
                }),
                label: notes.bounded(label, QUICK_LOOK_MAX_LABEL_BYTES),
            }
        })
        .collect::<Vec<_>>();

    let columns = bucket_ids
        .iter()
        .map(|id| AxisHead {
            key: format!("bucket:{id}"),
            // The head's own words, composed here rather than by the card
            // (Phase 13, V8): a bare `0` is a reading nobody can place once it
            // leaves the grid — in an accessible name, a column-total line or a
            // tip — and the picture that draws it knows no format, so the one
            // place that can say "Bucket" is the projection that knows they are
            // buckets. `short` stays the bare id, which is what a column head
            // two characters wide prints.
            label: format!("Bucket {id}"),
            short: id.to_string(),
            // One bucket id crossed with every partition is not one node, so it
            // opens nothing. The Bucket Coordinate under a cell is the node with
            // an address.
            identity: None,
        })
        .collect::<Vec<_>>();

    // The lineage is the revision's own and is read before the layout gate,
    // because a picture the arena cannot draw still has one.
    let ribbon = ribbon(arena, &mut notes)?;
    let projection = target_projection(rows, columns, cells, ribbon);
    match layout_refusal(arena) {
        Some(refusal) => Ok(refusal.apply(projection, request)),
        None => projection.finish(request, notes),
    }
}

fn target_projection(
    rows: Vec<AxisHead>,
    columns: Vec<AxisHead>,
    cells: Vec<SourceCell>,
    ribbon: Option<Vec<QuickLookRibbonHead>>,
) -> Projection {
    Projection {
        row_kind: QuickLookAxisKind::Partition,
        column_kind: QuickLookAxisKind::Bucket,
        rows_native: true,
        columns_native: true,
        leaf_kind: QuickLookLeafKind::DataFile,
        record_word: QuickLookRecordWord::PhysicalRecords,
        row_noun: "partitions",
        column_noun: "bucket ids",
        rows,
        columns,
        cells,
        ribbon,
    }
}

/// Which node beneath the table a Layout picture is drawn for.
#[derive(Clone, Copy)]
enum LayoutSubject<'a> {
    Partition(&'a str),
    Bucket(&'a str),
}

/// Bucket coordinates × LSM levels, one cell holding that bucket's files at
/// that level.
///
/// Only *active* identities are counted, and that is what makes the two
/// pictures one reading: the table's own picture draws a Bucket Coordinate cell
/// straight from the coordinate's declared aggregate — which counts active
/// files — so a partition picture that summed superseded files too would
/// contradict the cell the reader drilled to get here.
fn layout_account(
    arena: &CurrentRevisionArena,
    subject: LayoutSubject<'_>,
    request: &QuickLookRequest,
) -> CommandResult<QuickLookAccount> {
    let mut notes = NoteBook::default();
    let coordinates = bucket_coordinates(arena);
    let owned: Vec<&PaimonBucketCoordinateAccountItem> = match subject {
        LayoutSubject::Partition(reference) => {
            if !partitions(arena)
                .iter()
                .any(|partition| partition.partition_reference() == reference)
            {
                return Err(
                    "That Current Revision partition reference was not produced by this Paimon Session"
                        .to_string(),
                );
            }
            coordinates
                .iter()
                .copied()
                .filter(|coordinate| coordinate.partition_reference() == reference)
                .collect()
        }
        LayoutSubject::Bucket(reference) => {
            let one = coordinates
                .iter()
                .copied()
                .find(|coordinate| coordinate.bucket_coordinate_reference() == reference)
                .ok_or_else(|| {
                    "That Current Revision bucket coordinate reference was not produced by this Paimon Session"
                        .to_string()
                })?;
            vec![one]
        }
    };

    let declarations = files_declaring_deletion_vectors(arena);
    let mut files_by_coordinate: BTreeMap<&str, Vec<&PaimonDataFileIdentityAccountItem>> =
        BTreeMap::new();
    let owned_references: BTreeSet<&str> = owned
        .iter()
        .map(|coordinate| coordinate.bucket_coordinate_reference())
        .collect();
    for file in data_file_identities(arena) {
        // A superseded file belongs to no coordinate — the arena attributes one
        // only to an active identity — so it is left out here rather than
        // counted, and the note says so instead of naming files the picture
        // could not have placed.
        let Some(reference) = file.bucket_coordinate_reference() else {
            continue;
        };
        if file.is_active() && owned_references.contains(reference) {
            files_by_coordinate.entry(reference).or_default().push(file);
        }
    }
    notes.state(
        "Only data files this revision still counts as active are drawn; a superseded file belongs to no bucket coordinate."
            .to_string(),
    );

    // Only the levels this subject's own files were written at. A level nothing
    // reached would be a column of empty cells, which reads as a gap in the data
    // rather than as a level the account never had a file for.
    let levels: Vec<i32> = files_by_coordinate
        .values()
        .flatten()
        .map(|file| file.level())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let column_of: BTreeMap<i32, usize> = levels
        .iter()
        .enumerate()
        .map(|(column, level)| (*level, column))
        .collect();
    if !levels.is_empty() {
        notes.state(
            "A column of LSM levels is this account's reading of the files, not a layer Paimon wrote."
                .to_string(),
        );
    }

    let mut sizeless = 0_usize;
    let mut cells = Vec::new();
    for (row, coordinate) in owned.iter().enumerate() {
        let files = files_by_coordinate
            .get(coordinate.bucket_coordinate_reference())
            .map_or::<&[&PaimonDataFileIdentityAccountItem], _>(&[], Vec::as_slice);
        for (level, column) in &column_of {
            let at_level: Vec<&PaimonDataFileIdentityAccountItem> = files
                .iter()
                .copied()
                .filter(|file| file.level() == *level)
                .collect();
            if at_level.is_empty() {
                continue;
            }
            let mut load = QuickLookLoad {
                bytes: 0,
                records: Some(0),
                delete_records: Some(0),
                leaves: 0,
            };
            let mut declares_deletion_vector = false;
            for file in &at_level {
                match file.file_size() {
                    Some(value) => {
                        load.bytes = load.bytes.saturating_add(reading(value, "data file size")?);
                    }
                    // A file whose manifest entry declared no size weighs
                    // nothing here rather than an invented number, and the
                    // account says how many did.
                    None => sizeless = sizeless.saturating_add(1),
                }
                load.records =
                    sum_optional(load.records, file.physical_records(), "physical records")?;
                load.delete_records =
                    sum_optional(load.delete_records, file.delete_records(), "delete records")?;
                load.leaves = load.leaves.saturating_add(1);
                declares_deletion_vector |=
                    declarations.contains(file.data_file_identity_reference());
            }
            cells.push(SourceCell {
                row,
                column: *column,
                load,
                // One file is one address; two are a reading of two, and the
                // contract has no identity for "these files" — so a fuller cell
                // opens nothing and the reader reaches its files through the
                // bucket's own listing.
                identity: match at_level.as_slice() {
                    [one] => Some(QuickLookIdentity::PaimonDataFile {
                        data_file_identity_reference: one
                            .data_file_identity_reference()
                            .to_string(),
                        file_name: evidence(
                            one.file_name().to_string(),
                            "data file",
                            QUICK_LOOK_MAX_LABEL_BYTES,
                        ),
                    }),
                    _ => None,
                },
                flags: if declares_deletion_vector {
                    vec![QuickLookFlag::DeletionVector]
                } else {
                    Vec::new()
                },
                // The level is this picture's own column, so a cell beneath it
                // has no further population to count.
                nested: None,
            });
        }
    }
    if sizeless > 0 {
        notes.state(format!(
            "{sizeless} data files declared no size, so they weigh nothing in this picture"
        ));
    }

    let rows = owned
        .iter()
        .map(|coordinate| {
            let label = coordinate.bucket_id().to_string();
            AxisHead {
                key: format!("bucket:{}", coordinate.bucket_coordinate_reference()),
                short: label.clone(),
                label,
                identity: bucket_identity(coordinate, &mut notes),
            }
        })
        .collect::<Vec<_>>();
    let columns = levels
        .iter()
        .map(|level| AxisHead {
            key: format!("level:{level}"),
            label: level.to_string(),
            short: level.to_string(),
            // A level crossed with every bucket is a classification, not a node.
            identity: None,
        })
        .collect::<Vec<_>>();

    let projection = Projection {
        row_kind: QuickLookAxisKind::Bucket,
        column_kind: QuickLookAxisKind::Level,
        rows_native: true,
        columns_native: false,
        leaf_kind: QuickLookLeafKind::DataFile,
        record_word: QuickLookRecordWord::PhysicalRecords,
        row_noun: "bucket coordinates",
        column_noun: "LSM levels",
        rows,
        columns,
        cells,
        // The lineage belongs to the target. A layer beneath it inherits
        // nothing, and the decoder rejects one that arrives anyway.
        ribbon: None,
    };

    match layout_refusal(arena) {
        Some(refusal) => Ok(refusal.apply(projection, request)),
        None => projection.finish(request, notes),
    }
}

// ---------------------------------------------------------------------------
// Coverage
// ---------------------------------------------------------------------------

/// Why a picture the arena cannot answer states no axes at all.
enum Refusal {
    NotRetained {
        axis: &'static str,
        attempted: u64,
        limit: u64,
    },
    Unavailable {
        reason: String,
    },
}

impl Refusal {
    fn apply(self, projection: Projection, request: &QuickLookRequest) -> QuickLookAccount {
        match self {
            Self::NotRetained {
                axis,
                attempted,
                limit,
            } => projection.not_retained(request, axis, attempted, limit),
            Self::Unavailable { reason } => projection.unavailable(request, reason),
        }
    }
}

/// The one gate every Paimon picture passes.
///
/// A table always has a layout, so `notApplicable` is never the answer here: the
/// two sections the picture is drawn from either hold, or they were cut by the
/// Open budget, or the walk could not decide them. A revision with no partition
/// at all is `complete` with nothing in it, which is a reading and not a
/// failure.
fn layout_refusal(arena: &CurrentRevisionArena) -> Option<Refusal> {
    let sections = &arena.root().sections;
    section_refusal(&sections.layout).or_else(|| section_refusal(&sections.active_files))
}

fn section_refusal(section: &PaimonSectionSummary) -> Option<Refusal> {
    match section {
        PaimonSectionSummary::Available { .. } => None,
        PaimonSectionSummary::Unavailable { reason, .. }
        | PaimonSectionSummary::Conflict { reason, .. } => Some(Refusal::Unavailable {
            reason: reason.clone(),
        }),
        PaimonSectionSummary::NotRetained { capacity, .. } => Some(Refusal::NotRetained {
            axis: axis_word(capacity.axis),
            attempted: capacity.attempted,
            limit: capacity.limit,
        }),
    }
}

/// The population the Open budget stopped at, in the words the caption prints.
///
/// Only the axes that can terminalize the layout or the active set are named;
/// every other axis belongs to a section this picture never reads, so it can
/// only arrive here through a future change and is stated as what it is.
const fn axis_word(axis: PaimonResourceAxis) -> &'static str {
    match axis {
        PaimonResourceAxis::PartitionIdentities => "partition identities",
        PaimonResourceAxis::BucketCoordinates => "bucket coordinates",
        PaimonResourceAxis::DataFileIdentityReferences => "data file identities",
        PaimonResourceAxis::CurrentRevisionRetainedBytes => "Current Revision retained bytes",
        _ => "retained Current Revision evidence",
    }
}

// ---------------------------------------------------------------------------
// Ribbon
// ---------------------------------------------------------------------------

/// The table's own metadata lineage: snapshot → schema, then one head per
/// manifest list and one per index manifest, with their retained artifacts as
/// members.
///
/// Metadata never shares the data scale. A head's bytes are the bytes of the
/// artifacts it stands for, and the bar a member draws is measured inside its
/// own head, so a two-kilobyte manifest is never drawn against a gigabyte of
/// data files.
fn ribbon(
    arena: &CurrentRevisionArena,
    notes: &mut NoteBook,
) -> CommandResult<Option<Vec<QuickLookRibbonHead>>> {
    let revision = &arena.root().target_revision;
    let mut heads: Vec<QuickLookRibbonHead> = Vec::new();

    if let Some(snapshot) = revision.snapshot_value.as_ref() {
        heads.push(QuickLookRibbonHead {
            key: "snapshot".to_string(),
            kind: QuickLookRibbonHeadKind::Snapshot,
            label: "Snapshot".to_string(),
            lead: Some(lead(
                revision
                    .snapshot_id
                    .clone()
                    .unwrap_or_else(|| "no snapshot".to_string()),
            )),
            bytes: snapshot.total_bytes as u64,
            members: Vec::new(),
            chain: true,
        });
    }
    heads.push(QuickLookRibbonHead {
        key: "schema".to_string(),
        kind: QuickLookRibbonHeadKind::Schema,
        label: "Schema".to_string(),
        lead: Some(lead(revision.schema_id.clone())),
        bytes: revision.schema_value.total_bytes as u64,
        members: Vec::new(),
        chain: true,
    });

    let occurrences = manifest_occurrences(arena);
    for list in distinct(
        occurrences
            .iter()
            .map(|item| item.declaring_manifest_list()),
    ) {
        let declared: Vec<&PaimonManifestOccurrenceAccountItem> = occurrences
            .iter()
            .copied()
            .filter(|item| item.declaring_manifest_list() == list)
            .collect();
        heads.push(QuickLookRibbonHead {
            key: format!("manifestList:{list}"),
            kind: QuickLookRibbonHeadKind::ManifestList,
            label: evidence(
                list.to_string(),
                "manifest list",
                QUICK_LOOK_MAX_LABEL_BYTES,
            ),
            lead: declared.first().map(|item| lead(item.role().to_string())),
            bytes: declared.iter().fold(0_u64, |total, item| {
                total.saturating_add(item.observed_file_size())
            }),
            members: ribbon_members(
                declared.iter().map(|item| SourceRibbonMember {
                    key: item.manifest_occurrence_reference().to_string(),
                    label: evidence(
                        item.file_name().to_string(),
                        "manifest",
                        QUICK_LOOK_MAX_LABEL_BYTES,
                    ),
                    lead: format!("{} entries", item.entry_count()),
                    bytes: item.observed_file_size(),
                }),
                notes,
            ),
            chain: false,
        });
    }

    let indexes = index_entries(arena);
    for manifest in distinct(indexes.iter().map(|item| item.index_manifest_file_name())) {
        let declared: Vec<&PaimonIndexEntryAccountItem> = indexes
            .iter()
            .copied()
            .filter(|item| item.index_manifest_file_name() == manifest)
            .collect();
        let mut entries = Vec::with_capacity(declared.len());
        for item in &declared {
            entries.push(SourceRibbonMember {
                key: item.index_entry_reference().to_string(),
                label: evidence(
                    item.file_name().to_string(),
                    "index file",
                    QUICK_LOOK_MAX_LABEL_BYTES,
                ),
                lead: evidence(
                    item.index_type().to_string(),
                    "index",
                    QUICK_LOOK_MAX_LEAD_BYTES,
                ),
                bytes: reading(item.file_size(), "index file size")?,
            });
        }
        heads.push(QuickLookRibbonHead {
            key: format!("indexManifest:{manifest}"),
            kind: QuickLookRibbonHeadKind::IndexManifest,
            label: evidence(
                manifest.to_string(),
                "index manifest",
                QUICK_LOOK_MAX_LABEL_BYTES,
            ),
            lead: Some(lead(format!("{} entries", declared.len()))),
            bytes: declared
                .first()
                .map_or(0, |item| item.index_manifest_observed_bytes()),
            members: ribbon_members(entries.into_iter(), notes),
            chain: false,
        });
    }

    if heads.is_empty() {
        notes.state(
            "This Session retains no metadata artifact for this revision, so the picture carries no lineage."
                .to_string(),
        );
        return Ok(None);
    }
    if heads.len() > QUICK_LOOK_MAX_RIBBON_HEADS {
        notes.state(format!(
            "{} metadata heads were retained; the lineage draws the first {QUICK_LOOK_MAX_RIBBON_HEADS}",
            heads.len()
        ));
        heads.truncate(QUICK_LOOK_MAX_RIBBON_HEADS);
    }
    Ok(Some(heads))
}

// ---------------------------------------------------------------------------
// Retained-arena readings
// ---------------------------------------------------------------------------

fn partitions(arena: &CurrentRevisionArena) -> Vec<&PaimonPartitionAccountItem> {
    arena
        .retained_items(PaimonAccountPageKind::Partitions)
        .iter()
        .filter_map(|item| match item {
            PaimonAccountItem::Partition(item) => Some(item.as_ref()),
            _ => None,
        })
        .collect()
}

fn bucket_coordinates(arena: &CurrentRevisionArena) -> Vec<&PaimonBucketCoordinateAccountItem> {
    arena
        .retained_items(PaimonAccountPageKind::BucketCoordinates)
        .iter()
        .filter_map(|item| match item {
            PaimonAccountItem::BucketCoordinate(item) => Some(item.as_ref()),
            _ => None,
        })
        .collect()
}

fn data_file_identities(
    arena: &CurrentRevisionArena,
) -> impl Iterator<Item = &PaimonDataFileIdentityAccountItem> {
    arena
        .retained_items(PaimonAccountPageKind::DataFileIdentities)
        .iter()
        .filter_map(|item| match item {
            PaimonAccountItem::DataFileIdentity(item) => Some(item.as_ref()),
            _ => None,
        })
}

fn manifest_occurrences(arena: &CurrentRevisionArena) -> Vec<&PaimonManifestOccurrenceAccountItem> {
    arena
        .retained_items(PaimonAccountPageKind::ManifestOccurrences)
        .iter()
        .filter_map(|item| match item {
            PaimonAccountItem::ManifestOccurrence(item) => Some(item.as_ref()),
            _ => None,
        })
        .collect()
}

fn index_entries(arena: &CurrentRevisionArena) -> Vec<&PaimonIndexEntryAccountItem> {
    arena
        .retained_items(PaimonAccountPageKind::IndexEntries)
        .iter()
        .filter_map(|item| match item {
            PaimonAccountItem::IndexEntry(item) => Some(item.as_ref()),
            _ => None,
        })
        .collect()
}

/// Every data file the deletion-vector ledger declares a vector for.
fn files_declaring_deletion_vectors(arena: &CurrentRevisionArena) -> BTreeSet<&str> {
    arena
        .retained_items(PaimonAccountPageKind::DeletionVectors)
        .iter()
        .filter_map(|item| match item {
            PaimonAccountItem::DeletionVector(item) => item.data_file_identity_reference(),
            _ => None,
        })
        .collect()
}

/// Every Bucket Coordinate holding at least one active file the ledger declares
/// a deletion vector for.
fn coordinates_declaring_deletion_vectors(arena: &CurrentRevisionArena) -> BTreeSet<&str> {
    let declared = files_declaring_deletion_vectors(arena);
    data_file_identities(arena)
        .filter(|file| file.is_active() && declared.contains(file.data_file_identity_reference()))
        .filter_map(PaimonDataFileIdentityAccountItem::bucket_coordinate_reference)
        .collect()
}

/// The Bucket Coordinate a cell or a row head opens.
///
/// A bucket id outside the bucket space — Paimon writes a negative one for a
/// postponed write — is evidence the head still prints, and an address the
/// contract cannot carry, so the picture states it and opens nothing.
fn bucket_identity(
    coordinate: &PaimonBucketCoordinateAccountItem,
    notes: &mut NoteBook,
) -> Option<QuickLookIdentity> {
    let Ok(bucket_id) = u64::try_from(coordinate.bucket_id()) else {
        notes.state(format!(
            "Bucket {} is written outside the bucket space, so its cells open nothing",
            coordinate.bucket_id()
        ));
        return None;
    };
    Some(QuickLookIdentity::PaimonBucket {
        partition_reference: coordinate.partition_reference().to_string(),
        bucket_coordinate_reference: coordinate.bucket_coordinate_reference().to_string(),
        mode: coordinate.mode().word(),
        bucket_id,
    })
}

/// The partition's own verbatim display string, exactly as the Layout page and
/// the Outline print it.
fn partition_label(partition: &PaimonPartitionAccountItem) -> String {
    let typed = partition.typed_values();
    if typed.status == PaimonTypedValueStatus::Available {
        let rendered = typed
            .values
            .iter()
            .map(|value| {
                format!(
                    "{}={}",
                    value.field_name,
                    if value.is_null { "NULL" } else { &value.value }
                )
            })
            .collect::<Vec<_>>()
            .join(" / ");
        if !rendered.is_empty() {
            return rendered;
        }
    }
    let hex = partition.raw_binary_row_hex();
    if hex.is_empty() {
        return EMPTY_PARTITION_LABEL.to_string();
    }
    hex.to_string()
}

/// The compact axis label, bounded harder than the full one because it is drawn
/// inside a cell-width gutter.
fn short_label(label: &str, notes: &mut NoteBook) -> String {
    if label.len() <= QUICK_LOOK_MAX_LEAD_BYTES {
        return label.to_string();
    }
    notes.state(format!(
        "Partition labels longer than {QUICK_LOOK_MAX_LEAD_BYTES} UTF-8 bytes are shortened in the compact axis"
    ));
    bounded_utf8(label.to_string(), QUICK_LOOK_MAX_LEAD_BYTES)
}

/// A ribbon lead is verbatim evidence, bounded in the unit the contract states.
fn lead(value: String) -> String {
    bounded_utf8(value, QUICK_LOOK_MAX_LEAD_BYTES)
}

/// One verbatim field the contract requires to be present, with the artifact's
/// own word in place of an empty one.
///
/// The decoder rejects an empty label, and rightly: a chip with no text is a
/// picture that names nothing. A retained artifact that declared no name still
/// weighs what it weighs, so it is drawn under its kind rather than dropped.
fn evidence(value: String, kind: &str, limit: usize) -> String {
    bounded_utf8(
        if value.is_empty() {
            format!("unnamed {kind}")
        } else {
            value
        },
        limit,
    )
}

/// Every distinct value in first-seen order, which is the arena's own order.
fn distinct<'a>(values: impl Iterator<Item = &'a str>) -> Vec<&'a str> {
    let mut seen = BTreeSet::new();
    let mut ordered = Vec::new();
    for value in values {
        if seen.insert(value) {
            ordered.push(value);
        }
    }
    ordered
}

/// One retained decimal reading, parsed or named.
///
/// The arena stores its counts as decimal strings so a reading larger than the
/// wire's safe integer stays exact. A string that is not a count is a projection
/// reading evidence it does not understand, which is worth a message rather than
/// a silent zero.
fn reading(value: &str, what: &str) -> CommandResult<u64> {
    value.parse::<u64>().map_err(|_| {
        format!("Retained Paimon {what} \"{value}\" is not a count this picture can weigh")
    })
}

/// Add one optional retained reading to a running total, keeping an undeclared
/// reading undeclared.
fn sum_optional(total: Option<u64>, value: Option<&str>, what: &str) -> CommandResult<Option<u64>> {
    // One member that declares no count makes the total unknowable rather than
    // smaller, so the sum becomes none instead of skipping it.
    let (Some(total), Some(value)) = (total, value) else {
        return Ok(None);
    };
    Ok(Some(total.saturating_add(reading(value, what)?)))
}

#[cfg(test)]
mod tests {
    use prisena_model::quick_look::{QuickLookDetail, QuickLookRowFilter};

    use super::*;
    use crate::current_revision::PaimonBucketMode;
    use crate::{
        PaimonAccountPage, PaimonAccountPageRequest, PaimonSession, open_paimon_table,
        open_paimon_table_with_policy,
    };
    use prisena_model::OpenBudgetPolicy;
    use prisena_model::quick_look::{
        QUICK_LOOK_FOLDED_MAX_CELLS, QUICK_LOOK_MAX_RIBBON_MEMBERS, QuickLookCoverage, margin,
    };
    use std::path::PathBuf;

    fn fixture(table: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../test-data/paimon")
            .join(table)
    }

    async fn open(table: &str) -> PaimonSession {
        open_paimon_table(fixture(table), 1)
            .await
            .expect("the tracked fixture should open")
    }

    /// One whole retained collection, which is what the picture crosses and
    /// therefore what a test measures it against.
    fn page(session: &PaimonSession, kind: PaimonAccountPageKind) -> PaimonAccountPage {
        session
            .current_account_page(PaimonAccountPageRequest {
                kind,
                parent: None,
                offset: 0,
                limit: 500,
            })
            .expect("a retained collection should slice")
    }

    fn ask(session: &PaimonSession, subject: QuickLookSubject) -> QuickLookAccount {
        asked(session, subject, QuickLookDetail::Folded)
    }

    fn asked(
        session: &PaimonSession,
        subject: QuickLookSubject,
        detail: QuickLookDetail,
    ) -> QuickLookAccount {
        session
            .quick_look_account(&QuickLookRequest { subject, detail })
            .expect("the account should project")
    }

    fn target(session: &PaimonSession) -> QuickLookAccount {
        ask(session, QuickLookSubject::target())
    }

    /// Every head weighs exactly the cells it stands for, so the two margins and
    /// the grid state one number for each reading rather than three.
    fn assert_margins_reconcile(account: &QuickLookAccount) {
        for (row, head) in account.rows.iter().enumerate() {
            assert_eq!(
                head.load,
                margin(
                    account
                        .cells
                        .iter()
                        .filter(|cell| cell.row == row)
                        .map(|cell| cell.load)
                ),
                "row head {row} must weigh its own cells"
            );
        }
        for (column, head) in account.columns.iter().enumerate() {
            assert_eq!(
                head.load,
                margin(
                    account
                        .cells
                        .iter()
                        .filter(|cell| cell.column == column)
                        .map(|cell| cell.load)
                ),
                "column head {column} must weigh its own cells"
            );
        }
        let grid = margin(account.cells.iter().map(|cell| cell.load));
        assert_eq!(
            margin(account.rows.iter().map(|head| head.load)),
            grid,
            "the row margin must total the grid"
        );
        assert_eq!(
            margin(account.columns.iter().map(|head| head.load)),
            grid,
            "the column margin must total the grid"
        );
    }

    /// Every Bucket Coordinate the arena retains, as the JSON its own page
    /// publishes, so a test reads the same evidence the picture crossed.
    fn coordinates(session: &PaimonSession) -> Vec<serde_json::Value> {
        page(session, PaimonAccountPageKind::BucketCoordinates)
            .items
            .iter()
            .map(|item| serde_json::to_value(item).expect("an account item serializes"))
            .collect()
    }

    #[tokio::test]
    async fn file_kind_labels_reconcile_to_their_retained_source_entries() {
        let session = open("pk_dv").await;
        let entries: BTreeMap<String, String> = session
            .current_revision
            .retained_items(PaimonAccountPageKind::ManifestEntries)
            .iter()
            .map(|item| {
                let entry = serde_json::to_value(item).unwrap();
                (
                    entry["manifestEntryReference"]
                        .as_str()
                        .unwrap()
                        .to_string(),
                    entry["kind"].as_str().unwrap().to_string(),
                )
            })
            .collect();
        let files = page(&session, PaimonAccountPageKind::DataFileIdentities);
        assert!(!files.items.is_empty());
        for item in files.items {
            let file = serde_json::to_value(item).unwrap();
            let expected: BTreeSet<&str> = file["manifestEntryReferences"]
                .as_array()
                .unwrap()
                .iter()
                .map(|reference| entries[reference.as_str().unwrap()].as_str())
                .collect();
            let actual: BTreeSet<&str> = file["manifestEntryKinds"]
                .as_array()
                .unwrap()
                .iter()
                .map(|kind| kind.as_str().unwrap())
                .collect();
            assert_eq!(
                actual, expected,
                "kinds must come from source entries, not membership"
            );
        }
    }

    /// A level count is a reading of one addressable Bucket Coordinate, so it
    /// appears exactly where the coordinate's own address does and nowhere
    /// else: not on a layer beneath the target, whose columns already are the
    /// levels, and never beside a cell the picture cannot open (ADR-0128).
    #[tokio::test]
    async fn only_an_addressable_coordinate_carries_a_level_count() {
        for fixture in ["partitioned_buckets", "showcase_pk_dv"] {
            let session = open(fixture).await;
            for detail in [QuickLookDetail::Folded, QuickLookDetail::All] {
                let account = asked(&session, QuickLookSubject::target(), detail);
                for cell in &account.cells {
                    assert_eq!(
                        cell.nested_count.is_some(),
                        cell.identity.is_some(),
                        "a count belongs to the cell's own address, or to no cell"
                    );
                    let Some(nested) = &cell.nested_count else {
                        continue;
                    };
                    assert!(matches!(
                        cell.identity,
                        Some(QuickLookIdentity::PaimonBucket { .. })
                    ));
                    assert!(nested.count <= cell.load.leaves);
                    assert_eq!(
                        nested.count == 0,
                        cell.load.leaves == 0,
                        "a coordinate holding files occupies levels, and one holding none occupies none"
                    );
                }

                // A partition and a bucket cross the levels themselves, so
                // there is nothing left beneath one of their cells to count.
                for cell in &account.cells {
                    let Some(QuickLookIdentity::PaimonBucket {
                        bucket_coordinate_reference,
                        partition_reference,
                        ..
                    }) = &cell.identity
                    else {
                        continue;
                    };
                    for subject in [
                        QuickLookSubject::PaimonPartition {
                            partition_reference: partition_reference.clone(),
                        },
                        QuickLookSubject::PaimonBucket {
                            bucket_coordinate_reference: bucket_coordinate_reference.clone(),
                        },
                    ] {
                        let beneath = asked(&session, subject, detail);
                        assert!(
                            beneath.cells.iter().all(|cell| cell.nested_count.is_none()),
                            "a layer whose columns are the levels counts none of them again"
                        );
                    }
                }
            }
        }
    }

    #[tokio::test]
    async fn matrix_level_counts_match_each_complete_bucket_account() {
        for fixture in ["partitioned_buckets", "showcase_pk_dv"] {
            let session = open(fixture).await;
            let account = target(&session);
            for cell in &account.cells {
                let Some(QuickLookIdentity::PaimonBucket {
                    bucket_coordinate_reference,
                    ..
                }) = &cell.identity
                else {
                    continue;
                };
                let bucket = asked(
                    &session,
                    QuickLookSubject::PaimonBucket {
                        bucket_coordinate_reference: bucket_coordinate_reference.clone(),
                    },
                    QuickLookDetail::All,
                );
                let nested = cell
                    .nested_count
                    .as_ref()
                    .expect("an exact bucket declares its level population");
                assert_eq!(nested.kind, QuickLookAxisKind::Level);
                assert_eq!(nested.count, bucket.columns.len() as u64);
                assert!(nested.count <= cell.load.leaves);
                assert_eq!(bucket.rows[0].load.leaves, cell.load.leaves);
            }
        }
    }

    #[tokio::test]
    async fn a_target_account_crosses_partitions_with_bucket_ids() {
        let session = open("partitioned_buckets").await;
        let partitions = page(&session, PaimonAccountPageKind::Partitions);
        let retained = coordinates(&session);
        let account = target(&session);

        assert_eq!(account.row_kind, QuickLookAxisKind::Partition);
        assert_eq!(account.column_kind, QuickLookAxisKind::Bucket);
        assert!(account.rows_native && account.columns_native);
        assert_eq!(account.leaf_kind, QuickLookLeafKind::DataFile);
        assert_eq!(account.record_word, QuickLookRecordWord::PhysicalRecords);
        assert_eq!(account.detail, QuickLookDetail::Folded);

        assert_eq!(account.rows.len(), partitions.total);
        assert_eq!(
            account
                .rows
                .iter()
                .map(|head| head.label.as_str())
                .collect::<Vec<_>>(),
            vec!["region=east", "region=west"],
            "a row head prints the partition's own values, never a translated word"
        );
        // The columns are the ascending union of every bucket id, so one id
        // stands in one column wherever it was written.
        let ids: BTreeSet<i64> = retained
            .iter()
            .map(|item| item["bucketId"].as_i64().expect("a bucket declares its id"))
            .collect();
        assert_eq!(
            account
                .columns
                .iter()
                .map(|head| (head.label.as_str(), head.short.as_str()))
                .collect::<Vec<_>>(),
            ids.iter()
                .map(|id| (format!("Bucket {id}"), id.to_string()))
                .collect::<Vec<_>>()
                .iter()
                .map(|(label, short)| (label.as_str(), short.as_str()))
                .collect::<Vec<_>>(),
            "the head says what it is on the wire, and its short form is the bare id (V8)"
        );
        assert!(
            account.columns.iter().all(|head| head.identity.is_none()),
            "one bucket id crossed with every partition is not one node"
        );

        // Every cell is one Bucket Coordinate, read from the same retained page
        // the Layout route publishes.
        assert_eq!(account.cells.len(), retained.len());
        for item in &retained {
            let partition_key = format!(
                "partition:{}",
                item["partitionReference"]
                    .as_str()
                    .expect("a coordinate names its partition")
            );
            let bucket_short = item["bucketId"]
                .as_i64()
                .expect("a coordinate declares its id")
                .to_string();
            let row = account
                .rows
                .iter()
                .position(|head| head.key == partition_key)
                .expect("every coordinate's partition is a row");
            let column = account
                .columns
                .iter()
                .position(|head| head.short == bucket_short)
                .expect("every coordinate's bucket id is a column");
            let cell = account
                .cells
                .iter()
                .find(|cell| cell.row == row && cell.column == column)
                .expect("every retained Bucket Coordinate has a cell");
            assert_eq!(cell.load.bytes.to_string(), item["physicalBytes"]);
            assert_eq!(
                cell.load
                    .records
                    .expect("a coordinate declares its records")
                    .to_string(),
                item["physicalRecords"]
            );
            assert_eq!(
                cell.load
                    .delete_records
                    .expect("a coordinate declares its deletes")
                    .to_string(),
                item["deleteRecords"]
            );
            assert_eq!(cell.load.leaves, item["activeFiles"].as_u64().unwrap());
            assert_eq!(
                cell.identity,
                Some(QuickLookIdentity::PaimonBucket {
                    partition_reference: item["partitionReference"].as_str().unwrap().to_owned(),
                    bucket_coordinate_reference: item["bucketCoordinateReference"]
                        .as_str()
                        .unwrap()
                        .to_owned(),
                    mode: "fixed",
                    bucket_id: item["bucketId"].as_u64().unwrap(),
                })
            );
        }

        // Coverage counts every active data file the arena attributes to a
        // coordinate, which is the leaf this picture draws.
        let leaves: u64 = retained
            .iter()
            .map(|item| item["activeFiles"].as_u64().unwrap())
            .sum();
        assert_eq!(account.coverage_leaves(), Some(leaves));
        assert!(account.cells.len() <= QUICK_LOOK_FOLDED_MAX_CELLS);
    }

    /// A filtered target is the partitions whose own values hold the text, on
    /// the whole table's scale (Phase 13, V1–V3).
    ///
    /// Proven against the retained arena rather than against a synthetic
    /// projection because the rows are partition *values*: the rule is that a
    /// reader typing `east` reaches `region=east`, and only a fixture carries
    /// the evidence that spelling is what the head prints.
    #[tokio::test]
    async fn a_row_filter_keeps_the_partitions_whose_values_hold_it() {
        let session = open("partitioned_buckets").await;
        let whole = target(&session);
        let account = asked(
            &session,
            QuickLookSubject::Target {
                row_filter: Some("east".to_string()),
            },
            QuickLookDetail::Folded,
        );

        assert_eq!(
            account
                .rows
                .iter()
                .map(|head| head.label.as_str())
                .collect::<Vec<_>>(),
            vec!["region=east"],
            "one row: the west partition does not hold the text"
        );
        assert_eq!(
            account.columns.len(),
            whole.columns.len(),
            "every bucket column survives, so a column keeps its place as the reader types"
        );
        assert_eq!(
            account.row_filter,
            Some(QuickLookRowFilter {
                text: "east".to_string(),
                matched: 1,
                of: whole.rows.len() as u64,
            })
        );
        let scale = account.scale.expect("a filtered account states its scale");
        assert_eq!(
            scale.load,
            margin(whole.cells.iter().map(|cell| cell.load)),
            "the colours are read against the whole table's load"
        );
        assert_eq!(scale.crossings, whole.cells.len() as u64);
        assert!(
            scale.load.bytes > margin(account.cells.iter().map(|cell| cell.load)).bytes,
            "the whole table weighs more than the one partition drawn"
        );
        assert_eq!(account.subject.row_filter(), Ok(Some("east")));
        assert_eq!(account.ribbon.is_some(), whole.ribbon.is_some());
        assert_margins_reconcile(&account);

        // The whole table states neither reading, so an unfiltered picture is
        // the account this contract published before filters existed.
        assert_eq!(whole.row_filter, None);
        assert_eq!(whole.scale, None);

        // Every head weighs the cells that survived, on both axes (F1): the
        // west partition writes only bucket 1, so narrowing to it leaves bucket
        // 0's own column reading at the empty sum rather than at the table's.
        let west = asked(
            &session,
            QuickLookSubject::Target {
                row_filter: Some("west".to_string()),
            },
            QuickLookDetail::Folded,
        );
        assert_eq!(
            west.rows
                .iter()
                .map(|head| head.label.as_str())
                .collect::<Vec<_>>(),
            vec!["region=west"]
        );
        assert_eq!(west.columns.len(), whole.columns.len());
        for (column, head) in west.columns.iter().enumerate() {
            assert_eq!(
                head.load,
                margin(
                    west.cells
                        .iter()
                        .filter(|cell| cell.column == column)
                        .map(|cell| cell.load)
                ),
                "bucket column {column} weighs the west coordinates it holds and no others"
            );
            assert!(
                head.load.bytes <= whole.columns[column].load.bytes,
                "a narrowed column cannot weigh more than the whole table's"
            );
        }
        let bucket_zero = west
            .columns
            .iter()
            .position(|head| head.short == "0")
            .expect("bucket 0 is still a column");
        assert!(
            west.columns[bucket_zero].load.bytes < whole.columns[bucket_zero].load.bytes,
            "the east coordinates left bucket 0's column when their rows did"
        );
        assert_margins_reconcile(&west);
    }

    #[tokio::test]
    async fn every_head_weighs_the_cells_it_stands_for_and_not_the_item_it_names() {
        let session = open("partitioned_buckets").await;
        let account = target(&session);

        // A partition of two buckets is the case a head that published one
        // coordinate's own aggregate would have drawn wrong.
        let first = &account.rows[0];
        let cells: Vec<_> = account.cells.iter().filter(|cell| cell.row == 0).collect();
        assert_eq!(cells.len(), 2, "the first partition holds two coordinates");
        assert!(
            first.load.bytes > cells[0].load.bytes,
            "a row head weighs every cell, not the first one"
        );
        assert_margins_reconcile(&account);

        // The same rule holds for every subject beneath the target, on a table
        // whose buckets and levels both branch.
        for table in ["partitioned_buckets", "dynamic_pk", "showcase_pk_dv"] {
            let session = open(table).await;
            assert_margins_reconcile(&target(&session));
            for item in coordinates(&session) {
                assert_margins_reconcile(&ask(
                    &session,
                    QuickLookSubject::PaimonPartition {
                        partition_reference: item["partitionReference"]
                            .as_str()
                            .unwrap()
                            .to_owned(),
                    },
                ));
                assert_margins_reconcile(&ask(
                    &session,
                    QuickLookSubject::PaimonBucket {
                        bucket_coordinate_reference: item["bucketCoordinateReference"]
                            .as_str()
                            .unwrap()
                            .to_owned(),
                    },
                ));
            }
        }
    }

    #[tokio::test]
    async fn a_partition_account_crosses_its_buckets_with_the_levels_its_files_reached() {
        let session = open("dynamic_pk").await;
        let owned = coordinates(&session);
        let partition = owned[0]["partitionReference"].as_str().unwrap();
        let account = ask(
            &session,
            QuickLookSubject::PaimonPartition {
                partition_reference: partition.to_owned(),
            },
        );

        assert_eq!(account.row_kind, QuickLookAxisKind::Bucket);
        assert_eq!(account.column_kind, QuickLookAxisKind::Level);
        assert!(account.rows_native);
        assert!(
            !account.columns_native,
            "a column of levels is a reading of the files, not a layer Paimon wrote"
        );
        assert!(
            account
                .notes
                .iter()
                .any(|note| note.contains("reading of the files")),
            "{:?}",
            account.notes
        );
        assert!(
            account.ribbon.is_none(),
            "a layer beneath the target inherits no lineage"
        );
        assert_eq!(account.rows.len(), owned.len());
        assert!(account.columns.iter().all(|head| head.identity.is_none()));

        // This table writes one file per bucket at one level, so every cell is
        // exactly one file and carries its identity.
        let identities = page(&session, PaimonAccountPageKind::DataFileIdentities);
        let active: Vec<serde_json::Value> = identities
            .items
            .iter()
            .map(|item| serde_json::to_value(item).unwrap())
            .filter(|item| item["membership"] == "active")
            .collect();
        assert_eq!(account.cells.len(), active.len());
        for cell in &account.cells {
            let Some(QuickLookIdentity::PaimonDataFile {
                data_file_identity_reference,
                file_name,
            }) = cell.identity.clone()
            else {
                panic!("a cell holding one file carries that file's identity");
            };
            let file = active
                .iter()
                .find(|item| item["dataFileIdentityReference"] == data_file_identity_reference)
                .expect("the identity should address a retained data file");
            assert_eq!(file["fileName"], file_name);
            assert_eq!(cell.load.bytes.to_string(), file["fileSize"]);
            assert_eq!(cell.load.leaves, 1);
            assert_eq!(
                account.columns[cell.column].label,
                file["level"].to_string(),
                "a file sits in the column of the level it was written at"
            );
        }

        // A cell holding two files is a reading of two, and the contract has no
        // identity for "these files".
        let fuller = open("partitioned_buckets").await;
        let east = coordinates(&fuller)[0]["partitionReference"]
            .as_str()
            .expect("a coordinate names its partition")
            .to_owned();
        let account = ask(
            &fuller,
            QuickLookSubject::PaimonPartition {
                partition_reference: east,
            },
        );
        let crowded = account
            .cells
            .iter()
            .find(|cell| cell.load.leaves > 1)
            .expect("this fixture writes two files into one bucket at one level");
        assert!(crowded.identity.is_none());
    }

    #[tokio::test]
    async fn a_bucket_account_is_one_row_of_the_levels_its_files_reached() {
        let session = open("showcase_pk_dv").await;
        let coordinate = coordinates(&session)[0].clone();
        let reference = coordinate["bucketCoordinateReference"].as_str().unwrap();
        let account = ask(
            &session,
            QuickLookSubject::PaimonBucket {
                bucket_coordinate_reference: reference.to_owned(),
            },
        );

        assert_eq!(account.rows.len(), 1);
        assert_eq!(account.rows[0].key, format!("bucket:{reference}"));
        assert_eq!(account.rows[0].label, coordinate["bucketId"].to_string());
        assert_eq!(
            account.rows[0].identity,
            Some(QuickLookIdentity::PaimonBucket {
                partition_reference: coordinate["partitionReference"]
                    .as_str()
                    .unwrap()
                    .to_owned(),
                bucket_coordinate_reference: reference.to_owned(),
                mode: "fixed",
                bucket_id: coordinate["bucketId"].as_u64().unwrap(),
            })
        );
        assert!(account.cells.iter().all(|cell| cell.row == 0));
        assert!(account.ribbon.is_none());
        assert_eq!(
            account
                .columns
                .iter()
                .map(|head| head.label.as_str())
                .collect::<Vec<_>>(),
            vec!["0", "4", "5"],
            "the levels this bucket's own files were written at, ascending"
        );
        assert_eq!(
            account.rows[0].load.leaves,
            coordinate["activeFiles"].as_u64().unwrap(),
            "the row weighs the same files the coordinate counts"
        );
    }

    #[tokio::test]
    async fn a_deletion_vector_declaration_flags_the_coordinate_and_the_file_that_carry_one() {
        let session = open("showcase_pk_dv").await;
        let declarations = page(&session, PaimonAccountPageKind::DeletionVectors);
        let declared = serde_json::to_value(&declarations.items[0]).unwrap();
        let file = declared["dataFileIdentityReference"]
            .as_str()
            .unwrap()
            .to_owned();

        let account = target(&session);
        let flagged: Vec<_> = account
            .cells
            .iter()
            .filter(|cell| cell.flags.contains(&QuickLookFlag::DeletionVector))
            .collect();
        assert_eq!(flagged.len(), 1, "one coordinate holds the declared file");

        let coordinate = coordinates(&session)[0].clone();
        let bucket = ask(
            &session,
            QuickLookSubject::PaimonBucket {
                bucket_coordinate_reference: coordinate["bucketCoordinateReference"]
                    .as_str()
                    .unwrap()
                    .to_owned(),
            },
        );
        let flagged: Vec<_> = bucket
            .cells
            .iter()
            .filter(|cell| cell.flags.contains(&QuickLookFlag::DeletionVector))
            .collect();
        assert_eq!(flagged.len(), 1);
        assert_eq!(
            flagged[0].identity,
            Some(QuickLookIdentity::PaimonDataFile {
                data_file_identity_reference: file.clone(),
                file_name: declared["declaredDataFileName"]
                    .as_str()
                    .unwrap()
                    .to_owned(),
            }),
            "the flag lands on the exact file the ledger declares a vector for"
        );

        // A revision whose index manifest declares deletion vectors the walk
        // could not associate with an active file flags nothing: the flag is a
        // reading of the ledger, not of the manifest's presence.
        let unassociated = open("pk_dv").await;
        assert_eq!(
            page(&unassociated, PaimonAccountPageKind::DeletionVectors).total,
            0
        );
        assert!(
            !page(&unassociated, PaimonAccountPageKind::IndexEntries)
                .items
                .is_empty()
        );
        assert!(
            target(&unassociated)
                .cells
                .iter()
                .all(|cell| cell.flags.is_empty())
        );
    }

    #[tokio::test]
    async fn a_target_account_carries_the_revisions_own_metadata_lineage() {
        let session = open("showcase_pk_dv").await;
        let account = target(&session);
        let ribbon = account
            .ribbon
            .clone()
            .expect("a target carries its own lineage");
        let revision = session.current_revision_root().target_revision;

        assert!(ribbon.len() <= QUICK_LOOK_MAX_RIBBON_HEADS);
        assert_eq!(ribbon[0].kind, QuickLookRibbonHeadKind::Snapshot);
        assert_eq!(ribbon[0].lead.as_deref(), revision.snapshot_id.as_deref());
        assert_eq!(
            ribbon[0].bytes,
            revision
                .snapshot_value
                .expect("this revision has a snapshot")
                .total_bytes as u64
        );
        assert!(ribbon[0].chain && ribbon[0].members.is_empty());
        assert_eq!(ribbon[1].kind, QuickLookRibbonHeadKind::Schema);
        assert_eq!(ribbon[1].lead.as_deref(), Some(revision.schema_id.as_str()));
        assert_eq!(ribbon[1].bytes, revision.schema_value.total_bytes as u64);
        assert!(ribbon[1].chain);

        // A manifest list weighs the manifests it declares, and each member
        // states its own entry count — a metadata reading that never shares the
        // data scale below it.
        let occurrences: Vec<serde_json::Value> =
            page(&session, PaimonAccountPageKind::ManifestOccurrences)
                .items
                .iter()
                .map(|item| serde_json::to_value(item).unwrap())
                .collect();
        let lists: Vec<&QuickLookRibbonHead> = ribbon
            .iter()
            .filter(|head| head.kind == QuickLookRibbonHeadKind::ManifestList)
            .collect();
        assert!(!lists.is_empty());
        for head in &lists {
            let declared: Vec<&serde_json::Value> = occurrences
                .iter()
                .filter(|item| {
                    head.key
                        == format!(
                            "manifestList:{}",
                            item["declaringManifestList"].as_str().unwrap()
                        )
                })
                .collect();
            assert!(!declared.is_empty());
            assert_eq!(
                head.bytes,
                declared
                    .iter()
                    .map(|item| item["observedFileSize"].as_u64().unwrap())
                    .sum::<u64>()
            );
            assert!(head.members.len() <= QUICK_LOOK_MAX_RIBBON_MEMBERS);
            assert!(!head.chain);
            assert_eq!(
                head.members[0].lead,
                format!("{} entries", declared[0]["entryCount"].as_u64().unwrap())
            );
        }

        let indexes: Vec<serde_json::Value> = page(&session, PaimonAccountPageKind::IndexEntries)
            .items
            .iter()
            .map(|item| serde_json::to_value(item).unwrap())
            .collect();
        let index = ribbon
            .iter()
            .find(|head| head.kind == QuickLookRibbonHeadKind::IndexManifest)
            .expect("this revision retains an index manifest");
        assert_eq!(
            index.bytes,
            indexes[0]["indexManifestObservedBytes"].as_u64().unwrap()
        );
        assert_eq!(
            index.members[0].lead,
            indexes[0]["indexType"].as_str().unwrap()
        );

        // A layer beneath the target inherits nothing, which the frontend
        // decoder rejects an account for carrying.
        let coordinate = coordinates(&session)[0].clone();
        assert!(
            ask(
                &session,
                QuickLookSubject::PaimonPartition {
                    partition_reference: coordinate["partitionReference"]
                        .as_str()
                        .unwrap()
                        .to_owned(),
                },
            )
            .ribbon
            .is_none()
        );
    }

    #[tokio::test]
    async fn a_subject_outside_the_retained_arena_is_rejected_rather_than_drawn() {
        let session = open("partitioned_buckets").await;

        for (subject, expected) in [
            (
                QuickLookSubject::PaimonPartition {
                    partition_reference: "paimon-partition-arena-0-9".to_owned(),
                },
                "partition reference was not produced",
            ),
            (
                QuickLookSubject::PaimonBucket {
                    bucket_coordinate_reference: "paimon-bucket-coordinate-arena-0-9".to_owned(),
                },
                "bucket coordinate reference was not produced",
            ),
        ] {
            let error = session
                .quick_look_account(&QuickLookRequest {
                    subject,
                    detail: QuickLookDetail::Folded,
                })
                .expect_err("a reference this Session never minted has no picture");
            assert!(error.contains(expected), "{error}");
        }

        for foreign in [
            QuickLookSubject::ParquetRowGroup { row_group: 0 },
            QuickLookSubject::OrcStripe { stripe: 0 },
        ] {
            let error = session
                .quick_look_account(&QuickLookRequest {
                    subject: foreign,
                    detail: QuickLookDetail::All,
                })
                .expect_err("a subject of another format is rejected, not answered");
            assert!(error.contains("Paimon table"), "{error}");
        }
    }

    /// The `all` state elides nothing. No tracked Paimon fixture writes more
    /// than 24 partitions or 48 bucket ids, so the folded picture already draws
    /// every member; what this proves is that asking for all of it changes the
    /// state the account echoes and nothing else it publishes, on the table and
    /// on a layer beneath it alike.
    #[tokio::test]
    async fn the_all_state_draws_the_same_layout_with_nothing_elided() {
        let session = open("partitioned_buckets").await;
        let folded = target(&session);
        let all = asked(&session, QuickLookSubject::target(), QuickLookDetail::All);

        assert_eq!(folded.detail, QuickLookDetail::Folded);
        assert_eq!(all.detail, QuickLookDetail::All);
        assert_eq!(all.rows.len(), folded.rows.len());
        assert_eq!(all.columns.len(), folded.columns.len());
        assert_eq!(all.cells.len(), folded.cells.len());
        assert!(all.rows.iter().all(|head| head.folded.is_none()));
        assert!(all.columns.iter().all(|head| head.folded.is_none()));
        assert_eq!(all.coverage_leaves(), folded.coverage_leaves());
        assert!(all.ribbon.is_some(), "both states are the same subject");
        assert_margins_reconcile(&all);
        assert_eq!(
            margin(all.rows.iter().map(|head| head.load)),
            margin(folded.rows.iter().map(|head| head.load))
        );

        let coordinate = coordinates(&session)[0].clone();
        let bucket = asked(
            &session,
            QuickLookSubject::PaimonBucket {
                bucket_coordinate_reference: coordinate["bucketCoordinateReference"]
                    .as_str()
                    .unwrap()
                    .to_owned(),
            },
            QuickLookDetail::All,
        );
        assert_eq!(bucket.detail, QuickLookDetail::All);
        assert!(bucket.rows.iter().all(|head| head.folded.is_none()));
        assert_margins_reconcile(&bucket);
    }

    #[tokio::test]
    async fn a_layout_the_open_budget_could_not_retain_publishes_no_prefix_of_itself() {
        let mut policy = OpenBudgetPolicy::default();
        policy.paimon.current_revision.partition_identities = 1;
        policy
            .validate()
            .expect("a narrowed layout budget is a valid policy");
        let session = open_paimon_table_with_policy(fixture("partitioned_buckets"), 2, &policy)
            .await
            .expect("the fixture opens under a narrowed layout budget");

        let account = target(&session);
        let QuickLookCoverage::NotRetained {
            axis,
            attempted,
            limit,
        } = &account.coverage
        else {
            panic!("a layout the budget cut states what it could not keep");
        };
        assert_eq!(axis, "partition identities");
        assert_eq!((*attempted, *limit), (2, 1));
        assert!(account.rows.is_empty() && account.columns.is_empty() && account.cells.is_empty());
        // The lineage is the revision's own and survives a layout the budget
        // could not keep, because it was never read from the layout.
        assert!(account.ribbon.is_some());
    }

    #[test]
    fn a_section_the_walk_could_not_decide_stops_the_picture_with_its_own_reason() {
        let provenance = crate::PaimonEvidenceProvenance {
            kind: prisena_model::EvidenceProvenance::AccountDerived,
            producer: "test",
            version: "test",
            immutable_revision: None,
        };
        let coverage = crate::PaimonCollectionCoverage {
            status: crate::PaimonCollectionCoverageStatus::Unavailable,
            examined: 0,
            retained: 0,
            omitted: 0,
        };
        for section in [
            PaimonSectionSummary::Unavailable {
                total: 0,
                coverage: coverage.clone(),
                reason: "Open-time capture was unavailable".to_owned(),
                provenance: provenance.clone(),
            },
            PaimonSectionSummary::Conflict {
                total: 0,
                coverage: coverage.clone(),
                reason: "Open-time capture was unavailable".to_owned(),
                provenance: provenance.clone(),
            },
        ] {
            let Some(Refusal::Unavailable { reason }) = section_refusal(&section) else {
                panic!("a section the walk could not decide refuses the picture");
            };
            assert_eq!(reason, "Open-time capture was unavailable");
        }
        assert!(
            section_refusal(&PaimonSectionSummary::Available {
                total: 1,
                coverage,
                provenance,
            })
            .is_none()
        );
    }

    #[test]
    fn a_retained_reading_that_is_not_a_count_is_named_rather_than_zeroed() {
        assert_eq!(reading("4096", "data file size"), Ok(4_096));
        let error = reading("-1", "data file size")
            .expect_err("a negative reading is not a weight this picture can draw");
        assert!(error.contains("data file size"), "{error}");
        assert!(error.contains("\"-1\""), "{error}");
        assert!(reading("", "data file size").is_err());
        assert!(reading("1.5", "data file size").is_err());

        // A member that declares no count makes the total unknowable rather
        // than smaller.
        assert_eq!(
            sum_optional(Some(3), Some("4"), "physical records"),
            Ok(Some(7))
        );
        assert_eq!(sum_optional(Some(3), None, "physical records"), Ok(None));
        assert_eq!(sum_optional(None, Some("4"), "physical records"), Ok(None));
        assert!(sum_optional(Some(3), Some("x"), "physical records").is_err());
    }

    #[test]
    fn a_bucket_mode_is_published_under_the_word_its_identity_carries() {
        for mode in [
            PaimonBucketMode::Fixed,
            PaimonBucketMode::Dynamic,
            PaimonBucketMode::Unaware,
            PaimonBucketMode::Postpone,
        ] {
            assert_eq!(
                serde_json::to_value(mode).expect("a bucket mode serializes"),
                serde_json::Value::String(mode.word().to_owned()),
                "the identity's mode word must be the word the account page publishes"
            );
        }
    }

    #[tokio::test]
    async fn the_account_serializes_as_the_frontend_contract() {
        let session = open("partitioned_buckets").await;
        let account = target(&session);
        let json = serde_json::to_value(&account).expect("an account should serialize");

        assert_eq!(json["subject"]["kind"], "target");
        assert_eq!(json["rowKind"], "partition");
        assert_eq!(json["columnKind"], "bucket");
        assert_eq!(json["rowsNative"], true);
        assert_eq!(json["columnsNative"], true);
        assert_eq!(json["leafKind"], "dataFile");
        assert_eq!(json["recordWord"], "physicalRecords");
        assert_eq!(json["provenance"], "accountDerived");
        assert_eq!(json["coverage"]["kind"], "complete");
        assert_eq!(json["detail"], "folded");
        assert!(json.get("range").is_none());
        assert!(json["notes"].is_array());
        assert!(json.get("row_kind").is_none());
        assert!(json.get("record_word").is_none());

        let row = &json["rows"][0];
        assert_eq!(row["identity"]["kind"], "paimonPartition");
        assert_eq!(row["identity"]["label"], "region=east");
        assert!(row["identity"]["partitionReference"].is_string());
        assert!(row["folded"].is_null());
        assert!(row["load"]["records"].is_number());
        assert!(row["load"]["deleteRecords"].is_number());
        assert!(row["load"].get("delete_records").is_none());

        let cell = &json["cells"][0];
        assert_eq!(cell["identity"]["kind"], "paimonBucket");
        assert_eq!(cell["identity"]["mode"], "fixed");
        assert!(cell["identity"]["bucketId"].is_number());
        assert!(cell["identity"]["bucketCoordinateReference"].is_string());
        assert!(cell["flags"].is_array());

        let ribbon = &json["ribbon"][0];
        assert_eq!(ribbon["kind"], "snapshot");
        assert_eq!(ribbon["chain"], true);

        // A layer beneath the target echoes its own subject and carries no
        // lineage, which is what the strict decoder checks first.
        let coordinate = coordinates(&session)[0].clone();
        let layout = serde_json::to_value(ask(
            &session,
            QuickLookSubject::PaimonBucket {
                bucket_coordinate_reference: coordinate["bucketCoordinateReference"]
                    .as_str()
                    .unwrap()
                    .to_owned(),
            },
        ))
        .expect("a layout account should serialize");
        assert_eq!(layout["subject"]["kind"], "paimonBucket");
        assert_eq!(layout["columnKind"], "level");
        assert_eq!(layout["columnsNative"], false);
        assert!(layout["ribbon"].is_null());
    }

    #[tokio::test]
    async fn an_unpartitioned_table_prints_its_own_partition_row_verbatim() {
        let session = open("append_only").await;
        let account = target(&session);
        let partitions = page(&session, PaimonAccountPageKind::Partitions);
        let item = serde_json::to_value(&partitions.items[0]).unwrap();

        assert_eq!(account.rows.len(), 1);
        assert_eq!(
            account.rows[0].label,
            item["rawBinaryRow"]["previewHex"].as_str().unwrap(),
            "a partition with no typed values falls back to its own raw row"
        );
        assert_eq!(account.rows[0].short, account.rows[0].label);
    }
}
