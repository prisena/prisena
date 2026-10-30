use super::*;
use crate::workspace_browser::sim::inject::{Injection, PointKind, PointMatch};
use crate::workspace_browser::sim::namespace::Mutation;

/// §16 B10; §9: native receipts replay observe/advance once; conflicts refuse
/// and evicted sequences cannot recreate leases or consume another cursor.
/// Does not test native bridge receipt ordering or frontend port singleton.
#[test]
fn b10_core_commands_replay_once_and_expire_in_bounded_window() {
    for_each_seed(
        "b10_core_commands_replay_once_and_expire_in_bounded_window",
        3,
        |seed| {
            runtime().block_on(async {
                for profile in profiles() {
                    let mut policy = policy();
                    if let PolicyValue::Decided(ipc) = &mut policy.ipc {
                        ipc.request_receipts.count = 4;
                    }
                    let mut f = Fixture::new(source(seed, profile, 15), policy, 3);
                    let mut initial = request(1);
                    initial.window_rows = 3;
                    let replay = f.browser.observe(&f.owner, initial.clone());
                    assert_eq!(observed(replay), f.consumer.view());
                    initial.window_rows = 2;
                    assert_eq!(
                        refused(f.browser.observe(&f.owner, initial)),
                        BrowserCommandRefusal::PayloadConflict
                    );
                    f.settle().await;
                    assert_eq!(lock(&f.browser.audit.state).requests.len(), 1);
                    let req = BrowserAdvanceRequest {
                        request_sequence: f.seq(),
                        view: f.consumer.view(),
                        intent: BrowserAdvanceIntent::Next {
                            cursor: f.status().navigation.next.clone().unwrap(),
                        },
                    };
                    let receipt = f.browser.advance(&f.owner, req.clone());
                    assert!(matches!(
                        outcome(receipt.clone()),
                        BrowserReceiptOutcome::Advanced { .. }
                    ));
                    assert_eq!(f.browser.advance(&f.owner, req.clone()), receipt);
                    f.settle().await;
                    let names = f.names();
                    let mut reused = req;
                    reused.request_sequence = f.seq();
                    assert_eq!(
                        refused(f.browser.advance(&f.owner, reused)),
                        BrowserCommandRefusal::InvalidCursor
                    );
                    assert_eq!(f.names(), names);
                    let mut cached = f.refresh_request();
                    cached.freshness = BrowserFreshnessDemand::CachedAllowed;
                    let prior = f.browser.observe(&f.owner, cached.clone());
                    let seq = f.seq();
                    let reset = f
                        .consumer
                        .reset_request(seq, BrowserResetReason::InvalidProjection);
                    assert!(matches!(
                        outcome(f.browser.reset(&f.owner, reset)),
                        BrowserReceiptOutcome::ResetAccepted { .. }
                    ));
                    assert_eq!(f.browser.observe(&f.owner, cached), prior);
                    f.settle().await;
                    for _ in 0..12 {
                        let mut cached = f.refresh_request();
                        cached.freshness = BrowserFreshnessDemand::CachedAllowed;
                        observed(f.browser.observe(&f.owner, cached));
                    }
                    let mut initial = request(1);
                    initial.window_rows = 3;
                    assert_eq!(
                        refused(f.browser.observe(&f.owner, initial)),
                        BrowserCommandRefusal::RetryWindowExpired
                    );
                    assert_eq!(f.browser.inner.stats().leases, 1);
                    assert!(f.browser.inner.stats().receipts <= 4);
                    assert_eq!(lock(&f.browser.audit.state).requests.len(), 1);
                    f.close().await;
                }
            });
        },
    );
}

/// §16 B09; §§8,9,11: a paused consumer keeps an atomic old view through
/// chunks, rejects ACK beyond last-sent/inside Begin, receives one reserved
/// reset, and rejects old-epoch Status/ACK after reset without restarting the
/// held Pass. Counts and bytes are checked against policy, not input length.
/// This is a reference reducer, not the WebView bridge or frontend acceptance.
#[test]
fn b09_core_slow_consumer_reset_preserves_pass_and_ack_boundaries() {
    for_each_seed(
        "b09_core_slow_consumer_reset_preserves_pass_and_ack_boundaries",
        3,
        |seed| {
            runtime().block_on(async {
                for profile in profiles() {
                    let mut policy = policy();
                    if let PolicyValue::Decided(ipc) = &mut policy.ipc {
                        ipc.event.count = 2;
                        ipc.snapshot_chunks = 16;
                    }
                    let mut f = Fixture::new(source(seed, profile, 10), policy, 16);
                    f.browser.drive().await;
                    let first = f
                        .browser
                        .inner
                        .next_event(&f.owner, &f.consumer.view())
                        .unwrap()
                        .unwrap();
                    assert!(matches!(
                        first.body,
                        BrowserEventBody::Snapshot {
                            snapshot: BrowserSnapshot::Begin { .. }
                        }
                    ));
                    f.consumer.apply(&first).unwrap();
                    assert!(f.consumer.window().is_empty());
                    let ack = BrowserAckRequest {
                        request_sequence: f.seq(),
                        view: f.consumer.view(),
                        sequence: first.sequence,
                    };
                    assert_eq!(
                        refused(f.browser.ack(&f.owner, ack)),
                        BrowserCommandRefusal::SnapshotIncomplete
                    );
                    let ack = BrowserAckRequest {
                        request_sequence: f.seq(),
                        view: f.consumer.view(),
                        sequence: first.sequence + 100,
                    };
                    assert_eq!(
                        refused(f.browser.ack(&f.owner, ack)),
                        BrowserCommandRefusal::AckBeyondLastSent
                    );
                    let rest = f.consume();
                    let (declared, chunks) = match first.body {
                        BrowserEventBody::Snapshot {
                            snapshot:
                                BrowserSnapshot::Begin {
                                    total_encoded_bytes,
                                    chunks,
                                    ..
                                },
                        } => (total_encoded_bytes, chunks),
                        _ => unreachable!(),
                    };
                    let mut bytes = 0;
                    let mut ordinal = 0;
                    for event in &rest {
                        if let BrowserEventBody::Snapshot {
                            snapshot:
                                BrowserSnapshot::Chunk {
                                    ordinal: actual, ..
                                },
                        } = &event.body
                        {
                            assert_eq!(*actual, ordinal);
                            ordinal += 1;
                            bytes += serde_json::to_vec(event).unwrap().len() as u64;
                        }
                    }
                    assert_eq!(bytes, declared);
                    assert_eq!(ordinal, chunks);
                    assert_eq!(f.consumer.window().len(), 10);
                    let old_names = f.names();
                    f.source.env.injector().once(
                        PointMatch::kind(PointKind::Deliver).ordinal(0),
                        vec![Injection::Hold],
                    );
                    f.refresh();
                    let status = f
                        .browser
                        .take_events(&f.owner)
                        .into_iter()
                        .find(|e| matches!(e.body, BrowserEventBody::Status { .. }))
                        .expect("in-progress status for old content");
                    f.consumer.apply(&status).unwrap();
                    // Delay this status ACK. Several data batches can still publish
                    // to the bounded native target while the sent baseline is held.
                    for entry in f.source.namespace.entries(f.source.namespace.root()) {
                        f.source
                            .namespace
                            .apply(&Mutation::Modify {
                                parent: vec![],
                                name: entry.name,
                                size: 99,
                            })
                            .unwrap();
                    }
                    f.browser.drive().await;
                    f.source.env.injector().once(
                        PointMatch::kind(PointKind::Deliver).ordinal(1),
                        vec![Injection::Hold],
                    );
                    f.source
                        .env
                        .injector()
                        .release(&PointMatch::kind(PointKind::Deliver).ordinal(0));
                    f.browser.drive().await;
                    assert_eq!(
                        f.names(),
                        old_names,
                        "unconsumed target changed the reducer"
                    );
                    let mut resets = Vec::new();
                    for _ in 0..10 {
                        f.browser.drive().await;
                        resets.extend(f.browser.take_events(&f.owner));
                        f.truthful();
                    }
                    assert_eq!(resets.len(), 1, "reset must latch once: {resets:?}");
                    assert!(matches!(
                        resets[0].body,
                        BrowserEventBody::ResetRequired { .. }
                    ));
                    f.consumer.apply(&resets[0]).unwrap();
                    let pass = f
                        .browser
                        .inner
                        .view(&f.owner, &f.consumer.view())
                        .unwrap()
                        .1
                        .pass
                        .as_ref()
                        .unwrap()
                        .id;
                    let started = lock(&f.browser.audit.state).requests.len();
                    let old_view = f.consumer.view();
                    let seq = f.seq();
                    let reset = f
                        .consumer
                        .reset_request(seq, BrowserResetReason::SlowConsumer);
                    assert!(matches!(
                        outcome(f.browser.reset(&f.owner, reset)),
                        BrowserReceiptOutcome::ResetAccepted { .. }
                    ));
                    f.settle().await;
                    assert_eq!(lock(&f.browser.audit.state).requests.len(), started);
                    assert_eq!(
                        f.browser
                            .inner
                            .view(&f.owner, &f.consumer.view())
                            .unwrap()
                            .1
                            .pass
                            .as_ref()
                            .unwrap()
                            .id,
                        pass
                    );
                    let new_window = f.consumer.window().to_vec();
                    f.consumer.apply(&status).unwrap();
                    assert_eq!(f.consumer.window(), new_window);
                    assert_eq!(f.consumer.stale_events(), 1);
                    let ack = BrowserAckRequest {
                        request_sequence: f.seq(),
                        view: old_view,
                        sequence: status.sequence,
                    };
                    assert_eq!(
                        refused(f.browser.ack(&f.owner, ack)),
                        BrowserCommandRefusal::StaleViewEpoch
                    );
                    f.source.env.injector().release_all();
                    f.settle().await;
                    if f.consumer.reset_latched().is_some() {
                        let seq = f.seq();
                        let reset = f
                            .consumer
                            .reset_request(seq, BrowserResetReason::SlowConsumer);
                        assert!(matches!(
                            outcome(f.browser.reset(&f.owner, reset)),
                            BrowserReceiptOutcome::ResetAccepted { .. }
                        ));
                        f.settle().await;
                    }
                    assert_eq!(f.names(), old_names);
                    assert!(f.consumer.window().iter().all(|e| e.size == Some(99)));
                    assert_eq!(lock(&f.browser.audit.state).requests.len(), started);
                    f.close().await;
                }
            });
        },
    );
}
