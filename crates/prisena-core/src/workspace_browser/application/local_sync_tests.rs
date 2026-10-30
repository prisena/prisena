//! Real Local filesystem/application adapter. Tests named fake_* inject feed
//! failures; native_* require real process-local FSEvents, never a Browser Mock.
use super::tests::{observe, outcome, service};
use super::*;
use std::collections::HashSet;
use std::path::Path;
use std::time::Instant;
#[cfg(feature = "storage-browser-measurements")]
mod measurements;

fn fixture() -> tempfile::TempDir {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/wp8-checks");
    std::fs::create_dir_all(&path).unwrap();
    tempfile::Builder::new()
        .prefix("local-")
        .tempdir_in(path)
        .unwrap()
}

#[derive(Default)]
struct Feed {
    entries: Vec<BrowserEntry>,
    status: Option<BrowserViewStatus>,
    view: Option<BrowserViewRef>,
    event_sequence: u64,
    ends: usize,
    complete_reason: Option<Option<BrowserQualificationReason>>,
    standalone_reason: Option<Option<BrowserQualificationReason>>,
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
    fn start(&self, deferred: bool) -> BrowserViewRef {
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
        self.browser.start();
        view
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

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn fake_gaps_are_explicit_bounded_and_do_not_block_foreground_progress() {
    let directory = fixture();
    for n in 0..1000 {
        std::fs::write(directory.path().join(format!("item-{n:05}")), b"").unwrap();
    }
    let h = Harness::new(directory.path()).await;
    h.start(false);
    h.wait(|f| f.entries.len() == 50).await;
    let view = h.feed.lock().unwrap().view.clone().unwrap();
    for reason in [
        InvalidationReason::Overflow,
        InvalidationReason::Wake,
        InvalidationReason::CheckpointExpired,
    ] {
        for id in 1..100 {
            h.inject(reason, id);
        }
        let state = h.browser.state.lock().unwrap();
        let Engine::Local(browser) = state.engine.as_ref().unwrap() else {
            panic!("local")
        };
        let (_, reconcile, _) = browser.view(&h.document.0, &view).unwrap();
        assert!(reconcile.feed_gap.is_some());
        assert!(reconcile.dirty_count() <= 2);
        assert!(browser.stats().resident <= browser.scheduler.policy().projection.resident.count);
    }
    h.wait(|f| f.entries.len() == 50).await;
    assert!(h.feed.lock().unwrap().ends > 0);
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
async fn local_b31_forward_reach_and_paid_streams() {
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
        let policy = Policy::resolve(&proposal).unwrap();
        let clock: Arc<dyn BrowserClock> = Arc::new(MonotonicBrowserClock::new());
        let browser = ApplicationBrowser::with_runtime(Arc::new(Runtime {
            scheduler: Scheduler::new(policy, clock.now()),
            clock,
        }))
        .unwrap();
        let h = Harness::using(directory.path(), browser).await;
        h.start(false);
        let mut names = HashSet::new();
        tokio::time::timeout(Duration::from_secs(45), async {
            loop {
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
                    h.wait(|f| f.ends > count).await;
                } else {
                    tokio::time::sleep(Duration::from_millis(2)).await;
                }
            }
        })
        .await
        .expect("at least the existing 5,000 visible reach");
        {
            let state = h.browser.state.lock().unwrap();
            let Engine::Local(browser) = state.engine.as_ref().unwrap() else {
                panic!("local")
            };
            let policy = browser.scheduler.policy();
            // Root + the original envelope owning the forward stream, including
            // when transferred into an observation-owned continuation.
            if slice_entries.is_some() {
                assert!(
                    browser.scheduler.usage().file_descriptors
                        > policy.scheduler.per_pass.file_descriptors
                );
            }
            assert!(
                browser.scheduler.usage().file_descriptors
                    <= policy.scheduler.per_root.file_descriptors
            );
        }
        h.browser.remove_root("root-test");
        tokio::time::timeout(Duration::from_secs(20), async {
            while h.browser.runtime.scheduler.usage().file_descriptors > 0 {
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
        })
        .await
        .expect("directory streams keep payment until actual release");
    }
}

async fn spelling_refresh(real_feed: bool) {
    let directory = fixture();
    std::fs::write(directory.path().join("CaseName"), b"").unwrap();
    std::fs::write(directory.path().join("\u{e9}"), b"").unwrap();
    let h = Harness::new(directory.path()).await;
    h.start(false);
    h.wait(|f| f.entries.len() == 2).await;
    if real_feed {
        assert_watching(&h);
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

fn local_sync(h: &Harness) -> Arc<super::super::driver::local::LocalSync> {
    let state = h.browser.state.lock().unwrap();
    let Engine::Local(browser) = state.engine.as_ref().unwrap() else {
        panic!("local")
    };
    browser.driver().driver.sync().unwrap().clone()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn fake_cr3_polling_reasons_survive_observed_rounds_status_and_complete() {
    for reason in [
        BrowserQualificationReason::LocalNetworkVolumePolling,
        BrowserQualificationReason::LocalWatchUnavailablePolling,
    ] {
        let directory = fixture();
        std::fs::write(directory.path().join("item"), b"one").unwrap();
        let h = Harness::new(directory.path()).await;
        h.start(false);
        h.wait(|f| {
            f.status
                .as_ref()
                .is_some_and(|s| s.freshness.state == BrowserFreshnessState::Observed)
                && !f.entries.is_empty()
        })
        .await;
        // Synthetic volume/startup finding; the directory reader and delivery
        // path are real. This is not a mounted-network-volume qualification.
        local_sync(&h).test_polling(reason);
        h.browser.wake.notify_one();
        h.wait(|f| f.standalone_reason == Some(Some(reason))).await;
        for round in 1..=3 {
            std::fs::write(directory.path().join("item"), vec![b'x'; 3 + round]).unwrap();
            h.inject(InvalidationReason::Changed, round as u64);
            h.wait(|f| {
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
        h.wait(|f| {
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
    assert_watching(&h);
    std::fs::rename(&root, directory.path().join("moved")).unwrap();
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("item"), b"replacement").unwrap();
    h.wait(|f| matches!(f.status.as_ref().map(|s| &s.freshness.state), Some(BrowserFreshnessState::Paused { issue }) if issue.code == BrowserErrorCode::ContinuationInvalid)).await;
}
