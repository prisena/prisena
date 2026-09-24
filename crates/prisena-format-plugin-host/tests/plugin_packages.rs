//! Real compiled Parquet packages, separate from the synthetic protocol peers.
//! Prepare either two-plugin development config, then explicitly run this
//! ignored test with PRISENA_PLUGIN_TEST_ROOT naming its platform root and
//! PRISENA_PLUGIN_TEST_B set to parquet-basic or parquet-verifier.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use prisena_core::{
    FormatJobTarget, FormatWorkerRegistry, HostSessionAttachment, LocalSourceSelection,
    PrivateFormatPayload, ProcessWorkbenchRuntime, SelectedGenerationDestination, Workbench,
};
use prisena_format_plugin_host::contract::{
    FormatCapabilityDirectoryV1, PlatformIdentity, WorkerAvailabilityStatusV1, WorkerJobSettingsV1,
    WorkerOpenReadPolicyV1, WorkerRecoveryStateV1,
    grpc_wire::{AckDisposition, JobState},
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
    let b_plugin =
        std::env::var("PRISENA_PLUGIN_TEST_B").unwrap_or_else(|_| "parquet-basic".into());
    let b_provider = match b_plugin.as_str() {
        "parquet-basic" => "prisena.plugin.parquet-basic.v1",
        "parquet-verifier" => "prisena.plugin.parquet-verifier.v1",
        _ => panic!("unknown verification plugin"),
    };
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
        .resolve_operation_for_provider(b_provider, "parquet.open.v1")
        .unwrap();
    let b_query = harness
        .supervisor
        .resolve_operation_for_provider(b.worker_group_id(), "parquet.query.v1");
    assert_eq!(b_query.is_ok(), b_plugin == "parquet-verifier");
    let b_generate = harness
        .supervisor
        .resolve_operation_for_provider(b.worker_group_id(), "parquet.generate.v1");
    assert_eq!(b_generate.is_ok(), b_plugin == "parquet-verifier");
    let a_generate = harness
        .supervisor
        .resolve_operation_for_provider(a.worker_group_id(), "parquet.generate.v1")
        .unwrap();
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
    if b_plugin == "parquet-verifier" {
        query_verifier(&window_b, &session_b, "6000");
        cancel_query_race(&window_b, &session_b);
        query_verifier(&window_b, &session_b, "6000");
        assert!(
            window_b
                .submit_session_query(
                    "parquet.query",
                    &session_peer.session_handle,
                    payload(br#"{"sql":"select count(*) from data"}"#),
                    job_policy(&window_b),
                )
                .is_err(),
            "B cannot query A's Session"
        );
    }
    generate_and_read_back(
        &window_b,
        &a_generate,
        &b,
        "a",
        b_plugin == "parquet-verifier",
    );
    if let Ok(b_generate) = b_generate {
        generate_and_read_back(&window_b, &b_generate, &b, "b", true);
    }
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
    if b_plugin == "parquet-verifier" {
        query_verifier(&window_b, &session_b, "6000");
    }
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
    finish_open(window, selected, &job_id)
}

fn finish_open(
    window: &Workbench,
    selected: &ValidatedOperationSelection,
    job_id: &str,
) -> HostSessionAttachment {
    let deadline = Instant::now() + Duration::from_secs(30);
    let receipt = loop {
        let snapshot = window.poll_job(job_id).unwrap().unwrap();
        match JobState::try_from(snapshot.state).unwrap() {
            JobState::Succeeded => break snapshot.result.unwrap(),
            JobState::Failed | JobState::Canceled => panic!("Open failed: {:?}", snapshot.failure),
            _ => {
                assert!(Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    };
    let result = window.fetch_result(job_id).unwrap().unwrap();
    let result: serde_json::Value = serde_json::from_slice(&result.private_result).unwrap();
    match selected.worker_group_id() {
        "prisena.plugin.parquet.v1" => assert_eq!(result["overview"]["rowCount"], 6000),
        "prisena.plugin.parquet-basic.v1" => {
            assert_eq!(
                result["schemaVersion"],
                "prisena-parquet-basic-open-result-v1"
            );
            assert!(result["overview"].get("rowCount").is_none());
        }
        "prisena.plugin.parquet-verifier.v1" => {
            assert_eq!(
                result["schemaVersion"],
                "prisena-parquet-verifier-open-result-v1"
            );
            assert_eq!(
                result["overview"]["verifierModel"],
                "parquet-verifier-open-v1"
            );
            assert!(result["overview"].get("rowCount").is_none());
        }
        _ => panic!("unknown package producer"),
    }
    window
        .accept_decoded_result(job_id, receipt)
        .unwrap()
        .attachment
        .unwrap()
}

fn job_policy(window: &Workbench) -> FrozenHostJobPolicy {
    FrozenHostJobPolicy::new(
        window
            .process_worker_registry()
            .worker_policy_status()
            .unwrap()
            .committed_revision,
        WorkerJobSettingsV1::default(),
        WorkerOpenReadPolicyV1::default(),
    )
    .unwrap()
}

fn query_verifier(window: &Workbench, session: &HostSessionAttachment, expected_count: &str) {
    let submitted = window
        .submit_session_query(
            "parquet.query",
            &session.session_handle,
            payload(br#"{"sql":"select count(*) as total from data"}"#),
            job_policy(window),
        )
        .unwrap();
    let job_id = submitted.job_id.unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    let receipt = loop {
        let snapshot = window.poll_job(&job_id).unwrap().unwrap();
        match JobState::try_from(snapshot.state).unwrap() {
            JobState::Succeeded => break snapshot.result.unwrap(),
            JobState::Failed | JobState::Canceled => {
                panic!("Verifier Query failed: {:?}", snapshot.failure)
            }
            _ => {
                assert!(Instant::now() < deadline, "Verifier Query timed out");
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    };
    assert!(receipt.query_run_envelope_json.is_some());
    let result = window.fetch_result(&job_id).unwrap().unwrap();
    let private: serde_json::Value = serde_json::from_slice(&result.private_result).unwrap();
    assert_eq!(
        private["schemaVersion"],
        "prisena-parquet-verifier-query-result-v1"
    );
    assert_eq!(private["result"]["total"], 1);
    assert_eq!(private["result"]["cells"][0][0], expected_count);
    assert!(private.get("output").is_none());
    window.accept_decoded_result(&job_id, receipt).unwrap();
}

fn cancel_query_race(window: &Workbench, session: &HostSessionAttachment) {
    let sequence = window
        .prepare_session_query(
            "parquet.query",
            &session.session_handle,
            payload(br#"{"sql":"select count(*) as total from data"}"#),
            job_policy(window),
        )
        .unwrap();
    let job_id = window.submit_prepared(sequence).unwrap().job_id.unwrap();
    let disposition = window.cancel_job(&job_id).unwrap();
    assert!(matches!(
        disposition,
        AckDisposition::Fenced | AckDisposition::Accepted | AckDisposition::AlreadyApplied
    ));
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let snapshot = window.poll_job(&job_id).unwrap().unwrap();
        match JobState::try_from(snapshot.state).unwrap() {
            JobState::Canceled => break,
            JobState::Succeeded => {
                let reference = snapshot.result.unwrap();
                window.fetch_result(&job_id).unwrap().unwrap();
                window.accept_decoded_result(&job_id, reference).unwrap();
                break;
            }
            JobState::Failed => {
                panic!("Canceled Query failed unexpectedly: {:?}", snapshot.failure)
            }
            _ => {
                assert!(Instant::now() < deadline, "Query cancel did not settle");
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }
}

fn generate_and_read_back(
    window: &Workbench,
    generator: &ValidatedOperationSelection,
    opener: &ValidatedOperationSelection,
    suffix: &str,
    verifier_query: bool,
) {
    let parent = tempfile::tempdir().unwrap();
    let directory = window
        .select_generation_directory(parent.path().to_path_buf())
        .unwrap();
    let sequence = window
        .prepare_generation_qualified(
            generator,
            &format!("generation-conformance-{suffix}"),
            &SelectedGenerationDestination::Selected {
                directory_id: directory.directory_id,
            },
            &format!("generated-parquet-{suffix}"),
            payload(br#"{"scaleFactor":"0.001","tables":["region"],"formats":["parquet"]}"#),
            job_policy(window),
        )
        .unwrap();
    let job_id = window.submit_prepared(sequence).unwrap().job_id.unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    let reference = loop {
        let snapshot = window.poll_job(&job_id).unwrap().unwrap();
        match JobState::try_from(snapshot.state).unwrap() {
            JobState::Succeeded => break snapshot.result.unwrap(),
            JobState::Failed | JobState::Canceled => {
                panic!("Generate failed: {:?}", snapshot.failure)
            }
            _ => {
                assert!(Instant::now() < deadline, "Generate timed out");
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    };
    let fetched = window.fetch_result(&job_id).unwrap().unwrap();
    let private: serde_json::Value = serde_json::from_slice(&fetched.private_result).unwrap();
    if suffix == "b" {
        assert_eq!(
            private["schemaVersion"],
            "prisena-parquet-verifier-generation-result-v1"
        );
    }
    let published = window
        .accept_decoded_result(&job_id, reference)
        .unwrap()
        .published_generation
        .unwrap();
    assert_eq!(published.outputs.len(), 1);
    let output = &published.outputs[0];
    assert_eq!(output.format, "parquet");
    let resolved = window
        .resolve_published_output(&output.output_reference)
        .unwrap();
    assert!(resolved.path.metadata().unwrap().len() > 0);

    let open_id = format!("open-generated-conformance-{suffix}");
    window
        .accept_published_output_source_qualified(opener, &open_id, &output.output_reference)
        .unwrap();
    let submitted = window
        .submit_job(
            "parquet.open.v1",
            &FormatJobTarget::Opening {
                open_request_id: open_id,
            },
            payload(b"{}"),
            job_policy(window),
        )
        .unwrap();
    let opened = finish_open(window, opener, &submitted.job_id.unwrap());
    if verifier_query {
        query_verifier(window, &opened, "5");
    }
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
