import { expect, spyOn, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { I18nProvider } from "../src/i18n";
import { inspectorApi } from "../src/api";
import { mockOverview, mockQueryResult } from "../src/mockData";
import { mockIcebergOverview } from "../src/api/icebergBrowserFixtures";
import { mockDeltaOverview } from "../src/api/deltaBrowserFixtures";
import { mockHudiOverview } from "../src/api/hudiBrowserFixtures";
import { useWorkspaceSources } from "../src/workbench/useWorkspaceSources";
import { executeSessionQuery, SELECT_ALL_SQL } from "../src/workbench/queryExecution";
import { reduceWorkspaceAction, type WorkspaceDispatch } from "../src/workbench/useWorkspaceReducer";
import { createInspectorWorkspaceState, inspectorWorkspaceReducer as reduce } from "../src/workbench/workspaceReducer";
import type { InspectorWorkspaceState } from "../src/workbench/workspaceState";
import type { InspectionRoute, WorkspaceActivation } from "../src/types";
import {
  FormatFrontendProvider,
  createReducedFormatFrontendsForTest,
  createCompleteFormatFrontendsForTest,
  createFixedFormatCapabilityStore,
} from "../src/formats/frontend";

const completeFormatFrontends = createCompleteFormatFrontendsForTest();

function opened(state: InspectorWorkspaceState, id: string) {
  return reduce(state, { type: "session/opened", placement: "current", session: {
    overview: { ...mockOverview, sessionId: id }, openedAt: mockOverview.modifiedAt,
    queryDraft: `SELECT count(*) FROM data -- ${id}`,
  } });
}
function harness(initial = opened(createInspectorWorkspaceState(), "source"), initializeSession = async (_id: string, _route: InspectionRoute) => {}) {
  const workspaceRef = { current: initial };
  const dispatch: WorkspaceDispatch = action => {
    const result = reduceWorkspaceAction(workspaceRef.current, action);
    if (result.accepted) workspaceRef.current = result.state;
    return result.accepted;
  };
  let actions!: ReturnType<typeof useWorkspaceSources>;
  function Probe() { actions = useWorkspaceSources({ workspaceRef, dispatch, initializeSession }); return null; }
  renderToStaticMarkup(
    <I18nProvider>
      <FormatFrontendProvider store={createFixedFormatCapabilityStore(completeFormatFrontends)}>
        <Probe />
      </FormatFrontendProvider>
    </I18nProvider>,
  );
  return { workspaceRef, dispatch, actions, state: () => workspaceRef.current };
}
const options = { mode: "focusOrOpen", targetPaneId: "pane-1", query: "selectAll" } as const;
const existing: WorkspaceActivation = { kind: "existing", sessionIds: ["source"], sourceRevision: mockOverview.sourceRevision };
const runs = (state: InspectorWorkspaceState) => Object.values(state.tabs).filter(tab => tab.kind === "run");
function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>(r => { resolve = r; });
  return { promise, resolve };
}

test("queries the exact resolved file after an active-Tab change, retaining drafts and older Runs", async () => {
  let state = opened(createInspectorWorkspaceState(), "source");
  state = reduce(state, { type: "run/started", sessionId: "source", tabId: "source" });
  state = reduce(state, { type: "run/succeeded", sessionId: "source", tabId: "source", query: mockQueryResult });
  state = opened(state, "other");
  const olderRun = runs(state)[0];
  const h = harness(state);
  const gate = deferred<WorkspaceActivation>();
  const activate = spyOn(inspectorApi, "activateWorkspaceEntry").mockImplementation(() => gate.promise);
  const query = spyOn(inspectorApi, "runQuery").mockImplementation(async (_id, sql) => ({ ...mockQueryResult, runId: "new-run", sql }));
  try {
    const pending = h.actions.activateWorkspaceEntry("root", "exact-entry", options);
    h.dispatch({ type: "tab/activate", paneId: "pane-1", tabId: "other" });
    gate.resolve(existing);
    await pending;
    expect(query.mock.calls).toHaveLength(1);
    expect(query.mock.calls[0]!.slice(0, 5)).toEqual(["source", SELECT_ALL_SQL, undefined, undefined, undefined]);
    expect(query.mock.calls[0]![5]).toMatchObject({ attemptId: expect.any(String), onProgress: expect.any(Function) });
    expect(runs(h.state())).toHaveLength(2);
    expect(h.state().tabs[olderRun.id]).toBe(olderRun);
    const active = h.state().tabs[h.state().panes[h.state().activePaneId].activeTabId!];
    expect(active.kind).toBe("run");
    if (active.kind === "run") expect(active.run.sql).toBe("SELECT * FROM data");
    expect(h.state().sessions.source.queryDraft).toBe("SELECT count(*) FROM data -- source");
    expect(Object.keys(h.state().openAttempts)).toEqual([]);
  } finally { activate.mockRestore(); query.mockRestore(); }
});

test("opens and initializes an unopened file before running SELECT all", async () => {
  let initialized = false;
  const h = harness(createInspectorWorkspaceState(), async () => { initialized = true; });
  const activate = spyOn(inspectorApi, "activateWorkspaceEntry").mockResolvedValue({ kind: "opened", overview: { ...mockOverview, sessionId: "fresh" } });
  const query = spyOn(inspectorApi, "runQuery").mockImplementation(async (id, sql) => {
    expect(initialized).toBe(true);
    expect(id).toBe("fresh");
    return { ...mockQueryResult, runId: "fresh-run", sql };
  });
  try {
    await h.actions.activateWorkspaceEntry("root", "unopened-entry", options);
    expect(query).toHaveBeenCalledTimes(1);
    expect(runs(h.state())).toHaveLength(1);
    expect(h.state().sessions.fresh.queryDraft).toBe(SELECT_ALL_SQL);
    expect(runs(h.state())[0].run.sql).toBe(SELECT_ALL_SQL);
  } finally { activate.mockRestore(); query.mockRestore(); }
});

test("failed Open retains the query intent for Retry and creates no Run until Open succeeds", async () => {
  const h = harness(createInspectorWorkspaceState());
  const activate = spyOn(inspectorApi, "activateWorkspaceEntry").mockRejectedValueOnce(Error("read failed"))
    .mockResolvedValue({ kind: "opened", overview: { ...mockOverview, sessionId: "retried" } });
  const query = spyOn(inspectorApi, "runQuery").mockImplementation(async (_id, sql) => ({ ...mockQueryResult, sql }));
  try {
    await h.actions.activateWorkspaceEntry("root", "retry-entry", options);
    const failed = Object.values(h.state().tabs).find(tab => tab.kind === "opening");
    expect(failed?.kind).toBe("opening");
    if (failed?.kind !== "opening") throw Error("Missing failed Open");
    expect(failed.target.replay).toMatchObject({ kind: "workspaceEntry", query: "selectAll" });
    expect(query).not.toHaveBeenCalled();
    await h.actions.retryFailedOpen(failed.id);
    expect(query).toHaveBeenCalledTimes(1);
    expect(runs(h.state())).toHaveLength(1);
  } finally { activate.mockRestore(); query.mockRestore(); }
});

test("closing an Opening Tab prevents the follow-up query and releases an unattached Session", async () => {
  const h = harness(createInspectorWorkspaceState());
  const gate = deferred<WorkspaceActivation>();
  const activate = spyOn(inspectorApi, "activateWorkspaceEntry").mockImplementation(() => gate.promise);
  const query = spyOn(inspectorApi, "runQuery");
  const close = spyOn(inspectorApi, "closeInspectionSession").mockResolvedValue(true);
  try {
    const pending = h.actions.activateWorkspaceEntry("root", "cancel-entry", options);
    const openRequestId = Object.keys(h.state().openAttempts)[0];
    h.dispatch({ type: "workspace/open-cancel-requested", openRequestId, close: true });
    gate.resolve({ kind: "opened", overview: { ...mockOverview, sessionId: "discarded" } });
    await pending;
    expect(query).not.toHaveBeenCalled();
    expect(close).toHaveBeenCalledWith("discarded");
    expect(runs(h.state())).toHaveLength(0);
  } finally { activate.mockRestore(); query.mockRestore(); close.mockRestore(); }
});

test("query failure keeps prior results and reports a Query error without publishing a Run", async () => {
  let state = opened(createInspectorWorkspaceState(), "source");
  state = reduce(state, { type: "run/started", sessionId: "source", tabId: "source" });
  state = reduce(state, { type: "run/succeeded", sessionId: "source", tabId: "source", query: mockQueryResult });
  const olderRun = runs(state)[0];
  const h = harness(state);
  const activate = spyOn(inspectorApi, "activateWorkspaceEntry").mockResolvedValue(existing);
  const query = spyOn(inspectorApi, "runQuery").mockRejectedValue(Error("source revision changed"));
  try {
    await h.actions.activateWorkspaceEntry("root", "entry", options);
    expect(runs(h.state())).toHaveLength(1);
    expect(h.state().tabs[olderRun.id]).toBe(olderRun);
    expect(h.state().sessions.source.latestRun).toBe(mockQueryResult);
    expect(h.state().sessions.source.error).toBe("source revision changed");
    expect(h.state().sessions.source.errorCategory).toBe("query");
    expect(h.state().runningSessionIds).toEqual([]);
    expect(Object.keys(h.state().openAttempts)).toEqual([]);
  } finally { activate.mockRestore(); query.mockRestore(); }
});

test("a source retained only by a Run receives a fresh File owner before the quick query", async () => {
  let state = opened(createInspectorWorkspaceState(), "source");
  state = reduce(state, { type: "run/started", sessionId: "source", tabId: "source" });
  state = reduce(state, { type: "run/succeeded", sessionId: "source", tabId: "source", query: mockQueryResult });
  const h = harness(state);
  await h.actions.closeTab("source");
  expect(h.state().tabs.source).toBeUndefined();
  const activate = spyOn(inspectorApi, "activateWorkspaceEntry").mockResolvedValueOnce(existing)
    .mockResolvedValue({ kind: "opened", overview: { ...mockOverview, sessionId: "fresh-owner" } });
  const query = spyOn(inspectorApi, "runQuery").mockImplementation(async (_id, sql) => ({ ...mockQueryResult, runId: "fresh-owner-run", sql }));
  try {
    await h.actions.activateWorkspaceEntry("root", "entry", options);
    expect(activate.mock.calls.map(call => call[2])).toEqual(["focusOrOpen", "fresh"]);
    expect(query.mock.calls[0][0]).toBe("fresh-owner");
    expect(runs(h.state())).toHaveLength(2);
    expect(h.state().sessions.source.latestRun).toBe(mockQueryResult);
    expect(Object.keys(h.state().openAttempts)).toEqual([]);
  } finally { activate.mockRestore(); query.mockRestore(); }
});

test("quick query keeps each table format's unavailable-provider gate", async () => {
  const delta = mockDeltaOverview();
  const hudi = mockHudiOverview();
  const overviews = [mockIcebergOverview(), {
    ...hudi,
    boundInstant: { ...hudi.boundInstant, tableVersion: "8" },
    tableContract: { ...hudi.tableContract, tableVersion: "8", tableType: "MERGE_ON_READ" as const },
    query: { status: "disabled" as const, code: "hudiMorV8Unsupported" as const, reason: "Hudi MOR v8 is unavailable" },
  }, {
    ...delta, capabilities: { ...delta.capabilities, query: "unsupported" as const },
  }];
  const query = spyOn(inspectorApi, "runQuery");
  try {
    for (const overview of overviews) {
      const state = reduce(createInspectorWorkspaceState(), { type: "session/opened", placement: "current", session: {
        overview, openedAt: overview.modifiedAt,
      } });
      const h = harness(state);
      expect(await executeSessionQuery(h.workspaceRef, h.dispatch, overview.sessionId, overview.sessionId, SELECT_ALL_SQL, completeFormatFrontends)).toBe("unavailable");
      expect(runs(h.state())).toHaveLength(0);
    }
    expect(query).not.toHaveBeenCalled();
  } finally { query.mockRestore(); }
});

test("an unselected format Query never enters reducer or native execution", async () => {
  const h = harness();
  const formatFunctions = createReducedFormatFrontendsForTest({
    declared: ["parquet.recognize", "parquet.open"],
  });
  const query = spyOn(inspectorApi, "runQuery");
  try {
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
  } finally {
    query.mockRestore();
  }
});

test("a second quick Query for the same Session is refused without running SQL", async () => {
  const h = harness();
  h.dispatch({ type: "run/started", sessionId: "source", tabId: "source" });
  const activate = spyOn(inspectorApi, "activateWorkspaceEntry").mockResolvedValue(existing);
  const query = spyOn(inspectorApi, "runQuery");
  try {
    await h.actions.activateWorkspaceEntry("root", "entry", options);
    expect(activate).toHaveBeenCalledTimes(1);
    expect(query).not.toHaveBeenCalled();
    expect(h.state().error).toContain("another query or source operation");
    expect(await executeSessionQuery(h.workspaceRef, h.dispatch, "source", "source", SELECT_ALL_SQL, completeFormatFrontends)).toBe("busy");
    expect(await executeSessionQuery(h.workspaceRef, h.dispatch, "source", "missing", SELECT_ALL_SQL, completeFormatFrontends)).toBe("closed");
  } finally { activate.mockRestore(); query.mockRestore(); }
});
