use std::ffi::OsString;

use prisena_format_plugin_contract::PlatformIdentity;
use prisena_format_worker_runtime::{
    JobRuntimePolicy, NativeWorkerProcessConfig, run_native_worker_process,
};

use crate::NativeWorkerError;
use crate::adapter::WorkerAssembly;

/// Serve one assembled plugin over the three streams the Host passed with
/// `descriptor_arguments` (everything after `--plugin <id>`).
pub(crate) fn run(
    assembly: WorkerAssembly,
    platform: &PlatformIdentity,
    plugin_id: &str,
    provider_id: &str,
    descriptor_arguments: Vec<OsString>,
) -> Result<(), NativeWorkerError> {
    let config = NativeWorkerProcessConfig {
        platform: platform.clone(),
        plugin_id: plugin_id.into(),
        worker_group_id: provider_id.into(),
        operation_catalog: assembly.catalog().operation_catalog().clone(),
        job_policy: JobRuntimePolicy::default(),
    };
    // The process is confined before it reads a request (ADR-0167); load
    // what it can no longer reach then.
    prisena_plugin_sdk::prepare_confined_process();
    match run_native_worker_process(config, assembly.runtime_adapter(), descriptor_arguments) {
        Ok(()) => assembly
            .retire_joined()
            .map_err(|_| NativeWorkerError::new("nativeBaseRetirement", "joined")),
        Err(error) => {
            assembly.retain_unresolved_roots();
            Err(NativeWorkerError::new(error.code(), error.subject()))
        }
    }
}
