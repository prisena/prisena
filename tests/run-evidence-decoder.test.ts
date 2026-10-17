import { expect, test } from "bun:test";
import { RunEvidenceDecoder, type RunEvidenceDecoderOptions, type RunEvidenceHead } from "../src/api/runEvidence";
import { WireValidationError } from "../src/api/wire";
import type { RunEvidenceRecordV1, RunPlanArtifactV1 } from "../src/generated/wire/types";

const encoder = new TextEncoder();
const BIG = "9007199254740993";

function fixture({ off = false, display = "native count" } = {}): RunEvidenceRecordV1[] {
  const head: RunEvidenceHead = {
    record: "head", schemaVersion: "prisena-run-evidence-v1", runId: "run-1", sql: "SELECT * FROM data",
    targetRevision: "revision-1", engineVersion: "55.1.0", captureProfile: { runtimeMetrics: off ? "off" : "collect" },
    plan: { schemaVersion: 1, producer: { namespace: "datafusion", engineVersion: "55.1.0" }, warnings: [], limits: {
      maxArtifacts: 4, maxRawBytes: 1_024, maxNodes: 16, maxEdges: 32, maxNodeKindBytes: 64,
      maxNodeLabelBytes: 128, maxAttributesPerNode: 4, maxAttributeNameBytes: 32, maxAttributeValueBytes: 64,
      maxWarningsPerScope: 4,
    } },
  };
  const plans = ["logical.unoptimized", "logical.optimized", "physical.planned", "physical.executed"].map((id, index) => {
    const artifactId = `run-1/plan/${id}`;
    const nodeId = `${artifactId}/node/0`;
    const text = "ValuesExec: rows=1";
    const artifact: RunPlanArtifactV1 = {
      artifactId, phase: { nativeId: id, nativeName: id, order: index, family: index < 2 ? "logical" : index === 2 ? "physical" : "runtime" },
      executionBinding: index < 2 ? "planOnly" : "sameExecutionInstance", availability: "available",
      raw: { mediaType: "text/plain", text, authoritative: true, completeness: "complete",
        originalBytes: encoder.encode(text).length, capturedBytes: encoder.encode(text).length },
      projections: [{ schema: { name: "prisena.operator-graph", version: 2 }, derivedFrom: artifactId,
        completeness: "complete", roots: [nodeId], nodes: [{ id: nodeId, nativeKind: "ValuesExec", nativeLabel: "ValuesExec",
          attributes: [], ...(index === 3 && !off ? { operatorInstanceId: 0 } : {}) }], edges: [], warnings: [] }], warnings: [],
    };
    return { record: "planPhase", artifact } as const;
  });
  return [head, ...plans, ...(!off ? [
    { record: "operator", instance: 0, nativeKind: "ValuesExec", nativeLabel: "ValuesExec", implicit: false,
      outputPartitions: "18446744073709551615", metrics: "exposed", observations: 2, parents: [] } as const,
    { record: "observation", instance: 0, position: 0, name: "rows", metricType: "summary", nativeDisplay: display,
      labels: [{ name: "repeat", value: "first" }, { name: "repeat", value: "second" }], partition: 4_294_967_297,
      value: { variant: "count", count: BIG } } as const,
    { record: "observation", instance: 0, position: 1, name: "rows", metricType: "dev", nativeDisplay: display,
      labels: [], value: { variant: "count", count: "9007199254740994" } } as const,
    { record: "summary", instance: 0, name: "rows", metricType: "summary", nativeDisplay: "18014398509481987", rule: "sum",
      sources: [0, 1], value: { variant: "count", count: "18014398509481987" } } satisfies RunEvidenceRecordV1,
  ] : []), { record: "end", planPhases: 4, operatorInstances: off ? 0 : 1, observations: off ? 0 : 2, summaries: off ? 0 : 1 }];
}

function encoded(records: readonly RunEvidenceRecordV1[]): Uint8Array {
  return encoder.encode(records.map((record) => JSON.stringify(record)).join("\n") + "\n");
}

function decoder(records: readonly RunEvidenceRecordV1[], maxBytes = encoded(records).length): RunEvidenceDecoder {
  const head = records[0];
  if (head?.record !== "head") throw new Error("Fixture must start at head");
  return new RunEvidenceDecoder({ maxBytes, expected: head });
}

test("whole admission preserves exact values, repeated labels and source-defined summaries in immutable collections", () => {
  const records = fixture();
  const reader = decoder(records);
  reader.push(encoded(records));
  const result = reader.finish();
  expect(result.observations[0].value).toEqual({ variant: "count", count: BIG });
  expect(result.observations[0].labels).toEqual([{ name: "repeat", value: "first" }, { name: "repeat", value: "second" }]);
  expect(result.summaries[0].value).toEqual({ variant: "count", count: "18014398509481987" });
  expect(Object.isFrozen(result)).toBe(true);
  expect(Object.isFrozen(result.observations)).toBe(true);
  expect(Object.isFrozen(result.observations[0].labels[0])).toBe(true);
  expect(reader.finish()).toBe(result);
  reader.dispose();
  expect(reader.completePlanPhases).toEqual([]);
  expect(result.planPhases).toHaveLength(4);
  expect(() => reader.push(new Uint8Array())).toThrow(WireValidationError);
});

test("the decoder validates source identities and engine rules without recomputing native aggregate values", () => {
  const records = fixture();
  const index = records.findIndex((record) => record.record === "summary");
  const summary = records[index];
  if (summary.record !== "summary") throw new Error("Expected summary");
  records[index] = { ...summary, nativeDisplay: "engine-defined", value: { variant: "count", count: "7" } };
  const reader = decoder(records);
  reader.push(encoded(records));
  expect(reader.finish().summaries[0].value).toEqual({ variant: "count", count: "7" });
});

test("every byte boundary of multibyte UTF-8 is accepted, including one-byte deliveries", () => {
  const display = "prefix 🌒é汉 suffix";
  const records = fixture({ display });
  const bytes = encoded(records);
  const prefix = encoder.encode(new TextDecoder().decode(bytes).split("🌒")[0]).length;
  const length = encoder.encode("🌒é汉").length;
  for (let split = prefix; split <= prefix + length; split++) {
    const reader = decoder(records);
    reader.push(bytes.subarray(0, split));
    reader.push(bytes.subarray(split));
    expect(reader.finish().observations[0].nativeDisplay).toBe(display);
  }
  const tiny = decoder(records);
  for (let offset = 0; offset < bytes.length; offset++) tiny.push(bytes.subarray(offset, offset + 1));
  expect(tiny.finish().observations[0].nativeDisplay).toBe(display);
});

test("a single record larger than one MiB spans transport chunks and many tiny fragments", () => {
  const display = "x".repeat(1_048_577);
  const records = fixture({ display });
  const bytes = encoded(records);
  for (const size of [1_048_576, 127]) {
    const reader = decoder(records);
    for (let offset = 0; offset < bytes.length; offset += size) reader.push(bytes.subarray(offset, offset + size));
    expect(reader.finish().observations[0].nativeDisplay).toBe(display);
  }
});

test("trusted byte allowance counts received UTF-8 bytes and rejects before over-budget decoding", () => {
  const records = fixture({ display: "🌒" });
  const bytes = encoded(records);
  const reader = decoder(records, bytes.length - 1);
  reader.push(bytes.subarray(0, bytes.length - 1));
  expect(() => reader.push(bytes.subarray(bytes.length - 1))).toThrow("trusted byte allowance");
  expect(reader.completePlanPhases).toHaveLength(4);
  for (const maxBytes of [0, -1, Infinity, 1.5, Number.MAX_SAFE_INTEGER + 1]) {
    expect(() => new RunEvidenceDecoder({ maxBytes, expected: records[0] as RunEvidenceHead })).toThrow(WireValidationError);
  }
});

test("frozen expected head echoes survive caller edits and every echo is checked", () => {
  const records = fixture();
  const head = records[0] as RunEvidenceHead;
  const expected = { runId: head.runId, sql: head.sql, targetRevision: head.targetRevision,
    engineVersion: head.engineVersion, captureProfile: { runtimeMetrics: "collect" as const } };
  const reader = new RunEvidenceDecoder({ maxBytes: encoded(records).length, expected });
  expected.sql = "changed after submission";
  reader.push(encoded(records));
  expect(reader.finish().head.sql).toBe(head.sql);
  for (const field of ["runId", "sql", "targetRevision", "engineVersion"] as const) {
    const bad = new RunEvidenceDecoder({ maxBytes: encoded(records).length,
      expected: { ...head, [field]: "different" } });
    expect(() => bad.push(encoded(records))).toThrow("frozen Run Input");
  }
  const offExpected: RunEvidenceDecoderOptions["expected"] = { ...head, captureProfile: { runtimeMetrics: "off" } };
  expect(() => new RunEvidenceDecoder({ maxBytes: encoded(records).length, expected: offExpected }).push(encoded(records))).toThrow("frozen Run Input");
});

test("metrics off admits plan phases alone and never manufactures runtime collections", () => {
  const records = fixture({ off: true });
  const reader = decoder(records);
  reader.push(encoded(records));
  const result = reader.finish();
  expect(result.planPhases).toHaveLength(4);
  expect(result.operators).toEqual([]);
  expect(result.observations).toEqual([]);
  expect(result.summaries).toEqual([]);
});

test("interrupted delivery exposes only complete plan phases and disposal releases partial state", () => {
  const records = fixture();
  const plansOnly = encoded(records.slice(0, 5));
  const reader = decoder(records);
  reader.push(plansOnly);
  expect(reader.completePlanPhases).toHaveLength(4);
  const snapshots = reader.completePlanPhases;
  expect(Object.isFrozen(snapshots[0].projections[0].nodes)).toBe(true);
  expect(() => reader.finish()).toThrow("head and end");
  expect(reader.completePlanPhases).toHaveLength(4);
  reader.dispose();
  expect(reader.completePlanPhases).toEqual([]);
  expect(snapshots).toHaveLength(4);
  expect(() => reader.finish()).toThrow("disposed");
});

test("plan admission refuses byte-accounting, identity and graph failures without normalizing them", () => {
  const mutations: Array<(artifact: RunPlanArtifactV1) => RunPlanArtifactV1> = [
    (artifact) => ({ ...artifact, raw: { ...artifact.raw, text: "é", capturedBytes: 1, originalBytes: 2 } }),
    (artifact) => ({ ...artifact, raw: { ...artifact.raw, capturedBytes: artifact.raw.capturedBytes + 1 } }),
    (artifact) => ({ ...artifact, artifactId: "another-run/plan/physical.executed" }),
    (artifact) => ({ ...artifact, projections: artifact.projections.map((projection) => ({ ...projection, derivedFrom: "another-artifact" })) }),
    (artifact) => ({ ...artifact, projections: artifact.projections.map((projection) => ({ ...projection, roots: ["missing"] })) }),
    (artifact) => ({ ...artifact, projections: artifact.projections.map((projection) => ({ ...projection,
      edges: [{ source: projection.nodes[0].id, target: "missing", kind: "input" }] })) }),
    (artifact) => ({ ...artifact, projections: artifact.projections.map((projection) => ({ ...projection,
      edges: [{ source: projection.nodes[0].id, target: projection.nodes[0].id, kind: "input" }] })) }),
    (artifact) => ({ ...artifact, projections: artifact.projections.map((projection) => ({ ...projection,
      nodes: [...projection.nodes, projection.nodes[0]] })) }),
    (artifact) => ({ ...artifact, projections: artifact.projections.map((projection) => ({ ...projection,
      nodes: projection.nodes.map((node) => ({ ...node, id: "foreign/node/0" })) })) }),
    (artifact) => ({ ...artifact, projections: artifact.projections.map((projection) => ({ ...projection,
      nodes: [...projection.nodes, { ...projection.nodes[0], id: `${artifact.artifactId}/node/1` }] })) }),
  ];
  for (const mutate of mutations) {
    const records = fixture();
    const lastPlan = records[4];
    if (lastPlan.record !== "planPhase") throw new Error("Expected plan");
    records[4] = { ...lastPlan, artifact: mutate(lastPlan.artifact) };
    const reader = decoder(records);
    expect(() => { reader.push(encoded(records)); reader.finish(); }).toThrow(WireValidationError);
    expect(reader.completePlanPhases).toHaveLength(3);
  }
});

test("head-declared plan byte and collection limits apply in addition to generated schema bounds", () => {
  const bounds: Array<Partial<RunEvidenceHead["plan"]["limits"]>> = [
    { maxArtifacts: 3 }, { maxRawBytes: 1 }, { maxNodes: 0 }, { maxNodeKindBytes: 1 }, { maxNodeLabelBytes: 1 },
  ];
  for (const limit of bounds) {
    const records = fixture();
    const head = records[0] as RunEvidenceHead;
    records[0] = { ...head, plan: { ...head.plan, limits: { ...head.plan.limits, ...limit } } };
    const reader = decoder(records);
    expect(() => reader.push(encoded(records))).toThrow(WireValidationError);
  }
  const records = fixture();
  for (let index = 1; index <= 4; index++) {
    const phase = records[index];
    if (phase.record !== "planPhase") throw new Error("Expected plan");
    records[index] = { ...phase, artifact: { ...phase.artifact, projections: phase.artifact.projections.map((projection) => ({
      ...projection, nodes: projection.nodes.map((node) => ({ ...node, nativeLabel: index === 4 ? "🌒" : "ok" })),
    })) } };
  }
  const head = records[0] as RunEvidenceHead;
  records[0] = { ...head, plan: { ...head.plan, limits: { ...head.plan.limits, maxNodeLabelBytes: 3 } } };
  const reader = decoder(records);
  expect(() => reader.push(encoded(records))).toThrow("UTF-8 byte limit");
  expect(reader.completePlanPhases).toHaveLength(3);
});

test("truncated plan graphs retain honest shortfalls while metric references stay on collected executed phases", () => {
  const records = fixture();
  const plan = records[1];
  if (plan.record !== "planPhase") throw new Error("Expected plan");
  records[1] = { ...plan, artifact: { ...plan.artifact, projections: plan.artifact.projections.map((projection) => ({
    ...projection, completeness: "truncated", warnings: ["Native node label was shortened."],
    nodes: projection.nodes.map((node) => ({ ...node,
      shortfalls: [{ kind: "nodeLabelBytes", limit: 128, omitted: 10, atLeast: false, warningIndices: [0] }],
    })),
  })) } };
  const reader = decoder(records);
  reader.push(encoded(records));
  expect(reader.finish().planPhases[0].projections[0].nodes[0].shortfalls).toHaveLength(1);
  const bad = fixture();
  bad[1] = { ...plan, artifact: { ...plan.artifact, projections: plan.artifact.projections.map((projection) => ({
    ...projection, nodes: projection.nodes.map((node) => ({ ...node, operatorInstanceId: 0 })),
  })) } };
  expect(() => decoder(bad).push(encoded(bad))).toThrow("collected executed phase");
});
