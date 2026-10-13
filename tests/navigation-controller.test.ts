import { afterEach, describe, expect, mock, spyOn, test } from "bun:test";
import { inspectorApi } from "../src/api";
import { createFormatCapabilitiesFromDirectory, type FormatCapabilities } from "../src/formats/frontend";
import type { DocumentOperationRef, NavigationLocation, WorkerPresentationBinding } from "../src/types";
import {
  createNavigationController,
  navigationChoiceLabel,
  navigationTargetIsReachable,
  nextNavigationChoice,
  type NavigationInputSource,
} from "../src/workbench/navigationController";
import { createInspectorWorkspaceState, inspectorWorkspaceReducer as reduce, type InspectorWorkspaceAction } from "../src/workbench/workspaceReducer";
import { reduceWorkspaceAction } from "../src/workbench/useWorkspaceReducer";
import { createInspectionSessionIO } from "../src/workbench/useInspectionSessionIO";
import { activeWorkspaceNavigationLocation, workspaceNavigationLocation } from "../src/workbench/workspaceNavigation";
import type { InspectorWorkspaceState } from "../src/workbench/workspaceState";
import { mockOverview, PARQUET_PAGES, parquetDocument } from "./documentFixtures";
import { ENTRY, EPOCH, PARQUET_PROVIDER, directoryWire, failedWorkerWire } from "./formatCapabilityFixtures";
import { completeNativeCapabilities } from "./nativeHostFake";
import { twoParquetPluginStore } from "./pluginRunFixtures";
import { parquetPageRoute } from "./sessionFixtures";
import { mockQueryRun } from "./tabularFixtures";

const producer: WorkerPresentationBinding = { workerGroupId: PARQUET_PROVIDER, entryReference: ENTRY, epochReference: EPOCH };
const complete = completeNativeCapabilities();
const unavailable = createFormatCapabilitiesFromDirectory(directoryWire({}, [failedWorkerWire()]));
type Dependencies = Parameters<typeof createNavigationController>[0];

function opened(state: InspectorWorkspaceState, id: string, worker: WorkerPresentationBinding | null = null) {
  return reduce(state, { type: "session/opened", placement: "current", session: {
    overview: { ...mockOverview, sessionId: id, ...(worker ? { worker } : {}) }, openedAt: mockOverview.modifiedAt,
    queryDraft: "SELECT * FROM data",
  } });
}
function files(...ids: string[]) { return ids.reduce((state, id) => opened(state, id), createInspectorWorkspaceState()); }
function crossWindow() {
  let state = reduce(files("A", "B"), { type: "editor-window/detach", tabId: "A", windowId: "other" });
  state = reduce(state, { type: "editor-window/focus", windowId: null });
  return state;
}
function location(state: InspectorWorkspaceState, id: string): NavigationLocation {
  const target = workspaceNavigationLocation(state, id);
  if (!target) throw new Error(`No location for ${id}`);
  return target;
}
/** A previous visit can name an earlier page than the Tab currently displays. */
function history(state: InspectorWorkspaceState, entries: readonly NavigationLocation[], cursor = entries.length - 1) {
  return { ...state, navigation: { ...state.navigation, history: { entries, cursor } } };
}
function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason: Error) => void;
  const promise = new Promise<T>((yes, no) => { resolve = yes; reject = no; });
  return { promise, resolve, reject };
}
function harness(initial: InspectorWorkspaceState, options: {
  capabilities?: FormatCapabilities;
  focusWindow?: Dependencies["focusWindow"];
  ensureRouteData?: Dependencies["ensureRouteData"];
  committed?: Dependencies["committed"];
} = {}) {
  const ref = { current: initial };
  const capabilities = { current: options.capabilities ?? complete };
  const actions: InspectorWorkspaceAction[] = [];
  const order: string[] = [];
  const dispatch = (action: InspectorWorkspaceAction) => {
    actions.push(action);
    const result = reduceWorkspaceAction(ref.current, action);
    if (result.accepted) ref.current = result.state;
    return result.accepted;
  };
  const focusWindow = mock((id: string | null, isCurrent: () => boolean) => {
    order.push("focus");
    return options.focusWindow ? options.focusWindow(id, isCurrent) : Promise.resolve(true);
  });
  const ensureRouteData = mock(async (sessionId: string, route: Parameters<Dependencies["ensureRouteData"]>[1]) => {
    order.push("ensure");
    await options.ensureRouteData?.(sessionId, route);
  });
  const committed = mock((target: NavigationLocation, intent: number, source: NavigationInputSource) => {
    order.push("committed");
    options.committed?.(target, intent, source);
  });
  const failed = mock(() => { order.push("failed"); });
  const controller = createNavigationController({
    getState: () => ref.current, getCapabilities: () => capabilities.current, dispatch,
    focusWindow, ensureRouteData, committed, failed,
  });
  return { ref, capabilities, actions, dispatch, order, focusWindow, ensureRouteData, committed, failed, controller };
}
afterEach(() => mock.restore());

describe("navigation candidate resolution", () => {
  test("skips missing, closing and lost-route positions without replacing them with Overview", () => {
    let state = files("A", "B", "C");
    const a = location(state, "A");
    const aSchema: NavigationLocation = { kind: "file", tabId: "A", sessionId: "A", route: parquetPageRoute("schema") };
    state = { ...state, sessions: { ...state.sessions,
      A: { ...state.sessions.A, presentation: { state: "lost", entryReference: ENTRY, epochReference: EPOCH, directoryRevision: "lost" } },
      B: { ...state.sessions.B, closeRequest: { requestId: "close", tabId: "B" } },
    } };
    state = history(state, [a, aSchema, location(state, "B"), { kind: "opening", tabId: "closed" }, location(state, "C")]);
    expect(nextNavigationChoice(state, "back", complete)).toMatchObject({ index: 0, target: a });
    expect(state.navigation.history.entries).toHaveLength(5);
  });

  test("preserves the index of repeated visits and skips a candidate equal to the actual location", () => {
    const state = files("A", "B", "C");
    const a = location(state, "A");
    const b = location(state, "B");
    const c = location(state, "C");
    expect(nextNavigationChoice(history(state, [a, b, a, c]), "back", complete)).toMatchObject({ index: 2, target: a });
    expect(nextNavigationChoice(history(state, [a, c, b, c]), "back", complete)).toMatchObject({ index: 2, target: b });
  });

  test("an empty main window can return to its last valid cursor in another window", () => {
    let state = reduce(files("A"), { type: "editor-window/detach", tabId: "A", windowId: "other" });
    state = reduce(state, { type: "editor-window/focus", windowId: null });
    expect(activeWorkspaceNavigationLocation(state)).toBeNull();
    expect(nextNavigationChoice(state, "back", complete)).toMatchObject({ index: 0, windowId: "other", target: { tabId: "A" } });
    expect(nextNavigationChoice(state, "forward", complete)).toBeNull();
  });

  test("same-path Sessions and older Runs retain their exact identities", () => {
    let state = files("A");
    state = reduce(state, { type: "run/started", sessionId: "A", tabId: "A" });
    state = reduce(state, { type: "run/succeeded", sessionId: "A", tabId: "A", query: { ...mockQueryRun, runId: "old" } });
    const old = activeWorkspaceNavigationLocation(state)!;
    state = opened(state, "B");
    const b = location(state, "B");
    state = { ...state, sessions: { ...state.sessions, A: { ...state.sessions.A, latestRun: { ...mockQueryRun, runId: "latest" } } } };
    expect(nextNavigationChoice(history(state, [old, b]), "back", complete)?.target).toEqual(old);
    expect(navigationTargetIsReachable(state, { kind: "file", tabId: "A", sessionId: "B", route: parquetPageRoute() }, complete)).toBe(false);
    if (old.kind !== "run") throw new Error("Expected the old Run");
    expect(navigationTargetIsReachable(state, { ...old, runId: "latest" }, complete)).toBe(false);
    expect(navigationTargetIsReachable(state, old, unavailable)).toBe(true);
  });

  test("producer failure allows activation of its current page but refuses a route change", () => {
    const state = opened(createInspectorWorkspaceState(), "A", producer);
    const current = location(state, "A");
    expect(navigationTargetIsReachable(state, current, unavailable)).toBe(true);
    expect(navigationTargetIsReachable(state, { kind: "file", tabId: "A", sessionId: "A", route: parquetPageRoute("schema") }, unavailable)).toBe(false);
    expect(navigationTargetIsReachable(state, { kind: "file", tabId: "A", sessionId: "A", route: { root: "query" } }, unavailable)).toBe(false);
    // A ready replacement epoch cannot grant route authority to the old producer.
    const stale = opened(createInspectorWorkspaceState(), "A", { ...producer, epochReference: "older-epoch" });
    expect(navigationTargetIsReachable(stale, { kind: "file", tabId: "A", sessionId: "A", route: parquetPageRoute("schema") }, complete)).toBe(false);
  });

  test("Query admission belongs to the Session producer rather than the new-request default", async () => {
    const plugins = await twoParquetPluginStore();
    try {
      const state = opened(createInspectorWorkspaceState(), "A", plugins.bindings[plugins.openOnlyProvider]);
      const query: NavigationLocation = { kind: "file", tabId: "A", sessionId: "A", route: { root: "query" } };
      expect(navigationTargetIsReachable(state, query, plugins.store.getSnapshot().capabilities)).toBe(false);
      expect(navigationTargetIsReachable(state, location(state, "A"), plugins.store.getSnapshot().capabilities)).toBe(true);
    } finally { plugins.store.stop(); }
  });
});

describe("awaited replay", () => {
  test("waits for focus before committing, then calls only the retained-data seam", async () => {
    const gate = deferred<boolean>();
    const h = harness(crossWindow(), { focusWindow: async () => gate.promise });
    const previous = h.ref.current.navigation.history;
    const task = h.controller("back", "keyboard", null);
    expect(h.focusWindow).toHaveBeenCalledTimes(1);
    expect(h.ref.current.navigation.history).toBe(previous);
    expect(h.committed).not.toHaveBeenCalled();
    expect(h.ensureRouteData).not.toHaveBeenCalled();
    gate.resolve(true);
    await task;
    expect(h.order).toEqual(["focus", "committed", "ensure"]);
    expect(h.ref.current.navigation.history.cursor).toBe(0);
    expect(h.committed.mock.calls[0]).toEqual([location(h.ref.current, "A"), h.ref.current.navigation.intentVersion, "keyboard"]);
    expect(h.ensureRouteData.mock.calls).toEqual([["A", parquetPageRoute()]]);
    expect(h.actions.some(action => action.type === "tab/navigate" || action.type === "workspace/open-started" || action.type === "run/started")).toBe(false);
  });

  test.each(["false", "throw"] as const)("focus %s leaves the cursor and page at the actual location", async failure => {
    const h = harness(crossWindow(), { focusWindow: async () => { if (failure === "throw") throw new Error("focus failed"); return false; } });
    const historyBefore = h.ref.current.navigation.history;
    await h.controller("back", "pointer", null);
    expect(h.ref.current.navigation.history).toBe(historyBefore);
    expect(activeWorkspaceNavigationLocation(h.ref.current)?.tabId).toBe("B");
    expect(h.ref.current.navigation.pendingReplay).toBeNull();
    expect(h.failed).toHaveBeenCalledTimes(1);
    expect(h.committed).not.toHaveBeenCalled();
    expect(h.ensureRouteData).not.toHaveBeenCalled();
  });

  test("a newer navigation invalidates the awaited focus callback and suppresses late data/focus restoration", async () => {
    const gate = deferred<boolean>();
    const h = harness(crossWindow(), { focusWindow: async () => gate.promise });
    const task = h.controller("back", "keyboard", null);
    const isCurrent = h.focusWindow.mock.calls[0][1];
    expect(isCurrent()).toBe(true);
    h.dispatch({ type: "tab/navigate", sourceTabId: "B", route: { root: "query" } });
    expect(isCurrent()).toBe(false);
    gate.resolve(true);
    await task;
    expect(activeWorkspaceNavigationLocation(h.ref.current)).toMatchObject({ tabId: "B", route: { root: "query" } });
    expect(h.committed).not.toHaveBeenCalled();
    expect(h.ensureRouteData).not.toHaveBeenCalled();
    expect(h.failed).not.toHaveBeenCalled();
  });

  test.each(["move", "close"] as const)("rejects a target which %ss while focus is awaited", async change => {
    const gate = deferred<boolean>();
    const h = harness(crossWindow(), { focusWindow: async () => gate.promise });
    const task = h.controller("back", "pointer", null);
    if (change === "move") h.dispatch({ type: "editor-window/move-tab", tabId: "A", windowId: null });
    else {
      h.dispatch({ type: "session/close-started", sessionId: "A", tabId: "A", requestId: "close" });
      h.dispatch({ type: "session/close-succeeded", sessionId: "A", tabId: "A", requestId: "close" });
    }
    const current = activeWorkspaceNavigationLocation(h.ref.current);
    gate.resolve(true);
    await task;
    expect(activeWorkspaceNavigationLocation(h.ref.current)).toEqual(current);
    expect(h.committed).not.toHaveBeenCalled();
    expect(h.ensureRouteData).not.toHaveBeenCalled();
  });

  test("rechecks producer callability after the asynchronous focus", async () => {
    const gate = deferred<boolean>();
    let state = crossWindow();
    const schema: NavigationLocation = { kind: "file", tabId: "A", sessionId: "A", route: parquetPageRoute("schema") };
    state = history(state, [schema, location(state, "B")]);
    const h = harness(state, { focusWindow: async () => gate.promise });
    const task = h.controller("back", "pointer", null);
    h.capabilities.current = unavailable;
    gate.resolve(true);
    await task;
    expect(h.ref.current.navigation.history.cursor).toBe(1);
    expect(activeWorkspaceNavigationLocation(h.ref.current)?.tabId).toBe("B");
    expect(h.committed).not.toHaveBeenCalled();
    expect(h.ensureRouteData).not.toHaveBeenCalled();
  });

  test("a page's Bytes page is a visit of its own, between which and its page Back and Forward move (ADR-0178)", async () => {
    const t = ((key: string) => key) as Parameters<typeof navigationChoiceLabel>[2];
    const schema = parquetPageRoute("schema");
    const bytes = { root: "file" as const, file: { ...schema.file, view: "bytes" as const } };
    let state = files("A");
    state = reduce(state, { type: "tab/navigate", sourceTabId: "A", route: schema });
    state = reduce(state, { type: "tab/navigate", sourceTabId: "A", route: bytes });
    expect(state.navigation.history.entries.map((entry) => entry.kind === "file" ? entry.route : null))
      .toEqual([parquetPageRoute(), schema, bytes]);
    expect(navigationChoiceLabel(state, nextNavigationChoice(state, "back", complete), t))
      .toBe(`${mockOverview.sourceName} · Schema\n${mockOverview.sourcePath}`);
    const h = harness(state);
    await h.controller("back", "pointer", null);
    expect(activeWorkspaceNavigationLocation(h.ref.current)).toMatchObject({ tabId: "A", route: schema });
    expect(navigationChoiceLabel(h.ref.current, nextNavigationChoice(h.ref.current, "forward", complete), t))
      .toBe(`${mockOverview.sourceName} · Schema · document.bytesPage\n${mockOverview.sourcePath}`);
    await h.controller("forward", "pointer", null);
    expect(activeWorkspaceNavigationLocation(h.ref.current)).toMatchObject({ tabId: "A", route: bytes });
    // Each asks only for its page's retained data.
    expect(h.ensureRouteData.mock.calls).toEqual([["A", schema], ["A", bytes]]);
  });

  test("same-window replay uses its exact duplicate-visit index without native focus", async () => {
    const state = files("A", "B", "C");
    const a = location(state, "A");
    const h = harness(history(state, [a, location(state, "B"), a, location(state, "C")]));
    await h.controller("back", "pointer", null);
    expect(h.ref.current.navigation.history.cursor).toBe(2);
    expect(h.focusWindow).not.toHaveBeenCalled();
    expect(h.committed.mock.calls[0][2]).toBe("pointer");
  });

  test("the actual retained-data seam projects metadata once and never replays a live page's read or a failed-page Retry", async () => {
    const calls: string[] = [];
    const read = spyOn(inspectorApi, "readDocumentOperation").mockImplementation(async (_session: string, operation: DocumentOperationRef) => {
      calls.push(operation.functionId);
      return parquetDocument.projection(operation);
    });
    const rows = spyOn(inspectorApi, "readDocumentRows");
    const query = spyOn(inspectorApi, "runQuery");
    let state = opened(createInspectorWorkspaceState(), "A", producer);
    state = reduce(state, { type: "document/descriptor-recorded", sessionId: "A", descriptor: {
      id: "live:0:0:1", title: "A live page", breadcrumbs: [], load: PARQUET_PAGES.page001Detail,
    } });
    state = opened(state, "B");
    const schema: NavigationLocation = { kind: "file", tabId: "A", sessionId: "A", route: parquetPageRoute("schema") };
    const live: NavigationLocation = { kind: "file", tabId: "A", sessionId: "A", route: parquetPageRoute("live:0:0:1") };
    const h = harness(history(state, [live, schema, location(state, "B")]));
    const io = createInspectionSessionIO({ workspaceRef: h.ref, dispatch: h.dispatch, formatFunctions: complete });
    const controller = createNavigationController({
      getState: () => h.ref.current, getCapabilities: () => complete, dispatch: h.dispatch,
      focusWindow: h.focusWindow, ensureRouteData: io.ensureRouteData, committed: h.committed, failed: h.failed,
    });
    await controller("back", "pointer", null);
    expect(calls).toEqual(["parquet.schema"]);
    expect(h.ref.current.sessions.A.document.pages.schema?.status).toBe("loaded");
    await controller("back", "pointer", null);
    expect(calls).toEqual(["parquet.schema"]);
    expect(h.ref.current.sessions.A.document.pages["live:0:0:1"]).toBeUndefined();
    // A failed live page stays failed on return; replay does not press Read/Retry.
    h.dispatch({ type: "document/page-started", sessionId: "A", pageId: "live:0:0:1", requestId: "failed-read" });
    h.dispatch({ type: "document/page-failed", sessionId: "A", pageId: "live:0:0:1", requestId: "failed-read", error: "failed" });
    await controller("forward", "pointer", null);
    await controller("back", "pointer", null);
    expect(read).toHaveBeenCalledTimes(1);
    expect(rows).not.toHaveBeenCalled();
    expect(query).not.toHaveBeenCalled();
    expect(h.ref.current.sessions.A.document.pages["live:0:0:1"]?.status).toBe("failed");
  });
});
