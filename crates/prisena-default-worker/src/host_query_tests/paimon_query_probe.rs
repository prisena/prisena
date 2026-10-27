//! Thin observation of the real native table and central executing Job. It
//! delegates every provider/guard/runtime operation; creates no replacement
//! source, Task, SessionContext, runtime, ledger or opaque member ID. Test
//! wrapper controls alone receive their own original central-pool planning P;
//! that extra test bill is not a native constructor/allocator qualification.
use super::*;
use datafusion::arrow::array::{Array, Int32Array, StringArray};
use datafusion::arrow::buffer::Buffer;
use datafusion::arrow::datatypes::Schema;
use datafusion::catalog::{Session, TableProvider};
use datafusion::common::Statistics;
use datafusion::error::{DataFusionError, Result as EngineResult};
use datafusion::execution::{TaskContext, memory_pool::MemoryPool, runtime_env::RuntimeEnv};
use datafusion::logical_expr::{Expr, TableProviderFilterPushDown, TableType};
use datafusion::physical_plan::{
    DisplayAs, DisplayFormatType, ExecutionPlan, PlanProperties, RecordBatchStream,
    SendableRecordBatchStream,
};
use futures_util::Stream;
use prisena_format_plugin_contract::grpc_wire::OwnerReference;
use prisena_format_plugin_contract::{PlatformIdentity, QuerySettingsSnapshotV1};
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterResult, FormatWorkerAdapter, JobExecutionContext,
    QueryMemoryUsage, RetainedProjectionRequest,
};
use prisena_plugin_sdk::adapter::{
    DefaultFormatAdapter, GuardFuture, QueryTable, QueryTableGuard, QueryTableRequest,
    RetainedValueOwner,
};
use prisena_plugin_sdk::catalog::AdapterContribution;
use prisena_plugin_sdk::query_funding::{PlanningLease, QueryPlanningOwner};
use std::alloc::Layout;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicUsize};
use std::sync::{Mutex, OnceLock, Weak};
use std::task::{Context, Poll, Waker};

const OBSERVER_P: usize = 128 * 1024;
fn arc_bytes<T>() -> usize {
    Layout::new::<[AtomicUsize; 2]>()
        .extend(Layout::new::<T>())
        .unwrap()
        .0
        .pad_to_align()
        .size()
}
struct Identity {
    task: Weak<TaskContext>,
    runtime: Weak<RuntimeEnv>,
    pool: Weak<dyn MemoryPool>,
}
// Caller-owned fixed telemetry. It holds no lease or strong source/Task/runtime
// owner. The query-funded witness below is the only owner of raw aliases.
#[derive(Default)]
pub(super) struct ValueReadout {
    ledger: Mutex<Option<Weak<QueryMemoryLedger>>>,
    witness: Mutex<Option<Weak<ValueWitness>>>,
    pub(super) getters: AtomicUsize,
    observation: Mutex<Option<ValueObservation>>,
    requested_layout: OnceLock<RequestedLayout>,
    layout_events: AtomicUsize,
}
impl ValueReadout {
    /// Called only by the original private PK observer's scalar layout event.
    /// OnceLock/atomics record fixed values without allocation or new credit.
    pub(super) fn record_requested_layout(&self, planning_bytes: usize, working_bytes: usize) {
        self.layout_events.fetch_add(1, Ordering::SeqCst);
        let _ = self.requested_layout.set(RequestedLayout {
            planning_bytes,
            working_bytes,
        });
    }
    pub(super) fn observation(&self) -> ValueObservation {
        self.observation
            .lock()
            .unwrap()
            .expect("value owner dropped during encode")
    }
    pub(super) fn has_witness(&self) -> bool {
        self.witness.lock().unwrap().is_some()
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct RequestedLayout {
    pub(super) planning_bytes: usize,
    pub(super) working_bytes: usize,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct RawReading {
    pub(super) rows: usize,
    pub(super) ids: [i32; 4],
    pub(super) offsets: [i32; 5],
    pub(super) values: [u8; 6],
    pub(super) pointers: [usize; 3],
}
#[derive(Clone, Copy, Debug)]
pub(super) struct ValueMoment {
    pub(super) usage: Option<QueryMemoryUsage>,
    pub(super) pool_reserved: Option<usize>,
    pub(super) task_live: bool,
    pub(super) runtime_live: bool,
    pub(super) schema_live: bool,
}
#[derive(Clone, Copy, Debug)]
pub(super) struct ValueObservation {
    pub(super) raw: Option<RawReading>,
    pub(super) wrong_shape: bool,
    // Before aliases; after Int32; after Utf8 offsets; after last Utf8 values.
    pub(super) moments: [ValueMoment; 4],
    pub(super) inner_owner_present: bool,
    pub(super) requested_layout: Option<RequestedLayout>,
    pub(super) layout_events: usize,
}
struct RawAliases {
    ids: Buffer,
    offsets: Buffer,
    values: Buffer,
    reading: RawReading,
}
struct ValueWitness {
    aliases: OnceLock<RawAliases>,
    requested_layout: Option<RequestedLayout>,
    wrong_shape: AtomicBool,
    readout: Arc<ValueReadout>,
    task: Option<Weak<TaskContext>>,
    runtime: Option<Weak<RuntimeEnv>>,
    pool: Option<Weak<dyn MemoryPool>>,
    schema: Option<Weak<Schema>>,
    ledger: Option<Weak<QueryMemoryLedger>>,
    inner: Option<RetainedValueOwner>,
    // Explicitly taken last in Drop, after all aliases and weak controls.
    paid: Option<PlanningLease>,
}
impl ValueWitness {
    fn capture(&self, batch: &RecordBatch) {
        if self.aliases.get().is_some() {
            return;
        }
        let Some(ids) = batch
            .columns()
            .first()
            .and_then(|a| a.as_any().downcast_ref::<Int32Array>())
        else {
            self.wrong_shape.store(true, Ordering::SeqCst);
            return;
        };
        let Some(values) = batch
            .columns()
            .get(1)
            .and_then(|a| a.as_any().downcast_ref::<StringArray>())
        else {
            self.wrong_shape.store(true, Ordering::SeqCst);
            return;
        };
        if batch.num_columns() != 2
            || batch.num_rows() != 4
            || ids.null_count() != 0
            || values.null_count() != 0
            || ids.values().len() != 4
            || values.value_offsets().len() != 5
            || values.value_data().len() != 6
        {
            self.wrong_shape.store(true, Ordering::SeqCst);
            return;
        }
        let mut reading = RawReading {
            rows: batch.num_rows(),
            ids: [0; 4],
            offsets: [0; 5],
            values: [0; 6],
            pointers: [
                ids.values().inner().as_ptr() as usize,
                values.offsets().inner().inner().as_ptr() as usize,
                values.values().as_ptr() as usize,
            ],
        };
        reading.ids.copy_from_slice(ids.values());
        reading.offsets.copy_from_slice(values.value_offsets());
        reading.values.copy_from_slice(values.value_data());
        // Buffer::clone retains the actual first source buffers and their
        // native W payment. No replacement Arrow arrays or payload allocation.
        let _ = self.aliases.set(RawAliases {
            ids: ids.values().inner().clone(),
            offsets: values.offsets().inner().inner().clone(),
            values: values.values().clone(),
            reading,
        });
    }
    fn moment(&self) -> ValueMoment {
        // usage() returns fixed Copy counters under the existing ledger lock;
        // neither this path nor the temporary Weak upgrades allocate.
        ValueMoment {
            usage: self
                .ledger
                .as_ref()
                .and_then(Weak::upgrade)
                .map(|l| l.usage()),
            pool_reserved: self
                .pool
                .as_ref()
                .and_then(Weak::upgrade)
                .map(|p| p.reserved()),
            task_live: self.task.as_ref().and_then(Weak::upgrade).is_some(),
            runtime_live: self.runtime.as_ref().and_then(Weak::upgrade).is_some(),
            schema_live: self.schema.as_ref().and_then(Weak::upgrade).is_some(),
        }
    }
}
impl Drop for ValueWitness {
    fn drop(&mut self) {
        let before = self.moment();
        let (raw, moments) = if let Some(aliases) = self.aliases.take() {
            let RawAliases {
                ids,
                offsets,
                values,
                reading,
            } = aliases;
            drop(ids);
            let after_ids = self.moment();
            drop(offsets);
            let after_offsets = self.moment();
            drop(values);
            (
                Some(reading),
                [before, after_ids, after_offsets, self.moment()],
            )
        } else {
            (None, [before; 4])
        };
        // Drop records only: assertions run after the actual execute/encoder.
        let observation = ValueObservation {
            raw,
            wrong_shape: self.wrong_shape.load(Ordering::SeqCst),
            moments,
            inner_owner_present: self.inner.is_some(),
            requested_layout: self.requested_layout,
            layout_events: self.readout.layout_events.load(Ordering::SeqCst),
        };
        *self
            .readout
            .observation
            .lock()
            .unwrap_or_else(|p| p.into_inner()) = Some(observation);
        // No weak control tail can outlive the P that covers this Arc object.
        self.readout
            .witness
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take();
        self.task.take();
        self.runtime.take();
        self.pool.take();
        self.schema.take();
        self.ledger.take();
        self.inner.take();
        self.paid.take();
    }
}
#[derive(Default)]
pub(super) struct Probe {
    identities: Mutex<Vec<Identity>>,
    pub(super) bindings: AtomicUsize,
    pub(super) scans: AtomicUsize,
    pub(super) executions: AtomicUsize,
    pub(super) eofs: AtomicUsize,
    pub(super) finals: AtomicUsize,
    pub(super) returned: AtomicUsize,
    pub(super) entered: AtomicBool,
    hold: AtomicBool,
    hold_once: AtomicBool,
    waker: Mutex<Option<Waker>>,
    final_mutation: Mutex<Option<PathBuf>>,
    root: Mutex<Option<PathBuf>>,
    pub(super) source_fds_at_execute: AtomicUsize,
    pub(super) source_batches: AtomicUsize,
    pub(super) expected_binding: Mutex<Option<&'static str>>,
    pub(super) value_readout: Option<Arc<ValueReadout>>,
}
impl Probe {
    pub(super) fn value_aliases() -> Arc<Self> {
        Arc::new(Self {
            value_readout: Some(Arc::new(ValueReadout::default())),
            ..Default::default()
        })
    }
    pub(super) fn hold_first() -> Arc<Self> {
        Arc::new(Self {
            hold: AtomicBool::new(true),
            hold_once: AtomicBool::new(true),
            ..Default::default()
        })
    }
    pub(super) fn mutate_final(path: PathBuf) -> Arc<Self> {
        Arc::new(Self {
            final_mutation: Mutex::new(Some(path)),
            ..Default::default()
        })
    }
    pub(super) fn observe_root(&self, root: PathBuf) {
        *self.root.lock().unwrap() = Some(root);
    }
    pub(super) fn release(&self) {
        self.hold.store(false, Ordering::SeqCst);
        if let Some(waker) = self.waker.lock().unwrap().take() {
            waker.wake();
        }
    }
    fn wait(&self, cx: &Context<'_>) -> bool {
        *self.waker.lock().unwrap() = Some(cx.waker().clone());
        self.hold.load(Ordering::SeqCst)
    }
    pub(super) fn retired(&self) {
        for identity in self.identities.lock().unwrap().iter() {
            assert!(
                identity.task.upgrade().is_none(),
                "the actual central Task retired"
            );
            assert!(
                identity.runtime.upgrade().is_none(),
                "the actual DataFusion RuntimeEnv retired"
            );
            assert!(
                identity.pool.upgrade().is_none(),
                "the actual QueryMemoryPool has no remaining P/W owners"
            );
        }
    }
}
pub(super) struct Release(pub(super) Arc<Probe>);
impl Drop for Release {
    fn drop(&mut self) {
        self.0.release();
    }
}
struct Binding {
    probe: Arc<Probe>,
    task: Weak<TaskContext>,
    planning: QueryPlanningOwner,
    value_witness: Option<Weak<ValueWitness>>,
    _paid: PlanningLease,
}
struct Adapter {
    inner: Arc<dyn DefaultFormatAdapter>,
    probe: Arc<Probe>,
}
impl DefaultFormatAdapter for Adapter {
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
        // The existing wrapper allowance remains separate from the exact new
        // inline alias/control Arc Layout, INCLUDING its copied RequestedLayout.
        // ValueReadout is caller-owned fixed telemetry. Reserve the concrete
        // ValueWitness/Binding/Guard layouts before constructing their Arcs.
        let observer_p = OBSERVER_P
            .checked_add(if self.probe.value_readout.is_some() {
                arc_bytes::<ValueWitness>()
            } else {
                0
            })
            .expect("bounded observer Layout");
        let planning = QueryPlanningOwner::admit(request.task_context, observer_p)
            .map_err(|_| AdapterFailure::new("queryMemoryExhausted", "paimon-test-observer"))?;
        let paid = planning.reserve(arc_bytes::<Binding>()).unwrap();
        let task = Arc::downgrade(request.task_context);
        assert_eq!(request.task_context.memory_pool().name(), "QueryMemoryPool");
        {
            let mut identities = self.probe.identities.lock().unwrap();
            assert!(identities.len() < 32, "bounded observer queries");
            identities.push(Identity {
                task: task.clone(),
                runtime: Arc::downgrade(&request.task_context.runtime_env()),
                pool: Arc::downgrade(request.task_context.memory_pool()),
            });
        }
        self.probe.bindings.fetch_add(1, Ordering::SeqCst);
        let runtime = Arc::downgrade(&request.task_context.runtime_env());
        let pool = Arc::downgrade(request.task_context.memory_pool());
        let mut table = self.inner.table_provider(id, request)?;
        if let Some(expected) = *self.probe.expected_binding.lock().unwrap() {
            assert_eq!(table.binding_profile_id, expected);
            assert!(table.source_revision.starts_with("rev·paimon-pk-held-v1·"));
        }
        let (value_owner, value_witness) = if let Some(readout) = &self.probe.value_readout {
            let witness_paid = planning.reserve(arc_bytes::<ValueWitness>()).unwrap();
            let witness = Arc::new(ValueWitness {
                aliases: OnceLock::new(),
                requested_layout: readout.requested_layout.get().copied(),
                wrong_shape: AtomicBool::new(false),
                readout: Arc::clone(readout),
                task: Some(task.clone()),
                runtime: Some(runtime),
                pool: Some(pool),
                schema: Some(Arc::downgrade(&table.provider.schema())),
                ledger: readout.ledger.lock().unwrap().clone(),
                inner: table.guard.retained_value_owner(),
                paid: Some(witness_paid),
            });
            let weak = Arc::downgrade(&witness);
            *readout.witness.lock().unwrap() = Some(weak.clone());
            (Some(RetainedValueOwner::from_arc(witness)), Some(weak))
        } else {
            (None, None)
        };
        let binding = Arc::new(Binding {
            probe: Arc::clone(&self.probe),
            task,
            planning,
            value_witness,
            _paid: paid,
        });
        let paid = binding.planning.reserve(arc_bytes::<Table>()).unwrap();
        table.provider = Arc::new(Table {
            inner: table.provider,
            binding: Arc::clone(&binding),
            _paid: paid,
        });
        let paid = binding.planning.reserve(arc_bytes::<Guard>()).unwrap();
        table.guard = Arc::new(Guard {
            inner: table.guard,
            binding,
            value_owner,
            _paid: paid,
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
        self.inner.release_session(id)
    }
    fn release_owner(&self, owner: &OwnerReference) {
        self.inner.release_owner(owner)
    }
    fn revoke_connection_revision(&self, revision: &str) -> Result<(), AdapterFailure> {
        self.inner.revoke_connection_revision(revision)
    }
}
struct Table {
    inner: Arc<dyn TableProvider>,
    binding: Arc<Binding>,
    _paid: PlanningLease,
}
impl std::fmt::Debug for Table {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PaimonNativeObservedTable")
    }
}
impl TableProvider for Table {
    fn schema(&self) -> datafusion::arrow::datatypes::SchemaRef {
        self.inner.schema()
    }
    fn table_type(&self) -> TableType {
        self.inner.table_type()
    }
    fn statistics(&self) -> Option<Statistics> {
        self.inner.statistics()
    }
    fn supports_filters_pushdown(
        &self,
        filters: &[&Expr],
    ) -> EngineResult<Vec<TableProviderFilterPushDown>> {
        self.inner.supports_filters_pushdown(filters)
    }
    fn scan<'a, 'b, 'c, 'd, 'future>(
        &'a self,
        state: &'b dyn Session,
        projection: Option<&'c Vec<usize>>,
        filters: &'d [Expr],
        limit: Option<usize>,
    ) -> Pin<Box<dyn Future<Output = EngineResult<Arc<dyn ExecutionPlan>>> + Send + 'future>>
    where
        'a: 'future,
        'b: 'future,
        'c: 'future,
        'd: 'future,
        Self: 'future,
    {
        Box::pin(async move {
            self.binding.probe.scans.fetch_add(1, Ordering::SeqCst);
            let inner = self.inner.scan(state, projection, filters, limit).await?;
            let paid = self.binding.planning.reserve(arc_bytes::<Exec>()).unwrap();
            Ok(Arc::new(Exec {
                inner,
                binding: Arc::clone(&self.binding),
                _paid: paid,
            }) as Arc<dyn ExecutionPlan>)
        })
    }
}
struct Exec {
    inner: Arc<dyn ExecutionPlan>,
    binding: Arc<Binding>,
    _paid: PlanningLease,
}
impl std::fmt::Debug for Exec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PaimonNativeObservedExec")
    }
}
impl DisplayAs for Exec {
    fn fmt_as(&self, _: DisplayFormatType, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PaimonNativeObservedExec")
    }
}
impl ExecutionPlan for Exec {
    fn name(&self) -> &str {
        "PaimonNativeObservedExec"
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
            .map_err(|_| DataFusionError::Internal("one observed native child required".into()))?;
        let paid = self.binding.planning.reserve(arc_bytes::<Self>()).unwrap();
        Ok(Arc::new(Self {
            inner,
            binding: Arc::clone(&self.binding),
            _paid: paid,
        }))
    }
    fn execute(
        &self,
        partition: usize,
        task: Arc<TaskContext>,
    ) -> EngineResult<SendableRecordBatchStream> {
        assert!(
            Weak::ptr_eq(&self.binding.task, &Arc::downgrade(&task)),
            "execute uses the original central Task Arc"
        );
        self.binding.probe.executions.fetch_add(1, Ordering::SeqCst);
        if let Some(root) = self.binding.probe.root.lock().unwrap().as_ref() {
            self.binding
                .probe
                .source_fds_at_execute
                .fetch_max(source_fds(root), Ordering::SeqCst);
        }
        let inner = self.inner.execute(partition, task)?;
        let paid = self
            .binding
            .planning
            .reserve(std::mem::size_of::<ObservedStream>())
            .unwrap();
        Ok(Box::pin(ObservedStream {
            pending: None,
            inner,
            binding: Arc::clone(&self.binding),
            _paid: paid,
        }))
    }
}
struct ObservedStream {
    pending: Option<RecordBatch>,
    inner: SendableRecordBatchStream,
    binding: Arc<Binding>,
    _paid: PlanningLease,
}
impl Stream for ObservedStream {
    type Item = EngineResult<RecordBatch>;
    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let this = self.get_mut();
        if this.pending.is_some() {
            if this.binding.probe.wait(cx) {
                return Poll::Pending;
            }
            return Poll::Ready(this.pending.take().map(Ok));
        }
        let result = this.inner.as_mut().poll_next(cx);
        if let Poll::Ready(Some(Ok(batch))) = &result {
            if let Some(witness) = this.binding.value_witness.as_ref().and_then(Weak::upgrade) {
                witness.capture(batch);
            }
            this.binding
                .probe
                .source_batches
                .fetch_add(1, Ordering::SeqCst);
        }
        match result {
            Poll::Ready(Some(Ok(batch)))
                if this.binding.probe.hold_once.swap(false, Ordering::SeqCst) =>
            {
                this.pending = Some(batch);
                this.binding.probe.entered.store(true, Ordering::SeqCst);
                if this.binding.probe.wait(cx) {
                    Poll::Pending
                } else {
                    Poll::Ready(this.pending.take().map(Ok))
                }
            }
            Poll::Ready(None) => {
                this.binding.probe.eofs.fetch_add(1, Ordering::SeqCst);
                Poll::Ready(None)
            }
            other => other,
        }
    }
}
impl RecordBatchStream for ObservedStream {
    fn schema(&self) -> datafusion::arrow::datatypes::SchemaRef {
        self.inner.schema()
    }
}
struct Guard {
    inner: Arc<dyn QueryTableGuard>,
    binding: Arc<Binding>,
    value_owner: Option<RetainedValueOwner>,
    _paid: PlanningLease,
}
impl QueryTableGuard for Guard {
    fn retained_value_owner(&self) -> Option<RetainedValueOwner> {
        if let Some(owner) = &self.value_owner {
            self.binding
                .probe
                .value_readout
                .as_ref()
                .unwrap()
                .getters
                .fetch_add(1, Ordering::SeqCst);
            // Only an Arc clone of the owner constructed at original admission.
            Some(owner.clone())
        } else {
            self.inner.retained_value_owner()
        }
    }
    fn request_stop(&self) {
        self.binding.probe.release();
        self.inner.request_stop()
    }
    fn validate_after_execution(&self) -> GuardFuture<'_> {
        Box::pin(async move {
            self.binding.probe.finals.fetch_add(1, Ordering::SeqCst);
            if let Some(path) = self.binding.probe.final_mutation.lock().unwrap().take() {
                let mut bytes = std::fs::read(&path).unwrap();
                bytes[0] ^= 1;
                std::fs::write(path, bytes).unwrap();
            }
            self.inner.validate_after_execution().await
        })
    }
    fn explain_failure(&self, code: &str, subject: &str) -> AdapterFailure {
        self.inner.explain_failure(code, subject)
    }
}
struct Runtime {
    inner: Arc<dyn FormatWorkerAdapter>,
    probe: Arc<Probe>,
    ledger: Arc<QueryMemoryLedger>,
}
impl FormatWorkerAdapter for Runtime {
    fn query_memory_ledger(&self) -> Option<Arc<QueryMemoryLedger>> {
        self.inner.query_memory_ledger()
    }
    fn query_execution_weight(
        &self,
        operation: &str,
        settings: &QuerySettingsSnapshotV1,
    ) -> Result<u64, AdapterFailure> {
        self.inner.query_execution_weight(operation, settings)
    }
    fn local_live_read_profile(
        &self,
        key: &str,
    ) -> Option<prisena_format_worker_runtime::LocalExecutionResourceProfile> {
        self.inner.local_live_read_profile(key)
    }
    fn execute(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        let query = job.operation_key == "paimon.query.v1";
        let result = self.inner.execute(job, context);
        if query {
            self.probe.retired();
            let usage = self.ledger.usage();
            assert_eq!(
                (usage.reserved, usage.registrations),
                (0, 0),
                "actual encoder/runtime must release source P/W before returning: {usage:?}"
            );
            assert_eq!(
                usage.accounts, 1,
                "the scheduler closes the one actual account after execute returns"
            );
            assert!(!usage.fault && !usage.overcommitted);
            self.probe.returned.fetch_add(1, Ordering::SeqCst);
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
        self.inner.release_session(id)
    }
    fn release_owner(&self, owner: &OwnerReference) {
        self.inner.release_owner(owner)
    }
    fn revoke_connection_revision(&self, revision: &str) -> Result<(), AdapterFailure> {
        self.inner.revoke_connection_revision(revision)
    }
}
pub(super) fn hosted(probe: &Arc<Probe>) -> (HostedPlugin, Arc<QueryMemoryLedger>) {
    let compiled = crate::plugin_factories::COMPILED
        .iter()
        .find(|plugin| plugin.manifest.id == "paimon")
        .unwrap();
    hosted_with_adapter(
        probe,
        (compiled.create)(Arc::new(
            prisena_plugin_sdk::session_admission::SessionAdmission::default(),
        )),
    )
}
/// Same Host/runtime/assembly observation, with an explicitly chosen Rust test
/// adapter. This creates no replacement source/Task/ledger/operation namespace.
pub(super) fn hosted_with_adapter(
    probe: &Arc<Probe>,
    inner: Arc<dyn DefaultFormatAdapter>,
) -> (HostedPlugin, Arc<QueryMemoryLedger>) {
    let compiled = crate::plugin_factories::COMPILED
        .iter()
        .find(|plugin| plugin.manifest.id == "paimon")
        .unwrap();
    let adapter = Arc::new(Adapter {
        inner,
        probe: Arc::clone(probe),
    });
    let assembly =
        crate::adapter::assemble_worker(&native_platform(), adapter, Some(&compiled.manifest))
            .unwrap();
    let inner = assembly.runtime_adapter();
    let ledger = inner.query_memory_ledger().unwrap();
    if let Some(readout) = &probe.value_readout {
        *readout.ledger.lock().unwrap() = Some(Arc::downgrade(&ledger));
    }
    let runtime = Arc::new(Runtime {
        inner,
        probe: Arc::clone(probe),
        ledger: Arc::clone(&ledger),
    });
    (
        HostedPlugin::serve_runtime_adapter(
            "paimon",
            compiled.manifest.provider_id(),
            assembly,
            None,
            runtime,
        ),
        ledger,
    )
}

#[cfg(target_os = "macos")]
pub(super) fn source_fds(root: &Path) -> usize {
    use std::os::unix::ffi::OsStrExt;
    let mut descriptors = [libc::proc_fdinfo {
        proc_fd: -1,
        proc_fdtype: 0,
    }; 512];
    let bytes = unsafe {
        libc::proc_pidinfo(
            std::process::id() as i32,
            libc::PROC_PIDLISTFDS,
            0,
            descriptors.as_mut_ptr().cast(),
            std::mem::size_of_val(&descriptors) as i32,
        )
    };
    assert!(
        bytes > 0 && (bytes as usize) < std::mem::size_of_val(&descriptors),
        "complete bounded descriptor inventory"
    );
    let mut count = 0;
    for descriptor in descriptors
        .iter()
        .take(bytes as usize / std::mem::size_of::<libc::proc_fdinfo>())
    {
        if descriptor.proc_fdtype != libc::PROX_FDTYPE_VNODE as u32 {
            continue;
        }
        let mut path = [0_i8; libc::MAXPATHLEN as usize];
        if unsafe { libc::fcntl(descriptor.proc_fd, libc::F_GETPATH, path.as_mut_ptr()) } != 0 {
            continue;
        }
        let path = unsafe { std::ffi::CStr::from_ptr(path.as_ptr()) }.to_bytes();
        let prefix = root.as_os_str().as_bytes();
        if path.starts_with(prefix)
            && (path.len() == prefix.len() || path.get(prefix.len()) == Some(&b'/'))
        {
            count += 1;
        }
    }
    count
}
#[cfg(not(target_os = "macos"))]
pub(super) fn source_fds(_: &Path) -> usize {
    0
}
