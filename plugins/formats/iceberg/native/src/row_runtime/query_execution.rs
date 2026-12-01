//! Current-Query integration in the original official DataSourceExec.
//!
//! The ordinary activation candidate reuses this same constructor with its
//! bound original source/P and actual SDK Fn4 Task/W. Unsupported transform/
//! delete families still refuse at their checked boundary; source/native
//! qualification remains required before adoption.
use std::alloc::Layout;
use std::fmt;
use std::future::Future;
use std::num::NonZeroUsize;
use std::pin::Pin;
use std::sync::atomic::AtomicU8;
use std::sync::{Arc, Mutex, Weak};
use std::task::{Context, Poll};

use arrow_schema::{Field, Schema, SchemaRef};
use datafusion::catalog::{Session, TableProvider};
use datafusion::common::config::ConfigOptions;
use datafusion::datasource::TableType;
use datafusion::error::{DataFusionError, Result};
use datafusion::execution::runtime_env::RuntimeEnv;
use datafusion::execution::{SendableRecordBatchStream, TaskContext};
use datafusion::logical_expr::{Expr, TableProviderFilterPushDown};
use datafusion::physical_plan::metrics::{ExecutionPlanMetricsSet, Metric};
use iceberg::scan::ScanMetadataReader;
use iceberg_datafusion::read::{
    IcebergDataSource, LazyFileScanTaskProvider, QueryScanStream, QueryScanStreamFactory,
};
use prisena_format_worker_runtime::AdapterFailure;
use prisena_plugin_sdk::adapter::{GuardFuture, QueryTableGuard, RetainedValueOwner};
use prisena_plugin_sdk::blocking_source::{
    ScanCheckpoint, funded_task_table_blocking_batch_source,
};
use prisena_plugin_sdk::query_funding::{FundingError, PlanningLease, QueryWorkingOwner};

use super::bootstrap::{PaidProvider, PreparedScanError};
use super::inline_read::ReadyReadError;
use super::planning_quote::PaidPlanError;
use super::ranges::{QuerySource, RangeError, WeakCheckpoint};
use super::scan_future::{ScanFailureSlot, ScanFuture, paid_scan_future};
use super::schema_escrow::{QuerySchemas, RegisteredExpected};
use crate::official_quote::layout_math as m;

const FUNDING: [FundingError; 6] = [
    FundingError::ResourceContext,
    FundingError::Capacity,
    FundingError::Arithmetic,
    FundingError::Accounting,
    FundingError::ControlStorage,
    FundingError::Platform,
];
fn funding_index(cause: FundingError) -> usize {
    match cause {
        FundingError::ResourceContext => 0,
        FundingError::Capacity => 1,
        FundingError::Arithmetic => 2,
        FundingError::Accounting => 3,
        FundingError::ControlStorage => 4,
        FundingError::Platform => 5,
    }
}
fn overflow(_: m::Overflow) -> RangeError {
    RangeError::Funding(FundingError::Arithmetic)
}
fn final_validation_detail(error: &RangeError) -> &'static str {
    use prisena_plugin_sdk::local_table::query_reads::TableReadRefusal;
    let RangeError::Source(read) = error else {
        return "The final Iceberg source verification failed";
    };
    match read.refusal() {
        Some(TableReadRefusal::Closed) => {
            "The Iceberg source stopped accepting the final verification claim"
        }
        Some(TableReadRefusal::Accounting) => {
            "The Iceberg source could not account for completed reads"
        }
        Some(TableReadRefusal::VerificationBusy) => {
            "Another verification is already using the held Iceberg input"
        }
        Some(TableReadRefusal::Funding(_)) => {
            "The original funding refused final Iceberg source verification"
        }
        _ => "The final Iceberg source verification failed",
    }
}
struct Controls {
    _payment: PlanningLease,
}
struct StaticFailure {
    reason: &'static str,
    _controls: Arc<Controls>,
}
impl fmt::Debug for StaticFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.reason)
    }
}
impl fmt::Display for StaticFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.reason)
    }
}
impl std::error::Error for StaticFailure {}

struct Common {
    provider: PaidProvider,
    schemas: QuerySchemas,
    source: QuerySource,
    runtime: Weak<RuntimeEnv>,
    options: Weak<ConfigOptions>,
    funding: [Arc<DataFusionError>; 6],
    profile: Arc<DataFusionError>,
    origin: Arc<DataFusionError>,
    first_scan_funding: ScanFailureSlot,
    working_bytes: usize,
    #[cfg(feature = "test-support")]
    projected_probe: std::sync::OnceLock<super::inline_read::ProjectedBatchProbe>,
    _controls: Arc<Controls>,
}
impl Common {
    fn funding(&self, cause: FundingError) -> DataFusionError {
        self.first_scan_funding.record(cause);
        DataFusionError::Shared(self.funding[funding_index(cause)].clone())
    }
    fn profile(&self) -> DataFusionError {
        DataFusionError::Shared(self.profile.clone())
    }
    fn origin(&self) -> DataFusionError {
        DataFusionError::Shared(self.origin.clone())
    }
    fn session(&self, session: &dyn Session) -> Result<()> {
        if !Weak::ptr_eq(&self.runtime, &Arc::downgrade(session.runtime_env()))
            || !std::ptr::eq(self.options.as_ptr(), session.config_options())
        {
            return Err(self.origin());
        }
        self.source.check_job().map_err(|_| self.origin())
    }
    fn source_failure(&self) -> Option<AdapterFailure> {
        if let Some(first) = self.source.reads().first_failure() {
            if let Some(original) = first.adapter_failure() {
                return Some(original.clone());
            }
            if first.refusal()
                == Some(
                    prisena_plugin_sdk::local_table::query_reads::TableReadRefusal::SourceChanged,
                )
            {
                return Some(
                    AdapterFailure::new("sourceChanged", "iceberg-query")
                        .with_static_developer_detail(
                            "A held Iceberg member ended before its captured extent",
                        ),
                );
            }
        }
        if self.first_scan_funding.first().is_some() {
            return Some(AdapterFailure::new(
                "queryMemoryExhausted",
                "iceberg-scan-return",
            ));
        }
        None
    }
}

/// Pure immutable original debit only. It may outlive the active source inside
/// the result schema escrow and has no Job/source/Task/provider/plan/runtime.
/// Its raw SourceBuilder Schema/Fields allocations are paid BEFORE that body.
pub(super) struct ScanPayment {
    _payment: PlanningLease,
}
struct ScanFactory {
    common: Arc<Common>,
    payment: Arc<ScanPayment>,
}
struct PerScan {
    expected: RegisteredExpected,
    common: Arc<Common>,
    metrics: ExecutionPlanMetricsSet,
    _payment: Arc<ScanPayment>,
}
impl fmt::Debug for ScanFactory {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ActualQueryScanFactory")
    }
}
impl fmt::Debug for PerScan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ActualQueryScan")
    }
}

// Complete locked source fields, not a private-layout mirror or an assumed
// equal tuple. datafusion-physical-expr-common 56.0.0 metrics/mod.rs:529-532
// holds Arc<parking_lot::Mutex<Registry>>; snapshot.rs:13-29 Registry is
// Vec<Arc<Metric>> plus PartitionIndex {usize, std HashMap<usize, Vec<usize>>},
// all empty at Default, so only the Arc allocates. parking_lot 0.13.0 RawMutex
// has only AtomicU8; lock_api 0.5.0 Mutex has that raw lock and
// UnsafeCell<Registry>. Round every field to the maximum alignment to cover any
// Rust field order. No native pthread/Moka constructor.
fn empty_metrics_storage() -> std::result::Result<usize, m::Overflow> {
    let fields = [
        Layout::new::<Vec<Arc<Metric>>>(),
        Layout::new::<usize>(),
        Layout::new::<std::collections::HashMap<usize, Vec<usize>>>(),
        Layout::new::<AtomicU8>(),
    ];
    let align = fields.iter().map(Layout::align).max().ok_or(m::Overflow)?;
    let size = fields
        .iter()
        .try_fold(0, |n, field| m::add(n, m::align(field.size(), align)?))?;
    m::arc(Layout::from_size_align(size, align).map_err(|_| m::Overflow)?)
}
/// The official scan's planning-time TableScan stays in the quoted family:
/// TableScanBuilder::build would parse a default name mapping (scan/mod.rs
/// 406-411) and resolve reserved metadata names (scan/mod.rs 89-93), which the
/// native planner refuses at open anyway; every FileIO clone copies an empty
/// zero-capacity StorageConfig without allocating.
fn official_scan_profile(
    official: &iceberg_datafusion::IcebergStaticTableProvider,
    projection: Option<&[usize]>,
) -> bool {
    let base = official.schema_ref();
    let table = official.table();
    let mut names = base
        .fields()
        .iter()
        .enumerate()
        .filter(|(index, _)| projection.is_none_or(|indices| indices.contains(index)));
    base.metadata().is_empty()
        && projection.is_none_or(|p| p.iter().all(|&i| i < base.fields().len()))
        && !table
            .metadata()
            .properties()
            .contains_key("schema.name-mapping.default")
        && table.file_io().config().props().capacity() == 0
        && names.all(|(_, field)| !field.name().starts_with('_'))
}
/// Only this exact static provider's NEW source storage and native controls.
/// Generic DataFusion operator/optimizer/task bookkeeping belongs to the
/// existing shared engine contract; this does not subtract source payloads.
///
/// datafusion-iceberg scan_now_with_stream_factory (static_table_provider.rs
/// 174-203) builds the projected schema, lazy discovery
/// (LazyFileScanTaskProvider::try_new, lazy.rs 123-148) with its official
/// TableScan, the source's reader and the source itself, with no TaskContext.
fn scan_bytes(
    official: &iceberg_datafusion::IcebergStaticTableProvider,
    projection: Option<&[usize]>,
) -> Result<usize> {
    fn exhausted<T>(_: T) -> DataFusionError {
        // Called only after the already-paid static refusal has been selected.
        DataFusionError::ResourcesExhausted(String::new())
    }
    if !official_scan_profile(official, projection) {
        return Err(exhausted(()));
    }
    let base = official.schema_ref();
    let metadata = official.table().metadata();
    let mut count = 0usize;
    let mut name_bytes = 0usize;
    let mut select_bytes = 0usize;
    let mut each = |name: &str| -> Result<()> {
        count += 1;
        name_bytes = m::add(name_bytes, name.len()).map_err(exhausted)?;
        // select() takes &String items: alloc 1.98.1 string.rs 2931-2946 has no
        // &String specialization, so to_string pushes into String::new() and
        // RawVec rounds the first growth up to 8 bytes.
        select_bytes = m::add(select_bytes, name.len().max(8)).map_err(exhausted)?;
        Ok(())
    };
    match projection {
        Some(indices) => indices
            .iter()
            .try_for_each(|&index| each(base.field(index).name()))?,
        None => base
            .fields()
            .iter()
            .try_for_each(|field| each(field.name()))?,
    }
    let layouts = iceberg::scan::checked_inline_planning_layouts();
    let named = |name: &str| {
        layouts
            .iter()
            .find(|layout| layout.name == name)
            .map(|layout| layout.layout)
            .ok_or_else(|| exhausted(()))
    };
    let reader = iceberg::arrow::checked_reader_layouts();
    let mut n = m::sum(&[
        m::arc(Layout::new::<ScanPayment>()).map_err(exhausted)?,
        m::arc(Layout::new::<ScanFactory>()).map_err(exhausted)?,
        m::arc(Layout::new::<PerScan>()).map_err(exhausted)?,
        // One empty set for PerScan and one for IcebergDataSource (scan.rs 253).
        m::mul(2, empty_metrics_storage().map_err(exhausted)?).map_err(exhausted)?,
        m::arc(Layout::new::<IcebergDataSource>()).map_err(exhausted)?,
        m::arc(Layout::new::<LazyFileScanTaskProvider>()).map_err(exhausted)?,
        m::arc(Layout::new::<iceberg::scan::TableScan>()).map_err(exhausted)?,
        // ArrowReaderBuilder::build (reader/mod.rs 105-128): one ScanMetrics
        // counter and one empty DeleteFilter state; concurrency is set, so no
        // host probe. All maps start with zero capacity.
        m::arc(reader.counter()).map_err(exhausted)?,
        m::arc(reader.filter_state()).map_err(exhausted)?,
        // Table clone: this private fully-populated bootstrap constructor uses
        // NamespaceIdent(["prisena"]), name "data", no metadata_location, and
        // empty zero-capacity FileIO StorageConfig. Other Table histories are
        // not supplied by PaidProvider. Immutable Arc clones allocate nothing.
        Layout::new::<String>().size(),
        b"prisena".len(),
        b"data".len(),
        // Lazy discovery's exact name copies, then TableScanBuilder::select's.
        m::vector(count, Layout::new::<String>()).map_err(exhausted)?,
        name_bytes,
        m::vector(count, Layout::new::<String>()).map_err(exhausted)?,
        select_bytes,
    ])
    .map_err(exhausted)?;
    if official.snapshot_id().is_some() {
        // scan/mod.rs 352-354 formats the not-found message eagerly: core 1.98.1
        // fmt/mod.rs 754-805 pre-doubles the literal pieces and the widest i64
        // still fits in that capacity.
        n = m::add(
            n,
            m::mul(2, "Snapshot with id ".len() + " not found".len()).map_err(exhausted)?,
        )
        .map_err(exhausted)?;
    }
    if official.snapshot_id().is_some() || metadata.current_snapshot().is_some() {
        // PlanContext (scan/mod.rs 397-441) over already-warmed schema caches:
        // field ids, three empty planning caches and the sort-order map.
        n = m::sum(&[
            n,
            m::vector(count, Layout::new::<i32>()).map_err(exhausted)?,
            m::arc(Layout::new::<Vec<i32>>()).map_err(exhausted)?,
            m::arc(named("InlinePartitionFilterCache")?).map_err(exhausted)?,
            m::arc(named("InlineManifestEvaluatorCache")?).map_err(exhausted)?,
            m::arc(named("InlineExpressionEvaluatorCache")?).map_err(exhausted)?,
            m::arc(Layout::new::<
                std::collections::HashMap<i64, iceberg::spec::SortOrderRef>,
            >())
            .map_err(exhausted)?,
            m::hash(
                metadata.sort_orders_iter().len(),
                Layout::new::<(i64, iceberg::spec::SortOrderRef)>(),
            )
            .map_err(exhausted)?,
        ])
        .map_err(exhausted)?;
    }
    if projection.is_some() {
        n = m::sum(&[
            n,
            m::arc(Layout::new::<Schema>()).map_err(exhausted)?,
            m::vector(count, Layout::new::<Arc<Field>>()).map_err(exhausted)?,
            m::arc(Layout::array::<Arc<Field>>(count).map_err(exhausted)?).map_err(exhausted)?,
        ])
        .map_err(exhausted)?;
    }
    Ok(n)
}
impl QueryScanStreamFactory for ScanFactory {
    fn for_scan(&self) -> Result<Arc<dyn QueryScanStream>> {
        // This constructor is deliberately not callable without the ACTUAL
        // SourceBuilder Schema Arc. Never recreate an equal substitute schema.
        Err(self.common.origin())
    }
    fn for_scan_schema(&self, schema: &SchemaRef) -> Result<Arc<dyn QueryScanStream>> {
        let expected = self
            .common
            .schemas
            .actual_scan(&self.common.provider, schema.clone(), self.payment.clone())
            .map_err(|_| self.common.profile())?;
        Ok(Arc::new(PerScan {
            expected,
            common: self.common.clone(),
            // Distinct empty real set per scan. No output/byte metric is
            // fabricated. Actual checked ScanMetrics remain with the iterator;
            // future metric bridges must publish only real work and prior fee.
            metrics: ExecutionPlanMetricsSet::new(),
            _payment: self.payment.clone(),
        }))
    }
}

struct OpenWrappersPayment {
    _schema: Arc<super::expected_schema::ProjectedSchemaOwner>,
    _payment: PlanningLease,
}
struct OpenContext {
    projection: Vec<String>,
    expected: RegisteredExpected,
    common: Arc<Common>,
    _payment: PlanningLease,
}
#[derive(Debug)]
enum OpenCause {
    Source(RangeError),
    Scan(PreparedScanError),
    Plan(PaidPlanError),
    Read(ReadyReadError),
}
struct OpenFailure {
    cause: OpenCause,
    _context: Arc<OpenContext>,
    _payment: PlanningLease,
}
impl fmt::Debug for OpenFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.cause.fmt(f)
    }
}
impl fmt::Display for OpenFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.cause {
            OpenCause::Source(e) => e.fmt(f),
            OpenCause::Scan(e) => e.fmt(f),
            OpenCause::Plan(e) => e.fmt(f),
            OpenCause::Read(e) => e.fmt(f),
        }
    }
}
impl std::error::Error for OpenFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(open_cause(&self.cause))
    }
}
fn open_cause(cause: &OpenCause) -> &(dyn std::error::Error + 'static) {
    match cause {
        OpenCause::Source(e) => e,
        OpenCause::Scan(e) => e,
        OpenCause::Plan(e) => e,
        OpenCause::Read(e) => e,
    }
}
fn own_open(
    cause: OpenCause,
    context: &Arc<OpenContext>,
    payment: PlanningLease,
    checkpoint: &WeakCheckpoint,
) -> DataFusionError {
    if let Some(original) = context
        .common
        .source
        .cooperative_error(checkpoint, open_cause(&cause))
    {
        drop(cause);
        return original;
    }
    DataFusionError::External(Box::new(OpenFailure {
        cause,
        _context: context.clone(),
        _payment: payment,
    }))
}
impl QueryScanStream for PerScan {
    fn metrics(&self) -> ExecutionPlanMetricsSet {
        self.metrics.clone()
    }
    fn before_open_wrappers(
        &self,
        limited: Layout,
        adapter: Layout,
    ) -> Result<Option<Arc<dyn std::any::Any + Send + Sync>>> {
        let q = m::sum(&[
            limited.size(),
            adapter.size(),
            m::arc(Layout::new::<OpenWrappersPayment>())
                .map_err(|_| self.common.funding(FundingError::Arithmetic))?,
        ])
        .map_err(|_| self.common.funding(FundingError::Arithmetic))?;
        let payment = self
            .common
            .source
            .planning()
            .reserve(q)
            .map_err(|e| self.common.funding(e))?;
        Ok(Some(Arc::new(OpenWrappersPayment {
            _schema: self.expected.result_owner().clone(),
            _payment: payment,
        })))
    }
    fn open(
        &self,
        source: &IcebergDataSource,
        partition: usize,
        task: Arc<TaskContext>,
        _metrics: &ExecutionPlanMetricsSet,
        metadata: Option<Arc<dyn ScanMetadataReader>>,
    ) -> Result<SendableRecordBatchStream> {
        // The opt-in scan keeps its table, snapshot, projection and predicate
        // in lazy discovery; any other task provider is not this scan.
        let discovery: &dyn std::any::Any = source.file_scan_task_provider();
        let Some(discovery) = discovery.downcast_ref::<LazyFileScanTaskProvider>() else {
            return Err(self.common.origin());
        };
        if partition != 0
            || metadata.is_some()
            || discovery.predicate().is_some()
            || !Arc::ptr_eq(&source.schema(), self.expected.schema())
            || !Arc::ptr_eq(&discovery.schema(), self.expected.schema())
            || !self.common.provider.payment().owns_table(discovery.table())
            || discovery.snapshot_id() != self.common.provider.official().snapshot_id()
            || discovery.projection().len() != self.expected.schema().fields().len()
            || discovery
                .projection()
                .iter()
                .zip(self.expected.schema().fields())
                .any(|(name, field)| name != field.name())
        {
            return Err(self.common.origin());
        }
        self.common
            .source
            .validate_task(&task)
            .map_err(|_| self.common.origin())?;
        let q = m::sum(&[
            m::arc(Layout::new::<OpenContext>())
                .map_err(|_| self.common.funding(FundingError::Arithmetic))?,
            m::mul(discovery.projection().len(), Layout::new::<String>().size())
                .map_err(|_| self.common.funding(FundingError::Arithmetic))?,
        ])
        .map_err(|_| self.common.funding(FundingError::Arithmetic))?;
        let q = discovery
            .projection()
            .iter()
            .try_fold(q, |n, s| m::add(n, s.len()))
            .map_err(|_| self.common.funding(FundingError::Arithmetic))?;
        let payment = self
            .common
            .source
            .planning()
            .reserve(q)
            .map_err(|e| self.common.funding(e))?;
        let context = Arc::new(OpenContext {
            projection: discovery.projection().to_vec(),
            expected: self.expected.clone(),
            common: self.common.clone(),
            _payment: payment,
        });
        let factory_context = context.clone();
        let factory = move |rows: usize,
                            checkpoint: ScanCheckpoint,
                            working: QueryWorkingOwner,
                            actual: &Arc<TaskContext>| {
            let common = &factory_context.common;
            let payment = common
                .source
                .planning()
                .reserve(Layout::new::<OpenFailure>().size())
                .map_err(|e| common.funding(e))?;
            let weak = Arc::downgrade(&checkpoint);
            let execution = match common.source.execution(actual, working, checkpoint) {
                Ok(value) => value,
                Err(cause) => {
                    return Err(own_open(
                        OpenCause::Source(cause),
                        &factory_context,
                        payment,
                        &weak,
                    ));
                }
            };
            // One owned first-failure shell moves through this actual stage
            // sequence. It is never a reusable numeric constructor credit.
            let scan = match common
                .provider
                .prepare_scan(Some(&factory_context.projection), NonZeroUsize::MIN)
            {
                Ok(v) => v,
                Err(e) => {
                    return Err(own_open(
                        OpenCause::Scan(e),
                        &factory_context,
                        payment,
                        &weak,
                    ));
                }
            };
            let planned = match scan.plan(execution) {
                Ok(v) => v,
                Err(e) => {
                    return Err(own_open(
                        OpenCause::Plan(e),
                        &factory_context,
                        payment,
                        &weak,
                    ));
                }
            };
            #[cfg(feature = "test-support")]
            let read = match common.projected_probe.get() {
                Some(probe) => planned.probe_projected_batches(
                    factory_context.expected.clone(),
                    rows,
                    probe.clone(),
                ),
                None => planned.into_ready_batches(factory_context.expected.clone(), rows),
            };
            #[cfg(not(feature = "test-support"))]
            let read = planned.into_ready_batches(factory_context.expected.clone(), rows);
            match read {
                Ok(v) => Ok(v.batches),
                Err(e) => Err(own_open(
                    OpenCause::Read(e),
                    &factory_context,
                    payment,
                    &weak,
                )),
            }
        };
        // Declaration is native source P; SDK quotes it before its own Arc and
        // each execute reserves W from THIS actual Task before invoking Fn4.
        let funded = funded_task_table_blocking_batch_source(
            self.expected.schema().clone(),
            self.common.working_bytes,
            self.common.source.planning(),
            self.common.source.reads(),
            factory,
        )?;
        Ok(funded.execute(task))
    }
}

struct CheckedProvider {
    common: Arc<Common>,
}
impl fmt::Debug for CheckedProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("OriginalIcebergQueryProvider")
    }
}
impl TableProvider for CheckedProvider {
    fn schema(&self) -> SchemaRef {
        self.common.provider.schema().clone()
    }
    fn table_type(&self) -> TableType {
        TableType::Base
    }
    fn supports_filters_pushdown(
        &self,
        filters: &[&Expr],
    ) -> Result<Vec<TableProviderFilterPushDown>> {
        // This returned decision Vec is generic DF planning bookkeeping. Every
        // actual filter remains a residual; no pushed predicate is accepted.
        Ok(vec![
            TableProviderFilterPushDown::Unsupported;
            filters.len()
        ])
    }
    fn scan<'a, 'b, 'c, 'd, 'async_trait>(
        &'a self,
        session: &'b dyn Session,
        projection: Option<&'c [usize]>,
        filters: &'d [Expr],
        limit: Option<usize>,
    ) -> ScanFuture<'async_trait>
    where
        'a: 'async_trait,
        'b: 'async_trait,
        'c: 'async_trait,
        'd: 'async_trait,
        Self: 'async_trait,
    {
        paid_scan_future(
            &self.common.source.planning(),
            &self.common.first_scan_funding,
            || {
                self.common.session(session)?;
                if !filters.is_empty()
                    || !official_scan_profile(self.common.provider.official(), projection)
                {
                    return Err(self.common.profile());
                }
                let bytes = scan_bytes(self.common.provider.official(), projection)?;
                let payment = self
                    .common
                    .source
                    .planning()
                    .reserve(bytes)
                    .map_err(|e| self.common.funding(e))?;
                let payment = Arc::new(ScanPayment { _payment: payment });
                let factory = Arc::new(ScanFactory {
                    common: self.common.clone(),
                    payment,
                });
                self.common
                    .provider
                    .official()
                    .scan_now_with_stream_factory(
                        session,
                        projection,
                        filters,
                        limit,
                        Some(factory),
                    )
            },
        )
    }
}

/// Active Query binding. Result-owner is a separate pre-existing pure schema/P
/// escrow; it never extends this source, provider, Task or runtime lifetime.
pub struct CheckedQuery {
    provider: Arc<CheckedProvider>,
    common: Arc<Common>,
    // This private guard has exactly one Worker final-validation call. It is
    // prepared BEFORE running SQL, including its actual Box and cold mutex.
    validation: Mutex<Option<GuardFuture<'static>>>,
    // Drop validation/mutex before their fixed native container debit.
    _controls: Arc<Controls>,
}
impl CheckedQuery {
    /// Call only after QuerySource::new_ordinary and PaidProvider::new_ordinary
    /// validated the actual witness/source. No account or source is created.
    pub fn new(
        source: &QuerySource,
        provider: PaidProvider,
        actual: &Arc<TaskContext>,
        working_bytes: usize,
    ) -> std::result::Result<Self, RangeError> {
        source.check_job()?;
        source.validate_task(actual)?;
        if !provider.payment().matches(source) {
            return Err(RangeError::Refused("Different ordinary provider source"));
        }
        let q = m::sum(&[
            m::arc(Layout::new::<Controls>()).map_err(overflow)?,
            m::arc(Layout::new::<Common>()).map_err(overflow)?,
            m::arc(Layout::new::<CheckedProvider>()).map_err(overflow)?,
            m::arc(Layout::new::<CheckedGuard>()).map_err(overflow)?,
            // Rust1.98.1 Darwin std::Mutex pthread OnceBox, exact existing
            // checked source cohort (same source as SchemaEscrow's mutex).
            64,
            m::mul(
                8,
                m::add(
                    m::arc(Layout::new::<DataFusionError>()).map_err(overflow)?,
                    Layout::new::<StaticFailure>().size(),
                )
                .map_err(overflow)?,
            )
            .map_err(overflow)?,
        ])
        .map_err(overflow)?;
        let payment = source.planning().reserve(q)?;
        let controls = Arc::new(Controls { _payment: payment });
        let reasons = [
            "Original Query funding ResourceContext",
            "Original Query funding Capacity",
            "Original Query funding Arithmetic",
            "Original Query funding Accounting",
            "Original Query funding ControlStorage",
            "Original Query funding Platform",
        ];
        let funding = std::array::from_fn(|i| {
            let _ = FUNDING[i];
            Arc::new(DataFusionError::External(Box::new(StaticFailure {
                reason: reasons[i],
                _controls: controls.clone(),
            })))
        });
        let profile = Arc::new(DataFusionError::External(Box::new(StaticFailure {
            reason: "Source-qualified checked Iceberg profile required",
            _controls: controls.clone(),
        })));
        let origin = Arc::new(DataFusionError::External(Box::new(StaticFailure {
            reason: "Different original Query scan source or execution",
            _controls: controls.clone(),
        })));
        let schemas = QuerySchemas::new(source)?;
        // LIMIT 0 and optimized-away scans can still expose bootstrap Field
        // aliases. Retain the base pure schema/P even before the first scan.
        schemas
            .expected(&provider, None)
            .map_err(|_| RangeError::Refused("Original base schema escrow refused"))?;
        let common = Arc::new(Common {
            provider,
            schemas,
            source: source.clone(),
            runtime: Arc::downgrade(&actual.runtime_env()),
            options: Arc::downgrade(actual.session_config().options()),
            funding,
            profile,
            origin,
            first_scan_funding: ScanFailureSlot::new(),
            working_bytes,
            #[cfg(feature = "test-support")]
            projected_probe: std::sync::OnceLock::new(),
            _controls: controls,
        });
        let future_common = common.clone();
        let validation = prepaid_validation(&source.planning(), async move {
            future_common
                .source
                .finish()
                .await
                .map(|_| ())
                .map_err(|cause| {
                    let detail = final_validation_detail(&cause);
                    drop(cause);
                    future_common.source_failure().unwrap_or_else(|| {
                        AdapterFailure::new("icebergSourceValidationFailed", "iceberg-query")
                            .with_static_developer_detail(detail)
                    })
                })
        })?;
        let validation = Mutex::new(Some(validation));
        // Warm only this already-paid native control, before publishing it.
        drop(
            validation
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        );
        Ok(Self {
            provider: Arc::new(CheckedProvider {
                common: common.clone(),
            }),
            _controls: common._controls.clone(),
            common,
            validation,
        })
    }
    /// Explicit source-observation fixture only, prepared before Open. Actual
    /// source/Task/P/W validation and the official pipeline are unchanged.
    #[cfg(feature = "test-support")]
    pub fn new_with_projected_probe(
        source: &QuerySource,
        provider: PaidProvider,
        actual: &Arc<TaskContext>,
        working_bytes: usize,
        probe: super::inline_read::ProjectedBatchProbe,
    ) -> std::result::Result<Self, RangeError> {
        let query = Self::new(source, provider, actual, working_bytes)?;
        assert!(
            query.common.projected_probe.set(probe).is_ok(),
            "one Query projection probe"
        );
        Ok(query)
    }
    pub fn provider(&self) -> Arc<dyn TableProvider> {
        self.provider.clone()
    }
    pub fn into_guard(self) -> Arc<dyn QueryTableGuard> {
        Arc::new(CheckedGuard { query: self })
    }
    pub fn retained_value_owner(&self) -> RetainedValueOwner {
        RetainedValueOwner::from_arc(self.common.schemas.escrow().clone())
    }
}
struct CheckedGuard {
    query: CheckedQuery,
}
struct Validation<F> {
    future: F,
    _payment: Option<PlanningLease>,
}
impl<F: Future<Output = std::result::Result<(), AdapterFailure>>> Future for Validation<F> {
    type Output = std::result::Result<(), AdapterFailure>;
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        // SAFETY: Validation never moves its future after pinning and its Drop
        // order ends the future/source borrow before releasing this Box debit.
        unsafe { self.map_unchecked_mut(|this| &mut this.future) }.poll(cx)
    }
}
#[cfg(test)]
pub(crate) fn validation_bytes<F>(_: &F) -> usize {
    size_of::<Validation<F>>()
}
/// Trusted guard-observation fixture only. Reuse the exact native typed
/// future prepayment before Query begins, rather than boxing an unpaid test
/// wrapper after final validation. This grants no source/Task/W authority.
#[cfg(feature = "test-support")]
pub fn prepay_probe_guard<F>(
    planning: &prisena_plugin_sdk::query_funding::QueryPlanningOwner,
    future: F,
) -> std::result::Result<GuardFuture<'static>, FundingError>
where
    F: Future<Output = std::result::Result<(), AdapterFailure>> + Send + 'static,
{
    prepaid_validation(planning, future)
}
pub(crate) fn prepaid_validation<F>(
    planning: &prisena_plugin_sdk::query_funding::QueryPlanningOwner,
    future: F,
) -> std::result::Result<GuardFuture<'static>, FundingError>
where
    F: Future<Output = std::result::Result<(), AdapterFailure>> + Send + 'static,
{
    let mut value = Validation {
        future,
        _payment: None,
    };
    // The complete actual instantiated future, not only the captured fields.
    let payment = planning.reserve(size_of_val(&value))?;
    value._payment = Some(payment);
    Ok(Box::pin(value))
}
pub(crate) fn take_validation(slot: &Mutex<Option<GuardFuture<'static>>>) -> GuardFuture<'static> {
    // Private native constraint, NOT a change to the public SDK guard trait.
    // execute_table_query_with_lifecycle calls this once after its sole drain;
    // malformed SQL/files cannot cause another call. Like polling a completed
    // future twice, a repeated internal call is an invariant violation. Never
    // reopen source registration, format a blank DTO or fabricate success.
    slot.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take()
        .expect("native Query final validation called more than once")
}
impl QueryTableGuard for CheckedGuard {
    fn retained_value_owner(&self) -> Option<RetainedValueOwner> {
        Some(self.query.retained_value_owner())
    }
    fn request_stop(&self) {
        self.query.common.source.request_close();
    }
    fn validate_after_execution(&self) -> GuardFuture<'_> {
        // No late budget acquisition, allocation or refusal branch: this is
        // the one actual future prepared by CheckedQuery::new before SQL.
        take_validation(&self.query.validation)
    }
    fn source_failure(&self) -> Option<AdapterFailure> {
        self.query.common.source_failure()
    }
}
impl Drop for CheckedGuard {
    fn drop(&mut self) {
        self.query.common.source.request_close();
    }
}
