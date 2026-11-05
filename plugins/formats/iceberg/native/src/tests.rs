use super::*;
use prisena_model::document::{Block, Value};
use serde_json::json;
use std::convert::Infallible;

fn inspection() -> IcebergInspection {
    prisena_iceberg::inspect(
        include_bytes!("../../../../../test-data/iceberg-json-v2/metadata/00001.metadata.json"),
        || Ok::<_, Infallible>(()),
    )
    .unwrap()
}

fn inspect_nested_vendor_number(lexeme: &str) -> (Vec<u8>, IcebergInspection) {
    // Keep the counterexample lexical: constructing it with json! would round
    // the overflowing integer before the real bounded leaf ever receives it.
    let prefix = r#"{"format-version":1,"schema":{"type":"struct","fields":[{"id":1,"name":"id","required":true,"type":"long"}],"vendor":{"nested":[{"n":"#;
    let suffix = r#"}]}},"partition-spec":[],"current-snapshot-id":-1}"#;
    let bytes = format!("{prefix}{lexeme}{suffix}").into_bytes();
    let inspection = prisena_iceberg::inspect(&bytes, || Ok::<_, Infallible>(())).unwrap();
    (bytes, inspection)
}

fn decoded_schema_projection(inspection: &IcebergInspection) -> prisena_model::document::Page {
    let payload =
        encode_document_page(document::section(inspection, document::Section::Schemas, 0).unwrap())
            .unwrap();
    let reply: prisena_model::document::DocumentPageResultV1 =
        serde_json::from_slice(&payload).unwrap();
    reply.validate().unwrap();
    reply.page
}

fn assert_exact_raw_projection(bytes: &[u8]) {
    let payload = encode_document_page(document::raw(bytes, 0).unwrap()).unwrap();
    let reply: prisena_model::document::DocumentPageResultV1 =
        serde_json::from_slice(&payload).unwrap();
    reply.validate().unwrap();
    let text = reply
        .page
        .blocks
        .iter()
        .find_map(|block| match block {
            Block::Code { text, .. } => Some(text),
            _ => None,
        })
        .unwrap();
    assert_eq!(text.as_bytes(), bytes);
}

#[test]
fn nested_floating_numbers_refuse_the_whole_parsed_declaration_and_keep_exact_source() {
    use prisena_model::document::LinkTarget;
    for lexeme in ["18446744073709551617", "1.25", "1e3"] {
        let (bytes, inspection) = inspect_nested_vendor_number(lexeme);
        let page = decoded_schema_projection(&inspection);
        let (rows, columns) = page
            .blocks
            .iter()
            .find_map(|block| match block {
                Block::Table { rows, columns, .. } => Some((rows, columns)),
                _ => None,
            })
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert!(
            matches!(&rows[0][1], Value::Absent { reason } if reason.contains("exact numeric projection unavailable") && reason.contains("captured JSON")),
            "{lexeme} cannot be presented as an exact parsed declaration: {:?}",
            rows[0][1]
        );
        assert_eq!(columns[1].label, "Parsed JSON projection");
        assert!(page.blocks.iter().any(|block| match block {
            Block::KeyValues { rows, .. } => rows.iter().any(|row| {
                matches!(&row.value, Value::Link { target: LinkTarget::DeferredPage { page }, .. } if page.load.function_id == "iceberg.raw")
            }),
            _ => false,
        }));
        assert_exact_raw_projection(&bytes);
    }
}

#[test]
fn exact_signed_and_unsigned_integer_declarations_remain_available() {
    for lexeme in ["18446744073709551615", "-9223372036854775808"] {
        let (bytes, inspection) = inspect_nested_vendor_number(lexeme);
        let page = decoded_schema_projection(&inspection);
        let rows = page
            .blocks
            .iter()
            .find_map(|block| match block {
                Block::Table { rows, .. } => Some(rows),
                _ => None,
            })
            .unwrap();
        assert!(
            matches!(&rows[0][1], Value::Text { value, .. } if value.contains(lexeme)),
            "{lexeme} is an exact integer declaration"
        );
        assert_exact_raw_projection(&bytes);
    }
}

#[test]
fn open_requests_cannot_select_paths_snapshots_versions_or_ambient_sources() {
    assert!(request::<OpenRequest>(b"{}", "open").is_ok());
    for bytes in [
        b"[]".as_slice(),
        b"null",
        b"{\"path\":\"/tmp/table\"}",
        b"{\"metadata\":\"metadata/a.json\"}",
        b"{\"snapshotId\":1}",
        b"{\"latest\":true}",
        b"{} {}",
    ] {
        assert_eq!(
            request::<OpenRequest>(bytes, "open").err().unwrap().code,
            "privateSchemaMismatch"
        );
    }
    for bytes in [
        b"{\"offset\":-1}".as_slice(),
        b"{\"offset\":4294967296}",
        b"{\"section\":\"files\"}",
        b"{\"path\":\"s3://outside\"}",
    ] {
        assert!(projection_request::route(bytes, "iceberg.metadata", "projection").is_err());
    }
}

#[test]
fn original_cancellation_deadline_and_payment_causes_survive_mapping() {
    let cause = failure("originalDeadline", "original native cause");
    assert_eq!(
        leaf_failure(IcebergError::Interrupted(cause.clone())),
        cause
    );
    assert_eq!(
        leaf_failure(IcebergError::Json(prisena_iceberg::JsonError::Interrupted(
            cause.clone()
        ))),
        cause
    );
    assert_eq!(
        publication_failure(CoveredSessionError::Admission(cause.clone())),
        cause
    );
    assert_eq!(
        publication_failure(CoveredSessionError::Capture(CaptureFailure::Canceled)),
        AdapterFailure::canceled()
    );
    assert_eq!(
        leaf_failure(IcebergError::Allowance).code,
        "icebergBudgetExceeded"
    );
    assert_eq!(
        leaf_failure(IcebergError::Invalid("snapshot ID conflict")).code,
        "icebergInvalidMetadata"
    );
    assert_eq!(
        leaf_failure(IcebergError::Unsupported("v3")).code,
        "icebergUnsupported"
    );
}

#[test]
fn landing_document_and_all_projection_pages_validate_without_rows_or_fabricated_file_facts() {
    let i = inspection();
    let overview = DocumentOverviewV1 {
        session_id: "session-test".into(),
        source_name: "fixture".into(),
        source_path: "/fixture".into(),
        source_revision: "frozen-real-witness".into(),
        file_size: None,
        modified_at: None,
        warnings: vec![WARNING.into()],
        query_columns: Vec::new(),
        query_tables: Vec::new(),
        query_catalog: None,
    };
    let document = document::open(
        &i,
        &overview,
        std::path::Path::new("metadata/00001.metadata.json"),
    );
    let mut glyphs = prisena_plugin_sdk::document_support::drawn::Glyphs::default();
    glyphs.outline(&document.outline);
    for page in &document.pages {
        glyphs.page(page);
    }
    encode_open_document(overview.clone(), document).unwrap();
    assert!(overview.file_size.is_none());
    assert!(overview.query_tables.is_empty());
    for section in [
        document::Section::Properties,
        document::Section::Schemas,
        document::Section::Snapshots,
        document::Section::SnapshotLog,
        document::Section::MetadataLog,
        document::Section::Refs,
        document::Section::PartitionSpecs,
        document::Section::SortOrders,
    ] {
        let page = document::section(&i, section, 0).unwrap();
        glyphs.page(&page);
        encode_document_page(page).unwrap();
        assert!(document::section(&i, section, u32::MAX).is_err());
    }
    let raw = document::raw(
        include_bytes!("../../../../../test-data/iceberg-json-v2/metadata/00001.metadata.json"),
        0,
    )
    .unwrap();
    glyphs.page(&raw);
    encode_document_page(raw).unwrap();
    assert!(glyphs.assert_resolved(crate::MANIFEST.levels) > 0);
    let snapshots = document::section(&i, document::Section::Snapshots, 0).unwrap();
    assert!(snapshots.blocks.iter().any(|b| matches!(b, Block::Table { rows, .. } if rows.iter().any(|r| r.iter().any(|v| matches!(v, Value::Text { value, .. } if value.contains("9007199254740993")))))));
}

#[test]
fn paged_properties_preserve_long_control_and_large_integer_evidence_in_captured_source() {
    let mut value: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../../../../test-data/iceberg-json-v2/metadata/00001.metadata.json"
    ))
    .unwrap();
    value["properties"] = serde_json::Value::Object(
        (0..70)
            .map(|n| (format!("p{n:03}"), json!("value")))
            .collect(),
    );
    value["properties"]["p000"] = json!("a".repeat(5000));
    value["properties"]["p001"] = json!("control\0exact");
    let bytes = serde_json::to_vec(&value).unwrap();
    let i = prisena_iceberg::inspect(&bytes, || Ok::<_, Infallible>(())).unwrap();
    for offset in [0, 32, 64] {
        let page = document::section(&i, document::Section::Properties, offset).unwrap();
        assert_eq!(
            page.id, "properties",
            "table paging must retain the requested page identity"
        );
        assert!(
            page.blocks.iter().any(
                |b| matches!(b, Block::Table { rows, total: Some(70), .. } if rows.len() <= 32)
            )
        );
        encode_document_page(page).unwrap();
    }
    let first = document::section(&i, document::Section::Properties, 0).unwrap();
    assert!(
        first
            .blocks
            .iter()
            .any(|b| matches!(b,Block::Table {rows,..} if matches!(rows[0][1],Value::Absent {..})))
    );
    let mut captured = String::new();
    let mut offset = 0u32;
    loop {
        let page = document::raw(&bytes, offset).unwrap();
        encode_document_page(page.clone()).unwrap();
        let chunk = page
            .blocks
            .iter()
            .find_map(|b| match b {
                Block::Code { text, .. } => Some(text),
                _ => None,
            })
            .unwrap();
        captured.push_str(chunk);
        offset += chunk.len() as u32;
        if offset as usize == bytes.len() {
            break;
        }
    }
    assert_eq!(captured.as_bytes(), bytes);
}

// Construct exact literal UTF-8 source bytes. json! serialization would hide
// the original control-character counterexample behind escape spellings.
fn literal_control_metadata(value: &str) -> Vec<u8> {
    let mut bytes = br#"{"format-version":1,"schema":{"type":"struct","fields":[{"id":1,"name":"id","required":true,"type":"long"}]},"partition-spec":[],"current-snapshot-id":-1,"vendor":""#.to_vec();
    bytes.extend_from_slice(value.as_bytes());
    bytes.extend_from_slice(br#""}"#);
    bytes
}

fn admit_literal_control_metadata(bytes: &[u8]) {
    let inspection = prisena_iceberg::inspect(bytes, || Ok::<_, Infallible>(())).unwrap();
    assert_eq!(inspection.stats().input_bytes, bytes.len());
}

struct DecodedRawControlWindow {
    end: usize,
    hex: bool,
    code_bytes: usize,
    recovered: Vec<u8>,
}

fn decoded_raw_control_window(bytes: &[u8], start: usize) -> DecodedRawControlWindow {
    use prisena_model::document::LinkTarget;

    let payload = encode_document_page(document::raw(bytes, start as u32).unwrap()).unwrap();
    let reply: prisena_model::document::DocumentPageResultV1 =
        serde_json::from_slice(&payload).unwrap();
    reply.validate().unwrap();
    assert_eq!(reply.page.id, format!("raw-{start}"));
    let navigation = reply
        .page
        .blocks
        .iter()
        .find_map(|block| match block {
            Block::KeyValues { rows, .. } => Some(rows),
            _ => None,
        })
        .unwrap();
    let number = |label: &str| {
        let row = navigation.iter().find(|row| row.label == label).unwrap();
        let Value::Number { value, .. } = &row.value else {
            panic!("expected bounded byte offset: {row:?}");
        };
        assert!((0.0..=bytes.len() as f64).contains(value) && value.fract() == 0.0);
        *value as usize
    };
    assert_eq!(number("Window start byte"), start);
    let end = number("Window end byte");
    assert!(end > start && end <= bytes.len());
    assert_eq!(
        navigation
            .iter()
            .find(|row| row.label == "Total captured bytes")
            .unwrap()
            .value,
        Value::bytes(bytes.len() as u64)
    );
    let next = navigation
        .iter()
        .find(|row| row.label == "Next captured window");
    if end < bytes.len() {
        let Value::Link {
            target: LinkTarget::DeferredPage { page },
            ..
        } = &next.unwrap().value
        else {
            panic!("next window must retain a deferred Raw operation");
        };
        assert_eq!(page.load.function_id, "iceberg.raw");
        assert_eq!(page.load.request, json!({"offset":end}));
    } else {
        assert!(next.is_none());
    }
    let (title, language, text) = reply
        .page
        .blocks
        .iter()
        .find_map(|block| match block {
            Block::Code {
                title,
                language,
                text,
                ..
            } => Some((title.as_deref(), language.as_str(), text)),
            _ => None,
        })
        .unwrap();
    let (hex, recovered) = match (title, language) {
        (Some("Captured bytes (hex)"), "text") => {
            assert_eq!(text.len() % 2, 0);
            assert!(
                text.bytes()
                    .all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f'))
            );
            let recovered = text
                .as_bytes()
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
                .collect::<Vec<_>>();
            (true, recovered)
        }
        (Some("Original JSON bytes decoded as UTF-8"), "json") => (false, text.as_bytes().to_vec()),
        other => panic!("Raw representation must be explicitly identified: {other:?}"),
    };
    assert_eq!(recovered.len(), end - start);
    assert_eq!(recovered.as_slice(), &bytes[start..end]);
    DecodedRawControlWindow {
        end,
        hex,
        code_bytes: text.len(),
        recovered,
    }
}

#[test]
fn raw_literal_del_and_c1_controls_have_valid_explicit_hex_evidence() {
    for scalar in 0x7f..=0x9f {
        let value = format!("before{}after", char::from_u32(scalar).unwrap());
        let bytes = literal_control_metadata(&value);
        // Establish that the real bounded parser admits these literal bytes
        // before asking the production Raw renderer/encoder to handle them.
        admit_literal_control_metadata(&bytes);
        let window = decoded_raw_control_window(&bytes, 0);
        assert!(
            window.hex,
            "literal U+{scalar:04X} requires labelled hexadecimal"
        );
        assert_eq!(window.end, bytes.len());
        assert_eq!(window.recovered, bytes);
    }
}

#[test]
fn raw_hex_evidence_at_full_source_window_fits_the_exact_code_byte_limit() {
    let mut bytes = literal_control_metadata("\u{007f}");
    // Valid trailing JSON whitespace fills a source window without exceeding
    // the leaf's independent per-string encoded-byte ceiling.
    bytes.resize(8192, b' ');
    admit_literal_control_metadata(&bytes);
    let window = decoded_raw_control_window(&bytes, 0);
    assert!(window.hex);
    assert_eq!(window.end, 8192);
    assert_eq!(window.code_bytes, prisena_model::document::MAX_CODE_BYTES);
    assert_eq!(window.recovered, bytes);
}

#[test]
fn raw_mixed_windows_keep_multibyte_c1_boundary_offsets_and_every_original_byte() {
    let prefix_bytes = literal_control_metadata("").len() - 2;
    let value = format!("{}\u{0085}tail", "a".repeat(8191 - prefix_bytes));
    let mut bytes = literal_control_metadata(&value);
    assert_eq!(&bytes[8191..8193], "\u{0085}".as_bytes());
    bytes.resize(2 * 8192 + 97, b' ');
    admit_literal_control_metadata(&bytes);
    let mut start = 0;
    let mut recovered = Vec::new();
    for (expected_end, expected_hex) in [(8191, false), (16383, true), (16481, false)] {
        let window = decoded_raw_control_window(&bytes, start);
        assert_eq!(window.end, expected_end);
        assert_eq!(window.hex, expected_hex);
        recovered.extend_from_slice(&window.recovered);
        start = window.end;
    }
    assert_eq!(start, bytes.len());
    assert_eq!(recovered, bytes);
}

#[test]
fn raw_normal_json_and_allowed_whitespace_keep_the_existing_utf8_representation() {
    let canonical =
        include_bytes!("../../../../../test-data/iceberg-json-v2/metadata/00001.metadata.json");
    let mut whitespace = b"\n\r\t".to_vec();
    whitespace.extend_from_slice(canonical);
    whitespace.extend_from_slice(b"\n\r\t");
    for bytes in [
        canonical.to_vec(),
        whitespace,
        literal_control_metadata("\\n\\r\\t"),
    ] {
        admit_literal_control_metadata(&bytes);
        let window = decoded_raw_control_window(&bytes, 0);
        assert!(!window.hex);
        assert_eq!(window.end, bytes.len());
        assert_eq!(window.code_bytes, bytes.len());
        assert_eq!(window.recovered, bytes);
    }
}

#[test]
fn raw_windows_keep_utf8_boundaries_and_original_bytes() {
    let bytes = format!("{{\"x\":\"{}\"}}", "中".repeat(3000)).into_bytes();
    assert!(document::raw(&bytes, 8).is_err());
    let first = document::raw(&bytes, 0).unwrap();
    let chunk = first
        .blocks
        .iter()
        .find_map(|b| match b {
            Block::Code { text, .. } => Some(text),
            _ => None,
        })
        .unwrap();
    assert!(
        std::str::from_utf8(&bytes)
            .unwrap()
            .is_char_boundary(chunk.len())
    );
    let last = document::raw(&bytes, chunk.len() as u32).unwrap();
    let tail = last
        .blocks
        .iter()
        .find_map(|b| match b {
            Block::Code { text, .. } => Some(text),
            _ => None,
        })
        .unwrap();
    assert_eq!(format!("{chunk}{tail}").as_bytes(), bytes);
    assert!(document::raw(&bytes, bytes.len() as u32).is_err());
}

#[test]
fn absent_declarations_are_unknown_and_explicit_empty_arrays_are_zero_retained_declarations() {
    let mut value = json!({"format-version":1,"schema":{"type":"struct","fields":[{"id":1,"name":"id","required":true,"type":"long"}]},"partition-spec":[],"current-snapshot-id":null});
    let absent = prisena_iceberg::inspect(&serde_json::to_vec(&value).unwrap(), || {
        Ok::<_, Infallible>(())
    })
    .unwrap();
    let page = document::section(&absent, document::Section::Snapshots, 0).unwrap();
    assert!(
        !page
            .blocks
            .iter()
            .any(|block| matches!(block, Block::Table { .. }))
    );
    assert!(
        serde_json::to_string(&page)
            .unwrap()
            .contains("not declared")
    );
    encode_document_page(page).unwrap();
    assert!(document::section(&absent, document::Section::Snapshots, 1).is_err());

    value["snapshots"] = json!([]);
    let empty = prisena_iceberg::inspect(&serde_json::to_vec(&value).unwrap(), || {
        Ok::<_, Infallible>(())
    })
    .unwrap();
    let page = document::section(&empty, document::Section::Snapshots, 0).unwrap();
    assert!(page.blocks.iter().any(
        |block| matches!(block, Block::Table { rows, total: Some(0), .. } if rows.is_empty())
    ));
    encode_document_page(page).unwrap();
}

#[test]
fn declarations_keep_one_readonly_query_preview_route_and_no_generate() {
    assert!(MANIFEST.functions.iter().any(|f| f.id == "iceberg.query"
        && f.class == prisena_format_plugin_contract::OperationClassV1::EngineExecution));
    assert!(MANIFEST.functions.iter().any(|f| f.id == "iceberg.preview"
        && f.class == prisena_format_plugin_contract::OperationClassV1::LiveRead));
    assert!(
        MANIFEST
            .functions
            .iter()
            .all(|f| f.class != prisena_format_plugin_contract::OperationClassV1::Generation)
    );
    assert_eq!(MANIFEST.recognition.directory_markers[0].path, "metadata");
    assert!(document::open_working_quote(4096, 4096, 256).unwrap() < WORKING_CEILING);
    assert!(document::open_working_quote(usize::MAX, 0, 0).is_err());
}

#[test]
fn json_compatibility_route_explicitly_refuses_complete_without_selecting_a_session() {
    let adapter = IcebergAdapter::new(Arc::new(SessionAdmission::default()));
    let projection = |bytes: &[u8]| RetainedProjectionRequest {
        hdfs_session: None,
        native_base: None,
        operation_key: "iceberg.metadata.v1".into(),
        session_id: "no-installed-session".into(),
        private_request: bytes.to_vec(),
        memory: None,
    };
    let complete = projection(b"{\"completeSection\":\"snapshots\",\"offset\":0}");
    let error = adapter.metadata(complete).err().unwrap();
    assert_eq!(error.code, "icebergUnsupported");
    assert_eq!(error.subject, "iceberg-metadata");
    // The existing legacy path still reaches its Session lookup; this test
    // installs no source, Complete context, account or synthetic Session.
    let legacy = adapter.metadata(projection(b"{}")).err().unwrap();
    assert_ne!(legacy.code, "icebergUnsupported");
    assert_ne!(legacy.code, "privateSchemaMismatch");
    let wrong_function = adapter
        .schema(projection(
            b"{\"completeSection\":\"snapshots\",\"offset\":0}",
        ))
        .err()
        .unwrap();
    assert_eq!(wrong_function.code, "invalidRequest");
}
