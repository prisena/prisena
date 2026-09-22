//! Real compiled Parquet packages, separate from the synthetic protocol peers.
//! Prepare build-configs/parquet-plugins-development.json, then explicitly run
//! this ignored test with PRISENA_PLUGIN_TEST_ROOT naming its platform root.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use prisena_core::{
    FormatJobTarget, FormatWorkerRegistry, HostSessionAttachment, LocalSourceSelection,
    PrivateFormatPayload, ProcessWorkbenchRuntime, Workbench,
};
use prisena_format_plugin_host::contract::{
    FormatCapabilityDirectoryV1, PlatformIdentity, WorkerAvailabilityStatusV1, WorkerJobSettingsV1,
    WorkerOpenReadPolicyV1, WorkerRecoveryStateV1, grpc_wire::JobState,
};
use prisena_format_plugin_host::{
    ExplicitInventoryProvider, FormatCapabilitySupervisor, FrozenHostJobPolicy, HostCatalog,
    ReadyWorker, ValidatedOperationSelection,
};

struct Harness {
    supervisor: FormatCapabilitySupervisor,
    process: Arc<ProcessWorkbenchRuntime>,
}

impl Drop for Harness {
    fn drop(&mut self) {
        self.process.shutdown();
        self.supervisor.shutdown();
    }
}

#[test]
#[ignore = "requires an explicitly prepared two-plugin native package tree"]
fn compiled_parquet_packages_share_only_their_own_process_and_recover_independently() {
    let root = std::env::var_os("PRISENA_PLUGIN_TEST_ROOT").expect("prepared platform root");
    let platform = PlatformIdentity {
        operating_system: std::env::consts::OS.into(),
        architecture: std::env::consts::ARCH.into(),
    };
    let supervisor = FormatCapabilitySupervisor::new(
        ExplicitInventoryProvider::new(
            root.into(),
            "inventory.json".into(),
            prisena_format_plugin_host::contract::managed_startup_contract_identity_v1(&platform),
            prisena_format_plugin_host::contract::managed_function_catalog_sha256(),
            platform,
        ),
        HostCatalog::managed().unwrap(),
    );
    let registry = Arc::new(FormatWorkerRegistry::default());
    let harness = Harness {
        supervisor,
        process: Arc::new(ProcessWorkbenchRuntime::new(Arc::clone(&registry))),
    };
    let a = harness
        .supervisor
        .resolve_operation_for_provider("prisena.plugin.parquet.v1", "parquet.open.v1")
        .unwrap();
    let b = harness
        .supervisor
        .resolve_operation_for_provider("prisena.plugin.parquet-basic.v1", "parquet.open.v1")
        .unwrap();
    assert!(
        harness
            .supervisor
            .resolve_operation_for_provider(b.worker_group_id(), "parquet.query.v1")
            .is_err()
    );
    assert!(harness.supervisor.ready_connections().is_empty());
    assert!(worker_pids().is_empty());
    harness.supervisor.start();
    wait_directory(&harness.supervisor, |directory| {
        directory.workers.len() == 2
            && directory
                .workers
                .iter()
                .all(|entry| entry.status == WorkerAvailabilityStatusV1::NotStarted)
    });
    assert!(worker_pids().is_empty(), "verification must stay lazy");

    let window_a = harness
        .process
        .create_workbench("package-window-a")
        .unwrap();
    let window_peer = harness
        .process
        .create_workbench("package-window-peer")
        .unwrap();
    let window_b = harness
        .process
        .create_workbench("package-window-b")
        .unwrap();
    let first = harness
        .supervisor
        .begin_validated_operation_request(&a, window_a.window_id())
        .unwrap();
    let simultaneous = harness
        .supervisor
        .begin_validated_operation_request(&a, window_peer.window_id())
        .unwrap();
    let ready_a = harness.supervisor.wait_for_request(&first).unwrap();
    let ready_peer = harness.supervisor.wait_for_request(&simultaneous).unwrap();
    assert!(Arc::ptr_eq(&ready_a.connection, &ready_peer.connection));
    register(&registry, &ready_a);
    let a_pids = worker_pids();
    assert_eq!(a_pids.len(), 1);
    let pid_a = *a_pids.first().unwrap();
    let session_a = open(&window_a, &a, "open-a");
    let session_peer = open(&window_peer, &a, "open-peer");
    assert_ne!(session_a.session_handle, session_peer.session_handle);
    assert!(
        window_a
            .project_retained(
                "parquet.schema.v1",
                &session_peer.session_handle,
                payload(b"{}")
            )
            .is_err()
    );
    window_a.fence();
    window_a.shutdown().unwrap();
    assert!(
        window_peer
            .project_retained(
                "parquet.schema.v1",
                &session_peer.session_handle,
                payload(b"{}")
            )
            .is_ok()
    );
    assert_eq!(worker_pids(), a_pids);

    let waiting_b = harness
        .supervisor
        .begin_validated_operation_request(&b, window_b.window_id())
        .unwrap();
    let ready_b = harness.supervisor.wait_for_request(&waiting_b).unwrap();
    register(&registry, &ready_b);
    let both = worker_pids();
    assert_eq!(both.len(), 2);
    let pid_b = *both.difference(&a_pids).next().unwrap();
    assert_ne!(pid_a, pid_b);
    for pid in &both {
        assert_eq!(unsafe { libc::getpgid(*pid) }, *pid);
    }
    let session_b = open(&window_b, &b, "open-b");
    assert_eq!(session_b.worker.worker_group_id, b.worker_group_id());
    assert!(
        window_b
            .project_retained(
                "parquet.schema.v1",
                &session_b.session_handle,
                payload(b"{}")
            )
            .is_err()
    );
    eprintln!(
        "compiled plugins: A pid={pid_a} epoch={}, B pid={pid_b} epoch={}",
        ready_a.epoch_reference, ready_b.epoch_reference
    );

    // Only the just-observed, test-owned child is terminated. B must keep serving.
    assert!(worker_pids().contains(&pid_a));
    assert_eq!(unsafe { libc::kill(pid_a, libc::SIGKILL) }, 0);
    let failed = wait_directory(&harness.supervisor, |directory| {
        directory.workers.iter().any(|entry| {
            entry.verified_worker_group_id.as_deref() == Some(a.worker_group_id())
                && entry.status == WorkerAvailabilityStatusV1::Failed
                && entry.recovery == WorkerRecoveryStateV1::Retryable
        })
    });
    assert!(ready_b.connection.is_live());
    assert!(
        registry
            .apply_worker_job_settings(7, WorkerJobSettingsV1::default())
            .is_err()
    );
    assert!(
        registry
            .worker_policy_status()
            .unwrap()
            .constraint
            .is_some()
    );
    assert_eq!(
        open(&window_b, &b, "open-b-after-a-loss")
            .worker
            .epoch_reference,
        ready_b.epoch_reference
    );
    assert!(
        window_peer
            .project_retained(
                "parquet.schema.v1",
                &session_peer.session_handle,
                payload(b"{}")
            )
            .is_err()
    );
    assert!(
        harness
            .supervisor
            .begin_validated_operation_request(&a, "no-auto-replay")
            .is_err()
    );
    let failed_a = failed
        .workers
        .iter()
        .find(|entry| entry.verified_worker_group_id.as_deref() == Some(a.worker_group_id()))
        .unwrap();
    harness
        .supervisor
        .retry_failed_entry(
            &failed_a.entry_reference,
            failed_a.state_revision.parse().unwrap(),
        )
        .unwrap();
    let retry = harness
        .supervisor
        .begin_validated_operation_request(&a, window_peer.window_id())
        .unwrap();
    let restarted = harness.supervisor.wait_for_request(&retry).unwrap();
    register(&registry, &restarted);
    assert_ne!(restarted.epoch_reference, ready_a.epoch_reference);
    assert_eq!(
        window_peer.ownership_snapshot().sessions,
        1,
        "retry must not replay an Open"
    );
    assert!(
        window_peer
            .project_retained(
                "parquet.schema.v1",
                &session_peer.session_handle,
                payload(b"{}")
            )
            .is_err()
    );
    assert_eq!(
        open(&window_peer, &a, "explicit-open-after-retry")
            .worker
            .epoch_reference,
        restarted.epoch_reference
    );
    let after_retry = worker_pids();
    assert_eq!(after_retry.len(), 2);
    assert!(after_retry.contains(&pid_b));
    assert!(!after_retry.contains(&pid_a));
    harness.process.shutdown();
    harness.supervisor.shutdown();
    assert!(
        worker_pids().is_empty(),
        "shutdown must reap every test-owned Worker"
    );
}

fn register(registry: &FormatWorkerRegistry, ready: &ReadyWorker) {
    registry
        .register_connection(
            ready.worker_group_id.clone(),
            ready.entry_reference.clone(),
            ready.epoch_reference.clone(),
            Arc::clone(&ready.connection),
        )
        .unwrap();
}

fn payload(bytes: &[u8]) -> PrivateFormatPayload {
    PrivateFormatPayload::new(bytes.to_vec()).unwrap()
}

fn open(
    window: &Workbench,
    selected: &ValidatedOperationSelection,
    id: &str,
) -> HostSessionAttachment {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../test-data/prisena-demo.parquet")
        .canonicalize()
        .unwrap();
    window
        .accept_local_source_qualified(selected, id, LocalSourceSelection::StandaloneFile(&fixture))
        .unwrap();
    let submitted = window
        .submit_job(
            "parquet.open.v1",
            &FormatJobTarget::Opening {
                open_request_id: id.into(),
            },
            payload(b"{}"),
            FrozenHostJobPolicy::new(
                window
                    .process_worker_registry()
                    .worker_policy_status()
                    .unwrap()
                    .committed_revision,
                WorkerJobSettingsV1::default(),
                WorkerOpenReadPolicyV1::default(),
            )
            .unwrap(),
        )
        .unwrap();
    let job_id = submitted.job_id.unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    let receipt = loop {
        let snapshot = window.poll_job(&job_id).unwrap().unwrap();
        match JobState::try_from(snapshot.state).unwrap() {
            JobState::Succeeded => break snapshot.result.unwrap(),
            JobState::Failed | JobState::Canceled => panic!("Open failed: {:?}", snapshot.failure),
            _ => {
                assert!(Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    };
    let result = window.fetch_result(&job_id).unwrap().unwrap();
    let result: serde_json::Value = serde_json::from_slice(&result.private_result).unwrap();
    assert_eq!(result["overview"]["rowCount"], 6000);
    window
        .accept_decoded_result(&job_id, receipt)
        .unwrap()
        .attachment
        .unwrap()
}

fn wait_directory(
    supervisor: &FormatCapabilitySupervisor,
    ready: impl Fn(&FormatCapabilityDirectoryV1) -> bool,
) -> FormatCapabilityDirectoryV1 {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let directory = supervisor.read_directory().unwrap();
        if ready(&directory) {
            return directory;
        }
        assert!(
            Instant::now() < deadline,
            "directory did not settle: {directory:?}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn worker_pids() -> BTreeSet<i32> {
    let output = std::process::Command::new("ps")
        .args(["-axo", "pid=,ppid=,comm="])
        .output()
        .unwrap();
    assert!(output.status.success());
    String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let pid = fields.next()?.parse().ok()?;
            let parent: u32 = fields.next()?.parse().ok()?;
            (parent == std::process::id() && fields.next()?.ends_with("/prisena-default-worker"))
                .then_some(pid)
        })
        .collect()
}
