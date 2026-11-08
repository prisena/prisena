//! The Job channel end to end (ADR-0168), through the public API: a Host
//! `WorkerConnection` submits and steers Jobs on one ordered `RunJobs`
//! stream, and the common Worker runtime pushes their snapshots. The Worker
//! serves the lifecycle catalog in-process over connected Unix streams, as a
//! started plugin process is; only process spawning and the startup Hello
//! are skipped.

use std::os::unix::ffi::OsStrExt;
use std::os::unix::net::{UnixDatagram, UnixStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::contract::grpc_wire::{
    AckDisposition, AwsRegionalEndpoint, ConnectionDefaultRegion, CredentialAvailability,
    CredentialKind, CredentialMaterial, DelegatedOutputAuthority, GenerationOutputDisposition,
    JobSnapshot, JobState, LocalSourceAuthority, LocalSourceForm, OwnerKind, OwnerReference,
    RemoteAddressing, RemoteEndpoint, RemoteRegionBinding, RemoteSelectionKind,
    RemoteSourceAuthority, RemoteTransportSecurity, ResultDisposition, SourceAuthority,
    SupplyCredentialsRequest, remote_endpoint, remote_region_binding, source_authority,
};
use crate::contract::{
    InspectionTargetKindV1, InspectionTargetShapeV1, MAX_GENERATED_OUTPUTS, PlatformIdentity,
    QUERY_RUN_ENVELOPE_SCHEMA_V1, QueryEngineBindingV1, QueryEngineVersionV1,
    QueryEvidenceAvailabilityV1, QueryEvidenceOutcomeV1, QueryProfileIdentityV1,
    QueryResultCoverageV1, QueryRunEnvelopeV1, QueryTargetBindingV1, QueryWorkerBindingV1,
    Sha256Digest, lifecycle_test_operation_catalog_v1, managed_operation_protocol_policy_v1,
};
use crate::{
    HostChannelJob, HostJobRequest, PreparedHostJob, WorkerConnection, WorkerConnectionConfig,
    WorkerConnectionError,
};
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterResult, FormatWorkerAdapter, GenerationExecution,
    GenerationOutputIdentity, GenerationPlan, GenerationStaging, GenerationWrittenOutput,
    GrpcRuntimeError, GrpcWorkerRuntime, GrpcWorkerRuntimeConfig, JobExecutionContext,
    JobRuntimePolicy, QueryRunEvidence, RetainedProjectionRequest, execute_generation_job,
};
use sha2::{Digest, Sha256};

const WAIT: Duration = Duration::from_secs(10);

#[test]
fn unavailable_hdfs_description_does_not_create_a_job_or_fence_ordinary_connection() {
    let hosted = Hosted::start("description-native-epoch");
    assert!(hosted.adapter.returned.lock().unwrap().is_none());
    assert_eq!(
        hosted.connection.describe_hdfs_open("lifecycle.open").err(),
        Some(WorkerConnectionError::FailedPrecondition)
    );
    assert_eq!(
        hosted.connection.describe_hdfs_open("unknown.open").err(),
        Some(WorkerConnectionError::InvalidRequest)
    );
    assert!(hosted.connection.is_live());
    assert!(hosted.adapter.returned.lock().unwrap().is_none());
    assert_eq!(hosted.adapter.canceled.load(Ordering::Acquire), 0);
}

#[test]
fn native_job_identity_binds_the_actual_connection_and_preparation() {
    // General channel identity only. These ordinary lifecycle Open fixtures
    // are not an HDFS source, payer or readiness witness.
    let first = Hosted::start("same-native-epoch-text");
    let other = Hosted::start("same-native-epoch-text");
    let original = first.prepare_open(serde_json::json!({"holdMillis": 100}));
    let different = first.prepare_open(serde_json::json!({}));
    let foreign = other.prepare_open(serde_json::json!({}));
    assert!(original.belongs_to_connection(&first.connection));
    assert!(!original.belongs_to_connection(&other.connection));
    assert!(!foreign.belongs_to_connection(&first.connection));
    let job = first.submit(&original);
    assert!(job.belongs_to_connection(&first.connection));
    assert!(!job.belongs_to_connection(&other.connection));
    assert!(job.was_submitted_from(&original));
    assert!(!job.was_submitted_from(&different));
    assert!(!job.was_submitted_from(&foreign));
    job.release().unwrap();
}

/// Opens follow their private request: `{"holdMillis": n}` holds, checking
/// cancellation, before succeeding; `{"fail": code}` fails. Each reports
/// progress (and again every `progressEveryMillis` while it holds),
/// publishes a fresh Session with a result of `resultBytes` when stated, and
/// records when it returned; the adapter counts the holds it saw canceled. A
/// Generation writes as many outputs as a plan may state, every path and key
/// at its bound, which no result envelope can carry.
#[derive(Default)]
struct ChannelAdapter {
    terminal_gate: AtomicBool,
    next_session: AtomicU64,
    returned: Mutex<Option<Instant>>,
    canceled: AtomicU64,
    released_sessions: Mutex<Vec<String>>,
}

/// The widest outputs a Generation plan may state.
fn widest_outputs() -> Vec<GenerationWrittenOutput> {
    (0..MAX_GENERATED_OUTPUTS)
        .map(|ordinal| {
            let path = (0..4)
                .map(|component| format!("{ordinal:02}{component}{}", "p".repeat(124)))
                .collect::<Vec<_>>()
                .join("/");
            GenerationWrittenOutput {
                output_key: format!("o{ordinal:02}{}", "k".repeat(125)),
                table: format!("t{ordinal:02}{}", "t".repeat(125)),
                format: "parquet".into(),
                target_kind: InspectionTargetKindV1::from_static("parquetFile"),
                target_shape: InspectionTargetShapeV1::File,
                row_count: 1,
                byte_count: 1,
                relative_output_path: path.clone(),
                relative_open_path: path,
            }
        })
        .collect()
}

impl FormatWorkerAdapter for ChannelAdapter {
    fn execute(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        if job.operation_key == "lifecycle.generate" {
            let outputs = widest_outputs();
            let plan = GenerationPlan {
                outputs: outputs
                    .iter()
                    .map(|output| GenerationOutputIdentity {
                        output_key: output.output_key.clone(),
                        table: output.table.clone(),
                        format: output.format.clone(),
                        target_kind: output.target_kind.clone(),
                        target_shape: output.target_shape,
                        relative_output_path: output.relative_output_path.clone(),
                        relative_open_path: output.relative_open_path.clone(),
                    })
                    .collect(),
            };
            return execute_generation_job(
                &job,
                &context,
                plan,
                &move |_: &GenerationPlan,
                       staging: &GenerationStaging<'_>,
                       _: &JobExecutionContext| {
                    for output in &outputs {
                        std::io::Write::write_all(
                            &mut staging.create_file(&output.relative_output_path)?,
                            b"x",
                        )
                        .map_err(|_| AdapterFailure::new("writeFailed", "output"))?;
                    }
                    Ok(GenerationExecution {
                        private_result: b"{}".to_vec(),
                        outputs: outputs.clone(),
                    })
                },
            );
        }
        let request =
            serde_json::from_slice::<serde_json::Value>(&job.private_request).unwrap_or_default();
        context.report_progress("capture", 1, Some(2));
        if job.operation_key == "lifecycle.query" {
            return query_with_evidence(&job, &context, request["evidence"].as_str().unwrap_or(""));
        }
        if request["terminalGate"].as_bool() == Some(true) {
            while !self.terminal_gate.load(Ordering::Acquire) {
                context.check_cancelled()?;
                std::thread::yield_now();
            }
        }
        if let Some(code) = request["fail"].as_str() {
            return Err(AdapterFailure::new(code, "source"));
        }
        let started = Instant::now();
        let deadline = started + Duration::from_millis(request["holdMillis"].as_u64().unwrap_or(0));
        let every = request["progressEveryMillis"]
            .as_u64()
            .map(Duration::from_millis);
        let mut next_progress = every.map(|every| started + every);
        while Instant::now() < deadline {
            context.check_cancelled().inspect_err(|_| {
                self.canceled.fetch_add(1, Ordering::Relaxed);
            })?;
            if let (Some(every), Some(next)) = (every, next_progress)
                && Instant::now() >= next
            {
                context.report_progress("hold", started.elapsed().as_millis() as u64, None);
                next_progress = Some(next + every);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        let private_result = match request["resultBytes"].as_u64() {
            Some(bytes) => {
                let mut result = b"{}".to_vec();
                result.resize(usize::try_from(bytes).unwrap(), b' ');
                result
            }
            None => br#"{"opened":true}"#.to_vec(),
        };
        let session = self.next_session.fetch_add(1, Ordering::Relaxed);
        *self.returned.lock().unwrap() = Some(Instant::now());
        Ok(AdapterResult {
            private_result: private_result.into(),
            published_session_id: Some(format!("session-{session}")),
            query_run: None,
            generation_result: None,
        })
    }

    fn project_retained(
        &self,
        _: RetainedProjectionRequest,
    ) -> Result<AdapterResult, AdapterFailure> {
        Err(AdapterFailure::new("unsupported", "projection"))
    }

    fn release_session(&self, session_id: &str) {
        self.released_sessions
            .lock()
            .unwrap()
            .push(session_id.to_owned());
    }
}

/// What a successful evidence Query returns as its Results object.
const QUERY_RESULTS: &[u8] = b"results";
/// The test segment's one metric line: its segment spans two chunks.
const QUERY_METRIC_BYTES: usize = 1_500_000;

/// The test segment's bytes: its head, its metric line and its end record.
fn query_segment_bytes() -> Vec<u8> {
    let mut bytes = br#"{"record":"head"}"#.to_vec();
    bytes.push(b'\n');
    bytes.extend(vec![b'm'; QUERY_METRIC_BYTES]);
    bytes.push(b'\n');
    bytes.extend(br#"{"record":"end"}"#);
    bytes.push(b'\n');
    bytes
}

/// A lifecycle Query that keeps Run Evidence (ADR-0181): `succeed` returns
/// its Results beside the test segment; `fail` fails and `cancel` holds
/// until canceled, each leaving the segment beside an interrupted envelope.
fn query_with_evidence(
    job: &AdapterJob,
    context: &JobExecutionContext,
    outcome: &str,
) -> Result<AdapterResult, AdapterFailure> {
    if outcome == "cancel" {
        while !context.is_cancelled() {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    let refused = |_| AdapterFailure::new("evidenceRefused", "query");
    let mut writer = context
        .evidence_writer()
        .ok_or_else(|| AdapterFailure::new("missingEvidenceWriter", "query"))?;
    writer
        .write_metric_line(&vec![b'm'; QUERY_METRIC_BYTES])
        .map_err(refused)?;
    writer
        .write_head(br#"{"record":"head"}"#)
        .map_err(refused)?;
    let segment = writer.finish(br#"{"record":"end"}"#).map_err(refused)?;
    let interrupted = outcome != "succeed";
    let run = query_run(job, &segment, interrupted);
    context.stage_run_evidence(QueryRunEvidence {
        segment,
        interrupted_run: interrupted.then(|| run.clone()),
    })?;
    match outcome {
        "succeed" => Ok(AdapterResult {
            private_result: QUERY_RESULTS.to_vec().into(),
            published_session_id: None,
            query_run: Some(run),
            generation_result: None,
        }),
        "fail" => Err(AdapterFailure::new("queryExecutionFailed", "query")),
        _ => Err(AdapterFailure::canceled()),
    }
}

/// The lifecycle Query's Run envelope for `job`: its Results, or none when
/// `interrupted`, beside `segment` with its one metric line kept.
fn query_run(
    job: &AdapterJob,
    segment: &prisena_format_worker_runtime::SealedEvidenceSegment,
    interrupted: bool,
) -> QueryRunEnvelopeV1 {
    use prisena_format_plugin_contract::{
        QueryCaptureOutcomeV1, QueryEvidenceKindV1, QueryEvidenceSegmentV1,
        runtime_evidence_availability_v1,
    };
    let capture = if interrupted {
        QueryCaptureOutcomeV1::Partial
    } else {
        QueryCaptureOutcomeV1::Complete
    };
    let catalog = lifecycle_test_operation_catalog_v1(&PlatformIdentity {
        operating_system: std::env::consts::OS.into(),
        architecture: std::env::consts::ARCH.into(),
    });
    let declaration = catalog
        .operations
        .iter()
        .find(|operation| operation.operation_key == "lifecycle.query")
        .and_then(|operation| operation.query.as_ref())
        .expect("lifecycle Query declaration")
        .clone();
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
            target_kind: job.target_kind.clone().unwrap(),
            private_binding_schema: QueryProfileIdentityV1 {
                profile_id: "target.lifecycle.v1".into(),
                sha256: Sha256Digest("e".repeat(64)),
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
        resources: job.query_resources.clone().unwrap(),
        settings: job.query_settings.clone().unwrap(),
        result_coverage: (!interrupted).then(|| QueryResultCoverageV1 {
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
            chunk_bytes: prisena_format_plugin_contract::QUERY_EVIDENCE_CHUNK_BYTES,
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

/// The lifecycle Worker served in-process and connected to a Host.
struct Hosted {
    connection: WorkerConnection,
    adapter: Arc<ChannelAdapter>,
    runtime: Option<JoinHandle<Result<(), GrpcRuntimeError>>>,
    next_open: AtomicU64,
}

impl Hosted {
    fn start(epoch: &str) -> Self {
        Self::start_with_policy(epoch, JobRuntimePolicy::default())
    }

    fn start_with_policy(epoch: &str, policy: JobRuntimePolicy) -> Self {
        Self::start_configured(epoch, policy, None)
    }

    /// Serve the lifecycle catalog under `policy`, its Open declaring
    /// `open_response_bytes` as its largest response when given.
    fn start_configured(
        epoch: &str,
        policy: JobRuntimePolicy,
        open_response_bytes: Option<u32>,
    ) -> Self {
        Self::start_with_source_policy(epoch, policy, open_response_bytes, None)
    }

    fn start_with_source_policy(
        epoch: &str,
        policy: JobRuntimePolicy,
        open_response_bytes: Option<u32>,
        source_policy: Option<crate::contract::LocalFileReadLeasePolicyV1>,
    ) -> Self {
        Self::start_with_source_policy_and_pid(
            epoch,
            policy,
            open_response_bytes,
            source_policy,
            None,
        )
    }
    fn start_with_source_policy_and_pid(
        epoch: &str,
        policy: JobRuntimePolicy,
        open_response_bytes: Option<u32>,
        source_policy: Option<crate::contract::LocalFileReadLeasePolicyV1>,
        expected_worker_pid: Option<u32>,
    ) -> Self {
        let mut catalog = lifecycle_test_operation_catalog_v1(&PlatformIdentity {
            operating_system: std::env::consts::OS.into(),
            architecture: std::env::consts::ARCH.into(),
        });
        if let Some(policy) = source_policy {
            let open = catalog
                .operations
                .iter_mut()
                .find(|operation| operation.class == crate::contract::OperationClassV1::Open)
                .unwrap();
            open.required_authority =
                vec![crate::contract::OperationAuthorityKindV1::LocalFileRead];
            open.local_file_read_lease = Some(policy);
        }
        if let Some(bytes) = open_response_bytes {
            for operation in &mut catalog.operations {
                if operation.operation_key == "lifecycle.open" {
                    operation.max_response_bytes = bytes;
                }
            }
        }
        let launch_nonce = "b".repeat(64);
        let (host_control, worker_control) = UnixStream::pair().unwrap();
        let (host_bulk, worker_bulk) = UnixStream::pair().unwrap();
        let (host_descriptors, worker_descriptors) = UnixDatagram::pair().unwrap();
        let adapter = Arc::new(ChannelAdapter::default());
        let runtime = GrpcWorkerRuntime::with_adapter(
            worker_control,
            worker_bulk,
            GrpcWorkerRuntimeConfig {
                operation_contract: catalog.operation_contract.clone(),
                operation_catalog: catalog.clone(),
                worker_group_id: "test.channel.worker".into(),
                launch_nonce: launch_nonce.clone(),
                process_epoch: epoch.into(),
                connection_epoch: 1,
            },
            policy,
            Arc::clone(&adapter) as Arc<dyn FormatWorkerAdapter>,
        )
        .unwrap()
        .with_descriptor_lane(worker_descriptors);
        let runtime = std::thread::spawn(move || runtime.run());
        let connection = WorkerConnection::connect(
            host_control,
            host_bulk,
            WorkerConnectionConfig {
                expected_worker_pid,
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
            connection,
            adapter,
            runtime: Some(runtime),
            next_open: AtomicU64::new(1),
        }
    }

    /// Prepare a local Open of this test binary with the adapter request
    /// `payload`, its descriptor delivered as the Host delivers one.
    fn prepare_open(&self, payload: serde_json::Value) -> PreparedHostJob {
        let path = std::env::current_exe().unwrap().canonicalize().unwrap();
        let file = std::fs::File::open(&path).unwrap();
        self.prepare(
            payload,
            source_authority::Scope::Local(LocalSourceAuthority {
                form: LocalSourceForm::StandaloneFile as i32,
                canonical_path: path.as_os_str().as_bytes().to_vec(),
                canonical_metadata_path: Vec::new(),
                descriptor_ticket: None,
                sandbox_extension: None,
            }),
        )
        .with_source_descriptor(file)
        .unwrap()
    }

    /// Prepare an Open of a remote object, which waits for credentials.
    fn prepare_remote_open(&self) -> PreparedHostJob {
        self.prepare(
            serde_json::json!({}),
            source_authority::Scope::Remote(Box::new(RemoteSourceAuthority {
                connection_id: Some("connection-1".into()),
                connection_revision: Some("revision-1".into()),
                credential_binding_id: Some("binding-1".into()),
                mount_id: Some("mount-1".into()),
                endpoint: Some(RemoteEndpoint {
                    kind: Some(remote_endpoint::Kind::AwsRegional(AwsRegionalEndpoint {
                        region: Some("us-east-1".into()),
                    })),
                }),
                addressing: RemoteAddressing::PathStyle as i32,
                transport: RemoteTransportSecurity::HttpsSystemTrust as i32,
                region_binding: Some(RemoteRegionBinding {
                    kind: Some(remote_region_binding::Kind::ConnectionDefault(
                        ConnectionDefaultRegion {},
                    )),
                }),
                bucket: Some("bucket".into()),
                authorized_prefix: Some(String::new()),
                selection_kind: RemoteSelectionKind::Object as i32,
                selected_key: Some("data.parquet".into()),
            })),
        )
    }

    fn prepare(
        &self,
        payload: serde_json::Value,
        scope: source_authority::Scope,
    ) -> PreparedHostJob {
        let open = self.next_open.fetch_add(1, Ordering::Relaxed);
        self.connection
            .prepare_job(HostJobRequest {
                operation_key: "lifecycle.open".into(),
                owner: OwnerReference {
                    kind: OwnerKind::Open as i32,
                    window_id: Some("window-channel".into()),
                    owner_id: Some(format!("open-{open}")),
                },
                session_id: None,
                private_request: serde_json::to_vec(&payload).unwrap(),
                source_reference: None,
                connection_revision: None,
                source_authority: Some(SourceAuthority {
                    source_reference: Some(format!("source-{open}")),
                    scope: Some(scope),
                }),
                output_authority: None,
            })
            .unwrap()
    }

    /// Prepare a Generation into a new child of `parent`, the parent
    /// delivered as the Host delivers it.
    fn prepare_generation(&self, parent: &std::path::Path, generation_id: &str) -> PreparedHostJob {
        use std::os::unix::fs::MetadataExt;
        let parent = parent.canonicalize().unwrap();
        let metadata = parent.metadata().unwrap();
        let directory = std::fs::File::open(&parent).unwrap();
        let function_id = self
            .connection
            .operation_declarations()
            .find(|operation| operation.operation_key == "lifecycle.generate")
            .unwrap()
            .function_id
            .clone();
        self.connection
            .prepare_job(HostJobRequest {
                operation_key: "lifecycle.generate".into(),
                owner: OwnerReference {
                    kind: OwnerKind::Generation as i32,
                    window_id: Some("window-channel".into()),
                    owner_id: Some(generation_id.into()),
                },
                session_id: None,
                private_request: b"{}".to_vec(),
                source_reference: None,
                connection_revision: None,
                source_authority: None,
                output_authority: Some(DelegatedOutputAuthority {
                    authority_id: Some(format!("authority-{generation_id}")),
                    owner_window_id: Some("window-channel".into()),
                    generation_id: Some(generation_id.into()),
                    worker_group_id: Some("test.channel.worker".into()),
                    process_epoch: self.connection.process_epoch().map(str::to_owned),
                    function_id: Some(function_id),
                    operation_key: Some("lifecycle.generate".into()),
                    canonical_parent: parent.as_os_str().as_bytes().to_vec(),
                    parent_device: metadata.dev(),
                    parent_inode: metadata.ino(),
                    child_name: Some(format!("generated-{generation_id}")),
                    descriptor_ticket: None,
                    sandbox_extension: None,
                }),
            })
            .unwrap()
            .with_output_descriptor(directory)
            .unwrap()
    }

    fn submit(&self, prepared: &PreparedHostJob) -> HostChannelJob {
        self.connection.submit_on_channel(prepared).unwrap()
    }

    /// Open this test binary and claim the Session it published: the
    /// Session's id and its source reference.
    fn claimed_session(&self) -> (String, String) {
        let prepared = self.prepare_open(serde_json::json!({}));
        let source_reference = prepared
            .request
            .source_authority
            .as_ref()
            .and_then(|authority| authority.source_reference.clone())
            .unwrap();
        let mut open = self.submit(&prepared);
        let reference = Hosted::wait_for(&mut open, terminal).result.unwrap();
        let session = reference
            .published_session
            .as_ref()
            .and_then(|session| session.session_id.clone())
            .unwrap();
        assert_eq!(
            open.acknowledge_result(reference).unwrap(),
            AckDisposition::Claimed
        );
        (session, source_reference)
    }

    /// Prepare an evidence Query on `session` that ends as `outcome` names.
    fn prepare_query(
        &self,
        (session, source_reference): &(String, String),
        outcome: &str,
    ) -> PreparedHostJob {
        self.connection
            .prepare_job(HostJobRequest {
                operation_key: "lifecycle.query".into(),
                owner: OwnerReference {
                    kind: OwnerKind::Session as i32,
                    window_id: Some("window-channel".into()),
                    owner_id: Some(session.clone()),
                },
                session_id: Some(session.clone()),
                private_request: serde_json::to_vec(&serde_json::json!({ "evidence": outcome }))
                    .unwrap(),
                source_reference: Some(source_reference.clone()),
                connection_revision: None,
                source_authority: None,
                output_authority: None,
            })
            .unwrap()
    }

    /// Wait until the Worker reports `job` reaching `reached`.
    fn wait_for(job: &mut HostChannelJob, reached: impl Fn(&JobSnapshot) -> bool) -> JobSnapshot {
        let deadline = Instant::now() + WAIT;
        loop {
            if let Some(snapshot) = job.snapshot().filter(|snapshot| reached(snapshot)) {
                return snapshot;
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            assert!(
                !remaining.is_zero(),
                "Job did not progress: {:?}",
                job.snapshot()
            );
            job.wait_changed(remaining).unwrap();
        }
    }
}

impl Drop for Hosted {
    fn drop(&mut self) {
        let _ = self.connection.shutdown();
        if let Some(runtime) = self.runtime.take() {
            let _ = runtime.join();
        }
    }
}

fn state(snapshot: &JobSnapshot) -> JobState {
    JobState::try_from(snapshot.state).unwrap()
}

fn terminal(snapshot: &JobSnapshot) -> bool {
    matches!(
        state(snapshot),
        JobState::Succeeded | JobState::Failed | JobState::Canceled
    )
}

#[cfg(target_os = "macos")]
#[test]
fn a_synthetic_lease_survives_submit_and_session_ownership_until_orphan_release() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().canonicalize().unwrap().join("selected.db");
    std::fs::write(&path, b"selected").unwrap();
    let policy = super::super::tests::lease_policy();
    let hosted = Hosted::start_with_source_policy(
        "epoch-channel-lease",
        JobRuntimePolicy::default(),
        None,
        Some(policy.clone()),
    );
    let prepared = hosted
        .prepare(
            serde_json::json!({}),
            source_authority::Scope::Local(LocalSourceAuthority {
                form: LocalSourceForm::StandaloneFile as i32,
                canonical_path: path.as_os_str().as_bytes().to_vec(),
                canonical_metadata_path: Vec::new(),
                descriptor_ticket: None,
                sandbox_extension: None,
            }),
        )
        .with_source_lease(super::super::tests::source_lease(&path, &policy))
        .unwrap();
    assert!(!super::super::tests::writer_available(&path));
    let mut job = hosted.submit(&prepared);
    let finished = Hosted::wait_for(&mut job, terminal);
    assert_eq!(state(&finished), JobState::Succeeded, "{finished:?}");
    assert_eq!(
        hosted
            .connection
            .inner
            .prepared_rights
            .load(Ordering::Acquire),
        0
    );
    drop(prepared);
    assert!(!super::super::tests::writer_available(&path));
    let session = finished
        .result
        .as_ref()
        .and_then(|result| result.published_session.as_ref())
        .and_then(|session| session.session_id.clone())
        .unwrap();
    job.discard_result(finished.result.unwrap()).unwrap();
    Hosted::wait_for(&mut job, |snapshot| {
        snapshot.result_disposition == ResultDisposition::Discarded as i32
    });
    let deadline = Instant::now() + WAIT;
    while !super::super::tests::writer_available(&path) {
        assert!(
            Instant::now() < deadline,
            "released Session retained its source lease"
        );
        std::thread::yield_now();
    }
    assert!(
        hosted
            .adapter
            .released_sessions
            .lock()
            .unwrap()
            .contains(&session)
    );
    assert!(hosted.connection.is_live());
}

#[test]
fn a_channel_job_pushes_its_result_and_settles_when_the_result_is_claimed() {
    let hosted = Hosted::start("epoch-channel-claim");
    let mut job = hosted.submit(&hosted.prepare_open(serde_json::json!({"holdMillis": 30})));
    let finished = Hosted::wait_for(&mut job, terminal);
    assert_eq!(state(&finished), JobState::Succeeded, "{finished:?}");
    assert_eq!(finished.job.as_ref(), Some(job.job()));
    assert_eq!(
        finished.result_disposition,
        ResultDisposition::Available as i32
    );
    assert!(!job.settled());
    let reference = finished.result.unwrap();
    let result = hosted.connection.fetch_result(reference.clone()).unwrap();
    assert_eq!(result.private_result, br#"{"opened":true}"#);
    assert_eq!(
        job.acknowledge_result(reference).unwrap(),
        AckDisposition::Claimed
    );
    let claimed = Hosted::wait_for(&mut job, |snapshot| {
        snapshot.result_disposition == ResultDisposition::Claimed as i32
    });
    assert!(terminal(&claimed));
    assert!(job.settled());
    // The settled snapshot was the Job's last: once it is seen, no change
    // can follow, and waiting returns at once.
    let _ = job.wait_changed(Duration::ZERO);
    let waited = Instant::now();
    assert!(!job.wait_changed(WAIT).unwrap());
    assert!(waited.elapsed() < WAIT);
    assert!(hosted.connection.is_live());
}

/// A Query's result delivers its Run Evidence segment by chunk on the bulk
/// lane after the Results object (ADR-0181): each chunk once and in order,
/// the joined chunks matching the segment's reference. A repeated chunk is
/// refused without harm to the connection, and one acknowledgement settles
/// both parts with the Job's last snapshot.
#[test]
fn a_query_delivers_its_evidence_by_chunk_and_one_receipt_settles_it() {
    let hosted = Hosted::start("epoch-channel-evidence");
    let session = hosted.claimed_session();
    let mut query = hosted.submit(&hosted.prepare_query(&session, "succeed"));
    let finished = Hosted::wait_for(&mut query, terminal);
    assert_eq!(state(&finished), JobState::Succeeded, "{finished:?}");
    let reference = finished.result.unwrap();
    let expected = query_segment_bytes();
    let segment = reference.evidence_segment.clone().unwrap();
    assert_eq!(
        (segment.encoded_bytes, segment.chunks),
        (expected.len() as u64, 2)
    );
    // The chunks follow the Results object.
    assert_eq!(
        hosted.connection.fetch_evidence_chunk(reference.clone(), 0),
        Err(WorkerConnectionError::FailedPrecondition)
    );
    let result = hosted.connection.fetch_result(reference.clone()).unwrap();
    assert_eq!(result.private_result, QUERY_RESULTS);
    let mut joined = Vec::new();
    for ordinal in 0..segment.chunks {
        joined.extend(
            hosted
                .connection
                .fetch_evidence_chunk(reference.clone(), ordinal)
                .unwrap(),
        );
    }
    assert_eq!(
        Sha256::digest(&joined).as_slice(),
        segment.segment_sha256.as_slice()
    );
    assert_eq!(joined, expected);
    assert_eq!(
        hosted.connection.fetch_evidence_chunk(reference.clone(), 1),
        Err(WorkerConnectionError::FailedPrecondition)
    );
    assert_eq!(
        hosted.connection.fetch_evidence_chunk(reference.clone(), 2),
        Err(WorkerConnectionError::InvalidRequest)
    );
    assert!(hosted.connection.is_live());
    assert!(!query.settled());
    assert_eq!(
        query.acknowledge_result(reference).unwrap(),
        AckDisposition::Claimed
    );
    Hosted::wait_for(&mut query, |snapshot| {
        snapshot.result_disposition == ResultDisposition::Claimed as i32
    });
    assert!(query.settled());
    assert!(hosted.connection.is_live());
}

/// A Query that fails or is canceled after it kept partial evidence
/// finishes with only that evidence to claim: its terminal snapshot is not
/// its last, a late cancel is already applied, and the snapshot after the
/// claim or discard is (ADR-0181, ADR-0168).
#[test]
fn an_interrupted_query_keeps_its_evidence_until_it_is_claimed_or_discarded() {
    let hosted = Hosted::start("epoch-channel-interrupted");
    let session = hosted.claimed_session();
    let mut failed = hosted.submit(&hosted.prepare_query(&session, "fail"));
    let finished = Hosted::wait_for(&mut failed, terminal);
    assert_eq!(state(&finished), JobState::Failed, "{finished:?}");
    assert_eq!(
        finished
            .failure
            .as_ref()
            .and_then(|failure| failure.code.as_deref()),
        Some("queryExecutionFailed")
    );
    assert_eq!(
        finished.result_disposition,
        ResultDisposition::Available as i32
    );
    assert!(!failed.settled());
    let reference = finished.result.clone().unwrap();
    assert_eq!(reference.encoded_bytes, 0);
    assert_eq!(failed.cancel().unwrap(), AckDisposition::AlreadyApplied);
    let result = hosted.connection.fetch_result(reference.clone()).unwrap();
    assert!(result.private_result.is_empty());
    assert!(result.query_run.unwrap().result_coverage.is_none());
    let joined = (0..2)
        .flat_map(|ordinal| {
            hosted
                .connection
                .fetch_evidence_chunk(reference.clone(), ordinal)
                .unwrap()
        })
        .collect::<Vec<_>>();
    assert_eq!(joined, query_segment_bytes());
    assert_eq!(
        failed.acknowledge_result(reference).unwrap(),
        AckDisposition::Claimed
    );
    Hosted::wait_for(&mut failed, |snapshot| {
        snapshot.result_disposition == ResultDisposition::Claimed as i32
    });
    assert!(failed.settled());
    let _ = failed.wait_changed(Duration::ZERO);
    assert!(!failed.wait_changed(WAIT).unwrap());

    let mut canceled = hosted.submit(&hosted.prepare_query(&session, "cancel"));
    Hosted::wait_for(&mut canceled, |snapshot| {
        state(snapshot) == JobState::Running
    });
    assert_eq!(canceled.cancel().unwrap(), AckDisposition::Fenced);
    let finished = Hosted::wait_for(&mut canceled, terminal);
    assert_eq!(state(&finished), JobState::Canceled, "{finished:?}");
    assert!(!canceled.settled());
    // A discard needs no fetch.
    assert_eq!(
        canceled.discard_result(finished.result.unwrap()).unwrap(),
        AckDisposition::Discarded
    );
    Hosted::wait_for(&mut canceled, |snapshot| {
        snapshot.result_disposition == ResultDisposition::Discarded as i32
    });
    assert!(canceled.settled());
    assert!(hosted.connection.is_live());
}

#[test]
fn credentials_and_cancellation_travel_on_the_channel() {
    let hosted = Hosted::start("epoch-channel-steer");
    let mut remote = hosted.submit(&hosted.prepare_remote_open());
    let waiting = Hosted::wait_for(&mut remote, |snapshot| {
        state(snapshot) == JobState::AwaitingCredentials
    });
    let request = waiting.credential_request.unwrap();
    assert_eq!(request.job.as_ref(), Some(remote.job()));
    assert_eq!(
        remote
            .supply_credentials(SupplyCredentialsRequest {
                readiness_nonce: request.readiness_nonce,
                source_reference: request.source_reference,
                connection_revision: request.connection_revision,
                credential_generation: Some("generation-1".into()),
                availability: CredentialAvailability::Available as i32,
                material: Some(CredentialMaterial {
                    kind: CredentialKind::Anonymous as i32,
                    ..Default::default()
                }),
                ..Default::default()
            })
            .unwrap(),
        AckDisposition::Installed
    );
    let opened = Hosted::wait_for(&mut remote, terminal);
    assert_eq!(state(&opened), JobState::Succeeded, "{opened:?}");
    assert_eq!(
        remote.discard_result(opened.result.unwrap()).unwrap(),
        AckDisposition::Discarded
    );
    Hosted::wait_for(&mut remote, |snapshot| {
        snapshot.result_disposition == ResultDisposition::Discarded as i32
    });
    assert!(remote.settled());

    let mut held = hosted.submit(&hosted.prepare_open(serde_json::json!({"holdMillis": 20_000})));
    Hosted::wait_for(&mut held, |snapshot| state(snapshot) == JobState::Running);
    assert_eq!(held.cancel().unwrap(), AckDisposition::Fenced);
    let canceled = Hosted::wait_for(&mut held, terminal);
    assert_eq!(state(&canceled), JobState::Canceled);
    assert!(held.settled());
    // A settled Job ignores a late cancel.
    assert_eq!(held.cancel().unwrap(), AckDisposition::AlreadyApplied);
}

#[test]
fn dropping_a_handle_releases_its_job() {
    let hosted = Hosted::start("epoch-channel-release");
    let mut held = hosted.submit(&hosted.prepare_open(serde_json::json!({"holdMillis": 20_000})));
    Hosted::wait_for(&mut held, |snapshot| state(snapshot) == JobState::Running);
    drop(held);
    // The Worker cancels the released Job.
    let deadline = Instant::now() + WAIT;
    while hosted.adapter.canceled.load(Ordering::Relaxed) == 0 {
        assert!(Instant::now() < deadline, "the released Job ran on");
        std::thread::sleep(Duration::from_millis(5));
    }
    // Releasing a finished Open discards its result, which releases the
    // Session it published and nobody claimed.
    let mut finished = hosted.submit(&hosted.prepare_open(serde_json::json!({})));
    let snapshot = Hosted::wait_for(&mut finished, terminal);
    assert_eq!(
        snapshot.result_disposition,
        ResultDisposition::Available as i32
    );
    let session = snapshot
        .result
        .and_then(|result| result.published_session)
        .and_then(|session| session.session_id)
        .unwrap();
    finished.release().unwrap();
    let deadline = Instant::now() + WAIT;
    while !hosted
        .adapter
        .released_sessions
        .lock()
        .unwrap()
        .contains(&session)
    {
        assert!(Instant::now() < deadline, "the orphan Session was kept");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_rejected_submit_answers_its_status_and_keeps_the_channel() {
    let hosted = Hosted::start("epoch-channel-reject");
    // A delivered directory cannot be admitted as a standalone file. This
    // exercises the Worker's negative ACK and its early descriptor guard.
    let directory = tempfile::tempdir().unwrap();
    let prepared_wrong_kind = hosted
        .prepare(
            serde_json::json!({}),
            source_authority::Scope::Local(LocalSourceAuthority {
                form: LocalSourceForm::StandaloneFile as i32,
                canonical_path: b"/nonexistent".to_vec(),
                canonical_metadata_path: Vec::new(),
                descriptor_ticket: None,
                sandbox_extension: None,
            }),
        )
        .with_source_descriptor(std::fs::File::open(directory.path()).unwrap())
        .unwrap();
    assert_eq!(
        hosted
            .connection
            .submit_on_channel(&prepared_wrong_kind)
            .err(),
        Some(WorkerConnectionError::FailedPrecondition)
    );
    // A prepared Job is consumed on its first submission, including refusal.
    assert_eq!(
        hosted
            .connection
            .submit_on_channel(&prepared_wrong_kind)
            .err(),
        Some(WorkerConnectionError::Conflict)
    );
    let prepared = hosted.prepare_open(serde_json::json!({"fail": "badFile"}));
    let mut failed = hosted.submit(&prepared);
    let snapshot = Hosted::wait_for(&mut failed, terminal);
    assert_eq!(state(&snapshot), JobState::Failed);
    assert_eq!(
        snapshot.failure.and_then(|failure| failure.code).as_deref(),
        Some("badFile")
    );
    assert!(failed.settled(), "a failed Job has no result to settle");
    assert!(hosted.connection.is_live());
}

#[test]
fn the_channel_ends_with_its_connection() {
    let hosted = Hosted::start("epoch-channel-end");
    let mut held = hosted.submit(&hosted.prepare_open(serde_json::json!({"holdMillis": 20_000})));
    Hosted::wait_for(&mut held, |snapshot| state(snapshot) == JobState::Running);
    hosted.connection.abort();
    // Snapshots already pushed come first; then the loss.
    let deadline = Instant::now() + WAIT;
    loop {
        match held.wait_changed(WAIT) {
            Ok(true) => assert!(
                Instant::now() < deadline,
                "the channel outlived its connection"
            ),
            outcome => {
                assert_eq!(outcome, Err(WorkerConnectionError::WorkerLost));
                break;
            }
        }
    }
    assert_eq!(held.cancel(), Err(WorkerConnectionError::WorkerLost));
}

/// A Generation whose result envelope no snapshot could carry fails as an
/// ordinary Job before it publishes anything: the channel delivers that
/// failure, and the connection carries the next Job.
#[test]
fn an_undeliverable_generation_fails_alone_and_the_channel_carries_on() {
    let hosted = Hosted::start("epoch-channel-envelope");
    let parent = tempfile::tempdir().unwrap();
    let mut generation = hosted.submit(&hosted.prepare_generation(parent.path(), "generation-1"));
    let finished = Hosted::wait_for(&mut generation, terminal);
    assert_eq!(state(&finished), JobState::Failed);
    let failure = finished.failure.clone().unwrap();
    assert_eq!(
        (failure.code.as_deref(), failure.subject.as_deref()),
        (Some("resultTooLarge"), Some("result-envelope"))
    );
    assert_eq!(
        GenerationOutputDisposition::try_from(finished.generation_output_disposition),
        Ok(GenerationOutputDisposition::NotPublished)
    );
    // Neither the child nor its staging sibling remains.
    assert_eq!(std::fs::read_dir(parent.path()).unwrap().count(), 0);
    assert!(hosted.connection.is_live());

    let mut open = hosted.submit(&hosted.prepare_open(serde_json::json!({})));
    assert_eq!(
        state(&Hosted::wait_for(&mut open, terminal)),
        JobState::Succeeded
    );
    assert!(hosted.connection.is_live());
}

/// How long after the adapter returns the Host observes the finished Job on
/// the channel, and the control lane bytes one Job costs from submission to
/// its discarded result. Phase 9a compared these with polling (ADR-0168);
/// the unary calls are gone since. `scripts/probe-plugin-runtime.py --stages
/// channel` runs it with `PRISENA_TRACE_PLUGIN_PERF` set, which turns on wire
/// counting.
#[test]
#[ignore = "actual in-process timing; use scripts/probe-plugin-runtime.py"]
fn runtime_probe_job_channel_observation() {
    assert!(
        std::env::var_os("PRISENA_TRACE_PLUGIN_PERF").is_some(),
        "control bytes are counted only with PRISENA_TRACE_PLUGIN_PERF set"
    );
    let rounds = std::env::var("PRISENA_PROBE_ROUNDS")
        .ok()
        .and_then(|rounds| rounds.parse().ok())
        .unwrap_or(3);
    let hosted = Hosted::start("epoch-channel-probe");
    let control_bytes = |hosted: &Hosted| {
        let counts = hosted.connection.wire_counts();
        counts.control_read_bytes + counts.control_written_bytes
    };
    let mut samples = Vec::new();
    for round in 0..rounds {
        for hold_ms in [10_u64, 40, 80, 120, 160, 200, 260] {
            *hosted.adapter.returned.lock().unwrap() = None;
            let prepared = hosted.prepare_open(serde_json::json!({"holdMillis": hold_ms}));
            let before = control_bytes(&hosted);
            let mut job = hosted.submit(&prepared);
            let finished = Hosted::wait_for(&mut job, terminal);
            let observed = Instant::now();
            job.discard_result(finished.result.unwrap()).unwrap();
            Hosted::wait_for(&mut job, |snapshot| {
                snapshot.result_disposition == ResultDisposition::Discarded as i32
            });
            let returned = hosted.adapter.returned.lock().unwrap().unwrap();
            samples.push(serde_json::json!({
                "transport": "channel",
                "requested_hold_ms": hold_ms,
                "round": round,
                "adapter_return_to_observation_ms":
                    observed.duration_since(returned).as_secs_f64() * 1000.0,
                "control_bytes": control_bytes(&hosted) - before,
            }));
        }
    }
    println!(
        "PRISENA_RUNTIME_PROBE {}",
        serde_json::json!({
            "schemaVersion": 1,
            "kind": "job_channel",
            "samples": samples,
        })
    );
}

/// The latencies' order statistics, in milliseconds, and the samples.
fn latency_summary(mut samples: Vec<f64>) -> serde_json::Value {
    samples.sort_by(f64::total_cmp);
    let rank = |quantile: f64| {
        samples
            .get(((samples.len() as f64 * quantile).ceil() as usize).saturating_sub(1))
            .copied()
    };
    serde_json::json!({
        "n": samples.len(),
        "p50_ms": rank(0.50),
        "p99_ms": rank(0.99),
        "max_ms": samples.last().copied(),
        "samples_ms": samples,
    })
}

fn elapsed_ms(since: Instant) -> f64 {
    since.elapsed().as_secs_f64() * 1000.0
}

/// The most requests the Host had waiting for answers, and the most Jobs it
/// was routing snapshots to, read every 100 µs under the channel's own lock
/// (a sampled peak: a briefer one can be missed).
struct ChannelSampler {
    stop: Arc<std::sync::atomic::AtomicBool>,
    thread: Option<JoinHandle<(usize, usize, u64)>>,
}

impl ChannelSampler {
    fn start(channel: Arc<super::JobChannel>) -> Self {
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stopping = Arc::clone(&stop);
        let thread = std::thread::spawn(move || {
            let (mut pending, mut jobs, mut reads) = (0, 0, 0_u64);
            while !stopping.load(Ordering::Acquire) {
                {
                    let state = channel.state.lock().unwrap();
                    pending = pending.max(state.pending.len());
                    jobs = jobs.max(state.jobs.len());
                }
                reads += 1;
                std::thread::sleep(Duration::from_micros(100));
            }
            (pending, jobs, reads)
        });
        Self {
            stop,
            thread: Some(thread),
        }
    }

    fn finish(mut self) -> serde_json::Value {
        self.stop.store(true, Ordering::Release);
        let (pending, jobs, reads) = self.thread.take().unwrap().join().unwrap();
        serde_json::json!({"peak_pending_requests": pending, "peak_routed_jobs": jobs, "reads": reads})
    }
}

/// The snapshots delivered and control bytes moved between two readings.
struct Traffic {
    changes: crate::NativeJobChangesReceiver,
    snapshots: u64,
    bytes: u64,
    at: Instant,
}

impl Traffic {
    fn start(hosted: &Hosted) -> Self {
        let changes = hosted.connection.job_changes();
        let snapshots = *changes.borrow();
        let counts = hosted.connection.wire_counts();
        Self {
            changes,
            snapshots,
            bytes: counts.control_read_bytes + counts.control_written_bytes,
            at: Instant::now(),
        }
    }

    fn finish(self, hosted: &Hosted) -> serde_json::Value {
        let seconds = self.at.elapsed().as_secs_f64();
        let snapshots = *self.changes.borrow() - self.snapshots;
        let counts = hosted.connection.wire_counts();
        let bytes = counts.control_read_bytes + counts.control_written_bytes - self.bytes;
        serde_json::json!({
            "seconds": seconds,
            "snapshots": snapshots,
            "snapshots_per_second": snapshots as f64 / seconds,
            "control_bytes": bytes,
            "control_bytes_per_second": bytes as f64 / seconds,
        })
    }
}

/// Ack latency, snapshot rate and the Host's in-flight requests when the Job
/// channel carries as many Jobs as the composed admission budget admits.
/// First, how many Jobs admission takes for three declared response sizes
/// and result pools. Then, with every class and pool setting at its allowed
/// maximum and the Host's default Job policy: admission up to the first
/// refusal, held Jobs reporting progress, a cancel burst from eight threads,
/// Jobs finishing with the largest result the lifecycle declaration allows
/// and then settled in a burst, and an artificial stall of the Host's
/// channel state. In-process test build, not a spawned Worker.
#[test]
#[ignore = "actual in-process channel pressure; use scripts/probe-plugin-runtime.py"]
fn runtime_probe_job_channel_pressure() {
    const MIB: u64 = 1024 * 1024;
    const THREADS: usize = 8;
    assert!(
        std::env::var_os("PRISENA_TRACE_PLUGIN_PERF").is_some(),
        "control bytes are counted only with PRISENA_TRACE_PLUGIN_PERF set"
    );
    let policy = JobRuntimePolicy {
        open_concurrency: 16,
        queued_jobs: 1_024,
        queued_jobs_per_window: 1_024,
        unclaimed_results: 1_024,
        unclaimed_result_bytes: 1_024 * MIB,
        result_payload_bytes: 64 * MIB,
        ..JobRuntimePolicy::default()
    };
    // How many held Jobs admission takes before it refuses, for the Open's
    // declared response (a lifecycle Open's, or as large as an
    // engine-backed Query's) and the result pool at its default and maximum.
    let mut admission_matrix = Vec::new();
    for (declared, results, pool_bytes) in [
        (2 * MIB, 64, 64 * MIB),
        (64 * MIB, 64, 64 * MIB),
        (64 * MIB, 1_024, 1_024 * MIB),
    ] {
        let hosted = Hosted::start_configured(
            "epoch-channel-admission",
            JobRuntimePolicy {
                queued_jobs: 1_024,
                queued_jobs_per_window: 1_024,
                unclaimed_results: results,
                unclaimed_result_bytes: pool_bytes,
                result_payload_bytes: 64 * MIB,
                ..JobRuntimePolicy::default()
            },
            Some(u32::try_from(declared).unwrap()),
        );
        let mut admitted = Vec::new();
        let refusal = loop {
            let prepared = hosted.prepare_open(serde_json::json!({"holdMillis": 600_000}));
            match hosted.connection.submit_on_channel(&prepared) {
                Ok(job) => admitted.push(job),
                Err(error) => break format!("{error:?}"),
            }
            assert!(admitted.len() <= 1_024, "admission had no bound");
        };
        admission_matrix.push(serde_json::json!({
            "declared_open_response_bytes": declared,
            "unclaimed_results": results,
            "unclaimed_result_bytes": pool_bytes,
            "admitted": admitted.len(),
            "refusal": refusal,
        }));
        for job in &admitted {
            job.cancel().unwrap();
        }
    }

    let hosted = Hosted::start_with_policy("epoch-channel-pressure", policy.clone());
    let declared_response_bytes = hosted
        .connection
        .operation_declarations()
        .find(|operation| operation.operation_key == "lifecycle.open")
        .unwrap()
        .max_response_bytes as u64;
    let host_result_payload_mib =
        prisena_format_plugin_contract::WorkerJobSettingsV1::default().result_payload_mib;
    let reservation = declared_response_bytes.min(host_result_payload_mib * MIB);
    let channel = hosted.connection.job_channel().unwrap();

    // Admission: held Jobs, each reporting progress every 5 ms, until the
    // Worker refuses one.
    let sampler = ChannelSampler::start(Arc::clone(&channel));
    let traffic = Traffic::start(&hosted);
    let mut held = Vec::new();
    let mut submit_ms = Vec::new();
    let refusal = loop {
        let prepared = hosted
            .prepare_open(serde_json::json!({"holdMillis": 600_000, "progressEveryMillis": 5}));
        let started = Instant::now();
        match hosted.connection.submit_on_channel(&prepared) {
            Ok(job) => {
                submit_ms.push(elapsed_ms(started));
                held.push(job);
            }
            Err(error) => break (format!("{error:?}"), elapsed_ms(started)),
        }
        assert!(held.len() <= 1_024, "admission had no bound");
    };
    let admission = serde_json::json!({
        "admitted": held.len(),
        "refusal": refusal.0,
        "refusal_ack_ms": refusal.1,
        "submit": latency_summary(submit_ms),
        "traffic": traffic.finish(&hosted),
        "host": sampler.finish(),
    });

    // Steady: 16 Jobs run and report progress; rejected submits measure the
    // channel's round trip meanwhile.
    std::thread::sleep(Duration::from_millis(500));
    let sampler = ChannelSampler::start(Arc::clone(&channel));
    let traffic = Traffic::start(&hosted);
    let mut rejected_ms = Vec::new();
    let steady_until = Instant::now() + Duration::from_secs(3);
    while Instant::now() < steady_until {
        let prepared = hosted.prepare_remote_open();
        let started = Instant::now();
        let outcome = hosted.connection.submit_on_channel(&prepared);
        rejected_ms.push(elapsed_ms(started));
        assert_eq!(outcome.err(), Some(WorkerConnectionError::CapacityExceeded));
        std::thread::sleep(Duration::from_millis(10));
    }
    let steady = serde_json::json!({
        "running": policy.open_concurrency,
        "progress_every_ms": 5,
        "rejected_submit": latency_summary(rejected_ms),
        "traffic": traffic.finish(&hosted),
        "host": sampler.finish(),
    });

    // Cancel burst: every admitted Job, from eight threads at once.
    let sampler = ChannelSampler::start(Arc::clone(&channel));
    let traffic = Traffic::start(&hosted);
    let burst = Instant::now();
    let chunk = held.len().div_ceil(THREADS);
    let mut groups = Vec::new();
    while !held.is_empty() {
        let rest = held.split_off(held.len().saturating_sub(chunk));
        groups.push(rest);
    }
    let (cancel_ms, mut held): (Vec<f64>, Vec<HostChannelJob>) = std::thread::scope(|scope| {
        let tasks = groups
            .into_iter()
            .map(|group| {
                scope.spawn(move || {
                    let mut latencies = Vec::new();
                    for job in &group {
                        let started = Instant::now();
                        job.cancel().unwrap();
                        latencies.push(elapsed_ms(started));
                    }
                    (latencies, group)
                })
            })
            .collect::<Vec<_>>();
        let mut latencies = Vec::new();
        let mut jobs = Vec::new();
        for task in tasks {
            let (group_latencies, group) = task.join().unwrap();
            latencies.extend(group_latencies);
            jobs.extend(group);
        }
        (latencies, jobs)
    });
    let calls_done_ms = elapsed_ms(burst);
    for job in &mut held {
        Hosted::wait_for(job, terminal);
    }
    let all_canceled_ms = elapsed_ms(burst);
    let cancel = serde_json::json!({
        "threads": THREADS,
        "jobs": held.len(),
        "cancel": latency_summary(cancel_ms),
        "calls_done_ms": calls_done_ms,
        "all_terminal_ms": all_canceled_ms,
        "traffic": traffic.finish(&hosted),
        "host": sampler.finish(),
    });
    drop(held);

    // Largest declared results: 64 Jobs return the lifecycle Open's
    // declared maximum, so each finalization hashes it under the Worker's
    // state lock. Their own submits, then empty Opens until all finished,
    // measure the round trip meanwhile.
    let finishing = 64;
    let sampler = ChannelSampler::start(Arc::clone(&channel));
    let traffic = Traffic::start(&hosted);
    let started = Instant::now();
    let mut result_submit_ms = Vec::new();
    let mut results = (0..finishing)
        .map(|_| {
            let prepared =
                hosted.prepare_open(serde_json::json!({"resultBytes": declared_response_bytes}));
            let submitted = Instant::now();
            let job = hosted.submit(&prepared);
            result_submit_ms.push(elapsed_ms(submitted));
            job
        })
        .collect::<Vec<_>>();
    let submitted_ms = elapsed_ms(started);
    let mut canary_ms = Vec::new();
    let mut canaries = Vec::new();
    while results
        .iter()
        .any(|job| !job.snapshot().as_ref().is_some_and(terminal))
    {
        let prepared = hosted.prepare_open(serde_json::json!({}));
        let submitted = Instant::now();
        canaries.push(hosted.submit(&prepared));
        canary_ms.push(elapsed_ms(submitted));
        std::thread::sleep(Duration::from_millis(2));
        assert!(started.elapsed() < WAIT * 6, "the results did not finish");
    }
    let finished_ms = elapsed_ms(started);
    let finalization_ms = results
        .iter_mut()
        .map(|job| {
            Hosted::wait_for(job, terminal)
                .worker_timing
                .and_then(|timing| timing.finalization_micros)
                .map_or(f64::NAN, |micros| micros as f64 / 1000.0)
        })
        .collect::<Vec<_>>();
    let largest = serde_json::json!({
        "jobs": finishing,
        "result_bytes": declared_response_bytes,
        "all_submitted_ms": submitted_ms,
        "all_terminal_ms": finished_ms,
        "worker_finalization": latency_summary(finalization_ms),
        "result_submit": latency_summary(result_submit_ms),
        "later_submit": latency_summary(canary_ms),
        "traffic": traffic.finish(&hosted),
        "host": sampler.finish(),
    });

    // Settle burst: half discarded, half released, from eight threads.
    let sampler = ChannelSampler::start(Arc::clone(&channel));
    let traffic = Traffic::start(&hosted);
    results.extend(canaries);
    for job in &mut results {
        Hosted::wait_for(job, terminal);
    }
    let chunk = results.len().div_ceil(THREADS);
    let mut groups = Vec::new();
    while !results.is_empty() {
        let rest = results.split_off(results.len().saturating_sub(chunk));
        groups.push(rest);
    }
    let (discard_ms, release_ms) = std::thread::scope(|scope| {
        let tasks = groups
            .into_iter()
            .map(|group| {
                scope.spawn(move || {
                    let (mut discards, mut releases) = (Vec::new(), Vec::new());
                    for (index, job) in group.into_iter().enumerate() {
                        let reference = job.snapshot().unwrap().result.unwrap();
                        let started = Instant::now();
                        if index % 2 == 0 {
                            job.discard_result(reference).unwrap();
                            discards.push(elapsed_ms(started));
                        } else {
                            job.release().unwrap();
                            releases.push(elapsed_ms(started));
                        }
                    }
                    (discards, releases)
                })
            })
            .collect::<Vec<_>>();
        let (mut discards, mut releases) = (Vec::new(), Vec::new());
        for task in tasks {
            let (group_discards, group_releases) = task.join().unwrap();
            discards.extend(group_discards);
            releases.extend(group_releases);
        }
        (discards, releases)
    });
    let settle = serde_json::json!({
        "threads": THREADS,
        "discard": latency_summary(discard_ms),
        "release": latency_summary(release_ms),
        "traffic": traffic.finish(&hosted),
        "host": sampler.finish(),
    });

    // An artificial Host stall: the channel's state held for 500 ms while
    // 16 Jobs report progress, so its reader can deliver nothing; a submit
    // starts 10 ms in. Only the failure shape of a stalled Host, not
    // WebView back-pressure, which never reaches this reader.
    let mut running =
        (0..16)
            .map(|_| {
                hosted.submit(&hosted.prepare_open(
                    serde_json::json!({"holdMillis": 600_000, "progressEveryMillis": 5}),
                ))
            })
            .collect::<Vec<_>>();
    std::thread::sleep(Duration::from_millis(500));
    // The snapshots delivered so far, read every 10 ms from 100 ms before
    // the stall to 500 ms after it.
    let changes = hosted.connection.job_changes();
    let timeline_start = Instant::now();
    let recorder = std::thread::spawn(move || {
        let mut readings = Vec::new();
        while timeline_start.elapsed() < Duration::from_millis(1_100) {
            readings.push(serde_json::json!([
                elapsed_ms(timeline_start).round(),
                *changes.borrow()
            ]));
            std::thread::sleep(Duration::from_millis(10));
        }
        readings
    });
    std::thread::sleep(Duration::from_millis(100));
    let stalled = Arc::clone(&channel);
    let stall = std::thread::spawn(move || {
        let state = stalled.state.lock().unwrap();
        let held_at = Instant::now();
        std::thread::sleep(Duration::from_millis(500));
        drop(state);
        held_at
    });
    std::thread::sleep(Duration::from_millis(10));
    let prepared = hosted.prepare_remote_open();
    let submitted = Instant::now();
    let remote = hosted.submit(&prepared);
    let stalled_submit_ms = elapsed_ms(submitted);
    let held_at = stall.join().unwrap();
    let timeline = recorder.join().unwrap();
    let stall_record = serde_json::json!({
        "stall_ms": 500,
        "stall_began_ms": held_at.saturating_duration_since(timeline_start).as_secs_f64() * 1000.0,
        "submit_started_after_stall_began_ms": submitted.saturating_duration_since(held_at).as_secs_f64() * 1000.0,
        "submit_ms": stalled_submit_ms,
        "delivered_snapshots_timeline": timeline,
        "connection_live": hosted.connection.is_live(),
        "longer_than_control_timeout": "not run: a request in flight when the reader stalls past the control timeout fails with ControlTimeout and fails the connection (source); the caller waiting for the lock is not timed",
    });
    remote.cancel().unwrap();
    for job in &mut running {
        job.cancel().unwrap();
    }
    for job in &mut running {
        Hosted::wait_for(job, terminal);
    }

    println!(
        "PRISENA_RUNTIME_PROBE {}",
        serde_json::json!({
            "schemaVersion": 1,
            "kind": "job_channel_pressure",
            "worker_policy": {
                "open_concurrency": policy.open_concurrency,
                "queued_jobs": policy.queued_jobs,
                "queued_jobs_per_window": policy.queued_jobs_per_window,
                "unclaimed_results": policy.unclaimed_results,
                "unclaimed_result_bytes": policy.unclaimed_result_bytes,
                "result_payload_bytes": policy.result_payload_bytes,
            },
            "admission_matrix": admission_matrix,
            "reservation": {
                "declared_max_response_bytes": declared_response_bytes,
                "host_job_policy_result_payload_mib": host_result_payload_mib,
                "per_job_bytes": reservation,
                "bound_by_count": policy.unclaimed_results,
                "bound_by_bytes": policy.unclaimed_result_bytes / reservation,
            },
            "admission": admission,
            "steady": steady,
            "cancel_burst": cancel,
            "largest_results": largest,
            "settle_burst": settle,
            "host_stall": stall_record,
            "scope": "Host WorkerConnection + in-process Worker runtime (lifecycle catalog) over Unix-stream gRPC; Ack latency is the caller's call duration (a submit also waits for the Job's first snapshot)",
        })
    );
}

#[test]
fn actual_reap_flag_blocks_new_requests_and_buffered_ack_before_channel_end() {
    use super::{ChannelState, JobChannel};
    use crate::contract::grpc_wire::{
        CallContext, ControlAck, JobAck, JobEvent, JobReference, job_ack, job_event, job_request,
    };
    let runtime = Arc::new(tokio::runtime::Runtime::new().unwrap());
    let (requests, mut delivered) = tokio::sync::mpsc::unbounded_channel();
    let channel = JobChannel {
        runtime,
        requests: super::Requests::Ordinary(requests),
        // This pre-existing private ordinary state-race fixture has no actual
        // Worker connection; it cannot enter raw/native registration at all.
        connection: std::sync::Weak::new(),
        state: Mutex::new(ChannelState::default()),
        retirement_changed: tokio::sync::Notify::new(),
        raw_stream: std::sync::atomic::AtomicU32::new(0),
        actual_reaped: std::sync::atomic::AtomicBool::new(false),
        reader_joined: std::sync::atomic::AtomicBool::new(false),
    };
    let body = || {
        job_request::Body::Release(JobReference {
            job_id: Some("job-actual".into()),
        })
    };
    let pending = channel.request(body(), None).unwrap();
    assert_eq!(delivered.try_recv().unwrap().request, 1);
    // Unit fixture of the private state set only by the native waiter. It is
    // deliberately before end(), while an earlier request/ACK can still race.
    channel.state.lock().unwrap().physically_reaped = true;
    assert!(matches!(
        channel.request(body(), None),
        Err(WorkerConnectionError::WorkerLost)
    ));
    assert!(delivered.try_recv().is_err());
    let event = JobEvent {
        event: Some(job_event::Event::Ack(JobAck {
            request: 1,
            job: Some(JobReference {
                job_id: Some("job-buffered".into()),
            }),
            outcome: Some(job_ack::Outcome::Accepted(ControlAck {
                disposition: AckDisposition::Accepted as i32,
                ..Default::default()
            })),
        })),
    };
    assert_eq!(
        channel.deliver(event, &CallContext::default()),
        Err(WorkerConnectionError::WorkerLost)
    );
    let state = channel.state.lock().unwrap();
    assert_eq!(
        state.pending.len(),
        1,
        "late ACK cannot bind or consume its request"
    );
    assert!(state.jobs.is_empty(), "late ACK cannot publish a Job view");
    drop(state);
    channel.end(WorkerConnectionError::WorkerLost);
    assert!(pending.blocking_recv().is_err());
}

// Drive the actual DONTWAIT descriptor-receive path without the asynchronous
// channel reader selecting stop first. The borrowed test callback pins the
// precise abort-after-entry ordering; it creates no production owner or task.
fn native_drain_fixture() -> (
    WorkerConnection,
    super::JobChannel,
    UnixDatagram,
    super::super::retirement::tests::PendingDebtSpy,
) {
    let connection = super::super::tests::reader_cleanup_test_connection();
    let (host, peer) = UnixDatagram::pair().unwrap();
    connection.attach_descriptor_lane(host);
    let (requests, _received) = tokio::sync::mpsc::unbounded_channel();
    let (retirements, debt) = super::super::retirement::tests::pending_drain_debt_fixture();
    let channel = super::JobChannel {
        runtime: Arc::clone(&connection.inner.runtime),
        requests: super::Requests::Ordinary(requests),
        connection: Arc::downgrade(&connection.inner),
        state: Mutex::new(super::ChannelState {
            retirements,
            ..super::ChannelState::default()
        }),
        retirement_changed: tokio::sync::Notify::new(),
        raw_stream: std::sync::atomic::AtomicU32::new(0),
        actual_reaped: std::sync::atomic::AtomicBool::new(false),
        reader_joined: std::sync::atomic::AtomicBool::new(false),
    };
    (connection, channel, peer, debt)
}
#[test]
fn actual_abort_during_retirement_receive_reports_loss_without_reap_or_credit() {
    let (connection, channel, _peer, debt) = native_drain_fixture();
    assert!(connection.is_live());
    let before_receive = || {
        connection.abort();
        // The SAME existing descriptor FD now returns actual EOF to recvmsg,
        // before the surrounding driver's stop select can run. No new right.
        connection
            .inner
            .descriptors
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .shutdown(std::net::Shutdown::Read)
            .unwrap();
    };
    assert_eq!(
        channel.drain_retirements_inner(&Arc::downgrade(&connection.inner), Some(&before_receive)),
        Err(WorkerConnectionError::WorkerLost)
    );
    let state = channel.state.lock().unwrap();
    assert!(
        !state.physically_reaped,
        "abort/EOF is never sole Worker reap"
    );
    assert!(
        state.retirements.control_wait(),
        "pending original obligations survive loss/refusal"
    );
    debt.assert_untouched();
    assert!(state.jobs.is_empty());
    assert!(state.pending.is_empty());
}
#[test]
fn malformed_retirement_on_live_native_lane_remains_protocol_failure() {
    let (connection, channel, peer, debt) = native_drain_fixture();
    peer.send(&[0x55]).unwrap();
    assert!(connection.is_live());
    assert_eq!(
        channel.drain_retirements(&Arc::downgrade(&connection.inner)),
        Err(WorkerConnectionError::ProtocolFailure)
    );
    let state = channel.state.lock().unwrap();
    assert!(!state.physically_reaped);
    assert!(
        state.retirements.control_wait(),
        "pending original obligations survive loss/refusal"
    );
    debt.assert_untouched();
    assert!(state.jobs.is_empty());
    assert!(state.pending.is_empty());
}
#[test]
fn already_aborted_native_lane_cannot_process_a_late_retirement_packet() {
    let (connection, channel, peer, debt) = native_drain_fixture();
    peer.send(&[0x55]).unwrap();
    connection.abort();
    assert_eq!(
        channel.drain_retirements(&Arc::downgrade(&connection.inner)),
        Err(WorkerConnectionError::WorkerLost)
    );
    let state = channel.state.lock().unwrap();
    assert!(!state.physically_reaped);
    assert!(state.retirements.control_wait());
    debt.assert_untouched();
}

#[test]
fn native_identity_refuses_untrusted_fixture_pid_before_any_base_payment() {
    let hosted = Hosted::start("native-origin-no-trusted-pid");
    let mut owner = super::super::host_native_base::NativeHostBaseOwner::new_non_hdfs(
        hosted.connection.clone(),
    )
    .unwrap();
    assert!(matches!(
        owner.native_connection_control_identity(),
        Err(WorkerConnectionError::FailedPrecondition)
    ));
    assert!(matches!(
        owner.native_connection_control_scope(),
        Err(WorkerConnectionError::FailedPrecondition)
    ));
    drop(hosted);
    assert!(owner.take_after_stop().is_none());
}
#[test]
fn actual_two_channel_origins_and_trusted_pid_mint_one_affine_identity_per_root() {
    // The private in-process test runtime supplies the actual process ID; this
    // exercises source origin/binding order, never a qualified production profile.
    let first = Hosted::start_with_source_policy_and_pid(
        "native-same-numeric-epoch",
        JobRuntimePolicy::default(),
        None,
        None,
        Some(std::process::id()),
    );
    let second = Hosted::start_with_source_policy_and_pid(
        "native-same-numeric-epoch",
        JobRuntimePolicy::default(),
        None,
        None,
        Some(std::process::id()),
    );
    let mut first_owner =
        super::super::host_native_base::NativeHostBaseOwner::new_non_hdfs(first.connection.clone())
            .unwrap();
    let mut second_owner = super::super::host_native_base::NativeHostBaseOwner::new_non_hdfs(
        second.connection.clone(),
    )
    .unwrap();
    assert_eq!(
        first_owner.inner.call_context.connection_epoch,
        second_owner.inner.call_context.connection_epoch
    );
    let first_id = first_owner.native_connection_control_identity().unwrap();
    assert_eq!(
        first_id,
        first_owner.native_connection_control_identity().unwrap()
    );
    let second_id = second_owner.native_connection_control_identity().unwrap();
    assert_ne!(
        first_id, second_id,
        "equal PID/epoch cannot identify another real source connection"
    );
    let labels = first_owner.native_connection_generation_labels().unwrap();
    assert_ne!(labels.0, [0; 32]);
    assert_ne!(labels.1, [0; 32]);
    assert_ne!(labels.0, labels.1);
    assert_eq!(
        first_owner
            .inner
            .control_connector
            .supplied
            .load(Ordering::Acquire),
        1
    );
    assert_eq!(
        first_owner
            .inner
            .bulk_connector
            .supplied
            .load(Ordering::Acquire),
        1
    );
    first_owner
        .inner
        .control_connector
        .supplied
        .store(2, Ordering::Release);
    assert!(matches!(
        first_owner.native_connection_control_identity(),
        Err(WorkerConnectionError::PermissionDenied)
    ));
    first_owner
        .inner
        .control_connector
        .supplied
        .store(1, Ordering::Release);
    drop(first);
    drop(second);
    assert!(first_owner.take_after_stop().is_none());
    assert!(second_owner.take_after_stop().is_none());
}

#[test]
fn real_terminal_push_between_cancel_observation_and_enqueue_is_local_noop() {
    let hosted = Hosted::start("terminal-cancel-race");
    let prepared = hosted.prepare_open(serde_json::json!({"terminalGate":true,"fail":"badFile"}));
    let job = hosted.submit(&prepared);
    assert!(!job.settled());
    let before = job.channel.state.lock().unwrap().next_request;
    let reached = AtomicBool::new(false);
    let barrier = || {
        reached.store(true, Ordering::Release);
        hosted.adapter.terminal_gate.store(true, Ordering::Release);
        let deadline = Instant::now() + WAIT;
        while !job.settled() {
            assert!(
                Instant::now() < deadline,
                "real pushed terminal did not reach SAME watch"
            );
            std::thread::yield_now();
        }
    };
    assert_eq!(
        job.cancel_inner(Some(&barrier)).unwrap(),
        AckDisposition::AlreadyApplied
    );
    assert!(reached.load(Ordering::Acquire));
    assert_eq!(
        job.channel.state.lock().unwrap().next_request,
        before,
        "terminal-known cancel must not enqueue unknown control"
    );
    assert_eq!(job.cancel().unwrap(), AckDisposition::AlreadyApplied);
    drop(job);
    assert_eq!(
        hosted
            .connection
            .inner
            .job_channel
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .state
            .lock()
            .unwrap()
            .next_request,
        before,
        "ordinary settled Drop keeps old no-Release behavior"
    );
    assert!(hosted.connection.is_live());
}
