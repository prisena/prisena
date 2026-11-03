//! Loopback HTTP + the real Driver/core. Synthetic S3 service declarations
//! prove protocol/design behavior, never an AWS or native application cohort.
use super::*;
use crate::workspace_browser::browser::{Command, RootRegistration, StorageBrowser};
use crate::workspace_browser::policy::Policy;
use std::time::Instant;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::Notify;

mod layout;
/// WP-P production-Slice reach and scaling measurements (ignored).
mod wpp_core;

#[derive(Default)]
struct Clock(AtomicU64);
impl BrowserClock for Clock {
    fn now(&self) -> Tick {
        Tick(self.0.load(Ordering::Acquire))
    }
}

#[derive(Default)]
struct Reply {
    status: u16,
    retry_after: Option<&'static str>,
    body: Option<Vec<u8>>,
    hold: Option<Arc<Notify>>,
    length: Option<usize>,
    chunked: bool,
}
struct Server {
    url: url::Url,
    replies: Arc<Mutex<VecDeque<Reply>>>,
    requests: Arc<Mutex<Vec<(url::Url, Instant)>>>,
    task: tokio::task::JoinHandle<()>,
}
impl Server {
    async fn new(keys: usize, replies: Vec<Reply>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url: url::Url = format!("http://{}/", listener.local_addr().unwrap())
            .parse()
            .unwrap();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let script = Arc::new(Mutex::new(VecDeque::from(replies)));
        let seen = requests.clone();
        let responses = script.clone();
        let task = tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let seen = seen.clone();
                let responses = responses.clone();
                tokio::spawn(async move {
                    let mut request = Vec::new();
                    let mut byte = [0];
                    while !request.ends_with(b"\r\n\r\n") {
                        if socket.read(&mut byte).await.unwrap_or(0) == 0 {
                            return;
                        }
                        assert!(request.len() < 16 * 1024);
                        request.push(byte[0]);
                    }
                    let text = String::from_utf8(request).unwrap();
                    let target = text.split_whitespace().nth(1).unwrap();
                    let target: url::Url = format!("http://fixture{target}").parse().unwrap();
                    seen.lock().unwrap().push((target.clone(), Instant::now()));
                    let reply = responses.lock().unwrap().pop_front().unwrap_or_default();
                    if let Some(hold) = &reply.hold {
                        hold.notified().await;
                    }
                    let query: HashMap<_, _> = target.query_pairs().into_owned().collect();
                    let start = query
                        .get("continuation-token")
                        .and_then(|v| v.strip_prefix("offset-"))
                        .and_then(|v| v.parse().ok())
                        .or_else(|| {
                            query
                                .get("start-after")
                                .and_then(|v| v.rsplit('k').next())
                                .and_then(|v| v.parse::<usize>().ok())
                                .map(|v| v + 1)
                        })
                        .unwrap_or(0);
                    let count = query.get("max-keys").unwrap().parse::<usize>().unwrap();
                    assert!(count <= 500);
                    let end = start.saturating_add(count).min(keys);
                    let token = (end < keys).then(|| format!("offset-{end}"));
                    let entries = (start..end)
                        .map(|i| object(&format!("tables/k{i:05}")))
                        .collect::<String>();
                    let body = reply
                        .body
                        .unwrap_or_else(|| page(&entries, token.as_deref()).into_bytes());
                    let status = if reply.status == 0 { 200 } else { reply.status };
                    let retry = reply
                        .retry_after
                        .map_or(String::new(), |v| format!("Retry-After: {v}\r\n"));
                    let framing = if reply.chunked {
                        "Transfer-Encoding: chunked".to_owned()
                    } else {
                        format!("Content-Length: {}", reply.length.unwrap_or(body.len()))
                    };
                    let header = format!(
                        "HTTP/1.1 {status} Fixture\r\n{framing}\r\n{retry}Connection: close\r\n\r\n"
                    );
                    let _ = socket.write_all(header.as_bytes()).await;
                    if reply.chunked {
                        for bytes in body.chunks(4096) {
                            if socket
                                .write_all(format!("{:x}\r\n", bytes.len()).as_bytes())
                                .await
                                .is_err()
                                || socket.write_all(bytes).await.is_err()
                                || socket.write_all(b"\r\n").await.is_err()
                            {
                                return;
                            }
                        }
                        let _ = socket.write_all(b"0\r\n\r\n").await;
                    } else {
                        let _ = socket.write_all(&body).await;
                    }
                });
            }
        });
        Self {
            url,
            requests,
            replies: script,
            task,
        }
    }
    fn count(&self) -> usize {
        self.requests.lock().unwrap().len()
    }
    async fn dispatched(&self, count: usize) {
        tokio::time::timeout(Duration::from_secs(5), async {
            while self.count() < count {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        })
        .await
        .unwrap();
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        self.task.abort();
    }
}

struct Core {
    browser: StorageBrowser<S3Driver<FakeSource>>,
    clock: Arc<Clock>,
    gates: Arc<Gates>,
    views: Vec<BrowserViewRef>,
    sequence: u64,
    statuses: HashMap<String, BrowserViewStatus>,
    coverage_events: Vec<(String, BrowserCoverage)>,
}
struct Memory(u64);
impl RetainedOwnership for Memory {
    fn live_resources(&self) -> LiveResources {
        LiveResources {
            bytes: self.0,
            ..LiveResources::default()
        }
    }
}
impl Core {
    fn new(server: &Server) -> Self {
        Self::with_acquisition(server, BrowserLeaseAcquisition::FreshPerOperation)
    }
    fn mounted(server: &Server) -> Self {
        Self::with_acquisition(server, BrowserLeaseAcquisition::MountedRootGeneration)
    }
    fn with_acquisition(server: &Server, acquisition: BrowserLeaseAcquisition) -> Self {
        Self::with_requests(server, acquisition, 1)
    }
    fn with_requests(server: &Server, acquisition: BrowserLeaseAcquisition, requests: u64) -> Self {
        Self::with_endpoint(server, acquisition, requests, EndpointKind::S3GeneralBucket)
    }
    fn with_endpoint(
        server: &Server,
        acquisition: BrowserLeaseAcquisition,
        requests: u64,
        endpoint: EndpointKind,
    ) -> Self {
        let mut common = BrowserPolicy::proposed_v1(PolicyEpoch(1));
        let PolicyValue::Decided(slice) = &mut common.slice else {
            unreachable!()
        };
        // Finite fixture setup: leave the forward Pass at its first checkpoint.
        // Refresh itself uses the unmodified production one-request conversion.
        slice.logical_requests = requests;
        let policy = Policy::resolve(&common).unwrap();
        let gates = Arc::new(Gates::default());
        gates.mixed_modes.store(
            acquisition == BrowserLeaseAcquisition::MountedRootGeneration,
            Ordering::Release,
        );
        let clock = Arc::new(Clock(AtomicU64::new(1)));
        let authorize = gates.clone();
        let complete = gates.clone();
        let mut client = S3DiscoveryClient::for_browser_test(
            server.url.clone(),
            Some("warehouse"),
            "tables/",
            policy.slice.connect,
        );
        client.set_browser_test_gates(
            move || {
                if authorize.revoked.load(Ordering::Acquire) {
                    Err(crate::connection_registry::AccessLeaseError::Revoked)
                } else if authorize.expired.load(Ordering::Acquire) {
                    Err(crate::connection_registry::AccessLeaseError::Expired)
                } else {
                    Ok(())
                }
            },
            move || !complete.revoked.load(Ordering::Acquire),
        );
        let driver = S3Driver::new(
            FakeSource {
                client: Arc::new(client),
                gates: gates.clone(),
                acquisition,
                binding: binding(),
                endpoint,
            },
            NativeHttp,
            directory(),
            S3Policy::from_policy(&policy, CapabilityEpoch(1)).unwrap(),
            clock.clone(),
            // Match the native source account: the core owns operation I/O
            // permits; the Driver's separate reservation owns memory only.
            Arc::new(|bytes| Ok(Box::new(Memory(bytes)))),
        )
        .unwrap();
        let mut browser = StorageBrowser::new(Arc::new(driver), clock.clone(), common).unwrap();
        browser.register_owner(directory().owner).unwrap();
        browser
            .register_root(RootRegistration {
                window: directory().owner.window,
                root: directory().root,
                mount_epoch: directory().mount_epoch,
                locator: Vec::new(),
                binding: Some(binding()),
                acquisition,
                calibration: BrowserCalibrationMode::BudgetedWhileActivated,
                activated: true,
            })
            .unwrap();
        Self {
            browser,
            gates,
            clock,
            views: Vec::new(),
            sequence: 0,
            statuses: HashMap::new(),
            coverage_events: Vec::new(),
        }
    }
    fn observe(&mut self, interest: BrowserInterest) -> BrowserViewRef {
        self.observe_rows(interest, 50)
    }
    fn observe_rows(&mut self, interest: BrowserInterest, rows: u32) -> BrowserViewRef {
        self.sequence += 1;
        let receipt = self.browser.command(
            &directory().owner,
            Command::Observe(Box::new(BrowserObserveRequest {
                request_sequence: self.sequence,
                existing: None,
                root: directory().root,
                directory: BrowserDirectoryRef::Root,
                interest,
                activation: BrowserActivationIntent::PreserveActivation,
                query: request(1, BrowserLeaseAcquisition::FreshPerOperation).query,
                freshness: BrowserFreshnessDemand::CachedAllowed,
                window_rows: rows,
                pins: BrowserPins {
                    focus: None,
                    selected: Vec::new(),
                    expanded: Vec::new(),
                    range: None,
                },
            })),
        );
        let BrowserCommandReceipt::Sequenced {
            outcome: BrowserReceiptOutcome::Observed { view },
            ..
        } = receipt
        else {
            panic!("observe: {receipt:?}")
        };
        self.views.push(view.clone());
        view
    }
    async fn next_window(&mut self, view: &BrowserViewRef) {
        let cursor = self.statuses[&view.lease.0]
            .navigation
            .next
            .clone()
            .expect("Next remains available");
        self.sequence += 1;
        let receipt = self.browser.command(
            &directory().owner,
            Command::Advance(BrowserAdvanceRequest {
                request_sequence: self.sequence,
                view: view.clone(),
                intent: BrowserAdvanceIntent::Next { cursor },
            }),
        );
        assert!(
            matches!(
                receipt,
                BrowserCommandReceipt::Sequenced {
                    outcome: BrowserReceiptOutcome::Advanced { .. },
                    ..
                }
            ),
            "{receipt:?}"
        );
        self.idle().await;
    }
    fn turn(&mut self) {
        self.browser.poll().unwrap();
        for view in self.views.clone() {
            while let Some(event) = self.browser.next_event(&directory().owner, &view).unwrap() {
                let (status, ack) = match event.body {
                    BrowserEventBody::Snapshot {
                        snapshot: BrowserSnapshot::Complete { window },
                    } => (Some(window.status), true),
                    BrowserEventBody::Snapshot {
                        snapshot: BrowserSnapshot::Begin { status, .. },
                    } => (Some(status), false),
                    BrowserEventBody::Snapshot {
                        snapshot: BrowserSnapshot::End { .. },
                    } => (None, true),
                    BrowserEventBody::Patch { patch } => (Some(patch.status), true),
                    BrowserEventBody::Status { status } => {
                        let ack = status.committed_view.is_some();
                        (Some(status.state), ack)
                    }
                    _ => (None, false),
                };
                if let Some(status) = status {
                    self.coverage_events
                        .push((event.lease.0.clone(), status.coverage.clone()));
                    self.statuses.insert(event.lease.0.clone(), status);
                }
                if ack {
                    self.sequence += 1;
                    self.browser.command(
                        &directory().owner,
                        Command::Ack(BrowserAckRequest {
                            request_sequence: self.sequence,
                            view: BrowserViewRef {
                                lease: event.lease,
                                epoch: event.epoch,
                            },
                            sequence: event.sequence,
                        }),
                    );
                }
            }
        }
    }
    async fn idle(&mut self) {
        tokio::time::timeout(Duration::from_secs(10), async {
            let mut idle = 0;
            loop {
                self.turn();
                if self.browser.stats().running == 0 {
                    idle += 1;
                } else {
                    idle = 0;
                }
                if idle >= 3 {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        })
        .await
        .unwrap();
    }
    fn time(&self, tick: u64) {
        self.clock.0.store(tick, Ordering::Release);
    }
    /// Event-driven test pump: source time advances only through `time`.
    /// The timeout is a hang guard, not a scheduling sleep or admission clock.
    async fn idle_notified(&mut self, wake: &Notify) {
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                self.turn();
                if self.browser.stats().running == 0
                    && self
                        .browser
                        .next_deadline()
                        .is_none_or(|due| due > self.clock.now())
                {
                    self.turn(); // collect owners released by terminal retirement
                    return;
                }
                wake.notified().await;
            }
        })
        .await
        .expect("notification-driven core settles");
    }
    fn paused(&self, view: &BrowserViewRef) -> Option<BrowserErrorCode> {
        match &self.statuses[&view.lease.0].freshness.state {
            BrowserFreshnessState::Paused { issue } => Some(issue.code),
            _ => None,
        }
    }
}

async fn compatible_refresh_fixture() -> (Server, Core, Arc<Notify>, BrowserViewRef) {
    let server = Server::new(750, vec![]).await;
    let mut core = Core::with_endpoint(
        &server,
        BrowserLeaseAcquisition::FreshPerOperation,
        4,
        EndpointKind::S3Compatible,
    );
    let wake = Arc::new(Notify::new());
    core.browser.set_wake(wake.clone());
    let view = core.observe(BrowserInterest::VisibleDirectory);
    core.idle_notified(&wake).await;
    assert_eq!(server.count(), 2);
    assert!(matches!(
        core.statuses[&view.lease.0].coverage.traversal,
        BrowserTraversal::CompletedTraversal { .. }
    ));
    (server, core, wake, view)
}

#[tokio::test]
async fn psa_round2_compatible_window_budget_is_not_a_pause() {
    let (server, mut core, wake, view) = compatible_refresh_fixture().await;
    let forward = core.statuses[&view.lease.0].coverage.clone();
    core.time(30_001);
    core.idle_notified(&wake).await;
    assert_eq!(server.count(), 3, "refresh observes one bounded page");
    assert_eq!(
        core.paused(&view),
        None,
        "a truncated compatible refresh is bounded observation"
    );
    assert_eq!(core.statuses[&view.lease.0].coverage, forward);
    assert_eq!(
        core.browser.next_deadline(),
        Some(Tick(60_001)),
        "keep the 30 s cadence"
    );
}

#[tokio::test]
async fn psa_round2_compatible_shared_rate_refusal_still_pauses() {
    use crate::workspace_browser::scheduler::Account;
    let (server, mut core, wake, view) = compatible_refresh_fixture().await;
    core.time(30_001);
    let bound = core
        .browser
        .view(&directory().owner, &view)
        .unwrap()
        .0
        .directory
        .clone();
    let account = Account::observation(&bound, Some(&binding()));
    let cap = core
        .browser
        .scheduler
        .requests_per_interval(&account, BrowserInterest::VisibleDirectory);
    // Leave exactly one debit for refresh acquisition. The actual LIST then
    // reaches authority's SharedRate refusal, rather than the one-page budget.
    for _ in 0..cap - 1 {
        core.browser
            .scheduler
            .admit_rate(
                &account,
                BrowserInterest::VisibleDirectory,
                false,
                core.clock.now(),
            )
            .unwrap();
    }
    core.idle_notified(&wake).await;
    assert_eq!(server.count(), 2, "shared rate refuses before another LIST");
    assert_eq!(core.paused(&view), Some(BrowserErrorCode::Limit));
    assert_eq!(core.browser.next_deadline(), Some(Tick(60_001)));
}

#[tokio::test]
async fn wp9_refresh_uses_the_current_window_and_preserves_forward_enumeration() {
    let server = Server::new(50_000, vec![]).await;
    let mut core = Core::new(&server);
    let view = core.observe(BrowserInterest::VisibleDirectory);
    core.idle().await;
    let pass = core
        .browser
        .view(&directory().owner, &view)
        .unwrap()
        .1
        .pass
        .as_ref()
        .unwrap()
        .id;
    let initial = server.count();
    assert_eq!(initial, 1);
    assert_eq!(
        core.browser
            .view(&directory().owner, &view)
            .unwrap()
            .0
            .rows
            .len(),
        500
    );
    // Move to the second retained window through the actual native UI cursor.
    let cursor = core.statuses[&view.lease.0]
        .navigation
        .next
        .clone()
        .unwrap();
    core.sequence += 1;
    core.browser.command(
        &directory().owner,
        Command::Advance(BrowserAdvanceRequest {
            request_sequence: core.sequence,
            view: view.clone(),
            intent: BrowserAdvanceIntent::Next { cursor },
        }),
    );
    core.time(60_001);
    core.idle().await;
    assert_eq!(server.count() - initial, 1);
    {
        let requests = server.requests.lock().unwrap();
        let last: HashMap<_, _> = requests
            .last()
            .unwrap()
            .0
            .query_pairs()
            .into_owned()
            .collect();
        assert_eq!(last.get("start-after").unwrap(), "tables/k00049");
        assert!(!last.contains_key("continuation-token"));
    }
    let (_, reconcile, _) = core.browser.view(&directory().owner, &view).unwrap();
    assert_eq!(reconcile.pass.as_ref().unwrap().id, pass);
    assert!(core.paused(&view).is_none(), "{:?}", core.statuses);
    assert!(matches!(
        core.statuses[&view.lease.0]
            .freshness
            .last_calibration
            .as_ref()
            .unwrap()
            .scope,
        BrowserCoverageScope::KeyRange { .. }
    ));
    // Ten cached UI windows then advance the original checkpoint, not the
    // refresh range's last key. No refresh token is substituted for it.
    for _ in 0..9 {
        let cursor = core.statuses[&view.lease.0]
            .navigation
            .next
            .clone()
            .unwrap();
        core.sequence += 1;
        core.browser.command(
            &directory().owner,
            Command::Advance(BrowserAdvanceRequest {
                request_sequence: core.sequence,
                view: view.clone(),
                intent: BrowserAdvanceIntent::Next { cursor },
            }),
        );
        core.idle().await;
    }
    assert!(server.requests.lock().unwrap().iter().any(|(url, _)| {
        url.query_pairs()
            .any(|(key, value)| key == "continuation-token" && value == "offset-500")
    }));
}

#[tokio::test]
async fn wp9_b11_lock_only_stops_new_acquisition_and_unlock_hint_resumes() {
    let hold = Arc::new(Notify::new());
    let server = Server::new(
        1000,
        vec![Reply {
            hold: Some(hold.clone()),
            ..Reply::default()
        }],
    )
    .await;
    let fixture = native::AccessFixture::new(Some(server.url.clone()), "warehouse").await;
    let driver = S3Driver::new(
        fixture.source(BrowserLeaseAcquisition::FreshPerOperation),
        NativeHttp,
        directory(),
        policy(),
        Arc::new(|| Tick(1)),
        Arc::new(|n| Ok(Box::new(Reserved(n)))),
    )
    .unwrap();
    let stop = driver.new_stop_handle(OperationId(1));
    let prepared = driver
        .prepare(request(1, driver.lease_acquisition()), stop.clone())
        .await
        .unwrap()
        .into_operation()
        .unwrap();
    let mut operation = driver
        .begin(
            prepared,
            NamespaceWork::Enumerate(EnumerationStart::Beginning),
            stop,
            Arc::new(FakeAuthority::new(Arc::new(AtomicU64::new(1)))),
        )
        .unwrap();
    let task = tokio::spawn(async move {
        let step = operation.next(demand()).await;
        (operation, step)
    });
    server.dispatched(1).await;
    fixture.locked.store(true, Ordering::Release);
    hold.notify_one();
    let (mut operation, step) = task.await.unwrap();
    assert!(matches!(step, DriverStep::Batch(_)));
    assert!(
        matches!(operation.next(demand()).await, DriverStep::Batch(_)),
        "an issued operation keeps its lease"
    );
    let result = driver
        .prepare(
            request(2, driver.lease_acquisition()),
            driver.new_stop_handle(OperationId(2)),
        )
        .await
        .err()
        .unwrap();
    assert_eq!(result.failure.code, BrowserErrorCode::CredentialUnavailable);
    operation
        .finish(FinishReason::Stopped(StopReason::Cancelled))
        .await;
    fixture.locked.store(false, Ordering::Release);
    assert!(
        driver
            .prepare(
                request(3, driver.lease_acquisition()),
                driver.new_stop_handle(OperationId(3))
            )
            .await
            .is_ok()
    );

    let mut core = Core::new(&server);
    let view = core.observe(BrowserInterest::VisibleDirectory);
    core.idle().await;
    core.gates.locked.store(true, Ordering::Release);
    core.browser.credentials_locked();
    core.idle().await;
    assert_eq!(
        core.paused(&view),
        Some(BrowserErrorCode::CredentialUnavailable)
    );
    core.time(60_001);
    core.idle().await;
    assert_eq!(
        core.paused(&view),
        Some(BrowserErrorCode::CredentialUnavailable)
    );
    assert_eq!(
        core.statuses[&view.lease.0].freshness.lease_acquisition,
        BrowserLeaseAcquisition::FreshPerOperation
    );
    let count = server.count();
    core.gates.locked.store(false, Ordering::Release);
    core.browser.credentials_available();
    core.idle().await;
    assert_eq!(server.count(), count + 1);
}

#[tokio::test]
async fn wp9_b11_generation_expiry_keeps_a_dispatched_result_but_fences_the_next_attempt() {
    let hold = Arc::new(Notify::new());
    let server = Server::new(
        1000,
        vec![Reply {
            hold: Some(hold.clone()),
            ..Reply::default()
        }],
    )
    .await;
    let mut core = Core::new(&server);
    core.gates.generation_expires.store(1000, Ordering::Release);
    let view = core.observe(BrowserInterest::VisibleDirectory);
    core.turn();
    server.dispatched(1).await;
    core.time(1001);
    core.gates.expired.store(true, Ordering::Release);
    hold.notify_one();
    core.idle().await;
    assert_eq!(
        core.browser
            .view(&directory().owner, &view)
            .unwrap()
            .0
            .rows
            .len(),
        500
    );
    assert_eq!(server.count(), 1);
    // An explicit next operation cannot authorize another dispatch with this
    // expired source; no retroactive denial of the first batch is inferred.
    core.time(60_001);
    core.idle().await;
    assert_eq!(server.count(), 1);
    assert_eq!(core.paused(&view), Some(BrowserErrorCode::Expired));
}

#[tokio::test]
async fn wp9_stale_lock_hint_recovers_from_native_source_without_an_unlock_notification() {
    let server = Server::new(1000, vec![]).await;
    let mut core = Core::new(&server);
    let view = core.observe(BrowserInterest::VisibleDirectory);
    core.idle().await;
    core.browser.credentials_locked();
    core.idle().await;
    assert_eq!(
        core.paused(&view),
        Some(BrowserErrorCode::CredentialUnavailable)
    );
    // The actual source is already unlocked. A delayed lock hint must not
    // latch a native gate that forever prevents the fallback resolution.
    core.time(60_001);
    core.idle().await;
    assert_eq!(server.count(), 2);
    assert_eq!(core.paused(&view), None);
}

#[tokio::test]
async fn wp9_b15_permission_recovery_without_a_notification_is_budgeted() {
    let server = Server::new(
        1000,
        vec![Reply {
            status: 403,
            body: Some(Vec::new()),
            ..Reply::default()
        }],
    )
    .await;
    let mut core = Core::new(&server);
    let view = core.observe(BrowserInterest::VisibleDirectory);
    core.idle().await;
    assert_eq!(core.paused(&view), Some(BrowserErrorCode::PermissionDenied));
    core.time(299_999);
    core.idle().await;
    assert_eq!(server.count(), 1);
    core.time(300_001);
    core.idle().await;
    assert_eq!(server.count(), 2);
    assert_eq!(core.paused(&view), None);
}

#[tokio::test]
async fn wp9_b24_revoke_after_real_http_dispatch_refuses_late_commit() {
    let hold = Arc::new(Notify::new());
    let server = Server::new(
        1000,
        vec![Reply {
            hold: Some(hold.clone()),
            ..Reply::default()
        }],
    )
    .await;
    let mut core = Core::new(&server);
    let view = core.observe(BrowserInterest::VisibleDirectory);
    core.turn();
    server.dispatched(1).await;
    core.browser.revoke(&binding());
    core.gates.revoked.store(true, Ordering::Release);
    hold.notify_one();
    core.idle().await;
    assert!(
        core.browser
            .view(&directory().owner, &view)
            .unwrap()
            .0
            .rows
            .is_empty()
    );
    assert_eq!(server.count(), 1);
    assert!(core.browser.total_cost.late_bytes > 0);
}

async fn original_binding_during_http(revoke: bool) -> DriverStep {
    let hold = Arc::new(Notify::new());
    let server = Server::new(
        1,
        vec![Reply {
            hold: Some(hold.clone()),
            ..Reply::default()
        }],
    )
    .await;
    let fixture = native::AccessFixture::new(Some(server.url.clone()), "warehouse").await;
    let driver = S3Driver::new(
        fixture.source(BrowserLeaseAcquisition::FreshPerOperation),
        NativeHttp,
        directory(),
        policy(),
        Arc::new(|| Tick(1)),
        Arc::new(|n| Ok(Box::new(Reserved(n)))),
    )
    .unwrap();
    let stop = driver.new_stop_handle(OperationId(1));
    let prepared = driver
        .prepare(request(1, driver.lease_acquisition()), stop.clone())
        .await
        .unwrap()
        .into_operation()
        .unwrap();
    let mut operation = driver
        .begin(
            prepared,
            NamespaceWork::Enumerate(EnumerationStart::Beginning),
            stop,
            Arc::new(FakeAuthority::new(Arc::new(AtomicU64::new(1)))),
        )
        .unwrap();
    let task = tokio::spawn(async move {
        let step = operation.next(demand()).await;
        (operation, step)
    });
    server.dispatched(1).await;
    if revoke {
        fixture.revoke_original();
    } else {
        fixture.edit_original();
    }
    hold.notify_one();
    let (operation, step) = task.await.unwrap();
    assert_eq!(server.count(), 1);
    operation
        .finish(FinishReason::Stopped(StopReason::Cancelled))
        .await;
    step
}

#[tokio::test]
async fn wp9_b24_real_access_revoke_refuses_dispatched_http_result() {
    assert!(matches!(
        original_binding_during_http(true).await,
        DriverStep::Failed(BrowserFailure {
            code: BrowserErrorCode::Revoked,
            ..
        })
    ));
}

#[tokio::test]
async fn wp9_b24_edit_alone_keeps_the_dispatched_original_binding_valid() {
    assert!(matches!(
        original_binding_during_http(false).await,
        DriverStep::Batch(_)
    ));
}

#[tokio::test]
async fn wp9_b15_authentication_pause_does_not_claim_automatic_recovery() {
    let server = Server::new(
        1,
        vec![Reply {
            status: 401,
            body: Some(Vec::new()),
            ..Reply::default()
        }],
    )
    .await;
    let mut core = Core::new(&server);
    let view = core.observe(BrowserInterest::VisibleDirectory);
    core.idle().await;
    core.time(3_600_001);
    core.idle().await;
    assert_eq!(server.count(), 1);
    assert_eq!(core.paused(&view), Some(BrowserErrorCode::Unauthorized));
    assert_ne!(
        BrowserErrorCode::Unauthorized.recovery(),
        BrowserRecovery::BoundedBackoff
    );
}

#[tokio::test]
async fn wp9_chunked_error_body_stops_at_input_budget_and_charges_delivered_bytes() {
    let server = Server::new(
        1,
        (0..3)
            .map(|_| Reply {
                status: 503,
                retry_after: Some("0"),
                body: Some(vec![b'x'; 1024 * 1024 + 1]),
                chunked: true,
                ..Reply::default()
            })
            .collect(),
    )
    .await;
    let fixture = native::AccessFixture::new(Some(server.url.clone()), "warehouse").await;
    let driver = S3Driver::new(
        fixture.source(BrowserLeaseAcquisition::FreshPerOperation),
        NativeHttp,
        directory(),
        policy(),
        Arc::new(|| Tick(1)),
        Arc::new(|n| Ok(Box::new(Reserved(n)))),
    )
    .unwrap();
    let stop = driver.new_stop_handle(OperationId(1));
    let prepared = driver
        .prepare(request(1, driver.lease_acquisition()), stop.clone())
        .await
        .unwrap()
        .into_operation()
        .unwrap();
    let mut operation = driver
        .begin(
            prepared,
            NamespaceWork::Enumerate(EnumerationStart::Beginning),
            stop,
            Arc::new(FakeAuthority::new(Arc::new(AtomicU64::new(1)))),
        )
        .unwrap();
    assert!(matches!(
        operation.next(demand()).await,
        DriverStep::Failed(BrowserFailure {
            code: BrowserErrorCode::Throttled,
            ..
        })
    ));
    assert_eq!(server.count(), 3);
    assert_eq!(operation.accounting.cost.physical_attempts, 3);
    assert!(operation.accounting.cost.source_bytes > 1024 * 1024);
    operation
        .finish(FinishReason::Stopped(StopReason::Cancelled))
        .await;
}

#[tokio::test]
async fn wp9_revocation_interrupts_retry_after_without_another_dispatch() {
    let server = Server::new(
        1,
        vec![Reply {
            status: 429,
            retry_after: Some("1"),
            body: Some(Vec::new()),
            ..Reply::default()
        }],
    )
    .await;
    let fixture = native::AccessFixture::new(Some(server.url.clone()), "warehouse").await;
    let driver = S3Driver::new(
        fixture.source(BrowserLeaseAcquisition::FreshPerOperation),
        NativeHttp,
        directory(),
        policy(),
        Arc::new(|| Tick(1)),
        Arc::new(|n| Ok(Box::new(Reserved(n)))),
    )
    .unwrap();
    let stop = driver.new_stop_handle(OperationId(1));
    let prepared = driver
        .prepare(request(1, driver.lease_acquisition()), stop.clone())
        .await
        .unwrap()
        .into_operation()
        .unwrap();
    let mut operation = driver
        .begin(
            prepared,
            NamespaceWork::Enumerate(EnumerationStart::Beginning),
            stop.clone(),
            Arc::new(FakeAuthority::new(Arc::new(AtomicU64::new(1)))),
        )
        .unwrap();
    let task = tokio::spawn(async move {
        let step = operation.next(demand()).await;
        (operation, step)
    });
    server.dispatched(1).await;
    tokio::time::sleep(Duration::from_millis(20)).await;
    stop.request_stop(StopReason::Revoked);
    let (operation, step) = tokio::time::timeout(Duration::from_millis(500), task)
        .await
        .unwrap()
        .unwrap();
    assert!(matches!(
        step,
        DriverStep::Failed(BrowserFailure {
            code: BrowserErrorCode::Revoked,
            ..
        })
    ));
    assert_eq!(server.count(), 1);
    operation
        .finish(FinishReason::Stopped(StopReason::Revoked))
        .await;
}

#[tokio::test]
async fn wp9_retry_after_and_endpoint_circuit_bound_new_work_and_probe_without_events() {
    let server = Server::new(
        1000,
        (0..3)
            .map(|_| Reply {
                status: 503,
                retry_after: Some("0"),
                body: Some(Vec::new()),
                ..Reply::default()
            })
            .collect(),
    )
    .await;
    let mut core = Core::new(&server);
    let view = core.observe(BrowserInterest::VisibleDirectory);
    core.idle().await;
    assert_eq!(server.count(), 3);
    assert_eq!(core.paused(&view), Some(BrowserErrorCode::Throttled));
    assert!(server.replies.lock().unwrap().is_empty());
    // Another lease hits the shared Driver's open circuit, before HTTP.
    core.observe(BrowserInterest::BackgroundCalibration);
    core.idle().await;
    assert_eq!(server.count(), 3);
    core.time(60_001);
    core.idle().await;
    assert!(server.count() > 3);
    assert_eq!(core.paused(&view), None);
}

#[tokio::test]
async fn wp9_retry_after_is_respected_and_capped_by_the_frozen_slice() {
    for (status, header, expected_requests) in
        [(429, "1", 2), (503, "9999999999999999999999999999", 1)]
    {
        let server = Server::new(
            1,
            vec![Reply {
                status,
                retry_after: Some(header),
                body: Some(Vec::new()),
                ..Reply::default()
            }],
        )
        .await;
        let fixture = native::AccessFixture::new(Some(server.url.clone()), "warehouse").await;
        let mut config = policy();
        config.backoff_max = Duration::from_secs(1);
        let driver = S3Driver::new(
            fixture.source(BrowserLeaseAcquisition::FreshPerOperation),
            NativeHttp,
            directory(),
            config,
            Arc::new(MonotonicBrowserClock::new()),
            Arc::new(|n| Ok(Box::new(Reserved(n)))),
        )
        .unwrap();
        let mut req = request(1, driver.lease_acquisition());
        req.reservation_deadline = Tick(u64::MAX);
        if expected_requests == 1 {
            req.limits.wall = Duration::from_millis(100);
        }
        let stop = driver.new_stop_handle(req.id);
        let prepared = driver
            .prepare(req, stop.clone())
            .await
            .unwrap()
            .into_operation()
            .unwrap();
        let mut operation = driver
            .begin(
                prepared,
                NamespaceWork::Enumerate(EnumerationStart::Beginning),
                stop,
                Arc::new(FakeAuthority::new(Arc::new(AtomicU64::new(1)))),
            )
            .unwrap();
        let step = operation.next(demand()).await;
        assert_eq!(server.count(), expected_requests);
        if expected_requests == 2 {
            assert!(matches!(step, DriverStep::Batch(_)));
            let requests = server.requests.lock().unwrap();
            assert!(requests[1].1.duration_since(requests[0].1) >= Duration::from_secs(1));
        } else {
            assert!(matches!(step, DriverStep::Failed(_)));
        }
        operation
            .finish(FinishReason::Stopped(StopReason::Cancelled))
            .await;
    }
}

#[tokio::test]
async fn wp9_b16_real_http_rejects_large_inputs_and_counts_actual_batches() {
    let invalid = format!(
        "{}{}{}",
        object(&format!("tables/{}", "x".repeat(1025))),
        object("tables/%GG"),
        object("tables/%FF")
    );
    for (body, length, expected_rows) in [
        (page(&invalid, None).into_bytes(), None, Some(1)),
        (Vec::new(), Some(MAX_RESPONSE_BYTES + 1), None),
        (vec![b'x'; 1024 * 1024 + 1], None, None),
    ] {
        let server = Server::new(
            0,
            vec![Reply {
                body: Some(body),
                length,
                ..Reply::default()
            }],
        )
        .await;
        let fixture = native::AccessFixture::new(Some(server.url.clone()), "warehouse").await;
        let driver = S3Driver::new(
            fixture.source(BrowserLeaseAcquisition::FreshPerOperation),
            NativeHttp,
            directory(),
            policy(),
            Arc::new(|| Tick(1)),
            Arc::new(|n| Ok(Box::new(Reserved(n)))),
        )
        .unwrap();
        let stop = driver.new_stop_handle(OperationId(1));
        let prepared = driver
            .prepare(request(1, driver.lease_acquisition()), stop.clone())
            .await
            .unwrap()
            .into_operation()
            .unwrap();
        let mut operation = driver
            .begin(
                prepared,
                NamespaceWork::Enumerate(EnumerationStart::Beginning),
                stop,
                Arc::new(FakeAuthority::new(Arc::new(AtomicU64::new(1)))),
            )
            .unwrap();
        let step = operation.next(demand()).await;
        if let Some(rows) = expected_rows {
            let DriverStep::Batch(batch) = step else {
                panic!("bounded raw names")
            };
            assert_eq!(batch.entries.len(), rows);
            assert_eq!(batch.entries[0].key.name.bytes(), &[0xff]);
            assert_eq!(batch.omissions.unrepresentable, 2);
        } else {
            assert!(matches!(step, DriverStep::Failed(_)));
        }
        assert_eq!(
            operation.accounting.cost.physical_attempts,
            server.count() as u64
        );
        operation
            .finish(FinishReason::Stopped(StopReason::Cancelled))
            .await;
    }
}

#[tokio::test]
#[ignore = "loopback measurement: run wp9_measure_window_refresh -- --ignored --nocapture"]
async fn wp9_measure_window_refresh_requests_scale_with_windows_not_directory_size() {
    for keys in [1000, 50_000] {
        for windows in [1, 2, 4, 6, 8] {
            let server = Server::new(keys, vec![]).await;
            let mut core = Core::mounted(&server);
            let views: Vec<_> = (0..windows)
                .map(|_| core.observe(BrowserInterest::VisibleDirectory))
                .collect();
            core.idle().await;
            assert_eq!(server.count(), windows);
            let started = Instant::now();
            let mut background = 0;
            let mut first_round = 0;
            let mut explicit = 0;
            let mut rounds = 0;
            for round in 1..=4 {
                let before = server.count();
                core.time(round * 120_000 + 1);
                core.idle().await;
                let requests = server.count() - before;
                assert!(
                    requests <= 3,
                    "background must leave one Binding acquisition slot"
                );
                background += requests;
                rounds = round;
                if round == 1 {
                    first_round = requests;
                    let acquisitions = core.gates.acquired.load(Ordering::Acquire);
                    let before_next = server.count();
                    for _ in 0..10 {
                        core.next_window(&views[0]).await;
                    }
                    explicit = server.count() - before_next;
                    assert_eq!(
                        explicit, 1,
                        "background cannot squeeze explicit Next, even above four windows"
                    );
                    assert_eq!(
                        core.gates.acquired.load(Ordering::Acquire),
                        acquisitions,
                        "Next keeps the mounted generation"
                    );
                }
                if core
                    .statuses
                    .values()
                    .all(|s| s.freshness.last_calibration.is_some())
                {
                    break;
                }
            }
            assert!(
                core.statuses
                    .values()
                    .all(|s| s.freshness.last_calibration.is_some())
            );
            assert_eq!(first_round, windows.min(3));
            assert!(
                background <= windows + 2,
                "a complete fair sweep stays linear in interested windows"
            );
            println!(
                "WP9 loopback: keys={keys}, windows={windows}, UI rows/window=50, native page=500, first-round BG={first_round}, sweep BG={background}, quota rounds={rounds}, explicit Next={explicit}, elapsed_ms={:.3}",
                started.elapsed().as_secs_f64() * 1000.0
            );
        }
    }
}

#[tokio::test]
async fn wp9_four_idle_checkpoints_leave_slots_for_visible_and_background_refresh() {
    let server = Server::new(50_000, vec![]).await;
    let mut core = Core::mounted(&server);
    for interest in [
        BrowserInterest::BackgroundCalibration,
        BrowserInterest::ExpandedDirectory,
        BrowserInterest::VisibleDirectory,
        BrowserInterest::ForegroundDirect,
    ] {
        core.observe(interest);
    }
    core.idle().await;
    assert_eq!(server.count(), 4);
    assert_eq!(
        core.browser.stats().resources.permits,
        0,
        "joined memory-only checkpoints retain no I/O permit"
    );
    core.time(120_001);
    core.idle().await;
    assert_eq!(
        server.count(),
        7,
        "background uses at most three acquisition slots per Binding minute"
    );
    core.time(240_001);
    core.idle().await;
    assert!(
        core.statuses
            .values()
            .all(|s| s.freshness.last_calibration.is_some()),
        "quota-deferred windows get a fair turn"
    );
}

#[test]
fn wp9_endpoint_health_shares_only_configuration_health_and_allows_one_probe() {
    let mut binding = binding();
    binding.connection = format!(
        "health-{}",
        crate::workspace_browser::policy::next_id().unwrap()
    );
    let policy = policy();
    let reserve: Reserve = Arc::new(|bytes| Ok(Box::new(Reserved(bytes))));
    let health = EndpointHealth::shared(&binding, policy, &reserve).unwrap();
    let previously_prepared = health.admit(OperationId(99), Tick(1)).unwrap();
    binding.endpoint = "other-mount".into();
    let peer = EndpointHealth::shared(&binding, policy, &reserve).unwrap();
    assert!(Arc::ptr_eq(&health, &peer));
    for _ in 0..3 {
        health.failed(
            &failure(BrowserErrorCode::EndpointUnavailable),
            Tick(1),
            None,
        );
    }
    assert!(peer.admit(OperationId(1), Tick(1)).is_err());
    assert!(previously_prepared.check_dispatch(Tick(60_001)).is_err());
    let probe = health.admit(OperationId(2), Tick(60_001)).unwrap();
    assert!(peer.admit(OperationId(3), Tick(60_001)).is_err());
    binding.connection.push_str("-independent");
    let independent = EndpointHealth::shared(&binding, policy, &reserve).unwrap();
    assert!(independent.admit(OperationId(4), Tick(1)).is_ok());
    drop(probe);
    assert!(peer.admit(OperationId(5), Tick(60_001)).is_ok());
    health.success();
    assert!(peer.admit(OperationId(6), Tick(60_001)).is_ok());
    // A valid huge Retry-After cannot extend the existing 60 s cap.
    health.failed(
        &failure(BrowserErrorCode::Throttled),
        Tick(1),
        Some(Duration::MAX),
    );
    assert!(peer.admit(OperationId(7), Tick(60_000)).is_err());
    assert!(peer.admit(OperationId(8), Tick(60_001)).is_ok());
}

#[tokio::test]
async fn wp9_r1_background_quota_leaves_explicit_next_and_its_checkpoint_usable() {
    let server = Server::new(50_000, vec![]).await;
    let mut core = Core::new(&server);
    let views: Vec<_> = (0..4)
        .map(|_| core.observe(BrowserInterest::ForegroundDirect))
        .collect();
    core.idle().await;
    assert_eq!(server.count(), 4);
    core.time(120_001);
    core.idle().await;
    let calibrated = server.count();
    for _ in 0..10 {
        core.next_window(&views[0]).await;
    }
    assert_eq!(
        server.count(),
        calibrated + 1,
        "background must leave admission for explicit Next"
    );
    assert!(
        server
            .requests
            .lock()
            .unwrap()
            .last()
            .unwrap()
            .0
            .query_pairs()
            .any(|(k, v)| k == "continuation-token" && v == "offset-500")
    );
}

#[tokio::test]
async fn wp9_r2_circuit_refusals_do_not_spend_the_recovery_probe_quota() {
    let server = Server::new(
        1000,
        (0..3)
            .map(|_| Reply {
                status: 503,
                retry_after: Some("0"),
                body: Some(Vec::new()),
                ..Reply::default()
            })
            .collect(),
    )
    .await;
    let mut core = Core::new(&server);
    let view = core.observe(BrowserInterest::ForegroundDirect);
    core.idle().await;
    for _ in 0..3 {
        let peer = core.observe(BrowserInterest::ForegroundDirect);
        core.idle().await;
        core.sequence += 1;
        core.browser.command(
            &directory().owner,
            Command::Release(BrowserReleaseRequest {
                request_sequence: core.sequence,
                view: peer.clone(),
            }),
        );
        core.views.retain(|view| view != &peer);
    }
    assert_eq!(server.count(), 3);
    assert_eq!(core.browser.total_cost.authentications, 1);
    core.time(5001);
    core.idle().await;
    assert!(
        server.count() > 3,
        "health-refused preparations cannot prevent the recovery probe"
    );
    assert_eq!(core.gates.acquired.load(Ordering::Acquire), 2);
    assert_eq!(core.paused(&view), None);
}

#[tokio::test]
async fn wp9_r5_locked_acquisitions_leave_all_three_unlock_slots_available() {
    let server = Server::new(1000, vec![]).await;
    let mut core = Core::new(&server);
    let views: Vec<_> = (0..3)
        .map(|_| core.observe(BrowserInterest::ForegroundDirect))
        .collect();
    core.idle().await;
    core.gates.locked.store(true, Ordering::Release);
    core.time(120_001);
    core.idle().await;
    assert_eq!(server.count(), 3);
    for view in &views {
        assert_eq!(
            core.paused(view),
            Some(BrowserErrorCode::CredentialUnavailable)
        );
    }
    core.gates.locked.store(false, Ordering::Release);
    core.browser.credentials_available();
    core.idle().await;
    assert_eq!(
        server.count(),
        6,
        "denied locked reads must not spend unlock recovery capacity"
    );
}

#[tokio::test]
async fn wp9_r3_transient_advance_failure_recovers_a_forward_pass_without_a_gesture() {
    let server = Server::new(50_000, vec![]).await;
    let mut core = Core::new(&server);
    let view = core.observe(BrowserInterest::ForegroundDirect);
    core.idle().await;
    server.replies.lock().unwrap().extend((0..3).map(|_| Reply {
        status: 503,
        retry_after: Some("0"),
        body: Some(Vec::new()),
        ..Reply::default()
    }));
    for _ in 0..10 {
        core.next_window(&view).await;
    }
    assert!(matches!(
        core.statuses[&view.lease.0].coverage.traversal,
        BrowserTraversal::Partial {
            restart_required: true,
            ..
        }
    ));
    for tick in [60_001, 120_001, 180_001] {
        core.time(tick);
        core.idle().await;
    }
    assert!(
        core.statuses[&view.lease.0].navigation.next.is_some(),
        "recovery must restore forward navigation, not only refresh rows"
    );
    assert!(!matches!(
        core.statuses[&view.lease.0].coverage.traversal,
        BrowserTraversal::Partial {
            restart_required: true,
            ..
        }
    ));
}

#[tokio::test]
async fn wp9_r6_fifth_directory_can_get_a_forward_checkpoint_after_quota_recovers() {
    let server = Server::new(50_000, vec![]).await;
    let mut core = Core::new(&server);
    let views: Vec<_> = (0..5)
        .map(|_| core.observe(BrowserInterest::ForegroundDirect))
        .collect();
    core.idle().await;
    assert_eq!(server.count(), 4);
    core.time(60_001);
    core.idle().await;
    assert!(
        core.statuses[&views[4].lease.0].navigation.next.is_some(),
        "a previously unstarted directory needs a real forward pass"
    );
}

#[tokio::test]
async fn wp9_r4_revoke_during_refresh_retains_forward_coverage_with_the_retained_rows() {
    let server = Server::new(1000, vec![]).await;
    let mut core = Core::new(&server);
    let view = core.observe(BrowserInterest::ForegroundDirect);
    core.idle().await;
    let before = core.statuses[&view.lease.0].coverage.clone();
    let hold = Arc::new(Notify::new());
    server.replies.lock().unwrap().push_back(Reply {
        hold: Some(hold.clone()),
        ..Reply::default()
    });
    core.time(60_001);
    core.turn();
    server.dispatched(2).await;
    core.browser.revoke(&binding());
    hold.notify_one();
    core.idle().await;
    assert_eq!(
        core.browser
            .view(&directory().owner, &view)
            .unwrap()
            .0
            .rows
            .len(),
        500
    );
    assert_eq!(
        core.statuses[&view.lease.0].coverage, before,
        "revoked calibration cannot replace the forward coverage"
    );
}

#[tokio::test]
async fn wp9_r7_window_calibration_never_publishes_its_temporary_traversal_as_forward_coverage() {
    let server = Server::new(1000, vec![]).await;
    let mut core = Core::new(&server);
    let view = core.observe(BrowserInterest::ForegroundDirect);
    core.idle().await;
    let before = core.statuses[&view.lease.0].coverage.clone();
    core.coverage_events.clear();
    core.time(60_001);
    core.idle().await;
    assert!(!core.coverage_events.is_empty());
    for (lease, coverage) in &core.coverage_events {
        if lease == &view.lease.0 {
            assert_eq!(
                coverage, &before,
                "background scope is not the forward traversal"
            );
        }
    }
}

#[tokio::test]
async fn wp9_r1_prepare_lock_refusal_preserves_the_exact_forward_token() {
    let server = Server::new(50_000, vec![]).await;
    let mut core = Core::new(&server);
    let view = core.observe(BrowserInterest::ForegroundDirect);
    core.idle().await;
    for _ in 0..9 {
        core.next_window(&view).await;
    }
    core.gates.locked.store(true, Ordering::Release);
    core.next_window(&view).await;
    core.gates.locked.store(false, Ordering::Release);
    core.browser.credentials_available();
    core.idle().await;
    assert!(
        server
            .requests
            .lock()
            .unwrap()
            .last()
            .unwrap()
            .0
            .query_pairs()
            .any(|(k, v)| k == "continuation-token" && v == "offset-500"),
        "prepare refusal must resume the checkpoint without a Beginning re-scan"
    );
}

#[tokio::test]
async fn wp9_d2_only_background_calibration_acquires_while_gestures_keep_the_mount() {
    let server = Server::new(50_000, vec![]).await;
    let mut core = Core::mounted(&server);
    core.gates.locked.store(true, Ordering::Release);
    let view = core.observe(BrowserInterest::ForegroundDirect);
    core.idle().await;
    assert_eq!(server.count(), 1);
    assert_eq!(
        core.statuses[&view.lease.0].freshness.lease_acquisition,
        BrowserLeaseAcquisition::MountedRootGeneration
    );
    assert_eq!(core.gates.acquired.load(Ordering::Acquire), 0);
    core.time(60_001);
    core.idle().await;
    assert_eq!(
        core.paused(&view),
        Some(BrowserErrorCode::CredentialUnavailable)
    );
    assert_eq!(server.count(), 1);
    for _ in 0..10 {
        core.next_window(&view).await;
    }
    assert_eq!(
        server.count(),
        2,
        "explicit Next keeps the live mounted generation during vault lock"
    );
    core.time(120_001);
    core.idle().await;
    core.gates.locked.store(false, Ordering::Release);
    core.browser.credentials_available();
    core.idle().await;
    assert_eq!(core.gates.acquired.load(Ordering::Acquire), 1);
    assert_eq!(core.paused(&view), None);
}

#[tokio::test]
async fn wp9_p2_dispatch_gate_refusal_has_no_endpoint_failure_side_effects() {
    let server = Server::new(1, vec![]).await;
    let fixture = native::AccessFixture::new(Some(server.url.clone()), "warehouse").await;
    let driver = S3Driver::new(
        fixture.source(BrowserLeaseAcquisition::FreshPerOperation),
        NativeHttp,
        directory(),
        policy(),
        Arc::new(|| Tick(1)),
        Arc::new(|n| Ok(Box::new(Memory(n)))),
    )
    .unwrap();
    let stop = driver.new_stop_handle(OperationId(1));
    let prepared = driver
        .prepare(request(1, driver.lease_acquisition()), stop.clone())
        .await
        .unwrap()
        .into_operation()
        .unwrap();
    let authority = Arc::new(FakeAuthority::new(Arc::new(AtomicU64::new(1))));
    let health = driver.health.clone();
    *authority.on_admit.lock().unwrap() = Some(Box::new(move || {
        for _ in 0..3 {
            health.failed(
                &failure(BrowserErrorCode::EndpointUnavailable),
                Tick(1),
                None,
            );
        }
    }));
    let mut operation = driver
        .begin(
            prepared,
            NamespaceWork::Enumerate(EnumerationStart::Beginning),
            stop,
            authority.clone(),
        )
        .unwrap();
    assert!(matches!(
        operation.next(demand()).await,
        DriverStep::Failed(_)
    ));
    assert_eq!(server.count(), 0);
    assert_eq!(
        authority.outcomes.lock().unwrap().len(),
        1,
        "the unused ticket is still consumed"
    );
    assert_eq!(operation.accounting.cost.physical_attempts, 0);
    assert_eq!(
        driver.health.failures(),
        3,
        "a gate refusal must not count as a fourth endpoint failure"
    );
    operation
        .finish(FinishReason::Stopped(StopReason::Cancelled))
        .await;
}

#[tokio::test]
async fn wp9_p2_shared_endpoint_health_does_not_remain_in_a_retired_roots_account() {
    use crate::workspace_browser::scheduler::{Account, Scheduler};
    let server = Server::new(1, vec![]).await;
    let common = Policy::resolve(&BrowserPolicy::proposed_v1(PolicyEpoch(1))).unwrap();
    let scheduler = Scheduler::new(common, Tick(1));
    let mut binding = binding();
    binding.connection = format!(
        "shared-health-{}",
        crate::workspace_browser::policy::next_id().unwrap()
    );
    let a = directory();
    let mut b = directory();
    b.owner.window = OwnerId(2);
    b.root = BrowserRootId("peer-root".into());
    let account_a = Account::observation(&a, Some(&binding));
    let make = |root: DirectoryBinding| {
        let account = Account::observation(&root, Some(&binding));
        let paid = scheduler.clone();
        S3Driver::new(
            FakeSource {
                client: Arc::new(S3DiscoveryClient::for_browser_test(
                    server.url.clone(),
                    Some("warehouse"),
                    "tables/",
                    Duration::from_secs(5),
                )),
                gates: Arc::new(Gates::default()),
                acquisition: BrowserLeaseAcquisition::FreshPerOperation,
                binding: binding.clone(),
                endpoint: EndpointKind::S3GeneralBucket,
            },
            NativeHttp,
            root,
            policy(),
            Arc::new(|| Tick(1)),
            Arc::new(move |bytes| {
                paid.reserve(
                    account.clone(),
                    LiveResources {
                        bytes,
                        ..LiveResources::default()
                    },
                )
                .map(|p| Box::new(p) as Box<dyn RetainedOwnership>)
            }),
        )
        .unwrap()
        .share_endpoint_health({
            let paid = scheduler.clone();
            Arc::new(move |bytes| {
                paid.reserve_shared_memory(bytes)
                    .map(|p| Box::new(p) as Box<dyn RetainedOwnership>)
            })
        })
        .unwrap()
    };
    let first = make(a);
    let peer = make(b);
    drop(first);
    let full_root = scheduler.reserve(
        account_a,
        LiveResources {
            bytes: common.scheduler.per_root.bytes,
            ..LiveResources::default()
        },
    );
    assert!(
        full_root.is_ok(),
        "shared health cannot retain the first Root's budget after it retires"
    );
    drop(full_root);
    assert!(scheduler.usage().bytes > 0);
    drop(peer);
    assert_eq!(scheduler.usage().bytes, 0);
}

#[tokio::test]
async fn wp9_p2_throttle_status_survives_oversized_fixed_and_chunked_error_bodies() {
    for status in [429, 503] {
        for chunked in [false, true] {
            let server = Server::new(
                1,
                (0..3)
                    .map(|_| Reply {
                        status,
                        retry_after: Some("0"),
                        body: Some(vec![b'x'; 1024 * 1024 + 1]),
                        chunked,
                        ..Reply::default()
                    })
                    .collect(),
            )
            .await;
            let fixture = native::AccessFixture::new(Some(server.url.clone()), "warehouse").await;
            let driver = S3Driver::new(
                fixture.source(BrowserLeaseAcquisition::FreshPerOperation),
                NativeHttp,
                directory(),
                policy(),
                Arc::new(|| Tick(1)),
                Arc::new(|n| Ok(Box::new(Memory(n)))),
            )
            .unwrap();
            let stop = driver.new_stop_handle(OperationId(1));
            let prepared = driver
                .prepare(request(1, driver.lease_acquisition()), stop.clone())
                .await
                .unwrap()
                .into_operation()
                .unwrap();
            let mut operation = driver
                .begin(
                    prepared,
                    NamespaceWork::Enumerate(EnumerationStart::Beginning),
                    stop,
                    Arc::new(FakeAuthority::new(Arc::new(AtomicU64::new(1)))),
                )
                .unwrap();
            assert!(
                matches!(
                    operation.next(demand()).await,
                    DriverStep::Failed(BrowserFailure {
                        code: BrowserErrorCode::Throttled,
                        ..
                    })
                ),
                "HTTP {status}, chunked={chunked}"
            );
            assert_eq!(server.count(), 3);
            assert_eq!(driver.health.failures(), 3);
            assert!(driver.health.admit(OperationId(2), Tick(1)).is_err());
            if chunked {
                assert!(operation.accounting.cost.source_bytes > 1024 * 1024);
            }
            operation
                .finish(FinishReason::Stopped(StopReason::Cancelled))
                .await;
        }
    }
}

#[test]
fn wp9_p2_incremental_s3_positives_publish_without_repeated_sorting() {
    use crate::workspace_browser::projection::Projection;
    let policy = Policy::resolve(&BrowserPolicy::proposed_v1(PolicyEpoch(1))).unwrap();
    let directory = directory();
    let mut projection = Projection::new(directory.clone(), policy);
    for (i, name) in [b"b".as_slice(), b"c", b"a"].into_iter().enumerate() {
        let tick = 2 * i as u64 + 1;
        projection
            .apply(
                NativeEntry {
                    key: key(name, BrowserFacet::Object),
                    kind: BrowserEntryKind::File,
                    identity: None,
                    size: Some(1),
                    modified: None,
                    etag: None,
                },
                ObservationEvidence {
                    directory_epoch: directory.directory_epoch,
                    capability_epoch: CapabilityEpoch(1),
                    interval: ObservationInterval {
                        start: Tick(tick),
                        end: Tick(tick + 1),
                    },
                    native_sequence: NativeObservationSequence(tick + 1),
                    entry_generation: None,
                },
                None,
                Tick(tick + 1),
            )
            .unwrap();
    }
    for _ in 0..3 {
        let rows = projection.window(
            50,
            &request(1, BrowserLeaseAcquisition::MountedRootGeneration).query,
        );
        assert_eq!(
            rows.iter()
                .map(|r| r.name.display.as_str())
                .collect::<Vec<_>>(),
            ["a", "b", "c"]
        );
    }
    assert_eq!(
        projection.sorting_runs(),
        0,
        "source-ordered rows should not sort again at every publish"
    );
}

#[tokio::test]
async fn wp9_p2_common_prefix_inside_window_and_as_start_after_predecessor() {
    let prefix = "<CommonPrefixes><Prefix>tables/b/</Prefix></CommonPrefixes>";
    for (advances, body, expected_after) in [
        (1, format!("{prefix}{}", object("tables/c")), "tables/a"),
        (
            2,
            format!("{}{}", object("tables/c"), object("tables/d")),
            "tables/b/",
        ),
    ] {
        let initial = format!(
            "{}{prefix}{}{}",
            object("tables/a"),
            object("tables/c"),
            object("tables/d")
        );
        let server = Server::new(
            0,
            vec![
                Reply {
                    body: Some(page(&initial, None).into_bytes()),
                    ..Reply::default()
                },
                Reply {
                    body: Some(page(&body, Some("tail")).into_bytes()),
                    ..Reply::default()
                },
            ],
        )
        .await;
        let mut core = Core::with_requests(&server, BrowserLeaseAcquisition::FreshPerOperation, 2);
        let view = core.observe_rows(BrowserInterest::ForegroundDirect, 1);
        core.idle().await;
        for _ in 0..advances {
            core.next_window(&view).await;
        }
        core.time(60_001);
        core.idle().await;
        assert_eq!(server.count(), 2);
        assert_eq!(core.paused(&view), None);
        let after = server
            .requests
            .lock()
            .unwrap()
            .last()
            .unwrap()
            .0
            .query_pairs()
            .find(|(k, _)| k == "start-after")
            .unwrap()
            .1
            .to_string();
        assert_eq!(after, expected_after);
        assert!(
            core.statuses[&view.lease.0]
                .freshness
                .last_calibration
                .is_some()
        );
    }
}

#[test]
fn wp9_p2_s3_ranges_compare_names_across_facets_without_merging_identity() {
    use crate::workspace_browser::evidence::{contains_key, scope_contains};
    let outer = NativeScope::KeyRange {
        after: Some(key(b"a", BrowserFacet::Object)),
        through: Some(key(b"z/", BrowserFacet::Prefix)),
    };
    let inner = NativeScope::KeyRange {
        after: Some(key(b"b/", BrowserFacet::Prefix)),
        through: Some(key(b"c", BrowserFacet::Object)),
    };
    assert!(scope_contains(&outer, &inner));
    assert!(contains_key(&outer, &key(b"b/", BrowserFacet::Prefix)));
    assert!(contains_key(&inner, &key(b"c", BrowserFacet::Object)));
    assert!(!contains_key(&inner, &key(b"b/", BrowserFacet::Object)));
    let mut incompatible = key(b"c", BrowserFacet::Prefix);
    incompatible.comparator = BrowserComparator::JavaSignedBytes;
    assert!(!contains_key(&outer, &incompatible));
}

#[tokio::test]
async fn wp9_p2_aws_end_is_server_reported_until_application_qualification() {
    let server = Server::new(2, vec![]).await;
    let mut core = Core::with_requests(&server, BrowserLeaseAcquisition::FreshPerOperation, 2);
    let view = core.observe(BrowserInterest::ForegroundDirect);
    core.idle().await;
    assert_eq!(core.paused(&view), None);
    assert_eq!(
        core.statuses[&view.lease.0].coverage.traversal,
        BrowserTraversal::CompletedTraversal {
            basis: BrowserCompletenessBasis::ServerReported
        }
    );
    assert_eq!(
        core.browser
            .view_traits(&directory().owner, &view)
            .unwrap()
            .enumeration
            .qualification
            .application,
        BrowserQualificationState::NotQualified
    );
}

#[tokio::test]
async fn wp9_d2_next_queued_during_locked_background_prepare_uses_the_mount_after_drain() {
    let server = Server::new(50_000, vec![]).await;
    let mut core = Core::mounted(&server);
    let view = core.observe(BrowserInterest::ForegroundDirect);
    core.idle().await;
    for _ in 0..9 {
        core.next_window(&view).await;
    }
    core.gates.locked.store(true, Ordering::Release);
    core.time(60_001);
    core.turn(); // background prepare exists; it has not completed yet
    core.next_window(&view).await;
    assert_eq!(
        server.count(),
        2,
        "a failed background acquisition must not impose its retry delay on mounted Next"
    );
    assert_eq!(core.gates.acquired.load(Ordering::Acquire), 0);
    assert!(
        server
            .requests
            .lock()
            .unwrap()
            .last()
            .unwrap()
            .0
            .query_pairs()
            .any(|(k, v)| k == "continuation-token" && v == "offset-500")
    );
}
