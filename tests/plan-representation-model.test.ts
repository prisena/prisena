import { describe, expect, test } from "bun:test";
import { mockQueryResult } from "../src/mockData";
import type { PlanArtifact } from "../src/types";
import {
  rememberPlanRepresentation,
  resolvePlanRepresentation,
  selectedPlanRepresentation,
  type PlanRepresentation,
} from "../src/components/plan/planModel";

describe("Artifact-local Plan representation", () => {
  test("derives the best available default for each Artifact", () => {
    const logical = artifactFor("logical.optimized");
    const executed = artifactFor("physical.executed");
    const rawOnly = { ...logical, projections: [] };

    expect(resolvePlanRepresentation(executed)).toBe("profile");
    expect(resolvePlanRepresentation(logical)).toBe("map");
    expect(resolvePlanRepresentation(rawOnly)).toBe("raw");
    expect(resolvePlanRepresentation(null)).toBe("raw");
  });

  test("fails unavailable requests closed to the Artifact's own default", () => {
    const logical = artifactFor("logical.optimized");
    const rawOnly = { ...logical, projections: [] };

    expect(resolvePlanRepresentation(logical, "profile")).toBe("map");
    expect(resolvePlanRepresentation(rawOnly, "map")).toBe("raw");
    expect(resolvePlanRepresentation(rawOnly, "profile")).toBe("raw");
    expect(resolvePlanRepresentation(rawOnly, "raw")).toBe("raw");
  });

  test("restores independent representation choices for each Artifact", () => {
    const logical = artifactFor("logical.optimized");
    const executed = artifactFor("physical.executed");
    let representations: ReadonlyMap<string, PlanRepresentation> = new Map();

    expect(selectedPlanRepresentation(logical, representations)).toBe("map");
    expect(selectedPlanRepresentation(executed, representations)).toBe("profile");

    representations = rememberPlanRepresentation(representations, logical, "raw");
    expect(selectedPlanRepresentation(logical, representations)).toBe("raw");
    expect(selectedPlanRepresentation(executed, representations)).toBe("profile");

    representations = rememberPlanRepresentation(representations, executed, "map");
    expect(selectedPlanRepresentation(logical, representations)).toBe("raw");
    expect(selectedPlanRepresentation(executed, representations)).toBe("map");
  });

  test("rejects unavailable writes and updates valid choices immutably", () => {
    const logical = artifactFor("logical.optimized");
    const initial: ReadonlyMap<string, PlanRepresentation> = new Map([
      ["other-artifact", "raw"],
    ]);

    expect(rememberPlanRepresentation(initial, logical, "profile")).toBe(initial);

    const remembered = rememberPlanRepresentation(initial, logical, "raw");
    expect(remembered).not.toBe(initial);
    expect(initial.has(logical.artifactId)).toBe(false);
    expect(remembered.get("other-artifact")).toBe("raw");
    expect(remembered.get(logical.artifactId)).toBe("raw");
    expect(rememberPlanRepresentation(remembered, logical, "raw")).toBe(remembered);
  });

  test("revalidates a remembered representation against current capabilities", () => {
    const logical = artifactFor("logical.optimized");
    const stale = new Map<string, PlanRepresentation>([
      [logical.artifactId, "profile"],
    ]);

    expect(selectedPlanRepresentation(logical, stale)).toBe("map");
  });
});

function artifactFor(nativeId: string): PlanArtifact {
  const artifact = mockQueryResult.planEvidence.artifacts.find(
    (candidate) => candidate.phase.nativeId === nativeId,
  );
  if (!artifact) throw new Error(`mock Plan Artifact ${nativeId} is required`);
  return artifact;
}
