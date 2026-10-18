import { expect, test } from "bun:test";
import { RunEvidenceDecoder, type RunEvidenceDecoderOptions, type RunEvidenceHead } from "../src/api/runEvidence";
import { WireValidationError } from "../src/api/wire";
import type { RunEvidenceRecordV1, RunPlanArtifactV1, RunPlanProjectionV1 } from "../src/generated/wire/types";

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

/** Every phase carries exactly one projection; tests change that one. */
function withProjection(artifact: RunPlanArtifactV1, change: (projection: RunPlanProjectionV1) => RunPlanProjectionV1): RunPlanArtifactV1 {
  return { ...artifact, projections: [change(artifact.projections[0])] };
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
    (artifact) => withProjection(artifact, (projection) => ({ ...projection, derivedFrom: "another-artifact" })),
    (artifact) => withProjection(artifact, (projection) => ({ ...projection, roots: ["missing"] })),
    (artifact) => withProjection(artifact, (projection) => ({ ...projection,
      edges: [{ source: projection.nodes[0].id, target: "missing", kind: "input" }] })),
    (artifact) => withProjection(artifact, (projection) => ({ ...projection,
      edges: [{ source: projection.nodes[0].id, target: projection.nodes[0].id, kind: "input" }] })),
    (artifact) => withProjection(artifact, (projection) => ({ ...projection,
      nodes: [...projection.nodes, projection.nodes[0]] })),
    (artifact) => withProjection(artifact, (projection) => ({ ...projection,
      nodes: projection.nodes.map((node) => ({ ...node, id: "foreign/node/0" })) })),
    (artifact) => withProjection(artifact, (projection) => ({ ...projection,
      nodes: [...projection.nodes, { ...projection.nodes[0], id: `${artifact.artifactId}/node/1` }] })),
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
    records[index] = { ...phase, artifact: withProjection(phase.artifact, (projection) => ({
      ...projection, nodes: projection.nodes.map((node) => ({ ...node, nativeLabel: index === 4 ? "🌒" : "ok" })),
    })) };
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
  records[1] = { ...plan, artifact: withProjection(plan.artifact, (projection) => ({
    ...projection, completeness: "truncated", warnings: ["Native node label was shortened."],
    nodes: projection.nodes.map((node) => ({ ...node,
      shortfalls: [{ kind: "nodeLabelBytes", limit: 128, omitted: 10, atLeast: false, warningIndices: [0] }],
    })),
  })) };
  const reader = decoder(records);
  reader.push(encoded(records));
  expect(reader.finish().planPhases[0].projections[0].nodes[0].shortfalls).toHaveLength(1);
  const bad = fixture();
  bad[1] = { ...plan, artifact: withProjection(plan.artifact, (projection) => ({
    ...projection, nodes: projection.nodes.map((node) => ({ ...node, operatorInstanceId: 0 })),
  })) };
  expect(() => decoder(bad).push(encoded(bad))).toThrow("collected executed phase");
});

/** The decoder's refusal of a whole segment, or null when it decodes. */
function refusal(records: readonly RunEvidenceRecordV1[]): string | null {
  const reader = decoder(records);
  try {
    reader.push(encoded(records));
    reader.finish();
    return null;
  } catch (error) {
    if (!(error instanceof WireValidationError)) throw error;
    return error.message;
  }
}

function decodes(records: readonly RunEvidenceRecordV1[]): boolean {
  return refusal(records) === null;
}

test("a complete segment holds exactly the four plan phases in the executor's order", () => {
  for (const off of [false, true]) {
    const records = fixture({ off });
    expect(decodes(records)).toBe(true);
    const [head, ...rest] = records;
    const phases = rest.slice(0, 4);
    const after = rest.slice(4);
    for (const kept of [0, 1, 2, 3]) {
      // The end record still states four phases; the decoder counts them.
      expect(refusal([head, ...phases.slice(0, kept), ...after])).toContain("every plan phase it keeps");
    }
    const end = after.at(-1)!;
    if (end.record !== "end") throw new Error("Expected end");
    // An end stating fewer phases fits the schema, but a segment that keeps
    // all four must hold them.
    expect(decodes([head, ...phases.slice(0, 3), ...after.slice(0, -1), { ...end, planPhases: 3 }])).toBe(false);
    expect(refusal([head, phases[1], phases[0], phases[2], phases[3], ...after])).toContain("identity or order");
    expect(refusal([head, ...phases, phases[3], ...after])).toContain("plan-phase limit");
  }
  const changes: Array<(artifact: RunPlanArtifactV1) => RunPlanArtifactV1> = [
    (artifact) => ({ ...artifact, phase: { ...artifact.phase, nativeId: "physical.analyzed" } }),
    (artifact) => ({ ...artifact, phase: { ...artifact.phase, order: 4 } }),
    (artifact) => ({ ...artifact, phase: { ...artifact.phase, family: "logical" } }),
    (artifact) => ({ ...artifact, executionBinding: "planOnly" }),
  ];
  for (const change of changes) {
    for (const position of [2, 3]) {
      const records = fixture();
      const phase = records[1 + position];
      if (phase.record !== "planPhase") throw new Error("Expected plan");
      records[1 + position] = { ...phase, artifact: change(phase.artifact) };
      expect(refusal(records)).toContain("identity or order");
    }
  }
  const logical = fixture();
  const first = logical[1];
  if (first.record !== "planPhase") throw new Error("Expected plan");
  logical[1] = { ...first, artifact: { ...first.artifact, executionBinding: "sameExecutionInstance" } };
  expect(refusal(logical)).toContain("identity or order");
});

/**
 * Acceptance findings 1 and 2: a segment holds only the plan phases its
 * Worker kept, as its Run's envelope names them — each in its executor
 * place, the others skipped — and its end counts exactly those.
 */
test("a segment that kept fewer phases holds exactly those, each in its own place", () => {
  for (const off of [false, true]) {
    const records = fixture({ off });
    const [head, ...rest] = records;
    const phases = rest.slice(0, 4);
    const after = rest.slice(4);
    const end = after.at(-1)!;
    if (end.record !== "end" || head.record !== "head") throw new Error("Expected head and end");
    const keeping = (planPhases: readonly number[], kept: readonly RunEvidenceRecordV1[]) => {
      const segment = [head, ...kept, ...after.slice(0, -1), { ...end, planPhases: kept.length }];
      const reader = new RunEvidenceDecoder({ maxBytes: encoded(segment).length, expected: head, planPhases });
      try {
        reader.push(encoded(segment));
        return reader.finish();
      } catch (error) {
        if (!(error instanceof WireValidationError)) throw error;
        return error.message;
      }
    };
    // The Optimized phase not kept: the others, in order, and the Executed
    // one still links its instance.
    const skipped = keeping([0, 2, 3], [phases[0], phases[2], phases[3]]);
    if (typeof skipped === "string") throw new Error(skipped);
    expect(skipped.planPhases.map((phase) => phase.phase.order)).toEqual([0, 2, 3]);
    expect(skipped.end.planPhases).toBe(3);
    // The Executed phase not kept: the metrics stand without it.
    const unlinked = keeping([0, 1, 2], phases.slice(0, 3));
    if (typeof unlinked === "string") throw new Error(unlinked);
    expect(unlinked.operators).toHaveLength(off ? 0 : 1);
    // No phase kept at all.
    const none = keeping([], []);
    if (typeof none === "string") throw new Error(none);
    expect(none.planPhases).toEqual([]);
    // A phase the envelope named not kept, or one out of its place, is another segment.
    expect(keeping([0, 2, 3], [phases[0], phases[1], phases[3]])).toContain("identity or order");
    expect(keeping([0, 2, 3], [phases[0], phases[3], phases[2]])).toContain("identity or order");
    expect(keeping([0, 2, 3], phases)).toContain("identity or order");
    expect(keeping([0, 2, 3], [phases[0], phases[2], phases[3], phases[3]])).toContain("plan-phase limit");
    expect(keeping([0, 2, 3], [phases[0], phases[2]])).toContain("every plan phase it keeps");
  }
  // Positions out of the executor's order are no expectation at all.
  const [head] = fixture();
  if (head.record !== "head") throw new Error("Expected head");
  for (const planPhases of [[1, 0], [0, 0], [4], [-1]]) {
    expect(() => new RunEvidenceDecoder({ maxBytes: 1, expected: head, planPhases })).toThrow("executor's order");
  }
});

test("an interrupted segment keeps the plan phases that arrived complete, fewer than four", () => {
  const records = fixture();
  const reader = decoder(records);
  reader.push(encoded(records.slice(0, 3)));
  expect(reader.completePlanPhases.map((artifact) => artifact.phase.nativeId)).toEqual(["logical.unoptimized", "logical.optimized"]);
  expect(() => reader.finish()).toThrow(WireValidationError);
  expect(reader.completePlanPhases).toHaveLength(2);
  const early = decoder(records);
  expect(() => early.push(encoded([...records.slice(0, 4), ...records.slice(5)]))).toThrow("every plan phase it keeps");
  expect(early.completePlanPhases).toHaveLength(3);
});

/** A chain root → middle → leaf, drawn by both physical phases and executed as instances 0, 1 and 2. */
function linkedFixture({ kinds = ["RootExec", "MidExec", "LeafExec"], links = [0, 1, 2] as readonly (number | undefined)[] } = {}): RunEvidenceRecordV1[] {
  const base = fixture();
  const phases = base.slice(1, 5).map((record): RunEvidenceRecordV1 => {
    if (record.record !== "planPhase" || record.artifact.phase.family === "logical") return record;
    const artifact = record.artifact;
    const executed = artifact.phase.family === "runtime";
    const ids = kinds.map((_, index) => `${artifact.artifactId}/node/${index}`);
    return { ...record, artifact: withProjection(artifact, (projection) => ({ ...projection, roots: [ids[0]],
      nodes: kinds.map((kind, index) => ({ id: ids[index], nativeKind: kind, nativeLabel: kind, attributes: [],
        ...(executed && links[index] !== undefined ? { operatorInstanceId: links[index] } : {}) })),
      edges: [{ source: ids[0], target: ids[1], kind: "input" }, { source: ids[1], target: ids[2], kind: "input" }] })) };
  });
  const operators = ["RootExec", "MidExec", "LeafExec"].map((kind, instance): RunEvidenceRecordV1 => ({
    record: "operator", instance, nativeKind: kind, nativeLabel: kind, implicit: false, outputPartitions: "1",
    metrics: "notExposed", observations: 0, parents: instance === 0 ? [] : [{ parent: instance - 1, input: 0 }] }));
  return [base[0], ...phases, ...operators, { record: "end", planPhases: 4, operatorInstances: 3, observations: 0, summaries: 0 }];
}

function executedPhase(records: readonly RunEvidenceRecordV1[], change: (projection: RunPlanProjectionV1) => RunPlanProjectionV1): RunEvidenceRecordV1[] {
  return records.map((record) => record.record === "planPhase" && record.artifact.phase.family === "runtime"
    ? { ...record, artifact: withProjection(record.artifact, change) } : record);
}

function operatorKind(records: readonly RunEvidenceRecordV1[], instance: number, nativeKind: string): RunEvidenceRecordV1[] {
  return records.map((record) => record.record === "operator" && record.instance === instance ? { ...record, nativeKind } : record);
}

test("every executed node names the operator instance it draws whenever the segment holds operator records", () => {
  const records = linkedFixture();
  const reader = decoder(records);
  reader.push(encoded(records));
  const evidence = reader.finish();
  expect(evidence.planPhases[3].projections[0].nodes.map((node) => node.operatorInstanceId)).toEqual([0, 1, 2]);
  expect(evidence.planPhases[2].projections[0].nodes.every((node) => node.operatorInstanceId === undefined)).toBe(true);
  // A collected Executed phase without links, or with one node unlinked.
  expect(refusal(linkedFixture({ links: [undefined, undefined, undefined] }))).toContain("names no operator instance");
  expect(refusal(linkedFixture({ links: [0, 1, undefined] }))).toContain("names no operator instance");
  // An absent instance, and a present one of another kind.
  expect(refusal(linkedFixture({ links: [0, 1, 7] }))).toContain("an absent one");
  expect(refusal(linkedFixture({ links: [0, 1, 1] }))).toContain("different operator kind");
  // With one kind everywhere, a link that contradicts the graph's edges or
  // a projection root other than the executed root is still refused.
  const same = { kinds: ["SameExec", "SameExec", "SameExec"] };
  const uniform = (input: readonly RunEvidenceRecordV1[]) =>
    [0, 1, 2].reduce((changed, instance) => operatorKind(changed, instance, "SameExec"), [...input]);
  expect(decodes(uniform(linkedFixture(same)))).toBe(true);
  expect(refusal(uniform(linkedFixture({ ...same, links: [0, 1, 1] })))).toContain("not an edge of the executed graph");
  expect(refusal(uniform(linkedFixture({ ...same, links: [0, 2, 1] })))).toContain("not an edge of the executed graph");
  expect(refusal(executedPhase(uniform(linkedFixture(same)), (projection) => ({ ...projection,
    roots: [projection.nodes[1].id], nodes: [projection.nodes[1]], edges: [] })))).toContain("not the executed root");
  expect(decodes(executedPhase(uniform(linkedFixture(same)), (projection) => ({ ...projection,
    roots: [projection.nodes[0].id], nodes: [projection.nodes[0]], edges: [] })))).toBe(true);
});

test("an executed node kind cut by the projection's byte limit compares as a prefix of its instance's kind", () => {
  const long = `LeafExec${"x".repeat(70)}`;
  const cut = long.slice(0, 64);
  const cutLeaf = (input: readonly RunEvidenceRecordV1[], kind: string, omitted: number | null) => executedPhase(input, (projection) => ({
    ...projection, completeness: omitted === null ? projection.completeness : "truncated",
    warnings: omitted === null ? projection.warnings : ["Physical operator kind was truncated from 78 to 64 UTF-8 bytes."],
    nodes: projection.nodes.map((node, index) => index !== 2 ? node : { ...node, nativeKind: kind,
      ...(omitted === null ? {} : { shortfalls: [{ kind: "nodeKindBytes", limit: 64, omitted, atLeast: false, warningIndices: [0] }] }) }),
  }));
  const records = operatorKind(linkedFixture(), 2, long);
  expect(decodes(cutLeaf(records, cut, 14))).toBe(true);
  expect(refusal(cutLeaf(records, cut, 13))).toContain("different operator kind");
  expect(refusal(cutLeaf(records, `${cut.slice(0, 63)}y`, 14))).toContain("different operator kind");
  // The same prefix without a shortfall is a different kind, not a cut.
  expect(refusal(cutLeaf(records, cut, null))).toContain("different operator kind");
});

test("without operator records no node names an instance, and planned nodes never do", () => {
  const withoutOperators = (input: readonly RunEvidenceRecordV1[]) => input.filter((record) => record.record !== "operator")
    .map((record): RunEvidenceRecordV1 => record.record === "end" ? { ...record, operatorInstances: 0 } : record);
  // Collected but not kept: the plan phases arrive without runtime links.
  expect(decodes(withoutOperators(linkedFixture({ links: [undefined, undefined, undefined] })))).toBe(true);
  expect(refusal(withoutOperators(linkedFixture()))).toContain("does not hold");
  const planned = linkedFixture().map((record): RunEvidenceRecordV1 => record.record === "planPhase" && record.artifact.phase.family === "physical"
    ? { ...record, artifact: withProjection(record.artifact, (projection) => ({ ...projection,
      nodes: projection.nodes.map((node, index) => ({ ...node, operatorInstanceId: index })) })) } : record);
  expect(() => decoder(planned).push(encoded(planned))).toThrow("collected executed phase");
});
