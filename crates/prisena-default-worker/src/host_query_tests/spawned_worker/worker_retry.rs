//! Exercise Retry against an atomically replaced local Worker executable.

use std::fs;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use prisena_core::SelectedHostErrorCode;
use prisena_format_plugin_contract::{StartupAdmissionDiagnosticCode, WorkerDescriptionV1};
use prisena_model::document::OpenDocumentResultV1;
use serde_json::json;

use super::*;

const CSV_OPEN: &str = "csv.open.v1";
const REBUILT_WARNING: &str = "Retry probe rebuilt. ";

struct RetryProbe {
    source: PathBuf,
    directory: PathBuf,
    executable: PathBuf,
    csv: PathBuf,
}

impl RetryProbe {
    fn new() -> Self {
        let source = PathBuf::from(
            std::env::var_os("PRISENA_RETRY_PROBE_DIRECTORY")
                .expect("set PRISENA_RETRY_PROBE_DIRECTORY to the prepared matching Worker builds"),
        )
        .canonicalize()
        .unwrap();
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "prisena-worker-retry-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir(&directory).unwrap();
        let probe = Self {
            executable: directory.join("prisena-default-worker"),
            csv: directory.join("retry.csv"),
            directory,
            source,
        };
        probe.install("worker-baseline");
        fs::write(&probe.csv, b"name\nAlpha\nBeta\n").unwrap();
        probe
    }

    fn install(&self, name: &str) {
        let staged = self.directory.join("next-worker");
        fs::copy(self.source.join(name), &staged).unwrap();
        fs::rename(staged, &self.executable).unwrap();
    }

    fn describe(&self, name: &str) -> WorkerDescriptionV1 {
        let output = Command::new(self.source.join(name))
            .arg("--describe")
            .output()
            .unwrap();
        assert!(output.status.success());
        serde_json::from_slice(&output.stdout).unwrap()
    }

    fn spawn(&self, plugin: &str) -> HostedPlugin {
        HostedPlugin(
            HostedWorker::spawn(&self.executable, &native_platform(), plugin, true).unwrap(),
        )
    }

    fn open_csv(&self, workbench: &Workbench, request_id: &str) -> (String, OpenDocumentResultV1) {
        let (session, bytes) = open_in(workbench, CSV_OPEN, request_id, &self.csv, b"{}").unwrap();
        let document: OpenDocumentResultV1 = serde_json::from_slice(&bytes).unwrap();
        document.validate().unwrap();
        (session, document)
    }
}

impl Drop for RetryProbe {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.directory);
    }
}

fn stop_worker(hosted: &HostedPlugin, pid: libc::pid_t) -> WorkerCapabilityEntryV1 {
    // The caller obtained this PID from its own confined Workers before replacement.
    assert_eq!(unsafe { libc::kill(pid, libc::SIGKILL) }, 0);
    let failed = wait_for_entry(hosted.spawned(), |entry| {
        entry.status == WorkerAvailabilityStatusV1::Failed
            && entry.recovery == WorkerRecoveryStateV1::Retryable
    });
    assert!(failed.epoch_reference.is_none());
    assert!(!process_exists(pid));
    failed
}

fn retry(hosted: &HostedPlugin, failed: &WorkerCapabilityEntryV1) {
    hosted
        .spawned()
        .supervisor
        .retry_failed_entry(
            &failed.entry_reference,
            failed.state_revision.parse().unwrap(),
        )
        .unwrap();
}

fn query_request(sql: &str) -> PrivateFormatPayload {
    PrivateFormatPayload::new(
        serde_json::to_vec(&json!({"sql": sql, "captureProfile": {"runtimeMetrics": "off"}}))
            .unwrap(),
    )
    .unwrap()
}

#[test]
#[ignore = "requires locally built, matching Retry probe Worker artifacts"]
fn spawned_retry_admits_only_the_new_csv_epoch_and_keeps_parquet_live() {
    let _serial = one_spawned_worker_at_a_time();
    let probe = RetryProbe::new();
    assert_eq!(
        probe.describe("worker-baseline"),
        probe.describe("worker-rebuilt")
    );
    let hosted = probe.spawn("csv");
    let [csv_pid] = worker_children(&probe.executable).try_into().unwrap();
    let (old_session, before) = probe.open_csv(&hosted.workbench, "retry-csv-in-first-window");
    assert!(
        before
            .overview
            .warnings
            .iter()
            .any(|w| w.starts_with("No delimiter gave"))
    );
    assert!(
        !before
            .overview
            .warnings
            .iter()
            .any(|w| w.starts_with(REBUILT_WARNING))
    );
    let initial = hosted
        .spawned()
        .supervisor
        .worker_log_snapshot(&hosted.spawned().entry_reference, None)
        .unwrap()
        .unwrap();
    let second_window = hosted
        .process
        .create_workbench("window-retry-peer")
        .unwrap();
    let (peer_session, _) = probe.open_csv(&second_window, "retry-csv-in-second-window");

    let parquet = acquire(&hosted.spawned().supervisor, "parquet.open.v1");
    prisena_plugin_harness::register(&hosted.process, &parquet).unwrap();
    let (parquet_session, _) = open_in(
        &hosted.workbench,
        "parquet.open.v1",
        "retry-parquet",
        &demo_fixture(),
        b"{}",
    )
    .unwrap();
    let [parquet_pid] = worker_children(&probe.executable)
        .into_iter()
        .filter(|pid| *pid != csv_pid)
        .collect::<Vec<_>>()
        .try_into()
        .unwrap();

    let holding = hosted
        .workbench
        .submit_session_query(
            "csv.query",
            &old_session,
            query_request("/* prisena-test:hold */ SELECT COUNT(*) FROM data"),
            HostedPlugin::policy(),
        )
        .unwrap();
    wait_for_in(&hosted.workbench, &holding, |snapshot| {
        state(snapshot) == JobState::Running
            && snapshot
                .progress
                .as_ref()
                .and_then(|progress| progress.phase.as_deref())
                == Some("hold")
    });

    probe.install("worker-rebuilt");
    let failed = stop_worker(&hosted, csv_pid);
    assert_eq!(worker_children(&probe.executable), [parquet_pid]);
    for (window, session) in [
        (&hosted.workbench, &old_session),
        (&second_window, &peer_session),
    ] {
        assert_eq!(
            window.session_presentation(session).unwrap().state,
            SessionPresentationState::Lost
        );
    }
    assert_eq!(
        hosted.workbench.poll_job(&holding).unwrap_err().code,
        SelectedHostErrorCode::WorkerEpochFailed
    );
    assert_eq!(
        hosted.workbench.cancel_job(&holding).unwrap_err().code,
        SelectedHostErrorCode::WorkerEpochFailed
    );
    assert!(parquet.connection.is_live());

    retry(&hosted, &failed);
    second_window.shutdown().unwrap();
    assert_eq!(second_window.ownership_snapshot().sessions, 0);
    let ready = acquire(&hosted.spawned().supervisor, CSV_OPEN);
    assert_eq!(ready.entry_reference, failed.entry_reference);
    assert_ne!(
        Some(ready.epoch_reference.as_str()),
        initial.epoch_reference.as_deref()
    );
    prisena_plugin_harness::register(&hosted.process, &ready).unwrap();
    assert_eq!(
        hosted.workbench.poll_job(&holding).unwrap_err().code,
        SelectedHostErrorCode::WorkerEpochFailed
    );
    assert_eq!(
        hosted.workbench.cancel_job(&holding).unwrap_err().code,
        SelectedHostErrorCode::WorkerEpochFailed
    );
    let old_call = hosted
        .workbench
        .submit_session_query(
            "csv.query",
            &old_session,
            query_request("SELECT COUNT(*) FROM data"),
            HostedPlugin::policy(),
        )
        .unwrap_err();
    assert_eq!(old_call.code, SelectedHostErrorCode::WorkerEpochFailed);
    let (new_session, after) = probe.open_csv(&hosted.workbench, "retry-csv-after-rebuild");
    assert_ne!(new_session, old_session);
    assert!(
        after
            .overview
            .warnings
            .iter()
            .any(|w| w.starts_with(REBUILT_WARNING))
    );
    let old_log = hosted
        .spawned()
        .supervisor
        .select_worker_log(
            &ready.entry_reference,
            Some(initial.attempt),
            initial.epoch_reference.as_deref(),
        )
        .unwrap()
        .unwrap();
    assert!(old_log.snapshot.records.iter().any(|record| matches!(
        record.event,
        WorkerLogEvent::Exited {
            exit: WorkerExit::Signal(libc::SIGKILL),
            ..
        }
    )));
    assert_ne!(old_log.latest_attempt, initial.attempt);
    let workers = worker_children(&probe.executable);
    assert_eq!(workers.len(), 2);
    assert!(workers.contains(&parquet_pid));
    assert_eq!(
        hosted
            .workbench
            .session_presentation(&parquet_session)
            .unwrap()
            .state,
        SessionPresentationState::Live,
    );
    assert!(
        !hosted
            .workbench
            .project_retained(
                "parquet.schema.v1",
                &parquet_session,
                PrivateFormatPayload::new(b"{}".to_vec()).unwrap(),
            )
            .unwrap()
            .as_bytes()
            .is_empty()
    );
    drop(hosted);
    assert!(worker_children(&probe.executable).is_empty());
}

#[test]
#[ignore = "requires locally built catalog, private schema and Build Identity replacement artifacts"]
fn spawned_retry_refuses_changed_startup_contracts() {
    let _serial = one_spawned_worker_at_a_time();
    for (replacement, plugin_id) in [
        ("worker-catalog-change", "csv"),
        ("worker-build-id-change", "csv"),
        ("worker-wire-schema-change", "parquet"),
        ("worker-native-schema-change", "csv"),
    ] {
        let probe = RetryProbe::new();
        let baseline = probe.describe("worker-baseline");
        let changed = probe.describe(replacement);
        let build_changed = replacement == "worker-build-id-change";
        let catalog_changed = replacement == "worker-catalog-change";
        assert_eq!(baseline.build_id != changed.build_id, build_changed);
        if build_changed || catalog_changed {
            assert_eq!(baseline.plugins == changed.plugins, build_changed);
        } else {
            let index = baseline
                .plugins
                .iter()
                .position(|p| p.id == plugin_id)
                .unwrap();
            let mut expected = baseline.clone();
            assert_ne!(
                expected.plugins[index].private_payload_schema_sha256,
                changed.plugins[index].private_payload_schema_sha256
            );
            expected.plugins[index].private_payload_schema_sha256 =
                changed.plugins[index].private_payload_schema_sha256.clone();
            assert_eq!(expected, changed);
        }
        let hosted = probe.spawn(plugin_id);
        let old_session = if plugin_id == "parquet" {
            open_in(
                &hosted.workbench,
                "parquet.open.v1",
                "retry-parquet-incompatible",
                &demo_fixture(),
                b"{}",
            )
            .unwrap()
            .0
        } else {
            probe
                .open_csv(&hosted.workbench, "retry-csv-incompatible")
                .0
        };
        let [pid] = worker_children(&probe.executable).try_into().unwrap();
        probe.install(replacement);
        let failed = stop_worker(&hosted, pid);
        retry(&hosted, &failed);
        let refused = wait_for_entry(hosted.spawned(), |entry| {
            entry.status == WorkerAvailabilityStatusV1::Failed
                && entry.recovery == WorkerRecoveryStateV1::RepairRequired
        });
        assert!(refused.epoch_reference.is_none());
        let diagnostic = refused.diagnostics.last().unwrap();
        assert_eq!(
            diagnostic.code,
            StartupAdmissionDiagnosticCode::WorkerIdentityMismatch
        );
        if build_changed {
            assert!(diagnostic.subject.contains(&baseline.build_id));
            assert!(diagnostic.subject.contains(&changed.build_id));
        } else {
            assert_eq!(diagnostic.subject, plugin_id);
        }
        assert!(worker_children(&probe.executable).is_empty());
        assert_eq!(
            hosted
                .workbench
                .session_presentation(&old_session)
                .unwrap()
                .state,
            SessionPresentationState::Lost
        );
    }
}
