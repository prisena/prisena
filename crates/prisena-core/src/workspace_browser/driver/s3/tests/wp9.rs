//! Loopback HTTP + the real Driver/core. Synthetic S3 service declarations
//! prove protocol/design behavior, never an AWS or native application cohort.
use super::*;
use crate::workspace_browser::browser::{Command, RootRegistration, StorageBrowser};
use crate::workspace_browser::policy::Policy;
use std::time::Instant;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::Notify;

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
        let mut common = BrowserPolicy::proposed_v1(PolicyEpoch(1));
        let PolicyValue::Decided(slice) = &mut common.slice else {
            unreachable!()
        };
        // Finite fixture setup: leave the forward Pass at its first checkpoint.
        // Refresh itself uses the unmodified production one-request conversion.
        slice.logical_requests = 1;
        let policy = Policy::resolve(&common).unwrap();
        let gates = Arc::new(Gates::default());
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
                acquisition: BrowserLeaseAcquisition::FreshPerOperation,
                binding: binding(),
                endpoint: EndpointKind::S3GeneralBucket,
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
                acquisition: BrowserLeaseAcquisition::FreshPerOperation,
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
        }
    }
    fn observe(&mut self, interest: BrowserInterest) -> BrowserViewRef {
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
                window_rows: 50,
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
    fn paused(&self, view: &BrowserViewRef) -> Option<BrowserErrorCode> {
        match &self.statuses[&view.lease.0].freshness.state {
            BrowserFreshnessState::Paused { issue } => Some(issue.code),
            _ => None,
        }
    }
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
        vec![Reply {
            status: 503,
            body: Some(vec![b'x'; 1024 * 1024 + 1]),
            chunked: true,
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
    assert!(matches!(
        operation.next(demand()).await,
        DriverStep::Failed(BrowserFailure {
            code: BrowserErrorCode::Limit,
            ..
        })
    ));
    assert_eq!(server.count(), 1);
    assert_eq!(operation.accounting.cost.physical_attempts, 1);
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
        for windows in [1, 2, 4] {
            let server = Server::new(keys, vec![]).await;
            let mut core = Core::new(&server);
            for _ in 0..windows {
                core.observe(BrowserInterest::VisibleDirectory);
            }
            core.idle().await;
            let before = server.count();
            let started = Instant::now();
            core.time(120_001);
            core.idle().await;
            let attempts = server.count() - before;
            assert_eq!(attempts, windows);
            println!(
                "WP9 loopback: keys={keys}, windows={windows}, UI rows/window=50, max native page=500, refresh attempts={attempts}, elapsed_ms={:.3}",
                started.elapsed().as_secs_f64() * 1000.0
            );
        }
    }
}

#[tokio::test]
async fn wp9_four_idle_checkpoints_leave_slots_for_visible_and_background_refresh() {
    let server = Server::new(50_000, vec![]).await;
    let mut core = Core::new(&server);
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
        8,
        "every eligible interest makes progress under the original shared quota"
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
