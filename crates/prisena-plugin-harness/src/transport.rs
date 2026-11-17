use std::os::unix::net::{UnixDatagram, UnixStream};
use std::path::Path;
use std::sync::Arc;
use std::thread::JoinHandle;

use prisena_core::{FormatWorkerRegistry, ProcessWorkbenchRuntime, Workbench};
use prisena_format_plugin_contract::{
    OperationCatalogV1, OperationClassV1, PlatformIdentity, managed_operation_protocol_policy_v1,
    plugin_provider_id,
};
use prisena_format_plugin_host::{
    FormatCapabilitySupervisor, ReadyWorker, ValidatedOperationSelection, WorkerConnection,
    WorkerConnectionConfig, describe_worker_binary,
};
use prisena_format_worker_runtime::{
    FormatWorkerAdapter, GrpcRuntimeError, GrpcWorkerRuntime, GrpcWorkerRuntimeConfig,
    JobRuntimePolicy,
};
use tokio_util::sync::CancellationToken;

use crate::HarnessError;

pub struct HostedWorker {
    pub workbench: Workbench,
    pub connection: Arc<WorkerConnection>,
    pub process: Arc<ProcessWorkbenchRuntime>,
    pub functions: Vec<String>,
    pub live_reads: Vec<String>,
    backend: Backend,
}

enum Backend {
    InProcess(InProcess),
    Spawned(Box<SpawnedWorker>),
}

struct InProcess {
    shutdown: CancellationToken,
    thread: Option<JoinHandle<Result<(), GrpcRuntimeError>>>,
}

impl InProcess {
    fn stop(&mut self) {
        self.shutdown.cancel();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for InProcess {
    fn drop(&mut self) {
        self.stop();
    }
}

pub struct SpawnedWorker {
    pub supervisor: FormatCapabilitySupervisor,
    pub open_operation: String,
    pub entry_reference: String,
    pub epoch_reference: String,
}

impl HostedWorker {
    pub fn in_process(
        plugin_id: &str,
        worker_group_id: String,
        catalog: OperationCatalogV1,
        adapter: Arc<dyn FormatWorkerAdapter>,
    ) -> Result<Self, HarnessError> {
        Self::in_process_with_host_catalog(plugin_id, worker_group_id, catalog, adapter, None)
    }

    /// Use a separate validated Host catalog for probes of mismatched routes.
    pub fn in_process_with_host_catalog(
        plugin_id: &str,
        worker_group_id: String,
        catalog: OperationCatalogV1,
        adapter: Arc<dyn FormatWorkerAdapter>,
        host_catalog: Option<OperationCatalogV1>,
    ) -> Result<Self, HarnessError> {
        let (functions, live_reads) = collect_functions(
            catalog
                .operations
                .iter()
                .map(|operation| (&operation.function_id, operation.class)),
        );
        let launch_nonce = "e".repeat(64);
        let process_epoch = format!("epoch-e2e-{plugin_id}");
        let pair = || UnixStream::pair().map_err(|error| HarnessError::setup("stream pair", error));
        let (host_control, worker_control) = pair()?;
        let (host_bulk, worker_bulk) = pair()?;
        let (host_descriptors, worker_descriptors) =
            UnixDatagram::pair().map_err(|error| HarnessError::setup("descriptor lane", error))?;
        let shutdown = CancellationToken::new();
        let runtime = GrpcWorkerRuntime::with_adapter(
            worker_control,
            worker_bulk,
            GrpcWorkerRuntimeConfig {
                operation_contract: catalog.operation_contract.clone(),
                operation_catalog: catalog.clone(),
                worker_group_id: worker_group_id.clone(),
                launch_nonce: launch_nonce.clone(),
                process_epoch: process_epoch.clone(),
                connection_epoch: 1,
            },
            JobRuntimePolicy::default(),
            adapter,
        )
        .map_err(|error| HarnessError::setup("Worker runtime", error))?
        .with_descriptor_lane(worker_descriptors)
        .with_shutdown(shutdown.clone());
        let thread = std::thread::Builder::new()
            .name(format!("harness-{plugin_id}"))
            .spawn(move || runtime.run())
            .map_err(|error| HarnessError::setup("Worker thread", error))?;
        let backend = Backend::InProcess(InProcess {
            shutdown,
            thread: Some(thread),
        });
        let catalog = host_catalog.unwrap_or(catalog);
        let connection = Arc::new(
            WorkerConnection::connect(
                host_control,
                host_bulk,
                WorkerConnectionConfig {
                    operation_contract: catalog.operation_contract.clone(),
                    selected_function_ids: catalog
                        .operations
                        .iter()
                        .map(|operation| operation.function_id.clone())
                        .collect(),
                    operation_catalog: catalog,
                    launch_nonce,
                    process_epoch: process_epoch.clone(),
                    connection_epoch: 1,
                    policy: managed_operation_protocol_policy_v1(),
                },
            )
            .map_err(|error| HarnessError::setup("connect Worker", error))?,
        );
        connection.attach_descriptor_lane(host_descriptors);
        let registry = Arc::new(FormatWorkerRegistry::default());
        registry.register_connection(
            worker_group_id,
            format!("entry-e2e-{plugin_id}"),
            process_epoch,
            Arc::clone(&connection),
        )?;
        let process = Arc::new(ProcessWorkbenchRuntime::new(registry));
        let workbench = process.create_workbench("window-e2e")?;
        Ok(Self {
            workbench,
            connection,
            process,
            functions,
            live_reads,
            backend,
        })
    }

    /// Describe the artifact and acquire its selected plugin through the
    /// Host's startup, confinement and Worker selection.
    pub fn spawn(
        binary: &Path,
        platform: &PlatformIdentity,
        plugin_id: &str,
        developer_detail: bool,
    ) -> Result<Self, HarnessError> {
        let description = describe_worker_binary(binary, platform);
        if !description.is_usable() {
            return Err(HarnessError::Setup {
                stage: "describe Worker",
                message: description.message().to_string(),
            });
        }
        let supervisor =
            FormatCapabilitySupervisor::with_developer_detail(description, developer_detail);
        let provider = plugin_provider_id(plugin_id);
        let implementation = supervisor
            .read_directory()
            .map_err(|error| HarnessError::setup("capability directory", error))?
            .implementations
            .into_iter()
            .find(|implementation| {
                implementation.worker_group_id == provider
                    && implementation.class == OperationClassV1::Open
            })
            .ok_or_else(|| HarnessError::setup("select compiled plugin", plugin_id))?;
        let selection = supervisor
            .resolve_operation_for_provider(&provider, &implementation.operation_key)
            .map_err(|error| HarnessError::setup("resolve Open", error))?;
        Self::spawn_selected(supervisor, &selection, None)
    }

    /// Start a provider selected from this supervisor's admitted directory.
    /// The caller may keep the supervisor to read that attempt's diagnostics.
    pub fn spawn_selected(
        supervisor: FormatCapabilitySupervisor,
        selection: &ValidatedOperationSelection,
        cancellation: Option<&CancellationToken>,
    ) -> Result<Self, HarnessError> {
        let prepared = (|| {
            if selection.class() != OperationClassV1::Open {
                return Err(HarnessError::setup("acquire Worker", selection.class()));
            }
            let directory = supervisor
                .read_directory()
                .map_err(|error| HarnessError::setup("capability directory", error))?;
            let (functions, live_reads) = collect_functions(
                directory
                    .implementations
                    .iter()
                    .filter(|implementation| {
                        implementation.worker_group_id == selection.worker_group_id()
                    })
                    .map(|implementation| (&implementation.function_id, implementation.class)),
            );
            let ready = acquire_selected(&supervisor, selection, "window-spawned", cancellation)?;
            let process = Arc::new(ProcessWorkbenchRuntime::new(Arc::new(
                FormatWorkerRegistry::default(),
            )));
            register(&process, &ready)?;
            let workbench = process.create_workbench("window-spawned")?;
            Ok((
                workbench,
                process,
                ready,
                selection.operation_key().to_owned(),
                functions,
                live_reads,
            ))
        })();
        match prepared {
            Ok((workbench, process, ready, open_operation, functions, live_reads)) => Ok(Self {
                workbench,
                process,
                functions,
                live_reads,
                connection: ready.connection,
                backend: Backend::Spawned(Box::new(SpawnedWorker {
                    supervisor,
                    open_operation,
                    entry_reference: ready.entry_reference,
                    epoch_reference: ready.epoch_reference,
                })),
            }),
            Err(error) => {
                supervisor.shutdown();
                Err(error)
            }
        }
    }

    pub fn spawned(&self) -> Option<&SpawnedWorker> {
        match &self.backend {
            Backend::Spawned(worker) => Some(worker),
            Backend::InProcess(_) => None,
        }
    }

    pub fn describes_function(&self, id: &str) -> bool {
        self.functions.iter().any(|function| function == id)
    }

    pub fn is_live_read(&self, id: &str) -> bool {
        self.live_reads.iter().any(|function| function == id)
    }
}

fn collect_functions<'a>(
    catalog: impl IntoIterator<Item = (&'a String, OperationClassV1)>,
) -> (Vec<String>, Vec<String>) {
    let mut functions = Vec::new();
    let mut live_reads = Vec::new();
    for (function, class) in catalog {
        functions.push(function.clone());
        if class == OperationClassV1::LiveRead {
            live_reads.push(function.clone());
        }
    }
    (functions, live_reads)
}

pub fn acquire(
    supervisor: &FormatCapabilitySupervisor,
    operation_key: &str,
    window_id: &str,
) -> Result<ReadyWorker, HarnessError> {
    let selection = supervisor
        .resolve_operation(operation_key)
        .map_err(|error| HarnessError::setup("resolve operation", error))?;
    acquire_selected(supervisor, &selection, window_id, None)
}

fn acquire_selected(
    supervisor: &FormatCapabilitySupervisor,
    selection: &ValidatedOperationSelection,
    window_id: &str,
    cancellation: Option<&CancellationToken>,
) -> Result<ReadyWorker, HarnessError> {
    let request = supervisor
        .begin_validated_operation_request(selection, window_id)
        .map_err(|error| HarnessError::setup("request Worker", error))?;
    match cancellation {
        Some(cancellation) => supervisor.wait_for_request_cancellable(&request, cancellation),
        None => supervisor.wait_for_request(&request),
    }
    .map_err(|error| HarnessError::setup("acquire Worker", error))
}

pub fn register(
    process: &ProcessWorkbenchRuntime,
    ready: &ReadyWorker,
) -> Result<(), HarnessError> {
    process.worker_registry().register_connection(
        ready.worker_group_id.clone(),
        ready.entry_reference.clone(),
        ready.epoch_reference.clone(),
        Arc::clone(&ready.connection),
    )?;
    Ok(())
}

impl Drop for HostedWorker {
    fn drop(&mut self) {
        self.workbench.fence();
        let _ = self.workbench.shutdown();
        match &mut self.backend {
            Backend::Spawned(worker) => worker.supervisor.shutdown(),
            Backend::InProcess(runtime) => {
                let _ = self.connection.shutdown();
                runtime.stop();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use prisena_format_plugin_contract::lifecycle_test_operation_catalog_v1;
    use prisena_format_worker_runtime::{
        AdapterFailure, AdapterJob, AdapterResult, JobExecutionContext,
    };

    struct RefusingAdapter;

    impl FormatWorkerAdapter for RefusingAdapter {
        fn execute(
            &self,
            _: AdapterJob,
            _: JobExecutionContext,
        ) -> Result<AdapterResult, AdapterFailure> {
            Err(AdapterFailure::new("fixtureRefused", "operation"))
        }
    }

    fn catalog() -> OperationCatalogV1 {
        lifecycle_test_operation_catalog_v1(&PlatformIdentity {
            operating_system: std::env::consts::OS.into(),
            architecture: std::env::consts::ARCH.into(),
        })
    }

    #[test]
    fn refused_host_catalog_joins_the_runtime_that_already_started() {
        let catalog = catalog();
        let mut invalid = catalog.clone();
        invalid.schema_version.clear();
        let adapter = Arc::new(RefusingAdapter);
        let owner = Arc::downgrade(&adapter);
        let refused = HostedWorker::in_process_with_host_catalog(
            "fixture",
            "worker-fixture".into(),
            catalog,
            adapter,
            Some(invalid),
        );
        assert!(matches!(
            refused,
            Err(HarnessError::Setup {
                stage: "connect Worker",
                ..
            })
        ));
        assert!(owner.upgrade().is_none());
    }

    #[test]
    fn dropping_a_hosted_worker_drains_the_lanes_and_releases_the_adapter() {
        let adapter = Arc::new(RefusingAdapter);
        let owner = Arc::downgrade(&adapter);
        let harness =
            HostedWorker::in_process("fixture", "worker-fixture".into(), catalog(), adapter)
                .unwrap();
        let connection = Arc::clone(&harness.connection);
        drop(harness);
        assert!(!connection.is_live());
        assert!(owner.upgrade().is_none());
    }
}
