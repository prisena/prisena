//! Application-layer FTPS browsing (WP11b) over the WP11a scripted FTPS
//! server on loopback, with the real core, authority, scheduler,
//! vault-backed registry and certificate observation store. No container
//! and no real network: design-correctness evidence, never native acceptance
//! or a protocol-library proof (that is `spikes/storage-browser-ftp/`).

use super::super::tests::{observe, outcome};
use super::*;
use crate::connection_registry::ConnectionAuthority;
use crate::connection_registry::ftps_access::FtpsAcquisitionError;
use crate::ftps_settings::{FtpsConnectionSettingsV1, FtpsMountedRootSettingsV1};
use crate::ftps_settings_migration_tests::create_ftps;
use crate::sftp_settings_migration_tests::{FakeVault, authority as vault_authority};
use crate::workspace_browser::driver::ftp::tests_support::{
    FakeServer, PASSWORD, Script, sha256, start,
};
use crate::workspace_root::{
    RemoteRecognition, RemoteRootFacts, RemoteRootTransport, SelectedWorkspaceRegistry,
};
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Default)]
struct Clock(AtomicU64);
impl BrowserClock for Clock {
    fn now(&self) -> Tick {
        Tick(self.0.load(Ordering::Acquire))
    }
}

/// The Tauri adapter's shape: reserve under the registry lock, resolve the
/// vault outside it.
#[derive(Clone)]
struct Registry {
    authority: Arc<Mutex<ConnectionAuthority>>,
}

impl BrowserMountAccess for Registry {
    async fn reacquire(
        &self,
        _: crate::connection_registry::SessionAccessIntent,
    ) -> Result<AccessLease, crate::connection_registry::ConnectionAuthorityError> {
        panic!("FTPS never reacquires an S3 Session")
    }
    async fn configuration(
        &self,
        mount: &str,
    ) -> Result<(MountedRootProjection, ConnectionProjection), BrowserCommandRefusal> {
        let snapshot = self.authority.lock().unwrap().snapshot();
        let mounted = snapshot
            .mounted_roots
            .iter()
            .find(|root| root.mount_id == mount)
            .cloned()
            .ok_or(BrowserCommandRefusal::StaleDirectoryBinding)?;
        let connection = snapshot
            .connections
            .iter()
            .find(|connection| connection.connection_id == mounted.connection_id)
            .cloned()
            .ok_or(BrowserCommandRefusal::StaleDirectoryBinding)?;
        Ok((mounted, connection))
    }
    async fn acquire(
        &self,
        _: crate::connection_registry::AccessIntent,
    ) -> Result<AccessLease, crate::connection_registry::ConnectionAuthorityError> {
        panic!("FTPS never acquires an S3 AccessLease")
    }
    async fn acquire_ftps(
        &self,
        request: FtpsBindingRequest,
    ) -> Result<FtpsAcquiredMaterial, FtpsAcquisitionError> {
        let resolution = self
            .authority
            .lock()
            .unwrap()
            .begin_ftps_acquisition(&request)?;
        resolution.resolve().await
    }
    async fn ftps_certificates(&self) -> Option<Arc<FtpsCertificateObservations>> {
        Some(self.authority.lock().unwrap().ftps_certificates())
    }
}

struct Fixture {
    _settings: tempfile::TempDir,
    vault: FakeVault,
    registry: Registry,
    server: FakeServer,
    _process: Arc<crate::ProcessWorkbenchRuntime>,
    workbench: Arc<crate::Workbench>,
    browser: Arc<ApplicationBrowser>,
    clock: Arc<Clock>,
    root_id: String,
    mount_id: String,
    connection_id: String,
    sequence: Mutex<u64>,
}

async fn fixture_with(script: Script) -> Fixture {
    let server = start(script).await;
    let vault = FakeVault::default();
    let (settings, mut authority) = vault_authority(&vault);
    let connection_id = create_ftps(
        &mut authority,
        FtpsConnectionSettingsV1::new(
            "127.0.0.1",
            server.addr.port(),
            crate::ftps_settings::FtpsModeV1::Explicit,
            "spike",
        )
        .unwrap(),
        std::str::from_utf8(PASSWORD).unwrap(),
    )
    .await;
    authority
        .apply(
            crate::connection_registry::ConnectionChangeIntent::CreateFtpsMountedRoot {
                expected_document_revision: authority.snapshot().document_revision,
                connection_id: connection_id.clone(),
                display_name: "Data".into(),
                root: FtpsMountedRootSettingsV1::new("/data").unwrap(),
            },
        )
        .unwrap();
    let snapshot = authority.snapshot();
    let mount = snapshot.mounted_roots[0].clone();
    let connection = snapshot.connections[0].clone();
    let process = Arc::new(crate::ProcessWorkbenchRuntime::default());
    let workbench = Arc::new(process.create_workbench("ftps-window").unwrap());
    let root = workbench
        .workspace()
        .bind_prepared(SelectedWorkspaceRegistry::prepare_browser_remote(
            RemoteRootFacts {
                mount_id: mount.mount_id.clone(),
                connection_id: connection.connection_id.clone(),
                connection_name: connection.display_name.clone(),
                connection_revision: connection.connection_revision.clone(),
                transport: RemoteRootTransport::FtpsPinnedCertificate,
            },
            "Data".into(),
            "ftps://spike@127.0.0.1/data".into(),
            RemoteRecognition::default(),
        ))
        .unwrap();
    let clock = Arc::new(Clock::default());
    let policy = Policy::resolve(&BrowserPolicy::proposed_v1(PolicyEpoch(1))).unwrap();
    let browser = ApplicationBrowser::with_runtime(Arc::new(Runtime {
        scheduler: Scheduler::new(policy, clock.now()),
        clock: clock.clone(),
    }))
    .unwrap();
    Fixture {
        _settings: settings,
        vault,
        registry: Registry {
            authority: Arc::new(Mutex::new(authority)),
        },
        server,
        _process: process,
        workbench,
        browser,
        clock,
        root_id: root.root_id,
        mount_id: mount.mount_id,
        connection_id,
        sequence: Mutex::new(0),
    }
}

async fn fixture() -> Fixture {
    fixture_with(Script::default()).await
}

fn status(event: &BrowserEvent) -> Option<&BrowserViewStatus> {
    match &event.body {
        BrowserEventBody::Status { status } => Some(&status.state),
        BrowserEventBody::Snapshot {
            snapshot: BrowserSnapshot::Complete { window },
        } => Some(&window.status),
        BrowserEventBody::Patch { patch } => Some(&patch.status),
        _ => None,
    }
}

fn paused_issue(event: &BrowserEvent) -> Option<BrowserIssue> {
    match &status(event)?.freshness.state {
        BrowserFreshnessState::Paused { issue } => Some(issue.clone()),
        _ => None,
    }
}

fn paused(event: &BrowserEvent) -> Option<BrowserErrorCode> {
    paused_issue(event).map(|issue| issue.code)
}

type Events = Arc<Mutex<Vec<BrowserEvent>>>;

impl Fixture {
    fn next_sequence(&self) -> u64 {
        let mut sequence = self.sequence.lock().unwrap();
        *sequence += 1;
        *sequence
    }

    /// The native shell's gesture path: prepare the source, then observe.
    async fn prepare(&self, gesture: bool) -> Result<(), BrowserCommandRefusal> {
        let document = self.browser.document();
        let permit = self.browser.reserve_preparation(&document)?;
        let (mount, connection) = self.registry.configuration(&self.mount_id).await?;
        self.browser.select_root(&document, &self.root_id)?;
        self.browser
            .prepare_ftps_source(
                self.workbench.clone(),
                document,
                self.root_id.clone(),
                gesture,
                &self.registry,
                &permit,
                mount,
                connection,
            )
            .await
    }

    async fn gesture(&self) -> (BrowserViewRef, Events) {
        self.prepare(true).await.unwrap();
        let document = self.browser.document();
        let mut request = observe(self.next_sequence());
        request["root"] = serde_json::json!(self.root_id);
        let events: Events = Arc::default();
        let received = events.clone();
        let sink: BrowserEventSink = Arc::new(move |event| {
            received.lock().unwrap().push(event);
            true
        });
        let BrowserReceiptOutcome::Observed { view } = outcome(self.browser.command_deferred(
            &document,
            BrowserCommandKind::Gesture,
            &request,
            Some(sink),
            Ok(()),
        )) else {
            panic!("the gesture observed the Root");
        };
        self.browser.confirm_receipt(&document, &view).unwrap();
        (view, events)
    }

    /// Pump the real native loop, acknowledging what the WebView applies.
    async fn pump_until(&self, events: &Events, done: impl Fn(&[BrowserEvent]) -> bool) {
        let document = self.browser.document();
        let mut acknowledged = 0;
        tokio::time::timeout(Duration::from_secs(20), async {
            loop {
                self.browser.pump();
                let sent = events.lock().unwrap()[acknowledged..].to_vec();
                acknowledged += sent.len();
                for event in sent {
                    if matches!(
                        event.body,
                        BrowserEventBody::Snapshot {
                            snapshot: BrowserSnapshot::Complete { .. }
                                | BrowserSnapshot::End { .. }
                        } | BrowserEventBody::Patch { .. }
                            | BrowserEventBody::Status { .. }
                    ) {
                        self.browser.command(
                            &document,
                            BrowserCommandKind::Ack,
                            &serde_json::json!({"requestSequence": self.next_sequence(),
                                "view": {"lease": event.lease, "epoch": event.epoch},
                                "sequence": event.sequence}),
                            None,
                            Ok(()),
                        );
                    }
                }
                if done(&events.lock().unwrap()) {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
        })
        .await
        .unwrap_or_else(|_| {
            let seen: Vec<_> = events
                .lock()
                .unwrap()
                .iter()
                .map(|event| {
                    format!(
                        "{:?} {:?}",
                        paused_issue(event),
                        status(event).map(|s| &s.coverage.traversal)
                    )
                })
                .collect();
            panic!("the browser did not reach the expected state: {seen:#?}")
        });
    }

    /// Every finite operation has settled (both sockets closed), so moving
    /// the manual clock cannot age a Pass that is still draining.
    async fn settle(&self) {
        tokio::time::timeout(Duration::from_secs(20), async {
            loop {
                self.browser.pump();
                if self.browser.runtime.scheduler.usage().tasks == 0 {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
        })
        .await
        .expect("every operation settled");
    }

    fn names(&self, view: &BrowserViewRef) -> Vec<Vec<u8>> {
        let document = self.browser.document();
        let mut state = self.browser.state.lock().unwrap();
        let Some(engine) = state.engine.as_mut() else {
            return Vec::new();
        };
        with_engine!(engine, core, {
            core.view(&document.0, view).map_or_else(
                |_| Vec::new(),
                |(projection, ..)| {
                    let mut names: Vec<Vec<u8>> = projection
                        .rows
                        .iter()
                        .filter(|row| row.visible)
                        .map(|row| row.native.key.name.bytes().to_vec())
                        .collect();
                    names.sort();
                    names
                },
            )
        })
    }

    fn rebinding(&self) -> bool {
        self.browser.state.lock().unwrap().rebinding
    }

    /// The native registry-change listener (host.rs) for this Root.
    async fn registry_changed(&self) {
        let (mount, connection) = self.registry.configuration(&self.mount_id).await.unwrap();
        let facts = ftps_binding(&connection).unwrap();
        self.browser.registry_configuration(
            connection.connection_revision.clone(),
            mount.root,
            facts.binding.trust_epoch,
        );
    }

    fn connection(&self) -> ConnectionProjection {
        self.registry
            .authority
            .lock()
            .unwrap()
            .snapshot()
            .connections[0]
            .clone()
    }

    fn observation(&self) -> Option<crate::ftps_certificate::FtpsCertificateObservationProjection> {
        self.connection().certificate_observation
    }

    /// The native certificate sheet accepted the current observation.
    fn confirm(&self) {
        let mut authority = self.registry.authority.lock().unwrap();
        let snapshot = authority.snapshot();
        let observation = snapshot.connections[0]
            .certificate_observation
            .clone()
            .unwrap();
        let prepared = authority
            .prepare_ftps_certificate_confirmation(
                snapshot.document_revision,
                &self.connection_id,
                &observation.observation_id,
            )
            .unwrap();
        authority
            .apply_ftps_certificate_confirmation(prepared)
            .unwrap();
    }

    fn sign_ins(&self) -> usize {
        self.server
            .commands()
            .iter()
            .filter(|line| line.as_str() == "PASS <expected>")
            .count()
    }

    fn connects(&self) -> usize {
        self.server.connections.load(Ordering::SeqCst)
    }

    /// First contact, confirmation and the rebinding gesture: a trusted,
    /// listed Root.
    async fn trusted(&self) -> (BrowserViewRef, Events) {
        let (_, events) = self.gesture().await;
        self.pump_until(&events, paused_with(BrowserErrorCode::TrustChanged))
            .await;
        self.confirm();
        self.registry_changed().await;
        let (view, events) = self.gesture().await;
        self.pump_until(&events, listed).await;
        (view, events)
    }
}

fn listed(events: &[BrowserEvent]) -> bool {
    events.iter().any(|event| {
        matches!(&event.body, BrowserEventBody::Snapshot { snapshot: BrowserSnapshot::Complete { window } } if !window.entries.is_empty())
            || matches!(&event.body, BrowserEventBody::Patch { patch } if !patch.upserts.is_empty())
    })
}

/// The Pass has ended: its FTPS connections are closed before time moves.
fn completed(events: &[BrowserEvent]) -> bool {
    events.iter().any(|event| {
        status(event).is_some_and(|status| {
            matches!(
                status.coverage.traversal,
                BrowserTraversal::CompletedTraversal { .. }
            )
        })
    })
}

fn completed_with(basis: BrowserCompletenessBasis) -> impl Fn(&[BrowserEvent]) -> bool {
    move |events| {
        events.iter().any(|event| {
            status(event).is_some_and(|status| {
                status.coverage.traversal
                    == BrowserTraversal::CompletedTraversal {
                        basis: basis.clone(),
                    }
            })
        })
    }
}

fn paused_with(code: BrowserErrorCode) -> impl Fn(&[BrowserEvent]) -> bool {
    move |events| events.iter().any(|event| paused(event) == Some(code))
}

fn paused_with_reason(reason: BrowserQualificationReason) -> impl Fn(&[BrowserEvent]) -> bool {
    move |events| {
        events.iter().any(|event| {
            paused_issue(event).is_some_and(|issue| issue.qualification_reason == Some(reason))
        })
    }
}

/// B14 first contact: the leaf is refused at the control handshake, before
/// `USER`/`PASS` (only `AUTH TLS` and the ClientHello reach the server), and
/// reported with its exact pin and facts; nothing reconnects while it is
/// unresolved, and confirmation rebinds the Root before it browses.
#[tokio::test]
async fn first_contact_stops_before_sign_in_and_confirmation_rebinds_before_browsing() {
    let f = fixture().await;
    // Installing the Root is memory-only: no connection, no vault read.
    f.prepare(false).await.unwrap();
    assert_eq!(f.connects(), 0);
    let (_, events) = f.gesture().await;
    f.pump_until(&events, paused_with(BrowserErrorCode::TrustChanged))
        .await;
    assert_eq!(f.connects(), 1);
    assert!(!f.server.sent_credentials(), "no USER or PASS before trust");
    assert_eq!(f.server.commands(), ["AUTH TLS"]);
    let observation = f.observation().unwrap();
    assert_eq!(
        observation.kind,
        crate::ftps_certificate::FtpsCertificateObservationKind::FirstContact
    );
    assert_eq!(
        observation.fingerprint,
        crate::ftps_settings::certificate_fingerprint(sha256(f.server.leaf().as_ref()))
    );
    assert_eq!(
        (observation.host.as_str(), observation.port),
        ("127.0.0.1", f.server.addr.port())
    );
    assert_eq!(observation.facts.subject(), Some("CN=localhost"));
    assert!(
        observation
            .facts
            .subject_alternative_names()
            .contains(&"IP:127.0.0.1".to_owned())
    );
    // While it is unresolved no further connection is attempted (B14).
    let (_, again) = f.gesture().await;
    f.pump_until(&again, paused_with(BrowserErrorCode::TrustChanged))
        .await;
    assert_eq!(f.connects(), 1);

    f.confirm();
    assert!(f.observation().is_none());
    f.registry_changed().await;
    assert!(
        f.rebinding(),
        "a new trust epoch is a configuration change (D4)"
    );
    for _ in 0..20 {
        f.browser.pump();
        tokio::task::yield_now().await;
    }
    assert_eq!(f.connects(), 1, "nothing reconnects until the next gesture");
    let (view, events) = f.gesture().await;
    f.pump_until(&events, listed).await;
    assert!(!f.rebinding());
    assert_eq!(f.names(&view), vec![b"a.txt".to_vec(), b"sub".to_vec()]);
    assert_eq!(f.sign_ins(), 1);
    assert!(
        f.connection().certificate_matched_at_unix_ms.is_some(),
        "a match is recorded for the trust panel"
    );
    f.browser.close();
}

/// B14 change: a renewed or substituted certificate stops new connections
/// before `USER`/`PASS` until it is verified; neither a retry, a gesture nor
/// background calibration passes it, Dismiss checks again against the same
/// pin, and only an explicit replacement (a new epoch) resumes browsing.
#[tokio::test]
async fn a_changed_certificate_stops_new_connections_until_it_is_verified() {
    let f = fixture().await;
    let (view, _) = f.trusted().await;
    assert_eq!(f.names(&view).len(), 2);
    let sign_ins = f.sign_ins();
    f.settle().await;

    let renewed = f.server.rotate_certificate();
    let (_, events) = f.gesture().await;
    f.pump_until(&events, paused_with(BrowserErrorCode::TrustChanged))
        .await;
    assert_eq!(
        f.sign_ins(),
        sign_ins,
        "no credential reached the new certificate"
    );
    let changed = f.observation().unwrap();
    assert_eq!(
        changed.kind,
        crate::ftps_certificate::FtpsCertificateObservationKind::Changed
    );
    assert_eq!(
        changed.fingerprint,
        crate::ftps_settings::certificate_fingerprint(sha256(renewed.as_ref()))
    );
    let pinned = f.connection().certificate_trust.unwrap();
    assert_ne!(pinned.fingerprint(), changed.fingerprint, "both are shown");
    assert_eq!(
        f.names(&view).len(),
        2,
        "a trust failure is not an empty directory"
    );
    // Neither a retry nor background calibration reaches the server.
    let connects = f.connects();
    let (_, retry) = f.gesture().await;
    f.pump_until(&retry, paused_with(BrowserErrorCode::TrustChanged))
        .await;
    f.clock.0.store(3_600_000, Ordering::Release);
    for _ in 0..50 {
        f.browser.pump();
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    assert_eq!(f.connects(), connects);
    assert_eq!(pinned.trust_epoch(), 1, "never re-trusted automatically");

    // Dismiss fences the Root; the next gesture checks the same pin again.
    f.registry
        .authority
        .lock()
        .unwrap()
        .clear_ftps_certificate_observation(&f.connection_id, &changed.observation_id)
        .unwrap();
    f.browser.connection_trust_cleared(&f.connection_id);
    assert!(f.rebinding());
    let (_, events) = f.gesture().await;
    f.pump_until(&events, paused_with(BrowserErrorCode::TrustChanged))
        .await;
    assert_eq!(f.connects(), connects + 1);
    assert_eq!(f.sign_ins(), sign_ins);

    // Explicit verification replaces the pin (epoch 2) and rebinds.
    f.confirm();
    f.registry_changed().await;
    assert!(f.rebinding());
    let (view, events) = f.gesture().await;
    f.pump_until(&events, listed).await;
    assert_eq!(f.names(&view).len(), 2);
    assert_eq!(f.sign_ins(), sign_ins + 1);
    assert_eq!(f.connection().certificate_trust.unwrap().trust_epoch(), 2);
    f.browser.close();
}

#[tokio::test]
async fn a_locked_vault_refuses_new_ftps_operations_and_unlock_resumes_them() {
    let f = fixture().await;
    let (view, _) = f.trusted().await;
    f.settle().await;
    let connects = f.connects();
    // No mounted Generation exists: a locked vault refuses the next
    // operation (gestures included) before any connection.
    f.vault.locked.store(true, Ordering::SeqCst);
    f.server.update(|script| {
        script.listing =
            b"type=file;size=1; a.txt\r\ntype=dir; sub\r\ntype=file;size=2; c.json\r\n".to_vec();
    });
    let (_, locked) = f.gesture().await;
    f.pump_until(
        &locked,
        paused_with(BrowserErrorCode::CredentialUnavailable),
    )
    .await;
    assert_eq!(f.connects(), connects);
    assert_eq!(f.names(&view).len(), 2, "rows observed earlier are kept");
    // The vault-changed hint resumes paused work without a new gesture.
    f.vault.locked.store(false, Ordering::SeqCst);
    f.browser.credentials_available();
    f.pump_until(&locked, |events| {
        events.iter().any(|event| {
            matches!(&event.body, BrowserEventBody::Snapshot { snapshot: BrowserSnapshot::Complete { window } } if window.entries.len() == 3)
                || matches!(&event.body, BrowserEventBody::Patch { patch } if !patch.upserts.is_empty())
        })
    })
    .await;
    assert!(f.connects() > connects);
    f.browser.close();
}

/// Disconnect recovery: a failed calibration keeps observed rows, recovery
/// waits the FTPS floor (exponential from it), and then resumes without a
/// gesture once the server answers again.
#[tokio::test]
async fn an_unreachable_server_recovers_by_budgeted_calibration_without_a_gesture() {
    let f = fixture().await;
    let (view, events) = f.trusted().await;
    f.pump_until(&events, completed).await;
    f.settle().await;
    f.server.set_unreachable(true);
    f.server.update(|script| {
        script.listing = b"type=dir; sub\r\ntype=file;size=4; d.parquet\r\n".to_vec();
    });
    let interval = f
        .browser
        .runtime
        .scheduler
        .policy()
        .ftps_calibration_interval(BrowserInterest::VisibleDirectory);
    f.clock
        .0
        .store(interval.as_millis() as u64 + 1, Ordering::Release);
    f.pump_until(&events, paused_with(BrowserErrorCode::EndpointUnavailable))
        .await;
    f.settle().await;
    assert_eq!(
        f.names(&view),
        vec![b"a.txt".to_vec(), b"sub".to_vec()],
        "a failed calibration never removes observed rows"
    );
    f.server.set_unreachable(false);
    let connects = f.connects();
    f.clock
        .0
        .store(2 * interval.as_millis() as u64 - 1_000, Ordering::Release);
    for _ in 0..50 {
        f.browser.pump();
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    assert_eq!(f.connects(), connects, "recovery keeps the FTPS floor");
    f.clock.0.store(3_600_000, Ordering::Release);
    f.pump_until(&events, |_| {
        let names = f.names(&view);
        names.contains(&b"d.parquet".to_vec()) && !names.contains(&b"a.txt".to_vec())
    })
    .await;
    assert_eq!(f.names(&view), vec![b"d.parquet".to_vec(), b"sub".to_vec()]);
    f.browser.close();
}

/// NotQualified findings surface with their reason, never as an empty
/// directory: no MLSD (LIST is never parsed), and TLS or data protection
/// refused before sign-in (nothing secret sent; no downgrade).
#[tokio::test]
async fn missing_mlsd_and_refused_tls_or_protection_are_not_qualified() {
    let refused_tls = fixture_with(Script {
        auth_reply: b"534 TLS not available\r\n",
        ..Script::default()
    })
    .await;
    let (view, events) = refused_tls.gesture().await;
    refused_tls
        .pump_until(
            &events,
            paused_with_reason(BrowserQualificationReason::TlsListingNotQualified),
        )
        .await;
    assert!(!refused_tls.server.sent_credentials());
    assert!(
        refused_tls.observation().is_none(),
        "no certificate was seen"
    );
    assert_eq!(refused_tls.names(&view), Vec::<Vec<u8>>::new());
    refused_tls.browser.close();

    for (change, reason) in [
        (
            Box::new(|script: &mut Script| {
                script.feat_reply = b"211-Features:\r\n EPSV\r\n PBSZ\r\n211 End\r\n".to_vec();
            }) as Box<dyn Fn(&mut Script)>,
            BrowserQualificationReason::MachineListingUnavailable,
        ),
        (
            Box::new(|script: &mut Script| script.prot_reply = b"536 PROT P refused\r\n"),
            BrowserQualificationReason::TlsListingNotQualified,
        ),
    ] {
        let f = fixture().await;
        let (_, events) = f.gesture().await;
        f.pump_until(&events, paused_with(BrowserErrorCode::TrustChanged))
            .await;
        f.confirm();
        f.registry_changed().await;
        let sign_ins = f.sign_ins();
        f.server.update(|script| change(script));
        let (_, events) = f.gesture().await;
        f.pump_until(&events, paused_with_reason(reason)).await;
        if reason == BrowserQualificationReason::TlsListingNotQualified {
            assert_eq!(f.sign_ins(), sign_ins, "PROT P refused before PASS");
        }
        assert!(
            !f.server
                .commands()
                .iter()
                .any(|line| line.starts_with("LIST")),
            "LIST is never sent"
        );
        f.browser.close();
    }
}

/// B21: a clean end is only ServerReported (mirror semantics); Pure-FTPd's
/// truncation notice lowers a legal end to KnownTruncated, which the core
/// shows as a Partial traversal (server truncation), never as complete.
#[tokio::test]
async fn a_legal_end_is_server_reported_and_a_truncation_notice_is_known_truncated() {
    let f = fixture().await;
    let (_, events) = f.trusted().await;
    f.pump_until(
        &events,
        completed_with(BrowserCompletenessBasis::ServerReported),
    )
    .await;
    f.settle().await;
    f.server.update(|script| {
        script.completion =
            b"226-Output truncated to 2 matches\r\n226 2 matches total\r\n".to_vec();
    });
    let (_, events) = f.gesture().await;
    // The core never calls a truncated listing complete: the traversal is
    // Partial (server truncation) and must restart to see more.
    f.pump_until(&events, |events| {
        events.iter().any(|event| {
            status(event).is_some_and(|status| {
                status.coverage.traversal
                    == BrowserTraversal::Partial {
                        reason: BrowserLimitReason::ServerTruncation,
                        restart_required: true,
                    }
            })
        })
    })
    .await;
    f.browser.close();
}

#[tokio::test]
async fn ftps_open_is_refused_and_the_status_discloses_per_operation_acquisition() {
    let f = fixture().await;
    let (view, events) = f.trusted().await;
    let status = events
        .lock()
        .unwrap()
        .iter()
        .rev()
        .find_map(|event| match &event.body {
            BrowserEventBody::Snapshot {
                snapshot: BrowserSnapshot::Complete { window },
            } => Some(window.status.clone()),
            BrowserEventBody::Patch { patch } => Some(patch.status.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        status.freshness.lease_acquisition,
        BrowserLeaseAcquisition::FreshPerOperation
    );
    assert_eq!(
        status.freshness.calibration_mode,
        BrowserCalibrationMode::BudgetedWhileActivated
    );
    // Application NotQualified until the owner's native acceptance.
    assert_eq!(
        status.navigation.qualification.application,
        BrowserQualificationState::NotQualified
    );
    assert_eq!(
        status.navigation.comparator,
        BrowserComparator::NoGlobalOrder
    );
    let document = f.browser.document();
    let display = {
        let state = f.browser.state.lock().unwrap();
        let engine = state.engine.as_ref().unwrap();
        with_engine!(engine, core, {
            core.view(&document.0, &view).unwrap().0.rows[0]
                .wire
                .display_id
                .clone()
        })
    };
    let refusal = f
        .browser
        .prepare_open(
            &f.browser.document(),
            &BrowserOpenSelection::CurrentNameBinding {
                view: view.clone(),
                display_id: display,
            },
        )
        .err()
        .unwrap();
    assert_eq!(open_refusal_code(&refusal), "storageBrowserOpenUnavailable");
    f.browser.close();
}

async fn check(f: &Fixture, runtime: &Runtime) -> FtpsMountedRootCheckOutcome {
    let (_, connection) = f.registry.configuration(&f.mount_id).await.unwrap();
    let facts = ftps_binding(&connection).unwrap();
    let source = ApplicationFtpsSource {
        binding: facts.binding.clone(),
        pin: facts.pin,
        acquire: registry_acquire(&f.registry),
        check: None,
    };
    let observations = f.registry.ftps_certificates().await.unwrap();
    run_ftps_root_check(runtime, &facts, source, observations, b"/data")
        .await
        .unwrap()
}

/// The Mounted Root Check lists the Mount path once with MLSD (first batch
/// only), reads no file, and classifies every outcome; each check is one
/// connection attempt on the Binding's shared budget.
#[tokio::test]
async fn the_mounted_root_check_lists_the_path_once_and_classifies_every_outcome() {
    let f = fixture().await;
    let runtime = f.browser.runtime.clone();
    // First contact: refused before USER/PASS, and the certificate awaits.
    let outcome = check(&f, &runtime).await;
    assert!(matches!(
        outcome,
        FtpsMountedRootCheckOutcome::Refused { ref issue } if issue.code == BrowserErrorCode::TrustChanged
    ));
    assert!(!f.server.sent_credentials());
    assert!(f.observation().is_some());
    f.confirm();
    let before = f.server.commands().len();
    assert_eq!(
        check(&f, &runtime).await,
        FtpsMountedRootCheckOutcome::Directory {
            completeness: FtpsRootListingCompleteness::ServerReported,
            entries: 2,
        }
    );
    let commands = f.server.commands()[before..].to_vec();
    assert_eq!(
        commands
            .iter()
            .filter(|line| line.starts_with("MLSD"))
            .collect::<Vec<_>>(),
        ["MLSD /data"],
        "one MLSD of the Mount path itself"
    );
    assert!(
        !commands
            .iter()
            .any(|line| line.starts_with("RETR") || line.starts_with("LIST")),
        "no file is read"
    );
    // 550 is a missing path, a non-directory or a refusal alike.
    f.server
        .update(|script| script.mlsd_refusal = Some(b"550 No such directory\r\n"));
    assert!(matches!(
        check(&f, &runtime).await,
        FtpsMountedRootCheckOutcome::Indeterminate { ref issue } if issue.code == BrowserErrorCode::UnknownCause
    ));
    f.server.update(|script| script.mlsd_refusal = None);
    // The fourth attempt this minute (the first contact counted) still
    // connects; a fifth is refused before any connection.
    let connects = f.connects();
    assert!(matches!(
        check(&f, &runtime).await,
        FtpsMountedRootCheckOutcome::Directory { .. }
    ));
    assert_eq!(f.connects(), connects + 1, "the fourth attempt connected");
    let connects = f.connects();
    assert!(matches!(
        check(&f, &runtime).await,
        FtpsMountedRootCheckOutcome::Refused { ref issue } if issue.code == BrowserErrorCode::Limit
    ));
    assert_eq!(f.connects(), connects);

    // The next minute: a long listing reports only its first batch, and a
    // truncation notice lowers a legal end to KnownTruncated.
    f.clock.0.store(60_001, Ordering::Release);
    let long: Vec<u8> = (0..600)
        .flat_map(|index| format!("type=file;size=1; file-{index:04}.csv\r\n").into_bytes())
        .collect();
    f.server.update(|script| script.listing = long);
    assert_eq!(
        check(&f, &runtime).await,
        FtpsMountedRootCheckOutcome::Directory {
            completeness: FtpsRootListingCompleteness::FirstBatchOnly,
            entries: 500,
        }
    );
    f.server.update(|script| {
        script.listing = b"type=file;size=1; a.txt\r\n".to_vec();
        script.completion =
            b"226-Output truncated to 1 matches\r\n226 1 matches total\r\n".to_vec();
    });
    assert_eq!(
        check(&f, &runtime).await,
        FtpsMountedRootCheckOutcome::Directory {
            completeness: FtpsRootListingCompleteness::KnownTruncated,
            entries: 1,
        }
    );
    f.server
        .update(|script| script.completion = b"226 Transfer complete\r\n".to_vec());
    // Not qualified, with the Driver's precise finding.
    for (change, finding) in [
        (
            Box::new(|script: &mut Script| {
                script.feat_reply = b"211-Features:\r\n EPSV\r\n211 End\r\n".to_vec();
            }) as Box<dyn Fn(&mut Script)>,
            FtpsQualificationFinding::MachineListingUnavailable,
        ),
        (
            Box::new(|script: &mut Script| script.prot_reply = b"536 refused\r\n"),
            FtpsQualificationFinding::DataProtectionRefused,
        ),
    ] {
        let restore = Script::default();
        f.server.update(|script| change(script));
        let outcome = check(&f, &runtime).await;
        assert!(
            matches!(outcome, FtpsMountedRootCheckOutcome::NotQualified { finding: found, .. } if found == finding),
            "{outcome:?}"
        );
        f.server.update(|script| {
            script.feat_reply = restore.feat_reply.clone();
            script.prot_reply = restore.prot_reply;
        });
    }
    f.clock.0.store(120_002, Ordering::Release);
    f.server
        .update(|script| script.auth_reply = b"534 no TLS here\r\n");
    let sign_ins = f.sign_ins();
    assert!(matches!(
        check(&f, &runtime).await,
        FtpsMountedRootCheckOutcome::NotQualified {
            finding: FtpsQualificationFinding::TlsRefused,
            ..
        }
    ));
    assert_eq!(
        f.sign_ins(),
        sign_ins,
        "nothing secret after a refused AUTH TLS"
    );
    // Its own resources are released once it has settled.
    tokio::time::timeout(Duration::from_secs(10), async {
        while runtime.scheduler.usage().tasks > 0 {
            runtime.scheduler.collect_retired();
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
    })
    .await
    .unwrap();
}
