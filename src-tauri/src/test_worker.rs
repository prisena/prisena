//! A lifecycle test Worker for the shell's unit tests: the non-shipping
//! lifecycle catalog served in-process by the common gRPC Worker runtime with
//! a small adapter whose Open outcome the private request chooses, connected
//! to a Host registry exactly as a started plugin process is. Only process
//! spawning and the startup Hello are skipped.

use std::collections::BTreeSet;
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use prisena_core::{
    FormatJobTarget, FormatWorkerRegistry, LocalSourceSelection, PrivateFormatPayload,
    ProcessWorkbenchRuntime, Workbench,
};
use prisena_format_plugin_host::contract::{
    PlatformIdentity, WorkerJobSettingsV1, WorkerOpenReadPolicyV1,
    lifecycle_test_operation_catalog_v1, managed_operation_protocol_policy_v1,
};
use prisena_format_plugin_host::{
    FrozenHostJobPolicy, MAX_UNRETIRED_SUBMISSIONS, WorkerConnection, WorkerConnectionConfig,
};
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterResult, FormatWorkerAdapter, GrpcRuntimeError,
    GrpcWorkerRuntime, GrpcWorkerRuntimeConfig, JobExecutionContext, JobRuntimePolicy,
    RetainedProjectionRequest,
};

pub(crate) const WORKER_GROUP: &str = "test.parquet.worker";

/// Opens report `capture 1/2` and then follow their private request:
/// `{"fail": code}` fails with that code, `{"holdMillis": n}` holds before
/// succeeding, `{"holdUntilCanceled": true}` holds until canceled, anything
/// else succeeds at once and publishes a new Session.
#[derive(Default)]
pub(crate) struct LifecycleTestAdapter {
    next_session: AtomicU64,
    sessions: Mutex<BTreeSet<String>>,
}

impl FormatWorkerAdapter for LifecycleTestAdapter {
    fn execute(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        if job.operation_key != "lifecycle.open" {
            return Err(AdapterFailure::new("unsupported", "operation"));
        }
        let request =
            serde_json::from_slice::<serde_json::Value>(&job.private_request).unwrap_or_default();
        context.report_progress("capture", 1, Some(2));
        if let Some(code) = request["fail"].as_str() {
            return Err(AdapterFailure::new(code, "source"));
        }
        let hold = if request["holdUntilCanceled"] == true {
            Duration::from_secs(20)
        } else {
            Duration::from_millis(request["holdMillis"].as_u64().unwrap_or(0))
        };
        let deadline = Instant::now() + hold;
        while Instant::now() < deadline {
            context.check_cancelled()?;
            std::thread::sleep(Duration::from_millis(2));
        }
        let session_id = format!(
            "worker-session-{}",
            self.next_session.fetch_add(1, Ordering::Relaxed)
        );
        self.sessions
            .lock()
            .map_err(|_| AdapterFailure::new("adapterState", "session"))?
            .insert(session_id.clone());
        Ok(AdapterResult {
            private_result: br#"{"overview":"complete"}"#.to_vec(),
            published_session_id: Some(session_id),
            query_run: None,
            generation_result: None,
        })
    }

    fn project_retained(
        &self,
        request: RetainedProjectionRequest,
    ) -> Result<AdapterResult, AdapterFailure> {
        if !self
            .sessions
            .lock()
            .map_err(|_| AdapterFailure::new("adapterState", "session"))?
            .contains(&request.session_id)
        {
            return Err(AdapterFailure::new("unknownSession", "session"));
        }
        Ok(AdapterResult {
            private_result: br#"{"kind":"structure","items":["retained"]}"#.to_vec(),
            published_session_id: None,
            query_run: None,
            generation_result: None,
        })
    }

    fn release_session(&self, session_id: &str) {
        if let Ok(mut sessions) = self.sessions.lock() {
            sessions.remove(session_id);
        }
    }
}

/// One lifecycle Worker served in-process and connected to a Host.
pub(crate) struct TestWorker {
    pub(crate) connection: Arc<WorkerConnection>,
    pub(crate) entry_reference: String,
    pub(crate) epoch_reference: String,
    runtime: Option<JoinHandle<Result<(), GrpcRuntimeError>>>,
}

impl TestWorker {
    /// Serve the lifecycle catalog for `epoch` and connect to it. Blocking;
    /// call it outside an async runtime.
    pub(crate) fn start(epoch: &str) -> Self {
        Self::start_with_unretired_limit(epoch, MAX_UNRETIRED_SUBMISSIONS)
    }

    /// [`Self::start`] with the Host bounding the connection's unretired
    /// submissions at `limit` instead of the production ceiling, so a test
    /// reaches the ceiling within a few dispatches. (The Worker keeps its own
    /// default window, which also bounds recently settled results.)
    pub(crate) fn start_with_unretired_limit(epoch: &str, limit: usize) -> Self {
        Self::start_with_adapter(epoch, limit, Arc::new(LifecycleTestAdapter::default()))
    }

    pub(crate) fn start_with_adapter(
        epoch: &str,
        limit: usize,
        adapter: Arc<dyn FormatWorkerAdapter>,
    ) -> Self {
        let catalog = lifecycle_test_operation_catalog_v1(&PlatformIdentity {
            operating_system: std::env::consts::OS.into(),
            architecture: std::env::consts::ARCH.into(),
        });
        let launch_nonce = "d".repeat(64);
        let (host_control, worker_control) = UnixStream::pair().unwrap();
        let (host_bulk, worker_bulk) = UnixStream::pair().unwrap();
        let (host_descriptors, worker_descriptors) =
            std::os::unix::net::UnixDatagram::pair().unwrap();
        let runtime = GrpcWorkerRuntime::with_adapter(
            worker_control,
            worker_bulk,
            GrpcWorkerRuntimeConfig {
                operation_contract: catalog.operation_contract.clone(),
                operation_catalog: catalog.clone(),
                worker_group_id: WORKER_GROUP.into(),
                launch_nonce: launch_nonce.clone(),
                process_epoch: epoch.into(),
                connection_epoch: 1,
            },
            JobRuntimePolicy::default(),
            adapter,
        )
        .unwrap()
        .with_descriptor_lane(worker_descriptors);
        let runtime = std::thread::spawn(move || runtime.run());
        let connection = WorkerConnection::connect(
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
                process_epoch: epoch.into(),
                connection_epoch: 1,
                policy: managed_operation_protocol_policy_v1(),
                unretired_submissions: limit,
            },
        )
        .unwrap();
        connection.attach_descriptor_lane(host_descriptors);
        Self {
            connection: Arc::new(connection),
            entry_reference: format!("worker-entry-{epoch}"),
            epoch_reference: format!("worker-entry-{epoch}:1"),
            runtime: Some(runtime),
        }
    }

    /// A process registry with this Worker registered, and one Window's Workbench.
    pub(crate) fn workbench(&self, window: &str) -> (Arc<ProcessWorkbenchRuntime>, Arc<Workbench>) {
        let registry = Arc::new(FormatWorkerRegistry::default());
        registry
            .register_connection(
                WORKER_GROUP.into(),
                self.entry_reference.clone(),
                self.epoch_reference.clone(),
                Arc::clone(&self.connection),
            )
            .unwrap();
        let process = Arc::new(ProcessWorkbenchRuntime::new(registry));
        let workbench = Arc::new(process.create_workbench(window).unwrap());
        (process, workbench)
    }
}

impl Drop for TestWorker {
    fn drop(&mut self) {
        let _ = self.connection.shutdown();
        if let Some(runtime) = self.runtime.take() {
            let _ = runtime.join();
        }
    }
}

pub(crate) fn job_policy() -> FrozenHostJobPolicy {
    FrozenHostJobPolicy::new(
        0,
        WorkerJobSettingsV1::default(),
        WorkerOpenReadPolicyV1::default(),
    )
    .unwrap()
}

/// Accept a local source for `open_request_id` and prepare its Open with the
/// adapter request `payload`; returns the prepared submission sequence.
pub(crate) fn prepare_open(workbench: &Workbench, open_request_id: &str, payload: &str) -> u64 {
    let source = std::env::current_exe().unwrap().canonicalize().unwrap();
    workbench
        .accept_local_source(
            "lifecycle.open",
            open_request_id,
            LocalSourceSelection::StandaloneFile(&source),
        )
        .unwrap();
    workbench
        .prepare_job(
            "lifecycle.open",
            &FormatJobTarget::Opening {
                open_request_id: open_request_id.into(),
            },
            PrivateFormatPayload::new(payload.as_bytes().to_vec()).unwrap(),
            job_policy(),
        )
        .unwrap()
}
