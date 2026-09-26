import { normalizeCompleteFrontendForTest } from "./completePluginTestAdapter";
import { expect, spyOn, test } from "bun:test";
import { inspectorApi } from "../src/api";
import { quickLookKey } from "../src/api/quickLookDecode";
import { makeMockColumnChunks, makeMockParquetPageDetail, makeMockParquetPages, makeMockParquetPreview, mockOverview, mockQueryResult, mockRowGroups } from "../src/mockData";
import type { WorkerPresentationBinding } from "../src/types";
import { WorkbenchPluginLifetimes } from "../src/workbench/pluginLifetimeScope";
import { readFilePageDetail, readFilePreview, readFileQuickLookUi } from "../src/workbench/pluginFileSlot";
import { parquetRoute } from "../src/workbench/inspectionRoute";
import { inspectionPreviewScopeKey, parquetPageCollectionKey } from "../src/workbench/previewScope";
import { structureWindowRows } from "../src/workbench/inspectionPaging";
import { createInspectionSessionIO } from "../src/workbench/useInspectionSessionIO";
import { parquetFrontendModule as parquetDefinition } from "../src/formats/frontend/parquet";
import { createParquetSessionIO } from "../src/formats/frontend/parquetSessionIO";
import { readParquetFileState } from "../src/formats/frontend/parquetFileState";
import {
  createParquetSessionState,
  readParquetSessionState,
  transitionParquetColumns,
  transitionParquetPages,
  transitionParquetStructure,
  transitionParquetQuickLook,
  withParquetRowGroupWindow,
} from "../src/formats/frontend/parquetSessionState";
import type { FormatCapabilities, ParquetScopedSessionIORuntime } from "../src/formats/frontend";
import { createInspectorWorkspaceState, inspectorWorkspaceReducer as reduce } from "../src/workbench/workspaceReducer";
import { projectSessionState, sessionHasPendingActivity } from "../src/workbench/workspaceSelectors";
import { readSessionQuickLook, readSessionStructure } from "../src/workbench/pluginSessionSlot";
import type { InspectorWorkspaceAction } from "../src/workbench/workspaceReducer";
import type { InspectorWorkspaceState } from "../src/workbench/workspaceState";
import { completeNativeCapabilities } from "./nativeHostFake";
import { mockParquetPluginRun } from "./pluginRunFixtures";

const parquetFrontendModule = normalizeCompleteFrontendForTest(parquetDefinition);

const producer: WorkerPresentationBinding = {
  workerGroupId: "prisena.plugin.parquet.v1",
  entryReference: "entry-a",
  epochReference: "entry-a:epoch-1",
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

test("the producer's File Tab retains Page Detail only in its private slot", () => {
  const pageRoute = { root: "file" as const, file: parquetRoute({
    page: "page", rowGroup: 0, column: 0, parquetPage: 0,
  }) };
  let state = reduce(opened(), {
    type: "tab/navigate", sourceTabId: "session-a", route: pageRoute,
  });
  state = reduce(state, {
    type: "page-detail/started", sessionId: "session-a", tabId: "session-a",
    requestId: "detail-a", subjectKey: "session", rowGroup: 0, column: 0, page: 0,
  });
  const tab = state.tabs["session-a"];
  if (tab?.kind !== "file") throw new Error("Missing Parquet File Tab");
  expect(tab.pageDetail).toBeNull();
  expect(tab.pluginFileState?.providerId).toBe(producer.workerGroupId);
  expect(readFilePageDetail(tab)?.loading).toBe(true);
  expect(projectSessionState(state, tab.id)?.data.pageDetail?.loading).toBe(true);

  state = reduce(state, {
    type: "tab/navigate", sourceTabId: "session-a",
    route: { root: "file", file: parquetRoute({ page: "row-group", rowGroup: 0 }) },
  });
  const navigated = state.tabs["session-a"];
  if (navigated?.kind !== "file") throw new Error("Missing navigated File Tab");
  expect(readFilePageDetail(navigated)).toBeNull();
  const late = reduce(state, {
    type: "page-detail/loaded", sessionId: "session-a", tabId: "session-a",
    requestId: "detail-a", subjectKey: "session", rowGroup: 0, column: 0, page: 0,
    data: makeMockParquetPageDetail(0, 0, 0),
  });
  expect(late).toBe(state);
});

test("a delivered private Page Detail survives producer loss", () => {
  let state = reduce(opened(), {
    type: "tab/navigate", sourceTabId: "session-a",
    route: { root: "file", file: parquetRoute({
      page: "page", rowGroup: 0, column: 0, parquetPage: 0,
    }) },
  });
  state = reduce(state, {
    type: "page-detail/started", sessionId: "session-a", tabId: "session-a",
    requestId: "detail-a", subjectKey: "session", rowGroup: 0, column: 0, page: 0,
  });
  state = reduce(state, {
    type: "page-detail/loaded", sessionId: "session-a", tabId: "session-a",
    requestId: "detail-a", subjectKey: "session", rowGroup: 0, column: 0, page: 0,
    data: makeMockParquetPageDetail(0, 0, 0),
  });
  const before = state.tabs["session-a"];
  if (before?.kind !== "file") throw new Error("Missing Parquet File Tab");
  expect(readFilePageDetail(before)?.data).not.toBeNull();
  state = reduce(state, {
    type: "workers/directory-applied", directoryRevision: "lost", workers: [],
  });
  const after = state.tabs["session-a"];
  if (after?.kind !== "file") throw new Error("Missing lost File Tab");
  expect(after.pageDetail).toBeNull();
  expect(readFilePageDetail(after)?.data).toEqual(readFilePageDetail(before)?.data);
});

test("private File state rejects malformed retained Page Detail before projection", () => {
  expect(() => readParquetFileState({ preview: null,
    quickLookUi: { expanded: [], hoverKey: null, rowFilter: {} }, pageDetail: {
    requestId: "detail-a", subjectKey: "session", rowGroup: -1,
    column: 0, page: 0, data: null, loading: true, error: null,
  } })).toThrow("Invalid retained Parquet Page Detail");
});

test("the producer's Preview is private to its File Tab and late pages stay discarded", () => {
  const scope = { kind: "file" as const };
  const scopeKey = inspectionPreviewScopeKey(scope);
  let state = reduce(opened(), {
    type: "preview/started", sessionId: "session-a", tabId: "session-a",
    requestId: "preview-a", scope, scopeKey, offset: 0, limit: 50,
  });
  const pending = state.tabs["session-a"];
  if (pending?.kind !== "file") throw new Error("Missing Parquet File Tab");
  expect(pending.preview).toBeNull();
  expect(readFilePreview(pending)?.loading).toBe(true);
  expect(projectSessionState(state, pending.id)?.data.preview?.loading).toBe(true);
  const data = makeMockParquetPreview(scope, 0, 50);
  state = reduce(state, {
    type: "preview/loaded", sessionId: "session-a", tabId: "session-a",
    requestId: "preview-a", scope, scopeKey, offset: 0, limit: 50, data,
  });
  const loaded = state.tabs["session-a"];
  if (loaded?.kind !== "file") throw new Error("Missing loaded File Tab");
  expect(loaded.preview).toBeNull();
  expect(readFilePreview(loaded)?.data).toEqual(data);
  state = reduce(state, {
    type: "tab/navigate", sourceTabId: "session-a",
    route: { root: "file", file: parquetRoute({ page: "row-group", rowGroup: 0 }) },
  });
  const navigated = state.tabs["session-a"];
  if (navigated?.kind !== "file") throw new Error("Missing navigated File Tab");
  expect(readFilePreview(navigated)).toBeNull();
  const late = reduce(state, {
    type: "preview/loaded", sessionId: "session-a", tabId: "session-a",
    requestId: "preview-a", scope, scopeKey, offset: 0, limit: 50, data,
  });
  expect(late).toBe(state);
});

test("Quick Look interaction stays in the exact producer File Tab across a Pane move", () => {
  let state = reduce(opened(), { type: "session/opened", placement: "current", session: {
    overview: { ...mockOverview, sessionId: "session-b", worker: producer },
    openedAt: "2026-09-24T00:00:00Z",
  } });
  state = reduce(state, { type: "quick-look/expand", tabId: "session-a", key: "target" });
  state = reduce(state, { type: "quick-look/hover", tabId: "session-a", key: "row:0" });
  state = reduce(state, { type: "quick-look/row-filter", tabId: "session-a",
    key: "target", text: "vendor" });
  const file = state.tabs["session-a"];
  const peer = state.tabs["session-b"];
  if (file?.kind !== "file" || peer?.kind !== "file") throw new Error("Missing File Tabs");
  expect(file.quickLookExpanded).toEqual([]);
  expect(file.quickLookHover).toBeNull();
  expect(file.quickLookRowFilter).toEqual({});
  expect(readFileQuickLookUi(file)).toEqual({
    expanded: ["target"], hoverKey: "row:0", rowFilter: { target: "vendor" },
  });
  expect(readFileQuickLookUi(peer).hoverKey).toBeNull();
  const unchanged = reduce(state, { type: "quick-look/hover", tabId: "session-a", key: "row:0" });
  expect(unchanged).toBe(state);
  expect(reduce(state, { type: "quick-look/hover", tabId: "session-a",
    key: "x".repeat(1_025) })).toBe(state);
  state = reduce(state, { type: "tab/split", tabId: "session-a",
    targetPaneId: "pane-1", direction: "right" });
  const moved = state.tabs["session-a"];
  if (moved?.kind !== "file") throw new Error("Missing moved File Tab");
  expect(readFileQuickLookUi(moved).rowFilter.target).toBe("vendor");
  const otherOwner = opened();
  const other = otherOwner.tabs["session-a"];
  if (other?.kind !== "file") throw new Error("Missing other owner's File Tab");
  expect(readFileQuickLookUi(other).expanded).toEqual([]);
});

test("the producer's Quick Look account lives in its private Session slot", async () => {
  const request = { subject: { kind: "target" as const }, detail: "folded" as const };
  const key = quickLookKey(request);
  let state = reduce(opened(), {
    type: "quick-look/started", sessionId: "session-a",
    targetRevision: mockOverview.sourceRevision,
    key, requestId: "quick-look-a", request,
  });
  const pending = state.sessions["session-a"];
  expect(pending.quickLook[key]).toBeUndefined();
  expect(pending.pluginSessionState?.providerId).toBe(producer.workerGroupId);
  expect(readSessionQuickLook(pending)[key]?.loading).toBe(true);
  const account = await inspectorApi.getQuickLookAccount(mockOverview.sessionId, request);
  state = reduce(state, {
    type: "quick-look/loaded", sessionId: "session-a",
    targetRevision: mockOverview.sourceRevision,
    key, requestId: "quick-look-a", account,
  });
  const delivered = state.sessions["session-a"];
  expect(delivered.quickLook[key]).toBeUndefined();
  expect(readSessionQuickLook(delivered)[key]?.data).toEqual(account);
  expect(projectSessionState(state, "session-a")?.data.quickLook[key]?.data).toEqual(account);
  state = reduce(state, {
    type: "workers/directory-applied", directoryRevision: "lost", workers: [],
  });
  expect(readSessionQuickLook(state.sessions["session-a"])[key]?.data).toEqual(account);
  expect(() => readParquetSessionState({ sourceRevision: "x", quickLook: {
    bad: { requestId: "x", loading: "yes" },
  }, rowGroupWindow: { items: [], offset: 0, limit: 0, total: 0 },
    columnPaths: {}, columnChunks: {}, pages: {}, outlinePages: {},
    pendingMetadata: null, pendingOutlineColumn: null, pendingOutlinePage: null }))
    .toThrow("Invalid retained Parquet Quick Look state");
});

test("private Quick Look keeps unfiltered evidence while bounding typed filters", () => {
  const revision = mockOverview.sourceRevision;
  const target = { subject: { kind: "target" as const }, detail: "folded" as const };
  let state = createParquetSessionState(mockOverview);
  state = transitionParquetQuickLook(state, {
    type: "quick-look/started", targetRevision: revision,
    key: quickLookKey(target), requestId: "base", request: target,
  }, false);
  for (let index = 0; index < 11; index += 1) {
    const request = { subject: { kind: "target" as const, rowFilter: `filter-${index}` }, detail: "folded" as const };
    state = transitionParquetQuickLook(state, {
      type: "quick-look/started", targetRevision: revision,
      key: quickLookKey(request), requestId: `filter-${index}`, request,
    }, false);
  }
  expect(state.quickLook[quickLookKey(target)]?.loading).toBe(true);
  expect(Object.keys(state.quickLook).filter((key) => key.startsWith("-|target:"))).toHaveLength(8);
});

test("private Row Group window rejects an oversized page", () => {
  expect(() => withParquetRowGroupWindow(createParquetSessionState(mockOverview), {
    items: mockRowGroups.slice(0, 2), offset: 0, limit: 1, total: 2,
  })).toThrow("Invalid Parquet Row Group page");
});

test("private Column Chunk windows keep column paths but replace the route page", () => {
  const limit = structureWindowRows();
  const chunks = makeMockColumnChunks(0);
  let state = reduce(opened(), {
    type: "metadata/row-groups-started", sessionId: "session-a",
    requestId: "groups-a", subjectKey: "session", offset: 0, limit,
  });
  state = reduce(state, {
    type: "metadata/row-groups-loaded", sessionId: "session-a",
    requestId: "groups-a", subjectKey: "session",
    page: { items: mockRowGroups.slice(0, 1), offset: 0, limit, total: mockRowGroups.length },
  });
  state = reduce(state, {
    type: "metadata/column-chunks-started", sessionId: "session-a",
    requestId: "columns-a", subjectKey: "session", rowGroup: 0, offset: 0, limit,
  });
  state = reduce(state, {
    type: "metadata/column-chunks-loaded", sessionId: "session-a",
    requestId: "columns-a", subjectKey: "session", rowGroup: 0,
    page: { status: "available", items: chunks.slice(0, 5), offset: 0, limit, total: chunks.length },
  });
  const session = state.sessions["session-a"];
  expect(session.metadata.columnChunks).toEqual({});
  expect(session.metadata.columnPaths).toEqual({});
  const projected = readSessionStructure(session).metadata;
  expect(projected.columnChunks[0]?.items[0]?.ordinal).toBe(0);
  expect(projected.columnPaths[0]).toBe(chunks[0].path);
  state = reduce(state, {
    type: "metadata/outline-column-chunks-started", sessionId: "session-a",
    requestId: "outline-columns", subjectKey: "session", rowGroup: 0, offset: 5, limit,
  });
  state = reduce(state, {
    type: "metadata/outline-column-chunks-loaded", sessionId: "session-a",
    requestId: "outline-columns", subjectKey: "session", rowGroup: 0,
    page: { status: "available", items: chunks.slice(5, 10), offset: 5, limit, total: chunks.length },
  });
  const outlined = readSessionStructure(state.sessions["session-a"]).metadata;
  expect(outlined.columnPaths[5]).toBe(chunks[5].path);
  expect(outlined.columnChunks[0]?.items).toHaveLength(5);

  state = reduce(state, {
    type: "metadata/row-groups-started", sessionId: "session-a",
    requestId: "groups-b", subjectKey: "session", offset: limit, limit,
  });
  state = reduce(state, {
    type: "metadata/row-groups-loaded", sessionId: "session-a",
    requestId: "groups-b", subjectKey: "session",
    page: { items: mockRowGroups.slice(limit, limit + 1), offset: limit, limit, total: mockRowGroups.length },
  });
  const replaced = readSessionStructure(state.sessions["session-a"]).metadata;
  expect(replaced.columnChunks).toEqual({});
  expect(replaced.columnPaths[0]).toBe(chunks[0].path);
});

test("private Column Chunk state rejects an oversized page", () => {
  expect(() => transitionParquetColumns(createParquetSessionState(mockOverview), {
    kind: "routeLoaded", rowGroup: 0,
    page: { status: "available", items: makeMockColumnChunks(0).slice(0, 2),
      offset: 0, limit: 1, total: 2 },
  })).toThrow("Invalid Parquet Column Chunk page");
});

test("private physical Page windows keep route and Outline evidence independent", () => {
  const limit = structureWindowRows();
  const route = { root: "file" as const, file: parquetRoute({
    page: "column-chunk", rowGroup: 0, column: 0,
  }) };
  let state = reduce(opened(), {
    type: "tab/navigate", sourceTabId: "session-a", route,
  });
  const routeItems = makeMockParquetPages(0, 0);
  state = reduce(state, {
    type: "metadata/pages-started", sessionId: "session-a", route,
    requestId: "pages-route", rowGroup: 0, column: 0, offset: 0, limit,
  });
  state = reduce(state, {
    type: "metadata/pages-loaded", sessionId: "session-a", route,
    requestId: "pages-route",
    page: { status: "available", rowGroup: 0, column: 0,
      offset: 0, limit, total: routeItems.length, items: routeItems, warnings: [] },
  });
  const routeKey = parquetPageCollectionKey(0, 0);
  expect(state.sessions["session-a"].metadata.pages).toEqual({});
  expect(readSessionStructure(state.sessions["session-a"]).metadata.pages[routeKey]?.items).toHaveLength(routeItems.length);

  const outlineItems = makeMockParquetPages(0, 1);
  state = reduce(state, {
    type: "metadata/outline-pages-started", sessionId: "session-a",
    requestId: "pages-outline", subjectKey: "session",
    rowGroup: 0, column: 1, offset: 0, limit,
  });
  state = reduce(state, {
    type: "metadata/outline-pages-loaded", sessionId: "session-a",
    requestId: "pages-outline", subjectKey: "session",
    page: { status: "available", rowGroup: 0, column: 1,
      offset: 0, limit, total: outlineItems.length, items: outlineItems, warnings: [] },
  });
  const session = state.sessions["session-a"];
  const outlineKey = parquetPageCollectionKey(0, 1);
  expect(session.metadata.outlinePages).toEqual({});
  expect(readSessionStructure(session).metadata.pages[routeKey]?.items).toHaveLength(routeItems.length);
  expect(readSessionStructure(session).metadata.outlinePages[outlineKey]?.items).toHaveLength(outlineItems.length);
});

test("private Page state rejects an oversized window", () => {
  expect(() => transitionParquetPages(createParquetSessionState(mockOverview), {
    kind: "routeLoaded", page: { status: "available", rowGroup: 0, column: 0,
      offset: 0, limit: 1, total: 2, items: makeMockParquetPages(0, 0).slice(0, 2), warnings: [] },
  })).toThrow("Invalid Parquet Page window");
});

test("private Outline Pages remain bounded across route window replacement", () => {
  let state = createParquetSessionState(mockOverview);
  for (let column = 0; column < 5; column += 1) {
    const items = makeMockParquetPages(0, column);
    state = transitionParquetPages(state, {
      kind: "outlineLoaded", page: { status: "available", rowGroup: 0, column,
        offset: 0, limit: structureWindowRows(), total: items.length, items, warnings: [] },
    });
  }
  expect(Object.keys(state.outlinePages)).toHaveLength(4);
  expect(state.outlinePages[parquetPageCollectionKey(0, 0)]).toBeUndefined();
  const items = makeMockParquetPages(0, 0);
  state = transitionParquetPages(state, {
    kind: "routeLoaded", page: { status: "available", rowGroup: 0, column: 0,
      offset: 0, limit: structureWindowRows(), total: items.length, items, warnings: [] },
  });
  state = transitionParquetPages(state, { kind: "columnsLoaded" });
  expect(state.pages).toEqual({});
  expect(Object.keys(state.outlinePages)).toHaveLength(4);
  state = transitionParquetPages(state, { kind: "rowGroupsLoaded" });
  expect(state.outlinePages).toEqual({});
});

test("private Page admission is canceled by navigation and rejects its late completion", () => {
  const route = { root: "file" as const, file: parquetRoute({
    page: "column-chunk", rowGroup: 0, column: 0,
  }) };
  let state = reduce(opened(), {
    type: "tab/navigate", sourceTabId: "session-a", route,
  });
  state = reduce(state, {
    type: "metadata/pages-started", sessionId: "session-a", route,
    requestId: "private-pages", rowGroup: 0, column: 0,
    offset: 0, limit: structureWindowRows(),
  });
  expect(state.sessions["session-a"].pendingMetadata).toBeNull();
  expect(readSessionStructure(state.sessions["session-a"]).pendingMetadata?.kind).toBe("pages");
  expect(sessionHasPendingActivity(state, "session-a")).toBe(true);
  state = reduce(state, {
    type: "tab/navigate", sourceTabId: "session-a",
    route: { root: "file", file: parquetRoute({ page: "row-groups" }) },
  });
  expect(readSessionStructure(state.sessions["session-a"]).pendingMetadata).toBeNull();
  const items = makeMockParquetPages(0, 0);
  const late = reduce(state, {
    type: "metadata/pages-loaded", sessionId: "session-a", route,
    requestId: "private-pages",
    page: { status: "available", rowGroup: 0, column: 0,
      offset: 0, limit: structureWindowRows(), total: items.length, items, warnings: [] },
  });
  expect(late).toBe(state);
});

test("private Page admission freezes its exact route identity", () => {
  const route = { root: "file" as const, file: parquetRoute({
    page: "column-chunk", rowGroup: 0, column: 0,
  }) };
  const outcome = transitionParquetStructure(createParquetSessionState(mockOverview), {
    type: "metadata/pages-started", sessionId: "session-a", route,
    requestId: "pages-frozen", rowGroup: 0, column: 0,
    offset: 0, limit: structureWindowRows(),
  }, { closing: false, running: false, previewBusy: false, routeIsOpen: true });
  const pending = outcome.value.pendingMetadata;
  if (pending?.kind !== "pages") throw new Error("Missing private Page request");
  expect(pending.route).not.toBe(route);
  expect(Object.isFrozen(pending.route)).toBe(true);
  if (pending.route.root === "file") expect(Object.isFrozen(pending.route.file.page)).toBe(true);
});

test("a lost producer cannot start a new private structural request", () => {
  const lost = reduce(opened(), {
    type: "workers/directory-applied", directoryRevision: "lost", workers: [],
  });
  expect(reduce(lost, {
    type: "metadata/row-groups-started", sessionId: "session-a",
    requestId: "late-groups", subjectKey: "session", offset: 0,
    limit: structureWindowRows(),
  })).toBe(lost);
});

test("the complete Parquet producer does not fall through to table metadata actions", () => {
  const state = opened();
  expect(reduce(state, {
    type: "metadata/manifests-started", sessionId: "session-a",
    requestId: "foreign-manifests", offset: 0, limit: 50,
  })).toBe(state);
});

test("private structural terminals require the exact admitted request", () => {
  const limit = structureWindowRows();
  let state = reduce(opened(), {
    type: "metadata/row-groups-started", sessionId: "session-a",
    requestId: "groups-current", subjectKey: "session", offset: 0, limit,
  });
  const stale = reduce(state, {
    type: "metadata/row-groups-loaded", sessionId: "session-a",
    requestId: "groups-old", subjectKey: "session",
    page: { items: mockRowGroups.slice(0, 1), offset: 0, limit, total: mockRowGroups.length },
  });
  expect(stale).toBe(state);
  state = reduce(state, {
    type: "metadata/row-groups-failed", sessionId: "session-a",
    requestId: "groups-current", subjectKey: "session",
    offset: 0, limit, error: "bounded read failed",
  });
  expect(readSessionStructure(state.sessions["session-a"]).pendingMetadata).toBeNull();
  expect(state.sessions["session-a"].error).toBe("bounded read failed");
  expect(state.sessions["session-a"].errorCategory).toBe("metadata");
});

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

test("File and Run Tabs of one Session keep independent routes and interaction state", () => {
  let state = opened();
  state = reduce(state, { type: "run/started", sessionId: "session-a", tabId: "session-a",
    execution: { sql: "SELECT 1", startedAtMillis: 0, attemptId: "query-1" } });
  state = reduce(state, { type: "run/succeeded", sessionId: "session-a", tabId: "session-a",
    attemptId: "query-1", query: mockParquetPluginRun("job-1") });
  const run = Object.values(state.tabs).find(tab => tab.kind === "run");
  if (!run) throw new Error("Missing Run Tab");
  state = reduce(state, { type: "tab/navigate", sourceTabId: "session-a",
    route: { root: "file", file: parquetRoute({ page: "schema" }) } });
  state = reduce(state, { type: "tab/navigate", sourceTabId: run.id,
    route: { root: "run", page: "plugin", providerId: producer.workerGroupId, key: "plans" } });
  state = reduce(state, { type: "quick-look/hover", tabId: "session-a", key: "row:rowGroup:4" });
  expect(state.tabs["session-a"]?.kind).toBe("file");
  if (state.tabs["session-a"]?.kind === "file") {
    expect(state.tabs["session-a"].route).toEqual({ root: "file", file: parquetRoute({ page: "schema" }) });
    expect(state.tabs["session-a"].quickLookHover).toBeNull();
    expect(projectSessionState(state, "session-a")?.ui.quickLookHover).toBe("row:rowGroup:4");
  }
  const runTab = state.tabs[run.id];
  expect(runTab?.kind).toBe("run");
  if (runTab?.kind === "run") {
    expect(runTab.route).toEqual({ root: "run", page: "plugin",
      providerId: producer.workerGroupId, key: "plans" });
    expect(runTab.quickLookHover).toBeNull();
  }
  state = reduce(state, { type: "tab/close", tabId: "session-a" });
  expect(state.sessions["session-a"]).toBeDefined();
  expect(state.tabs[run.id]?.kind).toBe("run");
  const stale = reduce(state, { type: "tab/navigate", sourceTabId: "session-a",
    route: { root: "file", file: parquetRoute({ page: "overview" }) } });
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

test("owner cleanup drops an in-flight Preview and a new setup admits a fresh read", async () => {
  let state = opened("session-a", { ...producer, entryReference: "worker-entry-test",
    epochReference: "worker-entry-test:1" });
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
  let releasePreview!: (value: ReturnType<typeof makeMockParquetPreview>) => void;
  const heldPreview = new Promise<ReturnType<typeof makeMockParquetPreview>>(resolve => {
    releasePreview = resolve;
  });
  const previewSpy = spyOn(inspectorApi, "previewParquetData")
    .mockImplementation(async () => heldPreview);
  try {
    const stale = io.loadPreview("session-a", "session-a", { kind: "file" }, 0);
    await Promise.resolve();
    expect(previewSpy).toHaveBeenCalledTimes(1);
    expect(previewSpy).toHaveBeenCalledWith(
      "session-a", { kind: "file" }, 0, 50, undefined, "preview-1",
    );
    lifetimes.deactivate();
    releasePreview(makeMockParquetPreview({ kind: "file" }, 0, 50));
    await stale;
    expect(actions).not.toContain("preview/loaded");

    lifetimes.activate();
    previewSpy.mockImplementation(async () => makeMockParquetPreview({ kind: "file" }, 50, 50));
    await io.loadPreview("session-a", "session-a", { kind: "file" }, 50);
    expect(actions).toContain("preview/loaded");
  } finally {
    previewSpy.mockRestore();
    lifetimes.dispose();
  }
});

test("a route change before the bound read refuses native I/O", async () => {
  let state = opened("session-a", { ...producer, entryReference: "worker-entry-test",
    epochReference: "worker-entry-test:1" });
  const workspaceRef = { get current() { return state; } };
  const lifetimes = new WorkbenchPluginLifetimes(() => state);
  const dispatch = (action: InspectorWorkspaceAction) => {
    const next = reduce(state, action);
    if (next === state) return false;
    state = next;
    if (action.type === "preview/started") {
      state = reduce(state, { type: "tab/navigate", sourceTabId: "session-a",
        route: { root: "file", file: parquetRoute({ page: "schema" }) } });
    }
    lifetimes.reconcile();
    return true;
  };
  const io = createInspectionSessionIO({ workspaceRef, dispatch,
    formatFunctions: completeNativeCapabilities(), lifetimes });
  const previewSpy = spyOn(inspectorApi, "previewParquetData")
    .mockImplementation(async () => makeMockParquetPreview({ kind: "file" }, 0, 50));
  try {
    await io.loadPreview("session-a", "session-a", { kind: "file" }, 0);
    expect(previewSpy).not.toHaveBeenCalled();
    expect(state.tabs["session-a"]?.kind).toBe("file");
    const route = state.tabs["session-a"]?.kind === "file"
      ? state.tabs["session-a"].route : null;
    if (route?.root !== "file" || route.file.kind !== "parquetFile") {
      throw new Error("Parquet File Tab did not retain its route");
    }
    expect(route.file.page.page).toBe("schema");
  } finally {
    previewSpy.mockRestore();
    lifetimes.dispose();
  }
});

test("a delayed Parquet Preview cannot publish after its exact Worker epoch is lost", async () => {
  const nativeProducer = { ...producer, entryReference: "worker-entry-test",
    epochReference: "worker-entry-test:1" };
  let state = opened("session-a", nativeProducer);
  state = reduce(state, { type: "session/opened", placement: "current", session: {
    overview: { ...mockOverview, sessionId: "session-b", worker: nativeProducer },
    openedAt: "2026-09-24T00:00:00Z",
  } });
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
  let releasePreview!: (value: ReturnType<typeof makeMockParquetPreview>) => void;
  const heldPreview = new Promise<ReturnType<typeof makeMockParquetPreview>>(resolve => {
    releasePreview = resolve;
  });
  const previewSpy = spyOn(inspectorApi, "previewParquetData")
    .mockImplementation(async () => heldPreview);
  try {
    await io.loadPreview("session-a", "session-b", { kind: "file" }, 0);
    expect(previewSpy).not.toHaveBeenCalled();
    const loading = io.loadPreview("session-a", "session-a", { kind: "file" }, 0);
    await Promise.resolve();
    expect(actions).toContain("preview/started");
    expect(previewSpy).toHaveBeenCalledTimes(1);
    const current = state.sessions["session-a"]!;
    state = { ...state, sessions: { ...state.sessions, "session-a": {
      ...current,
      presentation: { state: "lost", entryReference: nativeProducer.entryReference,
        epochReference: nativeProducer.epochReference, directoryRevision: "2" },
    } } };
    lifetimes.reconcile();
    releasePreview(makeMockParquetPreview({ kind: "file" }, 0, 50));
    await loading;
    expect(actions).not.toContain("preview/loaded");
    expect(state.tabs["session-b"]?.kind).toBe("file");
    expect(state.sessions["session-b"]?.presentation.state).toBe("live");
  } finally {
    previewSpy.mockRestore();
  }
});

test("a delayed standalone Row Group page cannot publish after Worker loss", async () => {
  const nativeProducer = { ...producer, entryReference: "worker-entry-test",
    epochReference: "worker-entry-test:1" };
  let state = opened("session-a", nativeProducer);
  state = reduce(state, { type: "session/opened", placement: "current", session: {
    overview: { ...mockOverview, sessionId: "session-b", worker: nativeProducer },
    openedAt: "2026-09-24T00:00:00Z",
  } });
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
  const page = { status: "available" as const, offset: 0, limit: structureWindowRows(),
    total: mockRowGroups.length, items: mockRowGroups.slice(0, 1) };
  let releasePage!: (value: typeof page) => void;
  const heldPage = new Promise<typeof page>(resolve => { releasePage = resolve; });
  const rowGroupSpy = spyOn(inspectorApi, "getRowGroups")
    .mockImplementation(async () => heldPage);
  try {
    const pending = io.loadRowGroupPage("session-a", 0);
    await Promise.resolve();
    expect(rowGroupSpy).toHaveBeenCalledTimes(1);
    const current = state.sessions["session-a"]!;
    state = { ...state, sessions: { ...state.sessions, "session-a": {
      ...current,
      presentation: { state: "lost", entryReference: nativeProducer.entryReference,
        epochReference: nativeProducer.epochReference, directoryRevision: "2" },
    } } };
    lifetimes.reconcile();
    releasePage(page);
    await pending;
    expect(actions).not.toContain("metadata/row-groups-loaded");
    expect(state.sessions["session-a"]?.metadata.rowGroups).toEqual([]);
    expect(state.sessions["session-b"]?.presentation.state).toBe("live");
  } finally {
    rowGroupSpy.mockRestore();
    lifetimes.dispose();
  }
});

test("a live standalone Row Group page publishes through its Session lease", async () => {
  const nativeProducer = { ...producer, entryReference: "worker-entry-test",
    epochReference: "worker-entry-test:1" };
  let state = opened("session-a", nativeProducer);
  const workspaceRef = { get current() { return state; } };
  const lifetimes = new WorkbenchPluginLifetimes(() => state);
  const dispatch = (action: InspectorWorkspaceAction) => {
    const next = reduce(state, action);
    if (next === state) return false;
    state = next;
    lifetimes.reconcile();
    return true;
  };
  const io = createInspectionSessionIO({ workspaceRef, dispatch,
    formatFunctions: completeNativeCapabilities(), lifetimes });
  const page = { status: "available" as const, offset: 0, limit: structureWindowRows(),
    total: mockRowGroups.length, items: mockRowGroups.slice(0, 1) };
  const rowGroupSpy = spyOn(inspectorApi, "getRowGroups")
    .mockImplementation(async () => page);
  try {
    await io.loadRowGroupPage("session-a", 0);
    expect(rowGroupSpy).toHaveBeenCalledTimes(1);
    expect(state.sessions["session-a"]?.metadata.rowGroups).toEqual([]);
    expect(readSessionStructure(state.sessions["session-a"]!).metadata.rowGroups[0]?.ordinal).toBe(0);
    expect(readSessionStructure(state.sessions["session-a"]!)).toBe(
      readSessionStructure(state.sessions["session-a"]!),
    );
    expect(readSessionStructure(state.sessions["session-a"]!).metadata.rowGroupTotal).toBe(mockRowGroups.length);
  } finally {
    rowGroupSpy.mockRestore();
    lifetimes.dispose();
  }
});

test("a producer drift cannot expose Session evidence to the old Parquet reader", async () => {
  const nativeProducer = { ...producer, entryReference: "worker-entry-test",
    epochReference: "worker-entry-test:1" };
  let state = opened("session-a", nativeProducer);
  const workspaceRef = { get current() { return state; } };
  const lifetimes = new WorkbenchPluginLifetimes(() => state);
  const dispatch = (action: InspectorWorkspaceAction) => {
    const next = reduce(state, action);
    if (next === state) return false;
    state = next;
    lifetimes.reconcile();
    return true;
  };
  const io = createInspectionSessionIO({ workspaceRef, dispatch,
    formatFunctions: completeNativeCapabilities(), lifetimes });
  const current = state.sessions["session-a"]!;
  state = { ...state, sessions: { ...state.sessions, "session-a": {
    ...current, worker: { ...nativeProducer, epochReference: "worker-entry-test:2" },
  } } };
  const rowGroupSpy = spyOn(inspectorApi, "getRowGroups");
  try {
    await io.loadRowGroupPage("session-a", 0);
    expect(rowGroupSpy).not.toHaveBeenCalled();
    expect(state.sessions["session-a"]?.metadata.rowGroups).toEqual([]);
  } finally {
    rowGroupSpy.mockRestore();
    lifetimes.dispose();
  }
});

test("two Parquet Sessions on one producer publish independent Row Group windows", async () => {
  const nativeProducer = { ...producer, entryReference: "worker-entry-test",
    epochReference: "worker-entry-test:1" };
  let state = opened("session-a", nativeProducer);
  state = reduce(state, { type: "session/opened", placement: "current", session: {
    overview: { ...mockOverview, sessionId: "session-b", worker: nativeProducer },
    openedAt: "2026-09-24T00:00:00Z",
  } });
  const workspaceRef = { get current() { return state; } };
  const lifetimes = new WorkbenchPluginLifetimes(() => state);
  const dispatch = (action: InspectorWorkspaceAction) => {
    const next = reduce(state, action);
    if (next === state) return false;
    state = next;
    lifetimes.reconcile();
    return true;
  };
  const io = createInspectionSessionIO({ workspaceRef, dispatch,
    formatFunctions: completeNativeCapabilities(), lifetimes });
  const rowGroupSpy = spyOn(inspectorApi, "getRowGroups")
    .mockImplementation(async (sessionId) => ({
      status: "available", offset: 0, limit: structureWindowRows(),
      total: mockRowGroups.length,
      items: sessionId === "session-a" ? mockRowGroups.slice(0, 1) : mockRowGroups.slice(1, 2),
    }));
  try {
    await Promise.all([
      io.loadRowGroupPage("session-a", 0),
      io.loadRowGroupPage("session-b", 0),
    ]);
    expect(rowGroupSpy).toHaveBeenCalledTimes(2);
    expect(state.sessions["session-a"]?.metadata.rowGroups).toEqual([]);
    expect(state.sessions["session-b"]?.metadata.rowGroups).toEqual([]);
    expect(readSessionStructure(state.sessions["session-a"]!).metadata.rowGroups[0]?.ordinal).toBe(0);
    expect(readSessionStructure(state.sessions["session-b"]!).metadata.rowGroups[0]?.ordinal).toBe(1);
  } finally {
    rowGroupSpy.mockRestore();
    lifetimes.dispose();
  }
});

test("the complete Parquet contribution receives no global Workspace or dispatch authority", async () => {
  const nativeProducer = { ...producer, entryReference: "worker-entry-test",
    epochReference: "worker-entry-test:1" };
  let state = opened("session-a", nativeProducer);
  state = reduce(state, { type: "session/opened", placement: "current", session: {
    overview: { ...mockOverview, sessionId: "session-b", worker: nativeProducer },
    openedAt: "2026-09-24T00:00:00Z",
  } });
  const workspaceRef = { get current() { return state; } };
  const lifetimes = new WorkbenchPluginLifetimes(() => state);
  const dispatch = (action: InspectorWorkspaceAction) => {
    const next = reduce(state, action);
    if (next === state) return false;
    state = next;
    lifetimes.reconcile();
    return true;
  };
  let received: ParquetScopedSessionIORuntime | null = null;
  const module = { ...parquetFrontendModule,
    createScopedSessionIO(runtime: ParquetScopedSessionIORuntime) {
      received = runtime;
      return createParquetSessionIO(runtime);
    },
  };
  const complete = completeNativeCapabilities();
  const capabilities: FormatCapabilities = {
    phase: complete.phase,
    directory: complete.directory,
    forProvider: () => capabilities,
    frontendModule: (kind) => kind === "parquetFile" ? module : complete.frontendModule(kind),
    capability: (id) => complete.capability(id),
    requireRequestable: (id) => complete.requireRequestable(id),
    projectRoute: (route) => complete.projectRoute(route),
    projectQuery: (kind) => complete.projectQuery(kind),
    projectGeneration: (kind) => complete.projectGeneration(kind),
  };
  const io = createInspectionSessionIO({ workspaceRef, dispatch,
    formatFunctions: capabilities, lifetimes });
  const rowGroupSpy = spyOn(inspectorApi, "getRowGroups")
    .mockResolvedValue({ status: "available", offset: 0, limit: structureWindowRows(),
      total: mockRowGroups.length, items: mockRowGroups.slice(0, 1) });
  const detailSpy = spyOn(inspectorApi, "getParquetPageDetail");
  try {
    await io.loadRowGroupPage("session-a", 0);
    const port: unknown = received;
    if (typeof port !== "object" || port === null) throw new Error("Missing scoped port");
    expect(Object.isFrozen(port)).toBe(true);
    expect("getWorkspace" in port).toBe(false);
    expect("dispatch" in port).toBe(false);
    const scoped = port as ParquetScopedSessionIORuntime;
    expect(scoped.readSession("session-b")).toBeNull();
    const evidence = scoped.readSession("session-a");
    expect(evidence).not.toBeNull();
    expect(Object.keys(evidence?.metadata ?? {}).sort()).toEqual([
      "columnChunks", "pages", "parquetSubjectKey", "rowGroups",
    ]);
    expect("quickLook" in (evidence ?? {})).toBe(false);
    expect("manifests" in (evidence?.metadata ?? {})).toBe(false);
    expect(scoped.acquireParquetSessionLease("session-b")).toBeNull();
    expect(() => scoped.readParquetRowGroups("session-b", 0, structureWindowRows()))
      .toThrow("scope expired");
    expect(() => scoped.readParquetPageDetail("session-a", "session-b", 0, 0, 0))
      .toThrow("scope expired");
    expect(rowGroupSpy).toHaveBeenCalledTimes(1);
    expect(detailSpy).not.toHaveBeenCalled();
    expect(state.sessions["session-a"]?.metadata.rowGroups).toEqual([]);
    expect(readSessionStructure(state.sessions["session-a"]!).metadata.rowGroups[0]?.ordinal).toBe(0);
  } finally {
    rowGroupSpy.mockRestore();
    detailSpy.mockRestore();
    lifetimes.dispose();
  }
});

test("a File Tab refuses a private page from another or undeclared producer", () => {
  const state = opened();
  const foreign = { root: "file" as const, file: { kind: "parquetFile" as const,
    page: { page: "plugin" as const, providerId: "prisena.plugin.parquet-basic.v1",
      key: "open-proof" } } };
  expect(reduce(state, { type: "tab/navigate", sourceTabId: "session-a", route: foreign })).toBe(state);
  const undeclared = { root: "file" as const, file: { kind: "parquetFile" as const,
    page: { page: "plugin" as const, providerId: producer.workerGroupId,
      key: "open-proof" } } };
  expect(reduce(state, { type: "tab/navigate", sourceTabId: "session-a", route: undeclared })).toBe(state);
});

test("a Run Tab starts on its plugin page and refuses foreign or undeclared pages", () => {
  let state = opened();
  state = reduce(state, { type: "run/started", sessionId: "session-a", tabId: "session-a",
    execution: { sql: "SELECT 1", startedAtMillis: 0, attemptId: "query-private" } });
  state = reduce(state, { type: "run/succeeded", sessionId: "session-a", tabId: "session-a",
    attemptId: "query-private", query: mockParquetPluginRun("job-private") });
  const run = Object.values(state.tabs).find(tab => tab.kind === "run");
  if (!run) throw new Error("Missing Run Tab");
  expect(run.route).toEqual({ root: "run", page: "plugin",
    providerId: producer.workerGroupId, key: "summary" });
  const foreign = { root: "run" as const, page: "plugin" as const,
    providerId: "prisena.plugin.parquet-basic.v1", key: "plans" };
  expect(reduce(state, { type: "tab/navigate", sourceTabId: run.id, route: foreign })).toBe(state);
  const unknown = { root: "run" as const, page: "plugin" as const,
    providerId: producer.workerGroupId, key: "unregistered" };
  expect(reduce(state, { type: "tab/navigate", sourceTabId: run.id, route: unknown })).toBe(state);
  state = reduce(state, { type: "tab/navigate", sourceTabId: run.id,
    route: { root: "run", page: "plugin", providerId: producer.workerGroupId, key: "plans" } });
  const navigated = state.tabs[run.id];
  if (navigated?.kind !== "run") throw new Error("Missing navigated Run Tab");
  expect(navigated.route).toEqual({ root: "run", page: "plugin",
    providerId: producer.workerGroupId, key: "plans" });
});

test("a Run without retained Plan or Arrow evidence offers only its Summary page", () => {
  let state = opened();
  state = reduce(state, { type: "run/started", sessionId: "session-a", tabId: "session-a",
    execution: { sql: "SELECT 1", startedAtMillis: 0, attemptId: "query-bounded" } });
  state = reduce(state, { type: "run/succeeded", sessionId: "session-a", tabId: "session-a",
    attemptId: "query-bounded", query: mockParquetPluginRun("job-bounded", {
      planEvidence: { ...mockQueryResult.planEvidence, artifacts: [] },
      batches: [], totalBatches: 0 }) });
  const run = Object.values(state.tabs).find(tab => tab.kind === "run");
  if (!run) throw new Error("Missing bounded Run Tab");
  expect(run.offeredRunPageKeys).toEqual(["summary"]);
  expect(run.route).toEqual({ root: "run", page: "plugin",
    providerId: producer.workerGroupId, key: "summary" });
  expect(reduce(state, { type: "tab/navigate", sourceTabId: run.id,
    route: { root: "run", page: "plugin", providerId: producer.workerGroupId, key: "plans" } }))
    .toBe(state);
  expect(reduce(state, { type: "tab/navigate", sourceTabId: run.id,
    route: { root: "run", page: "plans" } })).toBe(state);
});

test("a delayed Page Detail cannot publish into a closed File Tab", async () => {
  const nativeProducer = { ...producer, entryReference: "worker-entry-test",
    epochReference: "worker-entry-test:1" };
  let state = opened("session-a", nativeProducer);
  state = reduce(state, { type: "run/started", sessionId: "session-a", tabId: "session-a",
    execution: { sql: "SELECT 1", startedAtMillis: 0, attemptId: "query-1" } });
  state = reduce(state, { type: "run/succeeded", sessionId: "session-a", tabId: "session-a",
    attemptId: "query-1", query: mockParquetPluginRun("job-1") });
  state = reduce(state, { type: "tab/navigate", sourceTabId: "session-a",
    route: { root: "file", file: parquetRoute({ page: "page", rowGroup: 0,
      column: 1, parquetPage: 0 }) } });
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
  const detail = makeMockParquetPageDetail(0, 1, 0);
  let releaseDetail!: (value: typeof detail) => void;
  const heldDetail = new Promise<typeof detail>(resolve => { releaseDetail = resolve; });
  const detailSpy = spyOn(inspectorApi, "getParquetPageDetail")
    .mockImplementation(async () => heldDetail);
  try {
    const pending = io.loadParquetPageDetail("session-a", "session-a", 0, 1, 0);
    await Promise.resolve();
    expect(detailSpy).toHaveBeenCalledTimes(1);
    dispatch({ type: "tab/close", tabId: "session-a" });
    releaseDetail(detail);
    await pending;
    expect(actions).not.toContain("page-detail/loaded");
    expect(state.tabs["session-a"]).toBeUndefined();
  } finally {
    detailSpy.mockRestore();
    lifetimes.dispose();
  }
});
