//! Projection-aware native rows for one Query. The outer provider sees the
//! actual native ordinals; the shared producer owns backpressure and drain.
//! User SQL, predicates and SQL LIMIT remain DataFusion-owned.
use std::cell::RefCell;
use std::fmt;
use std::mem::size_of;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use datafusion::arrow::datatypes::{Schema, SchemaRef};
use datafusion::arrow::record_batch::RecordBatch;
use datafusion::catalog::streaming::StreamingTable;
use datafusion::catalog::{Session, TableProvider};
use datafusion::error::{DataFusionError, Result as EngineResult};
use datafusion::execution::TaskContext;
use datafusion::logical_expr::{Expr, TableType};
use datafusion::physical_plan::streaming::PartitionStream;
use datafusion::physical_plan::streaming::StreamingTableExec;
use datafusion::physical_plan::{ExecutionPlan, SendableRecordBatchStream};
use prisena_duckdb::{
    Error as LeafError, ErrorCode, OperationControl, ScanAccount, ScanCursor, ScanLimits,
    ScanStopHandle, TableId,
};
use prisena_format_worker_runtime::{AdapterFailure, JobExecutionContext};
use prisena_plugin_sdk::adapter::{
    GuardFuture, QueryCatalog, QueryTableGuard, RetainedValueOwner, SchemaQueryTable,
};
use prisena_plugin_sdk::blocking_source::{
    BlockingBatchSource, BlockingBatches, ScanCheckpoint, SourceDrain,
    funded_blocking_batch_source, funded_source_declaration_bytes,
    funded_source_execution_control_bytes,
};
use prisena_plugin_sdk::plugin_support::query_revision;
use prisena_plugin_sdk::query_funding::{PlanningLease, QueryPlanningOwner, QueryWorkingOwner};
use prisena_plugin_sdk::session_store::CoveredSession;

use super::query_catalog::{eligible_table, validate_catalog};
use super::query_resources::{
    MAX_COLUMNS, MAX_EXECUTIONS, MAX_PLANS, NATIVE_MUTEX_BYTES, ValueRegistry, arc_bytes,
    budget_error, checked_sum,
};
use super::{DuckDbSession, leaf_failure};

// Cooperative only: native C++ calls can overrun this deadline. It never
// changes the explicitly unqualified native heap/physical-read boundary.
const SCAN_TIME: Duration = Duration::from_secs(30);
const FINAL_FENCE_TIME: Duration = Duration::from_secs(10);
const FAILURE_BYTES: usize = 2 * 96 + 2048;
const REVISION_BYTES: usize = 4 * 4096 + 256;

fn row_failure(error: LeafError) -> AdapterFailure {
    if error.code == ErrorCode::DeadlineExceeded {
        AdapterFailure::new("duckdbDeadlineExceeded", "duckdb-rows")
    } else {
        leaf_failure(error)
    }
}

struct ReadGate {
    context: Option<JobExecutionContext>,
}
impl ReadGate {
    fn job(context: JobExecutionContext) -> Self {
        Self {
            context: Some(context),
        }
    }
    // Focused provider tests still use the real native/SDK source witnesses.
    // This does not construct a Job or claim Host/Worker admission.
    #[cfg(test)]
    fn fixture() -> Self {
        Self { context: None }
    }
    fn before(&self) -> Result<(), AdapterFailure> {
        match &self.context {
            Some(context) => context.authorize_read_attempt(),
            None => Ok(()),
        }
    }
    fn after(&self) -> Result<(), AdapterFailure> {
        match &self.context {
            Some(context) => context.admit_read_completion(),
            None => Ok(()),
        }
    }
}

struct Registrations {
    drains: [Option<SourceDrain>; MAX_PLANS],
    plans: usize,
    stops: [Option<ScanStopHandle>; MAX_EXECUTIONS],
    executions: usize,
}
#[derive(Clone)]
enum SourceFailure {
    Admission(AdapterFailure),
    Native(LeafError),
}
fn record_source_failure(
    stopped: &AtomicBool,
    first: &Mutex<Option<SourceFailure>>,
    failure: SourceFailure,
) {
    // The native cancellation flag is this SourceState's internal stop flag.
    // A producer arriving after stop must not replace the error that caused
    // shutdown with its own cooperative aftermath. Actual Job cancellation is
    // an Admission failure and the final Job fence still has first priority.
    let cooperative_stop = stopped.load(Ordering::Acquire)
        && match &failure {
            SourceFailure::Admission(failure) => {
                failure.code == "querySourceClosed" && failure.subject == "duckdb"
            }
            SourceFailure::Native(error) => error.code == ErrorCode::Cancelled,
        };
    if !cooperative_stop
        && let Ok(mut first) = first.lock()
        && first.is_none()
    {
        *first = Some(failure);
    }
}
fn source_failure(
    final_failure: Option<AdapterFailure>,
    first: &Mutex<Option<SourceFailure>>,
) -> Option<AdapterFailure> {
    final_failure.or_else(|| {
        first.lock().ok().and_then(|first| {
            first.as_ref().map(|failure| match failure {
                SourceFailure::Admission(failure) => failure.clone(),
                SourceFailure::Native(error) => row_failure(*error),
            })
        })
    })
}
struct SourceState {
    session: Arc<CoveredSession<DuckDbSession>>,
    gate: ReadGate,
    stopped: AtomicBool,
    registrations: Mutex<Registrations>,
    failure: Mutex<Option<SourceFailure>>,
    _credit: PlanningLease,
}
impl SourceState {
    fn construction_bytes() -> EngineResult<usize> {
        checked_sum([arc_bytes::<Self>()?, 2 * NATIVE_MUTEX_BYTES, FAILURE_BYTES])
    }
    fn new(
        session: Arc<CoveredSession<DuckDbSession>>,
        gate: ReadGate,
        values: &ValueRegistry,
    ) -> EngineResult<Arc<Self>> {
        let credit = values.reserve_planning(Self::construction_bytes()?)?;
        let source = Self {
            session,
            gate,
            stopped: AtomicBool::new(false),
            registrations: Mutex::new(Registrations {
                drains: std::array::from_fn(|_| None),
                plans: 0,
                stops: std::array::from_fn(|_| None),
                executions: 0,
            }),
            failure: Mutex::new(None),
            _credit: credit,
        };
        drop(source.registrations.lock().map_err(|_| budget_error())?);
        drop(source.failure.lock().map_err(|_| budget_error())?);
        Ok(Arc::new(source))
    }
    fn remember(&self, failure: AdapterFailure) -> DataFusionError {
        record_source_failure(
            &self.stopped,
            &self.failure,
            SourceFailure::Admission(failure),
        );
        // The original bounded cause is retained above. The standard engine
        // error envelope is not a second copy of source/native diagnostics.
        DataFusionError::Execution("DuckDB source check failed".into())
    }
    fn native_error(
        &self,
        values: &ValueRegistry,
        index: usize,
        error: LeafError,
    ) -> DataFusionError {
        // The returned owning engine error remains paid even when its
        // cooperative cause is excluded from the original-failure witness.
        record_source_failure(&self.stopped, &self.failure, SourceFailure::Native(error));
        values.native_error(index, error)
    }
    fn before(&self) -> Result<(), AdapterFailure> {
        if self.stopped.load(Ordering::Acquire) {
            return Err(AdapterFailure::new("querySourceClosed", "duckdb"));
        }
        self.gate.before()?;
        self.session.source.ensure_unchanged()
    }
    fn final_witness(&self) -> Result<(), AdapterFailure> {
        self.gate.after()?;
        self.session.source.ensure_unchanged()?;
        let cancelled = AtomicBool::new(false);
        self.session
            .database
            .check_source(&OperationControl {
                deadline: Instant::now() + FINAL_FENCE_TIME,
                cancelled: &cancelled,
                checkpoint: None,
            })
            .map_err(row_failure)
    }
    fn reserve_plan(&self) -> EngineResult<usize> {
        let mut slots = self.registrations.lock().map_err(|_| budget_error())?;
        if self.stopped.load(Ordering::Acquire) || slots.plans == MAX_PLANS {
            return Err(budget_error());
        }
        let index = slots.plans;
        slots.plans += 1;
        Ok(index)
    }
    fn attach_plan(&self, index: usize, drain: SourceDrain) -> EngineResult<()> {
        let mut slots = self.registrations.lock().map_err(|_| budget_error())?;
        if self.stopped.load(Ordering::Acquire) || index >= slots.plans {
            let _ = drain.request_close();
            return Err(budget_error());
        }
        let slot = &mut slots.drains[index];
        if slot.is_some() {
            return Err(budget_error());
        }
        *slot = Some(drain);
        Ok(())
    }
    fn execution(&self) -> EngineResult<usize> {
        let mut slots = self.registrations.lock().map_err(|_| budget_error())?;
        if self.stopped.load(Ordering::Acquire) || slots.executions == MAX_EXECUTIONS {
            return Err(budget_error());
        }
        let index = slots.executions;
        slots.executions += 1;
        Ok(index)
    }
    fn register_stop(&self, index: usize, stop: ScanStopHandle) -> EngineResult<()> {
        let mut slots = self.registrations.lock().map_err(|_| budget_error())?;
        if self.stopped.load(Ordering::Acquire) {
            stop.request_stop();
            return Err(budget_error());
        }
        let slot = slots.stops.get_mut(index).ok_or_else(budget_error)?;
        if slot.is_some() {
            return Err(budget_error());
        }
        *slot = Some(stop);
        Ok(())
    }
    fn unregister_stop(&self, index: usize) {
        if let Ok(mut slots) = self.registrations.lock()
            && let Some(slot) = slots.stops.get_mut(index)
        {
            drop(slot.take());
        }
    }
    fn stop(&self) {
        self.stopped.store(true, Ordering::Release);
        if let Ok(mut slots) = self.registrations.lock() {
            for drain in slots.drains.iter().flatten() {
                let _ = drain.request_close();
            }
            for stop in &mut slots.stops {
                if let Some(stop) = stop.take() {
                    stop.request_stop();
                }
                // Destroy source weak control before the canonical value owner.
            }
        }
    }
    async fn drain(&self) -> Result<(), AdapterFailure> {
        self.stop();
        let drains = {
            let slots = self.registrations.lock().map_err(|_| {
                AdapterFailure::new("queryDrainFailed", "duckdb")
                    .with_static_developer_detail("DuckDB scan registrations are unavailable")
            })?;
            std::array::from_fn::<_, MAX_PLANS, _>(|i| slots.drains[i].clone())
        };
        for drain in drains.into_iter().flatten() {
            drain.close_and_wait().await.map_err(|_| {
                AdapterFailure::new("queryDrainFailed", "duckdb").with_static_developer_detail(
                    "The DuckDB source producer registry could not complete its drain",
                )
            })?;
        }
        self.final_witness()
    }
}

struct Guard {
    source: Arc<SourceState>,
    values: Arc<ValueRegistry>,
    _credit: PlanningLease,
    _collection: PlanningLease,
}
impl QueryTableGuard for Guard {
    fn request_stop(&self) {
        self.source.stop();
    }
    fn retained_value_owner(&self) -> Option<RetainedValueOwner> {
        Some(RetainedValueOwner::from_arc(Arc::clone(&self.values)))
    }
    fn validate_after_execution(&self) -> GuardFuture<'_> {
        Box::pin(self.source.drain())
    }
    fn source_failure(&self) -> Option<AdapterFailure> {
        source_failure(self.source.final_witness().err(), &self.source.failure)
    }
}

#[derive(Clone, Copy)]
struct Projection {
    ordinals: [usize; MAX_COLUMNS],
    len: usize,
}
impl Projection {
    fn new(schema: &Schema, requested: Option<&Vec<usize>>) -> EngineResult<Self> {
        let count = requested.map_or(schema.fields().len(), Vec::len);
        if count > MAX_COLUMNS {
            return Err(budget_error());
        }
        let mut result = Self {
            ordinals: [0; MAX_COLUMNS],
            len: count,
        };
        for (index, ordinal) in result.ordinals[..count].iter_mut().enumerate() {
            *ordinal = requested.map_or(index, |p| p[index]);
            if *ordinal >= schema.fields().len() {
                return Err(budget_error());
            }
        }
        Ok(result)
    }
    fn as_slice(&self) -> &[usize] {
        &self.ordinals[..self.len]
    }
    fn schema_bytes(&self) -> EngineResult<usize> {
        checked_sum([
            arc_bytes::<Schema>()?,
            2 * self.len * size_of::<usize>(),
            2 * size_of::<usize>(),
        ])
    }
}

struct Provider {
    schema: SchemaRef,
    table: TableId,
    source: Arc<SourceState>,
    values: Arc<ValueRegistry>,
    _credit: PlanningLease,
}
impl fmt::Debug for Provider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("DuckDbStoredBaseTable")
    }
}
#[async_trait]
impl TableProvider for Provider {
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
        filters: &[Expr],
        limit: Option<usize>,
    ) -> EngineResult<Arc<dyn ExecutionPlan>> {
        if !filters.is_empty() {
            return Err(DataFusionError::Plan(
                "DuckDB source does not accept pushed filters".into(),
            ));
        }
        self.source.before().map_err(|e| self.source.remember(e))?;
        let plan_slot = self.source.reserve_plan()?;
        let projection = Projection::new(&self.schema, projection)?;
        let schema_credit = self.values.reserve_planning(projection.schema_bytes()?)?;
        // Exact admitted capacity, rather than a fallible-iterator collect
        // whose Vec growth could exceed the projection's cardinality.
        let mut fields = Vec::with_capacity(projection.len);
        for &ordinal in projection.as_slice() {
            fields.push(Arc::clone(&self.schema.fields()[ordinal]));
        }
        let schema = Arc::new(Schema::new(fields));
        self.values
            .keep_schema(Arc::clone(&schema), schema_credit, false)?;
        let input = FactoryInput {
            table: self.table,
            projection,
            source: Arc::clone(&self.source),
            values: Arc::clone(&self.values),
        };
        make_plan(input, schema, state, limit, plan_slot).await
    }
}

struct FactoryInput {
    table: TableId,
    projection: Projection,
    source: Arc<SourceState>,
    values: Arc<ValueRegistry>,
}
struct Partition {
    source: BlockingBatchSource,
    schema: SchemaRef,
    _credit: PlanningLease,
}
impl fmt::Debug for Partition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("DuckDbFundedPartition")
    }
}
impl PartitionStream for Partition {
    fn schema(&self) -> &SchemaRef {
        &self.schema
    }
    fn execute(&self, context: Arc<TaskContext>) -> SendableRecordBatchStream {
        self.source.execute(context)
    }
}

fn execution_bytes() -> EngineResult<(usize, usize)> {
    let external = checked_sum([size_of::<Rows>(), ValueRegistry::error_bytes()?])?;
    let working = checked_sum([
        ScanLimits::default()
            .working_bytes()
            .map_err(|_| budget_error())?,
        funded_source_execution_control_bytes().map_err(|_| budget_error())?,
        external,
    ])?;
    Ok((working, external))
}
async fn make_plan(
    input: FactoryInput,
    schema: SchemaRef,
    state: &dyn Session,
    limit: Option<usize>,
    plan_slot: usize,
) -> EngineResult<Arc<dyn ExecutionPlan>> {
    let values = Arc::clone(&input.values);
    let source = Arc::clone(&input.source);
    let factory = move |rows, checkpoint, working| input.start(rows, checkpoint, working);
    let declaration = funded_source_declaration_bytes_of(&factory)?;
    if declaration
        > funded_source_declaration_bytes::<FactoryInput>().map_err(|_| budget_error())?
    {
        return Err(budget_error());
    }
    // The SDK withholds its exact declaration lease internally. Our lease pays
    // only the caller's wrapper/constructor footprint, not duplicate SDK credit.
    let credit = values.reserve_planning(checked_sum([
        arc_bytes::<Partition>()?,
        plan_framework_bytes()?,
    ])?)?;
    let (working, _) = execution_bytes()?;
    let blocking = funded_blocking_batch_source(
        Arc::clone(&schema),
        working,
        values.planning()?.clone(),
        factory,
    )?;
    source.attach_plan(plan_slot, blocking.drain.clone())?;
    let partition = Arc::new(Partition {
        source: blocking,
        schema: Arc::clone(&schema),
        _credit: credit,
    });
    let table = StreamingTable::try_new(schema, vec![partition as Arc<dyn PartitionStream>])?;
    // Original ordinal projection has already reached the leaf. In particular,
    // COUNT(*) uses zero columns and never decodes an unselected large cell.
    table.scan(state, None, &[], limit).await
}
fn funded_source_declaration_bytes_of<F>(_: &F) -> EngineResult<usize> {
    funded_source_declaration_bytes::<F>().map_err(|_| budget_error())
}
fn plan_framework_bytes() -> EngineResult<usize> {
    // Public constructor footprints are prepaid. DataFusion's opaque plan/
    // equivalence/scheduler bookkeeping remains its framework boundary, not a
    // claim that a guessed byte allowance covers every engine allocation.
    checked_sum([
        arc_bytes::<StreamingTableExec>()?,
        2 * size_of::<Arc<dyn PartitionStream>>(),
    ])
}

impl FactoryInput {
    fn start(
        &self,
        batch_rows: usize,
        checkpoint: ScanCheckpoint,
        working: QueryWorkingOwner,
    ) -> EngineResult<BlockingBatches> {
        checkpoint()?;
        self.source.before().map_err(|e| self.source.remember(e))?;
        let source_slot = self.source.execution()?;
        let (_, external) = execution_bytes()?;
        let value_slot = self.values.execution(&working, external)?;
        let limits = ScanLimits {
            batch_rows: batch_rows.min(ScanLimits::default().batch_rows),
            ..ScanLimits::default()
        };
        let leaf_credit = working
            .reserve(limits.working_bytes().map_err(|_| budget_error())?)
            .map_err(|_| budget_error())?;
        let (account, retirement) = ScanAccount::new(limits, leaf_credit)
            .map_err(|e| self.source.native_error(&self.values, value_slot, e))?;
        self.values.attach(value_slot, retirement)?;
        let deadline = Instant::now() + SCAN_TIME;
        let cause = RefCell::new(None);
        let check = || {
            checkpoint()
                .and_then(|_| self.source.before().map_err(|e| self.source.remember(e)))
                .map_err(|error| {
                    *cause.borrow_mut() = Some(error);
                    LeafError::new(ErrorCode::Cancelled, "query-checkpoint")
                })
        };
        let cursor = self.source.session.database.scan(
            self.table,
            self.projection.as_slice(),
            account,
            &OperationControl {
                deadline,
                cancelled: &self.source.stopped,
                checkpoint: Some(&check),
            },
        );
        let cursor = match cursor {
            Ok(cursor) => cursor,
            Err(error) => {
                return Err(cause
                    .into_inner()
                    .unwrap_or_else(|| self.source.native_error(&self.values, value_slot, error)));
            }
        };
        // No native task/fetch has run yet. Register stop before first next().
        let stop = cursor
            .stop_handle()
            .map_err(|e| self.source.native_error(&self.values, value_slot, e))?;
        self.source.register_stop(source_slot, stop)?;
        Ok(Box::new(Rows {
            cursor: Some(cursor),
            source: Arc::clone(&self.source),
            values: Arc::clone(&self.values),
            checkpoint,
            source_slot,
            value_slot,
            deadline,
        }))
    }
}
struct Rows {
    cursor: Option<ScanCursor>,
    source: Arc<SourceState>,
    values: Arc<ValueRegistry>,
    checkpoint: ScanCheckpoint,
    source_slot: usize,
    value_slot: usize,
    deadline: Instant,
}
impl Rows {
    fn close(&mut self) -> EngineResult<()> {
        let result = if let Some(mut cursor) = self.cursor.take() {
            cursor
                .close()
                .map_err(|e| self.source.native_error(&self.values, self.value_slot, e))
        } else {
            Ok(())
        };
        self.source.unregister_stop(self.source_slot);
        result
    }
}
impl Iterator for Rows {
    type Item = EngineResult<RecordBatch>;
    fn next(&mut self) -> Option<Self::Item> {
        let cursor = self.cursor.as_mut()?;
        let cause = RefCell::new(None);
        let check = || {
            (self.checkpoint)()
                .and_then(|_| self.source.before().map_err(|e| self.source.remember(e)))
                .map_err(|error| {
                    *cause.borrow_mut() = Some(error);
                    LeafError::new(ErrorCode::Cancelled, "query-checkpoint")
                })
        };
        let result = cursor.next_batch(&OperationControl {
            deadline: self.deadline,
            cancelled: &self.source.stopped,
            checkpoint: Some(&check),
        });
        let cause = cause.into_inner();
        match result {
            Ok(Some(batch)) => Some(Ok(batch)),
            Ok(None) => self.close().err().map(Err),
            Err(error) => {
                let result = cause.unwrap_or_else(|| {
                    self.source
                        .native_error(&self.values, self.value_slot, error)
                });
                let _ = self.close();
                Some(Err(result))
            }
        }
    }
}
impl Drop for Rows {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

pub(super) fn catalog(
    session: Arc<CoveredSession<DuckDbSession>>,
    context: JobExecutionContext,
    actual_task: &TaskContext,
) -> Result<QueryCatalog, AdapterFailure> {
    context.authorize_read_attempt()?;
    session.source.ensure_unchanged()?;
    validate_catalog(&session.database)?;
    let witness = Arc::clone(&session);
    let gate = context.clone();
    build_catalog(session, ReadGate::job(context), actual_task).map_err(|cause| {
        // Admission errors do not erase a real cancellation/released source or
        // changed original descriptor observed during catalog construction.
        gate.authorize_read_attempt()
            .err()
            .or_else(|| witness.source.ensure_unchanged().err())
            .unwrap_or_else(|| {
                let failure = AdapterFailure::new("duckdbQueryAdmissionFailed", "duckdb");
                match cause {
                    DataFusionError::Plan(_) => failure.with_static_developer_detail(
                        "The complete DuckDB Query catalog could not be represented",
                    ),
                    DataFusionError::ResourcesExhausted(_) => failure.with_static_developer_detail(
                        "Managed admission refused the DuckDB Query catalog",
                    ),
                    _ => failure,
                }
            })
    })
}
fn build_catalog(
    session: Arc<CoveredSession<DuckDbSession>>,
    gate: ReadGate,
    actual_task: &TaskContext,
) -> EngineResult<QueryCatalog> {
    construct_catalog(session, gate, actual_task, ConstructionMode::Normal)
}
enum ConstructionMode {
    Normal,
    #[cfg(test)]
    RefuseAfterTables(usize),
}
#[cfg(test)]
pub(super) fn fixture_catalog(
    session: Arc<CoveredSession<DuckDbSession>>,
    task: &TaskContext,
    refuse_after: Option<usize>,
) -> EngineResult<QueryCatalog> {
    construct_catalog(
        session,
        ReadGate::fixture(),
        task,
        refuse_after.map_or(
            ConstructionMode::Normal,
            ConstructionMode::RefuseAfterTables,
        ),
    )
}
fn construct_catalog(
    session: Arc<CoveredSession<DuckDbSession>>,
    gate: ReadGate,
    actual_task: &TaskContext,
    mode: ConstructionMode,
) -> EngineResult<QueryCatalog> {
    validate_catalog(&session.database).map_err(|_| {
        DataFusionError::Plan("Complete DuckDB Query catalog is unrepresentable".into())
    })?;
    // This pass is allocation-free and refuses unknown whole-table layouts.
    let mut count = 0usize;
    let mut schema_bytes = 0usize;
    let mut name_bytes = 0usize;
    for table in session.database.catalog().tables() {
        if !eligible_table(&table).map_err(|_| budget_error())? {
            continue;
        }
        let bytes = table.scan_schema_bytes().map_err(|_| budget_error())?;
        count = count
            .checked_add(1)
            .filter(|n| *n <= prisena_model::document::MAX_QUERY_CATALOG_TABLES)
            .ok_or_else(budget_error)?;
        schema_bytes = checked_sum([schema_bytes, bytes])?;
        name_bytes = checked_sum([name_bytes, table.schema().len(), table.name().len()])?;
    }
    let plan_max = checked_sum([
        funded_source_declaration_bytes::<FactoryInput>().map_err(|_| budget_error())?,
        arc_bytes::<Partition>()?,
        plan_framework_bytes()?,
        arc_bytes::<Schema>()?,
        2 * MAX_COLUMNS * size_of::<usize>() + 2 * size_of::<usize>(),
    ])?;
    let bytes = checked_sum([
        QueryPlanningOwner::control_bytes().map_err(|_| budget_error())?,
        ValueRegistry::construction_bytes()?,
        SourceState::construction_bytes()?,
        arc_bytes::<Guard>()?,
        schema_bytes,
        name_bytes,
        REVISION_BYTES,
        count
            .checked_mul(size_of::<SchemaQueryTable>() + arc_bytes::<Provider>()?)
            .ok_or_else(budget_error)?,
        MAX_PLANS.checked_mul(plan_max).ok_or_else(budget_error)?,
    ])?;
    let planning = QueryPlanningOwner::admit(actual_task, bytes)?;
    let values = ValueRegistry::new(planning)?;
    let source = SourceState::new(session, gate, &values)?;
    source.before().map_err(|e| source.remember(e))?;
    let collection_credit = values.reserve_planning(checked_sum([
        count * size_of::<SchemaQueryTable>(),
        name_bytes,
        REVISION_BYTES,
    ])?)?;
    let mut construction = Construction {
        tables: Vec::with_capacity(count),
        source,
        values,
        collection: Some(collection_credit),
    };
    for table in construction.source.session.database.catalog().tables() {
        if !eligible_table(&table).map_err(|_| budget_error())? {
            continue;
        }
        let bytes = table.scan_schema_bytes().map_err(|_| budget_error())?;
        let schema_credit = construction.values.reserve_planning(bytes)?;
        let schema = table
            .scan_schema()
            .map_err(|e| construction.source.remember(leaf_failure(e)))?;
        construction
            .values
            .keep_schema(Arc::clone(&schema), schema_credit, true)?;
        let credit = construction
            .values
            .reserve_planning(arc_bytes::<Provider>()?)?;
        construction.tables.push(SchemaQueryTable {
            schema: table.schema().to_owned(),
            table: table.name().to_owned(),
            provider: Arc::new(Provider {
                schema,
                table: table.id(),
                source: Arc::clone(&construction.source),
                values: Arc::clone(&construction.values),
                _credit: credit,
            }),
        });
        match mode {
            ConstructionMode::Normal => {}
            #[cfg(test)]
            ConstructionMode::RefuseAfterTables(count) if construction.tables.len() == count => {
                return Err(budget_error());
            }
            #[cfg(test)]
            ConstructionMode::RefuseAfterTables(_) => {}
        }
    }
    let source_revision = construction.source.session.source.source_revision();
    let revision_id = query_revision(&source_revision);
    construction
        .source
        .final_witness()
        .map_err(|e| construction.source.remember(e))?;
    let guard_credit = construction
        .values
        .reserve_planning(arc_bytes::<Guard>()?)?;
    // Catalog/name storage is kept paid by the guard, whose value fence runs
    // after all catalog/providers/plans have dropped. No source enters values.
    let guard = Arc::new(Guard {
        source: Arc::clone(&construction.source),
        values: Arc::clone(&construction.values),
        _credit: guard_credit,
        _collection: construction.collection.take().ok_or_else(budget_error)?,
    });
    let tables = std::mem::take(&mut construction.tables);
    Ok(QueryCatalog {
        tables,
        source_revision,
        revision_id,
        binding_profile_id: "duckdb-stored-base-v1",
        guard,
    })
}
// Before a binding returns, no producer exists and no provider is externally
// published. Field drop order destroys every temporary schema/name/provider
// alias before the final original P holder. This path cannot rely on a future
// Worker value owner that has not been captured yet.
struct Construction {
    tables: Vec<SchemaQueryTable>,
    source: Arc<SourceState>,
    values: Arc<ValueRegistry>,
    collection: Option<PlanningLease>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use datafusion::arrow::datatypes::{DataType, Field};

    fn late_stop_failures(stopped: &AtomicBool, first: &Mutex<Option<SourceFailure>>) {
        record_source_failure(
            stopped,
            first,
            SourceFailure::Admission(AdapterFailure::new("querySourceClosed", "duckdb")),
        );
        record_source_failure(
            stopped,
            first,
            SourceFailure::Native(LeafError::new(ErrorCode::Cancelled, "native-operation")),
        );
    }

    #[test]
    fn late_cooperative_producer_stop_preserves_the_execution_error_fallback() {
        let stopped = AtomicBool::new(true);
        let first = Mutex::new(None);
        late_stop_failures(&stopped, &first);
        assert!(first.lock().unwrap().is_none());
        assert!(source_failure(None, &first).is_none());
    }

    #[test]
    fn real_cancel_source_change_and_deadline_remain_original_failures_after_stop() {
        for original in [
            SourceFailure::Admission(AdapterFailure::canceled()),
            SourceFailure::Admission(AdapterFailure::new("sourceChanged", "source")),
            SourceFailure::Native(LeafError::new(ErrorCode::SourceChanged, "original-file")),
            SourceFailure::Native(LeafError::new(
                ErrorCode::DeadlineExceeded,
                "native-operation",
            )),
        ] {
            let expected = match &original {
                SourceFailure::Admission(error) => error.clone(),
                SourceFailure::Native(error) => row_failure(*error),
            };
            let stopped = AtomicBool::new(true);
            let first = Mutex::new(None);
            record_source_failure(&stopped, &first, original);
            late_stop_failures(&stopped, &first);
            assert_eq!(source_failure(None, &first), Some(expected));
        }
    }

    #[test]
    fn current_job_cancel_and_final_source_change_keep_their_existing_priority() {
        let stopped = AtomicBool::new(false);
        let first = Mutex::new(None);
        record_source_failure(
            &stopped,
            &first,
            SourceFailure::Native(LeafError::new(
                ErrorCode::DeadlineExceeded,
                "native-operation",
            )),
        );
        stopped.store(true, Ordering::Release);
        late_stop_failures(&stopped, &first);
        // Production supplies final_witness: admit_read_completion checks the
        // actual Job cancellation before the original descriptor source fence.
        // These are result witnesses, not manufactured JobExecutionContexts.
        for final_failure in [
            AdapterFailure::canceled(),
            AdapterFailure::new("sourceChanged", "revision"),
        ] {
            assert_eq!(
                source_failure(Some(final_failure.clone()), &first),
                Some(final_failure)
            );
        }
    }

    #[test]
    fn native_cancel_without_an_internal_stop_is_not_globally_suppressed() {
        let stopped = AtomicBool::new(false);
        let first = Mutex::new(None);
        record_source_failure(
            &stopped,
            &first,
            SourceFailure::Native(LeafError::new(ErrorCode::Cancelled, "native-operation")),
        );
        assert_eq!(
            source_failure(None, &first),
            Some(AdapterFailure::canceled())
        );
    }

    #[test]
    fn native_projection_keeps_zero_columns_duplicates_and_actual_ordinal_order() {
        let schema = Schema::new(vec![
            Field::new("large-unselected", DataType::Utf8, true),
            Field::new("计数", DataType::Int64, true),
        ]);
        assert!(
            Projection::new(&schema, Some(&vec![]))
                .unwrap()
                .as_slice()
                .is_empty()
        );
        assert_eq!(
            Projection::new(&schema, Some(&vec![1, 0, 1]))
                .unwrap()
                .as_slice(),
            &[1, 0, 1]
        );
        assert_eq!(Projection::new(&schema, None).unwrap().as_slice(), &[0, 1]);
        assert!(Projection::new(&schema, Some(&vec![2])).is_err());
        assert!(Projection::new(&schema, Some(&vec![0; MAX_COLUMNS + 1])).is_err());
    }
}
