//! Original requested-Layout/failure/cancel checks share the leaf's one allocator.
use crate::cow_selection::*;
use crate::cow_selection_fixture_sources as fixtures;
use crate::requested_layout::{self, Profile as Seen};
fn observe<T>(fail: usize, action: impl FnOnce() -> T) -> (T, Seen) {
    requested_layout::measure_with_failure(fail, action)
}
fn bounded(s: Seen, q: AllocationQuote) {
    assert_eq!(s.reallocations, 0, "{s:?}");
    assert_eq!(s.live, 0, "{s:?}");
    assert!(s.peak <= q.peak_requested_bytes, "{s:?} > {q:?}");
    assert!(s.requested <= q.cumulative_requested_bytes, "{s:?} > {q:?}");
}
fn fixture() -> &'static fixtures::Fixture {
    fixtures::ALL
        .iter()
        .find(|f| f.name == "v6_nonpartitioned")
        .unwrap()
}
#[test]
fn prior_quote_and_all_shape_budget_refusals_allocate_zero() {
    for f in fixtures::ALL {
        let (out, s) = observe(0, || quote(f.input, Limits::default()));
        assert!(out.is_ok());
        assert_eq!(s.requests, 0);
    }
    let f = fixture();
    for limits in [
        Limits {
            active_entries: 0,
            ..Default::default()
        },
        Limits {
            physical_members: 0,
            ..Default::default()
        },
        Limits {
            metadata_bytes: 0,
            ..Default::default()
        },
        Limits {
            path_bytes: 0,
            ..Default::default()
        },
        Limits {
            requested_heap_bytes: 0,
            ..Default::default()
        },
        Limits {
            groups: usize::MAX,
            ..Default::default()
        },
    ] {
        let mut checks = 0;
        let (result, s) = observe(0, || {
            select(f.input, limits, || {
                checks += 1;
                Ok::<_, ()>(())
            })
        });
        assert!(matches!(result, Err(Error::Quote(_))));
        assert_eq!(checks, 0);
        assert_eq!(s.requests, 0);
    }
    // Byte admission precedes the prior wrapper's source association comparison.
    let huge = vec![b'x'; 300 * 1024];
    let members = [Member {
        name: "hoodie.properties",
        kind: Kind::File,
        bytes: huge.len() as u64,
        payload: Some(&huge),
    }];
    let input = Input {
        active: Namespace {
            members: &members,
            ..f.input.active
        },
        ..f.input
    };
    let (result, s) = observe(0, || select(input, Limits::default(), || Ok::<_, ()>(())));
    assert!(matches!(
        result,
        Err(Error::Quote(QuoteError::Bytes("aggregate metadata")))
    ));
    assert_eq!(s.requests, 0);
}
#[test]
fn all_original_fixture_successes_fit_peak_cumulative_and_actual_retention() {
    for f in fixtures::ALL {
        let q = quote(f.input, Limits::default()).unwrap();
        let (out, seen) = observe(0, || {
            select(f.input, Limits::default(), || Ok::<_, ()>(())).unwrap()
        });
        let actual = out.retained_heap_bytes().unwrap();
        assert!(actual <= q.retained_heap_upper_bytes);
        assert_eq!(seen.live, actual, "only the arena survives");
        assert_eq!(seen.reallocations, 0);
        assert!(seen.peak <= q.peak_requested_bytes);
        assert!(seen.requested <= q.cumulative_requested_bytes);
        assert_eq!(out.allocation_quote(), q);
        assert_eq!(out.latest(), f.latest);
        for row in out.selected() {
            let token = row.path.encoded_from(f.input).unwrap();
            assert_eq!(token.first(), Some(&b'"'));
            assert_eq!(token.last(), Some(&b'"'));
            assert_eq!(
                row.instant.source.text_from(f.input),
                Some(row.instant.as_str())
            );
        }
        drop(out);
        let ((), drained) = observe(0, || {
            drop(select(f.input, Limits::default(), || Ok::<_, ()>(())).unwrap())
        });
        bounded(drained, q);
    }
}
#[test]
fn first_reservation_failure_and_every_actual_reservation_prefix_are_fallible_and_quoted() {
    let f = fixture();
    let q = quote(f.input, Limits::default()).unwrap();
    let ((), success) = observe(0, || {
        drop(select(f.input, Limits::default(), || Ok::<_, ()>(())).unwrap())
    });
    bounded(success, q);
    assert!(success.requests > 8);
    for fail in 1..=success.requests {
        let ((), seen) = observe(fail, || {
            let error = select(f.input, Limits::default(), || Ok::<_, ()>(())).unwrap_err();
            assert!(
                matches!(
                    error,
                    Error::Allocation
                        | Error::Properties(crate::PropertiesError::Allocation)
                        | Error::Timeline(crate::timeline::TimelineError::Allocation)
                        | Error::Commit {
                            cause: crate::commit::Error::Allocation { .. },
                            ..
                        }
                        | Error::Commit {
                            cause: crate::commit::Error::Json(
                                prisena_json::JsonError::Allocation { .. }
                            ),
                            ..
                        }
                ),
                "{error:?}"
            );
        });
        assert_eq!(seen.requests, fail);
        bounded(seen, q);
    }
}
#[test]
fn every_reached_callback_prefix_keeps_original_error_and_drops_all_constructor_families() {
    let f = fixture();
    let q = quote(f.input, Limits::default()).unwrap();
    let mut calls = 0;
    drop(
        select(f.input, Limits::default(), || {
            calls += 1;
            Ok::<_, usize>(())
        })
        .unwrap(),
    );
    for stop in 1..=calls {
        let mut at = 0;
        let ((), s) = observe(0, || {
            let error = select(f.input, Limits::default(), || {
                at += 1;
                if at == stop { Err(stop) } else { Ok(()) }
            })
            .unwrap_err();
            assert_eq!(error, Error::Interrupted(stop));
        });
        bounded(s, q);
    }
    let original = [1, 2, 3];
    match select(f.input, Limits::default(), || Err(&original)) {
        Err(Error::Interrupted(e)) => assert!(std::ptr::eq(e, &original)),
        other => panic!("{other:?}"),
    }
}
#[test]
fn exact_and_one_less_heap_and_replay_work_limits_refuse_before_unquoted_growth() {
    let f = fixture();
    let q = quote(f.input, Limits::default()).unwrap();
    let limits = Limits {
        requested_heap_bytes: q.peak_requested_bytes,
        ..Default::default()
    };
    let out = select(f.input, limits, || Ok::<_, ()>(())).unwrap();
    let work = out.work_steps();
    drop(out);
    let ((), s) = observe(0, || {
        drop(
            select(
                f.input,
                Limits {
                    work_steps: work,
                    ..limits
                },
                || Ok::<_, ()>(()),
            )
            .unwrap(),
        )
    });
    bounded(s, q);
    let (result, s) = observe(0, || {
        select(
            f.input,
            Limits {
                requested_heap_bytes: q.peak_requested_bytes - 1,
                ..limits
            },
            || Ok::<_, ()>(()),
        )
    });
    assert!(matches!(
        result,
        Err(Error::Quote(QuoteError::RequestedHeap))
    ));
    assert_eq!(s.requests, 0);
    let (result, s) = observe(0, || {
        select(
            f.input,
            Limits {
                work_steps: work - 1,
                ..limits
            },
            || Ok::<_, ()>(()),
        )
    });
    assert!(matches!(result, Err(Error::Limit("owned replay work"))));
    drop(result);
    bounded(s, q);
}
#[test]
fn malformed_metadata_failure_is_original_classified_and_fits_the_prior_families() {
    let f = fixture();
    let mut members = f.input.active.members.to_vec();
    let i = members
        .iter()
        .position(|m| m.name.ends_with(".commit"))
        .unwrap();
    let invalid = b"{invalid";
    let old = members[i];
    members[i] = Member {
        bytes: invalid.len() as u64,
        payload: Some(invalid),
        ..old
    };
    let mut physical = f.input.physical.members.to_vec();
    let p = physical
        .iter_mut()
        .find(|p| p.name.strip_prefix(".hoodie/") == Some(old.name))
        .unwrap();
    p.bytes = invalid.len() as u64;
    let input = Input {
        active: Namespace {
            members: &members,
            ..f.input.active
        },
        physical: PhysicalInventory {
            members: &physical,
            ..f.input.physical
        },
        ..f.input
    };
    let q = quote(input, Limits::default()).unwrap();
    let ((), s) = observe(0, || {
        assert!(matches!(
            select(input, Limits::default(), || Ok::<_, ()>(())),
            Err(Error::Commit {
                cause: crate::commit::Error::Json(prisena_json::JsonError::Syntax { .. }),
                ..
            })
        ));
    });
    bounded(s, q);
}
#[test]
fn arena_outlives_all_temporary_source_storage_without_self_borrow_or_source_ownership() {
    let arena = {
        let f = fixture();
        let props = f.input.properties.to_vec();
        let payloads = f
            .input
            .active
            .members
            .iter()
            .map(|m| m.payload.map(|p| p.to_vec()))
            .collect::<Vec<_>>();
        let names = f
            .input
            .active
            .members
            .iter()
            .map(|m| m.name.to_string())
            .collect::<Vec<_>>();
        let active = f
            .input
            .active
            .members
            .iter()
            .enumerate()
            .map(|(i, m)| Member {
                name: &names[i],
                payload: payloads[i].as_deref(),
                ..*m
            })
            .collect::<Vec<_>>();
        let input = Input {
            properties: &props,
            active: Namespace {
                members: &active,
                ..f.input.active
            },
            ..f.input
        };
        select(input, Limits::default(), || Ok::<_, ()>(())).unwrap()
    };
    assert_eq!(arena.latest(), Some("20240418173551906"));
    assert_eq!(arena.selected().len(), 1);
    // Locators retain no read capability and cannot resolve without another input.
    assert_eq!(arena.latest_source().unwrap().start, 0);
}

#[test]
fn remaining_aggregate_allowances_reach_the_actual_leaf_before_typed_output_reservation() {
    for (name, limits, axis) in [
        (
            "v6_nonpartitioned",
            Limits {
                writes: 1,
                ..Default::default()
            },
            "writes",
        ),
        (
            "v6_simplekeygen_nonhivestyle_overwritetable",
            Limits {
                replacements: 0,
                ..Default::default()
            },
            "replacements",
        ),
    ] {
        let f = fixtures::ALL.iter().find(|f| f.name == name).unwrap();
        let q = quote(f.input, limits).unwrap();
        let ((), seen) = observe(0, || match select(f.input, limits, || Ok::<_, ()>(())) {
            Err(Error::Commit {
                cause: crate::commit::Error::Limit { axis: got, offset },
                ..
            }) => {
                assert_eq!(got, axis);
                assert!(offset > 0);
            }
            other => panic!("{other:?}"),
        });
        bounded(seen, q);
    }
}
