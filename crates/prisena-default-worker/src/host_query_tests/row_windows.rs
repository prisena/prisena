//! Row-window properties for cases that use the Document Rows request contract.

use prisena_model::document::{DocumentRowsHeaderV1, DocumentRowsRequestV1};

use super::*;

fn read_live_reply(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    body: &serde_json::Value,
    window: Option<&DocumentRowsRequestV1>,
) -> Option<DocumentRowsHeaderV1> {
    if let Some(window) = window {
        window.validate().unwrap();
    }
    assert_valid_json(body, operation);
    let bytes = serde_json::to_vec(body).unwrap();
    HostedWorker::live_read(hosted, &operation.operation_key, session, &bytes, |frame| {
        let json = serde_json::from_slice::<serde_json::Value>(&frame).is_ok();
        let window = match (window, json) {
            (None, true) => return Ok(None),
            (Some(window), false) => window,
            _ => {
                return Err(HarnessError::InvalidReply(
                    "conformance LiveRead request and result shapes",
                ));
            }
        };
        let (header, _, batches) = decode_frame(&frame);
        let header: DocumentRowsHeaderV1 = serde_json::from_value(header)?;
        header
            .validate()
            .map_err(|_| HarnessError::InvalidReply("conformance Rows header"))?;
        let offset = header
            .total
            .map_or(window.offset, |total| window.offset.min(total));
        if header.unavailable.is_some()
            || header.offset != offset
            || header.limit != window.limit
            || header.retained_rows > window.limit
            || header.retained_rows != rows(&batches) as u64
        {
            return Err(HarnessError::InvalidReply("conformance Rows window"));
        }
        Ok(Some(header))
    })
    .unwrap_or_else(|error| {
        panic!(
            "{} rejected request {body}: {error:?}",
            operation.operation_key
        )
    })
}

fn read_window(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    request: &DocumentRowsRequestV1,
) -> DocumentRowsHeaderV1 {
    read_live_reply(
        hosted,
        session,
        operation,
        &serde_json::to_value(request).unwrap(),
        Some(request),
    )
    .unwrap()
}

fn check_windows(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    mut request: DocumentRowsRequestV1,
    population: u64,
    reports_end_total: bool,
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
        if reports_end_total {
            assert_eq!(boundary.total, Some(population), "{key} at offset {offset}");
        }
        // A bounded read can omit the total until it sees the end of the
        // source. Any reported count still has to match the fixture.
        if let Some(total) = boundary.total {
            assert_eq!(total, population, "{key} at offset {offset}");
        }
    }
}

#[test]
fn document_rows_windows_preserve_population_and_empty_boundaries() {
    for PreparedDriver {
        plugin,
        driver,
        declarations,
    } in drivers_for(ConformanceCheck::RowWindows, |_| true)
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
                        let window =
                            serde_json::from_value::<DocumentRowsRequestV1>(input.body.clone())
                                .ok();
                        // The real fixture reply must agree with its request
                        // shape before this case can be treated as non-Rows.
                        if let Some(header) = read_live_reply(
                            &hosted,
                            session,
                            operation,
                            &input.body,
                            window.as_ref(),
                        ) {
                            let population = case
                                .rows
                                .population
                                .unwrap_or_else(|| driver.rows.try_into().unwrap());
                            if let Some(total) = header.total {
                                assert_eq!(total, population, "{}", operation.operation_key);
                            }
                            check_windows(
                                &hosted,
                                session,
                                operation,
                                window.unwrap(),
                                population,
                                case.rows.reports_end_total,
                            );
                        }
                    },
                );
            }
            assert!(hosted.release_file(&session).unwrap());
        });
    }
}
