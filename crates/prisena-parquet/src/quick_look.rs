//! The Quick Look Account for one retained Parquet subject (ADR-0087).
//!
//! A picture is a *projection*, never a read: everything below is derived from
//! the footer and the physical Page inventory this Session already retained at
//! Open, so the module performs no stat, no open and no read and can answer
//! after the source has changed underneath it.
//!
//! The contract, its bounds and the rules that fold an axis, weigh a head and
//! bound verbatim evidence are format-neutral, so they live in
//! `prisena_model::quick_look` and are re-exported here: `prisena-core` and the
//! Tauri façade import the shapes from one place, and every format projection
//! folds by the same arithmetic instead of forking it.
//!
//! Every head is the sum of the cells it stands for, on every subject. A Row
//! Group declares its own row count and a Column Chunk its own compressed size,
//! and neither is published here: the account states one record word, so a row
//! margin that counted rows beside a column margin that counted values would be
//! two totals of two different things drawn as one grid. The Row Group's row
//! count is a fact of the Row Group's own page.

use prisena_model::CommandResult;
use prisena_model::quick_look::{AxisHead, NoteBook, Projection, SourceCell, bounded_utf8};

pub use prisena_model::quick_look::{
    QUICK_LOOK_ALL_MAX_CELLS, QUICK_LOOK_ALL_MAX_COLUMNS, QUICK_LOOK_ALL_MAX_ROWS,
    QUICK_LOOK_FOLDED_MAX_CELLS, QUICK_LOOK_FOLDED_MAX_COLUMNS, QUICK_LOOK_FOLDED_MAX_ROWS,
    QUICK_LOOK_MAX_LABEL_BYTES, QUICK_LOOK_MAX_LEAD_BYTES, QUICK_LOOK_MAX_RIBBON_HEADS,
    QUICK_LOOK_MAX_RIBBON_MEMBERS, QuickLookAccount, QuickLookAxisKind, QuickLookCell,
    QuickLookCoverage, QuickLookDetail, QuickLookFlag, QuickLookHead, QuickLookIdentity,
    QuickLookLeafKind, QuickLookLoad, QuickLookProvenance, QuickLookRecordWord, QuickLookRequest,
    QuickLookRibbonHead, QuickLookRibbonHeadKind, QuickLookRibbonMember, QuickLookSubject,
};

use crate::ParquetSubject;
use crate::inspection::ParquetPageInventory;

// ---------------------------------------------------------------------------
// Projection
// ---------------------------------------------------------------------------

/// Project one bounded Quick Look Account from a retained Parquet subject.
///
/// Pure: the arena, the footer and the physical Page inventory were all
/// captured at Open, so nothing here touches the source.
pub fn quick_look_account(
    subject: &ParquetSubject,
    request: &QuickLookRequest,
) -> CommandResult<QuickLookAccount> {
    match &request.subject {
        QuickLookSubject::Target => target_account(subject, request.detail),
        QuickLookSubject::ParquetRowGroup { row_group } => {
            pages_account(subject, *row_group, None, request.detail)
        }
        QuickLookSubject::ParquetColumnChunk { row_group, column } => {
            pages_account(subject, *row_group, Some(*column), request.detail)
        }
        QuickLookSubject::OrcStripe { .. } | QuickLookSubject::OrcColumn { .. } => Err(
            "This subject is a Parquet file, so it has no ORC node to draw a Quick Look Account for"
                .to_string(),
        ),
        QuickLookSubject::PaimonPartition { .. } | QuickLookSubject::PaimonBucket { .. } => Err(
            "This subject is a Parquet file, so it has no Paimon node to draw a Quick Look Account for"
                .to_string(),
        ),
    }
}

/// Row Groups × leaf Columns, one cell per Column Chunk.
///
/// This is the one picture whose column heads open something. A leaf Column is
/// a node of the file's schema, and the Schema field page is its page; beneath
/// the target a "column" is a page position or the chunk's own row, neither of
/// which is that node.
fn target_account(
    subject: &ParquetSubject,
    detail: QuickLookDetail,
) -> CommandResult<QuickLookAccount> {
    let arena = subject.structure.as_ref();
    let mut notes = NoteBook::default();

    let rows = arena
        .row_groups
        .iter()
        .map(|group| {
            let ordinal = group.ordinal;
            AxisHead {
                key: format!("rowGroup:{ordinal}"),
                label: notes.bounded(ordinal.to_string(), QUICK_LOOK_MAX_LABEL_BYTES),
                short: notes.bounded(format!("rg{ordinal}"), QUICK_LOOK_MAX_LABEL_BYTES),
                identity: Some(QuickLookIdentity::ParquetRowGroup { row_group: ordinal }),
            }
        })
        .collect::<Vec<_>>();

    let mut without_destination = 0_usize;
    let columns = leaf_column_paths(subject)
        .into_iter()
        .enumerate()
        .map(|(ordinal, path)| {
            let identity = match column_field_id(&path) {
                Some(field_id) => Some(QuickLookIdentity::ParquetColumn {
                    column: ordinal,
                    field_id: field_id.to_string(),
                }),
                None => {
                    without_destination += 1;
                    None
                }
            };
            let label = non_empty(path.clone(), || format!("column {ordinal}"));
            let short = non_empty(trailing_path_segment(&path), || label.clone());
            AxisHead {
                key: format!("column:{ordinal}"),
                label: notes.bounded(label, QUICK_LOOK_MAX_LABEL_BYTES),
                short: notes.bounded(short, QUICK_LOOK_MAX_LABEL_BYTES),
                identity,
            }
        })
        .collect::<Vec<_>>();
    if without_destination > 0 {
        notes.state(format!(
            "{without_destination} Columns open no Schema field page: a field is addressed by the leaf's whole path, and theirs is empty or longer than {QUICK_LOOK_MAX_LABEL_BYTES} UTF-8 bytes"
        ));
    }

    let mut cells = Vec::new();
    for (row_group, chunks) in arena.column_chunks.iter().enumerate() {
        for chunk in chunks {
            let column = chunk.ordinal;
            if column >= columns.len() {
                continue;
            }
            let inventory = page_inventory(subject, row_group, column);
            let leaves = inventory.map_or(0, |pages| pages.page_count() as u64);
            let dictionary =
                inventory.is_some_and(|pages| pages.page_facts().any(|page| page.dictionary));
            cells.push(SourceCell {
                row: row_group,
                column,
                load: QuickLookLoad {
                    bytes: chunk.compressed_bytes,
                    records: Some(chunk.values),
                    delete_records: None,
                    leaves,
                },
                identity: Some(QuickLookIdentity::ParquetColumnChunk { row_group, column }),
                flags: if dictionary {
                    vec![QuickLookFlag::Dictionary]
                } else {
                    Vec::new()
                },
                // A Column Chunk's Pages are this picture's leaves, which the
                // load already counts; it declares no second population.
                nested: None,
            });
        }
    }

    Projection {
        subject: QuickLookSubject::Target,
        row_kind: QuickLookAxisKind::RowGroup,
        column_kind: QuickLookAxisKind::Column,
        rows_native: true,
        columns_native: true,
        leaf_kind: QuickLookLeafKind::Page,
        record_word: QuickLookRecordWord::Values,
        row_noun: "Row Groups",
        column_noun: "Columns",
        rows,
        columns,
        cells,
        // Both states of detail are the same subject, so both carry the
        // target's own lineage.
        ribbon: Some(parquet_ribbon(subject)),
    }
    .finish(detail, notes)
}

/// Column Chunks × page positions, one cell per physical Page.
///
/// `column` narrows the rows to the one chunk, which is what makes a Column
/// Chunk's own picture a single row rather than a diagonal.
fn pages_account(
    subject: &ParquetSubject,
    row_group: usize,
    column: Option<usize>,
    detail: QuickLookDetail,
) -> CommandResult<QuickLookAccount> {
    let arena = subject.structure.as_ref();
    let chunks = arena.column_chunks.get(row_group).ok_or_else(|| {
        format!(
            "Row group {row_group} does not exist (file has {} row groups)",
            arena.row_groups.len()
        )
    })?;
    let ordinals: Vec<usize> = match column {
        None => (0..chunks.len()).collect(),
        Some(column) => {
            if column >= chunks.len() {
                return Err(format!(
                    "Column chunk {column} does not exist in row group {row_group} (row group has {} columns)",
                    chunks.len()
                ));
            }
            vec![column]
        }
    };

    let inventories: Vec<Option<&ParquetPageInventory>> = ordinals
        .iter()
        .map(|ordinal| page_inventory(subject, row_group, *ordinal))
        .collect();
    let positions = PagePositions::of(&inventories);

    let mut notes = NoteBook::default();
    let mut cells = Vec::new();
    let mut rows = Vec::with_capacity(ordinals.len());
    for (row, ordinal) in ordinals.iter().copied().enumerate() {
        let chunk = &chunks[ordinal];
        let inventory = inventories[row];
        if let Some(pages) = inventory {
            for (index, page) in pages.page_facts().enumerate() {
                let records = match (page.num_values, page.num_rows) {
                    (Some(values), _) => Some(values),
                    // A Data Page V2 whose header lost its value count still
                    // declares its rows. Reporting that is honest only if the
                    // account says which reading it is.
                    (None, Some(rows)) => {
                        notes.state(
                            "Some physical Pages declare only a row count; that count is their record reading here."
                                .to_string(),
                        );
                        Some(rows)
                    }
                    (None, None) => None,
                };
                cells.push(SourceCell {
                    row,
                    column: positions.position_of(index, inventory),
                    load: QuickLookLoad {
                        bytes: page.compressed_bytes,
                        records,
                        delete_records: None,
                        leaves: 1,
                    },
                    identity: Some(QuickLookIdentity::ParquetPage {
                        row_group,
                        column: ordinal,
                        page: page.ordinal,
                    }),
                    flags: if page.dictionary {
                        vec![QuickLookFlag::Dictionary]
                    } else {
                        Vec::new()
                    },
                    // A Page is a leaf: there is nothing beneath it to count.
                    nested: None,
                });
            }
        }
        let label = non_empty(chunk.path.clone(), || format!("column {ordinal}"));
        let short = non_empty(trailing_path_segment(&chunk.path), || label.clone());
        rows.push(AxisHead {
            key: format!("column:{ordinal}"),
            label: notes.bounded(label, QUICK_LOOK_MAX_LABEL_BYTES),
            short: notes.bounded(short, QUICK_LOOK_MAX_LABEL_BYTES),
            identity: Some(QuickLookIdentity::ParquetColumnChunk {
                row_group,
                column: ordinal,
            }),
        });
    }

    let columns = positions
        .labels()
        .map(|label| AxisHead {
            key: format!("pagePosition:{label}"),
            label: label.clone(),
            short: label,
            identity: None,
        })
        .collect::<Vec<_>>();

    Projection {
        subject: match column {
            None => QuickLookSubject::ParquetRowGroup { row_group },
            Some(column) => QuickLookSubject::ParquetColumnChunk { row_group, column },
        },
        row_kind: QuickLookAxisKind::Column,
        column_kind: QuickLookAxisKind::PagePosition,
        rows_native: true,
        columns_native: true,
        leaf_kind: QuickLookLeafKind::Page,
        record_word: QuickLookRecordWord::Values,
        row_noun: "Column Chunks",
        column_noun: "page positions",
        rows,
        columns,
        cells,
        ribbon: None,
    }
    .finish(detail, notes)
}

/// The target's own metadata lineage: footer → column index → offset index →
/// bloom filters, each a memberless head so the card draws them joined.
fn parquet_ribbon(subject: &ParquetSubject) -> Vec<QuickLookRibbonHead> {
    let metadata = subject.metadata.as_ref();
    let mut has_column_index = false;
    let mut has_offset_index = false;
    let mut bloom_filter_chunks = 0_u64;
    for row_group in metadata.row_groups() {
        for column in row_group.columns() {
            has_column_index |= column.column_index_offset().is_some();
            has_offset_index |= column.offset_index_offset().is_some();
            bloom_filter_chunks = bloom_filter_chunks
                .saturating_add(u64::from(column.bloom_filter_offset().is_some()));
        }
    }

    let head = |key: &str, kind: QuickLookRibbonHeadKind, label: &str, lead: String, bytes: u64| {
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
    let declared = |present: bool| if present { "present" } else { "absent" }.to_string();

    vec![
        head(
            "footer",
            QuickLookRibbonHeadKind::Footer,
            "Footer",
            format!("v{}", metadata.file_metadata().version()),
            subject.footer_bytes,
        ),
        head(
            "columnIndex",
            QuickLookRibbonHeadKind::ColumnIndex,
            "Column index",
            declared(has_column_index),
            // Column Index content is declared in the footer but never retained
            // separately, so the only honest byte reading is none.
            0,
        ),
        head(
            "offsetIndex",
            QuickLookRibbonHeadKind::OffsetIndex,
            "Offset index",
            declared(has_offset_index),
            subject.offset_index_retained_bytes(),
        ),
        head(
            "bloomFilters",
            QuickLookRibbonHeadKind::BloomFilters,
            "Bloom filters",
            format!("{bloom_filter_chunks} chunks"),
            0,
        ),
    ]
}

// ---------------------------------------------------------------------------
// Page positions
// ---------------------------------------------------------------------------

/// The page positions one set of Column Chunks was written at.
///
/// A Column Chunk's dictionary Page is always its first, so `dict` is a column
/// of its own and every later Page keeps its file order. A chunk that wrote no
/// dictionary simply starts at `p0`, which is why the two are the same picture.
struct PagePositions {
    dictionary: bool,
    data_positions: usize,
}

impl PagePositions {
    fn of(inventories: &[Option<&ParquetPageInventory>]) -> Self {
        let mut dictionary = false;
        let mut data_positions = 0;
        for inventory in inventories {
            // A leading dictionary Page exists only when the chunk has pages,
            // so the subtraction below never underflows.
            let leading = leading_dictionary(*inventory);
            dictionary |= leading;
            let count = inventory.map_or(0, |pages| pages.page_count());
            data_positions = data_positions.max(count - usize::from(leading));
        }
        Self {
            dictionary,
            data_positions,
        }
    }

    fn position_of(&self, index: usize, inventory: Option<&ParquetPageInventory>) -> usize {
        let leading = leading_dictionary(inventory);
        if leading && index == 0 {
            return 0;
        }
        usize::from(self.dictionary) + index - usize::from(leading)
    }

    fn labels(&self) -> impl Iterator<Item = String> {
        self.dictionary
            .then(|| "dict".to_string())
            .into_iter()
            .chain((0..self.data_positions).map(|position| format!("p{position}")))
    }
}

fn leading_dictionary(inventory: Option<&ParquetPageInventory>) -> bool {
    inventory.is_some_and(|pages| {
        pages
            .page_facts()
            .next()
            .is_some_and(|page| page.dictionary)
    })
}

// ---------------------------------------------------------------------------
// Retained-arena readings
// ---------------------------------------------------------------------------

fn page_inventory(
    subject: &ParquetSubject,
    row_group: usize,
    column: usize,
) -> Option<&ParquetPageInventory> {
    subject
        .structure
        .page_inventories
        .get(row_group)
        .and_then(|columns| columns.get(column))
}

fn leaf_column_paths(subject: &ParquetSubject) -> Vec<String> {
    subject
        .metadata
        .file_metadata()
        .schema_descr()
        .columns()
        .iter()
        .map(|column| column.path().string())
        .collect()
}

/// The Schema field a leaf Column's head opens, or none when the path is not an
/// address this account may publish.
///
/// The field id is the leaf's dotted path verbatim, because that is exactly the
/// string the Overview mints `SchemaField.id` from for the same leaf. A path
/// past the label bound is therefore refused rather than shortened: a shortened
/// path would be a well-formed address for a field that does not exist, and a
/// head that opens the wrong page is worse than a head that opens none.
fn column_field_id(path: &str) -> Option<&str> {
    (!path.is_empty() && path.len() <= QUICK_LOOK_MAX_LABEL_BYTES).then_some(path)
}

fn trailing_path_segment(path: &str) -> String {
    path.rsplit('.').next().unwrap_or(path).to_string()
}

fn non_empty(value: String, fallback: impl FnOnce() -> String) -> String {
    if value.is_empty() { fallback() } else { value }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        ParquetOverview, SchemaField, get_column_chunks, get_parquet_pages, inspect_parquet_file,
    };
    use datafusion::arrow::array::{Array, Int32Array, ListArray};
    use datafusion::arrow::datatypes::{DataType, Field, Int32Type, Schema};
    use datafusion::arrow::record_batch::RecordBatch;
    use datafusion::parquet::arrow::ArrowWriter;
    use datafusion::parquet::basic::Compression;
    use datafusion::parquet::file::properties::{WriterProperties, WriterVersion};
    use prisena_model::quick_look::margin;
    use std::fs::File;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_SCRATCH_FILE: AtomicU64 = AtomicU64::new(1);

    struct ScratchParquet(PathBuf);

    impl Drop for ScratchParquet {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    fn fixture_path() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../test-data/prisena-demo.parquet")
    }

    fn demo() -> (ParquetSubject, ParquetOverview) {
        inspect_parquet_file(&fixture_path(), 1).expect("the tracked fixture should open")
    }

    /// One synthetic subject with `row_groups` Row Groups of one row each, so a
    /// tall axis can be exercised without a tracked fixture that large.
    fn tall_subject(row_groups: usize) -> (ScratchParquet, ParquetSubject) {
        let scratch = ScratchParquet(std::env::temp_dir().join(format!(
            "prisena-quick-look-tall-{}-{}.parquet",
            std::process::id(),
            NEXT_SCRATCH_FILE.fetch_add(1, Ordering::Relaxed)
        )));
        let schema = Arc::new(Schema::new(vec![
            Field::new("id", DataType::Int32, false),
            Field::new("weight", DataType::Int32, false),
        ]));
        let count = i32::try_from(row_groups).expect("test fixture stays small");
        let batch = RecordBatch::try_new(
            Arc::clone(&schema),
            vec![
                Arc::new(Int32Array::from_iter_values(0..count)),
                Arc::new(Int32Array::from_iter_values(
                    (0..count).map(|value| value * 3),
                )),
            ],
        )
        .expect("tall fixture batch should be valid");
        let properties = WriterProperties::builder()
            .set_writer_version(WriterVersion::PARQUET_2_0)
            .set_compression(Compression::UNCOMPRESSED)
            .set_max_row_group_row_count(Some(1))
            .build();
        let file = File::create(&scratch.0).expect("tall fixture should be created");
        let mut writer = ArrowWriter::try_new(file, schema, Some(properties))
            .expect("tall fixture writer should open");
        writer.write(&batch).expect("tall fixture should write");
        writer.close().expect("tall fixture should close");
        let (subject, _) =
            inspect_parquet_file(&scratch.0, 2).expect("tall fixture should open natively");
        (scratch, subject)
    }

    /// One synthetic subject whose single Column Chunk holds far more physical
    /// Pages than the column axis may publish.
    fn many_page_subject() -> (ScratchParquet, ParquetSubject) {
        const VALUE_COUNT: i32 = 12_000;
        let scratch = ScratchParquet(std::env::temp_dir().join(format!(
            "prisena-quick-look-pages-{}-{}.parquet",
            std::process::id(),
            NEXT_SCRATCH_FILE.fetch_add(1, Ordering::Relaxed)
        )));
        let schema = Arc::new(Schema::new(vec![Field::new(
            "value",
            DataType::Int32,
            false,
        )]));
        let batch = RecordBatch::try_new(
            Arc::clone(&schema),
            vec![Arc::new(Int32Array::from_iter_values(0..VALUE_COUNT))],
        )
        .expect("page fixture batch should be valid");
        let properties = WriterProperties::builder()
            .set_writer_version(WriterVersion::PARQUET_2_0)
            .set_compression(Compression::UNCOMPRESSED)
            .set_dictionary_enabled(false)
            .set_data_page_row_count_limit(64)
            .set_write_batch_size(64)
            .build();
        let file = File::create(&scratch.0).expect("page fixture should be created");
        let mut writer = ArrowWriter::try_new(file, schema, Some(properties))
            .expect("page fixture writer should open");
        writer.write(&batch).expect("page fixture should write");
        writer.close().expect("page fixture should close");
        let (subject, _) =
            inspect_parquet_file(&scratch.0, 3).expect("page fixture should open natively");
        (scratch, subject)
    }

    /// One synthetic subject whose second leaf is named past the label bound, so
    /// the head that would open its Schema field page has no path it may
    /// publish. Returns the name the file was written with.
    fn long_column_path_subject() -> (ScratchParquet, ParquetSubject, String) {
        let long_name = "z".repeat(QUICK_LOOK_MAX_LABEL_BYTES + 1);
        let scratch = ScratchParquet(std::env::temp_dir().join(format!(
            "prisena-quick-look-long-path-{}-{}.parquet",
            std::process::id(),
            NEXT_SCRATCH_FILE.fetch_add(1, Ordering::Relaxed)
        )));
        let schema = Arc::new(Schema::new(vec![
            Field::new("id", DataType::Int32, false),
            Field::new(&long_name, DataType::Int32, false),
        ]));
        let batch = RecordBatch::try_new(
            Arc::clone(&schema),
            vec![
                Arc::new(Int32Array::from_iter_values(0..4)),
                Arc::new(Int32Array::from_iter_values(4..8)),
            ],
        )
        .expect("long path fixture batch should be valid");
        let properties = WriterProperties::builder()
            .set_writer_version(WriterVersion::PARQUET_2_0)
            .set_compression(Compression::UNCOMPRESSED)
            .build();
        let file = File::create(&scratch.0).expect("long path fixture should be created");
        let mut writer = ArrowWriter::try_new(file, schema, Some(properties))
            .expect("long path fixture writer should open");
        writer
            .write(&batch)
            .expect("long path fixture should write");
        writer.close().expect("long path fixture should close");
        let (subject, _) =
            inspect_parquet_file(&scratch.0, 5).expect("long path fixture should open natively");
        (scratch, subject, long_name)
    }

    /// One synthetic subject with a repeated column, so a leaf's value count and
    /// the file's row count are deliberately different numbers.
    fn repeated_column_subject() -> (ScratchParquet, ParquetSubject, ParquetOverview) {
        let scratch = ScratchParquet(std::env::temp_dir().join(format!(
            "prisena-quick-look-repeated-{}-{}.parquet",
            std::process::id(),
            NEXT_SCRATCH_FILE.fetch_add(1, Ordering::Relaxed)
        )));
        let tags = ListArray::from_iter_primitive::<Int32Type, _, _>(vec![
            Some(vec![Some(1), Some(2), Some(3)]),
            Some(vec![]),
            Some(vec![Some(4)]),
            None,
            Some(vec![Some(5), Some(6)]),
            Some(vec![Some(7), Some(8), Some(9), Some(10)]),
        ]);
        let schema = Arc::new(Schema::new(vec![
            Field::new("id", DataType::Int32, false),
            Field::new("tags", tags.data_type().clone(), true),
        ]));
        let batch = RecordBatch::try_new(
            Arc::clone(&schema),
            vec![
                Arc::new(Int32Array::from_iter_values(0..6)),
                Arc::new(tags) as _,
            ],
        )
        .expect("repeated fixture batch should be valid");
        let properties = WriterProperties::builder()
            .set_writer_version(WriterVersion::PARQUET_2_0)
            .set_compression(Compression::UNCOMPRESSED)
            .build();
        let file = File::create(&scratch.0).expect("repeated fixture should be created");
        let mut writer = ArrowWriter::try_new(file, schema, Some(properties))
            .expect("repeated fixture writer should open");
        writer.write(&batch).expect("repeated fixture should write");
        writer.close().expect("repeated fixture should close");
        let (subject, overview) =
            inspect_parquet_file(&scratch.0, 4).expect("repeated fixture should open natively");
        (scratch, subject, overview)
    }

    /// Every leaf of the Overview's own schema tree, in schema order: the ids
    /// the Schema field page is addressed by, minted by the Overview and not by
    /// this module.
    fn schema_leaf_ids(fields: &[SchemaField]) -> Vec<String> {
        fields
            .iter()
            .flat_map(|field| {
                if field.children.is_empty() {
                    vec![field.id.clone()]
                } else {
                    schema_leaf_ids(&field.children)
                }
            })
            .collect()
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

    fn target(subject: &ParquetSubject) -> QuickLookAccount {
        ask(subject, QuickLookSubject::Target)
    }

    fn ask(subject: &ParquetSubject, request: QuickLookSubject) -> QuickLookAccount {
        asked(subject, request, QuickLookDetail::Folded)
    }

    fn asked(
        subject: &ParquetSubject,
        request: QuickLookSubject,
        detail: QuickLookDetail,
    ) -> QuickLookAccount {
        quick_look_account(
            subject,
            &QuickLookRequest {
                subject: request,
                detail,
            },
        )
        .expect("the account should project")
    }

    #[test]
    fn a_target_account_crosses_row_groups_with_leaf_columns() {
        let (subject, overview) = demo();
        let counts = subject.structure_counts();
        let account = target(&subject);

        assert_eq!(account.rows.len(), counts.row_groups);
        assert_eq!(account.columns.len(), overview.leaf_column_count);
        assert_eq!(
            account.cells.len(),
            counts.row_groups * overview.leaf_column_count
        );
        assert_eq!(account.cells.len(), counts.column_chunks);
        assert_eq!(account.row_kind, QuickLookAxisKind::RowGroup);
        assert_eq!(account.column_kind, QuickLookAxisKind::Column);
        assert!(account.rows_native && account.columns_native);
        assert_eq!(account.leaf_kind, QuickLookLeafKind::Page);
        assert_eq!(account.record_word, QuickLookRecordWord::Values);
        assert_eq!(account.provenance, QuickLookProvenance::AccountDerived);
        assert_eq!(account.detail, QuickLookDetail::Folded);
        assert!(account.notes.is_empty(), "{:?}", account.notes);

        // Every cell is one Column Chunk, read from the same retained arena the
        // Column Chunk route publishes.
        for row_group in 0..counts.row_groups {
            let chunks = get_column_chunks(&subject, row_group, 0, 500)
                .expect("the retained Column Chunk page should slice");
            for chunk in &chunks.items {
                let cell = account
                    .cells
                    .iter()
                    .find(|cell| cell.row == row_group && cell.column == chunk.ordinal)
                    .expect("every Column Chunk should have a cell");
                assert_eq!(cell.load.bytes, chunk.compressed_bytes);
                assert_eq!(cell.load.records, Some(chunk.values));
                assert_eq!(cell.load.delete_records, None);
                assert_eq!(
                    cell.identity,
                    Some(QuickLookIdentity::ParquetColumnChunk {
                        row_group,
                        column: chunk.ordinal
                    })
                );
            }
        }

        // The margins reconcile with each other, with the grid, and with the
        // Overview's own footer arithmetic.
        let cell_bytes: u64 = account.cells.iter().map(|cell| cell.load.bytes).sum();
        let cell_leaves: u64 = account.cells.iter().map(|cell| cell.load.leaves).sum();
        assert_eq!(cell_bytes, overview.compressed_bytes);
        assert_eq!(cell_leaves, counts.pages as u64);
        assert_margins_reconcile(&account);
        let row_bytes: u64 = account.rows.iter().map(|head| head.load.bytes).sum();
        assert_eq!(row_bytes, overview.compressed_bytes);
        assert_eq!(
            account.coverage_leaves(),
            Some(counts.pages as u64),
            "coverage counts every retained Page"
        );

        let first = &account.rows[0];
        assert_eq!(first.label, "0");
        assert_eq!(first.short, "rg0");
        assert_eq!(first.key, "rowGroup:0");
        assert_eq!(
            first.identity,
            Some(QuickLookIdentity::ParquetRowGroup { row_group: 0 })
        );
        assert!(first.folded.is_none());

        // A column head opens the column's own page. Its identity names the
        // leaf's ordinal on this axis and the Schema field id, which is the
        // dotted path the Overview minted for the same leaf — so the picture
        // and the Schema section address one node with one string.
        let field_ids = schema_leaf_ids(&overview.schema);
        assert_eq!(field_ids.len(), account.columns.len());
        for (ordinal, (head, field_id)) in account.columns.iter().zip(&field_ids).enumerate() {
            assert_eq!(head.key, format!("column:{ordinal}"));
            assert_eq!(head.label, *field_id, "a head's label is its own path");
            assert_eq!(
                head.identity,
                Some(QuickLookIdentity::ParquetColumn {
                    column: ordinal,
                    field_id: field_id.clone(),
                }),
                "column head {ordinal} must open its own Schema field page"
            );
        }

        // A nested leaf carries the whole path the field page is addressed by,
        // never the trailing segment its head is drawn with.
        let nested = account
            .columns
            .iter()
            .position(|head| head.label == "payment.type")
            .expect("the tracked fixture writes a struct leaf");
        assert_eq!(account.columns[nested].short, "type");
        assert_eq!(
            account.columns[nested].identity,
            Some(QuickLookIdentity::ParquetColumn {
                column: nested,
                field_id: "payment.type".to_string(),
            })
        );
    }

    /// A leaf whose path is longer than the account publishes verbatim keeps its
    /// head and loses its destination: a shortened path is a well-formed address
    /// for a field that does not exist, so the picture states how many columns
    /// were left without one rather than refusing the whole account.
    #[test]
    fn a_column_path_past_the_label_bound_opens_nothing_and_the_account_says_so() {
        let (_scratch, subject, long_name) = long_column_path_subject();
        let account = target(&subject);

        assert!(long_name.len() > QUICK_LOOK_MAX_LABEL_BYTES);
        assert_eq!(account.columns.len(), 2);
        assert_eq!(
            account.columns[0].identity,
            Some(QuickLookIdentity::ParquetColumn {
                column: 0,
                field_id: "id".to_string(),
            }),
            "a path inside the bound still opens its field page"
        );

        let shortened = &account.columns[1];
        assert!(shortened.label.len() <= QUICK_LOOK_MAX_LABEL_BYTES);
        assert!(shortened.label.ends_with('…'));
        assert!(
            shortened.identity.is_none(),
            "a shortened path is not the address of the field it was shortened from"
        );
        assert!(
            account.notes.iter().any(|note| note
                == "1 Columns open no Schema field page: a field is addressed by the leaf's whole path, and theirs is empty or longer than 128 UTF-8 bytes"),
            "{:?}",
            account.notes
        );
        // The head is still a head: it weighs its own cells like every other.
        assert_margins_reconcile(&account);
    }

    #[test]
    fn every_head_weighs_the_cells_it_stands_for_even_when_values_outnumber_rows() {
        let (_scratch, subject, overview) = repeated_column_subject();
        let account = target(&subject);

        // A repeated leaf writes one value per list element, so this file's
        // value count and its row count are deliberately different numbers.
        // That is the case a margin of row counts would have drawn wrong.
        let records = margin(account.rows.iter().map(|head| head.load))
            .records
            .expect("every leaf declares its values");
        assert_eq!(overview.row_count, 6);
        assert!(records > overview.row_count, "{records} values over 6 rows");
        assert_ne!(account.rows[0].load.records, Some(overview.row_count));
        assert_margins_reconcile(&account);

        // The same rule holds for every subject beneath the target.
        assert_margins_reconcile(&ask(
            &subject,
            QuickLookSubject::ParquetRowGroup { row_group: 0 },
        ));
        for column in 0..account.columns.len() {
            assert_margins_reconcile(&ask(
                &subject,
                QuickLookSubject::ParquetColumnChunk {
                    row_group: 0,
                    column,
                },
            ));
        }
    }

    #[test]
    fn a_target_account_carries_the_files_own_metadata_lineage() {
        let (subject, overview) = demo();
        let account = target(&subject);
        let ribbon = account.ribbon.expect("a target carries its own lineage");

        assert_eq!(ribbon.len(), 4);
        assert!(ribbon.len() <= QUICK_LOOK_MAX_RIBBON_HEADS);
        assert!(
            ribbon
                .iter()
                .all(|head| head.members.is_empty() && head.chain)
        );
        assert_eq!(ribbon[0].kind, QuickLookRibbonHeadKind::Footer);
        assert_eq!(ribbon[0].bytes, overview.footer_bytes);
        assert_eq!(ribbon[1].kind, QuickLookRibbonHeadKind::ColumnIndex);
        assert_eq!(
            ribbon[1].lead.as_deref(),
            Some(if overview.has_column_index {
                "present"
            } else {
                "absent"
            })
        );
        assert_eq!(ribbon[2].kind, QuickLookRibbonHeadKind::OffsetIndex);
        assert_eq!(ribbon[2].bytes, subject.offset_index_retained_bytes());
        assert_eq!(
            ribbon[2].lead.as_deref(),
            Some(if overview.has_offset_index {
                "present"
            } else {
                "absent"
            })
        );
        assert_eq!(ribbon[3].kind, QuickLookRibbonHeadKind::BloomFilters);
        assert!(
            ribbon[3]
                .lead
                .as_deref()
                .is_some_and(|lead| lead.ends_with(" chunks"))
        );

        // A layer beneath the target inherits nothing.
        assert!(
            ask(&subject, QuickLookSubject::ParquetRowGroup { row_group: 0 })
                .ribbon
                .is_none()
        );
    }

    #[test]
    fn a_row_group_account_crosses_column_chunks_with_page_positions() {
        let (subject, overview) = demo();
        let account = ask(&subject, QuickLookSubject::ParquetRowGroup { row_group: 0 });

        assert_eq!(account.row_kind, QuickLookAxisKind::Column);
        assert_eq!(account.column_kind, QuickLookAxisKind::PagePosition);
        assert!(account.columns_native);
        assert_eq!(account.rows.len(), overview.leaf_column_count);
        assert_eq!(account.columns[0].label, "dict");
        assert_eq!(account.columns[1].label, "p0");
        assert!(
            account
                .columns
                .iter()
                .skip(1)
                .enumerate()
                .all(|(position, head)| head.label == format!("p{position}"))
        );
        // Beneath the target a column is a page position, not a leaf Column, so
        // nothing on this axis opens a Schema field page.
        assert!(
            account.columns.iter().all(|head| head.identity.is_none()),
            "a page position is a position rather than a node with its own page"
        );

        // Every cell is one physical Page, and its identity is the exact
        // ordinal the Page route already addresses.
        let mut counted = 0_u64;
        for (column, head) in account.rows.iter().enumerate() {
            assert_eq!(
                head.identity,
                Some(QuickLookIdentity::ParquetColumnChunk {
                    row_group: 0,
                    column
                })
            );
            let pages = get_parquet_pages(&subject, 0, column, 0, 500)
                .expect("the retained Page inventory should slice");
            let pages = serde_json::to_value(&pages).expect("Page evidence should serialize");
            let total = pages["total"]
                .as_u64()
                .expect("a Page page states its total");
            counted += total;
            assert_eq!(head.load.leaves, total);
        }
        assert_eq!(account.cells.len() as u64, counted);
        assert_eq!(account.coverage_leaves(), Some(counted));

        for cell in &account.cells {
            let Some(QuickLookIdentity::ParquetPage {
                row_group,
                column,
                page,
            }) = cell.identity
            else {
                panic!("every native page cell carries a Page identity");
            };
            assert_eq!(row_group, 0);
            let sliced = get_parquet_pages(&subject, row_group, column, page, 1)
                .expect("the identity should address a retained Page");
            let sliced = serde_json::to_value(&sliced).expect("Page evidence should serialize");
            assert_eq!(sliced["items"][0]["ordinal"], page);
            assert_eq!(sliced["items"][0]["compressedBytes"], cell.load.bytes);
            assert_eq!(cell.load.leaves, 1);
            assert_eq!(
                cell.flags.contains(&QuickLookFlag::Dictionary),
                sliced["items"][0]["kind"] == "dictionary"
            );
            assert_eq!(
                cell.column == 0,
                cell.flags.contains(&QuickLookFlag::Dictionary),
                "the dict position holds exactly the dictionary Pages"
            );
        }
    }

    #[test]
    fn a_column_chunk_account_is_one_row_of_page_positions() {
        let (subject, _) = demo();
        let account = ask(
            &subject,
            QuickLookSubject::ParquetColumnChunk {
                row_group: 1,
                column: 2,
            },
        );

        assert_eq!(account.rows.len(), 1);
        assert_eq!(
            account.rows[0].identity,
            Some(QuickLookIdentity::ParquetColumnChunk {
                row_group: 1,
                column: 2
            })
        );
        assert!(account.ribbon.is_none());
        assert!(
            account.columns.iter().all(|head| head.identity.is_none()),
            "a Column Chunk's picture crosses page positions, which open nothing"
        );
        assert!(account.cells.iter().all(|cell| cell.row == 0));
        let pages = serde_json::to_value(
            get_parquet_pages(&subject, 1, 2, 0, 500).expect("the chunk's Pages should slice"),
        )
        .expect("Page evidence should serialize");
        assert_eq!(
            account.cells.len() as u64,
            pages["total"]
                .as_u64()
                .expect("a Page page states its total")
        );
        assert_eq!(account.columns.len(), account.cells.len());
    }

    #[test]
    fn a_tall_subject_folds_consecutive_row_groups_into_ranges() {
        let (_scratch, subject) = tall_subject(200);
        let account = target(&subject);

        assert_eq!(subject.structure_counts().row_groups, 200);
        assert_eq!(account.rows.len(), QUICK_LOOK_FOLDED_MAX_ROWS);
        assert!(account.cells.len() <= QUICK_LOOK_FOLDED_MAX_CELLS);
        assert!(
            account
                .notes
                .iter()
                .any(|note| note == "200 Row Groups folded into 24 ranges"),
            "{:?}",
            account.notes
        );

        let folded = &account.rows[0];
        assert_eq!(folded.folded, Some(8));
        assert_eq!(folded.key, "rows:0-7");
        assert_eq!(folded.label, "0 → 7");
        assert!(
            folded.identity.is_none(),
            "a range may not carry one head's identity"
        );
        assert!(account.cells.iter().all(|cell| cell.identity.is_none()));

        // Folding sums rather than samples: the picture still weighs the whole
        // file, so the margins are unaffected by the fold.
        assert_margins_reconcile(&account);
        let folded_leaves: u64 = account.rows.iter().map(|head| head.load.leaves).sum();
        assert_eq!(folded_leaves, subject.structure_counts().pages as u64);
    }

    /// The `all` state elides nothing: every Row Group is a row again, every
    /// row is a drill again, and the picture weighs exactly what the folded one
    /// weighed.
    #[test]
    fn the_all_state_draws_every_row_group_of_a_tall_subject() {
        let (_scratch, subject) = tall_subject(200);
        let folded = target(&subject);
        let all = asked(&subject, QuickLookSubject::Target, QuickLookDetail::All);

        assert_eq!(all.detail, QuickLookDetail::All);
        assert_eq!(all.rows.len(), subject.structure_counts().row_groups);
        assert!(all.rows.iter().all(|head| head.folded.is_none()));
        assert_eq!(
            all.rows[6].identity,
            Some(QuickLookIdentity::ParquetRowGroup { row_group: 6 })
        );
        assert_eq!(all.cells.len(), subject.structure_counts().column_chunks);
        assert_eq!(
            all.cells[0].identity,
            Some(QuickLookIdentity::ParquetColumnChunk {
                row_group: 0,
                column: 0
            })
        );
        assert!(
            all.notes.iter().all(|note| !note.contains("folded into")),
            "{:?}",
            all.notes
        );
        // Both states are the same subject, so both carry the same lineage.
        assert!(all.ribbon.is_some());
        assert_eq!(all.coverage_leaves(), folded.coverage_leaves());
        assert_eq!(
            margin(all.rows.iter().map(|head| head.load)),
            margin(folded.rows.iter().map(|head| head.load)),
            "the two states weigh one file"
        );
        assert_margins_reconcile(&all);
    }

    #[test]
    fn a_wide_page_axis_folds_its_positions_and_opens_them_all_on_demand() {
        let (_scratch, subject) = many_page_subject();
        let account = ask(&subject, QuickLookSubject::ParquetRowGroup { row_group: 0 });

        assert_eq!(account.rows.len(), 1);
        assert_eq!(account.columns.len(), QUICK_LOOK_FOLDED_MAX_COLUMNS);
        assert!(
            account
                .notes
                .iter()
                .any(|note| note.contains("page positions folded into 48 ranges")),
            "{:?}",
            account.notes
        );
        let folded = account
            .columns
            .iter()
            .find(|head| head.folded.is_some())
            .expect("a wide page axis folds");
        assert!(folded.key.starts_with("columns:"));
        assert_margins_reconcile(&account);

        let all = asked(
            &subject,
            QuickLookSubject::ParquetRowGroup { row_group: 0 },
            QuickLookDetail::All,
        );
        assert_eq!(
            all.columns.len() as u64,
            account.rows[0].load.leaves,
            "every physical Page stands in its own position"
        );
        assert!(all.columns.iter().all(|head| head.folded.is_none()));
        assert_eq!(all.cells.len(), all.columns.len());
        assert_eq!(
            all.cells[0].identity,
            Some(QuickLookIdentity::ParquetPage {
                row_group: 0,
                column: 0,
                page: 0
            })
        );
        assert_eq!(
            margin(all.columns.iter().map(|head| head.load)),
            margin(account.columns.iter().map(|head| head.load))
        );
        assert_margins_reconcile(&all);
    }

    #[test]
    fn a_subject_outside_the_retained_structure_is_rejected_rather_than_drawn() {
        let (subject, _) = demo();
        let counts = subject.structure_counts();

        let error = quick_look_account(
            &subject,
            &QuickLookRequest {
                subject: QuickLookSubject::ParquetRowGroup {
                    row_group: counts.row_groups,
                },
                detail: QuickLookDetail::Folded,
            },
        )
        .expect_err("a Row Group beyond the arena has no picture");
        assert!(error.contains("does not exist"), "{error}");

        let error = quick_look_account(
            &subject,
            &QuickLookRequest {
                subject: QuickLookSubject::ParquetColumnChunk {
                    row_group: 0,
                    column: 4_096,
                },
                detail: QuickLookDetail::All,
            },
        )
        .expect_err("a Column Chunk beyond the arena has no picture");
        assert!(error.contains("does not exist"), "{error}");

        for foreign in [
            QuickLookSubject::OrcStripe { stripe: 0 },
            QuickLookSubject::PaimonPartition {
                partition_reference: "paimon-partition-1".to_string(),
            },
        ] {
            let error = quick_look_account(
                &subject,
                &QuickLookRequest {
                    subject: foreign,
                    detail: QuickLookDetail::Folded,
                },
            )
            .expect_err("a subject of another format is rejected, not answered");
            assert!(error.contains("Parquet file"), "{error}");
        }
    }

    #[test]
    fn the_account_serializes_as_the_frontend_contract() {
        let (subject, _) = demo();
        let account = target(&subject);
        let json = serde_json::to_value(&account).expect("an account should serialize");

        assert_eq!(json["subject"]["kind"], "target");
        assert_eq!(json["rowKind"], "rowGroup");
        assert_eq!(json["columnKind"], "column");
        assert_eq!(json["rowsNative"], true);
        assert_eq!(json["columnsNative"], true);
        assert_eq!(json["leafKind"], "page");
        assert_eq!(json["recordWord"], "values");
        assert_eq!(json["provenance"], "accountDerived");
        assert_eq!(json["coverage"]["kind"], "complete");
        assert_eq!(json["detail"], "folded");
        assert!(json.get("range").is_none());
        assert!(json["notes"].is_array());
        assert!(json.get("row_kind").is_none());
        assert!(json.get("record_word").is_none());

        let row = &json["rows"][0];
        assert_eq!(row["identity"]["kind"], "parquetRowGroup");
        assert_eq!(row["identity"]["rowGroup"], 0);
        assert!(row["folded"].is_null());
        assert!(row["load"]["deleteRecords"].is_null());
        assert!(row["load"]["records"].is_number());
        assert!(row["load"].get("delete_records").is_none());

        let column = &json["columns"][0];
        assert_eq!(column["identity"]["kind"], "parquetColumn");
        assert_eq!(column["identity"]["column"], 0);
        assert_eq!(column["identity"]["fieldId"], "vendor_id");
        assert!(column["identity"].get("field_id").is_none());
        assert!(column["folded"].is_null());

        let cell = &json["cells"][0];
        assert_eq!(cell["identity"]["kind"], "parquetColumnChunk");
        assert!(cell["flags"].is_array());
        assert!(cell["load"]["leaves"].is_number());

        let ribbon = &json["ribbon"][0];
        assert_eq!(ribbon["kind"], "footer");
        assert_eq!(ribbon["chain"], true);
        assert!(ribbon["members"].as_array().expect("members").is_empty());

        // A page account echoes its own subject rather than the target's.
        let pages = serde_json::to_value(ask(
            &subject,
            QuickLookSubject::ParquetColumnChunk {
                row_group: 0,
                column: 0,
            },
        ))
        .expect("a page account should serialize");
        assert_eq!(pages["subject"]["kind"], "parquetColumnChunk");
        assert_eq!(pages["subject"]["rowGroup"], 0);
        assert_eq!(pages["columnKind"], "pagePosition");
        assert!(
            pages["columns"][0]["identity"].is_null(),
            "only the target's leaf Columns open a Schema field page"
        );
        assert!(pages["ribbon"].is_null());
        assert_eq!(pages["cells"][0]["identity"]["kind"], "parquetPage");

        // The other state of detail is the same contract with one field
        // different, which is the whole of what the strip asks for.
        let all = serde_json::to_value(asked(
            &subject,
            QuickLookSubject::Target,
            QuickLookDetail::All,
        ))
        .expect("an all account should serialize");
        assert_eq!(all["detail"], "all");
        assert!(all.get("range").is_none());
        assert!(all["rows"][0]["folded"].is_null());
    }
}
