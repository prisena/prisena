import { describe, expect, test } from "bun:test";
import { I18nProvider } from "../src/i18n";
import { PhasePairNodeEvidence, PlanComparePane } from "../src/components/plan/PlanComparePane";
import { PlanPane } from "../src/components/plan/PlanPane";
import { PlanNodeInspector } from "../src/components/plan/PlanNodeInspector";
import type { PlanArtifact, QueryRun } from "../src/types";
import {
  mockPlanArtifactFor,
  requiredOperatorProjection,
} from "./planEvidenceFixtures";
import { mockQueryRun } from "./tabularFixtures";
import { attributeOf, englishMarkup as render, openingTag } from "./markupQueries";
import { buttonNamed, mountReactDom } from "./reactDomFixture";

describe("the Plan view and its quick look (ADR-0182 decision 4)", () => {
  test("shows one retained phase at a time, its phases a tablist over its artifact", () => {
    const markup = renderPlan(mockQueryRun);
    expect(markup).toContain('role="tablist" aria-label="Native Plan phase"');
    expect(markup).toContain('role="tabpanel"');
    // The Run page's evidence Tab already names Plan: no collapsible header repeats it.
    expect(markup).not.toContain('data-panel-disclosure="true"');
    // Map or Raw is a presentation choice; Profile is the Run page's own view.
    const views = openingTag(markup, "aria-label", "Plan representation");
    expect(views).toContain('role="toolbar"');
    expect(markup).not.toMatch(/<button[^>]*>Profile<\/button>/);
  });

  test("draws the phase its address names, the executed phase where it names none", () => {
    const executed = renderPlan(mockQueryRun);
    expect(openingTag(executed, "aria-selected", "true")).toContain('role="tab"');
    expect(selectedPhase(executed)).toBe("physical.executed");
    const optimized = render(<PlanPane query={mockQueryRun} phase="logical.optimized" onSelectPhase={() => {}} />);
    expect(selectedPhase(optimized)).toBe("logical.optimized");
    // A phase this Run did not retain falls back to its preferred phase.
    const unknown = render(<PlanPane query={mockQueryRun} phase="physical.unknown" onSelectPhase={() => {}} />);
    expect(selectedPhase(unknown)).toBe("physical.executed");
  });

  test("puts the selected operator's quick look beside the Map, once", () => {
    const markup = renderPlan(mockQueryRun);
    expect(markup).toContain('class="plan-structured-view has-quick-look"');
    expect(markup.match(/captured operator evidence/g)).toHaveLength(1);
    // Kind, label and attributes with the output schema first.
    expect(markup).toContain("outputSchema");
    expect(markup).toContain("<pre>");
    // Then its key metrics and the ways to the rest.
    expect(markup).toContain("Key metrics");
    expect(markup).toContain(">Show in Raw</button>");
  });

  test("offers Profile only for the phase whose operators Profile reads", () => {
    const executed = mockPlanArtifactFor("physical.executed");
    const shown: string[] = [];
    const link = { artifactId: executed.artifactId, show: (nodeId: string) => { shown.push(nodeId); } };
    const markup = render(<PlanPane query={mockQueryRun} onShowInProfile={link} />);
    expect(markup).toMatch(/>All [\d,]+ in Profile<\/button>/);
    const logical = render(<PlanPane query={mockQueryRun} phase="logical.optimized" onSelectPhase={() => {}}
      onShowInProfile={link} />);
    expect(logical).not.toMatch(/in Profile<\/button>/);
    expect(logical).toContain(">Show in Raw</button>");
  });

  test("Show in Raw draws the phase's Raw text with the operator's line marked", async () => {
    const executed = mockPlanArtifactFor("physical.executed");
    const dom = await mountReactDom(<I18nProvider><PlanPane query={mockQueryRun} height={480} /></I18nProvider>);
    try {
      await dom.click(buttonNamed(dom.container, "Show in Raw"));
      expect(dom.container.querySelector('[aria-label="Raw Plan artifact for Physical executed"]')).not.toBeNull();
      expect(buttonNamed(dom.container, "Raw").getAttribute("aria-pressed")).toBe("true");
      const marked = dom.container.querySelector(".plan-line.is-marked");
      const root = requiredOperatorProjection(executed).nodes[0]!;
      if (marked) expect(marked.textContent).toContain(root.nativeKind);
      else expect(dom.container.textContent).toContain("This operator's line is not located in the retained Raw text");
    } finally { await dom.dispose(); }
  });

  test("names the Run that is not there, with nothing to read", () => {
    const markup = render(<PlanPane query={null} />);
    expect(markup).toContain("Run a query to capture engine-native Plan evidence.");
  });

  test("draws a Raw-only phase without a quick look", () => {
    const artifact = { ...mockPlanArtifactFor("physical.executed"), projections: [] };
    const markup = renderPlan(queryWithArtifact(artifact));

    expect(markup).toContain('role="region" aria-label="Raw Plan artifact for Physical executed"');
    expect(markup).not.toContain("captured operator evidence");
  });

  test("a Plan Phase Pair shows the same quick look on each side", () => {
    const artifact = mockPlanArtifactFor("physical.executed");
    const projection = requiredOperatorProjection(artifact);
    const node = projection.nodes[0]!;
    const side = render(<PhasePairNodeEvidence side="A" artifact={artifact} projection={projection} node={node}
      onShowInProfile={() => {}} onShowInRaw={() => {}} />);
    const quickLook = render(<PlanNodeInspector artifact={artifact} node={node} onShowInProfile={() => {}} onShowInRaw={() => {}} />);
    // The tray holds exactly the quick look the Map draws beside it.
    expect(side).toContain(quickLook);
    expect(side).toContain(">Show in Raw</button>");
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
  });

  test("keeps one quick look to each Plan view", () => {
    const markup = render(
      <>
        <PlanPane query={mockQueryRun} />
        <PlanPane query={{ ...mockQueryRun, runId: "run · independent-pane" }} />
      </>,
    );
    expect(markup.match(/captured operator evidence/g)).toHaveLength(2);
  });
});

function renderPlan(query: QueryRun) {
  return render(<PlanPane query={query} />);
}

/** The engine id of the selected phase tab. */
function selectedPhase(markup: string): string | null {
  const tab = markup.match(/<button[^>]*role="tab"[^>]*aria-selected="true"[^>]*>[\s\S]*?<\/button>/)?.[0] ?? "";
  return tab.match(/<small>([^<]+)<\/small>/)?.[1] ?? null;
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
