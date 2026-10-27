//! Scalar extension cases. These typed Arrow inputs do not admit new checked
//! Parquet logical types or substitute for an actual native physical lease.
use super::*;
use arrow_array::{
    Date32Array, Decimal128Array, Float32Array, Float64Array, TimestampMicrosecondArray,
    TimestampNanosecondArray,
};
use arrow_schema::TimeUnit;

fn scalar_fixture() -> RecordBatch {
    let f32s = Float32Array::from(vec![
        Some(1.0),
        Some(-0.0),
        None,
        Some(f32::from_bits(0x7fc0_0123)),
        Some(f32::INFINITY),
    ])
    .slice(1, 3);
    let f64s = Float64Array::from(vec![
        Some(1.0),
        Some(f64::NEG_INFINITY),
        None,
        Some(f64::from_bits(0x7ff8_0000_0000_0123)),
        Some(-0.0),
    ])
    .slice(1, 3);
    let dates =
        Date32Array::from(vec![Some(0), Some(-12345), None, Some(24000), Some(1)]).slice(1, 3);
    let timestamps = TimestampMicrosecondArray::from(vec![
        Some(0),
        Some(-1_234_567),
        None,
        Some(1_700_000_000_123_456),
        Some(1),
    ])
    .slice(1, 3);
    // Raw declared text is preserved, not interpreted as a timezone database key.
    let zoned = timestamps.clone().with_timezone("原始/UTC");
    let decimals = Decimal128Array::from(vec![
        Some(0),
        Some(-9_999_999_999),
        None,
        Some(9_999_999_999),
        Some(12345),
    ])
    .with_precision_and_scale(10, 5)
    .unwrap()
    .slice(1, 3);
    batch(vec![
        Arc::new(f32s),
        Arc::new(f64s),
        Arc::new(dates),
        Arc::new(timestamps),
        Arc::new(zoned),
        Arc::new(decimals),
    ])
}

fn all_buffers(data: &ArrayData, out: &mut Vec<Buffer>) {
    out.extend(data.buffers().iter().cloned());
    if let Some(nulls) = data.nulls() {
        out.push(nulls.inner().inner().clone());
    }
    for child in data.child_data() {
        all_buffers(child, out);
    }
}
fn all_aliases(batch: &RecordBatch) -> Vec<Buffer> {
    let mut out = Vec::new();
    for column in batch.columns() {
        all_buffers(&column.to_data(), &mut out);
    }
    out
}
fn scalar_input(c: &mut Control) -> (Input<OriginalLease>, Arc<AtomicBool>) {
    let (original, dropped) = lease(c);
    (Input::new(scalar_fixture(), original), dropped)
}

#[test]
fn scalar_payload_bits_types_offsets_nulls_schema_and_pointers_are_preserved() {
    let input = scalar_fixture();
    let expected = input.clone();
    let schema = input.schema();
    let pointers = all_aliases(&input)
        .into_iter()
        .map(|b| (b.as_ptr() as usize, b.len()))
        .collect::<Vec<_>>();
    let mut c = Control::default();
    let (original, dropped) = lease(&mut c);
    let output = attach(Input::new(input, original), Limits::default(), &mut c).unwrap();
    assert!(Arc::ptr_eq(&schema, &output.schema()));
    assert_eq!(output.num_columns(), 6);
    for (before, after) in expected.columns().iter().zip(output.columns()) {
        assert_eq!(before.data_type(), after.data_type());
        assert_eq!(before.len(), after.len());
        assert_eq!(before.nulls(), after.nulls());
        let before = before.to_data();
        let after = after.to_data();
        assert_eq!(before.offset(), after.offset());
        // Compare raw bits so NaNs, signed zeros and null-slot bytes are exact.
        assert_eq!(before.buffers(), after.buffers());
    }
    let aliases = all_aliases(&output);
    assert_eq!(pointers.len(), aliases.len());
    for ((pointer, len), actual) in pointers.iter().zip(&aliases) {
        assert_eq!(*pointer, actual.as_ptr() as usize);
        assert_eq!(*len, actual.len());
    }
    let timestamp = output
        .column(4)
        .as_any()
        .downcast_ref::<TimestampMicrosecondArray>()
        .unwrap();
    assert_eq!(timestamp.timezone(), Some("原始/UTC"));
    assert_eq!(output.column(5).data_type(), &DataType::Decimal128(10, 5));
    drop(expected);
    drop(output);
    assert!(!dropped.load(Ordering::Acquire));
    drop(aliases);
    assert!(dropped.load(Ordering::Acquire));
    assert_eq!(c.live(), 0);
}

#[test]
fn every_scalar_raw_value_and_null_alias_keeps_original_lease_through_zero_slice() {
    let count = all_aliases(&scalar_fixture()).len();
    assert_eq!(count, 12);
    for keep in 0..count {
        let mut c = Control::default();
        let (input, dropped) = scalar_input(&mut c);
        let output = attach(input, Limits::default(), &mut c).unwrap();
        let mut aliases = all_aliases(&output);
        let alias = aliases.swap_remove(keep);
        drop(aliases);
        drop(output);
        assert!(!dropped.load(Ordering::Acquire));
        assert!(c.live() > 73);
        let zero = alias.slice_with_length(alias.len(), 0);
        drop(alias);
        assert!(!dropped.load(Ordering::Acquire));
        drop(zero);
        assert!(dropped.load(Ordering::Acquire));
        assert_eq!(c.live(), 0);
    }
    for column in 0..6 {
        let mut c = Control::default();
        let (input, dropped) = scalar_input(&mut c);
        let output = attach(input, Limits::default(), &mut c).unwrap();
        let cloned = output.column(column).clone();
        let sliced = cloned.slice(1, 1);
        let zero = cloned.slice(3, 0);
        drop(output);
        drop(cloned);
        drop(sliced);
        assert!(!dropped.load(Ordering::Acquire));
        let raw = zero.to_data().buffers()[0].clone();
        drop(zero);
        assert!(!dropped.load(Ordering::Acquire));
        drop(raw);
        assert!(dropped.load(Ordering::Acquire));
        assert_eq!(c.live(), 0);
    }
}

#[test]
fn each_scalar_pre_attach_zero_row_slice_retains_all_visible_empty_buffers() {
    for column in scalar_fixture().columns() {
        let input = batch(vec![column.slice(1, 0)]);
        let mut c = Control::default();
        let q = quote::<OriginalLease, _>(&input, Limits::default(), &mut c).unwrap();
        assert!(q.buffers > 0 && q.requested_bytes > 0);
        let (original, dropped) = lease(&mut c);
        let (output, allocation) = observe(usize::MAX, || {
            attach(Input::new(input, original), Limits::default(), &mut c).unwrap()
        });
        assert_eq!(output.num_rows(), 0);
        assert!(allocation.total <= q.requested_bytes);
        let mut aliases = all_aliases(&output);
        assert!(!aliases.is_empty());
        let alias = aliases.pop().unwrap();
        drop(aliases);
        drop(output);
        assert!(!dropped.load(Ordering::Acquire));
        drop(alias);
        assert!(dropped.load(Ordering::Acquire));
        assert_eq!(c.live(), 0);
    }
}

#[test]
fn scalar_quote_is_allocation_free_and_exact_requested_work_and_text_caps_hold() {
    let input = scalar_fixture();
    let mut c = Control::default();
    let (q, observed) = observe(usize::MAX, || {
        quote::<OriginalLease, _>(&input, Limits::default(), &mut c).unwrap()
    });
    assert_eq!(observed.ordinal, 0);
    assert_eq!(q.nodes, 6);
    assert_eq!(q.buffers, 12);
    let exact = Limits {
        requested_bytes: q.requested_bytes,
        work: q.charged_work,
        schema_bytes: q.schema_bytes,
        ..Limits::default()
    };
    let (original, dropped) = lease(&mut c);
    let construction_input = input.clone();
    let (output, observed) = observe(usize::MAX, || {
        attach(Input::new(construction_input, original), exact, &mut c).unwrap()
    });
    assert!(observed.total <= q.requested_bytes);
    assert!(observed.peak <= q.requested_bytes);
    assert_eq!(c.live(), 73 + q.requested_bytes as u64);
    println!(
        "SCALAR quote={} requested={} peak={} requests={} work={} text={}",
        q.requested_bytes,
        observed.total,
        observed.peak,
        observed.ordinal,
        q.charged_work,
        q.schema_bytes
    );
    drop(output);
    assert!(dropped.load(Ordering::Acquire));
    assert_eq!(c.live(), 0);
    for limit in [
        Limits {
            requested_bytes: q.requested_bytes - 1,
            ..exact
        },
        Limits {
            work: q.charged_work - 1,
            ..exact
        },
        Limits {
            schema_bytes: q.schema_bytes - 1,
            ..exact
        },
    ] {
        let (result, allocation) = observe(usize::MAX, || {
            quote::<OriginalLease, _>(&input, limit, &mut c)
        });
        assert!(matches!(result, Err(AliasError::Limit(_))));
        assert_eq!(allocation.ordinal, 0);
    }
    let (original, dropped) = lease(&mut c);
    let (result, observed) = observe(usize::MAX, || {
        attach(
            Input::new(input, original),
            Limits {
                requested_bytes: q.requested_bytes - 1,
                ..exact
            },
            &mut c,
        )
    });
    assert!(matches!(
        result,
        Err(AliasError::Limit("requested storage"))
    ));
    assert_eq!(observed.ordinal, 0);
    assert!(dropped.load(Ordering::Acquire));
    assert_eq!(c.live(), 0);
}

#[test]
fn every_scalar_construction_checkpoint_and_fallible_request_preserves_original_error() {
    let mut reference = Control::default();
    let (input, _) = scalar_input(&mut reference);
    let (output, observed) = observe(usize::MAX, || {
        attach(input, Limits::default(), &mut reference).unwrap()
    });
    drop(output);
    let checks = reference.state.lock().unwrap().checks;
    let fallible = observed.events[..observed.ordinal]
        .iter()
        .enumerate()
        .filter_map(|(ordinal, event)| event.fallible.then_some(ordinal))
        .collect::<Vec<_>>();
    assert!(checks > 50 && fallible.len() >= 6);
    for prefix in 0..checks {
        let mut c = Control::default();
        let (input, dropped) = scalar_input(&mut c);
        c.state.lock().unwrap().cancel_at = Some(prefix);
        let result = attach(input, Limits::default(), &mut c).unwrap_err();
        assert!(Arc::ptr_eq(
            &result.into_interrupted().unwrap().0,
            &c.identity
        ));
        assert!(dropped.load(Ordering::Acquire));
        assert_eq!(c.live(), 0);
    }
    for ordinal in &fallible {
        let mut c = Control::default();
        let (input, dropped) = scalar_input(&mut c);
        let (result, _) = observe(*ordinal, || attach(input, Limits::default(), &mut c));
        assert!(matches!(result, Err(AliasError::Allocation)));
        assert!(dropped.load(Ordering::Acquire));
        assert_eq!(c.live(), 0);
    }
    println!("SCALAR prefixes={checks} fallible={fallible:?}");
}

#[test]
fn timestamp_text_is_bounded_in_every_stored_schema_and_nested_datatype_occurrence() {
    fn nested(timezone: &str) -> RecordBatch {
        let dtype = || DataType::Timestamp(TimeUnit::Microsecond, Some(Arc::from(timezone)));
        let child = TimestampMicrosecondArray::from(vec![Some(7), None])
            .with_timezone(Arc::<str>::from(timezone));
        let structure = StructArray::new(
            vec![Arc::new(Field::new("t", dtype(), true))].into(),
            vec![Arc::new(child)],
            None,
        );
        let schema = Arc::new(Schema::new(vec![Field::new(
            "c0",
            DataType::Struct(vec![Arc::new(Field::new("t", dtype(), true))].into()),
            true,
        )]));
        RecordBatch::try_new(schema, vec![Arc::new(structure)]).unwrap()
    }
    let input = nested("原始/UTC");
    let mut c = Control::default();
    let (q, observed) = observe(usize::MAX, || {
        quote::<OriginalLease, _>(&input, Limits::default(), &mut c).unwrap()
    });
    assert_eq!(observed.ordinal, 0);
    // Root schema's nested declaration, stored parent declaration and actual
    // primitive child each retain/compare their independently represented text.
    assert_eq!(q.schema_bytes, 4 + 3 * "原始/UTC".len());
    assert_eq!(q.type_nodes, 5);
    for delta in [0, 1] {
        let limit = Limits {
            schema_bytes: q.schema_bytes - delta,
            ..Limits::default()
        };
        let (result, observed) = observe(usize::MAX, || {
            quote::<OriginalLease, _>(&input, limit, &mut c)
        });
        assert_eq!(result.is_ok(), delta == 0);
        assert_eq!(observed.ordinal, 0);
    }
    let oversized = nested(&"x".repeat(Limits::default().field_bytes + 1));
    let (result, observed) = observe(usize::MAX, || {
        quote::<OriginalLease, _>(&oversized, Limits::default(), &mut c)
    });
    assert!(matches!(result, Err(AliasError::Limit("field text"))));
    assert_eq!(observed.ordinal, 0);
    let (original, dropped) = lease(&mut c);
    let (output, observed) = observe(usize::MAX, || {
        attach(Input::new(input, original), Limits::default(), &mut c).unwrap()
    });
    assert!(observed.total <= q.requested_bytes);
    drop(output);
    assert!(dropped.load(Ordering::Acquire));
    assert_eq!(c.live(), 0);
}

#[test]
fn other_timestamp_units_and_decimal_profiles_still_refuse_before_construction() {
    for input in [
        batch(vec![Arc::new(TimestampNanosecondArray::from(vec![1, 2]))]),
        batch(vec![Arc::new(
            Decimal128Array::from(vec![1, 2])
                .with_precision_and_scale(10, 4)
                .unwrap(),
        )]),
        batch(vec![Arc::new(
            Decimal128Array::from(vec![1, 2])
                .with_precision_and_scale(11, 5)
                .unwrap(),
        )]),
    ] {
        let mut c = Control::default();
        let (result, observed) = observe(usize::MAX, || {
            quote::<OriginalLease, _>(&input, Limits::default(), &mut c)
        });
        assert!(matches!(result, Err(AliasError::Unsupported(_))));
        assert_eq!(observed.ordinal, 0);
        let (original, dropped) = lease(&mut c);
        let (result, observed) = observe(usize::MAX, || {
            attach(Input::new(input, original), Limits::default(), &mut c)
        });
        assert!(matches!(result, Err(AliasError::Unsupported(_))));
        assert_eq!(observed.ordinal, 0);
        assert!(dropped.load(Ordering::Acquire));
        assert_eq!(c.live(), 0);
    }
}

#[test]
fn fresh_empty_and_all_null_scalar_arrays_keep_the_same_buffer_ownership_rule() {
    for datatype in [
        DataType::Float32,
        DataType::Float64,
        DataType::Date32,
        DataType::Timestamp(TimeUnit::Microsecond, None),
        DataType::Timestamp(TimeUnit::Microsecond, Some(Arc::from("UTC"))),
        DataType::Decimal128(10, 5),
    ] {
        for rows in [0, 3] {
            let array = arrow_array::new_null_array(&datatype, rows);
            let input = batch(vec![array]);
            let mut c = Control::default();
            let q = quote::<OriginalLease, _>(&input, Limits::default(), &mut c).unwrap();
            assert!(q.buffers > 0 && q.requested_bytes > 0);
            let (original, dropped) = lease(&mut c);
            let (output, observed) = observe(usize::MAX, || {
                attach(Input::new(input, original), Limits::default(), &mut c).unwrap()
            });
            assert!(observed.total <= q.requested_bytes);
            assert_eq!(output.column(0).null_count(), rows);
            assert_eq!(output.column(0).data_type(), &datatype);
            let mut aliases = all_aliases(&output);
            let raw = aliases.pop().unwrap();
            drop(aliases);
            drop(output);
            assert!(!dropped.load(Ordering::Acquire));
            drop(raw);
            assert!(dropped.load(Ordering::Acquire));
            assert_eq!(c.live(), 0);
        }
    }
}
