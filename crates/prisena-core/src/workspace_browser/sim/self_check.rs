//! Harness self-check: each fake honors the `SourceTraits` it declares
//! (order, continuation, completion signal, CompletenessBasis, probe
//! semantics), batches are truthful against the journal under churn, and the
//! harness itself is reproducible and leaves no unpaid or unreleased owner.
//! Evidence class: design correctness of the harness, nothing about a source.

use std::pin::pin;
use std::task::Poll;
use std::time::Duration;

use crate::workspace_browser::contract::{
    CompletenessBasis, CompletionSignal, DirectoryObservation, EnumerationStart,
    HintInvalidationExtent, InvalidationReason, LiveResources, NameBindingProbeResult,
    NamespaceDriver, NamespaceWork, ObservationGeneration, ProbeFinding, ProbeKind, RawKey,
    RawName, ResourceSettlement, StopReason, validate_hdfs_capabilities,
};
use crate::workspace_browser::wire::{
    BrowserComparator, BrowserErrorCode, BrowserFacet, BrowserLimitReason, BrowserRecovery,
    BrowserRelocation,
};

use super::driver::SimContinuation;
use super::env::SimEnv;
use super::exec::{block_on, run_until_parked};
use super::inject::{Injection, PointKind, PointMatch, RandomPlan};
use super::ledger::{LedgerViolation, is_zero};
use super::namespace::{LookupBehavior, Mutation, SimEntry, SimNode, random_name, sim_path};
use super::profile::{
    EndBasis, ReplyOrder, ServerReportedFlavor, SimSourceProfile, StreamEnd, StreamFlavor,
};
use super::rng::for_each_seed;
use super::run::{OperationRun, RunPlan, StepRecord, check_run};
use super::source::SimSource;

fn catalog() -> Vec<(SimSourceProfile, LookupBehavior)> {
    vec![
        (SimSourceProfile::ordered_token(), LookupBehavior::ByteExact),
        (SimSourceProfile::ordered_range(), LookupBehavior::ByteExact),
        (
            SimSourceProfile::unordered_handle(),
            LookupBehavior::ByteExact,
        ),
        (
            SimSourceProfile::non_resumable_stream(StreamFlavor::Local),
            LookupBehavior::CaseAndNormalizationInsensitive,
        ),
        (
            SimSourceProfile::non_resumable_stream(StreamFlavor::Ftps),
            LookupBehavior::ByteExact,
        ),
        (
            SimSourceProfile::server_reported(ServerReportedFlavor::PureFtpdTruncation {
                limit: 7,
            }),
            LookupBehavior::ByteExact,
        ),
        (
            SimSourceProfile::server_reported(ServerReportedFlavor::ProFtpdHiddenSkip),
            LookupBehavior::ByteExact,
        ),
        (
            SimSourceProfile::server_reported(ServerReportedFlavor::OpenSshUnstatableSkip),
            LookupBehavior::ByteExact,
        ),
    ]
}

fn names(entries: &[SimEntry]) -> Vec<Vec<u8>> {
    entries.iter().map(|entry| entry.name.clone()).collect()
}

fn sorted(mut names: Vec<Vec<u8>>) -> Vec<Vec<u8>> {
    names.sort();
    names
}

fn assert_released(env: &SimEnv) {
    assert!(is_zero(env.ledger().live()), "{:?}", env.ledger().owners());
    assert!(env.ledger().violations().is_empty());
    assert_eq!(env.authority().unconsumed_tickets(), 0);
}

fn populate(source: &SimSource, seed_stream: u64, max: u64) -> Vec<Vec<u8>> {
    let mut rng = source.env.rng(seed_stream);
    let count = rng.between(0, max);
    let generated: Vec<Vec<u8>> = (0..count).map(|_| random_name(&mut rng)).collect();
    source.namespace.populate_files(&[], generated, 7).unwrap();
    names(&source.namespace.entries(source.namespace.root()))
}

/// What a static listing must deliver, given the profile's server quirks.
fn expected_names(source: &SimSource) -> (Vec<Vec<u8>>, bool) {
    let profile = source.driver.profile();
    let mut expected: Vec<Vec<u8>> = source
        .namespace
        .entries(source.namespace.root())
        .into_iter()
        .filter(|entry| !(profile.quirks.hide_dot_names && entry.name.starts_with(b".")))
        .filter(|entry| !(profile.quirks.skip_unstatable && entry.node == SimNode::Unstatable))
        .map(|entry| entry.name)
        .collect();
    let mut truncated = false;
    if let Some((limit, _)) = profile.quirks.truncate_after
        && expected.len() > limit
    {
        expected.truncate(limit);
        truncated = true;
    }
    (expected, truncated)
}

#[test]
fn every_fake_lists_a_static_namespace_once_in_its_declared_order() {
    for_each_seed(
        "every_fake_lists_a_static_namespace_once_in_its_declared_order",
        12,
        |seed| {
            for (profile, lookup) in catalog() {
                let env = SimEnv::new(seed);
                let source = SimSource::new(&env, profile.clone(), lookup);
                populate(&source, 1, 300);
                let (expected, truncated) = expected_names(&source);
                let rows = env.rng(2).between(1, 40) as usize;
                let root = source.bind(&[]);
                let run = block_on(source.list(&root, &RunPlan::listing(rows)), env.clock());
                assert_eq!(check_run(&run), Vec::new(), "{:?}", profile.class);
                let end = run.end().expect("a static listing ends");
                assert_eq!(Some(end.signal), profile.traits.completion.value);
                assert!(end.legal_protocol_end && end.all_dispatched_results_processed);
                // Native order: delivered order is the server's own order.
                assert_eq!(run.names(), expected, "{:?}", profile.class);
                let basis = end.completed_basis().expect("a legal end completes");
                if truncated
                    && profile
                        .quirks
                        .truncate_after
                        .is_some_and(|(_, notice)| notice)
                {
                    assert_eq!(basis, CompletenessBasis::KnownTruncated);
                } else {
                    assert_eq!(basis, CompletenessBasis::ServerReported);
                }
                assert!(run.batches().all(|batch| batch.entries.len() <= rows));
                assert_eq!(
                    run.settlement_resources(),
                    Some(ResourceSettlement::Released)
                );
                drop(run);
                assert_released(&env);
            }
        },
    );
}

#[test]
fn token_continuations_and_start_after_resume_exactly_after_the_last_key() {
    for_each_seed(
        "token_continuations_and_start_after_resume_exactly_after_the_last_key",
        8,
        |seed| {
            let env = SimEnv::new(seed);
            let source = SimSource::new(
                &env,
                SimSourceProfile::ordered_token(),
                LookupBehavior::ByteExact,
            );
            let all = loop {
                let all = populate(&source, 1, 80);
                if all.len() >= 20 {
                    break all;
                }
                source
                    .namespace
                    .populate_files(&[], (0..20u8).map(|i| vec![b'k', i]), 1)
                    .ok();
            };
            let root = source.bind(&[]);
            let plan = RunPlan {
                stop_after_batches: Some((2, StopReason::Capacity)),
                ..RunPlan::listing(5)
            };
            let first = block_on(source.list(&root, &plan), env.clock());
            assert_eq!(check_run(&first), Vec::new());
            assert!(matches!(first.terminal(), Some(StepRecord::Stopped)));
            let Some(SimContinuation::Token(token)) =
                first
                    .continuation
                    .as_ref()
                    .map(|continuation| match continuation {
                        SimContinuation::Token(token) => SimContinuation::Token(token.clone()),
                        SimContinuation::Stream(_) => panic!("a token source returns a token"),
                    })
            else {
                panic!("a stopped token listing returns its validated token");
            };
            let request = source.listing_request(&root);
            let resumed = block_on(
                source.run(
                    request,
                    NamespaceWork::Enumerate(EnumerationStart::Continuation(
                        SimContinuation::Token(token.clone()),
                    )),
                    &RunPlan::listing(5),
                ),
                env.clock(),
            );
            let mut joined = first.names();
            joined.extend(resumed.names());
            assert_eq!(joined, all);
            // A resumed token stopped before its first page comes back unchanged.
            let request = source.listing_request(&root);
            env.injector().once(
                PointMatch::kind(PointKind::Dispatch).operation(request.id),
                vec![Injection::Cancel(StopReason::Capacity)],
            );
            let interrupted = block_on(
                source.run(
                    request,
                    NamespaceWork::Enumerate(EnumerationStart::Continuation(
                        SimContinuation::Token(token.clone()),
                    )),
                    &RunPlan::listing(5),
                ),
                env.clock(),
            );
            assert!(matches!(interrupted.terminal(), Some(StepRecord::Stopped)));
            assert!(matches!(
                &interrupted.continuation,
                Some(SimContinuation::Token(again)) if *again == token
            ));
            // StartAfter is positioning, not a token: same exact resumption.
            let marker = all[9].clone();
            let request = source.listing_request(&root);
            let after = block_on(
                source.run(
                    request,
                    NamespaceWork::Enumerate(EnumerationStart::StartAfter(RawKey {
                        name: RawName::new(marker, 64).unwrap(),
                        comparator: BrowserComparator::Utf8UnsignedBytes,
                        facet: BrowserFacet::Object,
                    })),
                    &RunPlan::listing(7),
                ),
                env.clock(),
            );
            assert_eq!(after.names(), all[10..].to_vec());
            // A token never crosses to another directory binding.
            let rebound = source.bind(&[]);
            let refused = block_on(
                source.run(
                    source.listing_request(&rebound),
                    NamespaceWork::Enumerate(EnumerationStart::Continuation(
                        SimContinuation::Token(token),
                    )),
                    &RunPlan::listing(5),
                ),
                env.clock(),
            );
            assert_eq!(
                refused.failure().map(|failure| failure.code),
                Some(BrowserErrorCode::ContinuationInvalid)
            );
            assert!(is_zero(env.ledger().live()));
        },
    );
}

#[test]
fn range_fake_keeps_the_hdfs_declaration_and_maps_special_returns() {
    let env = SimEnv::new(7);
    let source = SimSource::new(
        &env,
        SimSourceProfile::ordered_range(),
        LookupBehavior::ByteExact,
    );
    source.namespace.create_directory(&[], b"d").unwrap();
    for name in ["中", "a", "a中", "ab", "B"] {
        source
            .namespace
            .create_file(&sim_path(&[b"d"]), name.as_bytes(), 1)
            .unwrap();
    }
    let d = source.bind(&sim_path(&[b"d"]));
    let traits = source.driver.source_traits(&d).unwrap();
    assert!(validate_hdfs_capabilities(&traits, BrowserRelocation::RestartTraversal).is_ok());
    // Signed order across batch boundaries (B25 at the fake level).
    let run = block_on(source.list(&d, &RunPlan::listing(2)), env.clock());
    assert_eq!(check_run(&run), Vec::new());
    let expected: Vec<Vec<u8>> = ["中", "B", "a", "a中", "ab"]
        .iter()
        .map(|name| name.as_bytes().to_vec())
        .collect();
    assert_eq!(run.names(), expected);
    // No caller marker, cross-Slice continuation or per-name probe.
    let marker = RawKey {
        name: RawName::new(b"a".to_vec(), 8).unwrap(),
        comparator: BrowserComparator::JavaSignedBytes,
        facet: BrowserFacet::Name,
    };
    let refused = block_on(
        source.run(
            source.listing_request(&d),
            NamespaceWork::Enumerate(EnumerationStart::StartAfter(marker)),
            &RunPlan::listing(2),
        ),
        env.clock(),
    );
    assert_eq!(
        refused.failure().map(|failure| failure.code),
        Some(BrowserErrorCode::UnsupportedPath)
    );
    assert!(run.continuation.is_none());
    // The same binding sees its directory replaced by a new object.
    source
        .namespace
        .apply(&Mutation::Replace {
            parent: vec![],
            name: b"d".to_vec(),
        })
        .unwrap();
    let replaced = block_on(source.list(&d, &RunPlan::listing(2)), env.clock());
    assert!(matches!(
        replaced.batches().next().map(|batch| &batch.directory),
        Some(DirectoryObservation::IdentityChanged { .. })
    ));
    assert_eq!(
        replaced.failure().map(|failure| failure.code),
        Some(BrowserErrorCode::ContinuationInvalid)
    );
    // Path now a file; path missing; symlink in the path.
    source
        .namespace
        .apply(&Mutation::ReplaceWithFile {
            parent: vec![],
            name: b"d".to_vec(),
        })
        .unwrap();
    source
        .namespace
        .apply(&Mutation::CreateSymlink {
            parent: vec![],
            name: b"link".to_vec(),
            target: b"d".to_vec(),
        })
        .unwrap();
    for (path, observation, code) in [
        (
            sim_path(&[b"d"]),
            DirectoryObservation::ReplacedByNonDirectory,
            BrowserErrorCode::NotFound,
        ),
        (
            sim_path(&[b"gone"]),
            DirectoryObservation::AbsentInAuthorizedView,
            BrowserErrorCode::NotFound,
        ),
        (
            sim_path(&[b"link", b"x"]),
            DirectoryObservation::RefusedPath,
            BrowserErrorCode::UnsupportedPath,
        ),
    ] {
        let binding = source.bind(&path);
        let run = block_on(source.list(&binding, &RunPlan::listing(2)), env.clock());
        let batch = run.batches().next().expect("an observation batch");
        assert!(batch.entries.is_empty(), "never an empty-name child");
        assert_eq!(batch.directory, observation);
        assert_eq!(run.failure().map(|failure| failure.code), Some(code));
        assert!(run.end().is_none(), "never an empty directory");
    }
    assert_released(&env);
}

#[test]
fn handle_fake_never_ends_before_replies_dispatched_ahead_of_an_early_eof() {
    for order in [
        ReplyOrder::EofFirst,
        ReplyOrder::Reversed,
        ReplyOrder::Seeded(3),
        ReplyOrder::Dispatch,
    ] {
        let env = SimEnv::new(11);
        let mut profile = SimSourceProfile::unordered_handle();
        profile.reply_order = order;
        profile.page_entries = 3;
        profile.read_ahead = 4;
        let source = SimSource::new(&env, profile, LookupBehavior::ByteExact);
        let all = populate(&source, 5, 0);
        assert!(all.is_empty());
        source
            .namespace
            .populate_files(&[], (b'a'..=b'g').map(|letter| vec![letter]), 1)
            .ok();
        let all = names(&source.namespace.entries(source.namespace.root()));
        let root = source.bind(&[]);
        let run = block_on(source.list(&root, &RunPlan::listing(100)), env.clock());
        assert_eq!(check_run(&run), Vec::new(), "{order:?}");
        assert_eq!(sorted(run.names()), sorted(all), "{order:?}");
        let end = run.end().expect("ends after every prior reply");
        assert_eq!(end.signal, CompletionSignal::EofAndAllPriorReplies);
        assert_eq!(
            end.completed_basis(),
            Some(CompletenessBasis::ServerReported)
        );
        assert_released(&env);
    }
}

#[test]
fn server_reported_ends_degrade_or_stay_reported_and_never_qualify() {
    let env = SimEnv::new(5);
    // A test-only qualified profile still degrades on a disclosed truncation.
    let mut profile =
        SimSourceProfile::server_reported(ServerReportedFlavor::PureFtpdTruncation { limit: 3 });
    profile.end_basis = EndBasis::Qualified("sim-qualified".into());
    let source = SimSource::new(&env, profile, LookupBehavior::ByteExact);
    source
        .namespace
        .populate_files(&[], (b'a'..=b'h').map(|letter| vec![letter]), 1)
        .unwrap();
    let run = block_on(
        source.list(&source.bind(&[]), &RunPlan::listing(10)),
        env.clock(),
    );
    assert_eq!(run.names().len(), 3);
    let end = run.end().unwrap();
    assert!(end.omissions.known_truncated);
    assert_eq!(
        end.completed_basis(),
        Some(CompletenessBasis::KnownTruncated)
    );
    // Exactly at the peer limit nothing was cut, so no truncation is reported.
    let env = SimEnv::new(5);
    let exact = SimSource::new(
        &env,
        SimSourceProfile::server_reported(ServerReportedFlavor::PureFtpdTruncation { limit: 3 }),
        LookupBehavior::ByteExact,
    );
    exact
        .namespace
        .populate_files(&[], (b'a'..=b'c').map(|letter| vec![letter]), 1)
        .unwrap();
    let run = block_on(
        exact.list(&exact.bind(&[]), &RunPlan::listing(10)),
        env.clock(),
    );
    assert_eq!(run.names().len(), 3);
    assert_eq!(
        run.end().and_then(|end| end.completed_basis()),
        Some(CompletenessBasis::ServerReported)
    );
    // Undisclosed limits and silent skips stay ServerReported, never Qualified.
    for flavor in [
        ServerReportedFlavor::SilentTruncation { limit: 3 },
        ServerReportedFlavor::ProFtpdHiddenSkip,
        ServerReportedFlavor::OpenSshUnstatableSkip,
    ] {
        let env = SimEnv::new(5);
        let source = SimSource::new(
            &env,
            SimSourceProfile::server_reported(flavor),
            LookupBehavior::ByteExact,
        );
        source
            .namespace
            .populate_files(
                &[],
                [
                    b".hidden".to_vec(),
                    b"a".to_vec(),
                    b"b".to_vec(),
                    b"c".to_vec(),
                    b"d".to_vec(),
                ],
                1,
            )
            .unwrap();
        source
            .namespace
            .apply(&Mutation::MakeUnstatable {
                parent: vec![],
                name: b"b".to_vec(),
            })
            .unwrap();
        let run = block_on(
            source.list(&source.bind(&[]), &RunPlan::listing(10)),
            env.clock(),
        );
        let end = run.end().expect("ordinary end");
        assert_eq!(
            end.omissions.server_skipped, None,
            "{flavor:?}: undisclosed"
        );
        assert_eq!(
            end.completed_basis(),
            Some(CompletenessBasis::ServerReported),
            "{flavor:?}"
        );
        assert!(run.names().len() < 5, "{flavor:?}: something was hidden");
    }
    // FTP: 426/451 after data EOF fails; FIN without close_notify is no evidence.
    for (stream_end, completes) in [
        (StreamEnd::ControlFailure, false),
        (StreamEnd::TransportCut, false),
        (StreamEnd::Clean, true),
    ] {
        let env = SimEnv::new(5);
        let mut profile = SimSourceProfile::non_resumable_stream(StreamFlavor::Ftps);
        profile.stream_end = stream_end;
        let source = SimSource::new(&env, profile, LookupBehavior::ByteExact);
        source
            .namespace
            .populate_files(&[], [b"x".to_vec()], 1)
            .unwrap();
        let run = block_on(
            source.list(&source.bind(&[]), &RunPlan::listing(10)),
            env.clock(),
        );
        assert_eq!(
            run.end().and_then(|end| end.completed_basis()).is_some(),
            completes,
            "{stream_end:?}"
        );
        if stream_end == StreamEnd::ControlFailure {
            assert_eq!(
                run.failure().map(|failure| failure.code),
                Some(BrowserErrorCode::EndpointUnavailable)
            );
        }
        assert_released(&env);
    }
}

fn single_probe(run: &OperationRun<SimContinuation>) -> &NameBindingProbeResult {
    let mut probes = run.probes();
    let probe = probes.next().expect("one probe result");
    assert!(probes.next().is_none());
    probe
}

#[test]
fn probe_results_follow_each_declared_probe_kind() {
    let generation = ObservationGeneration(4);
    let plan = RunPlan::listing(10);
    // Local exact-name probe on a case-insensitive volume returns the actual spelling.
    let env = SimEnv::new(9);
    let local = SimSource::new(
        &env,
        SimSourceProfile::non_resumable_stream(StreamFlavor::Local),
        LookupBehavior::CaseAndNormalizationInsensitive,
    );
    local.namespace.create_file(&[], b"Report.TXT", 1).unwrap();
    let root = local.bind(&[]);
    let run = block_on(
        local.probe(&root, &[b"report.txt", b"missing"], generation, &plan),
        env.clock(),
    );
    assert_eq!(check_run(&run), Vec::new());
    let results: Vec<&NameBindingProbeResult> = run.probes().collect();
    assert!(matches!(
        &results[0].finding,
        ProbeFinding::PresentAt { actual_name: Some(actual), .. } if actual.bytes() == b"Report.TXT"
    ));
    assert_eq!(results[1].finding, ProbeFinding::AbsentInAuthorizedViewAt);
    assert_eq!(results[1].evidence.entry_generation, Some(generation));
    assert!(matches!(
        run.terminal(),
        Some(StepRecord::ProbesFinished(2))
    ));
    // After NFC→NFD and case respellings, the old spelling still resolves,
    // but only to the new actual spelling: no ghost of the old name (B22).
    local
        .namespace
        .create_file(&[], "Café".as_bytes(), 1)
        .unwrap();
    local
        .namespace
        .apply(&Mutation::decompose_rename(&[], "Café".as_bytes()))
        .unwrap();
    local
        .namespace
        .apply(&Mutation::case_rename(&[], b"Report.TXT"))
        .unwrap();
    let respelled = block_on(
        local.probe(
            &root,
            &["Café".as_bytes(), b"Report.TXT"],
            generation,
            &plan,
        ),
        env.clock(),
    );
    let actual: Vec<Vec<u8>> = respelled
        .probes()
        .map(|result| match &result.finding {
            ProbeFinding::PresentAt {
                actual_name: Some(actual),
                ..
            } => actual.bytes().to_vec(),
            other => panic!("respelled names stay present: {other:?}"),
        })
        .collect();
    assert_eq!(
        actual,
        vec!["Cafe\u{301}".as_bytes().to_vec(), b"rEPORT.txt".to_vec()]
    );
    // SFTP LSTAT: a missing leaf and a parent turned into a file look identical.
    let env = SimEnv::new(9);
    let sftp = SimSource::new(
        &env,
        SimSourceProfile::unordered_handle(),
        LookupBehavior::ByteExact,
    );
    sftp.namespace.create_directory(&[], b"d").unwrap();
    sftp.namespace.create_directory(&[], b"e").unwrap();
    sftp.namespace
        .create_file(&sim_path(&[b"d"]), b"leaf", 1)
        .unwrap();
    let d = sftp.bind(&sim_path(&[b"d"]));
    let e = sftp.bind(&sim_path(&[b"e"]));
    let present = block_on(sftp.probe(&d, &[b"leaf"], generation, &plan), env.clock());
    assert!(matches!(
        &single_probe(&present).finding,
        ProbeFinding::PresentAt {
            actual_name: None,
            ..
        }
    ));
    let leaf_gone = block_on(sftp.probe(&e, &[b"leaf"], generation, &plan), env.clock());
    sftp.namespace
        .apply(&Mutation::ReplaceWithFile {
            parent: vec![],
            name: b"d".to_vec(),
        })
        .unwrap();
    let parent_gone = block_on(sftp.probe(&d, &[b"leaf"], generation, &plan), env.clock());
    assert_eq!(
        single_probe(&leaf_gone).finding,
        single_probe(&parent_gone).finding
    );
    assert_eq!(
        single_probe(&leaf_gone).probe.kind,
        ProbeKind::PathResolvable
    );
    // FTP MLST 550: ambiguous, a budgeted recheck, never absence.
    let env = SimEnv::new(9);
    let ftp = SimSource::new(
        &env,
        SimSourceProfile::non_resumable_stream(StreamFlavor::Ftps),
        LookupBehavior::ByteExact,
    );
    let root = ftp.bind(&[]);
    let run = block_on(
        ftp.probe(&root, &[b"missing"], generation, &plan),
        env.clock(),
    );
    let ProbeFinding::Indeterminate {
        failure: Some(failure),
    } = &single_probe(&run).finding
    else {
        panic!("MLST 550 stays indeterminate");
    };
    assert_eq!(
        failure.code.recovery(),
        BrowserRecovery::BudgetedPermissionRecheck
    );
    // HDFS declares no per-name probe: the scope is refused before acquisition.
    let env = SimEnv::new(9);
    let hdfs = SimSource::new(
        &env,
        SimSourceProfile::ordered_range(),
        LookupBehavior::ByteExact,
    );
    assert!(hdfs.driver.profile().probe_kind().is_none());
    assert_eq!(env.credentials().issued(), 0);
}

#[test]
fn batches_are_truthful_against_the_journal_under_seeded_churn() {
    for_each_seed(
        "batches_are_truthful_against_the_journal_under_seeded_churn",
        10,
        |seed| {
            for (profile, lookup) in catalog() {
                let env = SimEnv::new(seed);
                env.injector().randomize(RandomPlan::churn(400), seed);
                let source = SimSource::new(&env, profile.clone(), lookup);
                populate(&source, 1, 120);
                let root = source.bind(&[]);
                let directory = source.namespace.root();
                let rows = env.rng(3).between(1, 30) as usize;
                let run = block_on(source.list(&root, &RunPlan::listing(rows)), env.clock());
                assert_eq!(check_run(&run), Vec::new(), "{:?}", profile.class);
                assert!(run.end().is_some(), "{:?}", profile.class);
                for batch in run.batches() {
                    for entry in &batch.entries {
                        let name = entry.key.name.bytes();
                        assert!(
                            source.namespace.was_present_during(
                                directory,
                                name,
                                batch.evidence.interval
                            ),
                            "{:?} reported {name:?} outside its evidence interval",
                            profile.class
                        );
                    }
                }
                drop(run);
                assert_released(&env);
            }
        },
    );
}

#[test]
fn generation_expiry_stops_dispatch_and_refuses_late_batches_by_the_frozen_rule() {
    // Third reply crosses the Generation expiry. HDFS clamps the attempt to
    // the Generation and refuses it; S3 admits the dispatched-before-expiry
    // result and only refuses the next dispatch (B30/B11 rule level).
    for (profile, delivered, refused_late) in [
        (SimSourceProfile::ordered_range(), 2, true),
        (SimSourceProfile::ordered_token(), 3, false),
    ] {
        let env = SimEnv::new(13);
        let mut profile = profile;
        profile.page_entries = 2;
        // Expiry falls inside the third attempt's own deadline.
        profile.credential_lifetime = Some(Duration::from_secs(1));
        let source = SimSource::new(&env, profile, LookupBehavior::ByteExact);
        source
            .namespace
            .populate_files(&[], (b'a'..=b'j').map(|letter| vec![letter]), 1)
            .unwrap();
        env.injector().once(
            PointMatch::kind(PointKind::Reply).ordinal(2),
            vec![Injection::ExpireGeneration],
        );
        let run = block_on(
            source.list(&source.bind(&[]), &RunPlan::listing(2)),
            env.clock(),
        );
        assert_eq!(run.batches().count(), delivered);
        assert_eq!(
            run.failure().map(|failure| failure.code),
            Some(BrowserErrorCode::Expired)
        );
        let account = env.authority().account(run.operation);
        assert_eq!(
            account.refused.contains(&BrowserErrorCode::Expired),
            refused_late
        );
        assert_eq!(
            account
                .admission_refusals
                .contains(&BrowserErrorCode::Expired),
            !refused_late
        );
        drop(run);
        assert_released(&env);
    }
}

#[test]
fn blocked_cleanup_quarantines_paid_resources_until_actual_release() {
    for drop_early in [false, true] {
        let env = SimEnv::new(17);
        let source = SimSource::new(
            &env,
            SimSourceProfile::unordered_handle(),
            LookupBehavior::ByteExact,
        );
        source
            .namespace
            .populate_files(&[], (0..250u16).map(|i| i.to_be_bytes().to_vec()), 1)
            .unwrap();
        env.injector()
            .once(PointMatch::kind(PointKind::Cleanup), vec![Injection::Hold]);
        let plan = RunPlan {
            stop_after_batches: Some((1, StopReason::Cancelled)),
            ..RunPlan::listing(100)
        };
        let root = source.bind(&[]);
        let mut running = pin!(source.list(&root, &plan));
        assert!(run_until_parked(running.as_mut(), env.clock()).is_pending());
        assert_eq!(env.injector().parked().len(), 1);
        // Stop does not end a cleanup wait; only its own deadline does.
        env.clock().advance(Duration::from_secs(3_605 + 5));
        let Poll::Ready(run) = run_until_parked(running.as_mut(), env.clock()) else {
            panic!("the cleanup deadline ends the wait");
        };
        assert_eq!(check_run(&run), Vec::new());
        let settlement = run.settlement.as_ref().unwrap();
        assert_eq!(settlement.facts.resources, ResourceSettlement::Quarantined);
        let remaining = settlement.remaining.as_ref().unwrap();
        let stuck = LiveResources {
            file_descriptors: 1,
            sockets: 1,
            ..LiveResources::default()
        };
        assert_eq!(remaining.live_resources(), stuck);
        assert_eq!(env.ledger().live(), stuck);
        assert_eq!(env.injector().stuck().len(), 1);
        let OperationRun { settlement, .. } = run;
        let mut remaining = settlement.and_then(|settlement| settlement.remaining);
        if drop_early {
            // A core dropping quarantine before actual exit is visible, and
            // the payment still counts until the task really exits.
            drop(remaining.take());
            assert!(matches!(
                env.ledger().violations().as_slice(),
                [LedgerViolation::DroppedBeforeTaskExit { .. }]
            ));
            assert_eq!(env.ledger().live(), stuck);
        }
        assert_eq!(
            env.injector()
                .release(&PointMatch::kind(PointKind::Cleanup)),
            1
        );
        if let Some(remaining) = &remaining {
            assert!(is_zero(remaining.live_resources()));
        }
        drop(remaining);
        assert!(is_zero(env.ledger().live()));
        assert_eq!(env.ledger().violations().len(), usize::from(drop_early));
    }
}

#[test]
fn a_stop_during_a_held_reply_drains_and_settles_without_leaks() {
    for profile in [
        SimSourceProfile::ordered_token(),
        SimSourceProfile::unordered_handle(),
        SimSourceProfile::non_resumable_stream(StreamFlavor::Ftps),
    ] {
        let env = SimEnv::new(19);
        let mut profile = profile;
        profile.page_entries = 4;
        let source = SimSource::new(&env, profile.clone(), LookupBehavior::ByteExact);
        source
            .namespace
            .populate_files(&[], (b'a'..=b'z').map(|letter| vec![letter]), 1)
            .unwrap();
        env.injector().once(
            PointMatch::kind(PointKind::Reply).ordinal(2),
            vec![
                Injection::Hold,
                Injection::Cancel(StopReason::OwnerReleased),
            ],
        );
        let run = block_on(
            source.list(&source.bind(&[]), &RunPlan::listing(4)),
            env.clock(),
        );
        assert_eq!(check_run(&run), Vec::new(), "{:?}", profile.class);
        assert!(matches!(run.terminal(), Some(StepRecord::Stopped)));
        assert!(run.end().is_none());
        drop(run);
        assert_released(&env);
    }
}

#[test]
fn the_same_seed_reproduces_the_same_trace_and_listing() {
    let trial = |seed: u64| {
        let env = SimEnv::new(seed);
        env.injector().randomize(RandomPlan::churn(500), seed);
        let source = SimSource::new(
            &env,
            SimSourceProfile::unordered_handle(),
            LookupBehavior::ByteExact,
        );
        populate(&source, 1, 200);
        let run = block_on(
            source.list(&source.bind(&[]), &RunPlan::listing(17)),
            env.clock(),
        );
        (
            env.injector().trace_digest(),
            run.names(),
            source.namespace.journal(),
        )
    };
    assert_eq!(trial(0xC0FFEE), trial(0xC0FFEE));
    assert_ne!(trial(0xC0FFEE).0, trial(0xBEEF).0);
}

#[test]
fn slow_consumers_end_peer_streams_while_local_streams_wait_and_resume() {
    let slow = RunPlan {
        consumer_delay: Duration::from_secs(40),
        patience: Duration::from_secs(30),
        ..RunPlan::listing(3)
    };
    let env = SimEnv::new(23);
    let ftp = SimSource::new(
        &env,
        SimSourceProfile::non_resumable_stream(StreamFlavor::Ftps),
        LookupBehavior::ByteExact,
    );
    ftp.namespace
        .populate_files(&[], (b'a'..=b'j').map(|letter| vec![letter]), 1)
        .unwrap();
    let run = block_on(ftp.list(&ftp.bind(&[]), &slow), env.clock());
    let failure = run.failure().expect("the peer stream lapsed");
    assert_eq!(
        failure.limiting_axis,
        Some(BrowserLimitReason::Backpressure)
    );
    assert_eq!(
        failure.code.recovery(),
        BrowserRecovery::AwaitCapacityOrScopeChange
    );
    drop(run);
    assert_released(&env);

    let env = SimEnv::new(23);
    let local = SimSource::new(
        &env,
        SimSourceProfile::non_resumable_stream(StreamFlavor::Local),
        LookupBehavior::ByteExact,
    );
    local
        .namespace
        .populate_files(&[], (b'a'..=b'j').map(|letter| vec![letter]), 1)
        .unwrap();
    let all = names(&local.namespace.entries(local.namespace.root()));
    let root = local.bind(&[]);
    let waited = block_on(local.list(&root, &slow), env.clock());
    assert_eq!(waited.names(), all);
    drop(waited);
    // Stopping keeps the observation-owned stream and its paid descriptor.
    let partial = RunPlan {
        stop_after_batches: Some((1, StopReason::Capacity)),
        ..RunPlan::listing(3)
    };
    let first = block_on(local.list(&root, &partial), env.clock());
    assert_eq!(
        first.settlement_resources(),
        Some(ResourceSettlement::TransferredToObservation)
    );
    assert_eq!(env.ledger().live().file_descriptors, 1);
    let OperationRun {
        continuation,
        steps,
        ..
    } = first;
    let Some(continuation @ SimContinuation::Stream(_)) = continuation else {
        panic!("Local keeps its forward stream");
    };
    let resumed = block_on(
        local.run(
            local.listing_request(&root),
            NamespaceWork::Enumerate(EnumerationStart::Continuation(continuation)),
            &RunPlan::listing(3),
        ),
        env.clock(),
    );
    let mut joined: Vec<Vec<u8>> = steps
        .iter()
        .filter_map(|step| match step {
            StepRecord::Batch(batch) => Some(batch.entries.iter()),
            _ => None,
        })
        .flatten()
        .map(|entry| entry.key.name.bytes().to_vec())
        .collect();
    joined.extend(resumed.names());
    assert_eq!(joined, all);
    drop(resumed);
    assert_released(&env);
}

#[test]
fn a_held_reply_arrives_late_with_its_original_interval() {
    // Stale reply: a Local chunk read at dispatch is delivered after a later
    // probe saw the name gone. Its interval starts before the probe's, so
    // neither proves order (`ObservationInterval::precedes`).
    let env = SimEnv::new(29);
    let local = SimSource::new(
        &env,
        SimSourceProfile::non_resumable_stream(StreamFlavor::Local),
        LookupBehavior::ByteExact,
    );
    local
        .namespace
        .populate_files(&[], [b"stale".to_vec(), b"other".to_vec()], 1)
        .unwrap();
    let root = local.bind(&[]);
    env.injector().once(
        PointMatch::kind(PointKind::Reply).ordinal(1),
        vec![Injection::Hold],
    );
    let plan = RunPlan::listing(10);
    let mut listing = pin!(local.list(&root, &plan));
    assert!(run_until_parked(listing.as_mut(), env.clock()).is_pending());
    local
        .namespace
        .apply(&Mutation::Delete {
            parent: vec![],
            name: b"stale".to_vec(),
        })
        .unwrap();
    env.clock().advance(Duration::from_millis(50));
    let probe = block_on(
        local.probe(&root, &[b"stale"], ObservationGeneration(1), &plan),
        env.clock(),
    );
    let negative = single_probe(&probe);
    assert_eq!(negative.finding, ProbeFinding::AbsentInAuthorizedViewAt);
    env.injector().release(&PointMatch::kind(PointKind::Reply));
    let Poll::Ready(listing) = run_until_parked(listing.as_mut(), env.clock()) else {
        panic!("released");
    };
    let positive = listing
        .batches()
        .find(|batch| {
            batch
                .entries
                .iter()
                .any(|entry| entry.key.name.bytes() == b"stale")
        })
        .expect("the stale positive still arrives");
    assert!(positive.evidence.interval.start < negative.evidence.interval.start);
    assert!(positive.evidence.interval.end > negative.evidence.interval.end);
    assert!(
        !positive
            .evidence
            .interval
            .precedes(negative.evidence.interval)
    );
    assert!(
        !negative
            .evidence
            .interval
            .precedes(positive.evidence.interval)
    );
    assert!(positive.evidence.native_sequence.0 > negative.evidence.native_sequence.0);
}

#[test]
fn nn_channel_reservation_waits_without_dropping_and_releases_on_failure() {
    use crate::workspace_browser::contract::StopHandle;
    let env = SimEnv::new(31);
    let mut profile = SimSourceProfile::ordered_range();
    profile.nn_channels = Some(1);
    let source = SimSource::new(&env, profile, LookupBehavior::ByteExact);
    let root = source.bind(&[]);
    let first_request = source.listing_request(&root);
    let first_stop = source.driver.new_stop_handle(first_request.id);
    let first = block_on(
        source.driver.prepare(first_request, first_stop),
        env.clock(),
    )
    .unwrap();
    assert_eq!(source.driver.free_channels(), 0);
    let second_request = source.listing_request(&root);
    let second_stop = source.driver.new_stop_handle(second_request.id);
    let mut second = pin!(source.driver.prepare(second_request, second_stop.clone()));
    assert!(run_until_parked(second.as_mut(), env.clock()).is_pending());
    // A Ready preparation's idle permit is released by its synchronous drop.
    drop(first);
    let Poll::Ready(Ok(second)) = run_until_parked(second.as_mut(), env.clock()) else {
        panic!("the freed channel admits the waiting preparation");
    };
    assert_eq!(source.driver.free_channels(), 0);
    // A stopped waiter completes with Cancelled; nothing idle is retained.
    let third_request = source.listing_request(&root);
    let third_stop = source.driver.new_stop_handle(third_request.id);
    let mut third = pin!(source.driver.prepare(third_request, third_stop.clone()));
    assert!(run_until_parked(third.as_mut(), env.clock()).is_pending());
    third_stop.request_stop(StopReason::Cancelled);
    let Poll::Ready(Err(failure)) = run_until_parked(third.as_mut(), env.clock()) else {
        panic!("stop completes the waiter");
    };
    assert_eq!(failure.failure.code, BrowserErrorCode::Cancelled);
    assert!(failure.retained.is_none());
    drop(second);
    assert_eq!(source.driver.free_channels(), 1);
    assert!(is_zero(env.ledger().live()));
}

#[test]
fn hint_source_reports_changes_flushes_and_coalesces_without_claiming_coverage() {
    use super::hints::SimHintSource;
    use crate::workspace_browser::contract::{
        ChangeHint, ChangeHintControl, ChangeHintLimits, ChangeHintRequest, ChangeHintScope,
        ChangeHintSource, ChangeHintStep, ChangeHintSubscription, CountAndBytes, FlushId,
        SubtreeHintBounds, Tick,
    };
    let env = SimEnv::new(37);
    let local = SimSource::new(
        &env,
        SimSourceProfile::non_resumable_stream(StreamFlavor::Local),
        LookupBehavior::ByteExact,
    );
    local.namespace.create_directory(&[], b"sub").unwrap();
    let source = SimHintSource::new(&env, &local.namespace, Duration::from_millis(30));
    let root = local.bind(&[]);
    let limits = ChangeHintLimits {
        batch: CountAndBytes {
            count: 2,
            bytes: 4_096,
        },
        pending_flushes: 1,
    };
    let bounds = SubtreeHintBounds {
        max_depth: 4,
        max_relative_path_bytes: 64,
        max_observed_directories: 8,
    };
    let watch = env.next_operation();
    let control = source.new_control(watch);
    let request = ChangeHintRequest {
        watch,
        scope: ChangeHintScope::Subtree {
            root: root.clone(),
            bounds,
        },
        capability_epoch: crate::workspace_browser::contract::CapabilityEpoch(1),
        limits,
        startup_deadline: Tick(u64::MAX),
    };
    let mut subscription =
        block_on(source.subscribe(request, control.clone()), env.clock()).expect("startup");
    local
        .namespace
        .create_file(&sim_path(&[b"sub"]), b"f", 1)
        .unwrap();
    {
        // Within latency: nothing is delivered until time passes or a flush.
        let mut next = pin!(subscription.next());
        assert!(run_until_parked(next.as_mut(), env.clock()).is_pending());
        env.clock().advance(Duration::from_millis(30));
        let Poll::Ready(ChangeHintStep::Batch(batch)) =
            run_until_parked(next.as_mut(), env.clock())
        else {
            panic!("the change becomes visible after latency");
        };
        assert!(batch.validate(limits).is_ok());
        let [ChangeHint::Subtree(hint)] = batch.hints.as_slice() else {
            panic!("one subtree hint");
        };
        assert_eq!(hint.extent, HintInvalidationExtent::Directory);
        assert_eq!(hint.reason, InvalidationReason::Changed);
    }
    local.namespace.create_file(&[], b"g", 1).unwrap();
    control.request_flush(FlushId(1)).unwrap();
    assert!(
        control.request_flush(FlushId(2)).is_err(),
        "bounded flush queue"
    );
    assert!(matches!(
        block_on(subscription.next(), env.clock()),
        ChangeHintStep::Batch(_)
    ));
    assert!(matches!(
        block_on(subscription.next(), env.clock()),
        ChangeHintStep::FlushCompleted { id: FlushId(1), .. }
    ));
    // A backlog beyond capacity coalesces to one root-wide Overflow.
    for index in 0..20u8 {
        local.namespace.create_file(&[], &[b'n', index], 1).unwrap();
    }
    env.clock().advance(Duration::from_millis(30));
    let ChangeHintStep::Batch(batch) = block_on(subscription.next(), env.clock()) else {
        panic!("overflow batch");
    };
    assert!(matches!(
        batch.hints.as_slice(),
        [ChangeHint::Subtree(hint)] if hint.reason == InvalidationReason::Overflow
            && hint.extent == HintInvalidationExtent::ObservedSubtree
    ));
    drop(batch);
    source.inject(InvalidationReason::WatchUnavailable);
    assert!(matches!(
        block_on(subscription.next(), env.clock()),
        ChangeHintStep::Batch(_)
    ));
    assert!(matches!(
        block_on(subscription.next(), env.clock()),
        ChangeHintStep::Failed(_)
    ));
    drop(block_on(subscription.finish(), env.clock()));
    assert!(is_zero(env.ledger().live()));
}
