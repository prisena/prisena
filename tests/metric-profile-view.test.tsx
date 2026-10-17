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

describe("the operator reading's metric lists", () => {
  test("state a qualifier every metric of a list shares once, above the list", async () => {
    const { MetricProfileView: OperatorReading } = await import("../src/components/plan/MetricProfileView");
    const projection = executedProjection();
    const markup = englishMarkup(
      <OperatorReading
        projection={projection}
        part="operators"
        selectedNodeId={null}
        onSelectNode={() => {}}
        durationMs={1_840}
        totalRows={1_200}
        totalBatches={12}
      />,
    );
    // ADR-0175: "operatorPartition · actual · engineDefined" is said once per
    // list, not under every metric of it.
    const lists = markup.split('<div class="plan-profile-metric-list">').slice(1);
    expect(lists.length).toBeGreaterThan(0);
    for (const list of lists) {
      const body = list.slice(0, list.indexOf("</ul>"));
      const items = body.split("<li").slice(1);
      if (body.includes("plan-profile-metric-list__qualifier")) {
        for (const item of items) expect(item).not.toMatch(/<code>[^<]* · [^<]* · [^<]*<\/code>/);
      } else {
        for (const item of items) expect(item).toMatch(/<code>[^<]* · [^<]* · [^<]*<\/code>/);
      }
    }
    expect(markup).toContain("plan-profile-metric-list__qualifier");
  });
});
