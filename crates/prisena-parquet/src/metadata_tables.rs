//! The retained structure as SQL tables: every Row Group, Column Chunk and
//! physical Page the Open captured, one row each, drawn from the Session's
//! arena with no source read. A Session's Query registers them beside `data`
//! (`row_groups`, `column_chunks`, `pages`), so a reader can ask of the file's
//! layout what they ask of its rows.
//!
//! The tables state the readings the Inspection pages state, under SQL names;
//! a reading the footer or a Page header does not declare is `NULL`.
//!
//! A scan builds only the columns its plan projects, in the projection's
//! order ([`ParquetMetadataTable::projected`]): each table has a private
//! builder per column, and a projection with no column keeps the table's row
//! count without touching the arena's rows. The whole-table batches remain
//! for callers that want every column.

use std::sync::Arc;

use datafusion::arrow::array::{
    ArrayRef, BooleanArray, Float64Array, Int64Array, StringArray, UInt64Array,
};
use datafusion::arrow::datatypes::{DataType, Field, Schema, SchemaRef};
use datafusion::arrow::error::ArrowError;
use datafusion::arrow::record_batch::{RecordBatch, RecordBatchOptions};

use crate::{ParquetPageKind, ParquetSubject};

/// One Row Group per row.
pub const ROW_GROUPS_TABLE: &str = "row_groups";
/// One Column Chunk per row: a leaf column of one Row Group.
pub const COLUMN_CHUNKS_TABLE: &str = "column_chunks";
/// One physical Page per row, in each Column Chunk's physical order.
pub const PAGES_TABLE: &str = "pages";

/// One metadata table: its SQL name, its schema, and its rows for a subject.
pub struct ParquetMetadataTable {
    pub name: &'static str,
    pub schema: fn() -> SchemaRef,
    /// Every column of every row.
    pub batch: fn(&ParquetSubject) -> Result<RecordBatch, ArrowError>,
    /// The columns `projection` names (schema indices), in its order, of
    /// every row; its schema is the table schema's projection. An index past
    /// the schema is Arrow's projection error.
    pub projected: fn(&ParquetSubject, &[usize]) -> Result<RecordBatch, ArrowError>,
}

/// The metadata tables in the order a Session registers them.
pub const METADATA_TABLES: [ParquetMetadataTable; 3] = [
    ParquetMetadataTable {
        name: ROW_GROUPS_TABLE,
        schema: row_groups_schema,
        batch: row_groups_batch,
        projected: row_groups_projected,
    },
    ParquetMetadataTable {
        name: COLUMN_CHUNKS_TABLE,
        schema: column_chunks_schema,
        batch: column_chunks_batch,
        projected: column_chunks_projected,
    },
    ParquetMetadataTable {
        name: PAGES_TABLE,
        schema: pages_schema,
        batch: pages_batch,
        projected: pages_projected,
    },
];

fn count(value: usize) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

fn schema(fields: &[(&str, DataType, bool)]) -> SchemaRef {
    Arc::new(Schema::new(
        fields
            .iter()
            .map(|(name, data_type, nullable)| Field::new(*name, data_type.clone(), *nullable))
            .collect::<Vec<_>>(),
    ))
}

/// Every index of `schema`, in order: the whole-table projection.
fn every_column(schema: &SchemaRef) -> Vec<usize> {
    (0..schema.fields().len()).collect()
}

/// The batch of the columns `projection` names, in its order, from a
/// table's per-column `build`. A column named twice is built once; no other
/// column is built, and a projection of no column keeps the `rows` count.
/// The projection is checked against the schema before anything is built.
fn project(
    schema: SchemaRef,
    rows: usize,
    projection: &[usize],
    mut build: impl FnMut(usize) -> Result<ArrayRef, ArrowError>,
) -> Result<RecordBatch, ArrowError> {
    let projected = Arc::new(schema.project(projection)?);
    let mut built: Vec<Option<ArrayRef>> = vec![None; schema.fields().len()];
    let mut columns = Vec::with_capacity(projection.len());
    for &index in projection {
        let column = match &built[index] {
            Some(column) => Arc::clone(column),
            None => {
                let column = build(index)?;
                built[index] = Some(Arc::clone(&column));
                column
            }
        };
        columns.push(column);
    }
    RecordBatch::try_new_with_options(
        projected,
        columns,
        &RecordBatchOptions::new().with_row_count(Some(rows)),
    )
}

/// A builder asked for a column its table does not have; the projection was
/// checked against the schema, so this means the builder and the schema
/// disagree.
fn no_such_column(table: &str, index: usize) -> ArrowError {
    ArrowError::SchemaError(format!("{table} has no column {index}"))
}

pub fn row_groups_schema() -> SchemaRef {
    schema(&[
        ("row_group", DataType::UInt64, false),
        ("num_rows", DataType::UInt64, false),
        ("num_columns", DataType::UInt64, false),
        ("compressed_bytes", DataType::UInt64, false),
        ("uncompressed_bytes", DataType::UInt64, false),
        ("total_byte_size", DataType::UInt64, false),
        ("file_offset", DataType::UInt64, false),
        ("column_index_coverage", DataType::Float64, false),
        ("bloom_filter_coverage", DataType::Float64, false),
        ("sorting_columns", DataType::Utf8, true),
    ])
}

/// Every retained Row Group, in file order.
pub fn row_groups_batch(subject: &ParquetSubject) -> Result<RecordBatch, ArrowError> {
    row_groups_projected(subject, &every_column(&row_groups_schema()))
}

/// The projected columns of every retained Row Group, in file order.
pub fn row_groups_projected(
    subject: &ParquetSubject,
    projection: &[usize],
) -> Result<RecordBatch, ArrowError> {
    let groups = &subject.structure.row_groups;
    let column = |value: fn(&crate::RowGroup) -> u64| -> ArrayRef {
        Arc::new(groups.iter().map(value).collect::<UInt64Array>())
    };
    let coverage = |value: fn(&crate::RowGroup) -> f64| -> ArrayRef {
        Arc::new(groups.iter().map(value).collect::<Float64Array>())
    };
    project(row_groups_schema(), groups.len(), projection, |index| {
        Ok(match index {
            0 => column(|group| count(group.ordinal)),
            1 => column(|group| group.rows),
            2 => column(|group| count(group.columns)),
            3 => column(|group| group.compressed_bytes),
            4 => column(|group| group.uncompressed_bytes),
            5 => column(|group| group.total_byte_size),
            6 => column(|group| group.offset),
            7 => coverage(|group| group.index_coverage),
            8 => coverage(|group| group.bloom_coverage),
            9 => Arc::new(
                groups
                    .iter()
                    .map(|group| {
                        group.sorting.as_ref().map(|keys| {
                            keys.iter()
                                .map(|key| {
                                    format!(
                                        "{} {} NULLS {}",
                                        key.column,
                                        if key.descending { "DESC" } else { "ASC" },
                                        if key.nulls_first { "FIRST" } else { "LAST" }
                                    )
                                })
                                .collect::<Vec<_>>()
                                .join(", ")
                        })
                    })
                    .collect::<StringArray>(),
            ),
            _ => return Err(no_such_column(ROW_GROUPS_TABLE, index)),
        })
    })
}

pub fn column_chunks_schema() -> SchemaRef {
    schema(&[
        ("row_group", DataType::UInt64, false),
        ("column", DataType::UInt64, false),
        ("path", DataType::Utf8, false),
        ("physical_type", DataType::Utf8, false),
        ("logical_type", DataType::Utf8, false),
        ("codec", DataType::Utf8, false),
        ("encodings", DataType::Utf8, false),
        ("num_values", DataType::UInt64, false),
        ("null_count", DataType::UInt64, true),
        ("compressed_bytes", DataType::UInt64, false),
        ("uncompressed_bytes", DataType::UInt64, false),
        ("data_page_offset", DataType::Int64, false),
        ("min_value", DataType::Utf8, true),
        ("max_value", DataType::Utf8, true),
        ("column_index", DataType::Utf8, false),
        ("offset_index", DataType::Utf8, false),
        ("bloom_filter", DataType::Utf8, false),
    ])
}

/// Every retained Column Chunk, Row Group by Row Group in column order.
pub fn column_chunks_batch(subject: &ParquetSubject) -> Result<RecordBatch, ArrowError> {
    column_chunks_projected(subject, &every_column(&column_chunks_schema()))
}

/// The projected columns of every retained Column Chunk, Row Group by Row
/// Group in column order.
pub fn column_chunks_projected(
    subject: &ParquetSubject,
    projection: &[usize],
) -> Result<RecordBatch, ArrowError> {
    let rows = subject.structure_counts().column_chunks;
    // The chunks are gathered once, for the first column a scan builds.
    let mut gathered: Option<Vec<&crate::ColumnChunk>> = None;
    project(column_chunks_schema(), rows, projection, |index| {
        let chunks = gathered
            .get_or_insert_with(|| subject.structure.column_chunks.iter().flatten().collect());
        column_chunk_column(chunks, index)
    })
}

fn column_chunk_column(
    chunks: &[&crate::ColumnChunk],
    index: usize,
) -> Result<ArrayRef, ArrowError> {
    let text = |value: fn(&crate::ColumnChunk) -> &str| -> ArrayRef {
        Arc::new(
            chunks
                .iter()
                .map(|chunk| Some(value(chunk)))
                .collect::<StringArray>(),
        )
    };
    let stated = |value: fn(&crate::ColumnChunk) -> &str| -> ArrayRef {
        Arc::new(
            chunks
                .iter()
                .map(|chunk| Some(value(chunk)).filter(|text| !text.is_empty()))
                .collect::<StringArray>(),
        )
    };
    let number = |value: fn(&crate::ColumnChunk) -> u64| -> ArrayRef {
        Arc::new(
            chunks
                .iter()
                .map(|chunk| value(chunk))
                .collect::<UInt64Array>(),
        )
    };
    Ok(match index {
        0 => number(|chunk| count(chunk.row_group)),
        1 => number(|chunk| count(chunk.ordinal)),
        2 => text(|chunk| &chunk.path),
        3 => text(|chunk| &chunk.physical_type),
        4 => text(|chunk| &chunk.logical_type),
        5 => text(|chunk| &chunk.codec),
        6 => Arc::new(
            chunks
                .iter()
                .map(|chunk| Some(chunk.encodings.join(", ")))
                .collect::<StringArray>(),
        ),
        7 => number(|chunk| chunk.values),
        8 => Arc::new(
            chunks
                .iter()
                .map(|chunk| chunk.null_count)
                .collect::<UInt64Array>(),
        ),
        9 => number(|chunk| chunk.compressed_bytes),
        10 => number(|chunk| chunk.uncompressed_bytes),
        11 => Arc::new(
            chunks
                .iter()
                .map(|chunk| chunk.data_offset)
                .collect::<Int64Array>(),
        ),
        12 => stated(|chunk| &chunk.min),
        13 => stated(|chunk| &chunk.max),
        14 => text(|chunk| chunk.column_index),
        15 => text(|chunk| chunk.offset_index),
        16 => text(|chunk| chunk.bloom_filter),
        _ => return Err(no_such_column(COLUMN_CHUNKS_TABLE, index)),
    })
}

pub fn pages_schema() -> SchemaRef {
    schema(&[
        ("row_group", DataType::UInt64, false),
        ("column", DataType::UInt64, false),
        ("page", DataType::UInt64, false),
        ("data_page", DataType::UInt64, true),
        ("page_type", DataType::Utf8, false),
        ("encoding", DataType::Utf8, true),
        ("file_offset", DataType::UInt64, false),
        ("header_bytes", DataType::UInt64, false),
        ("compressed_bytes", DataType::UInt64, false),
        ("uncompressed_bytes", DataType::UInt64, false),
        ("num_values", DataType::UInt64, true),
        ("num_rows", DataType::UInt64, true),
        ("null_count", DataType::UInt64, true),
        ("first_row_index", DataType::UInt64, true),
        ("previewable", DataType::Boolean, false),
    ])
}

/// The Parquet format's own name for a Page's type.
fn page_type(kind: ParquetPageKind) -> &'static str {
    match kind {
        ParquetPageKind::Dictionary => "DICTIONARY_PAGE",
        ParquetPageKind::DataPageV1 => "DATA_PAGE",
        ParquetPageKind::DataPageV2 => "DATA_PAGE_V2",
        ParquetPageKind::Index => "INDEX_PAGE",
        ParquetPageKind::Unknown => "UNKNOWN",
    }
}

/// Every retained physical Page, Column Chunk by Column Chunk.
pub fn pages_batch(subject: &ParquetSubject) -> Result<RecordBatch, ArrowError> {
    pages_projected(subject, &every_column(&pages_schema()))
}

/// The projected columns of every retained physical Page, Column Chunk by
/// Column Chunk.
pub fn pages_projected(
    subject: &ParquetSubject,
    projection: &[usize],
) -> Result<RecordBatch, ArrowError> {
    let rows = subject.structure_counts().pages;
    // The Pages are gathered once, for the first column a scan builds.
    let mut gathered: Option<Vec<&crate::ParquetPage>> = None;
    project(pages_schema(), rows, projection, |index| {
        let pages = gathered.get_or_insert_with(|| {
            subject
                .structure
                .page_inventories
                .iter()
                .flatten()
                .flat_map(|inventory| inventory.pages())
                .collect()
        });
        page_column(pages, index)
    })
}

fn page_column(pages: &[&crate::ParquetPage], index: usize) -> Result<ArrayRef, ArrowError> {
    let number = |value: fn(&crate::ParquetPage) -> u64| -> ArrayRef {
        Arc::new(
            pages
                .iter()
                .map(|page| value(page))
                .collect::<UInt64Array>(),
        )
    };
    let declared = |value: fn(&crate::ParquetPage) -> Option<u64>| -> ArrayRef {
        Arc::new(
            pages
                .iter()
                .map(|page| value(page))
                .collect::<UInt64Array>(),
        )
    };
    Ok(match index {
        0 => number(|page| count(page.row_group)),
        1 => number(|page| count(page.column)),
        2 => number(|page| count(page.ordinal)),
        3 => declared(|page| page.data_page_ordinal.map(count)),
        4 => Arc::new(
            pages
                .iter()
                .map(|page| Some(page_type(page.kind)))
                .collect::<StringArray>(),
        ),
        5 => Arc::new(
            pages
                .iter()
                .map(|page| page.encoding.as_deref())
                .collect::<StringArray>(),
        ),
        6 => number(|page| page.offset),
        7 => number(|page| page.header_bytes),
        8 => number(|page| page.compressed_bytes),
        9 => number(|page| page.uncompressed_bytes),
        10 => declared(|page| page.num_values),
        11 => declared(|page| page.num_rows),
        12 => declared(|page| page.num_nulls),
        13 => declared(|page| page.first_row_index),
        14 => Arc::new(
            pages
                .iter()
                .map(|page| Some(page.preview_available))
                .collect::<BooleanArray>(),
        ),
        _ => return Err(no_such_column(PAGES_TABLE, index)),
    })
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use datafusion::arrow::array::{Array, AsArray};
    use datafusion::arrow::datatypes::UInt64Type;

    use super::*;
    use crate::{ParquetOpenBudget, get_parquet_pages, inspect_parquet_file_with_policy};

    fn demo() -> ParquetSubject {
        let path =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../test-data/prisena-demo.parquet");
        inspect_parquet_file_with_policy(&path, 0, &ParquetOpenBudget::default())
            .expect("the tracked fixture opens")
            .0
    }

    fn sum(batch: &RecordBatch, column: &str) -> u64 {
        batch
            .column_by_name(column)
            .expect("the column exists")
            .as_primitive::<UInt64Type>()
            .iter()
            .flatten()
            .sum()
    }

    /// Each table is one row per retained structure, and its readings add up
    /// to the file's: the Column Chunks' bytes are their Row Groups' bytes.
    #[test]
    fn every_retained_structure_is_one_row_of_its_table() {
        let subject = demo();
        let counts = subject.structure_counts();
        let row_groups = row_groups_batch(&subject).unwrap();
        let column_chunks = column_chunks_batch(&subject).unwrap();
        let pages = pages_batch(&subject).unwrap();
        for table in &METADATA_TABLES {
            assert_eq!((table.batch)(&subject).unwrap().schema(), (table.schema)());
        }
        assert_eq!(row_groups.num_rows(), counts.row_groups);
        assert_eq!(column_chunks.num_rows(), counts.column_chunks);
        assert_eq!(pages.num_rows(), counts.pages);
        assert_eq!(
            sum(&row_groups, "compressed_bytes"),
            sum(&column_chunks, "compressed_bytes")
        );
        assert_eq!(sum(&row_groups, "num_rows"), 6_000);
        // A Page's own ordinals are the ones its page and Page Detail address.
        let first = get_parquet_pages(&subject, 0, 0, 0, 1).unwrap();
        assert_eq!(
            pages
                .column_by_name("page")
                .unwrap()
                .as_primitive::<UInt64Type>()
                .value(0),
            first.items[0].ordinal as u64
        );
        let types = pages
            .column_by_name("page_type")
            .unwrap()
            .as_string::<i32>();
        assert!(types.iter().flatten().all(|kind| {
            [
                "DICTIONARY_PAGE",
                "DATA_PAGE",
                "DATA_PAGE_V2",
                "INDEX_PAGE",
                "UNKNOWN",
            ]
            .contains(&kind)
        }));
        // A statistic the footer does not state is NULL, not an empty string.
        let minimum = column_chunks.column_by_name("min_value").unwrap();
        assert!(
            minimum
                .as_string::<i32>()
                .iter()
                .flatten()
                .all(|text| !text.is_empty())
        );
        assert!(minimum.len() == counts.column_chunks);
    }

    /// A projection builds exactly the columns it names, in its order: the
    /// arrays the whole table holds there, with the table's rows even when
    /// it names no column. An index past the schema is Arrow's projection
    /// error.
    #[test]
    fn a_projection_builds_exactly_the_columns_it_names() {
        let subject = demo();
        for table in &METADATA_TABLES {
            let whole = (table.batch)(&subject).unwrap();
            let width = whole.num_columns();
            assert_eq!(whole.schema(), (table.schema)());
            for projection in [
                vec![],
                vec![0],
                vec![width - 1],
                (0..width).rev().collect::<Vec<_>>(),
                vec![2, 2, 0],
                (0..width).collect(),
            ] {
                let projected = (table.projected)(&subject, &projection).unwrap();
                assert_eq!(
                    projected,
                    whole.project(&projection).unwrap(),
                    "{} {projection:?}",
                    table.name
                );
                assert_eq!(projected.num_rows(), whole.num_rows());
            }
            assert_eq!(
                (table.projected)(&subject, &[width])
                    .unwrap_err()
                    .to_string(),
                whole.schema().project(&[width]).unwrap_err().to_string()
            );
        }
    }

    /// The builder builds a repeated column once, never one the projection
    /// does not name, and nothing at all for an empty projection.
    #[test]
    fn a_column_is_built_once_and_only_when_projected() {
        let unbuilt = project(pages_schema(), 3, &[], |index| {
            panic!("column {index} is not projected")
        })
        .unwrap();
        assert_eq!((unbuilt.num_columns(), unbuilt.num_rows()), (0, 3));
        let mut builds = Vec::new();
        let repeated = project(pages_schema(), 3, &[2, 2, 0], |index| {
            builds.push(index);
            Ok(Arc::new(UInt64Array::from(vec![index as u64; 3])) as ArrayRef)
        })
        .unwrap();
        assert_eq!(builds, [2, 0]);
        assert!(Arc::ptr_eq(repeated.column(0), repeated.column(1)));
        assert!(project(pages_schema(), 3, &[15], |_| panic!("checked first")).is_err());
    }

    /// An Open that retained no Row Group has empty tables, whatever a scan
    /// projects.
    #[test]
    fn a_file_without_row_groups_has_empty_tables() {
        let directory = std::env::temp_dir().join(format!(
            "prisena-metadata-empty-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("empty.parquet");
        let schema = Arc::new(Schema::new(vec![Field::new("id", DataType::Int64, true)]));
        let file = std::fs::File::create(&path).unwrap();
        datafusion::parquet::arrow::ArrowWriter::try_new(file, schema, None)
            .unwrap()
            .close()
            .unwrap();
        let subject = inspect_parquet_file_with_policy(&path, 0, &ParquetOpenBudget::default())
            .expect("an empty file opens")
            .0;
        for table in &METADATA_TABLES {
            for projection in [vec![], vec![0, 1]] {
                let batch = (table.projected)(&subject, &projection).unwrap();
                assert_eq!(batch.num_rows(), 0, "{}", table.name);
                assert_eq!(batch.num_columns(), projection.len());
            }
        }
        std::fs::remove_dir_all(&directory).unwrap();
    }
}
