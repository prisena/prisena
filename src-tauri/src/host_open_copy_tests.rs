//! Actual accept/dispatch command bodies with a Mock Tauri caller. Only
//! namespace/capture transport and Worker process startup are substitutes;
//! kernel/store, admission, source delivery and event watching are real.
use super::*;
use crate::test_worker::{LifecycleTestAdapter, TestWorker};
use prisena_core::application_settings::{NativeSettings, SettingsStartup};
use prisena_core::connection_registry::ConnectionAuthority;
use prisena_core::host_api::BrowserSourceRequest;
use prisena_core::workspace_browser::application::host_test_support;
use prisena_format_plugin_host::contract::{
    OperationAuthorityKindV1, OperationClassV1, PlatformIdentity,
    lifecycle_test_operation_catalog_v1,
};
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterResult, FormatWorkerAdapter, JobExecutionContext,
};
use serde_json::Value;
use std::os::unix::fs::{DirBuilderExt, FileExt, PermissionsExt};
use std::sync::atomic::AtomicUsize;
use std::time::{Duration, Instant};
use tauri::test::{MockRuntime, mock_builder, mock_context, noop_assets};
use tauri::{WebviewUrl, WebviewWindowBuilder};

struct ScopeObserver {
    seen: Arc<AtomicUsize>,
    resume: Mutex<std::sync::mpsc::Receiver<()>>,
    adapter: LifecycleTestAdapter,
}
impl FormatWorkerAdapter for ScopeObserver {
    fn execute(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        let source = job.source.as_ref().expect("Open delivers a source");
        assert!(
            source.is_captured_copy(),
            "Worker must receive captured_copy scope"
        );
        let (file, provenance) = source.captured_copy_file().unwrap();
        assert!(file.path().as_os_str().is_empty());
        assert_eq!(provenance.size, 7);
        context.authorize_read_attempt()?;
        let mut bytes = [0; 7];
        file.descriptor().read_exact_at(&mut bytes, 0).unwrap();
        context.admit_read_completion()?;
        assert_eq!(&bytes, b"copy123");
        self.seen.fetch_add(1, Ordering::Release);
        self.resume
            .lock()
            .unwrap()
            .recv_timeout(Duration::from_secs(10))
            .unwrap();
        self.adapter.execute(job, context)
    }
}

struct Scene {
    _recognition: Box<dyn Send + Sync>,
    app: tauri::App<MockRuntime>,
    window: WebviewWindow<MockRuntime>,
    host: SelectedHostState,
    owner: Arc<Workbench>,
    fixture: host_test_support::CopyFixture,
    request: BrowserSourceRequest,
    seen: Arc<AtomicUsize>,
    resume: Option<std::sync::mpsc::SyncSender<()>>,
    _worker: TestWorker,
    _directory: tempfile::TempDir,
}
impl Scene {
    fn new() -> Self {
        let directory = tempfile::Builder::new()
            .permissions(std::fs::Permissions::from_mode(0o700))
            .tempdir()
            .unwrap();
        let settings = directory.path().join("settings");
        std::fs::create_dir(&settings).unwrap();
        let trust = prisena_core::sftp_settings::SftpHostKeyTrustV1::new(
            "fixture.test",
            22,
            "ssh-ed25519",
            [1; 32],
            1,
            1,
        )
        .unwrap();
        let document = serde_json::json!({
            "format":"prisena.application-settings","schemaVersion":8,"documentRevision":3,
            "connections":[{"connectionId":"connection.fixture","displayName":"Fixture","presentationOrder":0,"connectionRevision":"revision.fixture",
                "access":{"protocol":"sftp","config":{"schemaVersion":1,"host":"fixture.test","port":22,"username":"fixture","authentication":"password"}},
                "credentialBinding":{"bindingId":"binding.fixture","source":{"kind":"vaultStatic"}},"hostKeyTrust":trust}],
            "mountedRoots":[{"mountId":"mount.fixture","connectionId":"connection.fixture","displayName":"Data","root":{"protocol":"sftp","config":{"absolutePath":"/data"}}}],
            "connectionDeletionTombstones":[],"credentialCleanupTombstones":[]
        });
        std::fs::write(
            settings.join("application-settings.json"),
            serde_json::to_vec(&document).unwrap(),
        )
        .unwrap();
        let SettingsStartup::Ready(settings) = NativeSettings::open(&settings).unwrap() else {
            panic!("fixture settings ready");
        };
        let authority = ConnectionAuthority::new(settings);
        let snapshot = authority.snapshot();
        let registry = connection_runtime::ApplicationRegistryState::ready_for_test(authority);
        let mut catalog = lifecycle_test_operation_catalog_v1(&PlatformIdentity {
            operating_system: std::env::consts::OS.into(),
            architecture: std::env::consts::ARCH.into(),
        });
        for operation in &mut catalog.operations {
            if operation.class == OperationClassV1::Open {
                operation
                    .required_authority
                    .push(OperationAuthorityKindV1::CapturedCopyRead);
            }
        }
        let seen = Arc::new(AtomicUsize::new(0));
        let (resume, resumed) = std::sync::mpsc::sync_channel(1);
        let provider = prisena_format_plugin_host::contract::plugin_provider_id("parquet");
        let worker = TestWorker::start_with_catalog_and_group(
            "command-copy",
            Arc::new(ScopeObserver {
                seen: seen.clone(),
                resume: Mutex::new(resumed),
                adapter: LifecycleTestAdapter::default(),
            }),
            catalog.clone(),
            &provider,
        );
        let plugins = format_plugin_runtime::in_process_worker_for_test(&worker, catalog);
        let host = SelectedHostState::default();
        host.inner.browser_fixture.store(true, Ordering::Release);
        let owner = host.workbench("main").unwrap();
        // Mirror the application's initial settings publication before a
        // ready Worker is registered; frozen Jobs carry that exact revision.
        let (revision, settings) =
            tauri::async_runtime::block_on(registry.worker_job_policy()).unwrap();
        host.inner
            .process
            .worker_registry()
            .apply_worker_job_settings(revision, settings)
            .unwrap();

        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(directory.path().join("vault"))
            .unwrap();
        let (vault, fixture, selection) = tauri::async_runtime::block_on(async {
            let vault = crate::credential_vault::CredentialVaultState::unlocked_for_test(
                &directory.path().join("vault"),
            )
            .await;
            let (fixture, selection) = host_test_support::install(
                &owner,
                directory.path(),
                snapshot.mounted_roots[0].clone(),
                snapshot.connections[0].clone(),
            )
            .await
            .unwrap();
            (vault, fixture, selection)
        });
        let app = mock_builder()
            .manage(host.clone())
            .manage(registry)
            .manage(plugins)
            .manage(vault)
            .manage(crate::editor_windows::EditorWindowDirectory::default())
            .build(mock_context(noop_assets()))
            .unwrap();
        let window = WebviewWindowBuilder::new(&app, "main", WebviewUrl::default())
            .build()
            .unwrap();
        let prisena_core::workspace_root::RemoteRootFileOpen::Copy { limit_bytes } =
            prisena_core::workspace_root::RemoteRootFileOpen::captured_copy()
        else {
            panic!("copy capability");
        };
        let request: BrowserSourceRequest = serde_json::from_value(serde_json::json!({
            "workerGroupId":provider,"operationKey":"lifecycle.open","openRequestId":"command-copy-open","selection":selection,
            "copy":{"limitBytes":limit_bytes}
        })).unwrap();
        let recognition = host_test_support::recognition_headroom(&owner, &request.selection);
        Self {
            _recognition: recognition,
            app,
            window,
            host,
            owner,
            fixture,
            request,
            seen,
            resume: Some(resume),
            _worker: worker,
            _directory: directory,
        }
    }

    fn dispatch(&self) -> (FormatDispatchResponse, Arc<Mutex<Vec<Value>>>) {
        let request = serde_json::to_value(&self.request).unwrap();
        let accepted = tauri::async_runtime::block_on(accept_browser_entry_source(
            self.window.clone(),
            self.app.state(),
            self.app.state(),
            self.app.state(),
            serde_json::from_value(request).unwrap(),
        ))
        .unwrap();
        assert!(matches!(
            accepted,
            prisena_core::SourceAcceptance::Opening { .. }
        ));
        let events = Arc::new(Mutex::new(Vec::new()));
        let recorded = events.clone();
        let channel = tauri::ipc::Channel::new(move |body| {
            let tauri::ipc::InvokeResponseBody::Json(body) = body else {
                panic!("JSON Job event");
            };
            recorded
                .lock()
                .unwrap()
                .push(serde_json::from_str(&body).unwrap());
            Ok(())
        });
        let request = serde_json::from_value(serde_json::json!({"operationKey":"lifecycle.open","target":{"kind":"opening","openRequestId":"command-copy-open"},"privatePayload":{}})).unwrap();
        let dispatched = tauri::async_runtime::block_on(dispatch_format_operation(
            self.window.clone(),
            self.app.state(),
            self.app.state(),
            self.app.state(),
            request,
            channel,
        ))
        .unwrap();
        (dispatched, events)
    }
    fn resume_worker(&mut self) {
        if let Some(resume) = self.resume.take() {
            let _ = resume.send(());
        }
    }
}
impl Drop for Scene {
    fn drop(&mut self) {
        self.fixture.set_hold(false);
        self.resume_worker();
        self.host.shutdown();
    }
}

fn wait_events(events: &Mutex<Vec<Value>>, done: impl Fn(&[Value]) -> bool) -> Vec<Value> {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let readings = events.lock().unwrap().clone();
        if done(&readings) {
            return readings;
        }
        assert!(
            Instant::now() < deadline,
            "command events did not settle: {readings:?}"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn is_terminal(event: &Value) -> bool {
    matches!(
        event["kind"].as_str(),
        Some("completed" | "failed" | "canceled")
    )
}

#[test]
fn copy_commands_accept_dispatch_and_deliver_the_captured_scope_in_order() {
    let _serial = crate::local_source_picker::serial_test_guard();
    let mut scene = Scene::new();
    scene.fixture.set_hold(true);
    let (_, events) = scene.dispatch();
    wait_events(&events, |events| {
        events.iter().any(|event| event["state"] == "copyingSource")
    });
    assert_eq!(
        scene.owner.ownership_snapshot().jobs,
        0,
        "copying occupies no Worker Job slot"
    );
    assert_eq!(scene.seen.load(Ordering::Acquire), 0);
    scene.fixture.set_hold(false);
    let during = wait_events(&events, |events| {
        events.iter().any(|event| event["state"] == "running")
    });
    assert_eq!(during[0]["kind"], "submitted");
    assert_eq!(during[1]["kind"], "progress");
    assert_eq!(during[1]["state"], "copyingSource");
    assert_eq!(during[1]["completed"], "0");
    assert_eq!(during[1]["total"], "7");
    assert_eq!(scene.seen.load(Ordering::Acquire), 1);
    scene.resume_worker();
    let terminal = wait_events(&events, |events| events.last().is_some_and(is_terminal));
    assert_eq!(terminal.last().unwrap()["kind"], "completed");
    assert_eq!(
        terminal
            .iter()
            .filter(|event| event["kind"] == "submitted")
            .count(),
        1
    );
    assert_eq!(
        terminal.iter().filter(|event| is_terminal(event)).count(),
        1
    );
}

#[test]
fn copy_command_capture_failure_and_cancel_emit_one_terminal_without_worker_submission() {
    let _serial = crate::local_source_picker::serial_test_guard();
    for cancel in [false, true] {
        let scene = Scene::new();
        scene.fixture.set_failure(!cancel);
        scene.fixture.set_hold(cancel);
        let (dispatched, events) = scene.dispatch();
        wait_events(&events, |events| {
            events.iter().any(|event| event["state"] == "copyingSource")
        });
        if cancel {
            assert_eq!(scene.owner.ownership_snapshot().jobs, 0);
            tauri::async_runtime::block_on(cancel_format_job(
                scene.window.clone(),
                scene.app.state(),
                serde_json::from_value(serde_json::json!({"jobId":dispatched.job_id})).unwrap(),
            ))
            .unwrap();
        }
        let terminal = wait_events(&events, |events| events.last().is_some_and(is_terminal));
        assert_eq!(
            terminal.iter().filter(|event| is_terminal(event)).count(),
            1
        );
        if cancel {
            assert_eq!(terminal.last().unwrap()["kind"], "canceled");
        } else {
            let failed = terminal.last().unwrap();
            assert_eq!(failed["kind"], "failed");
            assert_eq!(failed["code"], "endpointUnavailable");
            assert_eq!(failed["subject"], "capturedCopy");
            assert!(failed.get("diagnostic").is_none());
        }
        assert_eq!(scene.seen.load(Ordering::Acquire), 0);
        assert_eq!(scene.owner.ownership_snapshot().jobs, 0);
    }
}
