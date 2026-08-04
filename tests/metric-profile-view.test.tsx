import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { I18nProvider } from "../src/i18n";
import { mockQueryResult } from "../src/mockData";
import { MetricProfileView } from "../src/components/plan/MetricProfileView";
import { operatorProjection } from "../src/components/plan/planModel";

describe("MetricProfileView accessibility contract", () => {
  test("renders a focusable labeled listbox with option semantics", () => {
    const projection = executedProjection();
    const markup = renderProfile(projection, projection.nodes[0]?.id ?? null);
    const list = markup.match(
      /<div[^>]*class="plan-profile-observations"[^>]*>/,
    )?.[0] ?? "";

    expect(list).toContain('role="listbox"');
    expect(list).toContain('tabindex="0"');
    expect(list).toContain("aria-label=\"Captured operator observations");
    expect(list).toContain("aria-describedby=");
    expect(markup.match(/role="option"/g)?.length ?? 0).toBeGreaterThan(0);
    expect(markup).toContain('aria-posinset="1"');
    expect(markup).toContain('aria-setsize=');
    expect(markup).toContain('aria-selected="true"');
  });

  test("does not invent a selected option for an operator missing from the sequence", () => {
    const projection = executedProjection();
    const missingOperator = projection.nodes.find(
      (node) => node.nativeKind === "RepartitionExec",
    );
    if (!missingOperator) throw new Error("mock RepartitionExec is required");

    const markup = renderProfile(projection, missingOperator.id);
    expect(markup.match(/role="option"[^>]*aria-selected="true"/g) ?? []).toHaveLength(0);
    expect(markup).toContain("8 captured observations reported by 8 of 9 operators");
  });
});

function executedProjection() {
  const artifact = mockQueryResult.planEvidence.artifacts.find(
    (candidate) => candidate.phase.nativeId === "physical.executed",
  );
  if (!artifact) throw new Error("mock executed Plan Artifact is required");
  const projection = operatorProjection(artifact);
  if (!projection) throw new Error("mock operator Projection is required");
  return projection;
}

function renderProfile(
  projection: ReturnType<typeof executedProjection>,
  selectedNodeId: string | null,
) {
  return renderToStaticMarkup(
    <I18nProvider locale="en">
      <MetricProfileView
        projection={projection}
        selectedNodeId={selectedNodeId}
        onSelectNode={() => {}}
        durationMs={1_840}
        totalRows={1_200}
        totalBatches={12}
      />
    </I18nProvider>,
  );
}
