//! Exercise the production Tauri snapshot and unlock-await seam with committed
//! edits during a suspended native-sheet future. No UI, socket or secret data.
use super::*;
use prisena_core::connection_registry::NativeCredentialStore;
use prisena_core::host_api::HdfsMountedRootCheckRequest;
use prisena_core::workspace_browser::application::HdfsRootActivationSeed;
use prisena_core::workspace_browser::wire::BrowserCommandRefusal;
use std::sync::atomic::{AtomicUsize, Ordering};

// The actual production selection is process-frozen. Keep the original unlock
// assertions in explicit opt-in child processes instead of adding a test bypass.
fn run_in_opt_in_child(name: &str) -> bool {
    const CASE: &str = "PRISENA_HDFS_ROOT_OPT_IN_CASE";
    if std::env::var(CASE).as_deref() == Ok(name) {
        return false;
    }
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .arg("--exact")
        .arg(format!(
            "connection_runtime::hdfs_root_unlock_tests::{name}"
        ))
        .arg("--nocapture")
        .env(CASE, name)
        .env("PRISENA_STORAGE_BROWSER", "1")
        .env_remove("PRISENA_STORAGE_BROWSER_LEGACY")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{name}\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    true
}

pub(super) fn fixture() -> (
    tempfile::TempDir,
    ApplicationRegistryState,
    Arc<AtomicUsize>,
) {
    let directory = tempfile::tempdir().unwrap();
    let document = serde_json::json!({
        "format":"prisena.application-settings","schemaVersion":6,"documentRevision":0,
        "connections":[{"connectionId":"alice","connectionRevision":"revision.alice",
            "displayName":"Alice","presentationOrder":0,
            "access":{"protocol":"hdfs","config":{
                "schemaVersion":1,"realm":"PRISENA.TEST","clientPrincipal":"alice@PRISENA.TEST",
                "kdcEndpoints":[{"host":"127.0.0.1","port":18088}],
                "nameNode":{"endpoint":{"host":"127.0.0.1","port":18020},"servicePrincipal":"nn/fixture.test@PRISENA.TEST"},
                "dataNodeMappings":[{"advertisedEndpoint":{"host":"127.0.0.1","port":19866},"connectEndpoint":{"host":"127.0.0.1","port":19868},"servicePrincipal":"dn/fixture.test@PRISENA.TEST"}],
                "protection":"aes256Sha2GssapiPrivacyV1"}},
            "credentialBinding":{"bindingId":"binding.alice","source":{"kind":"vaultStatic"}}}],
        "mountedRoots":[],"connectionDeletionTombstones":[],"credentialCleanupTombstones":[]
    });
    std::fs::write(
        directory.path().join("application-settings.json"),
        serde_json::to_vec(&document).unwrap(),
    )
    .unwrap();
    let SettingsStartup::Ready(settings) = NativeSettings::open(directory.path()).unwrap() else {
        panic!("ready isolated settings")
    };
    let keytab_reads = Arc::new(AtomicUsize::new(0));
    let reads = keytab_reads.clone();
    let store = NativeCredentialStore::new(
        |_, _| async { Ok(()) },
        |_| async { Err(NativeCredentialStoreError::Unavailable) },
        |_| async { Ok(()) },
    )
    .with_hdfs_read(move |hold| {
        let reads = reads.clone();
        async move {
            reads.fetch_add(1, Ordering::SeqCst);
            Ok(hold.complete(Err(NativeCredentialStoreError::Unavailable)))
        }
    });
    let mut authority = ConnectionAuthority::new_with_native_credential_store(settings, store);
    authority
        .apply(ConnectionChangeIntent::CreateHdfsMountedRoot {
            expected_document_revision: 0,
            connection_id: "alice".into(),
            display_name: "Alice".into(),
            root: serde_json::from_value(serde_json::json!({"absolutePath":"/a"})).unwrap(),
        })
        .unwrap();
    (
        directory,
        ApplicationRegistryState::ready_for_test(authority),
        keytab_reads,
    )
}

async fn edit(registry: &ApplicationRegistryState, mount: &str, path: &str) {
    let mut runtime = registry.runtime.lock().await;
    let authority = ready_authority(&mut runtime).unwrap();
    let revision = authority.snapshot().document_revision;
    authority
        .apply(ConnectionChangeIntent::UpdateHdfsMountedRoot {
            expected_document_revision: revision,
            mount_id: mount.into(),
            display_name: "Alice".into(),
            root: serde_json::from_value(serde_json::json!({"absolutePath":path})).unwrap(),
        })
        .unwrap();
}

#[tokio::test]
async fn tauri_hdfs_root_open_accepts_native_unlock_without_the_other_protocol_gate() {
    if run_in_opt_in_child(
        "tauri_hdfs_root_open_accepts_native_unlock_without_the_other_protocol_gate",
    ) {
        return;
    }
    let (_directory, registry, reads) = fixture();
    let mount_id = {
        let runtime = registry.runtime.lock().await;
        ready_authority_ref(&runtime)
            .unwrap()
            .snapshot()
            .mounted_roots[0]
            .mount_id
            .clone()
    };
    let (mount, connection, capture) = registry.mounted_root_action(&mount_id).await.unwrap();
    let capture = capture.unwrap();
    let unlocks = AtomicUsize::new(0);
    // An already-unlocked native vault completes here immediately. The HDFS
    // entry uses this paid helper, not ensure_connection_credentials's S3 /
    // SFTP / FTPS gate. No keytab acquisition is part of opening the Root.
    crate::remote_roots::await_hdfs_root_unlock(&capture, 0, async {
        unlocks.fetch_add(1, Ordering::SeqCst);
        Ok(true)
    })
    .await
    .unwrap();
    let seed = HdfsRootActivationSeed::from_capture(capture).unwrap();
    let prepared = prisena_core::workspace_root::SelectedWorkspaceRegistry::prepare_browser_remote(
        prisena_core::workspace_root::RemoteRootFacts {
            mount_id: mount.mount_id,
            connection_id: connection.connection_id,
            connection_name: connection.display_name,
            connection_revision: connection.connection_revision,
            transport: prisena_core::workspace_root::RemoteRootTransport::HdfsGssapiPrivacy,
            file_open: prisena_core::workspace_root::RemoteRootFileOpen::None,
        },
        mount.display_name,
        "hdfs://127.0.0.1:18020/a".into(),
        prisena_core::workspace_root::RemoteRecognition::default(),
    )
    .with_hdfs_activation(seed)
    .unwrap();
    drop(prepared);
    assert_eq!(unlocks.load(Ordering::SeqCst), 1);
    assert_eq!(reads.load(Ordering::SeqCst), 0);
    assert_eq!(
        registry
            .hdfs_browser_preflight("alice", "revision.alice")
            .await
            .unwrap()
            .used,
        0
    );
}

#[tokio::test]
async fn tauri_hdfs_root_unlock_keeps_original_scope_for_open_and_check_through_a_b_and_aba() {
    if run_in_opt_in_child(
        "tauri_hdfs_root_unlock_keeps_original_scope_for_open_and_check_through_a_b_and_aba",
    ) {
        return;
    }
    for check in [false, true] {
        for aba in [false, true] {
            let (_directory, registry, reads) = fixture();
            let mount_id = {
                let runtime = registry.runtime.lock().await;
                ready_authority_ref(&runtime)
                    .unwrap()
                    .snapshot()
                    .mounted_roots[0]
                    .mount_id
                    .clone()
            };
            let (mount, connection, capture) =
                registry.mounted_root_action(&mount_id).await.unwrap();
            let capture = capture.unwrap();
            assert!(capture.matches(&mount, &connection));
            let master_unlocks = Arc::new(AtomicUsize::new(0));
            let unlocks = master_unlocks.clone();
            let (entered, waiting) = tokio::sync::oneshot::channel();
            let (resume, resumed) = tokio::sync::oneshot::channel();
            let task_registry = registry.clone();
            let request = HdfsMountedRootCheckRequest {
                request_id: "root.check".into(),
                mount_id: mount_id.clone(),
                connection_revision: connection.connection_revision,
            };
            let task = tokio::spawn(async move {
                let unlocked =
                    crate::remote_roots::await_hdfs_root_unlock(&capture, 0, async move {
                        entered.send(()).unwrap();
                        resumed.await.unwrap();
                        unlocks.fetch_add(1, Ordering::SeqCst);
                        Ok(true)
                    })
                    .await;
                assert_eq!(unlocked, Err(HdfsAccessFailure::Authority));
                if check {
                    let owner = Arc::new(
                        Arc::new(prisena_core::ProcessWorkbenchRuntime::default())
                            .create_workbench("hdfs-unlock-test")
                            .unwrap(),
                    );
                    // Even a caller continuing after the failed precondition
                    // cannot re-capture B (or a new A) inside the Core checker.
                    assert!(matches!(
                        prisena_core::workspace_browser::application::check_hdfs_mounted_root(
                            &task_registry,
                            owner,
                            request,
                            capture,
                            unlocked,
                        )
                        .await,
                        Err(BrowserCommandRefusal::StaleDirectoryBinding)
                    ));
                } else {
                    assert!(matches!(
                        HdfsRootActivationSeed::from_capture(capture),
                        Err(HdfsAccessFailure::Authority)
                    ));
                }
            });
            waiting.await.unwrap();
            edit(&registry, &mount_id, "/b").await;
            if aba {
                edit(&registry, &mount_id, "/a").await;
            }
            resume.send(()).unwrap();
            task.await.unwrap();
            assert_eq!(master_unlocks.load(Ordering::SeqCst), 1);
            assert_eq!(
                reads.load(Ordering::SeqCst),
                0,
                "master unlock is not an HDFS keytab read"
            );
            let budget = registry
                .hdfs_browser_preflight("alice", "revision.alice")
                .await
                .unwrap();
            assert_eq!(
                budget.used, 0,
                "no acquisition admitted, hence no KDC or NN IO"
            );
        }
    }
}
