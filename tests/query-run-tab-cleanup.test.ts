import { expect, spyOn, test } from "bun:test";
import { inspectorApi } from "../src/api";
import type { QueryRun, RunState, SessionQueryState, WorkspaceTabBinding } from "../src/types";
import { createWorkspacePaneBindingsProjector } from "../src/workbench/workspaceBindings";
import { canBulkCloseTab, runTabCloseScope, runTabCloseTargets, runTabsLeftOpen } from "../src/workbench/runTabActions";
import { createInspectorWorkspaceState, inspectorWorkspaceReducer as reduce } from "../src/workbench/workspaceReducer";
import {
  editorSessionFor,
  findTabPaneId,
  projectSessionState,
  runTabCanBulkClose,
  sessionTabReferenceCount,
} from "../src/workbench/workspaceSelectors";
import type { InspectorWorkspaceState } from "../src/workbench/workspaceState";
import { mockOverview } from "./documentFixtures";
import { PARQUET_PROVIDER_ID } from "./pluginRunFixtures";
import { acceptRun, completeRun, runTabOf, submitRun } from "./runFixtures";
import { fileTabBinding, noopSessionActions, runExecution } from "./sessionFixtures";
import { mockQueryRun } from "./tabularFixtures";
import { driveWorkspaceSources, runTabBinding } from "./workspaceFixtures";

function open(state = createInspectorWorkspaceState(), sessionId = "source") {
  return reduce(state, { type: "session/opened", placement: "current", session: {
    overview: { ...mockOverview, sessionId }, openedAt: mockOverview.modifiedAt,
  } });
}

function completed(state: InspectorWorkspaceState, runId: string, sessionId = "source") {
  const query: QueryRun = { ...mockQueryRun, runId };
  return completeRun(state, sessionId, query, { attemptId: runId });
}

test("new Runs follow their Session's last Run in this Pane instead of unrelated Tabs", () => {
  let state = open(open(), "other");
  state = completed(state, "source-1");
  const first = runTabOf(state, "source-1")!;
  expect(state.panes["pane-1"].tabIds).toEqual(["source", first.id, "other"]);
  state = completed(state, "other-1", "other");
  const other = runTabOf(state, "other-1")!;
  state = completed(state, "source-2");
  const second = runTabOf(state, "source-2")!;
  expect(state.panes["pane-1"].tabIds).toEqual(["source", first.id, second.id, "other", other.id]);
  expect(first.execution.displayOrdinal).toBeLessThan(second.execution.displayOrdinal);

  // Dragging a Run away does not make a new Run follow it into another Pane.
  state = reduce(state, { type: "tab/split", tabId: first.id, targetPaneId: "pane-1", direction: "right" });
  state = reduce(state, { type: "tab/move", tabId: second.id, targetPaneId: "pane-2" });
  state = completed(state, "source-3");
  const third = runTabOf(state, "source-3")!;
  expect(state.panes["pane-1"].tabIds).toEqual(["source", third.id, "other", other.id]);
  expect(state.panes["pane-2"].tabIds).toEqual([first.id, second.id]);
});

test("after Reopen a new Run follows the replaced Session's Runs, beside the File Tab that took their file's slot", async () => {
  const worker = { workerGroupId: PARQUET_PROVIDER_ID, entryReference: "entry-1", epochReference: "entry-1:1" };
  let state = reduce(createInspectorWorkspaceState(), { type: "session/opened", placement: "current", session: {
    overview: { ...mockOverview, sessionId: "source", worker }, openedAt: mockOverview.modifiedAt, queryDraft: "SELECT 9",
  } });
  // The Worker that ran a Run is the one the Session's Revision is bound to.
  for (const runId of ["run-1", "run-2"]) {
    state = completeRun(state, "source", { ...mockQueryRun, runId, providerId: PARQUET_PROVIDER_ID }, { attemptId: runId });
  }
  state = open(state, "other");
  const first = runTabOf(state, "run-1")!;
  const second = runTabOf(state, "run-2")!;
  expect(state.panes["pane-1"].tabIds).toEqual(["source", first.id, second.id, "other"]);
  state = reduce(state, { type: "tab/activate", paneId: "pane-1", tabId: "source" });
  state = reduce(state, { type: "workers/directory-applied", directoryRevision: "2", workers: [] });
  expect(state.sessions.source?.presentation.state).toBe("lost");

  const h = driveWorkspaceSources(state);
  const reopened = spyOn(inspectorApi, "openLatestRevision").mockResolvedValue(
    { kind: "opened", overview: { ...mockOverview, sessionId: "successor", worker: { ...worker, epochReference: "entry-1:2" } } },
  );
  try {
    await h.actions.reopenLostSession("source");
  } finally {
    reopened.mockRestore();
  }
  state = h.state();
  // Reopen hands the lost File Tab's slot to the successor (ADR-0145); the
  // old Runs stay with their Session, whose editor is now the successor.
  expect(state.panes["pane-1"].tabIds).toEqual(["successor", first.id, second.id, "other"]);
  expect(editorSessionFor(state, "source")).toBe("successor");

  state = acceptRun(submitRun(state, "successor", { attemptId: "attempt-3" }), "successor", {
    attemptId: "attempt-3", runId: "run-3",
  });
  const third = runTabOf(state, "run-3")!;
  expect(third.sessionId).toBe("successor");
  // Not between the successor and Run 1: the file's Runs read 1, 2, 3.
  expect(state.panes["pane-1"].tabIds).toEqual(["successor", first.id, second.id, third.id, "other"]);
  expect([first, second, third].map((tab) => tab.execution.displayOrdinal)).toEqual([1, 2, 3]);

  // A Run whose Session another file's editor took over is not this file's.
  const another = acceptRun(submitRun(state, "other", { attemptId: "attempt-4" }), "other", {
    attemptId: "attempt-4", runId: "run-4",
  });
  expect(another.panes["pane-1"].tabIds).toEqual(["successor", first.id, second.id, third.id, "other", runTabOf(another, "run-4")!.id]);
});

test("Run insertion follows the File Tab into an Editor Window and preserves the acceptance focus guard", () => {
  let state = open(open(), "other");
  state = reduce(state, { type: "editor-window/detach", tabId: "source", windowId: "editor-1" });
  const paneId = findTabPaneId(state, "source")!;
  state = reduce(state, { type: "editor-window/move-tab", tabId: "other", windowId: "editor-1" });
  state = reduce(state, { type: "tab/activate", paneId, tabId: "source" });
  state = submitRun(state, "source");
  state = reduce(state, { type: "tab/activate", paneId, tabId: "other" });
  state = acceptRun(state, "source");
  expect(state.panes[paneId].tabIds).toEqual(["source", runTabOf(state, "run-1")!.id, "other"]);
  expect(state.panes[paneId].activeTabId).toBe("other");
});

test("Pin is local to a Run Tab, follows moves and never changes the Current Run or prevents a single Close", () => {
  let state = completed(open(), "run-1");
  const run = runTabOf(state, "run-1")!;
  const record = state.sessions.source.currentRun!;
  expect(run.pinned).toBe(false);
  state = reduce(state, { type: "tab/set-run-pinned", tabId: run.id, pinned: true });
  expect(state.sessions.source.currentRun).toBe(record);
  expect(state.sessions.source.runs[0]).toBe(record);
  expect(projectSessionState(state, run.id)?.tab).toMatchObject({ pinned: true });
  expect(runTabCanBulkClose(state, run.id)).toBe(false);
  expect(reduce(state, { type: "tab/set-run-pinned", tabId: run.id, pinned: true })).toBe(state);
  expect(reduce(state, { type: "tab/set-run-pinned", tabId: "source", pinned: true })).toBe(state);

  state = reduce(state, { type: "editor-window/detach", tabId: run.id, windowId: "editor-1" });
  expect(runTabOf(state, "run-1")?.pinned).toBe(true);
  state = reduce(state, { type: "editor-window/return", windowId: "editor-1" });
  expect(runTabOf(state, "run-1")?.pinned).toBe(true);
  state = reduce(state, { type: "tab/close", tabId: run.id });
  expect(state.tabs[run.id]).toBeUndefined();
  expect(state.sessions.source.runs[0]?.tabId).toBeNull();
  state = completed(state, "run-2");
  expect(runTabOf(state, "run-2")?.pinned).toBe(false);
});

/** What the Runs menu's Close All Run Tabs would choose for this Session now. */
function runsMenuTargets(query: SessionQueryState | undefined, sessionId = "source") {
  return runTabCloseTargets(query?.openRunTabs ?? [], { kind: "all", sessionId }).map((tab) => tab.tabId);
}

test("pin changes invalidate the binding and close-target projection while preserving stable repeated reads", () => {
  let state = completed(open(), "run-1");
  const run = runTabOf(state, "run-1")!;
  const project = createWorkspacePaneBindingsProjector(() => noopSessionActions());
  const before = project(state);
  expect(runsMenuTargets(before[0].activeSession?.query)).toEqual([run.id]);
  expect(project(state)).toBe(before);

  state = reduce(state, { type: "tab/set-run-pinned", tabId: run.id, pinned: true });
  const pinned = project(state);
  expect(pinned).not.toBe(before);
  expect(pinned[0].tabs.find((tab) => tab.tabId === run.id)).toMatchObject({ pinned: true });
  expect(runsMenuTargets(pinned[0].activeSession?.query)).toEqual([]);
  expect(pinned[0].activeSession?.query.openRunTabs).toEqual([
    { kind: "run", tabId: run.id, sessionId: "source", displayOrdinal: 1, pinned: true, closing: false, closeHeld: false,
      execution: { state: "succeeded" } },
  ]);
  expect(project(state)).toBe(pinned);
  state = reduce(state, { type: "tab/set-run-pinned", tabId: run.id, pinned: false });
  expect(runsMenuTargets(project(state)[0].activeSession?.query)).toEqual([run.id]);
});

test("Session reference counts follow acceptance, movement, editor reopening and final native close", () => {
  let state = open(open(), "other");
  expect(sessionTabReferenceCount(state, "source")).toBe(1);
  expect(sessionTabReferenceCount(state, "other")).toBe(1);
  expect(sessionTabReferenceCount(state, "missing")).toBe(0);
  state = completed(state, "run-1");
  const run = runTabOf(state, "run-1")!;
  const withBoth = state;
  expect(sessionTabReferenceCount(state, "source")).toBe(2);

  state = reduce(state, { type: "editor-window/detach", tabId: run.id, windowId: "editor-1" });
  expect(sessionTabReferenceCount(state, "source")).toBe(2);
  state = reduce(state, { type: "tab/close", tabId: "source" });
  expect(sessionTabReferenceCount(state, "source")).toBe(1);
  state = reduce(state, { type: "session/editor-requested", sourceTabId: run.id });
  expect(sessionTabReferenceCount(state, "source")).toBe(2);
  const editorId = state.panes[findTabPaneId(state, run.id)!].tabIds.find((id) => state.tabs[id]?.kind === "file")!;
  state = reduce(state, { type: "tab/close", tabId: run.id });
  expect(sessionTabReferenceCount(state, "source")).toBe(1);

  state = reduce(state, { type: "session/close-started", sessionId: "source", tabId: editorId, requestId: "close-source" });
  expect(sessionTabReferenceCount(state, "source")).toBe(1);
  state = reduce(state, { type: "session/close-succeeded", sessionId: "source", tabId: editorId, requestId: "close-source" });
  expect(sessionTabReferenceCount(state, "source")).toBe(0);
  expect(sessionTabReferenceCount(state, "other")).toBe(1);
  // Reading an earlier immutable snapshot must still return its own count.
  expect(sessionTabReferenceCount(withBoth, "source")).toBe(2);
});

test("Session close targets include all its Panes and windows, and live checks reject pending, held and closing Tabs", () => {
  let state = completed(completed(open(), "run-1"), "run-2");
  const first = runTabOf(state, "run-1")!;
  const second = runTabOf(state, "run-2")!;
  state = reduce(state, { type: "editor-window/detach", tabId: second.id, windowId: "editor-1" });
  expect(runsMenuTargets(projectSessionState(state, "source")?.query)).toEqual([first.id, second.id]);
  expect(runTabCanBulkClose(state, second.id)).toBe(true);

  state = acceptRun(submitRun(state, "source", { attemptId: "run-3" }), "source", { runId: "run-3", attemptId: "run-3" });
  expect(runTabCanBulkClose(state, runTabOf(state, "run-3")!.id)).toBe(false);
  expect(runsMenuTargets(projectSessionState(state, "source")?.query)).toEqual([first.id, second.id]);

  const closing = { ...state, sessions: { ...state.sessions, source: {
    ...state.sessions.source, closeRequest: { requestId: "close", tabId: "source" },
  } } };
  expect(runsMenuTargets(projectSessionState(closing, "source")?.query)).toEqual([]);
  expect(runTabCanBulkClose(closing, first.id)).toBe(false);
  expect(reduce(closing, { type: "tab/set-run-pinned", tabId: first.id, pinned: true })).toBe(closing);
  const held = { ...state, tabs: { [first.id]: first } };
  expect(runTabCanBulkClose(held, first.id)).toBe(false);
  expect(runTabCanBulkClose(state, "missing")).toBe(false);
  expect(runTabCanBulkClose(state, "source")).toBe(false);
});

function tab(tabId: string, state: RunState = "succeeded", sessionId = "source", pinned = false) {
  return runTabBinding(tabId, {
    tabId, sessionId, pinned, execution: runExecution({ runId: tabId, state }),
  });
}

test("Run context targets stay in the supplied Pane and Session, count only eligible Runs, and preserve strip order", () => {
  const file = fileTabBinding(mockOverview, { tabId: "file" });
  const tabs: WorkspaceTabBinding[] = [
    file, tab("left"), tab("anchor"), tab("other-session", "failed", "other"),
    tab("right-failed", "failed"), tab("pinned", "canceled", "source", true),
    tab("queued", "queued"), tab("running", "running"), tab("right-canceled", "canceled"),
    { ...tab("closing"), closing: true }, { ...tab("held"), closeHeld: true },
  ];
  const ids = (selection: Parameters<typeof runTabCloseTargets>[1]) => (
    runTabCloseTargets(tabs, selection).map((run) => run.tabId)
  );
  expect(ids({ kind: "other", tabId: "anchor" })).toEqual(["left", "right-failed", "right-canceled"]);
  expect(ids({ kind: "right", tabId: "anchor" })).toEqual(["right-failed", "right-canceled"]);
  expect(ids({ kind: "failedCanceled", sessionId: "source" })).toEqual(["right-failed", "right-canceled"]);
  expect(ids({ kind: "all", sessionId: "source" })).toEqual(["left", "anchor", "right-failed", "right-canceled"]);
  expect(ids({ kind: "other", tabId: "file" })).toEqual([]);
  expect(ids({ kind: "right", tabId: "missing" })).toEqual([]);
  expect(runTabCloseTargets([tab("only", "running")], { kind: "all", sessionId: "source" })).toEqual([]);

  expect(tabs.filter(canBulkCloseTab).map((candidate) => candidate.tabId)).toEqual([
    "file", "left", "anchor", "other-session", "right-failed", "right-canceled",
  ]);
});

test("a batch's scope is its targets plus the Runs it leaves open, and only those are named as kept", () => {
  const file = fileTabBinding(mockOverview, { tabId: "file" });
  const tabs: WorkspaceTabBinding[] = [
    file, tab("ended"), tab("pinned", "failed", "source", true), tab("queued", "queued"), tab("running", "running"),
    { ...tab("held", "canceled"), closeHeld: true }, { ...tab("closing", "failed", "source", true), closing: true },
    tab("foreign-pinned", "failed", "other", true),
  ];
  const ids = (list: readonly { tabId: string }[]) => list.map((candidate) => candidate.tabId);
  for (const selection of [
    { kind: "all", sessionId: "source" }, { kind: "failedCanceled", sessionId: "source" },
    { kind: "other", tabId: "ended" }, { kind: "right", tabId: "ended" },
  ] as const) {
    const scope = runTabCloseScope(tabs, selection);
    const targets = runTabCloseTargets(tabs, selection);
    const kept = runTabsLeftOpen(scope);
    // Nothing in scope is both closed and kept, and only an already closing
    // Tab is neither: it is on its way out without this batch.
    expect(ids(targets).filter((id) => ids(kept).includes(id))).toEqual([]);
    expect(ids(scope).filter((id) => !ids(targets).includes(id) && !ids(kept).includes(id)))
      .toEqual(ids(scope).includes("closing") ? ["closing"] : []);
    expect(ids(scope)).not.toContain("foreign-pinned");
  }
  // Queued, running, pinned and held Runs are left open; File Tabs are never named.
  expect(ids(runTabsLeftOpen(tabs))).toEqual(["pinned", "queued", "running", "held", "foreign-pinned"]);
  expect(ids(runTabsLeftOpen(runTabCloseScope(tabs, { kind: "failedCanceled", sessionId: "source" }))))
    .toEqual(["pinned", "held"]);
});
