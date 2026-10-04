//! The Job channel end to end (ADR-0168), through the public API: a Host
//! `WorkerConnection` submits and steers Jobs on one ordered `RunJobs`
//! stream, and the common Worker runtime pushes their snapshots. The Worker
//! serves the lifecycle catalog in-process over connected Unix streams, as a
//! started plugin process is; only process spawning and the startup Hello
//! are skipped.

use std::os::fd::AsFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::net::{UnixDatagram, UnixStream};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::contract::grpc_wire::{
    AckDisposition, AwsRegionalEndpoint, ConnectionDefaultRegion, CredentialAvailability,
    CredentialKind, CredentialMaterial, JobState, LocalSourceAuthority, LocalSourceForm, OwnerKind,
    OwnerReference, RemoteAddressing, RemoteEndpoint, RemoteRegionBinding, RemoteSelectionKind,
    RemoteSourceAuthority, RemoteTransportSecurity, ResultDisposition, SourceAuthority,
    SubmissionSnapshot, SupplyCredentialsRequest, remote_endpoint, remote_region_binding,
    source_authority,
};
use crate::contract::{
    PlatformIdentity, lifecycle_test_operation_catalog_v1, managed_operation_protocol_policy_v1,
};
use crate::{
    HostChannelJob, HostJobRequest, MAX_UNRETIRED_SUBMISSIONS, PreparedHostJob, WorkerConnection,
    WorkerConnectionConfig, WorkerConnectionError,
};
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterResult, FormatWorkerAdapter, GrpcRuntimeError,
    GrpcWorkerRuntime, GrpcWorkerRuntimeConfig, JobExecutionContext, JobRuntimePolicy,
    RetainedProjectionRequest,
};

const WAIT: Duration = Duration::from_secs(10);

/// Opens follow their private request: `{"holdMillis": n}` holds, checking
/// cancellation, before succeeding; `{"fail": code}` fails. Each reports
/// progress, publishes a fresh Session and records when it returned; the
/// adapter counts the holds it saw canceled.
#[derive(Default)]
struct ChannelAdapter {
    next_session: AtomicU64,
    returned: Mutex<Option<Instant>>,
    canceled: AtomicU64,
    released_sessions: Mutex<Vec<String>>,
}

impl FormatWorkerAdapter for ChannelAdapter {
    fn execute(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        let request =
            serde_json::from_slice::<serde_json::Value>(&job.private_request).unwrap_or_default();
        context.report_progress("capture", 1, Some(2));
        if let Some(code) = request["fail"].as_str() {
            return Err(AdapterFailure::new(code, "source"));
        }
        let deadline =
            Instant::now() + Duration::from_millis(request["holdMillis"].as_u64().unwrap_or(0));
        while Instant::now() < deadline {
            context.check_cancelled().inspect_err(|_| {
                self.canceled.fetch_add(1, Ordering::Relaxed);
            })?;
            std::thread::sleep(Duration::from_millis(1));
        }
        let session = self.next_session.fetch_add(1, Ordering::Relaxed);
        *self.returned.lock().unwrap() = Some(Instant::now());
        Ok(AdapterResult {
            private_result: br#"{"opened":true}"#.to_vec(),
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

/// The lifecycle Worker served in-process and connected to a Host.
struct Hosted {
    connection: WorkerConnection,
    adapter: Arc<ChannelAdapter>,
    runtime: Option<JoinHandle<Result<(), GrpcRuntimeError>>>,
    next_open: AtomicU64,
}

impl Hosted {
    fn start(epoch: &str) -> Self {
        let catalog = lifecycle_test_operation_catalog_v1(&PlatformIdentity {
            operating_system: std::env::consts::OS.into(),
            architecture: std::env::consts::ARCH.into(),
        });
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
            JobRuntimePolicy::default(),
            Arc::clone(&adapter) as Arc<dyn FormatWorkerAdapter>,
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
                unretired_submissions: MAX_UNRETIRED_SUBMISSIONS,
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
        let ticket = self.connection.deliver_descriptor(file.as_fd()).unwrap();
        self.prepare(
            payload,
            source_authority::Scope::Local(LocalSourceAuthority {
                form: LocalSourceForm::StandaloneFile as i32,
                canonical_path: path.as_os_str().as_bytes().to_vec(),
                canonical_metadata_path: Vec::new(),
                descriptor_ticket: Some(ticket),
            }),
        )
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

    fn submit(&self, prepared: &PreparedHostJob) -> HostChannelJob {
        self.connection.submit_on_channel(prepared).unwrap()
    }

    /// Wait until the Worker reports `job` reaching `reached`.
    fn wait_for(
        job: &mut HostChannelJob,
        reached: impl Fn(&SubmissionSnapshot) -> bool,
    ) -> SubmissionSnapshot {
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

fn state(snapshot: &SubmissionSnapshot) -> JobState {
    JobState::try_from(snapshot.state).unwrap()
}

fn terminal(snapshot: &SubmissionSnapshot) -> bool {
    matches!(
        state(snapshot),
        JobState::Succeeded | JobState::Failed | JobState::Canceled
    )
}

#[test]
fn a_channel_job_pushes_its_result_and_settles_when_the_result_is_claimed() {
    let hosted = Hosted::start("epoch-channel-claim");
    let mut job = hosted.submit(&hosted.prepare_open(serde_json::json!({"holdMillis": 30})));
    let finished = Hosted::wait_for(&mut job, terminal);
    assert_eq!(state(&finished), JobState::Succeeded, "{finished:?}");
    assert_eq!(finished.submission, None, "a channel Job has no submission");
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
    // A grant whose descriptor never arrived.
    let mut prepared_without_descriptor = hosted.prepare(
        serde_json::json!({}),
        source_authority::Scope::Local(LocalSourceAuthority {
            form: LocalSourceForm::StandaloneFile as i32,
            canonical_path: b"/nonexistent".to_vec(),
            canonical_metadata_path: Vec::new(),
            descriptor_ticket: Some("0".repeat(32)),
        }),
    );
    assert_eq!(
        hosted
            .connection
            .submit_on_channel(&prepared_without_descriptor)
            .err(),
        Some(WorkerConnectionError::FailedPrecondition)
    );
    // The same Job again is refused again, not deduplicated.
    assert_eq!(
        hosted
            .connection
            .submit_on_channel(&prepared_without_descriptor)
            .err(),
        Some(WorkerConnectionError::FailedPrecondition)
    );
    prepared_without_descriptor = hosted.prepare_open(serde_json::json!({"fail": "badFile"}));
    let mut failed = hosted.submit(&prepared_without_descriptor);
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
fn a_job_submitted_by_call_is_not_the_channels() {
    let hosted = Hosted::start("epoch-channel-foreign");
    let prepared = hosted.prepare_open(serde_json::json!({"holdMillis": 20_000}));
    let submitted = hosted.connection.submit_prepared(&prepared).unwrap();
    let job = submitted.job.unwrap();
    // A channel Job's request may name only that Job, so a SubmitJob Job is
    // steered by its own calls.
    assert_eq!(
        hosted
            .connection
            .cancel_job(None, Some(job.clone()))
            .unwrap(),
        AckDisposition::Fenced
    );
    let deadline = Instant::now() + WAIT;
    loop {
        let polled = hosted.connection.poll_jobs(vec![job.clone()]).unwrap();
        if polled.jobs.first().is_some_and(|snapshot| {
            snapshot.submission.is_some() && state(snapshot) == JobState::Canceled
        }) {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the SubmitJob Job was not canceled"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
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

/// The channel against polling at the Host's watch interval: how long after
/// the adapter returns the Host observes the finished Job, and the control
/// lane bytes one Job costs from submission to its discarded result.
/// `scripts/probe-plugin-runtime.py --stages channel` runs it with
/// `PRISENA_TRACE_PLUGIN_PERF` set, which turns on wire counting.
#[test]
#[ignore = "actual in-process timing; use scripts/probe-plugin-runtime.py"]
fn runtime_probe_job_channel_observation() {
    // The interval at which the shell's Job event hub polls (job_events.rs).
    const POLL_INTERVAL: Duration = Duration::from_millis(150);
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
            for transport in ["channel", "poll"] {
                *hosted.adapter.returned.lock().unwrap() = None;
                let prepared = hosted.prepare_open(serde_json::json!({"holdMillis": hold_ms}));
                let before = control_bytes(&hosted);
                let observed = if transport == "channel" {
                    let mut job = hosted.submit(&prepared);
                    let finished = Hosted::wait_for(&mut job, terminal);
                    let observed = Instant::now();
                    job.discard_result(finished.result.unwrap()).unwrap();
                    Hosted::wait_for(&mut job, |snapshot| {
                        snapshot.result_disposition == ResultDisposition::Discarded as i32
                    });
                    observed
                } else {
                    let job = hosted
                        .connection
                        .submit_prepared(&prepared)
                        .unwrap()
                        .job
                        .unwrap();
                    loop {
                        let polled = hosted.connection.poll_jobs(vec![job.clone()]).unwrap();
                        if let Some(finished) = polled.jobs.into_iter().find(terminal) {
                            let observed = Instant::now();
                            hosted
                                .connection
                                .discard_result(finished.result.unwrap())
                                .unwrap();
                            break observed;
                        }
                        std::thread::sleep(POLL_INTERVAL);
                    }
                };
                let returned = hosted.adapter.returned.lock().unwrap().unwrap();
                samples.push(serde_json::json!({
                    "transport": transport,
                    "requested_hold_ms": hold_ms,
                    "round": round,
                    "adapter_return_to_observation_ms":
                        observed.duration_since(returned).as_secs_f64() * 1000.0,
                    "control_bytes": control_bytes(&hosted) - before,
                }));
            }
        }
    }
    println!(
        "PRISENA_RUNTIME_PROBE {}",
        serde_json::json!({
            "schemaVersion": 1,
            "kind": "job_channel",
            "poll_interval_ms": POLL_INTERVAL.as_millis() as u64,
            "samples": samples,
        })
    );
}
