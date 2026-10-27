//! Included as a child of ocf_import::tests so these actual constructor tests
//! reuse its one ordinary-System observer and real canonical fixture writers.
use super::*;
use crate::official_quote::manifest as manifest_q;
use crate::source_control::OriginalCaptureControl;
use iceberg::spec::{ManifestStatus, NestedField, PrimitiveType, Schema as TableSchema, Type};
use prisena_capture::CaptureFailure;

fn metadata_from(fixture: &fixtures::Fixture) -> ManifestMetadata {
    // Trusted independent Apache-OCF/raw official oracle before this stage's
    // original-account quote interval. It supplies no native source authority.
    Manifest::parse_avro(&fixture.bytes)
        .unwrap()
        .metadata()
        .clone()
}
fn data_values(value: &mut Value) -> &mut Vec<(String, Value)> {
    let Value::Record(fields) = value else {
        panic!("fixture record");
    };
    let Value::Record(data) = &mut fields
        .iter_mut()
        .find(|(name, _)| name == "data_file")
        .unwrap()
        .1
    else {
        panic!("fixture data record");
    };
    data
}
fn metric_values_mut<'a>(data: &'a mut [(String, Value)], name: &str) -> &'a mut Vec<Value> {
    let Value::Union(_, values) = &mut data.iter_mut().find(|(key, _)| key == name).unwrap().1
    else {
        panic!("fixture metric union");
    };
    let Value::Array(values) = values.as_mut() else {
        panic!("fixture metric array");
    };
    values
}
fn metric_record(key: i32, bytes: Vec<u8>) -> Value {
    Value::Record(vec![
        ("key".into(), Value::Int(key)),
        ("value".into(), Value::Bytes(bytes)),
    ])
}
fn schema_json_field<'a>(
    record: &'a mut serde_json::Value,
    name: &str,
) -> &'a mut serde_json::Value {
    record
        .get_mut("fields")
        .unwrap()
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|field| field["name"] == name)
        .unwrap()
}
fn schema_json_data(record: &mut serde_json::Value) -> &mut serde_json::Value {
    schema_json_field(record, "data_file")
        .get_mut("type")
        .unwrap()
}
fn rich_fixture() -> (fixtures::Fixture, ManifestFile) {
    let (mut original, mut parent) =
        fixtures::empty_partition_fixture(FormatVersion::V2, true, Codec::Null);
    let mut writer = serde_json::to_value(&original.writer).unwrap();
    // Only a trusted fixture producer: physical bytes are written by the
    // official Apache Writer from this genuine complete schema and Values.
    let data = schema_json_data(&mut writer);
    schema_json_field(data, "partition")["type"]["fields"] = serde_json::json!([
        {"name":"dropped","type":{"type":"array","items":"bytes"}}
    ]);
    let data = schema_json_data(&mut writer);
    data["fields"].as_array_mut().unwrap().extend([
        serde_json::json!({"name":"equality_ids","type":["null",{"type":"array","items":"int"}],"default":null,"field-id":135}),
        serde_json::json!({"name":"referenced_data_file","type":["null","string"],"default":null,"field-id":143}),
        serde_json::json!({"name":"content_offset","type":["null","long"],"default":null,"field-id":144}),
        serde_json::json!({"name":"content_size_in_bytes","type":["null","long"],"default":null,"field-id":145}),
        serde_json::json!({"name":"first_row_id","type":["null","long"],"default":null,"field-id":142}),
    ]);
    for value in &mut original.values {
        let data = data_values(value);
        data.iter_mut()
            .find(|(name, _)| name == "partition")
            .unwrap()
            .1 = Value::Record(vec![(
            "dropped".into(),
            Value::Array(vec![
                Value::Bytes(vec![0, 255, 128]),
                Value::Bytes(vec![1, 2]),
            ]),
        )]);
        data.iter_mut()
            .find(|(name, _)| name == "key_metadata")
            .unwrap()
            .1 = Value::Union(1, Box::new(Value::Bytes(vec![0, 255, 128, 1])));
        data.extend([
            (
                "equality_ids".into(),
                Value::Union(
                    1,
                    Box::new(Value::Array(vec![Value::Int(1), Value::Int(2)])),
                ),
            ),
            (
                "referenced_data_file".into(),
                Value::Union(
                    1,
                    Box::new(Value::String("frozen:///origin-列.parquet".into())),
                ),
            ),
            (
                "content_offset".into(),
                Value::Union(1, Box::new(Value::Long(64))),
            ),
            (
                "content_size_in_bytes".into(),
                Value::Union(1, Box::new(Value::Long(128))),
            ),
            (
                "first_row_id".into(),
                Value::Union(0, Box::new(Value::Null)),
            ),
        ]);
    }
    let header = prisena_ocf::inspect(
        &mut std::io::Cursor::new(&original.bytes),
        original.bytes.len() as u64,
        &prisena_ocf::OcfOpenBudget::default(),
        &mut || Ok(()),
    )
    .unwrap();
    let metadata: Vec<_> = header
        .metadata
        .iter()
        .filter(|entry| !entry.key.starts_with("avro."))
        .map(|entry| (entry.key.as_str(), entry.value.clone()))
        .collect();
    let writer = Schema::parse_str(&writer.to_string()).unwrap();
    let fixture = fixtures::body(writer, original.values, &metadata, Codec::Null);
    parent.manifest_length = fixture.bytes.len() as i64;
    (fixture, parent)
}
fn seven_primitive_fixture() -> (fixtures::Fixture, ManifestFile) {
    let (mut original, mut parent) =
        fixtures::empty_partition_fixture(FormatVersion::V2, true, Codec::Null);
    let fields = [
        PrimitiveType::Boolean,
        PrimitiveType::Int,
        PrimitiveType::Long,
        PrimitiveType::Float,
        PrimitiveType::Double,
        PrimitiveType::String,
        PrimitiveType::Binary,
    ];
    let schema = Arc::new(
        TableSchema::builder()
            .with_fields(fields.into_iter().enumerate().map(|(index, primitive)| {
                Arc::new(NestedField::optional(
                    index as i32 + 1,
                    format!("field_{index}"),
                    Type::Primitive(primitive),
                ))
            }))
            .build()
            .unwrap(),
    );
    let metrics = || {
        vec![
            metric_record(1, Vec::new()), // upstream boolean keeps this as true
            metric_record(2, (-7i32).to_le_bytes().to_vec()),
            metric_record(3, (-3i32).to_le_bytes().to_vec()), // actual Long promotion
            metric_record(4, f32::from_bits(0x7fc0_0042).to_le_bytes().to_vec()),
            metric_record(5, (-0.0f32).to_le_bytes().to_vec()), // actual Double promotion
            metric_record(6, "列".as_bytes().to_vec()),
            metric_record(7, vec![0, 255, 128]),
        ]
    };
    for value in &mut original.values {
        let data = data_values(value);
        for name in ["lower_bounds", "upper_bounds"] {
            data.iter_mut().find(|(key, _)| key == name).unwrap().1 =
                Value::Union(1, Box::new(Value::Array(metrics())));
        }
    }
    let header = prisena_ocf::inspect(
        &mut std::io::Cursor::new(&original.bytes),
        original.bytes.len() as u64,
        &prisena_ocf::OcfOpenBudget::default(),
        &mut || Ok(()),
    )
    .unwrap();
    let mut metadata: Vec<_> = header
        .metadata
        .iter()
        .filter(|entry| !entry.key.starts_with("avro."))
        .map(|entry| (entry.key.as_str(), entry.value.clone()))
        .collect();
    metadata
        .iter_mut()
        .find(|(key, _)| *key == "schema")
        .unwrap()
        .1 = serde_json::to_vec(&schema).unwrap();
    let fixture = fixtures::body(original.writer, original.values, &metadata, Codec::Null);
    parent.manifest_length = fixture.bytes.len() as i64;
    (fixture, parent)
}
fn check_positive(fixture: fixtures::Fixture, parent: ManifestFile) {
    let raw = Manifest::parse_avro(&fixture.bytes).unwrap();
    for (snapshot_id, sequence) in [(99, 7), (100, 8)] {
        let mut parent = parent.clone();
        parent.added_snapshot_id = snapshot_id;
        parent.sequence_number = sequence;
        let metadata = raw.metadata().clone();
        let values = fixture.values.clone();
        let (q, requests) =
            observed(|| manifest_q::quote(&fixture.writer, &metadata, &values, &parent));
        let q = q.unwrap();
        assert!(q.total > 1);
        assert_eq!(
            q.new_schema_cache_bytes == 0,
            metadata.partition_spec.fields().is_empty()
        );
        assert_eq!(requests.requested, 0);
        assert_eq!(requests.count, 0);
        let original = exact_source_quote_runtime(q.total as u64);
        let mut current = OriginalCaptureControl::fixture(original.clone());
        let (permit, requests) = observed(|| {
            current.reserve_official(OfficialInput::Manifest {
                writer: &fixture.writer,
                metadata: &metadata,
                values: &values,
                parent: &parent,
            })
        });
        let permit = permit.unwrap();
        assert_eq!(requests.requested, 0);
        assert_eq!(requests.count, 0);
        assert_eq!(original.progress().working_bytes, q.total as u64);
        let (actual, requests) =
            observed(|| checked_records::manifest(&fixture.writer, metadata, values, &parent));
        let actual = actual.unwrap();
        assert!(requests.count > 0);
        assert!(
            requests.requested <= q.total,
            "actual Manifest requests {} exceed source q {}",
            requests.requested,
            q.total
        );
        assert_eq!(actual.metadata(), raw.metadata());
        assert_eq!(actual.entries().len(), raw.entries().len());
        for (entry, raw) in actual.entries().iter().zip(raw.entries()) {
            assert_eq!(entry.data_file(), raw.data_file());
            if actual.metadata().schema.as_struct().fields().len() == 7 {
                let bounds = entry.data_file().lower_bounds();
                assert_eq!(
                    bounds[&4].to_bytes().unwrap().as_slice(),
                    f32::from_bits(0x7fc0_0042).to_le_bytes().as_slice()
                );
                assert_eq!(
                    bounds[&3].to_bytes().unwrap().as_slice(),
                    (-3i64).to_le_bytes().as_slice()
                );
                assert_eq!(
                    bounds[&5].to_bytes().unwrap().as_slice(),
                    (-0.0f64).to_le_bytes().as_slice()
                );
                assert_eq!(bounds[&6].to_bytes().unwrap().as_slice(), "列".as_bytes());
                assert_eq!(bounds[&7].to_bytes().unwrap().as_slice(), &[0, 255, 128]);
            }
            assert_eq!(entry.snapshot_id(), raw.snapshot_id().or(Some(snapshot_id)));
            let inherit = raw.status == ManifestStatus::Added || sequence == 0;
            assert_eq!(
                entry.sequence_number(),
                raw.sequence_number().or(inherit.then_some(sequence))
            );
            assert_eq!(
                entry.file_sequence_number,
                raw.file_sequence_number.or(inherit.then_some(sequence))
            );
        }
        // Bare stock Arc aliases have no attached payment. The caller keeps
        // the ORIGINAL permit past the real last alias Drop, never a new pool.
        let alias = actual.entries()[0].clone();
        drop(actual);
        assert_eq!(original.progress().working_bytes, q.total as u64);
        drop(alias);
        drop(permit);
        assert_eq!(original.progress().working_bytes, 0);
        assert_eq!(original.progress().outstanding_reservations, 0);
    }
}
#[test]
fn actual_v1_v2_both_nullable_orders_manifest_q_cover_all_requests_and_original_parent_inheritance()
{
    for version in [FormatVersion::V1, FormatVersion::V2] {
        for null_first in [true, false] {
            let (fixture, parent) =
                fixtures::empty_partition_fixture(version, null_first, Codec::Null);
            check_positive(fixture, parent);
        }
    }
}
#[test]
fn typed_bounds_boolean_integer_promotions_float_bits_utf8_binary_use_actual_datum_rules() {
    let (fixture, parent) = seven_primitive_fixture();
    check_positive(fixture, parent);
}
#[test]
fn dropped_writer_partition_data_and_optional_keys_equality_reference_fields_are_paid() {
    let (fixture, parent) = rich_fixture();
    let metadata = metadata_from(&fixture);
    let q = manifest_q::quote(&fixture.writer, &metadata, &fixture.values, &parent).unwrap();
    assert!(q.raw_partition_projection > 0);
    assert!(q.key_metadata_copy > 0);
    check_positive(fixture, parent);
}
#[test]
fn actual_original_control_manifest_q_minus_one_refuses_before_normalizer_without_allocating() {
    let (fixture, parent) = fixtures::empty_partition_fixture(FormatVersion::V2, true, Codec::Null);
    let metadata = metadata_from(&fixture);
    let q = manifest_q::quote(&fixture.writer, &metadata, &fixture.values, &parent)
        .unwrap()
        .total as u64;
    assert!(q > 1);
    let original = exact_source_quote_runtime(q - 1);
    let mut current = OriginalCaptureControl::fixture(original.clone());
    let (result, requests) = observed(|| {
        current.reserve_official(OfficialInput::Manifest {
            writer: &fixture.writer,
            metadata: &metadata,
            values: &fixture.values,
            parent: &parent,
        })
    });
    assert!(matches!(
        result,
        Err(crate::source_control::SourceControlFailure::Runtime(
            CaptureFailure::LimitExceeded { .. }
        ))
    ));
    assert_eq!(requests.requested, 0);
    assert_eq!(requests.count, 0);
    assert_eq!(original.progress().working_bytes, 0);
    assert_eq!(original.progress().outstanding_reservations, 0);
    // checked_records::manifest is deliberately never invoked after refusal.
}
#[test]
fn malformed_metrics_and_evolved_bounds_refuse_before_official_typed_failures() {
    for case in 0..5 {
        let (mut fixture, parent) =
            fixtures::empty_partition_fixture(FormatVersion::V2, true, Codec::Null);
        let metadata = metadata_from(&fixture);
        let data = data_values(&mut fixture.values[0]);
        match case {
            0 => {
                let values = metric_values_mut(data, "column_sizes");
                let duplicate = values[0].clone();
                values[1] = duplicate;
            }
            1 => {
                let Value::Record(fields) = &mut metric_values_mut(data, "column_sizes")[0] else {
                    panic!("metric");
                };
                fields.iter_mut().find(|(key, _)| key == "value").unwrap().1 = Value::Long(-1);
            }
            2 => {
                let Value::Record(fields) = &mut metric_values_mut(data, "lower_bounds")[1] else {
                    panic!("metric");
                };
                fields.iter_mut().find(|(key, _)| key == "value").unwrap().1 =
                    Value::Bytes(vec![0]);
            }
            3 => {
                let Value::Record(fields) = &mut metric_values_mut(data, "lower_bounds")[0] else {
                    panic!("metric");
                };
                fields.iter_mut().find(|(key, _)| key == "value").unwrap().1 =
                    Value::Bytes(vec![255]);
            }
            4 => {
                let Value::Record(fields) = &mut metric_values_mut(data, "lower_bounds")[0] else {
                    panic!("metric");
                };
                fields.iter_mut().find(|(key, _)| key == "key").unwrap().1 = Value::Int(2048);
            }
            _ => unreachable!(),
        }
        let (result, requests) =
            observed(|| manifest_q::quote(&fixture.writer, &metadata, &fixture.values, &parent));
        assert!(result.is_err());
        assert_eq!(requests.requested, 0);
        assert_eq!(requests.count, 0);
    }
}

#[test]
fn unknown_count_ids_remain_evolution_without_entering_reserved_bound_caches() {
    let (mut original, mut parent) =
        fixtures::empty_partition_fixture(FormatVersion::V2, true, Codec::Null);
    for value in &mut original.values {
        let Value::Record(fields) = &mut metric_values_mut(data_values(value), "column_sizes")[0]
        else {
            panic!("metric");
        };
        fields.iter_mut().find(|(key, _)| key == "key").unwrap().1 = Value::Int(2048);
    }
    let header = prisena_ocf::inspect(
        &mut std::io::Cursor::new(&original.bytes),
        original.bytes.len() as u64,
        &prisena_ocf::OcfOpenBudget::default(),
        &mut || Ok(()),
    )
    .unwrap();
    let metadata: Vec<_> = header
        .metadata
        .iter()
        .filter(|entry| !entry.key.starts_with("avro."))
        .map(|entry| (entry.key.as_str(), entry.value.clone()))
        .collect();
    let fixture = fixtures::body(original.writer, original.values, &metadata, Codec::Null);
    parent.manifest_length = fixture.bytes.len() as i64;
    check_positive(fixture, parent);
}

#[test]
fn actual_v1_v2_identity_partition_normalizers_pay_derived_type_typed_struct_and_original_q_minus_one()
 {
    for version in [FormatVersion::V1, FormatVersion::V2] {
        let (fixture, parent) = fixtures::manifest_fixture(version, true, Codec::Null);
        let metadata = metadata_from(&fixture);
        let quote =
            manifest_q::quote(&fixture.writer, &metadata, &fixture.values, &parent).unwrap();
        assert!(quote.new_schema_cache_bytes > 0 && quote.typed_partition_stores > 0);
        let short = exact_source_quote_runtime(quote.total as u64 - 1);
        let mut control = OriginalCaptureControl::fixture(short.clone());
        let (refused, sample) = observed(|| {
            control.reserve_official(OfficialInput::Manifest {
                writer: &fixture.writer,
                metadata: &metadata,
                values: &fixture.values,
                parent: &parent,
            })
        });
        assert!(refused.is_err());
        assert_eq!((sample.count, sample.requested), (0, 0));
        assert_eq!(short.progress().working_bytes, 0);
        check_positive(fixture, parent);
    }
}
