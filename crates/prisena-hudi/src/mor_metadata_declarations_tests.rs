use super::super as whole;
use super::*;
use crate::{
    log_framing::{self, Frame, ranges},
    requested_layout::{measure as allocations, measure_with_failure},
    timeline::{self, TimelineLimits, TimelineNameDeclaration},
};
use std::cell::Cell;
// Exercise the same conformance suite against the separate frozen oracle.
#[allow(clippy::duplicate_mod)]
#[path = "mor_metadata_whole_oracle.rs"]
mod old;
const SCHEMA: &[u8] = br#"{"type":"record","name":"r","fields":[]}"#;
const NAMES: [&str; 2] = ["100.deltacommit", "200.deltacommit"];
fn wire(kind: u32, headers: &[(u32, &[u8])], body: &[u8]) -> Vec<u8> {
    let mut b = 1u32.to_be_bytes().to_vec();
    b.extend(kind.to_be_bytes());
    b.extend((headers.len() as u32).to_be_bytes());
    for (k, v) in headers {
        b.extend(k.to_be_bytes());
        b.extend((v.len() as u32).to_be_bytes());
        b.extend(*v);
    }
    b.extend((body.len() as u64).to_be_bytes());
    b.extend(body);
    b.extend(0u32.to_be_bytes());
    let length = b.len() as u64 + 8;
    let mut out = b"#HUDI#".to_vec();
    out.extend(length.to_be_bytes());
    out.extend(b);
    out.extend((length + 6).to_be_bytes());
    out
}
fn data(time: &str) -> Vec<u8> {
    wire(
        5,
        &[(0, time.as_bytes()), (2, SCHEMA)],
        b"PAR1x\x01\0\0\0PAR1",
    )
}
fn frames(raw: &[u8]) -> Vec<Frame<'_>> {
    let mut f = Vec::new();
    log_framing::visit(
        raw,
        &log_framing::Limits::default(),
        || Ok::<_, ()>(()),
        |v| {
            f.push(v);
            Ok(())
        },
    )
    .unwrap();
    f
}
fn instants<'a>(names: &[&'a str]) -> Vec<timeline::InstantDeclaration<'a>> {
    timeline::inspect_timeline_names(
        TimelineProfile::Table6Layout1,
        names,
        &TimelineLimits::default(),
        || Ok::<_, ()>(()),
    )
    .unwrap()
    .entries()
    .iter()
    .map(|e| match e.declaration() {
        TimelineNameDeclaration::Instant(i) => i,
        _ => panic!("fixture instant"),
    })
    .collect()
}
fn capture(raw: &[u8], usage: &ranges::Usage) -> ranges::OwnedMetadata {
    // Trusted complete bytes and whole-framer oracle are TEST setup only. The
    // callback refuses every known body interval, even for malformed bodies.
    let forbidden = frames(raw)
        .into_iter()
        .map(|f| f.content().range())
        .collect::<Vec<_>>();
    ranges::capture(
        raw.len(),
        &ranges::Limits::default(),
        usage,
        |at, out| {
            let end = at + out.len();
            assert!(forbidden.iter().all(|r| end <= r.start || at >= r.end));
            out.copy_from_slice(&raw[at..end]);
            Ok::<_, ()>(())
        },
        || Ok(()),
    )
    .unwrap()
}
fn one<R>(raw: &[u8], names: &[&str], action: impl FnOnce(&Input<'_>) -> R) -> R {
    let usage = ranges::Usage::default();
    let m = capture(raw, &usage);
    let ts = instants(names);
    let logs = [Log {
        source_ordinal: 11,
        basename: ".f_100.log.1_0-0-1",
        metadata: &m,
    }];
    let slices = [Slice {
        partition: "",
        base: Some(Base {
            source_ordinal: 1,
            basename: "f_0-0-1_100.parquet",
        }),
        logs: &logs,
    }];
    action(&Input {
        profile: TimelineProfile::Table6Layout1,
        instants: &ts,
        slices: &slices,
    })
}
fn reason<E>(e: Error<E>) -> whole::Refusal {
    match e {
        Error::Unsupported { reason, .. } => reason,
        _ => panic!("profile error"),
    }
}
#[test]
fn original09_uses_real14_call2985byte_metadata_and_original_ranges_without_data() {
    const RAW: &[u8] = include_bytes!("../checks/log_framing/fixtures/09.hudi-log");
    let forbidden = 2973..11856;
    let calls = Cell::new(0usize);
    let requested = Cell::new(0usize);
    let usage = ranges::Usage::default();
    let captured = ranges::capture(
        RAW.len(),
        &ranges::Limits::default(),
        &usage,
        |at, out| {
            let end = at + out.len();
            assert!(end <= forbidden.start || at >= forbidden.end);
            calls.set(calls.get() + 1);
            requested.set(requested.get() + out.len());
            out.copy_from_slice(&RAW[at..end]);
            Ok::<_, ()>(())
        },
        || Ok(()),
    )
    .unwrap();
    assert_eq!((calls.get(), requested.get()), (14, 2985));
    let ts = instants(&[
        "20250121000547796.deltacommit",
        "20250121000557095.deltacommit",
    ]);
    let logs = [Log {
        source_ordinal: 11,
        basename: ".26e33b7b-aa9f-4f2e-b683-a90ef0d5861d-0_20250121000547796.log.1_0-33-47",
        metadata: &captured,
    }];
    let slices = [Slice {
        partition: "10",
        base: Some(Base {
            source_ordinal: 1,
            basename: "26e33b7b-aa9f-4f2e-b683-a90ef0d5861d-0_1-13-25_20250121000547796.parquet",
        }),
        logs: &logs,
    }];
    let input = Input {
        profile: TimelineProfile::Table6Layout1,
        instants: &ts,
        slices: &slices,
    };
    let mut seen = 0usize;
    let (result, observed) = allocations(|| {
        visit(
            &input,
            &Limits::default(),
            || Ok::<_, ()>(()),
            |c| {
                assert_eq!(c.declared_content_range, 2973..11856);
                assert_eq!(c.instant_header.value_range(), 34..51);
                assert_eq!(c.instant_header.bytes(), &RAW[34..51]);
                let Kind::Parquet { writer_header } = c.kind else {
                    panic!("type5")
                };
                assert_eq!(writer_header.value_range(), 59..2965);
                assert_eq!(writer_header.bytes(), &RAW[59..2965]);
                let original = captured
                    .frame(0)
                    .unwrap()
                    .headers()
                    .find(|h| h.key() == log_framing::HeaderKey::Schema)
                    .unwrap();
                assert_eq!(writer_header.bytes().as_ptr(), original.bytes().as_ptr());
                seen += 1;
                Ok(())
            },
        )
    });
    let stats = result.unwrap();
    assert_eq!(stats.declared_log_extent_bytes, 11868);
    assert_eq!(seen, 1);
    assert_eq!((observed.requests, observed.reallocations), (0, 0));
    let checks = Cell::new(0usize);
    visit(
        &input,
        &Limits::default(),
        || {
            checks.set(checks.get() + 1);
            Ok::<_, Box<usize>>(())
        },
        |_| Ok(()),
    )
    .unwrap();
    for stop in [1usize, checks.get() / 2, checks.get()] {
        let error = Box::new(stop);
        let pointer = error.as_ref() as *const usize;
        let mut slot = Some(error);
        let reached = Cell::new(0usize);
        let result = visit(
            &input,
            &Limits::default(),
            || {
                reached.set(reached.get() + 1);
                if reached.get() == stop {
                    Err(slot.take().unwrap())
                } else {
                    Ok(())
                }
            },
            |_| Ok(()),
        );
        let Err(Error::Interrupted(error)) = result else {
            panic!("original real-header checkpoint E")
        };
        assert_eq!(error.as_ref() as *const usize, pointer);
        assert_eq!(reached.get(), stop);
    }
    let mut changed = RAW.to_vec();
    changed[2973..11856].fill(0);
    let changed = capture(&changed, &ranges::Usage::default());
    assert_eq!(
        changed.frame(0).unwrap().content_range(),
        captured.frame(0).unwrap().content_range()
    );
    assert_eq!(
        changed.frame(0).unwrap().captured_prefix().1,
        captured.frame(0).unwrap().captured_prefix().1
    );
    assert_eq!(
        changed.frame(0).unwrap().captured_trailer().1,
        captured.frame(0).unwrap().captured_trailer().1
    );
}
#[test]
fn original_delete_header_is_table_declaration_and_never_claims_version3_or_list_schema() {
    const RAW: &[u8] = include_bytes!("../checks/log_framing/fixtures/03.hudi-log");
    let usage = ranges::Usage::default();
    let captured = capture(RAW, &usage);
    let ts = instants(&[
        "20250618054711154.deltacommit",
        "20250618054714114.deltacommit",
    ]);
    let logs = [Log {
        source_ordinal: 11,
        basename: ".6d3d1d6e-2298-4080-a0c1-494877d6f40a-0_20250618054711154.log.1_0-26-85",
        metadata: &captured,
    }];
    let slices = [Slice {
        partition: "city=san_francisco",
        base: Some(Base {
            source_ordinal: 1,
            basename: "6d3d1d6e-2298-4080-a0c1-494877d6f40a-0_0-13-60_20250618054711154.parquet",
        }),
        logs: &logs,
    }];
    let input = Input {
        profile: TimelineProfile::Table6Layout1,
        instants: &ts,
        slices: &slices,
    };
    visit(
        &input,
        &Limits::default(),
        || Ok::<_, ()>(()),
        |c| {
            assert_eq!(c.declared_content_range, 896..1086);
            let Kind::DedicatedDelete {
                table_header: Some(h),
            } = c.kind
            else {
                panic!("raw table header")
            };
            assert_eq!(h.bytes().len(), 829);
            assert_eq!(h.value_range(), 34..863);
            assert_eq!(c.instant_header.value_range(), 871..888);
            assert_eq!(c.instant_header.bytes(), &RAW[871..888]);
            assert_eq!(h.bytes(), &RAW[h.value_range()]);
            assert!(
                !std::str::from_utf8(h.bytes())
                    .unwrap()
                    .contains("HoodieDeleteRecordList")
            );
            Ok(())
        },
    )
    .unwrap();
    let mut kryo = RAW.to_vec();
    kryo[896..900].copy_from_slice(&2i32.to_be_bytes());
    let altered = capture(&kryo, &ranges::Usage::default());
    assert_eq!(
        altered.frame(0).unwrap().captured_prefix().1,
        captured.frame(0).unwrap().captured_prefix().1
    );
    assert_eq!(
        altered.frame(0).unwrap().content_range(),
        896..1086,
        "P cannot distinguish this unread version2 body"
    );
}
#[test]
fn meta_defers_invalid_parquet_and_delete_kryo_body_while_whole_refusal_stays() {
    let bad = wire(5, &[(0, b"200"), (2, SCHEMA)], b"NOT PARQUET");
    one(&bad, &NAMES, |i| {
        let mut n = 0;
        visit(
            i,
            &Limits::default(),
            || Ok::<_, ()>(()),
            |_| {
                n += 1;
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(n, 1);
    });
    let fs = frames(&bad);
    let ts = instants(&NAMES);
    let logs = [whole::Log {
        source_ordinal: 11,
        basename: ".f_100.log.1_0-0-1",
        bytes: &bad,
        frames: &fs,
    }];
    let slices = [whole::Slice {
        partition: "",
        base: Some(Base {
            source_ordinal: 1,
            basename: "f_0-0-1_100.parquet",
        }),
        logs: &logs,
    }];
    let i = whole::Input {
        profile: TimelineProfile::Table6Layout1,
        instants: &ts,
        slices: &slices,
    };
    assert_eq!(
        reason(whole::measure(&i, &Limits::default(), || Ok::<_, ()>(())).unwrap_err()),
        whole::Refusal::ParquetEnvelope
    );
    let kryo = wire(1, &[(0, b"200")], &[0, 0, 0, 2, 0, 0, 0, 1, 0xff]);
    one(&kryo, &NAMES, |i| {
        visit(
            i,
            &Limits::default(),
            || Ok::<_, ()>(()),
            |c| {
                assert!(matches!(
                    c.kind,
                    Kind::DedicatedDelete { table_header: None }
                ));
                Ok(())
            },
        )
        .unwrap();
    });
}
#[test]
fn parquet_requires_schema_delete_can_omit_and_present_empty_still_refuses() {
    for (kind, headers, expected) in [
        (
            5,
            vec![(0, b"200".as_slice())],
            Some(whole::Refusal::MissingSchema),
        ),
        (1, vec![(0, b"200".as_slice())], None),
        (
            1,
            vec![(0, b"200".as_slice()), (2, b"".as_slice())],
            Some(whole::Refusal::MissingSchema),
        ),
        (1, vec![(2, SCHEMA)], Some(whole::Refusal::MissingInstant)),
    ] {
        let raw = wire(kind, &headers, b"unread");
        one(&raw, &NAMES, |i| {
            let result = measure(i, &Limits::default(), || Ok::<_, ()>(()));
            match expected {
                Some(e) => assert_eq!(reason(result.unwrap_err()), e),
                None => assert!(result.is_ok()),
            }
        });
    }
}
#[test]
fn future_pending_and_all_profile_checks_share_one_input_work_scope() {
    let mut raw = data("150");
    raw.extend(data("200"));
    raw.extend(data("300"));
    one(
        &raw,
        &[
            "100.deltacommit",
            "150.deltacommit.inflight",
            "200.deltacommit",
        ],
        |i| {
            let full = measure(i, &Limits::default(), || Ok::<_, ()>(())).unwrap();
            assert_eq!(
                (
                    full.pending_blocks,
                    full.future_blocks,
                    full.candidate_blocks
                ),
                (1, 1, 1)
            );
            let count = Cell::new(0usize);
            visit(
                i,
                &Limits {
                    work: full.visit_work,
                    ..Limits::default()
                },
                || Ok::<_, ()>(()),
                |_| {
                    count.set(count.get() + 1);
                    Ok(())
                },
            )
            .unwrap();
            assert_eq!(count.get(), 1);
            let called = Cell::new(0usize);
            assert!(
                visit(
                    i,
                    &Limits {
                        work: full.visit_work - 1,
                        ..Limits::default()
                    },
                    || Ok::<_, ()>(()),
                    |_| {
                        called.set(called.get() + 1);
                        Ok(())
                    }
                )
                .is_err()
            );
            assert_eq!(called.get(), 0);
        },
    );
    let mut late = data("200");
    late.extend(wire(1, &[(0, b"300"), (1, b"100")], b"unread"));
    one(&late, &NAMES, |i| {
        assert_eq!(
            reason(measure(i, &Limits::default(), || Ok::<_, ()>(())).unwrap_err()),
            whole::Refusal::HeaderProfile
        )
    });
}
#[test]
fn late_unresolved_completion_or_schema_change_never_leaks_a_first_candidate() {
    for last in [
        data("150"),
        wire(5, &[(0, b"200"), (2, b"different")], b"unread"),
    ] {
        let usage = ranges::Usage::default();
        let a = capture(&data("200"), &usage);
        let b = capture(&last, &usage);
        let ts = instants(&NAMES);
        let la = [Log {
            source_ordinal: 11,
            basename: ".f_100.log.1_0-0-1",
            metadata: &a,
        }];
        let lb = [Log {
            source_ordinal: 12,
            basename: ".g_100.log.1_0-0-1",
            metadata: &b,
        }];
        let slices = [
            Slice {
                partition: "p",
                base: Some(Base {
                    source_ordinal: 1,
                    basename: "f_0-0-1_100.parquet",
                }),
                logs: &la,
            },
            Slice {
                partition: "p",
                base: Some(Base {
                    source_ordinal: 2,
                    basename: "g_0-0-1_100.parquet",
                }),
                logs: &lb,
            },
        ];
        let i = Input {
            profile: TimelineProfile::Table6Layout1,
            instants: &ts,
            slices: &slices,
        };
        let calls = Cell::new(0usize);
        assert!(
            visit(
                &i,
                &Limits::default(),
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
fn mixed_kinds_across_slices_keep_original_header_roles_and_ordinals() {
    let usage = ranges::Usage::default();
    let a = capture(&data("200"), &usage);
    let b = capture(&wire(1, &[(0, b"200"), (2, SCHEMA)], b"unread"), &usage);
    let ts = instants(&NAMES);
    let la = [Log {
        source_ordinal: 11,
        basename: ".f_100.log.1_0-0-1",
        metadata: &a,
    }];
    let lb = [Log {
        source_ordinal: 12,
        basename: ".g_100.log.1_0-0-1",
        metadata: &b,
    }];
    let slices = [
        Slice {
            partition: "p",
            base: Some(Base {
                source_ordinal: 1,
                basename: "f_0-0-1_100.parquet",
            }),
            logs: &la,
        },
        Slice {
            partition: "p",
            base: Some(Base {
                source_ordinal: 2,
                basename: "g_0-0-1_100.parquet",
            }),
            logs: &lb,
        },
    ];
    let i = Input {
        profile: TimelineProfile::Table6Layout1,
        instants: &ts,
        slices: &slices,
    };
    let mut kinds = Vec::new();
    visit(
        &i,
        &Limits::default(),
        || Ok::<_, ()>(()),
        |c| {
            kinds.push((
                c.source_ordinal,
                matches!(c.kind, Kind::DedicatedDelete { .. }),
            ));
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(kinds, [(11, false), (12, true)]);
}
#[test]
fn same_slice_data_delete_and_multiple_candidates_remain_explicitly_refused() {
    for last in [data("200"), wire(1, &[(0, b"200")], b"unread")] {
        let mut raw = data("200");
        raw.extend(last);
        one(&raw, &NAMES, |i| {
            let calls = Cell::new(0usize);
            let e = visit(
                i,
                &Limits::default(),
                || Ok::<_, ()>(()),
                |_| {
                    calls.set(calls.get() + 1);
                    Ok(())
                },
            )
            .unwrap_err();
            assert_eq!(reason(e), whole::Refusal::MultipleCandidateBlocks);
            assert_eq!(calls.get(), 0);
        });
    }
}
#[test]
fn all_limits_narrow_before_corresponding_scans_and_any_output() {
    one(&data("200"), &NAMES, |i| {
        let full = measure(i, &Limits::default(), || Ok::<_, ()>(())).unwrap();
        let exact = Limits {
            timeline: i.instants.len(),
            slices: 1,
            logs: 1,
            frames: 1,
            log_bytes: full.declared_log_extent_bytes,
            text_bytes: full.text_bytes,
            schema_bytes: SCHEMA.len(),
            total_schema_bytes: SCHEMA.len(),
            work: full.visit_work,
        };
        visit(i, &exact, || Ok::<_, ()>(()), |_| Ok(())).unwrap();
        for l in [
            Limits {
                timeline: exact.timeline - 1,
                ..exact
            },
            Limits { slices: 0, ..exact },
            Limits { logs: 0, ..exact },
            Limits { frames: 0, ..exact },
            Limits {
                log_bytes: exact.log_bytes - 1,
                ..exact
            },
            Limits {
                text_bytes: exact.text_bytes - 1,
                ..exact
            },
            Limits {
                schema_bytes: SCHEMA.len() - 1,
                ..exact
            },
            Limits {
                total_schema_bytes: SCHEMA.len() - 1,
                ..exact
            },
            Limits {
                work: exact.work - 1,
                ..exact
            },
        ] {
            let calls = Cell::new(0usize);
            assert!(
                visit(
                    i,
                    &l,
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
        assert!(matches!(
            visit(
                i,
                &Limits {
                    frames: whole::MAX_FRAMES + 1,
                    ..Limits::default()
                },
                || panic!("policy before check"),
                |_| Ok::<_, ()>(())
            ),
            Err(Error::Policy)
        ));
    });
}
#[test]
fn malformed_names_source_aliases_profile_actions_and_decreasing_log_order_refuse() {
    one(&data("200"), &NAMES, |i| {
        let mut logs = i.slices[0].logs.to_vec();
        logs[0].source_ordinal = 1;
        let slices = [Slice {
            logs: &logs,
            ..i.slices[0]
        }];
        let bad = Input {
            slices: &slices,
            ..*i
        };
        assert_eq!(
            reason(measure(&bad, &Limits::default(), || Ok::<_, ()>(())).unwrap_err()),
            whole::Refusal::DuplicateSource
        );
        logs[0].source_ordinal = 11;
        logs[0].basename = ".wrong_100.log.1_0-0-1";
        let slices = [Slice {
            logs: &logs,
            ..i.slices[0]
        }];
        let bad = Input {
            slices: &slices,
            ..*i
        };
        assert_eq!(
            reason(measure(&bad, &Limits::default(), || Ok::<_, ()>(())).unwrap_err()),
            whole::Refusal::LogSliceMismatch
        );
    });
    one(&data("200"), &["100.deltacommit", "200.commit"], |i| {
        assert_eq!(
            reason(measure(i, &Limits::default(), || Ok::<_, ()>(())).unwrap_err()),
            whole::Refusal::TimelineAction
        )
    });
    let usage = ranges::Usage::default();
    let metadata = capture(&data("200"), &usage);
    let ts = instants(&NAMES);
    let logs = [
        Log {
            source_ordinal: 11,
            basename: ".f_100.log.10_0-0-1",
            metadata: &metadata,
        },
        Log {
            source_ordinal: 12,
            basename: ".f_100.log.2_0-0-1",
            metadata: &metadata,
        },
    ];
    let slices = [Slice {
        partition: "",
        base: Some(Base {
            source_ordinal: 1,
            basename: "f_0-0-1_100.parquet",
        }),
        logs: &logs,
    }];
    assert_eq!(
        reason(
            measure(
                &Input {
                    profile: TimelineProfile::Table6Layout1,
                    instants: &ts,
                    slices: &slices
                },
                &Limits::default(),
                || Ok::<_, ()>(())
            )
            .unwrap_err()
        ),
        whole::Refusal::LogOrder
    );
}
#[test]
fn metadata_only_quote_and_both_kind_passes_request_zero_heap() {
    for raw in [data("200"), wire(1, &[(0, b"200")], b"unread")] {
        one(&raw, &NAMES, |i| {
            let (q, seen) = measure_with_failure(1, || storage_quote(&Limits::default()).unwrap());
            assert_eq!(q.requested_heap_bytes, 0);
            assert_eq!(seen.requests, 0);
            let (result, seen) = measure_with_failure(1, || {
                visit(i, &Limits::default(), || Ok::<_, ()>(()), |_| Ok(()))
            });
            result.unwrap();
            assert_eq!((seen.requests, seen.reallocations, seen.live), (0, 0, 0));
        });
    }
}
#[test]
fn every_metadata_checkpoint_preserves_original_box_and_stops() {
    one(&data("200"), &NAMES, |i| {
        let count = Cell::new(0usize);
        visit(
            i,
            &Limits::default(),
            || {
                count.set(count.get() + 1);
                Ok::<_, Box<usize>>(())
            },
            |_| Ok(()),
        )
        .unwrap();
        for stop in 1..=count.get() {
            let error = Box::new(stop);
            let pointer = error.as_ref() as *const usize;
            let mut slot = Some(error);
            let calls = Cell::new(0usize);
            let (result, seen) = allocations(|| {
                visit(
                    i,
                    &Limits::default(),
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
            let Err(Error::Interrupted(e)) = result else {
                panic!("original E")
            };
            assert_eq!(e.as_ref() as *const usize, pointer);
            assert_eq!(calls.get(), stop);
            assert_eq!((seen.requests, seen.reallocations, seen.live), (0, 0, 0));
        }
    });
}
#[test]
fn visitor_error_moves_original_box_without_later_rechecks() {
    one(&data("200"), &NAMES, |i| {
        let error = Box::new(1usize);
        let pointer = error.as_ref() as *const usize;
        let mut slot = Some(error);
        let calls = Cell::new(0usize);
        let at = Cell::new(0usize);
        let result = visit(
            i,
            &Limits::default(),
            || {
                calls.set(calls.get() + 1);
                Ok::<_, Box<usize>>(())
            },
            |_| {
                at.set(calls.get());
                Err(slot.take().unwrap())
            },
        );
        let Err(Error::Visitor(e)) = result else {
            panic!("original visitor E")
        };
        assert_eq!(e.as_ref() as *const usize, pointer);
        assert_eq!(calls.get(), at.get());
    });
}
#[test]
fn whole_fixed_original_differential_preserves_results_errors_work_and_checkpoints() {
    for (kind, body) in [
        (5, b"PAR1x\x01\0\0\0PAR1".as_slice()),
        (5, b"bad".as_slice()),
        (1, b"unread".as_slice()),
    ] {
        for schema in [Some(SCHEMA), None] {
            for time in ["150", "200", "300"] {
                let mut h = vec![(0, time.as_bytes())];
                if let Some(s) = schema {
                    h.push((2, s));
                }
                let raw = wire(kind, &h, body);
                let fs = frames(&raw);
                let ts = instants(&NAMES);
                let l = [whole::Log {
                    source_ordinal: 11,
                    basename: ".f_100.log.1_0-0-1",
                    bytes: &raw,
                    frames: &fs,
                }];
                let s = [whole::Slice {
                    partition: "",
                    base: Some(Base {
                        source_ordinal: 1,
                        basename: "f_0-0-1_100.parquet",
                    }),
                    logs: &l,
                }];
                let i = whole::Input {
                    profile: TimelineProfile::Table6Layout1,
                    instants: &ts,
                    slices: &s,
                };
                let ol = [old::Log {
                    source_ordinal: 11,
                    basename: ".f_100.log.1_0-0-1",
                    bytes: &raw,
                    frames: &fs,
                }];
                let os = [old::Slice {
                    partition: "",
                    base: Some(old::Base {
                        source_ordinal: 1,
                        basename: "f_0-0-1_100.parquet",
                    }),
                    logs: &ol,
                }];
                let oi = old::Input {
                    profile: TimelineProfile::Table6Layout1,
                    instants: &ts,
                    slices: &os,
                };
                let nc = Cell::new(0usize);
                let oc = Cell::new(0usize);
                let nv = std::cell::RefCell::new(Vec::new());
                let ov = std::cell::RefCell::new(Vec::new());
                let n = whole::visit(
                    &i,
                    &Limits::default(),
                    || {
                        nc.set(nc.get() + 1);
                        Ok::<_, ()>(())
                    },
                    |c| {
                        nv.borrow_mut().push((
                            nc.get(),
                            c.source_ordinal,
                            c.content.range(),
                            c.writer_schema.text(),
                        ));
                        Ok(())
                    },
                );
                let o = old::visit(
                    &oi,
                    &old::Limits::default(),
                    || {
                        oc.set(oc.get() + 1);
                        Ok::<_, ()>(())
                    },
                    |c| {
                        ov.borrow_mut().push((
                            oc.get(),
                            c.source_ordinal,
                            c.content.range(),
                            c.writer_schema.text(),
                        ));
                        Ok(())
                    },
                );
                assert_eq!(format!("{n:?}"), format!("{o:?}"));
                assert_eq!(nc.get(), oc.get());
                assert_eq!(nv.into_inner(), ov.into_inner());
                for stop in 1..=oc.get() {
                    let reached = Cell::new(0usize);
                    let original = Cell::new(0usize);
                    let n = whole::visit(
                        &i,
                        &Limits::default(),
                        || {
                            reached.set(reached.get() + 1);
                            if reached.get() == stop {
                                Err(stop)
                            } else {
                                Ok(())
                            }
                        },
                        |_| Ok(()),
                    );
                    let o = old::visit(
                        &oi,
                        &old::Limits::default(),
                        || {
                            original.set(original.get() + 1);
                            if original.get() == stop {
                                Err(stop)
                            } else {
                                Ok(())
                            }
                        },
                        |_| Ok(()),
                    );
                    assert_eq!(format!("{n:?}"), format!("{o:?}"));
                    assert_eq!(reached.get(), original.get());
                }
            }
        }
    }
}
