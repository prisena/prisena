use std::collections::BTreeSet;
use std::fs::File;
use std::io;
use std::os::unix::fs::symlink;
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use prisena_format_plugin_contract::{
    AccountingAxisV1, ArtifactIdentity, CandidateAuditV1, OPERATION_CATALOG_SCHEMA_V1,
    OperationBudgetV1, OperationCatalogV1, OperationClassV1, OperationConnectV1,
    OperationControlMessageV1, OperationDeclarationV1, OperationFailureCodeV1, OperationFailureV1,
    OperationFrameHeaderV1, OperationFrameKindV1, OperationFrameLaneV1, OperationGrantKindV1,
    OperationOwnerV1, PlatformIdentity, Sha256Digest, managed_operation_contract_identity_v1,
    managed_operation_protocol_policy_v1, operation_accounting_sha256, operation_catalog_sha256,
    read_operation_frame, write_operation_frame,
};
use prisena_format_plugin_host::{
    HelperPort, HostGrant, HostOperationRequest, RemoteSourcePort, WorkerConnection,
    WorkerConnectionConfig, WorkerConnectionError,
};
use prisena_format_worker_runtime::{
    AdapterOutcome, FormatWorkerAdapter, OperationContext, RuntimeError, WorkerRuntime,
    WorkerRuntimeConfig,
};
use serde::{Deserialize, Serialize};

const FUNCTION_ID: &str = "parquet.open";

fn digest(byte: char) -> Sha256Digest {
    Sha256Digest(byte.to_string().repeat(64))
}

fn artifact() -> ArtifactIdentity {
    ArtifactIdentity {
        manifest_sha256: digest('a'),
        content_sha256: digest('b'),
    }
}

fn platform() -> PlatformIdentity {
    PlatformIdentity {
        operating_system: std::env::consts::OS.into(),
        architecture: std::env::consts::ARCH.into(),
    }
}

fn declaration(
    key: &str,
    class: OperationClassV1,
    grants: &[OperationGrantKindV1],
    cancellable: bool,
) -> OperationDeclarationV1 {
    OperationDeclarationV1 {
        operation_key: key.into(),
        function_id: FUNCTION_ID.into(),
        class,
        request_schema_sha256: digest('1'),
        response_schema_sha256: digest('2'),
        max_request_bytes: 64 * 1024,
        max_response_bytes: 1024 * 1024,
        cancellable,
        requires_execution_permit: class == OperationClassV1::EngineExecution,
        required_grants: grants.to_vec(),
    }
}

fn catalog() -> OperationCatalogV1 {
    OperationCatalogV1 {
        schema_version: OPERATION_CATALOG_SCHEMA_V1.into(),
        operation_contract: managed_operation_contract_identity_v1(&platform()),
        operations: vec![
            declaration(
                "test.echo",
                OperationClassV1::RetainedProjection,
                &[],
                false,
            ),
            declaration(
                "test.local-read",
                OperationClassV1::LiveRead,
                &[OperationGrantKindV1::LocalFileRead],
                true,
            ),
            declaration(
                "test.directory-read",
                OperationClassV1::LiveRead,
                &[OperationGrantKindV1::LocalDirectoryRead],
                true,
            ),
            declaration(
                "test.remote-read",
                OperationClassV1::LiveRead,
                &[OperationGrantKindV1::RemoteRead],
                true,
            ),
            declaration(
                "test.generate",
                OperationClassV1::Generation,
                &[
                    OperationGrantKindV1::OutputTransaction,
                    OperationGrantKindV1::Helper,
                ],
                true,
            ),
            declaration(
                "test.cancel",
                OperationClassV1::RetainedProjection,
                &[],
                true,
            ),
            declaration(
                "test.timeout",
                OperationClassV1::RetainedProjection,
                &[],
                true,
            ),
            declaration(
                "test.delay",
                OperationClassV1::RetainedProjection,
                &[],
                true,
            ),
            declaration(
                "test.progress",
                OperationClassV1::RetainedProjection,
                &[],
                true,
            ),
            declaration(
                "test.large-result",
                OperationClassV1::RetainedProjection,
                &[],
                true,
            ),
            declaration(
                "test.candidate",
                OperationClassV1::Open,
                &[OperationGrantKindV1::LocalFileRead],
                true,
            ),
        ],
    }
}

fn connected(
    catalog: OperationCatalogV1,
) -> (
    WorkerConnection,
    thread::JoinHandle<Result<(), RuntimeError>>,
) {
    let (host_control, worker_control) = UnixStream::pair().unwrap();
    let (host_data, worker_data) = UnixStream::pair().unwrap();
    let operation_contract = catalog.operation_contract.clone();
    let policy = managed_operation_protocol_policy_v1();
    let runtime = WorkerRuntime::new(
        worker_control,
        worker_data,
        WorkerRuntimeConfig {
            operation_contract: operation_contract.clone(),
            operation_catalog: catalog.clone(),
            artifact: artifact(),
            launch_nonce: "launch-1".into(),
            process_epoch: "epoch-1".into(),
            connection_epoch: 1,
            policy,
        },
        Arc::new(TestAdapter::default()),
    )
    .unwrap();
    let runtime_thread = thread::spawn(move || runtime.run());
    let connection = WorkerConnection::connect(
        host_control,
        host_data,
        WorkerConnectionConfig {
            operation_contract,
            operation_catalog: catalog,
            artifact: artifact(),
            launch_nonce: "launch-1".into(),
            process_epoch: "epoch-1".into(),
            connection_epoch: 1,
            selected_function_ids: BTreeSet::from([FUNCTION_ID.into()]),
            policy,
        },
    )
    .unwrap();
    let source = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(source.path(), b"bootstrap-subject").unwrap();
    let candidate = connection
        .call(request(
            "test.candidate",
            opening_owner(),
            b"{}".to_vec(),
            vec![HostGrant::LocalFileRead(File::open(source.path()).unwrap())],
        ))
        .unwrap();
    connection
        .commit_candidate(
            candidate.operation_id,
            candidate.candidate.as_ref().unwrap(),
            "bootstrap-claim",
            "session-1",
        )
        .unwrap();
    (connection, runtime_thread)
}

fn budget() -> OperationBudgetV1 {
    OperationBudgetV1 {
        source_bytes: (1024 * 1024_u64).to_string(),
        working_bytes: (1024 * 1024_u64).to_string(),
        retained_bytes: (1024 * 1024_u64).to_string(),
        output_bytes: (1024 * 1024_u64).to_string(),
        host_requests: 32,
    }
}

fn request(
    operation_key: &str,
    owner: OperationOwnerV1,
    private_request: Vec<u8>,
    grants: Vec<HostGrant>,
) -> HostOperationRequest {
    HostOperationRequest {
        operation_key: operation_key.into(),
        owner,
        private_request,
        budget: budget(),
        grants,
        deadline: Duration::from_secs(2),
    }
}

fn session_owner() -> OperationOwnerV1 {
    OperationOwnerV1::Session {
        window_id: "window-1".into(),
        session_id: "session-1".into(),
    }
}

fn opening_owner() -> OperationOwnerV1 {
    OperationOwnerV1::Opening {
        window_id: "window-1".into(),
        open_request_id: "open-1".into(),
    }
}

fn generation_owner() -> OperationOwnerV1 {
    OperationOwnerV1::Generation {
        window_id: "window-1".into(),
        generation_id: "generation-1".into(),
    }
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct EchoPayload {
    value: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DirectoryPayload {
    relative_path: String,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DelayPayload {
    value: String,
    delay_millis: u64,
}

#[derive(Default)]
struct TestAdapter {
    next_candidate: AtomicUsize,
}

impl FormatWorkerAdapter for TestAdapter {
    fn invoke(
        &self,
        operation_key: &str,
        _owner: &OperationOwnerV1,
        request: &[u8],
        context: &OperationContext,
    ) -> Result<AdapterOutcome, OperationFailureV1> {
        match operation_key {
            "test.echo" => {
                let payload: EchoPayload = serde_json::from_slice(request).map_err(|_| {
                    operation_failure(OperationFailureCodeV1::PrivateSchemaMismatch)
                })?;
                Ok(AdapterOutcome::Result(
                    serde_json::to_vec(&payload).unwrap(),
                ))
            }
            "test.local-read" => {
                let grant = context.grant_id(OperationGrantKindV1::LocalFileRead)?;
                Ok(AdapterOutcome::Result(
                    context.read_local_file(grant, 0, 64)?,
                ))
            }
            "test.directory-read" => {
                let payload: DirectoryPayload = serde_json::from_slice(request).map_err(|_| {
                    operation_failure(OperationFailureCodeV1::PrivateSchemaMismatch)
                })?;
                let grant = context.grant_id(OperationGrantKindV1::LocalDirectoryRead)?;
                Ok(AdapterOutcome::Result(context.read_directory_file(
                    grant,
                    &payload.relative_path,
                    0,
                    64,
                )?))
            }
            "test.remote-read" => {
                let grant = context.grant_id(OperationGrantKindV1::RemoteRead)?;
                let mut bytes = context.read_remote(grant, 1, 4)?;
                bytes.extend(context.list_remote(grant, "data/", 4)?.join(",").as_bytes());
                Ok(AdapterOutcome::Result(bytes))
            }
            "test.generate" => {
                let output = context.grant_id(OperationGrantKindV1::OutputTransaction)?;
                let helper = context.grant_id(OperationGrantKindV1::Helper)?;
                let reservation = context.reserve(AccountingAxisV1::WorkingBytes, 32)?;
                context.write_output(output, "part-00000.bin", b"published")?;
                let response = context.invoke_helper(helper, "helper.test", b"ping")?;
                context.settle(&reservation, 16)?;
                Ok(AdapterOutcome::Result(response))
            }
            "test.cancel" => loop {
                context.check_cancelled()?;
                thread::sleep(Duration::from_millis(2));
            },
            "test.timeout" => {
                thread::sleep(Duration::from_millis(100));
                Ok(AdapterOutcome::Result(b"late".to_vec()))
            }
            "test.delay" => {
                let payload: DelayPayload = serde_json::from_slice(request).map_err(|_| {
                    operation_failure(OperationFailureCodeV1::PrivateSchemaMismatch)
                })?;
                thread::sleep(Duration::from_millis(payload.delay_millis));
                Ok(AdapterOutcome::Result(payload.value.into_bytes()))
            }
            "test.progress" => {
                context.report_progress("capture", 1, Some(3))?;
                context.report_progress("capture", 2, Some(3))?;
                context.report_progress("capture", 3, Some(3))?;
                Ok(AdapterOutcome::Result(b"done".to_vec()))
            }
            "test.large-result" => Ok(AdapterOutcome::Result(vec![7; 1024 * 1024])),
            "test.candidate" => {
                let grant = context.grant_id(OperationGrantKindV1::LocalFileRead)?;
                let bytes = context.read_local_file(grant, 0, 64)?;
                let reservation = context.reserve(AccountingAxisV1::RetainedBytes, 16)?;
                context.settle(&reservation, 16)?;
                let accounting = context.accounting_snapshot()?;
                let candidate = self.next_candidate.fetch_add(1, Ordering::Relaxed) + 1;
                Ok(AdapterOutcome::PreparedCandidate {
                    response: bytes,
                    audit: CandidateAuditV1 {
                        candidate_id: format!("candidate-{candidate}"),
                        current_arena_bytes: "8".into(),
                        whole_subject_bytes: "16".into(),
                        accounting_sha256: operation_accounting_sha256(&accounting),
                    },
                    subject: Arc::new("private-subject".to_owned()),
                })
            }
            _ => Err(operation_failure(OperationFailureCodeV1::UnknownOperation)),
        }
    }
}

fn operation_failure(code: OperationFailureCodeV1) -> OperationFailureV1 {
    OperationFailureV1 {
        code,
        subject: "test".into(),
    }
}

struct TestRemote {
    bytes: Vec<u8>,
    calls: AtomicUsize,
    revocations: AtomicUsize,
    delay: Duration,
}

impl RemoteSourcePort for TestRemote {
    fn read_range(&self, offset: u64, length: u32) -> io::Result<Vec<u8>> {
        self.calls.fetch_add(1, Ordering::Release);
        if !self.delay.is_zero() {
            thread::sleep(self.delay);
        }
        let start = offset as usize;
        let end = start.saturating_add(length as usize).min(self.bytes.len());
        Ok(self.bytes[start..end].to_vec())
    }

    fn list(&self, prefix: &str, limit: u16) -> io::Result<Vec<String>> {
        Ok(["a", "b"]
            .into_iter()
            .take(usize::from(limit))
            .map(|entry| format!("{prefix}{entry}"))
            .collect())
    }

    fn revoke(&self) {
        self.revocations.fetch_add(1, Ordering::Release);
    }
}

struct TestHelper;

impl HelperPort for TestHelper {
    fn invoke(&self, request: &[u8]) -> io::Result<Vec<u8>> {
        let mut response = b"helper:".to_vec();
        response.extend_from_slice(request);
        Ok(response)
    }

    fn revoke(&self) {}
}

#[test]
fn private_schema_dispatch_local_directory_remote_and_generation_ports_are_bounded() {
    let (connection, runtime) = connected(catalog());

    assert_eq!(
        connection
            .call(request(
                "test.missing",
                session_owner(),
                b"{}".to_vec(),
                Vec::new(),
            ))
            .unwrap_err()
            .code,
        OperationFailureCodeV1::UnknownOperation
    );
    assert_eq!(
        connection
            .call(request(
                "test.echo",
                opening_owner(),
                b"{}".to_vec(),
                Vec::new(),
            ))
            .unwrap_err()
            .code,
        OperationFailureCodeV1::OwnerMismatch
    );
    assert_eq!(
        connection
            .call(request(
                "test.echo",
                OperationOwnerV1::Session {
                    window_id: "window-1".into(),
                    session_id: "unknown-session".into(),
                },
                br#"{"value":"forged"}"#.to_vec(),
                Vec::new(),
            ))
            .unwrap_err()
            .code,
        OperationFailureCodeV1::OwnerMismatch
    );
    assert_eq!(
        connection
            .call(request(
                "test.echo",
                session_owner(),
                vec![0; 64 * 1024 + 1],
                Vec::new(),
            ))
            .unwrap_err()
            .code,
        OperationFailureCodeV1::ResourceExhausted
    );

    let echo = connection
        .call(request(
            "test.echo",
            session_owner(),
            serde_json::to_vec(&EchoPayload {
                value: "hello".into(),
            })
            .unwrap(),
            Vec::new(),
        ))
        .unwrap();
    assert_eq!(
        serde_json::from_slice::<EchoPayload>(&echo.private_response)
            .unwrap()
            .value,
        "hello"
    );
    let mut progress = Vec::new();
    let progressed = connection
        .begin_call(request(
            "test.progress",
            session_owner(),
            b"{}".to_vec(),
            Vec::new(),
        ))
        .unwrap()
        .wait_with_progress(|update| progress.push(update))
        .unwrap();
    assert_eq!(progressed.private_response, b"done");
    assert_eq!(progress.len(), 2);
    assert_eq!(progress[0].completed, "1");
    assert_eq!(progress[1].completed, "3");
    let schema_failure = connection
        .call(request(
            "test.echo",
            session_owner(),
            br#"{"value":"hello","extra":true}"#.to_vec(),
            Vec::new(),
        ))
        .unwrap_err();
    assert_eq!(
        schema_failure.code,
        OperationFailureCodeV1::PrivateSchemaMismatch
    );

    let source = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(source.path(), b"local-source").unwrap();
    let local = connection
        .call(request(
            "test.local-read",
            session_owner(),
            b"{}".to_vec(),
            vec![HostGrant::LocalFileRead(File::open(source.path()).unwrap())],
        ))
        .unwrap();
    assert_eq!(local.private_response, b"local-source");
    assert_eq!(local.accounting.source_completed_bytes, "12");

    let directory = tempfile::tempdir().unwrap();
    std::fs::create_dir(directory.path().join("nested")).unwrap();
    std::fs::write(directory.path().join("nested/data.bin"), b"directory").unwrap();
    let directory_result = connection
        .call(request(
            "test.directory-read",
            session_owner(),
            serde_json::to_vec(&serde_json::json!({"relativePath":"nested/data.bin"})).unwrap(),
            vec![HostGrant::LocalDirectoryRead {
                directory: File::open(directory.path()).unwrap(),
                allowed_files: BTreeSet::from(["nested/data.bin".into()]),
            }],
        ))
        .unwrap();
    assert_eq!(directory_result.private_response, b"directory");
    symlink("data.bin", directory.path().join("nested/link.bin")).unwrap();
    let linked = connection
        .call(request(
            "test.directory-read",
            session_owner(),
            serde_json::to_vec(&serde_json::json!({"relativePath":"nested/link.bin"})).unwrap(),
            vec![HostGrant::LocalDirectoryRead {
                directory: File::open(directory.path()).unwrap(),
                allowed_files: BTreeSet::from(["nested/link.bin".into()]),
            }],
        ))
        .unwrap_err();
    assert_eq!(linked.code, OperationFailureCodeV1::SourceRejected);

    let remote = Arc::new(TestRemote {
        bytes: b"remote-source".to_vec(),
        calls: AtomicUsize::new(0),
        revocations: AtomicUsize::new(0),
        delay: Duration::ZERO,
    });
    let remote_result = connection
        .call(request(
            "test.remote-read",
            session_owner(),
            b"{}".to_vec(),
            vec![HostGrant::RemoteRead(remote)],
        ))
        .unwrap();
    assert_eq!(remote_result.private_response, b"emotdata/a,data/b");

    let output = tempfile::tempdir().unwrap();
    let generated = connection
        .call(request(
            "test.generate",
            generation_owner(),
            b"{}".to_vec(),
            vec![
                HostGrant::OutputTransaction(File::open(output.path()).unwrap()),
                HostGrant::Helper {
                    helper_id: "helper.test".into(),
                    port: Arc::new(TestHelper),
                },
            ],
        ))
        .unwrap();
    assert_eq!(generated.private_response, b"helper:ping");
    assert_eq!(
        std::fs::read(output.path().join("part-00000.bin")).unwrap(),
        b"published"
    );
    assert_eq!(generated.accounting.output_completed_bytes, "9");
    assert_eq!(generated.accounting.open_reservations, 0);

    let rejected_output = tempfile::tempdir().unwrap();
    let mut over_budget = request(
        "test.generate",
        generation_owner(),
        b"{}".to_vec(),
        vec![
            HostGrant::OutputTransaction(File::open(rejected_output.path()).unwrap()),
            HostGrant::Helper {
                helper_id: "helper.test".into(),
                port: Arc::new(TestHelper),
            },
        ],
    );
    over_budget.budget.output_bytes = "1".into();
    assert_eq!(
        connection.call(over_budget).unwrap_err().code,
        OperationFailureCodeV1::AccountingRejected
    );
    assert_eq!(
        std::fs::read_dir(rejected_output.path()).unwrap().count(),
        0
    );

    let rejected = connection
        .call(request(
            "test.echo",
            session_owner(),
            br#"{"value":"x"}"#.to_vec(),
            vec![HostGrant::OutputTransaction(
                File::open(output.path()).unwrap(),
            )],
        ))
        .unwrap_err();
    assert_eq!(rejected.code, OperationFailureCodeV1::InvalidGrant);

    connection.shutdown().unwrap();
    assert_eq!(runtime.join().unwrap(), Ok(()));
}

#[test]
fn cancellation_revocation_candidate_and_followup_epoch_remain_correlated() {
    let (connection, runtime) = connected(catalog());
    let cancelled = connection
        .begin_call(request(
            "test.cancel",
            session_owner(),
            b"{}".to_vec(),
            Vec::new(),
        ))
        .unwrap();
    cancelled.cancel().unwrap();
    assert_eq!(
        cancelled.wait().unwrap_err().code,
        OperationFailureCodeV1::Cancelled
    );

    let slow_cancel = Arc::new(TestRemote {
        bytes: b"remote-source".to_vec(),
        calls: AtomicUsize::new(0),
        revocations: AtomicUsize::new(0),
        delay: Duration::from_millis(100),
    });
    let cancelled_during_read = connection
        .begin_call(request(
            "test.remote-read",
            session_owner(),
            b"{}".to_vec(),
            vec![HostGrant::RemoteRead(slow_cancel.clone())],
        ))
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(1);
    while slow_cancel.calls.load(Ordering::Acquire) == 0 && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(1));
    }
    let cancelled_at = Instant::now();
    cancelled_during_read.cancel().unwrap();
    assert_eq!(
        cancelled_during_read.wait().unwrap_err().code,
        OperationFailureCodeV1::Cancelled
    );
    assert!(cancelled_at.elapsed() >= Duration::from_millis(75));
    assert_eq!(slow_cancel.revocations.load(Ordering::Acquire), 1);

    let slow = Arc::new(TestRemote {
        bytes: b"remote-source".to_vec(),
        calls: AtomicUsize::new(0),
        revocations: AtomicUsize::new(0),
        delay: Duration::from_millis(100),
    });
    let revoked = connection
        .begin_call(request(
            "test.remote-read",
            session_owner(),
            b"{}".to_vec(),
            vec![HostGrant::RemoteRead(slow.clone())],
        ))
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(1);
    while slow.calls.load(Ordering::Acquire) == 0 && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(1));
    }
    revoked.revoke().unwrap();
    assert_eq!(
        revoked.wait().unwrap_err().code,
        OperationFailureCodeV1::GrantRevoked
    );
    assert_eq!(slow.revocations.load(Ordering::Acquire), 1);

    let candidate_source = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(candidate_source.path(), b"candidate").unwrap();
    let candidate = connection
        .call(request(
            "test.candidate",
            opening_owner(),
            b"{}".to_vec(),
            vec![HostGrant::LocalFileRead(
                File::open(candidate_source.path()).unwrap(),
            )],
        ))
        .unwrap();
    assert_eq!(candidate.private_response, b"candidate");
    let candidate_operation_id = candidate.operation_id;
    let audit = candidate.candidate.unwrap();
    assert_eq!(audit.candidate_id, "candidate-2");
    let mut wrong_audit = audit.clone();
    wrong_audit.whole_subject_bytes = "15".into();
    assert_eq!(
        connection
            .commit_candidate(candidate_operation_id, &wrong_audit, "claim-1", "session-2")
            .unwrap_err()
            .code,
        OperationFailureCodeV1::CandidateMismatch
    );
    let acknowledgement = connection
        .commit_candidate(candidate_operation_id, &audit, "claim-1", "session-2")
        .unwrap();
    assert_eq!(acknowledgement.subject_id, "subject-1-2");
    assert_eq!(
        connection
            .commit_candidate(candidate_operation_id, &audit, "claim-1", "session-2")
            .unwrap(),
        acknowledgement
    );
    assert_eq!(
        connection
            .release_subject(candidate_operation_id, "subject-wrong")
            .unwrap_err()
            .code,
        OperationFailureCodeV1::CandidateMismatch
    );
    connection
        .release_subject(candidate_operation_id, &acknowledgement.subject_id)
        .unwrap();

    let echo = connection
        .call(request(
            "test.echo",
            session_owner(),
            br#"{"value":"still-live"}"#.to_vec(),
            Vec::new(),
        ))
        .unwrap();
    assert!(
        String::from_utf8(echo.private_response)
            .unwrap()
            .contains("still-live")
    );
    connection.shutdown().unwrap();
    assert_eq!(runtime.join().unwrap(), Ok(()));
}

#[test]
fn concurrent_calls_complete_out_of_order_and_deadline_waits_for_drain() {
    let (connection, runtime) = connected(catalog());
    let slow = connection
        .begin_call(request(
            "test.delay",
            session_owner(),
            serde_json::to_vec(&DelayPayload {
                value: "slow".into(),
                delay_millis: 100,
            })
            .unwrap(),
            Vec::new(),
        ))
        .unwrap();
    let fast = connection
        .begin_call(request(
            "test.delay",
            session_owner(),
            serde_json::to_vec(&DelayPayload {
                value: "fast".into(),
                delay_millis: 0,
            })
            .unwrap(),
            Vec::new(),
        ))
        .unwrap();
    assert_eq!(fast.wait().unwrap().private_response, b"fast");
    assert_eq!(slow.wait().unwrap().private_response, b"slow");

    let mut timed_request = request("test.timeout", session_owner(), b"{}".to_vec(), Vec::new());
    timed_request.deadline = Duration::from_millis(20);
    let started = Instant::now();
    let timeout = connection.call(timed_request).unwrap_err();
    assert_eq!(timeout.code, OperationFailureCodeV1::DeadlineExceeded);
    assert!(started.elapsed() >= Duration::from_millis(80));

    let echo = connection
        .call(request(
            "test.echo",
            session_owner(),
            br#"{"value":"after-timeout"}"#.to_vec(),
            Vec::new(),
        ))
        .unwrap();
    assert!(
        String::from_utf8(echo.private_response)
            .unwrap()
            .contains("after-timeout")
    );
    connection.shutdown().unwrap();
    assert_eq!(runtime.join().unwrap(), Ok(()));
}

#[test]
fn dropping_a_call_cancels_and_drains_without_fencing_the_connection() {
    let (connection, runtime) = connected(catalog());
    let abandoned = connection
        .begin_call(request(
            "test.cancel",
            session_owner(),
            b"{}".to_vec(),
            Vec::new(),
        ))
        .unwrap();
    drop(abandoned);

    let echo = connection
        .call(request(
            "test.echo",
            session_owner(),
            br#"{"value":"after-drop"}"#.to_vec(),
            Vec::new(),
        ))
        .unwrap();
    assert!(
        String::from_utf8(echo.private_response)
            .unwrap()
            .contains("after-drop")
    );
    connection.shutdown().unwrap();
    assert_eq!(runtime.join().unwrap(), Ok(()));
}

#[test]
fn shutdown_keeps_control_processing_until_an_in_flight_host_port_drains() {
    let (connection, runtime) = connected(catalog());
    let remote = Arc::new(TestRemote {
        bytes: b"remote-source".to_vec(),
        calls: AtomicUsize::new(0),
        revocations: AtomicUsize::new(0),
        delay: Duration::from_millis(100),
    });
    let call = connection
        .begin_call(request(
            "test.remote-read",
            session_owner(),
            b"{}".to_vec(),
            vec![HostGrant::RemoteRead(remote.clone())],
        ))
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(1);
    while remote.calls.load(Ordering::Acquire) == 0 && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(1));
    }
    let shutdown_at = Instant::now();
    connection.shutdown().unwrap();
    assert!(shutdown_at.elapsed() >= Duration::from_millis(75));
    assert_eq!(remote.revocations.load(Ordering::Acquire), 1);
    assert_eq!(
        call.wait().unwrap_err().code,
        OperationFailureCodeV1::Cancelled
    );
    assert_eq!(runtime.join().unwrap(), Ok(()));
}

#[test]
fn shutdown_aborts_prepared_candidates_and_releases_committed_subjects() {
    for commit in [false, true] {
        let (connection, runtime) = connected(catalog());
        let source = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(source.path(), b"candidate").unwrap();
        let candidate = connection
            .call(request(
                "test.candidate",
                opening_owner(),
                b"{}".to_vec(),
                vec![HostGrant::LocalFileRead(File::open(source.path()).unwrap())],
            ))
            .unwrap();
        if commit {
            connection
                .commit_candidate(
                    candidate.operation_id,
                    candidate.candidate.as_ref().unwrap(),
                    "shutdown-claim",
                    "session-shutdown",
                )
                .unwrap();
        }
        connection.shutdown().unwrap();
        assert_eq!(runtime.join().unwrap(), Ok(()));
    }
}

#[test]
fn saturated_result_data_keeps_cancel_and_drain_control_available() {
    let (connection, runtime) = connected(catalog());
    let mut large_calls = Vec::new();
    for _ in 0..17 {
        large_calls.push(
            connection
                .begin_call(request(
                    "test.large-result",
                    session_owner(),
                    b"{}".to_vec(),
                    Vec::new(),
                ))
                .unwrap(),
        );
    }
    thread::sleep(Duration::from_millis(200));

    let control = connection
        .begin_call(request(
            "test.cancel",
            session_owner(),
            b"{}".to_vec(),
            Vec::new(),
        ))
        .unwrap();
    control.cancel().unwrap();
    assert_eq!(
        control.wait().unwrap_err().code,
        OperationFailureCodeV1::Cancelled
    );

    let mut completed = 0;
    for call in large_calls {
        match call.wait() {
            Ok(outcome) => {
                assert_eq!(outcome.private_response.len(), 1024 * 1024);
                completed += 1;
            }
            Err(error) => assert_eq!(error.code, OperationFailureCodeV1::ResourceExhausted),
        }
    }
    assert!(completed > 0);
    connection.shutdown().unwrap();
    assert_eq!(runtime.join().unwrap(), Ok(()));
}

#[test]
fn private_catalog_rebuild_is_accepted_but_shared_contract_drift_is_rejected() {
    for schema in ['1', '4'] {
        let mut private_catalog = catalog();
        private_catalog.operations[0].request_schema_sha256 = digest(schema);
        let (connection, runtime) = connected(private_catalog);
        connection.shutdown().unwrap();
        assert_eq!(runtime.join().unwrap(), Ok(()));
    }

    let mut drifted = catalog();
    drifted.operation_contract.operation_contract_digest_sha256 = digest('f');
    let (host_control, worker_control) = UnixStream::pair().unwrap();
    let (host_data, worker_data) = UnixStream::pair().unwrap();
    let worker = WorkerRuntime::new(
        worker_control,
        worker_data,
        WorkerRuntimeConfig {
            operation_contract: drifted.operation_contract.clone(),
            operation_catalog: drifted.clone(),
            artifact: artifact(),
            launch_nonce: "launch-1".into(),
            process_epoch: "epoch-1".into(),
            connection_epoch: 9,
            policy: managed_operation_protocol_policy_v1(),
        },
        Arc::new(TestAdapter::default()),
    )
    .unwrap();
    let worker = thread::spawn(move || worker.run());
    let host_result = WorkerConnection::connect(
        host_control,
        host_data,
        WorkerConnectionConfig {
            operation_contract: managed_operation_contract_identity_v1(&platform()),
            operation_catalog: catalog(),
            artifact: artifact(),
            launch_nonce: "launch-1".into(),
            process_epoch: "epoch-1".into(),
            connection_epoch: 9,
            selected_function_ids: BTreeSet::from([FUNCTION_ID.into()]),
            policy: managed_operation_protocol_policy_v1(),
        },
    );
    assert!(matches!(
        host_result,
        Err(WorkerConnectionError::ProtocolFailure | WorkerConnectionError::HandshakeMismatch)
    ));
    assert_eq!(worker.join().unwrap(), Err(RuntimeError::HandshakeRejected));
}

#[test]
fn runtime_rejects_a_data_frame_from_the_wrong_connection_epoch() {
    let private_catalog = catalog();
    let operation_contract = private_catalog.operation_contract.clone();
    let policy = managed_operation_protocol_policy_v1();
    let (mut host_control, worker_control) = UnixStream::pair().unwrap();
    let (mut host_data, worker_data) = UnixStream::pair().unwrap();
    let runtime = WorkerRuntime::new(
        worker_control,
        worker_data,
        WorkerRuntimeConfig {
            operation_contract: operation_contract.clone(),
            operation_catalog: private_catalog.clone(),
            artifact: artifact(),
            launch_nonce: "launch-1".into(),
            process_epoch: "epoch-13".into(),
            connection_epoch: 13,
            policy,
        },
        Arc::new(TestAdapter::default()),
    )
    .unwrap();
    let runtime = thread::spawn(move || runtime.run());
    let connect = OperationConnectV1 {
        operation_contract,
        operation_catalog_sha256: operation_catalog_sha256(&private_catalog),
        artifact: artifact(),
        launch_nonce: "launch-1".into(),
        process_epoch: "epoch-13".into(),
        connection_nonce: "connection-13".into(),
    };
    let request =
        serde_json::to_vec(&OperationControlMessageV1::ConnectRequest { connect }).unwrap();
    write_operation_frame(
        &mut host_control,
        OperationFrameHeaderV1::control(13, 0, 0),
        &request,
        &policy,
    )
    .unwrap();
    let (_, hello) = read_operation_frame(
        &mut host_control,
        OperationFrameLaneV1::Control,
        13,
        &policy,
    )
    .unwrap();
    assert!(matches!(
        serde_json::from_slice(&hello).unwrap(),
        OperationControlMessageV1::ConnectHello { .. }
    ));
    write_operation_frame(
        &mut host_data,
        OperationFrameHeaderV1::data(OperationFrameKindV1::RequestChunk, 14, 1, 0, true),
        b"{}",
        &policy,
    )
    .unwrap();
    assert_eq!(runtime.join().unwrap(), Err(RuntimeError::ProtocolFailure));
    drop(host_control);
    drop(host_data);
}

#[test]
fn wrong_epoch_or_worker_loss_fences_new_and_in_flight_operations() {
    let private_catalog = catalog();
    let operation_contract = private_catalog.operation_contract.clone();
    let policy = managed_operation_protocol_policy_v1();
    let (host_control, mut worker_control) = UnixStream::pair().unwrap();
    let (host_data, worker_data) = UnixStream::pair().unwrap();
    let (release, released) = mpsc::channel();
    let peer = thread::spawn(move || {
        let (header, payload) = read_operation_frame(
            &mut worker_control,
            OperationFrameLaneV1::Control,
            7,
            &policy,
        )
        .unwrap();
        assert_eq!(header.operation_id, 0);
        let OperationControlMessageV1::ConnectRequest { connect } =
            serde_json::from_slice(&payload).unwrap()
        else {
            panic!("host did not send operation connect request")
        };
        let hello =
            serde_json::to_vec(&OperationControlMessageV1::ConnectHello { connect }).unwrap();
        write_operation_frame(
            &mut worker_control,
            OperationFrameHeaderV1::control(7, 0, 0),
            &hello,
            &policy,
        )
        .unwrap();
        released.recv().unwrap();
        let wrong_epoch = serde_json::to_vec(&OperationControlMessageV1::Cancel {
            cancellation_nonce: "cancel-1".into(),
        })
        .unwrap();
        write_operation_frame(
            &mut worker_control,
            OperationFrameHeaderV1::control(8, 1, 0),
            &wrong_epoch,
            &policy,
        )
        .unwrap();
        drop(worker_data);
    });
    let connection = WorkerConnection::connect(
        host_control,
        host_data,
        WorkerConnectionConfig {
            operation_contract,
            operation_catalog: private_catalog,
            artifact: artifact(),
            launch_nonce: "launch-1".into(),
            process_epoch: "epoch-7".into(),
            connection_epoch: 7,
            selected_function_ids: BTreeSet::from([FUNCTION_ID.into()]),
            policy,
        },
    )
    .unwrap();
    release.send(()).unwrap();
    let failure = connection
        .call(request(
            "test.echo",
            session_owner(),
            br#"{"value":"never"}"#.to_vec(),
            Vec::new(),
        ))
        .unwrap_err();
    assert_eq!(failure.code, OperationFailureCodeV1::WorkerLost);
    peer.join().unwrap();
}
