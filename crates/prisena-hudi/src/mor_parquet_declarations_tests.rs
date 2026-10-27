use super::*;
use crate::{
    log_framing,
    requested_layout::{measure as allocations, measure_with_failure},
    timeline::{self, TimelineLimits, TimelineNameDeclaration},
};
use std::cell::Cell;

const SCHEMA: &str = r#"{"type":"record","name":"r","fields":[]}"#;
const NAMES: [&str; 6] = [
    "200.deltacommit.inflight",
    "100.deltacommit.requested",
    "200.deltacommit",
    "100.deltacommit",
    "200.deltacommit.requested",
    "100.deltacommit.inflight",
];
fn parquet() -> Vec<u8> {
    // Envelope-only control: byte x is NOT validated Parquet Thrift. Passing
    // this declaration explicitly does not admit a physical reader or rows.
    b"PAR1x\x01\0\0\0PAR1".to_vec()
}
fn wire(kind: u32, headers: &[(u32, &[u8])], content: &[u8]) -> Vec<u8> {
    let mut body = Vec::new();
    body.extend(1u32.to_be_bytes());
    body.extend(kind.to_be_bytes());
    body.extend((headers.len() as u32).to_be_bytes());
    for (k, v) in headers {
        body.extend(k.to_be_bytes());
        body.extend((v.len() as u32).to_be_bytes());
        body.extend(*v);
    }
    body.extend((content.len() as u64).to_be_bytes());
    body.extend(content);
    body.extend(0u32.to_be_bytes());
    let length = body.len() as u64 + 8;
    let mut out = b"#HUDI#".to_vec();
    out.extend(length.to_be_bytes());
    out.extend(body);
    out.extend((length + 6).to_be_bytes());
    out
}
fn block(time: &str) -> Vec<u8> {
    wire(
        5,
        &[(0, time.as_bytes()), (2, SCHEMA.as_bytes())],
        &parquet(),
    )
}
fn frames(raw: &[u8]) -> Vec<Frame<'_>> {
    let mut out = Vec::new();
    log_framing::visit(
        raw,
        &log_framing::Limits::default(),
        || Ok::<_, ()>(()),
        |f| {
            out.push(f);
            Ok(())
        },
    )
    .unwrap();
    out
}
fn instants<'a>(names: &[&'a str]) -> Vec<InstantDeclaration<'a>> {
    let parsed = timeline::inspect_timeline_names(
        TimelineProfile::Table6Layout1,
        names,
        &TimelineLimits::default(),
        || Ok::<_, ()>(()),
    )
    .unwrap();
    parsed
        .entries()
        .iter()
        .map(|entry| match entry.declaration() {
            TimelineNameDeclaration::Instant(d) => d,
            _ => panic!("test name must be an actual instant"),
        })
        .collect()
}
// Caller fixture assembly, framer allocation and timeline allocation are all
// OUTSIDE this production module's requested-Layout observation.
fn one<R>(raw: &[u8], names: &[&str], action: impl FnOnce(&Input<'_>) -> R) -> R {
    let fs = frames(raw);
    let ts = instants(names);
    let logs = [Log {
        source_ordinal: 11,
        basename: ".f_100.log.1_0-0-1",
        bytes: raw,
        frames: &fs,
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
fn reason<E>(error: Error<E>) -> Refusal {
    match error {
        Error::Unsupported { reason, .. } => reason,
        _ => panic!("expected profile refusal"),
    }
}
#[derive(Debug, Eq, PartialEq)]
struct Stop(usize);

#[test]
fn original_nonpartitioned_declarations_keep_actual_pending_files_and_borrow_original_payload() {
    let raw = include_bytes!("../checks/mor_parquet/fixtures/05.hudi-log");
    let fs = frames(raw);
    let names = [
        "20250117083125837.deltacommit.requested",
        "20250117083136333.deltacommit.requested",
        "20250117083136333.deltacommit.inflight",
        "20250117083136333.deltacommit",
        "20250117083125837.deltacommit",
        "20250117083125837.deltacommit.inflight",
    ];
    let ts = instants(&names);
    let logs = [Log {
        source_ordinal: 2,
        basename: ".d206069c-22c8-4532-b9ea-3cf4282342c4-0_20250117083125837.log.1_0-33-43",
        bytes: raw,
        frames: &fs,
    }];
    let slices = [
        Slice {
            partition: "",
            base: Some(Base {
                source_ordinal: 1,
                basename: "d206069c-22c8-4532-b9ea-3cf4282342c4-0_0-13-23_20250117083125837.parquet",
            }),
            logs: &logs,
        },
        Slice {
            partition: "",
            base: Some(Base {
                source_ordinal: 3,
                basename: "d5c0b12d-088d-48e8-9683-3f0c1eabcaf0-0_1-33-44_20250117083136333.parquet",
            }),
            logs: &[],
        },
    ];
    let input = Input {
        profile: TimelineProfile::Table6Layout1,
        instants: &ts,
        slices: &slices,
    };
    let mut seen = 0;
    let (r, o) = allocations(|| {
        visit(
            &input,
            &Limits::default(),
            || Ok::<_, ()>(()),
            |c| {
                seen += 1;
                assert_eq!(c.source_ordinal, 2);
                assert_eq!(c.slice, 0);
                assert_eq!(c.frame_ordinal, 0);
                assert_eq!(c.block_instant, "20250117083136333");
                assert_eq!(c.base_instant, "20250117083125837");
                assert_eq!(c.writer_schema.text().len(), 2774);
                assert_eq!(c.content.bytes().len(), 8868);
                assert_eq!(c.content.bytes().as_ptr(), raw[c.content.range()].as_ptr());
                Ok(())
            },
        )
    });
    let stats = r.unwrap();
    assert_eq!(seen, 1);
    assert_eq!(stats.completed_instants, 2);
    assert_eq!(stats.pending_instants, 0);
    assert_eq!(stats.slices, 2);
    assert_eq!(stats.candidate_blocks, 1);
    assert_eq!(o.requests, 0);
    assert_eq!(o.live, 0);
}
#[test]
fn completed_wins_over_its_own_requested_and_inflight_occurrences() {
    one(&block("200"), &NAMES, |input| {
        let s = measure(input, &Limits::default(), || Ok::<_, ()>(())).unwrap();
        assert_eq!(s.latest_completed, "200");
        assert_eq!(s.completed_instants, 2);
        assert_eq!(s.pending_instants, 0);
        assert_eq!(s.candidate_blocks, 1);
    });
}
#[test]
fn older_pending_unknown_old_and_future_are_distinct() {
    let names = [
        "100.deltacommit",
        "150.deltacommit.inflight",
        "200.deltacommit",
    ];
    one(&block("150"), &names, |input| {
        let mut count = 0;
        let s = visit(
            input,
            &Limits::default(),
            || Ok::<_, ()>(()),
            |_| {
                count += 1;
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(s.pending_instants, 1);
        assert_eq!(s.pending_blocks, 1);
        assert_eq!(s.candidate_blocks, 0);
        assert_eq!(count, 0);
    });
    one(
        &block("150"),
        &["100.deltacommit", "200.deltacommit"],
        |input| {
            let mut count = 0;
            let e = visit(
                input,
                &Limits::default(),
                || Ok::<_, ()>(()),
                |_| {
                    count += 1;
                    Ok(())
                },
            )
            .unwrap_err();
            assert_eq!(reason(e), Refusal::UnresolvedCompletion);
            assert_eq!(count, 0);
        },
    );
    one(&block("300"), &NAMES, |input| {
        let s = measure(input, &Limits::default(), || Ok::<_, ()>(())).unwrap();
        assert_eq!(s.future_blocks, 1);
        assert_eq!(s.candidate_blocks, 0);
    });
}
#[test]
fn no_positive_timeline_and_duplicate_state_refuse_instead_of_fallback() {
    for names in [
        vec![],
        vec!["100.deltacommit.inflight"],
        vec!["100.deltacommit.requested"],
    ] {
        one(&block("200"), &names, |input| {
            assert_eq!(
                reason(measure(input, &Limits::default(), || Ok::<_, ()>(())).unwrap_err()),
                Refusal::NoCompleted
            )
        });
    }
    one(
        &block("200"),
        &["100.deltacommit", "200.deltacommit", "200.deltacommit"],
        |input| {
            assert_eq!(
                reason(measure(input, &Limits::default(), || Ok::<_, ()>(())).unwrap_err()),
                Refusal::DuplicateState
            )
        },
    );
}
#[test]
fn commit_may_be_compaction_so_every_non_delta_action_refuses_even_when_future() {
    for name in [
        "300.commit",
        "300.replacecommit",
        "300.rollback",
        "300.restore",
        "300.compaction.requested",
        "300.logcompaction.requested",
        "300.clean",
        "300.savepoint",
        "300.indexing.requested",
        "300.schemacommit",
    ] {
        one(
            &block("200"),
            &["100.deltacommit", "200.deltacommit", name],
            |input| {
                assert_eq!(
                    reason(measure(input, &Limits::default(), || Ok::<_, ()>(())).unwrap_err()),
                    Refusal::TimelineAction
                );
            },
        );
    }
    one(&block("200"), &NAMES, |input| {
        let other = Input {
            profile: TimelineProfile::Table8Layout2,
            ..*input
        };
        assert_eq!(
            reason(measure(&other, &Limits::default(), || Ok::<_, ()>(())).unwrap_err()),
            Refusal::Profile
        );
    });
}
#[test]
fn numeric_log_version_two_precedes_ten_and_lexical_order_is_refused() {
    let a = block("150");
    let b = block("200");
    let fa = frames(&a);
    let fb = frames(&b);
    let ts = instants(&[
        "100.deltacommit",
        "150.deltacommit.inflight",
        "200.deltacommit",
    ]);
    let logs = [
        Log {
            source_ordinal: 11,
            basename: ".f_100.log.2_0-0-1",
            bytes: &a,
            frames: &fa,
        },
        Log {
            source_ordinal: 12,
            basename: ".f_100.log.10_0-0-1",
            bytes: &b,
            frames: &fb,
        },
    ];
    let mut slices = [Slice {
        partition: "p=1",
        base: Some(Base {
            source_ordinal: 1,
            basename: "f_0-0-1_100.parquet",
        }),
        logs: &logs,
    }];
    let input = Input {
        profile: TimelineProfile::Table6Layout1,
        instants: &ts,
        slices: &slices,
    };
    let s = measure(&input, &Limits::default(), || Ok::<_, ()>(())).unwrap();
    assert_eq!(s.pending_blocks, 1);
    assert_eq!(s.candidate_blocks, 1);
    let reverse = [logs[1], logs[0]];
    slices[0].logs = &reverse;
    let input = Input {
        profile: TimelineProfile::Table6Layout1,
        instants: &ts,
        slices: &slices,
    };
    let mut seen = 0;
    let e = visit(
        &input,
        &Limits::default(),
        || Ok::<_, ()>(()),
        |_| {
            seen += 1;
            Ok(())
        },
    )
    .unwrap_err();
    // The first candidate is validated but never published before the bad tail.
    assert_eq!(reason(e), Refusal::LogOrder);
    assert_eq!(seen, 0);
}
#[test]
fn multiple_candidate_blocks_do_not_implement_row_key_deduplication() {
    let mut raw = block("200");
    raw.extend(block("200"));
    one(&raw, &NAMES, |input| {
        let mut seen = 0;
        let (r, o) = allocations(|| {
            visit(
                input,
                &Limits::default(),
                || Ok::<_, ()>(()),
                |_| {
                    seen += 1;
                    Ok(())
                },
            )
        });
        assert_eq!(reason(r.unwrap_err()), Refusal::MultipleCandidateBlocks);
        assert_eq!(seen, 0);
        assert_eq!(o.requests, 0);
    });
}
#[test]
fn complete_frame_pointer_range_ordinal_and_tail_coverage_are_required() {
    let mut raw = block("150");
    raw.extend(block("200"));
    let fs = frames(&raw);
    let ts = instants(&[
        "100.deltacommit",
        "150.deltacommit.inflight",
        "200.deltacommit",
    ]);
    let clone = raw.clone();
    let swapped = [fs[1], fs[0]];
    for (bytes, passed) in [
        (&raw[..], &fs[..1]),
        (&raw[..], &swapped[..]),
        (&clone[..], &fs[..]),
    ] {
        let logs = [Log {
            source_ordinal: 11,
            basename: ".f_100.log.1_0-0-1",
            bytes,
            frames: passed,
        }];
        let slices = [Slice {
            partition: "",
            base: Some(Base {
                source_ordinal: 1,
                basename: "f_0-0-1_100.parquet",
            }),
            logs: &logs,
        }];
        let input = Input {
            profile: TimelineProfile::Table6Layout1,
            instants: &ts,
            slices: &slices,
        };
        let mut seen = 0;
        assert_eq!(
            reason(
                visit(
                    &input,
                    &Limits::default(),
                    || Ok::<_, ()>(()),
                    |_| {
                        seen += 1;
                        Ok(())
                    }
                )
                .unwrap_err()
            ),
            Refusal::FrameCoverage
        );
        assert_eq!(seen, 0);
    }
}
#[test]
fn unsupported_blocks_and_semantic_headers_never_hide_behind_future_gate() {
    for kind in [0, 1, 2, 3, 4, 6] {
        let raw = wire(kind, &[(0, b"300"), (2, SCHEMA.as_bytes())], &parquet());
        one(&raw, &NAMES, |input| {
            assert_eq!(
                reason(measure(input, &Limits::default(), || Ok::<_, ()>(())).unwrap_err()),
                Refusal::BlockType
            )
        });
    }
    for key in [1, 3, 4, 5, 6, 7, 8] {
        let raw = wire(
            5,
            &[(0, b"300"), (2, SCHEMA.as_bytes()), (key, b"false")],
            &parquet(),
        );
        one(&raw, &NAMES, |input| {
            assert_eq!(
                reason(measure(input, &Limits::default(), || Ok::<_, ()>(())).unwrap_err()),
                Refusal::HeaderProfile
            )
        });
    }
}
#[test]
fn required_headers_instant_syntax_and_base_order_are_checked() {
    for (headers, want) in [
        (vec![(2, SCHEMA.as_bytes())], Refusal::MissingInstant),
        (vec![(0, &b"200"[..])], Refusal::MissingSchema),
        (
            vec![(0, &b"200"[..]), (2, &b""[..])],
            Refusal::MissingSchema,
        ),
        (
            vec![(0, &b"2x0"[..]), (2, SCHEMA.as_bytes())],
            Refusal::InstantSyntax,
        ),
        (
            vec![(0, &b"100"[..]), (2, SCHEMA.as_bytes())],
            Refusal::BlockBeforeBase,
        ),
    ] {
        let raw = wire(5, &headers, &parquet());
        one(&raw, &NAMES, |input| {
            assert_eq!(
                reason(measure(input, &Limits::default(), || Ok::<_, ()>(())).unwrap_err()),
                want
            )
        });
    }
}
#[test]
fn parquet_envelope_is_not_a_content_version_or_physical_admission() {
    let mut version = 3u32.to_be_bytes().to_vec();
    version.extend(parquet());
    let bad = [
        Vec::new(),
        version,
        b"PAR1x\0\0\0\0PAR1".to_vec(),
        b"PAR1x\x02\0\0\0PAR1".to_vec(),
        b"PAR1x\x01\0\0\0NOPE".to_vec(),
    ];
    for content in bad {
        let raw = wire(5, &[(0, b"200"), (2, SCHEMA.as_bytes())], &content);
        one(&raw, &NAMES, |input| {
            assert_eq!(
                reason(measure(input, &Limits::default(), || Ok::<_, ()>(())).unwrap_err()),
                Refusal::ParquetEnvelope
            )
        });
    }
    // Invalid actual Parquet metadata still passes envelope declarations. This
    // regression prevents calling this layer checked physical/record admission.
    one(&block("200"), &NAMES, |input| {
        assert_eq!(
            measure(input, &Limits::default(), || Ok::<_, ()>(()))
                .unwrap()
                .candidate_blocks,
            1
        )
    });
}
#[test]
fn all_literal_names_associations_log_only_and_source_duplicates_refuse() {
    one(&block("200"), &NAMES, |input| {
        for name in [
            "f_extra_0-0-1_100.parquet",
            "f_0-0-1_100.parquet.more",
            "f_00-0-1_100.parquet",
        ] {
            let mut slices = input.slices.to_vec();
            slices[0].base.as_mut().unwrap().basename = name;
            let other = Input {
                slices: &slices,
                ..*input
            };
            assert_eq!(
                reason(measure(&other, &Limits::default(), || Ok::<_, ()>(())).unwrap_err()),
                Refusal::BaseName
            );
        }
        for (name, want) in [
            (".g_100.log.1_0-0-1", Refusal::LogSliceMismatch),
            (".f_099.log.1_0-0-1", Refusal::LogSliceMismatch),
            (".f_100.log.01_0-0-1", Refusal::LogName),
            (".f_100.log.4294967296_0-0-1", Refusal::LogName),
            (".f_100.log.0_0-0-1", Refusal::LogName),
            (".f_100.log.1_0-0-1_extra", Refusal::LogName),
        ] {
            let mut logs = input.slices[0].logs.to_vec();
            logs[0].basename = name;
            let slices = [Slice {
                logs: &logs,
                ..input.slices[0]
            }];
            let other = Input {
                slices: &slices,
                ..*input
            };
            assert_eq!(
                reason(measure(&other, &Limits::default(), || Ok::<_, ()>(())).unwrap_err()),
                want
            );
        }
        let slices = [Slice {
            base: None,
            ..input.slices[0]
        }];
        let other = Input {
            slices: &slices,
            ..*input
        };
        assert_eq!(
            reason(measure(&other, &Limits::default(), || Ok::<_, ()>(())).unwrap_err()),
            Refusal::MissingBase
        );
        let mut logs = input.slices[0].logs.to_vec();
        logs[0].source_ordinal = 1;
        let slices = [Slice {
            logs: &logs,
            ..input.slices[0]
        }];
        let other = Input {
            slices: &slices,
            ..*input
        };
        assert_eq!(
            reason(measure(&other, &Limits::default(), || Ok::<_, ()>(())).unwrap_err()),
            Refusal::DuplicateSource
        );
    });
}
// Two independent groups provide a meaningful full-validation late-error and
// second-visitor seam without admitting multiple changes for any single group.
fn two<R>(schema_b: &str, action: impl FnOnce(&Input<'_>) -> R) -> R {
    two_schemas(SCHEMA, schema_b, action)
}
fn two_schemas<R>(schema_a: &str, schema_b: &str, action: impl FnOnce(&Input<'_>) -> R) -> R {
    let a = wire(5, &[(0, b"200"), (2, schema_a.as_bytes())], &parquet());
    let b = wire(5, &[(0, b"200"), (2, schema_b.as_bytes())], &parquet());
    let fa = frames(&a);
    let fb = frames(&b);
    let ts = instants(&NAMES);
    let la = [Log {
        source_ordinal: 11,
        basename: ".f_100.log.1_0-0-1",
        bytes: &a,
        frames: &fa,
    }];
    let lb = [Log {
        source_ordinal: 12,
        basename: ".g_100.log.1_0-0-1",
        bytes: &b,
        frames: &fb,
    }];
    let slices = [
        Slice {
            partition: "",
            base: Some(Base {
                source_ordinal: 1,
                basename: "f_0-0-1_100.parquet",
            }),
            logs: &la,
        },
        Slice {
            partition: "",
            base: Some(Base {
                source_ordinal: 2,
                basename: "g_0-0-1_100.parquet",
            }),
            logs: &lb,
        },
    ];
    action(&Input {
        profile: TimelineProfile::Table6Layout1,
        instants: &ts,
        slices: &slices,
    })
}
#[test]
fn different_candidate_schema_is_rejected_before_first_output() {
    two(
        r#"{"type":"record","name":"changed","fields":[]}"#,
        |input| {
            let mut count = 0;
            assert_eq!(
                reason(
                    visit(
                        input,
                        &Limits::default(),
                        || Ok::<_, ()>(()),
                        |_| {
                            count += 1;
                            Ok(())
                        }
                    )
                    .unwrap_err()
                ),
                Refusal::SchemaChanged
            );
            assert_eq!(count, 0);
        },
    );
}
#[test]
fn exact_count_bytes_schema_and_work_then_one_less_are_real_admissions() {
    one(&block("200"), &NAMES, |input| {
        let s = measure(input, &Limits::default(), || Ok::<_, ()>(())).unwrap();
        let exact = Limits {
            timeline: input.instants.len(),
            slices: s.slices,
            logs: s.logs,
            frames: s.frames,
            log_bytes: s.log_bytes,
            text_bytes: s.text_bytes,
            schema_bytes: SCHEMA.len(),
            total_schema_bytes: s.schema_bytes,
            work: s.visit_work,
        };
        let (r, o) = allocations(|| visit(input, &exact, || Ok::<_, ()>(()), |_| Ok(())));
        let v = r.unwrap();
        assert_eq!(v.actual_work, s.visit_work);
        assert_eq!(o.requests, 0);
        assert_eq!(o.live, 0);
        let cases = [
            (
                Axis::Timeline,
                Limits {
                    timeline: exact.timeline - 1,
                    ..exact
                },
            ),
            (Axis::Slices, Limits { slices: 0, ..exact }),
            (Axis::Logs, Limits { logs: 0, ..exact }),
            (Axis::Frames, Limits { frames: 0, ..exact }),
            (
                Axis::LogBytes,
                Limits {
                    log_bytes: exact.log_bytes - 1,
                    ..exact
                },
            ),
            (
                Axis::TextBytes,
                Limits {
                    text_bytes: exact.text_bytes - 1,
                    ..exact
                },
            ),
            (
                Axis::SchemaBytes,
                Limits {
                    schema_bytes: exact.schema_bytes - 1,
                    ..exact
                },
            ),
            (
                Axis::TotalSchemaBytes,
                Limits {
                    total_schema_bytes: exact.total_schema_bytes - 1,
                    ..exact
                },
            ),
            (
                Axis::Work,
                Limits {
                    work: exact.work - 1,
                    ..exact
                },
            ),
        ];
        for (axis, limits) in cases {
            let mut seen = 0;
            let (r, o) = allocations(|| {
                visit(
                    input,
                    &limits,
                    || Ok::<_, ()>(()),
                    |_| {
                        seen += 1;
                        Ok(())
                    },
                )
            });
            assert_eq!(r.unwrap_err(), Error::Limit(axis));
            assert_eq!(seen, 0);
            assert_eq!(o.requests, 0);
            assert_eq!(o.reallocations, 0);
        }
    });
}
#[test]
fn every_reached_checkpoint_prefix_preserves_original_e_and_stops_without_growth() {
    let long = format!("{}{}", " ".repeat(2048), SCHEMA);
    two_schemas(&long, &long, |input| {
        let calls = Cell::new(0);
        visit(
            input,
            &Limits::default(),
            || {
                calls.set(calls.get() + 1);
                Ok::<_, Stop>(())
            },
            |_| Ok(()),
        )
        .unwrap();
        for prefix in 1..=calls.get() {
            let seen = Cell::new(0);
            let reached = Cell::new(0);
            let (result, o) = allocations(|| {
                visit(
                    input,
                    &Limits::default(),
                    || {
                        let n = reached.get() + 1;
                        reached.set(n);
                        assert!(n <= prefix);
                        if n == prefix {
                            Err(Stop(prefix))
                        } else {
                            Ok(())
                        }
                    },
                    |_| {
                        seen.set(seen.get() + 1);
                        Ok(())
                    },
                )
            });
            assert_eq!(result.unwrap_err(), Error::Interrupted(Stop(prefix)));
            assert_eq!(reached.get(), prefix);
            assert!(seen.get() <= 2);
            assert_eq!(o.requests, 0);
            assert_eq!(o.live, 0);
            assert_eq!(o.reallocations, 0);
        }
    });
}
#[test]
fn original_heap_error_identity_and_each_visitor_prefix_have_no_later_callbacks() {
    two(SCHEMA, |input| {
        for stop in 1..=2 {
            let error = Box::new(Stop(stop));
            let ptr = &*error as *const Stop;
            let mut error = Some(error);
            let mut seen = 0;
            let (r, o) = allocations(|| {
                visit(
                    input,
                    &Limits::default(),
                    || Ok(()),
                    |_| {
                        seen += 1;
                        assert!(seen <= stop);
                        if seen == stop {
                            Err(error.take().unwrap())
                        } else {
                            Ok(())
                        }
                    },
                )
            });
            let Error::Visitor(error) = r.unwrap_err() else {
                panic!("original visitor path");
            };
            assert_eq!(&*error as *const Stop, ptr);
            assert_eq!(seen, stop);
            assert_eq!(o.requests, 0);
            assert_eq!(o.live, 0);
        }
        let error = Box::new(Stop(99));
        let ptr = &*error as *const Stop;
        let mut error = Some(error);
        let (r, o) =
            allocations(|| measure(input, &Limits::default(), || Err(error.take().unwrap())));
        let Error::Interrupted(error) = r.unwrap_err() else {
            panic!("original checkpoint path");
        };
        assert_eq!(&*error as *const Stop, ptr);
        assert_eq!(o.requests, 0);
    });
}
#[test]
fn zero_heap_quote_and_first_reservation_failure_mode_need_no_reservation() {
    one(&block("200"), &NAMES, |input| {
        let (q, o) = allocations(|| storage_quote(&Limits::default()).unwrap());
        assert_eq!(q.requested_heap_bytes, 0);
        assert_eq!(o.requests, 0);
        let (r, o) = measure_with_failure(1, || {
            visit(input, &Limits::default(), || Ok::<_, ()>(()), |_| Ok(()))
        });
        r.unwrap();
        assert_eq!(o.requests, 0);
        assert_eq!(o.requested, 0);
        assert_eq!(o.live, 0);
        assert_eq!(o.peak, 0);
        let wide = Limits {
            logs: MAX_LOGS + 1,
            ..Limits::default()
        };
        assert_eq!(
            measure(input, &wide, || Ok::<_, ()>(())).unwrap_err(),
            Error::Policy
        );
        assert_eq!(storage_quote(&wide).unwrap_err(), Error::Policy);
    });
}

#[test]
fn aggregate_limits_cover_all_slices_and_are_not_reset_per_member() {
    two(SCHEMA, |input| {
        let s = measure(input, &Limits::default(), || Ok::<_, ()>(())).unwrap();
        for (axis, l) in [
            (
                Axis::Logs,
                Limits {
                    logs: 1,
                    ..Limits::default()
                },
            ),
            (
                Axis::Frames,
                Limits {
                    frames: 1,
                    ..Limits::default()
                },
            ),
            (
                Axis::LogBytes,
                Limits {
                    log_bytes: s.log_bytes - 1,
                    ..Limits::default()
                },
            ),
            (
                Axis::TotalSchemaBytes,
                Limits {
                    total_schema_bytes: SCHEMA.len() * 2 - 1,
                    ..Limits::default()
                },
            ),
        ] {
            let mut seen = 0;
            let (r, o) = allocations(|| {
                visit(
                    input,
                    &l,
                    || Ok::<_, ()>(()),
                    |_| {
                        seen += 1;
                        Ok(())
                    },
                )
            });
            assert_eq!(r.unwrap_err(), Error::Limit(axis));
            assert_eq!(seen, 0);
            assert_eq!(o.requests, 0);
        }
    });
}
#[test]
fn duplicate_file_group_and_partition_aliases_refuse_without_output() {
    one(&block("200"), &NAMES, |input| {
        for partition in ["/p=1", "p=1/../p=2", "p=1//p=2", "p=1\\p=2", "p=1\0"] {
            let slices = [Slice {
                partition,
                ..input.slices[0]
            }];
            let other = Input {
                slices: &slices,
                ..*input
            };
            assert_eq!(
                reason(measure(&other, &Limits::default(), || Ok::<_, ()>(())).unwrap_err()),
                Refusal::Partition
            );
        }
        let slices = [
            input.slices[0],
            Slice {
                base: Some(Base {
                    source_ordinal: 2,
                    basename: "f_1-0-1_100.parquet",
                }),
                logs: &[],
                ..input.slices[0]
            },
        ];
        let other = Input {
            slices: &slices,
            ..*input
        };
        let mut seen = 0;
        assert_eq!(
            reason(
                visit(
                    &other,
                    &Limits::default(),
                    || Ok::<_, ()>(()),
                    |_| {
                        seen += 1;
                        Ok(())
                    }
                )
                .unwrap_err()
            ),
            Refusal::DuplicateGroup
        );
        assert_eq!(seen, 0);
    });
}

#[test]
fn decreasing_physical_instant_order_is_an_explicit_initial_refusal() {
    let mut raw = block("200");
    raw.extend(block("150"));
    one(
        &raw,
        &[
            "100.deltacommit",
            "150.deltacommit.inflight",
            "200.deltacommit",
        ],
        |input| {
            let mut seen = 0;
            assert_eq!(
                reason(
                    visit(
                        input,
                        &Limits::default(),
                        || Ok::<_, ()>(()),
                        |_| {
                            seen += 1;
                            Ok(())
                        }
                    )
                    .unwrap_err()
                ),
                Refusal::BlockOrder
            );
            assert_eq!(seen, 0);
        },
    );
}
#[test]
fn pending_base_and_empty_log_are_never_inferred_into_a_complete_slice() {
    one(
        &block("200"),
        &["100.deltacommit.inflight", "200.deltacommit"],
        |input| {
            assert_eq!(
                reason(measure(input, &Limits::default(), || Ok::<_, ()>(())).unwrap_err()),
                Refusal::BaseUncompleted
            );
        },
    );
    one(&block("200"), &NAMES, |input| {
        let logs = [Log {
            frames: &[],
            ..input.slices[0].logs[0]
        }];
        let slices = [Slice {
            logs: &logs,
            ..input.slices[0]
        }];
        let other = Input {
            slices: &slices,
            ..*input
        };
        assert_eq!(
            reason(measure(&other, &Limits::default(), || Ok::<_, ()>(())).unwrap_err()),
            Refusal::EmptyLog
        );
    });
}

#[test]
fn finite_public_member_name_reuses_base_and_log_declarations() {
    assert_eq!(
        member_name("abc-1_1-2-3_20240101000000.parquet"),
        Some(MemberName::Base {
            file_id: "abc-1",
            instant: "20240101000000"
        })
    );
    assert_eq!(
        member_name(".abc-1_20240101000000.log.10_1-2-3"),
        Some(MemberName::Log {
            file_id: "abc-1",
            base_instant: "20240101000000",
            version: 10,
            write_token: "1-2-3"
        })
    );
}
#[test]
fn finite_public_member_name_refuses_nonmembers_and_unbounded_input() {
    for name in [
        "../abc_1-2-3_20240101000000.parquet",
        "/abc_1-2-3_1.parquet",
        "s3://abc_1-2-3_1.parquet",
        ".abc_1.log.0_1-2-3",
        ".abc_1.log.01_1-2-3",
        "abc_1-2-3_1.parquet/child",
        ".abc_1.log.4294967296_1-2-3",
        "",
    ] {
        assert_eq!(member_name(name), None, "{name}");
    }
    assert_eq!(member_name(&"a".repeat(513)), None);
}
