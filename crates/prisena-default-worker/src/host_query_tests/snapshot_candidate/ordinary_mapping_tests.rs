//! Parent-generated real files; child first Open uses the ordinary generated
//! adapter/current Job. This is not whole-query C or cold Worker qualification.
use super::*;
use datafusion::parquet::arrow::arrow_writer::{ArrowWriter, ArrowWriterOptions};
use std::collections::HashMap;

const CHILD_ROOT: &str = "PRISENA_DELTA_MAPPING_PARENT_ROOT";
fn parent(full: &str, mode: &str) -> Option<PathBuf> {
    if let Some(root) = std::env::var_os(CHILD_ROOT) {
        return Some(PathBuf::from(root));
    }
    let source = Source::new();
    let root = source.root.join(format!("mapping-{mode}"));
    std::fs::create_dir_all(root.join("_delta_log")).unwrap();
    let original_mode = if mode.starts_with("id") { "id" } else { "name" };
    let missing_id = mode.ends_with("without-ids");
    file(
        &root,
        "old.parquet",
        original_mode,
        false,
        missing_id,
        false,
    );
    file(&root, "new.parquet", original_mode, true, missing_id, false);
    let mut initial_metadata = metadata(original_mode, false, false);
    let mut initial_add = add_file(&root, "old.parquet");
    if mode.ends_with("partition") {
        let mut schema: serde_json::Value = serde_json::from_str(
            initial_metadata["metaData"]["schemaString"]
                .as_str()
                .unwrap(),
        )
        .unwrap();
        schema["fields"].as_array_mut().unwrap().push(json!({"name":"region","type":"string","nullable":true,"metadata":{"delta.columnMapping.id":4,"delta.columnMapping.physicalName":"col-region"}}));
        initial_metadata["metaData"]["schemaString"] = json!(schema.to_string());
        initial_metadata["metaData"]["partitionColumns"] = json!(["region"]);
        initial_metadata["metaData"]["configuration"]["delta.columnMapping.maxColumnId"] =
            json!("4");
        initial_add["add"]["partitionValues"] = json!({"col-region":"mapped-region"});
    }
    write_log(
        &root,
        0,
        &[
            json!({"protocol":{"minReaderVersion":2,"minWriterVersion":5}}),
            initial_metadata,
            initial_add,
        ],
    );
    let exact = full.split_once("::").unwrap().1;
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([exact, "--exact", "--nocapture", "--test-threads=1"])
        .env(CHILD_ROOT, root.canonicalize().unwrap())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        String::from_utf8_lossy(&output.stdout)
            .contains("test result: ok. 1 passed; 0 failed; 0 ignored;")
    );
    None
}
fn write_log(root: &Path, version: u64, actions: &[serde_json::Value]) {
    std::fs::write(
        root.join(format!("_delta_log/{version:020}.json")),
        actions
            .iter()
            .map(|action| action.to_string() + "\n")
            .collect::<String>(),
    )
    .unwrap();
}
fn metadata(mode: &str, evolved: bool, renamed: bool) -> serde_json::Value {
    let mut fields = vec![
        json!({"name":if renamed {"renamed value"} else {"value"},"type":"long","nullable":false,"metadata":{"delta.columnMapping.id":1,"delta.columnMapping.physicalName":"col-value"}}),
        json!({"name":"label","type":"string","nullable":true,"metadata":{"delta.columnMapping.id":2,"delta.columnMapping.physicalName":"col-label"}}),
    ];
    if evolved {
        fields.push(json!({"name":"added","type":"string","nullable":true,"metadata":{"delta.columnMapping.id":3,"delta.columnMapping.physicalName":"col-added"}}));
    }
    json!({"metaData":{"id":"flat-mapping-original","name":"actual mapped evolution","format":{"provider":"parquet","options":{}},"schemaString":json!({"type":"struct","fields":fields}).to_string(),"partitionColumns":[],"configuration":{"delta.columnMapping.mode":mode,"delta.columnMapping.maxColumnId":if evolved {"3"} else {"2"}}}})
}
fn add_file(root: &Path, name: &str) -> serde_json::Value {
    json!({"add":{"path":name,"size":std::fs::metadata(root.join(name)).unwrap().len(),"modificationTime":0,"dataChange":true,"partitionValues":{},"stats":"{\"numRecords\":999999}"}})
}
fn physical(name: &str, id: i32, kind: DataType, nullable: bool, missing_id: bool) -> Field {
    let field = Field::new(name, kind, nullable);
    if missing_id {
        field
    } else {
        field.with_metadata(HashMap::from([("PARQUET:field_id".into(), id.to_string())]))
    }
}
fn file(root: &Path, name: &str, mode: &str, evolved: bool, missing_id: bool, bad_type: bool) {
    let ids = if evolved { vec![3, 4, 5] } else { vec![1, 2] };
    let names = if mode == "id" {
        ["unrelated_value", "unrelated_label", "unrelated_added"]
    } else {
        ["col-value", "col-label", "col-added"]
    };
    let mut fields = vec![
        physical(
            names[0],
            1,
            if bad_type {
                DataType::Utf8
            } else {
                DataType::Int64
            },
            false,
            missing_id,
        ),
        physical(names[1], 2, DataType::Utf8, true, missing_id),
    ];
    let values: ArrayRef = if bad_type {
        Arc::new(StringArray::from(vec!["wrong"; ids.len()]))
    } else {
        Arc::new(Int64Array::from(ids))
    };
    let mut columns: Vec<ArrayRef> = vec![
        values,
        Arc::new(StringArray::from(if evolved {
            vec![Some("dup"), Some("dup"), None]
        } else {
            vec![Some(""), None]
        })),
    ];
    if evolved {
        fields.push(physical(names[2], 3, DataType::Utf8, true, missing_id));
        columns.push(Arc::new(StringArray::from(vec![
            Some("new"),
            None,
            Some(""),
        ])));
        fields.swap(0, 2);
        columns.swap(0, 2); // Real nonidentity file ordering.
    }
    let schema = Arc::new(Schema::new(fields));
    let batch = RecordBatch::try_new(schema.clone(), columns).unwrap();
    let options = ArrowWriterOptions::new().with_skip_arrow_metadata(true);
    let mut writer = ArrowWriter::try_new_with_options(
        std::fs::File::create(root.join(name)).unwrap(),
        schema,
        options,
    )
    .unwrap();
    writer.write(&batch).unwrap();
    writer.close().unwrap();
    let actual = SerializedFileReader::new(std::fs::File::open(root.join(name)).unwrap()).unwrap();
    for field in actual
        .metadata()
        .file_metadata()
        .schema_descr()
        .root_schema()
        .get_fields()
    {
        assert_eq!(field.get_basic_info().has_id(), !missing_id);
    }
    assert!(
        !actual
            .metadata()
            .file_metadata()
            .key_value_metadata()
            .into_iter()
            .flatten()
            .any(|kv| kv.key == "ARROW:schema")
    );
}
fn release(hosted: &HostedPlugin, session: &str, root: &Path) {
    assert!(
        hosted
            .workbench
            .release_session_reference(session, prisena_core::SessionReferenceKind::File)
            .unwrap()
    );
    for name in ["old.parquet", "new.parquet"] {
        wait_source_closed(&root.join(name));
    }
    assert_eq!(
        hosted.workbench.ownership_snapshot().fetched_result_bytes,
        0
    );
}
fn oracle(hosted: &HostedPlugin, session: &str, version: u64) {
    let value = if version == 2 {
        "\"renamed value\""
    } else {
        "value"
    };
    let expected = if version == 0 {
        vec![1, 2]
    } else {
        vec![1, 2, 3, 4, 5]
    };
    for _ in 0..2 {
        let query = claim_ordinary_query_with_settings(
            hosted,
            ordinary_query_probe::FUNCTION,
            session,
            &format!("SELECT COUNT(*) AS n, SUM({value}) AS total FROM data"),
            OrdinarySettings::Defaults,
        );
        let (_, _, batches) = decode_frame(&query.frame);
        let batch = &batches[0];
        assert_eq!(
            batch
                .column(0)
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap()
                .value(0),
            expected.len() as i64
        );
        assert_eq!(
            batch
                .column(1)
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap()
                .value(0),
            expected.iter().sum::<i64>()
        );
        drop(batches);
        drop(query);
    }
    let selected = if version == 0 {
        format!("SELECT {value}, label FROM data ORDER BY {value}")
    } else {
        format!("SELECT {value}, label, added FROM data ORDER BY {value}")
    };
    let query = claim_ordinary_query_with_settings(
        hosted,
        ordinary_query_probe::FUNCTION,
        session,
        &selected,
        OrdinarySettings::Defaults,
    );
    let (_, _, batches) = decode_frame(&query.frame);
    let values = batches
        .iter()
        .flat_map(|batch| {
            batch
                .column(0)
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap()
                .values()
                .iter()
                .copied()
        })
        .collect::<Vec<_>>();
    assert_eq!(values, expected);
    if version != 0 {
        let added = batches
            .iter()
            .flat_map(|batch| {
                batch
                    .column(2)
                    .as_any()
                    .downcast_ref::<StringArray>()
                    .unwrap()
                    .iter()
                    .map(|v| v.map(str::to_owned))
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        assert_eq!(
            added,
            vec![None, None, Some("new".into()), None, Some("".into())]
        );
    }
    drop(batches);
    drop(query);
    let query = claim_ordinary_query_with_settings(
        hosted,
        ordinary_query_probe::FUNCTION,
        session,
        &format!("SELECT {value} FROM data WHERE label = 'dup' ORDER BY {value} LIMIT 1 OFFSET 1"),
        OrdinarySettings::Defaults,
    );
    let (_, _, batches) = decode_frame(&query.frame);
    assert_eq!(rows(&batches), usize::from(version != 0));
    if version != 0 {
        assert_eq!(
            batches[0]
                .column(0)
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap()
                .value(0),
            4
        );
    }
    drop(batches);
    drop(query);
}
fn versions(root: &Path, mode: &str) {
    let (hosted, jobs) = multi_host(root);
    for version in 0..=2 {
        if version == 1 {
            write_log(
                root,
                1,
                &[metadata(mode, true, false), add_file(root, "new.parquet")],
            );
        }
        if version == 2 {
            write_log(root, 2, &[metadata(mode, true, true)]);
        }
        let (session, bytes) =
            open_table(&hosted, root, &format!("mapping-{mode}-{version}"), b"{}").unwrap();
        let doc: prisena_model::document::OpenDocumentResultV1 =
            serde_json::from_slice(&bytes).unwrap();
        doc.validate().unwrap();
        oracle(&hosted, &session, version);
        assert_jobs_released(&jobs);
        release(&hosted, &session, root);
    }
}
#[test]
fn actual_name_mapping_nullable_add_and_stable_identity_rename() {
    if let Some(root) = parent(
        concat!(
            module_path!(),
            "::actual_name_mapping_nullable_add_and_stable_identity_rename"
        ),
        "name",
    ) {
        versions(&root, "name");
    }
}
#[test]
fn actual_id_mapping_uses_real_field_ids_with_different_names_and_order() {
    if let Some(root) = parent(
        concat!(
            module_path!(),
            "::actual_id_mapping_uses_real_field_ids_with_different_names_and_order"
        ),
        "id",
    ) {
        versions(&root, "id");
    }
}
#[test]
fn actual_mapping_required_source_change_and_new_open_recover() {
    let Some(root) = parent(
        concat!(
            module_path!(),
            "::actual_mapping_required_source_change_and_new_open_recover"
        ),
        "id",
    ) else {
        return;
    };
    let (hosted, jobs) = multi_host(&root);
    let (session, _) = open_table(&hosted, &root, "mapping-source-old", b"{}").unwrap();
    oracle(&hosted, &session, 0);
    let path = root.join("old.parquet");
    let original = std::fs::read(&path).unwrap();
    let before = std::fs::metadata(&path).unwrap().modified().unwrap();
    std::fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .unwrap()
        .write_all(&[0])
        .unwrap();
    for round in 0..2 {
        let id = submit_ordinary_query_with_settings(
            &hosted,
            ordinary_query_probe::FUNCTION,
            &session,
            "SELECT COUNT(*) FROM data",
            OrdinarySettings::Defaults,
        );
        let terminal = hosted.wait_terminal(&id);
        assert_eq!(state(&terminal), JobState::Failed, "{terminal:?}");
        assert_eq!(failure_code(&terminal).as_deref(), Some("sourceChanged"));
        if round == 0 {
            std::fs::write(&path, &original).unwrap();
            std::fs::File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_times(std::fs::FileTimes::new().set_modified(before + Duration::from_secs(1)))
                .unwrap();
        }
    }
    release(&hosted, &session, &root);
    assert_jobs_released(&jobs);
    let (session, _) = open_table(&hosted, &root, "mapping-source-new", b"{}").unwrap();
    oracle(&hosted, &session, 0);
    release(&hosted, &session, &root);
    assert_jobs_released(&jobs);
}

#[test]
fn actual_name_mode_accepts_only_declared_physical_name_fallback_without_ids() {
    if let Some(root) = parent(
        concat!(
            module_path!(),
            "::actual_name_mode_accepts_only_declared_physical_name_fallback_without_ids"
        ),
        "name-without-ids",
    ) {
        versions(&root, "name");
    }
}
#[test]
fn actual_id_mode_missing_physical_ids_refuses_then_new_open_recovers() {
    let Some(root) = parent(
        concat!(
            module_path!(),
            "::actual_id_mode_missing_physical_ids_refuses_then_new_open_recovers"
        ),
        "id-without-ids",
    ) else {
        return;
    };
    let (hosted, jobs) = multi_host(&root);
    let (session, _) = open_table(&hosted, &root, "missing-id-open", b"{}").unwrap();
    let id = submit_ordinary_query_with_settings(
        &hosted,
        ordinary_query_probe::FUNCTION,
        &session,
        "SELECT value FROM data",
        OrdinarySettings::Defaults,
    );
    let failed = hosted.wait_terminal(&id);
    assert_eq!(state(&failed), JobState::Failed, "{failed:?}");
    assert_eq!(
        failure_code(&failed).as_deref(),
        Some("queryExecutionFailed")
    );
    // Missing original IDs refuse during execution. This failed Run retains
    // plan evidence, with no Results payload, under the ordinary Query contract.
    let reference = failed
        .result
        .expect("missing IDs retain failed Run evidence");
    assert_eq!(reference.encoded_bytes, 0);
    let (envelope, segment) = run_evidence_segment(&hosted, &id);
    assert!(envelope.result_coverage.is_none());
    assert!(
        segment_records(&segment)
            .iter()
            .any(|record| record["record"] == "planPhase")
    );
    hosted
        .workbench
        .accept_decoded_result(&id, reference)
        .unwrap();
    assert!(hosted.connection.is_live());
    release(&hosted, &session, &root);
    assert_jobs_released(&jobs);
    file(&root, "old.parquet", "id", false, false, false);
    write_log(
        &root,
        0,
        &[
            json!({"protocol":{"minReaderVersion":2,"minWriterVersion":5}}),
            metadata("id", false, false),
            add_file(&root, "old.parquet"),
        ],
    );
    let (session, _) = open_table(&hosted, &root, "matching-id-new-open", b"{}").unwrap();
    oracle(&hosted, &session, 0);
    release(&hosted, &session, &root);
    assert_jobs_released(&jobs);
}

#[test]
fn actual_ordinary_mapped_partition_only_and_count_without_data_fields() {
    let Some(root) = parent(
        concat!(
            module_path!(),
            "::actual_ordinary_mapped_partition_only_and_count_without_data_fields"
        ),
        "id-partition",
    ) else {
        return;
    };
    let (hosted, jobs) = multi_host(&root);
    let (session, _) = open_table(&hosted, &root, "mapped-partition-only-open", b"{}").unwrap();
    for _ in 0..2 {
        // No value/order/key column is selected: original source input has
        // only its synthetic ID; the original transform supplies region.
        let claimed = claim_ordinary_query_with_settings(
            &hosted,
            ordinary_query_probe::FUNCTION,
            &session,
            "SELECT region FROM data",
            OrdinarySettings::Defaults,
        );
        let (_, _, batches) = decode_frame(&claimed.frame);
        let actual = batches
            .iter()
            .flat_map(|batch| {
                batch
                    .column(0)
                    .as_any()
                    .downcast_ref::<StringArray>()
                    .unwrap()
                    .iter()
                    .map(|value| value.map(str::to_owned))
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        assert_eq!(
            actual,
            vec![Some("mapped-region".into()), Some("mapped-region".into())]
        );
        drop(batches);
        drop(claimed);
        let claimed = claim_ordinary_query_with_settings(
            &hosted,
            ordinary_query_probe::FUNCTION,
            &session,
            "SELECT COUNT(*) AS n FROM data",
            OrdinarySettings::Defaults,
        );
        let (_, _, batches) = decode_frame(&claimed.frame);
        assert_eq!(
            batches.iter().map(|batch| batch.num_rows()).sum::<usize>(),
            1
        );
        assert_eq!(
            batches[0]
                .column(0)
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap()
                .value(0),
            2
        );
        drop(batches);
        drop(claimed);
        assert_jobs_released(&jobs);
    }
    release(&hosted, &session, &root);
    assert_jobs_released(&jobs);
}
