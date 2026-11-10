//! Native activation origin tests: configuration/engine state never substitutes
//! for the original Open Root seed or an accepted native Gesture.
use super::*;
use crate::workspace_browser::application::{
    ApplicationBrowser, BrowserCommandKind, HdfsRootActivationSeed,
};
use crate::workspace_browser::wire::{
    BrowserCommandReceipt, BrowserEvent, BrowserEventBody, BrowserReceiptOutcome, BrowserSnapshot,
    BrowserViewRef,
};
use crate::workspace_root::{
    RemoteRecognition, RemoteRootFacts, RemoteRootFileOpen, RemoteRootTransport,
    SelectedWorkspaceRegistry,
};

struct Scene {
    registry: Registry,
    owner: Arc<crate::Workbench>,
    request: HdfsMountedRootCheckRequest,
    root: String,
    browser: Arc<ApplicationBrowser>,
    sequence: u64,
    entries: Vec<crate::workspace_browser::wire::BrowserEntry>,
}
impl Scene {
    async fn new(host: &supervisor::process::HdfsHostRuntime, explicit_open: bool) -> Self {
        Self::with_script(
            host,
            explicit_open,
            script(
                Ok(bytes(1, &status("", true))),
                vec![Ok(listing(&["a.parquet", "b.parquet"], 0))],
            ),
        )
        .await
    }
    async fn with_script(
        host: &supervisor::process::HdfsHostRuntime,
        explicit_open: bool,
        input: TestListingScript,
    ) -> Self {
        let (registry, owner, request) = setup(host, input, usize::MAX);
        let (mount, connection) = registry.configuration(&request.mount_id).await.unwrap();
        let seed = if explicit_open {
            let account = ledger::HdfsAggregate::global().begin_root().unwrap();
            let scope = registry
                .hdfs_mount_scope(&mount.mount_id, &connection.connection_revision, &account)
                .await
                .unwrap();
            Some(HdfsRootActivationSeed::new(scope, account).unwrap())
        } else {
            None
        };
        let prepared = SelectedWorkspaceRegistry::prepare_browser_remote(
            RemoteRootFacts {
                mount_id: mount.mount_id,
                connection_id: connection.connection_id,
                connection_name: connection.display_name,
                connection_revision: connection.connection_revision,
                transport: RemoteRootTransport::HdfsGssapiPrivacy,
                file_open: RemoteRootFileOpen::None,
            },
            "Alice".into(),
            "hdfs://127.0.0.1:18020/acceptance/alice".into(),
            RemoteRecognition::new(std::collections::BTreeMap::from([(
                "parquet".into(),
                std::collections::BTreeSet::from(["parquet".into()]),
            )])),
        );
        let prepared = if let Some(seed) = seed {
            prepared.with_hdfs_activation(seed).unwrap()
        } else {
            prepared
        };
        let root = owner.workspace().bind_prepared(prepared).unwrap().root_id;
        let browser = owner.storage_browser().unwrap();
        Self {
            registry,
            owner,
            request,
            root,
            browser,
            sequence: 0,
            entries: Vec::new(),
        }
    }
    async fn reads(&self) -> usize {
        self.registry
            .fixture
            .lock()
            .await
            .vault
            .reads
            .load(Ordering::SeqCst)
    }
    fn reload(&mut self) {
        self.browser.replace_document();
        self.sequence = 0;
    }
    async fn edit(&self, path: &str) {
        let mut fixture = self.registry.fixture.lock().await;
        let revision = fixture.authority.settings.snapshot().document_revision();
        fixture
            .authority
            .apply(ConnectionChangeIntent::UpdateHdfsMountedRoot {
                expected_document_revision: revision,
                mount_id: self.request.mount_id.clone(),
                display_name: "Changed".into(),
                root: crate::hdfs_settings::HdfsMountedRootSettingsV1::from_root(
                    HdfsMountedRootV1::new(path).unwrap(),
                ),
            })
            .unwrap();
    }
    async fn observe(&mut self, gesture: bool, rows: bool) -> Option<BrowserViewRef> {
        let document = self.browser.document();
        let permit = self.browser.reserve_preparation(&document).unwrap();
        let prepared = self
            .browser
            .prepare_source(
                self.owner.clone(),
                document.clone(),
                self.root.clone(),
                gesture,
                &self.registry,
                &permit,
            )
            .await;
        let events: Arc<Mutex<Vec<BrowserEvent>>> = Arc::default();
        let output = events.clone();
        self.sequence += 1;
        let receipt = self.browser.command_deferred(&document,
            if gesture { BrowserCommandKind::Gesture } else { BrowserCommandKind::Observe },
            &serde_json::json!({ "requestSequence":self.sequence, "root":self.root,
                "directory":{"kind":"root"}, "interest":"visibleDirectory", "activation":"preserveActivation",
                "query":{"sort":"sourceOrder"}, "freshness":"cachedAllowed", "windowRows":50,
                "pins":{"selected":[], "expanded":[]} }),
            Some(Arc::new(move |event| { output.lock().unwrap().push(event); true })), prepared);
        let view = match receipt {
            BrowserCommandReceipt::Sequenced {
                outcome: BrowserReceiptOutcome::Observed { view },
                ..
            } => {
                self.browser.confirm_receipt(&document, &view).unwrap();
                Some(view)
            }
            refused => {
                assert!(!rows, "Root observation refused: {refused:?}");
                None
            }
        };
        let mut received = 0;
        let until = Instant::now()
            + if rows {
                Duration::from_secs(3)
            } else {
                Duration::from_millis(25)
            };
        loop {
            self.browser.pump();
            let fresh = events.lock().unwrap()[received..].to_vec();
            received += fresh.len();
            for event in fresh {
                if matches!(
                    event.body,
                    BrowserEventBody::Snapshot {
                        snapshot: BrowserSnapshot::Complete { .. } | BrowserSnapshot::End { .. }
                    } | BrowserEventBody::Patch { .. }
                        | BrowserEventBody::Status { .. }
                ) {
                    self.sequence += 1;
                    self.browser.command(&document, BrowserCommandKind::Ack, &serde_json::json!({
                        "requestSequence":self.sequence, "view":{"lease":event.lease,"epoch":event.epoch}, "sequence":event.sequence
                    }), None, Ok(()));
                }
            }
            let shown = events
                .lock()
                .unwrap()
                .iter()
                .any(|event| match &event.body {
                    BrowserEventBody::Snapshot {
                        snapshot: BrowserSnapshot::Complete { window },
                    } => window.entries.len() == 2,
                    BrowserEventBody::Patch { patch } => patch.upserts.len() == 2,
                    _ => false,
                });
            if rows && shown {
                break;
            }
            if !rows {
                assert!(
                    !shown,
                    "an unissued or invalidated Root owner must not discover"
                );
            }
            if Instant::now() >= until {
                assert!(!rows, "Root never delivered its two entries");
                break;
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        for _ in 0..30 {
            self.browser.pump();
            tokio::task::yield_now().await;
        }
        self.entries = events
            .lock()
            .unwrap()
            .iter()
            .flat_map(|event| match &event.body {
                BrowserEventBody::Snapshot {
                    snapshot: BrowserSnapshot::Complete { window },
                } => window.entries.clone(),
                BrowserEventBody::Patch { patch } => patch.upserts.clone(),
                _ => Vec::new(),
            })
            .collect();
        view
    }
    async fn close(self) {
        self.browser.close();
        for _ in 0..50 {
            self.browser.pump();
            tokio::task::yield_now().await;
        }
        live_accounts_retired(&self.registry);
    }
}

#[test]
fn explicit_file_hint_uses_only_the_selected_native_path_and_keeps_background_hdfs_disabled() {
    let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
    use crate::workspace_browser::wire::{BrowserOpenSelection, BrowserRecognition};
    let host = supervisor::process::HdfsHostRuntime::new().unwrap();
    host.block_on(async {

        let mut scene=Scene::new(&host,true).await;
        let view=scene.observe(false,true).await.unwrap();
        let original=scene.entries.iter().find(|entry|entry.name.display=="a.parquet").unwrap();
        assert!(matches!(original.recognition,BrowserRecognition::Unknown));
        let selection=BrowserOpenSelection::CurrentNameBinding {view,display_id:original.display_id.clone()};
        let before=scene.reads().await;
        let (_,entry)=scene.browser.selected_entry(&scene.browser.document(),&selection).unwrap();
        assert!(matches!(entry.recognition,BrowserRecognition::Candidates {ref candidates} if candidates.len()==1 && candidates[0].format_id=="parquet"));
        assert_eq!(scene.reads().await,before,"offline hint must not acquire credentials or read metadata");
        scene.edit("/acceptance/bob").await;
        scene.edit("/acceptance/alice").await;
        assert!(scene.browser.selected_entry(&scene.browser.document(),&selection).is_err());
        scene.close().await;
    }).unwrap();
}

#[test]
fn original_native_open_root_continues_across_document_replacement_with_fresh_acquisition() {
    let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
    let host = supervisor::process::HdfsHostRuntime::new().unwrap();
    host.block_on(async {
        let mut scene = Scene::new(&host, true).await;
        let original_document = scene.browser.document();
        let old_view = scene.observe(false, true).await.unwrap();
        assert_eq!(scene.reads().await, 1);
        scene.reload();
        let new_view = scene.observe(false, true).await.unwrap();
        assert_ne!(old_view, new_view);
        assert_eq!(scene.reads().await, 2);
        let old = scene.browser.command(
            &original_document,
            BrowserCommandKind::Release,
            &serde_json::json!({"requestSequence":999, "view":old_view}),
            None,
            Ok(()),
        );
        assert!(matches!(
            old,
            BrowserCommandReceipt::Sequenced {
                outcome: BrowserReceiptOutcome::Refused {
                    refusal: BrowserCommandRefusal::OwnerEpochGone
                },
                ..
            }
        ));
        scene.close().await;
    })
    .unwrap();
}

#[test]
fn restored_configuration_never_infers_activation_from_a_prepared_engine() {
    let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
    let host = supervisor::process::HdfsHostRuntime::new().unwrap();
    host.block_on(async {
        let mut scene = Scene::new(&host, false).await;
        scene.observe(false, false).await;
        scene.reload();
        scene.observe(false, false).await;
        assert_eq!(scene.reads().await, 0);
        scene.observe(true, true).await;
        assert_eq!(scene.reads().await, 1);
        scene.reload();
        scene.observe(false, true).await;
        assert_eq!(scene.reads().await, 2);
        scene.close().await;
    })
    .unwrap();
}

#[test]
fn original_open_seed_cannot_authorize_an_edit_before_the_first_observation() {
    let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
    let host = supervisor::process::HdfsHostRuntime::new().unwrap();
    host.block_on(async {
        let mut scene = Scene::new(&host, true).await;
        scene.edit("/acceptance/bob").await;
        scene.edit("/acceptance/alice").await;
        scene.observe(false, false).await;
        scene.reload();
        scene.observe(false, false).await;
        assert_eq!(scene.reads().await, 0);
        scene.observe(true, true).await;
        assert_eq!(scene.reads().await, 1);
        scene.close().await;
    })
    .unwrap();
}

#[test]
fn edit_revoke_or_root_removal_cannot_reuse_a_document_continuation() {
    let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
    let host = supervisor::process::HdfsHostRuntime::new().unwrap();
    host.block_on(async {
        for action in 0..3 {
            let mut scene = Scene::new(&host, true).await;
            scene.observe(false, true).await;
            match action {
                0 => {
                    scene.edit("/acceptance/bob").await;
                    scene.edit("/acceptance/alice").await;
                }
                1 => scene.owner.revoke_browser_revision("revision.alice"),
                _ => scene.owner.remove_browser_root(&scene.root),
            }
            scene.reload();
            scene.observe(false, false).await;
            assert_eq!(scene.reads().await, 1);
            scene.close().await;
        }
    })
    .unwrap();
}

#[test]
fn connection_and_mount_rebinding_publish_fresh_none_without_reusing_direct_or_stopping_browse() {
    let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
    use crate::application_settings::{CredentialBinding, CredentialSource, SettingsMutation};
    let host = supervisor::process::HdfsHostRuntime::new().unwrap();
    host.block_on(async {
        for initial in [RemoteRootFileOpen::None, RemoteRootFileOpen::Direct] {
            for connection_edit in [false, true] {
                let mut scene = Scene::new(&host, true).await;
                let summary = scene.owner.workspace().current().unwrap().unwrap();
                let mut facts = summary.remote.unwrap();
                facts.file_open = initial;
                scene
                    .owner
                    .workspace()
                    .publish_browser_remote_presentation(
                        &scene.root,
                        facts,
                        summary.display_name,
                        summary.display_path,
                    )
                    .unwrap();
                scene.observe(false, true).await;
                assert_eq!(scene.reads().await, 1);
                assert_eq!(
                    scene
                        .owner
                        .workspace()
                        .current()
                        .unwrap()
                        .unwrap()
                        .remote
                        .unwrap()
                        .file_open,
                    initial
                );
                if connection_edit {
                    // Real OCC settings replacement and native scope fencing,
                    // with the existing fixture's fictitious vault identity.
                    let mut fixture = scene.registry.fixture.lock().await;
                    let old = fixture
                        .authority
                        .settings
                        .snapshot()
                        .connections()
                        .iter()
                        .find(|connection| connection.connection_id == "alice")
                        .unwrap()
                        .clone();
                    let revision = fixture.authority.settings.snapshot().document_revision();
                    fixture
                        .authority
                        .settings
                        .apply(
                            revision,
                            SettingsMutation::ReplaceConnectionAccess {
                                connection_id: old.connection_id,
                                expected_connection_revision: old.connection_revision,
                                connection_revision: "revision.alice-edited".into(),
                                access: old.access,
                                credential_binding: CredentialBinding {
                                    binding_id: "binding.edited.alice".into(),
                                    source: CredentialSource::VaultStatic {},
                                },
                            },
                        )
                        .unwrap();
                    fixture.authority.sync_hdfs_mount_scopes(false);
                } else {
                    scene.edit("/acceptance/bob").await;
                    scene.edit("/acceptance/alice").await;
                }
                scene.reload();
                scene.observe(false, false).await;
                assert_eq!(
                    scene.reads().await,
                    1,
                    "D4 waits for a fresh browse gesture"
                );
                scene.observe(true, true).await;
                assert_eq!(
                    scene.reads().await,
                    2,
                    "new generation acquires independently"
                );
                let current = scene.owner.workspace().current().unwrap().unwrap();
                let (mount, connection) = scene
                    .registry
                    .configuration(&scene.request.mount_id)
                    .await
                    .unwrap();
                let facts = current.remote.unwrap();
                assert_eq!(facts.file_open, RemoteRootFileOpen::None);
                assert_eq!(facts.mount_id, mount.mount_id);
                assert_eq!(facts.connection_id, connection.connection_id);
                assert_eq!(facts.connection_revision, connection.connection_revision);
                assert_eq!(
                    current.display_path,
                    "hdfs://127.0.0.1:18020/acceptance/alice"
                );
                // The installed engine and published summary remain usable on
                // the next ordinary observation, without another reauthorization.
                scene.reload();
                scene.observe(false, true).await;
                assert_eq!(scene.reads().await, 3);
                assert_eq!(
                    scene
                        .owner
                        .workspace()
                        .current()
                        .unwrap()
                        .unwrap()
                        .remote
                        .unwrap()
                        .file_open,
                    RemoteRootFileOpen::None
                );
                scene.close().await;
            }
        }
    })
    .unwrap();
}

mod refresh;
