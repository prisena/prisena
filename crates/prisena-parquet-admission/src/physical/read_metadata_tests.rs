//! Real checked fixtures and original ledger; all new tests UNCOMPILED/UNRUN.
//! These do not admit a row reader or automatically fund naked Arrow aliases.
use super::*;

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
fn read_metadata_uses_original_footer_without_reads_and_last_explicit_clone_keeps_lease() {
    for values in [&[][..], &[1, 2, 3][..]] {
        let (bytes, _) = if values.is_empty() {
            writer_fixture(&[], false, false)
        } else {
            writer_fixture(&[values], false, false)
        };
        let source = Source::whole(bytes);
        let mut control = Control::default();
        let (prepared, dropped) =
            prepared(source.clone(), RangeLimits::bounded_columns(), &mut control);
        let initial = control.held();
        let io = prepared.io_stats();
        let (quote, observed) = crate::adversarial::count_allocations(|| {
            prepared.read_metadata_flat_owned_bytes(&mut control)
        });
        let quote = quote.unwrap();
        assert_eq!((observed.calls, observed.requested_bytes), (0, 0));
        let view = prepared.read_metadata_flat_owned(&mut control).unwrap();
        assert!(Arc::ptr_eq(
            view.metadata().metadata(),
            &prepared.inner.metadata
        ));
        assert_eq!(view.metadata().schema().fields().len(), 1);
        assert_eq!(
            view.metadata().schema().field(0).data_type(),
            &arrow_schema::DataType::Int64
        );
        assert_eq!(control.held(), initial + quote);
        assert_eq!(prepared.io_stats(), io);
        assert_eq!(source.column_calls(), 0);
        let (last, observed) = crate::adversarial::count_allocations(|| view.clone());
        assert_eq!((observed.calls, observed.requested_bytes), (0, 0));
        let raw_schema = view.metadata().schema().clone();
        let raw_field = raw_schema.fields()[0].clone();
        let raw_metadata = view.metadata().clone();
        drop(view);
        drop(prepared);
        assert!(!dropped.load(Ordering::Acquire));
        assert_eq!(control.held(), initial + quote);
        assert_eq!(raw_field.name(), "value");
        // Caller obeys the explicit contract: raw aliases die before the last
        // owning view. A naked schema Arc itself has no automatic payment.
        drop(raw_field);
        drop(raw_schema);
        drop(raw_metadata);
        assert_eq!(control.held(), initial + quote);
        drop(last);
        assert!(dropped.load(Ordering::Acquire));
        assert_eq!(control.held(), 0);
        assert_eq!(source.column_calls(), 0);
    }
}

#[test]
fn read_metadata_original_one_less_refuses_without_allocation_then_exact_q_retries() {
    let (bytes, _) = writer_fixture(&[], false, false);
    let mut control = Control::default();
    let (prepared, _) = prepared(
        Source::whole(bytes),
        RangeLimits::bounded_columns(),
        &mut control,
    );
    let initial = control.held();
    let quote = prepared
        .read_metadata_flat_owned_bytes(&mut control)
        .unwrap();
    control.0.lock().unwrap().limit = Some(initial + quote - 1);
    let (result, observed) =
        crate::adversarial::count_allocations(|| prepared.read_metadata_flat_owned(&mut control));
    assert!(matches!(
        result,
        Err(PhysicalError::Interrupted("range shared limit"))
    ));
    assert_eq!((observed.calls, observed.requested_bytes), (0, 0));
    assert_eq!(control.held(), initial);
    control.0.lock().unwrap().limit = Some(initial + quote);
    let metadata = prepared.read_metadata_flat_owned(&mut control).unwrap();
    assert_eq!(control.held(), initial + quote);
    drop(metadata);
    drop(prepared);
    assert_eq!(control.held(), 0);
}

#[test]
fn read_metadata_cancellation_before_reserve_after_reserve_and_after_constructor_rolls_back() {
    for stop in 0..4 {
        let (bytes, _) = writer_fixture(&[], false, false);
        let mut control = Control::default();
        let (prepared, dropped) = prepared(
            Source::whole(bytes),
            RangeLimits::bounded_columns(),
            &mut control,
        );
        let initial = control.held();
        let start = control.checks();
        let quote = prepared
            .read_metadata_flat_owned_bytes(&mut control)
            .unwrap();
        let quote_checks = control.checks() - start;
        let at = control.checks()
            + if stop == 0 {
                0
            } else {
                quote_checks + stop - 1
            };
        control.0.lock().unwrap().cancel_at = Some(at);
        let (result, observed) = crate::adversarial::count_allocations(|| {
            prepared.read_metadata_flat_owned(&mut control)
        });
        assert!(matches!(
            result,
            Err(PhysicalError::Interrupted("original range checkpoint"))
        ));
        assert_eq!(control.held(), initial);
        assert_eq!(
            (
                observed.live_requested_bytes,
                observed.unmatched_deallocation_bytes
            ),
            (0, 0)
        );
        if stop < 2 {
            assert_eq!((observed.calls, observed.requested_bytes), (0, 0));
        } else {
            assert!(observed.calls > 0);
            assert!(observed.peak_requested_bytes as u64 <= quote);
        }
        drop(prepared);
        assert!(dropped.load(Ordering::Acquire));
        assert_eq!(control.held(), 0);
    }
}

#[test]
fn read_metadata_flat_constructor_quote_covers_real_field_id_maps_and_width_with_no_data() {
    for width in [1, 512] {
        let message = format!(
            "message fixture {{ {} }}",
            (0..width)
                .map(|i| format!("OPTIONAL INT64 original_name_{i} = {};", i + 1))
                .collect::<Vec<_>>()
                .join(" ")
        );
        let mut control = Control::default();
        let source = Source::whole(schema_fixture(&message, false));
        let (prepared, _) = prepared(source.clone(), RangeLimits::bounded_columns(), &mut control);
        let initial = control.held();
        let quote = prepared
            .read_metadata_flat_owned_bytes(&mut control)
            .unwrap();
        let io = prepared.io_stats();
        let ((), observed) = crate::adversarial::count_allocations(|| {
            let view = prepared.read_metadata_flat_owned(&mut control).unwrap();
            assert_eq!(view.metadata().schema().fields().len(), width);
            drop(view);
        });
        assert!(observed.calls > 0);
        assert!(
            observed.peak_requested_bytes as u64 <= quote,
            "{observed:?}; source q{quote}"
        );
        assert_eq!(
            (
                observed.live_requested_bytes,
                observed.unmatched_deallocation_bytes
            ),
            (0, 0)
        );
        assert_eq!(control.held(), initial);
        assert_eq!(prepared.io_stats(), io);
        assert_eq!(source.column_calls(), 0);
        drop(prepared);
        assert_eq!(control.held(), 0);
    }
}

#[test]
fn read_metadata_refuses_hint_nested_and_unsupported_logical_type_before_constructor() {
    for (message, hint) in [
        ("message fixture { REQUIRED INT64 value; }", true),
        (
            "message fixture { OPTIONAL group node { REQUIRED INT64 value; } }",
            false,
        ),
        ("message fixture { OPTIONAL INT32 day (DATE); }", false),
    ] {
        let mut control = Control::default();
        let (prepared, _) = prepared(
            Source::whole(schema_fixture(message, hint)),
            RangeLimits::bounded_columns(),
            &mut control,
        );
        let initial = control.held();
        let (result, observed) = crate::adversarial::count_allocations(|| {
            prepared.read_metadata_flat_owned(&mut control)
        });
        assert!(matches!(result, Err(PhysicalError::Unsupported(_))));
        assert_eq!((observed.calls, observed.requested_bytes), (0, 0));
        assert_eq!(control.held(), initial);
        drop(prepared);
        assert_eq!(control.held(), 0);
    }
}

#[test]
fn read_metadata_joint_limit_and_zero_work_refuse_before_constructor_and_preserve_old_api() {
    for work in [false, true] {
        let (bytes, _) = writer_fixture(&[], false, false);
        let mut control = Control::default();
        let (mut prepared, _) = prepared(
            Source::whole(bytes),
            RangeLimits::bounded_columns(),
            &mut control,
        );
        let q = prepared
            .read_metadata_flat_owned_bytes(&mut control)
            .unwrap();
        // The old constructor retains its prior owner/descriptor bill and profile.
        let old = prepared.schema_only_bytes(&mut control).unwrap();
        let old_view = prepared.schema_only(&mut control).unwrap();
        drop(old_view);
        let initial = control.held();
        let inner = Arc::get_mut(&mut prepared.inner).unwrap();
        if work {
            inner.limits.max_work_steps = 0;
        } else {
            inner.limits.max_working_bytes = inner.metadata_allowance + q - 1;
        }
        let (result, observed) = crate::adversarial::count_allocations(|| {
            prepared.read_metadata_flat_owned(&mut control)
        });
        assert!(matches!(result, Err(PhysicalError::Limit(_))));
        assert_eq!((observed.calls, observed.requested_bytes), (0, 0));
        assert_eq!(control.held(), initial);
        assert!(old > 0);
        drop(prepared);
        assert_eq!(control.held(), 0);
    }
}

#[test]
fn read_metadata_flat_double_preserves_the_legacy_schema_only_refusal() {
    let mut control = Control::default();
    let source = Source::whole(schema_fixture(
        "message fixture { OPTIONAL DOUBLE value; }",
        false,
    ));
    let (prepared, _) = prepared(source.clone(), RangeLimits::bounded_columns(), &mut control);
    assert!(matches!(
        prepared.schema_only(&mut control),
        Err(PhysicalError::Unsupported(_))
    ));
    let view = prepared.read_metadata_flat_owned(&mut control).unwrap();
    assert_eq!(
        view.metadata().schema().field(0).data_type(),
        &arrow_schema::DataType::Float64
    );
    let old_explicit = prepared.schema_only_flat_owned(&mut control).unwrap();
    drop(old_explicit);
    drop(view);
    drop(prepared);
    assert_eq!(source.column_calls(), 0);
    assert_eq!(control.held(), 0);
}
