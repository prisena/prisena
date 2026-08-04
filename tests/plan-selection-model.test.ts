import { describe, expect, test } from "bun:test";
import { mockQueryResult } from "../src/mockData";
import type { PlanArtifact } from "../src/types";
import {
  operatorProjection,
  rememberPlanProjectionNode,
  selectedPlanProjectionNode,
} from "../src/components/plan/planModel";

describe("Artifact-local Plan selection", () => {
  test("derives a valid root when the Artifact has no usable remembered node", () => {
    const artifact = artifactFor("logical.optimized");
    const projection = requiredProjection(artifact);

    expect(selectedPlanProjectionNode(artifact, new Map())?.id).toBe(projection.roots[0]);
    expect(selectedPlanProjectionNode(
      artifact,
      new Map([[artifact.artifactId, "stale-node"]]),
    )?.id).toBe(projection.roots[0]);

    const invalidRoots = withProjection(artifact, {
      roots: ["missing-root"],
    });
    expect(selectedPlanProjectionNode(invalidRoots, new Map())?.id).toBe(
      requiredProjection(invalidRoots).nodes[0]?.id,
    );
  });

  test("returns null when the Artifact has no supported operator Projection", () => {
    const rawOnly = { ...artifactFor("logical.optimized"), projections: [] };

    expect(selectedPlanProjectionNode(rawOnly, new Map())).toBeNull();
  });

  test("restores each Artifact's own remembered node without cross-Artifact matching", () => {
    const artifactA = artifactFor("logical.optimized");
    const artifactB = artifactFor("physical.executed");
    const nodeA = requiredProjection(artifactA).nodes.at(-1)!;
    const nodeB = requiredProjection(artifactB).nodes.at(-1)!;

    let selections: ReadonlyMap<string, string> = new Map();
    selections = rememberPlanProjectionNode(selections, artifactA, nodeA.id);
    expect(selectedPlanProjectionNode(artifactA, selections)).toBe(nodeA);
    expect(selectedPlanProjectionNode(artifactB, selections)?.id).toBe(
      requiredProjection(artifactB).roots[0],
    );

    selections = rememberPlanProjectionNode(selections, artifactB, nodeB.id);
    expect(selectedPlanProjectionNode(artifactA, selections)).toBe(nodeA);
    expect(selectedPlanProjectionNode(artifactB, selections)).toBe(nodeB);
  });

  test("scopes identical node IDs by Artifact ID", () => {
    const artifactA = artifactFor("logical.optimized");
    const projectionA = requiredProjection(artifactA);
    const selectedA = projectionA.nodes.at(-1)!;
    const artifactB: PlanArtifact = {
      ...artifactA,
      artifactId: "mock.logical.same-node-ids",
      projections: [{
        ...projectionA,
        derivedFrom: "mock.logical.same-node-ids",
      }],
    };

    const selections = rememberPlanProjectionNode(new Map(), artifactA, selectedA.id);

    expect(selectedPlanProjectionNode(artifactA, selections)).toBe(selectedA);
    expect(selectedPlanProjectionNode(artifactB, selections)?.id).toBe(projectionA.roots[0]);
  });

  test("remembers only nodes owned by the current supported Projection", () => {
    const artifactA = artifactFor("logical.optimized");
    const artifactB = artifactFor("physical.executed");
    const nodeA = requiredProjection(artifactA).nodes[2];
    const foreignNode = requiredProjection(artifactB).nodes[2];
    const initial: ReadonlyMap<string, string> = new Map([["other-artifact", "other-node"]]);

    const remembered = rememberPlanProjectionNode(initial, artifactA, nodeA.id);
    expect(remembered).not.toBe(initial);
    expect(initial.has(artifactA.artifactId)).toBe(false);
    expect(remembered.get("other-artifact")).toBe("other-node");
    expect(remembered.get(artifactA.artifactId)).toBe(nodeA.id);
    expect(rememberPlanProjectionNode(remembered, artifactA, nodeA.id)).toBe(remembered);
    expect(rememberPlanProjectionNode(remembered, artifactA, foreignNode.id)).toBe(remembered);
    expect(rememberPlanProjectionNode(remembered, artifactA, "unknown-node")).toBe(remembered);

    const rawOnly = { ...artifactA, projections: [] };
    expect(rememberPlanProjectionNode(remembered, rawOnly, nodeA.id)).toBe(remembered);
  });
});

function artifactFor(nativeId: string) {
  const artifact = mockQueryResult.planEvidence.artifacts.find(
    (candidate) => candidate.phase.nativeId === nativeId,
  );
  if (!artifact) throw new Error(`mock Plan Artifact ${nativeId} is required`);
  return artifact;
}

function requiredProjection(artifact: PlanArtifact) {
  const projection = operatorProjection(artifact);
  if (!projection) throw new Error(`operator Projection for ${artifact.artifactId} is required`);
  return projection;
}

function withProjection(
  artifact: PlanArtifact,
  changes: Partial<ReturnType<typeof requiredProjection>>,
): PlanArtifact {
  const projection = requiredProjection(artifact);
  return {
    ...artifact,
    projections: [{ ...projection, ...changes }],
  };
}
