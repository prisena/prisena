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
//! the Host and Worker crates, and the ignored `spawned_worker` tests run the
//! built binary through the Host's supervision.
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
use prisena_format_plugin_contract::grpc_wire::{JobSnapshot, JobState};
use prisena_format_plugin_contract::{
    WorkerJobSettingsV1, WorkerOpenReadPolicyV1, managed_operation_protocol_policy_v1,
};
use prisena_format_plugin_host::{FrozenHostJobPolicy, WorkerConnection, WorkerConnectionConfig};
use prisena_format_worker_runtime::{
    GrpcRuntimeError, GrpcWorkerRuntime, GrpcWorkerRuntimeConfig, JobRuntimePolicy,
};
use prisena_plugin_sdk::tabular_frame::{QUERY_RUN_RESULT_SCHEMA, decode_frame};

use crate::{compiled_plugins, native_platform};

#[cfg(all(feature = "plugin-parquet", feature = "query"))]
#[path = "query_shutdown_tests.rs"]
mod query_shutdown_tests;

#[cfg(all(feature = "plugin-parquet", feature = "query"))]
#[path = "query_resource_tests.rs"]
mod query_resource_tests;

#[cfg(all(
    feature = "plugin-parquet",
    feature = "query",
    target_os = "macos",
    target_pointer_width = "64"
))]
#[path = "host_query_tests/query_value_retirement_tests.rs"]
mod query_value_retirement_tests;

#[cfg(all(feature = "plugin-parquet", feature = "query"))]
#[path = "query_preparation_tests.rs"]
mod query_preparation_tests;

mod operation_conformance;
mod spawned_worker;

#[cfg(any(feature = "plugin-delta", feature = "plugin-iceberg"))]
mod fixture_export;

#[cfg(feature = "plugin-csv")]
#[path = "host_query_tests/generated_local_callback_tests.rs"]
mod generated_local_callback_tests;
#[cfg(feature = "plugin-csv")]
pub(crate) use generated_local_callback_tests::DefaultFunctions as GeneratedDefaultFunctions;

#[cfg(feature = "plugin-avro")]
#[path = "host_query_tests/avro_host_tests.rs"]
mod avro_documents;

#[cfg(feature = "plugin-delta")]
#[path = "host_query_tests/delta_host_tests.rs"]
mod delta_documents;
#[cfg(all(feature = "plugin-delta", feature = "query"))]
#[path = "host_query_tests/delta_dv_fixtures.rs"]
mod delta_dv_fixtures;

#[cfg(feature = "plugin-hudi")]
#[path = "host_query_tests/hudi_host_tests.rs"]
mod hudi_documents;

#[cfg(all(feature = "plugin-duckdb", target_os = "macos"))]
#[path = "host_query_tests/duckdb_documents.rs"]
mod duckdb_documents;

#[cfg(feature = "plugin-iceberg")]
#[path = "host_query_tests/iceberg_host_tests.rs"]
mod iceberg_documents;

#[cfg(feature = "plugin-paimon")]
#[path = "host_query_tests/paimon_host_tests.rs"]
mod paimon_documents;

#[cfg(all(feature = "plugin-parquet", feature = "query"))]
#[path = "host_runtime_probes.rs"]
mod runtime_probes;

#[cfg(all(feature = "plugin-parquet", feature = "query"))]
#[path = "host_metadata_probes.rs"]
mod metadata_probes;

#[cfg(all(feature = "plugin-parquet", feature = "query"))]
#[path = "host_policy_probes.rs"]
mod policy_probes;

#[cfg(all(feature = "plugin-parquet", feature = "query"))]
#[path = "host_resource_probes.rs"]
mod resource_probes;

#[cfg(all(feature = "plugin-parquet", feature = "query"))]
#[path = "host_observability_baselines.rs"]
mod observability_baselines;

#[cfg(all(feature = "plugin-parquet", feature = "query", target_os = "macos"))]
#[path = "host_query_tests/funded_source_fence_tests.rs"]
mod funded_source_fences;

/// One compiled plugin served in-process and registered with a Host.
struct HostedPlugin {
    workbench: Workbench,
    /// The Functions the plugin's catalog declares.
    functions: Vec<String>,
    /// The Functions the catalog declares as live reads.
    live_reads: Vec<String>,
    connection: Arc<WorkerConnection>,
    runtime: Option<JoinHandle<Result<(), GrpcRuntimeError>>>,
    _process: Arc<ProcessWorkbenchRuntime>,
    /// The Host supervision of a spawned Worker process, instead of `runtime`.
    spawned: Option<spawned_worker::SpawnedWorker>,
}

impl HostedPlugin {
    fn start(plugin_id: &str) -> Self {
        Self::start_with_host_catalog(plugin_id, None)
    }

    fn start_with_host_catalog(
        plugin_id: &str,
        host_catalog: Option<prisena_format_plugin_contract::OperationCatalogV1>,
    ) -> Self {
        let platform = native_platform();
        let plugin = compiled_plugins()
            .into_iter()
            .find(|plugin| plugin.id() == plugin_id)
            .unwrap_or_else(|| panic!("{plugin_id} is compiled into this test build"));
        let assembly = plugin.assemble(&platform).unwrap();
        Self::serve(plugin_id, plugin.provider_id(), assembly, host_catalog)
    }

    /// Serve a compiled plugin's adapter as `wrap` returns it, so a probe can
    /// observe the calls the runtime makes of it; the assembly and connection
    /// are otherwise `start`'s.
    fn start_with_adapter(
        plugin_id: &str,
        wrap: impl FnOnce(
            Arc<dyn prisena_plugin_sdk::adapter::DefaultFormatAdapter>,
        ) -> Arc<dyn prisena_plugin_sdk::adapter::DefaultFormatAdapter>,
    ) -> Self {
        let compiled = crate::plugin_factories::COMPILED
            .iter()
            .find(|plugin| plugin.manifest.id == plugin_id)
            .unwrap_or_else(|| panic!("{plugin_id} is compiled into this test build"));
        let adapter = wrap((compiled.create)(Arc::new(
            prisena_plugin_sdk::session_admission::SessionAdmission::default(),
        )));
        let assembly =
            crate::adapter::assemble_worker(&native_platform(), adapter, Some(&compiled.manifest))
                .unwrap();
        Self::serve(plugin_id, compiled.manifest.provider_id(), assembly, None)
    }

    fn serve(
        plugin_id: &str,
        worker_group_id: String,
        assembly: crate::adapter::WorkerAssembly,
        host_catalog: Option<prisena_format_plugin_contract::OperationCatalogV1>,
    ) -> Self {
        let runtime_adapter = assembly.runtime_adapter();
        Self::serve_runtime_adapter(
            plugin_id,
            worker_group_id,
            assembly,
            host_catalog,
            runtime_adapter,
        )
    }

    /// The same transport/catalog/descriptor harness with a test-only runtime
    /// probe. Its actual submitted Jobs still come from GrpcWorkerRuntime.
    fn serve_runtime_adapter(
        plugin_id: &str,
        worker_group_id: String,
        assembly: crate::adapter::WorkerAssembly,
        host_catalog: Option<prisena_format_plugin_contract::OperationCatalogV1>,
        runtime_adapter: Arc<dyn prisena_format_worker_runtime::FormatWorkerAdapter>,
    ) -> Self {
        let catalog = assembly.catalog().operation_catalog().clone();
        let functions = catalog
            .operations
            .iter()
            .map(|operation| operation.function_id.clone())
            .collect::<Vec<_>>();
        let live_reads = catalog
            .operations
            .iter()
            .filter(|operation| {
                operation.class == prisena_format_plugin_contract::OperationClassV1::LiveRead
            })
            .map(|operation| operation.function_id.clone())
            .collect::<Vec<_>>();
        let launch_nonce = "e".repeat(64);
        let process_epoch = format!("epoch-e2e-{plugin_id}");
        let (host_control, worker_control) = UnixStream::pair().unwrap();
        let (host_bulk, worker_bulk) = UnixStream::pair().unwrap();
        let (host_descriptors, worker_descriptors) =
            std::os::unix::net::UnixDatagram::pair().unwrap();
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
            runtime_adapter,
        )
        .unwrap()
        .with_descriptor_lane(worker_descriptors);
        let runtime = std::thread::spawn(move || {
            let result = runtime.run();
            if let Err(error) = &result {
                eprintln!("actual test Worker runtime failed: {error:?}");
            }
            result
        });
        let catalog = host_catalog.unwrap_or(catalog);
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
        connection.attach_descriptor_lane(host_descriptors);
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
            live_reads,
            connection,
            runtime: Some(runtime),
            _process: process,
            spawned: None,
        }
    }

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
    ) -> Result<(String, Vec<u8>), Box<JobSnapshot>> {
        open_in(&self.workbench, open_operation, "open-e2e", path, payload)
    }

    /// Open one local table root with a plugin's Open operation, as a Workspace
    /// directory Open grants it, and claim its Session; returns the Session
    /// Handle and the Open's private result, or the terminal snapshot of a
    /// failed Open.
    #[cfg(any(feature = "plugin-paimon", feature = "plugin-hudi"))]
    fn open_table_root(
        &self,
        open_operation: &str,
        root: &std::path::Path,
        payload: &[u8],
    ) -> Result<(String, Vec<u8>), Box<JobSnapshot>> {
        self.workbench
            .accept_local_source(
                open_operation,
                "open-table-root",
                LocalSourceSelection::TableRoot(root),
            )
            .unwrap();
        let job = self
            .workbench
            .submit_job(
                open_operation,
                &FormatJobTarget::Opening {
                    open_request_id: "open-table-root".into(),
                },
                PrivateFormatPayload::new(payload.to_vec()).unwrap(),
                Self::policy(),
            )
            .unwrap();
        let terminal = self.wait_terminal(&job);
        if state(&terminal) != JobState::Succeeded {
            return Err(Box::new(terminal));
        }
        let result = self.workbench.fetch_result(&job).unwrap().unwrap();
        let session = self
            .workbench
            .accept_decoded_result(&job, terminal.result.unwrap())
            .unwrap()
            .attachment
            .unwrap()
            .session_handle;
        Ok((session, result.private_result))
    }

    fn submit_query(&self, session_handle: &str, sql: &str) -> String {
        self.submit_function_query("parquet.query", session_handle, sql)
    }

    fn submit_function_query(&self, function_id: &str, session_handle: &str, sql: &str) -> String {
        self.submit_function_query_with(function_id, session_handle, sql, "collect")
    }

    /// Submit with the Run Input's runtime metrics `collect` or `off`.
    fn submit_function_query_with(
        &self,
        function_id: &str,
        session_handle: &str,
        sql: &str,
        runtime_metrics: &str,
    ) -> String {
        self.workbench
            .submit_session_query(
                function_id,
                session_handle,
                PrivateFormatPayload::new(
                    serde_json::to_vec(&serde_json::json!({
                        "sql": sql,
                        "captureProfile": { "runtimeMetrics": runtime_metrics },
                    }))
                    .unwrap(),
                )
                .unwrap(),
                Self::policy(),
            )
            .unwrap()
    }

    /// Run one Query to success and return its validated frame.
    fn query(&self, session_handle: &str, sql: &str) -> Vec<u8> {
        self.function_query("parquet.query", session_handle, sql)
    }

    /// One succeeded Query claimed as the WebView claims it (ADR-0181
    /// decision 2): its Results frame, then every chunk of its Run Evidence
    /// segment once, in order, then one acknowledgement for both.
    fn claim_query(&self, session_handle: &str, sql: &str) -> ClaimedQuery {
        self.claim_function_query("parquet.query", session_handle, sql)
    }

    fn claim_function_query(
        &self,
        function_id: &str,
        session_handle: &str,
        sql: &str,
    ) -> ClaimedQuery {
        self.claim_function_query_with(function_id, session_handle, sql, "collect")
    }

    fn claim_function_query_with(
        &self,
        function_id: &str,
        session_handle: &str,
        sql: &str,
        runtime_metrics: &str,
    ) -> ClaimedQuery {
        let job_id =
            self.submit_function_query_with(function_id, session_handle, sql, runtime_metrics);
        self.claim_succeeded_query(&job_id)
    }

    /// Wait for a submitted Query to succeed and claim it as the WebView
    /// does: its Results frame, every chunk of its segment, one
    /// acknowledgement.
    fn claim_succeeded_query(&self, job_id: &str) -> ClaimedQuery {
        let snapshot = self.wait_terminal(job_id);
        assert_eq!(state(&snapshot), JobState::Succeeded, "{snapshot:?}");
        let result = self.workbench.fetch_result(job_id).unwrap().unwrap();
        let worker_job_id = result
            .reference
            .job
            .as_ref()
            .and_then(|job| job.job_id.clone())
            .expect("a result names its Worker Job");
        let (envelope, segment) = run_evidence_segment(self, job_id);
        self.workbench
            .accept_decoded_result(job_id, snapshot.result.unwrap())
            .unwrap();
        ClaimedQuery {
            frame: result.private_result,
            worker_job_id,
            envelope,
            segment,
        }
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
            envelope
                .result_coverage
                .as_ref()
                .map(|coverage| coverage.result_payload_bytes),
            Some(result.private_result.len() as u64)
        );
        // Receipt re-validates the Run envelope against the Host's Job record.
        self.workbench
            .accept_decoded_result(&job_id, snapshot.result.unwrap())
            .unwrap();
        result.private_result
    }

    /// One Parquet Preview window of a `rows` block's scope.
    fn preview(
        &self,
        session_handle: &str,
        scope: serde_json::Value,
        offset: u64,
        limit: u64,
    ) -> Vec<u8> {
        self.live_read(
            "parquet.preview.v1",
            session_handle,
            serde_json::json!({ "request": { "scope": scope }, "offset": offset, "limit": limit }),
        )
        .unwrap_or_else(|snapshot| panic!("the Preview failed: {snapshot:?}"))
    }

    /// One document operation's JSON: a retained projection, or a live read
    /// for a page the reader opens explicitly (Page detail).
    fn document_operation(
        &self,
        session_handle: &str,
        operation: &prisena_model::document::OperationRef,
    ) -> serde_json::Value {
        let key = format!("{}.v1", operation.function_id);
        let request = serde_json::to_vec(&operation.request).unwrap();
        if self.live_reads.contains(&operation.function_id) {
            let bytes = self
                .live_read(&key, session_handle, operation.request.clone())
                .unwrap_or_else(|snapshot| panic!("{key} failed: {snapshot:?}"));
            serde_json::from_slice(&bytes).unwrap()
        } else {
            self.project(&key, session_handle, &request)
        }
    }

    /// Run one Session-bound live read; its private result, or the terminal
    /// snapshot of a failed read.
    fn live_read(
        &self,
        operation: &str,
        session_handle: &str,
        request: serde_json::Value,
    ) -> Result<Vec<u8>, Box<JobSnapshot>> {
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

    fn wait_terminal(&self, job_id: &str) -> JobSnapshot {
        self.wait_for(job_id, |snapshot| {
            matches!(
                state(snapshot),
                JobState::Succeeded | JobState::Failed | JobState::Canceled
            )
        })
    }

    fn wait_for(&self, job_id: &str, reached: impl Fn(&JobSnapshot) -> bool) -> JobSnapshot {
        wait_for_in(&self.workbench, job_id, reached)
    }
}

/// Open one local file in `workbench`'s Window with a plugin's Open
/// operation and claim its Session; returns the Session Handle and the
/// Open's private result, or the terminal snapshot of a failed Open.
fn open_in(
    workbench: &Workbench,
    open_operation: &str,
    open_request_id: &str,
    path: &std::path::Path,
    payload: &[u8],
) -> Result<(String, Vec<u8>), Box<JobSnapshot>> {
    workbench
        .accept_local_source(
            open_operation,
            open_request_id,
            LocalSourceSelection::StandaloneFile(path),
        )
        .unwrap();
    let job_id = workbench
        .submit_job(
            open_operation,
            &FormatJobTarget::Opening {
                open_request_id: open_request_id.into(),
            },
            PrivateFormatPayload::new(payload.to_vec()).unwrap(),
            HostedPlugin::policy(),
        )
        .unwrap();
    let snapshot = wait_for_in(workbench, &job_id, |snapshot| {
        matches!(
            state(snapshot),
            JobState::Succeeded | JobState::Failed | JobState::Canceled
        )
    });
    if state(&snapshot) != JobState::Succeeded {
        return Err(Box::new(snapshot));
    }
    let result = workbench.fetch_result(&job_id).unwrap().unwrap();
    let session = workbench
        .accept_decoded_result(&job_id, snapshot.result.unwrap())
        .unwrap()
        .attachment
        .expect("the Open attaches its Session")
        .session_handle;
    Ok((session, result.private_result))
}

fn wait_for_in(
    workbench: &Workbench,
    job_id: &str,
    reached: impl Fn(&JobSnapshot) -> bool,
) -> JobSnapshot {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let snapshot = workbench.poll_job(job_id).unwrap().unwrap();
        if reached(&snapshot) {
            return snapshot;
        }
        assert!(Instant::now() < deadline, "Job {job_id} did not progress");
        std::thread::sleep(Duration::from_millis(5));
    }
}

impl Drop for HostedPlugin {
    fn drop(&mut self) {
        self.workbench.fence();
        let _ = self.workbench.shutdown();
        if let Some(spawned) = self.spawned.take() {
            // Application exit: drain both lanes, send Shutdown, reap the group.
            spawned.supervisor.shutdown();
            return;
        }
        let _ = self.connection.shutdown();
        if let Some(runtime) = self.runtime.take() {
            let _ = runtime.join();
        }
    }
}

fn demo_fixture() -> PathBuf {
    fixture("prisena-demo.parquet")
}

/// A landing page's linked figure, by its label: the words its way in draws.
#[cfg(feature = "plugin-delta")]
fn linked_figure(page: &prisena_model::document::Page, label: &str) -> String {
    page.blocks
        .iter()
        .find_map(|block| match block {
            prisena_model::document::Block::KeyValues { rows, .. } => {
                rows.iter().find(|row| row.label == label)
            }
            _ => None,
        })
        .map(|row| match &row.value {
            prisena_model::document::Value::Link { label, .. } => label.clone(),
            other => panic!("{label} is a linked figure, not {other:?}"),
        })
        .unwrap_or_else(|| panic!("missing figure {label}"))
}

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../test-data")
        .join(name)
        .canonicalize()
        .unwrap()
}

fn failure_code(snapshot: &JobSnapshot) -> Option<String> {
    snapshot
        .failure
        .as_ref()
        .and_then(|failure| failure.code.clone())
}

fn state(snapshot: &JobSnapshot) -> JobState {
    JobState::try_from(snapshot.state).unwrap_or(JobState::Unspecified)
}

fn rows(batches: &[RecordBatch]) -> usize {
    batches.iter().map(RecordBatch::num_rows).sum()
}

/// Open, `SELECT * FROM data LIMIT 5`, decode the frame, assert 5 Arrow rows
/// and a Results header without plan evidence beside a segment of the four
/// plan phases (scenario 30).
fn select_five_rows(plugin_id: &str) {
    let hosted = HostedPlugin::start(plugin_id);
    let session = hosted.open_demo();
    let claimed = hosted.claim_query(&session, "SELECT * FROM data LIMIT 5");
    let (header, schema, batches) = decode_frame(&claimed.frame);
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
    assert!(header.get("planEvidence").is_none());
    assert_eq!(claimed.plan_phases().len(), 4);
    assert!(
        !header["observedEngineOptions"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[cfg(all(feature = "plugin-parquet", feature = "query"))]
#[test]
fn parquet_query_runs_through_the_host_api_and_returns_arrow_rows() {
    select_five_rows("parquet");
}

/// One Query's Results frame, Run envelope and Run Evidence segment, as
/// the WebView receives them.
struct ClaimedQuery {
    frame: Vec<u8>,
    /// The Worker-local Job identity the result's envelope states.
    worker_job_id: String,
    envelope: prisena_format_plugin_contract::QueryRunEnvelopeV1,
    /// The segment's chunks, joined in order.
    segment: Vec<u8>,
}

impl ClaimedQuery {
    fn records(&self) -> Vec<serde_json::Value> {
        segment_records(&self.segment)
    }

    /// The segment's four plan phases, in order.
    fn plan_phases(&self) -> Vec<serde_json::Value> {
        self.records()
            .into_iter()
            .filter(|record| record["record"] == "planPhase")
            .map(|record| record["artifact"].clone())
            .collect()
    }
}

fn segment_records(bytes: &[u8]) -> Vec<serde_json::Value> {
    bytes
        .split(|byte| *byte == b'\n')
        .filter(|line| !line.is_empty())
        .map(|line| serde_json::from_slice(line).unwrap())
        .collect()
}

/// Fetch a fetched result's Run Evidence segment chunk by chunk, as the
/// WebView does, and return its bytes with the envelope that states them.
fn run_evidence_segment(
    hosted: &HostedPlugin,
    job_id: &str,
) -> (prisena_format_plugin_contract::QueryRunEnvelopeV1, Vec<u8>) {
    workbench_evidence_segment(&hosted.workbench, job_id)
}

/// [`run_evidence_segment`] through any Workbench.
fn workbench_evidence_segment(
    workbench: &Workbench,
    job_id: &str,
) -> (prisena_format_plugin_contract::QueryRunEnvelopeV1, Vec<u8>) {
    let result = workbench.fetch_result(job_id).unwrap().unwrap();
    let envelope = result.query_run.expect("a Query states its Run envelope");
    let segment = envelope.evidence_segment.clone();
    let mut bytes = Vec::new();
    for ordinal in 0..segment.chunks {
        let chunk = workbench
            .fetch_evidence_chunk(job_id, ordinal)
            .unwrap()
            .expect("each chunk is fetched once, in order");
        assert_eq!(chunk.ordinal, ordinal);
        assert_eq!(chunk.final_chunk, ordinal + 1 == segment.chunks);
        bytes.extend(chunk.bytes);
    }
    assert_eq!(bytes.len() as u64, segment.bytes);
    (envelope, bytes)
}

/// Fetch a result's Run Evidence segment chunk by chunk, as the WebView
/// does, and return its records with the envelope that states them.
fn run_evidence_records(
    hosted: &HostedPlugin,
    job_id: &str,
) -> (
    prisena_format_plugin_contract::QueryRunEnvelopeV1,
    Vec<serde_json::Value>,
) {
    let (envelope, bytes) = run_evidence_segment(hosted, job_id);
    (envelope, segment_records(&bytes))
}

fn kinds(records: &[serde_json::Value]) -> Vec<&str> {
    records
        .iter()
        .map(|record| record["record"].as_str().unwrap())
        .collect()
}

/// ADR-0181 decisions 2, 3, 6 and 7, scenarios 17, 22, 26 and 31 through a
/// real Worker: every started Run leaves a segment of its head, four plan
/// phases, its kept operator, observation and summary records and its end,
/// fetched in chunks once each and settled with its Results by one claim.
#[cfg(all(feature = "plugin-parquet", feature = "query"))]
#[test]
fn a_parquet_query_delivers_its_run_evidence_segment_in_chunks() {
    use prisena_format_plugin_contract::QueryCaptureOutcomeV1;
    let hosted = HostedPlugin::start("parquet");
    let session = hosted.open_demo();
    for metrics in ["collect", "off"] {
        let job_id = hosted
            .workbench
            .submit_session_query(
                "parquet.query",
                &session,
                PrivateFormatPayload::new(
                    serde_json::to_vec(&serde_json::json!({
                        "sql": "SELECT * FROM data LIMIT 5",
                        "captureProfile": { "runtimeMetrics": metrics },
                    }))
                    .unwrap(),
                )
                .unwrap(),
                HostedPlugin::policy(),
            )
            .unwrap();
        let snapshot = hosted.wait_terminal(&job_id);
        assert_eq!(state(&snapshot), JobState::Succeeded, "{snapshot:?}");
        let (envelope, records) = run_evidence_records(&hosted, &job_id);
        let kinds = kinds(&records);
        assert_eq!(kinds.first(), Some(&"head"));
        assert_eq!(kinds.last(), Some(&"end"));
        assert_eq!(kinds[1..5], ["planPhase"; 4]);
        assert_eq!(records[0]["captureProfile"]["runtimeMetrics"], metrics);
        let end = records.last().unwrap();
        let segment = envelope.evidence_segment;
        assert_eq!(end["planPhases"], 4);
        assert_eq!(end["operatorInstances"], segment.operator_instances);
        assert_eq!(end["observations"], segment.observations);
        assert_eq!(end["summaries"], segment.summaries);
        let count = |kind: &str| kinds.iter().filter(|each| **each == kind).count() as u64;
        assert_eq!(count("operator"), u64::from(segment.operator_instances));
        assert_eq!(count("observation"), segment.observations);
        assert_eq!(count("summary"), segment.summaries);
        let executed = &records[4]["artifact"];
        assert_eq!(executed["phase"]["nativeId"], "physical.executed");
        let linked = executed["projections"][0]["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|node| node.get("operatorInstanceId").is_some())
            .count();
        if metrics == "collect" {
            assert_eq!(envelope.capture, QueryCaptureOutcomeV1::Complete);
            assert!(segment.operator_instances > 0 && segment.observations > 0);
            assert_eq!(
                executed["projections"][0]["nodes"][0]["operatorInstanceId"],
                0
            );
            assert!(linked > 0);
        } else {
            // Off traverses nothing: four phases and no runtime record.
            assert_eq!(envelope.capture, QueryCaptureOutcomeV1::NotCollected);
            assert_eq!(segment.operator_instances, 0);
            assert_eq!(linked, 0);
        }
        // One acknowledgement settles the Results and the segment.
        hosted
            .workbench
            .accept_decoded_result(&job_id, snapshot.result.unwrap())
            .unwrap();
        assert!(
            hosted
                .workbench
                .fetch_evidence_chunk(&job_id, 0)
                .unwrap()
                .is_none()
        );
    }
    // A Run that fails during execution keeps its plan phases and its
    // running totals as an evidence-only result (ADR-0180 decision 10).
    let job_id = hosted.submit_query(&session, "SELECT trip_id / (trip_id - trip_id) FROM data");
    let snapshot = hosted.wait_terminal(&job_id);
    assert_eq!(state(&snapshot), JobState::Failed, "{snapshot:?}");
    let reference = snapshot
        .result
        .clone()
        .expect("its partial evidence is claimable");
    assert_eq!(reference.encoded_bytes, 0);
    let (envelope, records) = run_evidence_records(&hosted, &job_id);
    assert!(envelope.result_coverage.is_none());
    assert_eq!(envelope.capture, QueryCaptureOutcomeV1::Partial);
    let kinds = kinds(&records);
    assert_eq!(kinds[1..5], ["planPhase"; 4]);
    assert!(kinds.contains(&"observation"));
    hosted
        .workbench
        .accept_decoded_result(&job_id, reference)
        .unwrap();
}

/// A statement whose plan phases together pass the 16 MiB the plan phases
/// of one segment are held to, though each keeps its own limits: the
/// optimizer folds `repeat` into a literal of 1.1 million control
/// characters, which every later phase draws, capped at its 1 MiB of Raw
/// text, and each of them is six bytes once JSON-escaped. No row matches,
/// so the Results are small.
fn oversized_plan_sql() -> String {
    "SELECT repeat(chr(1), 1100000) AS v FROM data WHERE trip_id < 0".to_owned()
}

/// Acceptance finding 1 through a real Worker and Host: a Run whose
/// Results succeeded is never failed because its plan phases pass the
/// 16 MiB they are held to together (ADR-0183 decisions 2–4). Its phases
/// are kept in order while they fit; the one that does not is named not
/// kept with that bound, and the Results' coverage counts it among the
/// Run's phases but not among those kept. The engine's per-expression
/// evaluation times quote the literal on every partition, so the per-Run
/// budget keeps none of the metrics either — and that, too, leaves the
/// Results and the plan phases as they are.
#[cfg(all(feature = "plugin-parquet", feature = "query"))]
#[test]
fn a_succeeded_run_keeps_its_results_when_its_plan_phases_pass_their_bound() {
    use prisena_format_plugin_contract::{
        MAX_QUERY_EVIDENCE_PLAN_SECTION_BYTES, MAX_QUERY_EVIDENCE_PLAN_SECTION_MIB,
        QueryCaptureNotKeptReasonV1, QueryCaptureOutcomeV1, QueryEvidenceBudgetV1,
        QueryPlanPhaseBudgetV1, QueryPlanPhaseNotKeptV1,
    };
    let hosted = HostedPlugin::start("parquet");
    let session = hosted.open_demo();
    let claimed = hosted.claim_query(&session, &oversized_plan_sql());
    let (header, _, batches) = decode_frame(&claimed.frame);
    assert_eq!(rows(&batches), 0);
    assert_eq!(header["coverage"]["totalRows"], 0);
    assert_eq!(header["columns"][0]["name"], "v");
    let envelope = &claimed.envelope;
    assert!(
        matches!(
            envelope.capture,
            QueryCaptureOutcomeV1::NotKept {
                reason: QueryCaptureNotKeptReasonV1::ExceedsBudget,
                budget: Some(QueryEvidenceBudgetV1::RunMetrics),
                budget_mib: Some(64),
                at_least_observations: Some(_),
            }
        ),
        "{:?}",
        envelope.capture
    );
    assert_eq!(
        envelope.evidence_segment.plan_phases_not_kept,
        [QueryPlanPhaseNotKeptV1 {
            phase: 3,
            budget: QueryPlanPhaseBudgetV1::PlanPhases,
            budget_mib: MAX_QUERY_EVIDENCE_PLAN_SECTION_MIB,
        }]
    );
    assert_eq!(envelope.evidence_segment.plan_phases, 3);
    let coverage = envelope.result_coverage.as_ref().unwrap();
    assert_eq!(
        (
            coverage.total_plan_artifacts,
            coverage.retained_plan_artifacts
        ),
        (4, 3)
    );
    let records = claimed.records();
    assert_eq!(
        kinds(&records),
        ["head", "planPhase", "planPhase", "planPhase", "end"]
    );
    let phases = claimed.plan_phases();
    assert_eq!(
        phases
            .iter()
            .map(|phase| phase["phase"]["nativeId"].as_str().unwrap())
            .collect::<Vec<_>>(),
        [
            "logical.unoptimized",
            "logical.optimized",
            "physical.planned"
        ]
    );
    // The phases kept hold within their bound, each within its own limits.
    let plan_bytes = records
        .iter()
        .filter(|record| record["record"] == "planPhase")
        .map(|record| serde_json::to_vec(record).unwrap().len() as u64 + 1)
        .sum::<u64>();
    assert!(plan_bytes <= MAX_QUERY_EVIDENCE_PLAN_SECTION_BYTES);
    assert!(plan_bytes > MAX_QUERY_EVIDENCE_PLAN_SECTION_BYTES / 2);
    for phase in &phases[1..] {
        assert_eq!(
            phase["raw"]["capturedBytes"], 1_048_576,
            "{}",
            phase["phase"]
        );
        assert_eq!(phase["raw"]["completeness"], "truncated");
    }
    assert_eq!(records.last().unwrap()["planPhases"], 3);
}

#[cfg(all(feature = "plugin-parquet", feature = "query"))]
#[test]
fn parquet_preview_and_query_claims_transfer_all_host_payload_bytes() {
    use datafusion::arrow::array::{Int64Array, UInt64Array};
    use prisena_core::SessionReferenceKind;

    let hosted = HostedPlugin::start("parquet");
    let session = hosted.open_demo();
    let mut peak_fetched_bytes = 0_u64;
    let mut latest_query_frame = Vec::new();
    let mut claim = |job_id: &str| {
        let snapshot = hosted.wait_terminal(job_id);
        assert_eq!(state(&snapshot), JobState::Succeeded);
        assert!(hosted.workbench.job_worker(job_id).is_some());
        assert_eq!(
            hosted.workbench.ownership_snapshot().fetched_result_bytes,
            0
        );
        let result = hosted.workbench.fetch_result(job_id).unwrap().unwrap();
        let fetched = hosted.workbench.ownership_snapshot();
        assert_eq!(fetched.fetched_result_count, 1);
        assert_eq!(
            fetched.fetched_result_bytes,
            result.private_result.len() as u64
        );
        assert!(fetched.fetched_result_bytes > 0);
        peak_fetched_bytes = peak_fetched_bytes.max(fetched.fetched_result_bytes);
        hosted
            .workbench
            .accept_decoded_result(job_id, snapshot.result.unwrap())
            .unwrap();
        let claimed = hosted.workbench.ownership_snapshot();
        assert_eq!(
            (claimed.fetched_result_count, claimed.fetched_result_bytes),
            (0, 0)
        );
        assert!(hosted.workbench.fetch_result(job_id).unwrap().is_none());
        // A settled Job leaves the Window at once.
        assert_eq!(hosted.workbench.ownership_snapshot().jobs, 0);
        result.private_result
    };
    for offset in 0..120_u64 {
        let job = hosted
            .workbench
            .submit_job(
                "parquet.preview.v1",
                &FormatJobTarget::Session {
                    session_handle: session.clone(),
                },
                PrivateFormatPayload::new(
                    serde_json::to_vec(&serde_json::json!({
                        "request": { "scope": { "kind": "file" } }, "offset": offset, "limit": 10,
                    }))
                    .unwrap(),
                )
                .unwrap(),
                HostedPlugin::policy(),
            )
            .unwrap();
        let frame = claim(&job);
        let (header, schema, batches) = decode_frame(&frame);
        assert_eq!(header["offset"], offset);
        assert_eq!(header["total"], 6_000);
        assert_eq!(rows(&batches), 10);
        let trip = schema.index_of("trip_id").unwrap();
        let ids = batches[0]
            .column(trip)
            .as_any()
            .downcast_ref::<UInt64Array>()
            .unwrap();
        assert_eq!(ids.value(0), 10_000_000 + offset);
        if offset.is_multiple_of(20) {
            let job = hosted.submit_query(&session, "SELECT COUNT(*) AS n FROM data");
            latest_query_frame = claim(&job);
            let (_, _, batches) = decode_frame(&latest_query_frame);
            let counts = batches[0]
                .column(0)
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap();
            assert_eq!(counts.value(0), 6_000);
        }
    }
    hosted
        .workbench
        .release_session_reference(&session, SessionReferenceKind::File)
        .unwrap();
    hosted.connection.abort();
    let (_, _, batches) = decode_frame(&latest_query_frame);
    assert_eq!(
        batches[0]
            .column(0)
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap()
            .value(0),
        6_000
    );
    let final_account = hosted.workbench.ownership_snapshot();
    assert_eq!(final_account.fetched_result_bytes, 0);
    assert!(final_account.settlement_receipts <= 4_096);
    assert!(final_account.settlement_metadata_bytes <= 8 * 1024 * 1024);
    println!(
        "host-result-ownership: preview_jobs=120 query_jobs=6 peak_fetched_bytes={peak_fetched_bytes} final_fetched_bytes=0 receipts={} receipt_metadata_bytes={}",
        final_account.settlement_receipts, final_account.settlement_metadata_bytes
    );
}

#[cfg(all(feature = "plugin-parquet", feature = "query"))]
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

/// A metadata-table Query through the real Parquet adapter: a `COUNT(*)` is
/// answered from the table's row count (a placeholder row in its plan, no
/// scan), names the one table it read, and a narrow projection reads its
/// column. Once the opened file changes, a Query that reads only metadata
/// fails `sourceChanged` as any Query of the Session does.
#[cfg(all(feature = "plugin-parquet", feature = "query"))]
#[test]
fn parquet_metadata_queries_count_from_the_retained_rows_and_keep_the_revision() {
    use datafusion::arrow::array::Array;
    let directory = std::env::temp_dir().join(format!(
        "prisena-parquet-metadata-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("changing.parquet");
    std::fs::copy(demo_fixture(), &path).unwrap();
    let path = path.canonicalize().unwrap();
    let hosted = HostedPlugin::start("parquet");
    let (session, _) = hosted.open_file("parquet.open.v1", &path, b"{}").unwrap();

    let sql = "SELECT COUNT(*) AS n FROM pages";
    let claimed = hosted.claim_query(&session, sql);
    let (header, _, batches) = decode_frame(&claimed.frame);
    assert_eq!(header["tables"], serde_json::json!(["pages"]));
    let pages = batches[0]
        .column(0)
        .as_any()
        .downcast_ref::<datafusion::arrow::array::Int64Array>()
        .unwrap()
        .value(0);
    assert_eq!(pages, 888);
    let plan = serde_json::to_string(&claimed.plan_phases()).unwrap();
    assert!(plan.contains("PlaceholderRowExec"), "{plan}");
    assert!(!plan.contains("DataSourceExec"), "{plan}");

    let sql = "SELECT page, compressed_bytes FROM pages ORDER BY row_group, column, page LIMIT 3";
    let (header, schema, batches) = decode_frame(&hosted.query(&session, sql));
    assert_eq!(header["tables"], serde_json::json!(["pages"]));
    assert_eq!(rows(&batches), 3);
    assert_eq!(
        schema
            .fields()
            .iter()
            .map(|field| field.name().as_str())
            .collect::<Vec<_>>(),
        ["page", "compressed_bytes"]
    );

    std::fs::write(&path, b"no longer the opened Parquet file").unwrap();
    let changed = hosted.submit_query(&session, "SELECT COUNT(*) AS n FROM pages");
    let snapshot = hosted.wait_terminal(&changed);
    assert_eq!(state(&snapshot), JobState::Failed);
    assert_eq!(failure_code(&snapshot).as_deref(), Some("sourceChanged"));
    drop(hosted);
    std::fs::remove_dir_all(&directory).unwrap();
}

#[cfg(feature = "plugin-parquet")]
mod parquet_documents {
    use prisena_model::document::{
        Block, BlockTool, DocumentOutlineResultV1, DocumentPageResultV1, LinkTarget,
        OpenDocumentResultV1, OperationRef, Page, PageDescriptor, Value,
    };

    use super::*;

    fn open(hosted: &HostedPlugin) -> (String, OpenDocumentResultV1) {
        let (session, open) = hosted
            .open_file("parquet.open.v1", &demo_fixture(), b"{}")
            .unwrap();
        let result: OpenDocumentResultV1 = serde_json::from_slice(&open).unwrap();
        result.validate().unwrap();
        (session, result)
    }

    fn page(hosted: &HostedPlugin, session: &str, operation: &OperationRef, id: &str) -> Page {
        let result: DocumentPageResultV1 =
            serde_json::from_value(hosted.document_operation(session, operation)).unwrap();
        result.validate().unwrap();
        assert_eq!(
            result.page.id, id,
            "{} returns the page it was asked for",
            operation.function_id
        );
        result.page
    }

    fn open_descriptor(hosted: &HostedPlugin, session: &str, descriptor: &PageDescriptor) -> Page {
        page(hosted, session, &descriptor.load, &descriptor.id)
    }

    /// The first deferred-page link of a page whose id starts with `prefix`.
    fn link_to(page: &Page, prefix: &str) -> PageDescriptor {
        page.blocks
            .iter()
            .flat_map(|block| match block {
                Block::KeyValues { rows, .. } => {
                    rows.iter().map(|row| &row.value).collect::<Vec<_>>()
                }
                Block::Table { rows, .. } => rows.iter().flatten().collect(),
                _ => Vec::new(),
            })
            .find_map(|value| match value {
                Value::Link {
                    target: LinkTarget::DeferredPage { page },
                    ..
                } if page.id.starts_with(prefix) => Some(page.as_ref().clone()),
                _ => None,
            })
            .unwrap_or_else(|| panic!("{} links a {prefix} page", page.id))
    }

    fn rows_operation(page: &Page) -> OperationRef {
        page.blocks
            .iter()
            .find_map(|block| match block {
                Block::Rows { operation, .. } => Some(operation.clone()),
                _ => None,
            })
            .unwrap_or_else(|| panic!("{} has rows", page.id))
    }

    fn window(
        hosted: &HostedPlugin,
        session: &str,
        operation: &OperationRef,
        offset: u64,
        limit: u64,
    ) -> Vec<u8> {
        hosted
            .live_read(
                &format!("{}.v1", operation.function_id),
                session,
                serde_json::json!({ "request": operation.request, "offset": offset, "limit": limit }),
            )
            .unwrap_or_else(|snapshot| panic!("the rows window failed: {snapshot:?}"))
    }

    /// Open → Document → Row Groups → a Row Group → a Column Chunk → a Page →
    /// Page detail (the one live read of the walk) → rows at Row Group scope.
    #[test]
    fn parquet_document_walk_reaches_page_detail_and_row_group_rows_through_the_host_api() {
        let hosted = HostedPlugin::start("parquet");
        let (session, open) = open(&hosted);
        assert_eq!(open.overview.source_name, "prisena-demo.parquet");
        let pages = open
            .document
            .pages
            .iter()
            .map(|page| page.id.as_str())
            .collect::<Vec<_>>();
        assert_eq!(pages, ["overview", "schema", "row-groups"]);

        let listed = &open.document.pages[2];
        let row_groups = page(
            &hosted,
            &session,
            listed.load.as_ref().unwrap(),
            "row-groups",
        );
        let Some(Block::Table { total, offset, .. }) = row_groups
            .blocks
            .iter()
            .find(|block| matches!(block, Block::Table { .. }))
        else {
            panic!("the Row Groups page holds its window");
        };
        assert_eq!((*offset, *total), (Some(0), Some(12)));

        let row_group = open_descriptor(&hosted, &session, &link_to(&row_groups, "row-group:"));
        assert_eq!(row_group.id, "row-group:0");
        let column_chunk =
            open_descriptor(&hosted, &session, &link_to(&row_group, "column-chunk:"));
        assert_eq!(column_chunk.id, "column-chunk:0:0");
        let physical = open_descriptor(&hosted, &session, &link_to(&column_chunk, "page:"));
        assert_eq!(physical.id, "page:0:0:0");

        // Opening the Page read nothing. Its detail read (ADR-0160) is a live
        // read returning the same page, completed with its Page Detail.
        let read = physical
            .detail
            .clone()
            .expect("a Page names its detail read");
        assert!(hosted.live_reads.contains(&read.function_id));
        let detail = page(&hosted, &session, &read, "page:0:0:0");
        assert!(detail.detail.is_none());
        assert!(
            detail
                .blocks
                .iter()
                .any(|block| block.tool() == BlockTool::Physical)
        );
        assert!(
            detail
                .blocks
                .iter()
                .any(|block| matches!(block, Block::Bytes { .. }))
        );

        let (header, schema, batches) = decode_frame(&window(
            &hosted,
            &session,
            &rows_operation(&row_group),
            0,
            3,
        ));
        assert_eq!(header["schemaVersion"], "prisena-document-rows-v1");
        assert_eq!(header["retainedRows"], 3);
        assert_eq!(header["total"], 500);
        assert_eq!(rows(&batches), 3);
        assert_eq!(
            header["columns"].as_array().unwrap().len(),
            schema.fields().len()
        );
        assert_eq!(header["annotations"], serde_json::json!([]));
        // ADR-0175 leaves the scope's meaning in its title; a complete
        // Row Group window needs no repeated explanation or shortfall note.
        assert_eq!(header["notes"], serde_json::json!([]));
    }

    /// Open → Schema (a retained projection) → a leaf's field page → its
    /// Column Chunk page, and a group's field page, through the Host API.
    #[test]
    fn parquet_schema_catalog_and_field_pages_project_through_the_host_api() {
        let hosted = HostedPlugin::start("parquet");
        let (session, open) = open(&hosted);
        let listed = &open.document.pages[1];
        assert!(
            !hosted
                .live_reads
                .contains(&listed.load.as_ref().unwrap().function_id)
        );
        let schema = page(&hosted, &session, listed.load.as_ref().unwrap(), "schema");
        let Some(Block::TreeTable {
            columns,
            rows,
            total,
            ..
        }) = schema
            .blocks
            .iter()
            .find(|block| matches!(block, Block::TreeTable { .. }))
        else {
            panic!("the Schema page holds the Columns table");
        };
        assert_eq!(rows.len(), 19);
        assert_eq!(*total, None);
        let position = |id: &str| columns.iter().position(|column| column.id == id).unwrap();
        let borough = rows
            .iter()
            .find(|row| matches!(&row.cells[0], Value::Text { value, .. } if value == "borough"))
            .unwrap();
        assert_eq!(borough.cells[position("rowGroups")], Value::count(12));
        assert_eq!(borough.cells[position("levels")], Value::text("1 / 0"));
        let Some(LinkTarget::DeferredPage { page: descriptor }) = &borough.link else {
            panic!("a row opens its field page");
        };

        // The field page: one Column Chunk per Row Group, each linking on.
        let field = open_descriptor(&hosted, &session, descriptor);
        let Some(Block::Table {
            rows: chunks,
            total,
            ..
        }) = field
            .blocks
            .iter()
            .find(|block| matches!(block, Block::Table { .. }))
        else {
            panic!("a leaf's field page lists its Column Chunks");
        };
        assert_eq!((chunks.len(), *total), (12, Some(12)));
        let chunk = link_to(&field, "column-chunk:");
        assert_eq!(chunk.id, "column-chunk:0:10");
        let column_chunk = open_descriptor(&hosted, &session, &chunk);
        assert_eq!(column_chunk.title, "pickup_location.borough");
        assert_eq!(link_to(&field, "row-group:").id, "row-group:0");
        // Its Row Groups page through windows of the same projection.
        let window = page(
            &hosted,
            &session,
            &OperationRef::with_request(
                "parquet.schema",
                serde_json::json!({ "fieldPath": "pickup_location.borough", "offset": 10, "limit": 5 }),
            ),
            &descriptor.id,
        );
        let Some(Block::Table {
            rows,
            offset,
            previous,
            more,
            ..
        }) = window
            .blocks
            .iter()
            .find(|block| matches!(block, Block::Table { .. }))
        else {
            panic!("the window is a table");
        };
        assert_eq!((rows.len(), *offset), (2, Some(10)));
        assert!(more.is_none() && previous.is_some());

        // A group's page lists its Members.
        let group = rows_link_free_group(&hosted, &session, &schema);
        assert!(group.blocks.iter().any(|block| matches!(block,
            Block::TreeTable { title: Some(title), rows, .. } if title == "Members" && rows.len() == 2)));

        // A window names a field; a window of the Schema page itself does not exist.
        let refused = hosted.workbench.project_retained(
            "parquet.schema.v1",
            &session,
            PrivateFormatPayload::new(br#"{"offset":5}"#.to_vec()).unwrap(),
        );
        assert!(refused.is_err());
    }

    /// The field page of `pickup_location`, opened from its Schema row.
    fn rows_link_free_group(hosted: &HostedPlugin, session: &str, schema: &Page) -> Page {
        let Some(Block::TreeTable { rows, .. }) = schema
            .blocks
            .iter()
            .find(|block| matches!(block, Block::TreeTable { .. }))
        else {
            panic!("the Schema page holds the Columns table");
        };
        let row = rows
            .iter()
            .find(|row| matches!(&row.cells[0], Value::Text { value, .. } if value == "pickup_location"))
            .unwrap();
        let Some(LinkTarget::DeferredPage { page }) = &row.link else {
            panic!("a group row opens its field page");
        };
        open_descriptor(hosted, session, page)
    }

    #[test]
    fn parquet_rows_windows_annotate_row_and_page_ownership() {
        let hosted = HostedPlugin::start("parquet");
        let (session, _) = open(&hosted);
        let file = serde_json::json!({ "kind": "file" });
        let (header, _, batches) = decode_frame(&hosted.preview(&session, file, 495, 10));
        assert_eq!(header["schemaVersion"], "prisena-document-rows-v1");
        assert_eq!(
            (header["offset"].as_u64(), header["total"].as_u64()),
            (Some(495), Some(6_000))
        );
        assert_eq!(rows(&batches), 10);
        assert_eq!(header["annotations"][0]["id"], "rowGroup");
        // Each Row Group ordinal the window holds opens its Row Group page.
        assert_eq!(
            header["annotations"][0]["targets"]
                .as_array()
                .unwrap()
                .iter()
                .map(|target| (
                    target["value"].as_u64().unwrap(),
                    target["page"]["id"].as_str().unwrap()
                ))
                .collect::<Vec<_>>(),
            [(0, "row-group:0"), (1, "row-group:1")]
        );
        assert_eq!(
            header["annotations"][0]["values"],
            serde_json::json!([0, 0, 0, 0, 0, 1, 1, 1, 1, 1])
        );

        let chunk = serde_json::json!({ "kind": "columnChunk", "rowGroup": 0, "column": 0 });
        let (header, _, _) = decode_frame(&hosted.preview(&session, chunk, 0, 5));
        let ids = header["annotations"]
            .as_array()
            .unwrap()
            .iter()
            .map(|annotation| annotation["id"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>();
        assert_eq!(ids, ["page", "columnChunkRow", "pageRow"]);
        // Each names the level its values count in.
        assert_eq!(
            header["annotations"]
                .as_array()
                .unwrap()
                .iter()
                .map(|annotation| annotation["icon"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["page", "columnChunk", "range"]
        );
        // A Column Chunk's rows are its values in order.
        assert_eq!(
            header["annotations"][1]["values"],
            serde_json::json!([0, 1, 2, 3, 4])
        );

        // A Dictionary Page holds no logical rows: its window says why.
        let dictionary =
            serde_json::json!({ "kind": "page", "rowGroup": 0, "column": 0, "page": 0 });
        let (header, schema, batches) = decode_frame(&hosted.preview(&session, dictionary, 0, 5));
        if header["retainedRows"] == 0 && schema.fields().is_empty() {
            assert!(batches.iter().all(|batch| batch.num_rows() == 0));
            assert!(
                !header["unavailable"]["message"]
                    .as_str()
                    .unwrap()
                    .is_empty()
            );
            assert!(header["unavailable"]["code"].is_string());
        }
    }

    #[test]
    fn parquet_outline_lists_row_groups_column_chunks_and_pages_lazily() {
        let hosted = HostedPlugin::start("parquet");
        let (session, open) = open(&hosted);
        let row_groups = open.document.outline[0]
            .children
            .iter()
            .find(|node| node.id == "row-groups")
            .unwrap();
        let listing = |operation: &OperationRef| -> DocumentOutlineResultV1 {
            let result: DocumentOutlineResultV1 =
                serde_json::from_value(hosted.document_operation(&session, operation)).unwrap();
            result.validate().unwrap();
            result
        };
        let groups = listing(row_groups.more.as_ref().unwrap());
        assert_eq!(groups.nodes.len(), 12);
        assert!(groups.more.is_none());
        let first = &groups.nodes[0];
        assert_eq!(first.deferred_page.as_ref().unwrap().id, "row-group:0");
        let columns = listing(first.more.as_ref().unwrap());
        let chunk = &columns.nodes[0];
        assert_eq!(chunk.deferred_page.as_ref().unwrap().id, "column-chunk:0:0");
        let pages = listing(chunk.more.as_ref().unwrap());
        assert_eq!(
            pages.nodes[0].deferred_page.as_ref().unwrap().id,
            "page:0:0:0"
        );
        let schema = open.document.outline[0]
            .children
            .iter()
            .find(|node| node.id == "schema")
            .unwrap();
        assert!(!listing(schema.more.as_ref().unwrap()).nodes.is_empty());
    }

    #[test]
    fn parquet_quick_look_accounts_project_from_the_retained_session() {
        let hosted = HostedPlugin::start("parquet");
        let (session, open) = open(&hosted);
        let Some(Block::Custom { payload, .. }) = open.document.pages[0]
            .blocks
            .iter()
            .find(|block| matches!(block, Block::Custom { .. }))
        else {
            panic!("the landing page holds the Quick Look block");
        };
        let account = hosted.project(
            "parquet.quick-look.v1",
            &session,
            &serde_json::to_vec(
                &serde_json::json!({ "subject": payload["subject"], "detail": "folded" }),
            )
            .unwrap(),
        );
        assert_eq!(account["subject"], serde_json::json!({ "kind": "target" }));
        assert_eq!(account["coverage"]["kind"], "complete");
        assert!(!account["rows"].as_array().unwrap().is_empty());
    }

    #[test]
    fn parquet_projections_refuse_conflicting_requests() {
        let hosted = HostedPlugin::start("parquet");
        let (session, _) = open(&hosted);
        let refused = hosted.workbench.project_retained(
            "parquet.pages.v1",
            &session,
            PrivateFormatPayload::new(
                br#"{"rowGroup":0,"column":0,"page":0,"outline":true}"#.to_vec(),
            )
            .unwrap(),
        );
        assert!(refused.is_err());
        let unknown = hosted.workbench.project_retained(
            "parquet.column-chunks.v1",
            &session,
            PrivateFormatPayload::new(br#"{"rowGroup":99}"#.to_vec()).unwrap(),
        );
        assert!(unknown.is_err());
    }
}

#[cfg(all(
    feature = "plugin-parquet",
    feature = "query",
    feature = "query-test-controls"
))]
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

#[cfg(all(
    feature = "plugin-parquet",
    feature = "query",
    not(feature = "query-test-controls")
))]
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

/// The Browser Mock's Run that fails part way through its execution: a
/// division by zero for trips from 10,003,000 on, which the engine meets
/// while it aggregates. It leaves its plan phases and the metrics kept up to
/// the failure (Capture Outcome `partial`), and no Results.
#[cfg(feature = "plugin-parquet")]
const BROWSER_MOCK_PARTIAL_QUERY: &str = "SELECT pickup_location.borough AS borough, \
     count(*) AS trips, \
     sum(CASE WHEN trip_id >= 10003000 THEN vendor_id / (vendor_id - vendor_id) \
     ELSE vendor_id END) AS vendor_check \
     FROM data \
     GROUP BY 1 \
     ORDER BY trips DESC";

/// The Browser Mock's Run whose metrics are not kept: one grouped branch
/// per two hours of the day, run on the Settings' most target partitions,
/// where each branch repartitions its groups 64 ways (64 × 64 send times
/// alone). Its observations exceed the smallest per-Run metrics budget the
/// Settings allow, so it keeps none (Capture Outcome `notKept`,
/// `exceedsBudget`) while its Results and plan phases are kept.
#[cfg(feature = "plugin-parquet")]
fn browser_mock_not_kept_query() -> String {
    let branches = (0..24)
        .step_by(2)
        .map(|hour| {
            format!(
                "SELECT {hour} AS from_hour, vendor_id, count(*) AS trips FROM data \
                 WHERE date_part('hour', pickup_at) IN ({hour}, {}) GROUP BY vendor_id",
                hour + 1
            )
        })
        .collect::<Vec<_>>();
    format!(
        "{} ORDER BY from_hour, vendor_id",
        branches.join(" UNION ALL ")
    )
}

/// The two other statements of a recording, each Run for a Capture Outcome
/// the recorded statement's two Runs cannot show (`RecordedQuery::partial`
/// and `not_kept`).
struct OutcomeStatements {
    /// Fails part way through its execution.
    partial: &'static str,
    /// Exceeds the smallest per-Run metrics budget at `partitions` target
    /// partitions.
    not_kept: String,
    partitions: i64,
}

/// Re-record the Browser Mock's fixtures under `test-data/mock/documents/`
/// from the real plugins compiled into this test build, through the same
/// Host API path as the tests above. Run explicitly after a framing, header
/// or document change; each compiled plugin re-records only its own
/// fixtures, so a build of one plugin leaves the others' files untouched:
///
/// ```sh
/// cargo test -p prisena-default-worker --lib --no-default-features \
///   --features plugin-parquet,query record_browser_mock_payloads -- --ignored
/// cargo test -p prisena-default-worker --lib --no-default-features \
///   --features plugin-csv,query record_browser_mock_payloads -- --ignored
/// cargo test -p prisena-default-worker --lib --no-default-features \
///   --features plugin-avro,query record_browser_mock_payloads -- --ignored
/// cargo test -p prisena-default-worker --lib --no-default-features \
///   --features plugin-iceberg record_browser_mock_payloads -- --ignored
/// cargo test -p prisena-default-worker --lib --no-default-features \
///   --features plugin-delta,query record_browser_mock_payloads -- --ignored
/// cargo test -p prisena-default-worker --lib --no-default-features \
///   --features plugin-hudi,query record_browser_mock_payloads -- --ignored
/// cargo test -p prisena-default-worker --lib --no-default-features \
///   --features plugin-paimon,query record_browser_mock_payloads -- --ignored
/// cargo test -p prisena-default-worker --lib --no-default-features \
///   --features plugin-duckdb,query record_browser_mock_payloads -- --ignored
/// ```
#[cfg(any(
    feature = "plugin-parquet",
    feature = "plugin-csv",
    feature = "plugin-orc",
    feature = "plugin-avro",
    feature = "plugin-delta",
    feature = "plugin-hudi",
    feature = "plugin-iceberg",
    feature = "plugin-paimon",
    all(feature = "plugin-duckdb", target_os = "macos")
))]
#[test]
#[ignore = "writes test-data/mock; run explicitly to re-record the Browser Mock fixtures"]
fn record_browser_mock_payloads() {
    #[cfg(feature = "plugin-parquet")]
    if std::env::var("PRISENA_RECORD_FAILED_OPEN_ONLY").as_deref() == Ok("1") {
        spawned_worker::record_failed_open();
        return;
    }
    // Refresh the supplemental captured-copy Document without rewriting the
    // existing local-source crawl or its timing-dependent Query recordings.
    #[cfg(feature = "plugin-parquet")]
    if std::env::var("PRISENA_RECORD_CAPTURED_COPY_ONLY").as_deref() == Ok("1") {
        captured_copy_documents::record_open();
        return;
    }
    #[cfg(all(feature = "plugin-duckdb", target_os = "macos"))]
    {
        use datafusion::arrow::array::{Array, Float64Array, Int64Array, StringArray};
        use prisena_model::document::{
            Block, DocumentPageResultV1, LinkTarget, OperationRef, Value,
        };

        const QUERY: &str = r#"SELECT c."id" AS "编号", p."label", c."note", d."value"
FROM "main"."子""δ" AS c
JOIN "main"."parent" AS p ON c."a" = p."a" AND c."b" = p."b"
LEFT JOIN "模式""catalog"."data" AS d ON c."id" = d."id"
ORDER BY c."id";
"#;
        record_document_payloads(
            "duckdb",
            "duckdb.open.v1",
            "duckdb-metadata-small.duckdb",
            QUERY,
            None, // One statement only, in the existing collect/off profiles.
            |recorder| {
                assert!(
                    recorder.hosted.describes_function("duckdb.query"),
                    "record DuckDB with feature query"
                );
                // This fixed input declares four relations. The generic crawl
                // follows only the first pair of inventory links; visit each
                // actual table Page once, without guessing which is a view.
                let mut views = 0;
                for ordinal in 0..4 {
                    let operation = OperationRef::with_request(
                        "duckdb.catalog",
                        serde_json::json!({"section":"table","table":ordinal}),
                    );
                    recorder.project(&operation);
                    let file = recorder
                        .projections
                        .iter()
                        .find(|entry| {
                            entry.function_id == operation.function_id
                                && entry.request == operation.request
                        })
                        .expect("the actual relation projection was recorded")
                        .file
                        .clone();
                    let result: DocumentPageResultV1 = serde_json::from_slice(
                        &std::fs::read(recorder.directory.join(file)).unwrap(),
                    )
                    .unwrap();
                    result.validate().unwrap();
                    assert_eq!(result.page.id, format!("table-{ordinal}"));
                    let view = result.page.blocks.iter().any(|block| {
                        match block {
                        Block::KeyValues { rows, .. } => rows.iter().any(|row| row.label == "Kind"
                            && matches!(&row.value, Value::Text { value, .. } if value == "View")),
                        _ => false,
                    }
                    });
                    if view {
                        views += 1;
                        assert!(
                            !result
                                .page
                                .blocks
                                .iter()
                                .any(|block| matches!(block, Block::Rows { .. }))
                        );
                        assert!(!result.page.actions.iter().any(|action| matches!(
                            action,
                            Value::Link {
                                target: LinkTarget::Rows { .. },
                                ..
                            }
                        )));
                    }
                    // Only real eligible Pages expose a Rows block. Repeated
                    // navigation is deduplicated by the existing recorder.
                    recorder.page(&result.page);
                }
                assert_eq!(views, 1);
                assert_eq!(
                    recorder
                        .projections
                        .iter()
                        .filter(|entry| entry.function_id == "duckdb.catalog"
                            && entry.request["section"] == "table")
                        .count(),
                    4
                );
                assert_eq!(recorder.rows.len(), 3);
                assert!(
                    recorder
                        .rows
                        .iter()
                        .all(|entry| entry.function_id == "duckdb.preview")
                );
            },
        );
        let directory =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../test-data/mock/documents/duckdb");
        let open: prisena_model::document::OpenDocumentResultV1 =
            serde_json::from_slice(&std::fs::read(directory.join("open.json")).unwrap()).unwrap();
        open.validate().unwrap();
        let hints = open
            .overview
            .query_catalog
            .as_ref()
            .expect("real eligible catalog hints");
        hints.validate().unwrap();
        assert_eq!(hints.tables.len(), 3);
        let expected_tables: std::collections::BTreeSet<_> = [
            ("main".to_owned(), "parent".to_owned()),
            ("main".to_owned(), "子\"δ".to_owned()),
            ("模式\"catalog".to_owned(), "data".to_owned()),
        ]
        .into();
        assert_eq!(
            hints
                .tables
                .iter()
                .map(|table| (table.relation.schema.clone(), table.relation.table.clone()))
                .collect::<std::collections::BTreeSet<_>>(),
            expected_tables
        );
        // Assert the actual retained Query bytes, not a fabricated preview or
        // second statement. The same JOIN ran once per existing metrics mode.
        for file in ["query-run.bin", "query-off-run.bin"] {
            let frame = std::fs::read(directory.join(file)).unwrap();
            let (header, _, batches) = decode_frame(&frame);
            assert_eq!(header["sql"], QUERY);
            assert_eq!(header["targetRevision"], open.overview.source_revision);
            assert_eq!(rows(&batches), 3);
            let actual_tables = header["tables"]
                .as_array()
                .unwrap()
                .iter()
                .map(|value| value.as_str().unwrap().to_owned())
                .collect::<std::collections::BTreeSet<_>>();
            let expected_display: std::collections::BTreeSet<_> = [
                r#""main"."parent""#.to_owned(),
                r#""main"."子""δ""#.to_owned(),
                r#""模式""catalog"."data""#.to_owned(),
            ]
            .into();
            assert_eq!(actual_tables, expected_display);
            let mut actual = std::collections::BTreeMap::new();
            for batch in &batches {
                let ids = batch
                    .column_by_name("编号")
                    .unwrap()
                    .as_any()
                    .downcast_ref::<Int64Array>()
                    .unwrap();
                let labels = batch
                    .column_by_name("label")
                    .unwrap()
                    .as_any()
                    .downcast_ref::<StringArray>()
                    .unwrap();
                let notes = batch
                    .column_by_name("note")
                    .unwrap()
                    .as_any()
                    .downcast_ref::<StringArray>()
                    .unwrap();
                let values = batch
                    .column_by_name("value")
                    .unwrap()
                    .as_any()
                    .downcast_ref::<Float64Array>()
                    .unwrap();
                for row in 0..batch.num_rows() {
                    assert!(ids.is_valid(row) && labels.is_valid(row) && notes.is_valid(row));
                    assert!(
                        actual
                            .insert(
                                ids.value(row),
                                (
                                    labels.value(row).to_owned(),
                                    notes.value(row).to_owned(),
                                    (!values.is_null(row)).then(|| values.value(row).to_bits())
                                )
                            )
                            .is_none()
                    );
                }
            }
            let expected: std::collections::BTreeMap<_, _> = [
                (
                    1_i64,
                    (
                        "one".to_owned(),
                        "child".to_owned(),
                        Some(1.5_f64.to_bits()),
                    ),
                ),
                (
                    2,
                    (
                        "two".to_owned(),
                        "child".to_owned(),
                        Some((-2.0_f64).to_bits()),
                    ),
                ),
                (3, ("parent".to_owned(), "child".to_owned(), None)),
            ]
            .into();
            assert_eq!(actual, expected);
        }
    }
    #[cfg(feature = "plugin-hudi")]
    {
        let hosted = HostedPlugin::start("hudi");
        let root = hudi_documents::cow_recording_root();
        let (session, open) = hosted
            .open_table_root("hudi.open.v1", &root, b"{}")
            .unwrap();
        record_open_document_payloads(
            &hosted,
            "hudi",
            hudi_documents::COW_RECORDING_SOURCE,
            ("hudi.open.v1", session, open),
            r#"SELECT id, name, "isActive", "longField", "doubleField" FROM data ORDER BY id"#,
            None,
            |_| {},
        );
    }
    #[cfg(feature = "plugin-paimon")]
    {
        let root = neutral_recording_root("paimon-standard-v1-append");
        copy_recording_tree(&fixture("paimon-standard-v1/append"), &root);
        let hosted = HostedPlugin::start("paimon");
        let (session, open) = hosted
            .open_table_root("paimon.open.v1", &root.canonicalize().unwrap(), b"{}")
            .unwrap();
        record_open_document_payloads(
            &hosted,
            "paimon",
            "test-data/paimon-standard-v1/append",
            ("paimon.open.v1", session, open),
            "SELECT id, value FROM data ORDER BY id",
            None,
            |_| {},
        );
    }
    #[cfg(feature = "plugin-iceberg")]
    {
        let (root, metadata) = iceberg_documents::recording();
        let hosted = HostedPlugin::start("iceberg");
        let (session, open) =
            iceberg_documents::open_payload(&hosted, &root, Some(&metadata), "record-iceberg")
                .unwrap();
        record_open_document_payloads(
            &hosted,
            "iceberg",
            &format!("test-data/{}", iceberg_documents::FIXTURE_NAME),
            ("iceberg.open.v1", session, open),
            "",
            None,
            |recorder| {
                // The bounded crawl records the exact section/offset requests
                // declared by the real Document. Also retain real replies to
                // each Function's default request, including captured raw JSON.
                for function in [
                    "iceberg.schema",
                    "iceberg.snapshots",
                    "iceberg.metadata",
                    "iceberg.history",
                    "iceberg.raw",
                ] {
                    if let Some(value) =
                        recorder.project(&prisena_model::document::OperationRef::with_request(
                            function,
                            serde_json::json!({}),
                        ))
                    {
                        let result: prisena_model::document::DocumentPageResultV1 =
                            serde_json::from_value(value).unwrap();
                        result.validate().unwrap();
                        recorder.page(&result.page);
                    }
                }
            },
        );
    }
    #[cfg(feature = "plugin-delta")]
    {
        let source = delta_documents::ordinary_recording();
        let hosted = HostedPlugin::start("delta");
        let (session, open) =
            delta_documents::open_table(&hosted, &source.root, "record-delta", b"{}").unwrap();
        record_open_document_payloads(
            &hosted,
            "delta",
            &format!("test-data/{}", delta_documents::ORDINARY_RECORDING_NAME),
            ("delta.open.v1", session, open),
            "SELECT region, count(*) AS rows, sum(id) AS ids FROM data GROUP BY region ORDER BY region",
            None,
            |recorder| {
                // The tombstone listing beyond the bounded navigation crawl.
                if let Some(value) =
                    recorder.project(&prisena_model::document::OperationRef::with_request(
                        "delta.state",
                        serde_json::json!({"section":"tombstones"}),
                    ))
                {
                    let result: prisena_model::document::DocumentPageResultV1 =
                        serde_json::from_value(value).unwrap();
                    result.validate().unwrap();
                    recorder.page(&result.page);
                }
            },
        );
    }
    #[cfg(feature = "plugin-avro")]
    record_document_payloads(
        "avro",
        "avro.open.v1",
        "avro-demo-v1.avro",
        "SELECT * FROM data LIMIT 10",
        None,
        |recorder| {
            // A completed detail embeds its first byte windows. Also record
            // the actual lazy reads so the full-bleed Bytes route can request
            // either original framing or the derived decoded payload.
            for block in [0, 1] {
                for view in ["stored", "decoded"] {
                    recorder.project(&prisena_model::document::OperationRef::with_request(
                        "avro.block-bytes",
                        serde_json::json!({"request":{"block":block,"view":view},"window":0}),
                    ));
                }
            }
        },
    );
    #[cfg(feature = "plugin-orc")]
    record_document_payloads(
        "orc",
        "orc.open.v1",
        "orc-index-v1.orc",
        "SELECT * FROM data LIMIT 100",
        None,
        |recorder| {
            // The bounded crawl follows two inventory links. This fixture's
            // other two Streams are UTF-8 Bloom and DATA; record those real
            // pages and their live windows explicitly as well.
            for stream in [2, 3] {
                let operation = prisena_model::document::OperationRef::with_request(
                    "orc.streams",
                    serde_json::json!({ "stripe": 0, "stream": stream }),
                );
                if let Some(value) = recorder.project(&operation) {
                    let result: prisena_model::document::DocumentPageResultV1 =
                        serde_json::from_value(value).unwrap();
                    recorder.page(&result.page);
                }
            }
        },
    );
    #[cfg(feature = "plugin-parquet")]
    record_document_payloads(
        "parquet",
        "parquet.open.v1",
        "prisena-demo.parquet",
        BROWSER_MOCK_QUERY,
        Some(OutcomeStatements {
            partial: BROWSER_MOCK_PARTIAL_QUERY,
            not_kept: browser_mock_not_kept_query(),
            partitions: 64,
        }),
        |recorder| {
            // The Quick Look block's renderer projects accounts itself: the
            // target and the first Row Group and Column Chunk, in both states.
            for subject in [
                serde_json::json!({ "kind": "target" }),
                serde_json::json!({ "kind": "parquetRowGroup", "rowGroup": 0 }),
                serde_json::json!({ "kind": "parquetColumnChunk", "rowGroup": 0, "column": 0 }),
            ] {
                for detail in ["folded", "all"] {
                    recorder.project(&prisena_model::document::OperationRef::with_request(
                        "parquet.quick-look",
                        serde_json::json!({ "subject": subject, "detail": detail }),
                    ));
                }
            }
        },
    );
    #[cfg(feature = "plugin-csv")]
    record_document_payloads(
        "csv",
        "csv.open.v1",
        "csv-standard-v1.csv",
        "SELECT * FROM data LIMIT 100",
        None,
        |_| {},
    );
    #[cfg(feature = "plugin-parquet")]
    captured_copy_documents::record_open();
}

/// The modification time every recorded copy carries: 2026-08-08T03:35:04.240Z.
const RECORDED_MODIFIED_MILLIS: u64 = 1_786_160_104_240;
/// Deferred pages one recording follows beyond the ones a document lists.
const RECORDED_PAGES: usize = 40;
/// Rows links one recording reads, beside every `rows` block's window.
const RECORDED_ROWS_LINKS: usize = 4;

/// A bounded crawl of one document plugin's Session through the Host API:
/// every operation it records is written once, as the Worker returned it,
/// and named in `index.json`.
struct DocumentRecorder<'a> {
    hosted: &'a HostedPlugin,
    session: String,
    directory: PathBuf,
    recorded: std::collections::BTreeSet<String>,
    projections: Vec<prisena_model::browser_mock::RecordedOperation>,
    rows: Vec<prisena_model::browser_mock::RecordedRows>,
    pages: usize,
    rows_links: usize,
}

impl DocumentRecorder<'_> {
    fn key(operation: &prisena_model::document::OperationRef) -> String {
        format!("{}{}", operation.function_id, operation.request)
    }

    fn file(&self, prefix: &str, extension: &str) -> String {
        format!(
            "{prefix}-{:03}.{extension}",
            self.projections.len() + self.rows.len()
        )
    }

    /// Record one operation's JSON once; `None` when it was recorded before.
    fn project(
        &mut self,
        operation: &prisena_model::document::OperationRef,
    ) -> Option<serde_json::Value> {
        if !self.recorded.insert(Self::key(operation)) {
            return None;
        }
        let value = self.hosted.document_operation(&self.session, operation);
        let file = self.file("projection", "json");
        std::fs::write(
            self.directory.join(&file),
            serde_json::to_vec(&value).unwrap(),
        )
        .unwrap();
        self.projections
            .push(prisena_model::browser_mock::RecordedOperation {
                function_id: operation.function_id.clone(),
                request: operation.request.clone(),
                file,
            });
        Some(value)
    }

    /// Record the first window of one live read once.
    fn rows(&mut self, operation: &prisena_model::document::OperationRef) {
        if !self
            .recorded
            .insert(format!("rows:{}", Self::key(operation)))
        {
            return;
        }
        let request = serde_json::json!({ "request": operation.request, "offset": 0, "limit": 50 });
        let frame = self
            .hosted
            .live_read(
                &format!("{}.v1", operation.function_id),
                &self.session,
                request,
            )
            .unwrap();
        let (header, _, _) = decode_frame(&frame);
        assert_eq!(header["schemaVersion"], "prisena-document-rows-v1");
        let file = self.file("rows", "bin");
        std::fs::write(self.directory.join(&file), &frame).unwrap();
        self.rows.push(prisena_model::browser_mock::RecordedRows {
            function_id: operation.function_id.clone(),
            request: operation.request.clone(),
            offset: 0,
            limit: 50,
            file,
        });
    }

    /// Record one page and what it leads to: its detail read and the page
    /// that completes, its rows windows, the next window of its tables, the
    /// first two deferred pages each table column links, the first two each
    /// tree links, the first two rows of each tree-table and its first group,
    /// every deferred page its facts link, and a few rows links.
    fn page(&mut self, page: &prisena_model::document::Page) {
        use prisena_model::document::{Block, LinkTarget, TreeNode, Value};
        fn tree_links<'a>(node: &'a TreeNode, found: &mut Vec<&'a Value>) {
            found.extend(node.value.iter());
            node.children
                .iter()
                .for_each(|child| tree_links(child, found));
        }
        // A detail read (ADR-0160) returns this same page, completed and
        // naming no detail read of its own.
        if let Some(detail) = &page.detail
            && let Some(value) = self.project(detail)
        {
            let result: prisena_model::document::DocumentPageResultV1 =
                serde_json::from_value(value).unwrap();
            result.validate().unwrap();
            assert_eq!(result.page.id, page.id);
            assert!(result.page.detail.is_none());
            self.page(&result.page);
        }
        // Page actions are navigation too (for example a Stream's index
        // entries). Follow the same bounded pair as an inventory's links.
        let mut follow = page
            .actions
            .iter()
            .filter_map(|value| match value {
                Value::Link {
                    target: LinkTarget::DeferredPage { page },
                    ..
                } => Some(page.clone()),
                _ => None,
            })
            .take(2)
            .collect::<Vec<_>>();
        for block in &page.blocks {
            let values: Vec<&Value> = match block {
                Block::Rows { operation, .. } => {
                    self.rows(operation);
                    Vec::new()
                }
                Block::Bytes { views, .. } => {
                    // A retained page may defer even its first byte window.
                    // Record that live read verbatim so the Browser Mock can
                    // show it without manufacturing bytes or source reads.
                    for view in views {
                        if view.length != 0
                            && view.first_window.is_none()
                            && let Some(read) = &view.read
                        {
                            self.project(&prisena_model::document::OperationRef::with_request(
                                &read.function_id,
                                serde_json::json!({ "request": read.request, "window": 0 }),
                            ));
                        }
                    }
                    Vec::new()
                }
                Block::Table { rows, more, .. } => {
                    if let Some(more) = more {
                        self.project(more);
                    }
                    // The first two rows' pages of each column that links,
                    // so a second link column (a held file's footer) does
                    // not crowd out the second row.
                    let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
                    for column in 0..columns {
                        follow.extend(
                            rows.iter()
                                .filter_map(|row| match row.get(column) {
                                    Some(Value::Link {
                                        target: LinkTarget::DeferredPage { page },
                                        ..
                                    }) => Some(page.clone()),
                                    _ => None,
                                })
                                .take(2),
                        );
                    }
                    rows.iter().flatten().collect::<Vec<_>>()
                }
                Block::Tree { root, .. } => {
                    let mut values = Vec::new();
                    tree_links(root, &mut values);
                    follow.extend(
                        values
                            .iter()
                            .filter_map(|value| match value {
                                Value::Link {
                                    target: LinkTarget::DeferredPage { page },
                                    ..
                                } => Some(page.clone()),
                                _ => None,
                            })
                            .take(2),
                    );
                    values
                }
                Block::TreeTable { rows, .. } => {
                    let page_of = |row: &prisena_model::document::TreeTableRow| match &row.link {
                        Some(LinkTarget::DeferredPage { page }) => Some(page.clone()),
                        _ => None,
                    };
                    let mut chosen = rows.iter().filter_map(page_of).take(2).collect::<Vec<_>>();
                    let group = rows
                        .iter()
                        .find(|row| {
                            rows.iter()
                                .any(|child| child.parent_id.as_deref() == Some(row.id.as_str()))
                        })
                        .and_then(page_of);
                    if let Some(group) = group
                        && !chosen.contains(&group)
                    {
                        chosen.push(group);
                    }
                    follow.extend(chosen);
                    rows.iter().flat_map(|row| &row.cells).collect()
                }
                Block::KeyValues { rows, .. } => {
                    let values = rows.iter().map(|row| &row.value).collect::<Vec<_>>();
                    follow.extend(values.iter().filter_map(|value| match value {
                        Value::Link {
                            target: LinkTarget::DeferredPage { page },
                            ..
                        } => Some(page.clone()),
                        _ => None,
                    }));
                    values
                }
                _ => Vec::new(),
            };
            for value in values {
                if let Value::Link {
                    target: LinkTarget::Rows { operation },
                    ..
                } = value
                    && self.rows_links < RECORDED_ROWS_LINKS
                    && !self
                        .recorded
                        .contains(&format!("rows:{}", Self::key(operation)))
                {
                    self.rows_links += 1;
                    self.rows(operation);
                }
            }
        }
        for descriptor in follow {
            if self.pages >= RECORDED_PAGES {
                break;
            }
            if let Some(value) = self.project(&descriptor.load) {
                self.pages += 1;
                let result: prisena_model::document::DocumentPageResultV1 =
                    serde_json::from_value(value).unwrap();
                result.validate().unwrap();
                self.page(&result.page);
            }
        }
    }

    /// Record the first window of lazily listed Outline children, and the
    /// first listed node's own children, three levels deep.
    fn outline(&mut self, nodes: &[prisena_model::document::OutlineNode], depth: usize) {
        if depth == 0 {
            return;
        }
        for node in nodes {
            if let Some(more) = &node.more
                && let Some(value) = self.project(more)
            {
                let result: prisena_model::document::DocumentOutlineResultV1 =
                    serde_json::from_value(value).unwrap();
                result.validate().unwrap();
                self.outline(&result.nodes[..result.nodes.len().min(1)], depth - 1);
            }
            self.outline(&node.children, depth);
        }
    }
}

/// Record one document plugin's Browser Mock fixtures under
/// `test-data/mock/documents/<plugin>/`: its Open result, every page its
/// document lists and a bounded crawl of the deferred pages they link, the
/// first window of every `rows` block met on the way, the first windows of
/// its lazily listed Outline children, whatever `extra` records for its
/// custom blocks and, for a plugin with Query, two Runs of `query` and a Run
/// of each of the `outcomes` statements, each exactly as the Worker returned
/// it, plus an `index.json` naming them. The Browser Mock replays them
/// through the same decoders as native results.
fn record_document_payloads(
    plugin_id: &str,
    open_operation: &str,
    source: &str,
    query: &str,
    outcomes: Option<OutcomeStatements>,
    extra: impl FnOnce(&mut DocumentRecorder<'_>),
) {
    let hosted = HostedPlugin::start(plugin_id);
    // Record from a copy at a neutral location so no checkout path enters a
    // tracked fixture. The copy keeps the fixture's bytes but not its mtime:
    // the Source Revision hashes the modification time, and a checkout's is
    // whenever it was checked out, so a fixed one keeps a recording the same
    // wherever it is made.
    let neutral = PathBuf::from("/tmp/prisena-browser-mock");
    std::fs::create_dir_all(&neutral).unwrap();
    let copy = neutral.join(source);
    std::fs::copy(fixture(source), &copy).unwrap();
    let modified =
        std::time::UNIX_EPOCH + std::time::Duration::from_millis(RECORDED_MODIFIED_MILLIS);
    std::fs::File::options()
        .write(true)
        .open(&copy)
        .unwrap()
        .set_modified(modified)
        .unwrap();
    let (session, open) = hosted
        .open_file(open_operation, &copy.canonicalize().unwrap(), b"{}")
        .unwrap();
    record_open_document_payloads(
        &hosted,
        plugin_id,
        &format!("test-data/{source}"),
        (open_operation, session, open),
        query,
        outcomes,
        extra,
    );
}

/// A fresh directory at the neutral recording location, so no checkout path
/// enters a tracked recording of a directory target.
#[cfg(any(feature = "plugin-paimon", feature = "plugin-hudi"))]
fn neutral_recording_root(name: &str) -> PathBuf {
    let root = PathBuf::from("/tmp/prisena-browser-mock").join(name);
    if root.exists() {
        std::fs::remove_dir_all(&root).unwrap();
    }
    std::fs::create_dir_all(&root).unwrap();
    root
}

/// Copy a tracked directory fixture to its neutral recording root, each file
/// with the fixed modification time `record_document_payloads` gives a file.
#[cfg(any(feature = "plugin-paimon", feature = "plugin-hudi"))]
fn copy_recording_tree(source: &std::path::Path, target: &std::path::Path) {
    for entry in std::fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let kind = entry.file_type().unwrap();
        let destination = target.join(entry.file_name());
        if kind.is_dir() {
            std::fs::create_dir_all(&destination).unwrap();
            copy_recording_tree(&entry.path(), &destination);
        } else {
            assert!(kind.is_file(), "a recorded fixture holds regular files");
            copy_recording_file(&entry.path(), &destination);
        }
    }
}

/// Copy one tracked file to a neutral recording root with the fixed time.
#[cfg(any(feature = "plugin-paimon", feature = "plugin-hudi"))]
fn copy_recording_file(source: &std::path::Path, target: &std::path::Path) {
    std::fs::copy(source, target).unwrap();
    std::fs::File::options()
        .write(true)
        .open(target)
        .unwrap()
        .set_modified(
            std::time::UNIX_EPOCH + std::time::Duration::from_millis(RECORDED_MODIFIED_MILLIS),
        )
        .unwrap();
}

/// The directory fixture opens with a TableRoot grant; file fixtures keep the
/// existing StandaloneFile setup above. Recording after Open is shared, and
/// every payload still comes from the real Worker/Host Session. `source`
/// names the tracked source the recording was made from, relative to the
/// repository.
fn record_open_document_payloads(
    hosted: &HostedPlugin,
    plugin_id: &str,
    source: &str,
    opened: (&str, String, Vec<u8>),
    query: &str,
    outcomes: Option<OutcomeStatements>,
    extra: impl FnOnce(&mut DocumentRecorder<'_>),
) {
    use prisena_model::browser_mock::{
        BROWSER_MOCK_DOCUMENTS_SCHEMA_V1, BrowserMockDocumentIndexV1, RecordedOperationClass,
        RecordedQuery, RecordedQueryRun,
    };
    use prisena_model::document::OpenDocumentResultV1;
    let (open_operation, session, open) = opened;
    let document: OpenDocumentResultV1 = serde_json::from_slice(&open).unwrap();
    document.validate().unwrap();
    let directory = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../test-data/mock/documents")
        .join(plugin_id);
    if directory.exists() {
        std::fs::remove_dir_all(&directory).unwrap();
    }
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(directory.join("open.json"), &open).unwrap();
    let mut recorder = DocumentRecorder {
        hosted,
        session: session.clone(),
        directory: directory.clone(),
        recorded: std::collections::BTreeSet::new(),
        projections: Vec::new(),
        rows: Vec::new(),
        pages: 0,
        rows_links: 0,
    };
    for page in &document.document.pages {
        match &page.load {
            Some(load) => {
                if let Some(value) = recorder.project(load) {
                    let result: prisena_model::document::DocumentPageResultV1 =
                        serde_json::from_value(value).unwrap();
                    result.validate().unwrap();
                    recorder.page(&result.page);
                }
            }
            None => recorder.page(page),
        }
    }
    recorder.outline(&document.document.outline, 3);
    extra(&mut recorder);
    let format_id = open_operation
        .split('.')
        .next()
        .expect("an operation key names its format");
    let query_function = format!("{format_id}.query");
    let query = hosted.describes_function(&query_function).then(|| {
        // Claimed as the WebView claims a Run (ADR-0181 decision 2): the
        // Results frame, the envelope the Host frames it with, and every
        // chunk of the Run Evidence segment, joined — once with runtime
        // metrics collected and once with them off.
        let record = |runtime_metrics: &str, prefix: &str| {
            let claimed =
                hosted.claim_function_query_with(&query_function, &session, query, runtime_metrics);
            let (header, _, _) = decode_frame(&claimed.frame);
            assert_eq!(header["schemaVersion"], QUERY_RUN_RESULT_SCHEMA);
            let run = RecordedQueryRun {
                file: format!("{prefix}-run.bin"),
                envelope: format!("{prefix}-envelope.json"),
                evidence: format!("{prefix}-evidence.bin"),
            };
            write_claimed_run(
                &directory,
                &claimed,
                &run.file,
                &run.envelope,
                &run.evidence,
            );
            run
        };
        let collect = record("collect", "query");
        let off = record("off", "query-off");
        // The failed Run first: the not-kept Run changes the Worker's
        // settings for the rest of this Session.
        let (partial, not_kept) = match outcomes {
            Some(outcomes) => (
                Some(record_failed_run(
                    hosted,
                    &query_function,
                    &session,
                    outcomes.partial,
                    &directory,
                    "query-partial",
                )),
                Some(record_not_kept_run(
                    hosted,
                    &query_function,
                    &session,
                    &outcomes,
                    &directory,
                    "query-not-kept",
                )),
            ),
            None => (None, None),
        };
        RecordedQuery {
            sql: query.to_owned(),
            collect,
            off,
            partial,
            not_kept,
        }
    });
    let (projections, rows) = (recorder.projections, recorder.rows);
    // The operation class of every recorded Function, as the Worker's
    // catalog states it: the Browser Mock's directory publishes it, so the
    // mock Workbench decides what a read costs exactly as native does.
    let classes = projections
        .iter()
        .map(|entry| &entry.function_id)
        .chain(rows.iter().map(|entry| &entry.function_id))
        .map(|function| {
            let class = if hosted.live_reads.iter().any(|live| live == function) {
                RecordedOperationClass::LiveRead
            } else {
                RecordedOperationClass::RetainedProjection
            };
            (function.clone(), class)
        })
        .collect();
    let (projection_count, rows_count) = (projections.len(), rows.len());
    let index = BrowserMockDocumentIndexV1 {
        schema_version: BROWSER_MOCK_DOCUMENTS_SCHEMA_V1.to_owned(),
        plugin_id: plugin_id.to_owned(),
        source: source.to_owned(),
        open: "open.json".to_owned(),
        classes,
        projections,
        rows,
        query,
    };
    // Through a JSON value, whose map orders keys as every recording has.
    let index = serde_json::to_value(&index).unwrap();
    std::fs::write(
        directory.join("index.json"),
        format!("{}\n", serde_json::to_string_pretty(&index).unwrap()),
    )
    .unwrap();
    eprintln!("{plugin_id}: {projection_count} projections, {rows_count} rows windows");
}

/// The envelope the Host frames a fetched Query result with
/// (`FormatJobResultEnvelope`), as the WebView receives it.
fn query_result_envelope(
    worker_job_id: &str,
    payload_bytes: usize,
    envelope: &prisena_format_plugin_contract::QueryRunEnvelopeV1,
) -> prisena_core::host_api::FormatJobResultEnvelope {
    prisena_core::host_api::FormatJobResultEnvelope {
        worker_job_id: worker_job_id.to_owned(),
        payload_kind: prisena_core::host_api::FormatPayloadKind::Binary,
        payload_bytes: payload_bytes as u64,
        publishes_session: false,
        query_run: Some(envelope.clone()),
        generation_result: None,
    }
}

/// Write one JSON recording as every recording is written: pretty, with a
/// final line feed.
fn write_recorded_json(path: PathBuf, value: &impl serde::Serialize) {
    std::fs::write(
        path,
        format!("{}\n", serde_json::to_string_pretty(value).unwrap()),
    )
    .unwrap();
}

/// Write one succeeded Run's Results frame, the envelope the Host frames it
/// with, and its segment.
fn write_claimed_run(
    directory: &std::path::Path,
    claimed: &ClaimedQuery,
    file: &str,
    envelope: &str,
    evidence: &str,
) {
    assert_eq!(
        claimed.segment.len() as u64,
        claimed.envelope.evidence_segment.bytes
    );
    std::fs::write(directory.join(file), &claimed.frame).unwrap();
    write_recorded_json(
        directory.join(envelope),
        &query_result_envelope(
            &claimed.worker_job_id,
            claimed.frame.len(),
            &claimed.envelope,
        ),
    );
    std::fs::write(directory.join(evidence), &claimed.segment).unwrap();
}

/// The terminal `failed` event the Host pushes for a failed Job's terminal
/// reading (`src-tauri`'s `reading_event`): the Worker's failure, and
/// whether it left a result to claim. The Worker's diagnostic timing is left
/// out: the Browser Mock does not replay it.
fn failed_job_event(
    job_id: &str,
    snapshot: &JobSnapshot,
) -> prisena_core::host_api::FormatJobEvent {
    use prisena_format_plugin_contract::grpc_wire::ResultDisposition;
    let failure = snapshot.failure.as_ref();
    prisena_core::host_api::FormatJobEvent::Failed {
        job_id: job_id.to_owned(),
        code: failure
            .and_then(|failure| failure.code.clone())
            .unwrap_or_else(|| "unspecified".to_owned()),
        subject: failure.and_then(|failure| failure.subject.clone()),
        diagnostic: failure
            .and_then(|failure| {
                prisena_format_plugin_contract::OperationFailureV1::from_wire(failure).ok()
            })
            .and_then(|failure| failure.diagnostic),
        detail_omitted: failure.is_some_and(|failure| failure.detail_omitted),
        origin: failure.and_then(|failure| failure.origin.clone()),
        developer_detail: failure
            .and_then(|failure| {
                prisena_format_plugin_contract::OperationFailureV1::from_wire(failure).ok()
            })
            .and_then(|failure| failure.developer_detail),
        developer_detail_omitted: failure.is_some_and(|failure| failure.developer_detail_omitted),
        worker: None,
        worker_timing: None,
        result_available: snapshot.result.is_some()
            && snapshot.result_disposition == ResultDisposition::Available as i32,
    }
}

/// Record a Run of `sql` that fails part way through its execution, claimed
/// as the WebView claims an evidence-only result (ADR-0181 decision 3): its
/// terminal event, then the result's envelope and every chunk of its
/// segment, then one acknowledgement.
fn record_failed_run(
    hosted: &HostedPlugin,
    query_function: &str,
    session: &str,
    sql: &str,
    directory: &std::path::Path,
    prefix: &str,
) -> prisena_model::browser_mock::RecordedFailedQueryRun {
    use prisena_format_plugin_contract::QueryCaptureOutcomeV1;
    let job_id = hosted.submit_function_query(query_function, session, sql);
    let snapshot = hosted.wait_terminal(&job_id);
    assert_eq!(state(&snapshot), JobState::Failed, "{snapshot:?}");
    let event = failed_job_event(&job_id, &snapshot);
    assert!(
        matches!(
            event,
            prisena_core::host_api::FormatJobEvent::Failed {
                result_available: true,
                ..
            }
        ),
        "a Run that failed part way leaves its evidence to claim: {snapshot:?}"
    );
    let result = hosted.workbench.fetch_result(&job_id).unwrap().unwrap();
    assert!(result.private_result.is_empty());
    let worker_job_id = result
        .reference
        .job
        .as_ref()
        .and_then(|job| job.job_id.clone())
        .expect("a result names its Worker Job");
    let (envelope, segment) = run_evidence_segment(hosted, &job_id);
    assert_eq!(envelope.capture, QueryCaptureOutcomeV1::Partial);
    assert!(envelope.result_coverage.is_none());
    assert!(envelope.evidence_segment.observations > 0);
    hosted
        .workbench
        .accept_decoded_result(&job_id, snapshot.result.unwrap())
        .unwrap();
    let run = prisena_model::browser_mock::RecordedFailedQueryRun {
        sql: sql.to_owned(),
        event: format!("{prefix}-event.json"),
        envelope: format!("{prefix}-envelope.json"),
        evidence: format!("{prefix}-evidence.bin"),
    };
    write_recorded_json(directory.join(&run.event), &event);
    write_recorded_json(
        directory.join(&run.envelope),
        &query_result_envelope(&worker_job_id, 0, &envelope),
    );
    std::fs::write(directory.join(&run.evidence), &segment).unwrap();
    run
}

/// Record a Run of the not-kept statement as a reader would make one: the
/// Worker's settings lowered to the smallest per-Run metrics budget, as
/// Settings › Worker applies a new revision, and the Run's Query settings at
/// `partitions` target partitions. Its metrics exceed the budget, so its
/// capture is not kept, while its Results and plan phases are.
fn record_not_kept_run(
    hosted: &HostedPlugin,
    query_function: &str,
    session: &str,
    outcomes: &OutcomeStatements,
    directory: &std::path::Path,
    prefix: &str,
) -> prisena_model::browser_mock::RecordedStatementRun {
    use prisena_format_plugin_contract::{
        MIN_RUN_METRICS_MIB, QueryCaptureNotKeptReasonV1, QueryCaptureOutcomeV1,
        QueryEvidenceBudgetV1, QuerySettingValueV1, default_query_settings_v1,
    };
    let settings = WorkerJobSettingsV1 {
        run_metrics_mib: MIN_RUN_METRICS_MIB,
        ..WorkerJobSettingsV1::default()
    };
    hosted
        .connection
        .apply_worker_job_settings(1, settings)
        .unwrap();
    let policy = FrozenHostJobPolicy::new(1, settings, WorkerOpenReadPolicyV1::default()).unwrap();
    let declaration = hosted
        .workbench
        .session_query_declaration(query_function, session)
        .unwrap();
    let mut query_settings = default_query_settings_v1(&declaration);
    let partitions = query_settings
        .values
        .iter_mut()
        .find_map(|setting| match setting {
            QuerySettingValueV1::Integer { key, value }
                if key.as_str() == "queryEngine.targetPartitions" =>
            {
                Some(value)
            }
            _ => None,
        })
        .expect("the Query declares targetPartitions");
    *partitions = outcomes.partitions;
    let prepared = hosted
        .workbench
        .prepare_session_query_with_settings(
            query_function,
            session,
            PrivateFormatPayload::new(
                serde_json::to_vec(&serde_json::json!({
                    "sql": outcomes.not_kept,
                    "captureProfile": { "runtimeMetrics": "collect" },
                }))
                .unwrap(),
            )
            .unwrap(),
            query_settings,
            policy,
        )
        .unwrap();
    let job_id = hosted.workbench.submit_prepared(prepared).unwrap();
    let claimed = hosted.claim_succeeded_query(&job_id);
    let capture = claimed.envelope.capture;
    assert!(
        matches!(
            capture,
            QueryCaptureOutcomeV1::NotKept {
                reason: QueryCaptureNotKeptReasonV1::ExceedsBudget,
                budget: Some(QueryEvidenceBudgetV1::RunMetrics),
                budget_mib: Some(MIN_RUN_METRICS_MIB),
                at_least_observations: Some(_),
            }
        ),
        "the not-kept statement must exceed {MIN_RUN_METRICS_MIB} MiB: {capture:?}"
    );
    assert_eq!(claimed.plan_phases().len(), 4);
    let run = prisena_model::browser_mock::RecordedStatementRun {
        sql: outcomes.not_kept.clone(),
        file: format!("{prefix}-run.bin"),
        envelope: format!("{prefix}-envelope.json"),
        evidence: format!("{prefix}-evidence.bin"),
    };
    write_claimed_run(directory, &claimed, &run.file, &run.envelope, &run.evidence);
    run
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
        assert_eq!(result.overview.file_size, Some(47));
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
        let Some(Block::TreeTable { rows, .. }) = page
            .page
            .blocks
            .iter()
            .find(|block| matches!(block, Block::TreeTable { .. }))
        else {
            panic!("the Schema page holds the Columns table");
        };
        assert!(rows.iter().all(|row| row.depth == 1 && row.link.is_none()));
        let summary = rows
            .iter()
            .map(|row| {
                (
                    row.cells[0].clone(),
                    row.cells[1].clone(),
                    row.cells[2].clone(),
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(
            summary,
            [
                (
                    Value::text("id"),
                    Value::marked("Int64", "storage.data-type.number"),
                    Value::boolean(false)
                ),
                (
                    Value::text("name"),
                    Value::marked("Utf8", "storage.data-type.text"),
                    Value::boolean(true)
                ),
                (
                    Value::text("note"),
                    Value::marked("Utf8", "storage.data-type.text"),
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

    #[cfg(feature = "query")]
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
        #[cfg(feature = "query")]
        {
            let query = hosted.submit_function_query("csv.query", &session, "SELECT * FROM data");
            let snapshot = hosted.wait_terminal(&query);
            assert_eq!(state(&snapshot), JobState::Failed);
            assert_eq!(failure_code(&snapshot).as_deref(), Some("sourceChanged"));
        }
        drop(hosted);
        std::fs::remove_dir_all(&directory).unwrap();
    }
}

#[cfg(all(feature = "plugin-parquet", feature = "query"))]
#[test]
fn planning_diagnostic_survives_the_real_host_protocol() {
    let hosted = HostedPlugin::start("parquet");
    let session = hosted.open_demo();
    let refused = hosted.submit_query(&session, "SELECT missing_column FROM data");
    let snapshot = hosted.wait_terminal(&refused);
    assert_eq!(state(&snapshot), JobState::Failed);
    let failure = snapshot.failure.unwrap();
    assert_eq!(failure.code.as_deref(), Some("queryPlanningFailed"));
    assert_eq!(failure.subject.as_deref(), Some("sql"));
    let diagnostic = failure
        .diagnostic
        .expect("a schema refusal must carry its public diagnostic");
    assert!(diagnostic.message.contains("missing_column"));
    assert_eq!(diagnostic.stage, 1);
    assert!(!failure.detail_omitted);
    let refused = hosted.submit_query(&session, "SELECT (");
    let failure = hosted.wait_terminal(&refused).failure.unwrap();
    assert_eq!(failure.code.as_deref(), Some("queryPlanningFailed"));
    assert!(failure.diagnostic.unwrap().message.contains("Expected"));
}

/// A physical Page's bytes, read window by window through the real Host
/// protocol (ADR-0178): the Worker-minted request beside a window of the
/// fixed grid, never an offset.
#[cfg(feature = "plugin-parquet")]
mod parquet_page_bytes {
    use std::sync::atomic::{AtomicU64, Ordering};

    use datafusion::arrow::array::StringArray;
    use datafusion::arrow::datatypes::{DataType, Field, Schema};
    use datafusion::parquet::arrow::ArrowWriter;
    use datafusion::parquet::basic::{Compression, Encoding};
    use datafusion::parquet::file::properties::{WriterProperties, WriterVersion};
    use prisena_model::RemoteReadBudgetPolicy;
    use prisena_model::document::{
        BYTE_WINDOW_BYTES, Block, ByteView, DocumentBytesWindowV1, DocumentPageResultV1,
        byte_window_count,
    };

    use super::*;

    static NEXT_FILE: AtomicU64 = AtomicU64::new(0);

    /// A written Parquet file removed when the test ends.
    struct Written(PathBuf);

    impl Drop for Written {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    /// One nullable text column of 12,000 rows in SNAPPY-compressed Data
    /// Page V1 Pages of about 48 KiB, most several windows long.
    fn paged_file() -> Written {
        let path = std::env::temp_dir().join(format!(
            "prisena-page-bytes-{}-{}.parquet",
            std::process::id(),
            NEXT_FILE.fetch_add(1, Ordering::Relaxed)
        ));
        let schema = Arc::new(Schema::new(vec![Field::new("note", DataType::Utf8, true)]));
        let values = StringArray::from_iter((0..12_000_u32).map(|row| {
            let hash = u64::from(row).wrapping_mul(0x9e37_79b9_7f4a_7c15);
            (row % 17 != 0)
                .then(|| format!("row {row:06} · {hash:016x}{:016x}", hash.rotate_left(29)))
        }));
        let batch = RecordBatch::try_new(Arc::clone(&schema), vec![Arc::new(values)]).unwrap();
        let properties = WriterProperties::builder()
            .set_writer_version(WriterVersion::PARQUET_1_0)
            .set_compression(Compression::SNAPPY)
            .set_dictionary_enabled(false)
            .set_encoding(Encoding::PLAIN)
            .set_data_page_size_limit(48 * 1_024)
            .set_write_batch_size(64)
            .build();
        let mut writer = ArrowWriter::try_new(
            std::fs::File::create(&path).unwrap(),
            schema,
            Some(properties),
        )
        .unwrap();
        writer.write(&batch).unwrap();
        writer.close().unwrap();
        Written(path.canonicalize().unwrap())
    }

    /// Page `page` of the file's only Column Chunk, completed by its detail
    /// read, and its byte views.
    fn byte_views(hosted: &HostedPlugin, session: &str, page: usize) -> Vec<ByteView> {
        let retained: DocumentPageResultV1 = serde_json::from_value(
            hosted.project(
                "parquet.pages.v1",
                session,
                &serde_json::to_vec(
                    &serde_json::json!({ "rowGroup": 0, "column": 0, "page": page }),
                )
                .unwrap(),
            ),
        )
        .unwrap();
        let read = retained.page.detail.expect("a Page names its detail read");
        let completed: DocumentPageResultV1 =
            serde_json::from_value(hosted.document_operation(session, &read)).unwrap();
        completed.validate().unwrap();
        completed
            .page
            .blocks
            .into_iter()
            .find_map(|block| match block {
                Block::Bytes { views, .. } => Some(views),
                _ => None,
            })
            .expect("the completed Page states its bytes")
    }

    /// One window of a view, as the Workbench asks for it.
    fn read_window(
        hosted: &HostedPlugin,
        session: &str,
        view: &ByteView,
        window: u64,
    ) -> Result<DocumentBytesWindowV1, Box<JobSnapshot>> {
        let read = view.read.as_ref().expect("a long view reads its windows");
        let bytes = hosted.live_read(
            &format!("{}.v1", read.function_id),
            session,
            serde_json::json!({ "request": read.request, "window": window }),
        )?;
        let window: DocumentBytesWindowV1 = serde_json::from_slice(&bytes).unwrap();
        window.validate().unwrap();
        Ok(window)
    }

    fn hex_bytes(hex: &str) -> Vec<u8> {
        (0..hex.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap())
            .collect()
    }

    /// Every window of a view, joined.
    fn whole(hosted: &HostedPlugin, session: &str, view: &ByteView) -> Vec<u8> {
        (0..byte_window_count(view.length))
            .flat_map(|window| {
                let read = read_window(hosted, session, view, window).unwrap();
                assert_eq!(read.length, view.length);
                hex_bytes(&read.hex)
            })
            .collect()
    }

    #[test]
    fn every_window_of_a_page_reads_the_files_own_bytes() {
        let file = paged_file();
        let bytes = std::fs::read(&file.0).unwrap();
        let hosted = HostedPlugin::start("parquet");
        let (session, _) = hosted.open_file("parquet.open.v1", &file.0, b"{}").unwrap();
        let views = byte_views(&hosted, &session, 0);
        let [stored, decoded] = &views[..] else {
            panic!("a compressed Page has its bytes as stored and decoded");
        };
        assert!(
            stored.length > 2 * BYTE_WINDOW_BYTES,
            "the Page spans windows"
        );
        let start = stored.file_offset.unwrap() as usize;
        // Joined, the windows are the file's bytes from the header's first
        // byte through the stored payload's last; the first came with the
        // detail read.
        let joined = whole(&hosted, &session, stored);
        assert_eq!(joined, bytes[start..start + stored.length as usize]);
        assert_eq!(
            hex_bytes(stored.first_window.as_deref().unwrap()),
            joined[..BYTE_WINDOW_BYTES as usize]
        );
        let decoded_bytes = whole(&hosted, &session, decoded);
        assert_eq!(decoded_bytes.len() as u64, decoded.length);
        assert_eq!(
            hex_bytes(decoded.first_window.as_deref().unwrap()),
            decoded_bytes[..BYTE_WINDOW_BYTES as usize]
        );

        // A window past the view's grid is refused before anything is read.
        let past =
            read_window(&hosted, &session, stored, byte_window_count(stored.length)).unwrap_err();
        assert_eq!(failure_code(&past).as_deref(), Some("invalidByteWindow"));
        // The read names a window, never an offset: a request that adds one,
        // or a view the Page does not have, is refused.
        let read = stored.read.as_ref().unwrap();
        for forged in [
            serde_json::json!({ "request": read.request, "window": 0, "offset": 9 }),
            serde_json::json!({ "request": { "rowGroup": 0, "column": 0, "page": 0, "view": "file" }, "window": 0 }),
            serde_json::json!({ "request": { "rowGroup": 0, "column": 0, "page": 999, "view": "stored" }, "window": 0 }),
        ] {
            let refused = hosted
                .live_read("parquet.page-bytes.v1", &session, forged)
                .unwrap_err();
            assert_eq!(state(&refused), JobState::Failed);
        }
        // Refusals leave the Session's reads as they were.
        assert_eq!(read_window(&hosted, &session, stored, 1).unwrap().window, 1);
    }

    #[test]
    fn a_failed_or_canceled_read_leaves_the_session_readable() {
        let file = paged_file();
        let hosted = HostedPlugin::start("parquet");
        let (full, _) = hosted.open_file("parquet.open.v1", &file.0, b"{}").unwrap();
        let decodable = byte_views(&hosted, &full, 1);
        // A live-read budget too small to decode the Page, which reads its
        // whole stored payload, but enough for one stored window.
        assert!(decodable[0].length > 2 * BYTE_WINDOW_BYTES);
        let mut budget = RemoteReadBudgetPolicy::default();
        budget.operations.live_read.source_bytes = BYTE_WINDOW_BYTES + 1_024;
        let (session, _) = hosted
            .open_file(
                "parquet.open.v1",
                &file.0,
                &serde_json::to_vec(&serde_json::json!({ "remoteReadBudget": budget })).unwrap(),
            )
            .unwrap();
        // The detail read still completes the Page, saying why its payload
        // was not decoded, rather than taking the spent budget for a change.
        let views = byte_views(&hosted, &session, 1);
        assert!(views[1].unavailable.is_some(), "{:?}", views[1]);
        let refused = read_window(&hosted, &session, &decodable[1], 0).unwrap_err();
        assert_eq!(failure_code(&refused).as_deref(), Some("readByteLimit"));
        // A spent budget says nothing about the source: the next read runs.
        assert_eq!(
            read_window(&hosted, &session, &views[0], 2).unwrap().window,
            2
        );

        // Canceled reads end canceled or done, never failed, and leave the
        // Session readable.
        let read = views[0].read.as_ref().unwrap();
        for window in 0..6 {
            let job = hosted
                .workbench
                .submit_job(
                    "parquet.page-bytes.v1",
                    &FormatJobTarget::Session {
                        session_handle: session.clone(),
                    },
                    PrivateFormatPayload::new(
                        serde_json::to_vec(
                            &serde_json::json!({ "request": read.request, "window": window % 3 }),
                        )
                        .unwrap(),
                    )
                    .unwrap(),
                    HostedPlugin::policy(),
                )
                .unwrap();
            // The last cancel arrives after its read is done, as one can.
            if window == 5 {
                hosted.wait_terminal(&job);
            }
            let _ = hosted.workbench.cancel_job(&job);
            let snapshot = hosted.wait_terminal(&job);
            assert!(
                matches!(state(&snapshot), JobState::Canceled | JobState::Succeeded),
                "{snapshot:?}"
            );
            if window == 5 {
                assert_eq!(state(&snapshot), JobState::Succeeded);
            }
            // A read done before its cancel arrived delivers as any read does.
            if state(&snapshot) == JobState::Succeeded {
                hosted.workbench.fetch_result(&job).unwrap().unwrap();
                hosted
                    .workbench
                    .accept_decoded_result(&job, snapshot.result.unwrap())
                    .unwrap();
            }
        }
        assert_eq!(
            read_window(&hosted, &session, &views[0], 0).unwrap().window,
            0
        );
    }

    #[test]
    fn a_file_changed_after_open_is_not_read() {
        let file = paged_file();
        let hosted = HostedPlugin::start("parquet");
        let (session, _) = hosted.open_file("parquet.open.v1", &file.0, b"{}").unwrap();
        let views = byte_views(&hosted, &session, 0);
        assert_eq!(
            read_window(&hosted, &session, &views[0], 1).unwrap().window,
            1
        );
        // The opened file grows in place: its Revision is no longer the one
        // the Session opened.
        std::io::Write::write_all(
            &mut std::fs::OpenOptions::new()
                .append(true)
                .open(&file.0)
                .unwrap(),
            b"changed",
        )
        .unwrap();
        let refused = read_window(&hosted, &session, &views[0], 1).unwrap_err();
        assert_eq!(failure_code(&refused).as_deref(), Some("sourceChanged"));
    }
}

#[cfg(feature = "plugin-parquet")]
#[test]
fn projection_domain_failure_survives_the_real_host_protocol() {
    let hosted = HostedPlugin::start("parquet");
    let session = hosted.open_demo();
    let error = hosted
        .workbench
        .project_retained(
            "parquet.schema.v1",
            &session,
            PrivateFormatPayload::new(br#"{"fieldPath":"not.a.real.field"}"#.to_vec()).unwrap(),
        )
        .unwrap_err();
    assert_eq!(
        error.code,
        prisena_core::SelectedHostErrorCode::InvalidState
    );
    assert_eq!(error.subject, "worker-state");
    let domain = error
        .operation_failure
        .expect("the adapter refusal must survive the projection transport");
    assert_eq!(domain.code, "invalidProjection");
    assert_eq!(domain.subject, "schema-field");
    assert!(domain.diagnostic.is_none());
    assert!(!domain.detail_omitted);
    // A domain refusal does not fence the Session's Worker.
    let page = hosted.project("parquet.schema.v1", &session, b"{}");
    assert_eq!(page["schemaVersion"], "prisena-document-page-v1");
}

/// Test-only known fixture reply. Pays the exact current receiver's final
/// storage before copying and minting; never normalizes production returns,
/// grants source/Task/P/W or qualifies a native encoder's scratch invoice.
fn mint_test_local_reply(
    context: &prisena_format_worker_runtime::JobExecutionContext,
    bytes: &[u8],
) -> Result<
    prisena_format_worker_runtime::AdapterPayload,
    prisena_format_worker_runtime::AdapterFailure,
> {
    use prisena_format_worker_runtime::{AdapterFailure, PayloadMemoryError};
    use std::io::Write;
    let failure = |error| {
        let code = match error {
            PayloadMemoryError::Capacity => "resultMemoryCapacity",
            PayloadMemoryError::Canceled => "canceled",
            PayloadMemoryError::Shutdown => "workerShuttingDown",
            PayloadMemoryError::Closed | PayloadMemoryError::Foreign => "resultMemoryInvalid",
            PayloadMemoryError::Invariant => "resultMemoryAccountingFault",
        };
        AdapterFailure::new(code, "result")
    };
    let receiver = context
        .live_read_result_receiver()
        .expect("actual compiled-local fixture receiver");
    let quote = receiver.encoded_bytes_quote(bytes.len()).map_err(failure)?;
    let permit = receiver.reserve(quote).map_err(failure)?;
    let mut writer = receiver
        .writer(context, permit, bytes.len())
        .map_err(|e| failure(e.error()))?;
    writer.write_all(bytes).map_err(|_| {
        writer
            .failure()
            .map_or_else(|| AdapterFailure::new("fixtureWrite", "result"), failure)
    })?;
    writer.mint(context).map_err(|e| failure(e.error()))
}

/// Tests the production descriptor/Session/Query paths by submitting the
/// private grant on the existing Host connection, without manufacturing an
/// adapter context or requiring the application's Open Copy entry point.
#[cfg(feature = "plugin-parquet")]
mod captured_copy_documents {
    use super::*;
    use prisena_format_plugin_contract::captured_copy::{
        CapturedCopyCheck, CapturedCopyLengthBasis, CapturedCopyModifiedTime, CapturedCopyProtocol,
        CapturedCopyProvenance, CapturedCopyTimePrecision,
    };
    use prisena_format_plugin_contract::grpc_wire::{
        LocalSourceAuthority, LocalSourceForm, OwnerKind, OwnerReference, SourceAuthority,
        source_authority,
    };
    use prisena_format_plugin_host::HostJobRequest;
    use prisena_model::document::{DocumentPageResultV1, OpenDocumentResultV1};
    use sha2::{Digest, Sha256};
    use std::fs::File;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::OpenOptionsExt;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT: AtomicU64 = AtomicU64::new(1);

    struct Reply {
        payload: Vec<u8>,
        session: Option<String>,
        envelope: Option<prisena_format_plugin_contract::QueryRunEnvelopeV1>,
        evidence: Vec<u8>,
    }

    fn invoke(
        hosted: &HostedPlugin,
        session: Option<&str>,
        source: &str,
        operation: &str,
        payload: &[u8],
        grant: Option<(SourceAuthority, File)>,
    ) -> Reply {
        invoke_result(
            hosted,
            session,
            source,
            operation,
            payload,
            grant,
            HostedPlugin::policy(),
        )
        .unwrap_or_else(|terminal| panic!("copy fixture Job failed: {terminal:?}"))
    }

    fn invoke_result(
        hosted: &HostedPlugin,
        session: Option<&str>,
        source: &str,
        operation: &str,
        payload: &[u8],
        grant: Option<(SourceAuthority, File)>,
        policy: FrozenHostJobPolicy,
    ) -> Result<Reply, Box<JobSnapshot>> {
        let prepared = hosted
            .connection
            .prepare_job_with_policy(
                HostJobRequest {
                    operation_key: operation.into(),
                    owner: OwnerReference {
                        kind: if session.is_some() {
                            OwnerKind::Session
                        } else {
                            OwnerKind::Open
                        } as i32,
                        window_id: Some("window-e2e".into()),
                        owner_id: Some(session.unwrap_or(source).into()),
                    },
                    session_id: session.map(Into::into),
                    private_request: payload.to_vec(),
                    source_reference: session.map(|_| source.into()),
                    connection_revision: None,
                    source_authority: grant.as_ref().map(|(wire, _)| wire.clone()),
                    output_authority: None,
                },
                policy,
            )
            .unwrap();
        let prepared = if let Some((_, file)) = grant {
            prepared.with_source_descriptor(file).unwrap()
        } else {
            prepared
        };
        let mut job = hosted.connection.submit_on_channel(&prepared).unwrap();
        let deadline = Instant::now() + Duration::from_secs(30);
        let terminal = loop {
            let snapshot = job.current().unwrap().unwrap();
            if matches!(
                state(&snapshot),
                JobState::Succeeded | JobState::Failed | JobState::Canceled
            ) {
                break snapshot;
            }
            assert!(
                snapshot.credential_request.is_none(),
                "a copy must never ask for credentials"
            );
            assert!(Instant::now() < deadline, "copy fixture Job did not settle");
            job.wait_changed(Duration::from_millis(100)).unwrap();
        };
        assert!(terminal.credential_request.is_none());
        if state(&terminal) != JobState::Succeeded {
            return Err(Box::new(terminal));
        }
        let reference = terminal.result.unwrap();
        let result = hosted.connection.fetch_result(reference.clone()).unwrap();
        let mut evidence = Vec::new();
        if let Some(segment) = &reference.evidence_segment {
            for ordinal in 0..segment.chunks {
                evidence.extend(
                    hosted
                        .connection
                        .fetch_evidence_chunk(reference.clone(), ordinal)
                        .unwrap(),
                );
            }
        }
        job.acknowledge_result(reference.clone()).unwrap();
        Ok(Reply {
            payload: result.private_result,
            session: reference
                .published_session
                .and_then(|session| session.session_id),
            envelope: result.query_run,
            evidence,
        })
    }

    fn copy_grant(
        protocol: CapturedCopyProtocol,
        source: &str,
    ) -> (SourceAuthority, File, CapturedCopyProvenance) {
        copy_grant_from(protocol, source, &demo_fixture())
    }

    fn copy_grant_from(
        protocol: CapturedCopyProtocol,
        source: &str,
        fixture: &std::path::Path,
    ) -> (SourceAuthority, File, CapturedCopyProvenance) {
        let bytes = std::fs::read(fixture).unwrap();
        let directory = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/captured-copy-fixtures/copies");
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join(format!(
            "prisena-private-captured-copy-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let mut writable = File::options()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
            .unwrap();
        let file = File::open(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        use std::io::Write;
        writable.write_all(&bytes).unwrap();
        writable
            .set_modified(std::time::UNIX_EPOCH + Duration::from_millis(RECORDED_MODIFIED_MILLIS))
            .unwrap();
        drop(writable);
        let endpoint = match protocol {
            CapturedCopyProtocol::Sftp => "sftp://example.invalid:22",
            CapturedCopyProtocol::Ftps => "ftps://example.invalid:21",
        };
        let provenance = CapturedCopyProvenance {
            protocol,
            endpoint_display: endpoint.into(),
            path_display: format!("{endpoint}/data/prisena-demo.parquet"),
            size: bytes.len() as u64,
            content_sha256: Sha256::digest(&bytes).into(),
            server_modified: CapturedCopyModifiedTime {
                unix_seconds: 1_793_404_800,
                nanoseconds: 0,
                precision: CapturedCopyTimePrecision::Seconds,
            },
            capture_started_unix_millis: 1_793_404_800_000,
            capture_completed_unix_millis: 1_793_404_800_250,
            checks: match protocol {
                CapturedCopyProtocol::Sftp => vec![
                    CapturedCopyCheck::SizeAndModifiedTimeUnchanged,
                    CapturedCopyCheck::OpenHandleAgreed,
                    CapturedCopyCheck::EndOfFileAtSize,
                ],
                CapturedCopyProtocol::Ftps => vec![
                    CapturedCopyCheck::SizeAndModifiedTimeUnchanged,
                    CapturedCopyCheck::AuthenticatedStreamEnd,
                    CapturedCopyCheck::UniqueFactUnchanged,
                ],
            },
            length_basis: CapturedCopyLengthBasis::Exact,
        };
        let wire = SourceAuthority {
            source_reference: Some(source.into()),
            scope: Some(source_authority::Scope::CapturedCopy(Box::new(
                provenance.to_wire().unwrap(),
            ))),
        };
        (wire, file, provenance)
    }

    fn open_copy(
        hosted: &HostedPlugin,
        protocol: CapturedCopyProtocol,
    ) -> (String, String, Reply, CapturedCopyProvenance) {
        let source = format!("source-copy-{}", NEXT.fetch_add(1, Ordering::Relaxed));
        let (wire, file, provenance) = copy_grant(protocol, &source);
        let reply = invoke(
            hosted,
            None,
            &source,
            "parquet.open.v1",
            b"{}",
            Some((wire, file)),
        );
        (reply.session.clone().unwrap(), source, reply, provenance)
    }

    pub(super) fn record_open() {
        let hosted = HostedPlugin::start("parquet");
        let (_, _, reply, _) = open_copy(&hosted, CapturedCopyProtocol::Sftp);
        let document: OpenDocumentResultV1 = serde_json::from_slice(&reply.payload).unwrap();
        document.validate().unwrap();
        let directory = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../test-data/mock/documents/parquet");
        std::fs::create_dir_all(&directory).unwrap();
        // Supplemental real Worker Open reply for the copy presentation. The
        // ordinary Browser Mock's local crawl and index remain independently
        // usable; copy presentation smoke tests can select this Document.
        std::fs::write(directory.join("captured-copy-open.json"), reply.payload).unwrap();
    }

    fn nested_fixture() -> PathBuf {
        use datafusion::arrow::array::{Array, ArrayRef, Int32Array, ListArray, StructArray};
        use datafusion::arrow::buffer::OffsetBuffer;
        use datafusion::arrow::datatypes::{DataType, Field, Schema};
        use datafusion::parquet::arrow::ArrowWriter;
        let leaf = Arc::new(StructArray::from(vec![(
            Arc::new(Field::new("c", DataType::Int32, true)),
            Arc::new(Int32Array::from(vec![Some(1), None, Some(3)])) as ArrayRef,
        )]));
        let inner = Arc::new(ListArray::new(
            Arc::new(Field::new("element", leaf.data_type().clone(), false)),
            OffsetBuffer::from_lengths([2, 1]),
            leaf,
            None,
        ));
        let element = Arc::new(StructArray::from(vec![(
            Arc::new(Field::new("b", inner.data_type().clone(), false)),
            inner as ArrayRef,
        )]));
        let outer = Arc::new(ListArray::new(
            Arc::new(Field::new("element", element.data_type().clone(), false)),
            OffsetBuffer::from_lengths([1, 1]),
            element,
            None,
        ));
        let schema = Arc::new(Schema::new(vec![Field::new(
            "a",
            outer.data_type().clone(),
            false,
        )]));
        let batch = RecordBatch::try_new(schema.clone(), vec![outer]).unwrap();
        let directory =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/captured-copy-fixtures");
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join(format!(
            "nested-{}-{}.parquet",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let mut writer = ArrowWriter::try_new(File::create(&path).unwrap(), schema, None).unwrap();
        writer.write(&batch).unwrap();
        writer.close().unwrap();
        path.canonicalize().unwrap()
    }

    fn open_local(hosted: &HostedPlugin, path: &std::path::Path, source: &str) -> Reply {
        invoke(
            hosted,
            None,
            source,
            "parquet.open.v1",
            b"{}",
            Some((
                SourceAuthority {
                    source_reference: Some(source.into()),
                    scope: Some(source_authority::Scope::Local(LocalSourceAuthority {
                        form: LocalSourceForm::StandaloneFile as i32,
                        canonical_path: path.as_os_str().as_bytes().to_vec(),
                        canonical_metadata_path: Vec::new(),
                        descriptor_ticket: None,
                        sandbox_extension: None,
                    })),
                },
                File::open(path).unwrap(),
            )),
        )
    }

    #[test]
    fn captured_copy_deep_field_preview_matches_local_scope_and_rows() {
        let path = nested_fixture();
        for protocol in [CapturedCopyProtocol::Sftp, CapturedCopyProtocol::Ftps] {
            let hosted = HostedPlugin::start("parquet");
            let source = "source-nested-copy";
            let (wire, file, provenance) = copy_grant_from(protocol, source, &path);
            let copied = invoke(
                &hosted,
                None,
                source,
                "parquet.open.v1",
                b"{}",
                Some((wire, file)),
            );
            let local = open_local(&hosted, &path, "source-nested-local");
            let request = br#"{"request":{"scope":{"kind":"schemaField","fieldPath":"a.list.element.b.list.element.c"}},"offset":0,"limit":10}"#;
            let local = invoke(
                &hosted,
                local.session.as_deref(),
                "source-nested-local",
                "parquet.preview.v1",
                request,
                None,
            );
            let copy = invoke(
                &hosted,
                copied.session.as_deref(),
                source,
                "parquet.preview.v1",
                request,
                None,
            );
            let (local_head, _, local_rows) = decode_frame(&local.payload);
            let (copy_head, _, copy_rows) = decode_frame(&copy.payload);
            assert_eq!(
                local_head["scope"].as_array().unwrap().len(),
                prisena_model::document::MAX_BREADCRUMBS
            );
            assert_eq!(copy_head["scope"], local_head["scope"]);
            assert_eq!(copy_rows, local_rows);
            assert!(local_head["retainedRows"].as_u64().unwrap() > 0);
            let notes = copy_head["notes"].to_string();
            assert!(notes.contains("Copy ·"));
            assert!(notes.contains(&provenance.content_revision()));
            assert!(notes.contains("modification time precision: Seconds"));
        }
        std::fs::remove_file(path).unwrap();
    }

    struct Session {
        id: String,
        source: String,
        open: Vec<u8>,
    }

    struct Pair {
        copy: Session,
        local: Session,
        provenance: CapturedCopyProvenance,
    }

    fn pair(hosted: &HostedPlugin, path: &std::path::Path, protocol: CapturedCopyProtocol) -> Pair {
        let copy_source = format!("source-copy-{}", NEXT.fetch_add(1, Ordering::Relaxed));
        let local_source = format!("source-local-{}", NEXT.fetch_add(1, Ordering::Relaxed));
        let (wire, file, provenance) = copy_grant_from(protocol, &copy_source, path);
        let copy = invoke(
            hosted,
            None,
            &copy_source,
            "parquet.open.v1",
            b"{}",
            Some((wire, file)),
        );
        let local = open_local(hosted, path, &local_source);
        Pair {
            copy: Session {
                id: copy.session.unwrap(),
                source: copy_source,
                open: copy.payload,
            },
            local: Session {
                id: local.session.unwrap(),
                source: local_source,
                open: local.payload,
            },
            provenance,
        }
    }

    fn read(
        hosted: &HostedPlugin,
        session: &Session,
        operation: &str,
        request: &serde_json::Value,
    ) -> Reply {
        invoke(
            hosted,
            Some(&session.id),
            &session.source,
            operation,
            &serde_json::to_vec(request).unwrap(),
            None,
        )
    }

    fn strip_copy_labels(page: &mut serde_json::Value) {
        if let Some(tags) = page
            .get_mut("tags")
            .and_then(serde_json::Value::as_array_mut)
        {
            tags.retain(|tag| {
                !matches!(tag["value"].as_str(), Some("Copy · SFTP" | "Copy · FTPS"))
            });
            if tags.is_empty() {
                page.as_object_mut().unwrap().remove("tags");
            }
        }
        if let Some(blocks) = page["blocks"].as_array_mut() {
            blocks.retain(|block| {
                !(block["title"] == "Source"
                    && block["rows"]
                        .as_array()
                        .is_some_and(|rows| rows.len() == 1 && rows[0]["label"] == "Copy Revision"))
            });
        }
    }

    fn comparable_open(bytes: &[u8]) -> serde_json::Value {
        let document: OpenDocumentResultV1 = serde_json::from_slice(bytes).unwrap();
        document.validate().unwrap();
        let mut value = serde_json::to_value(document).unwrap();
        let overview = value["overview"].as_object_mut().unwrap();
        for field in [
            "sessionId",
            "sourceName",
            "sourcePath",
            "sourceRevision",
            "modifiedAt",
        ] {
            overview.remove(field);
        }
        value["document"].as_object_mut().unwrap().remove("title");
        for page in value["document"]["pages"].as_array_mut().unwrap() {
            strip_copy_labels(page);
            if page["id"] == "overview" {
                let blocks = page["blocks"].as_array_mut().unwrap();
                blocks.retain(|block| {
                    !matches!(
                        block["title"].as_str(),
                        Some("Source" | "Source observations")
                    ) && block["scope"] != "Captured copy (observational)"
                });
                for block in blocks {
                    if block["title"] == "Open account" {
                        // The copy honestly retains a different source account:
                        // its provenance rather than the local display path.
                        block["rows"]
                            .as_array_mut()
                            .unwrap()
                            .retain(|row| row["label"] != "Retained account");
                    }
                }
            }
        }
        value
    }

    fn rows_prefix(
        schema: datafusion::arrow::datatypes::SchemaRef,
        batches: &[RecordBatch],
        count: usize,
    ) -> RecordBatch {
        if count == 0 {
            return RecordBatch::new_empty(schema);
        }
        datafusion::arrow::compute::concat_batches(&schema, batches)
            .unwrap()
            .slice(0, count)
    }

    /// Source notes/warnings enlarge a copy's header. A byte-limited response
    /// may therefore retain fewer rows; compare the common retained prefix,
    /// including its annotations, rather than assuming identical boundaries.
    fn assert_rows_oracle(
        copy: &[u8],
        local: &[u8],
        provenance: &CapturedCopyProvenance,
    ) -> (u64, u64) {
        use prisena_model::document::DocumentRowsHeaderV1;
        let (copy_json, copy_schema, copy_rows) = decode_frame(copy);
        let (local_json, local_schema, local_rows) = decode_frame(local);
        let mut copy: DocumentRowsHeaderV1 = serde_json::from_value(copy_json).unwrap();
        let mut local: DocumentRowsHeaderV1 = serde_json::from_value(local_json).unwrap();
        copy.validate().unwrap();
        local.validate().unwrap();
        assert_eq!(copy.scope, local.scope);
        let note = copy.notes.remove(0);
        assert!(note.contains(match provenance.protocol {
            CapturedCopyProtocol::Sftp => "Copy · SFTP",
            CapturedCopyProtocol::Ftps => "Copy · FTPS",
        }));
        assert!(note.contains(&provenance.content_revision()));
        assert!(note.contains("captured copy (observational)"));
        assert!(note.contains("modification time precision: Seconds"));
        assert!(
            copy.warnings
                .remove(0)
                .contains("Proves only the bytes received")
        );
        assert!(
            copy.warnings
                .remove(0)
                .contains("modification-time precision (Seconds)")
        );
        let counts = (copy.retained_rows, local.retained_rows);
        let common = copy.retained_rows.min(local.retained_rows);
        if counts.0 != counts.1 || copy.byte_limited != local.byte_limited {
            assert!(copy.byte_limited || local.byte_limited);
            for header in [&mut copy, &mut local] {
                header.retained_rows = common;
                header.byte_limited = false;
                for annotation in &mut header.annotations {
                    annotation.values.truncate(common as usize);
                    annotation
                        .targets
                        .retain(|target| annotation.values.contains(&Some(target.value)));
                }
            }
        }
        assert_eq!(copy_schema, local_schema);
        assert_eq!(
            rows_prefix(copy_schema, &copy_rows, common as usize),
            rows_prefix(local_schema, &local_rows, common as usize)
        );
        assert_eq!(copy, local);
        counts
    }

    fn inspect_no_private_source(text: &str, local_path: &std::path::Path) {
        for private in [
            local_path.to_str().unwrap(),
            "prisena-private-captured-copy",
            "descriptorTicket",
            "descriptor_ticket",
            "username",
            "password",
            "pinValue",
        ] {
            assert!(!text.contains(private), "private fixture metadata escaped");
        }
    }

    #[test]
    fn captured_copy_recorded_operation_matrix_matches_local_oracle() {
        use prisena_model::browser_mock::{BrowserMockDocumentIndexV1, RecordedOperationClass};
        use prisena_model::document::{Block, byte_window_count};
        let index: BrowserMockDocumentIndexV1 = serde_json::from_slice(
            &std::fs::read(
                PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../../test-data/mock/documents/parquet/index.json"),
            )
            .unwrap(),
        )
        .unwrap();
        for protocol in [CapturedCopyProtocol::Sftp, CapturedCopyProtocol::Ftps] {
            let hosted = HostedPlugin::start("parquet");
            let path = demo_fixture().canonicalize().unwrap();
            let pair = pair(&hosted, &path, protocol);
            let open: OpenDocumentResultV1 = serde_json::from_slice(&pair.copy.open).unwrap();
            assert_eq!(open.overview.source_path, pair.provenance.path_display);
            assert_eq!(
                open.overview.source_revision,
                pair.provenance.content_revision()
            );
            assert_eq!(
                comparable_open(&pair.copy.open),
                comparable_open(&pair.local.open)
            );
            inspect_no_private_source(std::str::from_utf8(&pair.copy.open).unwrap(), &path);
            let mut byte_reads = std::collections::BTreeSet::new();
            for operation in &index.projections {
                let operation_key = format!("{}.v1", operation.function_id);
                let project = |session: &Session| match index.classes[&operation.function_id] {
                    RecordedOperationClass::RetainedProjection => hosted
                        .connection
                        .project_retained(
                            &operation_key,
                            session.id.clone(),
                            serde_json::to_vec(&operation.request).unwrap(),
                        )
                        .unwrap(),
                    RecordedOperationClass::LiveRead => {
                        read(&hosted, session, &operation_key, &operation.request).payload
                    }
                };
                let copy = project(&pair.copy);
                let local = project(&pair.local);
                let mut copy_json: serde_json::Value = serde_json::from_slice(&copy).unwrap();
                let local_json: serde_json::Value = serde_json::from_slice(&local).unwrap();
                if copy_json["schemaVersion"] == "prisena-document-page-v1" {
                    let page: DocumentPageResultV1 = serde_json::from_slice(&copy).unwrap();
                    page.validate().unwrap();
                    for block in &page.page.blocks {
                        if let Block::Bytes { views, .. } = block {
                            for view in views {
                                if let Some(read) = &view.read {
                                    for window in 0..byte_window_count(view.length) {
                                        byte_reads.insert((
                                            read.function_id.clone(),
                                            read.request.to_string(),
                                            window,
                                        ));
                                    }
                                } else if view.first_window.is_some()
                                    && operation.function_id == "parquet.page-introspect"
                                {
                                    // The demo views fit in firstWindow and
                                    // offer no lazy read. Exercise the native
                                    // bytes operation for those windows too.
                                    let mut request = operation.request.clone();
                                    request["view"] =
                                        serde_json::json!(match view.label.as_str() {
                                            "On disk" => "stored",
                                            "Decompressed" => "decoded",
                                            _ => panic!("unknown Parquet byte view"),
                                        });
                                    for window in 0..byte_window_count(view.length) {
                                        byte_reads.insert((
                                            "parquet.page-bytes".into(),
                                            request.to_string(),
                                            window,
                                        ));
                                    }
                                }
                            }
                        }
                    }
                    strip_copy_labels(&mut copy_json["page"]);
                }
                assert_eq!(
                    copy_json, local_json,
                    "{} {:?}",
                    operation.function_id, operation.request
                );
                inspect_no_private_source(std::str::from_utf8(&copy).unwrap(), &path);
            }
            let mut scopes = std::collections::BTreeSet::new();
            for rows in &index.rows {
                scopes.insert(rows.request["scope"]["kind"].as_str().unwrap());
                let request = serde_json::json!({"request": rows.request, "offset": rows.offset, "limit": rows.limit});
                let operation = format!("{}.v1", rows.function_id);
                let copy = read(&hosted, &pair.copy, &operation, &request);
                let local = read(&hosted, &pair.local, &operation, &request);
                assert_rows_oracle(&copy.payload, &local.payload, &pair.provenance);
                inspect_no_private_source(&decode_frame(&copy.payload).0.to_string(), &path);
            }
            assert_eq!(
                scopes,
                ["columnChunk", "file", "page", "rowGroup", "schemaField"]
                    .into_iter()
                    .collect()
            );
            assert!(!byte_reads.is_empty());
            for (function, request, window) in &byte_reads {
                let request: serde_json::Value = serde_json::from_str(request).unwrap();
                let request = serde_json::json!({"request":request,"window":window});
                let copy = read(&hosted, &pair.copy, &format!("{function}.v1"), &request);
                let local = read(&hosted, &pair.local, &format!("{function}.v1"), &request);
                assert_eq!(copy.payload, local.payload);
            }
            #[cfg(feature = "query")]
            {
                let query = index.query.as_ref().unwrap();
                // DISTINCT array aggregation has no inherent element order.
                // Order that result explicitly so this remains a value oracle.
                let sql = query.sql.replace(
                    "array_agg(DISTINCT payment['type'])",
                    "array_sort(array_agg(DISTINCT payment['type']))",
                );
                for metrics in ["collect", "off"] {
                    let request =
                        serde_json::json!({"sql":sql,"captureProfile":{"runtimeMetrics":metrics}});
                    let copy = read(&hosted, &pair.copy, "parquet.query.v1", &request);
                    let local = read(&hosted, &pair.local, "parquet.query.v1", &request);
                    let (mut head, schema, rows) = decode_frame(&copy.payload);
                    let (mut local_head, local_schema, local_rows) = decode_frame(&local.payload);
                    assert_eq!(head["targetRevision"], pair.provenance.content_revision());
                    for value in [&mut head, &mut local_head] {
                        value.as_object_mut().unwrap().remove("runId");
                        value.as_object_mut().unwrap().remove("targetRevision");
                        // Each actual Job owns distinct Run/Batch identities.
                        // Compare the batch evidence after removing its id.
                        for batch in value["batches"].as_array_mut().unwrap() {
                            batch.as_object_mut().unwrap().remove("id");
                        }
                    }
                    assert_eq!(head, local_head);
                    assert_eq!(
                        rows_prefix(schema, &rows, rows.iter().map(RecordBatch::num_rows).sum()),
                        rows_prefix(
                            local_schema,
                            &local_rows,
                            local_rows.iter().map(RecordBatch::num_rows).sum()
                        )
                    );
                    let envelope = copy.envelope.unwrap();
                    assert_eq!(
                        envelope.target.revision,
                        prisena_plugin_sdk::plugin_support::query_revision(
                            &pair.provenance.content_revision()
                        )
                    );
                    assert!(
                        envelope
                            .target
                            .private_binding_schema
                            .profile_id
                            .contains("captured-copy")
                    );
                    let evidence = String::from_utf8(copy.evidence).unwrap();
                    assert!(evidence.contains(&pair.provenance.content_revision()));
                    assert!(evidence.contains("prisena-captured-copy-"));
                    inspect_no_private_source(&evidence, &path);
                }
            }
            println!(
                "copy matrix {protocol:?}: Open, {} projections, {} rows operations (all 5 scopes), {} byte windows, Query collect/off",
                index.projections.len(),
                index.rows.len(),
                byte_reads.len()
            );
        }
    }

    #[test]
    fn captured_copy_rejects_table_member() {
        for protocol in [CapturedCopyProtocol::Sftp, CapturedCopyProtocol::Ftps] {
            let hosted = HostedPlugin::start("parquet");
            let source = "source-copy-member";
            let (wire, file, _) = copy_grant(protocol, source);
            let terminal = invoke_result(
                &hosted,
                None,
                source,
                "parquet.open.v1",
                br#"{"tableMember":"other.parquet"}"#,
                Some((wire, file)),
                HostedPlugin::policy(),
            )
            .err()
            .expect("a copy cannot open a table member");
            let failure = terminal.failure.unwrap();
            assert_eq!(
                (failure.code.as_deref(), failure.subject.as_deref()),
                (Some("invalidSource"), Some("member"))
            );
            assert!(terminal.result.is_none());
        }
    }

    fn wide_fixture(width: usize) -> PathBuf {
        use datafusion::arrow::array::StringArray;
        use datafusion::arrow::datatypes::{DataType, Field, Schema};
        use datafusion::parquet::arrow::ArrowWriter;
        let schema = Arc::new(Schema::new(
            (0..3)
                .map(|column| Field::new(format!("text{column}"), DataType::Utf8, false))
                .collect::<Vec<_>>(),
        ));
        let values = Arc::new(StringArray::from_iter_values(
            (0..100).map(|row| format!("{row:03}{}", "x".repeat(width - 3))),
        ));
        let batch =
            RecordBatch::try_new(schema.clone(), vec![values.clone(), values.clone(), values])
                .unwrap();
        let directory =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/captured-copy-fixtures");
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join(format!(
            "wide-{}-{}.parquet",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let mut writer = ArrowWriter::try_new(File::create(&path).unwrap(), schema, None).unwrap();
        writer.write(&batch).unwrap();
        writer.close().unwrap();
        path.canonicalize().unwrap()
    }

    #[test]
    fn captured_copy_byte_limited_preview_matches_the_common_retained_prefix() {
        let mut found_different_boundary = false;
        // Probe adjacent deterministic row widths around a real one-MiB Job
        // response budget, rather than fabricating retainedRows in a header.
        for width in 4_032..4_064 {
            let path = wide_fixture(width);
            let hosted = HostedPlugin::start("parquet");
            let settings = WorkerJobSettingsV1 {
                result_payload_mib: 1,
                ..WorkerJobSettingsV1::default()
            };
            hosted
                .connection
                .apply_worker_job_settings(1, settings)
                .unwrap();
            let policy =
                FrozenHostJobPolicy::new(1, settings, WorkerOpenReadPolicyV1::default()).unwrap();
            let pair = pair(&hosted, &path, CapturedCopyProtocol::Sftp);
            let request =
                serde_json::json!({"request":{"scope":{"kind":"file"}},"offset":0,"limit":100});
            let preview = |session: &Session| {
                invoke_result(
                    &hosted,
                    Some(&session.id),
                    &session.source,
                    "parquet.preview.v1",
                    &serde_json::to_vec(&request).unwrap(),
                    None,
                    policy,
                )
                .unwrap_or_else(|snapshot| panic!("bounded preview failed: {snapshot:?}"))
            };
            let copy = preview(&pair.copy);
            let local = preview(&pair.local);
            assert!(
                decode_frame(&copy.payload).0["byteLimited"]
                    .as_bool()
                    .unwrap()
            );
            let counts = assert_rows_oracle(&copy.payload, &local.payload, &pair.provenance);
            if counts.0 != counts.1 {
                // A later byte window is also read through the same descriptor;
                // the recorded demo pages mostly fit in their first window.
                let detail = serde_json::json!({"rowGroup":0,"column":0,"page":0});
                let copy_page = read(&hosted, &pair.copy, "parquet.page-introspect.v1", &detail);
                let copy_page: DocumentPageResultV1 =
                    serde_json::from_slice(&copy_page.payload).unwrap();
                let view = copy_page
                    .page
                    .blocks
                    .iter()
                    .find_map(|block| match block {
                        prisena_model::document::Block::Bytes { views, .. } => {
                            views.iter().find(|view| {
                                view.length > prisena_model::document::BYTE_WINDOW_BYTES
                                    && view.read.is_some()
                            })
                        }
                        _ => None,
                    })
                    .expect("wide dictionary has a second byte window");
                let operation = view.read.as_ref().unwrap();
                let request = serde_json::json!({"request":operation.request,"window":1});
                assert_eq!(
                    read(
                        &hosted,
                        &pair.copy,
                        &format!("{}.v1", operation.function_id),
                        &request
                    )
                    .payload,
                    read(
                        &hosted,
                        &pair.local,
                        &format!("{}.v1", operation.function_id),
                        &request
                    )
                    .payload
                );
                println!(
                    "byte-limited oracle: width={width}, copy={}, local={}, compared common prefix and byte window 1",
                    counts.0, counts.1
                );
                found_different_boundary = true;
            }
            std::fs::remove_file(path).unwrap();
            if found_different_boundary {
                break;
            }
        }
        assert!(
            found_different_boundary,
            "fixture must exercise a different row boundary caused by copy labels"
        );
    }
}
