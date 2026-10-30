use super::*;
use crate::workspace_browser::sim::core_audit::Replay;
use crate::workspace_browser::sim::inject::{Injection, PointKind, PointMatch};
use crate::workspace_browser::sim::namespace::Mutation;
use std::sync::atomic::Ordering;

/// §16 B02; §§4,7: unknown metadata and absent identities can be supplemented
/// without minting another display ID; replacement updates evidence while pins
/// survive. A synthetic exact-name object/prefix pair remains distinct.
/// Does not prove undetectable ABA, persistent IDs or real S3 delimiter behavior.
#[test]
fn b02_core_resident_identity_survives_supplements_and_replacement() {
    for_each_seed(
        "b02_core_resident_identity_survives_supplements_and_replacement",
        3,
        |seed| {
            runtime().block_on(async {
                for profile in profiles() {
                    let mut f = Fixture::new(source(seed, profile, 12), policy(), 32);
                    f.browser.audit.hide_metadata.store(true, Ordering::SeqCst);
                    f.settle().await;
                    let original = f.consumer.window().to_vec();
                    assert!(original.iter().all(|e| e.kind == BrowserEntryKind::Unknown));
                    f.browser.audit.hide_metadata.store(false, Ordering::SeqCst);
                    f.refresh();
                    f.settle().await;
                    for before in &original {
                        let row = f
                            .consumer
                            .window()
                            .iter()
                            .find(|row| row.name.raw_hex == before.name.raw_hex)
                            .unwrap();
                        assert_eq!(row.display_id, before.display_id);
                        assert_eq!(row.kind, BrowserEntryKind::File);
                        assert!(row.observation_generation > before.observation_generation);
                    }
                    let victim = f.consumer.window()[0].clone();
                    let raw = hex::decode(&victim.name.raw_hex).unwrap();
                    let old_object = f
                        .source
                        .namespace
                        .lookup(f.source.namespace.root(), &raw)
                        .unwrap()
                        .object;
                    f.source.env.injector().once(
                        PointMatch::kind(PointKind::Dispatch),
                        vec![Injection::Mutate(Mutation::Replace {
                            parent: vec![],
                            name: raw.clone(),
                        })],
                    );
                    let mut req = f.refresh_request();
                    req.pins.focus = Some(victim.display_id.clone());
                    f.browser.advance_clock(Duration::from_millis(2));
                    observed(f.browser.observe(&f.owner, req));
                    f.settle().await;
                    let current = f
                        .consumer
                        .window()
                        .iter()
                        .find(|row| row.name.raw_hex == victim.name.raw_hex)
                        .unwrap();
                    assert_eq!(current.display_id, victim.display_id);
                    assert!(current.observation_generation > victim.observation_generation);
                    assert_ne!(
                        f.source
                            .namespace
                            .lookup(f.source.namespace.root(), &raw)
                            .unwrap()
                            .object,
                        old_object
                    );
                    assert_eq!(f.browser.footprint().pinned_entries, 1);
                    f.close().await;
                }
                // Contract facet identity, deliberately independent of an S3 wire
                // naming convention: both native keys contain exactly the same bytes.
                let mut f = Fixture::new(
                    source(seed, SimSourceProfile::ordered_token(), 1),
                    policy(),
                    4,
                );
                f.browser.audit.paired_facet.store(true, Ordering::SeqCst);
                f.settle().await;
                let rows = f.consumer.window();
                assert_eq!(rows.len(), 2);
                assert_eq!(rows[0].name.raw_hex, rows[1].name.raw_hex);
                assert_ne!(rows[0].facet, rows[1].facet);
                assert_ne!(rows[0].display_id, rows[1].display_id);
                f.close().await;
            });
        },
    );
}

/// §16 B05; §7: replay a captured old positive after a newer same-name ABA
/// positive on every source; for ExactName sources replay an actual old absent
/// probe after the replacement commits. Original evidence generations survive
/// the injection. Neither may roll back/withdraw the new journal-backed object.
/// Does not prove physical deletion, OpenedObject name continuity or network order.
#[test]
fn b05_core_old_replies_cannot_replace_new_aba_evidence() {
    for_each_seed(
        "b05_core_old_replies_cannot_replace_new_aba_evidence",
        3,
        |seed| {
            runtime().block_on(async {
            for profile in profiles() {
                let mut f = Fixture::new(source(seed, profile, 6), policy(), 16);
                f.settle().await;
                let old = lock(&f.browser.audit.state).batches[0].clone();
                let raw = old.entries[0].key.name.bytes().to_vec();
                let old_object = f.source.namespace.lookup(f.source.namespace.root(), &raw).unwrap().object;
                f.source.env.injector().once(PointMatch::kind(PointKind::Dispatch), vec![
                    Injection::Mutate(Mutation::Delete { parent: vec![], name: raw.clone() }),
                    Injection::Mutate(Mutation::CreateFile { parent: vec![], name: raw.clone(), size: 99 }),
                ]);
                *lock(&f.browser.audit.after_batch) = Some(Replay::Batch(old));
                f.refresh(); f.settle().await;
                let current = f.consumer.window().iter().find(|r| hex::decode(&r.name.raw_hex).unwrap() == raw).unwrap();
                assert_eq!(current.size, Some(99));
                assert_ne!(f.source.namespace.lookup(f.source.namespace.root(), &raw).unwrap().object, old_object);
                if f.source.driver.profile().probe_kind() == Some(ProbeKind::ExactName) {
                    f.source.namespace.apply(&Mutation::Delete { parent: vec![], name: raw.clone() }).unwrap();
                    f.browser.advance_clock(Duration::from_secs(61));
                    f.refresh(); f.settle().await;
                    f.refresh(); f.settle().await;
                    let probe = lock(&f.browser.audit.state).probes.last().expect("real exact-name probe").clone();
                    assert!(matches!(probe.finding, ProbeFinding::AbsentInAuthorizedViewAt));
                    assert!(f.source.namespace.was_absent_during(f.source.namespace.root(), &raw, probe.evidence.interval));
                    f.source.namespace.create_file(&[], &raw, 123).unwrap();
                    *lock(&f.browser.audit.after_batch) = Some(Replay::Probe(probe));
                    f.refresh(); f.settle().await;
                    if let Some(anchor) = f.status().navigation.anchor.clone() {
                        let req = BrowserAdvanceRequest { request_sequence: f.seq(), view: f.consumer.view(), intent: BrowserAdvanceIntent::AtAnchor { view_epoch: f.consumer.view().epoch, anchor } };
                        assert!(matches!(outcome(f.browser.advance(&f.owner, req)), BrowserReceiptOutcome::Advanced { .. }));
                        f.settle().await;
                    }
                    let current = f.consumer.window().iter().find(|r| hex::decode(&r.name.raw_hex).unwrap() == raw).unwrap_or_else(|| panic!("new ABA positive survives old negative: {:?} {:?}; requests {:?}", f.source.driver.profile().class, f.status(), lock(&f.browser.audit.state).requests.iter().map(|r| r.purpose).collect::<Vec<_>>()));
                    assert_eq!(current.size, Some(123));
                }
                f.close().await;
            }
        });
        },
    );
}

/// §16 B02/B04/B22; §§4,7,15: all applicable fake await kinds receive a
/// journaled create/delete/rename/replace/respell sequence plus seeded churn.
/// Every published row has a journal witness; a later quiet traversal converges.
/// This proves observation honesty, not atomic snapshots or real source races.
#[test]
fn core_await_mutations_keep_journal_witnesses() {
    use crate::workspace_browser::sim::inject::RandomPlan;
    use crate::workspace_browser::sim::profile::SimMechanics;
    for_each_seed("core_await_mutations_keep_journal_witnesses", 2, |seed| {
        runtime().block_on(async {
            for profile in profiles() {
                let mut kinds = vec![PointKind::Dispatch, PointKind::Reply, PointKind::Deliver];
                if profile.nn_channels.is_some() { kinds.push(PointKind::Reserve); }
                if profile.credential_lifetime.is_some() { kinds.push(PointKind::Acquire); }
                if !profile.is_local() && matches!(profile.mechanics, SimMechanics::Handle | SimMechanics::Stream) { kinds.push(PointKind::Cleanup); }
                for kind in kinds {
                    let source = source(seed, profile.clone(), 12);
                    source.namespace.create_file(&[], "Café".as_bytes(), 1).unwrap();
                    let changes = vec![
                        Mutation::CreateFile { parent: vec![], name: b"created".to_vec(), size: 41 },
                        Mutation::Delete { parent: vec![], name: b"name-0000000".to_vec() },
                        Mutation::Rename { parent: vec![], name: b"name-0000001".to_vec(), to_parent: vec![], to: b"renamed".to_vec() },
                        Mutation::Replace { parent: vec![], name: b"name-0000002".to_vec() },
                        Mutation::case_rename(&[], b"name-0000003"),
                        Mutation::decompose_rename(&[], "Café".as_bytes()),
                        Mutation::compose_rename(&[], "Cafe\u{301}".as_bytes()),
                    ];
                    source.env.injector().once(PointMatch::kind(kind), changes.into_iter().map(Injection::Mutate).collect());
                    let mut f = Fixture::new(source, policy(), 32);
                    f.settle().await;
                    assert!(f.source.env.injector().trace().iter().any(|r| r.point.kind == kind && r.injections.len() == 7));
                    assert!(f.source.namespace.journal().len() >= 10);
                    f.source.env.injector().randomize(RandomPlan::churn(250), seed);
                    f.refresh(); f.settle().await;
                    f.source.env.injector().clear();
                    // Complete any bounded probe queue, then one stable Pass.
                    for _ in 0..3 {
                        f.browser.advance_clock(Duration::from_secs(61));
                        f.refresh(); f.settle().await;
                    }
                    // Navigate back if the first retained key was withdrawn.
                    while let Some(anchor) = f.status().navigation.anchor.clone() {
                        let req = BrowserAdvanceRequest { request_sequence: f.seq(), view: f.consumer.view(), intent: BrowserAdvanceIntent::AtAnchor { view_epoch: f.consumer.view().epoch, anchor } };
                        assert!(matches!(outcome(f.browser.advance(&f.owner, req)), BrowserReceiptOutcome::Advanced { .. }));
                        f.settle().await;
                    }
                    let expected: BTreeSet<_> = f.source.namespace.entries(f.source.namespace.root()).into_iter()
                        .filter(|e| !(f.source.driver.profile().quirks.skip_unstatable && e.node == crate::workspace_browser::sim::namespace::SimNode::Unstatable))
                        .filter(|e| !(f.source.driver.profile().quirks.hide_dot_names && e.name.starts_with(b".")))
                        .map(|e| e.name).collect();
                    assert_eq!(f.names(), expected);
                    f.close().await;
                }
            }
        });
    });
}
