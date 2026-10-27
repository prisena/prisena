use super::*;
use arrow_array::{ArrayRef, Int32Array};
use arrow_schema::{Field, Schema};
use std::cell::Cell;
use std::sync::Arc;

fn batch(
    keys: Vec<Option<&str>>,
    partitions: Vec<Option<&str>>,
    ordering: Vec<Option<i64>>,
) -> RecordBatch {
    let n = keys.len();
    let mut fields: Vec<_> = META
        .iter()
        .map(|name| Field::new(*name, DataType::Utf8, true))
        .collect();
    fields.push(Field::new("longField", DataType::Int64, true));
    let text: ArrayRef = Arc::new(StringArray::from(vec![Some("source metadata"); n]));
    RecordBatch::try_new(
        Arc::new(Schema::new(fields)),
        vec![
            text.clone(),
            text.clone(),
            Arc::new(StringArray::from(keys)),
            Arc::new(StringArray::from(partitions)),
            text,
            Arc::new(Int64Array::from(ordering)),
        ],
    )
    .unwrap()
}
fn input<'a>(batch: &'a RecordBatch, partition: &'a str, group: u32) -> BatchDeclaration<'a> {
    BatchDeclaration {
        batch,
        partition,
        file_group: group,
    }
}
fn profile(extra: &[u8]) -> PropertiesInspection {
    let mut bytes = include_bytes!("../../checks/mor_identity/testdata/hoodie.properties").to_vec();
    bytes.push(b'\n');
    bytes.extend_from_slice(extra);
    prisena_hudi::inspect_properties(&bytes, &prisena_hudi::PropertiesLimits::default(), || {
        Ok::<_, ()>(())
    })
    .unwrap()
}

#[test]
fn exact_original_profile_uses_decoded_properties_and_default_populated_meta() {
    let inspected = profile(b"");
    let stats = inspect_profile(&inspected, || Ok::<_, ()>(())).unwrap();
    assert_eq!(
        stats.declaration,
        ProfileDeclaration::V6SimpleStoredKeyLegacyOverwrite
    );
    assert_eq!(stats.occurrences, 17);
    assert!(stats.work > 3070 && stats.work <= PROFILE_WORK);
    // A comment and escaped spelling are handled only by the original decoder.
    let inspected = profile(br"hoodie.populate.meta.\u0066ields=true");
    assert!(inspect_profile(&inspected, || Ok::<_, ()>(())).is_ok());
}

#[test]
fn closed_profile_refuses_conflicting_alias_custom_delete_and_unknown_semantics() {
    for extra in [
        "hoodie.populate.meta.fields=false",
        "hoodie.table.version=8",
        "hoodie.compaction.payload.class=org.apache.hudi.common.model.DefaultHoodieRecordPayload",
        "hoodie.table.ordering.fields=id",
        "hoodie.datasource.write.payload.class=custom.Payload",
        "hoodie.compaction.record.merger.strategy=ce9acb64-bde0-424c-9b91-f6ebba25356d",
        "hoodie.record.merge.mode=COMMIT_TIME_ORDERING",
        "hoodie.payload.delete.field=deleted",
        "hoodie.record.merge.property.hoodie.payload.delete.marker=true",
        "future.merge.setting=value",
    ] {
        assert!(
            inspect_profile(&profile(extra.as_bytes()), || Ok::<_, ()>(())).is_err(),
            "{extra}"
        );
    }
    let inspected = profile(b"hoodie.populate.meta.fields=false\nhoodie.populate.meta.fields=true");
    assert!(
        inspect_profile(&inspected, || Ok::<_, ()>(())).is_ok(),
        "original Java last decoded occurrence wins"
    );
}

#[test]
fn actual_array_slices_preserve_values_and_side_relative_ordinals() {
    let owner = batch(
        vec![Some("outside"), Some("k1"), Some("k2")],
        vec![Some("99"), Some("10"), Some("10")],
        vec![Some(999), Some(7), Some(-5)],
    );
    let base = owner.slice(1, 2);
    let log = batch(vec![Some("k1")], vec![Some("10")], vec![Some(-100)]);
    let mut rows = Vec::new();
    let stats = visit_identities(
        &[input(&base, "10", 42)],
        &[input(&log, "10", 42)],
        Limits::default(),
        || Ok::<_, ()>(()),
        |at, row| {
            rows.push((at, row));
            Ok(())
        },
    )
    .unwrap();
    assert_eq!((stats.batches, stats.rows, stats.text_bytes), (2, 3, 12));
    assert_eq!(
        rows.iter()
            .map(|(at, _)| (at.side, at.ordinal))
            .collect::<Vec<_>>(),
        [(Side::Base, 0), (Side::Base, 1), (Side::Log, 0)]
    );
    assert_eq!(rows[0].1.key, "k1");
    assert_eq!(rows[1].1.ordering, -5);
    assert_eq!(
        rows[2].1.ordering, -100,
        "do not normalize null/zero/negative ordering or compare against the base here"
    );
    let actual = base
        .column(2)
        .as_any()
        .downcast_ref::<StringArray>()
        .unwrap();
    assert_eq!(
        rows[0].1.key.as_ptr(),
        actual.value(0).as_ptr(),
        "borrow exact original StringArray source; no owned key"
    );
}

#[test]
fn a_late_null_empty_or_foreign_partition_prevents_every_callback() {
    let valid = batch(vec![Some("ok")], vec![Some("10")], vec![Some(1)]);
    for bad in [
        batch(vec![None], vec![Some("10")], vec![Some(1)]),
        batch(vec![Some("x")], vec![None], vec![Some(1)]),
        batch(vec![Some("x")], vec![Some("10")], vec![None]),
        batch(vec![Some("")], vec![Some("10")], vec![Some(1)]),
        batch(vec![Some("x")], vec![Some("20")], vec![Some(1)]),
    ] {
        let called = Cell::new(0);
        assert!(
            visit_identities(
                &[input(&valid, "10", 0)],
                &[input(&bad, "10", 0)],
                Limits::default(),
                || Ok::<_, ()>(()),
                |_, _| {
                    called.set(called.get() + 1);
                    Ok(())
                }
            )
            .is_err()
        );
        assert_eq!(called.get(), 0);
    }
}

#[test]
fn deletion_and_operation_fields_refuse_even_when_values_look_harmless() {
    let valid = batch(vec![Some("k")], vec![Some("10")], vec![Some(1)]);
    for name in ["_hoodie_is_deleted", "_hoodie_operation", "_hoodie_future"] {
        let mut fields = valid
            .schema_ref()
            .fields()
            .iter()
            .map(|f| f.as_ref().clone())
            .collect::<Vec<_>>();
        fields.push(Field::new(name, DataType::Int32, false));
        let mut arrays = valid.columns().to_vec();
        arrays.push(Arc::new(Int32Array::from(vec![0])));
        let marked = RecordBatch::try_new(Arc::new(Schema::new(fields)), arrays).unwrap();
        assert!(matches!(
            visit_identities(
                &[],
                &[input(&marked, "10", 0)],
                Limits::default(),
                || Ok::<_, ()>(()),
                |_, _| panic!("no callback")
            ),
            Err(Error::Schema("deletion or unknown metadata field"))
        ));
    }
}

#[test]
fn duplicate_names_wrong_ordering_type_and_missing_metadata_refuse() {
    let valid = batch(vec![Some("k")], vec![Some("10")], vec![Some(1)]);
    let mut fields = valid
        .schema_ref()
        .fields()
        .iter()
        .map(|f| f.as_ref().clone())
        .collect::<Vec<_>>();
    fields.push(Field::new("longField", DataType::Int64, true));
    let mut arrays = valid.columns().to_vec();
    arrays.push(valid.column(5).clone());
    let duplicate = RecordBatch::try_new(Arc::new(Schema::new(fields)), arrays).unwrap();
    assert!(matches!(
        visit_identities(
            &[],
            &[input(&duplicate, "10", 0)],
            Limits::default(),
            || Ok::<_, ()>(()),
            |_, _| Ok(())
        ),
        Err(Error::Schema("duplicate top-level field"))
    ));
    let mut fields = valid
        .schema_ref()
        .fields()
        .iter()
        .map(|f| f.as_ref().clone())
        .collect::<Vec<_>>();
    fields[5] = Field::new("longField", DataType::Int32, false);
    let mut arrays = valid.columns().to_vec();
    arrays[5] = Arc::new(Int32Array::from(vec![1]));
    let wrong = RecordBatch::try_new(Arc::new(Schema::new(fields)), arrays).unwrap();
    assert!(matches!(
        visit_identities(
            &[],
            &[input(&wrong, "10", 0)],
            Limits::default(),
            || Ok::<_, ()>(()),
            |_, _| Ok(())
        ),
        Err(Error::Schema("ordering must be Int64"))
    ));
    let missing = valid.project(&[2, 3, 5]).unwrap();
    assert!(
        visit_identities(
            &[],
            &[input(&missing, "10", 0)],
            Limits::default(),
            || Ok::<_, ()>(()),
            |_, _| Ok(())
        )
        .is_err()
    );
}

#[test]
fn input_wide_row_text_batch_and_byte_limits_do_not_restart_at_a_member() {
    let a = batch(vec![Some("aa")], vec![Some("10")], vec![Some(1)]);
    let inputs = [input(&a, "10", 0), input(&a, "10", 1)];
    for limits in [
        Limits {
            rows: 1,
            ..Limits::default()
        },
        Limits {
            text_bytes: 7,
            ..Limits::default()
        },
        Limits {
            batches: 1,
            ..Limits::default()
        },
        Limits {
            key_bytes: 1,
            ..Limits::default()
        },
        Limits {
            partition_bytes: 1,
            ..Limits::default()
        },
        Limits {
            fields: 5,
            ..Limits::default()
        },
        Limits {
            name_bytes: 1,
            ..Limits::default()
        },
        Limits {
            work: 0,
            ..Limits::default()
        },
    ] {
        let called = Cell::new(0);
        assert!(
            visit_identities(
                &inputs[..1],
                &inputs[1..],
                limits,
                || Ok::<_, ()>(()),
                |_, _| {
                    called.set(called.get() + 1);
                    Ok(())
                }
            )
            .is_err()
        );
        assert_eq!(called.get(), 0);
    }
    let limits = Limits {
        rows: 2,
        text_bytes: 8,
        batches: 2,
        key_bytes: 2,
        partition_bytes: 2,
        ..Limits::default()
    };
    assert!(
        visit_identities(
            &inputs[..1],
            &inputs[1..],
            limits,
            || Ok::<_, ()>(()),
            |_, _| Ok(())
        )
        .is_ok()
    );
    assert!(matches!(
        visit_identities(
            &[],
            &[],
            Limits {
                rows: merge_selection::MAX_ROWS + 1,
                ..Limits::default()
            },
            || Ok::<_, ()>(()),
            |_, _| Ok(())
        ),
        Err(Error::Policy)
    ));
}

#[test]
fn complete_replay_is_admitted_before_the_first_callback() {
    let batch = batch(vec![Some("key")], vec![Some("10")], vec![Some(1)]);
    let inputs = [input(&batch, "10", 0)];
    let stats = visit_identities(
        &inputs,
        &[],
        Limits::default(),
        || Ok::<_, ()>(()),
        |_, _| Ok(()),
    )
    .unwrap();
    let called = Cell::new(0);
    let error = visit_identities(
        &inputs,
        &[],
        Limits {
            work: stats.work - 1,
            ..Limits::default()
        },
        || Ok::<_, ()>(()),
        |_, _| {
            called.set(called.get() + 1);
            Ok(())
        },
    )
    .unwrap_err();
    assert_eq!(error, Error::Limit("complete identity replay work"));
    assert_eq!(called.get(), 0);
}

#[test]
fn every_checkpoint_moves_the_original_error_and_never_checks_again() {
    let batch = batch(vec![Some("key")], vec![Some("10")], vec![Some(1)]);
    let inputs = [input(&batch, "10", 0)];
    let count = Cell::new(0usize);
    visit_identities(
        &inputs,
        &[],
        Limits::default(),
        || {
            count.set(count.get() + 1);
            Ok::<_, Box<usize>>(())
        },
        |_, _| Ok(()),
    )
    .unwrap();
    for stop in 1..=count.get() {
        let calls = Cell::new(0);
        let original = Box::new(stop);
        let ptr = original.as_ref() as *const usize;
        let mut slot = Some(original);
        let error = visit_identities(
            &inputs,
            &[],
            Limits::default(),
            || {
                calls.set(calls.get() + 1);
                if calls.get() == stop {
                    Err(slot.take().unwrap())
                } else {
                    Ok(())
                }
            },
            |_, _| Ok(()),
        )
        .unwrap_err();
        let Error::Interrupted(returned) = error else {
            panic!("must preserve interrupted alternative")
        };
        assert_eq!(returned.as_ref() as *const usize, ptr);
        assert_eq!(calls.get(), stop);
    }
}

#[test]
fn visitor_failure_stops_without_rechecking_or_visiting_a_later_record() {
    let batch = batch(
        vec![Some("a"), Some("b")],
        vec![Some("10"), Some("10")],
        vec![Some(1), Some(2)],
    );
    let calls = Cell::new(0);
    let at_error = Cell::new(0);
    let visits = Cell::new(0);
    let original = Box::new(77);
    let ptr = original.as_ref() as *const i32;
    let mut slot = Some(original);
    let result = visit_identities(
        &[input(&batch, "10", 0)],
        &[],
        Limits::default(),
        || {
            calls.set(calls.get() + 1);
            Ok::<_, Box<i32>>(())
        },
        |_, _| {
            visits.set(visits.get() + 1);
            at_error.set(calls.get());
            Err(slot.take().unwrap())
        },
    );
    let Err(Error::Visitor(returned)) = result else {
        panic!("visitor failure must be preserved")
    };
    assert_eq!(returned.as_ref() as *const i32, ptr);
    assert_eq!((visits.get(), calls.get()), (1, at_error.get()));
}

#[test]
fn exact_row_and_key_maxima_are_admitted_and_one_more_row_refuses_before_callbacks() {
    let key = "k".repeat(merge_selection::MAX_KEY_BYTES);
    let batch = batch(
        vec![Some(key.as_str()); merge_selection::MAX_ROWS],
        vec![Some("10"); merge_selection::MAX_ROWS],
        vec![Some(1); merge_selection::MAX_ROWS],
    );
    let mut visited = 0;
    visit_identities(
        &[input(&batch, "10", 0)],
        &[],
        Limits::default(),
        || Ok::<_, ()>(()),
        |_, _| {
            visited += 1;
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(visited, merge_selection::MAX_ROWS);
    let one = batch.slice(0, 1);
    assert!(matches!(
        visit_identities(
            &[input(&batch, "10", 0)],
            &[input(&one, "10", 0)],
            Limits::default(),
            || Ok::<_, ()>(()),
            |_, _| panic!("no callback")
        ),
        Err(Error::Limit("input-wide rows"))
    ));
}

#[test]
fn projection_does_not_deduplicate_or_create_snapshot_authority() {
    let base = batch(vec![Some("a")], vec![Some("10")], vec![Some(100)]);
    let logs = batch(
        vec![Some("a"), Some("a")],
        vec![Some("10"), Some("10")],
        vec![Some(1), Some(2)],
    );
    let mut b = Vec::new();
    let mut l = Vec::new();
    visit_identities(
        &[input(&base, "10", 0)],
        &[input(&logs, "10", 0)],
        Limits::default(),
        || Ok::<_, ()>(()),
        |at, row| {
            match at.side {
                Side::Base => b.push(row),
                Side::Log => l.push(row),
            }
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(l.len(), 2, "projection truthfully preserves both changes");
    let mut selected = 0;
    let error = merge_selection::visit(
        &b,
        &l,
        merge_selection::Limits::default(),
        || Ok::<_, ()>(()),
        |_| {
            selected += 1;
            Ok(())
        },
    )
    .unwrap_err();
    assert!(matches!(
        error,
        merge_selection::Error::DuplicateKey {
            side: Side::Log,
            first: 0,
            second: 1
        }
    ));
    assert_eq!(
        selected, 0,
        "only the existing complete-input selector rejects duplicate changes"
    );
}

#[test]
fn every_profile_checkpoint_preserves_the_original_stop_without_rechecking() {
    let inspected = profile(b"");
    let count = Cell::new(0usize);
    inspect_profile(&inspected, || {
        count.set(count.get() + 1);
        Ok::<_, Box<usize>>(())
    })
    .unwrap();
    for stop in 1..=count.get() {
        let calls = Cell::new(0usize);
        let original = Box::new(stop);
        let ptr = original.as_ref() as *const usize;
        let mut slot = Some(original);
        let error = inspect_profile(&inspected, || {
            calls.set(calls.get() + 1);
            if calls.get() == stop {
                Err(slot.take().unwrap())
            } else {
                Ok(())
            }
        })
        .unwrap_err();
        let Error::Interrupted(returned) = error else {
            panic!("must preserve the original stop")
        };
        assert_eq!(returned.as_ref() as *const usize, ptr);
        assert_eq!(calls.get(), stop);
    }
}

#[path = "mor_identity_fixture_tests.rs"]
mod fixture;

#[test]
fn exact_original_trips_profile_is_literal_and_does_not_admit_avro_data_or_custom_semantics() {
    let original = include_bytes!("../../checks/mor_identity/testdata/trips-hoodie.properties");
    let inspected =
        prisena_hudi::inspect_properties(original, &Default::default(), || Ok::<_, ()>(()))
            .unwrap();
    let declared = inspect_profile(&inspected, || Ok::<_, ()>(())).unwrap();
    assert_eq!(
        declared.declaration,
        ProfileDeclaration::V6TripsStoredKeyLegacyOverwrite
    );
    assert_eq!(declared.declaration.ordering_field(), "ts");
    for extra in [
        "hoodie.table.log.file.format=AVRO",
        "hoodie.logfile.data.block.format=avro",
        "hoodie.compaction.payload.class=org.apache.hudi.common.model.DefaultHoodieRecordPayload",
        "hoodie.table.precombine.field=longField",
        "hoodie.datasource.write.hive_style_partitioning=false",
        "hoodie.record.merge.mode=COMMIT_TIME_ORDERING",
    ] {
        let mut bytes = original.to_vec();
        bytes.push(b'\n');
        bytes.extend_from_slice(extra.as_bytes());
        let inspected =
            prisena_hudi::inspect_properties(&bytes, &Default::default(), || Ok::<_, ()>(()))
                .unwrap();
        assert!(
            inspect_profile(&inspected, || Ok::<_, ()>(())).is_err(),
            "{extra}"
        );
    }
}
fn trip_batch() -> RecordBatch {
    let original = batch(
        vec![Some("uuid-a")],
        vec![Some("city=san_francisco")],
        vec![Some(-5)],
    );
    let mut fields = original
        .schema_ref()
        .fields()
        .iter()
        .map(|f| f.as_ref().clone())
        .collect::<Vec<_>>();
    fields[5] = Field::new("ts", DataType::Int64, true);
    RecordBatch::try_new(Arc::new(Schema::new(fields)), original.columns().to_vec()).unwrap()
}
#[test]
fn explicit_trips_identity_uses_real_int64_ts_and_keeps_old_entrypoint_fixed() {
    let source = trip_batch();
    let inputs = [input(&source, "city=san_francisco", 4)];
    let mut seen = 0;
    visit_identities_for(
        ProfileDeclaration::V6TripsStoredKeyLegacyOverwrite,
        &inputs,
        &[],
        Limits::default(),
        || Ok::<_, ()>(()),
        |_, row| {
            assert_eq!(
                (row.key, row.partition, row.ordering),
                ("uuid-a", "city=san_francisco", -5)
            );
            seen += 1;
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(seen, 1);
    assert!(
        visit_identities(
            &inputs,
            &[],
            Limits::default(),
            || Ok::<_, ()>(()),
            |_, _| Ok(())
        )
        .is_err()
    );
    let mut fields = source
        .schema_ref()
        .fields()
        .iter()
        .map(|f| f.as_ref().clone())
        .collect::<Vec<_>>();
    fields[5] = Field::new("ts", DataType::Float64, true);
    let mut arrays = source.columns().to_vec();
    arrays[5] = Arc::new(arrow_array::Float64Array::from(vec![Some(5.5)]));
    let wrong = RecordBatch::try_new(Arc::new(Schema::new(fields)), arrays).unwrap();
    assert!(matches!(
        visit_identities_for(
            ProfileDeclaration::V6TripsStoredKeyLegacyOverwrite,
            &[input(&wrong, "city=san_francisco", 4)],
            &[],
            Limits::default(),
            || Ok::<_, ()>(()),
            |_, _| panic!("no identity before all-schema validation")
        ),
        Err(Error::Schema("ordering must be Int64"))
    ));
}
#[test]
fn both_literal_identity_variants_remain_zero_heap_with_the_existing_observer() {
    let old = batch(vec![Some("k")], vec![Some("10")], vec![Some(1)]);
    let trip = trip_batch();
    for (profile, batch, partition) in [
        (
            ProfileDeclaration::V6SimpleStoredKeyLegacyOverwrite,
            &old,
            "10",
        ),
        (
            ProfileDeclaration::V6TripsStoredKeyLegacyOverwrite,
            &trip,
            "city=san_francisco",
        ),
    ] {
        let input = [input(batch, partition, 0)];
        let (result, peak, realloc) = crate::test_alloc::measure(|| {
            visit_identities_for(
                profile,
                &input,
                &[],
                Limits::default(),
                || Ok::<_, ()>(()),
                |_, _| Ok(()),
            )
        });
        result.unwrap();
        assert_eq!((peak, realloc), (0, 0));
    }
}
