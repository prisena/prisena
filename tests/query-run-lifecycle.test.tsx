import { expect, spyOn, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { I18nProvider } from "../src/i18n";
import { inspectorApi } from "../src/api";
import { QueryCanceledError } from "../src/api/queryOperation";
import { createCompleteFormatFrontendsForTest } from "../src/formats/frontend";
import { QueryEditor } from "../src/components/query/QueryViews";
import { RunPage } from "../src/components/run/RunPage";
import type { RunRecord } from "../src/types";
import { cancelSessionQuery, executeSessionQuery } from "../src/workbench/queryExecution";
import {
  appendRunRecord,
  closeRunRecord,
  MAX_CLOSED_RUN_RECORDS,
  sqlDiffersBeyondWhitespace,
} from "../src/workbench/runRecords";
import {
  createInspectorWorkspaceState,
  inspectorWorkspaceReducer as reduce,
  WORKER_LOST_FAILURE,
} from "../src/workbench/workspaceReducer";
import { projectPaneState, projectSessionState } from "../src/workbench/workspaceSelectors";
import { workbenchTabCloseDisabled, workbenchTabRunPending } from "../src/components/workbench/PaneNavigation";
import type { InspectorWorkspaceState } from "../src/workbench/workspaceState";
import { mockOverview } from "./documentFixtures";
import {
  acceptRun,
  cancelRun,
  completeRun,
  failRun,
  PLANNING_FAILURE,
  runTabOf,
  submitRun,
  succeedRun,
} from "./runFixtures";
import { noopSessionActions, runExecution, sessionBinding, sessionQuery } from "./sessionFixtures";
import { mockQueryRun } from "./tabularFixtures";
import { PARQUET_PROVIDER_ID } from "./pluginRunFixtures";
import { driveWorkspaceSources, runTabBinding } from "./workspaceFixtures";

const SOURCE = "source";

function opened(sessionId = SOURCE, draft = "SELECT count(*) FROM data"): InspectorWorkspaceState {
  const state = reduce(createInspectorWorkspaceState(), { type: "session/opened", placement: "current", session: {
    overview: { ...mockOverview, sessionId }, openedAt: mockOverview.modifiedAt, queryDraft: draft,
  } });
  return reduce(state, { type: "tab/navigate", sourceTabId: sessionId, route: { root: "query" } });
}

function runTabs(state: InspectorWorkspaceState) {
  return Object.values(state.tabs).filter((tab) => tab.kind === "run");
}

test("a submission has no Tab or number until it is accepted, then opens its Run Tab and takes focus", () => {
  const submitted = submitRun(opened(), SOURCE, { sql: "SELECT 1", submittedAtMillis: 10 });
  expect(runTabs(submitted)).toEqual([]);
  expect(submitted.nextRunOrdinal).toBe(1);
  expect(submitted.runningSessionIds).toEqual([SOURCE]);
  expect(projectSessionState(submitted, SOURCE)?.query.submitting).toBe(true);

  const accepted = acceptRun(submitted, SOURCE, { runId: "job-7", acceptedAtMillis: 20 });
  const [tab] = runTabs(accepted);
  if (tab?.kind !== "run") throw new Error("missing Run Tab");
  expect(tab.execution).toMatchObject({
    runId: "job-7", displayOrdinal: 1, state: "queued",
    input: { sql: "SELECT 1", captureProfile: { runtimeMetrics: "collect" } },
  });
  expect(tab.run).toBeNull();
  expect(accepted.nextRunOrdinal).toBe(2);
  // The reader had not moved since pressing Run, so focus follows the Run.
  expect(accepted.panes["pane-1"]?.activeTabId).toBe(tab.id);
  // The File Tab stays on Query.
  expect(accepted.tabs[SOURCE]).toMatchObject({ kind: "file", route: { root: "query" } });
  expect(accepted.sessions[SOURCE]?.runs.map((record) => record.runId)).toEqual(["job-7"]);
});

test("acceptance after the reader moved on opens the Run Tab without taking focus", () => {
  let state = reduce(opened(), { type: "session/opened", placement: "current", session: {
    overview: { ...mockOverview, sessionId: "other" }, openedAt: mockOverview.modifiedAt,
  } });
  state = reduce(state, { type: "tab/activate", paneId: "pane-1", tabId: SOURCE });
  state = submitRun(state, SOURCE);
  state = reduce(state, { type: "tab/activate", paneId: "pane-1", tabId: "other" });
  state = acceptRun(state, SOURCE);
  expect(runTabs(state)).toHaveLength(1);
  expect(state.panes["pane-1"]?.activeTabId).toBe("other");
});

test("a refused submission is not a Run: no Tab, no number, and its reason stays on the editor", () => {
  const refused = failRun(submitRun(opened(), SOURCE), SOURCE, PLANNING_FAILURE);
  expect(runTabs(refused)).toEqual([]);
  expect(refused.nextRunOrdinal).toBe(1);
  expect(refused.runningSessionIds).toEqual([]);
  expect(refused.sessions[SOURCE]?.refusal).toEqual(PLANNING_FAILURE);
  expect(refused.sessions[SOURCE]?.runs).toEqual([]);
  // The next accepted Run takes the number the refusal never used.
  const next = acceptRun(submitRun(refused, SOURCE, { attemptId: "attempt-2" }), SOURCE, { attemptId: "attempt-2" });
  expect(runTabs(next)[0]).toMatchObject({ execution: { displayOrdinal: 1 } });
  expect(next.sessions[SOURCE]?.refusal).toBeNull();
});

test("failed and canceled Runs keep their own Run Tab and number", () => {
  let state = acceptRun(submitRun(opened(), SOURCE), SOURCE, { runId: "job-1", acceptedAtMillis: 100 });
  state = failRun(state, SOURCE, PLANNING_FAILURE, { endedAtMillis: 460 });
  state = acceptRun(submitRun(state, SOURCE, { attemptId: "attempt-2" }), SOURCE, {
    attemptId: "attempt-2", runId: "job-2", acceptedAtMillis: 500,
  });
  state = cancelRun(state, SOURCE, { attemptId: "attempt-2", endedAtMillis: 800 });
  const failed = runTabOf(state, "job-1");
  const canceled = runTabOf(state, "job-2");
  expect(failed).toMatchObject({ execution: { state: "failed", displayOrdinal: 1, durationMs: 360, failure: PLANNING_FAILURE } });
  expect(canceled).toMatchObject({ execution: { state: "canceled", displayOrdinal: 2, durationMs: 300, failure: null } });
  expect(state.sessions[SOURCE]?.runs.map((record) => [record.displayOrdinal, record.state])).toEqual([
    [1, "failed"], [2, "canceled"],
  ]);
  expect(state.runningSessionIds).toEqual([]);
});

test("one Run at a time: a second submission is refused while the Current Run is pending", () => {
  const running = acceptRun(submitRun(opened(), SOURCE), SOURCE);
  expect(submitRun(running, SOURCE, { attemptId: "attempt-2" })).toBe(running);
  const succeeded = succeedRun(running, SOURCE, { ...mockQueryRun, runId: "run-1" });
  expect(submitRun(succeeded, SOURCE, { attemptId: "attempt-2" })).not.toBe(succeeded);
});

test("the Current Run is the newest accepted one, whatever its state", () => {
  let state = completeRun(opened(), SOURCE, { ...mockQueryRun, runId: "run-1" });
  state = failRun(acceptRun(submitRun(state, SOURCE, { attemptId: "attempt-2" }), SOURCE, {
    attemptId: "attempt-2", runId: "run-2",
  }), SOURCE, PLANNING_FAILURE, { attemptId: "attempt-2" });
  const query = projectSessionState(state, SOURCE)?.query;
  expect(query?.runs.at(-1)).toMatchObject({ runId: "run-2", state: "failed" });
  // A succeeded Run's evidence is its own Tab's, with its number.
  expect(runTabOf(state, "run-1")).toMatchObject({ run: { runId: "run-1", displayOrdinal: 1 } });
});

test("the editor page shows the Current Run on one line and Cancel replaces Run while it waits", () => {
  const pending: RunRecord = {
    runId: "run-2", displayOrdinal: 2, state: "running", durationMs: null, tabId: "run-tab-2", closedSequence: null,
    input: { sql: "SELECT 1", captureProfile: { runtimeMetrics: "collect" } },
  };
  const markup = renderToStaticMarkup(<I18nProvider><QueryEditor
    sessionId={SOURCE}
    sql="SELECT  1"
    query={sessionQuery({ runs: [pending] })}
    completion={{ fields: [], tables: [] }}
    onSqlChange={() => {}}
    onRun={async () => {}}
    onCancel={() => {}}
    onGoToRun={() => {}}
  /></I18nProvider>);
  expect(markup).toContain("Cancel query");
  expect(markup).not.toContain("Run &amp; Observe");
  expect(markup).toContain("Go to Run 2");
  // Only whitespace differs, so the draft has not moved on from Run 2.
  expect(markup).not.toContain("SQL changed");
  expect(markup).toMatch(/type="checkbox"[^>]*checked=""/);

  const ended = renderToStaticMarkup(<I18nProvider><QueryEditor
    sessionId={SOURCE}
    sql="SELECT 2"
    query={sessionQuery({ runs: [{ ...pending, state: "succeeded", durationMs: 40, tabId: null }] })}
    completion={{ fields: [], tables: [] }}
    onSqlChange={() => {}}
    onRun={async () => {}}
  /></I18nProvider>);
  expect(ended).toContain("Run &amp; Observe");
  expect(ended).toContain("SQL changed since Run 2");
  // Its Tab closed, so the line only states it.
  expect(ended).not.toContain("Go to Run 2");
});

test("a refusal shows beside Run, not as a Run", () => {
  const markup = renderToStaticMarkup(<I18nProvider><QueryEditor
    sessionId={SOURCE}
    sql="DELETE FROM data"
    query={sessionQuery({ refusal: PLANNING_FAILURE })}
    completion={{ fields: [], tables: [] }}
    onSqlChange={() => {}}
    onRun={async () => {}}
  /></I18nProvider>);
  expect(markup).toContain("Run did not start");
  expect(markup).toContain("No Run yet");
});

test("whitespace alone never counts as changed SQL; quoted text does", () => {
  expect(sqlDiffersBeyondWhitespace("SELECT  *\nFROM data", "SELECT * FROM data")).toBe(false);
  expect(sqlDiffersBeyondWhitespace("SELECT 'a b'", "SELECT 'ab'")).toBe(true);
  expect(sqlDiffersBeyondWhitespace("SELECT 2", "SELECT 1")).toBe(true);
});

test("Runs menu records keep every open Run and the 100 most recently closed", () => {
  let records: readonly RunRecord[] = [];
  for (let index = 1; index <= MAX_CLOSED_RUN_RECORDS + 3; index++) {
    records = appendRunRecord(records, {
      runId: `run-${index}`, displayOrdinal: index, state: "succeeded", durationMs: 1, tabId: `tab-${index}`, closedSequence: null,
      input: { sql: "SELECT 1", captureProfile: { runtimeMetrics: "collect" } },
    });
  }
  for (let index = 1; index <= MAX_CLOSED_RUN_RECORDS + 2; index++) records = closeRunRecord(records, `tab-${index}`);
  expect(records.filter((record) => record.tabId === null)).toHaveLength(MAX_CLOSED_RUN_RECORDS);
  // The oldest closed ones went silently; the open one stays.
  expect(records[0]?.runId).toBe("run-3");
  expect(records.at(-1)).toMatchObject({ runId: `run-${MAX_CLOSED_RUN_RECORDS + 3}`, tabId: `tab-${MAX_CLOSED_RUN_RECORDS + 3}` });
});

test("the closed-record bound drops the record whose Tab closed longest ago, not the oldest Run", () => {
  let records: readonly RunRecord[] = [];
  for (let index = 1; index <= MAX_CLOSED_RUN_RECORDS + 1; index++) {
    records = appendRunRecord(records, {
      runId: `run-${index}`, displayOrdinal: index, state: "succeeded", durationMs: 1, tabId: `tab-${index}`, closedSequence: null,
      input: { sql: "SELECT 1", captureProfile: { runtimeMetrics: "collect" } },
    });
  }
  // Run 1's Tab stays open while Runs 2–101 close, then Run 1 closes last.
  for (let index = 2; index <= MAX_CLOSED_RUN_RECORDS + 1; index++) records = closeRunRecord(records, `tab-${index}`);
  records = closeRunRecord(records, "tab-1");
  expect(records).toHaveLength(MAX_CLOSED_RUN_RECORDS);
  expect(records.some((record) => record.runId === "run-1")).toBe(true);
  expect(records.some((record) => record.runId === "run-2")).toBe(false);
  // Acceptance order stays, so the Current Run is still the last accepted.
  expect(records.at(-1)?.runId).toBe(`run-${MAX_CLOSED_RUN_RECORDS + 1}`);
});

test("the Current Run survives eviction from the bounded Runs menu", () => {
  let state = opened();
  for (let index = 1; index <= MAX_CLOSED_RUN_RECORDS + 1; index++) {
    const attemptId = `attempt-${index}`;
    state = failRun(acceptRun(submitRun(state, SOURCE, { attemptId, sql: `SELECT ${index}` }), SOURCE, {
      attemptId, runId: `run-${index}`, acceptedAtMillis: 10,
    }), SOURCE, PLANNING_FAILURE, { attemptId, endedAtMillis: 20 });
  }
  const currentId = `run-${MAX_CLOSED_RUN_RECORDS + 1}`;
  // The latest accepted Run closes first; closing 100 older Tabs then evicts
  // its menu record, while the editor must still compare with that Run.
  state = reduce(state, { type: "tab/close", tabId: runTabOf(state, currentId)!.id });
  for (let index = 1; index <= MAX_CLOSED_RUN_RECORDS; index++) {
    state = reduce(state, { type: "tab/close", tabId: runTabOf(state, `run-${index}`)!.id });
  }
  const query = projectSessionState(state, SOURCE)!.query;
  expect(query.runs).toHaveLength(MAX_CLOSED_RUN_RECORDS);
  expect(query.runs.some((run) => run.runId === currentId)).toBe(false);
  expect(query.currentRun).toMatchObject({
    runId: currentId, state: "failed", durationMs: 10, tabId: null,
    input: { sql: `SELECT ${MAX_CLOSED_RUN_RECORDS + 1}` },
  });
  const markup = renderToStaticMarkup(<I18nProvider><QueryEditor
    sessionId={SOURCE} sql="SELECT 999" query={query} completion={{ fields: [], tables: [] }}
    onSqlChange={() => {}} onRun={async () => {}} onUseRunSql={() => {}}
  /></I18nProvider>);
  expect(markup).toContain(`SQL changed since Run ${MAX_CLOSED_RUN_RECORDS + 1}`);
  expect(markup).not.toContain(`Go to Run ${MAX_CLOSED_RUN_RECORDS + 1}`);
  const next = acceptRun(submitRun(state, SOURCE, { attemptId: "next" }), SOURCE, {
    attemptId: "next", runId: "next-run",
  });
  expect(projectSessionState(next, SOURCE)?.query.currentRun?.runId).toBe("next-run");
});

test("a closed Current Run still settles after its menu record expires", () => {
  let state = opened();
  for (let index = 1; index <= MAX_CLOSED_RUN_RECORDS; index++) {
    state = failRun(acceptRun(submitRun(state, SOURCE), SOURCE, { runId: `run-${index}` }), SOURCE, PLANNING_FAILURE);
  }
  state = acceptRun(submitRun(state, SOURCE), SOURCE, { runId: "current", acceptedAtMillis: 10 });
  state = reduce(state, { type: "tab/close", tabId: runTabOf(state, "current")!.id, cancelingRun: true });
  for (let index = 1; index <= MAX_CLOSED_RUN_RECORDS; index++) {
    state = reduce(state, { type: "tab/close", tabId: runTabOf(state, `run-${index}`)!.id });
  }
  expect(projectSessionState(state, SOURCE)?.query.currentRun).toMatchObject({ runId: "current", state: "queued", tabId: null });
  state = cancelRun(state, SOURCE, { endedAtMillis: 50 });
  expect(projectSessionState(state, SOURCE)?.query.currentRun).toMatchObject({
    runId: "current", state: "canceled", durationMs: 40, tabId: null,
  });
  expect(state.sessions[SOURCE]?.runs).toHaveLength(MAX_CLOSED_RUN_RECORDS);
});

test("a running Run's Tab stays closable, after asking, when it is its Session's last Tab", () => {
  let state = acceptRun(submitRun(opened(), SOURCE), SOURCE, { runId: "run-1" });
  state = reduce(state, { type: "tab/close", tabId: SOURCE });
  const [tab] = projectPaneState(state, "pane-1")?.tabs ?? [];
  expect(tab).toMatchObject({ kind: "run", closeHeld: false });
  expect(workbenchTabCloseDisabled(tab!)).toBe(false);
  expect(workbenchTabRunPending(tab!)).toBe(true);
});

test("closing a pending Run's Tab needs the confirmed cancel; closing an ended one keeps its record", () => {
  let state = acceptRun(submitRun(opened(), SOURCE), SOURCE, { runId: "run-1" });
  const pending = runTabOf(state, "run-1")!;
  expect(reduce(state, { type: "tab/close", tabId: pending.id })).toBe(state);
  const closed = reduce(state, { type: "tab/close", tabId: pending.id, cancelingRun: true });
  expect(closed.tabs[pending.id]).toBeUndefined();
  expect(closed.sessions[SOURCE]?.runs[0]).toMatchObject({ runId: "run-1", tabId: null });
  // The Run settles after its Tab closed: the record learns how it ended.
  const settled = cancelRun(closed, SOURCE);
  expect(settled.sessions[SOURCE]?.runs[0]).toMatchObject({ state: "canceled", tabId: null });
  expect(settled.runningSessionIds).toEqual([]);

  state = completeRun(opened(), SOURCE, { ...mockQueryRun, runId: "run-9" });
  const ended = runTabOf(state, "run-9")!;
  const released = reduce(state, { type: "tab/close", tabId: ended.id });
  expect(released.tabs[ended.id]).toBeUndefined();
  expect(released.sessions[SOURCE]?.runs[0]).toMatchObject({ runId: "run-9", state: "succeeded", tabId: null });
});

test("the File Tab closes while its Run runs; the Run Tab keeps the Session", () => {
  const running = acceptRun(submitRun(opened(), SOURCE), SOURCE, { runId: "run-1" });
  const closed = reduce(running, { type: "tab/close", tabId: SOURCE });
  expect(closed.tabs[SOURCE]).toBeUndefined();
  expect(closed.sessions[SOURCE]).toBeDefined();
  const ended = succeedRun(closed, SOURCE, { ...mockQueryRun, runId: "run-1" });
  expect(runTabOf(ended, "run-1")).toMatchObject({ execution: { state: "succeeded" } });
});

test("the metrics choice is kept per Session, defaults to collect and freezes into each Run Input", () => {
  let state = opened();
  expect(state.sessions[SOURCE]?.runtimeMetrics).toBe("collect");
  state = reduce(state, { type: "session/set-runtime-metrics", sessionId: SOURCE, runtimeMetrics: "off" });
  state = acceptRun(submitRun(state, SOURCE, { runtimeMetrics: "off" }), SOURCE, { runId: "run-1" });
  state = reduce(state, { type: "session/set-runtime-metrics", sessionId: SOURCE, runtimeMetrics: "collect" });
  expect(runTabOf(state, "run-1")).toMatchObject({ execution: { input: { captureProfile: { runtimeMetrics: "off" } } } });
  expect(state.sessions[SOURCE]?.runs[0]?.input.captureProfile.runtimeMetrics).toBe("off");
  // Reopen and Open Latest carry the choice and draft, never the Runs.
  const copied = reduce(state, { type: "session/opened", placement: "current", copyFromSessionId: SOURCE,
    session: { overview: { ...mockOverview, sessionId: "latest" }, openedAt: mockOverview.modifiedAt } });
  expect(copied.sessions.latest).toMatchObject({
    runtimeMetrics: "collect", queryDraft: state.sessions[SOURCE]?.queryDraft, runs: [],
  });
});

test("Edit SQL and Use this SQL reach the editor, reopening a closed File Tab beside the Run", () => {
  let state = completeRun(opened(), SOURCE, { ...mockQueryRun, runId: "run-1", sql: "SELECT 7" });
  state = reduce(state, { type: "session/set-query-draft", sessionId: SOURCE, sql: "SELECT 8" });
  const run = runTabOf(state, "run-1")!;
  state = reduce(state, { type: "tab/close", tabId: SOURCE });
  expect(state.tabs[SOURCE]).toBeUndefined();
  state = reduce(state, { type: "session/editor-requested", sourceTabId: run.id, sql: "SELECT 7", collectMetrics: true });
  expect(state.tabs[SOURCE]).toMatchObject({ kind: "file", route: { root: "query" } });
  expect(state.panes["pane-1"]?.tabIds).toEqual([run.id, SOURCE]);
  expect(state.panes["pane-1"]?.activeTabId).toBe(SOURCE);
  expect(state.sessions[SOURCE]?.queryDraft).toBe("SELECT 7");
  expect(state.sessions[SOURCE]?.runtimeMetrics).toBe("collect");
});

test("a replaced Session's Run pages send their SQL to the editor that replaced it", () => {
  let state = completeRun(opened(), SOURCE, { ...mockQueryRun, runId: "run-1", sql: "SELECT 7" });
  const run = runTabOf(state, "run-1")!;
  state = reduce(state, { type: "session/opened", placement: "current", copyFromSessionId: SOURCE,
    succeedsSessionId: SOURCE,
    session: { overview: { ...mockOverview, sessionId: "successor" }, openedAt: mockOverview.modifiedAt } });
  expect(state.sessions[SOURCE]?.successorSessionId).toBe("successor");
  state = reduce(state, { type: "session/editor-requested", sourceTabId: run.id, sql: "SELECT 7" });
  expect(state.sessions.successor?.queryDraft).toBe("SELECT 7");
  expect(state.sessions[SOURCE]?.queryDraft).not.toBe("SELECT 7");
  expect(state.panes["pane-1"]?.activeTabId).toBe("successor");
  // Its Run page compares with the successor's draft.
  expect(projectSessionState(state, run.id)?.ui.queryDraft).toBe("SELECT 7");
});

test("Worker loss fails an accepted Run as workerLost and refuses a submission; ended Runs stay", () => {
  const worker = { workerGroupId: PARQUET_PROVIDER_ID, entryReference: "entry-1", epochReference: "entry-1:1" };
  let state = reduce(createInspectorWorkspaceState(), { type: "session/opened", placement: "current", session: {
    overview: { ...mockOverview, sessionId: SOURCE, worker }, openedAt: mockOverview.modifiedAt, queryDraft: "SELECT 1",
  } });
  state = completeRun(state, SOURCE, { ...mockQueryRun, runId: "run-1", providerId: PARQUET_PROVIDER_ID });
  state = acceptRun(submitRun(state, SOURCE, { attemptId: "attempt-2" }), SOURCE, { attemptId: "attempt-2", runId: "run-2" });
  const lost = reduce(state, { type: "workers/directory-applied", directoryRevision: "2", workers: [] });
  expect(lost.sessions[SOURCE]?.presentation.state).toBe("lost");
  expect(runTabOf(lost, "run-2")).toMatchObject({ execution: { state: "failed", failure: WORKER_LOST_FAILURE } });
  expect(runTabOf(lost, "run-1")).toBe(runTabOf(state, "run-1"));
  expect(lost.runningSessionIds).toEqual([]);
  // A late native settlement of the lost Run changes nothing.
  expect(cancelRun(lost, SOURCE, { attemptId: "attempt-2" })).toBe(lost);
});

test("a Run page states its outcome and carries Edit SQL; Use this SQL only when the editor differs", () => {
  const render = (state: "running" | "failed" | "canceled", draft: string) => renderToStaticMarkup(<I18nProvider>
    <RunPage
      session={sessionBinding({
        tab: runTabBinding("run-1", { execution: runExecution({ state, durationMs: state === "running" ? null : 120,
          failure: state === "failed" ? PLANNING_FAILURE : null }) }),
        ui: { queryDraft: draft },
        actions: noopSessionActions({ editSql() {}, useRunSql() {}, cancelQuery: async () => {} }),
      })}
      execution={runExecution({ state, durationMs: state === "running" ? null : 120,
        failure: state === "failed" ? PLANNING_FAILURE : null })}
      route={{ root: "run", view: "plan", phase: null }}
      onNavigate={() => {}}
      onSelectView={() => {}}
    />
  </I18nProvider>);
  const running = render("running", "SELECT * FROM data");
  expect(running).toContain("Cancel query");
  expect(running).toContain("Edit SQL");
  expect(running).not.toContain("Use this SQL");
  // A Run with no evidence yet has no views to choose (ADR-0182).
  expect(running).not.toContain('aria-label="Run evidence"');
  const failed = render("failed", "SELECT 2");
  expect(failed).toContain("This SQL could not be planned.");
  expect(failed).toContain("Use this SQL");
  expect(failed).not.toContain("Cancel query");
  // Nothing is delivered for a failed or canceled Run yet, so its page states
  // its outcome alone; partial evidence follows the Run Evidence segment.
  expect(failed).not.toContain('aria-label="Run evidence"');
  const canceled = render("canceled", "SELECT * FROM data");
  expect(canceled).toContain("Run 1 was canceled.");
  expect(canceled).not.toContain('aria-label="Run evidence"');
});

test("the editor submits the frozen Run Input, opens the Run at acceptance and cancels that Run", async () => {
  let state = opened();
  state = reduce(state, { type: "session/set-runtime-metrics", sessionId: SOURCE, runtimeMetrics: "off" });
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
  const run = spyOn(inspectorApi, "runQuery").mockImplementation(async (_sessionId, input, observer) => {
    expect(input).toEqual({ sql: "SELECT 1", captureProfile: { runtimeMetrics: "off" } });
    observer?.onAccepted?.("job-1");
    observer?.onProgress({ state: "running", phase: "execute", completed: "0", total: "2" });
    return pendingResult;
  });
  const cancel = spyOn(inspectorApi, "cancelQuery").mockResolvedValue("accepted");
  try {
    const running = executeSessionQuery(workspaceRef, dispatch, SOURCE, SOURCE, "SELECT 1", createCompleteFormatFrontendsForTest());
    const tab = runTabOf(state, "job-1");
    expect(tab).toMatchObject({ execution: { state: "running", reading: { phase: "execute" } } });
    await cancelSessionQuery(workspaceRef, dispatch, SOURCE, tab!.id);
    expect(cancel).toHaveBeenCalledWith(SOURCE, tab!.execution.attemptId);
    expect(runTabOf(state, "job-1")).toMatchObject({ execution: { cancelRequested: true } });
    rejectQuery(new QueryCanceledError());
    expect(await running).toBe("canceled");
    expect(runTabOf(state, "job-1")).toMatchObject({ execution: { state: "canceled" } });
    expect(state.runningSessionIds).toEqual([]);
  } finally {
    run.mockRestore();
    cancel.mockRestore();
  }
});

test("a submission that fails before acceptance is refused on the editor page", async () => {
  let state = opened();
  const workspaceRef = { current: state };
  const dispatch = (action: Parameters<typeof reduce>[1]) => {
    const next = reduce(state, action);
    const changed = next !== state;
    state = next;
    workspaceRef.current = state;
    return changed;
  };
  const run = spyOn(inspectorApi, "runQuery").mockRejectedValue(new Error("The Worker queue is full"));
  try {
    expect(await executeSessionQuery(workspaceRef, dispatch, SOURCE, SOURCE, "SELECT 1",
      createCompleteFormatFrontendsForTest())).toBe("failed");
    expect(runTabs(state)).toEqual([]);
    expect(state.sessions[SOURCE]?.refusal?.message).toContain("queue is full");
    expect(state.nextRunOrdinal).toBe(1);
  } finally {
    run.mockRestore();
  }
});

test("Reopen carries the draft and metrics choice, links the old Session, and starts an empty Runs menu", async () => {
  const worker = { workerGroupId: PARQUET_PROVIDER_ID, entryReference: "entry-1", epochReference: "entry-1:1" };
  let state = reduce(createInspectorWorkspaceState(), { type: "session/opened", placement: "current", session: {
    overview: { ...mockOverview, sessionId: SOURCE, worker }, openedAt: mockOverview.modifiedAt, queryDraft: "SELECT 9",
  } });
  state = reduce(state, { type: "session/set-runtime-metrics", sessionId: SOURCE, runtimeMetrics: "off" });
  state = completeRun(state, SOURCE, { ...mockQueryRun, runId: "run-1", providerId: PARQUET_PROVIDER_ID });
  state = reduce(state, { type: "tab/activate", paneId: "pane-1", tabId: SOURCE });
  state = reduce(state, { type: "workers/directory-applied", directoryRevision: "2", workers: [] });
  const h = driveWorkspaceSources(state);
  const reopened = spyOn(inspectorApi, "openLatestRevision").mockResolvedValue(
    { kind: "opened", overview: { ...mockOverview, sessionId: "successor", worker: { ...worker, epochReference: "entry-1:2" } } },
  );
  try {
    await h.actions.reopenLostSession(SOURCE);
    const next = h.state();
    expect(next.sessions.successor).toMatchObject({ queryDraft: "SELECT 9", runtimeMetrics: "off", runs: [] });
    // The old Session lives on through its Run Tab and points at its successor.
    expect(next.sessions[SOURCE]?.successorSessionId).toBe("successor");
    expect(runTabOf(next, "run-1")?.sessionId).toBe(SOURCE);
  } finally {
    reopened.mockRestore();
  }
});
