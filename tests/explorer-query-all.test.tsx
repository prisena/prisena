import { afterEach, expect, mock, spyOn, test } from "bun:test";
import { inspectorApi } from "../src/api";
import { mockOverview } from "./documentFixtures";
import { executeSessionQuery, SELECT_ALL_SQL } from "../src/workbench/queryExecution";
import { createInspectorWorkspaceState, inspectorWorkspaceReducer as reduce } from "../src/workbench/workspaceReducer";
import type { InspectorWorkspaceState } from "../src/workbench/workspaceState";
import type { WorkspaceActivation } from "../src/types";
import { createReducedFormatFrontendsForTest } from "../src/formats/frontend";
import { mockQueryRun } from "./tabularFixtures";
import { completeFormatFrontends, driveWorkspaceSources as harness } from "./workspaceFixtures";
import { completeRun, submitRun } from "./runFixtures";

function opened(state: InspectorWorkspaceState, id: string) {
  return reduce(state, { type: "session/opened", placement: "current", session: {
    overview: { ...mockOverview, sessionId: id }, openedAt: mockOverview.modifiedAt,
    queryDraft: `SELECT count(*) FROM data -- ${id}`,
  } });
}
/** The source Session with one delivered Run. */
function withRun(state: InspectorWorkspaceState) {
  return completeRun(state, "source", mockQueryRun);
}
const options = { mode: "focusOrOpen", targetPaneId: "pane-1", query: "selectAll" } as const;
const existing: WorkspaceActivation = { kind: "existing", sessionIds: ["source"], sourceRevision: mockOverview.sourceRevision };
const runs = (state: InspectorWorkspaceState) => Object.values(state.tabs).filter(tab => tab.kind === "run");
function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>(r => { resolve = r; });
  return { promise, resolve };
}
afterEach(() => { mock.restore(); });

test("queries the exact resolved file after an active-Tab change without stealing the newer selection", async () => {
  const state = opened(withRun(opened(createInspectorWorkspaceState(), "source")), "other");
  const olderRun = runs(state)[0];
  const h = harness(state);
  const gate = deferred<WorkspaceActivation>();
  spyOn(inspectorApi, "activateWorkspaceEntry").mockImplementation(() => gate.promise);
  const query = spyOn(inspectorApi, "runQuery").mockImplementation(async (_id, input) => ({ ...mockQueryRun, runId: "new-run", sql: input.sql }));
  const pending = h.actions.activateWorkspaceEntry("root", "exact-entry", options);
  h.dispatch({ type: "tab/activate", paneId: "pane-1", tabId: "other" });
  gate.resolve(existing);
  await pending;
  expect(query.mock.calls).toHaveLength(1);
  expect(query.mock.calls[0]!.slice(0, 2)).toEqual(["source",
    { sql: SELECT_ALL_SQL, captureProfile: { runtimeMetrics: "collect" } }]);
  expect(query.mock.calls[0]![2]).toMatchObject({ attemptId: expect.any(String), onProgress: expect.any(Function) });
  expect(runs(h.state())).toHaveLength(2);
  expect(h.state().tabs[olderRun.id]).toBe(olderRun);
  const active = h.state().tabs[h.state().panes[h.state().activePaneId].activeTabId!];
  expect(active.id).toBe("other");
  expect(active.kind).toBe("file");
  expect(runs(h.state()).find(tab => tab.execution.runId === "new-run")?.run?.sql).toBe(SELECT_ALL_SQL);
  // Query Current File goes through the editor: its draft is the SQL it ran.
  expect(h.state().sessions.source.queryDraft).toBe(SELECT_ALL_SQL);
  expect(Object.keys(h.state().openAttempts)).toEqual([]);
});

test("opens and initializes an unopened file before running SELECT all", async () => {
  let initialized = false;
  const h = harness(createInspectorWorkspaceState(), async () => { initialized = true; });
  spyOn(inspectorApi, "activateWorkspaceEntry").mockResolvedValue({ kind: "opened", overview: { ...mockOverview, sessionId: "fresh" } });
  const query = spyOn(inspectorApi, "runQuery").mockImplementation(async (id, input) => {
    expect(initialized).toBe(true);
    expect(id).toBe("fresh");
    return { ...mockQueryRun, runId: "fresh-run", sql: input.sql };
  });
  await h.actions.activateWorkspaceEntry("root", "unopened-entry", options);
  expect(query).toHaveBeenCalledTimes(1);
  expect(runs(h.state())).toHaveLength(1);
  expect(h.state().sessions.fresh.queryDraft).toBe(SELECT_ALL_SQL);
  expect(runs(h.state())[0].run?.sql).toBe(SELECT_ALL_SQL);
});

test("failed Open retains the query intent for Retry and creates no Run until Open succeeds", async () => {
  const h = harness(createInspectorWorkspaceState());
  spyOn(inspectorApi, "activateWorkspaceEntry").mockRejectedValueOnce(Error("read failed"))
    .mockResolvedValue({ kind: "opened", overview: { ...mockOverview, sessionId: "retried" } });
  const query = spyOn(inspectorApi, "runQuery").mockImplementation(async (_id, input) => ({ ...mockQueryRun, sql: input.sql }));
  await h.actions.activateWorkspaceEntry("root", "retry-entry", options);
  const failed = Object.values(h.state().tabs).find(tab => tab.kind === "opening");
  expect(failed?.kind).toBe("opening");
  if (failed?.kind !== "opening") throw Error("Missing failed Open");
  expect(failed.target.replay).toMatchObject({ kind: "workspaceEntry", query: "selectAll" });
  expect(query).not.toHaveBeenCalled();
  await h.actions.retryFailedOpen(failed.id);
  expect(query).toHaveBeenCalledTimes(1);
  expect(runs(h.state())).toHaveLength(1);
});

test("closing an Opening Tab prevents the follow-up query and releases an unattached Session", async () => {
  const h = harness(createInspectorWorkspaceState());
  const gate = deferred<WorkspaceActivation>();
  spyOn(inspectorApi, "activateWorkspaceEntry").mockImplementation(() => gate.promise);
  const query = spyOn(inspectorApi, "runQuery");
  const close = spyOn(inspectorApi, "closeInspectionSession").mockResolvedValue(true);
  const pending = h.actions.activateWorkspaceEntry("root", "cancel-entry", options);
  const openRequestId = Object.keys(h.state().openAttempts)[0];
  h.dispatch({ type: "workspace/open-cancel-requested", openRequestId, close: true });
  gate.resolve({ kind: "opened", overview: { ...mockOverview, sessionId: "discarded" } });
  await pending;
  expect(query).not.toHaveBeenCalled();
  expect(close).toHaveBeenCalledWith("discarded");
  expect(runs(h.state())).toHaveLength(0);
});

test("a refused quick query keeps prior Runs and reports its reason on the editor, not as a Run", async () => {
  const state = withRun(opened(createInspectorWorkspaceState(), "source"));
  const olderRun = runs(state)[0];
  const h = harness(state);
  spyOn(inspectorApi, "activateWorkspaceEntry").mockResolvedValue(existing);
  spyOn(inspectorApi, "runQuery").mockRejectedValue(Error("source revision changed"));
  await h.actions.activateWorkspaceEntry("root", "entry", options);
  expect(runs(h.state())).toHaveLength(1);
  expect(h.state().tabs[olderRun.id]).toBe(olderRun);
  expect(h.state().sessions.source.runs).toHaveLength(1);
  expect(h.state().sessions.source.refusal?.message).toBe("source revision changed");
  expect(h.state().sessions.source.errorCategory).toBeNull();
  expect(h.state().runningSessionIds).toEqual([]);
  expect(Object.keys(h.state().openAttempts)).toEqual([]);
});

test("a source retained only by a Run gets its File Tab back for the quick query", async () => {
  const h = harness(withRun(opened(createInspectorWorkspaceState(), "source")));
  await h.actions.closeTab("source");
  expect(h.state().tabs.source).toBeUndefined();
  const activate = spyOn(inspectorApi, "activateWorkspaceEntry").mockResolvedValue(existing);
  const query = spyOn(inspectorApi, "runQuery").mockImplementation(async (_id, input) => ({ ...mockQueryRun, runId: "same-session-run", sql: input.sql }));
  await h.actions.activateWorkspaceEntry("root", "entry", options);
  // The same Session, not a second one: its File Tab reopens on Query.
  expect(activate.mock.calls.map(call => call[2])).toEqual(["focusOrOpen"]);
  expect(query.mock.calls[0][0]).toBe("source");
  expect(h.state().tabs.source).toMatchObject({ kind: "file", route: { root: "query" } });
  expect(runs(h.state())).toHaveLength(2);
  expect(h.state().sessions.source.runs.map((record) => record.runId)).toEqual([mockQueryRun.runId, "same-session-run"]);
  expect(Object.keys(h.state().openAttempts)).toEqual([]);
});

test("an ordinary Explorer open of a source retained only by a Run reopens its File Tab", async () => {
  const h = harness(withRun(opened(createInspectorWorkspaceState(), "source")));
  await h.actions.closeTab("source");
  spyOn(inspectorApi, "activateWorkspaceEntry").mockResolvedValue(existing);
  await h.actions.activateWorkspaceEntry("root", "entry", { mode: "focusOrOpen", targetPaneId: "pane-1" });
  expect(h.state().tabs.source).toMatchObject({ kind: "file", route: { root: "file" } });
  expect(Object.keys(h.state().sessions)).toEqual(["source"]);
  expect(h.state().panes["pane-1"]?.activeTabId).toBe("source");
});

test("an unselected format Query never enters reducer or native execution", async () => {
  const h = harness(opened(createInspectorWorkspaceState(), "source"));
  const formatFunctions = createReducedFormatFrontendsForTest({
    declared: ["parquet.recognize", "parquet.open"],
  });
  const query = spyOn(inspectorApi, "runQuery");
  expect(await executeSessionQuery(
    h.workspaceRef,
    h.dispatch,
    "source",
    "source",
    SELECT_ALL_SQL,
    formatFunctions,
  )).toBe("unavailable");
  expect(query).not.toHaveBeenCalled();
  expect(runs(h.state())).toHaveLength(0);
  expect(h.state().runningSessionIds).toEqual([]);
  expect(h.state().sessions.source.error).toBeNull();
});

test("a second quick Query for the same Session is refused without running SQL", async () => {
  const h = harness(submitRun(opened(createInspectorWorkspaceState(), "source"), "source"));
  const activate = spyOn(inspectorApi, "activateWorkspaceEntry").mockResolvedValue(existing);
  const query = spyOn(inspectorApi, "runQuery");
  await h.actions.activateWorkspaceEntry("root", "entry", options);
  expect(activate).toHaveBeenCalledTimes(1);
  expect(query).not.toHaveBeenCalled();
  expect(h.state().error).toContain("another query or source operation");
  expect(await executeSessionQuery(h.workspaceRef, h.dispatch, "source", "source", SELECT_ALL_SQL, completeFormatFrontends)).toBe("busy");
  expect(await executeSessionQuery(h.workspaceRef, h.dispatch, "source", "missing", SELECT_ALL_SQL, completeFormatFrontends)).toBe("closed");
});

test("a run-only Session's File Tab comes back without taking focus from where the reader moved, and not at all after a cancel", async () => {
  const base = () => {
    let state = opened(withRun(opened(createInspectorWorkspaceState(), "source")), "other");
    state = reduce(state, { type: "tab/close", tabId: "source" });
    return state;
  };
  const moved = harness(base());
  const gate = deferred<WorkspaceActivation>();
  spyOn(inspectorApi, "activateWorkspaceEntry").mockImplementation(() => gate.promise);
  const pending = moved.actions.activateWorkspaceEntry("root", "entry", { mode: "focusOrOpen", targetPaneId: "pane-1" });
  moved.dispatch({ type: "tab/activate", paneId: "pane-1", tabId: "other" });
  gate.resolve(existing);
  await pending;
  expect(moved.state().tabs.source?.kind).toBe("file");
  expect(moved.state().panes["pane-1"]?.activeTabId).toBe("other");
  expect(Object.keys(moved.state().openAttempts)).toEqual([]);
  mock.restore();

  const canceled = harness(base());
  const gate2 = deferred<WorkspaceActivation>();
  spyOn(inspectorApi, "activateWorkspaceEntry").mockImplementation(() => gate2.promise);
  const pending2 = canceled.actions.activateWorkspaceEntry("root", "entry", { mode: "focusOrOpen", targetPaneId: "pane-1" });
  const openRequestId = Object.keys(canceled.state().openAttempts)[0]!;
  canceled.dispatch({ type: "workspace/open-cancel-requested", openRequestId, close: true });
  gate2.resolve(existing);
  await pending2;
  expect(canceled.state().tabs.source).toBeUndefined();
  expect(Object.values(canceled.state().tabs).some((tab) => tab.kind === "opening")).toBe(false);
});
