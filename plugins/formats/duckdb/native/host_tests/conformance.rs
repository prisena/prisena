use datafusion::arrow::array::Int64Array;
use prisena_format_plugin_contract::{OperationClassV1, OperationDeclarationV1};
use prisena_model::document::{Block, DocumentPageResultV1, Page, Value};
use prisena_plugin_harness::decode_frame;
use serde_json::json;

#[cfg(feature = "query")]
use crate::host_query_tests::plugin_test_support::query_value;
use crate::host_query_tests::plugin_test_support::{Driver, HostedPlugin, case, page, read, rows};

pub(crate) fn driver() -> Driver {
    use OperationClassV1::{LiveRead, RetainedProjection};
    Driver {
        source: "duckdb-metadata-small.duckdb",
        rows: 3, // Known fixture rows; Open still publishes no whole-table row count.
        open: "duckdb.open.v1",
        query_tables: &[],
        cases: vec![
            case("duckdb.catalog.v1", RetainedProjection, duckdb_catalog),
            case("duckdb.preview.v1", LiveRead, duckdb_rows),
            #[cfg(feature = "query")]
            case(
                "duckdb.query.v1",
                OperationClassV1::EngineExecution,
                duckdb_query,
            ),
        ],
    }
}

fn duckdb_catalog(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    _: &Driver,
) {
    fn rows(page: &Page, expected: u64) -> &[Vec<Value>] {
        let Block::Table { rows, total, .. } = &page.blocks[0] else {
            panic!("the retained catalog must expose its real native declarations");
        };
        assert_eq!(*total, Some(expected));
        assert_eq!(rows.len(), expected as usize);
        rows
    }
    fn code(value: &Value) -> &str {
        let Value::Code { value, .. } = value else {
            panic!("native identifiers must remain complete Code values");
        };
        value
    }
    let schemas = page(
        hosted,
        session,
        operation,
        json!({"section":"schemas"}),
        "schemas",
    );
    let mut names = rows(&schemas, 2)
        .iter()
        .map(|row| code(&row[1]))
        .collect::<Vec<_>>();
    names.sort_unstable();
    assert_eq!(names, ["main", "模式\"catalog"]);

    let tables = page(
        hosted,
        session,
        operation,
        json!({"section":"tables"}),
        "tables",
    );
    let rows = rows(&tables, 4);
    let mut identifiers = rows
        .iter()
        .map(|row| (code(&row[1]), code(&row[2])))
        .collect::<Vec<_>>();
    identifiers.sort_unstable();
    assert_eq!(
        identifiers,
        [
            ("main", "parent"),
            ("main", "parent_view"),
            ("main", "子\"δ"),
            ("模式\"catalog", "data"),
        ]
    );
    assert_eq!(
        rows.iter()
            .filter(|row| row[3] == Value::text("View"))
            .count(),
        1
    );
    assert!(
        rows.iter()
            .all(|row| matches!(row[5], Value::Absent { .. }))
    );
}

fn duckdb_rows(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    _: &Driver,
) {
    use prisena_model::document::DocumentRowsHeaderV1;

    // Use the ordinal actually captured in this Session, not a filename or
    // guessed ordinal that could accidentally exercise a different table.
    let catalog: DocumentPageResultV1 = serde_json::from_value(hosted.project(
        "duckdb.catalog.v1",
        session,
        br#"{"section":"tables"}"#,
    ))
    .unwrap();
    catalog.validate().unwrap();
    let Block::Table {
        rows: relations, ..
    } = &catalog.page.blocks[0]
    else {
        panic!("the actual catalog must expose admitted relations");
    };
    let parent = relations
        .iter()
        .find(|row| {
            matches!(&row[1], Value::Code { value, .. } if value == "main")
                && matches!(&row[2], Value::Code { value, .. } if value == "parent")
        })
        .unwrap();
    let Value::Link {
        target: prisena_model::document::LinkTarget::DeferredPage { page },
        ..
    } = &parent[0]
    else {
        panic!("the retained relation must carry its real deferred-page request");
    };
    let table = page.load.request["table"].as_u64().unwrap();
    read(
        hosted,
        session,
        operation,
        json!({"request":{"table":table},"offset":1,"limit":2}),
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
                (1, 2, None, 2)
            );
            assert_eq!(rows(&batches), 2);
            assert_eq!(schema.field(0).name(), "a");
            let values = batches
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
            assert_eq!(values, [2, 3]);
        },
    );
}

#[cfg(feature = "query")]
fn duckdb_query(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    driver: &Driver,
) {
    // All three independently registered native tables take part in the
    // shared DataFusion execution, including quoted Unicode identifiers.
    let sql = r#"SELECT COUNT(*) AS n FROM "main"."parent" AS p
JOIN "main"."子""δ" AS c ON p."a"=c."a" AND p."b"=c."b"
JOIN "模式""catalog"."data" AS d ON c."id"=d."id""#;
    assert_eq!(
        query_value(
            hosted,
            session,
            operation,
            sql,
            &[
                r#""main"."parent""#,
                r#""main"."子""δ""#,
                r#""模式""catalog"."data""#
            ]
        ),
        driver.rows
    );
}
