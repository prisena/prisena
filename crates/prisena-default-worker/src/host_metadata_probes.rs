//! Ignored metadata-table Query measurements (plugin follow-up phase 2): the
//! real Parquet adapter served in-process, Opens and Queries through the
//! Host API, and the metadata tables' scans observed where they happen.
//!
//! The Parquet adapter is wrapped by [`ProbeAdapter`], which forwards every
//! call. Its only addition is at `table_provider`: each metadata table is
//! handed to the executor behind [`CountingTable`], which forwards `scan`
//! (the plugin's batch build) and records when it ran and what it built,
//! and the source guard behind [`TimedGuard`]. The scan count is therefore
//! the executor's actual count, not one inferred from SQL. The files come
//! from `PRISENA_PROBE_FIXTURE_DIR` as `prisena-parquet`'s
//! `runtime_probe_metadata_builds` wrote and listed them; run both through
//! `scripts/probe-plugin-runtime.py --stages metadata`. Records carry
//! fixture and query names, never paths, SQL text or data.

use std::future::Future;
use std::pin::Pin;
use std::sync::Mutex;
use std::sync::mpsc;

use datafusion::arrow::array::{Array, Int64Array, UInt64Array};
use datafusion::arrow::datatypes::SchemaRef;
use datafusion::catalog::{Session, TableProvider};
use datafusion::common::{Constraints, Statistics};
use datafusion::datasource::TableType;
use datafusion::datasource::memory::MemorySourceConfig;
use datafusion::datasource::source::DataSourceExec;
use datafusion::logical_expr::{Expr, TableProviderFilterPushDown};
use datafusion::physical_plan::ExecutionPlan;
use prisena_format_plugin_contract::PlatformIdentity;
use prisena_format_plugin_contract::grpc_wire::OwnerReference;
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterResult, JobExecutionContext, RetainedProjectionRequest,
};
use prisena_plugin_sdk::adapter::{
    DefaultFormatAdapter, GuardFuture, MetadataTable, QueryTable, QueryTableGuard,
    QueryTableRequest,
};
use prisena_plugin_sdk::catalog::AdapterContribution;
use serde_json::{Value, json};

use super::*;

/// The corpus, by name. Each self join, repeated CTE and UNION is bounded:
/// it matches every Page with itself only, never a Cartesian product.
const CORPUS: &[(&str, &str)] = &[
    ("pages_count", "SELECT COUNT(*) AS n FROM pages"),
    ("pages_narrow_limit", "SELECT page FROM pages LIMIT 10"),
    ("pages_star_limit", "SELECT * FROM pages LIMIT 10"),
    (
        "pages_filter",
        "SELECT COUNT(*) AS n, SUM(compressed_bytes) AS bytes FROM pages WHERE row_group = 0 AND column = 1",
    ),
    (
        "pages_group",
        "SELECT row_group, COUNT(*) AS n, SUM(compressed_bytes) AS bytes FROM pages GROUP BY row_group ORDER BY row_group",
    ),
    (
        "pages_self_join",
        "SELECT COUNT(*) AS n FROM pages a JOIN pages b ON a.row_group = b.row_group AND a.column = b.column AND a.page = b.page",
    ),
    (
        "pages_cte_twice",
        "WITH p AS (SELECT row_group, compressed_bytes FROM pages) SELECT (SELECT COUNT(*) FROM p) AS n, (SELECT SUM(compressed_bytes) FROM p) AS bytes",
    ),
    (
        "pages_union_all",
        "SELECT COUNT(*) AS n FROM (SELECT row_group FROM pages UNION ALL SELECT row_group FROM pages) AS doubled",
    ),
    (
        "chunks_strings_top",
        "SELECT path, codec, encodings, min_value, max_value FROM column_chunks ORDER BY row_group, column LIMIT 10",
    ),
    (
        "chunks_distinct_paths",
        "SELECT COUNT(DISTINCT path) AS n FROM column_chunks",
    ),
    (
        "row_groups_all",
        "SELECT * FROM row_groups ORDER BY row_group LIMIT 10",
    ),
    (
        "information_schema",
        "SELECT table_name, column_name, data_type FROM information_schema.columns WHERE table_name IN ('pages', 'column_chunks', 'row_groups')",
    ),
];

/// What one forwarded `scan` built.
struct ScanRecord {
    table: &'static str,
    started: Instant,
    finished: Instant,
    rows: usize,
    array_bytes: usize,
    projected_columns: Option<usize>,
    /// The columns of the batch the scan actually built, which since the
    /// follow-up's phase 3 are the projected ones, not the schema's.
    built_columns: usize,
    table_columns: usize,
}

/// A Query's `data` table and its metadata tables by name.
type QueryTables = (
    Arc<dyn TableProvider>,
    Vec<(&'static str, Arc<dyn TableProvider>)>,
);

#[derive(Default)]
struct ProbeState {
    bindings_ms: Vec<f64>,
    scans: Vec<ScanRecord>,
    validations_ms: Vec<f64>,
    /// The latest Query's tables, for the segment harness.
    stash: Option<QueryTables>,
}

#[derive(Default)]
struct ProbeLog {
    state: Mutex<ProbeState>,
    /// Signalled with the instant the next scan starts.
    on_scan: Mutex<Option<mpsc::Sender<Instant>>>,
}

impl ProbeLog {
    fn take(&self) -> ProbeState {
        let mut state = self.state.lock().unwrap();
        let stash = state.stash.take();
        let taken = std::mem::take(&mut *state);
        state.stash = stash;
        taken
    }
}

#[derive(Debug)]
struct CountingTable {
    name: &'static str,
    inner: Arc<dyn TableProvider>,
    log: Arc<ProbeLog>,
}

impl std::fmt::Debug for ProbeLog {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("ProbeLog")
    }
}

/// The rows, Arrow memory and columns of what a metadata table's scan
/// built: its one batch, read in slices that share its buffers, so the first
/// slice's memory is the whole batch's.
fn built(plan: &Arc<dyn ExecutionPlan>) -> (usize, usize, usize) {
    let Some(source) = plan
        .downcast_ref::<DataSourceExec>()
        .and_then(|exec| exec.data_source().downcast_ref::<MemorySourceConfig>())
    else {
        return (0, 0, 0);
    };
    let slices = source.partitions().iter().flatten().collect::<Vec<_>>();
    let rows = slices.iter().map(|slice| slice.num_rows()).sum();
    let bytes = slices
        .first()
        .map_or(0, |slice| slice.get_array_memory_size());
    let columns = slices.first().map_or(0, |slice| slice.num_columns());
    (rows, bytes, columns)
}

impl TableProvider for CountingTable {
    fn schema(&self) -> SchemaRef {
        self.inner.schema()
    }

    fn constraints(&self) -> Option<&Constraints> {
        self.inner.constraints()
    }

    fn table_type(&self) -> TableType {
        self.inner.table_type()
    }

    fn supports_filters_pushdown(
        &self,
        filters: &[&Expr],
    ) -> datafusion::error::Result<Vec<TableProviderFilterPushDown>> {
        self.inner.supports_filters_pushdown(filters)
    }

    fn statistics(&self) -> Option<Statistics> {
        self.inner.statistics()
    }

    // `async_trait`'s form of `async fn scan`, written out.
    fn scan<'life0, 'life1, 'life2, 'life3, 'async_trait>(
        &'life0 self,
        state: &'life1 dyn Session,
        projection: Option<&'life2 Vec<usize>>,
        filters: &'life3 [Expr],
        limit: Option<usize>,
    ) -> Pin<
        Box<
            dyn Future<Output = datafusion::error::Result<Arc<dyn ExecutionPlan>>>
                + Send
                + 'async_trait,
        >,
    >
    where
        'life0: 'async_trait,
        'life1: 'async_trait,
        'life2: 'async_trait,
        'life3: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move {
            let started = Instant::now();
            if let Some(signal) = self.log.on_scan.lock().unwrap().take() {
                let _ = signal.send(started);
            }
            let plan = self.inner.scan(state, projection, filters, limit).await;
            let finished = Instant::now();
            let (rows, array_bytes, built_columns) = plan.as_ref().map(built).unwrap_or_default();
            self.log.state.lock().unwrap().scans.push(ScanRecord {
                table: self.name,
                started,
                finished,
                rows,
                array_bytes,
                projected_columns: projection.map(Vec::len),
                built_columns,
                table_columns: self.inner.schema().fields().len(),
            });
            plan
        })
    }
}

/// The plugin's source guard, its final validation timed.
struct TimedGuard {
    inner: Arc<dyn QueryTableGuard>,
    log: Arc<ProbeLog>,
}

impl QueryTableGuard for TimedGuard {
    fn retained_value_owner(&self) -> Option<prisena_plugin_sdk::adapter::RetainedValueOwner> {
        self.inner.retained_value_owner()
    }
    fn request_stop(&self) {
        self.inner.request_stop();
    }

    fn validate_after_execution(&self) -> GuardFuture<'_> {
        Box::pin(async move {
            let started = Instant::now();
            let outcome = self.inner.validate_after_execution().await;
            self.log
                .state
                .lock()
                .unwrap()
                .validations_ms
                .push(started.elapsed().as_secs_f64() * 1000.0);
            outcome
        })
    }

    fn explain_failure(&self, code: &str, subject: &str) -> AdapterFailure {
        self.inner.explain_failure(code, subject)
    }
}

/// The plugin's adapter, every call forwarded; Query tables observed.
struct ProbeAdapter {
    inner: Arc<dyn DefaultFormatAdapter>,
    log: Arc<ProbeLog>,
}

impl DefaultFormatAdapter for ProbeAdapter {
    fn contribution(&self, platform: &PlatformIdentity) -> AdapterContribution {
        self.inner.contribution(platform)
    }

    fn execute(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        self.inner.execute(job, context)
    }

    fn table_provider(
        &self,
        session_id: &str,
        request: QueryTableRequest<'_>,
    ) -> Result<QueryTable, AdapterFailure> {
        let started = Instant::now();
        let mut table = self.inner.table_provider(session_id, request)?;
        let binding_ms = started.elapsed().as_secs_f64() * 1000.0;
        table.metadata = table
            .metadata
            .into_iter()
            .map(|table| MetadataTable {
                name: table.name,
                provider: Arc::new(CountingTable {
                    name: table.name,
                    inner: table.provider,
                    log: Arc::clone(&self.log),
                }),
            })
            .collect();
        table.guard = Arc::new(TimedGuard {
            inner: table.guard,
            log: Arc::clone(&self.log),
        });
        let mut state = self.log.state.lock().unwrap();
        state.bindings_ms.push(binding_ms);
        state.stash = Some((
            Arc::clone(&table.provider),
            table
                .metadata
                .iter()
                .map(|table| (table.name, Arc::clone(&table.provider)))
                .collect(),
        ));
        Ok(table)
    }

    fn project_retained(
        &self,
        request: RetainedProjectionRequest,
    ) -> Result<AdapterResult, AdapterFailure> {
        self.inner.project_retained(request)
    }

    fn release_session(&self, session_id: &str) {
        self.inner.release_session(session_id);
    }

    fn release_owner(&self, owner: &OwnerReference) {
        self.inner.release_owner(owner);
    }

    fn revoke_connection_revision(&self, connection_revision: &str) -> Result<(), AdapterFailure> {
        self.inner.revoke_connection_revision(connection_revision)
    }
}

pub(super) fn milliseconds(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}

pub(super) fn setting(name: &str, default: usize, maximum: usize) -> usize {
    let value = std::env::var(name)
        .ok()
        .map(|value| value.parse::<usize>().unwrap())
        .unwrap_or(default);
    assert!(value > 0 && value <= maximum);
    value
}

/// The value of the Open document's key-value row `label`, as a number.
fn account_value(document: &Value, label: &str) -> Option<u64> {
    match document {
        Value::Object(map) => {
            if map.get("label").and_then(Value::as_str) == Some(label) {
                return number_in(map.get("value")?);
            }
            map.values().find_map(|value| account_value(value, label))
        }
        Value::Array(items) => items.iter().find_map(|item| account_value(item, label)),
        _ => None,
    }
}

fn number_in(value: &Value) -> Option<u64> {
    match value {
        // A document count is a JSON number that may be written as a float.
        Value::Number(number) => number
            .as_u64()
            .or_else(|| number.as_f64().map(|value| value as u64)),
        Value::String(text) => text.replace(',', "").parse().ok(),
        Value::Object(map) => map.values().find_map(number_in),
        Value::Array(items) => items.iter().find_map(number_in),
        _ => None,
    }
}

/// The first column's first value of an integer result.
fn first_integer(batches: &[RecordBatch]) -> Option<u64> {
    let column = batches.first()?.column(0);
    if let Some(values) = column.as_any().downcast_ref::<Int64Array>() {
        return (!values.is_empty()).then(|| values.value(0) as u64);
    }
    let values = column.as_any().downcast_ref::<UInt64Array>()?;
    (!values.is_empty()).then(|| values.value(0))
}

/// Peak resident memory of this test process so far: side evidence only.
fn max_rss_bytes() -> u64 {
    let mut usage = std::mem::MaybeUninit::<libc::rusage>::zeroed();
    // SAFETY: `getrusage` fills the zeroed struct for this process.
    let usage = unsafe {
        libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr());
        usage.assume_init()
    };
    // macOS states ru_maxrss in bytes.
    usage.ru_maxrss as u64
}

/// Wait for `job` to finish, reading every millisecond.
fn wait_finished(hosted: &HostedPlugin, job: &str) -> (JobSnapshot, Instant) {
    let deadline = Instant::now() + Duration::from_secs(600);
    loop {
        let snapshot = hosted.workbench.poll_job(job).unwrap().unwrap();
        if matches!(
            state(&snapshot),
            JobState::Succeeded | JobState::Failed | JobState::Canceled
        ) {
            return (snapshot, Instant::now());
        }
        assert!(Instant::now() < deadline, "Job {job} did not finish");
        std::thread::sleep(Duration::from_millis(1));
    }
}

pub(super) struct Fixture {
    pub(super) name: String,
    pub(super) path: PathBuf,
    pub(super) pages: u64,
}

/// The fixtures the build probe retained and marked for Queries, checked
/// against its manifest, after the tracked canonical one.
pub(super) fn fixtures() -> Vec<Fixture> {
    let directory = PathBuf::from(
        std::env::var_os("PRISENA_PROBE_FIXTURE_DIR")
            .expect("PRISENA_PROBE_FIXTURE_DIR names the build probe's fixtures"),
    );
    let manifest: Value =
        serde_json::from_slice(&std::fs::read(directory.join("manifest.json")).unwrap()).unwrap();
    let mut fixtures = vec![Fixture {
        name: "canonical".into(),
        path: demo_fixture(),
        pages: 0,
    }];
    for entry in manifest["fixtures"].as_array().unwrap() {
        if entry["queried"] != true {
            continue;
        }
        let file = entry["file"].as_str().unwrap();
        let path = directory.join(file);
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(bytes.len() as u64, entry["file_bytes"].as_u64().unwrap());
        assert_eq!(
            format!("{:016x}", prisena_model::fnv1a(&bytes)),
            entry["fnv1a64"].as_str().unwrap(),
            "{file} is not the file the build probe measured"
        );
        fixtures.push(Fixture {
            name: entry["fixture"].as_str().unwrap().into(),
            path,
            pages: entry["capture"]["pages"].as_u64().unwrap(),
        });
    }
    fixtures
}

/// The scans of one Query, relative to its start.
fn scans_json(scans: &[ScanRecord], origin: Instant) -> Vec<Value> {
    scans
        .iter()
        .map(|scan| {
            json!({
                "table": scan.table,
                "start_ms": milliseconds(scan.started.saturating_duration_since(origin)),
                "scan_ms": milliseconds(scan.finished - scan.started),
                "rows": scan.rows,
                "array_bytes": scan.array_bytes,
                "projected_columns": scan.projected_columns,
                "built_columns": scan.built_columns,
                "table_columns": scan.table_columns,
            })
        })
        .collect()
}

/// The planned physical operators of a Run's evidence, from its Run
/// Evidence segment's plan phases.
fn planned_operators(segment: &[u8]) -> Vec<Value> {
    super::segment_records(segment)
        .into_iter()
        .filter(|record| record["record"] == "planPhase")
        .map(|record| record["artifact"].clone())
        .filter(|artifact| artifact["phase"]["nativeId"] == "physical.planned")
        .flat_map(|artifact| {
            artifact["projections"]
                .as_array()
                .cloned()
                .unwrap_or_default()
        })
        .flat_map(|projection| projection["nodes"].as_array().cloned().unwrap_or_default())
        .map(|node| node["nativeKind"].clone())
        .collect()
}

#[test]
#[ignore = "metadata-table Query measurements; use scripts/probe-plugin-runtime.py"]
fn runtime_probe_metadata_queries() {
    let rounds = setting("PRISENA_PROBE_ROUNDS", 5, 11);
    let compiled = crate::plugin_factories::COMPILED
        .iter()
        .find(|plugin| plugin.manifest.id == "parquet")
        .unwrap();
    let declared = compiled.manifest.query_settings;
    let mut records = Vec::new();
    let mut settings_facts = Value::Null;
    for fixture in fixtures() {
        let log = Arc::new(ProbeLog::default());
        let hosted = HostedPlugin::start_with_adapter("parquet", |inner| {
            Arc::new(ProbeAdapter {
                inner,
                log: Arc::clone(&log),
            })
        });
        let started = Instant::now();
        let opened = hosted.open_file("parquet.open.v1", &fixture.path, b"{}");
        let open_ms = milliseconds(started.elapsed());
        let (session, document) = match opened {
            Ok(opened) => opened,
            Err(snapshot) => {
                records.push(json!({"fixture": fixture.name, "open_ms": open_ms,
                    "opened": false, "failure": failure_code(&snapshot)}));
                continue;
            }
        };
        let document: Value = serde_json::from_slice(&document).unwrap();
        let account = json!({
            "row_groups": account_value(&document, "Row Groups retained"),
            "column_chunks": account_value(&document, "Column Chunks retained"),
            "pages": account_value(&document, "Physical Pages retained"),
            "retained_bytes": account_value(&document, "Retained account"),
        });
        let pages = account["pages"].as_u64().unwrap_or(fixture.pages);
        let mut queries = Vec::new();
        let mut segments = Vec::new();
        for (name, sql) in CORPUS {
            for round in 0..rounds {
                log.take();
                let submitted = Instant::now();
                let job = hosted.submit_query(&session, sql);
                let (snapshot, finished) = wait_finished(&hosted, &job);
                assert_eq!(
                    state(&snapshot),
                    JobState::Succeeded,
                    "{name}: {snapshot:?}"
                );
                let result = hosted.workbench.fetch_result(&job).unwrap().unwrap();
                let run = result.query_run.clone().unwrap();
                if settings_facts.is_null() {
                    settings_facts = serde_json::to_value(&run.settings).unwrap();
                }
                let (header, _, batches) = decode_frame(&result.private_result);
                let (_, segment) = super::run_evidence_segment(&hosted, &job);
                hosted
                    .workbench
                    .accept_decoded_result(&job, snapshot.result.clone().unwrap())
                    .unwrap();
                let first = first_integer(&batches);
                match *name {
                    "pages_count" | "pages_self_join" | "pages_cte_twice" if fixture.pages > 0 => {
                        assert_eq!(first, Some(pages), "{name}")
                    }
                    "pages_union_all" if fixture.pages > 0 => {
                        assert_eq!(first, Some(2 * pages), "{name}")
                    }
                    "information_schema" => {
                        assert_eq!(header["coverage"]["totalRows"], 42, "{name}")
                    }
                    _ => {}
                }
                let probe = log.take();
                let timing = snapshot.worker_timing.unwrap_or_default();
                queries.push(json!({
                    "query": name,
                    "round": round,
                    "job_ms": milliseconds(finished - submitted),
                    "worker_execution_ms": timing.execution_micros.map(|micros| micros as f64 / 1000.0),
                    "worker_finalization_ms": timing.finalization_micros.map(|micros| micros as f64 / 1000.0),
                    "result_bytes": result.private_result.len(),
                    "binding_ms": probe.bindings_ms,
                    "guard_validation_ms": probe.validations_ms,
                    "build_count": probe.scans.len(),
                    "builds": scans_json(&probe.scans, submitted),
                    "tables_read": header["tables"],
                    "total_rows": header["coverage"]["totalRows"],
                    "planned_operators": planned_operators(&segment),
                }));
            }
            // The same statement through the executor's steps one at a time.
            for round in 0..rounds {
                let (provider, tables) = log.state.lock().unwrap().stash.clone().unwrap();
                let metadata = tables
                    .into_iter()
                    .map(|(name, provider)| MetadataTable { name, provider })
                    .collect::<Vec<_>>();
                log.take();
                let timed = crate::query_engine::runtime_probes::segment_query(
                    provider,
                    &metadata,
                    sql,
                    &serde_json::from_value(settings_facts.clone()).unwrap(),
                    declared,
                );
                let probe = log.take();
                segments.push(json!({
                    "query": name,
                    "round": round,
                    "sql_to_logical_ms": timed.sql_to_logical_ms,
                    "logical_optimize_ms": timed.logical_optimize_ms,
                    "physical_plan_ms": timed.physical_plan_ms,
                    "builds_ms": probe.scans.iter().fold(0.0, |total, scan| total + milliseconds(scan.finished - scan.started)),
                    "build_count": probe.scans.len(),
                    "execute_ms": timed.execute_ms,
                    "output_rows": timed.output_rows,
                }));
            }
        }
        // A cancel that arrives while the first of a self join's two builds
        // runs; only the largest Page fixture builds for long enough.
        let mut cancellations = Vec::new();
        if fixture.name == "pages_at_cap" {
            let sql = CORPUS
                .iter()
                .find(|(name, _)| *name == "pages_self_join")
                .unwrap()
                .1;
            for round in 0..rounds {
                log.take();
                let (signal, scan_started) = mpsc::channel();
                *log.on_scan.lock().unwrap() = Some(signal);
                let submitted = Instant::now();
                let job = hosted.submit_query(&session, sql);
                let first_scan = scan_started.recv_timeout(Duration::from_secs(120)).unwrap();
                let cancel_sent = Instant::now();
                let disposition = hosted.workbench.cancel_job(&job).unwrap();
                let cancel_acknowledged = Instant::now();
                let (snapshot, finished) = wait_finished(&hosted, &job);
                if state(&snapshot) == JobState::Succeeded {
                    hosted
                        .workbench
                        .accept_decoded_result(&job, snapshot.result.clone().unwrap())
                        .unwrap();
                }
                let probe = log.take();
                let last_build_end = probe.scans.iter().map(|scan| scan.finished).max();
                cancellations.push(json!({
                    "round": round,
                    "terminal_state": format!("{:?}", state(&snapshot)),
                    "cancel_disposition": format!("{disposition:?}"),
                    "submit_to_first_build_ms": milliseconds(first_scan - submitted),
                    "first_build_to_cancel_sent_ms": milliseconds(cancel_sent - first_scan),
                    "cancel_acknowledged_ms": milliseconds(cancel_acknowledged - cancel_sent),
                    "cancel_sent_to_terminal_ms": milliseconds(finished - cancel_sent),
                    "last_build_end_to_terminal_ms": last_build_end.map(|end| milliseconds(finished.saturating_duration_since(end))),
                    "builds": scans_json(&probe.scans, submitted),
                }));
            }
        }
        records.push(json!({
            "fixture": fixture.name,
            "opened": true,
            "open_ms": open_ms,
            "open_account": account,
            "queries": queries,
            "segments": segments,
            "cancel_during_build": cancellations,
            "process_max_rss_bytes": max_rss_bytes(),
        }));
    }
    println!(
        "PRISENA_RUNTIME_PROBE {}",
        json!({
            "schemaVersion": 1,
            "kind": "metadata_queries",
            "rounds": rounds,
            "corpus": CORPUS.iter().map(|(name, _)| *name).collect::<Vec<_>>(),
            "query_settings": settings_facts,
            "records": records,
            "scope": "Host API + in-process Worker gRPC + the shipped Parquet adapter; job_ms is Host submit to a terminal read polled every 1 ms",
            "segments_scope": "execute_query_async's steps one at a time on a current-thread runtime, without plan evidence or row retention",
            "rss": "process peak (getrusage) after each fixture, side evidence only",
        })
    );
}

#[test]
fn timed_source_guard_forwards_all_outcome_stop() {
    struct StopGuard(std::sync::atomic::AtomicUsize);
    impl QueryTableGuard for StopGuard {
        fn request_stop(&self) {
            self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
        fn validate_after_execution(&self) -> GuardFuture<'_> {
            Box::pin(async { Ok(()) })
        }
        fn explain_failure(&self, code: &str, subject: &str) -> AdapterFailure {
            AdapterFailure::new(code, subject)
        }
    }
    let inner = Arc::new(StopGuard(std::sync::atomic::AtomicUsize::new(0)));
    let guard = TimedGuard {
        inner: inner.clone(),
        log: Arc::new(ProbeLog::default()),
    };
    guard.request_stop();
    assert_eq!(inner.0.load(std::sync::atomic::Ordering::SeqCst), 1);
}
