import { describe, expect, test } from "bun:test";
import {
  PLAN_REPRESENTATIONS,
  rawLineOfNode,
  rememberPlanRepresentation,
  resolvePlanRepresentation,
  selectedPlanRepresentation,
  type PlanRepresentation,
} from "../src/components/plan/planModel";
import type { PlanArtifact } from "../src/types";
import { mockPlanArtifactFor as artifactFor } from "./planEvidenceFixtures";
import { recordedQueryRun } from "./tabularFixtures";

/** `artifact` with a projection that draws no operator: only its Raw text reads it. */
function drawsNothing(artifact: PlanArtifact): PlanArtifact {
  const [projection] = artifact.projections;
  return { ...artifact, projections: [{ ...projection, nodes: [], edges: [], roots: [] }] };
}

describe("Artifact-local Plan representation", () => {
  test("a Plan phase is drawn as its Map or its Raw text; Profile is the Run page's own view (ADR-0182)", () => {
    expect(PLAN_REPRESENTATIONS).toEqual(["map", "raw"]);
  });

  test("derives the best available default for each Artifact", () => {
    const logical = artifactFor("logical.optimized");
    const executed = artifactFor("physical.executed");
    const rawOnly = drawsNothing(logical);

    // Captured metrics no longer make an Artifact open on Profile.
    expect(resolvePlanRepresentation(executed)).toBe("map");
    expect(resolvePlanRepresentation(logical)).toBe("map");
    expect(resolvePlanRepresentation(rawOnly)).toBe("raw");
    expect(resolvePlanRepresentation(null)).toBe("raw");
  });

  test("fails unavailable requests closed to the Artifact's own default", () => {
    const logical = artifactFor("logical.optimized");
    const rawOnly = drawsNothing(logical);

    expect(resolvePlanRepresentation(rawOnly, "map")).toBe("raw");
    expect(resolvePlanRepresentation(rawOnly, "raw")).toBe("raw");
    expect(resolvePlanRepresentation(logical, "raw")).toBe("raw");
  });

  test("restores independent representation choices for each Artifact", () => {
    const logical = artifactFor("logical.optimized");
    const executed = artifactFor("physical.executed");
    let representations: ReadonlyMap<string, PlanRepresentation> = new Map();

    expect(selectedPlanRepresentation(logical, representations)).toBe("map");
    expect(selectedPlanRepresentation(executed, representations)).toBe("map");

    representations = rememberPlanRepresentation(representations, logical, "raw");
    expect(selectedPlanRepresentation(logical, representations)).toBe("raw");
    expect(selectedPlanRepresentation(executed, representations)).toBe("map");

    representations = rememberPlanRepresentation(representations, executed, "raw");
    expect(selectedPlanRepresentation(logical, representations)).toBe("raw");
    expect(selectedPlanRepresentation(executed, representations)).toBe("raw");
  });

  test("rejects unavailable writes and updates valid choices immutably", () => {
    const logical = artifactFor("logical.optimized");
    const rawOnly = drawsNothing(logical);
    const initial: ReadonlyMap<string, PlanRepresentation> = new Map([
      ["other-artifact", "raw"],
    ]);

    expect(rememberPlanRepresentation(initial, rawOnly, "map")).toBe(initial);

    const remembered = rememberPlanRepresentation(initial, logical, "raw");
    expect(remembered).not.toBe(initial);
    expect(initial.has(logical.artifactId)).toBe(false);
    expect(remembered.get("other-artifact")).toBe("raw");
    expect(remembered.get(logical.artifactId)).toBe("raw");
    expect(rememberPlanRepresentation(remembered, logical, "raw")).toBe(remembered);
  });

  test("falls back to the reader's last choice for any Plan, where the Artifact can draw it", () => {
    // ADR-0173: the pane's own choice for an Artifact first, then the
    // remembered preference — Map or Raw since ADR-0182 — then the default.
    const logical = artifactFor("logical.optimized");
    const executed = artifactFor("physical.executed");
    const rawOnly = drawsNothing(logical);
    const none: ReadonlyMap<string, PlanRepresentation> = new Map();

    expect(selectedPlanRepresentation(executed, none, "map")).toBe("map");
    expect(selectedPlanRepresentation(logical, none, "raw")).toBe("raw");
    expect(selectedPlanRepresentation(rawOnly, none, "map")).toBe("raw");
    const chosen = rememberPlanRepresentation(none, executed, "raw");
    expect(selectedPlanRepresentation(executed, chosen, "map")).toBe("raw");
  });
});

describe("an operator's line in Raw (ADR-0182 decision 4)", () => {
  /** An artifact whose Raw text prints `lines` and whose projection lists `labels`, one operator each. */
  function artifactWith(labels: readonly string[], lines: readonly string[]): PlanArtifact {
    const base = artifactFor("physical.executed");
    const projection = base.projections[0]!;
    const nodes = labels.map((label, index) => ({
      ...projection.nodes[0]!, id: `${base.artifactId}/node/${index}`, nativeLabel: label,
    }));
    return {
      ...base,
      raw: { ...base.raw, text: lines.join("\n") },
      projections: [{ ...projection, nodes, roots: [nodes[0]!.id], edges: [] }],
    };
  }

  test("finds the line that begins with the operator's own label, past its metrics and schema", () => {
    const artifact = artifactWith(
      ["ProjectionExec: expr=[a]", "FilterExec: a > 1", "DataSourceExec: file_groups={1 group}"],
      [
        "ProjectionExec: expr=[a], metrics=[output_rows=2], schema=[a:Int64]",
        "  FilterExec: a > 1, metrics=[output_rows=2]",
        "    DataSourceExec: file_groups={1 group}",
      ],
    );
    expect(rawLineOfNode(artifact, `${artifact.artifactId}/node/0`)).toBe(0);
    expect(rawLineOfNode(artifact, `${artifact.artifactId}/node/1`)).toBe(1);
    expect(rawLineOfNode(artifact, `${artifact.artifactId}/node/2`)).toBe(2);
    expect(rawLineOfNode(artifact, "unknown-node")).toBeNull();
  });

  test("a label several operators share is matched by its place, and never by a line it only prefixes", () => {
    const artifact = artifactWith(
      ["RepartitionExec: partitioning=RoundRobin", "ProjectionExec: expr=[a]", "RepartitionExec: partitioning=RoundRobin"],
      [
        "RepartitionExec: partitioning=RoundRobin, metrics=[]",
        "  ProjectionExec: expr=[a, b]",
        "    ProjectionExec: expr=[a]",
        "      RepartitionExec: partitioning=RoundRobin",
      ],
    );
    expect(rawLineOfNode(artifact, `${artifact.artifactId}/node/0`)).toBe(0);
    expect(rawLineOfNode(artifact, `${artifact.artifactId}/node/1`)).toBe(2);
    expect(rawLineOfNode(artifact, `${artifact.artifactId}/node/2`)).toBe(3);
  });

  test("locates every operator of a recorded DataFusion phase, whose labels end in a line break", () => {
    for (const artifact of recordedQueryRun.evidence.plan.artifacts) {
      const projection = artifact.projections.find((candidate) => candidate.schema.name === "prisena.operator-graph");
      if (!projection) continue;
      const lines = artifact.raw.text.split("\n");
      const located = projection.nodes.map((node) => rawLineOfNode(artifact, node.id));
      expect(located.every((line) => line !== null)).toBe(true);
      // Each on its own line, the one that begins with its label.
      expect(new Set(located).size).toBe(located.length);
      projection.nodes.forEach((node, index) => {
        expect(lines[located[index]!]!.trimStart().startsWith(node.nativeLabel.split("\n")[0]!.trimEnd())).toBe(true);
      });
    }
  });

  test("locates nothing where the Raw text and the projection disagree on how often a label occurs", () => {
    // A cut Raw text, or an embedded subquery the projection did not draw.
    const cut = artifactWith(["SortExec: a", "SortExec: a"], ["SortExec: a"]);
    expect(rawLineOfNode(cut, `${cut.artifactId}/node/0`)).toBeNull();
    const extra = artifactWith(["SortExec: a"], ["SortExec: a", "  SortExec: a"]);
    expect(rawLineOfNode(extra, `${extra.artifactId}/node/0`)).toBeNull();
  });
});
