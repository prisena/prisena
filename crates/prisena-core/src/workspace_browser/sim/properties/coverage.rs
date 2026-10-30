use super::*;
use crate::workspace_browser::sim::authority::sim_failure;
use crate::workspace_browser::sim::inject::{Injection, PointKind, PointMatch};
use crate::workspace_browser::sim::namespace::{Mutation, to_nfd};

/// §16 B01; §§4,6,11: advance while batches are arriving, reclaim already
/// browsed rows, and inject a distant duplicate after its original window was
/// evicted. Residency/paid buffers stay bounded over history, not just at an
/// unread capacity stop. This still grants no exact full-history index or RSS bound.
#[test]
fn b01_core_browsing_reclaims_old_rows_and_distant_duplicates() {
    use crate::workspace_browser::sim::core_audit::Replay;
    for_each_seed(
        "b01_core_browsing_reclaims_old_rows_and_distant_duplicates",
        2,
        |seed| {
            runtime().block_on(async {
                for profile in profiles() {
                    let source = source(seed, profile, 1_000);
                    source
                        .env
                        .injector()
                        .on(PointMatch::kind(PointKind::Deliver), vec![Injection::Hold]);
                    let mut policy = policy();
                    if let PolicyValue::Decided(p) = &mut policy.projection {
                        p.resident.count = 32;
                    }
                    let mut f = Fixture::new(source, policy, 4);
                    f.browser.drive().await;
                    let reserved = f.browser.footprint().retained_bytes;
                    let mut seen = BTreeSet::new();
                    for round in 0..80 {
                        if f.source.env.injector().parked().is_empty() {
                            break;
                        }
                        if round == 25 {
                            let old = lock(&f.browser.audit.state).batches[0].clone();
                            let (projection, _, _) =
                                f.browser.inner.view(&f.owner, &f.consumer.view()).unwrap();
                            assert!(
                                projection.find(&old.entries[0].key).is_none(),
                                "duplicate is distant from resident window"
                            );
                            *lock(&f.browser.audit.after_batch) = Some(Replay::Batch(old));
                        }
                        f.source
                            .env
                            .injector()
                            .release(&PointMatch::kind(PointKind::Deliver));
                        f.settle().await;
                        for _ in 0..4 {
                            seen.extend(f.names());
                            let Some(cursor) = f.status().navigation.next.clone() else {
                                break;
                            };
                            let before = f.names();
                            let req = BrowserAdvanceRequest {
                                request_sequence: f.seq(),
                                view: f.consumer.view(),
                                intent: BrowserAdvanceIntent::Next { cursor },
                            };
                            assert!(matches!(
                                outcome(f.browser.advance(&f.owner, req)),
                                BrowserReceiptOutcome::Advanced { .. }
                            ));
                            f.settle().await;
                            if f.names() == before {
                                break;
                            }
                        }
                        let (projection, _, _) =
                            f.browser.inner.view(&f.owner, &f.consumer.view()).unwrap();
                        let keys: BTreeSet<_> = projection
                            .rows
                            .iter()
                            .map(|r| (&r.wire.name.raw_hex, format!("{:?}", r.wire.facet)))
                            .collect();
                        assert_eq!(keys.len(), projection.rows.len(), "duplicate resident slot");
                        assert!(f.browser.footprint().retained_bytes <= reserved + 1024 * 1024);
                    }
                    assert!(
                        seen.len() > 128,
                        "history must substantially exceed residency: {} {:?}",
                        seen.len(),
                        f.status()
                    );
                    assert!(f.source.env.ledger().peak().bytes < 128 * 1024);
                    f.close().await;
                }
            });
        },
    );
}

/// §16 B01; §§4,6,11,15: 1k/100k/1M namespaces leave bounded paid
/// resident/window/cursor state and honest retained-only backward navigation.
/// Does not prove RSS, throughput, disk-index mode or complete million-row reach.
#[test]
fn b01_core_large_namespaces_bound_retention_and_navigation() {
    for_each_seed(
        "b01_core_large_namespaces_bound_retention_and_navigation",
        1,
        |seed| {
            runtime().block_on(async {
                let catalog = profiles();
                // Static oracle data may be shared by fakes with the same native
                // order. Each run still gets a fresh Driver and real browser.
                for group in [&catalog[..1], &catalog[1..2], &catalog[2..]] {
                    let mut footprints = vec![Vec::new(); group.len()];
                    for count in [1_000, 100_000, 1_000_000] {
                        let base = source(seed, group[0].clone(), count);
                        for (index, profile) in group.iter().enumerate() {
                            let template = source(seed, profile.clone(), 0);
                            let source = SimSource {
                                env: base.env.clone(),
                                namespace: base.namespace.clone(),
                                driver: std::sync::Arc::new(
                                    crate::workspace_browser::sim::driver::SimDriver::new(
                                        &base.env,
                                        &base.namespace,
                                        template.driver.profile().clone(),
                                    ),
                                ),
                            };
                            let mut f = Fixture::new(source, policy(), 4);
                            f.settle().await;
                            assert!(!f.consumer.window().is_empty());
                            assert!(matches!(
                                f.status().coverage.traversal,
                                BrowserTraversal::Partial { .. }
                            ));
                            let prepared = lock(&f.browser.audit.state).requests.len();
                            let mut rng = f.source.env.rng(27);
                            for _ in 0..80 {
                                let before = f.names();
                                let navigation = f.status().navigation.clone();
                                let earlier = rng.chance(1, 3) && navigation.anchor.is_some();
                                let intent = if earlier {
                                    BrowserAdvanceIntent::AtAnchor {
                                        view_epoch: f.consumer.view().epoch,
                                        anchor: navigation.anchor.unwrap(),
                                    }
                                } else if let Some(cursor) = navigation.next {
                                    BrowserAdvanceIntent::Next { cursor }
                                } else {
                                    continue;
                                };
                                let req = BrowserAdvanceRequest {
                                    request_sequence: f.seq(),
                                    view: f.consumer.view(),
                                    intent,
                                };
                                assert!(matches!(
                                    outcome(f.browser.advance(&f.owner, req)),
                                    BrowserReceiptOutcome::Advanced { .. }
                                ));
                                f.settle().await;
                                assert_ne!(f.names(), before, "retained navigation must move");
                                assert_eq!(
                                    lock(&f.browser.audit.state).requests.len(),
                                    prepared,
                                    "retained pages do not rescan"
                                );
                            }
                            f.truthful();
                            let footprint = f.browser.footprint();
                            assert!(f.source.env.ledger().peak().bytes < 128 * 1024);
                            assert!(
                                lock(&f.browser.audit.state)
                                    .batches
                                    .iter()
                                    .map(|b| b.entries.len())
                                    .sum::<usize>()
                                    <= 80
                            );
                            footprints[index].push(footprint.retained_bytes);
                            f.close().await;
                        }
                    }
                    // Same accepted prefix, same finite buffers, independent of N.
                    for values in footprints {
                        assert!(values.iter().max().unwrap() - values.iter().min().unwrap() < 4096);
                    }
                }
            });
        },
    );
}

/// §16 B04; §§6.4,7: a missing first-page name followed by permission,
/// ambiguous parent failure or budget refusal cannot withdraw the old row or
/// publish completion. Does not infer physical deletion from later mirror End.
#[test]
fn b04_core_interrupted_pass_preserves_unseen_baseline() {
    for_each_seed(
        "b04_core_interrupted_pass_preserves_unseen_baseline",
        3,
        |seed| {
            runtime().block_on(async {
                for profile in profiles() {
                    for code in [
                        BrowserErrorCode::PermissionDenied,
                        BrowserErrorCode::UnknownCause,
                        BrowserErrorCode::Limit,
                    ] {
                        let mut f = Fixture::new(source(seed, profile.clone(), 24), policy(), 32);
                        f.settle().await;
                        let before = f.names();
                        let victim = f
                            .source
                            .namespace
                            .entries(f.source.namespace.root())
                            .last()
                            .unwrap()
                            .name
                            .clone();
                        f.source.env.injector().once(
                            PointMatch::kind(PointKind::Dispatch).ordinal(0),
                            vec![Injection::Mutate(Mutation::Delete {
                                parent: vec![],
                                name: victim.clone(),
                            })],
                        );
                        f.source.env.injector().once(
                            PointMatch::kind(PointKind::Reply).ordinal(2),
                            vec![Injection::Fail(sim_failure(code))],
                        );
                        f.refresh();
                        let events = f.settle().await;
                        assert!(
                            f.source
                                .namespace
                                .journal()
                                .iter()
                                .any(|r| r.name == victim)
                        );
                        assert_eq!(f.names(), before);
                        assert!(matches!(
                            f.status().coverage.traversal,
                            BrowserTraversal::Partial { .. }
                        ));
                        assert!(events.iter().all(|event| match &event.body {
                            BrowserEventBody::Patch { patch } => patch.removals.is_empty(),
                            _ => true,
                        }));
                        f.close().await;
                    }
                }
            });
        },
    );
}

/// §16 B21; §§6.4,7: successful replies with hidden/facts omissions remain
/// ServerReported; disclosed truncation is partial, never Qualified. The
/// journal proves actual missing names. This does not qualify FTP/SFTP servers.
#[test]
fn b21_core_successful_termination_never_invents_completeness() {
    for_each_seed(
        "b21_core_successful_termination_never_invents_completeness",
        3,
        |seed| {
            runtime().block_on(async {
                let mut catalog = profiles();
                catalog.extend([
                    SimSourceProfile::server_reported(ServerReportedFlavor::PureFtpdTruncation {
                        limit: 5,
                    }),
                    SimSourceProfile::server_reported(ServerReportedFlavor::SilentTruncation {
                        limit: 5,
                    }),
                    SimSourceProfile::server_reported(ServerReportedFlavor::OpenSshUnstatableSkip),
                ]);
                for profile in catalog {
                    let source = source(seed, profile, 12);
                    source.namespace.create_file(&[], b".hidden", 7).unwrap();
                    source
                        .namespace
                        .apply(&Mutation::MakeUnstatable {
                            parent: vec![],
                            name: b"name-0000000".to_vec(),
                        })
                        .unwrap();
                    let mut f = Fixture::new(source, policy(), 32);
                    f.settle().await;
                    let profile = f.source.driver.profile();
                    let known = profile
                        .quirks
                        .truncate_after
                        .is_some_and(|(_, notice)| notice);
                    if known {
                        assert!(matches!(
                            f.status().coverage.traversal,
                            BrowserTraversal::Partial {
                                reason: BrowserLimitReason::ServerTruncation,
                                ..
                            }
                        ));
                    } else {
                        assert!(matches!(
                            f.status().coverage.traversal,
                            BrowserTraversal::CompletedTraversal {
                                basis: BrowserCompletenessBasis::ServerReported
                            }
                        ));
                    }
                    assert_eq!(
                        f.status().navigation.qualification.application,
                        BrowserQualificationState::NotQualified
                    );
                    {
                        let audit = lock(&f.browser.audit.state);
                        let end = audit.ends.last().expect("legal fixture End");
                        let all = f
                            .source
                            .namespace
                            .names_bound_throughout(f.source.namespace.root(), end.interval);
                        let missing: Vec<_> = all
                            .iter()
                            .filter(|name| !f.names().contains(*name))
                            .collect();
                        let omitting = profile.quirks.hide_dot_names
                            || profile.quirks.skip_unstatable
                            || profile.quirks.truncate_after.is_some();
                        assert_eq!(!missing.is_empty(), omitting);
                    }
                    assert_eq!(f.browser.audit.outstanding(), (0, 0));
                    f.close().await;
                }
            });
        },
    );
}

/// §16 B22; §§4,7,15: await-point case and NFC↔NFD renames keep complete raw
/// spelling; a subsequent completed pass withdraws ghosts even if old spelling
/// still resolves. Ambiguous failure retention is also exercised by B04.
/// Does not prove real APFS lookup or an SFTP NO_SUCH_FILE classifier.
#[test]
fn b22_core_respelling_converges_to_enumerated_raw_names() {
    for_each_seed(
        "b22_core_respelling_converges_to_enumerated_raw_names",
        3,
        |seed| {
            runtime().block_on(async {
                for profile in profiles() {
                    for kind in [PointKind::Dispatch, PointKind::Reply, PointKind::Deliver] {
                        let source = source(seed, profile.clone(), 8);
                        source
                            .namespace
                            .create_file(&[], "Café".as_bytes(), 19)
                            .unwrap();
                        let mut f = Fixture::new(source, policy(), 32);
                        f.settle().await;
                        for (old, new) in [
                            ("Café".as_bytes().to_vec(), "café".as_bytes().to_vec()),
                            ("café".as_bytes().to_vec(), to_nfd("café".as_bytes())),
                            (to_nfd("café".as_bytes()), "café".as_bytes().to_vec()),
                        ] {
                            f.source.env.injector().once(
                                PointMatch::kind(kind).ordinal(0),
                                vec![Injection::Mutate(Mutation::Respell {
                                    parent: vec![],
                                    name: old.clone(),
                                    to: new.clone(),
                                })],
                            );
                            f.browser.advance_clock(Duration::from_secs(61));
                            f.refresh();
                            f.settle().await;
                            // A pass overlapping the rename is not an atomic snapshot.
                            // Reconcile after it, then after any queued exact-name probe.
                            for _ in 0..2 {
                                f.browser.advance_clock(Duration::from_secs(61));
                                f.refresh();
                                f.settle().await;
                            }
                            assert!(!f.names().contains(&old), "ghost {old:?}: {:?}", f.status());
                            assert!(f.names().contains(&new));
                            let records = f.source.namespace.journal();
                            let old_record = records.iter().rev().find(|r| r.name == old).unwrap();
                            let new_record = records.iter().rev().find(|r| r.name == new).unwrap();
                            assert_eq!(old_record.object, new_record.object);
                        }
                        f.close().await;
                    }
                }
            });
        },
    );
}

/// §16 B25; §§4,6: mixed CJK/ASCII across batch and UI boundaries follows
/// independent signed-byte order for the HDFS-shaped fake, unsigned for S3,
/// and declared native traversal for unordered fakes. No HDFS cohort proof.
#[test]
fn b25_core_mixed_names_cross_native_and_ui_boundaries() {
    for_each_seed(
        "b25_core_mixed_names_cross_native_and_ui_boundaries",
        4,
        |seed| {
            runtime().block_on(async {
                for profile in profiles() {
                    let source = source(seed, profile, 0);
                    let names: Vec<Vec<u8>> = [
                        "中", "a", "中文", "z", "名", "A", "é", "e\u{301}", "0", "中a", "文z",
                    ]
                    .into_iter()
                    .map(|n| n.as_bytes().to_vec())
                    .collect();
                    source.namespace.populate_files(&[], names, 1).unwrap();
                    let mut expected: Vec<Vec<u8>> = source
                        .namespace
                        .entries(source.namespace.root())
                        .into_iter()
                        .map(|e| e.name)
                        .collect();
                    match source.driver.profile().comparator() {
                        BrowserComparator::JavaSignedBytes => {
                            expected.sort_by_key(|n| n.iter().map(|b| *b as i8).collect::<Vec<_>>())
                        }
                        BrowserComparator::Utf8UnsignedBytes => expected.sort(),
                        _ => {}
                    }
                    let mut f = Fixture::new(source, policy(), 2);
                    f.settle().await;
                    let mut actual = Vec::new();
                    loop {
                        actual.extend(
                            f.consumer
                                .window()
                                .iter()
                                .map(|e| hex::decode(&e.name.raw_hex).unwrap()),
                        );
                        let Some(cursor) = f.status().navigation.next.clone() else {
                            break;
                        };
                        let req = BrowserAdvanceRequest {
                            request_sequence: f.seq(),
                            view: f.consumer.view(),
                            intent: BrowserAdvanceIntent::Next { cursor },
                        };
                        assert!(matches!(
                            outcome(f.browser.advance(&f.owner, req)),
                            BrowserReceiptOutcome::Advanced { .. }
                        ));
                        f.settle().await;
                    }
                    assert_eq!(actual, expected);
                    assert!(matches!(
                        f.status().coverage.traversal,
                        BrowserTraversal::CompletedTraversal { .. }
                    ));
                    f.close().await;
                }
            });
        },
    );
}

/// §16 B08; §§7,8,15: a journal-backed hint flood coarsens to bounded dirty
/// state, keeps publishing the first screen, and exposes unfinished freshness
/// after overflow/wake/checkpoint loss. Received/applied/ACK watermarks remain
/// separate. The synthetic hint source grants no watcher/native barrier proof.
#[test]
fn b08_core_hint_flood_keeps_progress_and_discloses_the_gap() {
    use crate::workspace_browser::sim::hints::SimHintSource;
    for_each_seed(
        "b08_core_hint_flood_keeps_progress_and_discloses_the_gap",
        3,
        |seed| {
            runtime().block_on(async {
                for profile in profiles() {
                    let source = source(seed, profile, 24);
                    source
                        .env
                        .injector()
                        .on(PointMatch::kind(PointKind::Deliver), vec![Injection::Hold]);
                    let mut f = Fixture::new(source, policy(), 32);
                    let directory = f
                        .browser
                        .inner
                        .view(&f.owner, &f.consumer.view())
                        .unwrap()
                        .0
                        .directory
                        .clone();
                    let hints =
                        SimHintSource::new(&f.source.env, &f.source.namespace, Duration::ZERO);
                    let limits = ChangeHintLimits {
                        batch: CountAndBytes {
                            count: 2,
                            bytes: 4096,
                        },
                        pending_flushes: 2,
                    };
                    let watch = OperationId(u64::MAX - 1);
                    let mut subscription = hints
                        .subscribe(
                            ChangeHintRequest {
                                watch,
                                scope: ChangeHintScope::Directory {
                                    directory: directory.clone(),
                                },
                                capability_epoch: f
                                    .browser
                                    .inner
                                    .view_traits(&f.owner, &f.consumer.view())
                                    .unwrap()
                                    .epoch,
                                limits,
                                startup_deadline: Tick(u64::MAX),
                            },
                            hints.new_control(watch),
                        )
                        .await
                        .unwrap();
                    let mut gaps = BTreeSet::new();
                    let mut visible = 0;
                    for round in 0..4 {
                        f.browser.drive().await;
                        for n in 0..12 {
                            f.source
                                .namespace
                                .create_file(&[], format!("flood-{round}-{n}").as_bytes(), 1)
                                .unwrap();
                        }
                        if round > 0 {
                            hints.inject(
                                [
                                    InvalidationReason::Overflow,
                                    InvalidationReason::Wake,
                                    InvalidationReason::CheckpointExpired,
                                ][round - 1],
                            );
                        }
                        let ChangeHintStep::Batch(batch) = subscription.next().await else {
                            panic!("journal hint batch")
                        };
                        batch.validate(limits).unwrap();
                        for hint in batch.hints {
                            let ChangeHint::Directory(invalidation) = hint else {
                                panic!("directory hint")
                            };
                            gaps.insert(format!("{:?}", invalidation.reason));
                            f.browser.inner.invalidate(invalidation);
                        }
                        f.source
                            .env
                            .injector()
                            .release(&PointMatch::kind(PointKind::Deliver));
                        f.settle().await;
                        assert!(f.consumer.window().len() >= visible);
                        visible = f.consumer.window().len();
                        assert!(visible > 0, "first screen waited for quiescent namespace");
                        let (_, reconcile, _) =
                            f.browser.inner.view(&f.owner, &f.consumer.view()).unwrap();
                        assert!(
                            reconcile.dirty_count()
                                <= f.browser.inner.scheduler.policy().queues.dirty.count
                        );
                        assert_ne!(reconcile.source_received, reconcile.source_applied);
                        assert!(
                            matches!(
                                f.status().freshness.state,
                                BrowserFreshnessState::CatchingUp | BrowserFreshnessState::Stale
                            ),
                            "dirty view presented as current: {:?}",
                            f.status()
                        );
                    }
                    assert!(
                        gaps.contains("Overflow")
                            && gaps.contains("Wake")
                            && gaps.contains("CheckpointExpired")
                    );
                    subscription
                        .control()
                        .request_stop(StopReason::OwnerReleased);
                    drop(subscription.finish().await);
                    f.close().await;
                }
            });
        },
    );
}
