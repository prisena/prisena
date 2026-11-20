//! Browser Mock recording for a plugin with a conformance Driver.

use std::path::Path;

use prisena_model::document::{DocumentRowsRequestV1, OperationRef};

use super::*;

pub(in crate::host_query_tests) fn record(plugin: &'static crate::plugin::CompiledPlugin) {
    let id = plugin.manifest.id;
    let PreparedDriver {
        plugin,
        driver,
        declarations,
    } = prepare_driver(plugin);
    let query = driver
        .cases
        .iter()
        .find(|case| case.class == OperationClassV1::EngineExecution && case.companion.is_none())
        .map(|case| case.request.as_ref().unwrap().sql());
    let hosted = HostedPlugin::start(id);
    let request = serde_json::to_vec(&driver.open_request).unwrap();
    with_primary_source(plugin, &driver, |primary| {
        with_recording_source(id, primary, |source, selected_path| {
            let (session, (bytes, open)) = prisena_plugin_harness::open(
                &hosted.workbench,
                driver.open,
                "record-driver",
                source,
                &request,
                |bytes| {
                    let open = decode_fixture_open_for_source(&bytes, selected_path)?;
                    Ok((bytes, open))
                },
            )
            .unwrap();
            record_open_document_payloads(
                &hosted,
                id,
                &format!("test-data/{}", driver.source),
                (driver.open, session.clone(), bytes),
                query,
                None,
                |recorder| record_requests(recorder, &open, &driver, &declarations),
            );
            assert!(hosted.release_file(&session).unwrap());
        });
    });
}

fn record_requests(
    recorder: &mut DocumentRecorder<'_>,
    open: &OpenDocumentResultV1,
    driver: &Driver,
    declarations: &[OperationDeclarationV1],
) {
    // A recording index represents one Open and its source. Companion
    // fixtures exercise their own Sessions in the conformance tests.
    for case in driver.cases.iter().filter(|case| {
        case.companion.is_none()
            && matches!(
                case.class,
                OperationClassV1::RetainedProjection | OperationClassV1::LiveRead
            )
    }) {
        let declaration = declarations
            .iter()
            .find(|operation| operation.operation_key == case.key)
            .unwrap();
        let body = case
            .request
            .as_ref()
            .unwrap()
            .resolve_json(recorder.hosted, &recorder.session, open, declaration)
            .body;
        if case.class == OperationClassV1::RetainedProjection {
            let operation = OperationRef::with_request(&declaration.function_id, body);
            recorder.record_projection(&operation, |hosted, session| {
                hosted.project(
                    &declaration.operation_key,
                    session,
                    &serde_json::to_vec(&operation.request).unwrap(),
                )
            });
        } else if let Ok(request) = serde_json::from_value::<DocumentRowsRequestV1>(body) {
            request.validate().unwrap();
            let operation = OperationRef::with_request(&declaration.function_id, request.request);
            recorder.record_first_rows(&declaration.operation_key, &operation, request.limit);
        }
    }
}

fn with_recording_source(
    id: &str,
    source: LocalSourceSelection<'_>,
    exercise: impl FnOnce(LocalSourceSelection<'_>, &Path),
) {
    let root = neutral_recording_root(&format!("driver-{id}"))
        .canonicalize()
        .unwrap();
    match source {
        LocalSourceSelection::StandaloneFile(path) => {
            let copy = root.join(path.file_name().unwrap());
            copy_recording_file(path, &copy);
            exercise(LocalSourceSelection::StandaloneFile(&copy), &copy);
        }
        LocalSourceSelection::TableRoot(path) => {
            let copy = copy_table(path, &root);
            exercise(LocalSourceSelection::TableRoot(&copy), &copy);
        }
        LocalSourceSelection::TableRootWithMetadata {
            root: original,
            metadata,
        } => {
            let copy = copy_table(original, &root);
            let metadata = copy.join(metadata.strip_prefix(original).unwrap());
            exercise(
                LocalSourceSelection::TableRootWithMetadata {
                    root: &copy,
                    metadata: &metadata,
                },
                &copy,
            );
        }
    }
}

fn copy_table(source: &Path, parent: &Path) -> std::path::PathBuf {
    let copy = parent.join(source.file_name().unwrap());
    std::fs::create_dir(&copy).unwrap();
    copy_recording_tree(source, &copy);
    copy
}
