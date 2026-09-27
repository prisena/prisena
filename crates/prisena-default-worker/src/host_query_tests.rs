//! End-to-end Open, Query, Preview and document reads through the Host API.
//!
//! Each test assembles a real compiled plugin exactly as `--plugin <id>`
//! does, serves it with the common gRPC Worker runtime over two connected
//! Unix streams, connects the Host's `WorkerConnection`, registers it in the
//! Host registry and drives it through a `prisena-core` Workbench: accept a
//! local source, Open a fixture (`test-data/prisena-demo.parquet`,
//! `test-data/csv-standard-v1.csv`), claim the Session, then submit Queries,
//! Previews and retained projections and decode their results. Only process
//! spawning and the startup Hello are skipped; they have their own tests in
//! the Host and Worker crates.
//!
//! Which plugins a test build compiles varies by selection, so harness
//! helpers a selection does not exercise stay unused there.
#![allow(dead_code)]

use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use datafusion::arrow::record_batch::RecordBatch;
use prisena_core::{
    FormatJobTarget, FormatWorkerRegistry, LocalSourceSelection, PrivateFormatPayload,
    ProcessWorkbenchRuntime, Workbench,
};
use prisena_format_plugin_contract::grpc_wire::{JobState, SubmissionSnapshot};
use prisena_format_plugin_contract::{
    WorkerJobSettingsV1, WorkerOpenReadPolicyV1, managed_operation_protocol_policy_v1,
};
use prisena_format_plugin_host::{FrozenHostJobPolicy, WorkerConnection, WorkerConnectionConfig};
use prisena_format_worker_runtime::{
    GrpcRuntimeError, GrpcWorkerRuntime, GrpcWorkerRuntimeConfig, JobRuntimePolicy,
};

use crate::tabular_frame::{QUERY_RUN_RESULT_SCHEMA, decode_frame};
use crate::{compiled_plugins, native_platform};

/// One compiled plugin served in-process and registered with a Host.
struct HostedPlugin {
    workbench: Workbench,
    /// The Functions the plugin's catalog declares.
    functions: Vec<String>,
    connection: Arc<WorkerConnection>,
    runtime: Option<JoinHandle<Result<(), GrpcRuntimeError>>>,
    _process: Arc<ProcessWorkbenchRuntime>,
}

impl HostedPlugin {
    fn start(plugin_id: &str) -> Self {
        let platform = native_platform();
        let plugin = compiled_plugins()
            .into_iter()
            .find(|plugin| plugin.id() == plugin_id)
            .unwrap_or_else(|| panic!("{plugin_id} is compiled into this test build"));
        let assembly = plugin.assemble(&platform).unwrap();
        let catalog = assembly.catalog().operation_catalog().clone();
        let functions = catalog
            .operations
            .iter()
            .map(|operation| operation.function_id.clone())
            .collect::<Vec<_>>();
        let worker_group_id = plugin.provider_id();
        let launch_nonce = "e".repeat(64);
        let process_epoch = format!("epoch-e2e-{plugin_id}");
        let (host_control, worker_control) = UnixStream::pair().unwrap();
        let (host_bulk, worker_bulk) = UnixStream::pair().unwrap();
        let runtime = GrpcWorkerRuntime::with_adapter(
            worker_control,
            worker_bulk,
            GrpcWorkerRuntimeConfig {
                operation_contract: catalog.operation_contract.clone(),
                operation_catalog: catalog.clone(),
                worker_group_id: worker_group_id.clone(),
                launch_nonce: launch_nonce.clone(),
                process_epoch: process_epoch.clone(),
                connection_epoch: 1,
            },
            JobRuntimePolicy::default(),
            assembly.runtime_adapter(),
        )
        .unwrap();
        let runtime = std::thread::spawn(move || runtime.run());
        let connection = Arc::new(
            WorkerConnection::connect(
                host_control,
                host_bulk,
                WorkerConnectionConfig {
                    operation_contract: catalog.operation_contract.clone(),
                    selected_function_ids: catalog
                        .operations
                        .iter()
                        .map(|operation| operation.function_id.clone())
                        .collect(),
                    operation_catalog: catalog,
                    launch_nonce,
                    process_epoch: process_epoch.clone(),
                    connection_epoch: 1,
                    policy: managed_operation_protocol_policy_v1(),
                },
            )
            .unwrap(),
        );
        let registry = Arc::new(FormatWorkerRegistry::default());
        registry
            .register_connection(
                worker_group_id,
                format!("entry-e2e-{plugin_id}"),
                process_epoch,
                Arc::clone(&connection),
            )
            .unwrap();
        let process = Arc::new(ProcessWorkbenchRuntime::new(registry));
        let workbench = process.create_workbench("window-e2e").unwrap();
        Self {
            workbench,
            functions,
            connection,
            runtime: Some(runtime),
            _process: process,
        }
    }

    #[cfg(feature = "plugin-csv")]
    fn describes_function(&self, function_id: &str) -> bool {
        self.functions
            .iter()
            .any(|function| function == function_id)
    }

    fn policy() -> FrozenHostJobPolicy {
        FrozenHostJobPolicy::new(
            0,
            WorkerJobSettingsV1::default(),
            WorkerOpenReadPolicyV1::default(),
        )
        .unwrap()
    }

    /// Open the demo fixture and claim its Session; returns the Session Handle.
    fn open_demo(&self) -> String {
        self.open_file("parquet.open.v1", &demo_fixture(), b"{}")
            .unwrap_or_else(|snapshot| panic!("the demo Open failed: {snapshot:?}"))
            .0
    }

    /// Open one local file with a plugin's Open operation and claim its
    /// Session; returns the Session Handle and the Open's private result, or
    /// the terminal snapshot of a failed Open.
    fn open_file(
        &self,
        open_operation: &str,
        path: &std::path::Path,
        payload: &[u8],
    ) -> Result<(String, Vec<u8>), Box<SubmissionSnapshot>> {
        self.workbench
            .accept_local_source(
                open_operation,
                "open-e2e",
                LocalSourceSelection::StandaloneFile(path),
            )
            .unwrap();
        let job_id = self
            .workbench
            .submit_job(
                open_operation,
                &FormatJobTarget::Opening {
                    open_request_id: "open-e2e".into(),
                },
                PrivateFormatPayload::new(payload.to_vec()).unwrap(),
                Self::policy(),
            )
            .unwrap()
            .job_id
            .unwrap();
        let snapshot = self.wait_terminal(&job_id);
        if state(&snapshot) != JobState::Succeeded {
            return Err(Box::new(snapshot));
        }
        let result = self.workbench.fetch_result(&job_id).unwrap().unwrap();
        let session = self
            .workbench
            .accept_decoded_result(&job_id, snapshot.result.unwrap())
            .unwrap()
            .attachment
            .expect("the Open attaches its Session")
            .session_handle;
        Ok((session, result.private_result))
    }

    fn submit_query(&self, session_handle: &str, sql: &str) -> String {
        self.submit_function_query("parquet.query", session_handle, sql)
    }

    fn submit_function_query(&self, function_id: &str, session_handle: &str, sql: &str) -> String {
        self.workbench
            .submit_session_query(
                function_id,
                session_handle,
                PrivateFormatPayload::new(
                    serde_json::to_vec(&serde_json::json!({ "sql": sql })).unwrap(),
                )
                .unwrap(),
                Self::policy(),
            )
            .unwrap()
            .job_id
            .unwrap()
    }

    /// Run one Query to success and return its validated frame.
    fn query(&self, session_handle: &str, sql: &str) -> Vec<u8> {
        self.function_query("parquet.query", session_handle, sql)
    }

    fn function_query(&self, function_id: &str, session_handle: &str, sql: &str) -> Vec<u8> {
        let job_id = self.submit_function_query(function_id, session_handle, sql);
        let snapshot = self.wait_terminal(&job_id);
        assert_eq!(state(&snapshot), JobState::Succeeded, "{snapshot:?}");
        let result = self.workbench.fetch_result(&job_id).unwrap().unwrap();
        let envelope = result
            .query_run
            .clone()
            .expect("a Query publishes its Run envelope");
        assert_eq!(
            envelope.result_coverage.result_payload_bytes,
            result.private_result.len() as u64
        );
        // Receipt re-validates the Run envelope against the Host's Job record.
        self.workbench
            .accept_decoded_result(&job_id, snapshot.result.unwrap())
            .unwrap();
        result.private_result
    }

    fn preview(&self, session_handle: &str, request: serde_json::Value) -> Vec<u8> {
        self.live_read("parquet.preview.v1", session_handle, request)
            .unwrap_or_else(|snapshot| panic!("the Preview failed: {snapshot:?}"))
    }

    /// Run one Session-bound live read; its private result, or the terminal
    /// snapshot of a failed read.
    fn live_read(
        &self,
        operation: &str,
        session_handle: &str,
        request: serde_json::Value,
    ) -> Result<Vec<u8>, Box<SubmissionSnapshot>> {
        let job_id = self
            .workbench
            .submit_job(
                operation,
                &FormatJobTarget::Session {
                    session_handle: session_handle.into(),
                },
                PrivateFormatPayload::new(serde_json::to_vec(&request).unwrap()).unwrap(),
                Self::policy(),
            )
            .unwrap()
            .job_id
            .unwrap();
        let snapshot = self.wait_terminal(&job_id);
        if state(&snapshot) != JobState::Succeeded {
            return Err(Box::new(snapshot));
        }
        let result = self.workbench.fetch_result(&job_id).unwrap().unwrap();
        self.workbench
            .accept_decoded_result(&job_id, snapshot.result.unwrap())
            .unwrap();
        Ok(result.private_result)
    }

    /// One retained projection's private JSON.
    fn project(&self, operation: &str, session_handle: &str, request: &[u8]) -> serde_json::Value {
        let payload = self
            .workbench
            .project_retained(
                operation,
                session_handle,
                PrivateFormatPayload::new(request.to_vec()).unwrap(),
            )
            .unwrap();
        serde_json::from_slice(payload.as_bytes()).unwrap()
    }

    fn wait_terminal(&self, job_id: &str) -> SubmissionSnapshot {
        self.wait_for(job_id, |snapshot| {
            matches!(
                state(snapshot),
                JobState::Succeeded | JobState::Failed | JobState::Canceled
            )
        })
    }

    fn wait_for(
        &self,
        job_id: &str,
        reached: impl Fn(&SubmissionSnapshot) -> bool,
    ) -> SubmissionSnapshot {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            let snapshot = self.workbench.poll_job(job_id).unwrap().unwrap();
            if reached(&snapshot) {
                return snapshot;
            }
            assert!(Instant::now() < deadline, "Job {job_id} did not progress");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

impl Drop for HostedPlugin {
    fn drop(&mut self) {
        self.workbench.fence();
        let _ = self.workbench.shutdown();
        let _ = self.connection.shutdown();
        if let Some(runtime) = self.runtime.take() {
            let _ = runtime.join();
        }
    }
}

fn demo_fixture() -> PathBuf {
    fixture("prisena-demo.parquet")
}

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../test-data")
        .join(name)
        .canonicalize()
        .unwrap()
}

fn failure_code(snapshot: &SubmissionSnapshot) -> Option<String> {
    snapshot
        .failure
        .as_ref()
        .and_then(|failure| failure.code.clone())
}

fn state(snapshot: &SubmissionSnapshot) -> JobState {
    JobState::try_from(snapshot.state).unwrap_or(JobState::Unspecified)
}

fn rows(batches: &[RecordBatch]) -> usize {
    batches.iter().map(RecordBatch::num_rows).sum()
}

/// Open, `SELECT * FROM data LIMIT 5`, decode the frame, assert 5 Arrow rows.
fn select_five_rows(plugin_id: &str) {
    let hosted = HostedPlugin::start(plugin_id);
    let session = hosted.open_demo();
    let frame = hosted.query(&session, "SELECT * FROM data LIMIT 5");
    let (header, schema, batches) = decode_frame(&frame);
    assert_eq!(header["schemaVersion"], QUERY_RUN_RESULT_SCHEMA);
    assert_eq!(header["sql"], "SELECT * FROM data LIMIT 5");
    assert_eq!(header["engineVersion"], datafusion::DATAFUSION_VERSION);
    assert_eq!(rows(&batches), 5);
    assert_eq!(header["coverage"]["totalRows"], 5);
    assert_eq!(header["coverage"]["retainedRows"], 5);
    assert_eq!(header["coverage"]["byteLimited"], false);
    assert_eq!(
        header["columns"].as_array().unwrap().len(),
        schema.fields().len()
    );
    assert!(
        schema
            .fields()
            .iter()
            .any(|field| field.name() == "trip_id")
    );
    assert_eq!(
        header["planEvidence"]["artifacts"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
    assert!(
        !header["observedEngineOptions"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[cfg(feature = "plugin-parquet")]
#[test]
fn parquet_query_runs_through_the_host_api_and_returns_arrow_rows() {
    select_five_rows("parquet");
}

#[cfg(feature = "plugin-parquet")]
#[test]
fn parquet_query_totals_cover_the_whole_execution_and_refuse_writes() {
    use datafusion::arrow::array::Array;
    let hosted = HostedPlugin::start("parquet");
    let session = hosted.open_demo();
    let frame = hosted.query(
        &session,
        "SELECT pickup_location.borough AS borough, count(*) AS trips FROM data GROUP BY 1 ORDER BY 1",
    );
    let (header, _, batches) = decode_frame(&frame);
    let retained = rows(&batches) as u64;
    assert!(retained > 0);
    assert_eq!(header["coverage"]["retainedRows"], retained);
    let trips = batches[0]
        .column(1)
        .as_any()
        .downcast_ref::<datafusion::arrow::array::Int64Array>()
        .unwrap();
    assert!(trips.value(0) > 0);

    let refused = hosted.submit_query(&session, "CREATE TABLE forbidden AS SELECT 1");
    let snapshot = hosted.wait_terminal(&refused);
    assert_eq!(state(&snapshot), JobState::Failed);
    assert_eq!(
        snapshot.failure.and_then(|failure| failure.code).as_deref(),
        Some("queryPlanningFailed")
    );
}

#[cfg(feature = "plugin-parquet")]
#[test]
fn parquet_preview_returns_framed_arrow_rows_with_positions() {
    let hosted = HostedPlugin::start("parquet");
    let session = hosted.open_demo();
    let frame = hosted.preview(
        &session,
        serde_json::json!({ "scope": { "kind": "file" }, "offset": 495, "limit": 10 }),
    );
    let (header, schema, batches) = decode_frame(&frame);
    assert_eq!(
        header["schemaVersion"],
        crate::tabular_frame::PREVIEW_ROWS_SCHEMA
    );
    assert_eq!(header["kind"], "rows");
    assert_eq!(header["scope"], serde_json::json!({ "kind": "file" }));
    assert_eq!(header["offset"], 495);
    assert_eq!(header["total"], 6_000);
    assert_eq!(header["retainedRows"], 10);
    assert_eq!(rows(&batches), 10);
    assert_eq!(
        header["positions"]["rowGroupOrdinals"],
        serde_json::json!([0, 0, 0, 0, 0, 1, 1, 1, 1, 1])
    );
    assert_eq!(
        header["columns"].as_array().unwrap().len(),
        schema.fields().len()
    );

    let dictionary_page = hosted.preview(
        &session,
        serde_json::json!({
            "scope": { "kind": "page", "rowGroup": 0, "column": 0, "page": 0 },
            "offset": 0,
            "limit": 5,
        }),
    );
    let (header, schema, batches) = decode_frame(&dictionary_page);
    if header["kind"] == "unavailable" {
        assert!(header["code"].as_str().is_some());
        assert!(schema.fields().is_empty());
        assert!(batches.is_empty());
    } else {
        assert_eq!(header["semantics"], "pageRows");
    }
}

#[cfg(feature = "plugin-parquet-verifier")]
#[test]
fn verifier_queries_run_through_the_shared_query_service() {
    select_five_rows("parquet-verifier");
}

#[cfg(feature = "plugin-parquet-auditor")]
#[test]
fn auditor_queries_and_previews_run_through_the_shared_paths() {
    select_five_rows("parquet-auditor");
    let hosted = HostedPlugin::start("parquet-auditor");
    let session = hosted.open_demo();
    let frame = hosted.preview(
        &session,
        serde_json::json!({ "scope": { "kind": "rowGroup", "rowGroup": 1 }, "offset": 0, "limit": 3 }),
    );
    let (header, _, batches) = decode_frame(&frame);
    assert_eq!(
        header["schemaVersion"],
        crate::tabular_frame::PREVIEW_ROWS_SCHEMA
    );
    assert_eq!(rows(&batches), 3);
    assert_eq!(
        header["positions"]["rowGroupOrdinals"],
        serde_json::json!([1, 1, 1])
    );
}

#[cfg(all(feature = "plugin-parquet", feature = "query-test-controls"))]
#[test]
fn test_controls_hold_until_canceled_and_inject_a_failure() {
    use datafusion::arrow::array::Array;
    let hosted = HostedPlugin::start("parquet");
    let session = hosted.open_demo();
    let held = hosted.submit_query(&session, "/* prisena-test:hold */ SELECT 1");
    hosted.wait_for(&held, |snapshot| {
        snapshot
            .progress
            .as_ref()
            .and_then(|progress| progress.phase.as_deref())
            == Some("hold")
    });
    hosted.workbench.cancel_job(&held).unwrap();
    let snapshot = hosted.wait_terminal(&held);
    assert_eq!(state(&snapshot), JobState::Canceled, "{snapshot:?}");

    let failed = hosted.submit_query(&session, "/* prisena-test:fail */ SELECT 1");
    let snapshot = hosted.wait_terminal(&failed);
    assert_eq!(state(&snapshot), JobState::Failed);
    assert_eq!(
        snapshot.failure.and_then(|failure| failure.code).as_deref(),
        Some("queryInjectedFailure")
    );

    // The Session and Worker stay usable after both controls.
    let frame = hosted.query(&session, "SELECT count(*) AS n FROM data");
    let (_, _, batches) = decode_frame(&frame);
    let count = batches[0]
        .column(0)
        .as_any()
        .downcast_ref::<datafusion::arrow::array::Int64Array>()
        .unwrap();
    assert_eq!(count.value(0), 6_000);
    assert!(!count.is_null(0));
}

#[cfg(all(feature = "plugin-parquet", not(feature = "query-test-controls")))]
#[test]
fn a_build_without_test_controls_executes_the_directive_as_a_comment() {
    let hosted = HostedPlugin::start("parquet");
    let session = hosted.open_demo();
    let frame = hosted.query(&session, "/* prisena-test:fail */ SELECT 1 AS one");
    let (_, _, batches) = decode_frame(&frame);
    assert_eq!(rows(&batches), 1);
}

/// The Query the Browser Mock replays: a grouped aggregate (rich plan
/// evidence) whose result spans text, temporal, integer, float, decimal,
/// list and unsigned columns.
#[cfg(feature = "plugin-parquet")]
const BROWSER_MOCK_QUERY: &str = "SELECT pickup_location.borough AS borough, \
     date_trunc('day', pickup_at) AS pickup_day, \
     count(*) AS trips, \
     round(avg(trip_distance), 2) AS avg_distance, \
     max(fare_amount) AS max_fare, \
     array_agg(DISTINCT payment['type']) AS payment_types, \
     min(trip_id) AS first_trip \
     FROM data \
     GROUP BY 1, 2 \
     ORDER BY trips DESC, borough, pickup_day";

/// Re-record the Browser Mock's fixtures under `test-data/mock/` from the
/// real plugins compiled into this test build, through the same Host API
/// path as the tests above. Run explicitly after a framing, header or
/// document change; each compiled plugin re-records only its own fixtures,
/// so a build of one plugin leaves the others' files untouched:
///
/// ```sh
/// cargo test -p prisena-default-worker --lib --no-default-features \
///   --features plugin-parquet,query record_browser_mock_payloads -- --ignored
/// cargo test -p prisena-default-worker --lib --no-default-features \
///   --features plugin-csv,query record_browser_mock_payloads -- --ignored
/// ```
#[cfg(any(feature = "plugin-parquet", feature = "plugin-csv"))]
#[test]
#[ignore = "writes test-data/mock; run explicitly to re-record the Browser Mock fixtures"]
fn record_browser_mock_payloads() {
    #[cfg(feature = "plugin-parquet")]
    record_parquet_payloads();
    #[cfg(feature = "plugin-csv")]
    record_document_payloads("csv", "csv.open.v1", "csv-standard-v1.csv");
}

/// The draft a document Session's Query starts with (`documentPlugin.ts`).
#[cfg(feature = "plugin-csv")]
const DOCUMENT_DEFAULT_QUERY: &str = "SELECT * FROM data LIMIT 100";

/// The Parquet plugin's tabular frames: one Query Run and one Preview window
/// per scope kind of `test-data/prisena-demo.parquet`.
#[cfg(feature = "plugin-parquet")]
fn record_parquet_payloads() {
    let hosted = HostedPlugin::start("parquet");
    let session = hosted.open_demo();
    let directory = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../test-data/mock");
    std::fs::create_dir_all(&directory).unwrap();
    let write = |name: &str, frame: Vec<u8>| {
        let (header, _, batches) = decode_frame(&frame);
        assert!(header["schemaVersion"].as_str().is_some());
        eprintln!("{name}: {} bytes, {} rows", frame.len(), rows(&batches));
        std::fs::write(directory.join(name), frame).unwrap();
    };
    write("query-run.bin", hosted.query(&session, BROWSER_MOCK_QUERY));
    let window =
        |scope: serde_json::Value| serde_json::json!({ "scope": scope, "offset": 0, "limit": 100 });
    write(
        "preview-file.bin",
        hosted.preview(&session, window(serde_json::json!({ "kind": "file" }))),
    );
    write(
        "preview-schema-field.bin",
        hosted.preview(
            &session,
            window(serde_json::json!({ "kind": "schemaField", "fieldPath": "pickup_location" })),
        ),
    );
    write(
        "preview-row-group.bin",
        hosted.preview(
            &session,
            window(serde_json::json!({ "kind": "rowGroup", "rowGroup": 0 })),
        ),
    );
    write(
        "preview-column-chunk.bin",
        hosted.preview(
            &session,
            window(serde_json::json!({ "kind": "columnChunk", "rowGroup": 0, "column": 0 })),
        ),
    );
    let pages = hosted
        .workbench
        .project_retained(
            "parquet.pages.v1",
            &session,
            PrivateFormatPayload::new(
                br#"{"rowGroup":0,"column":0,"offset":0,"limit":100}"#.to_vec(),
            )
            .unwrap(),
        )
        .unwrap();
    let pages: serde_json::Value = serde_json::from_slice(pages.as_bytes()).unwrap();
    let ordinal = |available: bool| {
        pages["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|page| page["previewAvailable"] == available)
            .and_then(|page| page["ordinal"].as_u64())
            .expect("the demo Column Chunk has data and dictionary Pages")
    };
    write(
        "preview-page.bin",
        hosted.preview(
            &session,
            window(serde_json::json!({
                "kind": "page", "rowGroup": 0, "column": 0, "page": ordinal(true),
            })),
        ),
    );
    write(
        "preview-page-unavailable.bin",
        hosted.preview(
            &session,
            window(serde_json::json!({
                "kind": "page", "rowGroup": 0, "column": 0, "page": ordinal(false),
            })),
        ),
    );
}

/// Record one document plugin's Browser Mock fixtures under
/// `test-data/mock/documents/<plugin>/`: its Open result, every deferred page
/// its document names, the first window of every `rows` block and, for a
/// plugin with Query, the Run of the draft a document Session starts with,
/// each exactly as the Worker returned it, plus an `index.json` naming them.
/// The Browser Mock replays them through the same decoders as native results.
#[cfg(feature = "plugin-csv")]
fn record_document_payloads(plugin_id: &str, open_operation: &str, source: &str) {
    use prisena_model::document::{Block, OpenDocumentResultV1};
    let hosted = HostedPlugin::start(plugin_id);
    // Record from a copy at a neutral location so no checkout path enters a
    // tracked fixture; the copy keeps the fixture's bytes and mtime.
    let neutral = PathBuf::from("/tmp/prisena-browser-mock");
    std::fs::create_dir_all(&neutral).unwrap();
    let copy = neutral.join(source);
    std::fs::copy(fixture(source), &copy).unwrap();
    let modified = std::fs::metadata(fixture(source))
        .unwrap()
        .modified()
        .unwrap();
    std::fs::File::options()
        .write(true)
        .open(&copy)
        .unwrap()
        .set_modified(modified)
        .unwrap();
    let (session, open) = hosted
        .open_file(open_operation, &copy.canonicalize().unwrap(), b"{}")
        .unwrap();
    let document: OpenDocumentResultV1 = serde_json::from_slice(&open).unwrap();
    document.validate().unwrap();
    let directory = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../test-data/mock/documents")
        .join(plugin_id);
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(directory.join("open.json"), &open).unwrap();
    let mut projections = Vec::new();
    let mut rows = Vec::new();
    for page in &document.document.pages {
        if let Some(load) = &page.load {
            let operation = format!("{}.v1", load.function_id);
            let payload = hosted
                .workbench
                .project_retained(
                    &operation,
                    &session,
                    PrivateFormatPayload::new(serde_json::to_vec(&load.request).unwrap()).unwrap(),
                )
                .unwrap();
            let file = format!("page-{}.json", page.id);
            std::fs::write(directory.join(&file), payload.as_bytes()).unwrap();
            projections.push(serde_json::json!({
                "functionId": load.function_id, "request": load.request, "file": file,
            }));
        }
        for (index, block) in page.blocks.iter().enumerate() {
            let Block::Rows { operation, .. } = block else {
                continue;
            };
            let request =
                serde_json::json!({ "request": operation.request, "offset": 0, "limit": 50 });
            let frame = hosted
                .live_read(&format!("{}.v1", operation.function_id), &session, request)
                .unwrap();
            let (header, _, _) = decode_frame(&frame);
            assert_eq!(header["schemaVersion"], "prisena-document-rows-v1");
            let file = format!("rows-{}-{index}.bin", page.id);
            std::fs::write(directory.join(&file), &frame).unwrap();
            rows.push(serde_json::json!({
                "functionId": operation.function_id, "request": operation.request,
                "offset": 0, "limit": 50, "file": file,
            }));
        }
    }
    let format_id = open_operation
        .split('.')
        .next()
        .expect("an operation key names its format");
    let query_function = format!("{format_id}.query");
    let query = hosted.describes_function(&query_function).then(|| {
        let frame = hosted.function_query(&query_function, &session, DOCUMENT_DEFAULT_QUERY);
        let (header, _, _) = decode_frame(&frame);
        assert_eq!(header["schemaVersion"], "prisena-query-run-result-v2");
        std::fs::write(directory.join("query-run.bin"), &frame).unwrap();
        serde_json::json!({ "sql": DOCUMENT_DEFAULT_QUERY, "file": "query-run.bin" })
    });
    let index = serde_json::json!({
        "schemaVersion": "prisena-browser-mock-documents-v1",
        "pluginId": plugin_id,
        "source": format!("test-data/{source}"),
        "open": "open.json",
        "projections": projections,
        "rows": rows,
        "query": query,
    });
    std::fs::write(
        directory.join("index.json"),
        format!("{}\n", serde_json::to_string_pretty(&index).unwrap()),
    )
    .unwrap();
    eprintln!(
        "{plugin_id}: {} projections, {} rows windows",
        projections.len(),
        rows.len()
    );
}

#[cfg(feature = "plugin-csv")]
mod csv_documents {
    use datafusion::arrow::array::{Array, Int64Array, StringArray};
    use prisena_model::document::{Block, DocumentPageResultV1, OpenDocumentResultV1, Value};

    use super::*;

    fn open_sample(hosted: &HostedPlugin) -> (String, OpenDocumentResultV1) {
        let (session, open) = hosted
            .open_file("csv.open.v1", &fixture("csv-standard-v1.csv"), b"{}")
            .unwrap();
        let result: OpenDocumentResultV1 = serde_json::from_slice(&open).unwrap();
        result.validate().unwrap();
        (session, result)
    }

    fn fact(result: &OpenDocumentResultV1, label: &str) -> Value {
        result.document.pages[0]
            .blocks
            .iter()
            .filter_map(|block| match block {
                Block::KeyValues { rows, .. } => Some(rows),
                _ => None,
            })
            .flatten()
            .find(|row| row.label == label)
            .map(|row| row.value.clone())
            .unwrap_or_else(|| panic!("the Overview states {label}"))
    }

    #[test]
    fn csv_open_returns_a_validated_document_with_its_revision() {
        let hosted = HostedPlugin::start("csv");
        let (_, result) = open_sample(&hosted);
        assert_eq!(result.overview.source_name, "csv-standard-v1.csv");
        assert_eq!(result.overview.file_size, 47);
        assert!(result.overview.source_revision.starts_with("rev·"));
        assert!(result.overview.warnings.is_empty());
        let pages = result
            .document
            .pages
            .iter()
            .map(|page| page.id.as_str())
            .collect::<Vec<_>>();
        assert_eq!(pages, ["overview", "schema", "sample"]);
        assert_eq!(fact(&result, "Delimiter"), Value::text("comma (detected)"));
        assert_eq!(fact(&result, "Rows"), Value::count(2));
        assert_eq!(fact(&result, "Columns"), Value::count(3));
        assert_eq!(fact(&result, "Record ending"), Value::text("LF"));
        assert_eq!(
            fact(&result, "Revision"),
            Value::revision(&result.overview.source_revision)
        );
    }

    #[test]
    fn csv_schema_page_projects_the_inferred_columns() {
        let hosted = HostedPlugin::start("csv");
        let (session, _) = open_sample(&hosted);
        let page: DocumentPageResultV1 =
            serde_json::from_value(hosted.project("csv.schema.v1", &session, b"{}")).unwrap();
        page.validate().unwrap();
        let Block::Table { rows, .. } = &page.page.blocks[0] else {
            panic!("the Schema page is one table");
        };
        let summary = rows
            .iter()
            .map(|row| (row[0].clone(), row[1].clone(), row[2].clone()))
            .collect::<Vec<_>>();
        assert_eq!(
            summary,
            [
                (
                    Value::text("id"),
                    Value::text("Int64"),
                    Value::boolean(false)
                ),
                (
                    Value::text("name"),
                    Value::text("Utf8"),
                    Value::boolean(true)
                ),
                (
                    Value::text("note"),
                    Value::text("Utf8"),
                    Value::boolean(false)
                ),
            ]
        );
    }

    #[test]
    fn csv_preview_returns_a_rows_frame_of_typed_values() {
        let hosted = HostedPlugin::start("csv");
        let (session, _) = open_sample(&hosted);
        let frame = hosted
            .live_read(
                "csv.preview.v1",
                &session,
                serde_json::json!({ "request": {}, "offset": 0, "limit": 50 }),
            )
            .unwrap();
        let (header, schema, batches) = decode_frame(&frame);
        assert_eq!(header["schemaVersion"], "prisena-document-rows-v1");
        assert_eq!(header["total"], 2);
        assert_eq!(header["retainedRows"], 2);
        assert_eq!(header["columns"][0]["type"], "Int64");
        assert_eq!(schema.fields().len(), 3);
        let ids = batches[0]
            .column(0)
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap();
        assert_eq!(ids.value(1), 2);
        let names = batches[0]
            .column(1)
            .as_any()
            .downcast_ref::<StringArray>()
            .unwrap();
        assert!(names.is_null(1), "an empty field is a missing value");
        let notes = batches[0]
            .column(2)
            .as_any()
            .downcast_ref::<StringArray>()
            .unwrap();
        assert_eq!(notes.value(1), "two\nlines");

        let past = hosted
            .live_read(
                "csv.preview.v1",
                &session,
                serde_json::json!({ "request": {}, "offset": 5, "limit": 50 }),
            )
            .unwrap();
        let (header, _, _) = decode_frame(&past);
        assert_eq!(
            (header["offset"].as_u64(), header["retainedRows"].as_u64()),
            (Some(2), Some(0))
        );
    }

    #[test]
    fn csv_query_counts_rows_through_the_host_api() {
        let hosted = HostedPlugin::start("csv");
        let (session, _) = open_sample(&hosted);
        let frame = hosted.function_query("csv.query", &session, "SELECT count(*) AS n FROM data");
        let (header, _, batches) = decode_frame(&frame);
        assert_eq!(header["schemaVersion"], QUERY_RUN_RESULT_SCHEMA);
        let count = batches[0]
            .column(0)
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap();
        assert_eq!(count.value(0), 2);

        let frame = hosted.function_query(
            "csv.query",
            &session,
            "SELECT id, note FROM data WHERE name IS NULL",
        );
        let (_, schema, batches) = decode_frame(&frame);
        assert_eq!(schema.field(0).data_type().to_string(), "Int64");
        assert_eq!(rows(&batches), 1);
    }

    #[test]
    fn csv_open_refuses_a_table_member() {
        let hosted = HostedPlugin::start("csv");
        let refused = hosted
            .open_file(
                "csv.open.v1",
                &fixture("csv-standard-v1.csv"),
                br#"{"tableMember":"member.csv"}"#,
            )
            .unwrap_err();
        assert_eq!(state(&refused), JobState::Failed);
        assert_eq!(failure_code(&refused).as_deref(), Some("unsupportedSource"));
    }

    #[test]
    fn csv_reads_refuse_a_changed_file() {
        let directory = std::env::temp_dir().join(format!(
            "prisena-csv-changed-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("changing.csv");
        std::fs::write(&path, "id,name\n1,Ada\n").unwrap();
        let path = path.canonicalize().unwrap();
        let hosted = HostedPlugin::start("csv");
        let (session, _) = hosted.open_file("csv.open.v1", &path, b"{}").unwrap();
        std::fs::write(&path, "id,name\n1,Ada\n2,Grace\n").unwrap();
        let preview = hosted
            .live_read(
                "csv.preview.v1",
                &session,
                serde_json::json!({ "request": {}, "offset": 0, "limit": 10 }),
            )
            .unwrap_err();
        assert_eq!(failure_code(&preview).as_deref(), Some("sourceChanged"));
        let query = hosted.submit_function_query("csv.query", &session, "SELECT * FROM data");
        let snapshot = hosted.wait_terminal(&query);
        assert_eq!(state(&snapshot), JobState::Failed);
        assert_eq!(failure_code(&snapshot).as_deref(), Some("sourceChanged"));
        drop(hosted);
        std::fs::remove_dir_all(&directory).unwrap();
    }
}
