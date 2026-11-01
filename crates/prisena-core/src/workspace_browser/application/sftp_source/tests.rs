//! Application-layer SFTP browsing (WP10b) over the WP10a scripted server
//! with the real core, authority, scheduler, vault-backed registry and
//! host-key observation store. No network: design-correctness evidence,
//! never native acceptance or a protocol-library proof.

use super::super::tests::{observe, outcome};
use super::*;
use crate::connection_registry::sftp_access::SftpAcquisitionError;
use crate::connection_registry::{ConnectionAuthority, ConnectionChangeIntent};
use crate::sftp_settings::{SftpAuthenticationMethodV1, SftpMountedRootSettingsV1};
use crate::sftp_settings_migration_tests::{FakeVault, authority as vault_authority, create_sftp};
use crate::workspace_browser::driver::sftp::tests_support::{
    FXP_LSTAT, S_IFDIR, S_IFREG, ScriptedServer, ScriptedTransport,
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
        panic!("SFTP never reacquires an S3 Session")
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
        panic!("SFTP never acquires an S3 AccessLease")
    }
    async fn acquire_sftp(
        &self,
        request: SftpBindingRequest,
    ) -> Result<SftpAcquiredMaterial, SftpAcquisitionError> {
        let resolution = self
            .authority
            .lock()
            .unwrap()
            .begin_sftp_acquisition(&request)?;
        resolution.resolve().await
    }
    async fn sftp_host_keys(&self) -> Option<Arc<SftpHostKeyObservations>> {
        Some(self.authority.lock().unwrap().sftp_host_keys())
    }
}

struct Fixture {
    _settings: tempfile::TempDir,
    vault: FakeVault,
    registry: Registry,
    server: Arc<ScriptedServer>,
    _process: Arc<crate::ProcessWorkbenchRuntime>,
    workbench: Arc<crate::Workbench>,
    browser: Arc<ApplicationBrowser>,
    clock: Arc<Clock>,
    root_id: String,
    mount_id: String,
    connection_id: String,
    sequence: Mutex<u64>,
}

#[tokio::test]
async fn review_registry_transitions_wake_an_idle_application() {
    for rebind in [false, true] {
        let f = fixture().await;
        f.prepare(true).await.unwrap();
        while tokio::time::timeout(Duration::from_millis(1), f.browser.wake.notified())
            .await
            .is_ok()
        {}
        let notification = f.browser.wake.notified();
        tokio::pin!(notification);
        notification.as_mut().enable();
        if rebind {
            f.browser.configuration_changed();
            assert!(f.browser.state.lock().unwrap().rebinding);
        } else {
            let revision = f
                .browser
                .state
                .lock()
                .unwrap()
                .binding
                .as_ref()
                .unwrap()
                .revision
                .clone();
            f.browser.revoke_revision(&revision);
        }
        tokio::time::timeout(Duration::from_millis(50), notification)
            .await
            .expect("registry state changes must wake an idle pump after the transition");
        f.browser.close();
    }
}

async fn fixture() -> Fixture {
    let vault = FakeVault::default();
    let (settings, mut authority) = vault_authority(&vault);
    let connection_id = create_sftp(&mut authority, SftpAuthenticationMethodV1::Password).await;
    authority
        .apply(ConnectionChangeIntent::CreateSftpMountedRoot {
            expected_document_revision: authority.snapshot().document_revision,
            connection_id: connection_id.clone(),
            display_name: "Data".into(),
            root: SftpMountedRootSettingsV1::new("/data").unwrap(),
        })
        .unwrap();
    let snapshot = authority.snapshot();
    let mount = snapshot.mounted_roots[0].clone();
    let connection = snapshot.connections[0].clone();
    let server = ScriptedServer::new(1);
    server.set_directory(
        b"/data",
        &[(b"a.parquet", S_IFREG | 0o644), (b"sub", S_IFDIR | 0o755)],
    );
    server.set_directory(b"/data/sub", &[(b"b.csv", S_IFREG | 0o644)]);
    let process = Arc::new(crate::ProcessWorkbenchRuntime::default());
    let workbench = Arc::new(process.create_workbench("sftp-window").unwrap());
    let root = workbench
        .workspace()
        .bind_prepared(SelectedWorkspaceRegistry::prepare_browser_remote(
            RemoteRootFacts {
                mount_id: mount.mount_id.clone(),
                connection_id: connection.connection_id.clone(),
                connection_name: connection.display_name.clone(),
                connection_revision: connection.connection_revision.clone(),
                transport: RemoteRootTransport::SshPinnedHostKey,
                file_open: crate::workspace_root::RemoteRootFileOpen::None,
            },
            "Data".into(),
            "sftp://browse@sftp.example.com:22/data".into(),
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

fn paused(event: &BrowserEvent) -> Option<BrowserErrorCode> {
    let status = match &event.body {
        BrowserEventBody::Status { status } => &status.state,
        BrowserEventBody::Snapshot {
            snapshot: BrowserSnapshot::Complete { window },
        } => &window.status,
        BrowserEventBody::Patch { patch } => &patch.status,
        _ => return None,
    };
    match &status.freshness.state {
        BrowserFreshnessState::Paused { issue } => Some(issue.code),
        _ => None,
    }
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
        let configuration = self.registry.configuration(&self.mount_id).await?;
        self.browser.select_root(&document, &self.root_id)?;
        self.browser
            .prepare_sftp_source_with(
                self.workbench.clone(),
                document,
                self.root_id.clone(),
                gesture,
                &self.registry,
                &permit,
                configuration,
                ScriptedTransport(self.server.clone()),
                Engine::SftpScripted,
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
        tokio::time::timeout(Duration::from_secs(10), async {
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
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        })
        .await
        .unwrap_or_else(|_| {
            let seen: Vec<_> = events
                .lock()
                .unwrap()
                .iter()
                .map(|event| match &event.body {
                    BrowserEventBody::Snapshot {
                        snapshot: BrowserSnapshot::Complete { window },
                    } => {
                        format!(
                            "complete({}) {:?} {:?}",
                            window.entries.len(),
                            paused(event),
                            window.status.coverage.traversal
                        )
                    }
                    BrowserEventBody::Patch { patch } => format!(
                        "patch(+{} -{}) {:?}",
                        patch.upserts.len(),
                        patch.removals.len(),
                        paused(event)
                    ),
                    BrowserEventBody::Status { status } => {
                        format!("status {:?} {:?}", paused(event), status.state.root)
                    }
                    other => format!("{other:?}"),
                })
                .collect();
            panic!("the browser did not reach the expected state: {seen:#?}")
        });
    }

    /// Every finite operation has settled (its connection is closed), so
    /// moving the manual clock cannot age a Pass that is still draining.
    async fn settle(&self) {
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                self.browser.pump();
                if self.browser.runtime.scheduler.usage().tasks == 0 {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(1)).await;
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
                    // What the window shows: withdrawn rows stay resident
                    // (not visible) until their removal is delivered.
                    projection
                        .rows
                        .iter()
                        .filter(|row| row.visible)
                        .map(|row| row.native.key.name.bytes().to_vec())
                        .collect()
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
        self.browser.registry_configuration(
            connection.connection_revision.clone(),
            mount.root,
            trust_epoch(&connection),
        );
    }

    fn observation(&self) -> Option<crate::sftp_host_key::SftpHostKeyObservationProjection> {
        self.registry
            .authority
            .lock()
            .unwrap()
            .snapshot()
            .connections[0]
            .host_key_observation
            .clone()
    }

    /// The native host-key sheet accepted the current observation.
    fn confirm(&self) {
        let mut authority = self.registry.authority.lock().unwrap();
        let snapshot = authority.snapshot();
        let observation = snapshot.connections[0]
            .host_key_observation
            .clone()
            .unwrap();
        let prepared = authority
            .prepare_sftp_host_key_confirmation(
                snapshot.document_revision,
                &self.connection_id,
                &observation.observation_id,
            )
            .unwrap();
        authority
            .apply_sftp_host_key_confirmation(prepared)
            .unwrap();
    }
}

fn listed(events: &[BrowserEvent]) -> bool {
    events.iter().any(|event| {
        matches!(&event.body, BrowserEventBody::Snapshot { snapshot: BrowserSnapshot::Complete { window } } if !window.entries.is_empty())
            || matches!(&event.body, BrowserEventBody::Patch { patch } if !patch.upserts.is_empty())
    })
}

/// The Pass has ended: its SFTP connection is closed before time moves.
fn completed(events: &[BrowserEvent]) -> bool {
    events.iter().any(|event| {
        let status = match &event.body {
            BrowserEventBody::Status { status } => &status.state,
            BrowserEventBody::Snapshot {
                snapshot: BrowserSnapshot::Complete { window },
            } => &window.status,
            BrowserEventBody::Patch { patch } => &patch.status,
            _ => return false,
        };
        matches!(
            status.coverage.traversal,
            BrowserTraversal::CompletedTraversal { .. }
        )
    })
}

fn paused_with(code: BrowserErrorCode) -> impl Fn(&[BrowserEvent]) -> bool {
    move |events| events.iter().any(|event| paused(event) == Some(code))
}

#[tokio::test]
async fn first_contact_stops_before_login_and_confirmation_rebinds_before_browsing() {
    let f = fixture().await;
    // Installing the Root is memory-only: no connection, no vault read.
    f.prepare(false).await.unwrap();
    assert_eq!(f.server.connects.load(Ordering::SeqCst), 0);
    let (_, events) = f.gesture().await;
    f.pump_until(&events, paused_with(BrowserErrorCode::TrustChanged))
        .await;
    assert_eq!(f.server.connects.load(Ordering::SeqCst), 1);
    assert_eq!(
        f.server.authentications.load(Ordering::SeqCst),
        0,
        "nothing is sent to an untrusted server"
    );
    let observation = f.observation().unwrap();
    assert_eq!(
        observation.kind,
        crate::sftp_host_key::SftpHostKeyObservationKind::FirstContact
    );
    assert_eq!(observation.fingerprint, f.server.key().fingerprint);
    assert_eq!(
        (observation.host.as_str(), observation.port),
        ("sftp.example.com", 22)
    );
    // While it is unresolved no further connection is attempted (B14).
    let (_, again) = f.gesture().await;
    f.pump_until(&again, paused_with(BrowserErrorCode::TrustChanged))
        .await;
    assert_eq!(f.server.connects.load(Ordering::SeqCst), 1);

    f.confirm();
    assert!(f.observation().is_none());
    f.registry_changed().await;
    assert!(
        f.rebinding(),
        "a new trust epoch is a configuration change (D4)"
    );
    // Nothing reconnects until the next gesture.
    for _ in 0..20 {
        f.browser.pump();
        tokio::task::yield_now().await;
    }
    assert_eq!(f.server.connects.load(Ordering::SeqCst), 1);
    let (view, events) = f.gesture().await;
    f.pump_until(&events, listed).await;
    assert!(!f.rebinding());
    let mut names = f.names(&view);
    names.sort();
    assert_eq!(names, vec![b"a.parquet".to_vec(), b"sub".to_vec()]);
    assert_eq!(f.server.authentications.load(Ordering::SeqCst), 1);
    let snapshot = f.registry.authority.lock().unwrap().snapshot();
    assert!(
        snapshot.connections[0]
            .host_key_matched_at_unix_ms
            .is_some(),
        "a match is recorded for the trust panel"
    );
    f.browser.close();
}

#[tokio::test]
async fn a_changed_host_key_stops_new_connections_until_it_is_verified() {
    let f = fixture().await;
    let (_, events) = f.gesture().await;
    f.pump_until(&events, paused_with(BrowserErrorCode::TrustChanged))
        .await;
    f.confirm();
    f.registry_changed().await;
    let (view, events) = f.gesture().await;
    f.pump_until(&events, listed).await;
    assert_eq!(f.names(&view).len(), 2);
    let logins = f.server.authentications.load(Ordering::SeqCst);

    // The server key changes (reinstall or interception).
    f.server.rotate(9);
    let (_, events) = f.gesture().await;
    f.pump_until(&events, paused_with(BrowserErrorCode::TrustChanged))
        .await;
    assert_eq!(f.server.authentications.load(Ordering::SeqCst), logins);
    let changed = f.observation().unwrap();
    assert_eq!(
        changed.kind,
        crate::sftp_host_key::SftpHostKeyObservationKind::Changed
    );
    assert_eq!(changed.fingerprint, f.server.key().fingerprint);
    let pinned = f.registry.authority.lock().unwrap().snapshot().connections[0]
        .host_key_trust
        .clone()
        .unwrap();
    assert_ne!(
        pinned.fingerprint(),
        changed.fingerprint,
        "both keys are shown"
    );
    // Neither a retry, a new folder nor background calibration passes it.
    let connects = f.server.connects.load(Ordering::SeqCst);
    let (_, retry) = f.gesture().await;
    f.pump_until(&retry, paused_with(BrowserErrorCode::TrustChanged))
        .await;
    f.clock.0.store(3_600_000, Ordering::Release);
    for _ in 0..50 {
        f.browser.pump();
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    assert_eq!(f.server.connects.load(Ordering::SeqCst), connects);
    assert_eq!(
        f.registry.authority.lock().unwrap().snapshot().connections[0]
            .host_key_trust
            .as_ref()
            .map(crate::sftp_settings::SftpHostKeyTrustV1::trust_epoch),
        Some(1),
        "never re-trusted automatically"
    );

    // Clearing without trusting fences the Root; the next gesture checks
    // again against the unchanged pin and stops again.
    f.registry
        .authority
        .lock()
        .unwrap()
        .clear_sftp_host_key_observation(&f.connection_id, &changed.observation_id)
        .unwrap();
    f.browser.connection_trust_cleared(&f.connection_id);
    assert!(f.rebinding());
    let (_, events) = f.gesture().await;
    f.pump_until(&events, paused_with(BrowserErrorCode::TrustChanged))
        .await;
    assert_eq!(f.server.connects.load(Ordering::SeqCst), connects + 1);
    assert_eq!(f.server.authentications.load(Ordering::SeqCst), logins);

    // Explicit verification replaces the pin (epoch 2) and rebinds.
    f.confirm();
    f.registry_changed().await;
    assert!(f.rebinding());
    let (view, events) = f.gesture().await;
    f.pump_until(&events, listed).await;
    assert_eq!(f.names(&view).len(), 2);
    assert_eq!(f.server.authentications.load(Ordering::SeqCst), logins + 1);
    f.browser.close();
}

#[tokio::test]
async fn a_certificate_is_refused_and_can_never_be_trusted() {
    let f = fixture().await;
    f.server.present_certificate(4);
    let (_, events) = f.gesture().await;
    f.pump_until(&events, paused_with(BrowserErrorCode::TrustChanged))
        .await;
    let observation = f.observation().unwrap();
    assert_eq!(
        observation.kind,
        crate::sftp_host_key::SftpHostKeyObservationKind::CertificateRefused
    );
    let authority = f.registry.authority.lock().unwrap();
    assert!(matches!(
        authority.prepare_sftp_host_key_confirmation(
            authority.snapshot().document_revision,
            &f.connection_id,
            &observation.observation_id,
        ),
        Err(crate::connection_registry::ConnectionAuthorityError::SftpHostKeyNotConfirmable)
    ));
    assert_eq!(f.server.authentications.load(Ordering::SeqCst), 0);
    drop(authority);
    f.browser.close();
}

#[tokio::test]
async fn a_locked_vault_refuses_new_sftp_operations_and_unlock_resumes_them() {
    let f = fixture().await;
    let (_, events) = f.gesture().await;
    f.pump_until(&events, paused_with(BrowserErrorCode::TrustChanged))
        .await;
    f.confirm();
    f.registry_changed().await;
    let (view, events) = f.gesture().await;
    f.pump_until(&events, listed).await;
    let connects = f.server.connects.load(Ordering::SeqCst);
    // No mounted Generation exists: a locked vault refuses the next
    // operation (gestures included) before any connection.
    f.vault.locked.store(true, Ordering::SeqCst);
    f.server.set_directory(
        b"/data",
        &[
            (b"a.parquet", S_IFREG | 0o644),
            (b"sub", S_IFDIR | 0o755),
            (b"c.json", S_IFREG | 0o644),
        ],
    );
    let (_, locked) = f.gesture().await;
    f.pump_until(
        &locked,
        paused_with(BrowserErrorCode::CredentialUnavailable),
    )
    .await;
    assert_eq!(f.server.connects.load(Ordering::SeqCst), connects);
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
    assert!(f.server.connects.load(Ordering::SeqCst) > connects);
    f.browser.close();
}

#[tokio::test]
async fn an_unreachable_server_recovers_by_budgeted_calibration_without_a_gesture() {
    let f = fixture().await;
    let (_, events) = f.gesture().await;
    f.pump_until(&events, paused_with(BrowserErrorCode::TrustChanged))
        .await;
    f.confirm();
    f.registry_changed().await;
    let (view, events) = f.gesture().await;
    f.pump_until(&events, completed).await;
    f.settle().await;
    // The network drops: the next calibration fails as EndpointUnavailable.
    f.server.unreachable.store(true, Ordering::SeqCst);
    f.server.set_directory(
        b"/data",
        &[(b"sub", S_IFDIR | 0o755), (b"d.parquet", S_IFREG | 0o644)],
    );
    let visible = f.browser.runtime.scheduler.policy();
    let interval = visible.sftp_calibration_interval(BrowserInterest::VisibleDirectory);
    f.clock
        .0
        .store(interval.as_millis() as u64 + 1, Ordering::Release);
    f.pump_until(&events, paused_with(BrowserErrorCode::EndpointUnavailable))
        .await;
    f.settle().await;
    let mut names = f.names(&view);
    names.sort();
    assert_eq!(
        names,
        vec![b"a.parquet".to_vec(), b"sub".to_vec()],
        "a failed calibration never removes observed rows"
    );
    // The server is reachable again. Recovery keeps the SFTP floor: no new
    // connection (and login) before the visible cadence has passed again.
    f.server.unreachable.store(false, Ordering::SeqCst);
    let connects = f.server.connects.load(Ordering::SeqCst);
    f.clock
        .0
        .store(2 * interval.as_millis() as u64 - 1_000, Ordering::Release);
    for _ in 0..50 {
        f.browser.pump();
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    assert_eq!(f.server.connects.load(Ordering::SeqCst), connects);
    // Then bounded backoff recovers on its own, without a gesture.
    f.clock.0.store(3_600_000, Ordering::Release);
    f.pump_until(&events, |_| {
        let names = f.names(&view);
        names.contains(&b"d.parquet".to_vec()) && !names.contains(&b"a.parquet".to_vec())
    })
    .await;
    let mut names = f.names(&view);
    names.sort();
    assert_eq!(names, vec![b"d.parquet".to_vec(), b"sub".to_vec()]);
    f.browser.close();
}

#[tokio::test]
async fn sftp_open_is_refused_and_the_status_discloses_per_operation_acquisition() {
    let f = fixture().await;
    let (_, events) = f.gesture().await;
    f.pump_until(&events, paused_with(BrowserErrorCode::TrustChanged))
        .await;
    f.confirm();
    f.registry_changed().await;
    let (view, events) = f.gesture().await;
    f.pump_until(&events, listed).await;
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
    // The Driver's honest qualification: application NotQualified until the
    // owner's native acceptance; no SFTP object identity or containment.
    assert_eq!(
        status.navigation.qualification.application,
        BrowserQualificationState::NotQualified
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

async fn check_source(f: &Fixture) -> ApplicationSftpSource {
    let (_, connection) = f.registry.configuration(&f.mount_id).await.unwrap();
    let (binding, host, port) = sftp_binding(&connection).unwrap();
    ApplicationSftpSource {
        binding,
        host,
        port,
        acquire: registry_acquire(&f.registry),
        check: None,
        observations: f.registry.sftp_host_keys().await.unwrap(),
    }
}

#[tokio::test]
async fn the_mounted_root_check_lstats_the_path_in_its_parent_and_never_reads_files() {
    let f = fixture().await;
    let runtime = f.browser.runtime.clone();
    async fn check(f: &Fixture, runtime: &Runtime, path: &[u8]) -> SftpMountedRootCheckOutcome {
        let source = check_source(f).await;
        run_root_check(runtime, source, ScriptedTransport(f.server.clone()), path)
            .await
            .unwrap()
    }
    // First contact: the check stops before login and reports the key.
    let outcome = check(&f, &runtime, b"/data").await;
    assert!(matches!(
        outcome,
        SftpMountedRootCheckOutcome::Refused { ref issue } if issue.code == BrowserErrorCode::TrustChanged
    ));
    assert_eq!(f.server.authentications.load(Ordering::SeqCst), 0);
    assert!(f.observation().is_some());
    f.confirm();
    for (path, expected) in [
        (&b"/data"[..], "directory"),
        (b"/data/a.parquet", "notDirectory"),
        (b"/data/missing", "indeterminate"),
    ] {
        let before = f.server.requests.lock().unwrap().len();
        let outcome = check(&f, &runtime, path).await;
        let value = serde_json::to_value(&outcome).unwrap();
        assert_eq!(
            value["kind"],
            expected,
            "{} {value}",
            String::from_utf8_lossy(path)
        );
        assert_eq!(value["proof"], "lstat");
        let requests = f.server.requests.lock().unwrap()[before..].to_vec();
        assert_eq!(
            requests.first().map(|(_, argument)| argument.as_slice()),
            Some(path),
            "one LSTAT of the mount path itself"
        );
        assert!(
            requests.iter().all(|(kind, _)| *kind == FXP_LSTAT),
            "no file is read"
        );
    }
    // Every check is one login attempt on the Binding's shared budget, the
    // first-contact attempt included: a fifth within the minute is refused
    // before any connection.
    let connects = f.server.connects.load(Ordering::SeqCst);
    let refused = check(&f, &runtime, b"/").await;
    assert!(matches!(
        refused,
        SftpMountedRootCheckOutcome::Refused { ref issue } if issue.code == BrowserErrorCode::Limit
    ));
    assert_eq!(f.server.connects.load(Ordering::SeqCst), connects);
    // `/` has no parent: one OPENDIR/READDIR batch instead.
    f.clock.0.store(60_001, Ordering::Release);
    f.server.set_directory(b"/", &[(b"data", S_IFDIR | 0o755)]);
    let before = f.server.requests.lock().unwrap().len();
    assert!(matches!(
        check(&f, &runtime, b"/").await,
        SftpMountedRootCheckOutcome::Directory {
            proof: SftpRootCheckProof::Opendir
        }
    ));
    let kinds: Vec<u8> = f.server.requests.lock().unwrap()[before..]
        .iter()
        .map(|(kind, _)| *kind)
        .collect();
    assert!(!kinds.contains(&FXP_LSTAT));
    assert_eq!(f.server.authentications.load(Ordering::SeqCst), 4);
    // Its own resources are released once it has settled.
    tokio::time::timeout(Duration::from_secs(5), async {
        while runtime.scheduler.usage().tasks > 0 {
            runtime.scheduler.collect_retired();
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await
    .unwrap();
}

/// WP10b review: SFTP declares `PathResolvable` probes, and reconcile only
/// probes `ExactName` sources. A calibration that finds a name gone
/// withdraws it from its own completed listing; it never LSTATs the missing
/// name (a probe could fail the whole Root's operation each minute).
#[tokio::test]
async fn an_sftp_calibration_withdraws_a_missing_name_without_probing_it() {
    let f = fixture().await;
    let (_, events) = f.gesture().await;
    f.pump_until(&events, paused_with(BrowserErrorCode::TrustChanged))
        .await;
    f.confirm();
    f.registry_changed().await;
    let (view, events) = f.gesture().await;
    f.pump_until(&events, completed).await;
    f.settle().await;
    f.server
        .set_directory(b"/data", &[(b"sub", S_IFDIR | 0o755)]);
    let before = f.server.requests.lock().unwrap().len();
    let interval = f
        .browser
        .runtime
        .scheduler
        .policy()
        .sftp_calibration_interval(BrowserInterest::VisibleDirectory);
    f.clock
        .0
        .store(interval.as_millis() as u64 + 1, Ordering::Release);
    f.pump_until(&events, |_| f.names(&view) == vec![b"sub".to_vec()])
        .await;
    f.settle().await;
    let kinds: Vec<u8> = f.server.requests.lock().unwrap()[before..]
        .iter()
        .map(|(kind, _)| *kind)
        .collect();
    assert!(!kinds.is_empty(), "the calibration listed the directory");
    assert!(
        !kinds.contains(&FXP_LSTAT),
        "reconcile probed a missing name: {kinds:?}"
    );
    f.browser.close();
}
