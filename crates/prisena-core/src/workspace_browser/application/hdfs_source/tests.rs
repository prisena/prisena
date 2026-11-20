use std::{
    fs::File,
    process::{Child, Command, Stdio},
};

use prisena_hdfs_contract::{
    DataNodeAddressModeV2, EndpointInput, HdfsAbsolutePath, HdfsAuthenticationInputV2,
    HdfsConnectionConfigV2, MinimumProtectionV2, NameNodeInputV2,
};
use prisena_storage_access::StorageSessionKey;
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::{
    ProcessWorkbenchRuntime, Workbench,
    hdfs_checks::{HdfsCheckFailure, HdfsCheckOutcome, HdfsLinkProtection},
    workspace_root::HdfsConnectionBinding,
};

use super::super::tests::{observe, outcome, service};
use super::*;

struct Fixture {
    server: Child,
    log: tempfile::NamedTempFile,
}

impl Fixture {
    fn start() -> Self {
        let log = tempfile::NamedTempFile::new().unwrap();
        let server = Command::new("python3")
            .args([
                concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../scripts/fixtures/hdfs-simple-namenode.py"
                ),
                "--hold-seconds",
                "1",
            ])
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
        let (send, events) = mpsc::unbounded_channel();
        let mut request = observe(1);
        request["root"] = self.root.clone().into();
        request["directory"] = directory;
        let reply = self.command(
            BrowserCommandKind::Gesture,
            request,
            Some(Arc::new(move |event| send.send(event).is_ok())),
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
                if matches!(
                    status.coverage.traversal,
                    BrowserTraversal::CompletedTraversal { .. }
                ) || matches!(status.freshness.state, BrowserFreshnessState::Paused { .. })
                {
                    return status;
                }
            }
        })
        .await
        .expect("the HDFS observation did not settle")
    }

    async fn rebind(&self, previous: &HdfsWorkspaceMount, replacement: HdfsWorkspaceMount) {
        let root = self
            .workbench
            .workspace()
            .rebind_hdfs(&self.root, previous, replacement)
            .unwrap();
        assert_eq!(root.root_id, self.root);
        self.browser.invalidate_hdfs_root(&self.root);
        self.process
            .drain_remote_storage_session(&previous.connection.key)
            .unwrap();
        self.prepare().await;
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
async fn hdfs_browser_reuses_sessions_and_preserves_the_original_call_on_rebind() {
    let server = Fixture::start();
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
    fixture.rebind(&initial, edited.clone()).await;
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
    fixture.rebind(&edited, private.clone()).await;
    assert!(
        matches!(private.connection.check_candidate(&fixture.process).await,
        Err(HdfsCheckOutcome::Refused { reason: HdfsCheckFailure::ProtectionInsufficient,
            protection: Some(protection) }) if matches!(protection.name_node, HdfsLinkProtection::None))
    );
    let connections = server.connections();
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
    fixture.rebind(&private, mismatch).await;
    let mut root = fixture.observe(json!({ "kind": "root" }));
    refused(
        fixture.settle(&mut root).await,
        BrowserErrorCode::Unauthorized,
    );
    fixture.browser.close();
}
