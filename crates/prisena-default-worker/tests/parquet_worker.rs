#![cfg(feature = "format-parquet")]

use std::collections::BTreeSet;
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use prisena_format_plugin_contract::grpc_wire::{
    AckDisposition, ConnectionDefaultRegion, CredentialAvailability, CredentialKind,
    CredentialMaterial, CustomEndpoint, DelegatedOutputAuthority, GenerationOutputDisposition,
    JobState, LocalSourceAuthority, LocalSourceForm, OwnerKind, OwnerReference, RemoteAddressing,
    RemoteEndpoint, RemoteRegionBinding, RemoteSelectionKind, RemoteSourceAuthority,
    RemoteTransportSecurity, ResultDisposition, SourceAuthority, SupplyCredentialsRequest,
    remote_endpoint, remote_region_binding, source_authority,
};
use prisena_format_plugin_contract::{
    ArtifactIdentity, PlatformIdentity, QueryRunEnvelopeV1, Sha256Digest, WorkerJobSettingsV1,
    WorkerOpenReadPolicyV1, managed_operation_protocol_policy_v1,
};
use prisena_format_plugin_host::{
    FrozenHostJobPolicy, HostJobRequest, WorkerConnection, WorkerConnectionConfig,
    WorkerConnectionError,
};
use prisena_format_worker_runtime::{
    GrpcRuntimeError, GrpcWorkerRuntime, GrpcWorkerRuntimeConfig, JobRuntimePolicy,
};
use prisena_generator::{
    BloomColumns, FormatOptions, GenerationError, GenerationObserver, GenerationSpec, OutputFormat,
    ParquetCompression, ScaleFactor, StatisticsLevel, TpchTable, WriterProgress, generate_parquet,
};

const WORKER_GROUP: &str = "prisena.default-worker.v1";
const PROCESS_EPOCH: &str = "epoch-parquet-test-1";

#[test]
fn open_only_plugin_publishes_the_minimum_parquet_summary() {
    let platform = PlatformIdentity {
        operating_system: std::env::consts::OS.into(),
        architecture: std::env::consts::ARCH.into(),
    };
    let full_catalog = prisena_default_worker::parquet_adapter_runtime_for_tests(&platform)
        .unwrap()
        .0;
    let basic_catalog = prisena_default_worker::parquet_basic_adapter_runtime_for_tests(&platform)
        .unwrap()
        .0;
    let open_schema = |catalog: &prisena_format_plugin_contract::OperationCatalogV1| {
        catalog
            .operations
            .iter()
            .find(|operation| operation.function_id == "parquet.open")
            .unwrap()
            .response_schema_sha256
            .clone()
    };
    assert_ne!(open_schema(&full_catalog), open_schema(&basic_catalog));

    let worker = ConnectedWorker::start_basic();
    let fixture = ParquetFixture::new(TpchTable::Region, inspectable_options());
    let terminal = submit(
        &worker.connection,
        HostJobRequest {
            operation_key: "parquet.open.v1".into(),
            owner: owner(OwnerKind::Open, "window-basic", "open-basic"),
            session_id: None,
            private_request: br#"{}"#.to_vec(),
            source_reference: None,
            connection_revision: None,
            source_authority: Some(local_source("source-basic", &fixture.path)),
            output_authority: None,
        },
        default_policy(),
    );
    assert_succeeded(&terminal);
    let reference = terminal.result.unwrap();
    assert!(reference.published_session.is_some());
    let payload = worker.connection.fetch_result(reference.clone()).unwrap();
    let payload: serde_json::Value = serde_json::from_slice(&payload.private_result).unwrap();
    assert_eq!(
        payload["schemaVersion"],
        "prisena-parquet-basic-open-result-v1"
    );
    let overview = payload["overview"].as_object().unwrap();
    assert_eq!(overview["sourceName"], "region.parquet");
    assert_eq!(
        overview["fileSize"],
        fs::metadata(&fixture.path).unwrap().len()
    );
    assert_eq!(
        overview.keys().map(String::as_str).collect::<BTreeSet<_>>(),
        BTreeSet::from([
            "sessionId",
            "sourceName",
            "sourcePath",
            "sourceRevision",
            "fileSize",
            "modifiedAt",
            "warnings",
        ]),
    );
    assert!(payload.get("structureCoverage").is_none());
    assert_eq!(
        worker.connection.acknowledge_result(reference).unwrap(),
        AckDisposition::Claimed
    );
    worker.stop();
}

#[test]
fn independent_verifier_worker_returns_its_own_open_and_query_profiles() {
    let platform = PlatformIdentity {
        operating_system: std::env::consts::OS.into(),
        architecture: std::env::consts::ARCH.into(),
    };
    let full_catalog = prisena_default_worker::parquet_adapter_runtime_for_tests(&platform)
        .unwrap()
        .0;
    let verifier_catalog =
        prisena_default_worker::parquet_verifier_adapter_runtime_for_tests(&platform)
            .unwrap()
            .0;
    for function_id in ["parquet.open", "parquet.query"] {
        let response = |catalog: &prisena_format_plugin_contract::OperationCatalogV1| {
            catalog
                .operations
                .iter()
                .find(|operation| operation.function_id == function_id)
                .unwrap()
                .response_schema_sha256
                .clone()
        };
        assert_ne!(response(&full_catalog), response(&verifier_catalog));
    }

    let full = ConnectedWorker::start();
    let verifier = ConnectedWorker::start_verifier();
    let fixture = ParquetFixture::new(TpchTable::Region, inspectable_options());
    let source = local_source("source-verifier", &fixture.path);
    let policy = default_policy();
    let open = submit(
        &verifier.connection,
        HostJobRequest {
            operation_key: "parquet.open.v1".into(),
            owner: owner(OwnerKind::Open, "window-verifier", "open-verifier"),
            session_id: None,
            private_request: br#"{}"#.to_vec(),
            source_reference: None,
            connection_revision: None,
            source_authority: Some(source.clone()),
            output_authority: None,
        },
        policy,
    );
    assert_succeeded(&open);
    let reference = open.result.unwrap();
    let session_id = reference
        .published_session
        .as_ref()
        .and_then(|published| published.session_id.clone())
        .unwrap();
    let payload = verifier.connection.fetch_result(reference.clone()).unwrap();
    let opened: serde_json::Value = serde_json::from_slice(&payload.private_result).unwrap();
    assert_eq!(
        opened["schemaVersion"],
        "prisena-parquet-verifier-open-result-v1"
    );
    assert_eq!(
        opened["overview"]["verifierModel"],
        "parquet-verifier-open-v1"
    );
    assert_eq!(opened["overview"]["sourceName"], "region.parquet");
    assert!(opened["overview"].get("rowCount").is_none());
    verifier.connection.acknowledge_result(reference).unwrap();

    let query = submit_session_job(
        &verifier.connection,
        "parquet.query.v1",
        "window-verifier",
        &session_id,
        &source,
        serde_json::json!({"sql": "select r_regionkey from data order by r_regionkey"}),
        policy,
    );
    assert_succeeded(&query);
    let reference = query.result.unwrap();
    let common: QueryRunEnvelopeV1 =
        serde_json::from_slice(reference.query_run_envelope_json.as_deref().unwrap()).unwrap();
    assert_eq!(common.result_coverage.total_rows, 5);
    let payload = verifier.connection.fetch_result(reference.clone()).unwrap();
    let private: serde_json::Value = serde_json::from_slice(&payload.private_result).unwrap();
    assert_eq!(
        private["schemaVersion"],
        "prisena-parquet-verifier-query-result-v1"
    );
    assert_eq!(private["result"]["fields"][0]["label"], "r_regionkey");
    assert_eq!(private["result"]["total"], 5);
    assert_eq!(private["result"]["cells"].as_array().unwrap().len(), 5);
    assert!(private.get("output").is_none());
    assert!(private.get("planEvidence").is_none());
    verifier.connection.acknowledge_result(reference).unwrap();

    let output_parent = tempfile::tempdir().unwrap();
    let generation_id = "generation-verifier";
    let directory_name = "generated-verifier";
    let generated = submit(
        &verifier.connection,
        HostJobRequest {
            operation_key: "parquet.generate.v1".into(),
            owner: owner(OwnerKind::Generation, "window-generation", generation_id),
            session_id: None,
            private_request: serde_json::to_vec(&serde_json::json!({
                "scaleFactor": "0.001", "tables": ["region"], "formats": ["parquet"],
            }))
            .unwrap(),
            source_reference: None,
            connection_revision: None,
            source_authority: None,
            output_authority: Some(output_authority(
                output_parent.path(),
                generation_id,
                directory_name,
            )),
        },
        policy,
    );
    assert_succeeded(&generated);
    let reference = generated.result.unwrap();
    let fetched = verifier.connection.fetch_result(reference.clone()).unwrap();
    let private: serde_json::Value = serde_json::from_slice(&fetched.private_result).unwrap();
    assert_eq!(
        private["schemaVersion"],
        "prisena-parquet-verifier-generation-result-v1"
    );
    assert_eq!(private["outputCount"], 1);
    verifier.connection.acknowledge_result(reference).unwrap();
    let generated_path = output_parent
        .path()
        .join(directory_name)
        .join("parquet/region.parquet");
    let generated_source = local_source("source-verifier-generated", &generated_path);
    let generated_session = open_session(
        &verifier.connection,
        "window-verifier",
        "open-verifier-generated",
        generated_source.clone(),
        policy,
    );
    let readback = submit_session_job(
        &verifier.connection,
        "parquet.query.v1",
        "window-verifier",
        &generated_session,
        &generated_source,
        serde_json::json!({"sql": "select count(*) as total from data"}),
        policy,
    );
    assert_succeeded(&readback);
    let reference = readback.result.unwrap();
    let fetched = verifier.connection.fetch_result(reference.clone()).unwrap();
    let private: serde_json::Value = serde_json::from_slice(&fetched.private_result).unwrap();
    assert_eq!(private["result"]["cells"][0][0], "5");
    verifier.connection.acknowledge_result(reference).unwrap();

    let full_session = open_session(
        &full.connection,
        "window-full",
        "open-full",
        local_source("source-full", &fixture.path),
        policy,
    );
    let full_query = submit_session_job(
        &full.connection,
        "parquet.query.v1",
        "window-full",
        &full_session,
        &local_source("source-full", &fixture.path),
        serde_json::json!({"sql": "select count(*) from data"}),
        policy,
    );
    assert_succeeded(&full_query);
    let reference = full_query.result.unwrap();
    let payload = full.connection.fetch_result(reference.clone()).unwrap();
    let private: serde_json::Value = serde_json::from_slice(&payload.private_result).unwrap();
    assert_eq!(
        private["schemaVersion"],
        "prisena-datafusion-query-result-v1"
    );
    assert!(private["output"]["execution"]["planEvidence"].is_object());
    full.connection.acknowledge_result(reference).unwrap();
    verifier.stop();
    full.stop();
}

#[test]
fn verifier_controls_are_deterministic_and_leave_other_plugins_running() {
    let full = ConnectedWorker::start();
    let verifier = ConnectedWorker::start_verifier();
    let fixture = ParquetFixture::new(TpchTable::Region, inspectable_options());
    let policy = default_policy();
    let source = local_source("source-controls", &fixture.path);
    let session = open_session(
        &verifier.connection,
        "window-controls",
        "open-controls",
        source.clone(),
        policy,
    );
    let query_request = |sql: &str| HostJobRequest {
        operation_key: "parquet.query.v1".into(),
        owner: owner(OwnerKind::Session, "window-controls", &session),
        session_id: Some(session.clone()),
        private_request: serde_json::to_vec(&serde_json::json!({ "sql": sql })).unwrap(),
        source_reference: source.source_reference.clone(),
        connection_revision: None,
        source_authority: None,
        output_authority: None,
    };

    // The held Job acknowledges its phase before any cancellation is sent, so
    // the cancel below provably lands on running verifier work.
    let prepared = verifier
        .connection
        .prepare_job_with_policy(
            query_request("/* prisena-verifier:hold */ select count(*) from data"),
            policy,
        )
        .unwrap();
    let held = verifier
        .connection
        .submit_prepared(&prepared)
        .unwrap()
        .job
        .unwrap();
    wait_for_phase(&verifier.connection, &held, "verifierHold");

    // Another plugin's Worker runs a complete Query and a Generate while the
    // verifier Job is still running: a real overlap, not two fast completions.
    let full_source = local_source("source-controls-full", &fixture.path);
    let full_session = open_session(
        &full.connection,
        "window-controls-full",
        "open-controls-full",
        full_source.clone(),
        policy,
    );
    let full_query = submit_session_job(
        &full.connection,
        "parquet.query.v1",
        "window-controls-full",
        &full_session,
        &full_source,
        serde_json::json!({"sql": "/* prisena-verifier:hold */ select count(*) as total from data"}),
        policy,
    );
    assert_succeeded(&full_query);
    let reference = full_query.result.unwrap();
    let payload = full.connection.fetch_result(reference.clone()).unwrap();
    let private: serde_json::Value = serde_json::from_slice(&payload.private_result).unwrap();
    assert_eq!(private["output"]["execution"]["totalRows"], 1);
    full.connection.acknowledge_result(reference).unwrap();
    let output_parent = tempfile::tempdir().unwrap();
    let generated = submit(
        &full.connection,
        HostJobRequest {
            operation_key: "parquet.generate.v1".into(),
            owner: owner(
                OwnerKind::Generation,
                "window-generation",
                "generation-controls",
            ),
            session_id: None,
            private_request: serde_json::to_vec(&serde_json::json!({
                "scaleFactor": "0.001", "tables": ["region"], "formats": ["parquet"],
            }))
            .unwrap(),
            source_reference: None,
            connection_revision: None,
            source_authority: None,
            output_authority: Some(output_authority(
                output_parent.path(),
                "generation-controls",
                "generated-during-hold",
            )),
        },
        policy,
    );
    assert_succeeded(&generated);
    let reference = generated.result.unwrap();
    full.connection.fetch_result(reference.clone()).unwrap();
    full.connection.acknowledge_result(reference).unwrap();
    let still_held = verifier
        .connection
        .poll_jobs(vec![held.clone()])
        .unwrap()
        .jobs
        .pop()
        .unwrap();
    assert_eq!(
        JobState::try_from(still_held.state).unwrap(),
        JobState::Running
    );

    assert_eq!(
        verifier
            .connection
            .cancel_job(None, Some(held.clone()))
            .unwrap(),
        AckDisposition::Fenced
    );
    let canceled = verifier.connection.wait_for_terminal(&held).unwrap();
    assert_eq!(
        JobState::try_from(canceled.state).unwrap(),
        JobState::Canceled
    );
    assert!(canceled.result.is_none());

    // The deterministic failure fails only its own Job with a stable code.
    let failed = submit(
        &verifier.connection,
        query_request("/* prisena-verifier:fail */ select 1"),
        policy,
    );
    assert_eq!(JobState::try_from(failed.state).unwrap(), JobState::Failed);
    assert_eq!(
        failed
            .failure
            .as_ref()
            .and_then(|failure| failure.code.as_deref()),
        Some("verifierInjectedFailure")
    );
    assert!(failed.result.is_none());

    // The Session survives both controls and still executes a real Query.
    let after = submit(
        &verifier.connection,
        query_request("select count(*) as total from data"),
        policy,
    );
    assert_succeeded(&after);
    let reference = after.result.unwrap();
    let payload = verifier.connection.fetch_result(reference.clone()).unwrap();
    let private: serde_json::Value = serde_json::from_slice(&payload.private_result).unwrap();
    assert_eq!(private["result"]["cells"][0][0], "5");
    verifier.connection.acknowledge_result(reference).unwrap();
    verifier.stop();
    full.stop();
}

/// P08 measurement harness, run explicitly: a Query whose retained result is
/// close to the default 8 MiB payload limit, timed through the real Worker
/// runtime and Host gRPC lanes. It prints bounded samples and writes one
/// payload for the frontend decode measurement; it asserts no speed.
#[test]
#[ignore = "explicit P08 measurement of a near-capacity Query result path"]
fn measure_near_capacity_query_result_path() {
    let worker = ConnectedWorker::start();
    let fixture = ParquetFixture::new(TpchTable::Region, inspectable_options());
    let policy = default_policy();
    let source = local_source("source-p08", &fixture.path);
    let session = open_session(
        &worker.connection,
        "window-p08",
        "open-p08",
        source.clone(),
        policy,
    );
    // Five Region rows joined four ways yield 625 rows; 500 are retained.
    let width = std::env::var("PRISENA_P08_CELL_CHARACTERS")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(3_000);
    let sql = format!(
        "select repeat('x', {width}) as c0, repeat('y', {width}) as c1, \
         repeat('z', {width}) as c2, repeat('w', {width}) as c3 \
         from data a, data b, data c, data d"
    );
    let samples = std::env::var("PRISENA_P08_SAMPLES")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(20);
    for sample in 0..=samples {
        let started = Instant::now();
        let terminal = submit_session_job(
            &worker.connection,
            "parquet.query.v1",
            "window-p08",
            &session,
            &source,
            serde_json::json!({ "sql": &sql }),
            policy,
        );
        let terminal_ms = started.elapsed().as_secs_f64() * 1000.0;
        assert_succeeded(&terminal);
        let timing = terminal.worker_timing.unwrap_or_default();
        let reference = terminal.result.unwrap();
        let fetch_started = Instant::now();
        let fetched = worker.connection.fetch_result(reference.clone()).unwrap();
        let fetch_ms = fetch_started.elapsed().as_secs_f64() * 1000.0;
        let ack_started = Instant::now();
        worker.connection.acknowledge_result(reference).unwrap();
        let ack_ms = ack_started.elapsed().as_secs_f64() * 1000.0;
        let retained = fetched
            .query_run
            .as_ref()
            .map(|run| run.result_coverage.retained_rows)
            .unwrap_or_default();
        // Sample 0 is the warm-up and is reported but not pooled.
        println!(
            "P08 sample={sample} bytes={} retainedRows={retained} \
             workerExecuteMs={:.3} workerFinalizeMs={:.3} submitToTerminalMs={terminal_ms:.3} \
             hostFetchMs={fetch_ms:.3} ackMs={ack_ms:.3}",
            fetched.private_result.len(),
            timing.execution_micros.unwrap_or_default() as f64 / 1000.0,
            timing.finalization_micros.unwrap_or_default() as f64 / 1000.0,
        );
        if sample == samples
            && let Ok(path) = std::env::var("PRISENA_P08_PAYLOAD")
        {
            fs::write(path, &fetched.private_result).unwrap();
        }
    }
    worker.stop();
}

#[test]
fn public_worker_runs_the_complete_local_parquet_session() {
    let worker = ConnectedWorker::start();
    let fixture = ParquetFixture::new(TpchTable::Region, inspectable_options());
    let source = local_source("source-local-complete", &fixture.path);
    let policy = FrozenHostJobPolicy::new(
        0,
        WorkerJobSettingsV1 {
            result_rows: 2,
            ..WorkerJobSettingsV1::default()
        },
        WorkerOpenReadPolicyV1::default(),
    )
    .unwrap();

    let terminal = submit(
        &worker.connection,
        HostJobRequest {
            operation_key: "parquet.open.v1".into(),
            owner: owner(OwnerKind::Open, "window-local", "open-local"),
            session_id: None,
            private_request: br#"{}"#.to_vec(),
            source_reference: None,
            connection_revision: None,
            source_authority: Some(source.clone()),
            output_authority: None,
        },
        policy,
    );
    assert_succeeded(&terminal);
    let reference = terminal.result.unwrap();
    let session_id = reference
        .published_session
        .as_ref()
        .and_then(|session| session.session_id.clone())
        .unwrap();
    let opened = worker.connection.fetch_result(reference.clone()).unwrap();
    let opened: serde_json::Value = serde_json::from_slice(&opened.private_result).unwrap();
    assert_eq!(opened["schemaVersion"], "prisena-parquet-open-result-v1");
    assert_eq!(opened["overview"]["rowCount"], 5);
    assert_eq!(opened["structureCoverage"]["complete"], true);
    assert!(opened["structureCoverage"]["pages"].as_u64().unwrap() > 0);
    assert_eq!(opened["appliedOpenBudget"]["status"], "applied");
    assert_eq!(opened["retainedAccount"]["scope"], "workerSession");
    assert_eq!(
        worker.connection.acknowledge_result(reference).unwrap(),
        AckDisposition::Claimed
    );

    let schema = project(
        &worker.connection,
        "parquet.schema.v1",
        &session_id,
        serde_json::json!({}),
    );
    assert_eq!(schema["status"], "available");
    assert!(!schema["items"].as_array().unwrap().is_empty());

    let row_groups = project(
        &worker.connection,
        "parquet.row-groups.v1",
        &session_id,
        serde_json::json!({"offset": 0, "limit": 10_000}),
    );
    assert_eq!(row_groups["status"], "available");
    assert_eq!(row_groups["total"], 3);
    assert_eq!(
        row_groups["limit"],
        WorkerOpenReadPolicyV1::default().evidence_window_rows
    );
    let columns = project(
        &worker.connection,
        "parquet.column-chunks.v1",
        &session_id,
        serde_json::json!({"rowGroup": 0, "offset": 0, "limit": 100}),
    );
    assert_eq!(columns["status"], "available");
    assert!(columns["total"].as_u64().unwrap() > 0);
    let pages = project(
        &worker.connection,
        "parquet.pages.v1",
        &session_id,
        serde_json::json!({"rowGroup": 0, "column": 0, "offset": 0, "limit": 100}),
    );
    assert_eq!(pages["status"], "available");
    assert!(pages["total"].as_u64().unwrap() > 0);
    let quick_look = project(
        &worker.connection,
        "parquet.quick-look.v1",
        &session_id,
        serde_json::json!({"subject": {"kind": "target"}, "detail": "folded"}),
    );
    assert_eq!(quick_look["coverage"]["kind"], "complete");
    assert!(!quick_look["cells"].as_array().unwrap().is_empty());

    let preview = submit_session_job(
        &worker.connection,
        "parquet.preview.v1",
        "window-local",
        &session_id,
        &source,
        serde_json::json!({"scope": {"kind": "file"}, "offset": 0, "limit": 3}),
        policy,
    );
    assert_succeeded(&preview);
    let preview_reference = preview.result.unwrap();
    let preview_result = worker
        .connection
        .fetch_result(preview_reference.clone())
        .unwrap();
    let preview: serde_json::Value =
        serde_json::from_slice(&preview_result.private_result).unwrap();
    assert_eq!(preview["kind"], "rows");
    assert_eq!(preview["total"], 5);
    assert_eq!(preview["rows"].as_array().unwrap().len(), 3);
    worker
        .connection
        .acknowledge_result(preview_reference)
        .unwrap();

    let detail = submit_session_job(
        &worker.connection,
        "parquet.page-introspect.v1",
        "window-local",
        &session_id,
        &source,
        serde_json::json!({"rowGroup": 0, "column": 0, "page": 0}),
        policy,
    );
    assert_succeeded(&detail);
    let detail_reference = detail.result.unwrap();
    let detail_result = worker
        .connection
        .fetch_result(detail_reference.clone())
        .unwrap();
    let detail: serde_json::Value = serde_json::from_slice(&detail_result.private_result).unwrap();
    assert_eq!(detail["evidenceOrigin"], "native");
    assert!(detail["storage"]["sampledBytes"].as_u64().unwrap() > 0);
    worker
        .connection
        .acknowledge_result(detail_reference)
        .unwrap();

    let query = submit_session_job(
        &worker.connection,
        "parquet.query.v1",
        "window-local",
        &session_id,
        &source,
        serde_json::json!({"sql": "select r_regionkey, r_name from data order by r_regionkey"}),
        policy,
    );
    assert_succeeded(&query);
    let timing = query
        .worker_timing
        .as_ref()
        .expect("Query timing observation");
    assert!(timing.execution_micros.is_some());
    assert!(timing.finalization_micros.is_some());
    assert_eq!(
        timing.private_result_bytes,
        query.result.as_ref().map(|result| result.encoded_bytes)
    );
    let query_reference = query.result.unwrap();
    let common: QueryRunEnvelopeV1 =
        serde_json::from_slice(query_reference.query_run_envelope_json.as_deref().unwrap())
            .unwrap();
    assert_eq!(common.engine.engine_id, "datafusion");
    assert_eq!(common.result_coverage.total_rows, 5);
    assert_eq!(common.result_coverage.retained_rows, 2);
    assert!(common.result_coverage.complete_execution);
    assert!(common.target.revision.starts_with("revision-"));
    let query_result = worker
        .connection
        .fetch_result(query_reference.clone())
        .unwrap();
    let query_result: serde_json::Value =
        serde_json::from_slice(&query_result.private_result).unwrap();
    assert_eq!(
        query_result["targetRevision"],
        opened["overview"]["sourceRevision"]
    );
    assert_eq!(query_result["output"]["execution"]["totalRows"], 5);
    assert_eq!(
        query_result["output"]["execution"]["rows"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert!(
        !query_result["output"]["execution"]["planEvidence"]["artifacts"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert!(
        !query_result["output"]["execution"]["batches"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert!(
        !query_result["output"]["observedEngineOptions"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    worker
        .connection
        .acknowledge_result(query_reference)
        .unwrap();

    assert_eq!(
        worker
            .connection
            .release_session(
                owner(OwnerKind::Session, "window-local", &session_id),
                session_id.clone(),
            )
            .unwrap(),
        AckDisposition::Released
    );
    assert_eq!(
        worker
            .connection
            .project_retained("parquet.schema.v1", session_id, br#"{}"#.to_vec(),)
            .unwrap_err(),
        WorkerConnectionError::NotFound
    );
    worker.stop();
}

#[test]
#[ignore = "explicit compute-heavy Parquet Query cancellation gate"]
fn canceling_a_compute_heavy_parquet_query_keeps_the_worker_and_session_usable() {
    let worker = ConnectedWorker::start();
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../test-data/prisena-demo.parquet");
    let source = local_source("source-query-cpu", &fixture);
    let policy = default_policy();
    let session_id = open_session(
        &worker.connection,
        "window-query-cpu",
        "open-query-cpu",
        source.clone(),
        policy,
    );
    // Three 6,000-row scans feed a very large arithmetic aggregate. Once
    // execution has begun, cancellation must reach the engine future itself;
    // rejecting a later file read or result publication alone is insufficient.
    let prepared = worker.connection.prepare_job_with_policy(
        HostJobRequest {
            operation_key: "parquet.query.v1".into(),
            owner: owner(OwnerKind::Session, "window-query-cpu", &session_id),
            session_id: Some(session_id.clone()),
            private_request: serde_json::to_vec(&serde_json::json!({
                "sql": "select sum(a.trip_distance + b.trip_distance + c.trip_distance) from data a cross join data b cross join data c"
            })).unwrap(),
            source_reference: source.source_reference.clone(),
            connection_revision: None,
            source_authority: None,
            output_authority: None,
        },
        policy,
    ).unwrap();
    let job = worker
        .connection
        .submit_prepared(&prepared)
        .unwrap()
        .job
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let snapshot = worker
            .connection
            .poll_jobs(vec![job.clone()])
            .unwrap()
            .jobs
            .pop()
            .unwrap();
        let state = JobState::try_from(snapshot.state).unwrap();
        if state == JobState::Running
            && snapshot
                .progress
                .as_ref()
                .and_then(|progress| progress.phase.as_deref())
                == Some("execute")
        {
            break;
        }
        assert!(
            matches!(state, JobState::Queued | JobState::Running),
            "compute Query ended before its execute phase: {state:?}"
        );
        assert!(
            Instant::now() < deadline,
            "compute Query never entered execution"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
    // Cancel after the engine has spent time processing Join output, not merely
    // while it is still reading the first source batch.
    std::thread::sleep(Duration::from_secs(3));
    let cancel_started = Instant::now();
    assert_eq!(
        worker
            .connection
            .cancel_job(None, Some(job.clone()))
            .unwrap(),
        AckDisposition::Fenced,
    );
    let terminal = worker.connection.wait_for_terminal(&job).unwrap();
    assert!(
        cancel_started.elapsed() < Duration::from_secs(15),
        "cooperative Join cancellation exceeded the expected drain window"
    );
    assert_eq!(
        JobState::try_from(terminal.state).unwrap(),
        JobState::Canceled
    );
    assert!(
        terminal.result.is_none(),
        "a canceled Query cannot publish a Run"
    );
    let next = submit_session_job(
        &worker.connection,
        "parquet.query.v1",
        "window-query-cpu",
        &session_id,
        &source,
        serde_json::json!({ "sql": "select count(*) from data" }),
        policy,
    );
    assert_succeeded(&next);
    worker.stop();
}

#[test]
#[ignore = "requires create-only wide fixture from generate_plugin_perf_fixture"]
fn wide_parquet_fixture_supports_a_complete_worker_query() {
    let fixture = std::path::PathBuf::from(
        std::env::var("PRISENA_WIDE_PARQUET_FIXTURE").expect("wide fixture path"),
    );
    let worker = ConnectedWorker::start();
    let source = local_source("source-wide-query", &fixture);
    let policy = default_policy();
    let session_id = open_session(
        &worker.connection,
        "window-wide-query",
        "open-wide-query",
        source.clone(),
        policy,
    );
    let result = submit_session_job(
        &worker.connection,
        "parquet.query.v1",
        "window-wide-query",
        &session_id,
        &source,
        serde_json::json!({ "sql": "select count(*) as n, sum(c000) as total from data" }),
        policy,
    );
    assert_succeeded(&result);
    let reference = result.result.unwrap();
    let common: QueryRunEnvelopeV1 =
        serde_json::from_slice(reference.query_run_envelope_json.as_deref().unwrap()).unwrap();
    assert_eq!(common.result_coverage.total_rows, 1);
    assert!(common.result_coverage.complete_execution);
    let fetched = worker.connection.fetch_result(reference.clone()).unwrap();
    let private: serde_json::Value = serde_json::from_slice(&fetched.private_result).unwrap();
    assert_eq!(private["output"]["execution"]["rows"][0][0], "96000");
    assert_eq!(private["output"]["execution"]["rows"][0][1], "142846512000");
    worker.connection.acknowledge_result(reference).unwrap();
    worker.stop();
}

#[test]
fn query_results_follow_the_frozen_result_payload_policy() {
    let worker = ConnectedWorker::start();
    let fixture = ParquetFixture::new(TpchTable::Region, inspectable_options());
    let source = local_source("source-result-policy", &fixture.path);
    // Four 1,500-character columns in 500 retained rows encode to about 3 MB:
    // above the former fixed 2 MiB declaration and within the default 8 MiB
    // `resultPayloadMib` (#498).
    let sql = "select repeat('x', 1500) as a, repeat('x', 1500) as b, \
        repeat('x', 1500) as c, repeat('x', 1500) as d \
        from data a cross join data b cross join data c cross join data d";
    let policy = default_policy();
    let session_id = open_session(
        &worker.connection,
        "window-result-policy",
        "open-result-policy",
        source.clone(),
        policy,
    );
    let within_default = submit_session_job(
        &worker.connection,
        "parquet.query.v1",
        "window-result-policy",
        &session_id,
        &source,
        serde_json::json!({"sql": sql}),
        policy,
    );
    assert_succeeded(&within_default);
    let reference = within_default.result.unwrap();
    let run: QueryRunEnvelopeV1 =
        serde_json::from_slice(reference.query_run_envelope_json.as_deref().unwrap()).unwrap();
    assert!(run.result_coverage.result_payload_bytes > 2 * 1024 * 1024);
    assert_eq!(
        run.result_coverage.result_payload_limit_bytes,
        8 * 1024 * 1024
    );
    worker.connection.fetch_result(reference.clone()).unwrap();
    worker.connection.acknowledge_result(reference).unwrap();

    // A 1 MiB policy narrows every declaration instead of refusing it: Open
    // still publishes, and only a Query result above 1 MiB fails.
    let narrow = FrozenHostJobPolicy::new(
        0,
        WorkerJobSettingsV1 {
            result_payload_mib: 1,
            ..WorkerJobSettingsV1::default()
        },
        WorkerOpenReadPolicyV1::default(),
    )
    .unwrap();
    let narrow_source = local_source("source-result-policy-narrow", &fixture.path);
    let narrow_session = open_session(
        &worker.connection,
        "window-result-policy",
        "open-result-policy-narrow",
        narrow_source.clone(),
        narrow,
    );
    let oversized = submit_session_job(
        &worker.connection,
        "parquet.query.v1",
        "window-result-policy",
        &narrow_session,
        &narrow_source,
        serde_json::json!({"sql": sql}),
        narrow,
    );
    assert_eq!(
        JobState::try_from(oversized.state).unwrap(),
        JobState::Failed
    );
    assert_eq!(
        oversized
            .failure
            .as_ref()
            .and_then(|failure| failure.code.as_deref()),
        Some("resultTooLarge")
    );
    let small = submit_session_job(
        &worker.connection,
        "parquet.query.v1",
        "window-result-policy",
        &narrow_session,
        &narrow_source,
        serde_json::json!({"sql": "select count(*) as n from data"}),
        narrow,
    );
    assert_succeeded(&small);
    let reference = small.result.unwrap();
    let run: QueryRunEnvelopeV1 =
        serde_json::from_slice(reference.query_run_envelope_json.as_deref().unwrap()).unwrap();
    assert_eq!(run.result_coverage.result_payload_limit_bytes, 1024 * 1024);
    worker.connection.fetch_result(reference.clone()).unwrap();
    worker.connection.acknowledge_result(reference).unwrap();
    worker.stop();
}

#[test]
fn oversized_query_result_fails_only_its_job_and_keeps_the_session_usable() {
    let worker = ConnectedWorker::start();
    let fixture = ParquetFixture::new(TpchTable::Region, inspectable_options());
    let source = local_source("source-query-size", &fixture.path);
    let policy = default_policy();
    let session_id = open_session(
        &worker.connection,
        "window-query-size",
        "open-query-size",
        source.clone(),
        policy,
    );
    // Five 4,096-character columns in 500 retained rows exceed the default
    // 8 MiB payload budget. The same valid SQL succeeds with one retained row.
    let sql = "select repeat('x', 4096) as a, repeat('x', 4096) as b, \
        repeat('x', 4096) as c, repeat('x', 4096) as d, repeat('x', 4096) as e \
        from data a cross join data b cross join data c cross join data d";
    let small_policy = FrozenHostJobPolicy::new(
        0,
        WorkerJobSettingsV1 {
            result_rows: 1,
            ..WorkerJobSettingsV1::default()
        },
        WorkerOpenReadPolicyV1::default(),
    )
    .unwrap();
    let small = submit_session_job(
        &worker.connection,
        "parquet.query.v1",
        "window-query-size",
        &session_id,
        &source,
        serde_json::json!({"sql": sql}),
        small_policy,
    );
    assert_succeeded(&small);
    let reference = small.result.unwrap();
    let run: QueryRunEnvelopeV1 =
        serde_json::from_slice(reference.query_run_envelope_json.as_deref().unwrap()).unwrap();
    assert_eq!(run.result_coverage.total_rows, 625);
    assert_eq!(run.result_coverage.retained_rows, 1);
    worker.connection.fetch_result(reference.clone()).unwrap();
    worker.connection.acknowledge_result(reference).unwrap();

    let oversized = submit_session_job(
        &worker.connection,
        "parquet.query.v1",
        "window-query-size",
        &session_id,
        &source,
        serde_json::json!({"sql": sql}),
        policy,
    );
    assert_eq!(
        JobState::try_from(oversized.state).unwrap(),
        JobState::Failed
    );
    assert_eq!(
        oversized
            .failure
            .as_ref()
            .and_then(|failure| failure.code.as_deref()),
        Some("resultTooLarge")
    );
    assert!(oversized.result.is_none());
    assert!(worker.connection.is_live());
    let schema = project(
        &worker.connection,
        "parquet.schema.v1",
        &session_id,
        serde_json::json!({}),
    );
    assert_eq!(schema["status"], "available");
    let subsequent = submit_session_job(
        &worker.connection,
        "parquet.query.v1",
        "window-query-size",
        &session_id,
        &source,
        serde_json::json!({"sql": "select count(*) as total from data"}),
        policy,
    );
    assert_succeeded(&subsequent);
    let reference = subsequent.result.unwrap();
    let result = worker.connection.fetch_result(reference.clone()).unwrap();
    let result: serde_json::Value = serde_json::from_slice(&result.private_result).unwrap();
    assert_eq!(result["output"]["execution"]["rows"][0][0], "5");
    worker.connection.acknowledge_result(reference).unwrap();
    worker.stop();
}

#[test]
fn public_worker_keeps_windows_independent_and_rejects_revision_drift() {
    let worker = ConnectedWorker::start();
    let first = ParquetFixture::new(TpchTable::Region, inspectable_options());
    let second = ParquetFixture::new(TpchTable::Nation, inspectable_options());
    let first_source = local_source("source-window-a", &first.path);
    let second_source = local_source("source-window-b", &second.path);
    let policy = default_policy();
    let first_session = open_session(
        &worker.connection,
        "window-a",
        "open-a",
        first_source.clone(),
        policy,
    );
    let second_session = open_session(
        &worker.connection,
        "window-b",
        "open-b",
        second_source.clone(),
        policy,
    );

    fs::copy(&second.path, &first.path).unwrap();
    let drifted = submit_session_job(
        &worker.connection,
        "parquet.preview.v1",
        "window-a",
        &first_session,
        &first_source,
        serde_json::json!({"scope": {"kind": "file"}, "offset": 0, "limit": 1}),
        policy,
    );
    assert_eq!(JobState::try_from(drifted.state).unwrap(), JobState::Failed);
    assert_eq!(
        drifted
            .failure
            .as_ref()
            .and_then(|failure| failure.code.as_deref()),
        Some("sourceChanged")
    );

    let latest_source = local_source("source-window-a-latest", &first.path);
    let latest_session = open_session(
        &worker.connection,
        "window-a",
        "open-a-latest",
        latest_source,
        policy,
    );
    let latest_schema = project(
        &worker.connection,
        "parquet.schema.v1",
        &latest_session,
        serde_json::json!({}),
    );
    assert_eq!(latest_schema["items"].as_array().unwrap().len(), 4);

    let unaffected = submit_session_job(
        &worker.connection,
        "parquet.preview.v1",
        "window-b",
        &second_session,
        &second_source,
        serde_json::json!({"scope": {"kind": "file"}, "offset": 0, "limit": 1}),
        policy,
    );
    assert_succeeded(&unaffected);
    let reference = unaffected.result.unwrap();
    worker.connection.fetch_result(reference.clone()).unwrap();
    worker.connection.acknowledge_result(reference).unwrap();

    assert_eq!(
        worker
            .connection
            .release_owner(owner(OwnerKind::Process, "window-a", "window-a-process"))
            .unwrap(),
        AckDisposition::Released
    );
    let second_schema = project(
        &worker.connection,
        "parquet.schema.v1",
        &second_session,
        serde_json::json!({}),
    );
    assert_eq!(second_schema["status"], "available");
    worker.stop();
}

#[test]
fn public_worker_generates_with_all_parquet_controls_and_never_replaces_output() {
    let worker = ConnectedWorker::start();
    let parent = tempfile::tempdir().unwrap();
    let generation_id = "generation-parquet-options";
    let directory_name = "tpch-parquet-options";
    let authority = output_authority(parent.path(), generation_id, directory_name);
    let options = serde_json::json!({
        "rowGroupRows": 2,
        "pageKiB": 1,
        "pageRows": 1,
        "compression": "gzip",
        "dictionary": false,
        "statistics": "chunk",
        "offsetIndex": false,
        "bloomColumns": "all",
        "bloomFpp": 0.025
    });
    let request = serde_json::json!({
        "scaleFactor": "0.001",
        "tables": ["region"],
        "formats": ["parquet"],
        "formatOptions": {"parquet": options}
    });
    let terminal = submit(
        &worker.connection,
        HostJobRequest {
            operation_key: "parquet.generate.v1".into(),
            owner: owner(OwnerKind::Generation, "window-generation", generation_id),
            session_id: None,
            private_request: serde_json::to_vec(&request).unwrap(),
            source_reference: None,
            connection_revision: None,
            source_authority: None,
            output_authority: Some(authority),
        },
        default_policy(),
    );
    assert_succeeded(&terminal);
    assert_eq!(
        GenerationOutputDisposition::try_from(terminal.generation_output_disposition).unwrap(),
        GenerationOutputDisposition::Published
    );
    let reference = terminal.result.unwrap();
    let result = worker.connection.fetch_result(reference.clone()).unwrap();
    let envelope = result.generation_result.unwrap();
    assert_eq!(envelope.generation_id, generation_id);
    assert_eq!(envelope.directory_name, directory_name);
    assert_eq!(envelope.outputs.len(), 1);
    let private: serde_json::Value = serde_json::from_slice(&result.private_result).unwrap();
    assert_eq!(private["complete"], true);
    assert_eq!(private["formatOptions"], options);
    worker.connection.acknowledge_result(reference).unwrap();
    let published = parent
        .path()
        .join(directory_name)
        .join("parquet/region.parquet");
    let original = fs::read(&published).unwrap();
    let generated_source = local_source("source-generated-readback", &published);
    let generated_policy = default_policy();
    let generated_session = open_session(
        &worker.connection,
        "window-generation",
        "open-generated-readback",
        generated_source.clone(),
        generated_policy,
    );
    let readback = submit_session_job(
        &worker.connection,
        "parquet.preview.v1",
        "window-generation",
        &generated_session,
        &generated_source,
        serde_json::json!({"scope": {"kind": "file"}, "offset": 0, "limit": 5}),
        generated_policy,
    );
    assert_succeeded(&readback);
    let readback_reference = readback.result.unwrap();
    let readback_result = worker
        .connection
        .fetch_result(readback_reference.clone())
        .unwrap();
    let readback_result: serde_json::Value =
        serde_json::from_slice(&readback_result.private_result).unwrap();
    assert_eq!(readback_result["total"], 5);
    worker
        .connection
        .acknowledge_result(readback_reference)
        .unwrap();

    let collision_id = "generation-parquet-collision";
    let collision = worker
        .connection
        .prepare_job_with_policy(
            HostJobRequest {
                operation_key: "parquet.generate.v1".into(),
                owner: owner(OwnerKind::Generation, "window-generation", collision_id),
                session_id: None,
                private_request: serde_json::to_vec(&request).unwrap(),
                source_reference: None,
                connection_revision: None,
                source_authority: None,
                output_authority: Some(output_authority(
                    parent.path(),
                    collision_id,
                    directory_name,
                )),
            },
            default_policy(),
        )
        .unwrap();
    assert_eq!(
        worker.connection.submit_prepared(&collision).unwrap_err(),
        WorkerConnectionError::InvalidRequest
    );
    assert_eq!(fs::read(published).unwrap(), original);
    assert!(parent.path().read_dir().unwrap().all(|entry| {
        !entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".prisena-generating-")
    }));
    worker.stop();
}

#[test]
fn public_worker_generates_all_parquet_tables() {
    let worker = ConnectedWorker::start();
    let parent = tempfile::tempdir().unwrap();
    let generation_id = "generation-parquet-all-tables";
    let request = serde_json::json!({
        "scaleFactor": "0.001",
        "tables": ["region", "nation", "supplier", "customer", "part", "partsupp", "orders", "lineitem"],
        "formats": ["parquet"],
    });
    let terminal = submit(
        &worker.connection,
        HostJobRequest {
            operation_key: "parquet.generate.v1".into(),
            owner: owner(OwnerKind::Generation, "window-generation", generation_id),
            session_id: None,
            private_request: serde_json::to_vec(&request).unwrap(),
            source_reference: None,
            connection_revision: None,
            source_authority: None,
            output_authority: Some(output_authority(
                parent.path(),
                generation_id,
                "generated-all-tables",
            )),
        },
        default_policy(),
    );
    assert_succeeded(&terminal);
    let reference = terminal.result.unwrap();
    let result = worker.connection.fetch_result(reference.clone()).unwrap();
    assert_eq!(result.generation_result.unwrap().outputs.len(), 8);
    worker.connection.acknowledge_result(reference).unwrap();
    worker.stop();
}

#[test]
fn public_worker_cancels_parquet_generation_and_surfaces_worker_loss() {
    let mut worker = ConnectedWorker::start();
    let parent = tempfile::tempdir().unwrap();
    let generation_id = "generation-parquet-cancel";
    let prepared = worker
        .connection
        .prepare_job_with_policy(
            HostJobRequest {
                operation_key: "parquet.generate.v1".into(),
                owner: owner(OwnerKind::Generation, "window-cancel", generation_id),
                session_id: None,
                private_request: serde_json::to_vec(&serde_json::json!({
                    "scaleFactor": "1",
                    "tables": ["lineitem"],
                    "formats": ["parquet"]
                }))
                .unwrap(),
                source_reference: None,
                connection_revision: None,
                source_authority: None,
                output_authority: Some(output_authority(
                    parent.path(),
                    generation_id,
                    "tpch-canceled",
                )),
            },
            default_policy(),
        )
        .unwrap();
    let job = worker
        .connection
        .submit_prepared(&prepared)
        .unwrap()
        .job
        .unwrap();
    assert_eq!(
        worker
            .connection
            .cancel_job(None, Some(job.clone()))
            .unwrap(),
        AckDisposition::Fenced
    );
    let terminal = worker.connection.wait_for_terminal(&job).unwrap();
    assert_eq!(
        JobState::try_from(terminal.state).unwrap(),
        JobState::Canceled
    );
    assert!(!parent.path().join("tpch-canceled").exists());
    assert_eq!(parent.path().read_dir().unwrap().count(), 0);

    worker.kill();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while worker.connection.is_live() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert!(!worker.connection.is_live());
    assert_eq!(
        worker.connection.poll_jobs(vec![job]).unwrap_err(),
        WorkerConnectionError::WorkerLost
    );
    worker.stop();
}

#[test]
fn public_worker_uses_fresh_remote_credentials_and_rejects_revision_drift() {
    let worker = ConnectedWorker::start();
    let local = ParquetFixture::new(TpchTable::Region, inspectable_options());
    let remote = RemoteFixture::new(fs::read(&local.path).unwrap());
    let source = remote_source("source-remote", "connection-revision-remote", &remote);
    let policy = default_policy();
    let opened = submit_with_anonymous_credentials(
        &worker.connection,
        HostJobRequest {
            operation_key: "parquet.open.v1".into(),
            owner: owner(OwnerKind::Open, "window-remote", "open-remote"),
            session_id: None,
            private_request: br#"{}"#.to_vec(),
            source_reference: None,
            connection_revision: None,
            source_authority: Some(source.clone()),
            output_authority: None,
        },
        policy,
        "credential-generation-open",
    );
    assert_succeeded(&opened);
    let reference = opened.result.unwrap();
    let session_id = reference
        .published_session
        .as_ref()
        .and_then(|session| session.session_id.clone())
        .unwrap();
    let result = worker.connection.fetch_result(reference.clone()).unwrap();
    let result: serde_json::Value = serde_json::from_slice(&result.private_result).unwrap();
    assert_eq!(result["overview"]["rowCount"], 5);
    let first_revision = result["overview"]["sourceRevision"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(first_revision.starts_with("version-"));
    worker.connection.acknowledge_result(reference).unwrap();

    let unavailable = submit_with_unavailable_credentials(
        &worker.connection,
        HostJobRequest {
            operation_key: "parquet.preview.v1".into(),
            owner: owner(OwnerKind::Session, "window-remote", &session_id),
            session_id: Some(session_id.clone()),
            private_request: serde_json::to_vec(
                &serde_json::json!({"scope": {"kind": "file"}, "offset": 0, "limit": 1}),
            )
            .unwrap(),
            source_reference: source.source_reference.clone(),
            connection_revision: Some("connection-revision-remote".into()),
            source_authority: None,
            output_authority: None,
        },
        policy,
    );
    assert_eq!(
        JobState::try_from(unavailable.state).unwrap(),
        JobState::Failed
    );
    assert_eq!(
        unavailable
            .failure
            .as_ref()
            .and_then(|failure| failure.code.as_deref()),
        Some("credentialUnavailable")
    );

    let query = submit_with_anonymous_credentials(
        &worker.connection,
        HostJobRequest {
            operation_key: "parquet.query.v1".into(),
            owner: owner(OwnerKind::Session, "window-remote", &session_id),
            session_id: Some(session_id.clone()),
            private_request: serde_json::to_vec(
                &serde_json::json!({"sql": "select count(*) as rows from data"}),
            )
            .unwrap(),
            source_reference: source.source_reference.clone(),
            connection_revision: Some("connection-revision-remote".into()),
            source_authority: None,
            output_authority: None,
        },
        policy,
        "credential-generation-query",
    );
    assert_succeeded(&query);
    let query_reference = query.result.unwrap();
    let query_result = worker
        .connection
        .fetch_result(query_reference.clone())
        .unwrap();
    let query_result: serde_json::Value =
        serde_json::from_slice(&query_result.private_result).unwrap();
    assert_eq!(query_result["output"]["execution"]["totalRows"], 1);
    worker
        .connection
        .acknowledge_result(query_reference)
        .unwrap();

    remote.advance_revision(fs::read(&local.path).unwrap());
    let drifted = submit_with_anonymous_credentials(
        &worker.connection,
        HostJobRequest {
            operation_key: "parquet.preview.v1".into(),
            owner: owner(OwnerKind::Session, "window-remote", &session_id),
            session_id: Some(session_id),
            private_request: serde_json::to_vec(
                &serde_json::json!({"scope": {"kind": "file"}, "offset": 0, "limit": 1}),
            )
            .unwrap(),
            source_reference: source.source_reference.clone(),
            connection_revision: Some("connection-revision-remote".into()),
            source_authority: None,
            output_authority: None,
        },
        policy,
        "credential-generation-drift",
    );
    assert_eq!(JobState::try_from(drifted.state).unwrap(), JobState::Failed);
    assert_eq!(
        drifted
            .failure
            .as_ref()
            .and_then(|failure| failure.code.as_deref()),
        Some("sourceChanged")
    );

    let latest_source = remote_source(
        "source-remote-latest",
        "connection-revision-remote",
        &remote,
    );
    let latest = submit_with_anonymous_credentials(
        &worker.connection,
        HostJobRequest {
            operation_key: "parquet.open.v1".into(),
            owner: owner(OwnerKind::Open, "window-remote", "open-remote-latest"),
            session_id: None,
            private_request: br#"{}"#.to_vec(),
            source_reference: None,
            connection_revision: None,
            source_authority: Some(latest_source),
            output_authority: None,
        },
        policy,
        "credential-generation-latest",
    );
    assert_succeeded(&latest);
    let latest_reference = latest.result.unwrap();
    let latest_result = worker
        .connection
        .fetch_result(latest_reference.clone())
        .unwrap();
    let latest_result: serde_json::Value =
        serde_json::from_slice(&latest_result.private_result).unwrap();
    assert_ne!(latest_result["overview"]["sourceRevision"], first_revision);
    worker
        .connection
        .acknowledge_result(latest_reference)
        .unwrap();
    worker.stop();
}

#[test]
fn public_worker_opens_only_delegated_parquet_table_members() {
    let worker = ConnectedWorker::start();
    let fixture = ParquetFixture::new(TpchTable::Region, inspectable_options());
    let root = tempfile::tempdir().unwrap();
    fs::create_dir(root.path().join("data")).unwrap();
    fs::copy(&fixture.path, root.path().join("data/part.parquet")).unwrap();
    let source = local_table_source("source-table-child", root.path());
    let session = open_session_with_request(
        &worker.connection,
        "window-table-child",
        "open-table-child",
        source.clone(),
        serde_json::json!({"tableMember": "data/part.parquet"}),
        default_policy(),
    );
    let schema = project(
        &worker.connection,
        "parquet.schema.v1",
        &session,
        serde_json::json!({}),
    );
    assert_eq!(schema["status"], "available");

    let escaped = submit(
        &worker.connection,
        HostJobRequest {
            operation_key: "parquet.open.v1".into(),
            owner: owner(
                OwnerKind::Open,
                "window-table-child",
                "open-table-child-escape",
            ),
            session_id: None,
            private_request: serde_json::to_vec(
                &serde_json::json!({"tableMember": "../outside.parquet"}),
            )
            .unwrap(),
            source_reference: None,
            connection_revision: None,
            source_authority: Some(local_table_source("source-table-child-escape", root.path())),
            output_authority: None,
        },
        default_policy(),
    );
    assert_eq!(JobState::try_from(escaped.state).unwrap(), JobState::Failed);
    assert_eq!(
        escaped
            .failure
            .as_ref()
            .and_then(|failure| failure.code.as_deref()),
        Some("invalidSource")
    );

    let remote = RemoteFixture::new(fs::read(&fixture.path).unwrap());
    let remote_source = remote_table_source(
        "source-table-child-remote",
        "connection-revision-table-child",
        &remote,
    );
    let remote_open = submit_with_anonymous_credentials(
        &worker.connection,
        HostJobRequest {
            operation_key: "parquet.open.v1".into(),
            owner: owner(
                OwnerKind::Open,
                "window-table-child",
                "open-table-child-remote",
            ),
            session_id: None,
            private_request: serde_json::to_vec(
                &serde_json::json!({"tableMember": "data/part.parquet"}),
            )
            .unwrap(),
            source_reference: None,
            connection_revision: None,
            source_authority: Some(remote_source),
            output_authority: None,
        },
        default_policy(),
        "credential-generation-table-child",
    );
    assert_succeeded(&remote_open);
    let remote_reference = remote_open.result.unwrap();
    worker
        .connection
        .fetch_result(remote_reference.clone())
        .unwrap();
    worker
        .connection
        .acknowledge_result(remote_reference)
        .unwrap();

    let remote_escape = submit_with_anonymous_credentials(
        &worker.connection,
        HostJobRequest {
            operation_key: "parquet.open.v1".into(),
            owner: owner(
                OwnerKind::Open,
                "window-table-child",
                "open-table-child-remote-escape",
            ),
            session_id: None,
            private_request: serde_json::to_vec(
                &serde_json::json!({"tableMember": "../outside.parquet"}),
            )
            .unwrap(),
            source_reference: None,
            connection_revision: None,
            source_authority: Some(remote_table_source(
                "source-table-child-remote-escape",
                "connection-revision-table-child",
                &remote,
            )),
            output_authority: None,
        },
        default_policy(),
        "credential-generation-table-child-escape",
    );
    assert_eq!(
        JobState::try_from(remote_escape.state).unwrap(),
        JobState::Failed
    );
    assert_eq!(
        remote_escape
            .failure
            .as_ref()
            .and_then(|failure| failure.code.as_deref()),
        Some("invalidSource")
    );
    worker.stop();
}

#[test]
fn public_worker_expires_unclaimed_open_result_and_releases_its_session() {
    let worker = ConnectedWorker::start();
    let fixture = ParquetFixture::new(TpchTable::Region, inspectable_options());
    let source = local_source("source-expiring-result", &fixture.path);
    let settings = WorkerJobSettingsV1 {
        unclaimed_result_seconds: 5,
        ..WorkerJobSettingsV1::default()
    };
    let policy = FrozenHostJobPolicy::new(0, settings, WorkerOpenReadPolicyV1::default()).unwrap();
    let prepared = worker
        .connection
        .prepare_job_with_policy(
            HostJobRequest {
                operation_key: "parquet.open.v1".into(),
                owner: owner(OwnerKind::Open, "window-expiry", "open-expiry"),
                session_id: None,
                private_request: br#"{}"#.to_vec(),
                source_reference: None,
                connection_revision: None,
                source_authority: Some(source),
                output_authority: None,
            },
            policy,
        )
        .unwrap();
    let job = worker
        .connection
        .submit_prepared(&prepared)
        .unwrap()
        .job
        .unwrap();
    let terminal = worker.connection.wait_for_terminal(&job).unwrap();
    assert_succeeded(&terminal);
    let session_id = terminal
        .result
        .as_ref()
        .and_then(|result| result.published_session.as_ref())
        .and_then(|session| session.session_id.clone())
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(7);
    loop {
        let snapshot = worker
            .connection
            .poll_jobs(vec![job.clone()])
            .unwrap()
            .jobs
            .pop()
            .unwrap();
        if ResultDisposition::try_from(snapshot.result_disposition).unwrap()
            == ResultDisposition::Expired
        {
            break;
        }
        assert!(Instant::now() < deadline, "result receipt did not expire");
        std::thread::sleep(Duration::from_millis(25));
    }
    let release_deadline = Instant::now() + Duration::from_secs(2);
    loop {
        match worker.connection.project_retained(
            "parquet.schema.v1",
            session_id.clone(),
            br#"{}"#.to_vec(),
        ) {
            Err(WorkerConnectionError::NotFound) => break,
            Ok(_) if Instant::now() < release_deadline => {
                std::thread::sleep(Duration::from_millis(5));
            }
            outcome => panic!("expired Session was not released: {outcome:?}"),
        }
    }
    worker.stop();
}

fn inspectable_options() -> FormatOptions {
    let mut options = FormatOptions::default();
    options.parquet.row_group_rows = 2;
    options.parquet.page_kib = 1;
    options.parquet.page_rows = 1;
    options.parquet.compression = ParquetCompression::Snappy;
    options.parquet.dictionary = true;
    options.parquet.statistics = StatisticsLevel::Page;
    options.parquet.offset_index = true;
    options.parquet.bloom_columns = BloomColumns::Keys;
    options.parquet.bloom_fpp = 0.01;
    options
}

struct ParquetFixture {
    _directory: tempfile::TempDir,
    path: std::path::PathBuf,
}

impl ParquetFixture {
    fn new(table: TpchTable, format_options: FormatOptions) -> Self {
        let directory = tempfile::tempdir().unwrap();
        let spec = GenerationSpec {
            scale_factor: ScaleFactor::Tiny,
            tables: vec![table],
            formats: vec![OutputFormat::Parquet],
            format_options,
        };
        let outputs = generate_parquet(&spec, directory.path(), &NoopObserver).unwrap();
        assert_eq!(outputs.len(), 1);
        let path = directory.path().join(&outputs[0].open_relative_path);
        Self {
            _directory: directory,
            path,
        }
    }
}

struct NoopObserver;

impl GenerationObserver for NoopObserver {
    fn checkpoint(&self) -> Result<(), GenerationError> {
        Ok(())
    }

    fn update(&self, _progress: WriterProgress) {}
}

struct ConnectedWorker {
    connection: WorkerConnection,
    abort: UnixStream,
    thread: Option<JoinHandle<Result<(), GrpcRuntimeError>>>,
}

impl ConnectedWorker {
    fn start() -> Self {
        Self::start_with(false)
    }

    fn start_basic() -> Self {
        Self::start_with(true)
    }

    fn start_verifier() -> Self {
        Self::start_with_kind(2)
    }

    fn start_with(basic: bool) -> Self {
        Self::start_with_kind(u8::from(basic))
    }

    fn start_with_kind(kind: u8) -> Self {
        let (host_control, worker_control) = UnixStream::pair().unwrap();
        let (host_bulk, worker_bulk) = UnixStream::pair().unwrap();
        let abort = worker_control.try_clone().unwrap();
        let platform = PlatformIdentity {
            operating_system: std::env::consts::OS.into(),
            architecture: std::env::consts::ARCH.into(),
        };
        let (catalog, adapter) = match kind {
            0 => prisena_default_worker::parquet_adapter_runtime_for_tests(&platform).unwrap(),
            1 => {
                prisena_default_worker::parquet_basic_adapter_runtime_for_tests(&platform).unwrap()
            }
            2 => prisena_default_worker::parquet_verifier_adapter_runtime_for_tests(&platform)
                .unwrap(),
            _ => panic!("unknown test plugin"),
        };
        let artifact = ArtifactIdentity {
            manifest_sha256: Sha256Digest("a".repeat(64)),
            content_sha256: Sha256Digest("b".repeat(64)),
        };
        let selected_function_ids = catalog
            .operations
            .iter()
            .map(|operation| operation.function_id.clone())
            .collect::<BTreeSet<_>>();
        let runtime = GrpcWorkerRuntime::with_adapter(
            worker_control,
            worker_bulk,
            GrpcWorkerRuntimeConfig {
                operation_contract: catalog.operation_contract.clone(),
                operation_catalog: catalog.clone(),
                artifact: artifact.clone(),
                worker_group_id: WORKER_GROUP.into(),
                launch_nonce: "c".repeat(64),
                process_epoch: PROCESS_EPOCH.into(),
                connection_epoch: 1,
                submit_reply_delay: None,
                cancel_reply_delay: None,
                revoke_reply_delay: None,
                revoke_reply_nonce_override: None,
            },
            JobRuntimePolicy::default(),
            adapter,
        )
        .unwrap();
        let thread = std::thread::spawn(move || runtime.run());
        let connection = WorkerConnection::connect(
            host_control,
            host_bulk,
            WorkerConnectionConfig {
                operation_contract: catalog.operation_contract.clone(),
                operation_catalog: catalog,
                artifact,
                launch_nonce: "c".repeat(64),
                process_epoch: PROCESS_EPOCH.into(),
                connection_epoch: 1,
                selected_function_ids,
                policy: managed_operation_protocol_policy_v1(),
            },
        )
        .unwrap();
        Self {
            connection,
            abort,
            thread: Some(thread),
        }
    }

    fn kill(&mut self) {
        let _ = self.abort.shutdown(std::net::Shutdown::Both);
    }

    fn stop(mut self) {
        self.kill();
        drop(self.connection);
        self.thread.take().unwrap().join().unwrap().unwrap();
    }
}

fn submit(
    connection: &WorkerConnection,
    request: HostJobRequest,
    policy: FrozenHostJobPolicy,
) -> prisena_format_plugin_contract::grpc_wire::SubmissionSnapshot {
    let prepared = connection.prepare_job_with_policy(request, policy).unwrap();
    let job = connection.submit_prepared(&prepared).unwrap().job.unwrap();
    connection.wait_for_terminal(&job).unwrap()
}

fn submit_session_job(
    connection: &WorkerConnection,
    operation_key: &str,
    window_id: &str,
    session_id: &str,
    source: &SourceAuthority,
    private_request: serde_json::Value,
    policy: FrozenHostJobPolicy,
) -> prisena_format_plugin_contract::grpc_wire::SubmissionSnapshot {
    submit(
        connection,
        HostJobRequest {
            operation_key: operation_key.into(),
            owner: owner(OwnerKind::Session, window_id, session_id),
            session_id: Some(session_id.into()),
            private_request: serde_json::to_vec(&private_request).unwrap(),
            source_reference: source.source_reference.clone(),
            connection_revision: None,
            source_authority: None,
            output_authority: None,
        },
        policy,
    )
}

fn submit_with_anonymous_credentials(
    connection: &WorkerConnection,
    request: HostJobRequest,
    policy: FrozenHostJobPolicy,
    credential_generation: &str,
) -> prisena_format_plugin_contract::grpc_wire::SubmissionSnapshot {
    let prepared = connection.prepare_job_with_policy(request, policy).unwrap();
    let job = connection.submit_prepared(&prepared).unwrap().job.unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    let readiness = loop {
        let snapshot = connection
            .poll_jobs(vec![job.clone()])
            .unwrap()
            .jobs
            .pop()
            .unwrap();
        if let Some(readiness) = snapshot.credential_request {
            break readiness;
        }
        assert!(
            Instant::now() < deadline,
            "credential request did not arrive"
        );
        std::thread::sleep(Duration::from_millis(2));
    };
    assert_eq!(
        connection
            .supply_credentials(SupplyCredentialsRequest {
                context: None,
                job: Some(job.clone()),
                readiness_nonce: readiness.readiness_nonce,
                source_reference: readiness.source_reference,
                connection_revision: readiness.connection_revision,
                credential_generation: Some(credential_generation.into()),
                availability: CredentialAvailability::Available as i32,
                material: Some(CredentialMaterial {
                    kind: CredentialKind::Anonymous as i32,
                    access_key_id: Vec::new(),
                    secret_access_key: Vec::new(),
                    session_token: Vec::new(),
                    expires_unix_seconds: None,
                }),
                unavailable_code: None,
            })
            .unwrap(),
        AckDisposition::Installed
    );
    connection.wait_for_terminal(&job).unwrap()
}

fn submit_with_unavailable_credentials(
    connection: &WorkerConnection,
    request: HostJobRequest,
    policy: FrozenHostJobPolicy,
) -> prisena_format_plugin_contract::grpc_wire::SubmissionSnapshot {
    let prepared = connection.prepare_job_with_policy(request, policy).unwrap();
    let job = connection.submit_prepared(&prepared).unwrap().job.unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    let readiness = loop {
        let snapshot = connection
            .poll_jobs(vec![job.clone()])
            .unwrap()
            .jobs
            .pop()
            .unwrap();
        if let Some(readiness) = snapshot.credential_request {
            break readiness;
        }
        assert!(
            Instant::now() < deadline,
            "credential request did not arrive"
        );
        std::thread::sleep(Duration::from_millis(2));
    };
    assert_eq!(
        connection
            .supply_credentials(SupplyCredentialsRequest {
                context: None,
                job: Some(job.clone()),
                readiness_nonce: readiness.readiness_nonce,
                source_reference: readiness.source_reference,
                connection_revision: readiness.connection_revision,
                credential_generation: None,
                availability: CredentialAvailability::Unavailable as i32,
                material: None,
                unavailable_code: Some("locked".into()),
            })
            .unwrap(),
        AckDisposition::Unavailable
    );
    connection.wait_for_terminal(&job).unwrap()
}

fn open_session(
    connection: &WorkerConnection,
    window_id: &str,
    open_id: &str,
    source: SourceAuthority,
    policy: FrozenHostJobPolicy,
) -> String {
    open_session_with_request(
        connection,
        window_id,
        open_id,
        source,
        serde_json::json!({}),
        policy,
    )
}

fn open_session_with_request(
    connection: &WorkerConnection,
    window_id: &str,
    open_id: &str,
    source: SourceAuthority,
    request: serde_json::Value,
    policy: FrozenHostJobPolicy,
) -> String {
    let terminal = submit(
        connection,
        HostJobRequest {
            operation_key: "parquet.open.v1".into(),
            owner: owner(OwnerKind::Open, window_id, open_id),
            session_id: None,
            private_request: serde_json::to_vec(&request).unwrap(),
            source_reference: None,
            connection_revision: None,
            source_authority: Some(source),
            output_authority: None,
        },
        policy,
    );
    assert_succeeded(&terminal);
    let reference = terminal.result.unwrap();
    let session_id = reference
        .published_session
        .as_ref()
        .and_then(|session| session.session_id.clone())
        .unwrap();
    connection.fetch_result(reference.clone()).unwrap();
    connection.acknowledge_result(reference).unwrap();
    session_id
}

fn project(
    connection: &WorkerConnection,
    operation_key: &str,
    session_id: &str,
    request: serde_json::Value,
) -> serde_json::Value {
    let bytes = connection
        .project_retained(
            operation_key,
            session_id.into(),
            serde_json::to_vec(&request).unwrap(),
        )
        .unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

fn assert_succeeded(terminal: &prisena_format_plugin_contract::grpc_wire::SubmissionSnapshot) {
    assert_eq!(
        JobState::try_from(terminal.state).unwrap(),
        JobState::Succeeded,
        "{:?}",
        terminal.failure
    );
}

fn wait_for_phase(
    connection: &WorkerConnection,
    job: &prisena_format_plugin_contract::grpc_wire::JobReference,
    phase: &str,
) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let snapshot = connection
            .poll_jobs(vec![job.clone()])
            .unwrap()
            .jobs
            .pop()
            .unwrap();
        if snapshot
            .progress
            .as_ref()
            .and_then(|progress| progress.phase.as_deref())
            == Some(phase)
        {
            assert_eq!(
                JobState::try_from(snapshot.state).unwrap(),
                JobState::Running
            );
            return;
        }
        assert!(
            !matches!(
                JobState::try_from(snapshot.state).unwrap(),
                JobState::Succeeded | JobState::Failed | JobState::Canceled
            ),
            "Job ended before acknowledging {phase}: {:?}",
            snapshot.failure
        );
        assert!(Instant::now() < deadline, "Job never acknowledged {phase}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn default_policy() -> FrozenHostJobPolicy {
    FrozenHostJobPolicy::new(
        0,
        WorkerJobSettingsV1::default(),
        WorkerOpenReadPolicyV1::default(),
    )
    .unwrap()
}

fn owner(kind: OwnerKind, window_id: &str, owner_id: &str) -> OwnerReference {
    OwnerReference {
        kind: kind as i32,
        window_id: Some(window_id.into()),
        owner_id: Some(owner_id.into()),
    }
}

fn local_source(source_reference: &str, path: &std::path::Path) -> SourceAuthority {
    let canonical = path.canonicalize().unwrap();
    SourceAuthority {
        source_reference: Some(source_reference.into()),
        scope: Some(source_authority::Scope::Local(LocalSourceAuthority {
            form: LocalSourceForm::StandaloneFile as i32,
            canonical_path: canonical.as_os_str().as_bytes().to_vec(),
            canonical_metadata_path: Vec::new(),
        })),
    }
}

fn local_table_source(source_reference: &str, path: &std::path::Path) -> SourceAuthority {
    let canonical = path.canonicalize().unwrap();
    SourceAuthority {
        source_reference: Some(source_reference.into()),
        scope: Some(source_authority::Scope::Local(LocalSourceAuthority {
            form: LocalSourceForm::TableRoot as i32,
            canonical_path: canonical.as_os_str().as_bytes().to_vec(),
            canonical_metadata_path: Vec::new(),
        })),
    }
}

fn remote_source(
    source_reference: &str,
    connection_revision: &str,
    server: &RemoteFixture,
) -> SourceAuthority {
    SourceAuthority {
        source_reference: Some(source_reference.into()),
        scope: Some(source_authority::Scope::Remote(Box::new(
            RemoteSourceAuthority {
                connection_id: Some("connection-remote".into()),
                connection_revision: Some(connection_revision.into()),
                credential_binding_id: Some("binding-remote".into()),
                mount_id: Some("mount-remote".into()),
                endpoint: Some(RemoteEndpoint {
                    kind: Some(remote_endpoint::Kind::Custom(CustomEndpoint {
                        base_url: Some(server.base_url()),
                        signing_region: Some("us-east-1".into()),
                        default_bucket_region: Some("us-east-1".into()),
                    })),
                }),
                addressing: RemoteAddressing::PathStyle as i32,
                transport: RemoteTransportSecurity::HttpCleartext as i32,
                region_binding: Some(RemoteRegionBinding {
                    kind: Some(remote_region_binding::Kind::ConnectionDefault(
                        ConnectionDefaultRegion {},
                    )),
                }),
                bucket: Some("bucket".into()),
                authorized_prefix: Some(String::new()),
                selection_kind: RemoteSelectionKind::Object as i32,
                selected_key: Some("data.parquet".into()),
            },
        ))),
    }
}

fn remote_table_source(
    source_reference: &str,
    connection_revision: &str,
    server: &RemoteFixture,
) -> SourceAuthority {
    let mut source = remote_source(source_reference, connection_revision, server);
    let Some(source_authority::Scope::Remote(remote)) = source.scope.as_mut() else {
        unreachable!("remote_source always creates remote authority")
    };
    remote.selection_kind = RemoteSelectionKind::Table as i32;
    remote.selected_key = Some("table".into());
    source
}

fn output_authority(
    parent: &std::path::Path,
    generation_id: &str,
    child_name: &str,
) -> DelegatedOutputAuthority {
    let canonical_parent = parent.canonicalize().unwrap();
    let metadata = canonical_parent.metadata().unwrap();
    DelegatedOutputAuthority {
        authority_id: Some(format!("authority-{generation_id}")),
        owner_window_id: Some(if generation_id.contains("cancel") {
            "window-cancel".into()
        } else {
            "window-generation".into()
        }),
        generation_id: Some(generation_id.into()),
        worker_group_id: Some(WORKER_GROUP.into()),
        process_epoch: Some(PROCESS_EPOCH.into()),
        function_id: Some("parquet.generate".into()),
        operation_key: Some("parquet.generate.v1".into()),
        canonical_parent: canonical_parent.as_os_str().as_bytes().to_vec(),
        parent_device: metadata.dev(),
        parent_inode: metadata.ino(),
        child_name: Some(child_name.into()),
    }
}

struct RemoteFixture {
    address: std::net::SocketAddr,
    state: Arc<Mutex<RemoteObject>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

struct RemoteObject {
    bytes: Vec<u8>,
    revision: u64,
}

impl RemoteFixture {
    fn new(bytes: Vec<u8>) -> Self {
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = listener.local_addr().unwrap();
        let state = Arc::new(Mutex::new(RemoteObject { bytes, revision: 1 }));
        let stop = Arc::new(AtomicBool::new(false));
        let server_state = Arc::clone(&state);
        let server_stop = Arc::clone(&stop);
        let thread = std::thread::spawn(move || {
            while !server_stop.load(Ordering::Acquire) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let request_state = Arc::clone(&server_state);
                        std::thread::spawn(move || serve_remote_request(stream, &request_state));
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(2));
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            address,
            state,
            stop,
            thread: Some(thread),
        }
    }

    fn base_url(&self) -> String {
        format!("http://{}", self.address)
    }

    fn advance_revision(&self, bytes: Vec<u8>) {
        let mut state = self.state.lock().unwrap();
        state.bytes = bytes;
        state.revision += 1;
    }
}

impl Drop for RemoteFixture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            thread.join().unwrap();
        }
    }
}

fn serve_remote_request(mut stream: TcpStream, state: &Arc<Mutex<RemoteObject>>) {
    stream.set_nonblocking(false).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    stream
        .set_write_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    stream.set_nodelay(true).unwrap();
    let mut request = Vec::new();
    let mut buffer = [0_u8; 4_096];
    while !request.windows(4).any(|window| window == b"\r\n\r\n") {
        let Ok(read) = stream.read(&mut buffer) else {
            return;
        };
        if read == 0 || request.len() + read > 64 * 1024 {
            return;
        }
        request.extend_from_slice(&buffer[..read]);
    }
    let Ok(request) = std::str::from_utf8(&request) else {
        return;
    };
    let mut lines = request.split("\r\n");
    let Some(first) = lines.next() else {
        return;
    };
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or_default();
    let target = parts.next().unwrap_or_default();
    let path = target.split_once('?').map_or(target, |(path, _)| path);
    if !matches!(method, "HEAD" | "GET")
        || !matches!(
            path,
            "/bucket/data.parquet" | "/bucket/table/data/part.parquet"
        )
    {
        write_http_response(&mut stream, 404, &[], None, 1);
        return;
    }
    let headers = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim().to_ascii_lowercase(), value.trim().to_owned()))
        .collect::<std::collections::BTreeMap<_, _>>();
    let state = state.lock().unwrap();
    let etag = format!("\"revision-{}\"", state.revision);
    if headers
        .get("if-match")
        .is_some_and(|expected| expected != &etag)
    {
        write_http_response(&mut stream, 412, &[], None, state.revision);
        return;
    }
    if method == "HEAD" {
        write_http_response(
            &mut stream,
            200,
            &[],
            Some(state.bytes.len()),
            state.revision,
        );
        return;
    }
    let Some(range) = headers.get("range") else {
        write_http_response(
            &mut stream,
            200,
            &state.bytes,
            Some(state.bytes.len()),
            state.revision,
        );
        return;
    };
    let Some((start, end)) = parse_http_range(range, state.bytes.len()) else {
        write_http_response(&mut stream, 416, &[], None, state.revision);
        return;
    };
    let payload = &state.bytes[start..=end];
    let content_range = format!("bytes {start}-{end}/{}", state.bytes.len());
    write_http_response_with_range(
        &mut stream,
        206,
        payload,
        Some(state.bytes.len()),
        state.revision,
        Some(&content_range),
    );
}

fn parse_http_range(value: &str, len: usize) -> Option<(usize, usize)> {
    let value = value.strip_prefix("bytes=")?;
    let (start, end) = value.split_once('-')?;
    let start = start.parse::<usize>().ok()?;
    let end = if end.is_empty() {
        len.checked_sub(1)?
    } else {
        end.parse::<usize>().ok()?
    };
    (start <= end && end < len).then_some((start, end))
}

fn write_http_response(
    stream: &mut TcpStream,
    status: u16,
    body: &[u8],
    object_len: Option<usize>,
    revision: u64,
) {
    write_http_response_with_range(stream, status, body, object_len, revision, None);
}

fn write_http_response_with_range(
    stream: &mut TcpStream,
    status: u16,
    body: &[u8],
    object_len: Option<usize>,
    revision: u64,
    content_range: Option<&str>,
) {
    let reason = match status {
        200 => "OK",
        206 => "Partial Content",
        404 => "Not Found",
        412 => "Precondition Failed",
        416 => "Range Not Satisfiable",
        _ => "Error",
    };
    let content_length = if status == 200 && body.is_empty() {
        object_len.unwrap_or(0)
    } else {
        body.len()
    };
    let mut response = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Length: {content_length}\r\nETag: \"revision-{revision}\"\r\nLast-Modified: Wed, 17 Sep 2025 12:00:00 GMT\r\nx-amz-version-id: version-{revision}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n"
    );
    if let Some(content_range) = content_range {
        response.push_str(&format!("Content-Range: {content_range}\r\n"));
    }
    response.push_str("\r\n");
    let _ = stream.write_all(response.as_bytes());
    if !body.is_empty() {
        let _ = stream.write_all(body);
    }
    let _ = stream.flush();
}
