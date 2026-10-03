//! The retained structure as SQL tables: every Row Group, Column Chunk and
//! physical Page the Open captured, one row each, drawn from the Session's
//! arena with no source read. A Session's Query registers them beside `data`
//! (`row_groups`, `column_chunks`, `pages`), so a reader can ask of the file's
//! layout what they ask of its rows.
//!
//! The tables state the readings the Inspection pages state, under SQL names;
//! a reading the footer or a Page header does not declare is `NULL`.

use std::sync::Arc;

use datafusion::arrow::array::{
    ArrayRef, BooleanArray, Float64Array, Int64Array, StringArray, UInt64Array,
};
use datafusion::arrow::datatypes::{DataType, Field, Schema, SchemaRef};
use datafusion::arrow::error::ArrowError;
use datafusion::arrow::record_batch::RecordBatch;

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
    pub batch: fn(&ParquetSubject) -> Result<RecordBatch, ArrowError>,
}

/// The metadata tables in the order a Session registers them.
pub const METADATA_TABLES: [ParquetMetadataTable; 3] = [
    ParquetMetadataTable {
        name: ROW_GROUPS_TABLE,
        schema: row_groups_schema,
        batch: row_groups_batch,
    },
    ParquetMetadataTable {
        name: COLUMN_CHUNKS_TABLE,
        schema: column_chunks_schema,
        batch: column_chunks_batch,
    },
    ParquetMetadataTable {
        name: PAGES_TABLE,
        schema: pages_schema,
        batch: pages_batch,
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
    let groups = &subject.structure.row_groups;
    let column = |value: fn(&crate::RowGroup) -> u64| -> ArrayRef {
        Arc::new(groups.iter().map(value).collect::<UInt64Array>())
    };
    let sorting = groups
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
        .collect::<StringArray>();
    RecordBatch::try_new(
        row_groups_schema(),
        vec![
            column(|group| count(group.ordinal)),
            column(|group| group.rows),
            column(|group| count(group.columns)),
            column(|group| group.compressed_bytes),
            column(|group| group.uncompressed_bytes),
            column(|group| group.total_byte_size),
            column(|group| group.offset),
            Arc::new(
                groups
                    .iter()
                    .map(|group| group.index_coverage)
                    .collect::<Float64Array>(),
            ),
            Arc::new(
                groups
                    .iter()
                    .map(|group| group.bloom_coverage)
                    .collect::<Float64Array>(),
            ),
            Arc::new(sorting),
        ],
    )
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
    let chunks = subject
        .structure
        .column_chunks
        .iter()
        .flatten()
        .collect::<Vec<_>>();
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
    RecordBatch::try_new(
        column_chunks_schema(),
        vec![
            number(|chunk| count(chunk.row_group)),
            number(|chunk| count(chunk.ordinal)),
            text(|chunk| &chunk.path),
            text(|chunk| &chunk.physical_type),
            text(|chunk| &chunk.logical_type),
            text(|chunk| &chunk.codec),
            Arc::new(
                chunks
                    .iter()
                    .map(|chunk| Some(chunk.encodings.join(", ")))
                    .collect::<StringArray>(),
            ),
            number(|chunk| chunk.values),
            Arc::new(
                chunks
                    .iter()
                    .map(|chunk| chunk.null_count)
                    .collect::<UInt64Array>(),
            ),
            number(|chunk| chunk.compressed_bytes),
            number(|chunk| chunk.uncompressed_bytes),
            Arc::new(
                chunks
                    .iter()
                    .map(|chunk| chunk.data_offset)
                    .collect::<Int64Array>(),
            ),
            stated(|chunk| &chunk.min),
            stated(|chunk| &chunk.max),
            text(|chunk| chunk.column_index),
            text(|chunk| chunk.offset_index),
            text(|chunk| chunk.bloom_filter),
        ],
    )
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
    let pages = subject
        .structure
        .page_inventories
        .iter()
        .flatten()
        .flat_map(|inventory| inventory.pages())
        .collect::<Vec<_>>();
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
    RecordBatch::try_new(
        pages_schema(),
        vec![
            number(|page| count(page.row_group)),
            number(|page| count(page.column)),
            number(|page| count(page.ordinal)),
            declared(|page| page.data_page_ordinal.map(count)),
            Arc::new(
                pages
                    .iter()
                    .map(|page| Some(page_type(page.kind)))
                    .collect::<StringArray>(),
            ),
            Arc::new(
                pages
                    .iter()
                    .map(|page| page.encoding.as_deref())
                    .collect::<StringArray>(),
            ),
            number(|page| page.offset),
            number(|page| page.header_bytes),
            number(|page| page.compressed_bytes),
            number(|page| page.uncompressed_bytes),
            declared(|page| page.num_values),
            declared(|page| page.num_rows),
            declared(|page| page.num_nulls),
            declared(|page| page.first_row_index),
            Arc::new(
                pages
                    .iter()
                    .map(|page| Some(page.preview_available))
                    .collect::<BooleanArray>(),
            ),
        ],
    )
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
}
