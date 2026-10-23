//! The real shared Query executor must drain nested tasks before the Host
//! sees a terminal state or another Window starts using its execution permit.
use super::*;
use datafusion::arrow::datatypes::{DataType, Field, Schema, SchemaRef};
use datafusion::arrow::record_batch::RecordBatch;
use datafusion::catalog::{Session, TableProvider};
use datafusion::datasource::MemTable;
use datafusion::execution::TaskContext;
use datafusion::logical_expr::{Expr, TableType};
use datafusion::physical_plan::{
    DisplayAs, DisplayFormatType, ExecutionPlan, PlanProperties, SendableRecordBatchStream,
};
use prisena_format_plugin_contract::grpc_wire::OwnerReference;
use prisena_format_plugin_contract::{
    PlatformIdentity, QuerySettingValueV1, default_query_settings_v1,
};
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterResult, JobExecutionContext, RetainedProjectionRequest,
};
use prisena_plugin_sdk::adapter::{DefaultFormatAdapter, QueryTable, QueryTableRequest};
use prisena_plugin_sdk::catalog::AdapterContribution;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

#[derive(Debug)]
struct Control {
    once: AtomicBool,
    tasks: AtomicUsize,
    entered: AtomicUsize,
    executions: AtomicUsize,
    release: AtomicBool,
    failure: bool,
    success: bool,
}
struct TaskGuard(Arc<Control>);
impl Drop for TaskGuard {
    fn drop(&mut self) {
        self.0.tasks.fetch_sub(1, Ordering::SeqCst);
    }
}
struct ReleaseOnDrop(Arc<Control>);
impl Drop for ReleaseOnDrop {
    fn drop(&mut self) {
        self.0.release.store(true, Ordering::SeqCst);
    }
}
struct DrainAdapter {
    inner: Arc<dyn DefaultFormatAdapter>,
    control: Arc<Control>,
}
impl DefaultFormatAdapter for DrainAdapter {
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
        let context = request.context.clone();
        let mut table = self.inner.table_provider(id, request)?;
        if self.control.once.swap(false, Ordering::SeqCst) {
            let schema = Arc::new(Schema::new(vec![Field::new("id", DataType::UInt64, false)]));
            let batch = RecordBatch::try_new(
                Arc::clone(&schema),
                vec![Arc::new(datafusion::arrow::array::UInt64Array::from(vec![
                    7_u64,
                ]))],
            )
            .unwrap();
            table.provider = Arc::new(DrainTable {
                inner: MemTable::try_new(schema, vec![vec![batch]]).unwrap(),
                control: Arc::clone(&self.control),
                context,
            });
        }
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

/// Its physical root starts the nested producers, so these tests exercise
/// cancellation/errors after prepare, rather than a TableProvider planning wait.
struct DrainTable {
    inner: MemTable,
    control: Arc<Control>,
    context: JobExecutionContext,
}
impl std::fmt::Debug for DrainTable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DrainTable").finish_non_exhaustive()
    }
}
impl TableProvider for DrainTable {
    fn schema(&self) -> SchemaRef {
        self.inner.schema()
    }
    fn table_type(&self) -> TableType {
        TableType::Base
    }
    fn scan<'life0, 'life1, 'life2, 'life3, 'async_trait>(
        &'life0 self,
        state: &'life1 dyn Session,
        projection: Option<&'life2 Vec<usize>>,
        filters: &'life3 [Expr],
        limit: Option<usize>,
    ) -> Pin<
        Box<
            dyn Future<Output = datafusion::error::Result<Arc<dyn ExecutionPlan>>>
                + Send
                + 'async_trait,
        >,
    >
    where
        'life0: 'async_trait,
        'life1: 'async_trait,
        'life2: 'async_trait,
        'life3: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move {
            let inner = self.inner.scan(state, projection, filters, limit).await?;
            Ok(Arc::new(DrainExec {
                inner,
                control: Arc::clone(&self.control),
                context: self.context.clone(),
            }) as Arc<dyn ExecutionPlan>)
        })
    }
}

struct DrainExec {
    inner: Arc<dyn ExecutionPlan>,
    control: Arc<Control>,
    context: JobExecutionContext,
}
impl std::fmt::Debug for DrainExec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DrainExec")
            .field("inner", &self.inner)
            .finish_non_exhaustive()
    }
}
impl DisplayAs for DrainExec {
    fn fmt_as(&self, _: DisplayFormatType, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DrainExec")
    }
}
impl ExecutionPlan for DrainExec {
    fn name(&self) -> &str {
        "DrainExec"
    }
    fn apply_expressions(
        &self,
        f: &mut dyn FnMut(
            &Arc<dyn datafusion::physical_expr::PhysicalExpr>,
        ) -> datafusion::error::Result<
            datafusion::common::tree_node::TreeNodeRecursion,
        >,
    ) -> datafusion::error::Result<datafusion::common::tree_node::TreeNodeRecursion> {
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
    ) -> datafusion::error::Result<Arc<dyn ExecutionPlan>> {
        assert_eq!(children.len(), 1);
        Ok(Arc::new(Self {
            inner: Arc::clone(&children[0]),
            control: Arc::clone(&self.control),
            context: self.context.clone(),
        }))
    }
    fn execute(
        &self,
        partition: usize,
        context: Arc<TaskContext>,
    ) -> datafusion::error::Result<SendableRecordBatchStream> {
        self.control.executions.fetch_add(1, Ordering::SeqCst);
        let (entered, ready) = std::sync::mpsc::channel();
        let live = Arc::clone(&self.control);
        let entered_async = entered.clone();
        tokio::spawn(async move {
            live.tasks.fetch_add(1, Ordering::SeqCst);
            live.entered.fetch_add(1, Ordering::SeqCst);
            let _guard = TaskGuard(live);
            entered_async.send(()).unwrap();
            std::future::pending::<()>().await;
        });
        let live = Arc::clone(&self.control);
        tokio::task::spawn_blocking(move || {
            live.tasks.fetch_add(1, Ordering::SeqCst);
            live.entered.fetch_add(1, Ordering::SeqCst);
            let _guard = TaskGuard(Arc::clone(&live));
            entered.send(()).unwrap();
            while !live.release.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(1));
            }
        });
        for _ in 0..2 {
            ready.recv_timeout(Duration::from_secs(2)).unwrap();
        }
        if self.control.success {
            return self.inner.execute(partition, context);
        }
        let failure = self.control.failure;
        let context = self.context.clone();
        let stream = futures_util::stream::once(async move {
            if !failure {
                context.cancelled().await;
            }
            Err(datafusion::error::DataFusionError::Execution(
                "controlled scan failure".into(),
            ))
        });
        Ok(Box::pin(
            datafusion::physical_plan::stream::RecordBatchStreamAdapter::new(self.schema(), stream),
        ))
    }
}

#[test]
fn query_success_failure_cancel_and_owner_close_drain_before_terminal_and_next_permit() {
    for mode in ["success", "failure", "cancel", "owner_close"] {
        let control = Arc::new(Control {
            once: AtomicBool::new(true),
            tasks: AtomicUsize::new(0),
            entered: AtomicUsize::new(0),
            executions: AtomicUsize::new(0),
            release: AtomicBool::new(false),
            failure: mode == "failure",
            success: mode == "success",
        });
        let hosted = HostedPlugin::start_with_adapter("parquet", |inner| {
            Arc::new(DrainAdapter {
                inner,
                control: Arc::clone(&control),
            })
        });
        let _release = ReleaseOnDrop(Arc::clone(&control));
        let session = hosted.open_demo();
        let other = hosted._process.create_workbench("other-window").unwrap();
        let next_session = open_in(
            &other,
            "parquet.open.v1",
            "open-next",
            &demo_fixture(),
            b"{}",
        )
        .unwrap()
        .0;
        let declaration = hosted
            .workbench
            .session_query_declaration("parquet.query", &session)
            .unwrap();
        let mut settings = default_query_settings_v1(&declaration);
        for setting in &mut settings.values {
            if let QuerySettingValueV1::Integer { key, value } = setting
                && key == "queryEngine.executorThreads"
            {
                *value = 2;
            }
        }
        let prepared = hosted
            .workbench
            .prepare_session_query_with_settings(
                "parquet.query",
                &session,
                PrivateFormatPayload::new(br#"{"sql":"SELECT id FROM data","captureProfile":{"runtimeMetrics":"collect"}}"#.to_vec()).unwrap(),
                settings,
                HostedPlugin::policy(),
            )
            .unwrap();
        let job = hosted.workbench.submit_prepared(prepared).unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        while control.entered.load(Ordering::SeqCst) < 2 {
            assert!(Instant::now() < deadline, "nested tasks did not enter");
            std::thread::sleep(Duration::from_millis(1));
        }
        let next = other
            .submit_session_query(
                "parquet.query",
                &next_session,
                PrivateFormatPayload::new(br#"{"sql":"SELECT COUNT(*) FROM data","captureProfile":{"runtimeMetrics":"collect"}}"#.to_vec())
                    .unwrap(),
                HostedPlugin::policy(),
            )
            .unwrap();
        match mode {
            "cancel" => {
                hosted.workbench.cancel_job(&job).unwrap();
            }
            "owner_close" => {
                hosted.workbench.fence();
                hosted.workbench.shutdown().unwrap();
            }
            _ => {}
        }
        std::thread::sleep(Duration::from_millis(30));
        if mode != "owner_close" {
            let snapshot = hosted.workbench.poll_job(&job).unwrap().unwrap();
            assert!(matches!(
                state(&snapshot),
                JobState::Running | JobState::Canceling
            ));
        }
        assert_eq!(
            state(&other.poll_job(&next).unwrap().unwrap()),
            JobState::Queued,
            "{mode}: nested blocking task still owns the permit"
        );
        assert!(control.tasks.load(Ordering::SeqCst) > 0);
        control.release.store(true, Ordering::SeqCst);
        if mode != "owner_close" {
            let snapshot = hosted.wait_terminal(&job);
            assert_eq!(
                state(&snapshot),
                match mode {
                    "success" => JobState::Succeeded,
                    "failure" => JobState::Failed,
                    _ => JobState::Canceled,
                }
            );
            assert_eq!(
                control.tasks.load(Ordering::SeqCst),
                0,
                "{mode}: terminal precedes nested task exit"
            );
            if mode == "success" {
                let result = hosted.workbench.fetch_result(&job).unwrap().unwrap();
                assert_eq!(decode_frame(&result.private_result).2[0].num_rows(), 1);
                hosted
                    .workbench
                    .accept_decoded_result(&job, snapshot.result.unwrap())
                    .unwrap();
            }
        }
        let snapshot = wait_for_in(&other, &next, |snapshot| {
            state(snapshot) == JobState::Succeeded
        });
        assert_eq!(
            control.tasks.load(Ordering::SeqCst),
            0,
            "{mode}: next permit precedes nested task exit"
        );
        assert_eq!(
            control.executions.load(Ordering::SeqCst),
            1,
            "{mode}: the Query root executed once"
        );
        let result = other.fetch_result(&next).unwrap().unwrap();
        assert_eq!(decode_frame(&result.private_result).2[0].num_rows(), 1);
        other
            .accept_decoded_result(&next, snapshot.result.unwrap())
            .unwrap();
        other.fence();
        other.shutdown().unwrap();
    }
}

/// Acceptance finding 3 through a real Worker and Host: a reader's cancel
/// that reaches a succeeded Query while its terminal capture waits on a
/// producer that outlives the root stream stops only the capture (ADR-0180
/// decisions 10–11, #653 Q8). The producer lingers past the barrier's 2 s
/// bound, so the cancel is tried twice: during the barrier itself, and
/// during the wait for the runtime's last cleanup after the bound passed.
/// Either way the Run succeeds with its Results and all four plan phases,
/// and keeps no metrics: `notKept`, canceled while keeping.
#[test]
fn a_cancel_during_the_terminal_barrier_or_its_cleanup_wait_stops_only_the_capture() {
    use prisena_format_plugin_contract::{QueryCaptureNotKeptReasonV1, QueryCaptureOutcomeV1};
    for (moment, cancel_after) in [
        ("barrier", Duration::from_millis(800)),
        ("cleanup wait", Duration::from_millis(3_000)),
    ] {
        let control = Arc::new(Control {
            once: AtomicBool::new(true),
            tasks: AtomicUsize::new(0),
            entered: AtomicUsize::new(0),
            executions: AtomicUsize::new(0),
            release: AtomicBool::new(false),
            failure: false,
            success: true,
        });
        let hosted = HostedPlugin::start_with_adapter("parquet", |inner| {
            Arc::new(DrainAdapter {
                inner,
                control: Arc::clone(&control),
            })
        });
        let _release = ReleaseOnDrop(Arc::clone(&control));
        let session = hosted.open_demo();
        let declaration = hosted
            .workbench
            .session_query_declaration("parquet.query", &session)
            .unwrap();
        let mut settings = default_query_settings_v1(&declaration);
        for setting in &mut settings.values {
            if let QuerySettingValueV1::Integer { key, value } = setting
                && key == "queryEngine.executorThreads"
            {
                *value = 2;
            }
        }
        let prepared = hosted
            .workbench
            .prepare_session_query_with_settings(
                "parquet.query",
                &session,
                PrivateFormatPayload::new(br#"{"sql":"SELECT id FROM data","captureProfile":{"runtimeMetrics":"collect"}}"#.to_vec()).unwrap(),
                settings,
                HostedPlugin::policy(),
            )
            .unwrap();
        let job = hosted.workbench.submit_prepared(prepared).unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        while control.entered.load(Ordering::SeqCst) < 2 {
            assert!(Instant::now() < deadline, "nested tasks did not enter");
            std::thread::sleep(Duration::from_millis(1));
        }
        // The root stream ends at once; its blocking producer lingers.
        std::thread::sleep(cancel_after);
        assert_eq!(
            state(&hosted.workbench.poll_job(&job).unwrap().unwrap()),
            JobState::Running,
            "{moment}: the capture still waits"
        );
        hosted.workbench.cancel_job(&job).unwrap();
        std::thread::sleep(Duration::from_millis(50));
        control.release.store(true, Ordering::SeqCst);
        let snapshot = hosted.wait_terminal(&job);
        assert_eq!(state(&snapshot), JobState::Succeeded, "{moment}");
        let (envelope, segment) = workbench_evidence_segment(&hosted.workbench, &job);
        assert_eq!(
            envelope.capture,
            QueryCaptureOutcomeV1::NotKept {
                reason: QueryCaptureNotKeptReasonV1::CanceledWhileKeeping,
                budget: None,
                budget_mib: None,
                at_least_observations: None,
            },
            "{moment}"
        );
        let result = hosted.workbench.fetch_result(&job).unwrap().unwrap();
        assert_eq!(decode_frame(&result.private_result).2[0].num_rows(), 1);
        let records = segment
            .split(|byte| *byte == b'\n')
            .filter(|line| !line.is_empty())
            .map(|line| serde_json::from_slice::<serde_json::Value>(line).unwrap())
            .collect::<Vec<_>>();
        let kinds = records
            .iter()
            .map(|record| record["record"].as_str().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(
            kinds,
            [
                "head",
                "planPhase",
                "planPhase",
                "planPhase",
                "planPhase",
                "end"
            ],
            "{moment}: the plan phases alone"
        );
        assert!(
            records[4]["artifact"]["projections"][0]["nodes"]
                .as_array()
                .unwrap()
                .iter()
                .all(|node| node.get("operatorInstanceId").is_none()),
            "{moment}: no node names an operator instance"
        );
        hosted
            .workbench
            .accept_decoded_result(&job, snapshot.result.unwrap())
            .unwrap();
    }
}
