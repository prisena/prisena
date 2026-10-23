//! Real Host lifecycle check: an executed HashJoin plan retained by a provider
//! must fail the epoch before a normal terminal or the next Query permit.
use super::*;
use datafusion::arrow::array::UInt64Array;
use datafusion::arrow::datatypes::{DataType, Field, Schema, SchemaRef};
use datafusion::catalog::{Session, TableProvider};
use datafusion::execution::TaskContext;
use datafusion::logical_expr::{Expr, TableType};
use datafusion::physical_plan::{
    DisplayAs, DisplayFormatType, ExecutionPlan, PlanProperties, SendableRecordBatchStream,
};
use datafusion::prelude::SessionContext;
use prisena_format_plugin_contract::PlatformIdentity;
use prisena_format_plugin_contract::grpc_wire::OwnerReference;
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterResult, JobExecutionContext, RetainedProjectionRequest,
};
use prisena_plugin_sdk::adapter::{DefaultFormatAdapter, QueryTable, QueryTableRequest};
use prisena_plugin_sdk::catalog::AdapterContribution;
use std::future::Future;
use std::pin::Pin;
use std::sync::Mutex;

#[derive(Debug, Default)]
struct RetainedPlans {
    plans: Mutex<Vec<Arc<dyn ExecutionPlan>>>,
    providers: std::sync::atomic::AtomicUsize,
    entered: std::sync::atomic::AtomicBool,
    release: std::sync::atomic::AtomicBool,
}
#[derive(Debug)]
struct RetainingExec {
    inner: Arc<dyn ExecutionPlan>,
    plans: Arc<RetainedPlans>,
}
impl DisplayAs for RetainingExec {
    fn fmt_as(&self, _: DisplayFormatType, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("RetainingExec")
    }
}
impl ExecutionPlan for RetainingExec {
    fn name(&self) -> &str {
        "RetainingExec"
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
            plans: Arc::clone(&self.plans),
        }))
    }
    fn execute(
        &self,
        partition: usize,
        context: Arc<TaskContext>,
    ) -> datafusion::error::Result<SendableRecordBatchStream> {
        self.plans
            .plans
            .lock()
            .unwrap()
            .push(Arc::clone(&self.inner));
        self.plans
            .entered
            .store(true, std::sync::atomic::Ordering::SeqCst);
        let deadline = Instant::now() + Duration::from_secs(5);
        while !self.plans.release.load(std::sync::atomic::Ordering::SeqCst) {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(1));
        }
        self.inner.execute(partition, context)
    }
}
#[derive(Debug)]
struct JoinTable {
    schema: SchemaRef,
    plans: Arc<RetainedPlans>,
}
impl TableProvider for JoinTable {
    fn schema(&self) -> SchemaRef {
        Arc::clone(&self.schema)
    }
    fn table_type(&self) -> TableType {
        TableType::Base
    }
    fn scan<'life0, 'life1, 'life2, 'life3, 'async_trait>(
        &'life0 self,
        state: &'life1 dyn Session,
        _projection: Option<&'life2 Vec<usize>>,
        _filters: &'life3 [Expr],
        _limit: Option<usize>,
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
            let context = SessionContext::new_with_config_rt(
                state.config().clone().with_target_partitions(1),
                Arc::clone(state.runtime_env()),
            );
            let batch = RecordBatch::try_new(
                Arc::clone(&self.schema),
                vec![Arc::new(UInt64Array::from_iter_values(0..1000))],
            )?;
            context.register_batch("source", batch)?;
            let frame = context
                .sql("SELECT a.id FROM source a JOIN source b ON a.id=b.id")
                .await?;
            let inner = frame.create_physical_plan().await?;
            assert!(
                datafusion::physical_plan::displayable(inner.as_ref())
                    .indent(false)
                    .to_string()
                    .contains("HashJoinExec")
            );
            Ok(Arc::new(RetainingExec {
                inner,
                plans: Arc::clone(&self.plans),
            }) as Arc<dyn ExecutionPlan>)
        })
    }
}
struct LeakingAdapter {
    inner: Arc<dyn DefaultFormatAdapter>,
    plans: Arc<RetainedPlans>,
}
impl DefaultFormatAdapter for LeakingAdapter {
    fn contribution(&self, p: &PlatformIdentity) -> AdapterContribution {
        self.inner.contribution(p)
    }
    fn execute(
        &self,
        j: AdapterJob,
        c: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        self.inner.execute(j, c)
    }
    fn table_provider(
        &self,
        id: &str,
        r: QueryTableRequest<'_>,
    ) -> Result<QueryTable, AdapterFailure> {
        let mut table = self.inner.table_provider(id, r)?;
        self.plans
            .providers
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        table.provider = Arc::new(JoinTable {
            schema: Arc::new(Schema::new(vec![Field::new("id", DataType::UInt64, false)])),
            plans: Arc::clone(&self.plans),
        });
        Ok(table)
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
    fn release_owner(&self, o: &OwnerReference) {
        self.inner.release_owner(o);
    }
    fn revoke_connection_revision(&self, r: &str) -> Result<(), AdapterFailure> {
        self.inner.revoke_connection_revision(r)
    }
}
#[test]
fn retained_executed_hash_join_fails_epoch_instead_of_publishing_a_success_or_releasing_a_permit() {
    let plans = Arc::new(RetainedPlans::default());
    let hosted = HostedPlugin::start_with_adapter("parquet", |inner| {
        Arc::new(LeakingAdapter {
            inner,
            plans: Arc::clone(&plans),
        })
    });
    let session = hosted.open_demo();
    let other = hosted
        ._process
        .create_workbench("resource-next-window")
        .unwrap();
    let next_session = open_in(
        &other,
        "parquet.open.v1",
        "resource-next-open",
        &demo_fixture(),
        b"{}",
    )
    .unwrap()
    .0;
    let job = hosted.submit_query(&session, "SELECT id FROM data");
    let deadline = Instant::now() + Duration::from_secs(5);
    while !plans.entered.load(std::sync::atomic::Ordering::SeqCst) {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(1));
    }
    let next = other
        .submit_session_query(
            "parquet.query",
            &next_session,
            PrivateFormatPayload::new(
                br#"{"sql":"SELECT id FROM data","captureProfile":{"runtimeMetrics":"collect"}}"#
                    .to_vec(),
            )
            .unwrap(),
            HostedPlugin::policy(),
        )
        .unwrap();
    assert_eq!(
        state(&other.poll_job(&next).unwrap().unwrap()),
        JobState::Queued
    );
    plans
        .release
        .store(true, std::sync::atomic::Ordering::SeqCst);
    loop {
        match hosted.workbench.poll_job(&job) {
            Ok(Some(snapshot)) => assert!(
                !matches!(
                    state(&snapshot),
                    JobState::Succeeded | JobState::Failed | JobState::Canceled
                ),
                "normal terminal before unsafe accounting is fenced"
            ),
            Err(error) => {
                assert_eq!(
                    error.code,
                    prisena_core::SelectedHostErrorCode::WorkerEpochFailed
                );
                break;
            }
            Ok(None) => panic!("accepted job disappeared"),
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(!hosted.connection.is_live());
    assert!(other.poll_job(&next).is_err());
    assert!(!plans.plans.lock().unwrap().is_empty());
    assert_eq!(
        plans.providers.load(std::sync::atomic::Ordering::SeqCst),
        1,
        "next Query never entered the adapter or acquired the leaked permit"
    );
    // This is the executed engine plan retaining its real reservation.
    plans.plans.lock().unwrap().clear();
}
