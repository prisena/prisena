//! An owned, single-attempt Query execution. Preparing never executes the plan;
//! draining borrows its owner so cancellation drops the stream but preserves the
//! exact executed root until the caller releases it. After the drain, whatever
//! its outcome, the owner draws the Executed phase and takes the metric
//! inventory with the plan alive, then releases the plan before the values are
//! frozen ([`crate::terminal_capture`]).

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

use std::panic::{AssertUnwindSafe, catch_unwind};

use crate::terminal_capture::{Quiescence, RunEnd, TerminalCapture};
use crate::{
    BoundaryScope, DataTypeFamily, ExecutionBoundaryObserver, ExecutionCooperation,
    ExecutionErrorFormatting, ExecutionRetentionLimits, ExecutionRunError, ExecutionRunErrorStage,
    ExecutionRunOutput, ExecutionTimingObserver, ExecutionTimingStage, PlanArtifact, PlanEvidence,
    PlanEvidenceLimits, PlanPhase, PlanPhaseFamily, PlanProducer, ResultColumn, RetainedValueOwner,
    RowRetainer, RuntimeMetricsCapture, SpillObservation, TabularRetention, batch_summary,
    logical_artifact, observe_timing, physical_artifact, run_evidence, spill_observation,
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
    stopped_at: Option<Instant>,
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

/// Build one physical plan and its first three plan phases. Nothing here
/// calls ExecutionPlan::execute or inspects runtime metrics.
pub async fn prepare_datafusion_run(
    dataframe: DataFrame,
    run_id: &str,
    retention: ExecutionRetentionLimits,
    cooperation: ExecutionCooperation,
    observer: Option<&ExecutionTimingObserver<'_>>,
    boundaries: Option<&ExecutionBoundaryObserver<'_>>,
) -> Result<PlannedRun, ExecutionRunError> {
    prepare_datafusion_run_with_value_owner(
        None,
        dataframe,
        run_id,
        retention,
        cooperation,
        observer,
        boundaries,
    )
    .await
}

// An unpolled async fn drops its captured inputs in argument order. Group
// values before payment in one input before constructing that future; keeping
// the owner as a separate argument is insufficient before the first poll.
struct OwnedPlanningInput {
    dataframe: DataFrame,
    value_owner: Option<RetainedValueOwner>,
}

/// Prepare with an original, already-admitted value hold. The hold precedes
/// planning/schema work and follows retained output through final encoding.
/// It carries no source authority and does not cover escaped bare Arrow aliases.
/// A private grouped input preserves value-before-payment destruction even if
/// the returned preparation future is dropped before its first poll.
pub fn prepare_datafusion_run_with_value_owner<'a>(
    value_owner: Option<RetainedValueOwner>,
    dataframe: DataFrame,
    run_id: &'a str,
    retention: ExecutionRetentionLimits,
    cooperation: ExecutionCooperation,
    observer: Option<&'a ExecutionTimingObserver<'a>>,
    boundaries: Option<&'a ExecutionBoundaryObserver<'a>>,
) -> impl Future<Output = Result<PlannedRun, ExecutionRunError>> + 'a {
    prepare_datafusion_run_with_error_formatting(
        value_owner,
        dataframe,
        run_id,
        retention,
        cooperation,
        observer,
        boundaries,
        ExecutionErrorFormatting::Original,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn prepare_datafusion_run_with_error_formatting<'a>(
    value_owner: Option<RetainedValueOwner>,
    dataframe: DataFrame,
    run_id: &'a str,
    retention: ExecutionRetentionLimits,
    cooperation: ExecutionCooperation,
    observer: Option<&'a ExecutionTimingObserver<'a>>,
    boundaries: Option<&'a ExecutionBoundaryObserver<'a>>,
    error_formatting: ExecutionErrorFormatting<'a>,
) -> impl Future<Output = Result<PlannedRun, ExecutionRunError>> + 'a {
    prepare_owned_datafusion_run(
        OwnedPlanningInput {
            dataframe,
            value_owner,
        },
        run_id,
        retention,
        cooperation,
        observer,
        boundaries,
        error_formatting,
    )
}

async fn prepare_owned_datafusion_run(
    input: OwnedPlanningInput,
    run_id: &str,
    retention: ExecutionRetentionLimits,
    cooperation: ExecutionCooperation,
    observer: Option<&ExecutionTimingObserver<'_>>,
    boundaries: Option<&ExecutionBoundaryObserver<'_>>,
    error_formatting: ExecutionErrorFormatting<'_>,
) -> Result<PlannedRun, ExecutionRunError> {
    // Once polled, locals drop in reverse declaration order: the DataFrame and
    // all subsequent planning temporaries precede this original hold's Drop.
    let value_owner = input.value_owner;
    let dataframe = input.dataframe;
    let retention = retention.bounded();
    let limits = PlanEvidenceLimits::PRODUCTION;
    let unoptimized = dataframe.logical_plan().clone();
    let optimized = dataframe.clone().into_optimized_plan().map_err(|error| {
        ExecutionRunError::format_datafusion(error, "Logical optimization failed", error_formatting)
            .at_stage(ExecutionRunErrorStage::Planning)
    })?;

    // This is the sole physical-plan construction. The same Arc is
    // displayed, drained, and inspected for terminal metrics.
    let planning_scope = BoundaryScope::new(boundaries, ExecutionTimingStage::Planning);
    let planning_started = observer.map(|_| Instant::now());
    let planned = dataframe.create_physical_plan().await.map_err(|error| {
        ExecutionRunError::format_datafusion(error, "Physical planning failed", error_formatting)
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
                ExecutionRunError::format_datafusion(
                    error,
                    "Cooperative Join planning failed",
                    error_formatting,
                )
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
            ExecutionRunError::format_datafusion(
                error,
                "Scalar subquery input planning failed",
                error_formatting,
            )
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
    let (planned_artifact, _) = physical_artifact(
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
        None,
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

    let retainer = RowRetainer::with_value_owner(
        value_owner.clone(),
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
            stopped_at: None,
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
    /// When this attempt's root stream ended, failed or was dropped: the
    /// moment its terminal barrier is measured from. `None` before it started.
    pub fn stopped_at(&self) -> Option<Instant> {
        self.lifecycle.stopped_at
    }

    /// Consume this Run's sole drain attempt immediately, even before the
    /// returned future is polled. Dropping it drops its stream and marks the
    /// attempt Interrupted, while this owner continues to retain the same root.
    /// The drain only drains: the Executed phase and runtime metrics are
    /// captured afterwards by [`Self::capture_executed`].
    pub fn drain<'a>(
        &'a mut self,
        task_context: Arc<TaskContext>,
        observer: Option<&'a ExecutionTimingObserver<'a>>,
        boundaries: Option<&'a ExecutionBoundaryObserver<'a>>,
    ) -> impl Future<Output = Result<DrainTotals, ExecutionRunError>> + 'a {
        self.drain_with_error_formatting(
            task_context,
            observer,
            boundaries,
            ExecutionErrorFormatting::Original,
        )
    }

    pub fn drain_with_error_formatting<'a>(
        &'a mut self,
        task_context: Arc<TaskContext>,
        observer: Option<&'a ExecutionTimingObserver<'a>>,
        boundaries: Option<&'a ExecutionBoundaryObserver<'a>>,
        error_formatting: ExecutionErrorFormatting<'a>,
    ) -> impl Future<Output = Result<DrainTotals, ExecutionRunError>> + 'a {
        let Self {
            executed,
            retention,
            retainer,
            total_rows,
            total_batches,
            batches,
            run_id,
            lifecycle,
            ..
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
                let row_retainer = retainer
                    .as_mut()
                    .ok_or_else(|| lifecycle_error("This Run has no row retainer"))?;
                let execution_scope =
                    BoundaryScope::new(boundaries, ExecutionTimingStage::Execution);
                let execution_started = observer.map(|_| Instant::now());
                guard.lifecycle.started = true;
                let mut stream = match executed.execute(task_context) {
                    Ok(stream) => stream,
                    Err(error) => {
                        guard.stop();
                        observe_timing(
                            observer,
                            ExecutionTimingStage::Execution,
                            execution_started,
                        );
                        return Err(ExecutionRunError::format_datafusion(
                            error,
                            "Query execution could not start",
                            error_formatting,
                        ));
                    }
                };
                let drained = async {
                    // Drain every produced batch; only retained rows stop at a bound.
                    while let Some(batch) = stream.next().await {
                        let batch = batch.map_err(|error| {
                            ExecutionRunError::format_datafusion(
                                error,
                                "Query execution failed",
                                error_formatting,
                            )
                        })?;
                        let sequence = *total_batches;
                        *total_rows = total_rows.saturating_add(batch.num_rows() as u64);
                        *total_batches += 1;
                        if batches.len() < retention.batch_summaries {
                            batches.push(batch_summary(run_id, sequence, &batch));
                        }
                        row_retainer.offer(&batch)?;
                    }
                    Ok::<_, ExecutionRunError>(())
                }
                .await;
                guard.stop();
                observe_timing(observer, ExecutionTimingStage::Execution, execution_started);
                execution_scope.finish(drained.is_ok());
                drop(stream);
                drained.map(|()| DrainTotals {
                    total_rows: *total_rows,
                    total_batches: *total_batches,
                })
            }
            .await;
            guard.finish(if result.is_ok() {
                ExecutionRunStage::Succeeded
            } else {
                ExecutionRunStage::Failed
            });
            result
        }
    }

    /// Draw the Executed phase from the exact executed root, once, and, when
    /// the Run Input collects runtime metrics, take the inventory of its
    /// metric handles. The phase's Raw text states the engine's runtime
    /// metrics when they were collected; its operator graph carries none,
    /// and each node names the operator instance it draws. Call it while
    /// this owner still holds the plan and after the producers' runtime has
    /// stopped (or its bound passed), so membership is final (ADR-0180
    /// decision 10). A panic in an operator's metrics or display never fails
    /// the Run: the phase is drawn without runtime metrics and the capture is
    /// not kept (decision 11).
    pub fn capture_executed(&self, request: ExecutedCaptureRequest<'_>) -> ExecutedCapture {
        let collect =
            request.runtime_metrics == RuntimeMetricsCapture::Collect && self.lifecycle.started;
        let stop = request.stop;
        let inventory = collect.then(|| {
            run_evidence::inventory_runtime_evidence(&self.executed, request.budget_bytes, || {
                stop()
            })
        });
        let links = inventory
            .as_ref()
            .and_then(|inventory| inventory.as_ref().ok());
        let root = self.executed.root();
        let phase = PlanPhase {
            native_id: "physical.executed",
            native_name: "Executed Physical Plan",
            order: 3,
            family: PlanPhaseFamily::Runtime,
        };
        let drawn = catch_unwind(AssertUnwindSafe(|| {
            physical_artifact(
                &self.run_id,
                phase.clone(),
                root,
                collect,
                self.limits,
                links,
            )
        }));
        let (artifact, instances, inventory) = match drawn {
            Ok((artifact, instances)) => (artifact, instances, inventory),
            Err(_) => {
                let (artifact, _) = match catch_unwind(AssertUnwindSafe(|| {
                    physical_artifact(&self.run_id, phase, root, false, self.limits, None)
                })) {
                    Ok(drawn) => drawn,
                    // The same operators already drew the Planned phase; an
                    // operator that cannot display itself at all is a defect.
                    Err(panic) => std::panic::resume_unwind(panic),
                };
                let failed = collect.then(|| Err(run_evidence::FreezeFailure::panicked()));
                (artifact, Vec::new(), failed)
            }
        };
        let spill = (collect && request.spill).then(|| spill_observation(root));
        ExecutedCapture {
            artifact,
            spill,
            pending: PendingFreeze {
                inventory,
                instances,
            },
        }
    }

    /// Release this owner — the exact executed root and every operator it
    /// holds — and return what the attempt produced: the four plan phases,
    /// with the Results of a succeeded attempt.
    pub fn into_output(
        mut self,
        executed: PlanArtifact,
        spill: Option<SpillObservation>,
    ) -> Result<RunOutput, ExecutionRunError> {
        let mut phases = std::mem::take(&mut self.artifacts);
        phases.push(executed);
        let warnings = if phases.iter().any(|artifact| !artifact.warnings.is_empty()) {
            vec![PLAN_INCOMPLETE_WARNING.to_owned()]
        } else {
            Vec::new()
        };
        let plan_evidence = PlanEvidence {
            schema_version: 1,
            producer: PlanProducer {
                namespace: "datafusion",
                engine_version: datafusion::DATAFUSION_VERSION,
            },
            limits: self.limits,
            artifacts: phases,
            warnings,
        };
        let succeeded = self.lifecycle.stage == ExecutionRunStage::Succeeded;
        let Self {
            executed: root,
            columns,
            retainer,
            total_rows,
            total_batches,
            batches,
            ..
        } = self;
        drop(root);
        if !succeeded {
            return Ok(RunOutput::Ended(plan_evidence));
        }
        let retained = retainer
            .ok_or_else(|| lifecycle_error("This Run's row retainer was already consumed"))?
            .finish();
        Ok(RunOutput::Succeeded(ExecutionRunOutput {
            spill,
            plan_evidence,
            columns,
            total_rows,
            total_batches,
            batches,
            retained,
        }))
    }
}

/// The plan evidence's one warning of its own, stated when any phase is
/// incomplete; a Run Evidence segment's head restates it.
pub const PLAN_INCOMPLETE_WARNING: &str =
    "One or more plan artifacts are incomplete; inspect artifact and projection warnings.";

/// Totals over every row and batch one drain produced.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DrainTotals {
    pub total_rows: u64,
    pub total_batches: usize,
}

/// What [`PlannedRun::capture_executed`] needs from its caller.
pub struct ExecutedCaptureRequest<'a> {
    pub runtime_metrics: RuntimeMetricsCapture,
    /// The Run's budget for operator, observation and summary records.
    pub budget_bytes: u64,
    /// Stops the capture: the reader's cancel of a succeeded Run, or the
    /// end of an ended Run's capture time.
    pub stop: &'a dyn Fn() -> bool,
    /// Also read the spill totals for Worker diagnostics.
    pub spill: bool,
}

/// The Executed phase, drawn once while the plan was alive, and the metric
/// handles to freeze once it is released.
pub struct ExecutedCapture {
    /// The Executed phase of the Run Evidence segment: Raw text with the
    /// collected runtime metrics, and an operator graph without metrics
    /// whose nodes name their operator instances
    /// ([`crate::segment_plan::run_plan_phases`]).
    pub artifact: PlanArtifact,
    pub spill: Option<SpillObservation>,
    pub pending: PendingFreeze,
}

/// Metric handles whose values are read only after the plan, its context
/// and its providers are released (ADR-0180 decision 12).
pub struct PendingFreeze {
    inventory: Option<Result<run_evidence::RuntimeEvidenceInventory, run_evidence::FreezeFailure>>,
    instances: Vec<Option<u32>>,
}

impl PendingFreeze {
    /// Freeze the values and classify the capture. `stop` is checked
    /// throughout, as for the inventory.
    pub fn finish(
        self,
        end: RunEnd,
        quiescence: Quiescence,
        budget_bytes: u64,
        stop: &dyn Fn() -> bool,
    ) -> TerminalCapture {
        let frozen = self
            .inventory
            .map(|inventory| inventory.and_then(|inventory| inventory.freeze(budget_bytes, stop)));
        TerminalCapture::classify(end, quiescence, budget_bytes, frozen, self.instances)
    }
}

/// What one attempt produced once its owner is released.
pub enum RunOutput {
    /// The Results of a succeeded attempt and its four plan phases.
    Succeeded(ExecutionRunOutput),
    /// A failed, canceled or interrupted attempt: its plan phases only.
    Ended(PlanEvidence),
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
    /// The root stream ended, failed or is being dropped.
    fn stop(&mut self) {
        if self.lifecycle.stopped_at.is_none() {
            self.lifecycle.stopped_at = Some(Instant::now());
        }
    }
}
impl Drop for DrainGuard<'_> {
    fn drop(&mut self) {
        if self.lifecycle.stage == ExecutionRunStage::Draining {
            self.lifecycle.stage = ExecutionRunStage::Interrupted;
            if self.lifecycle.started {
                self.stop();
            }
        }
    }
}
