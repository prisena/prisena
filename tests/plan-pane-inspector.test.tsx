import { describe, expect, test } from "bun:test";
import { PlanComparePane } from "../src/components/plan/PlanComparePane";
import { PlanPane } from "../src/components/plan/PlanPane";
import { PlanNodeInspector } from "../src/components/plan/PlanNodeInspector";
import {
  resolvePlanInspectorEvidence,
  type PlanInspectorProjection,
} from "../src/components/plan/PlanInspectorProjectionContext";
import type { PlanArtifact, QueryRun } from "../src/types";
import {
  mockPlanArtifactFor,
  requiredOperatorProjection,
} from "./planEvidenceFixtures";
import { mockQueryRun } from "./tabularFixtures";
import { attributeOf, englishMarkup as render, openingTag } from "./markupQueries";

describe("single-Artifact Plan Inspector disclosure", () => {
  test("wraps the populated Plan panel in the shared, initially expanded disclosure", () => {
    const markup = renderPlan(mockQueryRun);
    const toggle = openingTag(markup, "data-panel-disclosure", "true");
    const bodyId = attributeOf(toggle, "aria-controls");

    expect(toggle).toContain('aria-expanded="true"');
    expect(bodyId).not.toBe("");
    expect(markup).toContain(`id="${bodyId}"`);
    expect(markup).toContain('role="tablist" aria-label="Native Plan phase"');
    expect(markup).toContain('role="tabpanel"');
  });

  test("resolves typed operator evidence for the Outline Inspector", () => {
    const resolved = resolvePlanInspectorEvidence(mockQueryRun, null);
    expect(resolved).not.toBeNull();
    const markup = render(
      <PlanNodeInspector
        artifact={resolved!.artifact}
        node={resolved!.node}
      />,
    );

    expect(markup).toContain("outputSchema");
    expect(markup).toContain("|-- borough: utf8 (nullable = true)");
    expect(markup).toContain("<pre>");
  });

  test("keeps the unavailable Plan body mounted behind the same disclosure contract", () => {
    const markup = render(<PlanPane query={null} />);
    const toggle = openingTag(markup, "data-panel-disclosure", "true");
    const bodyId = attributeOf(toggle, "aria-controls");

    expect(toggle).toContain('aria-expanded="true"');
    expect(markup).toContain(`id="${bodyId}"`);
    expect(markup).toContain("Run a query to capture engine-native Plan evidence.");
  });

  test("gives Profile the full central Plan surface without a second Inspector column", () => {
    const markup = renderPlan(mockQueryRun);

    expect(markup).toContain('role="region" aria-label="Profile"');
    expect(markup).not.toContain("captured operator evidence");
  });

  test("gives Map the same full central surface", () => {
    const artifact = withoutMetrics(mockPlanArtifactFor("physical.executed"));
    const markup = renderPlan(queryWithArtifact(artifact));

    expect(markup).toContain('role="region" aria-label="Map"');
    expect(markup).not.toContain("captured operator evidence");
  });

  test("does not expose a single-Artifact Inspector control for Raw-only evidence", () => {
    const artifact = { ...mockPlanArtifactFor("physical.executed"), projections: [] };
    const markup = renderPlan(queryWithArtifact(artifact));

    expect(markup).toContain('role="region" aria-label="Raw Plan artifact for Physical executed"');
    expect(markup).not.toContain("captured operator evidence");
  });

  test("wraps Phase Pair content while keeping its header actions outside the toggle", () => {
    const markup = render(
      <PlanComparePane
        runId={mockQueryRun.runId}
        evidence={mockQueryRun.planEvidence}
        height="fill"
        onClose={() => {}}
      />,
    );
    const toggle = openingTag(markup, "data-panel-disclosure", "true");
    const bodyId = attributeOf(toggle, "aria-controls");
    const toggleMarkup = markup.match(/<button[^>]*data-panel-disclosure="true"[\s\S]*?<\/button>/)?.[0] ?? "";

    expect(toggle).toContain('aria-expanded="true"');
    expect(markup).toContain(`id="${bodyId}"`);
    expect(toggleMarkup).not.toContain("Single phase");
    expect(markup).toContain("Single phase");
    // Its evidence trays stay outside any single-Artifact Inspector.
    expect(markup).not.toContain("captured operator evidence");
  });

  test("never recreates a central Inspector when multiple Plan Panes render", () => {
    const markup = render(
      <>
        <PlanPane query={mockQueryRun} />
        <PlanPane query={{ ...mockQueryRun, runId: "run · independent-pane" }} />
      </>,
    );
    expect(markup).not.toContain("captured operator evidence");
  });

  test("keeps selection IDs scoped to one exact Run and Artifact", () => {
    const artifact = mockPlanArtifactFor("physical.executed");
    const projection = requiredOperatorProjection(artifact);
    const nonRoot = projection.nodes.find(
      (node) => !projection.roots.includes(node.id),
    );
    expect(nonRoot).toBeDefined();
    // Inspects that node's Profile in this Run's Artifact unless a case changes one field.
    const resolve = (change: Partial<PlanInspectorProjection>) => resolvePlanInspectorEvidence(mockQueryRun, {
      runId: mockQueryRun.runId,
      mode: "inspect",
      artifactId: artifact.artifactId,
      nodeId: nonRoot!.id,
      representation: "profile",
      ...change,
    });

    const selected = resolve({});
    expect(selected?.artifact.artifactId).toBe(artifact.artifactId);
    expect(selected?.node?.id).toBe(nonRoot!.id);

    const staleRun = resolve({ runId: "run · stale" });
    expect(staleRun?.node?.id).not.toBe(nonRoot!.id);

    const unknownArtifact = resolve({ artifactId: "artifact · stale" });
    expect(unknownArtifact?.node?.id).not.toBe(nonRoot!.id);
    expect(resolve({ mode: "phasePair" })).toBeNull();
    expect(resolve({ representation: "raw" })).toBeNull();
  });
});

function renderPlan(query: QueryRun) {
  return render(<PlanPane query={query} />);
}

function withoutMetrics(artifact: PlanArtifact): PlanArtifact {
  return {
    ...artifact,
    projections: artifact.projections.map((projection) => ({
      ...projection,
      nodes: projection.nodes.map((node) => ({ ...node, metrics: [] })),
    })),
  };
}

function queryWithArtifact(artifact: PlanArtifact): QueryRun {
  return {
    ...mockQueryRun,
    runId: `run · ${artifact.artifactId}`,
    planEvidence: {
      ...mockQueryRun.planEvidence,
      artifacts: [artifact],
    },
  };
}
