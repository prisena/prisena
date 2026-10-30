//! Rule-level properties over the frozen contract's pure functions and types
//! only (no core): B25 comparator level, B21/B30 completion rules, B22 probe
//! rules, and the B09/B10 ack, patch-base, status and request-sequence rules.
//! Each property is stated independently of the function under test (an
//! independent oracle, single-field perturbations of valid inputs, or
//! invariants), never by re-deriving the expected value the same way. Each
//! runs over seeded inputs; a failure prints its replay seed.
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

/// Independent oracle for Java's `SignedBytes.lexicographicalComparator`:
/// widen each byte through `i8` and let `Vec<i16>` compare lexicographically.
fn java_oracle(left: &[u8], right: &[u8]) -> Ordering {
    let widen = |bytes: &[u8]| -> Vec<i16> { bytes.iter().map(|b| i16::from(*b as i8)).collect() };
    widen(left).cmp(&widen(right))
}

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
fn b25_java_signed_order_agrees_with_an_independent_oracle() {
    for_each_seed(
        "b25_java_signed_order_agrees_with_an_independent_oracle",
        64,
        |seed| {
            let mut rng = SimRng::seeded(seed);
            let names = mixed_names(&mut rng, 24);
            for a in &names {
                for b in &names {
                    let forward = JAVA.compare(a, b).unwrap();
                    assert_eq!(forward, java_oracle(a, b), "{a:?} {b:?}");
                    // The simulator's HDFS order key is a third implementation.
                    assert_eq!(
                        NativeOrder::JavaSigned
                            .key(a)
                            .cmp(&NativeOrder::JavaSigned.key(b)),
                        forward
                    );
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
                        assert_ne!(UNSIGNED.compare(a, b), Some(forward));
                    } else {
                        assert_eq!(UNSIGNED.compare(a, b), Some(forward));
                    }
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
fn b25_start_after_markers_resume_exactly_at_every_batch_boundary() {
    for_each_seed(
        "b25_start_after_markers_resume_exactly_at_every_batch_boundary",
        64,
        |seed| {
            let mut rng = SimRng::seeded(seed);
            let mut listing = mixed_names(&mut rng, 40);
            // The NameNode's order, from the independent oracle.
            listing.sort_by(|a, b| java_oracle(a, b));
            listing.dedup();
            let mut start = 0;
            while start < listing.len() {
                let end = (start + rng.between(1, 6) as usize).min(listing.len());
                if start > 0 {
                    let marker = &listing[start - 1];
                    // The comparator's startAfter selects exactly the rest of
                    // the listing: nothing re-listed, nothing skipped.
                    let resumed: Vec<&Vec<u8>> = listing
                        .iter()
                        .filter(|name| JAVA.strictly_after(marker, name))
                        .collect();
                    assert_eq!(resumed, listing[start..].iter().collect::<Vec<_>>());
                }
                start = end;
            }
            let mixes_leads = listing.iter().any(|name| name[0] >= 0x80)
                && listing.iter().any(|name| name[0] < 0x80);
            if mixes_leads {
                // The pre-#914 unsigned check rejects some valid adjacent pair.
                assert!(
                    !listing
                        .windows(2)
                        .all(|pair| UNSIGNED.strictly_after(&pair[0], &pair[1]))
                );
            }
        },
    );
}

fn directory(epoch: u64) -> DirectoryBinding {
    DirectoryBinding {
        expected_identity: None,
        owner: sim_owner(1, 1),
        root: BrowserRootId("root".into()),
        mount_epoch: MountAuthorityEpoch(1),
        directory_epoch: DirectoryBindingEpoch::after(epoch - 1).unwrap(),
        locator: Vec::new(),
    }
}

fn random_basis(rng: &mut SimRng) -> CompletenessBasis {
    match rng.below(4) {
        0 => CompletenessBasis::Qualified {
            profile: "fixture".into(),
            scope: NativeScope::Directory,
        },
        1 => CompletenessBasis::ServerReported,
        2 => CompletenessBasis::KnownTruncated,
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

fn valid_end(basis: CompletenessBasis, omissions: OmissionCounts) -> EnumerationEndEvidence {
    EnumerationEndEvidence {
        pass: PassId(1),
        directory_epoch: directory(1).directory_epoch,
        capability_epoch: CapabilityEpoch(1),
        scope: NativeScope::Directory,
        interval: ObservationInterval {
            start: Tick(3),
            end: Tick(5),
        },
        signal: CompletionSignal::EofAndAllPriorReplies,
        legal_protocol_end: true,
        all_dispatched_results_processed: true,
        binding_and_query_still_applicable: true,
        consistency: PageConsistency::TraversalObservation,
        basis,
        omissions,
    }
}

#[test]
fn b21_ordinary_ends_never_promote_completeness() {
    for_each_seed(
        "b21_ordinary_ends_never_promote_completeness",
        256,
        |seed| {
            let mut rng = SimRng::seeded(seed);
            let basis = random_basis(&mut rng);
            let omissions = random_omissions(&mut rng);
            // An undisclosed server count (None) is not a known omission.
            let omitted = omissions.known_truncated
                || omissions.unrepresentable > 0
                || omissions.client_skipped > 0
                || omissions.server_skipped.is_some_and(|count| count > 0);
            let evidence = valid_end(basis.clone(), omissions);
            let completed = evidence
                .completed_basis()
                .expect("every completion precondition holds");
            assert!(strength(&completed) <= strength(&basis), "never promoted");
            if omitted {
                assert_eq!(completed, CompletenessBasis::KnownTruncated);
            }
            if !matches!(basis, CompletenessBasis::Qualified { .. }) {
                assert!(!matches!(completed, CompletenessBasis::Qualified { .. }));
            }
            // Withdrawing any single precondition withdraws completion.
            let perturbations: [fn(&mut EnumerationEndEvidence); 5] = [
                |end| end.legal_protocol_end = false,
                |end| end.all_dispatched_results_processed = false,
                |end| end.binding_and_query_still_applicable = false,
                |end| {
                    end.interval = ObservationInterval {
                        start: Tick(6),
                        end: Tick(5),
                    }
                },
                |end| {
                    end.scope = NativeScope::KeyRange {
                        after: None,
                        through: None,
                    }
                },
            ];
            for (index, perturb) in perturbations.iter().enumerate() {
                let mut broken = evidence.clone();
                perturb(&mut broken);
                let qualified_scope_only = index == 4;
                if qualified_scope_only && !matches!(basis, CompletenessBasis::Qualified { .. }) {
                    continue; // scope only binds a qualified claim
                }
                assert_eq!(broken.completed_basis(), None, "perturbation {index}");
            }
        },
    );
}

#[test]
fn b30_generation_expiry_bounds_only_clamped_completion_rules() {
    for_each_seed(
        "b30_generation_expiry_bounds_only_clamped_completion_rules",
        256,
        |seed| {
            let mut rng = SimRng::seeded(seed);
            let requested = Tick(rng.between(0, 1_000));
            let operation = Tick(rng.between(0, 1_000));
            let expiry = Tick(rng.between(0, 1_000));
            let later = Tick(requested.0.max(operation.0) + rng.between(0, 10));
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
                let with = rule.attempt_deadline(requested, operation, Some(expiry));
                let without = rule.attempt_deadline(requested, operation, None);
                assert!(with <= requested && with <= operation, "{rule:?}");
                assert!(without <= requested && without <= operation, "{rule:?}");
                // A Generation outliving the attempt never matters.
                assert_eq!(
                    rule.attempt_deadline(requested, operation, Some(later)),
                    without
                );
                if clamps {
                    // No result completing after expiry can be within the deadline.
                    assert!(with <= expiry, "{rule:?}");
                } else {
                    // Natural expiry is never retroactive for these rules.
                    assert_eq!(with, without, "{rule:?}");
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
                        qualification_reason: None,
                        omissions: Default::default(),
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
fn b09_patch_bases_accept_exactly_the_contiguous_successor() {
    for_each_seed(
        "b09_patch_bases_accept_exactly_the_contiguous_successor",
        512,
        |seed| {
            let mut rng = SimRng::seeded(seed);
            let epoch = rng.between(1, 3);
            let applied = rng.between(0, 20);
            assert!(validate_patch_base(
                epoch,
                applied,
                epoch,
                applied,
                applied + 1
            ));
            // Every single-field perturbation of the valid patch is refused.
            let other = |rng: &mut SimRng, value: u64| value + rng.between(1, 3);
            assert!(!validate_patch_base(
                epoch,
                applied,
                other(&mut rng, epoch),
                applied,
                applied + 1
            ));
            assert!(!validate_patch_base(
                epoch,
                applied,
                epoch,
                other(&mut rng, applied),
                applied + 1
            ));
            if applied > 0 {
                assert!(!validate_patch_base(
                    epoch,
                    applied,
                    epoch,
                    applied - 1,
                    applied + 1
                ));
            }
            for sequence in [applied, applied + 2, other(&mut rng, applied + 1)] {
                assert!(!validate_patch_base(
                    epoch, applied, epoch, applied, sequence
                ));
            }
        },
    );
    // No successor exists past the integer domain.
    assert!(!validate_patch_base(1, u64::MAX, 1, u64::MAX, 0));
}

#[test]
fn b09_status_targets_only_the_committed_view_at_the_next_sequence() {
    for_each_seed(
        "b09_status_targets_only_the_committed_view_at_the_next_sequence",
        512,
        |seed| {
            let mut rng = SimRng::seeded(seed);
            let committed = rng.chance(4, 5).then(|| BrowserViewVersion {
                epoch: rng.between(1, 2),
                sequence: rng.between(1, 3),
            });
            let state = StatusDeliveryState {
                stream_epoch: rng.between(1, 3),
                last_event: rng.between(0, 5),
                committed_view: committed,
            };
            let next = state.last_event + 1;
            assert_eq!(
                validate_status_target(state, state.stream_epoch, next, committed),
                Ok(())
            );
            assert_eq!(
                validate_status_target(state, state.stream_epoch + 1, next, committed),
                Err(StatusRefusal::WrongEpoch)
            );
            for sequence in [state.last_event, next + 1] {
                assert_eq!(
                    validate_status_target(state, state.stream_epoch, sequence, committed),
                    Err(StatusRefusal::SequenceGap)
                );
            }
            let other_view = Some(BrowserViewVersion {
                epoch: 9,
                sequence: 9,
            });
            for described in [None, other_view] {
                if described != committed {
                    assert_eq!(
                        validate_status_target(state, state.stream_epoch, next, described),
                        Err(StatusRefusal::WrongCommittedView)
                    );
                }
            }
        },
    );
    let edge = StatusDeliveryState {
        stream_epoch: 1,
        last_event: MAX_BROWSER_SEQUENCE,
        committed_view: None,
    };
    assert_eq!(
        validate_status_target(edge, 1, MAX_BROWSER_SEQUENCE + 1, None),
        Err(StatusRefusal::SequenceGap)
    );
}

#[test]
fn b10_exactly_one_sequence_is_accepted_and_old_ones_never_execute() {
    for_each_seed(
        "b10_exactly_one_sequence_is_accepted_and_old_ones_never_execute",
        256,
        |seed| {
            let mut rng = SimRng::seeded(seed);
            let high_water = rng.between(0, 30);
            let retained = |rng: &mut SimRng| match rng.below(3) {
                0 => None,
                1 => Some(true),
                _ => Some(false),
            };
            let accepted: Vec<u64> = (0..=high_water + 6)
                .filter(|request| {
                    classify_request_sequence(high_water, *request, retained(&mut rng))
                        == RequestSequenceDecision::Accept
                })
                .collect();
            assert_eq!(accepted, vec![high_water + 1], "only the successor");
            for request in 0..=high_water {
                let held = retained(&mut rng);
                let decision = classify_request_sequence(high_water, request, held);
                assert!(
                    !matches!(
                        decision,
                        RequestSequenceDecision::Accept
                            | RequestSequenceDecision::OutOfOrder { .. }
                    ),
                    "an old sequence never executes again"
                );
                assert_eq!(
                    decision == RequestSequenceDecision::Replay,
                    held == Some(true)
                );
                assert_eq!(
                    decision == RequestSequenceDecision::RetryWindowExpired,
                    held.is_none()
                );
            }
            let ahead = high_water + rng.between(2, 9);
            assert_eq!(
                classify_request_sequence(high_water, ahead, None),
                RequestSequenceDecision::OutOfOrder {
                    expected: high_water + 1
                }
            );
            let unsafe_request = MAX_BROWSER_SEQUENCE + rng.between(1, 9);
            assert_eq!(
                classify_request_sequence(high_water, unsafe_request, retained(&mut rng)),
                RequestSequenceDecision::SequenceExhausted
            );
            assert_eq!(
                RequestSequenceDecision::SequenceExhausted.refusal(),
                Some(BrowserCommandRefusal::SequenceExhausted)
            );
        },
    );
}

#[test]
fn b10_bounded_receipt_windows_never_execute_a_sequence_twice_or_recreate_evicted_ones() {
    for_each_seed(
        "b10_bounded_receipt_windows_never_execute_a_sequence_twice_or_recreate_evicted_ones",
        128,
        |seed| {
            let mut rng = SimRng::seeded(seed);
            let capacity = rng.between(1, 6) as usize;
            let mut window = ReceiptWindow::new(capacity, 1 << 20);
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
                            Some(_) if evicted => assert_eq!(
                                answer,
                                refusal(BrowserCommandRefusal::RetryWindowExpired)
                            ),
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
