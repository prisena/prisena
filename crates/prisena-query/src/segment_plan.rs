//! The plan half of a Run Evidence segment (ADR-0181 decision 3): the four
//! plan phases as operator graph v2, without metrics — a Run's metrics
//! travel as its operator, observation and summary records — and with every
//! Executed node naming the operator instance it draws (decision 6).

use prisena_model::query_result::{
    PlanArtifact, PlanNodeShortfall, PlanNodeShortfallKind, PlanProjection, PlanProjectionNode,
};
use prisena_model::run_evidence::{
    RUN_PLAN_PHASES_V1, RUN_PLAN_PROJECTION_SCHEMA, RUN_PLAN_PROJECTION_VERSION, RunPlanArtifactV1,
    RunPlanEvidenceLimitsV1, RunPlanNodeAttributeV1, RunPlanNodeShortfallKindV1,
    RunPlanNodeShortfallV1, RunPlanPhaseV1, RunPlanProducerV1, RunPlanProjectionEdgeV1,
    RunPlanProjectionNodeV1, RunPlanProjectionSchemaV1, RunPlanProjectionV1,
};

/// The engine that draws every plan phase.
pub const RUN_PLAN_PRODUCER: RunPlanProducerV1 = RunPlanProducerV1 {
    namespace: "datafusion",
    engine_version: datafusion::DATAFUSION_VERSION,
};

/// The limits every production plan phase is held to.
pub const RUN_PLAN_LIMITS: RunPlanEvidenceLimitsV1 = RunPlanEvidenceLimitsV1::PRODUCTION;

/// The segment's plan phases, in the executor's order, from the executor's
/// metric-free artifacts. `executed_instances` names, per Executed projection node in
/// order, the operator instance it draws; it is empty when the capture kept
/// no operator records, and then no node names one.
///
/// Returns `None` when an artifact is not one of the four phases in order,
/// which only a defect in the executor can cause.
pub fn run_plan_phases(
    artifacts: &[&PlanArtifact],
    executed_instances: &[Option<u32>],
) -> Option<Vec<RunPlanArtifactV1>> {
    if artifacts.len() != RUN_PLAN_PHASES_V1.len() {
        return None;
    }
    artifacts
        .iter()
        .zip(RUN_PLAN_PHASES_V1)
        .map(|(artifact, phase)| {
            (artifact.phase.native_id == phase.native_id
                && artifact.phase.order == phase.order
                && artifact.phase.family == phase.family)
                .then(|| {
                    let instances =
                        (phase.native_id == "physical.executed").then_some(executed_instances);
                    run_plan_artifact(artifact, phase, instances)
                })
        })
        .collect()
}

fn run_plan_artifact(
    artifact: &PlanArtifact,
    phase: RunPlanPhaseV1,
    instances: Option<&[Option<u32>]>,
) -> RunPlanArtifactV1 {
    RunPlanArtifactV1 {
        artifact_id: artifact.artifact_id.clone(),
        phase,
        execution_binding: artifact.execution_binding,
        availability: artifact.availability,
        raw: artifact.raw.clone(),
        projections: artifact
            .projections
            .iter()
            .take(1)
            .map(|projection| run_plan_projection(projection, instances))
            .collect(),
        warnings: artifact.warnings.clone(),
    }
}

fn run_plan_projection(
    projection: &PlanProjection,
    instances: Option<&[Option<u32>]>,
) -> RunPlanProjectionV1 {
    RunPlanProjectionV1 {
        schema: RunPlanProjectionSchemaV1 {
            name: RUN_PLAN_PROJECTION_SCHEMA,
            version: RUN_PLAN_PROJECTION_VERSION,
        },
        derived_from: projection.derived_from.clone(),
        completeness: projection.completeness,
        roots: projection.roots.clone(),
        nodes: projection
            .nodes
            .iter()
            .enumerate()
            .map(|(index, node)| {
                let instance =
                    instances.and_then(|instances| instances.get(index).copied().flatten());
                run_plan_node(node, instance)
            })
            .collect(),
        edges: projection
            .edges
            .iter()
            .map(|edge| RunPlanProjectionEdgeV1 {
                source: edge.source.clone(),
                target: edge.target.clone(),
                kind: edge.kind,
            })
            .collect(),
        warnings: projection.warnings.clone(),
    }
}

fn run_plan_node(node: &PlanProjectionNode, instance: Option<u32>) -> RunPlanProjectionNodeV1 {
    RunPlanProjectionNodeV1 {
        id: node.id.clone(),
        native_kind: node.native_kind.clone(),
        native_label: node.native_label.clone(),
        attributes: node
            .attributes
            .iter()
            .map(|attribute| RunPlanNodeAttributeV1 {
                name: attribute.name.clone(),
                value: attribute.value.clone(),
            })
            .collect(),
        operator_instance_id: instance,
        shortfalls: node.shortfalls.iter().map(run_plan_shortfall).collect(),
    }
}

/// Every projection shortfall kind maps one to one: a projection cuts only
/// its own graph, never a metric.
fn run_plan_shortfall(shortfall: &PlanNodeShortfall) -> RunPlanNodeShortfallV1 {
    use PlanNodeShortfallKind as Drawn;
    use RunPlanNodeShortfallKindV1 as Kind;
    let kind = match shortfall.kind {
        Drawn::Nodes => Kind::Nodes,
        Drawn::Edges => Kind::Edges,
        Drawn::Attributes => Kind::Attributes,
        Drawn::NodeKindBytes => Kind::NodeKindBytes,
        Drawn::NodeLabelBytes => Kind::NodeLabelBytes,
        Drawn::AttributeNameBytes => Kind::AttributeNameBytes,
        Drawn::AttributeValueBytes => Kind::AttributeValueBytes,
        Drawn::EmbeddedSubqueries => Kind::EmbeddedSubqueries,
    };
    RunPlanNodeShortfallV1 {
        kind,
        limit: shortfall.limit,
        omitted: shortfall.omitted,
        at_least: shortfall.at_least,
        warning_indices: shortfall.warning_indices.clone(),
    }
}
