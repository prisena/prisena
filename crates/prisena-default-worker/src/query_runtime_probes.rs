//! Ignored experiments, not a production executor or a throughput assertion.
//! Run through scripts/probe-plugin-runtime.py; every sample executes real
//! DataFusion work and validates its result and same-execution evidence.

use super::*;
use datafusion::arrow::array::{ArrayRef, Int64Array, StringArray, UInt64Array};
use datafusion::arrow::datatypes::{DataType, Field, Schema};
use datafusion::arrow::record_batch::RecordBatch;
use datafusion::datasource::MemTable;
use datafusion::datasource::file_format::parquet::ParquetFormat;
use datafusion::datasource::listing::{
    ListingOptions, ListingTable, ListingTableConfig, ListingTableUrl,
};
use datafusion::parquet::arrow::ArrowWriter;
use datafusion::parquet::file::properties::WriterProperties;
use datafusion::prelude::SQLOptions;
use prisena_model::query_result::ExecutionBinding;
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "prisena-runtime-probe-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn setting(name: &str, default: usize, minimum: usize, maximum: usize) -> usize {
    let value = std::env::var(name)
        .ok()
        .map(|value| value.parse::<usize>().unwrap())
        .unwrap_or(default);
    assert!(
        (minimum..=maximum).contains(&value),
        "probe setting outside its explicit bound"
    );
    value
}

fn runtime(threads: usize) -> tokio::runtime::Runtime {
    if threads == 1 {
        current_thread_runtime("probe").unwrap()
    } else {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(threads)
            .enable_all()
            .build()
            .unwrap()
    }
}

fn engine_settings() -> DataFusionSettings {
    DataFusionSettings {
        memory_limit_mib: Some(512),
        disk_spill: false,
        target_partitions: 4,
        executor_threads: 1,
        batch_size: 8192,
        // The Parquet plugin's filter pushdown, off.
        engine_options: vec![
            ("datafusion.execution.parquet.pushdown_filters", false),
            ("datafusion.execution.parquet.reorder_filters", false),
        ],
        enforce_batch_size_in_joins: true,
    }
}

fn retention() -> ExecutionRetentionLimits {
    use prisena_format_plugin_contract::{
        DEFAULT_RESULT_BATCH_SUMMARIES, DEFAULT_RESULT_CELL_CHARACTERS, DEFAULT_RESULT_PAYLOAD_MIB,
        DEFAULT_RESULT_ROWS,
    };
    ExecutionRetentionLimits {
        rows: DEFAULT_RESULT_ROWS as usize,
        batch_summaries: DEFAULT_RESULT_BATCH_SUMMARIES as usize,
        cell_characters: DEFAULT_RESULT_CELL_CHARACTERS as usize,
        result_bytes: DEFAULT_RESULT_PAYLOAD_MIB * 1024 * 1024,
    }
}

fn evidence(output: &DataFusionQueryOutput) -> String {
    let artifacts = &output.execution.plan_evidence.artifacts;
    assert_eq!(
        artifacts
            .iter()
            .map(|artifact| artifact.phase.native_id)
            .collect::<Vec<_>>(),
        [
            "logical.unoptimized",
            "logical.optimized",
            "physical.planned",
            "physical.executed"
        ]
    );
    assert!(matches!(
        artifacts[3].execution_binding,
        ExecutionBinding::SameExecutionInstance
    ));
    // The Planned phase is drawn before execution; the Executed phase's Raw
    // text reads the drained instance, in the engine's own display: its
    // root, one output partition, produced every row.
    assert!(!artifacts[2].raw.text.contains("output_rows"));
    let terminal_rows = format!(
        "output_rows{{partition=0}}={}",
        datafusion::common::human_readable_count(output.execution.total_rows as usize)
    );
    assert!(
        artifacts[3]
            .raw
            .text
            .lines()
            .next()
            .is_some_and(|line| line.contains(&terminal_rows))
    );
    format!("{:x}", Sha256::digest(artifacts[2].raw.text.as_bytes()))
}

fn data(rows: usize) -> (Arc<dyn TableProvider>, Arc<Schema>, Vec<RecordBatch>) {
    assert!(rows.is_multiple_of(4 * 256));
    let schema = Arc::new(Schema::new(vec![
        Field::new("id", DataType::UInt64, false),
        Field::new("bucket", DataType::UInt64, false),
        Field::new("label", DataType::Utf8, false),
    ]));
    let mut partitions = Vec::new();
    let mut all = Vec::new();
    for partition in 0..4 {
        let start = partition * (rows / 4);
        let end = start + rows / 4;
        let mut batches = Vec::new();
        for first in (start..end).step_by(8192) {
            let last = (first + 8192).min(end);
            let arrays: Vec<ArrayRef> = vec![
                Arc::new(UInt64Array::from(
                    (first..last).map(|id| id as u64).collect::<Vec<_>>(),
                )),
                Arc::new(UInt64Array::from(
                    (first..last)
                        .map(|id| (id % 256) as u64)
                        .collect::<Vec<_>>(),
                )),
                Arc::new(StringArray::from(
                    (first..last)
                        .map(|id| format!("label-{id:08}-{:03}", id % 997))
                        .collect::<Vec<_>>(),
                )),
            ];
            let batch = RecordBatch::try_new(Arc::clone(&schema), arrays).unwrap();
            all.push(batch.clone());
            batches.push(batch);
        }
        partitions.push(batches);
    }
    (
        Arc::new(MemTable::try_new(Arc::clone(&schema), partitions).unwrap()),
        schema,
        all,
    )
}

fn validate(output: &DataFusionQueryOutput, workload: &str, rows: usize) {
    let batches = &output.execution.retained.batches;
    let retained = batches.iter().map(RecordBatch::num_rows).sum::<usize>();
    if workload == "cpu_aggregate" {
        assert_eq!(retained, 256);
        let per_bucket = (rows / 256) as u64;
        let mut ordinal = 0_u64;
        for batch in batches {
            let bucket = batch
                .column(0)
                .as_any()
                .downcast_ref::<UInt64Array>()
                .unwrap();
            let total = batch
                .column(1)
                .as_any()
                .downcast_ref::<UInt64Array>()
                .unwrap();
            let checksum = batch
                .column(2)
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap();
            for row in 0..batch.num_rows() {
                assert_eq!(bucket.value(row), ordinal);
                assert_eq!(
                    total.value(row),
                    ordinal * per_bucket + 256 * per_bucket * (per_bucket - 1) / 2
                );
                assert_eq!(checksum.value(row), (32 * per_bucket) as i64);
                ordinal += 1;
            }
        }
    } else {
        assert_eq!(retained, 1);
        let total = batches[0]
            .column(0)
            .as_any()
            .downcast_ref::<UInt64Array>()
            .unwrap()
            .value(0);
        let expected = if workload == "hash_join" {
            let matched = (rows / 8) as u64;
            8 * matched * (matched - 1)
        } else {
            rows as u64 * (rows as u64 - 1) / 2
        };
        assert_eq!(total, expected);
    }
    assert_eq!(output.execution.total_rows as usize, retained);
}

#[test]
#[ignore = "real runtime comparison; use scripts/probe-plugin-runtime.py"]
fn runtime_probe_query_executor() {
    let rows = setting("PRISENA_PROBE_ROWS", 262_144, 65_536, 1_048_576);
    let rounds = setting("PRISENA_PROBE_ROUNDS", 5, 3, 11);
    let (memory, schema, batches) = data(rows);
    let scratch = Scratch::new();
    let file = scratch.0.join("scan.parquet");
    let props = WriterProperties::builder()
        .set_max_row_group_row_count(Some(16_384))
        .build();
    let mut writer = ArrowWriter::try_new(
        std::fs::File::create(&file).unwrap(),
        Arc::clone(&schema),
        Some(props),
    )
    .unwrap();
    for batch in batches {
        writer.write(&batch).unwrap();
    }
    writer.close().unwrap();
    let url = ListingTableUrl::try_new(url::Url::from_file_path(&file).unwrap(), None).unwrap();
    let options =
        ListingOptions::new(Arc::new(ParquetFormat::default())).with_file_extension(".parquet");
    let parquet: Arc<dyn TableProvider> = Arc::new(
        ListingTable::try_new(
            ListingTableConfig::new(url)
                .with_listing_options(options)
                .with_schema(schema),
        )
        .unwrap(),
    );
    let queries = [
        (
            "cpu_aggregate",
            "SELECT bucket, SUM(id) AS total, SUM(length(md5(label))) AS checksum FROM data GROUP BY bucket ORDER BY bucket",
            memory.clone(),
        ),
        (
            "hash_join",
            "SELECT SUM(a.id + b.id) AS total FROM data a JOIN (SELECT id FROM data WHERE id % 8 = 0) b ON a.id = b.id",
            memory.clone(),
        ),
        (
            "parquet_scan_warm_os_cache",
            "SELECT SUM(id) AS total FROM data",
            parquet,
        ),
    ];
    let mut results = Vec::new();
    for (workload, sql, provider) in queries {
        let mut measurements = [Vec::new(), Vec::new(), Vec::new()];
        let mut plan_hash = None;
        for round in 0..=rounds {
            for slot in 0..3 {
                // Rotate order so one executor is not always the coldest.
                let mode = (slot + round) % 3;
                let threads = [1, 2, 4][mode];
                let runtime = runtime(threads);
                let started = Instant::now();
                let output = runtime
                    .block_on(execute_query_async(
                        provider.clone(),
                        &[],
                        sql,
                        "run-probe",
                        engine_settings(),
                        retention(),
                    ))
                    .unwrap();
                let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
                validate(&output, workload, rows);
                let planned = &output.execution.plan_evidence.artifacts[2].raw.text;
                if workload == "cpu_aggregate" {
                    assert!(planned.contains("md5"));
                }
                if workload == "hash_join" {
                    assert!(planned.contains("HashJoinExec"));
                }
                let hash = evidence(&output);
                if let Some(expected) = &plan_hash {
                    assert_eq!(
                        &hash, expected,
                        "executor choice changed the planned physical evidence"
                    );
                } else {
                    plan_hash = Some(hash);
                }
                if round > 0 {
                    measurements[mode].push(elapsed_ms);
                }
            }
        }
        for (mode, samples) in measurements.into_iter().enumerate() {
            let threads = [1, 2, 4][mode];
            results.push(serde_json::json!({"workload":workload, "executor_threads":threads,
                "samples_ms":samples, "planned_physical_sha256":plan_hash, "correctness":"independent expected values and same-execution metrics"}));
        }
    }
    let mut cancellation = Vec::new();
    for threads in [1, 2, 4] {
        let mut signal_to_return_ms = Vec::new();
        let mut signal_to_runtime_drop_ms = Vec::new();
        for _ in 0..rounds {
            let runtime = runtime(threads);
            let (send, receive) = tokio::sync::oneshot::channel();
            let signaler = std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(50));
                let sent = Instant::now();
                send.send(sent).unwrap();
            });
            let sent = runtime.block_on(async {
                tokio::select! {
                    biased;
                    sent = receive => sent.unwrap(),
                    outcome = execute_query_async(memory.clone(), &[], "SELECT SUM(a.id * b.id) FROM data a CROSS JOIN data b", "run-cancel-probe",
                        engine_settings(), retention()) => panic!("cancellation workload finished before its signal: {}", outcome.is_ok()),
                }
            });
            signal_to_return_ms.push(sent.elapsed().as_secs_f64() * 1000.0);
            drop(runtime);
            signal_to_runtime_drop_ms.push(sent.elapsed().as_secs_f64() * 1000.0);
            signaler.join().unwrap();
        }
        // `execute_query_async` keeps its prepared owner inside the future, so
        // the biased select drops planning, owner and drain at once. Production
        // races preparation and drain separately and retires the owner after
        // the select; the keys stay as recorded for comparison.
        cancellation.push(serde_json::json!({"executor_threads":threads, "signal_after_ms":50,
            "signal_to_future_drop_ms":signal_to_return_ms, "signal_to_runtime_drop_ms":signal_to_runtime_drop_ms,
            "scope":"whole test-helper Query future (planning, prepared owner and drain) dropped by an external thread signal through a biased select; production races preparation and drain separately"}));
    }
    println!(
        "PRISENA_RUNTIME_PROBE {}",
        serde_json::json!({"kind":"query_executor", "schemaVersion":1,
        "profile":"test debug (unoptimized)", "rows":rows, "partitions":4, "warmup_rounds":1,
        "datafusion_version":datafusion::DATAFUSION_VERSION, "results":results, "cancellation":cancellation,
        "rss":"not measured", "scan_fixture_bytes":std::fs::metadata(file).unwrap().len(),
        "scope":"execute_query_async context/planning/drain/evidence; fresh Tokio runtime creation and frame encoding excluded",
        "sources":"four-partition MemTable for CPU/join; generated Parquet ListingTable for warm-cache scan, not the plugin guarded-reader/Host path"})
    );
}

/// One Query's executor steps, each timed: SQL to a logical plan, logical
/// optimization, physical planning (where a metadata table builds its batch)
/// and execution to the last batch. The steps are `execute_query_async`'s
/// own calls in its order, with its context and read-only SQL options, on a
/// fresh current-thread runtime as a Query Job runs; the Run's plan evidence
/// and row retention are left out.
pub(crate) struct QuerySegments {
    pub sql_to_logical_ms: f64,
    pub logical_optimize_ms: f64,
    pub physical_plan_ms: f64,
    pub execute_ms: f64,
    pub output_rows: u64,
}

pub(crate) fn segment_query(
    provider: Arc<dyn TableProvider>,
    metadata: &[MetadataTable],
    sql: &str,
    snapshot: &QuerySettingsSnapshotV1,
    declared: &[DeclaredQuerySetting],
) -> QuerySegments {
    use datafusion::physical_plan::execute_stream;
    use futures_util::StreamExt;

    let mut settings =
        DataFusionSettings::decode(snapshot, declared).expect("the Run's frozen settings decode");
    // As `execute_query_job` sets it for every Query Job.
    settings.enforce_batch_size_in_joins = true;
    let runtime = current_thread_runtime("probe").unwrap();
    runtime.block_on(async {
        let context = build_context(&settings).unwrap();
        context.register_table("data", provider).unwrap();
        for table in metadata {
            context
                .register_table(table.name, Arc::clone(&table.provider))
                .unwrap();
        }
        let options = SQLOptions::new()
            .with_allow_ddl(false)
            .with_allow_dml(false)
            .with_allow_statements(false);
        let started = Instant::now();
        let dataframe = context.sql_with_options(sql, options).await.unwrap();
        let sql_to_logical_ms = started.elapsed().as_secs_f64() * 1000.0;
        let started = Instant::now();
        dataframe.clone().into_optimized_plan().unwrap();
        let logical_optimize_ms = started.elapsed().as_secs_f64() * 1000.0;
        let started = Instant::now();
        let physical = dataframe.create_physical_plan().await.unwrap();
        let physical_plan_ms = started.elapsed().as_secs_f64() * 1000.0;
        let started = Instant::now();
        let mut stream = execute_stream(physical, context.task_ctx()).unwrap();
        let mut output_rows = 0_u64;
        while let Some(batch) = stream.next().await {
            output_rows += batch.unwrap().num_rows() as u64;
        }
        QuerySegments {
            sql_to_logical_ms,
            logical_optimize_ms,
            physical_plan_ms,
            execute_ms: started.elapsed().as_secs_f64() * 1000.0,
            output_rows,
        }
    })
}
