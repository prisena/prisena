import { expect, test } from "bun:test";
import { RunEvidenceDecoder } from "../src/api/runEvidence";
import type { RunEvidenceRecordV1, RunPlanArtifactV1 } from "../src/generated/wire/types";

// Synthetic records exercise the decoder contract without claiming native
// capture, a terminal barrier, or adoption by the current Query Job path.
type Head = Extract<RunEvidenceRecordV1, { record: "head" }>;
type Operator = Extract<RunEvidenceRecordV1, { record: "operator" }>;
const RUN = "adversarial-run";
const HEAD: Head = {
  record: "head", schemaVersion: "prisena-run-evidence-v1", runId: RUN,
  sql: "SELECT '甲🌒'", targetRevision: "adversarial-revision", engineVersion: "55.1.0",
  captureProfile: { runtimeMetrics: "collect" },
  plan: {
    schemaVersion: 1, producer: { namespace: "datafusion", engineVersion: "55.1.0" }, warnings: [],
    limits: {
      maxArtifacts: 4, maxRawBytes: 1_048_576, maxNodes: 2048, maxEdges: 4096,
      maxNodeKindBytes: 256, maxNodeLabelBytes: 4096, maxAttributesPerNode: 16,
      maxAttributeNameBytes: 128, maxAttributeValueBytes: 4096, maxWarningsPerScope: 16,
    },
  },
};
const EXPECTED = {
  runId: HEAD.runId, sql: HEAD.sql, targetRevision: HEAD.targetRevision,
  captureProfile: HEAD.captureProfile, engineVersion: HEAD.engineVersion,
};

function plan(order: number): RunPlanArtifactV1 {
  const phases = [
    { nativeId: "logical.unoptimized", nativeName: "Unoptimized Logical Plan", family: "logical" },
    { nativeId: "logical.optimized", nativeName: "Optimized Logical Plan", family: "logical" },
    { nativeId: "physical.planned", nativeName: "Planned Physical Plan", family: "physical" },
    { nativeId: "physical.executed", nativeName: "Executed Physical Plan", family: "runtime" },
  ] as const;
  const phase = { ...phases[order]!, order };
  const artifactId = `${RUN}/${phase.nativeId}`;
  const node = `${artifactId}/node/0`;
  const text = "SyntheticExec";
  return {
    artifactId, phase, availability: "available",
    // The Planned and Executed phases draw the same execution instance.
    executionBinding: order >= 2 ? "sameExecutionInstance" : "planOnly",
    raw: { mediaType: "text/plain", text, authoritative: true, completeness: "complete",
      originalBytes: text.length, capturedBytes: text.length },
    projections: [{
      schema: { name: "prisena.operator-graph", version: 2 }, derivedFrom: artifactId,
      completeness: "complete", roots: [node], nodes: [{
        id: node, nativeKind: text, nativeLabel: text, attributes: [],
        ...(order === 3 ? { operatorInstanceId: 0 } : {}),
      }], edges: [], warnings: [],
    }], warnings: [],
  };
}

function operator(instance: number, parents: Operator["parents"], observations = 0): Operator {
  return { record: "operator", instance, nativeKind: "SyntheticExec", nativeLabel: "SyntheticExec",
    implicit: false, outputPartitions: "1", metrics: observations ? "exposed" : "notExposed",
    observations, parents };
}

function records(): RunEvidenceRecordV1[] {
  return [
    structuredClone(HEAD),
    ...[0, 1, 2, 3].map((order): RunEvidenceRecordV1 => ({ record: "planPhase", artifact: plan(order) })),
    operator(0, []), operator(1, [{ parent: 0, input: 0 }]),
    // Preorder first visits shared node 2 under node 1. Its second parent is
    // node 3, encountered later; forward parent references are valid in a DAG.
    operator(2, [{ parent: 1, input: 0 }, { parent: 3, input: 0 }], 2),
    operator(3, [{ parent: 0, input: 1 }]),
    ...[0, 1].map((position): RunEvidenceRecordV1 => ({
      record: "observation", instance: 2, position, name: "same_metric", metricType: "summary",
      category: "rows", partition: 4_294_967_296,
      labels: [{ name: "repeat", value: "甲🌒" }, { name: "repeat", value: "second" }],
      nativeDisplay: "7 · 甲🌒\n\r\u0000", value: { variant: "count", count: "7" },
    })),
    { record: "summary", instance: 2, name: "same_metric", metricType: "summary", rule: "sum",
      sources: [0, 1], nativeDisplay: "14", value: { variant: "count", count: "14" } },
    { record: "end", planPhases: 4, operatorInstances: 4, observations: 2, summaries: 1 },
  ];
}

function bytes(value: readonly unknown[]): Uint8Array {
  return new TextEncoder().encode(value.map((record) => JSON.stringify(record)).join("\n") + "\n");
}

function decoder(maxBytes = 1_048_576): RunEvidenceDecoder {
  return new RunEvidenceDecoder({ maxBytes, expected: EXPECTED });
}

function decode(value: readonly unknown[]) {
  const reader = decoder();
  reader.push(bytes(value));
  return reader.finish();
}

test("single-byte chunks retain multibyte values, duplicate observations and later DAG parents", () => {
  const reader = decoder();
  for (const byte of bytes(records())) reader.push(Uint8Array.of(byte));
  const evidence = reader.finish();
  expect(evidence.operators[2]?.parents).toEqual([{ parent: 1, input: 0 }, { parent: 3, input: 0 }]);
  expect(evidence.observations.map((record) => record.position)).toEqual([0, 1]);
  expect(evidence.observations[0]?.labels).toEqual([
    { name: "repeat", value: "甲🌒" }, { name: "repeat", value: "second" },
  ]);
  expect(evidence.observations[0]?.nativeDisplay).toBe("7 · 甲🌒\n\r\u0000");
  // Repartition metrics can use an input partition ID larger than the
  // operator's output partition count; the engine's identity must survive.
  expect(evidence.observations[0]?.partition).toBe(4_294_967_296);
});

test("the byte bound is exact and a late overrun never publishes a runtime subset", () => {
  const segment = bytes(records());
  const exact = decoder(segment.length);
  exact.push(segment);
  expect(exact.finish().observations).toHaveLength(2);
  const short = decoder(segment.length - 1);
  short.push(segment.subarray(0, segment.length - 1));
  expect(short.completePlanPhases).toHaveLength(4);
  expect(() => short.push(segment.subarray(segment.length - 1))).toThrow();
  expect(() => short.finish()).toThrow();
  expect(short.completePlanPhases).toHaveLength(4);
  short.dispose();
  expect(short.completePlanPhases).toEqual([]);
});

test("interruption preserves complete plan phases and refuses runtime publication", () => {
  const reader = decoder();
  reader.push(bytes(records().slice(0, -1)));
  expect(reader.completePlanPhases).toHaveLength(4);
  expect(() => reader.finish()).toThrow();
  expect(reader.completePlanPhases).toHaveLength(4);
  expect(() => reader.push(bytes([records().at(-1)!]))).toThrow();
  expect(() => reader.finish()).toThrow();
});

test("invalid or unfinished UTF-8 and an unterminated final record cannot pass finish", () => {
  for (const tail of [Uint8Array.of(0xff), Uint8Array.of(0xf0, 0x9f)]) {
    const reader = decoder();
    reader.push(bytes(records().slice(0, 5)));
    let refused = false;
    try { reader.push(tail); reader.finish(); } catch { refused = true; }
    expect(refused).toBe(true);
    expect(() => reader.finish()).toThrow();
    expect(reader.completePlanPhases).toHaveLength(4);
  }
  const segment = bytes(records());
  const reader = decoder();
  reader.push(segment.subarray(0, segment.length - 1));
  expect(() => reader.finish()).toThrow();
});

test("invalid UTF-8 later in one chunk leaves its already complete plan phases readable", () => {
  const prefix = bytes(records().slice(0, 5));
  const chunk = new Uint8Array(prefix.length + 2);
  chunk.set(prefix);
  chunk.set([0xff, 0x0a], prefix.length);
  const reader = decoder();
  expect(() => reader.push(chunk)).toThrow();
  expect(reader.completePlanPhases).toHaveLength(4);
  expect(() => reader.finish()).toThrow();
  reader.dispose();
  expect(reader.completePlanPhases).toEqual([]);
});

const corruptions: readonly [string, (input: readonly RunEvidenceRecordV1[]) => readonly unknown[]][] = [
  ["another Run", (input) => input.map((record) => record.record === "head" ? { ...record, runId: "another-run" } : record)],
  ["another SQL", (input) => input.map((record) => record.record === "head" ? { ...record, sql: "SELECT 2" } : record)],
  ["another Revision", (input) => input.map((record) => record.record === "head" ? { ...record, targetRevision: "another" } : record)],
  ["another engine", (input) => input.map((record) => record.record === "head" ? { ...record, engineVersion: "0.0.0" } : record)],
  ["another capture profile", (input) => input.map((record) => record.record === "head" ? { ...record, captureProfile: { runtimeMetrics: "off" } } : record)],
  ["a second head", (input) => [input[0], ...input]],
  ["a noncontiguous operator", (input) => input.map((record) => record.record === "operator" && record.instance === 3 ? { ...record, instance: 9 } : record)],
  ["a parent cycle", (input) => input.map((record) => record.record === "operator" && record.instance === 1 ? { ...record, parents: [...record.parents, { parent: 2, input: 0 }] } : record)],
  ["a duplicated parent slot", (input) => input.map((record) => record.record === "operator" && record.instance === 3 ? { ...record, parents: [{ parent: 1, input: 0 }] } : record)],
  ["a missing parent slot", (input) => input.map((record) => record.record === "operator" && record.instance === 3 ? { ...record, parents: [{ parent: 0, input: 2 }] } : record)],
  ["an absent metrics set with observations", (input) => input.map((record) => record.record === "operator" && record.instance === 2 ? { ...record, metrics: "notExposed" } : record)],
  ["an operator observation-count mismatch", (input) => input.map((record) => record.record === "operator" && record.instance === 2 ? { ...record, observations: 3 } : record)],
  ["a duplicate observation identity", (input) => input.map((record) => record.record === "observation" && record.position === 1 ? { ...record, position: 0 } : record)],
  ["an unknown observation operator", (input) => input.map((record) => record.record === "observation" ? { ...record, instance: 19 } : record)],
  ["a partial summary source group", (input) => input.map((record) => record.record === "summary" ? { ...record, sources: [0] } : record)],
  ["a duplicated summary source", (input) => input.map((record) => record.record === "summary" ? { ...record, sources: [0, 0] } : record)],
  ["an unknown summary source", (input) => input.map((record) => record.record === "summary" ? { ...record, sources: [0, 2] } : record)],
  ["another summary name", (input) => input.map((record) => record.record === "summary" ? { ...record, name: "another_metric" } : record)],
  ["another summary variant", (input) => input.map((record) => record.record === "summary" ? { ...record, value: { variant: "gauge", gauge: "14" } } : record)],
  ["another summary type", (input) => input.map((record) => record.record === "summary" ? { ...record, metricType: "dev" } : record)],
  ["another summary rule", (input) => input.map((record) => record.record === "summary" ? { ...record, rule: "latest" } : record)],
  ["a numeric metric value", (input) => input.map((record) => record.record === "observation" ? { ...record, value: { variant: "count", count: 7 } } : record)],
  ["a forged complete-capture proof", (input) => input.map((record) => record.record === "head" ? { ...record, captureOutcome: "complete" } : record)],
  ["a terminal observation-count mismatch", (input) => input.map((record) => record.record === "end" ? { ...record, observations: 1 } : record)],
  ["an unresolved executed operator reference", (input) => input.map((record) => record.record === "planPhase" && record.artifact.phase.family === "runtime" ? {
    ...record, artifact: { ...record.artifact, projections: record.artifact.projections.map((projection) => ({
      ...projection, nodes: projection.nodes.map((node) => ({ ...node, operatorInstanceId: 99 })),
    })) },
  } : record)],
];

for (const [name, corrupt] of corruptions) {
  test(`the decoder refuses ${name} instead of publishing a subset`, () => {
    expect(() => decode(corrupt(records()))).toThrow();
  });
}

test("duplicate or missing summary groups are rejected even when terminal counts agree", () => {
  const input = records();
  const summary = input.find((record) => record.record === "summary")!;
  const duplicate = input.flatMap<RunEvidenceRecordV1>((record) => record.record === "summary" ? [record, summary]
    : record.record === "end" ? [{ ...record, summaries: 2 }] : [record]);
  expect(() => decode(duplicate)).toThrow();
  const missing = input.flatMap<RunEvidenceRecordV1>((record) => record.record === "summary" ? []
    : record.record === "end" ? [{ ...record, summaries: 0 }] : [record]);
  expect(() => decode(missing)).toThrow();
});

test("Time zero remains raw zero while the engine summary records its own value and source count", () => {
  const input = records().map((record): RunEvidenceRecordV1 => record.record === "observation" ? {
    ...record, value: { variant: "time", nanos: "0" }, category: "timing", nativeDisplay: "NOT RECORDED",
  } : record.record === "summary" ? {
    ...record, value: { variant: "time", nanos: "2" }, recorded: 0, nativeDisplay: "2ns",
  } : record);
  const evidence = decode(input);
  expect(evidence.observations.map((record) => record.value)).toEqual([
    { variant: "time", nanos: "0" }, { variant: "time", nanos: "0" },
  ]);
  expect(evidence.summaries[0]?.value).toEqual({ variant: "time", nanos: "2" });
  const wrong = input.map((record) => record.record === "summary" ? { ...record, recorded: 2 } : record);
  expect(() => decode(wrong)).toThrow();
});
