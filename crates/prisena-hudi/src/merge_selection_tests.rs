use super::*;

fn row<'a>(key: &'a str, partition: &'static str, group: u32, order: i64) -> RowIdentity<'a> {
    RowIdentity {
        key,
        partition,
        file_group: group,
        ordering: order,
        deleted: false,
    }
}
fn selected(base: &[RowIdentity<'_>], logs: &[RowIdentity<'_>]) -> Vec<Selected> {
    let mut output = Vec::new();
    visit(
        base,
        logs,
        Limits::default(),
        || Ok::<_, ()>(()),
        |at| {
            output.push(at);
            Ok(())
        },
    )
    .unwrap();
    output
}

#[test]
fn update_with_smaller_order_overwrites_base_and_inserts_keep_original_indices() {
    let base = [row("a", "p", 1, 99), row("b", "p", 1, 2)];
    let logs = [row("c", "p", 1, 7), row("a", "p", 1, -4)];
    let (plain, observed) = crate::requested_layout::measure_with_failure(1, || {
        visit(
            &base,
            &logs,
            Limits::default(),
            || Ok::<_, ()>(()),
            |_| Ok(()),
        )
    });
    assert_eq!(plain.unwrap().selected_rows, 3);
    assert_eq!(observed.requests, 0);
    assert_eq!(observed.reallocations, 0);
    assert_eq!(observed.live, 0);
    assert_eq!(
        selected(&base, &logs),
        [
            Selected {
                side: Side::Log,
                ordinal: 1
            },
            Selected {
                side: Side::Base,
                ordinal: 1
            },
            Selected {
                side: Side::Log,
                ordinal: 0
            },
        ]
    );
}
#[test]
fn post_merge_predicate_cannot_resurrect_old_matching_base_value() {
    let base = [row("a", "", 1, 1)];
    let logs = [row("a", "", 1, 9)];
    // The original base value 20 would match >10, but its replacement 3 does not.
    let values = [20, 3];
    let visible = selected(&base, &logs)
        .into_iter()
        .filter(|at| values[usize::from(at.side == Side::Log)] > 10)
        .count();
    assert_eq!(visible, 0);
}
#[test]
fn duplicate_log_change_refuses_even_with_greater_or_equal_order_and_no_callbacks() {
    for order in [-1, 3, 20] {
        let logs = [row("a", "p", 1, 3), row("a", "p", 1, order)];
        let mut callbacks = 0;
        let result = visit(
            &[],
            &logs,
            Limits::default(),
            || Ok::<_, ()>(()),
            |_| {
                callbacks += 1;
                Ok(())
            },
        );
        assert_eq!(
            result,
            Err(Error::DuplicateKey {
                side: Side::Log,
                first: 0,
                second: 1
            })
        );
        assert_eq!(callbacks, 0);
    }
}
#[test]
fn duplicate_base_key_across_groups_is_not_silently_deduplicated() {
    let base = [row("a", "p", 1, 1), row("a", "p", 2, 2)];
    assert!(matches!(
        visit(
            &base,
            &[],
            Limits::default(),
            || Ok::<_, ()>(()),
            |_| Ok(())
        ),
        Err(Error::DuplicateKey {
            side: Side::Base,
            ..
        })
    ));
}
#[test]
fn same_key_in_different_partitions_has_distinct_identity() {
    let base = [row("a", "p1", 1, 1)];
    let logs = [row("a", "p2", 2, 2)];
    assert_eq!(
        selected(&base, &logs),
        [
            Selected {
                side: Side::Base,
                ordinal: 0
            },
            Selected {
                side: Side::Log,
                ordinal: 0
            },
        ]
    );
}
#[test]
fn log_base_group_conflict_is_not_a_cross_group_update() {
    let base = [row("a", "p", 1, 1)];
    let logs = [row("a", "p", 2, 2)];
    assert_eq!(
        visit(
            &base,
            &logs,
            Limits::default(),
            || Ok::<_, ()>(()),
            |_| Ok(())
        ),
        Err(Error::FileGroupConflict { base: 0, log: 0 })
    );
}
#[test]
fn late_empty_key_and_deletion_are_rejected_before_any_preview_prefix() {
    let base = [row("a", "", 1, 1)];
    for mut logs in [
        [row("b", "", 1, 2), row("", "", 1, 2)],
        [row("b", "", 1, 2), row("c", "", 1, 2)],
    ] {
        if !logs[1].key.is_empty() {
            logs[1].deleted = true;
        }
        let mut callbacks = 0;
        assert!(
            visit(
                &base,
                &logs,
                Limits::default(),
                || Ok::<_, ()>(()),
                |_| {
                    callbacks += 1;
                    Ok(())
                }
            )
            .is_err()
        );
        assert_eq!(callbacks, 0);
    }
}
#[test]
fn counts_and_aggregate_text_are_input_wide_and_allow_exact_bounds() {
    let base = [row("a", "p", 1, 1)];
    let logs = [row("b", "q", 2, 2)];
    let exact = Limits {
        rows: 2,
        text_bytes: 4,
        ..Limits::default()
    };
    assert!(visit(&base, &logs, exact, || Ok::<_, ()>(()), |_| Ok(())).is_ok());
    for limits in [
        Limits { rows: 1, ..exact },
        Limits {
            text_bytes: 3,
            ..exact
        },
    ] {
        let mut callbacks = 0;
        assert!(
            visit(
                &base,
                &logs,
                limits,
                || Ok::<_, ()>(()),
                |_| {
                    callbacks += 1;
                    Ok(())
                }
            )
            .is_err()
        );
        assert_eq!(callbacks, 0);
    }
}
#[test]
fn exact_work_succeeds_and_one_less_refuses_before_first_callback() {
    let base = [row("a", "p", 1, 3), row("b", "p", 1, 2)];
    let logs = [row("a", "p", 1, 1), row("c", "p", 1, 4)];
    let full = visit(
        &base,
        &logs,
        Limits::default(),
        || Ok::<_, ()>(()),
        |_| Ok(()),
    )
    .unwrap();
    for (work, expected) in [(full.work, true), (full.work - 1, false)] {
        let mut callbacks = 0;
        let result = visit(
            &base,
            &logs,
            Limits {
                work,
                ..Limits::default()
            },
            || Ok::<_, ()>(()),
            |_| {
                callbacks += 1;
                Ok(())
            },
        );
        assert_eq!(result.is_ok(), expected);
        assert_eq!(callbacks, if expected { 3 } else { 0 });
    }
}
#[test]
fn policy_refuses_before_user_checkpoint_or_visitor() {
    let mut calls = 0;
    let result = visit(
        &[],
        &[],
        Limits {
            rows: MAX_ROWS + 1,
            ..Limits::default()
        },
        || {
            calls += 1;
            Ok::<_, ()>(())
        },
        |_| panic!("no callbacks"),
    );
    assert_eq!(result, Err(Error::Policy));
    assert_eq!(calls, 0);
}
#[test]
fn each_reached_checkpoint_moves_original_error_and_stops() {
    let base = [row("a", "p", 1, 3)];
    let logs = [row("a", "p", 1, 1), row("b", "p", 1, 4)];
    let mut total = 0usize;
    visit(
        &base,
        &logs,
        Limits::default(),
        || {
            total += 1;
            Ok::<_, Box<usize>>(())
        },
        |_| Ok(()),
    )
    .unwrap();
    for stop in 1..=total {
        let mut reached = 0;
        let error = Box::new(stop);
        let pointer = &*error as *const usize;
        let mut original = Some(error);
        let (result, observed) = crate::requested_layout::measure_with_failure(1, || {
            visit(
                &base,
                &logs,
                Limits::default(),
                || {
                    reached += 1;
                    if reached == stop {
                        Err(original.take().unwrap())
                    } else {
                        Ok(())
                    }
                },
                |_| Ok(()),
            )
        });
        assert_eq!(observed.requests, 0);
        assert_eq!(observed.reallocations, 0);
        assert_eq!(observed.live, 0);
        let Err(Error::Interrupted(returned)) = result else {
            panic!("original interruption");
        };
        assert_eq!(&*returned as *const usize, pointer);
        assert_eq!(reached, stop);
    }
}
#[test]
fn visitor_error_is_moved_and_no_later_row_is_emitted() {
    let base = [row("a", "", 1, 1), row("b", "", 1, 2)];
    let error = Box::new(1usize);
    let pointer = &*error as *const usize;
    let mut original = Some(error);
    let mut calls = 0;
    let result = visit(
        &base,
        &[],
        Limits::default(),
        || Ok::<_, Box<usize>>(()),
        |_| {
            calls += 1;
            Err(original.take().unwrap())
        },
    );
    let Err(Error::Visitor(returned)) = result else {
        panic!("original visitor error");
    };
    assert_eq!(&*returned as *const usize, pointer);
    assert_eq!(calls, 1);
}
