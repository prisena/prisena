//! Trusted-fixture differential/refusal tests of the public normalization seam.
use std::sync::Arc;

use apache_avro::types::Value;
use apache_avro::{Reader, Writer};
use serde_json::json;

use apache_avro::Schema as AvroSchema;
use iceberg::ErrorKind;
use iceberg::spec::checked_records::*;
use iceberg::spec::{FormatVersion, Manifest, ManifestFile, ManifestList, ManifestMetadata, Type};
use iceberg::spec::{
    ManifestContentType, NestedField, PartitionSpec, PrimitiveType, Schema, Transform,
};

fn record(fields: impl IntoIterator<Item = (&'static str, Value)>) -> Value {
    Value::Record(fields.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())
}

fn nullable(value: Option<i64>) -> Value {
    match value {
        Some(value) => Value::Union(1, Box::new(Value::Long(value))),
        None => Value::Union(0, Box::new(Value::Null)),
    }
}

fn metadata(version: FormatVersion) -> ManifestMetadata {
    let schema = Arc::new(
        Schema::builder()
            .with_fields(vec![
                Arc::new(NestedField::optional(
                    1,
                    "id",
                    Type::Primitive(PrimitiveType::Long),
                )),
                Arc::new(NestedField::optional(
                    2,
                    "region",
                    Type::Primitive(PrimitiveType::String),
                )),
            ])
            .build()
            .unwrap(),
    );
    let partition_spec = PartitionSpec::builder(schema.clone())
        .add_partition_field("region", "region", Transform::Identity)
        .unwrap()
        .build()
        .unwrap();
    ManifestMetadata {
        schema,
        schema_id: 0,
        partition_spec,
        format_version: version,
        content: ManifestContentType::Data,
    }
}

fn parent(snapshot: i64, sequence: i64) -> ManifestFile {
    ManifestFile {
        manifest_path: "frozen:///manifest.avro".to_owned(),
        manifest_length: 0,
        partition_spec_id: 0,
        content: ManifestContentType::Data,
        sequence_number: sequence,
        min_sequence_number: 0,
        added_snapshot_id: snapshot,
        added_files_count: Some(1),
        existing_files_count: Some(0),
        deleted_files_count: Some(0),
        added_rows_count: Some(2),
        existing_rows_count: Some(0),
        deleted_rows_count: Some(0),
        partitions: None,
        key_metadata: None,
        first_row_id: None,
    }
}

fn entry_schema(version: FormatVersion) -> AvroSchema {
    let mut fields = vec![json!({"name":"status","type":"int"})];
    if version == FormatVersion::V1 {
        fields.push(json!({"name":"snapshot_id","type":"long"}));
    } else {
        for name in ["snapshot_id", "sequence_number", "file_sequence_number"] {
            fields.push(json!({"name":name,"type":["null","long"],"default":null}));
        }
    }
    fields.push(json!({"name":"data_file","type":{"type":"record","name":"different_file_name","fields":[
        {"name":"file_path","type":"string"}, {"name":"file_format","type":"string"},
        {"name":"partition","type":{"type":"record","name":"different_partition_name","fields":[
            {"name":"extra","type":"string"}, {"name":"region","type":"string"}]}},
        {"name":"record_count","type":"long"}, {"name":"file_size_in_bytes","type":"long"},
        {"name":"value_counts","type":["null",{"type":"array","items":{"type":"record","name":"counts","fields":[
            {"name":"key","type":"int"}, {"name":"value","type":"long"}]}}],"default":null},
        {"name":"lower_bounds","type":["null",{"type":"array","items":{"type":"record","name":"bounds","fields":[
            {"name":"key","type":"int"}, {"name":"value","type":"bytes"}]}}],"default":null}
    ]}}));
    AvroSchema::parse_str(
        &json!({"type":"record","name":"writer_entry_name","fields":fields}).to_string(),
    )
    .unwrap()
}

fn entry_value(
    version: FormatVersion,
    status: i32,
    snapshot: Option<i64>,
    sequence: Option<i64>,
) -> Value {
    let mut fields = vec![("status", Value::Int(status))];
    fields.push((
        "snapshot_id",
        if version == FormatVersion::V1 {
            Value::Long(snapshot.unwrap())
        } else {
            nullable(snapshot)
        },
    ));
    if version == FormatVersion::V2 {
        fields.push(("sequence_number", nullable(sequence)));
        fields.push(("file_sequence_number", nullable(sequence)));
    }
    fields.push((
        "data_file",
        record([
            (
                "file_path",
                Value::String("frozen:///part.parquet".to_owned()),
            ),
            ("file_format", Value::String("PARQUET".to_owned())),
            (
                "partition",
                record([
                    ("extra", Value::String("dropped".to_owned())),
                    ("region", Value::String("east".to_owned())),
                ]),
            ),
            ("record_count", Value::Long(2)),
            ("file_size_in_bytes", Value::Long(1024)),
            ("value_counts", Value::Union(0, Box::new(Value::Null))),
            ("lower_bounds", Value::Union(0, Box::new(Value::Null))),
        ]),
    ));
    record(fields)
}

fn bytes(schema: &AvroSchema, values: &[Value], meta: Option<&ManifestMetadata>) -> Vec<u8> {
    let mut writer = Writer::new(schema, Vec::new()).unwrap();
    if let Some(meta) = meta {
        writer
            .add_user_metadata(
                "schema".to_owned(),
                serde_json::to_vec(&meta.schema).unwrap(),
            )
            .unwrap();
        writer
            .add_user_metadata("schema-id".to_owned(), b"0")
            .unwrap();
        writer
            .add_user_metadata(
                "partition-spec".to_owned(),
                serde_json::to_vec(meta.partition_spec.fields()).unwrap(),
            )
            .unwrap();
        writer
            .add_user_metadata("partition-spec-id".to_owned(), b"0")
            .unwrap();
        writer
            .add_user_metadata(
                "format-version".to_owned(),
                serde_json::to_vec(&meta.format_version).unwrap(),
            )
            .unwrap();
        writer
            .add_user_metadata("content".to_owned(), b"data")
            .unwrap();
    }
    for value in values {
        writer.append_value_ref(value).unwrap();
    }
    writer.into_inner().unwrap()
}

async fn raw_entries(
    schema: &AvroSchema,
    values: &[Value],
    meta: &ManifestMetadata,
    parent: &ManifestFile,
) -> Manifest {
    let fixture = super::exact_snapshot_query::build_fixture().await;
    let encoded = bytes(schema, values, Some(meta));
    let inventory = crate::frozen_storage::FrozenInventory::new(std::collections::BTreeMap::from(
        [(parent.manifest_path.clone(), bytes::Bytes::from(encoded))],
    ));
    let table = super::exact_snapshot_query::cache_disabled_static_table(
        fixture.metadata,
        iceberg::TableIdent::from_strs(["prisena", "normalizer_oracle"]).unwrap(),
        inventory.file_io(),
    );
    table.manifest_reader().read(parent).await.unwrap()
}

#[tokio::test]
async fn checked_v1_v2_match_actual_raw_reader_and_each_parent_occurrence() {
    for version in [FormatVersion::V1, FormatVersion::V2] {
        let writer = entry_schema(version);
        for status in [0, 1, 2] {
            for snapshot in [None, Some(33)] {
                if version == FormatVersion::V1 && snapshot.is_none() {
                    continue;
                }
                for sequence in [None, Some(5)] {
                    let values = vec![entry_value(version, status, snapshot, sequence)];
                    for occurrence in [parent(41, 0), parent(99, 7)] {
                        let expected =
                            raw_entries(&writer, &values, &metadata(version), &occurrence).await;
                        let actual =
                            manifest(&writer, metadata(version), values.clone(), &occurrence)
                                .unwrap();
                        assert_eq!(
                            actual, expected,
                            "version={version:?} status={status} parent={occurrence:?}"
                        );
                    }
                }
            }
        }
    }
}

fn replace_metric(value: &mut Value, name: &str, metric: Value) {
    let Value::Record(fields) = value else {
        panic!("fixture")
    };
    let Value::Record(fields) = &mut fields.iter_mut().find(|(k, _)| k == "data_file").unwrap().1
    else {
        panic!("fixture")
    };
    fields.iter_mut().find(|(k, _)| k == name).unwrap().1 = Value::Union(1, Box::new(metric));
}

#[tokio::test]
async fn raw_duplicate_and_negative_metrics_refuse_before_upstream_lossy_maps() {
    let schema = entry_schema(FormatVersion::V2);
    for metrics in [vec![(1, 2), (1, 3)], vec![(1, -1)]] {
        let mut value = entry_value(FormatVersion::V2, 1, None, None);
        replace_metric(
            &mut value,
            "value_counts",
            Value::Array(
                metrics
                    .into_iter()
                    .map(|(k, v)| record([("key", Value::Int(k)), ("value", Value::Long(v))]))
                    .collect(),
            ),
        );
        // The unchanged legacy oracle accepts and overwrites/ignores these.
        raw_entries(
            &schema,
            std::slice::from_ref(&value),
            &metadata(FormatVersion::V2),
            &parent(99, 7),
        )
        .await;
        assert!(
            manifest(
                &schema,
                metadata(FormatVersion::V2),
                vec![value],
                &parent(99, 7)
            )
            .is_err()
        );
    }
}

#[tokio::test]
async fn unknown_bound_id_is_evolution_but_known_typed_bound_is_checked() {
    let schema = entry_schema(FormatVersion::V2);
    for (key, bytes, accepted) in [
        (999, vec![0xff], true),
        (1, vec![1, 2, 3], false),
        (1, 5_i64.to_le_bytes().to_vec(), true),
    ] {
        let mut value = entry_value(FormatVersion::V2, 1, None, None);
        replace_metric(
            &mut value,
            "lower_bounds",
            Value::Array(vec![record([
                ("key", Value::Int(key)),
                ("value", Value::Bytes(bytes)),
            ])]),
        );
        let actual = manifest(
            &schema,
            metadata(FormatVersion::V2),
            vec![value.clone()],
            &parent(99, 7),
        );
        assert_eq!(actual.is_ok(), accepted);
        if accepted {
            assert_eq!(
                actual.unwrap(),
                raw_entries(
                    &schema,
                    &[value],
                    &metadata(FormatVersion::V2),
                    &parent(99, 7)
                )
                .await
            );
        }
    }
}

#[test]
fn list_v1_uses_actual_canonical_reader_resolution_and_defaults() {
    // This evolved writer omits optional counts. Upstream's v1 canonical
    // resolver, not a local default implementation, supplies them.
    let schema = AvroSchema::parse_str(
        r#"{"type":"record","name":"manifest_file","fields":[
        {"name":"manifest_path","type":"string"},{"name":"manifest_length","type":"long"},
        {"name":"partition_spec_id","type":"int"},{"name":"added_snapshot_id","type":"long"}
    ]}"#,
    )
    .unwrap();
    let values = vec![record([
        (
            "manifest_path",
            Value::String("frozen:///manifest.avro".to_owned()),
        ),
        ("manifest_length", Value::Long(1024)),
        ("partition_spec_id", Value::Int(0)),
        ("added_snapshot_id", Value::Long(99)),
    ])];
    let encoded = bytes(&schema, &values, None);
    let oracle = ManifestList::parse_with_version(&encoded, FormatVersion::V1).unwrap();
    assert_eq!(
        manifest_list(&schema, values, FormatVersion::V1).unwrap(),
        oracle
    );
}

#[test]
fn profile_explicitly_refuses_logical_raw_width_uuid_and_ambiguous_unions() {
    for field in [
        json!({"type":"bytes","logicalType":"decimal","precision":8,"scale":2}),
        json!({"type":"string","logicalType":"uuid"}),
        json!(["null", "long", "string"]),
        json!({"type":"fixed","name":"fixed_bytes","size":4}),
        json!({"type":"int","logicalType":"date"}),
    ] {
        let schema = AvroSchema::parse_str(
            &json!({"type":"record","name":"profile","fields":[{"name":"x","type":field}]})
                .to_string(),
        )
        .unwrap();
        let error = validate_writer_profile(&schema).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::FeatureUnsupported);
    }
    for field in [json!(["null", "long"]), json!(["long", "null"])] {
        let schema = AvroSchema::parse_str(
            &json!({"type":"record","name":"profile","fields":[{"name":"x","type":field}]})
                .to_string(),
        )
        .unwrap();
        validate_writer_profile(&schema).unwrap();
    }
}

#[test]
fn malformed_values_duplicate_fields_and_v3_refuse_without_raw_fallback() {
    let schema = entry_schema(FormatVersion::V2);
    let mut duplicate = entry_value(FormatVersion::V2, 1, None, None);
    let Value::Record(fields) = &mut duplicate else {
        panic!("fixture")
    };
    fields.push(("status".to_owned(), Value::Int(0)));
    assert!(
        manifest(
            &schema,
            metadata(FormatVersion::V2),
            vec![duplicate],
            &parent(99, 7)
        )
        .is_err()
    );
    assert!(
        manifest(
            &schema,
            metadata(FormatVersion::V2),
            vec![Value::Null],
            &parent(99, 7)
        )
        .is_err()
    );
    assert_eq!(
        manifest(&schema, metadata(FormatVersion::V3), vec![], &parent(99, 7))
            .unwrap_err()
            .kind(),
        ErrorKind::FeatureUnsupported
    );
    assert_eq!(
        manifest_list(&schema, vec![], FormatVersion::V3)
            .unwrap_err()
            .kind(),
        ErrorKind::FeatureUnsupported
    );
}

#[test]
fn fixture_values_are_the_values_of_the_exact_writer_schema_not_an_arrow_reencoding() {
    let schema = entry_schema(FormatVersion::V2);
    let values = vec![entry_value(FormatVersion::V2, 1, None, None)];
    let encoded = bytes(&schema, &values, Some(&metadata(FormatVersion::V2)));
    let reader = Reader::new(encoded.as_slice()).unwrap();
    assert_eq!(reader.writer_schema(), &schema);
    assert_eq!(
        reader.collect::<std::result::Result<Vec<_>, _>>().unwrap(),
        values
    );
}

#[test]
fn list_v2_legacy_count_aliases_and_required_field_refusals_match_raw_reader() {
    let fields = vec![
        json!({"name":"manifest_path","type":"string"}),
        json!({"name":"manifest_length","type":"long"}),
        json!({"name":"partition_spec_id","type":"int"}),
        json!({"name":"added_snapshot_id","type":"long"}),
        json!({"name":"added_data_files_count","type":"int"}),
        json!({"name":"existing_data_files_count","type":"int"}),
        json!({"name":"deleted_data_files_count","type":"int"}),
        json!({"name":"added_rows_count","type":"long"}),
        json!({"name":"existing_rows_count","type":"long"}),
        json!({"name":"deleted_rows_count","type":"long"}),
    ];
    let value = record([
        (
            "manifest_path",
            Value::String("frozen:///manifest.avro".into()),
        ),
        ("manifest_length", Value::Long(1024)),
        ("partition_spec_id", Value::Int(0)),
        ("added_snapshot_id", Value::Long(99)),
        ("added_data_files_count", Value::Int(1)),
        ("existing_data_files_count", Value::Int(0)),
        ("deleted_data_files_count", Value::Int(0)),
        ("added_rows_count", Value::Long(2)),
        ("existing_rows_count", Value::Long(0)),
        ("deleted_rows_count", Value::Long(0)),
    ]);
    let schema = AvroSchema::parse_str(
        &json!({"type":"record","name":"different_list_record","fields":fields}).to_string(),
    )
    .unwrap();
    let encoded = bytes(&schema, std::slice::from_ref(&value), None);
    assert_eq!(
        manifest_list(&schema, vec![value.clone()], FormatVersion::V2).unwrap(),
        ManifestList::parse_with_version(&encoded, FormatVersion::V2).unwrap()
    );
    for missing in [
        "manifest_path",
        "manifest_length",
        "partition_spec_id",
        "added_snapshot_id",
        "added_data_files_count",
        "existing_data_files_count",
        "deleted_data_files_count",
        "added_rows_count",
        "existing_rows_count",
        "deleted_rows_count",
    ] {
        let mut omitted_fields = fields.clone();
        omitted_fields.retain(|field| field["name"] != missing);
        let writer = AvroSchema::parse_str(
            &json!({"type":"record","name":"different_list_record","fields":omitted_fields})
                .to_string(),
        )
        .unwrap();
        let Value::Record(mut values) = value.clone() else {
            panic!("fixture")
        };
        values.retain(|(name, _)| name != missing);
        let values = vec![Value::Record(values)];
        let encoded = bytes(&writer, &values, None);
        assert!(
            ManifestList::parse_with_version(&encoded, FormatVersion::V2).is_err(),
            "raw {missing}"
        );
        assert!(
            manifest_list(&writer, values, FormatVersion::V2).is_err(),
            "checked {missing}"
        );
    }
}

#[test]
fn complete_input_preserves_writer_field_absence_order_and_union_discriminator() {
    let writer = entry_schema(FormatVersion::V2);
    let valid = entry_value(FormatVersion::V2, 1, None, None);
    for variant in 0..4 {
        let Value::Record(mut fields) = valid.clone() else {
            panic!("fixture")
        };
        match variant {
            0 => fields.retain(|(name, _)| name != "snapshot_id"),
            1 => {
                fields
                    .iter_mut()
                    .find(|(name, _)| name == "snapshot_id")
                    .unwrap()
                    .1 = Value::Null
            }
            2 => {
                fields
                    .iter_mut()
                    .find(|(name, _)| name == "snapshot_id")
                    .unwrap()
                    .1 = Value::Union(2, Box::new(Value::Long(1)))
            }
            3 => fields.swap(0, 1),
            _ => unreachable!(),
        }
        // The first two are permitted by Apache Value::validate; they are not
        // complete faithful writer rows. A future Arrow bridge must not invent
        // nullable defaults or drop the actual discriminant to pass this seam.
        if variant < 2 {
            assert!(Value::Record(fields.clone()).validate(&writer));
        }
        assert!(
            manifest(
                &writer,
                metadata(FormatVersion::V2),
                vec![Value::Record(fields)],
                &parent(99, 7)
            )
            .is_err()
        );
    }
}
