import { expect, test } from "bun:test";
import { mockOverview } from "./documentFixtures";
import { mockQueryRun } from "./tabularFixtures";
import { acceptRun, completeRun, runTabOf, submitRun } from "./runFixtures";
import { driveWorkspaceSources } from "./workspaceFixtures";
import { createInspectorWorkspaceState, inspectorWorkspaceReducer as reduce } from "../src/workbench/workspaceReducer";
import { closeEditorWindowTabs } from "../src/workbench/closeEditorWindow";
import { editorWindowTabIds } from "../src/workbench/editorWindowState";
import { findTabPaneId, projectSessionState } from "../src/workbench/workspaceSelectors";
import type { InspectorWorkspaceState } from "../src/workbench/workspaceState";

/** Three File Tabs, each its Session's only Tab, all moved into one Editor Window. */
function workspaceWithWindow(): InspectorWorkspaceState {
  let state = createInspectorWorkspaceState();
  for (const id of ["a", "b", "c", "main"]) {
    state = reduce(state, { type: "session/opened", placement: "current", session: {
      overview: { ...mockOverview, sessionId: id, sourcePath: `/data/${id}.parquet` },
      openedAt: mockOverview.modifiedAt, queryDraft: "SELECT 1",
    } });
  }
  state = reduce(state, { type: "editor-window/detach", tabId: "a", windowId: "editor-1" });
  state = reduce(state, { type: "editor-window/move-tab", tabId: "b", windowId: "editor-1" });
  return reduce(state, { type: "editor-window/move-tab", tabId: "c", windowId: "editor-1" });
}

/** A Session's last Tab closes once its Worker has released it, as `closeTab` does. */
function releaseSession(state: InspectorWorkspaceState, id: string): InspectorWorkspaceState {
  const requestId = `close-${id}`;
  const started = reduce(state, { type: "session/close-started", sessionId: id, tabId: id, requestId });
  return reduce(started, { type: "session/close-succeeded", sessionId: id, tabId: id, requestId });
}

test("closing an Editor Window closes its Tabs in turn and returns only those that stay", async () => {
  let state = workspaceWithWindow();
  expect(editorWindowTabIds(state, "editor-1")).toEqual(["a", "b", "c"]);
  const asked: string[] = [];
  const returned: string[][] = [];
  await closeEditorWindowTabs("editor-1", {
    read: () => state,
    async closeTab(tabId) {
      asked.push(tabId);
      // The Worker release is asynchronous, and the next Tab waits for it.
      await Promise.resolve();
      if (tabId === "b") return; // Close refuses, e.g. while its Query runs.
      if (tabId === "c") throw new Error("The Worker could not release the Session");
      state = releaseSession(state, tabId);
    },
    returnRemaining(windowId) {
      returned.push(editorWindowTabIds(state, windowId));
      state = reduce(state, { type: "editor-window/return", windowId });
    },
  });
  expect(asked).toEqual(["a", "b", "c"]);
  expect(state.tabs.a).toBeUndefined();
  expect(state.sessions.a).toBeUndefined();
  // What could not close goes back to the main window together, once.
  expect(returned).toEqual([["b", "c"]]);
  expect(findTabPaneId(state, "b")).toBe(findTabPaneId(state, "main"));
  expect(findTabPaneId(state, "c")).toBe(findTabPaneId(state, "main"));
  expect(Object.keys(state.editorWindows)).toEqual([]);
});

test("a window whose Tabs all close is released without moving anything to the main window", async () => {
  let state = workspaceWithWindow();
  const mainTabs = state.panes[findTabPaneId(state, "main")!].tabIds;
  await closeEditorWindowTabs("editor-1", {
    read: () => state,
    async closeTab(tabId) { state = releaseSession(state, tabId); },
    returnRemaining(windowId) { state = reduce(state, { type: "editor-window/return", windowId }); },
  });
  expect(state.panes[findTabPaneId(state, "main")!].tabIds).toEqual(mainTabs);
  expect(Object.keys(state.editorWindows)).toEqual([]);
  for (const id of ["a", "b", "c"]) expect(state.tabs[id]).toBeUndefined();
});

test("an unknown or already released window asks nothing to close", async () => {
  const state = workspaceWithWindow();
  const asked: string[] = [];
  const returned: string[] = [];
  await closeEditorWindowTabs("editor-9", {
    read: () => state,
    async closeTab(tabId) { asked.push(tabId); },
    returnRemaining(windowId) { returned.push(windowId); },
  });
  expect(asked).toEqual([]);
  expect(returned).toEqual(["editor-9"]);
  expect(reduce(state, { type: "editor-window/return", windowId: "editor-9" })).toBe(state);
});

test("closing an Editor Window by hand sends a running Run's Tab back without asking or canceling", async () => {
  let state = reduce(createInspectorWorkspaceState(), { type: "session/opened", placement: "current", session: {
    overview: { ...mockOverview, sessionId: "source" }, openedAt: mockOverview.modifiedAt, queryDraft: "SELECT 1",
  } });
  state = completeRun(state, "source", { ...mockQueryRun, runId: "ended" }, { attemptId: "attempt-ended" });
  state = acceptRun(submitRun(state, "source", { attemptId: "attempt-running" }), "source", {
    attemptId: "attempt-running", runId: "running",
  });
  const ended = runTabOf(state, "ended")!;
  const running = runTabOf(state, "running")!;
  state = reduce(state, { type: "editor-window/detach", tabId: ended.id, windowId: "editor-1" });
  state = reduce(state, { type: "editor-window/move-tab", tabId: running.id, windowId: "editor-1" });
  const h = driveWorkspaceSources(state);
  await closeEditorWindowTabs("editor-1", {
    read: h.state,
    closeTab: h.actions.closeTab,
    returnRemaining: (windowId) => { h.dispatch({ type: "editor-window/return", windowId }); },
  });
  const after = h.state();
  // The ended Run's Tab closed with its window; its record stays.
  expect(after.tabs[ended.id]).toBeUndefined();
  expect(after.sessions.source?.runs.find((record) => record.runId === "ended")?.tabId).toBeNull();
  // The running one came back to the main window, still running.
  expect(findTabPaneId(after, running.id)).not.toBeNull();
  expect(editorWindowTabIds(after, "editor-1")).toEqual([]);
  expect(runTabOf(after, "running")?.execution.state).toBe("queued");
  expect(runTabOf(after, "running")?.execution.cancelRequested).toBeFalsy();
  expect(after.sessions.source?.inFlight?.runId).toBe("running");
});

test("closing an Editor Window closes its ended pinned Run and returns a pending pinned one with its pin", async () => {
  let state = reduce(createInspectorWorkspaceState(), { type: "session/opened", placement: "current", session: {
    overview: { ...mockOverview, sessionId: "source" }, openedAt: mockOverview.modifiedAt, queryDraft: "SELECT 1",
  } });
  state = completeRun(state, "source", { ...mockQueryRun, runId: "ended" }, { attemptId: "attempt-ended" });
  state = acceptRun(submitRun(state, "source", { attemptId: "attempt-running" }), "source", {
    attemptId: "attempt-running", runId: "running",
  });
  const ended = runTabOf(state, "ended")!;
  const running = runTabOf(state, "running")!;
  for (const tab of [ended, running]) state = reduce(state, { type: "tab/set-run-pinned", tabId: tab.id, pinned: true });
  state = reduce(state, { type: "editor-window/detach", tabId: ended.id, windowId: "editor-1" });
  state = reduce(state, { type: "editor-window/move-tab", tabId: running.id, windowId: "editor-1" });
  // The pins travelled with the Tabs into the window (#657 D4).
  expect(runTabOf(state, "ended")?.pinned).toBe(true);
  expect(runTabOf(state, "running")?.pinned).toBe(true);
  const h = driveWorkspaceSources(state);
  await closeEditorWindowTabs("editor-1", {
    read: h.state,
    closeTab: h.actions.closeTab,
    returnRemaining: (windowId) => { h.dispatch({ type: "editor-window/return", windowId }); },
  });
  const after = h.state();
  // A pin keeps a Tab out of batches only: closing its window is its own Close.
  expect(after.tabs[ended.id]).toBeUndefined();
  expect(after.sessions.source?.runs.find((record) => record.runId === "ended")?.tabId).toBeNull();
  // The pending one came back to the main window beside its file, still pinned and running.
  expect(editorWindowTabIds(after, "editor-1")).toEqual([]);
  expect(findTabPaneId(after, running.id)).toBe(findTabPaneId(after, "source"));
  expect(runTabOf(after, "running")).toMatchObject({ pinned: true, execution: { state: "queued" } });
  expect(after.sessions.source?.inFlight?.runId).toBe("running");
  expect(projectSessionState(after, running.id)?.tab).toMatchObject({ kind: "run", pinned: true });
});
