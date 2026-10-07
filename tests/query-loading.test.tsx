import { queryFailureFromError } from "../src/workbench/queryFailure";
import { expect, spyOn, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { I18nProvider } from "../src/i18n";
import { mockOverview } from "./documentFixtures";
import { QueryLoadingPage, queryElapsedMillis } from "../src/components/query/QueryLoadingPage";
import { QueryLoadingStatus } from "../src/components/query/QueryLoadingStatus";
import { createInspectorWorkspaceState, inspectorWorkspaceReducer as reduce } from "../src/workbench/workspaceReducer";
import { projectInspectionTab } from "../src/workbench/workspaceSelectors";
import type { InspectionTabBinding } from "../src/types";
import { inspectorApi } from "../src/api";
import { QueryCanceledError } from "../src/api/queryOperation";
import { createCompleteFormatFrontendsForTest } from "../src/formats/frontend";
import { cancelSessionQuery, executeSessionQuery } from "../src/workbench/queryExecution";
import { PARQUET_PROVIDER_ID, twoParquetPluginStore } from "./pluginRunFixtures";
import { mockQueryRun } from "./tabularFixtures";

const progress = { sql: "SELECT * FROM data", startedAtMillis: 1000 };
function initialState() {
  return reduce(createInspectorWorkspaceState(), { type: "session/opened", placement: "current", session: {
    overview: { ...mockOverview, sessionId: "source" }, openedAt: mockOverview.modifiedAt,
    queryDraft: "SELECT count(*) FROM data",
  } });
}
const start = { type: "run/started", sessionId: "source", tabId: "source", execution: progress } as const;
function loadingTab(): Extract<InspectionTabBinding, { kind: "file" }> {
  const state = reduce(initialState(), start);
  const tab = state.tabs.source;
  if (tab.kind !== "file") throw Error("Missing File Tab");
  return projectInspectionTab(tab, state.sessions.source) as Extract<InspectionTabBinding, { kind: "file" }>;
}

test("the loading page leads with status, then the actual SQL, without invented native progress", () => {
  const markup = renderToStaticMarkup(<I18nProvider><QueryLoadingPage tab={loadingTab()} progress={progress} /></I18nProvider>);
  expect(markup).toContain('query-loading-page');
  expect(markup).toContain('aria-busy="true"');
  expect(markup).toContain('role="status"');
  expect(markup.indexOf('aria-label="Statement"')).toBeGreaterThan(0);
  expect(markup.indexOf('aria-label="Query execution status"')).toBeLessThan(markup.indexOf('aria-label="Statement"'));
  expect(markup).toContain(mockOverview.sourceName);
  expect(markup).toContain(mockOverview.sourceRevision);
  expect(markup).toContain('opening-page__activity');
  expect(markup).not.toContain('role="progressbar"');
  expect(markup).not.toContain('Cancel');
  expect(markup).not.toContain('count(*)');
});

test("accepted SQL stays File-Tab-owned across draft edits and Tab moves", () => {
  let state = reduce(initialState(), start);
  const input = state.tabs.source.kind === "file" ? state.tabs.source.queryProgress : undefined;
  expect(input).toEqual(progress);
  expect(input).not.toBe(progress);
  state = reduce(state, { type: "session/set-query-draft", sessionId: "source", sql: "SELECT 123" });
  state = reduce(state, { type: "session/opened", placement: "current", session: {
    overview: { ...mockOverview, sessionId: "other" }, openedAt: mockOverview.modifiedAt,
  } });
  state = reduce(state, { type: "tab/split", tabId: "source", targetPaneId: "pane-1", direction: "right" });
  if (state.tabs.source.kind !== "file" || state.tabs.other.kind !== "file") throw Error("Missing File Tabs");
  expect(state.tabs.source.queryProgress).toBe(input);
  expect(projectInspectionTab(state.tabs.source, state.sessions.source)).toHaveProperty('queryProgress', progress);
  expect(state.tabs.other.queryProgress).toBeUndefined();
  expect(state.sessions.source.queryDraft).toBe("SELECT 123");
});

test("completion removes loading state and creates one immutable Run while failure preserves the older Run", () => {
  const completed = reduce(reduce(initialState(), start), {
    type: "run/succeeded", sessionId: "source", tabId: "source", query: mockQueryRun,
  });
  expect(completed.tabs.source).not.toHaveProperty('queryProgress');
  const run = Object.values(completed.tabs).find(tab => tab.kind === "run");
  if (!run) throw Error("Missing Run");
  expect(run).not.toHaveProperty('queryProgress');
  const queryPage = reduce(completed, { type: "tab/navigate", sourceTabId: "source", route: { root: "query" } });
  const running = reduce(queryPage, start);
  expect(running.tabs[run.id]).toBe(run);
  const failed = reduce(running, { type: "run/failed", sessionId: "source", tabId: "source", error: queryFailureFromError("Query failed") });
  expect(failed.tabs.source).not.toHaveProperty('queryProgress');
  if (failed.tabs.source.kind !== "file") throw Error("Missing File Tab");
  expect(failed.tabs.source.route).toEqual({ root: "query" });
  expect(failed.tabs[run.id]).toBe(run);
  expect(failed.sessions.source.queryFailure?.message).toBe("Query failed");
  expect(failed.sessions.source.latestRun).toEqual({ ...mockQueryRun, displayOrdinal: 1 });
});

test("unknown input stays unknown and elapsed time derives from the retained start clock", () => {
  const state = reduce(initialState(), { type: "run/started", sessionId: "source", tabId: "source" });
  if (state.tabs.source.kind !== "file") throw Error("Missing File Tab");
  expect(state.tabs.source.queryProgress).toEqual({ sql: null, startedAtMillis: null });
  expect(queryElapsedMillis(1000, 5000)).toBe(4000);
  expect(queryElapsedMillis(1000, 500)).toBe(0);
  expect(queryElapsedMillis(null, 5000)).toBeNull();
});

test("exact Query readings and cancellation cannot publish a stale Run", () => {
  const execution = { ...progress, attemptId: "attempt-1" };
  const started = reduce(initialState(), { type: "run/started", sessionId: "source", tabId: "source", execution });
  const reading = { state: "running", phase: "execute", completed: "0", total: "2" } as const;
  const observed = reduce(started, { type: "run/progress", sessionId: "source", tabId: "source", attemptId: "attempt-1", reading });
  if (observed.tabs.source.kind !== "file") throw Error("Missing File Tab");
  expect(observed.tabs.source.queryProgress?.reading).toEqual(reading);
  const canceling = reduce(observed, { type: "run/cancel-requested", sessionId: "source", tabId: "source", attemptId: "attempt-1" });
  if (canceling.tabs.source.kind !== "file") throw Error("Missing File Tab");
  expect(canceling.tabs.source.queryProgress?.cancelRequested).toBe(true);
  expect(reduce(canceling, { type: "run/succeeded", sessionId: "source", tabId: "source", attemptId: "stale", query: mockQueryRun })).toBe(canceling);
  const canceled = reduce(canceling, { type: "run/canceled", sessionId: "source", tabId: "source", attemptId: "attempt-1" });
  expect(canceled.runningSessionIds).toEqual([]);
  expect(canceled.tabs.source).not.toHaveProperty("queryProgress");
  expect(Object.values(canceled.tabs).some(tab => tab.kind === "run")).toBe(false);
  expect(canceled.sessions.source.latestRun).toBeNull();
  expect(canceled.sessions.source.error).toBe("Query canceled.");
});

test("a later canceled Query does not mark an earlier immutable Run as failed", () => {
  const completed = reduce(reduce(initialState(), start), {
    type: "run/succeeded", sessionId: "source", tabId: "source", query: mockQueryRun,
  });
  const oldRun = Object.values(completed.tabs).find(tab => tab.kind === "run");
  if (!oldRun || oldRun.kind !== "run") throw Error("Missing Run Tab");
  const execution = { ...progress, attemptId: "second-query" };
  const running = reduce(completed, {
    type: "run/started", sessionId: "source", tabId: "source", execution,
  });
  const canceled = reduce(running, {
    type: "run/canceled", sessionId: "source", tabId: "source", attemptId: "second-query",
  });
  expect(canceled.tabs[oldRun.id]).toBe(oldRun);
  expect(canceled.sessions.source.latestRun).toEqual({ ...mockQueryRun, displayOrdinal: 1 });
  expect(projectInspectionTab(oldRun, canceled.sessions.source).hasError).toBe(false);
  const file = canceled.tabs.source;
  if (file.kind !== "file") throw Error("Missing File Tab");
  expect(projectInspectionTab(file, canceled.sessions.source).hasError).toBe(true);
});

test("Parquet loading content states only observed stages while the host owns Cancel", () => {
  const observed = { ...progress, attemptId: "attempt-1",
    reading: { state: "running", phase: "execute", completed: "0", total: "2" } as const };
  const markup = renderToStaticMarkup(<I18nProvider><QueryLoadingPage tab={loadingTab()}
    progress={observed} StatusContent={QueryLoadingStatus} onCancel={() => {}} /></I18nProvider>);
  expect(markup).toContain("The Worker is executing the read-only query.");
  expect(markup).toContain("Worker steps: 0 of 2.");
  expect(markup).toContain("Cancel query");
  expect(markup).not.toContain('role="progressbar"');
  const canceling = renderToStaticMarkup(<I18nProvider><QueryLoadingPage tab={loadingTab()}
    progress={{ ...observed, cancelRequested: true }} StatusContent={QueryLoadingStatus}
    onCancel={() => {}} /></I18nProvider>);
  expect(canceling).toContain("Cancellation requested");
  expect(canceling).toMatch(/class="opening-page__cancel"[^>]*disabled=""/);
});

test("the File Tab cancels its exact native Query without creating a Run", async () => {
  let state = initialState();
  const workspaceRef = { current: state };
  const dispatch = (action: Parameters<typeof reduce>[1]) => {
    const next = reduce(state, action);
    const changed = next !== state;
    state = next;
    workspaceRef.current = state;
    return changed;
  };
  let rejectQuery!: (error: Error) => void;
  const pendingResult = new Promise<never>((_resolve, reject) => { rejectQuery = reject; });
  const run = spyOn(inspectorApi, "runQuery").mockImplementation(async (_sessionId, _sql, observer) => {
    observer?.onProgress({ state: "running", phase: "execute", completed: "0", total: "2" });
    return pendingResult;
  });
  const cancel = spyOn(inspectorApi, "cancelQuery").mockResolvedValue("accepted");
  try {
    const running = executeSessionQuery(workspaceRef, dispatch, "source", "source", "SELECT 1", createCompleteFormatFrontendsForTest());
    if (state.tabs.source.kind !== "file") throw Error("Missing File Tab");
    const attemptId = state.tabs.source.queryProgress?.attemptId;
    expect(attemptId).toMatch(/^query-attempt-/);
    expect(state.tabs.source.queryProgress?.reading).toMatchObject({ state: "running", phase: "execute" });
    await cancelSessionQuery(workspaceRef, dispatch, "source", "source");
    expect(cancel).toHaveBeenCalledWith("source", attemptId);
    if (state.tabs.source.kind !== "file") throw Error("Missing File Tab");
    expect(state.tabs.source.queryProgress?.cancelRequested).toBe(true);
    rejectQuery(new QueryCanceledError());
    expect(await running).toBe("canceled");
    expect(Object.values(state.tabs).some(tab => tab.kind === "run")).toBe(false);
    expect(state.runningSessionIds).toEqual([]);
  } finally {
    run.mockRestore();
    cancel.mockRestore();
  }
});

test("a Run its Session's producer does not admit fails the attempt instead of publishing", async () => {
  const { store } = await twoParquetPluginStore();
  const producer = { workerGroupId: PARQUET_PROVIDER_ID,
    entryReference: "plugin-entry-0", epochReference: "plugin-entry-0:1" };
  let state = reduce(createInspectorWorkspaceState(), { type: "session/opened", placement: "current", session: {
    overview: { ...mockOverview, sessionId: "source", worker: producer }, openedAt: mockOverview.modifiedAt,
  } });
  const workspaceRef = { current: state };
  const dispatch = (action: Parameters<typeof reduce>[1]) => {
    const next = reduce(state, action);
    const changed = next !== state;
    state = next;
    workspaceRef.current = state;
    return changed;
  };
  // A shared-shape result for a complete-plugin producer is not its private Run.
  const run = spyOn(inspectorApi, "runQuery").mockResolvedValue({ ...mockQueryRun, runId: "run-shared-shape" });
  try {
    const outcome = await executeSessionQuery(workspaceRef, dispatch, "source", "source", "SELECT 1",
      store.getSnapshot().capabilities);
    expect(outcome).toBe("failed");
    expect(Object.values(state.tabs).some(tab => tab.kind === "run")).toBe(false);
    expect(state.runningSessionIds).toEqual([]);
    expect(state.sessions.source?.latestRun ?? null).toBeNull();
    expect(state.sessions.source?.queryFailure?.message).toContain("did not admit this Run");
    if (state.tabs.source?.kind !== "file") throw Error("Missing File Tab");
    expect(state.tabs.source.queryProgress).toBeUndefined();
  } finally {
    run.mockRestore();
    store.stop();
  }
});
