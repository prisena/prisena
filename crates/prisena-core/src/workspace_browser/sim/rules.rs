//! Rule-level properties over the frozen contract's pure functions and types
//! only (no core): B25 comparator level, B21/B30 completion rules, B22 probe
//! rules, and the B09/B10 ack, patch-base, status and request-sequence rules.
//! Each property runs over seeded inputs; a failure prints its replay seed.
//! Evidence class: design correctness (rule level), not scenario acceptance.

use std::cmp::Ordering;

use crate::workspace_browser::contract::{
    AckDecision, AckRefusal, CapabilityEpoch, CompletenessBasis, CompletionRule, CompletionSignal,
    DeliveryWatermark, DirectoryBinding, DirectoryBindingEpoch, EnumerationEndEvidence,
    MountAuthorityEpoch, NameBindingProbe, NameBindingProbeResult, NativeObservationSequence,
    NativeScope, ObservationEvidence, ObservationGeneration, ObservationInterval, OmissionCounts,
    PageConsistency, PassId, ProbeFinding, ProbeKind, RawKey, RawName, RequestSequenceDecision,
    StatusDeliveryState, StatusRefusal, Tick, classify_request_sequence, validate_ack,
    validate_patch_base, validate_status_target,
};
use crate::workspace_browser::wire::{
    BrowserCommandReceipt, BrowserCommandRefusal, BrowserComparator, BrowserErrorCode,
    BrowserFacet, BrowserReceiptOutcome, BrowserRecovery, BrowserRootId, BrowserViewVersion,
    MAX_BROWSER_SEQUENCE,
};

use super::browser::{Admission, ReceiptWindow};
use super::env::sim_owner;
use super::namespace::{NativeOrder, random_name};
use super::rng::{SimRng, for_each_seed};

const JAVA: BrowserComparator = BrowserComparator::JavaSignedBytes;
const UNSIGNED: BrowserComparator = BrowserComparator::Utf8UnsignedBytes;

/// Names mixing CJK lead bytes, ASCII and short prefixes of each other.
fn mixed_names(rng: &mut SimRng, count: usize) -> Vec<Vec<u8>> {
    let mut names: Vec<Vec<u8>> = Vec::with_capacity(count);
    while names.len() < count {
        let name = match rng.below(4) {
            0 if !names.is_empty() => {
                // A proper prefix, or an extension that diverges at a high byte.
                let base = names[rng.index(names.len())].clone();
                if base.len() > 1 && rng.chance(1, 2) {
                    base[..rng.between(1, base.len() as u64 - 1) as usize].to_vec()
                } else {
                    let mut extended = base;
                    extended
                        .extend_from_slice(if rng.chance(1, 2) { "中" } else { "b" }.as_bytes());
                    extended
                }
            }
            _ => random_name(rng),
        };
        names.push(name);
    }
    names
}

#[test]
fn b25_java_signed_order_is_total_with_high_bytes_and_prefixes_first() {
    for_each_seed(
        "b25_java_signed_order_is_total_with_high_bytes_and_prefixes_first",
        64,
        |seed| {
            let mut rng = SimRng::seeded(seed);
            let names = mixed_names(&mut rng, 24);
            for a in &names {
                for b in &names {
                    let forward = JAVA.compare(a, b).unwrap();
                    assert_eq!(forward, JAVA.compare(b, a).unwrap().reverse());
                    assert_eq!(forward == Ordering::Equal, a == b);
                    // Equality is non-progress, never a second row.
                    assert_eq!(JAVA.strictly_after(a, b), forward == Ordering::Less);
                    if a.len() < b.len() && b.starts_with(a) {
                        assert_eq!(forward, Ordering::Less, "a proper prefix sorts first");
                    }
                    let diverging = a.iter().zip(b.iter()).position(|(x, y)| x != y);
                    if let Some(index) = diverging
                        && (a[index] >= 0x80) != (b[index] >= 0x80)
                    {
                        // Exactly where Java and Rust disagree: the high byte first.
                        let high_first = if a[index] >= 0x80 {
                            Ordering::Less
                        } else {
                            Ordering::Greater
                        };
                        assert_eq!(forward, high_first);
                        assert_eq!(UNSIGNED.compare(a, b), Some(high_first.reverse()));
                    } else {
                        assert_eq!(Some(forward), UNSIGNED.compare(a, b));
                    }
                }
            }
            for _ in 0..64 {
                let (a, b, c) = (
                    &names[rng.index(names.len())],
                    &names[rng.index(names.len())],
                    &names[rng.index(names.len())],
                );
                if JAVA.compare(a, b) != Some(Ordering::Greater)
                    && JAVA.compare(b, c) != Some(Ordering::Greater)
                {
                    assert_ne!(JAVA.compare(a, c), Some(Ordering::Greater), "transitive");
                }
            }
            assert_eq!(
                BrowserComparator::NoGlobalOrder.compare(&names[0], &names[1]),
                None
            );
        },
    );
}

#[test]
fn b25_signed_listings_keep_the_marker_rule_across_random_batch_boundaries() {
    for_each_seed(
        "b25_signed_listings_keep_the_marker_rule_across_random_batch_boundaries",
        64,
        |seed| {
            let mut rng = SimRng::seeded(seed);
            let mut names = mixed_names(&mut rng, 40);
            names.sort_by(|a, b| JAVA.compare(a, b).unwrap());
            names.dedup();
            // The simulator's HDFS order key is the contract comparator.
            let mut keyed = names.clone();
            keyed.sort_by_key(|name| NativeOrder::JavaSigned.key(name));
            assert_eq!(keyed, names);
            let mut start = 0;
            let mut previous_marker: Option<&Vec<u8>> = None;
            while start < names.len() {
                let end = (start + rng.between(1, 6) as usize).min(names.len());
                let batch = &names[start..end];
                assert!(
                    batch
                        .windows(2)
                        .all(|pair| JAVA.strictly_after(&pair[0], &pair[1]))
                );
                if let Some(marker) = previous_marker {
                    // startAfter progress: the next batch begins strictly after the marker.
                    assert!(JAVA.strictly_after(marker, &batch[0]));
                }
                previous_marker = batch.last();
                start = end;
            }
            let mixes_high_and_ascii_leads =
                names.iter().any(|name| name[0] >= 0x80) && names.iter().any(|name| name[0] < 0x80);
            if mixes_high_and_ascii_leads {
                // Rust's unsigned order would call this valid listing out of order.
                assert!(
                    !names
                        .windows(2)
                        .all(|pair| UNSIGNED.strictly_after(&pair[0], &pair[1]))
                );
            }
        },
    );
}

fn directory(epoch: u64) -> DirectoryBinding {
    DirectoryBinding {
        owner: sim_owner(1, 1),
        root: BrowserRootId("root".into()),
        mount_epoch: MountAuthorityEpoch(1),
        directory_epoch: DirectoryBindingEpoch::after(epoch - 1).unwrap(),
        locator: Vec::new(),
    }
}

fn random_basis(rng: &mut SimRng, scope: &NativeScope) -> CompletenessBasis {
    match rng.below(5) {
        0 => CompletenessBasis::Qualified {
            profile: "fixture".into(),
            scope: scope.clone(),
        },
        1 => CompletenessBasis::Qualified {
            profile: "fixture".into(),
            scope: NativeScope::KeyRange {
                after: None,
                through: None,
            },
        },
        2 => CompletenessBasis::ServerReported,
        3 => CompletenessBasis::KnownTruncated,
        _ => CompletenessBasis::Unknown,
    }
}

fn random_omissions(rng: &mut SimRng) -> OmissionCounts {
    let sometimes = |rng: &mut SimRng| {
        if rng.chance(1, 3) {
            rng.between(1, 3)
        } else {
            0
        }
    };
    OmissionCounts {
        unrepresentable: sometimes(rng),
        client_skipped: sometimes(rng),
        server_skipped: match rng.below(3) {
            0 => None,
            1 => Some(0),
            _ => Some(rng.between(1, 3)),
        },
        known_truncated: rng.chance(1, 4),
    }
}

/// Coverage claim strength; KnownTruncated states known incompleteness.
fn strength(basis: &CompletenessBasis) -> u8 {
    match basis {
        CompletenessBasis::Qualified { .. } => 3,
        CompletenessBasis::ServerReported => 2,
        CompletenessBasis::Unknown => 1,
        CompletenessBasis::KnownTruncated => 0,
    }
}

#[test]
fn b21_ordinary_ends_never_promote_completeness() {
    for_each_seed(
        "b21_ordinary_ends_never_promote_completeness",
        256,
        |seed| {
            let mut rng = SimRng::seeded(seed);
            let scope = NativeScope::Directory;
            let basis = random_basis(&mut rng, &scope);
            let omissions = random_omissions(&mut rng);
            let omitted = omissions.known_truncated
                || omissions.unrepresentable > 0
                || omissions.client_skipped > 0
                || omissions.server_skipped.is_some_and(|count| count > 0);
            let after = basis.clone().after_end(omissions);
            assert!(strength(&after) <= strength(&basis));
            assert_eq!(
                after == CompletenessBasis::KnownTruncated,
                omitted || basis == CompletenessBasis::KnownTruncated
            );
            if !matches!(basis, CompletenessBasis::Qualified { .. }) {
                assert!(!matches!(after, CompletenessBasis::Qualified { .. }));
            }
            // An undisclosed server count (None) is not a known omission.
            let start = rng.between(0, 10);
            let end = if rng.chance(1, 8) {
                start.saturating_sub(1)
            } else {
                start + rng.below(4)
            };
            let evidence = EnumerationEndEvidence {
                pass: PassId(1),
                directory_epoch: directory(1).directory_epoch,
                capability_epoch: CapabilityEpoch(1),
                scope: scope.clone(),
                interval: ObservationInterval {
                    start: Tick(start),
                    end: Tick(end),
                },
                signal: CompletionSignal::EofAndAllPriorReplies,
                legal_protocol_end: rng.chance(4, 5),
                all_dispatched_results_processed: rng.chance(4, 5),
                binding_and_query_still_applicable: rng.chance(4, 5),
                consistency: PageConsistency::TraversalObservation,
                basis: basis.clone(),
                omissions,
            };
            let scope_matches = match &basis {
                CompletenessBasis::Qualified {
                    scope: qualified, ..
                } => qualified == &scope,
                _ => true,
            };
            let completes = evidence.legal_protocol_end
                && evidence.all_dispatched_results_processed
                && evidence.binding_and_query_still_applicable
                && evidence.interval.start <= evidence.interval.end
                && scope_matches;
            assert_eq!(evidence.completed_basis(), completes.then_some(after));
        },
    );
}

#[test]
fn b30_generation_clamp_bounds_attempt_deadlines_only_for_clamped_rules() {
    for_each_seed(
        "b30_generation_clamp_bounds_attempt_deadlines_only_for_clamped_rules",
        256,
        |seed| {
            let mut rng = SimRng::seeded(seed);
            let requested = Tick(rng.between(0, 1_000));
            let operation = Tick(rng.between(0, 1_000));
            let generation = rng.chance(3, 4).then(|| Tick(rng.between(0, 1_000)));
            for (rule, clamps) in [
                (CompletionRule::HdfsGenerationClamped, true),
                (
                    CompletionRule::QualifiedSource {
                        clamp_to_generation: true,
                        profile: 1,
                    },
                    true,
                ),
                (CompletionRule::S3DispatchedBeforeExpiry, false),
                (CompletionRule::LocalOperationDeadline, false),
                (
                    CompletionRule::QualifiedSource {
                        clamp_to_generation: false,
                        profile: 2,
                    },
                    false,
                ),
            ] {
                let deadline = rule.attempt_deadline(requested, operation, generation);
                let unclamped = requested.min(operation);
                assert!(deadline <= unclamped, "{rule:?}");
                match (clamps, generation) {
                    (true, Some(expiry)) => {
                        assert_eq!(deadline, unclamped.min(expiry));
                        // A result completing after expiry is past its frozen deadline.
                        assert!(Tick(expiry.0 + 1) > deadline);
                    }
                    _ => assert_eq!(deadline, unclamped, "{rule:?}: expiry never retroactive"),
                }
            }
        },
    );
}

fn evidence(
    start: u64,
    end: u64,
    generation: Option<u64>,
    epoch: u64,
    capability: u64,
) -> ObservationEvidence {
    ObservationEvidence {
        interval: ObservationInterval {
            start: Tick(start),
            end: Tick(end),
        },
        native_sequence: NativeObservationSequence(start),
        entry_generation: generation.map(ObservationGeneration),
        directory_epoch: directory(epoch).directory_epoch,
        capability_epoch: CapabilityEpoch(capability),
    }
}

#[test]
fn b22_indirect_or_ambiguous_probes_never_prove_name_absence() {
    for_each_seed(
        "b22_indirect_or_ambiguous_probes_never_prove_name_absence",
        512,
        |seed| {
            let mut rng = SimRng::seeded(seed);
            let kind = *rng
                .pick(&[
                    ProbeKind::ExactName,
                    ProbeKind::PathResolvable,
                    ProbeKind::OpenedObject,
                    ProbeKind::Ambiguous,
                ])
                .unwrap();
            let finding = match rng.below(4) {
                0 => ProbeFinding::Indeterminate {
                    failure: Some(crate::workspace_browser::contract::BrowserFailure {
                        code: BrowserErrorCode::UnknownCause,
                        limiting_axis: None,
                    }),
                },
                1 => ProbeFinding::Indeterminate { failure: None },
                _ => ProbeFinding::AbsentInAuthorizedViewAt,
            };
            let small = |rng: &mut SimRng| rng.between(1, 2);
            let expected = small(&mut rng);
            let probe_epoch = small(&mut rng);
            let current_start = rng.between(0, 6);
            let current = evidence(
                current_start,
                current_start + rng.below(3),
                rng.chance(5, 6).then(|| small(&mut rng)),
                small(&mut rng),
                1,
            );
            let probe_start = rng.between(0, 10);
            let result = NameBindingProbeResult {
                probe: NameBindingProbe {
                    directory: directory(probe_epoch),
                    key: RawKey {
                        name: RawName::new(b"leaf".to_vec(), 8).unwrap(),
                        comparator: BrowserComparator::NoGlobalOrder,
                        facet: BrowserFacet::Name,
                    },
                    kind,
                    expected_observation: ObservationGeneration(expected),
                },
                evidence: evidence(
                    probe_start,
                    probe_start + rng.below(3),
                    rng.chance(5, 6).then(|| small(&mut rng)),
                    small(&mut rng),
                    small(&mut rng),
                ),
                finding: finding.clone(),
            };
            let proves = result.proves_name_absence(&current);
            if kind != ProbeKind::ExactName || finding != ProbeFinding::AbsentInAuthorizedViewAt {
                // SFTP NO_SUCH_FILE, an old opened object or FTP 550 alone never delete a leaf.
                assert!(!proves, "{kind:?} {finding:?}");
            }
            if proves {
                assert_eq!(
                    current.entry_generation,
                    Some(ObservationGeneration(expected))
                );
                assert_eq!(result.evidence.entry_generation, current.entry_generation);
                assert_eq!(
                    result.probe.directory.directory_epoch,
                    current.directory_epoch
                );
                assert!(current.interval.precedes(result.evidence.interval));
            }
        },
    );
    // Ambiguity is a budgeted recheck; only confirmed absence is terminal.
    assert_eq!(
        BrowserErrorCode::UnknownCause.recovery(),
        BrowserRecovery::BudgetedPermissionRecheck
    );
    assert_eq!(
        BrowserErrorCode::NotFound.recovery(),
        BrowserRecovery::Terminal
    );
}

#[test]
fn b09_acknowledgements_never_cross_last_sent_or_an_open_snapshot() {
    for_each_seed(
        "b09_acknowledgements_never_cross_last_sent_or_an_open_snapshot",
        512,
        |seed| {
            let mut rng = SimRng::seeded(seed);
            let last_sent = rng.between(0, 12);
            let last_acknowledgeable = rng.between(0, last_sent + 2);
            let acknowledged = rng.between(0, last_acknowledgeable + 2);
            let state = DeliveryWatermark {
                epoch: rng.between(1, 2),
                last_sent,
                acknowledged,
                last_acknowledgeable,
            };
            let boundaries: Vec<u64> = (1..=last_sent).filter(|_| rng.chance(1, 2)).collect();
            let epoch = rng.between(1, 2);
            let sequence = rng.between(0, 15);
            match validate_ack(state, epoch, sequence, &boundaries) {
                AckDecision::AdvanceTo(advanced) => {
                    assert_eq!(advanced, sequence);
                    assert_eq!(epoch, state.epoch);
                    assert!(advanced > state.acknowledged);
                    assert!(advanced <= state.last_acknowledgeable);
                    assert!(state.last_acknowledgeable <= state.last_sent);
                    assert!(
                        boundaries.contains(&advanced),
                        "only an atomic view boundary"
                    );
                }
                AckDecision::Duplicate => {
                    assert!(sequence <= state.acknowledged && epoch == state.epoch)
                }
                AckDecision::Refuse(AckRefusal::EpochMismatch) => assert_ne!(epoch, state.epoch),
                AckDecision::Refuse(AckRefusal::InvalidWatermark) => assert!(
                    state.acknowledged > state.last_acknowledgeable
                        || state.last_acknowledgeable > state.last_sent
                ),
                AckDecision::Refuse(AckRefusal::BeyondLastSent) => {
                    assert!(sequence > state.last_sent)
                }
                AckDecision::Refuse(AckRefusal::IncompleteSnapshot) => assert!(
                    sequence > state.last_acknowledgeable || !boundaries.contains(&sequence)
                ),
            }
        },
    );
}

#[test]
fn b09_patch_bases_must_be_exact_and_contiguous() {
    for_each_seed(
        "b09_patch_bases_must_be_exact_and_contiguous",
        512,
        |seed| {
            let mut rng = SimRng::seeded(seed);
            let near =
                |rng: &mut SimRng, value: u64| value.saturating_add(rng.below(3)).saturating_sub(1);
            let epoch = rng.between(1, 3);
            let applied = if rng.chance(1, 16) {
                u64::MAX
            } else {
                rng.between(0, 20)
            };
            let patch_epoch = near(&mut rng, epoch);
            let base = near(&mut rng, applied);
            let sequence = near(&mut rng, applied.saturating_add(1));
            let valid = validate_patch_base(epoch, applied, patch_epoch, base, sequence);
            assert_eq!(
                valid,
                epoch == patch_epoch && base == applied && applied.checked_add(1) == Some(sequence)
            );
        },
    );
}

#[test]
fn b09_status_targets_only_the_committed_view_at_the_next_sequence() {
    for_each_seed(
        "b09_status_targets_only_the_committed_view_at_the_next_sequence",
        512,
        |seed| {
            let mut rng = SimRng::seeded(seed);
            let view = |rng: &mut SimRng| {
                rng.chance(4, 5).then(|| BrowserViewVersion {
                    epoch: rng.between(1, 2),
                    sequence: rng.between(1, 3),
                })
            };
            let state = StatusDeliveryState {
                stream_epoch: rng.between(1, 2),
                last_event: if rng.chance(1, 16) {
                    MAX_BROWSER_SEQUENCE
                } else {
                    rng.between(0, 5)
                },
                committed_view: view(&mut rng),
            };
            let epoch = rng.between(1, 2);
            let sequence = state.last_event.saturating_add(rng.between(0, 2));
            let described = if rng.chance(1, 2) {
                state.committed_view
            } else {
                view(&mut rng)
            };
            let expected = if epoch != state.stream_epoch {
                Err(StatusRefusal::WrongEpoch)
            } else if sequence > MAX_BROWSER_SEQUENCE || state.last_event + 1 != sequence {
                Err(StatusRefusal::SequenceGap)
            } else if described != state.committed_view {
                Err(StatusRefusal::WrongCommittedView)
            } else {
                Ok(())
            };
            assert_eq!(
                validate_status_target(state, epoch, sequence, described),
                expected
            );
        },
    );
}

#[test]
fn b10_request_sequences_classify_exactly() {
    for_each_seed("b10_request_sequences_classify_exactly", 512, |seed| {
        let mut rng = SimRng::seeded(seed);
        let high_water = match rng.below(8) {
            0 => u64::MAX,
            1 => MAX_BROWSER_SEQUENCE,
            _ => rng.between(0, 20),
        };
        let request = match rng.below(8) {
            0 => MAX_BROWSER_SEQUENCE + rng.between(1, 3),
            _ => high_water
                .min(MAX_BROWSER_SEQUENCE)
                .saturating_add(rng.below(4))
                .saturating_sub(2),
        };
        let retained = match rng.below(3) {
            0 => None,
            1 => Some(true),
            _ => Some(false),
        };
        let decision = classify_request_sequence(high_water, request, retained);
        let expected = if request > MAX_BROWSER_SEQUENCE {
            RequestSequenceDecision::SequenceExhausted
        } else if request <= high_water {
            match retained {
                Some(true) => RequestSequenceDecision::Replay,
                Some(false) => RequestSequenceDecision::PayloadConflict,
                None => RequestSequenceDecision::RetryWindowExpired,
            }
        } else if high_water.checked_add(1) == Some(request) {
            RequestSequenceDecision::Accept
        } else {
            RequestSequenceDecision::OutOfOrder {
                expected: high_water + 1,
            }
        };
        assert_eq!(decision, expected);
        assert_eq!(
            decision.refusal().is_none(),
            matches!(
                decision,
                RequestSequenceDecision::Accept | RequestSequenceDecision::Replay
            )
        );
    });
}

#[test]
fn b10_bounded_receipt_windows_never_execute_a_sequence_twice_or_recreate_evicted_ones() {
    for_each_seed(
        "b10_bounded_receipt_windows_never_execute_a_sequence_twice_or_recreate_evicted_ones",
        128,
        |seed| {
            let mut rng = SimRng::seeded(seed);
            let capacity = rng.between(1, 6) as usize;
            let mut window = ReceiptWindow::new(capacity);
            let mut executed: Vec<u64> = Vec::new();
            let mut receipts: Vec<(u64, String, BrowserCommandReceipt)> = Vec::new();
            for step in 0..64u64 {
                let high_water = window.high_water();
                let (sequence, payload) = match rng.below(6) {
                    // Retry of an earlier command, same or conflicting payload.
                    0 | 1 if !receipts.is_empty() => {
                        let (sequence, payload, _) = receipts[rng.index(receipts.len())].clone();
                        let payload = if rng.chance(1, 3) {
                            format!("{payload}-changed")
                        } else {
                            payload
                        };
                        (sequence, payload)
                    }
                    2 => (high_water + rng.between(2, 4), format!("ahead-{step}")),
                    _ => (high_water + 1, format!("command-{step}")),
                };
                match window.admit(sequence, &payload) {
                    Admission::Accept => {
                        assert_eq!(sequence, high_water + 1);
                        assert!(!executed.contains(&sequence), "one execution per sequence");
                        executed.push(sequence);
                        let receipt = BrowserCommandReceipt::for_request(
                            sequence,
                            BrowserReceiptOutcome::Released,
                        );
                        window.record(sequence, payload.clone(), receipt.clone());
                        receipts.push((sequence, payload, receipt));
                    }
                    Admission::Answer(answer) => {
                        let original = receipts.iter().find(|(seq, _, _)| *seq == sequence);
                        let evicted = sequence + (capacity as u64) <= window.high_water();
                        let refusal = |refusal| {
                            BrowserCommandReceipt::for_request(
                                sequence,
                                BrowserReceiptOutcome::Refused { refusal },
                            )
                        };
                        match original {
                            _ if sequence > high_water + 1 => assert_eq!(
                                answer,
                                refusal(BrowserCommandRefusal::SequenceOutOfOrder {
                                    expected_sequence: high_water + 1
                                })
                            ),
                            Some(_) if evicted => {
                                assert_eq!(
                                    answer,
                                    refusal(BrowserCommandRefusal::RetryWindowExpired)
                                )
                            }
                            Some((_, original_payload, receipt))
                                if *original_payload == payload =>
                            {
                                assert_eq!(&answer, receipt, "identical replay")
                            }
                            Some(_) => {
                                assert_eq!(answer, refusal(BrowserCommandRefusal::PayloadConflict))
                            }
                            None => panic!("no receipt for an accepted sequence {sequence}"),
                        }
                    }
                }
                assert!(window.retained() <= capacity, "bounded history");
            }
            assert_eq!(executed, (1..=executed.len() as u64).collect::<Vec<_>>());
        },
    );
}
