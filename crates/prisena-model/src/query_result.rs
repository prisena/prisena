//! The Query Run result frame (ADR-0155 decision 4): the private request a
//! Query operation accepts, the JSON header of its tabular frame
//! (`prisena-query-run-result-v2`) and the plan evidence the header restates.
//!
//! The Worker's shared Query executor fills these from one DataFusion
//! execution (`prisena-query`); the frontend decodes the header with the
//! validator generated from the same types. The static maxima below are the
//! plan evidence's production limits, which the evidence also states in its
//! own `limits`; the frontend holds each artifact to the stated limits.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::DataTypeFamily;
use crate::document::{MAX_QUERY_TABLES, QUERY_TABLE_NAME_PATTERN};
use crate::wire::NON_EMPTY_PATTERN;

/// `schemaVersion` of a Query Run frame header.
pub const QUERY_RUN_RESULT_SCHEMA_V2: &str = "prisena-query-run-result-v2";
/// `schema.name` of an operator-graph projection.
pub const OPERATOR_GRAPH_SCHEMA: &str = "prisena.operator-graph";
/// The only plan text media type.
pub const PLAN_TEXT_MEDIA_TYPE: &str = "text/plain";

/// Columns one Query frame may describe.
pub const MAX_RESULT_COLUMNS: usize = 4_096;
/// Batch summaries one Query frame may carry.
pub const MAX_BATCH_SUMMARIES: usize = 4_096;
/// Observed engine options one Query frame may carry.
pub const MAX_OBSERVED_OPTIONS: usize = 1_024;
/// Session tables one Query frame may name: `data` and the tables beside it.
pub const MAX_RUN_TABLES: usize = 1 + MAX_QUERY_TABLES;
/// Characters of a run, revision, batch or option identity.
pub const MAX_IDENTITY_CHARS: usize = 256;
/// Characters of a Query's SQL.
pub const MAX_SQL_CHARS: usize = 1024 * 1024;
/// Characters of an engine version.
pub const MAX_ENGINE_VERSION_CHARS: usize = 96;
/// Characters of a column type, option value or option description.
pub const MAX_DESCRIPTION_CHARS: usize = 4_096;
/// Rows one Query frame may retain.
pub const MAX_RETAINED_ROWS: u64 = 100_000;
/// Characters one retained top-level string or binary cell may keep.
pub const MAX_CELL_CHARACTERS: u64 = 65_536;
/// The contract ceiling of one private result.
pub const MAX_RESULT_PAYLOAD_BYTES: u64 = 64 * 1024 * 1024;

/// Plan artifacts one Run may carry.
pub const MAX_PLAN_ARTIFACTS: usize = 4;
/// UTF-8 bytes of one artifact's native plan text.
pub const MAX_PLAN_RAW_BYTES: usize = 1_048_576;
/// Nodes of one operator-graph projection.
pub const MAX_PLAN_NODES: usize = 2_048;
/// Edges of one operator-graph projection.
pub const MAX_PLAN_EDGES: usize = 4_096;
/// UTF-8 bytes of an operator kind.
pub const MAX_NODE_KIND_BYTES: usize = 256;
/// UTF-8 bytes of an operator label.
pub const MAX_NODE_LABEL_BYTES: usize = 4_096;
/// Attributes of one operator.
pub const MAX_NODE_ATTRIBUTES: usize = 16;
/// UTF-8 bytes of an attribute name.
pub const MAX_ATTRIBUTE_NAME_BYTES: usize = 128;
/// UTF-8 bytes of an attribute value.
pub const MAX_ATTRIBUTE_VALUE_BYTES: usize = 4_096;
/// Metrics of one operator.
pub const MAX_NODE_METRICS: usize = 64;
/// UTF-8 bytes of a metric name.
pub const MAX_METRIC_NAME_BYTES: usize = 256;
/// UTF-8 bytes of a metric value.
pub const MAX_METRIC_VALUE_BYTES: usize = 512;
/// Labels of one metric.
pub const MAX_METRIC_LABELS: usize = 16;
/// UTF-8 bytes of a metric label name.
pub const MAX_METRIC_LABEL_NAME_BYTES: usize = 128;
/// UTF-8 bytes of a metric label value.
pub const MAX_METRIC_LABEL_VALUE_BYTES: usize = 512;
/// Warnings of one evidence, artifact or projection scope.
pub const MAX_WARNINGS_PER_SCOPE: usize = 16;
/// One aggregate per closed shortfall kind on a captured operator.
pub const MAX_NODE_SHORTFALLS: usize = 14;

crate::constant_schemas! {
    /// The constant `schemaVersion` of a [`QueryRunResultHeaderV2`].
    query_run_result_schema = QUERY_RUN_RESULT_SCHEMA_V2;
    /// The constant `schema.name` of a [`PlanProjection`].
    operator_graph_schema = OPERATOR_GRAPH_SCHEMA;
    /// The constant `mediaType` of a [`NativePlanEvidence`].
    plan_text_media_type = PLAN_TEXT_MEDIA_TYPE;
}

/// The constant `1`: a plan evidence or projection schema version.
fn version_one(_: &mut schemars::r#gen::SchemaGenerator) -> schemars::schema::Schema {
    schemars::schema::SchemaObject {
        instance_type: Some(schemars::schema::InstanceType::Integer.into()),
        const_value: Some(1.into()),
        ..Default::default()
    }
    .into()
}

/// The constant `true`: native plan text is authoritative evidence.
fn always_true(_: &mut schemars::r#gen::SchemaGenerator) -> schemars::schema::Schema {
    schemars::schema::SchemaObject {
        instance_type: Some(schemars::schema::InstanceType::Boolean.into()),
        const_value: Some(true.into()),
        ..Default::default()
    }
    .into()
}

/// The one private request every Query operation accepts: the Run Input the
/// Workbench froze when it submitted the Run (ADR-0180 decision 5).
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct QueryRequestV1 {
    pub sql: String,
    pub capture_profile: QueryCaptureProfileV1,
}

/// What a Run asks Prisena to capture beside its Results (ADR-0180 decision 9).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct QueryCaptureProfileV1 {
    pub runtime_metrics: RuntimeMetricsCapture,
}

/// Whether Prisena collects the engine's runtime metrics for one Run. An
/// enumeration rather than a flag, so a capture depth can be added later.
/// `off` stops Prisena's own capture only: nothing traverses, freezes,
/// formats or keeps runtime metrics, and the engine's own counters still run.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum RuntimeMetricsCapture {
    #[default]
    Collect,
    Off,
}

/// One result column: the Arrow field's name, its exact type label and the
/// family classified from the Arrow type (never from the label). A Query
/// frame and a `rows` window describe their columns alike.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResultColumn {
    #[schemars(length(max = "MAX_IDENTITY_CHARS"))]
    pub name: String,
    #[serde(rename = "type")]
    #[schemars(length(min = 1, max = "MAX_DESCRIPTION_CHARS"))]
    pub data_type: String,
    pub type_family: DataTypeFamily,
}

/// One produced record batch, summarized.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ArrowBatchSummary {
    #[schemars(regex = "NON_EMPTY_PATTERN", length(max = "MAX_IDENTITY_CHARS"))]
    pub id: String,
    pub partition: usize,
    pub sequence: usize,
    pub rows: usize,
    pub columns: usize,
    pub logical_bytes: usize,
    pub allocation_bytes: usize,
    pub null_count: usize,
    #[schemars(regex = "NON_EMPTY_PATTERN", length(max = "MAX_IDENTITY_CHARS"))]
    pub schema_fingerprint: String,
    #[schemars(regex = "NON_EMPTY_PATTERN", length(max = "MAX_IDENTITY_CHARS"))]
    pub layout_signature: String,
}

/// One engine configuration entry the executing Worker observed.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ObservedEngineOption {
    #[schemars(regex = "NON_EMPTY_PATTERN", length(max = "MAX_IDENTITY_CHARS"))]
    pub key: String,
    #[schemars(default, length(max = "MAX_DESCRIPTION_CHARS"))]
    pub value: Option<String>,
    #[schemars(length(max = "MAX_DESCRIPTION_CHARS"))]
    pub description: String,
}

/// What bounded the retained rows of one Query Run.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct QueryRunCoverage {
    pub total_rows: u64,
    #[schemars(range(max = "MAX_RETAINED_ROWS"))]
    pub retained_rows: u64,
    pub total_batches: u64,
    pub retained_batch_summaries: u64,
    pub row_limit: u64,
    #[schemars(range(min = 1, max = "MAX_CELL_CHARACTERS"))]
    pub cell_character_limit: u64,
    pub truncated_cells: u64,
    #[schemars(range(min = 1, max = "MAX_RESULT_PAYLOAD_BYTES"))]
    pub payload_limit_bytes: u64,
    /// More rows were produced than the row bound retains.
    pub row_limited: bool,
    /// Rows were dropped at the encoded payload bound.
    pub byte_limited: bool,
}

/// The JSON header of one Query Run frame. It borrows the execution output,
/// so the Worker encodes it without copying the plan evidence.
#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct QueryRunResultHeaderV2<'a> {
    /// [`QUERY_RUN_RESULT_SCHEMA_V2`].
    #[schemars(schema_with = "query_run_result_schema")]
    pub schema_version: &'static str,
    /// The Worker-local Job identity; the frontend requires the accepted one.
    #[schemars(regex = "NON_EMPTY_PATTERN", length(max = "MAX_IDENTITY_CHARS"))]
    pub run_id: &'a str,
    /// The accepted statement, restated.
    #[schemars(length(max = "MAX_SQL_CHARS"))]
    pub sql: &'a str,
    /// The Session's source Revision, restated.
    #[schemars(regex = "NON_EMPTY_PATTERN", length(max = "MAX_IDENTITY_CHARS"))]
    pub target_revision: &'a str,
    /// The Session tables the statement's plan reads, subqueries included:
    /// `data` first when it reads it, then the tables beside it in the order
    /// the plugin registers them. Empty when it reads none, such as
    /// `SELECT 1` or a read of `information_schema` alone.
    #[schemars(
        length(max = "MAX_RUN_TABLES"),
        inner(regex = "QUERY_TABLE_NAME_PATTERN")
    )]
    pub tables: &'a [String],
    #[schemars(regex = "NON_EMPTY_PATTERN", length(max = "MAX_ENGINE_VERSION_CHARS"))]
    pub engine_version: &'static str,
    pub plan_evidence: &'a PlanEvidence,
    /// One per Arrow field, in schema order.
    #[schemars(length(max = "MAX_RESULT_COLUMNS"))]
    pub columns: &'a [ResultColumn],
    #[schemars(length(max = "MAX_BATCH_SUMMARIES"))]
    pub batches: &'a [ArrowBatchSummary],
    #[schemars(length(max = "MAX_OBSERVED_OPTIONS"))]
    pub observed_engine_options: &'a [ObservedEngineOption],
    pub coverage: QueryRunCoverage,
}

/// Versioned plan evidence of one terminal execution run. The limits apply
/// to the plan evidence only, not to the complete result.
#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PlanEvidence {
    #[schemars(schema_with = "version_one")]
    pub schema_version: u16,
    pub producer: PlanProducer,
    pub limits: PlanEvidenceLimits,
    #[schemars(length(max = "MAX_PLAN_ARTIFACTS"))]
    pub artifacts: Vec<PlanArtifact>,
    #[schemars(length(max = "MAX_WARNINGS_PER_SCOPE"))]
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PlanProducer {
    pub namespace: &'static str,
    pub engine_version: &'static str,
}

/// The plan evidence limits the producer applied.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PlanEvidenceLimits {
    pub max_artifacts: usize,
    pub max_raw_bytes: usize,
    pub max_nodes: usize,
    pub max_edges: usize,
    pub max_node_kind_bytes: usize,
    pub max_node_label_bytes: usize,
    pub max_attributes_per_node: usize,
    pub max_attribute_name_bytes: usize,
    pub max_attribute_value_bytes: usize,
    pub max_metrics_per_node: usize,
    pub max_metric_name_bytes: usize,
    pub max_metric_value_bytes: usize,
    pub max_metric_labels: usize,
    pub max_metric_label_name_bytes: usize,
    pub max_metric_label_value_bytes: usize,
    pub max_warnings_per_scope: usize,
}

impl PlanEvidenceLimits {
    /// The limits every production Run applies.
    pub const PRODUCTION: Self = Self {
        max_artifacts: MAX_PLAN_ARTIFACTS,
        max_raw_bytes: MAX_PLAN_RAW_BYTES,
        max_nodes: MAX_PLAN_NODES,
        max_edges: MAX_PLAN_EDGES,
        max_node_kind_bytes: MAX_NODE_KIND_BYTES,
        max_node_label_bytes: MAX_NODE_LABEL_BYTES,
        max_attributes_per_node: MAX_NODE_ATTRIBUTES,
        max_attribute_name_bytes: MAX_ATTRIBUTE_NAME_BYTES,
        max_attribute_value_bytes: MAX_ATTRIBUTE_VALUE_BYTES,
        max_metrics_per_node: MAX_NODE_METRICS,
        max_metric_name_bytes: MAX_METRIC_NAME_BYTES,
        max_metric_value_bytes: MAX_METRIC_VALUE_BYTES,
        max_metric_labels: MAX_METRIC_LABELS,
        max_metric_label_name_bytes: MAX_METRIC_LABEL_NAME_BYTES,
        max_metric_label_value_bytes: MAX_METRIC_LABEL_VALUE_BYTES,
        max_warnings_per_scope: MAX_WARNINGS_PER_SCOPE,
    };
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PlanArtifact {
    #[schemars(regex = "NON_EMPTY_PATTERN")]
    pub artifact_id: String,
    pub phase: PlanPhase,
    pub execution_binding: ExecutionBinding,
    pub availability: ArtifactAvailability,
    pub raw: NativePlanEvidence,
    pub projections: Vec<PlanProjection>,
    #[schemars(length(max = "MAX_WARNINGS_PER_SCOPE"))]
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PlanPhase {
    #[schemars(regex = "NON_EMPTY_PATTERN")]
    pub native_id: &'static str,
    pub native_name: &'static str,
    pub order: u8,
    pub family: PlanPhaseFamily,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PlanPhaseFamily {
    Logical,
    Physical,
    Runtime,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum ExecutionBinding {
    PlanOnly,
    SameExecutionInstance,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum ArtifactAvailability {
    Available,
}

/// The authoritative native plan text, bounded in UTF-8 bytes.
#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RawPlanEvidence")]
pub struct NativePlanEvidence {
    #[schemars(schema_with = "plan_text_media_type")]
    pub media_type: &'static str,
    #[schemars(length(max = "MAX_PLAN_RAW_BYTES"))]
    pub text: String,
    #[schemars(schema_with = "always_true")]
    pub authoritative: bool,
    pub completeness: PlanCompleteness,
    pub original_bytes: usize,
    pub captured_bytes: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PlanCompleteness {
    Complete,
    Truncated,
}

/// A bounded operator graph built directly from the engine's plan objects.
#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PlanProjection {
    pub schema: PlanProjectionSchema,
    pub derived_from: String,
    pub completeness: PlanCompleteness,
    #[schemars(length(max = "MAX_PLAN_NODES"))]
    pub roots: Vec<String>,
    #[schemars(length(max = "MAX_PLAN_NODES"))]
    pub nodes: Vec<PlanProjectionNode>,
    #[schemars(length(max = "MAX_PLAN_EDGES"))]
    pub edges: Vec<PlanProjectionEdge>,
    #[schemars(length(max = "MAX_WARNINGS_PER_SCOPE"))]
    pub warnings: Vec<String>,
}

#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PlanProjectionSchema {
    #[schemars(schema_with = "operator_graph_schema")]
    pub name: &'static str,
    #[schemars(schema_with = "version_one")]
    pub version: u16,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PlanProjectionNode {
    pub id: String,
    pub native_kind: String,
    pub native_label: String,
    #[schemars(length(max = "MAX_NODE_ATTRIBUTES"))]
    pub attributes: Vec<PlanNodeAttribute>,
    #[schemars(length(max = "MAX_NODE_METRICS"))]
    pub metrics: Vec<RunMetric>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(length(max = "MAX_NODE_SHORTFALLS"))]
    pub shortfalls: Vec<PlanNodeShortfall>,
}

/// Producer-measured omissions on this node, aggregated by kind. Byte kinds
/// sum omitted UTF-8 bytes; metricLabels sums labels of retained metrics only.
/// Nodes counts only observed pending roots, never unseen descendants.
#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PlanNodeShortfall {
    pub kind: PlanNodeShortfallKind,
    pub limit: usize,
    pub omitted: usize,
    pub at_least: bool,
    /// Indices into this projection's verbatim, bounded warnings. Empty when
    /// the scope's warning cap excluded the original warning.
    #[schemars(length(max = "MAX_WARNINGS_PER_SCOPE"))]
    pub warning_indices: Vec<usize>,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PlanNodeShortfallKind {
    Nodes,
    Edges,
    Attributes,
    Metrics,
    MetricLabels,
    NodeKindBytes,
    NodeLabelBytes,
    AttributeNameBytes,
    AttributeValueBytes,
    MetricNameBytes,
    MetricValueBytes,
    MetricLabelNameBytes,
    MetricLabelValueBytes,
    EmbeddedSubqueries,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PlanNodeAttribute {
    pub name: String,
    pub value: String,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PlanProjectionEdge {
    pub source: String,
    pub target: String,
    pub kind: PlanEdgeKind,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PlanEdgeKind {
    Input,
}

/// One terminal operator metric.
#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RunMetric {
    #[schemars(regex = "NON_EMPTY_PATTERN")]
    pub name: String,
    pub value: String,
    pub unit: PlanMetricUnit,
    pub mode: PlanMetricMode,
    pub scope: PlanMetricScope,
    pub aggregation: PlanMetricAggregation,
    /// Present exactly for an `operatorPartition` metric.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub partition: Option<usize>,
    #[schemars(length(max = "MAX_METRIC_LABELS"))]
    pub labels: Vec<PlanMetricLabel>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PlanMetricUnit {
    Rows,
    Bytes,
    Nanoseconds,
    Count,
    Timestamp,
    Ratio,
    Native,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PlanMetricMode {
    Actual,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PlanMetricScope {
    Operator,
    OperatorPartition,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PlanMetricAggregation {
    EngineDefined,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PlanMetricLabel {
    pub name: String,
    pub value: String,
}
