//! Post-activation real DuckDB Jobs over the existing typed Some lease route.
//! In-process Hosted only: no confinement, GUI/Tab Run lifecycle, native heap
//! bound, or in-flight C++ interrupt claim. Wrapper/observer allocations are
//! trusted test machinery and are excluded from production P/W evidence.
use super::*;
use datafusion::arrow::array::{Float64Array, Int64Array, StringArray};
use datafusion::arrow::buffer::Buffer;
use datafusion::arrow::datatypes::SchemaRef;
use datafusion::catalog::{Session, TableProvider};
use datafusion::error::Result as EngineResult;
use datafusion::execution::TaskContext;
use datafusion::logical_expr::{Expr, TableType};
use datafusion::physical_plan::stream::RecordBatchStreamAdapter;
use datafusion::physical_plan::{
    DisplayAs, DisplayFormatType, ExecutionPlan, PlanProperties, SendableRecordBatchStream,
};
use futures_util::StreamExt;
use prisena_format_worker_runtime::{FormatWorkerAdapter, QueryMemoryLedger};
use prisena_plugin_sdk::adapter::{
    GuardFuture, QueryBinding, QueryTableGuard, QueryTableRequest, RetainedValueOwner,
};
use prisena_plugin_sdk::session_admission::SessionAdmission;
use std::future::Future;
use std::os::unix::fs::MetadataExt;
use std::pin::Pin;

const QUERY: &str = "duckdb.query";
const PREVIEW: &str = "duckdb.preview.v1";
const MIB: usize = 1024 * 1024;

#[derive(Clone, Copy)]
enum BindingFault {
    MissingJob,
    ForeignTask,
    ForeignWindow,
    ForeignSession,
}

#[derive(Default)]
struct RowProbe {
    pause_final_once: AtomicBool,
    escape_native: AtomicBool,
    binding_fault: Mutex<Option<BindingFault>>,
    gate: Mutex<(bool, bool)>,
    changed: Condvar,
    escaped: Mutex<Option<Buffer>>,
    ledger: Mutex<Option<Arc<QueryMemoryLedger>>>,
    returns: AtomicUsize,
    return_reserved: AtomicU64,
    adapter_ok: AtomicBool,
    bindings: AtomicUsize,
    value_owners: AtomicUsize,
    stops: AtomicUsize,
}
impl RowProbe {
    fn wait_final(&self) {
        let end = Instant::now() + Duration::from_secs(10);
        let mut state = self.gate.lock().unwrap();
        while !state.0 {
            let left = end
                .checked_duration_since(Instant::now())
                .expect("actual native guard not reached");
            state = self.changed.wait_timeout(state, left).unwrap().0;
        }
    }
    fn resume(&self) {
        self.gate.lock().unwrap().1 = true;
        self.changed.notify_all();
    }
    fn at_final(&self) {
        if !self.pause_final_once.swap(false, Ordering::SeqCst) {
            return;
        }
        let end = Instant::now() + Duration::from_secs(10);
        let mut state = self.gate.lock().unwrap();
        state.0 = true;
        self.changed.notify_all();
        while !state.1 {
            let left = end
                .checked_duration_since(Instant::now())
                .expect("test failed to resume final guard");
            state = self.changed.wait_timeout(state, left).unwrap().0;
        }
    }
    fn assert_zero(&self) {
        assert!(
            self.returns.load(Ordering::Acquire) > 0,
            "actual Query adapter returned"
        );
        assert_eq!(
            self.return_reserved.load(Ordering::Acquire),
            0,
            "before real runtime account closure"
        );
        let usage = self.ledger.lock().unwrap().as_ref().unwrap().usage();
        assert_eq!(usage.reserved, 0);
        assert_eq!(usage.registrations, 0);
        assert_eq!(usage.accounts, 0);
        assert_eq!(
            self.value_owners.load(Ordering::SeqCst),
            self.bindings.load(Ordering::SeqCst),
            "one canonical owner acquisition per actual binding"
        );
        assert!(!usage.fault);
        assert!(
            self.stops.load(Ordering::SeqCst) > 0,
            "actual source stop observed by terminal completion"
        );
    }
}
struct ResumeFinal(Arc<RowProbe>);
impl Drop for ResumeFinal {
    fn drop(&mut self) {
        self.0.resume();
    }
}
struct RowGuard {
    inner: Arc<dyn QueryTableGuard>,
    probe: Arc<RowProbe>,
}
impl QueryTableGuard for RowGuard {
    fn request_stop(&self) {
        self.probe.stops.fetch_add(1, Ordering::SeqCst);
        self.inner.request_stop();
    }
    fn retained_value_owner(&self) -> Option<RetainedValueOwner> {
        self.probe.value_owners.fetch_add(1, Ordering::SeqCst);
        let original = self.inner.retained_value_owner();
        assert!(original.is_some(), "real native canonical owner");
        original
    }
    fn validate_after_execution(&self) -> GuardFuture<'_> {
        Box::pin(async {
            self.probe.at_final();
            self.inner.validate_after_execution().await
        })
    }
    fn explain_failure(&self, code: &str, subject: &str) -> AdapterFailure {
        self.inner.explain_failure(code, subject)
    }
}
struct RowAdapter {
    inner: Arc<dyn DefaultFormatAdapter>,
    probe: Arc<RowProbe>,
}
impl DefaultFormatAdapter for RowAdapter {
    fn contribution(
        &self,
        p: &prisena_format_plugin_contract::PlatformIdentity,
    ) -> AdapterContribution {
        self.inner.contribution(p)
    }
    fn execute(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        self.inner.execute(job, context)
    }
    fn query_binding(
        &self,
        id: &str,
        request: QueryTableRequest<'_>,
    ) -> Result<QueryBinding, AdapterFailure> {
        assert_eq!(request.task_context.memory_pool().name(), "QueryMemoryPool");
        let fault = self.probe.binding_fault.lock().unwrap().take();
        if fault.is_some() {
            request
                .query_job
                .as_ref()
                .expect("fault starts with the actual ordinary Query Job")
                .validate(request.task_context, &request.context)
                .unwrap();
        }
        let QueryTableRequest {
            mut window_id,
            source,
            credential,
            context,
            mut query_job,
            task_context,
            query_runtime,
        } = request;
        let foreign_task = if matches!(fault, Some(BindingFault::ForeignTask)) {
            let foreign = Arc::new(TaskContext::new(
                task_context.task_id(),
                task_context.session_id(),
                task_context.session_config().clone(),
                task_context.scalar_functions().clone(),
                task_context.higher_order_functions().clone(),
                task_context.aggregate_functions().clone(),
                task_context.window_functions().clone(),
                task_context.runtime_env(),
            ));
            assert!(!Arc::ptr_eq(task_context, &foreign));
            assert!(Arc::ptr_eq(
                task_context.memory_pool(),
                foreign.memory_pool()
            ));
            assert!(Arc::ptr_eq(
                &task_context.runtime_env(),
                &foreign.runtime_env()
            ));
            assert!(Arc::ptr_eq(
                task_context.session_config().options(),
                foreign.session_config().options()
            ));
            Some(foreign)
        } else {
            None
        };
        if matches!(fault, Some(BindingFault::MissingJob)) {
            query_job = None;
        }
        if matches!(fault, Some(BindingFault::ForeignWindow)) {
            window_id = "foreign-window".into();
        }
        let id = if matches!(fault, Some(BindingFault::ForeignSession)) {
            "foreign-session"
        } else {
            id
        };
        let request = QueryTableRequest {
            window_id,
            source,
            credential,
            context,
            query_job,
            task_context: foreign_task.as_ref().unwrap_or(task_context),
            query_runtime,
        };
        let QueryBinding::Schemas(mut catalog) = self.inner.query_binding(id, request)? else {
            panic!("real native catalog layout")
        };
        self.probe.bindings.fetch_add(1, Ordering::SeqCst);
        catalog.guard = Arc::new(RowGuard {
            inner: catalog.guard,
            probe: self.probe.clone(),
        });
        if self.probe.escape_native.load(Ordering::SeqCst) {
            for table in &mut catalog.tables {
                if table.schema == "main" && table.table == "parent" {
                    table.provider = Arc::new(EscapeTable {
                        inner: table.provider.clone(),
                        probe: self.probe.clone(),
                    });
                }
            }
        }
        Ok(QueryBinding::Schemas(catalog))
    }
    fn project_retained(
        &self,
        r: RetainedProjectionRequest,
    ) -> Result<AdapterResult, AdapterFailure> {
        self.inner.project_retained(r)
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
    probe: Arc<RowProbe>,
}
impl FormatWorkerAdapter for RuntimeProbe {
    fn local_live_read_profile(
        &self,
        key: &str,
    ) -> Option<prisena_format_worker_runtime::LocalExecutionResourceProfile> {
        self.inner.local_live_read_profile(key)
    }
    fn query_memory_ledger(&self) -> Option<Arc<QueryMemoryLedger>> {
        self.inner.query_memory_ledger()
    }
    fn query_execution_weight(
        &self,
        key: &str,
        settings: &prisena_format_plugin_contract::QuerySettingsSnapshotV1,
    ) -> Result<u64, AdapterFailure> {
        self.inner.query_execution_weight(key, settings)
    }
    fn execute(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        let actual = job.query_memory.clone();
        let result = self.inner.execute(job, context);
        if let Some(actual) = actual {
            self.probe
                .return_reserved
                .store(actual.reserved(), Ordering::Release);
            self.probe
                .adapter_ok
                .store(result.is_ok(), Ordering::Release);
            self.probe.returns.fetch_add(1, Ordering::Release);
        }
        // Read only: never verify_zero/poison the account in an observer.
        result
    }
    fn project_retained(
        &self,
        r: RetainedProjectionRequest,
    ) -> Result<AdapterResult, AdapterFailure> {
        self.inner.project_retained(r)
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
fn hosted(probe: &Arc<RowProbe>) -> HostedPlugin {
    let compiled = crate::plugin_factories::COMPILED
        .iter()
        .find(|p| p.manifest.id == "duckdb")
        .unwrap();
    let native = (compiled.create)(Arc::new(SessionAdmission::default()));
    let adapter = Arc::new(RowAdapter {
        inner: native,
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
    HostedPlugin::serve_runtime_adapter(
        "duckdb",
        compiled.manifest.provider_id(),
        assembly,
        None,
        runtime,
    )
}
fn opened(hosted: &HostedPlugin, source: &Source, id: &str) -> (String, OpenDocumentResultV1) {
    let job = submit(hosted, source, id, HostedPlugin::policy()).unwrap();
    let (session, open) = claim(hosted, &job);
    let catalog = open
        .overview
        .query_catalog
        .as_ref()
        .expect("activated real Open hints");
    catalog.validate().unwrap();
    assert_eq!(catalog.tables.len(), 3, "three stored tables, not the view");
    assert!(hosted.describes_function(QUERY) && hosted.describes_function("duckdb.preview"));
    (session, open)
}
fn table_ordinal(hosted: &HostedPlugin, session: &str, schema: &str, name: &str) -> u32 {
    let page = project(hosted, session, serde_json::json!({"section":"tables"}));
    let row = rows(&page)
        .iter()
        .find(|r| {
            matches!(&r[1], Value::Code { value, .. } if value == schema)
                && matches!(&r[2], Value::Code { value, .. } if value == name)
        })
        .unwrap();
    let Value::Link {
        target: prisena_model::document::LinkTarget::DeferredPage { page },
        ..
    } = &row[0]
    else {
        panic!("real native ordinal route")
    };
    u32::try_from(page.load.request["table"].as_u64().unwrap()).unwrap()
}
fn preview(
    hosted: &HostedPlugin,
    session: &str,
    table: u32,
    offset: u64,
    limit: u64,
) -> Result<Vec<u8>, Box<JobSnapshot>> {
    hosted.live_read(
        PREVIEW,
        session,
        serde_json::json!({"request":{"table":table},"offset":offset,"limit":limit}),
    )
}
fn counts(frame: &[u8]) -> Vec<i64> {
    decode_frame(frame)
        .2
        .iter()
        .flat_map(|b| {
            b.column(0)
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap()
                .values()
                .iter()
                .copied()
        })
        .collect()
}
fn source_fds(source: &Source) -> usize {
    let witness = std::fs::metadata(&source.path).unwrap();
    let mut entries = [libc::proc_fdinfo {
        proc_fd: -1,
        proc_fdtype: 0,
    }; 4096];
    let capacity = std::mem::size_of_val(&entries);
    let bytes = unsafe {
        libc::proc_pidinfo(
            std::process::id() as i32,
            libc::PROC_PIDLISTFDS,
            0,
            entries.as_mut_ptr().cast(),
            capacity as i32,
        )
    };
    assert!(
        bytes > 0 && (bytes as usize) < capacity,
        "complete bounded actual FD inventory"
    );
    assert_eq!(
        bytes as usize % std::mem::size_of::<libc::proc_fdinfo>(),
        0,
        "complete FD records"
    );
    entries
        .iter()
        .take(bytes as usize / std::mem::size_of::<libc::proc_fdinfo>())
        .filter(|entry| {
            if entry.proc_fdtype != libc::PROX_FDTYPE_VNODE as u32 {
                return false;
            }
            let mut stat: libc::stat = unsafe { std::mem::zeroed() };
            (unsafe { libc::fstat(entry.proc_fd, &mut stat) }) == 0
                && stat.st_dev as u64 == witness.dev()
                && stat.st_ino == witness.ino()
        })
        .count()
}
fn source_retired(source: &Source) {
    let end = Instant::now() + Duration::from_secs(10);
    while source_fds(source) != 0 && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(
        source_fds(source),
        0,
        "native/source/receipt FD aliases retired"
    );
    let writer = source.writer();
    writer_available(&writer);
}

// Only an adversarial test wraps the real native stream. No MemTable, fake
// RecordBatch, new TaskContext or replacement original P/W is introduced.
struct EscapeTable {
    inner: Arc<dyn TableProvider>,
    probe: Arc<RowProbe>,
}
impl std::fmt::Debug for EscapeTable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ObserveNativeBuffer")
    }
}
impl TableProvider for EscapeTable {
    fn schema(&self) -> SchemaRef {
        self.inner.schema()
    }
    fn table_type(&self) -> TableType {
        self.inner.table_type()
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
        Box::pin(async move {
            let inner = self.inner.scan(state, projection, filters, limit).await?;
            Ok(Arc::new(EscapeExec {
                inner,
                probe: self.probe.clone(),
            }) as Arc<dyn ExecutionPlan>)
        })
    }
}
struct EscapeExec {
    inner: Arc<dyn ExecutionPlan>,
    probe: Arc<RowProbe>,
}
impl std::fmt::Debug for EscapeExec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ObserveNativeBufferExec")
    }
}
impl DisplayAs for EscapeExec {
    fn fmt_as(&self, _: DisplayFormatType, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ObserveNativeBufferExec")
    }
}
impl ExecutionPlan for EscapeExec {
    fn name(&self) -> &str {
        "ObserveNativeBufferExec"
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
    fn benefits_from_input_partitioning(&self) -> Vec<bool> {
        // This transparent observer must see the original native output, not
        // buffers copied by a repartition inserted beneath it.
        vec![false]
    }
    fn maintains_input_order(&self) -> Vec<bool> {
        vec![true]
    }
    fn with_new_children(
        self: Arc<Self>,
        children: Vec<Arc<dyn ExecutionPlan>>,
    ) -> EngineResult<Arc<dyn ExecutionPlan>> {
        assert_eq!(children.len(), 1);
        Ok(Arc::new(Self {
            inner: children[0].clone(),
            probe: self.probe.clone(),
        }))
    }
    fn execute(
        &self,
        partition: usize,
        task: Arc<TaskContext>,
    ) -> EngineResult<SendableRecordBatchStream> {
        assert_eq!(
            self.inner.name(),
            "StreamingTableExec",
            "observe the original funded producer before any engine copy"
        );
        let inner = self.inner.execute(partition, task)?;
        let schema = inner.schema();
        let probe = self.probe.clone();
        let stream = inner.map(move |batch| {
            if let Ok(batch) = &batch
                && batch.num_rows() > 0
                && batch.num_columns() > 0
            {
                let data = batch.column(0).to_data();
                if let Some(buffer) = data.buffers().first() {
                    let mut escaped = probe.escaped.lock().unwrap();
                    if escaped.is_none() {
                        *escaped = Some(buffer.clone());
                    }
                }
            }
            batch
        });
        Ok(Box::pin(RecordBatchStreamAdapter::new(schema, stream)))
    }
}

#[test]
fn actual_query_job_witness_rejects_missing_foreign_task_window_and_session_then_recovers() {
    let _serial = NATIVE.lock().unwrap();
    for (fault, expected) in [
        (BindingFault::MissingJob, "queryAccountInvalid"),
        (BindingFault::ForeignTask, "queryAccountInvalid"),
        (BindingFault::ForeignWindow, "sessionOwnerMismatch"),
        (BindingFault::ForeignSession, "sessionOwnerMismatch"),
    ] {
        let source = Source::new();
        let probe = Arc::new(RowProbe::default());
        let hosted = hosted(&probe);
        let (session, _) = opened(&hosted, &source, "rows-job-witness");
        *probe.binding_fault.lock().unwrap() = Some(fault);
        let job = hosted.submit_function_query(QUERY, &session, "SELECT COUNT(*) FROM main.parent");
        let failed = hosted.wait_terminal(&job);
        assert_eq!(state(&failed), JobState::Failed);
        assert_eq!(failure_code(&failed).as_deref(), Some(expected));
        assert!(failed.result.is_none());
        assert!(probe.binding_fault.lock().unwrap().is_none());
        assert_eq!(probe.returns.load(Ordering::Acquire), 1);
        assert!(!probe.adapter_ok.load(Ordering::Acquire));
        assert_eq!(probe.return_reserved.load(Ordering::Acquire), 0);
        // These are the real exposed binding/owner/stop observations and final
        // ledger state, not a claim of zero transient or native C++ allocation.
        assert_eq!(probe.bindings.load(Ordering::SeqCst), 0);
        assert_eq!(probe.value_owners.load(Ordering::SeqCst), 0);
        assert_eq!(probe.stops.load(Ordering::SeqCst), 0);
        let usage = probe.ledger.lock().unwrap().as_ref().unwrap().usage();
        assert_eq!(usage.reserved, 0);
        assert_eq!(usage.registrations, 0);
        assert_eq!(usage.accounts, 0);
        assert!(!usage.fault);
        assert!(hosted.connection.is_live());
        assert!(source_fds(&source) > 0, "the original Session remains open");
        assert_eq!(
            counts(
                &hosted
                    .claim_function_query(QUERY, &session, "SELECT COUNT(*) FROM main.parent")
                    .frame
            ),
            [3]
        );
        probe.assert_zero();
        assert_eq!(probe.bindings.load(Ordering::SeqCst), 1);
        assert_eq!(probe.value_owners.load(Ordering::SeqCst), 1);
        release(&hosted, &session);
        source_retired(&source);
    }
}

#[test]
fn actual_native_queries_join_quoted_schemas_defaults_nulls_and_detach_run_bytes() {
    let _serial = NATIVE.lock().unwrap();
    let source = Source::new();
    let probe = Arc::new(RowProbe::default());
    let hosted = hosted(&probe);
    let (session, open) = opened(&hosted, &source, "rows-functional");
    assert!(source_fds(&source) > 0);
    let query =
        hosted.claim_function_query(QUERY, &session, "SELECT COUNT(*) AS n FROM main.parent");
    assert_eq!(counts(&query.frame), [3]);
    assert_eq!(query.plan_phases().len(), 4);
    let joined = hosted.claim_function_query(QUERY, &session, r#"SELECT p.a, c.note, p.label, d.value FROM main.parent p JOIN main."子""δ" c ON p.a = c.a AND p.b = c.b JOIN "模式""catalog".data d ON c.id = d.id ORDER BY p.a"#);
    let (header, _, batches) = decode_frame(&joined.frame);
    assert_eq!(header["targetRevision"], open.overview.source_revision);
    let mut actual_tables: Vec<_> = header["tables"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_owned())
        .collect();
    actual_tables.sort();
    let mut expected_tables = vec![
        r#""main"."parent""#.to_owned(),
        r#""main"."子""δ""#.to_owned(),
        r#""模式""catalog"."data""#.to_owned(),
    ];
    expected_tables.sort();
    assert_eq!(
        actual_tables, expected_tables,
        "actual resolved native relation components"
    );
    assert_eq!(super::super::rows(&batches), 3);
    let notes: Vec<_> = batches
        .iter()
        .flat_map(|b| {
            b.column(1)
                .as_any()
                .downcast_ref::<StringArray>()
                .unwrap()
                .iter()
                .map(|v| v.unwrap().to_owned())
        })
        .collect();
    assert_eq!(notes, ["child", "child", "child"]);
    let labels: Vec<_> = batches
        .iter()
        .flat_map(|b| {
            b.column(2)
                .as_any()
                .downcast_ref::<StringArray>()
                .unwrap()
                .iter()
                .map(|v| v.unwrap().to_owned())
        })
        .collect();
    assert_eq!(labels, ["one", "two", "parent"]);
    let values: Vec<_> = batches
        .iter()
        .flat_map(|batch| {
            batch
                .column(3)
                .as_any()
                .downcast_ref::<Float64Array>()
                .unwrap()
                .iter()
        })
        .collect();
    assert_eq!(values, [Some(1.5), Some(-2.0), None]);
    probe.assert_zero();
    assert!(probe.bindings.load(Ordering::SeqCst) >= 2);
    release(&hosted, &session);
    source_retired(&source);
    assert!(
        hosted.connection.is_live(),
        "same actual Worker after Session release"
    );
    assert_eq!(
        counts(&query.frame),
        [3],
        "claimed Run bytes survive source release"
    );
    // This proves detached bytes, not an invented native UI Run reference.
}

#[test]
fn actual_selected_preview_observes_offsets_empty_eof_and_rejects_invalid_windows() {
    let _serial = NATIVE.lock().unwrap();
    let source = Source::new();
    let probe = Arc::new(RowProbe::default());
    let hosted = hosted(&probe);
    let (session, _) = opened(&hosted, &source, "rows-preview");
    let table = table_ordinal(&hosted, &session, "main", "parent");
    let frame = preview(&hosted, &session, table, 1, 1).unwrap();
    assert!(frame.len() <= 2 * MIB);
    let (header, _, batches) = decode_frame(&frame);
    assert_eq!(header["offset"], 1);
    assert_eq!(header["limit"], 1);
    assert_eq!(header["retainedRows"], 1);
    assert_eq!(
        batches[0]
            .column(0)
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap()
            .values()
            .as_ref(),
        &[2]
    );
    let empty = preview(&hosted, &session, table, 999, 10).unwrap();
    let (header, _, batches) = decode_frame(&empty);
    assert_eq!(header["offset"], 3);
    assert_eq!(header["total"], 3);
    assert_eq!(super::super::rows(&batches), 0);
    for (table, offset, limit) in [(table, 0, 0), (table, 0, 101), (u32::MAX, 0, 1)] {
        let failed = preview(&hosted, &session, table, offset, limit).unwrap_err();
        assert_eq!(state(&failed), JobState::Failed);
        assert!(failed.result.is_none());
    }
    let view = table_ordinal(&hosted, &session, "main", "parent_view");
    assert!(
        preview(&hosted, &session, view, 0, 1).is_err(),
        "views never become executable SQL"
    );
    assert!(hosted.connection.is_live());
    release(&hosted, &session);
    source_retired(&source);
}

#[test]
fn actual_shared_query_refuses_writes_and_keeps_frozen_result_cell_row_and_frame_bounds() {
    let _serial = NATIVE.lock().unwrap();
    let source = Source::new();
    let probe = Arc::new(RowProbe::default());
    let hosted = hosted(&probe);
    let (session, _) = opened(&hosted, &source, "rows-bounds");
    for sql in [
        "DELETE FROM main.parent",
        "CREATE TABLE forbidden(x INT)",
        "SELECT 1; SELECT 2",
    ] {
        let job = hosted.submit_function_query(QUERY, &session, sql);
        let failed = hosted.wait_terminal(&job);
        assert_eq!(state(&failed), JobState::Failed);
        assert_eq!(
            failure_code(&failed).as_deref(),
            Some("queryPlanningFailed")
        );
        assert!(failed.result.is_none());
    }
    let settings = WorkerJobSettingsV1 {
        result_rows: 2,
        result_cell_characters: 64,
        result_payload_mib: 1,
        ..WorkerJobSettingsV1::default()
    };
    let policy = FrozenHostJobPolicy::new(0, settings, WorkerOpenReadPolicyV1::default()).unwrap();
    let job = hosted.workbench.submit_session_query(QUERY,&session,PrivateFormatPayload::new(serde_json::to_vec(&serde_json::json!({"sql":"SELECT repeat(label,100) AS text FROM main.parent ORDER BY a","captureProfile":{"runtimeMetrics":"collect"}})).unwrap()).unwrap(),policy).unwrap();
    let claimed = hosted.claim_succeeded_query(&job);
    assert!(claimed.frame.len() <= MIB);
    let (header, _, batches) = decode_frame(&claimed.frame);
    assert_eq!(header["coverage"]["totalRows"], 3);
    assert_eq!(header["coverage"]["retainedRows"], 2);
    assert_eq!(header["coverage"]["cellCharacterLimit"], 64);
    assert_eq!(header["coverage"]["truncatedCells"], 2);
    assert_eq!(header["coverage"]["rowLimited"], true);
    let cells: Vec<_> = batches
        .iter()
        .flat_map(|b| {
            b.column(0)
                .as_any()
                .downcast_ref::<StringArray>()
                .unwrap()
                .iter()
                .map(|v| v.unwrap().to_owned())
        })
        .collect();
    assert_eq!(
        cells,
        [
            format!("{}o", "one".repeat(21)),
            format!("{}t", "two".repeat(21))
        ]
    );
    // Six bounded string result columns force the actual shared frame byte
    // cap, independently of the previous row/cell limit. Native input stays tiny.
    let settings = WorkerJobSettingsV1 {
        result_rows: 100,
        result_cell_characters: 65_536,
        result_payload_mib: 1,
        ..WorkerJobSettingsV1::default()
    };
    let policy = FrozenHostJobPolicy::new(0, settings, WorkerOpenReadPolicyV1::default()).unwrap();
    let sql = "SELECT repeat(label,65536) AS v0,repeat(label,65536) AS v1,repeat(label,65536) AS v2,repeat(label,65536) AS v3,repeat(label,65536) AS v4,repeat(label,65536) AS v5 FROM main.parent ORDER BY a";
    let job = hosted
        .workbench
        .submit_session_query(
            QUERY,
            &session,
            PrivateFormatPayload::new(
                serde_json::to_vec(
                    &serde_json::json!({"sql":sql,"captureProfile":{"runtimeMetrics":"collect"}}),
                )
                .unwrap(),
            )
            .unwrap(),
            policy,
        )
        .unwrap();
    let bounded = hosted.claim_succeeded_query(&job);
    let (header, _, _) = decode_frame(&bounded.frame);
    assert!(bounded.frame.len() <= MIB);
    assert_eq!(header["coverage"]["totalRows"], 3);
    assert_eq!(header["coverage"]["payloadLimitBytes"], MIB as u64);
    assert_eq!(header["coverage"]["byteLimited"], true);
    assert!(header["coverage"]["retainedRows"].as_u64().unwrap() < 3);
    assert_eq!(
        std::fs::read(&source.path).unwrap(),
        INPUT,
        "read-only Jobs leave the disposable native input intact"
    );
    probe.assert_zero();
    release(&hosted, &session);
    source_retired(&source);
}

#[test]
fn actual_final_source_guard_cancellation_and_mutation_refuse_publication_then_recover() {
    let _serial = NATIVE.lock().unwrap();
    for mutate in [false, true] {
        let source = Source::new();
        let probe = Arc::new(RowProbe::default());
        probe.pause_final_once.store(true, Ordering::SeqCst);
        let hosted = hosted(&probe);
        let (session, _) = opened(
            &hosted,
            &source,
            if mutate {
                "rows-source-change"
            } else {
                "rows-cancel"
            },
        );
        let resume = ResumeFinal(probe.clone());
        let job = hosted.submit_function_query(QUERY, &session, "SELECT a FROM main.parent");
        probe.wait_final();
        assert_eq!(
            state(&hosted.workbench.poll_job(&job).unwrap().unwrap()),
            JobState::Running
        );
        if mutate {
            source.writer().set_len(INPUT.len() as u64 + 1).unwrap();
        } else {
            hosted.workbench.cancel_job(&job).unwrap();
        }
        drop(resume);
        let failed = hosted.wait_terminal(&job);
        assert_eq!(
            state(&failed),
            if mutate {
                JobState::Failed
            } else {
                JobState::Canceled
            }
        );
        // A started interrupted Query may retain evidence, never successful
        // Rows (ADR-0181). Claim each part once and settle them together.
        let reference = failed
            .result
            .clone()
            .expect("the started Run retains its partial evidence");
        assert_eq!(reference.encoded_bytes, 0);
        let result = hosted.workbench.fetch_result(&job).unwrap().unwrap();
        assert!(result.private_result.is_empty());
        let envelope = result.query_run.expect("the interrupted Run's envelope");
        assert!(envelope.result_coverage.is_none());
        assert_eq!(
            envelope.capture,
            prisena_format_plugin_contract::QueryCaptureOutcomeV1::Partial
        );
        let segment = envelope.evidence_segment;
        assert!(segment.bytes > 0 && segment.chunks > 0);
        let mut bytes = Vec::new();
        for ordinal in 0..segment.chunks {
            let chunk = hosted
                .workbench
                .fetch_evidence_chunk(&job, ordinal)
                .unwrap()
                .expect("each evidence chunk is claimed once in order");
            assert_eq!(chunk.ordinal, ordinal);
            assert_eq!(chunk.final_chunk, ordinal + 1 == segment.chunks);
            bytes.extend(chunk.bytes);
        }
        assert_eq!(bytes.len() as u64, segment.bytes);
        let records = super::super::segment_records(&bytes);
        assert_eq!(records.first().unwrap()["record"], "head");
        assert_eq!(records.last().unwrap()["record"], "end");
        assert!(records.iter().any(|record| record["record"] == "planPhase"));
        hosted
            .workbench
            .accept_decoded_result(&job, reference)
            .unwrap();
        if mutate {
            assert_eq!(failure_code(&failed).as_deref(), Some("sourceChanged"));
        }
        probe.assert_zero();
        assert!(hosted.connection.is_live());
        // This barrier is the actual final guard after execution, not native C++ in flight.
        release(&hosted, &session);
        source_retired(&source);
        let clean = Source::new();
        let (recovered, _) = opened(&hosted, &clean, "rows-recovered");
        assert_eq!(
            counts(
                &hosted
                    .claim_function_query(QUERY, &recovered, "SELECT COUNT(*) FROM main.parent")
                    .frame
            ),
            [3]
        );
        probe.assert_zero();
        release(&hosted, &recovered);
        source_retired(&clean);
    }
}

#[test]
fn escaped_real_native_buffer_keeps_original_payment_until_actual_runtime_faults_epoch() {
    let _serial = NATIVE.lock().unwrap();
    let source = Source::new();
    let probe = Arc::new(RowProbe::default());
    probe.escape_native.store(true, Ordering::SeqCst);
    let hosted = hosted(&probe);
    let (session, _) = opened(&hosted, &source, "rows-native-alias");
    let job = hosted.submit_function_query(QUERY, &session, "SELECT a FROM main.parent");
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        match hosted.workbench.poll_job(&job) {
            Err(error) => {
                assert_eq!(error.code, SelectedHostErrorCode::WorkerEpochFailed);
                break;
            }
            Ok(Some(s)) => assert!(
                !matches!(
                    state(&s),
                    JobState::Succeeded | JobState::Failed | JobState::Canceled
                ),
                "a nonzero account must not publish normal completion: {s:?}; escaped={}, adapter_ok={}, reserved={}, bindings={}, owners={}",
                probe.escaped.lock().unwrap().is_some(),
                probe.adapter_ok.load(Ordering::Acquire),
                probe.return_reserved.load(Ordering::Acquire),
                probe.bindings.load(Ordering::SeqCst),
                probe.value_owners.load(Ordering::SeqCst)
            ),
            Ok(None) => panic!("accepted native Query disappeared"),
        }
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(
        probe.escaped.lock().unwrap().is_some(),
        "observed actual original native Arrow buffer"
    );
    assert!(probe.adapter_ok.load(Ordering::Acquire));
    assert!(probe.return_reserved.load(Ordering::Acquire) > 0);
    let usage = probe.ledger.lock().unwrap().as_ref().unwrap().usage();
    assert!(usage.fault && usage.reserved > 0);
    assert!(!hosted.connection.is_live());
    assert_eq!(probe.value_owners.load(Ordering::SeqCst), 1);
    assert_eq!(probe.bindings.load(Ordering::SeqCst), 1);
    drop(hosted);
    source_retired(&source);
    assert!(
        probe.escaped.lock().unwrap().is_some(),
        "escaped value remains while every source FD/lock has retired"
    );
    // The fail-closed registry intentionally retains original value/payment state.
    // We do not force retirement, forge account zero or claim a confined process reap.
}
