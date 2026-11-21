//! Finite append Query implementation; final source/native qualification is staged.
//!
//! One actual Query Task/pool supplies original planning P and each execution W.
//! A provider never stores a strong Task/runtime. Only the guard and active scan
//! hold the covered Session/current Job; range sources and retained physical
//! batches have Weak scope references. Original buffer/error leases survive their
//! last aliases independently of source drain and the final Required fence.

use datafusion::execution::memory_pool::MemoryPool;
use std::alloc::Layout;
use std::error::Error;
use std::fmt;
use std::future::Future;
use std::mem::size_of;
use std::ops::Range;
use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};

use async_trait::async_trait;
use bytes::Bytes;
use datafusion::arrow::array::{
    ArrayRef, BooleanArray, Int32Array, Int64Array, RecordBatch, StringArray,
};
use datafusion::arrow::buffer::{BooleanBuffer, Buffer, NullBuffer, OffsetBuffer, ScalarBuffer};
use datafusion::arrow::datatypes::{DataType, Field, FieldRef, Schema, SchemaRef};
use datafusion::catalog::streaming::StreamingTable;
use datafusion::catalog::{Session, TableProvider};
use datafusion::common::Statistics;
use datafusion::datasource::TableType;
use datafusion::error::{DataFusionError, Result as QueryResult};
use datafusion::execution::TaskContext;
use datafusion::logical_expr::Expr;
use datafusion::physical_plan::streaming::PartitionStream;
use datafusion::physical_plan::{ExecutionPlan, SendableRecordBatchStream};
use parquet::basic::{ConvertedType, LogicalType, Repetition, Type as PhysicalType};
use parquet::schema::types::SchemaDescriptor;
use prisena_format_worker_runtime::{AdapterFailure, JobExecutionContext};
use prisena_paimon::append::ScalarKind;
use prisena_paimon::{json, partition};
use prisena_parquet_admission::physical::{
    ExactRangeSource, PhysicalControl, PhysicalError, PhysicalLimits, RangeBatchLease,
    RangeBatches, RangeLimits, RangePurpose, prepare_ranges,
};
use prisena_plugin_sdk::adapter::{
    GuardFuture, QueryTable, QueryTableGuard, QueryTableRequest, RetainedValueOwner,
};
use prisena_plugin_sdk::blocking_source::{
    BlockingBatchSource, BlockingBatches, ScanCheckpoint, SourceDrain,
    funded_source_execution_control_bytes, funded_task_source_declaration_bytes,
    funded_task_table_blocking_batch_source,
};
use prisena_plugin_sdk::local_table::query_reads::{
    ExecutionTableReads, QueryReadLimits, QueryTableReads, TableReadClass, TableReadError,
    TableReadRefusal,
};
use prisena_plugin_sdk::metadata_table::combined_value_owner;
use prisena_plugin_sdk::query_funding::{
    FundingError, PlanningLease, QueryPlanningOwner, QueryWorkingOwner, WorkingLease,
};
use prisena_plugin_sdk::session_store::CoveredSession;
use sha2::{Digest, Sha256};

use super::PaimonSession;
use super::append_arrays::{self, LeasedBatch};
use super::append_sources::{ColumnBinding, DataBinding, RowAdmission, RowBindings};

const MAX_COLUMNS: usize = 32;
const MAX_FILES: usize = 16;
const MAX_BATCH_ROWS: usize = 256;
// Existing accepted-PK source W ceiling, named without changing its value.
const PK_SOURCE_WORKING_CEILING_BYTES: usize = 192 * 1024 * 1024;
const MAX_FILE_EXTENT: u64 = 64 * 1024 * 1024 * 1024;
const READ_QUANTUM: usize = 64 * 1024;
const CALLBACK_BYTES: usize = READ_QUANTUM + 4096;
const MAX_CONSTANT_BYTES: usize = 8 * 1024 * 1024;
const PARTITION_TEMP_BYTES: usize = 16 * 1024;
const PARTITION_COLUMN: usize = usize::MAX;
const REVISION_ID_BYTES: usize = "revision-".len() + 24;
const PROFILE: &str = "target.paimon.append-held.v1";
const QUERY_SUBJECT: &str = "paimon-query";

type Cursor = RangeBatches<Source, Control, WorkingLease, ()>;
type PhysicalLease = RangeBatchLease<Source, WorkingLease, WorkingLease, ()>;
struct OutputLease<L> {
    _physical: L,
    _constants: WorkingLease,
}

#[track_caller]
fn framework(code: &'static str) -> AdapterFailure {
    AdapterFailure::new(code, QUERY_SUBJECT)
}
fn overflow() -> AdapterFailure {
    framework("paimonQueryBudget")
}
fn add(a: usize, b: usize) -> Result<usize, AdapterFailure> {
    a.checked_add(b).ok_or_else(overflow)
}
fn mul(a: usize, b: usize) -> Result<usize, AdapterFailure> {
    a.checked_mul(b).ok_or_else(overflow)
}
fn arc_bytes<T>() -> Result<usize, AdapterFailure> {
    Layout::new::<[AtomicUsize; 2]>()
        .extend(Layout::new::<T>())
        .map(|(layout, _)| layout.pad_to_align().size())
        .map_err(|_| overflow())
}
fn slice_arc_bytes<T>(count: usize) -> Result<usize, AdapterFailure> {
    let data = Layout::array::<T>(count).map_err(|_| overflow())?;
    Layout::new::<[AtomicUsize; 2]>()
        .extend(data)
        .map(|(layout, _)| layout.pad_to_align().size())
        .map_err(|_| overflow())
}
pub(super) fn funding_detail(error: FundingError) -> &'static str {
    match error {
        FundingError::ResourceContext => "The operation is outside the original execution context",
        FundingError::Capacity => "The operation exceeds its original funding capacity",
        FundingError::Arithmetic => "The original funding calculation overflowed",
        FundingError::Accounting => "The original funding account could not be reconciled",
        FundingError::ControlStorage => "The original funding could not cover its fixed controls",
        FundingError::Platform => "This platform does not support the checked funding profile",
    }
}
pub(super) fn pool_admission_detail(error: DataFusionError) -> &'static str {
    match error {
        DataFusionError::ResourcesExhausted(_) => {
            "The original execution pool refused the Paimon reservation"
        }
        _ => "Paimon could not admit the original execution funding",
    }
}
#[track_caller]
fn funding(error: FundingError) -> AdapterFailure {
    framework("queryMemoryExhausted").with_static_developer_detail(funding_detail(error))
}
fn copied(value: &str) -> Result<String, AdapterFailure> {
    let mut output = String::new();
    output
        .try_reserve_exact(value.len())
        .map_err(|_| framework("paimonQueryAllocation"))?;
    if output.capacity() != value.len() {
        return Err(framework("paimonQueryAllocation"));
    }
    output.push_str(value);
    Ok(output)
}
fn rows(session: &PaimonSession) -> Result<&RowBindings, AdapterFailure> {
    match &session.rows {
        RowAdmission::Append(rows) => Ok(rows),
        RowAdmission::PrimaryKey(rows) => Ok(&rows.base),
        RowAdmission::MetadataOnly(_) => Err(framework("paimonRowsUnavailable")
            .with_static_developer_detail("The Paimon Session has no admitted row source")),
    }
}

struct SchemaOwner {
    schema: SchemaRef,
    fallback: Arc<DataFusionError>,
    _storage: PlanningLease,
}
struct StaticError {
    _storage: PlanningLease,
}
impl fmt::Debug for StaticError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PaimonQueryAdmissionRefused")
    }
}
impl fmt::Display for StaticError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Paimon Query source admission refused")
    }
}
impl Error for StaticError {}
fn fallback_bytes() -> Result<usize, AdapterFailure> {
    add(arc_bytes::<DataFusionError>()?, size_of::<StaticError>())
}
fn make_fallback(planning: &QueryPlanningOwner) -> Result<Arc<DataFusionError>, AdapterFailure> {
    let storage = planning
        .reserve(fallback_bytes()?)
        .map_err(|error| funding(error))?;
    Ok(Arc::new(DataFusionError::External(Box::new(StaticError {
        _storage: storage,
    }))))
}
fn data_type(kind: ScalarKind) -> DataType {
    match kind {
        ScalarKind::Boolean => DataType::Boolean,
        ScalarKind::Int => DataType::Int32,
        ScalarKind::BigInt => DataType::Int64,
        ScalarKind::String => DataType::Utf8,
    }
}
fn schema_bytes(schema: &json::Schema, columns: &[ColumnBinding]) -> Result<usize, AdapterFailure> {
    if columns.is_empty() || columns.len() > MAX_COLUMNS {
        return Err(framework("paimonInvalidBinding"));
    }
    let mut bytes = add(
        add(arc_bytes::<SchemaOwner>()?, arc_bytes::<Schema>()?)?,
        slice_arc_bytes::<FieldRef>(columns.len())?,
    )?;
    // The temporary exact-capacity Vec coexists with Arc<[FieldRef]> conversion.
    bytes = add(bytes, mul(columns.len(), size_of::<FieldRef>())?)?;
    for column in columns {
        let field = schema
            .fields
            .get(column.field_index)
            .ok_or_else(|| framework("paimonInvalidBinding"))?;
        if field.name.len() > 255 {
            return Err(framework("paimonInvalidBinding"));
        }
        bytes = add(bytes, add(arc_bytes::<Field>()?, field.name.len())?)?;
    }
    Ok(bytes)
}
fn make_schema(
    schema: &json::Schema,
    columns: &[ColumnBinding],
    planning: &QueryPlanningOwner,
) -> Result<Arc<SchemaOwner>, AdapterFailure> {
    let storage = planning
        .reserve(schema_bytes(schema, columns)?)
        .map_err(|error| funding(error))?;
    let fallback = make_fallback(planning)?;
    let mut fields: Vec<FieldRef> = Vec::new();
    fields
        .try_reserve_exact(columns.len())
        .map_err(|_| framework("paimonQueryAllocation"))?;
    if fields.capacity() != columns.len() {
        return Err(framework("paimonQueryAllocation"));
    }
    for column in columns {
        let field = &schema.fields[column.field_index];
        fields.push(Arc::new(Field::new(
            copied(&field.name)?,
            data_type(column.kind),
            column.nullable,
        )));
    }
    let schema = Arc::new(Schema::new(fields));
    Ok(Arc::new(SchemaOwner {
        schema,
        fallback,
        _storage: storage,
    }))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
enum Fault {
    None = 0,
    Physical = 1,
    Schema = 2,
    Rows = 3,
    Funding = 4,
    Canceled = 5,
    Task = 6,
    Forward = 7,
}
struct ScopePayment {
    _storage: PlanningLease,
}
#[derive(Clone)]
struct ScopeLink {
    // Drop Weak (and its Arc allocation) before returning its covering credit.
    weak: Weak<ReadScope>,
    _payment: Arc<ScopePayment>,
}
struct ReadScope {
    session: Arc<CoveredSession<PaimonSession>>,
    // The bound files an append scan reads, in order: all of them, or one
    // file's alone for its own Preview. A primary-key merge reads all.
    files: Range<usize>,
    context: JobExecutionContext,
    reads: QueryTableReads,
    drain: OnceLock<SourceDrain>,
    fault: AtomicU8,
    _payment: Arc<ScopePayment>,
}
impl ReadScope {
    fn record(&self, fault: Fault) {
        let _ = self.fault.compare_exchange(
            Fault::None as u8,
            fault as u8,
            Ordering::AcqRel,
            Ordering::Acquire,
        );
    }
    fn stop(&self) {
        self.reads.request_close();
        if let Some(drain) = self.drain.get() {
            let _ = drain.request_close();
        }
    }
    fn source_failure(&self) -> Option<AdapterFailure> {
        if let Some(error) = self.reads.first_failure() {
            return Some(read_failure(&error));
        }
        let code = fault_code(self.fault.load(Ordering::Acquire))?;
        Some(framework(code))
    }

    #[track_caller]
    fn explain(&self, fallback: &'static str, detail: &'static str) -> AdapterFailure {
        match self.source_failure() {
            Some(failure) => failure,
            None => framework(fallback).with_static_developer_detail(detail),
        }
    }
}
impl Drop for ReadScope {
    fn drop(&mut self) {
        self.stop();
    }
}
fn fault_code(value: u8) -> Option<&'static str> {
    match value {
        x if x == Fault::Physical as u8 => Some("paimonPhysicalReadFailed"),
        x if x == Fault::Schema as u8 => Some("paimonPhysicalSchemaMismatch"),
        x if x == Fault::Rows as u8 => Some("paimonPhysicalRowCountMismatch"),
        x if x == Fault::Funding as u8 => Some("queryMemoryExhausted"),
        x if x == Fault::Canceled as u8 => Some("canceled"),
        x if x == Fault::Task as u8 => Some("paimonQueryTaskMismatch"),
        x if x == Fault::Forward as u8 => Some("paimonValueHandoffFailed"),
        _ => None,
    }
}
fn read_failure(error: &TableReadError) -> AdapterFailure {
    // A framework DTO made only from a closed static category; do not clone
    // source Strings/diagnostics or format an original I/O error into a String.
    let code = if let Some(original) = error.adapter_failure() {
        match original.code.as_str() {
            "canceled" => "canceled",
            "sourceChanged" => "sourceChanged",
            "connectionRevisionRevoked" => "connectionRevisionRevoked",
            "sourceReleased" => "sourceReleased",
            "credentialExpired" => "credentialExpired",
            "sourceUnavailable" => "sourceUnavailable",
            "sourceOutsideScope" => "sourceOutsideScope",
            _ => "sourceReadFailed",
        }
    } else {
        match error.refusal() {
            Some(TableReadRefusal::SourceChanged) => {
                return framework("sourceChanged").with_static_developer_detail(
                    "The held Paimon member ended before its witnessed length",
                );
            }
            Some(TableReadRefusal::Funding(_)) => "queryMemoryExhausted",
            Some(TableReadRefusal::ByteLimit(_)) => "paimonQueryReadLimit",
            _ => "sourceReadFailed",
        }
    };
    framework(code)
}
struct Guard {
    scope: Arc<ReadScope>,
    schema: Arc<SchemaOwner>,
    _storage: PlanningLease,
}
impl QueryTableGuard for Guard {
    fn retained_value_owner(&self) -> Option<RetainedValueOwner> {
        Some(RetainedValueOwner::from_arc(Arc::clone(&self.schema)))
    }
    fn request_stop(&self) {
        self.scope.stop();
    }
    fn validate_after_execution(&self) -> GuardFuture<'_> {
        Box::pin(final_fence(Arc::clone(&self.scope)))
    }
    fn source_failure(&self) -> Option<AdapterFailure> {
        self.scope.source_failure()
    }
    fn engine_failure_subject(&self) -> Option<&'static str> {
        Some(QUERY_SUBJECT)
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        self.scope.stop();
    }
}
async fn final_fence(scope: Arc<ReadScope>) -> Result<(), AdapterFailure> {
    scope.stop();
    let drain = scope
        .drain
        .get()
        .ok_or_else(|| framework("paimonQueryLifecycle"))?;
    drain.close_and_wait().await.map_err(|_| {
        scope.explain(
            "queryDrainFailed",
            "The Paimon producer registration is unavailable during drain",
        )
    })?;
    let closing = scope.reads.close().map_err(|_| {
        scope.explain(
            "sourceReadFailed",
            "The Paimon source is closed to the final verification claim",
        )
    })?;
    let quiet = closing.wait().await.map_err(|error| {
        let detail = if error.refusal() == Some(TableReadRefusal::Accounting) {
            "The Paimon source could not account for completed reads"
        } else {
            "The original Paimon source reads could not finish draining"
        };
        drop(error);
        scope.explain("sourceReadFailed", detail)
    })?;
    quiet
        .verify_final(&scope.session.source, &scope.context)
        .map_err(|error| read_failure(&error))?;
    scope.context.admit_read_completion()
}
fn future_bytes<F: Future>(_: impl Fn(Arc<ReadScope>) -> F) -> usize {
    size_of::<F>()
}

struct Partition {
    source: BlockingBatchSource,
    schema: Arc<SchemaOwner>,
    _storage: PlanningLease,
}
impl fmt::Debug for Partition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PaimonAppendPartition")
    }
}
impl PartitionStream for Partition {
    fn schema(&self) -> &SchemaRef {
        &self.schema.schema
    }
    fn execute(&self, context: Arc<TaskContext>) -> SendableRecordBatchStream {
        self.source.execute(context)
    }
}
struct Provider {
    inner: StreamingTable,
    schema: Arc<SchemaOwner>,
    _storage: PlanningLease,
}
impl fmt::Debug for Provider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PaimonAppendProvider")
    }
}
#[async_trait]
impl TableProvider for Provider {
    fn schema(&self) -> SchemaRef {
        Arc::clone(&self.schema.schema)
    }
    fn table_type(&self) -> TableType {
        TableType::Base
    }
    fn statistics(&self) -> Option<Statistics> {
        None
    }
    async fn scan(
        &self,
        state: &dyn Session,
        projection: Option<&Vec<usize>>,
        filters: &[Expr],
        limit: Option<usize>,
    ) -> QueryResult<Arc<dyn ExecutionPlan>> {
        // All filters remain residual (the TableProvider default). No source
        // pruning or manifest count is supplied; COUNT still scans full columns.
        self.inner.scan(state, projection, filters, limit).await
    }
}
fn declaration_bytes<F>(
    _: impl Fn(ScopeLink, Arc<SchemaOwner>, Weak<TaskContext>) -> F,
) -> Result<usize, AdapterFailure> {
    funded_task_source_declaration_bytes::<F>().map_err(|error| funding(error))
}
fn planning_bytes(
    session: &PaimonSession,
    bindings: &RowBindings,
) -> Result<usize, AdapterFailure> {
    planning_bytes_for_shape(
        session.inspection.schema(),
        &bindings.columns,
        session.overview.source_revision.len(),
    )
}

/// Pure source requested-Layout quote. Borrowed geometry only: no Session,
/// member/source identity, Task, reservation or row-admission authority.
/// The production binder and the compiled policy witness use this SAME sum.
pub(super) fn planning_bytes_for_shape(
    schema: &json::Schema,
    columns: &[ColumnBinding],
    source_revision_bytes: usize,
) -> Result<usize, AdapterFailure> {
    let mut bytes = QueryPlanningOwner::control_bytes().map_err(|error| funding(error))?;
    for term in [
        schema_bytes(schema, columns)?,
        fallback_bytes()?,
        QueryTableReads::control_bytes().map_err(|error| read_failure(&error))?,
        QueryTableReads::verification_error_bytes().map_err(|error| read_failure(&error))?,
        QueryTableReads::verification_listing_bytes(super::input::table_input_limits().directory)
            .map_err(|error| read_failure(&error))?,
        arc_bytes::<ReadScope>()?,
        arc_bytes::<ScopePayment>()?,
        future_bytes(final_fence),
        arc_bytes::<Guard>()?,
        arc_bytes::<Partition>()?,
        arc_bytes::<Provider>()?,
        size_of::<Arc<dyn PartitionStream>>(),
        declaration_bytes(make_factory)?,
        add(source_revision_bytes, REVISION_ID_BYTES)?,
    ] {
        bytes = add(bytes, term)?;
    }
    Ok(bytes)
}

/// Source-only quotes observed on an actual captured unit Session. This creates
/// no P/W owner and grants no source/row authority.
#[cfg(test)]
pub(super) fn private_pk_quotes(session: &PaimonSession) -> Result<(usize, usize), AdapterFailure> {
    let RowAdmission::PrimaryKey(binding) = &session.rows else {
        return Err(framework("paimonInvalidBinding"));
    };
    Ok((
        planning_bytes(session, &binding.base)?,
        pk_working_bytes(binding)?,
    ))
}

/// Root must have authenticated the Session owner/current delegated source.
/// No capability is enabled here. The exact current input/bindings are audited
/// under P before schemas/providers/read controls are constructed.
///
/// The same exact P also admits the metadata tables' bill (ADR-0234): their
/// providers and schemas, a few full scans of each at the Query's batch
/// size, and the guard that returns their schemas with `data`'s values.
pub(super) fn bind(
    session: Arc<CoveredSession<PaimonSession>>,
    request: QueryTableRequest<'_>,
) -> Result<QueryTable, AdapterFailure> {
    let metadata_bytes = super::metadata_tables::planning_bytes(
        &session,
        request.task_context.session_config().batch_size(),
        arc_bytes::<MetadataGuard>()?,
    )?;
    let tables_session = Arc::clone(&session);
    let binding = bind_with_planning(session, request, metadata_bytes, None, |planning| {
        let tables = super::metadata_tables::bind(&tables_session, planning)?;
        Ok((tables, planning.clone()))
    })?;
    drop(tables_session);
    let AppendBinding {
        source,
        mut table,
        preparation: (metadata, planning),
    } = binding;
    drop(source);
    let data = table
        .guard
        .retained_value_owner()
        .ok_or_else(|| framework("paimonQueryLifecycle"))?;
    let [snapshots, schemas, manifests, files] = metadata.values;
    let values = combined_value_owner([data, snapshots, schemas, manifests, files], &planning)
        .map_err(|error| funding(error))?;
    let payment = planning
        .reserve(arc_bytes::<MetadataGuard>()?)
        .map_err(|error| funding(error))?;
    table.guard = Arc::new(MetadataGuard {
        inner: table.guard,
        values,
        _vector: metadata.vector,
        _payment: payment,
    });
    table.metadata = metadata.tables;
    Ok(table)
}

/// The Query guard with the metadata tables' schemas joined to `data`'s
/// values, so a result that keeps either stays paid through encoding.
struct MetadataGuard {
    inner: Arc<dyn QueryTableGuard>,
    values: RetainedValueOwner,
    // The tables' vector, which the Query drops with its providers first.
    _vector: PlanningLease,
    // Last: this guard's own storage drops before its payment.
    _payment: PlanningLease,
}
impl QueryTableGuard for MetadataGuard {
    fn retained_value_owner(&self) -> Option<RetainedValueOwner> {
        Some(self.values.clone())
    }
    fn request_stop(&self) {
        self.inner.request_stop();
    }
    fn validate_after_execution(&self) -> GuardFuture<'_> {
        self.inner.validate_after_execution()
    }
    fn source_failure(&self) -> Option<AdapterFailure> {
        self.inner.source_failure()
    }
    fn engine_failure_subject(&self) -> Option<&'static str> {
        self.inner.engine_failure_subject()
    }
}

/// The SAME funded declaration supplies Query and a future Preview stream.
/// This clone creates no reader, credit, registration, strong Task or runtime.
/// Keep the table guard alive through consumption and the final Required fence.
pub(super) struct AppendBinding<T> {
    pub source: BlockingBatchSource,
    pub table: QueryTable,
    pub preparation: T,
}

/// Prepay caller-owned collector storage in this original P and install its
/// source-free unwind payment before any fallible source/schema constructor.
/// Append and ordinary PK keep the same audit, W quote, factory and ReadScope.
/// Query uses zero extra bytes and the allocation-free unit initializer.
/// `file` names one bound append file, by its binding index, for an append
/// scan to read alone; Required verification still covers the whole recipe.
pub(super) fn bind_with_planning<T>(
    session: Arc<CoveredSession<PaimonSession>>,
    request: QueryTableRequest<'_>,
    extra_bytes: usize,
    file: Option<usize>,
    initialize: impl FnOnce(&QueryPlanningOwner) -> Result<T, AdapterFailure>,
) -> Result<AppendBinding<T>, AdapterFailure> {
    let bindings = rows(&session)?;
    let files = match file {
        None => 0..bindings.files.len(),
        Some(file)
            if file < bindings.files.len() && matches!(session.rows, RowAdmission::Append(_)) =>
        {
            file..file + 1
        }
        Some(_) => return Err(framework("paimonPreviewFileUnavailable")),
    };
    // The checked helper needs a real nonempty physical projection. An
    // all-partition schema is an explicit initial row-profile shortfall.
    if session.inspection.schema().partition_keys.len() == bindings.columns.len() {
        return Err(framework("paimonAllPartitionRowsUnsupported"));
    }
    let total = add(planning_bytes(&session, bindings)?, extra_bytes)?;
    let (planning, preparation) = prepare_planning(request.task_context, total, initialize)?;
    audit_bindings(&session, bindings)?;
    let schema = make_schema(session.inspection.schema(), &bindings.columns, &planning)?;
    let execution_bytes = working_bytes_for(&session)?;
    #[cfg(feature = "test-support")]
    if matches!(&session.rows, RowAdmission::PrimaryKey(_))
        && let Some(observer) = session
            .private_pk_after_file_eof
            .as_ref()
            .and_then(Weak::upgrade)
    {
        // Same single caller-paid observer as EOF. Both quotes succeeded and
        // native original P was admitted; no source/Task/owner enters telemetry.
        observer(super::PrivatePkTestEvent::RequestedLayout {
            planning_bytes: total,
            working_bytes: execution_bytes,
        });
    }
    let binding_profile_id = binding_profile(&session);
    let limits = RangeLimits::bounded_columns();
    let metadata = (limits.max_requested_bytes)
        .checked_mul(MAX_FILES as u64)
        .ok_or_else(overflow)?;
    let data = metadata;
    let reads = QueryTableReads::new(
        &session.source,
        planning.clone(),
        request.task_context,
        QueryReadLimits {
            metadata_bytes: metadata,
            data_bytes: data,
            total_bytes: metadata.checked_add(data).ok_or_else(overflow)?,
        },
    )
    .map_err(|error| read_failure(&error))?;
    reads
        .verify_required(&session.source, &request.context)
        .map_err(|error| read_failure(&error))?;
    let scope_storage = planning
        .reserve(add(
            add(arc_bytes::<ReadScope>()?, arc_bytes::<ScopePayment>()?)?,
            future_bytes(final_fence),
        )?)
        .map_err(|error| funding(error))?;
    let scope_payment = Arc::new(ScopePayment {
        _storage: scope_storage,
    });
    let scope = Arc::new(ReadScope {
        session,
        files,
        context: request.context,
        reads: reads.clone(),
        drain: OnceLock::new(),
        fault: AtomicU8::new(0),
        _payment: Arc::clone(&scope_payment),
    });
    let source = funded_task_table_blocking_batch_source(
        Arc::clone(&schema.schema),
        execution_bytes,
        planning.clone(),
        reads,
        make_factory(
            ScopeLink {
                weak: Arc::downgrade(&scope),
                _payment: scope_payment,
            },
            Arc::clone(&schema),
            Arc::downgrade(request.task_context),
        ),
    )
    .map_err(|error| {
        let detail = match error {
            DataFusionError::Internal(_) => {
                "The Paimon source could not initialize producer registration"
            }
            DataFusionError::Execution(_) => {
                "The original planning account refused the Paimon source declaration"
            }
            _ => "The Paimon source declaration could not be created",
        };
        scope.explain("paimonQueryAdmissionFailed", detail)
    })?;
    scope
        .drain
        .set(source.drain.clone())
        .map_err(|_| framework("paimonQueryLifecycle"))?;
    let direct_source = source.clone();
    let partition_storage = planning
        .reserve(arc_bytes::<Partition>()?)
        .map_err(|error| funding(error))?;
    let partition: Arc<dyn PartitionStream> = Arc::new(Partition {
        source,
        schema: Arc::clone(&schema),
        _storage: partition_storage,
    });
    let provider_storage = planning
        .reserve(add(
            arc_bytes::<Provider>()?,
            size_of::<Arc<dyn PartitionStream>>(),
        )?)
        .map_err(|error| funding(error))?;
    let mut partitions = Vec::new();
    partitions
        .try_reserve_exact(1)
        .map_err(|_| framework("paimonQueryAllocation"))?;
    if partitions.capacity() != 1 {
        return Err(framework("paimonQueryAllocation"));
    }
    partitions.push(partition);
    let inner = StreamingTable::try_new(Arc::clone(&schema.schema), partitions)
        .map_err(|_| framework("paimonPhysicalSchemaMismatch"))?;
    let provider: Arc<dyn TableProvider> = Arc::new(Provider {
        inner,
        schema: Arc::clone(&schema),
        _storage: provider_storage,
    });
    let guard_storage = planning
        .reserve(add(
            arc_bytes::<Guard>()?,
            add(
                scope.session.overview.source_revision.len(),
                REVISION_ID_BYTES,
            )?,
        )?)
        .map_err(|error| funding(error))?;
    let source_revision = copied(&scope.session.overview.source_revision)?;
    let revision_id = revision_id(&source_revision)?;
    let guard = Arc::new(Guard {
        scope,
        schema,
        _storage: guard_storage,
    });
    Ok(AppendBinding {
        source: direct_source,
        table: QueryTable {
            provider,
            metadata: Vec::new(),
            source_revision,
            revision_id,
            binding_profile_id,
            guard,
        },
        preparation,
    })
}

fn prepare_planning<T>(
    task: &Arc<TaskContext>,
    total: usize,
    initialize: impl FnOnce(&QueryPlanningOwner) -> Result<T, AdapterFailure>,
) -> Result<(QueryPlanningOwner, T), AdapterFailure> {
    let planning = QueryPlanningOwner::admit(task, total).map_err(|error| {
        let detail = pool_admission_detail(error);
        framework("queryMemoryExhausted").with_static_developer_detail(detail)
    })?;
    let preparation = initialize(&planning)?;
    Ok((planning, preparation))
}
fn revision_id(revision: &str) -> Result<String, AdapterFailure> {
    // Same SDK query_revision digest branch, with exact fixed-capacity output
    // and no temporary 64-character formatted digest.
    let digest = Sha256::digest(revision.as_bytes());
    let mut output = String::new();
    output
        .try_reserve_exact(REVISION_ID_BYTES)
        .map_err(|_| framework("paimonQueryAllocation"))?;
    if output.capacity() != REVISION_ID_BYTES {
        return Err(framework("paimonQueryAllocation"));
    }
    output.push_str("revision-");
    for byte in &digest[..12] {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        output.push(HEX[usize::from(*byte >> 4)] as char);
        output.push(HEX[usize::from(*byte & 15)] as char);
    }
    Ok(output)
}

#[derive(Debug)]
enum Cause {
    Table(TableReadError),
    Consumer(DataFusionError),
    Funding(FundingError),
    Canceled,
    Closed,
}
impl fmt::Display for Cause {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Paimon checked source interrupted")
    }
}
impl Error for Cause {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Table(error) => Some(error),
            Self::Consumer(error) => Some(error),
            Self::Funding(error) => Some(error),
            _ => None,
        }
    }
}
#[derive(Debug)]
enum Failure {
    Cause(Cause),
    Physical(PhysicalError<Cause>),
    Pk(super::pk_cache::Error<Cause>),
    Forward(append_arrays::ForwardError),
    Schema,
    Rows,
    Allocation,
}
struct OwnedError {
    cause: Failure,
    _storage: WorkingLease,
}
impl fmt::Debug for OwnedError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PaimonCheckedReadFailure")
    }
}
impl fmt::Display for OwnedError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if matches!(&self.cause, Failure::Pk(_)) {
            return f.write_str("Paimon checked PK read failed");
        }
        f.write_str("Paimon checked append read failed")
    }
}
impl Error for OwnedError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match &self.cause {
            Failure::Cause(cause) | Failure::Physical(PhysicalError::Interrupted(cause)) => {
                Some(cause)
            }
            Failure::Physical(PhysicalError::Footer(
                prisena_parquet_admission::FooterError::Interrupted(cause),
            )) => Some(cause),
            Failure::Forward(error) => Some(error),
            Failure::Pk(error) => Some(error),
            _ => None,
        }
    }
}
fn error(error: Failure, storage: WorkingLease, scope: &ReadScope) -> DataFusionError {
    // SDK cooperative stop identity must remain the exact top-level Shared Arc;
    // otherwise its driver correctly records an unknown source fault on LIMIT.
    let error = match error {
        Failure::Pk(super::pk_cache::Error::Interrupted(Cause::Consumer(original))) => {
            drop(storage);
            return original;
        }
        Failure::Cause(Cause::Consumer(original))
        | Failure::Physical(PhysicalError::Interrupted(Cause::Consumer(original)))
        | Failure::Physical(PhysicalError::Footer(
            prisena_parquet_admission::FooterError::Interrupted(Cause::Consumer(original)),
        )) => {
            drop(storage);
            return original;
        }
        other => other,
    };
    scope.record(failure_fault(&error));
    DataFusionError::External(Box::new(OwnedError {
        cause: error,
        _storage: storage,
    }))
}

fn failure_fault(error: &Failure) -> Fault {
    match error {
        Failure::Pk(super::pk_cache::Error::Funding(_))
        | Failure::Pk(super::pk_cache::Error::Interrupted(Cause::Funding(_)))
        | Failure::Pk(super::pk_cache::Error::Forward(append_arrays::ForwardError::Funding(_))) => {
            Fault::Funding
        }
        Failure::Pk(super::pk_cache::Error::Interrupted(Cause::Canceled)) => Fault::Canceled,
        Failure::Pk(super::pk_cache::Error::Invalid(
            "physical EOF/count" | "incomplete selected files",
        )) => Fault::Rows,
        Failure::Pk(super::pk_cache::Error::Forward(_)) => Fault::Forward,
        Failure::Cause(Cause::Funding(_))
        | Failure::Physical(PhysicalError::Interrupted(Cause::Funding(_)))
        | Failure::Physical(PhysicalError::Footer(
            prisena_parquet_admission::FooterError::Interrupted(Cause::Funding(_)),
        )) => Fault::Funding,
        Failure::Cause(Cause::Canceled)
        | Failure::Physical(PhysicalError::Interrupted(Cause::Canceled))
        | Failure::Physical(PhysicalError::Footer(
            prisena_parquet_admission::FooterError::Interrupted(Cause::Canceled),
        )) => Fault::Canceled,
        Failure::Schema => Fault::Schema,
        Failure::Rows => Fault::Rows,
        Failure::Forward(append_arrays::ForwardError::Funding(_)) => Fault::Funding,
        Failure::Forward(_) => Fault::Forward,
        _ => Fault::Physical,
    }
}

#[derive(Clone)]
struct Source {
    scope: ScopeLink,
    reads: ExecutionTableReads,
    member: prisena_plugin_sdk::local_table::TableMemberId,
    length: u64,
}
impl ExactRangeSource for Source {
    type Error = Cause;
    fn length(&self) -> u64 {
        self.length
    }
    fn read_exact<C: PhysicalControl<Error = Cause>>(
        &self,
        purpose: RangePurpose,
        range: Range<u64>,
        scratch_bytes: u64,
        control: &mut C,
    ) -> Result<Bytes, Cause>
    where
        C::Permit: Send + 'static,
    {
        control.checkpoint()?;
        let length = range
            .end
            .checked_sub(range.start)
            .and_then(|n| usize::try_from(n).ok())
            .filter(|n| *n <= READ_QUANTUM)
            .ok_or(Cause::Closed)?;
        if range.end > self.length {
            return Err(Cause::Closed);
        }
        let storage = QueryTableReads::read_storage_bytes(length).map_err(Cause::Table)?;
        let scratch = usize::try_from(scratch_bytes).map_err(|_| Cause::Closed)?;
        if storage > scratch {
            return Err(Cause::Closed);
        }
        let scope = self.scope.weak.upgrade().ok_or(Cause::Closed)?;
        let result = self.reads.read_member(
            &scope.session.source,
            self.member,
            range,
            match purpose {
                RangePurpose::FramingAndFooter => TableReadClass::Metadata,
                RangePurpose::ColumnChunk => TableReadClass::Data,
            },
            scratch,
            &scope.context,
        );
        match result {
            Err(error) if error.refusal() == Some(TableReadRefusal::Closed) => {
                // A LIMIT/stop can close activity during an already dispatched
                // callback. Ask the original consumer checkpoint for its exact
                // prepaid cooperative Shared identity before wrapping anything.
                control.checkpoint()?;
                Err(Cause::Table(error))
            }
            other => other.map_err(Cause::Table),
        }
    }
}
#[derive(Clone)]
struct Control {
    scope: ScopeLink,
    checkpoint: ScanCheckpoint,
    working: QueryWorkingOwner,
}
impl PhysicalControl for Control {
    type Error = Cause;
    type Permit = WorkingLease;
    fn checkpoint(&mut self) -> Result<(), Cause> {
        (self.checkpoint)().map_err(Cause::Consumer)?;
        let scope = self.scope.weak.upgrade().ok_or(Cause::Closed)?;
        if scope.context.is_cancelled() {
            return Err(Cause::Canceled);
        }
        Ok(())
    }
    fn reserve(&mut self, bytes: u64) -> Result<WorkingLease, Cause> {
        self.working
            .reserve(usize::try_from(bytes).map_err(|_| Cause::Funding(FundingError::Arithmetic))?)
            .map_err(Cause::Funding)
    }
}
fn working_bytes() -> Result<usize, AdapterFailure> {
    let mut bytes = funded_source_execution_control_bytes().map_err(|error| funding(error))?;
    for term in [
        usize::try_from(PhysicalLimits::default().max_working_bytes).map_err(|_| overflow())?,
        CALLBACK_BYTES,
        MAX_CONSTANT_BYTES,
        PARTITION_TEMP_BYTES,
        partition::working_storage_bytes(),
        size_of::<Scan>(),
        size_of::<OwnedError>(),
        mul(MAX_COLUMNS, size_of::<ArrayRef>())?,
        append_arrays::maximum_wrapper_bytes::<OutputLease<PhysicalLease>>()
            .map_err(|_| overflow())?,
    ] {
        bytes = add(bytes, term)?;
    }
    Ok(bytes)
}
/// Quote-only test witness over the actual append formula and the EXISTING
/// accepted-PK ceiling. It neither admits that credit nor constructs fake PK
/// bindings/member IDs. Individual source subleases can still honestly refuse.
#[cfg(test)]
pub(super) fn preview_source_working_upper_bytes() -> Result<usize, AdapterFailure> {
    Ok(working_bytes()?.max(PK_SOURCE_WORKING_CEILING_BYTES))
}

fn audit_bindings(session: &PaimonSession, bindings: &RowBindings) -> Result<(), AdapterFailure> {
    if let RowAdmission::PrimaryKey(pk) = &session.rows {
        return super::pk_binding_audit::validate(pk, &session.source, &session.inspection);
    }
    super::append_binding_audit::validate(bindings, &session.source, &session.inspection)
}
fn binding_profile(_session: &PaimonSession) -> &'static str {
    if matches!(&_session.rows, RowAdmission::PrimaryKey(_)) {
        return "target.paimon.pk-held.v1";
    }
    PROFILE
}
fn working_bytes_for(_session: &PaimonSession) -> Result<usize, AdapterFailure> {
    if let RowAdmission::PrimaryKey(pk) = &_session.rows {
        return pk_working_bytes(pk);
    }
    working_bytes()
}
fn pk_columns(
    rows: &RowBindings,
) -> Result<[prisena_paimon::merge::Column; MAX_COLUMNS], AdapterFailure> {
    use prisena_paimon::merge::{Column, Kind};
    if rows.columns.is_empty() || rows.columns.len() > MAX_COLUMNS {
        return Err(framework("paimonInvalidBinding"));
    }
    let mut columns = [Column {
        kind: Kind::Unsupported,
        nullable: true,
    }; MAX_COLUMNS];
    for (index, column) in rows.columns.iter().enumerate() {
        columns[index] = Column {
            kind: match column.kind {
                ScalarKind::Boolean => Kind::Boolean,
                ScalarKind::Int => Kind::Int,
                ScalarKind::BigInt => Kind::BigInt,
                ScalarKind::String => Kind::String,
            },
            nullable: column.nullable,
        };
    }
    Ok(columns)
}
fn dv_failure(error: super::pk_dv::Error<Cause>) -> Failure {
    match error {
        super::pk_dv::Error::Interrupted(cause) => Failure::Cause(cause),
        super::pk_dv::Error::Cache(cause) => Failure::Pk(cause),
        super::pk_dv::Error::Read(cause) => Failure::Cause(Cause::Table(cause)),
        super::pk_dv::Error::Invalid(axis) | super::pk_dv::Error::Unsupported(axis) => {
            Failure::Pk(super::pk_cache::Error::Invalid(axis))
        }
        super::pk_dv::Error::Limit(axis) => Failure::Pk(super::pk_cache::Error::Limit(axis)),
    }
}
struct PkState {
    cache: super::pk_cache::Cache,
    mapping: Option<super::pk_mapping::Bound>,
    work: super::pk_cache::Work,
    dv_mask: super::pk_dv::Mask,
    dv_versions: [u8; 16],
    dv_headers_done: bool,
    next_row: usize,
    sealed: bool,
    // Cache/owned state drops before its original box/control credit.
    _storage: WorkingLease,
}
fn pk_state_bytes() -> Result<usize, AdapterFailure> {
    add(size_of::<PkState>(), super::pk_output::control_bytes())
}
fn pk_working_bytes(pk: &super::pk_sources::Bindings) -> Result<usize, AdapterFailure> {
    let columns = pk_columns(&pk.base)?;
    let selected = &columns[..pk.base.columns.len()];
    let mut bytes = funded_source_execution_control_bytes().map_err(|error| funding(error))?;
    for term in [
        usize::try_from(PhysicalLimits::default().max_working_bytes).map_err(|_| overflow())?,
        CALLBACK_BYTES,
        scan_storage_bytes()?,
        prisena_paimon::field_mapping::working_storage_bytes(),
        size_of::<OwnedError>(),
        pk_state_bytes()?,
        super::pk_dv::read_storage_bytes().map_err(|_| overflow())?,
        super::pk_dv::control_bytes::<Cause>(),
        super::pk_cache::quote(selected)
            .map_err(|_| overflow())?
            .requested_storage_bytes,
        super::pk_output::maximum_storage_bytes(selected).map_err(|_| overflow())?,
    ] {
        bytes = add(bytes, term)?;
    }
    if bytes > PK_SOURCE_WORKING_CEILING_BYTES {
        return Err(framework("paimonQueryBudget"));
    }
    Ok(bytes)
}

fn make_factory(
    link: ScopeLink,
    schema: Arc<SchemaOwner>,
    task: Weak<TaskContext>,
) -> impl Fn(usize, ScanCheckpoint, QueryWorkingOwner, &Arc<TaskContext>) -> QueryResult<BlockingBatches>
+ Send
+ Sync {
    move |batch_rows, checkpoint, working, actual_task| {
        let scope = link
            .weak
            .upgrade()
            .ok_or_else(|| DataFusionError::Shared(Arc::clone(&schema.fallback)))?;
        if !Weak::ptr_eq(&task, &Arc::downgrade(actual_task))
            || working.validate_resource_context(actual_task).is_err()
        {
            scope.record(Fault::Task);
            return Err(DataFusionError::Shared(Arc::clone(&schema.fallback)));
        }
        let error_storage = working
            .reserve(size_of::<OwnedError>())
            .map_err(|_| DataFusionError::Shared(Arc::clone(&schema.fallback)))?;
        let storage_bytes = scan_storage_bytes()
            .map_err(|_| DataFusionError::Shared(Arc::clone(&schema.fallback)))?;
        let storage = match working.reserve(storage_bytes) {
            Ok(storage) => storage,
            Err(cause) => {
                return Err(error(
                    Failure::Cause(Cause::Funding(cause)),
                    error_storage,
                    &scope,
                ));
            }
        };
        let execution = match scope.reads.execution(working.clone()) {
            Ok(reads) => reads,
            Err(cause) => {
                return Err(error(
                    Failure::Cause(Cause::Table(cause)),
                    error_storage,
                    &scope,
                ));
            }
        };
        let pk = if let RowAdmission::PrimaryKey(binding) = &scope.session.rows {
            let result = (|| -> Result<Box<PkState>, Failure> {
                let state_storage = working
                    .reserve(pk_state_bytes().map_err(|_| Failure::Allocation)?)
                    .map_err(|e| Failure::Cause(Cause::Funding(e)))?;
                let columns = pk_columns(&binding.base).map_err(|_| Failure::Schema)?;
                let mut cache = super::pk_cache::Cache::new(
                    &columns[..binding.base.columns.len()],
                    binding.key_field_index,
                    binding.base.files.len(),
                    &working,
                )
                .map_err(|e| Failure::Pk(super::pk_cache::from_static(e)))?;
                let mut work = super::pk_cache::Work::new(192 * 1024 * 1024)
                    .map_err(|e| Failure::Pk(super::pk_cache::from_static(e)))?;
                cache
                    .configure(
                        binding.file_groups,
                        binding.group_count,
                        binding.user_sequence,
                        &mut work,
                        &mut || {
                            checkpoint().map_err(Cause::Consumer)?;
                            if scope.context.is_cancelled() {
                                return Err(Cause::Canceled);
                            }
                            Ok(())
                        },
                    )
                    .map_err(Failure::Pk)?;
                super::pk_binding_audit::validate_dv(
                    binding,
                    &scope.session.source,
                    &scope.session.inspection,
                    &mut work,
                    &mut || {
                        checkpoint().map_err(Cause::Consumer)?;
                        if scope.context.is_cancelled() {
                            return Err(Cause::Canceled);
                        }
                        Ok(())
                    },
                )
                .map_err(Failure::Pk)?;
                if binding.dv_enabled {
                    cache
                        .require_dv(&mut work, &mut || {
                            checkpoint().map_err(Cause::Consumer)?;
                            if scope.context.is_cancelled() {
                                return Err(Cause::Canceled);
                            }
                            Ok(())
                        })
                        .map_err(Failure::Pk)?;
                }
                work.charge(
                    super::pk_dv::WORDS * size_of::<u64>() + size_of::<[u8; 16]>() + 1,
                    &mut || {
                        checkpoint().map_err(Cause::Consumer)?;
                        if scope.context.is_cancelled() {
                            return Err(Cause::Canceled);
                        }
                        Ok(())
                    },
                )
                .map_err(Failure::Pk)?;
                Ok(Box::new(PkState {
                    cache,
                    mapping: None,
                    work,
                    dv_mask: super::pk_dv::Mask::empty(),
                    dv_versions: [0; 16],
                    dv_headers_done: false,
                    next_row: 0,
                    sealed: false,
                    _storage: state_storage,
                }))
            })();
            match result {
                Ok(state) => Some(state),
                Err(cause) => return Err(error(cause, error_storage, &scope)),
            }
        } else {
            None
        };
        let first = scope.files.start;
        let scan = Scan {
            cursor: None,
            link: link.clone(),
            scope,
            schema: Arc::clone(&schema),
            execution,
            working,
            checkpoint,
            batch_rows: batch_rows.clamp(1, MAX_BATCH_ROWS),
            file: first,
            mapping: Mapping::default(),
            stopped: false,
            pk,
            pk_finished: false,
            error_storage: Some(error_storage),
            _storage: storage,
        };
        Ok(Box::new(scan))
    }
}
struct Scan {
    cursor: Option<Cursor>,
    link: ScopeLink,
    scope: Arc<ReadScope>,
    schema: Arc<SchemaOwner>,
    execution: ExecutionTableReads,
    working: QueryWorkingOwner,
    checkpoint: ScanCheckpoint,
    batch_rows: usize,
    file: usize,
    mapping: Mapping,
    stopped: bool,
    pk: Option<Box<PkState>>,
    pk_finished: bool,
    error_storage: Option<WorkingLease>,
    _storage: WorkingLease,
}
impl Scan {
    fn next_batch(&mut self) -> Result<Option<RecordBatch>, Failure> {
        {
            if self.pk_finished {
                return Ok(None);
            }
            if self.pk.is_some() {
                return self.next_pk_batch();
            }
        }
        loop {
            (self.checkpoint)().map_err(|cause| Failure::Cause(Cause::Consumer(cause)))?;
            if self.scope.context.is_cancelled() {
                return Err(Failure::Cause(Cause::Canceled));
            }
            let bindings = rows(&self.scope.session).map_err(|_| Failure::Schema)?;
            if let Some(cursor) = &mut self.cursor {
                match cursor.next() {
                    Some(Ok(batch)) => {
                        return reorder_and_forward(
                            batch.into_parts(),
                            &self.mapping,
                            Arc::clone(&self.schema.schema),
                            self.scope.session.inspection.schema(),
                            &self.scope.session.inspection.entries
                                [bindings.files[self.file].entry_index]
                                .partition,
                            &self.working,
                            &self.checkpoint,
                        )
                        .map(Some);
                    }
                    Some(Err(cause)) => return Err(Failure::Physical(cause)),
                    None => {
                        let declared = bindings.files[self.file].declared_rows;
                        if !cursor.is_complete()
                            || declared.is_some_and(|n| n != cursor.stats().rows as u64)
                        {
                            return Err(Failure::Rows);
                        }
                        self.cursor = None;
                        self.file += 1;
                    }
                }
            } else {
                if self.file >= self.scope.files.end {
                    return Ok(None);
                }
                let (prepared, control) = self.prepare_file(&bindings.files[self.file])?;
                self.mapping = schema_mapping(
                    prepared.schema(),
                    self.scope.session.inspection.schema(),
                    &bindings.columns,
                )?;
                self.cursor = Some(
                    prepared
                        .reader(
                            &self.mapping.selected[..self.mapping.selected_count],
                            self.batch_rows,
                            control,
                        )
                        .map_err(Failure::Physical)?,
                );
            }
        }
    }
    fn prepare_file(
        &self,
        binding: &DataBinding,
    ) -> Result<
        (
            prisena_parquet_admission::physical::RangePreparedParquet<Source, WorkingLease, ()>,
            Control,
        ),
        Failure,
    > {
        if binding.declared_size > MAX_FILE_EXTENT {
            return Err(Failure::Physical(PhysicalError::Limit("range file extent")));
        }
        let source = Source {
            scope: self.link.clone(),
            reads: self.execution.clone(),
            member: binding.member,
            length: binding.witness.length,
        };
        let mut control = Control {
            scope: self.link.clone(),
            checkpoint: Arc::clone(&self.checkpoint),
            working: self.working.clone(),
        };
        let prepared = prepare_ranges(source, (), RangeLimits::bounded_columns(), &mut control)
            .map_err(Failure::Physical)?;
        Ok((prepared, control))
    }
    fn next_pk_batch(&mut self) -> Result<Option<RecordBatch>, Failure> {
        let mut pk = self.pk.take().ok_or(Failure::Schema)?;
        let result = (|| {
            let scope = Arc::clone(&self.scope);
            let checkpoint = Arc::clone(&self.checkpoint);
            let mut check = || {
                checkpoint().map_err(Cause::Consumer)?;
                if scope.context.is_cancelled() {
                    return Err(Cause::Canceled);
                }
                Ok(())
            };
            if !pk.sealed {
                let RowAdmission::PrimaryKey(binding) = &scope.session.rows else {
                    return Err(Failure::Schema);
                };
                if binding.dv_enabled && !pk.dv_headers_done {
                    let context = super::pk_dv::Context {
                        input: &scope.session.source,
                        reads: &self.execution,
                        job: &scope.context,
                    };
                    for ordinal in 0..binding.dv_payload_count {
                        let payload = binding.dv_payloads[ordinal]
                            .as_ref()
                            .ok_or(Failure::Schema)?;
                        pk.dv_versions[ordinal] = super::pk_dv::read_version(
                            &context,
                            payload.member,
                            payload.declared_size,
                            &mut pk.work,
                            &mut check,
                        )
                        .map_err(dv_failure)?;
                    }
                    pk.dv_headers_done = true;
                }
                loop {
                    pk.work.charge(1, &mut check).map_err(Failure::Pk)?;
                    let bindings = rows(&self.scope.session).map_err(|_| Failure::Schema)?;
                    let RowAdmission::PrimaryKey(binding) = &self.scope.session.rows else {
                        return Err(Failure::Schema);
                    };
                    // self.file is the visit position; provenance always uses the
                    // original binding index, including EOF/observer events.
                    let actual_file = if self.file < bindings.files.len() {
                        binding.file_order[self.file]
                    } else {
                        bindings.files.len()
                    };
                    if self.file > bindings.files.len()
                        || (self.file < bindings.files.len() && actual_file >= bindings.files.len())
                    {
                        return Err(Failure::Schema);
                    }
                    if let Some(cursor) = &mut self.cursor {
                        match cursor.next() {
                            Some(Ok(batch)) => {
                                let mapping = &pk.mapping.as_ref().ok_or(Failure::Schema)?.mapping;
                                let input = LeasedBatch::from_parts(batch.into_parts());
                                let partition = super::pk_sources::decode_partition(
                                    self.scope.session.inspection.schema(),
                                    &self.scope.session.inspection.entries
                                        [bindings.files[actual_file].entry_index]
                                        .partition,
                                    &mut pk.work,
                                    &mut check,
                                )
                                .map_err(Failure::Pk)?;
                                pk.cache
                                    .ingest_mapped(
                                        input,
                                        mapping,
                                        partition.values(),
                                        actual_file,
                                        &mut pk.work,
                                        &mut check,
                                    )
                                    .map_err(Failure::Pk)?;
                            }
                            Some(Err(cause)) => return Err(Failure::Physical(cause)),
                            None => {
                                if !cursor.is_complete() {
                                    return Err(Failure::Rows);
                                }
                                let actual_rows = cursor.stats().rows as u64;
                                pk.cache
                                    .complete_file(
                                        actual_file,
                                        actual_rows,
                                        bindings.files[actual_file].declared_rows,
                                        &mut pk.work,
                                        &mut check,
                                    )
                                    .map_err(Failure::Pk)?;
                                self.cursor = None;
                                pk.mapping = None;
                                #[cfg(feature = "test-support")]
                                if let Some(observer) = self
                                    .scope
                                    .session
                                    .private_pk_after_file_eof
                                    .as_ref()
                                    .and_then(Weak::upgrade)
                                {
                                    observer(super::PrivatePkTestEvent::FileEof {
                                        file: actual_file,
                                        actual_rows,
                                    });
                                }
                                if binding.dv_enabled {
                                    if let Some(range) = binding.dv_ranges[actual_file] {
                                        if range.file_entry
                                            != bindings.files[actual_file].entry_index
                                            || range.payload >= binding.dv_payload_count
                                        {
                                            return Err(Failure::Schema);
                                        }
                                        let payload = binding.dv_payloads[range.payload]
                                            .as_ref()
                                            .ok_or(Failure::Schema)?;
                                        let context = super::pk_dv::Context {
                                            input: &scope.session.source,
                                            reads: &self.execution,
                                            job: &scope.context,
                                        };
                                        super::pk_dv::read_mask(
                                            &context,
                                            super::pk_dv::Frame {
                                                member: payload.member,
                                                member_length: payload.declared_size,
                                                offset: range.offset,
                                                body: range.declared_body_bytes,
                                                cardinality: range.declared_cardinality,
                                            },
                                            pk.dv_versions[range.payload],
                                            actual_rows,
                                            &mut pk.dv_mask,
                                            &mut pk.work,
                                            &mut check,
                                        )
                                        .map_err(dv_failure)?;
                                        pk.cache
                                            .apply_file_mask(
                                                actual_file,
                                                Some(pk.dv_mask.words()),
                                                &mut pk.work,
                                                &mut check,
                                            )
                                            .map_err(Failure::Pk)?;
                                    } else {
                                        // Known-unmapped comes only from complete association.
                                        pk.cache
                                            .apply_file_mask(
                                                actual_file,
                                                None,
                                                &mut pk.work,
                                                &mut check,
                                            )
                                            .map_err(Failure::Pk)?;
                                    }
                                }
                                self.file += 1;
                            }
                        }
                    } else {
                        if self.file == bindings.files.len() {
                            break;
                        }
                        let (prepared, control) =
                            self.prepare_file(&bindings.files[actual_file])?;
                        let RowAdmission::PrimaryKey(binding) = &self.scope.session.rows else {
                            return Err(Failure::Schema);
                        };
                        let original = self
                            .scope
                            .session
                            .inspection
                            .schemas
                            .get(binding.file_schemas[actual_file])
                            .ok_or(Failure::Schema)?;
                        if original.schema.id
                            != self.scope.session.inspection.entries
                                [bindings.files[actual_file].entry_index]
                                .file
                                .schema_id
                        {
                            return Err(Failure::Schema);
                        }
                        let bound = super::pk_mapping::bind_file(
                            prepared.schema(),
                            self.scope.session.inspection.schema(),
                            &original.schema,
                            binding.key_field_index,
                            binding.stored_key_field_id,
                            &mut pk.work,
                            &mut check,
                        )
                        .map_err(|error| match error {
                            super::pk_mapping::Error::Interrupted(cause) => Failure::Cause(cause),
                            super::pk_mapping::Error::Work => {
                                Failure::Pk(super::pk_cache::Error::Limit("work"))
                            }
                            super::pk_mapping::Error::Schema | super::pk_mapping::Error::Limit => {
                                Failure::Schema
                            }
                        })?;
                        pk.work
                            .charge(bound.mapping.target_count, &mut check)
                            .map_err(Failure::Pk)?;
                        if &bound.columns[..bound.mapping.target_count] != pk.cache.columns()
                            || bound.user_sequence != binding.user_sequence
                        {
                            return Err(Failure::Schema);
                        }
                        self.cursor = Some(
                            prepared
                                .reader_with_flat_signed_int8(
                                    &bound.selected[..bound.mapping.selected_count],
                                    super::pk_output::BATCH,
                                    control,
                                )
                                .map_err(Failure::Physical)?,
                        );
                        pk.mapping = Some(bound);
                    }
                }
                pk.cache
                    .finish(&mut pk.work, &mut check)
                    .map_err(Failure::Pk)?;
                pk.sealed = true;
            }
            let total = pk.cache.winner_count().ok_or(Failure::Schema)?;
            if pk.next_row == total {
                return Ok(None);
            }
            let count = super::pk_output::BATCH.min(total - pk.next_row);
            let batch = super::pk_output::build(
                &pk.cache,
                pk.next_row,
                count,
                Arc::clone(&self.schema.schema),
                &self.working,
                &mut pk.work,
                &mut check,
            )
            .map_err(Failure::Pk)?;
            pk.next_row = pk
                .next_row
                .checked_add(batch.num_rows())
                .ok_or(Failure::Rows)?;
            Ok(Some(batch))
        })();
        if result.is_ok() && pk.sealed && pk.cache.winner_count() == Some(pk.next_row) {
            // Output copies own independent original W; cache has no remaining
            // aliases and retires before producer/source/runtime quiescence.
            self.pk_finished = true;
            drop(pk);
        } else {
            self.pk = Some(pk);
        }
        result
    }
}
impl Iterator for Scan {
    type Item = QueryResult<RecordBatch>;
    fn next(&mut self) -> Option<Self::Item> {
        if self.stopped {
            return None;
        }
        match self.next_batch() {
            Ok(Some(batch)) => Some(Ok(batch)),
            Ok(None) => {
                self.stopped = true;
                None
            }
            Err(cause) => {
                self.stopped = true;
                self.cursor = None;
                Some(Err(match self.error_storage.take() {
                    Some(storage) => error(cause, storage, &self.scope),
                    None => DataFusionError::Shared(Arc::clone(&self.schema.fallback)),
                }))
            }
        }
    }
}
#[derive(Clone, Copy)]
struct Mapping {
    logical: [usize; MAX_COLUMNS],
    partition: [usize; MAX_COLUMNS],
    selected: [usize; MAX_COLUMNS],
    logical_count: usize,
    selected_count: usize,
}
impl Default for Mapping {
    fn default() -> Self {
        Self {
            logical: [PARTITION_COLUMN; MAX_COLUMNS],
            partition: [PARTITION_COLUMN; MAX_COLUMNS],
            selected: [0; MAX_COLUMNS],
            logical_count: 0,
            selected_count: 0,
        }
    }
}
fn schema_mapping(
    schema: &SchemaDescriptor,
    logical_schema: &json::Schema,
    columns: &[ColumnBinding],
) -> Result<Mapping, Failure> {
    let root = schema.root_schema();
    if root.is_primitive() || columns.is_empty() || columns.len() > MAX_COLUMNS {
        return Err(Failure::Schema);
    }
    let fields = root.get_fields();
    if fields.len() != columns.len() || schema.num_columns() != fields.len() {
        return Err(Failure::Schema);
    }
    let mut mapping = Mapping {
        logical_count: columns.len(),
        ..Default::default()
    };
    let mut physical_partition = [false; MAX_COLUMNS];
    for (logical, column) in columns.iter().enumerate() {
        let declared = logical_schema
            .fields
            .get(column.field_index)
            .ok_or(Failure::Schema)?;
        let mut found = None;
        for (physical, field) in fields.iter().enumerate() {
            let info = field.get_basic_info();
            if !field.is_primitive() || !info.has_id() || !info.has_repetition() {
                return Err(Failure::Schema);
            }
            if info.id() == declared.id {
                if found.is_some()
                    || info.name() != declared.name
                    || (info.repetition() == Repetition::OPTIONAL) != column.nullable
                    || info.repetition() == Repetition::REPEATED
                {
                    return Err(Failure::Schema);
                }
                let expected = match column.kind {
                    ScalarKind::Boolean => PhysicalType::BOOLEAN,
                    ScalarKind::Int => PhysicalType::INT32,
                    ScalarKind::BigInt => PhysicalType::INT64,
                    ScalarKind::String => PhysicalType::BYTE_ARRAY,
                };
                if field.get_physical_type() != expected {
                    return Err(Failure::Schema);
                }
                match column.kind {
                    ScalarKind::String
                        if !matches!(info.logical_type_ref(), Some(LogicalType::String))
                            || info.converted_type() != ConvertedType::UTF8 =>
                    {
                        return Err(Failure::Schema);
                    }
                    ScalarKind::String => {}
                    _ if info.logical_type_ref().is_some()
                        || info.converted_type() != ConvertedType::NONE =>
                    {
                        return Err(Failure::Schema);
                    }
                    _ => {}
                }
                found = Some(physical);
            }
        }
        let physical = found.ok_or(Failure::Schema)?;
        if let Some(key) = logical_schema
            .partition_keys
            .iter()
            .position(|name| *name == declared.name)
        {
            mapping.partition[logical] = key;
            physical_partition[physical] = true;
        } else {
            mapping.logical[logical] = physical;
        }
    }
    for (physical, is_partition) in physical_partition[..fields.len()].iter().enumerate() {
        if !is_partition {
            mapping.selected[mapping.selected_count] = physical;
            mapping.selected_count += 1;
        }
    }
    if mapping.selected_count == 0 {
        return Err(Failure::Schema);
    }
    for position in &mut mapping.logical[..mapping.logical_count] {
        if *position != PARTITION_COLUMN {
            *position = mapping.selected[..mapping.selected_count]
                .iter()
                .position(|physical| *physical == *position)
                .ok_or(Failure::Schema)?;
        }
    }
    Ok(mapping)
}
fn scan_storage_bytes() -> Result<usize, AdapterFailure> {
    add(
        add(size_of::<Scan>(), mul(MAX_COLUMNS, size_of::<ArrayRef>())?)?,
        add(PARTITION_TEMP_BYTES, partition::working_storage_bytes())?,
    )
}
struct ReorderHold<L> {
    columns: Vec<ArrayRef>,
    original: Option<RecordBatch>,
    physical: Option<L>,
    constants: Option<WorkingLease>,
}
fn reorder_and_forward<L: Send + Sync + 'static>(
    (original, first_row, lease): (RecordBatch, u64, L),
    mapping: &Mapping,
    logical: SchemaRef,
    schema: &json::Schema,
    partition_wire: &[u8],
    working: &QueryWorkingOwner,
    checkpoint: &ScanCheckpoint,
) -> Result<RecordBatch, Failure> {
    let mut hold = ReorderHold {
        columns: Vec::new(),
        original: Some(original),
        physical: Some(lease),
        constants: None,
    };
    let mut options = partition::Options::default();
    if let Some(value) = schema.options.get("partition.default-name") {
        options.default_name = value;
    }
    if schema
        .options
        .get("partition.legacy-name")
        .is_some_and(|value| value == "false")
    {
        options.legacy_name = false;
    }
    // This temporary result/working storage was paid by Scan before entry.
    let partition = partition::decode(
        schema,
        partition_wire,
        options,
        partition::Limits {
            max_schema_fields: MAX_COLUMNS,
            max_fields: 30,
            ..Default::default()
        },
        || checkpoint().map_err(Cause::Consumer),
    )
    .map_err(|error| match error {
        partition::Error::Interrupted(cause) => Failure::Cause(cause),
        _ => Failure::Schema,
    })?;
    let rows = hold.original.as_ref().ok_or(Failure::Schema)?.num_rows();
    if rows > MAX_BATCH_ROWS
        || hold.original.as_ref().ok_or(Failure::Schema)?.num_columns() != mapping.selected_count
        || mapping.logical_count != logical.fields().len()
    {
        return Err(Failure::Schema);
    }
    let mut constant_bytes: usize = 0;
    for (logical_index, &key) in mapping.partition[..mapping.logical_count]
        .iter()
        .enumerate()
    {
        if key != PARTITION_COLUMN {
            let value = partition.values().get(key).ok_or(Failure::Schema)?;
            constant_bytes = constant_bytes
                .checked_add(constant_array_bytes(
                    logical.fields()[logical_index].data_type(),
                    *value,
                    rows,
                )?)
                .ok_or(Failure::Allocation)?;
        }
    }
    if constant_bytes > MAX_CONSTANT_BYTES {
        return Err(Failure::Allocation);
    }
    hold.constants = Some(
        working
            .reserve(constant_bytes)
            .map_err(|cause| Failure::Cause(Cause::Funding(cause)))?,
    );
    hold.columns
        .try_reserve_exact(mapping.logical_count)
        .map_err(|_| Failure::Allocation)?;
    if hold.columns.capacity() != mapping.logical_count {
        return Err(Failure::Allocation);
    }
    for logical_index in 0..mapping.logical_count {
        checkpoint().map_err(|cause| Failure::Cause(Cause::Consumer(cause)))?;
        let key = mapping.partition[logical_index];
        let array = if key == PARTITION_COLUMN {
            Arc::clone(
                hold.original
                    .as_ref()
                    .ok_or(Failure::Schema)?
                    .columns()
                    .get(mapping.logical[logical_index])
                    .ok_or(Failure::Schema)?,
            )
        } else {
            constant_array(
                logical.fields()[logical_index].data_type(),
                *partition.values().get(key).ok_or(Failure::Schema)?,
                rows,
            )?
        };
        hold.columns.push(array);
    }
    let reordered = RecordBatch::try_new(logical.clone(), std::mem::take(&mut hold.columns))
        .map_err(|_| Failure::Schema)?;
    drop(hold.original.take());
    let lease = OutputLease {
        _physical: hold.physical.take().ok_or(Failure::Schema)?,
        _constants: hold.constants.take().ok_or(Failure::Schema)?,
    };
    let (batch, _) = append_arrays::forward(
        LeasedBatch::from_parts((reordered, first_row, lease)),
        logical,
        working,
    )
    .map_err(Failure::Forward)?;
    Ok(batch)
}
fn arrow_buffer_bytes() -> Result<usize, Failure> {
    // Same selected Arrow59.3 private Bytes upper and optional inline pool lock
    // as append_arrays. Buffer::from_vec needs one such Arc, no bytes::Owned.
    arc_bytes::<([usize; 6], Mutex<Option<Arc<dyn MemoryPool>>>)>().map_err(|_| Failure::Allocation)
}
fn constant_array_bytes(
    kind: &DataType,
    value: partition::Value<'_>,
    rows: usize,
) -> Result<usize, Failure> {
    if rows > MAX_BATCH_ROWS {
        return Err(Failure::Schema);
    }
    let null = matches!(value, partition::Value::Null);
    let (mut bytes, buffers) = match (kind, value) {
        (DataType::Boolean, partition::Value::Boolean(_) | partition::Value::Null) => (
            arc_bytes::<BooleanArray>()
                .map_err(|_| Failure::Allocation)?
                .checked_add(rows.div_ceil(8)),
            1,
        ),
        (DataType::Int32, partition::Value::Int(_) | partition::Value::Null) => (
            arc_bytes::<Int32Array>()
                .map_err(|_| Failure::Allocation)?
                .checked_add(rows * 4),
            1,
        ),
        (DataType::Int64, partition::Value::BigInt(_) | partition::Value::Null) => (
            arc_bytes::<Int64Array>()
                .map_err(|_| Failure::Allocation)?
                .checked_add(rows * 8),
            1,
        ),
        (DataType::Utf8, partition::Value::String(text)) => (
            arc_bytes::<StringArray>()
                .map_err(|_| Failure::Allocation)?
                .checked_add((rows + 1) * 4)
                .and_then(|n| {
                    text.len()
                        .checked_mul(rows)
                        .and_then(|values| n.checked_add(values))
                }),
            2,
        ),
        (DataType::Utf8, partition::Value::Null) => (
            arc_bytes::<StringArray>()
                .map_err(|_| Failure::Allocation)?
                .checked_add((rows + 1) * 4),
            2,
        ),
        _ => return Err(Failure::Schema),
    };
    if null {
        bytes = bytes.and_then(|n| n.checked_add(rows.div_ceil(8)));
    }
    bytes
        .and_then(|n| {
            arrow_buffer_bytes().ok().and_then(|control| {
                control
                    .checked_mul(buffers + usize::from(null))
                    .and_then(|controls| n.checked_add(controls))
            })
        })
        .ok_or(Failure::Allocation)
}
fn vector<T: Clone>(value: T, count: usize) -> Result<Vec<T>, Failure> {
    let mut values = Vec::new();
    values
        .try_reserve_exact(count)
        .map_err(|_| Failure::Allocation)?;
    if values.capacity() != count {
        return Err(Failure::Allocation);
    }
    values.resize(count, value);
    Ok(values)
}
fn constant_array(
    kind: &DataType,
    value: partition::Value<'_>,
    rows: usize,
) -> Result<ArrayRef, Failure> {
    let nulls = if matches!(value, partition::Value::Null) {
        Some(NullBuffer::new(BooleanBuffer::new(
            Buffer::from_vec(vector(0_u8, rows.div_ceil(8))?),
            0,
            rows,
        )))
    } else {
        None
    };
    Ok(match (kind, value) {
        (DataType::Boolean, partition::Value::Boolean(value)) => Arc::new(BooleanArray::new(
            BooleanBuffer::new(
                Buffer::from_vec(vector(if value { 255_u8 } else { 0 }, rows.div_ceil(8))?),
                0,
                rows,
            ),
            nulls,
        )),
        (DataType::Boolean, partition::Value::Null) => Arc::new(BooleanArray::new(
            BooleanBuffer::new(Buffer::from_vec(vector(0_u8, rows.div_ceil(8))?), 0, rows),
            nulls,
        )),
        (DataType::Int32, partition::Value::Int(value)) => Arc::new(Int32Array::new(
            ScalarBuffer::from(vector(value, rows)?),
            nulls,
        )),
        (DataType::Int32, partition::Value::Null) => Arc::new(Int32Array::new(
            ScalarBuffer::from(vector(0_i32, rows)?),
            nulls,
        )),
        (DataType::Int64, partition::Value::BigInt(value)) => Arc::new(Int64Array::new(
            ScalarBuffer::from(vector(value, rows)?),
            nulls,
        )),
        (DataType::Int64, partition::Value::Null) => Arc::new(Int64Array::new(
            ScalarBuffer::from(vector(0_i64, rows)?),
            nulls,
        )),
        (DataType::Utf8, partition::Value::String(_) | partition::Value::Null) => {
            let text = match value {
                partition::Value::String(text) => text,
                _ => "",
            };
            let bytes = text.len().checked_mul(rows).ok_or(Failure::Allocation)?;
            let mut offsets = vector(0_i32, rows + 1)?;
            let mut values = Vec::new();
            values
                .try_reserve_exact(bytes)
                .map_err(|_| Failure::Allocation)?;
            if values.capacity() != bytes {
                return Err(Failure::Allocation);
            }
            for row in 0..rows {
                values.extend_from_slice(text.as_bytes());
                offsets[row + 1] = i32::try_from(values.len()).map_err(|_| Failure::Allocation)?;
            }
            Arc::new(
                StringArray::try_new(
                    OffsetBuffer::new(offsets.into()),
                    Buffer::from_vec(values),
                    nulls,
                )
                .map_err(|_| Failure::Schema)?,
            )
        }
        _ => return Err(Failure::Schema),
    })
}

#[cfg(test)]
#[path = "append_read_tests.rs"]
mod tests;
