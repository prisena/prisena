use std::collections::BTreeSet;
use std::fs::File;
use std::io;
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use prisena_core::{
    FormatOperationAuthority, FormatOperationDisposition, FormatOperationTarget,
    FormatOutputTransaction, FormatWorkerRegistry, PrivateFormatPayload, ProcessWorkbenchRuntime,
    SelectedHostErrorCode, Workbench, default_operation_budget,
};
use prisena_format_plugin_contract::{
    AccountingAxisV1, ArtifactIdentity, CandidateAuditV1, OperationFailureCodeV1,
    OperationFailureV1, OperationGrantKindV1, OperationOwnerV1, PlatformIdentity, Sha256Digest,
    lifecycle_test_operation_catalog_v1, managed_operation_protocol_policy_v1,
    operation_accounting_sha256,
};
use prisena_format_plugin_host::{HelperPort, WorkerConnection, WorkerConnectionConfig};
use prisena_format_worker_runtime::{
    AdapterOutcome, FormatWorkerAdapter, OperationContext, RuntimeError, WorkerRuntime,
    WorkerRuntimeConfig,
};
use serde::Deserialize;

const WORKER_GROUP: &str = "lifecycle.worker";

struct TestCohort {
    connection: Arc<WorkerConnection>,
    runtime: Mutex<Option<thread::JoinHandle<Result<(), RuntimeError>>>>,
    process: Arc<ProcessWorkbenchRuntime>,
}

impl TestCohort {
    fn start() -> Self {
        let (host_control, worker_control) = UnixStream::pair().unwrap();
        let (host_data, worker_data) = UnixStream::pair().unwrap();
        let platform = PlatformIdentity {
            operating_system: std::env::consts::OS.into(),
            architecture: std::env::consts::ARCH.into(),
        };
        let catalog = lifecycle_test_operation_catalog_v1(&platform);
        let artifact = ArtifactIdentity {
            manifest_sha256: Sha256Digest("a".repeat(64)),
            content_sha256: Sha256Digest("b".repeat(64)),
        };
        let policy = managed_operation_protocol_policy_v1();
        let runtime = WorkerRuntime::new(
            worker_control,
            worker_data,
            WorkerRuntimeConfig {
                operation_contract: catalog.operation_contract.clone(),
                operation_catalog: catalog.clone(),
                artifact: artifact.clone(),
                launch_nonce: "lifecycle-launch".into(),
                process_epoch: "lifecycle-epoch".into(),
                connection_epoch: 41,
                policy,
            },
            Arc::new(LifecycleAdapter::default()),
        )
        .unwrap();
        let runtime = thread::spawn(move || runtime.run());
        let connection = Arc::new(
            WorkerConnection::connect(
                host_control,
                host_data,
                WorkerConnectionConfig {
                    operation_contract: catalog.operation_contract.clone(),
                    operation_catalog: catalog,
                    artifact,
                    launch_nonce: "lifecycle-launch".into(),
                    process_epoch: "lifecycle-epoch".into(),
                    connection_epoch: 41,
                    selected_function_ids: BTreeSet::from(["parquet.recognize".into()]),
                    policy,
                },
            )
            .unwrap(),
        );
        let workers = Arc::new(FormatWorkerRegistry::default());
        workers
            .register_connection(WORKER_GROUP.into(), Arc::clone(&connection))
            .unwrap();
        Self {
            connection,
            runtime: Mutex::new(Some(runtime)),
            process: Arc::new(ProcessWorkbenchRuntime::new(workers)),
        }
    }

    fn workbench(&self, window: &str) -> Arc<Workbench> {
        Arc::new(self.process.create_workbench(window).unwrap())
    }

    fn shutdown_clean(&self) {
        self.process.shutdown();
        self.connection.shutdown().unwrap();
        assert_eq!(
            self.runtime.lock().unwrap().take().unwrap().join().unwrap(),
            Ok(())
        );
    }

    fn reap_lost(&self) {
        let result = self.runtime.lock().unwrap().take().unwrap().join().unwrap();
        assert!(matches!(
            result,
            Err(RuntimeError::WorkerLost | RuntimeError::TransportFailure)
        ));
    }
}

impl Drop for TestCohort {
    fn drop(&mut self) {
        self.connection.abort();
        if let Ok(mut runtime) = self.runtime.lock()
            && let Some(runtime) = runtime.take()
        {
            let _ = runtime.join();
        }
    }
}

#[derive(Default)]
struct LifecycleAdapter {
    next_candidate: AtomicU64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Request {
    #[serde(rename = "mode")]
    _mode: String,
    delay_millis: u64,
    value: String,
}

impl FormatWorkerAdapter for LifecycleAdapter {
    fn invoke(
        &self,
        operation_key: &str,
        _owner: &OperationOwnerV1,
        request: &[u8],
        context: &OperationContext,
    ) -> Result<AdapterOutcome, OperationFailureV1> {
        let request: Request = serde_json::from_slice(request)
            .map_err(|_| failure(OperationFailureCodeV1::PrivateSchemaMismatch, "request"))?;
        wait_for(request.delay_millis, context)?;
        match operation_key {
            "lifecycle.open" => {
                let grant = context.grant_id(OperationGrantKindV1::LocalFileRead)?;
                let bytes = context.read_local_file(grant, 0, 64)?;
                let retained = bytes.len().max(1) as u64;
                let reservation = context.reserve(AccountingAxisV1::RetainedBytes, retained)?;
                context.settle(&reservation, retained)?;
                let accounting = context.accounting_snapshot()?;
                let sequence = self.next_candidate.fetch_add(1, Ordering::Relaxed) + 1;
                Ok(AdapterOutcome::PreparedCandidate {
                    response: request.value.into_bytes(),
                    audit: CandidateAuditV1 {
                        candidate_id: format!("candidate-{sequence}"),
                        current_arena_bytes: retained.to_string(),
                        whole_subject_bytes: retained.to_string(),
                        accounting_sha256: operation_accounting_sha256(&accounting),
                    },
                    subject: Arc::new(bytes),
                })
            }
            "lifecycle.project" => Ok(AdapterOutcome::Result(
                context
                    .subject::<Vec<u8>>()
                    .ok_or_else(|| failure(OperationFailureCodeV1::OwnerMismatch, "subject"))?
                    .clone(),
            )),
            "lifecycle.logical-preview" | "lifecycle.query" => {
                let mut response = context
                    .subject::<Vec<u8>>()
                    .ok_or_else(|| failure(OperationFailureCodeV1::OwnerMismatch, "subject"))?
                    .clone();
                let grant = context.grant_id(OperationGrantKindV1::LocalFileRead)?;
                response.extend(context.read_local_file(grant, 0, 1)?);
                response.extend(request.value.as_bytes());
                Ok(AdapterOutcome::Result(response))
            }
            "lifecycle.generate" => {
                let output = context.grant_id(OperationGrantKindV1::OutputTransaction)?;
                let helper = context.grant_id(OperationGrantKindV1::Helper)?;
                let generated =
                    context.invoke_helper(helper, "lifecycle.helper", request.value.as_bytes())?;
                context.check_cancelled()?;
                context.write_output(output, "part-00000.bin", &generated)?;
                Ok(AdapterOutcome::Result(generated))
            }
            _ => Err(failure(
                OperationFailureCodeV1::UnknownOperation,
                "operation",
            )),
        }
    }
}

fn wait_for(delay_millis: u64, context: &OperationContext) -> Result<(), OperationFailureV1> {
    let deadline = Instant::now() + Duration::from_millis(delay_millis);
    while Instant::now() < deadline {
        context.check_cancelled()?;
        thread::sleep(Duration::from_millis(2));
    }
    Ok(())
}

fn failure(code: OperationFailureCodeV1, subject: &str) -> OperationFailureV1 {
    OperationFailureV1 {
        code,
        subject: subject.into(),
    }
}

struct EchoHelper {
    revoked: AtomicBool,
    fail: bool,
}

impl EchoHelper {
    fn working() -> Arc<Self> {
        Arc::new(Self {
            revoked: AtomicBool::new(false),
            fail: false,
        })
    }

    fn failing() -> Arc<Self> {
        Arc::new(Self {
            revoked: AtomicBool::new(false),
            fail: true,
        })
    }
}

impl HelperPort for EchoHelper {
    fn invoke(&self, request: &[u8]) -> io::Result<Vec<u8>> {
        if self.fail || self.revoked.load(Ordering::Acquire) {
            Err(io::Error::other("test helper failed"))
        } else {
            let mut result = b"helper:".to_vec();
            result.extend(request);
            Ok(result)
        }
    }

    fn revoke(&self) {
        self.revoked.store(true, Ordering::Release);
    }
}

fn request(mode: &str, delay_millis: u64, value: &str) -> PrivateFormatPayload {
    PrivateFormatPayload::new(
        serde_json::to_vec(&serde_json::json!({
            "mode": mode,
            "delayMillis": delay_millis,
            "value": value,
        }))
        .unwrap(),
    )
    .unwrap()
}

fn open_authority(source: &tempfile::NamedTempFile) -> FormatOperationAuthority {
    FormatOperationAuthority::default()
        .with_local_file(File::open(source.path()).unwrap())
        .unwrap()
}

fn accept_open(workbench: &Workbench, source: &tempfile::NamedTempFile) -> String {
    workbench
        .accept_open(
            WORKER_GROUP,
            default_operation_budget(),
            open_authority(source),
        )
        .unwrap()
}

fn open_and_commit(workbench: &Workbench, source: &tempfile::NamedTempFile, value: &str) -> String {
    let opening = accept_open(workbench, source);
    workbench
        .dispatch_operation(
            "lifecycle.open",
            &FormatOperationTarget::Opening {
                open_request_id: opening.clone(),
            },
            request("normal", 0, value),
        )
        .unwrap();
    workbench.commit_open(&opening).unwrap().session_id
}

fn wait_until(mut predicate: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(2);
    while !predicate() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(2));
    }
    assert!(predicate(), "condition did not become true before deadline");
}

#[test]
fn multi_window_publication_cancellation_arbitration_and_shutdown_are_correlated() {
    let cohort = TestCohort::start();
    let first = cohort.workbench("window-a");
    let second = cohort.workbench("window-b");
    let third = cohort.workbench("window-c");
    let source_a = tempfile::NamedTempFile::new().unwrap();
    let source_b = tempfile::NamedTempFile::new().unwrap();
    let source_c = tempfile::NamedTempFile::new().unwrap();
    for (source, bytes) in [
        (&source_a, b"source-a".as_slice()),
        (&source_b, b"source-b".as_slice()),
        (&source_c, b"source-c".as_slice()),
    ] {
        std::fs::write(source.path(), bytes).unwrap();
    }
    let open_a = accept_open(&first, &source_a);
    let open_b = accept_open(&second, &source_b);
    let open_c = accept_open(&third, &source_c);

    let first_call = {
        let first = Arc::clone(&first);
        let opening = open_a.clone();
        thread::spawn(move || {
            first.dispatch_operation(
                "lifecycle.open",
                &FormatOperationTarget::Opening {
                    open_request_id: opening,
                },
                request("normal", 250, "open-a"),
            )
        })
    };
    wait_until(|| cohort.process.lifecycle_snapshot().active_opens == 1);
    let second_call = {
        let second = Arc::clone(&second);
        let opening = open_b.clone();
        thread::spawn(move || {
            second.dispatch_operation(
                "lifecycle.open",
                &FormatOperationTarget::Opening {
                    open_request_id: opening,
                },
                request("normal", 120, "open-b"),
            )
        })
    };
    wait_until(|| cohort.process.lifecycle_snapshot().active_opens == 2);
    let third_call = {
        let third = Arc::clone(&third);
        let opening = open_c.clone();
        thread::spawn(move || {
            third.dispatch_operation(
                "lifecycle.open",
                &FormatOperationTarget::Opening {
                    open_request_id: opening,
                },
                request("normal", 0, "open-c"),
            )
        })
    };
    wait_until(|| cohort.process.lifecycle_snapshot().queued_opens == 1);
    assert!(first.abort_open(&open_a).unwrap());
    assert_eq!(
        first_call.join().unwrap().unwrap_err().code,
        SelectedHostErrorCode::OperationCancelled
    );
    assert_eq!(
        second_call.join().unwrap().unwrap().disposition,
        FormatOperationDisposition::Prepared
    );
    assert_eq!(
        third_call.join().unwrap().unwrap().disposition,
        FormatOperationDisposition::Prepared
    );
    let session_b = second.commit_open(&open_b).unwrap().session_id;
    let session_c = third.commit_open(&open_c).unwrap().session_id;
    assert_eq!(second.ownership_snapshot().sessions, 1);
    assert_eq!(third.ownership_snapshot().sessions, 1);

    second.shutdown().unwrap();
    let projected = third
        .dispatch_operation(
            "lifecycle.project",
            &FormatOperationTarget::Session {
                session_id: session_c.clone(),
            },
            request("normal", 0, "project"),
        )
        .unwrap();
    assert_eq!(projected.private_payload.unwrap().as_bytes(), b"source-c");
    assert!(second.ownership_snapshot().closed);
    assert_eq!(second.ownership_snapshot().sessions, 0);

    let session_a = open_and_commit(&first, &source_a, "replacement-a");
    let query = {
        let third = Arc::clone(&third);
        let session = session_c.clone();
        thread::spawn(move || {
            third.dispatch_operation(
                "lifecycle.query",
                &FormatOperationTarget::Session {
                    session_id: session,
                },
                request("normal", 120, "query"),
            )
        })
    };
    wait_until(|| cohort.process.lifecycle_snapshot().execution_active);
    let preview_started = Instant::now();
    let preview = first
        .dispatch_operation(
            "lifecycle.logical-preview",
            &FormatOperationTarget::Session {
                session_id: session_a.clone(),
            },
            request("normal", 0, "preview"),
        )
        .unwrap();
    assert!(preview_started.elapsed() >= Duration::from_millis(80));
    assert_eq!(preview.disposition, FormatOperationDisposition::Complete);
    let query = query.join().unwrap().unwrap();
    assert_eq!(query.disposition, FormatOperationDisposition::RunPublished);

    let output_a = tempfile::tempdir().unwrap();
    let output_b = tempfile::tempdir().unwrap();
    let generation =
        |workbench: &Workbench, output: &tempfile::TempDir, helper: Arc<EchoHelper>| {
            workbench
                .accept_generation(
                    WORKER_GROUP,
                    default_operation_budget(),
                    FormatOperationAuthority::default()
                        .with_output(File::open(output.path()).unwrap())
                        .unwrap()
                        .with_helper("lifecycle.helper".into(), helper)
                        .unwrap(),
                )
                .unwrap()
        };
    let generation_a = generation(&first, &output_a, EchoHelper::working());
    let generation_b = generation(&third, &output_b, EchoHelper::working());
    let generating = {
        let first = Arc::clone(&first);
        let generation = generation_a.clone();
        thread::spawn(move || {
            first.dispatch_operation(
                "lifecycle.generate",
                &FormatOperationTarget::Generation {
                    generation_id: generation,
                },
                request("normal", 120, "one"),
            )
        })
    };
    wait_until(|| cohort.process.lifecycle_snapshot().generation_active);
    let second_started = Instant::now();
    third
        .dispatch_operation(
            "lifecycle.generate",
            &FormatOperationTarget::Generation {
                generation_id: generation_b.clone(),
            },
            request("normal", 0, "two"),
        )
        .unwrap();
    assert!(second_started.elapsed() >= Duration::from_millis(80));
    generating.join().unwrap().unwrap();
    first.close_generation(&generation_a).unwrap();
    third.close_generation(&generation_b).unwrap();

    assert!(first.close_session(&session_a).unwrap());
    assert!(third.close_session(&session_c).unwrap());
    assert!(!third.close_session(&session_b).unwrap());
    first.shutdown().unwrap();
    third.shutdown().unwrap();
    assert_eq!(cohort.process.lifecycle_snapshot().windows, 0);
    assert_eq!(first.ownership_snapshot().in_flight_operations, 0);
    assert_eq!(third.ownership_snapshot().in_flight_operations, 0);
    cohort.shutdown_clean();
}

#[test]
fn helper_failure_no_replace_and_worker_loss_preserve_only_delivered_run() {
    let cohort = TestCohort::start();
    let workbench = cohort.workbench("window-loss");
    let source = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(source.path(), b"retained").unwrap();
    let session = open_and_commit(&workbench, &source, "open");
    let run = workbench
        .dispatch_operation(
            "lifecycle.query",
            &FormatOperationTarget::Session {
                session_id: session.clone(),
            },
            request("normal", 0, "run"),
        )
        .unwrap()
        .run_id
        .unwrap();

    let output_parent = tempfile::tempdir().unwrap();
    let failed =
        FormatOutputTransaction::create(output_parent.path(), "failed-output", "generation-failed")
            .unwrap();
    let failed_staging = failed.staging_path().to_path_buf();
    let generation = workbench
        .accept_generation(
            WORKER_GROUP,
            default_operation_budget(),
            failed
                .authority()
                .unwrap()
                .with_helper("lifecycle.helper".into(), EchoHelper::failing())
                .unwrap(),
        )
        .unwrap();
    assert_eq!(
        workbench
            .dispatch_operation(
                "lifecycle.generate",
                &FormatOperationTarget::Generation {
                    generation_id: generation.clone(),
                },
                request("normal", 0, "fail"),
            )
            .unwrap_err()
            .code,
        SelectedHostErrorCode::WorkerFailure
    );
    workbench.close_generation(&generation).unwrap();
    failed.cancel().unwrap();
    assert!(!failed_staging.exists());
    assert!(!output_parent.path().join("failed-output").exists());

    std::fs::create_dir(output_parent.path().join("existing-output")).unwrap();
    let conflict = FormatOutputTransaction::create(
        output_parent.path(),
        "existing-output",
        "generation-conflict",
    )
    .unwrap();
    std::fs::write(conflict.staging_path().join("part.bin"), b"new").unwrap();
    assert_eq!(
        conflict.publish().unwrap_err().code,
        SelectedHostErrorCode::OutputConflict
    );

    cohort.connection.abort();
    wait_until(|| !cohort.connection.is_live());
    assert!(workbench.run(&run).unwrap().is_some());
    assert_eq!(
        workbench
            .dispatch_operation(
                "lifecycle.project",
                &FormatOperationTarget::Session {
                    session_id: session.clone(),
                },
                request("normal", 0, "stale"),
            )
            .unwrap_err()
            .code,
        SelectedHostErrorCode::WorkerEpochFailed
    );
    assert!(workbench.close_session(&session).unwrap());
    assert!(workbench.run(&run).unwrap().is_some());
    assert!(workbench.discard_run(&run).unwrap());
    workbench.shutdown().unwrap();
    assert_eq!(workbench.ownership_snapshot().sessions, 0);
    assert_eq!(cohort.process.lifecycle_snapshot().windows, 0);
    cohort.reap_lost();
}
