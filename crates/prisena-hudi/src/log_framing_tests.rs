use super::*;
use crate::requested_layout::{measure as allocations, measure_with_failure};
use std::cell::Cell;

// Independent Java-wire construction for tests only. This is not a parser,
// fixture source/grant or a normal library constructor.
fn wire(kind: u32, headers: &[(u32, &[u8])], content: &[u8]) -> Vec<u8> {
    let mut body = Vec::new();
    body.extend(1u32.to_be_bytes());
    body.extend(kind.to_be_bytes());
    body.extend((headers.len() as u32).to_be_bytes());
    for (key, value) in headers {
        body.extend(key.to_be_bytes());
        body.extend((value.len() as u32).to_be_bytes());
        body.extend(*value);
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
fn good() -> Vec<u8> {
    wire(
        3,
        &[(2, b"{not decoded}"), (0, b"20250101000000000")],
        &[0xff, 0, 0x80],
    )
}
fn inspect(input: &[u8]) -> Result<Measurement, Error<()>> {
    measure(input, &Limits::default(), || Ok(()))
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Stop {
    site: &'static str,
    sequence: usize,
}

#[test]
fn literal_empty_content_frame_uses_exact_big_endian_lengths_and_no_semantics() {
    // Java L=32, physical=46, reverse=L+6=38. Empty Avro content and no required
    // instant/schema are framing declarations, deliberately not Avro admission.
    let bytes = [
        0x23, 0x48, 0x55, 0x44, 0x49, 0x23, 0, 0, 0, 0, 0, 0, 0, 32, 0, 0, 0, 1, 0, 0, 0, 3, 0, 0,
        0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 38,
    ];
    let mut count = 0;
    let result = visit(
        &bytes,
        &Limits::default(),
        || Ok::<_, ()>(()),
        |frame| {
            assert_eq!(frame.ordinal(), 0);
            assert_eq!(frame.wire().range(), 0..46);
            assert_eq!(frame.header_wire().range(), 22..26);
            assert_eq!(frame.content().range(), 34..34);
            assert_eq!(frame.footer_wire().range(), 34..38);
            assert_eq!(frame.block_type(), BlockType::AvroData);
            assert_eq!(frame.headers().len(), 0);
            count += 1;
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(count, 1);
    assert_eq!(result.blocks, 1);
    assert_eq!(result.header_bytes, 4);
    assert_eq!(result.content_bytes, 0);
    assert_eq!(result.depth, 2);
}

#[test]
fn borrowed_header_order_spans_and_control_unicode_are_original_bytes() {
    let value = "\0\n\u{85}雪".as_bytes();
    let bytes = wire(
        5,
        &[(8, b"base"), (2, value), (0, b"instant")],
        b"not parquet",
    );
    let mut held = None;
    let (result, observed) = allocations(|| {
        visit(
            &bytes,
            &Limits::default(),
            || Ok::<_, ()>(()),
            |frame| {
                let mut headers = frame.headers();
                assert_eq!(
                    headers.next().unwrap().key(),
                    HeaderKey::BaseInstantForPositions
                );
                assert_eq!(headers.next().unwrap().key(), HeaderKey::Schema);
                assert_eq!(headers.next().unwrap().key(), HeaderKey::InstantTime);
                assert!(headers.next().is_none());
                let h = frame.header(HeaderKey::Schema).unwrap();
                assert_eq!(h.value().bytes(), value);
                assert_eq!(h.text().as_bytes(), &bytes[h.value().range()]);
                assert_eq!(h.text().as_ptr(), bytes[h.value().range()].as_ptr());
                assert_eq!(frame.content().bytes(), b"not parquet");
                held = Some(frame);
                Ok(())
            },
        )
    });
    result.unwrap();
    assert_eq!(observed.requests, 0);
    assert_eq!(observed.reallocations, 0);
    // The returned frame borrows caller bytes; no hidden owned index/storage.
    assert_eq!(
        held.unwrap()
            .header(HeaderKey::Schema)
            .unwrap()
            .text()
            .as_bytes(),
        value
    );
}

#[test]
fn all_known_type_and_header_ordinals_are_only_declarations() {
    for kind in 0..=6 {
        let bytes = wire(
            kind,
            &[(7, b"true"), (8, b"old"), (4, b"a,b"), (5, b"opaque")],
            b"arbitrary invalid datum",
        );
        let mut seen = 0;
        visit(
            &bytes,
            &Limits::default(),
            || Ok::<_, ()>(()),
            |frame| {
                assert_eq!(frame.block_type() as u32, kind);
                assert_eq!(frame.headers().len(), 4);
                seen += 1;
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(seen, 1);
    }
    for key in 0..=8 {
        assert_eq!(
            inspect(&wire(2, &[(key, b"")], &[]))
                .unwrap()
                .header_entries,
            1
        );
    }
}

#[test]
fn damaged_last_frame_and_every_truncated_prefix_deliver_no_first_frame() {
    let one = good();
    for cut in 1..one.len() {
        let calls = Cell::new(0);
        let (result, observed) = allocations(|| {
            visit(
                &one[..cut],
                &Limits::default(),
                || Ok::<_, ()>(()),
                |_| {
                    calls.set(calls.get() + 1);
                    Ok(())
                },
            )
        });
        assert!(result.is_err(), "prefix {cut}");
        assert_eq!(calls.get(), 0);
        assert_eq!(observed.requests, 0);
    }
    let mut two = one.clone();
    two.extend(&one);
    two.push(0x23);
    let calls = Cell::new(0);
    let result = visit(
        &two,
        &Limits::default(),
        || Ok::<_, ()>(()),
        |_| {
            calls.set(calls.get() + 1);
            Ok(())
        },
    );
    assert!(matches!(
        result,
        Err(Error::Invalid {
            failure: Failure::Truncated,
            ..
        })
    ));
    assert_eq!(calls.get(), 0);
    // A complete boundary is legitimately a separate one-frame input, not tail recovery.
    assert_eq!(inspect(&two[..one.len()]).unwrap().blocks, 1);
}

#[test]
fn reverse_endianness_content_extent_and_overflow_refuse_without_visits() {
    let base = wire(3, &[], b"abcdef");
    let mut mutations = Vec::new();
    let mut x = base.clone();
    x[..6].copy_from_slice(b"#HUDI?");
    mutations.push(x);
    let mut x = base.clone();
    x[6..14].copy_from_slice(&u64::MAX.to_be_bytes());
    mutations.push(x);
    let mut x = base.clone();
    x[6..14].copy_from_slice(&31u64.to_be_bytes());
    mutations.push(x);
    let mut x = base.clone();
    x[26..34].copy_from_slice(&7u64.to_be_bytes());
    mutations.push(x);
    let mut x = base.clone();
    x[26..34].copy_from_slice(&u64::MAX.to_be_bytes());
    mutations.push(x);
    let mut x = base.clone();
    let n = x.len();
    x[n - 8..].copy_from_slice(&0u64.to_be_bytes());
    mutations.push(x);
    let mut x = base.clone();
    let n = x.len();
    x[n - 8..].reverse();
    mutations.push(x);
    let mut x = base.clone();
    x[14..18].reverse();
    mutations.push(x);
    let mut x = base.clone();
    let length = u64::from_be_bytes(x[6..14].try_into().unwrap());
    x.extend(0u64.to_be_bytes());
    x[6..14].copy_from_slice(&(length + 8).to_be_bytes());
    let old = x.len() - 16;
    x[old..old + 8].copy_from_slice(&(length + 14).to_be_bytes());
    mutations.push(x);
    for bytes in mutations {
        let visits = Cell::new(0);
        let (result, observed) = allocations(|| {
            visit(
                &bytes,
                &Limits::default(),
                || Ok::<_, ()>(()),
                |_| {
                    visits.set(visits.get() + 1);
                    Ok(())
                },
            )
        });
        assert!(result.is_err());
        assert_eq!(visits.get(), 0);
        assert_eq!(observed.requests, 0);
        assert_eq!(observed.reallocations, 0);
    }
    assert!(matches!(
        storage_quote(usize::MAX, &Limits::default()),
        Err(QuoteError::InputBytes)
    ));
}

#[test]
fn duplicate_unknown_nonempty_footer_and_invalid_utf8_are_distinct() {
    for headers in [
        vec![(2, b"same".as_slice()), (2, b"same".as_slice())],
        vec![(2, b"first".as_slice()), (2, b"last".as_slice())],
    ] {
        assert!(matches!(
            inspect(&wire(3, &headers, &[])),
            Err(Error::Invalid {
                failure: Failure::DuplicateHeader,
                ..
            })
        ));
    }
    assert!(matches!(
        inspect(&wire(7, &[], &[])),
        Err(Error::Unsupported {
            field: Unsupported::BlockType,
            value: 7,
            ..
        })
    ));
    assert!(matches!(
        inspect(&wire(3, &[(9, b"unknown")], &[])),
        Err(Error::Unsupported {
            field: Unsupported::HeaderKey,
            value: 9,
            ..
        })
    ));
    let invalid = wire(3, &[(0, &[0xf0, 0x28, 0x8c, 0x28])], &[]);
    assert!(matches!(
        inspect(&invalid),
        Err(Error::Invalid {
            failure: Failure::HeaderUtf8,
            offset: 34
        })
    ));
    // Footers have NO admitted entries. Unknown/duplicate/UTF-8 semantics inside
    // a nonempty footer are not silently skipped or interpreted as headers.
    for count in [1u32, 2, u32::MAX] {
        let mut bytes = wire(0, &[], &[]);
        bytes[34..38].copy_from_slice(&count.to_be_bytes());
        assert!(
            matches!(inspect(&bytes),Err(Error::Unsupported { field: Unsupported::FooterEntries,value,.. }) if value==u64::from(count))
        );
    }
    let mut bytes = wire(0, &[], &[]);
    bytes[22..26].copy_from_slice(&u32::MAX.to_be_bytes());
    assert!(matches!(
        inspect(&bytes),
        Err(Error::Limit {
            axis: Axis::HeaderEntries,
            ..
        })
    ));
}

#[test]
fn exact_count_byte_depth_and_two_pass_work_limits_then_one_less() {
    let first = wire(3, &[(0, b"12345678901234567"), (2, b"schema")], b"abc");
    let second = wire(0, &[(3, b"0")], b"de");
    let mut bytes = first.clone();
    bytes.extend(second);
    let m = inspect(&bytes).unwrap();
    let exact = Limits {
        input_bytes: bytes.len(),
        blocks: 2,
        header_entries: 2,
        total_header_entries: 3,
        header_bytes: 4 + 8 + 17 + 8 + 6,
        total_header_bytes: m.header_bytes,
        value_bytes: 17,
        content_bytes: 5,
        depth: 3,
        work_steps: m.visit_work_steps,
    };
    let (visited, observed) =
        allocations(|| visit(&bytes, &exact, || Ok::<_, ()>(()), |_| Ok(())).unwrap());
    assert_eq!(m.work_steps, m.validation_work_steps);
    assert_eq!(visited.work_steps, m.visit_work_steps);
    assert_eq!(visited.work_steps, 2 * m.work_steps + m.blocks);
    assert_eq!(observed.requests, 0);
    for short in [
        Limits {
            input_bytes: exact.input_bytes - 1,
            ..exact
        },
        Limits { blocks: 1, ..exact },
        Limits {
            header_entries: 1,
            ..exact
        },
        Limits {
            total_header_entries: 2,
            ..exact
        },
        Limits {
            header_bytes: exact.header_bytes - 1,
            ..exact
        },
        Limits {
            total_header_bytes: exact.total_header_bytes - 1,
            ..exact
        },
        Limits {
            value_bytes: 16,
            ..exact
        },
        Limits {
            content_bytes: 4,
            ..exact
        },
        Limits { depth: 2, ..exact },
        Limits {
            work_steps: exact.work_steps - 1,
            ..exact
        },
    ] {
        let seen = Cell::new(0);
        let (result, observed) = allocations(|| {
            visit(
                &bytes,
                &short,
                || Ok::<_, ()>(()),
                |_| {
                    seen.set(seen.get() + 1);
                    Ok(())
                },
            )
        });
        assert!(result.is_err(), "{short:?}");
        assert_eq!(seen.get(), 0);
        assert_eq!(observed.requests, 0);
        assert_eq!(observed.live, 0);
    }
    let single = Limits {
        work_steps: m.validation_work_steps,
        ..Limits::default()
    };
    assert!(measure(&bytes, &single, || Ok::<_, ()>(())).is_ok());
    let short = Limits {
        work_steps: m.validation_work_steps - 1,
        ..single
    };
    assert!(matches!(
        measure(&bytes, &short, || Ok::<_, ()>(())),
        Err(Error::Limit {
            axis: Axis::Work,
            ..
        })
    ));
}

#[test]
fn policy_zero_axes_and_max_value_atomic_unit_are_explicit() {
    let empty = Limits {
        input_bytes: 0,
        blocks: 0,
        header_entries: 0,
        total_header_entries: 0,
        header_bytes: 0,
        total_header_bytes: 0,
        value_bytes: 0,
        content_bytes: 0,
        depth: 0,
        work_steps: 0,
    };
    assert_eq!(
        measure(&[], &empty, || Ok::<_, ()>(())).unwrap(),
        Measurement::default()
    );
    let q = storage_quote(0, &empty).unwrap();
    assert_eq!(q.requested_heap_bytes, 0);
    visit(
        &[],
        &empty,
        || Ok::<_, ()>(()),
        |_| panic!("empty input has no frames"),
    )
    .unwrap();
    let wide = [
        Limits {
            input_bytes: MAX_INPUT_BYTES + 1,
            ..Limits::default()
        },
        Limits {
            blocks: MAX_BLOCKS + 1,
            ..Limits::default()
        },
        Limits {
            header_entries: MAX_HEADER_ENTRIES + 1,
            ..Limits::default()
        },
        Limits {
            total_header_entries: MAX_TOTAL_HEADER_ENTRIES + 1,
            ..Limits::default()
        },
        Limits {
            header_bytes: MAX_HEADER_BYTES + 1,
            ..Limits::default()
        },
        Limits {
            total_header_bytes: MAX_TOTAL_HEADER_BYTES + 1,
            ..Limits::default()
        },
        Limits {
            value_bytes: MAX_VALUE_BYTES + 1,
            ..Limits::default()
        },
        Limits {
            content_bytes: MAX_CONTENT_BYTES + 1,
            ..Limits::default()
        },
        Limits {
            depth: MAX_DEPTH + 1,
            ..Limits::default()
        },
        Limits {
            work_steps: MAX_WORK_STEPS + 1,
            ..Limits::default()
        },
    ];
    for limits in wide {
        let (q, o) = allocations(|| storage_quote(0, &limits));
        assert_eq!(q, Err(QuoteError::Policy));
        assert_eq!(o.requests, 0);
    }
    let text = vec![b'a'; MAX_VALUE_BYTES];
    let good = wire(3, &[(2, &text)], &[]);
    assert!(inspect(&good).is_ok());
    let text = vec![b'a'; MAX_VALUE_BYTES + 1];
    let large = wire(3, &[(2, &text)], &[]);
    assert!(matches!(
        inspect(&large),
        Err(Error::Limit {
            axis: Axis::ValueBytes,
            ..
        })
    ));
}

#[test]
fn every_reached_checkpoint_prefix_preserves_e_and_stops_without_growth() {
    let long = vec![b'x'; 2 * QUANTUM + 17];
    let mut bytes = wire(3, &[(2, &long)], &[]);
    bytes.extend(good());
    bytes.extend(good());
    let first_pass = Cell::new(0);
    measure(&bytes, &Limits::default(), || {
        first_pass.set(first_pass.get() + 1);
        Ok::<_, Stop>(())
    })
    .unwrap();
    let calls = Cell::new(0);
    visit(
        &bytes,
        &Limits::default(),
        || {
            calls.set(calls.get() + 1);
            Ok::<_, Stop>(())
        },
        |_| Ok(()),
    )
    .unwrap();
    let total = calls.get();
    assert!(total > 20);
    for fail in 1..=total {
        let checkpoints = Cell::new(0);
        let seen = Cell::new(0);
        let (result, observed) = allocations(|| {
            visit(
                &bytes,
                &Limits::default(),
                || {
                    checkpoints.set(checkpoints.get() + 1);
                    if checkpoints.get() == fail {
                        Err(Stop {
                            site: "checkpoint",
                            sequence: fail,
                        })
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
        assert_eq!(
            result,
            Err(Error::Interrupted(Stop {
                site: "checkpoint",
                sequence: fail
            }))
        );
        assert_eq!(checkpoints.get(), fail);
        assert!(seen.get() <= 3);
        if fail <= first_pass.get() {
            assert_eq!(seen.get(), 0);
        }
        assert_eq!(observed.requests, 0);
        assert_eq!(observed.reallocations, 0);
        assert_eq!(observed.live, 0);
    }
}

#[test]
fn visitor_error_after_each_prefix_retains_original_error_and_never_visits_later() {
    let mut bytes = good();
    bytes.extend(good());
    bytes.extend(good());
    for fail in 0..3 {
        let seen = Cell::new(0);
        let checkpoints = Cell::new(0);
        let at_error = Cell::new(0);
        let (result, observed) = allocations(|| {
            visit(
                &bytes,
                &Limits::default(),
                || {
                    checkpoints.set(checkpoints.get() + 1);
                    Ok::<_, Stop>(())
                },
                |frame| {
                    seen.set(seen.get() + 1);
                    if frame.ordinal() == fail {
                        at_error.set(checkpoints.get());
                        Err(Stop {
                            site: "visitor",
                            sequence: fail,
                        })
                    } else {
                        Ok(())
                    }
                },
            )
        });
        assert_eq!(
            result,
            Err(Error::Visitor(Stop {
                site: "visitor",
                sequence: fail
            }))
        );
        assert_eq!(seen.get(), fail + 1);
        assert_eq!(observed.requests, 0);
        assert_eq!(observed.reallocations, 0);
        assert_eq!(checkpoints.get(), at_error.get());
    }
}

#[test]
fn aggregate_maxima_apply_across_all_frames_before_any_output() {
    let empty = wire(0, &[], &[]);
    let mut bytes = Vec::new();
    for _ in 0..MAX_BLOCKS {
        bytes.extend(&empty);
    }
    assert_eq!(inspect(&bytes).unwrap().blocks, MAX_BLOCKS);
    bytes.extend(&empty);
    assert!(matches!(
        inspect(&bytes),
        Err(Error::Limit {
            axis: Axis::Blocks,
            ..
        })
    ));
    let h8: [(u32, &[u8]); 8] = std::array::from_fn(|i| (i as u32, b"".as_slice()));
    let h9: [(u32, &[u8]); 9] = std::array::from_fn(|i| (i as u32, b"".as_slice()));
    let frame = wire(3, &h8, &[]);
    let mut bytes = Vec::new();
    for _ in 0..MAX_BLOCKS {
        bytes.extend(&frame);
    }
    assert_eq!(
        inspect(&bytes).unwrap().header_entries,
        MAX_TOTAL_HEADER_ENTRIES
    );
    bytes.truncate(bytes.len() - frame.len());
    bytes.extend(wire(3, &h9, &[]));
    let seen = Cell::new(0);
    let (result, observed) = allocations(|| {
        visit(
            &bytes,
            &Limits::default(),
            || Ok::<_, ()>(()),
            |_| {
                seen.set(seen.get() + 1);
                Ok(())
            },
        )
    });
    assert!(matches!(
        result,
        Err(Error::Limit {
            axis: Axis::TotalHeaderEntries,
            ..
        })
    ));
    assert_eq!(seen.get(), 0);
    assert_eq!(observed.requests, 0);
    let text = vec![b'a'; MAX_HEADER_BYTES / 2 - 10];
    let frame = wire(3, &[(0, &text), (2, &text)], &[]);
    assert_eq!(inspect(&frame).unwrap().header_bytes, MAX_HEADER_BYTES);
    let mut bytes = frame.clone();
    bytes.extend(&frame);
    assert_eq!(
        inspect(&bytes).unwrap().header_bytes,
        MAX_TOTAL_HEADER_BYTES
    );
    let mut larger = text.clone();
    larger.push(b'a');
    assert!(matches!(
        inspect(&wire(3, &[(0, &text), (2, &larger)], &[])),
        Err(Error::Limit {
            axis: Axis::HeaderBytes,
            ..
        })
    ));
    bytes.extend(empty);
    assert!(matches!(
        inspect(&bytes),
        Err(Error::Limit {
            axis: Axis::TotalHeaderBytes,
            ..
        })
    ));
}

#[test]
fn original_owned_callback_error_is_moved_and_zero_heap_needs_no_first_reservation() {
    let bytes = good();
    let owner = Box::new(91u8);
    let pointer = (&*owner) as *const u8;
    let mut original = Some(owner);
    let (result, observed) =
        allocations(|| measure(&bytes, &Limits::default(), || Err(original.take().unwrap())));
    let Error::Interrupted(returned) = result.unwrap_err() else {
        panic!("original checkpoint error")
    };
    assert_eq!((&*returned) as *const u8, pointer);
    assert_eq!(observed.requests, 0);
    let owner = Box::new(92u8);
    let pointer = (&*owner) as *const u8;
    let mut original = Some(owner);
    let (result, observed) = allocations(|| {
        visit(
            &bytes,
            &Limits::default(),
            || Ok::<_, Box<u8>>(()),
            |_| Err(original.take().unwrap()),
        )
    });
    let Error::Visitor(returned) = result.unwrap_err() else {
        panic!("original visitor error")
    };
    assert_eq!((&*returned) as *const u8, pointer);
    assert_eq!(observed.requests, 0);
    let (result, observed) = measure_with_failure(1, || {
        visit(&bytes, &Limits::default(), || Ok::<_, ()>(()), |_| Ok(()))
    });
    assert!(result.is_ok());
    assert_eq!(observed.requests, 0);
    assert_eq!(observed.requested, 0);
    assert_eq!(observed.peak, 0);
    assert_eq!(observed.reallocations, 0);
}

#[test]
fn eleven_exact_original_log_bytes_have_complete_original_spans_without_payload_decode() {
    const SOURCES: [&[u8]; 11] = [
        include_bytes!("../checks/log_framing/fixtures/00.hudi-log"),
        include_bytes!("../checks/log_framing/fixtures/01.hudi-log"),
        include_bytes!("../checks/log_framing/fixtures/02.hudi-log"),
        include_bytes!("../checks/log_framing/fixtures/03.hudi-log"),
        include_bytes!("../checks/log_framing/fixtures/04.hudi-log"),
        include_bytes!("../checks/log_framing/fixtures/05.hudi-log"),
        include_bytes!("../checks/log_framing/fixtures/06.hudi-log"),
        include_bytes!("../checks/log_framing/fixtures/07.hudi-log"),
        include_bytes!("../checks/log_framing/fixtures/08.hudi-log"),
        include_bytes!("../checks/log_framing/fixtures/09.hudi-log"),
        include_bytes!("../checks/log_framing/fixtures/10.hudi-log"),
    ];
    // Exact independent inventory values are checked by the fixture tool first.
    const KINDS: [u32; 11] = [3, 3, 3, 1, 5, 5, 5, 5, 0, 5, 5];
    for (i, bytes) in SOURCES.into_iter().enumerate() {
        let mut count = 0;
        let (result, observed) = allocations(|| {
            visit(
                bytes,
                &Limits::default(),
                || Ok::<_, ()>(()),
                |frame| {
                    assert_eq!(frame.wire().range(), 0..bytes.len());
                    assert_eq!(frame.block_type() as u32, KINDS[i]);
                    assert_eq!(frame.wire().bytes().as_ptr(), bytes.as_ptr());
                    assert_eq!(frame.content().bytes(), &bytes[frame.content().range()]);
                    assert_eq!(frame.footer_wire().bytes(), b"\0\0\0\0".as_slice());
                    assert!(frame.header(HeaderKey::InstantTime).is_some());
                    count += 1;
                    Ok(())
                },
            )
        });
        let m = result.unwrap();
        assert_eq!(m.blocks, 1);
        assert_eq!(count, 1);
        assert_eq!(observed.requests, 0);
        assert_eq!(observed.reallocations, 0);
        assert_eq!(observed.live, 0);
    }
}
