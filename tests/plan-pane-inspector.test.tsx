import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { I18nProvider } from "../src/i18n";
import { mockQueryResult } from "../src/mockData";
import { PlanComparePane } from "../src/components/plan/PlanComparePane";
import { PlanPane } from "../src/components/plan/PlanPane";
import { PlanNodeInspector } from "../src/components/plan/PlanNodeInspector";
import { resolvePlanInspectorEvidence } from "../src/components/plan/PlanInspectorProjectionContext";
import type { PlanArtifact, QueryResult } from "../src/types";

describe("single-Artifact Plan Inspector disclosure", () => {
  test("wraps the populated Plan panel in the shared, initially expanded disclosure", () => {
    const markup = renderPlan(mockQueryResult);
    const toggle = panelToggle(markup);
    const bodyId = attribute(toggle, "aria-controls");

    expect(toggle).toContain('aria-expanded="true"');
    expect(bodyId).not.toBe("");
    expect(panelBody(markup, bodyId)).toContain("plan-pane__body");
    expect(markup).toContain("plan-pane__toolbar");
    expect(markup).toContain("plan-pane__artifact");
  });

  test("resolves typed operator evidence for the Outline Inspector", () => {
    const resolved = resolvePlanInspectorEvidence(mockQueryResult, null);
    expect(resolved).not.toBeNull();
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <PlanNodeInspector
          artifact={resolved!.artifact}
          node={resolved!.node}
        />
      </I18nProvider>,
    );

    expect(markup).toContain("is-output-schema");
    expect(markup).toContain("outputSchema");
    expect(markup).toContain("|-- borough: utf8 (nullable = true)");
    expect(markup).toContain("<pre>");
  });

  test("keeps the unavailable Plan body mounted behind the same disclosure contract", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <PlanPane query={null} />
      </I18nProvider>,
    );
    const toggle = panelToggle(markup);
    const bodyId = attribute(toggle, "aria-controls");

    expect(toggle).toContain('aria-expanded="true"');
    expect(panelBody(markup, bodyId)).toContain("plan-pane__body--unavailable");
    expect(markup).toContain("Run a query to capture engine-native Plan evidence.");
  });

  test("gives Profile the full central Plan surface without a second Inspector column", () => {
    const markup = renderPlan(mockQueryResult);

    expect(markup).toContain('class="plan-profile-view"');
    expect(markup).not.toContain("data-plan-inspector-toggle");
    expect(markup).not.toContain("data-plan-inspector-panel");
    expect(markup).not.toContain('class="plan-node-inspector"');
    expect(markup).not.toContain("plan-structured-view__inspector");
  });

  test("gives Map the same full central surface", () => {
    const markup = renderPlan(queryWithArtifact(withoutMetrics(preferredArtifact())));

    expect(markup).toContain('class="plan-map-module"');
    expect(markup).not.toContain("data-plan-inspector-toggle");
    expect(markup).not.toContain("data-plan-inspector-panel");
    expect(markup).not.toContain("plan-structured-view__inspector");
  });

  test("does not expose a single-Artifact Inspector control for Raw-only evidence", () => {
    const artifact = { ...preferredArtifact(), projections: [] };
    const markup = renderPlan(queryWithArtifact(artifact));

    expect(markup).toContain('class="plan-raw-view"');
    expect(markup).not.toContain("data-plan-inspector-toggle");
    expect(markup).not.toContain("data-plan-inspector-panel");
  });

  test("keeps Phase Pair evidence trays outside the single-Artifact disclosure", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <PlanComparePane
          runId={mockQueryResult.runId}
          evidence={mockQueryResult.planEvidence}
          height={420}
          onClose={() => {}}
        />
      </I18nProvider>,
    );

    expect(markup).toContain('class="panel plan-phase-pair ');
    expect(markup).not.toContain("data-plan-inspector-toggle");
    expect(markup).not.toContain("data-plan-inspector-panel");
  });

  test("wraps Phase Pair content while keeping its header actions outside the toggle", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <PlanComparePane
          runId={mockQueryResult.runId}
          evidence={mockQueryResult.planEvidence}
          height="fill"
          onClose={() => {}}
        />
      </I18nProvider>,
    );
    const toggle = panelToggle(markup);
    const bodyId = attribute(toggle, "aria-controls");
    const toggleMarkup = markup.match(/<button[^>]*data-panel-disclosure="true"[\s\S]*?<\/button>/)?.[0] ?? "";

    expect(toggle).toContain('aria-expanded="true"');
    expect(panelBody(markup, bodyId)).toContain("plan-phase-pair__body");
    expect(markup).toContain("plan-phase-pair__header-actions");
    expect(toggleMarkup).not.toContain("Single phase");
    expect(markup).toContain("Single phase");
  });

  test("never recreates a central Inspector when multiple Plan Panes render", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <PlanPane query={mockQueryResult} />
        <PlanPane query={{ ...mockQueryResult, runId: "run · independent-pane" }} />
      </I18nProvider>,
    );
    expect(markup).not.toContain("data-plan-inspector-toggle");
    expect(markup).not.toContain("data-plan-inspector-panel");
    expect(markup).not.toContain('class="plan-node-inspector"');
  });

  test("keeps selection IDs scoped to one exact Run and Artifact", () => {
    const artifact = preferredArtifact();
    const projection = artifact.projections.find(
      (candidate) => candidate.schema.name === "prisena.operator-graph",
    );
    const nonRoot = projection?.nodes.find(
      (node) => !projection.roots.includes(node.id),
    );
    expect(nonRoot).toBeDefined();

    const selected = resolvePlanInspectorEvidence(mockQueryResult, {
      runId: mockQueryResult.runId,
      mode: "inspect",
      artifactId: artifact.artifactId,
      nodeId: nonRoot!.id,
      representation: "profile",
    });
    expect(selected?.artifact.artifactId).toBe(artifact.artifactId);
    expect(selected?.node?.id).toBe(nonRoot!.id);

    const staleRun = resolvePlanInspectorEvidence(mockQueryResult, {
      runId: "run · stale",
      mode: "inspect",
      artifactId: artifact.artifactId,
      nodeId: nonRoot!.id,
      representation: "profile",
    });
    expect(staleRun?.node?.id).not.toBe(nonRoot!.id);

    const unknownArtifact = resolvePlanInspectorEvidence(mockQueryResult, {
      runId: mockQueryResult.runId,
      mode: "inspect",
      artifactId: "artifact · stale",
      nodeId: nonRoot!.id,
      representation: "profile",
    });
    expect(unknownArtifact?.node?.id).not.toBe(nonRoot!.id);
    expect(resolvePlanInspectorEvidence(mockQueryResult, {
      runId: mockQueryResult.runId,
      mode: "phasePair",
      artifactId: artifact.artifactId,
      nodeId: nonRoot!.id,
      representation: "profile",
    })).toBeNull();
    expect(resolvePlanInspectorEvidence(mockQueryResult, {
      runId: mockQueryResult.runId,
      mode: "inspect",
      artifactId: artifact.artifactId,
      nodeId: nonRoot!.id,
      representation: "raw",
    })).toBeNull();
  });
});

function renderPlan(query: QueryResult) {
  return renderToStaticMarkup(
    <I18nProvider locale="en">
      <PlanPane query={query} />
    </I18nProvider>,
  );
}

function preferredArtifact() {
  const artifact = mockQueryResult.planEvidence.artifacts.find(
    (candidate) => candidate.phase.nativeId === "physical.executed",
  );
  if (!artifact) throw new Error("mock executed Plan Artifact is required");
  return artifact;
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

function queryWithArtifact(artifact: PlanArtifact): QueryResult {
  return {
    ...mockQueryResult,
    runId: `run · ${artifact.artifactId}`,
    planEvidence: {
      ...mockQueryResult.planEvidence,
      artifacts: [artifact],
    },
  };
}

function panelToggle(markup: string) {
  return markup.match(/<button[^>]*data-panel-disclosure="true"[^>]*>/)?.[0] ?? "";
}

function panelBody(markup: string, bodyId: string) {
  return markup.match(new RegExp(`<div[^>]*id="${bodyId}"[^>]*>`))?.[0] ?? "";
}

function attribute(tag: string, name: string) {
  return tag.match(new RegExp(`${name}="([^"]*)"`))?.[1] ?? "";
}
