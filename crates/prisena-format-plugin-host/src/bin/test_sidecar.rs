//! Executable protocol peer used only by the format-plugin host tests.

use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::os::fd::FromRawFd;
use std::os::unix::net::UnixStream;
#[cfg(feature = "lifecycle-test-worker")]
use std::sync::Arc;
#[cfg(feature = "lifecycle-test-worker")]
use std::sync::atomic::{AtomicU64, Ordering};

#[cfg(feature = "lifecycle-test-worker")]
use prisena_format_plugin_contract::{
    AccountingAxisV1, CandidateAuditV1, OperationFailureCodeV1, OperationFailureV1,
    OperationGrantKindV1, OperationOwnerV1, lifecycle_test_operation_catalog_v1,
    managed_operation_protocol_policy_v1, operation_accounting_sha256,
};
use prisena_format_plugin_contract::{
    CoarseBuildGroup, CoarseBuildGroupKind, MAX_ID_BYTES, MAX_STARTUP_FRAME_BYTES,
    PlatformIdentity, STARTUP_HELLO_TIMEOUT_MILLIS, WorkerStartupHelloV1, WorkerStartupRequestV1,
    WorkerStartupShutdownV1, WorkerStartupStoppedV1, managed_function_catalog_sha256,
    managed_startup_contract_identity_v1,
};
#[cfg(feature = "lifecycle-test-worker")]
use prisena_format_worker_runtime::{
    AdapterOutcome, FormatWorkerAdapter, OperationContext, WorkerRuntime, WorkerRuntimeConfig,
};
#[cfg(feature = "lifecycle-test-worker")]
use serde::Deserialize;
use serde::de::DeserializeOwned;

fn main() {
    if run().is_err() {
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
            let operation_catalog = lifecycle_test_operation_catalog_v1(&PlatformIdentity {
                operating_system: std::env::consts::OS.into(),
                architecture: std::env::consts::ARCH.into(),
            });
            WorkerRuntime::new(
                operation_control,
                operation_data,
                WorkerRuntimeConfig {
                    operation_contract: operation_catalog.operation_contract.clone(),
                    operation_catalog,
                    artifact: request.artifact.clone(),
                    launch_nonce: request.launch_nonce.clone(),
                    process_epoch: request.process_epoch.clone(),
                    connection_epoch,
                    policy: managed_operation_protocol_policy_v1(),
                },
                Arc::new(LifecycleAdapter::default()),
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

#[cfg(feature = "lifecycle-test-worker")]
#[derive(Default)]
struct LifecycleAdapter {
    next_candidate: AtomicU64,
}

#[cfg(feature = "lifecycle-test-worker")]
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LifecycleRequest {
    mode: String,
    delay_millis: u64,
    value: String,
}

#[cfg(feature = "lifecycle-test-worker")]
impl FormatWorkerAdapter for LifecycleAdapter {
    fn invoke(
        &self,
        operation_key: &str,
        _owner: &OperationOwnerV1,
        request: &[u8],
        context: &OperationContext,
    ) -> Result<AdapterOutcome, OperationFailureV1> {
        let request: LifecycleRequest = serde_json::from_slice(request).map_err(|_| {
            lifecycle_failure(OperationFailureCodeV1::PrivateSchemaMismatch, "request")
        })?;
        if request.mode == "worker-crash" {
            unsafe { libc::_exit(91) };
        }
        let deadline =
            std::time::Instant::now() + std::time::Duration::from_millis(request.delay_millis);
        while std::time::Instant::now() < deadline {
            context.check_cancelled()?;
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        match operation_key {
            "lifecycle.open" => {
                let grant = context.grant_id(OperationGrantKindV1::LocalFileRead)?;
                let bytes = context.read_local_file(grant, 0, 64)?;
                let retained = bytes.len().max(1) as u64;
                let reservation = context.reserve(AccountingAxisV1::RetainedBytes, retained)?;
                context.settle(&reservation, retained)?;
                let accounting = context.accounting_snapshot()?;
                let sequence = self.next_candidate.fetch_add(1, Ordering::Relaxed) + 1;
                Ok(AdapterOutcome::PreparedCandidate {
                    response: request.value.into_bytes(),
                    audit: CandidateAuditV1 {
                        candidate_id: format!("lifecycle-candidate-{sequence}"),
                        current_arena_bytes: retained.to_string(),
                        whole_subject_bytes: retained.to_string(),
                        accounting_sha256: operation_accounting_sha256(&accounting),
                    },
                    subject: Arc::new(bytes),
                })
            }
            "lifecycle.project" => {
                let subject = context.subject::<Vec<u8>>().ok_or_else(|| {
                    lifecycle_failure(OperationFailureCodeV1::OwnerMismatch, "subject")
                })?;
                Ok(AdapterOutcome::Result(subject.clone()))
            }
            "lifecycle.logical-preview" | "lifecycle.query" => {
                let subject = context.subject::<Vec<u8>>().ok_or_else(|| {
                    lifecycle_failure(OperationFailureCodeV1::OwnerMismatch, "subject")
                })?;
                let grant = context.grant_id(OperationGrantKindV1::LocalFileRead)?;
                let mut response = subject.clone();
                response.extend(context.read_local_file(grant, 0, 1)?);
                response.extend(request.value.as_bytes());
                Ok(AdapterOutcome::Result(response))
            }
            "lifecycle.generate" => {
                let output = context.grant_id(OperationGrantKindV1::OutputTransaction)?;
                let helper = context.grant_id(OperationGrantKindV1::Helper)?;
                let helper_response =
                    context.invoke_helper(helper, "lifecycle.helper", request.value.as_bytes())?;
                context.check_cancelled()?;
                context.write_output(output, "part-00000.bin", &helper_response)?;
                Ok(AdapterOutcome::Result(helper_response))
            }
            _ => Err(lifecycle_failure(
                OperationFailureCodeV1::UnknownOperation,
                "operation",
            )),
        }
    }
}

#[cfg(feature = "lifecycle-test-worker")]
fn lifecycle_failure(code: OperationFailureCodeV1, subject: &str) -> OperationFailureV1 {
    OperationFailureV1 {
        code,
        subject: subject.into(),
    }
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
    let (format_id, function_id, private_role, worker_group_id) =
        if mode.contains("paimon-slow-good") {
            (
                "paimon",
                "paimon.recognize",
                "paimon.recognizer",
                "zz.paimon.worker",
            )
        } else {
            (
                "parquet",
                "parquet.recognize",
                "parquet.recognizer",
                "test.parquet.worker",
            )
        };
    let expected_build_groups = vec![CoarseBuildGroup {
        format_id: format_id.into(),
        kind: CoarseBuildGroupKind::Inspect,
    }];
    let exact = request.startup_contract == managed_startup_contract_identity_v1(&platform)
        && request.function_catalog_sha256 == managed_function_catalog_sha256()
        && request.worker_group_id == worker_group_id
        && request.format_ids == [format_id]
        && request.provided_functions == [function_id]
        && request.selected_function_ids == [function_id]
        && request.compiled_private_roles == [private_role]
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
