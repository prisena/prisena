import { describe, expect, test } from "bun:test";
import { useState, type ReactNode } from "react";
import { I18nProvider } from "../src/i18n";
import { PhasePairNodeEvidence, PlanComparePane } from "../src/components/plan/PlanComparePane";
import { PlanPane } from "../src/components/plan/PlanPane";
import { PlanNodeInspector } from "../src/components/plan/PlanNodeInspector";
import type { PlanArtifact, QueryRun, RunEvidence, RunMetricsEvidence } from "../src/types";
import { runMetricsIndex } from "../src/workbench/runMetrics";
import {
  mockPlanArtifactFor,
  mockRunMetrics,
  planObservation,
  planOperator,
  planSummary,
  requiredOperatorProjection,
  runEvidenceFor,
} from "./planEvidenceFixtures";
import { mockQueryRun } from "./tabularFixtures";
import { attributeOf, englishMarkup as render, openingTag } from "./markupQueries";
import { buttonNamed, mountReactDom } from "./reactDomFixture";
import { RunToolDockScope, type RunToolDockProjection } from "../src/components/workbench/RunToolDock";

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
    const optimized = render(<PlanPane runId={mockQueryRun.runId} evidence={mockQueryRun.evidence} phase="logical.optimized" onSelectPhase={() => {}} />);
    expect(selectedPhase(optimized)).toBe("logical.optimized");
    // A phase this Run did not retain falls back to its preferred phase.
    const unknown = render(<PlanPane runId={mockQueryRun.runId} evidence={mockQueryRun.evidence} phase="physical.unknown" onSelectPhase={() => {}} />);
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

  test("the Workbench puts the operator quick look only in its active Tab's Tool Dock", async () => {
    const reveals: string[] = [];
    const presence: Array<[string, string, boolean]> = [];
    const reveal: RunToolDockProjection["reveal"] = view => { reveals.push(view); };
    const setPresence: RunToolDockProjection["setPresence"] = (view, tabId, present) => { presence.push([view, tabId, present]); };
    const plan = <PlanPane runId={mockQueryRun.runId} evidence={mockQueryRun.evidence} toolTabId="plan-tab" />;
    const fixture = (activeTabId: string, onReveal = reveal) => (
      <PlanToolDockFixture activeTabId={activeTabId} reveal={onReveal} setPresence={setPresence}>{plan}</PlanToolDockFixture>
    );
    const dom = await mountReactDom(fixture("plan-tab"));
    try {
      const target = dom.container.querySelector<HTMLElement>("[data-plan-tool-target]")!;
      const editor = dom.container.querySelector<HTMLElement>("[data-plan-editor]")!;
      expect(target.querySelectorAll(".plan-node-inspector")).toHaveLength(1);
      expect(editor.querySelector(".plan-node-inspector")).toBeNull();
      expect(editor.querySelector(".has-quick-look")).toBeNull();
      expect(presence).toEqual([["planOperator", "plan-tab", true]]);
      expect(reveals).toEqual(["planOperator"]);

      // A layout render after the reader collapses the Tool must keep it closed.
      await dom.update(fixture("plan-tab", view => { reveals.push(view); }));
      expect(reveals).toHaveLength(1);
      // Clicking even the already selected operator explicitly reopens its Tool.
      await dom.click(editor.querySelector<HTMLElement>(".plan-map-node.is-selected")!);
      expect(reveals).toHaveLength(2);

      await dom.update(fixture("another-tab"));
      expect(target.querySelector(".plan-node-inspector")).toBeNull();
      await dom.update(fixture("plan-tab"));
      expect(target.querySelector(".plan-node-inspector")).not.toBeNull();
      expect(reveals).toHaveLength(3);

      // Its Show in Raw action still changes the producing Plan, and retires the Tool.
      await dom.click(buttonNamed(target, "Show in Raw"));
      expect(buttonNamed(editor, "Raw").getAttribute("aria-pressed")).toBe("true");
      expect(target.querySelector(".plan-node-inspector")).toBeNull();
      expect(presence.at(-1)).toEqual(["planOperator", "plan-tab", false]);

      await dom.click(buttonNamed(editor, "Map"));
      expect(target.querySelector(".plan-node-inspector")).not.toBeNull();
      await dom.click(buttonNamed(editor, "Phase pair"));
      expect(target.querySelector(".plan-node-inspector")).toBeNull();
      expect(presence.at(-1)).toEqual(["planOperator", "plan-tab", false]);
    } finally { await dom.dispose(); }
  });

  test("offers Profile only for the phase whose operators Profile reads", () => {
    const executed = mockPlanArtifactFor("physical.executed");
    const shown: string[] = [];
    const link = { artifactId: executed.artifactId, show: (nodeId: string) => { shown.push(nodeId); }, showInstance: () => {}, showProfile: () => {} };
    const markup = render(<PlanPane runId={mockQueryRun.runId} evidence={mockQueryRun.evidence} onShowInProfile={link} />);
    expect(markup).toMatch(/>See all [\d,]+ in Profile<\/button>/);
    const logical = render(<PlanPane runId={mockQueryRun.runId} evidence={mockQueryRun.evidence} phase="logical.optimized" onSelectPhase={() => {}}
      onShowInProfile={link} />);
    expect(logical).not.toMatch(/in Profile<\/button>/);
    expect(logical).toContain(">Show in Raw</button>");
  });

  test("the quick look reads only the summary-type engine summaries, every one, by their rule (#655 Q3)", () => {
    const artifact = mockPlanArtifactFor("physical.executed");
    const node = requiredOperatorProjection(artifact).nodes[0]!;
    const sources = Array.from({ length: 12 }, (_, position) => planObservation({
      instance: 0, position, name: `metric_${position}`, metricType: position < 10 ? "summary" : "dev",
      value: { variant: "count", count: String(position) },
    }));
    const metrics: RunMetricsEvidence = {
      operators: [planOperator({ instance: 0, observations: sources.length })],
      observations: sources,
      summaries: sources.map((source) => planSummary(source, [source])),
    };
    const markup = render(<PlanNodeInspector artifact={artifact} node={{ ...node, operatorInstanceId: 0 }}
      metrics={runMetricsIndex(metrics)} onShowInProfile={() => {}} onShowInRaw={() => {}} />);
    for (let position = 0; position < 10; position += 1) expect(markup).toContain(`<code>metric_${position}</code>`);
    expect(markup).not.toContain("metric_10");
    expect(markup).not.toContain("metric_11");
    // Two states: these summaries, or every observation in Profile; no window between them.
    expect(markup).not.toContain("Next window");
    expect(markup).toContain(">See all 12 in Profile</button>");
  });

  test("Show in Raw draws the phase's Raw text with the operator's line marked", async () => {
    const executed = mockPlanArtifactFor("physical.executed");
    const dom = await mountReactDom(<I18nProvider><PlanPane runId={mockQueryRun.runId} evidence={mockQueryRun.evidence} height={480} /></I18nProvider>);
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
    const markup = render(<PlanPane runId="run-none" evidence={null} />);
    expect(markup).toContain("Run a query to capture engine-native Plan evidence.");
  });

  test("draws a Raw-only phase without a quick look", () => {
    const executed = mockPlanArtifactFor("physical.executed");
    const artifact: PlanArtifact = { ...executed, projections: [{ ...executed.projections[0], nodes: [], edges: [], roots: [] }] };
    const markup = renderPlan(queryWithArtifact(artifact));

    expect(markup).toContain('role="region" aria-label="Raw Plan artifact for Physical executed"');
    expect(markup).not.toContain("captured operator evidence");
  });

  test("a phase that did not arrive is said once: 3 of 4, and the quick look reads no metrics", () => {
    // Delivery stopped after the Planned phase: the Executed phase and every
    // observation were dropped, the capture not kept (ADR-0181 decision 5).
    const plan = { ...mockQueryRun.evidence.plan,
      artifacts: mockQueryRun.evidence.plan.artifacts.filter((artifact) => artifact.phase.nativeId !== "physical.executed") };
    const interrupted: RunEvidence = { ...runEvidenceFor(plan, null, { outcome: "notKept", reason: "deliveryInterrupted" }),
      interruption: "chunkUnavailable" };
    const markup = renderPlan(mockQueryRun, interrupted);
    expect(markup.match(/3 of 4 plan phases · the others were not delivered/g)).toHaveLength(1);
    expect(selectedPhase(markup)).toBe("physical.planned");
    expect(markup).not.toContain("physical.executed");
    expect(markup).toContain("This phase reads no metrics");
    // Every phase delivered is the rest state, and says nothing of delivery.
    expect(renderPlan(mockQueryRun)).not.toContain("plan phases · the others were not delivered");
    // Nothing arrived at all: the view says so, rather than an empty Plan.
    const none: RunEvidence = { ...interrupted, plan: { ...plan, artifacts: [] } };
    expect(renderPlan(mockQueryRun, none)).toContain("None of this Run&#x27;s 4 plan phases was delivered.");
  });

  test("a phase its Worker could not keep is named once, with the bound it did not fit (acceptance findings 1 and 2)", () => {
    const optimized = mockPlanArtifactFor("logical.optimized");
    const kept = mockQueryRun.evidence.plan.artifacts.filter((artifact) => artifact.phase.nativeId !== "logical.optimized");
    const notKeptFor = (budget: "planPhases" | "stagedEvidence", budgetMib: number): RunEvidence => ({
      ...mockQueryRun.evidence,
      plan: { ...mockQueryRun.evidence.plan, artifacts: kept, notKept: [{ phase: optimized.phase, budget, budgetMib }] },
    });
    const bound = renderPlan(mockQueryRun, notKeptFor("planPhases", 16));
    expect(bound.match(/was not kept/g)).toHaveLength(1);
    expect(bound).toContain(
      `${optimized.phase.nativeName} was not kept: it would have passed the 16 MiB the plan phases of one Run are held to together.`);
    expect(bound).toContain('class="plan-pane__not-kept" role="note"');
    // A phase not kept is not one that failed to arrive.
    expect(bound).not.toContain("the others were not delivered");
    // The Run's other phases are read as ever, the Executed one first.
    expect(selectedPhase(bound)).toBe("physical.executed");
    expect(bound).not.toContain("<small>logical.optimized</small>");
    const staged = renderPlan(mockQueryRun, notKeptFor("stagedEvidence", 256));
    expect(staged).toContain(`${optimized.phase.nativeName} was not kept: the Worker&#x27;s 256 MiB of staged evidence was full.`);

    // A Run whose segment the staged evidence admitted nothing of: every
    // phase named, nothing to draw, and no claim that a phase went missing.
    const absent: RunEvidence = {
      ...runEvidenceFor({ ...mockQueryRun.evidence.plan, artifacts: [],
        notKept: mockQueryRun.evidence.plan.artifacts.map((artifact) => ({ phase: artifact.phase, budget: "stagedEvidence", budgetMib: 256 })) },
      null, { outcome: "notKept", reason: "exceedsBudget", budget: "stagedEvidence", budgetMib: 256, atLeastObservations: 12 }),
    };
    const none = renderPlan(mockQueryRun, absent);
    expect(none.match(/was not kept: the Worker&#x27;s 256 MiB of staged evidence was full\./g)).toHaveLength(4);
    expect(none).not.toContain("plan phases was delivered");
    expect(none).not.toContain('role="tablist"');
    // Some phases not kept and the rest not delivered: each is said.
    const mixed: RunEvidence = { ...absent, interruption: "workerStopped",
      plan: { ...absent.plan, notKept: absent.plan.notKept.slice(0, 3) } };
    expect(renderPlan(mockQueryRun, mixed)).toContain("The other plan phase was not delivered.");
  });

  test("a phase not kept is never counted as delivered: the badge counts the phases the segment holds", () => {
    // The Optimized phase not kept; the Unoptimized and Executed ones
    // arrived; delivery stopped before the Planned one.
    const optimized = mockPlanArtifactFor("logical.optimized");
    const arrived = mockQueryRun.evidence.plan.artifacts.filter((artifact) =>
      artifact.phase.nativeId === "logical.unoptimized" || artifact.phase.nativeId === "physical.executed");
    const evidence: RunEvidence = { ...mockQueryRun.evidence, interruption: "workerStopped",
      capture: { outcome: "notKept", reason: "deliveryInterrupted" }, metrics: null,
      plan: { ...mockQueryRun.evidence.plan, artifacts: arrived,
        notKept: [{ phase: optimized.phase, budget: "planPhases", budgetMib: 16 }] } };
    const markup = renderPlan(mockQueryRun, evidence);
    expect(markup.match(/\d+ of \d+ plan phases[^<]*/g)).toEqual(["2 of 3 plan phases · the others were not delivered"]);
    expect(markup.match(/was not kept/g)).toHaveLength(1);
  });

  test("a cut Raw text of the Executed phase points to Profile, where every metric is", async () => {
    const executed = mockPlanArtifactFor("physical.executed");
    const cut: PlanArtifact = { ...executed, raw: { ...executed.raw, completeness: "truncated" } };
    let shown = 0;
    const link = { artifactId: cut.artifactId, show: () => {}, showInstance: () => {}, showProfile: () => { shown += 1; } };
    const run = queryWithArtifact(cut);
    const dom = await mountReactDom(<I18nProvider><PlanPane runId={run.runId} evidence={run.evidence} height={480}
      onShowInProfile={link} /></I18nProvider>);
    try {
      await dom.click(buttonNamed(dom.container, "Raw"));
      expect(dom.container.textContent).toContain("Capture budget reached");
      // Where the text ends, it says so and points to Profile (#655 Q3).
      expect(dom.container.textContent).toContain("Raw ends here at its 1.00 MiB limit");
      expect(dom.container.textContent).toContain("Every operator and every metric is in Profile.");
      await dom.click(buttonNamed(dom.container, "Show in Profile"));
      expect(shown).toBe(1);
    } finally { await dom.dispose(); }
    // A complete Raw text needs no pointer.
    const whole = await mountReactDom(<I18nProvider><PlanPane runId={mockQueryRun.runId} evidence={mockQueryRun.evidence}
      height={480} onShowInProfile={{ ...link, artifactId: executed.artifactId }} /></I18nProvider>);
    try {
      await whole.click(buttonNamed(whole.container, "Raw"));
      expect(whole.container.textContent).not.toContain("Raw ends here");
      expect(whole.container.textContent).not.toContain("in Profile");
    } finally { await whole.dispose(); }
  });

  test("a Plan Phase Pair shows the same quick look on each side", () => {
    const artifact = mockPlanArtifactFor("physical.executed");
    const projection = requiredOperatorProjection(artifact);
    const node = projection.nodes[0]!;
    const metrics = runMetricsIndex(mockRunMetrics);
    const side = render(<PhasePairNodeEvidence side="A" artifact={artifact} projection={projection} node={node}
      metrics={metrics} onShowInProfile={() => {}} onShowInRaw={() => {}} />);
    const quickLook = render(<PlanNodeInspector artifact={artifact} node={node} metrics={metrics}
      onShowInProfile={() => {}} onShowInRaw={() => {}} />);
    // The tray holds exactly the quick look the Map draws beside it.
    expect(side).toContain(quickLook);
    expect(side).toContain(">Show in Raw</button>");
  });

  test("wraps Phase Pair content while keeping its header actions outside the toggle", () => {
    const markup = render(
      <PlanComparePane
        runId={mockQueryRun.runId}
        evidence={mockQueryRun.evidence}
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
        <PlanPane runId={mockQueryRun.runId} evidence={mockQueryRun.evidence} />
        <PlanPane runId="run · independent-pane" evidence={mockQueryRun.evidence} />
      </>,
    );
    expect(markup.match(/captured operator evidence/g)).toHaveLength(2);
  });
});

function renderPlan(query: QueryRun, evidence: RunEvidence = query.evidence) {
  return render(<PlanPane runId={query.runId} evidence={evidence} />);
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
    evidence: runEvidenceFor({ ...mockQueryRun.evidence.plan, artifacts: [artifact] }, mockQueryRun.evidence.metrics),
  };
}

function PlanToolDockFixture({ activeTabId, reveal, setPresence, children }: {
  activeTabId: string;
  reveal: RunToolDockProjection["reveal"];
  setPresence: RunToolDockProjection["setPresence"];
  children: ReactNode;
}) {
  const [target, setTarget] = useState<HTMLDivElement | null>(null);
  const value: RunToolDockProjection = {
    activeTabId, reveal, setPresence, shown: new Set(), targets: target ? { planOperator: target } : {},
  };
  return (
    <I18nProvider><RunToolDockScope value={value}>
      <div data-plan-editor>{children}</div>
      <div data-plan-tool-target ref={setTarget} />
    </RunToolDockScope></I18nProvider>
  );
}
