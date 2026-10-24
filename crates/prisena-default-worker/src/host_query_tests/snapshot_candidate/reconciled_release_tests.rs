//! The legitimate File is live during construction. Release is a separate
//! negative phase: the real Required verifier must report sourceReleased while
//! opaque admission/descriptor ownership alone still keeps the data FD alive.
use super::*;
use prisena_plugin_delta::logical_component_fixture::FixtureError;
use prisena_plugin_sdk::local_table::query_reads::TableReadError;
use std::sync::Condvar;

#[derive(Default)]
struct ReleaseSignal {
    state: Mutex<(bool, bool)>,
    changed: Condvar,
}
impl ReleaseSignal {
    fn ready_then_wait(&self) {
        let mut state = self.state.lock().unwrap();
        state.0 = true;
        self.changed.notify_all();
        let (state, _) = self
            .changed
            .wait_timeout_while(state, Duration::from_secs(10), |s| !s.1)
            .unwrap();
        assert!(
            state.1,
            "test releases the legitimate Host File after actual live setup"
        );
    }
    fn wait_ready(&self) {
        let state = self.state.lock().unwrap();
        let (state, _) = self
            .changed
            .wait_timeout_while(state, Duration::from_secs(10), |s| !s.0)
            .unwrap();
        assert!(
            state.0,
            "actual paid seed/Required verification completed while source was live"
        );
    }
    fn proceed(&self) {
        self.state.lock().unwrap().1 = true;
        self.changed.notify_all();
    }
}
struct ProceedOnDrop(Arc<ReleaseSignal>);
impl Drop for ProceedOnDrop {
    fn drop(&mut self) {
        self.0.proceed();
    }
}
fn is_original_source_released(error: &FixtureError) -> bool {
    let mut cause: Option<&(dyn std::error::Error + 'static)> = Some(error);
    while let Some(error) = cause {
        if let Some(error) = error.downcast_ref::<TableReadError>() {
            return error
                .adapter_failure()
                .is_some_and(|failure| failure.code == "sourceReleased");
        }
        cause = error.source();
    }
    false
}
struct ReleasedSourceAdapter {
    delegate: LocalAdapter,
    held: Mutex<Option<HeldFixtureOpen>>,
    signal: Arc<ReleaseSignal>,
    completed: AtomicBool,
}
impl DefaultFormatAdapter for ReleasedSourceAdapter {
    fn local_live_read_profile(&self, operation: &str) -> Option<LocalLiveReadProfile> {
        self.delegate.local_live_read_profile(operation)
    }
    fn contribution(&self, platform: &PlatformIdentity) -> AdapterContribution {
        self.delegate.contribution(platform)
    }
    fn execute(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        self.delegate.execute(job, context)
    }
    fn release_session(&self, id: &str) {
        self.delegate.release_session(id);
    }
    fn release_owner(&self, owner: &OwnerReference) {
        self.delegate.release_owner(owner);
    }
    fn execute_local_live_read(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
        actual: LocalLiveReadContext<'_>,
    ) -> Result<AdapterResult, AdapterFailure> {
        let account = job
            .local_execution
            .as_ref()
            .expect("actual original local account");
        assert!(account.belongs_to(&job.job_id, &job.worker_group_id, &job.process_epoch));
        assert!(
            job.query_memory.is_none()
                && job.query_settings.is_none()
                && job.query_resources.is_none()
        );
        {
            let mut observed = self.delegate.0.observed.lock().unwrap();
            observed.handles.push(account.clone());
            observed.task = Some(Arc::downgrade(actual.task_context));
            observed.pool = Some(Arc::downgrade(actual.task_context.memory_pool()));
        }
        let held = self
            .held
            .lock()
            .unwrap()
            .take()
            .expect("one actual release-probe callback");
        let p = QueryPlanningOwner::admit(actual.task_context, 128 * 1024 * 1024).unwrap();
        let fixture = held
            .reconciled_no_stats(&actual, p.clone(), context)
            .unwrap();
        fixture.final_required().unwrap();
        let payment = fixture.payment_weak();
        // This is an actual successful constructor + verifier, before Host release.
        self.signal.ready_then_wait();
        let until = Instant::now() + Duration::from_secs(10);
        let first = loop {
            match fixture.final_required() {
                Ok(()) => {} // asynchronous Session release has not been processed yet
                Err(error) => {
                    assert!(
                        is_original_source_released(&error),
                        "original typed source failure required: {error:?}"
                    );
                    break error;
                }
            }
            assert!(
                Instant::now() < until,
                "Worker must process the legitimate File release"
            );
            std::thread::sleep(Duration::from_millis(1));
        };
        // Once the actual shared source is Released, another real Required read
        // check must refuse as well. Retention is never treated as live authority.
        let second = fixture.final_required().unwrap_err();
        assert!(is_original_source_released(&second));
        drop(fixture);
        assert!(
            payment.upgrade().is_some(),
            "paid source errors retain original C"
        );
        drop(first);
        assert!(
            payment.upgrade().is_some(),
            "last source error still owns C"
        );
        drop(second);
        assert!(payment.upgrade().is_none());
        drop(p);
        assert_eq!(actual.task_context.memory_pool().reserved(), 0);
        self.completed.store(true, Ordering::Release);
        Err(AdapterFailure::new(
            "releasedFixtureProbeComplete",
            "mechanism-only",
        ))
    }
}
#[test]
fn released_original_source_refuses_required_reads_while_opaque_owner_retains_fd() {
    let source = Source::new();
    let (metadata_host, metadata_session, held) = held(&source, 1, false, false);
    let data = source.root.join("reconciled-fixture/part.parquet");
    let signal = Arc::new(ReleaseSignal::default());
    let _proceed_on_drop = ProceedOnDrop(signal.clone());
    let mut probe = native_probe(Mode::Rows, 256 * 1024 * 1024, 1, false);
    Arc::get_mut(&mut probe)
        .unwrap()
        .profile
        .execution
        .batch_size = 100;
    let adapter = Arc::new(ReleasedSourceAdapter {
        delegate: LocalAdapter(probe.clone()),
        held: Mutex::new(Some(held.clone())),
        signal: signal.clone(),
        completed: AtomicBool::new(false),
    });
    let assembly =
        crate::adapter::assemble_worker(&native_platform(), adapter.clone(), None).unwrap();
    let hosted = HostedPlugin::serve(
        "parquet",
        "prisena.format.parquet.v1".into(),
        assembly,
        None,
    );
    let _unblock = Unblock(probe.clone());
    let session = open(&hosted, &source);
    let job = submit_local(&hosted, &session);
    signal.wait_ready();
    assert_eq!(source_descriptor_count::<8>(&data), 1);
    assert!(
        metadata_host
            .workbench
            .release_session_reference(&metadata_session, prisena_core::SessionReferenceKind::File)
            .unwrap()
    );
    signal.proceed();
    let terminal = hosted.wait_terminal(&job);
    assert_eq!(state(&terminal), JobState::Failed, "{terminal:?}");
    assert_eq!(
        failure_code(&terminal).as_deref(),
        Some("releasedFixtureProbeComplete")
    );
    assert!(adapter.completed.load(Ordering::Acquire));
    assert_zero(&probe);
    assert!(hosted.connection.is_live());
    assert_eq!(
        source_descriptor_count::<8>(&data),
        1,
        "released read authority still has an opaque descriptor owner"
    );
    assert!(
        adapter.held.lock().unwrap().is_none(),
        "callback consumed the adapter's opaque clone"
    );
    drop(held);
    wait_source_closed(&data);
    assert!(
        hosted.connection.is_live(),
        "FD retirement does not require Worker shutdown"
    );
}
