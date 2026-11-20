use std::path::PathBuf;

use datafusion::arrow::array::{Array, Float64Array, Int64Array, StringArray};
use prisena_model::document::{Block, DocumentPageResultV1, LinkTarget, OperationRef, Value};
use prisena_plugin_harness::decode_frame;

use crate::host_query_tests::plugin_test_support::{record_document_payloads, rows};

pub(super) fn record() {
    const QUERY: &str = r#"SELECT c."id" AS "编号", p."label", c."note", d."value"
FROM "main"."子""δ" AS c
JOIN "main"."parent" AS p ON c."a" = p."a" AND c."b" = p."b"
LEFT JOIN "模式""catalog"."data" AS d ON c."id" = d."id"
ORDER BY c."id";
"#;
    record_document_payloads(
        "duckdb",
        "duckdb.open.v1",
        "duckdb-metadata-small.duckdb",
        QUERY,
        None, // One statement only, in the existing collect/off profiles.
        |recorder| {
            assert!(
                recorder.describes_function("duckdb.query"),
                "record DuckDB with feature query"
            );
            // This fixed input declares four relations. The generic crawl
            // follows only the first pair of inventory links; visit each
            // actual table Page once, without guessing which is a view.
            let mut views = 0;
            for ordinal in 0..4 {
                let operation = OperationRef::with_request(
                    "duckdb.catalog",
                    serde_json::json!({"section":"table","table":ordinal}),
                );
                recorder.project(&operation);
                let result: DocumentPageResultV1 =
                    serde_json::from_slice(&recorder.recorded_projection(&operation)).unwrap();
                result.validate().unwrap();
                assert_eq!(result.page.id, format!("table-{ordinal}"));
                let view = result.page.blocks.iter().any(|block| match block {
                    Block::KeyValues { rows, .. } => rows.iter().any(|row| {
                        row.label == "Kind"
                            && matches!(&row.value, Value::Text { value, .. } if value == "View")
                    }),
                    _ => false,
                });
                if view {
                    views += 1;
                    assert!(
                        !result
                            .page
                            .blocks
                            .iter()
                            .any(|block| matches!(block, Block::Rows { .. }))
                    );
                    assert!(!result.page.actions.iter().any(|action| matches!(
                        action,
                        Value::Link {
                            target: LinkTarget::Rows { .. },
                            ..
                        }
                    )));
                }
                // Only real eligible Pages expose a Rows block. Repeated
                // navigation is deduplicated by the existing recorder.
                recorder.page(&result.page);
            }
            assert_eq!(views, 1);
            assert_eq!(
                recorder
                    .projections()
                    .iter()
                    .filter(|entry| entry.function_id == "duckdb.catalog"
                        && entry.request["section"] == "table")
                    .count(),
                4
            );
            assert_eq!(recorder.recorded_rows().len(), 3);
            assert!(
                recorder
                    .recorded_rows()
                    .iter()
                    .all(|entry| entry.function_id == "duckdb.preview")
            );
        },
    );
    let directory =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../test-data/mock/documents/duckdb");
    let open: prisena_model::document::OpenDocumentResultV1 =
        serde_json::from_slice(&std::fs::read(directory.join("open.json")).unwrap()).unwrap();
    open.validate().unwrap();
    let hints = open
        .overview
        .query_catalog
        .as_ref()
        .expect("real eligible catalog hints");
    hints.validate().unwrap();
    assert_eq!(hints.tables.len(), 3);
    let expected_tables: std::collections::BTreeSet<_> = [
        ("main".to_owned(), "parent".to_owned()),
        ("main".to_owned(), "子\"δ".to_owned()),
        ("模式\"catalog".to_owned(), "data".to_owned()),
    ]
    .into();
    assert_eq!(
        hints
            .tables
            .iter()
            .map(|table| (table.relation.schema.clone(), table.relation.table.clone()))
            .collect::<std::collections::BTreeSet<_>>(),
        expected_tables
    );
    // Assert the actual retained Query bytes, not a fabricated preview or
    // second statement. The same JOIN ran once per existing metrics mode.
    for file in ["query-run.bin", "query-off-run.bin"] {
        let frame = std::fs::read(directory.join(file)).unwrap();
        let (header, _, batches) = decode_frame(&frame);
        assert_eq!(header["sql"], QUERY);
        assert_eq!(header["targetRevision"], open.overview.source_revision);
        assert_eq!(rows(&batches), 3);
        let actual_tables = header["tables"]
            .as_array()
            .unwrap()
            .iter()
            .map(|value| value.as_str().unwrap().to_owned())
            .collect::<std::collections::BTreeSet<_>>();
        let expected_display: std::collections::BTreeSet<_> = [
            r#""main"."parent""#.to_owned(),
            r#""main"."子""δ""#.to_owned(),
            r#""模式""catalog"."data""#.to_owned(),
        ]
        .into();
        assert_eq!(actual_tables, expected_display);
        let mut actual = std::collections::BTreeMap::new();
        for batch in &batches {
            let ids = batch
                .column_by_name("编号")
                .unwrap()
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap();
            let labels = batch
                .column_by_name("label")
                .unwrap()
                .as_any()
                .downcast_ref::<StringArray>()
                .unwrap();
            let notes = batch
                .column_by_name("note")
                .unwrap()
                .as_any()
                .downcast_ref::<StringArray>()
                .unwrap();
            let values = batch
                .column_by_name("value")
                .unwrap()
                .as_any()
                .downcast_ref::<Float64Array>()
                .unwrap();
            for row in 0..batch.num_rows() {
                assert!(ids.is_valid(row) && labels.is_valid(row) && notes.is_valid(row));
                assert!(
                    actual
                        .insert(
                            ids.value(row),
                            (
                                labels.value(row).to_owned(),
                                notes.value(row).to_owned(),
                                (!values.is_null(row)).then(|| values.value(row).to_bits())
                            )
                        )
                        .is_none()
                );
            }
        }
        let expected: std::collections::BTreeMap<_, _> = [
            (
                1_i64,
                (
                    "one".to_owned(),
                    "child".to_owned(),
                    Some(1.5_f64.to_bits()),
                ),
            ),
            (
                2,
                (
                    "two".to_owned(),
                    "child".to_owned(),
                    Some((-2.0_f64).to_bits()),
                ),
            ),
            (3, ("parent".to_owned(), "child".to_owned(), None)),
        ]
        .into();
        assert_eq!(actual, expected);
    }
}
