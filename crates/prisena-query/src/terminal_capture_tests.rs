//! The terminal capture, end to end on real DataFusion plans and real Tokio
//! runtimes: drain, stop the runtime within the bound, draw the Executed
//! phase and take the inventory with the plan alive, release, freeze.

use std::fmt;
use std::sync::Arc;
use std::time::{Duration, Instant};

use datafusion::arrow::array::Int64Array;
use datafusion::arrow::datatypes::{DataType, Field, Schema};
use datafusion::arrow::record_batch::RecordBatch;
use datafusion::common::Result;
use datafusion::common::config::ConfigOptions;
use datafusion::datasource::MemTable;
use datafusion::execution::TaskContext;
use datafusion::execution::context::SessionContext;
use datafusion::execution::session_state::SessionStateBuilder;
use datafusion::physical_optimizer::PhysicalOptimizerRule;
use datafusion::physical_plan::metrics::{ExecutionPlanMetricsSet, MetricBuilder, MetricsSet};
use datafusion::physical_plan::{
    DisplayAs, DisplayFormatType, ExecutionPlan, PlanProperties, SendableRecordBatchStream,
};
use serde_json::Value;

use crate::terminal_capture::{
    CaptureOutcome, IncompleteReason, NotKeptCause, Quiescence, RunEnd, TERMINAL_BARRIER,
    TerminalCapture, stop_runtime_within, terminal_barrier_bound,
};
use crate::{
    ExecutedCaptureRequest, ExecutionCooperation, ExecutionRetentionLimits, PlannedRun, RunOutput,
    RuntimeMetricsCapture, prepare_datafusion_run,
};

/// What a lingering producer does after the root stream has ended.
#[derive(Clone, Copy, Debug)]
enum Linger {
    /// A task that never finishes by itself; dropping it records its end.
    PendingTask,
    /// Blocking work that cannot be interrupted for this long.
    Blocking(Duration),
}

/// Wraps the root and starts one lingering producer on execute, the way a
/// DataFusion operator's background task can outlive its consumer.
#[derive(Debug)]
struct LingeringExec {
    inner: Arc<dyn ExecutionPlan>,
    linger: Linger,
    metrics: ExecutionPlanMetricsSet,
}

impl DisplayAs for LingeringExec {
    fn fmt_as(&self, _: DisplayFormatType, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "LingeringExec")
    }
}

/// Records the producer's end when its task is dropped.
struct EndOnDrop(datafusion::physical_plan::metrics::Timestamp);
impl Drop for EndOnDrop {
    fn drop(&mut self) {
        self.0.record();
    }
}

impl ExecutionPlan for LingeringExec {
    fn apply_expressions(
        &self,
        f: &mut dyn FnMut(
            &Arc<dyn datafusion::physical_expr::PhysicalExpr>,
        ) -> Result<datafusion::common::tree_node::TreeNodeRecursion>,
    ) -> Result<datafusion::common::tree_node::TreeNodeRecursion> {
        self.inner.apply_expressions(f)
    }
    fn name(&self) -> &str {
        "LingeringExec"
    }
    fn properties(&self) -> &Arc<PlanProperties> {
        self.inner.properties()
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
        let end = MetricBuilder::new(&self.metrics).end_timestamp(partition);
        match self.linger {
            Linger::PendingTask => {
                let guard = EndOnDrop(end);
                tokio::spawn(async move {
                    let _guard = guard;
                    std::future::pending::<()>().await;
                });
            }
            Linger::Blocking(duration) => {
                tokio::task::spawn_blocking(move || {
                    std::thread::sleep(duration);
                    end.record();
                });
            }
        }
        self.inner.execute(partition, context)
    }
    fn metrics(&self) -> Option<MetricsSet> {
        Some(self.metrics.clone_inner())
    }
}

#[derive(Debug)]
struct LingerRule(Linger);
impl PhysicalOptimizerRule for LingerRule {
    fn optimize(
        &self,
        plan: Arc<dyn ExecutionPlan>,
        _: &ConfigOptions,
    ) -> Result<Arc<dyn ExecutionPlan>> {
        Ok(Arc::new(LingeringExec {
            inner: plan,
            linger: self.0,
            metrics: ExecutionPlanMetricsSet::new(),
        }))
    }
    fn name(&self) -> &str {
        "terminal_capture_linger"
    }
    fn schema_check(&self) -> bool {
        true
    }
}

fn numbers(partitions: usize, rows: i64) -> Arc<MemTable> {
    let schema = Arc::new(Schema::new(vec![Field::new("n", DataType::Int64, false)]));
    let batch = |start: i64| {
        RecordBatch::try_new(
            Arc::clone(&schema),
            vec![Arc::new(Int64Array::from_iter_values(start..start + rows))],
        )
        .unwrap()
    };
    let partitions = (0..partitions as i64)
        .map(|p| vec![batch(p * rows)])
        .collect();
    Arc::new(MemTable::try_new(schema, partitions).unwrap())
}

fn session(linger: Option<Linger>, target_partitions: usize) -> SessionContext {
    // Bounded join batches let a cancel interrupt a Cartesian product, as
    // the Worker configures every Query.
    let config = datafusion::prelude::SessionConfig::new()
        .with_target_partitions(target_partitions)
        .set_bool("datafusion.execution.enforce_batch_size_in_joins", true);
    let mut builder = SessionStateBuilder::new()
        .with_config(config)
        .with_default_features();
    if let Some(linger) = linger {
        // Appended after DataFusion's own rules, so it wraps the final root.
        builder = builder.with_physical_optimizer_rule(Arc::new(LingerRule(linger)));
    }
    let context = SessionContext::new_with_state(builder.build());
    context.register_table("t", numbers(2, 5)).unwrap();
    context
}

struct Attempt {
    end: RunEnd,
    planned: PlannedRun,
    context: SessionContext,
}

/// Plan and drain on `runtime`, as the Worker does inside `block_on`.
/// `cancel_after` drops the drain future after that long.
fn attempt(
    runtime: &tokio::runtime::Runtime,
    sql: &str,
    linger: Option<Linger>,
    target_partitions: usize,
    cancel_after: Option<Duration>,
) -> Attempt {
    runtime.block_on(async {
        let context = session(linger, target_partitions);
        let dataframe = context.sql(sql).await.unwrap();
        // As the Worker plans every Query: a Cartesian product yields
        // between bounded batches, so a cancel can interrupt it.
        let mut planned = prepare_datafusion_run(
            dataframe,
            "capture-run",
            ExecutionRetentionLimits::managed_defaults(100),
            ExecutionCooperation::CrossJoins,
            None,
            None,
        )
        .await
        .unwrap();
        let end = {
            let drain = planned.drain(context.task_ctx(), None, None);
            match cancel_after {
                None => match drain.await {
                    Ok(_) => RunEnd::Succeeded,
                    Err(_) => RunEnd::Failed,
                },
                Some(after) => match tokio::time::timeout(after, drain).await {
                    Ok(Ok(_)) => RunEnd::Succeeded,
                    Ok(Err(_)) => RunEnd::Failed,
                    Err(_) => RunEnd::Canceled,
                },
            }
        };
        Attempt {
            end,
            planned,
            context,
        }
    })
}

struct Settled {
    capture: TerminalCapture,
    output: RunOutput,
    quiescence: Quiescence,
    /// The segment's four plan phases, as the Worker writes them.
    segment_phases: Vec<prisena_model::run_evidence::RunPlanArtifactV1>,
}

/// The Worker's terminal sequence, outside the runtime.
fn settle(
    runtime: tokio::runtime::Runtime,
    attempt: Attempt,
    runtime_metrics: RuntimeMetricsCapture,
    budget_bytes: u64,
    bound: Duration,
    stop: &dyn Fn() -> bool,
) -> Settled {
    let Attempt {
        end,
        planned,
        context,
    } = attempt;
    let stopped_at = planned.stopped_at().expect("the attempt started");
    let runtime_stop = stop_runtime_within(runtime, stopped_at + bound);
    let quiescence = runtime_stop.quiescence();
    let captured = planned.capture_executed(ExecutedCaptureRequest {
        runtime_metrics,
        budget_bytes,
        stop,
        spill: false,
    });
    let segment_artifact = captured.segment_artifact;
    let output = planned.into_output(captured.artifact, None).unwrap();
    drop(context);
    let capture = captured.pending.finish(end, quiescence, budget_bytes, stop);
    runtime_stop.finish();
    let prepared = match &output {
        RunOutput::Succeeded(output) => &output.plan_evidence.artifacts[..3],
        RunOutput::Ended(plan) => &plan.artifacts[..3],
    };
    let phases = [&prepared[0], &prepared[1], &prepared[2], &segment_artifact];
    let segment_phases = crate::segment_plan::run_plan_phases(&phases, &capture.executed_instances)
        .expect("the executor's four phases");
    Settled {
        capture,
        output,
        quiescence,
        segment_phases,
    }
}

fn multi_thread() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
}

fn current_thread() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

fn records(capture: &TerminalCapture) -> Vec<Value> {
    let bytes = capture
        .runtime
        .as_ref()
        .expect("kept runtime records")
        .encoded_records();
    std::str::from_utf8(bytes)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn executed_phase(output: &RunOutput) -> &crate::PlanArtifact {
    let plan = match output {
        RunOutput::Succeeded(output) => &output.plan_evidence,
        RunOutput::Ended(plan) => plan,
    };
    assert_eq!(plan.artifacts.len(), 4);
    let executed = &plan.artifacts[3];
    assert_eq!(executed.phase.native_id, "physical.executed");
    executed
}

#[test]
fn an_idle_runtime_stops_within_the_bound() {
    let runtime = multi_thread();
    runtime.block_on(async {
        drop(tokio::spawn(std::future::pending::<()>()));
    });
    let stop = stop_runtime_within(runtime, Instant::now() + TERMINAL_BARRIER);
    assert_eq!(stop.quiescence(), Quiescence::Proven);
    stop.finish();
}

#[test]
fn blocking_work_past_the_bound_is_unproven_and_still_joined() {
    let runtime = current_thread();
    let finished = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = Arc::clone(&finished);
    runtime.block_on(async move {
        tokio::task::spawn_blocking(move || {
            std::thread::sleep(Duration::from_millis(300));
            flag.store(true, std::sync::atomic::Ordering::SeqCst);
        });
    });
    let started = Instant::now();
    let stop = stop_runtime_within(runtime, Instant::now() + Duration::from_millis(30));
    assert_eq!(stop.quiescence(), Quiescence::Unproven);
    assert!(started.elapsed() < Duration::from_millis(250));
    stop.finish();
    assert!(finished.load(std::sync::atomic::Ordering::SeqCst));
}

#[test]
fn the_bound_never_exceeds_half_the_cancel_drain() {
    assert_eq!(
        terminal_barrier_bound(Duration::from_secs(30)),
        TERMINAL_BARRIER
    );
    assert_eq!(
        terminal_barrier_bound(Duration::from_secs(1)),
        Duration::from_millis(500)
    );
}

#[test]
fn a_succeeded_run_past_a_proven_barrier_is_complete_on_the_executed_graph() {
    // Two partitions: the executed root is the implicit CoalescePartitionsExec.
    let runtime = multi_thread();
    let attempt = attempt(&runtime, "SELECT n FROM t", None, 2, None);
    assert_eq!(attempt.end, RunEnd::Succeeded);
    let settled = settle(
        runtime,
        attempt,
        RuntimeMetricsCapture::Collect,
        64 << 20,
        TERMINAL_BARRIER,
        &|| false,
    );
    assert_eq!(settled.quiescence, Quiescence::Proven);
    assert_eq!(settled.capture.outcome, CaptureOutcome::Complete);
    let records = records(&settled.capture);
    let root = &records[0];
    assert_eq!(root["record"], "operator");
    assert_eq!(root["instance"], 0);
    assert_eq!(root["nativeKind"], "CoalescePartitionsExec");
    assert_eq!(root["implicit"], true);
    let root_rows = records
        .iter()
        .find(|record| {
            record["record"] == "observation"
                && record["instance"] == 0
                && record["value"]["variant"] == "outputRows"
        })
        .expect("the implicit root's output_rows");
    assert_eq!(root_rows["value"]["count"], "10");
    // Executed projection nodes name the instances they draw, the root first.
    assert_eq!(settled.capture.executed_instances.first(), Some(&Some(0)));
    let RunOutput::Succeeded(output) = &settled.output else {
        panic!("a succeeded Run keeps its Results");
    };
    assert_eq!(output.total_rows, 10);
    assert!(
        executed_phase(&settled.output)
            .raw
            .text
            .starts_with("CoalescePartitionsExec")
    );
}

#[test]
fn the_segments_plan_phases_carry_no_node_metrics_and_name_executed_instances() {
    let runtime = multi_thread();
    let attempt = attempt(&runtime, "SELECT n FROM t WHERE n > 1", None, 2, None);
    let settled = settle(
        runtime,
        attempt,
        RuntimeMetricsCapture::Collect,
        64 << 20,
        TERMINAL_BARRIER,
        &|| false,
    );
    assert_eq!(settled.capture.outcome, CaptureOutcome::Complete);
    let phases = &settled.segment_phases;
    assert_eq!(
        phases
            .iter()
            .map(|phase| phase.phase.native_id)
            .collect::<Vec<_>>(),
        prisena_model::run_evidence::RUN_PLAN_PHASES_V1.map(|phase| phase.native_id)
    );
    for phase in &phases[..3] {
        assert!(
            phase.projections[0]
                .nodes
                .iter()
                .all(|node| node.operator_instance_id.is_none()),
            "only the Executed phase draws operator instances"
        );
    }
    let executed = &phases[3].projections[0];
    assert_eq!(executed.nodes[0].native_kind, "CoalescePartitionsExec");
    assert_eq!(executed.nodes[0].operator_instance_id, Some(0));
    assert!(
        executed
            .nodes
            .iter()
            .all(|node| node.operator_instance_id.is_some())
    );
    // Its Raw text still states the engine's own metrics; no bounded node
    // metric survives in the graph (ADR-0180 decision 14).
    assert!(phases[3].raw.text.contains("output_rows"));
    let encoded = serde_json::to_string(&phases[3]).unwrap();
    assert!(!encoded.contains("\"metrics\""));
}

#[test]
fn a_capture_not_kept_names_no_operator_instance() {
    let runtime = current_thread();
    let attempt = attempt(&runtime, "SELECT n FROM t", None, 1, None);
    let settled = settle(
        runtime,
        attempt,
        RuntimeMetricsCapture::Collect,
        64,
        TERMINAL_BARRIER,
        &|| false,
    );
    assert!(matches!(
        settled.capture.outcome,
        CaptureOutcome::NotKept(NotKeptCause::ExceedsBudget { .. })
    ));
    assert!(
        settled.segment_phases[3].projections[0]
            .nodes
            .iter()
            .all(|node| node.operator_instance_id.is_none())
    );
}

#[test]
fn metrics_off_collects_nothing_and_keeps_every_phase() {
    let runtime = current_thread();
    let attempt = attempt(&runtime, "SELECT n FROM t", None, 1, None);
    let settled = settle(
        runtime,
        attempt,
        RuntimeMetricsCapture::Off,
        64 << 20,
        TERMINAL_BARRIER,
        &|| false,
    );
    assert_eq!(settled.capture.outcome, CaptureOutcome::NotCollected);
    assert!(settled.capture.runtime.is_none());
    assert!(settled.capture.executed_instances.is_empty());
    let executed = executed_phase(&settled.output);
    assert!(
        executed.projections[0]
            .nodes
            .iter()
            .all(|node| node.metrics.is_empty())
    );
}

#[test]
fn a_producer_that_outlives_the_root_stream_records_its_end_before_the_freeze() {
    // ADR-0180 decision 10, scenario 23: the producer's cleanup writes after
    // the root stream ended; stopping the runtime runs it before values are read.
    let runtime = multi_thread();
    let attempt = attempt(
        &runtime,
        "SELECT n FROM t",
        Some(Linger::PendingTask),
        1,
        None,
    );
    let settled = settle(
        runtime,
        attempt,
        RuntimeMetricsCapture::Collect,
        64 << 20,
        TERMINAL_BARRIER,
        &|| false,
    );
    assert_eq!(settled.capture.outcome, CaptureOutcome::Complete);
    let records = records(&settled.capture);
    let end = records
        .iter()
        .find(|record| {
            record["record"] == "observation" && record["value"]["variant"] == "endTimestamp"
        })
        .expect("the lingering producer's end_timestamp");
    assert!(end["value"]["timestamp"].is_string(), "{end}");
}

#[test]
fn producers_still_running_at_the_bound_make_a_succeeded_capture_incomplete() {
    let runtime = current_thread();
    let attempt = attempt(
        &runtime,
        "SELECT n FROM t",
        Some(Linger::Blocking(Duration::from_millis(400))),
        1,
        None,
    );
    let settled = settle(
        runtime,
        attempt,
        RuntimeMetricsCapture::Collect,
        64 << 20,
        Duration::from_millis(30),
        &|| false,
    );
    assert_eq!(settled.quiescence, Quiescence::Unproven);
    assert_eq!(
        settled.capture.outcome,
        CaptureOutcome::Incomplete(IncompleteReason::ProducersStillRunning)
    );
    assert!(matches!(settled.output, RunOutput::Succeeded(_)));
}

#[test]
fn a_cancel_during_execution_keeps_partial_running_totals_and_the_plan_phases() {
    let runtime = multi_thread();
    // A hundred million joined rows cannot finish before the cancel;
    // summing them keeps statistics from answering without executing.
    let attempt = attempt(
        &runtime,
        "SELECT sum(a.n + b.n + c.n + d.n + e.n + f.n + g.n + h.n) \
         FROM t a, t b, t c, t d, t e, t f, t g, t h",
        None,
        2,
        Some(Duration::from_millis(100)),
    );
    assert_eq!(attempt.end, RunEnd::Canceled);
    let settled = settle(
        runtime,
        attempt,
        RuntimeMetricsCapture::Collect,
        64 << 20,
        TERMINAL_BARRIER,
        &|| false,
    );
    assert_eq!(settled.capture.outcome, CaptureOutcome::Partial);
    assert!(!records(&settled.capture).is_empty());
    let RunOutput::Ended(plan) = &settled.output else {
        panic!("a canceled Run has no Results");
    };
    assert_eq!(plan.artifacts.len(), 4);
}

#[test]
fn an_execution_failure_keeps_partial_running_totals() {
    let runtime = current_thread();
    let attempt = attempt(&runtime, "SELECT n / (n - n) FROM t", None, 1, None);
    assert_eq!(attempt.end, RunEnd::Failed);
    let settled = settle(
        runtime,
        attempt,
        RuntimeMetricsCapture::Collect,
        64 << 20,
        TERMINAL_BARRIER,
        &|| false,
    );
    assert_eq!(settled.capture.outcome, CaptureOutcome::Partial);
    assert!(matches!(settled.output, RunOutput::Ended(_)));
}

#[test]
fn a_budget_too_small_keeps_nothing_and_never_a_subset() {
    let runtime = current_thread();
    let attempt = attempt(&runtime, "SELECT n FROM t", None, 1, None);
    let settled = settle(
        runtime,
        attempt,
        RuntimeMetricsCapture::Collect,
        64,
        TERMINAL_BARRIER,
        &|| false,
    );
    let CaptureOutcome::NotKept(NotKeptCause::ExceedsBudget {
        budget_bytes,
        at_least_observations: _,
    }) = settled.capture.outcome
    else {
        panic!("expected notKept, got {:?}", settled.capture.outcome);
    };
    assert_eq!(budget_bytes, 64);
    assert!(settled.capture.runtime.is_none());
    assert!(settled.capture.executed_instances.is_empty());
    // The Results and the plan phases are unaffected (ADR-0181 decision 4).
    let RunOutput::Succeeded(output) = &settled.output else {
        panic!("a succeeded Run keeps its Results");
    };
    assert_eq!(output.total_rows, 10);
    assert_eq!(output.plan_evidence.artifacts.len(), 4);
}

#[test]
fn a_cancel_after_the_results_are_in_stops_only_the_capture() {
    let runtime = current_thread();
    let attempt = attempt(&runtime, "SELECT n FROM t", None, 1, None);
    let settled = settle(
        runtime,
        attempt,
        RuntimeMetricsCapture::Collect,
        64 << 20,
        TERMINAL_BARRIER,
        &|| true,
    );
    assert_eq!(
        settled.capture.outcome,
        CaptureOutcome::NotKept(NotKeptCause::CanceledWhileKeeping)
    );
    assert!(matches!(settled.output, RunOutput::Succeeded(_)));
}

#[test]
fn an_ended_runs_capture_stopped_by_time_is_not_kept_as_a_freeze_failure() {
    let runtime = current_thread();
    let attempt = attempt(&runtime, "SELECT n / (n - n) FROM t", None, 1, None);
    let settled = settle(
        runtime,
        attempt,
        RuntimeMetricsCapture::Collect,
        64 << 20,
        TERMINAL_BARRIER,
        &|| true,
    );
    assert_eq!(
        settled.capture.outcome,
        CaptureOutcome::NotKept(NotKeptCause::FreezeFailed)
    );
}
