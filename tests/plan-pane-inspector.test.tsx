import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { I18nProvider } from "../src/i18n";
import { mockQueryResult } from "../src/mockData";
import { PlanComparePane } from "../src/components/plan/PlanComparePane";
import { PlanPane } from "../src/components/plan/PlanPane";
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

  test("preserves typed output schema structure in the selected node Inspector", () => {
    const markup = renderPlan(mockQueryResult);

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

  test("links one initially expanded control to the Profile Inspector", () => {
    const markup = renderPlan(mockQueryResult);
    const toggle = inspectorToggle(markup);
    const inspectorId = attribute(toggle, "aria-controls");

    expect(markup).toContain('class="plan-profile-view"');
    expect(markup.match(/data-plan-inspector-toggle="true"/g)).toHaveLength(1);
    expect(toggle).toContain('aria-expanded="true"');
    expect(toggle).toContain('aria-label="Hide selected operator Inspector"');
    expect(inspectorId).not.toBe("");

    const panel = inspectorPanel(markup, inspectorId);
    expect(panel).toContain('data-plan-inspector-panel="true"');
    expect(panel).not.toContain(" hidden");
    const inspector = markup.match(/<aside[^>]*class="plan-node-inspector"[^>]*>/)?.[0] ?? "";
    expect(inspector).toContain('tabindex="0"');
  });

  test("offers the same disclosure contract when Map is the default structured view", () => {
    const markup = renderPlan(queryWithArtifact(withoutMetrics(preferredArtifact())));

    expect(markup).toContain('class="plan-map-module"');
    expect(markup.match(/data-plan-inspector-toggle="true"/g)).toHaveLength(1);
    expect(inspectorToggle(markup)).toContain('aria-expanded="true"');
    expect(markup).toContain('data-plan-inspector-panel="true"');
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

  test("assigns independent control targets to separate Pane instances", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <PlanPane query={mockQueryResult} />
        <PlanPane query={{ ...mockQueryResult, runId: "run · independent-pane" }} />
      </I18nProvider>,
    );
    const inspectorIds = [...markup.matchAll(
      /data-plan-inspector-toggle="true"[^>]*aria-controls="([^"]+)"/g,
    )].map((match) => match[1]);

    expect(inspectorIds).toHaveLength(2);
    expect(new Set(inspectorIds).size).toBe(2);
    for (const inspectorId of inspectorIds) {
      expect(markup).toContain(`id="${inspectorId}"`);
    }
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

function inspectorToggle(markup: string) {
  return markup.match(/<button[^>]*data-plan-inspector-toggle="true"[^>]*>/)?.[0] ?? "";
}

function panelToggle(markup: string) {
  return markup.match(/<button[^>]*data-panel-disclosure="true"[^>]*>/)?.[0] ?? "";
}

function panelBody(markup: string, bodyId: string) {
  return markup.match(new RegExp(`<div[^>]*id="${bodyId}"[^>]*>`))?.[0] ?? "";
}

function inspectorPanel(markup: string, inspectorId: string) {
  return markup.match(new RegExp(`<div[^>]*id="${inspectorId}"[^>]*>`))?.[0] ?? "";
}

function attribute(tag: string, name: string) {
  return tag.match(new RegExp(`${name}="([^"]*)"`))?.[1] ?? "";
}
