//! Real Hosted Query/encode/account wiring for the canonical value-only hold.
//! The fresh synthetic scan pays P/W from the actual Query, not from a retained
//! Session or MemTable. This proves no native decoder, native Layout, Source FD,
//! RSS bound or DuckDB row admission. Framework observers are test storage.
use super::*;
use datafusion::arrow::array::UInt64Array;
use datafusion::arrow::buffer::{Buffer, ScalarBuffer};
use datafusion::arrow::datatypes::{DataType, Field, Schema, SchemaRef};
use datafusion::catalog::streaming::StreamingTable;
use datafusion::catalog::{Session, TableProvider};
use datafusion::error::Result as EngineResult;
use datafusion::execution::TaskContext;
use datafusion::execution::runtime_env::RuntimeEnv;
use datafusion::logical_expr::{Expr, TableType};
use datafusion::physical_plan::streaming::PartitionStream;
use datafusion::physical_plan::{ExecutionPlan, SendableRecordBatchStream};
use prisena_format_plugin_contract::PlatformIdentity;
use prisena_format_plugin_contract::grpc_wire::OwnerReference;
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterResult, FormatWorkerAdapter, JobExecutionContext,
    QueryMemoryAccount, QueryMemoryLedger, RetainedProjectionRequest,
};
use prisena_plugin_sdk::adapter::{
    DefaultFormatAdapter, GuardFuture, QueryTable, QueryTableGuard, QueryTableRequest,
    RetainedValueOwner,
};
use prisena_plugin_sdk::blocking_source::{
    BlockingBatchSource, SourceDrain, funded_blocking_batch_source,
};
use prisena_plugin_sdk::catalog::AdapterContribution;
use prisena_plugin_sdk::query_funding::{
    PlanningLease, QueryPlanningOwner, QueryWorkingOwner, WorkingLease,
};
use prisena_plugin_sdk::session_admission::SessionAdmission;
use std::future::Future;
use std::pin::Pin;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex, Weak, mpsc};

const P: usize = 128 * 1024;
const W: usize = 128 * 1024;

#[derive(Default)]
struct Probe {
    fail_retirement: bool,
    ledger: Mutex<Option<Arc<QueryMemoryLedger>>>,
    account: Mutex<Option<QueryMemoryAccount>>,
    gate: (Mutex<bool>, Condvar),
    retirement_entered: AtomicBool,
    runtime_dropped: AtomicBool,
    guards: AtomicUsize,
    encodes: AtomicUsize,
    guard_gone_at_encode: AtomicBool,
    runtime_provider_gone_at_encode: AtomicBool,
    providers: AtomicUsize,
    partitions: AtomicUsize,
    readers: AtomicUsize,
    payloads: AtomicUsize,
    factories: AtomicUsize,
    executions: AtomicUsize,
    source_fences: AtomicUsize,
    retained_at_source_fence: AtomicBool,
    hook_reserved: AtomicU64,
    return_reserved: AtomicU64,
    returned: AtomicBool,
    adapter_returned_success: AtomicBool,
    zero_before_runtime_close: AtomicBool,
    payload_drop_saw_fault: AtomicBool,
    escaped: Mutex<Option<Buffer>>,
}
impl Probe {
    fn ledger(&self) -> Arc<QueryMemoryLedger> {
        self.ledger.lock().unwrap().as_ref().unwrap().clone()
    }
    fn account(&self) -> QueryMemoryAccount {
        self.account.lock().unwrap().as_ref().unwrap().clone()
    }
    fn release(&self) {
        *self.gate.0.lock().unwrap() = true;
        self.gate.1.notify_all();
    }
    fn assert_source_gone_at_actual_encoder(&self) {
        assert_eq!(self.encodes.load(Ordering::Acquire), 1);
        assert!(
            self.guard_gone_at_encode.load(Ordering::Acquire),
            "actual outer Job kept its source guard alive into Results encoding"
        );
        assert!(self.runtime_provider_gone_at_encode.load(Ordering::Acquire));
    }
    fn await_retirement(&self) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !self.retirement_entered.load(Ordering::Acquire) {
            assert!(
                Instant::now() < deadline,
                "actual Query did not reach its Some hook"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}
struct Release(Arc<Probe>);
impl Drop for Release {
    fn drop(&mut self) {
        self.0.release();
    }
}

struct Payload {
    values: [u64; 3],
    probe: Arc<Probe>,
    _paid: WorkingLease,
}
// The allocation exposes only immutable initialized u64 bytes. Neither the
// original payment nor test observers permit mutation of those bytes, and an
// unwind cannot invalidate a still-owned allocation. Their internal accounting
// synchronization is not exposed as mutable payload state through Arrow.
impl std::panic::RefUnwindSafe for Payload {}

impl Drop for Payload {
    fn drop(&mut self) {
        self.probe
            .payload_drop_saw_fault
            .store(self.probe.ledger().usage().fault, Ordering::Release);
        self.probe.payloads.fetch_sub(1, Ordering::SeqCst);
    }
}
// Physical buffer destruction precedes the independent original W owner and
// covering control lease. No source, provider or TaskContext enters this anchor.
struct Anchor {
    buffer: Buffer,
    _original: QueryWorkingOwner,
    _paid: WorkingLease,
}
struct Values {
    anchor: Mutex<Option<Anchor>>,
    probe: Arc<Probe>,
    runtime: Weak<RuntimeEnv>,
    _paid: Option<PlanningLease>,
}
impl Drop for Values {
    fn drop(&mut self) {
        let probe = &self.probe;
        assert!(probe.runtime_dropped.load(Ordering::Acquire));
        assert!(
            self.runtime.upgrade().is_none(),
            "actual Session/TaskContext survived encoding"
        );
        assert_eq!(probe.providers.load(Ordering::SeqCst), 0);
        assert_eq!(probe.partitions.load(Ordering::SeqCst), 0);
        assert_eq!(probe.readers.load(Ordering::SeqCst), 0);
        assert_eq!(probe.factories.load(Ordering::SeqCst), 1);
        assert_eq!(probe.executions.load(Ordering::SeqCst), 1);
        assert_eq!(probe.source_fences.load(Ordering::SeqCst), 1);
        assert!(probe.retained_at_source_fence.load(Ordering::Acquire));
        assert_eq!(probe.payloads.load(Ordering::SeqCst), 1);
        let aliases = self
            .anchor
            .get_mut()
            .unwrap()
            .as_ref()
            .unwrap()
            .buffer
            .strong_count();
        assert_eq!(aliases, if probe.fail_retirement { 2 } else { 1 });
        let reserved = probe.account().reserved();
        assert!(reserved >= (P + W) as u64);
        probe.hook_reserved.store(reserved, Ordering::Release);
        probe.retirement_entered.store(true, Ordering::Release);
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut release = probe.gate.0.lock().unwrap();
        while !*release {
            let left = deadline
                .checked_duration_since(Instant::now())
                .expect("test did not release Some hook");
            let (next, timeout) = probe.gate.1.wait_timeout(release, left).unwrap();
            release = next;
            assert!(!timeout.timed_out(), "test did not release Some hook");
        }
        drop(release);
        if aliases > 1 {
            // Retain only immutable value anchors and their original P/W.
            // The concrete keeper cannot return an error from Drop. Forgetting
            // these original owners refuses reusable credit; the common real
            // Job verify_zero fence, not this observer, poisons the epoch.
            std::mem::forget(self.anchor.get_mut().unwrap().take());
            std::mem::forget(self._paid.take());
            return;
        }
        drop(self.anchor.get_mut().unwrap().take());
        assert_eq!(probe.payloads.load(Ordering::SeqCst), 0);
        drop(self._paid.take());
    }
}

struct RuntimeCanary {
    probe: Arc<Probe>,
    _paid: PlanningLease,
}
impl Drop for RuntimeCanary {
    fn drop(&mut self) {
        self.probe.runtime_dropped.store(true, Ordering::Release);
    }
}
struct Reader {
    batch: Option<RecordBatch>,
    probe: Arc<Probe>,
    _paid: WorkingLease,
}
impl Iterator for Reader {
    type Item = EngineResult<RecordBatch>;
    fn next(&mut self) -> Option<Self::Item> {
        self.batch.take().map(Ok)
    }
}
impl Drop for Reader {
    fn drop(&mut self) {
        self.probe.readers.fetch_sub(1, Ordering::SeqCst);
    }
}
struct Partition {
    source: BlockingBatchSource,
    schema: SchemaRef,
    planning: QueryPlanningOwner,
    actual_task: usize,
    probe: Arc<Probe>,
    _paid: PlanningLease,
}
impl std::fmt::Debug for Partition {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SyntheticFundedRetirementPartition")
    }
}
impl PartitionStream for Partition {
    fn schema(&self) -> &SchemaRef {
        &self.schema
    }
    fn execute(&self, task: Arc<TaskContext>) -> SendableRecordBatchStream {
        assert_eq!(Arc::as_ptr(&task) as usize, self.actual_task);
        self.planning.validate_resource_context(&task).unwrap();
        self.probe.executions.fetch_add(1, Ordering::SeqCst);
        self.source.execute(task)
    }
}
impl Drop for Partition {
    fn drop(&mut self) {
        self.probe.partitions.fetch_sub(1, Ordering::SeqCst);
    }
}
struct Table {
    inner: StreamingTable,
    probe: Arc<Probe>,
    _paid: PlanningLease,
}
impl std::fmt::Debug for Table {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SyntheticFundedRetirementTable")
    }
}
impl TableProvider for Table {
    fn schema(&self) -> SchemaRef {
        self.inner.schema()
    }
    fn table_type(&self) -> TableType {
        TableType::Base
    }
    fn scan<'a, 'b, 'c, 'd, 'e>(
        &'a self,
        state: &'b dyn Session,
        projection: Option<&'c Vec<usize>>,
        filters: &'d [Expr],
        limit: Option<usize>,
    ) -> Pin<Box<dyn Future<Output = EngineResult<Arc<dyn ExecutionPlan>>> + Send + 'e>>
    where
        'a: 'e,
        'b: 'e,
        'c: 'e,
        'd: 'e,
        Self: 'e,
    {
        self.inner.scan(state, projection, filters, limit)
    }
}
impl Drop for Table {
    fn drop(&mut self) {
        self.probe.providers.fetch_sub(1, Ordering::SeqCst);
    }
}
struct Guard {
    inner: Arc<dyn QueryTableGuard>,
    drain: SourceDrain,
    values: Arc<Values>,
    _paid: PlanningLease,
}
impl Drop for Guard {
    fn drop(&mut self) {
        self.values.probe.guards.fetch_sub(1, Ordering::SeqCst);
    }
}
impl QueryTableGuard for Guard {
    fn request_stop(&self) {
        self.inner.request_stop();
        let _ = self.drain.request_close();
    }
    fn retained_value_owner(&self) -> Option<RetainedValueOwner> {
        Some(RetainedValueOwner::from_arc(self.values.clone()))
    }
    fn validate_after_execution(&self) -> GuardFuture<'_> {
        Box::pin(async {
            self.drain
                .close_and_wait()
                .await
                .map_err(|_| AdapterFailure::new("syntheticDrainFailed", "values"))?;
            assert_eq!(self.values.probe.readers.load(Ordering::SeqCst), 0);
            let count = self
                .values
                .anchor
                .lock()
                .unwrap()
                .as_ref()
                .unwrap()
                .buffer
                .strong_count();
            self.values
                .probe
                .retained_at_source_fence
                .store(count > 1, Ordering::Release);
            self.values
                .probe
                .source_fences
                .fetch_add(1, Ordering::SeqCst);
            self.inner.validate_after_execution().await
        })
    }
    fn source_failure(&self) -> Option<AdapterFailure> {
        self.inner.source_failure()
    }
    fn engine_failure_subject(&self) -> Option<&'static str> {
        self.inner.engine_failure_subject()
    }
}

struct Adapter {
    inner: Arc<dyn DefaultFormatAdapter>,
    probe: Arc<Probe>,
}
impl DefaultFormatAdapter for Adapter {
    fn local_live_read_profile(
        &self,
        operation: &str,
    ) -> Option<prisena_plugin_sdk::adapter::LocalLiveReadProfile> {
        self.inner.local_live_read_profile(operation)
    }
    fn execute_local_live_read(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
        actual: prisena_plugin_sdk::adapter::LocalLiveReadContext<'_>,
    ) -> Result<AdapterResult, AdapterFailure> {
        self.inner.execute_local_live_read(job, context, actual)
    }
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
        assert_eq!(request.task_context.memory_pool().name(), "QueryMemoryPool");
        let planning = QueryPlanningOwner::admit(request.task_context, P).unwrap();
        // A finite test allowance precedes each of this fixture's bounded owned
        // schema/control constructors. This is not a production native Layout.
        let values_paid = planning.reserve(64 * 1024).unwrap();
        let values = Arc::new(Values {
            anchor: Mutex::new(None),
            probe: self.probe.clone(),
            runtime: Arc::downgrade(&request.task_context.runtime_env()),
            _paid: Some(values_paid),
        });
        let canary = RuntimeCanary {
            probe: self.probe.clone(),
            _paid: planning.reserve(8 * 1024).unwrap(),
        };
        let (entered, entered_rx) = mpsc::sync_channel(1);
        drop(request.query_runtime.spawn(async move {
            let _canary = canary;
            entered.send(()).unwrap();
            std::future::pending::<()>().await;
        }));
        // Binding runs outside the single-thread Query runtime. Wait in the
        // blocking source factory once the runtime is actually driving tasks.
        let entered_rx = Mutex::new(entered_rx);
        let schema = Arc::new(Schema::new(vec![Field::new("id", DataType::UInt64, false)]));
        let held_values = values.clone();
        let held_schema = schema.clone();
        let source = funded_blocking_batch_source(
            schema.clone(),
            W,
            planning.clone(),
            move |requested, checkpoint, owner| {
                checkpoint()?;
                entered_rx
                    .lock()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(5))
                    .unwrap();
                assert!(requested >= 3);
                assert!(held_values.anchor.lock().unwrap().is_none());
                held_values.probe.factories.fetch_add(1, Ordering::SeqCst);
                let payload_paid = owner.reserve(16 * 1024).unwrap();
                let anchor_paid = owner.reserve(4096).unwrap();
                let reader_paid = owner.reserve(4096).unwrap();
                held_values.probe.payloads.fetch_add(1, Ordering::SeqCst);
                let payload = Arc::new(Payload {
                    values: [7, 11, 23],
                    probe: held_values.probe.clone(),
                    _paid: payload_paid,
                });
                let address = NonNull::from(&payload.values).cast::<u8>();
                // SAFETY: immutable aligned storage is owned by the custom allocation;
                // every Arrow alias keeps its Arc. The independent anchor keeps the
                // same original W through synchronous buffer/control destruction.
                let buffer = unsafe {
                    Buffer::from_custom_allocation(address, 3 * size_of::<u64>(), payload)
                };
                if held_values.probe.fail_retirement {
                    *held_values.probe.escaped.lock().unwrap() = Some(buffer.clone());
                }
                let array = UInt64Array::new(ScalarBuffer::new(buffer.clone(), 0, 3), None);
                let batch = RecordBatch::try_new(held_schema.clone(), vec![Arc::new(array)])?;
                *held_values.anchor.lock().unwrap() = Some(Anchor {
                    buffer,
                    _original: owner,
                    _paid: anchor_paid,
                });
                held_values.probe.readers.fetch_add(1, Ordering::SeqCst);
                Ok(Box::new(Reader {
                    batch: Some(batch),
                    probe: held_values.probe.clone(),
                    _paid: reader_paid,
                }))
            },
        )
        .unwrap();
        let drain = source.drain.clone();
        let partition_paid = planning.reserve(8 * 1024).unwrap();
        self.probe.partitions.fetch_add(1, Ordering::SeqCst);
        let partition = Arc::new(Partition {
            source,
            schema: schema.clone(),
            planning: planning.clone(),
            actual_task: Arc::as_ptr(request.task_context) as usize,
            probe: self.probe.clone(),
            _paid: partition_paid,
        });
        let provider_paid = planning.reserve(8 * 1024).unwrap();
        self.probe.providers.fetch_add(1, Ordering::SeqCst);
        let provider = Arc::new(Table {
            inner: StreamingTable::try_new(schema, vec![partition]).unwrap(),
            probe: self.probe.clone(),
            _paid: provider_paid,
        });
        let guard_paid = planning.reserve(8 * 1024).unwrap();
        let mut table = self.inner.table_provider(id, request)?;
        table.provider = provider;
        self.probe.guards.fetch_add(1, Ordering::SeqCst);
        table.guard = Arc::new(Guard {
            inner: table.guard,
            drain,
            values,
            _paid: guard_paid,
        });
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

struct RuntimeProbe {
    inner: Arc<dyn FormatWorkerAdapter>,
    probe: Arc<Probe>,
}
impl FormatWorkerAdapter for RuntimeProbe {
    fn local_live_read_profile(
        &self,
        operation: &str,
    ) -> Option<prisena_format_worker_runtime::LocalExecutionResourceProfile> {
        self.inner.local_live_read_profile(operation)
    }
    fn query_memory_ledger(&self) -> Option<Arc<QueryMemoryLedger>> {
        self.inner.query_memory_ledger()
    }
    fn query_execution_weight(
        &self,
        operation: &str,
        settings: &prisena_format_plugin_contract::QuerySettingsSnapshotV1,
    ) -> Result<u64, AdapterFailure> {
        self.inner.query_execution_weight(operation, settings)
    }
    fn execute(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        let account = job.query_memory.clone();
        if let Some(account) = &account {
            *self.probe.account.lock().unwrap() = Some(account.clone());
        }
        // The real assembled adapter calls execute_query_job, plans, drains,
        // encodes Results and releases its canonical Some; this observer mutates no account.
        let observed = self.probe.clone();
        let result = crate::query_engine::with_query_encoder_observer(
            move || {
                observed.encodes.fetch_add(1, Ordering::SeqCst);
                observed.guard_gone_at_encode.store(
                    observed.guards.load(Ordering::SeqCst) == 0,
                    Ordering::Release,
                );
                observed.runtime_provider_gone_at_encode.store(
                    observed.runtime_dropped.load(Ordering::Acquire)
                        && observed.providers.load(Ordering::SeqCst) == 0
                        && observed.partitions.load(Ordering::SeqCst) == 0
                        && observed.readers.load(Ordering::SeqCst) == 0,
                    Ordering::Release,
                );
            },
            || self.inner.execute(job, context),
        );
        if let Some(account) = account {
            self.probe
                .adapter_returned_success
                .store(result.is_ok(), Ordering::Release);
            let reserved = account.reserved();
            self.probe
                .return_reserved
                .store(reserved, Ordering::Release);
            self.probe.zero_before_runtime_close.store(
                reserved == 0 && self.probe.ledger().usage().registrations == 0,
                Ordering::Release,
            );
            self.probe.returned.store(true, Ordering::Release);
        }
        result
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
fn hosted(fail_retirement: bool) -> (HostedPlugin, Arc<Probe>) {
    let probe = Arc::new(Probe {
        fail_retirement,
        ..Probe::default()
    });
    let compiled = crate::plugin_factories::COMPILED
        .iter()
        .find(|p| p.manifest.id == "parquet")
        .unwrap();
    let inner = (compiled.create)(Arc::new(SessionAdmission::default()));
    let adapter = Arc::new(Adapter {
        inner,
        probe: probe.clone(),
    });
    let assembly =
        crate::adapter::assemble_worker(&native_platform(), adapter, Some(&compiled.manifest))
            .unwrap();
    let inner = assembly.runtime_adapter();
    *probe.ledger.lock().unwrap() = inner.query_memory_ledger();
    let runtime = Arc::new(RuntimeProbe {
        inner,
        probe: probe.clone(),
    });
    (
        HostedPlugin::serve_runtime_adapter(
            "parquet",
            compiled.manifest.provider_id(),
            assembly,
            None,
            runtime,
        ),
        probe,
    )
}

#[test]
fn actual_query_encodes_then_retires_fresh_paid_values_before_account_zero() {
    let (hosted, probe) = hosted(false);
    let _release = Release(probe.clone());
    let session = hosted.open_demo();
    let job = hosted.submit_query(&session, "SELECT id FROM data");
    probe.await_retirement();
    probe.assert_source_gone_at_actual_encoder();
    assert_eq!(
        state(&hosted.workbench.poll_job(&job).unwrap().unwrap()),
        JobState::Running
    );
    assert!(probe.hook_reserved.load(Ordering::Acquire) >= (P + W) as u64);
    assert!(!probe.ledger().usage().fault);
    probe.release();
    let terminal = hosted.wait_terminal(&job);
    assert_eq!(state(&terminal), JobState::Succeeded);
    let result = hosted.workbench.fetch_result(&job).unwrap().unwrap();
    let (_, _, batches) = decode_frame(&result.private_result);
    let values: Vec<u64> = batches
        .iter()
        .flat_map(|batch| {
            batch
                .column(0)
                .as_any()
                .downcast_ref::<UInt64Array>()
                .unwrap()
                .values()
                .iter()
                .copied()
        })
        .collect();
    assert_eq!(values, [7, 11, 23]);
    assert!(probe.zero_before_runtime_close.load(Ordering::Acquire));
    assert_eq!(probe.return_reserved.load(Ordering::Acquire), 0);
    assert_eq!(probe.payloads.load(Ordering::SeqCst), 0);
    let usage = probe.ledger().usage();
    assert_eq!(
        (
            usage.reserved,
            usage.accounts,
            usage.registrations,
            usage.fault
        ),
        (0, 0, 0, false)
    );
    assert!(hosted.connection.is_live());
    hosted
        .workbench
        .accept_decoded_result(&job, terminal.result.unwrap())
        .unwrap();
}

#[test]
fn actual_escaped_alias_keeps_original_credit_until_real_job_zero_fences_epoch() {
    let (hosted, probe) = hosted(true);
    let _release = Release(probe.clone());
    let session = hosted.open_demo();
    let job = hosted.submit_query(&session, "SELECT id FROM data");
    probe.await_retirement();
    probe.assert_source_gone_at_actual_encoder();
    assert_eq!(
        state(&hosted.workbench.poll_job(&job).unwrap().unwrap()),
        JobState::Running
    );
    probe.release();
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        match hosted.workbench.poll_job(&job) {
            Ok(Some(snapshot)) => assert!(
                !matches!(
                    state(&snapshot),
                    JobState::Succeeded | JobState::Failed | JobState::Canceled
                ),
                "unsafe account published a normal terminal"
            ),
            Err(error) => {
                assert_eq!(
                    error.code,
                    prisena_core::SelectedHostErrorCode::WorkerEpochFailed
                );
                break;
            }
            Ok(None) => panic!("accepted Query disappeared"),
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(1));
    }
    while !probe.returned.load(Ordering::Acquire) {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(!hosted.connection.is_live());
    assert!(probe.adapter_returned_success.load(Ordering::Acquire));
    assert!(!probe.payload_drop_saw_fault.load(Ordering::Acquire));
    assert_eq!(
        probe.payloads.load(Ordering::SeqCst),
        1,
        "refused original anchor was retained, never destroyed before poisoning"
    );
    assert!(!probe.zero_before_runtime_close.load(Ordering::Acquire));
    let usage = probe.ledger().usage();
    assert!(usage.fault);
    assert_eq!(usage.reserved, probe.hook_reserved.load(Ordering::Acquire));
    assert_eq!(
        usage.reserved,
        probe.return_reserved.load(Ordering::Acquire)
    );
    assert!(usage.reserved >= (P + W) as u64);
    assert!(usage.accounts > 0 && usage.registrations > 0);
    drop(probe.escaped.lock().unwrap().take());
    assert_eq!(probe.payloads.load(Ordering::SeqCst), 1);
    assert_eq!(probe.ledger().usage().reserved, usage.reserved);
}
