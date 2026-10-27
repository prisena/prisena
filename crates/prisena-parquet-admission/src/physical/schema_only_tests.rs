//! Concrete schema/reader owner protocol; bare Arrow aliases do not own a grant.
use super::*;

#[test]
fn schema_only_empty_file_is_paid_and_has_no_synthetic_batch_or_column_read() {
    let (bytes, _) = writer_fixture(&[], false, false);
    let source = Source::whole(bytes);
    let mut control = Control::default();
    let (prepared, dropped) =
        prepared(source.clone(), RangeLimits::bounded_columns(), &mut control);
    let before = control.held();
    let quote = prepared.schema_only_bytes(&mut control).unwrap();
    let schema = prepared.schema_only(&mut control).unwrap();
    assert_eq!(control.held(), before + quote);
    let (descriptor, arrow, lease) = schema.clone().into_parts();
    assert_eq!(descriptor.num_columns(), 1);
    assert_eq!(arrow.field(0).data_type(), &arrow_schema::DataType::Int64);
    let mut reader = prepared
        .reader_with_schema(schema, &[0], 1, control.clone())
        .unwrap();
    drop(prepared);
    assert!(reader.next().is_none());
    assert!(reader.is_complete());
    assert_eq!(
        (
            reader.stats().rows,
            reader.stats().batches,
            source.column_calls()
        ),
        (0, 0, 0)
    );
    drop(reader);
    assert!(!dropped.load(Ordering::Acquire));
    drop(arrow);
    drop(descriptor);
    assert!(!dropped.load(Ordering::Acquire));
    drop(lease);
    assert!(dropped.load(Ordering::Acquire));
    assert_eq!(control.held(), 0);
}

#[test]
fn schema_only_one_less_rejects_before_any_constructor_allocation() {
    let (bytes, _) = writer_fixture(&[], false, false);
    let mut control = Control::default();
    let (prepared, _) = prepared(
        Source::whole(bytes),
        RangeLimits::bounded_columns(),
        &mut control,
    );
    let before = control.held();
    let quote = prepared.schema_only_bytes(&mut control).unwrap();
    control.0.lock().unwrap().limit = Some(before + quote - 1);
    let (result, allocations) =
        crate::adversarial::count_allocations(|| prepared.schema_only(&mut control));
    assert!(matches!(
        result,
        Err(PhysicalError::Interrupted("range shared limit"))
    ));
    assert_eq!(
        (allocations.calls, allocations.requested_bytes),
        (0, 0),
        "{allocations:?}"
    );
    assert_eq!(control.held(), before);
    control.0.lock().unwrap().limit = Some(before + quote);
    let schema = prepared.schema_only(&mut control).unwrap();
    drop(schema);
    drop(prepared);
    assert_eq!(control.held(), 0);
}

#[test]
fn schema_internal_field_aliases_keep_explicit_original_lease_after_consumer_drop() {
    let (bytes, _) = writer_fixture(&[&[1, 2]], false, false);
    let mut control = Control::default();
    let (prepared, dropped) = prepared(
        Source::whole(bytes),
        RangeLimits::bounded_columns(),
        &mut control,
    );
    let schema = prepared.schema_only(&mut control).unwrap();
    let (descriptor, arrow, lease) = schema.clone().into_parts();
    let field = arrow.fields()[0].clone();
    let last = lease.clone();
    let reader = prepared
        .reader_with_schema(schema, &[0], 1, control.clone())
        .unwrap();
    drop(prepared);
    drop(reader);
    drop(arrow);
    drop(descriptor);
    drop(lease);
    assert_eq!(field.name(), "value");
    assert!(!dropped.load(Ordering::Acquire));
    assert!(control.held() > 0);
    // The audited consumer clears each actual Field/Schema alias before the
    // explicit lease. No automatic ownership is claimed for a naked Field Arc.
    drop(field);
    assert!(control.held() > 0);
    drop(last);
    assert!(dropped.load(Ordering::Acquire));
    assert_eq!(control.held(), 0);
}

#[test]
fn schema_reader_rejects_another_prepared_members_schema_and_keeps_old_route() {
    let (bytes, _) = writer_fixture(&[&[7]], false, false);
    let mut control = Control::default();
    let (a, _) = prepared(
        Source::whole(bytes.clone()),
        RangeLimits::bounded_columns(),
        &mut control,
    );
    let (b, _) = prepared(
        Source::whole(bytes),
        RangeLimits::bounded_columns(),
        &mut control,
    );
    let schema = a.schema_only(&mut control).unwrap();
    assert!(matches!(
        b.reader_with_schema(schema, &[0], 1, control.clone()),
        Err(PhysicalError::Invalid("schema-only prepared identity"))
    ));
    let mut old = b.reader(&[0], 1, control.clone()).unwrap();
    assert_eq!(values(old.next().unwrap().unwrap().batch()), [7]);
    drop(old);
    drop(a);
    drop(b);
    assert_eq!(control.held(), 0);
}

#[test]
fn schema_only_positive_prior_quote_covers_actual_constructor_requests() {
    let mut control = Control::default();
    let (bytes, _) = writer_fixture(&[], false, false);
    let (prepared, _) = prepared(
        Source::whole(bytes),
        RangeLimits::bounded_columns(),
        &mut control,
    );
    let quote = prepared.schema_only_bytes(&mut control).unwrap();
    let ((), allocations) = crate::adversarial::count_allocations(|| {
        let schema = prepared.schema_only(&mut control).unwrap();
        drop(schema);
    });
    assert!(
        allocations.calls > 0,
        "the real Arrow schema constructor ran"
    );
    assert!(
        allocations.peak_requested_bytes as u64 <= quote,
        "{allocations:?}; prior quote {quote}"
    );
    assert_eq!(
        (
            allocations.live_requested_bytes,
            allocations.unmatched_deallocation_bytes
        ),
        (0, 0),
        "{allocations:?}"
    );
    drop(prepared);
    assert_eq!(control.held(), 0);
}

fn schema_fixture(message: &str, hint: bool) -> Arc<[u8]> {
    let schema = Arc::new(parse_message_type(message).unwrap());
    let mut properties =
        WriterProperties::builder().set_statistics_enabled(EnabledStatistics::None);
    if hint {
        properties =
            properties.set_key_value_metadata(Some(vec![parquet::file::metadata::KeyValue::new(
                "ARROW:schema".to_owned(),
                Some("not an IPC schema".to_owned()),
            )]));
    }
    let mut bytes = Vec::new();
    SerializedFileWriter::new(&mut bytes, schema, Arc::new(properties.build()))
        .unwrap()
        .close()
        .unwrap();
    bytes.into()
}
#[test]
fn schema_only_source_quote_covers_field_id_maps_and_maximum_flat_width() {
    for n in [1, 512] {
        let message = format!(
            "message fixture {{ {} }}",
            (0..n)
                .map(|i| format!("OPTIONAL INT64 field_with_original_name_{i} = {};", i + 1))
                .collect::<Vec<_>>()
                .join(" ")
        );
        let bytes = schema_fixture(&message, false);
        let mut control = Control::default();
        let (prepared, _) = prepared(
            Source::whole(bytes),
            RangeLimits::bounded_columns(),
            &mut control,
        );
        let quote = prepared.schema_only_bytes(&mut control).unwrap();
        let ((), allocations) = crate::adversarial::count_allocations(|| {
            let schema = prepared.schema_only(&mut control).unwrap();
            let (descriptor, arrow, lease) = schema.into_parts();
            assert_eq!(descriptor.num_columns(), n);
            assert_eq!(arrow.fields().len(), n);
            drop(arrow);
            drop(descriptor);
            drop(lease);
        });
        assert!(
            allocations.peak_requested_bytes as u64 <= quote,
            "width{n}: {allocations:?}; prior quote{quote}"
        );
        assert_eq!(
            (
                allocations.live_requested_bytes,
                allocations.unmatched_deallocation_bytes
            ),
            (0, 0)
        );
        drop(prepared);
        assert_eq!(control.held(), 0);
    }
}
#[test]
fn schema_only_rejects_hint_and_nested_profile_before_schema_allocation() {
    for (message, hint, refusal) in [
        (
            "message fixture { REQUIRED INT64 value; }",
            true,
            "schema-only embedded Arrow hint",
        ),
        (
            "message fixture { OPTIONAL group node { REQUIRED INT64 value; } }",
            false,
            "schema-only flat scalar profile",
        ),
    ] {
        let bytes = schema_fixture(message, hint);
        let mut control = Control::default();
        let (prepared, _) = prepared(
            Source::whole(bytes),
            RangeLimits::bounded_columns(),
            &mut control,
        );
        let before = control.held();
        let (result, allocations) =
            crate::adversarial::count_allocations(|| prepared.schema_only(&mut control));
        assert!(matches!(result, Err(PhysicalError::Unsupported(v)) if v==refusal));
        assert_eq!((allocations.calls, allocations.requested_bytes), (0, 0));
        assert_eq!(control.held(), before);
        drop(prepared);
        assert_eq!(control.held(), 0);
    }
}
#[test]
fn schema_owner_contributes_to_the_same_reader_joint_fence() {
    let (bytes, _) = writer_fixture(&[&[1, 2, 3]], false, false);
    let mut control = Control::default();
    let (mut prepared, _) = prepared(
        Source::whole(bytes),
        RangeLimits::bounded_columns(),
        &mut control,
    );
    let mut old = prepared.reader(&[0], 1, control.clone()).unwrap();
    for batch in old.by_ref() {
        drop(batch.unwrap());
    }
    let old_peak = old.stats().peak_working_bytes_upper_bound;
    drop(old);
    let quote = prepared.schema_only_bytes(&mut control).unwrap();
    let max = old_peak.checked_add(quote).unwrap() - 1;
    assert!(max < PhysicalLimits::default().max_working_bytes);
    Arc::get_mut(&mut prepared.inner)
        .unwrap()
        .limits
        .max_working_bytes = max;
    let schema = prepared.schema_only(&mut control).unwrap();
    let before = arrow_handoffs();
    let refused = match prepared.reader_with_schema(schema, &[0], 1, control.clone()) {
        Ok(mut reader) => matches!(
            reader.next().unwrap(),
            Err(PhysicalError::Limit("joint-working-bytes"))
        ),
        Err(PhysicalError::Limit("joint-working-bytes")) => true,
        Err(other) => panic!("unexpected error {other}"),
    };
    assert!(refused);
    assert_eq!(
        arrow_handoffs(),
        before,
        "no Arrow row constructor beyond joint fence"
    );
    drop(prepared);
    assert_eq!(control.held(), 0);
}
