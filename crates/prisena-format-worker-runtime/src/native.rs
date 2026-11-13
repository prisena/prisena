use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::os::unix::net::{UnixDatagram, UnixStream};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use prisena_format_plugin_contract::{
    BUILD_ID, MAX_ID_BYTES, MAX_SOURCE_PATH_BYTES, MAX_STARTUP_FRAME_BYTES,
    OperationAuthorityKindV1, OperationCatalogV1, PlatformIdentity, WORKER_PROTOCOL_VERSION,
    WorkerStartupHelloV2, WorkerStartupRequestV2, WorkerStartupShutdownV1, WorkerStartupStoppedV1,
    grpc::{valid_sha256_hex, valid_wire_id},
    managed_operation_contract_identity_v1, managed_operation_protocol_policy_v1,
    validate_operation_catalog_v1,
};
use serde::{Serialize, de::DeserializeOwned};

use crate::sandbox::{Confinement, confine_process};
use crate::{FormatWorkerAdapter, GrpcWorkerRuntime, GrpcWorkerRuntimeConfig, JobRuntimePolicy};

const MIN_INHERITED_FD: i32 = 3;

/// The one plugin a Worker process serves, selected by `--plugin <id>` among
/// the plugins compiled into the binary (ADR-0155).
#[derive(Clone)]
pub struct NativeWorkerProcessConfig {
    pub platform: PlatformIdentity,
    pub plugin_id: String,
    /// The plugin's provider (Worker group) routing identity.
    pub worker_group_id: String,
    pub operation_catalog: OperationCatalogV1,
    pub job_policy: JobRuntimePolicy,
    pub native_process_source:
        Option<prisena_format_plugin_contract::NativeWorkerProcessSourceRequirements>,
    pub native_predecode_profile: Option<crate::NativePredecodeProfile>,
    pub native_current_profile: Option<crate::NativeCurrentProfileResolver>,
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

    pub fn factory_retirement_failed() -> Self {
        Self::new("nativeBaseRetirement", "joined")
    }

    pub(crate) fn new(code: &'static str, subject: &'static str) -> Self {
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
    retire_factory_roots: impl FnOnce() -> Result<(), NativeWorkerProcessError>,
) -> Result<(), NativeWorkerProcessError> {
    validate_config(&config)?;
    validate_process_envelope()?;
    let descriptors = parse_descriptors(descriptor_arguments)?;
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
    reject_unexpected_inherited_fds(&inherited)?;
    // From here the process reaches nothing but its descriptors, its own
    // scratch directory, the system's base services and, for a
    // remote-reading plugin, the network (ADR-0167).
    let scratch = validate_scratch_directory(&descriptors.scratch_path, &scratch_descriptor)
        .map_err(|_| NativeWorkerProcessError::new("confinementUnavailable", "scratch"))?;
    let sandbox_start = (diagnostics.is_some() && descriptors.diagnostic_generation != 0)
        .then(prisena_worker_diagnostics::monotonic_ns);
    confine_process(Confinement {
        network: reads_remote_sources(&config.operation_catalog),
        scratch: Some(scratch.clone()),
    })
    .map_err(|_| NativeWorkerProcessError::new("confinementUnavailable", "sandbox"))?;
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
    let process_source = match (
        request.process_source_grant.as_ref(),
        config.native_process_source,
    ) {
        (Some(grant), Some(expected)) => {
            grant
                .validate_for(
                    expected,
                    &request.process_epoch,
                    descriptors.connection_epoch,
                    &request.launch_nonce,
                )
                .map_err(|_| NativeWorkerProcessError::new("processSourceOriginal", "startup"))?;
            Some((grant.clone(), expected))
        }
        (Some(_), None) => {
            return Err(NativeWorkerProcessError::new(
                "processSourceProfile",
                "startup",
            ));
        }
        (None, _) => None,
    };
    let process_selected = process_source.is_some();
    let predecode_profile = config.native_predecode_profile;
    let current_profile = config.native_current_profile;
    let mut runtime = GrpcWorkerRuntime::with_adapter(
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
    .with_diagnostics(diagnostics.clone())
    .with_native_process_source(process_source);

    if process_selected {
        if let Some(profile) = predecode_profile {
            // SAFETY: exact source-selected process and complete profile factory;
            // actual Body/Source8/Job qualification remains an independent gate.
            runtime = unsafe { runtime.with_source_qualified_raw_predecode_profile(profile) };
        }
        if let Some(profile) = current_profile {
            runtime = runtime.with_native_current_profile(profile);
        }
    }

    write_json_frame(&mut startup, &hello)?;
    if let Some(scope) = hello_scope {
        scope.finish(false);
    }
    let _diagnostics = diagnostics;
    let prepared = runtime
        .prepare_process_source()
        .map_err(|_| NativeWorkerProcessError::new("processSourceOriginal", "prepare"))?;
    let operation_thread = crate::native_operation_thread::OperationThread::spawn(prepared)?;
    let shutdown: WorkerStartupShutdownV1 = read_json_frame(&mut startup)?;
    if shutdown.launch_nonce != request.launch_nonce
        || shutdown.process_epoch != request.process_epoch
        || !valid_sha256_hex(&shutdown.shutdown_nonce)
    {
        return Err(NativeWorkerProcessError::new("shutdownMismatch", "startup"));
    }
    let clean = operation_thread
        .join()
        .and_then(|exit| {
            exit.finish_after_factory_retirement(|| {
                retire_factory_roots().map_err(|_| crate::GrpcRuntimeError::TransportFailure)
            })
        })
        .is_ok();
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
        || config.operation_catalog.operation_contract
            != managed_operation_contract_identity_v1(&config.platform)
        || validate_operation_catalog_v1(
            &config.operation_catalog,
            &config.operation_catalog.operation_contract,
            &managed_operation_protocol_policy_v1(),
        )
        .is_err()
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
    if !matches!(text.len(), 14 | 18)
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
    let descriptor = |index: usize| {
        text[index]
            .parse::<i32>()
            .ok()
            .filter(|value| (MIN_INHERITED_FD..descriptor_limit).contains(value))
            .ok_or_else(|| NativeWorkerProcessError::new("invalidArguments", "descriptor"))
    };
    let parsed = Descriptors {
        startup: descriptor(1)?,
        operation_control: descriptor(3)?,
        operation_data: descriptor(5)?,
        descriptor_lane: descriptor(7)?,
        scratch: descriptor(11)?,
        scratch_path: PathBuf::from(&arguments[13]),
        diagnostics: if text.len() == 18 {
            if text[14] != "--diagnostic-fd"
                || text[15] != "202"
                || text[16] != "--diagnostic-generation"
            {
                return Err(NativeWorkerProcessError::new(
                    "invalidArguments",
                    "diagnostic",
                ));
            }
            Some(descriptor(15)?)
        } else {
            None
        },
        diagnostic_generation: if text.len() == 18 {
            text[17].parse::<u64>().map_err(|_| {
                NativeWorkerProcessError::new("invalidArguments", "diagnostic-generation")
            })?
        } else {
            0
        },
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
    let expected = unique.len();
    if unique.into_iter().collect::<BTreeSet<_>>().len() != expected {
        return Err(NativeWorkerProcessError::new(
            "invalidArguments",
            "duplicate-descriptor",
        ));
    }
    Ok(parsed)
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
    WorkerStartupHelloV2 {
        build_id: BUILD_ID.into(),
        protocol_version: WORKER_PROTOCOL_VERSION.into(),
        plugin_id: config.plugin_id.clone(),
        provider_id: config.worker_group_id.clone(),
        operation_catalog: config.operation_catalog.clone(),
        launch_nonce: request.launch_nonce.clone(),
        process_epoch: request.process_epoch.clone(),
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
fn validate_unix_socket(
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

/// Whether any operation of the catalog reads remote sources, so the process
/// needs the network.
fn reads_remote_sources(catalog: &OperationCatalogV1) -> bool {
    catalog.operations.iter().any(|operation| {
        operation
            .required_authority
            .contains(&OperationAuthorityKindV1::RemoteRead)
    })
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
            native_process_source: None,
            native_predecode_profile: None,
            native_current_profile: None,
        }
    }

    fn startup_request(config: &NativeWorkerProcessConfig) -> WorkerStartupRequestV2 {
        WorkerStartupRequestV2 {
            build_id: BUILD_ID.into(),
            protocol_version: WORKER_PROTOCOL_VERSION.into(),
            plugin_id: config.plugin_id.clone(),
            launch_nonce: "e".repeat(64),
            process_epoch: "epoch-1".into(),
            process_source_grant: None,
        }
    }

    /// Only a remote-reading catalog confines its Worker with the network: a
    /// captured copy is already local, so declaring it adds none (ADR-0242).
    #[test]
    fn only_remote_reads_give_the_worker_its_network_profile() {
        let mut config = config();
        assert!(!reads_remote_sources(&config.operation_catalog));
        config.operation_catalog.operations[0].required_authority = vec![
            OperationAuthorityKindV1::LocalFileRead,
            OperationAuthorityKindV1::CapturedCopyRead,
        ];
        assert!(!reads_remote_sources(&config.operation_catalog));
        config.operation_catalog.operations[0]
            .required_authority
            .push(OperationAuthorityKindV1::RemoteRead);
        assert!(reads_remote_sources(&config.operation_catalog));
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
        request.build_id = "ffffffffffffffff".into();
        let hello = hello_for_request(&request, &config);
        assert_eq!(hello.build_id, BUILD_ID);
        assert_eq!(hello.protocol_version, WORKER_PROTOCOL_VERSION);
        assert_eq!(hello.plugin_id, "parquet");
        assert_eq!(hello.provider_id, "test.worker.v1");
        assert_eq!(hello.operation_catalog, config.operation_catalog);
        assert_eq!(hello.launch_nonce, request.launch_nonce);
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
            }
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
