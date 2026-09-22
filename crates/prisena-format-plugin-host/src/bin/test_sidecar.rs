//! Executable protocol peer used only by the format-plugin host tests.

use prisena_format_plugin_contract::{
    CoarseBuildGroup, CoarseBuildGroupKind, MAX_ID_BYTES, MAX_STARTUP_FRAME_BYTES,
    PlatformIdentity, STARTUP_HELLO_TIMEOUT_MILLIS, WorkerStartupHelloV1, WorkerStartupRequestV1,
    WorkerStartupShutdownV1, WorkerStartupStoppedV1, managed_function_catalog_sha256,
    managed_startup_contract_identity_v1,
};
#[cfg(feature = "lifecycle-test-worker")]
use prisena_format_plugin_contract::{
    InspectionTargetKindV1, QUERY_RUN_ENVELOPE_SCHEMA_V1, QueryEngineBindingV1,
    QueryEngineVersionV1, QueryEvidenceAvailabilityV1, QueryEvidenceOutcomeV1,
    QueryExecutionLocusV1, QueryProfileIdentityV1, QueryResultCoverageV1, QueryRunEnvelopeV1,
    QueryTargetBindingV1, QueryWorkerBindingV1, Sha256Digest, lifecycle_test_operation_catalog_v1,
    lifecycle_test_peer_operation_catalog_v1,
};
#[cfg(feature = "lifecycle-test-worker")]
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterResult, FormatWorkerAdapter, JobExecutionContext,
    JobRuntimePolicy, RetainedProjectionRequest,
};
#[cfg(feature = "lifecycle-test-worker")]
use prisena_format_worker_runtime::{GrpcWorkerRuntime, GrpcWorkerRuntimeConfig};
use serde::de::DeserializeOwned;
use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::os::fd::FromRawFd;
use std::os::unix::net::UnixStream;

fn main() {
    // macOS may inject this display-encoding hint in the dynamic-loader path
    // even when posix_spawn receives an empty envp. It is not parent authority,
    // and removing it before any thread starts preserves the exact empty Worker
    // environment asserted below without allowing any other ambient variable.
    unsafe { std::env::remove_var("__CF_USER_TEXT_ENCODING") };
    if let Err(error) = run() {
        eprintln!("format-plugin test sidecar: {error}");
        std::process::exit(1);
    }
}

fn run() -> io::Result<()> {
    let mut arguments = std::env::args_os();
    let executable = arguments.next().unwrap_or_default();
    let mode = std::path::Path::new(&executable)
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or_default();
    if arguments.next().as_deref() != Some(std::ffi::OsStr::new("--startup-fd")) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "missing startup fd",
        ));
    }
    let descriptor = arguments
        .next()
        .and_then(|value| value.into_string().ok())
        .and_then(|value| value.parse::<i32>().ok())
        .filter(|value| *value >= 3)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid startup fd"))?;
    let remaining = arguments.collect::<Vec<_>>();
    let operation_descriptors = parse_operation_arguments(&remaining)?;
    let mut control = unsafe { UnixStream::from_raw_fd(descriptor) };
    set_close_on_exec(&control)?;
    validate_control_socket(&control)?;
    #[cfg(feature = "lifecycle-test-worker")]
    let operation_streams =
        if let Some((control_fd, data_fd, connection_epoch)) = operation_descriptors {
            let operation_control = unsafe { UnixStream::from_raw_fd(control_fd) };
            let operation_data = unsafe { UnixStream::from_raw_fd(data_fd) };
            set_close_on_exec(&operation_control)?;
            set_close_on_exec(&operation_data)?;
            validate_control_socket(&operation_control)?;
            validate_control_socket(&operation_data)?;
            Some((operation_control, operation_data, connection_epoch))
        } else {
            None
        };
    #[cfg(not(feature = "lifecycle-test-worker"))]
    let operation_streams: Option<()> = if operation_descriptors.is_some() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "operation runtime was not compiled",
        ));
    } else {
        None
    };
    let mut allowed_descriptors = vec![descriptor];
    if let Some((control_fd, data_fd, _)) = operation_descriptors {
        allowed_descriptors.extend([control_fd, data_fd]);
    }
    reject_unexpected_inherited_fds(&allowed_descriptors)?;
    if mode.contains("early-exit") {
        return Ok(());
    }
    if mode.contains("no-read") {
        std::thread::sleep(std::time::Duration::from_millis(
            STARTUP_HELLO_TIMEOUT_MILLIS + 1_000,
        ));
        return Ok(());
    }
    let request: WorkerStartupRequestV1 = read_json_frame(&mut control)?;
    validate_request(&request, mode)?;
    #[cfg(feature = "lifecycle-test-worker")]
    let operation_runtime = operation_streams
        .map(|(operation_control, operation_data, connection_epoch)| {
            let platform = PlatformIdentity {
                operating_system: std::env::consts::OS.into(),
                architecture: std::env::consts::ARCH.into(),
            };
            let operation_catalog = if mode.contains("peer") {
                lifecycle_test_peer_operation_catalog_v1(&platform)
            } else {
                lifecycle_test_operation_catalog_v1(&platform)
            };
            let mut job_policy = JobRuntimePolicy::default();
            if mode.contains("short-staged-input") {
                job_policy.staged_input_ttl = std::time::Duration::from_millis(25);
            }
            GrpcWorkerRuntime::with_adapter(
                operation_control,
                operation_data,
                GrpcWorkerRuntimeConfig {
                    operation_contract: operation_catalog.operation_contract.clone(),
                    operation_catalog,
                    artifact: request.artifact.clone(),
                    worker_group_id: request.worker_group_id.clone(),
                    launch_nonce: request.launch_nonce.clone(),
                    process_epoch: request.process_epoch.clone(),
                    connection_epoch,
                    submit_reply_delay: mode
                        .contains("slow-submit")
                        .then_some(std::time::Duration::from_millis(200)),
                    cancel_reply_delay: mode
                        .contains("slow-cancel-ack")
                        .then_some(std::time::Duration::from_millis(200)),
                    revoke_reply_delay: mode
                        .contains("slow-revoke-ack")
                        .then_some(std::time::Duration::from_millis(200)),
                    revoke_reply_nonce_override: mode
                        .contains("wrong-revoke-nonce")
                        .then(|| "wrong-revoke-nonce".to_owned()),
                },
                job_policy,
                std::sync::Arc::new(LifecycleAdapter),
            )
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid operation runtime"))
        })
        .transpose()?;
    #[cfg(not(feature = "lifecycle-test-worker"))]
    let _ = operation_streams;
    if mode.contains("rebind-root") {
        replace_resource_root(&executable)?;
    }
    if mode.contains("hello-timeout") {
        std::thread::sleep(std::time::Duration::from_millis(
            STARTUP_HELLO_TIMEOUT_MILLIS + 1_000,
        ));
        return Ok(());
    }
    if mode.contains("oversized-frame") {
        control.write_all(&((MAX_STARTUP_FRAME_BYTES as u32) + 1).to_be_bytes())?;
        control.flush()?;
        return Ok(());
    }
    let mut hello = WorkerStartupHelloV1 {
        startup_contract: request.startup_contract,
        function_catalog_sha256: request.function_catalog_sha256,
        artifact: request.artifact,
        worker_group_id: request.worker_group_id,
        format_ids: request.format_ids,
        provided_functions: request.provided_functions,
        selected_function_ids: request.selected_function_ids,
        compiled_private_roles: request.compiled_private_roles,
        build_groups: request.build_groups,
        launch_nonce: request.launch_nonce,
        process_epoch: request.process_epoch,
    };
    if mode.contains("paimon-slow-good") {
        std::thread::sleep(std::time::Duration::from_millis(600));
    }
    if mode.contains("bad-hello") {
        hello.launch_nonce.push('0');
    }
    if mode.contains("partial-hello") {
        let payload = serde_json::to_vec(&hello)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid hello"))?;
        control.write_all(&(payload.len() as u32).to_be_bytes())?;
        control.write_all(&payload[..1])?;
        control.flush()?;
        std::thread::sleep(std::time::Duration::from_millis(
            STARTUP_HELLO_TIMEOUT_MILLIS + 1_000,
        ));
        return Ok(());
    }
    write_json_frame(&mut control, &hello)?;
    #[cfg(feature = "lifecycle-test-worker")]
    let operation_thread =
        operation_runtime.map(|runtime| std::thread::spawn(move || runtime.run()));
    if mode.contains("exit-after-ready") {
        std::thread::sleep(std::time::Duration::from_millis(100));
        return Ok(());
    }
    if mode.contains("extra-after-hello") {
        control.write_all(b"x")?;
        control.flush()?;
    }
    if mode.contains("descendant-hang") {
        let child = unsafe { libc::fork() };
        if child < 0 {
            return Err(io::Error::last_os_error());
        }
        if child == 0 {
            loop {
                unsafe { libc::pause() };
            }
        }
        let audit_path = format!("{}.child-pid", executable.to_string_lossy());
        std::fs::write(audit_path, child.to_string())?;
    }
    if mode.contains("hello-exit-delayed") {
        std::thread::sleep(std::time::Duration::from_millis(300));
        return Ok(());
    }
    if mode.contains("hello-exit") {
        return Ok(());
    }
    let shutdown: WorkerStartupShutdownV1 = read_json_frame(&mut control)?;
    if shutdown.launch_nonce != hello.launch_nonce
        || shutdown.process_epoch != hello.process_epoch
        || !valid_hex_digest(&shutdown.shutdown_nonce)
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "shutdown does not match the live startup epoch",
        ));
    }
    if mode.contains("shutdown-hang") || mode.contains("descendant-hang") {
        std::thread::sleep(std::time::Duration::from_millis(3_000));
        return Ok(());
    }
    let mut stopped = WorkerStartupStoppedV1 {
        launch_nonce: shutdown.launch_nonce,
        process_epoch: shutdown.process_epoch,
        shutdown_nonce: shutdown.shutdown_nonce,
        clean: true,
    };
    #[cfg(feature = "lifecycle-test-worker")]
    if operation_thread.map(|thread| thread.join().is_ok_and(|outcome| outcome.is_ok()))
        == Some(false)
    {
        stopped.clean = false;
    }
    if mode.contains("bad-stopped") {
        stopped.shutdown_nonce.push('0');
    }
    write_json_frame(&mut control, &stopped)?;
    if mode.contains("nonzero-stop") {
        Err(io::Error::other("requested nonzero test exit"))
    } else {
        Ok(())
    }
}

#[cfg(feature = "lifecycle-test-worker")]
struct LifecycleAdapter;

#[cfg(feature = "lifecycle-test-worker")]
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LifecycleRequest {
    #[serde(default)]
    value: String,
    #[serde(default)]
    delay_millis: u64,
    #[serde(default)]
    padding: String,
    #[serde(default)]
    result_bytes: usize,
    #[serde(default)]
    cancel_drain_millis: u64,
}

#[cfg(feature = "lifecycle-test-worker")]
impl FormatWorkerAdapter for LifecycleAdapter {
    fn execute(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        let request: LifecycleRequest = serde_json::from_slice(&job.private_request)
            .map_err(|_| AdapterFailure::new("privateSchemaMismatch", "request"))?;
        let deadline = std::time::Instant::now()
            .checked_add(std::time::Duration::from_millis(request.delay_millis))
            .ok_or_else(|| AdapterFailure::new("invalidRequest", "delay"))?;
        if job.source.is_some() {
            context.authorize_read_attempt()?;
        }
        context.report_progress("running", 0, Some(1));
        while std::time::Instant::now() < deadline {
            if context.is_cancelled() {
                std::thread::sleep(std::time::Duration::from_millis(
                    request.cancel_drain_millis,
                ));
                return Err(AdapterFailure::canceled());
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        context.check_cancelled()?;
        if job.source.is_some() {
            context.admit_read_completion()?;
        }
        context.report_progress("running", 1, Some(1));
        let published_session_id =
            (job.operation_key == "lifecycle.open").then(|| format!("session-{}", job.job_id));
        let result = serde_json::to_vec(&serde_json::json!({
            "operationKey": job.operation_key,
            "value": request.value,
            "sessionId": published_session_id.as_ref().or(job.session_id.as_ref()),
            "inputBytes": request.padding.len(),
            "payload": "x".repeat(request.result_bytes),
            "policyRevision": job.policy_revision,
            "resultRows": job.result_policy.rows,
            "resultBatchSummaries": job.result_policy.batch_summaries,
            "resultCellCharacters": job.result_policy.cell_characters,
            "resultPayloadBytes": job.result_policy.payload_bytes,
            "sessionRetainedMib": job.read_policy.session_retained_mib,
            "processRetainedMib": job.read_policy.process_retained_mib,
            "processSessions": job.read_policy.process_sessions,
            "openDeadlineSeconds": job.read_policy.open_deadline_seconds,
            "evidenceWindowRows": job.read_policy.evidence_window_rows,
        }))
        .map_err(|_| AdapterFailure::new("privateResult", "serialization"))?;
        let query_run = (job.operation_key == "lifecycle.query").then(|| {
            let catalog = lifecycle_test_operation_catalog_v1(&PlatformIdentity {
                operating_system: std::env::consts::OS.into(),
                architecture: std::env::consts::ARCH.into(),
            });
            let declaration = catalog
                .operations
                .iter()
                .find(|operation| operation.operation_key == "lifecycle.query")
                .and_then(|operation| operation.query.as_ref())
                .expect("lifecycle Query declaration");
            QueryRunEnvelopeV1 {
                schema_version: QUERY_RUN_ENVELOPE_SCHEMA_V1.into(),
                run_id: job.job_id.clone(),
                function_id: job.function_id.clone(),
                worker: QueryWorkerBindingV1 {
                    worker_group_id: job.worker_group_id.clone(),
                    process_epoch: job.process_epoch.clone(),
                    operation_key: job.operation_key.clone(),
                },
                target: QueryTargetBindingV1 {
                    target_kind: job
                        .target_kind
                        .unwrap_or(InspectionTargetKindV1::ParquetFile),
                    private_binding_schema: QueryProfileIdentityV1 {
                        profile_id: "target.lifecycle.v1".into(),
                        sha256: Sha256Digest("f".repeat(64)),
                    },
                    revision: "revision-test".into(),
                },
                engine: QueryEngineBindingV1 {
                    engine_id: "datafusion".into(),
                    version: QueryEngineVersionV1::Available {
                        version: "54.1.0".into(),
                    },
                    execution_locus: QueryExecutionLocusV1::WorkerProcess,
                },
                job_policy_revision: job.policy_revision.clone(),
                job_policy: job.job_policy,
                admission_policy_revision: job.admission_policy_revision.clone(),
                settings: job
                    .query_settings
                    .clone()
                    .expect("host supplies declared Query settings"),
                result_coverage: QueryResultCoverageV1 {
                    total_rows: 0,
                    retained_rows: 0,
                    total_batches: 0,
                    retained_batch_summaries: 0,
                    total_cells: 0,
                    retained_cells: 0,
                    total_plan_artifacts: 0,
                    retained_plan_artifacts: 0,
                    cell_character_limit: job.result_policy.cell_characters,
                    result_payload_bytes: result.len() as u64,
                    result_payload_limit_bytes: job.result_policy.payload_bytes,
                    complete_execution: true,
                },
                evidence: declaration
                    .evidence
                    .iter()
                    .map(|item| QueryEvidenceOutcomeV1 {
                        kind: item.kind,
                        profile: item.profile.clone(),
                        execution_binding: item.execution_binding,
                        availability: QueryEvidenceAvailabilityV1::Available,
                        reason: None,
                    })
                    .collect(),
            }
        });
        Ok(AdapterResult {
            private_result: result,
            published_session_id,
            query_run,
            generation_result: None,
        })
    }

    fn project_retained(
        &self,
        request: RetainedProjectionRequest,
    ) -> Result<AdapterResult, AdapterFailure> {
        let request_value: serde_json::Value = serde_json::from_slice(&request.private_request)
            .map_err(|_| AdapterFailure::new("privateSchemaMismatch", "projection"))?;
        let private_result = serde_json::to_vec(&serde_json::json!({
            "operationKey": request.operation_key,
            "sessionId": request.session_id,
            "request": request_value,
        }))
        .map_err(|_| AdapterFailure::new("privateResult", "serialization"))?;
        Ok(AdapterResult {
            private_result,
            published_session_id: None,
            query_run: None,
            generation_result: None,
        })
    }
}

fn replace_resource_root(executable: &std::ffi::OsStr) -> io::Result<()> {
    let executable = std::path::Path::new(executable);
    let resource_root = executable
        .parent()
        .and_then(std::path::Path::parent)
        .and_then(std::path::Path::parent)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid test worker path"))?;
    let retained = resource_root.with_extension("retained-old");
    std::fs::rename(resource_root, &retained)?;
    std::fs::create_dir(resource_root)
}

fn set_close_on_exec(stream: &UnixStream) -> io::Result<()> {
    let flags = unsafe { libc::fcntl(stream.as_raw_fd(), libc::F_GETFD) };
    if flags < 0
        || unsafe { libc::fcntl(stream.as_raw_fd(), libc::F_SETFD, flags | libc::FD_CLOEXEC) } < 0
    {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

fn parse_operation_arguments(
    arguments: &[std::ffi::OsString],
) -> io::Result<Option<(i32, i32, u64)>> {
    if arguments.is_empty() {
        return Ok(None);
    }
    if arguments.len() != 6
        || arguments[0] != "--operation-control-fd"
        || arguments[2] != "--operation-data-fd"
        || arguments[4] != "--connection-epoch"
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid operation arguments",
        ));
    }
    let integer = |index: usize| {
        arguments[index]
            .to_str()
            .and_then(|value| value.parse::<i32>().ok())
            .filter(|value| *value >= 3)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid operation fd"))
    };
    let control = integer(1)?;
    let data = integer(3)?;
    let epoch = arguments[5]
        .to_str()
        .and_then(|value| value.parse::<u64>().ok())
        .filter(|value| *value > 0)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid connection epoch"))?;
    if control == data {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "operation lanes must be distinct",
        ));
    }
    Ok(Some((control, data, epoch)))
}

fn reject_unexpected_inherited_fds(allowed: &[i32]) -> io::Result<()> {
    for descriptor in 3..512 {
        if allowed.contains(&descriptor) {
            continue;
        }
        let result = unsafe { libc::fcntl(descriptor, libc::F_GETFD) };
        if result >= 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "unexpected inherited descriptor",
            ));
        }
        if io::Error::last_os_error().raw_os_error() != Some(libc::EBADF) {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

fn validate_request(request: &WorkerStartupRequestV1, mode: &str) -> io::Result<()> {
    if std::env::vars_os().next().is_some() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "worker environment was not cleared",
        ));
    }
    if std::env::current_dir()? != std::path::Path::new("/") {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "worker current directory was not reset",
        ));
    }
    let platform = PlatformIdentity {
        operating_system: std::env::consts::OS.into(),
        architecture: std::env::consts::ARCH.into(),
    };
    let (format_id, function_ids, private_roles, worker_group_id) =
        if mode.contains("paimon-slow-good") || mode.contains("peer") {
            (
                "paimon",
                vec!["paimon.generate", "paimon.query", "paimon.recognize"],
                vec![
                    "paimon.child.avro-reader",
                    "paimon.child.orc-reader",
                    "paimon.child.parquet-reader",
                    "paimon.data.parquet-writer",
                    "paimon.provider",
                    "paimon.reader",
                    "paimon.recognizer",
                    "paimon.writer",
                    "shared.query-engine",
                ],
                "zz.paimon.worker",
            )
        } else {
            (
                "parquet",
                vec!["parquet.generate", "parquet.query", "parquet.recognize"],
                vec![
                    "parquet.reader",
                    "parquet.recognizer",
                    "parquet.writer",
                    "shared.query-engine",
                ],
                if mode.contains("parquet-alternate") {
                    "test.parquet.alternate"
                } else {
                    "test.parquet.worker"
                },
            )
        };
    let expected_build_groups = vec![
        CoarseBuildGroup {
            format_id: format_id.into(),
            kind: CoarseBuildGroupKind::Inspect,
        },
        CoarseBuildGroup {
            format_id: format_id.into(),
            kind: CoarseBuildGroupKind::Query,
        },
        CoarseBuildGroup {
            format_id: format_id.into(),
            kind: CoarseBuildGroupKind::Generate,
        },
    ];
    let exact = request.startup_contract == managed_startup_contract_identity_v1(&platform)
        && request.function_catalog_sha256 == managed_function_catalog_sha256()
        && request.worker_group_id == worker_group_id
        && request.format_ids == [format_id]
        && request.provided_functions == function_ids
        && request.selected_function_ids == function_ids
        && request.compiled_private_roles == private_roles
        && request.build_groups == expected_build_groups
        && valid_hex_digest(&request.artifact.manifest_sha256.0)
        && valid_hex_digest(&request.artifact.content_sha256.0)
        && valid_hex_digest(&request.launch_nonce)
        && request.process_epoch.len() <= MAX_ID_BYTES
        && request
            .process_epoch
            .strip_prefix("epoch-")
            .is_some_and(|value| {
                !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit())
            });
    if exact {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "startup request does not match the compiled test cohort",
        ))
    }
}

fn validate_control_socket(stream: &UnixStream) -> io::Result<()> {
    let mut socket_type: libc::c_int = 0;
    let mut socket_type_bytes = std::mem::size_of::<libc::c_int>() as libc::socklen_t;
    if unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_TYPE,
            (&mut socket_type as *mut libc::c_int).cast(),
            &mut socket_type_bytes,
        )
    } < 0
        || socket_type != libc::SOCK_STREAM
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "startup descriptor is not a stream socket",
        ));
    }
    let mut address = std::mem::MaybeUninit::<libc::sockaddr_storage>::zeroed();
    let mut address_bytes = std::mem::size_of::<libc::sockaddr_storage>() as libc::socklen_t;
    if unsafe {
        libc::getsockname(
            stream.as_raw_fd(),
            address.as_mut_ptr().cast(),
            &mut address_bytes,
        )
    } < 0
    {
        return Err(io::Error::last_os_error());
    }
    let address = unsafe { address.assume_init() };
    if address.ss_family != libc::AF_UNIX as libc::sa_family_t {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "startup descriptor is not an AF_UNIX socket",
        ));
    }
    Ok(())
}

fn valid_hex_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn read_json_frame<T: DeserializeOwned>(stream: &mut UnixStream) -> io::Result<T> {
    let mut header = [0u8; 4];
    stream.read_exact(&mut header)?;
    let length = u32::from_be_bytes(header) as usize;
    if length == 0 || length > MAX_STARTUP_FRAME_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid frame length",
        ));
    }
    let mut payload = vec![0; length];
    stream.read_exact(&mut payload)?;
    serde_json::from_slice(&payload)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid startup message"))
}

fn write_json_frame(stream: &mut UnixStream, value: &impl serde::Serialize) -> io::Result<()> {
    let payload = serde_json::to_vec(value)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid startup message"))?;
    if payload.is_empty() || payload.len() > MAX_STARTUP_FRAME_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid frame length",
        ));
    }
    let length = u32::try_from(payload.len())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid frame length"))?;
    stream.write_all(&length.to_be_bytes())?;
    stream.write_all(&payload)?;
    stream.flush()
}
