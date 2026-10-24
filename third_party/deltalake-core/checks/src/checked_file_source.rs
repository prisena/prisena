//! Actual checked Page/RowGroups rows beneath the official DeltaScanExec.
//!
//! This excluded adapter owns finite immutable fixture bytes. Metadata replay
//! and DV conversion in its tests remain trusted delegation, not production
//! metadata/DV admission or descriptor/native authority.
//!
//! The caller's current-Query Scope must outlive every downstream batch/array
//! derived from this source. SourceDrain only proves producer Drop; it does not
//! authorize releasing retained leases while downstream owners still live.
//! Only execution of the complete official Delta plan is supported: its
//! validate_execution hook rejects a changed TaskContext before child work.
//! Separately extracting/executing a DataSourceExec child bypasses that hook;
//! FileSource::create_file_opener itself receives no execution TaskContext.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, Weak};

use arrow_array::{ArrayRef, Int64Array, RecordBatch, new_null_array};
use arrow_schema::{DataType, Field, SchemaRef};
use bytes::Bytes;
use datafusion::catalog::Session;
use datafusion::common::tree_node::TreeNodeRecursion;
use datafusion::common::{DataFusionError, Result, ScalarValue};
use datafusion::execution::TaskContext;
use datafusion::physical_expr::PhysicalExpr;
use datafusion::physical_plan::SendableRecordBatchStream;
use datafusion::physical_plan::metrics::ExecutionPlanMetricsSet;
use datafusion_datasource::file::FileSource;
use datafusion_datasource::file_scan_config::FileScanConfig;
use datafusion_datasource::file_stream::{FileOpenFuture, FileOpener};
use datafusion_datasource::{PartitionedFile, TableSchema};
use futures::StreamExt;
use object_store::ObjectStore;
use parquet::arrow::RowNumber;
use prisena_parquet_admission::physical::{
    ExactRangeSource, PhysicalControl, PhysicalError, PhysicalLimits, RangeLimits, RangePurpose,
    prepare_owned, prepare_ranges,
};
use prisena_plugin_sdk::blocking_source::{
    BlockingBatchSource, BlockingBatches, ScanCheckpoint, SourceDrain, SourceWorkingOwner,
    blocking_batch_source,
};
use std::ops::Range;

// Whole-input proof profile, deliberately not a streaming large-file limit.
const MAX_SOURCE_FILES: usize = 64;
const MAX_CAPTURED_BYTES: usize = 8 * 1024 * 1024;
const MAX_QUERY_FILE_READS: usize = 64;
const MAX_RETAINED_BATCHES_PER_FILE: usize = 256;
const WORKING_BYTES: usize = 96 * 1024 * 1024;
const MAX_FIELDS: usize = 514;
const ADAPTER_BASE_BYTES: u64 = 64 * 1024;

fn unsupported(reason: &str) -> DataFusionError {
    DataFusionError::NotImplemented(format!("checked file source: {reason}"))
}

fn physical_error(error: PhysicalError<DataFusionError>) -> DataFusionError {
    let text = error.to_string();
    error
        .into_interrupted()
        .unwrap_or_else(|| DataFusionError::Execution(text))
}

#[derive(Debug)]
struct Ledger {
    used: AtomicU64,
    peak: AtomicU64,
}

impl Ledger {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            used: AtomicU64::new(0),
            peak: AtomicU64::new(0),
        })
    }

    fn reserve(self: &Arc<Self>, bytes: u64) -> Result<Permit> {
        let before = self
            .used
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |used| {
                used.checked_add(bytes)
                    .filter(|next| *next <= WORKING_BYTES as u64)
            })
            .map_err(|_| {
                DataFusionError::ResourcesExhausted(
                    "checked file source joint working allowance exceeded".to_owned(),
                )
            })?;
        self.peak.fetch_max(before + bytes, Ordering::AcqRel);
        Ok(Permit {
            ledger: Arc::clone(self),
            bytes,
        })
    }
}

#[derive(Debug)]
struct Permit {
    ledger: Arc<Ledger>,
    bytes: u64,
}

impl Drop for Permit {
    fn drop(&mut self) {
        self.ledger.used.fetch_sub(self.bytes, Ordering::AcqRel);
    }
}

#[derive(Clone)]
struct Control {
    ledger: Arc<Ledger>,
    check: ScanCheckpoint,
}

impl PhysicalControl for Control {
    type Error = DataFusionError;
    type Permit = Permit;

    fn checkpoint(&mut self) -> Result<()> {
        (self.check)()
    }

    fn reserve(&mut self, bytes: u64) -> Result<Permit> {
        self.ledger.reserve(bytes)
    }
}

// Leases must survive a bare RecordBatch's handoff to the shared executor.
// This finite Query-owned set retains the same prior SDK working charge.
// It never becomes Inspection Session state and holds no back-reference to Scope.
struct FileHold {
    leases: Mutex<Vec<Box<dyn Send + Sync>>>,
    _base: Permit,
    _working: SourceWorkingOwner,
}

impl FileHold {
    fn new(ledger: &Arc<Ledger>, bytes: usize, working: SourceWorkingOwner) -> Result<Arc<Self>> {
        let allowance = (bytes as u64)
            .checked_add(ADAPTER_BASE_BYTES)
            .and_then(|n| n.checked_add((MAX_RETAINED_BATCHES_PER_FILE * 4096) as u64))
            .ok_or_else(|| unsupported("lease-slot allowance overflow"))?;
        let base = ledger.reserve(allowance)?;
        let mut leases = Vec::new();
        leases
            .try_reserve_exact(MAX_RETAINED_BATCHES_PER_FILE)
            .map_err(|_| {
                DataFusionError::ResourcesExhausted(
                    "checked file lease slots unavailable".to_owned(),
                )
            })?;
        Ok(Arc::new(Self {
            leases: Mutex::new(leases),
            _base: base,
            _working: working,
        }))
    }

    fn retain(&self, lease: impl Send + Sync + 'static) -> Result<()> {
        if std::mem::size_of_val(&lease) > 2048 {
            return Err(unsupported("lease object exceeds its prepaid slot"));
        }
        let mut leases = self.leases.lock().unwrap();
        if leases.len() == MAX_RETAINED_BATCHES_PER_FILE {
            return Err(DataFusionError::ResourcesExhausted(
                "checked file retained batch count exceeded".to_owned(),
            ));
        }
        leases.push(Box::new(lease));
        Ok(())
    }
}

/// Already allocated immutable fixture input is explicit here. This adapter
/// reports only actual range callback delivery, never held-FD or avoided I/O.
/// It holds no Scope or control closure: retained leases cannot create a cycle
/// back through Scope.registrations.holds.
#[derive(Debug, Default)]
struct RangeDelivery {
    framing_and_footer_bytes: AtomicU64,
    column_bytes: AtomicU64,
    requests: AtomicUsize,
    largest_request: AtomicUsize,
    live_callback_bytes: AtomicU64,
}
struct FixtureRanges {
    bytes: Arc<[u8]>,
    delivery: Arc<RangeDelivery>,
    _working: SourceWorkingOwner,
}
struct DeliveredRange<P> {
    bytes: Vec<u8>,
    _permit: P,
    _working: SourceWorkingOwner,
    delivery: Arc<RangeDelivery>,
    scratch_bytes: u64,
}
impl<P> AsRef<[u8]> for DeliveredRange<P> {
    fn as_ref(&self) -> &[u8] {
        &self.bytes
    }
}
impl<P> Drop for DeliveredRange<P> {
    fn drop(&mut self) {
        self.delivery
            .live_callback_bytes
            .fetch_sub(self.scratch_bytes, Ordering::AcqRel);
    }
}
impl ExactRangeSource for FixtureRanges {
    type Error = DataFusionError;
    fn length(&self) -> u64 {
        self.bytes.len() as u64
    }
    fn read_exact<C: PhysicalControl<Error = Self::Error>>(
        &self,
        purpose: RangePurpose,
        range: Range<u64>,
        scratch_bytes: u64,
        control: &mut C,
    ) -> Result<Bytes>
    where
        C::Permit: Send + 'static,
    {
        control.checkpoint()?;
        let start = usize::try_from(range.start).map_err(|_| unsupported("range start"))?;
        let end = usize::try_from(range.end).map_err(|_| unsupported("range end"))?;
        let input = self
            .bytes
            .get(start..end)
            .ok_or_else(|| unsupported("exact fixture range"))?;
        if input.len() > 64 * 1024
            || scratch_bytes
                < input.len() as u64 + std::mem::size_of::<DeliveredRange<C::Permit>>() as u64 + 128
        {
            return Err(unsupported("callback scratch/request policy"));
        }
        let permit = control.reserve(scratch_bytes)?;
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(input.len()).map_err(|_| {
            DataFusionError::ResourcesExhausted("fixture range callback allocation".to_owned())
        })?;
        if bytes.capacity() != input.len() {
            return Err(unsupported("callback exact capacity"));
        }
        bytes.extend_from_slice(input);
        control.checkpoint()?;
        self.delivery.requests.fetch_add(1, Ordering::AcqRel);
        self.delivery
            .largest_request
            .fetch_max(bytes.len(), Ordering::AcqRel);
        match purpose {
            RangePurpose::FramingAndFooter => self
                .delivery
                .framing_and_footer_bytes
                .fetch_add(bytes.len() as u64, Ordering::AcqRel),
            RangePurpose::ColumnChunk => self
                .delivery
                .column_bytes
                .fetch_add(bytes.len() as u64, Ordering::AcqRel),
        };
        self.delivery
            .live_callback_bytes
            .fetch_add(scratch_bytes, Ordering::AcqRel);
        Ok(Bytes::from_owner(DeliveredRange {
            bytes,
            _permit: permit,
            _working: self._working.clone(),
            delivery: Arc::clone(&self.delivery),
            scratch_bytes,
        }))
    }
}
#[derive(Clone, Copy)]
enum ReadMode {
    Captured,
    Ranges,
}
type LeasedRow = (RecordBatch, u64, Box<dyn Send + Sync>);
type LeasedRows = Box<dyn Iterator<Item = Result<LeasedRow>> + Send>;
fn boxed_rows(
    rows: impl Iterator<Item = Result<LeasedRow>> + Send + 'static,
) -> Result<LeasedRows> {
    if std::mem::size_of_val(&rows) as u64 > ADAPTER_BASE_BYTES / 2 {
        return Err(unsupported("cursor control storage"));
    }
    Ok(Box::new(rows))
}
fn erased_lease(lease: impl Send + Sync + 'static) -> Result<Box<dyn Send + Sync>> {
    // The existing prepaid 4096-byte output slot covers this leaf lease box
    // plus the small adapter permit/outer retained tuple. No new grant is made.
    if std::mem::size_of_val(&lease) > 2048 {
        return Err(unsupported("leaf lease slot"));
    }
    Ok(Box::new(lease))
}

// Opt-in observer for the actual complete-plan Arc handoff. Ordinary proof
// contexts below retain their earlier resource-only behavior; this observer
// owns no TaskContext/Runtime and manufactures no planning replacement.
#[derive(Debug)]
struct ActualHandoff {
    expected: usize,
    session_id: String,
    runtime: Weak<datafusion::execution::runtime_env::RuntimeEnv>,
    pool: Weak<dyn datafusion::execution::memory_pool::MemoryPool>,
    options: Weak<datafusion::common::config::ConfigOptions>,
    actual: Mutex<Weak<TaskContext>>,
    binds: AtomicUsize,
    opener_tasks: Mutex<Vec<Weak<TaskContext>>>,
}
impl ActualHandoff {
    fn new(actual: &Arc<TaskContext>) -> Arc<Self> {
        Arc::new(Self {
            expected: Arc::as_ptr(actual) as usize,
            session_id: actual.session_id().to_owned(),
            runtime: Arc::downgrade(&actual.runtime_env()),
            pool: Arc::downgrade(actual.memory_pool()),
            options: Arc::downgrade(actual.session_config().options()),
            actual: Mutex::new(Weak::new()),
            binds: AtomicUsize::new(0),
            opener_tasks: Mutex::new(Vec::new()),
        })
    }
    fn validate_session(&self, session: &dyn Session) -> Result<()> {
        if self.session_id != session.session_id()
            || !Weak::ptr_eq(&self.runtime, &Arc::downgrade(session.runtime_env()))
            || !Weak::ptr_eq(
                &self.pool,
                &Arc::downgrade(&session.runtime_env().memory_pool),
            )
            || !Weak::ptr_eq(&self.options, &Arc::downgrade(session.config().options()))
        {
            return Err(execution_mismatch());
        }
        Ok(())
    }
    fn validate(&self, actual: &TaskContext) -> Result<()> {
        if self.expected != std::ptr::from_ref(actual) as usize
            || self.session_id != actual.session_id()
            || !Weak::ptr_eq(&self.runtime, &Arc::downgrade(&actual.runtime_env()))
            || !Weak::ptr_eq(&self.pool, &Arc::downgrade(actual.memory_pool()))
            || !Weak::ptr_eq(
                &self.options,
                &Arc::downgrade(actual.session_config().options()),
            )
        {
            return Err(execution_mismatch());
        }
        Ok(())
    }
    fn bind(&self, actual: &Arc<TaskContext>) -> Result<()> {
        self.validate(actual)?;
        *self.actual.lock().unwrap() = Arc::downgrade(actual);
        self.binds.fetch_add(1, Ordering::AcqRel);
        Ok(())
    }
    fn opener_task(&self) -> Result<Arc<TaskContext>> {
        let actual = self
            .actual
            .lock()
            .unwrap()
            .upgrade()
            .ok_or_else(execution_mismatch)?;
        self.validate(&actual)?;
        self.opener_tasks
            .lock()
            .unwrap()
            .push(Arc::downgrade(&actual));
        Ok(actual)
    }
}

#[derive(Debug)]
struct ExecutionBinding {
    task: Arc<TaskContext>,
}

impl ExecutionBinding {
    fn matches(&self, actual: &TaskContext) -> bool {
        self.task.session_id() == actual.session_id()
            && Arc::ptr_eq(&self.task.runtime_env(), &actual.runtime_env())
            && Arc::ptr_eq(self.task.memory_pool(), actual.memory_pool())
            // SessionConfig clones share this immutable, copy-on-write options
            // Arc. A changed/reconstructed option set is not this frozen Query.
            && Arc::ptr_eq(
                self.task.session_config().options(),
                actual.session_config().options(),
            )
    }
}

fn execution_mismatch() -> DataFusionError {
    DataFusionError::Execution(
        "checked file source execution context differs from its frozen Query binding".to_owned(),
    )
}

// Closing and SDK producer registration share this one lock. A drain cannot
// return while an already-validated plan is about to register an unseen source.
struct Registrations {
    closing: bool,
    holds: Vec<Arc<FileHold>>,
    drains: Vec<SourceDrain>,
}

struct Scope {
    execution: Mutex<Option<ExecutionBinding>>,
    files: BTreeMap<String, Arc<[u8]>>,
    nullable_missing: BTreeMap<String, Arc<BTreeSet<String>>>,
    registrations: Mutex<Registrations>,
    cancelled: AtomicBool,
    constructed: AtomicUsize,
    observed_rows: AtomicUsize,
    checked_positions: Mutex<Vec<u64>>,
    range_delivery: Arc<RangeDelivery>,
}

impl fmt::Debug for Scope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CheckedFileScope")
            .field("files", &self.files.len())
            .field("constructed", &self.constructed.load(Ordering::Acquire))
            .finish_non_exhaustive()
    }
}

impl Scope {
    fn new(files: BTreeMap<String, Arc<[u8]>>) -> Result<Arc<Self>> {
        Self::with_evolution(files, BTreeMap::new())
    }

    fn with_evolution(
        files: BTreeMap<String, Arc<[u8]>>,
        nullable_missing: BTreeMap<String, Arc<BTreeSet<String>>>,
    ) -> Result<Arc<Self>> {
        let rule_count = nullable_missing
            .values()
            .map(|fields| fields.len())
            .sum::<usize>();
        let rule_bytes = nullable_missing
            .values()
            .flat_map(|fields| fields.iter())
            .try_fold(0usize, |total, name| total.checked_add(name.len()));
        if rule_count > 512 || rule_bytes.is_none_or(|bytes| bytes > 64 * 1024) {
            return Err(unsupported("admitted schema-evolution aggregate bounds"));
        }
        if nullable_missing.iter().any(|(key, fields)| {
            !files.contains_key(key)
                || fields.len() > 512
                || fields
                    .iter()
                    .any(|name| name.is_empty() || name.len() > 1024)
        }) {
            return Err(unsupported("admitted schema-evolution map bounds"));
        }
        let total = files
            .values()
            .try_fold(0usize, |sum, bytes| sum.checked_add(bytes.len()));
        if files.len() > MAX_SOURCE_FILES
            || total.is_none_or(|bytes| bytes > MAX_CAPTURED_BYTES)
            || files.keys().any(|key| key.is_empty() || key.len() > 4096)
        {
            return Err(unsupported("finite source inventory bounds"));
        }
        Ok(Arc::new(Self {
            execution: Mutex::new(None),
            files,
            nullable_missing,
            registrations: Mutex::new(Registrations {
                closing: false,
                holds: Vec::with_capacity(MAX_QUERY_FILE_READS),
                drains: Vec::with_capacity(MAX_QUERY_FILE_READS),
            }),
            cancelled: AtomicBool::new(false),
            constructed: AtomicUsize::new(0),
            observed_rows: AtomicUsize::new(0),
            checked_positions: Mutex::new(Vec::new()),
            range_delivery: Arc::new(RangeDelivery::default()),
        }))
    }

    fn bind_execution(&self, task: Arc<TaskContext>) -> Result<Arc<TaskContext>> {
        let registrations = self.registrations.lock().unwrap();
        self.check_live(&registrations)?;
        let mut captured = self.execution.lock().unwrap();
        match captured.as_ref() {
            Some(binding) => {
                if !binding.matches(task.as_ref()) {
                    return Err(execution_mismatch());
                }
                Ok(Arc::clone(&binding.task))
            }
            None => {
                *captured = Some(ExecutionBinding {
                    task: Arc::clone(&task),
                });
                Ok(task)
            }
        }
    }

    fn validate_execution(&self, actual: &TaskContext) -> Result<()> {
        let registrations = self.registrations.lock().unwrap();
        self.check_live(&registrations)?;
        let captured = self.execution.lock().unwrap();
        if captured
            .as_ref()
            .is_none_or(|binding| !binding.matches(actual))
        {
            return Err(execution_mismatch());
        }
        Ok(())
    }

    fn checkpoint(&self) -> Result<()> {
        let registrations = self.registrations.lock().unwrap();
        self.check_live(&registrations)
    }

    fn check_live(&self, registrations: &Registrations) -> Result<()> {
        // Cancellation keeps its original reason even if drain also sealed
        // the scope or an SDK receiver was concurrently closed.
        if self.cancelled.load(Ordering::Acquire) {
            return Err(DataFusionError::Execution(
                "checked file scope cancelled".to_owned(),
            ));
        }
        if registrations.closing {
            return Err(DataFusionError::Execution(
                "checked file scope closed".to_owned(),
            ));
        }
        Ok(())
    }

    fn hold(&self, hold: Arc<FileHold>) -> Result<()> {
        let mut registrations = self.registrations.lock().unwrap();
        self.check_live(&registrations)?;
        if registrations.holds.len() == MAX_QUERY_FILE_READS {
            return Err(unsupported("finite Query file-reader count"));
        }
        registrations.holds.push(hold);
        Ok(())
    }

    fn execute_registered(
        &self,
        source: BlockingBatchSource,
        task: Arc<TaskContext>,
    ) -> Result<SendableRecordBatchStream> {
        let mut registrations = self.registrations.lock().unwrap();
        self.check_live(&registrations)?;
        if registrations.drains.len() == MAX_QUERY_FILE_READS {
            return Err(unsupported("finite Query producer count"));
        }
        registrations.drains.push(source.drain.clone());
        // SDK registration and its prior pool admission are synchronous. Keep
        // them inside the same lock as the closing transition; no factory can
        // register after the drain snapshot has been taken.
        Ok(source.execute(task))
    }

    async fn drain(&self) -> Result<()> {
        let drains = {
            let mut registrations = self.registrations.lock().unwrap();
            registrations.closing = true;
            registrations.drains.clone()
        };
        let mut failure = None;
        for drain in drains {
            if let Err(error) = drain.close_and_wait().await {
                failure.get_or_insert(error);
            }
        }
        match failure {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }
}

#[derive(Clone)]
struct CheckedFileSource {
    mode: ReadMode,
    schema: TableSchema,
    scope: Arc<Scope>,
    task: Option<Arc<TaskContext>>,
    actual_handoff: Option<Arc<ActualHandoff>>,
    batch_size: usize,
    metrics: ExecutionPlanMetricsSet,
}

impl CheckedFileSource {
    fn new(schema: TableSchema, scope: Arc<Scope>, session: &dyn Session) -> Result<Self> {
        Self::with_handoff(schema, scope, session, None)
    }
    fn with_handoff(
        schema: TableSchema,
        scope: Arc<Scope>,
        session: &dyn Session,
        actual_handoff: Option<Arc<ActualHandoff>>,
    ) -> Result<Self> {
        if schema.table_schema().fields().len() > MAX_FIELDS
            || schema.table_partition_cols().len() != 1
            || schema.virtual_columns().len() > 1
        {
            return Err(unsupported("physical/partition/virtual schema bounds"));
        }
        for field in schema.file_schema().fields() {
            if !supported_scalar(field.data_type()) || field.extension_type_name().is_some() {
                return Err(unsupported("file type, view, nested or extension mapping"));
            }
        }
        for field in schema.virtual_columns() {
            field.try_extension_type::<RowNumber>().map_err(|_| {
                unsupported("only the physical RowNumber virtual field is admitted")
            })?;
        }
        let task = match &actual_handoff {
            Some(handoff) => {
                handoff.validate_session(session)?;
                None
            }
            None => Some(scope.bind_execution(session.task_ctx())?),
        };
        Ok(Self {
            mode: ReadMode::Captured,
            schema,
            scope,
            task,
            actual_handoff,
            batch_size: session.config().batch_size().clamp(1, 256),
            metrics: ExecutionPlanMetricsSet::new(),
        })
    }
}

impl FileSource for CheckedFileSource {
    fn create_file_opener(
        &self,
        _store: Arc<dyn ObjectStore>,
        _config: &FileScanConfig,
        _partition: usize,
    ) -> Result<Arc<dyn FileOpener>> {
        self.scope.checkpoint()?;
        Ok(Arc::new(CheckedOpener {
            source: self.clone(),
        }))
    }

    fn table_schema(&self) -> &TableSchema {
        &self.schema
    }

    fn with_batch_size(&self, batch_size: usize) -> Arc<dyn FileSource> {
        Arc::new(Self {
            batch_size: batch_size.clamp(1, 256),
            ..self.clone()
        })
    }

    fn metrics(&self) -> &ExecutionPlanMetricsSet {
        &self.metrics
    }

    fn file_type(&self) -> &str {
        match self.mode {
            ReadMode::Captured => "checked-parquet",
            ReadMode::Ranges => "checked-parquet-ranges",
        }
    }

    fn supports_repartitioning(&self) -> bool {
        false
    }

    fn apply_expressions(
        &self,
        _f: &mut dyn FnMut(&Arc<dyn PhysicalExpr>) -> Result<TreeNodeRecursion>,
    ) -> Result<TreeNodeRecursion> {
        Ok(TreeNodeRecursion::Continue)
    }
}

struct CheckedOpener {
    source: CheckedFileSource,
}

impl FileOpener for CheckedOpener {
    fn open(&self, file: PartitionedFile) -> Result<FileOpenFuture> {
        self.source.scope.checkpoint()?;
        if file.range.is_some() || file.arrow_schema.is_some() || !file.extensions.is_empty() {
            return Err(unsupported("range, caller schema or file extension"));
        }
        let key = file.object_meta.location.as_ref();
        let bytes = self
            .source
            .scope
            .files
            .get(key)
            .filter(|bytes| bytes.len() as u64 == file.object_meta.size)
            .cloned()
            .ok_or_else(|| unsupported("unknown exact data-file identity"))?;
        if file.partition_values.len() != self.source.schema.table_partition_cols().len() {
            return Err(unsupported("file-ID partition count"));
        }
        for (value, field) in file
            .partition_values
            .iter()
            .zip(self.source.schema.table_partition_cols())
        {
            check_partition(value, field)?;
        }
        let allowed_missing = self
            .source
            .scope
            .nullable_missing
            .get(key)
            .cloned()
            .unwrap_or_else(|| Arc::new(BTreeSet::new()));
        let source = self.source.clone();
        let schema = Arc::clone(source.schema.table_schema());
        let output_schema = Arc::clone(&schema);
        let scope = Arc::clone(&source.scope);
        let task = match &source.actual_handoff {
            Some(handoff) => handoff.opener_task()?,
            None => Arc::clone(source.task.as_ref().expect("ordinary proof source task")),
        };
        let batch_limit = source.batch_size;
        let factory = move |requested: usize,
                            receiver_check: ScanCheckpoint,
                            working: SourceWorkingOwner|
              -> Result<BlockingBatches> {
            scope.checkpoint()?;
            receiver_check()?;
            let ledger = Ledger::new();
            let hold = FileHold::new(&ledger, bytes.len(), working.clone())?;
            scope.hold(Arc::clone(&hold))?;
            let source_scope = Arc::clone(&scope);
            let check: ScanCheckpoint = Arc::new(move || {
                source_scope.checkpoint()?;
                receiver_check()
            });
            let mut control = Control {
                ledger: Arc::clone(&ledger),
                check: Arc::clone(&check),
            };
            scope.constructed.fetch_add(1, Ordering::AcqRel);
            let mut cursor: LeasedRows = match source.mode {
                ReadMode::Captured => {
                    let prepared = prepare_owned(
                        Arc::clone(&bytes),
                        working,
                        PhysicalLimits::default(),
                        &mut control,
                    )
                    .map_err(physical_error)?;
                    let leaves: Vec<usize> = (0..prepared.schema().num_columns()).collect();
                    if leaves.is_empty() {
                        return Err(unsupported("empty physical schema has no checked rows"));
                    }
                    let cursor = prepared
                        .reader(&leaves, requested.min(batch_limit).clamp(1, 256), control)
                        .map_err(physical_error)?;
                    boxed_rows(cursor.map(|batch| {
                        let (batch, row, lease) = batch.map_err(physical_error)?.into_parts();
                        Ok((batch, row, erased_lease(lease)?))
                    }))?
                }
                ReadMode::Ranges => {
                    let ranges = FixtureRanges {
                        bytes: Arc::clone(&bytes),
                        delivery: Arc::clone(&scope.range_delivery),
                        _working: working.clone(),
                    };
                    let prepared = prepare_ranges(
                        ranges,
                        working,
                        RangeLimits::bounded_columns(),
                        &mut control,
                    )
                    .map_err(physical_error)?;
                    let leaves: Vec<usize> = (0..prepared.schema().num_columns()).collect();
                    if leaves.is_empty() {
                        return Err(unsupported("empty physical schema has no checked rows"));
                    }
                    let cursor = prepared
                        .reader(&leaves, requested.min(batch_limit).clamp(1, 256), control)
                        .map_err(physical_error)?;
                    boxed_rows(cursor.map(|batch| {
                        let (batch, row, lease) = batch.map_err(physical_error)?.into_parts();
                        Ok((batch, row, erased_lease(lease)?))
                    }))?
                }
            };
            let scope = Arc::clone(&scope);
            let fields = source.schema.clone();
            let partitions = file.partition_values.clone();
            let allowed_missing = Arc::clone(&allowed_missing);
            let output_schema = Arc::clone(&output_schema);
            let hold = Arc::clone(&hold);
            let mut stopped = false;
            let batches = std::iter::from_fn(move || {
                if stopped {
                    return None;
                }
                let outcome = (|| {
                    check()?;
                    let Some(batch) = cursor.next() else {
                        stopped = true;
                        return Ok(None);
                    };
                    let (batch, first_row, leaf_lease) = batch?;
                    let rows = batch.num_rows();
                    let allowance = adapter_allowance(rows, fields.table_schema().fields().len())?;
                    let permit = ledger.reserve(allowance)?;
                    let batch = adapt_batch(
                        &batch,
                        first_row,
                        &fields,
                        &partitions,
                        &allowed_missing,
                        &output_schema,
                    )?;
                    hold.retain((leaf_lease, permit))?;
                    scope.observed_rows.fetch_add(rows, Ordering::AcqRel);
                    // Trace storage is bounded by file rows/readers and charged
                    // under the adapter margin. It is test evidence only.
                    let mut positions = scope.checked_positions.lock().unwrap();
                    if positions.len().saturating_add(rows) > 16_384 {
                        return Err(unsupported("finite physical position trace"));
                    }
                    positions.extend(first_row..first_row + rows as u64);
                    check()?;
                    Ok(Some(batch))
                })();
                match outcome {
                    Ok(value) => value.map(Ok),
                    Err(error) => {
                        stopped = true;
                        Some(Err(error))
                    }
                }
            });
            if std::mem::size_of_val(&batches) as u64 > ADAPTER_BASE_BYTES / 2 {
                return Err(unsupported("batch adapter control storage"));
            }
            Ok(Box::new(batches))
        };
        let source = blocking_batch_source(schema, WORKING_BYTES, factory);
        let stream = self.source.scope.execute_registered(source, task)?;
        Ok(Box::pin(async move { Ok(stream.boxed()) }))
    }
}

fn supported_scalar(data_type: &DataType) -> bool {
    matches!(
        data_type,
        DataType::Boolean | DataType::Int32 | DataType::Int64 | DataType::Utf8 | DataType::Binary
    )
}

fn adapter_allowance(rows: usize, fields: usize) -> Result<u64> {
    if rows > 256 || fields > MAX_FIELDS {
        return Err(unsupported("adapter row/field bound"));
    }
    (rows as u64)
        .checked_mul(fields as u64)
        .and_then(|n| n.checked_mul(64))
        .and_then(|n| n.checked_add((fields as u64) * 4096))
        .and_then(|n| n.checked_add(ADAPTER_BASE_BYTES))
        .ok_or_else(|| unsupported("adapter allowance arithmetic"))
}

fn check_partition(value: &ScalarValue, field: &Field) -> Result<()> {
    if value.data_type() != *field.data_type() {
        return Err(unsupported("file-ID partition type"));
    }
    match value {
        ScalarValue::Dictionary(key, value) if key.as_ref() == &DataType::UInt16 => {
            match value.as_ref() {
                ScalarValue::Utf8(Some(id)) if id.len() <= 64 => Ok(()),
                _ => Err(unsupported("bounded file-ID partition value")),
            }
        }
        _ => Err(unsupported(
            "only UInt16/Utf8 file-ID dictionaries are admitted",
        )),
    }
}

fn adapt_batch(
    input: &RecordBatch,
    first_row: u64,
    table: &TableSchema,
    partitions: &[ScalarValue],
    allowed_missing: &BTreeSet<String>,
    output: &SchemaRef,
) -> Result<RecordBatch> {
    if partitions.len() != table.table_partition_cols().len() {
        return Err(unsupported("file-ID partition count"));
    }
    let mut arrays: Vec<ArrayRef> = Vec::with_capacity(output.fields().len());
    for field in table.file_schema().fields() {
        if !supported_scalar(field.data_type()) {
            return Err(unsupported("unadmitted output type"));
        }
        match input.schema().index_of(field.name()) {
            Ok(index) => {
                let array = input.column(index);
                if array.data_type() != field.data_type() {
                    return Err(unsupported("unproven physical cast"));
                }
                if !field.is_nullable() && array.null_count() != 0 {
                    return Err(unsupported("required physical field contains null"));
                }
                arrays.push(Arc::clone(array));
            }
            Err(_) if field.is_nullable() && allowed_missing.contains(field.name()) => {
                // Only the caller's explicit admitted additive-evolution rule
                // permits synthesizing a null column for this physical file.
                arrays.push(new_null_array(field.data_type(), input.num_rows()));
            }
            Err(_) => {
                return Err(unsupported(
                    "missing physical field has no admitted evolution rule",
                ));
            }
        }
    }
    for (value, field) in partitions.iter().zip(table.table_partition_cols()) {
        check_partition(value, field)?;
        arrays.push(value.to_array_of_size(input.num_rows())?);
    }
    for field in table.virtual_columns() {
        field
            .try_extension_type::<RowNumber>()
            .map_err(|_| unsupported("unadmitted virtual field"))?;
        let end = first_row
            .checked_add(input.num_rows() as u64)
            .filter(|end| *end <= i64::MAX as u64)
            .ok_or_else(|| unsupported("physical row index overflow"))?;
        arrays.push(Arc::new(Int64Array::from_iter_values(
            (first_row..end).map(|row| row as i64),
        )));
    }
    RecordBatch::try_new(Arc::clone(output), arrays).map_err(Into::into)
}

mod tests;

// Test-only facade over the EXISTING checked source and ActualHandoff. No copy
// of capture, adaptation, stream, producer, Scope drain or Task binding logic.
#[derive(Clone, Debug)]
pub(crate) struct PreviewFscFixtureSource {
    scope: Arc<Scope>,
    handoff: Arc<ActualHandoff>,
}
impl PreviewFscFixtureSource {
    pub(crate) fn new(
        files: BTreeMap<String, Arc<[u8]>>,
        actual: &Arc<TaskContext>,
    ) -> Result<Self> {
        Ok(Self {
            scope: Scope::new(files)?,
            handoff: ActualHandoff::new(actual),
        })
    }
    pub(crate) fn source(
        &self,
        schema: TableSchema,
        session: &dyn Session,
    ) -> Result<Arc<dyn FileSource>> {
        Ok(Arc::new(CheckedFileSource::with_handoff(
            schema,
            self.scope.clone(),
            session,
            Some(self.handoff.clone()),
        )?))
    }
    pub(crate) fn validate_session(&self, actual: &dyn Session) -> Result<()> {
        self.handoff.validate_session(actual)
    }
    pub(crate) fn validate_execution(&self, actual: &TaskContext) -> Result<()> {
        self.scope.checkpoint()?;
        self.handoff.validate(actual)
    }
    pub(crate) fn bind(&self, actual: &Arc<TaskContext>) -> Result<()> {
        self.handoff.bind(actual)
    }
    pub(crate) fn checkpoint(&self) -> Result<()> {
        self.scope.checkpoint()
    }
    pub(crate) async fn drain(&self) -> Result<()> {
        self.scope.drain().await
    }
    pub(crate) fn binds(&self) -> usize {
        self.handoff.binds.load(Ordering::Acquire)
    }
    pub(crate) fn all_openers_use(&self, actual: &Weak<TaskContext>) -> bool {
        let values = self.handoff.opener_tasks.lock().unwrap();
        !values.is_empty() && values.iter().all(|value| Weak::ptr_eq(value, actual))
    }
    pub(crate) fn task_is_not_retained_by_planning(&self) -> bool {
        self.scope.execution.lock().unwrap().is_none()
    }
}
