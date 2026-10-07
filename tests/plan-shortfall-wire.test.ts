import { expect, test } from "bun:test";
import { decodeTabularFrame } from "../src/api/tabularPayload";
import { presentPlanEvidence } from "../src/api/planEvidence";
import { validateWire } from "../src/api/wire";
import { validateQueryRunResultHeaderV2 } from "../src/generated/wire/validators";
import type { PlanEvidence, PlanNodeShortfall } from "../src/generated/wire/types";
import { recordedQueryBytes } from "./tabularFixtures";

function wireEvidence() {
  return validateWire(decodeTabularFrame(recordedQueryBytes()).header, validateQueryRunResultHeaderV2, "test Query").planEvidence;
}
const warning = "Operator metrics were truncated at 64 items per node.";
const fact: PlanNodeShortfall = { kind: "metrics", limit: 64, omitted: 41, atLeast: false, warningIndices: [0] };
function withFacts(facts: readonly PlanNodeShortfall[], completeness: "complete" | "truncated" = "truncated"): PlanEvidence {
  const evidence = wireEvidence();
  return { ...evidence, artifacts: evidence.artifacts.map((artifact, index) => index !== 3 ? artifact : {
    ...artifact, projections: artifact.projections.map(projection => ({ ...projection, completeness, warnings: [warning],
      nodes: projection.nodes.map((node, i) => i === 0 ? { ...node, shortfalls: facts } : { ...node, shortfalls: [] }),
    })),
  }) };
}

test("generated Query validator admits the real re-recorded, bounded node shortfalls", () => {
  const evidence = wireEvidence();
  const projection = evidence.artifacts[3].projections[0];
  expect(projection.nodes.some(node => node.shortfalls?.some(f => f.kind === "metrics"))).toBe(true);
  const normalized = presentPlanEvidence(evidence);
  expect(normalized.normalizationDiagnostics ?? []).toEqual([]);
  expect(normalized.artifacts[3].projections[0].nodes).toEqual(projection.nodes);
});

test("node facts reject foreign warning indices, repeated kinds and inconsistent applied limits", () => {
  for (const facts of [
    [{ ...fact, warningIndices: [1] }], [fact, fact],
    [{ ...fact, limit: 65 }], [{ ...fact, omitted: 0 }],
    [{ ...fact, warningIndices: [0, 0] }],
  ]) {
    const evidence = presentPlanEvidence(withFacts(facts));
    expect(evidence.normalizationDiagnostics?.some(d => d.code === "lossyProjection")).toBe(true);
    const kept = evidence.artifacts[3].projections[0].nodes[0].shortfalls ?? [];
    expect(kept.length).toBeLessThan(facts.length);
  }
});

test("shortfalls cannot be presented as a complete projection even if its flag claims that", () => {
  const evidence = presentPlanEvidence(withFacts([fact], "complete"));
  expect(evidence.artifacts[3].projections[0].completeness).toBe("truncated");
  expect(evidence.normalizationDiagnostics?.some(d => d.code === "lossyProjection")).toBe(true);
});

test("unvisited node roots cannot claim an exact omitted subtree count", () => {
  const nodeFact: PlanNodeShortfall = { kind: "nodes", limit: 2048, omitted: 1, atLeast: false, warningIndices: [] };
  const rejected = presentPlanEvidence(withFacts([nodeFact]));
  expect(rejected.artifacts[3].projections[0].nodes[0].shortfalls).toEqual([]);
  expect(rejected.normalizationDiagnostics?.some(d => d.code === "lossyProjection")).toBe(true);
  const retained = presentPlanEvidence(withFacts([{ ...nodeFact, atLeast: true }]));
  expect(retained.artifacts[3].projections[0].nodes[0].shortfalls).toEqual([{ ...nodeFact, atLeast: true }]);
  expect(retained.normalizationDiagnostics ?? []).toEqual([]);
});

test("the absence of optional facts does not fabricate a location or omission count", () => {
  const evidence = withFacts([]);
  const clean: PlanEvidence = { ...evidence, artifacts: evidence.artifacts.map(a => ({ ...a,
    projections: a.projections.map(p => ({ ...p, nodes: p.nodes.map(({ shortfalls: _, ...node }) => node) })),
  })) };
  expect(presentPlanEvidence(clean).artifacts[3].projections[0].nodes.every(node => node.shortfalls === undefined)).toBe(true);
});
