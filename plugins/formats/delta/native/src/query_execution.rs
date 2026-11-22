//! Actual official DeltaScanNext -> checked FileSource -> SDK Fn4 execution.
//! The normal adapter binds this source only after its current source-policy
//! gate. Framework SQL/planner/framer ownership stays in the ordinary engine.
use super::{checked_evaluation::EvaluationOnly, source_funding::FundedQueryInput};
use delta_kernel::Engine;
use deltalake_core::datafusion::arrow::datatypes::SchemaRef;
use deltalake_core::datafusion::{
    catalog::{Session, TableProvider},
    common::{DataFusionError, Result, ScalarValue, tree_node::TreeNodeRecursion},
    datasource::{
        listing::PartitionedFile,
        physical_plan::{
            FileOpenFuture, FileOpener, FileScanConfig, FileSource, ParquetFileReaderFactory,
        },
        source::DataSourceExec,
        table_schema::TableSchema,
    },
    execution::{TaskContext, object_store::ObjectStoreUrl},
    physical_expr::PhysicalExpr,
    physical_plan::{
        ExecutionPlan,
        limit::{GlobalLimitExec, LocalLimitExec},
        metrics::ExecutionPlanMetricsSet,
    },
};
use deltalake_core::delta_datafusion::{
    DeltaFileSource, DeltaFileSourceRequest, DeltaInputBatchPolicy, DeltaMetadataActivity,
    DeltaReadContext, DeltaScanExec, native_layout,
};
use deltalake_core::kernel::DeletionVectorDescriptor;
use deltalake_core::parquet::file::metadata::ParquetMetaData;
use deltalake_core::{ObjectMeta, ObjectStore, Path};
use prisena_format_worker_runtime::AdapterFailure;
#[cfg(feature = "test-support")]
use prisena_plugin_sdk::adapter::LocalLiveReadContext;
use prisena_plugin_sdk::{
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

/// Trusted test inspection of the actual executed plan; no new core dependency
/// or source authority is added to the generic Worker.
#[cfg(feature = "test-support")]
pub type CheckedDeltaScanExec = deltalake_core::delta_datafusion::DeltaScanExec;

// Concrete mechanism bounds, not a shape-independent native execution policy.
// Full Query qualification must derive these multiplicities from its admitted
// logical/physical shape instead of treating the mechanism limits as a proof.
const MAX_HANDOFFS: usize = 16;
#[derive(Clone, Copy)]
#[repr(usize)]
enum PlanningKind {
    Scan,
    Rebuild,
    FileSource,
    OpenFuture,
    FilterDecisions,
    CoreExecution,
    Provider,
}
impl PlanningKind {
    const COUNT: usize = 7;
    const CAPACITY: usize = MAX_HANDOFFS * (Self::COUNT - 1) + 1;
    fn limit(self) -> usize {
        if matches!(self, Self::Provider) {
            1
        } else {
            MAX_HANDOFFS
        }
    }
}
struct PlanningRequests {
    counts: [usize; PlanningKind::COUNT],
    values: Vec<PlanningLease>,
}
pub(super) struct PlanningPayment {
    // Metadata/physical rebuild values can survive source retirement. Keep
    // their actual debits in this source-free owner through every payload or
    // result token; Scope is not an owner for their last-alias lifetime.
    requests: Mutex<PlanningRequests>,
    _original_c: Arc<super::ConstructorValuePayment>,
    _session_id: PlanningLease,
    _first_error: PlanningLease,
    _lease: PlanningLease,
}
pub(super) struct Scope {
    self_weak: Weak<Scope>,
    input: FundedQueryInput,
    planning: QueryPlanningOwner,
    actual: Weak<TaskContext>,
    session_id: String,
    working_bytes: usize,
    // Explicit fixture hook runs only after a genuine decoded helper batch.
    // Its external setup is caller-paid; no result token holds this callback.
    #[cfg(feature = "test-support")]
    after_checked_batch: Option<Arc<dyn Fn() + Send + Sync>>,
    engine: Arc<EvaluationOnly>,
    drains: Mutex<Vec<SourceDrain>>,
    tokens: Mutex<Vec<super::range_reader::BatchToken>>,
    opens: AtomicUsize,
    closing: std::sync::atomic::AtomicBool,
    first_error: std::sync::OnceLock<Arc<DataFusionError>>,
    payment: Arc<PlanningPayment>,
}
impl PlanningPayment {
    fn range_error(
        self: &Arc<Self>,
        first_error: &std::sync::OnceLock<Arc<DataFusionError>>,
        cause: super::range_reader::RangeError,
    ) -> DataFusionError {
        // The original SDK stop remains the same exact Arc. Merely seeing a
        // Shared variant does not classify it cooperative; SDK still does that.
        if let super::range_reader::RangeError::Checkpoint(DataFusionError::Shared(original)) =
            cause
        {
            DataFusionError::Shared(original)
        } else {
            self.typed_error(first_error, cause.into())
        }
    }
    fn typed_error(
        self: &Arc<Self>,
        first_error: &std::sync::OnceLock<Arc<DataFusionError>>,
        cause: NativeFailureCause,
    ) -> DataFusionError {
        // Moving a closed typed cause allocates nothing. Only the winning initializer
        // constructs the already-prepaid Arc/Failure Box, even at zero P left.
        DataFusionError::Shared(
            first_error
                .get_or_init(|| {
                    Arc::new(DataFusionError::External(Box::new(Failure {
                        site: "original Delta format source refused",
                        original_job: None,
                        cause: Some(cause),
                        _payment: self.clone(),
                    })))
                })
                .clone(),
        )
    }
    pub(in crate::checked_rows) fn reserve_header(
        &self,
        bytes: usize,
    ) -> std::result::Result<PlanningLease, prisena_plugin_sdk::query_funding::FundingError> {
        self._original_c.planning.reserve(bytes)
    }
}
impl fmt::Debug for Scope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("OriginalDeltaCheckedQueryScope")
    }
}
#[derive(Debug)]
enum NativeFailureCause {
    Dv(super::dv_source::Error),
    Funding(prisena_plugin_sdk::query_funding::FundingError),
    Layout(native_layout::NativeLayoutError),
    Constructor(super::ConstructorError),
    Range(super::range_reader::RangeError),
}
impl fmt::Display for NativeFailureCause {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Funding(cause) => cause.fmt(f),
            Self::Layout(cause) => cause.fmt(f),
            Self::Constructor(cause) => cause.fmt(f),
            Self::Dv(cause) => cause.fmt(f),
            Self::Range(cause) => cause.fmt(f),
        }
    }
}
impl std::error::Error for NativeFailureCause {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(match self {
            Self::Funding(cause) => cause,
            Self::Layout(cause) => cause,
            Self::Constructor(cause) => cause,
            Self::Dv(cause) => cause,
            Self::Range(cause) => cause,
        })
    }
}
impl From<prisena_plugin_sdk::query_funding::FundingError> for NativeFailureCause {
    fn from(cause: prisena_plugin_sdk::query_funding::FundingError) -> Self {
        Self::Funding(cause)
    }
}
impl From<native_layout::NativeLayoutError> for NativeFailureCause {
    fn from(cause: native_layout::NativeLayoutError) -> Self {
        Self::Layout(cause)
    }
}
impl From<super::ConstructorError> for NativeFailureCause {
    fn from(cause: super::ConstructorError) -> Self {
        Self::Constructor(cause)
    }
}
impl From<super::dv_source::Error> for NativeFailureCause {
    fn from(cause: super::dv_source::Error) -> Self {
        Self::Dv(cause)
    }
}
impl From<super::range_reader::RangeError> for NativeFailureCause {
    fn from(cause: super::range_reader::RangeError) -> Self {
        Self::Range(cause)
    }
}

#[derive(Debug)]
struct Failure {
    site: &'static str,
    original_job: Option<prisena_format_worker_runtime::AdapterFailure>,
    cause: Option<NativeFailureCause>,
    _payment: Arc<PlanningPayment>,
}
impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(cause) = &self.cause {
            cause.fmt(f)
        } else if let Some(original) = &self.original_job {
            write!(f, "{}: {}", original.code, original.subject)
        } else {
            f.write_str(self.site)
        }
    }
}
impl std::error::Error for Failure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.cause
            .as_ref()
            .map(|cause| cause as &(dyn std::error::Error + 'static))
    }
}

fn source_developer_detail(cause: &DataFusionError) -> Option<&'static str> {
    let mut current = cause;
    // Inspect known engine wrappers and the Delta-owned failure only. The
    // original P/W owners keep every error and provider allocation.
    for _ in 0..16 {
        current = match current {
            DataFusionError::Shared(inner) => inner,
            DataFusionError::Context(_, inner) | DataFusionError::Diagnostic(_, inner) => inner,
            DataFusionError::ResourcesExhausted(_) => {
                return Some("Managed resources refused the Delta operation");
            }
            DataFusionError::External(error) => {
                if let Some(failure) = error.downcast_ref::<Failure>() {
                    return Some(match failure.cause.as_ref() {
                        Some(NativeFailureCause::Dv(_)) => {
                            "A held Delta deletion vector was refused"
                        }
                        Some(NativeFailureCause::Funding(_)) => {
                            "The original Delta source allowance refused the request"
                        }
                        Some(NativeFailureCause::Layout(_)) => {
                            "The Delta source storage layout could not be quoted"
                        }
                        Some(NativeFailureCause::Constructor(_)) => {
                            "The checked Delta source could not be constructed"
                        }
                        Some(NativeFailureCause::Range(_)) => {
                            "A held Delta member access operation was refused"
                        }
                        None => failure.site,
                    });
                }
                &error.downcast_ref::<FileFailure>()?.cause
            }
            _ => return None,
        };
    }
    None
}
// Scope's OnceLock runs exactly one initializer: either a native Failure Box
// and an Arc<DataFusionError>, or just the Arc around an already-paid projected
// cause. Runtime-owned AdapterFailure strings move without a native clone;
// they are not fabricated format string allowances. Pay both native headers
// before Scope exists and keep credit through every escaping first-error Arc.
fn first_error_control_bytes() -> std::result::Result<usize, native_layout::NativeLayoutError> {
    native_layout::arc_bytes::<DataFusionError>()?
        .checked_add(std::mem::size_of::<Failure>())
        .ok_or(native_layout::NativeLayoutError::Arithmetic)
}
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
                        cause: None,
                        _payment: self.payment.clone(),
                    })))
                })
                .clone(),
        )
    }
    fn typed_error(&self, cause: impl Into<NativeFailureCause>) -> DataFusionError {
        self.payment.typed_error(&self.first_error, cause.into())
    }
    fn range_error(&self, cause: super::range_reader::RangeError) -> DataFusionError {
        self.payment.range_error(&self.first_error, cause)
    }
    pub(in crate::checked_rows) fn remember_projection(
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
    result_owner: Arc<SchemaResultOwner>,
}
// The result transport may retain only immutable values and original payment.
// In particular this does not contain Scope, input, HeldTableInput, a source
// registration, Task, provider/plan, runtime or Job context.
struct SchemaResultOwner {
    _schema: SchemaRef,
    _payment: Arc<PlanningPayment>,
    _control: PlanningLease,
}
impl CheckedQuery {
    pub fn provider(&self) -> Arc<dyn TableProvider> {
        self.provider.clone()
    }
    /// Clone the existing prepaid value-only token. It grants no source read,
    /// success fence or account credit and retains no active source resources.
    pub fn retained_value_owner(&self) -> prisena_plugin_sdk::adapter::RetainedValueOwner {
        prisena_plugin_sdk::adapter::RetainedValueOwner::from_arc(self.result_owner.clone())
    }
    /// Borrow the actual original P, without cloning an account or Task.
    pub(super) fn validation_planning(&self) -> &QueryPlanningOwner {
        &self.scope.planning
    }
    /// Construct only the actual Scope-capturing final-validation state on the
    /// stack. Scope has no guard/slot back-reference, so this creates no cycle.
    /// Its caller prepays the complete instantiated future before boxing it.
    pub(super) fn validation_future(
        &self,
    ) -> impl Future<Output = std::result::Result<(), AdapterFailure>> + Send + 'static + use<>
    {
        let scope = self.scope.clone();
        async move {
            scope.finish().await.map(|_| ()).map_err(|cause| {
                scope.failure_with_cause(
                    "deltaSourceValidationFailed",
                    "delta-query",
                    &cause,
                    "The Delta source could not complete its drain or final validation",
                )
            })
        }
    }
    /// Borrow the actual first SDK/native source cause before conversion.
    pub fn source_failure(&self) -> Option<AdapterFailure> {
        self.scope.source_failure()
    }
    #[track_caller]
    pub(super) fn preview_failure(
        &self,
        cause: &DataFusionError,
        subject: &str,
        fallback: &'static str,
    ) -> AdapterFailure {
        self.scope
            .failure_with_cause("deltaPreviewExecutionFailed", subject, cause, fallback)
    }
    pub fn request_stop(&self) {
        self.scope.request_stop();
    }
    /// Explicit mechanism callers use this same original fence on their stack.
    #[cfg(feature = "test-support")]
    pub async fn finish(&self) -> Result<QueryReadSnapshot> {
        self.scope.finish().await
    }
}
impl Scope {
    #[track_caller]
    fn failure_with_cause(
        &self,
        code: &str,
        subject: &str,
        cause: &DataFusionError,
        fallback: &'static str,
    ) -> AdapterFailure {
        if let Some(failure) = self.source_failure() {
            return failure;
        }
        AdapterFailure::new(code, subject)
            .with_static_developer_detail(source_developer_detail(cause).unwrap_or(fallback))
    }

    /// Borrow the actual first SDK/native source cause before conversion to
    /// the runtime DTO. This preserves sourceChanged/canceled categories.
    fn source_failure(&self) -> Option<AdapterFailure> {
        if let Some(error) = self.first_error.get() {
            let mut cause: &(dyn std::error::Error + 'static) = error.as_ref();
            loop {
                if let Some(failure) = cause.downcast_ref::<Failure>()
                    && let Some(original) = &failure.original_job
                {
                    return Some(original.clone());
                }
                let Some(next) = cause.source() else { break };
                cause = next;
            }
        }
        if let Some(error) = self.input.ranges().reads().first_failure() {
            if let Some(original) = error.adapter_failure() {
                return Some(original.clone());
            }
            if error.refusal()
                == Some(
                    prisena_plugin_sdk::local_table::query_reads::TableReadRefusal::SourceChanged,
                )
            {
                return Some(
                    AdapterFailure::new("sourceChanged", "delta-query")
                        .with_static_developer_detail(
                            "A held Delta member ended before its captured extent",
                        ),
                );
            }
        }
        None
    }
    /// Nonblocking stop on every exit. Actual completion still joins each
    /// registered producer and runs the same Required final fence separately.
    fn request_stop(&self) {
        self.closing.store(true, Ordering::Release);
        self.input.ranges().request_close();
        if let Ok(drains) = self.drains.lock() {
            for drain in drains.iter() {
                let _ = drain.request_close();
            }
        }
    }
    /// Close registrations, join every real queued/running SDK producer, then
    /// run the same input's final Required fence. Values have a separate Drop.
    async fn finish(&self) -> Result<QueryReadSnapshot> {
        let drains = {
            self.closing.store(true, Ordering::Release);
            let mut guards = self
                .drains
                .lock()
                .map_err(|_| self.error("source drain registry poisoned"))?;
            std::mem::take(&mut *guards)
        };
        let mut failed = None;
        for drain in drains {
            if let Err(error) = drain.close_and_wait().await {
                failed = Some(error);
            }
        }
        let final_source = self
            .input
            .ranges()
            .finish()
            .await
            .map_err(|cause| self.range_error(cause));
        // An ordinary optimizer may remove a refused source from its final
        // plan. Source drain/final validation must still occur, and that first
        // actual refusal cannot disappear merely because no rows are fetched.
        if let Some(error) = self.first_error.get() {
            return Err(DataFusionError::Shared(error.clone()));
        }
        if let Some(error) = failed {
            return Err(error);
        }
        final_source
    }
}
/// Before native preparation payment, refusals contain only static/typed data.
/// Once that payment exists, every real preparation cause keeps it (and the
/// same original C/P) until that cause's last Drop. This does not qualify the
/// caller's still-explicit fixture subdivision as a complete planning bill.
#[derive(Debug)]
pub struct QueryPreparationFailure {
    inner: PreparationFailure,
}
#[derive(Debug)]
enum PreparationFailure {
    Profile(&'static str),
    Funding(prisena_plugin_sdk::query_funding::FundingError),
    Layout(native_layout::NativeLayoutError),
    Paid {
        cause: DataFusionError,
        _payment: Arc<PlanningPayment>,
    },
}
/// Observation only; this weak witness creates no source or planning credit.
#[cfg(feature = "test-support")]
#[derive(Clone)]
pub struct QueryPreparationWitness(Weak<PlanningPayment>);
#[cfg(feature = "test-support")]
impl QueryPreparationWitness {
    /// Observe the original native payment's strong lifetime only.
    #[cfg(feature = "test-support")]
    pub fn is_live(&self) -> bool {
        self.0.strong_count() != 0
    }
}
impl QueryPreparationFailure {
    /// Error aliases retain this same owner; a witness supplies no credit.
    #[cfg(feature = "test-support")]
    pub fn payment_witness(&self) -> Option<QueryPreparationWitness> {
        match &self.inner {
            PreparationFailure::Paid { _payment, .. } => {
                Some(QueryPreparationWitness(Arc::downgrade(_payment)))
            }
            _ => None,
        }
    }
    fn profile(message: &'static str) -> Self {
        Self {
            inner: PreparationFailure::Profile(message),
        }
    }
}
impl From<prisena_plugin_sdk::query_funding::FundingError> for QueryPreparationFailure {
    fn from(cause: prisena_plugin_sdk::query_funding::FundingError) -> Self {
        Self {
            inner: PreparationFailure::Funding(cause),
        }
    }
}
impl From<native_layout::NativeLayoutError> for QueryPreparationFailure {
    fn from(cause: native_layout::NativeLayoutError) -> Self {
        Self {
            inner: PreparationFailure::Layout(cause),
        }
    }
}
impl fmt::Display for QueryPreparationFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.inner {
            PreparationFailure::Profile(message) => f.write_str(message),
            PreparationFailure::Funding(cause) => cause.fmt(f),
            PreparationFailure::Layout(cause) => cause.fmt(f),
            PreparationFailure::Paid { cause, .. } => cause.fmt(f),
        }
    }
}
impl std::error::Error for QueryPreparationFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match &self.inner {
            PreparationFailure::Profile(_) => None,
            PreparationFailure::Funding(cause) => Some(cause),
            PreparationFailure::Layout(cause) => Some(cause),
            PreparationFailure::Paid { cause, .. } => Some(cause),
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct NativePreparationControls {
    token_slots: usize,
    payment_arc: usize,
    scope_arc: usize,
    request_vector: usize,
    drain_vector: usize,
    token_vector: usize,
    native_mutexes: usize,
    first_preparation_error_box: usize,
    first_preparation_error_string: usize,
    total: usize,
}
const TASK_IDENTIFIER_MISMATCH: &str = "original Task identifier size changed";
// Each row group can add one short tail (or a zero-row handoff). Sum of
// per-group ceil(rows/batch) is bounded by ceil(total/batch) + group_count.
// Counting only total rows would underprice many small row groups.
fn batch_token_slots(
    rows: usize,
    groups: usize,
    batch_rows: usize,
) -> std::result::Result<usize, native_layout::NativeLayoutError> {
    if batch_rows == 0 {
        return Err(native_layout::NativeLayoutError::Profile);
    }
    rows.div_ceil(batch_rows)
        .checked_add(groups)
        .and_then(|n| n.checked_mul(MAX_HANDOFFS))
        .ok_or(native_layout::NativeLayoutError::Arithmetic)
}
impl NativePreparationControls {
    // All dimensions come from the actual frozen Task or the same physical
    // helper's hard row bound. No observed total or caller byte count selects
    // this source subtotal. ID String and first-error headers are paid apart.
    fn for_task(actual: &TaskContext) -> std::result::Result<Self, QueryPreparationFailure> {
        let batch_rows = actual.session_config().batch_size().min(256);
        if batch_rows == 0 {
            return Err(QueryPreparationFailure::profile("zero actual batch size"));
        }
        let limits = prisena_parquet_admission::physical::PhysicalLimits::default().footer;
        let rows = usize::try_from(limits.max_rows)
            .map_err(|_| native_layout::NativeLayoutError::Arithmetic)?;
        let token_slots = batch_token_slots(rows, limits.max_row_groups, batch_rows)?;
        fn vector<T>(slots: usize) -> std::result::Result<usize, native_layout::NativeLayoutError> {
            std::alloc::Layout::array::<T>(slots)
                .map(|layout| layout.size())
                .map_err(|_| native_layout::NativeLayoutError::Arithmetic)
        }
        let mut parts = Self {
            token_slots,
            payment_arc: native_layout::arc_bytes::<PlanningPayment>()?,
            scope_arc: native_layout::arc_bytes::<Scope>()?,
            request_vector: vector::<PlanningLease>(PlanningKind::CAPACITY)?,
            drain_vector: vector::<SourceDrain>(MAX_HANDOFFS)?,
            token_vector: vector::<super::range_reader::BatchToken>(token_slots)?,
            // Selected Rust1.98.1 macOS pthread OnceBox: one64B request per
            // Mutex. All three locks initialize serially before publication,
            // so no losing concurrent first-initializer requests are hidden.
            native_mutexes: 3 * 64,
            // Preparation is sequential and stops at its first error. The
            // evaluator/result-token path boxes ConstructorError; provider debit
            // can box FundingError. Their actual payload maximum is prepaid.
            first_preparation_error_box: std::mem::size_of::<super::ConstructorError>().max(
                std::mem::size_of::<prisena_plugin_sdk::query_funding::FundingError>(),
            ),
            first_preparation_error_string: TASK_IDENTIFIER_MISMATCH.len(),
            total: 0,
        };
        parts.total = [
            parts.payment_arc,
            parts.scope_arc,
            parts.request_vector,
            parts.drain_vector,
            parts.token_vector,
            parts.native_mutexes,
            parts.first_preparation_error_box,
            parts.first_preparation_error_string,
        ]
        .into_iter()
        .try_fold(0usize, |n, term| {
            n.checked_add(term)
                .ok_or(native_layout::NativeLayoutError::Arithmetic)
        })?;
        Ok(parts)
    }
}
/// Original-Task native prefix paid before the evaluator is constructed.
/// This is one source subtotal, not C, SDK/scan/working or row authority.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CheckedQueryPreparationParts {
    /// Typed Scope/payment/container/lock and first preparation failure requests.
    pub native_controls: usize,
    /// Actual original immutable Task identifier String clone.
    pub task_identifier: usize,
    /// Native once-only first-error Box/Arc payloads.
    pub first_error: usize,
    /// Checked prefix sum, before the separate evaluator-control reservation.
    pub total: usize,
}
impl FundedQueryInput {
    /// Pure quote from this same original funded input and actual Task. A
    /// caller can withhold later source credit without an unexplained fixture
    /// amount masking the actual evaluator's next reservation failure.
    #[cfg(feature = "test-support")]
    pub fn checked_query_preparation_parts(
        &self,
        actual: &LocalLiveReadContext<'_>,
    ) -> std::result::Result<CheckedQueryPreparationParts, QueryPreparationFailure> {
        self.preparation_parts_for_task(actual.task_context)
            .map(|(_, parts)| parts)
    }
    fn preparation_parts_for_task(
        &self,
        actual: &Arc<TaskContext>,
    ) -> std::result::Result<
        (NativePreparationControls, CheckedQueryPreparationParts),
        QueryPreparationFailure,
    > {
        if !Weak::ptr_eq(&self.task, &Arc::downgrade(actual)) {
            return Err(QueryPreparationFailure::profile(
                "different original Delta constructor Task",
            ));
        }
        let original_files = self
            .fixture
            ._payment
            .held
            .session
            .inspection
            .active_files
            .len();
        if original_files > super::original_input::MAX_ACTIVE_ADDS
            || self.fixture.snapshot.reconciled_seed_file_count() != Some(original_files)
            || (0..original_files).any(|index| {
                self.fixture
                    .snapshot
                    .reconciled_seed_path_at(index)
                    .is_none()
            })
        {
            return Err(QueryPreparationFailure::profile(
                "original complete 0..16-file seed differs",
            ));
        }
        self.fixture
            ._payment
            ._planning
            .validate_resource_context(actual)?;
        let controls = NativePreparationControls::for_task(actual)?;
        let mut parts = CheckedQueryPreparationParts {
            native_controls: controls.total,
            task_identifier: self.task_session_id_bytes,
            first_error: first_error_control_bytes()?,
            total: 0,
        };
        parts.total = parts
            .native_controls
            .checked_add(parts.task_identifier)
            .and_then(|n| n.checked_add(parts.first_error))
            .ok_or(native_layout::NativeLayoutError::Arithmetic)?;
        Ok((controls, parts))
    }
    /// Caller-paid mechanism composition. This makes an actual executable
    /// official provider; it is not the eventual qualified whole-Query bill.
    /// `planning_storage` caps the independently derived native preparation
    /// controls; the source reserves only their exact subtotal. This does not
    /// qualify the separate metadata/logical/physical/working source bill.
    #[cfg(feature = "test-support")]
    pub fn checked_query(
        self,
        actual: &LocalLiveReadContext<'_>,
        planning_storage: usize,
    ) -> std::result::Result<CheckedQuery, QueryPreparationFailure> {
        self.checked_query_for_task(
            actual.task_context,
            planning_storage,
            96 * 1024 * 1024,
            None,
        )
    }

    pub(super) fn checked_query_for_task(
        self,
        actual: &Arc<TaskContext>,
        planning_storage: usize,
        working_bytes: usize,
        #[cfg(feature = "test-support")] after_checked_batch: Option<Arc<dyn Fn() + Send + Sync>>,
    ) -> std::result::Result<CheckedQuery, QueryPreparationFailure> {
        let (controls, prefix) = self.preparation_parts_for_task(actual)?;
        let planning = self.fixture._payment._planning.clone();
        let provider_control_bytes = native_layout::arc_bytes::<CheckedProvider>()?
            .checked_add(native_layout::core_controls()?.provider_arc)
            .ok_or(native_layout::NativeLayoutError::Arithmetic)?;
        let result_control_bytes = native_layout::arc_bytes::<SchemaResultOwner>()?;
        if prefix.total > planning_storage {
            return Err(QueryPreparationFailure::profile(
                "native preparation prefix exceeds caller ceiling",
            ));
        }
        // The witness was captured from the same immutable actual Task's
        // constructor state before adapter entry, without cloning its String.
        let session_id_fee = planning.reserve(prefix.task_identifier)?;
        let first_error_fee = planning.reserve(prefix.first_error)?;
        let lease = planning.reserve(controls.total)?;
        let payment = Arc::new(PlanningPayment {
            requests: Mutex::new(PlanningRequests {
                counts: [0; PlanningKind::COUNT],
                values: Vec::with_capacity(PlanningKind::CAPACITY),
            }),
            _original_c: self.fixture._payment._constructor.clone(),
            _session_id: session_id_fee,
            _first_error: first_error_fee,
            _lease: lease,
        });
        // Only this thread owns the new registry: initialize its lazy native
        // lock before sharing the payment with Scope/metadata/results.
        drop(
            payment
                .requests
                .lock()
                .expect("private new planning registry"),
        );
        let original_payment = payment.clone();
        let prepare = || -> Result<CheckedQuery> {
            let engine = EvaluationOnly::new(&planning)
                .map_err(|error| DataFusionError::External(Box::new(error)))?;
            let provider = self.fixture.provider.as_ref().clone();
            let drains = Mutex::new(Vec::with_capacity(MAX_HANDOFFS));
            drop(drains.lock().expect("private new source drain registry"));
            let tokens = Mutex::new(Vec::with_capacity(controls.token_slots));
            drop(tokens.lock().expect("private new batch token registry"));
            let session_id = actual.session_id();
            if session_id.len() != self.task_session_id_bytes {
                return Err(DataFusionError::Execution(TASK_IDENTIFIER_MISMATCH.into()));
            }
            let scope = Arc::new_cyclic(|weak| Scope {
                self_weak: weak.clone(),
                actual: self.task.clone(),
                session_id,
                input: self,
                planning,
                working_bytes,
                #[cfg(feature = "test-support")]
                after_checked_batch,
                engine,
                drains,
                tokens,
                opens: AtomicUsize::new(0),
                closing: std::sync::atomic::AtomicBool::new(false),
                first_error: std::sync::OnceLock::new(),
                payment,
            });
            scope.retain_planning_request(PlanningKind::Provider, provider_control_bytes)?;
            let provider: Arc<dyn TableProvider> = Arc::new(CheckedProvider {
                inner: Arc::new(provider.with_read_context(scope.clone())),
                scope: scope.clone(),
            });
            let token_control = scope
                .planning
                .reserve(result_control_bytes)
                .map_err(|error| {
                    DataFusionError::External(Box::new(super::ConstructorError::Funding(error)))
                })?;
            let result_owner = Arc::new(SchemaResultOwner {
                _schema: provider.schema(),
                _payment: scope.payment.clone(),
                _control: token_control,
            });
            Ok(CheckedQuery {
                provider,
                scope,
                result_owner,
            })
        };
        prepare().map_err(|cause| QueryPreparationFailure {
            inner: PreparationFailure::Paid {
                cause,
                _payment: original_payment,
            },
        })
    }
}
struct MetadataActivity {
    actual: TableActivity,
    payment: Arc<MetadataActivityPayment>,
}
// A native error can outlive the actual SDK activity. This owner retains only
// source-free original payment and native headers, never the live activity.
struct MetadataActivityPayment {
    _scope: Arc<PlanningPayment>,
    _lease: PlanningLease,
}
impl MetadataActivityPayment {
    fn bytes() -> std::result::Result<usize, native_layout::NativeLayoutError> {
        [
            native_layout::arc_bytes::<Self>()?,
            std::mem::size_of::<MetadataActivity>(),
            std::mem::size_of::<MetadataFailure>(),
        ]
        .into_iter()
        .try_fold(0usize, |n, term| {
            n.checked_add(term)
                .ok_or(native_layout::NativeLayoutError::Arithmetic)
        })
    }
}
impl fmt::Debug for MetadataActivity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("OriginalDeltaMetadataProducer")
    }
}
impl DeltaMetadataActivity for MetadataActivity {
    fn checkpoint(&self) -> Result<()> {
        // This private activity is owned by one real replay producer, which
        // exits on its first failed checkpoint. Its failure Box is prepaid at
        // registration, before SDK checks, rather than trying a fresh P debit
        // while reporting a stop/error at an exhausted source ledger.
        match self.actual.check() {
            Ok(()) => Ok(()),
            Err(cause) => Err(DataFusionError::External(Box::new(MetadataFailure {
                cause,
                _payment: self.payment.clone(),
            }))),
        }
    }
}
struct MetadataFailure {
    cause: prisena_plugin_sdk::local_table::query_reads::TableReadError,
    _payment: Arc<MetadataActivityPayment>,
}
impl fmt::Debug for MetadataFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MetadataFailure")
            .field("cause", &self.cause)
            .finish_non_exhaustive()
    }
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
fn limit_input_leaf(input: &Arc<dyn ExecutionPlan>) -> &Arc<dyn ExecutionPlan> {
    let mut child = input;
    // LimitPushdown adds a GlobalLimit for a single-partition input or
    // an offset (DF55.1 limit_pushdown.rs442). Both official Limit nodes
    // use LimitStream's original RecordBatch or zero-copy slices; skipped
    // empty placeholders are consumed internally (limit.rs620--667).
    // No copying/merging operator acquires a source receipt here.
    loop {
        if let Some(limit) = child.downcast_ref::<LocalLimitExec>() {
            child = limit.input();
        } else if let Some(limit) = child.downcast_ref::<GlobalLimitExec>() {
            child = limit.input();
        } else {
            break;
        }
    }
    child
}

impl Scope {
    fn original_physical_input(
        &self,
        plan: &DeltaScanExec,
        input: &Arc<dyn ExecutionPlan>,
    ) -> Result<()> {
        let child = limit_input_leaf(input);
        if self
            .input
            .fixture
            ._payment
            .held
            .session
            .inspection
            .active_files
            .is_empty()
        {
            // The official zero-file plan uses EmptyExec, not a made-up data
            // source/carrier. Anchor candidate identity to this actual original
            // Delta plan; replacement APIs preserve that induction. A foreign
            // EmptyExec with equal schema does not acquire its source origin.
            let original = limit_input_leaf(plan.input());
            if self.input.fixture.snapshot.reconciled_seed_file_count() != Some(0)
                || !child.is::<deltalake_core::datafusion::physical_plan::empty::EmptyExec>()
                || !Arc::ptr_eq(child, original)
                || input.properties().partitioning.partition_count() != 1
            {
                return Err(
                    self.error("empty Delta input is not its actual original empty seed plan")
                );
            }
            return Ok(());
        }
        let config = child
            .downcast_ref::<DataSourceExec>()
            .and_then(|exec| exec.data_source().downcast_ref::<FileScanConfig>())
            .ok_or_else(|| {
                self.error("Delta transform requires its actual original checked file source")
            })?;
        let source = config
            .file_source
            .downcast_ref::<CheckedFileSource>()
            .ok_or_else(|| {
                self.error("Delta transform requires its actual original checked file source")
            })?;
        source.bindings.validate(self, config)?;
        if !std::ptr::eq(source.scope.as_ref(), self)
            || input.properties().partitioning.partition_count() != 1
        {
            return Err(self.error("Delta physical source Scope/partition changed"));
        }
        Ok(())
    }
    fn original_dv_input(&self) -> bool {
        self.input
            .fixture
            ._payment
            .held
            .session
            .inspection
            .active_files
            .iter()
            .any(|add| add.deletion_vector.is_some())
    }
    fn dv_error(&self, cause: super::dv_source::Error) -> DataFusionError {
        match cause {
            super::dv_source::Error::Interrupted(cause) => cause,
            other => self.typed_error(other),
        }
    }
    fn prepay_metadata_scan(&self) -> Result<()> {
        self.checkpoint()?;
        let parts = self.input.layout;
        let kernel = self
            .input
            .metadata_kernel_parts()
            .map_err(|cause| self.typed_error(cause))?;
        let arrow = parts
            .arrow_components()
            .map_err(|cause| self.typed_error(cause))?;
        let df = self
            .input
            .metadata_datafusion_parts()
            .map_err(|cause| self.typed_error(cause))?;
        let core = super::source_funding::metadata_core_parts()
            .map_err(|cause| self.typed_error(cause))?;
        let mut bytes = kernel
            .physical_field_paths
            .checked_add(kernel.scan_file_partition_map)
            .and_then(|bytes| bytes.checked_add(core.before_scan))
            .ok_or_else(|| self.error("metadata planning sum overflow"))?;
        for term in kernel.kernel.into_iter().chain(arrow).chain(df) {
            bytes = bytes
                .checked_add(term)
                .ok_or_else(|| self.error("metadata planning sum overflow"))?;
        }
        if self.original_dv_input() {
            let inspection = &self.input.fixture._payment.held.session.inspection;
            let shape = native_layout::ExecutionDvInputLayout {
                vectors: inspection
                    .active_files
                    .iter()
                    .filter(|add| add.deletion_vector.is_some())
                    .count(),
                path_bytes: inspection
                    .active_files
                    .iter()
                    .filter_map(|add| add.deletion_vector.as_ref())
                    .try_fold(0usize, |n, dv| {
                        n.checked_add(dv.identity.path_or_inline.len())
                    })
                    .ok_or_else(|| self.error("DV planning path arithmetic"))?,
            };
            let extra = parts
                .execution_dv_planning_components(shape)
                .map_err(|cause| self.typed_error(cause))?;
            for term in [
                extra.descriptor_strings,
                extra.deferred_sets,
                extra.physical_dv_state,
                extra.virtual_schema,
            ] {
                bytes = bytes
                    .checked_add(term)
                    .ok_or_else(|| self.error("DV planning sum overflow"))?;
            }
        }
        self.retain_planning_request(PlanningKind::Scan, bytes)
    }
    fn reserve_planning(&self, bytes: usize) -> Result<PlanningLease> {
        self.planning
            .reserve(bytes)
            .map_err(|cause| self.typed_error(cause))
    }

    fn retain_planning_request(&self, kind: PlanningKind, bytes: usize) -> Result<()> {
        self.retain_planning_request_with(kind, |_| Ok(bytes))
    }
    fn retain_planning_request_with(
        &self,
        kind: PlanningKind,
        quote: impl FnOnce(usize) -> Result<usize>,
    ) -> Result<()> {
        let mut owners = self
            .payment
            .requests
            .lock()
            .map_err(|_| self.error("planning registry poisoned"))?;
        let count = owners.counts[kind as usize];
        if count == kind.limit() {
            return Err(self.error("planning mechanism limit"));
        }
        // Quote and publish the next actual call under the same lock. A
        // concurrent partition cannot reuse an earlier metric-growth ordinal.
        let bytes = quote(count + 1)?;
        // The optimizer drops these enum decisions before preparing the Query.
        // Every invocation still consumes its original mechanism slot.
        let job = &self.input.fixture.control.job;
        if !matches!(kind, PlanningKind::FilterDecisions)
            || !job.worker_memory_ceiling_active_for_query()
        {
            owners.values.push(self.reserve_planning(bytes)?);
        }
        owners.counts[kind as usize] = count + 1;
        Ok(())
    }
}
#[derive(Debug)]
struct CheckedProvider {
    inner: Arc<dyn TableProvider>,
    scope: Arc<Scope>,
}
// Direct delegation preserves the exact official plan/future. Synchronous
// admission precedes Box::pin inside that provider; no replacement plan or
// runtime is constructed. Residual DF filters keep kernel NoPredicate closed.
impl TableProvider for CheckedProvider {
    fn schema(&self) -> SchemaRef {
        self.inner.schema()
    }
    fn table_type(&self) -> deltalake_core::datafusion::logical_expr::TableType {
        self.inner.table_type()
    }
    fn constraints(&self) -> Option<&deltalake_core::datafusion::common::Constraints> {
        self.inner.constraints()
    }
    fn supports_filters_pushdown(
        &self,
        filters: &[&deltalake_core::datafusion::logical_expr::Expr],
    ) -> Result<Vec<deltalake_core::datafusion::logical_expr::TableProviderFilterPushDown>> {
        use deltalake_core::datafusion::logical_expr::TableProviderFilterPushDown;
        let count = filters.len();
        if count > 0 {
            let bytes = std::alloc::Layout::array::<TableProviderFilterPushDown>(count)
                .map_err(|_| self.scope.error("filter decision Layout overflow"))?
                .size();
            self.scope
                .retain_planning_request(PlanningKind::FilterDecisions, bytes)?;
        }
        Ok(vec![TableProviderFilterPushDown::Unsupported; count])
    }
    fn scan<'a, 'b, 'c, 'd, 'async_trait>(
        &'a self,
        session: &'b dyn Session,
        projection: Option<&'c Vec<usize>>,
        filters: &'d [deltalake_core::datafusion::logical_expr::Expr],
        limit: Option<usize>,
    ) -> Pin<
        Box<
            dyn Future<
                    Output = Result<
                        Arc<dyn deltalake_core::datafusion::physical_plan::ExecutionPlan>,
                    >,
                > + Send
                + 'async_trait,
        >,
    >
    where
        'a: 'async_trait,
        'b: 'async_trait,
        'c: 'async_trait,
        'd: 'async_trait,
        Self: 'async_trait,
    {
        let admission = if filters.is_empty() {
            self.scope
                .session(session)
                .and_then(|_| self.scope.prepay_metadata_scan())
        } else {
            Err(self
                .scope
                .error("checked kernel metadata requires residual filters"))
        };
        match admission {
            Ok(()) => self.inner.scan(session, projection, filters, limit),
            Err(error) => Box::pin(async move { Err(error) }),
        }
    }
}
impl DeltaReadContext for Scope {
    fn input_batch_policy(&self) -> DeltaInputBatchPolicy {
        DeltaInputBatchPolicy::PreserveOriginalBatches
    }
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
                                cause: None,
                                _payment: self.payment.clone(),
                            })))
                        })
                        .clone(),
                )
            })
    }
    fn metadata_activity(&self) -> Result<Option<Box<dyn DeltaMetadataActivity>>> {
        self.checkpoint()?;
        let bytes = MetadataActivityPayment::bytes()
            .map_err(|_| self.error("metadata activity header Layout overflow"))?;
        let lease = self.reserve_planning(bytes)?;
        let payment = Arc::new(MetadataActivityPayment {
            _scope: self.payment.clone(),
            _lease: lease,
        });
        match self.input.ranges().reads().register_activity() {
            Ok(actual) => Ok(Some(Box::new(MetadataActivity { actual, payment }))),
            Err(cause) => Err(DataFusionError::External(Box::new(MetadataFailure {
                cause,
                _payment: payment,
            }))),
        }
    }
    fn before_plan_rebuild(
        &self,
        plan: &DeltaScanExec,
        input: &Arc<dyn deltalake_core::datafusion::physical_plan::ExecutionPlan>,
        recompute: bool,
    ) -> Result<()> {
        self.checkpoint()?;
        self.original_physical_input(plan, input)?;
        if input.schema() != plan.input().schema() {
            return Err(self.error("Delta physical source schema changed"));
        }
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
            .map_err(|cause| self.typed_error(cause))?;
        self.retain_planning_request(PlanningKind::Rebuild, bytes)
    }
    fn validate_execution(&self, actual: &TaskContext) -> Result<()> {
        self.checkpoint()?;
        if self.actual.as_ptr() != std::ptr::from_ref(actual) {
            return Err(self.error("execution Task is not the original submitted allocation"));
        }
        self.planning
            .validate_resource_context(actual)
            .map_err(|cause| self.typed_error(cause))
    }
    fn bind_execution_task(&self, actual: &Arc<TaskContext>) -> Result<()> {
        self.validate_execution(actual)?;
        if !Weak::ptr_eq(&self.actual, &Arc::downgrade(actual)) {
            return Err(self.error("execution Task Arc changed"));
        }
        Ok(())
    }
    fn before_execution(&self, plan: &DeltaScanExec, actual: &Arc<TaskContext>) -> Result<()> {
        self.bind_execution_task(actual)?;
        self.original_physical_input(plan, plan.input())?;
        // Before child work, pay this exact Delta stream, its actual ID String,
        // both real schema factories and all six baseline metric owners/slots.
        // The ordinal is this scope's serialized actual admission count.
        self.retain_planning_request_with(PlanningKind::CoreExecution, |ordinal| {
            let parts = if self.original_dv_input() {
                plan.native_original_execution_dv_parts(ordinal)
            } else {
                plan.native_execution_parts(ordinal)
            };
            parts
                .and_then(|parts| {
                    let mapped = super::mapping_source::mode(
                        &self.input.fixture._payment.held.session.inspection,
                    )
                    .is_some();
                    let metadata = if mapped {
                        native_layout::mapped_logical_metadata_clone(
                            &self
                                .input
                                .fixture
                                .snapshot
                                .table_configuration()
                                .logical_schema(),
                        )?
                    } else {
                        0
                    };
                    parts
                        .total
                        .checked_add(metadata)
                        .ok_or(native_layout::NativeLayoutError::Arithmetic)
                })
                .map_err(|cause| self.typed_error(cause))
        })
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
        let virtuals = request.table_schema.virtual_columns();
        let physical_dv = self.original_dv_input()
            && virtuals.len() == 1
            && virtuals[0].name() == "__delta_rs_physical_position"
            && virtuals[0]
                .try_extension_type::<deltalake_core::parquet::arrow::RowNumber>()
                .is_ok();
        if request.store_url.as_str() != "file:///"
            || !virtuals.is_empty() && !physical_dv
            || request.table_schema.table_partition_cols().len() != 1
        {
            return Err(self.error("whole-file local checked schema/store profile"));
        }
        let scope = self
            .self_weak
            .upgrade()
            .ok_or_else(|| self.error("original Delta scope has ended"))?;
        let metric_set = self
            .input
            .metadata_datafusion_parts()
            .map_err(|cause| self.typed_error(cause))?[4];
        let controls = native_layout::arc_bytes::<CheckedFileSource>()
            .and_then(|bytes| {
                native_layout::arc_bytes::<RefusedSource>().and_then(|refusal| {
                    bytes
                        .checked_add(refusal)
                        .and_then(|n| n.checked_add(metric_set))
                        .ok_or(native_layout::NativeLayoutError::Arithmetic)
                })
            })
            .map_err(|cause| self.typed_error(cause))?;
        self.retain_planning_request(PlanningKind::FileSource, controls)?;
        let bindings = FileBindings::new(&scope, request.files)?;
        Ok(DeltaFileSource::FileSource(CheckedFileSource::new(
            scope,
            request.table_schema.clone(),
            session.config().batch_size(),
            bindings,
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
        let mapped =
            super::mapping_source::mode(&self.input.fixture._payment.held.session.inspection)
                .is_some();
        let parts = if mapped {
            self.input.layout.mapped_row_transform_components()
        } else {
            self.input
                .layout
                .flat_dv_or_no_dv_transform_components(self.original_dv_input())
        }
        .map_err(super::constructor_candidate_refusal)
        .map_err(|cause| self.typed_error(cause))?;
        super::range_reader::projection_payment(
            origin,
            input,
            output,
            parts,
            self.self_weak.clone(),
        )
        .map(Some)
        .map_err(|cause| self.range_error(cause))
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
        let root = self
            .input
            .fixture
            .snapshot
            .table_configuration()
            .table_root();
        let original = &self
            .input
            .fixture
            ._payment
            .held
            .session
            .inspection
            .active_files;
        let matches = original.iter().enumerate().any(|(index, add)| {
            add.size == size
                && self
                    .input
                    .fixture
                    .snapshot
                    .reconciled_seed_path_at(index)
                    .is_some_and(|seed| encoded_member_matches(root, seed, url))
        });
        if !matches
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
    fn deletion_vector_read_mode(
        &self,
    ) -> deltalake_core::delta_datafusion::DeltaDeletionVectorReadMode {
        if self.original_dv_input() {
            deltalake_core::delta_datafusion::DeltaDeletionVectorReadMode::OriginalExecution
        } else {
            deltalake_core::delta_datafusion::DeltaDeletionVectorReadMode::KernelPlanning
        }
    }
    fn original_execution_dv_error(&self, reason: &'static str) -> DataFusionError {
        self.error(reason)
    }
    fn admit_deletion_vector(
        &self,
        url: &Url,
        descriptor: &DeletionVectorDescriptor,
    ) -> Result<()> {
        self.checkpoint()?;
        let held = &self.input.fixture._payment.held;
        super::dv_source::profile(&held.session.inspection).map_err(|reason| self.error(reason))?;
        let root = self
            .input
            .fixture
            .snapshot
            .table_configuration()
            .table_root();
        let valid =
            held.session
                .inspection
                .active_files
                .iter()
                .enumerate()
                .any(|(index, add)| {
                    add.deletion_vector.as_ref().is_some_and(|original| {
                        super::dv_source::core_matches(original, descriptor)
                    }) && self
                        .input
                        .fixture
                        .snapshot
                        .reconciled_seed_path_at(index)
                        .is_some_and(|seed| encoded_member_matches(root, seed, url))
                });
        if !valid {
            return Err(self.error("DV descriptor differs from the original held Add"));
        }
        // No external Data or mask/decoder is requested in this planning hook.
        Ok(())
    }
}

// The private caller already admitted canonical absolute root and one normal
// leaf references. Core seed.path is encode_path(typed Add.path), where the
// typed Add and leaf each decode the original log spelling once and were
// checked equal during C. No URI is opened or reconstructed by these checks.
fn encoded_member_matches(root: &Url, seed: &str, candidate: &Url) -> bool {
    candidate.as_str().strip_prefix(root.as_str()) == Some(seed)
}
fn raw_member_matches(root: &std::path::Path, relative: &str, candidate: &Path) -> bool {
    let Some(root) = root.to_str() else {
        return false;
    };
    let root = root.trim_start_matches('/');
    let candidate: &str = candidate.as_ref();
    if root.is_empty() {
        candidate == relative
    } else {
        candidate
            .strip_prefix(root)
            .and_then(|tail| tail.strip_prefix('/'))
            == Some(relative)
    }
}

#[path = "query_file_binding.rs"]
mod query_file_binding;
use query_file_binding::FileBindings;

struct CheckedFileSource {
    self_weak: Weak<Self>,
    scope: Arc<Scope>,
    schema: TableSchema,
    batch_size: usize,
    metrics: ExecutionPlanMetricsSet,
    bindings: FileBindings,
    refusal: Arc<RefusedSource>,
}
impl fmt::Debug for CheckedFileSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("OriginalDeltaWholeFileSource")
    }
}
impl CheckedFileSource {
    fn new(
        scope: Arc<Scope>,
        schema: TableSchema,
        batch_size: usize,
        bindings: FileBindings,
    ) -> Arc<Self> {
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
            bindings,
            refusal,
        })
    }
}
impl FileSource for CheckedFileSource {
    fn create_file_opener(
        &self,
        _: Arc<dyn ObjectStore>,
        config: &FileScanConfig,
        _: usize,
    ) -> Result<Arc<dyn FileOpener>> {
        self.scope.checkpoint()?;
        self.bindings.validate(&self.scope, config)?;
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
        let bytes =
            native_layout::arc_bytes::<Opener>().map_err(|cause| self.scope.typed_error(cause))?;
        let fee = self.scope.reserve_planning(bytes)?;
        Ok(Arc::new(Opener { source, _fee: fee }))
    }
    fn table_schema(&self) -> &TableSchema {
        &self.schema
    }
    fn with_batch_size(&self, batch_size: usize) -> Arc<dyn FileSource> {
        if batch_size == self.batch_size
            && let Some(source) = self.self_weak.upgrade()
        {
            return source;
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
struct FileErrorPayment {
    _original_c: Arc<super::ConstructorValuePayment>,
    _lease: PlanningLease,
}
// This quote cannot produce an owning native/kernel/source error. Adapt the
// same closed cause only at the actual opener, after this allocation-free sum.
#[derive(Debug)]
enum FileErrorQuoteError {
    RangeControl(&'static str),
    Layout(native_layout::NativeLayoutError),
}
impl FileErrorQuoteError {
    fn into_cause(self) -> NativeFailureCause {
        match self {
            Self::RangeControl(reason) => super::range_reader::RangeError::Invalid(reason).into(),
            Self::Layout(cause) => cause.into(),
        }
    }
}
impl FileErrorPayment {
    fn bytes() -> std::result::Result<usize, FileErrorQuoteError> {
        let source = super::range_reader::range_scope_control_parts()
            .map_err(FileErrorQuoteError::RangeControl)?;
        // PhysicalError/FooterError are fixed enums; only Interrupted carries
        // its already-paid cause. The outer native callback can additionally
        // own JobFailure+canceled Strings, PhysicalError and RangeError Boxes.
        // The SDK retains/quotes its own typed source/working failures.
        [
            native_layout::arc_bytes::<Self>().map_err(FileErrorQuoteError::Layout)?,
            std::mem::size_of::<FileFailure>(),
            source.job_error_box,
            source.canceled_strings,
            source.physical_error_box,
            source.engine_error_box,
            std::mem::size_of::<prisena_plugin_sdk::query_funding::FundingError>(),
        ]
        .into_iter()
        .try_fold(0usize, |n, term| {
            n.checked_add(term).ok_or(FileErrorQuoteError::Layout(
                native_layout::NativeLayoutError::Arithmetic,
            ))
        })
    }
    fn retain(self: &Arc<Self>, cause: DataFusionError) -> DataFusionError {
        // Preserve every exact Shared identity. This does not classify it as
        // cooperative; only the SDK's original registered stop can do that.
        if matches!(cause, DataFusionError::Shared(_)) {
            return cause;
        }
        DataFusionError::External(Box::new(FileFailure {
            cause,
            _payment: self.clone(),
        }))
    }
}
struct FileFailure {
    cause: DataFusionError,
    _payment: Arc<FileErrorPayment>,
}
impl fmt::Debug for FileFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.cause, f)
    }
}
impl fmt::Display for FileFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.cause, f)
    }
}
impl std::error::Error for FileFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.cause)
    }
}
impl FileOpener for Opener {
    fn open(&self, file: PartitionedFile) -> Result<FileOpenFuture> {
        let scope = &self.source.scope;
        scope.checkpoint()?;
        let active_index = self.source.bindings.original(scope, &file)?;
        // One opener can visit multiple files. Independently prepay every
        // actual file's first terminal error before its SDK/helper prefix;
        // simultaneous failed streams cannot borrow another file's payment.
        let bytes =
            FileErrorPayment::bytes().map_err(|cause| scope.typed_error(cause.into_cause()))?;
        let error_fee = scope.reserve_planning(bytes)?;
        let errors = Arc::new(FileErrorPayment {
            _original_c: scope.payment._original_c.clone(),
            _lease: error_fee,
        });

        scope.retain_planning_request(
            PlanningKind::OpenFuture,
            std::mem::size_of::<std::future::Ready<<FileOpenFuture as Future>::Output>>(),
        )?;
        let factory = FileFactory {
            source: self.source.clone(),
            partition: file.partition_values,
            active_index,
            errors,
        };
        let output = self.source.schema.table_schema().clone();
        // Fixed original-W policy ceiling. The actual SDK controls, helper
        // payload/copy envelope and native file-ID/forwarding/projection
        // requests debit this same ledger before allocation. Native Rows still
        // requires fixed-source/caller qualification and the remaining semantics.
        let batches = funded_task_table_blocking_batch_source(
            output,
            scope.working_bytes,
            scope.planning.clone(),
            scope.input.ranges().reads(),
            factory_callback(factory),
        )?;
        scope.register(batches.drain.clone())?;
        let actual = scope
            .actual
            .upgrade()
            .ok_or_else(|| scope.error("original execution Task ended"))?;
        let output: <FileOpenFuture as Future>::Output = Ok(batches.execute(actual));
        Ok(Box::pin(std::future::ready(output)))
    }
}
struct FileFactory {
    source: Arc<CheckedFileSource>,
    partition: Vec<ScalarValue>,
    active_index: usize,
    errors: Arc<FileErrorPayment>,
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
            .map_err(|cause| scope.typed_error(cause))?;
        let prepared = scope
            .input
            .ranges()
            .prepare_execution(self.active_index, working.clone())
            .map_err(|error| scope.input.ranges().execution_error(error))?;
        // A physical column with either reserved synthetic name cannot be
        // allowed to hide outside the selected projection. Inspect the already
        // checked full descriptor before creating a mask or returning any row.
        if scope.original_dv_input()
            && prepared.schema().columns().iter().any(|column| {
                column.path().parts().len() == 1
                    && (column.name() == "__delta_rs_physical_position"
                        || self
                            .source
                            .schema
                            .table_partition_cols()
                            .iter()
                            .any(|field| field.name() == column.name()))
            })
        {
            return Err(scope.error("physical field collides with checked Delta synthetic column"));
        }
        let dv_mask = if scope.original_dv_input() {
            let bound = prepared.physical_row_allocation_bound().ok_or_else(|| {
                scope.error("checked physical DV allocation bound is inconsistent")
            })?;
            super::dv_source::load(
                &scope.input.fixture._payment.held,
                scope.input.ranges(),
                super::dv_source::FileRows {
                    active_index: self.active_index,
                    allocation_rows: bound,
                },
                &working,
                &checkpoint,
                scope.engine.clone(),
                scope
                    .input
                    .fixture
                    .snapshot
                    .table_configuration()
                    .table_root(),
            )
            .map_err(|cause| scope.dv_error(cause))?
        } else {
            None
        };
        let mut selected = Vec::with_capacity(width.max(1));
        let inspection = &scope.input.fixture._payment.held.session.inspection;
        let mapping = if let Some(mode) = super::mapping_source::mode(inspection) {
            if scope.original_dv_input() {
                return Err(scope.error("DV and mapping intersection requires separate admission"));
            }
            super::mapping_source::prepare(
                &prepared,
                &scope
                    .input
                    .fixture
                    .snapshot
                    .table_configuration()
                    .physical_schema(),
                self.source.schema.file_schema().fields(),
                mode,
                &working,
                &checkpoint,
                &mut selected,
            )
            .map_err(|cause| scope.range_error(cause))?
        } else {
            None
        };
        if mapping.is_none() {
            for field in self.source.schema.file_schema().fields() {
                let found = prepared.schema().columns().iter().position(|column| {
                    column.path().parts().len() == 1 && column.name() == field.name()
                });
                match found {
                    Some(index) => selected.push(index),
                    // An older file may lack a newly introduced nullable field.
                    // Its NULL payload is separately paid from this same W after
                    // real helper rows are known; it cannot supply cardinality.
                    None if scope.input.ranges().allows_missing_nullable(field) => {}
                    None => {
                        return Err(
                            scope.error("non-null Delta field is absent from physical file")
                        );
                    }
                }
            }
        }
        // COUNT or an all-missing nullable projection needs real checked rows.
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
            .reader_flat_owned(&selected, requested.min(256), checkpoint.clone())
            .map_err(|error| scope.input.ranges().execution_error(error))?;
        Ok(Box::new(FileRows {
            rows,
            dv_mask,
            mapping,
            source: self.source.clone(),
            id: id.clone(),
            stopped: false,
            errors: self.errors.clone(),
            _checkpoint: checkpoint,
            _controls: controls,
        }))
    }
}
struct FileRows {
    rows: super::range_reader::HeldRangeBatches,
    dv_mask: Option<Arc<super::dv_source::PaidMask>>,
    mapping: Option<Arc<super::mapping_source::ReadPlan>>,
    source: Arc<CheckedFileSource>,
    id: String,
    stopped: bool,
    errors: Arc<FileErrorPayment>,
    _checkpoint: ScanCheckpoint,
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
                #[cfg(feature = "test-support")]
                if batch.batch().num_rows() != 0
                    && let Some(after) = &scope.after_checked_batch
                {
                    after();
                    if let Err(cause) = (self._checkpoint)() {
                        self.stopped = true;
                        return Some(Err(self.errors.retain(cause)));
                    }
                }
                let ranges = scope.input.ranges();
                let delivery = if let Some(mapping) = &self.mapping {
                    ranges.forward_mapped_file_batch(
                        batch,
                        self.source.schema.table_schema().clone(),
                        &self.id,
                        scope.payment.clone(),
                        mapping.clone(),
                    )
                } else if self.source.schema.virtual_columns().is_empty() {
                    ranges.forward_file_batch(
                        batch,
                        self.source.schema.table_schema().clone(),
                        &self.id,
                        scope.payment.clone(),
                    )
                } else {
                    ranges.forward_dv_file_batch(
                        batch,
                        self.source.schema.table_schema().clone(),
                        &self.id,
                        scope.payment.clone(),
                        self.dv_mask.clone(),
                    )
                };
                delivery
                    .map_err(|cause| scope.range_error(cause))
                    .and_then(|delivery| {
                        scope.register_token(delivery.token)?;
                        Ok(delivery.batch)
                    })
            }
            Some(Err(error)) => Err(self.source.scope.input.ranges().execution_error(error)),
            None => {
                assert!(self.rows.is_complete(), "actual checked physical EOF");
                self.stopped = true;
                if let Some(mask) = &self.dv_mask
                    && let Err(cause) = mask.validate_complete(self.rows.actual_rows())
                {
                    return Some(Err(self.errors.retain(
                        self.source
                            .scope
                            .dv_error(super::dv_source::Error::Profile(cause)),
                    )));
                }
                return None;
            }
        };
        if result.is_err() {
            self.stopped = true;
        }
        Some(result.map_err(|cause| self.errors.retain(cause)))
    }
}

fn factory_callback(
    factory: FileFactory,
) -> impl Fn(usize, ScanCheckpoint, QueryWorkingOwner, &Arc<TaskContext>) -> Result<BlockingBatches>
+ Send
+ Sync {
    move |requested, checkpoint, working, actual| {
        factory
            .batches(requested, checkpoint, working, actual)
            .map_err(|cause| factory.errors.retain(cause))
    }
}

#[cfg(test)]
mod value_payment_tests {
    use super::*;
    #[test]
    fn batch_token_slots_include_each_row_group_tail_and_refuse_overflow() {
        // Four genuine row-group lengths can need seven batches of size4;
        // ceil(total_rows/4) alone incorrectly reserves only four slots.
        let group_rows = [1usize, 1, 1, 13];
        let batches: usize = group_rows.into_iter().map(|rows| rows.div_ceil(4)).sum();
        assert_eq!(batches, 7);
        assert!(batch_token_slots(16, 4, 4).unwrap() / MAX_HANDOFFS >= batches);
        assert_eq!(batch_token_slots(0, 3, 4).unwrap(), 3 * MAX_HANDOFFS);
        assert_eq!(
            batch_token_slots(16, 4, 0),
            Err(native_layout::NativeLayoutError::Profile)
        );
        assert_eq!(
            batch_token_slots(usize::MAX, 1, 1),
            Err(native_layout::NativeLayoutError::Arithmetic)
        );
    }

    #[test]
    fn borrowed_member_checks_match_old_url_key_geometry_for_admitted_paths() {
        // Oracle setup is caller-paid. The tested checks only borrow original
        // C geometry; these tests grant no captured source or row permission.
        for root in ["/", "/tmp/plain", "/tmp/Table space 列 %2F#?"] {
            let geometry = super::super::original_input::canonical_root_url(root).unwrap();
            for (raw, encoded) in [
                ("part.parquet", "part.parquet"),
                ("sub/part 列.parquet", "sub/part%20%E5%88%97.parquet"),
            ] {
                let url = geometry.get_url().join(encoded).unwrap();
                let key = Path::from_url_path(url.path()).unwrap();
                assert!(encoded_member_matches(geometry.get_url(), encoded, &url));
                assert!(raw_member_matches(std::path::Path::new(root), raw, &key));
                let other = geometry.get_url().join("other.parquet").unwrap();
                assert!(!encoded_member_matches(geometry.get_url(), encoded, &other));
                assert!(!raw_member_matches(
                    std::path::Path::new(root),
                    "other.parquet",
                    &key
                ));
            }
        }
        assert!(!raw_member_matches(
            std::path::Path::new("/tmp/a"),
            "part.parquet",
            &Path::parse("tmp/ab/part.parquet").unwrap()
        ));
        assert!(!encoded_member_matches(
            &Url::parse("file:///tmp/a/").unwrap(),
            "part.parquet",
            &Url::parse("file:///tmp/ab/part.parquet").unwrap()
        ));
    }

    #[test]
    fn metadata_debits_survive_source_holder_until_result_tokens_last_drop() {
        // Owner mechanics only: caller-paid empty schema and a normal test
        // Task do not stand in for admitted native C/P/W or a Host identity.
        let schema = Arc::new(deltalake_core::arrow::datatypes::Schema::empty());
        let task = TaskContext::default();
        // Caller-paid Shared fixture. This test only checks identity forwarding;
        // it never classifies an arbitrary Shared error as an SDK stop.
        let original_shared = Arc::new(DataFusionError::Execution(
            "caller-paid shared cause".into(),
        ));
        let metadata_bytes = 4096;
        let constructor_bytes =
            native_layout::arc_bytes::<super::super::ConstructorValuePayment>().unwrap();
        let native_bytes = native_layout::arc_bytes::<PlanningPayment>().unwrap()
            + std::alloc::Layout::array::<PlanningLease>(PlanningKind::CAPACITY)
                .unwrap()
                .size()
            + 64; // selected Rust1.98.1 macOS std Mutex OnceBox
        let token_bytes = native_layout::arc_bytes::<SchemaResultOwner>().unwrap();
        let planning = QueryPlanningOwner::admit(
            &task,
            QueryPlanningOwner::control_bytes().unwrap()
                + constructor_bytes
                + native_bytes
                + first_error_control_bytes().unwrap()
                + token_bytes
                + metadata_bytes,
        )
        .unwrap();
        let constructor = planning.reserve(constructor_bytes).unwrap();
        let constructor = Arc::new(super::super::ConstructorValuePayment {
            _constructor: constructor,
            planning: planning.clone(),
        });
        let native = planning.reserve(native_bytes).unwrap();
        let payment = Arc::new(PlanningPayment {
            requests: Mutex::new(PlanningRequests {
                counts: [0; PlanningKind::COUNT],
                values: Vec::with_capacity(PlanningKind::CAPACITY),
            }),
            _original_c: constructor,
            _session_id: planning.reserve(0).unwrap(),
            _first_error: planning
                .reserve(first_error_control_bytes().unwrap())
                .unwrap(),
            _lease: native,
        });
        let metadata = planning.reserve(metadata_bytes).unwrap();
        payment.requests.lock().unwrap().values.push(metadata);
        let control = planning.reserve(token_bytes).unwrap();
        let result = Arc::new(SchemaResultOwner {
            _schema: schema,
            _payment: payment.clone(),
            _control: control,
        });
        let alias = result.clone();
        assert!(
            planning.reserve(1).is_err(),
            "all original P is already subdivided"
        );
        let first = std::sync::OnceLock::new();
        let native_error = payment.typed_error(
            &first,
            NativeFailureCause::Funding(
                prisena_plugin_sdk::query_funding::FundingError::ControlStorage,
            ),
        );
        let error_alias = payment.typed_error(
            &first,
            NativeFailureCause::Funding(
                prisena_plugin_sdk::query_funding::FundingError::ControlStorage,
            ),
        );
        match (&native_error, &error_alias) {
            (DataFusionError::Shared(a), DataFusionError::Shared(b)) => assert!(Arc::ptr_eq(a, b)),
            _ => panic!("same original first-error identity required"),
        }
        assert_eq!(
            source_developer_detail(&native_error),
            Some("The original Delta source allowance refused the request"),
        );
        let forwarded = payment.range_error(
            &first,
            super::super::range_reader::RangeError::Checkpoint(DataFusionError::Shared(
                original_shared.clone(),
            )),
        );
        match &forwarded {
            DataFusionError::Shared(held) => assert!(Arc::ptr_eq(held, &original_shared)),
            _ => panic!("the original Shared identity cannot be wrapped"),
        }
        drop(forwarded);
        let mut cause: &(dyn std::error::Error + 'static) = &native_error;
        loop {
            if cause
                .downcast_ref::<prisena_plugin_sdk::query_funding::FundingError>()
                .is_some()
            {
                break;
            }
            cause = cause
                .source()
                .expect("original typed funding cause remains in chain");
        }
        assert!(planning.reserve(metadata_bytes).is_err());
        // This local represents the source's hold. No source object is in the
        // token; only the immutable schema and original debits remain.
        drop(payment);
        drop(first);
        assert!(planning.reserve(metadata_bytes).is_err());
        drop(result);
        assert!(planning.reserve(metadata_bytes).is_err());
        drop(alias);
        assert!(planning.reserve(metadata_bytes).is_err());
        drop(native_error);
        assert!(planning.reserve(metadata_bytes).is_err());
        drop(error_alias);
        drop(planning.reserve(metadata_bytes).unwrap());
        drop(planning);
        assert_eq!(task.memory_pool().reserved(), 0);
    }
    #[test]
    fn file_error_quote_stays_static_and_preserves_the_callers_typed_cause() {
        use super::super::query_validation::tests::{Requests, observed};
        let (quote, requests) = observed(FileErrorPayment::bytes);
        assert!(quote.unwrap() > 0);
        assert_eq!(requests, Requests::default());
        let cause = FileErrorQuoteError::RangeControl("range control arithmetic").into_cause();
        assert!(matches!(
            cause,
            NativeFailureCause::Range(super::super::range_reader::RangeError::Invalid(
                "range control arithmetic"
            ))
        ));
        let cause =
            FileErrorQuoteError::Layout(native_layout::NativeLayoutError::Arithmetic).into_cause();
        assert!(matches!(
            cause,
            NativeFailureCause::Layout(native_layout::NativeLayoutError::Arithmetic)
        ));
    }

    #[test]
    fn source_detail_selects_a_fixed_reason_from_bounded_engine_wrappers() {
        let budget = || DataFusionError::ResourcesExhausted("synthetic engine values".into());
        let wrapped = DataFusionError::Context("synthetic wrapper text".into(), Box::new(budget()));
        assert_eq!(
            source_developer_detail(&wrapped),
            Some("Managed resources refused the Delta operation"),
        );

        let opaque =
            DataFusionError::External(Box::new(std::io::Error::other("synthetic provider text")));
        assert_eq!(source_developer_detail(&opaque), None);

        let mut nested = budget();
        for _ in 0..16 {
            nested = DataFusionError::Context("synthetic wrapper text".into(), Box::new(nested));
        }
        assert_eq!(source_developer_detail(&nested), None);
    }

    #[test]
    fn native_owning_error_enums_keep_small_result_controls() {
        // The owned kernel cause remains in its paid Box, not inline in every
        // successful range/DV Result. Clippy and this test use actual Layout.
        assert!(std::alloc::Layout::new::<super::super::range_reader::RangeError>().size() < 128);
        assert!(std::alloc::Layout::new::<super::super::dv_source::Error>().size() < 128);
        assert!(std::alloc::Layout::new::<NativeFailureCause>().size() < 128);
    }
}
