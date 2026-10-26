use super::*;
use serde_json::json;
use std::{convert::Infallible, fs, path::Path};

fn schema() -> Value {
    json!({"version":3,"id":0,"fields":[{"id":0,"name":"id","type":"INT NOT NULL"},{"id":1,"name":"value","type":"STRING"}],"highestFieldId":1,"partitionKeys":[],"primaryKeys":["id"],"options":{},"timeMillis":0})
}
fn snapshot() -> Value {
    json!({"version":3,"id":1,"schemaId":0,"baseManifestList":"manifest-list-base-0","baseManifestListSize":16,"deltaManifestList":"manifest-list-delta-0","deltaManifestListSize":32,"commitUser":"writer","commitIdentifier":9223372036854775807_i64,"commitKind":"APPEND","timeMillis":0,"totalRecordCount":3,"deltaRecordCount":3,"nextRowId":0})
}
fn parse_schema_value(value: &Value) -> Result<Schema, JsonError<Infallible>> {
    parse_schema(&serde_json::to_vec(value).unwrap(), 0, || Ok(()))
}
fn parse_snapshot_value(value: &Value) -> Result<Snapshot, JsonError<Infallible>> {
    parse_snapshot(&serde_json::to_vec(value).unwrap(), 1, || Ok(()))
}

#[test]
fn all_unchanged_reference_json_documents_parse_with_their_exact_filename_ids() {
    let fixtures =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../spikes/paimon-reintroduction/fixtures");
    let mut schemas = 0;
    let mut snapshots = 0;
    for name in ["append_only", "pk_mor", "pk_dv", "schema_evo"] {
        for entry in fs::read_dir(fixtures.join(name).join("schema")).unwrap() {
            let path = entry.unwrap().path();
            let filename = path.file_name().unwrap().to_str().unwrap();
            let id = filename.strip_prefix("schema-").unwrap().parse().unwrap();
            let bytes = fs::read(&path).unwrap();
            let parsed = parse_schema(&bytes, id, || Ok::<_, Infallible>(())).unwrap();
            assert_eq!(parsed.id, id);
            assert_eq!(parsed.admission.input_bytes, bytes.len());
            schemas += 1;
        }
        for entry in fs::read_dir(fixtures.join(name).join("snapshot")).unwrap() {
            let path = entry.unwrap().path();
            let filename = path.file_name().unwrap().to_str().unwrap();
            let Some(id) = filename.strip_prefix("snapshot-") else {
                continue;
            };
            let id = id.parse().unwrap();
            let parsed =
                parse_snapshot(&fs::read(&path).unwrap(), id, || Ok::<_, Infallible>(())).unwrap();
            assert_eq!(parsed.id, id);
            if name == "pk_dv" && id == 6 {
                assert_eq!(parsed.delta_record_count, Some(-3));
            }
            snapshots += 1;
        }
    }
    assert_eq!((schemas, snapshots), (5, 16));
}

#[test]
fn current_java_21_declarations_keep_real_signed_compaction_delta_and_writer_version() {
    // Literal declarations from the independent official Java 2.1.0 run
    // py94sroq, pk_dv/schema/schema-0 and snapshot/snapshot-6. This finite JSON
    // example is not current provider, Complete codec or native acceptance.
    let schema = br#"{"version":3,"id":0,"fields":[{"id":0,"name":"id","type":"INT NOT NULL"},{"id":1,"name":"value","type":"STRING"}],"highestFieldId":1,"partitionKeys":[],"primaryKeys":["id"],"options":{"bucket":"1","file.compression":"uncompressed","merge-engine":"deduplicate","file.format":"parquet","lookup-compact":"radical","deletion-vectors.enabled":"true","lookup-wait":"true"},"timeMillis":1792986863287}"#;
    let parsed = parse_schema(schema, 0, || Ok::<_, Infallible>(())).unwrap();
    assert_eq!(
        parsed.fields[0].logical_type,
        LogicalType::Scalar("INT NOT NULL".into())
    );
    assert_eq!(parsed.options["deletion-vectors.enabled"], "true");
    let current = br#"{"version":3,"uuid":"95241215-8814-419c-8801-d6fc67cdb2b3","id":6,"schemaId":0,"baseManifestList":"manifest-list-48321789-d339-4023-bdb8-d48103a4c115-2","baseManifestListSize":1340,"deltaManifestList":"manifest-list-48321789-d339-4023-bdb8-d48103a4c115-3","deltaManifestListSize":1260,"indexManifest":"index-manifest-382d04c5-01e4-4bfb-a971-19da1d545840-0","commitUser":"893dedce-abe4-48f6-b6b0-e71c105a5cf9","writerVersion":"java-2.1.0-3a5ffe7870697e2c2605e63413fb5ac5800aae7e","commitIdentifier":9223372036854775807,"commitKind":"COMPACT","timeMillis":1792986863405,"totalRecordCount":5,"deltaRecordCount":-1,"nextRowId":0}"#;
    let parsed = parse_snapshot(current, 6, || Ok::<_, Infallible>(())).unwrap();
    assert_eq!(parsed.delta_record_count, Some(-1));
    assert_eq!(parsed.total_record_count, Some(5));
    assert!(parsed.writer_version.unwrap().starts_with("java-2.1.0-"));
}

#[test]
fn source_values_do_not_become_serde_private_representations() {
    for key in [
        r#"$serde_json::private::RawValue"#,
        r#"\u0024serde_json::private::Number"#,
    ] {
        let bytes = format!(r#"{{"version":3,"id":0,"options":{{"{key}":"0"}}}}"#);
        assert!(matches!(
            parse_schema(bytes.as_bytes(), 0, || Ok::<_, Infallible>(())),
            Err(JsonError::Preflight(
                prisena_json::JsonError::KeyRejected { .. }
            ))
        ));
    }
    let mut value = schema();
    value["comment"] = json!("$serde_json::private::RawValue");
    assert!(parse_schema_value(&value).is_ok());
}

#[test]
fn duplicate_decoded_keys_and_trailing_documents_are_refused() {
    for bytes in [br#"{"id":0,"\u0069d":0}"#.as_slice(), br#"{}{}"#.as_slice()] {
        assert!(matches!(
            parse_schema(bytes, 0, || Ok::<_, Infallible>(())),
            Err(JsonError::Preflight(_))
        ));
    }
}

#[test]
fn ids_are_exact_nonnegative_i64_and_match_the_selected_filename() {
    let bytes = serde_json::to_vec(&schema()).unwrap();
    assert!(matches!(
        parse_schema(&bytes, 1, || Ok::<_, Infallible>(())),
        Err(JsonError::IdMismatch {
            expected: 1,
            actual: 0
        })
    ));
    assert!(parse_schema(&bytes, -1, || Ok::<_, Infallible>(())).is_err());
    for id in [
        json!(-1),
        json!(0.5),
        json!(9223372036854775808_u64),
        json!(true),
        Value::Null,
    ] {
        let mut value = schema();
        value["id"] = id;
        assert!(parse_schema_value(&value).is_err());
    }
    let mut value = schema();
    value["id"] = json!(i64::MAX);
    assert_eq!(
        parse_schema(&serde_json::to_vec(&value).unwrap(), i64::MAX, || Ok::<
            _,
            Infallible,
        >(
            ()
        ))
        .unwrap()
        .id,
        i64::MAX
    );
    let mut zero = snapshot();
    zero["id"] = json!(0);
    assert!(
        parse_snapshot(
            &serde_json::to_vec(&zero).unwrap(),
            0,
            || Ok::<_, Infallible>(())
        )
        .is_err()
    );
}

#[test]
fn unobserved_versions_are_not_silently_admitted() {
    for version in [0, 1, 2, 4] {
        let mut value = schema();
        value["version"] = json!(version);
        assert_eq!(
            parse_schema_value(&value),
            Err(JsonError::UnsupportedVersion)
        );
        let mut value = snapshot();
        value["version"] = json!(version);
        assert_eq!(
            parse_snapshot_value(&value),
            Err(JsonError::UnsupportedVersion)
        );
    }
}

#[test]
fn field_ids_names_and_key_cross_references_are_checked() {
    for (property, bad) in [
        ("id", json!(-1)),
        ("id", json!(2147483648_i64)),
        ("id", json!(0)),
        ("name", json!("id")),
        ("name", json!("")),
        ("name", json!("bad\nname")),
    ] {
        let mut value = schema();
        value["fields"][1][property] = bad;
        assert!(parse_schema_value(&value).is_err(), "{property}");
    }
    for field in ["partitionKeys", "primaryKeys"] {
        for bad in [json!(["missing"]), json!(["id", "id"]), json!([null])] {
            let mut value = schema();
            value[field] = bad;
            assert!(parse_schema_value(&value).is_err());
        }
    }
    let mut value = schema();
    value["highestFieldId"] = json!(0);
    assert!(parse_schema_value(&value).is_err());
    let mut value = schema();
    value["fields"][1]["name"] = json!(format!("{}a", "é".repeat(127)));
    assert!(parse_schema_value(&value).is_ok());
    value["fields"][1]["name"] = json!("é".repeat(128));
    assert!(parse_schema_value(&value).is_err());
}

#[test]
fn nested_field_ids_are_global_and_the_bounded_declaration_is_preserved() {
    let declaration = json!({"type":"ROW NOT NULL","fields":[{"id":2,"name":"nested","type":{"type":"ARRAY","element":{"type":"MAP","key":"STRING","value":"INT"}}}]});
    let mut value = schema();
    value["fields"][1]["type"] = declaration.clone();
    value["highestFieldId"] = json!(2);
    let parsed = parse_schema_value(&value).unwrap();
    assert_eq!(
        parsed.fields[1].logical_type,
        LogicalType::Constructed(declaration)
    );
    value["fields"][1]["type"]["fields"][0]["id"] = json!(0);
    assert!(parse_schema_value(&value).is_err());
    let mut value = schema();
    value["fields"][0]["type"] = json!({"type":"FUTURE"});
    assert_eq!(
        parse_schema_value(&value),
        Err(JsonError::UnsupportedConstructedType)
    );
}

#[test]
fn exact_fields_and_option_count_ceilings_are_separate() {
    let mut value = schema();
    value["fields"] = Value::Array(
        (0..MAX_SCHEMA_FIELDS)
            .map(|id| json!({"id":id,"name":format!("f{id}"),"type":"INT"}))
            .collect(),
    );
    value["primaryKeys"] = json!([]);
    value["highestFieldId"] = json!(MAX_SCHEMA_FIELDS - 1);
    assert_eq!(
        parse_schema_value(&value).unwrap().fields.len(),
        MAX_SCHEMA_FIELDS
    );
    value["fields"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":512,"name":"overflow","type":"INT"}));
    assert!(matches!(
        parse_schema_value(&value),
        Err(JsonError::Limit("aggregate schema fields"))
    ));
    let mut value = schema();
    value["options"] = Value::Object(
        (0..MAX_OPTIONS)
            .map(|id| (format!("k{id}"), json!("v")))
            .collect(),
    );
    assert_eq!(
        parse_schema_value(&value).unwrap().options.len(),
        MAX_OPTIONS
    );
    value["options"]["extra"] = json!("v");
    assert!(matches!(
        parse_schema_value(&value),
        Err(JsonError::Limit("options"))
    ));
    let mut value = schema();
    value["options"]["bucket"] = json!(1);
    assert!(parse_schema_value(&value).is_err());
}

#[test]
fn parser_rejects_one_over_document_depth_nodes_and_string_bounds() {
    let mut bytes = serde_json::to_vec(&schema()).unwrap();
    bytes.resize(MAX_JSON_DOCUMENT_BYTES, b' ');
    assert!(parse_schema(&bytes, 0, || Ok::<_, Infallible>(())).is_ok());
    bytes.push(b' ');
    assert!(matches!(
        parse_schema(&bytes, 0, || Ok::<_, Infallible>(())),
        Err(JsonError::Preflight(prisena_json::JsonError::Limit {
            axis: prisena_json::JsonLimit::InputBytes,
            ..
        }))
    ));
    let mut value = schema();
    let mut nested = Value::Null;
    for _ in 0..MAX_JSON_DEPTH {
        nested = json!([nested]);
    }
    value["unknownEvidence"] = nested;
    assert!(matches!(
        parse_schema_value(&value),
        Err(JsonError::Preflight(prisena_json::JsonError::Limit {
            axis: prisena_json::JsonLimit::Depth,
            ..
        }))
    ));
    let mut value = schema();
    value["unknownEvidence"] = Value::Array(
        (0..10)
            .map(|_| Value::Array(vec![Value::Null; 512]))
            .collect(),
    );
    assert!(matches!(
        parse_schema_value(&value),
        Err(JsonError::Preflight(prisena_json::JsonError::Limit {
            axis: prisena_json::JsonLimit::Nodes,
            ..
        }))
    ));
    let mut value = schema();
    value["comment"] = json!("x".repeat(MAX_STRING_BYTES));
    assert!(parse_schema_value(&value).is_ok());
    value["comment"] = json!("x".repeat(MAX_STRING_BYTES + 1));
    assert!(parse_schema_value(&value).is_err());
}

#[test]
fn references_are_one_basename_and_declared_sizes_have_a_reference() {
    for name in [
        "",
        ".",
        "..",
        "../secret",
        "/secret",
        "folder/file",
        "folder\\file",
        "s3:object",
        "file%2fescape",
        "bad\nname",
    ] {
        let mut value = snapshot();
        value["baseManifestList"] = json!(name);
        assert!(parse_snapshot_value(&value).is_err(), "{name:?}");
    }
    assert!(validate_reference::<Infallible>(&"x".repeat(MAX_REFERENCE_BYTES)).is_ok());
    assert!(validate_reference::<Infallible>(&"x".repeat(MAX_REFERENCE_BYTES + 1)).is_err());
    let mut value = snapshot();
    value["changelogManifestListSize"] = json!(1);
    assert!(parse_snapshot_value(&value).is_err());
    value["changelogManifestList"] = json!("changelog-list-1");
    assert_eq!(
        parse_snapshot_value(&value)
            .unwrap()
            .changelog_manifest_list
            .unwrap()
            .declared_size,
        Some(1)
    );
    let mut value = snapshot();
    value["indexManifest"] = json!("../bad");
    assert!(parse_snapshot_value(&value).is_err());
}

#[test]
fn count_declarations_are_exact_and_only_physical_delta_is_signed() {
    for field in [
        "totalRecordCount",
        "changelogRecordCount",
        "nextRowId",
        "baseManifestListSize",
        "deltaManifestListSize",
        "timeMillis",
        "schemaId",
    ] {
        let mut value = snapshot();
        value[field] = json!(-1);
        assert!(parse_snapshot_value(&value).is_err(), "{field}");
    }
    for bad in [json!(0.5), json!(true), json!(9223372036854775808_u64)] {
        let mut value = snapshot();
        value["deltaRecordCount"] = bad;
        assert!(parse_snapshot_value(&value).is_err());
    }
    let mut value = snapshot();
    value["deltaRecordCount"] = json!(i64::MIN);
    value["watermark"] = json!(-1);
    value["logOffsets"] = json!({"0":-1});
    let parsed = parse_snapshot_value(&value).unwrap();
    assert_eq!(parsed.delta_record_count, Some(i64::MIN));
    assert_eq!(parsed.watermark, Some(-1));
    assert_eq!(parsed.log_offsets[&0], -1);
    value["logOffsets"] = json!({"00":0});
    assert!(parse_snapshot_value(&value).is_err());
}

#[derive(Clone, Debug, PartialEq)]
struct Stop {
    marker: u64,
}

#[test]
fn every_observed_checkpoint_preserves_the_original_non_display_interruption() {
    let bytes = serde_json::to_vec(&schema()).unwrap();
    let mut calls = 0;
    parse_schema(&bytes, 0, || {
        calls += 1;
        Ok::<_, Stop>(())
    })
    .unwrap();
    assert!(calls > 10);
    for stop_at in 1..=calls {
        let mut observed = 0;
        let result = parse_schema(&bytes, 0, || {
            observed += 1;
            if observed == stop_at {
                Err(Stop { marker: 99 })
            } else {
                Ok(())
            }
        });
        assert!(matches!(
            result,
            Err(JsonError::Interrupted(Stop { marker: 99 }))
        ));
    }
}

#[test]
fn malformed_source_does_not_echo_into_error_messages_or_panic() {
    let mut value = snapshot();
    value["baseManifestList"] = json!("/sensitive-source-token/secret");
    let error = parse_snapshot_value(&value).unwrap_err().to_string();
    assert!(!error.contains("sensitive-source-token"));
    assert!(error.len() < 256);
    for bytes in [
        b"".as_slice(),
        b"[]".as_slice(),
        b"null".as_slice(),
        b"{\"id\":1e9999}".as_slice(),
        b"\xff".as_slice(),
    ] {
        assert!(parse_schema(bytes, 0, || Ok::<_, Infallible>(())).is_err());
    }
}
