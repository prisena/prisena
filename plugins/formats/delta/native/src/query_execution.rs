//! Actual official DeltaScanNext -> checked FileSource -> SDK Fn4 execution.
//! This finite test-support route grants no production profile or total P/W
//! qualification. Its caller still owes complete ordinary planner/framer proof.
use super::{
    FixturePayment, checked_evaluation::EvaluationOnly, original_input,
    source_funding::FundedQueryInput,
};
use delta_kernel::Engine;
use deltalake_core::datafusion::{
    catalog::{Session, TableProvider},
    common::{DataFusionError, Result, ScalarValue, tree_node::TreeNodeRecursion},
    datasource::{
        listing::PartitionedFile,
        physical_plan::{
            FileOpenFuture, FileOpener, FileScanConfig, FileSource, ParquetFileReaderFactory,
        },
        table_schema::TableSchema,
    },
    execution::{TaskContext, object_store::ObjectStoreUrl},
    physical_expr::PhysicalExpr,
    physical_plan::metrics::ExecutionPlanMetricsSet,
};
use deltalake_core::delta_datafusion::{
    DeltaFileSource, DeltaFileSourceRequest, DeltaMetadataActivity, DeltaReadContext,
    DeltaScanExec, native_layout,
};
use deltalake_core::kernel::DeletionVectorDescriptor;
use deltalake_core::parquet::file::metadata::ParquetMetaData;
use deltalake_core::{ObjectMeta, ObjectStore, Path};
use prisena_plugin_sdk::{
    adapter::LocalLiveReadContext,
    blocking_source::{
        BlockingBatches, ScanCheckpoint, SourceDrain, funded_task_table_blocking_batch_source,
    },
    local_table::query_reads::{QueryReadSnapshot, TableActivity},
    query_funding::{PlanningLease, QueryPlanningOwner, QueryWorkingOwner, WorkingLease},
};
use std::{
    fmt,
    future::Future,
    pin::Pin,
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicUsize, Ordering},
    },
};
use url::Url;

// Concrete mechanism bounds, not a shape-independent native execution policy.
// Full Query qualification must derive these multiplicities from its admitted
// logical/physical shape instead of treating the mechanism limits as a proof.
const MAX_HANDOFFS: usize = 16;
pub(super) struct PlanningPayment {
    _original_c: Arc<FixturePayment>,
    _lease: PlanningLease,
}
pub(super) struct Scope {
    self_weak: Weak<Scope>,
    input: FundedQueryInput,
    planning: QueryPlanningOwner,
    actual: Weak<TaskContext>,
    session_id: String,
    expected: Url,
    key: Path,
    size: u64,
    engine: Arc<EvaluationOnly>,
    drains: Mutex<Vec<SourceDrain>>,
    tokens: Mutex<Vec<super::range_reader::BatchToken>>,
    rebuilds: Mutex<Vec<PlanningLease>>,
    opens: AtomicUsize,
    closing: std::sync::atomic::AtomicBool,
    first_error: std::sync::OnceLock<Arc<DataFusionError>>,
    payment: Arc<PlanningPayment>,
}
impl PlanningPayment {
    pub(in crate::logical_component_fixture) fn reserve_header(
        &self,
        bytes: usize,
    ) -> std::result::Result<PlanningLease, prisena_plugin_sdk::query_funding::FundingError> {
        self._original_c._planning.reserve(bytes)
    }
}
impl fmt::Debug for Scope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("OriginalDeltaCheckedQueryScope")
    }
}
#[derive(Debug)]
struct Failure {
    site: &'static str,
    original_job: Option<prisena_format_worker_runtime::AdapterFailure>,
    _payment: Arc<PlanningPayment>,
}
impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(original) = &self.original_job {
            write!(f, "{}: {}", original.code, original.subject)
        } else {
            f.write_str(self.site)
        }
    }
}
impl std::error::Error for Failure {}
impl fmt::Debug for PlanningPayment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("OriginalDeltaPlanningPayment")
    }
}
impl Scope {
    fn error(&self, site: &'static str) -> DataFusionError {
        DataFusionError::Shared(
            self.first_error
                .get_or_init(|| {
                    Arc::new(DataFusionError::External(Box::new(Failure {
                        site,
                        original_job: None,
                        _payment: self.payment.clone(),
                    })))
                })
                .clone(),
        )
    }
    pub(in crate::logical_component_fixture) fn remember_projection(
        &self,
        cause: DataFusionError,
    ) -> DataFusionError {
        DataFusionError::Shared(self.first_error.get_or_init(|| Arc::new(cause)).clone())
    }
    fn register_token(&self, token: super::range_reader::BatchToken) -> Result<()> {
        let mut tokens = self
            .tokens
            .lock()
            .map_err(|_| self.error("batch token registry poisoned"))?;
        if tokens.len() == tokens.capacity() || self.closing.load(Ordering::Acquire) {
            return Err(self.error("original batch token mechanism limit"));
        }
        tokens.push(token);
        Ok(())
    }
    fn session(&self, session: &dyn Session) -> Result<()> {
        self.checkpoint()?;
        let actual = self
            .actual
            .upgrade()
            .ok_or_else(|| self.error("original submitted Task is no longer live"))?;
        if session.session_id() != self.session_id
            || !Arc::ptr_eq(session.runtime_env(), &actual.runtime_env())
            || !Arc::ptr_eq(
                session.config().options(),
                actual.session_config().options(),
            )
        {
            return Err(self.error("different original Delta planning Session"));
        }
        Ok(())
    }
    fn register(&self, drain: SourceDrain) -> Result<()> {
        let mut drains = self
            .drains
            .lock()
            .map_err(|_| self.error("source drain registry poisoned"))?;
        if drains.len() == MAX_HANDOFFS {
            return Err(self.error("source handoff mechanism limit"));
        }
        if self.closing.load(Ordering::Acquire) {
            return Err(self.error("Delta source registration is closing"));
        }
        drains.push(drain);
        Ok(())
    }
}
/// A concrete whole-file checked source attached to the genuine typed provider.
/// Keep this owner until all native planning/schema aliases have been consumed.
pub struct CheckedQuery {
    provider: Arc<dyn TableProvider>,
    scope: Arc<Scope>,
}
impl CheckedQuery {
    pub fn provider(&self) -> Arc<dyn TableProvider> {
        self.provider.clone()
    }
    /// Close registrations, join every real queued/running SDK producer, then
    /// run the same input's final Required fence. Values have a separate Drop.
    pub async fn finish(&self) -> Result<QueryReadSnapshot> {
        let drains = {
            self.scope.closing.store(true, Ordering::Release);
            let mut guards = self
                .scope
                .drains
                .lock()
                .map_err(|_| self.scope.error("source drain registry poisoned"))?;
            std::mem::take(&mut *guards)
        };
        let mut failed = None;
        for drain in drains {
            if let Err(error) = drain.close_and_wait().await {
                failed = Some(error);
            }
        }
        let final_source = self
            .scope
            .input
            .ranges()
            .finish()
            .await
            .map_err(|error| DataFusionError::External(Box::new(error)));
        // An ordinary optimizer may remove a refused source from its final
        // plan. Source drain/final validation must still occur, and that first
        // actual refusal cannot disappear merely because no rows are fetched.
        if let Some(error) = self.scope.first_error.get() {
            return Err(DataFusionError::Shared(error.clone()));
        }
        if let Some(error) = failed {
            return Err(error);
        }
        final_source
    }
}
impl FundedQueryInput {
    /// Caller-paid mechanism composition. This makes an actual executable
    /// official provider; it is not the eventual qualified whole-Query bill.
    /// `planning_storage` is an explicit trusted fixture subdivision until its
    /// complete source family/capacity/error proof is accepted.
    pub fn checked_query(
        self,
        actual: &LocalLiveReadContext<'_>,
        planning_storage: usize,
    ) -> Result<CheckedQuery> {
        if !Weak::ptr_eq(&self.task, &Arc::downgrade(actual.task_context)) {
            return Err(DataFusionError::Execution(
                "different original Delta constructor Task".into(),
            ));
        }
        let planning = self.fixture._payment._planning.clone();
        planning
            .validate_resource_context(actual.task_context)
            .map_err(|error| DataFusionError::External(Box::new(error)))?;
        let lease = planning
            .reserve(planning_storage)
            .map_err(|error| DataFusionError::External(Box::new(error)))?;
        let payment = Arc::new(PlanningPayment {
            _original_c: self.fixture._payment.clone(),
            _lease: lease,
        });
        let held = &self.fixture._payment.held;
        let root = held
            .root
            .to_str()
            .ok_or_else(|| DataFusionError::Execution("original Delta root is not UTF-8".into()))?;
        let root = original_input::canonical_root_url(root).map_err(DataFusionError::from)?;
        let seed = self
            .fixture
            .snapshot
            .reconciled_seed_path()
            .ok_or_else(|| {
                DataFusionError::Execution("original one-file seed path is missing".into())
            })?;
        // Resolve the real paid seed's canonical encoding. Never join a decoded
        // leading-space path, reconstruct Add semantics, or reopen this URL.
        let expected = root
            .get_url()
            .join(seed)
            .map_err(|error| DataFusionError::External(Box::new(error)))?;
        let key = Path::from_url_path(expected.path())
            .map_err(|error| DataFusionError::External(Box::new(error)))?;
        let size = held.session.inspection.active_files[0].size;
        let engine = EvaluationOnly::new(&planning)
            .map_err(|error| DataFusionError::External(Box::new(error)))?;
        let provider = self.fixture.provider.as_ref().clone();
        let batch_rows = actual.task_context.session_config().batch_size().min(256);
        if batch_rows == 0 {
            return Err(DataFusionError::Execution("zero actual batch size".into()));
        }
        let rows = usize::try_from(
            prisena_parquet_admission::physical::PhysicalLimits::default()
                .footer
                .max_rows,
        )
        .map_err(|error| DataFusionError::External(Box::new(error)))?;
        let slots = rows
            .div_ceil(batch_rows)
            .checked_mul(MAX_HANDOFFS)
            .ok_or_else(|| DataFusionError::Execution("batch token capacity overflow".into()))?;
        let storage = std::alloc::Layout::array::<super::range_reader::BatchToken>(slots)
            .map_err(|error| DataFusionError::External(Box::new(error)))?
            .size();
        if storage > planning_storage {
            return Err(DataFusionError::Execution(
                "batch registry exceeds prepaid planning storage".into(),
            ));
        }
        let scope = Arc::new_cyclic(|weak| Scope {
            self_weak: weak.clone(),
            actual: self.task.clone(),
            session_id: actual.task_context.session_id(),
            input: self,
            planning,
            expected,
            key,
            size,
            engine,
            drains: Mutex::new(Vec::with_capacity(MAX_HANDOFFS)),
            tokens: Mutex::new(Vec::with_capacity(slots)),
            rebuilds: Mutex::new(Vec::with_capacity(MAX_HANDOFFS)),
            opens: AtomicUsize::new(0),
            closing: std::sync::atomic::AtomicBool::new(false),
            first_error: std::sync::OnceLock::new(),
            payment,
        });
        let provider = Arc::new(provider.with_read_context(scope.clone()));
        Ok(CheckedQuery { provider, scope })
    }
}
struct MetadataActivity {
    actual: TableActivity,
    scope: Arc<PlanningPayment>,
    _lease: PlanningLease,
}
impl fmt::Debug for MetadataActivity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("OriginalDeltaMetadataProducer")
    }
}
impl DeltaMetadataActivity for MetadataActivity {
    fn checkpoint(&self) -> Result<()> {
        self.actual.check().map_err(|cause| {
            DataFusionError::External(Box::new(MetadataFailure {
                cause,
                _scope: self.scope.clone(),
            }))
        })
    }
}
#[derive(Debug)]
struct MetadataFailure {
    cause: prisena_plugin_sdk::local_table::query_reads::TableReadError,
    _scope: Arc<PlanningPayment>,
}
impl fmt::Display for MetadataFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.cause.fmt(f)
    }
}
impl std::error::Error for MetadataFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.cause)
    }
}
impl DeltaReadContext for Scope {
    fn checkpoint(&self) -> Result<()> {
        if let Some(error) = self.first_error.get() {
            return Err(DataFusionError::Shared(error.clone()));
        }
        self.input
            .fixture
            .control
            .job
            .authorize_read_attempt()
            .map_err(|original| {
                DataFusionError::Shared(
                    self.first_error
                        .get_or_init(|| {
                            Arc::new(DataFusionError::External(Box::new(Failure {
                                site: "original Delta Job stopped or source authority revoked",
                                original_job: Some(original),
                                _payment: self.payment.clone(),
                            })))
                        })
                        .clone(),
                )
            })
    }
    fn metadata_activity(&self) -> Result<Option<Box<dyn DeltaMetadataActivity>>> {
        self.checkpoint()?;
        let lease = self
            .planning
            .reserve(std::mem::size_of::<MetadataActivity>())
            .map_err(|error| DataFusionError::External(Box::new(error)))?;
        let actual = self
            .input
            .ranges()
            .reads()
            .register_activity()
            .map_err(|error| DataFusionError::External(Box::new(error)))?;
        Ok(Some(Box::new(MetadataActivity {
            actual,
            scope: self.payment.clone(),
            _lease: lease,
        })))
    }
    fn before_plan_rebuild(
        &self,
        plan: &DeltaScanExec,
        input: &Arc<dyn deltalake_core::datafusion::physical_plan::ExecutionPlan>,
        recompute: bool,
    ) -> Result<()> {
        self.checkpoint()?;
        // This quote uses the same private input admitted before original C.
        // Ordinary metadata work installs its captured dispatcher (including
        // NoSubscriber); its ever flag is not a new constructor precondition.
        let parts = self.input.layout;
        let bytes = plan
            .native_rebuild_bytes(input, recompute)
            .and_then(|bytes| {
                parts.file_plan_rebuild_bytes().and_then(|child| {
                    bytes
                        .checked_add(child)
                        .ok_or(native_layout::NativeLayoutError::Arithmetic)
                })
            })
            .map_err(|error| DataFusionError::External(Box::new(error)))?;
        let mut rebuilds = self
            .rebuilds
            .lock()
            .map_err(|_| self.error("physical rebuild registry poisoned"))?;
        if rebuilds.len() == MAX_HANDOFFS {
            return Err(self.error("physical rebuild mechanism limit"));
        }
        let fee = self
            .planning
            .reserve(bytes)
            .map_err(|error| DataFusionError::External(Box::new(error)))?;
        rebuilds.push(fee);
        Ok(())
    }
    fn validate_execution(&self, actual: &TaskContext) -> Result<()> {
        self.checkpoint()?;
        if self.actual.as_ptr() != std::ptr::from_ref(actual) {
            return Err(self.error("execution Task is not the original submitted allocation"));
        }
        self.planning
            .validate_resource_context(actual)
            .map_err(|error| DataFusionError::External(Box::new(error)))
    }
    fn bind_execution_task(&self, actual: &Arc<TaskContext>) -> Result<()> {
        self.validate_execution(actual)?;
        if !Weak::ptr_eq(&self.actual, &Arc::downgrade(actual)) {
            return Err(self.error("execution Task Arc changed"));
        }
        Ok(())
    }
    fn kernel_engine(&self, session: &dyn Session) -> Result<Arc<dyn Engine>> {
        self.session(session)?;
        Ok(self.engine.clone())
    }
    fn parquet_reader_factory(
        &self,
        _: &dyn Session,
        _: &ObjectStoreUrl,
    ) -> Result<Arc<dyn ParquetFileReaderFactory>> {
        Err(self.error("stock Delta Parquet reader is forbidden"))
    }
    fn file_source(
        &self,
        session: &dyn Session,
        request: DeltaFileSourceRequest<'_>,
    ) -> Result<DeltaFileSource> {
        self.session(session)?;
        if request.store_url.as_str() != "file:///"
            || !request.table_schema.virtual_columns().is_empty()
            || request.table_schema.table_partition_cols().len() != 1
        {
            return Err(self.error("whole-file local NoDV schema/store profile"));
        }
        let scope = self
            .self_weak
            .upgrade()
            .ok_or_else(|| self.error("original Delta scope has ended"))?;
        Ok(DeltaFileSource::FileSource(CheckedFileSource::new(
            scope,
            request.table_schema.clone(),
            session.config().batch_size(),
        )))
    }

    fn before_batch_projection(
        &self,
        input: &deltalake_core::arrow::record_batch::RecordBatch,
        file_id: &str,
        output: &deltalake_core::arrow::datatypes::SchemaRef,
    ) -> Result<Option<Box<dyn deltalake_core::delta_datafusion::DeltaBatchProjectionPayment>>>
    {
        self.checkpoint()?;
        let origin = {
            let tokens = self
                .tokens
                .lock()
                .map_err(|_| self.error("batch token registry poisoned"))?;
            tokens
                .iter()
                .find_map(|token| token.match_input(input, file_id, &self.payment))
                .ok_or_else(|| self.error("projected input has no original held execution token"))?
        };
        let parts = self
            .input
            .layout
            .flat_row_transform_components()
            .map_err(super::constructor_candidate_refusal)
            .map_err(|error| DataFusionError::External(Box::new(error)))?;
        super::range_reader::projection_payment(
            origin,
            input.num_rows(),
            output,
            parts,
            self.self_weak.clone(),
        )
        .map(Some)
        .map_err(|error| DataFusionError::External(Box::new(error)))
    }
    fn deletion_vector_metadata<'a>(
        &'a self,
        _: &'a dyn Session,
        _: &'a ObjectStoreUrl,
        _: &'a ObjectMeta,
    ) -> Pin<Box<dyn Future<Output = Result<Arc<ParquetMetaData>>> + Send + 'a>> {
        Box::pin(async { Err(self.error("this checked source NoDV profile refuses DV footer")) })
    }
    fn admit_data_file(&self, url: &Url, size: u64) -> Result<()> {
        self.checkpoint()?;
        if url != &self.expected
            || size != self.size
            || url.query().is_some()
            || url.fragment().is_some()
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return Err(
                self.error("data identity differs from original canonical paid seed and held Add")
            );
        }
        Ok(())
    }
    fn admit_deletion_vector(&self, _: &Url, _: &DeletionVectorDescriptor) -> Result<()> {
        Err(self.error("this checked source NoDV profile refuses deletion vectors"))
    }
}

struct CheckedFileSource {
    self_weak: Weak<Self>,
    scope: Arc<Scope>,
    schema: TableSchema,
    batch_size: usize,
    metrics: ExecutionPlanMetricsSet,
    refusal: Arc<RefusedSource>,
}
impl fmt::Debug for CheckedFileSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("OriginalDeltaWholeFileSource")
    }
}
impl CheckedFileSource {
    fn new(scope: Arc<Scope>, schema: TableSchema, batch_size: usize) -> Arc<Self> {
        let metrics = ExecutionPlanMetricsSet::new();
        let refusal = Arc::new_cyclic(|weak| RefusedSource {
            self_weak: weak.clone(),
            scope: scope.clone(),
            schema: schema.clone(),
            metrics: metrics.clone(),
        });
        Arc::new_cyclic(|weak| Self {
            self_weak: weak.clone(),
            scope,
            schema,
            batch_size,
            metrics,
            refusal,
        })
    }
}
impl FileSource for CheckedFileSource {
    fn create_file_opener(
        &self,
        _: Arc<dyn ObjectStore>,
        _: &FileScanConfig,
        _: usize,
    ) -> Result<Arc<dyn FileOpener>> {
        self.scope.checkpoint()?;
        let count = self
            .scope
            .opens
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                n.checked_add(1).filter(|next| *next <= MAX_HANDOFFS)
            });
        if count.is_err() {
            return Err(self.scope.error("checked file opener mechanism limit"));
        }
        let source = self
            .self_weak
            .upgrade()
            .ok_or_else(|| self.scope.error("checked source owner ended"))?;
        let fee = self
            .scope
            .planning
            .reserve(
                native_layout::arc_bytes::<Opener>()
                    .map_err(|error| DataFusionError::External(Box::new(error)))?,
            )
            .map_err(|error| DataFusionError::External(Box::new(error)))?;
        Ok(Arc::new(Opener { source, _fee: fee }))
    }
    fn table_schema(&self) -> &TableSchema {
        &self.schema
    }
    fn with_batch_size(&self, batch_size: usize) -> Arc<dyn FileSource> {
        if batch_size == self.batch_size {
            if let Some(source) = self.self_weak.upgrade() {
                return source;
            }
        }
        let _ = self.scope.error("unsupported frozen file batch size");
        self.refusal.clone()
    }
    fn metrics(&self) -> &ExecutionPlanMetricsSet {
        &self.metrics
    }
    fn file_type(&self) -> &str {
        "delta-original-held-ranges"
    }
    fn supports_repartitioning(&self) -> bool {
        false
    }
    fn apply_expressions(
        &self,
        _: &mut dyn FnMut(&Arc<dyn PhysicalExpr>) -> Result<TreeNodeRecursion>,
    ) -> Result<TreeNodeRecursion> {
        Ok(TreeNodeRecursion::Continue)
    }
}
struct RefusedSource {
    self_weak: Weak<Self>,
    scope: Arc<Scope>,
    schema: TableSchema,
    metrics: ExecutionPlanMetricsSet,
}
impl fmt::Debug for RefusedSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RefusedDeltaPhysicalShape")
    }
}
impl FileSource for RefusedSource {
    fn create_file_opener(
        &self,
        _: Arc<dyn ObjectStore>,
        _: &FileScanConfig,
        _: usize,
    ) -> Result<Arc<dyn FileOpener>> {
        Err(self.scope.error("unsupported frozen file batch size"))
    }
    fn table_schema(&self) -> &TableSchema {
        &self.schema
    }
    fn with_batch_size(&self, _: usize) -> Arc<dyn FileSource> {
        self.self_weak
            .upgrade()
            .expect("private refused source is always Arc-owned")
    }
    fn metrics(&self) -> &ExecutionPlanMetricsSet {
        &self.metrics
    }
    fn file_type(&self) -> &str {
        "refused-delta-physical-shape"
    }
    fn supports_repartitioning(&self) -> bool {
        false
    }
    fn apply_expressions(
        &self,
        _: &mut dyn FnMut(&Arc<dyn PhysicalExpr>) -> Result<TreeNodeRecursion>,
    ) -> Result<TreeNodeRecursion> {
        Ok(TreeNodeRecursion::Continue)
    }
}
struct Opener {
    source: Arc<CheckedFileSource>,
    _fee: PlanningLease,
}
impl FileOpener for Opener {
    fn open(&self, file: PartitionedFile) -> Result<FileOpenFuture> {
        let scope = &self.source.scope;
        scope.checkpoint()?;
        if file.range.is_some()
            || file.arrow_schema.is_some()
            || !file.extensions.is_empty()
            || file.object_meta.location != scope.key
            || file.object_meta.size != scope.size
            || file.partition_values.len() != 1
        {
            return Err(
                scope.error("file opener differs from complete original held identity/extent")
            );
        }
        let id = match &file.partition_values[0] {
            ScalarValue::Dictionary(key, value)
                if **key == deltalake_core::arrow::datatypes::DataType::UInt16 =>
            {
                match value.as_ref() {
                    ScalarValue::Utf8(Some(id)) if id == "0" => id,
                    _ => return Err(scope.error("unexpected compact file identity")),
                }
            }
            _ => return Err(scope.error("unexpected compact file identity type")),
        };
        let _ = id;
        let factory = FileFactory {
            source: self.source.clone(),
            partition: file.partition_values,
        };
        let output = self.source.schema.table_schema().clone();
        // Still an explicit finite mechanism amount. The complete W source
        // formula must add SDK controls, helper limits, file-ID/alias controls,
        // official Delta projection and errors before selecting native Rows.
        let batches = funded_task_table_blocking_batch_source(
            output,
            96 * 1024 * 1024,
            scope.planning.clone(),
            scope.input.ranges().reads(),
            factory_callback(factory),
        )?;
        scope.register(batches.drain.clone())?;
        let actual = scope
            .actual
            .upgrade()
            .ok_or_else(|| scope.error("original execution Task ended"))?;
        let stream = batches.execute(actual);
        Ok(Box::pin(async move { Ok(stream as _) }))
    }
}
struct FileFactory {
    source: Arc<CheckedFileSource>,
    partition: Vec<ScalarValue>,
}
impl FileFactory {
    fn batches(
        &self,
        requested: usize,
        checkpoint: ScanCheckpoint,
        working: QueryWorkingOwner,
        actual: &Arc<TaskContext>,
    ) -> Result<BlockingBatches> {
        let scope = &self.source.scope;
        scope.validate_execution(actual)?;
        if !Weak::ptr_eq(&scope.actual, &Arc::downgrade(actual)) {
            return Err(scope.error("Fn4 changed original actual Task Arc"));
        }
        let width = self.source.schema.file_schema().fields().len();
        let id = match &self.partition[0] {
            ScalarValue::Dictionary(_, value) => match value.as_ref() {
                ScalarValue::Utf8(Some(id)) => id,
                _ => unreachable!("opener validated exact id"),
            },
            _ => unreachable!("opener validated exact dictionary"),
        };
        // Native requests outside the helper's reservations: selected Vec,
        // owned compact ID and this actual iterator Box. Pay before copying.
        let controls = std::alloc::Layout::array::<usize>(width.max(1))
            .map_err(|_| scope.error("selected column Layout"))?
            .size()
            .checked_add(id.len())
            .and_then(|n| n.checked_add(std::mem::size_of::<FileRows>()))
            .ok_or_else(|| scope.error("native file iterator arithmetic"))?;
        let controls = working
            .reserve(controls)
            .map_err(|error| DataFusionError::External(Box::new(error)))?;
        let prepared = scope
            .input
            .ranges()
            .prepare_execution(0, working)
            .map_err(|error| scope.input.ranges().execution_error(error))?;
        let mut selected = Vec::with_capacity(width.max(1));
        for field in self.source.schema.file_schema().fields() {
            let found = prepared.schema().columns().iter().position(|column| {
                column.path().parts().len() == 1 && column.name() == field.name()
            });
            selected.push(found.ok_or_else(|| {
                scope.error("current physical profile requires each original flat field")
            })?);
        }
        // COUNT's empty physical projection still needs real checked rows.
        // A genuine source column is the row carrier; Add.numRecords/stats do
        // not supply this count. Only the synthetic file-id is emitted later.
        if selected.is_empty() {
            let carrier = prepared
                .schema()
                .columns()
                .iter()
                .position(|column| column.path().parts().len() == 1)
                .ok_or_else(|| scope.error("no checked flat physical row carrier"))?;
            selected.push(carrier);
        }
        let rows = prepared
            .reader(&selected, requested.min(256), checkpoint)
            .map_err(|error| scope.input.ranges().execution_error(error))?;
        Ok(Box::new(FileRows {
            rows,
            source: self.source.clone(),
            id: id.clone(),
            stopped: false,
            _controls: controls,
        }))
    }
}
struct FileRows {
    rows: super::range_reader::HeldRangeBatches,
    source: Arc<CheckedFileSource>,
    id: String,
    stopped: bool,
    // The actual iterator/payload fields drop before this original W receipt.
    _controls: WorkingLease,
}
impl Iterator for FileRows {
    type Item = Result<deltalake_core::arrow::record_batch::RecordBatch>;
    fn next(&mut self) -> Option<Self::Item> {
        if self.stopped {
            return None;
        }
        let result = match self.rows.next() {
            Some(Ok(batch)) => {
                let scope = &self.source.scope;
                scope
                    .input
                    .ranges()
                    .forward_file_batch(
                        batch,
                        self.source.schema.table_schema().clone(),
                        &self.id,
                        scope.payment.clone(),
                    )
                    .map_err(|error| DataFusionError::External(Box::new(error)))
                    .and_then(|delivery| {
                        scope.register_token(delivery.token)?;
                        Ok(delivery.batch)
                    })
            }
            Some(Err(error)) => Err(self.source.scope.input.ranges().execution_error(error)),
            None => {
                assert!(self.rows.is_complete(), "actual checked physical EOF");
                self.stopped = true;
                return None;
            }
        };
        if result.is_err() {
            self.stopped = true;
        }
        Some(result)
    }
}

fn factory_callback(
    factory: FileFactory,
) -> impl Fn(usize, ScanCheckpoint, QueryWorkingOwner, &Arc<TaskContext>) -> Result<BlockingBatches>
+ Send
+ Sync {
    move |requested, checkpoint, working, actual| {
        factory.batches(requested, checkpoint, working, actual)
    }
}
