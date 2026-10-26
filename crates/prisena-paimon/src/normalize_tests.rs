use super::*;
use crate::avro;
use serde_json::{Value, json};
use std::convert::Infallible;

fn record(fields: Vec<(&str, Value)>) -> Value {
    json!({"type":"record","name":"TrustedFiniteExample","fields":fields.into_iter().map(|(name,kind)|json!({"name":name,"type":kind})).collect::<Vec<_>>()})
}
fn nullable(value: Value) -> Value {
    json!(["null", value])
}
fn array(item: Value) -> Value {
    json!({"type":"array","items":item})
}
fn parse(value: &Value) -> AvroSchema {
    avro::parse_schema(&serde_json::to_vec(value).unwrap(), || {
        Ok::<_, Infallible>(())
    })
    .unwrap()
}
fn stats_type() -> Value {
    nullable(record(vec![
        ("_MIN_VALUES", json!("bytes")),
        ("_MAX_VALUES", json!("bytes")),
        ("_NULL_COUNTS", nullable(array(nullable(json!("long"))))),
    ]))
}
fn stats_datum() -> Datum<'static> {
    Datum::Record(vec![
        Datum::Bytes(&[1]),
        Datum::Bytes(&[9]),
        Datum::Array(vec![Datum::Null, Datum::Long(0), Datum::Long(2)]),
    ])
}
fn file_type() -> Value {
    record(vec![
        ("_FILE_NAME", json!("string")),
        ("_FILE_SIZE", json!("long")),
        ("_ROW_COUNT", json!("long")),
        ("_MIN_KEY", json!("bytes")),
        ("_MAX_KEY", json!("bytes")),
        ("_KEY_STATS", stats_type()),
        ("_VALUE_STATS", stats_type()),
        ("_MIN_SEQUENCE_NUMBER", json!("long")),
        ("_MAX_SEQUENCE_NUMBER", json!("long")),
        ("_SCHEMA_ID", json!("long")),
        ("_LEVEL", json!("int")),
        ("_EXTRA_FILES", array(json!("string"))),
        (
            "_CREATION_TIME",
            nullable(json!({"type":"long","logicalType":"timestamp-millis"})),
        ),
        ("_DELETE_ROW_COUNT", nullable(json!("long"))),
        ("_EMBEDDED_FILE_INDEX", nullable(json!("bytes"))),
        ("_FILE_SOURCE", nullable(json!("int"))),
        ("_VALUE_STATS_COLS", nullable(array(json!("string")))),
        ("_EXTERNAL_PATH", nullable(json!("string"))),
        ("_FIRST_ROW_ID", nullable(json!("long"))),
        ("_WRITE_COLS", nullable(array(json!("string")))),
        ("_WRITE_COLS_SEQUENCES", nullable(array(json!("long")))),
    ])
}
fn file_datum() -> Datum<'static> {
    Datum::Record(vec![
        Datum::String("data-1.parquet"),
        Datum::Long(123),
        Datum::Long(3),
        Datum::Bytes(&[0]),
        Datum::Bytes(&[8]),
        stats_datum(),
        Datum::Null,
        Datum::Long(10),
        Datum::Long(14),
        Datum::Long(7),
        Datum::Int(2),
        Datum::Array(vec![Datum::String("sidecar-1")]),
        Datum::Long(123456),
        Datum::Long(1),
        Datum::Bytes(&[5]),
        Datum::Int(1),
        Datum::Array(vec![Datum::String("value")]),
        Datum::String("s3://external/source"),
        Datum::Long(100),
        Datum::Array(vec![Datum::String("id")]),
        Datum::Array(vec![Datum::Long(14)]),
    ])
}
fn entry_type() -> Value {
    record(vec![
        ("_VERSION", json!("int")),
        ("_KIND", json!("int")),
        ("_PARTITION", json!("bytes")),
        ("_BUCKET", json!("int")),
        ("_TOTAL_BUCKETS", json!("int")),
        ("_FILE", file_type()),
    ])
}
fn entry_datum() -> Datum<'static> {
    Datum::Record(vec![
        Datum::Int(2),
        Datum::Int(0),
        Datum::Bytes(&[3]),
        Datum::Int(0),
        Datum::Int(1),
        file_datum(),
    ])
}
fn list_type() -> Value {
    record(vec![
        ("_VERSION", json!("int")),
        ("_FILE_NAME", json!("string")),
        ("_FILE_SIZE", json!("long")),
        ("_NUM_ADDED_FILES", json!("long")),
        ("_NUM_DELETED_FILES", json!("long")),
        ("_PARTITION_STATS", stats_type()),
        ("_SCHEMA_ID", json!("long")),
        ("_MIN_BUCKET", nullable(json!("int"))),
        ("_MAX_BUCKET", nullable(json!("int"))),
        ("_MIN_LEVEL", nullable(json!("int"))),
        ("_MAX_LEVEL", nullable(json!("int"))),
        ("_MIN_ROW_ID", nullable(json!("long"))),
        ("_MAX_ROW_ID", nullable(json!("long"))),
        ("_TOTAL_BUCKETS", nullable(json!("int"))),
        ("_EXTRA_FILES", nullable(array(json!("string")))),
    ])
}
fn list_datum() -> Datum<'static> {
    Datum::Record(vec![
        Datum::Int(2),
        Datum::String("manifest-1"),
        Datum::Long(40),
        Datum::Long(2),
        Datum::Long(1),
        stats_datum(),
        Datum::Long(3),
        Datum::Int(0),
        Datum::Int(1),
        Datum::Int(0),
        Datum::Int(2),
        Datum::Long(10),
        Datum::Long(30),
        Datum::Int(2),
        Datum::Array(vec![Datum::String("sidecar")]),
    ])
}
fn index_type() -> Value {
    let range = nullable(record(vec![
        ("f0", json!("string")),
        ("f1", json!("int")),
        ("f2", json!("int")),
        ("_CARDINALITY", nullable(json!("long"))),
    ]));
    let global = nullable(record(vec![
        ("_ROW_RANGE_START", json!("long")),
        ("_ROW_RANGE_END", json!("long")),
        ("_INDEX_FIELD_ID", json!("int")),
        ("_EXTRA_FIELD_IDS", nullable(array(nullable(json!("int"))))),
        ("_INDEX_META", nullable(json!("bytes"))),
        ("_SOURCE_META", nullable(json!("bytes"))),
    ]));
    record(vec![
        ("_VERSION", json!("int")),
        ("_KIND", json!("int")),
        ("_PARTITION", json!("bytes")),
        ("_BUCKET", json!("int")),
        ("_INDEX_TYPE", json!("string")),
        ("_FILE_NAME", json!("string")),
        ("_FILE_SIZE", json!("long")),
        ("_ROW_COUNT", json!("long")),
        ("_DELETIONS_VECTORS_RANGES", nullable(array(range))),
        ("_EXTERNAL_PATH", nullable(json!("string"))),
        ("_GLOBAL_INDEX", global),
    ])
}
fn index_datum() -> Datum<'static> {
    Datum::Record(vec![
        Datum::Int(1),
        Datum::Int(0),
        Datum::Bytes(&[0]),
        Datum::Int(0),
        Datum::String("DELETION_VECTORS"),
        Datum::String("index-1"),
        Datum::Long(31),
        Datum::Long(2),
        Datum::Array(vec![
            Datum::Null,
            Datum::Record(vec![
                Datum::String("data-1.parquet"),
                Datum::Int(1),
                Datum::Int(22),
                Datum::Long(1),
            ]),
        ]),
        Datum::String("s3://external/index"),
        Datum::Record(vec![
            Datum::Long(100),
            Datum::Long(199),
            Datum::Int(42),
            Datum::Array(vec![Datum::Int(4), Datum::Null]),
            Datum::Bytes(&[7, 8]),
            Datum::Bytes(&[]),
        ]),
    ])
}
fn values<'d, 'a>(datum: &'d mut Datum<'a>) -> &'d mut Vec<Datum<'a>> {
    let Datum::Record(values) = datum else {
        panic!("test record")
    };
    values
}
fn field_type<'a>(schema: &'a mut Value, name: &str) -> &'a mut Value {
    &mut schema["fields"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|field| field["name"] == name)
        .unwrap()["type"]
}

#[test]
fn all_current_data_file_fields_are_mapped_without_opaque_evidence_loss() {
    let output = normalize_entry(&parse(&entry_type()), &entry_datum()).unwrap();
    assert_eq!(output.version, 2);
    assert_eq!(output.kind, FileKind::Add);
    assert_eq!(output.partition, [3]);
    assert_eq!((output.bucket, output.total_buckets), (0, 1));
    assert_eq!(
        output.file,
        DataFileMeta {
            file_name: "data-1.parquet".into(),
            file_size: 123,
            row_count: 3,
            min_key: vec![0],
            max_key: vec![8],
            key_stats: Some(BinaryTableStats {
                min_values: vec![1],
                max_values: vec![9],
                null_counts: Some(vec![None, Some(0), Some(2)])
            }),
            value_stats: None,
            min_sequence_number: 10,
            max_sequence_number: 14,
            schema_id: 7,
            level: 2,
            extra_files: vec!["sidecar-1".into()],
            creation_time_millis: Some(123456),
            delete_row_count: Some(1),
            embedded_index: Some(vec![5]),
            file_source: Some(1),
            value_stats_cols: Some(vec!["value".into()]),
            external_path: Some("s3://external/source".into()),
            first_row_id: Some(100),
            write_cols: Some(vec!["id".into()]),
            write_cols_sequences: Some(vec![14])
        }
    );
}

#[test]
fn all_fifteen_list_fields_and_three_null_count_states_survive() {
    let schema = parse(&list_type());
    let mut datum = list_datum();
    let output = normalize_list(&schema, &datum).unwrap();
    assert_eq!(
        output,
        ManifestListEntry {
            version: 2,
            file_name: "manifest-1".into(),
            file_size: 40,
            num_added_files: 2,
            num_deleted_files: 1,
            partition_stats: Some(BinaryTableStats {
                min_values: vec![1],
                max_values: vec![9],
                null_counts: Some(vec![None, Some(0), Some(2)])
            }),
            schema_id: 3,
            min_bucket: Some(0),
            max_bucket: Some(1),
            min_level: Some(0),
            max_level: Some(2),
            min_row_id: Some(10),
            max_row_id: Some(30),
            total_buckets: Some(2),
            extra_files: Some(vec!["sidecar".into()])
        }
    );
    let Datum::Record(stats) = &mut values(&mut datum)[5] else {
        panic!()
    };
    stats[2] = Datum::Null;
    assert_eq!(
        normalize_list(&schema, &datum)
            .unwrap()
            .partition_stats
            .unwrap()
            .null_counts,
        None
    );
    let Datum::Record(stats) = &mut values(&mut datum)[5] else {
        panic!()
    };
    stats[2] = Datum::Array(vec![]);
    assert_eq!(
        normalize_list(&schema, &datum)
            .unwrap()
            .partition_stats
            .unwrap()
            .null_counts,
        Some(vec![])
    );
    values(&mut datum)[5] = Datum::Null;
    assert_eq!(
        normalize_list(&schema, &datum).unwrap().partition_stats,
        None
    );
}

#[test]
fn old_missing_nullable_tails_are_none_not_fabricated_zero_or_empty() {
    let mut schema = entry_type();
    field_type(&mut schema, "_FILE")["fields"]
        .as_array_mut()
        .unwrap()
        .truncate(12);
    let mut datum = entry_datum();
    values(&mut values(&mut datum)[5]).truncate(12);
    let file = normalize_entry(&parse(&schema), &datum).unwrap().file;
    assert_eq!(file.creation_time_millis, None);
    assert_eq!(file.delete_row_count, None);
    assert_eq!(file.embedded_index, None);
    assert_eq!(file.file_source, None);
    assert_eq!(file.value_stats_cols, None);
    assert_eq!(file.external_path, None);
    assert_eq!(file.first_row_id, None);
    assert_eq!(file.write_cols, None);
    assert_eq!(file.write_cols_sequences, None);
    let mut schema = list_type();
    schema["fields"].as_array_mut().unwrap().truncate(7);
    let mut datum = list_datum();
    values(&mut datum).truncate(7);
    let output = normalize_list(&parse(&schema), &datum).unwrap();
    assert_eq!(output.min_bucket, None);
    assert_eq!(output.extra_files, None);
}

#[test]
fn original_avro_int_long_string_bytes_and_array_item_types_are_not_coerced() {
    let mut schema = list_type();
    *field_type(&mut schema, "_VERSION") = json!("long");
    assert_eq!(
        normalize_list(&parse(&schema), &list_datum()),
        Err(NormalizeError::SchemaType("_VERSION"))
    );
    let schema = parse(&list_type());
    let mut datum = list_datum();
    values(&mut datum)[0] = Datum::Long(2);
    assert_eq!(
        normalize_list(&schema, &datum),
        Err(NormalizeError::DatumType("_VERSION"))
    );
    let mut datum = list_datum();
    values(&mut datum)[1] = Datum::Bytes(b"manifest-1");
    assert!(normalize_list(&schema, &datum).is_err());
    let mut schema = list_type();
    *field_type(&mut schema, "_FILE_SIZE") = json!("int");
    assert!(validate_list_schema(&parse(&schema)).is_err());
    let mut schema = entry_type();
    *field_type(field_type(&mut schema, "_FILE"), "_FILE_SOURCE") = nullable(json!("long"));
    let mut datum = entry_datum();
    values(&mut values(&mut datum)[5])[15] = Datum::Null;
    assert_eq!(
        normalize_entry(&parse(&schema), &datum),
        Err(NormalizeError::SchemaType("_FILE_SOURCE"))
    );
}

#[test]
fn schema_validation_refuses_empty_wrong_families_without_any_fake_datum() {
    let list = parse(&list_type());
    assert!(validate_list_schema(&list).is_ok());
    assert!(validate_entry_schema(&list).is_err());
    assert!(validate_index_schema(&list).is_err());
    let mut schema = list_type();
    schema["fields"]
        .as_array_mut()
        .unwrap()
        .retain(|field| field["name"] != "_FILE_SIZE");
    assert_eq!(
        validate_list_schema(&parse(&schema)),
        Err(NormalizeError::Missing("_FILE_SIZE"))
    );
    let mut schema = list_type();
    *field_type(&mut schema, "_VERSION") = nullable(json!("int"));
    assert_eq!(
        validate_list_schema(&parse(&schema)),
        Err(NormalizeError::SchemaType("_VERSION"))
    );
    let mut schema = entry_type();
    let file = field_type(&mut schema, "_FILE").clone();
    *field_type(&mut schema, "_FILE") = nullable(file);
    assert_eq!(
        validate_entry_schema(&parse(&schema)),
        Err(NormalizeError::SchemaType("_FILE"))
    );
}

#[test]
fn unknown_fields_are_refused_even_in_currently_null_nested_branches() {
    let mut schema = entry_type();
    let file = field_type(&mut schema, "_FILE");
    file["fields"]
        .as_array_mut()
        .unwrap()
        .push(json!({"name":"_FUTURE_PHYSICAL_FEATURE","type":["null","bytes"]}));
    assert_eq!(
        validate_entry_schema(&parse(&schema)),
        Err(NormalizeError::UnknownField)
    );
    let mut schema = list_type();
    let stats = &mut field_type(&mut schema, "_PARTITION_STATS")[1];
    stats["fields"]
        .as_array_mut()
        .unwrap()
        .push(json!({"name":"_FUTURE_STATS","type":["null","long"]}));
    let mut datum = list_datum();
    values(&mut datum)[5] = Datum::Null;
    assert_eq!(
        normalize_list(&parse(&schema), &datum),
        Err(NormalizeError::UnknownField)
    );
}

#[test]
fn record_width_missing_required_and_invalid_kind_are_refused() {
    let schema = parse(&entry_type());
    let mut datum = entry_datum();
    values(&mut datum).pop();
    assert_eq!(
        normalize_entry(&schema, &datum),
        Err(NormalizeError::DatumType("record arity"))
    );
    let mut datum = entry_datum();
    values(&mut datum)[1] = Datum::Int(2);
    assert_eq!(
        normalize_entry(&schema, &datum),
        Err(NormalizeError::Value("_KIND"))
    );
    let mut schema = entry_type();
    field_type(&mut schema, "_FILE")["fields"]
        .as_array_mut()
        .unwrap()
        .remove(0);
    assert_eq!(
        validate_entry_schema(&parse(&schema)),
        Err(NormalizeError::Missing("_FILE_NAME"))
    );
}

#[test]
fn nullable_arrays_keep_null_empty_and_item_states_and_cannot_invent_string_items() {
    let schema = parse(&list_type());
    let mut datum = list_datum();
    values(&mut datum)[14] = Datum::Null;
    assert_eq!(normalize_list(&schema, &datum).unwrap().extra_files, None);
    values(&mut datum)[14] = Datum::Array(vec![]);
    assert_eq!(
        normalize_list(&schema, &datum).unwrap().extra_files,
        Some(vec![])
    );
    values(&mut datum)[14] = Datum::Array(vec![Datum::Null]);
    assert!(normalize_list(&schema, &datum).is_err());
    let mut schema = list_type();
    *field_type(&mut schema, "_EXTRA_FILES") = nullable(array(nullable(json!("string"))));
    assert!(normalize_list(&parse(&schema), &datum).is_err());
}

#[test]
fn index_ranges_and_global_opaque_fields_are_fully_retained() {
    let output = normalize_index(&parse(&index_type()), &index_datum()).unwrap();
    assert_eq!(
        (output.version, output.kind, output.bucket),
        (1, FileKind::Add, 0)
    );
    assert_eq!(output.partition, [0]);
    assert_eq!(output.index_type, "DELETION_VECTORS");
    assert_eq!(output.file_name, "index-1");
    assert_eq!((output.file_size, output.row_count), (31, 2));
    assert_eq!(
        output.deletion_vector_ranges,
        Some(vec![
            None,
            Some(DeletionVectorRange {
                data_file_name: "data-1.parquet".into(),
                offset: 1,
                length: 22,
                cardinality: Some(1)
            })
        ])
    );
    assert_eq!(output.external_path, Some("s3://external/index".into()));
    assert_eq!(
        output.global_index,
        Some(GlobalIndex {
            row_range_start: 100,
            row_range_end: 199,
            index_field_id: 42,
            extra_field_ids: Some(vec![Some(4), None]),
            index_meta: Some(vec![7, 8]),
            source_meta: Some(vec![])
        })
    );
}

#[test]
fn dv_ranges_absent_null_empty_and_null_items_do_not_collapse() {
    let schema = parse(&index_type());
    let mut datum = index_datum();
    values(&mut datum)[8] = Datum::Null;
    assert_eq!(
        normalize_index(&schema, &datum)
            .unwrap()
            .deletion_vector_ranges,
        None
    );
    values(&mut datum)[8] = Datum::Array(vec![]);
    assert_eq!(
        normalize_index(&schema, &datum)
            .unwrap()
            .deletion_vector_ranges,
        Some(vec![])
    );
    values(&mut datum)[8] = Datum::Array(vec![Datum::Null]);
    assert_eq!(
        normalize_index(&schema, &datum)
            .unwrap()
            .deletion_vector_ranges,
        Some(vec![None])
    );
    let mut old = index_type();
    old["fields"].as_array_mut().unwrap().truncate(8);
    values(&mut datum).truncate(8);
    let output = normalize_index(&parse(&old), &datum).unwrap();
    assert_eq!(output.deletion_vector_ranges, None);
    assert_eq!(output.global_index, None);
}

#[test]
fn range_offset_length_are_int_cardinality_long_and_old_missing_cardinality_unknown() {
    let mut schema = index_type();
    let ranges = field_type(&mut schema, "_DELETIONS_VECTORS_RANGES");
    let range = &mut ranges[1]["items"][1];
    range["fields"].as_array_mut().unwrap().pop();
    let mut datum = index_datum();
    let Datum::Array(items) = &mut values(&mut datum)[8] else {
        panic!()
    };
    values(&mut items[1]).pop();
    let output = normalize_index(&parse(&schema), &datum).unwrap();
    assert_eq!(
        output.deletion_vector_ranges.unwrap()[1]
            .as_ref()
            .unwrap()
            .cardinality,
        None
    );
    let mut wrong = index_type();
    *field_type(
        &mut field_type(&mut wrong, "_DELETIONS_VECTORS_RANGES")[1]["items"][1],
        "f1",
    ) = json!("long");
    assert_eq!(
        validate_index_schema(&parse(&wrong)),
        Err(NormalizeError::SchemaType("f1"))
    );
    let mut datum = index_datum();
    let Datum::Array(items) = &mut values(&mut datum)[8] else {
        panic!()
    };
    values(&mut items[1])[3] = Datum::Int(1);
    assert_eq!(
        normalize_index(&parse(&index_type()), &datum),
        Err(NormalizeError::DatumType("_CARDINALITY"))
    );
}

#[test]
fn both_dv_aliases_and_unknown_global_fields_are_refused_at_schema_time() {
    let mut schema = index_type();
    let canonical = field_type(&mut schema, "_DELETIONS_VECTORS_RANGES").clone();
    schema["fields"]
        .as_array_mut()
        .unwrap()
        .push(json!({"name":"_DELETION_VECTORS_RANGES","type":canonical}));
    assert_eq!(
        validate_index_schema(&parse(&schema)),
        Err(NormalizeError::Value("ambiguous DV range aliases"))
    );
    let mut schema = index_type();
    field_type(&mut schema, "_GLOBAL_INDEX")[1]["fields"]
        .as_array_mut()
        .unwrap()
        .push(json!({"name":"_FUTURE_GLOBAL","type":["null","bytes"]}));
    assert_eq!(
        validate_index_schema(&parse(&schema)),
        Err(NormalizeError::UnknownField)
    );
}

#[test]
fn copy_limits_precede_large_requested_storage_and_errors_do_not_echo_source() {
    let schema = parse(&list_type());
    let oversized = "private-token".repeat(MAX_NORMALIZED_FIELD_BYTES / 13 + 2);
    let mut datum = list_datum();
    values(&mut datum)[1] = Datum::String(&oversized);
    let error = normalize_list(&schema, &datum).unwrap_err();
    assert_eq!(error, NormalizeError::Limit("field bytes"));
    assert!(!error.to_string().contains("private-token"));
    let mut datum = list_datum();
    values(&mut datum)[14] = Datum::Array(
        (0..MAX_NORMALIZED_ITEMS + 1)
            .map(|_| Datum::String(""))
            .collect(),
    );
    assert_eq!(
        normalize_list(&schema, &datum),
        Err(NormalizeError::Limit("aggregate collection items"))
    );
    let value = "x".repeat(MAX_NORMALIZED_FIELD_BYTES);
    let mut datum = list_datum();
    values(&mut datum)[14] = Datum::Array((0..17).map(|_| Datum::String(&value)).collect());
    assert_eq!(
        normalize_list(&schema, &datum),
        Err(NormalizeError::Limit("requested output storage"))
    );
}
