use datafusion::arrow::array::{Array, Int64Array, StringArray};
use prisena_format_plugin_contract::{OperationClassV1, OperationDeclarationV1};
use prisena_model::document::{Block, DocumentRowsHeaderV1, Value};
use prisena_plugin_harness::decode_frame;
use serde_json::json;

#[cfg(feature = "query")]
use crate::host_query_tests::plugin_test_support::{COUNT_DATA_SQL, query_count};
use crate::host_query_tests::plugin_test_support::{
    CaseContext, Driver, HostedPlugin, case, page, read, rows,
};

pub(crate) fn driver() -> Driver {
    use OperationClassV1::{LiveRead, RetainedProjection};
    Driver {
        source: "csv-standard-v1.csv",
        rows: 2,
        open: "csv.open.v1",
        open_request: json!({}),
        exceptions: &[],
        query_tables: &[],
        cases: vec![
            case("csv.schema.v1", RetainedProjection, json!({}), csv_schema),
            case(
                "csv.preview.v1",
                LiveRead,
                json!({"request":{},"offset":0,"limit":2}),
                csv_rows,
            ),
            #[cfg(feature = "query")]
            case(
                "csv.query.v1",
                OperationClassV1::EngineExecution,
                COUNT_DATA_SQL,
                query_count,
            ),
        ],
    }
}

fn csv_schema(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    case: CaseContext<'_>,
) {
    let schema = page(hosted, session, operation, case.request.json(), "schema");
    let rows = schema
        .blocks
        .iter()
        .find_map(|block| match block {
            Block::TreeTable { rows, .. } => Some(rows),
            _ => None,
        })
        .unwrap();
    assert_eq!(rows.len(), 3);
    let names = rows
        .iter()
        .map(|row| match &row.cells[0] {
            Value::Text { value, .. } => value.as_str(),
            _ => panic!("column name is text"),
        })
        .collect::<Vec<_>>();
    assert_eq!(names, ["id", "name", "note"]);
}

fn csv_rows(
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
            (0, 2, Some(2), 2)
        );
        assert_eq!(schema.fields().len(), 3);
        assert_eq!(rows(&batches), 2);
        assert_eq!(
            batches[0]
                .column(0)
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap()
                .values(),
            &[1, 2]
        );
        let names = batches[0]
            .column(1)
            .as_any()
            .downcast_ref::<StringArray>()
            .unwrap();
        assert_eq!(names.value(0), "Ada");
        assert!(names.is_null(1));
        let notes = batches[0]
            .column(2)
            .as_any()
            .downcast_ref::<StringArray>()
            .unwrap();
        assert_eq!(notes.value(1), "two\nlines");
    });
}
