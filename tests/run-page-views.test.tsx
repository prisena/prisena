import { beforeAll, describe, expect, test } from "bun:test";
import { act } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { InspectionSessionOutline } from "../src/components/workbench/InspectionSessionOutline";
import { InspectorWorkbench } from "../src/components/workbench/InspectorWorkbench";
import { preloadDeferredPresentations } from "../src/components/workbench/deferredPresentations";
import { PropertiesToolView } from "../src/components/workbench/PropertiesToolView";
import { WorkbenchDockHost } from "../src/components/workbench/WorkbenchDockHost";
import { WorkbenchProjectionProvider } from "../src/components/workbench/WorkbenchProjectionContext";
import type { InspectionNavigationLabels } from "../src/components/workbench/inspectionNavigationModel";
import { RunPage } from "../src/components/run/RunPage";
import { RunResultsView } from "../src/components/run/RunResultsView";
import { pluginRenderPerformance } from "../src/api/pluginRenderPerformance";
import {
  FormatFrontendProvider,
  createCompleteFormatFrontendsForTest,
  createFixedFormatCapabilityStore,
} from "../src/formats/frontend";
import { I18nProvider } from "../src/i18n";
import { en } from "../src/i18n/en";
import { ThemeProvider } from "../src/theme";
import type {
  InspectionRoute,
  InspectionSessionBinding,
  QueryRun,
  QueryRunExecution,
  RunEvidence,
  RunRoute,
  RunView,
} from "../src/types";
import {
  WORKBENCH_VIEW_IDS,
  createWorkbenchLayout,
  restoreWorkbenchLayout,
  type WorkbenchLayoutState,
  type WorkbenchLayoutTransition,
} from "../src/workbenchLayout";
import {
  DEFAULT_RUN_PAGE_CHOICE,
  RUN_VIEWS,
  isRunRoute,
  offeredRunAddresses,
  resolveRunRoute,
  runRouteIsOffered,
} from "../src/workbench/runPages";
import { activeWorkspaceNavigationLocation } from "../src/workbench/workspaceNavigation";
import { createInspectorWorkspaceState, inspectorWorkspaceReducer as reduce } from "../src/workbench/workspaceReducer";
import type { InspectorWorkspaceState } from "../src/workbench/workspaceState";
import { mockOverview } from "./documentFixtures";
import { runEvidenceFor } from "./planEvidenceFixtures";
import { idleGeneratorController } from "./generationFixtures";
import { buttonNamed, mountReactDom } from "./reactDomFixture";
import { PLANNING_FAILURE, acceptRun, completeRun, runTabOf, submitRun, succeedRun } from "./runFixtures";
import { noopWorkspaceActions, runExecution, sessionBinding } from "./sessionFixtures";
import { mockQueryRun } from "./tabularFixtures";
import { paneOf } from "./workbenchFixtures";
import { projectLayout } from "./workbenchLayoutFixtures";
import { projectActiveTabTools, runTabBinding } from "./workspaceFixtures";

/**
 * A Run's evidence read on its page (ADR-0182), by the scenarios of #661
 * that a Bun test can state (39–45; 46 is the Browser Mock's and native's).
 * Scenario 43, the selected operator's quick look, is stated where the Plan
 * view is drawn: `tests/plan-pane-inspector.test.tsx`.
 */

const capabilities = createFixedFormatCapabilityStore(createCompleteFormatFrontendsForTest());

beforeAll(preloadDeferredPresentations);

/** The whole Workbench over one Pane holding `session`'s Tab. */
function workbench(session: InspectionSessionBinding) {
  const pane = paneOf(session);
  return <I18nProvider locale="en"><FormatFrontendProvider store={capabilities}>
    <ThemeProvider><InspectorWorkbench generatorController={idleGeneratorController()} workspaceRoot={null}
      panes={[pane]} layout={{ kind: "pane", paneId: pane.id }} activePaneId={pane.id} rootSelectionInFlight={false}
      runningSessionIds={[]} error={null} errorCategory={null} workspaceActions={noopWorkspaceActions()} />
    </ThemeProvider>
  </FormatFrontendProvider></I18nProvider>;
}

// --- The Workspace: a File Tab whose Session runs SQL --------------------

function files(...ids: string[]): InspectorWorkspaceState {
  return ids.reduce((state, id) => reduce(state, { type: "session/opened", placement: "current",
    session: { overview: { ...mockOverview, sessionId: id }, openedAt: mockOverview.modifiedAt } }),
  createInspectorWorkspaceState());
}

/** `run` as the Session's Run `runId`, from submission to success. */
function ran(state: InspectorWorkspaceState, runId: string, run: QueryRun = mockQueryRun): InspectorWorkspaceState {
  return completeRun(state, "A", { ...run, runId }, { attemptId: `attempt-${runId}` });
}

function routeOf(state: InspectorWorkspaceState, runId: string): RunRoute {
  const tab = runTabOf(state, runId);
  if (!tab) throw new Error(`No Run Tab holds ${runId}`);
  return tab.route;
}

function tabIdOf(state: InspectorWorkspaceState, runId: string): string {
  const tab = runTabOf(state, runId);
  if (!tab) throw new Error(`No Run Tab holds ${runId}`);
  return tab.id;
}

const choose = (state: InspectorWorkspaceState, runId: string, view: RunView) =>
  reduce(state, { type: "run/view-selected", tabId: tabIdOf(state, runId), view });
const go = (state: InspectorWorkspaceState, runId: string, route: InspectionRoute) =>
  reduce(state, { type: "tab/navigate", sourceTabId: tabIdOf(state, runId), route });

/** Back, as the controller replays it: one position before the cursor. */
function back(state: InspectorWorkspaceState): InspectorWorkspaceState {
  const targetIndex = state.navigation.history.cursor - 1;
  const started = reduce(state, { type: "navigation/replay-started", targetIndex,
    target: state.navigation.history.entries[targetIndex]! });
  const pending = started.navigation.pendingReplay;
  if (!pending) throw new Error("Back was refused");
  return reduce(started, { type: "navigation/replay-committed", intent: pending.intent });
}

const ROWS: RunRoute = { root: "run", view: "results", part: "rows" };
const BATCHES: RunRoute = { root: "run", view: "results", part: "batches" };
const EXECUTED: RunRoute = { root: "run", view: "plan", phase: "physical.executed" };
const OPTIMIZED: RunRoute = { root: "run", view: "plan", phase: "logical.optimized" };
const OPERATORS: RunRoute = { root: "run", view: "profile", part: "operators" };
const OBSERVATIONS: RunRoute = { root: "run", view: "profile", part: "observations" };

/** A delivered Run with no batch summaries, and none produced. */
const unbatched: QueryRun = Object.freeze({
  ...mockQueryRun,
  batches: [],
  totalBatches: 0,
  coverage: { ...mockQueryRun.coverage, totalBatches: 0, retainedBatchSummaries: 0 },
});

// --- Bindings for the Tools a Run Tab shows -----------------------------

function runSession(
  run: QueryRun | null,
  route: RunRoute = ROWS,
  execution: QueryRunExecution = runExecution({ runId: run?.runId ?? "run-queued" }),
  runEvidence: RunEvidence | null = run?.evidence ?? null,
): InspectionSessionBinding {
  return sessionBinding({ tab: runTabBinding(execution.runId, { execution, route }), route, runSnapshot: run, runEvidence });
}

function propertiesMarkup(session: InspectionSessionBinding): string {
  return renderToStaticMarkup(<I18nProvider><FormatFrontendProvider store={capabilities}>
    <WorkbenchProjectionProvider panes={[paneOf(session)]} activePaneId="pane-1" rootSelectionInFlight={false}
      runningSessionIds={[]} actions={noopWorkspaceActions()} scrollMemory={{ read: () => 0, write: () => {} }}>
      <PropertiesToolView />
    </WorkbenchProjectionProvider>
  </FormatFrontendProvider></I18nProvider>);
}

const outlineLabels: InspectionNavigationLabels = {
  ariaLabel: "Outline",
  revision: "Revision",
  query: "Query",
  run: "Run",
  runResults: "Results",
  runRows: "Rows",
  runBatches: "Batches",
  runPlan: "Plan",
  runProfile: "Profile",
  runOperators: "Operators",
  runObservations: "Observations",
  loading: "Listing…",
  loadMore: "Load more",
  loadMoreAria: (label) => `Load more children of ${label}`,
  listFailed: (label, error) => `Could not list ${label}: ${error}`,
  truncated: "Truncated",
  counted: (label, count) => `${label} (${count})`,
};

describe("a Run Tab's docked evidence", () => {
  test("the fixed Tool set places Results below and Plan operator on the right", () => {
    expect([...WORKBENCH_VIEW_IDS]).toEqual(
      ["workspaceExplorer", "activeTabOutline", "properties", "preview", "physicalEntries", "selectedBytes", "runResults", "planOperator"],
    );
    const layout = createWorkbenchLayout();
    const placed = Object.values(layout.regions).flatMap((region) => region.views);
    expect([...placed].sort()).toEqual([...WORKBENCH_VIEW_IDS].sort());
    expect(layout.regions.bottomPanel.views).toEqual(["preview", "physicalEntries", "selectedBytes", "runResults"]);
    expect(layout.regions.secondarySidebar.views).toContain("planOperator");
    expect(en["shell.runResultsView"]).toBe("Results");
  });

  test("only a delivered Run offers its evidence Tools", () => {
    for (const run of [mockQueryRun, null]) {
      const tools = projectActiveTabTools(runSession(run));
      expect(tools.activeTabKind).toBe("run");
      expect(tools.availableViews).toEqual(["workspaceExplorer", "activeTabOutline", "properties",
        ...(run ? ["runResults", "planOperator"] as const : [])]);
      expect(tools.properties?.kind).toBe("runProperties");
      expect([tools.preview, tools.physicalEntries, tools.selectedBytes]).toEqual([null, null, null]);
    }
  });

  test("Results reopens the bottom Panel even at the same Results address, and its active state follows visibility", async () => {
    const dom = await mountReactDom(workbench(runSession(mockQueryRun)));
    const resultsControl = () => dom.container.querySelector<HTMLButtonElement>('[data-run-view="results"]')!;
    const panel = () => dom.container.querySelector<HTMLElement>('section[data-workbench-tool-region="bottomPanel"]');
    try {
      expect(panel()?.querySelector('[aria-label="Run result rows"]')).not.toBeNull();
      expect(dom.container.querySelector('.run-page .run-results-view')).toBeNull();
      expect(resultsControl().getAttribute("aria-pressed")).toBe("true");
      expect(resultsControl().getAttribute("aria-expanded")).toBe("true");
      await dom.click(buttonNamed(panel()!, "Close Panel"));
      expect(panel()).toBeNull();
      expect(resultsControl().getAttribute("aria-pressed")).toBe("false");
      await dom.click(resultsControl());
      expect(panel()?.querySelector('[aria-label="Run result rows"]')).not.toBeNull();
      expect(resultsControl().getAttribute("aria-pressed")).toBe("true");
      // Results and the Plan remain readable at once, with one operator inspector.
      expect(dom.container.querySelector('.run-page .plan-map-view')).not.toBeNull();
      const inspector = dom.container.querySelector('.plan-node-inspector');
      expect(inspector?.closest('[data-workbench-tool-region="secondarySidebar"]')).not.toBeNull();
      expect(dom.container.querySelector('.run-page .plan-node-inspector')).toBeNull();
    } finally { await dom.dispose(); }
  });

  test("Plan and Profile retain the bottom Results, and a new Run supplies only its own snapshot", async () => {
    const dom = await mountReactDom(workbench(runSession(mockQueryRun, EXECUTED)));
    const bottom = () => dom.container.querySelector<HTMLElement>('[data-workbench-tool-region="bottomPanel"]')!;
    try {
      await dom.click(dom.container.querySelector<HTMLButtonElement>('[data-run-view="results"]')!);
      for (const route of [EXECUTED, OPERATORS, BATCHES]) {
        await dom.update(workbench(runSession(mockQueryRun, route)));
        expect(bottom().querySelector('.run-results-view')).not.toBeNull();
        expect(dom.container.querySelector('[data-run-view="results"][aria-pressed="true"]')).not.toBeNull();
      }
      expect(bottom().textContent).toContain("1 batch");
      // Results navigation leaves the last central Profile visible.
      expect(dom.container.querySelector('.run-page .run-profile-view')).not.toBeNull();
      const other = { ...mockQueryRun, runId: "other-run", totalRows: 19 };
      await dom.update(workbench(runSession(other, ROWS, runExecution({ runId: other.runId }))));
      expect(bottom().textContent).toContain("19 rows");
      expect(bottom().textContent).not.toContain("25 rows");
      // A stale producer's result cannot appear under another accepted Run.
      await dom.update(workbench(runSession(mockQueryRun, ROWS, runExecution({ runId: "other-run" }))));
      expect(bottom().querySelector('.run-results-view')).toBeNull();
    } finally { await dom.dispose(); }
  });

  test("the Run Tab restores both readings after its page unmounts", async () => {
    const saved = (route: RunRoute, editor: Exclude<RunRoute, { view: "results" }>) => {
      const session = runSession(mockQueryRun, route);
      if (session.tab.kind !== "run") throw new Error("Expected a Run Tab");
      return { ...session, tab: { ...session.tab, evidenceViews: { results: "batches" as const, editor } } };
    };
    const dom = await mountReactDom(workbench(saved(BATCHES, OBSERVATIONS as Extract<RunRoute, { view: "profile" }>)));
    try {
      await dom.update(workbench(sessionBinding()));
      await dom.update(workbench(saved(BATCHES, OBSERVATIONS as Extract<RunRoute, { view: "profile" }>)));
      expect(dom.container.querySelector('.run-page .run-profile-view')).not.toBeNull();
      await dom.update(workbench(saved(EXECUTED, EXECUTED as Extract<RunRoute, { view: "plan" }>)));
      await dom.update(workbench(sessionBinding()));
      await dom.update(workbench(saved(EXECUTED, EXECUTED as Extract<RunRoute, { view: "plan" }>)));
      expect(dom.container.querySelector('[data-workbench-tool-region="bottomPanel"]')?.textContent).toContain("1 batch");
    } finally { await dom.dispose(); }
  });

  test("a remembered layout naming the Run Result View is refused", () => {
    const layout = createWorkbenchLayout();
    const retired = {
      ...layout,
      regions: { ...layout.regions, bottomPanel: { ...layout.regions.bottomPanel,
        views: [...layout.regions.bottomPanel.views, "runResult"] } },
    } as unknown as WorkbenchLayoutState;
    expect(restoreWorkbenchLayout(retired)).toBeNull();
    expect(restoreWorkbenchLayout(layout)).toEqual(layout);
  });
});

describe("scenario 40: Results' two views (ADR-0182 decision 2)", () => {
  function results(run: QueryRun, part: "rows" | "batches", onSelectPart: (part: "rows" | "batches") => void = () => {}) {
    return renderToStaticMarkup(<I18nProvider>
      <RunResultsView run={run} part={part} onSelectPart={onSelectPart} />
    </I18nProvider>);
  }

  test("Rows and Batches are one toggle; Batches states the batch total", async () => {
    const chosen: string[] = [];
    const dom = await mountReactDom(<I18nProvider>
      <RunResultsView run={mockQueryRun} part="rows" onSelectPart={(part) => chosen.push(part)} />
    </I18nProvider>);
    try {
      const toggle = dom.container.querySelector<HTMLElement>('[role="group"][aria-label="What Results shows"]')!;
      expect(buttonNamed(toggle, "Rows").getAttribute("aria-pressed")).toBe("true");
      expect(buttonNamed(toggle, "Batches").disabled).toBe(false);
      await dom.click(buttonNamed(toggle, "Batches"));
      expect(chosen).toEqual(["batches"]);
    } finally { await dom.dispose(); }
    const batches = results(mockQueryRun, "batches");
    expect(mockQueryRun.totalBatches).toBe(1);
    expect(batches).toContain('<span class="run-view__coverage" title="1 batch">1 batch</span>');
    expect(batches).toContain('aria-label="Arrow batch summaries"');
    // Only some of the total retained: the line says how many of it.
    const partial = results({ ...mockQueryRun, totalBatches: 3 }, "batches");
    expect(partial).toContain("1 of 3 batch summaries retained");
  });

  test("where no summaries were retained Batches is unavailable and says why", () => {
    for (const [run, reason] of [
      [unbatched, "The Run produced no batches"],
      [{ ...unbatched, totalBatches: 4 }, "4 batches; no batch summaries were retained"],
      [{ ...unbatched, totalBatches: 1 }, "1 batch; its summary was not retained"],
    ] as const) {
      const rows = results(run, "rows");
      const batches = rows.match(/<button[^>]*>Batches<\/button>/)?.[0] ?? "";
      expect(batches).toContain("disabled");
      expect(batches).toContain(`title="${reason}"`);
      // Its reason describes the control and is stated once on the Rows line.
      expect(rows).toContain(`class="visually-hidden">${reason}</span>`);
      expect(rows).toContain(`· ${reason}</span>`);
    }
  });

  test("a Run without summaries is never addressed at its Batches", () => {
    expect(offeredRunAddresses(unbatched, unbatched.evidence).batches).toBe(false);
    expect(resolveRunRoute(unbatched, unbatched.evidence, BATCHES)).toEqual(ROWS);
    expect(runRouteIsOffered(unbatched, unbatched.evidence, BATCHES)).toBe(false);
    expect(offeredRunAddresses(mockQueryRun, mockQueryRun.evidence).batches).toBe(true);
    expect(runRouteIsOffered(mockQueryRun, mockQueryRun.evidence, BATCHES)).toBe(true);
  });
});

describe("scenario 41: a Run's Properties (ADR-0182 decision 3)", () => {
  const stated: QueryRun = Object.freeze({
    ...mockQueryRun,
    tables: ["data", "row_groups"],
    coverage: { ...mockQueryRun.coverage, rowLimited: true, truncatedCells: 3 },
    resources: { cohortId: "query-cohort-2", policyRevision: "settings-7", queryMemoryMib: 512,
      queryExecutionUnits: null, executionWeight: 2 },
    settings: {
      schema: { profileId: "settings.datafusion.v1", sha256: "5".repeat(64) },
      values: [{ key: "datafusion.execution.batch_size", value: 8192, valueKind: "integer" as const }],
    },
  });

  test("states the file, its bounds, its Table Bindings, its reservation and its engine", () => {
    const markup = propertiesMarkup(runSession(stated));
    for (const fact of [
      // The file it read, with its Revision and access.
      mockOverview.sourcePath, "Target Revision", mockOverview.sourceRevision, "Local file",
      // The bounds that limited its Results, marked where they held it back.
      "Results bounds", "500 rows · reached", "8.00 MiB", "4,096 characters",
      "3 cells shown to their first 4,096 characters",
      // Its Table Bindings, resource reservation and engine settings.
      "Table Bindings", "row_groups", "query-cohort-2", "settings-7", "512",
      "Engine", "55.1.0", "datafusion.execution.batch_size", "8,192",
      // Its exact handle, which the page keeps only in its title's hover.
      stated.runId,
    ]) expect(markup).toContain(fact);
  });

  test("repeats nothing the page states", () => {
    const markup = propertiesMarkup(runSession(stated));
    for (const pageFact of [
      // Its state, duration, row and metric counts, SQL, coverage line and capture.
      "Succeeded", "1.84 s", `${stated.totalRows} rows`, "25 rows · 7 columns", stated.sql,
      "captured metric observations", "Metrics", "metrics off",
    ]) expect(markup).not.toContain(pageFact);
  });

  test("reads the same on every view of the page", () => {
    const routes: RunRoute[] = [ROWS, BATCHES, EXECUTED, OPTIMIZED, OPERATORS, OBSERVATIONS];
    const [first, ...rest] = routes.map((route) => propertiesMarkup(runSession(stated, route)));
    expect(first).toContain("Results bounds");
    for (const markup of rest) expect(markup).toBe(first!);
  });

  test.each(["queued", "running"] as const)("a %s Run states only what is known so far", (state) => {
    const execution = runExecution({ runId: "run-pending", state, durationMs: null });
    const markup = propertiesMarkup(runSession(null, ROWS, execution));
    // What it was accepted to read, and its handle.
    for (const fact of [mockOverview.sourcePath, mockOverview.sourceRevision, "Local file", "run-pending"]) {
      expect(markup).toContain(fact);
    }
    // Nothing it has not delivered yet.
    for (const unknown of ["Results bounds", "Table Bindings", "Engine version", "resource policy"]) {
      expect(markup).not.toContain(unknown);
    }
  });
});

describe("scenario 42: a Run Tab's Outline (ADR-0182 decision 5)", () => {
  async function mountOutline(session: InspectionSessionBinding) {
    const navigated: InspectionRoute[] = [];
    const chosen: RunView[] = [];
    const dom = await mountReactDom(<I18nProvider><FormatFrontendProvider store={capabilities}>
      <InspectionSessionOutline session={session} labels={outlineLabels}
        onNavigate={(route) => navigated.push(route)} onSelectRunView={(view) => chosen.push(view)} />
    </FormatFrontendProvider></I18nProvider>);
    const rows = () => [...dom.container.querySelectorAll<HTMLElement>(".inspection-session-outline__row")];
    const row = (label: string) => {
      const found = rows().find((element) => element.textContent === label);
      if (!found) throw new Error(`No Outline row ${label}`);
      return found;
    };
    return { dom, navigated, chosen, rows, row };
  }

  test("lists only what the Run has, and marks where the page stands", async () => {
    const outline = await mountOutline(runSession(unbatched, ROWS));
    try {
      expect(outline.rows().map((element) => element.textContent)).toEqual(["Run", "Results", "Rows", "Plan", "Profile"]);
      expect(outline.row("Rows").getAttribute("aria-current")).toBe("location");
      expect(outline.row("Results").getAttribute("aria-expanded")).toBe("true");
      expect(outline.row("Plan").getAttribute("aria-expanded")).toBe("false");
    } finally { await outline.dom.dispose(); }

    // No Plan retained and no metrics captured: neither view is listed.
    const bare: QueryRun = { ...unbatched, evidence: runEvidenceFor({ ...unbatched.evidence.plan, artifacts: [] }, null) };
    const minimal = await mountOutline(runSession(bare, ROWS));
    try {
      expect(minimal.rows().map((element) => element.textContent)).toEqual(["Run", "Results", "Rows"]);
    } finally { await minimal.dom.dispose(); }
  });

  test.each(["failed", "canceled"] as const)("a %s Run that left evidence lists its Results view without Rows, its Plan and Profile", async (state) => {
    const execution = runExecution({ runId: "run-ended", state, failure: state === "failed" ? PLANNING_FAILURE : null });
    const left = runEvidenceFor(mockQueryRun.evidence.plan, mockQueryRun.evidence.metrics, { outcome: "partial" });
    const outline = await mountOutline(runSession(null, ROWS, execution, left));
    try {
      expect(outline.rows().map((element) => element.textContent)).toEqual(["Run", "Results", "Plan", "Profile"]);
      // Results has no address to list; its view, which says why, is where the page stands.
      expect(outline.row("Results").getAttribute("aria-expanded")).toBeNull();
      expect(outline.row("Results").getAttribute("aria-current")).toBe("location");
      await outline.dom.click(outline.row("Results"));
      expect(outline.chosen).toEqual(["results"]);
    } finally { await outline.dom.dispose(); }
    expect(offeredRunAddresses(null, left)).toMatchObject({ delivered: true, results: false, batches: false, profile: true });
  });

  test.each(["queued", "running"] as const)("lists nothing under a %s Run", async (state) => {
    const execution = runExecution({ runId: "run-pending", state, durationMs: null });
    const outline = await mountOutline(runSession(null, ROWS, execution));
    try {
      expect(outline.rows().map((element) => element.textContent)).toEqual(["Run"]);
      expect(outline.row("Run").getAttribute("aria-expanded")).toBeNull();
    } finally { await outline.dom.dispose(); }
  });

  test("activating an address shows it, and activating a view chooses that view", async () => {
    const outline = await mountOutline(runSession(mockQueryRun, EXECUTED));
    try {
      // The current view opens on its phases, in the engine's names.
      const phases = mockQueryRun.evidence.plan.artifacts.map((artifact) => artifact.phase.nativeName);
      for (const phase of phases) expect(outline.row(phase)).toBeDefined();
      expect(outline.row("Physical executed").getAttribute("aria-current")).toBe("location");
      await outline.dom.click(outline.row("Optimized logical"));
      expect(outline.navigated).toEqual([OPTIMIZED]);
      // A view's row has no address of its own: it chooses the view, as its
      // evidence Tab does, at the address last chosen in it.
      await outline.dom.click(outline.row("Profile"));
      await act(async () => {
        outline.row("Results").dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
      });
      expect(outline.chosen).toEqual(["profile", "results"]);
      // Operator Instances are the page's content, never Outline rows.
      expect(outline.rows().some((element) => /Exec|Scan|Projection/.test(element.textContent ?? ""))).toBe(false);
      expect(outline.dom.container.querySelector(".plan-node-inspector, .plan-quick-look")).toBeNull();
    } finally { await outline.dom.dispose(); }
  });
});

describe("scenario 44: navigation between a Run page's views (ADR-0182 decision 2)", () => {
  test("a Run Tab opens on its Results, and only well-formed addresses of its own are taken", () => {
    const state = ran(files("A"), "run-1");
    expect(routeOf(state, "run-1")).toEqual(ROWS);
    expect(state.runPage).toBe(DEFAULT_RUN_PAGE_CHOICE);
    for (const route of [
      { root: "run", page: "summary" }, { root: "run", page: "arrow" }, { root: "run", page: "results" },
      { root: "run", view: "results", part: "cells" }, { root: "run", view: "plan", phase: "" },
      { root: "run", view: "profile", part: "operators", operator: "node-1" }, { root: "run", view: "metrics" },
      { root: "run", view: "plan", phase: "physical.unretained" },
    ]) {
      expect(isRunRoute(route) && runRouteIsOffered(mockQueryRun, mockQueryRun.evidence, route as RunRoute)).toBe(false);
      expect(go(state, "run-1", route as unknown as InspectionRoute)).toBe(state);
    }
    expect(RUN_VIEWS.map((view) => isRunRoute(resolveRunRoute(mockQueryRun, mockQueryRun.evidence,
      view === "results" ? ROWS : view === "plan" ? { root: "run", view, phase: null } : OPERATORS)))).toEqual([true, true, true]);
  });

  test("choosing a view by its Tab, its toggle or the Outline adds a History entry, and Back returns", () => {
    let state = ran(files("A"), "run-1");
    const opened = state.navigation.history.entries.length;
    // Its evidence Tab (`selectRunView`): the Plan view at its executed phase.
    state = choose(state, "run-1", "plan");
    expect(routeOf(state, "run-1")).toEqual(EXECUTED);
    // Its phase toggle, then the Outline's Observations row.
    state = go(state, "run-1", OPTIMIZED);
    state = go(state, "run-1", OBSERVATIONS);
    const visited = state.navigation.history.entries.slice(opened);
    expect(visited.map((location) => location.kind === "run" ? location.route : null))
      .toEqual([EXECUTED, OPTIMIZED, OBSERVATIONS]);
    expect(state.navigation.history.cursor).toBe(state.navigation.history.entries.length - 1);
    // Choosing the view the page already shows is no visit.
    const settled = choose(state, "run-1", "profile");
    expect(settled.navigation.history.entries).toHaveLength(state.navigation.history.entries.length);
    expect(routeOf(settled, "run-1")).toEqual(OBSERVATIONS);

    state = back(state);
    expect(routeOf(state, "run-1")).toEqual(OPTIMIZED);
    state = back(state);
    expect(routeOf(state, "run-1")).toEqual(EXECUTED);
    state = back(state);
    expect(routeOf(state, "run-1")).toEqual(ROWS);
    expect(activeWorkspaceNavigationLocation(state)).toMatchObject({ kind: "run", runId: "run-1", route: ROWS });
  });

  test("the chosen view carries to the next Run's page, from its acceptance", () => {
    let state = ran(files("A"), "run-1");
    state = go(choose(state, "run-1", "profile"), "run-1", OBSERVATIONS);
    expect(state.runPage).toMatchObject({ view: "profile", profile: "observations" });
    state = acceptRun(submitRun(state, "A", { attemptId: "attempt-run-2" }), "A",
      { attemptId: "attempt-run-2", runId: "run-2" });
    expect(routeOf(state, "run-2")).toEqual(OBSERVATIONS);
    // A Run with no evidence yet has no view to choose; its page states its state.
    expect(choose(state, "run-2", "plan")).toBe(state);
    expect(go(state, "run-2", ROWS)).toBe(state);
    state = succeedRun(state, "A", { ...mockQueryRun, runId: "run-2" }, { attemptId: "attempt-run-2" });
    expect(routeOf(state, "run-2")).toEqual(OBSERVATIONS);
    // The older Run's page keeps its own address.
    expect(routeOf(state, "run-1")).toEqual(OBSERVATIONS);
  });

  test("the view Back returns to is the one the next Run opens on", () => {
    let state = ran(files("A"), "run-1");
    state = choose(choose(state, "run-1", "plan"), "run-1", "profile");
    state = back(state);
    expect(routeOf(state, "run-1")).toEqual(EXECUTED);
    expect(state.runPage).toMatchObject({ view: "plan" });
    state = acceptRun(submitRun(state, "A", { attemptId: "attempt-run-2" }), "A",
      { attemptId: "attempt-run-2", runId: "run-2" });
    expect(routeOf(state, "run-2")).toEqual({ root: "run", view: "plan", phase: "physical.executed" });
  });

  test("a view returns to the address last chosen in it", () => {
    let state = ran(files("A"), "run-1");
    state = go(choose(state, "run-1", "plan"), "run-1", OPTIMIZED);
    state = choose(state, "run-1", "results");
    expect(routeOf(state, "run-1")).toEqual(ROWS);
    state = choose(state, "run-1", "plan");
    expect(routeOf(state, "run-1")).toEqual(OPTIMIZED);
  });

  test("a Run without the carried address shows the nearest it has, keeping the choice for the next", () => {
    let state = ran(files("A"), "run-1");
    state = go(state, "run-1", BATCHES);
    // Run 2 retained no batch summaries: it opens on Batches, and its Rows
    // stand in once it delivers. Its History position follows, so Back
    // never lands on an address the Run does not have.
    state = acceptRun(submitRun(state, "A", { attemptId: "attempt-run-2" }), "A",
      { attemptId: "attempt-run-2", runId: "run-2" });
    expect(routeOf(state, "run-2")).toEqual(BATCHES);
    state = succeedRun(state, "A", { ...unbatched, runId: "run-2" }, { attemptId: "attempt-run-2" });
    expect(routeOf(state, "run-2")).toEqual(ROWS);
    const run2 = tabIdOf(state, "run-2");
    expect(state.navigation.history.entries
      .filter((location) => location.kind === "run" && location.tabId === run2)
      .map((location) => location.kind === "run" ? location.route : null)).not.toContainEqual(BATCHES);
    expect(state.runPage).toMatchObject({ view: "results", results: "batches" });
    // Run 3 has its batches, and opens on them.
    state = ran(state, "run-3");
    expect(routeOf(state, "run-3")).toEqual(BATCHES);
    // A phase the next Run did not retain falls to its executed phase.
    state = go(choose(state, "run-3", "plan"), "run-3", OPTIMIZED);
    const executedOnly: QueryRun = { ...mockQueryRun, evidence: runEvidenceFor({ ...mockQueryRun.evidence.plan,
      artifacts: mockQueryRun.evidence.plan.artifacts.filter((artifact) => artifact.phase.nativeId === "physical.executed") },
    mockQueryRun.evidence.metrics) };
    state = ran(state, "run-4", executedOnly);
    expect(routeOf(state, "run-4")).toEqual(EXECUTED);
    expect(state.runPage).toMatchObject({ view: "plan", phase: "logical.optimized" });
  });
});

describe("an ended Run's page (ADR-0182 decision 8)", () => {
  function page(session: InspectionSessionBinding, execution: QueryRunExecution, route: RunRoute = ROWS) {
    return renderToStaticMarkup(<I18nProvider><FormatFrontendProvider store={capabilities}>
      <RunPage session={session} execution={execution} route={route} onNavigate={() => {}} onSelectView={() => {}} />
    </FormatFrontendProvider></I18nProvider>);
  }

  test("a canceled or failed Run keeps its note and, with no evidence delivered, no evidence Tabs", () => {
    for (const state of ["canceled", "failed"] as const) {
      const execution = runExecution({ runId: "run-ended", state, failure: state === "failed" ? PLANNING_FAILURE : null });
      const markup = page(runSession(null, ROWS, execution), execution);
      expect(markup).toContain(`data-run-state="${state}"`);
      expect(markup).toContain(state === "canceled" ? "run-page__note" : "run-page__outcome");
      expect(markup).not.toContain('role="tablist"');
      expect(markup).not.toContain("has-evidence");
    }
  });

  test("evidence an ended Run delivers is read under its note, through the one seam", () => {
    // Only a succeeded Run delivers evidence today; the Run Evidence segment
    // (ADR-0181) will hand a canceled Run's here, and the page reads it as
    // it reads a succeeded Run's.
    const execution = runExecution({ runId: mockQueryRun.runId, state: "canceled" });
    const markup = page(runSession(mockQueryRun, ROWS, execution), execution);
    expect(markup.indexOf("run-page__note")).toBeGreaterThan(-1);
    expect(markup.indexOf('role="tablist"')).toBeGreaterThan(markup.indexOf("run-page__note"));
    expect(markup).toContain("has-evidence has-outcome");
  });

  test("the Run page's first commit of its evidence is the Query's render commit, on any view", async () => {
    const committed: string[] = [];
    const original = pluginRenderPerformance.committed;
    pluginRenderPerformance.committed = (key, kind) => { committed.push(`${kind ?? "render"}:${key}`); return undefined; };
    try {
      for (const route of [EXECUTED, ROWS]) {
        const execution = runExecution({ runId: mockQueryRun.runId });
        const dom = await mountReactDom(<I18nProvider><FormatFrontendProvider store={capabilities}>
          <RunPage session={runSession(mockQueryRun, route, execution)} execution={execution} route={route}
            onNavigate={() => {}} onSelectView={() => {}} />
        </FormatFrontendProvider></I18nProvider>);
        await dom.dispose();
      }
    } finally {
      pluginRenderPerformance.committed = original;
    }
    // Once per mount, whichever view it opened on.
    expect(committed.filter((entry) => entry === `render:${mockQueryRun.runId}`)).toHaveLength(2);
  });
});
