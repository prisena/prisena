#[cfg(feature = "worker-memory-ceiling")]
use prisena_worker_diagnostics::worker_memory::WorkerMemoryRecord;
use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::FileTypeExt;
use std::os::unix::fs::MetadataExt;
use std::os::unix::net::{UnixDatagram, UnixStream};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use prisena_format_plugin_contract::{
    BUILD_ID, MAX_ID_BYTES, MAX_SOURCE_PATH_BYTES, MAX_STARTUP_FRAME_BYTES, OperationCatalogV1,
    PlatformIdentity, Sha256Digest, WORKER_PROTOCOL_VERSION, WorkerStartupHelloV2,
    WorkerStartupRequestV2, WorkerStartupShutdownV1, WorkerStartupStoppedV1,
    grpc::{valid_sha256_hex, valid_wire_id},
    managed_operation_contract_identity_v1, managed_operation_protocol_policy_v1,
    validate_operation_catalog_v1,
};
use serde::{Serialize, de::DeserializeOwned};

use crate::sandbox::{Confinement, confine_process};
use crate::{FormatWorkerAdapter, GrpcWorkerRuntime, GrpcWorkerRuntimeConfig, JobRuntimePolicy};
use prisena_format_plugin_contract::OperationAuthorityKindV1;

const MIN_INHERITED_FD: i32 = 3;
const WORKER_LOG_FD: i32 = 204;
const WORKER_MEMORY_FD: i32 = 205;

/// The one plugin a Worker process serves, selected by `--plugin <id>` among
/// the plugins compiled into the binary (ADR-0155).
#[derive(Clone)]
pub struct NativeWorkerProcessConfig {
    pub platform: PlatformIdentity,
    pub plugin_id: String,
    /// The plugin's provider (Worker group) routing identity.
    pub worker_group_id: String,
    pub operation_catalog: OperationCatalogV1,
    pub private_payload_schema_sha256: Sha256Digest,
    pub job_policy: JobRuntimePolicy,
}

/// A bounded, path-free process-bootstrap failure safe for a closed stderr.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NativeWorkerProcessError {
    code: &'static str,
    subject: &'static str,
}

impl NativeWorkerProcessError {
    pub fn code(&self) -> &'static str {
        self.code
    }

    pub fn subject(&self) -> &'static str {
        self.subject
    }

    fn new(code: &'static str, subject: &'static str) -> Self {
        Self { code, subject }
    }
}

impl std::fmt::Display for NativeWorkerProcessError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}:{}", self.code, self.subject)
    }
}

impl std::error::Error for NativeWorkerProcessError {}

/// Serve one already-validated first-party plugin over the three inherited
/// Unix streams supplied by the host supervisor, and the inherited datagram
/// socket its local grants' descriptors arrive on (ADR-0165).
/// `descriptor_arguments` are the process arguments after `--plugin <id>`.
pub fn run_native_worker_process(
    config: NativeWorkerProcessConfig,
    adapter: Arc<dyn FormatWorkerAdapter>,
    descriptor_arguments: Vec<OsString>,
) -> Result<(), NativeWorkerProcessError> {
    validate_config(&config)?;
    validate_process_envelope()?;
    let descriptors = parse_descriptors(descriptor_arguments)?;
    let log = descriptors.worker_log.and_then(prepare_log_writer);
    let diagnostics = descriptors.diagnostics.and_then(|fd| {
        let socket = unsafe { UnixDatagram::from_raw_fd(fd) };
        (set_close_on_exec(fd).is_ok()
            && validate_unix_socket(fd, libc::SOCK_DGRAM).is_ok()
            && prisena_worker_diagnostics::configure(&socket).is_ok())
        .then_some(socket)
    });
    let mut startup = unsafe { UnixStream::from_raw_fd(descriptors.startup) };
    let operation_control = unsafe { UnixStream::from_raw_fd(descriptors.operation_control) };
    let operation_data = unsafe { UnixStream::from_raw_fd(descriptors.operation_data) };
    let descriptor_lane = unsafe { UnixDatagram::from_raw_fd(descriptors.descriptor_lane) };
    let scratch_descriptor = unsafe { File::from_raw_fd(descriptors.scratch) };
    for stream in [&startup, &operation_control, &operation_data] {
        set_close_on_exec(stream.as_raw_fd())?;
        validate_unix_socket(stream.as_raw_fd(), libc::SOCK_STREAM)?;
    }
    set_close_on_exec(descriptor_lane.as_raw_fd())?;
    validate_unix_socket(descriptor_lane.as_raw_fd(), libc::SOCK_DGRAM)?;
    set_close_on_exec(scratch_descriptor.as_raw_fd())?;
    let mut inherited = vec![
        descriptors.startup,
        descriptors.operation_control,
        descriptors.operation_data,
        descriptors.descriptor_lane,
        descriptors.scratch,
    ];
    if let Some(socket) = &diagnostics {
        inherited.push(socket.as_raw_fd());
    }
    if let Some(pipe) = &log {
        inherited.push(pipe.as_raw_fd());
    }
    inherited.extend(descriptors.worker_memory);
    reject_unexpected_inherited_fds(&inherited)?;
    let memory_file = descriptors
        .worker_memory
        .map(|fd| {
            set_close_on_exec(fd)?;
            Ok::<_, NativeWorkerProcessError>(unsafe { File::from_raw_fd(fd) })
        })
        .transpose()?;
    // From here the process reaches nothing but its descriptors, its own
    // scratch directory and the system's base services (ADR-0167).
    let scratch = validate_scratch_directory(&descriptors.scratch_path, &scratch_descriptor)
        .map_err(|_| NativeWorkerProcessError::new("confinementUnavailable", "scratch"))?;
    let sandbox_start = (diagnostics.is_some() && descriptors.diagnostic_generation != 0)
        .then(prisena_worker_diagnostics::monotonic_ns);
    confine_process(Confinement {
        scratch: Some(scratch.clone()),
    })
    .map_err(|_| NativeWorkerProcessError::new("confinementUnavailable", "sandbox"))?;
    if let Some(log) = log {
        crate::failure_reporter::install(log);
    }
    let sandbox_end = sandbox_start.map(|_| prisena_worker_diagnostics::monotonic_ns());
    // Starting the private thread after confinement proves all replies are
    // from the confined Worker. Optional failure is diagnostic-only.
    let diagnostics = diagnostics.and_then(|socket| {
        prisena_worker_diagnostics::Endpoint::worker(socket, descriptors.diagnostic_generation).ok()
    });

    if let (Some(endpoint), Some(start), Some(end)) = (&diagnostics, sandbox_start, sandbox_end) {
        endpoint.sampler().bootstrap_span(
            prisena_format_plugin_contract::worker_diagnostics::Stage::Sandbox,
            start,
            end,
        );
    }
    let hello_scope = diagnostics.as_ref().and_then(|d| {
        d.sampler().scope(
            0,
            prisena_format_plugin_contract::worker_diagnostics::Stage::Hello,
        )
    });
    let request: WorkerStartupRequestV2 = read_json_frame(&mut startup)?;
    if !valid_sha256_hex(&request.launch_nonce)
        || !valid_wire_id(&request.process_epoch, MAX_ID_BYTES)
    {
        return Err(NativeWorkerProcessError::new("startupProtocol", "request"));
    }
    let hello = hello_for_request(&request, &config);
    if validate_startup_request(&request, &config).is_err() {
        // Report this binary's own build identity so the Host can refuse it
        // with both identities named, then exit without serving.
        write_json_frame(&mut startup, &hello)?;
        return Err(NativeWorkerProcessError::new("startupMismatch", "request"));
    }
    install_worker_memory(&request, memory_file)?;
    let runtime = GrpcWorkerRuntime::with_adapter(
        operation_control,
        operation_data,
        GrpcWorkerRuntimeConfig {
            operation_contract: config.operation_catalog.operation_contract.clone(),
            operation_catalog: config.operation_catalog,
            worker_group_id: config.worker_group_id,
            launch_nonce: request.launch_nonce.clone(),
            process_epoch: request.process_epoch.clone(),
            connection_epoch: descriptors.connection_epoch,
        },
        config.job_policy,
        adapter,
    )
    .map_err(|_| NativeWorkerProcessError::new("operationRuntime", "configuration"))?
    .with_descriptor_lane(descriptor_lane)
    .with_diagnostics(diagnostics.clone());

    write_json_frame(&mut startup, &hello)?;
    if let Some(scope) = hello_scope {
        scope.finish(false);
    }
    let _diagnostics = diagnostics;
    let operation_thread = std::thread::Builder::new()
        .name("prisena-format-worker-runtime".into())
        .spawn(move || runtime.run())
        .map_err(|_| NativeWorkerProcessError::new("operationRuntime", "thread"))?;
    let shutdown: WorkerStartupShutdownV1 = read_json_frame(&mut startup)?;
    if shutdown.launch_nonce != request.launch_nonce
        || shutdown.process_epoch != request.process_epoch
        || !valid_sha256_hex(&shutdown.shutdown_nonce)
    {
        return Err(NativeWorkerProcessError::new("shutdownMismatch", "startup"));
    }
    let clean = operation_thread.join().is_ok_and(|outcome| outcome.is_ok());
    write_json_frame(
        &mut startup,
        &WorkerStartupStoppedV1 {
            launch_nonce: shutdown.launch_nonce,
            process_epoch: shutdown.process_epoch,
            shutdown_nonce: shutdown.shutdown_nonce,
            clean,
        },
    )?;
    if clean {
        Ok(())
    } else {
        Err(NativeWorkerProcessError::new(
            "operationRuntime",
            "shutdown",
        ))
    }
}

fn validate_config(config: &NativeWorkerProcessConfig) -> Result<(), NativeWorkerProcessError> {
    if !valid_wire_id(&config.plugin_id, MAX_ID_BYTES)
        || !valid_wire_id(&config.worker_group_id, MAX_ID_BYTES)
        || !valid_sha256_hex(&config.private_payload_schema_sha256.0)
        || config.operation_catalog.operation_contract
            != managed_operation_contract_identity_v1(&config.platform)
        || validate_operation_catalog_v1(
            &config.operation_catalog,
            &config.operation_catalog.operation_contract,
            &managed_operation_protocol_policy_v1(),
        )
        .is_err()
        || config.operation_catalog.operations.iter().any(|operation| {
            operation.required_authority.iter().any(|authority| {
                matches!(
                    authority,
                    OperationAuthorityKindV1::RemoteRead
                        | OperationAuthorityKindV1::CapturedCopyRead
                )
            })
        })
        || config.job_policy.validate().is_err()
    {
        Err(NativeWorkerProcessError::new(
            "invalidWorkerConfiguration",
            "compiled-catalog",
        ))
    } else {
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Descriptors {
    startup: i32,
    operation_control: i32,
    operation_data: i32,
    descriptor_lane: i32,
    scratch: i32,
    scratch_path: PathBuf,
    connection_epoch: u64,
    diagnostics: Option<i32>,
    diagnostic_generation: u64,
    worker_log: Option<i32>,
    worker_memory: Option<i32>,
}

fn parse_descriptors(
    arguments: Vec<std::ffi::OsString>,
) -> Result<Descriptors, NativeWorkerProcessError> {
    let descriptor_limit = descriptor_limit()?;
    let text = arguments
        .iter()
        .enumerate()
        // Scratch paths retain filesystem bytes; protocol flags and decimal
        // descriptors remain strict UTF-8 as before.
        .map(|(index, value)| {
            if index == 13 {
                Some("")
            } else {
                value.to_str()
            }
        })
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| NativeWorkerProcessError::new("invalidArguments", "encoding"))?;
    if text.len() < 14
        || text[0] != "--startup-fd"
        || text[2] != "--operation-control-fd"
        || text[4] != "--operation-data-fd"
        || text[6] != "--descriptor-fd"
        || text[8] != "--connection-epoch"
        || text[10] != "--scratch-fd"
        || text[11] != "203"
        || text[12] != "--scratch-path"
    {
        return Err(NativeWorkerProcessError::new("invalidArguments", "shape"));
    }
    let descriptor = |value: &str| {
        value
            .parse::<i32>()
            .ok()
            .filter(|value| (MIN_INHERITED_FD..descriptor_limit).contains(value))
            .ok_or_else(|| NativeWorkerProcessError::new("invalidArguments", "descriptor"))
    };
    let (diagnostics, diagnostic_generation, tail) = match &text[14..] {
        [
            "--diagnostic-fd",
            "202",
            "--diagnostic-generation",
            generation,
            tail @ ..,
        ] => (
            Some(descriptor(text[15])?),
            generation.parse().map_err(|_| {
                NativeWorkerProcessError::new("invalidArguments", "diagnostic-generation")
            })?,
            tail,
        ),
        tail => (None, 0, tail),
    };
    let (tail, worker_memory) = match tail {
        [tail @ .., "--worker-memory-fd", fd] if descriptor(fd)? == WORKER_MEMORY_FD => {
            (tail, Some(WORKER_MEMORY_FD))
        }
        tail => (tail, None),
    };
    let worker_log = match tail {
        [] => None,
        ["--worker-log-fd", fd] if descriptor(fd)? == WORKER_LOG_FD => Some(WORKER_LOG_FD),
        _ => {
            return Err(NativeWorkerProcessError::new(
                "invalidArguments",
                "optional-lanes",
            ));
        }
    };
    let parsed = Descriptors {
        startup: descriptor(text[1])?,
        operation_control: descriptor(text[3])?,
        operation_data: descriptor(text[5])?,
        descriptor_lane: descriptor(text[7])?,
        scratch: descriptor(text[11])?,
        scratch_path: PathBuf::from(&arguments[13]),
        diagnostics,
        diagnostic_generation,
        worker_log,
        worker_memory,
        connection_epoch: text[9]
            .parse::<u64>()
            .ok()
            .filter(|value| *value > 0)
            .ok_or_else(|| NativeWorkerProcessError::new("invalidArguments", "connection-epoch"))?,
    };
    let mut unique = vec![
        parsed.startup,
        parsed.operation_control,
        parsed.operation_data,
        parsed.descriptor_lane,
        parsed.scratch,
    ];
    if let Some(fd) = parsed.diagnostics {
        unique.push(fd);
    }
    if let Some(fd) = parsed.worker_log {
        unique.push(fd);
    }
    unique.extend(parsed.worker_memory);
    let expected = unique.len();
    if unique.into_iter().collect::<BTreeSet<_>>().len() != expected {
        return Err(NativeWorkerProcessError::new(
            "invalidArguments",
            "duplicate-descriptor",
        ));
    }
    Ok(parsed)
}

fn install_worker_memory(
    request: &WorkerStartupRequestV2,
    file: Option<File>,
) -> Result<(), NativeWorkerProcessError> {
    let mismatch = || NativeWorkerProcessError::new("startupMismatch", "worker-memory");
    match (request.memory_ceiling, file) {
        (None, None) => {
            #[cfg(feature = "worker-memory-ceiling")]
            if !prisena_worker_diagnostics::worker_memory::allocator::disable() {
                return Err(mismatch());
            }
            Ok(())
        }
        #[cfg(feature = "worker-memory-ceiling")]
        (Some(_), Some(file)) if request.plugin_id == "delta" => {
            // This follows the paired Host's startup admission. Its private
            // launch creates and unlinks the fixed record, and both peers
            // agree to access it only through the atomic mapping.
            let record = unsafe { WorkerMemoryRecord::map(&file) }.map_err(|error| {
                let subject = match error.kind() {
                    io::ErrorKind::InvalidData => "worker-memory-format",
                    io::ErrorKind::PermissionDenied => "worker-memory-permission",
                    _ => "worker-memory-map",
                };
                NativeWorkerProcessError::new("invalidDescriptor", subject)
            })?;
            if prisena_worker_diagnostics::worker_memory::allocator::arm(record) {
                Ok(())
            } else {
                Err(mismatch())
            }
        }
        _ => Err(mismatch()),
    }
}

fn prepare_log_writer(fd: i32) -> Option<File> {
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    if flags < 0 {
        return None;
    }
    // Only the exact distinct optional launch descriptor can reach this call.
    let file = unsafe { File::from_raw_fd(fd) };
    if flags & libc::O_ACCMODE != libc::O_WRONLY
        || flags & libc::O_NONBLOCK == 0
        || set_close_on_exec(fd).is_err()
        || !file.metadata().ok()?.file_type().is_fifo()
    {
        return None;
    }
    #[cfg(target_vendor = "apple")]
    {
        // macOS sys/fcntl.h: suppress SIGPIPE on this descriptor's EPIPE.
        const F_SETNOSIGPIPE: libc::c_int = 73;
        if unsafe { libc::fcntl(fd, F_SETNOSIGPIPE, 1) } < 0 {
            return None;
        }
    }
    Some(file)
}

fn validate_process_envelope() -> Result<(), NativeWorkerProcessError> {
    if std::env::vars_os().next().is_some() {
        return Err(NativeWorkerProcessError::new(
            "invalidEnvironment",
            "nonempty",
        ));
    }
    if std::env::current_dir().ok().as_deref() != Some(std::path::Path::new("/")) {
        return Err(NativeWorkerProcessError::new(
            "invalidEnvironment",
            "working-directory",
        ));
    }
    Ok(())
}

/// The Host and this Worker must come from the same contract build, speak the
/// same protocol and agree on the plugin this process was started for.
fn validate_startup_request(
    request: &WorkerStartupRequestV2,
    config: &NativeWorkerProcessConfig,
) -> Result<(), NativeWorkerProcessError> {
    if request.build_id == BUILD_ID
        && request.protocol_version == WORKER_PROTOCOL_VERSION
        && request.plugin_id == config.plugin_id
        && valid_sha256_hex(&request.launch_nonce)
        && valid_wire_id(&request.process_epoch, MAX_ID_BYTES)
    {
        Ok(())
    } else {
        Err(NativeWorkerProcessError::new("startupMismatch", "request"))
    }
}

fn hello_for_request(
    request: &WorkerStartupRequestV2,
    config: &NativeWorkerProcessConfig,
) -> WorkerStartupHelloV2 {
    // Keep mismatch Hellos readable by an earlier Host so it can report
    // both build identities.
    let paired =
        request.build_id == BUILD_ID && request.protocol_version == WORKER_PROTOCOL_VERSION;
    let private_payload_schema_sha256 =
        paired.then(|| config.private_payload_schema_sha256.clone());
    WorkerStartupHelloV2 {
        build_id: BUILD_ID.into(),
        protocol_version: WORKER_PROTOCOL_VERSION.into(),
        plugin_id: config.plugin_id.clone(),
        provider_id: config.worker_group_id.clone(),
        operation_catalog: config.operation_catalog.clone(),
        private_payload_schema_sha256,
        launch_nonce: request.launch_nonce.clone(),
        process_epoch: request.process_epoch.clone(),
        memory_ceiling: if paired { request.memory_ceiling } else { None },
    }
}

fn set_close_on_exec(socket: libc::c_int) -> Result<(), NativeWorkerProcessError> {
    let flags = unsafe { libc::fcntl(socket, libc::F_GETFD) };
    if flags < 0 || unsafe { libc::fcntl(socket, libc::F_SETFD, flags | libc::FD_CLOEXEC) } < 0 {
        Err(NativeWorkerProcessError::new(
            "invalidDescriptor",
            "close-on-exec",
        ))
    } else {
        Ok(())
    }
}

/// `socket` is an `AF_UNIX` socket of `expected_type`.
pub(crate) fn validate_unix_socket(
    socket: libc::c_int,
    expected_type: libc::c_int,
) -> Result<(), NativeWorkerProcessError> {
    let mut socket_type: libc::c_int = 0;
    let mut socket_type_bytes = std::mem::size_of::<libc::c_int>() as libc::socklen_t;
    if unsafe {
        libc::getsockopt(
            socket,
            libc::SOL_SOCKET,
            libc::SO_TYPE,
            (&mut socket_type as *mut libc::c_int).cast(),
            &mut socket_type_bytes,
        )
    } < 0
        || socket_type != expected_type
    {
        return Err(NativeWorkerProcessError::new(
            "invalidDescriptor",
            "socket-type",
        ));
    }
    let mut address = std::mem::MaybeUninit::<libc::sockaddr_storage>::zeroed();
    let mut address_bytes = std::mem::size_of::<libc::sockaddr_storage>() as libc::socklen_t;
    if unsafe { libc::getsockname(socket, address.as_mut_ptr().cast(), &mut address_bytes) } < 0 {
        return Err(NativeWorkerProcessError::new("invalidDescriptor", "socket"));
    }
    let address = unsafe { address.assume_init() };
    if address.ss_family != libc::AF_UNIX as libc::sa_family_t {
        Err(NativeWorkerProcessError::new("invalidDescriptor", "family"))
    } else {
        Ok(())
    }
}

/// A new private directory for this process, by its canonical path, beneath
/// the system's temporary directory: where its Queries spill.
/// The Host created and retains this exact private directory. Resolve it
/// without following any component and bind the profile path to the inherited
/// descriptor before entering confinement. The Host alone removes it after
/// the whole Worker process group has stopped; a crashed Worker runs no Drop.
fn validate_scratch_directory(path: &Path, descriptor: &File) -> io::Result<PathBuf> {
    use std::ffi::CString;

    let invalid = || io::Error::other("invalid Host scratch directory");
    if !path.is_absolute() || path.as_os_str().as_bytes().len() > MAX_SOURCE_PATH_BYTES {
        return Err(invalid());
    }
    let expected = descriptor.metadata()?;
    if !expected.is_dir()
        || expected.mode() & 0o777 != 0o700
        || expected.uid() != unsafe { libc::geteuid() }
    {
        return Err(invalid());
    }
    let mut opened = File::open("/")?;
    for component in path.components() {
        let Component::Normal(name) = component else {
            if matches!(component, Component::RootDir) {
                continue;
            }
            return Err(invalid());
        };
        let name = CString::new(name.as_bytes()).map_err(|_| invalid())?;
        let fd = unsafe {
            libc::openat(
                opened.as_raw_fd(),
                name.as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            )
        };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        opened = unsafe { File::from_raw_fd(fd) };
    }
    let actual = opened.metadata()?;
    if actual.dev() != expected.dev()
        || actual.ino() != expected.ino()
        || actual.mode() & 0o777 != 0o700
        || actual.uid() != expected.uid()
    {
        return Err(invalid());
    }
    Ok(path.to_owned())
}

fn reject_unexpected_inherited_fds(allowed: &[i32]) -> Result<(), NativeWorkerProcessError> {
    for descriptor in MIN_INHERITED_FD..descriptor_limit()? {
        if allowed.contains(&descriptor) {
            continue;
        }
        let result = unsafe { libc::fcntl(descriptor, libc::F_GETFD) };
        if result >= 0 {
            return Err(NativeWorkerProcessError::new(
                "invalidDescriptor",
                "unexpected-inherited",
            ));
        }
        if io::Error::last_os_error().raw_os_error() != Some(libc::EBADF) {
            return Err(NativeWorkerProcessError::new(
                "invalidDescriptor",
                "inspection",
            ));
        }
    }
    Ok(())
}

fn descriptor_limit() -> Result<i32, NativeWorkerProcessError> {
    let limit = unsafe { libc::getdtablesize() };
    if limit <= MIN_INHERITED_FD {
        Err(NativeWorkerProcessError::new(
            "invalidDescriptor",
            "table-limit",
        ))
    } else {
        Ok(limit)
    }
}

fn read_json_frame<T: DeserializeOwned>(
    stream: &mut UnixStream,
) -> Result<T, NativeWorkerProcessError> {
    let mut header = [0u8; 4];
    stream
        .read_exact(&mut header)
        .map_err(|_| NativeWorkerProcessError::new("startupProtocol", "read"))?;
    let length = u32::from_be_bytes(header) as usize;
    if length == 0 || length > MAX_STARTUP_FRAME_BYTES {
        return Err(NativeWorkerProcessError::new(
            "startupProtocol",
            "frame-bound",
        ));
    }
    let mut payload = vec![0; length];
    stream
        .read_exact(&mut payload)
        .map_err(|_| NativeWorkerProcessError::new("startupProtocol", "read"))?;
    serde_json::from_slice(&payload)
        .map_err(|_| NativeWorkerProcessError::new("startupProtocol", "json"))
}

fn write_json_frame(
    stream: &mut UnixStream,
    value: &impl Serialize,
) -> Result<(), NativeWorkerProcessError> {
    let payload = serde_json::to_vec(value)
        .map_err(|_| NativeWorkerProcessError::new("startupProtocol", "json"))?;
    if payload.is_empty() || payload.len() > MAX_STARTUP_FRAME_BYTES {
        return Err(NativeWorkerProcessError::new(
            "startupProtocol",
            "frame-bound",
        ));
    }
    let length = u32::try_from(payload.len())
        .map_err(|_| NativeWorkerProcessError::new("startupProtocol", "frame-bound"))?;
    stream
        .write_all(&length.to_be_bytes())
        .and_then(|_| stream.write_all(&payload))
        .and_then(|_| stream.flush())
        .map_err(|_| NativeWorkerProcessError::new("startupProtocol", "write"))
}

#[cfg(test)]
mod tests {
    use prisena_format_plugin_contract::{
        OPERATION_CATALOG_SCHEMA_V1, OperationAuthorityKindV1, OperationClassV1,
        OperationDeclarationV1, managed_operation_contract_identity_v1,
    };

    use super::*;

    fn platform() -> PlatformIdentity {
        PlatformIdentity {
            operating_system: std::env::consts::OS.into(),
            architecture: std::env::consts::ARCH.into(),
        }
    }

    fn config() -> NativeWorkerProcessConfig {
        let platform = platform();
        let operation_contract = managed_operation_contract_identity_v1(&platform);
        NativeWorkerProcessConfig {
            platform: platform.clone(),
            plugin_id: "parquet".into(),
            worker_group_id: "test.worker.v1".into(),
            private_payload_schema_sha256: Sha256Digest("a".repeat(64)),
            operation_catalog: OperationCatalogV1 {
                schema_version: OPERATION_CATALOG_SCHEMA_V1.into(),
                operation_contract,
                inspection_target_kinds: vec![
                    prisena_format_plugin_contract::InspectionTargetKindV1::from_static(
                        "parquetFile",
                    ),
                ],
                operations: vec![OperationDeclarationV1 {
                    operation_key: "test.open".into(),
                    function_id: "parquet.open".into(),
                    class: OperationClassV1::Open,
                    max_request_bytes: 1024,
                    max_response_bytes: 1024,
                    cancellable: true,
                    requires_execution_permit: false,
                    required_authority: vec![OperationAuthorityKindV1::LocalFileRead],
                    local_file_read_lease: None,
                    opened_target_kind: Some(
                        prisena_format_plugin_contract::InspectionTargetKindV1::from_static(
                            "parquetFile",
                        ),
                    ),
                    query: None,
                }],
            },
            job_policy: JobRuntimePolicy::default(),
        }
    }

    fn startup_request(config: &NativeWorkerProcessConfig) -> WorkerStartupRequestV2 {
        WorkerStartupRequestV2 {
            build_id: BUILD_ID.into(),
            protocol_version: WORKER_PROTOCOL_VERSION.into(),
            plugin_id: config.plugin_id.clone(),
            launch_nonce: "e".repeat(64),
            process_epoch: "epoch-1".into(),
            memory_ceiling: None,
        }
    }

    #[test]
    fn startup_request_requires_this_build_protocol_and_plugin() {
        let config = config();
        validate_config(&config).unwrap();
        let request = startup_request(&config);
        validate_startup_request(&request, &config).unwrap();

        let mutations: [fn(&mut WorkerStartupRequestV2); 4] = [
            |request| request.build_id = "0000000000000000".into(),
            |request| request.protocol_version = "retired".into(),
            |request| request.plugin_id = "parquet-second".into(),
            |request| request.launch_nonce = "short".into(),
        ];
        for mutate in mutations {
            let mut changed = request.clone();
            mutate(&mut changed);
            assert_eq!(
                validate_startup_request(&changed, &config)
                    .unwrap_err()
                    .code(),
                "startupMismatch"
            );
        }
    }

    #[test]
    fn hello_reports_this_binary_even_for_a_mismatched_request() {
        let config = config();
        let mut request = startup_request(&config);
        assert_eq!(
            hello_for_request(&request, &config).private_payload_schema_sha256,
            Some(config.private_payload_schema_sha256.clone())
        );
        request.build_id = "ffffffffffffffff".into();
        let hello = hello_for_request(&request, &config);
        assert_eq!(hello.build_id, BUILD_ID);
        assert_eq!(hello.protocol_version, WORKER_PROTOCOL_VERSION);
        assert_eq!(hello.plugin_id, "parquet");
        assert_eq!(hello.provider_id, "test.worker.v1");
        assert_eq!(hello.operation_catalog, config.operation_catalog);
        assert_eq!(hello.launch_nonce, request.launch_nonce);
        assert!(hello.private_payload_schema_sha256.is_none());
    }

    #[test]
    fn compiled_process_configuration_rejects_invalid_identity_and_catalog() {
        let mut invalid_plugin = config();
        invalid_plugin.plugin_id = "Parquet Plugin".into();
        assert!(validate_config(&invalid_plugin).is_err());

        let mut invalid_catalog = config();
        invalid_catalog.operation_catalog.operations[0].function_id = "open".into();
        assert!(validate_config(&invalid_catalog).is_err());
    }

    #[test]
    fn native_catalog_admits_ranges_and_rejects_the_older_remote_authorities() {
        for (authority, admitted) in [
            (OperationAuthorityKindV1::RemoteRangeRead, true),
            (OperationAuthorityKindV1::RemoteRead, false),
            (OperationAuthorityKindV1::CapturedCopyRead, false),
        ] {
            let mut config = config();
            config.operation_catalog.operations[0]
                .required_authority
                .push(authority);
            assert_eq!(validate_config(&config).is_ok(), admitted, "{authority:?}");
        }
    }

    #[test]
    fn descriptor_arguments_are_exact_and_distinct() {
        let args = [
            "--startup-fd",
            "198",
            "--operation-control-fd",
            "199",
            "--operation-data-fd",
            "200",
            "--descriptor-fd",
            "201",
            "--connection-epoch",
            "7",
            "--scratch-fd",
            "203",
            "--scratch-path",
            "/private/tmp/prisena-worker-test",
        ]
        .into_iter()
        .map(Into::into)
        .collect();
        assert_eq!(
            parse_descriptors(args).unwrap(),
            Descriptors {
                startup: 198,
                operation_control: 199,
                operation_data: 200,
                descriptor_lane: 201,
                scratch: 203,
                scratch_path: PathBuf::from("/private/tmp/prisena-worker-test"),
                connection_epoch: 7,
                diagnostics: None,
                diagnostic_generation: 0,
                worker_log: None,
                worker_memory: None,
            }
        );
    }

    #[test]
    fn log_descriptor_is_optional_and_disjoint_from_performance() {
        let required = [
            "--startup-fd",
            "198",
            "--operation-control-fd",
            "199",
            "--operation-data-fd",
            "200",
            "--descriptor-fd",
            "201",
            "--connection-epoch",
            "1",
            "--scratch-fd",
            "203",
            "--scratch-path",
            "/private/tmp/prisena-worker-test",
        ];
        let parse = |suffix: &[&str]| {
            parse_descriptors(
                required
                    .into_iter()
                    .chain(suffix.iter().copied())
                    .map(Into::into)
                    .collect(),
            )
        };
        let performance = ["--diagnostic-fd", "202", "--diagnostic-generation", "5"];
        let log = ["--worker-log-fd", "204"];
        assert_eq!(parse(&log).unwrap().worker_log, Some(204));
        assert_eq!(parse(&performance).unwrap().worker_log, None);
        let both = parse(&[performance.as_slice(), log.as_slice()].concat()).unwrap();
        assert_eq!(both.diagnostics, Some(202));
        assert_eq!(both.diagnostic_generation, 5);
        assert_eq!(both.worker_log, Some(204));
        let memory = ["--worker-memory-fd", "205"];
        let all =
            parse(&[performance.as_slice(), log.as_slice(), memory.as_slice()].concat()).unwrap();
        assert_eq!(all.diagnostics, Some(202));
        assert_eq!(all.worker_log, Some(204));
        assert_eq!(all.worker_memory, Some(205));
        assert!(parse(&["--worker-memory-fd", "204"]).is_err());
        for invalid in [
            vec!["--worker-log-fd"],
            vec!["--worker-log-fd", "203"],
            vec!["--worker-log-fd", "204", "--worker-log-fd", "204"],
        ] {
            assert!(parse(&invalid).is_err());
        }
    }

    #[cfg(target_vendor = "apple")]
    #[test]
    fn log_writer_does_not_wait_for_capacity_or_raise_sigpipe() {
        use std::os::fd::IntoRawFd;
        let (reader, writer) = io::pipe().unwrap();
        let fd = writer.as_raw_fd();
        let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
        assert!(flags >= 0);
        assert_eq!(
            unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) },
            0
        );
        let mut writer = prepare_log_writer(writer.into_raw_fd()).unwrap();
        let bytes = [0; 512];
        let error = (0..4096)
            .find_map(|_| writer.write(&bytes).err())
            .expect("bounded pipe must fill without a reader");
        assert_eq!(error.kind(), io::ErrorKind::WouldBlock);
        drop(reader);
        assert_eq!(
            writer.write(b"ready\n").unwrap_err().kind(),
            io::ErrorKind::BrokenPipe
        );
    }

    #[test]
    fn descriptor_arguments_reject_aliases_and_partial_lanes() {
        let aliases = [
            "--startup-fd",
            "198",
            "--operation-control-fd",
            "198",
            "--operation-data-fd",
            "200",
            "--descriptor-fd",
            "200",
            "--connection-epoch",
            "7",
            "--scratch-fd",
            "203",
            "--scratch-path",
            "/private/tmp/prisena-worker-test",
        ]
        .into_iter()
        .map(Into::into)
        .collect();
        assert_eq!(
            parse_descriptors(aliases).unwrap_err().subject(),
            "duplicate-descriptor"
        );
        assert!(parse_descriptors(Vec::new()).is_err());
    }

    #[test]
    fn scratch_path_must_be_the_exact_private_inherited_directory() {
        use std::os::unix::fs::{PermissionsExt, symlink};

        let tree = tempfile::tempdir().unwrap();
        let path = tree.path().canonicalize().unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
        let descriptor = File::open(&path).unwrap();
        assert_eq!(
            validate_scratch_directory(&path, &descriptor).unwrap(),
            path
        );
        let other = tempfile::tempdir().unwrap();
        assert!(validate_scratch_directory(other.path(), &descriptor).is_err());
        let alias = other.path().join("alias");
        symlink(&path, &alias).unwrap();
        assert!(validate_scratch_directory(&alias, &descriptor).is_err());
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(validate_scratch_directory(&path, &descriptor).is_err());
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert!(validate_scratch_directory(Path::new("relative"), &descriptor).is_err());
    }
}
