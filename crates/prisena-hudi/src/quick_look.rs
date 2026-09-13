//! The Quick Look Account for one retained Hudi subject (ADR-0087).
//!
//! A picture is a *projection*, never a read: everything below comes from the
//! timeline, partitions, File Groups, File Slices and artifact inventory this
//! Session already retained at Open, so the module performs no stat, no open
//! and no read and answers just as well after the table has been written to
//! underneath it.
//!
//! One subject crosses anything. Hudi partitions have a listing page and no
//! page of their own (ADR-0087, §9 of the landing plan), so the target is the
//! only picture and a row head is a head rather than a drill — which is also
//! why nothing here carries an identity: the contract has no Hudi node to open.
//!
//! The rows are the **partition paths**, verbatim, which is a layer Hudi
//! actually wrote. The columns are **file roles** — the active slice's base
//! file, its log files, and every file of a File Group's other slices — which
//! is this account's own reading of the artifacts rather than a layer of the
//! format, and is what `columnsNative: false` says.
//!
//! Every load here states bytes and files and no record count. A base file and
//! a log file declare their size and no row count of their own, and a head may
//! not carry a reading its cells lack, or the row margin and the column margin
//! would total two different things drawn as one grid. The account says so in
//! its notes rather than borrowing the instant's number.

use std::collections::{BTreeMap, BTreeSet};

use prisena_model::CommandResult;
use prisena_model::quick_look::{
    AxisHead, NoteBook, Projection, QUICK_LOOK_MAX_LABEL_BYTES, QUICK_LOOK_MAX_LEAD_BYTES,
    QuickLookAccount, QuickLookAxisKind, QuickLookLeafKind, QuickLookLoad, QuickLookRecordWord,
    QuickLookRequest, QuickLookRibbonHead, QuickLookRibbonHeadKind, QuickLookSubject, SourceCell,
    SourceRibbonMember, bounded_utf8, ribbon_members,
};

use crate::{HudiArena, HudiArtifactEvidence, TimelineOccurrence, TimelineOccurrenceState};

/// A table with no partition field still has to print something the reader can
/// point at, and its partition path is empty rather than absent.
const EMPTY_PARTITION_LABEL: &str = "()";

/// A column of file roles is a reading of the artifacts, not a layer of the
/// table.
const CLASSIFIED_COLUMNS: &str = "A column of file roles is this account's reading of the retained artifacts, not a layer Hudi wrote.";

/// A base file and a log file both declare their size and no row count.
const NO_RECORD_COUNT: &str = "A Hudi artifact declares no record count of its own, so this picture weighs bytes and files; the rows an instant wrote are a fact of the Timeline's page.";

/// Why the contract's `pendingClean` flag is never drawn.
///
/// A pending clean names the File Groups it would remove inside its own clean
/// plan, which this Session retains only as an untyped prefix of the instant it
/// read — so there is no linkage from a clean to a file, and a flag guessed
/// from the instant's presence alone would mark every file of the table.
const NO_PENDING_CLEAN: &str = "A pending clean names the files it would remove inside a plan this Session does not decode, so no cell carries a pending-clean flag.";

/// Every File Group retained here holds exactly one File Slice — the active one
/// at the bound Instant — so the `previous` role is drawn only when the arena
/// actually holds a slice no group is standing on.
const ONE_SLICE_PER_GROUP: &str = "This Session retains each File Group's active File Slice at the bound Instant, so no artifact stands in a previous-slice column.";

/// The three roles a retained artifact can stand in, in the order the axis
/// draws them.
const ROLES: [FileRole; 3] = [FileRole::Base, FileRole::Log, FileRole::Previous];

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum FileRole {
    Base,
    Log,
    Previous,
}

impl FileRole {
    const fn word(self) -> &'static str {
        match self {
            Self::Base => "base",
            Self::Log => "log",
            Self::Previous => "previous",
        }
    }
}

// ---------------------------------------------------------------------------
// Projection
// ---------------------------------------------------------------------------

/// Project one bounded Quick Look Account from a retained Hudi arena.
///
/// Pure: the arena was sealed at Open, so nothing here touches the table.
pub fn quick_look_account(
    arena: &HudiArena,
    request: &QuickLookRequest,
) -> CommandResult<QuickLookAccount> {
    match &request.subject {
        QuickLookSubject::Target { .. } => target_account(arena, request),
        QuickLookSubject::ParquetRowGroup { .. } | QuickLookSubject::ParquetColumnChunk { .. } => {
            Err(
                "This subject is a Hudi table, so a Parquet node needs the active base file it belongs to before it has a Quick Look Account"
                    .to_string(),
            )
        }
        QuickLookSubject::OrcStripe { .. } | QuickLookSubject::OrcColumn { .. } => Err(
            "This subject is a Hudi table, so it has no ORC node to draw a Quick Look Account for"
                .to_string(),
        ),
        QuickLookSubject::PaimonPartition { .. } | QuickLookSubject::PaimonBucket { .. } => Err(
            "This subject is a Hudi table, so it has no Paimon node to draw a Quick Look Account for"
                .to_string(),
        ),
    }
}

/// Partition paths × file roles, one cell per role of one partition.
fn target_account(
    arena: &HudiArena,
    request: &QuickLookRequest,
) -> CommandResult<QuickLookAccount> {
    let mut notes = NoteBook::default();
    let files = retained_files(arena);

    // Only the roles this table's own artifacts stand in. A role nothing
    // reached would be a column of empty cells, which reads as a gap in the
    // data rather than as a role the account never had a file for.
    let occupied: BTreeSet<FileRole> = files.iter().map(|file| file.role).collect();
    let columns: Vec<FileRole> = ROLES
        .into_iter()
        .filter(|role| occupied.contains(role))
        .collect();
    let column_of: BTreeMap<FileRole, usize> = columns
        .iter()
        .enumerate()
        .map(|(column, role)| (*role, column))
        .collect();

    let row_of: BTreeMap<&str, usize> = arena
        .partitions
        .iter()
        .enumerate()
        .map(|(row, partition)| (partition.path.as_str(), row))
        .collect();

    let mut unaddressed = 0_usize;
    let mut cells: Vec<SourceCell> = Vec::new();
    for file in &files {
        let (Some(row), Some(column)) = (
            row_of.get(file.partition_path).copied(),
            column_of.get(&file.role).copied(),
        ) else {
            unaddressed = unaddressed.saturating_add(1);
            continue;
        };
        cells.push(SourceCell {
            row,
            column,
            load: QuickLookLoad {
                bytes: reading(&file.artifact.bytes, "artifact bytes")?,
                records: None,
                delete_records: None,
                leaves: 1,
            },
            // Hudi partitions have a listing page and no page of their own, so
            // no head and no cell here is an address (ADR-0087).
            identity: None,
            // The contract's `pendingClean` flag needs a clean plan this Session
            // does not decode; see `NO_PENDING_CLEAN`.
            flags: Vec::new(),
            // A slice's artifact is this picture's leaf; it declares no
            // non-additive population beneath itself.
            nested: None,
        });
    }
    if unaddressed > 0 {
        notes.state(format!(
            "{unaddressed} retained artifacts name a partition this Session did not retain and are not drawn"
        ));
    }
    if arena.partitions.is_empty() {
        notes.state(
            "This Instant holds no partition with a retained File Slice, so the picture is empty rather than unknown."
                .to_string(),
        );
    } else {
        notes.state(CLASSIFIED_COLUMNS.to_string());
        notes.state(NO_RECORD_COUNT.to_string());
        notes.state(NO_PENDING_CLEAN.to_string());
        if !occupied.contains(&FileRole::Previous) {
            notes.state(ONE_SLICE_PER_GROUP.to_string());
        }
    }

    let rows = arena
        .partitions
        .iter()
        .map(|partition| {
            let label = partition_label(&partition.path);
            AxisHead {
                key: format!("partition:{}", partition.node_ref),
                short: short_label(&label, &mut notes),
                label: notes.bounded(label, QUICK_LOOK_MAX_LABEL_BYTES),
                identity: None,
            }
        })
        .collect::<Vec<_>>();
    let column_heads = columns
        .iter()
        .map(|role| AxisHead {
            key: format!("fileRole:{}", role.word()),
            label: role.word().to_string(),
            short: role.word().to_string(),
            // One role crossed with every partition is a classification, not a
            // node.
            identity: None,
        })
        .collect::<Vec<_>>();

    Projection {
        row_kind: QuickLookAxisKind::Partition,
        column_kind: QuickLookAxisKind::FileRole,
        rows_native: true,
        columns_native: false,
        leaf_kind: QuickLookLeafKind::File,
        record_word: QuickLookRecordWord::Rows,
        row_noun: "partition paths",
        column_noun: "file roles",
        rows,
        columns: column_heads,
        cells,
        // Both states of detail are the same subject, so both carry the
        // target's own lineage.
        ribbon: Some(hudi_ribbon(arena, &mut notes)?),
    }
    .finish(request, notes)
}

// ---------------------------------------------------------------------------
// Retained-arena readings
// ---------------------------------------------------------------------------

/// One retained artifact in the role its File Slice gives it.
struct RetainedFile<'a> {
    partition_path: &'a str,
    role: FileRole,
    artifact: &'a HudiArtifactEvidence,
}

/// Every artifact the retained File Slices name, in slice order.
///
/// A slice no File Group stands on is a *previous* slice, and everything it
/// holds is drawn in one column rather than split into base and log again: the
/// reading a previous slice supports is how much weight the group is still
/// carrying behind its active one, not which half of it that weight is.
fn retained_files(arena: &HudiArena) -> Vec<RetainedFile<'_>> {
    let by_ref: BTreeMap<&str, &HudiArtifactEvidence> = arena
        .artifacts
        .iter()
        .map(|artifact| (artifact.node_ref.as_str(), artifact))
        .collect();
    let active: BTreeSet<&str> = arena
        .file_groups
        .iter()
        .map(|group| group.active_slice_ref.as_str())
        .collect();

    let mut files = Vec::new();
    for slice in &arena.file_slices {
        let is_active = active.contains(slice.node_ref.as_str());
        let mut push = |reference: &str, role: FileRole| {
            if let Some(artifact) = by_ref.get(reference).copied() {
                files.push(RetainedFile {
                    partition_path: slice.partition_path.as_str(),
                    role,
                    artifact,
                });
            }
        };
        if let Some(base) = slice.base_artifact_ref.as_deref() {
            push(
                base,
                if is_active {
                    FileRole::Base
                } else {
                    FileRole::Previous
                },
            );
        }
        for log in &slice.log_artifact_refs {
            push(
                log,
                if is_active {
                    FileRole::Log
                } else {
                    FileRole::Previous
                },
            );
        }
    }
    files
}

/// The partition's own path, verbatim, or the empty-tuple word an
/// unpartitioned table prints — the same word the other table formats print for
/// a partition with no fields.
fn partition_label(path: &str) -> String {
    if path.is_empty() {
        return EMPTY_PARTITION_LABEL.to_string();
    }
    path.to_string()
}

/// The compact axis label, bounded harder than the full one because it is drawn
/// inside a cell-width gutter.
fn short_label(label: &str, notes: &mut NoteBook) -> String {
    if label.len() <= QUICK_LOOK_MAX_LEAD_BYTES {
        return label.to_string();
    }
    notes.state(format!(
        "Partition paths longer than {QUICK_LOOK_MAX_LEAD_BYTES} UTF-8 bytes are shortened in the compact axis"
    ));
    bounded_utf8(label.to_string(), QUICK_LOOK_MAX_LEAD_BYTES)
}

// ---------------------------------------------------------------------------
// Ribbon
// ---------------------------------------------------------------------------

/// The table's own metadata lineage: the Timeline with its Instants as members,
/// then `hoodie.properties`, then the metadata table when the frozen closure
/// holds one.
///
/// Metadata never shares the data scale. A head's bytes are the bytes of the
/// artifacts it stands for, and the bar a member draws is measured inside its
/// own head, so a two-hundred-byte Instant is never drawn against a gigabyte of
/// base files.
fn hudi_ribbon(arena: &HudiArena, notes: &mut NoteBook) -> CommandResult<Vec<QuickLookRibbonHead>> {
    let mut heads = Vec::new();
    if !arena.timeline_occurrences.is_empty() {
        let mut bytes = 0_u64;
        let mut instants = Vec::with_capacity(arena.timeline_occurrences.len());
        for occurrence in &arena.timeline_occurrences {
            let observed = reading(&occurrence.bytes, "timeline instant bytes")?;
            bytes = bytes.saturating_add(observed);
            instants.push(SourceRibbonMember {
                key: occurrence.node_ref.clone(),
                label: evidence(
                    file_name(&occurrence.relative_path),
                    "instant",
                    QUICK_LOOK_MAX_LABEL_BYTES,
                ),
                lead: instant_lead(occurrence),
                bytes: observed,
            });
        }
        heads.push(QuickLookRibbonHead {
            key: "timeline".to_string(),
            kind: QuickLookRibbonHeadKind::Timeline,
            label: "Timeline".to_string(),
            lead: Some(lead(format!(
                "{} instants",
                arena.timeline_occurrences.len()
            ))),
            bytes,
            members: ribbon_members(instants.into_iter(), notes),
            chain: false,
        });
    }

    // The properties file is the table's own contract and declares the metadata
    // table beside it, so the two memberless chips are drawn joined.
    heads.push(QuickLookRibbonHead {
        key: "properties".to_string(),
        kind: QuickLookRibbonHeadKind::Properties,
        label: "hoodie.properties".to_string(),
        lead: Some(lead(evidence(
            arena.table_contract.table_type.clone(),
            "table type",
            QUICK_LOOK_MAX_LEAD_BYTES,
        ))),
        bytes: retained_bytes(arena, "hoodie.properties")?,
        members: Vec::new(),
        chain: true,
    });

    let packaged: Vec<&crate::ProviderInventoryEntry> = arena
        .provider_inventory
        .entries
        .iter()
        .filter(|entry| entry.relative_path.contains(".hoodie/metadata/"))
        .collect();
    if !packaged.is_empty() {
        let mut bytes = 0_u64;
        for entry in &packaged {
            bytes = bytes.saturating_add(reading(&entry.bytes, "metadata table object bytes")?);
        }
        heads.push(QuickLookRibbonHead {
            key: "metadataTable".to_string(),
            kind: QuickLookRibbonHeadKind::MetadataTable,
            label: ".hoodie/metadata".to_string(),
            lead: Some(lead(format!("{} objects", packaged.len()))),
            bytes,
            members: Vec::new(),
            chain: true,
        });
    }
    Ok(heads)
}

/// One Instant's own lead reading: the action it names, and the state when the
/// Instant has not completed — both read from the Instant's own file name.
fn instant_lead(occurrence: &TimelineOccurrence) -> String {
    match occurrence.state {
        TimelineOccurrenceState::Completed => occurrence.action.clone(),
        TimelineOccurrenceState::Requested => format!("{} requested", occurrence.action),
        TimelineOccurrenceState::Inflight => format!("{} inflight", occurrence.action),
    }
}

/// The byte length of one retained raw artifact, by the label Open filed it
/// under.
fn retained_bytes(arena: &HudiArena, label: &str) -> CommandResult<u64> {
    let Some(value) = arena.raw_values.iter().find(|value| value.label == label) else {
        return Ok(0);
    };
    // The source length rather than the retained prefix: the chip weighs the
    // artifact, not how much of it this Session kept.
    reading(&value.source_bytes, "retained artifact byte length")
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
        format!("Retained Hudi {what} \"{value}\" is not a count this picture can weigh")
    })
}

#[cfg(test)]
mod tests {
    use prisena_model::quick_look::QuickLookDetail;

    use super::*;
    use crate::tests::{Fixture, opened, seeded};
    use crate::{HudiArtifactKind, HudiOpenPolicy, HudiWorkbench};
    use object_store::path::Path;
    use object_store::{ObjectStore, ObjectStoreExt};
    use prisena_model::quick_look::{
        QUICK_LOOK_FOLDED_MAX_CELLS, QUICK_LOOK_MAX_LABEL_BYTES, QUICK_LOOK_MAX_RIBBON_HEADS,
        QUICK_LOOK_MAX_RIBBON_MEMBERS, QuickLookCoverage, QuickLookProvenance, margin,
    };
    use std::sync::Arc;

    fn ask(arena: &HudiArena, request: QuickLookRequest) -> QuickLookAccount {
        quick_look_account(arena, &request).expect("the account should project")
    }

    fn target(arena: &HudiArena) -> QuickLookAccount {
        ask(
            arena,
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
    async fn a_target_account_crosses_partition_paths_with_file_roles() {
        let (_store, arena) = opened(Fixture::AvroUpdate).await;
        let account = target(&arena);

        assert_eq!(account.row_kind, QuickLookAxisKind::Partition);
        assert_eq!(account.column_kind, QuickLookAxisKind::FileRole);
        assert!(
            account.rows_native,
            "a partition path is a layer Hudi wrote"
        );
        assert!(
            !account.columns_native,
            "a column of file roles is a reading of the artifacts, not a layer Hudi wrote"
        );
        assert_eq!(account.leaf_kind, QuickLookLeafKind::File);
        assert_eq!(account.record_word, QuickLookRecordWord::Rows);
        assert_eq!(account.provenance, QuickLookProvenance::AccountDerived);
        assert_eq!(account.detail, QuickLookDetail::Folded);
        for note in [CLASSIFIED_COLUMNS, NO_RECORD_COUNT, NO_PENDING_CLEAN] {
            assert!(
                account.notes.iter().any(|stated| stated == note),
                "{:?}",
                account.notes
            );
        }

        // The rows are the retained partition paths, verbatim and in the arena's
        // own order.
        assert_eq!(
            account
                .rows
                .iter()
                .map(|head| head.label.as_str())
                .collect::<Vec<_>>(),
            arena
                .partitions
                .iter()
                .map(|partition| partition.path.as_str())
                .collect::<Vec<_>>()
        );
        assert_eq!(
            account.rows[0].key,
            format!("partition:{}", arena.partitions[0].node_ref)
        );
        assert!(
            account
                .rows
                .iter()
                .all(|head| head.identity.is_none() && head.folded.is_none()),
            "a Hudi partition has a listing page and no page of its own, so it opens nothing"
        );
        // This fixture writes a base file into every partition and one log file
        // into one of them, so both roles are occupied and `previous` is not.
        assert_eq!(
            account
                .columns
                .iter()
                .map(|head| head.label.as_str())
                .collect::<Vec<_>>(),
            vec!["base", "log"]
        );
        assert_eq!(account.columns[0].key, "fileRole:base");
        assert!(account.columns.iter().all(|head| head.identity.is_none()));

        // Every cell weighs the artifacts of one role in one partition, read
        // from the same retained inventory the Artifacts page publishes.
        assert_eq!(account.cells.len(), 4);
        assert_eq!(
            account.coverage_leaves(),
            Some(arena.artifacts.len() as u64)
        );
        for cell in &account.cells {
            assert_eq!(
                cell.load.records, None,
                "a Hudi artifact declares no record count of its own"
            );
            assert_eq!(cell.load.delete_records, None);
            assert!(cell.identity.is_none());
            assert!(
                cell.flags.is_empty(),
                "the contract's pending-clean flag needs a plan this Session does not decode"
            );
        }
        let base_bytes: u64 = arena
            .artifacts
            .iter()
            .filter(|artifact| artifact.kind == HudiArtifactKind::BaseFile)
            .map(|artifact| artifact.bytes.parse::<u64>().expect("a canonical size"))
            .sum();
        assert_eq!(account.columns[0].load.bytes, base_bytes);
        assert_eq!(
            account.columns[1].load.bytes,
            arena
                .artifacts
                .iter()
                .filter(|artifact| artifact.kind == HudiArtifactKind::LogFile)
                .map(|artifact| artifact.bytes.parse::<u64>().expect("a canonical size"))
                .sum::<u64>()
        );
        assert!(account.cells.len() <= QUICK_LOOK_FOLDED_MAX_CELLS);
        assert_margins_reconcile(&account);
    }

    /// A File Group's other slices would stand in a `previous` column, and no
    /// tracked fixture holds one: `get_file_slices` at the bound Instant answers
    /// one slice per group, so every retained slice is the active one. The
    /// account says so rather than drawing a column of empty cells.
    #[tokio::test]
    async fn every_retained_slice_is_its_groups_active_one_so_no_previous_column_is_drawn() {
        for fixture in [
            Fixture::Cow,
            Fixture::AvroUpdate,
            Fixture::AvroDelete,
            Fixture::LogOnly,
            Fixture::LogCompaction,
            Fixture::V8,
        ] {
            let (_store, arena) = opened(fixture).await;
            assert_eq!(
                arena.file_slices.len(),
                arena.file_groups.len(),
                "the arena retains one File Slice per File Group"
            );
            let account = target(&arena);
            assert!(
                account
                    .columns
                    .iter()
                    .all(|head| head.label != FileRole::Previous.word()),
            );
            assert!(
                account.notes.iter().any(|note| note == ONE_SLICE_PER_GROUP),
                "{:?}",
                account.notes
            );
            assert_margins_reconcile(&account);
        }
    }

    #[tokio::test]
    async fn an_unpartitioned_table_prints_its_own_empty_partition_row() {
        let (_store, arena) = opened(Fixture::LogOnly).await;
        let account = target(&arena);

        assert_eq!(arena.partitions[0].path, "");
        assert_eq!(account.rows.len(), 1);
        assert_eq!(account.rows[0].label, EMPTY_PARTITION_LABEL);
        assert_eq!(account.rows[0].short, EMPTY_PARTITION_LABEL);
        // A log-only layout writes no base file, so the base role is not drawn.
        assert_eq!(
            account
                .columns
                .iter()
                .map(|head| head.label.as_str())
                .collect::<Vec<_>>(),
            vec!["log"]
        );
        assert_margins_reconcile(&account);
    }

    #[tokio::test]
    async fn a_target_account_carries_the_tables_own_metadata_lineage() {
        let (_store, arena) = opened(Fixture::AvroUpdate).await;
        let account = target(&arena);
        let ribbon = account.ribbon.expect("a target carries its own lineage");

        assert!(ribbon.len() <= QUICK_LOOK_MAX_RIBBON_HEADS);
        assert_eq!(
            ribbon.iter().map(|head| head.kind).collect::<Vec<_>>(),
            vec![
                QuickLookRibbonHeadKind::Timeline,
                QuickLookRibbonHeadKind::Properties,
            ],
            "no tracked fixture packages a metadata table"
        );
        assert_eq!(ribbon[0].label, "Timeline");
        assert_eq!(
            ribbon[0].lead.as_deref(),
            Some(format!("{} instants", arena.timeline_occurrences.len()).as_str())
        );
        assert!(!ribbon[0].chain);
        assert!(ribbon[0].members.len() <= QUICK_LOOK_MAX_RIBBON_MEMBERS);
        assert_eq!(
            ribbon[0].bytes,
            arena
                .timeline_occurrences
                .iter()
                .map(|occurrence| occurrence.bytes.parse::<u64>().expect("a canonical size"))
                .sum::<u64>(),
            "the head weighs every Instant it stands for"
        );
        for (member, occurrence) in ribbon[0].members.iter().zip(&arena.timeline_occurrences) {
            assert_eq!(member.key, occurrence.node_ref);
            assert!(occurrence.relative_path.ends_with(&member.label));
            assert!(member.lead.starts_with(&occurrence.action));
            assert_eq!(member.bytes.to_string(), occurrence.bytes);
            assert!(member.identity.is_none() && member.folded.is_none());
        }
        // A pending Instant states its state, which is how a reader tells a
        // requested clean from a completed one.
        assert!(
            ribbon[0]
                .members
                .iter()
                .any(|member| member.lead.ends_with(" requested")),
            "this fixture retains requested Instants"
        );

        assert_eq!(ribbon[1].label, "hoodie.properties");
        assert_eq!(
            ribbon[1].lead.as_deref(),
            Some(arena.table_contract.table_type.as_str())
        );
        assert_eq!(
            ribbon[1].bytes.to_string(),
            arena
                .raw_values
                .iter()
                .find(|value| value.label == "hoodie.properties")
                .expect("Open rejects a table without its properties")
                .source_bytes
        );
        assert!(ribbon[1].chain && ribbon[1].members.is_empty());
    }

    /// A packaged metadata table is a head of its own, drawn joined to the
    /// properties that declare it. No tracked fixture ships one, so the object
    /// is seeded into the frozen closure exactly as the capability test seeds
    /// it.
    #[tokio::test]
    async fn a_packaged_metadata_table_is_drawn_as_its_own_head() {
        let store = seeded(Fixture::V9).await;
        store
            .put(
                &Path::from("table/.hoodie/metadata/unproved.hfile"),
                "unproved".into(),
            )
            .await
            .expect("the metadata object should seed");
        let source: Arc<dyn ObjectStore> = store;
        let workbench = HudiWorkbench::new("memory:///table", source, HudiOpenPolicy::default())
            .expect("a contained workbench");
        let selection = workbench
            .select_current()
            .await
            .expect("the seeded table selects");
        let arena = workbench
            .open_selected(selection.as_str())
            .await
            .expect("the seeded table opens");

        let ribbon = target(&arena)
            .ribbon
            .expect("a target carries its own lineage");
        let head = ribbon
            .last()
            .expect("the lineage ends with the packaged metadata table");
        assert_eq!(head.kind, QuickLookRibbonHeadKind::MetadataTable);
        assert_eq!(head.label, ".hoodie/metadata");
        assert_eq!(head.lead.as_deref(), Some("1 objects"));
        assert_eq!(head.bytes, "unproved".len() as u64);
        assert!(head.chain && head.members.is_empty());
    }

    /// The folded picture is `complete` for every retained Hudi Session,
    /// because Open rejects an object, Instant, File Slice, log-file or byte
    /// population past its budget (`HudiFailure::BoundExceeded`) instead of
    /// publishing a prefix, and a folded axis of any length is drawn rather
    /// than refused — so `unavailable` is unreachable here and `notRetained`
    /// can only come from the `all` state's own bounds. A table with no
    /// retained partition is an empty reading rather than a failed one.
    #[tokio::test]
    async fn an_instant_that_published_at_all_retains_every_slice_it_holds() {
        let (store, arena) = opened(Fixture::AvroUpdate).await;
        assert!(matches!(
            target(&arena).coverage,
            QuickLookCoverage::Complete { .. }
        ));

        let source: Arc<dyn ObjectStore> = store;
        let narrowed = HudiWorkbench::new(
            "memory:///table",
            source,
            HudiOpenPolicy {
                max_file_slices: 1,
                ..HudiOpenPolicy::default()
            },
        )
        .expect("a narrowed policy is valid");
        let selection = narrowed
            .select_current()
            .await
            .expect("the fixture still selects");
        let Err(crate::HudiFailure::BoundExceeded { axis, .. }) =
            narrowed.open_selected(selection.as_str()).await
        else {
            panic!(
                "a File Slice budget below the table's own count rejects Open rather than capping it"
            );
        };
        assert_eq!(axis, "fileSlices");
    }

    #[tokio::test]
    async fn a_subject_this_format_does_not_own_is_rejected_rather_than_drawn() {
        let (_store, arena) = opened(Fixture::Cow).await;
        for (foreign, expected) in [
            (
                QuickLookSubject::ParquetRowGroup { row_group: 0 },
                "active base file it belongs to",
            ),
            (QuickLookSubject::OrcStripe { stripe: 0 }, "no ORC node"),
            (
                QuickLookSubject::PaimonPartition {
                    partition_reference: "paimon-partition-1".to_string(),
                },
                "no Paimon node",
            ),
        ] {
            let error = quick_look_account(
                &arena,
                &QuickLookRequest {
                    subject: foreign,
                    detail: QuickLookDetail::Folded,
                },
            )
            .expect_err("a subject of another format is rejected, not answered");
            assert!(error.contains("Hudi table"), "{error}");
            assert!(error.contains(expected), "{error}");
        }
    }

    /// The `all` state elides nothing. No tracked table writes more than 24
    /// partition paths, so the folded picture already draws every member; what
    /// this proves is that asking for all of it changes the state the account
    /// echoes and nothing else it publishes.
    #[tokio::test]
    async fn the_all_state_draws_the_same_inventory_with_nothing_elided() {
        let (_store, arena) = opened(Fixture::Cow).await;
        let folded = target(&arena);
        let all = ask(
            &arena,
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
        assert_eq!(reading("4096", "artifact bytes"), Ok(4_096));
        let error = reading("-1", "artifact bytes")
            .expect_err("a negative reading is not a weight this picture can draw");
        assert!(error.contains("Hudi artifact bytes"), "{error}");
        assert!(error.contains("\"-1\""), "{error}");
        assert!(reading("", "timeline instant bytes").is_err());
        assert!(reading("1.5", "timeline instant bytes").is_err());
    }

    #[tokio::test]
    async fn the_account_serializes_as_the_frontend_contract() {
        let (_store, arena) = opened(Fixture::AvroUpdate).await;
        let json = serde_json::to_value(target(&arena)).expect("an account should serialize");

        assert_eq!(json["subject"]["kind"], "target");
        assert_eq!(json["rowKind"], "partition");
        assert_eq!(json["columnKind"], "fileRole");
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
            "the contract carries no Hudi identity, so every head and cell opens nothing"
        );
        assert!(row["folded"].is_null());
        assert!(row["load"].get("records").is_some() && row["load"]["records"].is_null());
        assert!(row["load"]["deleteRecords"].is_null());
        assert!(row["load"].get("delete_records").is_none());

        let cell = &json["cells"][0];
        assert!(cell["identity"].is_null());
        assert!(cell["flags"].as_array().expect("flags").is_empty());
        assert!(cell["load"]["leaves"].is_number());

        let ribbon = json["ribbon"].as_array().expect("a ribbon is a list");
        assert_eq!(ribbon[0]["kind"], "timeline");
        assert_eq!(ribbon[0]["chain"], false);
        assert!(ribbon[0]["members"][0]["identity"].is_null());
        assert_eq!(ribbon[1]["kind"], "properties");
        assert_eq!(ribbon[1]["chain"], true);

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
