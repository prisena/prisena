//! The Run Evidence segment (ADR-0181): one Query Run's plan phases and its
//! complete runtime metric evidence, delivered beside the Results frame as
//! one JSON record per line (NDJSON) and fetched in fixed chunks of
//! [`RUN_EVIDENCE_CHUNK_BYTES`].
//!
//! Every started Query writes one (the Worker crate's Query executor); the
//! WebView decodes it with the validators generated from these
//! serialize-only definitions. A Run's Results frame
//! (`prisena-query-run-result-v3`) carries neither its plan nor its metrics.
//!
//! The segment holds, in byte order: one `head`, the `planPhase` records of
//! [`RUN_PLAN_PHASES_V1`] in that order — all four, unless the Run's
//! envelope names a phase its Worker could not keep within the plan phases'
//! bound or the staged evidence (`planPhasesNotKept`) — then, when the Run
//! collected and kept its metrics, every `operator` instance of the executed
//! graph, every `observation` the engine exposed and the engine-rule
//! `summary` records derived from them, and finally one `end` stating the
//! counts. Operator, observation and summary records have no collection or
//! field-length caps: the per-Run budget keeps all runtime evidence or none of
//! it (ADR-0181 decisions 4 and 8). The head and the plan phases sit outside
//! that budget and are bounded on their own: every collection and string in
//! them has a static cap (the Results header's identity, SQL and
//! engine-version caps, the plan maxima of `query_result`, [`MAX_RUN_PLAN_IDENTITY_CHARS`]
//! and [`MAX_RUN_PLAN_PROJECTIONS_V1`]), so the plan half of a segment has a
//! total bound. A byte bound is stated as `maxLength`, which it implies; the
//! decoder checks the exact UTF-8 bytes against the head's declared limits.
//!
//! Every engine metric value (counts, gauges, nanoseconds, the three pruning
//! parts, ratio parts and totals) and every output partition count is a
//! decimal string ([`DECIMAL_PATTERN`]) without an artificial field-length
//! cap (ADR-0181 decision 7). Partition IDs and Run-local ordinals
//! (instances, positions, input slots and counts) are small integers and stay
//! JSON numbers, as #654 resolution Q7 specifies; the exported schema admits
//! them only up to 2^53 − 1, and the freezer refuses a capture rather than
//! emit a larger partition ID. Timestamps are RFC 3339 UTC strings with nine
//! fractional digits ([`RFC3339_NANOS_PATTERN`]).
//!
//! The segment writer writes each record with `serde_json::to_writer` followed by
//! `b'\n'`; serde escapes every control character inside a string, so a line
//! never holds a raw newline.

use schemars::JsonSchema;
use serde::Serialize;

use crate::query_result::{
    ArtifactAvailability, ExecutionBinding, MAX_ATTRIBUTE_NAME_BYTES, MAX_ATTRIBUTE_VALUE_BYTES,
    MAX_DESCRIPTION_CHARS, MAX_ENGINE_VERSION_CHARS, MAX_IDENTITY_CHARS, MAX_NODE_ATTRIBUTES,
    MAX_NODE_KIND_BYTES, MAX_NODE_LABEL_BYTES, MAX_PLAN_EDGES, MAX_PLAN_NODES, MAX_SQL_CHARS,
    MAX_WARNINGS_PER_SCOPE, NativePlanEvidence, PlanCompleteness, PlanEdgeKind, PlanPhaseFamily,
    QueryCaptureProfileV1,
};
use crate::wire::NON_EMPTY_PATTERN;

/// `schemaVersion` of a segment's `head` record.
pub const RUN_EVIDENCE_SCHEMA_V1: &str = "prisena-run-evidence-v1";
/// The fixed length of one evidence chunk (ADR-0181 decision 2); the last may
/// be shorter. No transport constant exists yet: the one that selects a chunk
/// arrives with the segment transfer and must equal this value.
pub const RUN_EVIDENCE_CHUNK_BYTES: u64 = 1024 * 1024;
/// The plan phases of a complete segment, in segment order (ADR-0181
/// decision 3), exactly as the Query executor names them. The logical phases
/// are plan-only; the Planned and Executed phases draw the same execution
/// instance, and only the Executed phase links its nodes to operator
/// instances. A segment holds them in this order — every one unless its
/// Run's envelope names a phase its Worker could not keep
/// (`planPhasesNotKept`) — and its `end` states how many it holds.
pub const RUN_PLAN_PHASES_V1: [RunPlanPhaseV1; 4] = [
    RunPlanPhaseV1 {
        native_id: "logical.unoptimized",
        native_name: "Unoptimized Logical Plan",
        order: 0,
        family: PlanPhaseFamily::Logical,
    },
    RunPlanPhaseV1 {
        native_id: "logical.optimized",
        native_name: "Optimized Logical Plan",
        order: 1,
        family: PlanPhaseFamily::Logical,
    },
    RunPlanPhaseV1 {
        native_id: "physical.planned",
        native_name: "Planned Physical Plan",
        order: 2,
        family: PlanPhaseFamily::Physical,
    },
    RunPlanPhaseV1 {
        native_id: "physical.executed",
        native_name: "Executed Physical Plan",
        order: 3,
        family: PlanPhaseFamily::Runtime,
    },
];
/// [`RUN_PLAN_PHASES_V1`]'s length: the most `end.planPhases` states.
pub const RUN_PLAN_PHASE_COUNT_V1: u32 = RUN_PLAN_PHASES_V1.len() as u32;
/// Projections one plan phase carries: the one operator graph the producer
/// draws for it.
pub const MAX_RUN_PLAN_PROJECTIONS_V1: usize = 1;
/// Characters of a plan artifact, projection node or edge identity. Each is
/// the Run identity ([`MAX_IDENTITY_CHARS`]) scoped by its phase and node
/// index (`{runId}/plan/{phase}/node/{n}`), which stays below twice the Run
/// identity's cap.
pub const MAX_RUN_PLAN_IDENTITY_CHARS: usize = 2 * MAX_IDENTITY_CHARS;
/// The operator graph's established name; the version distinguishes these
/// plan-only nodes from the retired V2 frame's metric-bearing graph nodes.
pub const RUN_PLAN_PROJECTION_SCHEMA: &str = crate::query_result::OPERATOR_GRAPH_SCHEMA;
/// Version 2 removes bounded embedded metrics and links executed nodes to
/// the Run Evidence segment's independently complete operator instances.
pub const RUN_PLAN_PROJECTION_VERSION: u16 = 2;
/// One fact for each of the eight plan-only shortfall kinds. The WebView's
/// decoder also checks kind uniqueness; runtime metrics have no shortfalls.
const MAX_PLAN_NODE_SHORTFALLS_V1: usize = 8;
/// A canonical non-negative decimal integer, without a field-length cap.
/// These schema patterns use ECMAScript syntax: the final negative lookahead
/// requires the actual end of the string, including after a line break.
pub const DECIMAL_PATTERN: &str = "^(0|[1-9][0-9]*)(?![\\s\\S])";
/// An RFC 3339 UTC timestamp with nanoseconds, such as
/// `2023-11-14T22:13:20.123456789Z`.
pub const RFC3339_NANOS_PATTERN: &str =
    "^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}\\.[0-9]{9}Z(?![\\s\\S])";

fn version_one(_: &mut schemars::r#gen::SchemaGenerator) -> schemars::schema::Schema {
    schemars::schema::SchemaObject {
        instance_type: Some(schemars::schema::InstanceType::Integer.into()),
        const_value: Some(1.into()),
        ..Default::default()
    }
    .into()
}

fn projection_version(_: &mut schemars::r#gen::SchemaGenerator) -> schemars::schema::Schema {
    schemars::schema::SchemaObject {
        instance_type: Some(schemars::schema::InstanceType::Integer.into()),
        const_value: Some(RUN_PLAN_PROJECTION_VERSION.into()),
        ..Default::default()
    }
    .into()
}

crate::constant_schemas! {
    /// The constant `schemaVersion` of a segment's `head` record.
    run_evidence_schema = RUN_EVIDENCE_SCHEMA_V1;
    /// The established name of the operator graph.
    run_plan_projection_schema = RUN_PLAN_PROJECTION_SCHEMA;
}

/// One line of the segment. Byte order in the segment: `head`,
/// `planPhase` × 4, `operator` × …, `observation` × …, `summary` × …, `end`.
/// Struct variants only: schemars renders internally tagged newtype variants
/// as `allOf`, which a closed object cannot express.
#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(tag = "record", rename_all = "camelCase", deny_unknown_fields)]
pub enum RunEvidenceRecordV1<'a> {
    /// What the segment belongs to and how its plan phases were held.
    #[serde(rename_all = "camelCase")]
    Head {
        /// [`RUN_EVIDENCE_SCHEMA_V1`].
        #[schemars(schema_with = "run_evidence_schema")]
        schema_version: &'static str,
        /// The Worker-local Job identity, as the Results header states it.
        #[schemars(regex = "NON_EMPTY_PATTERN", length(max = "MAX_IDENTITY_CHARS"))]
        run_id: &'a str,
        /// The accepted statement, restated.
        #[schemars(length(max = "MAX_SQL_CHARS"))]
        sql: &'a str,
        /// The Session's source Revision, restated.
        #[schemars(regex = "NON_EMPTY_PATTERN", length(max = "MAX_IDENTITY_CHARS"))]
        target_revision: &'a str,
        #[schemars(regex = "NON_EMPTY_PATTERN", length(max = "MAX_ENGINE_VERSION_CHARS"))]
        engine_version: &'static str,
        /// The frozen Run Input's capture profile.
        capture_profile: QueryCaptureProfileV1,
        plan: PlanEvidenceHeadV1<'a>,
    },
    /// One plan phase: its native Raw text and operator-graph projection,
    /// held to the plan's own limits. An Executed-phase projection node names
    /// the operator instance it draws.
    #[serde(rename_all = "camelCase")]
    PlanPhase { artifact: &'a RunPlanArtifactV1 },
    /// One operator instance of the executed graph, numbered in a
    /// deterministic pre-order walk from the executed root (instance 0),
    /// implicit wrappers included. A shared instance is numbered once and
    /// lists every parent edge.
    #[serde(rename_all = "camelCase")]
    Operator {
        instance: u32,
        /// `ExecutionPlan::name()`.
        native_kind: &'a str,
        /// The engine's one-line display of the operator, in full.
        native_label: &'a str,
        /// A wrapper Prisena added exactly where the engine would.
        implicit: bool,
        /// The engine's partition count, encoded without narrowing its usize.
        #[schemars(regex = "DECIMAL_PATTERN")]
        output_partitions: String,
        /// Whether the operator exposed a metrics set at all.
        metrics: OperatorMetricsV1,
        /// How many `observation` records of this instance follow.
        observations: u32,
        /// Every parent edge; empty for the executed root.
        parents: Vec<OperatorParentV1>,
    },
    /// One observation exactly as the engine held it when frozen.
    /// Observations that repeat a name, partition and labels are each kept.
    #[serde(rename_all = "camelCase")]
    Observation {
        instance: u32,
        /// Its index in the instance's `MetricsSet::iter()`.
        position: u32,
        name: &'a str,
        metric_type: MetricTypeV1,
        /// The engine's category; absent when the metric declared none.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        category: Option<MetricCategoryV1>,
        /// The engine's partition ID; absent means all of this operator's
        /// partitions. IDs remain JSON integers under #654 resolution Q7;
        /// the generated schema admits only exactly representable
        /// integers, without narrowing them to u32.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        partition: Option<u64>,
        /// Every label, in the engine's order; repeated names are kept.
        labels: Vec<MetricLabelV1<'a>>,
        /// The engine's display of this value, in full. For Custom this is
        /// the only exposed value; the marker carries no invented numeric form.
        native_display: &'a str,
        value: ObservedValueV1,
    },
    /// One instance's observations of one name and one variant merged by the
    /// engine's own rule. Derived, never an observation; Custom values are
    /// never summarized. A single observation gets a summary too.
    #[serde(rename_all = "camelCase")]
    Summary {
        instance: u32,
        name: &'a str,
        /// The first source's type.
        metric_type: MetricTypeV1,
        rule: SummaryRuleV1,
        /// The positions it merged, ascending.
        #[schemars(length(min = 1))]
        sources: Vec<u32>,
        /// For a time: the sources that recorded a nonzero value; for a
        /// timestamp: the sources that recorded one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        recorded: Option<u32>,
        /// The native display of the engine-rule summary over frozen sources.
        native_display: &'a str,
        /// The same variant as its sources.
        value: SummaryValueV1,
    },
    /// The last record: how many of each kind the segment holds.
    #[serde(rename_all = "camelCase")]
    End {
        /// The plan phases the segment holds: every phase of
        /// [`RUN_PLAN_PHASES_V1`] unless the Run's envelope names one its
        /// Worker could not keep (`planPhasesNotKept`).
        #[schemars(range(max = "RUN_PLAN_PHASE_COUNT_V1"))]
        plan_phases: u32,
        operator_instances: u32,
        observations: u64,
        summaries: u64,
    },
}

/// The plan evidence a segment's `head` states: what the plan phases that
/// follow were produced by and held to.
#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlanEvidenceHeadV1<'a> {
    /// The constant `1`.
    #[schemars(schema_with = "version_one")]
    pub schema_version: u16,
    pub producer: RunPlanProducerV1,
    pub limits: RunPlanEvidenceLimitsV1,
    /// Evidence-scope warnings. A producer cuts a longer warning, such as one
    /// quoting an engine error, to [`MAX_DESCRIPTION_CHARS`].
    #[schemars(
        length(max = "MAX_WARNINGS_PER_SCOPE"),
        inner(length(max = "MAX_DESCRIPTION_CHARS"))
    )]
    pub warnings: &'a [String],
}

/// The engine that produced the plan phases, bounded like the head's own
/// engine version.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RunPlanProducerV1 {
    #[schemars(regex = "NON_EMPTY_PATTERN", length(max = "MAX_IDENTITY_CHARS"))]
    pub namespace: &'static str,
    #[schemars(regex = "NON_EMPTY_PATTERN", length(max = "MAX_ENGINE_VERSION_CHARS"))]
    pub engine_version: &'static str,
}

/// The plan-only limits a segment states. The retired V2 frame's metric
/// count and field-length caps deliberately do not enter this contract.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RunPlanEvidenceLimitsV1 {
    pub max_artifacts: usize,
    pub max_raw_bytes: usize,
    pub max_nodes: usize,
    pub max_edges: usize,
    pub max_node_kind_bytes: usize,
    pub max_node_label_bytes: usize,
    pub max_attributes_per_node: usize,
    pub max_attribute_name_bytes: usize,
    pub max_attribute_value_bytes: usize,
    pub max_warnings_per_scope: usize,
}

impl RunPlanEvidenceLimitsV1 {
    /// ADR-0181 retains the existing bounds of the plan phases themselves.
    pub const PRODUCTION: Self = Self {
        max_artifacts: crate::query_result::MAX_PLAN_ARTIFACTS,
        max_raw_bytes: crate::query_result::MAX_PLAN_RAW_BYTES,
        max_nodes: crate::query_result::MAX_PLAN_NODES,
        max_edges: crate::query_result::MAX_PLAN_EDGES,
        max_node_kind_bytes: crate::query_result::MAX_NODE_KIND_BYTES,
        max_node_label_bytes: crate::query_result::MAX_NODE_LABEL_BYTES,
        max_attributes_per_node: crate::query_result::MAX_NODE_ATTRIBUTES,
        max_attribute_name_bytes: crate::query_result::MAX_ATTRIBUTE_NAME_BYTES,
        max_attribute_value_bytes: crate::query_result::MAX_ATTRIBUTE_VALUE_BYTES,
        max_warnings_per_scope: crate::query_result::MAX_WARNINGS_PER_SCOPE,
    };
}

/// One plan phase of a segment, without metrics: a Run's metrics are its
/// operator, observation and summary records. The raw plan and its graph
/// retain their own limits, and every string and collection here has a
/// static cap.
#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RunPlanArtifactV1 {
    /// `{runId}/plan/{phase}`.
    #[schemars(
        regex = "NON_EMPTY_PATTERN",
        length(max = "MAX_RUN_PLAN_IDENTITY_CHARS")
    )]
    pub artifact_id: String,
    pub phase: RunPlanPhaseV1,
    pub execution_binding: ExecutionBinding,
    pub availability: ArtifactAvailability,
    pub raw: NativePlanEvidence,
    #[schemars(length(min = 1, max = "MAX_RUN_PLAN_PROJECTIONS_V1"))]
    pub projections: Vec<RunPlanProjectionV1>,
    #[schemars(
        length(max = "MAX_WARNINGS_PER_SCOPE"),
        inner(length(max = "MAX_DESCRIPTION_CHARS"))
    )]
    pub warnings: Vec<String>,
}

/// A plan phase's identity: one of [`RUN_PLAN_PHASES_V1`], at its position.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RunPlanPhaseV1 {
    #[schemars(regex = "NON_EMPTY_PATTERN", length(max = "MAX_IDENTITY_CHARS"))]
    pub native_id: &'static str,
    #[schemars(length(max = "MAX_IDENTITY_CHARS"))]
    pub native_name: &'static str,
    pub order: u8,
    pub family: PlanPhaseFamily,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RunPlanProjectionV1 {
    pub schema: RunPlanProjectionSchemaV1,
    /// Its artifact's `artifactId`.
    #[schemars(
        regex = "NON_EMPTY_PATTERN",
        length(max = "MAX_RUN_PLAN_IDENTITY_CHARS")
    )]
    pub derived_from: String,
    pub completeness: PlanCompleteness,
    #[schemars(
        length(max = "MAX_PLAN_NODES"),
        inner(length(max = "MAX_RUN_PLAN_IDENTITY_CHARS"))
    )]
    pub roots: Vec<String>,
    #[schemars(length(max = "MAX_PLAN_NODES"))]
    pub nodes: Vec<RunPlanProjectionNodeV1>,
    #[schemars(length(max = "MAX_PLAN_EDGES"))]
    pub edges: Vec<RunPlanProjectionEdgeV1>,
    #[schemars(
        length(max = "MAX_WARNINGS_PER_SCOPE"),
        inner(length(max = "MAX_DESCRIPTION_CHARS"))
    )]
    pub warnings: Vec<String>,
}

/// One input edge between two nodes of the same projection.
#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RunPlanProjectionEdgeV1 {
    #[schemars(length(max = "MAX_RUN_PLAN_IDENTITY_CHARS"))]
    pub source: String,
    #[schemars(length(max = "MAX_RUN_PLAN_IDENTITY_CHARS"))]
    pub target: String,
    pub kind: PlanEdgeKind,
}

/// One bounded operator attribute. The schema states the static byte maxima;
/// the decoder holds each to the head's declared limits.
#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RunPlanNodeAttributeV1 {
    #[schemars(length(max = "MAX_ATTRIBUTE_NAME_BYTES"))]
    pub name: String,
    #[schemars(length(max = "MAX_ATTRIBUTE_VALUE_BYTES"))]
    pub value: String,
}

/// The graph version inside the first Run Evidence segment format; version 1
/// was the retired V2 frame's metric-bearing projection.
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RunPlanProjectionSchemaV1 {
    #[schemars(schema_with = "run_plan_projection_schema")]
    pub name: &'static str,
    #[schemars(schema_with = "projection_version")]
    pub version: u16,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RunPlanProjectionNodeV1 {
    /// `{artifactId}/node/{n}`.
    #[schemars(length(max = "MAX_RUN_PLAN_IDENTITY_CHARS"))]
    pub id: String,
    /// The schema states the static byte maximum; the decoder holds it to
    /// the head's declared `maxNodeKindBytes`.
    #[schemars(length(max = "MAX_NODE_KIND_BYTES"))]
    pub native_kind: String,
    /// As `nativeKind`, against `maxNodeLabelBytes`.
    #[schemars(length(max = "MAX_NODE_LABEL_BYTES"))]
    pub native_label: String,
    #[schemars(length(max = "MAX_NODE_ATTRIBUTES"))]
    pub attributes: Vec<RunPlanNodeAttributeV1>,
    /// The instance an Executed node draws. Every Executed node names one
    /// when the segment holds operator records, and none does when it holds
    /// none (metrics off or not kept); Planned and logical nodes never do.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operator_instance_id: Option<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(length(max = "MAX_PLAN_NODE_SHORTFALLS_V1"))]
    pub shortfalls: Vec<RunPlanNodeShortfallV1>,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RunPlanNodeShortfallV1 {
    pub kind: RunPlanNodeShortfallKindV1,
    pub limit: usize,
    pub omitted: usize,
    pub at_least: bool,
    #[schemars(length(max = "MAX_WARNINGS_PER_SCOPE"))]
    pub warning_indices: Vec<usize>,
}

/// Only a plan projection can be truncated. Complete observations are not
/// attached to projection nodes and have no truncation or shortfall kinds.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum RunPlanNodeShortfallKindV1 {
    Nodes,
    Edges,
    Attributes,
    NodeKindBytes,
    NodeLabelBytes,
    AttributeNameBytes,
    AttributeValueBytes,
    EmbeddedSubqueries,
}

/// Whether an operator exposed a metrics set (`ExecutionPlan::metrics()`).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum OperatorMetricsV1 {
    Exposed,
    /// `metrics()` was `None`.
    NotExposed,
}

/// One parent edge of an operator instance: the parent's instance and this
/// instance's index among that parent's inputs.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OperatorParentV1 {
    pub parent: u32,
    pub input: u32,
}

/// One metric label, as the engine ordered it.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MetricLabelV1<'a> {
    pub name: &'a str,
    pub value: &'a str,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum MetricTypeV1 {
    Summary,
    Dev,
}

/// The engine's semantic category, kept as declared: an explicit
/// `uncategorized` differs from none.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum MetricCategoryV1 {
    Rows,
    Bytes,
    Timing,
    Uncategorized,
}

/// How a ratio merges, as the engine declares it.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum RatioMergeStrategyV1 {
    AddPartAddTotal,
    AddPartSetTotal,
    SetPartAddTotal,
}

/// The rule a summary merged its sources by (DataFusion 55.1.0
/// `MetricValue::aggregate`, over the frozen values).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum SummaryRuleV1 {
    /// DataFusion count, gauge and time aggregation, including peak gauges.
    /// This names the engine rule, not arbitrary-precision mathematical addition:
    /// native counters have machine-word arithmetic, and each zero Time source
    /// contributes one nanosecond when DataFusion aggregates it.
    Sum,
    /// Start timestamps: the earliest recorded.
    Earliest,
    /// End timestamps: the latest recorded.
    Latest,
    /// Pruning: each of its three parts summed.
    PruningSum,
    /// Ratio: merged in position order by the first source's strategy.
    Ratio,
}

/// One frozen value, tagged by its DataFusion 55.1.0 `MetricValue` variant
/// (all 17). Integers are decimal strings ([`DECIMAL_PATTERN`]). A Time of
/// `"0"` is the engine's "not recorded" and is kept raw; a timestamp is
/// `null` when none was recorded. A Custom marker has no numeric value: its
/// observation's `nativeDisplay` is the only value the engine exposed.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "variant", rename_all = "camelCase", deny_unknown_fields)]
pub enum ObservedValueV1 {
    #[serde(rename_all = "camelCase")]
    OutputRows {
        #[schemars(regex = "DECIMAL_PATTERN")]
        count: String,
    },
    #[serde(rename_all = "camelCase")]
    SpillCount {
        #[schemars(regex = "DECIMAL_PATTERN")]
        count: String,
    },
    #[serde(rename_all = "camelCase")]
    SpilledBytes {
        #[schemars(regex = "DECIMAL_PATTERN")]
        count: String,
    },
    #[serde(rename_all = "camelCase")]
    OutputBytes {
        #[schemars(regex = "DECIMAL_PATTERN")]
        count: String,
    },
    #[serde(rename_all = "camelCase")]
    OutputBatches {
        #[schemars(regex = "DECIMAL_PATTERN")]
        count: String,
    },
    #[serde(rename_all = "camelCase")]
    SpilledRows {
        #[schemars(regex = "DECIMAL_PATTERN")]
        count: String,
    },
    #[serde(rename_all = "camelCase")]
    Count {
        #[schemars(regex = "DECIMAL_PATTERN")]
        count: String,
    },
    #[serde(rename_all = "camelCase")]
    CurrentMemoryUsage {
        #[schemars(regex = "DECIMAL_PATTERN")]
        gauge: String,
    },
    #[serde(rename_all = "camelCase")]
    Gauge {
        #[schemars(regex = "DECIMAL_PATTERN")]
        gauge: String,
    },
    #[serde(rename_all = "camelCase")]
    PeakMemoryUsage {
        #[schemars(regex = "DECIMAL_PATTERN")]
        gauge: String,
    },
    #[serde(rename_all = "camelCase")]
    ElapsedCompute {
        #[schemars(regex = "DECIMAL_PATTERN")]
        nanos: String,
    },
    #[serde(rename_all = "camelCase")]
    Time {
        #[schemars(regex = "DECIMAL_PATTERN")]
        nanos: String,
    },
    #[serde(rename_all = "camelCase")]
    StartTimestamp {
        /// `null` when none was recorded.
        #[schemars(default, regex = "RFC3339_NANOS_PATTERN")]
        timestamp: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    EndTimestamp {
        /// `null` when none was recorded.
        #[schemars(default, regex = "RFC3339_NANOS_PATTERN")]
        timestamp: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    PruningMetrics {
        #[schemars(regex = "DECIMAL_PATTERN")]
        pruned: String,
        #[schemars(regex = "DECIMAL_PATTERN")]
        matched: String,
        #[schemars(regex = "DECIMAL_PATTERN")]
        fully_matched: String,
    },
    #[serde(rename_all = "camelCase")]
    Ratio {
        #[schemars(regex = "DECIMAL_PATTERN")]
        part: String,
        #[schemars(regex = "DECIMAL_PATTERN")]
        total: String,
        merge_strategy: RatioMergeStrategyV1,
        display_raw_values: bool,
    },
    Custom,
}

/// A frozen engine-rule summary. Custom cannot occur here because the engine's
/// native display is its only exposed form and ADR-0181 excludes Custom merging.
/// The producer derives these from frozen sources with DataFusion's own rule,
/// including its machine-word arithmetic and Time's minimum-one-nanosecond
/// contribution per source; this model performs no aggregation.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "variant", rename_all = "camelCase", deny_unknown_fields)]
pub enum SummaryValueV1 {
    #[serde(rename_all = "camelCase")]
    OutputRows {
        #[schemars(regex = "DECIMAL_PATTERN")]
        count: String,
    },
    #[serde(rename_all = "camelCase")]
    SpillCount {
        #[schemars(regex = "DECIMAL_PATTERN")]
        count: String,
    },
    #[serde(rename_all = "camelCase")]
    SpilledBytes {
        #[schemars(regex = "DECIMAL_PATTERN")]
        count: String,
    },
    #[serde(rename_all = "camelCase")]
    OutputBytes {
        #[schemars(regex = "DECIMAL_PATTERN")]
        count: String,
    },
    #[serde(rename_all = "camelCase")]
    OutputBatches {
        #[schemars(regex = "DECIMAL_PATTERN")]
        count: String,
    },
    #[serde(rename_all = "camelCase")]
    SpilledRows {
        #[schemars(regex = "DECIMAL_PATTERN")]
        count: String,
    },
    #[serde(rename_all = "camelCase")]
    Count {
        #[schemars(regex = "DECIMAL_PATTERN")]
        count: String,
    },
    #[serde(rename_all = "camelCase")]
    CurrentMemoryUsage {
        #[schemars(regex = "DECIMAL_PATTERN")]
        gauge: String,
    },
    #[serde(rename_all = "camelCase")]
    Gauge {
        #[schemars(regex = "DECIMAL_PATTERN")]
        gauge: String,
    },
    #[serde(rename_all = "camelCase")]
    PeakMemoryUsage {
        #[schemars(regex = "DECIMAL_PATTERN")]
        gauge: String,
    },
    #[serde(rename_all = "camelCase")]
    ElapsedCompute {
        #[schemars(regex = "DECIMAL_PATTERN")]
        nanos: String,
    },
    #[serde(rename_all = "camelCase")]
    Time {
        #[schemars(regex = "DECIMAL_PATTERN")]
        nanos: String,
    },
    #[serde(rename_all = "camelCase")]
    StartTimestamp {
        /// `null` when none was recorded.
        #[schemars(default, regex = "RFC3339_NANOS_PATTERN")]
        timestamp: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    EndTimestamp {
        /// `null` when none was recorded.
        #[schemars(default, regex = "RFC3339_NANOS_PATTERN")]
        timestamp: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    PruningMetrics {
        #[schemars(regex = "DECIMAL_PATTERN")]
        pruned: String,
        #[schemars(regex = "DECIMAL_PATTERN")]
        matched: String,
        #[schemars(regex = "DECIMAL_PATTERN")]
        fully_matched: String,
    },
    #[serde(rename_all = "camelCase")]
    Ratio {
        #[schemars(regex = "DECIMAL_PATTERN")]
        part: String,
        #[schemars(regex = "DECIMAL_PATTERN")]
        total: String,
        merge_strategy: RatioMergeStrategyV1,
        display_raw_values: bool,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::query_result::{PLAN_TEXT_MEDIA_TYPE, RuntimeMetricsCapture};
    use serde_json::{Value, json};

    const BIG: &str = "9007199254740993";
    const AWKWARD: &str = "line\nbreak\r\u{2028}\0\t\"quote\"\\";

    fn artifact() -> RunPlanArtifactV1 {
        RunPlanArtifactV1 {
            artifact_id: "run-1/physical.executed".into(),
            phase: RUN_PLAN_PHASES_V1[3],
            execution_binding: ExecutionBinding::SameExecutionInstance,
            availability: ArtifactAvailability::Available,
            raw: NativePlanEvidence {
                media_type: PLAN_TEXT_MEDIA_TYPE,
                text: AWKWARD.into(),
                authoritative: true,
                completeness: PlanCompleteness::Complete,
                original_bytes: AWKWARD.len(),
                captured_bytes: AWKWARD.len(),
            },
            projections: vec![RunPlanProjectionV1 {
                schema: RunPlanProjectionSchemaV1 {
                    name: RUN_PLAN_PROJECTION_SCHEMA,
                    version: RUN_PLAN_PROJECTION_VERSION,
                },
                derived_from: "run-1/physical.executed".into(),
                completeness: PlanCompleteness::Complete,
                roots: vec!["node-0".into()],
                nodes: vec![RunPlanProjectionNodeV1 {
                    id: "node-0".into(),
                    native_kind: "CoalescePartitionsExec".into(),
                    native_label: AWKWARD.into(),
                    attributes: Vec::new(),
                    operator_instance_id: Some(0),
                    shortfalls: Vec::new(),
                }],
                edges: Vec::new(),
                warnings: Vec::new(),
            }],
            warnings: Vec::new(),
        }
    }

    fn observation(position: u32, value: ObservedValueV1) -> RunEvidenceRecordV1<'static> {
        RunEvidenceRecordV1::Observation {
            instance: 0,
            position,
            name: "repeated",
            metric_type: MetricTypeV1::Dev,
            category: None,
            partition: None,
            labels: Vec::new(),
            native_display: AWKWARD,
            value,
        }
    }

    #[test]
    fn all_native_variants_and_non_custom_summaries_keep_exact_value_fields() {
        let cases = [
            (
                ObservedValueV1::OutputRows { count: BIG.into() },
                SummaryValueV1::OutputRows { count: BIG.into() },
                json!({"variant":"outputRows","count":BIG}),
            ),
            (
                ObservedValueV1::ElapsedCompute { nanos: BIG.into() },
                SummaryValueV1::ElapsedCompute { nanos: BIG.into() },
                json!({"variant":"elapsedCompute","nanos":BIG}),
            ),
            (
                ObservedValueV1::SpillCount { count: BIG.into() },
                SummaryValueV1::SpillCount { count: BIG.into() },
                json!({"variant":"spillCount","count":BIG}),
            ),
            (
                ObservedValueV1::SpilledBytes { count: BIG.into() },
                SummaryValueV1::SpilledBytes { count: BIG.into() },
                json!({"variant":"spilledBytes","count":BIG}),
            ),
            (
                ObservedValueV1::OutputBytes { count: BIG.into() },
                SummaryValueV1::OutputBytes { count: BIG.into() },
                json!({"variant":"outputBytes","count":BIG}),
            ),
            (
                ObservedValueV1::OutputBatches { count: BIG.into() },
                SummaryValueV1::OutputBatches { count: BIG.into() },
                json!({"variant":"outputBatches","count":BIG}),
            ),
            (
                ObservedValueV1::SpilledRows { count: BIG.into() },
                SummaryValueV1::SpilledRows { count: BIG.into() },
                json!({"variant":"spilledRows","count":BIG}),
            ),
            (
                ObservedValueV1::CurrentMemoryUsage { gauge: BIG.into() },
                SummaryValueV1::CurrentMemoryUsage { gauge: BIG.into() },
                json!({"variant":"currentMemoryUsage","gauge":BIG}),
            ),
            (
                ObservedValueV1::Count { count: BIG.into() },
                SummaryValueV1::Count { count: BIG.into() },
                json!({"variant":"count","count":BIG}),
            ),
            (
                ObservedValueV1::Gauge { gauge: BIG.into() },
                SummaryValueV1::Gauge { gauge: BIG.into() },
                json!({"variant":"gauge","gauge":BIG}),
            ),
            (
                ObservedValueV1::PeakMemoryUsage { gauge: BIG.into() },
                SummaryValueV1::PeakMemoryUsage { gauge: BIG.into() },
                json!({"variant":"peakMemoryUsage","gauge":BIG}),
            ),
            (
                ObservedValueV1::Time { nanos: BIG.into() },
                SummaryValueV1::Time { nanos: BIG.into() },
                json!({"variant":"time","nanos":BIG}),
            ),
            (
                ObservedValueV1::StartTimestamp {
                    timestamp: Some("1970-01-01T00:00:00.000000000Z".into()),
                },
                SummaryValueV1::StartTimestamp {
                    timestamp: Some("1970-01-01T00:00:00.000000000Z".into()),
                },
                json!({"variant":"startTimestamp","timestamp":"1970-01-01T00:00:00.000000000Z"}),
            ),
            (
                ObservedValueV1::EndTimestamp {
                    timestamp: Some("2026-10-17T01:02:03.123456789Z".into()),
                },
                SummaryValueV1::EndTimestamp {
                    timestamp: Some("2026-10-17T01:02:03.123456789Z".into()),
                },
                json!({"variant":"endTimestamp","timestamp":"2026-10-17T01:02:03.123456789Z"}),
            ),
            (
                ObservedValueV1::PruningMetrics {
                    pruned: BIG.into(),
                    matched: "2".into(),
                    fully_matched: "3".into(),
                },
                SummaryValueV1::PruningMetrics {
                    pruned: BIG.into(),
                    matched: "2".into(),
                    fully_matched: "3".into(),
                },
                json!({"variant":"pruningMetrics","pruned":BIG,"matched":"2","fullyMatched":"3"}),
            ),
            (
                ObservedValueV1::Ratio {
                    part: BIG.into(),
                    total: "18446744073709551615".into(),
                    merge_strategy: RatioMergeStrategyV1::AddPartAddTotal,
                    display_raw_values: true,
                },
                SummaryValueV1::Ratio {
                    part: BIG.into(),
                    total: "18446744073709551615".into(),
                    merge_strategy: RatioMergeStrategyV1::AddPartAddTotal,
                    display_raw_values: true,
                },
                json!({"variant":"ratio","part":BIG,"total":"18446744073709551615","mergeStrategy":"addPartAddTotal","displayRawValues":true}),
            ),
        ];
        assert_eq!(cases.len(), 16);
        for (observed, summary, expected) in cases {
            assert_eq!(serde_json::to_value(&observed).unwrap(), expected);
            assert_eq!(serde_json::to_value(&summary).unwrap(), expected);
            let record = serde_json::to_value(observation(0, observed)).unwrap();
            assert_eq!(record["value"], expected);
            assert_eq!(record["nativeDisplay"], AWKWARD);
        }
        let custom = serde_json::to_value(observation(1, ObservedValueV1::Custom)).unwrap();
        assert_eq!(custom["value"], json!({"variant":"custom"}));
        assert_eq!(custom["nativeDisplay"], AWKWARD);
    }

    #[test]
    fn unrecorded_timestamps_and_times_are_distinct_from_epoch_zero() {
        for value in [
            ObservedValueV1::StartTimestamp { timestamp: None },
            ObservedValueV1::EndTimestamp { timestamp: None },
        ] {
            let value = serde_json::to_value(value).unwrap();
            assert!(value.as_object().unwrap().contains_key("timestamp"));
            assert!(value["timestamp"].is_null());
        }
        assert_eq!(
            serde_json::to_value(ObservedValueV1::Time { nanos: "0".into() }).unwrap(),
            json!({"variant":"time","nanos":"0"})
        );
        assert_eq!(
            serde_json::to_value(ObservedValueV1::StartTimestamp {
                timestamp: Some("1970-01-01T00:00:00.000000000Z".into())
            })
            .unwrap(),
            json!({"variant":"startTimestamp","timestamp":"1970-01-01T00:00:00.000000000Z"})
        );
        let summary = serde_json::to_value(RunEvidenceRecordV1::Summary {
            instance: 0,
            name: "elapsed_compute",
            metric_type: MetricTypeV1::Summary,
            rule: SummaryRuleV1::Sum,
            sources: vec![0, 1, 2],
            recorded: Some(1),
            native_display: "7ns",
            value: SummaryValueV1::ElapsedCompute { nanos: "7".into() },
        })
        .unwrap();
        // DataFusion aggregates source Times [0, 0, 5] as [1, 1, 5]. The
        // record states that engine result and the separate recorded count.
        assert_eq!(summary["value"]["nanos"], "7");
        assert_eq!(summary["recorded"], 1);
        assert_eq!(summary["nativeDisplay"], "7ns");
    }

    #[test]
    fn every_ratio_merge_strategy_and_display_choice_is_preserved() {
        for (strategy, tag) in [
            (RatioMergeStrategyV1::AddPartAddTotal, "addPartAddTotal"),
            (RatioMergeStrategyV1::AddPartSetTotal, "addPartSetTotal"),
            (RatioMergeStrategyV1::SetPartAddTotal, "setPartAddTotal"),
        ] {
            for display in [false, true] {
                let value = serde_json::to_value(ObservedValueV1::Ratio {
                    part: BIG.into(),
                    total: "18446744073709551615".into(),
                    merge_strategy: strategy,
                    display_raw_values: display,
                })
                .unwrap();
                assert_eq!(value["part"], BIG);
                assert_eq!(value["total"], "18446744073709551615");
                assert_eq!(value["mergeStrategy"], tag);
                assert_eq!(value["displayRawValues"], display);
            }
        }
    }

    #[test]
    fn engine_partition_counts_are_decimal_strings_and_partition_ids_are_wide_json_integers() {
        let operator = serde_json::to_value(RunEvidenceRecordV1::Operator {
            instance: 0,
            native_kind: "SyntheticExec",
            native_label: "SyntheticExec",
            implicit: false,
            output_partitions: "18446744073709551615".into(),
            metrics: OperatorMetricsV1::Exposed,
            observations: 1,
            parents: Vec::new(),
        })
        .unwrap();
        assert_eq!(operator["outputPartitions"], "18446744073709551615");
        let observation = serde_json::to_value(RunEvidenceRecordV1::Observation {
            instance: 0,
            position: 0,
            name: "output_rows",
            metric_type: MetricTypeV1::Summary,
            category: Some(MetricCategoryV1::Rows),
            partition: Some(4_294_967_297),
            labels: Vec::new(),
            native_display: BIG,
            value: ObservedValueV1::OutputRows { count: BIG.into() },
        })
        .unwrap();
        assert_eq!(observation["partition"], 4_294_967_297_u64);
        assert_eq!(observation["value"]["count"], BIG);
    }

    #[test]
    fn duplicate_observations_and_ordered_repeated_labels_are_not_collapsed_or_cut() {
        let long = "名字🌒".repeat(1024);
        // Every value is distinct and the names repeat out of step with the
        // list's length, so a reorder, a reversal or a collapse of the
        // repeated names each changes what is encoded.
        let names = (0..19)
            .map(|index| {
                if index % 3 == 0 {
                    "repeated".to_owned()
                } else {
                    format!("{long}-{index}")
                }
            })
            .collect::<Vec<_>>();
        let values = (0..19)
            .map(|index| format!("{index}:{long}"))
            .collect::<Vec<_>>();
        let labels = names
            .iter()
            .zip(&values)
            .map(|(name, value)| MetricLabelV1 { name, value })
            .collect::<Vec<_>>();
        let mut records = Vec::new();
        for position in 0..70 {
            records.push(
                serde_json::to_value(RunEvidenceRecordV1::Observation {
                    instance: 4000,
                    position,
                    name: &long,
                    metric_type: MetricTypeV1::Summary,
                    category: Some(MetricCategoryV1::Uncategorized),
                    partition: Some(0),
                    labels: labels.clone(),
                    native_display: &long,
                    value: ObservedValueV1::Custom,
                })
                .unwrap(),
            );
        }
        assert_eq!(records.len(), 70);
        for (position, record) in records.iter().enumerate() {
            assert_eq!(record["instance"], 4000);
            assert_eq!(record["position"], position);
            assert_eq!(record["name"], long);
            assert_eq!(record["nativeDisplay"], long);
            assert_eq!(record["partition"], 0);
            let encoded = record["labels"].as_array().unwrap();
            assert_eq!(encoded.len(), 19);
            for (index, label) in encoded.iter().enumerate() {
                assert_eq!(
                    label,
                    &json!({"name": names[index], "value": values[index]})
                );
            }
            assert_eq!(
                encoded
                    .iter()
                    .filter(|label| label["name"] == "repeated")
                    .count(),
                7
            );
            assert_ne!(
                encoded[0], encoded[3],
                "repeated names keep their own values"
            );
        }
    }

    #[test]
    fn all_record_kinds_remain_single_ndjson_lines_with_awkward_source_strings() {
        let producer = RunPlanProducerV1 {
            namespace: "datafusion",
            engine_version: "55.1.0",
        };
        let warnings = [AWKWARD.to_owned()];
        let artifact = artifact();
        let records = [
            RunEvidenceRecordV1::Head {
                schema_version: RUN_EVIDENCE_SCHEMA_V1,
                run_id: "job-1",
                sql: AWKWARD,
                target_revision: "revision-1",
                engine_version: "55.1.0",
                capture_profile: QueryCaptureProfileV1 {
                    runtime_metrics: RuntimeMetricsCapture::Off,
                },
                plan: PlanEvidenceHeadV1 {
                    schema_version: 1,
                    producer,
                    limits: RunPlanEvidenceLimitsV1::PRODUCTION,
                    warnings: &warnings,
                },
            },
            RunEvidenceRecordV1::PlanPhase {
                artifact: &artifact,
            },
            RunEvidenceRecordV1::Operator {
                instance: 0,
                native_kind: "CoalescePartitionsExec",
                native_label: AWKWARD,
                implicit: true,
                output_partitions: "1".into(),
                metrics: OperatorMetricsV1::Exposed,
                observations: 1,
                parents: vec![
                    OperatorParentV1 {
                        parent: 1,
                        input: 0,
                    },
                    OperatorParentV1 {
                        parent: 1,
                        input: 1,
                    },
                ],
            },
            observation(0, ObservedValueV1::Custom),
            RunEvidenceRecordV1::Summary {
                instance: 0,
                name: AWKWARD,
                metric_type: MetricTypeV1::Summary,
                rule: SummaryRuleV1::Earliest,
                sources: vec![0],
                recorded: Some(0),
                native_display: AWKWARD,
                value: SummaryValueV1::StartTimestamp { timestamp: None },
            },
            RunEvidenceRecordV1::End {
                plan_phases: RUN_PLAN_PHASE_COUNT_V1,
                operator_instances: 1,
                observations: 1,
                summaries: 1,
            },
        ];
        let mut segment = Vec::new();
        for record in &records {
            let start = segment.len();
            serde_json::to_writer(&mut segment, record).unwrap();
            assert!(segment[start..].iter().all(|byte| *byte >= 0x20));
            segment.push(b'\n');
        }
        let lines = segment
            .split(|byte| *byte == b'\n')
            .filter(|line| !line.is_empty())
            .map(|line| serde_json::from_slice::<Value>(line).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(
            lines
                .iter()
                .map(|line| line["record"].as_str().unwrap())
                .collect::<Vec<_>>(),
            [
                "head",
                "planPhase",
                "operator",
                "observation",
                "summary",
                "end"
            ]
        );
        assert_eq!(lines[0]["sql"], AWKWARD);
        assert_eq!(lines[1]["artifact"]["raw"]["text"], AWKWARD);
        assert_eq!(
            lines[1]["artifact"]["projections"][0]["nodes"][0]["operatorInstanceId"],
            0
        );
        assert_eq!(
            lines[1]["artifact"]["projections"][0]["schema"],
            json!({"name":"prisena.operator-graph","version":2})
        );
        assert_eq!(lines[2]["nativeLabel"], AWKWARD);
        assert_eq!(
            lines[2]["parents"],
            json!([{"parent":1,"input":0},{"parent":1,"input":1}])
        );
        assert_eq!(lines[3]["nativeDisplay"], AWKWARD);
        assert!(lines[3].get("category").is_none());
        assert!(lines[3].get("partition").is_none());
        assert_eq!(lines[4]["nativeDisplay"], AWKWARD);
        assert_eq!(lines[5]["observations"], 1);
    }

    #[test]
    fn new_schema_keeps_the_legacy_metric_model_and_caps_out_of_the_segment() {
        let schema = serde_json::to_value(schemars::schema_for!(RunEvidenceRecordV1)).unwrap();
        let text = serde_json::to_string(&schema).unwrap();
        for legacy in [
            "RunMetric",
            "PlanMetricLabel",
            "maxMetricsPerNode",
            "maxMetricLabels",
            "maxMetricNameBytes",
            "maxMetricValueBytes",
            "metricLabelNameBytes",
            "metricLabelValueBytes",
        ] {
            assert!(
                !text.contains(legacy),
                "new segment includes legacy contract {legacy}"
            );
        }
        let limits = serde_json::to_value(RunPlanEvidenceLimitsV1::PRODUCTION).unwrap();
        assert_eq!(limits["maxRawBytes"], 1_048_576);
        assert_eq!(limits["maxNodes"], 2048);
        assert_eq!(
            schema["definitions"]["RunPlanProjectionSchemaV1"]["properties"]["version"]["const"],
            2
        );
        let observations = &schema["definitions"]["ObservedValueV1"]["oneOf"];
        let summaries = &schema["definitions"]["SummaryValueV1"]["oneOf"];
        assert_eq!(observations.as_array().unwrap().len(), 17);
        assert_eq!(summaries.as_array().unwrap().len(), 16);
        assert!(!serde_json::to_string(summaries).unwrap().contains("custom"));
    }

    /// Every string and collection of the head and the plan phases has a
    /// static cap, so the plan half of a segment is bounded outside the
    /// per-Run budget. Constant strings and references are capped where
    /// their own definitions are checked.
    #[test]
    fn plan_half_strings_and_collections_have_static_caps() {
        fn check(scope: &str, schema: &Value) {
            let Some(properties) = schema["properties"].as_object() else {
                panic!("{scope} is not an object schema");
            };
            for (name, property) in properties {
                if property.get("$ref").is_some() || property.get("const").is_some() {
                    continue;
                }
                let types = match &property["type"] {
                    Value::String(single) => vec![single.as_str()],
                    Value::Array(several) => several.iter().filter_map(Value::as_str).collect(),
                    _ => Vec::new(),
                };
                if types.contains(&"string") && property.get("enum").is_none() {
                    assert!(
                        property.get("maxLength").is_some(),
                        "{scope}.{name} has no maxLength"
                    );
                }
                if types.contains(&"array") {
                    assert!(
                        property.get("maxItems").is_some(),
                        "{scope}.{name} has no maxItems"
                    );
                    let items = &property["items"];
                    if items["type"] == "string" {
                        assert!(
                            items.get("maxLength").is_some(),
                            "{scope}.{name}[] has no maxLength"
                        );
                    }
                }
            }
        }
        let schema = serde_json::to_value(schemars::schema_for!(RunEvidenceRecordV1)).unwrap();
        let head = schema["oneOf"]
            .as_array()
            .unwrap()
            .iter()
            .find(|variant| variant["properties"]["record"]["enum"] == json!(["head"]))
            .expect("the head variant");
        check("head", head);
        for definition in [
            "PlanEvidenceHeadV1",
            "RunPlanProducerV1",
            "RunPlanArtifactV1",
            "RunPlanPhaseV1",
            "RawPlanEvidence",
            "RunPlanProjectionV1",
            "RunPlanProjectionNodeV1",
            "RunPlanNodeAttributeV1",
            "RunPlanProjectionEdgeV1",
            "RunPlanNodeShortfallV1",
        ] {
            check(definition, &schema["definitions"][definition]);
        }
        let artifact = &schema["definitions"]["RunPlanArtifactV1"]["properties"];
        assert_eq!(artifact["projections"]["minItems"], 1);
        assert_eq!(
            artifact["projections"]["maxItems"],
            MAX_RUN_PLAN_PROJECTIONS_V1
        );
        let end = schema["oneOf"]
            .as_array()
            .unwrap()
            .iter()
            .find(|variant| variant["properties"]["record"]["enum"] == json!(["end"]))
            .expect("the end variant");
        // A segment holds at most the four phases; one may hold fewer when
        // its envelope names a phase not kept.
        assert_eq!(
            end["properties"]["planPhases"]["maximum"].as_f64(),
            Some(4.0)
        );
        assert_eq!(
            end["properties"]["planPhases"]["minimum"].as_f64(),
            Some(0.0)
        );
    }

    /// The longest identity the Query executor can draw fits the cap: a
    /// maximal Run identity, the longest phase and the last projection node.
    #[test]
    fn plan_identity_cap_holds_the_longest_scoped_node_identity() {
        let run = "r".repeat(MAX_IDENTITY_CHARS);
        let longest = RUN_PLAN_PHASES_V1
            .iter()
            .map(|phase| phase.native_id.len())
            .max()
            .unwrap();
        let node = format!(
            "{run}/plan/{}/node/{}",
            "p".repeat(longest),
            MAX_PLAN_NODES - 1
        );
        assert!(node.chars().count() <= MAX_RUN_PLAN_IDENTITY_CHARS);
        for (order, phase) in RUN_PLAN_PHASES_V1.iter().enumerate() {
            assert_eq!(usize::from(phase.order), order);
        }
        assert_eq!(RUN_PLAN_PHASE_COUNT_V1, 4);
    }
}
