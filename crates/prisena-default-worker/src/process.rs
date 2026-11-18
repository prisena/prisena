use std::ffi::OsString;

use prisena_format_plugin_contract::PlatformIdentity;
use prisena_format_worker_runtime::{
    JobRuntimePolicy, NativeWorkerProcessConfig, run_native_worker_process,
};

use crate::adapter::WorkerAssembly;
use crate::{NativeWorkerError, ServedPlugin};

/// Serve one assembled plugin over the three streams the Host passed with
/// `descriptor_arguments` (everything after `--plugin <id>`).
pub(super) fn run(
    assembly: WorkerAssembly,
    platform: &PlatformIdentity,
    plugin: ServedPlugin,
    descriptor_arguments: Vec<OsString>,
) -> Result<(), NativeWorkerError> {
    let config = NativeWorkerProcessConfig {
        platform: platform.clone(),
        plugin_id: plugin.id().into(),
        worker_group_id: plugin.provider_id(),
        operation_catalog: assembly.catalog().operation_catalog().clone(),
        private_payload_schema_sha256: plugin.private_payload_schema_sha256(),
        job_policy: JobRuntimePolicy::default(),
    };
    // The process is confined before it reads a request (ADR-0167); load
    // what it can no longer reach then.
    run_native_worker_process(config, assembly.runtime_adapter(), descriptor_arguments)
        .map_err(|error| NativeWorkerError::new(error.code(), error.subject()))
}
