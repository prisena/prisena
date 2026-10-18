import { expect, test } from "bun:test";
import { RunEvidenceDecoder, type RunEvidenceHead } from "../src/api/runEvidence";
import { WireValidationError } from "../src/api/wire";
import type { RunEvidenceRecordV1, RunPlanNodeShortfallV1 } from "../src/generated/wire/types";
import { parquetDocument } from "./documentFixtures";
import { recordedRunEvidence } from "./tabularFixtures";

/**
 * A plan phase's node shortfalls, as the recorded Worker segment carries
 * them: a projection cuts only its own graph, so no kind names a metric
 * (ADR-0180 decision 14), and a fact that breaks its projection's rules
 * refuses the phase rather than being normalized away.
 */

const encoder = new TextEncoder();

function recordedRecords(): RunEvidenceRecordV1[] {
  return new TextDecoder().decode(parquetDocument.queryEvidence()).split("\n")
    .filter((line) => line.length > 0).map((line) => JSON.parse(line) as RunEvidenceRecordV1);
}

const PLANNED = 3; // head, two logical phases, then physical.planned
const warning = "Physical operator label was truncated from 5000 to 4096 UTF-8 bytes.";

/** The recorded segment with the Planned phase's first node stating `facts`. */
function withFacts(facts: readonly RunPlanNodeShortfallV1[], completeness: "complete" | "truncated" = "truncated"): RunEvidenceRecordV1[] {
  const records = recordedRecords();
  const phase = records[PLANNED];
  if (phase?.record !== "planPhase" || phase.artifact.phase.nativeId !== "physical.planned") throw new Error("the recorded Planned phase");
  const [projection] = phase.artifact.projections;
  records[PLANNED] = { ...phase, artifact: { ...phase.artifact, projections: [{
    ...projection, completeness, warnings: [warning],
    nodes: projection.nodes.map((node, index) => index === 0 ? { ...node, shortfalls: facts } : node),
  }] } };
  return records;
}

/** Decode `records` whole: the refusal, or `null`, and the phases admitted before it. */
function decode(records: readonly RunEvidenceRecordV1[]) {
  const head = records[0] as RunEvidenceHead;
  const bytes = encoder.encode(records.map((record) => JSON.stringify(record)).join("\n") + "\n");
  const reader = new RunEvidenceDecoder({ maxBytes: bytes.byteLength, expected: head });
  try {
    reader.push(bytes);
    reader.finish();
    return { refusal: null, phases: reader.completePlanPhases.length };
  } catch (error) {
    if (!(error instanceof WireValidationError)) throw error;
    return { refusal: error.message, phases: reader.completePlanPhases.length };
  }
}

const fact: RunPlanNodeShortfallV1 = { kind: "nodeLabelBytes", limit: 4096, omitted: 904, atLeast: false, warningIndices: [0] };

test("the recorded segment's plan phases decode with projection-only shortfall kinds", () => {
  const evidence = recordedRunEvidence();
  expect(evidence.plan.artifacts).toHaveLength(4);
  for (const artifact of evidence.plan.artifacts) {
    for (const node of artifact.projections[0].nodes) {
      for (const shortfall of node.shortfalls ?? []) expect(shortfall.kind.startsWith("metric")).toBe(false);
    }
  }
  expect(decode(withFacts([fact])).refusal).toBeNull();
});

test("node facts with foreign warning indices, repeated kinds or another limit refuse their phase", () => {
  for (const facts of [
    [{ ...fact, warningIndices: [1] }], [fact, fact],
    [{ ...fact, limit: 4097 }], [{ ...fact, omitted: 0 }],
    [{ ...fact, warningIndices: [0, 0] }],
  ]) {
    const decoded = decode(withFacts(facts));
    expect(decoded.refusal).toContain("node shortfall is inconsistent with its projection");
    // The phases before it stay admitted; it and those after it do not.
    expect(decoded.phases).toBe(2);
  }
});

test("a shortfall cannot stand on a projection that claims to be complete", () => {
  expect(decode(withFacts([fact], "complete")).refusal).toContain("complete projection carries a shortfall");
});

test("an unvisited node root cannot claim an exact omitted subtree count", () => {
  const nodeFact: RunPlanNodeShortfallV1 = { kind: "nodes", limit: 2048, omitted: 1, atLeast: false, warningIndices: [] };
  expect(decode(withFacts([nodeFact])).refusal).toContain("node shortfall is inconsistent with its projection");
  expect(decode(withFacts([{ ...nodeFact, atLeast: true }])).refusal).toBeNull();
});

test("a node without facts states none, and a metric kind is no shortfall at all", () => {
  expect(recordedRunEvidence().plan.artifacts[2].projections[0].nodes.every((node) => node.shortfalls === undefined)).toBe(true);
  const metricFact = { ...fact, kind: "metrics" } as unknown as RunPlanNodeShortfallV1;
  expect(decode(withFacts([metricFact])).refusal).toContain("Run Evidence record");
});
