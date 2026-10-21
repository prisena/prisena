import { describe, expect, test } from "bun:test";
import type { RunRoute } from "../src/types";
import { projectEditorWindowState } from "../src/workbench/editorWindowState";
import { DEFAULT_RUN_PAGE_CHOICE, type RunPageChoice } from "../src/workbench/runPages";
import { createWorkspacePaneBindingsProjector } from "../src/workbench/workspaceBindings";
import { createInspectorWorkspaceState, inspectorWorkspaceReducer as reduce } from "../src/workbench/workspaceReducer";
import { findTabPaneId, projectPaneState } from "../src/workbench/workspaceSelectors";
import type { InspectorWorkspaceState } from "../src/workbench/workspaceState";
import { mockOverview } from "./documentFixtures";
import { completeRun, runTabOf } from "./runFixtures";
import { noopSessionActions } from "./sessionFixtures";
import { mockQueryRun } from "./tabularFixtures";

const BATCHES: RunRoute = { root: "run", view: "results", part: "batches" };
const ROWS: RunRoute = { root: "run", view: "results", part: "rows" };
const PLAN: RunRoute = { root: "run", view: "plan", phase: "physical.executed" };
const PROFILE: RunRoute = { root: "run", view: "profile", part: "observations" };

function workspace(choice: RunPageChoice = DEFAULT_RUN_PAGE_CHOICE): InspectorWorkspaceState {
  const opened = reduce({ ...createInspectorWorkspaceState(), runPage: choice }, {
    type: "session/opened", placement: "current",
    session: { overview: { ...mockOverview, sessionId: "A" }, openedAt: mockOverview.modifiedAt },
  });
  return completeRun(opened, "A", mockQueryRun);
}

const tabOf = (state: InspectorWorkspaceState) => runTabOf(state, mockQueryRun.runId)!;
const navigate = (state: InspectorWorkspaceState, route: RunRoute) => reduce(state, {
  type: "tab/navigate", sourceTabId: tabOf(state).id, route,
});

function replay(state: InspectorWorkspaceState, route: RunRoute): InspectorWorkspaceState {
  const tabId = tabOf(state).id;
  const targetIndex = state.navigation.history.entries.findIndex(location => location.kind === "run"
    && location.tabId === tabId && JSON.stringify(location.route) === JSON.stringify(route));
  expect(targetIndex).toBeGreaterThanOrEqual(0);
  const started = reduce(state, { type: "navigation/replay-started", targetIndex,
    target: state.navigation.history.entries[targetIndex]! });
  return reduce(started, { type: "navigation/replay-committed", intent: started.navigation.pendingReplay!.intent });
}

describe("the Run Tab's independent Results and Editor readings", () => {
  test("the first navigation preserves the other reading from its initial route", () => {
    const profile = navigate(workspace({ ...DEFAULT_RUN_PAGE_CHOICE, view: "profile", profile: "observations" }), BATCHES);
    expect(tabOf(profile).evidenceViews).toEqual({ results: "batches", editor: PROFILE });
    const batches = navigate(workspace({ ...DEFAULT_RUN_PAGE_CHOICE, results: "batches" }), PLAN);
    expect(tabOf(batches).evidenceViews).toEqual({ results: "batches", editor: PLAN });
  });

  test("both readings survive Tab activation, Pane moves, and Editor Window projection", () => {
    let state = navigate(navigate(workspace(), PROFILE), BATCHES);
    const tab = tabOf(state);
    const snapshot = tab.run;
    state = reduce(state, { type: "tab/activate", paneId: "pane-1", tabId: "A" });
    state = reduce(state, { type: "tab/activate", paneId: "pane-1", tabId: tab.id });
    expect(tabOf(state).evidenceViews).toBe(tab.evidenceViews);
    state = reduce(state, { type: "tab/split", tabId: tab.id, targetPaneId: "pane-1", direction: "right" });
    expect(tabOf(state).evidenceViews).toBe(tab.evidenceViews);
    state = reduce(state, { type: "editor-window/detach", tabId: tab.id, windowId: "run-window" });
    const projected = projectEditorWindowState(state, "run-window");
    const pane = projectPaneState(projected, projected.activePaneId)!;
    expect(pane.activeSession?.tab.kind).toBe("run");
    expect(pane.activeSession?.tab.kind === "run" && pane.activeSession.tab.evidenceViews)
      .toBe(tab.evidenceViews);
    expect(pane.activeSession?.runSnapshot).toBe(snapshot);
    state = reduce(state, { type: "editor-window/return", windowId: "run-window" });
    expect(tabOf(state).evidenceViews).toEqual({ results: "batches", editor: PROFILE });
    state = reduce(state, { type: "tab/close", tabId: tab.id });
    expect(runTabOf(state, mockQueryRun.runId)).toBeNull();
  });

  test("Back and Forward update the addressed reading while retaining the other", () => {
    let state = navigate(navigate(navigate(navigate(workspace(), PLAN), BATCHES), PROFILE), ROWS);
    state = replay(state, BATCHES);
    expect(tabOf(state).route).toEqual(BATCHES);
    expect(tabOf(state).evidenceViews).toEqual({ results: "batches", editor: PROFILE });
    state = replay(state, PLAN);
    expect(tabOf(state).evidenceViews).toEqual({ results: "batches", editor: PLAN });
    state = replay(state, ROWS);
    expect(tabOf(state).evidenceViews).toEqual({ results: "rows", editor: PLAN });
  });

  test("the binding projector invalidates when only independent readings change", () => {
    let state = navigate(workspace(), PROFILE);
    const tab = tabOf(state);
    const paneId = findTabPaneId(state, tab.id)!;
    const project = createWorkspacePaneBindingsProjector(() => noopSessionActions());
    const before = project(state).find(pane => pane.id === paneId)!;
    const evidenceViews = { results: "batches", editor: PROFILE } as const;
    state = { ...state, tabs: { ...state.tabs, [tab.id]: { ...tab, evidenceViews } } };
    const after = project(state).find(pane => pane.id === paneId)!;
    expect(after).not.toBe(before);
    expect(after.activeSession?.tab.kind === "run" && after.activeSession.tab.evidenceViews)
      .toBe(evidenceViews);
    expect(project(state).find(pane => pane.id === paneId)).toBe(after);
  });
});
