use super::*;
use crate::requested_layout;

#[path = "timeline_fixture_names.rs"]
mod fixtures;

fn inspect<'a>(profile: TimelineProfile, names: &[&'a str]) -> TimelineNames<'a> {
    inspect_timeline_names(profile, names, &TimelineLimits::default(), || {
        Ok::<_, Infallible>(())
    })
    .unwrap()
}

fn instant(entry: TimelineNameEntry<'_>) -> InstantDeclaration<'_> {
    match entry.declaration() {
        TimelineNameDeclaration::Instant(value) => value,
        TimelineNameDeclaration::Other => panic!("expected instant: {}", entry.basename()),
    }
}

#[test]
fn official_v6_cow_fixture_retains_all_six_state_files() {
    let names = inspect(TimelineProfile::Table6Layout1, &fixtures::V6_COW);
    assert_eq!(names.stats().instant_declarations, 6);
    for requested in ["20240418173550988", "20240418173551906"] {
        let group: Vec<_> = names
            .entries()
            .iter()
            .copied()
            .map(instant)
            .filter(|item| item.requested().as_str() == requested)
            .collect();
        assert_eq!(group.len(), 3);
        assert!(
            group
                .iter()
                .all(|item| item.action() == InstantAction::Commit)
        );
        assert!(group.iter().all(|item| item.matches_active_extension()));
        for state in [
            InstantState::Requested,
            InstantState::Inflight,
            InstantState::Completed,
        ] {
            assert_eq!(group.iter().filter(|item| item.state() == state).count(), 1);
        }
        let completed = group
            .iter()
            .find(|item| item.state() == InstantState::Completed)
            .unwrap();
        assert_eq!(
            completed.completion(),
            CompletionDeclaration::LayoutOneNotInName
        );
    }
}

#[test]
fn official_v8_cow_fixture_separates_request_and_completion() {
    let names = inspect(TimelineProfile::Table8Layout2, &fixtures::V8_COW);
    assert_eq!(names.stats().instant_declarations, 6);
    let completed: Vec<_> = names
        .entries()
        .iter()
        .copied()
        .map(instant)
        .filter(|item| item.state() == InstantState::Completed)
        .map(|item| (item.requested().as_str(), item.completion()))
        .collect();
    assert_eq!(
        completed,
        [
            (
                "20250713010535797",
                CompletionDeclaration::Explicit(InstantTime("20250713010536200"))
            ),
            (
                "20250713010536861",
                CompletionDeclaration::Explicit(InstantTime("20250713010537206"))
            ),
        ]
    );
    assert!(
        names
            .entries()
            .iter()
            .copied()
            .map(instant)
            .all(|item| item.matches_active_extension())
    );
    assert_eq!(
        names
            .entries()
            .iter()
            .copied()
            .map(instant)
            .filter(|item| item.completion() == CompletionDeclaration::Pending)
            .count(),
        4
    );
}

#[test]
fn official_v9_clustering_keeps_original_action_before_replacecommit() {
    let names = inspect(TimelineProfile::Table9Layout2, &fixtures::V9_CLUSTERING);
    assert_eq!(names.stats().instant_declarations, 36);
    let group: Vec<_> = names
        .entries()
        .iter()
        .copied()
        .map(instant)
        .filter(|item| item.requested().as_str() == "20260307135709297")
        .collect();
    assert_eq!(group.len(), 3);
    assert_eq!(
        group
            .iter()
            .filter(|item| item.action() == InstantAction::Clustering)
            .count(),
        2
    );
    let completed = group
        .iter()
        .find(|item| item.state() == InstantState::Completed)
        .unwrap();
    assert_eq!(completed.action(), InstantAction::ReplaceCommit);
    assert_eq!(
        completed.completion(),
        CompletionDeclaration::Explicit(InstantTime("20260307135709818"))
    );
    assert!(group.iter().all(|item| item.matches_active_extension()));
    assert!(group.iter().all(
        |item| item.action().comparable_action(names.profile()) == InstantAction::ReplaceCommit
    ));
    // A real replacecommit is independently present in the same Spark fixture.
    let replace_group: Vec<_> = names
        .entries()
        .iter()
        .copied()
        .map(instant)
        .filter(|item| item.requested().as_str() == "20260307135707243")
        .collect();
    assert_eq!(replace_group.len(), 3);
    assert!(
        replace_group
            .iter()
            .all(|item| item.action() == InstantAction::ReplaceCommit)
    );
}

#[test]
fn source_identity_duplicates_ties_and_other_members_are_not_discarded_or_sorted() {
    let names = [
        "9.commit",
        "2.commit",
        "9.commit",
        "hoodie.properties",
        "9.future_action.requested",
        "9.commit.crc",
    ];
    let parsed = inspect(TimelineProfile::Table6Layout1, &names);
    assert_eq!(parsed.entries().len(), names.len());
    for (index, entry) in parsed.entries().iter().copied().enumerate() {
        assert_eq!(entry.source_ordinal(), index);
        assert_eq!(entry.basename(), names[index]);
        assert!(std::ptr::eq(
            entry.basename().as_ptr(),
            names[index].as_ptr()
        ));
    }
    assert_eq!(
        parsed.entries()[3].declaration(),
        TimelineNameDeclaration::Other
    );
    assert_eq!(
        parsed.entries()[5].declaration(),
        TimelineNameDeclaration::Other
    );
    let unknown = instant(parsed.entries()[4]);
    assert_eq!(unknown.action(), InstantAction::Unknown("future_action"));
    assert!(!unknown.matches_active_extension());
}

#[test]
fn timestamp_declarations_use_hudi_string_order_without_calendar_or_numeric_guesses() {
    let names = [
        "00000000000000.commit",
        "00000000000000000.commit",
        "9.commit",
        "10.commit",
        "20240231000000000.commit",
    ];
    let parsed = inspect(TimelineProfile::Table6Layout1, &names);
    let times: Vec<_> = parsed
        .entries()
        .iter()
        .copied()
        .map(instant)
        .map(|item| item.requested())
        .collect();
    assert_eq!(times[0].as_str(), "00000000000000");
    assert_eq!(times[1].as_str(), "00000000000000000");
    assert!(times[2] > times[3]); // Lexicographic, not integer comparison.
    assert_eq!(times[4].as_str(), "20240231000000000"); // A declaration, not a calendar date.
}

#[test]
fn completion_unavailable_is_never_replaced_with_requested_time_or_zero() {
    let parsed = inspect(
        TimelineProfile::Table9Layout2,
        &["17.commit", "17.inflight", "17.commit.requested"],
    );
    assert_eq!(
        instant(parsed.entries()[0]).completion(),
        CompletionDeclaration::LegacyLayoutTwoModificationTimeRequired
    );
    for entry in &parsed.entries()[1..] {
        assert_eq!(instant(*entry).completion(), CompletionDeclaration::Pending);
    }
}

#[test]
fn active_extension_matrix_is_stricter_than_generic_java_generator_grammar() {
    let names = [
        "1.inflight",
        "1.commit.inflight",
        "1.commit.completed",
        "1.commit.REQUESTED",
        "1.compaction.requested",
        "1.compaction.inflight",
        "1.compaction",
        "1.logcompaction.requested",
        "1.logcompaction.inflight",
        "1.logcompaction",
        "1.savepoint.requested",
        "1.savepoint.inflight",
        "1.savepoint",
        "1.clustering.requested",
        "1.clustering.inflight",
        "1.clustering",
        "1.schemacommit",
        "1.clean",
        "1.rollback",
        "1.restore",
        "1.indexing",
    ];
    let v2 = inspect(TimelineProfile::Table9Layout2, &names);
    let actual: Vec<_> = v2
        .entries()
        .iter()
        .copied()
        .map(instant)
        .map(|item| item.matches_active_extension())
        .collect();
    assert_eq!(
        actual,
        [
            true, false, false, false, true, true, false, true, true, false, false, true, true,
            true, true, false, true, true, true, true, true
        ]
    );
    let v1 = inspect(TimelineProfile::Table6Layout1, &["1.clustering.requested"]);
    let clustering = instant(v1.entries()[0]);
    assert!(!clustering.matches_active_extension());
    assert_eq!(
        clustering.action().comparable_action(v1.profile()),
        InstantAction::Clustering
    );
    assert_eq!(
        InstantAction::Compaction.comparable_action(v1.profile()),
        InstantAction::Commit
    );
    assert_eq!(
        InstantAction::LogCompaction.comparable_action(v1.profile()),
        InstantAction::DeltaCommit
    );
}

#[test]
fn ambiguous_noncanonical_and_malformed_candidates_fail_with_original_context() {
    let cases = [
        (
            TimelineProfile::Table6Layout1,
            "1_2.commit",
            1,
            TimelineNameFailure::CompletionInLayoutOne,
        ),
        (
            TimelineProfile::Table9Layout2,
            "1_2.commit.requested",
            1,
            TimelineNameFailure::CompletionOnPending,
        ),
        (
            TimelineProfile::Table9Layout2,
            "1.inflight.requested",
            2,
            TimelineNameFailure::AmbiguousLegacyInflight,
        ),
        (
            TimelineProfile::Table9Layout2,
            "1.commit.nil",
            9,
            TimelineNameFailure::UnsupportedState,
        ),
        (
            TimelineProfile::Table9Layout2,
            "1.commit.unknown",
            9,
            TimelineNameFailure::UnsupportedState,
        ),
        (
            TimelineProfile::Table9Layout2,
            "1.commit.requested.more",
            18,
            TimelineNameFailure::ExtraComponents,
        ),
        (
            TimelineProfile::Table9Layout2,
            "1a.commit",
            1,
            TimelineNameFailure::InvalidTimestamp,
        ),
        (
            TimelineProfile::Table9Layout2,
            "1_2_3.commit",
            3,
            TimelineNameFailure::InvalidTimestamp,
        ),
        (
            TimelineProfile::Table9Layout2,
            "1_.commit",
            2,
            TimelineNameFailure::InvalidTimestamp,
        ),
        (
            TimelineProfile::Table9Layout2,
            "1.cömmit",
            3,
            TimelineNameFailure::InvalidAction,
        ),
        (
            TimelineProfile::Table9Layout2,
            "1.",
            2,
            TimelineNameFailure::MissingAction,
        ),
        (
            TimelineProfile::Table9Layout2,
            "1",
            1,
            TimelineNameFailure::MissingAction,
        ),
    ];
    for (profile, name, byte_offset, failure) in cases {
        assert_eq!(
            inspect_timeline_names(
                profile,
                &["hoodie.properties", name],
                &TimelineLimits::default(),
                || Ok::<_, Infallible>(())
            ),
            Err(TimelineError::Name {
                source_ordinal: 1,
                byte_offset,
                failure
            }),
            "{name}"
        );
    }
}

#[test]
fn basename_policy_refuses_path_aliases_even_for_other_members() {
    for name in [
        ".",
        "..",
        "../1.commit",
        "sub/1.commit",
        "sub\\1.commit",
        "a\0b",
    ] {
        assert!(
            matches!(
                inspect_timeline_names(
                    TimelineProfile::Table6Layout1,
                    &[name],
                    &TimelineLimits::default(),
                    || Ok::<_, Infallible>(())
                ),
                Err(TimelineError::Name {
                    failure: TimelineNameFailure::PathSyntax,
                    ..
                })
            ),
            "{name:?}"
        );
    }
    assert!(matches!(
        inspect_timeline_names(
            TimelineProfile::Table6Layout1,
            &[""],
            &TimelineLimits::default(),
            || Ok::<_, Infallible>(())
        ),
        Err(TimelineError::Name {
            failure: TimelineNameFailure::EmptyBasename,
            ..
        })
    ));
}

#[test]
fn every_limit_can_narrow_and_cannot_raise() {
    let defaults = TimelineLimits::default();
    let parsed = inspect(TimelineProfile::Table6Layout1, &["1.commit"]);
    let exact = TimelineLimits {
        max_entries: 1,
        max_name_bytes: 8,
        max_total_name_bytes: 8,
        max_instant_time_bytes: 1,
        max_work_units: parsed.stats().work_units,
    };
    assert!(
        inspect_timeline_names(
            TimelineProfile::Table6Layout1,
            &["1.commit"],
            &exact,
            || Ok::<_, Infallible>(())
        )
        .is_ok()
    );
    for (limits, expected) in [
        (
            TimelineLimits {
                max_entries: 0,
                ..exact
            },
            TimelineLimitAxis::Entries,
        ),
        (
            TimelineLimits {
                max_name_bytes: 7,
                ..exact
            },
            TimelineLimitAxis::NameBytes,
        ),
        (
            TimelineLimits {
                max_total_name_bytes: 7,
                ..exact
            },
            TimelineLimitAxis::TotalNameBytes,
        ),
        (
            TimelineLimits {
                max_instant_time_bytes: 0,
                ..exact
            },
            TimelineLimitAxis::InstantTimeBytes,
        ),
        (
            TimelineLimits {
                max_work_units: exact.max_work_units - 1,
                ..exact
            },
            TimelineLimitAxis::WorkUnits,
        ),
    ] {
        assert!(
            matches!(inspect_timeline_names(TimelineProfile::Table6Layout1, &["1.commit"], &limits, || Ok::<_, Infallible>(())), Err(TimelineError::Limit { axis, .. }) if axis == expected)
        );
    }
    for invalid in [
        TimelineLimits {
            max_entries: MAX_TIMELINE_ENTRIES + 1,
            ..defaults
        },
        TimelineLimits {
            max_name_bytes: MAX_TIMELINE_NAME_BYTES + 1,
            ..defaults
        },
        TimelineLimits {
            max_total_name_bytes: MAX_TIMELINE_TOTAL_NAME_BYTES + 1,
            ..defaults
        },
        TimelineLimits {
            max_instant_time_bytes: MAX_INSTANT_TIME_BYTES + 1,
            ..defaults
        },
        TimelineLimits {
            max_work_units: MAX_TIMELINE_WORK_UNITS + 1,
            ..defaults
        },
    ] {
        assert_eq!(
            timeline_storage_quote(0, &invalid),
            Err(TimelineError::InvalidLimits)
        );
    }
    let zero = TimelineLimits {
        max_entries: 0,
        max_name_bytes: 0,
        max_total_name_bytes: 0,
        max_instant_time_bytes: 0,
        max_work_units: 0,
    };
    assert!(
        inspect_timeline_names(TimelineProfile::Table6Layout1, &[], &zero, || Ok::<
            _,
            Infallible,
        >(()))
        .is_ok()
    );
}

#[test]
fn aggregate_bytes_and_fixed_count_ceilings_cover_every_occurrence() {
    let limits = TimelineLimits {
        max_total_name_bytes: 15,
        ..TimelineLimits::default()
    };
    assert!(matches!(
        inspect_timeline_names(
            TimelineProfile::Table6Layout1,
            &["1.commit", "1.commit"],
            &limits,
            || Ok::<_, Infallible>(())
        ),
        Err(TimelineError::Limit {
            axis: TimelineLimitAxis::TotalNameBytes,
            source_ordinal: Some(1)
        })
    ));
    let too_many = vec!["a"; MAX_TIMELINE_ENTRIES + 1];
    assert!(matches!(
        inspect_timeline_names(
            TimelineProfile::Table6Layout1,
            &too_many,
            &TimelineLimits::default(),
            || Ok::<_, Infallible>(())
        ),
        Err(TimelineError::Limit {
            axis: TimelineLimitAxis::Entries,
            source_ordinal: None
        })
    ));
    let widest = format!("{}.commit", "0".repeat(MAX_INSTANT_TIME_BYTES));
    assert!(
        inspect_timeline_names(
            TimelineProfile::Table6Layout1,
            &[&widest],
            &TimelineLimits::default(),
            || Ok::<_, Infallible>(())
        )
        .is_ok()
    );
    let wider = format!("0{widest}");
    assert!(matches!(
        inspect_timeline_names(
            TimelineProfile::Table6Layout1,
            &[&wider],
            &TimelineLimits::default(),
            || Ok::<_, Infallible>(())
        ),
        Err(TimelineError::Limit {
            axis: TimelineLimitAxis::InstantTimeBytes,
            ..
        })
    ));
}

#[test]
fn full_directory_byte_ceiling_succeeds_and_each_individual_name_is_bounded() {
    let name = "a".repeat(MAX_TIMELINE_NAME_BYTES);
    let names = vec![name.as_str(); MAX_TIMELINE_ENTRIES];
    let parsed = inspect(TimelineProfile::Table6Layout1, &names);
    assert_eq!(parsed.stats().entries, MAX_TIMELINE_ENTRIES);
    assert_eq!(
        parsed.stats().total_name_bytes,
        MAX_TIMELINE_TOTAL_NAME_BYTES
    );
    assert_eq!(parsed.stats().instant_declarations, 0);
    let over = "a".repeat(MAX_TIMELINE_NAME_BYTES + 1);
    assert!(matches!(
        inspect_timeline_names(
            TimelineProfile::Table6Layout1,
            &[&over],
            &TimelineLimits::default(),
            || Ok::<_, Infallible>(())
        ),
        Err(TimelineError::Limit {
            axis: TimelineLimitAxis::NameBytes,
            source_ordinal: Some(0)
        })
    ));
    let limits = TimelineLimits {
        max_instant_time_bytes: 1,
        ..TimelineLimits::default()
    };
    assert!(matches!(
        inspect_timeline_names(
            TimelineProfile::Table9Layout2,
            &["1_22.commit"],
            &limits,
            || Ok::<_, Infallible>(())
        ),
        Err(TimelineError::Limit {
            axis: TimelineLimitAxis::InstantTimeBytes,
            source_ordinal: Some(0)
        })
    ));
}

#[test]
fn interruption_preserves_caller_error_at_every_reached_checkpoint() {
    let names = vec!["20250713010535797_20250713010536200.commit"; 80];
    let mut checkpoints = 0;
    inspect_timeline_names(
        TimelineProfile::Table9Layout2,
        &names,
        &TimelineLimits::default(),
        || {
            checkpoints += 1;
            Ok::<_, usize>(())
        },
    )
    .unwrap();
    assert!(checkpoints > names.len());
    let quote = timeline_storage_quote(names.len(), &TimelineLimits::default()).unwrap();
    let mut observed_output_prefix = false;
    for stop in 1..=checkpoints {
        let mut calls = 0;
        let (result, allocations) = requested_layout::measure(|| {
            inspect_timeline_names(
                TimelineProfile::Table9Layout2,
                &names,
                &TimelineLimits::default(),
                || {
                    calls += 1;
                    if calls == stop { Err(stop) } else { Ok(()) }
                },
            )
        });
        assert!(matches!(result, Err(TimelineError::Interrupted(original)) if original == stop));
        assert_eq!(calls, stop);
        assert_eq!(allocations.live, 0);
        assert_eq!(allocations.reallocations, 0);
        assert!(allocations.requests <= 1);
        assert!(allocations.peak <= quote.entry_slots_bytes);
        observed_output_prefix |= allocations.requests == 1;
        if stop == 1 {
            assert_eq!(allocations.requests, 0);
        }
    }
    assert!(observed_output_prefix);
}

#[test]
fn complete_name_time_and_work_refusals_precede_any_output_allocation() {
    let defaults = TimelineLimits::default();
    let cases: &[(&[&str], TimelineLimits)] = &[
        (
            &["1.commit"],
            TimelineLimits {
                max_instant_time_bytes: 0,
                ..defaults
            },
        ),
        (
            &["a"],
            TimelineLimits {
                max_work_units: 2,
                ..defaults
            },
        ),
        (&["1.commit", "2.commit.nil"], defaults),
        (
            &["1.commit", "2_33.commit"],
            TimelineLimits {
                max_instant_time_bytes: 1,
                ..defaults
            },
        ),
        (&["1.commit", "2_3.commit.requested"], defaults),
    ];
    for (names, limits) in cases {
        let (result, allocations) = requested_layout::measure(|| {
            inspect_timeline_names(TimelineProfile::Table9Layout2, names, limits, || {
                Ok::<_, Infallible>(())
            })
        });
        assert!(result.is_err(), "{names:?}");
        assert_eq!(allocations.requests, 0, "{names:?}: {allocations:?}");
        assert_eq!(allocations.reallocations, 0);
        assert_eq!(allocations.peak, 0);
        assert_eq!(allocations.live, 0);
    }

    let names = ["1.commit", "2_3.commit"];
    let exact_work = inspect(TimelineProfile::Table9Layout2, &names)
        .stats()
        .work_units;
    // Validation itself fits; the replay would exceed the complete work
    // allowance by one. The pre-reservation replay check must reject it.
    let limits = TimelineLimits {
        max_work_units: exact_work - 1,
        ..defaults
    };
    let (result, allocations) = requested_layout::measure(|| {
        inspect_timeline_names(TimelineProfile::Table9Layout2, &names, &limits, || {
            Ok::<_, Infallible>(())
        })
    });
    assert!(matches!(
        result,
        Err(TimelineError::Limit {
            axis: TimelineLimitAxis::WorkUnits,
            source_ordinal: None
        })
    ));
    assert_eq!(allocations.requests, 0);
    assert_eq!(allocations.live, 0);
}

#[test]
fn requested_layout_observes_only_the_single_quoted_output_reservation() {
    let limits = TimelineLimits::default();
    let (quote, allocations) = requested_layout::measure(|| {
        timeline_storage_quote(fixtures::V9_CLUSTERING.len(), &limits).unwrap()
    });
    assert_eq!(allocations.requests, 0);
    let (stats, allocations) = requested_layout::measure(|| {
        let parsed = inspect(TimelineProfile::Table9Layout2, &fixtures::V9_CLUSTERING);
        parsed.stats()
    });
    assert_eq!(stats.entries, 36);
    assert_eq!(allocations.requests, 1);
    assert_eq!(allocations.reallocations, 0);
    assert_eq!(allocations.peak, quote.entry_slots_bytes);
    assert_eq!(allocations.live, 0);
    let zero = TimelineLimits {
        max_entries: 0,
        max_name_bytes: 0,
        max_total_name_bytes: 0,
        max_instant_time_bytes: 0,
        max_work_units: 0,
    };
    let (result, allocations) = requested_layout::measure(|| {
        inspect_timeline_names(TimelineProfile::Table6Layout1, &[], &zero, || {
            Ok::<_, Infallible>(())
        })
    });
    assert!(result.is_ok());
    assert_eq!(allocations.requests, 0);
    assert_eq!(allocations.live, 0);
}

#[test]
fn storage_quote_covers_retained_slots_and_handles_zero_or_huge_counts() {
    let limits = TimelineLimits::default();
    let parsed = inspect(TimelineProfile::Table6Layout1, &fixtures::V6_COW);
    let quote = timeline_storage_quote(6, &limits).unwrap();
    assert_eq!(
        quote.entry_slots_bytes,
        6 * size_of::<TimelineNameEntry<'_>>()
    );
    assert_eq!(
        quote.peak_requested_bytes,
        parsed.retained_storage_bytes().unwrap()
    );
    assert_eq!(
        timeline_storage_quote(0, &limits)
            .unwrap()
            .entry_slots_bytes,
        0
    );
    assert!(matches!(
        timeline_storage_quote(usize::MAX, &limits),
        Err(TimelineError::Limit {
            axis: TimelineLimitAxis::Entries,
            ..
        })
    ));
}

#[test]
fn supported_profile_pairs_are_exact_and_do_not_infer_versions() {
    assert_eq!(
        TimelineProfile::from_declared_versions(6, 1),
        Ok(TimelineProfile::Table6Layout1)
    );
    assert_eq!(
        TimelineProfile::from_declared_versions(8, 2),
        Ok(TimelineProfile::Table8Layout2)
    );
    assert_eq!(
        TimelineProfile::from_declared_versions(9, 2),
        Ok(TimelineProfile::Table9Layout2)
    );
    for (table_version, layout_version) in [(5, 1), (6, 2), (7, 1), (8, 1), (9, 1), (10, 2)] {
        assert_eq!(
            TimelineProfile::from_declared_versions(table_version, layout_version),
            Err(UnsupportedTimelineProfile {
                table_version,
                layout_version
            })
        );
    }
}

#[test]
fn one_name_declaration_matches_the_listing_and_its_refusals() {
    for (profile, names) in [
        (TimelineProfile::Table6Layout1, &fixtures::V6_COW[..]),
        (TimelineProfile::Table8Layout2, &fixtures::V8_COW[..]),
        (TimelineProfile::Table9Layout2, &fixtures::V9_CLUSTERING[..]),
    ] {
        let listing = inspect(profile, names);
        for entry in listing.entries() {
            assert_eq!(
                timeline_name_declaration(profile, entry.basename(), &TimelineLimits::default()),
                Ok(entry.declaration()),
                "{}",
                entry.basename()
            );
        }
    }
    for (name, failure) in [
        ("", TimelineNameFailure::EmptyBasename),
        ("..", TimelineNameFailure::PathSyntax),
        ("1/2.commit", TimelineNameFailure::PathSyntax),
        ("1_2.commit", TimelineNameFailure::CompletionInLayoutOne),
    ] {
        let listed = inspect_timeline_names(
            TimelineProfile::Table6Layout1,
            &[name],
            &TimelineLimits::default(),
            || Ok::<_, Infallible>(()),
        );
        let single = timeline_name_declaration(
            TimelineProfile::Table6Layout1,
            name,
            &TimelineLimits::default(),
        );
        assert_eq!(
            single.as_ref().map(|_| ()),
            listed.as_ref().map(|_| ()),
            "{name}"
        );
        assert!(matches!(
            single,
            Err(TimelineError::Name { failure: actual, .. }) if actual == failure
        ));
    }
}
