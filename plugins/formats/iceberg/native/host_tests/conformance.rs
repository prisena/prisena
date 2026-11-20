//! Semantic operation fixtures for the compiled Iceberg catalog.

use prisena_format_plugin_contract::{OperationClassV1, OperationDeclarationV1};
use prisena_model::document::{Block, Value};
use serde_json::json;

use super::document::complete_capture::ordinary_rows::{
    ordinary_conformance, ordinary_conformance_fixture, ordinary_footer_request,
};
use crate::host_query_tests::plugin_test_support::{
    CaseContext, Driver, FixtureRequest, HostedPlugin, case, fixture, page,
};

pub(super) fn driver() -> Driver {
    use OperationClassV1::{LiveRead, RetainedProjection};
    Driver {
        source: "iceberg-json-v2",
        rows: 0, // This declaration is metadata-only, with no admitted rows.
        open: "iceberg.open.v1",
        open_request: json!({}),
        exceptions: &[],
        query_tables: &[],
        cases: vec![
            case(
                "iceberg.schema.v1",
                RetainedProjection,
                json!({}),
                iceberg_projection,
            ),
            case(
                "iceberg.snapshots.v1",
                RetainedProjection,
                json!({}),
                iceberg_projection,
            ),
            case(
                "iceberg.history.v1",
                RetainedProjection,
                json!({}),
                iceberg_projection,
            ),
            case(
                "iceberg.metadata.v1",
                RetainedProjection,
                json!({}),
                iceberg_projection,
            ),
            case("iceberg.raw.v1", RetainedProjection, json!({}), iceberg_raw),
            case(
                "iceberg.preview.v1",
                LiveRead,
                json!({"request":{},"offset":0,"limit":100}),
                ordinary_conformance,
            )
            .with_table_fixture(ordinary_conformance_fixture)
            .with_parquet_revision_member("data/part-0.parquet")
            .with_expected_rows(514),
            case(
                "iceberg.physical.v1",
                LiveRead,
                FixtureRequest::SessionJson(ordinary_footer_request),
                ordinary_conformance,
            )
            .with_table_fixture(ordinary_conformance_fixture)
            .with_parquet_revision_member("data/part-0.parquet"),
            #[cfg(feature = "query")]
            case(
                "iceberg.query.v1",
                OperationClassV1::EngineExecution,
                "SELECT COUNT(*) AS n, SUM(id) AS total_id, COUNT(region) AS nonnull FROM data",
                ordinary_conformance,
            )
            .with_table_fixture(ordinary_conformance_fixture)
            .with_parquet_revision_member("data/part-0.parquet"),
        ],
    }
}

fn iceberg_projection(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    case: CaseContext<'_>,
) {
    let (expected, total) = match operation.function_id.as_str() {
        "iceberg.schema" => ("schemas", 1),
        "iceberg.snapshots" => ("snapshots", 1),
        "iceberg.history" => ("snapshot-log", 2),
        "iceberg.metadata" => ("properties", 2),
        other => panic!("unexpected Iceberg projection {other}"),
    };
    let result = page(hosted, session, operation, case.request.json(), expected);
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
    case: CaseContext<'_>,
) {
    let result = page(hosted, session, operation, case.request.json(), "raw-0");
    assert!(result.blocks.iter().any(|block| matches!(block, Block::Code { text, .. } if text.as_bytes() == std::fs::read(fixture("iceberg-json-v2").join("metadata/00001.metadata.json")).unwrap())));
}
