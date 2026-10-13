import { describe, expect, test } from "bun:test";
import { mockOverview } from "./documentFixtures";
import { noopSessionActions } from "./sessionFixtures";
import { createInspectorWorkspaceState, inspectorWorkspaceReducer } from "../src/workbench/workspaceReducer";
import { createWorkspacePaneBindingsProjector } from "../src/workbench/workspaceBindings";
import { getActiveSessionState, getTabState, projectWorkspacePanes, sessionTabReferenceCount } from "../src/workbench/workspaceSelectors";
import { generationJob } from "./generationFixtures";

const inspectorActions = noopSessionActions();

function withSession() {
  return inspectorWorkspaceReducer(createInspectorWorkspaceState(), {
    type: "session/opened",
    placement: "current",
    session: { overview: mockOverview, openedAt: "2026-09-04T09:00:00Z" },
  });
}

describe("generation Tabs (ADR-0092)", () => {
  test("opens one Tab per job in the asked-for Pane and reuses it on a second show", () => {
    let state = withSession();
    state = inspectorWorkspaceReducer(state, { type: "generation/tab-opened", snapshot: generationJob("preparing"), paneId: "pane-1" });
    const pane = state.panes["pane-1"];
    expect(pane.tabIds).toEqual([mockOverview.sessionId, "generation-tab-1"]);
    expect(pane.activeTabId).toBe("generation-tab-1");
    expect(getTabState(state, "generation-tab-1")).toMatchObject({ kind: "generation", jobId: "job-1" });
    expect(Object.keys(state.sessions)).toEqual([mockOverview.sessionId]);

    state = inspectorWorkspaceReducer(state, { type: "tab/activate", paneId: "pane-1", tabId: mockOverview.sessionId });
    const again = inspectorWorkspaceReducer(state, { type: "generation/tab-opened", snapshot: generationJob("generating"), paneId: "pane-1" });
    expect(again.panes["pane-1"].tabIds).toHaveLength(2);
    expect(again.panes["pane-1"].activeTabId).toBe("generation-tab-1");
    expect(getTabState(again, "generation-tab-1")).toMatchObject({ snapshot: { phase: "generating" } });
  });

  test("follows the live job only while it runs and never rewrites an ended batch", () => {
    let state = inspectorWorkspaceReducer(createInspectorWorkspaceState(), { type: "generation/tab-opened", snapshot: generationJob("preparing"), paneId: "pane-1" });
    const other = inspectorWorkspaceReducer(state, { type: "generation/tab-synced", snapshot: generationJob("generating", { jobId: "job-2" }) });
    expect(other).toBe(state);
    state = inspectorWorkspaceReducer(state, { type: "generation/tab-synced", snapshot: generationJob("completed") });
    expect(getTabState(state, "generation-tab-1")).toMatchObject({ snapshot: { phase: "completed", completedOutputs: 2 } });
    const late = inspectorWorkspaceReducer(state, { type: "generation/tab-synced", snapshot: generationJob("generating") });
    expect(late).toBe(state);
    const held = getTabState(state, "generation-tab-1");
    if (held?.kind !== "generation") throw new Error("expected a generation Tab");
    const same = inspectorWorkspaceReducer(state, { type: "generation/tab-synced", snapshot: held.snapshot });
    expect(same).toBe(state);
  });

  test("closes, moves and splits like any Tab while releasing no Session", () => {
    let state = withSession();
    state = inspectorWorkspaceReducer(state, { type: "generation/tab-opened", snapshot: generationJob("generating"), paneId: "pane-1" });
    state = inspectorWorkspaceReducer(state, { type: "tab/split", tabId: "generation-tab-1", targetPaneId: "pane-1", direction: "right" });
    expect(Object.keys(state.panes)).toEqual(["pane-1", "pane-2"]);
    expect(state.panes["pane-2"].tabIds).toEqual(["generation-tab-1"]);
    state = inspectorWorkspaceReducer(state, { type: "tab/move", tabId: "generation-tab-1", targetPaneId: "pane-1", targetIndex: 0 });
    expect(state.panes["pane-1"].tabIds).toEqual(["generation-tab-1", mockOverview.sessionId]);
    expect(Object.keys(state.panes)).toEqual(["pane-1"]);
    const running = { ...state, runningSessionIds: [mockOverview.sessionId] };
    const closed = inspectorWorkspaceReducer(running, { type: "tab/close", tabId: "generation-tab-1" });
    expect(closed.panes["pane-1"].tabIds).toEqual([mockOverview.sessionId]);
    expect(closed.tabs["generation-tab-1"]).toBeUndefined();
    expect(Object.keys(closed.sessions)).toEqual([mockOverview.sessionId]);
    expect(sessionTabReferenceCount(closed, mockOverview.sessionId)).toBe(1);
  });

  test("projects the active generation beside a null Session and keeps unchanged Panes by identity", () => {
    let state = withSession();
    state = inspectorWorkspaceReducer(state, { type: "generation/tab-opened", snapshot: generationJob("generating"), paneId: "pane-1" });
    expect(getActiveSessionState(state)).toBeNull();
    const [pane] = projectWorkspacePanes(state);
    expect(pane.activeSession).toBeNull();
    expect(pane.activeGeneration).toMatchObject({ tabId: "generation-tab-1", kind: "generation", hasError: false, closing: false });
    expect(pane.tabs.map((tab) => tab.kind)).toEqual(["file", "generation"]);

    const project = createWorkspacePaneBindingsProjector(() => inspectorActions);
    const first = project(state);
    expect(project(state)).toBe(first);
    const synced = inspectorWorkspaceReducer(state, { type: "generation/tab-synced", snapshot: generationJob("failed") });
    const second = project(synced);
    expect(second).not.toBe(first);
    expect(second[0].activeGeneration).toMatchObject({ hasError: true, snapshot: { phase: "failed" } });
  });

  test("routes, previews and Session actions leave a generation Tab untouched", () => {
    let state = withSession();
    state = inspectorWorkspaceReducer(state, { type: "generation/tab-opened", snapshot: generationJob("generating"), paneId: "pane-1" });
    const navigated = inspectorWorkspaceReducer(state, { type: "tab/navigate", sourceTabId: "generation-tab-1", route: { root: "query" } });
    expect(navigated).toBe(state);
    const preview = inspectorWorkspaceReducer(state, { type: "document/preview-started",
      sessionId: mockOverview.sessionId, tabId: "generation-tab-1", requestId: "preview-1", pageId: "overview",
      title: "Logical rows of the file", operation: { functionId: "parquet.preview", request: { scope: { kind: "file" } } },
      offset: 0, limit: 50 });
    expect(preview).toBe(state);
  });
});
