import { expect, test } from "bun:test";
import { mockOverview, mockQueryResult } from "../src/mockData";
import { createInspectorWorkspaceState, inspectorWorkspaceReducer as reduce } from "../src/workbench/workspaceReducer";
import { findTabPaneId, sessionTabReferenceCount, findWorkspaceActivationSession } from "../src/workbench/workspaceSelectors";
import { projectEditorWindowState, workspacePaneIds } from "../src/workbench/editorWindowState";
import { getLeafPaneIds } from "../src/workbench/layoutTree";

function initial() {
  const state = reduce(createInspectorWorkspaceState(), { type: "session/opened", placement: "current", session: {
    overview: { ...mockOverview, sessionId: "file" }, openedAt: mockOverview.modifiedAt,
    queryDraft: "SELECT count(*) FROM data", latestRun: mockQueryResult,
  } });
  return reduce(reduce(state, { type: "run/started", sessionId: "file", tabId: "file" }), {
    type: "run/succeeded", sessionId: "file", tabId: "file", query: mockQueryResult,
  });
}

test("detaching the last File Tab retains the exact Session and Tab and keeps a main group", () => {
  const before = initial();
  const state = reduce(before, { type: "editor-window/detach", tabId: "file", windowId: "editor-1" });
  expect(state.tabs.file).toBe(before.tabs.file);
  expect(state.sessions).toBe(before.sessions);
  expect(state.panes[findTabPaneId(state, "file")!].tabIds).toEqual(["file"]);
  expect(projectEditorWindowState(state, null).activePaneId).toBe("pane-1");
  expect(projectEditorWindowState(state, "editor-1").activePaneId).toBe("pane-2");
  expect(findWorkspaceActivationSession(state, ["file"], mockOverview.sourceRevision, "pane-1")?.paneId).toBe("pane-2");
});

test("a running query lands its immutable Run in the moved File Tab's window", () => {
  let state = reduce(initial(), { type: "run/started", sessionId: "file", tabId: "file", execution: {
    sql: "SELECT * FROM data", startedAtMillis: 1000,
  } });
  const held = state.tabs.file;
  state = reduce(state, { type: "editor-window/detach", tabId: "file", windowId: "editor-1" });
  expect(state.tabs.file).toBe(held);
  state = reduce(state, { type: "run/succeeded", sessionId: "file", tabId: "file", query: mockQueryResult });
  const run = Object.values(state.tabs).filter((tab) => tab.kind === "run").at(-1)!;
  expect(findTabPaneId(state, run.id)).toBe(findTabPaneId(state, "file"));
  expect(sessionTabReferenceCount(state, "file")).toBeGreaterThan(1);
  const session = state.sessions.file;
  state = reduce(state, { type: "editor-window/return", windowId: "editor-1" });
  expect(state.tabs[run.id]).toBe(run);
  expect(state.sessions.file).toBe(session);
  expect(findTabPaneId(state, run.id)).toBe("pane-1");
});

test("splitting inside an editor window leaves the main layout intact and returns every Tab once", () => {
  let state = initial();
  const mainLayout = state.layout;
  const run = Object.values(state.tabs).find((tab) => tab.kind === "run")!;
  state = reduce(state, { type: "editor-window/detach", tabId: "file", windowId: "editor-1" });
  state = reduce(state, { type: "tab/move", tabId: run.id, targetPaneId: "pane-2" });
  state = reduce(state, { type: "tab/split", tabId: run.id, targetPaneId: "pane-2", direction: "down" });
  expect(state.layout).toEqual(mainLayout);
  expect(getLeafPaneIds(state.editorWindows["editor-1"].layout)).toHaveLength(2);
  state = reduce(state, { type: "editor-window/return", windowId: "editor-1" });
  expect(new Set(state.panes["pane-1"].tabIds).size).toBe(2);
  expect(workspacePaneIds(state)).toEqual(["pane-1"]);
  expect(Object.keys(state.editorWindows)).toHaveLength(0);
  expect(reduce(state, { type: "editor-window/return", windowId: "editor-1" })).toBe(state);
});

test("moving between editor windows contracts only empty split groups and keeps one Session", () => {
  let state = initial();
  const run = Object.values(state.tabs).find((tab) => tab.kind === "run")!;
  state = reduce(state, { type: "editor-window/detach", tabId: "file", windowId: "editor-1" });
  state = reduce(state, { type: "editor-window/detach", tabId: run.id, windowId: "editor-2" });
  state = reduce(state, { type: "tab/move", tabId: "file", targetPaneId: "pane-3" });
  state = reduce(state, { type: "editor-window/return", windowId: "editor-1" });
  expect(state.panes["pane-3"].tabIds).toEqual([run.id, "file"]);
  expect(Object.keys(state.sessions)).toEqual(["file"]);
  expect(state.editorWindows["editor-2"]).toBeDefined();
});

test("stale Tabs and duplicate window identities cannot move state", () => {
  const state = initial();
  expect(reduce(state, { type: "editor-window/detach", tabId: "missing", windowId: "editor-1" })).toBe(state);
  const detached = reduce(state, { type: "editor-window/detach", tabId: "file", windowId: "editor-1" });
  expect(reduce(detached, { type: "editor-window/detach", tabId: "file", windowId: "editor-1" })).toBe(detached);
});

test("Open publication replaces the pending Tab inside its detached window", () => {
  let state = reduce(createInspectorWorkspaceState(), { type: "workspace/open-started", openRequestId: "read-1" });
  state = reduce(state, { type: "editor-window/detach", tabId: "opening-read-1", windowId: "editor-1" });
  const attempts = state.openAttempts;
  expect(findTabPaneId(state, "opening-read-1")).toBe("pane-2");
  state = reduce(state, { type: "session/opened", openRequestId: "read-1", placement: "current", session: {
    overview: { ...mockOverview, sessionId: "opened" }, openedAt: mockOverview.modifiedAt,
  } });
  expect(attempts["read-1"]).toBeDefined();
  expect(state.openAttempts["read-1"]).toBeUndefined();
  expect(state.tabs["opening-read-1"]).toBeUndefined();
  expect(state.panes["pane-2"].tabIds).toEqual(["opened"]);
  expect(state.panes["pane-1"].tabIds).toEqual([]);
});
