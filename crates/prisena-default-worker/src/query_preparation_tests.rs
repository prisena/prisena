//! Query binding uses the actual prepared Session/pool before any source work.
//! These real local-file Jobs test the shared lifecycle, not table-row adoption.
use super::*;
use datafusion::catalog::{Session, TableProvider};
use datafusion::common::config::ConfigOptions;
use datafusion::error::{DataFusionError, Result as EngineResult};
use datafusion::execution::TaskContext;
use datafusion::execution::memory_pool::MemoryPool;
use datafusion::execution::runtime_env::RuntimeEnv;
use datafusion::logical_expr::{Expr, TableType};
use datafusion::physical_plan::{
    DisplayAs, DisplayFormatType, ExecutionPlan, PlanProperties, SendableRecordBatchStream,
};
use prisena_format_plugin_contract::PlatformIdentity;
use prisena_format_plugin_contract::grpc_wire::OwnerReference;
use prisena_format_plugin_contract::{QuerySettingValueV1, default_query_settings_v1};
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterResult, JobExecutionContext, RetainedProjectionRequest,
};
use prisena_plugin_sdk::adapter::{
    DefaultFormatAdapter, GuardFuture, QueryBinding, QueryCatalog, QueryTable, QueryTableGuard,
    QueryTableRequest, SchemaQueryTable,
};
use prisena_plugin_sdk::catalog::AdapterContribution;
use prisena_plugin_sdk::query_funding::{PlanningLease, QueryPlanningOwner};
use std::alloc::Layout;
use std::future::Future;
use std::pin::Pin;
use std::sync::Weak;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

const TEST_PLANNING_BYTES: usize = 128 * 1024;
// DF55.1 creates fresh Session ids with UUID::to_string, exactly 36 bytes.
const SESSION_ID_BYTES: usize = 36;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Mode {
    Rows,
    BindError,
    BindPanic,
    BindCancel,
    PlanningError,
    InvalidMetadata,
    FinalFailure,
}

struct Probe {
    once: AtomicBool,
    constructors: AtomicUsize,
    scans: AtomicUsize,
    executions: AtomicUsize,
    live: AtomicUsize,
    entered: AtomicBool,
    release: AtomicBool,
    stops: AtomicUsize,
    final_checks: AtomicUsize,
    source_checks: AtomicUsize,
    planning_bytes: usize,
    mode: Mode,
    previous_context: std::sync::Mutex<Option<JobExecutionContext>>,
}
impl Probe {
    fn new(mode: Mode, planning_bytes: usize) -> Self {
        Self {
            once: AtomicBool::new(true),
            constructors: AtomicUsize::new(0),
            scans: AtomicUsize::new(0),
            executions: AtomicUsize::new(0),
            live: AtomicUsize::new(0),
            entered: AtomicBool::new(false),
            release: AtomicBool::new(false),
            stops: AtomicUsize::new(0),
            final_checks: AtomicUsize::new(0),
            source_checks: AtomicUsize::new(0),
            planning_bytes,
            mode,
            previous_context: std::sync::Mutex::new(None),
        }
    }
}
struct ReleaseOnDrop(Arc<Probe>);
impl Drop for ReleaseOnDrop {
    fn drop(&mut self) {
        self.0.release.store(true, Ordering::SeqCst);
    }
}

// The selected std ArcInner has two AtomicUsize fields followed by T.
// These test-native source captures/wrappers are prepaid, not hidden inside
// the ordinary opaque DataFusion/Tokio task-bookkeeping exclusion.
fn arc_bytes<T>() -> usize {
    Layout::new::<[AtomicUsize; 2]>()
        .extend(Layout::new::<T>())
        .unwrap()
        .0
        .pad_to_align()
        .size()
}
fn paid(planning: &QueryPlanningOwner, bytes: usize) -> PlanningLease {
    planning.reserve(bytes).unwrap()
}
struct Binding {
    session: String,
    runtime: Weak<RuntimeEnv>,
    pool: Weak<dyn MemoryPool>,
    options: Weak<ConfigOptions>,
    task: Weak<TaskContext>,
    planning: QueryPlanningOwner,
    stopped: AtomicBool,
    probe: Arc<Probe>,
    _paid: PlanningLease,
}
impl Binding {
    fn check(&self, actual: &Arc<TaskContext>, executing: bool) -> EngineResult<()> {
        self.planning
            .validate_resource_context(actual)
            .map_err(|_| DataFusionError::Execution("foreign Query resources".into()))?;
        let _temporary = paid(&self.planning, SESSION_ID_BYTES);
        assert_eq!(actual.session_id(), self.session);
        assert!(Weak::ptr_eq(
            &self.runtime,
            &Arc::downgrade(&actual.runtime_env())
        ));
        assert!(Weak::ptr_eq(
            &self.pool,
            &Arc::downgrade(actual.memory_pool())
        ));
        assert!(Weak::ptr_eq(
            &self.options,
            &Arc::downgrade(actual.session_config().options()),
        ));
        if executing {
            assert!(Weak::ptr_eq(&self.task, &Arc::downgrade(actual)));
        }
        Ok(())
    }
    fn stop(&self) {
        if !self.stopped.swap(true, Ordering::SeqCst) {
            self.probe.stops.fetch_add(1, Ordering::SeqCst);
        }
    }
}
struct BindingAttempt {
    binding: Arc<Binding>,
    transferred: bool,
}
impl Drop for BindingAttempt {
    fn drop(&mut self) {
        if !self.transferred {
            self.binding.stop();
        }
    }
}
struct TaskObservation(Arc<Probe>);
impl Drop for TaskObservation {
    fn drop(&mut self) {
        self.0.live.fetch_sub(1, Ordering::SeqCst);
    }
}
struct TaskCapture {
    context: JobExecutionContext,
    binding: Arc<Binding>,
    _paid: PlanningLease,
    // Observe cleanup after its actual native captures and lease are dropped.
    _observed: TaskObservation,
}
impl TaskCapture {
    fn new(binding: &Arc<Binding>, context: &JobExecutionContext) -> Self {
        let permit = paid(&binding.planning, std::mem::size_of::<Self>());
        binding.probe.live.fetch_add(1, Ordering::SeqCst);
        Self {
            context: context.clone(),
            binding: Arc::clone(binding),
            _paid: permit,
            _observed: TaskObservation(Arc::clone(&binding.probe)),
        }
    }
    fn run(self) {
        self.context.authorize_read_attempt().unwrap();
        self.binding
            .probe
            .source_checks
            .fetch_add(1, Ordering::SeqCst);
        self.binding.probe.entered.store(true, Ordering::SeqCst);
        while !self.binding.probe.release.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(1));
        }
        // Taking the entire capture by value keeps its original lease and
        // last cleanup observation through the queued/running closure.
        if !self.binding.stopped.load(Ordering::SeqCst) {
            self.context.authorize_read_attempt().unwrap();
            self.binding
                .probe
                .source_checks
                .fetch_add(1, Ordering::SeqCst);
        }
    }
}

struct PreparationAdapter {
    inner: Arc<dyn DefaultFormatAdapter>,
    probe: Arc<Probe>,
}
impl DefaultFormatAdapter for PreparationAdapter {
    fn contribution(&self, platform: &PlatformIdentity) -> AdapterContribution {
        self.inner.contribution(platform)
    }
    fn execute(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        self.inner.execute(job, context)
    }
    fn table_provider(
        &self,
        id: &str,
        request: QueryTableRequest<'_>,
    ) -> Result<QueryTable, AdapterFailure> {
        if !self.probe.once.swap(false, Ordering::SeqCst) {
            if let Some(previous) = self.probe.previous_context.lock().unwrap().take() {
                let job = request
                    .query_job
                    .as_ref()
                    .expect("next actual ordinary Query Job");
                job.validate(request.task_context, &request.context)
                    .unwrap();
                assert_eq!(
                    job.validate(request.task_context, &previous)
                        .unwrap_err()
                        .code,
                    "queryAccountInvalid"
                );
                // Only a negative fixture retains the previous real context;
                // it drops here before the next table is constructed.
                drop(previous);
            }
            return self.inner.table_provider(id, request);
        }
        *self.probe.previous_context.lock().unwrap() = Some(request.context.clone());
        let job = request
            .query_job
            .as_ref()
            .expect("actual ordinary Query Job");
        assert_eq!(
            job.task_session_id_bytes(),
            request.task_context.session_id().len()
        );
        let task_owners = Arc::strong_count(request.task_context);
        job.validate(request.task_context, &request.context)
            .unwrap();
        assert_eq!(Arc::strong_count(request.task_context), task_owners);
        // Negative fixture: same resources/config still do not make a new
        // Task allocation the original executing Arc. Never used for work.
        let foreign = Arc::new(TaskContext::new(
            None,
            request.task_context.session_id(),
            request.task_context.session_config().clone(),
            Default::default(),
            Default::default(),
            Default::default(),
            Default::default(),
            request.task_context.runtime_env(),
        ));
        assert_eq!(
            job.validate(&foreign, &request.context).unwrap_err().code,
            "queryAccountInvalid"
        );
        drop(foreign);
        assert_eq!(job.session_id(), id);
        assert_eq!(job.window_id(), request.window_id);
        assert!(job.account().belongs_to(job.job_id()));
        let planning = QueryPlanningOwner::admit(request.task_context, self.probe.planning_bytes)
            .map_err(|_| AdapterFailure::new("queryMemoryExhausted", "binding"))?;
        assert_eq!(request.task_context.memory_pool().name(), "QueryMemoryPool");
        request.context.authorize_read_attempt()?;
        let permit = paid(&planning, arc_bytes::<Binding>() + SESSION_ID_BYTES);
        let session = request.task_context.session_id();
        assert_eq!(session.capacity(), SESSION_ID_BYTES);
        let binding = Arc::new(Binding {
            session,
            runtime: Arc::downgrade(&request.task_context.runtime_env()),
            pool: Arc::downgrade(request.task_context.memory_pool()),
            options: Arc::downgrade(request.task_context.session_config().options()),
            task: Arc::downgrade(request.task_context),
            planning,
            stopped: AtomicBool::new(false),
            probe: Arc::clone(&self.probe),
            _paid: permit,
        });
        self.probe.constructors.fetch_add(1, Ordering::SeqCst);
        let _attempt_paid = paid(&binding.planning, std::mem::size_of::<BindingAttempt>());
        let mut attempt = BindingAttempt {
            binding: Arc::clone(&binding),
            transferred: false,
        };
        let runtime = request.query_runtime;
        let context = request.context.clone();
        let mut table = self.inner.table_provider(id, request)?;
        if matches!(
            self.probe.mode,
            Mode::BindError | Mode::BindPanic | Mode::BindCancel | Mode::PlanningError
        ) {
            // Capture ownership exists before scheduling. A queued async future
            // and a running blocking task both remain on this actual runtime.
            let queued = TaskCapture::new(&binding, &context);
            runtime.spawn(async move {
                let _capture = queued;
                std::future::pending::<()>().await;
            });
            let running = TaskCapture::new(&binding, &context);
            runtime.spawn_blocking(move || running.run());
            runtime.block_on(async {
                while !self.probe.entered.load(Ordering::SeqCst) {
                    tokio::task::yield_now().await;
                }
                if self.probe.mode == Mode::BindCancel {
                    context.cancelled().await;
                }
            });
            match self.probe.mode {
                Mode::BindError => return Err(AdapterFailure::new("bindingFailed", "metadata")),
                Mode::BindPanic => panic!("binding panic after real scheduled work"),
                Mode::BindCancel => return Err(AdapterFailure::canceled()),
                _ => {}
            }
        }
        if self.probe.mode == Mode::InvalidMetadata {
            table.metadata[0].name = "data";
        }
        let provider_paid = paid(&binding.planning, arc_bytes::<PreparationTable>());
        table.provider = Arc::new(PreparationTable {
            inner: table.provider,
            binding: Arc::clone(&binding),
            _paid: provider_paid,
        });
        let guard_paid = paid(&binding.planning, arc_bytes::<PreparationGuard>());
        table.guard = Arc::new(PreparationGuard {
            inner: table.guard,
            binding,
            _paid: guard_paid,
        });
        attempt.transferred = true;
        Ok(table)
    }
    fn project_retained(
        &self,
        request: RetainedProjectionRequest,
    ) -> Result<AdapterResult, AdapterFailure> {
        self.inner.project_retained(request)
    }
    fn release_session(&self, id: &str) {
        self.inner.release_session(id);
    }
    fn release_owner(&self, owner: &OwnerReference) {
        self.inner.release_owner(owner);
    }
    fn revoke_connection_revision(&self, revision: &str) -> Result<(), AdapterFailure> {
        self.inner.revoke_connection_revision(revision)
    }
}

struct PreparationTable {
    inner: Arc<dyn TableProvider>,
    binding: Arc<Binding>,
    _paid: PlanningLease,
}
impl std::fmt::Debug for PreparationTable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PreparationTable")
    }
}
impl TableProvider for PreparationTable {
    fn schema(&self) -> datafusion::arrow::datatypes::SchemaRef {
        self.inner.schema()
    }
    fn table_type(&self) -> TableType {
        self.inner.table_type()
    }
    fn scan<'life0, 'life1, 'life2, 'life3, 'async_trait>(
        &'life0 self,
        state: &'life1 dyn Session,
        projection: Option<&'life2 Vec<usize>>,
        filters: &'life3 [Expr],
        limit: Option<usize>,
    ) -> Pin<Box<dyn Future<Output = EngineResult<Arc<dyn ExecutionPlan>>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        'life1: 'async_trait,
        'life2: 'async_trait,
        'life3: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move {
            self.binding.check(&state.task_ctx(), false)?;
            self.binding.probe.scans.fetch_add(1, Ordering::SeqCst);
            let inner = self.inner.scan(state, projection, filters, limit).await?;
            let permit = paid(&self.binding.planning, arc_bytes::<PreparationExec>());
            Ok(Arc::new(PreparationExec {
                inner,
                binding: Arc::clone(&self.binding),
                _paid: permit,
            }) as Arc<dyn ExecutionPlan>)
        })
    }
}
struct PreparationExec {
    inner: Arc<dyn ExecutionPlan>,
    binding: Arc<Binding>,
    _paid: PlanningLease,
}
impl std::fmt::Debug for PreparationExec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PreparationExec")
    }
}
impl DisplayAs for PreparationExec {
    fn fmt_as(&self, _: DisplayFormatType, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PreparationExec")
    }
}
impl ExecutionPlan for PreparationExec {
    fn name(&self) -> &str {
        "PreparationExec"
    }
    fn apply_expressions(
        &self,
        f: &mut dyn FnMut(
            &Arc<dyn datafusion::physical_expr::PhysicalExpr>,
        )
            -> EngineResult<datafusion::common::tree_node::TreeNodeRecursion>,
    ) -> EngineResult<datafusion::common::tree_node::TreeNodeRecursion> {
        self.inner.apply_expressions(f)
    }
    fn properties(&self) -> &Arc<PlanProperties> {
        self.inner.properties()
    }
    fn children(&self) -> Vec<&Arc<dyn ExecutionPlan>> {
        vec![&self.inner]
    }
    fn with_new_children(
        self: Arc<Self>,
        children: Vec<Arc<dyn ExecutionPlan>>,
    ) -> EngineResult<Arc<dyn ExecutionPlan>> {
        let [inner]: [Arc<dyn ExecutionPlan>; 1] = children
            .try_into()
            .map_err(|_| DataFusionError::Internal("one child required".into()))?;
        let permit = paid(&self.binding.planning, arc_bytes::<Self>());
        Ok(Arc::new(Self {
            inner,
            binding: Arc::clone(&self.binding),
            _paid: permit,
        }))
    }
    fn execute(
        &self,
        partition: usize,
        context: Arc<TaskContext>,
    ) -> EngineResult<SendableRecordBatchStream> {
        assert!(Weak::ptr_eq(&self.binding.task, &Arc::downgrade(&context)));
        self.binding.check(&context, true)?;
        self.binding.probe.executions.fetch_add(1, Ordering::SeqCst);
        self.inner.execute(partition, context)
    }
}
struct PreparationGuard {
    inner: Arc<dyn QueryTableGuard>,
    binding: Arc<Binding>,
    _paid: PlanningLease,
}
impl QueryTableGuard for PreparationGuard {
    fn retained_value_owner(&self) -> Option<prisena_query::RetainedValueOwner> {
        self.inner.retained_value_owner()
    }

    fn request_stop(&self) {
        self.binding.stop();
        self.inner.request_stop();
    }
    fn validate_after_execution(&self) -> GuardFuture<'_> {
        Box::pin(async move {
            self.binding
                .probe
                .final_checks
                .fetch_add(1, Ordering::SeqCst);
            self.inner.validate_after_execution().await?;
            if self.binding.probe.mode == Mode::FinalFailure {
                return Err(AdapterFailure::new("sourceChanged", "final-fence"));
            }
            Ok(())
        })
    }
    fn explain_failure(&self, code: &str, subject: &str) -> AdapterFailure {
        self.inner.explain_failure(code, subject)
    }
}

#[test]
fn preparation_guard_forwards_original_value_hold_without_keeping_its_binding() {
    use datafusion::prelude::SessionContext;
    use prisena_query::RetainedValueOwner;

    struct Values {
        _paid: PlanningLease,
    }
    struct Inner {
        values: RetainedValueOwner,
    }
    impl QueryTableGuard for Inner {
        fn retained_value_owner(&self) -> Option<RetainedValueOwner> {
            Some(self.values.clone())
        }
        fn validate_after_execution(&self) -> GuardFuture<'_> {
            Box::pin(async { Ok(()) })
        }
        fn explain_failure(&self, code: &str, subject: &str) -> AdapterFailure {
            AdapterFailure::new(code, subject)
        }
    }
    let context = SessionContext::new();
    let task = context.task_ctx();
    let pool = Arc::clone(task.memory_pool());
    let task_weak = Arc::downgrade(&task);
    let runtime_weak = Arc::downgrade(&task.runtime_env());
    let planning = QueryPlanningOwner::admit(&task, TEST_PLANNING_BYTES).unwrap();
    let values = Arc::new(Values {
        _paid: paid(&planning, arc_bytes::<Values>()),
    });
    let values_weak = Arc::downgrade(&values);
    let binding = Arc::new(Binding {
        session: task.session_id(),
        runtime: runtime_weak.clone(),
        pool: Arc::downgrade(&pool),
        options: Arc::downgrade(task.session_config().options()),
        task: Arc::downgrade(&task),
        planning: planning.clone(),
        stopped: AtomicBool::new(false),
        probe: Arc::new(Probe::new(Mode::Rows, TEST_PLANNING_BYTES)),
        _paid: paid(&planning, arc_bytes::<Binding>() + SESSION_ID_BYTES),
    });
    let binding_weak = Arc::downgrade(&binding);
    let guard = PreparationGuard {
        inner: Arc::new(Inner {
            values: RetainedValueOwner::from_arc(values),
        }),
        binding,
        _paid: paid(
            &planning,
            arc_bytes::<PreparationGuard>() + arc_bytes::<Inner>(),
        ),
    };
    let forwarded = guard
        .retained_value_owner()
        .expect("wrapper forwards inner Some");
    drop(guard);
    drop(planning);
    drop(task);
    drop(context);
    assert!(
        binding_weak.upgrade().is_none(),
        "value hold does not keep the source binding"
    );
    assert!(task_weak.upgrade().is_none());
    assert!(runtime_weak.upgrade().is_none());
    assert!(values_weak.upgrade().is_some());
    assert_eq!(pool.reserved(), TEST_PLANNING_BYTES);
    drop(forwarded);
    assert!(values_weak.upgrade().is_none());
    assert_eq!(pool.reserved(), 0);
}

fn hosted(probe: &Arc<Probe>) -> HostedPlugin {
    HostedPlugin::start_with_adapter("parquet", |inner| {
        Arc::new(PreparationAdapter {
            inner,
            probe: Arc::clone(probe),
        })
    })
}
fn submit(
    hosted: &HostedPlugin,
    session: &str,
    sql: &str,
    threads: i64,
    local_limit: Option<i64>,
    policy: FrozenHostJobPolicy,
) -> String {
    let declaration = hosted
        .workbench
        .session_query_declaration("parquet.query", session)
        .unwrap();
    let mut settings = default_query_settings_v1(&declaration);
    for setting in &mut settings.values {
        match setting {
            QuerySettingValueV1::Integer { key, value } if key == "queryEngine.executorThreads" => {
                *value = threads
            }
            QuerySettingValueV1::NullableInteger { key, value }
                if key == "queryEngine.memoryLimitMib" =>
            {
                *value = local_limit
            }
            _ => {}
        }
    }
    let prepared = hosted
        .workbench
        .prepare_session_query_with_settings(
            "parquet.query",
            session,
            PrivateFormatPayload::new(
                serde_json::to_vec(
                    &serde_json::json!({"sql":sql,"captureProfile":{"runtimeMetrics":"collect"}}),
                )
                .unwrap(),
            )
            .unwrap(),
            settings,
            policy,
        )
        .unwrap();
    hosted.workbench.submit_prepared(prepared).unwrap()
}
fn next_count(hosted: &HostedPlugin, session: &str) {
    let frame = hosted.query(session, "SELECT COUNT(*) FROM data");
    let batches = decode_frame(&frame).2;
    assert_eq!(
        batches[0]
            .column(0)
            .as_any()
            .downcast_ref::<datafusion::arrow::array::Int64Array>()
            .unwrap()
            .value(0),
        6000
    );
    assert!(
        hosted.connection.is_live(),
        "the real account close must have succeeded"
    );
}

#[test]
fn native_binding_uses_one_actual_session_task_pool_and_frozen_options_through_self_join() {
    for threads in [1, 2] {
        let probe = Arc::new(Probe::new(Mode::Rows, TEST_PLANNING_BYTES));
        let hosted = hosted(&probe);
        let session = hosted.open_demo();
        let job = submit(
            &hosted,
            &session,
            "SELECT COUNT(*) FROM data a JOIN data b ON a.trip_id = b.trip_id",
            threads,
            None,
            HostedPlugin::policy(),
        );
        let _result = hosted.claim_succeeded_query(&job);
        assert_eq!(probe.constructors.load(Ordering::SeqCst), 1);
        assert_eq!(probe.scans.load(Ordering::SeqCst), 2);
        assert!(probe.executions.load(Ordering::SeqCst) >= 2);
        assert_eq!(probe.final_checks.load(Ordering::SeqCst), 1);
        assert_eq!(probe.stops.load(Ordering::SeqCst), 1);
        next_count(&hosted, &session);
    }
}

#[test]
fn real_local_and_worker_cohort_admission_refuse_before_binding_constructors() {
    for cohort in [false, true] {
        let probe = Arc::new(Probe::new(Mode::Rows, 256 * 1024 * 1024 + 1));
        let hosted = hosted(&probe);
        let session = hosted.open_demo();
        let policy = if cohort {
            let settings = WorkerJobSettingsV1 {
                query_memory_mib: Some(256),
                ..WorkerJobSettingsV1::default()
            };
            hosted
                .connection
                .apply_worker_job_settings(1, settings)
                .unwrap();
            FrozenHostJobPolicy::new(1, settings, WorkerOpenReadPolicyV1::default()).unwrap()
        } else {
            HostedPlugin::policy()
        };
        let job = submit(
            &hosted,
            &session,
            "SELECT COUNT(*) FROM data",
            1,
            (!cohort).then_some(256),
            policy,
        );
        let snapshot = hosted.wait_terminal(&job);
        assert_eq!(state(&snapshot), JobState::Failed, "{snapshot:?}");
        assert_eq!(
            failure_code(&snapshot).as_deref(),
            Some("queryMemoryExhausted")
        );
        assert_eq!(probe.constructors.load(Ordering::SeqCst), 0);
        let next = submit(
            &hosted,
            &session,
            "SELECT COUNT(*) FROM data",
            1,
            None,
            policy,
        );
        let _next = hosted.claim_succeeded_query(&next);
        assert!(hosted.connection.is_live());
    }
}

#[test]
fn binding_error_panic_cancel_and_planning_failure_stop_then_join_actual_runtime_work() {
    for mode in [
        Mode::BindError,
        Mode::BindPanic,
        Mode::BindCancel,
        Mode::PlanningError,
    ] {
        let probe = Arc::new(Probe::new(mode, TEST_PLANNING_BYTES));
        let hosted = hosted(&probe);
        let session = hosted.open_demo();
        let other = hosted
            ._process
            .create_workbench("preparation-next-window")
            .unwrap();
        let next_session = open_in(
            &other,
            "parquet.open.v1",
            "preparation-next-open",
            &demo_fixture(),
            b"{}",
        )
        .unwrap()
        .0;
        let sql = if mode == Mode::PlanningError {
            "SELECT missing_column FROM data"
        } else {
            "SELECT COUNT(*) FROM data"
        };
        // Release blocked work before any harness owner joins during unwind.
        let _release = ReleaseOnDrop(Arc::clone(&probe));
        let job = hosted.submit_query(&session, sql);
        let deadline = Instant::now() + Duration::from_secs(5);
        while !probe.entered.load(Ordering::SeqCst) {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(1));
        }
        if mode == Mode::BindCancel {
            hosted.workbench.cancel_job(&job).unwrap();
        }
        while probe.stops.load(Ordering::SeqCst) == 0 {
            assert!(
                Instant::now() < deadline,
                "binding/planning stop was not requested"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(probe.live.load(Ordering::SeqCst) > 0);
        let snapshot = hosted.workbench.poll_job(&job).unwrap().unwrap();
        assert!(matches!(
            state(&snapshot),
            JobState::Running | JobState::Canceling
        ));
        let next = other.submit_session_query(
            "parquet.query", &next_session,
            PrivateFormatPayload::new(br#"{"sql":"SELECT COUNT(*) FROM data","captureProfile":{"runtimeMetrics":"collect"}}"#.to_vec()).unwrap(),
            HostedPlugin::policy(),
        ).unwrap();
        assert_eq!(
            state(&other.poll_job(&next).unwrap().unwrap()),
            JobState::Queued
        );
        probe.release.store(true, Ordering::SeqCst);
        let snapshot = hosted.wait_terminal(&job);
        assert_eq!(
            state(&snapshot),
            if mode == Mode::BindCancel {
                JobState::Canceled
            } else {
                JobState::Failed
            },
            "{snapshot:?}"
        );
        assert_eq!(probe.live.load(Ordering::SeqCst), 0);
        assert_eq!(probe.source_checks.load(Ordering::SeqCst), 1);
        assert_eq!(probe.final_checks.load(Ordering::SeqCst), 0);
        let snapshot = wait_for_in(&other, &next, |snapshot| {
            state(snapshot) == JobState::Succeeded
        });
        let _result = other.fetch_result(&next).unwrap().unwrap();
        other
            .accept_decoded_result(&next, snapshot.result.unwrap())
            .unwrap();
        assert!(hosted.connection.is_live());
        other.fence();
        other.shutdown().unwrap();
    }
}

#[test]
fn metadata_rejection_and_final_source_failure_both_request_stop_and_release_the_real_account() {
    for mode in [Mode::InvalidMetadata, Mode::FinalFailure] {
        let probe = Arc::new(Probe::new(mode, TEST_PLANNING_BYTES));
        let hosted = hosted(&probe);
        let session = hosted.open_demo();
        let job = hosted.submit_query(&session, "SELECT COUNT(*) FROM data");
        let snapshot = hosted.wait_terminal(&job);
        assert_eq!(state(&snapshot), JobState::Failed, "{snapshot:?}");
        assert_eq!(probe.stops.load(Ordering::SeqCst), 1);
        assert_eq!(
            probe.final_checks.load(Ordering::SeqCst),
            usize::from(mode == Mode::FinalFailure)
        );
        next_count(&hosted, &session);
    }
}

#[test]
fn retained_metadata_keeps_its_real_rows_and_write_admission_still_stops_binding() {
    for sql in ["SELECT COUNT(*) AS n FROM pages", "DELETE FROM data"] {
        let probe = Arc::new(Probe::new(Mode::Rows, TEST_PLANNING_BYTES));
        let hosted = hosted(&probe);
        let session = hosted.open_demo();
        let job = hosted.submit_query(&session, sql);
        if sql.starts_with("SELECT") {
            let claimed = hosted.claim_succeeded_query(&job);
            let (header, _, batches) = decode_frame(&claimed.frame);
            assert_eq!(header["tables"], serde_json::json!(["pages"]));
            assert_eq!(
                batches[0]
                    .column(0)
                    .as_any()
                    .downcast_ref::<datafusion::arrow::array::Int64Array>()
                    .unwrap()
                    .value(0),
                888
            );
            assert_eq!(probe.final_checks.load(Ordering::SeqCst), 1);
        } else {
            let snapshot = hosted.wait_terminal(&job);
            assert_eq!(state(&snapshot), JobState::Failed, "{snapshot:?}");
            assert_eq!(
                failure_code(&snapshot).as_deref(),
                Some("queryPlanningFailed")
            );
            assert_eq!(probe.final_checks.load(Ordering::SeqCst), 0);
        }
        assert_eq!(probe.scans.load(Ordering::SeqCst), 0);
        assert_eq!(probe.executions.load(Ordering::SeqCst), 0);
        assert_eq!(probe.stops.load(Ordering::SeqCst), 1);
        next_count(&hosted, &session);
    }
}

/// Fixed test-only catalog aliases over the existing admitted Parquet reader.
/// The existing preparation probe witnesses its original funded controls and
/// actual TaskContext; this is no DuckDB reader or new native P/W qualification.
struct CatalogPreparationAdapter(PreparationAdapter);

impl DefaultFormatAdapter for CatalogPreparationAdapter {
    fn contribution(&self, platform: &PlatformIdentity) -> AdapterContribution {
        let mut contribution = self.0.contribution(platform);
        for query in contribution
            .operations
            .iter_mut()
            .filter_map(|operation| operation.operation.query.as_mut())
        {
            query.table_layout =
                prisena_format_plugin_contract::QueryTableLayoutV1::SchemaQualified;
        }
        contribution
    }
    fn execute(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        let mut result = self.0.execute(job, context)?;
        if result.published_session_id.is_some() {
            use prisena_model::document::{
                DocumentQueryCatalogTableV1, DocumentQueryCatalogV1, OpenDocumentResultV1,
                QueryRelationV1,
            };
            let mut open: OpenDocumentResultV1 =
                serde_json::from_slice(&result.private_result).unwrap();
            open.overview.query_columns.clear();
            open.overview.query_tables.clear();
            open.overview.query_catalog = Some(DocumentQueryCatalogV1 {
                tables: ["left", "right"]
                    .into_iter()
                    .map(|schema| DocumentQueryCatalogTableV1 {
                        relation: QueryRelationV1 {
                            schema: schema.into(),
                            table: "data".into(),
                        },
                        columns: vec![],
                    })
                    .collect(),
                default_table: None,
            });
            open.validate().unwrap();
            result.private_result = serde_json::to_vec(&open).unwrap().into();
        }
        Ok(result)
    }
    fn query_binding(
        &self,
        session: &str,
        request: QueryTableRequest<'_>,
    ) -> Result<QueryBinding, AdapterFailure> {
        assert!(
            !request
                .task_context
                .session_config()
                .options()
                .catalog
                .information_schema
        );
        let table = self.0.table_provider(session, request)?;
        Ok(QueryBinding::Schemas(QueryCatalog {
            tables: ["left", "right"]
                .into_iter()
                .map(|schema| SchemaQueryTable {
                    schema: schema.into(),
                    table: "data".into(),
                    provider: Arc::clone(&table.provider),
                })
                .collect(),
            source_revision: table.source_revision,
            revision_id: table.revision_id,
            binding_profile_id: table.binding_profile_id,
            guard: table.guard,
        }))
    }
    fn project_retained(
        &self,
        request: RetainedProjectionRequest,
    ) -> Result<AdapterResult, AdapterFailure> {
        self.0.project_retained(request)
    }
    fn release_session(&self, id: &str) {
        self.0.release_session(id);
    }
    fn release_owner(&self, owner: &OwnerReference) {
        self.0.release_owner(owner);
    }
    fn revoke_connection_revision(&self, revision: &str) -> Result<(), AdapterFailure> {
        self.0.revoke_connection_revision(revision)
    }
}

fn hosted_catalog(probe: &Arc<Probe>) -> HostedPlugin {
    let compiled = crate::plugin_factories::COMPILED
        .iter()
        .find(|plugin| plugin.manifest.id == "parquet")
        .unwrap();
    let manifest = prisena_plugin_sdk::plugin::PluginManifest {
        query_table_layout: prisena_format_plugin_contract::QueryTableLayoutV1::SchemaQualified,
        ..compiled.manifest
    };
    let native = (compiled.create)(Arc::new(
        prisena_plugin_sdk::session_admission::SessionAdmission::default(),
    ));
    let adapter = Arc::new(CatalogPreparationAdapter(PreparationAdapter {
        inner: native,
        probe: Arc::clone(probe),
    }));
    let assembly =
        crate::adapter::assemble_worker(&native_platform(), adapter, Some(&manifest)).unwrap();
    HostedPlugin::serve("parquet", manifest.provider_id(), assembly, None)
}

#[test]
fn schema_catalog_join_uses_actual_job_context_source_guard_and_account_close() {
    let probe = Arc::new(Probe::new(Mode::Rows, TEST_PLANNING_BYTES));
    let hosted = hosted_catalog(&probe);
    let session = hosted.open_demo();
    let job = hosted.submit_query(
        &session,
        "SELECT COUNT(*) FROM \"left\".data a JOIN \"right\".data b ON a.trip_id=b.trip_id",
    );
    let claimed = hosted.claim_succeeded_query(&job);
    let (header, _, batches) = decode_frame(&claimed.frame);
    assert_eq!(
        header["tables"],
        serde_json::json!(["\"left\".\"data\"", "\"right\".\"data\""])
    );
    assert_eq!(
        batches[0]
            .column(0)
            .as_any()
            .downcast_ref::<datafusion::arrow::array::Int64Array>()
            .unwrap()
            .value(0),
        6000
    );
    assert_eq!(probe.constructors.load(Ordering::SeqCst), 1);
    assert_eq!(probe.scans.load(Ordering::SeqCst), 2);
    assert!(probe.executions.load(Ordering::SeqCst) >= 2);
    assert_eq!(probe.final_checks.load(Ordering::SeqCst), 1);
    assert_eq!(probe.stops.load(Ordering::SeqCst), 1);
    assert!(
        hosted.connection.is_live(),
        "the real Query account closed at zero"
    );
}

#[test]
fn canceling_a_genuine_schema_catalog_join_drains_the_actual_job_and_preserves_its_connection() {
    let probe = Arc::new(Probe::new(Mode::Rows, TEST_PLANNING_BYTES));
    let hosted = hosted_catalog(&probe);
    let session = hosted.open_demo();
    let job = hosted.submit_query(&session, "SELECT SUM(sqrt(CAST(a.trip_id AS DOUBLE)*CAST(b.trip_id AS DOUBLE)*CAST(c.trip_id AS DOUBLE))) FROM \"left\".data a CROSS JOIN \"right\".data b CROSS JOIN \"left\".data c");
    let deadline = Instant::now() + Duration::from_secs(10);
    while probe.executions.load(Ordering::SeqCst) < 3 {
        assert!(
            Instant::now() < deadline,
            "the real catalog JOIN did not execute all scans"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    hosted.workbench.cancel_job(&job).unwrap();
    assert_eq!(state(&hosted.wait_terminal(&job)), JobState::Canceled);
    assert_eq!(probe.constructors.load(Ordering::SeqCst), 1);
    assert_eq!(probe.final_checks.load(Ordering::SeqCst), 0);
    assert_eq!(probe.stops.load(Ordering::SeqCst), 1);
    assert!(
        hosted.connection.is_live(),
        "all actual Query owners drained before account close"
    );
    let next = hosted.query(&session, "SELECT COUNT(*) FROM \"right\".data");
    assert_eq!(
        decode_frame(&next).2[0]
            .column(0)
            .as_any()
            .downcast_ref::<datafusion::arrow::array::Int64Array>()
            .unwrap()
            .value(0),
        6000
    );
}
