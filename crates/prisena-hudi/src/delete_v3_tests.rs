use super::*;
use crate::{
    log_framing,
    requested_layout::{measure as allocations, measure_with_failure},
};
use std::{cell::Cell, convert::Infallible};

const ORIGINAL: &[u8] = include_bytes!("../checks/log_framing/fixtures/03.hudi-log");
// Independent test-only encoders for selected Avro grammar, never source grants.
fn long(value: i64) -> Vec<u8> {
    let mut n = ((value as u64) << 1) ^ ((value >> 63) as u64);
    let mut bytes = Vec::new();
    while n >= 128 {
        bytes.push((n as u8) | 128);
        n >>= 7;
    }
    bytes.push(n as u8);
    bytes
}
fn text(value: Option<&str>) -> Vec<u8> {
    let mut b = long(i64::from(value.is_some()));
    if let Some(s) = value {
        b.extend(long(s.len() as i64));
        b.extend(s.as_bytes());
    }
    b
}
fn record(key: Option<&str>, partition: Option<&str>, tag: i64, value: Option<i64>) -> Vec<u8> {
    let mut b = text(key);
    b.extend(text(partition));
    b.extend(long(tag));
    if let Some(n) = value {
        b.extend(long(n));
    }
    b
}
fn datum(records: &[Vec<u8>]) -> Vec<u8> {
    let mut b = long(records.len() as i64);
    for r in records {
        b.extend(r);
    }
    b.push(0);
    b
}
fn content(datum: &[u8]) -> Vec<u8> {
    let mut b = 3i32.to_be_bytes().to_vec();
    b.extend((datum.len() as i32).to_be_bytes());
    b.extend(datum);
    b
}
fn wire(kind: u32, content: &[u8]) -> Vec<u8> {
    let mut b = 1u32.to_be_bytes().to_vec();
    b.extend(kind.to_be_bytes());
    b.extend(0u32.to_be_bytes());
    b.extend((content.len() as u64).to_be_bytes());
    b.extend(content);
    b.extend(0u32.to_be_bytes());
    let length = b.len() as u64 + 8;
    let mut out = b"#HUDI#".to_vec();
    out.extend(length.to_be_bytes());
    out.extend(b);
    out.extend((length + 6).to_be_bytes());
    out
}
fn framed(source: &[u8]) -> Frame<'_> {
    let mut frame = None;
    log_framing::visit(
        source,
        &log_framing::Limits::default(),
        || Ok::<_, Infallible>(()),
        |f| {
            assert!(frame.is_none());
            frame = Some(f);
            Ok(())
        },
    )
    .unwrap();
    frame.unwrap()
}
fn inspect(source: &[u8]) -> Result<Measurement, Error<()>> {
    measure(framed(source), Limits::default(), || Ok(()))
}
fn collect(source: &[u8]) -> Vec<Declaration<'_>> {
    let mut values = Vec::new();
    visit(
        framed(source),
        Limits::default(),
        || Ok::<_, ()>(()),
        |d| {
            values.push(d);
            Ok(())
        },
    )
    .unwrap();
    values
}
fn assert_no_emit(source: &[u8]) -> Error<()> {
    let count = Cell::new(0usize);
    let error = visit(
        framed(source),
        Limits::default(),
        || Ok(()),
        |_| {
            count.set(count.get() + 1);
            Ok(())
        },
    )
    .unwrap_err();
    assert_eq!(count.get(), 0);
    error
}
#[test]
fn official_delete3_matches_independent_apache_avro_sql_and_original_spans() {
    let expected = [
        "e96c4396-3fad-413a-a942-4cb36106d721",
        "9909a8b1-2d15-4d3d-8ec9-efc48c536a00",
        "334e26e9-8355-45cc-97c6-c31daf0df330",
    ];
    let frame = framed(ORIGINAL);
    assert_eq!(frame.content().range(), 896..1086);
    let values = collect(ORIGINAL);
    assert_eq!(values.len(), 3);
    for (i, d) in values.into_iter().enumerate() {
        assert_eq!(d.ordinal(), i);
        assert_eq!(d.frame_ordinal(), 0);
        let key = d.key().value().unwrap();
        let partition = d.partition().value().unwrap();
        assert_eq!(key.value(), expected[i]);
        assert_eq!(partition.value(), "city=san_francisco");
        assert_eq!(d.ordering(), Ordering::DefaultIntZero);
        for span in [
            d.wire(),
            d.key().wire(),
            key.span(),
            d.partition().wire(),
            partition.span(),
            d.ordering_wire(),
        ] {
            assert_eq!(span.bytes(), &ORIGINAL[span.range()]);
            assert_eq!(span.bytes().as_ptr(), ORIGINAL[span.range()].as_ptr());
        }
        assert_eq!(d.ordering_wire().bytes(), &[4, 0]);
    }
    let stats = inspect(ORIGINAL).unwrap();
    assert_eq!(
        (
            stats.records,
            stats.array_blocks,
            stats.text_bytes,
            stats.depth
        ),
        (3, 1, 162, 5)
    );
}
#[test]
fn long_zero_extremes_and_null_are_distinct_from_default_integer_zero() {
    let records = [
        record(Some("a"), Some(""), 0, None),
        record(Some("b"), Some(""), 2, Some(0)),
        record(Some("c"), Some(""), 3, Some(0)),
        record(Some("d"), Some(""), 3, Some(i64::MIN)),
        record(Some("e"), Some(""), 3, Some(i64::MAX)),
    ];
    let bytes = wire(1, &content(&datum(&records)));
    let values = collect(&bytes);
    assert_eq!(
        values.iter().map(|d| d.ordering()).collect::<Vec<_>>(),
        vec![
            Ordering::Null,
            Ordering::DefaultIntZero,
            Ordering::Long(0),
            Ordering::Long(i64::MIN),
            Ordering::Long(i64::MAX)
        ]
    );
    assert_eq!(values[3].ordering_wire().bytes().len(), 11);
    assert_eq!(values[4].ordering_wire().bytes().len(), 11);
}
#[test]
fn null_empty_unicode_and_embedded_nul_text_remain_original_borrowed_declarations() {
    let bytes = wire(
        1,
        &content(&datum(&[
            record(None, Some(""), 0, None),
            record(Some("雪\0"), None, 3, Some(-1)),
        ])),
    );
    let values = collect(&bytes);
    assert_eq!(values[0].key().value(), None);
    assert_eq!(values[0].partition().value().unwrap().value(), "");
    assert_eq!(values[1].key().value().unwrap().value(), "雪\0");
    assert_eq!(values[1].partition().value(), None);
    let span = values[0].partition().value().unwrap().span();
    assert!(span.bytes().is_empty());
    assert_eq!(span.bytes().as_ptr(), bytes[span.range()].as_ptr());
}
#[test]
fn positive_multiple_and_negative_sized_array_blocks_have_exact_extents() {
    let r = record(Some("k"), Some("p"), 3, Some(12));
    let mut positive = long(1);
    positive.extend(&r);
    positive.extend(long(1));
    positive.extend(&r);
    positive.push(0);
    let source = wire(1, &content(&positive));
    assert_eq!(inspect(&source).unwrap().array_blocks, 2);
    let mut negative = long(-2);
    negative.extend(long((2 * r.len()) as i64));
    negative.extend(&r);
    negative.extend(&r);
    negative.push(0);
    let source = wire(1, &content(&negative));
    assert_eq!(inspect(&source).unwrap().records, 2);
    for size in [2 * r.len() - 1, 2 * r.len() + 1] {
        let mut bad = long(-2);
        bad.extend(long(size as i64));
        bad.extend(&r);
        bad.extend(&r);
        bad.push(0);
        assert!(matches!(
            assert_no_emit(&wire(1, &content(&bad))),
            Error::Invalid {
                failure: Failure::ArrayBlockExtent,
                ..
            }
        ));
    }
}
#[test]
fn empty_array_accepts_zero_record_and_block_allowance_but_needs_depth_and_work() {
    let bytes = wire(1, &content(&[0]));
    let frame = framed(&bytes);
    let stats = measure(
        frame,
        Limits {
            records: 0,
            array_blocks: 0,
            text_bytes: 0,
            ..Limits::default()
        },
        || Ok::<_, ()>(()),
    )
    .unwrap();
    assert_eq!(stats.records, 0);
    assert!(matches!(
        measure(
            frame,
            Limits {
                depth: 1,
                ..Limits::default()
            },
            || Ok::<_, ()>(())
        ),
        Err(Error::Limit {
            axis: Axis::Depth,
            ..
        })
    ));
    assert!(matches!(
        measure(
            frame,
            Limits {
                work: 0,
                ..Limits::default()
            },
            || Ok::<_, ()>(())
        ),
        Err(Error::Limit {
            axis: Axis::Work,
            ..
        })
    ));
}
#[test]
fn quote_and_success_use_no_requested_heap_even_with_first_failure_injection() {
    let frame = framed(ORIGINAL);
    let (quote, seen) =
        allocations(|| storage_quote(frame.content().bytes().len(), Limits::default()));
    assert_eq!(quote.unwrap().requested_heap_bytes, 0);
    assert_eq!(seen.requests, 0);
    let (result, seen) = measure_with_failure(1, || {
        visit(frame, Limits::default(), || Ok::<_, ()>(()), |_| Ok(()))
    });
    result.unwrap();
    assert_eq!(
        (seen.requests, seen.reallocations, seen.requested, seen.live),
        (0, 0, 0, 0)
    );
}
#[test]
fn exact_and_one_less_structural_limits_refuse_before_every_callback() {
    let frame = framed(ORIGINAL);
    let m = measure(frame, Limits::default(), || Ok::<_, ()>(())).unwrap();
    let exact = Limits {
        content_bytes: m.content_bytes,
        datum_bytes: m.datum_bytes,
        records: m.records,
        array_blocks: m.array_blocks,
        key_bytes: 36,
        partition_bytes: 18,
        text_bytes: m.text_bytes,
        depth: m.depth,
        work: m.visit_work,
    };
    visit(frame, exact, || Ok::<_, ()>(()), |_| Ok(())).unwrap();
    let cases = [
        Limits {
            content_bytes: exact.content_bytes - 1,
            ..exact
        },
        Limits {
            datum_bytes: exact.datum_bytes - 1,
            ..exact
        },
        Limits {
            records: exact.records - 1,
            ..exact
        },
        Limits {
            array_blocks: 0,
            ..exact
        },
        Limits {
            key_bytes: 35,
            ..exact
        },
        Limits {
            partition_bytes: 17,
            ..exact
        },
        Limits {
            text_bytes: exact.text_bytes - 1,
            ..exact
        },
        Limits { depth: 4, ..exact },
        Limits {
            work: exact.work - 1,
            ..exact
        },
    ];
    for limits in cases {
        let calls = Cell::new(0usize);
        let error = visit(
            frame,
            limits,
            || Ok::<_, ()>(()),
            |_| {
                calls.set(calls.get() + 1);
                Ok(())
            },
        )
        .unwrap_err();
        assert!(matches!(error, Error::Limit { .. }));
        assert_eq!(calls.get(), 0);
    }
}
#[test]
fn widening_every_axis_is_policy_refusal_before_checkpoint_or_visitor() {
    let d = Limits::default();
    let cases = [
        Limits {
            content_bytes: d.content_bytes + 1,
            ..d
        },
        Limits {
            datum_bytes: d.datum_bytes + 1,
            ..d
        },
        Limits {
            records: d.records + 1,
            ..d
        },
        Limits {
            array_blocks: d.array_blocks + 1,
            ..d
        },
        Limits {
            key_bytes: d.key_bytes + 1,
            ..d
        },
        Limits {
            partition_bytes: d.partition_bytes + 1,
            ..d
        },
        Limits {
            text_bytes: d.text_bytes + 1,
            ..d
        },
        Limits {
            depth: d.depth + 1,
            ..d
        },
        Limits {
            work: d.work + 1,
            ..d
        },
    ];
    for limits in cases {
        assert_eq!(
            visit(
                framed(ORIGINAL),
                limits,
                || panic!("policy before checkpoint"),
                |_| Ok::<_, ()>(())
            ),
            Err(Error::Policy)
        );
    }
}
#[test]
fn wrong_block_and_legacy_kryo_or_future_versions_never_fall_back_to_avro_or_ocf() {
    for version in [0i32, 1, 2, 4, -1] {
        let mut b = content(&[0]);
        b[..4].copy_from_slice(&version.to_be_bytes());
        assert!(
            matches!(assert_no_emit(&wire(1,&b)),Error::Unsupported{field:Unsupported::ContentVersion,value,..}if value==i64::from(version))
        );
    }
    assert!(matches!(
        assert_no_emit(&wire(3, &content(&[0]))),
        Error::Unsupported {
            field: Unsupported::BlockType,
            ..
        }
    ));
    assert!(matches!(
        assert_no_emit(&wire(1, b"Obj\x01not an OCF reader")),
        Error::Unsupported {
            field: Unsupported::ContentVersion,
            ..
        }
    ));
}
#[test]
fn complete_parent_length_exact_datum_and_truncation_are_required_before_emit() {
    let good = content(&datum(&[record(Some("a"), Some("p"), 3, Some(1))]));
    for end in 0..good.len() {
        assert_no_emit(&wire(1, &good[..end]));
    }
    let mut negative = good.clone();
    negative[4..8].copy_from_slice(&(-1i32).to_be_bytes());
    assert!(matches!(
        assert_no_emit(&wire(1, &negative)),
        Error::Invalid {
            failure: Failure::NegativeDatumLength,
            ..
        }
    ));
    let mut trailing = datum(&[record(None, None, 0, None)]);
    trailing.push(0);
    assert!(matches!(
        assert_no_emit(&wire(1, &content(&trailing))),
        Error::Invalid {
            failure: Failure::TrailingDatum,
            ..
        }
    ));
}
#[test]
fn utf8_union_varint_and_int_width_errors_keep_original_source_offsets() {
    let mut d = long(1);
    d.extend([2, 2, 0xff, 0, 0, 0]);
    let source = wire(1, &content(&d));
    let at = framed(&source).content().range().start + 11;
    assert_eq!(
        assert_no_emit(&source),
        Error::Invalid {
            failure: Failure::Utf8,
            offset: at
        }
    );
    let mut d = long(1);
    d.extend(long(-1));
    d.push(0);
    assert!(matches!(
        assert_no_emit(&wire(1, &content(&d))),
        Error::Invalid {
            failure: Failure::UnionIndex,
            ..
        }
    ));
    let mut negative_text = long(1);
    negative_text.extend(long(1));
    negative_text.extend(long(-1));
    assert!(matches!(
        assert_no_emit(&wire(1, &content(&negative_text))),
        Error::Invalid {
            failure: Failure::NegativeStringLength,
            ..
        }
    ));
    let mut overwide_int = long(1);
    overwide_int.extend([0, 0, 4]);
    overwide_int.extend([0x80; 5]);
    overwide_int.push(0);
    assert!(matches!(
        assert_no_emit(&wire(1, &content(&overwide_int))),
        Error::Invalid {
            failure: Failure::IntRange,
            ..
        }
    ));
    let mut bad = vec![0x80; 10];
    bad[9] = 2;
    assert!(matches!(
        assert_no_emit(&wire(1, &content(&bad))),
        Error::Invalid {
            failure: Failure::VarintOverflow,
            ..
        }
    ));
    assert!(matches!(
        assert_no_emit(&wire(
            1,
            &content(&datum(&[record(
                None,
                None,
                2,
                Some(i64::from(i32::MAX) + 1)
            )]))
        )),
        Error::Invalid {
            failure: Failure::IntRange,
            ..
        }
    ));
}
#[test]
fn unsupported_wrappers_and_nondefault_int_refuse_without_skipping_to_later_records() {
    for tag in [1, 4, 5, 6, 7, 8, 9, 10, 11, 12] {
        let source = wire(1, &content(&datum(&[record(None, None, tag, None)])));
        assert!(
            matches!(assert_no_emit(&source),Error::Unsupported{field:Unsupported::OrderingWrapper,value,..}if value==tag)
        );
    }
    for value in [-1, 1, i64::from(i32::MAX)] {
        let source = wire(1, &content(&datum(&[record(None, None, 2, Some(value))])));
        assert!(
            matches!(assert_no_emit(&source),Error::Unsupported{field:Unsupported::NonDefaultInt,value:n,..}if n==value)
        );
    }
    let source = wire(1, &content(&datum(&[record(None, None, 13, None)])));
    assert!(matches!(
        assert_no_emit(&source),
        Error::Invalid {
            failure: Failure::UnionIndex,
            ..
        }
    ));
}
#[test]
fn late_bad_record_and_collection_claims_cannot_publish_an_earlier_delete() {
    let source = wire(
        1,
        &content(&datum(&[
            record(Some("first"), Some("p"), 3, Some(1)),
            record(Some("last"), Some("p"), 5, None),
        ])),
    );
    assert_no_emit(&source);
    let huge = long((MAX_RECORDS + 1) as i64);
    assert!(matches!(
        assert_no_emit(&wire(1, &content(&huge))),
        Error::Limit {
            axis: Axis::Records,
            ..
        }
    ));
    let minimum = long(i64::MIN);
    assert!(matches!(
        assert_no_emit(&wire(1, &content(&minimum))),
        Error::Invalid {
            failure: Failure::ArrayCount,
            ..
        }
    ));
    let mut bad = long(-1);
    bad.extend(long(-1));
    assert!(matches!(
        assert_no_emit(&wire(1, &content(&bad))),
        Error::Invalid {
            failure: Failure::ArrayBlockBytes,
            ..
        }
    ));
}
#[derive(Debug, Eq, PartialEq)]
struct Original {
    prefix: usize,
}
#[test]
fn every_actual_checkpoint_prefix_returns_the_original_owning_error_and_stops() {
    let frame = framed(ORIGINAL);
    let calls = Cell::new(0usize);
    visit(
        frame,
        Limits::default(),
        || {
            calls.set(calls.get() + 1);
            Ok::<_, Box<Original>>(())
        },
        |_| Ok(()),
    )
    .unwrap();
    for prefix in 1..=calls.get() {
        let original = Box::new(Original { prefix });
        let pointer = &*original as *const Original;
        let mut original = Some(original);
        let count = Cell::new(0usize);
        let error = visit(
            frame,
            Limits::default(),
            || {
                count.set(count.get() + 1);
                if count.get() == prefix {
                    Err(original.take().unwrap())
                } else {
                    Ok(())
                }
            },
            |_| Ok(()),
        )
        .unwrap_err();
        match error {
            Error::Interrupted(e) => assert_eq!(&*e as *const Original, pointer),
            e => panic!("{e:?}"),
        }
        assert_eq!(count.get(), prefix);
    }
}
#[test]
fn every_visitor_error_prefix_moves_original_error_without_more_callbacks() {
    for prefix in 1..=3 {
        let original = Box::new(Original { prefix });
        let pointer = &*original as *const Original;
        let mut original = Some(original);
        let count = Cell::new(0usize);
        let error = visit(
            framed(ORIGINAL),
            Limits::default(),
            || Ok(()),
            |_| {
                count.set(count.get() + 1);
                if count.get() == prefix {
                    Err(original.take().unwrap())
                } else {
                    Ok(())
                }
            },
        )
        .unwrap_err();
        match error {
            Error::Visitor(e) => assert_eq!(&*e as *const Original, pointer),
            e => panic!("{e:?}"),
        }
        assert_eq!(count.get(), prefix);
    }
}
#[test]
fn malformed_and_interrupted_paths_request_no_internal_allocation() {
    let mut bad = content(&[2, 0, 0, 26]);
    bad.push(0);
    let source = wire(1, &bad);
    let frame = framed(&source);
    let (result, seen) =
        allocations(|| visit(frame, Limits::default(), || Ok::<_, ()>(()), |_| Ok(())));
    assert!(result.is_err());
    assert_eq!(seen.requests, 0);
    let original = Box::new(Original { prefix: 1 });
    let pointer = &*original as *const Original;
    let mut original = Some(original);
    let (result, seen) = allocations(|| {
        visit(
            framed(ORIGINAL),
            Limits::default(),
            || Err(original.take().unwrap()),
            |_| Ok(()),
        )
    });
    match result {
        Err(Error::Interrupted(e)) => assert_eq!(&*e as *const Original, pointer),
        e => panic!("{e:?}"),
    }
    assert_eq!(seen.requests, 0);
}
