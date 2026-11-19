//! The built Worker binary through the Host's own supervision.
//!
//! The tests above serve an adapter in-process. These start the real
//! `prisena-default-worker` the way the application does: `--describe`,
//! `posix_spawn` with the inherited startup and lane streams and the
//! descriptor lane, the startup Hello, Open and Generate Jobs on descriptors
//! the Host opened, a Job on the connection's Job channel, retained
//! projections over both gRPC lanes, result claims, Shutdown and
//! process-group reaping, and Worker loss followed by Retry. They are ignored by default because they need that binary, built
//! for a configuration that compiles `parquet` with Query and Generate (the
//! default does):
//!
//! ```sh
//! bun run worker:build
//! cargo test --locked -p prisena-default-worker --lib --features test-support \
//!   spawned_worker -- --ignored
//! ```
//!
//! `PRISENA_SMOKE_WORKER` names another binary. No WebView, Tauri Channel or
//! native picker takes part; those remain native checks.

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

use datafusion::arrow::array::{Array, Int64Array};
use prisena_core::SessionPresentationState;
use prisena_format_plugin_contract::grpc_wire::{
    AckDisposition, LocalSourceAuthority, LocalSourceForm, OwnerKind, OwnerReference,
    SourceAuthority, source_authority,
};
use prisena_format_plugin_contract::{
    OperationClassV1, WorkerAvailabilityStatusV1, WorkerCapabilityEntryV1, WorkerRecoveryStateV1,
    plugin_provider_id,
};
use prisena_format_plugin_host::{
    FormatCapabilitySupervisor, HostJobRequest, ReadyWorker, RecognitionOutcome, RecognitionRoot,
    WorkerExit, WorkerFailureScope, WorkerLogEvent,
};

use prisena_plugin_harness::SpawnedWorker;

use super::*;

#[cfg(feature = "plugin-avro")]
mod avro_failure_smoke;
#[cfg(all(
    feature = "plugin-delta",
    feature = "query",
    feature = "developer-detail",
    target_os = "macos"
))]
mod delta_failure_smoke;
#[cfg(all(feature = "plugin-duckdb", target_os = "macos"))]
mod duckdb_failure_smoke;
#[cfg(any(
    feature = "plugin-avro",
    feature = "plugin-orc",
    all(
        feature = "plugin-delta",
        feature = "query",
        feature = "developer-detail",
        target_os = "macos"
    ),
    all(
        feature = "plugin-iceberg",
        feature = "query",
        feature = "developer-detail",
        target_os = "macos"
    ),
    all(
        feature = "plugin-hudi",
        feature = "query",
        feature = "developer-detail",
        target_os = "macos"
    ),
    all(
        feature = "plugin-paimon",
        feature = "query",
        feature = "developer-detail",
        target_os = "macos"
    ),
    all(feature = "plugin-duckdb", target_os = "macos")
))]
mod failure_smoke_support;
#[cfg(all(
    feature = "plugin-hudi",
    feature = "query",
    feature = "developer-detail",
    target_os = "macos"
))]
mod hudi_failure_smoke;
#[cfg(all(
    feature = "plugin-iceberg",
    feature = "query",
    feature = "developer-detail",
    target_os = "macos"
))]
mod iceberg_failure_smoke;
#[cfg(feature = "plugin-orc")]
mod orc_failure_smoke;
#[cfg(all(
    feature = "plugin-paimon",
    feature = "query",
    feature = "developer-detail",
    target_os = "macos"
))]
mod paimon_failure_smoke;
#[cfg(all(
    target_os = "macos",
    feature = "plugin-csv",
    feature = "plugin-parquet",
    feature = "query",
    feature = "query-test-controls"
))]
mod worker_retry;

/// Tests that spawn a Worker run one at a time: the loss test kills the one
/// Worker child of this test process.
static SPAWNED: Mutex<()> = Mutex::new(());

/// Serialized spawned fixtures share one process-wide diagnostic registry.
/// Their synchronous transitions need one revision sequence across fixtures.
pub(super) fn set_diagnostic_capture(
    owner: Option<&str>,
    generation: u64,
) -> Vec<prisena_format_plugin_host::WorkerDiagnosticObservation> {
    static REVISION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let revision = REVISION.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
    prisena_format_plugin_host::set_worker_diagnostic_capture(owner, generation, revision)
}

pub(crate) fn one_spawned_worker_at_a_time() -> MutexGuard<'static, ()> {
    SPAWNED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `PRISENA_SMOKE_WORKER`, else the Worker beside this test's target
/// directory: `target/<profile>/deps/<test>` → `target/<profile>/<worker>`.
pub(super) fn worker_binary() -> PathBuf {
    let binary = std::env::var_os("PRISENA_SMOKE_WORKER")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            std::env::current_exe()
                .unwrap()
                .parent()
                .and_then(Path::parent)
                .unwrap()
                .join("prisena-default-worker")
        });
    assert!(
        binary.is_file(),
        "no Worker binary at {}; run `bun run worker:build` first",
        binary.display()
    );
    binary
}

impl HostedPlugin {
    /// Describe the built binary, then start `plugin_id` through the Host's
    /// supervision and register its connection as the application does.
    pub(super) fn spawn(plugin_id: &str) -> Self {
        Self::spawn_with_detail(plugin_id, false)
    }

    fn spawn_with_detail(plugin_id: &str, developer_detail: bool) -> Self {
        Self(
            HostedWorker::spawn(
                &worker_binary(),
                &native_platform(),
                plugin_id,
                developer_detail,
            )
            .unwrap(),
        )
    }

    fn spawned(&self) -> &SpawnedWorker {
        self.0.spawned().expect("a spawned Worker")
    }
}

/// The first authorized request starts the entry's process; wait for its Hello.
fn acquire(supervisor: &FormatCapabilitySupervisor, operation_key: &str) -> ReadyWorker {
    prisena_plugin_harness::acquire(supervisor, operation_key, "window-spawned").unwrap()
}

fn directory_entry(spawned: &SpawnedWorker) -> WorkerCapabilityEntryV1 {
    spawned
        .supervisor
        .read_directory()
        .unwrap()
        .workers
        .into_iter()
        .find(|entry| entry.entry_reference == spawned.entry_reference)
        .expect("the spawned entry stays published")
}

fn wait_for_entry(
    spawned: &SpawnedWorker,
    reached: impl Fn(&WorkerCapabilityEntryV1) -> bool,
) -> WorkerCapabilityEntryV1 {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let entry = directory_entry(spawned);
        if reached(&entry) {
            return entry;
        }
        assert!(Instant::now() < deadline, "entry stayed at {entry:?}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// The running children of this test process whose executable is `binary`.
pub(super) fn worker_children(binary: &Path) -> Vec<libc::pid_t> {
    let binary = std::fs::canonicalize(binary).unwrap();
    let mut pids = vec![0 as libc::pid_t; 256];
    let count = unsafe {
        libc::proc_listchildpids(
            libc::getpid(),
            pids.as_mut_ptr().cast(),
            (pids.len() * std::mem::size_of::<libc::pid_t>()) as libc::c_int,
        )
    };
    assert!(count >= 0, "proc_listchildpids failed");
    pids.truncate(count as usize);
    pids.into_iter()
        .filter(|pid| {
            let mut path = vec![0_u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
            let length =
                unsafe { libc::proc_pidpath(*pid, path.as_mut_ptr().cast(), path.len() as u32) };
            length > 0
                && std::fs::canonicalize(OsStr::from_bytes(&path[..length as usize]))
                    .is_ok_and(|path| path == binary)
        })
        .collect()
}

/// Whether `pid` still names a process; an unreaped zombie still does.
fn process_exists(pid: libc::pid_t) -> bool {
    unsafe { libc::kill(pid, 0) == 0 }
}

/// Observe this exact child's inherited Host scratch FD. Directory-name
/// scanning would confuse parallel applications and the old PID naming scheme.
fn scratch_of(pid: libc::pid_t) -> PathBuf {
    let observed = std::process::Command::new("/usr/sbin/lsof")
        .args(["-a", "-p", &pid.to_string(), "-d", "203", "-Fn"])
        .output()
        .expect("inspect the selected child's scratch descriptor");
    assert!(observed.status.success(), "scratch FD observation failed");
    let paths = observed
        .stdout
        .split(|byte| *byte == b'\n')
        .filter_map(|line| line.strip_prefix(b"n"))
        .map(|path| PathBuf::from(OsStr::from_bytes(path)))
        .collect::<Vec<_>>();
    assert_eq!(paths.len(), 1, "one Host scratch directory on FD 203");
    let path = paths.into_iter().next().unwrap();
    assert!(path.is_absolute() && path.is_dir());
    path
}

fn first_count(frame: &[u8]) -> i64 {
    let (_, _, batches) = decode_frame(frame);
    batches[0]
        .column(0)
        .as_any()
        .downcast_ref::<Int64Array>()
        .expect("COUNT(*) is an Int64 column")
        .value(0)
}

#[cfg(feature = "plugin-parquet")]
pub(super) fn record_failed_open() {
    use std::io::Write;
    let _serial = one_spawned_worker_at_a_time();
    let hosted = HostedPlugin::spawn_with_detail("parquet", true);
    let path = std::env::temp_dir().join(format!(
        "prisena-record-short-{}.parquet",
        std::process::id()
    ));
    let mut input = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .unwrap();
    input.write_all(b"PAR1").unwrap();
    drop(input);
    let result = open_in(
        &hosted.workbench,
        "parquet.open.v1",
        "record-failed-open",
        &path,
        b"{}",
    );
    std::fs::remove_file(path).unwrap();
    let failure = result.unwrap_err();
    assert_eq!(state(&failure), JobState::Failed);
    assert_eq!(
        failure.failure.as_ref().unwrap().code.as_deref(),
        Some("parquetCaptureFailed")
    );
    assert!(
        failure.failure.as_ref().unwrap().developer_detail.is_some(),
        "build the paired Worker with build-configs/parquet-development.json"
    );
    let job = failure.job.as_ref().unwrap().job_id.as_deref().unwrap();
    let mut event = super::failed_job_event(job, &failure);
    if let prisena_core::host_api::FormatJobEvent::Failed { worker, .. } = &mut event {
        *worker = hosted.workbench.job_worker(job).map(Box::new);
    }
    let file = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../test-data/mock/documents/parquet/open-failed.json");
    let json = serde_json::to_string_pretty(&event).unwrap() + "\n";
    std::fs::write(file, json).unwrap();
}

#[test]
#[ignore = "spawns the built Worker binary; run `bun run worker:build` first"]
fn spawned_worker_reports_real_open_and_query_phase_timings() {
    let _serial = one_spawned_worker_at_a_time();
    use prisena_core::{
        host_api::{
            PluginPerformanceOperation, PluginPerformanceOutcome, PluginPerformanceRealm,
            PluginPerformanceRecord, PluginPerformanceStage,
        },
        performance_capture::*,
        performance_recorder::{MonotonicPerformanceClock, PerformanceRecorder},
    };
    let capture = PerformanceRecorder::new(Arc::new(MonotonicPerformanceClock::default()));
    capture
        .control(
            "phase-timing-owner",
            PerformanceCaptureControlRequestV1::Watch,
        )
        .unwrap();
    let capture_terminal = |snapshot: &JobSnapshot, job: &str| {
        let timing = snapshot.worker_timing.as_ref().unwrap();
        for (stage, micros) in [
            (
                PluginPerformanceStage::WorkerExecute,
                timing.execution_micros,
            ),
            (
                PluginPerformanceStage::WorkerFinalize,
                timing.finalization_micros,
            ),
            (
                PluginPerformanceStage::WorkerOpenSource,
                timing.open_source_micros,
            ),
            (
                PluginPerformanceStage::WorkerOpenRead,
                timing.open_read_micros,
            ),
            (
                PluginPerformanceStage::WorkerOpenDecode,
                timing.open_decode_micros,
            ),
            (
                PluginPerformanceStage::WorkerOpenCapture,
                timing.open_capture_micros,
            ),
            (
                PluginPerformanceStage::WorkerOpenDocument,
                timing.open_document_micros,
            ),
            (
                PluginPerformanceStage::WorkerQueryQueueWait,
                timing.query_queue_wait_micros,
            ),
            (
                PluginPerformanceStage::WorkerQueryPlan,
                timing.query_plan_micros,
            ),
            (
                PluginPerformanceStage::WorkerQueryExecute,
                timing.query_execute_micros,
            ),
            (
                PluginPerformanceStage::WorkerQueryEncode,
                timing.query_encode_micros,
            ),
            (
                PluginPerformanceStage::WorkerQueryMetrics,
                timing.query_metrics_micros,
            ),
        ] {
            if let Some(micros) = micros {
                capture.ingest(
                    "phase-timing-owner",
                    &PluginPerformanceRecord {
                        schema_version: "prisena-plugin-performance-v1".into(),
                        realm: PluginPerformanceRealm::Worker,
                        operation: PluginPerformanceOperation::Job,
                        stage,
                        duration_ms: micros as f64 / 1000.0,
                        provider_id: None,
                        epoch_reference: None,
                        attempt_id: None,
                        job_id: Some(job.into()),
                        bytes: None,
                        calls: Some(1),
                        outcome: Some(PluginPerformanceOutcome::Observed),
                        safe_code: None,
                    },
                    None,
                    false,
                );
            }
        }
    };
    let hosted = HostedPlugin::spawn("parquet");
    let open_operation = &hosted.spawned().open_operation;
    hosted
        .workbench
        .accept_local_source(
            open_operation,
            "open-phase-timing",
            LocalSourceSelection::StandaloneFile(&demo_fixture()),
        )
        .unwrap();
    let open_job = hosted
        .workbench
        .submit_job(
            open_operation,
            &FormatJobTarget::Opening {
                open_request_id: "open-phase-timing".into(),
            },
            PrivateFormatPayload::new(b"{}".to_vec()).unwrap(),
            HostedPlugin::policy(),
        )
        .unwrap();
    let opened = hosted.wait_terminal(&open_job);
    assert_eq!(state(&opened), JobState::Succeeded, "{opened:?}");
    capture_terminal(&opened, &open_job);
    let timing = opened.worker_timing.as_ref().expect("real Open timing");
    for (name, micros) in [
        ("open_source", timing.open_source_micros),
        ("open_read", timing.open_read_micros),
        ("open_decode", timing.open_decode_micros),
        ("open_capture", timing.open_capture_micros),
        ("open_document", timing.open_document_micros),
    ] {
        assert!(
            micros.is_some_and(|micros| micros > 0),
            "{name}: {timing:?}"
        );
    }
    assert_eq!(timing.query_queue_wait_micros, None);
    assert_eq!(timing.query_plan_micros, None);
    assert_eq!(timing.query_execute_micros, None);
    assert_eq!(timing.query_encode_micros, None);
    assert_eq!(timing.query_metrics_micros, None);
    let result = hosted.workbench.fetch_result(&open_job).unwrap().unwrap();
    let document: serde_json::Value = serde_json::from_slice(&result.private_result).unwrap();
    assert_eq!(document["schemaVersion"], "prisena-open-document-v1");
    let session = hosted
        .workbench
        .accept_decoded_result(&open_job, opened.result.unwrap())
        .unwrap()
        .attachment
        .unwrap()
        .session_handle;

    let query_job = hosted.submit_query(&session, "SELECT COUNT(*) AS row_count FROM data");
    let queried = hosted.wait_terminal(&query_job);
    assert_eq!(state(&queried), JobState::Succeeded, "{queried:?}");
    capture_terminal(&queried, &query_job);
    let timing = queried.worker_timing.as_ref().expect("real Query timing");
    for (name, micros) in [
        ("query_queue_wait", timing.query_queue_wait_micros),
        ("query_plan", timing.query_plan_micros),
        ("query_execute", timing.query_execute_micros),
        ("query_encode", timing.query_encode_micros),
        ("query_metrics", timing.query_metrics_micros),
    ] {
        assert!(
            micros.is_some_and(|micros| micros > 0),
            "{name}: {timing:?}"
        );
    }
    assert_eq!(timing.open_source_micros, None);
    assert_eq!(timing.open_read_micros, None);
    assert_eq!(timing.open_decode_micros, None);
    assert_eq!(timing.open_capture_micros, None);
    assert_eq!(timing.open_document_micros, None);
    let result = hosted.workbench.fetch_result(&query_job).unwrap().unwrap();
    assert_eq!(first_count(&result.private_result), 6_000);
    assert!(result.query_run.is_some());
    hosted
        .workbench
        .accept_decoded_result(&query_job, queried.result.unwrap())
        .unwrap();

    // A read-only planning refusal never entered execution, encoding or
    // terminal metric collection. Missing observations must remain absent.
    let refused_job = hosted.submit_query(&session, "CREATE TABLE refused AS SELECT 1");
    let refused = hosted.wait_terminal(&refused_job);
    assert_eq!(state(&refused), JobState::Failed, "{refused:?}");
    assert_eq!(
        failure_code(&refused).as_deref(),
        Some("queryPlanningFailed")
    );
    let timing = refused.worker_timing.as_ref().expect("real refusal timing");
    assert!(timing.query_queue_wait_micros.is_some());
    assert!(timing.query_plan_micros.is_some());
    assert_eq!(timing.query_execute_micros, None);
    assert_eq!(timing.query_encode_micros, None);
    assert_eq!(timing.query_metrics_micros, None);
    assert!(refused.result.is_none());
    capture
        .control(
            "phase-timing-owner",
            PerformanceCaptureControlRequestV1::SaveWatch {
                capture_generation: 1,
            },
        )
        .unwrap();
    let token = capture
        .view("phase-timing-owner", false)
        .capture_token
        .unwrap();
    let frozen = capture.frozen("phase-timing-owner", &token).unwrap();
    assert_eq!(frozen.records.len(), 14);
    assert_eq!(frozen.preview.unplaced_count, 14);
    assert!(frozen.records.iter().all(|r| r.start_us.is_none()));
    let export = prisena_core::performance_capture_file::encode(
        &frozen.records,
        &frozen.preview,
        frozen.environment,
        frozen.clocks,
        frozen.facts,
    )
    .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&export).unwrap();
    assert!(
        json["traceEvents"]
            .as_array()
            .unwrap()
            .iter()
            .all(|e| e["ph"] != "X")
    );
}

#[cfg(all(feature = "plugin-parquet", feature = "query"))]
#[test]
#[ignore = "spawns the built Worker binary; run `bun run worker:build` first"]
fn spawned_worker_query_keeps_every_observation_beyond_the_old_per_node_caps() {
    // Scenario 18 through the built Worker: an operator that reports more
    // than the 64 metrics the retired V2 header kept per node keeps every
    // observation in the Run Evidence segment, and the projection's own
    // shortfalls name only the graph they cut (ADR-0180 decision 14).
    let _serial = one_spawned_worker_at_a_time();
    let hosted = HostedPlugin::spawn("parquet");
    let session = hosted.open_demo();
    for (name, sql) in [
        ("count", "SELECT COUNT(*) AS row_count FROM data"),
        ("multi", BROWSER_MOCK_QUERY),
    ] {
        let claimed = hosted.claim_query(&session, sql);
        let (header, _, batches) = decode_frame(&claimed.frame);
        assert!(rows(&batches) > 0);
        if name == "count" {
            assert_eq!(first_count(&claimed.frame), 6_000);
        }
        assert!(header.get("planEvidence").is_none());
        let records = claimed.records();
        let head = &records[0];
        assert_eq!(head["record"], "head");
        assert_eq!(head["plan"]["limits"]["maxAttributesPerNode"], 16);
        assert_eq!(head["plan"]["limits"]["maxWarningsPerScope"], 16);
        assert!(head["plan"]["limits"].get("maxMetricsPerNode").is_none());
        let phases = claimed.plan_phases();
        assert_eq!(phases.len(), 4);
        let executed = &phases[3];
        assert_eq!(executed["phase"]["nativeId"], "physical.executed");
        assert_eq!(executed["executionBinding"], "sameExecutionInstance");
        let projection = &executed["projections"][0];
        for node in projection["nodes"].as_array().unwrap() {
            assert!(node.get("metrics").is_none());
            assert!(node["operatorInstanceId"].is_u64(), "{node}");
            if let Some(facts) = node["shortfalls"].as_array() {
                assert!(facts.len() <= prisena_model::query_result::MAX_NODE_SHORTFALLS);
                for fact in facts {
                    assert!(fact["omitted"].as_u64().unwrap() > 0);
                    assert!(!fact["kind"].as_str().unwrap().starts_with("metric"));
                }
            }
        }
        let segment = claimed.envelope.evidence_segment;
        let observations = records
            .iter()
            .filter(|record| record["record"] == "observation")
            .count() as u64;
        assert_eq!(observations, segment.observations);
        let widest = records
            .iter()
            .filter(|record| record["record"] == "operator")
            .map(|operator| operator["observations"].as_u64().unwrap())
            .max()
            .unwrap();
        if name == "multi" {
            assert!(
                widest > 64,
                "{name} must exercise an operator past the retired 64-metric cap"
            );
        }
        println!(
            "{name}: {observations} observations on {} operators; the widest reports {widest}",
            segment.operator_instances
        );
        if let Some(directory) = std::env::var_os("PRISENA_PLAN_EVIDENCE_OUTPUT") {
            let directory = PathBuf::from(directory);
            std::fs::create_dir_all(&directory).unwrap();
            std::fs::write(directory.join(format!("{name}.frame")), &claimed.frame).unwrap();
            std::fs::write(
                directory.join(format!("{name}-evidence.ndjson")),
                &claimed.segment,
            )
            .unwrap();
        }
    }
}

#[test]
#[ignore = "spawns the built Worker binary; run `bun run worker:build` first"]
fn spawned_worker_serves_the_document_preview_and_query_then_stops_cleanly() {
    let _serial = one_spawned_worker_at_a_time();
    let hosted = HostedPlugin::spawn("parquet");
    let pid = {
        let children = worker_children(&worker_binary());
        assert_eq!(children.len(), 1, "one process per started plugin");
        children[0]
    };
    let ready = directory_entry(hosted.spawned());
    assert_eq!(ready.status, WorkerAvailabilityStatusV1::Ready);
    // The Worker serves everything below confined (ADR-0167), with one
    // private scratch directory the Host removes after actual process reap.
    let scratch = scratch_of(pid);
    assert!(scratch.is_dir());

    let session = hosted.open_demo();
    let schema = hosted.project("parquet.schema.v1", &session, b"{}");
    assert_eq!(schema["schemaVersion"], "prisena-document-page-v1");
    let (header, _, batches) =
        decode_frame(&hosted.preview(&session, serde_json::json!({ "kind": "file" }), 50, 50));
    assert_eq!(header["schemaVersion"], "prisena-document-rows-v1");
    assert_eq!(
        (header["offset"].as_u64(), header["total"].as_u64()),
        (Some(50), Some(6_000))
    );
    assert_eq!(rows(&batches), 50);
    let count = hosted.query(&session, "SELECT COUNT(*) AS row_count FROM data");
    assert_eq!(first_count(&count), 6_000);
    // The retained structure is a table beside `data`, and the Run names it.
    let groups = hosted.query(&session, "SELECT COUNT(*) AS row_groups FROM row_groups");
    assert_eq!(first_count(&groups), 12);
    assert_eq!(
        decode_frame(&groups).0["tables"],
        serde_json::json!(["row_groups"])
    );
    assert_eq!(
        hosted
            .workbench
            .session_presentation(&session)
            .unwrap()
            .state,
        SessionPresentationState::Live
    );

    // The connection's Job channel (ADR-0168) carries an Open through the
    // real process: the Worker pushes its snapshots, and its result settles
    // on the channel.
    let demo = demo_fixture().canonicalize().unwrap();
    let opened = std::fs::File::open(&demo).unwrap();
    let prepared = hosted
        .connection
        .prepare_job(HostJobRequest {
            operation_key: hosted.spawned().open_operation.clone(),
            owner: OwnerReference {
                kind: OwnerKind::Open as i32,
                window_id: Some("window-channel".into()),
                owner_id: Some("open-channel".into()),
            },
            session_id: None,
            private_request: b"{}".to_vec(),
            source_reference: None,
            connection_revision: None,
            source_authority: Some(SourceAuthority {
                source_reference: Some("source-channel".into()),
                scope: Some(source_authority::Scope::Local(LocalSourceAuthority {
                    form: LocalSourceForm::StandaloneFile as i32,
                    canonical_path: demo.as_os_str().as_bytes().to_vec(),
                    canonical_metadata_path: Vec::new(),
                    descriptor_ticket: None,
                    sandbox_extension: None,
                })),
            }),
            output_authority: None,
        })
        .unwrap()
        .with_source_descriptor(opened)
        .unwrap();
    let mut job = hosted.connection.submit_on_channel(&prepared).unwrap();
    let deadline = Instant::now() + Duration::from_secs(60);
    let finished = loop {
        if let Some(snapshot) = job.snapshot().filter(|snapshot| {
            matches!(
                state(snapshot),
                JobState::Succeeded | JobState::Failed | JobState::Canceled
            )
        }) {
            break snapshot;
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        assert!(!remaining.is_zero(), "the channel Open did not finish");
        job.wait_changed(remaining).unwrap();
    };
    assert_eq!(state(&finished), JobState::Succeeded, "{finished:?}");
    let reference = finished.result.unwrap();
    assert!(
        !hosted
            .connection
            .fetch_result(reference.clone())
            .unwrap()
            .private_result
            .is_empty()
    );
    assert_eq!(
        job.discard_result(reference).unwrap(),
        AckDisposition::Discarded
    );
    while !job.settled() {
        let remaining = deadline.saturating_duration_since(Instant::now());
        assert!(!remaining.is_zero(), "the discarded Open did not settle");
        job.wait_changed(remaining).unwrap();
    }

    // The described recognition accepts a Hive-style name without an
    // extension by its `PAR1` magic, and that file opens and queries.
    let directory = std::env::temp_dir().join(format!("prisena-spawned-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let directory = directory.canonicalize().unwrap();
    std::fs::copy(demo_fixture(), directory.join("000000_0")).unwrap();
    let root = RecognitionRoot::open_authorized(&directory).unwrap();
    let recognized = hosted
        .spawned()
        .supervisor
        .recognition_catalog()
        .recognize_relative(&root, Path::new("000000_0"));
    assert!(
        matches!(&recognized, RecognitionOutcome::Recognized { format_id, .. } if format_id == "parquet"),
        "{recognized:?}"
    );
    let (extensionless, _) = hosted
        .open_file(
            &hosted.spawned().open_operation,
            &directory.join("000000_0"),
            b"{}",
        )
        .unwrap_or_else(|snapshot| panic!("the extensionless Open failed: {snapshot:?}"));
    let count = hosted.query(&extensionless, "SELECT COUNT(*) AS row_count FROM data");
    assert_eq!(first_count(&count), 6_000);
    // The Worker reads the descriptor the Host opened and delivered, never
    // the path: another file renamed over it changes nothing the Session
    // reads (ADR-0165).
    std::fs::write(directory.join("replacement"), b"not Parquet").unwrap();
    std::fs::rename(directory.join("replacement"), directory.join("000000_0")).unwrap();
    let count = hosted.query(&extensionless, "SELECT COUNT(*) AS row_count FROM data");
    assert_eq!(first_count(&count), 6_000);
    std::fs::remove_dir_all(&directory).unwrap();

    // Application exit: the supervisor drains both lanes, sends Shutdown and
    // reaps the process group.
    drop(hosted);
    assert!(!process_exists(pid), "the Worker was not reaped");
    assert!(
        !scratch.exists(),
        "Host cleanup left the reaped Worker's scratch directory"
    );
}

#[test]
#[ignore = "spawns the built Worker binary; run `bun run worker:build` first"]
fn spawned_worker_generates_into_the_directory_the_host_delivered() {
    let _serial = one_spawned_worker_at_a_time();
    let hosted = HostedPlugin::spawn("parquet");
    let generate = hosted
        .spawned()
        .supervisor
        .read_directory()
        .unwrap()
        .implementations
        .into_iter()
        .find(|implementation| {
            implementation.worker_group_id == plugin_provider_id("parquet")
                && implementation.class == OperationClassV1::Generation
        })
        .expect("the built Worker compiles Parquet Generate")
        .operation_key;
    let directory =
        std::env::temp_dir().join(format!("prisena-spawned-generate-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir(&directory).unwrap();
    let directory = directory.canonicalize().unwrap();
    let destination = hosted
        .workbench
        .select_generation_directory(directory.clone())
        .unwrap();
    let request =
        serde_json::json!({"scaleFactor": "0.001", "tables": ["region"], "formats": ["parquet"]});
    let result = hosted
        .0
        .generate(
            &generate,
            "spawned-generation",
            &prisena_core::SelectedGenerationDestination::Selected {
                directory_id: destination.directory_id,
            },
            "generated",
            &serde_json::to_vec(&request).unwrap(),
            |result| {
                result
                    .generation_result
                    .ok_or(HarnessError::InvalidReply("Generation envelope"))
            },
        )
        .unwrap();
    // The Worker wrote beneath the directory descriptor the Host delivered
    // and renamed its staging tree into place: one child, nothing beside it.
    let published = result.receipt.published_generation.unwrap();
    assert_eq!(published.total_rows, 5);
    let output = hosted
        .workbench
        .resolve_published_output(&published.outputs[0].output_reference)
        .unwrap();
    assert_eq!(
        output.path,
        directory.join("generated/parquet/region.parquet")
    );
    assert_eq!(std::fs::read_dir(&directory).unwrap().count(), 1);
    std::fs::remove_dir_all(&directory).unwrap();
}

#[test]
#[ignore = "requires the paired Worker with Parquet and Query"]
fn spawned_worker_classifies_public_query_planning_failures() {
    use prisena_format_plugin_contract::{
        OperationFailureStage, OperationFailureV1, QueryPlanningCategory,
    };

    let _serial = one_spawned_worker_at_a_time();
    let hosted = HostedPlugin::spawn("parquet");
    let session = hosted.open_demo();
    for (sql, category, message) in [
        (
            "SELECT * FROM nonexistent",
            QueryPlanningCategory::UnknownTable,
            "Unknown table \"nonexistent\". Tables in this Session: data, row_groups, column_chunks, pages",
        ),
        (
            "DELETE FROM data",
            QueryPlanningCategory::ReadOnlyRequired,
            "Prisena accepts only read-only queries.",
        ),
    ] {
        let job = hosted.submit_query(&session, sql);
        let terminal = hosted.wait_terminal(&job);
        assert_eq!(state(&terminal), JobState::Failed);
        let failure = OperationFailureV1::from_wire(terminal.failure.as_ref().unwrap()).unwrap();
        assert_eq!(
            (failure.code.as_str(), failure.subject.as_str()),
            ("queryPlanningFailed", "sql")
        );
        let detail = failure.diagnostic.unwrap();
        assert_eq!(detail.stage, OperationFailureStage::Planning);
        assert_eq!(detail.planning_category, Some(category));
        assert_eq!(detail.message, message);
        assert!(!detail.truncated);
    }
    assert!(hosted.connection.is_live());
}

#[test]
#[ignore = "spawns the built Worker binary; run bun run worker:build first"]
fn spawned_worker_logs_failed_jobs_and_projections_with_real_origins() {
    use std::io::Write;

    let _serial = one_spawned_worker_at_a_time();
    let hosted = HostedPlugin::spawn("parquet");
    let path = std::env::temp_dir().join(format!(
        "prisena-short-footer-{}.parquet",
        std::process::id()
    ));
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .unwrap();
    file.write_all(b"PAR1").unwrap();
    drop(file);
    let failed_open = open_in(
        &hosted.workbench,
        "parquet.open.v1",
        "open-short-footer",
        &path,
        b"{}",
    )
    .unwrap_err();
    std::fs::remove_file(&path).unwrap();
    assert_eq!(state(&failed_open), JobState::Failed);
    assert_eq!(
        failed_open.failure.as_ref().unwrap().code.as_deref(),
        Some("parquetCaptureFailed")
    );

    let session = hosted.open_demo();
    assert!(
        hosted
            .workbench
            .project_retained(
                "parquet.schema.v1",
                &session,
                PrivateFormatPayload::new(br#"{"limit":"bad"}"#.to_vec()).unwrap(),
            )
            .is_err()
    );

    let job = hosted.submit_query(&session, "SELECT CAST(note AS BIGINT) FROM data");
    let failed_query = hosted.wait_terminal(&job);
    assert_eq!(state(&failed_query), JobState::Failed);
    assert_eq!(
        failed_query.failure.as_ref().unwrap().code.as_deref(),
        Some("queryExecutionFailed")
    );

    let spawned = hosted.spawned();
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        let snapshot = spawned
            .supervisor
            .worker_log_snapshot(&spawned.entry_reference, None)
            .unwrap()
            .unwrap();
        let failures: Vec<_> = snapshot
            .records
            .iter()
            .filter_map(|record| match &record.event {
                WorkerLogEvent::Failure(failure) => Some(failure),
                _ => None,
            })
            .collect();
        if failures.len() >= 3 {
            assert_eq!(
                snapshot.epoch_reference.as_deref(),
                Some(spawned.epoch_reference.as_str())
            );
            for (expected, filename) in [
                (
                    "parquetCaptureFailed",
                    "plugins/formats/parquet/native/src/lib.rs",
                ),
                (
                    "privateSchemaMismatch",
                    "crates/prisena-plugin-sdk/src/plugin_support.rs",
                ),
                (
                    "queryExecutionFailed",
                    "crates/prisena-default-worker/src/query_engine.rs:",
                ),
            ] {
                let records: Vec<_> = failures
                    .iter()
                    .filter(|record| record.code == expected)
                    .collect();
                assert_eq!(records.len(), 1, "{failures:?}");
                assert!(
                    records[0]
                        .origin
                        .as_ref()
                        .is_some_and(|origin| origin.starts_with(filename)),
                    "{records:?}"
                );
            }
            let callback_job = |operation| {
                failures
                    .iter()
                    .find_map(|failure| match &failure.scope {
                        WorkerFailureScope::Job(job) if failure.operation == operation => Some(job),
                        _ => None,
                    })
                    .expect("failed operation retains its Worker-local Job reference")
            };
            assert_ne!(
                callback_job("parquet.open.v1"),
                callback_job("parquet.query.v1")
            );
            assert!(failures.iter().any(|failure| {
                matches!(failure.scope, WorkerFailureScope::Projection(_))
                    && failure.operation == "parquet.schema.v1"
            }));
            break;
        }
        assert!(
            Instant::now() < deadline,
            "missing observations: {failures:?}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(hosted.connection.is_live());
}

#[test]
#[ignore = "requires paired Parquet Worker; set PRISENA_SMOKE_EXPECT_DEVELOPER_DETAIL=1 for development"]
fn spawned_worker_labels_only_eligible_developer_query_causes() {
    let _serial = one_spawned_worker_at_a_time();
    let compiled_detail =
        std::env::var("PRISENA_SMOKE_EXPECT_DEVELOPER_DETAIL").as_deref() == Ok("1");
    for host_detail in [false, true] {
        let hosted = HostedPlugin::spawn_with_detail("parquet", host_detail);
        let session = hosted.open_demo();
        for (sql, code, subject, evidence) in [
            (
                "SELECT CAST(note AS BIGINT) FROM data",
                "queryExecutionFailed",
                "datafusion",
                "cast",
            ),
            (
                "SELECT regexp_like(note, '(') FROM data",
                "queryExecutionFailed",
                "datafusion",
                "unclosed group",
            ),
            (
                "SELECT nonexistent_function(note) FROM data",
                "queryPlanningFailed",
                "sql",
                "nonexistent_function",
            ),
        ] {
            let job = hosted.submit_query(&session, sql);
            let terminal = hosted.wait_terminal(&job);
            assert_eq!(state(&terminal), JobState::Failed, "{sql}");
            let failure = terminal.failure.unwrap();
            assert_eq!(failure.code.as_deref(), Some(code));
            assert_eq!(failure.subject.as_deref(), Some(subject));
            if compiled_detail && host_detail {
                let detail = failure.developer_detail.expect("eligible local detail");
                assert!(detail.unclassified, "{sql}");
                assert!(
                    detail.message.to_ascii_lowercase().contains(evidence),
                    "{sql}"
                );
                assert!(!detail.message.chars().any(char::is_control));
            } else {
                assert!(failure.developer_detail.is_none(), "{sql}");
            }
        }
        assert!(hosted.connection.is_live());
    }
}

#[test]
#[ignore = "real paired Worker, set PRISENA_SMOKE_EXPECT_DEVELOPER_DETAIL=1 for the development build"]
fn spawned_worker_detail_requires_the_worker_feature_and_host_selection() {
    use std::io::Write;

    let _serial = one_spawned_worker_at_a_time();
    let worker_detail =
        std::env::var("PRISENA_SMOKE_EXPECT_DEVELOPER_DETAIL").as_deref() == Ok("1");
    for host_detail in [false, true] {
        let hosted = HostedPlugin::spawn_with_detail("parquet", host_detail);
        let path = std::env::temp_dir().join(format!(
            "prisena-detail-test-{}.parquet",
            std::process::id()
        ));
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .unwrap();
        file.write_all(b"PAR1").unwrap();
        drop(file);
        let failed = open_in(
            &hosted.workbench,
            "parquet.open.v1",
            "open-detail",
            &path,
            b"{}",
        );
        std::fs::remove_file(path).unwrap();
        let failed = failed.unwrap_err();
        let failure = failed.failure.as_ref().unwrap();
        assert!(
            failure
                .origin
                .as_deref()
                .unwrap()
                .starts_with("plugins/formats/parquet/")
        );
        let allowed = worker_detail && host_detail;
        assert_eq!(failure.developer_detail.is_some(), allowed);
        if let Some(detail) = &failure.developer_detail {
            assert_eq!(
                detail.message,
                "The selected file is too short to contain a Parquet footer"
            );
        }

        let session = hosted.open_demo();
        let error = hosted
            .workbench
            .project_retained(
                "parquet.schema.v1",
                &session,
                PrivateFormatPayload::new(br#"{"limit":"bad"}"#.to_vec()).unwrap(),
            )
            .unwrap_err();
        let failure = error.operation_failure.unwrap();
        assert!(
            failure
                .origin
                .as_deref()
                .unwrap()
                .starts_with("crates/prisena-plugin-sdk/")
        );
        assert_eq!(failure.developer_detail.is_some(), allowed);
        if let Some(detail) = &failure.developer_detail {
            assert_eq!(
                detail.message,
                "A private request value violates its schema"
            );
        }
        assert!(hosted.connection.is_live());
    }
}

#[test]
#[ignore = "spawns the built Worker binary; run `bun run worker:build` first"]
fn spawned_worker_loss_fences_its_epoch_and_retry_rebinds_nothing() {
    let _serial = one_spawned_worker_at_a_time();
    let mut hosted = HostedPlugin::spawn("parquet");
    let session = hosted.open_demo();
    let children = worker_children(&worker_binary());
    assert_eq!(children.len(), 1, "one process per started plugin");
    let lost_scratch = scratch_of(children[0]);
    let spawned = hosted.spawned();
    let deadline = Instant::now() + Duration::from_secs(2);
    let opened_log = loop {
        let log = spawned
            .supervisor
            .worker_log_snapshot(&spawned.entry_reference, None)
            .unwrap()
            .unwrap();
        if log
            .records
            .iter()
            .any(|record| record.event == WorkerLogEvent::Confined)
        {
            break log;
        }
        assert!(
            Instant::now() < deadline,
            "the paired confined Worker must write its readiness record"
        );
        std::thread::sleep(Duration::from_millis(10));
    };
    assert_eq!(
        opened_log.epoch_reference.as_deref(),
        Some(spawned.epoch_reference.as_str())
    );

    // An abrupt exit, as a crash would end it.
    assert_eq!(unsafe { libc::kill(children[0], libc::SIGKILL) }, 0);
    let failed = wait_for_entry(hosted.spawned(), |entry| {
        entry.status == WorkerAvailabilityStatusV1::Failed
            && entry.recovery == WorkerRecoveryStateV1::Retryable
    });
    assert!(failed.epoch_reference.is_none());
    assert!(!hosted.connection.is_live());
    let lost_log = hosted
        .spawned()
        .supervisor
        .worker_log_snapshot(&failed.entry_reference, Some(opened_log.attempt))
        .unwrap()
        .unwrap();
    assert!(lost_log.records.iter().any(|record| matches!(
        record.event,
        WorkerLogEvent::Exited {
            exit: WorkerExit::Signal(libc::SIGKILL),
            ..
        }
    )));
    assert!(
        !hosted
            .connection
            .diagnostic_endpoint()
            .unwrap()
            .counters()
            .open,
        "a lost business connection cannot remain an eligible diagnostic endpoint"
    );
    assert!(
        !process_exists(children[0]),
        "cleanup reaps the lost process"
    );
    assert!(
        !lost_scratch.exists(),
        "Host cleanup must reclaim the crashed Worker's scratch"
    );
    assert_eq!(
        hosted
            .workbench
            .session_presentation(&session)
            .unwrap()
            .state,
        SessionPresentationState::Lost
    );
    let projection = hosted.workbench.project_retained(
        "parquet.schema.v1",
        &session,
        PrivateFormatPayload::new(b"{}".to_vec()).unwrap(),
    );
    assert!(projection.is_err(), "a lost Session reads nothing");

    // Retry mints a fresh epoch for the same entry and restores Callability
    // only: the old Session stays lost and a new Open serves a new one.
    let spawned = hosted.spawned();
    spawned
        .supervisor
        .retry_failed_entry(
            &spawned.entry_reference,
            failed.state_revision.parse().unwrap(),
        )
        .unwrap();
    let ready = acquire(&spawned.supervisor, &spawned.open_operation);
    assert_eq!(ready.entry_reference, spawned.entry_reference);
    assert_ne!(ready.epoch_reference, spawned.epoch_reference);
    let replacement_log = spawned
        .supervisor
        .worker_log_snapshot(&ready.entry_reference, None)
        .unwrap()
        .unwrap();
    assert_ne!(replacement_log.attempt, opened_log.attempt);
    let previous_log = spawned
        .supervisor
        .worker_log_snapshot(&ready.entry_reference, Some(opened_log.attempt))
        .unwrap()
        .unwrap();
    assert_eq!(previous_log.epoch_reference, opened_log.epoch_reference);
    let selected = spawned
        .supervisor
        .select_worker_log(
            &ready.entry_reference,
            None,
            opened_log.epoch_reference.as_deref(),
        )
        .unwrap()
        .unwrap();
    assert_eq!(selected.snapshot.attempt, opened_log.attempt);
    assert_eq!(selected.latest_attempt, replacement_log.attempt);
    assert_eq!(selected.previous_attempt, Some(opened_log.attempt));
    assert!(
        spawned
            .supervisor
            .select_worker_log(
                &ready.entry_reference,
                Some(replacement_log.attempt),
                opened_log.epoch_reference.as_deref(),
            )
            .unwrap()
            .is_none()
    );
    prisena_plugin_harness::register(&hosted.process, &ready).unwrap();
    hosted.0.connection = Arc::clone(&ready.connection);
    let replacement = worker_children(&worker_binary());
    assert_eq!(replacement.len(), 1);
    assert_ne!(replacement[0], children[0]);
    let replacement_scratch = scratch_of(replacement[0]);
    assert_ne!(replacement_scratch, lost_scratch);

    let reopened = hosted.open_demo();
    assert_ne!(reopened, session);
    let count = hosted.query(&reopened, "SELECT COUNT(*) AS row_count FROM data");
    assert_eq!(first_count(&count), 6_000);
    assert_eq!(
        hosted
            .workbench
            .session_presentation(&session)
            .unwrap()
            .state,
        SessionPresentationState::Lost
    );
    drop(hosted);
    assert!(
        !process_exists(replacement[0]),
        "the replacement was not reaped"
    );
    assert!(
        !replacement_scratch.exists(),
        "Host cleanup must reclaim the replacement Worker's scratch"
    );
}

#[test]
#[ignore = "real Worker loss and three Host captures; run `bun run worker:build` first"]
fn spawned_worker_loss_does_not_poison_subsequent_capture_generations() {
    use prisena_core::performance_capture::{
        PerformanceCaptureControlRequestV1 as Control, PerformanceCapturePhaseV1 as Phase,
        PerformanceClockProbeRequestV1, PerformancePresentationV1, PerformanceSegmentDispositionV1,
        PerformanceSegmentRequestV1, PerformanceSegmentSchemaV1,
    };
    use prisena_core::performance_recorder::{MonotonicPerformanceClock, PerformanceRecorder};
    const OWNER: &str = "window-spawned";
    const REALMS: [(&str, &str); 2] = [(OWNER, "0000000000000001"), ("editor", "0000000000000002")];
    fn ingest(
        recorder: &PerformanceRecorder,
        inputs: Vec<prisena_format_plugin_host::WorkerDiagnosticObservation>,
    ) {
        let anchor = prisena_format_plugin_host::diagnostic_monotonic_ns();
        let now = recorder.now_us();
        for input in inputs {
            recorder.ingest_worker_stream(input, anchor, now);
        }
    }
    fn gate(recorder: &PerformanceRecorder) {
        let (_, active) = recorder.worker_gate_view();
        let (owner, generation) =
            active.map_or((None, 0), |(owner, generation)| (Some(owner), generation));
        ingest(
            recorder,
            set_diagnostic_capture(owner.as_deref(), generation),
        );
    }
    fn begin(recorder: &PerformanceRecorder) -> u64 {
        recorder
            .control(
                OWNER,
                Control::Record {
                    extend_until_jobs_settle: false,
                },
            )
            .unwrap();
        gate(recorder);
        let generation = recorder.view(OWNER, false).capture_generation;
        for (label, realm) in REALMS {
            recorder
                .clock_probe(
                    OWNER,
                    label,
                    PerformanceClockProbeRequestV1 {
                        capture_generation: generation,
                        realm_instance: realm.into(),
                        presentation: PerformancePresentationV1::Owner,
                    },
                )
                .unwrap();
        }
        generation
    }
    fn finish(
        recorder: &PerformanceRecorder,
        generation: u64,
    ) -> prisena_core::performance_capture::PerformanceCoverageV1 {
        ingest(
            recorder,
            prisena_format_plugin_host::drain_worker_diagnostics(),
        );
        recorder.control(OWNER, Control::Stop).unwrap();
        gate(recorder);
        // Match the native pump: tick after Off acknowledgement, then publish
        // state/flush. A dead receiver used to spend this entire final window.
        recorder.tick();
        let state = recorder.view(OWNER, false);
        if let Some(token) = &state.capture_token {
            println!(
                "premature freeze generation={generation} coverage={}",
                serde_json::to_string(&recorder.frozen(OWNER, token).unwrap().preview.coverage)
                    .unwrap()
            );
        }
        assert_eq!(state.phase, Phase::Stopping);
        let (_, flush) = recorder.take_flush().unwrap();
        assert_eq!(flush.capture_generation, generation);
        for (label, realm) in REALMS {
            let result = recorder.segment(
                OWNER,
                label,
                PerformanceSegmentRequestV1 {
                    schema_version: PerformanceSegmentSchemaV1::V1,
                    capture_generation: generation,
                    realm_instance: realm.into(),
                    sequence: 1,
                    presentation: PerformancePresentationV1::Owner,
                    environment: None,
                    final_segment: true,
                    snapshot_sequence: None,
                    dropped: 0,
                    skipped_entries: 0,
                    skipped_entries_saturated: false,
                    clock_probes: vec![],
                    records: vec![],
                },
            );
            assert_eq!(
                result.disposition,
                PerformanceSegmentDispositionV1::Accepted
            );
        }
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            recorder.tick();
            let state = recorder.view(OWNER, false);
            if let Some(token) = state.capture_token {
                let frozen = recorder.frozen(OWNER, &token).unwrap();
                let coverage = frozen.preview.coverage;
                println!(
                    "capture generation={generation} coverage={}",
                    serde_json::to_string(&coverage).unwrap()
                );
                recorder
                    .control(
                        OWNER,
                        Control::Discard {
                            capture_token: token,
                        },
                    )
                    .unwrap();
                return coverage;
            }
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    let _serial = one_spawned_worker_at_a_time();
    let recorder = PerformanceRecorder::new(Arc::new(MonotonicPerformanceClock::default()));
    let first = begin(&recorder);
    let mut hosted = HostedPlugin::spawn("parquet");
    let session = hosted.open_demo();
    let retained = Arc::clone(&hosted.connection);
    let endpoint = retained.diagnostic_endpoint().unwrap();
    let pid = worker_children(&worker_binary())[0];
    assert_eq!(unsafe { libc::kill(pid, libc::SIGKILL) }, 0);
    let failed = wait_for_entry(hosted.spawned(), |entry| {
        entry.status == WorkerAvailabilityStatusV1::Failed
            && entry.recovery == WorkerRecoveryStateV1::Retryable
    });
    assert!(!endpoint.counters().open);
    let loss = finish(&recorder, first);
    assert_eq!(
        loss.closed_realms, 1,
        "loss capture retains honest closure coverage"
    );
    assert_eq!(
        loss.missing_final, 0,
        "both live WebViews can deliver finals after loss"
    );
    assert_eq!(loss.invalid, 0);

    let next = begin(&recorder);
    let clean = finish(&recorder, next);
    assert_eq!(
        (clean.closed_realms, clean.missing_final, clean.invalid),
        (0, 0, 0)
    );
    // A replacement is eligible, while the lost Session/connection stays retained.
    let spawned = hosted.spawned();
    spawned
        .supervisor
        .retry_failed_entry(
            &spawned.entry_reference,
            failed.state_revision.parse().unwrap(),
        )
        .unwrap();
    let ready = acquire(&spawned.supervisor, &spawned.open_operation);
    prisena_plugin_harness::register(&hosted.process, &ready).unwrap();
    hosted.0.connection = Arc::clone(&ready.connection);
    let later = begin(&recorder);
    let reopened = hosted.open_demo();
    assert_eq!(
        first_count(&hosted.query(&reopened, "SELECT COUNT(*) AS n FROM data")),
        6_000
    );
    let clean = finish(&recorder, later);
    assert_eq!(
        (clean.closed_realms, clean.missing_final, clean.invalid),
        (0, 0, 0)
    );
    assert_eq!(
        hosted
            .workbench
            .session_presentation(&session)
            .unwrap()
            .state,
        SessionPresentationState::Lost
    );
    assert!(!retained.is_live());
}

#[test]
#[ignore = "real optional FD202 through posix_spawn and Seatbelt; build the Worker first"]
fn spawned_worker_diagnostics_are_confined_and_optional() {
    let _serial = one_spawned_worker_at_a_time();
    let hosted = HostedPlugin::spawn("parquet");
    let pid = worker_children(&worker_binary())[0];
    let epoch = directory_entry(hosted.spawned()).epoch_reference;
    let endpoint = hosted
        .connection
        .diagnostic_endpoint()
        .expect("optional FD202 created");
    assert!(endpoint.counters().parked);
    let session = hosted.open_demo();
    assert_eq!(
        first_count(&hosted.query(&session, "SELECT COUNT(*) FROM data")),
        6000
    );
    assert!(endpoint.set_generation(1));
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        // Ready is emitted only by the receiver created AFTER confine_process.
        if endpoint
            .drain()
            .iter()
            .any(|p| p.kind == prisena_format_plugin_contract::worker_diagnostics::Kind::Ready)
        {
            break;
        }
        assert!(Instant::now() < deadline, "no post-Seatbelt reply");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(endpoint.probe());
    loop {
        if let Some(packet) = endpoint
            .drain()
            .into_iter()
            .find(|p| p.kind == prisena_format_plugin_contract::worker_diagnostics::Kind::Clock)
        {
            let r = packet.records[0];
            // Actual Host-send / Worker-receive / Worker-send / Host-receive.
            let received = prisena_worker_diagnostics::monotonic_ns();
            assert!(
                r.tick > 0
                    && r.tick <= r.value
                    && r.value <= r.auxiliary
                    && r.auxiliary <= received
            );
            assert!(received - r.tick < 1_000_000_000);
            break;
        }
        assert!(Instant::now() < deadline, "no confined clock reply");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        first_count(&hosted.query(&session, "SELECT COUNT(*) FROM data")),
        6000
    );
    assert!(endpoint.set_generation(0));
    assert!(endpoint.counters().parked);
    let before = endpoint.counters();
    assert_eq!(
        first_count(&hosted.query(&session, "SELECT COUNT(*) FROM data")),
        6000
    );
    std::thread::sleep(Duration::from_millis(30));
    let after = endpoint.counters();
    assert_eq!(before.received, after.received);
    assert_eq!(before.clocks, after.clocks);
    assert_eq!(worker_children(&worker_binary()), vec![pid]);
    assert_eq!(directory_entry(hosted.spawned()).epoch_reference, epoch);
    drop(endpoint);
    drop(hosted);
    assert!(!process_exists(pid));
}

#[path = "spawned_table_rows_probe.rs"]
pub(super) mod table_rows;
