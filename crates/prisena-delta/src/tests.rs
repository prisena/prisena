use super::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Default)]
struct Memory {
    files: BTreeMap<String, Arc<[u8]>>,
    extra: Vec<DeltaLogEntry>,
    reads: Vec<String>,
    checks: usize,
    stop_at: Option<usize>,
}
impl Memory {
    fn commit(&mut self, version: u64, actions: &[Value]) {
        let text = actions
            .iter()
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join("\n")
            + "\n";
        self.files
            .insert(format!("{version:020}.json"), Arc::from(text.into_bytes()));
    }
    fn hint(&mut self, value: Value) {
        self.files.insert(
            "_last_checkpoint".into(),
            Arc::from(value.to_string().into_bytes()),
        );
    }
}
impl DeltaInput for Memory {
    type Error = &'static str;
    fn list_log(&mut self, _limits: DeltaListingLimits) -> Result<Vec<DeltaLogEntry>, Self::Error> {
        let mut entries = self
            .files
            .iter()
            .map(|(name, bytes)| DeltaLogEntry {
                name: name.clone(),
                kind: DeltaLogEntryKind::File,
                bytes: bytes.len() as u64,
            })
            .collect::<Vec<_>>();
        entries.extend(self.extra.clone());
        Ok(entries)
    }
    fn capture(&mut self, path: &str, max: usize) -> Result<Arc<[u8]>, Self::Error> {
        self.reads.push(path.into());
        let bytes = self
            .files
            .get(path.strip_prefix("_delta_log/").ok_or("bad scope")?)
            .ok_or("missing")?;
        if bytes.len() > max {
            return Err("caller source limit");
        }
        Ok(bytes.clone())
    }
    fn checkpoint(&mut self) -> Result<(), Self::Error> {
        self.checks += 1;
        if self.stop_at == Some(self.checks) {
            Err("exact cancellation marker")
        } else {
            Ok(())
        }
    }
}
fn protocol() -> Value {
    json!({"protocol":{"minReaderVersion":1,"minWriterVersion":2}})
}
fn metadata(fields: Value) -> Value {
    json!({"metaData":{"id":"table-id","format":{"provider":"parquet","options":{}},"schemaString":json!({"type":"struct","fields":fields}).to_string(),"partitionColumns":[],"configuration":{}}})
}
fn id_fields() -> Value {
    json!([{"name":"id","type":"long","nullable":false,"metadata":{}}])
}
fn add(path: &str) -> Value {
    json!({"add":{"path":path,"size":123,"modificationTime":7,"dataChange":true,"partitionValues":{},"stats":"{\"numRecords\":3}"}})
}
fn remove(path: &str) -> Value {
    json!({"remove":{"path":path,"dataChange":true}})
}
fn demo() -> Memory {
    let mut m = Memory::default();
    m.commit(0, &[protocol(), metadata(id_fields()), add("part.parquet")]);
    m
}
fn read(m: &mut Memory) -> DeltaInspection {
    inspect(m, &DeltaOpenBudget::default()).unwrap()
}
fn dv(offset: u64) -> Value {
    json!({"storageType":"u","pathOrInlineDv":"vBn[lx{q8@P<9BNH/isA","offset":offset,"sizeInBytes":36,"cardinality":2})
}

#[test]
fn complete_capture_keeps_real_optional_facts_and_no_row_claim() {
    let mut m = demo();
    let x = read(&mut m);
    assert_eq!(x.version, 0);
    assert_eq!(
        x.recipe,
        DeltaReplayRecipe {
            base: None,
            tail: Some(DeltaJsonRecipe {
                first_version: 0,
                last_version: 0
            }),
        }
    );
    assert_eq!(x.active_files.len(), 1);
    assert_eq!(x.active_files[0].declared_records, Some(3));
    assert_eq!(x.metadata.created_time, None);
    assert_eq!(x.history[0].timestamp, None);
    assert_eq!(x.history[0].counts.add, 1);
    assert_eq!(x.history[0].counts.metadata, 1);
    assert_eq!(x.metadata.schema.nodes.len(), 2);
    assert_eq!(x.metadata.schema.nodes[1].parent, Some(0));
    assert!(
        x.rows_unadmitted
            .contains(&DeltaRowUnadmitted::MetadataOnly)
    );
    assert_eq!(
        x.metadata_source_bytes,
        x.captured_logs[0].bytes.len() as u64
    );
    assert_eq!(m.reads, vec!["_delta_log/00000000000000000000.json"]);
}
#[test]
fn add_remove_identity_includes_dv_and_offset_not_size_or_cardinality() {
    let mut m = Memory::default();
    let mut a = add("part.parquet");
    a["add"]["deletionVector"] = dv(1);
    let mut b = a.clone();
    b["add"]["deletionVector"] = dv(2);
    m.commit(0, &[protocol(), metadata(id_fields()), a]);
    let mut r = remove("part.parquet");
    let mut d = dv(1);
    d["sizeInBytes"] = json!(99);
    d["cardinality"] = json!(7);
    r["remove"]["deletionVector"] = d;
    // Add-new may precede Remove-old within one valid atomic DV transition.
    m.commit(1, &[b, r]);
    let x = read(&mut m);
    assert_eq!(x.active_files.len(), 1);
    assert_eq!(
        x.active_files[0]
            .deletion_vector
            .as_ref()
            .unwrap()
            .identity
            .offset,
        Some(2)
    );
    assert!(
        x.rows_unadmitted
            .contains(&DeltaRowUnadmitted::DeletionVectors)
    );
}
#[test]
fn evolution_partition_and_real_commit_info_are_retained() {
    let mut m = demo();
    let fields = json!([{"name":"id","type":"long","nullable":false,"metadata":{}},{"name":"label","type":"string","nullable":true,"metadata":{}}]);
    let mut meta = metadata(fields);
    meta["metaData"]["partitionColumns"] = json!(["label"]);
    let mut file = add("label=east/second.parquet");
    file["add"]["partitionValues"] = json!({"label":"east"});
    m.commit(1,&[json!({"commitInfo":{"timestamp":0,"operation":"WRITE","operationParameters":{"mode":"Append"}}}),meta,file,remove("part.parquet")]);
    let x = read(&mut m);
    assert_eq!(x.version, 1);
    assert_eq!(x.active_files.len(), 1);
    assert_eq!(x.metadata.schema.nodes.len(), 3);
    assert_eq!(x.history[0].timestamp, None);
    assert_eq!(x.history[1].timestamp, Some(0));
    assert_eq!(x.history[1].operation.as_deref(), Some("WRITE"));
    assert!(
        x.history[1]
            .metadata_change
            .as_ref()
            .unwrap()
            .schema_string
            .contains("label")
    );
    assert_eq!(
        x.active_files[0]
            .partition_values
            .get("label")
            .unwrap()
            .as_deref(),
        Some("east")
    );
}
#[test]
fn incomplete_history_never_silently_selects_older_json() {
    let mut m = demo();
    m.commit(2, &[add("second.parquet")]);
    assert!(matches!(
        inspect(&mut m, &Default::default()),
        Err(DeltaError::MissingHistory {
            selected: 2,
            missing: 1
        })
    ));
    assert!(m.reads.is_empty());
}
#[test]
fn checkpoint_and_last_checkpoint_versions_participate_in_selection() {
    for name in [
        "00000000000000000002.checkpoint.parquet",
        "00000000000000000002.checkpoint.0000000001.0000000002.parquet",
        "00000000000000000002.checkpoint.12345678-1234-1234-1234-123456789abc.json",
    ] {
        let mut m = demo();
        m.extra.push(DeltaLogEntry {
            name: name.into(),
            kind: DeltaLogEntryKind::File,
            bytes: 1,
        });
        assert!(matches!(
            inspect(&mut m, &Default::default()),
            Err(DeltaError::CheckpointRequired {
                selected: 2,
                missing: 1
            })
        ));
    }
    let mut m = demo();
    m.hint(json!({"version":3,"size":1}));
    assert!(matches!(
        inspect(&mut m, &Default::default()),
        Err(DeltaError::CheckpointRequired {
            selected: 3,
            missing: 1
        })
    ));
    let x = inspect_at_version(&mut m, &Default::default(), 0).unwrap();
    assert_eq!(x.version, 0);
    assert_eq!(x.latest_observed_version, 3);
    assert!(matches!(
        inspect_at_version(&mut m, &Default::default(), 4),
        Err(DeltaError::VersionNotFound { version: 4 })
    ));
}
#[test]
fn complete_json_can_explicitly_ignore_checkpoint_payloads() {
    let mut m = demo();
    m.commit(1, &[add("second.parquet")]);
    m.hint(json!({"version":1,"size":2}));
    m.extra.push(DeltaLogEntry {
        name: "00000000000000000001.checkpoint.parquet".into(),
        kind: DeltaLogEntryKind::File,
        bytes: u64::MAX,
    });
    let x = read(&mut m);
    assert_eq!(x.version, 1);
    assert_eq!(x.active_files.len(), 2);
    assert!(
        m.reads
            .iter()
            .all(|p| p.ends_with(".json") || p.ends_with("_last_checkpoint"))
    );
}
#[test]
fn unknown_actions_fail_instead_of_publishing_partial_active_state() {
    let mut m = demo();
    m.commit(1, &[json!({"futureAction":{"path":"hidden.parquet"}})]);
    assert!(
        matches!(inspect(&mut m,&Default::default()),Err(DeltaError::UnsupportedAction{name}) if name=="futureAction")
    );
    let x = inspect_at_version(&mut m, &Default::default(), 0).unwrap();
    assert_eq!(x.active_files.len(), 1);
}
#[test]
fn unknown_reader_features_remain_inspectable_and_explicitly_unadmitted() {
    let mut m = Memory::default();
    m.commit(0,&[json!({"protocol":{"minReaderVersion":99,"minWriterVersion":99,"readerFeatures":["catalogManaged","futureFeature"],"writerFeatures":[]}}),metadata(id_fields())]);
    let x = read(&mut m);
    assert!(
        x.rows_unadmitted
            .contains(&DeltaRowUnadmitted::ReaderVersion(99))
    );
    assert!(
        x.rows_unadmitted
            .contains(&DeltaRowUnadmitted::ReaderFeature("catalogManaged".into()))
    );
    assert!(x.active_files.is_empty());
}
#[test]
fn external_escape_and_ambiguous_percent_references_are_refused() {
    for path in [
        "/outside.parquet",
        "../outside",
        "a/../b",
        "a//b",
        "a/./b",
        "file:///tmp/a",
        "https://x/a",
        "a\\b",
        "%2e%2e/a",
        "%252e%252e/a",
        "%2foutside",
        "%ff",
    ] {
        let mut m = Memory::default();
        m.commit(0, &[protocol(), metadata(id_fields()), add(path)]);
        assert!(inspect(&mut m, &Default::default()).is_err(), "{path}");
        assert!(m.reads.iter().all(|p| p.starts_with("_delta_log/")));
    }
    let mut m = Memory::default();
    m.commit(
        0,
        &[protocol(), metadata(id_fields()), add("data/a%20b.parquet")],
    );
    assert_eq!(
        read(&mut m).active_files[0].relative_path,
        "data/a b.parquet"
    );
    m.commit(1, &[add("data/a b.parquet")]);
    assert!(matches!(
        inspect(&mut m, &Default::default()),
        Err(DeltaError::AmbiguousPath)
    ));
}
#[test]
fn absolute_dv_and_checkpoint_side_links_are_refused_without_reading_them() {
    let mut m = demo();
    let mut a = add("part.parquet");
    let mut d = dv(1);
    d["storageType"] = json!("p");
    d["pathOrInlineDv"] = json!("https://outside.invalid/dv");
    a["add"]["deletionVector"] = d;
    m.commit(1, &[a]);
    assert!(matches!(
        inspect(&mut m, &Default::default()),
        Err(DeltaError::OutsideScope { .. })
    ));
    let mut m = demo();
    m.hint(json!({"version":0,"v2Checkpoint":{"path":"https://outside.invalid/checkpoint"}}));
    assert!(matches!(
        inspect(&mut m, &Default::default()),
        Err(DeltaError::OutsideScope { .. })
    ));
    assert!(m.reads.iter().all(|p| p.starts_with("_delta_log/")));
}
#[test]
fn actions_schema_and_stats_preflight_decoded_duplicate_keys() {
    let mut m = demo();
    m.files.insert("00000000000000000000.json".into(),Arc::from(br#"{"protocol":{"minReaderVersion":1,"\u006dinReaderVersion":2,"minWriterVersion":2}}"#.as_slice()));
    assert!(matches!(
        inspect(&mut m, &Default::default()),
        Err(DeltaError::Json { .. })
    ));
    let mut m = Memory::default();
    let mut meta = metadata(id_fields());
    meta["metaData"]["schemaString"] =
        json!(r#"{"type":"struct","\u0074ype":"struct","fields":[]}"#);
    m.commit(0, &[protocol(), meta]);
    assert!(matches!(
        inspect(&mut m, &Default::default()),
        Err(DeltaError::Json {
            scope: "schema JSON",
            ..
        })
    ));
    let mut m = Memory::default();
    let mut a = add("part.parquet");
    a["add"]["stats"] = json!(r#"{"numRecords":3,"\u006eumRecords":4}"#);
    m.commit(0, &[protocol(), metadata(id_fields()), a]);
    assert!(matches!(
        inspect(&mut m, &Default::default()),
        Err(DeltaError::Json {
            scope: "statistics JSON",
            ..
        })
    ));
}
#[test]
fn numeric_and_shape_failures_are_contextual_errors() {
    for malformed in [
        json!({"add":{"path":"x","size":-1,"dataChange":true}}),
        json!({"protocol":{"minReaderVersion":0,"minWriterVersion":2}}),
        json!({"add":{"path":"x","size":1,"dataChange":true,"stats":"{\"numRecords\":1e9999}"}}),
    ] {
        let mut m = demo();
        m.commit(1, &[malformed]);
        assert!(inspect(&mut m, &Default::default()).is_err());
    }
}
#[test]
fn input_cancellation_marker_is_not_replaced_by_parser_or_source_error() {
    let mut m = demo();
    m.stop_at = Some(20);
    assert!(matches!(
        inspect(&mut m, &Default::default()),
        Err(DeltaError::Input("exact cancellation marker"))
    ));
}
#[test]
fn source_action_commit_and_reference_limits_have_exact_boundaries() {
    let m = demo();
    let length = m.files.values().map(|b| b.len()).sum::<usize>();
    let max_line = m
        .files
        .values()
        .flat_map(|b| b.split(|v| *v == b'\n'))
        .map(<[u8]>::len)
        .max()
        .unwrap();
    let mut b = DeltaOpenBudget {
        max_source_bytes: length as u64,
        max_commit_bytes: length,
        max_action_bytes: max_line,
        max_actions: 3,
        max_commits: 1,
        max_references: 1,
        ..Default::default()
    };
    inspect(&mut demo(), &b).unwrap();
    b.max_source_bytes -= 1;
    assert!(matches!(
        inspect(&mut demo(), &b),
        Err(DeltaError::Limit {
            axis: DeltaLimit::SourceBytes,
            ..
        })
    ));
    b.max_source_bytes += 1;
    b.max_commit_bytes -= 1;
    assert!(matches!(
        inspect(&mut demo(), &b),
        Err(DeltaError::Limit {
            axis: DeltaLimit::CommitBytes,
            ..
        })
    ));
    b.max_commit_bytes += 1;
    b.max_action_bytes -= 1;
    assert!(matches!(
        inspect(&mut demo(), &b),
        Err(DeltaError::Limit {
            axis: DeltaLimit::ActionBytes,
            ..
        })
    ));
    b.max_action_bytes += 1;
    b.max_actions -= 1;
    assert!(matches!(
        inspect(&mut demo(), &b),
        Err(DeltaError::Limit {
            axis: DeltaLimit::Actions,
            ..
        })
    ));
    b.max_actions += 1;
    b.max_references = 0;
    assert!(matches!(
        inspect(&mut demo(), &b),
        Err(DeltaError::Limit {
            axis: DeltaLimit::References,
            ..
        })
    ));
}
#[test]
fn schema_name_depth_and_retention_limits_precede_deeper_work() {
    let m = metadata(id_fields());
    let schema_len = m["metaData"]["schemaString"].as_str().unwrap().len();
    let mut b = DeltaOpenBudget {
        max_schema_bytes: schema_len,
        max_schema_nodes: 2,
        max_schema_depth: 1,
        max_name_bytes: 25,
        ..Default::default()
    };
    inspect(&mut demo(), &b).unwrap();
    b.max_schema_bytes -= 1;
    assert!(matches!(
        inspect(&mut demo(), &b),
        Err(DeltaError::Limit {
            axis: DeltaLimit::SchemaBytes,
            ..
        })
    ));
    b.max_schema_bytes += 1;
    b.max_schema_nodes = 1;
    assert!(matches!(
        inspect(&mut demo(), &b),
        Err(DeltaError::Limit {
            axis: DeltaLimit::SchemaNodes,
            ..
        })
    ));
    b.max_schema_nodes = 2;
    b.max_schema_depth = 0;
    assert!(matches!(
        inspect(&mut demo(), &b),
        Err(DeltaError::Limit {
            axis: DeltaLimit::SchemaDepth,
            ..
        })
    ));
    b.max_schema_depth = 1;
    b.max_name_bytes = 24;
    assert!(matches!(
        inspect(&mut demo(), &b),
        Err(DeltaError::Limit {
            axis: DeltaLimit::NameBytes,
            ..
        })
    ));
    b.max_name_bytes = 25;
    b.max_retained_bytes = 0;
    let mut m = demo();
    assert!(inspect(&mut m, &b).is_err());
    assert!(m.reads.is_empty());
}
#[test]
fn duplicate_member_names_and_conflicting_file_actions_are_refused() {
    let mut m = demo();
    m.extra.push(DeltaLogEntry {
        name: "00000000000000000000.json".into(),
        kind: DeltaLogEntryKind::File,
        bytes: 1,
    });
    assert!(inspect(&mut m, &Default::default()).is_err());
    let mut m = Memory::default();
    m.commit(
        0,
        &[
            protocol(),
            metadata(id_fields()),
            add("part.parquet"),
            remove("part.parquet"),
        ],
    );
    assert!(inspect(&mut m, &Default::default()).is_err());
}
#[test]
fn nested_mapping_ids_and_partition_names_are_checked() {
    let fields = json!([{"name":"logical","nullable":true,"metadata":{"delta.columnMapping.id":1,"delta.columnMapping.physicalName":"physical"},"type":{"type":"array","containsNull":true,"elementType":{"type":"struct","fields":[{"name":"inner","nullable":true,"metadata":{"delta.columnMapping.id":2,"delta.columnMapping.physicalName":"inner-physical"},"type":"long"}]}}}]);
    let mut m = Memory::default();
    m.commit(0, &[protocol(), metadata(fields.clone())]);
    let x = read(&mut m);
    assert_eq!(x.metadata.schema.nodes.len(), 4);
    assert_eq!(x.metadata.schema.nodes[3].mapping_id, Some(2));
    let mut bad = fields;
    bad[0]["type"]["elementType"]["fields"][0]["metadata"]["delta.columnMapping.id"] = json!(1);
    m.commit(0, &[protocol(), metadata(bad)]);
    assert!(inspect(&mut m, &Default::default()).is_err());
}
#[test]
fn immutable_official_dv_and_name_mapping_logs_keep_semantic_metadata() {
    let mut m = Memory::default();
    m.files.insert("00000000000000000000.json".into(),Arc::from(include_bytes!("../../../spikes/delta-plugin-reintroduction/fixtures/table-with-dv-small/_delta_log/00000000000000000000.json").as_slice()));
    m.files.insert("00000000000000000001.json".into(),Arc::from(include_bytes!("../../../spikes/delta-plugin-reintroduction/fixtures/table-with-dv-small/_delta_log/00000000000000000001.json").as_slice()));
    let x = read(&mut m);
    assert_eq!(x.version, 1);
    assert_eq!(x.active_files.len(), 1);
    assert_eq!(x.active_files[0].declared_records, Some(10));
    assert_eq!(
        x.active_files[0]
            .deletion_vector
            .as_ref()
            .unwrap()
            .cardinality,
        2
    );
    let mut m = Memory::default();
    m.files.insert("00000000000000000000.json".into(),Arc::from(include_bytes!("../../../spikes/delta-plugin-reintroduction/fixtures/table_with_column_mapping/_delta_log/00000000000000000000.json").as_slice()));
    let x = read(&mut m);
    assert_eq!(x.active_files.len(), 2);
    assert_eq!(x.metadata.partition_columns, ["Company Very Short"]);
    assert_eq!(
        x.metadata.schema.nodes[1].physical_name.as_deref(),
        Some("col-173b4db9-b5ad-427f-9e75-516aae37fbbb")
    );
}

#[test]
fn metadata_table_identity_cannot_change_and_nullable_checkpoint_hints_are_optional() {
    let mut m = demo();
    let mut meta = metadata(id_fields());
    meta["metaData"]["id"] = json!("another-table");
    m.commit(1, &[meta]);
    assert!(matches!(
        inspect(&mut m, &Default::default()),
        Err(DeltaError::Invalid {
            subject: "metadata",
            ..
        })
    ));
    let mut m = demo();
    m.hint(json!({"version":0,"parts":null,"v2Checkpoint":null}));
    assert_eq!(read(&mut m).version, 0);
}
#[test]
fn same_file_can_be_a_data_and_change_reference_without_aliasing_or_path_copies_for_lookup() {
    let mut m = demo();
    m.commit(1,&[json!({"cdc":{"path":"part.parquet","size":123,"partitionValues":{},"dataChange":false}})]);
    let x = read(&mut m);
    assert_eq!(x.referenced_files.len(), 2);
    assert_eq!(x.active_files.len(), 1);
    assert!(x.rows_unadmitted.contains(&DeltaRowUnadmitted::ChangeData));
}

#[test]
fn final_semantic_allowance_excludes_shared_raw_bodies_and_tracks_owned_capacity() {
    let mut m = demo();
    m.hint(json!({"version":0,"size":1}));
    let mut x = read(&mut m);
    let original = x.semantic_retained_allowance().unwrap();
    assert!(
        original < x.retained_bytes_upper_bound,
        "final arena must not inherit cumulative parsing allowances"
    );
    x.captured_logs[0].bytes = Arc::from(vec![b' '; 1024 * 1024]);
    x.last_checkpoint.as_mut().unwrap().bytes = Arc::from(vec![b' '; 1024 * 1024]);
    assert_eq!(
        x.semantic_retained_allowance().unwrap(),
        original,
        "SDK owns both raw Arc allocations"
    );
    let old_capacity = x.metadata.schema.raw.capacity();
    x.metadata.schema.raw.reserve(4096);
    let growth = x.metadata.schema.raw.capacity() - old_capacity;
    assert_eq!(
        x.semantic_retained_allowance().unwrap(),
        original + growth as u64
    );
    x.metadata.schema.raw.clear();
    assert_eq!(
        x.semantic_retained_allowance().unwrap(),
        original + growth as u64,
        "retained capacity remains after clear"
    );
}

#[test]
fn input_failure_extraction_preserves_original_identity_and_other_typed_errors() {
    struct Original(Box<u8>);
    let original = Original(Box::new(17));
    let pointer = &*original.0 as *const u8;
    let recovered = DeltaError::Input(original).into_input_error().ok().unwrap();
    assert_eq!(&*recovered.0 as *const u8, pointer);
    let original = Original(Box::new(29));
    let pointer = &*original.0 as *const u8;
    let recovered = DeltaError::Json {
        scope: "schema",
        error: prisena_json::JsonError::Interrupted(original),
    }
    .into_input_error()
    .ok()
    .unwrap();
    assert_eq!(&*recovered.0 as *const u8, pointer);
    assert!(matches!(
        DeltaError::<Original>::Limit {
            axis: DeltaLimit::SourceBytes,
            limit: 4,
            attempted: 5,
        }
        .into_input_error(),
        Err(DeltaError::Limit {
            axis: DeltaLimit::SourceBytes,
            limit: 4,
            attempted: 5,
        })
    ));
    assert!(matches!(
        DeltaError::<Original>::Json {
            scope: "action",
            error: prisena_json::JsonError::Syntax {
                kind: prisena_json::JsonSyntax::DuplicateKey,
                offset: 8,
            },
        }
        .into_input_error(),
        Err(DeltaError::Json {
            scope: "action",
            error: prisena_json::JsonError::Syntax {
                kind: prisena_json::JsonSyntax::DuplicateKey,
                offset: 8,
            },
        })
    ));
}

#[test]
fn listing_indexes_are_admitted_before_json_with_exact_and_one_smaller_allowances() {
    let mut m = Memory::default();
    m.extra.push(DeltaLogEntry {
        name: "x".into(),
        kind: DeltaLogEntryKind::File,
        bytes: 0,
    });
    let mut budget = DeltaOpenBudget {
        max_retained_bytes: 2049,
        max_working_bytes: 2049,
        ..Default::default()
    };
    assert!(matches!(
        inspect(&mut m, &budget),
        Err(DeltaError::NoVersion)
    ));
    assert!(m.reads.is_empty());
    budget.max_retained_bytes -= 1;
    assert!(matches!(
        inspect(&mut m, &budget),
        Err(DeltaError::Limit {
            axis: DeltaLimit::RetainedBytes,
            limit: 2048,
            attempted: 2049,
        })
    ));
    assert!(m.reads.is_empty());
}

fn source_candidate(inspection: &DeltaInspection) -> DeltaSourceCandidate {
    classify_no_dv_source_candidate(inspection, || Ok::<_, &'static str>(())).unwrap()
}
fn partitioned_source_candidate() -> DeltaInspection {
    let mut m = Memory::default();
    let mut meta = metadata(json!([
        {"name":"id","type":"long","nullable":false,"metadata":{}},
        {"name":"label","type":"string","nullable":true,"metadata":{}},
        {"name":"region","type":"string","nullable":true,"metadata":{}},
        {"name":"score","type":"long","nullable":true,"metadata":{}}
    ]));
    meta["metaData"]["partitionColumns"] = json!(["region"]);
    meta["metaData"]["configuration"] =
        json!({"delta.appendOnly":"false","fixture.longValue":"opaque"});
    let mut file = add("region=east/part.parquet");
    file["add"]["partitionValues"] = json!({"region":"east"});
    m.commit(0, &[
        json!({"protocol":{"minReaderVersion":3,"minWriterVersion":7,"readerFeatures":["v2Checkpoint"],"writerFeatures":["v2Checkpoint","domainMetadata"]}}),
        meta,
        file,
        json!({"domainMetadata":{"domain":"fixture-domain","configuration":"opaque","removed":false}}),
    ]);
    read(&mut m)
}

#[test]
fn source_candidate_accepts_finite_legacy_and_canonical_v2_shape_without_row_authority() {
    for inspection in [read(&mut demo()), partitioned_source_candidate()] {
        assert_eq!(
            source_candidate(&inspection),
            DeltaSourceCandidate::FlatScalarStringPartitionNoDvV1
        );
        assert!(
            inspection
                .rows_unadmitted
                .contains(&DeltaRowUnadmitted::MetadataOnly)
        );
    }
    let mut x = partitioned_source_candidate();
    x.active_files[0]
        .partition_values
        .insert("region".into(), None);
    assert_eq!(
        source_candidate(&x),
        DeltaSourceCandidate::FlatScalarStringPartitionNoDvV1
    );
    x.active_files.clear();
    assert_eq!(
        source_candidate(&x),
        DeltaSourceCandidate::FlatScalarStringPartitionNoDvV1
    );
}

#[test]
fn source_candidate_declines_each_metadata_known_semantic_before_source_binding() {
    use DeltaSourceCandidateRefusal as R;
    type Mutation = fn(&mut DeltaInspection);
    let cases: &[(Mutation, R)] = &[
        (|x| x.protocol.min_reader_version = 2, R::Protocol),
        (
            |x| x.protocol.reader_features.push("deletionVectors".into()),
            R::Protocol,
        ),
        (
            |x| x.protocol.writer_features.push("rowTracking".into()),
            R::Protocol,
        ),
        (|x| x.metadata.format_provider = "orc".into(), R::Format),
        (
            |x| x.metadata.schema.nodes[1].data_type = "double".into(),
            R::Schema,
        ),
        (|x| x.metadata.schema.nodes[1].parent = Some(1), R::Schema),
        (
            |x| x.metadata.schema.nodes[1].mapping_id = Some(1),
            R::ColumnMapping,
        ),
        (
            |x| {
                x.metadata
                    .configuration
                    .insert("delta.unknown".into(), Some("true".into()));
            },
            R::Configuration,
        ),
        (
            |x| {
                x.metadata
                    .configuration
                    .insert("delta.appendOnly".into(), Some("unknown".into()));
            },
            R::Configuration,
        ),
        (
            |x| x.metadata.partition_columns[0] = "id".into(),
            R::Partitions,
        ),
        (
            |x| {
                x.active_files[0].partition_values.remove("region");
            },
            R::Partitions,
        ),
        (
            |x| {
                x.active_files[0]
                    .partition_values
                    .insert("unknown".into(), None);
            },
            R::Partitions,
        ),
        (|x| x.active_files[0].base_row_id = Some(1), R::RowTracking),
        (
            |x| x.active_files[0].default_row_commit_version = Some(1),
            R::RowTracking,
        ),
        (
            |x| x.active_files[0].clustering_provider = Some("liquid".into()),
            R::Clustering,
        ),
        (
            |x| x.rows_unadmitted.push(DeltaRowUnadmitted::ChangeData),
            R::ChangeData,
        ),
        (
            |x| x.domains[0].domain = "delta.rowTracking".into(),
            R::DomainMetadata,
        ),
        (
            |x| {
                x.active_files[0].identity.deletion_vector = Some(DeltaDvIdentity {
                    storage: DeltaDvStorage::Inline,
                    path_or_inline: "00000".into(),
                    offset: None,
                })
            },
            R::DeletionVector,
        ),
    ];
    for (mutation, expected) in cases {
        let mut x = partitioned_source_candidate();
        mutation(&mut x);
        assert_eq!(
            source_candidate(&x),
            DeltaSourceCandidate::Unsupported(*expected)
        );
    }
}

#[test]
fn source_candidate_keeps_the_original_interruption_at_every_bounded_checkpoint() {
    let x = partitioned_source_candidate();
    let mut checks = 0;
    classify_no_dv_source_candidate(&x, || {
        checks += 1;
        Ok::<_, &'static str>(())
    })
    .unwrap();
    assert!(checks > x.active_files.len());
    for stop in 1..=checks {
        let mut at = 0;
        assert_eq!(
            classify_no_dv_source_candidate(&x, || {
                at += 1;
                if at == stop {
                    Err("original source cancellation")
                } else {
                    Ok(())
                }
            }),
            Err("original source cancellation")
        );
    }
}

#[test]
fn serde_private_schema_metadata_refuses_before_schema_value_construction() {
    for key in [
        "$serde_json::private::RawValue",
        r"\u0024serde_json::private::RawValue",
        "$serde_json::private::Number",
    ] {
        let mut memory = Memory::default();
        let schema = format!(
            r#"{{"type":"struct","fields":[{{"name":"id","type":"long","nullable":false,"metadata":{{"{key}":"{{}}"}}}}]}}"#
        );
        let mut action = metadata(id_fields());
        action["metaData"]["schemaString"] = Value::String(schema);
        memory.commit(0, &[protocol(), action]);
        assert!(matches!(
            inspect(&mut memory, &DeltaOpenBudget::default()),
            Err(DeltaError::Json {
                scope: "schema JSON",
                error: prisena_json::JsonError::KeyRejected { .. }
            })
        ));
    }
}

#[test]
fn checkpoint_base_format_and_configuration_are_not_inferred_from_current_metadata() {
    // Classification over retained DTOs only: no checkpoint source/row grant.
    let original = partitioned_source_candidate();
    let mut inspection = original.clone();
    inspection.recipe.base = Some(DeltaCheckpointRecipe {
        version: 8,
        state: DeltaCheckpointState {
            protocol: inspection.protocol.clone(),
            metadata: DeltaMetadataChange {
                id: inspection.metadata.id.clone(),
                schema_string: inspection.metadata.schema.raw.clone(),
                partition_columns: inspection.metadata.partition_columns.clone(),
            },
            format_provider: inspection.metadata.format_provider.clone(),
            format_options: inspection.metadata.format_options.clone(),
            configuration: inspection.metadata.configuration.clone(),
        },
        instance: DeltaCheckpointInstance::Classic,
        format: DeltaCheckpointFormat::V1,
        members: Vec::new(),
        sidecars: Vec::new(),
        checkpoint_metadata: None,
        sidecar_declarations: Vec::new(),
    });
    assert_eq!(
        source_candidate(&inspection),
        DeltaSourceCandidate::FlatScalarStringPartitionNoDvV1
    );
    inspection
        .recipe
        .base
        .as_mut()
        .unwrap()
        .state
        .format_provider = "different".into();
    assert_eq!(
        source_candidate(&inspection),
        DeltaSourceCandidate::Unsupported(DeltaSourceCandidateRefusal::Format)
    );
    inspection
        .recipe
        .base
        .as_mut()
        .unwrap()
        .state
        .format_provider = original.metadata.format_provider;
    for (key, value, reason) in [
        (
            "delta.enableDeletionVectors",
            Some("true"),
            DeltaSourceCandidateRefusal::Configuration,
        ),
        (
            "delta.columnMapping.mode",
            Some("id"),
            DeltaSourceCandidateRefusal::Configuration,
        ),
        (
            "delta.enableChangeDataFeed",
            Some("true"),
            DeltaSourceCandidateRefusal::Configuration,
        ),
        (
            "custom.null",
            None,
            DeltaSourceCandidateRefusal::Configuration,
        ),
        (
            "delta.checkpointInterval",
            Some("9223372036854775808"),
            DeltaSourceCandidateRefusal::Configuration,
        ),
    ] {
        let state = &mut inspection.recipe.base.as_mut().unwrap().state;
        let old = state
            .configuration
            .insert(key.into(), value.map(str::to_owned));
        assert_eq!(
            source_candidate(&inspection),
            DeltaSourceCandidate::Unsupported(reason)
        );
        let state = &mut inspection.recipe.base.as_mut().unwrap().state;
        if let Some(old) = old {
            state.configuration.insert(key.into(), old);
        } else {
            state.configuration.remove(key);
        }
    }
}
