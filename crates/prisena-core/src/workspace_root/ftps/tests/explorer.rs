use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use tokio::sync::mpsc;

use crate::ProcessWorkbenchRuntime;
use crate::workspace_browser::application::{
    ApplicationBrowser, BrowserCommandKind, BrowserDocument,
};
use crate::workspace_browser::wire::*;

use super::{FtpsMountedRootSettingsV1, RemoteRootFileOpen, RemoteRootTransport, fixture};
use crate::workspace_root::RemoteRecognition;

struct Explorer {
    browser: Arc<ApplicationBrowser>,
    doc: BrowserDocument,
    root: String,
    view: BrowserViewRef,
    sequence: u64,
    events: mpsc::UnboundedReceiver<BrowserEvent>,
}

impl Explorer {
    fn reobserve(&mut self) {
        self.sequence += 1;
        let released = self.browser.command(
            &self.doc,
            BrowserCommandKind::Release,
            &json!({"requestSequence": self.sequence, "view": self.view}),
            None,
            Ok(()),
        );
        assert!(matches!(
            released,
            BrowserCommandReceipt::Sequenced {
                outcome: BrowserReceiptOutcome::Released,
                ..
            }
        ));
        self.sequence += 1;
        (self.view, self.events) =
            observe_root(&self.browser, &self.doc, &self.root, self.sequence, true);
    }

    fn activate(&mut self) {
        self.sequence += 1;
        let result = self.browser.command(
            &self.doc,
            BrowserCommandKind::Gesture,
            &json!({
                "requestSequence": self.sequence,
                "root": self.root,
                "directory": { "kind": "existingObservation" },
                "existing": self.view,
                "interest": "visibleDirectory",
                "activation": "activateForBrowsing",
                "query": { "sort": "sourceOrder" },
                "freshness": "explicitRetry",
                "windowRows": 50,
                "pins": { "selected": [], "expanded": [] }
            }),
            None,
            Ok(()),
        );
        self.view = observed_view(result);
    }

    async fn until(&mut self, expected: impl Fn(&BrowserViewStatus) -> bool) -> BrowserViewStatus {
        self.until_observation(|status, _| expected(status).then(|| status.clone()))
            .await
    }

    async fn until_observation<T>(
        &mut self,
        mut expected: impl FnMut(&BrowserViewStatus, &[BrowserEntry]) -> Option<T>,
    ) -> T {
        let mut last = None;
        tokio::time::timeout(Duration::from_secs(12), async {
            loop {
                let event = self.events.recv().await.expect("FTPS Explorer event");
                let (status, entries, committed) = match event.body {
                    BrowserEventBody::Snapshot { snapshot: BrowserSnapshot::Complete { window } } => (window.status, window.entries, true),
                    BrowserEventBody::Patch { patch } => (patch.status, patch.upserts, true),
                    BrowserEventBody::Status { status } => (status.state, Vec::new(), status.committed_view.is_some()),
                    _ => continue,
                };
                self.view = BrowserViewRef { lease: event.lease, epoch: event.epoch };
                if committed {
                    self.sequence += 1;
                    self.browser.command(&self.doc, BrowserCommandKind::Ack,
                        &json!({"requestSequence": self.sequence, "view": self.view, "sequence": event.sequence}),
                        None, Ok(()));
                }
                if let Some(result) = expected(&status, &entries) {
                    break result;
                }
                last = Some(status);
            }
        })
        .await
        .unwrap_or_else(|error| panic!("FTPS Explorer stopped advancing: {error}; {last:?}"))
    }
}

fn paused(status: &BrowserViewStatus, expected: BrowserErrorCode) -> bool {
    matches!(&status.freshness.state, BrowserFreshnessState::Paused { issue } if issue.code == expected)
}

fn observed_view(receipt: BrowserCommandReceipt) -> BrowserViewRef {
    match receipt {
        BrowserCommandReceipt::Sequenced {
            outcome: BrowserReceiptOutcome::Observed { view },
            ..
        } => view,
        other => panic!("FTPS Explorer refused the observation: {other:?}"),
    }
}

fn observe_root(
    browser: &ApplicationBrowser,
    doc: &BrowserDocument,
    root: &str,
    sequence: u64,
    activate: bool,
) -> (BrowserViewRef, mpsc::UnboundedReceiver<BrowserEvent>) {
    let (sender, events) = mpsc::unbounded_channel();
    let (kind, activation) = if activate {
        (BrowserCommandKind::Gesture, "activateForBrowsing")
    } else {
        (BrowserCommandKind::Observe, "preserveActivation")
    };
    let view = observed_view(browser.command(
        doc,
        kind,
        &json!({
            "requestSequence": sequence,
            "root": root,
            "directory": { "kind": "root" },
            "interest": "visibleDirectory",
            "activation": activation,
            "query": { "sort": "sourceOrder" },
            "freshness": "cachedAllowed",
            "windowRows": 50,
            "pins": { "selected": [], "expanded": [] }
        }),
        Some(Arc::new(move |event| sender.send(event).is_ok())),
        Ok(()),
    ));
    browser.confirm_receipt(doc, &view).unwrap();
    (view, events)
}

#[tokio::test]
#[ignore = "requires an owned stock FTPS fixture"]
async fn saved_mount_browses_after_original_certificate_confirmation() {
    let fixture = fixture();
    let process = Arc::new(ProcessWorkbenchRuntime::default());
    let workbench = Arc::new(process.create_workbench("ftps-fixture-window").unwrap());
    let storage = process.storage_access().unwrap();
    storage.set_vault_locked(true);
    let initial_mount = fixture.select();
    let root = workbench
        .workspace()
        .bind_ftps(initial_mount.clone())
        .unwrap();
    let remote = root.remote.unwrap();
    assert_eq!(remote.transport, RemoteRootTransport::FtpsPinnedCertificate);
    assert_eq!(remote.file_open, RemoteRootFileOpen::captured_copy());
    let browser = ApplicationBrowser::new().unwrap();
    let doc = browser.document();
    let permit = browser.reserve_preparation(&doc).unwrap();
    browser
        .prepare_ftps_source(
            Arc::clone(&workbench),
            doc.clone(),
            root.root_id.clone(),
            &permit,
            Arc::clone(&storage),
            Some(RemoteRecognition::new(BTreeMap::from([(
                "parquet".into(),
                [".parquet".into()].into(),
            )]))),
        )
        .await
        .unwrap();
    drop(permit);
    browser.start();
    let (view, events) = observe_root(&browser, &doc, &root.root_id, 1, false);
    let mut explorer = Explorer {
        browser,
        doc,
        root: root.root_id,
        view,
        sequence: 1,
        events,
    };
    explorer
        .until(|status| status.root == BrowserRootState::NotActivated)
        .await;
    explorer.activate();
    explorer
        .until(|status| paused(status, BrowserErrorCode::TrustChanged))
        .await;
    fixture.confirm();
    let pinned = fixture.select();
    assert_eq!(pinned.connection.key.trust_epoch, 1);
    let rebound = workbench
        .rebind_ftps_workspace(&explorer.root, &initial_mount, pinned.clone())
        .unwrap();
    assert_eq!(rebound.root_id, explorer.root);
    explorer.browser.rebind_ftps_root(&explorer.root, &pinned);
    explorer
        .until(|status| {
            matches!(
                status.root,
                BrowserRootState::Rebinding {
                    phase: BrowserRebindingPhase::AwaitingActivation
                }
            )
        })
        .await;
    explorer.reobserve();
    explorer
        .until(|status| paused(status, BrowserErrorCode::CredentialUnavailable))
        .await;
    storage.set_vault_locked(false);
    explorer.activate();
    if fixture.supports_mlsd {
        let mut parquet = None;
        let (status, display_id) = explorer
            .until_observation(|status, entries| {
                if let Some(entry) = entries.iter().find(|entry| {
                    entry.name.display == "regular.parquet"
                        && matches!(&entry.recognition, BrowserRecognition::Candidates { candidates }
                            if candidates.iter().any(|candidate| candidate.format_id == "parquet"))
                }) {
                    parquet = Some(entry.display_id.clone());
                }
                matches!(
                    status.coverage.traversal,
                    BrowserTraversal::CompletedTraversal {
                        basis: BrowserCompletenessBasis::ServerReported
                    } | BrowserTraversal::Truncated {
                        reason: BrowserLimitReason::ServerTruncation
                    } | BrowserTraversal::Partial {
                        reason: BrowserLimitReason::UnrepresentableEntries,
                        ..
                    }
                )
                .then_some(())?;
                parquet.clone().map(|display_id| (status.clone(), display_id))
            })
            .await;
        assert_eq!(
            status.navigation.comparator,
            BrowserComparator::NoGlobalOrder
        );
        let selection = BrowserOpenSelection::CurrentNameBinding {
            view: explorer.view.clone(),
            display_id,
        };
        assert!(
            explorer
                .browser
                .prepare_open(&explorer.doc, &selection)
                .unwrap()
                .is_captured_copy()
        );
    } else {
        explorer
            .until(|status| {
                status.navigation.qualification.reason
                    == Some(BrowserQualificationReason::MachineListingUnavailable)
            })
            .await;
    }
    let mut edited = pinned.clone();
    edited.root = FtpsMountedRootSettingsV1::new("/skips").unwrap();
    let rebound = workbench
        .rebind_ftps_workspace(&explorer.root, &pinned, edited.clone())
        .unwrap();
    assert_eq!(rebound.root_id, explorer.root);
    assert!(rebound.display_path.ends_with("/skips"));
    explorer.browser.rebind_ftps_root(&explorer.root, &edited);
    explorer
        .until(|status| {
            matches!(
                status.root,
                BrowserRootState::Rebinding {
                    phase: BrowserRebindingPhase::AwaitingActivation
                }
            )
        })
        .await;
    explorer.browser.close();
}
