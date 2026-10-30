//! Complete design §16 properties through StorageBrowser's wire commands.
//! All evidence here is design correctness, never source qualification.

use crate::workspace_browser::contract::*;
use crate::workspace_browser::wire::*;
use std::collections::BTreeSet;
use std::time::Duration;

use super::browser::{BrowserUnderTest, SimWebView};
use super::core::CoreBrowser;
use super::env::{SimEnv, sim_owner};
use super::ledger::lock;
use super::namespace::{LookupBehavior, ObjectId};
use super::profile::{ServerReportedFlavor, SimSourceProfile, StreamFlavor};
use super::rng::for_each_seed;
use super::source::SimSource;

fn profiles() -> Vec<SimSourceProfile> {
    vec![
        SimSourceProfile::ordered_token(),
        SimSourceProfile::ordered_range(),
        SimSourceProfile::unordered_handle(),
        SimSourceProfile::non_resumable_stream(StreamFlavor::Ftps),
        SimSourceProfile::server_reported(ServerReportedFlavor::ProFtpdHiddenSkip),
        SimSourceProfile::non_resumable_stream(StreamFlavor::Local),
    ]
}

fn policy() -> BrowserPolicy {
    let mut policy = BrowserPolicy::proposed_v1(PolicyEpoch(1));
    if let PolicyValue::Decided(p) = &mut policy.projection {
        p.ui_window.count = 32;
        p.native_batch.count = 8;
        p.resident.count = 64;
        p.pinned.count = 8;
    }
    policy
}

fn source(seed: u64, mut profile: SimSourceProfile, count: usize) -> SimSource {
    let env = SimEnv::new(seed);
    profile.page_entries = env.rng(1).between(3, 7) as usize;
    profile.latency = Duration::from_millis(1);
    profile.cleanup_latency = Duration::from_millis(1);
    profile.retries = 0;
    let source = SimSource::new(
        &env,
        profile,
        LookupBehavior::CaseAndNormalizationInsensitive,
    );
    source
        .namespace
        .populate_files(
            &[],
            (0..count).map(|i| format!("name-{i:07}").into_bytes()),
            7,
        )
        .unwrap();
    source
}

fn outcome(receipt: BrowserCommandReceipt) -> BrowserReceiptOutcome {
    match receipt {
        BrowserCommandReceipt::Sequenced { outcome, .. } => outcome,
        other => panic!("unexpected unsequenced receipt: {other:?}"),
    }
}

fn refused(receipt: BrowserCommandReceipt) -> BrowserCommandRefusal {
    match outcome(receipt) {
        BrowserReceiptOutcome::Refused { refusal } => refusal,
        other => panic!("expected refusal: {other:?}"),
    }
}

struct Fixture {
    source: SimSource,
    browser: CoreBrowser,
    owner: NativeOwner,
    consumer: SimWebView,
    sequence: u64,
    rows: u32,
}
impl Fixture {
    fn new(source: SimSource, policy: BrowserPolicy, rows: u32) -> Self {
        let mut browser = CoreBrowser::new(&source, policy);
        let owner = sim_owner(1, 1);
        browser.register(&owner, &BrowserRootId("root".into()));
        let mut req = request(1);
        req.window_rows = rows;
        let view = observed(browser.observe(&owner, req));
        Self {
            source,
            browser,
            owner,
            consumer: SimWebView::new(&view),
            sequence: 2,
            rows,
        }
    }
    fn seq(&mut self) -> u64 {
        let next = self.sequence;
        self.sequence += 1;
        next
    }
    fn refresh_request(&mut self) -> BrowserObserveRequest {
        let mut req = request(self.seq());
        req.existing = Some(self.consumer.view());
        req.directory = BrowserDirectoryRef::ExistingObservation;
        req.window_rows = self.rows;
        req
    }
    fn refresh(&mut self) {
        self.browser.advance_clock(Duration::from_millis(2));
        let req = self.refresh_request();
        observed(self.browser.observe(&self.owner, req));
    }
    fn consume(&mut self) -> Vec<BrowserEvent> {
        let mut all = Vec::new();
        // An ACK can expose one coalesced target. No source work runs here.
        for _ in 0..16 {
            let events = self.browser.take_events(&self.owner);
            if events.is_empty() {
                return all;
            }
            for event in &events {
                self.consumer
                    .apply(event)
                    .unwrap_or_else(|e| panic!("{e:?}: {event:?}"));
                assert!(self.consumer.window().len() <= self.rows as usize);
            }
            if let Some(ack) = self.consumer.ack(self.sequence) {
                self.sequence += 1;
                assert!(matches!(
                    outcome(self.browser.ack(&self.owner, ack)),
                    BrowserReceiptOutcome::Acknowledged { .. }
                ));
            }
            all.extend(events);
        }
        panic!("delivery did not settle after ACK");
    }
    async fn settle(&mut self) -> Vec<BrowserEvent> {
        self.browser.drive().await;
        let events = self.consume();
        self.truthful();
        events
    }
    fn names(&self) -> BTreeSet<Vec<u8>> {
        self.consumer
            .window()
            .iter()
            .map(|row| hex::decode(&row.name.raw_hex).unwrap())
            .collect()
    }
    fn status(&self) -> &BrowserViewStatus {
        self.consumer.status().expect("published status")
    }
    fn truthful(&self) {
        let (projection, _, _) = self
            .browser
            .inner
            .view(&self.owner, &self.consumer.view())
            .unwrap();
        let ns = &self.source.namespace;
        for row in projection.rows.iter().filter(|r| r.visible) {
            let name = row.native.key.name.bytes();
            let interval = row.evidence.interval;
            let object = match row.native.identity {
                Some(NativeObjectIdentity::Hdfs { file_id }) => Some(ObjectId(file_id)),
                Some(NativeObjectIdentity::Local { inode, .. }) => {
                    Some(ObjectId(inode.try_into().unwrap()))
                }
                _ => None,
            };
            assert!(
                object.map_or_else(
                    || ns.was_present_during(ns.root(), name, interval),
                    |object| ns.was_bound_during(ns.root(), name, object, interval)
                ),
                "row has no journal witness: {name:?} {interval:?}"
            );
        }
        assert!(self.source.env.ledger().violations().is_empty());
        let limits = self.browser.inner.scheduler.policy();
        assert!(
            lock(&self.browser.audit.state)
                .batches
                .iter()
                .all(|batch| batch.retained.bytes <= limits.projection.native_batch.bytes as u64)
        );
        let f = self.browser.footprint();
        assert!(f.resident_entries <= limits.projection.resident.count);
        assert!(f.pinned_entries <= limits.projection.pinned.count);
        assert!(f.cursors <= limits.projection.cursors.count);
        assert!(f.retained_bytes <= limits.scheduler.process.bytes);
    }
    async fn close(mut self) {
        self.browser.close().await;
    }
}

mod coverage;
mod delivery;
mod identity;
mod lifecycle;

fn request(sequence: u64) -> BrowserObserveRequest {
    BrowserObserveRequest {
        request_sequence: sequence,
        existing: None,
        root: BrowserRootId("root".into()),
        directory: BrowserDirectoryRef::Root,
        interest: BrowserInterest::ForegroundDirect,
        activation: BrowserActivationIntent::PreserveActivation,
        query: BrowserQuery {
            sort: BrowserSort::SourceOrder,
            name_filter: None,
        },
        freshness: BrowserFreshnessDemand::Reconcile,
        window_rows: 32,
        pins: BrowserPins {
            focus: None,
            selected: Vec::new(),
            expanded: Vec::new(),
            range: None,
        },
    }
}

fn observed(receipt: BrowserCommandReceipt) -> BrowserViewRef {
    match receipt {
        BrowserCommandReceipt::Sequenced {
            outcome: BrowserReceiptOutcome::Observed { view },
            ..
        } => view,
        other => panic!("observe refused: {other:?}"),
    }
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

#[test]
fn core_adapter_lists_all_five_sources_and_settles() {
    for_each_seed(
        "core_adapter_lists_all_five_sources_and_settles",
        2,
        |seed| {
            runtime().block_on(async {
                for profile in profiles() {
                    let env = SimEnv::new(seed);
                    let source = SimSource::new(&env, profile, LookupBehavior::ByteExact);
                    source
                        .namespace
                        .populate_files(&[], [b"a".to_vec(), b"b".to_vec()], 7)
                        .unwrap();
                    let mut browser =
                        CoreBrowser::new(&source, BrowserPolicy::proposed_v1(PolicyEpoch(1)));
                    let owner = sim_owner(1, 1);
                    browser.register(&owner, &BrowserRootId("root".into()));
                    let view = observed(browser.observe(&owner, request(1)));
                    browser.drive().await;
                    let mut consumer = SimWebView::new(&view);
                    for event in browser.take_events(&owner) {
                        consumer.apply(&event).unwrap();
                    }
                    assert_eq!(consumer.window().len(), 2, "{:?}", consumer.status());
                    browser.close().await;
                }
            });
        },
    );
}
