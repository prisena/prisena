use super::*;
use prisena_delta::{
    DeltaActionCounts, DeltaActionOrigin, DeltaCapturedLog, DeltaCommit, DeltaCoverage,
    DeltaDeletionVector, DeltaDvIdentity, DeltaDvStorage, DeltaFileIdentity, DeltaJsonRecipe,
    DeltaJsonValue, DeltaMetadata, DeltaProtocol, DeltaReplayRecipe, DeltaRowUnadmitted,
    DeltaSchema, DeltaSchemaNode,
};
use std::collections::BTreeMap;
use std::sync::Arc;

fn fixture() -> DeltaInspection {
    let schema = json!({"type":"struct","fields":[{"name":"id","type":"long","nullable":true,"metadata":{"delta.columnMapping.id":1,"delta.columnMapping.physicalName":"physical-id"}}]});
    let mut i = DeltaInspection {
        version: 0,
        latest_observed_version: 0,
        requested_version: None,
        recipe: DeltaReplayRecipe {
            base: None,
            tail: Some(DeltaJsonRecipe {
                first_version: 0,
                last_version: 0,
            }),
        },
        protocol: DeltaProtocol {
            min_reader_version: 1,
            min_writer_version: 2,
            reader_features: vec![],
            writer_features: vec![],
        },
        metadata: DeltaMetadata {
            id: "table-test".into(),
            name: None,
            description: None,
            format_provider: "parquet".into(),
            format_options: BTreeMap::new(),
            schema: DeltaSchema {
                raw: schema.to_string(),
                // This projection never reads the parsed JSON tree; its real
                // raw schema text and typed nodes are retained independently.
                json: DeltaJsonValue::null(),
                nodes: vec![
                    DeltaSchemaNode {
                        ordinal: 0,
                        parent: None,
                        name: "root".into(),
                        data_type: "struct".into(),
                        nullable: None,
                        mapping_id: None,
                        physical_name: None,
                    },
                    DeltaSchemaNode {
                        ordinal: 1,
                        parent: Some(0),
                        name: "id".into(),
                        data_type: "long".into(),
                        nullable: Some(true),
                        mapping_id: Some(1),
                        physical_name: Some("physical-id".into()),
                    },
                ],
            },
            partition_columns: vec!["region".into()],
            configuration: BTreeMap::new(),
            created_time: None,
        },
        history: vec![DeltaCommit {
            version: 0,
            counts: DeltaActionCounts {
                add: 1,
                metadata: 1,
                protocol: 1,
                ..Default::default()
            },
            commit_info: None,
            timestamp: None,
            operation: None,
            metadata_change: None,
            protocol_change: None,
        }],
        active_files: vec![DeltaFile {
            identity: DeltaFileIdentity {
                path: "data/part%20zero.parquet".into(),
                deletion_vector: Some(DeltaDvIdentity {
                    storage: DeltaDvStorage::Inline,
                    path_or_inline: "opaque-declared-DV".into(),
                    offset: None,
                }),
            },
            relative_path: "data/part zero.parquet".into(),
            added_version: Some(0),
            origin: DeltaActionOrigin::Json {
                version: 0,
                line: 3,
            },
            size: 128,
            modification_time: None,
            data_change: true,
            partition_values: BTreeMap::from([("region".into(), None)]),
            deletion_vector: Some(DeltaDeletionVector {
                identity: DeltaDvIdentity {
                    storage: DeltaDvStorage::Inline,
                    path_or_inline: "opaque-declared-DV".into(),
                    offset: None,
                },
                size_in_bytes: 10,
                cardinality: 8,
                max_row_index: None,
            }),
            stats_raw: Some(r#"{"numRecords":1000}"#.into()),
            // Projection uses stats_raw and declared_records, not this tree.
            stats: Some(DeltaJsonValue::null()),
            declared_records: Some(1000),
            tags: BTreeMap::new(),
            base_row_id: None,
            default_row_commit_version: None,
            clustering_provider: None,
        }],
        tombstones: vec![],
        transactions: vec![],
        domains: vec![],
        referenced_files: vec![],
        captured_logs: vec![],
        last_checkpoint: None,
        checkpoint_versions: vec![],
        coverage: DeltaCoverage::CompleteJsonActionReplay,
        rows_unadmitted: vec![
            DeltaRowUnadmitted::MetadataOnly,
            DeltaRowUnadmitted::DeletionVectors,
        ],
        retained_bytes_upper_bound: 4096,
        peak_working_bytes_upper_bound: 8192,
        metadata_source_bytes: 0,
        action_count: 3,
    };
    refresh_log(&mut i);
    i
}
fn refresh_log(i: &mut DeltaInspection) {
    let mut actions = vec![
        json!({"protocol":{"minReaderVersion":i.protocol.min_reader_version,"minWriterVersion":i.protocol.min_writer_version}}),
        json!({"metaData":{"id":i.metadata.id,"name":i.metadata.name,"description":i.metadata.description,"schemaString":i.metadata.schema.raw,"configuration":i.metadata.configuration,"partitionColumns":i.metadata.partition_columns,"format":{"provider":i.metadata.format_provider,"options":i.metadata.format_options}}}),
    ];
    for f in &i.active_files {
        actions.push(json!({"add":{"path":f.identity.path,"size":f.size,"partitionValues":f.partition_values,"dataChange":f.data_change,"stats":f.stats_raw}}));
    }
    let mut text = String::new();
    for action in &actions {
        text.push_str(&action.to_string());
        text.push('\n');
    }
    i.action_count = actions.len();
    i.history[0].counts.add = i.active_files.len() as u64;
    i.metadata_source_bytes = text.len() as u64;
    i.captured_logs = vec![DeltaCapturedLog {
        version: 0,
        relative_path: "_delta_log/00000000000000000000.json".into(),
        bytes: Arc::from(text.as_bytes()),
        action_count: actions.len(),
    }];
}

fn overview() -> DocumentOverviewV1 {
    DocumentOverviewV1 {
        session_id: "session-1".into(),
        source_name: "table".into(),
        source_path: "/selected/table".into(),
        source_revision: "revision-1".into(),
        file_size: None,
        modified_at: None,
        warnings: vec![],
        query_columns: vec![],
        query_tables: vec![],
    }
}
fn row_value<'a>(p: &'a Page, label: &str) -> &'a Value {
    p.blocks
        .iter()
        .filter_map(|b| match b {
            Block::KeyValues { rows, .. } => Some(rows),
            _ => None,
        })
        .flatten()
        .find(|r| r.label == label)
        .map(|r| &r.value)
        .unwrap()
}

#[test]
fn overview_is_truthful_json_metadata_and_has_no_row_capability_or_folder_facts() {
    let i = fixture();
    let o = overview();
    let d = open(&i, &o);
    d.validate().unwrap();
    o.validate().unwrap();
    assert_eq!(
        d.pages.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
        ["overview", "schema", "history", "files", "metadata"]
    );
    let p = &d.pages[0];
    assert_eq!(row_value(p, "Selected version"), &Value::count(0));
    assert_eq!(row_value(p, "Active files"), &Value::count(1));
    assert_eq!(row_value(p, "JSON commits"), &Value::count(1));
    assert_eq!(
        row_value(p, "Captured log bytes"),
        &Value::bytes(i.captured_logs[0].bytes.len() as u64)
    );
    let serialized = serde_json::to_string(&d).unwrap();
    assert!(
        serialized
            .contains("Checkpoint, data-file, deletion-vector and CDF payloads were not read")
    );
    assert!(!serialized.contains("delta.preview"));
    assert!(!serialized.contains("delta.query"));
    assert!(!serialized.contains("Folder size"));
}

#[test]
fn every_retained_page_and_file_outline_obeys_the_generic_document_contract() {
    let i = fixture();
    for p in [
        schema(&i, 0).unwrap(),
        history(&i, 0).unwrap(),
        files(&i, 0).unwrap(),
        file(&i, 0).unwrap(),
        metadata(&i, 0).unwrap(),
        raw(&i, "schema", 0, None, None).unwrap(),
        raw(&i, "log", 0, None, Some(0)).unwrap(),
        raw(&i, "stats", 0, Some(0), None).unwrap(),
    ] {
        p.validate().unwrap();
    }
    let (nodes, more) = file_outline(&i, 0).unwrap();
    prisena_model::document::DocumentOutlineResultV1::new(nodes, more)
        .validate()
        .unwrap();
    let detail = file(&i, 0).unwrap();
    assert_eq!(row_value(&detail, "Physical records"), &Value::count(1000));
    assert_eq!(row_value(&detail, "Declared cardinality"), &Value::count(8));
    assert_eq!(row_value(&detail, "Payload"), &Value::absent("not read"));
}

#[test]
fn history_uses_only_declared_commit_info_and_distinguishes_real_epoch_zero() {
    let mut i = fixture();
    let p = history(&i, 0).unwrap();
    let Block::Table { rows, .. } = &p.blocks[0] else {
        panic!()
    };
    assert_eq!(rows[0][2], Value::absent("not declared"));
    assert_eq!(rows[0][3], Value::absent("not declared"));
    i.history[0].timestamp = Some(0);
    i.history[0].operation = Some(String::new());
    let p = history(&i, 0).unwrap();
    let Block::Table { rows, .. } = &p.blocks[0] else {
        panic!()
    };
    assert_eq!(rows[0][2], Value::timestamp("1970-01-01T00:00:00.000Z"));
    assert_eq!(rows[0][3], Value::text(""));
}

#[test]
fn schema_paging_keeps_parent_context_without_dropping_late_nodes() {
    let mut i = fixture();
    for n in 2..301 {
        i.metadata.schema.nodes.push(DeltaSchemaNode {
            ordinal: n,
            parent: Some(0),
            name: format!("field-{n}"),
            data_type: "long".into(),
            nullable: Some(true),
            mapping_id: None,
            physical_name: None,
        });
    }
    let p = schema(&i, 100).unwrap();
    p.validate().unwrap();
    let Block::TreeTable {
        rows, total, more, ..
    } = &p.blocks[0]
    else {
        panic!()
    };
    assert_eq!(*total, Some(301));
    assert_eq!(rows.len(), 101);
    assert_eq!(rows[0].id, "field-0");
    assert_eq!(rows[1].id, "field-100");
    assert_eq!(rows.last().unwrap().id, "field-199");
    assert!(more.is_some());
    assert!(schema(&i, 301).is_err());
    i.metadata.schema.nodes[100].parent = Some(100);
    assert!(schema(&i, 100).is_err());
}

#[test]
fn long_and_null_metadata_remain_distinct_and_source_text_is_available() {
    let mut i = fixture();
    let long = "测".repeat(2000);
    i.metadata
        .configuration
        .insert("long".into(), Some(long.clone()));
    i.metadata.configuration.insert("null".into(), None);
    refresh_log(&mut i);
    let p = metadata(&i, 0).unwrap();
    p.validate().unwrap();
    let Block::Table { rows, .. } = &p.blocks[2] else {
        panic!()
    };
    assert!(
        rows.iter()
            .any(|r| r[1] == Value::text("long") && matches!(r[3], Value::Absent { .. }))
    );
    assert!(rows.iter().any(|r| r[1] == Value::text("null")
        && r[2] == Value::text("null")
        && r[3] == Value::text("null")));
    let source = raw(&i, "log", 0, None, Some(0)).unwrap();
    let Block::Code { text, .. } = &source.blocks[1] else {
        panic!()
    };
    assert!(text.contains(&long));
}

#[test]
fn raw_windows_are_canonical_utf8_and_preserve_the_exact_retained_text() {
    let mut i = fixture();
    i.metadata.schema.raw = serde_json::to_string(&"é".repeat(MAX_CODE_BYTES)).unwrap();
    let text = &i.metadata.schema.raw;
    let (start, end, previous) = json_window(text, 0).unwrap();
    assert_eq!(start, 0);
    assert!(end <= MAX_CODE_BYTES);
    assert!(text.is_char_boundary(end));
    assert_eq!(previous, None);
    let (_, last, previous) = json_window(text, end as u32).unwrap();
    assert_eq!(previous, Some(0));
    assert!(last > end);
    assert!(raw(&i, "schema", 1, None, None).is_err());
    assert!(raw(&i, "schema", u32::MAX, None, None).is_err());
    assert!(raw(&i, "schema", text.len() as u32, None, None).is_err());
    assert!(raw(&i, "schema", 0, Some(0), None).is_err());
    assert!(raw(&i, "schema", 0, None, Some(0)).is_err());
    assert!(raw(&i, "other", 0, None, None).is_err());
    assert!(raw(&i, "log", 0, None, Some(999)).is_err());
    assert!(raw(&i, "stats", 0, Some(999), None).is_err());
    assert!(file(&i, 999).is_err());
    assert!(files(&i, 999).is_err());
    assert!(file_outline(&i, 999).is_err());
    let first = raw(&i, "schema", 0, None, None).unwrap();
    let Block::Code { text: actual, .. } = &first.blocks[1] else {
        panic!()
    };
    assert_eq!(actual, &text[..end]);
}

#[test]
fn file_and_metadata_windows_keep_exact_totals_and_lazy_outline_limits() {
    let mut i = fixture();
    let original = i.active_files[0].clone();
    i.active_files = (0..101)
        .map(|n| {
            let mut f = original.clone();
            f.identity.path = format!("data/file-{n}.parquet");
            f.relative_path = f.identity.path.clone();
            f
        })
        .collect();
    i.metadata.configuration = (0..151)
        .map(|n| (format!("property-{n:03}"), Some(n.to_string())))
        .collect();
    refresh_log(&mut i);
    let first = files(&i, 0).unwrap();
    let last = files(&i, 100).unwrap();
    for p in [&first, &last] {
        p.validate().unwrap();
    }
    let Block::Table {
        rows, total, more, ..
    } = &first.blocks[0]
    else {
        panic!()
    };
    assert_eq!(rows.len(), 100);
    assert_eq!(*total, Some(101));
    assert!(more.is_some());
    let Block::Table {
        rows,
        more,
        previous,
        ..
    } = &last.blocks[0]
    else {
        panic!()
    };
    assert_eq!(rows.len(), 1);
    assert!(more.is_none());
    assert!(previous.is_some());
    let (nodes, more) = file_outline(&i, 0).unwrap();
    assert_eq!(nodes.len(), 100);
    assert!(more.is_some());
    prisena_model::document::DocumentOutlineResultV1::new(nodes, more)
        .validate()
        .unwrap();
    let meta = metadata(&i, 100).unwrap();
    meta.validate().unwrap();
    let Block::Table {
        rows,
        total,
        previous,
        ..
    } = &meta.blocks[2]
    else {
        panic!()
    };
    assert_eq!(rows.len(), 52);
    assert_eq!(*total, Some(152));
    assert!(previous.is_some());
    assert!(history(&i, 1).is_err());
    assert!(metadata(&i, 153).is_err());
}
