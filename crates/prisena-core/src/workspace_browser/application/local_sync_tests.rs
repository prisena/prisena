//! Real Local filesystem/application adapter. Tests named fake_* inject feed
//! failures; native_* require real process-local FSEvents, never a Browser Mock.
//! Controlled startup tests exercise ownership without contacting fseventsd.
use super::tests::{observe, outcome, service};
use super::*;
use crate::workspace_browser::sim::clock::SimClock;
use std::collections::HashSet;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;
#[cfg(feature = "storage-browser-measurements")]
mod measurements;

// A test watchdog, not a source deadline or D8 policy value.
const LOCAL_TEST_WATCHDOG: Duration = Duration::from_secs(120);

fn fixture() -> tempfile::TempDir {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/wp8-checks");
    std::fs::create_dir_all(&path).unwrap();
    tempfile::Builder::new()
        .prefix("local-")
        .tempdir_in(path)
        .unwrap()
}

fn controlled_browser(proposal: &BrowserPolicy) -> (Arc<ApplicationBrowser>, SimClock) {
    let mut proposal = proposal.clone();
    if let PolicyValue::Decided(limits) = &mut proposal.calibration {
        // Tokio enforces runner handoffs with real time. Keep that independent
        // safety timer outside the watchdog; never auto-advance source time.
        limits.stream_backpressure = LOCAL_TEST_WATCHDOG * 2;
    }
    let clock = SimClock::starting_at(Tick(0));
    let policy = Policy::resolve(&proposal).unwrap();
    let browser = ApplicationBrowser::with_runtime(Arc::new(Runtime {
        scheduler: Scheduler::new(policy, clock.now()),
        clock: Arc::new(clock.clone()),
    }))
    .unwrap();
    (browser, clock)
}

#[derive(Default)]
struct Feed {
    entries: Vec<BrowserEntry>,
    status: Option<BrowserViewStatus>,
    view: Option<BrowserViewRef>,
    event_sequence: u64,
    ends: usize,
    content_sequence: u64,
    dirty_sequence: u64,
    complete_reason: Option<Option<BrowserQualificationReason>>,
    standalone_reason: Option<Option<BrowserQualificationReason>>,
    /// Every delivered status, in order: freshness and navigation reason.
    history: Vec<(BrowserFreshnessState, Option<BrowserQualificationReason>)>,
}
struct Harness {
    browser: Arc<ApplicationBrowser>,
    document: BrowserDocument,
    feed: Arc<Mutex<Feed>>,
    controls: Arc<Mutex<()>>,
}
impl Harness {
    async fn new(path: &Path) -> Self {
        Self::using(path, service()).await
    }
    async fn using(path: &Path, browser: Arc<ApplicationBrowser>) -> Self {
        let document = browser.document();
        browser.select_root(&document, "root-test").unwrap();
        browser
            .install_local(
                &document,
                "root-test",
                path.canonicalize().unwrap(),
                browser.preparation_version(),
            )
            .await
            .unwrap();
        Self {
            browser,
            document,
            feed: Arc::new(Mutex::new(Feed::default())),
            controls: Arc::new(Mutex::new(())),
        }
    }
    fn command(
        &self,
        kind: BrowserCommandKind,
        mut value: serde_json::Value,
    ) -> BrowserReceiptOutcome {
        let _control = self.controls.lock().unwrap();
        value["requestSequence"] =
            (self.browser.state.lock().unwrap().receipts.high_water + 1).into();
        outcome(
            self.browser
                .command(&self.document, kind, &value, None, Ok(())),
        )
    }
    fn observe(&self, deferred: bool) -> BrowserViewRef {
        let weak = Arc::downgrade(&self.browser);
        let document = self.document.clone();
        let feed = self.feed.clone();
        let controls = self.controls.clone();
        let sink: BrowserEventSink = Arc::new(move |event| {
            let view = BrowserViewRef {
                lease: event.lease.clone(),
                epoch: event.epoch,
            };
            let mut feed = feed.lock().unwrap();
            let content = matches!(
                &event.body,
                BrowserEventBody::Snapshot {
                    snapshot: BrowserSnapshot::Complete { .. }
                } | BrowserEventBody::Patch { .. }
            );
            let delivered = match &event.body {
                BrowserEventBody::Snapshot {
                    snapshot: BrowserSnapshot::Complete { window },
                } => Some(&window.status),
                BrowserEventBody::Patch { patch } => Some(&patch.status),
                BrowserEventBody::Status { status } => Some(&status.state),
                _ => None,
            };
            if let Some(status) = delivered {
                feed.history.push((
                    status.freshness.state.clone(),
                    status.navigation.qualification.reason,
                ));
            }
            let dirty_delivery = delivered.is_some_and(|s| {
                matches!(
                    s.freshness.state,
                    BrowserFreshnessState::CatchingUp | BrowserFreshnessState::Stale
                )
            });
            let atomic = match event.body {
                BrowserEventBody::Snapshot {
                    snapshot: BrowserSnapshot::Complete { window },
                } => {
                    feed.complete_reason = Some(window.status.navigation.qualification.reason);
                    feed.entries = window.entries;
                    feed.status = Some(window.status);
                    true
                }
                BrowserEventBody::Patch { patch } => {
                    for removal in patch.removals {
                        feed.entries.retain(|e| e.display_id != removal.display_id);
                    }
                    for entry in patch.upserts {
                        feed.entries.retain(|e| e.display_id != entry.display_id);
                        feed.entries.push(entry);
                    }
                    feed.entries.retain(|e| patch.order.contains(&e.display_id));
                    feed.entries
                        .sort_by_key(|e| patch.order.iter().position(|id| *id == e.display_id));
                    feed.status = Some(patch.status);
                    true
                }
                BrowserEventBody::Status { status } => {
                    feed.standalone_reason = Some(status.state.navigation.qualification.reason);
                    let acknowledgeable = status.committed_view.is_some();
                    feed.status = Some(status.state);
                    acknowledgeable
                }
                BrowserEventBody::ResetRequired { reset } => {
                    drop(feed);
                    if let Some(browser) = weak.upgrade() {
                        let _control = controls.lock().unwrap();
                        let sequence = browser.state.lock().unwrap().receipts.high_water + 1;
                        browser.command(&document, BrowserCommandKind::Reset, &serde_json::json!({
                            "requestSequence":sequence,"view":view,"lastAppliedSequence":event.sequence,
                            "reason":reset.reason,"resetId":reset.reset_id }), None, Ok(()));
                    }
                    return true;
                }
                _ => false,
            };
            if atomic {
                feed.view = Some(view.clone());
                feed.event_sequence = event.sequence;
                feed.ends += usize::from(content);
                if content {
                    feed.content_sequence = event.sequence;
                }
            }
            if dirty_delivery {
                feed.dirty_sequence = event.sequence;
            }
            drop(feed);
            if atomic && let Some(browser) = weak.upgrade() {
                let _control = controls.lock().unwrap();
                let sequence = browser.state.lock().unwrap().receipts.high_water + 1;
                browser.command(
                    &document,
                    BrowserCommandKind::Ack,
                    &serde_json::json!({
                    "requestSequence":sequence,"view":view,"sequence":event.sequence}),
                    None,
                    Ok(()),
                );
            }
            true
        });
        let receipt = if deferred {
            self.browser.command_deferred(
                &self.document,
                BrowserCommandKind::Gesture,
                &observe(1),
                Some(sink),
                Ok(()),
            )
        } else {
            self.browser.command(
                &self.document,
                BrowserCommandKind::Gesture,
                &observe(1),
                Some(sink),
                Ok(()),
            )
        };
        let BrowserReceiptOutcome::Observed { view } = outcome(receipt) else {
            panic!("observe refused")
        };
        view
    }
    fn start(&self, deferred: bool) -> BrowserViewRef {
        let view = self.observe(deferred);
        self.browser.start();
        view
    }
    /// Only notifications drive progress. Source time stays under test control;
    /// a missing release/enqueue wake cannot be hidden by a polling timer.
    async fn drive_until(&self, ready: impl FnMut() -> bool) {
        self.drive_until_mode(false, ready).await;
    }
    async fn drive_until_mode(&self, realtime: bool, ready: impl FnMut() -> bool) {
        self.drive_for(LOCAL_TEST_WATCHDOG, realtime, ready)
            .await
            .unwrap_or_else(|diagnostic| panic!("{diagnostic}"));
    }
    async fn drive_for(
        &self,
        watchdog: Duration,
        realtime: bool,
        mut ready: impl FnMut() -> bool,
    ) -> Result<(), String> {
        let driven = async {
            loop {
                self.browser.pump();
                if ready() {
                    return;
                }
                // Native Tracking keeps advancing real source time. Frozen
                // tests have no timer-driven turns and must advance explicitly.
                let interval = realtime.then(|| self.browser.pump_interval());
                tokio::select! {
                    _ = self.browser.wake.notified() => {},
                    _ = tokio::time::sleep(interval.unwrap_or_default()), if interval.is_some() => {}
                }
            }
        };
        if tokio::time::timeout(watchdog, driven).await.is_ok() {
            return Ok(());
        }
        let state = self.browser.state.lock().unwrap();
        let (stats, deadline) = state.engine.as_ref().map_or((None, None), |engine| {
            with_engine!(
                engine,
                browser,
                (Some(browser.stats()), browser.next_deadline())
            )
        });
        let feed = self.feed.lock().unwrap();
        Err(format!(
            "Local pump watchdog expired: clock={:?}, live={}, feed_entries={}, feed_ends={}, freshness={:?}, stats={stats:?}, next_deadline={deadline:?}",
            self.browser.runtime.clock.now(),
            state.live,
            feed.entries.len(),
            feed.ends,
            feed.status.as_ref().map(|status| &status.freshness.state)
        ))
    }
    async fn wait_driven(&self, ready: impl Fn(&Feed) -> bool) {
        self.drive_until(|| ready(&self.feed.lock().unwrap())).await;
    }
    async fn wait_idle(&self) {
        self.drive_until(|| {
            let state = self.browser.state.lock().unwrap();
            with_engine!(
                state.engine.as_ref().unwrap(),
                browser,
                browser.stats().running == 0
            )
        })
        .await;
    }
    /// Drive the real application pump explicitly so tests can freeze it at an
    /// exact boundary without changing owner liveness or command admission.
    async fn wait_with_pump(&self, predicate: impl Fn(&Feed) -> bool) {
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                self.browser.pump();
                {
                    let state = self.browser.state.lock().unwrap();
                    let Engine::Local(browser) = state.engine.as_ref().unwrap() else {
                        panic!("local")
                    };
                    let policy = browser.scheduler.policy();
                    for subscription in &state.subscriptions {
                        let (_, reconcile, _) =
                            browser.view(&self.document.0, &subscription.view).unwrap();
                        assert!(reconcile.dirty_count() <= policy.queues.dirty.count);
                    }
                    assert!(browser.stats().resident <= policy.projection.resident.count);
                }
                if predicate(&self.feed.lock().unwrap()) {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        })
        .await
        .expect("new delivery through the application pump");
    }
    /// One explicit pump turn, then the lease's latest Pass (appended to
    /// `passes` when new), whether it is still running, dirty count and gap.
    fn turn(
        &self,
        view: &BrowserViewRef,
        passes: &mut Vec<PassId>,
    ) -> (bool, usize, Option<InvalidationReason>) {
        self.browser.pump();
        let view = self
            .feed
            .lock()
            .unwrap()
            .view
            .clone()
            .unwrap_or_else(|| view.clone());
        let state = self.browser.state.lock().unwrap();
        let Engine::Local(browser) = state.engine.as_ref().unwrap() else {
            panic!("local")
        };
        let (_, reconcile, _) = browser.view(&self.document.0, &view).unwrap();
        if let Some(pass) = reconcile.enumeration
            && passes.last() != Some(&pass)
        {
            passes.push(pass);
        }
        (
            reconcile.pass.is_some(),
            reconcile.dirty_count(),
            reconcile.feed_gap,
        )
    }
    async fn wait(&self, predicate: impl Fn(&Feed) -> bool) {
        tokio::time::timeout(Duration::from_secs(20), async {
            loop {
                if predicate(&self.feed.lock().unwrap()) {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
        })
        .await
        .unwrap_or_else(|_| {
            panic!(
                "Local adapter timed out: {:?}",
                self.feed.lock().unwrap().status
            )
        });
    }
    fn inject(&self, reason: InvalidationReason, event_id: u64) {
        let mut state = self.browser.state.lock().unwrap();
        let Engine::Local(browser) = state.engine.as_mut().unwrap() else {
            panic!("local")
        };
        let view = self
            .feed
            .lock()
            .unwrap()
            .view
            .clone()
            .expect("need an applied view");
        let root = browser
            .view(&self.document.0, &view)
            .unwrap()
            .0
            .directory
            .clone();
        let bounds = browser.driver().driver.sync().unwrap().bounds();
        browser
            .local_hint(
                &SubtreeHint {
                    root,
                    relative_path: HintPath::new(Vec::new(), bounds).unwrap(),
                    extent: HintInvalidationExtent::ObservedSubtree,
                    reason,
                    checkpoint: SourceCheckpoint::Fsevents {
                        stream_incarnation: 17,
                        event_id,
                    },
                },
                bounds,
            )
            .unwrap();
        self.browser.wake.notify_one();
    }
}
impl Drop for Harness {
    fn drop(&mut self) {
        self.browser.close();
    }
}

#[tokio::test]
async fn ps_e_round2_drive_watchdog_reports_a_frozen_future_deadline() {
    let directory = fixture();
    let (browser, clock) = controlled_browser(&BrowserPolicy::proposed_v1(PolicyEpoch(1)));
    assert!(
        browser
            .runtime
            .scheduler
            .policy()
            .calibration
            .stream_backpressure
            > LOCAL_TEST_WATCHDOG
    );
    let h = Harness::using(directory.path(), browser).await;
    local_sync(&h).test_freeze_wake_detector();
    h.observe(true); // Receipt confirmation is scheduled strictly in the future.
    let diagnostic = h
        .drive_for(Duration::from_millis(1), false, || false)
        .await
        .unwrap_err();
    for field in [
        "Local pump watchdog expired",
        "clock=Tick(0)",
        "feed_entries=0",
        "stats=Some(",
        "next_deadline=Some(Tick(",
    ] {
        assert!(diagnostic.contains(field), "missing watchdog field {field}");
    }
    assert_eq!(
        clock.now(),
        Tick(0),
        "the watchdog must not advance source time"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn fake_b08_handoff_flood_keeps_scanning_and_delivering_after_first_screen() {
    let directory = fixture();
    let input_entries = 2000;
    for n in 0..input_entries {
        std::fs::write(directory.path().join(format!("item-{n:05}")), b"").unwrap();
    }
    let mut proposal = BrowserPolicy::proposed_v1(PolicyEpoch(1));
    if let PolicyValue::Decided(limits) = &mut proposal.slice {
        limits.entries = 500;
    }
    if let PolicyValue::Decided(limits) = &mut proposal.projection {
        limits.native_batch.count = 50;
    }
    let policy = Policy::resolve(&proposal).unwrap();
    let clock: Arc<dyn BrowserClock> = Arc::new(MonotonicBrowserClock::new());
    let h = Harness::using(
        directory.path(),
        ApplicationBrowser::with_runtime(Arc::new(Runtime {
            scheduler: Scheduler::new(policy, clock.now()),
            clock,
        }))
        .unwrap(),
    )
    .await;
    let view = h.observe(false);
    let (sync, root) = {
        let state = h.browser.state.lock().unwrap();
        let Engine::Local(browser) = state.engine.as_ref().unwrap() else {
            panic!("local")
        };
        (
            browser.driver().driver.sync().unwrap().clone(),
            browser
                .view(&h.document.0, &view)
                .unwrap()
                .0
                .directory
                .clone(),
        )
    };
    let sent = Arc::new(AtomicU64::new(0));
    // This is a deterministic synthetic feed. Native FSEvents has separate
    // platform tests; it must not interleave receipts into this fake stream.
    sync.test_polling(BrowserQualificationReason::LocalWatchUnavailablePolling);
    let before_flood = h.feed.lock().unwrap().event_sequence;
    let sent_by_source = sent.clone();
    let (primed, ready) = tokio::sync::oneshot::channel();
    // Flood starts before any pump/scan turn and never waits for a quiet
    // namespace. It uses Local's paid single-slot handoff, not core.invalidate.
    let flood = tokio::spawn(async move {
        sync.test_hint_handoff(&root, InvalidationReason::Overflow, 1)
            .await;
        sent_by_source.store(1, Ordering::Release);
        primed.send(()).unwrap();
        for id in 2..=u64::MAX {
            let reason = [
                InvalidationReason::Overflow,
                InvalidationReason::Wake,
                InvalidationReason::CheckpointExpired,
            ][id as usize % 3];
            sync.test_hint_handoff(&root, reason, id).await;
            sent_by_source.store(id, Ordering::Release);
        }
    });
    ready.await.unwrap();
    h.wait_with_pump(|f| f.entries.len() == 50).await;
    let first = h.feed.lock().unwrap().event_sequence;
    assert!(first > before_flood);
    for _ in 0..3 {
        let (before, names, cursor, current_view) = {
            let feed = h.feed.lock().unwrap();
            (
                feed.event_sequence,
                feed.entries
                    .iter()
                    .map(|e| e.display_id.clone())
                    .collect::<Vec<_>>(),
                feed.status
                    .as_ref()
                    .unwrap()
                    .navigation
                    .next
                    .clone()
                    .unwrap(),
                feed.view.clone().unwrap(),
            )
        };
        let sent_before = sent.load(Ordering::Acquire);
        let (observed_before, received_before) = {
            let state = h.browser.state.lock().unwrap();
            let Engine::Local(browser) = state.engine.as_ref().unwrap() else {
                panic!("local")
            };
            let (_, reconcile, _) = browser.view(&h.document.0, &current_view).unwrap();
            assert!(reconcile.coverage.observed_entries < input_entries);
            let SourceCheckpoint::Fsevents {
                stream_incarnation: u64::MAX,
                event_id,
            } = reconcile.source_received
            else {
                panic!("fake source receipt")
            };
            (reconcile.coverage.observed_entries, event_id)
        };
        assert!(matches!(
            h.command(
                BrowserCommandKind::Advance,
                serde_json::json!({
            "view":current_view,"intent":{"kind":"next","cursor":cursor}})
            ),
            BrowserReceiptOutcome::Advanced { .. }
        ));
        // Mutation point: replacing this driven wait with wait() permanently
        // stops the pump after the first screen, while commands remain valid.
        h.wait_with_pump(|f| {
            f.content_sequence > before
                && f.dirty_sequence > before
                && f.entries.iter().any(|e| !names.contains(&e.display_id))
                && sent.load(Ordering::Acquire) > sent_before
        })
        .await;
        let state = h.browser.state.lock().unwrap();
        let Engine::Local(browser) = state.engine.as_ref().unwrap() else {
            panic!("local")
        };
        let current_view = h.feed.lock().unwrap().view.clone().unwrap();
        let (_, reconcile, _) = browser.view(&h.document.0, &current_view).unwrap();
        assert!(
            reconcile.coverage.observed_entries > observed_before,
            "real scan advances during the flood"
        );
        assert!(
            reconcile.dirty_count() > 0 && reconcile.dirty_count() <= policy.queues.dirty.count
        );
        assert!(reconcile.feed_gap.is_some());
        assert!(
            matches!(reconcile.source_received, SourceCheckpoint::Fsevents { stream_incarnation: u64::MAX, event_id } if event_id > received_before),
            "new invalidations must keep arriving via the Local handoff"
        );
        assert!(browser.stats().resident <= policy.projection.resident.count);
        assert!(!flood.is_finished());
    }
    // Keep the source flooding until the entire traversal, including its Slice
    // continuations, has completed and that completion has actually delivered.
    let before_completion = h.feed.lock().unwrap().event_sequence;
    h.wait_with_pump(|f| {
        f.event_sequence > before_completion
            && f.status.as_ref().is_some_and(|s| {
                s.coverage.observed_entries == input_entries
                    && matches!(
                        s.coverage.traversal,
                        BrowserTraversal::CompletedTraversal { .. }
                    )
                    && matches!(
                        s.freshness.state,
                        BrowserFreshnessState::CatchingUp | BrowserFreshnessState::Stale
                    )
            })
    })
    .await;
    assert!(!flood.is_finished());
    assert!(h.feed.lock().unwrap().content_sequence > first);
    flood.abort();
    let _ = flood.await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn fake_root_changed_refuses_old_open_even_after_old_path_is_recreated() {
    let directory = fixture();
    let root = directory.path().join("root");
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("item.parquet"), b"PAR1PAR1").unwrap();
    let h = Harness::new(&root).await;
    h.start(false);
    h.wait(|f| !f.entries.is_empty()).await;
    let (view, entry) = {
        let feed = h.feed.lock().unwrap();
        (feed.view.clone().unwrap(), feed.entries[0].clone())
    };
    std::fs::rename(&root, directory.path().join("moved")).unwrap();
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("item.parquet"), b"replacement").unwrap();
    h.inject(InvalidationReason::RootChanged, 0);
    assert!(
        h.browser
            .prepare_open(
                &h.document,
                &BrowserOpenSelection::CurrentNameBinding {
                    view,
                    display_id: entry.display_id,
                }
            )
            .is_err()
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn local_b11_vault_lock_does_not_stop_credential_free_calibration() {
    let directory = fixture();
    std::fs::write(directory.path().join("first"), b"").unwrap();
    let h = Harness::new(directory.path()).await;
    h.start(false);
    h.wait(|f| !f.entries.is_empty()).await;
    {
        let state = h.browser.state.lock().unwrap();
        let Engine::Local(browser) = state.engine.as_ref().unwrap() else {
            panic!("local")
        };
        browser.authority.set_vault_locked(true);
    }
    std::fs::write(directory.path().join("after-lock"), b"").unwrap();
    h.inject(InvalidationReason::Changed, 1);
    h.wait(|f| f.entries.iter().any(|e| e.name.display == "after-lock"))
        .await;
    let feed = h.feed.lock().unwrap();
    assert_eq!(
        feed.status.as_ref().unwrap().freshness.lease_acquisition,
        BrowserLeaseAcquisition::NoCredential
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "real process-local FSEvents and application pump; no Channel/UI timing"]
async fn native_wp8_fsevents_adapter_latency() {
    let directory = fixture();
    std::fs::write(directory.path().join("initial"), b"").unwrap();
    let h = Harness::new(directory.path()).await;
    let view = h.start(true);
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(
        h.feed.lock().unwrap().entries.is_empty(),
        "receipt precedes watcher/scan"
    );
    h.browser.confirm_receipt(&h.document, &view).unwrap();
    h.wait(|f| !f.entries.is_empty()).await;
    // Rows no longer wait for FSEventStreamStart: measure from the tracked view.
    wait_tracked(&h).await;
    {
        let state = h.browser.state.lock().unwrap();
        let Engine::Local(browser) = state.engine.as_ref().unwrap() else {
            panic!("local")
        };
        assert!(
            browser.driver().driver.sync().unwrap().watching(),
            "must measure a real active stream"
        );
    }
    let mut milliseconds = Vec::new();
    for n in 0..30 {
        let name = format!("latency-{n:02}");
        let started = Instant::now();
        std::fs::write(directory.path().join(&name), b"changed").unwrap();
        h.wait(|f| f.entries.iter().any(|e| e.name.display == name))
            .await;
        milliseconds.push(started.elapsed().as_secs_f64() * 1000.0);
    }
    assert_watching(&h);
    milliseconds.sort_by(f64::total_cmp);
    let p95 = milliseconds[(milliseconds.len() * 95).div_ceil(100) - 1];
    println!(
        "WP8 real FSEvents -> application core event before Channel: n={} p95_ms={p95:.3} min_ms={:.3} max_ms={:.3}; write-to-event includes syscall; no per-write flush",
        milliseconds.len(),
        milliseconds[0],
        milliseconds[milliseconds.len() - 1]
    );
    assert!(p95 < 1000.0, "test-environment target <1s");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn local_b31_forward_reach_uses_default_and_small_slices() {
    let directory = fixture();
    for n in 0..10_001 {
        std::fs::write(directory.path().join(format!("item-{n:06}")), b"").unwrap();
    }
    for slice_entries in [None, Some(500)] {
        // An admitted smaller Slice exercises the real forward-stream transfer,
        // rather than merely inspecting rows cached after a single completed scan.
        let mut proposal = BrowserPolicy::proposed_v1(PolicyEpoch(1));
        if let Some(entries) = slice_entries
            && let PolicyValue::Decided(limits) = &mut proposal.slice
        {
            limits.entries = entries;
        }
        let (browser, _clock) = controlled_browser(&proposal);
        let document = browser.document();
        let scheduler = browser.runtime.scheduler.clone();
        let baseline = scheduler.owner_usage(&document.0);
        let h = Harness::using(directory.path(), browser).await;
        local_sync(&h).test_freeze_wake_detector();
        // Hold the independent watcher so fseventsd startup/teardown is not
        // part of this forward-stream and original-payment regression.
        let release = local_sync(&h).test_hold_startup();
        let traversal_started = Instant::now();
        h.observe(false);
        let mut names = HashSet::new();
        loop {
            h.wait_driven(|f| f.status.is_some()).await;
            let (navigation, view, count) = {
                let feed = h.feed.lock().unwrap();
                for entry in &feed.entries {
                    names.insert(entry.name.display.clone());
                }
                (
                    feed.status.as_ref().map(|s| s.navigation.clone()),
                    feed.view.clone(),
                    feed.ends,
                )
            };
            if names.len() >= baseline::LOCAL_VISIBLE_PER_DIRECTORY {
                break;
            }
            if let (Some(navigation), Some(view)) = (navigation, view)
                && let Some(cursor) = navigation.next
            {
                assert!(matches!(
                    h.command(
                        BrowserCommandKind::Advance,
                        serde_json::json!({
                    "view":view,"intent":{"kind":"next","cursor":cursor}})
                    ),
                    BrowserReceiptOutcome::Advanced { .. }
                ));
                h.wait_driven(|f| f.ends > count).await;
            } else {
                h.wait_driven(|f| {
                    f.ends > count
                        || f.status
                            .as_ref()
                            .is_some_and(|s| s.navigation.next.is_some())
                })
                .await;
            }
        }
        if std::env::var_os("PRISENA_PSC_B31_MEASURE").is_some() {
            println!(
                "PSC_B31 traversal_ms={:.3} slice={}",
                traversal_started.elapsed().as_secs_f64() * 1000.0,
                slice_entries.map_or("default".to_owned(), |entries| entries.to_string())
            );
        }
        {
            let state = h.browser.state.lock().unwrap();
            let Engine::Local(browser) = state.engine.as_ref().unwrap() else {
                panic!("local")
            };
            assert_eq!(
                browser.test_recognition_cache_work(),
                0,
                "10k-row traversal without a recognizer must not build recognition slots"
            );
            let policy = browser.scheduler.policy();
            assert!(
                browser.scheduler.usage().file_descriptors
                    <= policy.scheduler.per_root.file_descriptors
            );
        }
        h.wait_idle().await;
        let watch = local_sync(&h).test_control().unwrap();
        h.browser.remove_root("root-test");
        drop(release);
        h.drive_until(|| scheduler.owner_usage(&document.0) == baseline)
            .await;
        assert_eq!(scheduler.owner_usage(&document.0), baseline);
        assert_eq!(
            watch.test_native_starts(),
            0,
            "released startup must not contact fseventsd"
        );
    }
}

fn assert_continuation_fd_charge(total: u32, root_and_watchers: u32, envelope: u32, stream: u32) {
    assert!(stream > 0, "the real directory stream has its own FD debit");
    assert!(envelope >= stream);
    assert_eq!(
        total.checked_sub(root_and_watchers),
        Some(envelope),
        "continuation must add its original FD payment beyond Root/watcher baseline"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn local_b31_idle_continuation_pays_beyond_watchers_until_last_owner() {
    let directory = fixture();
    for n in 0..1001 {
        std::fs::write(directory.path().join(format!("item-{n:05}")), b"").unwrap();
    }
    let mut proposal = BrowserPolicy::proposed_v1(PolicyEpoch(1));
    if let PolicyValue::Decided(limits) = &mut proposal.slice {
        limits.entries = 500;
    }
    let policy = Policy::resolve(&proposal).unwrap();
    let clock: Arc<dyn BrowserClock> = Arc::new(MonotonicBrowserClock::new());
    let h = Harness::using(
        directory.path(),
        ApplicationBrowser::with_runtime(Arc::new(Runtime {
            scheduler: Scheduler::new(policy, clock.now()),
            clock,
        }))
        .unwrap(),
    )
    .await;
    let view = h.observe(false);
    // FSEventStreamStart runs beside the scan; holding it keeps the admitted
    // watch's reservation constant across the measurement, whatever its outcome.
    let release = local_sync(&h).test_hold_startup();
    let scheduler = h.browser.runtime.scheduler.clone();
    // Always include an eight-FD watcher-like baseline, even when fseventsd
    // cannot start in a sandbox. A real watch's additional reservation, if
    // present, also remains in the measured baseline throughout this test.
    let watcher_floor = {
        let state = h.browser.state.lock().unwrap();
        let Engine::Local(browser) = state.engine.as_ref().unwrap() else {
            panic!("local")
        };
        let binding = &browser.view(&h.document.0, &view).unwrap().0.directory;
        scheduler
            .reserve(
                Account::observation(binding, None),
                LiveResources {
                    file_descriptors: 8,
                    ..Default::default()
                },
            )
            .unwrap()
    };
    let (continuation, original_payment) = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            h.browser.pump();
            {
                let mut state = h.browser.state.lock().unwrap();
                let Engine::Local(browser) = state.engine.as_mut().unwrap() else {
                    panic!("local")
                };
                if let Some(owned) = browser.test_take_idle_continuation(&h.document.0, &view) {
                    let (_, reconcile, _) = browser.view(&h.document.0, &view).unwrap();
                    assert_eq!(browser.stats().running, 0);
                    assert_eq!(reconcile.coverage.observed_entries, 500);
                    assert!(matches!(
                        reconcile.coverage.traversal,
                        BrowserTraversal::Partial {
                            restart_required: false,
                            ..
                        }
                    ));
                    break owned;
                }
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await
    .expect("Slice ends and only the real continuation owns its stream");
    // No more pump turns: the original Slice is joined, and no new Slice can
    // acquire a stream while we inspect this exact ownership boundary.
    let stream_payment = continuation.test_stream_payment();
    let stream_fds = stream_payment.live_resources().file_descriptors;
    assert_eq!(stream_fds, 1);
    let envelope_fds = original_payment.resources().file_descriptors;
    let first_owner = Arc::new(Mutex::new((continuation, original_payment)));
    let last_owner = first_owner.clone();
    scheduler.collect_retired();
    let with_stream = scheduler.usage().file_descriptors;
    drop(first_owner);
    assert_eq!(stream_payment.live_resources().file_descriptors, stream_fds);
    assert_eq!(scheduler.usage().file_descriptors, with_stream);
    drop(last_owner);
    scheduler.collect_retired();
    let root_and_watchers = scheduler.usage().file_descriptors;
    assert_eq!(stream_payment.live_resources(), LiveResources::default());
    assert_continuation_fd_charge(with_stream, root_and_watchers, envelope_fds, stream_fds);
    assert_eq!(scheduler.usage().file_descriptors - root_and_watchers, 0);
    println!(
        "B31 continuation-only: total={with_stream}, Root/watchers={root_and_watchers}, envelope={envelope_fds}, stream={stream_fds}; last owner -> extra=0"
    );

    // Real no-stream counterexample: the old total > Pass bound still passes,
    // but the SAME additional-payment assertion must reject this state.
    assert!(root_and_watchers > policy.scheduler.per_pass.file_descriptors);
    let no_stream = std::panic::catch_unwind(|| {
        assert_continuation_fd_charge(
            root_and_watchers,
            root_and_watchers,
            envelope_fds,
            stream_fds,
        );
    });
    assert!(
        no_stream.is_err(),
        "no-stream counterexample must fail the new FD assertion"
    );
    drop(watcher_floor);
    // Release the owner while the startup is still held, then let it run: the
    // startup fence refuses before FSEventStreamStart, so the watch returns
    // its payment without waiting on fseventsd, however loaded it is.
    let watch = local_sync(&h)
        .test_control()
        .expect("the held startup was admitted and paid");
    h.browser.remove_root("root-test");
    drop(release);
    tokio::time::timeout(Duration::from_secs(5), async {
        while scheduler.usage().file_descriptors > 0 {
            scheduler.collect_retired();
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await
    .expect("Root and real watcher also release their original FD payment");
    assert_eq!(
        watch.test_native_starts(),
        0,
        "a released watch never reaches FSEventStreamStart"
    );
}

async fn spelling_refresh(real_feed: bool) {
    let directory = fixture();
    std::fs::write(directory.path().join("CaseName"), b"").unwrap();
    std::fs::write(directory.path().join("\u{e9}"), b"").unwrap();
    let h = Harness::new(directory.path()).await;
    h.start(false);
    h.wait(|f| f.entries.len() == 2).await;
    if real_feed {
        wait_tracked(&h).await;
    }
    std::fs::rename(
        directory.path().join("CaseName"),
        directory.path().join("casename"),
    )
    .unwrap();
    std::fs::rename(
        directory.path().join("\u{e9}"),
        directory.path().join("temporary"),
    )
    .unwrap();
    std::fs::rename(
        directory.path().join("temporary"),
        directory.path().join("e\u{301}"),
    )
    .unwrap();
    if !real_feed {
        h.inject(InvalidationReason::Changed, 1);
    }
    h.wait(|f| {
        f.entries.len() == 2
            && f.entries.iter().any(|e| e.name.display == "casename")
            && f.entries.iter().any(|e| e.name.display == "e\u{301}")
            && f.entries
                .iter()
                .all(|e| e.name.display != "CaseName" && e.name.display != "\u{e9}")
    })
    .await;
}

fn assert_watching(h: &Harness) {
    let state = h.browser.state.lock().unwrap();
    let Engine::Local(browser) = state.engine.as_ref().unwrap() else {
        panic!("local")
    };
    assert!(
        browser.driver().driver.sync().unwrap().watching(),
        "real FSEvents unavailable in this environment"
    );
}

/// The first rows may precede FSEventStreamStart. Observed without a polling
/// reason follows only that stream's completed post-start re-baseline.
async fn wait_tracked(h: &Harness) {
    h.wait(|f| {
        f.status.as_ref().is_some_and(|s| {
            s.freshness.state == BrowserFreshnessState::Observed
                && s.navigation.qualification.reason.is_none()
        })
    })
    .await;
    assert_watching(h);
}

fn local_sync(h: &Harness) -> Arc<super::super::driver::local::LocalSync> {
    let state = h.browser.state.lock().unwrap();
    let Engine::Local(browser) = state.engine.as_ref().unwrap() else {
        panic!("local")
    };
    browser.driver().driver.sync().unwrap().clone()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn review_local_modes_reach_the_application_pump_and_sleep_is_capped() {
    let directory = fixture();
    std::fs::write(directory.path().join("item"), b"one").unwrap();
    let h = Harness::new(directory.path()).await;
    let sync = local_sync(&h);
    let release = sync.test_hold_startup();
    let view = h.observe(false);
    h.wait_with_pump(|f| !f.entries.is_empty()).await;
    for _ in 0..100 {
        h.browser.pump();
        let idle = {
            let state = h.browser.state.lock().unwrap();
            with_engine!(
                state.engine.as_ref().unwrap(),
                browser,
                browser.stats().running == 0
            )
        };
        if idle {
            break;
        }
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    for mode in 0..4 {
        if mode < 2 {
            sync.test_started_watch(mode == 1);
        } else {
            sync.test_polling(if mode == 2 {
                BrowserQualificationReason::LocalWatchUnavailablePolling
            } else {
                BrowserQualificationReason::LocalNetworkVolumePolling
            });
        }
        h.browser.pump();
        let mut interval = h.browser.pump_interval();
        for _ in 0..16 {
            if !interval.is_zero() {
                break;
            }
            tokio::task::yield_now().await;
            h.browser.pump();
            interval = h.browser.pump_interval();
        }
        assert!(
            !interval.is_zero() && interval <= Duration::from_secs(5),
            "a settled application's consecutive ready deadlines must be bounded"
        );
        let state = h.browser.state.lock().unwrap();
        let Engine::Local(browser) = state.engine.as_ref().unwrap() else {
            panic!("local")
        };
        let now = h.browser.runtime.clock.now();
        let due = browser.next_deadline().unwrap();
        let expected = if mode < 2 { 60_000 } else { 5_000 };
        assert!(
            due.0 > now.0 + expected - 1000 && due.0 <= now.0 + expected,
            "adapter mode {mode} must select its source cadence"
        );
        assert!(
            browser
                .view(&h.document.0, &view)
                .unwrap()
                .1
                .coverage
                .observed_entries
                > 0
        );
    }
    sync.test_control()
        .unwrap()
        .request_stop(StopReason::OwnerReleased);
    h.browser.close();
    release.send(()).unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn review_local_system_wake_is_detected_within_the_pump_sleep_cap() {
    let directory = fixture();
    std::fs::write(directory.path().join("item"), b"one").unwrap();
    // No source deadline advances: only the injected suspended-clock offset
    // can invalidate this view. The production pump's 5 s cap detects it.
    let tick = Arc::new(AtomicU64::new(0));
    let time = tick.clone();
    let clock: Arc<dyn BrowserClock> = Arc::new(move || Tick(time.load(Ordering::Acquire)));
    let policy = Policy::resolve(&BrowserPolicy::proposed_v1(PolicyEpoch(1))).unwrap();
    let h = Harness::using(
        directory.path(),
        ApplicationBrowser::with_runtime(Arc::new(Runtime {
            scheduler: Scheduler::new(policy, Tick(0)),
            clock,
        }))
        .unwrap(),
    )
    .await;
    let sync = local_sync(&h);
    let release = sync.test_hold_startup();
    h.observe(false);
    h.wait_with_pump(|f| !f.entries.is_empty()).await;
    sync.test_polling(BrowserQualificationReason::LocalWatchUnavailablePolling);
    h.browser.start();
    tokio::time::sleep(Duration::from_millis(100)).await;
    std::fs::write(directory.path().join("item"), b"changed").unwrap();
    tick.store(10, Ordering::Release); // orders new evidence, still before the 5 s source deadline
    sync.test_system_wake(); // no notify: model an OS wake while uptime is stopped
    tokio::time::timeout(
        Duration::from_secs(10),
        h.wait(|f| f.entries.iter().any(|e| e.size == Some(7))),
    )
    .await
    .expect("system-wake rebaseline must not wait a 60/300/600 s cadence");
    sync.test_control()
        .unwrap()
        .request_stop(StopReason::OwnerReleased);
    h.browser.close();
    release.send(()).unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn fake_cr3_polling_reasons_survive_observed_rounds_status_and_complete() {
    for reason in [
        BrowserQualificationReason::LocalNetworkVolumePolling,
        BrowserQualificationReason::LocalWatchUnavailablePolling,
    ] {
        let directory = fixture();
        std::fs::write(directory.path().join("item"), b"one").unwrap();
        let (browser, clock) = controlled_browser(&BrowserPolicy::proposed_v1(PolicyEpoch(1)));
        let h = Harness::using(directory.path(), browser).await;
        // A synthetic tracked baseline, with no real startup that could later
        // overwrite the injected polling reason. Directory I/O stays real.
        let sync = local_sync(&h);
        sync.test_freeze_wake_detector();
        sync.test_started_watch(true);
        h.observe(false);
        h.wait_driven(|f| {
            f.status
                .as_ref()
                .is_some_and(|s| s.freshness.state == BrowserFreshnessState::Observed)
                && !f.entries.is_empty()
        })
        .await;
        // Synthetic volume/startup finding; the directory reader and delivery
        // path are real. This is not a mounted-network-volume qualification.
        sync.test_polling(reason);
        h.browser.wake.notify_one();
        h.wait_driven(|f| f.standalone_reason == Some(Some(reason)))
            .await;
        for round in 1..=3 {
            // A delivered End precedes actual runner exit. Settle it before
            // injecting the next round, so no real-time dirty retry is needed.
            h.wait_idle().await;
            std::fs::write(directory.path().join("item"), vec![b'x'; 3 + round]).unwrap();
            clock.advance(Duration::from_millis(1));
            h.inject(InvalidationReason::Changed, round as u64);
            h.wait_driven(|f| {
                f.entries.iter().any(|e| e.size == Some((3 + round) as u64))
                    && f.status.as_ref().is_some_and(|s| {
                        s.freshness.state == BrowserFreshnessState::Observed
                            && s.navigation.qualification.reason == Some(reason)
                    })
            })
            .await;
        }
        let (view, sequence) = {
            let feed = h.feed.lock().unwrap();
            let qualification = &feed.status.as_ref().unwrap().navigation.qualification;
            assert_eq!(qualification.server, BrowserQualificationState::Unknown);
            assert_eq!(
                qualification.application,
                BrowserQualificationState::NotQualified
            );
            (feed.view.clone().unwrap(), feed.event_sequence)
        };
        assert!(matches!(
            h.command(
                BrowserCommandKind::Reset,
                serde_json::json!({
                    "view":view,"lastAppliedSequence":sequence,"reason":"deliveryReconnect"
                })
            ),
            BrowserReceiptOutcome::ResetAccepted { .. }
        ));
        h.wait_driven(|f| {
            f.view.as_ref().is_some_and(|v| v.epoch > view.epoch)
                && f.complete_reason == Some(Some(reason))
        })
        .await;
        assert_eq!(local_sync(&h).polling_reason(), Some(reason));
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "real FSEvents recovery on the next native activation; library/adapter evidence only"]
async fn native_wp8_activation_retries_tracking_and_clears_polling_reason() {
    let directory = fixture();
    std::fs::write(directory.path().join("item"), b"one").unwrap();
    let h = Harness::new(directory.path()).await;
    h.start(false);
    h.wait(|f| !f.entries.is_empty()).await;
    // Let the initial startup finish before replacing it with a synthetic
    // failure; a late real start would otherwise clear that reason.
    wait_tracked(&h).await;
    let sync = local_sync(&h);
    sync.test_polling(BrowserQualificationReason::LocalWatchUnavailablePolling);
    h.browser.wake.notify_one();
    h.wait(|f| {
        f.status.as_ref().is_some_and(|s| {
            s.navigation.qualification.reason
                == Some(BrowserQualificationReason::LocalWatchUnavailablePolling)
        })
    })
    .await;
    let view = h.feed.lock().unwrap().view.clone().unwrap();
    let mut request = observe(1);
    request["existing"] = serde_json::to_value(view).unwrap();
    request["directory"] = serde_json::json!({"kind":"existingObservation"});
    assert!(matches!(
        h.command(BrowserCommandKind::Gesture, request),
        BrowserReceiptOutcome::Observed { .. }
    ));
    h.wait(|f| {
        f.status
            .as_ref()
            .is_some_and(|s| s.navigation.qualification.reason.is_none())
    })
    .await;
    assert_watching(&h);
}

#[derive(Clone, Copy, PartialEq)]
enum HeldStart {
    /// Deterministic startup success; no platform IPC in the semantic test.
    Scripted,
    /// Requires a real stream: the SinceNow re-baseline restores tracking.
    Tracking,
    /// Released after advancing past the first prepare's startup deadline.
    PastDeadline,
}

/// FSEventStreamStart is a synchronous fseventsd IPC (0.2–2.3 s under the
/// parallel suite). Hold it: the first window must still arrive, without a
/// tracking claim, and one bounded post-start calibration must find a change
/// made after the first scan but before the SinceNow stream existed.
async fn held_watcher_start(expect: HeldStart) {
    let directory = fixture();
    for n in 0..3 {
        std::fs::write(directory.path().join(format!("before-{n}")), b"").unwrap();
    }
    // Keep periodic calibration out of the counted interval: only the
    // post-start follow-up may begin another Pass.
    let mut proposal = BrowserPolicy::proposed_v1(PolicyEpoch(1));
    if let PolicyValue::Decided(limits) = &mut proposal.calibration {
        limits.visible_interval = Duration::from_secs(600);
    }
    let wall = Duration::from_secs(1);
    if expect == HeldStart::PastDeadline
        && let PolicyValue::Decided(limits) = &mut proposal.slice
    {
        limits.wall = wall;
    }
    let realtime = expect == HeldStart::Tracking;
    let (browser, clock) = if realtime {
        let clock: Arc<dyn BrowserClock> = Arc::new(MonotonicBrowserClock::new());
        let policy = Policy::resolve(&proposal).unwrap();
        (
            ApplicationBrowser::with_runtime(Arc::new(Runtime {
                scheduler: Scheduler::new(policy, clock.now()),
                clock,
            }))
            .unwrap(),
            None,
        )
    } else {
        let (browser, clock) = controlled_browser(&proposal);
        (browser, Some(clock))
    };
    let h = Harness::using(directory.path(), browser).await;
    let sync = local_sync(&h);
    if !realtime {
        sync.test_freeze_wake_detector();
    }
    if expect != HeldStart::Tracking {
        sync.test_start_result(Ok(()));
    }
    let release = sync.test_hold_startup();
    let view = h.observe(false);
    let started = Instant::now();
    let mut passes = Vec::new();
    h.drive_until_mode(realtime, || {
        let (running, _, _) = h.turn(&view, &mut passes);
        !running
            && h.feed.lock().unwrap().status.as_ref().is_some_and(|s| {
                s.coverage.observed_entries == 3
                    && matches!(
                        s.coverage.traversal,
                        BrowserTraversal::CompletedTraversal { .. }
                    )
            })
    })
    .await;
    // End publication precedes JoinHandle completion. Finish that runner
    // before advancing time or releasing startup; otherwise its late cleanup
    // can schedule the new dirty baseline at a still-frozen future deadline.
    h.wait_idle().await;
    let first_window_ms = started.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(passes.len(), 1);
    assert!(!sync.watching() && sync.polling_reason().is_none());
    {
        let feed = h.feed.lock().unwrap();
        assert_eq!(feed.entries.len(), 3);
        let status = feed.status.as_ref().unwrap();
        assert_eq!(
            status.freshness.state,
            BrowserFreshnessState::CatchingUp,
            "rows are observation evidence, not a tracked view"
        );
        assert_eq!(status.navigation.qualification.reason, None);
    }
    // After the first scan, before Start returns true: SinceNow never reports it.
    std::fs::write(directory.path().join("between"), b"x").unwrap();
    let held_time = if expect == HeldStart::PastDeadline {
        wall + wall / 4
    } else {
        Duration::from_millis(300)
    };
    if let Some(clock) = clock {
        clock.advance(held_time);
    } else {
        tokio::time::sleep(held_time).await;
    }
    h.turn(&view, &mut passes);
    let held_history = {
        let feed = h.feed.lock().unwrap();
        assert_eq!(passes.len(), 1, "no follow-up while the watcher starts");
        assert!(feed.entries.iter().all(|e| e.name.display != "between"));
        assert_eq!(
            feed.status.as_ref().unwrap().freshness.state,
            BrowserFreshnessState::CatchingUp
        );
        feed.history.len()
    };
    release.send(()).unwrap();
    let mut gaps = Vec::new();
    h.drive_until_mode(realtime, || {
        let (running, dirty, gap) = h.turn(&view, &mut passes);
        if let Some(gap) = gap
            && gaps.last() != Some(&gap)
        {
            gaps.push(gap);
        }
        let (observed, reason, found) = {
            let feed = h.feed.lock().unwrap();
            let status = feed.status.as_ref().unwrap();
            (
                status.freshness.state == BrowserFreshnessState::Observed,
                status.navigation.qualification.reason,
                feed.entries.iter().any(|e| e.name.display == "between"),
            )
        };
        if observed && reason.is_none() {
            // A tracking claim needs a started stream and a completed Pass
            // that began after that stream's re-baseline invalidation.
            assert!(sync.watching(), "tracking claimed without a stream");
            assert!(
                passes.len() > 1 && !running && dirty == 0,
                "tracking claimed before the post-start baseline: {passes:?}"
            );
        }
        observed
            && !running
            && dirty == 0
            && (sync.watching() || sync.polling_reason().is_some())
            && found
    })
    .await;
    assert_eq!(passes.len(), 2, "exactly one bounded follow-up: {passes:?}");
    let feed = h.feed.lock().unwrap();
    assert!(
        feed.history[..held_history]
            .iter()
            .all(|(state, reason)| *state != BrowserFreshnessState::Observed || reason.is_some()),
        "no tracking claim before startup: {:?}",
        feed.history
    );
    let reason = feed
        .status
        .as_ref()
        .unwrap()
        .navigation
        .qualification
        .reason;
    drop(feed);
    match expect {
        HeldStart::Scripted => {
            assert!(sync.watching());
            assert_eq!(reason, None);
            assert!(gaps.contains(&InvalidationReason::CheckpointExpired));
            assert_eq!(sync.test_control().unwrap().test_native_starts(), 0);
        }
        HeldStart::Tracking => {
            assert_watching(&h);
            assert_eq!(reason, None);
            assert!(
                gaps.contains(&InvalidationReason::CheckpointExpired),
                "SinceNow re-baseline: {gaps:?}"
            );
        }
        HeldStart::PastDeadline => {
            // The original startup fence still fails late, unchanged CR-3.
            assert!(!sync.watching());
            assert_eq!(
                reason,
                Some(BrowserQualificationReason::LocalWatchUnavailablePolling)
            );
            assert!(
                gaps.contains(&InvalidationReason::WatchUnavailable),
                "{gaps:?}"
            );
        }
    }
    println!(
        "WP8 held FSEventStreamStart: first_window_ms={first_window_ms:.3} while held; passes={} gaps={gaps:?} reason={reason:?}",
        passes.len()
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn local_wp8_held_watcher_start_does_not_delay_first_window() {
    held_watcher_start(HeldStart::Scripted).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn local_wp8_held_start_past_deadline_keeps_cr3_polling() {
    held_watcher_start(HeldStart::PastDeadline).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "real FSEvents startup after a held first window; platform evidence"]
async fn native_wp8_held_watcher_start_rebaselines_after_stream_start() {
    held_watcher_start(HeldStart::Tracking).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn fake_changed_hint_b22_reconciles_actual_case_and_normalization_spelling() {
    spelling_refresh(false).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "real FSEvents through the application adapter; APFS platform evidence"]
async fn native_wp8_spelling_refresh() {
    spelling_refresh(true).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "real FSEvents RootChanged through the application adapter"]
async fn native_wp8_root_changed_refuses_replacement() {
    let directory = fixture();
    let root = directory.path().join("root");
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("item"), b"").unwrap();
    let h = Harness::new(&root).await;
    h.start(false);
    h.wait(|f| !f.entries.is_empty()).await;
    wait_tracked(&h).await;
    std::fs::rename(&root, directory.path().join("moved")).unwrap();
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("item"), b"replacement").unwrap();
    h.wait(|f| matches!(f.status.as_ref().map(|s| &s.freshness.state), Some(BrowserFreshnessState::Paused { issue }) if issue.code == BrowserErrorCode::ContinuationInvalid)).await;
}
