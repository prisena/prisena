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
    NamespaceDriver, NamespaceWork, NativeScope, ObservationGeneration, OperationPurpose,
    ProbeFinding, ProbeKind, RawKey, RawName, ResourceSettlement, StopReason,
    validate_hdfs_capabilities,
};
use crate::workspace_browser::wire::{
    BrowserComparator, BrowserErrorCode, BrowserFacet, BrowserLimitReason, BrowserRecovery,
    BrowserRelocation,
};

use super::authority::sim_failure;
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
use super::run::{
    ConformanceViolation, ListingOracle, OperationRun, RunPlan, StepRecord,
    check_qualified_coverage, check_run, missing_names,
};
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
                // Completeness: every name bound throughout the traversal and
                // not withheld by a declared quirk was delivered.
                if profile.quirks.truncate_after.is_none() {
                    let hide_dots = profile.quirks.hide_dot_names;
                    let hidden = move |name: &[u8]| hide_dots && name.starts_with(b".");
                    let oracle = ListingOracle {
                        namespace: &source.namespace,
                        directory,
                        hidden: &hidden,
                    };
                    assert_eq!(
                        missing_names(&run, &oracle),
                        Some(Vec::<Vec<u8>>::new()),
                        "{:?} missed names bound throughout its traversal",
                        profile.class
                    );
                }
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
        // The connection plus the task still waiting for the CLOSE reply.
        let stuck = LiveResources {
            file_descriptors: 1,
            sockets: 1,
            tasks: 1,
            ..LiveResources::default()
        };
        assert_eq!(remaining.live_resources(), stuck);
        assert_eq!(env.ledger().live(), stuck);
        assert_eq!(env.injector().stuck().len(), 1);
        // The CLOSE has no result yet: its cleanup ticket stays outstanding.
        assert_eq!(env.authority().unconsumed_tickets(), 1);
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
        // Released after the task exited, the ticket completes with its result;
        // dropped early, it never had one.
        assert_eq!(
            env.authority().unconsumed_tickets(),
            usize::from(drop_early)
        );
    }
}

#[test]
fn a_stop_during_a_held_reply_keeps_the_attempt_in_flight_until_drained() {
    for profile in [
        SimSourceProfile::ordered_token(),
        SimSourceProfile::unordered_handle(),
        SimSourceProfile::non_resumable_stream(StreamFlavor::Ftps),
    ] {
        for arrives in [true, false] {
            let env = SimEnv::new(19);
            let mut profile = profile.clone();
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
            let root = source.bind(&[]);
            let plan = RunPlan::listing(4);
            let mut running = pin!(source.list(&root, &plan));
            // Stopped, yet the held attempt has not ended: `finish` drains it.
            assert!(run_until_parked(running.as_mut(), env.clock()).is_pending());
            assert_eq!(env.injector().parked().len(), 1, "{:?}", profile.class);
            assert!(env.authority().unconsumed_tickets() >= 1);
            if arrives {
                env.injector().release(&PointMatch::kind(PointKind::Reply));
            } else {
                env.clock().advance(Duration::from_secs(3_610));
            }
            let Poll::Ready(run) = run_until_parked(running.as_mut(), env.clock()) else {
                panic!("the reply or the drain deadline ends the wait");
            };
            assert_eq!(check_run(&run), Vec::new(), "{:?}", profile.class);
            assert!(matches!(run.terminal(), Some(StepRecord::Stopped)));
            assert!(run.end().is_none());
            if arrives {
                assert_eq!(
                    run.settlement_resources(),
                    Some(ResourceSettlement::Released)
                );
            } else {
                // Never answered: the waiting task stays paid until it exits.
                assert_eq!(
                    run.settlement_resources(),
                    Some(ResourceSettlement::Quarantined)
                );
                assert!(!is_zero(env.ledger().live()));
                assert_eq!(env.injector().stuck().len(), 1);
                env.injector().release(&PointMatch::kind(PointKind::Reply));
            }
            drop(run);
            assert_released(&env);
        }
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
    // Stale reply: an S3 page read at dispatch is delivered after a later
    // HEAD saw the key gone. Its interval starts before the probe's, so
    // neither proves order (`ObservationInterval::precedes`).
    let env = SimEnv::new(29);
    let s3 = SimSource::new(
        &env,
        SimSourceProfile::ordered_token(),
        LookupBehavior::ByteExact,
    );
    s3.namespace
        .populate_files(&[], [b"other".to_vec(), b"stale".to_vec()], 1)
        .unwrap();
    let root = s3.bind(&[]);
    env.injector().once(
        PointMatch::kind(PointKind::Reply).ordinal(0),
        vec![Injection::Hold],
    );
    let plan = RunPlan::listing(10);
    let mut listing = pin!(s3.list(&root, &plan));
    assert!(run_until_parked(listing.as_mut(), env.clock()).is_pending());
    s3.namespace
        .apply(&Mutation::Delete {
            parent: vec![],
            name: b"stale".to_vec(),
        })
        .unwrap();
    env.clock().advance(Duration::from_millis(50));
    let probe = block_on(
        s3.probe(&root, &[b"stale"], ObservationGeneration(1), &plan),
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

#[test]
fn continuations_never_skip_batches_read_but_not_delivered() {
    // P1-1: a stop at the second delivery (S3, Local) or while the second
    // Local chunk read is in flight must not lose or repeat any entry.
    for (profile, kind, ordinal) in [
        (SimSourceProfile::ordered_token(), PointKind::Deliver, 1),
        (
            SimSourceProfile::non_resumable_stream(StreamFlavor::Local),
            PointKind::Deliver,
            1,
        ),
        (
            SimSourceProfile::non_resumable_stream(StreamFlavor::Local),
            PointKind::Reply,
            2,
        ),
    ] {
        let env = SimEnv::new(43);
        let mut profile = profile;
        profile.page_entries = 4;
        let class = profile.class;
        let source = SimSource::new(&env, profile, LookupBehavior::ByteExact);
        source
            .namespace
            .populate_files(&[], (b'a'..=b'l').map(|letter| vec![letter]), 1)
            .unwrap();
        let all = names(&source.namespace.entries(source.namespace.root()));
        env.injector().once(
            PointMatch::kind(kind).ordinal(ordinal),
            vec![Injection::Cancel(StopReason::Capacity), Injection::Hold],
        );
        let root = source.bind(&[]);
        let plan = RunPlan::listing(4);
        let mut first = {
            let mut running = pin!(source.list(&root, &plan));
            if let Poll::Ready(run) = run_until_parked(running.as_mut(), env.clock()) {
                run
            } else {
                // A stopped in-flight read is drained before settlement.
                env.injector().release(&PointMatch::kind(kind));
                match run_until_parked(running.as_mut(), env.clock()) {
                    Poll::Ready(run) => run,
                    Poll::Pending => panic!("the drained read settles"),
                }
            }
        };
        assert_eq!(check_run(&first), Vec::new(), "{class:?} {kind:?}");
        assert!(matches!(first.terminal(), Some(StepRecord::Stopped)));
        let continuation = first
            .continuation
            .take()
            .expect("the stopped listing can resume");
        let resumed = block_on(
            source.run(
                source.listing_request(&root),
                NamespaceWork::Enumerate(EnumerationStart::Continuation(continuation)),
                &plan,
            ),
            env.clock(),
        );
        assert_eq!(check_run(&resumed), Vec::new(), "{class:?} {kind:?}");
        let mut joined = first.names();
        joined.extend(resumed.names());
        assert_eq!(
            joined, all,
            "{class:?} {kind:?}: nothing lost, nothing repeated"
        );
        let end = resumed.end().expect("the resumed listing ends");
        assert!(end.legal_protocol_end);
        assert_eq!(
            end.completed_basis(),
            Some(CompletenessBasis::ServerReported)
        );
        drop(first);
        drop(resumed);
        assert_released(&env);
    }
}

#[test]
fn a_stuck_local_read_keeps_its_descriptor_and_is_never_resumed() {
    // A Local chunk read still blocked at the drain deadline holds the
    // stream's descriptor: it is quarantined with that read, never closed
    // under it and never handed to a continued read.
    let env = SimEnv::new(47);
    let mut profile = SimSourceProfile::non_resumable_stream(StreamFlavor::Local);
    profile.page_entries = 4;
    let source = SimSource::new(&env, profile, LookupBehavior::ByteExact);
    source
        .namespace
        .populate_files(&[], (b'a'..=b'l').map(|letter| vec![letter]), 1)
        .unwrap();
    env.injector().once(
        PointMatch::kind(PointKind::Reply).ordinal(2),
        vec![Injection::Cancel(StopReason::Capacity), Injection::Hold],
    );
    let root = source.bind(&[]);
    let plan = RunPlan::listing(4);
    let mut running = pin!(source.list(&root, &plan));
    assert!(run_until_parked(running.as_mut(), env.clock()).is_pending());
    assert_eq!(env.injector().parked().len(), 1);
    env.clock().advance(Duration::from_secs(3_610));
    let Poll::Ready(run) = run_until_parked(running.as_mut(), env.clock()) else {
        panic!("the drain deadline ends the wait");
    };
    assert_eq!(check_run(&run), Vec::new());
    assert!(matches!(run.terminal(), Some(StepRecord::Stopped)));
    assert!(
        run.continuation.is_none(),
        "a descriptor a stuck read holds is never handed on"
    );
    assert_eq!(
        run.settlement_resources(),
        Some(ResourceSettlement::Quarantined)
    );
    // The blocked read's buffer and task, and the descriptor it still holds.
    let stuck = LiveResources {
        bytes: 4_096,
        file_descriptors: 1,
        tasks: 1,
        ..LiveResources::default()
    };
    let remaining = run
        .settlement
        .as_ref()
        .and_then(|settlement| settlement.remaining.as_ref())
        .expect("quarantine keeps the stuck read's owner");
    assert_eq!(remaining.live_resources(), stuck);
    assert_eq!(env.ledger().live(), stuck);
    assert_eq!(env.injector().stuck().len(), 1);
    // The read returning is the descriptor's actual release.
    env.injector().release(&PointMatch::kind(PointKind::Reply));
    assert!(is_zero(remaining.live_resources()));
    drop(run);
    assert_released(&env);
}

#[test]
fn settlement_checks_accept_owned_draining_and_refuse_a_shared_stream_transfer() {
    let env = SimEnv::new(53);
    let local = SimSource::new(
        &env,
        SimSourceProfile::non_resumable_stream(StreamFlavor::Local),
        LookupBehavior::ByteExact,
    );
    local
        .namespace
        .populate_files(&[], (b'a'..=b'h').map(|letter| vec![letter]), 1)
        .unwrap();
    let root = local.bind(&[]);
    let in_flight = LiveResources {
        tasks: 1,
        ..LiveResources::default()
    };
    // Draining is legal while in-flight work keeps its original owner; only
    // an ownerless Draining contradicts the accounts.
    let mut ended = block_on(local.list(&root, &RunPlan::listing(10)), env.clock());
    assert_eq!(check_run(&ended), Vec::new());
    ended.settlement.as_mut().unwrap().facts.resources = ResourceSettlement::Draining;
    assert_eq!(
        check_run(&ended),
        vec![ConformanceViolation::DrainingWithoutOwner]
    );
    let (owner, task) = env.ledger().own_work(
        "draining",
        Some(ended.operation),
        LiveResources::default(),
        in_flight,
    );
    ended.settlement.as_mut().unwrap().remaining = Some(Box::new(owner));
    assert_eq!(check_run(&ended), Vec::new());
    task.exit();
    drop(ended);
    // A stream handed to a continuation while work stays retained is caught,
    // whatever the settlement claims.
    let partial = RunPlan {
        stop_after_batches: Some((1, StopReason::Capacity)),
        ..RunPlan::listing(3)
    };
    let mut stopped = block_on(local.list(&root, &partial), env.clock());
    assert_eq!(
        stopped.settlement_resources(),
        Some(ResourceSettlement::TransferredToObservation)
    );
    assert_eq!(check_run(&stopped), Vec::new());
    let (owner, task) = env.ledger().own_work(
        "stuck-read",
        Some(stopped.operation),
        LiveResources::default(),
        in_flight,
    );
    let settlement = stopped.settlement.as_mut().unwrap();
    settlement.facts.resources = ResourceSettlement::Quarantined;
    settlement.remaining = Some(Box::new(owner));
    assert_eq!(
        check_run(&stopped),
        vec![ConformanceViolation::StreamTransferMismatch {
            resources: ResourceSettlement::Quarantined,
            retained: true,
        }]
    );
    stopped.settlement.as_mut().unwrap().facts.resources =
        ResourceSettlement::TransferredToObservation;
    assert_eq!(
        check_run(&stopped),
        vec![ConformanceViolation::StreamTransferMismatch {
            resources: ResourceSettlement::TransferredToObservation,
            retained: true,
        }]
    );
    task.exit();
    drop(stopped);
    assert_released(&env);
}

#[test]
fn only_a_whole_traversal_from_beginning_is_judged_for_missing_names() {
    // A resumed run (token continuation, StartAfter) or a narrower key range
    // covers only names after its position: judged alone, the names its
    // predecessors delivered would look missing.
    let env = SimEnv::new(59);
    let mut profile = SimSourceProfile::ordered_token();
    profile.page_entries = 4;
    profile.end_basis = EndBasis::Qualified("sim-qualified".into());
    let s3 = SimSource::new(&env, profile, LookupBehavior::ByteExact);
    s3.namespace
        .populate_files(&[], (b'a'..=b'l').map(|letter| vec![letter]), 1)
        .unwrap();
    let all = names(&s3.namespace.entries(s3.namespace.root()));
    let root = s3.bind(&[]);
    let never = |_: &[u8]| false;
    let oracle = ListingOracle {
        namespace: &s3.namespace,
        directory: s3.namespace.root(),
        hidden: &never,
    };
    let whole = block_on(s3.list(&root, &RunPlan::listing(4)), env.clock());
    assert!(whole.from_beginning);
    assert_eq!(missing_names(&whole, &oracle), Some(Vec::new()));
    assert_eq!(check_qualified_coverage(&whole, &oracle), Vec::new());
    let partial = RunPlan {
        stop_after_batches: Some((1, StopReason::Capacity)),
        ..RunPlan::listing(4)
    };
    let mut first = block_on(s3.list(&root, &partial), env.clock());
    assert!(first.from_beginning);
    // Stopped before End: nothing to judge.
    assert_eq!(missing_names(&first, &oracle), None);
    assert_eq!(first.names(), all[..4].to_vec());
    let continuation = first
        .continuation
        .take()
        .expect("a stopped token listing resumes");
    let key = |name: &[u8]| RawKey {
        name: RawName::new(name.to_vec(), 64).unwrap(),
        comparator: BrowserComparator::Utf8UnsignedBytes,
        facet: BrowserFacet::Object,
    };
    let resumed = block_on(
        s3.run(
            s3.listing_request(&root),
            NamespaceWork::Enumerate(EnumerationStart::Continuation(continuation)),
            &RunPlan::listing(4),
        ),
        env.clock(),
    );
    let after = block_on(
        s3.run(
            s3.listing_request(&root),
            NamespaceWork::Enumerate(EnumerationStart::StartAfter(key(&all[3]))),
            &RunPlan::listing(4),
        ),
        env.clock(),
    );
    let ranged = block_on(
        s3.run(
            s3.driver.request(
                &root,
                NativeScope::KeyRange {
                    after: Some(key(&all[3])),
                    through: None,
                },
                OperationPurpose::InitialEnumeration,
            ),
            NamespaceWork::Enumerate(EnumerationStart::Beginning),
            &RunPlan::listing(4),
        ),
        env.clock(),
    );
    for run in [&resumed, &after, &ranged] {
        assert_eq!(check_run(run), Vec::new());
        assert_eq!(run.names(), all[4..].to_vec());
        assert!(matches!(
            run.end().and_then(|end| end.completed_basis()),
            Some(CompletenessBasis::Qualified { .. })
        ));
        assert!(!run.from_beginning);
        // The journal still binds the first four names, yet this run alone
        // was never asked for them.
        assert_eq!(missing_names(run, &oracle), None);
        assert_eq!(check_qualified_coverage(run, &oracle), Vec::new());
    }
    drop((whole, first, resumed, after, ranged));
    assert_released(&env);
}

#[test]
fn exact_name_probes_never_follow_a_replaced_directory_binding() {
    // P1-2: a probe through an old binding must not silently rebind by path.
    let env = SimEnv::new(47);
    let local = SimSource::new(
        &env,
        SimSourceProfile::non_resumable_stream(StreamFlavor::Local),
        LookupBehavior::ByteExact,
    );
    local.namespace.create_directory(&[], b"d").unwrap();
    local
        .namespace
        .create_file(&sim_path(&[b"d"]), b"x", 1)
        .unwrap();
    let plan = RunPlan::listing(10);
    let root = local.bind(&[]);
    let parent = block_on(local.list(&root, &plan), env.clock());
    let entry = parent.entries().next().expect("d is listed").clone();
    // Bound once through a listing, and once only from its parent's entry.
    let listed = local.bind(&sim_path(&[b"d"]));
    let first = block_on(local.list(&listed, &plan), env.clock());
    assert_eq!(first.names(), vec![b"x".to_vec()]);
    let from_entry = local
        .driver
        .child_binding(&root, &entry)
        .expect("d is navigable");
    local
        .namespace
        .apply(&Mutation::Replace {
            parent: vec![],
            name: b"d".to_vec(),
        })
        .unwrap();
    local
        .namespace
        .create_file(&sim_path(&[b"d"]), b"y", 1)
        .unwrap();
    let invalid = ProbeFinding::Indeterminate {
        failure: Some(sim_failure(BrowserErrorCode::ContinuationInvalid)),
    };
    for binding in [&listed, &from_entry] {
        let probed = block_on(
            local.probe(binding, &[b"x", b"y"], ObservationGeneration(1), &plan),
            env.clock(),
        );
        assert_eq!(check_run(&probed), Vec::new());
        assert!(probed.probes().all(|result| result.finding == invalid));
    }
    // A fresh binding of the same path observes the new directory.
    let fresh = local.bind(&sim_path(&[b"d"]));
    let probed = block_on(
        local.probe(&fresh, &[b"x", b"y"], ObservationGeneration(1), &plan),
        env.clock(),
    );
    let findings: Vec<&ProbeFinding> = probed.probes().map(|result| &result.finding).collect();
    assert_eq!(findings[0], &ProbeFinding::AbsentInAuthorizedViewAt);
    assert!(matches!(findings[1], ProbeFinding::PresentAt { .. }));
}

fn paged_s3(env: &SimEnv) -> SimSource {
    let mut profile = SimSourceProfile::ordered_token();
    profile.page_entries = 2;
    let s3 = SimSource::new(env, profile, LookupBehavior::ByteExact);
    s3.namespace
        .populate_files(&[], (b'a'..=b'h').map(|letter| vec![letter]), 1)
        .unwrap();
    s3
}

#[test]
fn revocation_refuses_in_flight_results_and_any_new_dispatch() {
    let plan = RunPlan::listing(2);
    // Revoked while the second page is in flight: that result is refused.
    let env = SimEnv::new(53);
    let s3 = paged_s3(&env);
    env.injector().once(
        PointMatch::kind(PointKind::Reply).ordinal(1),
        vec![Injection::Revoke],
    );
    let run = block_on(s3.list(&s3.bind(&[]), &plan), env.clock());
    assert_eq!(run.batches().count(), 1);
    assert_eq!(
        run.failure().map(|failure| failure.code),
        Some(BrowserErrorCode::Revoked)
    );
    let account = env.authority().account(run.operation);
    assert_eq!(account.refused, vec![BrowserErrorCode::Revoked]);
    drop(run);
    assert_released(&env);
    // Revoked between pages: the next dispatch is never admitted.
    let env = SimEnv::new(53);
    let s3 = paged_s3(&env);
    env.injector().once(
        PointMatch::kind(PointKind::Deliver).ordinal(0),
        vec![Injection::Revoke],
    );
    let run = block_on(s3.list(&s3.bind(&[]), &plan), env.clock());
    assert_eq!(run.batches().count(), 1);
    let account = env.authority().account(run.operation);
    assert_eq!(account.admission_refusals, vec![BrowserErrorCode::Revoked]);
    assert!(account.refused.is_empty());
    drop(run);
    // And a new operation cannot even acquire credentials from that Binding.
    let again = block_on(s3.list(&s3.bind(&[]), &plan), env.clock());
    assert_eq!(
        again.failure().map(|failure| failure.code),
        Some(BrowserErrorCode::Revoked)
    );
    assert_eq!(env.credentials().refused(), 1);
    drop(again);
    assert_released(&env);
}

#[test]
fn a_vault_lock_blocks_only_new_acquisition() {
    let plan = RunPlan::listing(2);
    let env = SimEnv::new(59);
    let s3 = paged_s3(&env);
    let all = names(&s3.namespace.entries(s3.namespace.root()));
    env.injector().once(
        PointMatch::kind(PointKind::Reply).ordinal(0),
        vec![Injection::LockVault],
    );
    // The Generation issued before the lock keeps working to the end.
    let locked_during = block_on(s3.list(&s3.bind(&[]), &plan), env.clock());
    assert_eq!(locked_during.names(), all);
    assert!(locked_during.end().is_some());
    drop(locked_during);
    let refused = block_on(s3.list(&s3.bind(&[]), &plan), env.clock());
    let failure = refused.failure().expect("no new acquisition while locked");
    assert_eq!(failure.code, BrowserErrorCode::CredentialUnavailable);
    assert_eq!(
        failure.code.recovery(),
        BrowserRecovery::AwaitCredentialAvailability
    );
    drop(refused);
    env.credentials().unlock_vault();
    let unlocked = block_on(s3.list(&s3.bind(&[]), &plan), env.clock());
    assert_eq!(unlocked.names(), all);
    assert_eq!(env.credentials().refused(), 1);
    assert_eq!(env.credentials().issued(), 2);
    drop(unlocked);
    assert_released(&env);
}

#[test]
fn a_stop_fence_refuses_results_completing_after_it() {
    let env = SimEnv::new(61);
    let s3 = paged_s3(&env);
    env.injector().once(
        PointMatch::kind(PointKind::Reply).ordinal(1),
        vec![Injection::Hold],
    );
    let root = s3.bind(&[]);
    let plan = RunPlan::listing(2);
    let mut running = pin!(s3.list(&root, &plan));
    assert!(run_until_parked(running.as_mut(), env.clock()).is_pending());
    let operation = env.injector().parked()[0].operation;
    // The core's local fence; it does not request a Driver stop.
    env.authority().fence(operation, StopReason::OwnerReleased);
    env.injector().release(&PointMatch::kind(PointKind::Reply));
    let Poll::Ready(run) = run_until_parked(running.as_mut(), env.clock()) else {
        panic!("released");
    };
    assert_eq!(run.batches().count(), 1);
    assert_eq!(
        run.failure().map(|failure| failure.code),
        Some(BrowserErrorCode::Cancelled)
    );
    let account = env.authority().account(operation);
    assert_eq!(account.refused, vec![BrowserErrorCode::Cancelled]);
    assert_eq!(account.fenced, Some(StopReason::OwnerReleased));
    drop(run);
    assert_released(&env);
}

#[test]
fn preparation_work_that_has_not_exited_stays_retained_and_paid() {
    use crate::workspace_browser::contract::StopHandle;
    let stuck = LiveResources {
        sockets: 1,
        tasks: 1,
        ..LiveResources::default()
    };
    // A KDC exchange that fails without exiting keeps its payment retained.
    let env = SimEnv::new(67);
    let hdfs = SimSource::new(
        &env,
        SimSourceProfile::ordered_range(),
        LookupBehavior::ByteExact,
    );
    env.injector().once(
        PointMatch::kind(PointKind::Acquire),
        vec![Injection::FailRetaining(sim_failure(
            BrowserErrorCode::EndpointUnavailable,
        ))],
    );
    let run = block_on(
        hdfs.list(&hdfs.bind(&[]), &RunPlan::listing(10)),
        env.clock(),
    );
    let failure = run
        .preparation_failure
        .as_ref()
        .expect("preparation failed");
    assert_eq!(failure.failure.code, BrowserErrorCode::EndpointUnavailable);
    assert_eq!(failure.cost.authentications, 1);
    let retained = failure.retained.as_ref().expect("the task is retained");
    assert_eq!(retained.live_resources(), stuck);
    // The idle channel permit is back at once; only the running task is paid.
    assert_eq!(hdfs.driver.free_channels(), 4);
    assert_eq!(env.ledger().live(), stuck);
    env.injector()
        .release(&PointMatch::kind(PointKind::Acquire));
    assert!(is_zero(retained.live_resources()));
    drop(run);
    assert!(is_zero(env.ledger().live()));
    assert!(env.ledger().violations().is_empty());
    // A KDC exchange held in flight and then stopped is charged and retained.
    let env = SimEnv::new(67);
    let hdfs = SimSource::new(
        &env,
        SimSourceProfile::ordered_range(),
        LookupBehavior::ByteExact,
    );
    env.injector()
        .once(PointMatch::kind(PointKind::Acquire), vec![Injection::Hold]);
    let request = hdfs.listing_request(&hdfs.bind(&[]));
    let stop = hdfs.driver.new_stop_handle(request.id);
    let mut preparing = pin!(hdfs.driver.prepare(request, stop.clone()));
    assert!(run_until_parked(preparing.as_mut(), env.clock()).is_pending());
    stop.request_stop(StopReason::Cancelled);
    let Poll::Ready(Err(failure)) = run_until_parked(preparing.as_mut(), env.clock()) else {
        panic!("stop ends the preparation");
    };
    assert_eq!(failure.failure.code, BrowserErrorCode::Cancelled);
    assert_eq!(failure.cost.authentications, 1);
    let retained = failure
        .retained
        .as_ref()
        .expect("the exchange is still running");
    assert_eq!(retained.live_resources(), stuck);
    assert_eq!(hdfs.driver.free_channels(), 4);
    env.injector()
        .release(&PointMatch::kind(PointKind::Acquire));
    drop(failure);
    assert!(is_zero(env.ledger().live()));
    assert!(env.ledger().violations().is_empty());
}

#[test]
fn conformance_checks_rest_on_accounts_and_the_journal_not_driver_reports() {
    // P1-4: the checker reads the authority and ledger, not self-reports.
    let env = SimEnv::new(71);
    let sftp = SimSource::new(
        &env,
        SimSourceProfile::unordered_handle(),
        LookupBehavior::ByteExact,
    );
    sftp.namespace
        .populate_files(&[], [b"a".to_vec(), b"b".to_vec()], 1)
        .unwrap();
    let mut run = block_on(
        sftp.list(&sftp.bind(&[]), &RunPlan::listing(10)),
        env.clock(),
    );
    assert_eq!(run.outstanding_at_end, Some(0));
    assert_eq!(check_run(&run), Vec::new());
    // An End that left admitted READDIRs unanswered is caught although the
    // evidence claims every dispatched result was processed.
    run.outstanding_at_end = Some(2);
    assert_eq!(
        check_run(&run),
        vec![ConformanceViolation::EndBeforePriorReplies { outstanding: 2 }]
    );
    run.outstanding_at_end = Some(0);
    // "Released" while the ledger still pays for the operation is caught.
    let live = LiveResources {
        bytes: 1,
        ..LiveResources::default()
    };
    run.live_after_finish = Some(live);
    assert_eq!(
        check_run(&run),
        vec![ConformanceViolation::ReleasedWithLiveResources { live }]
    );
    drop(run);
    // A Qualified claim over a silently truncated listing is caught by the journal.
    let env = SimEnv::new(71);
    let mut profile =
        SimSourceProfile::server_reported(ServerReportedFlavor::SilentTruncation { limit: 3 });
    profile.end_basis = EndBasis::Qualified("sim-qualified".into());
    let ftp = SimSource::new(&env, profile, LookupBehavior::ByteExact);
    ftp.namespace
        .populate_files(&[], (b'a'..=b'h').map(|letter| vec![letter]), 1)
        .unwrap();
    let run = block_on(ftp.list(&ftp.bind(&[]), &RunPlan::listing(10)), env.clock());
    let never = |_: &[u8]| false;
    let oracle = ListingOracle {
        namespace: &ftp.namespace,
        directory: ftp.namespace.root(),
        hidden: &never,
    };
    let violations = check_qualified_coverage(&run, &oracle);
    assert!(matches!(
        violations.as_slice(),
        [ConformanceViolation::QualifiedButIncomplete(missing)] if missing.len() == 5
    ));
    // The same truncation disclosed by the peer degrades the claim instead.
    let env = SimEnv::new(71);
    let mut profile =
        SimSourceProfile::server_reported(ServerReportedFlavor::PureFtpdTruncation { limit: 3 });
    profile.end_basis = EndBasis::Qualified("sim-qualified".into());
    let ftp = SimSource::new(&env, profile, LookupBehavior::ByteExact);
    ftp.namespace
        .populate_files(&[], (b'a'..=b'h').map(|letter| vec![letter]), 1)
        .unwrap();
    let run = block_on(ftp.list(&ftp.bind(&[]), &RunPlan::listing(10)), env.clock());
    let oracle = ListingOracle {
        namespace: &ftp.namespace,
        directory: ftp.namespace.root(),
        hidden: &never,
    };
    assert_eq!(check_qualified_coverage(&run, &oracle), Vec::new());
    assert_eq!(
        missing_names(&run, &oracle).map(|missing| missing.len()),
        Some(5)
    );
}

#[test]
fn hint_batches_respect_byte_bounds_and_report_a_replaced_root() {
    use super::hints::SimHintSource;
    use crate::workspace_browser::contract::{
        CapabilityEpoch, ChangeHint, ChangeHintLimits, ChangeHintRequest, ChangeHintScope,
        ChangeHintSource, ChangeHintStep, ChangeHintSubscription, CountAndBytes, Tick,
    };
    let env = SimEnv::new(73);
    let local = SimSource::new(
        &env,
        SimSourceProfile::non_resumable_stream(StreamFlavor::Local),
        LookupBehavior::ByteExact,
    );
    local.namespace.create_directory(&[], b"sub").unwrap();
    let source = SimHintSource::new(&env, &local.namespace, Duration::ZERO);
    let sub = local.bind(&sim_path(&[b"sub"]));
    // One Directory hint keeps 64 bytes plus its 7-byte locator paid.
    let limits = ChangeHintLimits {
        batch: CountAndBytes {
            count: 10,
            bytes: 150,
        },
        pending_flushes: 1,
    };
    let subscribe = |limits| {
        let watch = env.next_operation();
        let request = ChangeHintRequest {
            watch,
            scope: ChangeHintScope::Directory {
                directory: sub.clone(),
            },
            capability_epoch: CapabilityEpoch(1),
            limits,
            startup_deadline: Tick(u64::MAX),
        };
        block_on(
            source.subscribe(request, source.new_control(watch)),
            env.clock(),
        )
        .expect("startup")
    };
    let mut subscription = subscribe(limits);
    for name in [b"f1", b"f2", b"f3"] {
        local
            .namespace
            .create_file(&sim_path(&[b"sub"]), name, 1)
            .unwrap();
    }
    let mut delivered = 0;
    while delivered < 3 {
        let ChangeHintStep::Batch(batch) = block_on(subscription.next(), env.clock()) else {
            panic!("change batches");
        };
        assert!(batch.validate(limits).is_ok());
        assert!(batch.hints.len() <= 2, "the byte bound closes each batch");
        delivered += batch.hints.len();
    }
    // Replacing the watched directory itself is reported once as RootChanged.
    local
        .namespace
        .apply(&Mutation::Replace {
            parent: vec![],
            name: b"sub".to_vec(),
        })
        .unwrap();
    let ChangeHintStep::Batch(batch) = block_on(subscription.next(), env.clock()) else {
        panic!("root change");
    };
    assert!(batch.validate(limits).is_ok());
    assert!(matches!(
        batch.hints.as_slice(),
        [ChangeHint::Directory(invalidation)]
            if invalidation.reason == InvalidationReason::RootChanged
    ));
    drop(batch);
    drop(block_on(subscription.finish(), env.clock()));
    // A byte bound too small for even one root marker cannot run at all.
    let mut starved = subscribe(ChangeHintLimits {
        batch: CountAndBytes {
            count: 10,
            bytes: 16,
        },
        pending_flushes: 1,
    });
    assert!(matches!(
        block_on(starved.next(), env.clock()),
        ChangeHintStep::Failed(_)
    ));
    drop(block_on(starved.finish(), env.clock()));
    assert!(is_zero(env.ledger().live()));
}
