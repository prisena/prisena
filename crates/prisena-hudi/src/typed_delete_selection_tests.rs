use super::*;
use crate::{
    delete_v3::{self as delete, Ordering},
    log_framing,
};
use std::cell::Cell;
#[path = "../checks/typed_delete/old/merge_selection.rs"]
mod old;

fn row<'a>(key: &'a str, partition: &'a str, group: u32, ordering: i64) -> RowIdentity<'a> {
    RowIdentity {
        key,
        partition,
        file_group: group,
        ordering,
        deleted: false,
    }
}
fn tombstone<'a>(
    key: &'a str,
    partition: &'a str,
    group: u32,
    ordering: Ordering,
) -> LogChange<'a> {
    LogChange::DedicatedDelete(DeleteIdentity {
        key,
        partition,
        file_group: group,
        ordering,
    })
}
fn selected(
    base: &[RowIdentity<'_>],
    logs: &[LogChange<'_>],
) -> Result<Vec<Selected>, TypedError<()>> {
    let mut result = Vec::new();
    visit_changes(
        base,
        logs,
        Limits::default(),
        || Ok(()),
        |at| {
            result.push(at);
            Ok(())
        },
    )?;
    Ok(result)
}
#[test]
fn integer_default_and_long_zero_delete_higher_order_base_without_coercing_either() {
    let base = [row("a", "p", 1, i64::MAX)];
    for ordering in [
        Ordering::DefaultIntZero,
        Ordering::Long(0),
        Ordering::Long(i64::MIN),
        Ordering::Long(i64::MAX),
    ] {
        let logs = [tombstone("a", "p", 1, ordering)];
        assert_eq!(selected(&base, &logs).unwrap(), []);
        let LogChange::DedicatedDelete(actual) = logs[0] else {
            panic!("dedicated delete")
        };
        assert_eq!(
            actual.ordering, ordering,
            "same typed original declaration, no fabricated base comparison"
        );
    }
}
#[test]
fn null_delete_ordering_refuses_explicitly_before_any_live_row_callback() {
    let base = [row("a", "p", 1, 9), row("b", "p", 1, 1)];
    let logs = [
        LogChange::Data(row("new", "p", 1, 1)),
        tombstone("a", "p", 1, Ordering::Null),
    ];
    let calls = Cell::new(0usize);
    assert_eq!(
        visit_changes(
            &base,
            &logs,
            Limits::default(),
            || Ok::<_, ()>(()),
            |_| {
                calls.set(calls.get() + 1);
                Ok(())
            }
        ),
        Err(TypedError::NullDeleteOrdering { log: 1 })
    );
    assert_eq!(calls.get(), 0);
}
#[test]
fn only_live_original_data_indices_escape_and_delete_gaps_do_not_renumber_logs() {
    let base = [row("a", "p", 1, 100), row("b", "p", 1, 100)];
    let logs = [
        tombstone("unknown", "p", 1, Ordering::DefaultIntZero),
        tombstone("a", "p", 1, Ordering::Long(0)),
        LogChange::Data(row("b", "p", 1, -1)),
        LogChange::Data(row("new", "p", 1, -9)),
    ];
    let out = selected(&base, &logs).unwrap();
    assert_eq!(
        out,
        [
            Selected {
                side: Side::Log,
                ordinal: 2
            },
            Selected {
                side: Side::Log,
                ordinal: 3
            }
        ]
    );
    for at in out {
        assert!(matches!(logs[at.ordinal], LogChange::Data(_)));
    }
    assert!(
        selected(&[], &[tombstone("unknown", "p", 1, Ordering::Long(2))])
            .unwrap()
            .is_empty()
    );
}
#[test]
fn same_key_in_another_partition_is_not_deleted_or_inserted_by_unknown_tombstone() {
    let base = [row("a", "p1", 1, 2)];
    let logs = [tombstone("a", "p2", 2, Ordering::Long(3))];
    assert_eq!(
        selected(&base, &logs).unwrap(),
        [Selected {
            side: Side::Base,
            ordinal: 0
        }]
    );
}
#[test]
fn all_mixed_duplicate_log_permutations_refuse_before_any_selection() {
    let data = LogChange::Data(row("a", "p", 1, 10));
    let d0 = tombstone("a", "p", 1, Ordering::DefaultIntZero);
    let l0 = tombstone("a", "p", 1, Ordering::Long(0));
    for logs in [
        [data, d0],
        [d0, data],
        [d0, l0],
        [l0, d0],
        [data, data],
        [l0, l0],
    ] {
        let calls = Cell::new(0usize);
        assert_eq!(
            visit_changes(
                &[],
                &logs,
                Limits::default(),
                || Ok::<_, ()>(()),
                |_| {
                    calls.set(calls.get() + 1);
                    Ok(())
                }
            ),
            Err(TypedError::Selection(Error::DuplicateKey {
                side: Side::Log,
                first: 0,
                second: 1
            }))
        );
        assert_eq!(
            calls.get(),
            0,
            "do not implement or flatten competing-LOG preCombine"
        );
    }
}
#[test]
fn duplicate_base_and_dedicated_cross_group_conflict_use_original_errors() {
    let base = [row("a", "p", 1, 2), row("a", "p", 2, 3)];
    assert!(matches!(
        selected(&base, &[]),
        Err(TypedError::Selection(Error::DuplicateKey {
            side: Side::Base,
            ..
        }))
    ));
    assert_eq!(
        selected(&base[..1], &[tombstone("a", "p", 2, Ordering::Long(5))]),
        Err(TypedError::Selection(Error::FileGroupConflict {
            base: 0,
            log: 0
        }))
    );
}
#[test]
fn late_duplicate_empty_key_null_and_row_marker_cannot_publish_a_preview_prefix() {
    let base = [row("a", "p", 1, 5)];
    let data = LogChange::Data(row("new", "p", 1, 7));
    let mut marker = row("marker", "p", 1, 1);
    marker.deleted = true;
    for last in [
        data,
        tombstone("", "p", 1, Ordering::Long(2)),
        tombstone("a", "p", 1, Ordering::Null),
        LogChange::Data(marker),
    ] {
        let calls = Cell::new(0usize);
        assert!(
            visit_changes(
                &base,
                &[data, last],
                Limits::default(),
                || Ok::<_, ()>(()),
                |_| {
                    calls.set(calls.get() + 1);
                    Ok(())
                }
            )
            .is_err()
        );
        assert_eq!(calls.get(), 0);
    }
}
#[test]
fn exact_and_one_less_all_input_limits_count_delete_keys_and_partitions() {
    let base = [row("a", "p", 1, 5)];
    let logs = [tombstone("a", "p", 1, Ordering::Long(0))];
    let exact = Limits {
        rows: 2,
        key_bytes: 1,
        partition_bytes: 1,
        text_bytes: 4,
        ..Limits::default()
    };
    assert!(visit_changes(&base, &logs, exact, || Ok::<_, ()>(()), |_| Ok(())).is_ok());
    for short in [
        Limits { rows: 1, ..exact },
        Limits {
            key_bytes: 0,
            ..exact
        },
        Limits {
            partition_bytes: 0,
            ..exact
        },
        Limits {
            text_bytes: 3,
            ..exact
        },
        Limits { work: 0, ..exact },
    ] {
        let calls = Cell::new(0usize);
        assert!(
            visit_changes(
                &base,
                &logs,
                short,
                || Ok::<_, ()>(()),
                |_| {
                    calls.set(calls.get() + 1);
                    Ok(())
                }
            )
            .is_err()
        );
        assert_eq!(calls.get(), 0);
    }
    for wide in [
        Limits {
            rows: MAX_ROWS + 1,
            ..exact
        },
        Limits {
            key_bytes: MAX_KEY_BYTES + 1,
            ..exact
        },
        Limits {
            partition_bytes: MAX_PARTITION_BYTES + 1,
            ..exact
        },
        Limits {
            text_bytes: MAX_TEXT_BYTES + 1,
            ..exact
        },
        Limits {
            work: MAX_WORK + 1,
            ..exact
        },
    ] {
        assert_eq!(
            visit_changes(
                &base,
                &logs,
                wide,
                || panic!("policy before checkpoint"),
                |_| Ok::<_, ()>(())
            ),
            Err(TypedError::Selection(Error::Policy))
        );
    }
}
#[test]
fn exact_complete_replay_work_and_one_less_admission_precede_the_first_callback() {
    let base = [row("a", "p", 1, 9), row("b", "p", 1, 8)];
    let logs = [
        tombstone("a", "p", 1, Ordering::Long(0)),
        LogChange::Data(row("c", "p", 1, 1)),
    ];
    let stats = visit_changes(
        &base,
        &logs,
        Limits::default(),
        || Ok::<_, ()>(()),
        |_| Ok(()),
    )
    .unwrap();
    for (work, success) in [(stats.work, true), (stats.work - 1, false)] {
        let calls = Cell::new(0usize);
        let result = visit_changes(
            &base,
            &logs,
            Limits {
                work,
                ..Limits::default()
            },
            || Ok::<_, ()>(()),
            |_| {
                calls.set(calls.get() + 1);
                Ok(())
            },
        );
        assert_eq!(result.is_ok(), success);
        assert_eq!(calls.get(), if success { 2 } else { 0 });
    }
}
#[test]
fn zero_heap_survives_first_allocation_failure_for_success_null_and_old_errors() {
    let base = [row("a", "p", 1, 5)];
    let cases = [
        [tombstone("a", "p", 1, Ordering::Long(0))],
        [tombstone("a", "p", 1, Ordering::Null)],
        [LogChange::Data(RowIdentity {
            deleted: true,
            ..base[0]
        })],
    ];
    for logs in cases {
        let (_, profile) = crate::requested_layout::measure_with_failure(1, || {
            visit_changes(
                &base,
                &logs,
                Limits::default(),
                || Ok::<_, ()>(()),
                |_| Ok(()),
            )
        });
        assert_eq!(
            (
                profile.requests,
                profile.reallocations,
                profile.requested,
                profile.live
            ),
            (0, 0, 0, 0)
        );
    }
}
#[test]
fn every_checkpoint_moves_the_original_box_and_stops_before_any_further_check() {
    let base = [row("a", "p", 1, 5), row("b", "p", 1, 4)];
    let logs = [
        tombstone("a", "p", 1, Ordering::Long(0)),
        LogChange::Data(row("c", "p", 1, 1)),
    ];
    let count = Cell::new(0usize);
    visit_changes(
        &base,
        &logs,
        Limits::default(),
        || {
            count.set(count.get() + 1);
            Ok::<_, Box<usize>>(())
        },
        |_| Ok(()),
    )
    .unwrap();
    for stop in 1..=count.get() {
        let original = Box::new(stop);
        let pointer = original.as_ref() as *const usize;
        let mut slot = Some(original);
        let calls = Cell::new(0usize);
        let (result, profile) = crate::requested_layout::measure_with_failure(1, || {
            visit_changes(
                &base,
                &logs,
                Limits::default(),
                || {
                    calls.set(calls.get() + 1);
                    if calls.get() == stop {
                        Err(slot.take().unwrap())
                    } else {
                        Ok(())
                    }
                },
                |_| Ok(()),
            )
        });
        let Err(TypedError::Selection(Error::Interrupted(error))) = result else {
            panic!("original checkpoint E")
        };
        assert_eq!(error.as_ref() as *const usize, pointer);
        assert_eq!(calls.get(), stop);
        assert_eq!(
            (profile.requests, profile.reallocations, profile.live),
            (0, 0, 0)
        );
    }
}
#[test]
fn every_visitor_error_prefix_moves_original_box_and_never_emits_a_later_row() {
    let base = [row("a", "p", 1, 5), row("b", "p", 1, 4)];
    let logs = [LogChange::Data(row("c", "p", 1, 1))];
    for stop in 1..=3 {
        let error = Box::new(stop);
        let pointer = error.as_ref() as *const usize;
        let mut slot = Some(error);
        let calls = Cell::new(0usize);
        let result = visit_changes(
            &base,
            &logs,
            Limits::default(),
            || Ok(()),
            |_| {
                calls.set(calls.get() + 1);
                if calls.get() == stop {
                    Err(slot.take().unwrap())
                } else {
                    Ok(())
                }
            },
        );
        let Err(TypedError::Selection(Error::Visitor(error))) = result else {
            panic!("original visitor E")
        };
        assert_eq!(error.as_ref() as *const usize, pointer);
        assert_eq!(calls.get(), stop);
    }
}
#[test]
fn post_selection_filter_cannot_resurrect_a_deleted_matching_base_value() {
    let base = [row("a", "p", 1, 99), row("b", "p", 1, 1)];
    let logs = [tombstone("a", "p", 1, Ordering::Long(0))];
    let values = [20, 3];
    let count = selected(&base, &logs)
        .unwrap()
        .iter()
        .filter(|at| values[at.ordinal] > 10)
        .count();
    assert_eq!(
        count, 0,
        "filter original data only after keyed selection; deleted a cannot match"
    );
}
#[derive(Debug, Eq, PartialEq)]
enum Event {
    Check,
    Visit(bool, usize),
}
type Trace = (Result<(usize, usize, usize, usize), String>, Vec<Event>);

fn old_trace(
    base: &[RowIdentity<'_>],
    logs: &[RowIdentity<'_>],
    limits: Limits,
    stop: Option<usize>,
) -> Trace {
    let b = base
        .iter()
        .map(|r| old::RowIdentity {
            key: r.key,
            partition: r.partition,
            file_group: r.file_group,
            ordering: r.ordering,
            deleted: r.deleted,
        })
        .collect::<Vec<_>>();
    let l = logs
        .iter()
        .map(|r| old::RowIdentity {
            key: r.key,
            partition: r.partition,
            file_group: r.file_group,
            ordering: r.ordering,
            deleted: r.deleted,
        })
        .collect::<Vec<_>>();
    let trace = std::cell::RefCell::new(Vec::new());
    let count = Cell::new(0usize);
    let result = old::visit(
        &b,
        &l,
        old::Limits {
            rows: limits.rows,
            key_bytes: limits.key_bytes,
            partition_bytes: limits.partition_bytes,
            text_bytes: limits.text_bytes,
            work: limits.work,
        },
        || {
            trace.borrow_mut().push(Event::Check);
            count.set(count.get() + 1);
            if stop == Some(count.get()) {
                Err(7usize)
            } else {
                Ok(())
            }
        },
        |at| {
            trace
                .borrow_mut()
                .push(Event::Visit(at.side == old::Side::Log, at.ordinal));
            Ok(())
        },
    );
    (
        result
            .map(|s| (s.input_rows, s.selected_rows, s.text_bytes, s.work))
            .map_err(|e| format!("{e:?}")),
        trace.into_inner(),
    )
}
fn new_trace(
    base: &[RowIdentity<'_>],
    logs: &[RowIdentity<'_>],
    limits: Limits,
    stop: Option<usize>,
) -> Trace {
    let trace = std::cell::RefCell::new(Vec::new());
    let count = Cell::new(0usize);
    let result = visit(
        base,
        logs,
        limits,
        || {
            trace.borrow_mut().push(Event::Check);
            count.set(count.get() + 1);
            if stop == Some(count.get()) {
                Err(7usize)
            } else {
                Ok(())
            }
        },
        |at| {
            trace
                .borrow_mut()
                .push(Event::Visit(at.side == Side::Log, at.ordinal));
            Ok(())
        },
    );
    (
        result
            .map(|s| (s.input_rows, s.selected_rows, s.text_bytes, s.work))
            .map_err(|e| format!("{e:?}")),
        trace.into_inner(),
    )
}
#[test]
fn legacy_api_matches_pinned_original_results_work_errors_and_callback_traces() {
    let mut seed = 0x0d1e7e_u64;
    for _ in 0..512 {
        let mut b = Vec::new();
        let mut l = Vec::new();
        for target in [&mut b, &mut l] {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            let n = (seed >> 20) as usize % 4;
            for _ in 0..n {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                target.push(RowIdentity {
                    key: ["", "a", "b"][(seed >> 4) as usize % 3],
                    partition: ["", "p", "q"][(seed >> 9) as usize % 3],
                    file_group: ((seed >> 15) % 2) as u32,
                    ordering: if seed & 1 == 0 { -99 } else { 99 },
                    deleted: seed & 8 == 0,
                });
            }
        }
        for limits in [
            Limits::default(),
            Limits {
                rows: 1,
                ..Limits::default()
            },
            Limits {
                key_bytes: 0,
                ..Limits::default()
            },
            Limits {
                partition_bytes: 0,
                ..Limits::default()
            },
            Limits {
                text_bytes: 1,
                ..Limits::default()
            },
            Limits {
                work: 0,
                ..Limits::default()
            },
            Limits {
                work: 3,
                ..Limits::default()
            },
        ] {
            assert_eq!(
                new_trace(&b, &l, limits, None),
                old_trace(&b, &l, limits, None)
            );
        }
    }
    let b = [row("a", "p", 1, 9), row("b", "p", 1, -9)];
    let l = [row("a", "p", 1, -99), row("c", "p", 1, 0)];
    let (_, events) = old_trace(&b, &l, Limits::default(), None);
    let count = events.iter().filter(|e| matches!(e, Event::Check)).count();
    for stop in 1..=count {
        assert_eq!(
            new_trace(&b, &l, Limits::default(), Some(stop)),
            old_trace(&b, &l, Limits::default(), Some(stop))
        );
    }
}
#[test]
fn data_only_typed_route_shares_original_selection_with_only_explicit_typed_scan_cost() {
    let base = [row("a", "p", 1, 99)];
    let rows = [row("a", "p", 1, -1), row("b", "p", 1, 0)];
    let logs = rows.map(LogChange::Data);
    let old = visit(
        &base,
        &rows,
        Limits::default(),
        || Ok::<_, ()>(()),
        |_| Ok(()),
    )
    .unwrap();
    let new = visit_changes(
        &base,
        &logs,
        Limits::default(),
        || Ok::<_, ()>(()),
        |_| Ok(()),
    )
    .unwrap();
    assert_eq!(
        (new.input_rows, new.selected_rows, new.text_bytes),
        (old.input_rows, old.selected_rows, old.text_bytes)
    );
    assert_eq!(new.work, old.work + logs.len());
}
#[test]
fn original_182_byte_delete_declarations_and_independent_sql_leave_five_keys() {
    // Compare against the same input reference, not a second const promotion.
    let log: &[u8] = include_bytes!("../checks/log_framing/fixtures/03.hudi-log");
    const SQL: &str = include_str!("../checks/typed_delete/fixture.sql");
    assert!(
        SQL.contains("DELETE FROM v6_trips_8i3d WHERE rider in ('rider-A', 'rider-C', 'rider-D');")
    );
    let mut frame = None;
    log_framing::visit(
        log,
        &log_framing::Limits::default(),
        || Ok::<_, ()>(()),
        |f| {
            frame = Some(f);
            Ok(())
        },
    )
    .unwrap();
    let frame = frame.unwrap();
    assert_eq!(frame.content().range(), 896..1086);
    assert_eq!(&frame.content().bytes()[4..8], &182i32.to_be_bytes());
    let mut deletes = Vec::new();
    delete::visit(
        frame,
        delete::Limits::default(),
        || Ok::<_, ()>(()),
        |d| {
            assert_eq!(
                d.ordering(),
                Ordering::DefaultIntZero,
                "independent ApacheAvro oracle: IntWrapper java.lang.Integer0"
            );
            let key = d.key().value().unwrap();
            let partition = d.partition().value().unwrap();
            assert_eq!(key.value().as_ptr(), log[key.span().range()].as_ptr());
            deletes.push(tombstone(key.value(), partition.value(), 0, d.ordering()));
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(deletes.len(), 3);
    // Independently written original Spark SQL literals, not decoded base rows.
    // This is pure selector-input fixture data and gives no physical-row grant.
    let base = [
        row(
            "334e26e9-8355-45cc-97c6-c31daf0df330",
            "city=san_francisco",
            0,
            1695159649087,
        ),
        row(
            "e96c4396-3fad-413a-a942-4cb36106d721",
            "city=san_francisco",
            0,
            1695091554788,
        ),
        row(
            "9909a8b1-2d15-4d3d-8ec9-efc48c536a00",
            "city=san_francisco",
            0,
            1695046462179,
        ),
        row(
            "1dced545-862b-4ceb-8b43-d2a568f6616b",
            "city=san_francisco",
            0,
            1695332066204,
        ),
        row(
            "e3cf430c-889d-4015-bc98-59bdce1e530c",
            "city=sao_paulo",
            1,
            1695516137016,
        ),
        row(
            "7a84095f-737f-40bc-b62f-6b69664712d2",
            "city=sao_paulo",
            1,
            1695376420876,
        ),
        row(
            "3eeb61f7-c2b0-4636-99bd-5d7a5a1d2c04",
            "city=chennai",
            2,
            1695173887231,
        ),
        row(
            "c8abbe79-8d89-47ea-b4ce-4d224bae5bfa",
            "city=chennai",
            2,
            1695115999911,
        ),
    ];
    let out = selected(&base, &deletes).unwrap();
    assert_eq!(
        out,
        [
            Selected {
                side: Side::Base,
                ordinal: 3
            },
            Selected {
                side: Side::Base,
                ordinal: 4
            },
            Selected {
                side: Side::Base,
                ordinal: 5
            },
            Selected {
                side: Side::Base,
                ordinal: 6
            },
            Selected {
                side: Side::Base,
                ordinal: 7
            }
        ]
    );
    assert_eq!(
        selected(&base, &[]).unwrap().len(),
        8,
        "skipped-Delete negative differs from independent SQL five survivors"
    );
}
