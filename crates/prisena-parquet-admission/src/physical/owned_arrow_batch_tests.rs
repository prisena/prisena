//! Same original control/lease forwarding; writer bytes are trusted fixtures.
use super::*;
use arrow_array::{
    Array, ArrayRef, BinaryArray, BooleanArray, Float64Array, Int32Array, StringArray,
};
use arrow_schema::{DataType, Field, Schema};
use parquet::arrow::{ArrowWriter, arrow_writer::ArrowWriterOptions};

fn five_types() -> Arc<[u8]> {
    let schema = Arc::new(Schema::new(vec![
        Field::new("flag", DataType::Boolean, true),
        Field::new("small", DataType::Int32, true),
        Field::new("large", DataType::Int64, true),
        Field::new("text", DataType::Utf8, true),
        Field::new("raw", DataType::Binary, true),
    ]));
    let columns: Vec<ArrayRef> = vec![
        Arc::new(BooleanArray::from(vec![Some(true), None, Some(false)])),
        Arc::new(Int32Array::from(vec![Some(1), None, Some(-2)])),
        Arc::new(Int64Array::from(vec![Some(3), None, Some(-4)])),
        Arc::new(StringArray::from(vec![Some("原文"), None, Some("")])),
        Arc::new(BinaryArray::from(vec![
            Some(b"abc".as_slice()),
            None,
            Some(b"".as_slice()),
        ])),
    ];
    let batch = RecordBatch::try_new(schema.clone(), columns).unwrap();
    let properties = WriterProperties::builder()
        .set_compression(Compression::UNCOMPRESSED)
        .set_dictionary_enabled(false)
        .set_encoding(Encoding::PLAIN)
        .set_statistics_enabled(EnabledStatistics::None)
        .build();
    let options = ArrowWriterOptions::new()
        .with_properties(properties)
        .with_skip_arrow_metadata(true);
    let mut bytes = Vec::new();
    let mut writer = ArrowWriter::try_new_with_options(&mut bytes, schema, options).unwrap();
    writer.write(&batch).unwrap();
    writer.close().unwrap();
    bytes.into()
}
#[test]
fn forwarded_buffer_offset_validity_and_slice_aliases_keep_the_original_charge() {
    let mut control = Control::default();
    let (prepared, _) = prepared(
        Source::whole(five_types()),
        RangeLimits::bounded_columns(),
        &mut control,
    );
    let schema = prepared.schema_only(&mut control).unwrap();
    let (descriptor, target, schema_lease) = schema.clone().into_parts();
    let base = control.held();
    let mut reader = prepared
        .reader_with_schema(schema, &[0, 1, 2, 3, 4], 3, control.clone())
        .unwrap();
    let original = reader.next().unwrap().unwrap();
    let expected = original.batch().clone();
    let pointer = original.batch().column(2).to_data().buffers()[0].as_ptr();
    let forwarded = original.forward(target.clone(), &mut control).unwrap();
    assert_eq!(forwarded.first_physical_row(), 0);
    assert_eq!(forwarded.batch(), &expected);
    assert_eq!(
        forwarded.batch().column(2).to_data().buffers()[0].as_ptr(),
        pointer
    );
    let (batch, _) = forwarded.into_parts();
    let text = batch
        .column(3)
        .as_any()
        .downcast_ref::<StringArray>()
        .unwrap();
    let offsets = text.offsets().inner().inner().clone();
    let data = text.values().clone();
    let valid = text.nulls().unwrap().buffer().clone();
    let integers = batch.column(2).slice(1, 2).to_data().buffers()[0].clone();
    drop(expected);
    drop(reader);
    drop(batch);
    drop(prepared);
    assert!(
        control.held() > base,
        "real escaped payload/forwarding charges remain"
    );
    drop(offsets);
    drop(data);
    drop(valid);
    assert!(
        control.held() > base,
        "last primitive Buffer alias retains same owner"
    );
    drop(integers);
    assert_eq!(control.held(), base);
    drop(target);
    drop(descriptor);
    drop(schema_lease);
    assert_eq!(control.held(), 0);
}
#[test]
fn forwarding_one_less_refuses_before_any_new_header_allocation() {
    let mut control = Control::default();
    let (prepared, _) = prepared(
        Source::whole(five_types()),
        RangeLimits::bounded_columns(),
        &mut control,
    );
    let schema = prepared.schema_only(&mut control).unwrap();
    let (descriptor, target, lease) = schema.clone().into_parts();
    let mut reader = prepared
        .reader_with_schema(schema, &[0, 1, 2, 3, 4], 3, control.clone())
        .unwrap();
    let batch = reader.next().unwrap().unwrap();
    let quote = batch.forwarding_bytes::<Permit, &str>().unwrap();
    let limit = control.held().checked_add(quote).unwrap() - 1;
    control.0.lock().unwrap().limit = Some(limit);
    let (result, allocations) =
        crate::adversarial::count_allocations(|| batch.forward(target.clone(), &mut control));
    assert!(matches!(
        result,
        Err(PhysicalError::Interrupted("range shared limit"))
    ));
    assert_eq!(
        (allocations.calls, allocations.requested_bytes),
        (0, 0),
        "{allocations:?}"
    );
    drop(reader);
    drop(prepared);
    drop(target);
    drop(descriptor);
    drop(lease);
    assert_eq!(control.held(), 0);
}
#[test]
fn forwarding_positive_quote_covers_only_actual_new_control_requests() {
    let mut control = Control::default();
    let (prepared, _) = prepared(
        Source::whole(five_types()),
        RangeLimits::bounded_columns(),
        &mut control,
    );
    let schema = prepared.schema_only(&mut control).unwrap();
    let (descriptor, target, lease) = schema.clone().into_parts();
    let mut reader = prepared
        .reader_with_schema(schema, &[0, 1, 2, 3, 4], 3, control.clone())
        .unwrap();
    let batch = reader.next().unwrap().unwrap();
    let quote = batch.forwarding_bytes::<Permit, &str>().unwrap();
    let ((), allocations) = crate::adversarial::count_allocations(|| {
        let batch = batch.forward(target.clone(), &mut control).unwrap();
        drop(batch);
    });
    assert!(allocations.calls > 0);
    assert!(
        allocations.requested_bytes as u64 <= quote,
        "new controls {allocations:?}; prior quote {quote}"
    );
    // The original physical batch predates this epoch and is consumed/dropped
    // inside it. Its deallocations are deliberately not treated as a credit.
    drop(reader);
    drop(prepared);
    drop(target);
    drop(descriptor);
    drop(lease);
    assert_eq!(control.held(), 0);
}

fn double_fixture() -> (Arc<[u8]>, RecordBatch) {
    let schema = Arc::new(Schema::new(vec![Field::new(
        "double",
        DataType::Float64,
        true,
    )]));
    let batch = RecordBatch::try_new(
        schema.clone(),
        vec![Arc::new(Float64Array::from(vec![
            Some(f64::from_bits(0x7ff8_1234_5678_9abc)),
            None,
            Some(-0.0),
            Some(f64::INFINITY),
            Some(f64::NEG_INFINITY),
            Some(1.25),
        ]))],
    )
    .unwrap();
    let properties = WriterProperties::builder()
        .set_dictionary_enabled(false)
        .set_compression(Compression::UNCOMPRESSED)
        .set_statistics_enabled(EnabledStatistics::None)
        .build();
    let options = ArrowWriterOptions::new()
        .with_properties(properties)
        .with_skip_arrow_metadata(true);
    let mut bytes = Vec::new();
    let mut writer = ArrowWriter::try_new_with_options(&mut bytes, schema, options).unwrap();
    writer.write(&batch).unwrap();
    writer.close().unwrap();
    (bytes.into(), batch)
}
#[test]
fn forwarded_double_bits_and_nonzero_slice_value_validity_aliases_keep_original_charge() {
    let (bytes, expected) = double_fixture();
    let mut control = Control::default();
    let (prepared, dropped) = prepared(
        Source::whole(bytes),
        RangeLimits::bounded_columns(),
        &mut control,
    );
    let schema = prepared.schema_only_flat_owned(&mut control).unwrap();
    let (descriptor, target, schema_lease) = schema.clone().into_parts();
    let mut reader = prepared
        .reader_with_schema_flat_owned(schema, &[0], 6, control.clone())
        .unwrap();
    let original = reader.next().unwrap().unwrap();
    let quote = original.forwarding_bytes::<Permit, &str>().unwrap();
    let pointer = original.batch().column(0).to_data().buffers()[0].as_ptr();
    let (forwarded, allocations) = crate::adversarial::count_allocations(|| {
        original.forward(target.clone(), &mut control).unwrap()
    });
    assert!(allocations.calls > 0);
    assert!(
        allocations.requested_bytes as u64 <= quote,
        "{allocations:?}; {quote}"
    );
    let (batch, _) = forwarded.into_parts();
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
    assert_eq!(actual.to_data().buffers()[0].as_ptr(), pointer);
    for row in 0..actual.len() {
        assert_eq!(actual.is_null(row), expected.is_null(row));
        if !actual.is_null(row) {
            assert_eq!(actual.value(row).to_bits(), expected.value(row).to_bits());
        }
    }
    let slice = batch.column(0).slice(1, 3);
    let double = slice.as_any().downcast_ref::<Float64Array>().unwrap();
    let values = double.values().inner().clone();
    let valid = double.nulls().unwrap().buffer().clone();
    drop(slice);
    // Drain producer and metadata while two escaped original owners remain.
    assert!(reader.next().is_none());
    assert!(reader.is_complete());
    drop(batch);
    drop(reader);
    drop(prepared);
    drop(target);
    drop(descriptor);
    drop(schema_lease);
    assert!(!dropped.load(Ordering::Acquire));
    assert!(control.held() > 0);
    drop(valid);
    assert!(control.held() > 0);
    drop(values);
    assert!(dropped.load(Ordering::Acquire));
    assert_eq!(control.held(), 0);
}
#[test]
fn forwarded_double_one_less_refuses_with_no_new_header_requests() {
    let (bytes, _) = double_fixture();
    let mut control = Control::default();
    let (prepared, _) = prepared(
        Source::whole(bytes),
        RangeLimits::bounded_columns(),
        &mut control,
    );
    let schema = prepared.schema_only_flat_owned(&mut control).unwrap();
    let (descriptor, target, lease) = schema.clone().into_parts();
    let mut reader = prepared
        .reader_with_schema_flat_owned(schema, &[0], 6, control.clone())
        .unwrap();
    let batch = reader.next().unwrap().unwrap();
    let quote = batch.forwarding_bytes::<Permit, &str>().unwrap();
    let limit = control.held().checked_add(quote).unwrap() - 1;
    control.0.lock().unwrap().limit = Some(limit);
    let (result, allocations) =
        crate::adversarial::count_allocations(|| batch.forward(target.clone(), &mut control));
    assert!(matches!(
        result,
        Err(PhysicalError::Interrupted("range shared limit"))
    ));
    assert_eq!(
        (allocations.calls, allocations.requested_bytes),
        (0, 0),
        "{allocations:?}"
    );
    drop(reader);
    drop(prepared);
    drop(target);
    drop(descriptor);
    drop(lease);
    assert_eq!(control.held(), 0);
}
