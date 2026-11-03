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

#[tokio::test]
async fn revoked_acquisition_preserves_the_revoked_code() {
    let binding = crate::captured_copy::tests_support::test_binding(
        crate::captured_copy::CaptureProtocol::Ftps,
    );
    let source = ApplicationFtpsSource {
        binding: binding.clone(),
        pin: Some([0; 32]),
        check: None,
        acquire: Arc::new(|_| {
            Box::pin(async {
                Err(FtpsAcquisitionError::CredentialUnavailable(
                    ConnectionAvailability::Revoked,
                ))
            })
        }),
        admit: Arc::new(|_| Box::pin(async { Ok(()) })),
        refusal: Arc::default(),
    };
    assert_eq!(
        source.acquire(&binding).await.unwrap_err().code,
        BrowserErrorCode::Revoked
    );
}

#[derive(Default)]
struct Clock(AtomicU64);
impl BrowserClock for Clock {
    fn now(&self) -> Tick {
        Tick(self.0.load(Ordering::Acquire))
    }
}

/// The Tauri adapter's shape: reserve under the registry lock, resolve the
/// vault outside it. `secret_reads` counts every vault read for a password.
#[derive(Clone)]
struct Registry {
    authority: Arc<Mutex<ConnectionAuthority>>,
    secret_reads: Arc<std::sync::atomic::AtomicUsize>,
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
        self.secret_reads.fetch_add(1, Ordering::SeqCst);
        resolution.resolve().await
    }
    async fn admit_ftps_first_contact(
        &self,
        request: FtpsBindingRequest,
    ) -> Result<(), FtpsAcquisitionError> {
        self.authority
            .lock()
            .unwrap()
            .admit_ftps_first_contact(&request)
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
                file_open: crate::workspace_root::RemoteRootFileOpen::captured_copy(),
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
            secret_reads: Arc::default(),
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

#[tokio::test]
async fn passive_layout_does_not_authorize_ftps_directory_open_or_new_sign_in() {
    use prisena_format_plugin_contract::{
        RecognitionMarkerKindV1, RecognitionMarkerV1, SourceMode,
    };
    use prisena_format_plugin_host::DirectoryLayoutRule;
    let f = fixture().await;
    f.server.update(|script| {
        script.listing = b"type=dir; sub\r\n".to_vec();
    });
    let (view, _) = f.trusted().await;
    f.settle().await;
    let document = f.browser.document();
    let markers = [RecognitionMarkerV1 {
        path: "sub".into(),
        kind: RecognitionMarkerKindV1::Directory,
    }];
    let display_id = {
        let mut state = f.browser.state.lock().unwrap();
        with_engine!(state.engine.as_mut().unwrap(), core, {
            core.test_set_layout_rules(
                [9; 32],
                &[DirectoryLayoutRule {
                    format_id: "delta",
                    source_modes: &[SourceMode::LocalFd],
                    markers: &markers,
                }],
            );
            let projection = core.view(&document.0, &view).unwrap().0;
            assert!(projection.layout.hint().is_some());
            projection
                .rows
                .iter()
                .find(|row| row.native.kind == BrowserEntryKind::Directory)
                .unwrap()
                .wire
                .display_id
                .clone()
        })
    };
    let commands = f.server.commands();
    let result = f.browser.prepare_open(
        &document,
        &BrowserOpenSelection::CurrentNameBinding { view, display_id },
    );
    assert!(
        matches!(result, Err(BrowserCommandRefusal::Unavailable { issue }) if issue.code == BrowserErrorCode::UnsupportedPath)
    );
    assert_eq!(f.server.commands(), commands);
    f.browser.close();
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
async fn ftps_open_requires_copy_and_the_status_discloses_per_operation_acquisition() {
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
    let source = f
        .browser
        .prepare_open(
            &f.browser.document(),
            &BrowserOpenSelection::CurrentNameBinding {
                view: view.clone(),
                display_id: display,
            },
        )
        .unwrap();
    assert!(source.is_captured_copy());
    assert!(source.validate_copy_consent(None).is_err());
    f.browser.close();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ftps_open_copy_delivers_a_retr_body_to_a_worker_using_the_browser_permit_pool() {
    use super::super::captured_open::tests as copy;
    use crate::host::{FormatJobTarget, SessionReferenceKind};
    let f = fixture().await;
    let (view, _) = f.trusted().await;
    f.clock.0.store(60_001, Ordering::Release);
    f.server.update(|script| {
        script.mlst_reply =
            b"250-File\r\n type=file;size=3;modify=20261029101112; /data/a.txt\r\n250 End\r\n"
                .to_vec();
    });
    let document = f.browser.document();
    let selection = {
        let state = f.browser.state.lock().unwrap();
        let display_id = with_engine!(
            state.engine.as_ref().unwrap(),
            core,
            core.view(&document.0, &view)
                .unwrap()
                .0
                .rows
                .iter()
                .find(|row| row.wire.name.display == "a.txt")
                .unwrap()
                .wire
                .display_id
                .clone()
        );
        BrowserOpenSelection::CurrentNameBinding { view, display_id }
    };
    let source = f.browser.prepare_open(&document, &selection).unwrap();
    let (_parent, service) = copy::service(&f.browser);
    crate::host::tests::bind_copy_test_runtime(&f.workbench, f.browser.clone(), service.clone());
    let (worker, runtime) = copy::worker(f._process.clone()).await;
    crate::host::tests::accept_browser_copy_for_test(
        &f.workbench,
        source,
        "ftps-copy",
        &f.registry,
        copy::probe(f.registry.authority.clone()),
    )
    .await
    .unwrap();
    let target = FormatJobTarget::Opening {
        open_request_id: "ftps-copy".into(),
    };
    let (sink, progress, no_worker_slot) = copy::sink(f.workbench.clone());
    let job = f
        .workbench
        .reserve_open_copy("lifecycle.open", &target, sink)
        .unwrap();
    assert_eq!(
        crate::host::tests::copy_test_ownership(&f.workbench, &job),
        (0, 0)
    );
    let commands = f.server.commands().len();
    let (attachment, _) = copy::run(f.workbench.clone(), job).await.unwrap();
    assert!(no_worker_slot.load(Ordering::SeqCst));
    assert!(!progress.lock().unwrap().is_empty());
    assert_eq!(
        f.server.commands()[commands..]
            .iter()
            .filter(|command| command.starts_with("RETR "))
            .count(),
        1
    );
    assert!(
        !f.server.commands()[commands..]
            .iter()
            .any(|command| command.starts_with("REST "))
    );
    assert!(matches!(
        attachment.source_access,
        crate::HostSessionSourceAccess::CapturedCopy {
            protocol: crate::HostCopyProtocol::Ftps,
            size_bytes: 3,
            length_basis: crate::HostCopyLengthBasis::StreamEnd,
            ..
        }
    ));
    assert_eq!(service.kernel.quota().usage().live_bytes, 3);
    f.workbench
        .release_session_reference(&attachment.session_handle, SessionReferenceKind::File)
        .unwrap();
    copy::wait_quota(&service, 0).await;
    copy::shutdown(f.workbench.clone(), worker, runtime).await;
    assert!(f.server.wait_idle().await);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ftps_copy_stops_real_retrieve_and_refuses_late_or_pending_trust_delivery() {
    use super::super::captured_open::tests as copy;
    use crate::host::{FormatJobTarget, PrivateFormatPayload, tests as host};
    for action in [
        "cancel-retrieve",
        "revoke-retrieve",
        "late-cancel",
        "pending-certificate",
        "published-pending-certificate",
    ] {
        let f = fixture().await;
        let (view, _) = f.trusted().await;
        f.clock.0.store(60_001, Ordering::Release);
        f.server.update(|script| {
            script.mlst_reply =
                b"250-File\r\n type=file;size=3;modify=20261029101112; /data/a.txt\r\n250 End\r\n"
                    .to_vec();
            if action.ends_with("retrieve") {
                script.command_delay = Some(("RETR", Duration::from_millis(200)));
            }
        });
        let document = f.browser.document();
        let selection = {
            let state = f.browser.state.lock().unwrap();
            let display_id = with_engine!(
                state.engine.as_ref().unwrap(),
                core,
                core.view(&document.0, &view)
                    .unwrap()
                    .0
                    .rows
                    .iter()
                    .find(|row| row.wire.name.display == "a.txt")
                    .unwrap()
                    .wire
                    .display_id
                    .clone()
            );
            BrowserOpenSelection::CurrentNameBinding { view, display_id }
        };
        let source = f.browser.prepare_open(&document, &selection).unwrap();
        let (_parent, service) = copy::service(&f.browser);
        host::bind_copy_test_runtime(&f.workbench, f.browser.clone(), service.clone());
        let (worker, runtime) = copy::worker(f._process.clone()).await;
        host::accept_browser_copy_for_test(
            &f.workbench,
            source,
            "ftps-repair",
            &f.registry,
            copy::probe(f.registry.authority.clone()),
        )
        .await
        .unwrap();
        if action == "published-pending-certificate" {
            let job = f
                .workbench
                .reserve_open_copy(
                    "lifecycle.open",
                    &FormatJobTarget::Opening {
                        open_request_id: "ftps-repair".into(),
                    },
                    Arc::new(|_| true),
                )
                .unwrap();
            let (attachment, _) = copy::run(f.workbench.clone(), job).await.unwrap();
            f.server.rotate_certificate();
            let (_, events) = f.gesture().await;
            f.pump_until(&events, paused_with(BrowserErrorCode::TrustChanged))
                .await;
            let wb = f.workbench.clone();
            let session = attachment.session_handle.clone();
            tokio::task::spawn_blocking(move || host::assert_copy_session_reads(&wb, &session))
                .await
                .unwrap();
            let wb = f.workbench.clone();
            let session = attachment.session_handle;
            let error = tokio::task::spawn_blocking(move || {
                wb.reopen_session_source(&session, "copy-again-refused", None)
            })
            .await
            .unwrap()
            .unwrap_err();
            assert_eq!(error.operation_failure.unwrap().code, "trustChanged");
        } else {
            let gate = if action.starts_with("late") || action == "pending-certificate" {
                Some(host::gate_copy_for_test(&f.workbench, "ftps-repair", true))
            } else {
                None
            };
            let (progress_tx, progress_rx) = tokio::sync::oneshot::channel();
            let progress = Arc::new(Mutex::new(Some(progress_tx)));
            let job = f
                .workbench
                .reserve_open_copy(
                    "lifecycle.open",
                    &FormatJobTarget::Opening {
                        open_request_id: "ftps-repair".into(),
                    },
                    Arc::new(move |_| {
                        if let Some(tx) = progress.lock().unwrap().take() {
                            let _ = tx.send(());
                        }
                        true
                    }),
                )
                .unwrap();
            let wb = f.workbench.clone();
            let running_job = job.clone();
            let running = tokio::spawn(async move {
                wb.run_open_copy(
                    running_job,
                    "lifecycle.open".into(),
                    PrivateFormatPayload::new(b"open".to_vec()).unwrap(),
                    host::frozen_policy(),
                )
                .await
            });
            progress_rx.await.unwrap();
            let release = if let Some((entered, release)) = gate {
                entered.await.unwrap();
                Some(release)
            } else {
                None
            };
            assert_eq!(
                service.kernel.quota().usage().live_bytes,
                if action.ends_with("retrieve") {
                    crate::workspace_browser::policy::captured_copy::MAX_COPY_BYTES
                } else {
                    3
                }
            );
            match action {
                "revoke-retrieve" => {
                    let revision = f.registry.authority.lock().unwrap().snapshot().connections[0]
                        .connection_revision
                        .clone();
                    f.workbench.revoke_connection_revision(&revision).unwrap();
                }
                "pending-certificate" => {
                    f.server.rotate_certificate();
                    let (_, events) = f.gesture().await;
                    f.pump_until(&events, paused_with(BrowserErrorCode::TrustChanged))
                        .await;
                }
                _ => {
                    f.workbench.cancel_job(job.job_id()).unwrap();
                }
            }
            if let Some(release) = release {
                release.send(()).unwrap();
            }
            let error = running.await.unwrap().unwrap_err();
            assert_eq!(
                error.operation_failure.unwrap().code,
                match action {
                    "revoke-retrieve" => "revoked",
                    "pending-certificate" => "trustChanged",
                    _ => "canceled",
                },
                "{action}"
            );
            assert_eq!(f.workbench.ownership_snapshot().sessions, 0);
            drop(job);
            copy::wait_quota(&service, 0).await;
        }
        copy::shutdown(f.workbench.clone(), worker, runtime).await;
    }
}

async fn check(f: &Fixture, runtime: &Runtime) -> FtpsMountedRootCheckOutcome {
    let (_, connection) = f.registry.configuration(&f.mount_id).await.unwrap();
    let facts = ftps_binding(&connection).unwrap();
    let source = ftps_source(&f.registry, &facts, None);
    let observations = f.registry.ftps_certificates().await.unwrap();
    run_ftps_root_check(runtime, &facts, source, observations, b"/data")
        .await
        .unwrap()
}

/// The Mounted Root Check types the Mount path once with MLST, lists it
/// once with MLSD (first batch only), reads no file, and classifies every
/// outcome; each check is one connection attempt on the Binding's shared
/// budget.
#[tokio::test]
async fn the_mounted_root_check_lists_the_path_once_and_classifies_every_outcome() {
    let f = fixture().await;
    let runtime = f.browser.runtime.clone();
    // First contact: refused before USER/PASS, and the certificate awaits.
    let outcome = check(&f, &runtime).await;
    assert!(
        matches!(
            outcome,
            FtpsMountedRootCheckOutcome::Refused {
                cause: FtpsCheckRefusalCause::CertificateObserved,
                ref issue,
            } if issue.code == BrowserErrorCode::TrustChanged
        ),
        "{outcome:?}"
    );
    assert!(!f.server.sent_credentials());
    assert!(f.observation().is_some());
    f.confirm();
    let before = f.server.commands().len();
    assert_eq!(
        check(&f, &runtime).await,
        FtpsMountedRootCheckOutcome::Directory {
            completeness: FtpsRootListingCompleteness::ServerReported,
            entries: 2,
            omitted_names: 0,
            server_truncated: false,
        }
    );
    let commands = f.server.commands()[before..].to_vec();
    assert_eq!(
        commands
            .iter()
            .filter(|line| line.starts_with("MLST") || line.starts_with("MLSD"))
            .collect::<Vec<_>>(),
        ["MLST /data", "MLSD /data"],
        "one MLST, then one MLSD of the Mount path itself"
    );
    assert!(
        !commands
            .iter()
            .any(|line| line.starts_with("RETR") || line.starts_with("LIST")),
        "no file is read"
    );
    // 550 to MLSD (a directory MLST typed but cannot list) proves nothing.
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
    let refused = check(&f, &runtime).await;
    assert!(
        matches!(
            refused,
            FtpsMountedRootCheckOutcome::Refused {
                cause: FtpsCheckRefusalCause::AttemptBudget,
                ref issue,
            } if issue.code == BrowserErrorCode::Limit
        ),
        "{refused:?}"
    );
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
            // The first batch and the look-ahead name that proves more follow.
            entries: 501,
            omitted_names: 0,
            server_truncated: false,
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
            omitted_names: 0,
            server_truncated: true,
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

// ------------------------------------------------------------------------
// WP11b review fixes (both independent reviews). Each test names the
// review_ reproduction it replaces; see the WP11b fix report.
// ------------------------------------------------------------------------

/// P1-1 (was `review_a_data_connection_certificate_becomes_a_confirmable_control_endpoint_change`):
/// with the control certificate trusted, a data connection that presents
/// another certificate is a NotQualified endpoint, never a confirmable
/// change of the control endpoint: USER/PASS went over the verified control
/// connection, nothing on the data connection was used, and no observation
/// or later rebinding follows.
#[tokio::test]
async fn a_data_connection_certificate_is_never_a_control_endpoint_change() {
    let f = fixture_with(Script {
        require_session_reuse: false,
        ..Script::default()
    })
    .await;
    let runtime = f.browser.runtime.clone();
    let _ = check(&f, &runtime).await;
    f.confirm();
    let control = certificate_fingerprint(sha256(f.server.leaf().as_ref()));
    let data = certificate_fingerprint(sha256(f.server.rotate_data_certificate().as_ref()));
    assert_ne!(control, data);
    let sign_ins = f.sign_ins();
    let outcome = check(&f, &runtime).await;
    assert!(
        matches!(
            outcome,
            FtpsMountedRootCheckOutcome::NotQualified {
                finding: FtpsQualificationFinding::DataCertificateMismatch,
                ref issue,
            } if issue.qualification_reason == Some(BrowserQualificationReason::TlsListingNotQualified)
        ),
        "{outcome:?}"
    );
    assert!(
        f.sign_ins() > sign_ins,
        "USER/PASS went over the verified control connection first"
    );
    assert!(
        f.observation().is_none(),
        "a data-connection certificate never becomes an observation"
    );
    assert_eq!(
        f.connection().certificate_trust.unwrap().fingerprint(),
        control,
        "the trusted control certificate is unchanged"
    );
}

/// P2-1 (was `review_a_peer_without_the_pinned_key_updates_last_match_and_leaves_nothing_to_review`):
/// a peer presenting the trusted certificate's public DER without its key
/// fails the handshake signature before any decision: Last match does not
/// move, nothing is recorded for review, nothing secret is sent, and Check
/// Path says the server did not prove it holds the key.
#[tokio::test]
async fn a_peer_without_the_pinned_key_leaves_last_match_and_nothing_to_review() {
    use crate::workspace_browser::driver::ftp::tests_support::{keyless_acceptor, pki};
    let f = fixture().await;
    let _ = f.trusted().await;
    f.settle().await;
    let before = f.connection().certificate_matched_at_unix_ms;
    assert!(before.is_some());
    tokio::time::sleep(Duration::from_millis(5)).await;
    let pinned = f.server.leaf();
    let impostor = pki();
    f.server.serve_identity(
        keyless_acceptor(vec![pinned.clone()], &impostor.key),
        pinned,
    );
    let sign_ins = f.sign_ins();
    let (_, events) = f.gesture().await;
    f.pump_until(&events, paused_with(BrowserErrorCode::TrustChanged))
        .await;
    f.settle().await;
    assert_eq!(
        f.sign_ins(),
        sign_ins,
        "nothing secret reached the impostor"
    );
    assert_eq!(
        f.connection().certificate_matched_at_unix_ms,
        before,
        "an unproven handshake never moves Last match"
    );
    assert!(f.observation().is_none(), "nothing awaits review");
    f.browser.close();
    let runtime = f.browser.runtime.clone();
    f.clock.0.store(60_001, Ordering::Release);
    let outcome = check(&f, &runtime).await;
    assert!(
        matches!(
            outcome,
            FtpsMountedRootCheckOutcome::Refused {
                cause: FtpsCheckRefusalCause::CertificateKeyNotProven,
                ..
            }
        ),
        "{outcome:?}"
    );
    assert!(f.observation().is_none());
}

/// P2-1: a certificate webpki cannot verify a handshake with (here an X.509
/// v1 leaf) is never offered for confirmation, so it can never be trusted
/// and then fail every later handshake.
#[tokio::test]
async fn a_certificate_that_cannot_verify_a_handshake_is_never_offered() {
    use crate::workspace_browser::driver::ftp::tests_support::{keyless_acceptor, v1_leaf};
    let f = fixture().await;
    let legacy = v1_leaf();
    f.server.serve_identity(
        keyless_acceptor(vec![legacy.leaf.clone()], &legacy.key),
        legacy.leaf.clone(),
    );
    let runtime = f.browser.runtime.clone();
    let outcome = check(&f, &runtime).await;
    assert!(
        matches!(
            outcome,
            FtpsMountedRootCheckOutcome::Refused {
                cause: FtpsCheckRefusalCause::CertificateUnusable,
                ref issue,
            } if issue.code == BrowserErrorCode::TrustChanged
        ),
        "{outcome:?}"
    );
    assert!(f.observation().is_none(), "nothing is offered to confirm");
    assert!(!f.server.sent_credentials());
}

/// F1 (was `review_root_check_with_an_unrepresentable_name_is_not_server_reported`):
/// the check uses the Browser's completion rule, omissions included: a name
/// Prisena cannot represent makes a legal end KnownTruncated, and the reply
/// says it was Prisena's omission, not the server's notice.
#[tokio::test]
async fn a_root_check_with_an_unrepresentable_name_is_known_truncated() {
    let f = fixture().await;
    let runtime = f.browser.runtime.clone();
    assert!(matches!(
        check(&f, &runtime).await,
        FtpsMountedRootCheckOutcome::Refused { ref issue, .. } if issue.code == BrowserErrorCode::TrustChanged
    ));
    f.confirm();
    f.server.update(|script| {
        script.listing = b"type=file;size=1; a.txt\r\ntype=file;size=1; b/c.txt\r\n".to_vec();
    });
    assert_eq!(
        check(&f, &runtime).await,
        FtpsMountedRootCheckOutcome::Directory {
            completeness: FtpsRootListingCompleteness::KnownTruncated,
            entries: 1,
            omitted_names: 1,
            server_truncated: false,
        }
    );
}

/// F2 (was `review_a_client_skipped_ftps_line_is_not_reported_as_server_truncation`):
/// a clean 226 listing whose only problem is a line the client skipped ends
/// the Pass as `Partial { UnrepresentableEntries }`, not as a server
/// truncation (the shared core fix; ServerTruncation stays for the server's
/// own notice).
#[tokio::test]
async fn a_client_skipped_ftps_line_is_not_reported_as_server_truncation() {
    let f = fixture().await;
    let (_, events) = f.trusted().await;
    f.pump_until(
        &events,
        completed_with(BrowserCompletenessBasis::ServerReported),
    )
    .await;
    f.settle().await;
    f.server.update(|script| {
        // A clean end (226, no truncation notice); one line has no separator.
        script.listing = b"type=file;size=1; a.txt\r\nno-separator-line\r\n".to_vec();
    });
    let (_, events) = f.gesture().await;
    f.pump_until(&events, |events| {
        events.iter().any(|event| {
            status(event).is_some_and(|status| {
                status.coverage.client_skipped_entries > 0
                    && matches!(status.coverage.traversal, BrowserTraversal::Partial { .. })
            })
        })
    })
    .await;
    let traversal = events
        .lock()
        .unwrap()
        .iter()
        .rev()
        .find_map(|event| {
            status(event)
                .filter(|status| status.coverage.client_skipped_entries > 0)
                .map(|status| status.coverage.traversal.clone())
        })
        .unwrap();
    f.browser.close();
    assert_eq!(
        traversal,
        BrowserTraversal::Partial {
            reason: BrowserLimitReason::UnrepresentableEntries,
            restart_required: true,
        }
    );
}

/// F3 (measurement kept as a regression, was
/// `review_a_lost_mount_pauses_an_ftps_root_as_unknown_cause_without_any_reply`):
/// native pauses an FTPS Root with UnknownCause when the registry lost its
/// Mount, with no FTP reply involved, so the Explorer's wording for
/// `unknownCause` must not assert a 550 (Bun covers the words).
#[tokio::test]
async fn a_lost_mount_pauses_an_ftps_root_as_unknown_cause_without_any_reply() {
    let f = fixture().await;
    let (_, events) = f.trusted().await;
    f.pump_until(&events, listed).await;
    f.settle().await;
    assert!(
        !f.server
            .commands()
            .iter()
            .any(|line| line.starts_with("550")),
        "the server never answered 550"
    );
    f.browser.registry_unavailable(&f.root_id);
    f.pump_until(&events, |events| {
        events.iter().any(|event| {
            status(event).is_some_and(|status| {
                matches!(&status.root, BrowserRootState::Paused { issue } if issue.code == BrowserErrorCode::UnknownCause)
            }) || paused(event) == Some(BrowserErrorCode::UnknownCause)
        })
    })
    .await;
    f.browser.close();
}

/// P2-6 with F8/F9 (measurement rewritten to lock the fix, was
/// `review_a_missing_password_stops_check_path_before_first_contact`):
/// first contact reads no password, so a missing password (a portable
/// import, a reset vault) or a locked vault no longer hides the server's
/// certificate; once it is confirmed, the missing password is named as
/// such, before any connection.
#[tokio::test]
async fn first_contact_reads_no_password_and_then_names_a_missing_one() {
    let f = fixture().await;
    f.vault.items.lock().unwrap().clear();
    f.vault.locked.store(true, Ordering::SeqCst);
    let runtime = f.browser.runtime.clone();
    let outcome = check(&f, &runtime).await;
    assert!(
        matches!(
            outcome,
            FtpsMountedRootCheckOutcome::Refused {
                cause: FtpsCheckRefusalCause::CertificateObserved,
                ..
            }
        ),
        "{outcome:?}"
    );
    assert_eq!(f.registry.secret_reads.load(Ordering::SeqCst), 0);
    assert_eq!(f.connects(), 1);
    assert!(f.observation().is_some(), "the certificate awaits review");
    f.confirm();
    // Pinned now: the locked vault is named, before any connection.
    let outcome = check(&f, &runtime).await;
    assert!(
        matches!(
            outcome,
            FtpsMountedRootCheckOutcome::Refused {
                cause: FtpsCheckRefusalCause::VaultLocked,
                ..
            }
        ),
        "{outcome:?}"
    );
    // Unlocked but still without a password: Edit Access is the remedy.
    f.vault.locked.store(false, Ordering::SeqCst);
    let outcome = check(&f, &runtime).await;
    assert!(
        matches!(
            outcome,
            FtpsMountedRootCheckOutcome::Refused {
                cause: FtpsCheckRefusalCause::PasswordUnavailable,
                ref issue,
            } if issue.code == BrowserErrorCode::CredentialUnavailable
        ),
        "{outcome:?}"
    );
    assert_eq!(f.connects(), 1, "neither refusal connected");
    assert_eq!(f.registry.secret_reads.load(Ordering::SeqCst), 2);
}

/// P2-6 in the Explorer: a Root without a trusted certificate reaches the
/// server's certificate with the vault locked, reading no password.
#[tokio::test]
async fn a_locked_vault_does_not_hide_a_first_contact_certificate() {
    let f = fixture().await;
    f.vault.locked.store(true, Ordering::SeqCst);
    let (_, events) = f.gesture().await;
    f.pump_until(&events, paused_with(BrowserErrorCode::TrustChanged))
        .await;
    assert!(f.observation().is_some());
    assert_eq!(f.registry.secret_reads.load(Ordering::SeqCst), 0);
    assert!(!f.server.sent_credentials());
    f.browser.close();
}

/// F5(c): a pending observation stops the check before any connection,
/// worded as "awaiting review", not as a stop at the certificate.
#[tokio::test]
async fn a_pending_certificate_review_stops_the_check_before_any_connection() {
    let f = fixture().await;
    let runtime = f.browser.runtime.clone();
    let _ = check(&f, &runtime).await;
    let connects = f.connects();
    let outcome = check(&f, &runtime).await;
    assert!(
        matches!(
            outcome,
            FtpsMountedRootCheckOutcome::Refused {
                cause: FtpsCheckRefusalCause::CertificateAwaitingReview,
                ref issue,
            } if issue.code == BrowserErrorCode::TrustChanged
        ),
        "{outcome:?}"
    );
    assert_eq!(f.connects(), connects, "no connection while a review waits");
}

/// F1b (was `review_root_check_unauthenticated_end_after_a_full_batch_is_not_first_batch_only`):
/// a data connection that ends without TLS `close_notify` (the truncation
/// ADR-0236 refuses to call complete) is an interrupted listing, never a
/// successful first batch, whether it comes after a full batch or within
/// the first one; FirstBatchOnly stays for the check's own limit.
#[tokio::test]
async fn an_unauthenticated_end_is_an_interrupted_listing_never_a_first_batch() {
    use crate::workspace_browser::driver::ftp::tests_support::DataEndMode;
    let f = fixture().await;
    let runtime = f.browser.runtime.clone();
    let _ = check(&f, &runtime).await;
    f.confirm();
    let exactly_one_batch: Vec<u8> = (0..500)
        .flat_map(|index| format!("type=file;size=1; file-{index:04}.csv\r\n").into_bytes())
        .collect();
    f.server.update(|script| {
        script.listing = exactly_one_batch;
        script.data_end = DataEndMode::FinWithoutCloseNotify;
    });
    let outcome = check(&f, &runtime).await;
    assert!(
        matches!(
            outcome,
            FtpsMountedRootCheckOutcome::Interrupted { entries: 500, .. }
        ),
        "{outcome:?}"
    );
    f.server.update(|script| {
        script.listing = b"type=file;size=1; a.txt\r\n".to_vec();
    });
    let outcome = check(&f, &runtime).await;
    assert!(
        matches!(
            outcome,
            FtpsMountedRootCheckOutcome::Interrupted { entries: 0, .. }
        ),
        "within the first batch too, never 'stopped before the path': {outcome:?}"
    );
}

/// MLST (the coordinator's ruling on deviation 4): the check types the Mount
/// path first and keeps the entry kind; a non-directory is never listed, a
/// 550 stays indeterminate, and a server that cannot answer MLST is listed
/// as before.
#[tokio::test]
async fn mlst_types_the_mount_path_before_it_is_listed() {
    let f = fixture().await;
    let runtime = f.browser.runtime.clone();
    let _ = check(&f, &runtime).await;
    f.confirm();
    let mlsd = |f: &Fixture| {
        f.server
            .commands()
            .iter()
            .filter(|line| line.starts_with("MLSD"))
            .count()
    };
    let cases: [(&[u8], Option<BrowserEntryKind>); 3] = [
        (
            b"250-Listing /data\r\n type=file;size=12;modify=20261029101112; /data\r\n250 End\r\n",
            Some(BrowserEntryKind::File),
        ),
        (
            b"250-Listing /data\r\n type=OS.unix=slink:/elsewhere;unique=1; /data\r\n250 End\r\n",
            Some(BrowserEntryKind::Symlink),
        ),
        (
            b"250-Listing /data\r\n type=OS.unix=chr-5/1; /data\r\n250 End\r\n",
            Some(BrowserEntryKind::Unsupported),
        ),
    ];
    for (reply, kind) in cases {
        let listed_before = mlsd(&f);
        f.server.update(|script| script.mlst_reply = reply.to_vec());
        let outcome = check(&f, &runtime).await;
        assert_eq!(
            outcome,
            FtpsMountedRootCheckOutcome::NotDirectory {
                entry_kind: kind.unwrap()
            }
        );
        assert_eq!(mlsd(&f), listed_before, "a non-directory is never listed");
    }
    f.clock.0.store(60_001, Ordering::Release);
    // 550: missing and refused alike; nothing is listed.
    let listed_before = mlsd(&f);
    f.server
        .update(|script| script.mlst_reply = b"550 No such file or directory\r\n".to_vec());
    assert!(matches!(
        check(&f, &runtime).await,
        FtpsMountedRootCheckOutcome::Indeterminate { ref issue } if issue.code == BrowserErrorCode::UnknownCause
    ));
    assert_eq!(mlsd(&f), listed_before);
    // `cdir` naming the path itself is a directory.
    f.server.update(|script| {
        script.mlst_reply = b"250-Listing /data\r\n type=cdir; /data\r\n250 End\r\n".to_vec();
    });
    assert!(matches!(
        check(&f, &runtime).await,
        FtpsMountedRootCheckOutcome::Directory {
            completeness: FtpsRootListingCompleteness::ServerReported,
            ..
        }
    ));
    // MLST refused although advertised: the listing decides, as before.
    f.server
        .update(|script| script.mlst_reply = b"502 Command not implemented\r\n".to_vec());
    assert!(matches!(
        check(&f, &runtime).await,
        FtpsMountedRootCheckOutcome::Directory { entries: 2, .. }
    ));
    // An unreadable fact line is no answer either.
    f.server.update(|script| {
        script.mlst_reply = b"250-Listing\r\nno fact line\r\n250 End\r\n".to_vec()
    });
    assert!(matches!(
        check(&f, &runtime).await,
        FtpsMountedRootCheckOutcome::Directory { entries: 2, .. }
    ));
}
