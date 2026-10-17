//! An owned, single-attempt Query execution. Preparing never executes the plan;
//! draining borrows its owner so cancellation drops the stream but preserves the
//! exact executed root until the caller releases it. This is the current V2
//! bounded capture path, not a terminal barrier or complete-evidence publisher.

use std::future::Future;
use std::sync::Arc;
use std::time::Instant;

use datafusion::common::tree_node::{Transformed, TreeNode};
use datafusion::dataframe::DataFrame;
use datafusion::execution::TaskContext;
use datafusion::physical_plan::ExecutionPlan;
use datafusion::physical_plan::coop::CooperativeExec;
use datafusion::physical_plan::joins::CrossJoinExec;
use futures::StreamExt;

use crate::{
    BoundaryScope, DataTypeFamily, ExecutionBoundary, ExecutionBoundaryObserver,
    ExecutionCooperation, ExecutionRetentionLimits, ExecutionRunError, ExecutionRunErrorStage,
    ExecutionRunOutput, ExecutionTimingObserver, ExecutionTimingStage, PlanArtifact, PlanEvidence,
    PlanEvidenceLimits, PlanPhase, PlanPhaseFamily, PlanProducer, ResultColumn, RowRetainer,
    RuntimeMetricsCapture, TabularRetention, batch_summary, logical_artifact, observe_timing,
    physical_artifact, run_evidence, spill_observation,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExecutionRunStage {
    Prepared,
    Draining,
    Succeeded,
    Failed,
    /// A drain future was dropped or unwound. Its single attempt cannot resume.
    Interrupted,
}

struct Lifecycle {
    stage: ExecutionRunStage,
    started: bool,
}

/// Owns the exact planned/executed graph and all bounded row-retention state.
/// Successful output is pure evidence; the caller still owns this plan until
/// dropping PlannedRun, before retiring its Query runtime and checking resources.
pub struct PlannedRun {
    executed: run_evidence::ExecutedPlan,
    artifacts: Vec<PlanArtifact>,
    columns: Vec<ResultColumn>,
    limits: PlanEvidenceLimits,
    retention: ExecutionRetentionLimits,
    retainer: Option<RowRetainer>,
    total_rows: u64,
    total_batches: usize,
    batches: Vec<crate::ArrowBatchSummary>,
    run_id: String,
    lifecycle: Lifecycle,
}

/// Build one physical plan and its first three legacy plan artifacts. Nothing
/// here calls ExecutionPlan::execute or inspects runtime metrics.
pub async fn prepare_datafusion_run(
    dataframe: DataFrame,
    run_id: &str,
    retention: ExecutionRetentionLimits,
    cooperation: ExecutionCooperation,
    observer: Option<&ExecutionTimingObserver<'_>>,
    boundaries: Option<&ExecutionBoundaryObserver<'_>>,
) -> Result<PlannedRun, ExecutionRunError> {
    let retention = retention.bounded();
    let limits = PlanEvidenceLimits::PRODUCTION;
    let unoptimized = dataframe.logical_plan().clone();
    let optimized = dataframe.clone().into_optimized_plan().map_err(|error| {
        ExecutionRunError::datafusion(error, "Logical optimization failed")
            .at_stage(ExecutionRunErrorStage::Planning)
    })?;

    // This is the sole physical-plan construction. The same Arc is
    // displayed, drained, and inspected for terminal metrics.
    let planning_scope = BoundaryScope::new(boundaries, ExecutionTimingStage::Planning);
    let planning_started = observer.map(|_| Instant::now());
    let planned = dataframe.create_physical_plan().await.map_err(|error| {
        ExecutionRunError::datafusion(error, "Physical planning failed")
            .at_stage(ExecutionRunErrorStage::Planning)
    });
    observe_timing(observer, ExecutionTimingStage::Planning, planning_started);
    planning_scope.finish(planned.is_ok());
    let physical = planned?;
    let physical = if cooperation == ExecutionCooperation::CrossJoins {
        physical
            .transform_up(|plan| {
                if plan.downcast_ref::<CrossJoinExec>().is_some() {
                    Ok(Transformed::yes(
                        Arc::new(CooperativeExec::new(plan)) as Arc<dyn ExecutionPlan>
                    ))
                } else {
                    Ok(Transformed::no(plan))
                }
            })
            .map_err(|error| {
                ExecutionRunError::datafusion(error, "Cooperative Join planning failed")
                    .at_stage(ExecutionRunErrorStage::Planning)
            })?
            .data
    } else {
        physical
    };
    // Before the Planned phase is drawn, so the subquery input wrappers that
    // execute are the instances both physical phases draw (ADR-0180 decision
    // 10, ADR-0181 decision 6).
    let (physical, wrappers) =
        run_evidence::coalesce_scalar_subquery_inputs(physical).map_err(|error| {
            ExecutionRunError::datafusion(error, "Scalar subquery input planning failed")
                .at_stage(ExecutionRunErrorStage::Planning)
        })?;

    let unoptimized_artifact = logical_artifact(
        run_id,
        PlanPhase {
            native_id: "logical.unoptimized",
            native_name: "Unoptimized Logical Plan",
            order: 0,
            family: PlanPhaseFamily::Logical,
        },
        &unoptimized,
        limits,
    );
    let optimized_artifact = logical_artifact(
        run_id,
        PlanPhase {
            native_id: "logical.optimized",
            native_name: "Optimized Logical Plan",
            order: 1,
            family: PlanPhaseFamily::Logical,
        },
        &optimized,
        limits,
    );
    let planned_artifact = physical_artifact(
        run_id,
        PlanPhase {
            native_id: "physical.planned",
            native_name: "Planned Physical Plan",
            order: 2,
            family: PlanPhaseFamily::Physical,
        },
        &physical,
        false,
        limits,
    );

    let output_schema = physical.schema();
    let executed =
        run_evidence::ExecutedPlan::with_implicit_wrappers(Arc::clone(&physical), wrappers);
    let columns = output_schema
        .fields()
        .iter()
        .map(|field| ResultColumn {
            name: field.name().clone(),
            data_type: field.data_type().to_string(),
            type_family: DataTypeFamily::of_arrow(field.data_type()),
        })
        .collect();

    let retainer = RowRetainer::new(
        Arc::clone(&output_schema),
        TabularRetention {
            rows: retention.rows,
            cell_characters: retention.cell_characters,
            bytes: retention.result_bytes,
        },
    )
    .map_err(|detail| ExecutionRunError::from(detail).at_stage(ExecutionRunErrorStage::Planning))?;
    Ok(PlannedRun {
        executed,
        artifacts: vec![unoptimized_artifact, optimized_artifact, planned_artifact],
        columns,
        limits,
        retention,
        retainer: Some(retainer),
        total_rows: 0,
        total_batches: 0,
        batches: Vec::new(),
        run_id: run_id.to_owned(),
        lifecycle: Lifecycle {
            stage: ExecutionRunStage::Prepared,
            started: false,
        },
    })
}

impl PlannedRun {
    pub fn executed_plan(&self) -> &run_evidence::ExecutedPlan {
        &self.executed
    }
    pub fn stage(&self) -> ExecutionRunStage {
        self.lifecycle.stage
    }
    /// True once this attempt starts DataFusion stream execution, including
    /// the zero-partition Empty stream that does not call root.execute().
    /// Constructing and dropping an unpolled drain future does not start SQL.
    pub fn started(&self) -> bool {
        self.lifecycle.started
    }

    /// Consume this Run's sole drain attempt immediately, even before the
    /// returned future is polled. Dropping it drops its stream and marks the
    /// attempt Interrupted, while this owner continues to retain the same root.
    pub fn drain<'a>(
        &'a mut self,
        task_context: Arc<TaskContext>,
        runtime_metrics: RuntimeMetricsCapture,
        observer: Option<&'a ExecutionTimingObserver<'a>>,
        boundaries: Option<&'a ExecutionBoundaryObserver<'a>>,
    ) -> impl Future<Output = Result<ExecutionRunOutput, ExecutionRunError>> + 'a {
        let Self {
            executed,
            artifacts,
            columns,
            limits,
            retention,
            retainer,
            total_rows,
            total_batches,
            batches,
            run_id,
            lifecycle,
        } = self;
        let guard = if lifecycle.stage == ExecutionRunStage::Prepared {
            lifecycle.stage = ExecutionRunStage::Draining;
            Some(DrainGuard { lifecycle })
        } else {
            None
        };
        async move {
            let Some(mut guard) = guard else {
                return Err(lifecycle_error(
                    "This Run's drain attempt was already consumed",
                ));
            };
            let result = async {
                let row_retainer = retainer.as_mut().ok_or_else(|| lifecycle_error("This Run has no row retainer"))?;
                let execution_scope = BoundaryScope::new(boundaries, ExecutionTimingStage::Execution);
                let execution_started = observer.map(|_| Instant::now());
                guard.lifecycle.started = true;
                let mut stream = match executed.execute(task_context) {
                    Ok(stream) => stream,
                    Err(error) => {
                        observe_timing(observer, ExecutionTimingStage::Execution, execution_started);
                        return Err(ExecutionRunError::datafusion(error, "Query execution could not start"));
                    }
                };
                let drained = async {
                    // Drain every produced batch; only retained rows stop at a bound.
                    while let Some(batch) = stream.next().await {
                        let batch = batch.map_err(|error| ExecutionRunError::datafusion(error, "Query execution failed"))?;
                        let sequence = *total_batches;
                        *total_rows = total_rows.saturating_add(batch.num_rows() as u64);
                        *total_batches += 1;
                        if batches.len() < retention.batch_summaries {
                            batches.push(batch_summary(run_id, sequence, &batch));
                        }
                        row_retainer.offer(&batch)?;
                    }
                    Ok::<_, ExecutionRunError>(())
                }.await;
                observe_timing(observer, ExecutionTimingStage::Execution, execution_started);
                execution_scope.finish(drained.is_ok());
                drop(stream);
                drained?;

                // Preserve the existing bounded V2 capture. The actual root
                // remains owned here; runtime-stop proof and complete capture
                // outcomes are separate contracts, not inferred from drain.
                let metrics_scope = BoundaryScope::new(boundaries, ExecutionTimingStage::Metrics);
                let metrics_started = observer.map(|_| Instant::now());
                let collect_metrics = runtime_metrics == RuntimeMetricsCapture::Collect;
                let executed_artifact = physical_artifact(
                    run_id,
                    PlanPhase { native_id: "physical.executed", native_name: "Executed Physical Plan",
                        order: 3, family: PlanPhaseFamily::Runtime },
                    executed.root(), collect_metrics, *limits,
                );
                let spill = boundaries.filter(|_| collect_metrics)
                    .filter(|o| std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| o(ExecutionBoundary::Enabled))).unwrap_or(false))
                    .map(|_| spill_observation(executed.root()));
                observe_timing(observer, ExecutionTimingStage::Metrics, metrics_started);
                metrics_scope.finish(true);
                let mut phases = std::mem::take(artifacts);
                phases.push(executed_artifact);
                let warnings = if phases.iter().any(|artifact| !artifact.warnings.is_empty()) {
                    vec!["One or more plan artifacts are incomplete; inspect artifact and projection warnings.".to_owned()]
                } else { Vec::new() };
                Ok(ExecutionRunOutput {
                    spill,
                    plan_evidence: PlanEvidence { schema_version: 1,
                        producer: PlanProducer { namespace: "datafusion", engine_version: datafusion::DATAFUSION_VERSION },
                        limits: *limits, artifacts: phases, warnings },
                    columns: std::mem::take(columns), total_rows: *total_rows, total_batches: *total_batches,
                    batches: std::mem::take(batches),
                    retained: retainer.take().ok_or_else(|| lifecycle_error("This Run's row retainer was already consumed"))?.finish(),
                })
            }.await;
            guard.finish(if result.is_ok() {
                ExecutionRunStage::Succeeded
            } else {
                ExecutionRunStage::Failed
            });
            result
        }
    }
}

fn lifecycle_error(detail: &str) -> ExecutionRunError {
    ExecutionRunError::from(detail.to_owned()).at_stage(ExecutionRunErrorStage::Lifecycle)
}

struct DrainGuard<'a> {
    lifecycle: &'a mut Lifecycle,
}
impl DrainGuard<'_> {
    fn finish(&mut self, stage: ExecutionRunStage) {
        self.lifecycle.stage = stage;
    }
}
impl Drop for DrainGuard<'_> {
    fn drop(&mut self) {
        if self.lifecycle.stage == ExecutionRunStage::Draining {
            self.lifecycle.stage = ExecutionRunStage::Interrupted;
        }
    }
}
