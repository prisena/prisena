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
  // The additive plan-only fixture carries no legacy metric payload or cap.
  const planOnlyArtifact = { ...artifact, projections: artifact.projections.map((projection) => ({
    ...projection, schema: { name: "prisena.operator-graph", version: 2 } as const,
    nodes: projection.nodes.map((node) => ({
      id: node.id, nativeKind: node.nativeKind, nativeLabel: node.nativeLabel, attributes: node.attributes,
    })),
  })) };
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
  const labels = [
    { name: "same", value: "first" },
    { name: "same", value: "second" },
    ...Array.from({ length: 17 }, (_, index) => ({ name: `label-${index}`, value: "λ".repeat(1_025) })),
  ];
  const record: RunEvidenceRecordV1 = {
    ...observation({ variant: "custom" }),
    name: "n".repeat(1_025), metricType: "dev", labels, nativeDisplay: "x".repeat(8_193),
  };
  accepted(record);
  expect(labels.slice(0, 2)).toEqual([{ name: "same", value: "first" }, { name: "same", value: "second" }]);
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
