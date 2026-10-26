use std::fmt;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::{Context, Poll};

use datafusion::common::config::ConfigOptions;
use datafusion::common::{DataFusionError, Result};
use datafusion::execution::TaskContext;
use datafusion::execution::context::SessionContext;
use datafusion::execution::session_state::SessionStateBuilder;
use datafusion::physical_optimizer::PhysicalOptimizerRule;
use datafusion::physical_plan::stream::RecordBatchStreamAdapter;
use datafusion::physical_plan::{
    DisplayAs, DisplayFormatType, ExecutionPlan, PlanProperties, RecordBatchStream,
    SendableRecordBatchStream,
};
use futures::{FutureExt, Stream};

use crate::terminal_capture::{CaptureOutcome, Quiescence, RunEnd};
use crate::{
    ExecutedCaptureRequest, ExecutionCooperation, ExecutionRetentionLimits, ExecutionRunErrorStage,
    ExecutionRunStage, ExecutionTimingStage, RunOutput, RuntimeMetricsCapture,
    prepare_datafusion_run,
};

#[derive(Clone, Copy, Debug)]
enum Mode {
    Success,
    ZeroPartitions,
    ExecutionFailure,
    Pending,
    PollPanic,
    PlanningFailure,
}

#[derive(Debug)]
struct Control {
    mode: Mode,
    planned: AtomicUsize,
    executed: AtomicUsize,
    dropped_streams: AtomicUsize,
    metric_reads: AtomicUsize,
}

#[derive(Debug)]
struct Rule(Arc<Control>);
impl PhysicalOptimizerRule for Rule {
    fn optimize(
        &self,
        plan: Arc<dyn ExecutionPlan>,
        _: &ConfigOptions,
    ) -> Result<Arc<dyn ExecutionPlan>> {
        self.0.planned.fetch_add(1, Ordering::SeqCst);
        if matches!(self.0.mode, Mode::PlanningFailure) {
            return Err(DataFusionError::Plan(
                "controlled physical planning failure".into(),
            ));
        }
        let properties =
            if matches!(self.0.mode, Mode::ZeroPartitions) {
                Arc::new(plan.properties().as_ref().clone().with_partitioning(
                    datafusion::physical_plan::Partitioning::UnknownPartitioning(0),
                ))
            } else {
                Arc::clone(plan.properties())
            };
        Ok(Arc::new(ControlledExec {
            inner: plan,
            properties,
            control: Arc::clone(&self.0),
        }))
    }
    fn name(&self) -> &str {
        "execution_lifecycle_fixture"
    }
    fn schema_check(&self) -> bool {
        true
    }
}

#[derive(Debug)]
struct ControlledExec {
    inner: Arc<dyn ExecutionPlan>,
    properties: Arc<PlanProperties>,
    control: Arc<Control>,
}
impl DisplayAs for ControlledExec {
    fn fmt_as(&self, _: DisplayFormatType, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ControlledExec")
    }
}
impl ExecutionPlan for ControlledExec {
    fn apply_expressions(
        &self,
        f: &mut dyn FnMut(
            &Arc<dyn datafusion::physical_expr::PhysicalExpr>,
        ) -> Result<datafusion::common::tree_node::TreeNodeRecursion>,
    ) -> Result<datafusion::common::tree_node::TreeNodeRecursion> {
        self.inner.apply_expressions(f)
    }

    fn name(&self) -> &str {
        "ControlledExec"
    }
    fn properties(&self) -> &Arc<PlanProperties> {
        &self.properties
    }
    fn children(&self) -> Vec<&Arc<dyn ExecutionPlan>> {
        vec![&self.inner]
    }
    fn with_new_children(
        self: Arc<Self>,
        _: Vec<Arc<dyn ExecutionPlan>>,
    ) -> Result<Arc<dyn ExecutionPlan>> {
        Ok(self)
    }
    fn execute(
        &self,
        partition: usize,
        context: Arc<TaskContext>,
    ) -> Result<SendableRecordBatchStream> {
        self.control.executed.fetch_add(1, Ordering::SeqCst);
        let inner = match self.control.mode {
            Mode::Success | Mode::ZeroPartitions => self.inner.execute(partition, context)?,
            Mode::ExecutionFailure => {
                return Err(DataFusionError::ResourcesExhausted(
                    "controlled execution failure".into(),
                ));
            }
            Mode::Pending | Mode::PollPanic => Box::pin(RecordBatchStreamAdapter::new(
                self.schema(),
                futures::stream::pending(),
            )),
            Mode::PlanningFailure => unreachable!("planning never returned this operator"),
        };
        Ok(Box::pin(ControlledStream {
            inner,
            control: Arc::clone(&self.control),
        }))
    }
    fn metrics(&self) -> Option<datafusion::physical_plan::metrics::MetricsSet> {
        self.control.metric_reads.fetch_add(1, Ordering::SeqCst);
        None
    }
}
struct ControlledStream {
    inner: SendableRecordBatchStream,
    control: Arc<Control>,
}
impl Stream for ControlledStream {
    type Item = Result<datafusion::arrow::record_batch::RecordBatch>;
    fn poll_next(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        assert!(
            !matches!(self.control.mode, Mode::PollPanic),
            "controlled stream poll panic"
        );
        self.get_mut().inner.as_mut().poll_next(context)
    }
}
impl RecordBatchStream for ControlledStream {
    fn schema(&self) -> datafusion::arrow::datatypes::SchemaRef {
        self.inner.schema()
    }
}
impl Drop for ControlledStream {
    fn drop(&mut self) {
        self.control.dropped_streams.fetch_add(1, Ordering::SeqCst);
    }
}

fn context(mode: Mode) -> (SessionContext, Arc<Control>) {
    let control = Arc::new(Control {
        mode,
        planned: AtomicUsize::new(0),
        executed: AtomicUsize::new(0),
        dropped_streams: AtomicUsize::new(0),
        metric_reads: AtomicUsize::new(0),
    });
    let state = SessionStateBuilder::new()
        .with_default_features()
        .with_physical_optimizer_rules(vec![Arc::new(Rule(Arc::clone(&control)))])
        .build();
    (SessionContext::new_with_state(state), control)
}

#[tokio::test]
async fn prepared_owner_survives_success_and_execution_failure_without_a_second_drain() {
    for mode in [Mode::Success, Mode::ExecutionFailure] {
        let (context, control) = context(mode);
        let dataframe = context.sql("SELECT 1 AS value").await.unwrap();
        let mut planned = prepare_datafusion_run(
            dataframe,
            "owned-run",
            ExecutionRetentionLimits::managed_defaults(10),
            ExecutionCooperation::EngineDefault,
            None,
            None,
        )
        .await
        .unwrap();
        let root = Arc::downgrade(planned.executed_plan().root());
        assert_eq!(planned.stage(), ExecutionRunStage::Prepared);
        assert!(!planned.started());
        assert_eq!(control.executed.load(Ordering::SeqCst), 0);
        let result = planned.drain(context.task_ctx(), None, None).await;
        let terminal = match mode {
            Mode::Success => {
                let totals = result.unwrap();
                assert_eq!(totals.total_rows, 1);
                assert_eq!(totals.total_batches, 1);
                ExecutionRunStage::Succeeded
            }
            Mode::ExecutionFailure => {
                let error = result.err().unwrap();
                assert!(error.resources_exhausted);
                assert_eq!(error.stage(), ExecutionRunErrorStage::Execution);
                ExecutionRunStage::Failed
            }
            _ => unreachable!(),
        };
        assert!(planned.started());
        assert_eq!(planned.stage(), terminal);
        assert!(Arc::ptr_eq(
            &root.upgrade().unwrap(),
            planned.executed_plan().root()
        ));
        let retry = planned.drain(context.task_ctx(), None, None).await;
        assert_eq!(
            retry.err().unwrap().stage(),
            ExecutionRunErrorStage::Lifecycle
        );
        assert_eq!(planned.stage(), terminal);
        assert_eq!(control.executed.load(Ordering::SeqCst), 1);
        // The Executed phase is drawn after the drain, from the same root;
        // with metrics off nothing reads the operators' metrics.
        let captured = planned.capture_executed(ExecutedCaptureRequest {
            runtime_metrics: RuntimeMetricsCapture::Off,
            budget_bytes: u64::MAX,
            stop: &|| false,
            spill: true,
        });
        assert!(captured.spill.is_none());
        assert_eq!(control.metric_reads.load(Ordering::SeqCst), 0);
        let phases = match planned.into_output(captured.artifact, None).unwrap() {
            RunOutput::Succeeded(output) => {
                assert_eq!(mode as u8, Mode::Success as u8);
                assert_eq!(output.total_rows, 1);
                output.plan_evidence.artifacts
            }
            RunOutput::Ended(plan) => {
                assert_eq!(mode as u8, Mode::ExecutionFailure as u8);
                plan.artifacts
            }
        };
        assert_eq!(
            phases
                .iter()
                .map(|phase| phase.phase.native_id)
                .collect::<Vec<_>>(),
            [
                "logical.unoptimized",
                "logical.optimized",
                "physical.planned",
                "physical.executed"
            ]
        );
        assert!(root.upgrade().is_none());
        let captured =
            captured
                .pending
                .finish(RunEnd::Succeeded, Quiescence::Proven, u64::MAX, &|| false);
        assert_eq!(captured.outcome, CaptureOutcome::NotCollected);
        assert!(captured.runtime.is_none());
    }
}

#[tokio::test]
async fn dropping_a_polled_drain_releases_its_stream_but_keeps_its_owner_and_cannot_resume() {
    let (context, control) = context(Mode::Pending);
    let dataframe = context.sql("SELECT 1 AS value").await.unwrap();
    let observed = std::sync::Mutex::new(Vec::new());
    let observer = |stage, _| observed.lock().unwrap().push(stage);
    let mut planned = prepare_datafusion_run(
        dataframe,
        "cancel-run",
        ExecutionRetentionLimits::managed_defaults(10),
        ExecutionCooperation::EngineDefault,
        Some(&observer),
        None,
    )
    .await
    .unwrap();
    let root = Arc::downgrade(planned.executed_plan().root());
    let mut future = Box::pin(planned.drain(context.task_ctx(), Some(&observer), None));
    assert!(futures::poll!(future.as_mut()).is_pending());
    drop(future);
    assert_eq!(planned.stage(), ExecutionRunStage::Interrupted);
    assert!(planned.started());
    assert_eq!(control.executed.load(Ordering::SeqCst), 1);
    assert_eq!(control.dropped_streams.load(Ordering::SeqCst), 1);
    assert!(Arc::ptr_eq(
        &root.upgrade().unwrap(),
        planned.executed_plan().root()
    ));
    assert_eq!(*observed.lock().unwrap(), [ExecutionTimingStage::Planning]);
    assert!(
        planned
            .drain(context.task_ctx(), Some(&observer), None)
            .await
            .is_err()
    );
    assert_eq!(control.executed.load(Ordering::SeqCst), 1);
    drop(planned);
    assert!(root.upgrade().is_none());
}

#[tokio::test]
async fn an_unpolled_drain_consumes_the_attempt_without_starting_execution_or_reporting_timings() {
    let (context, control) = context(Mode::Success);
    let dataframe = context.sql("SELECT 1 AS value").await.unwrap();
    let observed = std::sync::Mutex::new(Vec::new());
    let observer = |stage, _| observed.lock().unwrap().push(stage);
    let mut planned = prepare_datafusion_run(
        dataframe,
        "unpolled-run",
        ExecutionRetentionLimits::managed_defaults(10),
        ExecutionCooperation::EngineDefault,
        Some(&observer),
        None,
    )
    .await
    .unwrap();
    drop(planned.drain(context.task_ctx(), Some(&observer), None));
    assert_eq!(planned.stage(), ExecutionRunStage::Interrupted);
    assert!(!planned.started());
    assert_eq!(control.executed.load(Ordering::SeqCst), 0);
    assert_eq!(*observed.lock().unwrap(), [ExecutionTimingStage::Planning]);
    assert!(planned.drain(context.task_ctx(), None, None).await.is_err());
    assert_eq!(control.executed.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn physical_planning_failure_has_an_explicit_stage_and_never_executes() {
    let (context, control) = context(Mode::PlanningFailure);
    let dataframe = context.sql("SELECT 1 AS value").await.unwrap();
    let failure = prepare_datafusion_run(
        dataframe,
        "planning-failure",
        ExecutionRetentionLimits::managed_defaults(10),
        ExecutionCooperation::EngineDefault,
        None,
        None,
    )
    .await
    .err()
    .unwrap();
    assert_eq!(failure.stage(), ExecutionRunErrorStage::Planning);
    assert_eq!(control.planned.load(Ordering::SeqCst), 1);
    assert_eq!(control.executed.load(Ordering::SeqCst), 0);
    assert_eq!(control.metric_reads.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn zero_partition_drain_starts_the_empty_stream_without_executing_the_root() {
    let (context, control) = context(Mode::ZeroPartitions);
    let dataframe = context.sql("SELECT 1 AS value").await.unwrap();
    let mut planned = prepare_datafusion_run(
        dataframe,
        "empty-run",
        ExecutionRetentionLimits::managed_defaults(10),
        ExecutionCooperation::EngineDefault,
        None,
        None,
    )
    .await
    .unwrap();
    assert!(!planned.started());
    let totals = planned.drain(context.task_ctx(), None, None).await.unwrap();
    assert_eq!(totals.total_rows, 0);
    assert_eq!(planned.stage(), ExecutionRunStage::Succeeded);
    assert!(planned.started());
    assert!(planned.stopped_at().is_some());
    assert_eq!(control.executed.load(Ordering::SeqCst), 0);
    let captured = planned.capture_executed(ExecutedCaptureRequest {
        runtime_metrics: RuntimeMetricsCapture::Off,
        budget_bytes: u64::MAX,
        stop: &|| false,
        spill: false,
    });
    let RunOutput::Succeeded(output) = planned.into_output(captured.artifact, None).unwrap() else {
        panic!("a drained Run keeps its Results");
    };
    assert_eq!(output.plan_evidence.artifacts.len(), 4);
    assert_eq!(control.metric_reads.load(Ordering::SeqCst), 0);
}

/// Scenario 22 at the R layer: a multi-partition root's Executed phase is
/// drawn from the root that actually executed, DataFusion's implicit
/// `CoalescePartitionsExec`, whose own output_rows counts every row; the
/// Planned phase still draws the planned root.
#[tokio::test]
async fn a_multi_partition_executed_phase_starts_at_its_implicit_coalescer_with_every_row() {
    use datafusion::arrow::array::Int64Array;
    use datafusion::arrow::datatypes::{DataType, Field, Schema};
    use datafusion::arrow::record_batch::RecordBatch;
    use datafusion::datasource::MemTable;
    use datafusion::prelude::SessionConfig;

    let schema = Arc::new(Schema::new(vec![Field::new(
        "value",
        DataType::Int64,
        false,
    )]));
    let partitions = (0..4_i64)
        .map(|partition| {
            vec![
                RecordBatch::try_new(
                    Arc::clone(&schema),
                    vec![Arc::new(Int64Array::from(vec![partition; 3]))],
                )
                .unwrap(),
            ]
        })
        .collect::<Vec<_>>();
    let context = SessionContext::new_with_config(SessionConfig::new().with_target_partitions(4));
    context
        .register_table(
            "data",
            Arc::new(MemTable::try_new(schema, partitions).unwrap()),
        )
        .unwrap();
    let dataframe = context.sql("SELECT value FROM data").await.unwrap();
    let mut planned = prepare_datafusion_run(
        dataframe,
        "partitioned-run",
        ExecutionRetentionLimits::managed_defaults(100),
        ExecutionCooperation::EngineDefault,
        None,
        None,
    )
    .await
    .unwrap();
    assert!(planned.executed_plan().implicit_root());
    let totals = planned.drain(context.task_ctx(), None, None).await.unwrap();
    assert_eq!(totals.total_rows, 12);
    // The Executed phase is drawn after the drain, from the same root.
    let captured = planned.capture_executed(ExecutedCaptureRequest {
        runtime_metrics: RuntimeMetricsCapture::Collect,
        budget_bytes: u64::MAX,
        stop: &|| false,
        spill: false,
    });
    let RunOutput::Succeeded(output) = planned.into_output(captured.artifact, None).unwrap() else {
        panic!("a drained Run keeps its Results");
    };
    let [.., planned_phase, executed_phase] = output.plan_evidence.artifacts.as_slice() else {
        panic!("four plan phases");
    };
    assert_eq!(planned_phase.phase.native_id, "physical.planned");
    assert_eq!(executed_phase.phase.native_id, "physical.executed");
    let planned_root = &planned_phase.projections[0].nodes[0];
    assert_ne!(planned_root.native_kind, "CoalescePartitionsExec");
    assert!(!planned_phase.raw.text.starts_with("CoalescePartitionsExec"));
    let executed_root = &executed_phase.projections[0].nodes[0];
    assert_eq!(executed_root.native_kind, "CoalescePartitionsExec");
    assert!(
        executed_phase
            .raw
            .text
            .starts_with("CoalescePartitionsExec")
    );
    // Its Raw line reads the wrapper's own drained rows; the operator graph
    // carries no metric (ADR-0180 decision 14).
    assert!(
        executed_phase
            .raw
            .text
            .lines()
            .next()
            .is_some_and(|line| line.contains("output_rows{partition=0}=12"))
    );
    // The coalescer's child is the planned root, drawn again below it.
    assert_eq!(
        executed_phase.projections[0].nodes[1].native_kind,
        planned_root.native_kind
    );
    // The executor's phases are exactly the Run Evidence segment's four, in
    // its order and with its bindings, which the frontend decoder requires.
    use prisena_model::query_result::{ExecutionBinding, PlanPhaseFamily};
    use prisena_model::run_evidence::RUN_PLAN_PHASES_V1;
    assert_eq!(
        output.plan_evidence.artifacts.len(),
        RUN_PLAN_PHASES_V1.len()
    );
    for (artifact, phase) in output
        .plan_evidence
        .artifacts
        .iter()
        .zip(RUN_PLAN_PHASES_V1)
    {
        assert_eq!(
            (
                artifact.phase.native_id,
                artifact.phase.native_name,
                artifact.phase.order,
                artifact.phase.family
            ),
            (
                phase.native_id,
                phase.native_name,
                phase.order,
                phase.family
            )
        );
        let binding = if phase.family == PlanPhaseFamily::Logical {
            ExecutionBinding::PlanOnly
        } else {
            ExecutionBinding::SameExecutionInstance
        };
        assert_eq!(artifact.execution_binding, binding);
    }
}

#[tokio::test]
async fn a_stream_poll_panic_preserves_the_owner_and_consumes_its_attempt() {
    let (context, control) = context(Mode::PollPanic);
    let dataframe = context.sql("SELECT 1 AS value").await.unwrap();
    let mut planned = prepare_datafusion_run(
        dataframe,
        "panic-run",
        ExecutionRetentionLimits::managed_defaults(10),
        ExecutionCooperation::EngineDefault,
        None,
        None,
    )
    .await
    .unwrap();
    let root = Arc::downgrade(planned.executed_plan().root());
    let result = std::panic::AssertUnwindSafe(planned.drain(context.task_ctx(), None, None))
        .catch_unwind()
        .await;
    assert!(result.is_err());
    assert_eq!(planned.stage(), ExecutionRunStage::Interrupted);
    assert!(planned.started());
    assert_eq!(control.dropped_streams.load(Ordering::SeqCst), 1);
    assert!(Arc::ptr_eq(
        &root.upgrade().unwrap(),
        planned.executed_plan().root()
    ));
    let retry = planned.drain(context.task_ctx(), None, None).await;
    assert_eq!(
        retry.err().unwrap().stage(),
        ExecutionRunErrorStage::Lifecycle
    );
    assert_eq!(control.executed.load(Ordering::SeqCst), 1);
    assert_eq!(control.metric_reads.load(Ordering::SeqCst), 0);
    drop(planned);
    assert!(root.upgrade().is_none());
}

#[tokio::test]
async fn value_owner_outlives_exact_plan_and_retained_results_on_all_run_outcomes() {
    struct Owner {
        drops: Arc<AtomicUsize>,
        root: std::sync::Mutex<Option<std::sync::Weak<dyn ExecutionPlan>>>,
    }
    impl Drop for Owner {
        fn drop(&mut self) {
            assert!(
                self.root
                    .lock()
                    .unwrap()
                    .as_ref()
                    .is_none_or(|root| root.upgrade().is_none()),
                "the executed graph drops before the value payment"
            );
            self.drops.fetch_add(1, Ordering::SeqCst);
        }
    }
    for mode in [
        Mode::Success,
        Mode::ZeroPartitions,
        Mode::ExecutionFailure,
        Mode::Pending,
        Mode::PlanningFailure,
    ] {
        let (context, _) = context(mode);
        let dataframe = context.sql("SELECT 1 AS value").await.unwrap();
        let drops = Arc::new(AtomicUsize::new(0));
        let owner = Arc::new(Owner {
            drops: Arc::clone(&drops),
            root: Default::default(),
        });
        let weak = Arc::downgrade(&owner);
        let attempt = crate::prepare_datafusion_run_with_value_owner(
            Some(crate::RetainedValueOwner::from_arc(owner)),
            dataframe,
            "value-owner",
            ExecutionRetentionLimits::managed_defaults(10),
            ExecutionCooperation::EngineDefault,
            None,
            None,
        )
        .await;
        let mut planned = match attempt {
            Err(error) => {
                assert!(matches!(mode, Mode::PlanningFailure));
                assert_eq!(error.stage(), ExecutionRunErrorStage::Planning);
                assert_eq!(drops.load(Ordering::SeqCst), 1);
                continue;
            }
            Ok(planned) => planned,
        };
        let root = Arc::downgrade(planned.executed_plan().root());
        *weak.upgrade().unwrap().root.lock().unwrap() = Some(root.clone());
        if matches!(mode, Mode::Pending) {
            let mut drain = Box::pin(planned.drain(context.task_ctx(), None, None));
            assert!(futures::poll!(drain.as_mut()).is_pending());
            drop(drain);
            assert!(weak.upgrade().is_some());
            drop(planned);
        } else {
            let result = planned.drain(context.task_ctx(), None, None).await;
            assert_eq!(result.is_err(), matches!(mode, Mode::ExecutionFailure));
            let capture = planned.capture_executed(ExecutedCaptureRequest {
                runtime_metrics: RuntimeMetricsCapture::Off,
                budget_bytes: 0,
                stop: &|| false,
                spill: false,
            });
            let output = planned
                .into_output(capture.artifact, capture.spill)
                .unwrap();
            assert!(root.upgrade().is_none());
            match output {
                RunOutput::Succeeded(output) => {
                    assert!(weak.upgrade().is_some());
                    assert!(!output.retained.encode().unwrap().is_empty());
                    drop(output);
                }
                RunOutput::Ended(_) => assert!(matches!(mode, Mode::ExecutionFailure)),
            }
        }
        assert!(weak.upgrade().is_none());
        assert_eq!(drops.load(Ordering::SeqCst), 1);
    }
}

#[tokio::test]
async fn an_unpolled_preparation_drops_its_dataframe_before_the_value_owner() {
    struct Owner {
        // The DataFrame's SessionState alone retains this optimizer rule's
        // control after the context and external control have been dropped.
        control: std::sync::Weak<Control>,
        drops: Arc<AtomicUsize>,
    }
    impl Drop for Owner {
        fn drop(&mut self) {
            assert!(
                self.control.upgrade().is_none(),
                "DataFrame state drops before payment"
            );
            self.drops.fetch_add(1, Ordering::SeqCst);
        }
    }
    let (context, control) = context(Mode::Success);
    let dataframe = context.sql("SELECT 1 AS value").await.unwrap();
    let weak = Arc::downgrade(&control);
    drop(context);
    drop(control);
    assert!(weak.upgrade().is_some());
    let drops = Arc::new(AtomicUsize::new(0));
    let future = crate::prepare_datafusion_run_with_value_owner(
        Some(crate::RetainedValueOwner::from_arc(Arc::new(Owner {
            control: weak.clone(),
            drops: Arc::clone(&drops),
        }))),
        dataframe,
        "unpolled-value-owner",
        ExecutionRetentionLimits::managed_defaults(10),
        ExecutionCooperation::EngineDefault,
        None,
        None,
    );
    drop(future);
    assert!(weak.upgrade().is_none());
    assert_eq!(drops.load(Ordering::SeqCst), 1);
}
