import { describe, expect, test } from "bun:test";
import { MetricProfileSequenceView as MetricProfileView } from "../src/components/plan/MetricProfileSequenceView";
import type { PlanProjection } from "../src/types";
import {
  mockPlanArtifactFor,
  requiredOperatorProjection,
} from "./planEvidenceFixtures";
import { englishMarkup, openingTag } from "./markupQueries";

describe("MetricProfileView accessibility contract", () => {
  test("renders a focusable labeled listbox with option semantics", () => {
    const projection = executedProjection();
    const markup = renderProfile(projection, projection.nodes[0]?.id ?? null);
    const list = openingTag(markup, "role", "listbox");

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
  return requiredOperatorProjection(mockPlanArtifactFor("physical.executed"));
}

function renderProfile(
  projection: PlanProjection,
  selectedNodeId: string | null,
) {
  return englishMarkup(
    <MetricProfileView
      projection={projection}
      selectedNodeId={selectedNodeId}
      onSelectNode={() => {}}
      durationMs={1_840}
      totalRows={1_200}
      totalBatches={12}
    />,
  );
}
