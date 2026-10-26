//! Trusted Arrow arrays exercise semantic copying independently of Parquet.
//! The source arrays and expected values are constructed outside allocation
//! probes and stay alive until afterward; destination owners drain inside.
use super::*;
use crate::allowance::allocation_tests::{AllocationStats, count_allocations};
use crate::budget::WorkingLedger;
use arrow_array::ArrayRef;
use arrow_array::builder::{Int32Builder, ListBuilder, MapBuilder, StringBuilder};
use arrow_schema::Field;
use std::sync::Arc;

#[derive(Default)]
struct Memory {
    checks: usize,
    stop_at: Option<usize>,
}
impl DeltaInput for Memory {
    type Error = &'static str;
    fn list_log(&mut self, _: DeltaListingLimits) -> Result<Vec<DeltaLogEntry>, Self::Error> {
        Err("semantic row copy cannot list sources")
    }
    fn capture(&mut self, _: &str, _: usize) -> Result<Arc<[u8]>, Self::Error> {
        Err("semantic row copy cannot capture sources")
    }
    fn checkpoint(&mut self) -> Result<(), Self::Error> {
        let at = self.checks;
        self.checks += 1;
        if self.stop_at == Some(at) {
            Err("original borrowed-row stop")
        } else {
            Ok(())
        }
    }
}

fn structure(name: &str, array: ArrayRef) -> StructArray {
    StructArray::from(vec![(
        Arc::new(Field::new(name, array.data_type().clone(), true)),
        array,
    )])
}
fn strings(values: &[Option<String>]) -> ListArray {
    let mut builder = ListBuilder::new(StringBuilder::new()).with_field(Arc::new(Field::new(
        "element",
        DataType::Utf8,
        true,
    )));
    for value in values {
        match value {
            Some(value) => builder.values().append_value(value),
            None => builder.values().append_null(),
        }
    }
    builder.append(true);
    builder.finish()
}
fn map(entries: &[(String, Option<String>)]) -> MapArray {
    let mut builder = MapBuilder::new(None, StringBuilder::new(), StringBuilder::new());
    for (key, value) in entries {
        builder.keys().append_value(key);
        match value {
            Some(value) => builder.values().append_value(value),
            None => builder.values().append_null(),
        }
    }
    builder.append(true).unwrap();
    builder.finish()
}
fn allowance(array: &dyn Array) -> u64 {
    let budget = DeltaOpenBudget::default();
    let ledger = WorkingLedger::new(&budget);
    let mut meter = Meter::new(&budget, &ledger);
    copy_allowance(array, 0, 0, &mut Memory::default(), &mut meter).unwrap()
}
fn assert_drained(stats: AllocationStats) {
    assert_eq!(stats.live_requested_bytes, 0, "{stats:?}");
    assert_eq!(stats.unmatched_deallocation_bytes, 0, "{stats:?}");
}
fn assert_fits(stats: AllocationStats, allowance: u64) {
    assert_drained(stats);
    assert!(
        stats.peak_requested_bytes as u64 <= allowance,
        "requested Layout peak {stats:?}; borrowed-row allowance {allowance}"
    );
}

#[test]
fn thousands_of_null_string_list_items_refuse_before_any_destination_reservation() {
    for field in ["readerFeatures", "partitionColumns"] {
        for null_at in [0, 2048, 4095] {
            let mut values = vec![Some("feature".to_owned()); 4096];
            if null_at == 0 {
                values.fill(None);
            } else {
                values[null_at] = None;
            }
            let array = structure(field, Arc::new(strings(&values)));
            let row = Row {
                array: &array,
                at: 0,
            };
            let before = LIST_COPY_RESERVATIONS.with(std::cell::Cell::get);
            let (result, stats) = count_allocations(|| row.strings::<&str>(field).map(drop));
            assert!(matches!(
                result,
                Err(DeltaError::Invalid {
                    subject: "checkpoint field",
                    reason: "null string List item"
                })
            ));
            assert_eq!(LIST_COPY_RESERVATIONS.with(std::cell::Cell::get), before);
            assert_eq!(stats.calls, 0, "{stats:?}");
            assert_eq!(stats.peak_requested_bytes, 0, "{stats:?}");
            assert_drained(stats);
        }
    }
}

#[test]
fn valid_string_list_slot_and_string_allocations_fit_the_borrowed_allowance() {
    for n in [0, 1, 11, 24, 4096] {
        let expected = (0..n)
            .map(|i| Some(format!("feature-{i}-中文")))
            .collect::<Vec<_>>();
        let list = strings(&expected);
        let admitted = allowance(&list);
        let array = structure("readerFeatures", Arc::new(list));
        let row = Row {
            array: &array,
            at: 0,
        };
        let (result, stats) = count_allocations(|| {
            let owned = row.strings::<&str>("readerFeatures")?;
            assert_eq!(owned.len(), expected.len());
            for (actual, expected) in owned.iter().zip(&expected) {
                assert_eq!(Some(actual.as_str()), expected.as_deref());
            }
            drop(owned);
            Ok::<_, DeltaError<&str>>(())
        });
        result.unwrap();
        assert_fits(stats, admitted);
    }
}

fn entries(n: usize, nullable: bool) -> Vec<(String, Option<String>)> {
    (0..n)
        .map(|i| {
            (
                format!("共同前缀-key-{i:04}"),
                if nullable && i % 3 == 1 {
                    None
                } else {
                    Some(format!("value-{i}-{}", "长内容".repeat(i % 13)))
                },
            )
        })
        .collect()
}

#[test]
fn format_options_use_one_map_and_fit_actual_allocation_peaks_at_node_boundaries() {
    for n in [0, 1, 11, 12, 23, 24, 1024] {
        let expected = entries(n, false);
        let source = map(&expected);
        let admitted = allowance(&source);
        let array = structure("options", Arc::new(source));
        let row = Row {
            array: &array,
            at: 0,
        };
        let (result, stats) = count_allocations(|| {
            let options = row.map_with("options", |value| {
                value
                    .map(DeltaJsonValue::string)
                    .ok_or_else(|| invalid::<&str>("checkpoint format", "null option value"))
            })?;
            assert_eq!(options.len(), expected.len());
            for (key, value) in &expected {
                assert_eq!(options.get(key).and_then(|v| v.as_str()), value.as_deref());
            }
            drop(options);
            Ok::<_, DeltaError<&str>>(())
        });
        result.unwrap();
        if n > 0 {
            assert!(stats.calls > 0, "{stats:?}");
            assert!(stats.max_request > 0, "{stats:?}");
        }
        assert_fits(stats, admitted);
    }
}

#[test]
fn nullable_string_maps_preserve_values_and_fit_actual_allocation_peaks() {
    for n in [0, 1, 11, 12, 23, 24, 1024] {
        let expected = entries(n, true);
        let source = map(&expected);
        let admitted = allowance(&source);
        let array = structure("partitionValues", Arc::new(source));
        let row = Row {
            array: &array,
            at: 0,
        };
        let (result, stats) = count_allocations(|| {
            let owned = row.map::<&str>("partitionValues")?;
            assert_eq!(owned.len(), expected.len());
            for (key, value) in &expected {
                assert_eq!(owned.get(key).map(Option::as_deref), Some(value.as_deref()));
            }
            drop(owned);
            Ok::<_, DeltaError<&str>>(())
        });
        result.unwrap();
        assert_fits(stats, admitted);
    }
}

#[test]
fn null_options_refuse_and_drop_preceding_owned_map_entries() {
    let mut expected = entries(24, false);
    expected[23].1 = None;
    let source = map(&expected);
    let admitted = allowance(&source);
    let array = structure("options", Arc::new(source));
    let row = Row {
        array: &array,
        at: 0,
    };
    let (result, stats) = count_allocations(|| {
        row.map_with("options", |value| {
            value
                .map(DeltaJsonValue::string)
                .ok_or_else(|| invalid::<&str>("checkpoint format", "null option value"))
        })
        .map(drop)
    });
    assert!(matches!(
        result,
        Err(DeltaError::Invalid {
            subject: "checkpoint format",
            reason: "null option value"
        })
    ));
    assert!(stats.calls > 0);
    assert_fits(stats, admitted);
}

#[test]
fn duplicate_map_keys_refuse_instead_of_replacing_a_prior_value() {
    let expected = vec![
        ("same".to_owned(), Some("first".to_owned())),
        ("same".to_owned(), Some("second".to_owned())),
    ];
    // Arrow maps need not have unique keys. The Delta semantic boundary does.
    let source = map(&expected);
    let admitted = allowance(&source);
    let array = structure("tags", Arc::new(source));
    let row = Row {
        array: &array,
        at: 0,
    };
    let (result, stats) = count_allocations(|| row.map::<&str>("tags").map(drop));
    assert!(matches!(
        result,
        Err(DeltaError::Invalid {
            subject: "checkpoint Map",
            reason: "duplicate key"
        })
    ));
    assert!(stats.calls > 0);
    assert_fits(stats, admitted);
}

#[test]
fn trusted_arrow_map_construction_refuses_a_nullable_null_key_before_semantic_reading() {
    let valid = map(&[("key".to_owned(), Some("value".to_owned()))]);
    let keys: ArrayRef = Arc::new(StringArray::from(vec![None::<&str>]));
    let values: ArrayRef = Arc::new(StringArray::from(vec![Some("value")]));
    let entries = StructArray::from(vec![
        (Arc::new(Field::new("key", DataType::Utf8, true)), keys),
        (Arc::new(Field::new("value", DataType::Utf8, true)), values),
    ]);
    // Use only the published checked constructor. A malformed MapArray cannot
    // be passed to Row by bypassing Arrow's non-nullable-key invariant.
    let result = MapArray::try_new(
        Arc::new(Field::new("entries", entries.data_type().clone(), false)),
        valid.offsets().clone(),
        entries,
        None,
        false,
    );
    assert!(result.is_err());
}

#[test]
fn wrong_map_value_type_refuses_before_allocating_a_destination() {
    let mut builder = MapBuilder::new(None, StringBuilder::new(), Int32Builder::new());
    builder.keys().append_value("key");
    builder.values().append_value(1);
    builder.append(true).unwrap();
    let array = structure("tags", Arc::new(builder.finish()));
    let row = Row {
        array: &array,
        at: 0,
    };
    let (result, stats) = count_allocations(|| row.map::<&str>("tags").map(drop));
    assert!(matches!(
        result,
        Err(DeltaError::Invalid {
            subject: "checkpoint field",
            reason: "expected string Map values"
        })
    ));
    assert_eq!(stats.calls, 0, "{stats:?}");
    assert_drained(stats);
}

#[test]
fn missing_null_wrong_type_and_negative_required_values_refuse_without_owned_copies() {
    let integer = structure("version", Arc::new(Int32Array::from(vec![Some(-1)])));
    let null_text = structure("id", Arc::new(StringArray::from(vec![None::<&str>])));
    let integer_row = Row {
        array: &integer,
        at: 0,
    };
    let null_row = Row {
        array: &null_text,
        at: 0,
    };
    let (errors, stats) = count_allocations(|| {
        [
            integer_row.text::<&str>("missing").map(drop).unwrap_err(),
            integer_row.text::<&str>("version").map(drop).unwrap_err(),
            integer_row
                .unsigned32::<&str>("version")
                .map(drop)
                .unwrap_err(),
            null_row.text::<&str>("id").map(drop).unwrap_err(),
        ]
    });
    assert!(matches!(errors[0], DeltaError::Invalid { .. }));
    assert!(matches!(
        errors[1],
        DeltaError::Invalid {
            reason: "expected UTF-8 string",
            ..
        }
    ));
    assert!(matches!(
        errors[2],
        DeltaError::Invalid {
            reason: "negative unsigned value",
            ..
        }
    ));
    assert!(matches!(
        errors[3],
        DeltaError::Invalid {
            reason: "required value is absent",
            ..
        }
    ));
    assert_eq!(stats.calls, 0, "{stats:?}");
    assert_drained(stats);
}

#[test]
fn every_borrowed_allowance_checkpoint_preserves_the_original_error_before_copying() {
    let source = map(&entries(24, true));
    let budget = DeltaOpenBudget::default();
    let ledger = WorkingLedger::new(&budget);
    let mut meter = Meter::new(&budget, &ledger);
    let mut baseline = Memory::default();
    copy_allowance(&source, 0, 0, &mut baseline, &mut meter).unwrap();
    assert!(baseline.checks > 24);
    for stop_at in 0..baseline.checks {
        let ledger = WorkingLedger::new(&budget);
        let mut meter = Meter::new(&budget, &ledger);
        let mut input = Memory {
            checks: 0,
            stop_at: Some(stop_at),
        };
        let (error, stats) = count_allocations(|| {
            copy_allowance(&source, 0, 0, &mut input, &mut meter).unwrap_err()
        });
        assert_eq!(
            error.into_input_error().unwrap(),
            "original borrowed-row stop"
        );
        assert_eq!(stats.calls, 0, "{stats:?}");
        assert_drained(stats);
        assert_eq!(meter.retained(), 0);
        assert_eq!(meter.temporary_bytes(), 0);
    }
}

fn null_strings() -> ListArray {
    let mut builder = ListBuilder::new(StringBuilder::new()).with_field(Arc::new(Field::new(
        "element",
        DataType::Utf8,
        true,
    )));
    builder.append(false);
    builder.finish()
}
fn null_map() -> MapArray {
    let mut builder = MapBuilder::new(None, StringBuilder::new(), StringBuilder::new());
    builder.append(false).unwrap();
    builder.finish()
}
fn absent_fields() -> StructArray {
    structure("other", Arc::new(StringArray::from(vec!["present"])))
}
fn assert_missing_required(error: DeltaError<&str>, field: &'static str) {
    assert!(matches!(
        error,
        DeltaError::Invalid {
            subject,
            reason: "required value is absent"
        } if subject == field
    ));
}

#[test]
fn missing_or_null_required_lists_refuse_without_an_empty_list_fallback_or_reservation() {
    for array in [
        absent_fields(),
        structure("partitionColumns", Arc::new(null_strings())),
    ] {
        let row = Row {
            array: &array,
            at: 0,
        };
        let before = LIST_COPY_RESERVATIONS.with(std::cell::Cell::get);
        let (result, stats) =
            count_allocations(|| row.required_strings::<&str>("partitionColumns").map(drop));
        assert_missing_required(result.unwrap_err(), "partitionColumns");
        assert_eq!(LIST_COPY_RESERVATIONS.with(std::cell::Cell::get), before);
        assert_eq!(stats.calls, 0, "{stats:?}");
        assert_drained(stats);
    }
    let array = structure("partitionColumns", Arc::new(strings(&[])));
    let row = Row {
        array: &array,
        at: 0,
    };
    let (result, stats) = count_allocations(|| {
        let items = row.required_strings::<&str>("partitionColumns")?;
        assert!(items.is_empty());
        drop(items);
        Ok::<_, DeltaError<&str>>(())
    });
    result.unwrap();
    assert_eq!(stats.calls, 0, "{stats:?}");
    assert_drained(stats);
}

#[test]
fn missing_or_null_required_maps_refuse_before_destination_allocation() {
    for name in ["options", "configuration", "partitionValues"] {
        for array in [absent_fields(), structure(name, Arc::new(null_map()))] {
            let row = Row {
                array: &array,
                at: 0,
            };
            let (result, stats) = count_allocations(|| row.required_map::<&str>(name).map(drop));
            assert_missing_required(result.unwrap_err(), name);
            assert_eq!(stats.calls, 0, "{stats:?}");
            assert_drained(stats);
            let mut conversions = 0;
            let (result, stats) = count_allocations(|| {
                row.required_map_with::<&str, _>(name, |value| {
                    conversions += 1;
                    Ok(value)
                })
                .map(drop)
            });
            assert_missing_required(result.unwrap_err(), name);
            assert_eq!(conversions, 0);
            assert_eq!(stats.calls, 0, "{stats:?}");
            assert_drained(stats);
        }
        let array = structure(name, Arc::new(map(&[])));
        let row = Row {
            array: &array,
            at: 0,
        };
        let (result, stats) = count_allocations(|| {
            let entries = row.required_map::<&str>(name)?;
            assert!(entries.is_empty());
            drop(entries);
            Ok::<_, DeltaError<&str>>(())
        });
        result.unwrap();
        assert_eq!(stats.calls, 0, "{stats:?}");
        assert_drained(stats);
    }
}

#[test]
fn optional_tags_keep_their_documented_empty_normalization_without_allocations() {
    for array in [absent_fields(), structure("tags", Arc::new(null_map()))] {
        let row = Row {
            array: &array,
            at: 0,
        };
        let (result, stats) = count_allocations(|| {
            let tags = row.map::<&str>("tags")?;
            assert!(tags.is_empty());
            drop(tags);
            Ok::<_, DeltaError<&str>>(())
        });
        result.unwrap();
        assert_eq!(stats.calls, 0, "{stats:?}");
        assert_drained(stats);
    }
}

#[test]
fn optional_feature_lists_preserve_absence_separately_from_an_explicit_empty_list() {
    for name in ["readerFeatures", "writerFeatures"] {
        for (array, expected_presence) in [
            (absent_fields(), false),
            (structure(name, Arc::new(null_strings())), false),
            (structure(name, Arc::new(strings(&[]))), true),
        ] {
            let row = Row {
                array: &array,
                at: 0,
            };
            let (result, stats) = count_allocations(|| {
                let features = row.optional_strings::<&str>(name)?;
                let presence = features.is_some();
                assert!(features.as_ref().is_none_or(Vec::is_empty));
                drop(features);
                Ok::<_, DeltaError<&str>>(presence)
            });
            assert_eq!(result.unwrap(), expected_presence);
            assert_eq!(stats.calls, 0, "{stats:?}");
            assert_drained(stats);
        }
    }
}

#[test]
fn schema_and_statistics_byte_limits_accept_exact_and_refuse_one_smaller_before_copying() {
    let budget = DeltaOpenBudget::default();
    for (name, ceiling, axis, optional) in [
        (
            "schemaString",
            budget.max_schema_bytes,
            DeltaLimit::SchemaBytes,
            false,
        ),
        (
            "stats",
            budget.max_stats_bytes,
            DeltaLimit::StatsBytes,
            true,
        ),
    ] {
        // The limit measures UTF-8 bytes; a multibyte source reaches exactly
        // 32 KiB without treating characters as bytes or allocating in probe.
        let mut text = "中".repeat(ceiling / 3);
        text.push_str(&"x".repeat(ceiling % 3));
        assert_eq!(text.len(), ceiling);
        let array = structure(name, Arc::new(StringArray::from(vec![text.as_str()])));
        let row = Row {
            array: &array,
            at: 0,
        };
        let admitted = allowance(array.column(0).as_ref());
        for (limit, succeeds) in [(ceiling, true), (ceiling - 1, false)] {
            let (result, stats) = count_allocations(|| {
                if optional {
                    let copied = row.optional_limited_text::<&str>(name, limit, axis)?;
                    let length = copied.as_ref().map_or(0, String::len);
                    if let Some(value) = &copied {
                        assert_eq!(value.as_str(), text.as_str());
                    }
                    drop(copied);
                    Ok::<_, DeltaError<&str>>(length)
                } else {
                    let copied = row.limited_text::<&str>(name, limit, axis)?;
                    assert_eq!(copied.as_str(), text.as_str());
                    let length = copied.len();
                    drop(copied);
                    Ok(length)
                }
            });
            if succeeds {
                assert_eq!(result.unwrap(), ceiling);
                assert!(stats.calls > 0);
                assert_fits(stats, admitted);
            } else {
                assert!(matches!(
                    result,
                    Err(DeltaError::Limit { axis: actual, limit: cap, attempted })
                        if actual == axis && cap == limit as u64 && attempted == ceiling as u64
                ));
                assert_eq!(stats.calls, 0, "{stats:?}");
                assert_drained(stats);
            }
        }
    }
}

#[test]
fn absent_or_null_optional_statistics_remain_absent_even_with_zero_byte_allowance() {
    for array in [
        absent_fields(),
        structure("stats", Arc::new(StringArray::from(vec![None::<&str>]))),
    ] {
        let row = Row {
            array: &array,
            at: 0,
        };
        let (result, stats) = count_allocations(|| {
            row.optional_limited_text::<&str>("stats", 0, DeltaLimit::StatsBytes)
                .map(|value| {
                    assert!(value.is_none());
                    drop(value);
                })
        });
        result.unwrap();
        assert_eq!(stats.calls, 0, "{stats:?}");
        assert_drained(stats);
    }
}

#[test]
fn field_specific_integer_widths_reject_coercion_without_allocating() {
    let narrow = structure("value", Arc::new(Int32Array::from(vec![7])));
    let wide = structure("value", Arc::new(Int64Array::from(vec![7])));
    let narrow_row = Row {
        array: &narrow,
        at: 0,
    };
    let wide_row = Row {
        array: &wide,
        at: 0,
    };
    let (errors, stats) = count_allocations(|| {
        assert_eq!(narrow_row.unsigned32::<&str>("value").unwrap(), 7);
        assert_eq!(wide_row.unsigned::<&str>("value").unwrap(), 7);
        assert_eq!(wide_row.signed::<&str>("value").unwrap(), 7);
        [
            narrow_row.signed::<&str>("value").unwrap_err(),
            narrow_row.unsigned::<&str>("value").unwrap_err(),
            wide_row.unsigned32::<&str>("value").unwrap_err(),
            wide_row.optional_unsigned32::<&str>("value").unwrap_err(),
        ]
    });
    for error in &errors[..2] {
        assert!(matches!(
            error,
            DeltaError::Invalid {
                reason: "expected signed INT64",
                ..
            }
        ));
    }
    for error in &errors[2..] {
        assert!(matches!(
            error,
            DeltaError::Invalid {
                reason: "expected signed INT32",
                ..
            }
        ));
    }
    assert_eq!(stats.calls, 0, "{stats:?}");
    assert_drained(stats);
}

#[test]
fn signed_transaction_versions_preserve_negative_int64_values_without_unsigned_coercion() {
    let array = structure("version", Arc::new(Int64Array::from(vec![-1, i64::MIN])));
    let (values, stats) = count_allocations(|| {
        let first = Row {
            array: &array,
            at: 0,
        };
        let second = Row {
            array: &array,
            at: 1,
        };
        assert!(matches!(
            first.unsigned::<&str>("version"),
            Err(DeltaError::Invalid { .. })
        ));
        assert_eq!(first.optional_signed::<&str>("version").unwrap(), Some(-1));
        [
            first.signed::<&str>("version").unwrap(),
            second.signed::<&str>("version").unwrap(),
        ]
    });
    assert_eq!(values, [-1, i64::MIN]);
    assert_eq!(stats.calls, 0, "{stats:?}");
    assert_drained(stats);
}

#[test]
fn required_field_errors_name_the_missing_property_without_allocating() {
    let source = absent_fields();
    let row = Row {
        array: &source,
        at: 0,
    };
    let ((configuration, modification_time), stats) = count_allocations(|| {
        (
            row.required_map::<&str>("configuration").unwrap_err(),
            row.signed::<&str>("modificationTime").unwrap_err(),
        )
    });
    assert!(matches!(
        configuration,
        DeltaError::Invalid {
            subject: "configuration",
            reason: "required value is absent",
        }
    ));
    assert!(matches!(
        modification_time,
        DeltaError::Invalid {
            subject: "modificationTime",
            reason: "required value is absent",
        }
    ));
    assert_eq!(stats.calls, 0);
    assert_drained(stats);
}

#[test]
fn original_optional_add_map_cell_distinguishes_absent_null_and_present_empty_without_allocations()
{
    for (array, present) in [
        (absent_fields(), false),
        (structure("tags", Arc::new(null_map())), false),
        (structure("tags", Arc::new(map(&[]))), true),
    ] {
        let row = Row {
            array: &array,
            at: 0,
        };
        let (result, allocations) = count_allocations(|| {
            let tags = row.optional_map::<&str>("tags")?;
            assert_eq!(tags.is_some(), present);
            assert!(tags.as_ref().is_none_or(BTreeMap::is_empty));
            drop(tags);
            Ok::<_, DeltaError<&str>>(())
        });
        result.unwrap();
        assert_eq!(allocations.calls, 0);
        assert_drained(allocations);
    }
}
