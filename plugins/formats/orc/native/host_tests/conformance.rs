use datafusion::arrow::array::Int64Array;
use prisena_format_plugin_contract::{OperationClassV1, OperationDeclarationV1};
use prisena_model::document::{Block, DocumentBytesWindowV1, DocumentRowsHeaderV1, Value};
use prisena_plugin_harness::decode_frame;
use serde_json::json;

#[cfg(feature = "query")]
use crate::host_query_tests::plugin_test_support::{COUNT_DATA_SQL, query_count, query_value};
use crate::host_query_tests::plugin_test_support::{
    CaseContext, Driver, HostedPlugin, case, fixture, outline, page, read, rows,
};

pub(crate) fn driver() -> Driver {
    use OperationClassV1::{LiveRead, RetainedProjection};
    Driver {
        source: "orc-inspection-v1.orc",
        rows: 4,
        open: "orc.open.v1",
        open_request: json!({}),
        query_tables: &[],
        cases: vec![
            case("orc.schema.v1", RetainedProjection, json!({}), orc_schema),
            case("orc.stripes.v1", RetainedProjection, json!({}), orc_stripes),
            case(
                "orc.columns.v1",
                RetainedProjection,
                json!({"stripe":0,"column":1}),
                orc_columns,
            ),
            case(
                "orc.streams.v1",
                RetainedProjection,
                json!({"stripe":0,"stream":0}),
                orc_streams,
            ),
            case(
                "orc.stream-bytes.v1",
                LiveRead,
                json!({"request":{"stripe":0,"stream":0},"window":0}),
                orc_bytes,
            ),
            case(
                "orc.stream-detail.v1",
                LiveRead,
                json!({"stripe":0,"stream":0}),
                orc_index_detail,
            ),
            case(
                "orc.preview.v1",
                LiveRead,
                json!({"request":{},"offset":1,"limit":2}),
                orc_rows,
            ),
            #[cfg(feature = "query")]
            case(
                "orc.query.v1",
                OperationClassV1::EngineExecution,
                COUNT_DATA_SQL,
                orc_query,
            ),
        ],
    }
}

fn orc_schema(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    case: CaseContext<'_>,
) {
    let schema = page(hosted, session, operation, case.request.json(), "schema");
    assert!(schema.blocks.iter().any(|block| matches!(block,
        Block::TreeTable { rows, .. } if !rows.is_empty())));
}

fn orc_stripes(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    case: CaseContext<'_>,
) {
    let inventory = page(hosted, session, operation, case.request.json(), "stripes");
    assert!(inventory.blocks.iter().any(|block| matches!(block,
        Block::Table { rows, .. } if rows.len() == 2)));
    outline(
        hosted,
        session,
        operation,
        json!({"outline":true}),
        "stripe-0",
    );
    let stripe = page(hosted, session, operation, json!({"stripe":0}), "stripe-0");
    assert!(
        stripe
            .blocks
            .iter()
            .any(|block| matches!(block, Block::Table { rows, .. } if !rows.is_empty()))
    );
}

fn orc_columns(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    case: CaseContext<'_>,
) {
    let column = page(
        hosted,
        session,
        operation,
        case.request.json(),
        "column-0-1",
    );
    assert!(
        column
            .blocks
            .iter()
            .any(|block| matches!(block, Block::Table { rows, .. } if rows.len() == 1))
    );
}

fn orc_streams(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    case: CaseContext<'_>,
) {
    let stream = page(
        hosted,
        session,
        operation,
        case.request.json(),
        "stream-0-0",
    );
    assert!(
        stream
            .blocks
            .iter()
            .any(|block| matches!(block, Block::Bytes { views, .. }
        if views.len() == 1 && views[0].length == 3 && views[0].file_offset == Some(3)))
    );
}

fn orc_bytes(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    case: CaseContext<'_>,
) {
    read(hosted, session, operation, case.request.json(), |bytes| {
        let window: DocumentBytesWindowV1 = serde_json::from_slice(bytes).unwrap();
        window.validate().unwrap();
        assert_eq!(
            (window.window, window.length, window.hex.as_str()),
            (0, 3, "fe0204")
        );
    });
}

fn orc_index_detail(
    hosted: &HostedPlugin,
    _: &str,
    operation: &OperationDeclarationV1,
    case: CaseContext<'_>,
) {
    // The basic four-row fixture stays unchanged. Index evidence gets its own
    // complete, reproducibly generated source and Session.
    let (session, _) = hosted
        .open_file("orc.open.v1", &fixture("orc-index-v1.orc"), b"{}")
        .unwrap();
    let summary = page(
        hosted,
        &session,
        operation,
        case.request.json(),
        "stream-0-0",
    );
    assert!(summary.detail.is_none(), "a completed detail never loops");
    assert!(summary.blocks.iter().any(|block| matches!(block,
        Block::KeyValues { rows, .. } if rows.iter().any(|row|
            row.label == "Decoded entries" && matches!(row.value, Value::Number { value:2.0, .. })
        )
    )));
    let entries = page(
        hosted,
        &session,
        operation,
        json!({"stripe":0,"stream":0,"view":"entries"}),
        "stream-0-0-entries",
    );
    assert!(entries.blocks.iter().any(|block| matches!(block,
        Block::Table { rows, total:Some(2), .. } if rows.len() == 2
    )));
    let positions = page(
        hosted,
        &session,
        operation,
        json!({"stripe":0,"stream":0,"view":"positions","entry":1}),
        "stream-0-0-positions-1",
    );
    let rows = positions
        .blocks
        .iter()
        .find_map(|block| match block {
            Block::Table { rows, .. } => Some(rows),
            _ => None,
        })
        .unwrap();
    assert!(matches!(&rows[0][1], Value::Text { value, .. } if value == "0"));
    assert!(matches!(&rows[1][1], Value::Text { value, .. } if value == "1"));
    for (stream, view, expected) in [(1, "words", "0000000000000081"), (2, "utf8", "81")] {
        let bitmap = page(
            hosted,
            &session,
            operation,
            json!({"stripe":0,"stream":stream,"view":view,"entry":0}),
            &format!("stream-0-{stream}-{view}-0"),
        );
        let rows = bitmap
            .blocks
            .iter()
            .find_map(|block| match block {
                Block::Table { rows, .. } => Some(rows),
                _ => None,
            })
            .unwrap();
        let cell = serde_json::to_value(&rows[0][1]).unwrap();
        assert_eq!(cell["value"], expected);
        assert!(matches!(rows[0][2], Value::Number { value: 2.0, .. }));
    }
}

fn orc_rows(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    case: CaseContext<'_>,
) {
    read(hosted, session, operation, case.request.json(), |bytes| {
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
            (1, 2, Some(4), 2)
        );
        assert_eq!(schema.field(0).name(), "id");
        assert_eq!(rows(&batches), 2);
        let ids = batches
            .iter()
            .flat_map(|batch| {
                batch
                    .column(0)
                    .as_any()
                    .downcast_ref::<Int64Array>()
                    .unwrap()
                    .values()
                    .iter()
                    .copied()
            })
            .collect::<Vec<_>>();
        assert_eq!(ids, [2, 3], "Preview crosses the Stripe boundary");
    });
}

#[cfg(feature = "query")]
fn orc_query(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    case: CaseContext<'_>,
) {
    query_count(hosted, session, operation, case);
    assert_eq!(
        query_value(
            hosted,
            session,
            operation,
            "SELECT SUM(id) AS n FROM data",
            &["data"]
        ),
        10
    );
    assert_eq!(
        query_value(
            hosted,
            session,
            operation,
            "SELECT SUM(a.id + b.id) AS n FROM data a JOIN data b ON a.id = b.id",
            &["data"]
        ),
        20
    );
}
