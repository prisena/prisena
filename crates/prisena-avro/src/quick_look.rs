//! The Quick Look Account for one retained Avro subject (ADR-0087).
//!
//! A picture is a *projection*, never a read: everything below comes from the
//! Object Container File header and the Data Block inventory this Session
//! already retained at Open, so the module performs no stat, no open and no
//! read and answers just as well after the source has changed underneath it.
//!
//! An OCF has exactly one layer of its own — its Blocks — so the target is the
//! only subject that crosses anything. The rows are the Blocks in file order,
//! folded into ranges by the shared count rule when the folded state has more
//! of them than it draws; the columns are **size bands**, which is this account's
//! own reading of the Blocks rather than a layer Avro wrote. That is what
//! `columnsNative: false` says, what the notes repeat, and why no band head
//! carries an address: a band is a description of several Blocks, and the Block
//! under a cell is the node with an identity.

use std::collections::BTreeMap;

use prisena_model::CommandResult;
use prisena_model::quick_look::{
    AxisHead, NoteBook, Projection, QUICK_LOOK_MAX_LABEL_BYTES, QUICK_LOOK_MAX_LEAD_BYTES,
    QuickLookAccount, QuickLookAxisKind, QuickLookIdentity, QuickLookLeafKind, QuickLookLoad,
    QuickLookRecordWord, QuickLookRequest, QuickLookRibbonHead, QuickLookRibbonHeadKind,
    QuickLookSubject, SourceCell, bounded_utf8, size_band_of, size_bands,
};

use crate::AvroSubject;

/// What the shared band rule names in this file's own words, in the note it
/// states when it has to merge the small end of the ladder.
const BANDED_LEAVES: &str = "This file's Data Blocks";

/// A column of size bands is a reading of the Blocks, not a layer of the file.
const CLASSIFIED_COLUMNS: &str =
    "A column of size bands is this account's reading of the Data Blocks, not a layer Avro wrote.";

// ---------------------------------------------------------------------------
// Projection
// ---------------------------------------------------------------------------

/// Project one bounded Quick Look Account from a retained Avro subject.
///
/// Pure: the header and the Block inventory were sealed at Open, so nothing
/// here touches the file.
pub fn quick_look_account(
    subject: &AvroSubject,
    request: &QuickLookRequest,
) -> CommandResult<QuickLookAccount> {
    match &request.subject {
        QuickLookSubject::Target { .. } => target_account(subject, request),
        QuickLookSubject::OrcStripe { .. } | QuickLookSubject::OrcColumn { .. } => Err(
            "This subject is an Avro file, so it has no ORC node to draw a Quick Look Account for"
                .to_string(),
        ),
        QuickLookSubject::ParquetRowGroup { .. } | QuickLookSubject::ParquetColumnChunk { .. } => {
            Err(
                "This subject is an Avro file, so it has no Parquet node to draw a Quick Look Account for"
                    .to_string(),
            )
        }
        QuickLookSubject::PaimonPartition { .. } | QuickLookSubject::PaimonBucket { .. } => Err(
            "This subject is an Avro file, so it has no Paimon node to draw a Quick Look Account for"
                .to_string(),
        ),
    }
}

/// Block ranges × size bands, one cell per Block.
fn target_account(
    subject: &AvroSubject,
    request: &QuickLookRequest,
) -> CommandResult<QuickLookAccount> {
    let blocks = subject.blocks();
    let mut notes = NoteBook::default();

    let bands = size_bands(
        blocks.iter().map(|block| block.stored_bytes),
        BANDED_LEAVES,
        &mut notes,
    );
    let column_of: BTreeMap<u32, usize> = bands
        .iter()
        .enumerate()
        .flat_map(|(column, band)| (band.low..=band.high).map(move |index| (index, column)))
        .collect();

    let rows = blocks
        .iter()
        .map(|block| {
            let label = format!("#{}", block.ordinal);
            AxisHead {
                key: format!("block:{}", block.ordinal),
                short: label.clone(),
                label,
                identity: Some(QuickLookIdentity::AvroBlock {
                    block: block.ordinal,
                }),
            }
        })
        .collect::<Vec<_>>();
    let columns = bands
        .iter()
        .map(|band| {
            let label = band.label();
            AxisHead {
                key: format!("sizeBand:{}", band.lower()),
                short: notes.bounded(label.clone(), QUICK_LOOK_MAX_LABEL_BYTES),
                label: notes.bounded(label, QUICK_LOOK_MAX_LABEL_BYTES),
                // One band crossed with every Block is a classification, not a
                // node, so it opens nothing.
                identity: None,
            }
        })
        .collect::<Vec<_>>();

    let mut cells = Vec::with_capacity(blocks.len());
    for (row, block) in blocks.iter().enumerate() {
        let Some(column) = column_of.get(&size_band_of(block.stored_bytes)).copied() else {
            continue;
        };
        cells.push(SourceCell {
            row,
            column,
            load: QuickLookLoad {
                bytes: block.stored_bytes,
                records: Some(block.object_count),
                // An OCF declares no deletes: every object in a Block is an
                // object the file holds.
                delete_records: None,
                leaves: 1,
            },
            // One Block is one address. A folded range stands for several, and
            // the shared assembly drops the identity there, because the contract
            // has no identity for "these Blocks".
            identity: Some(QuickLookIdentity::AvroBlock {
                block: block.ordinal,
            }),
            flags: Vec::new(),
            // An OCF Block holds no population this picture counts apart from
            // its objects, which the load already states.
            nested: None,
        });
    }

    if blocks.is_empty() {
        notes.state(
            "This file declares no Data Block, so the picture is empty rather than unknown."
                .to_string(),
        );
    } else {
        notes.state(CLASSIFIED_COLUMNS.to_string());
    }

    Projection {
        row_kind: QuickLookAxisKind::BlockRange,
        column_kind: QuickLookAxisKind::SizeBand,
        rows_native: true,
        columns_native: false,
        leaf_kind: QuickLookLeafKind::Block,
        record_word: QuickLookRecordWord::Objects,
        row_noun: "Data Blocks",
        column_noun: "size bands",
        rows,
        columns,
        cells,
        // Both states of detail are the same subject, so both carry the
        // target's own lineage.
        ribbon: Some(avro_ribbon(subject)),
    }
    .finish(request, notes)
}

// ---------------------------------------------------------------------------
// Ribbon
// ---------------------------------------------------------------------------

/// The file's own metadata lineage: the OCF Header and the writer Schema it
/// carries, drawn joined because that is exactly the order the file states them
/// in.
///
/// Metadata never shares the data scale. A head's bytes are the header framing
/// and the schema text, and the bar is measured inside the ribbon, so a
/// four-hundred-byte schema is never drawn against a gigabyte of Blocks.
fn avro_ribbon(subject: &AvroSubject) -> Vec<QuickLookRibbonHead> {
    let overview = subject.overview();
    let root = subject.schema_page(0, 1).items.into_iter().next();
    let chained = |key: &str, kind: QuickLookRibbonHeadKind, label: &str, lead: String, bytes| {
        QuickLookRibbonHead {
            key: key.to_string(),
            kind,
            label: label.to_string(),
            lead: Some(bounded_utf8(lead, QUICK_LOOK_MAX_LEAD_BYTES)),
            bytes,
            members: Vec::new(),
            chain: true,
        }
    };

    vec![
        chained(
            "header",
            QuickLookRibbonHeadKind::Header,
            "Header",
            // The codec is the header's own declared reading and governs every
            // Block beneath it, so it is what the chip states verbatim.
            non_empty(overview.codec.clone(), || "no codec".to_string()),
            overview.header_bytes,
        ),
        chained(
            "writerSchema",
            QuickLookRibbonHeadKind::WriterSchema,
            "Writer schema",
            root.map_or_else(
                || "no schema".to_string(),
                |node| {
                    non_empty(node.name.unwrap_or(node.kind), || {
                        "unnamed schema".to_string()
                    })
                },
            ),
            subject.writer_schema_json().len() as u64,
        ),
    ]
}

fn non_empty(value: String, fallback: impl FnOnce() -> String) -> String {
    if value.is_empty() { fallback() } else { value }
}

#[cfg(test)]
mod tests {
    use prisena_model::quick_look::QuickLookDetail;

    use super::*;
    use crate::{LocalAvroInput, stage_avro_open};
    use prisena_capture::{CaptureLimits, CaptureRuntime};
    use prisena_model::AvroOpenBudget;
    use prisena_model::quick_look::{
        QUICK_LOOK_FOLDED_MAX_CELLS, QUICK_LOOK_FOLDED_MAX_ROWS, QUICK_LOOK_MAX_LABEL_BYTES,
        QUICK_LOOK_MAX_RIBBON_HEADS, QuickLookCoverage, QuickLookProvenance, margin,
        size_band_lower,
    };
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    const FIXTURE: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../test-data/paimon/avro_append/bucket-0/",
        "data-2e266fb3-7fcd-4f01-82c9-4e8cfeb446a2-0.avro"
    );

    static NEXT_SCRATCH_FILE: AtomicU64 = AtomicU64::new(1);

    struct ScratchAvro(PathBuf);

    impl Drop for ScratchAvro {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    fn budget() -> AvroOpenBudget {
        AvroOpenBudget {
            subject_retained_bytes: 64 * 1024 * 1024,
            header_bytes: 8 * 1024 * 1024,
            metadata_entries: 4096,
            schema_nodes: 8192,
            blocks: 100_000,
            stored_block_bytes: 128 * 1024 * 1024,
            decompressed_block_bytes: 128 * 1024 * 1024,
        }
    }

    fn runtime() -> CaptureRuntime {
        CaptureRuntime::new(
            "avro-quick-look-test",
            CaptureLimits {
                retained_bytes: 64 * 1024 * 1024,
                accounted_high_water_bytes: 512 * 1024 * 1024,
                metadata_source_read_bytes: 64 * 1024 * 1024,
                witnessed_subjects: 8,
                provider_paths: 8,
                opaque_handles: 8,
                deadline_millis: 60_000,
                max_blocking_tasks: 4,
                max_open_subjects: 4,
            },
        )
        .expect("valid Avro Quick Look test runtime")
    }

    async fn open(path: &std::path::Path) -> AvroSubject {
        let file = tokio::fs::File::open(path)
            .await
            .expect("the Avro fixture should open");
        stage_avro_open(
            LocalAvroInput::new(file),
            "avro-quick-look-arena",
            &budget(),
            &runtime(),
        )
        .await
        .expect("the Avro fixture should stage")
        .subject
    }

    async fn tracked() -> AvroSubject {
        open(std::path::Path::new(FIXTURE)).await
    }

    /// One Avro long, zigzag-encoded exactly as `read_long` decodes it.
    fn long(value: i64, out: &mut Vec<u8>) {
        let mut raw = ((value << 1) ^ (value >> 63)) as u64;
        loop {
            if raw & !0x7f == 0 {
                out.push(raw as u8);
                return;
            }
            out.push(((raw & 0x7f) as u8) | 0x80);
            raw >>= 7;
        }
    }

    fn bytes(value: &[u8], out: &mut Vec<u8>) {
        long(value.len() as i64, out);
        out.extend_from_slice(value);
    }

    /// One synthetic Object Container File with exactly the Block sizes given,
    /// so a picture can be drawn for a shape no tracked fixture holds.
    ///
    /// The tracked Paimon fixtures are one-Block files, which is the right size
    /// for a showcase and the wrong size for a fold or a size axis. Each Block
    /// here is a real uncompressed Block of `size` records whose one `long`
    /// field is zero, so one zero byte is one object and the file is a valid
    /// OCF rather than framing around noise.
    async fn synthetic(sizes: &[u64]) -> (ScratchAvro, AvroSubject) {
        let scratch = ScratchAvro(std::env::temp_dir().join(format!(
            "prisena-quick-look-{}-{}.avro",
            std::process::id(),
            NEXT_SCRATCH_FILE.fetch_add(1, Ordering::Relaxed)
        )));
        let schema =
            br#"{"type":"record","name":"synthetic","fields":[{"name":"id","type":"long"}]}"#;
        let sync = [7_u8; 16];

        let mut file = b"Obj\x01".to_vec();
        long(1, &mut file);
        bytes(b"avro.schema", &mut file);
        bytes(schema, &mut file);
        long(0, &mut file);
        file.extend_from_slice(&sync);
        for size in sizes {
            long(*size as i64, &mut file);
            long(*size as i64, &mut file);
            file.extend(std::iter::repeat_n(0_u8, *size as usize));
            file.extend_from_slice(&sync);
        }
        std::fs::write(&scratch.0, &file).expect("the synthetic fixture should be written");

        let subject = open(&scratch.0).await;
        (scratch, subject)
    }

    fn ask(subject: &AvroSubject, request: QuickLookRequest) -> QuickLookAccount {
        quick_look_account(subject, &request).expect("the account should project")
    }

    fn target(subject: &AvroSubject) -> QuickLookAccount {
        ask(
            subject,
            QuickLookRequest {
                subject: QuickLookSubject::target(),
                detail: QuickLookDetail::Folded,
            },
        )
    }

    fn every_block(subject: &AvroSubject) -> QuickLookAccount {
        ask(
            subject,
            QuickLookRequest {
                subject: QuickLookSubject::target(),
                detail: QuickLookDetail::All,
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
    async fn a_target_account_crosses_blocks_with_size_bands() {
        let subject = tracked().await;
        let blocks = subject.blocks().to_vec();
        let account = target(&subject);

        assert_eq!(account.row_kind, QuickLookAxisKind::BlockRange);
        assert_eq!(account.column_kind, QuickLookAxisKind::SizeBand);
        assert!(account.rows_native);
        assert!(
            !account.columns_native,
            "a column of size bands is a reading of the Blocks, not a layer Avro wrote"
        );
        assert_eq!(account.leaf_kind, QuickLookLeafKind::Block);
        assert_eq!(account.record_word, QuickLookRecordWord::Objects);
        assert_eq!(account.provenance, QuickLookProvenance::AccountDerived);
        assert_eq!(account.detail, QuickLookDetail::Folded);
        assert!(
            account.notes.iter().any(|note| note == CLASSIFIED_COLUMNS),
            "{:?}",
            account.notes
        );

        assert_eq!(account.rows.len(), blocks.len());
        assert_eq!(account.rows[0].key, "block:0");
        assert_eq!(account.rows[0].label, "#0");
        assert_eq!(account.rows[0].short, "#0");
        assert_eq!(
            account.rows[0].identity,
            Some(QuickLookIdentity::AvroBlock { block: 0 })
        );
        assert!(
            account.columns.iter().all(|head| head.identity.is_none()),
            "a band is a description of several Blocks, not an address"
        );

        // Every cell is one Block, read from the same retained inventory the
        // Data Blocks page publishes.
        assert_eq!(account.cells.len(), blocks.len());
        for cell in &account.cells {
            let block = &blocks[cell.row];
            assert_eq!(cell.load.bytes, block.stored_bytes);
            assert_eq!(cell.load.records, Some(block.object_count));
            assert_eq!(cell.load.delete_records, None);
            assert_eq!(cell.load.leaves, 1);
            assert_eq!(
                cell.identity,
                Some(QuickLookIdentity::AvroBlock {
                    block: block.ordinal
                })
            );
            assert!(cell.flags.is_empty());
            assert_eq!(
                account.columns[cell.column].key,
                format!(
                    "sizeBand:{}",
                    size_band_lower(size_band_of(block.stored_bytes))
                )
            );
        }
        assert_eq!(account.coverage_leaves(), Some(blocks.len() as u64));
        assert_eq!(
            margin(account.cells.iter().map(|cell| cell.load)).records,
            Some(subject.overview().object_count),
            "the grid counts every object the header's own overview counts"
        );
        assert!(account.cells.len() <= QUICK_LOOK_FOLDED_MAX_CELLS);
        assert_margins_reconcile(&account);
    }

    #[tokio::test]
    async fn a_block_stands_in_the_power_of_two_band_its_stored_size_falls_in() {
        // Bands 0, 1, 3 and 5: under a kibibyte, one to two, four to eight, and
        // sixteen to thirty-two.
        let (_scratch, subject) = synthetic(&[100, 1_500, 5_000, 40_000, 900, 1_400]).await;
        let account = target(&subject);

        assert_eq!(
            account
                .columns
                .iter()
                .map(|head| head.label.as_str())
                .collect::<Vec<_>>(),
            vec!["< 1 KiB", "1–2 KiB", "4–8 KiB", "32–64 KiB"],
            "an unoccupied band is omitted rather than drawn empty"
        );
        assert_eq!(
            account
                .columns
                .iter()
                .map(|head| head.key.as_str())
                .collect::<Vec<_>>(),
            vec![
                "sizeBand:0",
                "sizeBand:1024",
                "sizeBand:4096",
                "sizeBand:32768"
            ]
        );
        assert_eq!(
            account
                .columns
                .iter()
                .map(|head| head.load.leaves)
                .collect::<Vec<_>>(),
            vec![2, 2, 1, 1],
            "a band weighs every Block that fell in it"
        );
        assert_margins_reconcile(&account);
    }

    #[tokio::test]
    async fn a_tall_block_axis_folds_into_at_most_the_rows_the_folded_state_draws() {
        let (_scratch, subject) = synthetic(&vec![64_u64; 200]).await;
        let account = target(&subject);

        assert_eq!(subject.overview().block_count, 200);
        assert_eq!(account.rows.len(), QUICK_LOOK_FOLDED_MAX_ROWS);
        assert!(account.cells.len() <= QUICK_LOOK_FOLDED_MAX_CELLS);
        assert!(
            account
                .notes
                .iter()
                .any(|note| note == "200 Data Blocks folded into 24 ranges"),
            "{:?}",
            account.notes
        );

        let folded = &account.rows[0];
        assert_eq!(folded.folded, Some(8));
        assert_eq!(folded.key, "rows:0-7");
        assert_eq!(folded.label, "#0 → #7");
        assert!(
            folded.identity.is_none(),
            "a range may not carry one Block's identity"
        );
        assert!(
            account.cells.iter().all(|cell| cell.identity.is_none()),
            "a folded crossing stands for several Blocks and opens none of them"
        );
        assert_eq!(account.coverage_leaves(), Some(200));
        assert_margins_reconcile(&account);
    }

    /// Once every Block is asked for, nothing is elided: each is a row of its
    /// own and each cell is an address again.
    #[tokio::test]
    async fn the_all_state_draws_every_block_the_fold_stood_over() {
        let (_scratch, subject) = synthetic(&vec![64_u64; 200]).await;
        let folded = target(&subject);
        let account = every_block(&subject);

        assert_eq!(account.detail, QuickLookDetail::All);
        assert_eq!(account.rows.len(), 200);
        assert!(account.rows.iter().all(|head| head.folded.is_none()));
        assert_eq!(
            account.rows[6].identity,
            Some(QuickLookIdentity::AvroBlock { block: 6 })
        );
        assert_eq!(
            account.cells[6].identity,
            Some(QuickLookIdentity::AvroBlock { block: 6 }),
            "one Block per row is one address per cell"
        );
        assert_eq!(account.cells.len(), 200);
        assert!(
            account
                .notes
                .iter()
                .all(|note| !note.contains("folded into")),
            "{:?}",
            account.notes
        );
        assert!(
            account.ribbon.is_some(),
            "both states are the same subject, so both carry the header's lineage"
        );
        assert_eq!(account.coverage_leaves(), folded.coverage_leaves());
        assert_eq!(
            margin(account.rows.iter().map(|head| head.load)),
            margin(folded.rows.iter().map(|head| head.load)),
            "the two states weigh one file"
        );
        assert_margins_reconcile(&account);

        // A layer short enough to fold nothing answers both states alike.
        let tracked = tracked().await;
        assert_eq!(
            every_block(&tracked).rows.len(),
            target(&tracked).rows.len()
        );
    }

    #[tokio::test]
    async fn a_target_account_carries_the_files_own_metadata_lineage() {
        let subject = tracked().await;
        let overview = subject.overview();
        let account = target(&subject);
        let ribbon = account.ribbon.expect("a target carries its own lineage");

        assert_eq!(ribbon.len(), 2);
        assert!(ribbon.len() <= QUICK_LOOK_MAX_RIBBON_HEADS);
        assert!(
            ribbon
                .iter()
                .all(|head| head.members.is_empty() && head.chain),
            "the header and its schema are drawn joined"
        );
        assert_eq!(ribbon[0].kind, QuickLookRibbonHeadKind::Header);
        assert_eq!(ribbon[0].label, "Header");
        assert_eq!(ribbon[0].bytes, overview.header_bytes);
        assert!(ribbon[0].bytes > 0);
        assert_eq!(ribbon[0].lead.as_deref(), Some(overview.codec.as_str()));

        assert_eq!(ribbon[1].kind, QuickLookRibbonHeadKind::WriterSchema);
        assert_eq!(ribbon[1].bytes, subject.writer_schema_json().len() as u64);
        let root = subject
            .schema_page(0, 1)
            .items
            .into_iter()
            .next()
            .expect("a staged OCF retains its root schema node");
        assert_eq!(
            ribbon[1].lead.as_deref(),
            Some(root.name.as_deref().unwrap_or(root.kind.as_str()))
        );

        // A synthetic record names itself, which is what the chip prints.
        let (_scratch, named) = synthetic(&[64]).await;
        let named = target(&named)
            .ribbon
            .expect("a target carries its own lineage");
        assert_eq!(named[1].lead.as_deref(), Some("synthetic"));
        assert_eq!(named[0].lead.as_deref(), Some("null"));
    }

    #[tokio::test]
    async fn a_subject_this_format_does_not_own_is_rejected_rather_than_drawn() {
        let subject = tracked().await;
        for (foreign, expected) in [
            (QuickLookSubject::OrcStripe { stripe: 0 }, "no ORC node"),
            (
                QuickLookSubject::OrcColumn {
                    stripe: 0,
                    column: 0,
                },
                "no ORC node",
            ),
            (
                QuickLookSubject::ParquetRowGroup { row_group: 0 },
                "no Parquet node",
            ),
            (
                QuickLookSubject::PaimonPartition {
                    partition_reference: "paimon-partition-1".to_string(),
                },
                "no Paimon node",
            ),
        ] {
            let error = quick_look_account(
                &subject,
                &QuickLookRequest {
                    subject: foreign,
                    detail: QuickLookDetail::Folded,
                },
            )
            .expect_err("a subject of another format is rejected, not answered");
            assert!(error.contains("Avro file"), "{error}");
            assert!(error.contains(expected), "{error}");
        }
    }

    /// The folded picture is `complete` for every retained Avro Session,
    /// because Open rejects a Block population past its budget instead of
    /// publishing a prefix and a folded axis of any length is drawn rather than
    /// refused — and a file with no Block at all is an empty reading rather
    /// than a failed one.
    #[tokio::test]
    async fn an_avro_open_that_published_at_all_retains_every_block_it_holds() {
        let subject = tracked().await;
        assert!(matches!(
            target(&subject).coverage,
            QuickLookCoverage::Complete { .. }
        ));

        let (_scratch, empty) = synthetic(&[]).await;
        let account = target(&empty);
        assert_eq!(account.coverage_leaves(), Some(0));
        assert!(account.rows.is_empty() && account.columns.is_empty() && account.cells.is_empty());
        assert!(
            account
                .notes
                .iter()
                .any(|note| note.contains("no Data Block")),
            "{:?}",
            account.notes
        );
        assert!(
            account.ribbon.is_some(),
            "the header's lineage survives a file with no Block, because it was never read from one"
        );

        let scratch = ScratchAvro(std::env::temp_dir().join(format!(
            "prisena-quick-look-budget-{}-{}.avro",
            std::process::id(),
            NEXT_SCRATCH_FILE.fetch_add(1, Ordering::Relaxed)
        )));
        let (source, _) = synthetic(&[64, 64, 64]).await;
        std::fs::copy(&source.0, &scratch.0).expect("the narrowed fixture should be copied");
        let file = tokio::fs::File::open(&scratch.0)
            .await
            .expect("the narrowed fixture should open");
        let staged = stage_avro_open(
            LocalAvroInput::new(file),
            "avro-quick-look-narrow",
            &AvroOpenBudget {
                blocks: 2,
                ..budget()
            },
            &runtime(),
        )
        .await;
        let Err(error) = staged else {
            panic!("a Block budget below the file's own count rejects Open rather than capping it");
        };
        assert!(error.contains("exceeds Open policy"), "{error}");
    }

    #[tokio::test]
    async fn the_account_serializes_as_the_frontend_contract() {
        let subject = tracked().await;
        let json = serde_json::to_value(target(&subject)).expect("an account should serialize");

        assert_eq!(json["subject"]["kind"], "target");
        assert_eq!(json["rowKind"], "blockRange");
        assert_eq!(json["columnKind"], "sizeBand");
        assert_eq!(json["rowsNative"], true);
        assert_eq!(json["columnsNative"], false);
        assert_eq!(json["leafKind"], "block");
        assert_eq!(json["recordWord"], "objects");
        assert_eq!(json["provenance"], "accountDerived");
        assert_eq!(json["coverage"]["kind"], "complete");
        assert_eq!(json["detail"], "folded");
        assert!(json.get("range").is_none());
        assert!(json["notes"].is_array());
        assert!(json.get("row_kind").is_none());
        assert!(json.get("record_word").is_none());

        let row = &json["rows"][0];
        assert_eq!(row["identity"]["kind"], "avroBlock");
        assert_eq!(row["identity"]["block"], 0);
        assert!(row["folded"].is_null());
        assert!(row["load"]["records"].is_number());
        assert!(row["load"]["deleteRecords"].is_null());
        assert!(row["load"].get("delete_records").is_none());

        let cell = &json["cells"][0];
        assert_eq!(cell["identity"]["kind"], "avroBlock");
        assert!(cell["flags"].as_array().expect("flags").is_empty());
        assert!(cell["load"]["leaves"].is_number());

        let ribbon = json["ribbon"].as_array().expect("a ribbon is a list");
        assert_eq!(ribbon[0]["kind"], "header");
        assert_eq!(ribbon[1]["kind"], "writerSchema");
        assert_eq!(ribbon[0]["chain"], true);
        assert!(ribbon[0]["members"].as_array().expect("members").is_empty());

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
