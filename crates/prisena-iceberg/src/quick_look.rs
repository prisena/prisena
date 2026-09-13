//! The Quick Look Account for one retained Iceberg subject (ADR-0087).
//!
//! A picture is a *projection*, never a read: everything below comes from the
//! manifest entries, file identities and metadata artifacts this Session
//! already retained at Open, so the module performs no stat, no open and no
//! read and answers just as well after the table has been committed to
//! underneath it.
//!
//! One subject crosses anything. Iceberg partitions have a listing page and no
//! page of their own (ADR-0087, §9 of the landing plan), so the target is the
//! only picture and a row head is a head rather than a drill — which is also
//! why nothing here carries an identity: the contract has no Iceberg node to
//! open.
//!
//! The rows are the **partition tuples of the bound Snapshot's live files**, in
//! the order the manifest entries first name them, which is a layer Iceberg
//! actually wrote. The columns are **file classes**: the size bands of the live
//! data files by the shared band rule, then one `delete files` class when the
//! Snapshot carries any. That axis is this account's own reading of the files
//! rather than a layer of the format, which is what `columnsNative: false` says
//! and what the notes repeat.
//!
//! A delete file's `record_count` counts deleted rows and not rows of the
//! table, so it is weighed as `deleteRecords` and the class states no `records`
//! at all. The shared null-preserving margin then makes a partition holding a
//! delete file state no row total, which is the honest reading: this picture
//! cannot say how many rows survive a delete file it never opened.

use std::collections::BTreeMap;

use prisena_model::CommandResult;
use prisena_model::quick_look::{
    AxisHead, NoteBook, Projection, QUICK_LOOK_MAX_LABEL_BYTES, QUICK_LOOK_MAX_LEAD_BYTES,
    QuickLookAccount, QuickLookAxisKind, QuickLookFlag, QuickLookLeafKind, QuickLookLoad,
    QuickLookRecordWord, QuickLookRequest, QuickLookRibbonHead, QuickLookRibbonHeadKind,
    QuickLookSubject, SizeBand, SourceCell, SourceRibbonMember, bounded_utf8, ribbon_members,
    size_band_of, size_bands,
};

use crate::{
    IcebergArena, IcebergManifestEntry, IcebergPartitionValue, IcebergTable, IcebergTypedValue,
};

/// A partition with no fields still has to print something the reader can point
/// at, and an unpartitioned table's tuple is empty rather than absent.
const EMPTY_PARTITION_LABEL: &str = "()";

/// The content word the manifest entry and the file identity both publish for a
/// data file; everything else is a delete file.
const DATA_CONTENT: &str = "data";

/// What the shared band rule names in this table's own words.
const BANDED_LEAVES: &str = "This Snapshot's live data files";

/// A column of file classes is a reading of the files, not a layer of the
/// table.
const CLASSIFIED_COLUMNS: &str = "A column of file classes is this account's reading of the live files — power-of-two size bands and, when the Snapshot carries any, its delete files — not a layer Iceberg wrote.";

/// One delete file declares deleted rows and not rows of the table, which is
/// why its class weighs deletes and states no row count.
const DELETE_CLASS_NOTE: &str = "A delete file's record count is deleted rows, so the delete class weighs deletes and states no rows of its own.";

// ---------------------------------------------------------------------------
// Projection
// ---------------------------------------------------------------------------

/// Project one bounded Quick Look Account from a retained Iceberg table.
///
/// Pure: the arena was sealed at Open, so nothing here touches the table.
pub fn quick_look_account(
    table: &IcebergTable,
    request: &QuickLookRequest,
) -> CommandResult<QuickLookAccount> {
    match &request.subject {
        QuickLookSubject::Target { .. } => target_account(&table.arena, request),
        QuickLookSubject::ParquetRowGroup { .. } | QuickLookSubject::ParquetColumnChunk { .. } => {
            Err(
                "This subject is an Iceberg table, so a Parquet node needs the member file it belongs to before it has a Quick Look Account"
                    .to_string(),
            )
        }
        QuickLookSubject::OrcStripe { .. } | QuickLookSubject::OrcColumn { .. } => Err(
            "This subject is an Iceberg table, so it has no ORC node to draw a Quick Look Account for"
                .to_string(),
        ),
        QuickLookSubject::PaimonPartition { .. } | QuickLookSubject::PaimonBucket { .. } => Err(
            "This subject is an Iceberg table, so it has no Paimon node to draw a Quick Look Account for"
                .to_string(),
        ),
    }
}

/// Partition tuples × file classes, one cell per class of one partition.
fn target_account(
    arena: &IcebergArena,
    request: &QuickLookRequest,
) -> CommandResult<QuickLookAccount> {
    let mut notes = NoteBook::default();
    let files = live_files(arena)?;

    // The bands are read from the live *data* files alone: a delete file stands
    // in its own class whatever it weighs, so banding it too would put one file
    // in two columns or spend a size column on a population the axis already
    // separated.
    let bands = size_bands(
        files
            .iter()
            .filter(|file| file.is_data)
            .map(|file| file.bytes),
        BANDED_LEAVES,
        &mut notes,
    );
    let deletes = files.iter().any(|file| !file.is_data);
    let classes = FileClasses { bands, deletes };

    // One row per distinct tuple, in the order the entries first named it.
    let mut rows: Vec<String> = Vec::new();
    let mut row_of: BTreeMap<&str, usize> = BTreeMap::new();
    let mut cells: Vec<SourceCell> = Vec::new();
    for file in &files {
        let row = *row_of.entry(file.signature.as_str()).or_insert_with(|| {
            rows.push(file.label.clone());
            rows.len() - 1
        });
        let column = classes.column_of(file);
        cells.push(SourceCell {
            row,
            column,
            load: if file.is_data {
                QuickLookLoad {
                    bytes: file.bytes,
                    records: Some(file.records),
                    // A data file declares no deletes at all, which is a known
                    // zero rather than an unknown: the Snapshot's deletes live
                    // in its delete files and are weighed in their own class.
                    delete_records: Some(0),
                    leaves: 1,
                }
            } else {
                QuickLookLoad {
                    bytes: file.bytes,
                    records: None,
                    delete_records: Some(file.records),
                    leaves: 1,
                }
            },
            // Iceberg partitions have a listing page and no page of their own,
            // so no head and no cell here is an address (ADR-0087).
            identity: None,
            flags: if file.is_data {
                Vec::new()
            } else {
                vec![QuickLookFlag::DeleteFile]
            },
            // A live file is this picture's leaf, so there is no non-additive
            // population beneath the crossing to state.
            nested: None,
        });
    }

    if files.is_empty() {
        notes.state(
            "This Snapshot holds no live data or delete file, so the picture is empty rather than unknown."
                .to_string(),
        );
    } else {
        notes.state(CLASSIFIED_COLUMNS.to_string());
        if deletes {
            notes.state(DELETE_CLASS_NOTE.to_string());
        }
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
    let column_heads = classes.heads(&mut notes);

    Projection {
        row_kind: QuickLookAxisKind::Partition,
        column_kind: QuickLookAxisKind::FileClass,
        rows_native: true,
        columns_native: false,
        leaf_kind: QuickLookLeafKind::File,
        record_word: QuickLookRecordWord::Rows,
        row_noun: "partition tuples",
        column_noun: "file classes",
        rows: row_heads,
        columns: column_heads,
        cells,
        // Both states of detail are the same subject, so both carry the
        // target's own lineage.
        ribbon: Some(iceberg_ribbon(arena, &mut notes)?),
    }
    .finish(request, notes)
}

// ---------------------------------------------------------------------------
// The axes
// ---------------------------------------------------------------------------

/// One column axis: the size bands of the live data files, then the one delete
/// class the Snapshot's delete files stand in.
struct FileClasses {
    bands: Vec<SizeBand>,
    deletes: bool,
}

impl FileClasses {
    /// Which column draws one live file.
    ///
    /// A data file whose band the axis somehow left out would be evidence the
    /// band rule and the file inventory disagreed, which cannot happen: the
    /// bands are computed from these same sizes. It is placed in the last size
    /// column rather than dropped, because a picture that silently loses a file
    /// is worse than one that draws it a column early, and the margins would
    /// stop reconciling either way.
    fn column_of(&self, file: &LiveFile) -> usize {
        if !file.is_data {
            return self.bands.len();
        }
        let band = size_band_of(file.bytes);
        self.bands
            .iter()
            .position(|column| column.holds(band))
            .unwrap_or_else(|| self.bands.len().saturating_sub(1))
    }

    fn heads(&self, notes: &mut NoteBook) -> Vec<AxisHead> {
        let mut heads = self
            .bands
            .iter()
            .map(|band| {
                let label = band.label();
                AxisHead {
                    key: format!("fileClass:size:{}", band.lower()),
                    short: notes.bounded(label.clone(), QUICK_LOOK_MAX_LABEL_BYTES),
                    label: notes.bounded(label, QUICK_LOOK_MAX_LABEL_BYTES),
                    // A class crossed with every partition is a classification,
                    // not a node.
                    identity: None,
                }
            })
            .collect::<Vec<_>>();
        if self.deletes {
            heads.push(AxisHead {
                key: "fileClass:deleteFiles".to_string(),
                label: "delete files".to_string(),
                short: "deletes".to_string(),
                identity: None,
            });
        }
        heads
    }
}

/// One live member file of the bound Snapshot, read once however many manifest
/// entries name it.
struct LiveFile {
    /// The tuple's canonical signature, which carries the field id and the
    /// typed kind as well as the text: two different typed values can print the
    /// same characters, and a row that merged them would be one partition
    /// drawn for two.
    signature: String,
    label: String,
    is_data: bool,
    bytes: u64,
    records: u64,
}

/// Every file the bound Snapshot still counts as live, in the order the
/// retained manifest entries first name it.
///
/// The numbers come from the file identity rather than from the entry, because
/// the identity is the file: Open rejects a Snapshot whose occurrences declare
/// two different sizes for one path (`ConflictingIdentity`), so the identity's
/// own declaration is the one reading every occurrence agreed on. The partition
/// tuple comes from the entry, which is where Iceberg writes it.
fn live_files(arena: &IcebergArena) -> CommandResult<Vec<LiveFile>> {
    let live: BTreeMap<&str, &crate::IdentityArena> = arena
        .identities
        .iter()
        .filter(|identity| identity.is_active())
        .map(|identity| (identity.evidence.file_identity_ref.as_str(), identity))
        .collect();
    let mut drawn: BTreeMap<&str, ()> = BTreeMap::new();
    let mut files = Vec::new();
    for entry in &arena.entries {
        let Some(identity) = live.get(entry.file_identity_ref.as_str()) else {
            continue;
        };
        if drawn.insert(entry.file_identity_ref.as_str(), ()).is_some() {
            continue;
        }
        files.push(LiveFile {
            signature: partition_signature(&entry.partition),
            label: partition_label(entry),
            is_data: identity.evidence.content == DATA_CONTENT,
            bytes: reading(&identity.evidence.file_size_in_bytes, "file size in bytes")?,
            records: reading(&identity.evidence.record_count, "file record count")?,
        });
    }
    Ok(files)
}

/// The tuple's own verbatim display string: `field=VALUE / field=VALUE`.
///
/// A null is `NULL` and an empty tuple is `()`, exactly as an unpartitioned
/// Paimon table prints, so one reader reads one grammar across the table
/// formats. The two spec-level bounds Iceberg can record instead of a value are
/// stated in their own words rather than translated, because a head label is
/// verbatim evidence.
fn partition_label(entry: &IcebergManifestEntry) -> String {
    if entry.partition.is_empty() {
        return EMPTY_PARTITION_LABEL.to_string();
    }
    entry
        .partition
        .iter()
        .map(|value| format!("{}={}", value.name, typed_text(&value.value)))
        .collect::<Vec<_>>()
        .join(" / ")
}

fn typed_text(value: &IcebergTypedValue) -> String {
    match value {
        IcebergTypedValue::Null => "NULL".to_string(),
        IcebergTypedValue::Boolean(value) => value.to_string(),
        IcebergTypedValue::Decimal(value)
        | IcebergTypedValue::Float(value)
        | IcebergTypedValue::Text(value)
        | IcebergTypedValue::BinaryBase64(value)
        | IcebergTypedValue::Unsupported(value) => value.clone(),
        IcebergTypedValue::AboveMax => "ABOVE_MAX".to_string(),
        IcebergTypedValue::BelowMin => "BELOW_MIN".to_string(),
    }
}

fn partition_signature(values: &[IcebergPartitionValue]) -> String {
    let mut signature = String::new();
    for value in values {
        signature.push_str(&value.field_id.to_string());
        signature.push('\u{1f}');
        signature.push_str(typed_kind(&value.value));
        signature.push('\u{1f}');
        signature.push_str(&typed_text(&value.value));
        signature.push('\u{1e}');
    }
    signature
}

const fn typed_kind(value: &IcebergTypedValue) -> &'static str {
    match value {
        IcebergTypedValue::Null => "null",
        IcebergTypedValue::Boolean(_) => "boolean",
        IcebergTypedValue::Decimal(_) => "decimal",
        IcebergTypedValue::Float(_) => "float",
        IcebergTypedValue::Text(_) => "text",
        IcebergTypedValue::BinaryBase64(_) => "binaryBase64",
        IcebergTypedValue::AboveMax => "aboveMax",
        IcebergTypedValue::BelowMin => "belowMin",
        IcebergTypedValue::Unsupported(_) => "unsupported",
    }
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

/// The table's own metadata lineage: the current metadata JSON, then the bound
/// Snapshot's manifest list with its Manifests as members.
///
/// Metadata never shares the data scale. A head's bytes are the bytes of the
/// artifacts it stands for, and the bar a member draws is measured inside its
/// own head, so a two-kilobyte Manifest is never drawn against a gigabyte of
/// data files.
fn iceberg_ribbon(
    arena: &IcebergArena,
    notes: &mut NoteBook,
) -> CommandResult<Vec<QuickLookRibbonHead>> {
    let snapshot = &arena.overview.bound_snapshot;
    let mut heads = vec![QuickLookRibbonHead {
        key: "tableMetadata".to_string(),
        kind: QuickLookRibbonHeadKind::TableMetadata,
        label: evidence(
            file_name(&arena.overview.metadata_location),
            "metadata JSON",
            QUICK_LOOK_MAX_LABEL_BYTES,
        ),
        lead: Some(lead(format!("snapshot {}", snapshot.snapshot_id))),
        bytes: retained_bytes(arena, "metadata JSON")?,
        members: Vec::new(),
        chain: true,
    }];

    // One member per occurrence rather than per retained artifact: the
    // Snapshot's own manifest list is what the lineage states, and a Manifest
    // two Snapshots share is still listed once here.
    let entry_counts: BTreeMap<&str, &str> = arena
        .artifacts
        .iter()
        .map(|artifact| {
            (
                artifact.evidence.manifest_ref.as_str(),
                artifact.evidence.entry_count.as_str(),
            )
        })
        .collect();
    let mut manifests = Vec::with_capacity(arena.occurrences.len());
    let mut listed_bytes = 0_u64;
    for occurrence in &arena.occurrences {
        let bytes = reading(&occurrence.manifest_length, "manifest length")?;
        listed_bytes = listed_bytes.saturating_add(bytes);
        manifests.push(SourceRibbonMember {
            key: occurrence.occurrence_ref.clone(),
            label: evidence(
                file_name(&occurrence.manifest_location),
                "manifest",
                QUICK_LOOK_MAX_LABEL_BYTES,
            ),
            lead: format!(
                "{} entries",
                entry_counts
                    .get(occurrence.manifest_ref.as_str())
                    .copied()
                    .unwrap_or("0")
            ),
            bytes,
        });
    }
    if !manifests.is_empty() {
        heads.push(QuickLookRibbonHead {
            key: "manifestGroup".to_string(),
            kind: QuickLookRibbonHeadKind::ManifestGroup,
            label: evidence(
                file_name(&snapshot.manifest_list_location),
                "manifest list",
                QUICK_LOOK_MAX_LABEL_BYTES,
            ),
            lead: Some(lead(format!("{} manifests", manifests.len()))),
            bytes: listed_bytes,
            members: ribbon_members(manifests.into_iter(), notes),
            chain: false,
        });
    }
    Ok(heads)
}

/// The byte length of one retained metadata artifact, by the label Open filed
/// it under.
fn retained_bytes(arena: &IcebergArena, label: &str) -> CommandResult<u64> {
    let Some(value) = arena
        .retained_values
        .iter()
        .find(|value| value.summary.label == label)
    else {
        return Ok(0);
    };
    reading(&value.summary.byte_length, "retained artifact byte length")
}

/// The artifact's own name, which is the part of a location a reader reads.
fn file_name(location: &str) -> String {
    location
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(location)
        .to_string()
}

/// A ribbon lead is verbatim evidence, bounded in the unit the contract states.
fn lead(value: String) -> String {
    bounded_utf8(value, QUICK_LOOK_MAX_LEAD_BYTES)
}

/// One verbatim field the contract requires to be present, with the artifact's
/// own word in place of an empty one.
///
/// The decoder rejects an empty label, and rightly: a chip with no text is a
/// picture that names nothing.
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
        format!("Retained Iceberg {what} \"{value}\" is not a count this picture can weigh")
    })
}

#[cfg(test)]
mod tests {
    use prisena_model::quick_look::QuickLookDetail;

    use super::*;
    use crate::tests::{SNAPSHOT_ID, official_style_v1_fixture, official_style_v2_fixture};
    use crate::{IcebergCurrentLocalOpen, IcebergLocalOpen, IcebergPageKind, IcebergPageRequest};
    use prisena_model::quick_look::{
        QUICK_LOOK_FOLDED_MAX_CELLS, QUICK_LOOK_MAX_LABEL_BYTES, QUICK_LOOK_MAX_RIBBON_HEADS,
        QUICK_LOOK_MAX_RIBBON_MEMBERS, QuickLookCoverage, QuickLookProvenance, margin,
        size_band_lower,
    };

    fn ask(table: &IcebergTable, request: QuickLookRequest) -> QuickLookAccount {
        quick_look_account(table, &request).expect("the account should project")
    }

    fn target(table: &IcebergTable) -> QuickLookAccount {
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
    async fn a_target_account_crosses_live_partition_tuples_with_file_classes() {
        let fixture = official_style_v2_fixture().await;
        let table = IcebergTable::open_local(IcebergLocalOpen::new(
            &fixture.root,
            &fixture.metadata,
            SNAPSHOT_ID,
        ))
        .expect("the fixture Snapshot should open");
        let account = target(&table);

        assert_eq!(account.row_kind, QuickLookAxisKind::Partition);
        assert_eq!(account.column_kind, QuickLookAxisKind::FileClass);
        assert!(
            account.rows_native,
            "a partition tuple is a layer Iceberg wrote"
        );
        assert!(
            !account.columns_native,
            "a column of file classes is a reading of the files, not a layer Iceberg wrote"
        );
        assert_eq!(account.leaf_kind, QuickLookLeafKind::File);
        assert_eq!(account.record_word, QuickLookRecordWord::Rows);
        assert_eq!(account.provenance, QuickLookProvenance::AccountDerived);
        assert_eq!(account.detail, QuickLookDetail::Folded);
        assert!(
            account.notes.iter().any(|note| note == CLASSIFIED_COLUMNS),
            "{:?}",
            account.notes
        );
        assert!(
            account.notes.iter().any(|note| note == DELETE_CLASS_NOTE),
            "{:?}",
            account.notes
        );

        // The one live data file and the one live delete file share a tuple;
        // the third entry names a file this Snapshot deleted, which is not live
        // and draws nothing.
        assert_eq!(
            account
                .rows
                .iter()
                .map(|head| head.label.as_str())
                .collect::<Vec<_>>(),
            vec!["region=west"],
            "a row head prints the tuple's own values, never a translated word"
        );
        assert_eq!(account.rows[0].key, "partition:0");
        assert_eq!(account.rows[0].short, "region=west");
        assert!(
            account.rows[0].identity.is_none() && account.rows[0].folded.is_none(),
            "an Iceberg partition has a listing page and no page of its own, so it opens nothing"
        );
        assert_eq!(
            account
                .columns
                .iter()
                .map(|head| head.label.as_str())
                .collect::<Vec<_>>(),
            vec!["< 1 KiB", "delete files"],
            "the live data files' occupied size bands, then the one delete class"
        );
        assert_eq!(
            account.columns[0].key,
            format!("fileClass:size:{}", size_band_lower(0))
        );
        assert_eq!(account.columns[1].key, "fileClass:deleteFiles");
        assert!(account.columns.iter().all(|head| head.identity.is_none()));

        // Every cell is read from the same retained inventory the File
        // Identities page publishes.
        let identities = table
            .page(IcebergPageRequest {
                kind: IcebergPageKind::FileIdentities,
                parent_ref: None,
                offset: 0,
                limit: 50,
            })
            .expect("a retained collection should slice");
        let live: Vec<serde_json::Value> = identities
            .items
            .iter()
            .map(|item| serde_json::to_value(item).expect("an account item serializes"))
            .filter(|item| item["membership"] == "active")
            .collect();
        assert_eq!(live.len(), 2);
        assert_eq!(account.cells.len(), 2);

        let data = live
            .iter()
            .find(|item| item["content"] == "data")
            .expect("the Snapshot keeps one live data file");
        let cell = &account.cells[0];
        assert_eq!((cell.row, cell.column), (0, 0));
        assert_eq!(cell.load.bytes.to_string(), data["fileSizeInBytes"]);
        // The tracked fixture declares a row count above what a JSON reader
        // keeps exact (9007199254740997), so the shared assembly withholds it
        // as undeclared and says so, rather than publishing a number the
        // decoder would round and refuse.
        let declared: u64 = data["recordCount"]
            .as_str()
            .expect("a record count is a decimal string")
            .parse()
            .expect("a canonical count");
        if declared > prisena_model::quick_look::QUICK_LOOK_MAX_SAFE_READING {
            assert_eq!(cell.load.records, None);
            assert!(
                account
                    .notes
                    .iter()
                    .any(|note| note.contains("keeps exact")),
                "{:?}",
                account.notes
            );
        } else {
            assert_eq!(cell.load.records, Some(declared));
        }
        assert_eq!(
            cell.load.delete_records,
            Some(0),
            "a data file declares no deletes at all, which is a known zero"
        );
        assert_eq!(cell.load.leaves, 1);
        assert!(cell.flags.is_empty());
        assert!(cell.identity.is_none());

        let deletes = live
            .iter()
            .find(|item| item["content"] != "data")
            .expect("the Snapshot keeps one live delete file");
        let cell = &account.cells[1];
        assert_eq!((cell.row, cell.column), (0, 1));
        assert_eq!(cell.load.bytes.to_string(), deletes["fileSizeInBytes"]);
        assert_eq!(
            cell.load.records, None,
            "a delete file declares deleted rows, not rows of the table"
        );
        assert_eq!(
            cell.load
                .delete_records
                .expect("a delete file declares its deleted rows")
                .to_string(),
            deletes["recordCount"]
        );
        assert_eq!(cell.flags, vec![QuickLookFlag::DeleteFile]);

        assert_eq!(account.coverage_leaves(), Some(2));
        assert!(account.cells.len() <= QUICK_LOOK_FOLDED_MAX_CELLS);
        assert_margins_reconcile(&account);
        assert_eq!(
            account.rows[0].load.records, None,
            "a partition holding a delete file states no row total, because this picture never opened it"
        );
    }

    #[tokio::test]
    async fn an_unpartitioned_table_prints_one_empty_tuple_and_no_delete_class() {
        let fixture = official_style_v1_fixture().await;
        let table = IcebergTable::open_current_local(IcebergCurrentLocalOpen::new(
            &fixture.root,
            &fixture.metadata,
        ))
        .expect("the v1 fixture should open");
        let account = target(&table);

        assert_eq!(
            account
                .rows
                .iter()
                .map(|head| head.label.as_str())
                .collect::<Vec<_>>(),
            vec![EMPTY_PARTITION_LABEL]
        );
        assert_eq!(
            account
                .columns
                .iter()
                .map(|head| head.label.as_str())
                .collect::<Vec<_>>(),
            vec!["< 1 KiB"],
            "a Snapshot with no delete file draws no delete class"
        );
        assert!(
            !account.notes.iter().any(|note| note == DELETE_CLASS_NOTE),
            "{:?}",
            account.notes
        );
        assert_eq!(account.cells.len(), 1);
        assert_eq!(account.cells[0].load.records, Some(4));
        assert_eq!(account.cells[0].load.delete_records, Some(0));
        assert!(account.cells[0].flags.is_empty());
        assert_eq!(account.coverage_leaves(), Some(1));
        assert_margins_reconcile(&account);
    }

    #[tokio::test]
    async fn a_target_account_carries_the_tables_own_metadata_lineage() {
        let fixture = official_style_v2_fixture().await;
        let table = IcebergTable::open_local(IcebergLocalOpen::new(
            &fixture.root,
            &fixture.metadata,
            SNAPSHOT_ID,
        ))
        .expect("the fixture Snapshot should open");
        let account = target(&table);
        let ribbon = account.ribbon.expect("a target carries its own lineage");

        assert_eq!(ribbon.len(), 2);
        assert!(ribbon.len() <= QUICK_LOOK_MAX_RIBBON_HEADS);
        assert_eq!(ribbon[0].kind, QuickLookRibbonHeadKind::TableMetadata);
        assert_eq!(ribbon[0].label, "00001.metadata.json");
        assert_eq!(
            ribbon[0].lead.as_deref(),
            Some(format!("snapshot {SNAPSHOT_ID}").as_str())
        );
        assert_eq!(
            ribbon[0].bytes,
            std::fs::metadata(&fixture.metadata)
                .expect("the metadata JSON exists")
                .len(),
            "the head weighs the metadata JSON this Session retained"
        );
        assert!(ribbon[0].chain && ribbon[0].members.is_empty());

        assert_eq!(ribbon[1].kind, QuickLookRibbonHeadKind::ManifestGroup);
        assert_eq!(ribbon[1].label, "snapshot.avro");
        assert_eq!(ribbon[1].lead.as_deref(), Some("2 manifests"));
        assert!(!ribbon[1].chain);
        assert!(ribbon[1].members.len() <= QUICK_LOOK_MAX_RIBBON_MEMBERS);

        // A member weighs the Manifest the Snapshot's own list declared, and
        // states the entry count the retained artifact holds.
        let occurrences = table
            .page(IcebergPageRequest {
                kind: IcebergPageKind::ManifestOccurrences,
                parent_ref: None,
                offset: 0,
                limit: 50,
            })
            .expect("a retained collection should slice");
        let listed: Vec<serde_json::Value> = occurrences
            .items
            .iter()
            .map(|item| serde_json::to_value(item).expect("an account item serializes"))
            .collect();
        assert_eq!(ribbon[1].members.len(), listed.len());
        for (member, occurrence) in ribbon[1].members.iter().zip(&listed) {
            assert_eq!(member.key, occurrence["occurrenceRef"]);
            assert_eq!(member.bytes.to_string(), occurrence["manifestLength"]);
            assert!(member.lead.ends_with(" entries"), "{}", member.lead);
            assert!(member.identity.is_none() && member.folded.is_none());
        }
        assert_eq!(
            ribbon[1].bytes,
            ribbon[1]
                .members
                .iter()
                .map(|member| member.bytes)
                .sum::<u64>(),
            "the head weighs every Manifest it stands for"
        );
    }

    /// The folded picture is `complete` for every retained Iceberg Session,
    /// because Open rejects a manifest, entry or byte population past its
    /// budget (`IcebergOpenError::BoundExceeded`) instead of publishing a
    /// prefix, and a folded axis of any length is drawn rather than refused —
    /// so `unavailable` is unreachable here and `notRetained` can only come
    /// from the `all` state's own bounds. A Snapshot with no live file at all
    /// is an empty reading rather than a failed one.
    #[tokio::test]
    async fn a_snapshot_that_published_at_all_retains_every_file_it_lists() {
        let fixture = official_style_v2_fixture().await;
        let table = IcebergTable::open_local(IcebergLocalOpen::new(
            &fixture.root,
            &fixture.metadata,
            SNAPSHOT_ID,
        ))
        .expect("the fixture Snapshot should open");
        assert!(matches!(
            target(&table).coverage,
            QuickLookCoverage::Complete { .. }
        ));

        let narrowed = IcebergTable::open_local(IcebergLocalOpen {
            authorized_root: fixture.root.clone(),
            metadata_json: fixture.metadata.clone(),
            expected_snapshot_id: SNAPSHOT_ID,
            limits: crate::IcebergOpenLimits {
                entry_count: 1,
                ..crate::IcebergOpenLimits::default()
            },
        });
        let Err(crate::IcebergOpenError::BoundExceeded { scope, .. }) = narrowed else {
            panic!(
                "an entry budget below the Snapshot's own count rejects Open rather than capping it"
            );
        };
        assert_eq!(scope, "Manifest entry count");

        // An empty picture is a reading: the account still names its axes and
        // says why it drew nothing.
        let deleted = deleted_only_fixture().await;
        let table = IcebergTable::open_current_local(IcebergCurrentLocalOpen::new(
            &deleted.root,
            &deleted.metadata,
        ))
        .expect("a Snapshot whose every file is deleted still opens");
        let empty = target(&table);
        assert_eq!(empty.coverage_leaves(), Some(0));
        assert!(empty.rows.is_empty() && empty.columns.is_empty() && empty.cells.is_empty());
        assert!(
            empty
                .notes
                .iter()
                .any(|note| note.contains("no live data or delete file")),
            "{:?}",
            empty.notes
        );
        assert!(
            empty.ribbon.is_some(),
            "the lineage is the table's own and survives a Snapshot with nothing live in it"
        );
    }

    struct Deleted {
        _temp: tempfile::TempDir,
        root: std::path::PathBuf,
        metadata: std::path::PathBuf,
    }

    /// One local v1 table whose single Manifest entry is `DELETED`, so the
    /// Snapshot retains a file identity and no live file at all.
    ///
    /// No tracked fixture writes one, and the shape is worth proving: an empty
    /// picture is a reading of the Snapshot rather than a projection that
    /// failed.
    async fn deleted_only_fixture() -> Deleted {
        use iceberg::io::FileIO;
        use iceberg::spec::{
            DataContentType, DataFileBuilder, DataFileFormat, ManifestListWriter,
            ManifestWriterBuilder, NestedField, PartitionSpec, PrimitiveType, Schema, Struct, Type,
        };
        use std::sync::Arc;

        let temp = tempfile::TempDir::new().expect("temporary Iceberg fixture");
        let root = temp.path().join("table");
        let metadata_dir = root.join("metadata");
        std::fs::create_dir_all(root.join("data")).expect("create data directory");
        std::fs::create_dir_all(&metadata_dir).expect("create metadata directory");
        let path = |value: &std::path::Path| value.to_string_lossy().into_owned();

        let schema = Arc::new(
            Schema::builder()
                .with_schema_id(0)
                .with_fields([Arc::new(NestedField::required(
                    1,
                    "id",
                    Type::Primitive(PrimitiveType::Long),
                ))])
                .build()
                .expect("fixture schema"),
        );
        let file_io = FileIO::new_with_fs();
        let manifest_path = metadata_dir.join("manifest.avro");
        let mut writer = ManifestWriterBuilder::new(
            file_io
                .new_output(path(&manifest_path))
                .expect("Manifest output"),
            Some(SNAPSHOT_ID),
            schema,
            PartitionSpec::unpartition_spec(),
        )
        .build_v1();
        writer
            .add_delete_file(
                DataFileBuilder::default()
                    .content(DataContentType::Data)
                    .file_path(path(&root.join("data/expired.parquet")))
                    .file_format(DataFileFormat::Parquet)
                    .partition(Struct::empty())
                    .record_count(4)
                    .file_size_in_bytes(123)
                    .partition_spec_id(0)
                    .build()
                    .expect("deleted-only data file"),
                0,
                Some(0),
            )
            .expect("add the deleted entry");
        let manifest = writer
            .write_manifest_file()
            .await
            .expect("write the Manifest");

        let manifest_list_path = metadata_dir.join("snapshot.avro");
        let output = file_io
            .new_output(path(&manifest_list_path))
            .expect("manifest list output")
            .writer()
            .await
            .expect("manifest list writer");
        let mut list = ManifestListWriter::v1(output, SNAPSHOT_ID, None);
        list.add_manifests([manifest].into_iter())
            .expect("manifest list entry");
        list.close().await.expect("write the manifest list");

        let metadata = metadata_dir.join("00001.metadata.json");
        std::fs::write(
            &metadata,
            serde_json::to_vec_pretty(&serde_json::json!({
                "format-version": 1,
                "table-uuid": "0f5a2f1c-9f0a-4a0e-9d4a-9a1a3d4b5c6d",
                "location": path(&root),
                "last-updated-ms": 1_720_000_000_000_i64,
                "last-column-id": 1,
                "schema": {
                    "type": "struct",
                    "fields": [{"id": 1, "name": "id", "required": true, "type": "long"}]
                },
                "partition-spec": [],
                "properties": {},
                "current-snapshot-id": SNAPSHOT_ID,
                "snapshots": [{
                    "snapshot-id": SNAPSHOT_ID,
                    "timestamp-ms": 1_720_000_000_000_i64,
                    "manifest-list": path(&manifest_list_path),
                    "summary": {"operation": "delete"}
                }],
                "snapshot-log": [{
                    "timestamp-ms": 1_720_000_000_000_i64,
                    "snapshot-id": SNAPSHOT_ID
                }],
                "metadata-log": []
            }))
            .expect("serialize the metadata fixture"),
        )
        .expect("write the metadata fixture");

        Deleted {
            _temp: temp,
            root,
            metadata,
        }
    }

    #[tokio::test]
    async fn a_subject_this_format_does_not_own_is_rejected_rather_than_drawn() {
        let fixture = official_style_v2_fixture().await;
        let table = IcebergTable::open_local(IcebergLocalOpen::new(
            &fixture.root,
            &fixture.metadata,
            SNAPSHOT_ID,
        ))
        .expect("the fixture Snapshot should open");

        for (foreign, expected) in [
            (
                QuickLookSubject::ParquetRowGroup { row_group: 0 },
                "member file it belongs to",
            ),
            (QuickLookSubject::OrcStripe { stripe: 0 }, "no ORC node"),
            (
                QuickLookSubject::PaimonBucket {
                    bucket_coordinate_reference: "paimon-bucket-coordinate-1".to_string(),
                },
                "no Paimon node",
            ),
        ] {
            let error = quick_look_account(
                &table,
                &QuickLookRequest {
                    subject: foreign,
                    detail: QuickLookDetail::Folded,
                },
            )
            .expect_err("a subject of another format is rejected, not answered");
            assert!(error.contains("Iceberg table"), "{error}");
            assert!(error.contains(expected), "{error}");
        }
    }

    /// The `all` state elides nothing. No tracked Snapshot writes more than 24
    /// partition tuples, so the folded picture already draws every member; what
    /// this proves is that asking for all of it changes the state the account
    /// echoes and nothing else it publishes.
    #[tokio::test]
    async fn the_all_state_draws_the_same_inventory_with_nothing_elided() {
        let fixture = official_style_v2_fixture().await;
        let table = IcebergTable::open_local(IcebergLocalOpen::new(
            &fixture.root,
            &fixture.metadata,
            SNAPSHOT_ID,
        ))
        .expect("the fixture Snapshot should open");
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
        assert_eq!(reading("4096", "file size in bytes"), Ok(4_096));
        assert_eq!(
            reading("9007199254740997", "file record count"),
            Ok(9_007_199_254_740_997)
        );
        let error = reading("-1", "file size in bytes")
            .expect_err("a negative reading is not a weight this picture can draw");
        assert!(error.contains("Iceberg file size in bytes"), "{error}");
        assert!(error.contains("\"-1\""), "{error}");
        assert!(reading("", "file record count").is_err());
        assert!(reading("1.5", "file record count").is_err());
    }

    #[tokio::test]
    async fn the_account_serializes_as_the_frontend_contract() {
        let fixture = official_style_v2_fixture().await;
        let table = IcebergTable::open_local(IcebergLocalOpen::new(
            &fixture.root,
            &fixture.metadata,
            SNAPSHOT_ID,
        ))
        .expect("the fixture Snapshot should open");
        let json = serde_json::to_value(target(&table)).expect("an account should serialize");

        assert_eq!(json["subject"]["kind"], "target");
        assert_eq!(json["rowKind"], "partition");
        assert_eq!(json["columnKind"], "fileClass");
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
            "the contract carries no Iceberg identity, so every head and cell opens nothing"
        );
        assert!(row["folded"].is_null());
        assert!(row["load"]["records"].is_null());
        assert!(row["load"]["deleteRecords"].is_number());
        assert!(row["load"].get("delete_records").is_none());

        assert!(json["cells"][0]["identity"].is_null());
        assert!(
            json["cells"][0]["flags"]
                .as_array()
                .expect("flags")
                .is_empty()
        );
        assert_eq!(json["cells"][1]["flags"][0], "deleteFile");
        assert!(json["cells"][1]["load"]["records"].is_null());

        let ribbon = json["ribbon"].as_array().expect("a ribbon is a list");
        assert_eq!(ribbon[0]["kind"], "tableMetadata");
        assert_eq!(ribbon[0]["chain"], true);
        assert_eq!(ribbon[1]["kind"], "manifestGroup");
        assert_eq!(ribbon[1]["chain"], false);
        assert!(ribbon[1]["members"][0]["identity"].is_null());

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
