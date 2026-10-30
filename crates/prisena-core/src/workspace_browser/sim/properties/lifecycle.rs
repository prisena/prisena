use super::*;
use crate::workspace_browser::sim::browser::{announce_revocation, announce_vault};
use crate::workspace_browser::sim::inject::{Injection, PointKind, PointMatch};

/// §16 B07; §§5,6.2,11: repeatedly expiring at a fixed prefix exhausts the
/// restart budget, including zero progress before the first batch; ordinary
/// clock ticks cannot clear it. No claim of eventual tail reach or performance.
#[test]
fn b07_core_fixed_prefix_deadlines_stop_restarting() {
    for_each_seed(
        "b07_core_fixed_prefix_deadlines_stop_restarting",
        3,
        |seed| {
            runtime().block_on(async {
                for mut profile in profiles() {
                    profile.attempt_timeout = Duration::from_secs(60);
                    let restart_only = profile.traits.continuation.value
                        == Some(CrossOperationContinuation::RestartOnly);
                    for prefix in 0..=usize::from(restart_only) {
                        let source = source(seed, profile.clone(), 30);
                        let kind = if prefix == 0 {
                            PointKind::Dispatch
                        } else {
                            PointKind::Reply
                        };
                        source.env.injector().on(
                            PointMatch::kind(kind).ordinal(if prefix == 0 { 0 } else { 2 }),
                            vec![Injection::Advance(Duration::from_secs(46))],
                        );
                        let mut f = Fixture::new(source, policy(), 32);
                        f.settle().await;
                        for _ in 0..4 {
                            f.refresh();
                            f.settle().await;
                        }
                        assert!(
                            matches!(
                                f.status().coverage.progress,
                                BrowserProgress::ProgressLimited {
                                    reason: BrowserLimitReason::RepeatedNoProgress,
                                    ..
                                }
                            ),
                            "{:?}",
                            f.status()
                        );
                        assert!(!matches!(
                            f.status().coverage.traversal,
                            BrowserTraversal::CompletedTraversal { .. }
                        ));
                        assert!(f.names().len() < 30);
                        let started = lock(&f.browser.audit.state).requests.len();
                        for _ in 0..8 {
                            f.browser.advance_clock(Duration::from_secs(600));
                            f.refresh();
                            f.settle().await;
                        }
                        assert_eq!(lock(&f.browser.audit.state).requests.len(), started);
                        assert!(started <= 3, "finite restarts: {started}");
                        f.close().await;
                    }
                }
            });
        },
    );
}

/// §16 B11; §§5,10: vault lock blocks only acquisition; issued material
/// survives. Natural expiry rejects new attempts but honors the frozen rule;
/// revoke at Deliver rejects a completed-but-uncommitted result. Synthetic
/// credential lifetimes are not proof of a vault or remote credential provider.
#[test]
fn b11_core_lock_expiry_and_revocation_have_distinct_effects() {
    for_each_seed(
        "b11_core_lock_expiry_and_revocation_have_distinct_effects",
        3,
        |seed| {
            runtime().block_on(async {
                for mut profile in profiles() {
                    profile.credential_lifetime = Some(Duration::from_millis(200));
                    profile.acquisition = BrowserLeaseAcquisition::FreshPerOperation;
                    for mode in 0..3 {
                        let source = source(seed, profile.clone(), 20);
                        let point = if mode == 2 {
                            PointKind::Deliver
                        } else {
                            PointKind::Reply
                        };
                        source
                            .env
                            .injector()
                            .once(PointMatch::kind(point).ordinal(0), vec![Injection::Hold]);
                        let mut f = Fixture::new(source, policy(), 32);
                        let parked = f.browser.drive().await;
                        assert_eq!(parked.pending_operations, 1);
                        assert_eq!(f.source.env.injector().parked().len(), 1);
                        match mode {
                            0 => announce_vault(&mut f.browser, true),
                            1 => {
                                let expiry = lock(&f.browser.audit.state).slices[0]
                                    .1
                                    .unwrap()
                                    .expires
                                    .unwrap();
                                f.source.env.clock().advance_to(Tick(expiry.0 + 1));
                            }
                            _ => {
                                if let Some(binding) = profile.traits.binding.as_ref() {
                                    announce_revocation(&mut f.browser, binding);
                                } else {
                                    // Local has no credential Binding to revoke; native
                                    // owner retirement is its corresponding hard fence.
                                    f.browser.retire_owner(&f.owner);
                                }
                            }
                        }
                        f.source.env.injector().release_all();
                        f.browser.drive().await;
                        if mode != 2 || profile.traits.binding.is_some() {
                            f.consume();
                            f.truthful();
                        }
                        match mode {
                            0 => {
                                assert_eq!(f.names().len(), 20);
                                let issued = f.source.env.credentials().issued();
                                let preparations = lock(&f.browser.audit.state).requests.len();
                                f.refresh();
                                f.settle().await;
                                assert_eq!(f.source.env.credentials().issued(), issued);
                                assert_eq!(
                                    lock(&f.browser.audit.state).requests.len(),
                                    preparations
                                );
                                announce_vault(&mut f.browser, false);
                                f.refresh();
                                f.settle().await;
                                assert_eq!(f.source.env.credentials().issued(), issued + 1);
                            }
                            1 => {
                                let audit = lock(&f.browser.audit.state);
                                let expiry = audit.slices[0].1.unwrap().expires.unwrap();
                                assert!(
                                    audit
                                        .dispatches
                                        .iter()
                                        .filter(
                                            |d| d.operation == audit.slices[0].0 && d.at >= expiry
                                        )
                                        .all(|d| d.result.is_err())
                                );
                                if profile.traits.completion_rule
                                    == CompletionRule::HdfsGenerationClamped
                                {
                                    assert!(
                                        audit.completed.iter().any(|(_, r)| matches!(
                                            r,
                                            Err(BrowserErrorCode::Expired)
                                        ))
                                    );
                                    assert!(f.names().is_empty());
                                } else {
                                    assert!(audit.completed.iter().any(|(_, r)| r.is_ok()));
                                }
                            }
                            _ => {
                                assert!(
                                    f.consumer.window().is_empty(),
                                    "late batch crossed hard fence"
                                );
                                assert_eq!(f.source.env.credentials().issued(), 1);
                            }
                        }
                        f.close().await;
                    }
                }
            });
        },
    );
}

/// §16 B30; §§4,5: the HDFS-shaped fake commits an early page, then an
/// in-flight page crosses Generation expiry. Real authority charges/refuses it,
/// stops further admission, and core reports Partial with the prior prefix.
/// This does not exercise KDC, NN, HDFS limits adoption or native acceptance.
#[test]
fn b30_core_generation_expiry_refuses_late_range_page() {
    for_each_seed(
        "b30_core_generation_expiry_refuses_late_range_page",
        4,
        |seed| {
            runtime().block_on(async {
                let mut profile = SimSourceProfile::ordered_range();
                profile.credential_lifetime = Some(Duration::from_millis(50));
                let source = source(seed, profile, 25);
                source.env.injector().once(
                    PointMatch::kind(PointKind::Reply).ordinal(1),
                    vec![Injection::Hold],
                );
                let mut f = Fixture::new(source, policy(), 32);
                f.settle().await;
                let prefix = f.names();
                assert!(!prefix.is_empty());
                assert!(prefix.len() < 25);
                let expiry = lock(&f.browser.audit.state).slices[0]
                    .1
                    .unwrap()
                    .expires
                    .unwrap();
                f.source.env.clock().advance_to(Tick(expiry.0 + 1));
                f.source.env.injector().release_all();
                f.settle().await;
                assert_eq!(f.names(), prefix);
                assert!(matches!(
                    f.status().coverage.traversal,
                    BrowserTraversal::Partial { .. }
                ));
                {
                    let audit = lock(&f.browser.audit.state);
                    assert!(
                        audit
                            .completed
                            .iter()
                            .any(|(_, r)| matches!(r, Err(BrowserErrorCode::Expired)))
                    );
                    assert!(
                        audit
                            .dispatches
                            .iter()
                            .filter(|d| d.at >= expiry)
                            .all(|d| d.result.is_err())
                    );
                    assert!(audit.ends.is_empty());
                    assert!(audit.cost.source_bytes > 0);
                }
                f.close().await;
            });
        },
    );
}

/// §16 B12; §§10,11: cancellation drains an in-flight request; blocked reply
/// and cleanup owners remain paid through quarantine, and saturation prevents
/// replacement work until actual release. Cleanup exhaustion permits only local
/// release. Does not prove socket close/join behavior in a real protocol library.
#[test]
fn b12_core_cancellation_and_cleanup_never_refund_live_work() {
    for_each_seed(
        "b12_core_cancellation_and_cleanup_never_refund_live_work",
        3,
        |seed| {
            runtime().block_on(async {
            for profile in profiles() {
                for point in [PointKind::Reply, PointKind::Cleanup] {
                    // Token/range and Local own no remote cleanup messages;
                    // their blocked in-flight drain is covered by Reply.
                    if point == PointKind::Cleanup && (profile.is_local() || matches!(profile.mechanics, crate::workspace_browser::sim::profile::SimMechanics::Token | crate::workspace_browser::sim::profile::SimMechanics::Range)) { continue; }
                    let source = source(seed, profile.clone(), 5);
                    let mut browser = CoreBrowser::new(&source, policy());
                    let owner = sim_owner(1, 1);
                    browser.register(&owner, &BrowserRootId("root".into()));
                    let mut seq = 1;
                    for _ in 0..2 {
                        source.env.injector().once(PointMatch::kind(point).ordinal(0), vec![Injection::Hold]);
                        let view = observed(browser.observe(&owner, request(seq))); seq += 1;
                        browser.drive().await;
                        assert!(!source.env.injector().parked().is_empty(), "missing {point:?} hold for {:?}", profile.class);
                        browser.release(&owner, BrowserReleaseRequest { request_sequence: seq, view }); seq += 1;
                        browser.drive().await;
                        browser.advance_clock(Duration::from_secs(51));
                        browser.drive().await;
                        assert!(source.env.ledger().live().tasks > 0);
                        assert!(browser.inner.stats().resources.tasks >= source.env.ledger().live().tasks);
                        assert!(source.env.ledger().violations().is_empty());
                    }
                    assert!(browser.inner.stats().quarantined >= 2);
                    let requests = lock(&browser.audit.state).requests.len();
                    observed(browser.observe(&owner, request(seq))); seq += 1;
                    browser.drive().await;
                    assert_eq!(lock(&browser.audit.state).requests.len(), requests, "saturated endpoint admitted replacement");
                    source.env.injector().release_all();
                    browser.drive().await;
                    assert_eq!(source.env.ledger().live().tasks, 0);
                    assert_eq!(browser.inner.stats().quarantined, 0);
                    assert!(lock(&browser.audit.state).requests.len() > requests);
                    // A fresh operation has a zero protocol-cleanup quote. Its
                    // idle values still have to release locally, with no new I/O.
                    let mut no_cleanup = policy();
                    if let PolicyValue::Decided(c) = &mut no_cleanup.cleanup { c.calls = 0; c.tasks = 0; }
                    let mut other = CoreBrowser::new(&source, no_cleanup);
                    other.register(&sim_owner(2, 1), &BrowserRootId("root".into()));
                    observed(other.observe(&sim_owner(2, 1), request(1)));
                    other.drive().await;
                    other.close().await;
                    let _ = seq;
                    browser.close().await;
                }
            }
        });
        },
    );
}

/// §16 B13; §§4,5,9,11: releasing one same-owner lease leaves a second and
/// another Window independent; foreign refs and retired-document commands
/// refuse, and a held old reply cannot reappear in the new document.
/// Independent application Sessions/Runs and real credential isolation are WP7.
#[test]
fn b13_core_leases_and_document_owners_are_isolated() {
    for_each_seed(
        "b13_core_leases_and_document_owners_are_isolated",
        3,
        |seed| {
            runtime().block_on(async {
                for profile in profiles() {
                    let source = source(seed, profile, 6);
                    let mut b = CoreBrowser::new(&source, policy());
                    let a = sim_owner(1, 1);
                    let c = sim_owner(2, 1);
                    for owner in [&a, &c] {
                        b.register(owner, &BrowserRootId("root".into()));
                    }
                    source.env.injector().once(
                        PointMatch::kind(PointKind::Reply).ordinal(0),
                        vec![Injection::Hold],
                    );
                    let old = observed(b.observe(&a, request(1)));
                    b.drive().await;
                    let same = observed(b.observe(&a, request(2)));
                    let other = observed(b.observe(&c, request(1)));
                    b.drive().await;
                    assert_eq!(
                        refused(b.release(
                            &c,
                            BrowserReleaseRequest {
                                request_sequence: 2,
                                view: same.clone()
                            }
                        )),
                        BrowserCommandRefusal::WrongOwner
                    );
                    b.release(
                        &a,
                        BrowserReleaseRequest {
                            request_sequence: 3,
                            view: old,
                        },
                    );
                    let mut left = SimWebView::new(&same);
                    let mut right = SimWebView::new(&other);
                    for e in b.take_events(&a) {
                        left.apply(&e).unwrap();
                    }
                    for e in b.take_events(&c) {
                        right.apply(&e).unwrap();
                    }
                    assert_eq!(left.window().len(), 6);
                    assert_eq!(right.window().len(), 6);
                    assert!(
                        left.window()
                            .iter()
                            .all(|l| right.window().iter().all(|r| l.display_id != r.display_id))
                    );
                    b.retire_owner(&a);
                    assert_eq!(
                        refused(b.observe(&a, request(4))),
                        BrowserCommandRefusal::OwnerEpochGone
                    );
                    let replacement = sim_owner(1, 2);
                    b.inner.register_owner(replacement.clone()).unwrap();
                    let new = observed(b.observe(&replacement, request(1)));
                    source.env.injector().release_all();
                    b.drive().await;
                    assert!(b.take_events(&a).is_empty());
                    let mut new_view = SimWebView::new(&new);
                    for e in b.take_events(&replacement) {
                        new_view.apply(&e).unwrap();
                    }
                    assert_eq!(new_view.window().len(), 6);
                    assert_eq!(b.inner.stats().leases, 2);
                    b.inner.retire_owner(&replacement);
                    b.close().await;
                }
            });
        },
    );
}
