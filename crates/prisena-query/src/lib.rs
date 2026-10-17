//! DataFusion execution-run kernel.
//!
//! This module owns the ordering-sensitive path from typed logical plans to a
//! single physical-plan `Arc`, complete stream drainage, and terminal metrics.
//! Plan text is retained as authoritative native evidence. The operator graph
//! is a bounded, versioned projection built directly from DataFusion objects;
//! it is never reconstructed by parsing display text. Result rows are retained
//! as bounded Arrow record batches ([`retention`]); nothing here renders a
//! value as text.

mod retention;
/// Exact execution-root ownership and additive complete runtime freezing.
/// The Worker still uses its V2 bounded capture until segmented delivery lands.
pub mod run_evidence;
#[cfg(test)]
mod run_evidence_tests;

use std::collections::{BTreeMap, BTreeSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::time::{Duration, Instant};

use datafusion::arrow::array::Array;
use datafusion::common::{
    DFSchema,
    tree_node::{Transformed, TreeNode, TreeNodeRecursion},
};
use datafusion::dataframe::DataFrame;
use datafusion::logical_expr::LogicalPlan;
use datafusion::physical_plan::coop::CooperativeExec;
use datafusion::physical_plan::joins::CrossJoinExec;
use datafusion::physical_plan::metrics::MetricValue;
use datafusion::physical_plan::{ExecutionPlan, ExecutionPlanProperties, displayable};
use datafusion::prelude::SessionContext;
use futures::StreamExt;

pub use prisena_model::query_result::{
    ArrowBatchSummary, NativePlanEvidence, PlanArtifact, PlanEvidence, PlanEvidenceLimits,
    PlanPhase, ResultColumn,
};
use prisena_model::query_result::{
    ArtifactAvailability, ExecutionBinding, OPERATOR_GRAPH_SCHEMA, PLAN_TEXT_MEDIA_TYPE,
    PlanCompleteness, PlanEdgeKind, PlanMetricAggregation, PlanMetricLabel, PlanMetricMode,
    PlanMetricScope, PlanMetricUnit, PlanNodeAttribute, PlanNodeShortfall, PlanNodeShortfallKind,
    PlanPhaseFamily, PlanProducer, PlanProjection, PlanProjectionEdge, PlanProjectionNode,
    PlanProjectionSchema, RunMetric, RuntimeMetricsCapture,
};
use prisena_model::{CommandResult, DataTypeFamily, fnv1a};

pub use retention::{
    RetainedRows, RowRetainer, TabularRetention, empty_ipc_stream, encode_ipc_stream,
};

// These are the hard maxima admitted by ADR-0142's validated Worker Job
// settings, stated once with the result header they bound. Individual Jobs
// normally retain the smaller configured values.
const MAX_RETAINED_ROWS: usize = prisena_model::query_result::MAX_RETAINED_ROWS as usize;
const MAX_BATCH_SUMMARIES: usize = prisena_model::query_result::MAX_BATCH_SUMMARIES;
const MAX_CELL_CHARS: usize = prisena_model::query_result::MAX_CELL_CHARACTERS as usize;
/// The contract ceiling of one private result (64 MiB); a Job's frozen
/// `resultPayloadMib` is normally smaller.
const MAX_RESULT_BYTES: u64 = prisena_model::query_result::MAX_RESULT_PAYLOAD_BYTES;

/// One terminal execution: plan evidence, totals over every produced row and
/// batch, and the bounded retained rows.
pub struct ExecutionRunOutput {
    pub spill: Option<SpillObservation>,
    pub plan_evidence: PlanEvidence,
    pub columns: Vec<ResultColumn>,
    pub total_rows: u64,
    pub total_batches: usize,
    pub batches: Vec<ArrowBatchSummary>,
    pub retained: RetainedRows,
}

impl ExecutionRunOutput {
    pub fn retained_plan_artifacts(&self) -> usize {
        self.plan_evidence.artifacts.len()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ExecutionRetentionLimits {
    pub rows: usize,
    pub batch_summaries: usize,
    pub cell_characters: usize,
    /// Encoded Arrow IPC stream bytes the retained rows may occupy.
    pub result_bytes: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExecutionCooperation {
    EngineDefault,
    CrossJoins,
}

/// Closed, shell-free observations of the execution kernel. These durations
/// carry no plan, SQL, values or error text and do not change execution.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExecutionTimingStage {
    /// The sole `create_physical_plan` call, excluding retained logical
    /// snapshots and the cooperative execution wrapper.
    Planning,
    /// Stream startup and complete drainage, including bounded retention.
    Execution,
    /// Exact executed-plan terminal metrics and evidence collection,
    /// including bounded plan formatting and operator projection.
    Metrics,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct SpillObservation {
    pub count: u64,
    pub bytes: u64,
    pub rows: u64,
    pub complete: bool,
}
#[derive(Clone, Copy, Debug)]
pub enum ExecutionBoundary {
    Enabled,
    Begin(ExecutionTimingStage),
    End(ExecutionTimingStage, bool),
}
/// Only Enabled reads the boolean result; Begin/End return values are ignored.
/// Each invocation is panic-isolated and never changes Query output.
pub type ExecutionBoundaryObserver<'a> = dyn Fn(ExecutionBoundary) -> bool + Send + Sync + 'a;
struct BoundaryScope<'a> {
    observer: Option<&'a ExecutionBoundaryObserver<'a>>,
    stage: ExecutionTimingStage,
    complete: bool,
}
impl<'a> BoundaryScope<'a> {
    fn new(
        observer: Option<&'a ExecutionBoundaryObserver<'a>>,
        stage: ExecutionTimingStage,
    ) -> Self {
        if let Some(o) = observer {
            let _ = catch_unwind(AssertUnwindSafe(|| o(ExecutionBoundary::Begin(stage))));
        }
        Self {
            observer,
            stage,
            complete: false,
        }
    }
    fn finish(mut self, complete: bool) {
        self.complete = complete;
    }
}
impl Drop for BoundaryScope<'_> {
    fn drop(&mut self) {
        if let Some(o) = self.observer {
            let _ = catch_unwind(AssertUnwindSafe(|| {
                o(ExecutionBoundary::End(self.stage, self.complete))
            }));
        }
    }
}
/// The exact executed physical Arc only. Shared nodes are counted once;
/// bounded traversal or arithmetic overflow marks incomplete, never exact.
fn spill_observation(physical: &Arc<dyn ExecutionPlan>) -> SpillObservation {
    catch_unwind(AssertUnwindSafe(|| collect_spill_observation(physical))).unwrap_or_default()
}
fn collect_spill_observation(physical: &Arc<dyn ExecutionPlan>) -> SpillObservation {
    let mut seen = BTreeSet::new();
    let mut stack = vec![physical.clone()];
    let mut output = SpillObservation {
        complete: true,
        ..Default::default()
    };
    let mut metrics_seen = 0usize;
    while let Some(plan) = stack.pop() {
        if !seen.insert(Arc::as_ptr(&plan) as *const () as usize) {
            continue;
        }
        if seen.len() > 4096 {
            output.complete = false;
            break;
        }
        if let Some(metrics) = plan.metrics() {
            for metric in metrics.iter() {
                metrics_seen += 1;
                if metrics_seen > 65_536 {
                    output.complete = false;
                    return output;
                }
                let (slot, n) = match metric.value() {
                    MetricValue::SpillCount(n) => (&mut output.count, n.value() as u64),
                    MetricValue::SpilledBytes(n) => (&mut output.bytes, n.value() as u64),
                    MetricValue::SpilledRows(n) => (&mut output.rows, n.value() as u64),
                    _ => continue,
                };
                if let Some(total) = slot.checked_add(n) {
                    *slot = total
                } else {
                    output.complete = false;
                    return output;
                }
            }
        }
        let children = plan.children();
        if stack.len() + children.len() > 4096 {
            output.complete = false;
            break;
        }
        stack.extend(children.into_iter().cloned());
    }
    output
}

/// An optional observer runs only at stage boundaries, never for each row or
/// batch. A diagnostic panic is isolated from the query's result.
pub type ExecutionTimingObserver<'a> = dyn Fn(ExecutionTimingStage, Duration) + Send + Sync + 'a;

fn observe_timing(
    observer: Option<&ExecutionTimingObserver<'_>>,
    stage: ExecutionTimingStage,
    started: Option<Instant>,
) {
    if let (Some(observer), Some(started)) = (observer, started) {
        let elapsed = started.elapsed();
        let _ = catch_unwind(AssertUnwindSafe(|| observer(stage, elapsed)));
    }
}

impl ExecutionRetentionLimits {
    pub const fn managed_defaults(rows: usize) -> Self {
        Self {
            rows,
            batch_summaries: MAX_BATCH_SUMMARIES,
            cell_characters: MAX_CELL_CHARS,
            result_bytes: MAX_RESULT_BYTES,
        }
    }

    fn bounded(self) -> Self {
        Self {
            rows: self.rows.min(MAX_RETAINED_ROWS),
            batch_summaries: self.batch_summaries.min(MAX_BATCH_SUMMARIES),
            cell_characters: self.cell_characters.clamp(1, MAX_CELL_CHARS),
            result_bytes: self.result_bytes.min(MAX_RESULT_BYTES),
        }
    }
}

struct ProjectionBuild {
    nodes: Vec<PlanProjectionNode>,
    edges: Vec<PlanProjectionEdge>,
    roots: Vec<String>,
    warnings: BTreeMap<String, usize>,
    truncated: bool,
}

impl ProjectionBuild {
    fn new() -> Self {
        Self {
            nodes: Vec::new(),
            edges: Vec::new(),
            roots: Vec::new(),
            warnings: BTreeMap::new(),
            truncated: false,
        }
    }

    fn warn(&mut self, warning: String, limits: PlanEvidenceLimits) -> Option<usize> {
        self.truncated = true;
        if let Some(index) = self.warnings.get(&warning) {
            return Some(*index);
        }
        if self.warnings.len() < limits.max_warnings_per_scope {
            let index = self.warnings.len();
            self.warnings.insert(warning, index);
            Some(index)
        } else {
            None
        }
    }

    fn finish(mut self, artifact_id: &str) -> PlanProjection {
        // Keep the existing alphabetical warning order, while resolving the
        // bounded insertion handles recorded by each operator.
        let mut indices = vec![0; self.warnings.len()];
        for (sorted, original) in self.warnings.values().enumerate() {
            indices[*original] = sorted;
        }
        for node in &mut self.nodes {
            node.shortfalls.sort_by_key(|shortfall| shortfall.kind);
            for shortfall in &mut node.shortfalls {
                for index in &mut shortfall.warning_indices {
                    *index = indices[*index];
                }
                shortfall.warning_indices.sort_unstable();
            }
        }
        PlanProjection {
            schema: PlanProjectionSchema {
                name: OPERATOR_GRAPH_SCHEMA,
                version: 1,
            },
            derived_from: artifact_id.to_string(),
            completeness: if self.truncated {
                PlanCompleteness::Truncated
            } else {
                PlanCompleteness::Complete
            },
            roots: self.roots,
            nodes: self.nodes,
            edges: self.edges,
            warnings: self.warnings.into_keys().collect(),
        }
    }

    fn omitted_node(&mut self, parent: Option<&str>, warning: Option<usize>, limit: usize) {
        let Some(node) = self
            .nodes
            .iter_mut()
            .find(|node| Some(node.id.as_str()) == parent)
        else {
            return;
        };
        if let Some(shortfall) = node
            .shortfalls
            .iter_mut()
            .find(|s| s.kind == PlanNodeShortfallKind::Nodes)
        {
            shortfall.omitted += 1;
        } else {
            node.shortfalls.push(PlanNodeShortfall {
                kind: PlanNodeShortfallKind::Nodes,
                limit,
                omitted: 1,
                at_least: true,
                warning_indices: warning.into_iter().collect(),
            });
        }
    }
}

pub async fn execute_datafusion_run(
    context: &SessionContext,
    dataframe: DataFrame,
    run_id: &str,
    preview_rows: usize,
) -> CommandResult<ExecutionRunOutput> {
    execute_datafusion_run_with_limits(
        context,
        dataframe,
        run_id,
        ExecutionRetentionLimits::managed_defaults(preview_rows),
    )
    .await
}

pub async fn execute_datafusion_run_with_limits(
    context: &SessionContext,
    dataframe: DataFrame,
    run_id: &str,
    retention: ExecutionRetentionLimits,
) -> CommandResult<ExecutionRunOutput> {
    execute_datafusion_run_with_limits_and_cooperation(
        context,
        dataframe,
        run_id,
        retention,
        ExecutionCooperation::EngineDefault,
    )
    .await
}

/// The execution category survives the leaf boundary; display text is never
/// parsed to decide whether resource exhaustion caused the final failure.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExecutionRunError {
    pub resources_exhausted: bool,
    detail: String,
}

impl ExecutionRunError {
    fn datafusion(error: datafusion::error::DataFusionError, stage: &str) -> Self {
        Self {
            resources_exhausted: matches!(
                error.find_root(),
                datafusion::error::DataFusionError::ResourcesExhausted(_)
            ),
            detail: format!("{stage}: {error}"),
        }
    }
}
impl From<String> for ExecutionRunError {
    fn from(detail: String) -> Self {
        Self {
            resources_exhausted: false,
            detail,
        }
    }
}
impl std::fmt::Display for ExecutionRunError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.detail)
    }
}

/// Parquet can force a yield at CrossJoin output boundaries for exact Job cancellation.
/// The wrapper is itself a DataFusion physical operator and remains in plan evidence.
pub async fn execute_datafusion_run_with_limits_and_cooperation(
    context: &SessionContext,
    dataframe: DataFrame,
    run_id: &str,
    retention: ExecutionRetentionLimits,
    cooperation: ExecutionCooperation,
) -> CommandResult<ExecutionRunOutput> {
    execute_datafusion_run_with_limits_and_cooperation_typed(
        context,
        dataframe,
        run_id,
        retention,
        cooperation,
    )
    .await
    .map_err(|error| error.to_string())
}

pub async fn execute_datafusion_run_with_limits_and_cooperation_typed(
    context: &SessionContext,
    dataframe: DataFrame,
    run_id: &str,
    retention: ExecutionRetentionLimits,
    cooperation: ExecutionCooperation,
) -> Result<ExecutionRunOutput, ExecutionRunError> {
    execute_datafusion_run_with_limits_and_cooperation_observed(
        context,
        dataframe,
        run_id,
        retention,
        cooperation,
        None,
    )
    .await
}

/// The typed executor with optional boundary timing. A failed stage reports
/// only its observed duration; later stages are absent. Dropped futures do
/// not invent a completed stage. With no observer, no diagnostic clock reads
/// or callback allocations are performed.
pub async fn execute_datafusion_run_with_limits_and_cooperation_observed(
    context: &SessionContext,
    dataframe: DataFrame,
    run_id: &str,
    retention: ExecutionRetentionLimits,
    cooperation: ExecutionCooperation,
    observer: Option<&ExecutionTimingObserver<'_>>,
) -> Result<ExecutionRunOutput, ExecutionRunError> {
    execute_datafusion_run_with_diagnostics(
        context,
        dataframe,
        run_id,
        retention,
        cooperation,
        RuntimeMetricsCapture::Collect,
        observer,
        None,
    )
    .await
}

/// With `runtime_metrics` off, nothing here traverses, freezes or formats the
/// executed plan's runtime metrics: the Executed phase is drawn and displayed
/// without them, and no spill observation reads them (ADR-0180 decision 9).
#[allow(clippy::too_many_arguments)]
pub async fn execute_datafusion_run_with_diagnostics(
    context: &SessionContext,
    dataframe: DataFrame,
    run_id: &str,
    retention: ExecutionRetentionLimits,
    cooperation: ExecutionCooperation,
    runtime_metrics: RuntimeMetricsCapture,
    observer: Option<&ExecutionTimingObserver<'_>>,
    boundaries: Option<&ExecutionBoundaryObserver<'_>>,
) -> Result<ExecutionRunOutput, ExecutionRunError> {
    let collect_metrics = runtime_metrics == RuntimeMetricsCapture::Collect;
    let retention = retention.bounded();
    let limits = PlanEvidenceLimits::PRODUCTION;
    let unoptimized = dataframe.logical_plan().clone();
    let optimized = dataframe
        .clone()
        .into_optimized_plan()
        .map_err(|error| ExecutionRunError::datafusion(error, "Logical optimization failed"))?;

    // This is the sole physical-plan construction. The same Arc is
    // displayed, drained, and inspected for terminal metrics.
    let planning_scope = BoundaryScope::new(boundaries, ExecutionTimingStage::Planning);
    let planning_started = observer.map(|_| Instant::now());
    let planned = dataframe
        .create_physical_plan()
        .await
        .map_err(|error| ExecutionRunError::datafusion(error, "Physical planning failed"));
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
            })?
            .data
    } else {
        physical
    };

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
    let executed = run_evidence::ExecutedPlan::new(Arc::clone(&physical));
    let columns = output_schema
        .fields()
        .iter()
        .map(|field| ResultColumn {
            name: field.name().clone(),
            data_type: field.data_type().to_string(),
            type_family: DataTypeFamily::of_arrow(field.data_type()),
        })
        .collect();

    let mut retainer = RowRetainer::new(
        Arc::clone(&output_schema),
        TabularRetention {
            rows: retention.rows,
            cell_characters: retention.cell_characters,
            bytes: retention.result_bytes,
        },
    )?;
    let mut total_rows = 0_u64;
    let mut total_batches = 0_usize;
    let mut batches = Vec::new();

    let execution_scope = BoundaryScope::new(boundaries, ExecutionTimingStage::Execution);
    let execution_started = observer.map(|_| Instant::now());
    let mut stream = match executed.execute(context.task_ctx()) {
        Ok(stream) => stream,
        Err(error) => {
            observe_timing(observer, ExecutionTimingStage::Execution, execution_started);
            return Err(ExecutionRunError::datafusion(
                error,
                "Query execution could not start",
            ));
        }
    };
    let drained = async {
        // Every batch is drained so totals and terminal metrics describe the
        // complete execution; retention stops at its first reached bound.
        while let Some(batch) = stream.next().await {
            let batch = batch
                .map_err(|error| ExecutionRunError::datafusion(error, "Query execution failed"))?;
            let sequence = total_batches;
            total_rows = total_rows.saturating_add(batch.num_rows() as u64);
            total_batches += 1;

            if batches.len() < retention.batch_summaries {
                batches.push(batch_summary(run_id, sequence, &batch));
            }
            retainer.offer(&batch)?;
        }
        Ok::<_, ExecutionRunError>(())
    }
    .await;
    observe_timing(observer, ExecutionTimingStage::Execution, execution_started);
    execution_scope.finish(drained.is_ok());
    drop(stream);
    drained?;

    // The legacy bounded capture reads the actual executed root, including
    // its implicit multi-partition wrapper. A full terminal barrier and the
    // new complete-evidence delivery are separate, pending changes.
    let metrics_scope = BoundaryScope::new(boundaries, ExecutionTimingStage::Metrics);
    let metrics_started = observer.map(|_| Instant::now());
    let executed_artifact = physical_artifact(
        run_id,
        PlanPhase {
            native_id: "physical.executed",
            native_name: "Executed Physical Plan",
            order: 3,
            family: PlanPhaseFamily::Runtime,
        },
        executed.root(),
        collect_metrics,
        limits,
    );
    let spill = boundaries
        .filter(|_| collect_metrics)
        .filter(|o| {
            catch_unwind(AssertUnwindSafe(|| o(ExecutionBoundary::Enabled))).unwrap_or(false)
        })
        .map(|_| spill_observation(executed.root()));
    observe_timing(observer, ExecutionTimingStage::Metrics, metrics_started);
    metrics_scope.finish(true);

    let artifacts = vec![
        unoptimized_artifact,
        optimized_artifact,
        planned_artifact,
        executed_artifact,
    ];
    let warnings = if artifacts
        .iter()
        .any(|artifact| !artifact.warnings.is_empty())
    {
        vec![
            "One or more plan artifacts are incomplete; inspect artifact and projection warnings."
                .to_string(),
        ]
    } else {
        Vec::new()
    };

    Ok(ExecutionRunOutput {
        spill,
        plan_evidence: PlanEvidence {
            schema_version: 1,
            producer: PlanProducer {
                namespace: "datafusion",
                engine_version: datafusion::DATAFUSION_VERSION,
            },
            limits,
            artifacts,
            warnings,
        },
        columns,
        total_rows,
        total_batches,
        batches,
        retained: retainer.finish(),
    })
}

fn logical_artifact(
    run_id: &str,
    phase: PlanPhase,
    plan: &LogicalPlan,
    limits: PlanEvidenceLimits,
) -> PlanArtifact {
    let artifact_id = artifact_id(run_id, phase.native_id);
    let (raw, raw_warning) = capture_native_text(
        plan.display_indent_schema().to_string(),
        limits.max_raw_bytes,
    );
    let projection = project_logical(&artifact_id, plan, limits);
    finish_artifact(
        artifact_id,
        phase,
        ExecutionBinding::PlanOnly,
        raw,
        raw_warning,
        projection,
        limits,
    )
}

fn physical_artifact(
    run_id: &str,
    phase: PlanPhase,
    plan: &Arc<dyn ExecutionPlan>,
    include_metrics: bool,
    limits: PlanEvidenceLimits,
) -> PlanArtifact {
    let artifact_id = artifact_id(run_id, phase.native_id);
    let raw_text = if include_metrics {
        datafusion::physical_plan::display::DisplayableExecutionPlan::with_full_metrics(
            plan.as_ref(),
        )
        .set_show_schema(true)
        .indent(true)
        .to_string()
    } else {
        displayable(plan.as_ref())
            .set_show_schema(true)
            .indent(true)
            .to_string()
    };
    let (raw, raw_warning) = capture_native_text(raw_text, limits.max_raw_bytes);
    let projection = project_physical(&artifact_id, plan, include_metrics, limits);
    finish_artifact(
        artifact_id,
        phase,
        ExecutionBinding::SameExecutionInstance,
        raw,
        raw_warning,
        projection,
        limits,
    )
}

fn finish_artifact(
    artifact_id: String,
    phase: PlanPhase,
    execution_binding: ExecutionBinding,
    raw: NativePlanEvidence,
    raw_warning: Option<String>,
    projection: PlanProjection,
    limits: PlanEvidenceLimits,
) -> PlanArtifact {
    let mut warnings = BTreeSet::new();
    if let Some(warning) = raw_warning {
        warnings.insert(warning);
    }
    for warning in &projection.warnings {
        if warnings.len() >= limits.max_warnings_per_scope {
            break;
        }
        warnings.insert(warning.clone());
    }
    PlanArtifact {
        artifact_id,
        phase,
        execution_binding,
        availability: ArtifactAvailability::Available,
        raw,
        projections: vec![projection],
        warnings: warnings.into_iter().collect(),
    }
}

fn artifact_id(run_id: &str, native_phase: &str) -> String {
    format!("{run_id}/plan/{native_phase}")
}

fn capture_native_text(text: String, max_bytes: usize) -> (NativePlanEvidence, Option<String>) {
    let original_bytes = text.len();
    let (text, truncated) = truncate_utf8_bytes(text, max_bytes);
    let captured_bytes = text.len();
    let completeness = if truncated {
        PlanCompleteness::Truncated
    } else {
        PlanCompleteness::Complete
    };
    let warning = truncated.then(|| {
        format!(
            "Authoritative native plan text was truncated from {original_bytes} to {captured_bytes} UTF-8 bytes for transport."
        )
    });
    (
        NativePlanEvidence {
            media_type: PLAN_TEXT_MEDIA_TYPE,
            text,
            authoritative: true,
            completeness,
            original_bytes,
            captured_bytes,
        },
        warning,
    )
}

fn project_logical(
    artifact_id: &str,
    plan: &LogicalPlan,
    limits: PlanEvidenceLimits,
) -> PlanProjection {
    let mut build = ProjectionBuild::new();
    let mut stack = vec![(plan, None::<String>)];

    while let Some((node, parent)) = stack.pop() {
        if build.nodes.len() >= limits.max_nodes {
            let warning = build.warn(
                format!(
                    "Operator projection was truncated at {} nodes.",
                    limits.max_nodes
                ),
                limits,
            );
            build.omitted_node(parent.as_deref(), warning, limits.max_nodes);
            // Inspect at most max_nodes pending roots, including the popped
            // root; unseen descendants and the rest of a wide frontier remain
            // unknown. This is a lower bound, never an unbounded second walk.
            for (_, parent) in stack.iter().take(limits.max_nodes.saturating_sub(1)) {
                build.omitted_node(parent.as_deref(), warning, limits.max_nodes);
            }
            break;
        }

        let id = format!("{artifact_id}/node/{}", build.nodes.len());
        if parent.is_none() {
            build.roots.push(id.clone());
        }
        let mut capture = NodeCapture::new(&mut build, limits);
        capture.edge(parent, &id);

        let native_kind = capture.text(
            logical_kind(node),
            limits.max_node_kind_bytes,
            "Logical operator kind",
            PlanNodeShortfallKind::NodeKindBytes,
        );
        let native_label = capture.text(
            node.display().to_string(),
            limits.max_node_label_bytes,
            "Logical operator label",
            PlanNodeShortfallKind::NodeLabelBytes,
        );
        capture.embedded_subqueries(node);
        let attributes = capture.logical_attributes(node);
        let shortfalls = capture.finish();
        build.nodes.push(PlanProjectionNode {
            id: id.clone(),
            native_kind,
            native_label,
            attributes,
            metrics: Vec::new(),
            shortfalls,
        });

        let children = node.inputs();
        for child in children.into_iter().rev() {
            stack.push((child, Some(id.clone())));
        }
    }

    build.finish(artifact_id)
}

fn project_physical(
    artifact_id: &str,
    plan: &Arc<dyn ExecutionPlan>,
    include_metrics: bool,
    limits: PlanEvidenceLimits,
) -> PlanProjection {
    let mut build = ProjectionBuild::new();
    let mut stack = vec![(Arc::clone(plan), None::<String>)];

    while let Some((node, parent)) = stack.pop() {
        if build.nodes.len() >= limits.max_nodes {
            let warning = build.warn(
                format!(
                    "Operator projection was truncated at {} nodes.",
                    limits.max_nodes
                ),
                limits,
            );
            build.omitted_node(parent.as_deref(), warning, limits.max_nodes);
            // Inspect at most max_nodes pending roots, including the popped
            // root; unseen descendants and the rest of a wide frontier remain
            // unknown. This is a lower bound, never an unbounded second walk.
            for (_, parent) in stack.iter().take(limits.max_nodes.saturating_sub(1)) {
                build.omitted_node(parent.as_deref(), warning, limits.max_nodes);
            }
            break;
        }

        let id = format!("{artifact_id}/node/{}", build.nodes.len());
        if parent.is_none() {
            build.roots.push(id.clone());
        }
        let mut capture = NodeCapture::new(&mut build, limits);
        capture.edge(parent, &id);

        let native_kind = capture.text(
            node.name().to_string(),
            limits.max_node_kind_bytes,
            "Physical operator kind",
            PlanNodeShortfallKind::NodeKindBytes,
        );
        let native_label = capture.text(
            displayable(node.as_ref()).one_line().to_string(),
            limits.max_node_label_bytes,
            "Physical operator label",
            PlanNodeShortfallKind::NodeLabelBytes,
        );
        let attributes = capture.physical_attributes(node.as_ref());
        let metrics = if include_metrics {
            capture.physical_metrics(node.as_ref())
        } else {
            Vec::new()
        };
        let shortfalls = capture.finish();
        build.nodes.push(PlanProjectionNode {
            id: id.clone(),
            native_kind,
            native_label,
            attributes,
            metrics,
            shortfalls,
        });

        let children = node.children();
        for child in children.into_iter().rev() {
            stack.push((Arc::clone(child), Some(id.clone())));
        }
    }

    build.finish(artifact_id)
}

/// One bounded node capture. Shortfalls have one slot per closed kind and
/// reference only warnings actually retained by the projection.
struct NodeCapture<'a> {
    build: &'a mut ProjectionBuild,
    limits: PlanEvidenceLimits,
    shortfalls: BTreeMap<PlanNodeShortfallKind, PlanNodeShortfall>,
}

impl<'a> NodeCapture<'a> {
    fn new(build: &'a mut ProjectionBuild, limits: PlanEvidenceLimits) -> Self {
        Self {
            build,
            limits,
            shortfalls: BTreeMap::new(),
        }
    }

    fn shortfall(
        &mut self,
        kind: PlanNodeShortfallKind,
        limit: usize,
        omitted: usize,
        warning: String,
    ) {
        let index = self.build.warn(warning, self.limits);
        let fact = self
            .shortfalls
            .entry(kind)
            .or_insert_with(|| PlanNodeShortfall {
                kind,
                limit,
                omitted: 0,
                at_least: false,
                warning_indices: Vec::new(),
            });
        // The source collections/strings exist already; this adds no traversal
        // of omitted metrics, labels or attributes and no new retained values.
        let total = fact.omitted.checked_add(omitted);
        fact.at_least |= total.is_none();
        fact.omitted = total.unwrap_or(usize::MAX);
        if let Some(index) = index
            && !fact.warning_indices.contains(&index)
        {
            fact.warning_indices.push(index);
        }
    }

    fn finish(self) -> Vec<PlanNodeShortfall> {
        self.shortfalls.into_values().collect()
    }

    fn text(
        &mut self,
        value: String,
        max_bytes: usize,
        field: &str,
        kind: PlanNodeShortfallKind,
    ) -> String {
        let original_bytes = value.len();
        let (value, truncated) = truncate_utf8_bytes(value, max_bytes);
        if truncated {
            self.shortfall(
                kind,
                max_bytes,
                original_bytes - value.len(),
                format!(
                    "{field} was truncated from {original_bytes} to {} UTF-8 bytes.",
                    value.len()
                ),
            );
        }
        value
    }

    fn edge(&mut self, parent: Option<String>, node_id: &str) {
        let Some(parent) = parent else { return };
        if self.build.edges.len() >= self.limits.max_edges {
            self.shortfall(
                PlanNodeShortfallKind::Edges,
                self.limits.max_edges,
                1,
                format!(
                    "Operator projection edges were truncated at {} items.",
                    self.limits.max_edges
                ),
            );
            return;
        }
        self.build.edges.push(PlanProjectionEdge {
            source: parent,
            target: node_id.to_string(),
            kind: PlanEdgeKind::Input,
        });
    }

    fn embedded_subqueries(&mut self, plan: &LogicalPlan) {
        let mut omitted_roots = 0_usize;
        let result = plan.apply_subqueries(|_| {
            omitted_roots = omitted_roots.saturating_add(1);
            Ok(TreeNodeRecursion::Continue)
        });
        match result {
            Ok(_) if omitted_roots > 0 => self.shortfall(
                PlanNodeShortfallKind::EmbeddedSubqueries, 0, omitted_roots, format!(
                    "Operator projection omitted {omitted_roots} embedded expression subquery root(s); authoritative native text retains them."
                ),
            ),
            Err(error) => { self.build.warn(format!(
                "Operator projection could not inspect embedded expression subqueries: {error}"
            ), self.limits); }
            Ok(_) => {}
        }
    }

    fn logical_attributes(&mut self, plan: &LogicalPlan) -> Vec<PlanNodeAttribute> {
        let mut attributes = Vec::new();
        self.attribute(
            &mut attributes,
            "inputCount",
            plan.inputs().len().to_string(),
        );
        self.attribute(
            &mut attributes,
            "outputFieldCount",
            plan.schema().fields().len().to_string(),
        );
        self.attribute(
            &mut attributes,
            "outputSchema",
            plan.schema().tree_string().to_string(),
        );
        attributes
    }

    fn physical_attributes(&mut self, plan: &dyn ExecutionPlan) -> Vec<PlanNodeAttribute> {
        let mut attributes = Vec::new();
        self.attribute(
            &mut attributes,
            "inputCount",
            plan.children().len().to_string(),
        );
        self.attribute(
            &mut attributes,
            "outputFieldCount",
            plan.schema().fields().len().to_string(),
        );
        self.attribute(
            &mut attributes,
            "outputPartitions",
            plan.output_partitioning().partition_count().to_string(),
        );
        let schema = plan.schema();
        let schema_text = DFSchema::try_from(schema.clone())
            .map(|schema| schema.tree_string().to_string())
            .unwrap_or_else(|_| format!("{schema:?}"));
        self.attribute(&mut attributes, "outputSchema", schema_text);
        attributes
    }

    fn attribute(&mut self, attributes: &mut Vec<PlanNodeAttribute>, name: &str, value: String) {
        if attributes.len() >= self.limits.max_attributes_per_node {
            self.shortfall(
                PlanNodeShortfallKind::Attributes,
                self.limits.max_attributes_per_node,
                1,
                format!(
                    "Operator attributes were truncated at {} items per node.",
                    self.limits.max_attributes_per_node
                ),
            );
            return;
        }
        let name = self.text(
            name.to_string(),
            self.limits.max_attribute_name_bytes,
            "Operator attribute name",
            PlanNodeShortfallKind::AttributeNameBytes,
        );
        let value = self.text(
            value,
            self.limits.max_attribute_value_bytes,
            "Operator attribute value",
            PlanNodeShortfallKind::AttributeValueBytes,
        );
        attributes.push(PlanNodeAttribute { name, value });
    }

    fn physical_metrics(&mut self, plan: &dyn ExecutionPlan) -> Vec<RunMetric> {
        let Some(metrics) = plan.metrics() else {
            return Vec::new();
        };
        // DataFusion 55 exposes a slice iterator behind `impl Iterator`.
        // Its exact size hint counts omissions without visiting dropped values.
        let (total, upper) = metrics.iter().size_hint();
        let omitted = total.saturating_sub(self.limits.max_metrics_per_node);
        let mut output = Vec::new();
        for metric in metrics.iter().take(self.limits.max_metrics_per_node) {
            let (value, unit) = metric_value(metric.value());
            let name = self.text(
                metric.value().name().to_string(),
                self.limits.max_metric_name_bytes,
                "Metric name",
                PlanNodeShortfallKind::MetricNameBytes,
            );
            let value = self.text(
                value,
                self.limits.max_metric_value_bytes,
                "Metric value",
                PlanNodeShortfallKind::MetricValueBytes,
            );
            let omitted = metric
                .labels()
                .len()
                .saturating_sub(self.limits.max_metric_labels);
            let mut labels = Vec::new();
            for label in metric.labels().iter().take(self.limits.max_metric_labels) {
                labels.push(PlanMetricLabel {
                    name: self.text(
                        label.name().to_string(),
                        self.limits.max_metric_label_name_bytes,
                        "Metric label name",
                        PlanNodeShortfallKind::MetricLabelNameBytes,
                    ),
                    value: self.text(
                        label.value().to_string(),
                        self.limits.max_metric_label_value_bytes,
                        "Metric label value",
                        PlanNodeShortfallKind::MetricLabelValueBytes,
                    ),
                });
            }
            if omitted > 0 {
                self.shortfall(
                    PlanNodeShortfallKind::MetricLabels,
                    self.limits.max_metric_labels,
                    omitted,
                    format!(
                        "Metric labels were truncated at {} items per metric.",
                        self.limits.max_metric_labels
                    ),
                );
            }
            output.push(RunMetric {
                name,
                value,
                unit,
                mode: PlanMetricMode::Actual,
                scope: if metric.partition().is_some() {
                    PlanMetricScope::OperatorPartition
                } else {
                    PlanMetricScope::Operator
                },
                aggregation: PlanMetricAggregation::EngineDefined,
                partition: metric.partition(),
                labels,
            });
        }
        if omitted > 0 {
            self.shortfall(
                PlanNodeShortfallKind::Metrics,
                self.limits.max_metrics_per_node,
                omitted,
                format!(
                    "Operator metrics were truncated at {} items per node.",
                    self.limits.max_metrics_per_node
                ),
            );
            self.shortfalls
                .get_mut(&PlanNodeShortfallKind::Metrics)
                .unwrap()
                .at_least = upper != Some(total);
        }
        output
    }
}

fn metric_value(value: &MetricValue) -> (String, PlanMetricUnit) {
    match value {
        MetricValue::OutputRows(count) => (count.value().to_string(), PlanMetricUnit::Rows),
        MetricValue::ElapsedCompute(time) => {
            (time.value().to_string(), PlanMetricUnit::Nanoseconds)
        }
        MetricValue::SpillCount(count) => (count.value().to_string(), PlanMetricUnit::Count),
        MetricValue::SpilledBytes(bytes) | MetricValue::OutputBytes(bytes) => {
            (bytes.value().to_string(), PlanMetricUnit::Bytes)
        }
        MetricValue::OutputBatches(count) => (count.value().to_string(), PlanMetricUnit::Count),
        MetricValue::SpilledRows(count) => (count.value().to_string(), PlanMetricUnit::Rows),
        MetricValue::CurrentMemoryUsage(gauge) | MetricValue::PeakMemoryUsage { gauge, .. } => {
            (gauge.value().to_string(), PlanMetricUnit::Bytes)
        }
        MetricValue::Count { count, .. } => (count.value().to_string(), PlanMetricUnit::Count),
        MetricValue::Gauge { gauge, .. } => (gauge.value().to_string(), PlanMetricUnit::Native),
        MetricValue::Time { time, .. } => (time.value().to_string(), PlanMetricUnit::Nanoseconds),
        MetricValue::StartTimestamp(timestamp) | MetricValue::EndTimestamp(timestamp) => {
            (timestamp.to_string(), PlanMetricUnit::Timestamp)
        }
        MetricValue::Ratio { ratio_metrics, .. } => (
            format!("{}/{}", ratio_metrics.part(), ratio_metrics.total()),
            PlanMetricUnit::Ratio,
        ),
        MetricValue::PruningMetrics { .. } | MetricValue::Custom { .. } => {
            (value.to_string(), PlanMetricUnit::Native)
        }
    }
}

fn truncate_utf8_bytes(mut value: String, max_bytes: usize) -> (String, bool) {
    if value.len() <= max_bytes {
        return (value, false);
    }
    let mut boundary = max_bytes.min(value.len());
    while boundary > 0 && !value.is_char_boundary(boundary) {
        boundary -= 1;
    }
    value.truncate(boundary);
    (value, true)
}

fn logical_kind(plan: &LogicalPlan) -> String {
    match plan {
        LogicalPlan::Projection(_) => "Projection".to_string(),
        LogicalPlan::Filter(_) => "Filter".to_string(),
        LogicalPlan::Window(_) => "Window".to_string(),
        LogicalPlan::Aggregate(_) => "Aggregate".to_string(),
        LogicalPlan::Sort(_) => "Sort".to_string(),
        LogicalPlan::Join(_) => "Join".to_string(),
        LogicalPlan::Repartition(_) => "Repartition".to_string(),
        LogicalPlan::Union(_) => "Union".to_string(),
        LogicalPlan::TableScan(_) => "TableScan".to_string(),
        LogicalPlan::EmptyRelation(_) => "EmptyRelation".to_string(),
        LogicalPlan::Subquery(_) => "Subquery".to_string(),
        LogicalPlan::SubqueryAlias(_) => "SubqueryAlias".to_string(),
        LogicalPlan::Limit(_) => "Limit".to_string(),
        LogicalPlan::Statement(_) => "Statement".to_string(),
        LogicalPlan::Values(_) => "Values".to_string(),
        LogicalPlan::Explain(_) => "Explain".to_string(),
        LogicalPlan::Analyze(_) => "Analyze".to_string(),
        LogicalPlan::Extension(extension) => extension.node.name().to_string(),
        LogicalPlan::Distinct(_) => "Distinct".to_string(),
        LogicalPlan::Dml(_) => "Dml".to_string(),
        LogicalPlan::Ddl(_) => "Ddl".to_string(),
        LogicalPlan::Copy(_) => "Copy".to_string(),
        LogicalPlan::DescribeTable(_) => "DescribeTable".to_string(),
        LogicalPlan::Unnest(_) => "Unnest".to_string(),
        LogicalPlan::RecursiveQuery(_) => "RecursiveQuery".to_string(),
    }
}

fn batch_summary(
    run_id: &str,
    sequence: usize,
    batch: &datafusion::arrow::record_batch::RecordBatch,
) -> ArrowBatchSummary {
    let schema_signature = batch
        .schema()
        .fields()
        .iter()
        .map(|field| {
            format!(
                "{}:{}:{}",
                field.name(),
                field.data_type(),
                field.is_nullable()
            )
        })
        .collect::<Vec<_>>()
        .join("|");
    let layout = batch
        .columns()
        .iter()
        .map(|array| {
            format!(
                "{}:{}:{}:{}:{}",
                array.data_type(),
                array.len(),
                array.offset(),
                array.null_count(),
                array.get_buffer_memory_size()
            )
        })
        .collect::<Vec<_>>()
        .join("|");

    ArrowBatchSummary {
        id: format!("{run_id}-batch-{sequence}"),
        partition: 0,
        sequence,
        rows: batch.num_rows(),
        columns: batch.num_columns(),
        logical_bytes: batch
            .columns()
            .iter()
            .map(|array| array.get_buffer_memory_size())
            .sum(),
        allocation_bytes: batch.get_array_memory_size(),
        null_count: batch.columns().iter().map(|array| array.null_count()).sum(),
        schema_fingerprint: format!("schema·{:016x}", fnv1a(schema_signature.as_bytes())),
        layout_signature: format!("layout·{:016x}", fnv1a(layout.as_bytes())),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use datafusion::prelude::ParquetReadOptions;

    use super::*;

    #[test]
    fn resource_failure_is_the_final_typed_cause_not_text_or_an_earlier_refusal() {
        use datafusion::error::DataFusionError;
        let exhausted = ExecutionRunError::datafusion(
            DataFusionError::Context(
                "operator".into(),
                Box::new(DataFusionError::ResourcesExhausted("capacity".into())),
            ),
            "execute",
        );
        assert!(exhausted.resources_exhausted);
        let text = ExecutionRunError::from("ResourcesExhausted during an earlier retry".to_owned());
        assert!(!text.resources_exhausted);
        let source = ExecutionRunError::datafusion(
            DataFusionError::IoError(std::io::Error::other("source changed")),
            "execute",
        );
        assert!(!source.resources_exhausted);
    }

    #[test]
    fn peak_memory_metrics_keep_the_engines_byte_unit() {
        use datafusion::physical_plan::metrics::Gauge;

        let gauge = Gauge::new();
        gauge.set(4_096);
        assert_eq!(
            metric_value(&MetricValue::PeakMemoryUsage {
                name: "peak_mem_used".into(),
                gauge: gauge.clone(),
            }),
            ("4096".into(), PlanMetricUnit::Bytes)
        );
        assert_eq!(
            metric_value(&MetricValue::Gauge {
                name: "custom_gauge".into(),
                gauge,
            }),
            ("4096".into(), PlanMetricUnit::Native)
        );
    }

    async fn execute_scalar(sql: &str) -> ExecutionRunOutput {
        let context = SessionContext::new();
        let dataframe = context.sql(sql).await.expect("query should plan");
        execute_datafusion_run(&context, dataframe, "run-test", 20)
            .await
            .expect("query should execute")
    }

    #[tokio::test]
    async fn native_fixture_smoke_captures_plan_results_and_batches() {
        let fixture =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../test-data/prisena-demo.parquet");
        let context = SessionContext::new();
        context
            .register_parquet(
                "data",
                fixture.to_str().expect("fixture path should be UTF-8"),
                ParquetReadOptions::default(),
            )
            .await
            .expect("fixture should register");
        let dataframe = context
            .sql(
                "SELECT pickup_location.borough AS borough, \
                 date_trunc('day', pickup_at) AS pickup_day, \
                 count(*) AS trips, \
                 round(avg(trip_distance), 2) AS avg_distance, \
                 round(approx_percentile_cont(fare_amount, 0.95), 2) AS fare_p95 \
                 FROM data \
                 WHERE pickup_at >= timestamp '2025-01-01' \
                   AND pickup_at < timestamp '2025-02-01' \
                 GROUP BY 1, 2 \
                 ORDER BY trips DESC \
                 LIMIT 10",
            )
            .await
            .expect("fixture smoke query should plan");
        let output = execute_datafusion_run(&context, dataframe, "run-native-smoke", 500)
            .await
            .expect("fixture smoke query should execute");

        assert_eq!(output.plan_evidence.artifacts.len(), 4);
        assert_eq!(
            output
                .plan_evidence
                .artifacts
                .iter()
                .map(|artifact| artifact.phase.native_id)
                .collect::<Vec<_>>(),
            [
                "logical.unoptimized",
                "logical.optimized",
                "physical.planned",
                "physical.executed",
            ]
        );
        assert_eq!(output.columns.len(), 5);
        // Every result column states its family beside its Arrow type label,
        // under the name the frontend resolves the mark from.
        let trips = output
            .columns
            .iter()
            .find(|column| column.name == "trips")
            .expect("the smoke query names its count");
        assert_eq!(trips.type_family, DataTypeFamily::Number);
        let json = serde_json::to_value(trips).expect("result column should serialize");
        assert_eq!(json["type"], trips.data_type);
        assert_eq!(json["typeFamily"], "number");
        assert!(output.total_rows > 0);
        assert!(output.total_batches > 0);
        assert!(output.retained.rows <= 500);
        assert_eq!(output.retained.rows, output.total_rows.min(500));
        assert_eq!(output.retained.schema.fields().len(), 5);
        assert!(output.batches.len() <= MAX_BATCH_SUMMARIES);

        let executed = &output.plan_evidence.artifacts[3];
        assert!(matches!(
            &executed.execution_binding,
            ExecutionBinding::SameExecutionInstance
        ));
        assert_eq!(executed.raw.completeness, PlanCompleteness::Complete);
        assert!(executed.raw.text.contains("output_rows"));
        assert!(
            executed
                .projections
                .iter()
                .flat_map(|projection| projection.nodes.iter())
                .flat_map(|node| node.metrics.iter())
                .any(|metric| metric.name == "output_rows")
        );

        let json = serde_json::to_value(&output.plan_evidence)
            .expect("fixture smoke evidence should serialize");
        assert_eq!(json["artifacts"].as_array().unwrap().len(), 4);
        assert_eq!(json["schemaVersion"], 1);
    }

    #[tokio::test]
    async fn serializes_native_phases_in_engine_order() {
        let output = execute_scalar("SELECT 1 AS value").await;
        let json = serde_json::to_value(&output.plan_evidence).expect("evidence should serialize");
        let artifacts = json["artifacts"]
            .as_array()
            .expect("artifacts should be an array");
        let phases = artifacts
            .iter()
            .map(|artifact| artifact["phase"]["nativeId"].as_str().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(
            phases,
            [
                "logical.unoptimized",
                "logical.optimized",
                "physical.planned",
                "physical.executed"
            ]
        );
        assert_eq!(json["schemaVersion"], 1);
        assert_eq!(json["producer"]["namespace"], "datafusion");
        assert_eq!(artifacts[0]["raw"]["authoritative"], true);
        assert_eq!(
            artifacts[0]["projections"][0]["schema"]["name"],
            "prisena.operator-graph"
        );
        let output_schema = artifacts[0]["projections"][0]["nodes"][0]["attributes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|attribute| attribute["name"] == "outputSchema")
            .and_then(|attribute| attribute["value"].as_str())
            .expect("every projected node should capture an output schema");
        assert!(output_schema.starts_with("root\n"));
        assert!(output_schema.contains("value: int64"));
    }

    #[tokio::test]
    async fn node_ids_are_scoped_to_their_artifact() {
        let output = execute_scalar("SELECT 1 AS value UNION ALL SELECT 2 AS value").await;
        let mut all_ids = BTreeSet::new();
        for artifact in &output.plan_evidence.artifacts {
            let projection = &artifact.projections[0];
            let local_ids = projection
                .nodes
                .iter()
                .map(|node| node.id.as_str())
                .collect::<BTreeSet<_>>();
            assert_eq!(local_ids.len(), projection.nodes.len());
            for node in &projection.nodes {
                assert!(
                    node.id
                        .starts_with(&format!("{}/node/", artifact.artifact_id))
                );
                assert!(all_ids.insert(node.id.clone()));
            }
            for edge in &projection.edges {
                assert!(local_ids.contains(edge.source.as_str()));
                assert!(local_ids.contains(edge.target.as_str()));
            }
        }
    }

    #[tokio::test]
    async fn terminal_metrics_come_from_the_executed_physical_arc() {
        let output = execute_scalar("SELECT * FROM (VALUES (1), (2), (3)) AS t(value)").await;
        assert_eq!(output.total_rows, 3);
        let planned = &output.plan_evidence.artifacts[2].projections[0];
        assert!(planned.nodes.iter().all(|node| node.metrics.is_empty()));

        let executed = &output.plan_evidence.artifacts[3];
        let output_rows = executed.projections[0]
            .nodes
            .iter()
            .flat_map(|node| &node.metrics)
            .filter(|metric| metric.name == "output_rows")
            .map(|metric| metric.value.as_str())
            .collect::<Vec<_>>();
        assert!(output_rows.contains(&"3"));
        assert!(executed.raw.text.contains("output_rows"));
    }

    /// With collection off, the Run keeps its Results, totals and all four
    /// plan phases, and its Executed phase carries no runtime metric.
    #[tokio::test]
    async fn metrics_off_keeps_every_phase_without_runtime_metrics() {
        let context = SessionContext::new();
        let dataframe = context
            .sql("SELECT * FROM (VALUES (1), (2), (3)) AS t(value)")
            .await
            .unwrap();
        let output = execute_datafusion_run_with_diagnostics(
            &context,
            dataframe,
            "run-off",
            ExecutionRetentionLimits::managed_defaults(20),
            ExecutionCooperation::EngineDefault,
            RuntimeMetricsCapture::Off,
            None,
            Some(&|_| true),
        )
        .await
        .unwrap();
        assert_eq!(output.total_rows, 3);
        assert_eq!(output.retained.rows, 3);
        assert_eq!(output.plan_evidence.artifacts.len(), 4);
        let executed = &output.plan_evidence.artifacts[3];
        assert_eq!(executed.phase.native_id, "physical.executed");
        assert!(
            executed.projections[0]
                .nodes
                .iter()
                .all(|node| node.metrics.is_empty())
        );
        assert!(!executed.raw.text.contains("output_rows"));
        // No spill observation traverses the metrics either.
        assert!(output.spill.is_none());
    }

    #[tokio::test]
    async fn boundary_timing_preserves_drained_rows_and_exact_plan_metrics() {
        let context = SessionContext::new();
        let dataframe = context
            .sql("SELECT * FROM (VALUES (1), (2), (3)) AS t(value)")
            .await
            .unwrap();
        let observed = std::sync::Mutex::new(Vec::new());
        let observer = |stage, elapsed| observed.lock().unwrap().push((stage, elapsed));
        let output = execute_datafusion_run_with_limits_and_cooperation_observed(
            &context,
            dataframe,
            "run-timing",
            ExecutionRetentionLimits::managed_defaults(2),
            ExecutionCooperation::EngineDefault,
            Some(&observer),
        )
        .await
        .unwrap();
        assert_eq!(output.total_rows, 3);
        assert_eq!(output.retained.rows, 2);
        assert!(
            output.plan_evidence.artifacts[2].projections[0]
                .nodes
                .iter()
                .all(|node| node.metrics.is_empty())
        );
        let executed = &output.plan_evidence.artifacts[3];
        assert_eq!(
            executed.execution_binding,
            ExecutionBinding::SameExecutionInstance
        );
        assert!(executed.projections[0].nodes.iter().any(|node| {
            node.metrics
                .iter()
                .any(|metric| metric.name == "output_rows" && metric.value == "3")
        }));
        let observed = observed.into_inner().unwrap();
        assert_eq!(
            observed.iter().map(|(stage, _)| *stage).collect::<Vec<_>>(),
            [
                ExecutionTimingStage::Planning,
                ExecutionTimingStage::Execution,
                ExecutionTimingStage::Metrics,
            ]
        );
        assert!(observed.iter().all(|(_, elapsed)| !elapsed.is_zero()));
    }

    #[tokio::test]
    async fn failed_execution_reports_only_observed_stages() {
        let context = SessionContext::new();
        let dataframe = context
            .sql("SELECT 1 / value FROM (VALUES (0)) AS t(value)")
            .await
            .unwrap();
        let observed = std::sync::Mutex::new(Vec::new());
        let observer = |stage, _| observed.lock().unwrap().push(stage);
        let result = execute_datafusion_run_with_limits_and_cooperation_observed(
            &context,
            dataframe,
            "run-timing-failure",
            ExecutionRetentionLimits::managed_defaults(2),
            ExecutionCooperation::EngineDefault,
            Some(&observer),
        )
        .await;
        assert!(result.is_err(), "division by zero must fail execution");
        assert_eq!(
            observed.into_inner().unwrap(),
            [
                ExecutionTimingStage::Planning,
                ExecutionTimingStage::Execution
            ]
        );
    }

    #[tokio::test]
    async fn a_panicking_timing_observer_does_not_change_execution() {
        let context = SessionContext::new();
        let dataframe = context.sql("SELECT 1 AS value").await.unwrap();
        let observer = |_, _| panic!("a diagnostic collector failed");
        let output = execute_datafusion_run_with_limits_and_cooperation_observed(
            &context,
            dataframe,
            "run-timing-panic",
            ExecutionRetentionLimits::managed_defaults(2),
            ExecutionCooperation::EngineDefault,
            Some(&observer),
        )
        .await
        .expect("diagnostics must not turn a successful query into a failure");
        assert_eq!(output.total_rows, 1);
        assert_eq!(output.retained.rows, 1);
    }

    #[tokio::test]
    async fn configured_retention_can_exceed_the_legacy_default_window() {
        let context = SessionContext::new();
        let values = (0..600)
            .map(|value| format!("({value})"))
            .collect::<Vec<_>>()
            .join(",");
        let dataframe = context
            .sql(&format!("SELECT value FROM (VALUES {values}) AS t(value)"))
            .await
            .expect("query should plan");
        let output = execute_datafusion_run_with_limits(
            &context,
            dataframe,
            "run-configured-window",
            ExecutionRetentionLimits {
                rows: 600,
                batch_summaries: 128,
                cell_characters: 8_192,
                result_bytes: 1 << 20,
            },
        )
        .await
        .expect("query should execute");
        assert_eq!(output.total_rows, 600);
        assert_eq!(output.retained.rows, 600);
        assert!(!output.retained.row_limited && !output.retained.byte_limited);
    }

    #[tokio::test]
    async fn row_and_byte_bounds_limit_retention_but_not_the_drained_totals() {
        let context = SessionContext::new();
        let values = (0..2_000)
            .map(|value| format!("({value}, '{}')", "x".repeat(100)))
            .collect::<Vec<_>>()
            .join(",");
        let sql = format!("SELECT id, label FROM (VALUES {values}) AS t(id, label)");
        let rows_limited = execute_datafusion_run_with_limits(
            &context,
            context.sql(&sql).await.expect("query should plan"),
            "run-row-bound",
            ExecutionRetentionLimits {
                rows: 10,
                batch_summaries: 128,
                cell_characters: 8,
                result_bytes: 1 << 20,
            },
        )
        .await
        .expect("query should execute");
        assert_eq!(rows_limited.total_rows, 2_000);
        assert_eq!(rows_limited.retained.rows, 10);
        assert!(rows_limited.retained.row_limited);
        assert_eq!(rows_limited.retained.truncated_cells, 10);
        let executed = &rows_limited.plan_evidence.artifacts[3];
        assert!(executed.raw.text.contains("output_rows"));

        let bytes_limited = execute_datafusion_run_with_limits(
            &context,
            context.sql(&sql).await.expect("query should plan"),
            "run-byte-bound",
            ExecutionRetentionLimits {
                rows: 100_000,
                batch_summaries: 128,
                cell_characters: 4_096,
                result_bytes: 16 * 1024,
            },
        )
        .await
        .expect("query should execute");
        assert_eq!(bytes_limited.total_rows, 2_000);
        assert!(bytes_limited.retained.byte_limited);
        assert!(bytes_limited.retained.rows > 0 && bytes_limited.retained.rows < 2_000);
        assert!(bytes_limited.retained.encode().unwrap().len() <= 16 * 1024);
    }

    #[test]
    fn node_metric_shortfalls_measure_omissions_without_changing_the_64_bound() {
        let plan = spill_plan(vec![], 1, 103, false); // 105 real metrics
        let limits = PlanEvidenceLimits::PRODUCTION;
        let first = project_physical("r/plan/executed", &plan, true, limits);
        let second = project_physical("r/plan/executed", &plan, true, limits);
        let node = &first.nodes[0];
        assert_eq!(node.metrics.len(), 64);
        let fact = node
            .shortfalls
            .iter()
            .find(|s| s.kind == PlanNodeShortfallKind::Metrics)
            .unwrap();
        assert_eq!((fact.omitted, fact.limit, fact.at_least), (41, 64, false));
        assert_eq!(
            first.warnings[fact.warning_indices[0]],
            "Operator metrics were truncated at 64 items per node."
        );
        assert_eq!(first.completeness, PlanCompleteness::Truncated);
        assert_eq!(
            serde_json::to_value(first).unwrap(),
            serde_json::to_value(second).unwrap()
        );
    }

    #[test]
    fn attribute_shortfalls_count_only_rejected_attributes_and_omitted_utf8_bytes() {
        let limits = PlanEvidenceLimits {
            max_attributes_per_node: 1,
            max_attribute_name_bytes: 2,
            max_attribute_value_bytes: 2,
            ..PlanEvidenceLimits::PRODUCTION
        };
        let mut build = ProjectionBuild::new();
        let mut capture = NodeCapture::new(&mut build, limits);
        let mut attributes = Vec::new();
        capture.attribute(&mut attributes, "abc", "é日".into());
        capture.attribute(&mut attributes, "second", "not collected".into());
        capture.attribute(&mut attributes, "third", "not collected".into());
        assert_eq!(
            (attributes[0].name.as_str(), attributes[0].value.as_str()),
            ("ab", "é")
        );
        let facts = capture.finish();
        let omitted = |kind| facts.iter().find(|s| s.kind == kind).unwrap().omitted;
        assert_eq!(omitted(PlanNodeShortfallKind::Attributes), 2);
        assert_eq!(omitted(PlanNodeShortfallKind::AttributeNameBytes), 1);
        assert_eq!(omitted(PlanNodeShortfallKind::AttributeValueBytes), 3);
    }

    #[test]
    fn metric_labels_shortfalls_count_labels_of_retained_metrics_only() {
        use datafusion::physical_plan::metrics::{Count, Label, Metric, MetricsSet};
        let mut metrics = MetricsSet::new();
        for _ in 0..3 {
            metrics.push(Arc::new(Metric::new_with_labels(
                MetricValue::OutputRows(Count::new()),
                None,
                (0..20)
                    .map(|i| Label::new("label", i.to_string()))
                    .collect(),
            )));
        }
        let plan: Arc<dyn ExecutionPlan> = Arc::new(SpillPlan {
            base: spill_plan(vec![], 0, 0, false),
            children: vec![],
            metrics,
            panic: false,
        });
        let limits = PlanEvidenceLimits {
            max_metrics_per_node: 2,
            ..PlanEvidenceLimits::PRODUCTION
        };
        let projection = project_physical("r/plan/executed", &plan, true, limits);
        let node = &projection.nodes[0];
        assert_eq!(node.metrics.len(), 2);
        assert!(node.metrics.iter().all(|m| m.labels.len() == 16));
        let labels = node
            .shortfalls
            .iter()
            .find(|s| s.kind == PlanNodeShortfallKind::MetricLabels)
            .unwrap();
        assert_eq!(
            (labels.omitted, labels.limit, labels.at_least),
            (8, 16, false)
        );
        assert_eq!(
            projection.warnings[labels.warning_indices[0]],
            "Metric labels were truncated at 16 items per metric."
        );
    }

    #[tokio::test]
    async fn warning_cap_never_discards_node_shortfalls_and_indices_stay_deterministic() {
        let context = SessionContext::new();
        let dataframe = context
            .sql("SELECT value FROM (VALUES (1), (2)) AS t(value)")
            .await
            .unwrap();
        let limits = PlanEvidenceLimits {
            max_warnings_per_scope: 1,
            max_node_kind_bytes: 1,
            max_node_label_bytes: 1,
            max_attribute_name_bytes: 1,
            max_attribute_value_bytes: 1,
            ..PlanEvidenceLimits::PRODUCTION
        };
        let p = project_logical("r/plan/logical", dataframe.logical_plan(), limits);
        assert_eq!(p.warnings.len(), 1);
        assert!(
            p.nodes
                .iter()
                .flat_map(|n| &n.shortfalls)
                .any(|s| s.warning_indices.is_empty())
        );
        for node in &p.nodes {
            assert!(node.shortfalls.len() <= prisena_model::query_result::MAX_NODE_SHORTFALLS);
            for fact in &node.shortfalls {
                assert!(fact.omitted > 0);
                assert!(fact.warning_indices.iter().all(|i| *i < p.warnings.len()));
            }
        }
        assert_eq!(
            serde_json::to_value(&p).unwrap(),
            serde_json::to_value(project_logical(
                "r/plan/logical",
                dataframe.logical_plan(),
                limits
            ))
            .unwrap()
        );
        let artifact = finish_artifact(
            "r/plan/logical".into(),
            PlanPhase {
                native_id: "logical.test",
                native_name: "logical test",
                order: 0,
                family: PlanPhaseFamily::Logical,
            },
            ExecutionBinding::PlanOnly,
            capture_native_text("native".into(), 2).0,
            Some("raw warning".into()),
            p,
            limits,
        );
        assert_eq!(artifact.warnings, ["raw warning"]);
    }

    #[tokio::test]
    async fn graph_shortfalls_locate_observed_omitted_roots_and_edges_without_counting_unseen_descendants()
     {
        let context = SessionContext::new();
        let dataframe = context
            .sql("SELECT value FROM (VALUES (1), (2)) AS t(value) WHERE value > 0")
            .await
            .unwrap();
        let p = project_logical(
            "r/plan/logical",
            dataframe.logical_plan(),
            PlanEvidenceLimits {
                max_nodes: 1,
                ..PlanEvidenceLimits::PRODUCTION
            },
        );
        let fact = p.nodes[0]
            .shortfalls
            .iter()
            .find(|s| s.kind == PlanNodeShortfallKind::Nodes)
            .unwrap();
        assert_eq!((fact.omitted, fact.limit, fact.at_least), (1, 1, true));
        let p = project_logical(
            "r/plan/logical",
            dataframe.logical_plan(),
            PlanEvidenceLimits {
                max_edges: 0,
                ..PlanEvidenceLimits::PRODUCTION
            },
        );
        assert!(p.edges.is_empty());
        assert!(p.nodes.iter().skip(1).all(|n| {
            n.shortfalls
                .iter()
                .any(|s| s.kind == PlanNodeShortfallKind::Edges && s.omitted == 1 && !s.at_least)
        }));
    }

    #[test]
    fn raw_capture_truncates_on_a_utf8_boundary() {
        let (raw, warning) = capture_native_text("aé日z".to_string(), 5);
        assert_eq!(raw.text, "aé");
        assert_eq!(raw.original_bytes, 7);
        assert_eq!(raw.captured_bytes, 3);
        assert_eq!(raw.completeness, PlanCompleteness::Truncated);
        assert!(warning.is_some());
    }

    #[tokio::test]
    async fn projection_reports_node_and_text_bounds() {
        let context = SessionContext::new();
        let dataframe = context
            .sql("SELECT value FROM (VALUES (1), (2)) AS t(value) WHERE value > 0")
            .await
            .expect("query should plan");
        let plan = dataframe.logical_plan();
        let limits = PlanEvidenceLimits {
            max_nodes: 1,
            max_node_label_bytes: 4,
            ..PlanEvidenceLimits::PRODUCTION
        };
        let projection = project_logical("run-test/plan/logical.test", plan, limits);
        assert_eq!(projection.nodes.len(), 1);
        assert!(projection.nodes[0].native_label.len() <= 4);
        assert_eq!(projection.completeness, PlanCompleteness::Truncated);
        assert!(!projection.warnings.is_empty());
    }

    #[tokio::test]
    async fn logical_projection_marks_embedded_subqueries_as_omitted() {
        let context = SessionContext::new();
        let dataframe = context
            .sql(
                "SELECT value FROM (VALUES (1), (2)) AS outer_values(value) \
                 WHERE value IN (SELECT candidate FROM (VALUES (1)) AS inner_values(candidate))",
            )
            .await
            .expect("subquery should plan");
        let projection = project_logical(
            "run-test/plan/logical.subquery",
            dataframe.logical_plan(),
            PlanEvidenceLimits::PRODUCTION,
        );

        assert_eq!(projection.completeness, PlanCompleteness::Truncated);
        assert!(projection.warnings.iter().any(|warning| {
            warning.contains("embedded expression subquery") && warning.contains("omitted")
        }));
    }
    #[tokio::test]
    async fn diagnostic_gate_and_panicking_observer_leave_query_results_unchanged() {
        for enabled in [false, true] {
            let context = SessionContext::new();
            let dataframe = context.sql("SELECT 1 AS n").await.unwrap();
            let boundaries = |event| {
                if matches!(event, ExecutionBoundary::Enabled) {
                    return enabled;
                }
                panic!("diagnostic observer sentinel");
            };
            let output = execute_datafusion_run_with_diagnostics(
                &context,
                dataframe,
                "diagnostic-run",
                ExecutionRetentionLimits::managed_defaults(2),
                ExecutionCooperation::EngineDefault,
                RuntimeMetricsCapture::Collect,
                None,
                Some(&boundaries),
            )
            .await
            .unwrap();
            assert_eq!(output.total_rows, 1);
            assert_eq!(output.spill.is_some(), enabled);
        }
    }
    #[derive(Debug)]
    struct SpillPlan {
        base: Arc<dyn ExecutionPlan>,
        children: Vec<Arc<dyn ExecutionPlan>>,
        metrics: datafusion::physical_plan::metrics::MetricsSet,
        panic: bool,
    }
    impl datafusion::physical_plan::DisplayAs for SpillPlan {
        fn fmt_as(
            &self,
            _: datafusion::physical_plan::DisplayFormatType,
            f: &mut std::fmt::Formatter<'_>,
        ) -> std::fmt::Result {
            write!(f, "SpillPlan")
        }
    }
    impl ExecutionPlan for SpillPlan {
        fn name(&self) -> &str {
            "SpillPlan"
        }
        fn properties(&self) -> &Arc<datafusion::physical_plan::PlanProperties> {
            self.base.properties()
        }
        fn children(&self) -> Vec<&Arc<dyn ExecutionPlan>> {
            self.children.iter().collect()
        }
        fn with_new_children(
            self: Arc<Self>,
            _: Vec<Arc<dyn ExecutionPlan>>,
        ) -> datafusion::common::Result<Arc<dyn ExecutionPlan>> {
            Ok(self)
        }
        fn execute(
            &self,
            p: usize,
            c: Arc<datafusion::execution::TaskContext>,
        ) -> datafusion::common::Result<datafusion::physical_plan::SendableRecordBatchStream>
        {
            self.base.execute(p, c)
        }
        fn apply_expressions(
            &self,
            _: &mut dyn FnMut(
                &Arc<dyn datafusion::physical_expr::PhysicalExpr>,
            ) -> datafusion::common::Result<TreeNodeRecursion>,
        ) -> datafusion::common::Result<TreeNodeRecursion> {
            Ok(TreeNodeRecursion::Continue)
        }
        fn metrics(&self) -> Option<datafusion::physical_plan::metrics::MetricsSet> {
            assert!(!self.panic, "metrics sentinel");
            Some(self.metrics.clone())
        }
    }
    fn spill_plan(
        children: Vec<Arc<dyn ExecutionPlan>>,
        n: usize,
        repeated: usize,
        panic: bool,
    ) -> Arc<dyn ExecutionPlan> {
        use datafusion::physical_plan::metrics::{Count, Metric, MetricsSet};
        let count = Count::new();
        count.add(n);
        let mut metrics = MetricsSet::new();
        for _ in 0..repeated {
            metrics.push(Arc::new(Metric::new(
                MetricValue::SpillCount(count.clone()),
                None,
            )));
        }
        let bytes = Count::new();
        bytes.add(43);
        metrics.push(Arc::new(Metric::new(
            MetricValue::SpilledBytes(bytes),
            None,
        )));
        let rows = Count::new();
        rows.add(17);
        metrics.push(Arc::new(Metric::new(MetricValue::SpilledRows(rows), None)));
        Arc::new(SpillPlan {
            base: Arc::new(datafusion::physical_plan::empty::EmptyExec::new(Arc::new(
                datafusion::arrow::datatypes::Schema::empty(),
            ))),
            children,
            metrics,
            panic,
        })
    }
    #[test]
    fn exact_arc_spill_deduplicates_shared_nodes_and_bounds_traversal_arithmetic_and_panics() {
        let shared = spill_plan(vec![], 3, 1, false);
        let root = spill_plan(vec![shared.clone(), shared], 0, 0, false);
        let s = spill_observation(&root);
        assert!(s.complete);
        assert_eq!((s.count, s.bytes, s.rows), (3, 86, 34));
        let a = spill_plan(vec![], usize::MAX, 1, false);
        let b = spill_plan(vec![], 1, 1, false);
        assert!(!spill_observation(&spill_plan(vec![a, b], 0, 0, false)).complete);
        let wide = (0..4097).map(|_| spill_plan(vec![], 0, 0, false)).collect();
        assert!(!spill_observation(&spill_plan(wide, 0, 0, false)).complete);
        assert!(!spill_observation(&spill_plan(vec![], 1, 65537, false)).complete);
        let panic = spill_observation(&spill_plan(vec![], 0, 0, true));
        assert!(!panic.complete);
        assert_eq!(panic.count, 0);
    }
}
