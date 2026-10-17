import { expect, test } from "bun:test";
import { decodeTabularFrame } from "../src/api/tabularPayload";
import { validateWire } from "../src/api/wire";
import { validateQueryRunResultHeaderV2, validateRunEvidenceRecordV1 } from "../src/generated/wire/validators";
import type { ObservedValueV1, RunEvidenceRecordV1 } from "../src/generated/wire/types";
import { recordedQueryBytes } from "./tabularFixtures";

// These fixtures exercise the additive wire model, not a segment decoder or
// a claim that capture, delivery or a terminal barrier is implemented.
const LARGE = "9007199254740993";
const U128_MAX = "340282366920938463463374607431768211455";
const U64_MAX = "18446744073709551615";
const TIMESTAMP = "2026-10-17T10:11:12.123456789Z";
const values = [
  { variant: "outputRows", count: LARGE },
  { variant: "spillCount", count: LARGE },
  { variant: "spilledBytes", count: LARGE },
  { variant: "outputBytes", count: LARGE },
  { variant: "outputBatches", count: LARGE },
  { variant: "spilledRows", count: LARGE },
  { variant: "count", count: U128_MAX },
  { variant: "currentMemoryUsage", gauge: LARGE },
  { variant: "gauge", gauge: LARGE },
  { variant: "peakMemoryUsage", gauge: LARGE },
  { variant: "elapsedCompute", nanos: LARGE },
  { variant: "time", nanos: LARGE },
  { variant: "startTimestamp", timestamp: TIMESTAMP },
  { variant: "endTimestamp", timestamp: TIMESTAMP },
  { variant: "pruningMetrics", pruned: LARGE, matched: U128_MAX, fullyMatched: "0" },
  { variant: "ratio", part: LARGE, total: U128_MAX, mergeStrategy: "addPartAddTotal", displayRawValues: true },
  { variant: "custom" },
] as const satisfies readonly ObservedValueV1[];

function observation(value: ObservedValueV1): Extract<RunEvidenceRecordV1, { record: "observation" }> {
  return { record: "observation", instance: 0, position: 0, name: "native_metric", metricType: "summary", labels: [],
    nativeDisplay: "engine's exact display\nwith a second line", value };
}

function accepted(record: RunEvidenceRecordV1): RunEvidenceRecordV1 {
  const before = structuredClone(record);
  const decoded = validateWire(record, validateRunEvidenceRecordV1, "Run Evidence record");
  expect(decoded).toBe(record);
  expect(decoded).toEqual(before);
  return decoded;
}

function recordKinds(): readonly RunEvidenceRecordV1[] {
  const plan = validateWire(decodeTabularFrame(recordedQueryBytes()).header,
    validateQueryRunResultHeaderV2, "recorded Query").planEvidence;
  const limits = {
    maxArtifacts: plan.limits.maxArtifacts, maxRawBytes: plan.limits.maxRawBytes,
    maxNodes: plan.limits.maxNodes, maxEdges: plan.limits.maxEdges,
    maxNodeKindBytes: plan.limits.maxNodeKindBytes, maxNodeLabelBytes: plan.limits.maxNodeLabelBytes,
    maxAttributesPerNode: plan.limits.maxAttributesPerNode,
    maxAttributeNameBytes: plan.limits.maxAttributeNameBytes, maxAttributeValueBytes: plan.limits.maxAttributeValueBytes,
    maxWarningsPerScope: plan.limits.maxWarningsPerScope,
  };
  const artifact = plan.artifacts[0]!;
  const projection = artifact.projections[0]!;
  // The additive plan-only fixture carries no legacy metric payload or cap.
  const planOnlyArtifact = { ...artifact, projections: [{
    ...projection, schema: { name: "prisena.operator-graph", version: 2 } as const,
    nodes: projection.nodes.map((node) => ({
      id: node.id, nativeKind: node.nativeKind, nativeLabel: node.nativeLabel, attributes: node.attributes,
    })),
  }] satisfies [unknown] };
  return [
    { record: "head", schemaVersion: "prisena-run-evidence-v1", runId: "run-fixture", sql: "SELECT * FROM data",
      targetRevision: "revision-fixture", engineVersion: plan.producer.engineVersion,
      captureProfile: { runtimeMetrics: "collect" },
      plan: { schemaVersion: 1, producer: plan.producer, limits, warnings: [] } },
    { record: "planPhase", artifact: planOnlyArtifact },
    { record: "operator", instance: 0, nativeKind: "ValuesExec", nativeLabel: "ValuesExec: rows=1",
      implicit: false, outputPartitions: "1", metrics: "exposed", observations: 1, parents: [] },
    observation({ variant: "count", count: LARGE }),
    { record: "summary", instance: 0, name: "native_metric", metricType: "summary", rule: "sum", sources: [0],
      nativeDisplay: U128_MAX, value: { variant: "count", count: U128_MAX } },
    { record: "end", planPhases: 4, operatorInstances: 1, observations: 1, summaries: 1 },
  ];
}

test("the generated Run Evidence validator admits all six record kinds", () => {
  for (const record of recordKinds()) accepted(record);
});

for (const value of values) {
  test(`Run Evidence preserves the ${value.variant} value without numeric coercion`, () => {
    accepted(observation(value));
  });
}

test("summaries admit the sixteen engine value variants and exclude Custom", () => {
  for (const value of values) {
    if (value.variant === "custom") continue;
    const rule = value.variant === "startTimestamp" ? "earliest"
      : value.variant === "endTimestamp" ? "latest"
        : value.variant === "pruningMetrics" ? "pruningSum" : value.variant === "ratio" ? "ratio" : "sum";
    accepted({ record: "summary", instance: 0, name: "native_metric", metricType: "summary", rule,
      sources: [0], nativeDisplay: "engine's summary display", value });
  }
  const summary = { record: "summary", instance: 0, name: "custom", metricType: "summary", rule: "sum",
    sources: [0], nativeDisplay: "custom", value: { variant: "custom" } };
  expect(validateRunEvidenceRecordV1(summary)).toBe(false);
  expect(validateRunEvidenceRecordV1({ ...summary, value: { variant: "count", count: "0" }, sources: [] })).toBe(false);
});

test("every exact engine integer field refuses a JSON number", () => {
  const integerFields = new Set(["count", "gauge", "nanos", "pruned", "matched", "fullyMatched", "part", "total"]);
  for (const value of values) {
    for (const [field, exact] of Object.entries(value)) {
      if (!integerFields.has(field)) continue;
      expect(typeof exact).toBe("string");
      expect(validateRunEvidenceRecordV1({ ...observation(value), value: { ...value, [field]: Number(LARGE) } })).toBe(false);
    }
  }
});

test("decimal values refuse signs, fractions, exponents, padding and leading zeroes", () => {
  for (const count of ["", "-1", "+1", "1.0", "1e3", " 1", "1 ", "00", "01", "١", "1\n"]) {
    expect(validateRunEvidenceRecordV1(observation({ variant: "count", count }))).toBe(false);
  }
  accepted(observation({ variant: "time", nanos: "0" }));
});

test("unrecorded timestamps stay explicitly null and recorded timestamps keep nanoseconds", () => {
  for (const variant of ["startTimestamp", "endTimestamp"] as const) {
    const decoded = accepted(observation({ variant, timestamp: null }));
    if (decoded.record !== "observation" || (decoded.value.variant !== "startTimestamp" && decoded.value.variant !== "endTimestamp")) {
      throw new Error("Expected a timestamp observation");
    }
    expect(decoded.value.timestamp).toBeNull();
    expect(validateRunEvidenceRecordV1({ ...observation({ variant, timestamp: null }), value: { variant } })).toBe(false);
    accepted(observation({ variant, timestamp: TIMESTAMP }));
    for (const timestamp of ["2026-10-17T10:11:12Z", "2026-10-17T10:11:12.123Z", "2026-10-17T10:11:12.123456789+00:00"]) {
      expect(validateRunEvidenceRecordV1(observation({ variant, timestamp }))).toBe(false);
    }
  }
});

test("labels remain an ordered list with repeated names and fields beyond the old metric caps", () => {
  // A repeated name out of step with distinct values: a reorder, a reversal
  // or a collapse of the repeated name each changes the decoded list.
  const labels = [
    { name: "same", value: "first" },
    { name: "other", value: "between" },
    { name: "same", value: "second" },
    ...Array.from({ length: 17 }, (_, index) => ({ name: `label-${index}`, value: `${index}:${"λ".repeat(1_025)}` })),
  ];
  const record: RunEvidenceRecordV1 = {
    ...observation({ variant: "custom" }),
    name: "n".repeat(1_025), metricType: "dev", labels, nativeDisplay: "x".repeat(8_193),
  };
  accepted(record);
  const decoded = validateWire(JSON.parse(JSON.stringify(record)) as unknown, validateRunEvidenceRecordV1, "Run Evidence record");
  if (decoded.record !== "observation") throw new Error("Expected an observation");
  expect(decoded.labels).toHaveLength(20);
  expect(decoded.labels.slice(0, 3)).toEqual([
    { name: "same", value: "first" }, { name: "other", value: "between" }, { name: "same", value: "second" },
  ]);
  expect(decoded.labels.slice(3).map(({ name, value }) => `${name} ${value.split(":")[0]}`))
    .toEqual(Array.from({ length: 17 }, (_, index) => `label-${index} ${index}`));
  expect(validateRunEvidenceRecordV1({ ...record, labels: { same: "second" } })).toBe(false);
  accepted({ record: "operator", instance: 0, nativeKind: "k".repeat(1_025), nativeLabel: "l".repeat(8_193),
    implicit: true, outputPartitions: "1", metrics: "notExposed", observations: 0, parents: [] });
  accepted({ record: "summary", instance: 0, name: "n".repeat(1_025), metricType: "summary", rule: "sum",
    sources: [0], nativeDisplay: "x".repeat(8_193), value: { variant: "count", count: U128_MAX } });
});

test("absent category and partition stay absent rather than gaining fabricated values", () => {
  const decoded = accepted(observation({ variant: "count", count: "0" }));
  expect(Object.hasOwn(decoded, "category")).toBe(false);
  expect(Object.hasOwn(decoded, "partition")).toBe(false);
  accepted({ ...observation({ variant: "count", count: "0" }), category: "uncategorized", partition: 0 });
});

test("engine partition counts stay decimal strings and partition identities use safe integers without a u32 cap", () => {
  const operator: RunEvidenceRecordV1 = { record: "operator", instance: 0, nativeKind: "ValuesExec", nativeLabel: "ValuesExec",
    implicit: false, outputPartitions: U64_MAX, metrics: "exposed", observations: 1, parents: [] };
  accepted(operator);
  accepted({ ...observation({ variant: "count", count: "1" }), partition: 4_294_967_297 });
  expect(validateRunEvidenceRecordV1({ ...operator, outputPartitions: Number(U64_MAX) })).toBe(false);
  expect(validateRunEvidenceRecordV1({ ...observation({ variant: "count", count: "1" }), partition: Number(LARGE) })).toBe(false);
  expect(validateRunEvidenceRecordV1({ ...observation({ variant: "count", count: "1" }), partition: LARGE })).toBe(false);
});

test("unknown fields and variants are refused rather than removed or normalized", () => {
  const record = observation({ variant: "count", count: LARGE });
  const withoutDisplay = structuredClone(record);
  Reflect.deleteProperty(withoutDisplay, "nativeDisplay");
  const malformed = [
    withoutDisplay,
    { ...record, extra: true },
    { ...record, value: { variant: "count", count: LARGE, extra: true } },
    { ...record, labels: [{ name: "label", value: "value", extra: true }] },
    { ...record, value: { variant: "futureMetric", count: LARGE } },
    { ...record, value: { variant: "custom", display: "a second display is not a Custom value" } },
    { ...record, record: "futureRecord" },
  ];
  for (const payload of malformed) {
    const before = structuredClone(payload);
    expect(validateRunEvidenceRecordV1(payload)).toBe(false);
    expect(payload).toEqual(before);
  }
});

test("plan-only records refuse legacy metric payloads and metric collection caps", () => {
  for (const record of recordKinds()) {
    if (record.record === "head") {
      expect(validateRunEvidenceRecordV1({ ...record, plan: {
        ...record.plan, limits: { ...record.plan.limits, maxMetricsPerNode: 64 },
      } })).toBe(false);
    }
    if (record.record === "planPhase") {
      const projection = record.artifact.projections[0]!;
      const node = projection.nodes[0]!;
      expect(validateRunEvidenceRecordV1({ ...record, artifact: { ...record.artifact, projections: [{
        ...projection, schema: { ...projection.schema, version: 1 },
      }] } })).toBe(false);
      expect(validateRunEvidenceRecordV1({ ...record, artifact: { ...record.artifact, projections: [{
        ...projection, nodes: [{ ...node, metrics: [] }],
      }] } })).toBe(false);
      expect(validateRunEvidenceRecordV1({ ...record, artifact: { ...record.artifact, projections: [{
        ...projection, nodes: [{ ...node, shortfalls: [{ kind: "metrics", limit: 64, omitted: 1, atLeast: false, warningIndices: [] }] }],
      }] } })).toBe(false);
    }
  }
});

// The plan half sits outside the per-Run budget, so each of its strings and
// collections has a static cap: the V2 header's identity (256), SQL (1 MiB)
// and engine-version (96) caps, 512-character plan identities, 4,096-character
// warnings, one projection per phase and the plan's byte maxima.
const CAP = {
  identity: 256, sql: 1024 * 1024, engineVersion: 96, planIdentity: 512, warning: 4_096,
  kind: 256, label: 4_096, attributeName: 128, attributeValue: 4_096, rawText: 1_048_576,
} as const;

type Head = Extract<RunEvidenceRecordV1, { record: "head" }>;
type PlanPhaseRecord = Extract<RunEvidenceRecordV1, { record: "planPhase" }>;
type Artifact = PlanPhaseRecord["artifact"];
type Projection = Artifact["projections"][number];
type ProjectionNode = Projection["nodes"][number];

function capHead(change: (head: Head) => Head = (head) => head): Head {
  return change({ record: "head", schemaVersion: "prisena-run-evidence-v1", runId: "run-cap", sql: "SELECT 1",
    targetRevision: "revision-cap", engineVersion: "55.1.0", captureProfile: { runtimeMetrics: "collect" },
    plan: { schemaVersion: 1, producer: { namespace: "datafusion", engineVersion: "55.1.0" }, warnings: [], limits: {
      maxArtifacts: 4, maxRawBytes: CAP.rawText, maxNodes: 2048, maxEdges: 4096, maxNodeKindBytes: CAP.kind,
      maxNodeLabelBytes: CAP.label, maxAttributesPerNode: 16, maxAttributeNameBytes: CAP.attributeName,
      maxAttributeValueBytes: CAP.attributeValue, maxWarningsPerScope: 16 } } });
}

function capPhase(change: { artifact?: (artifact: Artifact) => Artifact; projection?: (projection: Projection) => Projection;
  node?: (node: ProjectionNode) => ProjectionNode } = {}): PlanPhaseRecord {
  const id = "run-cap/plan/physical.executed";
  const node: ProjectionNode = { id: `${id}/node/0`, nativeKind: "ValuesExec", nativeLabel: "ValuesExec",
    attributes: [{ name: "outputPartitions", value: "1" }] };
  const projection: Projection = { schema: { name: "prisena.operator-graph", version: 2 }, derivedFrom: id,
    completeness: "complete", roots: [node.id], nodes: [change.node?.(node) ?? node],
    edges: [{ source: node.id, target: node.id, kind: "input" }], warnings: [] };
  const artifact: Artifact = { artifactId: id, availability: "available", executionBinding: "sameExecutionInstance",
    phase: { nativeId: "physical.executed", nativeName: "Executed Physical Plan", order: 3, family: "runtime" },
    raw: { mediaType: "text/plain", text: "ValuesExec", authoritative: true, completeness: "complete", originalBytes: 10, capturedBytes: 10 },
    projections: [change.projection?.(projection) ?? projection], warnings: [] };
  return { record: "planPhase", artifact: change.artifact?.(artifact) ?? artifact };
}

/** A value of exactly `cap` characters is admitted and one more is refused. */
function capped(cap: number, build: (text: string) => RunEvidenceRecordV1): void {
  accepted(build("c".repeat(cap)));
  expect(validateRunEvidenceRecordV1(build("c".repeat(cap + 1)))).toBe(false);
}

test("the head refuses identities, SQL, engine versions and warnings beyond the V2 header's caps", () => {
  capped(CAP.identity, (runId) => capHead((head) => ({ ...head, runId })));
  capped(CAP.identity, (targetRevision) => capHead((head) => ({ ...head, targetRevision })));
  capped(CAP.sql, (sql) => capHead((head) => ({ ...head, sql })));
  capped(CAP.engineVersion, (engineVersion) => capHead((head) => ({ ...head, engineVersion })));
  capped(CAP.identity, (namespace) => capHead((head) => ({ ...head, plan: { ...head.plan, producer: { ...head.plan.producer, namespace } } })));
  capped(CAP.engineVersion, (engineVersion) => capHead((head) => ({ ...head,
    plan: { ...head.plan, producer: { ...head.plan.producer, engineVersion } } })));
  capped(CAP.warning, (warning) => capHead((head) => ({ ...head, plan: { ...head.plan, warnings: [warning] } })));
});

test("a plan phase refuses identities, names, warnings and node fields beyond their static caps", () => {
  capped(CAP.planIdentity, (artifactId) => capPhase({ artifact: (artifact) => ({ ...artifact, artifactId }) }));
  capped(CAP.identity, (nativeId) => capPhase({ artifact: (artifact) => ({ ...artifact, phase: { ...artifact.phase, nativeId } }) }));
  capped(CAP.identity, (nativeName) => capPhase({ artifact: (artifact) => ({ ...artifact, phase: { ...artifact.phase, nativeName } }) }));
  capped(CAP.warning, (warning) => capPhase({ artifact: (artifact) => ({ ...artifact, warnings: [warning] }) }));
  capped(CAP.planIdentity, (derivedFrom) => capPhase({ projection: (projection) => ({ ...projection, derivedFrom }) }));
  capped(CAP.planIdentity, (root) => capPhase({ projection: (projection) => ({ ...projection, roots: [root] }) }));
  capped(CAP.planIdentity, (source) => capPhase({ projection: (projection) => ({ ...projection,
    edges: [{ ...projection.edges[0]!, source }] }) }));
  capped(CAP.planIdentity, (target) => capPhase({ projection: (projection) => ({ ...projection,
    edges: [{ ...projection.edges[0]!, target }] }) }));
  capped(CAP.warning, (warning) => capPhase({ projection: (projection) => ({ ...projection, warnings: [warning] }) }));
  capped(CAP.planIdentity, (id) => capPhase({ node: (node) => ({ ...node, id }) }));
  capped(CAP.kind, (nativeKind) => capPhase({ node: (node) => ({ ...node, nativeKind }) }));
  capped(CAP.label, (nativeLabel) => capPhase({ node: (node) => ({ ...node, nativeLabel }) }));
  capped(CAP.attributeName, (name) => capPhase({ node: (node) => ({ ...node, attributes: [{ name, value: "1" }] }) }));
  capped(CAP.attributeValue, (value) => capPhase({ node: (node) => ({ ...node, attributes: [{ name: "outputSchema", value }] }) }));
});

test("a plan phase carries exactly one projection and an end states exactly four phases", () => {
  const phase = capPhase();
  const projection = phase.artifact.projections[0];
  accepted(phase);
  expect(validateRunEvidenceRecordV1({ ...phase, artifact: { ...phase.artifact, projections: [] } })).toBe(false);
  expect(validateRunEvidenceRecordV1({ ...phase, artifact: { ...phase.artifact, projections: [projection, projection] } })).toBe(false);
  const end = { record: "end", planPhases: 4, operatorInstances: 0, observations: 0, summaries: 0 } as const;
  accepted(end);
  for (const planPhases of [0, 3, 5]) expect(validateRunEvidenceRecordV1({ ...end, planPhases })).toBe(false);
});
