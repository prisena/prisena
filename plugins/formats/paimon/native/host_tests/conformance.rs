use std::path::PathBuf;

use prisena_format_plugin_contract::{OperationClassV1, OperationDeclarationV1};
use prisena_model::document::{Block, DocumentPageResultV1, OpenDocumentResultV1, Value};
use prisena_plugin_harness::decode_frame;
use serde_json::json;

#[cfg(feature = "query")]
use crate::host_query_tests::plugin_test_support::{COUNT_DATA_SQL, query_count};
use crate::host_query_tests::plugin_test_support::{
    CaseContext, Driver, FixtureRequest, HostedPlugin, ResolvedJson, case, page, read,
};

pub(crate) fn driver() -> Driver {
    use OperationClassV1::{LiveRead, RetainedProjection};
    Driver {
        source: "paimon-standard-v1/append",
        rows: 4,
        open: "paimon.open.v1",
        open_request: json!({}),
        exceptions: &[],
        query_tables: &["snapshots", "schemas", "manifests", "files"],
        cases: vec![
            case(
                "paimon.page.v1",
                RetainedProjection,
                json!({"section":"schema"}),
                paimon_page,
            ),
            case(
                "paimon.physical.v1",
                LiveRead,
                FixtureRequest::SessionJson(paimon_footer_request),
                paimon_held_footer,
            )
            .with_resolved_parquet_revision_member(paimon_revision_member),
            case(
                "paimon.preview.v1",
                LiveRead,
                json!({"request":{},"offset":0,"limit":100}),
                paimon_rows,
            )
            .with_resolved_parquet_revision_member(paimon_revision_member),
            #[cfg(feature = "query")]
            case(
                "paimon.query.v1",
                OperationClassV1::EngineExecution,
                COUNT_DATA_SQL,
                query_count,
            )
            .with_resolved_parquet_revision_member(paimon_revision_member),
        ],
    }
}

fn paimon_rows(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    case: CaseContext<'_>,
) {
    use datafusion::arrow::array::{Int32Array, StringArray};
    use prisena_model::document::DocumentRowsHeaderV1;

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
            (0, 100, Some(4), 4)
        );
        assert_eq!(schema.fields().len(), 2);
        let mut actual: Vec<_> = batches
            .iter()
            .flat_map(|batch| {
                let ids = batch
                    .column(0)
                    .as_any()
                    .downcast_ref::<Int32Array>()
                    .unwrap();
                let values = batch
                    .column(1)
                    .as_any()
                    .downcast_ref::<StringArray>()
                    .unwrap();
                (0..batch.num_rows())
                    .map(|n| (ids.value(n), values.value(n).to_owned()))
                    .collect::<Vec<_>>()
            })
            .collect();
        actual.sort();
        assert_eq!(
            actual,
            vec![
                (1, "a".into()),
                (2, "b".into()),
                (2, "b".into()),
                (3, "c".into())
            ]
        );
    });
}

fn paimon_first_file(hosted: &HostedPlugin, session: &str) -> DocumentPageResultV1 {
    use prisena_model::document::LinkTarget;
    let files: DocumentPageResultV1 = serde_json::from_value(hosted.project(
        "paimon.page.v1",
        session,
        br#"{"section":"files"}"#,
    ))
    .unwrap();
    let record = files
        .page
        .blocks
        .iter()
        .find_map(|block| match block {
            Block::Table { rows, .. } => rows.first().and_then(|row| match row.first() {
                Some(Value::Link {
                    target: LinkTarget::DeferredPage { page },
                    ..
                }) => Some(page.load.request.clone()),
                _ => None,
            }),
            _ => None,
        })
        .unwrap();
    let detail: DocumentPageResultV1 = serde_json::from_value(hosted.project(
        "paimon.page.v1",
        session,
        &serde_json::to_vec(&record).unwrap(),
    ))
    .unwrap();
    detail.validate().unwrap();
    detail
}

fn paimon_revision_member(
    hosted: &HostedPlugin,
    session: &str,
    _: &OpenDocumentResultV1,
) -> PathBuf {
    // Both files of the unpartitioned fixture are in bucket zero. Select the
    // same actual held-file page used by the footer case.
    PathBuf::from("bucket-0").join(paimon_first_file(hosted, session).page.title)
}

/// A held data file's footer, from the link on its Data file page.
fn paimon_footer_request(
    hosted: &HostedPlugin,
    session: &str,
    _: &OpenDocumentResultV1,
) -> ResolvedJson {
    use prisena_model::document::LinkTarget;
    let detail = paimon_first_file(hosted, session);
    let footer = detail
        .page
        .actions
        .iter()
        .find_map(|action| match action {
            Value::Link {
                label,
                target: LinkTarget::DeferredPage { page },
                ..
            } if label == "Parquet footer" => Some(page.as_ref().clone()),
            _ => None,
        })
        .unwrap();
    ResolvedJson {
        body: footer.load.request,
        page_id: Some(footer.id),
    }
}

fn paimon_held_footer(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    case: CaseContext<'_>,
) {
    let request = case
        .request
        .resolve_json(hosted, session, case.open, operation);
    let result = page(
        hosted,
        session,
        operation,
        request.body,
        request.page_id.as_deref().unwrap(),
    );
    let value = |label: &str| {
        result
            .blocks
            .iter()
            .find_map(|block| match block {
                Block::KeyValues { rows, .. } => rows
                    .iter()
                    .find(|row| row.label == label)
                    .map(|row| &row.value),
                _ => None,
            })
            .unwrap()
    };
    // Each of the append table's two files holds two of its four rows.
    assert_eq!(value("Rows"), &Value::count(2));
    assert!(matches!(value("Row Groups"), Value::Link { label, .. } if label == "1"));
    assert!(matches!(value("Metadata bytes read"), Value::Bytes { value, .. } if *value > 0));
    assert_eq!(value("Data bytes read"), &Value::bytes(0));
}

fn paimon_page(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    case: CaseContext<'_>,
) {
    let schemas = page(
        hosted,
        session,
        operation,
        case.request.json(),
        "paimon-schema",
    );
    let declared = schemas
        .blocks
        .iter()
        .find_map(|block| match block {
            Block::Table { rows, .. } => rows.iter().flatten().find_map(|value| match value {
                Value::Link {
                    target: prisena_model::document::LinkTarget::DeferredPage { page },
                    ..
                } => Some(page.as_ref()),
                _ => None,
            }),
            _ => None,
        })
        .unwrap();
    let schema = page(
        hosted,
        session,
        operation,
        declared.load.request.clone(),
        &declared.id,
    );
    assert!(schema.blocks.iter().any(|block| {
        match block {
            Block::Table { rows, .. } => rows.iter().any(|row| row.contains(&Value::text("value"))),
            Block::TreeTable { rows, .. } => rows
                .iter()
                .any(|row| row.cells.contains(&Value::text("value"))),
            _ => false,
        }
    }));
    let files = page(
        hosted,
        session,
        operation,
        json!({"section":"files"}),
        "paimon-files",
    );
    assert!(files.blocks.iter().any(|block| matches!(block,
        Block::Table { total: Some(2), rows, .. } if rows.len() == 2
    )));
    for section in ["snapshot", "manifests", "index", "raw"] {
        let expected = format!("paimon-{section}");
        page(
            hosted,
            session,
            operation,
            json!({"section":section}),
            &expected,
        );
    }
}
