//! Semantic operation fixtures for the compiled Delta catalog.

use std::path::Path;
use std::time::{Duration, Instant};

use datafusion::arrow::array::Int64Array;
use prisena_format_plugin_contract::{OperationClassV1, OperationDeclarationV1};
use prisena_model::document::{Block, OpenDocumentResultV1, Value};
use prisena_plugin_harness::decode_frame;
use serde_json::json;

use super::fixtures::{FIXTURE_NAME, Source, open_table};
use super::{ordinary_fixture, row_source_tests};
#[cfg(feature = "query")]
use crate::host_query_tests::plugin_test_support::rows;
use crate::host_query_tests::plugin_test_support::{
    CaseContext, Driver, FixtureRequest, HostedPlugin, ResolvedJson, case, outline, page, read,
};

pub(super) fn driver() -> Driver {
    use OperationClassV1::{LiveRead, RetainedProjection};
    Driver {
        source: FIXTURE_NAME,
        rows: 0, // Metadata-only: this is not an admitted logical row total.
        open: "delta.open.v1",
        open_request: json!({}),
        query_tables: &[],
        cases: vec![
            case(
                "delta.actions.v1",
                RetainedProjection,
                json!({}),
                delta_actions,
            ),
            case("delta.cdf.v1", RetainedProjection, json!({}), delta_cdf),
            case(
                "delta.schema.v1",
                RetainedProjection,
                json!({}),
                delta_schema,
            ),
            case(
                "delta.history.v1",
                RetainedProjection,
                json!({}),
                delta_history,
            ),
            case("delta.files.v1", RetainedProjection, json!({}), delta_files),
            case(
                "delta.metadata.v1",
                RetainedProjection,
                json!({}),
                delta_metadata,
            ),
            case(
                "delta.raw.v1",
                RetainedProjection,
                json!({"section":"schema"}),
                delta_raw,
            ),
            case(
                "delta.checkpoint.v1",
                RetainedProjection,
                json!({}),
                delta_checkpoint,
            ),
            case(
                "delta.bytes.v1",
                RetainedProjection,
                json!({"request":{"subject":"checkpoint","member":0},"window":1}),
                delta_checkpoint_bytes,
            ),
            case(
                "delta.state.v1",
                RetainedProjection,
                json!({"section":"tombstones"}),
                delta_state,
            ),
            case(
                "delta.value.v1",
                RetainedProjection,
                json!({"subject":"metadata","entry":0}),
                delta_value,
            ),
            case(
                "delta.physical.v1",
                LiveRead,
                FixtureRequest::SessionJson(delta_footer_request),
                delta_held_footer,
            ),
            case(
                "delta.preview.v1",
                LiveRead,
                json!({"request":{},"offset":1,"limit":3}),
                delta_ordinary_rows,
            ),
            #[cfg(feature = "query")]
            case(
                "delta.query.v1",
                OperationClassV1::EngineExecution,
                "SELECT COUNT(*) AS n, SUM(id) AS total_id FROM data",
                delta_ordinary_rows,
            ),
        ],
    }
}

fn write_ordinary_conformance(root: &Path) {
    ordinary_fixture::fixture(root, "normal");
}

fn ordinary_source_descriptors(root: &Path) -> usize {
    row_source_tests::source_descriptor_count::<64>(root)
}

fn delta_ordinary_rows(
    hosted: &HostedPlugin,
    _: &str,
    operation: &OperationDeclarationV1,
    case: CaseContext<'_>,
) {
    use datafusion::arrow::array::StringArray;

    // Existing metadata fixture intentionally refuses rows. Reuse the exact
    // ordinary-success writer fixture through a fresh real Open on this Host.
    let source = Source::new();
    let root = source.root.join("ordinary-conformance");
    write_ordinary_conformance(&root);
    let root = root.canonicalize().unwrap();
    let request = format!("conformance-{}", operation.function_id.replace('.', "-"));
    let (session, bytes) = open_table(hosted, &root, &request, b"{}").unwrap();
    let open: OpenDocumentResultV1 = serde_json::from_slice(&bytes).unwrap();
    open.validate().unwrap();
    assert_eq!(open.overview.source_path, root.display().to_string());
    assert_eq!(
        open.overview.query_columns,
        ["id", "label", "payload", "enabled", "narrow", "region"]
    );
    match operation.function_id.as_str() {
        "delta.preview" => {
            let frame = hosted
                .live_read(&operation.operation_key, &session, case.request.json())
                .unwrap();
            let (header, schema, batches) = decode_frame(&frame);
            assert_eq!(header["schemaVersion"], "prisena-document-rows-v1");
            assert_eq!(header["offset"], 1);
            assert_eq!(header["retainedRows"], 3);
            assert!(header["total"].is_null());
            assert_eq!(schema.fields().len(), 6);
            let ids = batches
                .iter()
                .flat_map(|b| {
                    let ids = b.column(0).as_any().downcast_ref::<Int64Array>().unwrap();
                    (0..b.num_rows()).map(|n| ids.value(n)).collect::<Vec<_>>()
                })
                .collect::<Vec<_>>();
            assert_eq!(ids, [1, 2, 3]);
            for batch in &batches {
                let region = batch
                    .column(5)
                    .as_any()
                    .downcast_ref::<StringArray>()
                    .unwrap();
                for row in 0..batch.num_rows() {
                    assert_eq!(region.value(row), "east");
                }
            }
        }
        #[cfg(feature = "query")]
        "delta.query" => {
            let result =
                hosted.claim_function_query(&operation.function_id, &session, case.request.sql());
            let (header, _, batches) = decode_frame(&result.frame);
            assert_eq!(header["tables"], json!(["data"]));
            assert_eq!(rows(&batches), 1);
            let a = batches[0]
                .column(0)
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap();
            let b = batches[0]
                .column(1)
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap();
            assert_eq!((a.value(0), b.value(0)), (601, 180300));
            assert_eq!(result.plan_phases().len(), 4);
        }
        other => panic!("unexpected ordinary Delta conformance {other}"),
    }
    assert!(
        hosted
            .workbench
            .release_session_reference(&session, prisena_core::SessionReferenceKind::File)
            .unwrap()
    );
    let deadline = Instant::now() + Duration::from_secs(5);
    while ordinary_source_descriptors(&root) != 0 && Instant::now() < deadline {
        std::thread::yield_now();
    }
    assert_eq!(ordinary_source_descriptors(&root), 0);
    assert!(hosted.connection.is_live());
}
fn delta_footer_request(_: &HostedPlugin, _: &str, open: &OpenDocumentResultV1) -> ResolvedJson {
    json!({"activeFile":0,"section":"file","offset":0,
        "rowGroup":null,"revision":open.overview.source_revision})
    .into()
}

fn delta_held_footer(
    hosted: &HostedPlugin,
    _: &str,
    operation: &OperationDeclarationV1,
    case: CaseContext<'_>,
) {
    // The original metadata fixture intentionally does not hold a row member.
    // Reuse the same real ordinary writer, not a new source or provider facade.
    let source = Source::new();
    let root = source.root.join("held-footer-conformance");
    write_ordinary_conformance(&root);
    let root = root.canonicalize().unwrap();
    let (session, bytes) =
        open_table(hosted, &root, "conformance-delta-held-footer", b"{}").unwrap();
    let open: OpenDocumentResultV1 = serde_json::from_slice(&bytes).unwrap();
    open.validate().unwrap();
    // Admitted rows are the landing page's first read and its Rows block.
    let landing = &open.document.pages[0];
    assert!(
        landing
            .actions
            .first()
            .is_some_and(|action| matches!(action,
        Value::Link { label, .. } if label == "Preview data"))
    );
    assert!(
        landing
            .blocks
            .iter()
            .any(|block| matches!(block, Block::Rows { .. }))
    );
    let result = page(
        hosted,
        &session,
        operation,
        case.request
            .resolve_json(hosted, &session, &open, operation)
            .body,
        "delta-held-data-0-file-rg-4294967295-col-4294967295-window-0",
    );
    let value = |label: &str| {
        result
            .blocks
            .iter()
            .find_map(|block| {
                if let Block::KeyValues { rows, .. } = block {
                    rows.iter()
                        .find(|row| row.label == label)
                        .map(|row| &row.value)
                } else {
                    None
                }
            })
            .unwrap()
    };
    assert_eq!(value("Rows"), &Value::count(601));
    assert!(matches!(value("Row Groups"), Value::Link { label, .. } if label == "10"));
    assert!(matches!(value("Statistics"), Value::Absent { .. }));
    assert!(matches!(value("Metadata bytes read"), Value::Bytes { value, .. } if *value > 0));
    assert_eq!(value("Data bytes read"), &Value::bytes(0));
    assert!(
        hosted
            .workbench
            .release_session_reference(&session, prisena_core::SessionReferenceKind::File,)
            .unwrap()
    );
    let deadline = Instant::now() + Duration::from_secs(5);
    while ordinary_source_descriptors(&root) != 0 && Instant::now() < deadline {
        std::thread::yield_now();
    }
    assert_eq!(ordinary_source_descriptors(&root), 0);
    assert!(hosted.connection.is_live());
}
fn delta_actions(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    case: CaseContext<'_>,
) {
    let actions = page(hosted, session, operation, case.request.json(), "actions");
    assert!(
        matches!(&actions.blocks[1],Block::Table{total:Some(8),rows,..}if rows.len()==8&&rows[0][0]==Value::text("0")&&rows[0][1]==Value::count(0)&&rows[0][2]==Value::text("protocol"))
    );
}
fn delta_cdf(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    case: CaseContext<'_>,
) {
    let cdf = page(hosted, session, operation, case.request.json(), "cdf");
    // Its declarations are the Properties Tool's, after its figures (D26).
    let rows = cdf
        .blocks
        .iter()
        .filter_map(|b| match b {
            Block::KeyValues { rows, .. } => Some(rows),
            _ => None,
        })
        .flatten()
        .collect::<Vec<_>>();
    assert!(
        rows.iter()
            .any(|r| r.label == "Current CDF configuration" && r.value == Value::text("Disabled"))
    );
    assert!(rows.iter().any(
        |r| r.label == "Readable CDF version range" && matches!(&r.value, Value::Absent { .. })
    ));
    assert!(matches!(&cdf.blocks[2],Block::Table{total:Some(0),rows,..}if rows.is_empty()));
}
fn delta_schema(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    case: CaseContext<'_>,
) {
    let schema = page(hosted, session, operation, case.request.json(), "schema");
    assert!(
        matches!(schema.blocks.iter().find(|b| matches!(b, Block::TreeTable { .. })).unwrap(), Block::TreeTable { total: Some(4), rows, .. }
        if rows.iter().any(|row| row.cells[0] == Value::text("score"))
            && rows.iter().all(|row| row.id != "field-0"))
    );
}
fn delta_history(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    case: CaseContext<'_>,
) {
    let history = page(hosted, session, operation, case.request.json(), "history");
    let Some(Block::Table { total, rows, .. }) = history
        .blocks
        .iter()
        .find(|block| matches!(block, Block::Table { .. }))
    else {
        panic!()
    };
    assert_eq!(*total, Some(2));
    assert_eq!(rows[0][2], Value::timestamp("2025-01-01T00:00:00.000Z"));
    assert_eq!(rows[1][2], Value::absent("not declared"));
    assert_eq!(rows[1][3], Value::text("MERGE"));
}
fn delta_files(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    case: CaseContext<'_>,
) {
    let inventory = page(hosted, session, operation, case.request.json(), "files");
    assert!(
        matches!(inventory.blocks.iter().find(|b| matches!(b, Block::Table { .. })).unwrap(), Block::Table { total: Some(1), rows, .. }
        if rows[0][1] == Value::text("region=west/part-00001.parquet")
        && rows[0][4] == Value::count(3))
    );
    let file = page(hosted, session, operation, json!({"file":0}), "file-0");
    assert!(file.detail.is_none()); // Retained detail needs no live read.
    assert!(
        file.blocks
            .iter()
            .any(|block| matches!(block, Block::KeyValues { rows, .. }
        if rows.iter().any(|row| row.label == "Declared physical records" && row.value == Value::count(3))))
    );
    outline(
        hosted,
        session,
        operation,
        json!({"outline":true}),
        "file-0",
    );
}
fn delta_metadata(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    case: CaseContext<'_>,
) {
    let metadata = page(hosted, session, operation, case.request.json(), "metadata");
    assert!(
        metadata
            .blocks
            .iter()
            .any(|block| matches!(block, Block::Table { rows, .. }
        if rows.iter().any(|row| row.contains(&Value::text("fixture.longValue")))))
    );
    // The omitted long cell retains an operation linking the original JSON,
    // rather than becoming an empty or fabricated short value.
    assert!(!metadata.actions.is_empty());
}
fn delta_raw(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    case: CaseContext<'_>,
) {
    for (request, expected) in [
        (case.request.json(), "raw-schema-current-0"),
        (json!({"section":"log", "version":0}), "raw-log-0-0"),
        (json!({"section":"log", "version":1}), "raw-log-1-0"),
        (json!({"section":"stats", "file":0}), "raw-stats-0-0"),
    ] {
        let raw = page(hosted, session, operation, request, expected);
        assert!(
            raw.blocks
                .iter()
                .any(|block| matches!(block, Block::Code { text, .. } if !text.is_empty()))
        );
    }
}

fn delta_checkpoint(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    case: CaseContext<'_>,
) {
    let base = page(
        hosted,
        session,
        operation,
        case.request.json(),
        "checkpoint",
    );
    assert!(base.blocks.iter().any(|block| matches!(block,
        Block::KeyValues { rows, .. }
        if rows.iter().any(|row| row.value == Value::absent("complete JSON history selected"))
    )));
}

fn delta_checkpoint_bytes(
    hosted: &HostedPlugin,
    _: &str,
    operation: &OperationDeclarationV1,
    case: CaseContext<'_>,
) {
    use prisena_model::document::{BYTE_WINDOW_BYTES, DocumentBytesWindowV1};

    // The other conformance cases deliberately retain the complete JSON
    // fixture. This read needs real captured checkpoint bytes.
    let source = Source::checkpoint();
    let (session, _) = source.open(hosted);
    let original = std::fs::read(source.root.join(
        "_delta_log/00000000000000000008.checkpoint.11111111-2222-4333-8444-555555555555.json",
    ))
    .unwrap();
    let start = BYTE_WINDOW_BYTES as usize;
    assert!(original.len() > start);
    read(hosted, &session, operation, case.request.json(), |bytes| {
        let result: DocumentBytesWindowV1 = serde_json::from_slice(bytes).unwrap();
        result.validate().unwrap();
        assert_eq!(
            result,
            DocumentBytesWindowV1::new(
                1,
                original.len() as u64,
                &original[start..original.len().min(start * 2)]
            )
        );
    });
}

fn delta_state(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    case: CaseContext<'_>,
) {
    let state = page(
        hosted,
        session,
        operation,
        case.request.json(),
        "tombstones",
    );
    assert!(
        matches!(state.blocks.iter().find(|b| matches!(b, Block::Table { .. })).unwrap(), Block::Table { total: Some(1), rows, .. }
        if rows[0][1] == Value::text("region=east/part-00000.parquet"))
    );
}

fn delta_value(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    case: CaseContext<'_>,
) {
    let value = page(
        hosted,
        session,
        operation,
        case.request.json(),
        "value-metadata-0-value-0",
    );
    assert!(value.blocks.iter().any(|block| matches!(block,
        Block::Code { text, .. } if text == "false"
    )));
}
