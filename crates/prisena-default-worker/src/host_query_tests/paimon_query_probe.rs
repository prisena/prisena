//! Thin observation of the real native table and central executing Job. It
//! delegates every provider/guard/runtime operation; creates no replacement
//! source, Task, SessionContext, runtime, ledger or opaque member ID. Test
//! wrapper controls alone receive their own original central-pool planning P;
//! that extra test bill is not a native constructor/allocator qualification.
use super::*;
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
    RetainedProjectionRequest,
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
use std::sync::{Mutex, Weak};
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
}
impl Probe {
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
        let planning = QueryPlanningOwner::admit(request.task_context, OBSERVER_P)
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
        let mut table = self.inner.table_provider(id, request)?;
        let binding = Arc::new(Binding {
            probe: Arc::clone(&self.probe),
            task,
            planning,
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
        match this.inner.as_mut().poll_next(cx) {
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
    _paid: PlanningLease,
}
impl QueryTableGuard for Guard {
    fn retained_value_owner(&self) -> Option<RetainedValueOwner> {
        self.inner.retained_value_owner()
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
    let adapter = Arc::new(Adapter {
        inner: (compiled.create)(Arc::new(
            prisena_plugin_sdk::session_admission::SessionAdmission::default(),
        )),
        probe: Arc::clone(probe),
    });
    let assembly =
        crate::adapter::assemble_worker(&native_platform(), adapter, Some(&compiled.manifest))
            .unwrap();
    let inner = assembly.runtime_adapter();
    let ledger = inner.query_memory_ledger().unwrap();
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
