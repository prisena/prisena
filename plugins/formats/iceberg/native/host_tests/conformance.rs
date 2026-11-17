//! Semantic operation fixtures for the compiled Iceberg catalog.

use prisena_format_plugin_contract::{OperationClassV1, OperationDeclarationV1};
use prisena_model::document::{Block, Value};
use serde_json::json;

use super::document::complete_capture::ordinary_rows::ordinary_conformance;
use crate::host_query_tests::plugin_test_support::{Driver, HostedPlugin, case, fixture, page};

pub(super) fn driver() -> Driver {
    use OperationClassV1::{LiveRead, RetainedProjection};
    Driver {
        source: "iceberg-json-v2",
        rows: 0, // This declaration is metadata-only, with no admitted rows.
        open: "iceberg.open.v1",
        query_tables: &[],
        cases: vec![
            case("iceberg.schema.v1", RetainedProjection, iceberg_projection),
            case(
                "iceberg.snapshots.v1",
                RetainedProjection,
                iceberg_projection,
            ),
            case("iceberg.history.v1", RetainedProjection, iceberg_projection),
            case(
                "iceberg.metadata.v1",
                RetainedProjection,
                iceberg_projection,
            ),
            case("iceberg.raw.v1", RetainedProjection, iceberg_raw),
            case("iceberg.preview.v1", LiveRead, iceberg_ordinary_rows),
            case("iceberg.physical.v1", LiveRead, iceberg_ordinary_rows),
            #[cfg(feature = "query")]
            case(
                "iceberg.query.v1",
                OperationClassV1::EngineExecution,
                iceberg_ordinary_rows,
            ),
        ],
    }
}

fn iceberg_projection(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    _: &Driver,
) {
    let (expected, total) = match operation.function_id.as_str() {
        "iceberg.schema" => ("schemas", 1),
        "iceberg.snapshots" => ("snapshots", 1),
        "iceberg.history" => ("snapshot-log", 2),
        "iceberg.metadata" => ("properties", 2),
        other => panic!("unexpected Iceberg projection {other}"),
    };
    let result = page(hosted, session, operation, json!({}), expected);
    assert!(result.blocks.iter().any(|block| matches!(block, Block::Table { total: Some(n), rows, .. } if *n == total && rows.len() == total as usize)));
    if operation.function_id == "iceberg.history" {
        let metadata = page(
            hosted,
            session,
            operation,
            json!({"section":"metadataLog"}),
            "metadata-log",
        );
        assert!(metadata.blocks.iter().any(|block| matches!(block, Block::Table { rows, .. } if rows.iter().any(|row| row.iter().any(|cell| match cell { Value::Text { value, .. } => serde_json::from_str::<serde_json::Value>(value).ok().is_some_and(|value| value["metadata-file"] == "file:///unopened/old.metadata.json"), _ => false })))));
    }
}

fn iceberg_raw(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    _: &Driver,
) {
    let result = page(hosted, session, operation, json!({}), "raw-0");
    assert!(result.blocks.iter().any(|block| matches!(block, Block::Code { text, .. } if text.as_bytes() == std::fs::read(fixture("iceberg-json-v2").join("metadata/00001.metadata.json")).unwrap())));
}

fn iceberg_ordinary_rows(
    hosted: &HostedPlugin,
    _: &str,
    operation: &OperationDeclarationV1,
    _: &Driver,
) {
    ordinary_conformance(hosted, &operation.function_id);
}
