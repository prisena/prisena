import { operationFailureFromError } from "../src/api/operationFailure";
import { describe, expect, test } from "bun:test";
import type { DocumentPageDescriptor, InspectionRoute, NavigationLocation } from "../src/types";
import { createInspectorWorkspaceState, inspectorWorkspaceReducer as reduce } from "../src/workbench/workspaceReducer";
import { activeWorkspaceNavigationLocation, workspaceNavigationLocation, workspaceNavigationTarget } from "../src/workbench/workspaceNavigation";
import { sameNavigationLocation } from "../src/workbench/navigationHistory";
import { findTabPaneId, sessionTabReferenceCount } from "../src/workbench/workspaceSelectors";
import { MAX_SESSION_DEFERRED_PAGES } from "../src/workbench/documentState";
import type { InspectorWorkspaceState } from "../src/workbench/workspaceState";
import { mockOverview } from "./documentFixtures";
import { parquetPageRoute } from "./sessionFixtures";
import { mockQueryRun } from "./tabularFixtures";
import { generationJob } from "./generationFixtures";
import { acceptRun, submitRun, succeedRun } from "./runFixtures";

function open(state: InspectorWorkspaceState, id: string, request?: string) {
  return reduce(state, { type: "session/opened", openRequestId: request, placement: "current",
    session: { overview: { ...mockOverview, sessionId: id }, openedAt: mockOverview.modifiedAt } });
}
function files(...ids: string[]) { return ids.reduce((state, id) => open(state, id), createInspectorWorkspaceState()); }
function activate(state: InspectorWorkspaceState, id: string) {
  return reduce(state, { type: "tab/activate", paneId: findTabPaneId(state, id)!, tabId: id });
}
function navigate(state: InspectorWorkspaceState, id: string, route: InspectionRoute) {
  return reduce(state, { type: "tab/navigate", sourceTabId: id, route });
}
function startReplay(state: InspectorWorkspaceState, targetIndex: number) {
  return reduce(state, { type: "navigation/replay-started", targetIndex, target: state.navigation.history.entries[targetIndex] });
}
function replay(state: InspectorWorkspaceState, targetIndex: number) {
  const started = startReplay(state, targetIndex);
  const pending = started.navigation.pendingReplay;
  if (!pending) throw new Error("replay was refused");
  return reduce(started, { type: "navigation/replay-committed", intent: pending.intent });
}
function close(state: InspectorWorkspaceState, tabId: string) {
  const tab = state.tabs[tabId];
  if (tab.kind !== "file" && tab.kind !== "run") return reduce(state, { type: "tab/close", tabId });
  if (sessionTabReferenceCount(state, tab.sessionId) > 1) return reduce(state, { type: "tab/close", tabId });
  const started = reduce(state, { type: "session/close-started", sessionId: tab.sessionId, tabId, requestId: "close" });
  return reduce(started, { type: "session/close-succeeded", sessionId: tab.sessionId, tabId, requestId: "close" });
}
const ids = (state: InspectorWorkspaceState) => state.navigation.history.entries.map(location => location.tabId);
const active = (state: InspectorWorkspaceState) => activeWorkspaceNavigationLocation(state)?.tabId;
const schema = parquetPageRoute("schema");
function startQuery(state: InspectorWorkspaceState, tabId: string, attemptId = "attempt") {
  return submitRun(state, tabId, { attemptId, sql: "select * from data", submittedAtMillis: 1 });
}
/** Acceptance opens the Run's Tab, which may present it; success fills it. */
function succeed(state: InspectorWorkspaceState, tabId: string, runId = "run-1", attemptId = "attempt") {
  return succeedRun(acceptRun(state, tabId, { attemptId, runId }), tabId, { ...mockQueryRun, runId }, { attemptId });
}
function descriptor(id: string): DocumentPageDescriptor {
  return { id, title: id, breadcrumbs: [], load: { functionId: "project_document", request: { page: id } } };
}

describe("Workspace-owned navigation", () => {
  test("seeds one current anchor without making the seeded Run another visit", () => {
    const state = createInspectorWorkspaceState(mockOverview, mockQueryRun, [], "2026-10-22T00:00:00.000Z");
    expect(ids(state)).toEqual([mockOverview.sessionId]);
    expect(state.navigation.history.cursor).toBe(0);
    expect(Object.values(state.tabs).filter(tab => tab.kind === "run")).toHaveLength(1);
  });

  test("replays exact Tabs and pages without acquiring Sessions or adding visits", () => {
    let state = files("A");
    state = navigate(state, "A", schema);
    state = open(state, "B");
    const sessions = state.sessions;
    const references = sessionTabReferenceCount(state, "A");
    state = replay(state, 1);
    expect(active(state)).toBe("A");
    expect(workspaceNavigationLocation(state, "A")).toMatchObject({ route: schema });
    expect(state.sessions).toBe(sessions);
    expect(sessionTabReferenceCount(state, "A")).toBe(references);
    expect(ids(state)).toEqual(["A", "A", "B"]);
    state = replay(state, 2);
    expect(active(state)).toBe("B");
    expect(state.navigation.history.cursor).toBe(2);
  });

  test("a new visit after Back drops forward while a duplicate click keeps it", () => {
    let state = replay(files("A", "B", "C"), 1);
    const version = state.navigation.intentVersion;
    state = activate(state, "B");
    expect(ids(state)).toEqual(["A", "B", "C"]);
    expect(state.navigation.intentVersion).toBe(version);
    state = open(state, "D");
    expect(ids(state)).toEqual(["A", "B", "D"]);
  });

  test("closing C falls back to B with Back to A; closing B after Back keeps Forward to C", () => {
    const initial = files("A", "B", "C");
    const closedLast = close(initial, "C");
    expect(ids(closedLast)).toEqual(["A", "B"]);
    expect(active(replay(closedLast, 0))).toBe("A");
    // Arrange order separately from visits: closing B uses the remaining A as
    // its automatic neighbor, while C remains a valid forward destination.
    let back = reduce(initial, { type: "tab/move", tabId: "C", targetPaneId: "pane-1", targetIndex: 0 });
    back = replay(back, 1);
    const closedBack = close(back, "B");
    expect(active(closedBack)).toBe("A");
    expect(ids(closedBack)).toEqual(["A", "C"]);
    expect(closedBack.navigation.history.cursor).toBe(0);
    expect(active(replay(closedBack, 1))).toBe("C");
  });

  test("reordering keeps the forward branch and never appends a visit", () => {
    let state = replay(files("A", "B", "C"), 1);
    state = reduce(state, { type: "tab/move", tabId: "B", targetPaneId: "pane-1", targetIndex: 0 });
    expect(ids(state)).toEqual(["A", "B", "C"]);
    expect(state.navigation.history.cursor).toBe(1);
    expect(active(replay(state, 2))).toBe("C");
  });

  test("closing has temporary reachability until native close succeeds, and failure preserves history", () => {
    const initial = files("A", "B");
    const target = initial.navigation.history.entries[0];
    const closing = reduce(initial, { type: "session/close-started", sessionId: "A", tabId: "A", requestId: "close-A" });
    expect(workspaceNavigationTarget(closing, target).status).toBe("blocked");
    expect(ids(closing)).toEqual(["A", "B"]);
    expect(startReplay(closing, 0)).toBe(closing);
    const failed = reduce(closing, { type: "session/close-failed", sessionId: "A", tabId: "A", requestId: "close-A", error: "busy" });
    expect(workspaceNavigationTarget(failed, target).status).toBe("ready");
    expect(active(replay(failed, 0))).toBe("A");
  });

  test("emptying a Workspace removes the last position without holding its Session", () => {
    const state = close(files("A"), "A");
    expect(state.navigation.history).toEqual({ entries: [], cursor: -1 });
    expect(state.sessions).toEqual({});
  });

  test("history follows a moved Tab's current Pane and window without saving layout", () => {
    let state = files("A", "B");
    const history = state.navigation.history;
    state = reduce(state, { type: "editor-window/detach", tabId: "A", windowId: "other" });
    expect(state.navigation.history.entries.length).toBeLessThanOrEqual(history.entries.length);
    const target = workspaceNavigationLocation(state, "B")!;
    expect(workspaceNavigationTarget(state, target)).toMatchObject({ status: "ready", windowId: null });
    state = reduce(state, { type: "editor-window/focus", windowId: null });
    const toA = state.navigation.history.entries.findIndex(location => location.tabId === "A");
    state = replay(state, toA);
    expect(workspaceNavigationTarget(state, workspaceNavigationLocation(state, "A")!)).toMatchObject({ status: "ready", windowId: "other" });
    expect(state.editorWindows.other).toBeDefined();
    expect(state.sessions).toHaveProperty("A");
  });

  test("an empty focused main window keeps the Workspace history and can replay its last anchor", () => {
    let state = reduce(files("A"), { type: "editor-window/detach", tabId: "A", windowId: "other" });
    state = reduce(state, { type: "editor-window/focus", windowId: null });
    expect(activeWorkspaceNavigationLocation(state)).toBeNull();
    expect(ids(state)).toEqual(["A"]);
    expect(state.navigation.history.cursor).toBe(0);
    state = replay(state, 0);
    expect(active(state)).toBe("A");
    expect(workspaceNavigationTarget(state, state.navigation.history.entries[0])).toMatchObject({ windowId: "other" });
  });

  test("generation progress is never a visit and replay activates its current snapshot", () => {
    let state = reduce(files("A"), { type: "generation/tab-opened", paneId: "pane-1", snapshot: generationJob("preparing") });
    const history = state.navigation.history;
    state = reduce(state, { type: "generation/tab-synced", snapshot: generationJob("completed") });
    expect(state.navigation.history).toBe(history);
    state = activate(state, "A");
    state = replay(state, 1);
    expect(state.tabs[active(state)!]).toMatchObject({ kind: "generation", snapshot: { phase: "completed" } });
  });

  test("ordinary data, SQL, scroll and errors do not create visits", () => {
    const initial = files("A");
    let state = reduce(initial, { type: "session/set-query-draft", sessionId: "A", sql: "new sql" });
    state = reduce(state, { type: "session/set-scroll", sessionId: "A", route: schema, top: 42, left: 0 });
    state = reduce(state, { type: "workspace/set-error", error: "example" });
    expect(state.navigation).toBe(initial.navigation);
  });
});

describe("Opening identity resolution", () => {
  test("fresh publication replaces visited Opening positions without pulling a background completion forward", () => {
    let state = reduce(files("A"), { type: "workspace/open-started", openRequestId: "request" });
    state = activate(state, "A");
    const cursor = state.navigation.history.cursor;
    state = open(state, "B", "request");
    expect(ids(state)).toEqual(["A", "B", "A"]);
    expect(state.navigation.history.cursor).toBe(cursor);
    expect(active(state)).toBe("A");
    expect(state.navigation.openIntents).toEqual({});
    const published = state;
    expect(open(state, "late", "request")).toBe(published);
  });

  test("existing publication maps to the retained File route and merges repeated positions", () => {
    let state = navigate(files("A"), "A", schema);
    state = reduce(state, { type: "workspace/open-started", openRequestId: "request" });
    state = reduce(state, { type: "workspace/open-resolved-existing", openRequestId: "request", targetTabId: "A" });
    expect(ids(state)).toEqual(["A", "A"]);
    expect(state.navigation.history.cursor).toBe(1);
    expect(state.navigation.history.entries[1]).toMatchObject({ route: schema });
    expect(active(state)).toBe("A");
    expect(state.openAttempts).toEqual({});
    expect(Object.keys(state.sessions)).toEqual(["A"]);
  });

  test("background existing resolution keeps the newer Tab selected while mapping its visited placeholder", () => {
    let state = files("A", "B");
    state = reduce(state, { type: "workspace/open-started", openRequestId: "request" });
    state = activate(state, "B");
    const cursor = state.navigation.history.cursor;
    state = reduce(state, { type: "workspace/open-resolved-existing", openRequestId: "request", targetTabId: "A" });
    expect(ids(state)).toEqual(["A", "B", "A", "B"]);
    expect(state.navigation.history.cursor).toBe(cursor);
    expect(active(state)).toBe("B");
  });

  test("returning to an Opening does not restore its old cross-Pane existing-File focus intent", () => {
    let state = files("A", "B");
    state = reduce(state, { type: "tab/split", tabId: "A", targetPaneId: "pane-1", direction: "right" });
    state = activate(state, "B");
    state = reduce(state, { type: "workspace/open-started", openRequestId: "request" });
    const originalIntent = state.navigation.openIntents.request;
    state = activate(activate(state, "B"), "opening-request");
    expect(state.navigation.intentVersion).toBeGreaterThan(originalIntent);
    state = reduce(state, { type: "workspace/open-resolved-existing", openRequestId: "request", targetTabId: "A" });
    expect(active(state)).toBe("B");
    expect(state.activePaneId).toBe("pane-1");
    expect(ids(state)).toEqual(["A", "B", "A", "B"]);
    expect(state.navigation.history.cursor).toBe(3);
    expect(state.tabs["opening-request"]).toBeUndefined();
    expect(findTabPaneId(state, "A")).toBe("pane-2");
  });

  test("Retry retains Opening identity, records no retry visit, and rejects the old completion", () => {
    let state = reduce(files("A"), { type: "workspace/open-started", openRequestId: "old" });
    state = reduce(state, { type: "workspace/open-failed", openRequestId: "old", error: operationFailureFromError("failed") });
    const history = state.navigation.history;
    state = reduce(state, { type: "workspace/open-started", openRequestId: "new", replaceTabId: "opening-old" });
    expect(state.navigation.history).toBe(history);
    expect(open(state, "late", "old")).toBe(state);
    state = open(state, "B", "new");
    expect(ids(state)).toEqual(["A", "B"]);
    expect(active(state)).toBe("B");
  });

  test("cancel drain preserves the Opening until terminal cancellation, then prunes it", () => {
    let state = reduce(files("A"), { type: "workspace/open-started", openRequestId: "request" });
    const history = state.navigation.history;
    state = reduce(state, { type: "workspace/open-cancel-requested", openRequestId: "request", close: true });
    expect(state.navigation.history).toBe(history);
    expect(state.tabs["opening-request"]).toBeDefined();
    state = reduce(state, { type: "workspace/open-cancelled", openRequestId: "request" });
    expect(ids(state)).toEqual(["A"]);
    expect(active(state)).toBe("A");
    expect(open(state, "late", "request")).toBe(state);
  });

  test("Reopen replaces only the lost Tab, without remapping its old Session locations", () => {
    let state = navigate(files("A"), "A", schema);
    state = open(state, "B");
    state = { ...state, sessions: { ...state.sessions, A: { ...state.sessions.A,
      presentation: { state: "lost", entryReference: "worker", epochReference: "epoch", directoryRevision: "lost" },
    } } };
    state = activate(state, "A");
    state = reduce(state, { type: "workspace/open-started", openRequestId: "reopen", replaceTabId: "A" });
    expect(ids(state)).not.toContain("A");
    state = open(state, "new-A", "reopen");
    expect(ids(state)).toEqual(["B", "new-A"]);
    expect(state.navigation.history.entries.filter(location => location.kind === "file" && location.sessionId === "new-A")).toHaveLength(1);
  });

  test("publication cannot recreate a forward branch removed by a newer visit", () => {
    let state = reduce(files("A"), { type: "workspace/open-started", openRequestId: "request" });
    state = replay(state, 0);
    state = open(state, "B");
    expect(ids(state)).toEqual(["A", "B"]);
    state = open(state, "C", "request");
    expect(ids(state)).toEqual(["A", "B"]);
    expect(active(state)).toBe("B");
    expect(state.tabs.C).toBeDefined();
  });
});

describe("latest presentation intent", () => {
  test("an uninterrupted Query presents and records its immutable Run", () => {
    const state = succeed(startQuery(navigate(files("A"), "A", { root: "query" }), "A"), "A");
    expect(activeWorkspaceNavigationLocation(state)).toMatchObject({ kind: "run", runId: "run-1" });
    expect(state.navigation.history.entries.at(-1)).toEqual(activeWorkspaceNavigationLocation(state)!);
    expect(state.navigation.queryIntents).toEqual({});
  });

  test("leaving and returning during Query still prevents a late success from stealing the Tab", () => {
    let state = activate(files("A", "B"), "A");
    state = startQuery(state, "A");
    state = activate(activate(state, "B"), "A");
    const history = state.navigation.history;
    state = succeed(state, "A");
    expect(active(state)).toBe("A");
    expect(state.navigation.history).toBe(history);
    expect(state.sessions.A.runs.at(-1)?.runId).toBe("run-1");
    expect(Object.values(state.tabs).filter(tab => tab.kind === "run")).toHaveLength(1);
  });

  test.each(["failed", "canceled"] as const)("late Query %s preserves the newer File route", terminal => {
    let state = startQuery(navigate(files("A"), "A", { root: "query" }), "A");
    state = navigate(state, "A", schema);
    const history = state.navigation.history;
    state = terminal === "failed"
      ? reduce(state, { type: "run/failed", sessionId: "A", attemptId: "attempt", error: operationFailureFromError("failed"), endedAtMillis: null })
      : reduce(state, { type: "run/canceled", sessionId: "A", attemptId: "attempt", endedAtMillis: null });
    expect(workspaceNavigationLocation(state, "A")).toMatchObject({ route: schema });
    expect(state.navigation.history).toBe(history);
    expect(state.navigation.queryIntents).toEqual({});
  });

  test("same-location clicks and passive data leave the running Query presentation intent intact", () => {
    let state = startQuery(files("A"), "A");
    state = activate(state, "A");
    state = reduce(state, { type: "session/set-query-draft", sessionId: "A", sql: "changed" });
    state = succeed(state, "A");
    expect(activeWorkspaceNavigationLocation(state)?.kind).toBe("run");
  });

  test("a dedicated replay intent invalidates an earlier Query even after replay aborts", () => {
    let state = startQuery(activate(files("A", "B"), "A"), "A");
    state = startReplay(state, 1);
    const intent = state.navigation.pendingReplay!.intent;
    state = reduce(state, { type: "navigation/replay-aborted", intent });
    state = succeed(state, "A");
    expect(active(state)).toBe("A");
  });

  test("two old Run locations remain distinct from the latest pointer", () => {
    let state = succeed(startQuery(files("A"), "A"), "A", "old");
    const old = activeWorkspaceNavigationLocation(state)!;
    state = activate(state, "A");
    state = succeed(startQuery(state, "A", "second"), "A", "latest", "second");
    const index = state.navigation.history.entries.findIndex(location => sameNavigationLocation(location, old));
    state = replay(state, index);
    expect(activeWorkspaceNavigationLocation(state)).toEqual(old);
    expect(state.sessions.A.runs.at(-1)?.runId).toBe("latest");
    const wrong = { ...old, runId: "latest" } as NavigationLocation;
    expect(workspaceNavigationTarget(state, wrong).status).toBe("missing");
  });
});

describe("atomic replay admission", () => {
  test("a click on the current Tab cancels a pending replay without adding a position", () => {
    let state = startReplay(files("A", "B"), 0);
    const intent = state.navigation.pendingReplay!.intent;
    const history = state.navigation.history;
    state = activate(state, "B");
    expect(state.navigation.history).toBe(history);
    expect(state.navigation.pendingReplay).toBeNull();
    expect(reduce(state, { type: "navigation/replay-committed", intent })).toBe(state);
  });

  test("tagged replay focus and unrelated progress do not record or invalidate an interim location", () => {
    let state = files("A", "B");
    state = reduce(state, { type: "editor-window/detach", tabId: "A", windowId: "other" });
    state = reduce(state, { type: "editor-window/focus", windowId: null });
    const index = state.navigation.history.entries.findIndex(location => location.tabId === "A");
    state = startReplay(state, index);
    const pending = state.navigation.pendingReplay!;
    const history = state.navigation.history;
    state = reduce(state, { type: "editor-window/focus", windowId: "other", navigationOrigin: { replayIntent: pending.intent } });
    state = reduce(state, { type: "session/set-query-draft", sessionId: "B", sql: "changed" });
    expect(state.navigation.pendingReplay).toEqual(pending);
    expect(state.navigation.history).toBe(history);
    state = reduce(state, { type: "navigation/replay-committed", intent: pending.intent });
    expect(active(state)).toBe("A");
    expect(state.navigation.history.cursor).toBe(index);
  });

  test("a newer request fences a stale commit and a stale focus callback", () => {
    let state = startReplay(files("A", "B", "C"), 1);
    const old = state.navigation.pendingReplay!.intent;
    state = startReplay(state, 0);
    const current = state.navigation.pendingReplay!.intent;
    expect(reduce(state, { type: "navigation/replay-committed", intent: old })).toBe(state);
    expect(reduce(state, { type: "tab/activate", paneId: "pane-1", tabId: "B", navigationOrigin: { replayIntent: old } })).toBe(state);
    state = reduce(state, { type: "navigation/replay-committed", intent: current });
    expect(active(state)).toBe("A");
  });

  test("moving the pending target invalidates its old placement intent", () => {
    let state = startReplay(files("A", "B"), 0);
    const intent = state.navigation.pendingReplay!.intent;
    state = reduce(state, { type: "editor-window/detach", tabId: "A", windowId: "other" });
    expect(state.navigation.pendingReplay).toBeNull();
    expect(reduce(state, { type: "navigation/replay-committed", intent })).toBe(state);
  });

  test("abort does not advance the cursor, and an out-of-range target is refused", () => {
    const initial = files("A", "B");
    expect(reduce(initial, { type: "navigation/replay-started", targetIndex: 50, target: initial.navigation.history.entries[0] })).toBe(initial);
    let state = startReplay(initial, 0);
    state = reduce(state, { type: "navigation/replay-aborted", intent: state.navigation.pendingReplay!.intent });
    expect(state.navigation.history).toBe(initial.navigation.history);
    expect(active(state)).toBe("B");
  });

  test("commit revalidates lost-state route admission instead of committing a landing fallback", () => {
    let state = navigate(files("A"), "A", schema);
    state = open(state, "B");
    state = startReplay(state, 0);
    const intent = state.navigation.pendingReplay!.intent;
    state = { ...state, sessions: { ...state.sessions, A: { ...state.sessions.A,
      presentation: { state: "lost", entryReference: "worker", epochReference: "epoch", directoryRevision: "lost" },
    } } };
    expect(reduce(state, { type: "navigation/replay-committed", intent })).toBe(state);
    expect(active(state)).toBe("B");
    expect(workspaceNavigationLocation(state, "A")).toMatchObject({ route: schema });
  });

  test("lost Files keep delivered-current activation, refusing a different route without pruning it", () => {
    let state = navigate(files("A"), "A", schema);
    state = open(state, "B");
    state = { ...state, sessions: { ...state.sessions, A: { ...state.sessions.A,
      presentation: { state: "lost", entryReference: "worker", epochReference: "epoch", directoryRevision: "lost" },
    } } };
    expect(workspaceNavigationTarget(state, state.navigation.history.entries[0]).status).toBe("blocked");
    expect(workspaceNavigationTarget(state, state.navigation.history.entries[1]).status).toBe("ready");
    state = reduce(state, { type: "workspace/set-error", error: "example" });
    expect(ids(state)).toEqual(["A", "A", "B"]);
    expect(startReplay(state, 0)).toBe(state);
    expect(active(replay(state, 1))).toBe("A");
  });

  test("unknown deferred pages are permanently pruned, never normalized to Overview", () => {
    let state = files("A");
    state = reduce(state, { type: "document/descriptor-recorded", sessionId: "A", descriptor: descriptor("deferred-0") });
    state = navigate(state, "A", parquetPageRoute("deferred-0"));
    const target = state.navigation.history.entries.at(-1)!;
    state = navigate(state, "A", { root: "query" });
    for (let i = 1; i <= MAX_SESSION_DEFERRED_PAGES; i++) {
      state = reduce(state, { type: "document/descriptor-recorded", sessionId: "A", descriptor: descriptor(`deferred-${i}`) });
    }
    expect(state.sessions.A.document.descriptors["deferred-0"]).toBeUndefined();
    expect(workspaceNavigationTarget(state, target).status).toBe("missing");
    expect(state.navigation.history.entries.some(location => sameNavigationLocation(location, target))).toBe(false);
    expect(workspaceNavigationLocation(state, "A")).toMatchObject({ route: { root: "query" } });
  });
});
