use std::fs::File;
use std::io::{Cursor, Write as _};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use prisena_format_plugin_contract::grpc_wire::{OwnerKind, OwnerReference};
use prisena_format_worker_runtime::AdapterReadPolicy;
use prisena_model::document::{
    Block, DocumentBytesWindowV1, DocumentOverviewV1, DocumentPageResultV1, OpenDocumentResultV1,
    Value,
};
use prisena_orc::OrcField;
use prisena_plugin_sdk::document_support::drawn::Glyphs;
use prisena_plugin_sdk::document_support::encode_document_page;
use prisena_plugin_sdk::plugin::PluginSessions;
use serde_json::json;

use super::*;

static NEXT: AtomicU64 = AtomicU64::new(1);

fn scratch(bytes: &[u8]) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "prisena-orc-plugin-{}-{}.orc",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::write(&path, bytes).unwrap();
    path
}

fn session() -> OrcSession {
    let bytes = prisena_orc::test_fixture_bytes().unwrap();
    let OrcReadCapture {
        inspection,
        binding,
    } = prisena_orc::inspect_for_rows(
        &mut Cursor::new(&bytes),
        bytes.len() as u64,
        &OrcOpenBudget::default(),
        &mut || Ok(()),
    )
    .unwrap();
    let path = scratch(&bytes);
    let source = LocalSource::for_tests(File::open(&path).unwrap(), &path);
    std::fs::remove_file(&path).unwrap();
    OrcSession {
        source_reference: "source-1".into(),
        source,
        inspection,
        binding,
    }
}

fn overview(session: &OrcSession) -> DocumentOverviewV1 {
    DocumentOverviewV1 {
        session_id: "session-1".into(),
        source_name: "demo.orc".into(),
        source_path: "/tmp/demo.orc".into(),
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
    adapter: &OrcAdapter,
    function: &str,
    request: serde_json::Value,
) -> Result<AdapterResult, AdapterFailure> {
    let request = RetainedProjectionRequest {
        memory: None,
        operation_key: format!("orc.{function}.v1"),
        session_id: "session-1".into(),
        private_request: serde_json::to_vec(&request).unwrap(),
    };
    match function {
        "schema" => adapter.schema(request),
        "stripes" => adapter.stripes(request),
        "columns" => adapter.columns(request),
        "streams" => adapter.streams(request),
        _ => unreachable!(),
    }
}

#[test]
fn every_document_page_is_valid_and_every_drawn_name_resolves() {
    let session = session();
    let overview = overview(&session);
    let document = document::open(&session, &overview);
    let encoded = encode_open_document(overview, document.clone()).unwrap();
    let decoded: OpenDocumentResultV1 = serde_json::from_slice(&encoded).unwrap();
    decoded.validate().unwrap();
    assert_eq!(decoded.document.pages.len(), 3);
    assert!(decoded.overview.query_tables.is_empty());
    let mut glyphs = Glyphs::default();
    glyphs.outline(&document.outline);
    for page in &document.pages {
        glyphs.page(page);
    }
    let pages = [
        document::schema(&session, 0).unwrap(),
        document::stripes(&session, 0).unwrap(),
        document::stripe(&session, 0, 0).unwrap(),
        document::column(
            &session,
            &ColumnRequest {
                stripe: 0,
                column: 1,
                offset: 0,
            },
        )
        .unwrap(),
        document::stream(
            &session,
            &StreamRequest {
                stripe: 0,
                stream: 0,
            },
        )
        .unwrap(),
    ];
    for page in pages {
        let wire = encode_document_page(page.clone()).unwrap();
        let decoded: DocumentPageResultV1 = serde_json::from_slice(&wire).unwrap();
        decoded.validate().unwrap();
        assert!(wire.len() < 2 * 1024 * 1024);
        glyphs.page(&page);
    }
    assert!(glyphs.assert_resolved(MANIFEST.levels) > 20);
    assert_eq!(session.inspection.total_rows, 4);
}

#[test]
fn empty_files_streamless_columns_and_zero_length_streams_are_honest_documents() {
    let mut session = session();
    let root = document::column(
        &session,
        &ColumnRequest {
            stripe: 0,
            column: 0,
            offset: 0,
        },
    )
    .unwrap();
    encode_document_page(root.clone()).unwrap();
    let Block::KeyValues { rows, layout, .. } = &root.blocks[1] else {
        panic!("empty parts")
    };
    assert!(layout.is_none());
    assert!(matches!(rows[0].value, Value::Absent { .. }));
    session.inspection.stripes[0].streams[0].length = 0;
    encode_document_page(
        document::stream(
            &session,
            &StreamRequest {
                stripe: 0,
                stream: 0,
            },
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(
        session
            .stream_window(
                &StreamRequest {
                    stripe: 0,
                    stream: 0
                },
                0
            )
            .unwrap_err()
            .code,
        "invalidByteWindow"
    );
    session.inspection.stripes.clear();
    session.inspection.total_rows = 0;
    let overview = overview(&session);
    encode_open_document(overview.clone(), document::open(&session, &overview)).unwrap();
    encode_document_page(document::stripes(&session, 0).unwrap()).unwrap();
    let (nodes, more) = document::stripe_outline(&session, 0).unwrap();
    assert!(nodes.is_empty() && more.is_none());
}

#[test]
fn schema_windows_repeat_real_ancestors_and_keep_large_text_bounded() {
    let mut session = session();
    let count = 205u32;
    session.inspection.schema = std::iter::once(OrcField {
        id: 0,
        parent: None,
        name: "$root".into(),
        path: "$root".into(),
        kind: "STRUCT".into(),
        children: (1..count).collect(),
    })
    .chain((1..count).map(|id| OrcField {
        id,
        parent: Some(0),
        name: "x".repeat(8_192),
        path: "x".repeat(8_192),
        kind: "LONG".into(),
        children: Vec::new(),
    }))
    .collect();
    for (offset, expected, more) in [(0, 100, true), (100, 101, true), (200, 6, false)] {
        let page = document::schema(&session, offset).unwrap();
        let encoded = encode_document_page(page.clone()).unwrap();
        assert!(encoded.len() < 1536 * 1024);
        let Block::TreeTable {
            rows, more: next, ..
        } = &page.blocks[1]
        else {
            panic!("schema tree")
        };
        assert_eq!(rows.len(), expected);
        assert_eq!(rows[0].id, "type-0");
        assert_eq!(next.is_some(), more);
        for row in rows.iter().skip(1) {
            assert_eq!(row.parent_id.as_deref(), Some("type-0"));
        }
    }
    assert!(document::schema(&session, count).is_err());
}

#[test]
fn a_schema_window_keeps_deep_ancestry_and_escapes_only_its_display() {
    let mut session = session();
    session.inspection.schema = (0..232u32)
        .map(|id| OrcField {
            id,
            parent: (id > 0).then_some(if id <= 30 { id.saturating_sub(1) } else { 30 }),
            name: "name\0with\\control".into(),
            path: "deep\0path\\leaf".into(),
            kind: "STRUCT".into(),
            children: if id < 30 {
                vec![id + 1]
            } else if id == 30 {
                (31..232).collect()
            } else {
                Vec::new()
            },
        })
        .collect();
    let original = session.inspection.schema[100].name.clone();
    let page = document::schema(&session, 100).unwrap();
    encode_document_page(page.clone()).unwrap();
    let Block::TreeTable { rows, .. } = &page.blocks[1] else {
        panic!("schema tree")
    };
    assert_eq!(rows.len(), 131);
    assert_eq!(rows[30].depth, 31);
    assert_eq!(rows[31].parent_id.as_deref(), Some("type-30"));
    assert_eq!(session.inspection.schema[100].name, original);
    let Value::Text { value, .. } = &rows[32].cells[0] else {
        panic!("name text")
    };
    assert!(!value.contains('\0'));
    assert!(value.contains("\\0") && value.contains("\\\\"));
}

#[test]
fn long_and_control_bearing_schema_text_keeps_id_routes_and_labels_its_representation() {
    let mut session = session();
    let name = format!("name\0\\{}", "é".repeat(4_096));
    session.inspection.schema[1].name = name.clone();
    session.inspection.schema[1].path = format!("root.{name}");
    let pages = [
        document::schema(&session, 0).unwrap(),
        document::column(
            &session,
            &ColumnRequest {
                stripe: 0,
                column: 1,
                offset: 0,
            },
        )
        .unwrap(),
        document::stream(
            &session,
            &StreamRequest {
                stripe: 0,
                stream: 0,
            },
        )
        .unwrap(),
    ];
    for page in pages {
        assert!(page.title.len() < 32);
        assert!(page.blocks.iter().any(|block| matches!(block, Block::Warnings { scope: Some(scope), .. } if scope == "Source text")));
        let encoded = encode_document_page(page).unwrap();
        assert!(encoded.len() < 2 * 1024 * 1024);
    }
    assert_eq!(session.inspection.schema[1].name, name);
}

#[test]
fn stripe_tables_and_outline_page_the_same_complete_population() {
    let mut session = session();
    let template = session.inspection.stripes[0].clone();
    session.inspection.stripes = (0..205)
        .map(|ordinal| {
            let mut stripe = template.clone();
            stripe.ordinal = ordinal;
            stripe
        })
        .collect();
    let overview = overview(&session);
    let open = document::open(&session, &overview);
    assert!(open.pages[0].blocks.iter().any(|block| matches!(block, Block::Warnings { scope: Some(scope), .. } if scope == "Stripe picture")));
    encode_open_document(overview, open).unwrap();
    let page = document::stripes(&session, 100).unwrap();
    encode_document_page(page.clone()).unwrap();
    let Block::Table {
        rows,
        more,
        previous,
        total,
        offset,
        ..
    } = &page.blocks[1]
    else {
        panic!("stripe directory")
    };
    assert_eq!((rows.len(), *total, *offset), (100, Some(205), Some(100)));
    assert!(more.is_some() && previous.is_some());
    let Value::Link { target, .. } = &rows[0][0] else {
        panic!("stripe link")
    };
    let prisena_model::document::LinkTarget::DeferredPage { page } = target else {
        panic!("deferred Stripe")
    };
    assert_eq!(page.id, "stripe-100");
    assert_eq!(page.load.request, json!({"stripe":100}));
    let (nodes, more) = document::stripe_outline(&session, 200).unwrap();
    assert_eq!(nodes.len(), 5);
    assert!(more.is_none());
    assert_eq!(nodes[0].id, "stripe-200");
    encode_outline_children(nodes, more).unwrap();
    assert!(document::stripes(&session, 205).is_err());
    assert!(document::stripe_outline(&session, u32::MAX).is_err());
}

#[test]
fn retained_requests_are_closed_and_session_release_returns_admission() {
    let adapter = OrcAdapter::new(Arc::new(SessionAdmission::default()));
    let retained_session = session();
    let retained = retained_session.retained_bytes();
    adapter
        .sessions
        .publish(
            "session-1",
            "window-1",
            retained,
            policy(),
            retained_session,
        )
        .unwrap();
    assert!(
        adapter
            .sessions
            .owned("session-1", Some("window-2"), "orc")
            .is_err()
    );
    for (function, request) in [
        ("schema", json!({})),
        ("stripes", json!({})),
        ("stripes", json!({"stripe":0})),
        ("columns", json!({"stripe":0,"column":1})),
        ("streams", json!({"stripe":0,"stream":0})),
    ] {
        let output = projected(&adapter, function, request).unwrap();
        let result: DocumentPageResultV1 = serde_json::from_slice(&output.private_result).unwrap();
        result.validate().unwrap();
    }
    for (function, request) in [
        ("schema", json!({"extra":1})),
        ("stripes", json!({"outline":true,"stripe":0})),
        ("stripes", json!({"stripe":99})),
        ("columns", json!({"stripe":0,"column":99})),
        ("streams", json!({"stripe":0,"stream":99})),
    ] {
        assert!(projected(&adapter, function, request).is_err());
    }
    adapter.release_owner(&OwnerReference {
        kind: OwnerKind::Process as i32,
        window_id: Some("window-1".into()),
        owner_id: None,
    });
    assert!(projected(&adapter, "schema", json!({})).is_err());
    let replacement = session();
    adapter
        .sessions
        .publish(
            "session-1",
            "window-1",
            replacement.retained_bytes(),
            policy(),
            replacement,
        )
        .unwrap();
    adapter.release_session("session-1");
    adapter.release_session("session-1");
    assert!(adapter.sessions.get("session-1", "orc").is_err());
}

#[test]
fn stream_windows_hold_exact_file_ranges_and_reject_outside_windows() {
    let mut session = session();
    let bytes = (0..(BYTE_WINDOW_BYTES * 2 + 9))
        .map(|index| (index % 251) as u8)
        .collect::<Vec<_>>();
    let path = scratch(&bytes);
    session.source = LocalSource::for_tests(File::open(&path).unwrap(), &path);
    let stream = &mut session.inspection.stripes[0].streams[0];
    stream.offset = 7;
    stream.length = BYTE_WINDOW_BYTES * 2 + 1;
    let request = StreamRequest {
        stripe: 0,
        stream: 0,
    };
    for window in 0..3 {
        let wire = session.stream_window(&request, window).unwrap();
        let decoded: DocumentBytesWindowV1 = serde_json::from_slice(&wire).unwrap();
        decoded.validate().unwrap();
        let offset = 7 + (window * BYTE_WINDOW_BYTES) as usize;
        let length = byte_window_length(BYTE_WINDOW_BYTES * 2 + 1, window).unwrap() as usize;
        assert_eq!(
            decoded.hex,
            prisena_model::document::hex_of(&bytes[offset..offset + length])
        );
    }
    for window in [3, u64::MAX] {
        assert_eq!(
            session.stream_window(&request, window).unwrap_err().code,
            "invalidByteWindow"
        );
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn source_replacement_keeps_the_descriptor_and_mutation_fences_live_reads_only() {
    let bytes = prisena_orc::test_fixture_bytes().unwrap();
    let path = scratch(&bytes);
    let mut session = session();
    let original = File::options().read(true).write(true).open(&path).unwrap();
    session.source = LocalSource::for_tests(original.try_clone().unwrap(), &path);
    let replacement = scratch(b"unrelated replacement");
    std::fs::rename(replacement, &path).unwrap();
    let request = StreamRequest {
        stripe: 0,
        stream: 0,
    };
    session.stream_window(&request, 0).unwrap();
    (&original).write_all(b"changed").unwrap();
    original.sync_all().unwrap();
    assert_eq!(
        session.stream_window(&request, 0).unwrap_err().code,
        "sourceChanged"
    );
    encode_document_page(document::schema(&session, 0).unwrap()).unwrap();
    encode_document_page(document::stream(&session, &request).unwrap()).unwrap();
    std::fs::remove_file(path).unwrap();
}

#[test]
fn parser_checkpoint_failures_keep_cancellation_and_deadline_identity() {
    assert_eq!(parser_failure(CANCELED).code, "canceled");
    assert_eq!(parser_failure(DEADLINE).code, "openDeadlineExceeded");
    let failure = parser_failure("ORC Footer extent is outside its containing range");
    assert_eq!(failure.code, "orcInspectionFailed");
    assert!(
        failure
            .diagnostic()
            .unwrap()
            .message
            .contains("Footer extent")
    );
    for bytes in [
        br#"{"path":"/tmp/not-authority.orc"}"#.as_slice(),
        br#"{"openBudget":{"maxSourceBytes":0}}"#,
    ] {
        assert!(decode::<OpenRequest>(bytes, "open").is_err());
    }
    for (message, expected) in [
        (
            "Cannot read ORC metadata: private backend text",
            "The ORC metadata source read failed",
        ),
        (
            "Cannot seek ORC metadata: private backend text",
            "The ORC metadata source seek failed",
        ),
    ] {
        let failure = parser_failure(message);
        assert_eq!(failure.code, "sourceReadFailed");
        assert!(failure.diagnostic().is_none());
        if let Some(detail) = failure.developer_detail() {
            assert_eq!(detail.message(), expected);
        }
    }
}
