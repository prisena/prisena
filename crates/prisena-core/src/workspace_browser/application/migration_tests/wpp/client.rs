//! A Channel-shaped consumer of the real application adapter: it applies
//! Complete/segmented snapshots and patches per lease, acknowledges only
//! after applying, and answers ResetRequired/Aborted, as the WebView port
//! does. Commands use the native Gesture/Observe/Advance entry points.
use super::*;
use std::collections::HashMap;
use std::time::Instant;

#[derive(Default)]
pub(super) struct Feed {
    pub entries: Vec<BrowserEntry>,
    pub status: Option<BrowserViewStatus>,
    pub view: Option<BrowserViewRef>,
    /// Committed content events (Complete, segmented End, Patch).
    pub content: usize,
    pub events: usize,
    pub event_bytes: usize,
    pub last_content: Option<Instant>,
    staged: Option<(BrowserSnapshotId, Vec<BrowserEntry>, BrowserViewStatus)>,
}

impl Feed {
    pub fn recognized(&self) -> bool {
        !self.entries.is_empty()
            && self.entries.iter().all(|e| {
                !matches!(
                    e.recognition,
                    BrowserRecognition::Unknown | BrowserRecognition::Checking
                )
            })
    }
    pub fn first_name(&self) -> Option<&str> {
        self.entries.first().map(|e| e.name.display.as_str())
    }
}

pub(super) type Feeds = Arc<Mutex<HashMap<String, Feed>>>;

pub(super) struct Client {
    pub browser: Arc<ApplicationBrowser>,
    pub document: BrowserDocument,
    pub feeds: Feeds,
    controls: Arc<Mutex<()>>,
}

fn next_sequence(browser: &ApplicationBrowser) -> u64 {
    browser.state.lock().unwrap().receipts.high_water + 1
}

impl Client {
    pub fn new(browser: Arc<ApplicationBrowser>) -> Self {
        let document = browser.document();
        Self {
            browser,
            document,
            feeds: Arc::default(),
            controls: Arc::default(),
        }
    }

    fn sink(&self) -> BrowserEventSink {
        let weak = Arc::downgrade(&self.browser);
        let document = self.document.clone();
        let feeds = self.feeds.clone();
        let controls = self.controls.clone();
        Arc::new(move |event| {
            let view = BrowserViewRef {
                lease: event.lease.clone(),
                epoch: event.epoch,
            };
            let bytes = serde_json::to_vec(&event).map_or(0, |b| b.len());
            let mut reset: Option<(BrowserResetReason, Option<BrowserResetId>)> = None;
            let mut acknowledge = false;
            {
                let mut feeds = feeds.lock().unwrap();
                let feed = feeds.entry(event.lease.0.clone()).or_default();
                feed.events += 1;
                feed.event_bytes += bytes;
                match event.body {
                    BrowserEventBody::Snapshot { snapshot } => match snapshot {
                        BrowserSnapshot::Complete { window } => {
                            feed.entries = window.entries;
                            feed.status = Some(window.status);
                            acknowledge = true;
                        }
                        BrowserSnapshot::Begin {
                            snapshot_id,
                            status,
                            ..
                        } => feed.staged = Some((snapshot_id, Vec::new(), status)),
                        BrowserSnapshot::Chunk {
                            snapshot_id,
                            entries,
                            ..
                        } => {
                            if let Some((id, staged, _)) = &mut feed.staged
                                && *id == snapshot_id
                            {
                                staged.extend(entries);
                            }
                        }
                        BrowserSnapshot::End { snapshot_id } => {
                            if let Some((id, entries, status)) = feed.staged.take()
                                && id == snapshot_id
                            {
                                feed.entries = entries;
                                feed.status = Some(status);
                                acknowledge = true;
                            }
                        }
                        BrowserSnapshot::Aborted { .. } => {
                            feed.staged = None;
                            reset = Some((BrowserResetReason::SnapshotAborted, None));
                        }
                    },
                    BrowserEventBody::Patch { patch } => {
                        for removal in patch.removals {
                            feed.entries.retain(|e| e.display_id != removal.display_id);
                        }
                        for entry in patch.upserts {
                            feed.entries.retain(|e| e.display_id != entry.display_id);
                            feed.entries.push(entry);
                        }
                        let position: HashMap<&str, usize> = patch
                            .order
                            .iter()
                            .enumerate()
                            .map(|(i, id)| (id.0.as_str(), i))
                            .collect();
                        feed.entries
                            .retain(|e| position.contains_key(e.display_id.0.as_str()));
                        feed.entries
                            .sort_by_key(|e| position[e.display_id.0.as_str()]);
                        feed.status = Some(patch.status);
                        acknowledge = true;
                    }
                    BrowserEventBody::Status { status } => {
                        acknowledge = status.committed_view.is_some();
                        feed.status = Some(status.state);
                    }
                    BrowserEventBody::ResetRequired { reset: required } => {
                        reset = Some((required.reason, Some(required.reset_id)));
                    }
                }
                if acknowledge {
                    feed.view = Some(view.clone());
                    feed.content += 1;
                    feed.last_content = Some(Instant::now());
                }
            }
            let Some(browser) = weak.upgrade() else {
                return true;
            };
            let _control = controls.lock().unwrap();
            if let Some((reason, reset_id)) = reset {
                browser.command(
                    &document,
                    BrowserCommandKind::Reset,
                    &serde_json::to_value(BrowserResetRequest {
                        request_sequence: next_sequence(&browser),
                        view,
                        last_applied_sequence: event.sequence,
                        reason,
                        reset_id,
                    })
                    .unwrap(),
                    None,
                    Ok(()),
                );
            } else if acknowledge {
                browser.command(
                    &document,
                    BrowserCommandKind::Ack,
                    &serde_json::json!({"requestSequence": next_sequence(&browser),
                        "view": view, "sequence": event.sequence}),
                    None,
                    Ok(()),
                );
            }
            true
        })
    }

    pub fn command(&self, kind: BrowserCommandKind, mut value: Value) -> BrowserReceiptOutcome {
        let _control = self.controls.lock().unwrap();
        value["requestSequence"] = next_sequence(&self.browser).into();
        outcome(
            self.browser
                .command(&self.document, kind, &value, None, Ok(())),
        )
    }

    fn observe_with(&self, request: Value) -> BrowserViewRef {
        let sink = self.sink();
        let _control = self.controls.lock().unwrap();
        let mut request = request;
        request["requestSequence"] = next_sequence(&self.browser).into();
        let receipt = self.browser.command(
            &self.document,
            BrowserCommandKind::Gesture,
            &request,
            Some(sink),
            Ok(()),
        );
        match outcome(receipt) {
            BrowserReceiptOutcome::Observed { view } => view,
            other => panic!("observe refused: {other:?}"),
        }
    }

    /// A native browsing gesture on the Root (the Explorer's first display).
    pub fn observe_root(&self, rows: u32) -> BrowserViewRef {
        let mut request = observe(1);
        request["windowRows"] = rows.into();
        self.observe_with(request)
    }

    /// Disclose a directory row: the Explorer's Expand gesture.
    pub fn expand(
        &self,
        parent: &BrowserViewRef,
        entry: &BrowserEntry,
        rows: u32,
    ) -> BrowserViewRef {
        // The Explorer names the parent's current committed view epoch.
        let parent = self
            .feed(parent, |f| f.view.clone())
            .unwrap_or_else(|| parent.clone());
        let mut request = observe(1);
        request["windowRows"] = rows.into();
        request["interest"] = "expandedDirectory".into();
        request["directory"] = serde_json::json!({"kind": "entry", "view": parent,
            "displayId": entry.display_id, "directoryBindingEpoch": entry.directory_binding_epoch});
        self.observe_with(request)
    }

    /// The Explorer's Refresh gesture on an existing observation.
    pub fn refresh(&self, view: &BrowserViewRef, rows: u32) {
        let current = self
            .feed(view, |f| f.view.clone())
            .unwrap_or_else(|| view.clone());
        let mut request = observe(1);
        request["windowRows"] = rows.into();
        request["existing"] = serde_json::to_value(&current).unwrap();
        request["directory"] = serde_json::json!({"kind": "existingObservation"});
        request["freshness"] = "explicitRetry".into();
        request["activation"] = "activateForBrowsing".into();
        let _control = self.controls.lock().unwrap();
        request["requestSequence"] = next_sequence(&self.browser).into();
        let receipt = self.browser.command(
            &self.document,
            BrowserCommandKind::Gesture,
            &request,
            None,
            Ok(()),
        );
        assert!(
            matches!(
                outcome(receipt.clone()),
                BrowserReceiptOutcome::Observed { .. }
            ),
            "{receipt:?}"
        );
    }

    /// Show More: Advance to the next window. False when none is offered.
    pub fn next(&self, view: &BrowserViewRef) -> bool {
        let Some((current, cursor)) = self.feed(view, |f| {
            Some((f.view.clone()?, f.status.as_ref()?.navigation.next.clone()?))
        }) else {
            return false;
        };
        matches!(
            self.command(
                BrowserCommandKind::Advance,
                serde_json::json!({"view": current, "intent": {"kind": "next", "cursor": cursor}}),
            ),
            BrowserReceiptOutcome::Advanced { .. }
        )
    }

    pub fn feed<T>(&self, view: &BrowserViewRef, read: impl FnOnce(&Feed) -> T) -> T {
        let mut feeds = self.feeds.lock().unwrap();
        read(feeds.entry(view.lease.0.clone()).or_default())
    }

    /// Poll every millisecond until `ready` holds; None after `limit`.
    pub async fn wait(
        &self,
        view: &BrowserViewRef,
        limit: Duration,
        ready: impl Fn(&Feed) -> bool,
    ) -> Option<f64> {
        let started = Instant::now();
        while started.elapsed() < limit {
            if self.feed(view, &ready) {
                return Some(started.elapsed().as_secs_f64() * 1000.0);
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        None
    }

    /// Core-side Pass state of this lease: (latest enumeration, running).
    /// The lease's current committed view epoch (resets start new epochs).
    pub fn current(&self, view: &BrowserViewRef) -> BrowserViewRef {
        self.feed(view, |f| f.view.clone())
            .unwrap_or_else(|| view.clone())
    }

    pub fn pass(&self, view: &BrowserViewRef) -> (Option<PassId>, bool) {
        let view = &self.current(view);
        let state = self.browser.state.lock().unwrap();
        let Some(engine) = state.engine.as_ref() else {
            return (None, false);
        };
        with_engine!(engine, browser, {
            browser
                .view(&self.document.0, view)
                .map(|(_, r, _)| (r.enumeration, r.pass.is_some()))
                .unwrap_or((None, false))
        })
    }

    /// The core's current coverage of this lease (what the next delivered
    /// status will carry), independent of event delivery.
    pub fn core_coverage(&self, view: &BrowserViewRef) -> Option<BrowserCoverage> {
        let view = &self.current(view);
        let state = self.browser.state.lock().unwrap();
        let engine = state.engine.as_ref()?;
        with_engine!(engine, browser, {
            browser
                .view(&self.document.0, view)
                .ok()
                .map(|(_, r, _)| r.coverage.clone())
        })
    }

    pub fn stats(&self) -> Option<crate::workspace_browser::browser::BrowserStats> {
        let state = self.browser.state.lock().unwrap();
        state
            .engine
            .as_ref()
            .map(|engine| with_engine!(engine, browser, browser.stats()))
    }
}
