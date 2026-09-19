use std::collections::BTreeSet;
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use prisena_format_plugin_contract::{
    ArtifactIdentity, CoarseBuildGroup, CoarseBuildGroupKind, PlatformIdentity,
    QueryEvidenceAvailabilityV1, QueryEvidenceKindV1, QueryRunEnvelopeV1, QuerySettingValueV1,
    QuerySettingsSnapshotV1, Sha256Digest, WorkerJobSettingsV1, WorkerOpenReadPolicyV1,
    WorkerStartupHelloV1, WorkerStartupRequestV1, WorkerStartupShutdownV1, WorkerStartupStoppedV1,
    grpc_wire::{
        AckDisposition, DelegatedOutputAuthority, GenerationOutputDisposition, JobState,
        LocalSourceAuthority, LocalSourceForm, OwnerKind, OwnerReference, SourceAuthority,
        source_authority,
    },
    managed_function_catalog_sha256, managed_operation_protocol_policy_v1,
    managed_startup_contract_identity_v1,
};
use prisena_format_plugin_host::{
    FrozenHostJobPolicy, HostJobRequest, WorkerConnection, WorkerConnectionConfig,
    WorkerConnectionError,
};
use serde::{Serialize, de::DeserializeOwned};

const STARTUP_FD: i32 = 198;
const OPERATION_CONTROL_FD: i32 = 199;
const OPERATION_DATA_FD: i32 = 200;
static NATIVE_PROCESS_TEST_LOCK: Mutex<()> = Mutex::new(());

#[test]
fn lifecycle_binary_sends_exact_hello_and_confirms_clean_stop() {
    let _serial = native_process_test_lock();
    let (mut startup, child_startup) = UnixStream::pair().unwrap();
    let (operation_control, child_operation_control) = UnixStream::pair().unwrap();
    let (operation_data, child_operation_data) = UnixStream::pair().unwrap();
    startup
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    startup
        .set_write_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let inherited = [
        (child_startup.as_raw_fd(), STARTUP_FD),
        (child_operation_control.as_raw_fd(), OPERATION_CONTROL_FD),
        (child_operation_data.as_raw_fd(), OPERATION_DATA_FD),
    ];
    let mut command = Command::new(env!("CARGO_BIN_EXE_prisena-default-worker"));
    command
        .args([
            "--startup-fd",
            &STARTUP_FD.to_string(),
            "--operation-control-fd",
            &OPERATION_CONTROL_FD.to_string(),
            "--operation-data-fd",
            &OPERATION_DATA_FD.to_string(),
            "--connection-epoch",
            "1",
        ])
        .env_clear()
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    unsafe {
        command.pre_exec(move || {
            for (source, target) in inherited {
                if source == target {
                    let flags = libc::fcntl(source, libc::F_GETFD);
                    if flags < 0
                        || libc::fcntl(source, libc::F_SETFD, flags & !libc::FD_CLOEXEC) < 0
                    {
                        return Err(std::io::Error::last_os_error());
                    }
                } else if libc::dup2(source, target) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
            }
            Ok(())
        });
    }
    let mut child = command.spawn().unwrap();
    drop(child_startup);
    drop(child_operation_control);
    drop(child_operation_data);

    let platform = PlatformIdentity {
        operating_system: std::env::consts::OS.into(),
        architecture: std::env::consts::ARCH.into(),
    };
    let request = WorkerStartupRequestV1 {
        startup_contract: managed_startup_contract_identity_v1(&platform),
        function_catalog_sha256: managed_function_catalog_sha256(),
        artifact: ArtifactIdentity {
            manifest_sha256: Sha256Digest("a".repeat(64)),
            content_sha256: Sha256Digest("b".repeat(64)),
        },
        worker_group_id: "prisena.default-worker.v1".into(),
        format_ids: vec!["parquet".into()],
        provided_functions: vec![
            "parquet.generate".into(),
            "parquet.query".into(),
            "parquet.recognize".into(),
        ],
        selected_function_ids: vec![
            "parquet.generate".into(),
            "parquet.query".into(),
            "parquet.recognize".into(),
        ],
        compiled_private_roles: lifecycle_private_roles(),
        build_groups: vec![
            CoarseBuildGroup {
                format_id: "parquet".into(),
                kind: CoarseBuildGroupKind::Inspect,
            },
            CoarseBuildGroup {
                format_id: "parquet".into(),
                kind: CoarseBuildGroupKind::Query,
            },
            CoarseBuildGroup {
                format_id: "parquet".into(),
                kind: CoarseBuildGroupKind::Generate,
            },
        ],
        launch_nonce: "c".repeat(64),
        process_epoch: "epoch-1".into(),
    };
    write_frame(&mut startup, &request);
    let hello: WorkerStartupHelloV1 = read_frame(&mut startup);
    assert_eq!(hello, hello_for(&request));

    drop(operation_control);
    drop(operation_data);
    let shutdown = WorkerStartupShutdownV1 {
        launch_nonce: request.launch_nonce.clone(),
        process_epoch: request.process_epoch.clone(),
        shutdown_nonce: "d".repeat(64),
    };
    write_frame(&mut startup, &shutdown);
    let stopped: WorkerStartupStoppedV1 = read_frame(&mut startup);
    assert_eq!(stopped.launch_nonce, shutdown.launch_nonce);
    assert_eq!(stopped.process_epoch, shutdown.process_epoch);
    assert_eq!(stopped.shutdown_nonce, shutdown.shutdown_nonce);
    assert!(stopped.clean);
    assert!(child.wait().unwrap().success());
}

#[test]
fn lifecycle_adapter_publishes_complete_bounded_worker_sessions() {
    let _serial = native_process_test_lock();
    let mut worker = start_connected_worker();
    let open_policy = FrozenHostJobPolicy::new(
        0,
        WorkerJobSettingsV1::default(),
        WorkerOpenReadPolicyV1 {
            session_retained_mib: 192,
            process_retained_mib: 192,
            process_sessions: 1,
            evidence_window_rows: 10,
            ..WorkerOpenReadPolicyV1::default()
        },
    )
    .unwrap();
    let (job, result) = submit_open(
        &worker.connection,
        "open-complete",
        serde_json::json!({
            "value": "complete overview",
            "structureItems": 8,
            "retainedBytes": 4096,
        }),
        open_policy,
    );
    assert_eq!(JobState::try_from(job.state).unwrap(), JobState::Succeeded);
    let reference = result.unwrap();
    let session_id = reference
        .published_session
        .as_ref()
        .and_then(|session| session.session_id.clone())
        .unwrap();
    let open = worker.connection.fetch_result(reference.clone()).unwrap();
    let open: serde_json::Value = serde_json::from_slice(&open.private_result).unwrap();
    assert_eq!(open["overview"], "complete overview");
    assert_eq!(open["structureCoverage"]["complete"], true);
    assert_eq!(open["appliedOpenBudget"]["scope"], "workerEpoch");
    assert_eq!(open["appliedOpenBudget"]["status"], "applied");
    assert_eq!(open["appliedOpenBudget"]["sessionRetainedMib"], 192);
    assert_eq!(open["retainedAccount"]["scope"], "workerSession");
    assert_eq!(open["retainedAccount"]["measuredBytes"], 4096);
    assert_eq!(
        worker.connection.acknowledge_result(reference).unwrap(),
        AckDisposition::Claimed
    );

    let first = worker
        .connection
        .project_retained(
            "lifecycle.project",
            session_id.clone(),
            br#"{"kind":"structure","offset":0,"limit":3}"#.to_vec(),
        )
        .unwrap();
    let repeated = worker
        .connection
        .project_retained(
            "lifecycle.project",
            session_id.clone(),
            br#"{"kind":"structure","offset":0,"limit":3}"#.to_vec(),
        )
        .unwrap();
    assert_eq!(first, repeated);
    let first: serde_json::Value = serde_json::from_slice(&first).unwrap();
    assert_eq!(first["items"].as_array().unwrap().len(), 3);
    assert_eq!(first["coverage"]["total"], 8);
    let outline = worker
        .connection
        .project_retained(
            "lifecycle.project",
            session_id.clone(),
            br#"{"kind":"outline","offset":6,"limit":8}"#.to_vec(),
        )
        .unwrap();
    let outline: serde_json::Value = serde_json::from_slice(&outline).unwrap();
    assert_eq!(outline["items"].as_array().unwrap().len(), 2);
    assert_eq!(outline["coverage"]["complete"], true);
    let overview = worker
        .connection
        .project_retained(
            "lifecycle.project",
            session_id.clone(),
            br#"{"kind":"overview"}"#.to_vec(),
        )
        .unwrap();
    let overview: serde_json::Value = serde_json::from_slice(&overview).unwrap();
    assert_eq!(overview["overview"], "complete overview");

    let query_declaration = worker
        .connection
        .operation_declarations()
        .find(|operation| operation.operation_key == "lifecycle.query")
        .and_then(|operation| operation.query.as_ref())
        .unwrap();
    let engine_settings = QuerySettingsSnapshotV1 {
        schema: query_declaration.settings_schema.clone(),
        values: vec![
            QuerySettingValueV1::NullableInteger {
                key: "queryEngine.memoryLimitMib".into(),
                value: None,
            },
            QuerySettingValueV1::Boolean {
                key: "queryEngine.diskSpill".into(),
                value: true,
            },
            QuerySettingValueV1::Integer {
                key: "queryEngine.targetPartitions".into(),
                value: 1,
            },
            QuerySettingValueV1::Integer {
                key: "queryEngine.batchSize".into(),
                value: 512,
            },
            QuerySettingValueV1::Boolean {
                key: "queryEngine.parquetPushdownFilters".into(),
                value: false,
            },
        ],
    };
    let prepared_query = worker
        .connection
        .prepare_query_job_with_policy(
            HostJobRequest {
                operation_key: "lifecycle.query".into(),
                owner: owner(OwnerKind::Session, "window-native", &session_id),
                session_id: Some(session_id.clone()),
                private_request: serde_json::to_vec(&serde_json::json!({
                    "sql": "select id, value from data order by id",
                    "planOnlyUnavailable": true,
                }))
                .unwrap(),
                source_reference: Some("source-open-complete".into()),
                connection_revision: None,
                source_authority: None,
                output_authority: None,
            },
            engine_settings,
            open_policy,
        )
        .unwrap();
    let query_job = worker
        .connection
        .submit_prepared(&prepared_query)
        .unwrap()
        .job
        .unwrap();
    let query_terminal = worker.connection.wait_for_terminal(&query_job).unwrap();
    assert_eq!(
        JobState::try_from(query_terminal.state).unwrap(),
        JobState::Succeeded
    );
    let query_reference = query_terminal.result.unwrap();
    let query_run: QueryRunEnvelopeV1 =
        serde_json::from_slice(query_reference.query_run_envelope_json.as_deref().unwrap())
            .unwrap();
    assert_eq!(query_run.target.revision, open["revision"]);
    assert_eq!(query_run.engine.engine_id, "datafusion");
    assert_eq!(query_run.result_coverage.total_rows, 8);
    assert_eq!(query_run.result_coverage.retained_rows, 8);
    assert!(query_run.result_coverage.complete_execution);
    let plan_only = query_run
        .evidence
        .iter()
        .find(|evidence| evidence.kind == QueryEvidenceKindV1::PlanOnly)
        .unwrap();
    assert_eq!(
        plan_only.availability,
        QueryEvidenceAvailabilityV1::Unavailable
    );
    let query_result = worker
        .connection
        .fetch_result(query_reference.clone())
        .unwrap();
    let query_result: serde_json::Value =
        serde_json::from_slice(&query_result.private_result).unwrap();
    assert_eq!(query_result["output"]["execution"]["totalRows"], 8);
    assert_eq!(
        query_result["output"]["execution"]["rows"]
            .as_array()
            .unwrap()
            .len(),
        8
    );
    assert!(
        !query_result["output"]["observedEngineOptions"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        worker
            .connection
            .acknowledge_result(query_reference)
            .unwrap(),
        AckDisposition::Claimed
    );

    let at_capacity = submit_open(
        &worker.connection,
        "open-capacity",
        serde_json::json!({"value": "must fail"}),
        open_policy,
    )
    .0;
    assert_eq!(
        JobState::try_from(at_capacity.state).unwrap(),
        JobState::Failed
    );
    assert!(at_capacity.result.is_none());
    assert_eq!(
        worker
            .connection
            .release_session(
                owner(OwnerKind::Session, "window-native", &session_id),
                session_id.clone(),
            )
            .unwrap(),
        AckDisposition::Released
    );
    assert_eq!(
        worker
            .connection
            .project_retained(
                "lifecycle.project",
                session_id,
                br#"{"kind":"overview"}"#.to_vec(),
            )
            .unwrap_err(),
        WorkerConnectionError::NotFound
    );

    for (open_id, request) in [
        (
            "open-witness-failure",
            serde_json::json!({"finalWitnessValid": false}),
        ),
        (
            "open-capture-failure",
            serde_json::json!({"failAfterCapture": true}),
        ),
        (
            "open-retention-failure",
            serde_json::json!({"retainedBytes": 193_u64 * 1024 * 1024}),
        ),
    ] {
        let terminal = submit_open(&worker.connection, open_id, request, open_policy).0;
        assert_eq!(
            JobState::try_from(terminal.state).unwrap(),
            JobState::Failed
        );
        assert!(terminal.result.is_none());
    }

    let prepared = worker
        .connection
        .prepare_job_with_policy(
            HostJobRequest {
                operation_key: "lifecycle.open".into(),
                owner: owner(OwnerKind::Open, "window-native", "open-canceled"),
                session_id: None,
                private_request: serde_json::to_vec(&serde_json::json!({
                    "delayMillis": 250,
                }))
                .unwrap(),
                source_reference: None,
                connection_revision: None,
                source_authority: Some(local_source("source-canceled")),
                output_authority: None,
            },
            open_policy,
        )
        .unwrap();
    let canceled_job = worker
        .connection
        .submit_prepared(&prepared)
        .unwrap()
        .job
        .unwrap();
    std::thread::sleep(Duration::from_millis(10));
    worker
        .connection
        .cancel_job(None, Some(canceled_job.clone()))
        .unwrap();
    let canceled = worker.connection.wait_for_terminal(&canceled_job).unwrap();
    assert_eq!(
        JobState::try_from(canceled.state).unwrap(),
        JobState::Canceled
    );
    assert!(canceled.result.is_none());

    worker.stop();
}

#[test]
fn lifecycle_generation_owns_helpers_and_publishes_one_create_only_child() {
    let _serial = native_process_test_lock();
    let mut worker = start_connected_worker();
    let parent = tempfile::tempdir().unwrap();
    let canonical_parent = parent.path().canonicalize().unwrap();
    let metadata = canonical_parent.metadata().unwrap();
    let generation_id = "generation-native-1";
    let directory_name = "tpch-native";
    let authority = DelegatedOutputAuthority {
        authority_id: Some("output-authority-native-1".into()),
        owner_window_id: Some("window-native".into()),
        generation_id: Some(generation_id.into()),
        worker_group_id: Some("prisena.default-worker.v1".into()),
        process_epoch: Some("epoch-1".into()),
        function_id: Some("parquet.generate".into()),
        operation_key: Some("lifecycle.generate".into()),
        canonical_parent: canonical_parent.as_os_str().as_bytes().to_vec(),
        parent_device: metadata.dev(),
        parent_inode: metadata.ino(),
        child_name: Some(directory_name.into()),
    };
    let policy = FrozenHostJobPolicy::new(
        0,
        WorkerJobSettingsV1::default(),
        WorkerOpenReadPolicyV1::default(),
    )
    .unwrap();
    let prepared = worker
        .connection
        .prepare_job_with_policy(
            HostJobRequest {
                operation_key: "lifecycle.generate".into(),
                owner: owner(OwnerKind::Generation, "window-native", generation_id),
                session_id: None,
                private_request: serde_json::to_vec(&serde_json::json!({
                    "scaleFactor": "0.001",
                    "tables": ["region"],
                    "formats": [
                        "parquet", "orc", "avro", "csv", "paimon", "iceberg", "delta", "hudi"
                    ]
                }))
                .unwrap(),
                source_reference: None,
                connection_revision: None,
                source_authority: None,
                output_authority: Some(authority.clone()),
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
    assert_eq!(
        JobState::try_from(terminal.state).unwrap(),
        JobState::Succeeded,
        "{:?}",
        terminal.failure
    );
    assert_eq!(
        GenerationOutputDisposition::try_from(terminal.generation_output_disposition).unwrap(),
        GenerationOutputDisposition::Published
    );
    let reference = terminal.result.unwrap();
    let result = worker.connection.fetch_result(reference.clone()).unwrap();
    let generation = result.generation_result.unwrap();
    assert_eq!(generation.generation_id, generation_id);
    assert_eq!(generation.directory_name, directory_name);
    assert_eq!(generation.outputs.len(), 8);
    let published = canonical_parent.join(directory_name);
    assert!(published.join("parquet/region.parquet").is_file());
    assert!(published.join("orc/region.orc").is_file());
    assert!(published.join("avro/region.avro").is_file());
    assert!(published.join("csv/region.csv").is_file());
    assert!(published.join("paimon/region/data.fake").is_file());
    assert!(
        published
            .join("iceberg/region/metadata/v1.metadata.json")
            .is_file()
    );
    assert!(published.join("delta/region/data.fake").is_file());
    assert!(published.join("hudi/region/data.fake").is_file());
    assert!(canonical_parent.read_dir().unwrap().all(|entry| {
        !entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".prisena-generating-")
    }));
    assert_eq!(
        worker.connection.acknowledge_result(reference).unwrap(),
        AckDisposition::Claimed
    );

    let collision = worker
        .connection
        .prepare_job_with_policy(
            HostJobRequest {
                operation_key: "lifecycle.generate".into(),
                owner: owner(
                    OwnerKind::Generation,
                    "window-native",
                    "generation-native-2",
                ),
                session_id: None,
                private_request: serde_json::to_vec(&serde_json::json!({
                    "scaleFactor": "0.001",
                    "tables": ["region"],
                    "formats": ["parquet"]
                }))
                .unwrap(),
                source_reference: None,
                connection_revision: None,
                source_authority: None,
                output_authority: Some(DelegatedOutputAuthority {
                    authority_id: Some("output-authority-native-2".into()),
                    generation_id: Some("generation-native-2".into()),
                    ..authority
                }),
            },
            policy,
        )
        .unwrap();
    assert_eq!(
        worker.connection.submit_prepared(&collision).unwrap_err(),
        WorkerConnectionError::InvalidRequest
    );
    assert!(published.join("parquet/region.parquet").is_file());
    worker.stop();
}

#[test]
fn lifecycle_generation_cancel_reaps_helper_and_cleans_private_staging() {
    let _serial = native_process_test_lock();
    let mut worker = start_connected_worker();
    let parent = tempfile::tempdir().unwrap();
    let canonical_parent = parent.path().canonicalize().unwrap();
    let metadata = canonical_parent.metadata().unwrap();
    let generation_id = "generation-native-cancel";
    let directory_name = "tpch-native-canceled";
    let authority = DelegatedOutputAuthority {
        authority_id: Some("output-authority-native-cancel".into()),
        owner_window_id: Some("window-native".into()),
        generation_id: Some(generation_id.into()),
        worker_group_id: Some("prisena.default-worker.v1".into()),
        process_epoch: Some("epoch-1".into()),
        function_id: Some("parquet.generate".into()),
        operation_key: Some("lifecycle.generate".into()),
        canonical_parent: canonical_parent.as_os_str().as_bytes().to_vec(),
        parent_device: metadata.dev(),
        parent_inode: metadata.ino(),
        child_name: Some(directory_name.into()),
    };
    let policy = FrozenHostJobPolicy::new(
        0,
        WorkerJobSettingsV1::default(),
        WorkerOpenReadPolicyV1::default(),
    )
    .unwrap();
    let prepared = worker
        .connection
        .prepare_job_with_policy(
            HostJobRequest {
                operation_key: "lifecycle.generate".into(),
                owner: owner(OwnerKind::Generation, "window-native", generation_id),
                session_id: None,
                private_request: serde_json::to_vec(&serde_json::json!({
                    "scaleFactor": "0.001",
                    "tables": ["orders"],
                    "formats": ["orc"]
                }))
                .unwrap(),
                source_reference: None,
                connection_revision: None,
                source_authority: None,
                output_authority: Some(authority),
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
    let helper_deadline = std::time::Instant::now() + Duration::from_secs(5);
    while std::time::Instant::now() < helper_deadline && !has_lifecycle_helper(&canonical_parent) {
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(
        has_lifecycle_helper(&canonical_parent),
        "the direct helper must be active before cancellation"
    );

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
    assert_eq!(
        GenerationOutputDisposition::try_from(terminal.generation_output_disposition).unwrap(),
        GenerationOutputDisposition::NotPublished
    );
    assert!(terminal.result.is_none());
    assert!(!canonical_parent.join(directory_name).exists());
    assert_eq!(canonical_parent.read_dir().unwrap().count(), 0);
    worker.stop();
}

fn has_lifecycle_helper(parent: &std::path::Path) -> bool {
    parent.read_dir().ok().is_some_and(|entries| {
        entries.filter_map(Result::ok).any(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with(".prisena-generating-")
                && entry.path().read_dir().ok().is_some_and(|children| {
                    children
                        .filter_map(Result::ok)
                        .any(|child| child.file_name().to_string_lossy().starts_with(".helper-"))
                })
        })
    })
}

struct ConnectedWorker {
    child: std::process::Child,
    startup: UnixStream,
    request: WorkerStartupRequestV1,
    connection: WorkerConnection,
}

fn native_process_test_lock() -> MutexGuard<'static, ()> {
    NATIVE_PROCESS_TEST_LOCK
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
}

impl ConnectedWorker {
    fn stop(&mut self) {
        self.connection.shutdown().unwrap();
        let shutdown = WorkerStartupShutdownV1 {
            launch_nonce: self.request.launch_nonce.clone(),
            process_epoch: self.request.process_epoch.clone(),
            shutdown_nonce: "d".repeat(64),
        };
        write_frame(&mut self.startup, &shutdown);
        let stopped: WorkerStartupStoppedV1 = read_frame(&mut self.startup);
        assert!(stopped.clean);
        assert!(self.child.wait().unwrap().success());
    }
}

fn start_connected_worker() -> ConnectedWorker {
    let (mut startup, child_startup) = UnixStream::pair().unwrap();
    let (operation_control, child_operation_control) = UnixStream::pair().unwrap();
    let (operation_data, child_operation_data) = UnixStream::pair().unwrap();
    startup
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    startup
        .set_write_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let inherited = [
        (child_startup.as_raw_fd(), STARTUP_FD),
        (child_operation_control.as_raw_fd(), OPERATION_CONTROL_FD),
        (child_operation_data.as_raw_fd(), OPERATION_DATA_FD),
    ];
    let mut command = Command::new(env!("CARGO_BIN_EXE_prisena-default-worker"));
    command
        .args([
            "--startup-fd",
            &STARTUP_FD.to_string(),
            "--operation-control-fd",
            &OPERATION_CONTROL_FD.to_string(),
            "--operation-data-fd",
            &OPERATION_DATA_FD.to_string(),
            "--connection-epoch",
            "1",
        ])
        .env_clear()
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    unsafe {
        command.pre_exec(move || {
            for (source, target) in inherited {
                if source == target {
                    let flags = libc::fcntl(source, libc::F_GETFD);
                    if flags < 0
                        || libc::fcntl(source, libc::F_SETFD, flags & !libc::FD_CLOEXEC) < 0
                    {
                        return Err(std::io::Error::last_os_error());
                    }
                } else if libc::dup2(source, target) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
            }
            Ok(())
        });
    }
    let child = command.spawn().unwrap();
    drop(child_startup);
    drop(child_operation_control);
    drop(child_operation_data);
    let request = startup_request();
    write_frame(&mut startup, &request);
    let hello: WorkerStartupHelloV1 = read_frame(&mut startup);
    assert_eq!(hello, hello_for(&request));
    let platform = PlatformIdentity {
        operating_system: std::env::consts::OS.into(),
        architecture: std::env::consts::ARCH.into(),
    };
    let operation_catalog =
        prisena_default_worker::lifecycle_test_operation_catalog_for_tests(&platform).unwrap();
    let connection = WorkerConnection::connect(
        operation_control,
        operation_data,
        WorkerConnectionConfig {
            operation_contract: operation_catalog.operation_contract.clone(),
            operation_catalog,
            artifact: request.artifact.clone(),
            launch_nonce: request.launch_nonce.clone(),
            process_epoch: request.process_epoch.clone(),
            connection_epoch: 1,
            selected_function_ids: BTreeSet::from([
                "parquet.generate".into(),
                "parquet.query".into(),
                "parquet.recognize".into(),
            ]),
            policy: managed_operation_protocol_policy_v1(),
        },
    )
    .unwrap();
    ConnectedWorker {
        child,
        startup,
        request,
        connection,
    }
}

fn submit_open(
    connection: &WorkerConnection,
    open_id: &str,
    private_request: serde_json::Value,
    policy: FrozenHostJobPolicy,
) -> (
    prisena_format_plugin_contract::grpc_wire::SubmissionSnapshot,
    Option<prisena_format_plugin_contract::grpc_wire::ResultReference>,
) {
    let prepared = connection
        .prepare_job_with_policy(
            HostJobRequest {
                operation_key: "lifecycle.open".into(),
                owner: owner(OwnerKind::Open, "window-native", open_id),
                session_id: None,
                private_request: serde_json::to_vec(&private_request).unwrap(),
                source_reference: None,
                connection_revision: None,
                source_authority: Some(local_source(&format!("source-{open_id}"))),
                output_authority: None,
            },
            policy,
        )
        .unwrap();
    let job = connection.submit_prepared(&prepared).unwrap().job.unwrap();
    let terminal = connection.wait_for_terminal(&job).unwrap();
    let result = terminal.result.clone();
    (terminal, result)
}

fn owner(kind: OwnerKind, window_id: &str, owner_id: &str) -> OwnerReference {
    OwnerReference {
        kind: kind as i32,
        window_id: Some(window_id.into()),
        owner_id: Some(owner_id.into()),
    }
}

fn local_source(source_reference: &str) -> SourceAuthority {
    let path = std::env::current_exe().unwrap().canonicalize().unwrap();
    SourceAuthority {
        source_reference: Some(source_reference.into()),
        scope: Some(source_authority::Scope::Local(LocalSourceAuthority {
            form: LocalSourceForm::StandaloneFile as i32,
            canonical_path: path.as_os_str().as_bytes().to_vec(),
            canonical_metadata_path: Vec::new(),
        })),
    }
}

fn startup_request() -> WorkerStartupRequestV1 {
    let platform = PlatformIdentity {
        operating_system: std::env::consts::OS.into(),
        architecture: std::env::consts::ARCH.into(),
    };
    WorkerStartupRequestV1 {
        startup_contract: managed_startup_contract_identity_v1(&platform),
        function_catalog_sha256: managed_function_catalog_sha256(),
        artifact: ArtifactIdentity {
            manifest_sha256: Sha256Digest("a".repeat(64)),
            content_sha256: Sha256Digest("b".repeat(64)),
        },
        worker_group_id: "prisena.default-worker.v1".into(),
        format_ids: vec!["parquet".into()],
        provided_functions: vec![
            "parquet.generate".into(),
            "parquet.query".into(),
            "parquet.recognize".into(),
        ],
        selected_function_ids: vec![
            "parquet.generate".into(),
            "parquet.query".into(),
            "parquet.recognize".into(),
        ],
        compiled_private_roles: lifecycle_private_roles(),
        build_groups: vec![
            CoarseBuildGroup {
                format_id: "parquet".into(),
                kind: CoarseBuildGroupKind::Inspect,
            },
            CoarseBuildGroup {
                format_id: "parquet".into(),
                kind: CoarseBuildGroupKind::Query,
            },
            CoarseBuildGroup {
                format_id: "parquet".into(),
                kind: CoarseBuildGroupKind::Generate,
            },
        ],
        launch_nonce: "c".repeat(64),
        process_epoch: "epoch-1".into(),
    }
}

fn hello_for(request: &WorkerStartupRequestV1) -> WorkerStartupHelloV1 {
    WorkerStartupHelloV1 {
        startup_contract: request.startup_contract.clone(),
        function_catalog_sha256: request.function_catalog_sha256.clone(),
        artifact: request.artifact.clone(),
        worker_group_id: request.worker_group_id.clone(),
        format_ids: request.format_ids.clone(),
        provided_functions: request.provided_functions.clone(),
        selected_function_ids: request.selected_function_ids.clone(),
        compiled_private_roles: request.compiled_private_roles.clone(),
        build_groups: request.build_groups.clone(),
        launch_nonce: request.launch_nonce.clone(),
        process_epoch: request.process_epoch.clone(),
    }
}

fn write_frame(stream: &mut UnixStream, value: &impl Serialize) {
    let payload = serde_json::to_vec(value).unwrap();
    stream
        .write_all(&(payload.len() as u32).to_be_bytes())
        .unwrap();
    stream.write_all(&payload).unwrap();
    stream.flush().unwrap();
}

fn read_frame<T: DeserializeOwned>(stream: &mut UnixStream) -> T {
    let mut header = [0; 4];
    stream.read_exact(&mut header).unwrap();
    let mut payload = vec![0; u32::from_be_bytes(header) as usize];
    stream.read_exact(&mut payload).unwrap();
    serde_json::from_slice(&payload).unwrap()
}

/// The lifecycle adapter's compiled private roles: its adapter id, the
/// private-catalog digest and every public-catalog role its three Parquet
/// Functions use.
fn lifecycle_private_roles() -> Vec<String> {
    let mut roles = vec![
        "adapter.parquet.lifecycle-test.v1".to_owned(),
        "private-catalog.ec6c98d0f365d008c7a9687d7858921a8de7cb169bbe9da8e2aff6d21d3d92bd"
            .to_owned(),
    ];
    for function in &prisena_format_plugin_contract::managed_function_catalog_v1().functions {
        if matches!(
            function.function_id.as_str(),
            "parquet.generate" | "parquet.query" | "parquet.recognize"
        ) {
            roles.extend(function.uses.iter().cloned());
        }
    }
    roles.sort();
    roles.dedup();
    roles
}
