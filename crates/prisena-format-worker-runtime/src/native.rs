use std::collections::BTreeSet;
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::net::UnixStream;
use std::sync::Arc;

use prisena_format_plugin_contract::{
    CoarseBuildGroup, MAX_BUILD_GROUPS_PER_PROVIDER, MAX_FORMATS_PER_PROVIDER, MAX_FUNCTIONS,
    MAX_ID_BYTES, MAX_PRIVATE_ROLES_PER_PROVIDER, MAX_STARTUP_FRAME_BYTES, OperationCatalogV1,
    PlatformIdentity, Sha256Digest, StartupContractIdentity, WorkerStartupHelloV1,
    WorkerStartupRequestV1, WorkerStartupShutdownV1, WorkerStartupStoppedV1,
    grpc::{valid_sha256_hex, valid_wire_id},
    managed_operation_contract_identity_v1, managed_operation_protocol_policy_v1,
    managed_startup_contract_identity_v1, validate_operation_catalog_v1,
};
use serde::{Serialize, de::DeserializeOwned};

use crate::{FormatWorkerAdapter, GrpcWorkerRuntime, GrpcWorkerRuntimeConfig, JobRuntimePolicy};

const MIN_INHERITED_FD: i32 = 3;

#[derive(Clone)]
pub struct NativeWorkerProcessConfig {
    pub platform: PlatformIdentity,
    pub startup_contract: StartupContractIdentity,
    pub function_catalog_sha256: Sha256Digest,
    pub worker_group_id: String,
    pub format_ids: Vec<String>,
    pub provided_function_ids: Vec<String>,
    pub selected_function_ids: Vec<String>,
    pub compiled_private_roles: Vec<String>,
    pub build_groups: Vec<CoarseBuildGroup>,
    pub operation_catalog: OperationCatalogV1,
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

/// Serve one already-validated first-party Worker over the three inherited
/// Unix streams supplied by the host supervisor.
pub fn run_native_worker_process(
    config: NativeWorkerProcessConfig,
    adapter: Arc<dyn FormatWorkerAdapter>,
) -> Result<(), NativeWorkerProcessError> {
    validate_config(&config)?;
    validate_process_envelope()?;
    let descriptors = parse_descriptors(std::env::args_os().skip(1).collect())?;
    let mut startup = unsafe { UnixStream::from_raw_fd(descriptors.startup) };
    let operation_control = unsafe { UnixStream::from_raw_fd(descriptors.operation_control) };
    let operation_data = unsafe { UnixStream::from_raw_fd(descriptors.operation_data) };
    for stream in [&startup, &operation_control, &operation_data] {
        set_close_on_exec(stream)?;
        validate_unix_stream(stream)?;
    }
    reject_unexpected_inherited_fds(&[
        descriptors.startup,
        descriptors.operation_control,
        descriptors.operation_data,
    ])?;

    let request: WorkerStartupRequestV1 = read_json_frame(&mut startup)?;
    validate_startup_request(&request, &config)?;
    let runtime = GrpcWorkerRuntime::with_adapter(
        operation_control,
        operation_data,
        GrpcWorkerRuntimeConfig {
            operation_contract: config.operation_catalog.operation_contract.clone(),
            operation_catalog: config.operation_catalog,
            artifact: request.artifact.clone(),
            worker_group_id: config.worker_group_id,
            launch_nonce: request.launch_nonce.clone(),
            process_epoch: request.process_epoch.clone(),
            connection_epoch: descriptors.connection_epoch,
            submit_reply_delay: None,
            cancel_reply_delay: None,
            revoke_reply_delay: None,
            revoke_reply_nonce_override: None,
        },
        config.job_policy,
        adapter,
    )
    .map_err(|_| NativeWorkerProcessError::new("operationRuntime", "configuration"))?;

    write_json_frame(&mut startup, &hello_from_request(&request))?;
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
    let formats = config.format_ids.iter().map(String::as_str);
    let functions = config.provided_function_ids.iter().map(String::as_str);
    let selected = config.selected_function_ids.iter().map(String::as_str);
    let roles = config.compiled_private_roles.iter().map(String::as_str);
    if config.startup_contract != managed_startup_contract_identity_v1(&config.platform)
        || !valid_sha256_hex(&config.function_catalog_sha256.0)
        || !valid_wire_id(&config.worker_group_id, MAX_ID_BYTES)
        || config.format_ids.is_empty()
        || config.format_ids.len() > MAX_FORMATS_PER_PROVIDER
        || !sorted_unique_ids(formats)
        || config.provided_function_ids.is_empty()
        || config.provided_function_ids.len() > MAX_FUNCTIONS
        || !sorted_unique_ids(functions)
        || config.selected_function_ids != config.provided_function_ids
        || !sorted_unique_ids(selected)
        || config.compiled_private_roles.is_empty()
        || config.compiled_private_roles.len() > MAX_PRIVATE_ROLES_PER_PROVIDER
        || !sorted_unique_ids(roles)
        || config.build_groups.is_empty()
        || config.build_groups.len() > MAX_BUILD_GROUPS_PER_PROVIDER
        || config
            .build_groups
            .windows(2)
            .any(|pair| pair[0] >= pair[1])
        || config
            .build_groups
            .iter()
            .any(|group| config.format_ids.binary_search(&group.format_id).is_err())
        || config.operation_catalog.operation_contract
            != managed_operation_contract_identity_v1(&config.platform)
        || config.operation_catalog.operations.iter().any(|operation| {
            config
                .provided_function_ids
                .binary_search(&operation.function_id)
                .is_err()
        })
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

fn sorted_unique_ids<'a>(values: impl Iterator<Item = &'a str>) -> bool {
    let values = values.collect::<Vec<_>>();
    !values.is_empty()
        && values
            .iter()
            .all(|value| valid_wire_id(value, MAX_ID_BYTES))
        && values.windows(2).all(|pair| pair[0] < pair[1])
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Descriptors {
    startup: i32,
    operation_control: i32,
    operation_data: i32,
    connection_epoch: u64,
}

fn parse_descriptors(
    arguments: Vec<std::ffi::OsString>,
) -> Result<Descriptors, NativeWorkerProcessError> {
    let descriptor_limit = descriptor_limit()?;
    let text = arguments
        .iter()
        .map(|value| value.to_str())
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| NativeWorkerProcessError::new("invalidArguments", "encoding"))?;
    if text.len() != 8
        || text[0] != "--startup-fd"
        || text[2] != "--operation-control-fd"
        || text[4] != "--operation-data-fd"
        || text[6] != "--connection-epoch"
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
        connection_epoch: text[7]
            .parse::<u64>()
            .ok()
            .filter(|value| *value > 0)
            .ok_or_else(|| NativeWorkerProcessError::new("invalidArguments", "connection-epoch"))?,
    };
    if [
        parsed.startup,
        parsed.operation_control,
        parsed.operation_data,
    ]
    .into_iter()
    .collect::<BTreeSet<_>>()
    .len()
        != 3
    {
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

fn validate_startup_request(
    request: &WorkerStartupRequestV1,
    config: &NativeWorkerProcessConfig,
) -> Result<(), NativeWorkerProcessError> {
    let exact = request.startup_contract == config.startup_contract
        && request.function_catalog_sha256 == config.function_catalog_sha256
        && valid_sha256_hex(&request.artifact.manifest_sha256.0)
        && valid_sha256_hex(&request.artifact.content_sha256.0)
        && request.worker_group_id == config.worker_group_id
        && request.format_ids == config.format_ids
        && request.provided_functions == config.provided_function_ids
        && request.selected_function_ids == config.selected_function_ids
        && request.compiled_private_roles == config.compiled_private_roles
        && request.build_groups == config.build_groups
        && valid_sha256_hex(&request.launch_nonce)
        && valid_wire_id(&request.process_epoch, MAX_ID_BYTES);
    if exact {
        Ok(())
    } else {
        Err(NativeWorkerProcessError::new("startupMismatch", "request"))
    }
}

fn hello_from_request(request: &WorkerStartupRequestV1) -> WorkerStartupHelloV1 {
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

fn set_close_on_exec(stream: &UnixStream) -> Result<(), NativeWorkerProcessError> {
    let flags = unsafe { libc::fcntl(stream.as_raw_fd(), libc::F_GETFD) };
    if flags < 0
        || unsafe { libc::fcntl(stream.as_raw_fd(), libc::F_SETFD, flags | libc::FD_CLOEXEC) } < 0
    {
        Err(NativeWorkerProcessError::new(
            "invalidDescriptor",
            "close-on-exec",
        ))
    } else {
        Ok(())
    }
}

fn validate_unix_stream(stream: &UnixStream) -> Result<(), NativeWorkerProcessError> {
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
        return Err(NativeWorkerProcessError::new("invalidDescriptor", "stream"));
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
        return Err(NativeWorkerProcessError::new("invalidDescriptor", "socket"));
    }
    let address = unsafe { address.assume_init() };
    if address.ss_family != libc::AF_UNIX as libc::sa_family_t {
        Err(NativeWorkerProcessError::new("invalidDescriptor", "family"))
    } else {
        Ok(())
    }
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
        ArtifactIdentity, CoarseBuildGroupKind, OPERATION_CATALOG_SCHEMA_V1,
        OperationAuthorityKindV1, OperationClassV1, OperationDeclarationV1, Sha256Digest,
        managed_function_catalog_sha256, managed_operation_contract_identity_v1,
        managed_startup_contract_identity_v1,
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
            startup_contract: managed_startup_contract_identity_v1(&platform),
            function_catalog_sha256: managed_function_catalog_sha256(),
            worker_group_id: "test.worker.v1".into(),
            format_ids: vec!["parquet".into()],
            provided_function_ids: vec!["parquet.open".into()],
            selected_function_ids: vec!["parquet.open".into()],
            compiled_private_roles: vec!["adapter.parquet.test.v1".into()],
            build_groups: vec![CoarseBuildGroup {
                format_id: "parquet".into(),
                kind: CoarseBuildGroupKind::Inspect,
            }],
            operation_catalog: OperationCatalogV1 {
                schema_version: OPERATION_CATALOG_SCHEMA_V1.into(),
                operation_contract,
                inspection_target_kinds: vec![
                    prisena_format_plugin_contract::InspectionTargetKindV1::ParquetFile,
                ],
                operations: vec![OperationDeclarationV1 {
                    operation_key: "test.open".into(),
                    function_id: "parquet.open".into(),
                    class: OperationClassV1::Open,
                    request_schema_sha256: Sha256Digest("a".repeat(64)),
                    response_schema_sha256: Sha256Digest("b".repeat(64)),
                    max_request_bytes: 1024,
                    max_response_bytes: 1024,
                    cancellable: true,
                    requires_execution_permit: false,
                    required_authority: vec![OperationAuthorityKindV1::LocalFileRead],
                    opened_target_kind: Some(
                        prisena_format_plugin_contract::InspectionTargetKindV1::ParquetFile,
                    ),
                    query: None,
                }],
            },
            job_policy: JobRuntimePolicy::default(),
        }
    }

    fn startup_request(config: &NativeWorkerProcessConfig) -> WorkerStartupRequestV1 {
        WorkerStartupRequestV1 {
            startup_contract: config.startup_contract.clone(),
            function_catalog_sha256: config.function_catalog_sha256.clone(),
            artifact: ArtifactIdentity {
                manifest_sha256: Sha256Digest("c".repeat(64)),
                content_sha256: Sha256Digest("d".repeat(64)),
            },
            worker_group_id: config.worker_group_id.clone(),
            format_ids: config.format_ids.clone(),
            provided_functions: config.provided_function_ids.clone(),
            selected_function_ids: config.selected_function_ids.clone(),
            compiled_private_roles: config.compiled_private_roles.clone(),
            build_groups: config.build_groups.clone(),
            launch_nonce: "e".repeat(64),
            process_epoch: "epoch-1".into(),
        }
    }

    #[test]
    fn compiled_process_configuration_and_request_are_exact() {
        let config = config();
        validate_config(&config).unwrap();
        let request = startup_request(&config);
        validate_startup_request(&request, &config).unwrap();

        let mut missing_function = request;
        missing_function.provided_functions.clear();
        assert_eq!(
            validate_startup_request(&missing_function, &config)
                .unwrap_err()
                .code(),
            "startupMismatch"
        );
    }

    #[test]
    fn compiled_process_configuration_rejects_selection_and_unsorted_ids() {
        let mut selected_subset = config();
        selected_subset.selected_function_ids.clear();
        assert!(validate_config(&selected_subset).is_err());

        let mut duplicate_format = config();
        duplicate_format.format_ids.push("parquet".into());
        assert!(validate_config(&duplicate_format).is_err());

        let mut unknown_operation_function = config();
        unknown_operation_function.operation_catalog.operations[0].function_id =
            "parquet.query".into();
        assert!(validate_config(&unknown_operation_function).is_err());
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
            "--connection-epoch",
            "7",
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
                connection_epoch: 7,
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
            "--connection-epoch",
            "7",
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
}
