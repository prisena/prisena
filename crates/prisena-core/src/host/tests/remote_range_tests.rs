use super::*;
use prisena_storage_access::{
    Backend, BackendFuture, DirectoryBatch, EntryStat, IoContext, ListRequest, ReadRangeRequest,
    RemoteLocator, StatRequest, StorageFailure, StorageSessionKey, loopback::LoopbackBackend,
};
use std::sync::atomic::{AtomicBool, AtomicUsize};
use tokio::sync::Notify;

#[derive(Default)]
struct Probe {
    stats: AtomicUsize,
    reads: AtomicUsize,
    active_reads: AtomicUsize,
    pause_stat: AtomicUsize,
    waiting_stat: AtomicBool,
    allow_stat: Notify,
    pause_read: AtomicBool,
    allow_read: Notify,
    fail_stat: Mutex<Option<(usize, StorageFailure)>>,
    fail_read: Mutex<Option<StorageFailure>>,
}

struct InFlightRead<'a>(&'a AtomicUsize);

impl Drop for InFlightRead<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

struct ProbedLoopback {
    inner: LoopbackBackend,
    probe: Arc<Probe>,
}

impl Backend for ProbedLoopback {
    fn list(&self, request: ListRequest, io: IoContext) -> BackendFuture<'_, DirectoryBatch> {
        self.inner.list(request, io)
    }

    fn stat(&self, request: StatRequest, io: IoContext) -> BackendFuture<'_, EntryStat> {
        Box::pin(async move {
            let index = self.probe.stats.fetch_add(1, Ordering::AcqRel) + 1;
            if index == self.probe.pause_stat.load(Ordering::Acquire) {
                self.probe.waiting_stat.store(true, Ordering::Release);
                self.probe.allow_stat.notified().await;
            }
            if let Some((_, failure)) = self
                .probe
                .fail_stat
                .lock()
                .unwrap()
                .as_ref()
                .filter(|(at, _)| *at == index)
            {
                return Err(failure.clone());
            }
            self.inner.stat(request, io).await
        })
    }

    fn read_range(&self, request: ReadRangeRequest, io: IoContext) -> BackendFuture<'_, Box<[u8]>> {
        Box::pin(async move {
            self.probe.reads.fetch_add(1, Ordering::AcqRel);
            self.probe.active_reads.fetch_add(1, Ordering::AcqRel);
            let _read = InFlightRead(&self.probe.active_reads);
            if self.probe.pause_read.load(Ordering::Acquire) {
                self.probe.allow_read.notified().await;
            }
            if let Some(failure) = self.probe.fail_read.lock().unwrap().as_ref() {
                return Err(failure.clone());
            }
            self.inner.read_range(request, io).await
        })
    }
}

struct Harness {
    workbench: Workbench,
    process: Arc<ProcessWorkbenchRuntime>,
    connection: Arc<WorkerConnection>,
    worker: Option<JoinHandle<Result<(), GrpcRuntimeError>>>,
    probe: Arc<Probe>,
    _root: tempfile::TempDir,
    path: PathBuf,
    key: StorageSessionKey,
}

impl Harness {
    fn new() -> Self {
        let platform = PlatformIdentity {
            operating_system: std::env::consts::OS.into(),
            architecture: std::env::consts::ARCH.into(),
        };
        let mut catalog = lifecycle_test_operation_catalog_v1(&platform);
        for operation in &mut catalog.operations {
            if matches!(
                operation.class,
                OperationClassV1::Open
                    | OperationClassV1::LiveRead
                    | OperationClassV1::EngineExecution
            ) {
                operation.required_authority.push(
                    prisena_format_plugin_contract::OperationAuthorityKindV1::RemoteRangeRead,
                );
            }
        }
        let (connection, worker) =
            connected_worker_with_catalog("test.range.worker", "worker-range", 1, catalog);
        let registry = Arc::new(FormatWorkerRegistry::default());
        registry
            .register_connection(
                "test.range.worker".into(),
                "entry-range".into(),
                "epoch-range".into(),
                connection.clone(),
            )
            .unwrap();
        let process = Arc::new(ProcessWorkbenchRuntime::new(registry));
        let workbench = process.create_workbench("range-window").unwrap();
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("source.parquet");
        fs::write(&path, b"data").unwrap();
        let probe = Arc::new(Probe::default());
        Self {
            workbench,
            process,
            connection,
            worker: Some(worker),
            probe,
            _root: root,
            path,
            key: StorageSessionKey {
                connection_id: "fixture-connection".into(),
                connection_revision: "fixture-revision".into(),
                credential_binding: "fixture-binding".into(),
                trust_epoch: 1,
            },
        }
    }

    fn selection(&self) -> RemoteRangeSelection {
        let root = File::open(self._root.path()).unwrap();
        let probe = self.probe.clone();
        RemoteRangeSelection {
            session_key: self.key.clone(),
            resolve_session: Box::new(move |storage, key| {
                let root = root.try_clone().map_err(|_| StorageFailure::Internal)?;
                storage.session(key.clone(), || ProbedLoopback {
                    inner: LoopbackBackend::new(root),
                    probe: probe.clone(),
                })
            }),
            locator: RemoteLocator::relative("source.parquet".into()).unwrap(),
            picked_file: None,
            protocol: "loopback".into(),
            source_name: "source.parquet".into(),
            source_path: "loopback:///source.parquet".into(),
            #[cfg(feature = "s3")]
            s3_credential_source: None,
        }
    }

    fn open(&self, policy: FrozenHostJobPolicy) -> String {
        let id = "remote-open";
        self.workbench
            .accept_remote_range_source("lifecycle.open", id, self.selection())
            .unwrap();
        self.workbench
            .submit_job(
                "lifecycle.open",
                &FormatJobTarget::Opening {
                    open_request_id: id.into(),
                },
                PrivateFormatPayload::new(b"{}".to_vec()).unwrap(),
                policy,
            )
            .unwrap()
    }

    fn attach_open(&self) -> String {
        let job = self.open(frozen_policy());
        let reference = wait_for_result(&self.workbench, &job);
        self.workbench.fetch_result(&job).unwrap().unwrap();
        self.workbench
            .accept_decoded_result(&job, reference)
            .unwrap()
            .attachment
            .unwrap()
            .session_handle
    }

    fn failure(&self, job: &str, code: &str, subject: &str) {
        wait_for_job_state(&self.workbench, job, JobState::Failed);
        let snapshot = self.workbench.poll_job(job).unwrap().unwrap();
        let failure = snapshot.failure.unwrap();
        assert_eq!(failure.code.as_deref(), Some(code));
        assert_eq!(failure.subject.as_deref(), Some(subject));
        assert!(snapshot.result.is_none());
        assert!(self.workbench.fetch_result(job).unwrap().is_none());
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        self.workbench.fence();
        let _ = self.workbench.shutdown();
        let _ = self.connection.shutdown();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn until(mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !condition() {
        assert!(Instant::now() < deadline, "range test stalled");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn a_remote_display_location_cannot_supply_uri_credentials() {
    let harness = Harness::new();
    let refused = harness
        .workbench
        .accept_remote_range_source(
            "lifecycle.open",
            "untrusted-display",
            RemoteRangeSelection {
                source_path: "loopback://user:password@localhost/source.parquet".into(),
                ..harness.selection()
            },
        )
        .unwrap_err();
    assert_eq!(
        refused.operation_failure.unwrap().code,
        "sourceProtocolError"
    );
    assert_eq!(harness.probe.stats.load(Ordering::Acquire), 0);
}

#[test]
fn range_supply_waits_for_start_observation_and_can_publish_open() {
    let harness = Harness::new();
    harness.probe.pause_stat.store(1, Ordering::Release);
    let job = harness.open(frozen_policy());
    until(|| harness.probe.waiting_stat.load(Ordering::Acquire));
    let readiness = harness.workbench.poll_job(&job).unwrap().unwrap();
    assert_eq!(readiness.state, JobState::AwaitingCredentials as i32);
    assert!(readiness.credential_request.is_some());
    assert_eq!(harness.probe.reads.load(Ordering::Acquire), 0);
    assert!(harness.workbench.fetch_result(&job).unwrap().is_none());

    harness.probe.allow_stat.notify_one();
    let reference = wait_for_result(&harness.workbench, &job);
    assert_eq!(harness.probe.stats.load(Ordering::Acquire), 2);
    assert_eq!(harness.probe.reads.load(Ordering::Acquire), 1);
    harness.workbench.fetch_result(&job).unwrap().unwrap();
    assert!(
        harness
            .workbench
            .accept_decoded_result(&job, reference)
            .unwrap()
            .attachment
            .is_some()
    );
}

#[cfg(feature = "development-loopback")]
#[test]
fn start_observation_refuses_a_replacement_after_native_file_acceptance() {
    let harness = Harness::new();
    let path = harness.path.canonicalize().unwrap();
    let picked = File::open(&path).unwrap();
    let selection = crate::loopback_range_selection(&path, &picked).unwrap();
    harness
        .workbench
        .accept_remote_range_source("lifecycle.open", "picked-open", selection)
        .unwrap();
    drop(picked);
    fs::rename(&harness.path, harness.path.with_extension("old")).unwrap();
    fs::write(&harness.path, b"data").unwrap();
    let job = harness
        .workbench
        .submit_job(
            "lifecycle.open",
            &FormatJobTarget::Opening {
                open_request_id: "picked-open".into(),
            },
            PrivateFormatPayload::new(b"{}".to_vec()).unwrap(),
            frozen_policy(),
        )
        .unwrap();
    harness.failure(&job, "sourceChanged", "revision");
    assert!(harness.connection.is_live());
}

#[test]
fn final_witness_runs_before_publish_and_mismatch_discards_open() {
    let harness = Harness::new();
    harness.probe.pause_stat.store(2, Ordering::Release);
    let job = harness.open(frozen_policy());
    until(|| harness.probe.waiting_stat.load(Ordering::Acquire));
    let reading = harness.workbench.poll_job(&job).unwrap().unwrap();
    assert_eq!(reading.state, JobState::Running as i32);
    assert!(reading.result.is_none());
    assert!(harness.workbench.fetch_result(&job).unwrap().is_none());
    fs::write(&harness.path, b"replacement file").unwrap();
    harness.probe.allow_stat.notify_one();

    harness.failure(&job, "sourceChanged", "revision");
    wait_for_session_release(&harness.connection, "worker-session-reused");
}

#[test]
fn failed_final_observation_fences_query_results_and_evidence() {
    let harness = Harness::new();
    let session = harness.attach_open();
    *harness.probe.fail_stat.lock().unwrap() = Some((4, StorageFailure::PermissionDenied));
    let job = harness
        .workbench
        .submit_session_query(
            "parquet.query",
            &session,
            PrivateFormatPayload::new(b"{}".to_vec()).unwrap(),
            frozen_policy(),
        )
        .unwrap();
    harness.failure(&job, "sourcePermissionDenied", "source");
    let refusal = harness.workbench.fetch_evidence_chunk(&job, 0).unwrap_err();
    assert_eq!(
        refusal.operation_failure.unwrap().code,
        "sourcePermissionDenied"
    );
}

#[test]
fn range_cancel_drains_an_actual_outstanding_read() {
    let harness = Harness::new();
    harness.probe.pause_read.store(true, Ordering::Release);
    let job = harness.open(frozen_policy());
    until(|| harness.probe.active_reads.load(Ordering::Acquire) == 1);
    assert_eq!(
        harness.workbench.cancel_job(&job).unwrap(),
        AckDisposition::Fenced
    );
    wait_for_job_state(&harness.workbench, &job, JobState::Canceled);
    assert_eq!(harness.probe.active_reads.load(Ordering::Acquire), 0);
    assert!(harness.workbench.fetch_result(&job).unwrap().is_none());
}

#[test]
fn pre_supply_deadline_fails_the_job_without_a_range_read() {
    let harness = Harness::new();
    harness.probe.pause_stat.store(1, Ordering::Release);
    let policy = FrozenHostJobPolicy::new(
        0,
        WorkerJobSettingsV1 {
            credential_wait_seconds: 2,
            ..Default::default()
        },
        WorkerOpenReadPolicyV1::default(),
    )
    .unwrap();
    let job = harness.open(policy);
    until(|| harness.probe.waiting_stat.load(Ordering::Acquire));
    harness.failure(&job, "readDeadlineExceeded", "source");
    assert_eq!(harness.probe.reads.load(Ordering::Acquire), 0);
}

#[test]
fn late_cancel_preserves_an_already_verified_result() {
    let harness = Harness::new();
    let job = harness.open(frozen_policy());
    let reference = wait_for_result(&harness.workbench, &job);
    assert_eq!(
        harness.workbench.cancel_job(&job).unwrap(),
        AckDisposition::AlreadyApplied
    );
    assert_eq!(
        harness.workbench.poll_job(&job).unwrap().unwrap().result,
        Some(reference)
    );
    assert!(harness.workbench.fetch_result(&job).unwrap().is_some());
}

#[test]
fn trust_and_revocation_stop_live_reads_and_publish_a_host_failure() {
    for (fence, code) in [
        (RemoteRangeFence::Revoked, "connectionRevisionRevoked"),
        (RemoteRangeFence::TrustChanged, "sourceTrustChanged"),
    ] {
        let harness = Harness::new();
        harness.probe.pause_read.store(true, Ordering::Release);
        let job = harness.open(frozen_policy());
        until(|| harness.probe.active_reads.load(Ordering::Acquire) == 1);
        harness
            .process
            .fence_remote_range_session(&harness.key, fence)
            .unwrap();
        harness.failure(&job, code, "source");
        assert_eq!(harness.probe.active_reads.load(Ordering::Acquire), 0);
    }
}

#[test]
fn host_only_range_failures_take_priority_over_the_worker_snapshot() {
    use prisena_storage_access::{
        AuthenticationMethod, NegotiatedProtection, Protection, UnsupportedSource,
    };
    for (failure, expected, subject) in [
        (
            StorageFailure::Unauthorized {
                method_mismatch: true,
            },
            "sourceAuthenticationFailed",
            "authentication-method",
        ),
        (
            StorageFailure::UnsupportedSource(UnsupportedSource::ErasureCoded),
            "unsupportedSource",
            "erasure-coded",
        ),
        (
            StorageFailure::ProtectionInsufficient(Some(NegotiatedProtection {
                authentication: AuthenticationMethod::Simple,
                responding_name_node: None,
                service_principal: None,
                ticket_encryption_type: None,
                name_node: Protection::None,
                data_node: Some(Protection::None),
                data_node_cipher: None,
            })),
            "sourceProtectionInsufficient",
            "protection",
        ),
    ] {
        let harness = Harness::new();
        *harness.probe.fail_read.lock().unwrap() = Some(failure);
        let job = harness.open(frozen_policy());
        harness.failure(&job, expected, subject);
        assert_eq!(harness.probe.active_reads.load(Ordering::Acquire), 0);
    }
}

#[test]
fn worker_query_failure_can_keep_its_evidence_after_range_cleanup() {
    let harness = Harness::new();
    let session = harness.attach_open();
    let job = evidence_query(&harness.workbench, &session, "fail");
    wait_for_job_state(&harness.workbench, &job, JobState::Failed);
    let result = harness.workbench.fetch_result(&job).unwrap().unwrap();
    assert!(result.private_result.is_empty());
    assert!(result.reference.evidence_segment.is_some());
    assert!(
        harness
            .workbench
            .fetch_evidence_chunk(&job, 0)
            .unwrap()
            .is_some()
    );
    assert_eq!(harness.probe.active_reads.load(Ordering::Acquire), 0);
}

#[test]
fn a_replacement_storage_session_keeps_the_inspection_sessions_original_key() {
    let harness = Harness::new();
    let inspection = harness.attach_open();
    let storage = harness.process.storage_access().unwrap();
    let selection = harness.selection();
    let first = (selection.resolve_session)(&storage, &harness.key).unwrap();
    storage.drain_session(first);

    let job = evidence_query(&harness.workbench, &inspection, "succeed");
    wait_for_result(&harness.workbench, &job);
    let replacement = (selection.resolve_session)(&storage, &harness.key).unwrap();
    assert_ne!(replacement, first);
    assert_eq!(storage.session_key(replacement).unwrap(), harness.key);
    assert_eq!(harness.probe.stats.load(Ordering::Acquire), 4);
    assert_eq!(harness.probe.reads.load(Ordering::Acquire), 2);
}

#[test]
fn a_hard_fence_replaces_unclaimed_worker_failure_evidence_with_a_host_terminal() {
    let harness = Harness::new();
    let inspection = harness.attach_open();
    let job = evidence_query(&harness.workbench, &inspection, "fail");
    let reference = wait_for_result(&harness.workbench, &job);
    assert!(reference.evidence_segment.is_some());

    harness
        .process
        .fence_remote_range_session(&harness.key, RemoteRangeFence::TrustChanged)
        .unwrap();
    until(|| {
        harness
            .workbench
            .poll_job(&job)
            .unwrap()
            .and_then(|snapshot| snapshot.failure)
            .and_then(|failure| failure.code)
            .as_deref()
            == Some("sourceTrustChanged")
    });
    harness.failure(&job, "sourceTrustChanged", "source");
    assert!(harness.connection.is_live());
}

#[test]
fn a_cached_remote_result_is_fenced_when_its_worker_epoch_is_lost() {
    let harness = Harness::new();
    let job = harness.open(frozen_policy());
    wait_for_result(&harness.workbench, &job);
    assert!(harness.workbench.fetch_result(&job).unwrap().is_some());
    harness.connection.abort();
    let refusal = harness.workbench.fetch_result(&job).unwrap_err();
    assert_eq!(refusal.code, SelectedHostErrorCode::InvalidAuthority);
    assert_eq!(refusal.subject, "worker-epoch");
}

#[test]
fn revoked_remote_results_cannot_use_the_local_receipt_fallback_on_worker_loss() {
    let harness = Harness::new();
    let inspection = harness.attach_open();
    let job = evidence_query(&harness.workbench, &inspection, "succeed");
    wait_for_result(&harness.workbench, &job);
    harness.workbench.fetch_result(&job).unwrap().unwrap();
    harness.workbench.validate_fetched_result(&job).unwrap();

    harness
        .process
        .fence_remote_range_session(&harness.key, RemoteRangeFence::Revoked)
        .unwrap();
    harness.connection.abort();
    let refusal = harness.workbench.settle_job_result(&job, true).unwrap_err();
    assert_eq!(
        refusal.operation_failure.unwrap().code,
        "connectionRevisionRevoked"
    );
}

#[test]
fn a_range_attachment_receipt_rechecks_the_current_authority() {
    let harness = Harness::new();
    let job = harness.open(frozen_policy());
    let reference = wait_for_result(&harness.workbench, &job);
    harness.workbench.fetch_result(&job).unwrap().unwrap();
    let attachment = harness
        .workbench
        .accept_decoded_result(&job, reference)
        .unwrap();
    assert!(attachment.attachment.is_some());
    assert_eq!(
        harness.workbench.settle_job_result(&job, true).unwrap(),
        attachment
    );

    harness
        .process
        .fence_remote_range_session(&harness.key, RemoteRangeFence::Revoked)
        .unwrap();
    let refusal = harness.workbench.settle_job_result(&job, true).unwrap_err();
    assert_eq!(
        refusal.operation_failure.unwrap().code,
        "connectionRevisionRevoked"
    );
    assert!(harness.connection.is_live());
}

#[test]
fn lost_worker_stops_the_storage_scope() {
    let harness = Harness::new();
    harness.probe.pause_read.store(true, Ordering::Release);
    let job = harness.open(frozen_policy());
    until(|| harness.probe.active_reads.load(Ordering::Acquire) == 1);
    harness.connection.abort();
    until(|| harness.probe.active_reads.load(Ordering::Acquire) == 0);
    assert!(harness.workbench.poll_job(&job).is_err());
}

#[test]
fn later_jobs_cannot_read_after_an_observed_revision_change() {
    let harness = Harness::new();
    let session = harness.attach_open();
    fs::write(&harness.path, b"changed file").unwrap();
    let query = || {
        harness.workbench.submit_session_query(
            "parquet.query",
            &session,
            PrivateFormatPayload::new(b"{}".to_vec()).unwrap(),
            frozen_policy(),
        )
    };
    let job = query().unwrap();
    harness.failure(&job, "sourceChanged", "revision");
    assert_eq!(harness.probe.reads.load(Ordering::Acquire), 1);
    assert_eq!(
        query().unwrap_err().operation_failure.unwrap().code,
        "sourceChanged"
    );
}

#[test]
fn a_confirmed_file_type_change_closes_live_range_authority() {
    for changed in [
        StorageFailure::NotFile,
        StorageFailure::UnsupportedSource(prisena_storage_access::UnsupportedSource::Symlink),
    ] {
        let harness = Harness::new();
        let session = harness.attach_open();
        *harness.probe.fail_stat.lock().unwrap() = Some((3, changed));
        let query = || {
            harness.workbench.submit_session_query(
                "parquet.query",
                &session,
                PrivateFormatPayload::new(b"{}".to_vec()).unwrap(),
                frozen_policy(),
            )
        };
        let job = query().unwrap();
        harness.failure(&job, "sourceChanged", "revision");
        assert_eq!(
            query().unwrap_err().operation_failure.unwrap().code,
            "sourceChanged"
        );
        assert_eq!(harness.probe.stats.load(Ordering::Acquire), 3);
        assert_eq!(harness.probe.reads.load(Ordering::Acquire), 1);
    }
}

#[test]
fn an_under_construction_refusal_permits_checking_the_original_witness_later() {
    let harness = Harness::new();
    let session = harness.attach_open();
    *harness.probe.fail_stat.lock().unwrap() = Some((
        3,
        StorageFailure::UnsupportedSource(
            prisena_storage_access::UnsupportedSource::UnderConstruction,
        ),
    ));
    let query = || {
        harness.workbench.submit_session_query(
            "parquet.query",
            &session,
            PrivateFormatPayload::new(b"{}".to_vec()).unwrap(),
            frozen_policy(),
        )
    };
    let refused = query().unwrap();
    harness.failure(&refused, "unsupportedSource", "under-construction");
    let later = query().unwrap();
    wait_for_result(&harness.workbench, &later);
    assert_eq!(harness.probe.stats.load(Ordering::Acquire), 5);
    assert_eq!(harness.probe.reads.load(Ordering::Acquire), 2);
}
