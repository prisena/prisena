//! Current identities, tested through the actual central Host callback.
//! Restored original Arcs are accepted: this is deliberately not history proof.
use super::*;
use datafusion::execution::session_state::SessionStateBuilder;
use datafusion::optimizer::Optimizer;
use prisena_plugin_sdk::local_context::LocalContextOriginError;

#[derive(Clone, Copy)]
enum OriginExperiment {
    SameNamedForeignRules,
    ForeignConfigAndBusyState,
}
struct OriginAdapter {
    delegate: LocalAdapter,
    experiment: OriginExperiment,
    completed: AtomicBool,
}
impl DefaultFormatAdapter for OriginAdapter {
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
        context.check_cancelled()?;
        let account = job
            .local_execution
            .as_ref()
            .expect("actual original account");
        assert!(account.belongs_to(&job.job_id, &job.worker_group_id, &job.process_epoch));
        {
            let mut observed = self.delegate.0.observed.lock().unwrap();
            observed.handles.push(account.clone());
            observed.task = Some(Arc::downgrade(actual.task_context));
            observed.pool = Some(Arc::downgrade(actual.task_context.memory_pool()));
        }
        let (fresh, requests) = trace::capture(|| actual.with_current_default_state(|_| ()));
        assert_eq!(fresh, Ok(()));
        assert_eq!(requests.count, 0);
        match self.experiment {
            OriginExperiment::SameNamedForeignRules => {
                let handle = actual.session.state_ref();
                let original = {
                    let mut state = handle.write();
                    let original = state.clone();
                    let foreign = SessionStateBuilder::new_from_existing(original.clone())
                        // new_from_existing changes the catalog option through
                        // ConfigOptions COW. Restore the actual original config
                        // so this control isolates foreign rules, not resources.
                        .with_config(original.config().clone())
                        .with_optimizer_rules(Optimizer::new().rules)
                        .build();
                    assert!(Arc::ptr_eq(
                        foreign.config_options(),
                        original.config_options()
                    ));
                    assert!(Arc::ptr_eq(foreign.runtime_env(), original.runtime_env()));
                    assert!(Arc::ptr_eq(
                        foreign.query_planner(),
                        original.query_planner()
                    ));
                    assert_eq!(foreign.optimizers().len(), original.optimizers().len());
                    for (a, b) in foreign.optimizers().iter().zip(original.optimizers()) {
                        assert_eq!(a.name(), b.name());
                        assert!(!Arc::ptr_eq(a, b));
                    }
                    *state = foreign;
                    original
                };
                let (refused, requests) =
                    trace::capture(|| actual.with_current_default_state(|_| ()));
                assert_eq!(
                    refused,
                    Err(LocalContextOriginError::NotOriginalDefaultRules)
                );
                assert_eq!(
                    requests.count, 0,
                    "foreign same-named rules are refused before cloning"
                );
                let foreign_snapshot = actual.session.state();
                let (refused, requests) =
                    trace::capture(|| actual.validate_snapshot_origin(&foreign_snapshot));
                assert_eq!(
                    refused,
                    Err(LocalContextOriginError::NotOriginalDefaultRules)
                );
                assert_eq!(requests.count, 0);
                *handle.write() = original;
                // A change-and-restore history is accepted once the exact original
                // objects are current again; no permanent history assertion exists.
                let (restored, requests) =
                    trace::capture(|| actual.with_current_default_state(|_| ()));
                assert_eq!(restored, Ok(()));
                assert_eq!(requests.count, 0);
            }
            OriginExperiment::ForeignConfigAndBusyState => {
                let snapshot = actual.session.state();
                assert_eq!(actual.validate_snapshot_origin(&snapshot), Ok(()));
                let foreign = SessionStateBuilder::new_from_existing(snapshot)
                    .with_config(datafusion::prelude::SessionConfig::new())
                    .build();
                let (refused, requests) =
                    trace::capture(|| actual.validate_snapshot_origin(&foreign));
                assert_eq!(refused, Err(LocalContextOriginError::NotOriginalResources));
                assert_eq!(requests.count, 0);
                let handle = actual.session.state_ref();
                let write = handle.write();
                let (busy, requests) = trace::capture(|| actual.with_current_default_state(|_| ()));
                assert_eq!(busy, Err(LocalContextOriginError::StateBusy));
                assert_eq!(
                    requests.count, 0,
                    "borrowed refusal does not construct an engine error"
                );
                drop(write);
                assert_eq!(actual.with_current_default_state(|_| ()), Ok(()));
            }
        }
        self.completed.store(true, Ordering::Release);
        Err(AdapterFailure::new("originProbeComplete", "mechanism-only"))
    }
}
fn run_origin_probe(experiment: OriginExperiment) {
    let source = Source::new();
    let probe = native_probe(Mode::Rows, 4 * P, 1, false);
    let adapter = Arc::new(OriginAdapter {
        delegate: LocalAdapter(probe.clone()),
        experiment,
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
    let terminal = hosted.wait_terminal(&job);
    assert_eq!(state(&terminal), JobState::Failed, "{terminal:?}");
    assert!(adapter.completed.load(Ordering::Acquire));
    assert_eq!(probe.observed.lock().unwrap().handles.len(), 1);
    assert_zero(&probe);
    assert!(hosted.connection.is_live());
}
#[test]
fn current_default_origin_refuses_same_named_foreign_rules_and_accepts_original_restore() {
    run_origin_probe(OriginExperiment::SameNamedForeignRules);
}
#[test]
fn current_default_origin_refuses_foreign_config_and_a_busy_actual_state() {
    run_origin_probe(OriginExperiment::ForeignConfigAndBusyState);
}
