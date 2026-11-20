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

pub(super) struct PausingAdapter {
    inner: Arc<dyn FormatWorkerAdapter>,
    next: Mutex<Option<Armed>>,
    release_observation: Mutex<Option<(String, SyncSender<()>)>>,
}

impl PausingAdapter {
    pub(super) fn start(
        plugin: &'static crate::plugin::CompiledPlugin,
    ) -> (HostedPlugin, Arc<Self>) {
        let assembly = crate::ServedPlugin::Declared(plugin)
            .assemble(&native_platform())
            .unwrap();
        let adapter = Arc::new(Self {
            inner: assembly.runtime_adapter(),
            next: Mutex::new(None),
            release_observation: Mutex::new(None),
        });
        let hosted = HostedPlugin::serve_runtime_adapter(
            plugin.manifest.id,
            plugin.manifest.provider_id(),
            assembly,
            None,
            adapter.clone(),
        );
        (hosted, adapter)
    }

    pub(super) fn observe_release(&self, session: String) -> Receiver<()> {
        let (released, observe) = sync_channel(1);
        self.watch_release(session, released);
        observe
    }

    fn watch_release(&self, session: String, released: SyncSender<()>) {
        let mut observation = self.release_observation.lock().unwrap();
        assert!(observation.replace((session, released)).is_none());
    }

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
                self.watch_release(session, released);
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
            .release_observation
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

fn exercise_live_reads(
    hosted: &HostedPlugin,
    adapter: &PausingAdapter,
    driver: &Driver,
    declarations: &[OperationDeclarationV1],
    primary: LocalSourceSelection<'_>,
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
        case.with_session(
            hosted,
            driver,
            primary,
            session,
            open,
            |session, context| {
                let input = context
                    .request
                    .resolve_json(hosted, session, context.open, operation);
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
                (case.exercise)(hosted, session, operation, context);
            },
        );
    }
}

#[test]
fn compiled_opens_cancel_before_publishing_a_session() {
    for PreparedDriver { plugin, driver, .. } in
        drivers_for(ConformanceCheck::OpenCancellation, |_| true)
    {
        #[cfg(all(feature = "plugin-duckdb", target_os = "macos"))]
        let _duckdb_serial = lock_duckdb_capacity(plugin.manifest.id);
        with_primary_source(plugin, &driver, |source| {
            let (hosted, adapter) = PausingAdapter::start(plugin);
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
            let job = submit_open_with_one_slot(&hosted, &driver, "conformance-retry-open", source);
            let (session, _) = claim_fixture_open(&hosted, &driver, &job);
            assert!(hosted.release_file(&session).unwrap());
        });
    }
}

#[test]
fn compiled_live_reads_cancel_before_producing_results() {
    for PreparedDriver {
        plugin,
        driver,
        declarations,
    } in drivers_for(ConformanceCheck::LiveReadCancellation, |_| true)
    {
        #[cfg(all(feature = "plugin-duckdb", target_os = "macos"))]
        let _duckdb_serial = lock_duckdb_capacity(plugin.manifest.id);
        with_primary_source(plugin, &driver, |source| {
            let (hosted, adapter) = PausingAdapter::start(plugin);
            let (session, open) =
                open_fixture(&hosted, &driver, "conformance-live-read-open", source);
            exercise_live_reads(
                &hosted,
                &adapter,
                &driver,
                &declarations,
                source,
                &session,
                &open,
            );
            assert!(hosted.release_file(&session).unwrap());
        });
    }
}
