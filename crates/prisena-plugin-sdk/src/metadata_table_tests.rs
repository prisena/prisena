use super::*;
use crate::funding_test_alloc::measure;
use crate::plugin_support::current_thread_runtime;
use datafusion::arrow::array::Array;
use datafusion::execution::TaskContext;
use datafusion::execution::memory_pool::{GreedyMemoryPool, MemoryPool};
use datafusion::execution::runtime_env::RuntimeEnvBuilder;
use datafusion::prelude::{SessionConfig, SessionContext};

const COLUMNS: [MetadataColumn; 5] = [
    MetadataColumn::new("path", MetadataKind::Utf8),
    MetadataColumn::nullable("declared_bytes", MetadataKind::UInt64),
    MetadataColumn::new("version", MetadataKind::Int64),
    MetadataColumn::nullable("data_change", MetadataKind::Boolean),
    MetadataColumn::nullable("deleted_at", MetadataKind::TimestampMillis),
];

/// Rows a test Session retained: one tuple per row, in `COLUMNS`' order.
type Row = (String, Option<u64>, i64, Option<bool>, Option<i64>);
struct Files(Vec<Row>);

impl RetainedRows for Files {
    fn columns(&self) -> &'static [MetadataColumn] {
        &COLUMNS
    }
    fn rows(&self) -> usize {
        self.0.len()
    }
    fn cell(&self, row: usize, column: usize) -> MetadataCell<'_> {
        let (path, bytes, version, change, deleted) = &self.0[row];
        match column {
            0 => MetadataCell::Utf8(path),
            1 => bytes.map_or(MetadataCell::Null, MetadataCell::UInt64),
            2 => MetadataCell::Int64(*version),
            3 => change.map_or(MetadataCell::Null, MetadataCell::Boolean),
            _ => deleted.map_or(MetadataCell::Null, MetadataCell::TimestampMillis),
        }
    }
}

fn files(rows: usize) -> Files {
    Files(
        (0..rows)
            .map(|row| {
                (
                    format!("part-{row:05}.parquet"),
                    (row % 3 != 1).then_some(row as u64 * 100),
                    row as i64 - 2,
                    (row % 4 != 2).then_some(row % 2 == 0),
                    (row % 5 != 3).then_some(1_700_000_000_000 + row as i64),
                )
            })
            .collect(),
    )
}

/// Rows whose cell disagrees with its column: `bad` is the cell at row 1.
struct Disagreeing(MetadataCell<'static>);

impl RetainedRows for Disagreeing {
    fn columns(&self) -> &'static [MetadataColumn] {
        &COLUMNS[..2]
    }
    fn rows(&self) -> usize {
        3
    }
    fn cell(&self, row: usize, column: usize) -> MetadataCell<'_> {
        match (row, column) {
            (1, 0) => self.0,
            (_, 0) => MetadataCell::Utf8("x"),
            _ => MetadataCell::UInt64(1),
        }
    }
}

/// Any rows under the given columns, every cell `NULL`.
struct Declared(&'static [MetadataColumn]);

impl RetainedRows for Declared {
    fn columns(&self) -> &'static [MetadataColumn] {
        self.0
    }
    fn rows(&self) -> usize {
        0
    }
    fn cell(&self, _: usize, _: usize) -> MetadataCell<'_> {
        MetadataCell::Null
    }
}

fn context(pool: Arc<dyn MemoryPool>) -> TaskContext {
    let runtime = RuntimeEnvBuilder::new()
        .with_memory_pool(pool)
        .build_arc()
        .unwrap();
    TaskContext::default().with_runtime(runtime)
}

/// A Query's planning P of `bytes` beyond its own controls.
fn planning(bytes: usize) -> QueryPlanningOwner {
    let total = QueryPlanningOwner::control_bytes().unwrap() + bytes;
    let pool: Arc<dyn MemoryPool> = Arc::new(GreedyMemoryPool::new(total));
    QueryPlanningOwner::admit(&context(pool), total).unwrap()
}

fn live(planning: &QueryPlanningOwner) -> usize {
    planning.logical_live() - QueryPlanningOwner::control_bytes().unwrap()
}

#[test]
fn binding_pays_the_provider_and_schema_and_the_values_keep_the_schema_paid() {
    let p = planning(1 << 20);
    let rows = files(4);
    let quote = funded_metadata_table_bytes::<Files>(&COLUMNS).unwrap();
    let (table, stats) = measure(|| funded_metadata_table("files", rows, &p).unwrap());
    // Every allocation of the bind is priced exactly, and paid first.
    assert_eq!(stats.requested, quote);
    assert_eq!(live(&p), quote);
    let schema = table.table.provider.schema();
    assert_eq!(schema.fields().len(), COLUMNS.len());
    assert_eq!(
        schema.field(4).data_type(),
        &DataType::Timestamp(TimeUnit::Millisecond, Some("UTC".into()))
    );
    assert!(!schema.field(0).is_nullable() && schema.field(1).is_nullable());
    drop(schema);
    // The guard's value owner keeps the schema paid after the provider drops.
    let FundedMetadataTable { table, values } = table;
    drop(table);
    assert_eq!(
        live(&p),
        schema_bytes(&COLUMNS).unwrap() + arc_layout::<SchemaHold>().unwrap()
    );
    drop(values);
    assert_eq!(live(&p), 0);
}

#[test]
fn binding_refuses_invalid_declarations_and_an_unpaid_schema() {
    let p = planning(1 << 20);
    for name in ["data", "Files", "", "1files", "file-list"] {
        assert_eq!(
            funded_metadata_table(name, files(1), &p).err(),
            Some(MetadataTableError::Declaration),
            "{name}"
        );
    }
    const EMPTY: [MetadataColumn; 0] = [];
    const TWICE: [MetadataColumn; 2] = [
        MetadataColumn::new("path", MetadataKind::Utf8),
        MetadataColumn::new("path", MetadataKind::UInt64),
    ];
    const UPPER: [MetadataColumn; 1] = [MetadataColumn::new("Path", MetadataKind::Utf8)];
    const SPACED: [MetadataColumn; 1] = [MetadataColumn::new("a path", MetadataKind::Utf8)];
    for columns in [&EMPTY[..], &TWICE, &UPPER, &SPACED] {
        assert_eq!(
            funded_metadata_table("files", Declared(columns), &p).err(),
            Some(MetadataTableError::Declaration)
        );
    }
    assert_eq!(live(&p), 0);
    let short = planning(funded_metadata_table_bytes::<Files>(&COLUMNS).unwrap() - 1);
    assert_eq!(
        funded_metadata_table("files", files(1), &short).err(),
        Some(MetadataTableError::Funding(FundingError::Capacity))
    );
    assert_eq!(live(&short), 0);
}

#[test]
fn a_scan_pays_its_exact_quote_first_and_keeps_it_until_the_last_buffer_alias() {
    let p = planning(1 << 20);
    let (table, _hold) = provider(files(9), &p).unwrap();
    let bound = live(&p);
    let quote = quote(&table.rows, 4, 0).unwrap();
    let (batches, stats) = measure(|| table.build(4, 0).unwrap());
    assert_eq!(live(&p) - bound, quote.bytes);
    // Everything is priced exactly but Arrow's buffer controls, whose price is
    // an upper bound.
    assert!(
        stats.requested <= quote.bytes,
        "{stats:?} > {}",
        quote.bytes
    );
    assert!(
        quote.bytes - stats.requested <= quote.buffers * buffer_control_bytes().unwrap(),
        "{stats:?}"
    );
    assert_eq!(
        batches
            .iter()
            .map(RecordBatch::num_rows)
            .collect::<Vec<_>>(),
        [4, 4, 1]
    );
    // A slice of one column keeps the whole batch paid, and nothing else does.
    let alias = batches[2].column(0).slice(0, 1);
    drop(batches);
    assert_eq!(live(&p) - bound, quote.bytes);
    drop(alias);
    assert_eq!(live(&p), bound);
}

#[test]
fn a_scan_that_p_cannot_cover_builds_nothing() {
    let bind = funded_metadata_table_bytes::<Files>(&COLUMNS).unwrap();
    let probe = planning(1 << 20);
    let (table, _hold) = provider(files(6), &probe).unwrap();
    let quote = quote(&table.rows, 8192, 0).unwrap().bytes;
    drop((table, _hold));

    let short = planning(bind + quote - 1);
    let (table, _hold) = provider(files(6), &short).unwrap();
    let (refused, stats) = measure(|| table.build(8192, 0).map(|_| ()));
    assert!(
        matches!(&refused, Err(DataFusionError::Execution(message)) if message == FundingError::Capacity.message())
    );
    // The only allocation is the refusal's own message.
    assert_eq!(
        (stats.calls, stats.requested),
        (1, FundingError::Capacity.message().len())
    );
    assert_eq!(live(&short), bind);

    let exact = planning(bind + quote);
    let (table, _hold) = provider(files(6), &exact).unwrap();
    let batches = table.build(8192, 0).unwrap();
    assert_eq!(live(&exact), bind + quote);
    drop(batches);
    assert_eq!(live(&exact), bind);
}

#[test]
fn cells_become_typed_columns_with_nulls_and_utc_timestamps() {
    let p = planning(1 << 20);
    let (table, _hold) = provider(files(6), &p).unwrap();
    let batches = table.build(8192, 0).unwrap();
    let [batch] = &batches[..] else {
        panic!("six rows fit one batch")
    };
    let paths = batch
        .column(0)
        .as_any()
        .downcast_ref::<StringArray>()
        .unwrap();
    assert_eq!(paths.value(5), "part-00005.parquet");
    assert_eq!(paths.null_count(), 0);
    let bytes = batch
        .column(1)
        .as_any()
        .downcast_ref::<UInt64Array>()
        .unwrap();
    assert_eq!(
        bytes.iter().collect::<Vec<_>>(),
        [Some(0), None, Some(200), Some(300), None, Some(500)]
    );
    let versions = batch
        .column(2)
        .as_any()
        .downcast_ref::<Int64Array>()
        .unwrap();
    assert_eq!(versions.values().to_vec(), [-2, -1, 0, 1, 2, 3]);
    assert!(versions.nulls().is_none());
    let changes = batch
        .column(3)
        .as_any()
        .downcast_ref::<BooleanArray>()
        .unwrap();
    assert_eq!(
        changes.iter().collect::<Vec<_>>(),
        [
            Some(true),
            Some(false),
            None,
            Some(false),
            Some(true),
            Some(false)
        ]
    );
    let deleted = batch
        .column(4)
        .as_any()
        .downcast_ref::<TimestampMillisecondArray>()
        .unwrap();
    assert_eq!(deleted.timezone(), Some("UTC"));
    assert_eq!(deleted.value(5), 1_700_000_000_005);
    assert!(deleted.is_null(3));
}

#[test]
fn an_empty_table_still_reads_one_empty_batch() {
    let p = planning(1 << 20);
    let (table, _hold) = provider(files(0), &p).unwrap();
    let quote = quote(&table.rows, 4, 0).unwrap();
    let (batches, stats) = measure(|| table.build(4, 0).unwrap());
    assert!(stats.requested <= quote.bytes);
    assert_eq!(batches.len(), 1);
    assert_eq!(batches[0].num_rows(), 0);
    assert_eq!(batches[0].schema(), table.schema());
}

#[test]
fn a_cell_that_differs_from_its_column_refuses_the_scan_and_returns_its_payment() {
    let p = planning(1 << 20);
    for bad in [
        MetadataCell::Null,
        MetadataCell::UInt64(1),
        MetadataCell::TimestampMillis(1),
    ] {
        let (table, _hold) = provider(Disagreeing(bad), &p).unwrap();
        let bound = live(&p);
        assert!(matches!(
            table.build(8192, 0),
            Err(DataFusionError::Internal(_))
        ));
        assert_eq!(live(&p), bound, "{bad:?}");
    }
}

#[test]
fn a_binder_prices_a_full_scan_from_the_rows_alone() {
    let p = planning(1 << 20);
    let rows = files(9);
    let priced = metadata_scan_bytes(&rows, 4).unwrap();
    let (table, _hold) = provider(rows, &p).unwrap();
    assert_eq!(priced, quote(&table.rows, 4, COLUMNS.len()).unwrap().bytes);
    // A batch size of zero reads as one row per batch, as a scan does.
    assert_eq!(
        metadata_scan_bytes(&table.rows, 0).unwrap(),
        quote(&table.rows, 1, COLUMNS.len()).unwrap().bytes
    );
    assert_eq!(
        metadata_scan_bytes(&Disagreeing(MetadataCell::Null), 4),
        Err(MetadataTableError::Rows)
    );
}

#[test]
fn combined_value_owner_pays_its_own_storage() {
    let p = planning(1 << 20);
    let (first, second) = (
        RetainedValueOwner::from_arc(Arc::new(1_u8)),
        RetainedValueOwner::from_arc(Arc::new(2_u8)),
    );
    let (owner, stats) = measure(|| combined_value_owner([first, second], &p).unwrap());
    assert_eq!(stats.requested, combined_value_owner_bytes::<2>().unwrap());
    assert_eq!(live(&p), stats.requested);
    drop(owner);
    assert_eq!(live(&p), 0);
}

#[test]
fn open_describes_the_registered_columns_at_their_price() {
    let (described, stats) = measure(|| describe("files", &COLUMNS));
    assert_eq!(Some(stats.requested), describe_bytes("files", &COLUMNS));
    assert_eq!(described.name, "files");
    let p = planning(1 << 20);
    let (table, _hold) = provider(files(1), &p).unwrap();
    assert_eq!(
        described.columns,
        table
            .schema()
            .fields()
            .iter()
            .map(|field: &FieldRef| field.name().clone())
            .collect::<Vec<_>>()
    );
}

#[test]
fn sql_reads_the_table_in_query_batches_and_retires_every_payment() {
    let p = planning(1 << 20);
    let funded = funded_metadata_table("files", files(10), &p).unwrap();
    let bound = live(&p);
    let context = SessionContext::new_with_config(SessionConfig::new().with_batch_size(3));
    context
        .register_table("files", Arc::clone(&funded.table.provider))
        .unwrap();
    current_thread_runtime("test").unwrap().block_on(async {
        let count = context
            .sql("select count(*) as n from files")
            .await
            .unwrap()
            .collect()
            .await
            .unwrap();
        let n = count[0]
            .column(0)
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap();
        assert_eq!(n.value(0), 10);
        let changed = context
            .sql(
                "select path, declared_bytes from files \
                 where data_change and deleted_at is not null order by path",
            )
            .await
            .unwrap()
            .collect()
            .await
            .unwrap();
        let paths = changed
            .iter()
            .flat_map(|batch| {
                let column = batch
                    .column(0)
                    .as_any()
                    .downcast_ref::<StringArray>()
                    .unwrap();
                (0..column.len())
                    .map(|row| column.value(row).to_owned())
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        assert_eq!(paths, ["part-00000.parquet", "part-00004.parquet"]);
        // A result row may keep its payment; this one is dropped here.
        drop(changed);
        drop(count);
    });
    assert_eq!(live(&p), bound);
    drop(context);
    let FundedMetadataTable { table, values } = funded;
    drop(table);
    drop(values);
    assert_eq!(live(&p), 0);
}
