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
            actions: Vec::new(),
            change_data: Vec::new(),
            cdf_configuration_change: None,
            cdf_enabled: prisena_delta::DeltaCdfEnablement::Unknown,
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
            tags: None,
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
        query_catalog: None,
    }
}
/// A linked figure's reading: the words its way in draws.
fn figure(p: &Page, label: &str) -> String {
    match row_value(p, label) {
        Value::Link { label, .. } => label.clone(),
        other => panic!("{label} is a linked figure, not {other:?}"),
    }
}
/// A page's one picture: its layout and bars (ADR-0177).
fn picture_of(p: &Page) -> Option<(KeyValuesLayout, &[KeyValueRow])> {
    let mut pictures = p.blocks.iter().filter_map(|b| match b {
        Block::KeyValues {
            layout: Some(layout),
            rows,
            ..
        } if layout.draws_bars() => Some((*layout, rows.as_slice())),
        _ => None,
    });
    let picture = pictures.next();
    assert!(pictures.next().is_none(), "{} draws one picture", p.id);
    picture
}
/// A page's first listing.
fn first_table(p: &Page) -> &Vec<Vec<Value>> {
    p.blocks
        .iter()
        .find_map(|b| match b {
            Block::Table { rows, .. } => Some(rows),
            _ => None,
        })
        .unwrap()
}
/// A page's first block of a kind, wherever the page's figures put it.
fn block_of(p: &Page, kind: fn(&Block) -> bool) -> &Block {
    p.blocks
        .iter()
        .find(|b| kind(b))
        .expect("a block of that kind")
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
        [
            "overview",
            "schema",
            "history",
            "files",
            "metadata",
            "tombstones",
            "transactions",
            "domains"
        ]
    );
    let p = &d.pages[0];
    assert_eq!(p.kind.as_deref(), Some("Delta Lake table"));
    assert_eq!(figure(p, "Version"), "0");
    assert_eq!(figure(p, "Data files"), "1");
    assert_eq!(
        row_value(p, "Declared data bytes"),
        &Value::bytes(i.active_files.iter().map(|f| f.size).sum())
    );
    assert_eq!(row_value(p, "JSON commits"), &Value::count(1));
    assert_eq!(
        row_value(p, "Captured log bytes"),
        &Value::bytes(i.captured_logs[0].bytes.len() as u64)
    );
    // The landing page states readings, not scope paragraphs (plan D3).
    assert!(!p.blocks.iter().any(|b| matches!(b, Block::Warnings { .. })));
    let serialized = serde_json::to_string(&d).unwrap();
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
        files(&i, 0, &|_| None).unwrap(),
        file(&i, 0, &|_| None).unwrap(),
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
    let detail = file(&i, 0, &|_| None).unwrap();
    // The file's records are one of its figures (D26).
    assert_eq!(
        row_value(&detail, "Declared physical records"),
        &Value::count(1000)
    );
    assert_eq!(row_value(&detail, "Declared cardinality"), &Value::count(8));
    assert_eq!(row_value(&detail, "Payload"), &Value::absent("not read"));
}

#[test]
fn a_held_files_footer_opens_from_its_listing_and_its_own_page() {
    // A held file's footer link, the first way on from its own page, and a
    // Footer cell on its listing row; a file the Open does not hold says so.
    let i = fixture();
    let footer = Value::link("Parquet footer", LinkTarget::page("footer-0"));
    let held = |n: usize| (n == 0).then(|| footer.clone());
    let listing = files(&i, 0, &held).unwrap();
    listing.validate().unwrap();
    let Block::Table { columns, rows, .. } =
        block_of(&listing, |b| matches!(b, Block::Table { .. }))
    else {
        panic!("the Files listing")
    };
    assert_eq!(columns.last().map(|c| c.label.as_str()), Some("Footer"));
    assert_eq!(rows[0].last(), Some(&footer));
    let unheld = files(&i, 0, &|_| None).unwrap();
    let Block::Table { rows, .. } = block_of(&unheld, |b| matches!(b, Block::Table { .. })) else {
        panic!("the Files listing")
    };
    assert_eq!(
        rows[0].last(),
        Some(&Value::absent("Not held by this Open"))
    );
    let page = file(&i, 0, &held).unwrap();
    page.validate().unwrap();
    assert_eq!(page.actions.first(), Some(&footer));
    let other = file(&i, 0, &|_| None).unwrap();
    assert!(!other.actions.contains(&footer));
    // The declared statistics as captured open from their own row, not the
    // bar, which holds at most four ways on.
    assert!(matches!(
        row_value(&page, "Stats string"),
        Value::Link {
            target: LinkTarget::DeferredPage { .. },
            ..
        }
    ));
}

#[test]
fn history_uses_only_declared_commit_info_and_distinguishes_real_epoch_zero() {
    let mut i = fixture();
    let p = history(&i, 0).unwrap();
    let rows = first_table(&p);
    assert_eq!(rows[0][2], Value::absent("not declared"));
    assert_eq!(rows[0][3], Value::absent("not declared"));
    i.history[0].timestamp = Some(0);
    i.history[0].operation = Some(String::new());
    let p = history(&i, 0).unwrap();
    let rows = first_table(&p);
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
    // A field the window lists keeps its struct as context, even when the
    // struct is outside the window.
    i.metadata.schema.nodes[50].data_type = "struct".into();
    i.metadata.schema.nodes[150].parent = Some(50);
    let p = schema(&i, 100).unwrap();
    p.validate().unwrap();
    let Block::TreeTable {
        rows, total, more, ..
    } = block_of(&p, |b| matches!(b, Block::TreeTable { .. }))
    else {
        panic!()
    };
    // The leaf's synthetic root is neither listed nor counted (D27): the
    // window holds declared nodes 101–200 and the struct they need.
    assert_eq!(*total, Some(300));
    assert_eq!(rows.len(), 101);
    assert_eq!(rows[0].id, "field-50");
    assert_eq!(rows[0].depth, 1);
    assert_eq!(rows[0].parent_id, None);
    assert_eq!(rows[1].id, "field-101");
    assert_eq!(rows.last().unwrap().id, "field-200");
    let nested = rows.iter().find(|row| row.id == "field-150").unwrap();
    assert_eq!(nested.parent_id.as_deref(), Some("field-50"));
    assert_eq!(nested.depth, 2);
    assert!(!rows.iter().any(|row| row.id == "field-0"));
    assert!(more.is_some());
    assert!(schema(&i, 300).is_err());
    i.metadata.schema.nodes[101].parent = Some(101);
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
    i.metadata
        .configuration
        .insert("string-null".into(), Some("null".into()));
    i.metadata
        .configuration
        .insert("empty".into(), Some(String::new()));
    refresh_log(&mut i);
    let p = metadata(&i, 0).unwrap();
    p.validate().unwrap();
    let Block::Table { rows, .. } = block_of(&p, |b| matches!(b, Block::Table { .. })) else {
        panic!()
    };
    assert!(
        rows.iter()
            .any(|r| r[2] == Value::text("long") && matches!(r[4], Value::Absent { .. }))
    );
    assert!(rows.iter().any(|r| r[2] == Value::text("null")
        && r[3] == Value::text("null")
        && r[4] == Value::text("null")));
    assert!(rows.iter().any(|r| r[2] == Value::text("string-null")
        && r[3] == Value::text("string")
        && r[4] == Value::text("null")));
    assert!(rows.iter().any(|r| r[2] == Value::text("empty")
        && r[3] == Value::text("string")
        && r[4] == Value::text("")));
    assert!(!rows.iter().any(|r| r[2] == Value::text("missing")));
    let long_row = rows.iter().find(|r| r[2] == Value::text("long")).unwrap();
    let Value::Link {
        target: LinkTarget::DeferredPage { page },
        ..
    } = &long_row[0]
    else {
        panic!()
    };
    assert_eq!(page.load.function_id, "delta.value");
    let complete = value(&i, own(page.load.request.clone())).unwrap();
    complete.validate().unwrap();
    let Block::Code { text, .. } = block_of(&complete, |b| matches!(b, Block::Code { .. })) else {
        panic!()
    };
    assert_eq!(text, &long);
    assert!(
        value(
            &i,
            own(json!({"subject":"metadata","entry":super::value::metadata_total(&i)}))
        )
        .is_err()
    );
    let source = raw(&i, "log", 0, None, Some(0)).unwrap();
    let Block::Code { text, .. } = block_of(&source, |b| matches!(b, Block::Code { .. })) else {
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
    assert!(file(&i, 999, &|_| None).is_err());
    assert!(files(&i, 999, &|_| None).is_err());
    assert!(file_outline(&i, 999).is_err());
    let first = raw(&i, "schema", 0, None, None).unwrap();
    let Block::Code { text: actual, .. } = block_of(&first, |b| matches!(b, Block::Code { .. }))
    else {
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
    let first = files(&i, 0, &|_| None).unwrap();
    let last = files(&i, 100, &|_| None).unwrap();
    for p in [&first, &last] {
        p.validate().unwrap();
    }
    let Block::Table {
        rows, total, more, ..
    } = block_of(&first, |b| matches!(b, Block::Table { .. }))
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
    } = block_of(&last, |b| matches!(b, Block::Table { .. }))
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
    } = block_of(&meta, |b| matches!(b, Block::Table { .. }))
    else {
        panic!()
    };
    assert_eq!(rows.len(), 52);
    assert_eq!(*total, Some(152));
    assert!(previous.is_some());
    assert!(history(&i, 1).is_err());
    assert!(metadata(&i, 153).is_err());
}

#[test]
fn landing_and_history_each_draw_one_bounded_picture_of_every_part() {
    // A few active files are bars on the landing page, each opening its file.
    let mut i = fixture();
    let d = open(&i, &overview());
    d.validate().unwrap();
    let landing = &d.pages[0];
    let (layout, rows) = picture_of(landing).expect("the landing page draws its picture");
    assert_eq!(layout, KeyValuesLayout::Bars);
    assert_eq!(rows.len(), i.active_files.len());
    assert_eq!(rows[0].label, "File #0");
    assert_eq!(rows[0].value, Value::bytes(i.active_files[0].size));
    assert!(matches!(
        &rows[0].link,
        Some(LinkTarget::DeferredPage { page }) if page.id == "file-0"
    ));
    // Figures, then the picture, then the details (ADR-0177).
    let at = |metrics: bool| {
        landing
            .blocks
            .iter()
            .position(|b| match b {
                Block::KeyValues { layout, .. } => {
                    (*layout == Some(KeyValuesLayout::Metrics)) == metrics
                        && (metrics || layout.is_some_and(KeyValuesLayout::draws_bars))
                }
                _ => false,
            })
            .unwrap()
    };
    assert_eq!((at(true), at(false)), (0, 1));
    // The History page draws each commit's actions, opening its JSON.
    let h = history(&i, 0).unwrap();
    h.validate().unwrap();
    let (layout, rows) = picture_of(&h).expect("History draws its picture");
    assert_eq!(layout, KeyValuesLayout::Series);
    assert_eq!(rows.len(), i.history.len());
    assert_eq!(
        rows[0].value,
        Value::count(i.history[0].actions.len() as u64)
    );
    assert!(rows[0].link.is_some());
    // A long run of files is a series of bounded runs, each its mean.
    let original = i.active_files[0].clone();
    i.active_files = (0..600u64)
        .map(|n| {
            let mut f = original.clone();
            f.size = n;
            f.identity.path = format!("data/file-{n}.parquet");
            f.relative_path = f.identity.path.clone();
            f
        })
        .collect();
    refresh_log(&mut i);
    let d = open(&i, &overview());
    d.validate().unwrap();
    let (layout, rows) = picture_of(&d.pages[0]).unwrap();
    assert_eq!(layout, KeyValuesLayout::Series);
    assert_eq!(rows.len(), 200);
    assert!(rows.len() <= MAX_KEY_VALUE_ROWS);
    assert_eq!(rows[0].label, "Files #0–#2");
    assert_eq!(rows[0].value, Value::bytes(1));
    assert!(rows[0].link.is_none());
    assert_eq!(rows[199].label, "Files #597–#599");
    // With no active file, the landing page states that instead of a picture.
    i.active_files.clear();
    refresh_log(&mut i);
    let d = open(&i, &overview());
    d.validate().unwrap();
    assert!(picture_of(&d.pages[0]).is_none());
    assert!(matches!(
        row_value(&d.pages[0], "Data files"),
        Value::Link { .. }
    ));
}

// Synthetic retained DTOs test presentation only. Real checked checkpoint bytes
// and complete native source closure are independently covered by Host tests.
fn checkpoint_fixture() -> DeltaInspection {
    use prisena_delta::{
        DeltaCheckpointEncoding, DeltaCheckpointFormat, DeltaCheckpointInstance,
        DeltaCheckpointMember, DeltaCheckpointMemberRole, DeltaCheckpointMetadata,
        DeltaCheckpointPhysicalStats, DeltaCheckpointRecipe, DeltaDomainMetadata,
        DeltaSidecarDeclaration, DeltaTombstone, DeltaTransaction,
    };
    let mut i = fixture();
    i.version = 9;
    i.latest_observed_version = 9;
    let root = serde_json::to_vec(&json!({"metaData":{"description":"é".repeat(MAX_CODE_BYTES)}}))
        .unwrap();
    let sidecar: Arc<[u8]> = Arc::from(b"PAR1retained-projection-fixture".as_slice());
    i.recipe=DeltaReplayRecipe {
        base:Some(DeltaCheckpointRecipe {
            version:8,
            state: prisena_delta::DeltaCheckpointState {protocol:i.protocol.clone(),metadata:prisena_delta::DeltaMetadataChange{id:i.metadata.id.clone(),schema_string:i.metadata.schema.raw.clone(),partition_columns:i.metadata.partition_columns.clone()},format_provider:i.metadata.format_provider.clone(),format_options:i.metadata.format_options.clone(),configuration:i.metadata.configuration.clone()},instance:DeltaCheckpointInstance::Uuid{filename:"00000000000000000008.checkpoint.00000000-0000-0000-0000-000000000001.json".into()},
            format:DeltaCheckpointFormat::V2Json,
            members:vec![DeltaCheckpointMember{
                relative_path:"_delta_log/00000000000000000008.checkpoint.00000000-0000-0000-0000-000000000001.json".into(),
                declared_size:root.len() as u64,bytes:Arc::from(root),role:DeltaCheckpointMemberRole::Root,part:None,encoding:DeltaCheckpointEncoding::Json,action_count:6,physical_stats:None,unprojected_fields:vec![],
            }],
            sidecars:vec![DeltaCheckpointMember{
                relative_path:"_delta_log/_sidecars/base.parquet".into(),declared_size:sidecar.len() as u64,bytes:sidecar,role:DeltaCheckpointMemberRole::Sidecar,part:None,encoding:DeltaCheckpointEncoding::Parquet,action_count:2,
                physical_stats:Some(DeltaCheckpointPhysicalStats{rows:2,batches:1,row_groups:1,column_chunks:4,pages:4,physical_values:8,decoded_bytes:128,dictionary_bytes:16,expanded_binary_bytes:32,work_steps:10,peak_working_bytes_upper_bound:2048}),
                unprojected_fields:vec!["add.stats_parsed.createdAt".into()],
            }],
            checkpoint_metadata:Some(DeltaCheckpointMetadata{version:8,tags:BTreeMap::from([("root-tag".into(),Some("root-value".into()))])}),
            sidecar_declarations:vec![DeltaSidecarDeclaration{
                raw_path:"base.parquet".into(),relative_path:"_delta_log/_sidecars/base.parquet".into(),size_in_bytes:b"PAR1retained-projection-fixture".len() as u64,modification_time:Some(0),tags:BTreeMap::from([("sidecar-tag".into(),Some("sidecar-value".into()))]),
            }],
        }),
        tail:Some(DeltaJsonRecipe{first_version:9,last_version:9}),
    };
    let base = DeltaActionOrigin::Checkpoint {
        version: 8,
        member: 1,
        row: 0,
    };
    i.active_files[0].origin = base.clone();
    i.active_files[0].added_version = None;
    i.active_files[0].tags = Some(BTreeMap::from([(
        "long-tag".into(),
        Some("测".repeat(6000)),
    )]));
    let mut tail = i.active_files[0].clone();
    tail.identity.path = "tail.parquet".into();
    tail.relative_path = "tail.parquet".into();
    tail.origin = DeltaActionOrigin::Json {
        version: 9,
        line: 1,
    };
    tail.added_version = Some(9);
    i.active_files.push(tail);
    i.history[0].version = 9;
    i.history[0].counts.metadata = 0;
    i.history[0].counts.protocol = 0;
    i.captured_logs[0].version = 9;
    i.captured_logs[0].relative_path = "_delta_log/00000000000000000009.json".into();
    i.tombstones = vec![DeltaTombstone {
        identity: DeltaFileIdentity {
            path: "retired.parquet".into(),
            deletion_vector: None,
        },
        relative_path: "retired.parquet".into(),
        deletion_vector: None,
        deletion_timestamp: None,
        data_change: Some(false),
        extended_file_metadata: Some(true),
        size: Some(10),
        stats_raw: Some("{}".into()),
        stats: None,
        declared_records: None,
        partition_values: BTreeMap::from([("region".into(), Some("old".into()))]),
        tags: BTreeMap::new(),
        base_row_id: None,
        default_row_commit_version: None,
        origin: DeltaActionOrigin::Checkpoint {
            version: 8,
            member: 1,
            row: 1,
        },
    }];
    i.transactions = vec![DeltaTransaction {
        app_id: "fixture-app".into(),
        version: -2,
        last_updated: None,
        origin: DeltaActionOrigin::Json {
            version: 9,
            line: 2,
        },
    }];
    i.domains = vec![DeltaDomainMetadata {
        domain: "fixture-domain".into(),
        configuration: "配置·".repeat(5000),
        removed: true,
        origin: DeltaActionOrigin::Json {
            version: 9,
            line: 3,
        },
    }];
    i.coverage = DeltaCoverage::CompleteCheckpointReplay {
        checkpoint_version: 8,
    };
    i
}
fn own<T: for<'de> serde::Deserialize<'de>>(value: Json) -> T {
    serde_json::from_value(value).unwrap()
}

#[test]
fn checkpoint_document_distinguishes_base_state_tail_and_unknown_original_add_version() {
    let i = checkpoint_fixture();
    let doc = open(&i, &overview());
    doc.validate().unwrap();
    assert_eq!(figure(&doc.pages[0], "Version"), "9");
    assert_eq!(
        row_value(&doc.pages[0], "Checkpoint version"),
        &Value::count(8)
    );
    assert_eq!(
        row_value(&doc.pages[0], "Checkpoint action records"),
        &Value::count(8)
    );
    assert_eq!(row_value(&doc.pages[0], "JSON commits"), &Value::count(1));
    assert!(doc.pages.iter().any(|p| p.id == "checkpoint"));
    let history = history(&i, 0).unwrap();
    history.validate().unwrap();
    let rows = first_table(&history);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0][1], Value::count(9));
    assert_eq!(
        row_value(&history, "Listed commits"),
        &Value::text("After checkpoint Version 8")
    );
    let base = file(&i, 0, &|_| None).unwrap();
    base.validate().unwrap();
    assert_eq!(
        row_value(&base, "Added version"),
        &Value::absent("not established")
    );
    let Value::Link { label, .. } = row_value(&base, "Action origin") else {
        panic!()
    };
    assert!(label.contains("member #1 · row 0"));
    let tail = file(&i, 1, &|_| None).unwrap();
    tail.validate().unwrap();
    assert_eq!(row_value(&tail, "Added version"), &Value::count(9));
    let source = metadata(&i, 0).unwrap();
    source.validate().unwrap();
    assert!(
        !serde_json::to_string(&source)
            .unwrap()
            .contains("not used for replay")
    );
    let Block::Table { rows, .. } = block_of(&source, |b| matches!(b, Block::Table { .. })) else {
        panic!()
    };
    assert!(rows.iter().any(|r| r[1] == Value::text("Checkpoint tag")));
    assert!(rows.iter().any(|r| r[1] == Value::text("Sidecar #0 tag")));
}

#[test]
fn checkpoint_member_bytes_and_json_windows_preserve_retained_sources_without_fabrication() {
    use prisena_model::document::{BYTE_WINDOW_BYTES, DocumentBytesWindowV1};
    let i = checkpoint_fixture();
    for payload in [
        json!({}),
        json!({"member":0}),
        json!({"member":1}),
        json!({"member":0,"json":true}),
    ] {
        checkpoint(&i, own(payload)).unwrap().validate().unwrap();
    }
    let root = &i.recipe.base.as_ref().unwrap().members[0].bytes;
    let first: DocumentBytesWindowV1 =
        serde_json::from_slice(&bytes(&i, BytesRequest::Checkpoint { member: 0 }, 0).unwrap())
            .unwrap();
    first.validate().unwrap();
    assert_eq!(first.length, root.len() as u64);
    assert_eq!(
        first.hex,
        prisena_model::document::hex_of(&root[..BYTE_WINDOW_BYTES as usize])
    );
    let second: DocumentBytesWindowV1 =
        serde_json::from_slice(&bytes(&i, BytesRequest::Checkpoint { member: 0 }, 1).unwrap())
            .unwrap();
    second.validate().unwrap();
    assert_eq!(second.window, 1);
    assert!(bytes(&i, BytesRequest::Checkpoint { member: 0 }, u64::MAX).is_err());
    assert!(bytes(&i, BytesRequest::Checkpoint { member: 999 }, 0).is_err());
    assert!(checkpoint(&i, own(json!({"json":true}))).is_err());
    assert!(checkpoint(&i, own(json!({"member":1,"json":true}))).is_err());
    assert!(checkpoint(&i, own(json!({"member":0,"json":true,"offset":1}))).is_err());
    assert!(checkpoint(&i, own(json!({"member":999}))).is_err());
    let p = checkpoint(&i, own(json!({"member":1}))).unwrap();
    assert_eq!(row_value(&p, "Rows"), &Value::count(2));
    let encoded = serde_json::to_string(&p).unwrap();
    assert!(encoded.contains("add.stats_parsed.createdAt"));
    // Unprojected paths are their own listing; their values are a read away.
    assert_eq!(p.kind.as_deref(), Some("Checkpoint member"));
    assert_eq!(
        p.breadcrumbs
            .iter()
            .map(|crumb| crumb.label.as_str())
            .collect::<Vec<_>>(),
        ["Checkpoint base", "Checkpoint member #1"]
    );
    assert!(!encoded.contains("\"language\":\"json\""));
    let first_json = checkpoint(&i, own(json!({"member":0,"json":true}))).unwrap();
    let Value::Link {
        target: LinkTarget::DeferredPage { page },
        ..
    } = &first_json.actions[0]
    else {
        panic!()
    };
    let tail = checkpoint(&i, own(page.load.request.clone())).unwrap();
    let Block::Code { text, .. } = block_of(&tail, |b| matches!(b, Block::Code { .. })) else {
        panic!()
    };
    let offset = page.load.request["offset"].as_u64().unwrap() as usize;
    let original = std::str::from_utf8(root).unwrap();
    let (_, end, _) = json_window(original, offset as u32).unwrap();
    assert_eq!(text, &original[offset..end]);
}

#[test]
fn complete_decoded_values_and_state_keep_signed_transactions_and_domain_removal_evidence() {
    let i = checkpoint_fixture();
    for payload in [
        json!({"section":"tombstones"}),
        json!({"section":"transactions"}),
        json!({"section":"domains"}),
        json!({"section":"tombstones","entry":0}),
        json!({"section":"transactions","entry":0}),
        json!({"section":"domains","entry":0}),
        json!({"section":"fileFields","entry":0}),
    ] {
        state(&i, own(payload)).unwrap().validate().unwrap();
    }
    let tx = state(&i, own(json!({"section":"transactions"}))).unwrap();
    let Block::Table { rows, .. } = block_of(&tx, |b| matches!(b, Block::Table { .. })) else {
        panic!()
    };
    assert_eq!(rows[0][2], Value::text("-2"));
    let domains = state(&i, own(json!({"section":"domains"}))).unwrap();
    let Block::Table { rows, .. } = block_of(&domains, |b| matches!(b, Block::Table { .. })) else {
        panic!()
    };
    assert_eq!(rows[0][2], Value::boolean(true));
    let mut text = String::new();
    let mut offset = 0;
    loop {
        let p = value(
            &i,
            own(json!({"subject":"domainConfiguration","entry":0,"offset":offset})),
        )
        .unwrap();
        p.validate().unwrap();
        let Block::Code { text: window, .. } = block_of(&p, |b| matches!(b, Block::Code { .. }))
        else {
            panic!()
        };
        text.push_str(window);
        offset += window.len();
        if offset == i.domains[0].configuration.len() {
            break;
        }
    }
    assert_eq!(text, i.domains[0].configuration);
    for payload in [
        json!({"subject":"transactionAppId","entry":0}),
        json!({"subject":"fileTag","file":0,"entry":0}),
        json!({"subject":"fileTag","file":0,"entry":0,"part":"name"}),
        json!({"subject":"tombstoneStats","entry":0}),
        json!({"subject":"unprojectedField","member":1,"entry":0}),
    ] {
        value(&i, own(payload)).unwrap().validate().unwrap();
    }
    assert!(
        value(
            &i,
            own(json!({"subject":"domainConfiguration","entry":0,"offset":1}))
        )
        .is_err()
    );
    assert!(value(&i, own(json!({"subject":"fileTag","file":0,"entry":999}))).is_err());
    assert!(
        state(
            &i,
            own(json!({"section":"transactions","entry":0,"offset":1}))
        )
        .is_err()
    );
    assert!(state(&i, own(json!({"section":"fileFields"}))).is_err());
    assert!(
        serde_json::from_value::<ValueRequest>(
            json!({"subject":"domainConfiguration","entry":0,"path":"outside"})
        )
        .is_err()
    );
    assert!(
        serde_json::from_value::<BytesRequest>(
            json!({"subject":"checkpoint","member":0,"path":"outside"})
        )
        .is_err()
    );
}

#[test]
fn checkpoint_empty_tail_and_all_new_catalogs_retain_bounded_paging() {
    let mut i = checkpoint_fixture();
    i.history.clear();
    i.captured_logs.clear();
    i.recipe.tail = None;
    i.version = 8;
    i.latest_observed_version = 8;
    open(&i, &overview()).validate().unwrap();
    history(&i, 0).unwrap().validate().unwrap();
    let template = i.tombstones[0].clone();
    i.tombstones = vec![template; 101];
    let first = state(&i, own(json!({"section":"tombstones"}))).unwrap();
    let last = state(&i, own(json!({"section":"tombstones","offset":100}))).unwrap();
    for p in [&first, &last] {
        p.validate().unwrap();
    }
    let Block::Table {
        rows, total, more, ..
    } = block_of(&first, |b| matches!(b, Block::Table { .. }))
    else {
        panic!()
    };
    assert_eq!(rows.len(), 100);
    assert_eq!(*total, Some(101));
    assert!(more.is_some());
    let Block::Table {
        rows,
        previous,
        more,
        ..
    } = block_of(&last, |b| matches!(b, Block::Table { .. }))
    else {
        panic!()
    };
    assert_eq!(rows.len(), 1);
    assert!(previous.is_some());
    assert!(more.is_none());
    assert!(state(&i, own(json!({"section":"tombstones","offset":101}))).is_err());
    i.recipe.base.as_mut().unwrap().sidecars[0].unprojected_fields = (0..101)
        .map(|n| format!("add.stats_parsed.field{n}"))
        .collect();
    let p = checkpoint(&i, own(json!({"member":1,"offset":100}))).unwrap();
    p.validate().unwrap();
    let Block::Table { rows,total,more,previous,.. } = p.blocks.iter().find(|b|matches!(b,Block::Table{title:Some(title),..}if title=="Unprojected Parquet field paths")).unwrap() else {panic!()};
    assert_eq!(rows.len(), 1);
    assert_eq!(*total, Some(101));
    assert!(more.is_none());
    assert!(previous.is_some());
    i.version = i64::MAX as u64;
    i.latest_observed_version = i.version;
    open(&i, &overview()).validate().unwrap();
    assert_eq!(
        figure(&open(&i, &overview()).pages[0], "Version"),
        i.version.to_string()
    );
}

#[test]
fn control_character_values_have_complete_valid_escaped_windows_with_fixed_storage() {
    let mut i = checkpoint_fixture();
    i.domains[0].configuration = "\0\u{0085}测\n\\\"".repeat(5000);
    let mut representation = String::new();
    let mut offset = 0;
    loop {
        let p = value(
            &i,
            own(json!({"subject":"domainConfiguration","entry":0,"offset":offset})),
        )
        .unwrap();
        p.validate().unwrap();
        assert_eq!(row_value(&p, "Source value type"), &Value::text("string"));
        let Block::Code {
            text, provenance, ..
        } = block_of(&p, |b| matches!(b, Block::Code { .. }))
        else {
            panic!()
        };
        assert_eq!(*provenance, Some(BlockProvenance::DecoderNative));
        assert!(text.len() <= MAX_CODE_BYTES);
        representation.push_str(text);
        offset += text.len();
        let Value::Bytes { value: total, .. } = row_value(&p, "Total representation UTF-8 bytes")
        else {
            panic!()
        };
        if offset as u64 == *total {
            break;
        }
    }
    assert_eq!(
        serde_json::from_str::<String>(&representation).unwrap(),
        i.domains[0].configuration
    );
    let (window, _, _) = super::value::escaped_window(&i.domains[0].configuration, 0).unwrap();
    assert_eq!(window.capacity(), MAX_CODE_BYTES);
}

#[test]
fn literal_c1_original_json_and_decoded_schema_stats_use_exact_retained_byte_views() {
    use prisena_model::document::{
        BYTE_WINDOW_BYTES, DocumentBytesWindowV1, byte_window_count, hex_of,
    };
    let mut i = fixture();
    let literal = "\u{0085}".repeat(9000);
    i.metadata.schema.raw=json!({"type":"struct","fields":[{"name":"id","type":"long","nullable":true,"metadata":{"comment":literal}}]}).to_string();
    i.active_files[0].stats_raw =
        Some(json!({"numRecords":1,"minValues":{"label":literal}}).to_string());
    refresh_log(&mut i);
    assert!(i.metadata.schema.raw.contains('\u{0085}'));
    serde_json::from_str::<Json>(&i.metadata.schema.raw).unwrap();
    serde_json::from_str::<Json>(i.active_files[0].stats_raw.as_deref().unwrap()).unwrap();
    for line in std::str::from_utf8(&i.captured_logs[0].bytes)
        .unwrap()
        .lines()
    {
        serde_json::from_str::<Json>(line).unwrap();
    }
    let subjects = [
        (
            BytesRequest::Log { version: 0.into() },
            raw(&i, "log", 0, None, Some(0)).unwrap(),
            i.captured_logs[0].bytes.as_ref(),
            Some(0),
            BlockProvenance::SourceArtifact,
        ),
        (
            BytesRequest::Schema {},
            raw(&i, "schema", 0, None, None).unwrap(),
            i.metadata.schema.raw.as_bytes(),
            None,
            BlockProvenance::DecoderNative,
        ),
        (
            BytesRequest::Stats { file: 0 },
            raw(&i, "stats", 0, Some(0), None).unwrap(),
            i.active_files[0].stats_raw.as_ref().unwrap().as_bytes(),
            None,
            BlockProvenance::DecoderNative,
        ),
    ];
    for (request, page, original, file_offset, expected_provenance) in subjects {
        page.validate().unwrap();
        assert!(!page.blocks.iter().any(|b| matches!(b, Block::Code { .. })));
        let Block::Bytes {
            views, provenance, ..
        } = page
            .blocks
            .iter()
            .find(|b| matches!(b, Block::Bytes { .. }))
            .unwrap()
        else {
            panic!()
        };
        assert_eq!(provenance.as_ref(), Some(&expected_provenance));
        let view = &views[0];
        assert_eq!(view.file_offset, file_offset);
        assert_eq!(view.length, original.len() as u64);
        let expected_first = hex_of(&original[..original.len().min(BYTE_WINDOW_BYTES as usize)]);
        assert_eq!(view.first_window.as_deref(), Some(expected_first.as_str()));
        assert_eq!(view.read.as_ref().unwrap().function_id, "delta.bytes");
        for window in 0..byte_window_count(original.len() as u64) {
            let wire = bytes(&i, request.clone(), window).unwrap();
            let decoded: DocumentBytesWindowV1 = serde_json::from_slice(&wire).unwrap();
            decoded.validate().unwrap();
            let start = (window * BYTE_WINDOW_BYTES) as usize;
            let end = (start + BYTE_WINDOW_BYTES as usize).min(original.len());
            assert_eq!(decoded.hex, hex_of(&original[start..end]));
        }
        assert!(
            bytes(
                &i,
                request.clone(),
                byte_window_count(original.len() as u64)
            )
            .is_err()
        );
        assert!(bytes(&i, request, u64::MAX).is_err());
    }
    let mut cp = checkpoint_fixture();
    let original = serde_json::to_vec(
        &json!({"checkpointMetadata":{"version":8,"tags":{"literal":"\u{0085}"}}}),
    )
    .unwrap();
    assert!(std::str::from_utf8(&original).unwrap().contains('\u{0085}'));
    cp.recipe.base.as_mut().unwrap().members[0].bytes = Arc::from(original.as_slice());
    let page = checkpoint(&cp, own(json!({"member":0,"json":true}))).unwrap();
    page.validate().unwrap();
    assert!(!page.blocks.iter().any(|b| matches!(b, Block::Code { .. })));
    let Block::Bytes {
        views, provenance, ..
    } = block_of(&page, |b| matches!(b, Block::Bytes { .. }))
    else {
        panic!()
    };
    assert_eq!(views[0].file_offset, Some(0));
    assert_eq!(provenance.as_ref(), Some(&BlockProvenance::SourceArtifact));
    let decoded: DocumentBytesWindowV1 =
        serde_json::from_slice(&bytes(&cp, BytesRequest::Checkpoint { member: 0 }, 0).unwrap())
            .unwrap();
    assert_eq!(decoded.hex, hex_of(&original));
}

#[test]
fn retained_byte_subjects_are_closed_and_never_infer_missing_values() {
    for invalid in [
        json!({"subject":"future"}),
        json!({"subject":"checkpoint"}),
        json!({"subject":"checkpoint","member":0,"path":"outside"}),
        json!({"subject":"log","version":0,"member":0}),
        json!({"subject":"schema","member":0}),
        json!({"subject":"stats","file":0,"version":0}),
        json!({"subject":"stats","file":-1}),
        json!([]),
    ] {
        assert!(
            serde_json::from_value::<BytesRequest>(invalid.clone()).is_err(),
            "{invalid}"
        );
    }
    let mut i = fixture();
    assert!(bytes(&i, BytesRequest::Checkpoint { member: 0 }, 0).is_err());
    assert!(
        bytes(
            &i,
            BytesRequest::Log {
                version: 999.into()
            },
            0
        )
        .is_err()
    );
    assert!(bytes(&i, BytesRequest::Stats { file: 999 }, 0).is_err());
    i.active_files[0].stats_raw = None;
    assert!(bytes(&i, BytesRequest::Stats { file: 0 }, 0).is_err());
    for payload in [
        json!({"subject":"schema"}),
        json!({"subject":"log","version":0}),
    ] {
        let request: BytesRequest = own(payload);
        let encoded = bytes(&i, request, 0).unwrap();
        let decoded: prisena_model::document::DocumentBytesWindowV1 =
            serde_json::from_slice(&encoded).unwrap();
        decoded.validate().unwrap();
    }
}

#[test]
fn original_logs_and_decoded_string_code_keep_distinct_provenance() {
    let mut i = fixture();
    i.active_files[0].stats_raw = Some("{\"numRecords\":3}".into());
    for (section, file, version, expected) in [
        ("log", None, Some(0), BlockProvenance::SourceArtifact),
        ("schema", None, None, BlockProvenance::DecoderNative),
        ("stats", Some(0), None, BlockProvenance::DecoderNative),
    ] {
        let p = raw(&i, section, 0, file, version).unwrap();
        p.validate().unwrap();
        let Block::Code { provenance, .. } = block_of(&p, |b| matches!(b, Block::Code { .. }))
        else {
            panic!()
        };
        assert_eq!(*provenance, Some(expected));
    }
}

fn assert_retained_value_type(page: &Page, kind: &str, text: &str) {
    page.validate().unwrap();
    assert_eq!(row_value(page, "Source value type"), &Value::text(kind));
    let Block::Code {
        text: actual,
        provenance,
        ..
    } = block_of(page, |b| matches!(b, Block::Code { .. }))
    else {
        panic!()
    };
    assert_eq!(actual, text);
    assert_eq!(*provenance, Some(BlockProvenance::DecoderNative));
}

#[test]
fn nullable_partition_and_tag_catalogs_and_complete_values_keep_null_distinct_from_strings() {
    let nullable = BTreeMap::from([
        ("0-null".into(), None),
        ("1-string-null".into(), Some("null".into())),
        ("2-empty".into(), Some(String::new())),
    ]);
    let mut i = checkpoint_fixture();
    i.active_files[0].partition_values = nullable.clone();
    i.active_files[0].tags = Some(nullable.clone());
    i.tombstones[0].partition_values = nullable.clone();
    i.tombstones[0].tags = nullable;
    for request in [
        json!({"section":"fileFields","entry":0}),
        json!({"section":"tombstones","entry":0}),
    ] {
        let page = state(&i, own(request)).unwrap();
        page.validate().unwrap();
        let Block::Table{columns,rows,..}=page.blocks.iter().find(|block|matches!(block,Block::Table{title:Some(title),..}if title=="Declared partition values and tags")).unwrap() else {panic!()};
        assert_eq!(columns[3].label, "Value type");
        assert_eq!(rows.len(), 6);
        for section in ["Partition", "Tag"] {
            for (name, kind, text) in [
                ("0-null", "null", "null"),
                ("1-string-null", "string", "null"),
                ("2-empty", "string", ""),
            ] {
                let row = rows
                    .iter()
                    .find(|row| row[1] == Value::text(section) && row[2] == Value::text(name))
                    .unwrap();
                assert_eq!(row[3], Value::text(kind));
                assert_eq!(row[4], Value::text(text));
                let Value::Link {
                    target: LinkTarget::DeferredPage { page },
                    ..
                } = &row[0]
                else {
                    panic!()
                };
                let full = value(&i, own(page.load.request.clone())).unwrap();
                assert_retained_value_type(&full, kind, text);
                let mut name_request = page.load.request.clone();
                name_request["part"] = json!("name");
                let full_name = value(&i, own(name_request)).unwrap();
                assert_retained_value_type(&full_name, "string", name);
            }
        }
    }
}

#[test]
fn metadata_nullable_and_json_values_keep_their_actual_type_in_complete_value_pages() {
    use prisena_delta::{
        DeltaInput, DeltaListingLimits, DeltaLogEntry, DeltaLogEntryKind, DeltaOpenBudget,
    };
    struct Memory(Arc<[u8]>);
    impl DeltaInput for Memory {
        type Error = &'static str;
        fn list_log(&mut self, _: DeltaListingLimits) -> Result<Vec<DeltaLogEntry>, Self::Error> {
            Ok(vec![DeltaLogEntry {
                name: "00000000000000000000.json".into(),
                kind: DeltaLogEntryKind::File,
                bytes: self.0.len() as u64,
            }])
        }
        fn capture(&mut self, path: &str, limit: usize) -> Result<Arc<[u8]>, Self::Error> {
            if path != "_delta_log/00000000000000000000.json" || self.0.len() > limit {
                return Err("unexpected source capture");
            }
            Ok(Arc::clone(&self.0))
        }
        fn checkpoint(&mut self) -> Result<(), Self::Error> {
            Ok(())
        }
    }
    let values = json!({"1-string-null":"null","2-empty":""});
    let actions = [
        json!({"protocol":{"minReaderVersion":1,"minWriterVersion":2}}),
        json!({"metaData":{"id":"actual-json-types","format":{"provider":"parquet","options":values},"schemaString":json!({"type":"struct","fields":[{"name":"id","type":"long","nullable":true,"metadata":{}}]}).to_string(),"partitionColumns":[],"configuration":values}}),
    ];
    let mut text = Vec::new();
    for action in actions {
        serde_json::to_writer(&mut text, &action).unwrap();
        text.push(b'\n');
    }
    let mut i =
        prisena_delta::inspect(&mut Memory(Arc::from(text)), &DeltaOpenBudget::default()).unwrap();
    // Actual format-option strings above come from admitted JSON. The following
    // nullable DTOs exercise projection fidelity only: the current leaf refuses
    // null configuration/options, and this presentation test does not admit them.
    i.metadata.configuration.insert("0-null".into(), None);
    i.metadata
        .format_options
        .insert("0-null".into(), DeltaJsonValue::null());
    let page = metadata(&i, 0).unwrap();
    page.validate().unwrap();
    let Block::Table { rows, .. } = block_of(&page, |b| matches!(b, Block::Table { .. })) else {
        panic!()
    };
    for section in ["Configuration", "Format option"] {
        for (name, kind, text) in [
            ("0-null", "null", "null"),
            ("1-string-null", "string", "null"),
            ("2-empty", "string", ""),
        ] {
            let row = rows
                .iter()
                .find(|row| row[1] == Value::text(section) && row[2] == Value::text(name))
                .unwrap();
            assert_eq!(row[3], Value::text(kind));
            let Value::Link {
                target: LinkTarget::DeferredPage { page },
                ..
            } = &row[0]
            else {
                panic!()
            };
            let full = value(&i, own(page.load.request.clone())).unwrap();
            assert_retained_value_type(&full, kind, text);
            let mut name_request = page.load.request.clone();
            name_request["part"] = json!("name");
            assert_retained_value_type(&value(&i, own(name_request)).unwrap(), "string", name);
        }
    }
}

#[test]
fn original_add_tag_declaration_and_retained_audit_distinguish_none_from_some_empty() {
    let mut i = fixture();
    i.active_files[0].tags = None;
    let absent = file(&i, 0, &|_| None).unwrap();
    assert_eq!(
        row_value(&absent, "Declared tags"),
        &Value::absent("not declared or null")
    );
    let without = i.semantic_retained_allowance().unwrap();
    i.active_files[0].tags = Some(BTreeMap::new());
    let empty = file(&i, 0, &|_| None).unwrap();
    assert_eq!(row_value(&empty, "Declared tags"), &Value::count(0));
    // The Vec uses actual DeltaFile Layout in both cases. Only a declared map
    // adds its documented semantic map envelope; no map is invented for None.
    assert_eq!(i.semantic_retained_allowance().unwrap() - without, 2048);
    i.active_files[0].tags = Some(BTreeMap::from([("actual".to_owned(), None)]));
    let nullable = file(&i, 0, &|_| None).unwrap();
    assert_eq!(row_value(&nullable, "Declared tags"), &Value::count(1));
}

#[test]
fn ordinary_rows_document_additions_are_prior_paid_and_q_minus_one_keeps_original_model() {
    use crate::row_source::{BoundSources, RowSources};
    use prisena_capture::{CaptureLimits, CaptureRuntime};
    let runtime = |bytes| {
        CaptureRuntime::new(
            "rows-document-model",
            CaptureLimits {
                retained_bytes: 1,
                accounted_high_water_bytes: bytes,
                metadata_source_read_bytes: 1,
                witnessed_subjects: 1,
                provider_paths: 1,
                opaque_handles: 1,
                deadline_millis: 10000,
                max_blocking_tasks: 1,
                max_open_subjects: 1,
            },
        )
        .unwrap()
    };
    let i = fixture();
    let rows = RowSources::Bound(BoundSources {
        adds: vec![],
        metadata: vec![],
        deletion_vectors: vec![],
    });
    let mut described = overview();
    let mut document = open(&i, &described);
    let funding = runtime(1024 * 1024);
    let payment =
        crate::document_rows::install(&i, &rows, &mut described, &mut document, &funding, true)
            .unwrap();
    let q = funding.progress().working_bytes;
    assert!(q > 0);
    assert_eq!(described.query_columns, ["id"]);
    assert_eq!(
        described
            .query_tables
            .iter()
            .map(|table| table.name.as_str())
            .collect::<Vec<_>>(),
        ["files", "tombstones", "history"]
    );
    // The Rows block names the columns its read carries, as Parquet's does
    // (D23): the table's top-level fields, kinds by their declared types.
    let hint = document.pages[0]
        .blocks
        .iter()
        .find_map(|block| match block {
            Block::Rows {
                operation,
                columns_hint,
                ..
            } if operation.function_id == "delta.preview" => columns_hint.as_ref(),
            _ => None,
        })
        .expect("the landing page's Rows block hints its columns");
    assert_eq!(
        hint.iter()
            .map(|column| (column.id.as_str(), column.label.as_str(), column.kind))
            .collect::<Vec<_>>(),
        [("id", "id", ValueKind::Number)]
    );
    drop(document);
    drop(described);
    drop(payment);
    assert_eq!(funding.progress().working_bytes, 0);
    let mut original = overview();
    let mut document = open(&i, &original);
    let unchanged = document.clone();
    let short = runtime(q - 1);
    assert!(
        crate::document_rows::install(&i, &rows, &mut original, &mut document, &short, true)
            .is_err()
    );
    assert_eq!(document, unchanged);
    assert!(original.query_columns.is_empty());
    assert!(original.query_tables.is_empty());
    assert_eq!(short.progress().working_bytes, 0);
}

#[test]
fn pages_are_titled_by_their_subject_and_trails_read_alike() {
    use super::state::{StateSection, entry_title};
    let mut i = checkpoint_fixture();
    // A data file by its name, in its page, its Outline row and its trail.
    let page = file(&i, 0, &|_| None).unwrap();
    assert_eq!(page.title, "part zero.parquet");
    assert_eq!(
        page.breadcrumbs
            .iter()
            .map(|crumb| crumb.label.as_str())
            .collect::<Vec<_>>(),
        ["Files", "part zero.parquet"]
    );
    let (nodes, _) = file_outline(&i, 0).unwrap();
    assert_eq!(nodes[0].label, page.title);
    // A tombstone by its file's name, a transaction by its application ID,
    // a domain by its name, and a file's declared values under the file.
    assert_eq!(
        entry_title(&i, StateSection::Tombstones, 0),
        "retired.parquet"
    );
    assert_eq!(
        entry_title(&i, StateSection::Transactions, 0),
        "fixture-app"
    );
    assert_eq!(entry_title(&i, StateSection::Domains, 0), "fixture-domain");
    assert_eq!(
        entry_title(&i, StateSection::FileFields, 0),
        "part zero.parquet declared values"
    );
    // A name no label holds keeps the ordinal; a name that leaves no room
    // for a suffix keeps the ordinal with it.
    i.transactions[0].app_id = "app\nid".into();
    assert_eq!(
        entry_title(&i, StateSection::Transactions, 0),
        "Transaction #0"
    );
    i.active_files[0].relative_path = format!("data/{}", "x".repeat(250));
    assert_eq!(file(&i, 0, &|_| None).unwrap().title.len(), 250);
    assert_eq!(
        entry_title(&i, StateSection::FileFields, 0),
        "File #0 declared values"
    );
    for page in [
        file(&i, 0, &|_| None).unwrap(),
        raw(&i, "stats", 0, Some(0), None).unwrap(),
    ] {
        page.validate().unwrap();
    }
}

#[test]
fn deeper_pages_open_with_figures_then_at_most_one_picture_then_details() {
    // Every deeper retained page reads as Parquet's layer pages do: a few
    // figures, a picture where it lists sized parts, then its details. Its
    // own declarations without a way on are the Properties Tool's (D26).
    let i = fixture();
    // The checkpoint fixture holds tombstones, transactions and domains.
    let c = checkpoint_fixture();
    let pages = [
        schema(&i, 0).unwrap(),
        history(&i, 0).unwrap(),
        files(&i, 0, &|_| None).unwrap(),
        file(&i, 0, &|_| None).unwrap(),
        metadata(&i, 0).unwrap(),
        state(&c, own(json!({"section": "tombstones"}))).unwrap(),
        state(&c, own(json!({"section": "tombstones", "entry": 0}))).unwrap(),
        state(&c, own(json!({"section": "transactions"}))).unwrap(),
        state(&c, own(json!({"section": "domains"}))).unwrap(),
        state(&c, own(json!({"section": "transactions", "entry": 0}))).unwrap(),
        state(&c, own(json!({"section": "domains", "entry": 0}))).unwrap(),
        state(&c, own(json!({"section": "fileFields", "entry": 0}))).unwrap(),
    ];
    for p in &pages {
        p.validate().unwrap();
        assert!(
            matches!(
                p.blocks.first(),
                Some(Block::KeyValues {
                    layout: Some(KeyValuesLayout::Metrics),
                    rows,
                    ..
                }) if !rows.is_empty() && rows.iter().all(|row| row.detail.is_some())
            ),
            "{} opens with its figures",
            p.id
        );
        let pictures = p
            .blocks
            .iter()
            .filter(|b| {
                matches!(
                    b,
                    Block::KeyValues {
                        layout: Some(KeyValuesLayout::Bars | KeyValuesLayout::Series),
                        ..
                    }
                )
            })
            .count();
        assert!(pictures <= 1, "{}", p.id);
        for b in &p.blocks {
            if let Block::KeyValues {
                layout: None,
                tool: None,
                rows,
                title,
                ..
            } = b
            {
                assert!(
                    rows.iter().any(|r| matches!(r.value, Value::Link { .. })),
                    "{} draws {title:?} on the page without a way on",
                    p.id
                );
            }
        }
    }
    // The listings that list sized parts draw them; the schema its fields by
    // family.
    for (p, picture) in [
        (&pages[0], "Top-level fields per type family"),
        (&pages[2], "Declared bytes per data file"),
    ] {
        assert!(
            p.blocks.iter().any(|b| matches!(b,
                Block::KeyValues { title: Some(title), layout: Some(KeyValuesLayout::Bars | KeyValuesLayout::Series), .. }
                    if title == picture)),
            "{}",
            p.id
        );
    }
}

#[test]
fn a_files_declared_statistics_list_each_top_level_column_without_sums() {
    use prisena_delta::{
        DeltaInput, DeltaListingLimits, DeltaLogEntry, DeltaLogEntryKind, DeltaOpenBudget,
    };
    struct Memory(Arc<[u8]>);
    impl DeltaInput for Memory {
        type Error = &'static str;
        fn list_log(&mut self, _: DeltaListingLimits) -> Result<Vec<DeltaLogEntry>, Self::Error> {
            Ok(vec![DeltaLogEntry {
                name: "00000000000000000000.json".into(),
                kind: DeltaLogEntryKind::File,
                bytes: self.0.len() as u64,
            }])
        }
        fn capture(&mut self, path: &str, limit: usize) -> Result<Arc<[u8]>, Self::Error> {
            if path != "_delta_log/00000000000000000000.json" || self.0.len() > limit {
                return Err("unexpected source capture");
            }
            Ok(Arc::clone(&self.0))
        }
        fn checkpoint(&mut self) -> Result<(), Self::Error> {
            Ok(())
        }
    }
    // Statistics as an Add declares them: two columns, one with every
    // reading, one with only its null count, and a third declaring none.
    let schema = json!({"type":"struct","fields":[
        {"name":"id","type":"long","nullable":true,"metadata":{}},
        {"name":"label","type":"string","nullable":true,"metadata":{}},
        {"name":"flag","type":"boolean","nullable":true,"metadata":{}}
    ]});
    let stats = json!({"numRecords":3,"minValues":{"id":1},"maxValues":{"id":9},"nullCount":{"id":0,"label":2}});
    let actions = [
        json!({"protocol":{"minReaderVersion":1,"minWriterVersion":2}}),
        json!({"metaData":{"id":"stats","format":{"provider":"parquet","options":{}},"schemaString":schema.to_string(),"partitionColumns":[],"configuration":{}}}),
        json!({"add":{"path":"part-0.parquet","size":10,"partitionValues":{},"modificationTime":0,"dataChange":true,"stats":stats.to_string()}}),
    ];
    let mut text = Vec::new();
    for action in actions {
        serde_json::to_writer(&mut text, &action).unwrap();
        text.push(b'\n');
    }
    let i =
        prisena_delta::inspect(&mut Memory(Arc::from(text)), &DeltaOpenBudget::default()).unwrap();
    let page = file(&i, 0, &|_| None).unwrap();
    page.validate().unwrap();
    let Block::Table {
        title, rows, total, ..
    } = block_of(&page, |b| matches!(b, Block::Table { .. }))
    else {
        unreachable!()
    };
    assert_eq!(title.as_deref(), Some("Declared column statistics"));
    assert_eq!(*total, Some(2));
    assert_eq!(
        rows,
        &[
            vec![
                Value::text("id"),
                Value::text("1"),
                Value::text("9"),
                Value::count(0)
            ],
            vec![
                Value::text("label"),
                Value::absent("not declared"),
                Value::absent("not declared"),
                Value::count(2)
            ],
        ]
    );
    // The file's partition values are its declared-values page's; its figure
    // opens that page.
    assert!(!page.blocks.iter().any(|b| matches!(b,
        Block::Table { title: Some(title), .. } if title == "Declared partition values")));
    assert!(matches!(
        row_value(&page, "Partition values"),
        Value::Link { label, target: LinkTarget::DeferredPage { page: d }, .. }
            if label == "0" && d.id == state::file_fields_descriptor(&i, 0).id
    ));
    // A file without statistics draws no table.
    let mut bare = i.clone();
    bare.active_files[0].stats = None;
    let page = file(&bare, 0, &|_| None).unwrap();
    assert!(!page.blocks.iter().any(|b| matches!(b, Block::Table { .. })));
}
