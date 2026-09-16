use prisena_format_plugin_contract::{
    PlatformIdentity, managed_function_catalog_sha256, managed_startup_contract_identity_v1,
};
use prisena_format_worker_runtime::{
    JobRuntimePolicy, NativeWorkerProcessConfig, run_native_worker_process,
};

use crate::NativeWorkerError;
use crate::adapter::WorkerAssembly;
use crate::catalog::DEFAULT_WORKER_ID;

pub(crate) fn run(
    assembly: WorkerAssembly,
    platform: &PlatformIdentity,
) -> Result<(), NativeWorkerError> {
    let catalog = assembly.catalog();
    let config = NativeWorkerProcessConfig {
        platform: platform.clone(),
        startup_contract: managed_startup_contract_identity_v1(platform),
        function_catalog_sha256: managed_function_catalog_sha256(),
        worker_group_id: DEFAULT_WORKER_ID.into(),
        format_ids: catalog.format_ids().to_vec(),
        provided_function_ids: catalog.function_ids().to_vec(),
        selected_function_ids: catalog.function_ids().to_vec(),
        compiled_private_roles: catalog.compiled_private_roles().to_vec(),
        build_groups: catalog.build_groups().to_vec(),
        operation_catalog: catalog.operation_catalog().clone(),
        job_policy: JobRuntimePolicy::default(),
    };
    run_native_worker_process(config, assembly.runtime_adapter())
        .map_err(|error| NativeWorkerError::new(error.code(), error.subject()))
}
