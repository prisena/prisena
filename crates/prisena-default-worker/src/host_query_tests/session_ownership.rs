//! Shared checks of a Workbench's Session handle and the Worker's Open quota.

use std::sync::mpsc::Receiver;

use prisena_core::{SelectedHostError, SelectedHostErrorCode};

use super::cancellation::PausingAdapter;
use super::*;

fn assert_owner_mismatch<T>(reply: Result<T, SelectedHostError>, operation: &str) {
    let Err(error) = reply else {
        panic!("{operation} accepted a Session handle outside this Window");
    };
    assert_eq!(
        error.code,
        SelectedHostErrorCode::OwnerMismatch,
        "{operation}"
    );
    assert_eq!(error.subject, "session-handle", "{operation}");
    assert!(error.operation_failure.is_none(), "{operation}: {error:?}");
}

fn assert_rejects(
    window: &Workbench,
    session: &str,
    operation: &OperationDeclarationV1,
    input: PrivateFormatPayload,
) {
    let before = window.ownership_snapshot();
    let key = &operation.operation_key;
    match operation.class {
        OperationClassV1::LiveRead => assert_owner_mismatch(
            window.submit_job(
                key,
                &FormatJobTarget::Session {
                    session_handle: session.into(),
                },
                input,
                HostedPlugin::policy(),
            ),
            key,
        ),
        OperationClassV1::RetainedProjection => {
            assert_owner_mismatch(window.project_retained(key, session, input), key);
        }
        OperationClassV1::EngineExecution => assert_owner_mismatch(
            window.submit_session_query(
                &operation.function_id,
                session,
                input,
                HostedPlugin::policy(),
            ),
            key,
        ),
        _ => unreachable!("only Session operations can exercise a Session handle"),
    }
    let after = window.ownership_snapshot();
    assert_eq!(
        after.prepared_submissions, before.prepared_submissions,
        "{key}"
    );
    assert_eq!(after.jobs, before.jobs, "{key}");
    assert_eq!(after.sessions, before.sessions, "{key}");
}

pub(super) fn release_session(
    hosted: &HostedPlugin,
    adapter: &PausingAdapter,
    session: &str,
    worker_session: String,
) -> Receiver<()> {
    let released = adapter.observe_release(worker_session);
    assert!(hosted.release_file(session).unwrap());
    released
}

pub(super) fn wait_for_release(released: Receiver<()>, operation: &str) {
    released
        .recv_timeout(Duration::from_secs(20))
        .unwrap_or_else(|error| panic!("{operation} did not release the actual Session: {error}"));
}

#[test]
fn every_session_operation_refuses_a_foreign_or_released_handle() {
    for PreparedDriver {
        plugin,
        driver,
        declarations,
    } in drivers_for(ConformanceCheck::SessionOwnership, |_| true)
    {
        #[cfg(all(feature = "plugin-duckdb", target_os = "macos"))]
        let _duckdb_serial = lock_duckdb_capacity(plugin.manifest.id);
        with_primary_source(plugin, &driver, |primary| {
            let (hosted, adapter) = PausingAdapter::start(plugin);
            let foreign = hosted
                .process
                .create_workbench("conformance-foreign-window")
                .unwrap();
            for operation in declarations.iter().filter(|operation| {
                matches!(
                    operation.class,
                    OperationClassV1::RetainedProjection
                        | OperationClassV1::LiveRead
                        | OperationClassV1::EngineExecution
                )
            }) {
                let case = driver
                    .cases
                    .iter()
                    .find(|case| case.key == operation.operation_key)
                    .unwrap();
                case.with_source(primary, |source| {
                    let (session, open) =
                        open_fixture(&hosted, &driver, "conformance-owner", source);
                    let request = case.request.as_ref().unwrap();
                    let input = match request {
                        FixtureRequest::Query(sql) => {
                            prisena_plugin_harness::query_payload(sql, "collect").unwrap()
                        }
                        _ => {
                            let json = request.resolve_json(&hosted, &session, &open, operation);
                            PrivateFormatPayload::new(serde_json::to_vec(&json.body).unwrap())
                                .unwrap()
                        }
                    };
                    assert_rejects(&foreign, &session, operation, input.clone());
                    let released =
                        release_session(&hosted, &adapter, &session, open.overview.session_id);
                    assert_rejects(&hosted.workbench, &session, operation, input);
                    wait_for_release(released, &operation.operation_key);
                });
            }
            foreign.fence();
            foreign.shutdown().unwrap();
            assert_eq!(hosted.workbench.ownership_snapshot().sessions, 0);
            assert!(hosted.connection.is_live());
        });
    }
}

#[test]
fn compiled_opens_recover_after_the_only_session_slot_is_released() {
    for PreparedDriver { plugin, driver, .. } in
        drivers_for(ConformanceCheck::SessionCapacity, |_| true)
    {
        #[cfg(all(feature = "plugin-duckdb", target_os = "macos"))]
        let _duckdb_serial = lock_duckdb_capacity(plugin.manifest.id);
        with_primary_source(plugin, &driver, |source| {
            let (hosted, adapter) = PausingAdapter::start(plugin);
            let first =
                submit_open_with_one_slot(&hosted, &driver, "conformance-slot-first", source);
            let (session, open) = claim_fixture_open(&hosted, &driver, &first);

            let refused =
                submit_open_with_one_slot(&hosted, &driver, "conformance-slot-full", source);
            let terminal = hosted.wait_terminal(&refused);
            assert_eq!(
                state(&terminal),
                JobState::Failed,
                "{}: {terminal:?}",
                driver.open
            );
            assert_eq!(
                failure_code(&terminal).as_deref(),
                Some("workerSessionLimit"),
                "{}: {terminal:?}",
                driver.open,
            );
            assert!(terminal.result.is_none());
            assert_eq!(hosted.workbench.ownership_snapshot().sessions, 1);

            let released = release_session(&hosted, &adapter, &session, open.overview.session_id);
            wait_for_release(released, driver.open);
            let retry =
                submit_open_with_one_slot(&hosted, &driver, "conformance-slot-retry", source);
            let (session, open) = claim_fixture_open(&hosted, &driver, &retry);
            let released = release_session(&hosted, &adapter, &session, open.overview.session_id);
            wait_for_release(released, driver.open);
            assert!(hosted.connection.is_live());
        });
    }
}
