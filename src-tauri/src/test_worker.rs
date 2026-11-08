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
    InspectionTargetKindV1, PlatformIdentity, QUERY_RUN_ENVELOPE_SCHEMA_V1, QueryEngineBindingV1,
    QueryEngineVersionV1, QueryEvidenceAvailabilityV1, QueryEvidenceOutcomeV1,
    QueryProfileIdentityV1, QueryResultCoverageV1, QueryRunEnvelopeV1, QueryTargetBindingV1,
    QueryWorkerBindingV1, Sha256Digest, WorkerJobSettingsV1, WorkerOpenReadPolicyV1,
    lifecycle_test_operation_catalog_v1, managed_operation_protocol_policy_v1,
};
use prisena_format_plugin_host::{FrozenHostJobPolicy, WorkerConnection, WorkerConnectionConfig};
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterResult, FormatWorkerAdapter, GrpcRuntimeError,
    GrpcWorkerRuntime, GrpcWorkerRuntimeConfig, JobExecutionContext, JobRuntimePolicy,
    QueryRunEvidence, RetainedProjectionRequest,
};

pub(crate) const WORKER_GROUP: &str = "test.parquet.worker";

/// Opens report `capture 1/2` and then follow their private request:
/// `{"fail": code}` fails with that code, `{"holdMillis": n}` holds before
/// succeeding, `{"holdUntilCanceled": true}` holds until canceled, anything
/// else succeeds at once and publishes a new Session. A Query on a Session
/// returns [`QUERY_RESULTS`] beside the Run Evidence segment of
/// [`query_segment_bytes`] (ADR-0181).
#[derive(Default)]
pub(crate) struct LifecycleTestAdapter {
    next_session: AtomicU64,
    sessions: Mutex<BTreeSet<String>>,
}

/// What a lifecycle Query returns as its Results object.
pub(crate) const QUERY_RESULTS: &[u8] = b"results";
const QUERY_METRIC_BYTES: usize = 1_500_000;

/// The lifecycle Query's evidence segment: its head, one metric line and its
/// end record, two chunks long.
pub(crate) fn query_segment_bytes() -> Vec<u8> {
    let mut bytes = br#"{"record":"head"}"#.to_vec();
    bytes.push(b'\n');
    bytes.extend(vec![b'm'; QUERY_METRIC_BYTES]);
    bytes.push(b'\n');
    bytes.extend(br#"{"record":"end"}"#);
    bytes.push(b'\n');
    bytes
}

/// A lifecycle Query that keeps its Run Evidence beside its Results.
fn query_with_evidence(
    job: &AdapterJob,
    context: &JobExecutionContext,
) -> Result<AdapterResult, AdapterFailure> {
    let refused = |_| AdapterFailure::new("evidenceRefused", "query");
    let mut writer = context
        .evidence_writer()
        .ok_or_else(|| AdapterFailure::new("missingEvidenceWriter", "query"))?;
    writer
        .write_head(br#"{"record":"head"}"#)
        .map_err(refused)?;
    writer
        .write_metric_line(&vec![b'm'; QUERY_METRIC_BYTES])
        .map_err(refused)?;
    let segment = writer.finish(br#"{"record":"end"}"#).map_err(refused)?;
    let run = query_run(job, &segment);
    context.stage_run_evidence(QueryRunEvidence {
        segment,
        interrupted_run: None,
    })?;
    Ok(AdapterResult {
        private_result: QUERY_RESULTS.to_vec().into(),
        published_session_id: None,
        query_run: Some(run),
        generation_result: None,
    })
}

/// The lifecycle Query's Run envelope for `job`, stating `segment` with its
/// one metric line kept.
fn query_run(
    job: &AdapterJob,
    segment: &prisena_format_worker_runtime::SealedEvidenceSegment,
) -> QueryRunEnvelopeV1 {
    use prisena_format_plugin_host::contract::{
        QUERY_EVIDENCE_CHUNK_BYTES, QueryCaptureOutcomeV1, QueryEvidenceKindV1,
        QueryEvidenceSegmentV1, runtime_evidence_availability_v1,
    };
    let capture = QueryCaptureOutcomeV1::Complete;
    let catalog = lifecycle_test_operation_catalog_v1(&PlatformIdentity {
        operating_system: std::env::consts::OS.into(),
        architecture: std::env::consts::ARCH.into(),
    });
    let declaration = catalog
        .operations
        .into_iter()
        .find(|operation| operation.operation_key == "lifecycle.query")
        .and_then(|operation| operation.query)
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
                .clone()
                .unwrap_or(InspectionTargetKindV1::from_static("parquetFile")),
            private_binding_schema: QueryProfileIdentityV1 {
                profile_id: "target.lifecycle.v1".into(),
                sha256: Sha256Digest("d".repeat(64)),
            },
            revision: "revision-test".into(),
        },
        engine: QueryEngineBindingV1 {
            engine_id: declaration.engine_id.clone(),
            version: QueryEngineVersionV1::Available {
                version: "55.1.0".into(),
            },
            execution_locus: declaration.execution_locus,
        },
        job_policy_revision: job.policy_revision.clone(),
        job_policy: job.job_policy,
        admission_policy_revision: job.admission_policy_revision.clone(),
        resources: job.query_resources.clone().unwrap_or_default(),
        settings: job
            .query_settings
            .clone()
            .expect("Query Jobs carry their frozen settings"),
        result_coverage: Some(QueryResultCoverageV1 {
            total_rows: 0,
            retained_rows: 0,
            total_batches: 0,
            retained_batch_summaries: 0,
            total_cells: 0,
            retained_cells: 0,
            total_plan_artifacts: 1,
            retained_plan_artifacts: 1,
            cell_character_limit: job.result_policy.cell_characters,
            result_payload_bytes: QUERY_RESULTS.len() as u64,
            result_payload_limit_bytes: job.result_policy.payload_bytes,
            complete_execution: true,
        }),
        capture,
        evidence_segment: QueryEvidenceSegmentV1 {
            bytes: segment.encoded_bytes(),
            chunk_bytes: QUERY_EVIDENCE_CHUNK_BYTES,
            chunks: segment.chunk_count(),
            plan_phases: 1,
            operator_instances: 1,
            observations: 1,
            summaries: 0,
            plan_phases_not_kept: Vec::new(),
        },
        evidence: declaration
            .evidence
            .iter()
            .map(|item| {
                let (availability, reason) = match item.kind {
                    QueryEvidenceKindV1::Metrics | QueryEvidenceKindV1::Profile => {
                        runtime_evidence_availability_v1(&capture)
                    }
                    _ => (QueryEvidenceAvailabilityV1::Available, None),
                };
                QueryEvidenceOutcomeV1 {
                    kind: item.kind,
                    profile: item.profile.clone(),
                    execution_binding: item.execution_binding,
                    availability,
                    reason: reason.map(Into::into),
                }
            })
            .collect(),
    }
}

impl FormatWorkerAdapter for LifecycleTestAdapter {
    fn execute(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        if job.operation_key == "lifecycle.query" {
            return query_with_evidence(&job, &context);
        }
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
            private_result: br#"{"overview":"complete"}"#.to_vec().into(),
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
            private_result: br#"{"kind":"structure","items":["retained"]}"#.to_vec().into(),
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
        Self::start_with_adapter(epoch, Arc::new(LifecycleTestAdapter::default()))
    }

    pub(crate) fn start_with_adapter(epoch: &str, adapter: Arc<dyn FormatWorkerAdapter>) -> Self {
        let catalog = lifecycle_test_operation_catalog_v1(&PlatformIdentity {
            operating_system: std::env::consts::OS.into(),
            architecture: std::env::consts::ARCH.into(),
        });
        Self::start_with_catalog(epoch, adapter, catalog)
    }

    pub(crate) fn start_with_catalog(
        epoch: &str,
        adapter: Arc<dyn FormatWorkerAdapter>,
        catalog: prisena_format_plugin_host::contract::OperationCatalogV1,
    ) -> Self {
        Self::start_with_catalog_and_group(epoch, adapter, catalog, WORKER_GROUP)
    }

    pub(crate) fn start_with_catalog_and_group(
        epoch: &str,
        adapter: Arc<dyn FormatWorkerAdapter>,
        catalog: prisena_format_plugin_host::contract::OperationCatalogV1,
        worker_group: &str,
    ) -> Self {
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
                worker_group_id: worker_group.into(),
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
                expected_worker_pid: None,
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
/// adapter request `payload`; returns the prepared Job's number.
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
