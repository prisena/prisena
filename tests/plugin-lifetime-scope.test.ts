import { expect, spyOn, test } from "bun:test";
import { inspectorApi } from "../src/api";
import type { DocumentRowsWindow, InspectionRoute, WorkerPresentationBinding } from "../src/types";
import { offeredRunPages } from "../src/workbench/runPages";
import { WorkbenchPluginLifetimes } from "../src/workbench/pluginLifetimeScope";
import { createInspectionSessionIO } from "../src/workbench/useInspectionSessionIO";
import { createInspectorWorkspaceState, inspectorWorkspaceReducer as reduce } from "../src/workbench/workspaceReducer";
import type { InspectorWorkspaceAction } from "../src/workbench/workspaceReducer";
import type { InspectorWorkspaceState } from "../src/workbench/workspaceState";
import { sessionHasPendingActivity } from "../src/workbench/workspaceSelectors";
import { completeNativeCapabilities } from "./nativeHostFake";
import { mockParquetPluginRun } from "./pluginRunFixtures";
import { mockQueryRun } from "./tabularFixtures";
import { PARQUET_PAGES, mockOverview, parquetDocument, recordedRows } from "./documentFixtures";

/**
 * Frontend leases (ADR-0145): one owner mints Session and Tab leases, a
 * lease ends with its Tab, its Session's epoch or its owner, and no Session
 * read publishes once its lease is gone. The reads are the Workbench's one
 * document I/O, replayed from the recorded Parquet Worker.
 */

const producer: WorkerPresentationBinding = {
  workerGroupId: "prisena.plugin.parquet.v1",
  entryReference: "entry-a",
  epochReference: "entry-a:epoch-1",
};
/** The producer the complete native test directory states. */
const nativeProducer: WorkerPresentationBinding = {
  ...producer,
  entryReference: "worker-entry-test",
  epochReference: "worker-entry-test:1",
};

function opened(sessionId = "session-a", worker = producer): InspectorWorkspaceState {
  return reduce(createInspectorWorkspaceState(), {
    type: "session/opened",
    placement: "current",
    session: {
      overview: { ...mockOverview, sessionId, worker },
      openedAt: "2026-09-24T00:00:00Z",
    },
  });
}

/** One owner over `state`, with the document I/O the application builds. */
function owner(initial: InspectorWorkspaceState) {
  let state = initial;
  const workspaceRef = { get current() { return state; } };
  const lifetimes = new WorkbenchPluginLifetimes(() => state);
  const actions: string[] = [];
  const dispatch = (action: InspectorWorkspaceAction) => {
    actions.push(action.type);
    const next = reduce(state, action);
    if (next === state) return false;
    state = next;
    lifetimes.reconcile();
    return true;
  };
  const io = createInspectionSessionIO({ workspaceRef, dispatch,
    formatFunctions: completeNativeCapabilities(), lifetimes });
  return { io, lifetimes, actions, dispatch, state: () => state };
}

function heldRows() {
  let release!: (value: DocumentRowsWindow) => void;
  const held = new Promise<DocumentRowsWindow>((resolve) => { release = resolve; });
  return { held, release };
}

const LANDING_ROWS = mockOverview.document.pages[0]!.blocks.findIndex((block) => block.type === "rows");

test("one owner mints only exact Session and Tab leases; a Tab move preserves them", () => {
  let state = opened();
  const lifetimes = new WorkbenchPluginLifetimes(() => state);
  const session = lifetimes.acquireSession("session-a");
  const file = lifetimes.acquireTab("session-a", "session-a");
  expect(session?.current()).toBe(true);
  expect(file?.current()).toBe(true);
  expect(Object.isFrozen(file?.producer)).toBe(true);
  expect(lifetimes.acquireSession("unknown")).toBeNull();
  expect(lifetimes.acquireTab("session-a", "unknown")).toBeNull();

  state = reduce(state, { type: "session/opened", placement: "current", session: {
    overview: { ...mockOverview, sessionId: "session-b", worker: producer },
    openedAt: "2026-09-24T00:00:00Z",
  } });
  expect(lifetimes.acquireTab("session-a", "session-b")).toBeNull();
  const other = lifetimes.acquireTab("session-b", "session-b");
  state = reduce(state, { type: "tab/split", tabId: "session-a", targetPaneId: "pane-1", direction: "right" });
  lifetimes.reconcile();
  expect(file?.current()).toBe(true);
  expect(other?.current()).toBe(true);
  file?.release();
  expect(file?.signal.aborted).toBe(true);
  expect(session?.current()).toBe(true);
  expect(other?.current()).toBe(true);
});

test("closing one Tab preserves its peer; Worker loss and epoch replacement abort old leases", () => {
  let state = opened();
  state = reduce(state, { type: "run/started", sessionId: "session-a", tabId: "session-a",
    execution: { sql: "SELECT 1", startedAtMillis: 0, attemptId: "query-1" } });
  state = reduce(state, { type: "run/succeeded", sessionId: "session-a", tabId: "session-a",
    attemptId: "query-1", query: mockParquetPluginRun("job-1") });
  const run = Object.values(state.tabs).find(tab => tab.kind === "run");
  if (!run) throw new Error("Missing Run Tab");
  const lifetimes = new WorkbenchPluginLifetimes(() => state);
  const session = lifetimes.acquireSession("session-a");
  const file = lifetimes.acquireTab("session-a", "session-a");
  const runTab = lifetimes.acquireTab("session-a", run.id);
  state = reduce(state, { type: "tab/close", tabId: "session-a" });
  lifetimes.reconcile();
  expect(file?.signal.aborted).toBe(true);
  expect(runTab?.current()).toBe(true);
  expect(session?.current()).toBe(true);

  const current = state.sessions["session-a"]!;
  state = { ...state, sessions: { ...state.sessions, "session-a": {
    ...current,
    presentation: { state: "lost", entryReference: producer.entryReference,
      epochReference: producer.epochReference, directoryRevision: "2" },
  } } };
  lifetimes.reconcile();
  expect(runTab?.signal.aborted).toBe(true);
  expect(session?.signal.aborted).toBe(true);

  state = opened("session-a", { ...producer, epochReference: "entry-a:epoch-2" });
  const fresh = lifetimes.acquireTab("session-a", "session-a");
  expect(fresh?.current()).toBe(true);
  expect(file?.current()).toBe(false);
  expect(runTab?.current()).toBe(false);
  expect(fresh?.producer?.epochReference).toBe("entry-a:epoch-2");
});

test("File and Run Tabs of one Session keep independent routes", () => {
  let state = opened();
  state = reduce(state, { type: "run/started", sessionId: "session-a", tabId: "session-a",
    execution: { sql: "SELECT 1", startedAtMillis: 0, attemptId: "query-1" } });
  state = reduce(state, { type: "run/succeeded", sessionId: "session-a", tabId: "session-a",
    attemptId: "query-1", query: mockParquetPluginRun("job-1") });
  const run = Object.values(state.tabs).find(tab => tab.kind === "run");
  if (!run) throw new Error("Missing Run Tab");
  const schema: InspectionRoute = { root: "file", file: { kind: "parquetFile", page: { page: "document", pageId: "schema" } } };
  state = reduce(state, { type: "tab/navigate", sourceTabId: "session-a", route: schema });
  state = reduce(state, { type: "tab/navigate", sourceTabId: run.id, route: { root: "run", page: "plans" } });
  const file = state.tabs["session-a"];
  expect(file?.kind === "file" ? file.route : null).toEqual(schema);
  const runTab = state.tabs[run.id];
  expect(runTab?.kind === "run" ? runTab.route : null).toEqual({ root: "run", page: "plans" });
  state = reduce(state, { type: "tab/close", tabId: "session-a" });
  expect(state.sessions["session-a"]).toBeDefined();
  expect(state.tabs[run.id]?.kind).toBe("run");
  const stale = reduce(state, { type: "tab/navigate", sourceTabId: "session-a",
    route: { root: "file", file: { kind: "parquetFile", page: { page: "overview" } } } });
  expect(stale).toBe(state);
});

test("disposing one owner aborts its frontend work without affecting another owner", () => {
  const a = opened();
  const b = opened();
  const ownerA = new WorkbenchPluginLifetimes(() => a);
  const ownerB = new WorkbenchPluginLifetimes(() => b);
  const leaseA = ownerA.acquireTab("session-a", "session-a");
  const leaseB = ownerB.acquireTab("session-a", "session-a");
  ownerA.dispose();
  expect(leaseA?.signal.aborted).toBe(true);
  expect(ownerA.acquireSession("session-a")).toBeNull();
  expect(leaseB?.current()).toBe(true);
  ownerB.dispose();
  expect(leaseB?.signal.aborted).toBe(true);
});

test("StrictMode effect cleanup revokes old work and a remount can mint fresh work", () => {
  const state = opened();
  const lifetimes = new WorkbenchPluginLifetimes(() => state);
  const beforeCleanup = lifetimes.acquireTab("session-a", "session-a");
  expect(beforeCleanup?.current()).toBe(true);

  lifetimes.deactivate();
  expect(beforeCleanup?.signal.aborted).toBe(true);
  expect(lifetimes.acquireTab("session-a", "session-a")).toBeNull();
  lifetimes.activate();
  const afterRemount = lifetimes.acquireTab("session-a", "session-a");
  expect(afterRemount?.current()).toBe(true);
  expect(beforeCleanup?.current()).toBe(false);

  lifetimes.deactivate();
  expect(afterRemount?.signal.aborted).toBe(true);
  lifetimes.dispose();
  lifetimes.activate();
  expect(lifetimes.acquireTab("session-a", "session-a")).toBeNull();
});

test("owner cleanup drops an in-flight Preview read and a new setup admits a fresh one", async () => {
  const o = owner(opened("session-a", nativeProducer));
  const first = heldRows();
  const rowsSpy = spyOn(inspectorApi, "readDocumentRows").mockImplementation(async () => first.held);
  try {
    const stale = o.io.readPreview("session-a", "session-a", "overview", { kind: "block", blockIndex: LANDING_ROWS }, 0);
    await Promise.resolve();
    expect(rowsSpy).toHaveBeenCalledTimes(1);
    expect(rowsSpy).toHaveBeenCalledWith("session-a", PARQUET_PAGES.filePreview, 0, 50);
    o.lifetimes.deactivate();
    first.release(recordedRows(parquetDocument, PARQUET_PAGES.filePreview, 0, 50));
    await stale;
    expect(o.actions).not.toContain("document/preview-loaded");

    o.lifetimes.activate();
    rowsSpy.mockImplementation(async () => recordedRows(parquetDocument, PARQUET_PAGES.filePreview, 50, 50));
    await o.io.readPreview("session-a", "session-a", "overview", { kind: "block", blockIndex: LANDING_ROWS }, 50);
    expect(o.actions).toContain("document/preview-loaded");
  } finally {
    rowsSpy.mockRestore();
    o.lifetimes.dispose();
  }
});

test("a delayed Preview read cannot publish after its exact Worker epoch is lost", async () => {
  const o = owner(opened("session-a", nativeProducer));
  const held = heldRows();
  const rowsSpy = spyOn(inspectorApi, "readDocumentRows").mockImplementation(async () => held.held);
  try {
    const pending = o.io.readPreview("session-a", "session-a", "overview", { kind: "block", blockIndex: LANDING_ROWS }, 0);
    await Promise.resolve();
    expect(sessionHasPendingActivity(o.state(), "session-a")).toBe(true);
    o.dispatch({ type: "workers/directory-applied", directoryRevision: "2",
      workers: [{ entryReference: nativeProducer.entryReference, epochReference: "worker-entry-test:2", status: "ready" }] });
    held.release(recordedRows(parquetDocument, PARQUET_PAGES.filePreview, 0, 50));
    await pending;
    expect(o.actions).not.toContain("document/preview-loaded");
    expect(o.state().sessions["session-a"]?.presentation.state).toBe("lost");
    // A lost Session keeps nothing pending and admits no new read.
    const tab = o.state().tabs["session-a"];
    expect(tab?.kind === "file" ? tab.preview : undefined).toBeNull();
    await o.io.readPreview("session-a", "session-a", "overview", { kind: "block", blockIndex: LANDING_ROWS }, 0);
    expect(rowsSpy).toHaveBeenCalledTimes(1);
  } finally {
    rowsSpy.mockRestore();
    o.lifetimes.dispose();
  }
});

test("a delayed page projection cannot publish into a closed File Tab's Session", async () => {
  let state = opened("session-a", nativeProducer);
  state = reduce(state, { type: "run/started", sessionId: "session-a", tabId: "session-a",
    execution: { sql: "SELECT 1", startedAtMillis: 0, attemptId: "query-1" } });
  state = reduce(state, { type: "run/succeeded", sessionId: "session-a", tabId: "session-a",
    attemptId: "query-1", query: mockParquetPluginRun("job-1") });
  const o = owner(state);
  let release!: (value: unknown) => void;
  const held = new Promise<unknown>((resolve) => { release = resolve; });
  const pageSpy = spyOn(inspectorApi, "readDocumentOperation").mockImplementation(async () => held);
  try {
    const pending = o.io.loadDocumentPage("session-a", "schema");
    await Promise.resolve();
    expect(pageSpy).toHaveBeenCalledTimes(1);
    // The Run Tab keeps the Session; its File Tab closes, and the Session's
    // later close ends the page's lease.
    o.dispatch({ type: "tab/close", tabId: "session-a" });
    o.lifetimes.dispose();
    release(parquetDocument.projection(PARQUET_PAGES.schema));
    await pending;
    expect(o.actions).not.toContain("document/page-loaded");
    expect(o.state().tabs["session-a"]).toBeUndefined();
  } finally {
    pageSpy.mockRestore();
  }
});

test("a Run Tab starts on the shared Summary and refuses pages its Run does not offer", () => {
  let state = opened();
  state = reduce(state, { type: "run/started", sessionId: "session-a", tabId: "session-a",
    execution: { sql: "SELECT 1", startedAtMillis: 0, attemptId: "query-private" } });
  state = reduce(state, { type: "run/succeeded", sessionId: "session-a", tabId: "session-a",
    attemptId: "query-private", query: mockParquetPluginRun("job-private") });
  const run = Object.values(state.tabs).find(tab => tab.kind === "run");
  if (!run) throw new Error("Missing Run Tab");
  expect(run.route).toEqual({ root: "run", page: "summary" });
  // A retired plugin-private Run route is not an address any Run offers.
  const retired = { root: "run", page: "plugin", providerId: producer.workerGroupId,
    key: "plans" } as unknown as InspectionRoute;
  expect(reduce(state, { type: "tab/navigate", sourceTabId: run.id, route: retired })).toBe(state);
  state = reduce(state, { type: "tab/navigate", sourceTabId: run.id,
    route: { root: "run", page: "plans" } });
  const navigated = state.tabs[run.id];
  if (navigated?.kind !== "run") throw new Error("Missing navigated Run Tab");
  expect(navigated.route).toEqual({ root: "run", page: "plans" });
});

test("a Run without retained Plan or Arrow evidence offers only its Summary page", () => {
  let state = opened();
  state = reduce(state, { type: "run/started", sessionId: "session-a", tabId: "session-a",
    execution: { sql: "SELECT 1", startedAtMillis: 0, attemptId: "query-bounded" } });
  state = reduce(state, { type: "run/succeeded", sessionId: "session-a", tabId: "session-a",
    attemptId: "query-bounded", query: mockParquetPluginRun("job-bounded", {
      planEvidence: { ...mockQueryRun.planEvidence, artifacts: [] },
      batches: [], totalBatches: 0 }) });
  const run = Object.values(state.tabs).find(tab => tab.kind === "run");
  if (!run || run.kind !== "run") throw new Error("Missing bounded Run Tab");
  expect(offeredRunPages(run.run)).toEqual(["summary"]);
  expect(run.route).toEqual({ root: "run", page: "summary" });
  for (const page of ["plans", "arrow"] as const) {
    expect(reduce(state, { type: "tab/navigate", sourceTabId: run.id,
      route: { root: "run", page } })).toBe(state);
  }
  // Results opens the Run Result Tool and is always addressable.
  const results = reduce(state, { type: "tab/navigate", sourceTabId: run.id,
    route: { root: "run", page: "results" } }).tabs[run.id];
  expect(results?.kind === "run" ? results.route : null).toEqual({ root: "run", page: "results" });
});

test("a File Tab refuses a page its Session's document neither lists nor opened", () => {
  const state = opened();
  const unknown: InspectionRoute = { root: "file",
    file: { kind: "parquetFile", page: { page: "document", pageId: "row-group:99" } } };
  const navigated = reduce(state, { type: "tab/navigate", sourceTabId: "session-a", route: unknown }).tabs["session-a"];
  // The route lands on the document's landing page instead.
  expect(navigated?.kind === "file" ? navigated.route : null)
    .toEqual({ root: "file", file: { kind: "parquetFile", page: { page: "overview" } } });
});
