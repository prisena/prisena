//! Cancel actual Host Jobs while the compiled adapter has private work.

use std::sync::Mutex;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};

use prisena_format_plugin_contract::QuerySettingsSnapshotV1;
use prisena_format_plugin_contract::grpc_wire::OwnerReference;
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterResult, FormatWorkerAdapter, JobExecutionContext,
    LocalExecutionResourceProfile, QueryMemoryLedger, RetainedProjectionRequest,
};

use super::*;

const WAIT: Duration = Duration::from_secs(20);

enum Pause {
    OpenBeforePublication(SyncSender<()>),
    BeforeRead,
}

#[derive(Debug, PartialEq, Eq)]
enum CancellationEvent {
    Paused,
    CancelObserved,
    TimedOut,
}

struct Armed {
    operation: &'static str,
    point: Pause,
    events: SyncSender<CancellationEvent>,
}

struct PausingAdapter {
    inner: Arc<dyn FormatWorkerAdapter>,
    next: Mutex<Option<Armed>>,
    unpublished_session: Mutex<Option<(String, SyncSender<()>)>>,
}

impl PausingAdapter {
    fn arm(&self, operation: &'static str, point: Pause) -> Receiver<CancellationEvent> {
        let (events, observe) = sync_channel(2);
        let pause = Armed {
            operation,
            point,
            events,
        };
        assert!(self.next.lock().unwrap().replace(pause).is_none());
        observe
    }
}

fn wait_for_cancel(
    events: &SyncSender<CancellationEvent>,
    context: &JobExecutionContext,
) -> CancellationEvent {
    if events.send(CancellationEvent::Paused).is_err() {
        return CancellationEvent::TimedOut;
    }
    // Assert token delivery on the test thread. The Worker can finalize
    // Canceling even when the callback fails, so its terminal alone cannot
    // prove delivery. Return the actual outcome even if the wait timed out.
    let observed = tokio::runtime::Handle::current()
        .block_on(async { tokio::time::timeout(WAIT, context.cancelled()).await });
    if observed.is_ok() {
        CancellationEvent::CancelObserved
    } else {
        CancellationEvent::TimedOut
    }
}

impl FormatWorkerAdapter for PausingAdapter {
    fn execute(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        let pause = {
            let mut next = self.next.lock().unwrap();
            next.take_if(|pending| pending.operation == job.operation_key)
        };
        match pause {
            Some(Armed {
                point: Pause::OpenBeforePublication(released),
                events,
                ..
            }) => {
                let result = self.inner.execute(job, context.clone())?;
                let session = result
                    .published_session_id
                    .clone()
                    .expect("successful private Open has a Session to release");
                self.unpublished_session
                    .lock()
                    .unwrap()
                    .replace((session, released));
                let observed = wait_for_cancel(&events, &context);
                let _ = events.send(observed);
                Ok(result)
            }
            Some(Armed {
                point: Pause::BeforeRead,
                events,
                ..
            }) => {
                let observed = wait_for_cancel(&events, &context);
                let result = self.inner.execute(job, context);
                let _ = events.send(observed);
                result
            }
            None => self.inner.execute(job, context),
        }
    }

    fn local_live_read_profile(&self, key: &str) -> Option<LocalExecutionResourceProfile> {
        self.inner.local_live_read_profile(key)
    }

    fn query_memory_ledger(&self) -> Option<Arc<QueryMemoryLedger>> {
        self.inner.query_memory_ledger()
    }

    fn query_execution_weight(
        &self,
        key: &str,
        settings: &QuerySettingsSnapshotV1,
    ) -> Result<u64, AdapterFailure> {
        self.inner.query_execution_weight(key, settings)
    }

    fn project_retained(
        &self,
        request: RetainedProjectionRequest,
    ) -> Result<AdapterResult, AdapterFailure> {
        self.inner.project_retained(request)
    }

    fn release_session(&self, session: &str) {
        self.inner.release_session(session);
        let release = self
            .unpublished_session
            .lock()
            .unwrap()
            .take_if(|(id, _)| id == session);
        if let Some((_, released)) = release {
            let _ = released.send(());
        }
    }

    fn release_owner(&self, owner: &OwnerReference) {
        self.inner.release_owner(owner);
    }

    fn revoke_connection_revision(&self, revision: &str) -> Result<(), AdapterFailure> {
        self.inner.revoke_connection_revision(revision)
    }
}

fn assert_canceled(
    hosted: &HostedPlugin,
    operation: &str,
    job: &str,
    events: Receiver<CancellationEvent>,
) {
    assert_eq!(
        events.recv_timeout(WAIT),
        Ok(CancellationEvent::Paused),
        "{operation} did not reach its cancellation point"
    );
    let before = hosted.wait_for(job, |snapshot| state(snapshot) != JobState::Queued);
    assert_eq!(state(&before), JobState::Running, "{operation}: {before:?}");
    assert_eq!(
        hosted.workbench.cancel_job(job).unwrap(),
        AckDisposition::Fenced,
        "{operation}"
    );
    assert_eq!(
        events.recv_timeout(WAIT),
        Ok(CancellationEvent::CancelObserved),
        "{operation} did not observe the Job's cancellation token"
    );
    let terminal = hosted.wait_terminal(job);
    assert_eq!(
        state(&terminal),
        JobState::Canceled,
        "{operation}: {terminal:?}"
    );
    assert!(terminal.result.is_none(), "{operation}: {terminal:?}");
    assert!(hosted.workbench.fetch_result(job).unwrap().is_none());
    assert!(hosted.connection.is_live());
}

fn exercise_file_reads(
    hosted: &HostedPlugin,
    adapter: &PausingAdapter,
    driver: &Driver,
    declarations: &[OperationDeclarationV1],
    session: &str,
    open: &OpenDocumentResultV1,
) {
    for case in driver
        .cases
        .iter()
        .filter(|case| case.class == OperationClassV1::LiveRead)
    {
        let operation = declarations
            .iter()
            .find(|op| op.operation_key == case.key)
            .unwrap();
        case.with_session(hosted, driver, session, open, |session, open| {
            let request = case.request.as_ref().unwrap();
            let input = request.resolve_json(hosted, session, open, operation);
            let before_sessions = hosted.workbench.ownership_snapshot().sessions;
            let events = adapter.arm(case.key, Pause::BeforeRead);
            let job = hosted
                .submit_live_read(case.key, session, &serde_json::to_vec(&input.body).unwrap())
                .unwrap();
            assert_canceled(hosted, case.key, &job, events);
            assert_eq!(
                hosted.workbench.ownership_snapshot().sessions,
                before_sessions
            );

            // The owning Session still serves its original successful case.
            (case.exercise)(
                hosted,
                session,
                operation,
                CaseContext {
                    driver,
                    request,
                    open,
                },
            );
        });
    }
}

fn reopen_with_one_slot(
    hosted: &HostedPlugin,
    driver: &Driver,
    source: LocalSourceSelection<'_>,
) -> (String, OpenDocumentResultV1) {
    let policy = FrozenHostJobPolicy::new(
        0,
        WorkerJobSettingsV1::default(),
        WorkerOpenReadPolicyV1 {
            process_sessions: 1,
            ..WorkerOpenReadPolicyV1::default()
        },
    )
    .unwrap();
    let id = "conformance-retry-open";
    hosted
        .workbench
        .accept_local_source(driver.open, id, source)
        .unwrap();
    let job = hosted
        .workbench
        .submit_job(
            driver.open,
            &FormatJobTarget::Opening {
                open_request_id: id.into(),
            },
            PrivateFormatPayload::new(serde_json::to_vec(&driver.open_request).unwrap()).unwrap(),
            policy,
        )
        .unwrap();
    let recovered = hosted
        .claim(&job, |result| decode_fixture_open(&result.private_result))
        .unwrap_or_else(|error| {
            panic!(
                "{} could not reuse the only Session slot: {error:?}",
                driver.open
            )
        });
    (
        recovered.receipt.attachment.unwrap().session_handle,
        recovered.payload,
    )
}

#[test]
fn compiled_opens_and_standalone_live_reads_cancel_through_the_host() {
    for PreparedDriver {
        plugin,
        driver,
        declarations,
    } in prepare_drivers(|_| true)
    {
        #[cfg(all(feature = "plugin-duckdb", target_os = "macos"))]
        let _duckdb_serial = lock_duckdb_capacity(plugin.manifest.id);
        with_primary_source(plugin, &driver, |source| {
            let assembly = crate::ServedPlugin::Declared(plugin)
                .assemble(&native_platform())
                .unwrap();
            let adapter = Arc::new(PausingAdapter {
                inner: assembly.runtime_adapter(),
                next: Mutex::new(None),
                unpublished_session: Mutex::new(None),
            });
            let hosted = HostedPlugin::serve_runtime_adapter(
                plugin.manifest.id,
                plugin.manifest.provider_id(),
                assembly,
                None,
                adapter.clone(),
            );
            let (released, observe_release) = sync_channel(1);
            let events = adapter.arm(driver.open, Pause::OpenBeforePublication(released));
            let job = submit_fixture_open(&hosted, &driver, "conformance-cancel-open", source);
            assert_canceled(&hosted, driver.open, &job, events);
            assert_eq!(hosted.workbench.ownership_snapshot().sessions, 0);
            observe_release.recv_timeout(WAIT).unwrap_or_else(|error| {
                panic!(
                    "{} did not release its unpublished Session: {error}",
                    driver.open
                )
            });

            // A callback that quietly leaks its native Session cannot make
            // another Open fit when only one admission slot is allowed.
            let (session, open) = reopen_with_one_slot(&hosted, &driver, source);
            if matches!(source, LocalSourceSelection::StandaloneFile(_)) {
                exercise_file_reads(&hosted, &adapter, &driver, &declarations, &session, &open);
            }
            assert!(hosted.release_file(&session).unwrap());
        });
    }
}
