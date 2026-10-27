//! Original trusted V1/V2 fixture writers, reused from the independent source
//! harness for native bridge tests. No decoder, source/row authority or
//! production constructor allowance is supplied by this test-only module.
use std::sync::Arc;

use apache_avro::types::Value;
use apache_avro::{Codec, Schema as ApacheSchema, Writer};
use iceberg::spec::{
    FormatVersion, ManifestContentType, ManifestFile, NestedField, PartitionSpec, PrimitiveType,
    Schema, Transform, Type,
};
use serde_json::{Value as JsonValue, json};

pub(crate) struct Fixture {
    pub writer: ApacheSchema,
    pub values: Vec<Value>,
    pub bytes: Vec<u8>,
}

pub(crate) fn body(
    writer: ApacheSchema,
    values: Vec<Value>,
    metadata: &[(&str, Vec<u8>)],
    codec: Codec,
) -> Fixture {
    let bytes = {
        let mut output = Writer::with_codec(&writer, Vec::new(), codec)
            .expect("trusted fixture writer schema must resolve");
        for (key, value) in metadata {
            output
                .add_user_metadata((*key).to_owned(), value)
                .expect("trusted fixture metadata precedes every record");
        }
        for value in &values {
            output
                .append_value_ref(value)
                .expect("trusted fixture Value must match its original writer schema");
        }
        output.into_inner().expect("trusted fixture must flush")
    };
    Fixture {
        writer,
        values,
        bytes,
    }
}

fn record(fields: impl IntoIterator<Item = (&'static str, Value)>) -> Value {
    Value::Record(
        fields
            .into_iter()
            .map(|(name, value)| (name.to_owned(), value))
            .collect(),
    )
}

fn field(name: &str, schema: JsonValue, id: i32) -> JsonValue {
    json!({"name":name, "type":schema, "field-id":id})
}

fn optional(name: &str, schema: JsonValue, id: i32, null_first: bool) -> JsonValue {
    let branches = if null_first {
        json!(["null", schema])
    } else {
        json!([schema, "null"])
    };
    let mut result = field(name, branches, id);
    if null_first {
        result["default"] = JsonValue::Null;
    }
    result
}

fn nullable(value: Option<Value>, null_first: bool) -> Value {
    let (index, value) = match value {
        Some(value) => (u32::from(null_first), value),
        None => (u32::from(!null_first), Value::Null),
    };
    Value::Union(index, Box::new(value))
}

fn parse_schema(schema: JsonValue) -> ApacheSchema {
    ApacheSchema::parse_str(&schema.to_string()).expect("trusted original writer schema must parse")
}

fn table_metadata(version: FormatVersion, partitioned: bool) -> Vec<(&'static str, Vec<u8>)> {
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
            .expect("trusted Iceberg table schema"),
    );
    let spec = PartitionSpec::builder(schema.clone());
    let spec = if partitioned {
        spec.add_partition_field("region", "region", Transform::Identity)
            .expect("trusted identity partition")
    } else {
        spec
    }
    .build()
    .expect("trusted Iceberg partition spec");
    vec![
        ("schema", serde_json::to_vec(&schema).unwrap()),
        ("schema-id", b"0".to_vec()),
        ("partition-spec", serde_json::to_vec(spec.fields()).unwrap()),
        ("partition-spec-id", b"0".to_vec()),
        ("format-version", serde_json::to_vec(&version).unwrap()),
        ("content", b"data".to_vec()),
    ]
}

fn metric_schema(name: &str, value: &str, key_id: i32, value_id: i32) -> JsonValue {
    json!({
        "type":"array", "logicalType":"map",
        "items":{
            "type":"record", "name":name,
            "fields":[field("key", json!("int"), key_id), field("value", json!(value), value_id)]
        }
    })
}

fn manifest_schema(version: FormatVersion, null_first: bool, partitioned: bool) -> ApacheSchema {
    assert!(matches!(version, FormatVersion::V1 | FormatVersion::V2));
    let mut fields = vec![field("status", json!("int"), 0)];
    if version == FormatVersion::V1 {
        fields.push(field("snapshot_id", json!("long"), 1));
    } else {
        fields.extend([
            optional("snapshot_id", json!("long"), 1, null_first),
            optional("sequence_number", json!("long"), 3, null_first),
            optional("file_sequence_number", json!("long"), 4, null_first),
        ]);
    }
    let partition_fields = if partitioned {
        vec![field("region", json!("string"), 1000)]
    } else {
        vec![]
    };
    let mut data_fields = Vec::new();
    if version == FormatVersion::V2 {
        data_fields.push(field("content", json!("int"), 134));
    }
    data_fields.extend([
        field("file_path", json!("string"), 100),
        field("file_format", json!("string"), 101),
        field(
            "partition",
            json!({"type":"record", "name":"partition_data", "fields":partition_fields}),
            102,
        ),
        field("record_count", json!("long"), 103),
        field("file_size_in_bytes", json!("long"), 104),
    ]);
    if version == FormatVersion::V1 {
        data_fields.push(field("block_size_in_bytes", json!("long"), 105));
    }
    for (name, id, key_id, value_id) in [
        ("column_sizes", 108, 117, 118),
        ("value_counts", 109, 119, 120),
        ("null_value_counts", 110, 121, 122),
        ("nan_value_counts", 137, 138, 139),
    ] {
        data_fields.push(optional(
            name,
            metric_schema(&format!("{name}_entry"), "long", key_id, value_id),
            id,
            null_first,
        ));
    }
    for (name, id, key_id, value_id) in [
        ("lower_bounds", 125, 126, 127),
        ("upper_bounds", 128, 129, 130),
    ] {
        data_fields.push(optional(
            name,
            metric_schema(&format!("{name}_entry"), "bytes", key_id, value_id),
            id,
            null_first,
        ));
    }
    data_fields.extend([
        optional("key_metadata", json!("bytes"), 131, null_first),
        optional(
            "split_offsets",
            json!({"type":"array", "items":"long", "element-id":133}),
            132,
            null_first,
        ),
        optional("sort_order_id", json!("int"), 140, null_first),
    ]);
    fields.push(field(
        "data_file",
        json!({"type":"record", "name":"data_file", "fields":data_fields}),
        2,
    ));
    parse_schema(json!({"type":"record", "name":"manifest_entry", "fields":fields}))
}

fn metric_values(values: impl IntoIterator<Item = (i32, Value)>) -> Value {
    Value::Array(
        values
            .into_iter()
            .map(|(key, value)| record([("key", Value::Int(key)), ("value", value)]))
            .collect(),
    )
}

fn manifest_value(
    version: FormatVersion,
    null_first: bool,
    partitioned: bool,
    status: i32,
    region: &'static str,
) -> Value {
    let rows = 3 - i64::from(status);
    let snapshot = if status == 1 { None } else { Some(41) };
    let sequence = if status == 1 { None } else { Some(5) };
    let mut fields = vec![("status", Value::Int(status))];
    fields.push((
        "snapshot_id",
        if version == FormatVersion::V1 {
            Value::Long(snapshot.unwrap_or(99))
        } else {
            nullable(snapshot.map(Value::Long), null_first)
        },
    ));
    if version == FormatVersion::V2 {
        fields.extend([
            (
                "sequence_number",
                nullable(sequence.map(Value::Long), null_first),
            ),
            (
                "file_sequence_number",
                nullable(sequence.map(Value::Long), null_first),
            ),
        ]);
    }
    let mut data = Vec::new();
    if version == FormatVersion::V2 {
        data.push(("content", Value::Int(0)));
    }
    data.extend([
        (
            "file_path",
            Value::String(format!("frozen:///part-{status}.parquet")),
        ),
        ("file_format", Value::String("PARQUET".to_owned())),
        (
            "partition",
            if partitioned {
                record([("region", Value::String(region.to_owned()))])
            } else {
                record([])
            },
        ),
        ("record_count", Value::Long(rows)),
        ("file_size_in_bytes", Value::Long(1024 + i64::from(status))),
    ]);
    if version == FormatVersion::V1 {
        data.push(("block_size_in_bytes", Value::Long(64)));
    }
    // Intentionally non-sorted IDs prove that the bridge preserves raw KV order.
    for (name, values) in [
        ("column_sizes", vec![(2, 64), (1, 24)]),
        ("value_counts", vec![(2, rows), (1, rows)]),
        ("null_value_counts", vec![(2, 0), (1, 0)]),
        ("nan_value_counts", vec![]),
    ] {
        data.push((
            name,
            nullable(
                Some(metric_values(
                    values
                        .into_iter()
                        .map(|(id, count)| (id, Value::Long(count))),
                )),
                null_first,
            ),
        ));
    }
    for (name, id_bound) in [("lower_bounds", -2_i64), ("upper_bounds", 5_i64)] {
        data.push((
            name,
            nullable(
                Some(metric_values([
                    (2, Value::Bytes(region.as_bytes().to_vec())),
                    (1, Value::Bytes(id_bound.to_le_bytes().to_vec())),
                ])),
                null_first,
            ),
        ));
    }
    data.extend([
        ("key_metadata", nullable(None, null_first)),
        (
            "split_offsets",
            nullable(Some(Value::Array(vec![Value::Long(4)])), null_first),
        ),
        ("sort_order_id", nullable(Some(Value::Int(0)), null_first)),
    ]);
    fields.push(("data_file", record(data)));
    record(fields)
}

fn manifest_with_partition(
    version: FormatVersion,
    null_first: bool,
    codec: Codec,
    partitioned: bool,
) -> (Fixture, ManifestFile) {
    let writer = manifest_schema(version, null_first, partitioned);
    let values = vec![
        manifest_value(version, null_first, partitioned, 1, "east"),
        manifest_value(version, null_first, partitioned, 0, "west"),
        manifest_value(version, null_first, partitioned, 2, "east"),
    ];
    let fixture = body(writer, values, &table_metadata(version, partitioned), codec);
    let parent = ManifestFile {
        manifest_path: "frozen:///manifest.avro".to_owned(),
        manifest_length: i64::try_from(fixture.bytes.len()).unwrap(),
        partition_spec_id: 0,
        content: ManifestContentType::Data,
        sequence_number: 7,
        min_sequence_number: 5,
        added_snapshot_id: 99,
        added_files_count: Some(1),
        existing_files_count: Some(1),
        deleted_files_count: Some(1),
        added_rows_count: Some(2),
        existing_rows_count: Some(3),
        deleted_rows_count: Some(1),
        partitions: None,
        key_metadata: None,
        first_row_id: None,
    };
    (fixture, parent)
}

#[cfg(test)]
pub(super) fn manifest_fixture(
    version: FormatVersion,
    null_first: bool,
    codec: Codec,
) -> (Fixture, ManifestFile) {
    manifest_with_partition(version, null_first, codec, true)
}

pub(crate) fn empty_partition_fixture(
    version: FormatVersion,
    null_first: bool,
    codec: Codec,
) -> (Fixture, ManifestFile) {
    manifest_with_partition(version, null_first, codec, false)
}

pub(crate) fn list_fixture(version: FormatVersion, null_first: bool, codec: Codec) -> Fixture {
    assert!(matches!(version, FormatVersion::V1 | FormatVersion::V2));
    let mut fields = vec![
        field("manifest_path", json!("string"), 500),
        field("manifest_length", json!("long"), 501),
        field("partition_spec_id", json!("int"), 502),
    ];
    let mut values = vec![
        (
            "manifest_path",
            Value::String("frozen:///manifest.avro".to_owned()),
        ),
        ("manifest_length", Value::Long(1024)),
        ("partition_spec_id", Value::Int(0)),
    ];
    if version == FormatVersion::V2 {
        fields.extend([
            field("content", json!("int"), 517),
            field("sequence_number", json!("long"), 515),
            field("min_sequence_number", json!("long"), 516),
        ]);
        values.extend([
            ("content", Value::Int(0)),
            ("sequence_number", Value::Long(7)),
            ("min_sequence_number", Value::Long(5)),
        ]);
    }
    fields.push(field("added_snapshot_id", json!("long"), 503));
    values.push(("added_snapshot_id", Value::Long(99)));
    let count_fields = if version == FormatVersion::V1 {
        [
            ("added_data_files_count", 504, 1),
            ("existing_data_files_count", 505, 1),
            ("deleted_data_files_count", 506, 1),
        ]
    } else {
        [
            ("added_files_count", 504, 1),
            ("existing_files_count", 505, 1),
            ("deleted_files_count", 506, 1),
        ]
    };
    for (name, id, count) in count_fields {
        if version == FormatVersion::V1 {
            fields.push(optional(name, json!("int"), id, null_first));
            values.push((name, nullable(Some(Value::Int(count)), null_first)));
        } else {
            fields.push(field(name, json!("int"), id));
            values.push((name, Value::Int(count)));
        }
    }
    for (name, id, count) in [
        ("added_rows_count", 512, 2),
        ("existing_rows_count", 513, 3),
        ("deleted_rows_count", 514, 1),
    ] {
        if version == FormatVersion::V1 {
            fields.push(optional(name, json!("long"), id, null_first));
            values.push((name, nullable(Some(Value::Long(count)), null_first)));
        } else {
            fields.push(field(name, json!("long"), id));
            values.push((name, Value::Long(count)));
        }
    }
    fields.extend([
        optional(
            "partitions",
            json!({
                "type":"array", "element-id":508,
                "items":{"type":"record", "name":"r508", "fields":[
                    field("contains_null", json!("boolean"), 509),
                    optional("contains_nan", json!("boolean"), 518, null_first),
                    optional("lower_bound", json!("bytes"), 510, null_first),
                    optional("upper_bound", json!("bytes"), 511, null_first)
                ]}
            }),
            507,
            null_first,
        ),
        optional("key_metadata", json!("bytes"), 519, null_first),
    ]);
    values.extend([
        (
            "partitions",
            nullable(
                Some(Value::Array(vec![record([
                    ("contains_null", Value::Boolean(false)),
                    (
                        "contains_nan",
                        nullable(Some(Value::Boolean(false)), null_first),
                    ),
                    (
                        "lower_bound",
                        nullable(Some(Value::Bytes(b"east".to_vec())), null_first),
                    ),
                    (
                        "upper_bound",
                        nullable(Some(Value::Bytes(b"west".to_vec())), null_first),
                    ),
                ])])),
                null_first,
            ),
        ),
        (
            "key_metadata",
            nullable(Some(Value::Bytes(vec![0, 255, 128])), null_first),
        ),
    ]);
    let mut metadata = vec![
        ("snapshot-id", b"99".to_vec()),
        ("parent-snapshot-id", b"41".to_vec()),
        ("format-version", serde_json::to_vec(&version).unwrap()),
    ];
    if version == FormatVersion::V2 {
        metadata.push(("sequence-number", b"7".to_vec()));
    }
    body(
        parse_schema(json!({"type":"record", "name":"manifest_file", "fields":fields})),
        vec![record(values)],
        &metadata,
        codec,
    )
}

/// Reuse the original trusted writer with genuine caller-generated Parquet
/// extents; this is test-only fixture production, not datum admission.
#[cfg(feature = "test-support")]
pub(crate) fn local_data_fixture(bytes: &[u8], rows: u64) -> Fixture {
    local_file_fixture(bytes, rows, [0, 0], false, false)
}
#[cfg(feature = "test-support")]
pub(crate) fn local_file_fixture(
    bytes: &[u8],
    rows: u64,
    contents: [i32; 2],
    same_path: bool,
    wrong_extent: bool,
) -> Fixture {
    let (mut fixture, _) = empty_partition_fixture(FormatVersion::V2, true, Codec::Null);
    for value in &mut fixture.values {
        let Value::Record(fields) = value else {
            unreachable!()
        };
        let Value::Int(status) = fields.iter().find(|(key, _)| key == "status").unwrap().1 else {
            unreachable!()
        };
        let Value::Record(data) = &mut fields
            .iter_mut()
            .find(|(key, _)| key == "data_file")
            .unwrap()
            .1
        else {
            unreachable!()
        };
        for (name, value) in data {
            match name.as_str() {
                "file_path" => {
                    *value = Value::String(format!(
                        "data/part-{}.parquet",
                        if same_path && status != 2 { 0 } else { status }
                    ))
                }
                "content" if status != 2 => *value = Value::Int(contents[status as usize]),
                "content" if contents[0] != 0 => *value = Value::Int(contents[0]),
                "file_size_in_bytes" => {
                    *value = Value::Long(
                        i64::try_from(bytes.len()).unwrap()
                            + i64::from(wrong_extent && status == 1),
                    )
                }
                "record_count" => *value = Value::Long(i64::try_from(rows).unwrap()),
                "column_sizes" | "value_counts" | "null_value_counts" | "nan_value_counts"
                | "lower_bounds" | "upper_bounds" | "split_offsets" => {
                    *value = Value::Union(0, Box::new(Value::Null))
                }
                _ => (),
            }
        }
    }
    let mut metadata = table_metadata(FormatVersion::V2, false);
    if contents[0] != 0 {
        metadata
            .iter_mut()
            .find(|(key, _)| *key == "content")
            .unwrap()
            .1 = b"deletes".to_vec();
    }
    body(fixture.writer, fixture.values, &metadata, Codec::Null)
}
