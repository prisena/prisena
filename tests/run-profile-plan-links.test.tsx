import { beforeAll, describe, expect, test } from "bun:test";
import { useState } from "react";
import { I18nProvider } from "../src/i18n";
import { PlanPane } from "../src/components/plan/PlanPane";
import { rawCutOperator } from "../src/components/plan/planModel";
import { RunPage } from "../src/components/run/RunPage";
import { preloadDeferredPresentations } from "../src/components/workbench/deferredPresentations";
import type { InspectionRoute, PlanArtifact, QueryRun, RunEvidence, RunRoute } from "../src/types";
import {
  mockPlanArtifactFor,
  mockRunMetrics,
  requiredOperatorProjection,
  runEvidenceFor,
} from "./planEvidenceFixtures";
import { runExecution, sessionBinding } from "./sessionFixtures";
import { mockQueryRun, recordedQueryRun } from "./tabularFixtures";
import { runTabBinding } from "./workspaceFixtures";
import { buttonNamed, mountReactDom } from "./reactDomFixture";

/**
 * Plan and Profile lead to each other (#655 Q3; #656 scenario 14): the same
 * Operator Instance selected either way, an operator past the Map's node
 * limit still reaching Plan, which says it did not draw it, the Map stating
 * how many operators it did not draw and a cut Raw text stating where it
 * ends — each pointing to Profile, where every operator and metric is.
 */

beforeAll(preloadDeferredPresentations);

const executed = mockPlanArtifactFor("physical.executed");

/** The Run with its Executed phase replaced by `artifact`. */
function runWith(artifact: PlanArtifact): QueryRun {
  const plan = { ...mockQueryRun.evidence.plan, artifacts: mockQueryRun.evidence.plan.artifacts
    .map((candidate) => (candidate.artifactId === artifact.artifactId ? artifact : candidate)) };
  const evidence: RunEvidence = runEvidenceFor(plan, mockRunMetrics);
  return { ...mockQueryRun, evidence };
}

/** The Executed Map cut at its node limit: the first `drawn` operators of the chain. */
function mapCutAt(drawn: number): PlanArtifact {
  const projection = requiredOperatorProjection(executed);
  const nodes = projection.nodes.slice(0, drawn);
  const kept = new Set(nodes.map((node) => node.id));
  return { ...executed, projections: [{ ...projection, completeness: "truncated", nodes,
    edges: projection.edges.filter((edge) => kept.has(edge.source) && kept.has(edge.target)) }] };
}

/** A Run page whose navigation lands, as the Workbench's does. */
function Page({ run, initial }: { run: QueryRun; initial: RunRoute }) {
  const [route, setRoute] = useState<RunRoute>(initial);
  const execution = runExecution({ runId: run.runId });
  const session = sessionBinding({ tab: runTabBinding(run.runId, { execution, route }), route, runSnapshot: run });
  return (
    <RunPage
      session={session}
      execution={execution}
      route={route}
      onNavigate={(next: InspectionRoute) => { if (next.root === "run") setRoute(next); }}
      onSelectView={(view) => setRoute(view === "results" ? { root: "run", view, part: "rows" }
        : view === "plan" ? { root: "run", view, phase: null } : PROFILE)}
    />
  );
}

const PROFILE: RunRoute = { root: "run", view: "profile", part: "operators" };

const selectedMapNode = (root: ParentNode) => root.querySelector(".plan-map-node.is-selected")?.querySelector("strong")?.textContent;
const inspectorHead = (root: ParentNode) => root.querySelector(".profile-inspector__head")?.textContent ?? "";

describe("Plan and Profile select the same Operator Instance either way (#655 Q3)", () => {
  test("Show in Plan selects the operator's node; See all in Profile brings the node's instance back", async () => {
    const dom = await mountReactDom(<I18nProvider><Page run={mockQueryRun} initial={PROFILE} /></I18nProvider>);
    try {
      // Profile opens on the hottest operator: the scan's 1.37 s.
      expect(inspectorHead(dom.container)).toContain("DataSourceExec#8");
      await dom.click(buttonNamed(dom.container, "Show in Plan"));
      expect(selectedMapNode(dom.container)).toBe("DataSourceExec");
      expect(dom.container.querySelector(".plan-pane__map-limit")).toBeNull();
      // Another operator on the Map, then back to Profile with it.
      const sort = [...dom.container.querySelectorAll<HTMLElement>(".plan-map-node")]
        .find((node) => node.querySelector("strong")?.textContent === "SortExec")!;
      await dom.click(sort);
      await dom.click([...dom.container.querySelectorAll<HTMLButtonElement>("button")]
        .find((button) => /^See all \d+ in Profile$/u.test(button.textContent ?? ""))!);
      expect(inspectorHead(dom.container)).toContain("SortExec#1");
    } finally { await dom.dispose(); }
  });

  test("an operator past the Map's node limit still reaches Plan, which says it did not draw it", async () => {
    const dom = await mountReactDom(<I18nProvider><Page run={runWith(mapCutAt(7))} initial={PROFILE} /></I18nProvider>);
    try {
      expect(inspectorHead(dom.container)).toContain("DataSourceExec#8");
      expect([...dom.container.querySelectorAll(".profile-tree__row")].filter((row) => row.textContent?.includes("not in Map")))
        .toHaveLength(2);
      await dom.click(buttonNamed(dom.container, "Show in Plan"));
      const note = dom.container.querySelector(".plan-pane__map-limit")!;
      expect(note.textContent).toContain("DataSourceExec #8 is past the Map's node limit, so the Map does not draw it.");
      await dom.click(buttonNamed(note, "Show in Profile"));
      expect(inspectorHead(dom.container)).toContain("DataSourceExec#8");
      // Another operator chosen in Profile ends what Plan said of the one it does not draw.
      const projection = [...dom.container.querySelectorAll<HTMLElement>(".profile-tree__row")]
        .find((row) => row.querySelector(".profile-tree__name")?.textContent === "ProjectionExec")!;
      await dom.click(projection);
      await dom.click(buttonNamed(dom.container, "Plan, 4 plan phases"));
      expect(dom.container.querySelector(".plan-pane__map-limit")!.textContent)
        .toContain("The Map draws 7 of 9 operators: 2 are past its node limit and not drawn.");
      expect(selectedMapNode(dom.container)).toBe("ProjectionExec");
      await dom.click(buttonNamed(dom.container, "Profile, 19 metric observations"));
      await dom.click([...dom.container.querySelectorAll<HTMLElement>(".profile-tree__row")]
        .find((row) => row.querySelector(".profile-tree__name")?.textContent === "DataSourceExec")!);
      await dom.click(buttonNamed(dom.container, "Show in Plan"));
      // Choosing an operator the Map draws ends that note; the count of what it does not draw stays.
      const root = dom.container.querySelector<HTMLElement>(".plan-map-node")!;
      await dom.click(root);
      expect(dom.container.querySelector(".plan-pane__map-limit")!.textContent)
        .toContain("The Map draws 7 of 9 operators: 2 are past its node limit and not drawn.");
    } finally { await dom.dispose(); }
  });
});

describe("the Map and Raw state what they left out (#655 Q3; #656 scenario 14)", () => {
  const calls: string[] = [];
  const link = {
    artifactId: executed.artifactId,
    show: (nodeId: string) => { calls.push(`node:${nodeId}`); },
    showInstance: (instance: number) => { calls.push(`instance:${instance}`); },
    showProfile: () => { calls.push("profile"); },
  };

  test("the Map states how many operators it did not draw and points to Profile", async () => {
    calls.length = 0;
    const run = runWith(mapCutAt(7));
    const dom = await mountReactDom(<I18nProvider><PlanPane runId={run.runId} evidence={run.evidence} height={480} onShowInProfile={link} /></I18nProvider>);
    try {
      const note = dom.container.querySelector('.plan-pane__map-limit[role="note"]')!;
      expect(note.textContent).toContain("The Map draws 7 of 9 operators: 2 are past its node limit and not drawn. Every operator, with every metric, is in Profile.");
      await dom.click(buttonNamed(note, "Show in Profile"));
      expect(calls).toEqual(["profile"]);
    } finally { await dom.dispose(); }
    // A Map that draws every operator says nothing of a limit.
    const whole = await mountReactDom(<I18nProvider><PlanPane runId={mockQueryRun.runId} evidence={mockQueryRun.evidence} height={480}
      onShowInProfile={link} /></I18nProvider>);
    try {
      expect(whole.container.querySelector(".plan-pane__map-limit")).toBeNull();
    } finally { await whole.dispose(); }
  });

  test("a cut Raw text states its limit, its full length and the operator it was cut in", async () => {
    calls.length = 0;
    const labels = mockRunMetrics.operators.map((operator) => operator.nativeLabel);
    const text = `${labels.slice(0, 3).map((label) => `${label}, metrics=[output_rows=1]`).join("\n")}\n${labels[3]!.slice(0, 6)}`;
    const bytes = new TextEncoder().encode(text).byteLength;
    const cut: PlanArtifact = { ...executed, raw: { ...executed.raw, text, completeness: "truncated", capturedBytes: bytes, originalBytes: 2_000_000 } };
    const run = runWith(cut);
    const dom = await mountReactDom(<I18nProvider><PlanPane runId={run.runId} evidence={run.evidence} height={480} onShowInProfile={link} /></I18nProvider>);
    try {
      await dom.click(buttonNamed(dom.container, "Raw"));
      const note = dom.container.querySelector('.plan-raw-view__cut[role="note"]')!;
      expect(note.textContent).toContain(`Raw ends here at its 1.00 MiB limit: ${bytes} B of 1.91 MiB, cut partway through AggregateExec #3.`);
      expect(note.textContent).toContain("Every operator and every metric is in Profile.");
      await dom.click(buttonNamed(note, "Show in Profile"));
      expect(calls).toEqual(["profile"]);
    } finally { await dom.dispose(); }
  });

  test("where a cut text stopped is read from its lines, never guessed", () => {
    const operators = [
      { instance: 0, nativeLabel: "CoalescePartitionsExec\n", implicit: true },
      { instance: 1, nativeLabel: "SortExec: expr=[a@0 DESC]\n", implicit: false },
      { instance: 2, nativeLabel: "DataSourceExec: file_groups={1 group}\n", implicit: false },
    ];
    const artifact = (text: string, completeness: "complete" | "truncated" = "truncated"): PlanArtifact => ({
      ...executed, raw: { ...executed.raw, text, completeness },
    });
    // The implicit wrapper the engine did not print is passed over.
    expect(rawCutOperator(artifact("SortExec: expr=[a@0 DESC], metrics=[]\n  DataSo"), operators)).toEqual({ instance: 2, partway: true });
    expect(rawCutOperator(artifact("SortExec: expr=[a@0 DESC], metrics=[]\n"), operators)).toEqual({ instance: 2, partway: false });
    expect(rawCutOperator(artifact("SortExec: expr=[a@0 DE"), operators)).toEqual({ instance: 1, partway: true });
    // A line that is no operator's locates nothing; a whole text is not cut.
    expect(rawCutOperator(artifact("ProjectionExec: expr=[]\n"), operators)).toBeNull();
    expect(rawCutOperator(artifact("SortExec: expr=[a@0 DESC]\n", "complete"), operators)).toBeNull();
    // A cut in the next line's indentation fell before its operator; one just past the label's comma, in it.
    expect(rawCutOperator(artifact("SortExec: expr=[a@0 DESC], metrics=[]\n  "), operators)).toEqual({ instance: 2, partway: false });
    expect(rawCutOperator(artifact("SortExec: expr=[a@0 DESC],"), operators)).toEqual({ instance: 1, partway: true });
  });

  /**
   * Every cut of `text` against its operators: the line the cut's end fell
   * in names its operator, partway once anything but indentation of it
   * arrived; a cut after a whole last line locates nothing.
   */
  function sweep(text: string, operators: readonly { readonly instance: number; readonly nativeLabel: string; readonly implicit: boolean }[]) {
    const base = mockPlanArtifactFor("physical.executed");
    const wrong: string[] = [];
    for (let offset = 0; offset <= text.length; offset += 1) {
      const cut = text.slice(0, offset);
      const line = cut.split("\n").length - 1;
      const tail = cut.slice(cut.lastIndexOf("\n") + 1);
      const expected = line >= operators.length ? null : { instance: operators[line]!.instance, partway: tail.trim() !== "" };
      const actual = rawCutOperator({ ...base, raw: { ...base.raw, text: cut, completeness: "truncated" } }, operators);
      if (JSON.stringify(actual) !== JSON.stringify(expected)) wrong.push(`${offset}: ${JSON.stringify(actual)}, not ${JSON.stringify(expected)}`);
    }
    return wrong;
  }

  test("a cut anywhere in the recorded Executed Raw text names the right operator", () => {
    const evidence = recordedQueryRun.evidence;
    const executedArtifact = evidence.plan.artifacts.find((candidate) => candidate.phase.nativeId === "physical.executed")!;
    const operators = evidence.metrics!.operators;
    const text = executedArtifact.raw.text;
    // The real Worker's text: one line per Operator Instance, in pre-order, each beginning with its label.
    const lines = text.split("\n");
    expect(lines.at(-1)).toBe("");
    expect(lines.slice(0, -1).map((line, index) => line.trimStart().startsWith(operators[index]!.nativeLabel.split("\n")[0]!.trimEnd())))
      .toEqual(operators.map(() => true));
    expect(text.length).toBeGreaterThan(50_000);
    expect(sweep(text, operators)).toEqual([]);
  });

  test("a cut anywhere names the right operator past implicit wrappers the text prints", () => {
    const operators = [
      { instance: 0, nativeLabel: "CoalescePartitionsExec\n", implicit: true },
      { instance: 1, nativeLabel: "ProjectionExec: expr=[a@0 as a, (SELECT max(b)) as m]\n", implicit: false },
      { instance: 2, nativeLabel: "ScalarSubqueryExec: subqueries=1\n", implicit: false },
      { instance: 3, nativeLabel: "CoalescePartitionsExec\n", implicit: true },
      { instance: 4, nativeLabel: "AggregateExec: mode=Final, gby=[], aggr=[max(b)]\n", implicit: false },
      { instance: 5, nativeLabel: "DataSourceExec: file_groups={2 groups: [[a.parquet], [b.parquet]]}, projection=[a, b]\n", implicit: false },
    ];
    const text = `${operators.map((operator, depth) => `${"  ".repeat(depth)}${operator.nativeLabel.trimEnd()}, metrics=[output_rows=${depth}, elapsed_compute=${depth}µs]`).join("\n")}\n`;
    expect(sweep(text, operators)).toEqual([]);
  });
});
