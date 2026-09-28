import { operatorProjection } from "../src/components/plan/planModel";
import type {
  PlanArtifact,
  PlanCompleteness,
  PlanEvidence,
  PlanPhaseFamily,
  PlanProjection,
  PlanProjectionEdge,
  PlanProjectionNode,
  RunMetric,
} from "../src/types";

/**
 * An illustrative, hand-shaped DataFusion plan for plan-presentation tests:
 * a grouped aggregate over a 320-file scan with known operator kinds and
 * metrics. It is test data only; the Browser Mock and native Runs carry
 * the plan evidence the real Worker recorded.
 */

export const mockExecutedSql = `SELECT
  pickup_location.borough AS borough,
  date_trunc('day', pickup_at) AS pickup_day,
  count(*) AS trips,
  avg(trip_distance) AS avg_distance,
  approx_percentile_cont(fare_amount, 0.95) AS fare_p95
FROM data
WHERE pickup_at >= timestamp '2025-01-01'
  AND pickup_at < timestamp '2025-02-01'
GROUP BY 1, 2
ORDER BY trips DESC`;

const mockUnoptimizedLogicalPlan = `Sort: count(*) DESC NULLS FIRST
  Aggregate: groupBy=[[pickup_location.borough, date_trunc(Utf8("day"), pickup_at)]], aggr=[[count(*), avg(trip_distance), approx_percentile_cont(fare_amount, Float64(0.95))]]
    Filter: pickup_at >= TimestampMicrosecond(1735689600000000, Some("UTC")) AND pickup_at < TimestampMicrosecond(1738368000000000, Some("UTC"))
      TableScan: data`;

const mockLogicalPlan = `Sort: count(*) DESC NULLS FIRST
  Projection: pickup_location.borough AS borough, date_trunc(Utf8("day"), pickup_at) AS pickup_day, count(*) AS trips, avg(trip_distance) AS avg_distance, approx_percentile_cont(fare_amount, Float64(0.95)) AS fare_p95
    Aggregate: groupBy=[[pickup_location.borough, date_trunc(Utf8("day"), pickup_at)]], aggr=[[count(*), avg(trip_distance), approx_percentile_cont(fare_amount, Float64(0.95))]]
      Filter: pickup_at >= TimestampMicrosecond(1735689600000000, Some("UTC")) AND pickup_at < TimestampMicrosecond(1738368000000000, Some("UTC"))
        TableScan: data projection=[pickup_at, trip_distance, fare_amount, pickup_location.borough]`;

const mockPhysicalPlan = `SortPreservingMergeExec: [trips@3 DESC], fetch=None
  SortExec: expr=[trips@3 DESC], preserve_partitioning=true
    ProjectionExec: expr=[borough@0, pickup_day@1, count(*)@2 AS trips, avg(trip_distance)@3 AS avg_distance, approx_percentile_cont(fare_amount)@4 AS fare_p95]
      AggregateExec: mode=FinalPartitioned, gby=[borough@0, pickup_day@1]
        CoalesceBatchesExec: target_batch_size=8192
          RepartitionExec: partitioning=Hash([borough@0, pickup_day@1], 8), input_partitions=8
            AggregateExec: mode=Partial, gby=[borough@3, date_trunc(day, pickup_at@0)]
              FilterExec: pickup_at@0 >= 1735689600000000 AND pickup_at@0 < 1738368000000000
                DataSourceExec: file_groups={8 groups: 320 files}, projection=[pickup_at, trip_distance, fare_amount, pickup_location.borough], file_type=parquet`;

const mockMetricsPlan = `SortPreservingMergeExec  output_rows=1,200  elapsed_compute=3.8ms
  SortExec                 output_rows=1,200  spill_count=0  elapsed_compute=12.4ms
    ProjectionExec         output_rows=1,200  elapsed_compute=0.6ms
      AggregateExec        output_rows=1,200  peak_mem=6.4MiB  elapsed_compute=89.2ms
        CoalesceBatchesExec output_rows=38,104  elapsed_compute=5.2ms
          RepartitionExec  output_rows=38,104  send_time=18.7ms
            AggregateExec  output_rows=38,104  peak_mem=42.8MiB  elapsed_compute=228.1ms
              FilterExec   input_rows=128,420,916  output_rows=128,420,916  elapsed_compute=76.3ms
                DataSourceExec output_rows=128,420,916  bytes_scanned=9.14GiB  row_groups_pruned=0/320  elapsed_compute=1.37s`;

type MockPlanNode = Omit<PlanProjectionNode, "id">;

const logicalNodes: MockPlanNode[] = [
  { nativeKind: "Sort", nativeLabel: "Sort · count(*) DESC", attributes: [{ name: "nulls", value: "FIRST" }], metrics: [] },
  { nativeKind: "Projection", nativeLabel: "Projection · five result expressions", attributes: [{ name: "expressions", value: "5" }], metrics: [] },
  { nativeKind: "Aggregate", nativeLabel: "Aggregate · borough, pickup_day", attributes: [{ name: "groups", value: "2" }], metrics: [] },
  { nativeKind: "Filter", nativeLabel: "Filter · January 2025", attributes: [{ name: "predicate", value: "pickup_at >= 2025-01-01 AND pickup_at < 2025-02-01" }], metrics: [] },
  { nativeKind: "TableScan", nativeLabel: "TableScan · data", attributes: [{ name: "projection", value: "pickup_at, trip_distance, fare_amount, pickup_location.borough" }], metrics: [] },
];

const physicalNodeKinds = [
  "SortPreservingMergeExec",
  "SortExec",
  "ProjectionExec",
  "AggregateExec",
  "CoalesceBatchesExec",
  "RepartitionExec",
  "AggregateExec",
  "FilterExec",
  "DataSourceExec",
] as const;

const elapsedNanoseconds = [3_800_000, 12_400_000, 600_000, 89_200_000, 5_200_000, 18_700_000, 228_100_000, 76_300_000, 1_370_000_000];
const outputRows = [1_200, 1_200, 1_200, 1_200, 38_104, 38_104, 38_104, 128_420_916, 128_420_916];
const mockOutputSchema = `root
 |-- borough: utf8 (nullable = true)
 |-- pickup_day: timestamp[μs, tz=UTC] (nullable = true)
 |-- trips: int64 (nullable = false)
 |-- avg_distance: float64 (nullable = true)
 |-- fare_p95: float64 (nullable = true)`;

function physicalNodes(withMetrics: boolean): MockPlanNode[] {
  return physicalNodeKinds.map((nativeKind, index) => ({
    nativeKind,
    nativeLabel: index === 8 ? `${nativeKind} · data` : nativeKind,
    attributes: [
      { name: "inputCount", value: index === 8 ? "0" : "1" },
      { name: "outputFieldCount", value: "5" },
      { name: "outputSchema", value: mockOutputSchema },
      ...(index === 8
        ? [{ name: "file_type", value: "parquet" }, { name: "file_groups", value: "8 groups · 320 files" }]
        : []),
    ],
    metrics: withMetrics
      ? [
          planMetric({ name: index === 5 ? "repartition_time" : "elapsed_compute", value: String(elapsedNanoseconds[index]), unit: "nanoseconds" }),
          planMetric({ name: "output_rows", value: String(outputRows[index]), unit: "rows" }),
          ...(index === 8 ? [planMetric({ name: "bytes_scanned", value: "9814000000", unit: "bytes" })] : []),
        ]
      : [],
  }));
}

function mockPlanArtifact({
  nodes,
  ...artifact
}: Omit<PlanArtifactOptions, "projection"> & { nodes: MockPlanNode[] }): PlanArtifact {
  const projectedNodes = nodes.map((node, index) => ({ ...node, id: `${artifact.artifactId}/node/${index}` }));
  return planArtifact({
    ...artifact,
    projection: planProjection(
      projectedNodes,
      projectedNodes.slice(1).map((node, index) => planEdge(projectedNodes[index].id, node.id)),
      projectedNodes.length > 0 ? [projectedNodes[0].id] : [],
      { artifactId: artifact.artifactId },
    ),
  });
}

export const mockPlanEvidence: PlanEvidence = {
  schemaVersion: 1,
  origin: "browserMock",
  contract: "structured",
  producer: { namespace: "datafusion", engineVersion: "54.1.0" },
  limits: {
    maxArtifacts: 4,
    maxRawBytes: 1_048_576,
    maxNodes: 2_048,
    maxEdges: 4_096,
    maxNodeKindBytes: 256,
    maxNodeLabelBytes: 4_096,
    maxAttributesPerNode: 16,
    maxAttributeNameBytes: 128,
    maxAttributeValueBytes: 4_096,
    maxMetricsPerNode: 64,
    maxMetricNameBytes: 256,
    maxMetricValueBytes: 512,
    maxMetricLabels: 16,
    maxMetricLabelNameBytes: 128,
    maxMetricLabelValueBytes: 512,
    maxWarningsPerScope: 16,
  },
  artifacts: [
    mockPlanArtifact({ artifactId: "mock.logical.unoptimized", nativeId: "logical.unoptimized", nativeName: "Unoptimized logical", order: 0, family: "logical", raw: mockUnoptimizedLogicalPlan, nodes: logicalNodes.filter((node) => node.nativeKind !== "Projection") }),
    mockPlanArtifact({ artifactId: "mock.logical.optimized", nativeId: "logical.optimized", nativeName: "Optimized logical", order: 1, family: "logical", raw: mockLogicalPlan, nodes: logicalNodes }),
    mockPlanArtifact({ artifactId: "mock.physical.planned", nativeId: "physical.planned", nativeName: "Physical planned", order: 2, family: "physical", raw: mockPhysicalPlan, nodes: physicalNodes(false) }),
    mockPlanArtifact({ artifactId: "mock.physical.executed", nativeId: "physical.executed", nativeName: "Physical executed", order: 3, family: "runtime", raw: mockMetricsPlan, nodes: physicalNodes(true), executionBinding: "sameExecutionInstance" }),
  ],
  warnings: [],
};

/** The mock Artifact of one native phase, for example `physical.executed`. */
export function mockPlanArtifactFor(nativeId: string): PlanArtifact {
  const artifact = mockPlanEvidence.artifacts.find(
    (candidate) => candidate.phase.nativeId === nativeId,
  );
  if (!artifact) throw new Error(`mock Plan Artifact ${nativeId} is required`);
  return artifact;
}

/** The supported operator Projection a test requires `artifact` to carry. */
export function requiredOperatorProjection(artifact: PlanArtifact): PlanProjection {
  const projection = operatorProjection(artifact);
  if (!projection) throw new Error(`operator Projection for ${artifact.artifactId} is required`);
  return projection;
}

/*
 * Minimal Plan evidence builders shared by the plan-presentation tests. A
 * Projection without explicit roots is rooted at every node no edge targets;
 * `planNode("leaf")` is a FilterExec and every other ID a ProjectionExec.
 */

export function planProjection(
  nodes: PlanProjectionNode[],
  edges: PlanProjectionEdge[] = [],
  roots?: string[],
  options: {
    artifactId?: string;
    completeness?: PlanCompleteness;
  } = {},
): PlanProjection {
  const targets = new Set(edges.map((edge) => edge.target));
  return {
    schema: { name: "prisena.operator-graph", version: 1 },
    derivedFrom: options.artifactId ?? "artifact:test",
    completeness: options.completeness ?? "complete",
    roots: roots ?? nodes.filter((node) => !targets.has(node.id)).map((node) => node.id),
    nodes,
    edges,
    warnings: [],
  };
}

/** A single-root chain `node-0` → … → `node-{length - 1}`. */
export function planChainProjection(
  length: number,
  options: { completeness?: PlanCompleteness } = {},
): PlanProjection {
  const nodes = Array.from({ length }, (_, index) => planNode(`node-${index}`));
  const edges = nodes.slice(1).map((node, index) => planEdge(nodes[index].id, node.id));
  return planProjection(nodes, edges, ["node-0"], options);
}

export function planNode(
  id: string,
  nativeLabel = id,
  metrics: RunMetric[] = [],
): PlanProjectionNode {
  return {
    id,
    nativeKind: id === "leaf" ? "FilterExec" : "ProjectionExec",
    nativeLabel,
    attributes: [],
    metrics,
  };
}

export function planEdge(source: string, target: string): PlanProjectionEdge {
  return { source, target, kind: "input" };
}

export function planMetric(overrides: Partial<RunMetric> = {}): RunMetric {
  return {
    name: "metric",
    value: "1",
    unit: "count",
    mode: "actual",
    scope: "operator",
    aggregation: "engineDefined",
    labels: [],
    ...overrides,
  };
}

interface PlanArtifactOptions {
  artifactId: string;
  nativeId?: string;
  nativeName: string;
  order?: number;
  family?: PlanPhaseFamily;
  raw?: string;
  executionBinding?: PlanArtifact["executionBinding"];
  projection: PlanProjection;
}

/** One available Artifact with complete authoritative Raw text and one Projection. */
export function planArtifact({
  artifactId,
  nativeId = artifactId,
  nativeName,
  order = 0,
  family = "logical",
  raw = nativeName,
  executionBinding = "planOnly",
  projection,
}: PlanArtifactOptions): PlanArtifact {
  const bytes = new TextEncoder().encode(raw).byteLength;
  return {
    artifactId,
    phase: { nativeId, nativeName, order, family },
    executionBinding,
    availability: "available",
    raw: {
      mediaType: "text/plain",
      text: raw,
      authoritative: true,
      completeness: "complete",
      originalBytes: bytes,
      capturedBytes: bytes,
    },
    projections: [projection],
    warnings: [],
  };
}
