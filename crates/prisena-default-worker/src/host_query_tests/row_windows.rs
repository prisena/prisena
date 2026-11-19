//! Row-window properties for cases that use the Document Rows request contract.

use prisena_model::document::{DocumentRowsHeaderV1, DocumentRowsRequestV1};

use super::*;

fn read_window(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    request: &DocumentRowsRequestV1,
) -> DocumentRowsHeaderV1 {
    request.validate().unwrap();
    let body = serde_json::to_value(request).unwrap();
    assert_valid_json(&body, operation);
    let bytes = serde_json::to_vec(&body).unwrap();
    HostedWorker::live_read(hosted, &operation.operation_key, session, &bytes, |frame| {
        let (header, _, batches) = decode_frame(&frame);
        let header: DocumentRowsHeaderV1 = serde_json::from_value(header)?;
        header
            .validate()
            .map_err(|_| HarnessError::InvalidReply("conformance Rows header"))?;
        if header.unavailable.is_some()
            || header.limit != request.limit
            || header.retained_rows > request.limit
            || header.retained_rows != rows(&batches) as u64
        {
            return Err(HarnessError::InvalidReply("conformance Rows window"));
        }
        Ok(header)
    })
    .unwrap_or_else(|error| {
        panic!(
            "{} rejected window {request:?}: {error:?}",
            operation.operation_key
        )
    })
}

fn check_windows(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    mut request: DocumentRowsRequestV1,
    population: u64,
) {
    let key = &operation.operation_key;
    request.offset = 0;
    request.limit = 1;
    let first = read_window(hosted, session, operation, &request);
    assert_eq!(first.offset, 0, "{key}");
    assert_eq!(first.retained_rows, u64::from(population > 0), "{key}");
    if let Some(total) = first.total {
        assert_eq!(total, population, "{key}");
    }

    for offset in [population, population.checked_add(1).unwrap()] {
        request.offset = offset;
        let boundary = read_window(hosted, session, operation, &request);
        assert_eq!(boundary.retained_rows, 0, "{key} at offset {offset}");
        if let Some(known) = first.total {
            assert_eq!(boundary.total, Some(known), "{key} at offset {offset}");
        }
        // A bounded read can omit the total until it sees the end of the
        // source. Any reported count still has to match the fixture.
        if let Some(total) = boundary.total {
            assert_eq!(total, population, "{key} at offset {offset}");
            assert_eq!(boundary.offset, total, "{key} at offset {offset}");
        }
    }
}

#[test]
fn document_rows_windows_preserve_population_and_empty_boundaries() {
    for PreparedDriver {
        plugin,
        driver,
        declarations,
    } in prepare_drivers(|_| true)
    {
        #[cfg(all(feature = "plugin-duckdb", target_os = "macos"))]
        let _duckdb_serial = lock_duckdb_capacity(plugin.manifest.id);
        with_primary_source(plugin, &driver, |source| {
            let hosted = HostedPlugin::start(plugin.manifest.id);
            let (session, open) = open_fixture(&hosted, &driver, "conformance-window", source);
            for case in driver
                .cases
                .iter()
                .filter(|case| case.class == OperationClassV1::LiveRead)
            {
                let operation = declarations
                    .iter()
                    .find(|op| op.operation_key == case.key)
                    .unwrap();
                case.with_session(
                    &hosted,
                    &driver,
                    source,
                    &session,
                    &open,
                    |session, context| {
                        let input =
                            context
                                .request
                                .resolve_json(&hosted, session, context.open, operation);
                        let Ok(window) =
                            serde_json::from_value::<DocumentRowsRequestV1>(input.body)
                        else {
                            return;
                        };
                        let population = case
                            .expected_rows
                            .unwrap_or_else(|| driver.rows.try_into().unwrap());
                        check_windows(&hosted, session, operation, window, population);
                    },
                );
            }
            assert!(hosted.release_file(&session).unwrap());
        });
    }
}
