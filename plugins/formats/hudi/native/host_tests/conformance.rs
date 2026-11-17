use datafusion::arrow::array::{Array, StringArray};
use prisena_format_plugin_contract::{OperationClassV1, OperationDeclarationV1};
use prisena_model::document::{Block, DocumentRowsHeaderV1, Value};
use prisena_plugin_harness::decode_frame;
use serde_json::json;

#[cfg(feature = "query")]
use crate::host_query_tests::plugin_test_support::query_count;
use crate::host_query_tests::plugin_test_support::{Driver, HostedPlugin, case, page, read, rows};

use super::cow_fixture::{HUDI_SELECTED, HudiFixture, hudi_footers, hudi_open, hudi_selected_rows};

pub(crate) fn driver() -> Driver {
    use OperationClassV1::LiveRead;
    Driver {
        source: "v6_nonpartitioned",
        // Exact immutable latest-member fixture expectation, exercised by
        // the real provider; commit row declarations are not the result.
        rows: 4,
        open: "hudi.open.v1",
        query_tables: &["timeline", "properties", "files"],
        cases: vec![
            case("hudi.physical.v1", LiveRead, hudi_held_footer),
            case("hudi.preview.v1", LiveRead, hudi_rows),
            #[cfg(feature = "query")]
            case(
                "hudi.query.v1",
                OperationClassV1::EngineExecution,
                query_count,
            ),
        ],
    }
}

/// A held base file's footer, from the recipe's link. The Document is the
/// Open's own, so a fresh Open of the same composed table supplies it.
fn hudi_held_footer(
    hosted: &HostedPlugin,
    _: &str,
    operation: &OperationDeclarationV1,
    _: &Driver,
) {
    let fixture = HudiFixture::new();
    let (session, open) = hudi_open(hosted, &fixture, "conformance-hudi-held-footer");
    let footers = hudi_footers(&open);
    assert_eq!(footers.len(), 1);
    assert_eq!(
        footers[0].load.request["revision"],
        open.overview.source_revision
    );
    let result = page(
        hosted,
        &session,
        operation,
        footers[0].load.request.clone(),
        &footers[0].id,
    );
    assert_eq!(result.title, HUDI_SELECTED);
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
    assert_eq!(value("Rows"), &Value::count(hudi_selected_rows(&fixture)));
    assert!(matches!(value("Metadata bytes read"), Value::Bytes { value, .. } if *value > 0));
    assert_eq!(value("Data bytes read"), &Value::bytes(0));
    assert!(
        hosted
            .workbench
            .release_session_reference(&session, prisena_core::SessionReferenceKind::File)
            .unwrap()
    );
}

fn hudi_rows(hosted: &HostedPlugin, session: &str, operation: &OperationDeclarationV1, _: &Driver) {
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
                (1, 2, None, 2)
            );
            assert_eq!(header.captured_columns as usize, schema.fields().len());
            assert_eq!(header.total_columns, header.captured_columns);
            assert_eq!(rows(&batches), 2);
            let column = schema.index_of("_hoodie_record_key").unwrap();
            let keys = batches
                .iter()
                .flat_map(|batch| {
                    let values = batch
                        .column(column)
                        .as_any()
                        .downcast_ref::<StringArray>()
                        .unwrap();
                    assert_eq!(values.null_count(), 0);
                    values
                        .iter()
                        .map(|value| value.unwrap().to_owned())
                        .collect::<Vec<_>>()
                })
                .collect::<Vec<_>>();
            assert_eq!(keys.len(), 2);
            assert!(keys.iter().all(|value| !value.is_empty()));
            assert_ne!(
                keys[0], keys[1],
                "real v6 COW fixture record identities are distinct"
            );
        },
    );
}
