//! Genuine bounded leaf replay; original official Action is an independent
//! test oracle only. These units grant no held-source/Task/P/C/row authority.
use super::*;
use prisena_delta::DeltaActionOrigin;

struct MemoryLogs(Vec<Arc<[u8]>>);
impl DeltaInput for MemoryLogs {
    type Error = std::convert::Infallible;
    fn list_log(&mut self, _: DeltaListingLimits) -> Result<Vec<DeltaLogEntry>, Self::Error> {
        Ok(self
            .0
            .iter()
            .enumerate()
            .map(|(version, bytes)| DeltaLogEntry {
                name: format!("{version:020}.json"),
                kind: DeltaLogEntryKind::File,
                bytes: bytes.len() as u64,
            })
            .collect())
    }
    fn capture(&mut self, name: &str, max: usize) -> Result<Arc<[u8]>, Self::Error> {
        // The leaf requests the exact root-relative recipe member, while
        // list_log advertises only its immediate _delta_log filename.
        let index: usize = name
            .strip_prefix("_delta_log/")
            .and_then(|name| name.strip_suffix(".json"))
            .expect("the fixture receives an original JSON recipe path")
            .parse()
            .expect("the fixture JSON Version is decimal");
        assert_eq!(name, format!("_delta_log/{index:020}.json"));
        assert!(self.0[index].len() <= max);
        Ok(self.0[index].clone())
    }
    fn checkpoint(&mut self) -> Result<(), Self::Error> {
        Ok(())
    }
}
fn inspect_logs(
    logs: &[Vec<u8>],
) -> Result<DeltaInspection, prisena_delta::DeltaError<std::convert::Infallible>> {
    prisena_delta::inspect(
        &mut MemoryLogs(
            logs.iter()
                .map(|bytes| Arc::from(bytes.as_slice()))
                .collect(),
        ),
        &DeltaOpenBudget::default(),
    )
}
fn ndjson(actions: &[Value]) -> Vec<u8> {
    actions
        .iter()
        .map(|value| value.to_string() + "\n")
        .collect::<String>()
        .into_bytes()
}
fn next_add(path: &str, tags: Value) -> Value {
    json!({"add":{"path":path,"size":12,"modificationTime":8765,"dataChange":true,"partitionValues":{"region":"next"},"stats":"{\"numRecords\":999999}","tags":tags}})
}
fn remove(path: &str) -> Value {
    json!({"remove":{"path":path,"dataChange":true}})
}
fn converted(i: &DeltaInspection) -> OriginalInputs {
    borrowed_profile(i).unwrap();
    original_inputs_from_logs(i, |index| Ok(i.captured_logs[index].bytes.as_ref())).unwrap()
}
fn official_active(logs: &[Vec<u8>]) -> BTreeMap<String, Add> {
    let mut active = BTreeMap::new();
    for log in logs {
        for action in
            serde_json::Deserializer::from_slice(log).into_iter::<deltalake_core::kernel::Action>()
        {
            match action.unwrap() {
                deltalake_core::kernel::Action::Add(add) => {
                    active.insert(add.path.clone(), add);
                }
                deltalake_core::kernel::Action::Remove(remove) => {
                    active.remove(&remove.path);
                }
                _ => (),
            }
        }
    }
    active
}
fn assert_adds(i: &DeltaInspection, logs: &[Vec<u8>]) {
    let actual = converted(i);
    let expected = official_active(logs);
    assert_eq!(actual.adds.len(), expected.len());
    for add in &actual.adds {
        let expected = expected.get(&add.path).unwrap();
        assert_eq!(
            serde_json::to_value(add).unwrap(),
            serde_json::to_value(expected).unwrap()
        );
    }
}
#[test]
fn original_final_adds_and_current_metadata_use_their_real_json_versions_and_physical_lines() {
    let (_, v0) = replay(false, None, None, json!({}));
    let metadata = serde_json::Deserializer::from_slice(&v0)
        .into_iter::<Value>()
        .map(Result::unwrap)
        .find(|value| value.get("metaData").is_some())
        .unwrap();
    let mut metadata = metadata;
    metadata["metaData"]["name"] = json!("current metadata at Version1");
    let mut v1 = b"\n \n".to_vec();
    v1.extend(ndjson(&[next_add("second.parquet", json!({})), metadata]));
    let logs = vec![v0, v1, ndjson(&[remove("part%20one.parquet")])];
    let inspection = inspect_logs(&logs).unwrap();
    assert_eq!(inspection.version, 2);
    assert_eq!(inspection.active_files.len(), 1);
    assert_eq!(
        inspection.active_files[0].origin,
        DeltaActionOrigin::Json {
            version: 1,
            line: 3
        }
    );
    assert_eq!(inspection.active_files[0].added_version, Some(1));
    let actual = converted(&inspection);
    assert_eq!(actual.metadata.name(), Some("current metadata at Version1"));
    assert_eq!(actual.adds[0].tags, Some(HashMap::new()));
    assert_adds(&inspection, &logs);
}
#[test]
fn remove_and_readd_same_original_path_preserves_new_add_tags_none_null_empty_and_values() {
    for tags in [
        None,
        Some(Value::Null),
        Some(json!({})),
        Some(json!({"new":"second"})),
        Some(json!({"nullable":null})),
    ] {
        let (_, v0) = replay(false, None, Some(json!({"old":"first"})), json!({}));
        let mut add = next_add("part%20one.parquet", tags.clone().unwrap_or(Value::Null));
        if tags.is_none() {
            add["add"].as_object_mut().unwrap().remove("tags");
        }
        let logs = vec![v0, ndjson(&[remove("part%20one.parquet")]), ndjson(&[add])];
        let inspection = inspect_logs(&logs).unwrap();
        assert_eq!(
            inspection.active_files[0].origin,
            DeltaActionOrigin::Json {
                version: 2,
                line: 1
            }
        );
        assert_adds(&inspection, &logs);
    }
}
#[test]
fn final_commit_without_add_keeps_adds_from_multiple_earlier_logs_and_real_empty_seed() {
    let (_, v0) = replay(false, None, None, json!({}));
    let logs = vec![
        v0.clone(),
        ndjson(&[next_add("second.parquet", json!({}))]),
        ndjson(&[json!({"commitInfo":{"operation":"real last commit without Add"}})]),
    ];
    let inspection = inspect_logs(&logs).unwrap();
    assert_eq!(inspection.version, 2);
    assert_eq!(inspection.active_files.len(), 2);
    assert_adds(&inspection, &logs);
    let empty = vec![v0, ndjson(&[remove("part%20one.parquet")])];
    let inspection = inspect_logs(&empty).unwrap();
    assert_eq!(inspection.version, 1);
    assert!(inspection.active_files.is_empty());
    assert!(converted(&inspection).adds.is_empty());
}
#[test]
fn bounded_contiguous_logs_and_aggregate_raw_bytes_refuse_before_constructor_copy() {
    let (_, v0) = replay(false, None, None, json!({}));
    let mut logs = vec![v0];
    logs.extend((1..MAX_JSON_LOGS).map(|_| ndjson(&[json!({"commitInfo":{}})])));
    let inspection = inspect_logs(&logs).unwrap();
    borrowed_profile(&inspection).unwrap();
    assert_eq!(inspection.version, (MAX_JSON_LOGS - 1) as u64);
    assert_adds(&inspection, &logs);
    let bytes = logs.iter().map(Vec::len).sum::<usize>();
    logs.last_mut()
        .unwrap()
        .extend(std::iter::repeat_n(b' ', MAX_LOG_BYTES - bytes));
    borrowed_profile(&inspect_logs(&logs).unwrap()).unwrap();
    logs.last_mut().unwrap().push(b' ');
    assert!(borrowed_profile(&inspect_logs(&logs).unwrap()).is_err());
    logs.last_mut().unwrap().pop();
    logs.push(ndjson(&[json!({"commitInfo":{}})]));
    assert!(
        inspect_logs(&logs).is_err(),
        "ordinary leaf max_commits remains64"
    );
}
#[test]
fn mismatched_held_log_origin_path_and_schema_protocol_changes_cannot_select_a_source() {
    let (_, v0) = replay(false, None, None, json!({}));
    let logs = vec![
        v0,
        ndjson(&[next_add("second.parquet", json!({}))]),
        ndjson(&[remove("part%20one.parquet")]),
    ];
    let inspection = inspect_logs(&logs).unwrap();
    borrowed_profile(&inspection).unwrap();
    assert!(original_inputs_from_logs(&inspection, |_| Ok(logs[2].as_slice())).is_err());
    let mut wrong = inspection.clone();
    wrong.active_files[0].origin = DeltaActionOrigin::Json {
        version: 2,
        line: 1,
    };
    wrong.active_files[0].added_version = Some(2);
    assert!(
        original_inputs_from_logs(&wrong, |index| Ok(logs[index].as_slice())).is_err(),
        "Remove line is never an Add source"
    );
    let mut wrong = inspection.clone();
    wrong.active_files[0].identity.path = "foreign.parquet".into();
    assert!(original_inputs_from_logs(&wrong, |index| Ok(logs[index].as_slice())).is_err());
    // NoDV permits the finite current-schema evolution family. Exact raw
    // historic schema equality remains the separate DV-family restriction.
    // Exercise that refusal on a genuine re-decoded DV Protocol, rather than
    // expecting the old NoDV-only same-schema rule to return.
    let mut dv_logs = logs.clone();
    let mut actions = serde_json::Deserializer::from_slice(&dv_logs[0])
        .into_iter::<Value>()
        .map(Result::unwrap)
        .collect::<Vec<_>>();
    assert!(actions[0].get("protocol").is_some());
    actions[0] = json!({"protocol":{"minReaderVersion":3,"minWriterVersion":7,"readerFeatures":["deletionVectors"],"writerFeatures":["deletionVectors"]}});
    dv_logs[0] = ndjson(&actions);
    let mut wrong = inspect_logs(&dv_logs).unwrap();
    borrowed_profile(&wrong).unwrap();
    wrong.history[0]
        .metadata_change
        .as_mut()
        .unwrap()
        .schema_string
        .push(' ');
    assert!(borrowed_profile(&wrong).is_err());
    let mut wrong = inspection.clone();
    wrong.history[0]
        .protocol_change
        .as_mut()
        .unwrap()
        .min_writer_version = 3;
    assert!(borrowed_profile(&wrong).is_err());
    let mut wrong = inspection.clone();
    wrong.captured_logs[1].version = 2;
    assert!(borrowed_profile(&wrong).is_err());
}

#[test]
fn native_direct_recipe_and_each_active_line_scratch_scale_from_actual_counts() {
    use deltalake_core::delta_datafusion::native_layout::ReconciledInputLayout;
    fn layout(logs: usize, adds: usize) -> ReconciledInputLayout {
        ReconciledInputLayout {
            fields: 1,
            field_name_bytes: 6,
            active_adds: adds,
            recipe_members: logs,
            schema_json_bytes: 100,
            source_string_bytes: 100 + adds * 12,
            map_entries: 0,
            partition_entries: 0,
            tag_entries: 0,
            path_bytes: adds * 12,
            stats_bytes: 0,
            partition_key_bytes: 0,
            partition_value_bytes: 0,
            tag_key_bytes: 0,
            tag_value_bytes: 0,
            partition_columns: 0,
            root_url_bytes: 104,
            recipe_path_bytes: logs * "_delta_log/00000000000000000000.json".len(),
        }
    }
    let first = layout(1, 2).direct_constructor_additions(32, 2048).unwrap();
    let second = layout(2, 2).direct_constructor_additions(32, 2048).unwrap();
    let third = layout(3, 2).direct_constructor_additions(32, 2048).unwrap();
    assert!(second.recipe_and_url > first.recipe_and_url);
    assert_eq!(
        third.recipe_and_url - second.recipe_and_url,
        second.recipe_and_url - first.recipe_and_url
    );
    assert_eq!(first.tags_presence_scratch, 16 * 2 + 4 * 2048);
    assert_eq!(first.tags_path_strings, 2048);
    assert_eq!(
        layout(3, 0)
            .direct_constructor_additions(32, 2048)
            .unwrap()
            .tags_presence_scratch,
        0
    );
    assert_eq!(
        layout(3, 0)
            .direct_constructor_additions(32, 2048)
            .unwrap()
            .tags_path_strings,
        0
    );
    assert!(
        layout(MAX_JSON_LOGS, 2)
            .direct_constructor_components()
            .is_ok()
    );
    assert!(
        layout(MAX_JSON_LOGS, 2)
            .native_metadata_kernel_components()
            .is_ok()
    );
    for logs in [0, MAX_JSON_LOGS + 1] {
        assert!(layout(logs, 2).direct_constructor_components().is_err());
        assert!(
            layout(logs, 2)
                .direct_constructor_additions(32, 2048)
                .is_err()
        );
        assert!(layout(logs, 2).native_metadata_kernel_components().is_err());
    }
    assert!(
        layout(MAX_JSON_LOGS + 1, 2)
            .constructor_components()
            .is_ok(),
        "legacy generic member profile is preserved"
    );
}

#[test]
fn native_datafusion_recipe_getter_accepts_one_two_sixty_four_and_refuses_zero_sixty_five() {
    use deltalake_core::delta_datafusion::native_layout::{
        NativeLayoutError, ReconciledInputLayout,
    };
    // Pure public getter on borrowed dimensions. This constructs no Snapshot,
    // provider, account, runtime, source, Task or row authority. The current
    // Mac ARM/align16 cohort is still a required external compiled gate.
    let mut input = ReconciledInputLayout {
        fields: 2,
        field_name_bytes: 8,
        active_adds: 2,
        recipe_members: 1,
        schema_json_bytes: 128,
        source_string_bytes: 512,
        path_bytes: 20,
        root_url_bytes: "file:///real-held-root/".len(),
        recipe_path_bytes: "_delta_log/00000000000000000000.json".len(),
        ..Default::default()
    };
    let one = input.native_metadata_datafusion_components().unwrap();
    for members in [2, 64] {
        input.recipe_members = members;
        input.recipe_path_bytes = members * "_delta_log/00000000000000000000.json".len();
        assert_eq!(
            input.native_metadata_datafusion_components().unwrap(),
            one,
            "DF has no per-log constructor; direct C/foreign P/source families pay their own N requests"
        );
    }
    for members in [0, 65] {
        input.recipe_members = members;
        input.recipe_path_bytes = members * "_delta_log/00000000000000000000.json".len();
        assert_eq!(
            input.native_metadata_datafusion_components(),
            Err(NativeLayoutError::Platform)
        );
    }
}

#[path = "logical_mapping_tests.rs"]
mod mapping_profiles;
