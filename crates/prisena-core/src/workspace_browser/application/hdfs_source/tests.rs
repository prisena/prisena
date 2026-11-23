use std::{
    fs::File,
    io::Write,
    path::Path,
    process::{Child, Command, Stdio},
};

use prisena_hdfs_contract::{
    DataNodeAddressModeV2, EndpointInput, HdfsAbsolutePath, HdfsAuthenticationInputV2,
    HdfsConnectionConfigV2, MinimumProtectionV2, NameNodeInputV2,
};
use prisena_storage_access::{
    BoundFile, OPEN_ENVELOPE, Protection, ReadRangeRequest, RequestScope, StatKind, StatRequest,
    StorageFailure, StorageSessionKey,
};
use serde_json::{Value, json};
use tokio::{
    io::AsyncReadExt,
    net::{TcpListener, TcpStream},
    sync::{mpsc, oneshot},
};

use crate::{
    ProcessWorkbenchRuntime, Workbench,
    hdfs_checks::{HdfsCheckFailure, HdfsCheckOutcome, HdfsLinkProtection},
    workspace_root::HdfsConnectionBinding,
};

use super::super::tests::{observe, outcome, service};
use super::*;

#[cfg(feature = "storage-browser-measurements")]
mod directory_scale;
#[cfg(feature = "hdfs-kerberos")]
mod stock_kerberos;

struct Fixture {
    server: Child,
    log: tempfile::NamedTempFile,
}

impl Fixture {
    fn start(parquet: Option<&Path>) -> Self {
        let log = tempfile::NamedTempFile::new().unwrap();
        let mut command = Command::new("python3");
        command.args([
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../scripts/fixtures/hdfs-simple-namenode.py"
            ),
            "--hold-seconds",
            "1",
        ]);
        if let Some(path) = parquet {
            command.arg("--parquet").arg(path);
        }
        let server = command
            .stdout(Stdio::from(File::create(log.path()).unwrap()))
            .spawn()
            .unwrap();
        Self { server, log }
    }

    fn events(&self) -> Vec<Value> {
        std::fs::read_to_string(self.log.path())
            .unwrap()
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect()
    }

    async fn wait_for(&self, matches: impl Fn(&Value) -> bool) -> Value {
        tokio::time::timeout(Duration::from_secs(8), async {
            loop {
                if let Some(value) = self.events().into_iter().find(&matches) {
                    break value;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap_or_else(|error| panic!("{error}; fixture events: {:?}", self.events()))
    }

    fn connections(&self) -> usize {
        self.events()
            .iter()
            .filter(|event| event["event"] == "connection")
            .count()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = self.server.kill();
        let _ = self.server.wait();
    }
}

struct BrowserFixture {
    browser: Arc<ApplicationBrowser>,
    document: BrowserDocument,
    workbench: Arc<Workbench>,
    process: Arc<ProcessWorkbenchRuntime>,
    root: String,
    sequence: u64,
}

struct Observation {
    view: BrowserViewRef,
    entries: Vec<BrowserEntry>,
    events: mpsc::UnboundedReceiver<BrowserEvent>,
}

impl Observation {
    fn child(&self, name: &str) -> Value {
        let entry = self
            .entries
            .iter()
            .find(|entry| entry.name.display == name)
            .expect(name);
        json!({ "kind": "entry", "view": self.view, "displayId": entry.display_id,
            "directoryBindingEpoch": entry.directory_binding_epoch.unwrap() })
    }
}

impl BrowserFixture {
    async fn open(mount: HdfsWorkspaceMount) -> Self {
        let browser = service();
        let document = browser.document();
        let process = Arc::new(ProcessWorkbenchRuntime::default());
        let workbench = Arc::new(process.create_workbench("fixture-window").unwrap());
        let root = workbench.workspace().bind_hdfs(mount).unwrap().root_id;
        let fixture = Self {
            browser,
            document,
            workbench,
            process,
            root,
            sequence: 0,
        };
        fixture.prepare().await;
        fixture.browser.start();
        fixture
    }

    async fn prepare(&self) {
        let permit = self.browser.reserve_preparation(&self.document).unwrap();
        self.browser
            .prepare_hdfs_source(
                self.workbench.clone(),
                self.document.clone(),
                self.root.clone(),
                &permit,
                self.process.storage_access().unwrap(),
            )
            .await
            .unwrap();
    }

    fn command(
        &mut self,
        kind: BrowserCommandKind,
        mut value: Value,
        sink: Option<BrowserEventSink>,
    ) -> BrowserReceiptOutcome {
        self.sequence += 1;
        value["requestSequence"] = self.sequence.into();
        outcome(
            self.browser
                .command(&self.document, kind, &value, sink, Ok(())),
        )
    }

    fn observe(&mut self, directory: Value) -> Observation {
        self.observe_with(directory, |_| {})
    }

    fn observe_with(
        &mut self,
        directory: Value,
        examine: impl Fn(&BrowserEvent) + Send + Sync + 'static,
    ) -> Observation {
        let (send, events) = mpsc::unbounded_channel();
        let mut request = observe(1);
        request["root"] = self.root.clone().into();
        request["directory"] = directory;
        let reply = self.command(
            BrowserCommandKind::Gesture,
            request,
            Some(Arc::new(move |event| {
                examine(&event);
                send.send(event).is_ok()
            })),
        );
        let BrowserReceiptOutcome::Observed { view } = reply else {
            panic!("{reply:?}")
        };
        Observation {
            view,
            entries: Vec::new(),
            events,
        }
    }

    fn refresh(&mut self, observation: &mut Observation) {
        let mut request = observe(1);
        request["root"] = self.root.clone().into();
        request["existing"] = json!(observation.view);
        request["directory"] = json!({ "kind": "existingObservation" });
        request["freshness"] = "reconcile".into();
        let reply = self.command(BrowserCommandKind::Gesture, request, None);
        let BrowserReceiptOutcome::Observed { view } = reply else {
            panic!("{reply:?}")
        };
        observation.view = view;
    }

    fn release(&mut self, observation: Observation) {
        self.command(
            BrowserCommandKind::Release,
            json!({ "view": observation.view }),
            None,
        );
    }

    async fn settle(&mut self, observation: &mut Observation) -> BrowserViewStatus {
        self.receive_until(observation, |status| {
            matches!(
                status.coverage.traversal,
                BrowserTraversal::CompletedTraversal { .. }
            ) || matches!(status.freshness.state, BrowserFreshnessState::Paused { .. })
        })
        .await
    }

    async fn receive_until(
        &mut self,
        observation: &mut Observation,
        accepted: impl Fn(&BrowserViewStatus) -> bool,
    ) -> BrowserViewStatus {
        self.receive_window(observation, |status, _| accepted(status))
            .await
    }

    async fn receive_window(
        &mut self,
        observation: &mut Observation,
        accepted: impl Fn(&BrowserViewStatus, &[BrowserEntry]) -> bool,
    ) -> BrowserViewStatus {
        tokio::time::timeout(Duration::from_secs(8), async {
            loop {
                let event = observation.events.recv().await.expect("observation ended");
                if event.epoch < observation.view.epoch {
                    continue;
                }
                let (status, committed) = match event.body {
                    BrowserEventBody::Snapshot {
                        snapshot: BrowserSnapshot::Complete { window },
                    } => {
                        observation.entries = window.entries;
                        (window.status, true)
                    }
                    BrowserEventBody::Patch { patch } => {
                        observation.entries.retain(|entry| {
                            patch.order.contains(&entry.display_id)
                                && !patch
                                    .upserts
                                    .iter()
                                    .any(|new| new.display_id == entry.display_id)
                        });
                        observation.entries.extend(patch.upserts);
                        observation.entries.sort_by_key(|entry| {
                            patch.order.iter().position(|id| id == &entry.display_id)
                        });
                        (patch.status, true)
                    }
                    BrowserEventBody::Status { status } => {
                        (status.state, status.committed_view.is_some())
                    }
                    other => panic!("unexpected fixture delivery: {other:?}"),
                };
                observation.view = BrowserViewRef {
                    lease: event.lease,
                    epoch: event.epoch,
                };
                if committed {
                    self.command(
                        BrowserCommandKind::Ack,
                        json!({ "view": observation.view, "sequence": event.sequence }),
                        None,
                    );
                }
                if accepted(&status, &observation.entries) {
                    return status;
                }
            }
        })
        .await
        .expect("the HDFS observation did not settle")
    }

    fn rebind(&self, previous: &HdfsWorkspaceMount, replacement: HdfsWorkspaceMount) {
        let root = self
            .workbench
            .workspace()
            .rebind_hdfs(&self.root, previous, replacement.clone())
            .unwrap();
        assert_eq!(root.root_id, self.root);
        self.browser.rebind_hdfs_root(&self.root, &replacement);
        self.process
            .drain_remote_storage_session(&previous.connection.key)
            .unwrap();
    }
}

fn mount(
    port: u16,
    revision: &str,
    user: &str,
    minimum: MinimumProtectionV2,
) -> HdfsWorkspaceMount {
    let configuration = HdfsConnectionConfigV2::new(
        HdfsAuthenticationInputV2::Simple { user_name: user },
        &[NameNodeInputV2 {
            endpoint: EndpointInput {
                host: "127.0.0.1",
                port,
            },
            service_principal: None,
        }],
        minimum,
        DataNodeAddressModeV2::Ip,
        None,
        &[],
    )
    .unwrap();
    HdfsWorkspaceMount {
        mount_id: "mount-fixture".into(),
        display_name: "Fixture".into(),
        path: HdfsAbsolutePath::new("/browse").unwrap(),
        connection: HdfsConnectionBinding {
            key: StorageSessionKey {
                connection_id: "connection-fixture".into(),
                connection_revision: revision.into(),
                credential_binding: "anonymous-fixture".into(),
                trust_epoch: 0,
            },
            display_name: "SIMPLE fixture".into(),
            configuration: Arc::new(configuration),
        },
    }
}

fn completed(status: BrowserViewStatus) {
    assert_eq!(
        status.freshness.lease_acquisition,
        BrowserLeaseAcquisition::NoCredential
    );
    assert!(
        matches!(
            status.coverage.traversal,
            BrowserTraversal::CompletedTraversal {
                basis: BrowserCompletenessBasis::ServerReported
            }
        ),
        "{status:?}"
    );
}

fn refused(status: BrowserViewStatus, code: BrowserErrorCode) {
    assert!(
        matches!(status.freshness.state, BrowserFreshnessState::Paused { issue } if issue.code == code)
    );
}

#[tokio::test]
#[ignore = "runs the local Python SIMPLE NameNode fixture"]
async fn hdfs_browser_publishes_a_full_native_batch() {
    let server = Fixture::start(None);
    let port = server.wait_for(|event| event["event"] == "ready").await["port"]
        .as_u64()
        .unwrap() as u16;
    let mut mounted = mount(
        port,
        "full-native-batch",
        "reader",
        MinimumProtectionV2::FollowCluster,
    );
    mounted.path = HdfsAbsolutePath::new("/full-batch").unwrap();
    let mut fixture = BrowserFixture::open(mounted).await;
    let mut observation = fixture.observe(json!({ "kind": "root" }));
    let status = fixture.settle(&mut observation).await;
    assert_eq!(status.coverage.observed_entries, 500, "{status:?}");
    assert_eq!(observation.entries[0].name.display, "item-000.parquet");
    assert!(status.navigation.next.is_some());
    completed(status);
    fixture.release(observation);
    fixture.browser.close();
}

#[cfg(feature = "hdfs-kerberos")]
#[tokio::test]
#[ignore = "runs the local Python SIMPLE NameNode fixture"]
async fn hdfs_settings_authority_revocation_preserves_rows_and_fences_pending_publication() {
    let server = Fixture::start(None);
    let port = server.wait_for(|event| event["event"] == "ready").await["port"]
        .as_u64()
        .unwrap() as u16;
    let mut fixture = BrowserFixture::open(mount(
        port,
        "revision-fence",
        "reader",
        MinimumProtectionV2::FollowCluster,
    ))
    .await;
    let mut root = fixture.observe(json!({ "kind": "root" }));
    completed(fixture.settle(&mut root).await);
    let retained = root.entries.clone();
    let mut pending = fixture.observe(root.child("hold"));
    server
        .wait_for(|event| {
            event["event"] == "request"
                && event["method"] == "getListing"
                && event["path"] == "/browse/hold"
        })
        .await;
    fixture.process.revoke_remote_settings_authority();
    fixture.browser.revoke_hdfs_settings_authority();
    refused(
        fixture.settle(&mut pending).await,
        BrowserErrorCode::Revoked,
    );
    assert!(pending.entries.is_empty());
    refused(fixture.settle(&mut root).await, BrowserErrorCode::Revoked);
    assert_eq!(root.entries, retained);
}

#[tokio::test]
#[ignore = "runs the local Python SIMPLE NameNode fixture"]
async fn hdfs_browser_reuses_sessions_and_preserves_the_original_call_on_rebind() {
    let server = Fixture::start(None);
    let port = server.wait_for(|event| event["event"] == "ready").await["port"]
        .as_u64()
        .unwrap() as u16;
    let initial = mount(
        port,
        "revision-1",
        "reader",
        MinimumProtectionV2::FollowCluster,
    );
    let mut fixture = BrowserFixture::open(initial.clone()).await;
    let mut root = fixture.observe(json!({ "kind": "root" }));
    completed(fixture.settle(&mut root).await);
    for index in 1..=20 {
        let mut child = fixture.observe(root.child(&format!("dir-{index:02}")));
        completed(fixture.settle(&mut child).await);
        if index == 1 {
            let mut nested = fixture.observe(child.child("nested"));
            completed(fixture.settle(&mut nested).await);
            assert_eq!(nested.entries[0].name.display, "events.parquet");
            fixture.release(nested);
            fixture.refresh(&mut child);
            completed(fixture.settle(&mut child).await);
        }
        fixture.release(child);
    }
    assert_eq!(
        server.connections(),
        1,
        "the sequential expansions must share one TCP socket"
    );

    let mut retry = fixture.observe(root.child("retry"));
    completed(fixture.settle(&mut retry).await);
    assert_eq!(retry.entries[0].name.display, "recovered.parquet");
    fixture.release(retry);
    assert_eq!(
        server.connections(),
        2,
        "one external retry reconnects the admitted operation"
    );

    let mut denied = fixture.observe(root.child("denied"));
    refused(
        fixture.settle(&mut denied).await,
        BrowserErrorCode::PermissionDenied,
    );
    fixture.release(denied);
    let mut replaced = fixture.observe(root.child("replaced"));
    refused(
        fixture.settle(&mut replaced).await,
        BrowserErrorCode::ContinuationInvalid,
    );
    fixture.release(replaced);
    let held = fixture.observe(root.child("hold"));
    let requested = server
        .wait_for(|event| {
            event["event"] == "request"
                && event["method"] == "getListing"
                && event["path"] == "/browse/hold"
        })
        .await;
    let first = requested["socket"].clone();
    fixture.release(held);
    server
        .wait_for(|event| event["event"] == "canceled" && event["socket"] == first)
        .await;

    let _old = fixture.observe(root.child("hold"));
    let requested = server
        .wait_for(|event| {
            event["event"] == "request"
                && event["method"] == "getListing"
                && event["path"] == "/browse/hold"
                && event["socket"] != first
        })
        .await;
    let old_socket = requested["socket"].clone();
    let edited = mount(
        port,
        "revision-2",
        "reader-edited",
        MinimumProtectionV2::FollowCluster,
    );
    fixture.rebind(&initial, edited.clone());
    fixture
        .receive_until(&mut root, |status| {
            matches!(
                status.root,
                BrowserRootState::Rebinding {
                    phase: BrowserRebindingPhase::AwaitingActivation
                }
            )
        })
        .await;
    assert!(
        root.entries
            .iter()
            .any(|entry| entry.name.display == "dir-20")
    );
    fixture.release(root);
    let mut root = fixture.observe(json!({ "kind": "root" }));
    completed(fixture.settle(&mut root).await);
    server
        .wait_for(|event| event["event"] == "connection" && event["user"] == "reader-edited")
        .await;
    server
        .wait_for(|event| {
            event["event"] == "reply"
                && event["method"] == "getListing"
                && event["path"] == "/browse/hold"
                && event["socket"] == old_socket
        })
        .await;

    let mut path = edited.clone();
    path.path = HdfsAbsolutePath::new("/browse/denied").unwrap();
    assert!(matches!(
        path.check_root(&fixture.process).await,
        HdfsCheckOutcome::Refused {
            reason: HdfsCheckFailure::PermissionDenied,
            ..
        }
    ));

    let private = mount(
        port,
        "revision-3",
        "reader-edited",
        MinimumProtectionV2::PrivacyRequired,
    );
    fixture.rebind(&edited, private.clone());
    assert!(
        matches!(private.connection.check_candidate(&fixture.process).await.map_err(|error| HdfsCheckOutcome::from_storage(error.reason)),
        Err(HdfsCheckOutcome::Refused { reason: HdfsCheckFailure::ProtectionInsufficient,
            protection: Some(protection) }) if matches!(protection.name_node, HdfsLinkProtection::None))
    );
    let connections = server.connections();
    assert!(matches!(
        private.check_root(&fixture.process).await,
        HdfsCheckOutcome::Refused {
            reason: HdfsCheckFailure::ProtectionInsufficient,
            protection: None,
        }
    ));
    let mut root = fixture.observe(json!({ "kind": "root" }));
    refused(
        fixture.settle(&mut root).await,
        BrowserErrorCode::TrustChanged,
    );
    assert_eq!(
        server.connections(),
        connections,
        "browse refuses the configured minimum before contact"
    );

    let mismatch = mount(
        port,
        "revision-4",
        "mismatch",
        MinimumProtectionV2::FollowCluster,
    );
    fixture.rebind(&private, mismatch);
    let mut root = fixture.observe(json!({ "kind": "root" }));
    refused(
        fixture.settle(&mut root).await,
        BrowserErrorCode::Unauthorized,
    );
    fixture.browser.close();
}

#[tokio::test]
#[ignore = "runs the local SIMPLE NameNode and DataNode fixture"]
async fn hdfs_open_binds_the_browser_file_and_observes_append_rewrite_and_delete() {
    let original = include_bytes!("../../../../../../test-data/prisena-demo.parquet");
    let directory = tempfile::tempdir().unwrap();
    let backing_file = directory.path().join("events.parquet");
    std::fs::write(&backing_file, original).unwrap();
    let server = Fixture::start(Some(&backing_file));
    let port = server.wait_for(|event| event["event"] == "ready").await["port"]
        .as_u64()
        .unwrap() as u16;
    let source = mount(
        port,
        "revision-1",
        "reader",
        MinimumProtectionV2::FollowCluster,
    );
    let mut fixture = BrowserFixture::open(source.clone()).await;
    let mut root = fixture.observe(json!({ "kind": "root" }));
    completed(fixture.settle(&mut root).await);
    let mut child = fixture.observe(root.child("dir-01"));
    completed(fixture.settle(&mut child).await);
    let mut nested = fixture.observe(child.child("nested"));
    completed(fixture.settle(&mut nested).await);
    let entry = nested
        .entries
        .iter()
        .find(|entry| entry.name.display == "extensionless")
        .unwrap();
    let selection = BrowserOpenSelection::CurrentNameBinding {
        view: nested.view.clone(),
        display_id: entry.display_id.clone(),
    };
    let prepared = fixture
        .browser
        .prepare_open(&fixture.document, &selection)
        .unwrap();
    assert!(prepared.is_remote_range());
    let selected = prepared
        .hdfs_range_selection(fixture.workbench.workspace())
        .unwrap();
    assert!(
        selected.picked_file.is_none(),
        "current-name Open observes a fresh witness"
    );
    let exact = BrowserOpenSelection::SameObservedObject {
        view: nested.view.clone(),
        display_id: entry.display_id.clone(),
        observation_generation: entry.observation_generation,
    };
    let prepared_exact = fixture
        .browser
        .prepare_open(&fixture.document, &exact)
        .unwrap();
    assert!(
        prepared_exact
            .hdfs_range_selection(fixture.workbench.workspace())
            .unwrap()
            .picked_file
            .is_some()
    );
    assert_eq!(selected.session_key, source.connection.key);
    assert_eq!(
        selected.source_path,
        format!("hdfs://127.0.0.1:{port}/browse/dir-01/nested/extensionless")
    );

    let storage = fixture.process.storage_access().unwrap();
    let session = (selected.resolve_session)(&storage, &selected.session_key).unwrap();
    let scope = RequestScope {
        session,
        operation: storage
            .begin_operation(session, OPEN_ENVELOPE, None)
            .unwrap(),
    };
    let stat = StatRequest {
        scope,
        locator: selected.locator.clone(),
        kind: StatKind::FileWitness,
    };
    let initial = storage
        .stat(stat.clone())
        .await
        .unwrap()
        .value
        .witness
        .unwrap();
    assert_eq!(
        storage
            .hdfs_operation_protection(scope)
            .unwrap()
            .unwrap()
            .data_node,
        None
    );
    let read = storage
        .read_range(ReadRangeRequest {
            scope,
            file: BoundFile {
                locator: selected.locator,
                witness: initial.clone(),
            },
            offset: 0,
            length: original.len().try_into().unwrap(),
        })
        .await
        .unwrap();
    assert_eq!(read.value.as_bytes(), original);
    drop(read);
    let final_witness = storage
        .stat(stat.clone())
        .await
        .unwrap()
        .value
        .witness
        .unwrap();
    assert_eq!(final_witness, initial);
    let protection = storage.hdfs_operation_protection(scope).unwrap().unwrap();
    assert_eq!(protection.name_node, Protection::None);
    assert_eq!(protection.data_node, Some(Protection::None));

    let mut appended = std::fs::OpenOptions::new()
        .append(true)
        .open(&backing_file)
        .unwrap();
    appended.write_all(b"append").unwrap();
    drop(appended);
    assert_ne!(
        storage
            .stat(stat.clone())
            .await
            .unwrap()
            .value
            .witness
            .unwrap(),
        initial
    );
    let mut rewritten = original.to_vec();
    rewritten[4] ^= 1;
    std::fs::write(&backing_file, rewritten).unwrap();
    let rewrite = storage
        .stat(stat.clone())
        .await
        .unwrap()
        .value
        .witness
        .unwrap();
    assert_eq!(rewrite.file_len(), initial.file_len());
    assert_ne!(rewrite, initial);
    std::fs::remove_file(backing_file).unwrap();
    assert_eq!(
        storage.stat(stat).await.unwrap_err().reason,
        StorageFailure::NotFound
    );
    storage.cancel_operation(scope.operation);
    fixture.browser.close();
}

#[test]
fn path_edits_replace_root_identity_even_when_the_path_returns() {
    let registry = crate::workspace_root::SelectedWorkspaceRegistry::default();
    let first = mount(
        8020,
        "revision-1",
        "reader",
        MinimumProtectionV2::FollowCluster,
    );
    let original = registry.bind_hdfs(first.clone()).unwrap();
    let mut edited = first.clone();
    edited.path = HdfsAbsolutePath::new("/browse/dir-01").unwrap();
    let destination = registry
        .rebind_hdfs(&original.root_id, &first, edited.clone())
        .unwrap();
    let returned = registry
        .rebind_hdfs(&destination.root_id, &edited, first)
        .unwrap();
    assert_ne!(destination.root_id, original.root_id);
    assert_ne!(returned.root_id, original.root_id);
    assert_eq!(
        returned.remote.unwrap().mount_id,
        destination.remote.unwrap().mount_id
    );
}

fn stock_ha_mount() -> (HdfsWorkspaceMount, Vec<std::net::SocketAddr>) {
    let endpoints = std::env::var("PRISENA_TEST_HA_NAME_NODES").unwrap();
    let nodes: Vec<std::net::SocketAddr> = endpoints
        .split(',')
        .map(|entry| entry.parse().unwrap())
        .collect();
    assert_eq!(nodes.len(), 2);
    assert!(nodes.iter().all(|endpoint| endpoint.ip().is_loopback()));
    let ports = std::env::var("PRISENA_TEST_HA_DATA_PORTS").unwrap();
    let ports: Vec<u16> = ports.split(',').map(|port| port.parse().unwrap()).collect();
    assert_eq!(ports.len(), 3);
    let mut mounted = mount(
        nodes[0].port(),
        "stock-ha-1",
        "reader",
        MinimumProtectionV2::FollowCluster,
    );
    mounted.connection.configuration = Arc::new(
        HdfsConnectionConfigV2::new(
            HdfsAuthenticationInputV2::Simple {
                user_name: "reader",
            },
            &nodes
                .iter()
                .map(|node| NameNodeInputV2 {
                    endpoint: EndpointInput {
                        host: "127.0.0.1",
                        port: node.port(),
                    },
                    service_principal: None,
                })
                .collect::<Vec<_>>(),
            MinimumProtectionV2::FollowCluster,
            DataNodeAddressModeV2::Hostname,
            Some(
                &ports
                    .iter()
                    .map(|port| EndpointInput {
                        host: "localhost",
                        port: *port,
                    })
                    .collect::<Vec<_>>(),
            ),
            &[],
        )
        .unwrap(),
    );
    (mounted, nodes)
}

#[tokio::test]
#[ignore = "run against the pinned stock HA Hadoop fixture before and after a replica stops"]
async fn stock_ha_explorer_finds_the_replicated_oracle() {
    let (mounted, nodes) = stock_ha_mount();
    let mut fixture = BrowserFixture::open(mounted.clone()).await;
    let checked = mounted
        .connection
        .check_candidate(&fixture.process)
        .await
        .unwrap();
    assert_eq!(
        checked.reply().value.responding_name_node,
        Some(nodes[1].to_string())
    );
    checked.promote().unwrap();
    let HdfsCheckOutcome::Verified { protection } = mounted.check_root(&fixture.process).await
    else {
        panic!("the mounted stock HA directory should pass Path Check")
    };
    assert_eq!(protection.responding_name_node, Some(nodes[1].to_string()));

    let mut root = fixture.observe(json!({"kind":"root"}));
    completed(fixture.settle(&mut root).await);
    assert_eq!(
        root.entries
            .iter()
            .map(|row| row.name.display.as_str())
            .collect::<Vec<_>>(),
        ["dir-01", "oracle.parquet"]
    );
    let mut child = fixture.observe(root.child("dir-01"));
    completed(fixture.settle(&mut child).await);
    assert_eq!(
        child
            .entries
            .iter()
            .map(|row| row.name.display.as_str())
            .collect::<Vec<_>>(),
        ["nested"]
    );
    fixture.release(child);
    fixture.release(root);
    fixture.browser.close();
}

#[tokio::test]
#[ignore = "uses the real Hadoop HA erasure coding and encryption zone fixtures"]
async fn stock_ha_explorer_preserves_unreadable_layout_evidence() {
    let (mounted, _) = stock_ha_mount();
    let mut fixture = BrowserFixture::open(mounted).await;
    let mut root = fixture.observe(json!({"kind":"root"}));
    completed(fixture.settle(&mut root).await);
    let samples = [
        (
            "erasure-coded",
            BrowserEntryKind::HdfsErasureCoded,
            "storageBrowserErasureCoded",
        ),
        (
            "encryption-zone",
            BrowserEntryKind::HdfsEncryptionZone,
            "storageBrowserEncryptionZone",
        ),
    ];
    for (name, kind, reason) in samples {
        let directory = root
            .entries
            .iter()
            .find(|entry| entry.name.display == name)
            .unwrap();
        assert_eq!(directory.kind, BrowserEntryKind::Directory);
        assert!(directory.directory_binding_epoch.is_some());
        let mut child = fixture.observe(root.child(name));
        completed(fixture.settle(&mut child).await);
        let entry = child
            .entries
            .iter()
            .find(|entry| entry.name.display == "oracle.parquet")
            .unwrap();
        assert_eq!(entry.kind, kind);
        assert_eq!(
            entry.size,
            Some(include_bytes!("../../../../../../test-data/prisena-demo.parquet").len() as u64)
        );
        assert!(entry.modified.is_some());
        let selection = BrowserOpenSelection::CurrentNameBinding {
            view: child.view.clone(),
            display_id: entry.display_id.clone(),
        };
        let refusal = fixture
            .browser
            .prepare_open(&fixture.document, &selection)
            .err()
            .unwrap();
        assert_eq!(open_refusal_code(&refusal), reason);
        println!(
            "Explorer kept {name}/oracle.parquet with {kind:?}; Open selection returned {reason}"
        );
        fixture.release(child);
    }
    fixture.release(root);
    fixture.browser.close();
}

#[tokio::test]
#[ignore = "run against the pinned stock SIMPLE Hadoop fixture"]
async fn stock_fixture_hdfs_browser_checks_and_lists_nested_directories() {
    let host =
        std::env::var("PRISENA_HDFS_FIXTURE_HOST").expect("set the stock fixture NameNode host");
    assert_eq!(host, "127.0.0.1");
    let port = std::env::var("PRISENA_HDFS_FIXTURE_PORT")
        .expect("set the stock fixture port")
        .parse()
        .unwrap();
    let user =
        std::env::var("PRISENA_HDFS_FIXTURE_USER").expect("set the stock fixture SIMPLE user");
    let mounted = mount(
        port,
        "stock-simple-1",
        &user,
        MinimumProtectionV2::FollowCluster,
    );
    let mut fixture = BrowserFixture::open(mounted.clone()).await;
    let checked = mounted
        .connection
        .check_candidate(&fixture.process)
        .await
        .unwrap();
    assert_eq!(checked.reply().value.name_node, Protection::None);
    assert_eq!(checked.reply().value.data_node, None);
    checked.promote().unwrap();
    assert!(matches!(
        mounted.check_root(&fixture.process).await,
        HdfsCheckOutcome::Verified { .. }
    ));

    let mut root = fixture.observe(json!({ "kind": "root" }));
    completed(fixture.settle(&mut root).await);
    let mut mixed = fixture.observe(root.child("mixed"));
    completed(fixture.settle(&mut mixed).await);
    assert_eq!(mixed.entries.len(), 21);
    assert_eq!(mixed.entries[6].name.display, "订单");
    assert_eq!(mixed.entries[7].name.display, "Alpha");
    assert_eq!(mixed.entries[13].name.display, "data_数据");
    assert_eq!(mixed.entries[14].name.display, "data_x");
    fixture.release(mixed);

    let connection = stock_namenode_socket(port);
    for index in 1..=20 {
        let mut child = fixture.observe(root.child(&format!("dir-{index:02}")));
        completed(fixture.settle(&mut child).await);
        if index == 1 {
            let mut nested = fixture.observe(child.child("nested"));
            completed(fixture.settle(&mut nested).await);
            assert!(
                nested
                    .entries
                    .iter()
                    .any(|entry| entry.name.display == "events.parquet")
            );
            fixture.release(nested);
            fixture.refresh(&mut child);
            completed(fixture.settle(&mut child).await);
        }
        fixture.release(child);
        assert_eq!(stock_namenode_socket(port), connection);
    }
    let mut denied = fixture.observe(root.child("denied"));
    refused(
        fixture.settle(&mut denied).await,
        BrowserErrorCode::PermissionDenied,
    );
    fixture.release(denied);

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let proxy_port = listener.local_addr().unwrap().port();
    let (received, held) = oneshot::channel();
    let proxy = tokio::spawn(async move {
        let (mut browser, _) = listener.accept().await.unwrap();
        let mut stock = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let (mut browser_request, _) = browser.split();
        let (mut stock_reply, mut stock_request) = stock.split();
        tokio::select! {
            copied = tokio::io::copy(&mut browser_request, &mut stock_request) => {
                assert!(copied.is_ok_and(|bytes| bytes > 0));
            }
            () = async {
                stock_reply.read_exact(&mut [0]).await.unwrap();
                received.send(()).unwrap();
                std::future::pending().await
            } => unreachable!(),
        }
    });
    let stalled = mount(
        proxy_port,
        "stock-simple-held",
        &user,
        MinimumProtectionV2::FollowCluster,
    );
    fixture.rebind(&mounted, stalled);
    let running = fixture.observe(json!({ "kind": "root" }));
    tokio::time::timeout(Duration::from_secs(5), held)
        .await
        .unwrap()
        .unwrap();
    fixture.release(running);
    tokio::time::timeout(Duration::from_secs(5), proxy)
        .await
        .unwrap()
        .unwrap();
    fixture.browser.close();
}

fn stock_namenode_socket(port: u16) -> String {
    let output = Command::new("/usr/sbin/lsof")
        .args([
            "-nP",
            "-a",
            "-p",
            &std::process::id().to_string(),
            &format!("-iTCP:{port}"),
            "-sTCP:ESTABLISHED",
            "-Fn",
        ])
        .output()
        .unwrap();
    assert!(output.status.success(), "expected one live NameNode socket");
    let addresses = String::from_utf8(output.stdout).unwrap();
    assert_eq!(
        addresses
            .lines()
            .filter(|line| line.starts_with('n'))
            .count(),
        1
    );
    addresses
}
