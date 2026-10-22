import { expect, test } from "bun:test";
import { mockOverview } from "./documentFixtures";
import { mockQueryRun } from "./tabularFixtures";
import { completeRun } from "./runFixtures";
import { presentQueryTab } from "../src/workbench/queryPresentation";
import { createInspectorWorkspaceState, inspectorWorkspaceReducer as reduce } from "../src/workbench/workspaceReducer";

function detached() {
  const completed = completeRun(createInspectorWorkspaceState(mockOverview, undefined, [], "2026-10-22T00:00:00.000Z"), mockOverview.sessionId, mockQueryRun);
  const run = Object.values(completed.tabs).find((tab) => tab.kind === "run")!;
  const state = reduce(completed, { type: "editor-window/detach", tabId: run.id, windowId: "editor-1" });
  return { state, runId: run.id };
}

test("Go to Run presents the detached Run's own Window", async () => {
  const { state, runId } = detached();
  const focused: Array<string | null> = [];
  await presentQueryTab(runId, undefined, {
    read: () => state,
    async focusWindow(id, current) { expect(current()).toBe(true); focused.push(id); return true; },
    focusSqlEditor() { throw new Error("A Run has no SQL editor"); },
    failed() { throw new Error("The Window is available"); },
  });
  expect(focused).toEqual(["editor-1"]);
});

test("Edit SQL focuses CodeMirror in the editor's own realm after presenting its Window", async () => {
  const { state: initial, runId } = detached();
  const moved = reduce(initial, { type: "editor-window/detach", tabId: mockOverview.sessionId, windowId: "editor-2" });
  const state = reduce(moved, { type: "session/editor-requested", sourceTabId: runId });
  const calls: string[] = [];
  await presentQueryTab(mockOverview.sessionId, mockOverview.sessionId, {
    read: () => state,
    async focusWindow(id, current) { expect(current()).toBe(true); calls.push(`window:${id ?? "main"}`); return true; },
    focusSqlEditor(id, documentId) { calls.push(`editor:${id ?? "main"}:${documentId}`); },
    failed() { throw new Error("The Window is available"); },
  });
  expect(calls).toEqual(["window:editor-2", `editor:editor-2:${mockOverview.sessionId}`]);
});

test("a delayed Window focus does not move the cursor after the reader chooses another Tab", async () => {
  const { state: initial, runId } = detached();
  let state = reduce(initial, { type: "session/editor-requested", sourceTabId: runId });
  let finish!: (focused: boolean) => void;
  let focusedEditor = false;
  let failed = false;
  const pending = presentQueryTab(mockOverview.sessionId, mockOverview.sessionId, {
    read: () => state,
    focusWindow: () => new Promise((resolve) => { finish = resolve; }),
    focusSqlEditor() { focusedEditor = true; },
    failed() { failed = true; },
  });
  state = reduce(state, { type: "tab/activate", paneId: initial.activePaneId, tabId: runId });
  finish(true);
  await pending;
  expect(focusedEditor).toBe(false);
  expect(failed).toBe(false);
});
