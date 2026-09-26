//! Real compiled Parquet packages, separate from the synthetic protocol peers.
//! Prepare a two-plugin development config, then explicitly run this ignored
//! test with PRISENA_PLUGIN_TEST_ROOT naming its platform root and
//! PRISENA_PLUGIN_TEST_B naming the second plugin. The same conformance runs
//! against a second plugin with a registered test driver: expectations follow
//! the capabilities its package actually advertises, and only a plugin that declares the
//! non-shipping verifier controls receives the deterministic hold/fail checks.

mod conformance;

use conformance::{Capabilities, driver, driver_for_provider};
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
    assert_ne!(
        b_plugin, "parquet",
        "B must be a second, independent plugin"
    );
    let a_driver = driver("parquet").expect("A conformance driver");
    let b_driver = driver(&b_plugin).expect("B conformance driver");
    let a_provider = a_driver.provider_id();
    let b_provider = b_driver.provider_id();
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
        .resolve_operation_for_provider(&a_provider, "parquet.open.v1")
        .unwrap();
    let b = harness
        .supervisor
        .resolve_operation_for_provider(&b_provider, "parquet.open.v1")
        .unwrap();
    // Resolve the source-manifest identities against the trusted inventory;
    // optional behavior follows the admitted package, not its plugin name.
    let a_capabilities = Capabilities::admitted(&harness.supervisor, a.worker_group_id());
    let b_capabilities = Capabilities::admitted(&harness.supervisor, b.worker_group_id());
    a_driver.check_capabilities(a_capabilities).unwrap();
    b_driver.check_capabilities(b_capabilities).unwrap();
    let b_query = b_capabilities.query;
    let b_generate = harness
        .supervisor
        .resolve_operation_for_provider(b.worker_group_id(), "parquet.generate.v1");
    assert_eq!(b_generate.is_ok(), b_capabilities.generate);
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
    check_metadata(&window_peer, &session_peer, a_capabilities.metadata);
    check_preview(&window_peer, &session_peer, a_capabilities.preview);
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
    check_metadata(&window_b, &session_b, b_capabilities.metadata);
    check_preview(&window_b, &session_b, b_capabilities.preview);
    if b_query {
        query_count(&window_b, &session_b, "6000");
        assert!(
            window_b
                .submit_session_query(
                    "parquet.query",
                    &session_peer.session_handle,
                    payload(b_driver.query.unwrap().request),
                    job_policy(&window_b),
                )
                .is_err(),
            "B cannot query A's Session"
        );
    } else {
        assert!(
            window_b
                .submit_session_query(
                    "parquet.query",
                    &session_b.session_handle,
                    payload(b"{}"),
                    job_policy(&window_b),
                )
                .is_err(),
            "a Query-less plugin accepts no Query"
        );
    }
    if let Some(controls) = b_driver.controls.filter(|_| b_query) {
        // B provably runs while A executes a complete Query; then the exact
        // cancel and failure land only on B's Jobs.
        let held = submit_query(&window_b, &session_b, controls.hold_request);
        wait_for_phase(&window_b, &held, controls.hold_phase);
        query_count(&window_peer, &session_peer, "6000");
        assert_eq!(job_state(&window_b, &held), JobState::Running);
        assert!(matches!(
            window_b.cancel_job(&held).unwrap(),
            AckDisposition::Fenced | AckDisposition::Accepted
        ));
        assert_eq!(settle(&window_b, &held).0, JobState::Canceled);
        let failed = submit_query(&window_b, &session_b, controls.fail_request);
        let (state, failure) = settle(&window_b, &failed);
        assert_eq!(state, JobState::Failed);
        assert_eq!(failure.as_deref(), Some(controls.failure_code));
        query_count(&window_b, &session_b, "6000");
        query_count(&window_peer, &session_peer, "6000");
    } else if b_query {
        cancel_query_race(&window_b, &session_b);
        query_count(&window_b, &session_b, "6000");
    }
    generate_and_read_back(&window_b, &a_generate, &b, "a", b_query);
    if let Ok(b_generate) = b_generate {
        generate_and_read_back(&window_b, &b_generate, &b, "b", b_query);
    }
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
    if b_query {
        query_count(&window_b, &session_b, "6000");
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

    // B fails independently as well: A's new epoch keeps serving, B's old
    // Session is not reused, and only an explicit retry and Open restart B.
    let pid_a_restarted = *after_retry.iter().find(|pid| **pid != pid_b).unwrap();
    assert_eq!(unsafe { libc::kill(pid_b, libc::SIGKILL) }, 0);
    let failed = wait_directory(&harness.supervisor, |directory| {
        directory.workers.iter().any(|entry| {
            entry.verified_worker_group_id.as_deref() == Some(b.worker_group_id())
                && entry.status == WorkerAvailabilityStatusV1::Failed
                && entry.recovery == WorkerRecoveryStateV1::Retryable
        })
    });
    assert!(restarted.connection.is_live());
    let a_after_b_loss = open(&window_peer, &a, "open-a-after-b-loss");
    assert_eq!(
        a_after_b_loss.worker.epoch_reference,
        restarted.epoch_reference
    );
    query_count(&window_peer, &a_after_b_loss, "6000");
    if b_query {
        assert!(
            query_refused(&window_b, &session_b),
            "B's lost Session must not serve a Query"
        );
    }
    assert!(
        harness
            .supervisor
            .begin_validated_operation_request(&b, "no-auto-replay-b")
            .is_err()
    );
    let failed_b = failed
        .workers
        .iter()
        .find(|entry| entry.verified_worker_group_id.as_deref() == Some(b.worker_group_id()))
        .unwrap();
    harness
        .supervisor
        .retry_failed_entry(
            &failed_b.entry_reference,
            failed_b.state_revision.parse().unwrap(),
        )
        .unwrap();
    let retry_b = harness
        .supervisor
        .begin_validated_operation_request(&b, window_b.window_id())
        .unwrap();
    let restarted_b = harness.supervisor.wait_for_request(&retry_b).unwrap();
    register(&registry, &restarted_b);
    assert_ne!(restarted_b.epoch_reference, ready_b.epoch_reference);
    let reopened_b = open(&window_b, &b, "explicit-open-b-after-retry");
    assert_eq!(
        reopened_b.worker.epoch_reference,
        restarted_b.epoch_reference
    );
    if b_query {
        query_count(&window_b, &reopened_b, "6000");
    }
    let after_b_retry = worker_pids();
    assert_eq!(after_b_retry.len(), 2);
    assert!(after_b_retry.contains(&pid_a_restarted));
    assert!(!after_b_retry.contains(&pid_b));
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
        .join("../..")
        .join(
            driver_for_provider(selected.worker_group_id())
                .unwrap()
                .fixture,
        )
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
            payload(
                driver_for_provider(selected.worker_group_id())
                    .unwrap()
                    .open
                    .request,
            ),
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
    finish_open(window, selected, &job_id, 6000)
}

fn finish_open(
    window: &Workbench,
    selected: &ValidatedOperationSelection,
    job_id: &str,
    expected_rows: u64,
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
    let case = driver_for_provider(selected.worker_group_id())
        .unwrap()
        .open;
    driver_for_provider(selected.worker_group_id())
        .unwrap()
        .validate_wire("parquet.open.v1", "result", &result)
        .unwrap();
    (case.verify)(&result, expected_rows).expect("plugin Open oracle");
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

fn check_metadata(window: &Workbench, session: &HostSessionAttachment, admitted: bool) {
    let driver = driver_for_provider(&session.worker.worker_group_id).unwrap();
    let request = driver
        .metadata
        .map_or(b"{}".as_slice(), |case| case.request);
    let result = window.project_retained(
        "parquet.schema.v1",
        &session.session_handle,
        payload(request),
    );
    if admitted {
        let result = result.expect("declared Metadata Preview succeeds");
        let value = serde_json::from_slice(result.as_bytes()).unwrap();
        driver
            .validate_wire("parquet.schema.v1", "result", &value)
            .unwrap();
        (driver.metadata.unwrap().verify)(&value, 6000).expect("plugin Metadata Preview oracle");
    } else {
        assert!(result.is_err(), "absent Metadata Preview cannot succeed");
    }
}

fn check_preview(window: &Workbench, session: &HostSessionAttachment, admitted: bool) {
    let driver = driver_for_provider(&session.worker.worker_group_id).unwrap();
    let request = driver.preview.map_or(b"{}".as_slice(), |case| case.request);
    let submitted = window.submit_job(
        "parquet.preview.v1",
        &FormatJobTarget::Session {
            session_handle: session.session_handle.clone(),
        },
        payload(request),
        job_policy(window),
    );
    if !admitted {
        assert!(submitted.is_err(), "absent Data Preview accepts no Job");
        return;
    }
    let job_id = submitted.unwrap().job_id.unwrap();
    assert_eq!(settle(window, &job_id).0, JobState::Succeeded);
    let receipt = window.poll_job(&job_id).unwrap().unwrap().result.unwrap();
    let result = window.fetch_result(&job_id).unwrap().unwrap();
    let value = serde_json::from_slice(&result.private_result).unwrap();
    driver
        .validate_wire("parquet.preview.v1", "result", &value)
        .unwrap();
    (driver.preview.unwrap().verify)(&value, 6000).expect("plugin Data Preview oracle");
    window.accept_decoded_result(&job_id, receipt).unwrap();
}

fn submit_query(window: &Workbench, session: &HostSessionAttachment, request: &[u8]) -> String {
    window
        .submit_session_query(
            "parquet.query",
            &session.session_handle,
            payload(request),
            job_policy(window),
        )
        .unwrap()
        .job_id
        .unwrap()
}

fn job_state(window: &Workbench, job_id: &str) -> JobState {
    JobState::try_from(window.poll_job(job_id).unwrap().unwrap().state).unwrap()
}

/// Waits for a terminal state and returns it with any safe failure code.
fn settle(window: &Workbench, job_id: &str) -> (JobState, Option<String>) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let snapshot = window.poll_job(job_id).unwrap().unwrap();
        let state = JobState::try_from(snapshot.state).unwrap();
        if matches!(
            state,
            JobState::Succeeded | JobState::Failed | JobState::Canceled
        ) {
            return (state, snapshot.failure.and_then(|failure| failure.code));
        }
        assert!(Instant::now() < deadline, "Job did not settle");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// A deterministic phase acknowledgement, never a sleep, proves a running Job.
fn wait_for_phase(window: &Workbench, job_id: &str, phase: &str) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let snapshot = window.poll_job(job_id).unwrap().unwrap();
        if snapshot
            .progress
            .as_ref()
            .and_then(|progress| progress.phase.as_deref())
            == Some(phase)
        {
            assert_eq!(
                JobState::try_from(snapshot.state).unwrap(),
                JobState::Running
            );
            return;
        }
        assert!(
            Instant::now() < deadline,
            "Job never acknowledged {phase}: {:?}",
            snapshot.failure
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn query_refused(window: &Workbench, session: &HostSessionAttachment) -> bool {
    let case = driver_for_provider(&session.worker.worker_group_id)
        .unwrap()
        .query
        .unwrap();
    let Ok(submitted) = window.submit_session_query(
        "parquet.query",
        &session.session_handle,
        payload(case.request),
        job_policy(window),
    ) else {
        return true;
    };
    let Some(job_id) = submitted.job_id else {
        return true;
    };
    settle(window, &job_id).0 != JobState::Succeeded
}

/// One complete Query; the common envelope is checked for every plugin and
/// its producer supplies the required private-value oracle.
fn query_count(window: &Workbench, session: &HostSessionAttachment, expected_count: &str) {
    let case = driver_for_provider(&session.worker.worker_group_id)
        .unwrap()
        .query
        .expect("admitted Query has a private oracle");
    let job_id = submit_query(window, session, case.request);
    let deadline = Instant::now() + Duration::from_secs(30);
    let receipt = loop {
        let snapshot = window.poll_job(&job_id).unwrap().unwrap();
        match JobState::try_from(snapshot.state).unwrap() {
            JobState::Succeeded => break snapshot.result.unwrap(),
            JobState::Failed | JobState::Canceled => {
                panic!("Query failed: {:?}", snapshot.failure)
            }
            _ => {
                assert!(Instant::now() < deadline, "Query timed out");
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    };
    let envelope: serde_json::Value =
        serde_json::from_slice(receipt.query_run_envelope_json.as_deref().unwrap()).unwrap();
    assert_eq!(envelope["resultCoverage"]["totalRows"], 1);
    assert_eq!(envelope["resultCoverage"]["completeExecution"], true);
    let result = window.fetch_result(&job_id).unwrap().unwrap();
    let private: serde_json::Value = serde_json::from_slice(&result.private_result).unwrap();
    driver_for_provider(&session.worker.worker_group_id)
        .unwrap()
        .validate_wire("parquet.query.v1", "result", &private)
        .unwrap();
    (case.verify)(&private, expected_count.parse().unwrap()).expect("plugin Query oracle");
    window.accept_decoded_result(&job_id, receipt).unwrap();
}

fn cancel_query_race(window: &Workbench, session: &HostSessionAttachment) {
    let case = driver_for_provider(&session.worker.worker_group_id)
        .unwrap()
        .query
        .unwrap();
    let sequence = window
        .prepare_session_query(
            "parquet.query",
            &session.session_handle,
            payload(case.request),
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
                let fetched = window.fetch_result(&job_id).unwrap().unwrap();
                let private = serde_json::from_slice(&fetched.private_result).unwrap();
                (case.verify)(&private, 6000).expect("completed cancel-race Query oracle");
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
    opener_queries: bool,
) {
    let case = driver_for_provider(generator.worker_group_id())
        .unwrap()
        .generate
        .expect("admitted Generate has a private oracle");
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
            payload(case.request),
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
    driver_for_provider(generator.worker_group_id())
        .unwrap()
        .validate_wire("parquet.generate.v1", "result", &private)
        .unwrap();
    (case.verify)(&private, 5).expect("plugin Generate oracle");
    let published = window
        .accept_decoded_result(&job_id, reference)
        .unwrap()
        .published_generation
        .unwrap();
    assert_eq!(published.outputs.len(), 1);
    let output = &published.outputs[0];
    assert_eq!(output.format, "parquet");
    assert_eq!(output.row_count, 5);
    let resolved = window
        .resolve_published_output(&output.output_reference)
        .unwrap();
    assert!(resolved.path.metadata().unwrap().len() > 0);
    (driver_for_provider(generator.worker_group_id())
        .unwrap()
        .read_generated
        .unwrap())(&resolved.path)
    .expect("independent generated-output oracle");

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
            payload(
                driver_for_provider(opener.worker_group_id())
                    .unwrap()
                    .open
                    .request,
            ),
            job_policy(window),
        )
        .unwrap();
    let opened = finish_open(window, opener, &submitted.job_id.unwrap(), 5);
    if opener_queries {
        query_count(window, &opened, "5");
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
