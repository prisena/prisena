//! A synchronous source iterator as a fresh, memory-admitted DataFusion scan.
//!
//! The format supplies the reader, its frozen bounds and its own Job/source
//! checks. This module owns the blocking producer, one queued batch, consumer
//! cancellation, panic/error termination and the scan's working reservation.

use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use datafusion::arrow::datatypes::SchemaRef;
use datafusion::arrow::record_batch::RecordBatch;
use datafusion::catalog::TableProvider;
use datafusion::catalog::streaming::StreamingTable;
use datafusion::error::{DataFusionError, Result};
use datafusion::execution::TaskContext;
use datafusion::execution::memory_pool::{MemoryConsumer, MemoryReservation};
use datafusion::physical_plan::SendableRecordBatchStream;
use datafusion::physical_plan::stream::{RecordBatchReceiverStream, RecordBatchStreamAdapter};
use datafusion::physical_plan::streaming::PartitionStream;
#[cfg(test)]
use futures_util::StreamExt;
use tokio::sync::{Notify, mpsc};

use crate::local_table::query_reads::{QueryTableReads, TableActivity};
use crate::query_funding::{
    FundingError, PlanningLease, QueryPlanningOwner, QueryWorkingOwner, arc_layout,
};
const CLOSED_ERROR: &str = "Source scan registration is closed";
const CONSUMER_ERROR: &str = "Source scan consumer closed";
const SCHEMA_ERROR: &str = "Source scan returned a different schema";
const BATCH_ERROR: &str = "Source scan exceeded its requested batch size";
const PANIC_ERROR: &str = "Source scan producer panicked";
#[cfg(test)]
thread_local! { static FUNDED_DRIVER_CONSTRUCTIONS:std::cell::Cell<usize>=const {std::cell::Cell::new(0)}; }
#[cfg(test)]
thread_local! { static FUNDED_DECLARATION_INITIALIZATIONS:std::cell::Cell<usize>=const {std::cell::Cell::new(0)}; }

/// The consumer/scope liveness check. A factory combines it with its captured
/// Job/source checks and passes that combined check into its bounded decoder.
pub type ScanCheckpoint = Arc<dyn Fn() -> Result<()> + Send + Sync>;

/// One fresh scan, producing full-schema batches in source order.
pub type BlockingBatches = Box<dyn Iterator<Item = Result<RecordBatch>> + Send>;

trait Factory: Send + Sync {
    fn activity(&self) -> Result<Option<TableActivity>> {
        Ok(None)
    }
    fn admit(&self, context: &TaskContext, bytes: usize) -> Result<ScanOwner>;
    fn batches(
        &self,
        batch_size: usize,
        checkpoint: ScanCheckpoint,
        owner: ScanOwner,
        _task: &Arc<TaskContext>,
    ) -> Result<BlockingBatches>;
}
struct LegacyFactory<F>(F);
impl<F> Factory for LegacyFactory<F>
where
    F: Fn(usize, ScanCheckpoint, SourceWorkingOwner) -> Result<BlockingBatches> + Send + Sync,
{
    fn admit(&self, context: &TaskContext, bytes: usize) -> Result<ScanOwner> {
        // Preserve the existing legacy allocation/admission path, including 0.
        let reservation =
            Arc::new(MemoryConsumer::new("BlockingSourceWorking").register(context.memory_pool()));
        reservation.try_grow(bytes)?;
        Ok(ScanOwner::Legacy(SourceWorkingOwner {
            _reservation: reservation,
        }))
    }
    fn batches(
        &self,
        batch_size: usize,
        checkpoint: ScanCheckpoint,
        owner: ScanOwner,
        _task: &Arc<TaskContext>,
    ) -> Result<BlockingBatches> {
        match owner {
            ScanOwner::Legacy(owner) => (self.0)(batch_size, checkpoint, owner),
            ScanOwner::Funded(_) => Err(funding_invariant()),
        }
    }
}
struct FundedFactory<F> {
    factory: F,
    planning: QueryPlanningOwner,
    activity: Option<QueryTableReads>,
    _declaration: PlanningLease,
}
impl<F> Factory for FundedFactory<F>
where
    F: Fn(usize, ScanCheckpoint, QueryWorkingOwner) -> Result<BlockingBatches> + Send + Sync,
{
    fn activity(&self) -> Result<Option<TableActivity>> {
        self.activity
            .as_ref()
            .map(|scope| {
                scope
                    .register_activity()
                    .map_err(|error| scope.execution_error(error))
            })
            .transpose()
    }
    fn admit(&self, context: &TaskContext, bytes: usize) -> Result<ScanOwner> {
        QueryWorkingOwner::admit_with_driver(
            &self.planning,
            context,
            bytes,
            funded_driver_controls()?,
        )
        .map(ScanOwner::Funded)
    }
    fn batches(
        &self,
        batch_size: usize,
        checkpoint: ScanCheckpoint,
        owner: ScanOwner,
        _task: &Arc<TaskContext>,
    ) -> Result<BlockingBatches> {
        match owner {
            ScanOwner::Funded(owner) => (self.factory)(batch_size, checkpoint, owner),
            ScanOwner::Legacy(_) => Err(funding_invariant()),
        }
    }
}
struct FundedTaskFactory<F> {
    factory: F,
    planning: QueryPlanningOwner,
    activity: Option<QueryTableReads>,
    _declaration: PlanningLease,
}
impl<F> Factory for FundedTaskFactory<F>
where
    F: Fn(usize, ScanCheckpoint, QueryWorkingOwner, &Arc<TaskContext>) -> Result<BlockingBatches>
        + Send
        + Sync,
{
    fn activity(&self) -> Result<Option<TableActivity>> {
        self.activity
            .as_ref()
            .map(|scope| {
                scope
                    .register_activity()
                    .map_err(|error| scope.execution_error(error))
            })
            .transpose()
    }
    fn admit(&self, context: &TaskContext, bytes: usize) -> Result<ScanOwner> {
        QueryWorkingOwner::admit_with_driver(
            &self.planning,
            context,
            bytes,
            funded_driver_controls()?,
        )
        .map(ScanOwner::Funded)
    }
    fn batches(
        &self,
        batch_size: usize,
        checkpoint: ScanCheckpoint,
        owner: ScanOwner,
        task: &Arc<TaskContext>,
    ) -> Result<BlockingBatches> {
        match owner {
            ScanOwner::Funded(owner) => (self.factory)(batch_size, checkpoint, owner, task),
            ScanOwner::Legacy(_) => Err(funding_invariant()),
        }
    }
}
#[derive(Clone)]
enum ScanOwner {
    Legacy(SourceWorkingOwner),
    Funded(QueryWorkingOwner),
}
fn funding_invariant() -> DataFusionError {
    DataFusionError::Internal("Source funding adapter differs from its original owner".into())
}

/// The table and the producer lifetime that its Query guard closes before its
/// final source revision check. A binding belongs to one Query execution.
pub struct BlockingSource {
    pub table: Arc<dyn TableProvider>,
    pub drain: SourceDrain,
}

/// Ownership of the same prior working reservation admitted for one execution.
///
/// Cloning this token extends the existing charge; it creates no new allowance.
/// A source may retain it with leased Arrow buffers after its stream/producer
/// ends. Its complete overlapping allocations must still fit the declared
/// working allowance. Keep execution owners within the current Query, never an
/// Inspection Session.
#[derive(Clone)]
pub struct SourceWorkingOwner {
    _reservation: Arc<MemoryReservation>,
}

impl fmt::Debug for SourceWorkingOwner {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SourceWorkingOwner")
            .finish_non_exhaustive()
    }
}

/// A fresh memory-admitted batch stream without a table-provider wrapper.
///
/// File readers can use this same producer module as a StreamingTable adapter.
/// The actual execution TaskContext supplies the memory pool and frozen batch
/// size; source construction never creates a replacement Session or runtime.
#[derive(Clone)]
pub struct BlockingBatchSource {
    partition: Arc<BlockingPartition>,
    pub drain: SourceDrain,
}

impl BlockingBatchSource {
    /// Register, reserve and execute on the actual caller's Query runtime.
    /// Close and await the shared drain before the final source revision fence.
    pub fn execute(&self, context: Arc<TaskContext>) -> SendableRecordBatchStream {
        self.partition.execute(context)
    }
}

/// Closes producer registration and waits for every scheduled or running
/// producer to drop its reader and cleanup state. Clones name the same scope.
#[derive(Clone)]
pub struct SourceDrain {
    state: Arc<DrainState>,
}

struct DrainState {
    closed: AtomicBool,
    active: Mutex<usize>,
    closing: Notify,
    drained: Notify,
    // A funded declaration outlives every SourceDrain/ProducerPermit clone,
    // including after its factory/partition has dropped. Native state first.
    _funding: Option<PlanningLease>,
}

impl fmt::Debug for SourceDrain {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SourceDrain")
            .field("closed", &self.state.closed.load(Ordering::Acquire))
            .finish_non_exhaustive()
    }
}

impl SourceDrain {
    fn new() -> Self {
        Self {
            state: Arc::new(DrainState {
                closed: AtomicBool::new(false),
                active: Mutex::new(0),
                closing: Notify::new(),
                drained: Notify::new(),
                _funding: None,
            }),
        }
    }

    fn new_funded(permit: PlanningLease) -> Result<Self> {
        #[cfg(test)]
        FUNDED_DECLARATION_INITIALIZATIONS.with(|n| n.set(n.get() + 1));
        let state = DrainState {
            closed: AtomicBool::new(false),
            active: Mutex::new(0),
            closing: Notify::new(),
            drained: Notify::new(),
            _funding: Some(permit),
        };
        // Rust1.98.1 macOS64 std Mutex requests one native64B Box on first
        // lock. Locked Tokio1.53.1 Notify uses either std Mutex or inline
        // parking_lot RawMutex. The actual selected Layout is prepaid and
        // initialized serially before publication under both graphs.
        drop(state.active.lock().map_err(|_| drain_invariant())?);
        state.closing.notify_waiters();
        state.drained.notify_waiters();
        Ok(Self {
            state: Arc::new(state),
        })
    }

    fn register(&self) -> Result<ProducerPermit> {
        let mut active = self.state.active.lock().map_err(|_| drain_invariant())?;
        self.check()?;
        *active = active.checked_add(1).ok_or_else(drain_invariant)?;
        Ok(ProducerPermit(Arc::clone(&self.state)))
    }

    fn check(&self) -> Result<()> {
        if self.state.closed.load(Ordering::Acquire) {
            Err(DataFusionError::Execution(CLOSED_ERROR.into()))
        } else {
            Ok(())
        }
    }

    /// Synchronous, idempotent stop signal for error/Drop paths. It wakes
    /// producers without claiming that any queued/running closure has exited.
    pub fn request_close(&self) -> Result<()> {
        let active = self.state.active.lock();
        self.state.closed.store(true, Ordering::Release);
        let poisoned = active.is_err();
        drop(active);
        self.state.closing.notify_waiters();
        if poisoned {
            Err(drain_invariant())
        } else {
            Ok(())
        }
    }
    /// Atomically refuse all later executions, interrupt current decode/send
    /// checkpoints, and await every already-registered producer's actual Drop.
    /// A producer registers synchronously before it can enter the blocking queue,
    /// so a late factory can never start after this method returns successfully.
    pub async fn close_and_wait(&self) -> Result<()> {
        self.request_close()?;
        loop {
            let notified = self.state.drained.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if *self.state.active.lock().map_err(|_| drain_invariant())? == 0 {
                return Ok(());
            }
            notified.await;
        }
    }

    async fn closing(&self) {
        let notified = self.state.closing.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        if !self.state.closed.load(Ordering::Acquire) {
            notified.await;
        }
    }
}

fn drain_invariant() -> DataFusionError {
    DataFusionError::Internal("Source producer registration is unavailable".into())
}

struct ProducerPermit(Arc<DrainState>);

impl Drop for ProducerPermit {
    fn drop(&mut self) {
        let mut active = self.0.active.lock().unwrap_or_else(|poisoned| {
            self.0.closed.store(true, Ordering::Release);
            poisoned.into_inner()
        });
        if *active > 0 {
            *active -= 1;
        } else {
            self.0.closed.store(true, Ordering::Release);
        }
        if *active == 0 {
            self.0.drained.notify_waiters();
        }
    }
}

/// Wait for one channel slot without ignoring a guard's close while the
/// consumer still holds its stream. The future runs on the blocking worker;
/// no extra producer task or unbounded queue is introduced.
fn send(
    sender: &mpsc::Sender<Result<RecordBatch>>,
    batch: Result<RecordBatch>,
    drain: &SourceDrain,
    activity: Option<&TableActivity>,
) -> bool {
    tokio::runtime::Handle::current().block_on(async {
        tokio::select! {
            biased;
            () = drain.closing() => false,
            () = async {
                match activity {
                    Some(activity) => activity.closing().await,
                    None => std::future::pending().await,
                }
            } => false,
            result = sender.send(batch) => result.is_ok(),
        }
    })
}

/// Present a source through one finite partition. Every physical execution
/// calls `factory` afresh on a blocking worker, after admitting `working_bytes`
/// through that Query's DataFusion memory pool. Repeated scans and self joins
/// share the declaration, never an iterator or materialized source rows.
/// The supplied schema is already admitted metadata; constructing it is the
/// caller's bounded capture responsibility, outside this per-scan reservation.
///
/// `factory` receives the Query batch size and the consumer checkpoint. It must
/// combine the latter with its Job/source checks before reader construction and
/// check it between bounded read/decode work units. It must yield no batch with
/// more rows than the requested size, and must own/drop every resource it opens.
/// The declared working allowance covers decoder state and up to one queued and
/// one in-progress full-schema batch; it is an admission allowance, not RSS.
///
/// The stream and producer both hold the reservation, so dropping a consumer
/// cannot release working admission while its producer drains. Dropping the
/// stream closes the channel; a blocked send wakes and an in-progress decoder
/// stops at its next checkpoint. The Query runtime must retain its usual blocking
/// task drain on shutdown. A synchronous decoder cannot be forcibly interrupted.
///
/// StreamingTable owns projection and SQL limit handling. Filters remain residual;
/// no filter, source row limit or projection is silently applied by this module.
/// The Query guard must await the returned drain before its final source check.
pub fn blocking_source_table<F>(
    schema: SchemaRef,
    working_bytes: usize,
    factory: F,
) -> Result<BlockingSource>
where
    F: Fn(usize, ScanCheckpoint) -> Result<BlockingBatches> + Send + Sync + 'static,
{
    let source = blocking_batch_source(
        Arc::clone(&schema),
        working_bytes,
        move |batch_size, checkpoint, _owner| factory(batch_size, checkpoint),
    );
    Ok(BlockingSource {
        table: Arc::new(StreamingTable::try_new(schema, vec![source.partition])?),
        drain: source.drain,
    })
}

/// Bind a synchronous reader for direct batch-stream execution.
///
/// The factory, schema, working allowance, fresh-reader, liveness and producer
/// drain requirements are identical to blocking_source_table. This constructor
/// does not open a reader or reserve execution memory; execute performs both
/// under its supplied actual TaskContext before calling the factory. The stream
/// and producer retain the same reservation, including the final queued batch.
/// The factory receives an opaque clone of that prior reservation owner. A
/// decoder lease can keep it with retained batches after producer/stream EOF;
/// this extends ownership, not the admitted byte allowance.
pub fn blocking_batch_source<F>(
    schema: SchemaRef,
    working_bytes: usize,
    factory: F,
) -> BlockingBatchSource
where
    F: Fn(usize, ScanCheckpoint, SourceWorkingOwner) -> Result<BlockingBatches>
        + Send
        + Sync
        + 'static,
{
    let drain = SourceDrain::new();
    BlockingBatchSource {
        partition: Arc::new(BlockingPartition {
            schema,
            working_bytes,
            factory: Arc::new(LegacyFactory(factory)),
            drain: drain.clone(),
        }),
        drain,
    }
}

/// Opt in to actual planning/execution funding without changing legacy Fn2/Fn3.
/// P must already cover admitted metadata and this source declaration. execute
/// validates resource context, grows W on its actual pool and withholds the
/// checked SDK driver controls before handing its unique subdivision to factory.
/// Resource identity is not Session/source identity (ADR-0195).
///
/// The factory must reserve all overlapping decoder/source/batch/error payloads
/// from this original W subdivision before allocating them. A bare output
/// RecordBatch needs its separate covering lease through every real array alias;
/// an arbitrary format error similarly retains its original payload lease. The
/// SDK's bounded owning error wrapper keeps W/P and the original cause through
/// Error::source(), but cannot retroactively admit a format's allocations.
/// ADR-0218 accepts one caller-specific coverage exception for its exact
/// qualified local DuckDB-development native C++ decoder/source-payload cohort.
/// Managed Rust/Arrow/control/alias/error storage still obeys the complete rule;
/// this is no new allowance or native accounting proof and applies to no other
/// reader. See the decision's scope and qualification in
/// `docs/decisions/0218-select-bundled-duckdb-with-explicit-native-resource-boundary.md`.
/// Opaque engine task/tracer/scheduler bookkeeping remains outside this source
/// subdivision; SourceDrain does not prove final runtime task-cell deallocation.
pub fn funded_blocking_batch_source<F>(
    schema: SchemaRef,
    working_bytes: usize,
    planning: QueryPlanningOwner,
    factory: F,
) -> Result<BlockingBatchSource>
where
    F: Fn(usize, ScanCheckpoint, QueryWorkingOwner) -> Result<BlockingBatches>
        + Send
        + Sync
        + 'static,
{
    funded_source(schema, working_bytes, planning, None, factory)
}

/// Couple actual data producers to the same table source activity used by
/// planning/DV work. Each execute registers BEFORE entering the blocking queue;
/// neither the declaration nor its factory holds an active registration.
pub fn funded_table_blocking_batch_source<F>(
    schema: SchemaRef,
    working_bytes: usize,
    planning: QueryPlanningOwner,
    activity: QueryTableReads,
    factory: F,
) -> Result<BlockingBatchSource>
where
    F: Fn(usize, ScanCheckpoint, QueryWorkingOwner) -> Result<BlockingBatches>
        + Send
        + Sync
        + 'static,
{
    if !activity.shares_planning(&planning) {
        return Err(FundingError::ResourceContext.execution_error());
    }
    funded_source(schema, working_bytes, planning, Some(activity), factory)
}
/// Prior selected Layout for one funded declaration. F is the exact factory
/// capture type. This pure function never constructs/invokes a factory or
/// allocates a framework error; refusals retain the static funding type.
pub fn funded_source_declaration_bytes<F>() -> std::result::Result<usize, FundingError> {
    let (drain, declaration) = funded_source_declaration_layouts::<F>()?;
    drain
        .checked_add(declaration)
        .ok_or(FundingError::ControlStorage)
}

fn funded_source_declaration_layouts<F>() -> std::result::Result<(usize, usize), FundingError> {
    funded_declaration_layouts::<FundedFactory<F>>()
}
fn funded_declaration_layouts<T>() -> std::result::Result<(usize, usize), FundingError> {
    let native = super::query_funding_driver::notify_native_bytes()?;
    let drain = arc_layout::<DrainState>()?
        .checked_add(64 + 2 * native)
        .ok_or(FundingError::ControlStorage)?;
    let declaration = arc_layout::<BlockingPartition>()?
        .checked_add(arc_layout::<T>()?)
        .ok_or(FundingError::ControlStorage)?;
    Ok((drain, declaration))
}

/// Prior exact declaration storage for the four-argument actual-task factory.
/// This creates no TaskContext, registration or credit.
pub fn funded_task_source_declaration_bytes<F>() -> std::result::Result<usize, FundingError> {
    let (drain, declaration) = funded_declaration_layouts::<FundedTaskFactory<F>>()?;
    drain
        .checked_add(declaration)
        .ok_or(FundingError::ControlStorage)
}

/// Pass the exact executing TaskContext Arc alongside its original W.
/// Activity registers before scheduling. The Arc lives only through the queued/
/// running producer; neither it nor the current Job may enter a Session. A
/// factory may keep a Weak identity for its current execution, but must not
/// create a runtime/provider ownership cycle. Legacy Fn3 factories are unchanged.
pub fn funded_task_table_blocking_batch_source<F>(
    schema: SchemaRef,
    working_bytes: usize,
    planning: QueryPlanningOwner,
    activity: QueryTableReads,
    factory: F,
) -> Result<BlockingBatchSource>
where
    F: Fn(usize, ScanCheckpoint, QueryWorkingOwner, &Arc<TaskContext>) -> Result<BlockingBatches>
        + Send
        + Sync
        + 'static,
{
    if !activity.shares_planning(&planning) {
        return Err(FundingError::ResourceContext.execution_error());
    }
    funded_task_source(schema, working_bytes, planning, Some(activity), factory)
}
fn funded_task_source<F>(
    schema: SchemaRef,
    working_bytes: usize,
    planning: QueryPlanningOwner,
    activity: Option<QueryTableReads>,
    factory: F,
) -> Result<BlockingBatchSource>
where
    F: Fn(usize, ScanCheckpoint, QueryWorkingOwner, &Arc<TaskContext>) -> Result<BlockingBatches>
        + Send
        + Sync
        + 'static,
{
    let (drain_bytes, declaration_bytes) = funded_declaration_layouts::<FundedTaskFactory<F>>()
        .map_err(FundingError::execution_error)?;
    let drain_permit = planning
        .reserve(drain_bytes)
        .map_err(FundingError::execution_error)?;
    let declaration = planning
        .reserve(declaration_bytes)
        .map_err(FundingError::execution_error)?;
    let drain = SourceDrain::new_funded(drain_permit)?;
    Ok(BlockingBatchSource {
        partition: Arc::new(BlockingPartition {
            schema,
            working_bytes,
            factory: Arc::new(FundedTaskFactory {
                factory,
                planning,
                activity,
                _declaration: declaration,
            }),
            drain: drain.clone(),
        }),
        drain,
    })
}

fn funded_source<F>(
    schema: SchemaRef,
    working_bytes: usize,
    planning: QueryPlanningOwner,
    activity: Option<QueryTableReads>,
    factory: F,
) -> Result<BlockingBatchSource>
where
    F: Fn(usize, ScanCheckpoint, QueryWorkingOwner) -> Result<BlockingBatches>
        + Send
        + Sync
        + 'static,
{
    let (drain_bytes, declaration_bytes) =
        funded_source_declaration_layouts::<F>().map_err(FundingError::execution_error)?;
    // Reserve BOTH portions before any new SDK declaration/native constructor.
    let drain_permit = planning
        .reserve(drain_bytes)
        .map_err(FundingError::execution_error)?;
    let declaration = planning
        .reserve(declaration_bytes)
        .map_err(FundingError::execution_error)?;
    let drain = SourceDrain::new_funded(drain_permit)?;
    Ok(BlockingBatchSource {
        partition: Arc::new(BlockingPartition {
            schema,
            working_bytes,
            factory: Arc::new(FundedFactory {
                factory,
                planning,
                activity,
                _declaration: declaration,
            }),
            drain: drain.clone(),
        }),
        drain,
    })
}

struct BlockingPartition {
    schema: SchemaRef,
    working_bytes: usize,
    factory: Arc<dyn Factory>,
    drain: SourceDrain,
}

impl fmt::Debug for BlockingPartition {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("BlockingSource")
            .field("working_bytes", &self.working_bytes)
            .finish_non_exhaustive()
    }
}

impl PartitionStream for BlockingPartition {
    fn schema(&self) -> &SchemaRef {
        &self.schema
    }

    fn execute(&self, context: Arc<TaskContext>) -> SendableRecordBatchStream {
        let schema = Arc::clone(&self.schema);
        let permit = match self.drain.register() {
            Ok(permit) => permit,
            Err(error) => return error_stream(schema, error),
        };
        let activity = match self.factory.activity() {
            Ok(activity) => activity,
            Err(error) => return error_stream(schema, error),
        };
        let owner = match self.factory.admit(&context, self.working_bytes) {
            Ok(owner) => owner,
            Err(error) => {
                if let Some(activity) = &activity {
                    activity.record_fault();
                }
                return error_stream(schema, error);
            }
        };
        let batch_size = context.session_config().batch_size();
        #[cfg(test)]
        if matches!(&owner, ScanOwner::Funded(_)) {
            FUNDED_DRIVER_CONSTRUCTIONS.with(|n| n.set(n.get() + 1));
        }
        let mut builder = RecordBatchReceiverStream::builder(Arc::clone(&schema), 1);
        let sender = builder.tx();
        let checkpoint_sender = sender.clone();
        let checkpoint_drain = self.drain.clone();
        let (checkpoint, cooperative): (ScanCheckpoint, Option<CooperativeStops>) = match &owner {
            ScanOwner::Legacy(_) => (
                Arc::new(move || source_checkpoint(&checkpoint_drain, &checkpoint_sender)),
                None,
            ),
            ScanOwner::Funded(working) => {
                if let Err(error) = initialize_funded_channel(&sender) {
                    if let Some(activity) = &activity {
                        activity.record_fault();
                    }
                    return error_stream(schema, error);
                }
                let state = FundedCheckpoint {
                    activity: activity.as_ref().map(|guard| guard.scope().clone()),
                    sender: checkpoint_sender,
                    drain: checkpoint_drain,
                    closed_error: Arc::new(funded_error(
                        DataFusionError::Execution(CLOSED_ERROR.into()),
                        working.clone(),
                    )),
                    consumer_error: Arc::new(funded_error(
                        DataFusionError::Execution(CONSUMER_ERROR.into()),
                        working.clone(),
                    )),
                    _working: working.clone(),
                };
                let stops = CooperativeStops {
                    closed: Arc::clone(&state.closed_error),
                    consumer: Arc::clone(&state.consumer_error),
                };
                (Arc::new(move || state.check()), Some(stops))
            }
        };
        let producer = SourceProducer {
            permit,
            factory: Arc::clone(&self.factory),
            context: Arc::clone(&context),
            batch_size,
            expected_schema: Arc::clone(&schema),
            sender,
            checkpoint,
            owner: owner.clone(),
            drain: self.drain.clone(),
            activity,
            cooperative,
        };
        builder.spawn_blocking(move || producer.run());
        let stream = builder.build();
        match owner {
            ScanOwner::Legacy(owner) => owned_stream(schema, stream, owner),
            ScanOwner::Funded(owner) => owned_stream(schema, stream, owner),
        }
    }
}

fn error_stream(schema: SchemaRef, error: DataFusionError) -> SendableRecordBatchStream {
    // The existing framework error stream owns bounded SDK static-message
    // allocations (or the original pool error); no decoder/factory has run.
    Box::pin(RecordBatchStreamAdapter::new(
        schema,
        futures_util::stream::once(async move { Err(error) }),
    ))
}

fn source_checkpoint(
    drain: &SourceDrain,
    sender: &mpsc::Sender<Result<RecordBatch>>,
) -> Result<()> {
    drain.check()?;
    if sender.is_closed() {
        Err(DataFusionError::Execution(CONSUMER_ERROR.into()))
    } else {
        Ok(())
    }
}
// If a factory retains its checkpoint, its Sender and channel allocation remain
// source controls. That escape must keep the same W/P, not a new allowance.
struct FundedCheckpoint {
    activity: Option<QueryTableReads>,
    sender: mpsc::Sender<Result<RecordBatch>>,
    drain: SourceDrain,
    closed_error: Arc<DataFusionError>,
    consumer_error: Arc<DataFusionError>,
    _working: QueryWorkingOwner,
}
impl FundedCheckpoint {
    fn check(&self) -> Result<()> {
        // Repeated refused checks only clone an already paid immutable error.
        // Its original static cause and same W remain owned after callback Drop.
        if self.drain.state.closed.load(Ordering::Acquire)
            || self
                .activity
                .as_ref()
                .is_some_and(|scope| scope.check_open().is_err())
        {
            Err(DataFusionError::Shared(Arc::clone(&self.closed_error)))
        } else if self.sender.is_closed() {
            Err(DataFusionError::Shared(Arc::clone(&self.consumer_error)))
        } else {
            Ok(())
        }
    }
}
struct FundedSourceError {
    cause: DataFusionError,
    _working: QueryWorkingOwner,
}
impl fmt::Display for FundedSourceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.cause, f)
    }
}
impl fmt::Debug for FundedSourceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FundedSourceError")
            .field("cause", &self.cause)
            .finish_non_exhaustive()
    }
}
impl std::error::Error for FundedSourceError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.cause)
    }
}
fn funded_error(cause: DataFusionError, owner: QueryWorkingOwner) -> DataFusionError {
    // This fixed Box is prepaid in the driver allowance. Arbitrary format
    // payloads in cause require their own original logical lease; preserving
    // W here cannot manufacture that admission retrospectively.
    DataFusionError::External(Box::new(FundedSourceError {
        cause,
        _working: owner,
    }))
}
// Same ownership adapter for both paths, replacing only the anonymous Map
// capture with an inspectable type. Inner stream/control storage drains first.
struct OwnerStream<O> {
    inner: SendableRecordBatchStream,
    _owner: O,
}
impl<O: Unpin> futures_util::Stream for OwnerStream<O> {
    type Item = Result<RecordBatch>;
    fn poll_next(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Self::Item>> {
        self.get_mut().inner.as_mut().poll_next(cx)
    }
}
fn owned_stream<O: Send + Unpin + 'static>(
    schema: SchemaRef,
    inner: SendableRecordBatchStream,
    owner: O,
) -> SendableRecordBatchStream {
    Box::pin(RecordBatchStreamAdapter::new(
        schema,
        OwnerStream {
            inner,
            _owner: owner,
        },
    ))
}
fn initialize_funded_channel(sender: &mpsc::Sender<Result<RecordBatch>>) -> Result<()> {
    use std::future::Future;
    use std::task::{Context, Poll, Waker};
    let mut context = Context::from_waker(Waker::noop());
    // Capacity is exactly one. Hold its permit while polling a second acquire,
    // then remove that waiter before returning the permit. No row is sent.
    let permit = sender.try_reserve().map_err(|_| funding_invariant())?;
    {
        let mut waiting = std::pin::pin!(sender.reserve());
        if !matches!(waiting.as_mut().poll(&mut context), Poll::Pending) {
            return Err(funding_invariant());
        }
    }
    drop(permit);
    {
        let mut closed = std::pin::pin!(sender.closed());
        if !matches!(closed.as_mut().poll(&mut context), Poll::Pending) {
            return Err(funding_invariant());
        }
    }
    Ok(())
}

// Named capture makes its exact source contribution to Tokio's task Layout
// inspectable. The executing task is held only until actual producer cleanup.
struct SourceProducer {
    factory: Arc<dyn Factory>,
    context: Arc<TaskContext>,
    batch_size: usize,
    expected_schema: SchemaRef,
    sender: mpsc::Sender<Result<RecordBatch>>,
    checkpoint: ScanCheckpoint,
    owner: ScanOwner,
    drain: SourceDrain,
    cooperative: Option<CooperativeStops>,
    // Queued closure Drop follows field order too: cleanup precedes both
    // registration releases even when the blocking closure never enters run.
    permit: ProducerPermit,
    activity: Option<TableActivity>,
}
struct CooperativeStops {
    closed: Arc<DataFusionError>,
    consumer: Arc<DataFusionError>,
}
impl CooperativeStops {
    fn matches(&self, error: &DataFusionError) -> bool {
        matches!(error, DataFusionError::Shared(error)
            if Arc::ptr_eq(error, &self.closed) || Arc::ptr_eq(error, &self.consumer))
    }
}
// Stack-only cleanup. Source locals below are declared after this guard and
// therefore unwind first. Its field order then releases the actual task before
// every W/control alias, with source registrations last on every exit path.
struct ProducerCleanup {
    context: Arc<TaskContext>,
    owner: ScanOwner,
    cooperative: Option<CooperativeStops>,
    _permit: ProducerPermit,
    activity: Option<TableActivity>,
}
impl SourceProducer {
    fn run(self) -> Result<()> {
        let cleanup = ProducerCleanup {
            context: self.context,
            owner: self.owner,
            cooperative: self.cooperative,
            _permit: self.permit,
            activity: self.activity,
        };
        let Self {
            factory,
            batch_size,
            expected_schema,
            sender,
            checkpoint,
            drain,
            ..
        } = self;
        let outcome = catch_unwind(AssertUnwindSafe(|| -> Result<()> {
            checkpoint()?;
            let mut batches = factory.batches(
                batch_size,
                Arc::clone(&checkpoint),
                cleanup.owner.clone(),
                &cleanup.context,
            )?;
            loop {
                checkpoint()?;
                let Some(batch) = batches.next() else {
                    return Ok(());
                };
                let batch = batch?;
                if batch.schema() != expected_schema {
                    return Err(DataFusionError::Execution(SCHEMA_ERROR.into()));
                }
                if batch.num_rows() > batch_size {
                    return Err(DataFusionError::Execution(BATCH_ERROR.into()));
                }
                checkpoint()?;
                if !send(&sender, Ok(batch), &drain, cleanup.activity.as_ref()) {
                    return Ok(());
                }
            }
        }));
        let failure = match outcome {
            Ok(Ok(())) => None,
            Ok(Err(error)) => Some(error),
            Err(_) => Some(DataFusionError::Execution(PANIC_ERROR.into())),
        };
        if let Some(error) = failure {
            if let Some(activity) = &cleanup.activity
                && !cleanup
                    .cooperative
                    .as_ref()
                    .is_some_and(|stops| stops.matches(&error))
            {
                activity.record_fault();
            }
            let error = match &cleanup.owner {
                ScanOwner::Legacy(_) => error,
                ScanOwner::Funded(owner) => funded_error(error, owner.clone()),
            };
            send(&sender, Err(error), &drain, cleanup.activity.as_ref());
        }
        // Registration is the final local guard: drain cannot report zero
        // before the real reader, callback/channel/factory and working owner
        // have dropped. Runtime task-cell cleanup is a separate obligation.
        drop(sender);
        drop(checkpoint);
        drop(factory);
        drop(expected_schema);
        drop(drain);
        drop(cleanup);
        Ok(())
    }
}

// Filled from the exact selected DF/Tokio driver source audit, not a scratch
// margin. Only the opt-in funded adapter calls it; legacy allowances stay intact.
/// Exact selected SDK execution controls for either funded Fn3/Fn4 path.
/// This pure quote reserves nothing and excludes all caller decoder, metadata,
/// buffer, alias and dynamic-error storage. Unknown control layouts refuse.
pub fn funded_source_execution_control_bytes() -> std::result::Result<usize, FundingError> {
    crate::query_funding::working_control_bytes(funded_driver_control_layout()?)
}

fn funded_driver_controls() -> Result<usize> {
    funded_driver_control_layout().map_err(FundingError::execution_error)
}
fn funded_driver_control_layout() -> std::result::Result<usize, FundingError> {
    let error_bytes = arc_layout::<DataFusionError>()
        .and_then(|n| {
            n.checked_add(std::mem::size_of::<FundedSourceError>())
                .ok_or(FundingError::ControlStorage)
        })
        .and_then(|n| n.checked_mul(2).ok_or(FundingError::ControlStorage))
        .and_then(|n| {
            n.checked_add(CLOSED_ERROR.len() + CONSUMER_ERROR.len())
                .ok_or(FundingError::ControlStorage)
        })
        .and_then(|n| {
            n.checked_add(std::mem::size_of::<FundedSourceError>())
                .ok_or(FundingError::ControlStorage)
        })
        .and_then(|n| {
            n.checked_add(
                SCHEMA_ERROR
                    .len()
                    .max(BATCH_ERROR.len())
                    .max(PANIC_ERROR.len()),
            )
            .ok_or(FundingError::ControlStorage)
        })?;
    super::query_funding_driver::driver_controls::<
        SourceProducer,
        FundedCheckpoint,
        RecordBatchStreamAdapter<OwnerStream<QueryWorkingOwner>>,
    >(error_bytes)
}

#[cfg(test)]
#[path = "funded_blocking_source_tests.rs"]
mod funded_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    use datafusion::arrow::array::{Int64Array, StringArray};
    use datafusion::arrow::datatypes::{DataType, Field, Schema};
    use datafusion::execution::context::{SessionConfig, SessionContext};
    use datafusion::execution::memory_pool::{GreedyMemoryPool, MemoryPool};
    use datafusion::execution::runtime_env::RuntimeEnvBuilder;
    use tokio::sync::Notify;

    #[tokio::test]
    async fn synchronous_stop_still_closes_and_wakes_when_registration_is_poisoned() {
        let drain = SourceDrain::new();
        let other = drain.clone();
        assert!(
            std::thread::spawn(move || {
                let _active = other.state.active.lock().unwrap();
                panic!("trusted registration poison");
            })
            .join()
            .is_err()
        );
        assert!(drain.request_close().is_err());
        assert!(
            drain.check().is_err(),
            "failed stop must still prevent later execution"
        );
        tokio::time::timeout(Duration::from_secs(1), drain.closing())
            .await
            .unwrap();
        assert!(
            drain.close_and_wait().await.is_err(),
            "poison never proves a successful drain"
        );
    }

    fn blocking_source_table<F>(
        schema: SchemaRef,
        working_bytes: usize,
        factory: F,
    ) -> Result<Arc<dyn TableProvider>>
    where
        F: Fn(usize, ScanCheckpoint) -> Result<BlockingBatches> + Send + Sync + 'static,
    {
        super::blocking_source_table(schema, working_bytes, factory).map(|source| source.table)
    }

    fn schema() -> SchemaRef {
        Arc::new(Schema::new(vec![
            Field::new("id", DataType::Int64, false),
            Field::new("value", DataType::Utf8, false),
        ]))
    }

    fn batch(schema: &SchemaRef, id: i64) -> RecordBatch {
        RecordBatch::try_new(
            Arc::clone(schema),
            vec![
                Arc::new(Int64Array::from(vec![id])),
                Arc::new(StringArray::from(vec![format!("v{id}")])),
            ],
        )
        .unwrap()
    }

    fn context(pool: Arc<dyn MemoryPool>) -> SessionContext {
        let runtime = RuntimeEnvBuilder::new()
            .with_memory_pool(pool)
            .build_arc()
            .unwrap();
        SessionContext::new_with_config_rt(SessionConfig::new().with_batch_size(2), runtime)
    }

    async fn scan(
        table: &Arc<dyn TableProvider>,
        context: &SessionContext,
    ) -> SendableRecordBatchStream {
        table
            .scan(&context.state(), None, &[], None)
            .await
            .unwrap()
            .execute(0, context.task_ctx())
            .unwrap()
    }

    async fn notified(notify: &Notify) {
        tokio::time::timeout(Duration::from_secs(2), notify.notified())
            .await
            .expect("producer must drain");
    }

    #[tokio::test]
    async fn direct_stream_uses_actual_context_and_retained_buffers_keep_prior_charge() {
        let schema = schema();
        let pool = Arc::new(GreedyMemoryPool::new(32 * 1024));
        let context = context(pool.clone());
        let retained = Arc::new(Mutex::new(Vec::new()));
        let held = Arc::clone(&retained);
        let calls = Arc::new(AtomicUsize::new(0));
        let opened = Arc::clone(&calls);
        let source = super::blocking_batch_source(
            Arc::clone(&schema),
            4096,
            move |requested, checkpoint, owner| {
                assert_eq!(requested, 2);
                checkpoint()?;
                let id = opened.fetch_add(1, Ordering::SeqCst) + 1;
                let batch = batch(&schema, id as i64);
                held.lock().unwrap().push((batch.clone(), owner));
                Ok(Box::new(std::iter::once(Ok(batch))))
            },
        );
        for _ in 0..2 {
            let mut stream = source.execute(context.task_ctx());
            assert_eq!(stream.next().await.unwrap().unwrap().num_rows(), 1);
            assert!(stream.next().await.is_none());
        }
        source.drain.close_and_wait().await.unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert_eq!(pool.reserved(), 8192);
        assert_eq!(retained.lock().unwrap().len(), 2);
        retained.lock().unwrap().clear();
        assert_eq!(pool.reserved(), 0);

        let mut late = source.execute(context.task_ctx());
        assert!(late.next().await.unwrap().is_err());
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert_eq!(pool.reserved(), 0);
    }

    #[tokio::test]
    async fn sql_projection_filters_repeated_scans_and_self_join_use_fresh_producers() {
        let schema = schema();
        let opens = Arc::new(AtomicUsize::new(0));
        let opened = Arc::clone(&opens);
        let table = blocking_source_table(Arc::clone(&schema), 4096, move |batch_size, check| {
            assert_eq!(batch_size, 2);
            check()?;
            opened.fetch_add(1, Ordering::SeqCst);
            let batches = (1..=3).map(|id| Ok(batch(&schema, id))).collect::<Vec<_>>();
            Ok(Box::new(batches.into_iter()))
        })
        .unwrap();
        let context = SessionContext::new_with_config(SessionConfig::new().with_batch_size(2));
        context.register_table("source", table).unwrap();
        for _ in 0..2 {
            let batches = context
                .sql("SELECT value FROM source WHERE id > 1 ORDER BY value")
                .await
                .unwrap()
                .collect()
                .await
                .unwrap();
            assert_eq!(batches.iter().map(RecordBatch::num_rows).sum::<usize>(), 2);
            assert!(batches.iter().all(|batch| batch.num_columns() == 1));
        }
        let batches = context
            .sql("SELECT SUM(a.id + b.id) AS n FROM source a JOIN source b ON a.id = b.id")
            .await
            .unwrap()
            .collect()
            .await
            .unwrap();
        assert_eq!(
            batches[0]
                .column(0)
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap()
                .value(0),
            12
        );
        assert_eq!(opens.load(Ordering::SeqCst), 4);
    }

    #[tokio::test]
    async fn working_memory_refusal_precedes_factory_allocation() {
        let opened = Arc::new(AtomicUsize::new(0));
        let calls = Arc::clone(&opened);
        let table = blocking_source_table(schema(), 4096, move |_, _| {
            calls.fetch_add(1, Ordering::SeqCst);
            Ok(Box::new(std::iter::empty()))
        })
        .unwrap();
        let pool: Arc<dyn MemoryPool> = Arc::new(GreedyMemoryPool::new(1024));
        let context = context(Arc::clone(&pool));
        let mut stream = scan(&table, &context).await;
        assert!(matches!(
            stream.next().await.unwrap(),
            Err(DataFusionError::ResourcesExhausted(_))
        ));
        assert!(stream.next().await.is_none());
        assert_eq!(opened.load(Ordering::SeqCst), 0);
        assert_eq!(pool.reserved(), 0);
    }

    #[tokio::test]
    async fn eof_releases_admission_while_the_exhausted_stream_handle_remains_alive() {
        let schema = schema();
        let table = blocking_source_table(Arc::clone(&schema), 4096, move |_, _| {
            Ok(Box::new(std::iter::once(Ok(batch(&schema, 1)))))
        })
        .unwrap();
        let pool: Arc<dyn MemoryPool> = Arc::new(GreedyMemoryPool::new(8192));
        let context = context(Arc::clone(&pool));
        let mut stream = scan(&table, &context).await;
        assert_eq!(stream.next().await.unwrap().unwrap().num_rows(), 1);
        assert!(stream.next().await.is_none());
        assert_eq!(pool.reserved(), 0);
        assert_eq!(stream.schema().fields().len(), 2);
        assert!(stream.next().await.is_none());
    }

    struct Draining {
        schema: SchemaRef,
        checkpoint: ScanCheckpoint,
        decoded: Arc<AtomicUsize>,
        two_decoded: Arc<Notify>,
        dropping: Arc<Notify>,
        release_drop: Arc<AtomicBool>,
        dropped: Arc<AtomicBool>,
    }

    impl Iterator for Draining {
        type Item = Result<RecordBatch>;
        fn next(&mut self) -> Option<Self::Item> {
            if let Err(error) = (self.checkpoint)() {
                return Some(Err(error));
            }
            let decoded = self.decoded.fetch_add(1, Ordering::SeqCst) + 1;
            if decoded == 2 {
                self.two_decoded.notify_one();
            }
            Some(Ok(batch(&self.schema, decoded as i64)))
        }
    }

    impl Drop for Draining {
        fn drop(&mut self) {
            self.dropping.notify_one();
            let deadline = Instant::now() + Duration::from_secs(1);
            while !self.release_drop.load(Ordering::SeqCst) && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(1));
            }
            self.dropped.store(true, Ordering::SeqCst);
        }
    }

    #[tokio::test]
    async fn one_queued_batch_and_drop_keep_memory_until_the_reader_drains() {
        let decoded = Arc::new(AtomicUsize::new(0));
        let two_decoded = Arc::new(Notify::new());
        let dropping = Arc::new(Notify::new());
        let release_drop = Arc::new(AtomicBool::new(false));
        let dropped = Arc::new(AtomicBool::new(false));
        let table = {
            let (decoded, two_decoded, dropping, release_drop, dropped) = (
                Arc::clone(&decoded),
                Arc::clone(&two_decoded),
                Arc::clone(&dropping),
                Arc::clone(&release_drop),
                Arc::clone(&dropped),
            );
            let schema = schema();
            blocking_source_table(Arc::clone(&schema), 4096, move |_, checkpoint| {
                Ok(Box::new(Draining {
                    schema: Arc::clone(&schema),
                    checkpoint,
                    decoded: Arc::clone(&decoded),
                    two_decoded: Arc::clone(&two_decoded),
                    dropping: Arc::clone(&dropping),
                    release_drop: Arc::clone(&release_drop),
                    dropped: Arc::clone(&dropped),
                }))
            })
            .unwrap()
        };
        let pool: Arc<dyn MemoryPool> = Arc::new(GreedyMemoryPool::new(8192));
        let context = context(Arc::clone(&pool));
        let stream = scan(&table, &context).await;
        notified(&two_decoded).await;
        assert_eq!(decoded.load(Ordering::SeqCst), 2);
        drop(stream);
        notified(&dropping).await;
        assert_eq!(
            pool.reserved(),
            4096,
            "the blocking reader still owns resources"
        );
        release_drop.store(true, Ordering::SeqCst);
        tokio::time::timeout(Duration::from_secs(2), async {
            while pool.reserved() != 0 {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        assert!(dropped.load(Ordering::SeqCst));
        assert_eq!(
            decoded.load(Ordering::SeqCst),
            2,
            "receiver closure precedes any further decode"
        );
    }

    #[tokio::test]
    async fn close_waits_for_actual_reader_drop_and_refuses_late_execute() {
        let decoded = Arc::new(AtomicUsize::new(0));
        let two_decoded = Arc::new(Notify::new());
        let dropping = Arc::new(Notify::new());
        let release_drop = Arc::new(AtomicBool::new(false));
        let dropped = Arc::new(AtomicBool::new(false));
        let source = {
            let (decoded, two_decoded, dropping, release_drop, dropped) = (
                Arc::clone(&decoded),
                Arc::clone(&two_decoded),
                Arc::clone(&dropping),
                Arc::clone(&release_drop),
                Arc::clone(&dropped),
            );
            let schema = schema();
            super::blocking_source_table(Arc::clone(&schema), 4096, move |_, checkpoint| {
                Ok(Box::new(Draining {
                    schema: Arc::clone(&schema),
                    checkpoint,
                    decoded: Arc::clone(&decoded),
                    two_decoded: Arc::clone(&two_decoded),
                    dropping: Arc::clone(&dropping),
                    release_drop: Arc::clone(&release_drop),
                    dropped: Arc::clone(&dropped),
                }))
            })
            .unwrap()
        };
        let pool: Arc<dyn MemoryPool> = Arc::new(GreedyMemoryPool::new(8192));
        let context = context(Arc::clone(&pool));
        let stream = scan(&source.table, &context).await;
        notified(&two_decoded).await;
        let mut close = Box::pin(source.drain.close_and_wait());
        assert!(futures_util::poll!(close.as_mut()).is_pending());
        notified(&dropping).await;
        assert!(
            futures_util::poll!(close.as_mut()).is_pending(),
            "iterator Drop has not drained"
        );
        let mut late = scan(&source.table, &context).await;
        assert!(
            late.next()
                .await
                .unwrap()
                .unwrap_err()
                .to_string()
                .contains("registration is closed")
        );
        assert!(late.next().await.is_none());
        release_drop.store(true, Ordering::SeqCst);
        tokio::time::timeout(Duration::from_secs(2), close)
            .await
            .unwrap()
            .unwrap();
        assert!(dropped.load(Ordering::SeqCst));
        assert_eq!(decoded.load(Ordering::SeqCst), 2);
        assert_eq!(
            pool.reserved(),
            4096,
            "an unconsumed queued batch remains charged"
        );
        drop(stream);
        assert_eq!(pool.reserved(), 0);
        source.drain.close_and_wait().await.unwrap();
    }

    #[tokio::test]
    async fn close_interrupts_cpu_decode_while_the_consumer_keeps_its_stream() {
        let entered = Arc::new(Notify::new());
        let stopped = Arc::new(AtomicBool::new(false));
        let source = {
            let entered = Arc::clone(&entered);
            let stopped = Arc::clone(&stopped);
            super::blocking_source_table(schema(), 4096, move |_, checkpoint| {
                let entered = Arc::clone(&entered);
                let stopped = Arc::clone(&stopped);
                Ok(Box::new(std::iter::from_fn(move || {
                    entered.notify_one();
                    loop {
                        if let Err(error) = checkpoint() {
                            stopped.store(true, Ordering::SeqCst);
                            return Some(Err(error));
                        }
                        std::thread::sleep(Duration::from_millis(1));
                    }
                })))
            })
            .unwrap()
        };
        let context = SessionContext::new();
        let mut stream = scan(&source.table, &context).await;
        notified(&entered).await;
        tokio::time::timeout(Duration::from_secs(2), source.drain.close_and_wait())
            .await
            .unwrap()
            .unwrap();
        assert!(stopped.load(Ordering::SeqCst));
        assert!(stream.next().await.is_none());
    }

    #[test]
    fn close_accounts_for_a_producer_queued_before_factory_construction() {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .max_blocking_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let busy = Arc::new(Notify::new());
        let release = Arc::new(AtomicBool::new(false));
        let blocker = {
            let busy = Arc::clone(&busy);
            let release = Arc::clone(&release);
            runtime.spawn_blocking(move || {
                busy.notify_one();
                let deadline = Instant::now() + Duration::from_secs(2);
                while !release.load(Ordering::SeqCst) && Instant::now() < deadline {
                    std::thread::sleep(Duration::from_millis(1));
                }
            })
        };
        let opened = Arc::new(AtomicUsize::new(0));
        let calls = Arc::clone(&opened);
        let source = super::blocking_source_table(schema(), 4096, move |_, _| {
            calls.fetch_add(1, Ordering::SeqCst);
            Ok(Box::new(std::iter::empty()))
        })
        .unwrap();
        runtime.block_on(async {
            notified(&busy).await;
            let context = SessionContext::new();
            let mut stream = scan(&source.table, &context).await;
            let mut close = Box::pin(source.drain.close_and_wait());
            assert!(
                futures_util::poll!(close.as_mut()).is_pending(),
                "the queued producer is registered"
            );
            assert_eq!(opened.load(Ordering::SeqCst), 0);
            release.store(true, Ordering::SeqCst);
            tokio::time::timeout(Duration::from_secs(2), close)
                .await
                .unwrap()
                .unwrap();
            assert_eq!(
                opened.load(Ordering::SeqCst),
                0,
                "closed registration prevents a late factory"
            );
            assert!(stream.next().await.is_none());
            blocker.await.unwrap();
        });
    }

    #[tokio::test]
    async fn a_sql_limit_closes_its_source_and_drains_the_producer() {
        let decoded = Arc::new(AtomicUsize::new(0));
        let dropping = Arc::new(Notify::new());
        let dropped = Arc::new(AtomicBool::new(false));
        let table = {
            let (decoded, dropping, dropped) = (
                Arc::clone(&decoded),
                Arc::clone(&dropping),
                Arc::clone(&dropped),
            );
            let schema = schema();
            blocking_source_table(Arc::clone(&schema), 4096, move |_, checkpoint| {
                Ok(Box::new(Draining {
                    schema: Arc::clone(&schema),
                    checkpoint,
                    decoded: Arc::clone(&decoded),
                    two_decoded: Arc::new(Notify::new()),
                    dropping: Arc::clone(&dropping),
                    release_drop: Arc::new(AtomicBool::new(true)),
                    dropped: Arc::clone(&dropped),
                }))
            })
            .unwrap()
        };
        let context = SessionContext::new_with_config(SessionConfig::new().with_batch_size(2));
        context.register_table("source", table).unwrap();
        let batches = context
            .sql("SELECT id FROM source LIMIT 1")
            .await
            .unwrap()
            .collect()
            .await
            .unwrap();
        assert_eq!(batches.iter().map(RecordBatch::num_rows).sum::<usize>(), 1);
        notified(&dropping).await;
        tokio::time::timeout(Duration::from_secs(2), async {
            while !dropped.load(Ordering::SeqCst) {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        assert!(dropped.load(Ordering::SeqCst));
        assert!(
            decoded.load(Ordering::SeqCst) <= 4,
            "a limit must not drain an infinite source"
        );
    }

    #[tokio::test]
    async fn a_source_error_is_forwarded_once_in_order_without_polling_again() {
        let calls = Arc::new(AtomicUsize::new(0));
        let polled = Arc::clone(&calls);
        let schema = schema();
        let table = blocking_source_table(Arc::clone(&schema), 4096, move |_, _| {
            let calls = Arc::clone(&polled);
            let schema = Arc::clone(&schema);
            Ok(Box::new(std::iter::from_fn(move || {
                match calls.fetch_add(1, Ordering::SeqCst) {
                    0 => Some(Ok(batch(&schema, 1))),
                    1 => Some(Err(DataFusionError::Execution(
                        "sourceChanged:revision".into(),
                    ))),
                    _ => panic!("reader polled after its first error"),
                }
            })))
        })
        .unwrap();
        let context = SessionContext::new();
        let mut stream = scan(&table, &context).await;
        assert_eq!(stream.next().await.unwrap().unwrap().num_rows(), 1);
        assert!(
            stream
                .next()
                .await
                .unwrap()
                .unwrap_err()
                .to_string()
                .contains("sourceChanged:revision")
        );
        assert!(stream.next().await.is_none());
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn factory_panics_become_one_public_execution_error() {
        let table = blocking_source_table(schema(), 4096, |_, _| -> Result<BlockingBatches> {
            panic!("private decoder panic detail");
        })
        .unwrap();
        let context = SessionContext::new();
        let mut stream = scan(&table, &context).await;
        let error = stream.next().await.unwrap().unwrap_err().to_string();
        assert!(error.contains("Source scan producer panicked"));
        assert!(!error.contains("private decoder"));
        assert!(stream.next().await.is_none());
    }

    #[tokio::test]
    async fn a_checkpoint_interrupts_decode_without_another_source_read() {
        let entered = Arc::new(Notify::new());
        let cancelled = Arc::new(AtomicBool::new(false));
        let table = {
            let entered = Arc::clone(&entered);
            let cancelled = Arc::clone(&cancelled);
            blocking_source_table(schema(), 4096, move |_, receiver_check| {
                let entered = Arc::clone(&entered);
                let cancelled = Arc::clone(&cancelled);
                Ok(Box::new(std::iter::from_fn(move || {
                    entered.notify_one();
                    loop {
                        if let Err(error) = receiver_check() {
                            return Some(Err(error));
                        }
                        if cancelled.load(Ordering::SeqCst) {
                            return Some(Err(DataFusionError::Execution(
                                "test Job canceled".into(),
                            )));
                        }
                        std::thread::sleep(Duration::from_millis(1));
                    }
                })))
            })
            .unwrap()
        };
        let context = SessionContext::new();
        let mut stream = scan(&table, &context).await;
        notified(&entered).await;
        cancelled.store(true, Ordering::SeqCst);
        assert!(
            stream
                .next()
                .await
                .unwrap()
                .unwrap_err()
                .to_string()
                .contains("test Job canceled")
        );
        assert!(stream.next().await.is_none());
    }

    #[test]
    fn runtime_shutdown_drops_its_query_stream_and_drains_blocking_decode() {
        let entered = Arc::new(Notify::new());
        let stopped = Arc::new(AtomicBool::new(false));
        let fallback = Arc::new(AtomicBool::new(false));
        let table = {
            let entered = Arc::clone(&entered);
            let stopped = Arc::clone(&stopped);
            let fallback = Arc::clone(&fallback);
            blocking_source_table(schema(), 4096, move |_, checkpoint| {
                let entered = Arc::clone(&entered);
                let stopped = Arc::clone(&stopped);
                let fallback = Arc::clone(&fallback);
                Ok(Box::new(std::iter::from_fn(move || {
                    entered.notify_one();
                    loop {
                        if let Err(error) = checkpoint() {
                            stopped.store(true, Ordering::SeqCst);
                            return Some(Err(error));
                        }
                        if fallback.load(Ordering::SeqCst) {
                            return None;
                        }
                        std::thread::sleep(Duration::from_millis(1));
                    }
                })))
            })
            .unwrap()
        };
        let pool: Arc<dyn MemoryPool> = Arc::new(GreedyMemoryPool::new(8192));
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let context = context(Arc::clone(&pool));
            let stream = scan(&table, &context).await;
            // The Query's future owns its stream, as in the Worker's scoped
            // runtime. Shutdown aborts that future and closes its producer.
            tokio::spawn(async move { stream.collect::<Vec<_>>().await });
            notified(&entered).await;
        });
        runtime.shutdown_timeout(Duration::from_secs(1));
        let drained = stopped.load(Ordering::SeqCst) && pool.reserved() == 0;
        // A failed assertion must still release the test's blocking worker.
        fallback.store(true, Ordering::SeqCst);
        assert!(drained, "runtime shutdown must drain its source producer");
    }
}
