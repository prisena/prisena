use std::fs::File;
use std::io::{Cursor, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use super::*;
use datafusion::arrow::array::Int64Array;
use prisena_format_plugin_contract::grpc_wire::{OwnerKind, OwnerReference};
use prisena_format_worker_runtime::AdapterReadPolicy;
use prisena_model::document::{
    Block, DocumentBytesWindowV1, DocumentOverviewV1, DocumentPageResultV1, MAX_CODE_BYTES,
    OpenDocumentResultV1,
};
use prisena_plugin_sdk::document_support::{RowsWindow, encode_document_page, encode_rows_frame};
use prisena_plugin_sdk::plugin::PluginSessions;
use serde_json::json;

static NEXT: AtomicU64 = AtomicU64::new(1);
fn scratch(bytes: &[u8]) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "prisena-avro-plugin-{}-{}.avro",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::write(&path, bytes).unwrap();
    path
}
fn session_bytes(bytes: &[u8]) -> AvroSession {
    let path = scratch(bytes);
    let source = LocalSource::for_tests(File::open(&path).unwrap(), &path);
    std::fs::remove_file(path).unwrap();
    let inspection = prisena_avro::inspect(
        &mut Cursor::new(bytes),
        bytes.len() as u64,
        &AvroOpenBudget::default(),
        &mut || Ok(()),
    )
    .unwrap();
    let row_schema = prisena_avro::arrow_schema(&inspection);
    AvroSession {
        source_reference: "source-1".into(),
        source,
        inspection: Arc::new(inspection),
        row_schema,
    }
}
fn session() -> AvroSession {
    session_bytes(&prisena_avro::test_support::demo_avro_bytes())
}
fn overview(session: &AvroSession) -> DocumentOverviewV1 {
    DocumentOverviewV1 {
        session_id: "session-1".into(),
        source_name: "demo.avro".into(),
        source_path: "/tmp/demo.avro".into(),
        source_revision: session.source.source_revision(),
        file_size: Some(session.inspection.file_size),
        modified_at: Some("2026-10-21T00:00:00.000Z".into()),
        warnings: Vec::new(),
        query_columns: Vec::new(),
        query_tables: Vec::new(),
        query_catalog: None,
    }
}
fn policy() -> AdapterReadPolicy {
    AdapterReadPolicy {
        session_retained_mib: 64,
        process_retained_mib: 128,
        process_sessions: 8,
        open_deadline_seconds: 30,
        evidence_window_rows: 100,
    }
}
fn projected(
    adapter: &AvroAdapter,
    function: &str,
    request: serde_json::Value,
) -> Result<AdapterResult, AdapterFailure> {
    let request = RetainedProjectionRequest {
        memory: None,
        operation_key: format!("avro.{function}.v1"),
        session_id: "session-1".into(),
        private_request: serde_json::to_vec(&request).unwrap(),
    };
    match function {
        "schema" => adapter.schema(request),
        "blocks" => adapter.blocks(request),
        _ => unreachable!(),
    }
}

#[test]
fn retained_documents_validate_and_expose_real_schema_header_and_block_facts() {
    let session = session();
    let overview = overview(&session);
    let document = document::open(&session, &overview);
    let wire = encode_open_document(overview, document.clone()).unwrap();
    let decoded: OpenDocumentResultV1 = serde_json::from_slice(&wire).unwrap();
    decoded.validate().unwrap();
    assert_eq!(
        document
            .pages
            .iter()
            .map(|p| p.id.as_str())
            .collect::<Vec<_>>(),
        ["overview", "header", "schema", "blocks", "sample"]
    );
    let mut glyphs = prisena_plugin_sdk::document_support::drawn::Glyphs::default();
    glyphs.outline(&document.outline);
    for p in &document.pages {
        glyphs.page(p);
    }
    for p in [
        document::header(&session, 0).unwrap(),
        document::schema(&session, 0).unwrap(),
        document::blocks(&session, 0).unwrap(),
        document::block(&session, 0, None).unwrap(),
    ] {
        let wire = encode_document_page(p.clone()).unwrap();
        let result: DocumentPageResultV1 = serde_json::from_slice(&wire).unwrap();
        result.validate().unwrap();
        glyphs.page(&p);
        assert!(wire.len() < 2 * 1024 * 1024);
    }
    for icon in ["avroFile", "avroHeader", "avroBlock"] {
        assert!(glyphs.icons.iter().any(|drawn| drawn == icon));
    }
    assert!(glyphs.assert_resolved(crate::MANIFEST.levels) > 20);
    assert_eq!(session.inspection.total_rows, 3);
}

#[test]
fn empty_block_directories_and_zero_byte_records_have_honest_pages() {
    let schema = r#"{"type":"record","name":"R","fields":[{"name":"n","type":"null"}]}"#;
    for blocks in [vec![], vec![(3, vec![])]] {
        let bytes = prisena_avro::test_support::ocf(schema, "null", &blocks);
        let session = session_bytes(&bytes);
        encode_open_document(
            overview(&session),
            document::open(&session, &overview(&session)),
        )
        .unwrap();
        encode_document_page(document::blocks(&session, 0).unwrap()).unwrap();
        let (nodes, more) = document::block_outline(&session, 0).unwrap();
        assert_eq!(nodes.len(), blocks.len());
        assert!(more.is_none());
        if !blocks.is_empty() {
            encode_document_page(document::block(&session, 0, None).unwrap()).unwrap();
            let window = reads::stored_window(&session, 0, 0).unwrap();
            let window: DocumentBytesWindowV1 = serde_json::from_slice(&window).unwrap();
            assert!(window.length > 16);
        }
    }
}

#[test]
fn requests_are_closed_and_session_retirement_returns_retention_admission() {
    let admission = Arc::new(SessionAdmission::default());
    let adapter = AvroAdapter::new(Arc::clone(&admission));
    let session = session();
    let retained = session.retained_bytes();
    adapter
        .sessions
        .publish("session-1", "window-1", retained, policy(), session)
        .unwrap();
    assert_eq!(
        admission.retained_headroom(policy()).unwrap(),
        128 * MIB - retained
    );
    for (function, request) in [
        ("schema", json!({})),
        ("schema", json!({"section":"header"})),
        ("schema", json!({"section":"writerJson"})),
        ("blocks", json!({})),
        ("blocks", json!({"block":0})),
        ("blocks", json!({"outline":true})),
    ] {
        projected(&adapter, function, request).unwrap();
    }
    for (function, request) in [
        ("schema", json!({"path":"/tmp/not-authority.avro"})),
        ("schema", json!({"section":"header","jsonOffset":1})),
        ("schema", json!({"jsonOffset":1})),
        ("schema", json!({"section":"writerJson","offset":1})),
        ("schema", json!({"section":"writerJson","jsonOffset":1})),
        ("blocks", json!({"outline":true,"block":0})),
        ("blocks", json!({"block":99})),
        ("blocks", json!({"block":0,"offset":1})),
    ] {
        assert!(projected(&adapter, function, request).is_err());
    }
    assert!(
        adapter
            .sessions
            .owned("session-1", Some("another-window"), "avro")
            .is_err()
    );
    adapter.release_owner(&OwnerReference {
        kind: OwnerKind::Process as i32,
        window_id: Some("window-1".into()),
        owner_id: None,
    });
    assert!(projected(&adapter, "schema", json!({})).is_err());
    assert_eq!(admission.retained_headroom(policy()).unwrap(), 128 * MIB);
    for bytes in [
        br#"{"path":"/tmp/no.avro"}"#.as_slice(),
        br#"{"openBudget":{"maxBlocks":1}}"#,
    ] {
        assert!(decode::<OpenRequest>(bytes, "avro-open").is_err());
    }
}

#[test]
fn stored_byte_windows_are_exact_source_ranges_and_reject_outside_grid() {
    let schema = r#"{"type":"record","name":"R","fields":[{"name":"b","type":"bytes"}]}"#;
    let value = (0..40_000).map(|n| (n % 251) as u8).collect::<Vec<_>>();
    let mut payload = Vec::new();
    prisena_avro::test_support::encode_bytes(&value, &mut payload);
    let bytes = prisena_avro::test_support::ocf(schema, "null", &[(1, payload)]);
    let session = session_bytes(&bytes);
    let block = &session.inspection.blocks[0];
    let length = block.sync_offset + 16 - block.offset;
    for n in 0..length.div_ceil(prisena_model::document::BYTE_WINDOW_BYTES) {
        let wire = reads::stored_window(&session, 0, n).unwrap();
        let window: DocumentBytesWindowV1 = serde_json::from_slice(&wire).unwrap();
        window.validate().unwrap();
        let start = (block.offset + n * prisena_model::document::BYTE_WINDOW_BYTES) as usize;
        let take = prisena_model::document::byte_window_length(length, n).unwrap() as usize;
        assert_eq!(
            window.hex,
            prisena_model::document::hex_of(&bytes[start..start + take])
        );
    }
    assert_eq!(
        reads::stored_window(&session, 0, u64::MAX)
            .unwrap_err()
            .code,
        "invalidByteWindow"
    );
    assert_eq!(
        reads::stored_window(&session, 1, 0).unwrap_err().code,
        "unknownBlock"
    );
}

#[test]
fn descriptor_replacement_is_stable_and_in_place_mutation_fences_live_bytes() {
    let bytes = prisena_avro::test_support::demo_avro_bytes();
    let path = scratch(&bytes);
    let file = File::options().read(true).write(true).open(&path).unwrap();
    let mut session = session_bytes(&bytes);
    session.source = LocalSource::for_tests(file.try_clone().unwrap(), &path);
    let replacement = scratch(b"replacement unrelated object");
    std::fs::rename(replacement, &path).unwrap();
    reads::stored_window(&session, 0, 0).unwrap();
    (&file).write_all(b"changed").unwrap();
    file.sync_all().unwrap();
    assert_eq!(
        reads::stored_window(&session, 0, 0).unwrap_err().code,
        "sourceChanged"
    );
    encode_document_page(document::schema(&session, 0).unwrap()).unwrap();
    std::fs::remove_file(path).unwrap();
}

#[test]
fn schema_graph_and_original_json_are_paged_with_bounded_real_ancestors() {
    let fields = (0..220)
        .map(|n| json!({"name":format!("field_{n}"),"type":"long","doc":"x".repeat(100)}))
        .collect::<Vec<_>>();
    let schema = json!({"type":"record","name":"R","fields":fields}).to_string();
    let session = session_bytes(&prisena_avro::test_support::ocf(&schema, "null", &[]));
    for offset in [0, 100, 200] {
        let page = document::schema(&session, offset).unwrap();
        encode_document_page(page.clone()).unwrap();
        let Block::TreeTable { rows, .. } = &page.blocks[1] else {
            panic!("schema tree")
        };
        assert_eq!(rows[0].id, "type-0");
        assert!(rows.len() <= 101);
        let Block::Code { text, .. } = &page.blocks[2] else {
            panic!("original schema")
        };
        assert_eq!(text, &schema[..MAX_CODE_BYTES.min(schema.len())]);
    }
    let page = document::schema_json(&session, MAX_CODE_BYTES as u32).unwrap();
    encode_document_page(page).unwrap();
    assert!(document::schema(&session, u32::MAX).is_err());
    assert!(document::schema_json(&session, u32::MAX).is_err());
}

#[test]
fn unsupported_recursive_rows_keep_schema_and_structure_inspectable() {
    let schema = r#"{"type":"record","name":"R","fields":[{"name":"next","type":["null","R"]}]}"#;
    let session = session_bytes(&prisena_avro::test_support::ocf(schema, "null", &[]));
    assert!(session.schema().is_err());
    encode_open_document(
        overview(&session),
        document::open(&session, &overview(&session)),
    )
    .unwrap();
    encode_document_page(document::schema(&session, 0).unwrap()).unwrap();
    assert!(format_failure(DEADLINE, "capture").code == "openDeadlineExceeded");
    let io = format_failure("Cannot read Avro metadata: private backend path", "capture");
    assert_eq!(io.code, "sourceReadFailed");
    assert!(io.diagnostic().is_none());
    if let Some(detail) = io.developer_detail() {
        assert_eq!(detail.message(), "The Avro source read failed");
    }
    let skip = format_failure(
        "Cannot skip Avro stored payload: private backend path",
        "capture",
    );
    assert_eq!(
        (skip.code.as_str(), skip.subject.as_str()),
        ("avroReadFailed", "capture")
    );
    assert_eq!(
        skip.diagnostic().unwrap().message,
        "The source could not seek past the stored Avro Block payload",
    );
}

#[test]
fn dense_union_preview_round_trips_through_the_real_bounded_arrow_frame() {
    let schema = r#"{"type":"record","name":"R","fields":[{"name":"u","type":["long","string"]}]}"#;
    let bytes =
        prisena_avro::test_support::ocf(schema, "null", &[(3, vec![0, 2, 2, 2, b'z', 0, 4])]);
    let session = session_bytes(&bytes);
    let schema = session.schema().unwrap();
    let batches = prisena_avro::read_batches(
        session.source.reader(),
        &session.inspection,
        Default::default(),
        Some(3),
        || Ok(()),
    )
    .unwrap()
    .collect::<Result<Vec<_>, _>>()
    .unwrap();
    let wire = encode_rows_frame(
        schema,
        &batches,
        RowsWindow {
            offset: 0,
            limit: 3,
            total: Some(3),
            scope: &[],
            unavailable: None,
            total_columns: 1,
            annotations: &[],
            notes: &[],
            warnings: &[],
        },
        2 * MIB,
    )
    .unwrap();
    let (header, schema, batches) = prisena_plugin_sdk::tabular_frame::decode_frame(&wire);
    assert_eq!(header["retainedRows"], 3);
    assert!(matches!(
        schema.field(0).data_type(),
        datafusion::arrow::datatypes::DataType::Union(_, _)
    ));
    assert_eq!(batches[0].num_rows(), 3);
    if let Ok(path) = std::env::var("PRISENA_AVRO_PREPARATION_UNION_FRAME") {
        std::fs::write(path, wire).unwrap();
    }
}

#[tokio::test]
async fn fresh_checked_scan_provider_executes_real_sql_and_closes_before_final_witness() {
    let session = Arc::new(session());
    let schema = session.schema().unwrap();
    let starts = Arc::new(AtomicU64::new(0));
    let binding = {
        let session = Arc::clone(&session);
        let starts = Arc::clone(&starts);
        prisena_plugin_sdk::blocking_source::blocking_source_table(
            Arc::clone(&schema),
            1024 * 1024,
            move |batch_size,
                  check|
                  -> datafusion::error::Result<
                prisena_plugin_sdk::blocking_source::BlockingBatches,
            > {
                check()?;
                starts.fetch_add(1, Ordering::Relaxed);
                session
                    .source
                    .ensure_unchanged()
                    .map_err(|f| datafusion::error::DataFusionError::Execution(f.code))?;
                let (budget, _) =
                    query::scan_budget(&session, &session.schema().unwrap(), batch_size);
                let reader = prisena_avro::read_batches(
                    session.source.reader(),
                    &session.inspection,
                    budget,
                    None,
                    move || check().map_err(|e| e.to_string()),
                )
                .map_err(datafusion::error::DataFusionError::Execution)?;
                Ok(Box::new(reader.map(|b| {
                    b.map_err(datafusion::error::DataFusionError::from)
                })))
            },
        )
        .unwrap()
    };
    let context = datafusion::prelude::SessionContext::new();
    context.register_table("data", binding.table).unwrap();
    for _ in 0..2 {
        let batches = context
            .sql("SELECT SUM(id) AS total FROM data WHERE id > 0")
            .await
            .unwrap()
            .collect()
            .await
            .unwrap();
        assert_eq!(
            batches[0]
                .column(0)
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap()
                .value(0),
            6
        );
    }
    assert_eq!(starts.load(Ordering::Relaxed), 2);
    binding.drain.close_and_wait().await.unwrap();
    session.source.ensure_unchanged().unwrap();
}

#[test]
fn production_scan_budget_covers_nullable_value_wrappers_before_memory_admission() {
    let session = session();
    let schema = session.schema().unwrap();
    let (budget, working) = query::scan_budget(&session, &schema, 1024);
    assert!(
        working < 4 * 1024 * 1024,
        "a tiny uncompressed source admits its measured bounds, not full default codec ceilings"
    );
    let batches = prisena_avro::read_batches(
        session.source.reader(),
        &session.inspection,
        budget,
        None,
        || Ok(()),
    )
    .unwrap()
    .collect::<Result<Vec<_>, _>>()
    .unwrap();
    assert_eq!(batches.iter().map(|b| b.num_rows()).sum::<usize>(), 3);
}

#[test]
fn failed_decompression_adds_an_explanation_without_inventing_a_decoded_length() {
    let schema = r#"{"type":"record","name":"R","fields":[{"name":"v","type":"long"}]}"#;
    let bytes = prisena_avro::test_support::ocf(schema, "deflate", &[(1, vec![255])]);
    let session = session_bytes(&bytes);
    let block = &session.inspection.blocks[0];
    let stored = session
        .source
        .read_range(block.offset..block.sync_offset + 16)
        .unwrap()
        .to_vec();
    let page = document::block(
        &session,
        0,
        Some(reads::BlockDetail {
            stored_first: stored,
            decoded: Some(Err("Invalid compressed payload".into())),
        }),
    )
    .unwrap();
    encode_document_page(page.clone()).unwrap();
    let views = page
        .blocks
        .iter()
        .find_map(|block| match block {
            Block::Bytes { views, .. } => Some(views),
            _ => None,
        })
        .unwrap();
    assert_eq!(views.len(), 1);
    assert!(page.blocks.iter().any(
        |block| matches!(block,Block::Warnings{scope:Some(scope),..} if scope=="Block detail")
    ));
}

#[test]
fn header_binary_values_and_control_keys_remain_real_bounded_representations() {
    use prisena_avro::test_support::{SYNC, encode_bytes, encode_long};
    let schema = r#"{"type":"record","name":"R","fields":[{"name":"v","type":"long"}]}"#;
    let mut bytes = b"Obj\x01".to_vec();
    encode_long(3, &mut bytes);
    for (key, value) in [
        (b"avro.schema".as_slice(), schema.as_bytes()),
        (b"avro.codec".as_slice(), b"null".as_slice()),
        (b"extra\0key".as_slice(), [255, 0].as_slice()),
    ] {
        encode_bytes(key, &mut bytes);
        encode_bytes(value, &mut bytes);
    }
    encode_long(0, &mut bytes);
    bytes.extend(SYNC);
    let session = session_bytes(&bytes);
    let page = document::header(&session, 0).unwrap();
    encode_document_page(page.clone()).unwrap();
    let Block::Table { rows, .. } = &page.blocks[2] else {
        panic!("metadata table")
    };
    assert!(
        matches!(&rows[2][2],prisena_model::document::Value::Text{value,..} if value=="hex ff00")
    );
    assert_eq!(session.inspection.metadata[2].key, "extra\0key");
}

#[test]
fn original_unicode_schema_windows_reconstruct_exact_source_bytes() {
    let schema=json!({"type":"record","name":"R","doc":"💾".repeat(10_000),"fields":[{"name":"v","type":"long"}]}).to_string();
    let session = session_bytes(&prisena_avro::test_support::ocf(&schema, "null", &[]));
    let mut offset = 0u32;
    let mut reconstructed = String::new();
    loop {
        let page = document::schema_json(&session, offset).unwrap();
        encode_document_page(page.clone()).unwrap();
        assert_eq!(page.id, format!("schema-json-{offset}"));
        let Block::Code { text, .. } = &page.blocks[1] else {
            panic!("source JSON")
        };
        reconstructed.push_str(text);
        let next = page.actions.iter().find_map(|value| match value {
            prisena_model::document::Value::Link {
                target: prisena_model::document::LinkTarget::DeferredPage { page },
                ..
            } => page.load.request["jsonOffset"]
                .as_u64()
                .filter(|&next| next > u64::from(offset)),
            _ => None,
        });
        match next {
            Some(next) => offset = next as u32,
            None => break,
        }
    }
    assert_eq!(reconstructed, schema);
}

#[test]
fn json_links_load_unique_canonical_pages_with_matching_descriptors() {
    let schema =
        json!({"type":"record","name":"R","doc":"💾".repeat(10_000),"fields":[]}).to_string();
    let session = session_bytes(&prisena_avro::test_support::ocf(&schema, "null", &[]));
    let overview = document::open(&session, &overview(&session));
    let root = document::schema(&session, 0).unwrap();
    let mut pages = std::collections::HashSet::new();
    for action in &root.actions {
        let prisena_model::document::Value::Link {
            target: prisena_model::document::LinkTarget::DeferredPage { page: descriptor },
            ..
        } = action
        else {
            panic!("JSON page link")
        };
        assert!(!overview.pages.iter().any(|p| p.id == descriptor.id));
        assert_eq!(descriptor.load.request["section"], "writerJson");
        let offset = descriptor.load.request["jsonOffset"].as_u64().unwrap() as u32;
        let page = document::schema_json(&session, offset).unwrap();
        assert_eq!(page.id, descriptor.id);
        assert_eq!(page.title, descriptor.title);
        assert_eq!(page.breadcrumbs, descriptor.breadcrumbs);
        pages.insert(page.id);
        assert!(document::schema_json(&session, offset + 4).is_err());
        for action in page.actions {
            let prisena_model::document::Value::Link {
                target: prisena_model::document::LinkTarget::DeferredPage { page: descriptor },
                ..
            } = action
            else {
                panic!("JSON page link")
            };
            let offset = descriptor.load.request["jsonOffset"].as_u64().unwrap() as u32;
            let linked = document::schema_json(&session, offset).unwrap();
            assert_eq!(linked.id, descriptor.id);
            assert_eq!(linked.title, descriptor.title);
            encode_document_page(linked).unwrap();
        }
    }
    assert_eq!(pages.len(), 1);
}

#[test]
fn block_directory_and_outline_page_the_same_actual_population() {
    let schema = r#"{"type":"record","name":"R","fields":[{"name":"v","type":"long"}]}"#;
    let blocks = (0..205).map(|_| (1, vec![2])).collect::<Vec<_>>();
    let session = session_bytes(&prisena_avro::test_support::ocf(schema, "null", &blocks));
    for (offset, rows) in [(0, 100), (100, 100), (200, 5)] {
        let page = document::blocks(&session, offset).unwrap();
        encode_document_page(page.clone()).unwrap();
        let Block::Table {
            rows: listed,
            total,
            ..
        } = &page.blocks[1]
        else {
            panic!("block directory")
        };
        assert_eq!(listed.len(), rows);
        assert_eq!(*total, Some(205));
        let (nodes, more) = document::block_outline(&session, offset).unwrap();
        assert_eq!(nodes.len(), rows);
        assert_eq!(more.is_some(), offset < 200);
    }
    encode_open_document(
        overview(&session),
        document::open(&session, &overview(&session)),
    )
    .unwrap();
    assert!(document::blocks(&session, 205).is_err());
}
