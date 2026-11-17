//! Real ordinary generated factory, original captured members and metadata-only
//! LiveRead. Writer/setup are outside the submitted operation; no Ready callbacks.
use super::*;
use prisena_model::document::{
    Block, BlockProvenance, DocumentPageResultV1, LinkTarget, PageDescriptor, Value,
};
pub(crate) fn links(hosted: &HostedPlugin, session: &str) -> Vec<PageDescriptor> {
    let value = hosted.project(
        "iceberg.metadata.v1",
        session,
        br#"{"completeSection":"members","offset":0}"#,
    );
    let page: DocumentPageResultV1 = serde_json::from_value(value).unwrap();
    page.validate().unwrap();
    page.page
        .blocks
        .into_iter()
        .filter_map(|b| match b {
            Block::Table { rows, .. } => Some(rows),
            _ => None,
        })
        .flatten()
        .flat_map(|r| r.into_iter())
        .filter_map(|v| match v {
            Value::Link {
                target: LinkTarget::DeferredPage { page },
                ..
            } if page.load.function_id == "iceberg.physical" => Some(*page),
            _ => None,
        })
        .collect()
}
pub(crate) fn load(
    hosted: &HostedPlugin,
    session: &str,
    descriptor: &PageDescriptor,
) -> DocumentPageResultV1 {
    let bytes = hosted
        .live_read(
            "iceberg.physical.v1",
            session,
            descriptor.load.request.clone(),
        )
        .unwrap();
    let page: DocumentPageResultV1 = serde_json::from_slice(&bytes).unwrap();
    page.validate().unwrap();
    assert_eq!(page.page.id, descriptor.id);
    page
}
pub(crate) fn counters(page: &DocumentPageResultV1) -> [u64; 2] {
    let rows = page
        .page
        .blocks
        .iter()
        .find_map(|b| match b {
            Block::KeyValues {
                provenance: Some(BlockProvenance::ObservedRead),
                rows,
                ..
            } => Some(rows),
            _ => None,
        })
        .unwrap();
    ["Metadata bytes read", "Data bytes read"].map(|name| {
        match &rows.iter().find(|r| r.label == name).unwrap().value {
            Value::Bytes { value, .. } => *value,
            _ => panic!("real observed counter"),
        }
    })
}
/// The page a fact's value opens, such as a figure's count.
pub(crate) fn value_link(page: &DocumentPageResultV1, label: &str) -> PageDescriptor {
    page.page
        .blocks
        .iter()
        .find_map(|b| match b {
            Block::KeyValues { rows, .. } => rows.iter().find_map(|r| match &r.value {
                Value::Link {
                    target: LinkTarget::DeferredPage { page },
                    ..
                } if r.label == label => Some((**page).clone()),
                _ => None,
            }),
            _ => None,
        })
        .unwrap()
}
/// The first listed record's page in a page's table, by its section.
pub(crate) fn listed(page: &DocumentPageResultV1, section: &str) -> PageDescriptor {
    page.page
        .blocks
        .iter()
        .find_map(|b| match b {
            Block::Table { rows, .. } => rows.iter().flatten().find_map(|v| match v {
                Value::Link {
                    target: LinkTarget::DeferredPage { page },
                    ..
                } if page.load.request["section"] == section => Some((**page).clone()),
                _ => None,
            }),
            _ => None,
        })
        .unwrap()
}
fn action(page: &DocumentPageResultV1, label: &str) -> PageDescriptor {
    page.page
        .actions
        .iter()
        .find_map(|v| match v {
            Value::Link {
                label: l,
                target: LinkTarget::DeferredPage { page },
                ..
            } if l == label => Some((**page).clone()),
            _ => None,
        })
        .unwrap()
}
#[test]
fn ordinary_footer_uses_real_held_data_schema_groups_columns_and_only_metadata_p() {
    let source = body(257);
    let (hosted, seen) = normal();
    let (session, _) = open_normal(&hosted, &source, "ordinary-physical-footer");
    let descriptors = source.descriptors();
    let members = links(&hosted, &session);
    assert_eq!(members.len(), 2);
    assert_ne!(members[0].id, members[1].id);
    let overview = load(&hosted, &session, &members[0]);
    assert!(counters(&overview)[0] > 0);
    assert_eq!(counters(&overview)[1], 0);
    let schema = load(&hosted, &session, &value_link(&overview, "Leaf columns"));
    let text = serde_json::to_string(&schema).unwrap();
    assert!(text.contains("region"));
    assert!(text.contains("Field ID"));
    let groups = load(&hosted, &session, &value_link(&overview, "Row Groups"));
    let columns = load(&hosted, &session, &listed(&groups, "rowGroup"));
    let text = serde_json::to_string(&columns).unwrap();
    assert!(text.contains("Column Chunks") && text.contains("Data offset"));
    let chunk = load(&hosted, &session, &listed(&columns, "columnChunk"));
    let text = serde_json::to_string(&chunk).unwrap();
    assert!(text.contains("Statistics are not captured"));
    assert!(text.contains("Data Page offset"));
    for page in [&schema, &groups, &columns, &chunk] {
        assert!(counters(page)[0] > 0);
        assert_eq!(counters(page)[1], 0);
    }
    assert_eq!(source.descriptors(), descriptors);
    assert!(
        seen.query.lock().unwrap().is_empty(),
        "no Table/provider constructor or SQL callback"
    );
    accounts_retired(&seen);
    released(&hosted, &session, &source);
    assert_eq!(
        serde_json::from_slice::<DocumentPageResultV1>(&serde_json::to_vec(&columns).unwrap())
            .unwrap()
            .page
            .id,
        columns.page.id,
        "pure result remains after final source/Task/account retirement"
    );
}
#[test]
fn ordinary_footer_unknown_stale_role_and_window_refuse_then_same_host_recovers() {
    let source = body(257);
    let (hosted, seen) = normal();
    let (session, _) = open_normal(&hosted, &source, "footer-refusals");
    let descriptor = links(&hosted, &session).remove(0);
    let held = source.descriptors();
    for (key, value, code) in [
        ("entry", json!(u32::MAX), "icebergPhysicalFooterRefused"),
        (
            "role",
            json!("positionDelete"),
            "icebergPhysicalFooterRefused",
        ),
        ("offset", json!(1), "icebergPhysicalFooterRefused"),
        ("revision", json!("ff".repeat(32)), "sourceChanged"),
    ] {
        let mut request = descriptor.load.request.clone();
        request[key] = value;
        let error = hosted
            .live_read("iceberg.physical.v1", &session, request)
            .unwrap_err();
        assert_eq!(state(&error), JobState::Failed);
        assert_eq!(failure_code(&error).as_deref(), Some(code));
        assert_eq!(source.descriptors(), held);
        accounts_retired(&seen);
    }
    assert!(counters(&load(&hosted, &session, &descriptor))[0] > 0);
    accounts_retired(&seen);
    released(&hosted, &session, &source);
}
#[test]
fn ordinary_footer_changed_required_member_refuses_and_new_open_restores() {
    use std::io::Write;
    let source = body(257);
    let (hosted, seen) = normal();
    let (session, _) = open_normal(&hosted, &source, "footer-before-change");
    let descriptor = links(&hosted, &session).remove(0);
    std::fs::OpenOptions::new()
        .append(true)
        .open(source.root.join("data/part-0.parquet"))
        .unwrap()
        .write_all(&[1])
        .unwrap();
    let error = hosted
        .live_read("iceberg.physical.v1", &session, descriptor.load.request)
        .unwrap_err();
    assert_eq!(state(&error), JobState::Failed);
    assert_eq!(failure_code(&error).as_deref(), Some("sourceChanged"));
    accounts_retired(&seen);
    released(&hosted, &session, &source);
    let fresh = body(257);
    let (recovered, _) = open_normal(&hosted, &fresh, "footer-new-open-recovery");
    assert_eq!(
        counters(&load(
            &hosted,
            &recovered,
            &links(&hosted, &recovered).remove(0)
        ))[1],
        0
    );
    accounts_retired(&seen);
    released(&hosted, &recovered, &fresh);
}
#[test]
fn ordinary_footer_position_and_equality_members_preserve_actual_manifest_role() {
    // Actual caller-written bodies and original manifest writers, no decoding.
    let regions = Arc::new(StringArray::from(vec![Some("east"); 8]));
    let position = super::super::fixture_positions(8, regions, false);
    let (hosted, seen) = normal();
    let (session, _) = open_normal(&hosted, &position, "physical-position-delete");
    let descriptors = links(&hosted, &session);
    let d = descriptors
        .iter()
        .find(|d| d.load.request["role"] == "positionDelete")
        .unwrap();
    assert_eq!(counters(&load(&hosted, &session, d))[1], 0);
    accounts_retired(&seen);
    released(&hosted, &session, &position);
    let old = body(8);
    let a = std::fs::read(old.root.join("data/part-0.parquet")).unwrap();
    let b = std::fs::read(old.root.join("data/part-1.parquet")).unwrap();
    let root = std::env::temp_dir().join(format!(
        "prisena-icb-footer-eq-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir(&root).unwrap();
    let schema = r#"{"type":"struct","schema-id":0,"fields":[{"id":1,"name":"id","required":false,"type":"long"},{"id":2,"name":"region","required":false,"type":"string"}]}"#;
    prisena_plugin_iceberg::capture_probe::write_equality_row_fixture(
        &root,
        [(&a, 8), (&b, 8)],
        [(&a, 8), (&b, 8)],
        &[1],
        schema,
        4,
    )
    .unwrap();
    let root = root.canonicalize().unwrap();
    let members = [
        "metadata/selected.json",
        "metadata/list.avro",
        "metadata/manifest.avro",
        "metadata/equality-manifest.avro",
        "data/part-0.parquet",
        "data/part-1.parquet",
        "delete/equality-0.parquet",
        "delete/equality-1.parquet",
    ]
    .into_iter()
    .map(|p| {
        let m = std::fs::metadata(root.join(p)).unwrap();
        (m.dev(), m.ino())
    })
    .collect();
    let equality = CompleteSource { root, members };
    let (session, _) = open_normal(&hosted, &equality, "physical-equality-delete");
    let descriptors = links(&hosted, &session);
    let d = descriptors
        .iter()
        .find(|d| d.load.request["role"] == "equalityDelete")
        .unwrap();
    assert_eq!(counters(&load(&hosted, &session, d))[1], 0);
    accounts_retired(&seen);
    released(&hosted, &session, &equality);
    drop(old);
}

#[test]
fn ordinary_footer_canceled_actual_callback_has_no_result_and_same_host_recovers() {
    let source = body(257);
    let (hosted, seen) = normal();
    let (session, _) = open_normal(&hosted, &source, "footer-cancel");
    let descriptor = links(&hosted, &session).remove(0);
    let (entered, wait) = std::sync::mpsc::channel();
    let (resume, resumed) = std::sync::mpsc::channel();
    *seen.footer_pause.lock().unwrap() = Some((entered, resumed));
    let job = hosted
        .workbench
        .submit_job(
            "iceberg.physical.v1",
            &FormatJobTarget::Session {
                session_handle: session.clone(),
            },
            PrivateFormatPayload::new(serde_json::to_vec(&descriptor.load.request).unwrap())
                .unwrap(),
            HostedPlugin::policy(),
        )
        .unwrap();
    wait.recv_timeout(Duration::from_secs(30)).unwrap();
    hosted.workbench.cancel_job(&job).unwrap();
    resume.send(()).unwrap();
    let terminal = hosted.wait_terminal(&job);
    assert_eq!(state(&terminal), JobState::Canceled);
    assert!(terminal.result.is_none());
    assert!(hosted.workbench.fetch_result(&job).unwrap().is_none());
    accounts_retired(&seen);
    assert!(counters(&load(&hosted, &session, &descriptor))[0] > 0);
    accounts_retired(&seen);
    released(&hosted, &session, &source);
}

#[test]
fn ordinary_footer_repeated_parent_occurrences_and_real_thirty_two_item_windows_have_distinct_echoes()
 {
    use datafusion::arrow::array::ArrayRef;
    use prisena_plugin_iceberg::capture_probe::RowFixtureProfile;
    // Forty columns page the schema and each Row Group's Column Chunks
    // through two windows of 32.
    let fields = (0..40)
        .map(|id| {
            Field::new(
                if id == 0 {
                    "physical_id".into()
                } else if id == 1 {
                    "physical_region".into()
                } else {
                    format!("physical_extra_{id}")
                },
                if id == 1 {
                    DataType::Utf8
                } else {
                    DataType::Int64
                },
                true,
            )
            .with_metadata([(PARQUET_FIELD_ID_META_KEY.to_owned(), (id + 1).to_string())].into())
        })
        .collect::<Vec<_>>();
    let schema = Arc::new(Schema::new(fields));
    let columns = (0..40)
        .map(|id| {
            if id == 1 {
                Arc::new(StringArray::from(vec![Some("east"); 18])) as ArrayRef
            } else {
                Arc::new(Int64Array::from_iter_values(0..18)) as ArrayRef
            }
        })
        .collect::<Vec<_>>();
    let batch = RecordBatch::try_new(schema.clone(), columns).unwrap();
    let mut bytes = Vec::new();
    let properties = WriterProperties::builder()
        .set_compression(Compression::UNCOMPRESSED)
        .set_dictionary_enabled(false)
        .set_encoding(Encoding::PLAIN)
        .set_statistics_enabled(EnabledStatistics::None)
        .set_max_row_group_row_count(Some(2))
        .build();
    let options = ArrowWriterOptions::new()
        .with_skip_arrow_metadata(true)
        .with_properties(properties);
    let mut writer = ArrowWriter::try_new_with_options(&mut bytes, schema, options).unwrap();
    writer.write(&batch).unwrap();
    writer.close().unwrap();
    let root = std::env::temp_dir().join(format!(
        "prisena-icb-footer-windows-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir(&root).unwrap();
    prisena_plugin_iceberg::capture_probe::write_row_fixture_profile(
        &root,
        &bytes,
        18,
        RowFixtureProfile::RepeatedParentData,
    )
    .unwrap();
    let root = root.canonicalize().unwrap();
    let members = [
        "metadata/selected.json",
        "metadata/list.avro",
        "metadata/manifest.avro",
        "data/part-0.parquet",
        "data/part-1.parquet",
    ]
    .into_iter()
    .map(|p| {
        let m = std::fs::metadata(root.join(p)).unwrap();
        (m.dev(), m.ino())
    })
    .collect();
    let source = CompleteSource { root, members };
    let (hosted, seen) = normal();
    let (session, _) = open_normal(&hosted, &source, "physical-repeated-occurrence");
    let members = links(&hosted, &session);
    assert_eq!(members.len(), 4);
    let one = members
        .iter()
        .find(|d| d.load.request["occurrence"] == 0 && d.load.request["entry"] == 0)
        .unwrap();
    let repeated = members
        .iter()
        .find(|d| d.load.request["occurrence"] == 1 && d.load.request["entry"] == 0)
        .unwrap();
    assert_ne!(one.id, repeated.id);
    let a = load(&hosted, &session, one);
    let b = load(&hosted, &session, repeated);
    assert_eq!(counters(&a)[1], 0);
    assert_eq!(counters(&b)[1], 0);
    let schema = load(&hosted, &session, &value_link(&a, "Leaf columns"));
    let schema_next = action(&schema, "Next window");
    assert_eq!(schema_next.load.request["offset"], 32);
    let last = load(&hosted, &session, &schema_next);
    assert_ne!(schema.page.id, last.page.id);
    assert_eq!(action(&last, "Previous window").id, schema.page.id);
    assert!(
        serde_json::to_string(&schema)
            .unwrap()
            .contains("physical_region")
    );
    // Nine Row Groups fit one window: the helper admits at most 32.
    let groups = load(&hosted, &session, &value_link(&a, "Row Groups"));
    assert_eq!(groups.page.actions.len(), 1, "only the way back");
    let columns = load(&hosted, &session, &listed(&groups, "rowGroup"));
    let col_next = action(&columns, "Next window");
    let col_end = load(&hosted, &session, &col_next);
    assert_ne!(columns.page.id, col_end.page.id);
    assert_eq!(col_next.load.request["rowGroup"], 0);
    assert_eq!(col_next.load.request["offset"], 32);
    assert_eq!(action(&col_end, "Previous window").id, columns.page.id);
    for page in [&schema, &last, &groups, &columns, &col_end] {
        assert!(counters(page)[0] > 0);
        assert_eq!(counters(page)[1], 0);
    }
    accounts_retired(&seen);
    released(&hosted, &session, &source);
}

#[path = "footer_boundaries.rs"]
pub(crate) mod boundaries;
