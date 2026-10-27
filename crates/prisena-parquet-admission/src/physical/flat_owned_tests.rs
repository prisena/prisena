//! Unit tests of the explicit range mode with the existing real checked reader.
use super::*;
use arrow_array::{Array, BinaryArray, BooleanArray, Float64Array, Int32Array, StringArray};
use arrow_schema::{DataType, Field, Schema};
use parquet::arrow::ArrowWriter;

fn many_source() -> Source {
    let first = (0..8192).collect::<Vec<i64>>();
    let second = (8192..16384).collect::<Vec<i64>>();
    Source::whole(writer_fixture(&[&first, &second], false, true).0)
}

#[test]
fn all_batches_from_two_actual_groups_share_two_prior_debits_through_last_raw_alias() {
    let mut control = Control::default();
    let (prepared, dropped) = prepared(many_source(), RangeLimits::bounded_columns(), &mut control);
    let mut reader = prepared
        .reader_flat_owned(&[0], 256, control.clone())
        .unwrap();
    let caller_bytes =
        64 * size_of::<RangePhysicalBatch<Source, Permit, Permit, SourceOwner>>() as u64;
    let caller = control.reserve(caller_bytes).unwrap();
    let mut retained = Vec::with_capacity(64);
    let mut next = 0;
    for item in reader.by_ref() {
        let batch = item.unwrap();
        assert_eq!(batch.first_physical_row(), next);
        assert_eq!(batch.batch().num_rows(), 256);
        assert_eq!(
            values(batch.batch()),
            (next as i64..next as i64 + 256).collect::<Vec<_>>()
        );
        next += 256;
        retained.push(batch);
    }
    assert_eq!(next, 16384);
    assert_eq!(retained.len(), 64);
    assert!(reader.is_complete());
    assert!(
        reader.stats().peak_working_bytes_upper_bound
            <= PhysicalLimits::default().max_working_bytes
    );
    assert!(control.0.lock().unwrap().peak < PhysicalLimits::default().max_working_bytes);
    let last = retained.pop().unwrap();
    let (batch, position, lease) = last.into_parts();
    assert_eq!(position, 16128);
    let alias = batch
        .column(0)
        .as_any()
        .downcast_ref::<Int64Array>()
        .unwrap()
        .values()
        .inner()
        .slice(8);
    drop(batch);
    drop(retained);
    drop(caller);
    drop(reader);
    drop(prepared);
    assert!(!dropped.load(Ordering::Acquire));
    assert!(control.held() > 0);
    // The public handoff still requires the caller to hold its covering lease.
    // Buffer precedes lease in tuple drop order; no bare alias is unaccounted.
    drop((alias, lease));
    assert!(dropped.load(Ordering::Acquire));
    assert_eq!(control.held(), 0);
}

type Trace = Arc<Mutex<Vec<u64>>>;
type FirstResult = (Control, Trace, bool, usize);

#[derive(Clone)]
struct Traced {
    inner: Control,
    trace: Trace,
    cutoff: Option<(usize, u64)>,
}
impl PhysicalControl for Traced {
    type Error = &'static str;
    type Permit = Permit;
    fn checkpoint(&mut self) -> std::result::Result<(), Self::Error> {
        self.inner.checkpoint()
    }
    fn reserve(&mut self, bytes: u64) -> std::result::Result<Permit, Self::Error> {
        let mut trace = self.trace.lock().unwrap();
        let ordinal = trace.len();
        trace.push(bytes);
        if self
            .cutoff
            .is_some_and(|(at, limit)| at == ordinal && bytes > limit)
        {
            return Err("original exact output allowance");
        }
        drop(trace);
        self.inner.reserve(bytes)
    }
}
fn traced_first(cutoff: Option<(usize, u64)>) -> FirstResult {
    let source = many_source();
    let inner = Control::default();
    let trace = Arc::new(Mutex::new(Vec::with_capacity(4096)));
    let mut control = Traced {
        inner: inner.clone(),
        trace: trace.clone(),
        cutoff,
    };
    let source_owner = control.reserve(source.stored_bytes() as u64).unwrap();
    let range = prepare_ranges(
        source,
        source_owner,
        RangeLimits::bounded_columns(),
        &mut control,
    )
    .unwrap();
    let mut reader = range.reader_flat_owned(&[0], 256, control).unwrap();
    let before = arrow_batch_handoffs();
    let success = match reader.next().unwrap() {
        Ok(batch) => {
            assert_eq!(batch.batch().num_rows(), 256);
            drop(batch);
            true
        }
        Err(PhysicalError::Interrupted("original exact output allowance")) => false,
        Err(error) => panic!("unexpected first output failure: {error:?}"),
    };
    let handoffs = arrow_batch_handoffs() - before;
    drop(reader);
    drop(range);
    assert_eq!(inner.held(), 0);
    (inner, trace, success, handoffs)
}

#[test]
fn exact_original_group_output_reservation_succeeds_and_one_less_refuses_before_arrow_next() {
    let (_, baseline, success, handoffs) = traced_first(None);
    assert!(success);
    assert_eq!(handoffs, 1);
    // The aggregate is the last reserve before the first next(): copying
    // never acquires late capacity. Replay the identical real call path.
    let baseline = baseline.lock().unwrap();
    let ordinal = baseline.len() - 1;
    let quote = baseline[ordinal];
    drop(baseline);
    assert!(quote > 0);
    let (_, _, success, handoffs) = traced_first(Some((ordinal, quote)));
    assert!(success);
    assert_eq!(handoffs, 1);
    let (_, _, success, handoffs) = traced_first(Some((ordinal, quote - 1)));
    assert!(!success);
    assert_eq!(handoffs, 0);
}

fn all_scalar_source() -> (Source, RecordBatch) {
    let schema = Arc::new(Schema::new(vec![
        Field::new("flag", DataType::Boolean, true),
        Field::new("small", DataType::Int32, true),
        Field::new("large", DataType::Int64, true),
        Field::new("text", DataType::Utf8, true),
        Field::new("bytes", DataType::Binary, true),
    ]));
    let text = "☃".repeat(21_845);
    let binary = vec![0xa5; 65_536];
    let expected = RecordBatch::try_new(
        schema.clone(),
        vec![
            Arc::new(BooleanArray::from(vec![Some(true), None, Some(false)])),
            Arc::new(Int32Array::from(vec![Some(-7), None, Some(9)])),
            Arc::new(Int64Array::from(vec![Some(i64::MIN), None, Some(i64::MAX)])),
            Arc::new(StringArray::from(vec![Some(""), None, Some(text.as_str())])),
            Arc::new(BinaryArray::from(vec![
                Some(&b"\0x"[..]),
                None,
                Some(binary.as_slice()),
            ])),
        ],
    )
    .unwrap();
    let mut bytes = Vec::new();
    let properties = WriterProperties::builder()
        .set_dictionary_enabled(true)
        .set_statistics_enabled(EnabledStatistics::None)
        .build();
    let mut writer = ArrowWriter::try_new(&mut bytes, schema, Some(properties)).unwrap();
    writer.write(&expected).unwrap();
    writer.close().unwrap();
    (Source::whole(bytes.into()), expected)
}

#[test]
fn copied_nullable_five_scalars_preserve_empty_null_and_wide_values() {
    let (source, expected) = all_scalar_source();
    let mut control = Control::default();
    let (range, _) = prepared(source, RangeLimits::bounded_columns(), &mut control);
    let mut reader = range
        .reader_flat_owned(&[0, 1, 2, 3, 4], 2, control.clone())
        .unwrap();
    let mut at = 0;
    for item in reader.by_ref() {
        let item = item.unwrap();
        let batch = item.batch();
        for column in 0..5 {
            assert_eq!(
                batch.column(column).to_data(),
                expected
                    .column(column)
                    .slice(at, batch.num_rows())
                    .to_data()
            );
        }
        at += batch.num_rows();
    }
    assert_eq!(at, 3);
    assert!(reader.is_complete());
    drop(reader);
    drop(range);
    assert_eq!(control.held(), 0);
}

#[test]
fn later_group_error_and_copy_cancellation_keep_prior_output_paid_until_its_last_drop() {
    for cancel in [false, true] {
        let (bytes, _) = writer_fixture(&[&[1, 2, 3], &[4, 5, 6]], false, false);
        let mut control = Control::default();
        let (range, dropped) = prepared(
            Source::whole(bytes),
            RangeLimits::bounded_columns(),
            &mut control,
        );
        let mut reader = range.reader_flat_owned(&[0], 1, control.clone()).unwrap();
        let first = reader.next().unwrap().unwrap();
        if cancel {
            let at = control.checks();
            control.0.lock().unwrap().cancel_at = Some(at);
        } else {
            control.0.lock().unwrap().fail_next_reservation = true;
        }
        let error = loop {
            match reader.next() {
                Some(Ok(batch)) => drop(batch),
                Some(Err(error)) => break error,
                None => panic!("original failure must end this attempt"),
            }
        };
        assert!(matches!(error, PhysicalError::Interrupted(_)));
        assert!(!reader.is_complete());
        assert!(reader.next().is_none());
        drop(reader);
        drop(range);
        assert!(!dropped.load(Ordering::Acquire));
        assert_eq!(values(first.batch()), vec![1]);
        assert!(control.held() > 0);
        drop(first);
        assert!(dropped.load(Ordering::Acquire));
        assert_eq!(control.held(), 0);
    }
}

#[test]
fn independent_allocator_peak_is_covered_while_flat_outputs_from_both_groups_remain_live() {
    let source = many_source();
    let outside_source = source.clone();
    let mut control = Control::default();
    assert_eq!(control.held(), 0);
    let original_source = control.reserve(source.stored_bytes() as u64).unwrap();
    let ((), allocations) = crate::adversarial::count_allocations(|| {
        let range = prepare_ranges(
            source,
            original_source,
            RangeLimits::bounded_columns(),
            &mut control,
        )
        .unwrap();
        let mut reader = range.reader_flat_owned(&[0], 256, control.clone()).unwrap();
        let caller = control
            .reserve((64 * size_of::<RangePhysicalBatch<Source, Permit, Permit, Permit>>()) as u64)
            .unwrap();
        let mut retained = Vec::with_capacity(64);
        for batch in reader.by_ref() {
            retained.push(batch.unwrap());
        }
        assert_eq!(retained.len(), 64);
        assert!(reader.is_complete());
        drop(reader);
        drop(range);
        assert!(control.held() > 0);
        drop(retained);
        drop(caller);
        assert_eq!(control.held(), 0);
    });
    let peak = control.0.lock().unwrap().peak;
    assert!(allocations.calls > 0);
    assert!(
        allocations.peak_requested_bytes as u64 <= peak,
        "allocator {allocations:?}; original peak {peak}"
    );
    assert_eq!(allocations.live_requested_bytes, 0, "{allocations:?}");
    assert_eq!(
        allocations.unmatched_deallocation_bytes, 0,
        "{allocations:?}"
    );
    assert!(!outside_source.trace().is_empty());
}

#[test]
fn every_observed_flat_copy_checkpoint_preserves_the_original_stop_and_releases_its_debits() {
    let (source, _) = all_scalar_source();
    let bytes = source.segments[0].1.clone();
    let mut baseline = Control::default();
    let (range, _) = prepared(
        Source::whole(bytes.clone()),
        RangeLimits::bounded_columns(),
        &mut baseline,
    );
    let mut reader = range
        .reader_flat_owned(&[0, 1, 2, 3, 4], 2, baseline.clone())
        .unwrap();
    let first = baseline.checks();
    for batch in reader.by_ref() {
        drop(batch.unwrap());
    }
    assert!(reader.is_complete());
    let end = baseline.checks();
    drop(reader);
    drop(range);
    assert_eq!(baseline.held(), 0);
    for ordinal in first..end {
        let mut control = Control::default();
        let (range, _) = prepared(
            Source::whole(bytes.clone()),
            RangeLimits::bounded_columns(),
            &mut control,
        );
        let mut reader = range
            .reader_flat_owned(&[0, 1, 2, 3, 4], 2, control.clone())
            .unwrap();
        control.0.lock().unwrap().cancel_at = Some(ordinal);
        let error = loop {
            match reader.next() {
                Some(Ok(batch)) => drop(batch),
                Some(Err(error)) => break error,
                None => panic!("checkpoint {ordinal} must stop this read"),
            }
        };
        assert_eq!(
            error.into_interrupted(),
            Some("original range checkpoint"),
            "checkpoint {ordinal}"
        );
        assert!(!reader.is_complete());
        assert!(reader.next().is_none());
        drop(reader);
        drop(range);
        assert_eq!(control.held(), 0, "checkpoint {ordinal}");
    }
}

#[test]
fn nested_scalar_projection_is_explicitly_refused_before_arrow_construction() {
    let schema = Arc::new(
        parse_message_type("message fixture { REQUIRED group nested { REQUIRED INT64 value; } }")
            .unwrap(),
    );
    let props = Arc::new(
        WriterProperties::builder()
            .set_dictionary_enabled(false)
            .build(),
    );
    let mut bytes = Vec::new();
    let mut writer = SerializedFileWriter::new(&mut bytes, schema, props).unwrap();
    let mut group = writer.next_row_group().unwrap();
    let mut column = group.next_column().unwrap().unwrap();
    column
        .typed::<Int64Type>()
        .write_batch(&[1, 2], None, None)
        .unwrap();
    column.close().unwrap();
    group.close().unwrap();
    writer.close().unwrap();
    let mut control = Control::default();
    let (range, _) = prepared(
        Source::whole(bytes.into()),
        RangeLimits::bounded_columns(),
        &mut control,
    );
    let before = arrow_handoffs();
    assert!(matches!(
        range.reader_flat_owned(&[0], 2, control.clone()),
        Err(PhysicalError::Unsupported("flat-owned-root-fields"))
    ));
    assert_eq!(arrow_handoffs(), before);
    drop(range);
    assert_eq!(control.held(), 0);
}

#[test]
fn independent_allocator_peak_covers_nullable_boolean_integer_and_maximum_binary_copies() {
    let (source, expected) = all_scalar_source();
    let outside_source = source.clone();
    let mut control = Control::default();
    assert_eq!(control.held(), 0);
    let original_source = control.reserve(source.stored_bytes() as u64).unwrap();
    let ((), allocations) = crate::adversarial::count_allocations(|| {
        let range = prepare_ranges(
            source,
            original_source,
            RangeLimits::bounded_columns(),
            &mut control,
        )
        .unwrap();
        let mut reader = range
            .reader_flat_owned(&[0, 1, 2, 3, 4], 2, control.clone())
            .unwrap();
        let caller = control
            .reserve((2 * size_of::<RangePhysicalBatch<Source, Permit, Permit, Permit>>()) as u64)
            .unwrap();
        let mut retained = Vec::with_capacity(2);
        for batch in reader.by_ref() {
            retained.push(batch.unwrap());
        }
        assert_eq!(retained.len(), 2);
        assert!(reader.is_complete());
        drop(reader);
        drop(range);
        assert!(control.held() > 0);
        drop(retained);
        drop(caller);
        assert_eq!(control.held(), 0);
    });
    let peak = control.0.lock().unwrap().peak;
    assert!(allocations.calls > 0);
    assert!(
        allocations.peak_requested_bytes as u64 <= peak,
        "allocator {allocations:?}; original peak {peak}"
    );
    assert_eq!(allocations.live_requested_bytes, 0, "{allocations:?}");
    assert_eq!(
        allocations.unmatched_deallocation_bytes, 0,
        "{allocations:?}"
    );
    assert!(!outside_source.trace().is_empty());
    assert_eq!(expected.num_rows(), 3);
}

// Two real groups of seven rows force four copied batches per group at B=2.
// Every group repeats nullable/empty/wide byte data; no footer statistic supplies
// the independently known expected values or expanded payload total.
fn nullable_variable_groups() -> (Source, RecordBatch) {
    let schema = Arc::new(Schema::new(vec![
        Field::new("flag", DataType::Boolean, true),
        Field::new("small", DataType::Int32, true),
        Field::new("large", DataType::Int64, true),
        Field::new("text", DataType::Utf8, true),
        Field::new("bytes", DataType::Binary, true),
    ]));
    let wide_text = "☃".repeat(21_845);
    let wide_binary = vec![0xa5; 65_536];
    let text = |at: usize| match at % 7 {
        0 | 5 => Some(""),
        1 | 4 => None,
        2 => Some(wide_text.as_str()),
        3 => Some("mid"),
        _ => Some("尾"),
    };
    let binary = |at: usize| match at % 7 {
        0 | 5 => Some(&b""[..]),
        1 | 4 => None,
        2 => Some(wide_binary.as_slice()),
        3 => Some(&b"\0\x7f\xff"[..]),
        _ => Some(&b"\xff"[..]),
    };
    let expected = RecordBatch::try_new(
        schema.clone(),
        vec![
            Arc::new(BooleanArray::from_iter(
                (0..14).map(|at| (!matches!(at % 7, 1 | 4)).then_some(at % 2 == 0)),
            )),
            Arc::new(Int32Array::from_iter(
                (0..14).map(|at| (!matches!(at % 7, 1 | 4)).then_some(i32::MAX - at)),
            )),
            Arc::new(Int64Array::from_iter((0..14).map(|at| {
                (!matches!(at % 7, 1 | 4)).then_some(i64::MIN + i64::from(at))
            }))),
            Arc::new(StringArray::from_iter((0..14).map(text))),
            Arc::new(BinaryArray::from_iter((0..14).map(binary))),
        ],
    )
    .unwrap();
    let mut bytes = Vec::new();
    let properties = WriterProperties::builder()
        .set_writer_version(WriterVersion::PARQUET_1_0)
        .set_dictionary_enabled(true)
        .set_statistics_enabled(EnabledStatistics::None)
        .set_max_row_group_row_count(Some(7))
        .build();
    let mut writer = ArrowWriter::try_new(&mut bytes, schema, Some(properties)).unwrap();
    writer.write(&expected).unwrap();
    writer.close().unwrap();
    (Source::whole(bytes.into()), expected)
}

#[test]
fn nullable_variable_width_outputs_share_aggregate_e_across_eight_batches_and_two_real_groups() {
    let (source, expected) = nullable_variable_groups();
    let expected_expanded = expected
        .column(3)
        .as_any()
        .downcast_ref::<StringArray>()
        .unwrap()
        .iter()
        .flatten()
        .map(str::len)
        .sum::<usize>()
        + expected
            .column(4)
            .as_any()
            .downcast_ref::<BinaryArray>()
            .unwrap()
            .iter()
            .flatten()
            .map(<[u8]>::len)
            .sum::<usize>();
    assert_eq!(expected_expanded, 262_162);
    let mut control = Control::default();
    let (range, dropped) = prepared(source, RangeLimits::bounded_columns(), &mut control);
    assert_eq!(range.inner.metadata.num_row_groups(), 2);
    assert!(
        range
            .inner
            .metadata
            .row_groups()
            .iter()
            .all(|group| group.num_rows() == 7)
    );
    let mut reader = range
        .reader_flat_owned(&[0, 1, 2, 3, 4], 2, control.clone())
        .unwrap();
    let caller = control
        .reserve((8 * size_of::<RangePhysicalBatch<Source, Permit, Permit, SourceOwner>>()) as u64)
        .unwrap();
    let mut retained = Vec::with_capacity(8);
    let mut row = 0;
    for item in reader.by_ref() {
        let item = item.unwrap();
        assert_eq!(item.first_physical_row(), row as u64);
        let batch = item.batch();
        for column in 0..5 {
            assert_eq!(
                batch.column(column).to_data(),
                expected
                    .column(column)
                    .slice(row, batch.num_rows())
                    .to_data()
            );
        }
        row += batch.num_rows();
        retained.push(item);
    }
    assert_eq!(row, 14);
    assert_eq!(retained.len(), 8);
    assert!(reader.is_complete());
    assert_eq!(
        reader.stats().expanded_binary_bytes,
        expected_expanded as u64
    );
    assert!(
        reader.stats().peak_working_bytes_upper_bound
            <= PhysicalLimits::default().max_working_bytes
    );
    // A middle batch retains an actual wide payload; the whole group debit
    // survives all other batches and the original reader/prepared owner.
    let (batch, position, lease) = retained.swap_remove(1).into_parts();
    assert_eq!(position, 2);
    let binary = batch
        .column(4)
        .as_any()
        .downcast_ref::<BinaryArray>()
        .unwrap();
    let alias = binary.values().clone();
    assert_eq!(alias.len(), 65_539);
    drop(batch);
    drop(retained);
    drop(caller);
    drop(reader);
    drop(range);
    assert!(!dropped.load(Ordering::Acquire));
    assert!(control.held() > 0);
    drop((alias, lease));
    assert!(dropped.load(Ordering::Acquire));
    assert_eq!(control.held(), 0);
}

// Allocation-component diagnostic over pre-existing bounded Arrow fixtures.
// This independently counts the published no-pool59.3 constructor requests;
// it does not call group_copy_bytes or include scan/decoder/schema envelopes.
fn independent_copy_only_bytes(inputs: &[RecordBatch]) -> usize {
    use std::alloc::Layout;
    use std::mem::size_of_val;
    use std::sync::atomic::AtomicUsize;
    let arc = |body: Layout| {
        Layout::new::<[AtomicUsize; 2]>()
            .extend(body)
            .unwrap()
            .0
            .pad_to_align()
            .size()
    };
    // arrow-buffer59.3 bytes.rs: pointer +len +Deallocation(3words).
    // alloc/mod.rs::test_size_of_deallocation independently fixes that enum.
    // This diagnostic deliberately expects the selected no-pool cohort.
    let buffer_header = arc(Layout::new::<[usize; 5]>());
    let first_data = inputs[0].column(0).to_data();
    let public_buffer_size = size_of_val(&first_data.buffers()[0]);
    let rounded_bitmap = |rows: usize| rows.div_ceil(8).div_ceil(64) * 64;
    let mut bytes = 0usize;
    for batch in inputs {
        bytes += batch.num_columns() * size_of::<arrow_array::ArrayRef>();
        for column in batch.columns() {
            let nullable = column.null_count() != 0;
            if nullable {
                bytes += rounded_bitmap(column.len());
            }
            let (body, data_buffers, payload, reset) = match column.data_type() {
                DataType::Boolean => (
                    Layout::new::<BooleanArray>(),
                    1,
                    rounded_bitmap(column.len()),
                    0,
                ),
                DataType::Int32 => (
                    Layout::new::<Int32Array>(),
                    1,
                    column.len() * size_of::<i32>(),
                    0,
                ),
                DataType::Int64 => (
                    Layout::new::<Int64Array>(),
                    1,
                    column.len() * size_of::<i64>(),
                    0,
                ),
                DataType::Float64 => (
                    Layout::new::<Float64Array>(),
                    1,
                    column.len() * size_of::<f64>(),
                    0,
                ),
                DataType::Utf8 => {
                    let array = column.as_any().downcast_ref::<StringArray>().unwrap();
                    (
                        Layout::new::<StringArray>(),
                        2,
                        (array.len() + 1) * size_of::<i32>()
                            + array.iter().flatten().map(str::len).sum::<usize>(),
                        4 * size_of::<i32>(),
                    )
                }
                DataType::Binary => {
                    let array = column.as_any().downcast_ref::<BinaryArray>().unwrap();
                    (
                        Layout::new::<BinaryArray>(),
                        2,
                        (array.len() + 1) * size_of::<i32>()
                            + array.iter().flatten().map(<[u8]>::len).sum::<usize>(),
                        4 * size_of::<i32>(),
                    )
                }
                _ => panic!("only the independently constructed admitted scalar kinds"),
            };
            // All transient ArrayData buffer Vecs use the published std
            // minimum four slots. Count them per constructor, including the
            // byte-builder offset reset; no unknown allocator margin is added.
            bytes += arc(body)
                + (data_buffers + usize::from(nullable)) * buffer_header
                + payload
                + 4 * public_buffer_size
                + reset;
        }
    }
    bytes
}

#[test]
fn isolated_copy_batch_requests_fit_independent_copy_only_components_without_decoder_slack() {
    let (_, expected) = nullable_variable_groups();
    let mut inputs = Vec::with_capacity(8);
    for group in 0..2 {
        let mut row = group * 7;
        let end = row + 7;
        while row < end {
            let rows = (end - row).min(2);
            inputs.push(expected.slice(row, rows));
            row += rows;
        }
    }
    assert_eq!(inputs.len(), 8);
    let copy_only = independent_copy_only_bytes(&inputs);
    // Input schema/arrays and caller containers are pre-existing and stay
    // alive beyond the epoch. The allowance contains copies only: no S+A,
    // original source, metadata preparation, decoder or generic group quote.
    let mut outputs = Vec::with_capacity(inputs.len());
    let mut control = Control::default();
    assert_eq!(control.held(), 0);
    let permit = control.reserve(copy_only as u64).unwrap();
    let ((), allocations) = crate::adversarial::count_allocations(|| {
        for input in &inputs {
            outputs.push(crate::physical::flat_owned::copy_batch(input, &mut control).unwrap());
        }
        assert_eq!(outputs.len(), 8);
        outputs.clear();
    });
    assert!(allocations.calls > 0);
    assert!(
        allocations.peak_requested_bytes <= copy_only,
        "copy-only constructor allocation {allocations:?}; independent components {copy_only}; expected no-pool59.3 cohort"
    );
    assert_eq!(allocations.live_requested_bytes, 0, "{allocations:?}");
    assert_eq!(
        allocations.unmatched_deallocation_bytes, 0,
        "{allocations:?}"
    );
    // Semantic checks keep the same original allowance while running outside
    // the allocation epoch; no unreserved second constructor is introduced.
    // Semantic checks are outside the allocation epoch and are not assigned
    // to the copy component. Reconstruct once through the actual copier.
    for input in &inputs {
        let output = crate::physical::flat_owned::copy_batch(input, &mut control).unwrap();
        assert_eq!(output, *input);
    }
    drop(permit);
    assert_eq!(control.held(), 0);
}

fn double_value(row: usize) -> Option<f64> {
    match row % 10 {
        0 => Some(f64::from_bits(0x7ff8_1234_5678_9abc)),
        1 => Some(f64::INFINITY),
        2 => Some(f64::NEG_INFINITY),
        3 => Some(-0.0),
        4 => Some(0.0),
        5 => None,
        6 => Some(f64::MIN_POSITIVE),
        7 => Some(f64::from_bits(1)),
        8 => Some(-123.125),
        _ => Some(row as f64 / 8.0),
    }
}
fn double_source(dictionary: bool) -> (Source, RecordBatch) {
    use parquet::arrow::arrow_writer::ArrowWriterOptions;
    let schema = Arc::new(Schema::new(vec![Field::new(
        "double",
        DataType::Float64,
        true,
    )]));
    let batch = RecordBatch::try_new(
        schema.clone(),
        vec![Arc::new(Float64Array::from_iter(
            (0..1025).map(double_value),
        ))],
    )
    .unwrap();
    let properties = WriterProperties::builder()
        .set_compression(if dictionary {
            Compression::SNAPPY
        } else {
            Compression::UNCOMPRESSED
        })
        .set_dictionary_enabled(dictionary)
        .set_encoding(Encoding::PLAIN)
        .set_statistics_enabled(EnabledStatistics::None)
        .build();
    let options = ArrowWriterOptions::new()
        .with_properties(properties)
        .with_skip_arrow_metadata(true);
    let mut bytes = Vec::new();
    let mut writer = ArrowWriter::try_new_with_options(&mut bytes, schema, options).unwrap();
    for (start, length) in [(0, 513), (513, 512)] {
        writer.write(&batch.slice(start, length)).unwrap();
        writer.flush().unwrap();
    }
    writer.close().unwrap();
    (Source::whole(bytes.into()), batch)
}
fn assert_double_bits(batch: &RecordBatch, expected: &RecordBatch, at: usize) {
    let actual = batch
        .column(0)
        .as_any()
        .downcast_ref::<Float64Array>()
        .unwrap();
    let expected = expected
        .column(0)
        .as_any()
        .downcast_ref::<Float64Array>()
        .unwrap();
    for row in 0..actual.len() {
        assert_eq!(actual.is_null(row), expected.is_null(at + row));
        if !actual.is_null(row) {
            assert_eq!(
                actual.value(row).to_bits(),
                expected.value(at + row).to_bits()
            );
        }
    }
}
#[test]
fn explicit_double_real_pages_preserve_bits_nulls_groups_and_multiple_batches() {
    for dictionary in [false, true] {
        let (source, expected) = double_source(dictionary);
        let mut control = Control::default();
        let (range, dropped) = prepared(source, RangeLimits::bounded_columns(), &mut control);
        // Old generic paths refuse DOUBLE before Arrow or row iteration.
        let before = arrow_batch_handoffs();
        assert!(matches!(
            range.reader(&[0], 128, control.clone()),
            Err(PhysicalError::Unsupported("selected-scalar-type"))
        ));
        assert!(matches!(
            range.schema_only(&mut control),
            Err(PhysicalError::Unsupported("selected-scalar-type"))
        ));
        assert_eq!(arrow_batch_handoffs(), before);
        let mut reader = range.reader_flat_owned(&[0], 128, control.clone()).unwrap();
        let mut at = 0;
        let mut batches = 0;
        let mut last = None;
        for item in reader.by_ref() {
            let item = item.unwrap();
            assert_eq!(item.first_physical_row(), at as u64);
            assert_double_bits(item.batch(), &expected, at);
            at += item.batch().num_rows();
            batches += 1;
            last = Some(item);
        }
        assert_eq!((at, batches), (1025, 9));
        assert_eq!(reader.stats().row_groups, 2);
        assert!(reader.is_complete());
        let (batch, _, lease) = last.unwrap().into_parts();
        let sliced = batch.column(0).slice(0, 1);
        let alias = sliced
            .as_any()
            .downcast_ref::<Float64Array>()
            .unwrap()
            .values()
            .inner()
            .clone();
        drop(sliced);
        drop(batch);
        drop(reader);
        drop(range);
        assert!(!dropped.load(Ordering::Acquire));
        assert!(control.held() > 0);
        drop((alias, lease));
        assert!(dropped.load(Ordering::Acquire));
        assert_eq!(control.held(), 0);
    }
}
#[test]
fn explicit_double_schema_profile_is_private_and_source_bound() {
    let (source, _) = double_source(false);
    let mut control = Control::default();
    let (range, _) = prepared(source, RangeLimits::bounded_columns(), &mut control);
    let schema = range.schema_only_flat_owned(&mut control).unwrap();
    assert!(matches!(
        range.reader_with_schema(schema.clone(), &[0], 128, control.clone()),
        Err(PhysicalError::Invalid("schema-only scalar profile"))
    ));
    let (other_source, _) = double_source(false);
    let (other, _) = prepared(other_source, RangeLimits::bounded_columns(), &mut control);
    assert!(matches!(
        other.reader_with_schema_flat_owned(schema.clone(), &[0], 128, control.clone()),
        Err(PhysicalError::Invalid("schema-only prepared identity"))
    ));
    let mut reader = range
        .reader_with_schema_flat_owned(schema.clone(), &[0], 128, control.clone())
        .unwrap();
    assert!(reader.next().unwrap().is_ok());
    drop(reader);
    drop(other);
    drop(schema);
    drop(range);
    assert_eq!(control.held(), 0);
    // A legacy schema for otherwise-compatible types is not an explicit token.
    let mut control = Control::default();
    let (range, _) = prepared(many_source(), RangeLimits::bounded_columns(), &mut control);
    let schema = range.schema_only(&mut control).unwrap();
    assert!(matches!(
        range.reader_with_schema_flat_owned(schema, &[0], 128, control.clone()),
        Err(PhysicalError::Invalid("schema-only scalar profile"))
    ));
    drop(range);
    assert_eq!(control.held(), 0);
}
#[test]
fn explicit_double_copy_components_cover_actual_requests_for_nonzero_offset_slices() {
    let (_, expected) = double_source(false);
    let inputs = [
        expected.slice(1, 127),
        expected.slice(128, 256),
        expected.slice(1020, 5),
    ];
    let independent = independent_copy_only_bytes(&inputs);
    let mut control = Control::default();
    let permit = control.reserve(independent as u64).unwrap();
    let mut outputs = Vec::with_capacity(inputs.len());
    let ((), allocations) = crate::adversarial::count_allocations(|| {
        for input in &inputs {
            outputs.push(crate::physical::flat_owned::copy_batch(input, &mut control).unwrap());
        }
        outputs.clear();
    });
    assert!(allocations.calls > 0);
    assert!(
        allocations.peak_requested_bytes <= independent,
        "{allocations:?}; {independent}"
    );
    assert_eq!(allocations.live_requested_bytes, 0, "{allocations:?}");
    assert_eq!(
        allocations.unmatched_deallocation_bytes, 0,
        "{allocations:?}"
    );
    for input in &inputs {
        let output = crate::physical::flat_owned::copy_batch(input, &mut control).unwrap();
        assert_double_bits(&output, input, 0);
    }
    drop(permit);
    assert_eq!(control.held(), 0);
}
#[test]
fn explicit_double_exact_group_quote_and_one_less_refuse_before_arrow_next() {
    fn first(cutoff: Option<(usize, u64)>) -> (Trace, bool, usize) {
        let (source, _) = double_source(true);
        let inner = Control::default();
        let trace = Arc::new(Mutex::new(Vec::with_capacity(4096)));
        let mut control = Traced {
            inner: inner.clone(),
            trace: trace.clone(),
            cutoff,
        };
        let owner = control.reserve(source.stored_bytes() as u64).unwrap();
        let range =
            prepare_ranges(source, owner, RangeLimits::bounded_columns(), &mut control).unwrap();
        let mut reader = range.reader_flat_owned(&[0], 128, control).unwrap();
        let before = arrow_batch_handoffs();
        let success = match reader.next().unwrap() {
            Ok(batch) => {
                drop(batch);
                true
            }
            Err(PhysicalError::Interrupted("original exact output allowance")) => false,
            Err(error) => panic!("unexpected DOUBLE output failure: {error:?}"),
        };
        let handoffs = arrow_batch_handoffs() - before;
        drop(reader);
        drop(range);
        assert_eq!(inner.held(), 0);
        (trace, success, handoffs)
    }
    let (trace, success, handoffs) = first(None);
    assert!(success);
    assert_eq!(handoffs, 1);
    let trace = trace.lock().unwrap();
    let ordinal = trace.len() - 1;
    let quote = trace[ordinal];
    drop(trace);
    assert!(quote > 0);
    let (_, success, handoffs) = first(Some((ordinal, quote)));
    assert!(success);
    assert_eq!(handoffs, 1);
    let (_, success, handoffs) = first(Some((ordinal, quote - 1)));
    assert!(!success);
    assert_eq!(handoffs, 0);
}

#[test]
fn explicit_double_schema_quote_covers_constructor_and_one_less_refuses_without_allocation() {
    for short in [false, true] {
        let (source, _) = double_source(false);
        let mut control = Control::default();
        let (range, _) = prepared(source, RangeLimits::bounded_columns(), &mut control);
        let base = control.held();
        let quote = range.schema_only_flat_owned_bytes(&mut control).unwrap();
        control.0.lock().unwrap().limit = Some(base + quote - u64::from(short));
        let (result, allocations) =
            crate::adversarial::count_allocations(|| range.schema_only_flat_owned(&mut control));
        if short {
            assert!(matches!(
                result,
                Err(PhysicalError::Interrupted("range shared limit"))
            ));
            assert_eq!(
                (allocations.calls, allocations.requested_bytes),
                (0, 0),
                "{allocations:?}"
            );
            assert_eq!(control.held(), base);
        } else {
            let schema = result.unwrap();
            assert!(allocations.calls > 0);
            assert!(
                allocations.peak_requested_bytes as u64 <= quote,
                "{allocations:?}; {quote}"
            );
            assert_eq!(control.held(), base + quote);
            drop(schema);
            assert_eq!(control.held(), base);
        }
        drop(range);
        assert_eq!(control.held(), 0);
    }
}
