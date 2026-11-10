//! Offline HD-6 application composition: real registry, KDC test peer, admitted
//! leaf directory/listing values, Driver and actual actor retirement. No socket.
use super::*;
use crate::connection_registry::hdfs_access::discovery::{TestBackend, TestListingScript};
use crate::connection_registry::hdfs_access::tests::{Gate, peer};
use crate::host_api::HdfsMountedRootCheckRequest;
use crate::workspace_browser::application::{BrowserMountAccess, check_hdfs_mounted_root};
use crate::workspace_browser::wire::BrowserCommandRefusal;
use std::sync::atomic::AtomicUsize;

mod activation;

#[derive(Clone)]
struct Registry {
    fixture: Arc<tokio::sync::Mutex<Fixture>>,
    backend: Arc<TestBackend>,
    host: tokio::runtime::Handle,
    accounts: Arc<Mutex<Vec<ledger::OperationAccount>>>,
}
impl BrowserMountAccess for Registry {
    async fn hdfs_mount_scope(
        &self,
        mount: &str,
        revision: &str,
        account: &ledger::RootAccount,
    ) -> Result<HdfsMountScope> {
        self.fixture
            .lock()
            .await
            .authority
            .capture_hdfs_mount_scope(mount, revision, account)
    }
    async fn reacquire(
        &self,
        _: SessionAccessIntent,
    ) -> std::result::Result<AccessLease, ConnectionAuthorityError> {
        panic!("HDFS must not reacquire an S3 lease")
    }
    async fn acquire(
        &self,
        _: AccessIntent,
    ) -> std::result::Result<AccessLease, ConnectionAuthorityError> {
        panic!("HDFS must not acquire an S3 lease")
    }
    async fn configuration(
        &self,
        id: &str,
    ) -> std::result::Result<(MountedRootProjection, ConnectionProjection), BrowserCommandRefusal>
    {
        let snapshot = self.fixture.lock().await.authority.snapshot();
        let mount = snapshot
            .mounted_roots
            .iter()
            .find(|mount| mount.mount_id == id)
            .cloned()
            .ok_or(BrowserCommandRefusal::StaleDirectoryBinding)?;
        let connection = snapshot
            .connections
            .into_iter()
            .find(|connection| connection.connection_id == mount.connection_id)
            .ok_or(BrowserCommandRefusal::StaleDirectoryBinding)?;
        Ok((mount, connection))
    }
    async fn hdfs_discovery_runtime(
        &self,
    ) -> Result<crate::connection_registry::HdfsDiscoveryRuntime> {
        Ok(crate::connection_registry::HdfsDiscoveryRuntime {
            host: self.host.clone(),
        })
    }
    async fn hdfs_discovery_budget(
        &self,
        connection: &str,
        revision: &str,
        binding: &str,
        account: &ledger::RootAccount,
    ) -> Result<HdfsDiscoveryBudget> {
        self.fixture
            .lock()
            .await
            .authority
            .hdfs_discovery_budget(connection, revision, binding, account)
    }
    fn begin_hdfs_discovery(&self, request: HdfsDiscoveryRequest) -> Result<HdfsDiscoveryBegin> {
        let registry = self.clone();
        request.prepare(move |request| async move {
            let mut fixture = registry.fixture.lock().await;
            let mut operation = request.begin_native(&mut fixture.authority)?;
            operation.discovery_backend = Some(if registry.accounts.lock().unwrap().is_empty() {
                registry.backend.clone()
            } else {
                Arc::new(TestBackend {
                    io: peer::Peer::new(&operation.identity.connection_id),
                    gate: Gate::default(),
                    stage: usize::MAX,
                    reached: AtomicUsize::new(0),
                    calls: AtomicUsize::new(0),
                    failure: NnFailure::Protocol,
                    retire_hold: AtomicBool::new(false),
                    retire_gate: Gate::default(),
                    listing: registry.backend.listing.clone(),
                })
            });
            registry.accounts.lock().unwrap().push(operation.account());
            Ok(operation)
        })
    }
}

impl Registry {
    async fn capture(&self, request: &HdfsMountedRootCheckRequest) -> HdfsMountedRootCapture {
        self.fixture
            .lock()
            .await
            .authority
            .capture_hdfs_mounted_root(&request.mount_id, &request.connection_revision)
            .unwrap()
    }
}

fn uint(tag: u8, value: u64) -> Vec<u8> {
    let mut out = vec![tag << 3];
    variable(value, &mut out);
    out
}
fn variable(mut value: u64, out: &mut Vec<u8>) {
    while value >= 128 {
        out.push((value as u8 & 127) | 128);
        value >>= 7;
    }
    out.push(value as u8);
}
fn bytes(tag: u8, value: &[u8]) -> Vec<u8> {
    let mut out = vec![(tag << 3) | 2];
    variable(value.len() as u64, &mut out);
    out.extend_from_slice(value);
    out
}
fn status(name: &str, directory: bool) -> Vec<u8> {
    [
        uint(1, if directory { 1 } else { 2 }),
        bytes(2, name.as_bytes()),
        uint(3, 0),
        bytes(4, &uint(1, 0o755)),
        bytes(5, b"hdfs"),
        bytes(6, b"supergroup"),
        uint(7, 0),
        uint(8, 0),
        uint(13, if directory { 42 } else { 43 }),
    ]
    .concat()
}
fn listing(names: &[&str], remaining: u32) -> Vec<u8> {
    let mut body = Vec::new();
    for name in names {
        body.extend(bytes(1, &status(name, false)));
    }
    body.extend(uint(2, u64::from(remaining)));
    bytes(1, &body)
}
fn script(
    directory: std::result::Result<Vec<u8>, NnFailure>,
    batches: Vec<std::result::Result<Vec<u8>, NnFailure>>,
) -> TestListingScript {
    TestListingScript {
        directory,
        batches,
        open_calls: AtomicUsize::new(0),
        list_calls: AtomicUsize::new(0),
        first_pages: Mutex::new(Vec::new()),
    }
}

fn setup(
    host: &supervisor::process::HdfsHostRuntime,
    script: TestListingScript,
    stage: usize,
) -> (Registry, Arc<crate::Workbench>, HdfsMountedRootCheckRequest) {
    let mut fixture = Fixture::new();
    let revision = fixture.authority.settings.snapshot().document_revision();
    fixture
        .authority
        .apply(ConnectionChangeIntent::CreateHdfsMountedRoot {
            expected_document_revision: revision,
            connection_id: "alice".into(),
            display_name: "Alice".into(),
            root: crate::hdfs_settings::HdfsMountedRootSettingsV1::from_root(
                HdfsMountedRootV1::new("/acceptance/alice").unwrap(),
            ),
        })
        .unwrap();
    let mount_id = fixture.authority.settings.snapshot().mounted_roots()[0]
        .mount_id
        .clone();
    let owner = Arc::new(
        Arc::new(crate::ProcessWorkbenchRuntime::default())
            .create_workbench("hdfs-check-window")
            .unwrap(),
    );
    let registry = Registry {
        fixture: Arc::new(tokio::sync::Mutex::new(fixture)),
        host: host.handle().clone(),
        accounts: Arc::new(Mutex::new(Vec::new())),
        backend: Arc::new(TestBackend {
            io: peer::Peer::new("alice"),
            gate: Gate::default(),
            stage,
            reached: AtomicUsize::new(0),
            calls: AtomicUsize::new(0),
            failure: NnFailure::Protocol,
            retire_hold: AtomicBool::new(false),
            retire_gate: Gate::default(),
            listing: Some(Arc::new(script)),
        }),
    };
    (
        registry,
        owner,
        HdfsMountedRootCheckRequest {
            request_id: "root-check".into(),
            mount_id,
            connection_revision: "revision.alice".into(),
        },
    )
}
fn live_accounts_retired(registry: &Registry) {
    for account in registry.accounts.lock().unwrap().iter() {
        assert_retired(account);
    }
}

#[test]
fn original_root_check_capture_refuses_a_b_and_aba_before_any_keytab_kdc_or_nn_activity() {
    let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
    let host = supervisor::process::HdfsHostRuntime::new().unwrap();
    host.block_on(async {
        let baseline = ledger::HdfsAggregate::global()
            .begin_root()
            .unwrap()
            .retained();
        for aba in [false, true] {
            let (registry, owner, request) = setup(
                &host,
                script(
                    Ok(bytes(1, &status("", true))),
                    vec![Ok(listing(&["a"], 0))],
                ),
                usize::MAX,
            );
            let capture = registry.capture(&request).await;
            let original = capture.account().clone();
            // This is the same opaque value Tauri retains across its native
            // master-unlock await; do not substitute a new current capture.
            for path in [Some("/acceptance/bob"), aba.then_some("/acceptance/alice")]
                .into_iter()
                .flatten()
            {
                let mut fixture = registry.fixture.lock().await;
                let revision = fixture.authority.settings.snapshot().document_revision();
                fixture
                    .authority
                    .apply(ConnectionChangeIntent::UpdateHdfsMountedRoot {
                        expected_document_revision: revision,
                        mount_id: request.mount_id.clone(),
                        display_name: "Changed".into(),
                        root: crate::hdfs_settings::HdfsMountedRootSettingsV1::from_root(
                            HdfsMountedRootV1::new(path).unwrap(),
                        ),
                    })
                    .unwrap();
            }
            assert!(matches!(
                check_hdfs_mounted_root(&registry, owner, request, capture, Ok(())).await,
                Err(BrowserCommandRefusal::StaleDirectoryBinding)
            ));
            assert_eq!(
                registry
                    .fixture
                    .lock()
                    .await
                    .vault
                    .reads
                    .load(Ordering::SeqCst),
                0
            );
            assert_eq!(
                registry.backend.io.calls.load(Ordering::SeqCst),
                0,
                "KDC requests"
            );
            assert_eq!(
                registry.backend.calls.load(Ordering::SeqCst),
                0,
                "NN transport calls"
            );
            let listing = registry.backend.listing.as_ref().unwrap();
            assert_eq!(listing.open_calls.load(Ordering::SeqCst), 0);
            assert_eq!(listing.list_calls.load(Ordering::SeqCst), 0);
            assert!(registry.accounts.lock().unwrap().is_empty());
            assert_eq!(
                original.retained(),
                baseline,
                "capture and scope metadata refunded"
            );
        }
    })
    .unwrap();
}

#[test]
fn application_root_check_uses_one_basic_info_and_one_admitted_listing_batch() {
    let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
    let host = supervisor::process::HdfsHostRuntime::new().unwrap();
    host.block_on(async {
        for names in [vec![], vec!["a.parquet", "b.parquet"]] {
            let remaining = if names.is_empty() { 0 } else { 700 };
            let (registry, owner, request) = setup(
                &host,
                script(
                    Ok(bytes(1, &status("", true))),
                    vec![Ok(listing(&names, remaining))],
                ),
                usize::MAX,
            );
            let capture = registry.capture(&request).await;
            let reply = check_hdfs_mounted_root(&registry, owner, request.clone(), capture, Ok(()))
                .await
                .unwrap();
            let value = serde_json::to_value(&reply).unwrap();
            assert_eq!(value["outcome"]["kind"], "directory");
            assert_eq!(value["outcome"]["basis"], "serverReported");
            assert_eq!(value["outcome"]["firstBatchEntries"], names.len());
            assert_eq!(value["outcome"]["serverRemainingEntries"], remaining);
            assert_eq!(value["absolutePath"], "/acceptance/alice");
            assert_eq!(value["mountId"], request.mount_id);
            let script = registry.backend.listing.as_ref().unwrap();
            assert_eq!(script.open_calls.load(Ordering::SeqCst), 1);
            assert_eq!(script.list_calls.load(Ordering::SeqCst), 1);
            assert_eq!(
                registry
                    .fixture
                    .lock()
                    .await
                    .vault
                    .reads
                    .load(Ordering::SeqCst),
                1
            );
            drop(reply);
            live_accounts_retired(&registry);
        }
    })
    .unwrap();
}

#[test]
fn application_root_check_preserves_native_leaf_outcomes_and_never_lists_a_refused_path() {
    let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
    let host = supervisor::process::HdfsHostRuntime::new().unwrap();
    host.block_on(async {
        for (failure, expected) in [
            (NnFailure::NotDirectory, "notDirectory"),
            (NnFailure::NotFound, "notFound"),
            (NnFailure::UnresolvedPath, "symlinkRefused"),
            (
                NnFailure::UnsupportedEntry(prisena_hdfs_nn::UnsupportedEntry::Symlink),
                "symlinkRefused",
            ),
            (NnFailure::AccessDenied, "permissionDenied"),
        ] {
            let (registry, owner, request) = setup(&host, script(Err(failure), vec![]), usize::MAX);
            let capture = registry.capture(&request).await;
            let reply = check_hdfs_mounted_root(&registry, owner, request, capture, Ok(()))
                .await
                .unwrap();
            assert_eq!(
                serde_json::to_value(&reply).unwrap()["outcome"]["kind"],
                expected
            );
            assert_eq!(
                registry
                    .backend
                    .listing
                    .as_ref()
                    .unwrap()
                    .list_calls
                    .load(Ordering::SeqCst),
                0
            );
            drop(reply);
            live_accounts_retired(&registry);
        }
    })
    .unwrap();
}

#[test]
fn application_root_check_cancel_and_midflight_edit_do_not_publish_old_proof() {
    let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
    let host = supervisor::process::HdfsHostRuntime::new().unwrap();
    host.block_on(async {
        for action in 0..3 {
            let (registry, owner, request) = setup(
                &host,
                script(
                    Ok(bytes(1, &status("", true))),
                    vec![Ok(listing(&["a"], 0))],
                ),
                6,
            );
            let task_registry = registry.clone();
            let task_owner = owner.clone();
            let task_request = request.clone();
            let capture = registry.capture(&request).await;
            let check = tokio::spawn(async move {
                check_hdfs_mounted_root(&task_registry, task_owner, task_request, capture, Ok(()))
                    .await
            });
            tokio::time::timeout(Duration::from_secs(2), async {
                while registry.backend.reached.load(Ordering::Acquire) != 6 {
                    tokio::task::yield_now().await;
                }
            })
            .await
            .unwrap();
            if action == 2 {
                owner.shutdown().unwrap();
            } else {
                let mut fixture = registry.fixture.lock().await;
                let revision = fixture.authority.settings.snapshot().document_revision();
                fixture
                    .authority
                    .apply(ConnectionChangeIntent::UpdateHdfsMountedRoot {
                        expected_document_revision: revision,
                        mount_id: request.mount_id.clone(),
                        display_name: "Changed".into(),
                        root: crate::hdfs_settings::HdfsMountedRootSettingsV1::from_root(
                            HdfsMountedRootV1::new("/acceptance/bob").unwrap(),
                        ),
                    })
                    .unwrap();
                if action == 1 {
                    let revision = fixture.authority.settings.snapshot().document_revision();
                    fixture
                        .authority
                        .apply(ConnectionChangeIntent::UpdateHdfsMountedRoot {
                            expected_document_revision: revision,
                            mount_id: request.mount_id,
                            display_name: "A again".into(),
                            root: crate::hdfs_settings::HdfsMountedRootSettingsV1::from_root(
                                HdfsMountedRootV1::new("/acceptance/alice").unwrap(),
                            ),
                        })
                        .unwrap();
                }
                registry.backend.gate.release();
            }
            assert!(
                tokio::time::timeout(Duration::from_secs(2), check)
                    .await
                    .unwrap()
                    .unwrap()
                    .is_err()
            );
            live_accounts_retired(&registry);
        }
    })
    .unwrap();
}

#[test]
fn application_hdfs_source_browses_only_after_its_native_mount_gesture() {
    let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
    use crate::workspace_browser::application::BrowserCommandKind;
    use crate::workspace_browser::wire::{
        BrowserCommandReceipt, BrowserEvent, BrowserEventBody, BrowserReceiptOutcome,
        BrowserSnapshot,
    };
    use crate::workspace_root::{
        RemoteRecognition, RemoteRootFacts, RemoteRootFileOpen, RemoteRootTransport,
        SelectedWorkspaceRegistry,
    };
    let host = supervisor::process::HdfsHostRuntime::new().unwrap();
    host.block_on(async {
        for file_open in [RemoteRootFileOpen::None, RemoteRootFileOpen::Direct] {

        let (registry, owner, request) = setup(&host,
            script(Ok(bytes(1, &status("", true))), vec![Ok(listing(&["a.parquet", "b.parquet"], 0))]), usize::MAX);
        let (mount, connection) = registry.configuration(&request.mount_id).await.unwrap();
        let activation_account = ledger::HdfsAggregate::global().begin_root().unwrap();
        let activation_scope = registry.hdfs_mount_scope(&request.mount_id, &request.connection_revision, &activation_account).await.unwrap();
        let activation = crate::workspace_browser::application::HdfsRootActivationSeed::new(activation_scope, activation_account).unwrap();
        let root = owner.workspace().bind_prepared(SelectedWorkspaceRegistry::prepare_browser_remote(
            RemoteRootFacts { mount_id: mount.mount_id, connection_id: connection.connection_id,
                connection_name: connection.display_name, connection_revision: connection.connection_revision,
                transport: RemoteRootTransport::HdfsGssapiPrivacy, file_open },
            "Alice".into(), "hdfs://127.0.0.1:18020/acceptance/alice".into(), RemoteRecognition::default(),
        ).with_hdfs_activation(activation).unwrap()).unwrap();
        let browser = owner.storage_browser().unwrap();
        let document = browser.document();
        let permit = browser.reserve_preparation(&document).unwrap();
        browser.prepare_source(owner.clone(), document.clone(), root.root_id.clone(), false, &registry, &permit).await.unwrap();
        assert_eq!(registry.fixture.lock().await.vault.reads.load(Ordering::SeqCst), 0);
        let events: Arc<Mutex<Vec<BrowserEvent>>> = Arc::default();
        let output = events.clone();
        let receipt = browser.command_deferred(&document, BrowserCommandKind::Observe, &serde_json::json!({
            "requestSequence":1, "root":root.root_id, "directory":{"kind":"root"},
            "interest":"visibleDirectory", "activation":"preserveActivation",
            "query":{"sort":"sourceOrder"}, "freshness":"cachedAllowed", "windowRows":50,
            "pins":{"selected":[],"expanded":[]}
        }), Some(Arc::new(move |event| { output.lock().unwrap().push(event); true })), Ok(()));
        let BrowserCommandReceipt::Sequenced { outcome: BrowserReceiptOutcome::Observed { view }, .. } = receipt
            else { panic!("native mount must permit the first Root observation"); };
        browser.confirm_receipt(&document, &view).unwrap();
        let mut received = 0;
        let mut sequence = 1;
        tokio::time::timeout(Duration::from_secs(3), async {
            loop {
                browser.pump();
                let fresh = events.lock().unwrap()[received..].to_vec();
                received += fresh.len();
                for event in fresh {
                    if matches!(event.body, BrowserEventBody::Snapshot { snapshot: BrowserSnapshot::Complete {..} | BrowserSnapshot::End {..} }
                        | BrowserEventBody::Patch {..} | BrowserEventBody::Status {..}) {
                        sequence += 1;
                        browser.command(&document, BrowserCommandKind::Ack, &serde_json::json!({
                            "requestSequence":sequence, "view":{"lease":event.lease,"epoch":event.epoch},
                            "sequence":event.sequence
                        }), None, Ok(()));
                    }
                }
                if events.lock().unwrap().iter().any(|event| match &event.body {
                    BrowserEventBody::Snapshot { snapshot: BrowserSnapshot::Complete { window } } => window.entries.len() == 2,
                    BrowserEventBody::Patch { patch } => patch.upserts.len() == 2,
                    _ => false,
                }) { break; }
                tokio::task::yield_now().await;
            }
        }).await.unwrap();
        for _ in 0..50 { browser.pump(); tokio::task::yield_now().await; }
        assert_eq!(registry.fixture.lock().await.vault.reads.load(Ordering::SeqCst), 1);
        assert_eq!(registry.backend.listing.as_ref().unwrap().open_calls.load(Ordering::SeqCst), 1);
        assert_eq!(registry.backend.listing.as_ref().unwrap().list_calls.load(Ordering::SeqCst), 1);
        assert_eq!(root.remote.unwrap().file_open, file_open);
        assert_eq!(owner.workspace().current().unwrap().unwrap().remote.unwrap().file_open, file_open);
        browser.close();
        for _ in 0..50 { browser.pump(); tokio::task::yield_now().await; }
        live_accounts_retired(&registry);
        }
    }).unwrap();
}
