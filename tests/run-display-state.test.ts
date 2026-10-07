import { expect, test } from "bun:test";
import { createInspectorWorkspaceState, inspectorWorkspaceReducer as reduce } from "../src/workbench/workspaceReducer";
import { projectEditorWindowState } from "../src/workbench/editorWindowState";
import { projectInspectionTab, projectWorkspacePaneBindings } from "../src/workbench/workspaceSelectors";
import { workbenchTabTitle } from "../src/components/workbench/workbenchTabPresentation";
import { interpolate, messages, type MessageKey } from "../src/i18n";
import { mockOverview } from "./documentFixtures";
import { mockQueryRun } from "./tabularFixtures";
import { noopSessionActions } from "./sessionFixtures";

const t = (key: MessageKey, values?: Record<string, string | number>) => interpolate(messages[key], values);

function publish(
  state: ReturnType<typeof createInspectorWorkspaceState>,
  id: string,
  sql: string,
  source = "source",
) {
  return reduce(
    reduce(state, { type: "run/started", sessionId: source, tabId: source }),
    { type: "run/succeeded", sessionId: source, tabId: source, query: { ...mockQueryRun, runId: id, sql } },
  );
}

test("Run ordinals are Workspace-wide, stable and never reused after closing", () => {
  let state = createInspectorWorkspaceState({ ...mockOverview, sessionId: "source" });
  state = reduce(state, {
    type: "session/opened",
    placement: "current",
    session: { overview: { ...mockOverview, sessionId: "peer" }, openedAt: mockOverview.modifiedAt },
  });
  state = publish(state, "opaque-one", "SELECT COUNT(*) FROM data");
  const first = Object.values(state.tabs).find((tab) => tab.kind === "run")!;
  expect(first.kind === "run" && first.run.displayOrdinal).toBe(1);
  state = publish(state, "opaque-two", "SELECT 2", "peer");
  expect(state.sessions.peer.latestRun?.displayOrdinal).toBe(2);
  expect(state.tabs[first.id]).toBe(first);
  state = reduce(state, { type: "tab/close", tabId: first.id });
  state = publish(state, "opaque-three", "SELECT 3");
  expect(state.sessions.source.latestRun?.displayOrdinal).toBe(3);
  expect(state.nextRunOrdinal).toBe(4);
});

test("Run tab projection uses an ordinal and collapsed SQL rather than the handle", () => {
  const state = publish(
    createInspectorWorkspaceState({ ...mockOverview, sessionId: "source" }),
    "job-handle-secret-detail",
    " SELECT\n  COUNT(*)   FROM data ",
  );
  const tab = Object.values(state.tabs).find((tab) => tab.kind === "run")!;
  expect(workbenchTabTitle(projectInspectionTab(tab, state.sessions.source), t)).toBe("Run 1 · SELECT COUNT(*) FROM data");
  expect(state.sessions.source.latestRun?.sql).toBe(" SELECT\n  COUNT(*)   FROM data ");
});

test("unadmitted attempts do not consume an ordinal or mutate the native result", () => {
  const empty = createInspectorWorkspaceState({ ...mockOverview, sessionId: "source" });
  expect(reduce(empty, {
    type: "run/succeeded", sessionId: "source", tabId: "source", query: mockQueryRun,
  })).toBe(empty);
  const state = publish(empty, "opaque", "SELECT 1");
  expect(mockQueryRun).not.toHaveProperty("displayOrdinal");
  expect(state.sessions.source.latestRun?.table).toBe(mockQueryRun.table);
  const duplicate = reduce(state, {
    type: "run/succeeded", sessionId: "source", tabId: "source", query: mockQueryRun,
  });
  expect(duplicate).toBe(state);
  expect(duplicate.nextRunOrdinal).toBe(2);
});

test("Editor Windows project the owner's Run name and keep it when returned", () => {
  let state = publish(createInspectorWorkspaceState({ ...mockOverview, sessionId: "source" }), "opaque", "SELECT 7");
  const run = Object.values(state.tabs).find((tab) => tab.kind === "run")!;
  const binding = projectInspectionTab(run, state.sessions.source);
  state = reduce(state, { type: "editor-window/detach", tabId: run.id, windowId: "editor" });
  const windowState = projectEditorWindowState(state, "editor");
  const tabs = projectWorkspacePaneBindings(windowState, () => noopSessionActions()).flatMap((pane) => pane.tabs);
  expect(tabs.map((tab) => workbenchTabTitle(tab, t))).toEqual(["Run 1 · SELECT 7"]);
  expect(state.tabs[run.id]).toBe(run);
  state = reduce(state, { type: "editor-window/return", windowId: "editor" });
  const returned = state.tabs[run.id];
  if (returned.kind !== "run") throw Error("Missing returned Run");
  expect(projectInspectionTab(returned, state.sessions.source)).toEqual(binding);
  expect(state.nextRunOrdinal).toBe(2);
});
