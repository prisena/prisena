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
                file_open: crate::workspace_root::RemoteRootFileOpen::captured_copy(),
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

#[tokio::test]
async fn passive_layout_does_not_authorize_sftp_directory_open_or_new_acquisition() {
    use prisena_format_plugin_contract::{
        RecognitionMarkerKindV1, RecognitionMarkerV1, SourceMode,
    };
    use prisena_format_plugin_host::DirectoryLayoutRule;
    let f = fixture().await;
    let (_, events) = f.gesture().await;
    f.pump_until(&events, paused_with(BrowserErrorCode::TrustChanged))
        .await;
    f.confirm();
    f.registry_changed().await;
    let (view, events) = f.gesture().await;
    f.pump_until(&events, listed).await;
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
    let connects = f.server.connects.load(Ordering::SeqCst);
    let result = f.browser.prepare_open(
        &document,
        &BrowserOpenSelection::CurrentNameBinding { view, display_id },
    );
    assert!(
        matches!(result, Err(BrowserCommandRefusal::Unavailable { issue }) if issue.code == BrowserErrorCode::UnsupportedPath)
    );
    assert_eq!(f.server.connects.load(Ordering::SeqCst), connects);
    f.browser.close();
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
async fn sftp_open_requires_copy_and_the_status_discloses_per_operation_acquisition() {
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
    assert!(
        source
            .validate_copy_consent(Some(crate::host_api::BrowserSourceCopy {
                limit_bytes: crate::workspace_browser::policy::captured_copy::MAX_COPY_BYTES,
            }))
            .is_ok()
    );
    f.browser.close();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sftp_open_copy_delivers_the_wp12b_file_to_a_worker_and_copy_again_is_independent() {
    use super::super::captured_open::tests as copy;
    use crate::host::{FormatJobTarget, SessionReferenceKind};
    use crate::host_api::FormatJobEvent;
    let f = fixture().await;
    let (_, events) = f.gesture().await;
    f.pump_until(&events, paused_with(BrowserErrorCode::TrustChanged))
        .await;
    f.confirm();
    f.registry_changed().await;
    let (view, events) = f.gesture().await;
    f.pump_until(&events, listed).await;
    f.clock.0.store(60_001, Ordering::Release);
    f.server.set_capture_file(b"copy123");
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
                .find(|row| row.wire.name.display == "a.parquet")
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
        "copy-one",
        &f.registry,
        copy::probe(f.registry.authority.clone()),
    )
    .await
    .unwrap();
    let target = FormatJobTarget::Opening {
        open_request_id: "copy-one".into(),
    };
    assert!(f.workbench.target_requires_vault(&target).unwrap());
    let (sink, progress, no_worker_slot) = copy::sink(f.workbench.clone());
    let locked = f.vault.locked.clone();
    let job = f
        .workbench
        .reserve_open_copy(
            "lifecycle.open",
            &target,
            Arc::new(move |event| {
                locked.store(true, Ordering::SeqCst); // B-R16: material was already issued at admission.
                sink(event)
            }),
        )
        .unwrap();
    assert_eq!(
        crate::host::tests::copy_test_ownership(&f.workbench, &job),
        (0, 0)
    );
    let connects = f.server.connects.load(Ordering::SeqCst);
    let (first, first_result) = copy::run(f.workbench.clone(), job).await.unwrap();
    assert_eq!(f.server.connects.load(Ordering::SeqCst), connects + 1);
    assert!(no_worker_slot.load(Ordering::SeqCst));
    assert!(
        matches!(&progress.lock().unwrap()[0], FormatJobEvent::Progress { state: crate::host_api::FormatJobProgressState::CopyingSource, completed: Some(done), total: Some(total), .. } if done == "0" && total == "7")
    );
    assert_eq!(
        serde_json::to_value(&first.source_access).unwrap(),
        serde_json::json!({
            "kind":"capturedCopy", "protocol":"sftp", "sizeBytes":7,
            "contentRevision":first_result["sourceRevision"], "lengthBasis":"exact",
        })
    );
    assert_eq!(service.kernel.quota().usage().live_bytes, 7);
    copy::assert_focus_key(&crate::host::tests::copy_hold_for_test(
        &f.workbench,
        &first.session_handle,
    ));
    assert!(
        !f.workbench
            .target_requires_vault(&FormatJobTarget::Session {
                session_handle: first.session_handle.clone()
            })
            .unwrap()
    );
    let focused = crate::host::tests::accept_browser_copy_for_test(
        &f.workbench,
        f.browser
            .prepare_open(&f.browser.document(), &selection)
            .unwrap(),
        "copy-focus",
        &f.registry,
        copy::probe(f.registry.authority.clone()),
    )
    .await
    .unwrap();
    assert!(
        matches!(focused, crate::SourceAcceptance::FocusSession { attachment } if attachment == first)
    );
    assert!(
        !f.workbench
            .is_captured_copy_target(&FormatJobTarget::Opening {
                open_request_id: "copy-focus".into()
            })
            .unwrap()
    );
    assert_eq!(
        f.server.connects.load(Ordering::SeqCst),
        connects + 1,
        "focus performs no capture or unlock"
    );
    // The authority survives, but a capture requires the currently mounted
    // Root's Driver pool. A removed Root cannot supply a stale permit pool.
    f.browser.remove_root(&f.root_id);
    assert!(
        f.workbench
            .reopen_session_source(&first.session_handle, "copy-no-root", None)
            .is_err()
    );
    f.prepare(true).await.unwrap();
    f.vault.locked.store(false, Ordering::SeqCst);
    f.server.set_capture_file(b"new-copy!");
    let reopening = f.workbench.clone();
    let old = first.session_handle.clone();
    let acceptance = tokio::task::spawn_blocking(move || {
        reopening.reopen_session_source(&old, "copy-two", None)
    })
    .await
    .unwrap()
    .unwrap();
    assert!(matches!(
        acceptance,
        crate::SourceAcceptance::Opening {
            source_access: crate::HostOpeningSourceAccess::CapturedCopy {
                protocol: crate::HostCopyProtocol::Sftp,
                ..
            },
            ..
        }
    ));
    let job = f
        .workbench
        .reserve_open_copy(
            "lifecycle.open",
            &FormatJobTarget::Opening {
                open_request_id: "copy-two".into(),
            },
            Arc::new(|_| true),
        )
        .unwrap();
    let (second, second_result) = copy::run(f.workbench.clone(), job).await.unwrap();
    assert_ne!(first.session_handle, second.session_handle);
    assert_ne!(
        first_result["sourceRevision"],
        second_result["sourceRevision"]
    );
    assert_eq!(service.kernel.quota().usage().live_bytes, 16);
    f.workbench
        .revoke_connection_revision(
            &f.registry.authority.lock().unwrap().snapshot().connections[0].connection_revision,
        )
        .unwrap();
    assert_eq!(
        f.workbench
            .session_presentation(&first.session_handle)
            .unwrap()
            .state,
        crate::host::SessionPresentationState::Live
    );
    assert!(
        f.workbench
            .reopen_session_source(&first.session_handle, "copy-revoked", None)
            .is_err()
    );
    f.workbench
        .release_session_reference(&first.session_handle, SessionReferenceKind::File)
        .unwrap();
    f.workbench
        .release_session_reference(&second.session_handle, SessionReferenceKind::File)
        .unwrap();
    copy::wait_quota(&service, 0).await;
    copy::shutdown(f.workbench.clone(), worker, runtime).await;
}

struct CopyFixture {
    f: Fixture,
    _parent: tempfile::TempDir,
    service: Arc<super::super::captured_open::OpenCopyService>,
    worker: Arc<prisena_format_plugin_host::WorkerConnection>,
    worker_runtime:
        std::thread::JoinHandle<Result<(), prisena_format_worker_runtime::GrpcRuntimeError>>,
    driver: Arc<SftpDriver<ApplicationSftpSource, ScriptedTransport>>,
    baseline_tasks: u32,
    selection: BrowserOpenSelection,
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn closing_at_copy_publication_releases_quota_and_reports_canceled() {
    use super::super::captured_open::tests as copy;
    use crate::host::{PrivateFormatPayload, tests as host};
    let scene = CopyFixture::new().await;
    let job = scene.job();
    let owner = scene.f.workbench.clone();
    job.on_publication_for_test(move || {
        assert!(owner.close_opening("copy-case").unwrap());
    });
    let error = scene
        .f
        .workbench
        .run_open_copy(
            job,
            "lifecycle.open".into(),
            PrivateFormatPayload::new(b"open".to_vec()).unwrap(),
            host::frozen_policy(),
        )
        .await
        .unwrap_err();
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let live = scene.service.kernel.quota().usage().live_bytes;
    let code = error.operation_failure.map(|failure| failure.code);
    scene.worker.abort();
    copy::wait_quota(&scene.service, 0).await;
    scene.close().await;
    assert_eq!((live, code), (0, Some("canceled".into())));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn release_queue_drains_a_worker_batch_in_one_round() {
    use super::super::captured_open::tests as copy;
    let scene = CopyFixture::new().await;
    scene.service.pause_releases_for_test(true);
    let (first, _) = copy::run(scene.f.workbench.clone(), scene.job())
        .await
        .unwrap();
    scene
        .f
        .workbench
        .reopen_session_source(&first.session_handle, "copy-batch", None)
        .unwrap();
    let second_job = scene
        .f
        .workbench
        .reserve_open_copy(
            "lifecycle.open",
            &crate::FormatJobTarget::Opening {
                open_request_id: "copy-batch".into(),
            },
            Arc::new(|_| true),
        )
        .unwrap();
    let (second, _) = copy::run(scene.f.workbench.clone(), second_job)
        .await
        .unwrap();
    for attachment in [&first, &second] {
        scene
            .f
            .workbench
            .release_session_reference(
                &attachment.session_handle,
                crate::SessionReferenceKind::File,
            )
            .unwrap();
    }
    let service = scene.service.clone();
    tokio::task::spawn_blocking(move || service.release_round_for_test())
        .await
        .unwrap();
    let live = scene.service.kernel.quota().usage().live_bytes;
    scene.service.pause_releases_for_test(false);
    copy::wait_quota(&scene.service, 0).await;
    scene.close().await;
    assert_eq!(
        live, 0,
        "one Worker batch should not need another 250 ms round"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_full_release_queue_refuses_before_capture_starts() {
    use super::super::captured_open::tests as copy;
    let scene = CopyFixture::new().await;
    let (first, _) = copy::run(scene.f.workbench.clone(), scene.job())
        .await
        .unwrap();
    scene
        .f
        .workbench
        .reopen_session_source(&first.session_handle, "copy-full", None)
        .unwrap();
    scene.service.fill_release_queue_for_test();
    let connects = scene.f.server.connects.load(Ordering::SeqCst);
    let result = scene.f.workbench.reserve_open_copy(
        "lifecycle.open",
        &crate::FormatJobTarget::Opening {
            open_request_id: "copy-full".into(),
        },
        Arc::new(|_| true),
    );
    let code = result
        .err()
        .and_then(|error| error.operation_failure)
        .map(|failure| failure.code);
    scene.f.workbench.close_opening("copy-full").unwrap();
    assert_eq!(scene.f.server.connects.load(Ordering::SeqCst), connects);
    scene.close().await;
    assert_eq!(code.as_deref(), Some("captureBusy"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_blocked_worker_release_does_not_delay_another_workers_batch() {
    use super::super::captured_open::tests as copy;
    let scene = CopyFixture::new().await;
    scene.service.pause_releases_for_test(true);
    let (session, _) = copy::run(scene.f.workbench.clone(), scene.job())
        .await
        .unwrap();
    let template =
        crate::host::tests::copy_hold_for_test(&scene.f.workbench, &session.session_handle);
    let (peer, runtime) = tokio::task::spawn_blocking(crate::host::tests::connected_copy_worker)
        .await
        .unwrap();
    copy::unsubmitted_hold_for_test(
        &scene.service,
        &template,
        scene.worker.clone(),
        "blocked-release",
    )
    .await;
    copy::unsubmitted_hold_for_test(&scene.service, &template, peer.clone(), "fast-release").await;
    let (entered, blocked) = tokio::sync::oneshot::channel();
    let (release, resumed) = std::sync::mpsc::sync_channel(1);
    let gate = Mutex::new(Some((entered, resumed)));
    let slow = Arc::downgrade(&scene.worker);
    scene
        .service
        .set_release_hook_for_test(Arc::new(move |worker| {
            if std::ptr::eq(worker, slow.as_ptr())
                && let Some((entered, resumed)) = gate.lock().unwrap().take()
            {
                let _ = entered.send(());
                resumed.recv().unwrap();
            }
        }));
    scene.service.pause_releases_for_test(false);
    blocked.await.unwrap();
    let result = tokio::time::timeout(Duration::from_secs(2), async {
        while scene.service.kernel.quota().usage().live_bytes != 14 {
            tokio::task::yield_now().await;
        }
    })
    .await;
    release.send(()).unwrap();
    copy::wait_quota(&scene.service, 7).await;
    scene.close().await;
    tokio::task::spawn_blocking(move || {
        peer.shutdown().unwrap();
        runtime.join().unwrap().unwrap();
    })
    .await
    .unwrap();
    assert!(
        result.is_ok(),
        "another Worker must release while the first RPC remains blocked"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_root_change_during_dispatch_cannot_install_a_stale_capture_factory() {
    for workspace_only in [false, true] {
        let scene = CopyFixture::new().await;
        let code = crate::host::tests::reserve_copy_during_root_change(
            &scene.f.workbench,
            &scene.f.browser,
            workspace_only,
        )
        .err()
        .and_then(|error| error.operation_failure)
        .map(|failure| failure.code);
        scene.close().await;
        assert_eq!(code.as_deref(), Some("connectionChanged"));
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn first_copy_refuses_a_driver_replaced_after_acceptance() {
    let scene = CopyFixture::new().await;
    scene.f.browser.remove_root(&scene.f.root_id);
    scene.f.prepare(true).await.unwrap();
    let connects = scene.f.server.connects.load(Ordering::SeqCst);
    let code = scene
        .f
        .workbench
        .reserve_open_copy(
            "lifecycle.open",
            &crate::FormatJobTarget::Opening {
                open_request_id: "copy-case".into(),
            },
            Arc::new(|_| true),
        )
        .err()
        .and_then(|error| error.operation_failure)
        .map(|failure| failure.code);
    assert_eq!(scene.f.server.connects.load(Ordering::SeqCst), connects);
    scene.close().await;
    assert_eq!(code.as_deref(), Some("connectionChanged"));
}

impl CopyFixture {
    async fn new() -> Self {
        use super::super::captured_open::tests as copy;
        let f = fixture().await;
        let (_, events) = f.gesture().await;
        f.pump_until(&events, paused_with(BrowserErrorCode::TrustChanged))
            .await;
        f.confirm();
        f.registry_changed().await;
        let (view, events) = f.gesture().await;
        f.pump_until(&events, listed).await;
        f.clock.0.store(60_001, Ordering::Release);
        f.server.set_capture_file(b"copy123");
        let document = f.browser.document();
        let (selection, driver) = {
            let state = f.browser.state.lock().unwrap();
            let Engine::SftpScripted(core) = state.engine.as_ref().unwrap() else {
                panic!("scripted SFTP");
            };
            let display_id = core
                .view(&document.0, &view)
                .unwrap()
                .0
                .rows
                .iter()
                .find(|row| row.wire.name.display == "a.parquet")
                .unwrap()
                .wire
                .display_id
                .clone();
            (
                BrowserOpenSelection::CurrentNameBinding { view, display_id },
                core.driver().driver.clone(),
            )
        };
        let baseline_tasks = f.browser.runtime.scheduler.usage().tasks;
        let source = f.browser.prepare_open(&document, &selection).unwrap();
        let (parent, service) = copy::service(&f.browser);
        crate::host::tests::bind_copy_test_runtime(
            &f.workbench,
            f.browser.clone(),
            service.clone(),
        );
        let (worker, worker_runtime) = copy::worker(f._process.clone()).await;
        crate::host::tests::accept_browser_copy_for_test(
            &f.workbench,
            source,
            "copy-case",
            &f.registry,
            copy::probe(f.registry.authority.clone()),
        )
        .await
        .unwrap();
        Self {
            f,
            _parent: parent,
            service,
            worker,
            worker_runtime,
            driver,
            baseline_tasks,
            selection,
        }
    }

    fn job(&self) -> Arc<super::super::captured_open::OpenCopyJob> {
        self.f
            .workbench
            .reserve_open_copy(
                "lifecycle.open",
                &crate::host::FormatJobTarget::Opening {
                    open_request_id: "copy-case".into(),
                },
                Arc::new(|_| true),
            )
            .unwrap()
    }

    async fn close(self) {
        super::super::captured_open::tests::shutdown(
            self.f.workbench.clone(),
            self.worker,
            self.worker_runtime,
        )
        .await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn open_copy_cancellation_and_late_completion_drain_every_new_host_await() {
    use crate::host::{PrivateFormatPayload, tests as host};
    for after in [false, true] {
        for action in ["cancel", "revoke", "delete", "window", "drop"] {
            let scene = CopyFixture::new().await;
            let permits = scene.driver.capture_available_permits();
            let (entered, release) =
                host::gate_copy_for_test(&scene.f.workbench, "copy-case", after);
            let job = scene.job();
            let workbench = scene.f.workbench.clone();
            let running_job = job.clone();
            let running = tokio::spawn(async move {
                workbench
                    .run_open_copy(
                        running_job,
                        "lifecycle.open".into(),
                        PrivateFormatPayload::new(b"open".to_vec()).unwrap(),
                        host::frozen_policy(),
                    )
                    .await
            });
            entered.await.unwrap();
            assert_eq!(
                scene.f.workbench.ownership_snapshot().jobs,
                0,
                "{action}, after={after}"
            );
            if after {
                assert_eq!(scene.service.kernel.quota().usage().live_bytes, 7);
            }
            match action {
                "cancel" => {
                    scene.f.workbench.cancel_job(job.job_id()).unwrap();
                }
                "revoke" => {
                    let revision = scene
                        .f
                        .registry
                        .authority
                        .lock()
                        .unwrap()
                        .snapshot()
                        .connections[0]
                        .connection_revision
                        .clone();
                    scene
                        .f
                        .workbench
                        .revoke_connection_revision(&revision)
                        .unwrap();
                }
                "delete" => {
                    let mut authority = scene.f.registry.authority.lock().unwrap();
                    let snapshot = authority.snapshot();
                    authority
                        .apply(ConnectionChangeIntent::DeleteConnection {
                            expected_document_revision: snapshot.document_revision,
                            connection_id: scene.f.connection_id.clone(),
                            expected_connection_revision: snapshot.connections[0]
                                .connection_revision
                                .clone(),
                        })
                        .unwrap();
                    drop(authority);
                    scene.f.workbench.reconcile_open_copies();
                }
                "window" => scene.f.workbench.fence(),
                "drop" => {
                    running.abort();
                }
                _ => unreachable!(),
            }
            if action == "drop" {
                let _ = running.await;
                release.send(()).unwrap();
                let service = scene.service.clone();
                tokio::task::spawn_blocking(move || service.wait_owner(Some("sftp-window")))
                    .await
                    .unwrap();
            } else {
                release.send(()).unwrap();
                let error = running.await.unwrap().unwrap_err();
                assert_eq!(
                    error.operation_failure.unwrap().code,
                    if matches!(action, "revoke" | "delete") {
                        "revoked"
                    } else {
                        "canceled"
                    },
                    "{action}, after={after}"
                );
            }
            drop(job);
            assert_eq!(
                scene.service.kernel.quota().usage(),
                crate::captured_copy::QuotaUsage::default()
            );
            assert!(scene.driver.capture_available_permits() >= permits);
            assert_eq!(scene.f.workbench.ownership_snapshot().jobs, 0);
            assert_eq!(scene.f.workbench.ownership_snapshot().sessions, 0);
            scene.close().await;
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn open_copy_refuses_changed_revision_trust_and_worker_epoch_after_transfer() {
    use crate::host::{PrivateFormatPayload, tests as host};
    for action in ["edit", "trust", "epoch"] {
        let scene = CopyFixture::new().await;
        let (entered, release) = host::gate_copy_for_test(&scene.f.workbench, "copy-case", true);
        let job = scene.job();
        let workbench = scene.f.workbench.clone();
        let running_job = job.clone();
        let running = tokio::spawn(async move {
            workbench
                .run_open_copy(
                    running_job,
                    "lifecycle.open".into(),
                    PrivateFormatPayload::new(b"open".to_vec()).unwrap(),
                    host::frozen_policy(),
                )
                .await
        });
        entered.await.unwrap();
        assert_eq!(
            scene.service.kernel.quota().usage().live_bytes,
            7,
            "all bytes transferred before {action}"
        );
        match action {
            "edit" => {
                let registry = scene.f.registry.authority.clone();
                tokio::task::spawn_blocking(move || {
                    use crate::connection_registry::{
                        NativeSftpCredential, NativeStaticCredentialPresenter,
                        NativeStaticCredentialPromptOutcome,
                    };
                    let mut authority = registry.lock().unwrap();
                    let snapshot = authority.snapshot();
                    let credential = NativeSftpCredential::password(zeroize::Zeroizing::new(
                        "next-fixture-password".into(),
                    ))
                    .unwrap();
                    tokio::runtime::Handle::current()
                        .block_on(
                            authority.apply_with_native_static_handoff(
                                ConnectionChangeIntent::ReplaceSftpConnectionAccess {
                                    expected_document_revision: snapshot.document_revision,
                                    connection_id: snapshot.connections[0].connection_id.clone(),
                                    expected_connection_revision: snapshot.connections[0]
                                        .connection_revision
                                        .clone(),
                                    config: crate::sftp_settings::SftpConnectionSettingsV1::new(
                                        "moved.example.com",
                                        22,
                                        "browse",
                                        SftpAuthenticationMethodV1::Password,
                                    )
                                    .unwrap(),
                                },
                                NativeStaticCredentialPresenter::new(move || async move {
                                    Ok(NativeStaticCredentialPromptOutcome::SubmittedSftp(
                                        credential,
                                    ))
                                }),
                            ),
                        )
                        .unwrap();
                })
                .await
                .unwrap();
            }
            "trust" => {
                scene.f.server.rotate(9);
                let (_, events) = scene.f.gesture().await;
                scene
                    .f
                    .pump_until(&events, paused_with(BrowserErrorCode::TrustChanged))
                    .await;
                scene.f.confirm();
                scene.f.registry_changed().await;
                assert_eq!(
                    scene
                        .f
                        .registry
                        .authority
                        .lock()
                        .unwrap()
                        .snapshot()
                        .connections[0]
                        .host_key_trust
                        .as_ref()
                        .unwrap()
                        .trust_epoch(),
                    2
                );
            }
            "epoch" => scene.worker.abort(),
            _ => unreachable!(),
        }
        assert!(job.check().is_ok(), "edits do not stop issued captures");
        release.send(()).unwrap();
        let error = running.await.unwrap().unwrap_err();
        if action != "epoch" {
            assert_eq!(error.operation_failure.unwrap().code, "connectionChanged");
        }
        drop(job);
        assert_eq!(scene.service.kernel.quota().usage().live_bytes, 0);
        assert_eq!(scene.f.workbench.ownership_snapshot().sessions, 0);
        scene.close().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn open_copy_shutdown_waits_for_settlement_and_progress_is_throttled() {
    use crate::captured_copy::{CaptureProgress, CaptureProgressReport};
    use crate::host::{PrivateFormatPayload, tests as host};
    let scene = CopyFixture::new().await;
    let (entered, release) = host::gate_copy_for_test(&scene.f.workbench, "copy-case", true);
    let (sink, events, _) = super::super::captured_open::tests::sink(scene.f.workbench.clone());
    let job = scene
        .f
        .workbench
        .reserve_open_copy(
            "lifecycle.open",
            &crate::host::FormatJobTarget::Opening {
                open_request_id: "copy-case".into(),
            },
            sink,
        )
        .unwrap();
    for copied in 0..20 {
        job.report(CaptureProgressReport {
            copied,
            total: Some(20),
        });
    }
    assert_eq!(events.lock().unwrap().len(), 1);
    tokio::time::sleep(crate::workspace_browser::policy::captured_copy::PROGRESS_INTERVAL).await;
    job.report(CaptureProgressReport {
        copied: 20,
        total: Some(20),
    });
    assert_eq!(events.lock().unwrap().len(), 2);
    let workbench = scene.f.workbench.clone();
    let running_job = job.clone();
    let running = tokio::spawn(async move {
        workbench
            .run_open_copy(
                running_job,
                "lifecycle.open".into(),
                PrivateFormatPayload::new(b"open".to_vec()).unwrap(),
                host::frozen_policy(),
            )
            .await
    });
    entered.await.unwrap();
    let closing = scene.f.workbench.clone();
    let mut shutdown = tokio::task::spawn_blocking(move || closing.shutdown());
    assert!(
        tokio::time::timeout(Duration::from_millis(20), &mut shutdown)
            .await
            .is_err()
    );
    assert_eq!(
        scene.service.kernel.quota().usage().live_bytes,
        7,
        "a pending completion stays paid"
    );
    release.send(()).unwrap();
    assert_eq!(
        running
            .await
            .unwrap()
            .unwrap_err()
            .operation_failure
            .unwrap()
            .code,
        "canceled"
    );
    shutdown.await.unwrap().unwrap();
    assert_eq!(scene.service.kernel.quota().usage().live_bytes, 0);
    scene.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn open_copy_uses_the_last_foreground_attempt_and_reports_an_exhausted_budget() {
    use super::super::captured_open::tests as copy;
    use crate::host::{FormatJobTarget, PrivateFormatPayload, SessionReferenceKind, tests as host};
    let scene = CopyFixture::new().await;
    let account = host::copy_account_for_test(&scene.f.workbench, "copy-case");
    let scheduler = &scene.f.browser.runtime.scheduler;
    let now = scene.f.clock.now();
    for _ in 0..3 {
        scheduler
            .admit_sftp_login(&account, BrowserInterest::ForegroundDirect, now)
            .unwrap();
    }
    assert!(
        scheduler
            .admit_sftp_login(&account, BrowserInterest::BackgroundCalibration, now)
            .is_err()
    );
    let (attachment, _) = copy::run(scene.f.workbench.clone(), scene.job())
        .await
        .unwrap();
    assert!(scheduler.fresh_connection_attempts_exhausted(&account, now));
    let reopening = scene.f.workbench.clone();
    let session = attachment.session_handle.clone();
    tokio::task::spawn_blocking(move || {
        reopening.reopen_session_source(&session, "copy-budget", None)
    })
    .await
    .unwrap()
    .unwrap();
    let job = scene
        .f
        .workbench
        .reserve_open_copy(
            "lifecycle.open",
            &FormatJobTarget::Opening {
                open_request_id: "copy-budget".into(),
            },
            Arc::new(|_| true),
        )
        .unwrap();
    let connects = scene.f.server.connects.load(Ordering::SeqCst);
    let error = scene
        .f
        .workbench
        .run_open_copy(
            job,
            "lifecycle.open".into(),
            PrivateFormatPayload::new(b"open".to_vec()).unwrap(),
            host::frozen_policy(),
        )
        .await
        .unwrap_err();
    assert_eq!(
        error.operation_failure.unwrap().code,
        "connectionAttemptLimit"
    );
    assert_eq!(scene.f.server.connects.load(Ordering::SeqCst), connects);
    assert_eq!(scene.service.kernel.quota().usage().live_bytes, 7);
    scene
        .f
        .workbench
        .release_session_reference(&attachment.session_handle, SessionReferenceKind::File)
        .unwrap();
    copy::wait_quota(&scene.service, 0).await;
    scene.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn open_copy_without_a_source_release_ack_keeps_quota_until_epoch_end() {
    use super::super::captured_open::tests as copy;
    let scene = CopyFixture::new().await;
    let (attachment, _) = copy::run(scene.f.workbench.clone(), scene.job())
        .await
        .unwrap();
    scene.service.refuse_release_for_test();
    scene
        .f
        .workbench
        .release_session_reference(
            &attachment.session_handle,
            crate::host::SessionReferenceKind::File,
        )
        .unwrap();
    tokio::time::sleep(crate::workspace_browser::policy::captured_copy::PROGRESS_INTERVAL).await;
    copy::assert_release_retry_backoff_is_bounded(&scene.service);
    assert_eq!(scene.service.kernel.quota().usage().live_bytes, 7);
    scene.worker.abort();
    copy::wait_quota(&scene.service, 0).await;
    scene.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn open_copy_worker_failure_returns_quota_only_after_releasing_the_open_owner() {
    use super::super::captured_open::tests as copy;
    use crate::host::{PrivateFormatPayload, tests as host};
    use prisena_format_plugin_contract::grpc_wire::JobState;
    let scene = CopyFixture::new().await;
    let id = scene
        .f
        .workbench
        .run_open_copy(
            scene.job(),
            "lifecycle.open".into(),
            PrivateFormatPayload::new(b"fail-copy".to_vec()).unwrap(),
            host::frozen_policy(),
        )
        .await
        .unwrap();
    let workbench = scene.f.workbench.clone();
    tokio::task::spawn_blocking(move || {
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        loop {
            let snapshot = workbench.poll_job(&id).unwrap().unwrap();
            if snapshot.state == JobState::Failed as i32 {
                assert_eq!(
                    snapshot.failure.unwrap().code.as_deref(),
                    Some("parquetCaptureFailed")
                );
                break;
            }
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(1));
        }
        let binding = workbench.job_worker(&id).unwrap();
        assert_eq!(workbench.forget_settled_jobs(&binding).unwrap(), 1);
    })
    .await
    .unwrap();
    copy::wait_quota(&scene.service, 0).await;
    assert_eq!(scene.f.workbench.ownership_snapshot().sessions, 0);
    scene.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn open_copy_release_ack_waits_until_host_delivery_has_finished() {
    use super::super::captured_open::tests as copy;
    let scene = CopyFixture::new().await;
    let (attachment, _) = copy::run(scene.f.workbench.clone(), scene.job())
        .await
        .unwrap();
    let held =
        crate::host::tests::copy_hold_for_test(&scene.f.workbench, &attachment.session_handle);
    let (entered_tx, entered_rx) = tokio::sync::oneshot::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    let staging = tokio::task::spawn_blocking(move || {
        let _delivery = held.delivery_lock();
        entered_tx.send(()).unwrap();
        release_rx.recv().unwrap();
    });
    entered_rx.await.unwrap();
    scene
        .f
        .workbench
        .release_session_reference(
            &attachment.session_handle,
            crate::host::SessionReferenceKind::File,
        )
        .unwrap();
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert_eq!(scene.service.kernel.quota().usage().live_bytes, 7);
    release_tx.send(()).unwrap();
    staging.await.unwrap();
    copy::wait_quota(&scene.service, 0).await;
    scene.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn open_copy_revalidates_stale_authority_before_reserving_or_unlocking() {
    let scene = CopyFixture::new().await;
    let before = scene.f.server.connects.load(Ordering::SeqCst);
    {
        let mut authority = scene.f.registry.authority.lock().unwrap();
        let snapshot = authority.snapshot();
        authority
            .apply(ConnectionChangeIntent::DeleteConnection {
                expected_document_revision: snapshot.document_revision,
                connection_id: scene.f.connection_id.clone(),
                expected_connection_revision: snapshot.connections[0].connection_revision.clone(),
            })
            .unwrap();
    }
    let error = scene
        .f
        .workbench
        .reserve_open_copy(
            "lifecycle.open",
            &crate::host::FormatJobTarget::Opening {
                open_request_id: "copy-case".into(),
            },
            Arc::new(|_| true),
        )
        .err()
        .unwrap();
    assert_eq!(error.operation_failure.unwrap().code, "revoked");
    assert_eq!(
        scene.service.kernel.quota().usage(),
        crate::captured_copy::QuotaUsage::default()
    );
    assert_eq!(scene.f.server.connects.load(Ordering::SeqCst), before);
    scene.close().await;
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

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn repair_p1_published_copy_jobs_survive_connection_changes() {
    use super::super::captured_open::tests as copy;
    use crate::host::tests as host;
    for action in [
        "edit",
        "delete",
        "revoke",
        "forget-mount",
        "pending-host-key",
    ] {
        let scene = CopyFixture::new().await;
        let (attachment, _) = copy::run(scene.f.workbench.clone(), scene.job())
            .await
            .unwrap();
        match action {
            "edit" => edit_copy_connection(scene.f.registry.authority.clone()).await,
            "delete" | "forget-mount" => {
                let mut authority = scene.f.registry.authority.lock().unwrap();
                let snapshot = authority.snapshot();
                let intent = if action == "delete" {
                    ConnectionChangeIntent::DeleteConnection {
                        expected_document_revision: snapshot.document_revision,
                        connection_id: scene.f.connection_id.clone(),
                        expected_connection_revision: snapshot.connections[0]
                            .connection_revision
                            .clone(),
                    }
                } else {
                    ConnectionChangeIntent::ForgetMountedRoot {
                        expected_document_revision: snapshot.document_revision,
                        mount_id: scene.f.mount_id.clone(),
                    }
                };
                authority.apply(intent).unwrap();
            }
            "revoke" => {
                scene
                    .f
                    .workbench
                    .revoke_connection_revision(
                        &scene
                            .f
                            .registry
                            .authority
                            .lock()
                            .unwrap()
                            .snapshot()
                            .connections[0]
                            .connection_revision,
                    )
                    .unwrap();
            }
            "pending-host-key" => {
                scene.f.server.rotate(9);
                let (_, events) = scene.f.gesture().await;
                scene
                    .f
                    .pump_until(&events, paused_with(BrowserErrorCode::TrustChanged))
                    .await;
                assert!(scene.f.observation().is_some());
            }
            _ => unreachable!(),
        }
        let wb = scene.f.workbench.clone();
        let session = attachment.session_handle.clone();
        tokio::task::spawn_blocking(move || host::assert_copy_session_reads(&wb, &session))
            .await
            .unwrap();
        let wb = scene.f.workbench.clone();
        let session = attachment.session_handle;
        let again = tokio::task::spawn_blocking(move || {
            wb.reopen_session_source(&session, "copy-again-refused", None)
        })
        .await
        .unwrap();
        assert!(
            again.is_err(),
            "Copy Again accepted stale authority after {action}"
        );
        if action == "pending-host-key" {
            assert_eq!(
                again.unwrap_err().operation_failure.unwrap().code,
                "trustChanged"
            );
        }
        scene.close().await;
    }
}

async fn edit_copy_connection(
    registry: Arc<Mutex<crate::connection_registry::ConnectionAuthority>>,
) {
    tokio::task::spawn_blocking(move || {
        use crate::connection_registry::{
            NativeSftpCredential, NativeStaticCredentialPresenter,
            NativeStaticCredentialPromptOutcome,
        };
        let mut authority = registry.lock().unwrap();
        let snapshot = authority.snapshot();
        let credential =
            NativeSftpCredential::password(zeroize::Zeroizing::new("next-fixture-password".into()))
                .unwrap();
        tokio::runtime::Handle::current()
            .block_on(
                authority.apply_with_native_static_handoff(
                    ConnectionChangeIntent::ReplaceSftpConnectionAccess {
                        expected_document_revision: snapshot.document_revision,
                        connection_id: snapshot.connections[0].connection_id.clone(),
                        expected_connection_revision: snapshot.connections[0]
                            .connection_revision
                            .clone(),
                        config: crate::sftp_settings::SftpConnectionSettingsV1::new(
                            "moved.example.com",
                            22,
                            "browse",
                            SftpAuthenticationMethodV1::Password,
                        )
                        .unwrap(),
                    },
                    NativeStaticCredentialPresenter::new(move || async move {
                        Ok(NativeStaticCredentialPromptOutcome::SubmittedSftp(
                            credential,
                        ))
                    }),
                ),
            )
            .unwrap();
    })
    .await
    .unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn repair_p1_published_copy_releases_browser_preparation_task() {
    use super::super::captured_open::tests as copy;
    let scene = CopyFixture::new().await;
    let (_attachment, _) = copy::run(scene.f.workbench.clone(), scene.job())
        .await
        .unwrap();
    let tasks = scene.f.browser.runtime.scheduler.usage().tasks;
    assert!(
        tasks <= scene.baseline_tasks,
        "live copy retained preparation task: {tasks} > {}",
        scene.baseline_tasks
    );
    scene.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_copy_sessions_do_not_exhaust_browser_preparation_tasks() {
    use super::super::captured_open::tests as copy;
    let scene = CopyFixture::new().await;
    let (first, _) = copy::run(scene.f.workbench.clone(), scene.job())
        .await
        .unwrap();
    let mut sessions = vec![first.clone()];
    for index in 1..17 {
        scene
            .f
            .clock
            .0
            .store((index + 1) * 60_001, Ordering::Release);
        let id = format!("copy-many-{index}");
        let wb = scene.f.workbench.clone();
        let old = first.session_handle.clone();
        let next = id.clone();
        tokio::task::spawn_blocking(move || wb.reopen_session_source(&old, &next, None))
            .await
            .unwrap()
            .unwrap();
        let job = scene
            .f
            .workbench
            .reserve_open_copy(
                "lifecycle.open",
                &crate::host::FormatJobTarget::Opening {
                    open_request_id: id,
                },
                Arc::new(|_| true),
            )
            .unwrap();
        let (attachment, _) = copy::run(scene.f.workbench.clone(), job).await.unwrap();
        sessions.push(attachment);
        assert!(scene.f.browser.runtime.scheduler.usage().tasks <= scene.baseline_tasks);
    }
    let (_, events) = scene.f.gesture().await;
    scene.f.pump_until(&events, listed).await;
    for attachment in sessions {
        scene
            .f
            .workbench
            .release_session_reference(
                &attachment.session_handle,
                crate::host::SessionReferenceKind::File,
            )
            .unwrap();
    }
    copy::wait_quota(&scene.service, 0).await;
    scene.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn copy_again_after_remount_queues_on_the_current_drivers_browser_pool() {
    use super::super::captured_open::tests as copy;
    let scene = CopyFixture::new().await;
    let (first, _) = copy::run(scene.f.workbench.clone(), scene.job())
        .await
        .unwrap();
    scene.f.browser.remove_root(&scene.f.root_id);
    assert!(
        scene
            .f
            .workbench
            .reopen_session_source(&first.session_handle, "copy-without-root", None)
            .is_err()
    );
    scene.f.prepare(true).await.unwrap();
    let current = {
        let state = scene.f.browser.state.lock().unwrap();
        let Engine::SftpScripted(core) = state.engine.as_ref().unwrap() else {
            panic!("SFTP fixture")
        };
        core.driver().driver.clone()
    };
    assert!(!Arc::ptr_eq(&current, &scene.driver));
    let stop = current.new_stop_handle(OperationId(8_001));
    let deadline =
        crate::workspace_browser::policy::after(scene.f.clock.now(), Duration::from_secs(60));
    let browsing_one = current.capture_permit(&stop, deadline).await.unwrap();
    let browsing_two = current.capture_permit(&stop, deadline).await.unwrap();
    let wb = scene.f.workbench.clone();
    let old = first.session_handle;
    tokio::task::spawn_blocking(move || wb.reopen_session_source(&old, "copy-remounted", None))
        .await
        .unwrap()
        .unwrap();
    let job = scene
        .f
        .workbench
        .reserve_open_copy(
            "lifecycle.open",
            &crate::host::FormatJobTarget::Opening {
                open_request_id: "copy-remounted".into(),
            },
            Arc::new(|_| true),
        )
        .unwrap();
    let connects = scene.f.server.connects.load(Ordering::SeqCst);
    let wb = scene.f.workbench.clone();
    let mut running = tokio::spawn(async move { copy::run(wb, job).await });
    assert!(
        tokio::time::timeout(Duration::from_millis(30), &mut running)
            .await
            .is_err()
    );
    assert_eq!(
        scene.f.server.connects.load(Ordering::SeqCst),
        connects,
        "Copy Again must queue behind current browsing permits"
    );
    assert_eq!(current.capture_available_permits(), 0);
    drop(browsing_one);
    running.await.unwrap().unwrap();
    assert_eq!(current.capture_available_permits(), 1);
    drop(browsing_two);
    assert_eq!(current.capture_available_permits(), 2);
    scene.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_window_closed_between_copy_reservation_and_install_refuses_and_unwinds() {
    let scene = CopyFixture::new().await;
    let error = crate::host::tests::reserve_copy_during_close(&scene.f.workbench)
        .err()
        .unwrap();
    assert_eq!(error.operation_failure.unwrap().code, "canceled");
    assert_eq!(
        scene.service.kernel.quota().usage(),
        crate::captured_copy::QuotaUsage::default()
    );
    assert_eq!(
        scene.f.workbench.ownership_snapshot().prepared_submissions,
        0
    );
    scene
        .f
        .workbench
        .close_pending_opening("copy-case")
        .unwrap();
    scene.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_prepared_copy_accept_refuses_a_revoked_revision_before_browser_staleness() {
    let scene = CopyFixture::new().await;
    let source = scene
        .f
        .browser
        .prepare_open(&scene.f.browser.document(), &scene.selection)
        .unwrap();
    let prepared = crate::host::tests::prepare_browser_copy_for_test(
        &scene.f.workbench,
        source,
        "copy-revoked-accept",
        &scene.f.registry,
        super::super::captured_open::tests::probe(scene.f.registry.authority.clone()),
    )
    .await
    .unwrap();
    let revision = scene
        .f
        .registry
        .authority
        .lock()
        .unwrap()
        .snapshot()
        .connections[0]
        .connection_revision
        .clone();
    scene
        .f
        .workbench
        .revoke_connection_revision(&revision)
        .unwrap();
    scene.f.browser.revoke_revision(&revision);
    let error = scene
        .f
        .workbench
        .accept_browser_copy_source(prepared)
        .unwrap_err();
    assert_eq!(error.operation_failure.unwrap().code, "revoked");
    scene.close().await;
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
