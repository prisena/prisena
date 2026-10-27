//! Actual leaf replay to original typed inputs, independent of native authority.
use super::*;
fn metadata(mode: &str, added: bool, renamed: bool) -> Value {
    let mut fields = vec![
        json!({"name":if renamed {"renamed value"}else{"quoted value"},"type":"long","nullable":false,"metadata":{"delta.columnMapping.id":1,"delta.columnMapping.physicalName":"col-v"}}),
    ];
    if added {
        fields.push(json!({"name":"added","type":"string","nullable":true,"metadata":{"delta.columnMapping.id":2,"delta.columnMapping.physicalName":"col-added"}}));
    }
    json!({"metaData":{"id":"real-mapped-history","format":{"provider":"parquet","options":{}},"schemaString":json!({"type":"struct","fields":fields}).to_string(),"partitionColumns":[],"configuration":{"delta.columnMapping.mode":mode,"delta.columnMapping.maxColumnId":if added {"2"} else {"1"}}}})
}
fn logs(mode: &str) -> Vec<Vec<u8>> {
    vec![
        ndjson(&[
            json!({"protocol":{"minReaderVersion":2,"minWriterVersion":5}}),
            metadata(mode, false, false),
            json!({"add":{"path":"old.parquet","size":12,"modificationTime":0,"dataChange":true,"partitionValues":{},"tags":{}}}),
        ]),
        ndjson(&[
            metadata(mode, true, false),
            json!({"add":{"path":"new.parquet","size":12,"modificationTime":0,"dataChange":true,"partitionValues":{}}}),
        ]),
        ndjson(&[metadata(mode, true, true)]),
    ]
}
#[test]
fn genuine_mapped_history_keeps_current_schema_version_and_original_add_line_tags() {
    for mode in ["name", "id"] {
        let logs = logs(mode);
        let i = inspect_logs(&logs).unwrap();
        assert_eq!(i.version, 2);
        assert_eq!(i.metadata.schema.nodes[1].name, "renamed value");
        assert!(matches!(
            prisena_delta::classify_no_dv_source_candidate(
                &i,
                || Ok::<_, std::convert::Infallible>(())
            ),
            Ok(DeltaSourceCandidate::Unsupported(_))
        ));
        assert_eq!(
            prisena_delta::classify_local_source_candidate(
                &i,
                || Ok::<_, std::convert::Infallible>(())
            ),
            Ok(DeltaSourceCandidate::FlatScalarStringPartitionMappedV1)
        );
        let typed = converted(&i);
        assert_eq!(typed.metadata.schema_string(), &i.metadata.schema.raw);
        assert_eq!(
            typed
                .adds
                .iter()
                .find(|add| add.path == "old.parquet")
                .unwrap()
                .tags,
            Some(HashMap::new())
        );
        assert_eq!(
            typed
                .adds
                .iter()
                .find(|add| add.path == "new.parquet")
                .unwrap()
                .tags,
            None
        );
        assert_eq!(
            i.active_files
                .iter()
                .find(|file| file.relative_path == "old.parquet")
                .unwrap()
                .origin,
            DeltaActionOrigin::Json {
                version: 0,
                line: 3
            }
        );
    }
}
#[test]
fn original_captured_metadata_mode_transition_is_refused_after_paid_parse() {
    let mut logs = logs("id");
    logs[0] = ndjson(&[
        json!({"protocol":{"minReaderVersion":2,"minWriterVersion":5}}),
        metadata("name", false, false),
        json!({"add":{"path":"old.parquet","size":12,"modificationTime":0,"dataChange":true,"partitionValues":{}}}),
    ]);
    let i = inspect_logs(&logs).unwrap();
    borrowed_profile(&i).unwrap();
    let error = original_inputs_from_logs(&i, |index| Ok(i.captured_logs[index].bytes.as_ref()))
        .err()
        .unwrap();
    assert!(error.to_string().contains("mapping mode transition"));
}
// Change the raw last metadata action, then let the real leaf rebuild its
// immutable admitted JSON. No mutable DeltaJsonValue or hand-built admitted tree.
fn logs_with_current_schema_change(change: impl FnOnce(&mut Value)) -> Vec<Vec<u8>> {
    let mut original = logs("id");
    let mut action = metadata("id", true, true);
    let mut schema: Value =
        serde_json::from_str(action["metaData"]["schemaString"].as_str().unwrap()).unwrap();
    change(&mut schema);
    action["metaData"]["schemaString"] = json!(schema.to_string());
    original[2] = ndjson(&[action]);
    original
}
#[test]
fn mapped_borrowed_raw_proof_rejects_duplicate_id_and_noncanonical_field_metadata() {
    let i = inspect_logs(&logs("id")).unwrap();
    borrowed_profile(&i).unwrap();
    for case in 0..4 {
        let mut changed = i.clone();
        match case {
            0 => {
                // Genuine duplicate raw IDs already fail the leaf's schema
                // admission. The borrowed guard separately rejects a corrupted
                // typed node that disagrees with that immutable original JSON.
                let duplicate = logs_with_current_schema_change(|schema| {
                    schema["fields"][1]["metadata"]["delta.columnMapping.id"] = json!(1);
                });
                assert!(matches!(
                    inspect_logs(&duplicate),
                    Err(prisena_delta::DeltaError::Invalid {
                        subject: "schema",
                        reason: "duplicate column mapping ID",
                    })
                ));
                changed.metadata.schema.nodes[2].mapping_id = Some(1);
            }
            1 => {
                changed.metadata.schema.nodes[1].physical_name = Some("value".into());
            }
            2 => {
                let noncanonical = logs_with_current_schema_change(|schema| {
                    schema["fields"][0]["metadata"]["delta.columnMapping.nested.ids"] =
                        json!({"x.element":3});
                });
                changed = inspect_logs(&noncanonical).unwrap();
                assert_eq!(
                    changed.metadata.schema.json["fields"][0]["metadata"]["delta.columnMapping.nested.ids"],
                    json!({"x.element":3})
                );
            }
            _ => {
                changed.metadata.schema.nodes[1].mapping_id = Some(i32::MAX as u64 + 1);
            }
        }
        assert!(borrowed_profile(&changed).is_err(), "case {case}");
    }
}

fn physical_name_case_fixture(mode: &str, first: &str, second: &str) -> DeltaInspection {
    let mut action = metadata(mode, true, false);
    let mut schema: Value =
        serde_json::from_str(action["metaData"]["schemaString"].as_str().unwrap()).unwrap();
    schema["fields"][0]["metadata"]["delta.columnMapping.physicalName"] = json!(first);
    schema["fields"][1]["metadata"]["delta.columnMapping.physicalName"] = json!(second);
    action["metaData"]["schemaString"] = json!(schema.to_string());
    inspect_logs(&[ndjson(&[
        json!({"protocol":{"minReaderVersion":2,"minWriterVersion":5}}),
        action,
        json!({"add":{"path":"original.parquet","size":12,"modificationTime":0,"dataChange":true,"partitionValues":{}}}),
    ])]).unwrap()
}
#[test]
fn original_physical_case_collision_is_refused_without_allocation_before_official_formatted_error()
{
    use crate::checked_rows::query_validation::tests::{Requests, observed};
    use delta_kernel::{schema::StructType, table_features::ColumnMappingMode};
    for (mode, official) in [
        ("name", ColumnMappingMode::Name),
        ("id", ColumnMappingMode::Id),
    ] {
        for (first, second) in [
            ("col-a".to_owned(), "COL-A".to_owned()),
            ("x".repeat(63) + "a", "X".repeat(63) + "A"),
        ] {
            let original = physical_name_case_fixture(mode, &first, &second);
            assert_ne!(
                original.metadata.schema.nodes[1].mapping_id,
                original.metadata.schema.nodes[2].mapping_id
            );
            assert_eq!(
                prisena_delta::classify_local_source_candidate(&original, || Ok::<
                    _,
                    std::convert::Infallible,
                >(())),
                Ok(DeltaSourceCandidate::FlatScalarStringPartitionMappedV1)
            );
            let (result, requests) = observed(|| borrowed_profile(&original));
            assert_eq!(requests, Requests::default());
            assert_eq!(
                result,
                Err("flat unique logical/physical field and original CM metadata profile")
            );
            // Caller-paid source oracle: original root MakePhysical accepts the
            // exact-distinct sibling names, then original StateInfo's later
            // StructType::try_new case-fold check would allocate this error.
            let logical: StructType = serde_json::from_str(&original.metadata.schema.raw).unwrap();
            let physical = logical.make_physical(official).unwrap();
            let error = StructType::try_new(physical.fields().cloned()).unwrap_err();
            assert!(
                error
                    .to_string()
                    .contains("Duplicate field name (case-insensitive)")
            );
        }
    }
}
#[test]
fn case_distinct_physical_names_remain_eligible_including_64_byte_boundary() {
    use crate::checked_rows::query_validation::tests::{Requests, observed};
    for mode in ["name", "id"] {
        for (first, second) in [
            ("col-a".to_owned(), "COL-b".to_owned()),
            ("x".repeat(63) + "a", "X".repeat(63) + "b"),
        ] {
            let original = physical_name_case_fixture(mode, &first, &second);
            let (result, requests) = observed(|| borrowed_profile(&original));
            assert_eq!(requests, Requests::default());
            assert_eq!(result, Ok(()));
        }
    }
}
