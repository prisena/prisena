//! The adapter a Worker process serves, and what a plugin hands the
//! runtime's Query service.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use async_trait::async_trait;
use datafusion::arrow::datatypes::SchemaRef;
use datafusion::arrow::error::ArrowError;
use datafusion::arrow::record_batch::RecordBatch;
use datafusion::catalog::{Session, TableProvider};
use datafusion::datasource::TableType;
use datafusion::datasource::memory::MemorySourceConfig;
use datafusion::error::DataFusionError;
use datafusion::logical_expr::Expr;
use datafusion::physical_plan::ExecutionPlan;
use prisena_format_plugin_contract::PlatformIdentity;
use prisena_format_plugin_contract::grpc_wire::OwnerReference;
use prisena_format_worker_runtime::{
    AdapterCredential, AdapterFailure, AdapterJob, AdapterResult, AdapterSourceAuthority,
    JobExecutionContext, RetainedProjectionRequest,
};

use crate::catalog::AdapterContribution;

/// Coarse, data-free phases reported with `JobExecutionContext::report_timing`.
/// The runtime owns the context and terminal merge; the SDK exposes its closed
/// adapter vocabulary without letting plugins report scheduler queue wait.
pub use prisena_format_worker_runtime::WorkerTimingStage;

/// The same already-admitted value-only hold used by shared Query retention.
/// Re-exporting adds no wrapper, allocation, payment or source authority.
pub use prisena_query::RetainedValueOwner;

/// What the runtime hands an adapter to bind one Query to its Session: the
/// Job's owner Window, its delegated source authority and fresh credential,
/// and the Job context that gates every source read.
pub struct QueryTableRequest<'q> {
    pub window_id: String,
    pub source: Option<AdapterSourceAuthority>,
    pub credential: Option<AdapterCredential>,
    pub context: JobExecutionContext,
    /// Borrowed original ordinary-Query Job/account identity. Older adapters
    /// may ignore None; native funded constructors must refuse its absence.
    pub query_job: Option<OrdinaryQueryJob<'q>>,
    /// Borrow the actual retained executing Arc, whose pool/options exist.
    /// Binding may derive its Weak allocation identity; providers/readers must
    /// not retain a strong Task/RuntimeEnv back-reference or create another Task.
    pub task_context: &'q Arc<datafusion::execution::TaskContext>,
    /// The Query's owned runtime, lent to synchronous binding on its blocking
    /// caller. Async metadata work must use this runtime, never a replacement.
    pub query_runtime: &'q tokio::runtime::Runtime,
}

/// Borrowed ordinary-Query identity from the actual Worker binding caller.
/// The Worker verifies its concrete QueryMemoryPool owns this same account
/// before construction. This is not a LocalLiveRead handle or source grant;
/// native binding still checks its Session/window/delegated source and P.
/// No credential, owned String, new account or strong Task clone is stored.
pub struct OrdinaryQueryJob<'q> {
    job_id: &'q str,
    worker_group_id: &'q str,
    process_epoch: &'q str,
    window_id: &'q str,
    session_id: &'q str,
    account: &'q prisena_format_worker_runtime::QueryMemoryAccount,
    task: &'q Arc<datafusion::execution::TaskContext>,
    task_session_id_bytes: usize,
    context: &'q JobExecutionContext,
}
impl<'q> OrdinaryQueryJob<'q> {
    /// Called by the actual Worker after typed pool/account verification.
    /// Borrow the already-dispatched Job; never synthesize a replacement.
    pub fn borrow(
        job: &'q AdapterJob,
        context: &'q JobExecutionContext,
        task: &'q Arc<datafusion::execution::TaskContext>,
        state: &datafusion::execution::context::SessionState,
    ) -> Result<Self, AdapterFailure> {
        let account = job
            .query_memory
            .as_ref()
            .filter(|account| job.local_execution.is_none() && account.belongs_to(&job.job_id))
            .ok_or_else(|| AdapterFailure::new("queryAccountInvalid", "binding"))?;
        context.check_cancelled()?;
        if !Arc::ptr_eq(state.runtime_env(), &task.runtime_env())
            || !Arc::ptr_eq(state.config_options(), task.session_config().options())
        {
            return Err(AdapterFailure::new("queryAccountInvalid", "binding"));
        }
        Ok(Self {
            job_id: &job.job_id,
            worker_group_id: &job.worker_group_id,
            process_epoch: &job.process_epoch,
            window_id: job
                .owner
                .window_id
                .as_deref()
                .ok_or_else(|| AdapterFailure::new("missingOwner", "window"))?,
            session_id: job
                .session_id
                .as_deref()
                .ok_or_else(|| AdapterFailure::new("missingSession", "query"))?,
            account,
            task,
            task_session_id_bytes: state.session_id().len(),
            context,
        })
    }

    /// Validate current allocation/account identity without making resources.
    /// This does not replace native source or Session admission.
    pub fn validate(
        &self,
        task: &Arc<datafusion::execution::TaskContext>,
        context: &JobExecutionContext,
    ) -> Result<(), AdapterFailure> {
        if !Arc::ptr_eq(self.task, task)
            || !self.context.is_same_execution(context)
            || !self.account.belongs_to(self.job_id)
        {
            return Err(AdapterFailure::new("queryAccountInvalid", "binding"));
        }
        context.check_cancelled()
    }

    /// The current dispatched Job identifier.
    pub fn job_id(&self) -> &str {
        self.job_id
    }
    /// The current Worker group identifier; not a resource account.
    pub fn worker_group_id(&self) -> &str {
        self.worker_group_id
    }
    /// The current process epoch; not a source Revision.
    pub fn process_epoch(&self) -> &str {
        self.process_epoch
    }
    /// The original Job owner Window that native binding must match.
    pub fn window_id(&self) -> &str {
        self.window_id
    }
    /// The original Query target Session that native binding must match.
    pub fn session_id(&self) -> &str {
        self.session_id
    }
    /// Exact UTF-8 length borrowed from the same prepared SessionState at the
    /// actual Task construction/binding point. This supplies no source, pool
    /// or Session authority and allocates no String. A source copying that
    /// immutable Task identifier prepays this size and verifies its copy.
    pub fn task_session_id_bytes(&self) -> usize {
        self.task_session_id_bytes
    }
    /// Borrow the original scheduler account without creating or cloning it.
    pub fn account(&self) -> &prisena_format_worker_runtime::QueryMemoryAccount {
        self.account
    }
}

pub type GuardFuture<'a> = Pin<Box<dyn Future<Output = Result<(), AdapterFailure>> + Send + 'a>>;

/// The plugin's hold on the source reads of one Query.
pub trait QueryTableGuard: Send + Sync {
    /// Stop registration/new reads on every outcome, including planning failure
    /// and unwind. Idempotent and nonblocking; shutdown still joins actual work.
    /// This must not claim or mint a successful final-verification token.
    fn request_stop(&self) {}

    /// An independently admitted value-only hold for this Query's retained
    /// schema/results, acquired before SQL/planning and kept through IPC encoding.
    /// Clone the original payment/value allocation; do not return the guard or a
    /// source, TaskContext, Session or runtime. This neither waits for sources
    /// nor funds arbitrary escaped bare Arrow aliases (ADR-0222).
    fn retained_value_owner(&self) -> Option<RetainedValueOwner> {
        None
    }

    /// Final format-native Revision validation after the plan fully drained.
    fn validate_after_execution(&self) -> GuardFuture<'_>;

    /// The source failure that explains an engine error, when the plugin
    /// recorded one; otherwise the given failure.
    fn explain_failure(&self, code: &str, subject: &str) -> AdapterFailure;
}

/// A table whose rows come from retained memory and need no source guard.
pub struct UnguardedTable;

impl QueryTableGuard for UnguardedTable {
    fn validate_after_execution(&self) -> GuardFuture<'_> {
        Box::pin(async { Ok(()) })
    }

    fn explain_failure(&self, code: &str, subject: &str) -> AdapterFailure {
        AdapterFailure::new(code, subject)
    }
}

/// One more table a plugin registers beside `data` for its Session's Query:
/// metadata the Session retained, read with no source I/O, such as Parquet's
/// `row_groups`. Its name is a lowercase SQL identifier other than `data`
/// (`prisena_model::document::valid_query_table_name`); the executor refuses
/// a Query whose tables break that. The plugin's Open states the same tables
/// with [`crate::document_support::query_tables`].
pub struct MetadataTable {
    pub name: &'static str,
    pub provider: Arc<dyn TableProvider>,
}

/// A metadata table whose one batch is built from retained memory only when
/// a Query's plan scans it, so a Query that never names the table pays
/// nothing for it. The plan reads the batch in slices of the Query's batch
/// size, which share its buffers.
pub struct RetainedTable {
    schema: SchemaRef,
    build: RetainedBuild,
}

/// How a [`RetainedTable`] builds its batch for one scan.
enum RetainedBuild {
    /// Every column; the plan applies the scan's projection.
    Whole(Arc<dyn Fn() -> Result<RecordBatch, ArrowError> + Send + Sync>),
    /// Only the columns the scan projects, in its order.
    Projected(ProjectedBuild),
}

type ProjectedBuild = Arc<dyn Fn(&[usize]) -> Result<RecordBatch, ArrowError> + Send + Sync>;

impl RetainedTable {
    /// A table built whole for every scan.
    pub fn new(
        schema: SchemaRef,
        build: impl Fn() -> Result<RecordBatch, ArrowError> + Send + Sync + 'static,
    ) -> Self {
        Self {
            schema,
            build: RetainedBuild::Whole(Arc::new(build)),
        }
    }

    /// A table that builds only what a scan projects: `build` gets the
    /// projection's schema indices (every index when the scan projects
    /// none) and returns those columns, in that order, of every row, so its
    /// batch's schema is `schema`'s projection. An empty projection still
    /// has the table's rows, as a `COUNT(*)` needs. The plan reads that
    /// batch exactly as it reads a whole one.
    pub fn projected(
        schema: SchemaRef,
        build: impl Fn(&[usize]) -> Result<RecordBatch, ArrowError> + Send + Sync + 'static,
    ) -> Self {
        Self {
            schema,
            build: RetainedBuild::Projected(Arc::new(build)),
        }
    }
}

impl std::fmt::Debug for RetainedTable {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RetainedTable")
            .field("schema", &self.schema)
            .finish_non_exhaustive()
    }
}

#[async_trait]
impl TableProvider for RetainedTable {
    fn schema(&self) -> SchemaRef {
        Arc::clone(&self.schema)
    }

    fn table_type(&self) -> TableType {
        TableType::Base
    }

    async fn scan(
        &self,
        state: &dyn Session,
        projection: Option<&Vec<usize>>,
        _filters: &[Expr],
        _limit: Option<usize>,
    ) -> datafusion::error::Result<Arc<dyn ExecutionPlan>> {
        let (batch, schema, projection) = match &self.build {
            RetainedBuild::Whole(build) => (build()?, self.schema(), projection.cloned()),
            RetainedBuild::Projected(build) => {
                let indices = projection
                    .cloned()
                    .unwrap_or_else(|| (0..self.schema.fields().len()).collect());
                // An index past the schema fails here, as Arrow's projection
                // fails it, before anything is built.
                let schema = Arc::new(self.schema.project(&indices)?);
                let batch = build(&indices)?;
                if batch.schema() != schema {
                    return Err(DataFusionError::Internal(
                        "a retained table built columns its projection did not name".into(),
                    ));
                }
                (batch, schema, None)
            }
        };
        let size = state.config().batch_size().max(1);
        let slices = (0..batch.num_rows())
            .step_by(size)
            .map(|offset| batch.slice(offset, size.min(batch.num_rows() - offset)))
            .collect::<Vec<_>>();
        let plan: Arc<dyn ExecutionPlan> =
            MemorySourceConfig::try_new_exec(&[slices], schema, projection)?;
        Ok(plan)
    }
}

/// One Session registered as the Query table `data`.
pub struct QueryTable {
    pub provider: Arc<dyn TableProvider>,
    /// The tables registered beside `data`, in the order the plugin states them.
    pub metadata: Vec<MetadataTable>,
    /// The Session Revision as the plugin published it; restated in the
    /// result header so a Run names what it read.
    pub source_revision: String,
    /// The same Revision as a bounded wire identifier for the Run envelope.
    pub revision_id: String,
    /// Private binding profile of the Session target.
    pub binding_profile_id: &'static str,
    pub guard: Arc<dyn QueryTableGuard>,
}

/// One native relation, with raw identifier components rather than SQL text.
/// Registration never normalizes or splits these components.
pub struct SchemaQueryTable {
    pub schema: String,
    pub table: String,
    pub provider: Arc<dyn TableProvider>,
}

/// The complete callable relation set of one Session for one Query. Empty
/// catalogs are valid; a producer must fail rather than truncate this set.
pub struct QueryCatalog {
    pub tables: Vec<SchemaQueryTable>,
    pub source_revision: String,
    pub revision_id: String,
    pub binding_profile_id: &'static str,
    /// One aggregate stop/final-source fence covers every registered provider.
    pub guard: Arc<dyn QueryTableGuard>,
}

/// The declaration selects the layout before the actual Query context exists.
/// The runtime admits this matching binding without exposing user SQL.
pub enum QueryBinding {
    Data(QueryTable),
    Schemas(QueryCatalog),
}

/// Frozen engine options for an explicitly compiled local LiveRead context.
/// Local contexts disable disk spill; these are never Query settings or wire data.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LocalExecutionOptions {
    pub executor_threads: u64,
    pub target_partitions: usize,
    pub batch_size: usize,
    pub enforce_batch_size_in_joins: bool,
}

/// The one compiled profile resolved before runtime/account locks exist.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LocalLiveReadProfile {
    pub resources: prisena_format_worker_runtime::LocalExecutionResourceProfile,
    pub execution: LocalExecutionOptions,
}

/// The actual local Job's one centrally owned context, lent on its blocking caller.
/// Native execution must use these resources and retain no context in a Session.
/// Its own stop guard and final source fence remain the producing adapter's duty.
pub struct LocalLiveReadContext<'a> {
    pub session: &'a datafusion::prelude::SessionContext,
    pub task_context: &'a Arc<datafusion::execution::TaskContext>,
    pub runtime: &'a tokio::runtime::Runtime,
    /// Minted by the actual SDK constructor; never captured from a foreign Session.
    pub(crate) origin: &'a crate::local_context::CentralDefaultOrigin<'a>,
}

/// The adapter a Worker process serves: a repository plugin's generated
/// `<Plugin>Plugin` wrapper over its `<Plugin>Functions` implementation, or
/// the Worker's non-shipping lifecycle adapter.
pub trait DefaultFormatAdapter: Send + Sync + 'static {
    fn execute_hdfs_open(
        &self,
        _job: AdapterJob,
        context: JobExecutionContext,
    ) -> prisena_format_worker_runtime::OwnedHdfsOpenOutcome {
        prisena_format_worker_runtime::OwnedHdfsOpenOutcome::Failure(
            context.owned_hdfs_open_failure("unsupported", "reader"),
        )
    }

    fn project_hdfs_retained(
        &self,
        request: RetainedProjectionRequest,
    ) -> prisena_format_worker_runtime::OwnedHdfsProjectionOutcome {
        prisena_format_worker_runtime::OwnedHdfsProjectionOutcome::Failure(
            request.owned_hdfs_projection_failure("unsupported", "reader"),
        )
    }

    /// Selected native factory hooks, implemented only by the typed Parquet root.
    fn install_native_factory_root(
        &self,
        _base: &prisena_format_worker_runtime::NativeFactoryBase<'_>,
    ) -> Result<(), prisena_format_worker_runtime::HdfsExecutionError> {
        Err(prisena_format_worker_runtime::HdfsExecutionError::Authority)
    }

    fn native_factory_root_layouts(
        &self,
    ) -> Result<
        prisena_format_worker_runtime::NativeHdfsBaseSourceLayouts,
        prisena_format_worker_runtime::HdfsExecutionError,
    > {
        Err(prisena_format_worker_runtime::HdfsExecutionError::Authority)
    }

    /// Adopt only the actual generated typed native root under this exact Job.
    fn adopt_hdfs_native_base(
        &self,
        _context: &JobExecutionContext,
        _execution: &prisena_format_worker_runtime::HdfsExecutionHandle,
    ) -> Result<
        prisena_format_worker_runtime::NativeHdfsBaseUse,
        prisena_format_worker_runtime::HdfsExecutionError,
    > {
        Err(prisena_format_worker_runtime::HdfsExecutionError::Authority)
    }

    fn adopt_hdfs_projection_base(
        &self,
        _current: &prisena_format_worker_runtime::RetainedProjectionContext,
    ) -> Result<
        prisena_format_worker_runtime::NativeProjectionBaseUse,
        prisena_format_worker_runtime::HdfsExecutionError,
    > {
        Err(prisena_format_worker_runtime::HdfsExecutionError::Authority)
    }

    /// Independently compiled original-funded Reader Open backend. The
    /// declaration alone creates no profile, source, account or native admission.
    fn hdfs_open_resource_profile(
        &self,
        _operation_key: &str,
    ) -> Option<prisena_format_worker_runtime::HdfsOpenResourceProfile> {
        None
    }

    /// Optional combined compiled LiveRead profile; no production default.
    fn local_live_read_profile(&self, _operation_key: &str) -> Option<LocalLiveReadProfile> {
        None
    }

    /// Execute only explicitly opted local LiveReads using the actual resources.
    /// Stop requesting source work on every outcome and validate the final source
    /// fence before success; runtime join and account-zero are independent gates.
    fn execute_local_live_read(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
        actual: LocalLiveReadContext<'_>,
    ) -> Result<AdapterResult, AdapterFailure> {
        let _ = (job, context, actual);
        Err(AdapterFailure::new("unsupported", "local-live-read"))
    }

    fn contribution(&self, platform: &PlatformIdentity) -> AdapterContribution;

    /// Serve every declared operation except engine-backed ones, which the
    /// shared Query executor runs from [`DefaultFormatAdapter::table_provider`].
    fn execute(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure>;

    /// Bind one retained Session as a DataFusion table for one Query Job.
    /// The runtime owns the `SessionContext`, the read-only SQL guard, the
    /// bounds, cancellation and the result encoding; the plugin supplies only
    /// the table, its Revision and its source guard.
    fn table_provider(
        &self,
        session_id: &str,
        request: QueryTableRequest<'_>,
    ) -> Result<QueryTable, AdapterFailure> {
        let _ = (session_id, request);
        Err(AdapterFailure::new("unsupported", "query"))
    }

    /// Bind a Query's complete native catalog. Existing single-table adapters
    /// retain their `table_provider` implementation through this default.
    fn query_binding(
        &self,
        session_id: &str,
        request: QueryTableRequest<'_>,
    ) -> Result<QueryBinding, AdapterFailure> {
        self.table_provider(session_id, request)
            .map(QueryBinding::Data)
    }

    fn project_retained(
        &self,
        request: RetainedProjectionRequest,
    ) -> Result<AdapterResult, AdapterFailure> {
        let _ = request;
        Err(AdapterFailure::new("unsupported", "projection"))
    }

    fn release_session(&self, _session_id: &str) {}

    /// Consuming native store unlink and physical value destruction only.
    /// A void ordinary release or missing entry cannot authorize success.
    fn release_hdfs_session(
        &self,
        _session_id: &str,
        _original: &prisena_format_worker_runtime::HdfsExecutionHandle,
    ) -> Result<(), prisena_format_worker_runtime::NativeHdfsSessionReleaseError> {
        Err(prisena_format_worker_runtime::NativeHdfsSessionReleaseError::Unsupported)
    }

    fn release_owner(&self, _owner: &OwnerReference) {}

    fn revoke_connection_revision(&self, _connection_revision: &str) -> Result<(), AdapterFailure> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use datafusion::arrow::array::{ArrayRef, UInt64Array};
    use datafusion::arrow::datatypes::{DataType, Field, Schema};
    use datafusion::prelude::{SessionConfig, SessionContext};

    use super::*;
    use crate::plugin_support::current_thread_runtime;

    #[test]
    fn adapter_reexport_is_the_same_query_value_owner_type() {
        assert_eq!(
            std::any::TypeId::of::<RetainedValueOwner>(),
            std::any::TypeId::of::<prisena_query::RetainedValueOwner>(),
        );
        // Both assignments are compile-time identity checks, not conversions.
        // This scalar fixture tests the import path only, not source funding.
        let allocation = Arc::new(());
        let sdk_owner = RetainedValueOwner::from_arc(Arc::clone(&allocation));
        let query_owner: prisena_query::RetainedValueOwner = sdk_owner;
        let round_trip_owner: RetainedValueOwner = query_owner;
        assert_eq!(Arc::strong_count(&allocation), 2);
        drop(round_trip_owner);
        assert_eq!(Arc::strong_count(&allocation), 1);
    }

    #[test]
    fn retained_value_hold_keeps_original_planning_payment_through_empty_encoding() {
        use crate::query_funding::{PlanningLease, QueryPlanningOwner};
        use datafusion::execution::memory_pool::{GreedyMemoryPool, MemoryPool};
        use datafusion::execution::runtime_env::RuntimeEnvBuilder;
        use prisena_query::{RetainedValueOwner, RowRetainer, TabularRetention};

        struct PaidValues {
            _lease: PlanningLease,
        }
        let pool = Arc::new(GreedyMemoryPool::new(1 << 20));
        let runtime = RuntimeEnvBuilder::new()
            .with_memory_pool(pool.clone())
            .build_arc()
            .unwrap();
        let context = SessionContext::new_with_config_rt(SessionConfig::new(), runtime);
        let task = context.task_ctx();
        let total = QueryPlanningOwner::control_bytes().unwrap()
            + crate::query_funding::arc_layout::<PaidValues>().unwrap();
        let planning = QueryPlanningOwner::admit(&task, total).unwrap();
        let lease = planning
            .reserve(crate::query_funding::arc_layout::<PaidValues>().unwrap())
            .unwrap();
        let owner = RetainedValueOwner::from_arc(Arc::new(PaidValues { _lease: lease }));
        let retained = RowRetainer::with_value_owner(
            Some(owner),
            Arc::new(Schema::new(vec![Field::new("n", DataType::UInt64, false)])),
            TabularRetention {
                rows: 8,
                cell_characters: 64,
                bytes: 4096,
            },
        )
        .unwrap()
        .finish();
        drop(planning);
        drop(task);
        drop(context);
        assert_eq!(
            pool.reserved(),
            total,
            "original P survives actual runtime retirement"
        );
        let bytes = retained.encode().unwrap();
        assert!(!bytes.is_empty());
        assert_eq!(pool.reserved(), total, "encoding creates no second payment");
        drop(retained);
        assert_eq!(pool.reserved(), 0);
    }

    /// A Query that never names the table builds nothing; one that scans it
    /// builds the batch once and reads it in batch-size slices.
    #[test]
    fn a_retained_table_is_built_only_by_a_plan_that_scans_it() {
        let builds = Arc::new(AtomicUsize::new(0));
        let schema = Arc::new(Schema::new(vec![Field::new("n", DataType::UInt64, false)]));
        let table = {
            let builds = Arc::clone(&builds);
            let schema = Arc::clone(&schema);
            RetainedTable::new(Arc::clone(&schema), move || {
                builds.fetch_add(1, Ordering::SeqCst);
                RecordBatch::try_new(
                    Arc::clone(&schema),
                    vec![Arc::new((0..10_u64).collect::<UInt64Array>())],
                )
            })
        };
        let context = SessionContext::new_with_config(SessionConfig::new().with_batch_size(4));
        context.register_table("numbers", Arc::new(table)).unwrap();
        current_thread_runtime("test").unwrap().block_on(async {
            context
                .sql("select 1")
                .await
                .unwrap()
                .collect()
                .await
                .unwrap();
            assert_eq!(builds.load(Ordering::SeqCst), 0);
            let batches = context
                .sql("select n from numbers")
                .await
                .unwrap()
                .collect()
                .await
                .unwrap();
            assert_eq!(builds.load(Ordering::SeqCst), 1);
            assert!(batches.iter().all(|batch| batch.num_rows() <= 4));
            assert_eq!(batches.iter().map(RecordBatch::num_rows).sum::<usize>(), 10);
        });
    }

    /// What one scan of `table` under `projection` reads.
    async fn read_scan(
        table: &RetainedTable,
        context: &SessionContext,
        projection: Option<&Vec<usize>>,
    ) -> (SchemaRef, Vec<RecordBatch>) {
        let state = context.state();
        let plan = table.scan(&state, projection, &[], None).await.unwrap();
        let schema = plan.schema();
        let batches = datafusion::physical_plan::collect(plan, context.task_ctx())
            .await
            .unwrap();
        (schema, batches)
    }

    /// Two columns, `n` and `m`, of ten rows, built column by column.
    fn two_columns() -> (SchemaRef, Vec<ArrayRef>) {
        let schema = Arc::new(Schema::new(vec![
            Field::new("n", DataType::UInt64, false),
            Field::new("m", DataType::UInt64, true),
        ]));
        let columns: Vec<ArrayRef> = vec![
            Arc::new((0..10_u64).collect::<UInt64Array>()),
            Arc::new(
                (0..10_u64)
                    .map(|value| (value % 3 != 0).then_some(value * 10))
                    .collect::<UInt64Array>(),
            ),
        ];
        (schema, columns)
    }

    /// A projected table builds only the columns a scan projects, in its
    /// order; a `COUNT(*)` builds none and is still answered from the rows'
    /// count, and results equal a whole table's.
    #[test]
    fn a_projected_table_builds_only_what_a_scan_projects() {
        let (schema, columns) = two_columns();
        let projections = Arc::new(std::sync::Mutex::new(Vec::<Vec<usize>>::new()));
        let projected = {
            let projections = Arc::clone(&projections);
            let schema = Arc::clone(&schema);
            let columns = columns.clone();
            RetainedTable::projected(Arc::clone(&schema), move |projection| {
                projections.lock().unwrap().push(projection.to_vec());
                RecordBatch::try_new_with_options(
                    Arc::new(schema.project(projection)?),
                    projection
                        .iter()
                        .map(|&index| Arc::clone(&columns[index]))
                        .collect(),
                    &datafusion::arrow::record_batch::RecordBatchOptions::new()
                        .with_row_count(Some(10)),
                )
            })
        };
        let whole = {
            let schema = Arc::clone(&schema);
            RetainedTable::new(Arc::clone(&schema), move || {
                RecordBatch::try_new(Arc::clone(&schema), columns.clone())
            })
        };
        // One partition, so the rows of both tables arrive in one order.
        let context = SessionContext::new_with_config(
            SessionConfig::new()
                .with_batch_size(4)
                .with_target_partitions(1),
        );
        context
            .register_table("projected", Arc::new(projected))
            .unwrap();
        context.register_table("whole", Arc::new(whole)).unwrap();
        current_thread_runtime("test").unwrap().block_on(async {
            for (sql, built) in [
                ("select count(*) as c from {t}", vec![]),
                ("select m from {t}", vec![1]),
                ("select m, n from {t} where n > 2", vec![0, 1]),
                ("select * from {t}", vec![0, 1]),
            ] {
                projections.lock().unwrap().clear();
                let run = |table: &str| {
                    let sql = sql.replace("{t}", table);
                    let context = context.clone();
                    async move {
                        let frame = context.sql(&sql).await.unwrap();
                        let plan = frame.clone().create_physical_plan().await.unwrap();
                        let text = datafusion::physical_plan::displayable(plan.as_ref())
                            .indent(true)
                            .to_string();
                        (frame.collect().await.unwrap(), text)
                    }
                };
                let (projected_rows, projected_plan) = run("projected").await;
                let (whole_rows, whole_plan) = run("whole").await;
                assert_eq!(projected_rows, whole_rows, "{sql}");
                assert_eq!(projected_plan, whole_plan, "{sql}");
                let seen = projections.lock().unwrap().clone();
                assert!(
                    !seen.is_empty() && seen.iter().all(|seen| *seen == built),
                    "{sql}: {seen:?}"
                );
                if built.is_empty() {
                    assert!(
                        projected_plan.contains("PlaceholderRowExec"),
                        "{projected_plan}"
                    );
                }
            }
        });
    }

    /// A scan's own projection, reordered or repeated, reads what a whole
    /// table's scan reads. A projection past the schema fails as a whole
    /// table's scan fails it, before anything is built; a build that returns
    /// other columns than its projection named is refused.
    #[test]
    fn a_projected_table_keeps_the_projection_semantics_of_a_whole_one() {
        let (schema, columns) = two_columns();
        let whole = {
            let schema = Arc::clone(&schema);
            let columns = columns.clone();
            RetainedTable::new(Arc::clone(&schema), move || {
                RecordBatch::try_new(Arc::clone(&schema), columns.clone())
            })
        };
        let by_column = {
            let schema = Arc::clone(&schema);
            let columns = columns.clone();
            RetainedTable::projected(Arc::clone(&schema), move |projection| {
                RecordBatch::try_new_with_options(
                    Arc::new(schema.project(projection)?),
                    projection
                        .iter()
                        .map(|&index| Arc::clone(&columns[index]))
                        .collect(),
                    &datafusion::arrow::record_batch::RecordBatchOptions::new()
                        .with_row_count(Some(10)),
                )
            })
        };
        let projected = RetainedTable::projected(Arc::clone(&schema), |_| {
            panic!("an invalid projection builds nothing")
        });
        let mismatched = {
            let schema = Arc::clone(&schema);
            RetainedTable::projected(Arc::clone(&schema), move |_| {
                RecordBatch::try_new(Arc::clone(&schema), columns.clone())
            })
        };
        let context = SessionContext::new_with_config(SessionConfig::new().with_batch_size(4));
        let state = context.state();
        current_thread_runtime("test").unwrap().block_on(async {
            for projection in [None, Some(vec![]), Some(vec![1, 0]), Some(vec![1, 1, 0])] {
                assert_eq!(
                    read_scan(&by_column, &context, projection.as_ref()).await,
                    read_scan(&whole, &context, projection.as_ref()).await,
                    "{projection:?}"
                );
            }
            let past = vec![2];
            let whole_error = whole
                .scan(&state, Some(&past), &[], None)
                .await
                .unwrap_err();
            let projected_error = projected
                .scan(&state, Some(&past), &[], None)
                .await
                .unwrap_err();
            assert_eq!(projected_error.to_string(), whole_error.to_string());
            let narrow = vec![1];
            assert!(matches!(
                mismatched.scan(&state, Some(&narrow), &[], None).await,
                Err(DataFusionError::Internal(_))
            ));
        });
    }
}
