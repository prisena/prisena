//! The Quick Look Account for one retained Delta subject (ADR-0087).
//!
//! A picture is a *projection*, never a read: everything below comes from the
//! log artifacts and the active-file inventory this Session already retained at
//! Open, so the module performs no stat, no open and no read and answers just
//! as well after the table has been committed to underneath it.
//!
//! One subject crosses anything. Delta partitions have a listing page and no
//! page of their own (ADR-0087, §9 of the landing plan), so the target is the
//! only picture and a row head is a head rather than a drill — which is also
//! why nothing here carries an identity: the contract has no Delta node to
//! open.
//!
//! The rows are the **partition tuples of the bound Version's active files**,
//! in the order the inventory first names them, which is a layer Delta actually
//! wrote. The columns are **size bands** over those files' declared sizes by the
//! shared band rule, which is this account's own reading of the files rather
//! than a layer of the format — what `columnsNative: false` says and what the
//! notes repeat.
//!
//! A cell weighs bytes and rows and states no delete count: an `add` action
//! declares neither, and a head may not carry a reading its cells lack. Which
//! files carry a Deletion Vector is a fact the picture states as a flag rather
//! than as a number, because the vector's own cardinality is a reading of the
//! file's page.

use std::collections::BTreeMap;

use prisena_model::CommandResult;
use prisena_model::quick_look::{
    AxisHead, NoteBook, Projection, QUICK_LOOK_MAX_LABEL_BYTES, QUICK_LOOK_MAX_LEAD_BYTES,
    QuickLookAccount, QuickLookAxisKind, QuickLookFlag, QuickLookLeafKind, QuickLookLoad,
    QuickLookRecordWord, QuickLookRequest, QuickLookRibbonHead, QuickLookRibbonHeadKind,
    QuickLookSubject, SourceCell, SourceRibbonMember, bounded_utf8, ribbon_members, size_band_of,
    size_bands,
};

use crate::{DeltaLogArtifact, DeltaLogArtifactKind, DeltaLogicalFile};

/// A table with no partition column still has to print something the reader can
/// point at, and its tuple is empty rather than absent.
const EMPTY_PARTITION_LABEL: &str = "()";

/// What the shared band rule names in this table's own words.
const BANDED_LEAVES: &str = "This Version's active files";

/// A column of size bands is a reading of the files, not a layer of the table.
const CLASSIFIED_COLUMNS: &str = "A column of size bands is this account's reading of the active files, not a layer Delta wrote.";

/// An `add` action declares bytes and rows and no delete count, on either axis.
const NO_DELETE_COUNT: &str = "An active file declares no delete count of its own, so this picture weighs bytes and rows; a Deletion Vector's cardinality is a fact of the file's page and is drawn here as a flag.";

/// The two collections one Delta picture is projected from.
///
/// Both the local and the caller-owned remote Bound Version hold exactly these,
/// so the projection is written once and each table hands it its own slices
/// rather than the module learning which of the two it is looking at.
#[derive(Clone, Copy)]
pub struct DeltaRetainedInventory<'a> {
    pub log_artifacts: &'a [DeltaLogArtifact],
    pub active_files: &'a [DeltaLogicalFile],
}

// ---------------------------------------------------------------------------
// Projection
// ---------------------------------------------------------------------------

/// Project one bounded Quick Look Account from a retained Delta Bound Version.
///
/// Pure: the arena was sealed at Open, so nothing here touches the table.
pub fn quick_look_account(
    inventory: DeltaRetainedInventory<'_>,
    request: &QuickLookRequest,
) -> CommandResult<QuickLookAccount> {
    match &request.subject {
        QuickLookSubject::Target { .. } => target_account(inventory, request),
        QuickLookSubject::ParquetRowGroup { .. } | QuickLookSubject::ParquetColumnChunk { .. } => {
            Err(
                "This subject is a Delta table, so a Parquet node needs the member file it belongs to before it has a Quick Look Account"
                    .to_string(),
            )
        }
        QuickLookSubject::OrcStripe { .. } | QuickLookSubject::OrcColumn { .. } => Err(
            "This subject is a Delta table, so it has no ORC node to draw a Quick Look Account for"
                .to_string(),
        ),
        QuickLookSubject::PaimonPartition { .. } | QuickLookSubject::PaimonBucket { .. } => Err(
            "This subject is a Delta table, so it has no Paimon node to draw a Quick Look Account for"
                .to_string(),
        ),
    }
}

/// Partition tuples × size bands, one cell per band of one partition.
fn target_account(
    inventory: DeltaRetainedInventory<'_>,
    request: &QuickLookRequest,
) -> CommandResult<QuickLookAccount> {
    let mut notes = NoteBook::default();
    let files = active_files(inventory.active_files)?;

    let bands = size_bands(
        files.iter().map(|file| file.bytes),
        BANDED_LEAVES,
        &mut notes,
    );
    let column_of: BTreeMap<u32, usize> = bands
        .iter()
        .enumerate()
        .flat_map(|(column, band)| (band.low..=band.high).map(move |index| (index, column)))
        .collect();

    // One row per distinct tuple, in the order the inventory first named it.
    let mut rows: Vec<String> = Vec::new();
    let mut row_of: BTreeMap<&str, usize> = BTreeMap::new();
    let mut cells: Vec<SourceCell> = Vec::new();
    for file in &files {
        let row = *row_of.entry(file.signature.as_str()).or_insert_with(|| {
            rows.push(file.label.clone());
            rows.len() - 1
        });
        let Some(column) = column_of.get(&size_band_of(file.bytes)).copied() else {
            continue;
        };
        cells.push(SourceCell {
            row,
            column,
            load: QuickLookLoad {
                bytes: file.bytes,
                records: file.records,
                delete_records: None,
                leaves: 1,
            },
            // Delta partitions have a listing page and no page of their own, so
            // no head and no cell here is an address (ADR-0087).
            identity: None,
            flags: if file.deletion_vector {
                vec![QuickLookFlag::DeletionVector]
            } else {
                Vec::new()
            },
            // An active file is this picture's leaf, so there is no
            // non-additive population beneath the crossing to state.
            nested: None,
        });
    }

    if files.is_empty() {
        notes.state(
            "This Version holds no active file, so the picture is empty rather than unknown."
                .to_string(),
        );
    } else {
        notes.state(CLASSIFIED_COLUMNS.to_string());
        notes.state(NO_DELETE_COUNT.to_string());
    }

    let row_heads = rows
        .iter()
        .enumerate()
        .map(|(ordinal, label)| AxisHead {
            // A partition tuple carries no reference of its own, so the row's
            // key is its position in this account's own first-seen order.
            key: format!("partition:{ordinal}"),
            short: short_label(label, &mut notes),
            label: notes.bounded(label.clone(), QUICK_LOOK_MAX_LABEL_BYTES),
            identity: None,
        })
        .collect::<Vec<_>>();
    let column_heads = bands
        .iter()
        .map(|band| {
            let label = band.label();
            AxisHead {
                key: format!("sizeBand:{}", band.lower()),
                short: notes.bounded(label.clone(), QUICK_LOOK_MAX_LABEL_BYTES),
                label: notes.bounded(label, QUICK_LOOK_MAX_LABEL_BYTES),
                // One band crossed with every partition is a classification,
                // not a node, so it opens nothing.
                identity: None,
            }
        })
        .collect::<Vec<_>>();

    Projection {
        row_kind: QuickLookAxisKind::Partition,
        column_kind: QuickLookAxisKind::SizeBand,
        rows_native: true,
        columns_native: false,
        leaf_kind: QuickLookLeafKind::File,
        record_word: QuickLookRecordWord::Rows,
        row_noun: "partition tuples",
        column_noun: "size bands",
        rows: row_heads,
        columns: column_heads,
        cells,
        // Both states of detail are the same subject, so both carry the
        // target's own lineage.
        ribbon: Some(delta_ribbon(inventory.log_artifacts, &mut notes)?),
    }
    .finish(request, notes)
}

// ---------------------------------------------------------------------------
// The row axis
// ---------------------------------------------------------------------------

/// One active file of the bound Version, read as this picture weighs it.
struct ActiveFile {
    /// The tuple's canonical signature, which carries the column names as well
    /// as the values: a table that renamed a partition column between commits
    /// writes two different tuples, and a row that merged them would be one
    /// partition drawn for two.
    signature: String,
    label: String,
    bytes: u64,
    records: Option<u64>,
    deletion_vector: bool,
}

fn active_files(retained: &[DeltaLogicalFile]) -> CommandResult<Vec<ActiveFile>> {
    let mut files = Vec::with_capacity(retained.len());
    for file in retained {
        let values = partition_values(file);
        files.push(ActiveFile {
            signature: signature(&values),
            label: partition_label(&values),
            bytes: reading(file.declared_bytes.as_str(), "declared file bytes")?,
            // One file that recorded no statistics makes the total unknowable
            // rather than smaller, which the shared margin then carries up
            // through both axes.
            records: match file.num_records.as_ref() {
                Some(value) => Some(reading(value.as_str(), "declared record count")?),
                None => None,
            },
            deletion_vector: file.deletion_vector.is_some(),
        });
    }
    Ok(files)
}

/// The tuple's own values, in the order the retained `partitionValues` object
/// states them — which is the order Open sorted them into, so two files of one
/// partition always print one label.
fn partition_values(file: &DeltaLogicalFile) -> Vec<(&str, Option<&str>)> {
    let Some(values) = file.partition_values.as_object() else {
        return Vec::new();
    };
    values
        .iter()
        .map(|(column, value)| (column.as_str(), value.as_str()))
        .collect()
}

/// `col=value / col=value`, with `NULL` for a null and `()` for a table with no
/// partition column, exactly as the other table formats print a tuple.
fn partition_label(values: &[(&str, Option<&str>)]) -> String {
    if values.is_empty() {
        return EMPTY_PARTITION_LABEL.to_string();
    }
    values
        .iter()
        .map(|(column, value)| format!("{column}={}", value.unwrap_or("NULL")))
        .collect::<Vec<_>>()
        .join(" / ")
}

fn signature(values: &[(&str, Option<&str>)]) -> String {
    let mut signature = String::new();
    for (column, value) in values {
        signature.push_str(column);
        signature.push('\u{1f}');
        match value {
            Some(value) => signature.push_str(value),
            // A null and the literal text "NULL" are two different tuples, so
            // the signature keeps them apart even though the label cannot.
            None => signature.push('\u{0}'),
        }
        signature.push('\u{1e}');
    }
    signature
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

// ---------------------------------------------------------------------------
// Ribbon
// ---------------------------------------------------------------------------

/// The log's own lineage: the `_last_checkpoint` pointer, then the checkpoint
/// parts it names, then the JSON commits this Version stands on.
///
/// Metadata never shares the data scale. A head's bytes are the bytes of the
/// artifacts it stands for, and the bar a member draws is measured inside its
/// own head, so a two-kilobyte commit is never drawn against a gigabyte of data
/// files.
fn delta_ribbon(
    artifacts: &[DeltaLogArtifact],
    notes: &mut NoteBook,
) -> CommandResult<Vec<QuickLookRibbonHead>> {
    let mut heads = Vec::new();
    // The pointer is one artifact rather than a group, so it is drawn joined to
    // the checkpoint it names rather than as a chip with one member.
    if let Some(pointer) = artifacts
        .iter()
        .find(|artifact| artifact.kind == DeltaLogArtifactKind::LastCheckpoint)
    {
        heads.push(QuickLookRibbonHead {
            key: "pointer".to_string(),
            kind: QuickLookRibbonHeadKind::Pointer,
            label: evidence(
                file_name(&pointer.path),
                "pointer",
                QUICK_LOOK_MAX_LABEL_BYTES,
            ),
            lead: Some(lead("_last_checkpoint".to_string())),
            bytes: reading(pointer.observed_bytes.as_str(), "log artifact bytes")?,
            members: Vec::new(),
            chain: true,
        });
    }
    for (key, kind, artifact_kind, label, noun) in [
        (
            "checkpointGroup",
            QuickLookRibbonHeadKind::CheckpointGroup,
            DeltaLogArtifactKind::Checkpoint,
            "Checkpoints",
            "checkpoint parts",
        ),
        (
            "commitGroup",
            QuickLookRibbonHeadKind::CommitGroup,
            DeltaLogArtifactKind::JsonCommit,
            "Commits",
            "commits",
        ),
    ] {
        let declared: Vec<&DeltaLogArtifact> = artifacts
            .iter()
            .filter(|artifact| artifact.kind == artifact_kind)
            .collect();
        if declared.is_empty() {
            continue;
        }
        let mut members = Vec::with_capacity(declared.len());
        let mut bytes = 0_u64;
        for artifact in &declared {
            let observed = reading(artifact.observed_bytes.as_str(), "log artifact bytes")?;
            bytes = bytes.saturating_add(observed);
            members.push(SourceRibbonMember {
                key: artifact.reference.clone(),
                label: evidence(
                    file_name(&artifact.path),
                    "log artifact",
                    QUICK_LOOK_MAX_LABEL_BYTES,
                ),
                lead: artifact.version.as_ref().map_or_else(
                    || "no version".to_string(),
                    |value| format!("v{}", value.as_str()),
                ),
                bytes: observed,
            });
        }
        heads.push(QuickLookRibbonHead {
            key: key.to_string(),
            kind,
            label: label.to_string(),
            lead: Some(lead(format!("{} {noun}", declared.len()))),
            bytes,
            members: ribbon_members(members.into_iter(), notes),
            chain: false,
        });
    }
    Ok(heads)
}

/// The artifact's own name, which is the part of a path a reader reads.
fn file_name(path: &str) -> String {
    path.rsplit(['/', '\\']).next().unwrap_or(path).to_string()
}

/// A ribbon lead is verbatim evidence, bounded in the unit the contract states.
fn lead(value: String) -> String {
    bounded_utf8(value, QUICK_LOOK_MAX_LEAD_BYTES)
}

/// One verbatim field the contract requires to be present, with the artifact's
/// own word in place of an empty one.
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

/// One retained decimal reading, parsed or named.
///
/// The arena stores its counts as decimal strings so a reading larger than the
/// wire's safe integer stays exact. A string that is not a count is a projection
/// reading evidence it does not understand, which is worth a message rather than
/// a silent zero.
fn reading(value: &str, what: &str) -> CommandResult<u64> {
    value.parse::<u64>().map_err(|_| {
        format!("Retained Delta {what} \"{value}\" is not a count this picture can weigh")
    })
}

#[cfg(test)]
mod tests {
    use prisena_model::quick_look::QuickLookDetail;

    use super::*;
    use crate::{DeltaExactLocalOpen, DeltaOpenError, DeltaOpenLimits, open_exact_local};
    use prisena_model::quick_look::{
        QUICK_LOOK_FOLDED_MAX_CELLS, QUICK_LOOK_MAX_LABEL_BYTES, QUICK_LOOK_MAX_RIBBON_HEADS,
        QUICK_LOOK_MAX_RIBBON_MEMBERS, QuickLookCoverage, QuickLookProvenance, margin,
    };
    use std::path::PathBuf;

    /// The one active file of `table-with-dv-small` carries a Deletion Vector,
    /// and its table declares no partition column.
    const DELETION_VECTOR: (&str, u64) = ("table-with-dv-small", 1);
    /// Two partitions, written under column mapping, so the log records the
    /// tuple under the physical column name.
    const PARTITIONED: (&str, u64) = ("table_with_column_mapping", 0);
    /// Eleven active files, one V1 checkpoint and a `_last_checkpoint`, which is
    /// the only tracked fixture that draws the whole lineage.
    const CHECKPOINTED: (&str, u64) = ("simple_table_with_checkpoint", 10);

    fn fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../test-data/delta")
            .join(name)
    }

    async fn open((name, version): (&str, u64)) -> crate::DeltaBoundTable {
        open_exact_local(DeltaExactLocalOpen::new(fixture(name), version))
            .await
            .expect("the tracked fixture should open")
    }

    fn ask(table: &crate::DeltaBoundTable, request: QuickLookRequest) -> QuickLookAccount {
        quick_look_account(table.quick_look_inventory(), &request)
            .expect("the account should project")
    }

    fn target(table: &crate::DeltaBoundTable) -> QuickLookAccount {
        ask(
            table,
            QuickLookRequest {
                subject: QuickLookSubject::target(),
                detail: QuickLookDetail::Folded,
            },
        )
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

    #[tokio::test]
    async fn a_target_account_crosses_active_partition_tuples_with_size_bands() {
        let table = open(PARTITIONED).await;
        let account = target(&table);
        let retained: Vec<serde_json::Value> = table
            .quick_look_inventory()
            .active_files
            .iter()
            .map(|file| serde_json::to_value(file).expect("an active file serializes"))
            .collect();

        assert_eq!(account.row_kind, QuickLookAxisKind::Partition);
        assert_eq!(account.column_kind, QuickLookAxisKind::SizeBand);
        assert!(
            account.rows_native,
            "a partition tuple is a layer Delta wrote"
        );
        assert!(
            !account.columns_native,
            "a column of size bands is a reading of the files, not a layer Delta wrote"
        );
        assert_eq!(account.leaf_kind, QuickLookLeafKind::File);
        assert_eq!(account.record_word, QuickLookRecordWord::Rows);
        assert_eq!(account.provenance, QuickLookProvenance::AccountDerived);
        assert_eq!(account.detail, QuickLookDetail::Folded);
        assert!(
            account.notes.iter().any(|note| note == CLASSIFIED_COLUMNS)
                && account.notes.iter().any(|note| note == NO_DELETE_COUNT),
            "{:?}",
            account.notes
        );

        // The label is the tuple the log recorded, verbatim: under column
        // mapping that is the physical column name, which is what the Active
        // Files page prints too.
        assert_eq!(account.rows.len(), 2);
        assert_eq!(account.rows[0].key, "partition:0");
        for (row, file) in account.rows.iter().zip(&retained) {
            let values = file["partitionValues"]
                .as_object()
                .expect("an active file records its tuple");
            assert_eq!(
                row.label,
                values
                    .iter()
                    .map(|(column, value)| format!("{column}={}", value.as_str().unwrap_or("NULL")))
                    .collect::<Vec<_>>()
                    .join(" / ")
            );
            assert!(
                row.identity.is_none() && row.folded.is_none(),
                "a Delta partition has a listing page and no page of its own, so it opens nothing"
            );
        }
        assert_eq!(
            account
                .columns
                .iter()
                .map(|head| head.label.as_str())
                .collect::<Vec<_>>(),
            vec!["< 1 KiB"],
            "both files fall in the first band, and an unoccupied band is omitted"
        );
        assert_eq!(account.columns[0].key, "sizeBand:0");
        assert!(account.columns.iter().all(|head| head.identity.is_none()));

        assert_eq!(account.cells.len(), retained.len());
        for (cell, file) in account.cells.iter().zip(&retained) {
            assert_eq!(cell.load.bytes.to_string(), file["declaredBytes"]);
            assert_eq!(
                cell.load
                    .records
                    .expect("this fixture records statistics")
                    .to_string(),
                file["numRecords"]
            );
            assert_eq!(cell.load.delete_records, None);
            assert_eq!(cell.load.leaves, 1);
            assert!(cell.identity.is_none() && cell.flags.is_empty());
        }
        assert_eq!(account.coverage_leaves(), Some(2));
        assert!(account.cells.len() <= QUICK_LOOK_FOLDED_MAX_CELLS);
        assert_margins_reconcile(&account);
    }

    #[tokio::test]
    async fn a_deletion_vector_declaration_flags_the_cell_that_carries_one() {
        let table = open(DELETION_VECTOR).await;
        let account = target(&table);

        assert!(
            table
                .quick_look_inventory()
                .active_files
                .iter()
                .all(|file| file.deletion_vector.is_some()),
            "this fixture re-added its one file with a Deletion Vector"
        );
        assert_eq!(
            account
                .rows
                .iter()
                .map(|head| head.label.as_str())
                .collect::<Vec<_>>(),
            vec![EMPTY_PARTITION_LABEL],
            "a table with no partition column prints its own empty tuple"
        );
        assert_eq!(account.cells.len(), 1);
        assert_eq!(account.cells[0].flags, vec![QuickLookFlag::DeletionVector]);
        assert_margins_reconcile(&account);

        // The flag is a reading of the file's own declaration, so a version
        // that declares none carries none.
        let plain = open(PARTITIONED).await;
        assert!(
            target(&plain)
                .cells
                .iter()
                .all(|cell| cell.flags.is_empty())
        );
    }

    #[tokio::test]
    async fn a_target_account_carries_the_logs_own_lineage() {
        let table = open(CHECKPOINTED).await;
        let account = target(&table);
        let ribbon = account
            .ribbon
            .clone()
            .expect("a target carries its own lineage");
        let artifacts = table.quick_look_inventory().log_artifacts;

        assert!(ribbon.len() <= QUICK_LOOK_MAX_RIBBON_HEADS);
        assert_eq!(
            ribbon.iter().map(|head| head.kind).collect::<Vec<_>>(),
            vec![
                QuickLookRibbonHeadKind::Pointer,
                QuickLookRibbonHeadKind::CheckpointGroup,
                QuickLookRibbonHeadKind::CommitGroup,
            ]
        );
        assert!(
            ribbon[0].chain && ribbon[0].members.is_empty(),
            "the pointer is one artifact, drawn joined to the checkpoint it names"
        );
        assert_eq!(ribbon[0].label, "_last_checkpoint");
        assert_eq!(
            ribbon[0].bytes.to_string(),
            artifacts
                .iter()
                .find(|artifact| artifact.kind == DeltaLogArtifactKind::LastCheckpoint)
                .expect("this fixture writes a pointer")
                .observed_bytes
                .as_str()
        );

        for (head, kind) in [
            (&ribbon[1], DeltaLogArtifactKind::Checkpoint),
            (&ribbon[2], DeltaLogArtifactKind::JsonCommit),
        ] {
            let declared: Vec<&DeltaLogArtifact> = artifacts
                .iter()
                .filter(|artifact| artifact.kind == kind)
                .collect();
            assert!(!declared.is_empty() && !head.chain);
            assert!(head.members.len() <= QUICK_LOOK_MAX_RIBBON_MEMBERS);
            assert_eq!(
                head.bytes,
                declared
                    .iter()
                    .map(|artifact| artifact
                        .observed_bytes
                        .as_str()
                        .parse::<u64>()
                        .expect("a retained byte count is canonical decimal"))
                    .sum::<u64>(),
                "a head weighs every artifact it stands for"
            );
            for (member, artifact) in head.members.iter().zip(&declared) {
                assert_eq!(member.key, artifact.reference);
                assert_eq!(
                    member.lead,
                    format!(
                        "v{}",
                        artifact
                            .version
                            .as_ref()
                            .expect("a versioned artifact")
                            .as_str()
                    )
                );
                assert!(member.identity.is_none() && member.folded.is_none());
            }
        }

        // A version with no checkpoint has no pointer and no checkpoint group;
        // the lineage states what the log holds rather than an empty chip.
        let plain = target(&open(DELETION_VECTOR).await)
            .ribbon
            .expect("a target carries its own lineage");
        assert_eq!(
            plain.iter().map(|head| head.kind).collect::<Vec<_>>(),
            vec![QuickLookRibbonHeadKind::CommitGroup]
        );
    }

    /// The folded picture is `complete` for every retained Delta Session,
    /// because Open rejects a log, action or active-file population past its
    /// budget (`DeltaOpenError::BoundExceeded`) instead of publishing a prefix,
    /// and a folded axis of any length is drawn rather than refused — so
    /// `unavailable` is unreachable here and `notRetained` can only come from
    /// the `all` state's own bounds. A Version with no active file is an empty
    /// reading rather than a failed one.
    #[tokio::test]
    async fn a_version_that_published_at_all_retains_every_active_file_it_holds() {
        let table = open(CHECKPOINTED).await;
        let account = target(&table);
        assert!(matches!(
            account.coverage,
            QuickLookCoverage::Complete { leaves: 11 }
        ));
        assert_eq!(
            account.cells[0].load.records, None,
            "a file that recorded no statistics makes the total unknowable rather than smaller"
        );
        assert_margins_reconcile(&account);

        let (name, version) = CHECKPOINTED;
        let narrowed = open_exact_local(DeltaExactLocalOpen {
            table_root: fixture(name),
            version,
            limits: DeltaOpenLimits {
                active_files: 1,
                ..DeltaOpenLimits::default()
            },
        })
        .await;
        let Err(DeltaOpenError::BoundExceeded { scope, .. }) = narrowed else {
            panic!(
                "an active-file budget below the Version's own count rejects Open rather than capping it"
            );
        };
        assert_eq!(scope, "active files");

        // An empty picture is a reading: the account still names its axes and
        // says why it drew nothing.
        let empty = quick_look_account(
            DeltaRetainedInventory {
                log_artifacts: &[],
                active_files: &[],
            },
            &QuickLookRequest {
                subject: QuickLookSubject::target(),
                detail: QuickLookDetail::Folded,
            },
        )
        .expect("an empty inventory is a reading, not a failure");
        assert_eq!(empty.coverage_leaves(), Some(0));
        assert!(empty.rows.is_empty() && empty.columns.is_empty() && empty.cells.is_empty());
        assert!(
            empty
                .notes
                .iter()
                .any(|note| note.contains("no active file")),
            "{:?}",
            empty.notes
        );
        assert!(
            empty.ribbon.is_some_and(|heads| heads.is_empty()),
            "a target always carries a ribbon, even when the log it stands on retained nothing"
        );
    }

    #[tokio::test]
    async fn a_subject_this_format_does_not_own_is_rejected_rather_than_drawn() {
        let table = open(PARTITIONED).await;
        for (foreign, expected) in [
            (
                QuickLookSubject::ParquetRowGroup { row_group: 0 },
                "member file it belongs to",
            ),
            (
                QuickLookSubject::OrcColumn {
                    stripe: 0,
                    column: 0,
                },
                "no ORC node",
            ),
            (
                QuickLookSubject::PaimonPartition {
                    partition_reference: "paimon-partition-1".to_string(),
                },
                "no Paimon node",
            ),
        ] {
            let error = quick_look_account(
                table.quick_look_inventory(),
                &QuickLookRequest {
                    subject: foreign,
                    detail: QuickLookDetail::Folded,
                },
            )
            .expect_err("a subject of another format is rejected, not answered");
            assert!(error.contains("Delta table"), "{error}");
            assert!(error.contains(expected), "{error}");
        }
    }

    /// The `all` state elides nothing. No tracked Version writes more than 24
    /// partition tuples, so the folded picture already draws every member; what
    /// this proves is that asking for all of it changes the state the account
    /// echoes and nothing else it publishes.
    #[tokio::test]
    async fn the_all_state_draws_the_same_inventory_with_nothing_elided() {
        let table = open(PARTITIONED).await;
        let folded = target(&table);
        let all = ask(
            &table,
            QuickLookRequest {
                subject: QuickLookSubject::target(),
                detail: QuickLookDetail::All,
            },
        );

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
    }

    /// The arena stores its counts as decimal strings so a reading larger than
    /// the wire's safe integer stays exact; one that is not a count is named
    /// rather than silently weighed as zero.
    #[test]
    fn a_retained_reading_that_is_not_a_count_is_named_rather_than_zeroed() {
        assert_eq!(reading("4096", "declared file bytes"), Ok(4_096));
        let error = reading("-1", "declared file bytes")
            .expect_err("a negative reading is not a weight this picture can draw");
        assert!(error.contains("Delta declared file bytes"), "{error}");
        assert!(error.contains("\"-1\""), "{error}");
        assert!(reading("", "declared record count").is_err());
        assert!(reading("1.5", "declared record count").is_err());
    }

    #[tokio::test]
    async fn the_account_serializes_as_the_frontend_contract() {
        let table = open(CHECKPOINTED).await;
        let json = serde_json::to_value(target(&table)).expect("an account should serialize");

        assert_eq!(json["subject"]["kind"], "target");
        assert_eq!(json["rowKind"], "partition");
        assert_eq!(json["columnKind"], "sizeBand");
        assert_eq!(json["rowsNative"], true);
        assert_eq!(json["columnsNative"], false);
        assert_eq!(json["leafKind"], "file");
        assert_eq!(json["recordWord"], "rows");
        assert_eq!(json["provenance"], "accountDerived");
        assert_eq!(json["coverage"]["kind"], "complete");
        assert_eq!(json["detail"], "folded");
        assert!(json.get("range").is_none());
        assert!(json["notes"].is_array());
        assert!(json.get("row_kind").is_none());
        assert!(json.get("record_word").is_none());

        let row = &json["rows"][0];
        assert!(
            row["identity"].is_null(),
            "the contract carries no Delta identity, so every head and cell opens nothing"
        );
        assert!(row["folded"].is_null());
        assert!(row["load"].get("records").is_some() && row["load"]["records"].is_null());
        assert!(row["load"]["deleteRecords"].is_null());
        assert!(row["load"].get("delete_records").is_none());
        assert!(json["cells"][0]["load"]["leaves"].is_number());
        assert!(
            json["cells"][0]["flags"]
                .as_array()
                .expect("flags")
                .is_empty()
        );

        let ribbon = json["ribbon"].as_array().expect("a ribbon is a list");
        assert_eq!(ribbon[0]["kind"], "pointer");
        assert_eq!(ribbon[0]["chain"], true);
        assert_eq!(ribbon[1]["kind"], "checkpointGroup");
        assert_eq!(ribbon[2]["kind"], "commitGroup");
        assert_eq!(ribbon[2]["chain"], false);
        assert!(ribbon[2]["members"][0]["identity"].is_null());

        // A version's flags reach the wire under the word the decoder knows.
        let flagged = serde_json::to_value(target(&open(DELETION_VECTOR).await))
            .expect("an account should serialize");
        assert_eq!(flagged["cells"][0]["flags"][0], "deletionVector");

        // Every label the account publishes stays inside the contract's byte
        // bound, which the strict decoder checks before it draws anything.
        for head in json["rows"]
            .as_array()
            .expect("rows")
            .iter()
            .chain(json["columns"].as_array().expect("columns"))
        {
            for field in ["label", "short"] {
                let text = head[field].as_str().expect("a head names itself");
                assert!(!text.is_empty());
                assert!(text.len() <= QUICK_LOOK_MAX_LABEL_BYTES);
            }
        }
    }
}
