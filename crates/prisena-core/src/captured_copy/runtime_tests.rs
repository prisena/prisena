//! Capture runtime, kernel, scheduler memory account and attempt-seam tests
//! (WP12a; ADR-0242 items 3, 7, 8 and 9; B-R8, B-R18 and B-R21).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sha2::{Digest, Sha256};

use crate::workspace_browser::contract::{
    BrowserFailure, BrowserPolicy, LiveResources, NativeOwner, OperationId, OwnerDocumentEpoch,
    OwnerId, PolicyEpoch, StopReason,
};
use crate::workspace_browser::policy::Policy;
use crate::workspace_browser::scheduler::{Account, Scheduler};
use crate::workspace_browser::wire::{BrowserErrorCode, BrowserLimitReason, BrowserRootId};

use super::runtime::attempt_refusal;
use super::tests_support::*;
use super::*;

fn pattern(length: usize) -> Vec<u8> {
    (0..length)
        .map(|index| u8::try_from((index * 31 + 7) % 251).unwrap_or(0))
        .collect()
}

fn temp_parent() -> (tempfile::TempDir, PathBuf) {
    let directory = tempfile::tempdir().expect("temporary directory");
    let path = directory.path().canonicalize().expect("canonical path");
    (directory, path)
}

fn store_entries(parent: &Path) -> usize {
    fs::read_dir(parent.join(STORE_DIRECTORY_NAME))
        .expect("listing")
        .count()
}

fn scheduler() -> Scheduler {
    let policy = Policy::resolve(&BrowserPolicy::proposed_v1(PolicyEpoch(1))).expect("policy");
    Scheduler::new(policy, test_clock().now())
}

fn account(request: &CaptureRequest) -> Account {
    let binding = request.binding();
    Account {
        owner: NativeOwner {
            window: OwnerId(1),
            document: OwnerDocumentEpoch(1),
        },
        root: BrowserRootId("root-1".into()),
        pass: None,
        connection: binding.connection.clone(),
        endpoint: binding.endpoint.clone(),
        binding: binding.binding.clone(),
    }
}

fn open_quota() -> QuotaLimits {
    QuotaLimits {
        process_bytes: 64 * 1024 * 1024,
        free_space_floor: 0,
        ..QuotaLimits::from_policy()
    }
}

struct Fixture {
    _directory: tempfile::TempDir,
    parent: PathBuf,
    scheduler: Scheduler,
    kernel: CaptureKernel,
}

fn fixture(quota: QuotaLimits) -> Fixture {
    let (directory, parent) = temp_parent();
    let scheduler = scheduler();
    let kernel = CaptureKernel::new(
        CaptureStore::open(&parent).expect("store"),
        CaptureQuota::new(quota),
        CaptureRuntime::new(2, 4).expect("runtime"),
        scheduler.clone(),
        test_clock(),
    );
    Fixture {
        _directory: directory,
        parent,
        scheduler,
        kernel,
    }
}

impl Fixture {
    async fn capture(
        &self,
        transport: &Arc<FakeTransport>,
        request: CaptureRequest,
    ) -> CaptureReport {
        let slot = self.kernel.reserve(&request).expect("slot");
        let account = account(&request);
        self.kernel
            .start(slot, Arc::clone(transport), request, account, None)
            .expect("started")
            .finished()
            .await
    }
}

fn sftp(content: &[u8], script: FakeScript) -> Arc<FakeTransport> {
    Arc::new(FakeTransport::new(
        CaptureProtocol::Sftp,
        FakeRemote::file(content),
        script,
    ))
}

fn request() -> CaptureRequest {
    test_request(CaptureProtocol::Sftp, b"a.parquet", test_limits(), None)
}

#[tokio::test]
async fn a_kernel_capture_writes_an_unlinked_copy_and_settles() {
    let fixture = fixture(open_quota());
    let content = pattern(300_000);
    let transport = sftp(
        &content,
        FakeScript {
            chunk: 32 * 1024,
            ..FakeScript::default()
        },
    );
    let report = fixture.capture(&transport, request()).await;
    assert!(!report.quarantined);
    assert!(!report.faults.any());
    assert_eq!(report.cost.cleanup_calls, 1);
    let copy = report.result.unwrap();
    assert_eq!(copy.content.bytes(), content);
    assert_eq!(
        copy.witness.sha256(),
        &<[u8; 32]>::from(Sha256::digest(&content))
    );
    // The slot and the envelope are released; the copy's bytes stay charged
    // while the content lives, and no name exists.
    let quota = fixture.kernel.quota();
    assert_eq!(quota.usage().captures, 0);
    assert_eq!(quota.usage().live_bytes, 300_000);
    assert_eq!(fixture.scheduler.usage(), LiveResources::default());
    assert_eq!(store_entries(&fixture.parent), 0);
    assert_eq!(fixture.kernel.store().leftovers_removed(), 0);
    let (descriptor, lease) = copy.content.into_delivery().unwrap();
    assert_eq!(lease.bytes(), 300_000);
    drop(descriptor);
    assert_eq!(quota.usage().live_bytes, 300_000);
    drop(lease);
    assert_eq!(quota.usage().live_bytes, 0);
}

async fn wait_for_stall(transport: &FakeTransport) {
    while !transport.events().contains(&FakeEvent::Stalled) {
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
}

#[tokio::test]
async fn the_envelope_is_paid_while_a_capture_runs_and_a_stop_ends_it() {
    let fixture = fixture(open_quota());
    let transport = sftp(
        &pattern(100_000),
        FakeScript {
            chunk: 32 * 1024,
            stall_after: Some(32 * 1024),
            ..FakeScript::default()
        },
    );
    let request = request();
    let slot = fixture.kernel.reserve(&request).unwrap();
    let account = account(&request);
    let task = fixture
        .kernel
        .start(slot, Arc::clone(&transport), request.clone(), account, None)
        .unwrap();
    wait_for_stall(&transport).await;
    let paid = fixture.scheduler.usage();
    assert_eq!(paid.bytes, request.limits().memory_bytes);
    assert_eq!(paid.permits, 1);
    // One capture per Binding while it runs.
    assert_eq!(
        fixture.kernel.reserve(&request).unwrap_err().code(),
        CaptureFailureCode::Busy
    );
    // A type-erased stop, as WP12f keeps for every running capture.
    let stop = task.stopper();
    stop(StopReason::Cancelled);
    task.request_stop(StopReason::Revoked);
    let report = task.finished().await;
    assert_eq!(
        report.result.unwrap_err().code(),
        CaptureFailureCode::Canceled
    );
    assert_eq!(fixture.scheduler.usage(), LiveResources::default());
    assert_eq!(fixture.kernel.quota().usage(), QuotaUsage::default());
    assert_eq!(store_entries(&fixture.parent), 0);
}

#[tokio::test]
async fn quarantined_work_keeps_its_slot_and_envelope_until_it_exits() {
    let fixture = fixture(open_quota());
    let transport = sftp(
        &pattern(1_000),
        FakeScript {
            quarantine: true,
            ..FakeScript::default()
        },
    );
    let report = fixture.capture(&transport, request()).await;
    assert!(report.quarantined);
    assert!(report.result.is_ok());
    assert_eq!(fixture.scheduler.retired_count(), 1);
    assert_eq!(fixture.kernel.quota().usage().captures, 1);
    assert_eq!(
        fixture.kernel.reserve(&request()).unwrap_err().code(),
        CaptureFailureCode::Busy
    );
    // Once the work exits, the next reservation collects it (no pump needed).
    transport.release_quarantined();
    let slot = fixture.kernel.reserve(&request()).unwrap();
    assert_eq!(fixture.scheduler.retired_count(), 0);
    assert_eq!(fixture.kernel.quota().usage().captures, 1);
    drop(slot);
    assert_eq!(fixture.kernel.quota().usage().captures, 0);
    assert_eq!(fixture.scheduler.usage(), LiveResources::default());
}

#[tokio::test]
async fn a_bindings_attempt_budget_allows_four_captures_a_minute() {
    // B-R18: each capture is one foreground connection attempt.
    let fixture = fixture(open_quota());
    let content = pattern(1_000);
    let transport = sftp(&content, FakeScript::default());
    for id in 1..=4 {
        let report = fixture
            .capture(&transport, request().renewed(OperationId(id), None))
            .await;
        assert!(report.result.is_ok(), "capture {id}");
    }
    let refused = fixture
        .capture(&transport, request().renewed(OperationId(5), None))
        .await
        .result
        .unwrap_err();
    assert_eq!(refused.code(), CaptureFailureCode::ConnectionAttemptLimit);
    // The refused capture connected nowhere.
    let attempted = transport
        .events()
        .iter()
        .filter(|event| **event == FakeEvent::Attempted)
        .count();
    assert_eq!(attempted, 4);
}

#[test]
fn only_a_used_up_budget_is_reported_as_the_attempt_limit() {
    let limit = |axis| BrowserFailure {
        code: BrowserErrorCode::Limit,
        limiting_axis: Some(axis),
        qualification_reason: None,
        omissions: Default::default(),
    };
    assert_eq!(
        attempt_refusal(&limit(BrowserLimitReason::Requests), true).code(),
        CaptureFailureCode::ConnectionAttemptLimit
    );
    // The request rate shares the axis while the budget is not used up.
    assert_eq!(
        attempt_refusal(&limit(BrowserLimitReason::Requests), false).code(),
        CaptureFailureCode::Busy
    );
    assert_eq!(
        attempt_refusal(&limit(BrowserLimitReason::QuarantineCapacity), true).code(),
        CaptureFailureCode::Busy
    );
}

#[tokio::test]
async fn a_start_with_another_bindings_slot_or_account_is_an_internal_fault() {
    let fixture = fixture(open_quota());
    let transport = sftp(&pattern(10), FakeScript::default());
    let mut other = test_binding(CaptureProtocol::Sftp);
    other.binding = "binding-2".to_owned();
    let other_request = CaptureRequest::new(
        OperationId(70),
        CaptureProtocol::Sftp,
        other,
        "mount-1".to_owned(),
        CaptureTarget::new(b"/data", b"a.parquet").unwrap(),
        None,
        test_limits(),
    )
    .unwrap();
    let slot = fixture.kernel.reserve(&other_request).unwrap();
    let refused = fixture
        .kernel
        .start(
            slot,
            Arc::clone(&transport),
            request(),
            account(&request()),
            None,
        )
        .err()
        .unwrap();
    assert_eq!(refused.code(), CaptureFailureCode::Protocol);
    assert_eq!(
        refused.detail(),
        CaptureDetail::Request(RequestRefusal::Mismatch)
    );

    let slot = fixture.kernel.reserve(&request()).unwrap();
    let wrong_account = account(&other_request);
    let refused = fixture
        .kernel
        .start(slot, Arc::clone(&transport), request(), wrong_account, None)
        .err()
        .unwrap();
    assert_eq!(refused.code(), CaptureFailureCode::Protocol);
    assert!(transport.events().is_empty());
    assert_eq!(fixture.kernel.quota().usage().captures, 0);
}

#[tokio::test]
async fn a_start_beyond_the_schedulers_capacity_is_busy() {
    let fixture = fixture(open_quota());
    let transport = sftp(&pattern(10), FakeScript::default());
    // Paid memory above the per-Connection budget (512 MiB).
    let limits = CaptureLimits {
        memory_bytes: 600 * 1024 * 1024,
        ..test_limits()
    };
    let request = test_request(CaptureProtocol::Sftp, b"a.parquet", limits, None);
    let slot = fixture.kernel.reserve(&request).unwrap();
    let refused = fixture
        .kernel
        .start(slot, transport, request.clone(), account(&request), None)
        .err()
        .unwrap();
    assert_eq!(refused.code(), CaptureFailureCode::Busy);
    assert_eq!(fixture.kernel.quota().usage().captures, 0);
}

#[tokio::test]
async fn a_capture_refused_by_the_quota_reads_no_byte_and_names_nothing() {
    // B-R8 through the kernel: refused at admission, before any data byte.
    let fixture = fixture(QuotaLimits {
        process_bytes: 10,
        ..open_quota()
    });
    let transport = sftp(&pattern(100), FakeScript::default());
    let refused = fixture
        .capture(&transport, request())
        .await
        .result
        .unwrap_err();
    assert_eq!(refused.code(), CaptureFailureCode::Quota);
    assert!(
        !transport
            .events()
            .iter()
            .any(|event| matches!(event, FakeEvent::Admitted(_) | FakeEvent::Requested { .. }))
    );
    assert_eq!(store_entries(&fixture.parent), 0);
    assert_eq!(fixture.kernel.quota().usage(), QuotaUsage::default());
}

#[tokio::test]
async fn dropping_the_runtime_inside_another_runtime_never_blocks_or_panics() {
    let runtime = CaptureRuntime::from_policy().unwrap();
    drop(runtime);
    let runtime = CaptureRuntime::new(0, 0).unwrap();
    drop(runtime);
}

#[tokio::test]
async fn captures_run_on_the_capture_runtimes_own_threads() {
    let runtime = CaptureRuntime::new(2, 4).unwrap();
    let name = runtime
        .handle()
        .unwrap()
        .spawn(async { std::thread::current().name().map(str::to_owned) })
        .await
        .unwrap();
    assert_eq!(name.as_deref(), Some("prisena-capture"));
}
