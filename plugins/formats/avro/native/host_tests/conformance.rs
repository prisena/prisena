use prisena_format_plugin_contract::{OperationClassV1, OperationDeclarationV1};
use prisena_model::document::{Block, DocumentRowsHeaderV1};
use prisena_plugin_harness::decode_frame;
use serde_json::json;

use crate::host_query_tests::plugin_test_support::{
    Driver, HostedPlugin, case, fixture, outline, page, read,
};
#[cfg(feature = "query")]
use crate::host_query_tests::plugin_test_support::{claim, query_count, query_value};

use super::document::{assert_block_views, assert_rich_rows};

pub(crate) fn driver() -> Driver {
    use OperationClassV1::{LiveRead, RetainedProjection};
    Driver {
        source: "avro-demo-v1.avro",
        rows: 3,
        open: "avro.open.v1",
        query_tables: &[],
        cases: vec![
            case("avro.schema.v1", RetainedProjection, avro_schema),
            case("avro.blocks.v1", RetainedProjection, avro_blocks),
            case("avro.block-bytes.v1", LiveRead, avro_bytes),
            case("avro.preview.v1", LiveRead, avro_rows),
            #[cfg(feature = "query")]
            case(
                "avro.query.v1",
                OperationClassV1::EngineExecution,
                avro_query,
            ),
        ],
    }
}

fn avro_schema(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    _: &Driver,
) {
    for (request, expected) in [
        (json!({}), "schema"),
        (json!({"section":"header"}), "header"),
        (json!({"section":"writerJson"}), "schema-json-0"),
    ] {
        let page = page(hosted, session, operation, request, expected);
        assert!(!page.blocks.is_empty());
    }
}

fn avro_blocks(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    _: &Driver,
) {
    let inventory = page(hosted, session, operation, json!({}), "blocks");
    assert!(inventory.blocks.iter().any(|block| matches!(block,
        Block::Table { rows, total:Some(2), .. } if rows.len()==2
    )));
    for block in [0, 1] {
        let detail = page(
            hosted,
            session,
            operation,
            json!({"block":block}),
            &format!("block-{block}"),
        );
        assert!(detail.detail.is_some());
    }
    outline(
        hosted,
        session,
        operation,
        json!({"outline":true}),
        "block-0",
    );
}

fn avro_bytes(hosted: &HostedPlugin, session: &str, _: &OperationDeclarationV1, driver: &Driver) {
    assert_block_views(
        hosted,
        session,
        &std::fs::read(fixture(driver.source)).unwrap(),
    );
}

fn avro_rows(hosted: &HostedPlugin, session: &str, operation: &OperationDeclarationV1, _: &Driver) {
    read(
        hosted,
        session,
        operation,
        json!({"request":{},"offset":1,"limit":2}),
        |bytes| {
            let (header, schema, batches) = decode_frame(bytes);
            let header: DocumentRowsHeaderV1 = serde_json::from_value(header).unwrap();
            header.validate().unwrap();
            assert_eq!(
                (
                    header.offset,
                    header.limit,
                    header.total,
                    header.retained_rows
                ),
                (1, 2, Some(3), 2)
            );
            assert_eq!(schema.fields().len(), 15);
            assert_rich_rows(&batches, &[2, 3]);
        },
    );
}

#[cfg(feature = "query")]
fn avro_query(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    driver: &Driver,
) {
    query_count(hosted, session, operation, driver);
    for (sql, expected) in [
        ("SELECT SUM(id) AS n FROM data", 6),
        ("SELECT SUM(nested.n) AS n FROM data", -6),
        (
            "SELECT SUM(a.id + b.id) AS n FROM data a JOIN data b ON a.id = b.id",
            12,
        ),
    ] {
        assert_eq!(
            query_value(hosted, session, operation, sql, &["data"]),
            expected
        );
    }
    let job = hosted.submit_function_query(
        &operation.function_id,
        session,
        "SELECT * FROM data ORDER BY id",
    );
    claim(hosted, &job, |result| {
        let (_, _, batches) = decode_frame(&result.private_result);
        assert_rich_rows(&batches, &[1, 2, 3]);
    });
}
