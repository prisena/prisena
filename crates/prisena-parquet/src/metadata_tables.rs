//! The retained structure as SQL tables: every Row Group, Column Chunk and
//! physical Page the Open captured, one row each, drawn from the Session's
//! arena with no source read. A Session's Query registers them beside `data`
//! (`row_groups`, `column_chunks`, `pages`), so a reader can ask of the file's
//! layout what they ask of its rows.
//!
//! The tables state the readings the Inspection pages state, under SQL names;
//! a reading the footer or a Page header does not declare is `NULL`.
//!
//! Each table is one private list of its columns: a column's SQL name, type
//! and nullability sit beside the function that builds it from the arena's
//! rows, and the table's schema is that list's fields in order, so a name
//! cannot drift from the reading it states. A scan builds only the columns
//! its plan projects, in the projection's order
//! ([`ParquetMetadataTable::projected`]), and a projection with no column
//! keeps the table's row count without touching the arena's rows. The
//! whole-table batches remain for callers that want every column.

use std::sync::Arc;

use datafusion::arrow::array::{
    ArrayRef, BooleanArray, Float64Array, Int64Array, StringArray, UInt64Array,
};
use datafusion::arrow::datatypes::{DataType, Field, Schema, SchemaRef};
use datafusion::arrow::error::ArrowError;
use datafusion::arrow::record_batch::{RecordBatch, RecordBatchOptions};

use crate::{ColumnChunk, ParquetPage, ParquetPageKind, ParquetSubject, RowGroup, SortingKey};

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

/// Allocation-free names from the SAME static metadata declarations used by
/// the real providers. A funded Open can describe these tables without building
/// a legacy Subject, a provider or a temporary unowned Arrow schema.
pub fn metadata_column_names(table: &str) -> Option<MetadataColumnNames> {
    let (kind, end) = match table {
        ROW_GROUPS_TABLE => (0, ROW_GROUP_COLUMNS.len()),
        COLUMN_CHUNKS_TABLE => (1, COLUMN_CHUNK_COLUMNS.len()),
        PAGES_TABLE => (2, PAGE_COLUMNS.len()),
        _ => return None,
    };
    Some(MetadataColumnNames { kind, next: 0, end })
}
#[derive(Clone)]
pub struct MetadataColumnNames {
    kind: u8,
    next: usize,
    end: usize,
}
impl Iterator for MetadataColumnNames {
    type Item = &'static str;
    fn next(&mut self) -> Option<Self::Item> {
        if self.next == self.end {
            return None;
        }
        let column = self.next;
        self.next += 1;
        Some(match self.kind {
            0 => ROW_GROUP_COLUMNS[column].name,
            1 => COLUMN_CHUNK_COLUMNS[column].name,
            _ => PAGE_COLUMNS[column].name,
        })
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        let count = self.end - self.next;
        (count, Some(count))
    }
}
impl ExactSizeIterator for MetadataColumnNames {}

/// One column of a metadata table: its SQL field, and the function that
/// builds it from the table's rows, in their order.
struct Column<R> {
    name: &'static str,
    data_type: DataType,
    nullable: bool,
    build: fn(&[&R]) -> ArrayRef,
}

impl<R> Column<R> {
    /// A reading every row states.
    const fn non_null(
        name: &'static str,
        data_type: DataType,
        build: fn(&[&R]) -> ArrayRef,
    ) -> Self {
        Self {
            name,
            data_type,
            nullable: false,
            build,
        }
    }

    /// A reading that is `NULL` where the footer or a Page header does not
    /// declare it.
    const fn nullable(
        name: &'static str,
        data_type: DataType,
        build: fn(&[&R]) -> ArrayRef,
    ) -> Self {
        Self {
            name,
            data_type,
            nullable: true,
            build,
        }
    }
}

/// A table's schema: its columns' fields, in order.
fn schema<R>(columns: &[Column<R>]) -> SchemaRef {
    Arc::new(Schema::new(
        columns
            .iter()
            .map(|column| Field::new(column.name, column.data_type.clone(), column.nullable))
            .collect::<Vec<_>>(),
    ))
}

/// Every index of a table's columns, in order: the whole-table projection.
fn every_column<R>(columns: &[Column<R>]) -> Vec<usize> {
    (0..columns.len()).collect()
}

/// The batch of the columns `projection` names, in its order. The
/// projection is checked against the schema before anything else; the rows
/// are gathered once, for the first column built; a column named twice is
/// built once and no other column is built; and a projection of no column
/// keeps the `rows` count without gathering a row.
fn project<'a, R: 'a>(
    columns: &[Column<R>],
    rows: usize,
    gather: impl FnOnce() -> Vec<&'a R>,
    projection: &[usize],
) -> Result<RecordBatch, ArrowError> {
    let projected = Arc::new(schema(columns).project(projection)?);
    let mut gather = Some(gather);
    let mut gathered = Vec::new();
    let mut built: Vec<Option<ArrayRef>> = vec![None; columns.len()];
    let mut arrays = Vec::with_capacity(projection.len());
    for &index in projection {
        let array = match &built[index] {
            Some(array) => Arc::clone(array),
            None => {
                if let Some(gather) = gather.take() {
                    gathered = gather();
                }
                let array = (columns[index].build)(&gathered);
                built[index] = Some(Arc::clone(&array));
                array
            }
        };
        arrays.push(array);
    }
    RecordBatch::try_new_with_options(
        projected,
        arrays,
        &RecordBatchOptions::new().with_row_count(Some(rows)),
    )
}

/// One `UInt64` reading per row; a `None` reading is `NULL`.
fn uint64<'a, R, V>(rows: &[&'a R], reading: impl Fn(&'a R) -> V) -> ArrayRef
where
    UInt64Array: FromIterator<V>,
{
    Arc::new(
        rows.iter()
            .map(|&row| reading(row))
            .collect::<UInt64Array>(),
    )
}

/// One `Int64` reading per row.
fn int64<'a, R, V>(rows: &[&'a R], reading: impl Fn(&'a R) -> V) -> ArrayRef
where
    Int64Array: FromIterator<V>,
{
    Arc::new(rows.iter().map(|&row| reading(row)).collect::<Int64Array>())
}

/// One `Float64` reading per row.
fn float64<'a, R, V>(rows: &[&'a R], reading: impl Fn(&'a R) -> V) -> ArrayRef
where
    Float64Array: FromIterator<V>,
{
    Arc::new(
        rows.iter()
            .map(|&row| reading(row))
            .collect::<Float64Array>(),
    )
}

/// One `Utf8` reading per row; a `None` reading is `NULL`.
fn utf8<'a, R, V>(rows: &[&'a R], reading: impl Fn(&'a R) -> V) -> ArrayRef
where
    StringArray: FromIterator<V>,
{
    Arc::new(
        rows.iter()
            .map(|&row| reading(row))
            .collect::<StringArray>(),
    )
}

/// One `Boolean` reading per row.
fn boolean<'a, R, V>(rows: &[&'a R], reading: impl Fn(&'a R) -> V) -> ArrayRef
where
    BooleanArray: FromIterator<V>,
{
    Arc::new(
        rows.iter()
            .map(|&row| reading(row))
            .collect::<BooleanArray>(),
    )
}

fn count(value: usize) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

/// A statistic as text, `None` when the footer states none: not an empty
/// string.
fn stated(text: &str) -> Option<&str> {
    (!text.is_empty()).then_some(text)
}

/// A Row Group's declared sort order, most significant key first.
fn sorting_columns(keys: &[SortingKey]) -> String {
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
}

static ROW_GROUP_COLUMNS: [Column<RowGroup>; 10] = [
    Column::non_null("row_group", DataType::UInt64, |groups| {
        uint64(groups, |group| count(group.ordinal))
    }),
    Column::non_null("num_rows", DataType::UInt64, |groups| {
        uint64(groups, |group| group.rows)
    }),
    Column::non_null("num_columns", DataType::UInt64, |groups| {
        uint64(groups, |group| count(group.columns))
    }),
    Column::non_null("compressed_bytes", DataType::UInt64, |groups| {
        uint64(groups, |group| group.compressed_bytes)
    }),
    Column::non_null("uncompressed_bytes", DataType::UInt64, |groups| {
        uint64(groups, |group| group.uncompressed_bytes)
    }),
    Column::non_null("total_byte_size", DataType::UInt64, |groups| {
        uint64(groups, |group| group.total_byte_size)
    }),
    Column::non_null("file_offset", DataType::UInt64, |groups| {
        uint64(groups, |group| group.offset)
    }),
    Column::non_null("column_index_coverage", DataType::Float64, |groups| {
        float64(groups, |group| group.index_coverage)
    }),
    Column::non_null("bloom_filter_coverage", DataType::Float64, |groups| {
        float64(groups, |group| group.bloom_coverage)
    }),
    Column::nullable("sorting_columns", DataType::Utf8, |groups| {
        utf8(groups, |group| {
            group.sorting.as_deref().map(sorting_columns)
        })
    }),
];

pub fn row_groups_schema() -> SchemaRef {
    schema(&ROW_GROUP_COLUMNS)
}

/// Every retained Row Group, in file order.
pub fn row_groups_batch(subject: &ParquetSubject) -> Result<RecordBatch, ArrowError> {
    row_groups_projected(subject, &every_column(&ROW_GROUP_COLUMNS))
}

/// The projected columns of every retained Row Group, in file order.
pub fn row_groups_projected(
    subject: &ParquetSubject,
    projection: &[usize],
) -> Result<RecordBatch, ArrowError> {
    let groups = &subject.structure.row_groups;
    project(
        &ROW_GROUP_COLUMNS,
        groups.len(),
        || groups.iter().collect(),
        projection,
    )
}

static COLUMN_CHUNK_COLUMNS: [Column<ColumnChunk>; 17] = [
    Column::non_null("row_group", DataType::UInt64, |chunks| {
        uint64(chunks, |chunk| count(chunk.row_group))
    }),
    Column::non_null("column", DataType::UInt64, |chunks| {
        uint64(chunks, |chunk| count(chunk.ordinal))
    }),
    Column::non_null("path", DataType::Utf8, |chunks| {
        utf8(chunks, |chunk| Some(chunk.path.as_str()))
    }),
    Column::non_null("physical_type", DataType::Utf8, |chunks| {
        utf8(chunks, |chunk| Some(chunk.physical_type.as_str()))
    }),
    Column::non_null("logical_type", DataType::Utf8, |chunks| {
        utf8(chunks, |chunk| Some(chunk.logical_type.as_str()))
    }),
    Column::non_null("codec", DataType::Utf8, |chunks| {
        utf8(chunks, |chunk| Some(chunk.codec.as_str()))
    }),
    Column::non_null("encodings", DataType::Utf8, |chunks| {
        utf8(chunks, |chunk| Some(chunk.encodings.join(", ")))
    }),
    Column::non_null("num_values", DataType::UInt64, |chunks| {
        uint64(chunks, |chunk| chunk.values)
    }),
    Column::nullable("null_count", DataType::UInt64, |chunks| {
        uint64(chunks, |chunk| chunk.null_count)
    }),
    Column::non_null("compressed_bytes", DataType::UInt64, |chunks| {
        uint64(chunks, |chunk| chunk.compressed_bytes)
    }),
    Column::non_null("uncompressed_bytes", DataType::UInt64, |chunks| {
        uint64(chunks, |chunk| chunk.uncompressed_bytes)
    }),
    Column::non_null("data_page_offset", DataType::Int64, |chunks| {
        int64(chunks, |chunk| chunk.data_offset)
    }),
    Column::nullable("min_value", DataType::Utf8, |chunks| {
        utf8(chunks, |chunk| stated(&chunk.min))
    }),
    Column::nullable("max_value", DataType::Utf8, |chunks| {
        utf8(chunks, |chunk| stated(&chunk.max))
    }),
    Column::non_null("column_index", DataType::Utf8, |chunks| {
        utf8(chunks, |chunk| Some(chunk.column_index))
    }),
    Column::non_null("offset_index", DataType::Utf8, |chunks| {
        utf8(chunks, |chunk| Some(chunk.offset_index))
    }),
    Column::non_null("bloom_filter", DataType::Utf8, |chunks| {
        utf8(chunks, |chunk| Some(chunk.bloom_filter))
    }),
];

pub fn column_chunks_schema() -> SchemaRef {
    schema(&COLUMN_CHUNK_COLUMNS)
}

/// Every retained Column Chunk, Row Group by Row Group in column order.
pub fn column_chunks_batch(subject: &ParquetSubject) -> Result<RecordBatch, ArrowError> {
    column_chunks_projected(subject, &every_column(&COLUMN_CHUNK_COLUMNS))
}

/// The projected columns of every retained Column Chunk, Row Group by Row
/// Group in column order.
pub fn column_chunks_projected(
    subject: &ParquetSubject,
    projection: &[usize],
) -> Result<RecordBatch, ArrowError> {
    project(
        &COLUMN_CHUNK_COLUMNS,
        subject.structure_counts().column_chunks,
        || subject.structure.column_chunks.iter().flatten().collect(),
        projection,
    )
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

static PAGE_COLUMNS: [Column<ParquetPage>; 15] = [
    Column::non_null("row_group", DataType::UInt64, |pages| {
        uint64(pages, |page| count(page.row_group))
    }),
    Column::non_null("column", DataType::UInt64, |pages| {
        uint64(pages, |page| count(page.column))
    }),
    Column::non_null("page", DataType::UInt64, |pages| {
        uint64(pages, |page| count(page.ordinal))
    }),
    Column::nullable("data_page", DataType::UInt64, |pages| {
        uint64(pages, |page| page.data_page_ordinal.map(count))
    }),
    Column::non_null("page_type", DataType::Utf8, |pages| {
        utf8(pages, |page| Some(page_type(page.kind)))
    }),
    Column::nullable("encoding", DataType::Utf8, |pages| {
        utf8(pages, |page| page.encoding.as_deref())
    }),
    Column::non_null("file_offset", DataType::UInt64, |pages| {
        uint64(pages, |page| page.offset)
    }),
    Column::non_null("header_bytes", DataType::UInt64, |pages| {
        uint64(pages, |page| page.header_bytes)
    }),
    Column::non_null("compressed_bytes", DataType::UInt64, |pages| {
        uint64(pages, |page| page.compressed_bytes)
    }),
    Column::non_null("uncompressed_bytes", DataType::UInt64, |pages| {
        uint64(pages, |page| page.uncompressed_bytes)
    }),
    Column::nullable("num_values", DataType::UInt64, |pages| {
        uint64(pages, |page| page.num_values)
    }),
    Column::nullable("num_rows", DataType::UInt64, |pages| {
        uint64(pages, |page| page.num_rows)
    }),
    Column::nullable("null_count", DataType::UInt64, |pages| {
        uint64(pages, |page| page.num_nulls)
    }),
    Column::nullable("first_row_index", DataType::UInt64, |pages| {
        uint64(pages, |page| page.first_row_index)
    }),
    Column::non_null("previewable", DataType::Boolean, |pages| {
        boolean(pages, |page| page.preview_available)
    }),
];

pub fn pages_schema() -> SchemaRef {
    schema(&PAGE_COLUMNS)
}

/// Every retained physical Page, Column Chunk by Column Chunk.
pub fn pages_batch(subject: &ParquetSubject) -> Result<RecordBatch, ArrowError> {
    pages_projected(subject, &every_column(&PAGE_COLUMNS))
}

/// The projected columns of every retained physical Page, Column Chunk by
/// Column Chunk.
pub fn pages_projected(
    subject: &ParquetSubject,
    projection: &[usize],
) -> Result<RecordBatch, ArrowError> {
    project(
        &PAGE_COLUMNS,
        subject.structure_counts().pages,
        || {
            subject
                .structure
                .page_inventories
                .iter()
                .flatten()
                .flat_map(|inventory| inventory.pages())
                .collect()
        },
        projection,
    )
}

#[cfg(test)]
mod tests {
    use std::fs::File;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicUsize, Ordering};

    use datafusion::arrow::array::{Array, AsArray, Int32Builder, ListBuilder};
    use datafusion::arrow::datatypes::{Float64Type, Int64Type, UInt64Type};
    use datafusion::parquet::arrow::ArrowWriter;
    use datafusion::parquet::basic::Compression;
    use datafusion::parquet::file::metadata::{
        ColumnChunkMetaData, PageIndexPolicy, ParquetMetaData, ParquetMetaDataReader,
        RowGroupMetaData, SortingColumn,
    };
    use datafusion::parquet::file::properties::{
        EnabledStatistics, WriterProperties, WriterVersion,
    };
    use datafusion::parquet::file::statistics::{Statistics, ValueStatistics};
    use datafusion::parquet::schema::types::ColumnPath;

    use super::*;
    use crate::{ParquetOpenBudget, get_parquet_pages, inspect_parquet_file_with_policy};

    fn demo_path() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../test-data/prisena-demo.parquet")
    }

    fn open(path: &Path) -> ParquetSubject {
        inspect_parquet_file_with_policy(path, 0, &ParquetOpenBudget::default())
            .expect("the fixture opens")
            .0
    }

    fn demo() -> ParquetSubject {
        open(&demo_path())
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

    /// One row of a test table.
    struct Row(u64);

    /// How many times the test table's `counted` column was built.
    static COUNTED_BUILDS: AtomicUsize = AtomicUsize::new(0);

    static TEST_COLUMNS: [Column<Row>; 3] = [
        Column::non_null("counted", DataType::UInt64, |rows| {
            COUNTED_BUILDS.fetch_add(1, Ordering::Relaxed);
            uint64(rows, |row| row.0)
        }),
        Column::non_null("doubled", DataType::UInt64, |rows| {
            uint64(rows, |row| row.0 * 2)
        }),
        Column::non_null("unbuilt", DataType::UInt64, |_| {
            panic!("a column the projection does not name is not built")
        }),
    ];

    /// A projection gathers the rows only for a column it builds, builds a
    /// column it names twice once and one it does not name never, and is
    /// checked against the schema before anything is gathered.
    #[test]
    fn a_column_is_built_once_and_only_when_projected() {
        let rows = [Row(1), Row(2), Row(3)];
        let unbuilt = project(
            &TEST_COLUMNS,
            3,
            || panic!("a projection of no column gathers no row"),
            &[],
        )
        .unwrap();
        assert_eq!((unbuilt.num_columns(), unbuilt.num_rows()), (0, 3));
        let repeated = project(&TEST_COLUMNS, 3, || rows.iter().collect(), &[0, 1, 0]).unwrap();
        assert_eq!(COUNTED_BUILDS.load(Ordering::Relaxed), 1);
        assert!(Arc::ptr_eq(repeated.column(0), repeated.column(2)));
        assert_eq!(repeated.schema().field(1).name(), "doubled");
        assert_eq!(
            repeated.column(1).as_primitive::<UInt64Type>().values(),
            &[2, 4, 6]
        );
        assert!(project(&TEST_COLUMNS, 3, || panic!("checked first"), &[3]).is_err());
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

    /// A scratch directory, removed with everything in it when dropped.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "prisena-metadata-{name}-{}-{:?}",
                std::process::id(),
                std::thread::current().id()
            ));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// A small file whose Row Groups and columns differ where the demo
    /// file's are alike: three Row Groups of 2, 5 and 9 rows; a sorted
    /// Snappy `id` with statistics; a nullable `name` with 1, 2 and 3 nulls
    /// and a bloom filter; an uncompressed `score` that states no statistics
    /// at all; and a repeated `tags` whose values are not its rows. Data
    /// Pages hold at most two rows and carry version 2 headers, which state
    /// their rows and nulls.
    fn varied(directory: &Path) -> PathBuf {
        let path = directory.join("varied.parquet");
        let schema = Arc::new(Schema::new(vec![
            Field::new("id", DataType::Int64, false),
            Field::new("name", DataType::Utf8, true),
            Field::new("score", DataType::Float64, true),
            Field::new(
                "tags",
                DataType::List(Arc::new(Field::new_list_field(DataType::Int32, true))),
                true,
            ),
        ]));
        let properties = WriterProperties::builder()
            .set_writer_version(WriterVersion::PARQUET_2_0)
            .set_data_page_row_count_limit(2)
            .set_write_batch_size(2)
            .set_compression(Compression::SNAPPY)
            .set_column_compression(ColumnPath::from("score"), Compression::UNCOMPRESSED)
            .set_column_statistics_enabled(ColumnPath::from("score"), EnabledStatistics::None)
            .set_column_bloom_filter_enabled(ColumnPath::from("name"), true)
            .set_sorting_columns(Some(vec![SortingColumn {
                column_idx: 0,
                descending: false,
                nulls_first: false,
            }]))
            .build();
        let mut writer = ArrowWriter::try_new(
            File::create(&path).unwrap(),
            Arc::clone(&schema),
            Some(properties),
        )
        .unwrap();
        let mut next = 0_i64;
        for rows in [2, 5, 9] {
            let ids = (next..next + rows).collect::<Vec<_>>();
            next += rows;
            let names = ids
                .iter()
                .map(|&id| (id % 3 != 0).then(|| "n".repeat(id as usize)))
                .collect::<StringArray>();
            let scores = ids
                .iter()
                .map(|&id| (id % 5 != 4).then_some(id as f64 / 2.0))
                .collect::<Float64Array>();
            let mut tags = ListBuilder::new(Int32Builder::new());
            for &id in &ids {
                for tag in 0..id % 3 {
                    tags.values().append_value(tag as i32);
                }
                tags.append(true);
            }
            let batch = RecordBatch::try_new(
                Arc::clone(&schema),
                vec![
                    Arc::new(Int64Array::from(ids)),
                    Arc::new(names),
                    Arc::new(scores),
                    Arc::new(tags.finish()),
                ],
            )
            .unwrap();
            writer.write(&batch).unwrap();
            writer.flush().unwrap();
        }
        writer.close().unwrap();
        path
    }

    /// The file's footer and page indexes as parquet-rs reads them, apart
    /// from the Open.
    fn footer(path: &Path) -> ParquetMetaData {
        ParquetMetaDataReader::new()
            .with_page_index_policy(PageIndexPolicy::Optional)
            .parse_and_finish(&File::open(path).unwrap())
            .unwrap()
    }

    fn uint64s(batch: &RecordBatch, column: &str) -> Vec<Option<u64>> {
        let column = batch.column_by_name(column).expect(column);
        column.as_primitive::<UInt64Type>().iter().collect()
    }

    fn int64s(batch: &RecordBatch, column: &str) -> Vec<Option<i64>> {
        let column = batch.column_by_name(column).expect(column);
        column.as_primitive::<Int64Type>().iter().collect()
    }

    fn float64s(batch: &RecordBatch, column: &str) -> Vec<Option<f64>> {
        let column = batch.column_by_name(column).expect(column);
        column.as_primitive::<Float64Type>().iter().collect()
    }

    fn texts(batch: &RecordBatch, column: &str) -> Vec<Option<String>> {
        let column = batch.column_by_name(column).expect(column);
        let texts = column.as_string::<i32>().iter();
        texts.map(|text| text.map(str::to_owned)).collect()
    }

    fn booleans(batch: &RecordBatch, column: &str) -> Vec<Option<bool>> {
        let column = batch.column_by_name(column).expect(column);
        column.as_boolean().iter().collect()
    }

    /// The share of a Row Group's columns for which `present` holds.
    fn share(group: &RowGroupMetaData, present: impl Fn(&ColumnChunkMetaData) -> bool) -> f64 {
        let columns = group.columns();
        columns.iter().filter(|column| present(column)).count() as f64 / columns.len() as f64
    }

    /// A Column Chunk's lower or upper bound as the footer states it, spelled
    /// as the Inspection spells a statistic; `None` when it states none.
    fn bound(chunk: &ColumnChunkMetaData, upper: bool) -> Option<String> {
        fn pick<T: std::fmt::Debug>(values: &ValueStatistics<T>, upper: bool) -> Option<String> {
            let value = if upper {
                values.max_opt()
            } else {
                values.min_opt()
            };
            value.map(|value| format!("{value:?}"))
        }
        match chunk.statistics()? {
            Statistics::Boolean(values) => pick(values, upper),
            Statistics::Int32(values) => pick(values, upper),
            Statistics::Int64(values) => pick(values, upper),
            Statistics::Int96(values) => pick(values, upper),
            Statistics::Float(values) => pick(values, upper),
            Statistics::Double(values) => pick(values, upper),
            Statistics::ByteArray(values) => pick(values, upper),
            Statistics::FixedLenByteArray(values) => pick(values, upper),
        }
    }

    /// Each `row_groups` and `column_chunks` column, by its name, states
    /// what parquet-rs reads from the footer apart from the Open: on the
    /// tracked demo file, whose Row Groups all hold 500 rows of 15 columns,
    /// and on the varied file, whose readings differ from Row Group to Row
    /// Group and column to column. Its `score` states no statistics, so its
    /// counts and bounds are NULL rather than empty text. The footer states
    /// one uncompressed size per Row Group, which `uncompressed_bytes` and
    /// `total_byte_size` both read.
    #[test]
    fn the_structure_tables_state_the_footer_by_column_name() {
        let scratch = Scratch::new("footer");
        let varied = varied(&scratch.0);
        for path in [demo_path(), varied.clone()] {
            let subject = open(&path);
            let footer = footer(&path);
            let groups_metadata = footer.row_groups();
            let groups = row_groups_batch(&subject).unwrap();
            let each_group = |reading: fn(&RowGroupMetaData) -> i64| {
                let readings = groups_metadata.iter().map(reading);
                readings.map(|value| Some(value as u64)).collect::<Vec<_>>()
            };
            assert_eq!(
                uint64s(&groups, "row_group"),
                (0..groups_metadata.len() as u64)
                    .map(Some)
                    .collect::<Vec<_>>()
            );
            assert_eq!(
                uint64s(&groups, "num_rows"),
                each_group(RowGroupMetaData::num_rows)
            );
            assert_eq!(
                uint64s(&groups, "num_columns"),
                each_group(|group| group.num_columns() as i64)
            );
            assert_eq!(
                uint64s(&groups, "compressed_bytes"),
                each_group(RowGroupMetaData::compressed_size)
            );
            assert_eq!(
                uint64s(&groups, "uncompressed_bytes"),
                each_group(RowGroupMetaData::total_byte_size)
            );
            assert_eq!(
                uint64s(&groups, "total_byte_size"),
                each_group(RowGroupMetaData::total_byte_size)
            );
            assert_eq!(
                uint64s(&groups, "file_offset"),
                each_group(|group| group.file_offset().expect("the writer states each offset"))
            );
            assert_eq!(
                float64s(&groups, "column_index_coverage"),
                groups_metadata
                    .iter()
                    .map(|group| Some(share(group, |chunk| {
                        chunk.column_index_offset().is_some()
                            && chunk.offset_index_offset().is_some()
                    })))
                    .collect::<Vec<_>>()
            );
            assert_eq!(
                float64s(&groups, "bloom_filter_coverage"),
                groups_metadata
                    .iter()
                    .map(|group| Some(share(group, |chunk| chunk.bloom_filter_offset().is_some())))
                    .collect::<Vec<_>>()
            );
            assert_eq!(
                texts(&groups, "sorting_columns"),
                groups_metadata
                    .iter()
                    .map(|group| {
                        let keys = group.sorting_columns()?.iter().map(|key| {
                            let column = group.column(key.column_idx as usize);
                            format!(
                                "{} {} NULLS {}",
                                column.column_path().string(),
                                if key.descending { "DESC" } else { "ASC" },
                                if key.nulls_first { "FIRST" } else { "LAST" }
                            )
                        });
                        Some(keys.collect::<Vec<_>>().join(", "))
                    })
                    .collect::<Vec<_>>()
            );

            let chunks_metadata = groups_metadata
                .iter()
                .enumerate()
                .flat_map(|(group, metadata)| {
                    let columns = metadata.columns().iter().enumerate();
                    columns.map(move |(column, chunk)| (group as u64, column as u64, chunk))
                })
                .collect::<Vec<_>>();
            let chunks = column_chunks_batch(&subject).unwrap();
            let each_chunk = |reading: &dyn Fn(&ColumnChunkMetaData) -> Option<u64>| {
                let readings = chunks_metadata.iter().map(|(_, _, chunk)| reading(chunk));
                readings.collect::<Vec<_>>()
            };
            let each_text = |reading: &dyn Fn(&ColumnChunkMetaData) -> Option<String>| {
                let readings = chunks_metadata.iter().map(|(_, _, chunk)| reading(chunk));
                readings.collect::<Vec<_>>()
            };
            let availability =
                |present: bool| Some(if present { "NotLoaded" } else { "NotPresent" }.into());
            assert_eq!(
                uint64s(&chunks, "row_group"),
                chunks_metadata
                    .iter()
                    .map(|(group, ..)| Some(*group))
                    .collect::<Vec<_>>()
            );
            assert_eq!(
                uint64s(&chunks, "column"),
                chunks_metadata
                    .iter()
                    .map(|(_, column, _)| Some(*column))
                    .collect::<Vec<_>>()
            );
            assert_eq!(
                texts(&chunks, "path"),
                each_text(&|chunk| Some(chunk.column_path().string()))
            );
            assert_eq!(
                texts(&chunks, "physical_type"),
                each_text(&|chunk| Some(format!("{:?}", chunk.column_type())))
            );
            assert_eq!(
                texts(&chunks, "codec"),
                each_text(&|chunk| Some(format!("{:?}", chunk.compression_codec())))
            );
            assert_eq!(
                texts(&chunks, "encodings"),
                each_text(&|chunk| {
                    let encodings = chunk.encodings().map(|encoding| format!("{encoding:?}"));
                    Some(encodings.collect::<Vec<_>>().join(", "))
                })
            );
            assert_eq!(
                uint64s(&chunks, "num_values"),
                each_chunk(&|chunk| Some(chunk.num_values() as u64))
            );
            assert_eq!(
                uint64s(&chunks, "null_count"),
                each_chunk(&|chunk| chunk.statistics().and_then(Statistics::null_count_opt))
            );
            assert_eq!(
                uint64s(&chunks, "compressed_bytes"),
                each_chunk(&|chunk| Some(chunk.compressed_size() as u64))
            );
            assert_eq!(
                uint64s(&chunks, "uncompressed_bytes"),
                each_chunk(&|chunk| Some(chunk.uncompressed_size() as u64))
            );
            assert_eq!(
                int64s(&chunks, "data_page_offset"),
                chunks_metadata
                    .iter()
                    .map(|(_, _, chunk)| Some(chunk.data_page_offset()))
                    .collect::<Vec<_>>()
            );
            assert_eq!(
                texts(&chunks, "min_value"),
                each_text(&|chunk| bound(chunk, false))
            );
            assert_eq!(
                texts(&chunks, "max_value"),
                each_text(&|chunk| bound(chunk, true))
            );
            assert_eq!(
                texts(&chunks, "column_index"),
                each_text(&|chunk| availability(chunk.column_index_offset().is_some()))
            );
            assert_eq!(
                texts(&chunks, "bloom_filter"),
                each_text(&|chunk| availability(chunk.bloom_filter_offset().is_some()))
            );
            for (state, (_, _, chunk)) in
                texts(&chunks, "offset_index").iter().zip(&chunks_metadata)
            {
                match chunk.offset_index_offset() {
                    Some(_) => assert!(matches!(state.as_deref(), Some("Loaded" | "NotLoaded"))),
                    None => assert_eq!(state.as_deref(), Some("NotPresent")),
                }
            }
            for (logical, physical) in texts(&chunks, "logical_type")
                .into_iter()
                .zip(texts(&chunks, "physical_type"))
            {
                assert!(!logical.unwrap().is_empty() && physical.is_some());
            }
        }

        // The varied file differs where the demo's readings are alike, so
        // a column stating another's reading cannot pass by coincidence.
        let subject = open(&varied);
        let groups = row_groups_batch(&subject).unwrap();
        let chunks = column_chunks_batch(&subject).unwrap();
        assert_eq!(uint64s(&groups, "num_rows"), [Some(2), Some(5), Some(9)]);
        assert!(
            texts(&groups, "sorting_columns")
                .iter()
                .all(Option::is_some)
        );
        let nulls = uint64s(&chunks, "null_count");
        assert!(nulls.contains(&None) && nulls.iter().flatten().any(|&count| count > 0));
        let logical = texts(&chunks, "logical_type");
        let physical = texts(&chunks, "physical_type");
        assert!(
            logical
                .iter()
                .zip(&physical)
                .any(|(logical, physical)| logical != physical)
        );
        let codecs = texts(&chunks, "codec");
        assert!(codecs.iter().any(|codec| codec != &codecs[0]));
    }

    /// Each `pages` column the footer and the offset index state apart from
    /// the Page headers, by its name: a Column Chunk's Pages, header and
    /// body, add up to its compressed and uncompressed sizes and its data
    /// Pages to its values; each data Page sits where the offset index
    /// places it, at its first row, and a dictionary Page where the footer
    /// places the dictionary; a dictionary Page is no data Page; and only
    /// version 2 headers state rows, which add up to the Row Group's.
    /// The Page headers' own fields are the inventory's, held to the bytes
    /// by the Page header and inventory tests.
    #[test]
    fn the_pages_table_states_the_footer_and_offset_index_by_column_name() {
        let scratch = Scratch::new("pages");
        let varied = varied(&scratch.0);
        for path in [demo_path(), varied.clone()] {
            let subject = open(&path);
            let footer = footer(&path);
            let offset_index = footer
                .offset_index()
                .expect("both files carry an offset index");
            let pages = pages_batch(&subject).unwrap();
            let row_group = uint64s(&pages, "row_group");
            let column = uint64s(&pages, "column");
            let ordinal = uint64s(&pages, "page");
            let data_page = uint64s(&pages, "data_page");
            let page_type = texts(&pages, "page_type");
            let encoding = texts(&pages, "encoding");
            let file_offset = uint64s(&pages, "file_offset");
            let header = uint64s(&pages, "header_bytes");
            let compressed = uint64s(&pages, "compressed_bytes");
            let uncompressed = uint64s(&pages, "uncompressed_bytes");
            let values = uint64s(&pages, "num_values");
            let rows = uint64s(&pages, "num_rows");
            let nulls = uint64s(&pages, "null_count");
            let first_row = uint64s(&pages, "first_row_index");
            let previewable = booleans(&pages, "previewable");
            let mut next = 0;
            for (group_index, group) in footer.row_groups().iter().enumerate() {
                for (column_index, chunk) in group.columns().iter().enumerate() {
                    let start = next;
                    while next < pages.num_rows()
                        && row_group[next] == Some(group_index as u64)
                        && column[next] == Some(column_index as u64)
                    {
                        next += 1;
                    }
                    let chunk_pages = start..next;
                    assert!(!chunk_pages.is_empty(), "{group_index}:{column_index}");
                    let bytes = |body: &[Option<u64>]| {
                        chunk_pages
                            .clone()
                            .map(|page| header[page].unwrap() + body[page].unwrap())
                            .sum::<u64>()
                    };
                    assert_eq!(bytes(&compressed), chunk.compressed_size() as u64);
                    assert_eq!(bytes(&uncompressed), chunk.uncompressed_size() as u64);
                    assert_eq!(
                        ordinal[chunk_pages.clone()],
                        (0..chunk_pages.len() as u64).map(Some).collect::<Vec<_>>()
                    );
                    let data = chunk_pages
                        .clone()
                        .filter(|&page| data_page[page].is_some())
                        .collect::<Vec<_>>();
                    assert_eq!(
                        data.iter()
                            .map(|&page| data_page[page].unwrap())
                            .collect::<Vec<_>>(),
                        (0..data.len() as u64).collect::<Vec<_>>()
                    );
                    assert_eq!(
                        data.iter().map(|&page| values[page].unwrap()).sum::<u64>(),
                        chunk.num_values() as u64
                    );
                    let encodings = chunk
                        .encodings()
                        .map(|encoding| format!("{encoding:?}"))
                        .collect::<Vec<_>>();
                    for page in chunk_pages.clone() {
                        let dictionary = data_page[page].is_none();
                        assert_eq!(
                            page_type[page].as_deref() == Some("DICTIONARY_PAGE"),
                            dictionary
                        );
                        assert_eq!(previewable[page], Some(!dictionary));
                        if dictionary {
                            assert_eq!(
                                file_offset[page],
                                chunk.dictionary_page_offset().map(|offset| offset as u64)
                            );
                        }
                        assert!(encodings.contains(encoding[page].as_ref().unwrap()));
                        if page_type[page].as_deref() != Some("DATA_PAGE_V2") {
                            assert_eq!(rows[page], None);
                        }
                    }
                    if data
                        .iter()
                        .all(|&page| page_type[page].as_deref() == Some("DATA_PAGE_V2"))
                    {
                        assert_eq!(
                            data.iter().map(|&page| rows[page].unwrap()).sum::<u64>(),
                            group.num_rows() as u64
                        );
                        if let Some(stated) =
                            chunk.statistics().and_then(Statistics::null_count_opt)
                        {
                            assert_eq!(
                                data.iter().map(|&page| nulls[page].unwrap()).sum::<u64>(),
                                stated
                            );
                        }
                    }
                    let locations = offset_index[group_index][column_index].page_locations();
                    assert_eq!(data.len(), locations.len());
                    for (&page, location) in data.iter().zip(locations) {
                        assert_eq!(file_offset[page], Some(location.offset as u64));
                        assert_eq!(
                            header[page].unwrap() + compressed[page].unwrap(),
                            location.compressed_page_size as u64
                        );
                        assert_eq!(first_row[page], Some(location.first_row_index as u64));
                    }
                }
            }
            assert_eq!(next, pages.num_rows());
        }

        // The varied file's Pages differ where the demo's are alike: version
        // 2 headers that state rows, Column Chunks of several data Pages, and
        // a repeated column whose values are not its rows.
        let pages = pages_batch(&open(&varied)).unwrap();
        let page_type = texts(&pages, "page_type");
        assert!(page_type.contains(&Some("DATA_PAGE_V2".into())));
        assert!(page_type.contains(&Some("DICTIONARY_PAGE".into())));
        let first_rows = uint64s(&pages, "first_row_index");
        assert!(first_rows.iter().flatten().any(|&row| row > 0));
        let values = uint64s(&pages, "num_values");
        let rows = uint64s(&pages, "num_rows");
        assert!(
            values
                .iter()
                .zip(&rows)
                .any(|(values, rows)| rows.is_some() && values != rows)
        );
    }
}
