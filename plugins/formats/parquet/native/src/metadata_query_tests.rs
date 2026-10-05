//! The metadata tables a Session's Query reads, built column by column for
//! each scan's projection, against the same tables built whole with the plan
//! projecting them (how they were built before). Over one SQL corpus, on the
//! tracked fixture and on a synthetic file with Dictionary Pages, NULL
//! readings and string statistics, both read the same rows in the same
//! order with the same types and nullability, under the same physical plan,
//! with the same number of builds; the projected tables never build more
//! bytes, and a `COUNT(*)` or a narrow projection builds less.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use datafusion::arrow::array::{ArrayRef, Float64Array, Int64Array, StringArray};
use datafusion::arrow::datatypes::{DataType, Field, Schema};
use datafusion::arrow::record_batch::RecordBatch;
use datafusion::catalog::TableProvider;
use datafusion::parquet::arrow::ArrowWriter;
use datafusion::parquet::file::properties::{EnabledStatistics, WriterProperties};
use datafusion::physical_plan::displayable;
use datafusion::prelude::{SessionConfig, SessionContext};
use prisena_parquet::{ParquetOpenBudget, ParquetSubject, inspect_parquet_file_with_policy};
use prisena_plugin_sdk::adapter::RetainedTable;

use super::*;

/// Reordered, repeated and empty projections, expressions, filters,
/// aggregation, ordering with limits, an identity self join, a CTE named
/// twice, `UNION ALL`, `IN` and `EXISTS` subqueries, nullable string
/// statistics and `information_schema`.
const CORPUS: &[&str] = &[
    "SELECT COUNT(*) AS n FROM pages",
    "SELECT COUNT(*) AS n FROM column_chunks",
    "SELECT COUNT(*) AS n FROM row_groups",
    "SELECT COUNT(min_value) AS stated, COUNT(null_count) AS nulls, COUNT(*) AS n FROM column_chunks",
    "SELECT page FROM pages",
    "SELECT * FROM pages",
    "SELECT * FROM column_chunks",
    "SELECT * FROM row_groups",
    "SELECT compressed_bytes, page, row_group FROM pages",
    "SELECT page, page AS again, row_group FROM pages",
    "SELECT 1 AS one FROM pages",
    "SELECT row_group * 1000 + column AS chunk, compressed_bytes - header_bytes AS body FROM pages",
    "SELECT path, min_value, max_value, null_count FROM column_chunks \
     ORDER BY max_value DESC NULLS LAST, row_group, column LIMIT 5",
    "SELECT page_type, data_page, encoding, num_rows, first_row_index FROM pages \
     WHERE data_page IS NULL OR encoding IS NULL ORDER BY row_group, column, page",
    "SELECT row_group, column, COUNT(*) AS pages, SUM(compressed_bytes) AS bytes FROM pages \
     GROUP BY row_group, column ORDER BY row_group, column",
    "SELECT COUNT(*) AS n, SUM(compressed_bytes) AS bytes FROM pages WHERE row_group = 0 AND column = 1",
    "SELECT COUNT(*) AS n FROM pages a JOIN pages b \
     ON a.row_group = b.row_group AND a.column = b.column AND a.page = b.page",
    "WITH p AS (SELECT row_group, compressed_bytes FROM pages) \
     SELECT (SELECT COUNT(*) FROM p) AS n, (SELECT SUM(compressed_bytes) FROM p) AS bytes",
    "SELECT row_group FROM pages UNION ALL SELECT row_group FROM row_groups ORDER BY row_group",
    "SELECT c.path FROM column_chunks c \
     WHERE c.row_group IN (SELECT row_group FROM row_groups WHERE num_rows > 0) \
     ORDER BY c.row_group, c.column",
    "SELECT r.row_group FROM row_groups r \
     WHERE EXISTS (SELECT 1 FROM pages p WHERE p.row_group = r.row_group) ORDER BY r.row_group",
    "SELECT p.page_type, COUNT(*) AS n FROM pages p JOIN column_chunks c \
     ON p.row_group = c.row_group AND p.column = c.column GROUP BY p.page_type ORDER BY p.page_type",
    "SELECT * FROM pages ORDER BY file_offset DESC LIMIT 3",
    "SELECT sorting_columns, column_index_coverage FROM row_groups ORDER BY row_group",
    "SELECT table_name, column_name, data_type, is_nullable FROM information_schema.columns \
     WHERE table_name IN ('pages', 'column_chunks', 'row_groups') \
     ORDER BY table_name, ordinal_position",
];

/// Builds and built Arrow bytes of one side's tables.
#[derive(Default)]
struct Built {
    builds: AtomicUsize,
    bytes: AtomicUsize,
}

impl Built {
    fn record(&self, batch: &RecordBatch) {
        self.builds.fetch_add(1, Ordering::SeqCst);
        self.bytes
            .fetch_add(batch.get_array_memory_size(), Ordering::SeqCst);
    }

    fn take(&self) -> (usize, usize) {
        (
            self.builds.swap(0, Ordering::SeqCst),
            self.bytes.swap(0, Ordering::SeqCst),
        )
    }
}

/// The Session's metadata tables as the plugin registers them, counted.
fn projected_tables(subject: &ParquetSubject, built: &Arc<Built>) -> SessionContextTables {
    metadata_tables(subject)
        .into_iter()
        .map(|table| {
            let index = METADATA_TABLES
                .iter()
                .position(|metadata| metadata.name == table.name)
                .unwrap();
            let projected = METADATA_TABLES[index].projected;
            let subject = subject.clone();
            let built = Arc::clone(built);
            let provider = RetainedTable::projected(table.provider.schema(), move |projection| {
                let batch = projected(&subject, projection)?;
                built.record(&batch);
                Ok(batch)
            });
            (table.name, Arc::new(provider) as Arc<dyn TableProvider>)
        })
        .collect()
}

/// The same tables built whole for every scan, the plan projecting them.
fn whole_tables(subject: &ParquetSubject, built: &Arc<Built>) -> SessionContextTables {
    METADATA_TABLES
        .iter()
        .map(|table| {
            let batch = table.batch;
            let subject = subject.clone();
            let built = Arc::clone(built);
            let provider = RetainedTable::new((table.schema)(), move || {
                let batch = batch(&subject)?;
                built.record(&batch);
                Ok(batch)
            });
            (table.name, Arc::new(provider) as Arc<dyn TableProvider>)
        })
        .collect()
}

type SessionContextTables = Vec<(&'static str, Arc<dyn TableProvider>)>;

/// A context configured as the executor's (batch size, join batches,
/// `information_schema`), with `tables` registered.
fn context(batch_size: usize, partitions: usize, tables: SessionContextTables) -> SessionContext {
    let config = SessionConfig::new()
        .with_batch_size(batch_size)
        .with_target_partitions(partitions)
        .with_enforce_batch_size_in_joins(true)
        .with_information_schema(true);
    let context = SessionContext::new_with_config(config);
    for (name, provider) in tables {
        context.register_table(name, provider).unwrap();
    }
    context
}

/// The rows (with their schema) and the indented physical plan of `sql`.
async fn run(context: &SessionContext, sql: &str) -> (Vec<RecordBatch>, String) {
    let frame = context.sql(sql).await.unwrap();
    let plan = frame.create_physical_plan().await.unwrap();
    let text = displayable(plan.as_ref()).indent(true).to_string();
    let rows = datafusion::physical_plan::collect(plan, context.task_ctx())
        .await
        .unwrap();
    (rows, text)
}

/// Each row as text, sorted: rows compared as a multiset, for a statement
/// whose order the plan leaves to its partitions.
fn sorted_rows(batch: &RecordBatch) -> Vec<String> {
    let options = datafusion::arrow::util::display::FormatOptions::default().with_null("NULL");
    let formatters = batch
        .columns()
        .iter()
        .map(|column| {
            datafusion::arrow::util::display::ArrayFormatter::try_new(column.as_ref(), &options)
                .unwrap()
        })
        .collect::<Vec<_>>();
    let mut rows = (0..batch.num_rows())
        .map(|row| {
            formatters
                .iter()
                .map(|formatter| formatter.value(row).to_string())
                .collect::<Vec<_>>()
                .join("|")
        })
        .collect::<Vec<_>>();
    rows.sort();
    rows
}

/// The rows as one batch, so batch boundaries are not compared.
fn concatenated(rows: &[RecordBatch], plan: &str) -> RecordBatch {
    let schema = rows.first().map_or_else(
        || {
            panic!("every corpus statement returns a batch: {plan}");
        },
        RecordBatch::schema,
    );
    datafusion::arrow::compute::concat_batches(&schema, rows).unwrap()
}

fn compare(subject: &ParquetSubject, label: &str) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    // One partition fixes every statement's row order; several partitions
    // leave an unordered statement's order to the partitions' interleaving.
    for (batch_size, partitions) in [(8192, 1), (8192, 4), (7, 3)] {
        let projected_built = Arc::new(Built::default());
        let whole_built = Arc::new(Built::default());
        let projected = context(
            batch_size,
            partitions,
            projected_tables(subject, &projected_built),
        );
        let whole = context(batch_size, partitions, whole_tables(subject, &whole_built));
        // The providers exactly as the plugin registers them, uncounted.
        let registered = context(
            batch_size,
            partitions,
            metadata_tables(subject)
                .into_iter()
                .map(|table| (table.name, table.provider))
                .collect(),
        );
        runtime.block_on(async {
            for sql in CORPUS {
                let (projected_rows, projected_plan) = run(&projected, sql).await;
                let (whole_rows, whole_plan) = run(&whole, sql).await;
                let (registered_rows, registered_plan) = run(&registered, sql).await;
                let context = format!("{label}, batch {batch_size}: {sql}");
                assert_eq!(projected_plan, whole_plan, "{context}");
                assert_eq!(registered_plan, whole_plan, "{context}");
                let ordered = partitions == 1 || sql.contains("ORDER BY");
                let whole_rows = concatenated(&whole_rows, &whole_plan);
                for rows in [
                    concatenated(&projected_rows, &projected_plan),
                    concatenated(&registered_rows, &registered_plan),
                ] {
                    assert_eq!(rows.schema(), whole_rows.schema(), "{context}");
                    if ordered {
                        assert_eq!(rows, whole_rows, "{context}");
                    } else {
                        assert_eq!(sorted_rows(&rows), sorted_rows(&whole_rows), "{context}");
                    }
                }
                let (projected_builds, projected_bytes) = projected_built.take();
                let (whole_builds, whole_bytes) = whole_built.take();
                assert_eq!(projected_builds, whole_builds, "{context}");
                assert!(projected_bytes <= whole_bytes, "{context}");
                if sql.starts_with("SELECT COUNT(*) AS n FROM") && !sql.contains("JOIN") {
                    assert!(projected_plan.contains("PlaceholderRowExec"), "{context}");
                    assert!(!projected_plan.contains("DataSourceExec"), "{context}");
                    assert_eq!(projected_bytes, 0, "{context}");
                }
                if *sql == "SELECT page FROM pages" {
                    assert!(projected_bytes * 4 < whole_bytes, "{context}");
                }
                if sql.contains("information_schema") {
                    assert_eq!((projected_builds, whole_builds), (0, 0), "{context}");
                }
            }
        });
    }
}

fn open(path: &Path) -> ParquetSubject {
    inspect_parquet_file_with_policy(path, 0, &ParquetOpenBudget::default())
        .expect("the fixture opens")
        .0
}

/// Several Row Groups and Pages per Column Chunk, a dictionary-encoded
/// column, NULL strings, string statistics and a column with none.
fn write_varied(path: &Path) {
    let schema = Arc::new(Schema::new(vec![
        Field::new("id", DataType::Int64, false),
        Field::new("name", DataType::Utf8, true),
        Field::new("category", DataType::Utf8, false),
        Field::new("value", DataType::Float64, true),
    ]));
    let properties = WriterProperties::builder()
        .set_max_row_group_row_count(Some(40))
        .set_data_page_row_count_limit(8)
        .set_write_batch_size(8)
        .set_dictionary_enabled(false)
        .set_column_dictionary_enabled("category".into(), true)
        .set_statistics_enabled(EnabledStatistics::Page)
        .set_column_statistics_enabled("value".into(), EnabledStatistics::None)
        .build();
    let file = std::fs::File::create(path).unwrap();
    let mut writer = ArrowWriter::try_new(file, Arc::clone(&schema), Some(properties)).unwrap();
    for group in 0..4_i64 {
        let rows = group * 40..group * 40 + 40;
        let columns: Vec<ArrayRef> = vec![
            Arc::new(rows.clone().collect::<Int64Array>()),
            Arc::new(
                rows.clone()
                    .map(|row| (row % 5 != 0).then(|| format!("name-{row:04}")))
                    .collect::<StringArray>(),
            ),
            Arc::new(
                rows.clone()
                    .map(|row| Some(["red", "green", "blue"][(row % 3) as usize]))
                    .collect::<StringArray>(),
            ),
            Arc::new(
                rows.map(|row| (row % 7 != 0).then_some(row as f64 / 4.0))
                    .collect::<Float64Array>(),
            ),
        ];
        writer
            .write(&RecordBatch::try_new(Arc::clone(&schema), columns).unwrap())
            .unwrap();
    }
    writer.close().unwrap();
}

#[test]
fn projected_metadata_tables_read_what_whole_tables_read() {
    let demo = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../../test-data/prisena-demo.parquet");
    compare(&open(&demo), "demo");

    let directory = std::env::temp_dir().join(format!(
        "prisena-projected-metadata-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("varied.parquet");
    write_varied(&path);
    let varied = open(&path);
    let pages = varied.structure_counts().pages;
    let column_chunks = varied.structure_counts().column_chunks;
    assert_eq!(column_chunks, 16);
    assert!(pages > column_chunks * 2, "{pages} Pages");
    compare(&varied, "varied");
    std::fs::remove_dir_all(&directory).unwrap();
}
