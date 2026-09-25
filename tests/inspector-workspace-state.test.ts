import { describe, expect, test } from "bun:test";
import { mockParquetPluginRun } from "./pluginRunFixtures";
import {
  makeMockColumnChunks,
  makeMockPaimonEntries,
  makeMockParquetPageDetail,
  makeMockParquetPages,
  makeMockPaimonResourceVector,
  mockOverview,
  mockPaimonOverview,
  mockQueryResult,
  mockRowGroups,
} from "../src/mockData";
import type {
  ColumnChunkPage,
  ParquetPagePage,
  FileOverview,
  InspectionRoute,
  OpenAttemptSnapshot,
  ParquetFileOverview,
  QueryResult,
  RowGroup,
  WorkspaceEntryPage,
  WorkspaceRoot,
  WorkspaceSplitNode,
} from "../src/types";
import {
  createInspectorWorkspaceState,
  emptyMetadata,
  inspectorWorkspaceReducer,
  type InspectorWorkspaceAction,
} from "../src/workbench/workspaceReducer";
import {
  addressedPhysicalPage,
  inspectionRouteKey,
  normalizeInspectionRoute,
  paimonRoute,
  parquetRoute,
  routeForLatestRevision,
} from "../src/workbench/inspectionRoute";
import {
  getLeafPaneIds,
  splitPaneNode,
} from "../src/workbench/layoutTree";
import {
  parquetPageCollectionKey,
  inspectionPreviewScopeKey,
} from "../src/workbench/previewScope";
import {
  findSessionPaneId,
  findTabPaneId,
  findWorkspaceActivationSession,
  getSessionTabState,
  getTabState,
  getPaneState,
  getSessionState,
  projectSessionState,
  projectWorkspaceRootBinding,
  resolveWorkspaceEntryPlacement,
  sessionTabReferenceCount,
} from "../src/workbench/workspaceSelectors";
import type {
  InspectionSessionSeed,
  InspectorWorkspaceState,
  SessionOpenPlacement,
} from "../src/workbench/workspaceState";

const firstChunks = makeMockColumnChunks(0);
const firstColumnPage: ColumnChunkPage = {
  status: "available",
  offset: 0,
  limit: 100,
  total: firstChunks.length,
  items: firstChunks,
};

function openAttemptSnapshot(openRequestId: string): OpenAttemptSnapshot {
  return {
    openRequestId,
    status: "running",
    progress: {
      phase: "capturingChildren",
      completedUnits: 3,
      totalUnits: 8,
      cancelRequested: false,
      deadlineExceeded: false,
      sealed: false,
      elapsedMillis: 500,
      retainedBytes: 4096,
      reservedRetainedBytes: 8192,
      workingBytes: 1024,
      accountedHighWaterBytes: 9216,
      metadataSourceReadBytes: 2048,
      witnessedSubjects: 2,
      providerPaths: 3,
      opaqueHandles: 1,
      paimonRetained: makeMockPaimonResourceVector(),
      paimonReserved: makeMockPaimonResourceVector(),
      paimonPhysicalWorkingBytes: 0,
      inFlightBlockingTasks: 2,
      openSubjects: 1,
      outstandingReservations: 1,
    },
  };
}

describe("Inspector Workspace state", () => {
  test("admits one Root selection at a time, and it never gates a source Open", () => {
    const idle = createInspectorWorkspaceState();
    const picking = inspectorWorkspaceReducer(idle, {
      type: "workspace-root/selection-started",
    });

    expect(picking).not.toBe(idle);
    expect(picking.rootSelectionInFlight).toBe(true);
    expect(inspectorWorkspaceReducer(picking, {
      type: "workspace-root/selection-started",
    })).toBe(picking);

    // A Root pick is discovery. ADR-0117 gives every accepted source request a
    // Tab immediately, so one in flight cannot refuse a second domain's work.
    const opening = inspectorWorkspaceReducer(picking, {
      type: "workspace/open-started",
      openRequestId: "read-1",
    });
    expect(opening.openAttempts["read-1"]).toBeDefined();
    expect(opening.rootSelectionInFlight).toBe(true);
  });

  test("admits Open Attempt progress and cancellation only for the current request", () => {
    const initial = createInspectorWorkspaceState();
    const opening = inspectorWorkspaceReducer(initial, {
      type: "workspace/open-started",
      openRequestId: "open-current",
    });
    const progress = openAttemptSnapshot("open-current");

    expect(opening.openAttempts["open-current"]).toEqual({
      openRequestId: "open-current",
      snapshot: null,
      cancelRequest: "idle",
    });
    expect(inspectorWorkspaceReducer(opening, {
      type: "workspace/open-progress",
      openRequestId: "open-stale",
      snapshot: { ...progress, openRequestId: "open-stale" },
    })).toBe(opening);

    const observed = inspectorWorkspaceReducer(opening, {
      type: "workspace/open-progress",
      openRequestId: "open-current",
      snapshot: progress,
    });
    const requesting = inspectorWorkspaceReducer(observed, {
      type: "workspace/open-cancel-requested",
      openRequestId: "open-current",
    });
    const accepted = inspectorWorkspaceReducer(requesting, {
      type: "workspace/open-cancel-result",
      openRequestId: "open-current",
      accepted: true,
    });

    expect(observed.openAttempts["open-current"]?.snapshot).toEqual(progress);
    expect(requesting.openAttempts["open-current"]?.cancelRequest).toBe("requesting");
    expect(accepted.openAttempts["open-current"]?.cancelRequest).toBe("accepted");
    expect(inspectorWorkspaceReducer(accepted, {
      type: "workspace/open-cancel-result",
      openRequestId: "open-stale",
      accepted: false,
    })).toBe(accepted);
    expect(inspectorWorkspaceReducer(accepted, {
      type: "workspace/open-cancelled", openRequestId: "open-current",
    }).openAttempts["open-current"]).toBeUndefined();
  });

  test("addresses Stored payload as a structural child of its physical Page", () => {
    const pageRoute = {
      root: "file",
      file: parquetRoute({
        page: "page",
        rowGroup: 0,
        column: 1,
        parquetPage: 2,
      }),
    } satisfies InspectionRoute;
    const storedPayloadRoute = {
      root: "file",
      file: parquetRoute({
        page: "page-stored-payload",
        rowGroup: 0,
        column: 1,
        parquetPage: 2,
      }),
    } satisfies InspectionRoute;

    expect(inspectionRouteKey(pageRoute)).toBe(
      "file/row-groups/0/columns/1/pages/2",
    );
    expect(inspectionRouteKey(storedPayloadRoute)).toBe(
      "file/row-groups/0/columns/1/pages/2/stored-payload",
    );
    expect(addressedPhysicalPage(pageRoute)).toEqual({
      rowGroup: 0,
      column: 1,
      parquetPage: 2,
    });
    expect(addressedPhysicalPage(storedPayloadRoute)).toEqual({
      rowGroup: 0,
      column: 1,
      parquetPage: 2,
    });
  });

  test("synthesizes a fresh query draft from top-level Parquet metadata", () => {
    const state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-schema-query", "2026-08-01T09:00:00Z")),
    );
    const draft = getSessionState(state, "session-schema-query")?.queryDraft;

    expect(draft).toStartWith("SELECT\n");
    expect(draft).toContain('  "vendor_id",');
    expect(draft).toContain('  "pickup_at",');
    expect(draft).toContain('  "payment",');
    expect(draft).toEndWith("\nFROM data");
    expect(draft).not.toContain("SELECT *");
  });

  test("opens every file read as a distinct Session and File Tab, even for one revision", () => {
    let state = createInspectorWorkspaceState();
    state = reduce(
      state,
      opened(seed("session-a", "2026-08-01T10:00:00Z")),
      opened(seed("session-b", "2026-08-01T10:01:00Z")),
    );

    expect(Object.keys(state.sessions)).toEqual(["session-a", "session-b"]);
    expect(getPaneState(state, "pane-1")?.tabIds).toEqual([
      "session-a",
      "session-b",
    ]);
    expect(getPaneState(state, "pane-1")?.activeTabId).toBe("session-b");
    expect(getSessionState(state, "session-a")?.duplicateOrdinal).toBe(1);
    expect(getSessionState(state, "session-b")?.duplicateOrdinal).toBe(2);
    expect(getSessionState(state, "session-a")?.overview).not.toBe(
      getSessionState(state, "session-b")?.overview,
    );
  });

  test("navigates every file structure depth inside the same File Tab", () => {
    let state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-a", "2026-08-01T10:00:00Z")),
      {
        type: "tab/navigate",
        sourceTabId: "session-a",
        route: { root: "file", file: parquetRoute({ page: "schema" }) },
      },
    );
    expect(getPaneState(state, "pane-1")?.tabIds).toEqual(["session-a"]);
    expect(getSessionTabState(state, "session-a")?.route).toEqual({
      root: "file",
      file: parquetRoute({ page: "schema" }),
    });
    state = reduce(
      state,
      {
        type: "tab/navigate",
        sourceTabId: "session-a",
        route: { root: "file", file: parquetRoute({ page: "row-group", rowGroup: 0 }) },
      },
      {
        type: "tab/navigate",
        sourceTabId: "session-a",
        route: {
          root: "file",
          file: parquetRoute({ page: "column-chunk", rowGroup: 0, column: 0 }),
        },
      },
      {
        type: "tab/navigate",
        sourceTabId: "session-a",
        route: {
          root: "file",
          file: parquetRoute({ page: "page", rowGroup: 0, column: 0, parquetPage: 2 }),
        },
      },
    );
    expect(getPaneState(state, "pane-1")?.tabIds).toEqual(["session-a"]);
    expect(getSessionTabState(state, "session-a")?.route).toEqual({
      root: "file",
      file: parquetRoute({ page: "page", rowGroup: 0, column: 0, parquetPage: 2 }),
    });
    expect(sessionTabReferenceCount(state, "session-a")).toBe(1);
    expect(state.nextTabOrdinal).toBe(1);
  });

  test("switches File and Query routes without duplicating the File Tab", () => {
    let state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-a", "2026-08-01T10:00:00Z")),
      {
        type: "tab/navigate",
        sourceTabId: "session-a",
        route: { root: "file", file: parquetRoute({ page: "schema" }) },
      },
      {
        type: "tab/navigate",
        sourceTabId: "session-a",
        route: { root: "query" },
      },
    );
    expect(getPaneState(state, "pane-1")?.tabIds).toEqual(["session-a"]);
    expect(getSessionTabState(state, "session-a")?.route).toEqual({ root: "query" });

    state = reduce(state, {
      type: "tab/navigate",
      sourceTabId: "session-a",
      route: { root: "file", file: parquetRoute({ page: "schema" }) },
    });
    expect(getPaneState(state, "pane-1")?.activeTabId).toBe("session-a");
    expect(getPaneState(state, "pane-1")?.tabIds).toEqual(["session-a"]);
  });

  test("releases a Session only after its File and Run Tabs both close", () => {
    let state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-a", "2026-08-01T10:00:00Z")),
      { type: "run/started", sessionId: "session-a", tabId: "session-a" },
      {
        type: "run/succeeded",
        sessionId: "session-a",
        tabId: "session-a",
        query: run("run-a"),
      },
      { type: "tab/close", tabId: "session-a" },
    );
    expect(getSessionState(state, "session-a")).not.toBeNull();
    expect(getTabState(state, "run-tab-1")).not.toBeNull();

    state = reduce(state, ...closeFinal("session-a", "run-tab-1", "close-run-a"));
    expect(getSessionState(state, "session-a")).toBeNull();
    expect(sessionTabReferenceCount(state, "session-a")).toBe(0);
  });

  test("retains and tombstones the final Tab until native Session close settles", () => {
    const scope = { kind: "file" as const };
    const scopeKey = inspectionPreviewScopeKey(scope);
    let state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-a", "2026-08-01T10:00:00Z")),
      {
        type: "preview/started",
        sessionId: "session-a",
        tabId: "session-a",
        requestId: "preview-before-close",
        scope,
        scopeKey,
        offset: 0,
        limit: 50,
      },
      {
        type: "session/close-started",
        sessionId: "session-a",
        tabId: "session-a",
        requestId: "close-a",
      },
    );

    expect(getSessionState(state, "session-a")?.closeRequest?.requestId)
      .toBe("close-a");
    expect(getSessionTabState(state, "session-a")?.preview).toBeNull();
    expect(projectSessionState(state, "session-a")?.tab.closing).toBe(true);
    expect(getPaneState(state, "pane-1")?.tabIds).toEqual(["session-a"]);

    const routeBefore = getSessionTabState(state, "session-a")?.route;
    state = reduce(
      state,
      {
        type: "tab/navigate",
        sourceTabId: "session-a",
        route: { root: "query" },
      },
      { type: "run/started", sessionId: "session-a", tabId: "session-a" },
      {
        type: "session/close-failed",
        sessionId: "session-a",
        tabId: "session-a",
        requestId: "stale-close",
        error: "stale failure",
      },
    );
    expect(getSessionTabState(state, "session-a")?.route).toEqual(routeBefore);
    expect(state.runningSessionIds).toEqual([]);
    expect(projectSessionState(state, "session-a")?.tab.closing).toBe(true);

    state = reduce(state, {
      type: "session/close-failed",
      sessionId: "session-a",
      tabId: "session-a",
      requestId: "close-a",
      error: "native close failed",
    });
    expect(projectSessionState(state, "session-a")?.tab.closing).toBe(false);
    expect(getSessionState(state, "session-a")?.error).toBe("native close failed");
    expect(getSessionState(state, "session-a")?.errorCategory)
      .toBe("sessionLifecycle");

    state = reduce(
      state,
      ...closeFinal("session-a", "session-a", "close-a-retry"),
    );
    expect(getSessionState(state, "session-a")).toBeNull();
    expect(getPaneState(state, "pane-1")?.tabIds).toEqual([]);
  });

  test("moves a Run Tab without cloning its Session", () => {
    let state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-a", "2026-08-01T10:00:00Z")),
      opened(seed("session-b", "2026-08-01T10:01:00Z")),
      { type: "run/started", sessionId: "session-a", tabId: "session-a" },
      {
        type: "run/succeeded",
        sessionId: "session-a",
        tabId: "session-a",
        query: run("run-a"),
      },
    );
    const sessionBeforeMove = getSessionState(state, "session-a");
    state = reduce(state, {
      type: "tab/split",
      tabId: "run-tab-1",
      targetPaneId: "pane-1",
      direction: "right",
    });
    expect(findSessionPaneId(state, "session-a")).toBe("pane-1");
    expect(getPaneState(state, "pane-2")?.tabIds).toEqual(["run-tab-1"]);
    expect(getSessionState(state, "session-a")).toBe(sessionBeforeMove);
    expect(Object.keys(state.sessions)).toHaveLength(2);
  });

  test("opens Latest Revision independently, copying draft and a valid route but not Run or metadata", () => {
    const sourceRoute: InspectionRoute = {
      root: "file",
      file: parquetRoute({ page: "column-chunk", rowGroup: 3, column: 4 }),
    };
    let state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-old", "2026-08-01T10:00:00Z", {
        latestRun: run("run-old"),
        metadata: metadata(),
      })),
      { type: "tab/navigate", sourceTabId: "session-old", route: sourceRoute },
      {
        type: "session/set-query-draft",
        sessionId: "session-old",
        sql: "SELECT count(*) FROM data",
      },
      opened(
        seed("session-new", "2026-08-01T10:05:00Z", {
          overview: { rowGroupCount: 2, leafColumnCount: 15 },
        }),
        "other-column",
        "session-old",
      ),
    );

    const oldSession = getSessionState(state, "session-old");
    const newSession = getSessionState(state, "session-new");
    expect(oldSession?.latestRun?.runId).toBe("run-old");
    expect(newSession?.latestRun).toBeNull();
    expect(newSession?.queryDraft).toBe("SELECT count(*) FROM data");
    expect(getSessionTabState(state, "session-new")?.route).toEqual({
      root: "file",
      file: parquetRoute({ page: "row-groups" }),
    });
    expect(newSession?.metadata.rowGroups).toEqual([]);
    expect(newSession?.scrollByRoute).toEqual({});
    expect(findSessionPaneId(state, "session-old")).toBe("pane-1");
    expect(findSessionPaneId(state, "session-new")).toBe("pane-2");
    expect(getLeafPaneIds(state.layout)).toEqual(["pane-1", "pane-2"]);
  });

  test("falls back to the nearest valid ancestor for changed native structure", () => {
    const overview = overviewFor("route-session", {
      rowGroupCount: 2,
      leafColumnCount: 2,
      schema: [{
        id: "root",
        name: "root",
        logicalType: "struct",
        logicalTypeFamily: "nested",
        physicalType: "GROUP",
        physicalTypeFamily: "nested",
        repetition: "REQUIRED",
        children: [{
          id: "known-field",
          name: "known",
          logicalType: "Utf8",
          logicalTypeFamily: "text",
          physicalType: "BYTE_ARRAY",
          physicalTypeFamily: "binary",
          repetition: "OPTIONAL",
        }],
      }],
    });

    expect(normalizeInspectionRoute(
      { root: "file", file: parquetRoute({ page: "schema-field", fieldId: "missing" }) },
      overview,
      null,
    )).toEqual({ root: "file", file: parquetRoute({ page: "schema" }) });
    expect(normalizeInspectionRoute(
      { root: "file", file: parquetRoute({ page: "column-chunk", rowGroup: 1, column: 9 }) },
      overview,
      null,
    )).toEqual({ root: "file", file: parquetRoute({ page: "row-group", rowGroup: 1 }) });
    expect(normalizeInspectionRoute(
      { root: "file", file: parquetRoute({ page: "column-chunk", rowGroup: 9, column: 0 }) },
      overview,
      null,
    )).toEqual({ root: "file", file: parquetRoute({ page: "row-groups" }) });
    expect(normalizeInspectionRoute(
      {
        root: "file",
        file: parquetRoute({ page: "page", rowGroup: 1, column: 1, parquetPage: 4 }),
      },
      overview,
      null,
    )).toEqual({
      root: "file",
      file: parquetRoute({ page: "page", rowGroup: 1, column: 1, parquetPage: 4 }),
    });
    expect(normalizeInspectionRoute(
      {
        root: "file",
        file: parquetRoute({ page: "page", rowGroup: 1, column: 1, parquetPage: -1 }),
      },
      overview,
      null,
    )).toEqual({
      root: "file",
      file: parquetRoute({ page: "column-chunk", rowGroup: 1, column: 1 }),
    });
    expect(normalizeInspectionRoute(
      {
        root: "file",
        file: parquetRoute({
          page: "page-stored-payload",
          rowGroup: 1,
          column: 1,
          parquetPage: -1,
        }),
      },
      overview,
      null,
    )).toEqual({
      root: "file",
      file: parquetRoute({ page: "column-chunk", rowGroup: 1, column: 1 }),
    });
    expect(normalizeInspectionRoute(
      { root: "run", page: "plans" },
      overview,
      null,
    )).toEqual({ root: "query" });
    expect(normalizeInspectionRoute(
      { root: "file", file: parquetRoute({ page: "schema-field", fieldId: "known-field" }) },
      overview,
      null,
    )).toEqual({
      root: "file",
      file: parquetRoute({ page: "schema-field", fieldId: "known-field" }),
    });
  });

  test("does not carry a physical Page identity into a fresh Revision", () => {
    const overview = overviewFor("fresh-session", {
      rowGroupCount: 4,
      leafColumnCount: 4,
    });

    expect(routeForLatestRevision({
      root: "file",
      file: parquetRoute({ page: "page", rowGroup: 2, column: 3, parquetPage: 8 }),
    }, overview)).toEqual({
      root: "file",
      file: parquetRoute({ page: "column-chunk", rowGroup: 2, column: 3 }),
    });
    expect(routeForLatestRevision({
      root: "file",
      file: parquetRoute({
        page: "page-stored-payload",
        rowGroup: 2,
        column: 3,
        parquetPage: 8,
      }),
    }, overview)).toEqual({
      root: "file",
      file: parquetRoute({ page: "column-chunk", rowGroup: 2, column: 3 }),
    });
    expect(routeForLatestRevision({
      root: "file",
      file: parquetRoute({ page: "row-group", rowGroup: 2 }),
    }, overview)).toEqual({
      root: "file",
      file: parquetRoute({ page: "row-group", rowGroup: 2 }),
    });
  });

  test("keeps metadata paging, busy state, errors, and scroll scoped to the Session", () => {
    const page = {
      items: [{ ...mockRowGroups[0], ordinal: 100 }],
      offset: 100,
      limit: 100,
      total: 101,
    };
    let state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-a", "2026-08-01T10:00:00Z")),
      opened(seed("session-b", "2026-08-01T10:01:00Z")),
      {
        type: "metadata/row-groups-started",
        sessionId: "session-a",
        requestId: "rows-a",
        subjectKey: "session",
        offset: 100,
        limit: 100,
      },
      {
        type: "metadata/row-groups-loaded",
        sessionId: "session-a",
        requestId: "rows-a",
        subjectKey: "session",
        page,
      },
      {
        type: "session/set-scroll",
        sessionId: "session-a",
        route: { root: "file", file: parquetRoute({ page: "row-groups" }) },
        top: 240,
        left: 18,
      },
      {
        type: "metadata/column-chunks-started",
        sessionId: "session-b",
        requestId: "columns-b",
        subjectKey: "session",
        rowGroup: 0,
        offset: 0,
        limit: 100,
      },
      {
        type: "metadata/column-chunks-failed",
        sessionId: "session-b",
        requestId: "columns-b",
        subjectKey: "session",
        rowGroup: 0,
        offset: 0,
        limit: 100,
        error: "Could not read columns",
      },
    );

    expect(getSessionState(state, "session-a")?.metadata.rowGroupOffset).toBe(100);
    expect(getSessionState(state, "session-b")?.metadata.rowGroups).toEqual([]);
    expect(getSessionState(state, "session-a")?.scrollByRoute["file/row-groups"]).toEqual({
      top: 240,
      left: 18,
    });
    expect(getSessionState(state, "session-b")?.error).toBe("Could not read columns");

    state = reduce(
      state,
      ...closeFinal("session-a", "session-a", "close-session-a"),
      {
        type: "metadata/row-groups-loaded",
        sessionId: "session-a",
        requestId: "rows-a",
        subjectKey: "session",
        page,
      },
    );
    expect(getSessionState(state, "session-a")).toBeNull();
    expect(getPaneState(state, "pane-1")?.tabIds).toEqual(["session-b"]);
  });

  test("projects metadata busy only while the current Route consumes that request", () => {
    let state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-a", "2026-08-01T10:00:00Z", {
        metadata: metadata(),
        route: { root: "file", file: parquetRoute({ page: "row-groups" }) },
      })),
      {
        type: "metadata/row-groups-started",
        sessionId: "session-a",
        requestId: "rows-next",
        subjectKey: "session",
        offset: 100,
        limit: 100,
      },
    );
    expect(projectSessionState(state, "session-a")?.ui.busy).toBe("row-groups");

    state = reduce(state, {
      type: "tab/navigate",
      sourceTabId: "session-a",
      route: { root: "file", file: parquetRoute({ page: "overview" }) },
    });
    expect(projectSessionState(state, "session-a")?.ui.busy).toBeNull();
    expect(getSessionState(state, "session-a")?.pendingMetadata?.requestId)
      .toBe("rows-next");

    state = reduce(
      state,
      {
        type: "tab/navigate",
        sourceTabId: "session-a",
        route: {
          root: "file",
          file: parquetRoute({ page: "row-group", rowGroup: 0 }),
        },
      },
      {
        type: "metadata/column-chunks-started",
        sessionId: "session-a",
        requestId: "columns-current",
        subjectKey: "session",
        rowGroup: 0,
        offset: 0,
        limit: 100,
      },
    );
    expect(projectSessionState(state, "session-a")?.ui.busy).toBe("columns");

    state = reduce(state, {
      type: "tab/navigate",
      sourceTabId: "session-a",
      route: { root: "file", file: parquetRoute({ page: "schema" }) },
    });
    expect(projectSessionState(state, "session-a")?.ui.busy).toBeNull();
    expect(getSessionState(state, "session-a")?.pendingMetadata?.requestId)
      .toBe("columns-current");
  });

  test("keeps initial prefetch visible but hides later manifest paging from ready routes", () => {
    let state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-initial", "2026-08-01T10:00:00Z")),
      {
        type: "metadata/row-groups-started",
        sessionId: "session-initial",
        requestId: "rows-initial",
        subjectKey: "session",
        offset: 0,
        limit: 100,
      },
    );
    expect(projectSessionState(state, "session-initial")?.ui.busy)
      .toBe("row-groups");

    state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-paimon", "2026-08-01T10:01:00Z", {
        overview: { ...mockPaimonOverview, sessionId: "session-paimon" },
        route: { root: "file", file: paimonRoute({ page: "manifests" }) },
        metadata: {
          ...metadata(),
          parquetSubjectKey: null,
          rowGroups: [],
          rowGroupTotal: 0,
          columnChunks: {},
          manifests: { status: "available", offset: 0, limit: 100, total: 0, items: [] },
        },
      })),
      {
        type: "metadata/manifests-started",
        sessionId: "session-paimon",
        requestId: "manifests-next",
        offset: 100,
        limit: 100,
      },
    );
    expect(projectSessionState(state, "session-paimon")?.ui.busy)
      .toBe("manifests");

    state = reduce(state, {
      type: "tab/navigate",
      sourceTabId: "session-paimon",
      route: { root: "file", file: paimonRoute({ page: "overview" }) },
    });
    expect(projectSessionState(state, "session-paimon")?.ui.busy).toBeNull();
    expect(getSessionState(state, "session-paimon")?.pendingMetadata?.requestId)
      .toBe("manifests-next");
  });

  test("admits one metadata target and ignores reverse-order Row Group completions", () => {
    const firstPage = {
      items: [{ ...mockRowGroups[0], ordinal: 0 }],
      offset: 0,
      limit: 100,
      total: 201,
    };
    const secondPage = {
      items: [{ ...mockRowGroups[0], ordinal: 100 }],
      offset: 100,
      limit: 100,
      total: 201,
    };
    let state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-a", "2026-08-01T10:00:00Z")),
      {
        type: "metadata/row-groups-started",
        sessionId: "session-a",
        requestId: "rows-old",
        subjectKey: "session",
        offset: 0,
        limit: 100,
      },
    );
    const duplicate = inspectorWorkspaceReducer(state, {
      type: "metadata/row-groups-started",
      sessionId: "session-a",
      requestId: "rows-duplicate",
      subjectKey: "session",
      offset: 0,
      limit: 100,
    });
    expect(duplicate).toBe(state);

    state = reduce(
      state,
      {
        type: "metadata/row-groups-started",
        sessionId: "session-a",
        requestId: "rows-new",
        subjectKey: "session",
        offset: 100,
        limit: 100,
      },
      {
        type: "metadata/row-groups-loaded",
        sessionId: "session-a",
        requestId: "rows-old",
        subjectKey: "session",
        page: firstPage,
      },
    );
    expect(getSessionState(state, "session-a")?.pendingMetadata?.requestId)
      .toBe("rows-new");
    expect(getSessionState(state, "session-a")?.metadata.rowGroups).toEqual([]);

    state = reduce(state, {
      type: "metadata/row-groups-loaded",
      sessionId: "session-a",
      requestId: "rows-new",
      subjectKey: "session",
      page: secondPage,
    });
    expect(getSessionState(state, "session-a")?.pendingMetadata).toBeNull();
    expect(getSessionState(state, "session-a")?.metadata.rowGroupOffset).toBe(100);
  });

  test("keeps matching ordinals from distinct Parquet subjects separate", () => {
    const tableFilePage = {
      items: [{ ...mockRowGroups[0], ordinal: 0 }],
      offset: 0,
      limit: 100,
      total: 1,
    };
    let state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-a", "2026-08-01T10:00:00Z")),
      {
        type: "metadata/row-groups-started",
        sessionId: "session-a",
        requestId: "rows-file-a",
        subjectKey: "file:opaque-a",
        offset: 0,
        limit: 100,
      },
      {
        type: "metadata/row-groups-started",
        sessionId: "session-a",
        requestId: "rows-file-b",
        subjectKey: "file:opaque-b",
        offset: 0,
        limit: 100,
      },
      {
        type: "metadata/row-groups-loaded",
        sessionId: "session-a",
        requestId: "rows-file-a",
        subjectKey: "file:opaque-a",
        page: tableFilePage,
      },
    );

    expect(getSessionState(state, "session-a")?.pendingMetadata?.requestId)
      .toBe("rows-file-b");
    expect(getSessionState(state, "session-a")?.metadata.rowGroups).toEqual([]);

    state = reduce(state, {
      type: "metadata/row-groups-loaded",
      sessionId: "session-a",
      requestId: "rows-file-b",
      subjectKey: "file:opaque-b",
      page: tableFilePage,
    });
    expect(getSessionState(state, "session-a")?.pendingMetadata).toBeNull();
    expect(getSessionState(state, "session-a")?.metadata.rowGroups)
      .toEqual(tableFilePage.items);
  });

  test("never projects one Paimon data file's Parquet window under another", () => {
    const entries = makeMockPaimonEntries("mf-0").filter(
      (entry) => entry.drillIn.status === "available",
    );
    const firstReference = entries[0].drillIn.status === "available"
      ? entries[0].drillIn.fileReference
      : "unreachable";
    const secondReference = entries[1].drillIn.status === "available"
      ? entries[1].drillIn.fileReference
      : "unreachable";
    const routeFor = (
      entry: number,
      fileReference: string,
      within: { page: "row-group"; rowGroup: number } | null = {
        page: "row-group",
        rowGroup: 0,
      },
    ): InspectionRoute => ({
      root: "file",
      file: paimonRoute({
        page: "data-file",
        manifest: "mf-0",
        entry,
        fileReference,
        within,
      }),
    });
    let state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-a", "2026-08-01T10:00:00Z", {
        overview: { ...mockPaimonOverview, sessionId: "session-a" },
        route: routeFor(entries[0].ordinal, firstReference),
        metadata: {
          ...emptyMetadata(),
          parquetSubjectKey: `file:${firstReference}`,
          rowGroups: mockRowGroups.slice(0, 1),
          rowGroupOffset: 0,
          rowGroupLimit: 100,
          rowGroupTotal: 1,
          columnChunks: { 0: firstColumnPage },
          pages: {},
          outlinePages: {},
          manifests: null,
          manifestEntries: {},
        },
      })),
    );
    expect(nestedRowGroups(state)).toHaveLength(1);

    state = reduce(state, {
      type: "tab/navigate",
      sourceTabId: "session-a",
      route: routeFor(entries[0].ordinal, firstReference, null),
    });
    expect(nestedRowGroups(state)).toHaveLength(1);

    const previewScope = { kind: "file" as const };
    const previewScopeKey = inspectionPreviewScopeKey(
      previewScope,
      firstReference,
    );
    state = reduce(state, {
      type: "preview/started",
      sessionId: "session-a",
      tabId: "session-a",
      requestId: "preview-file-a",
      scope: previewScope,
      scopeKey: previewScopeKey,
      offset: 0,
      limit: 50,
    });
    expect(getSessionTabState(state, "session-a")?.preview?.loading).toBe(true);

    state = reduce(state, {
      type: "tab/navigate",
      sourceTabId: "session-a",
      route: routeFor(entries[1].ordinal, secondReference, null),
    });
    const projected = projectSessionState(state, "session-a");
    expect(projected?.data.targetKind === "paimonTable"
      ? projected.data.nested?.rowGroups
      : "not-paimon").toEqual([]);
    expect(projected?.ui.selectedColumn).toBeNull();
    expect(getSessionTabState(state, "session-a")?.preview).toBeNull();

    state = reduce(state, {
      type: "preview/failed",
      sessionId: "session-a",
      tabId: "session-a",
      requestId: "preview-file-a",
      scope: previewScope,
      scopeKey: previewScopeKey,
      offset: 0,
      limit: 50,
      error: "stale A preview",
    });
    expect(getSessionTabState(state, "session-a")?.preview).toBeNull();
  });

  test("ignores reverse-order Column Chunk success and failure", () => {
    const newerPage = { ...firstColumnPage, offset: 100 };
    let state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-a", "2026-08-01T10:00:00Z")),
      {
        type: "metadata/column-chunks-started",
        sessionId: "session-a",
        requestId: "columns-old",
        subjectKey: "session",
        rowGroup: 0,
        offset: 0,
        limit: 100,
      },
      {
        type: "metadata/column-chunks-started",
        sessionId: "session-a",
        requestId: "columns-new",
        subjectKey: "session",
        rowGroup: 0,
        offset: 100,
        limit: 100,
      },
      {
        type: "metadata/column-chunks-failed",
        sessionId: "session-a",
        requestId: "columns-old",
        subjectKey: "session",
        rowGroup: 0,
        offset: 0,
        limit: 100,
        error: "stale failure",
      },
      {
        type: "metadata/column-chunks-loaded",
        sessionId: "session-a",
        requestId: "columns-old",
        subjectKey: "session",
        rowGroup: 0,
        page: firstColumnPage,
      },
    );
    expect(getSessionState(state, "session-a")?.pendingMetadata?.requestId)
      .toBe("columns-new");
    expect(getSessionState(state, "session-a")?.error).toBeNull();
    expect(getSessionState(state, "session-a")?.metadata.columnChunks).toEqual({});

    state = reduce(state, {
      type: "metadata/column-chunks-loaded",
      sessionId: "session-a",
      requestId: "columns-new",
      subjectKey: "session",
      rowGroup: 0,
      page: newerPage,
    });
    expect(getSessionState(state, "session-a")?.metadata.columnChunks[0])
      .toEqual(newerPage);
  });

  test("retains Column paths across route pages and independent Outline loads", () => {
    const laterColumn = {
      ...firstChunks[0],
      ordinal: 100,
      path: "late_column",
    };
    const laterPage: ColumnChunkPage = {
      status: "available",
      offset: 100,
      limit: 100,
      total: 101,
      items: [laterColumn],
    };
    let state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-a", "2026-08-01T10:00:00Z", {
        metadata: { ...metadata(), columnPaths: {} },
      })),
      {
        type: "metadata/column-chunks-started",
        sessionId: "session-a",
        requestId: "columns-route",
        subjectKey: "session",
        rowGroup: 0,
        offset: 0,
        limit: 100,
      },
      {
        type: "metadata/column-chunks-loaded",
        sessionId: "session-a",
        requestId: "columns-route",
        subjectKey: "session",
        rowGroup: 0,
        page: firstColumnPage,
      },
    );
    expect(getSessionState(state, "session-a")?.metadata.columnPaths[
      0
    ]).toBe(firstChunks[0].path);

    state = reduce(
      state,
      {
        type: "metadata/outline-column-chunks-started",
        sessionId: "session-a",
        requestId: "columns-outline",
        subjectKey: "session",
        rowGroup: 0,
        offset: 100,
        limit: 100,
      },
      {
        type: "metadata/outline-column-chunks-loaded",
        sessionId: "session-a",
        requestId: "columns-outline",
        subjectKey: "session",
        rowGroup: 0,
        page: laterPage,
      },
    );
    const metadataAfterOutline = getSessionState(state, "session-a")?.metadata;
    expect(metadataAfterOutline?.columnChunks[0]).toEqual(firstColumnPage);
    expect(metadataAfterOutline?.columnPaths).toMatchObject({
      0: firstChunks[0].path,
      100: "late_column",
    });
  });

  test("keeps an Outline Column projection across same-subject Row Group paging", () => {
    const laterPage: ColumnChunkPage = {
      status: "available",
      offset: 100,
      limit: 100,
      total: 101,
      items: [{ ...firstChunks[0], ordinal: 100, path: "late_column" }],
    };
    const rowGroupPage = {
      items: mockRowGroups.slice(0, 1),
      offset: 0,
      limit: 100,
      total: mockRowGroups.length,
    };
    let state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-a", "2026-08-01T10:00:00Z", {
        metadata: metadata(),
      })),
      {
        type: "metadata/outline-column-chunks-started",
        sessionId: "session-a",
        requestId: "columns-outline",
        subjectKey: "session",
        rowGroup: 0,
        offset: 100,
        limit: 100,
      },
      {
        type: "metadata/row-groups-started",
        sessionId: "session-a",
        requestId: "rows-route",
        subjectKey: "session",
        offset: 0,
        limit: 100,
      },
      {
        type: "metadata/row-groups-loaded",
        sessionId: "session-a",
        requestId: "rows-route",
        subjectKey: "session",
        page: rowGroupPage,
      },
    );
    expect(getSessionState(state, "session-a")?.pendingOutlineColumn?.requestId)
      .toBe("columns-outline");

    state = reduce(state, {
      type: "metadata/outline-column-chunks-loaded",
      sessionId: "session-a",
      requestId: "columns-outline",
      subjectKey: "session",
      rowGroup: 0,
      page: laterPage,
    });
    expect(getSessionState(state, "session-a")?.metadata.columnPaths[100])
      .toBe("late_column");

    state = reduce(
      state,
      {
        type: "metadata/outline-column-chunks-started",
        sessionId: "session-a",
        requestId: "old-subject-outline",
        subjectKey: "session",
        rowGroup: 0,
        offset: 0,
        limit: 100,
      },
      {
        type: "metadata/row-groups-started",
        sessionId: "session-a",
        requestId: "new-subject-rows",
        subjectKey: "file:new-subject",
        offset: 0,
        limit: 100,
      },
      {
        type: "metadata/row-groups-loaded",
        sessionId: "session-a",
        requestId: "new-subject-rows",
        subjectKey: "file:new-subject",
        page: rowGroupPage,
      },
    );
    expect(getSessionState(state, "session-a")?.pendingOutlineColumn).toBeNull();
  });

  test("keeps physical Page windows and inline preview paging Session-local", () => {
    const items = makeMockParquetPages(0, 0);
    const page: ParquetPagePage = {
      status: "available",
      rowGroup: 0,
      column: 0,
      offset: 0,
      limit: 100,
      total: items.length,
      items,
      warnings: [],
    };
    const scope = {
      kind: "columnChunk" as const,
      rowGroup: 0,
      column: 0,
    };
    const scopeKey = inspectionPreviewScopeKey(scope);
    const requestId = "preview-a";
    const preview = {
      kind: "rows" as const,
      evidenceOrigin: "native" as const,
      semantics: "columnValues" as const,
      offset: 50,
      limit: 50,
      total: 500,
      columns: [{ name: "id", type: "Int64", typeFamily: "number" as const }],
      rows: [[50], [51]],
      positions: {
        kind: "parquet" as const,
        rowGroupOrdinals: [0, 0],
        pageOrdinals: [null, null],
        pageRowOffsets: [null, null],
      },
      capturedColumns: 1,
      totalColumns: 1,
      byteLimited: false,
      warnings: [],
    };
    let state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-a", "2026-08-01T10:00:00Z")),
      opened(seed("session-b", "2026-08-01T10:01:00Z")),
      {
        type: "tab/navigate",
        sourceTabId: "session-a",
        route: {
          root: "file",
          file: parquetRoute({ page: "column-chunk", rowGroup: 0, column: 0 }),
        },
      },
      {
        type: "metadata/pages-started",
        sessionId: "session-a",
        route: {
          root: "file",
          file: parquetRoute({ page: "column-chunk", rowGroup: 0, column: 0 }),
        },
        requestId: "pages-a",
        rowGroup: 0,
        column: 0,
        offset: 0,
        limit: 100,
      },
      {
        type: "metadata/pages-loaded",
        sessionId: "session-a",
        requestId: "pages-a",
        route: {
          root: "file",
          file: parquetRoute({ page: "column-chunk", rowGroup: 0, column: 0 }),
        },
        page,
      },
      {
        type: "preview/started",
        sessionId: "session-a",
        tabId: "session-a",
        requestId,
        scope,
        scopeKey,
        offset: 50,
        limit: 50,
      },
      {
        type: "preview/loaded",
        sessionId: "session-a",
        tabId: "session-a",
        requestId,
        scope,
        scopeKey,
        offset: 50,
        limit: 50,
        data: preview,
      },
    );

    expect(getSessionState(state, "session-a")?.metadata.pages[
      parquetPageCollectionKey(0, 0)
    ]?.items).toEqual(items);
    expect(getSessionTabState(state, "session-a")?.preview?.data).toEqual(preview);
    expect(getSessionState(state, "session-b")?.metadata.pages).toEqual({});
    expect(getSessionTabState(state, "session-b")?.preview).toBeNull();
  });

  test("keeps Page Detail replaceable and rejects stale route completions", () => {
    const pageOneRoute = {
      root: "file" as const,
      file: parquetRoute({
        page: "page",
        rowGroup: 0,
        column: 1,
        parquetPage: 1,
      }),
    };
    const pageTwoRoute = {
      root: "file" as const,
      file: parquetRoute({
        page: "page",
        rowGroup: 0,
        column: 1,
        parquetPage: 2,
      }),
    };
    const pageOneScope = {
      kind: "page" as const,
      rowGroup: 0,
      column: 1,
      page: 1,
    };
    let state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-a", "2026-08-01T10:00:00Z", {
        route: pageOneRoute,
      })),
      {
        type: "preview/started",
        sessionId: "session-a",
        tabId: "session-a",
        requestId: "preview-one",
        scope: pageOneScope,
        scopeKey: inspectionPreviewScopeKey(pageOneScope),
        offset: 0,
        limit: 50,
      },
      {
        type: "page-detail/started",
        sessionId: "session-a",
        tabId: "session-a",
        requestId: "detail-one",
        subjectKey: "session",
        rowGroup: 0,
        column: 1,
        page: 1,
      },
    );
    expect(getSessionTabState(state, "session-a")?.pageDetail).toMatchObject({
      requestId: "detail-one",
      loading: true,
      data: null,
    });
    expect(getSessionTabState(state, "session-a")?.preview?.loading).toBe(true);

    state = reduce(state, {
      type: "tab/navigate",
      sourceTabId: "session-a",
      route: pageTwoRoute,
    });
    expect(getSessionTabState(state, "session-a")?.pageDetail).toBeNull();

    state = reduce(state, {
      type: "page-detail/loaded",
      sessionId: "session-a",
      tabId: "session-a",
      requestId: "detail-one",
      subjectKey: "session",
      rowGroup: 0,
      column: 1,
      page: 1,
      data: makeMockParquetPageDetail(0, 1, 1),
    });
    expect(getSessionTabState(state, "session-a")?.pageDetail).toBeNull();

    state = reduce(
      state,
      {
        type: "page-detail/started",
        sessionId: "session-a",
        tabId: "session-a",
        requestId: "detail-two",
        subjectKey: "session",
        rowGroup: 0,
        column: 1,
        page: 2,
      },
      {
        type: "page-detail/loaded",
        sessionId: "session-a",
        tabId: "session-a",
        requestId: "detail-two",
        subjectKey: "session",
        rowGroup: 0,
        column: 1,
        page: 2,
        data: makeMockParquetPageDetail(0, 1, 2),
      },
    );
    expect(projectSessionState(state, "session-a")?.data.pageDetail?.data)
      .toMatchObject({ rowGroup: 0, column: 1, page: 2 });

    const metadataState = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-metadata", "2026-08-01T10:02:00Z", {
        route: pageOneRoute,
      })),
      {
        type: "metadata/pages-started",
        sessionId: "session-metadata",
        route: pageOneRoute,
        requestId: "pages-one",
        rowGroup: 0,
        column: 1,
        offset: 0,
        limit: 100,
      },
      {
        type: "page-detail/started",
        sessionId: "session-metadata",
        tabId: "session-metadata",
        requestId: "detail-during-pages",
        subjectKey: "session",
        rowGroup: 0,
        column: 1,
        page: 1,
      },
    );
    expect(getSessionState(metadataState, "session-metadata")?.pendingMetadata)
      .toMatchObject({ requestId: "pages-one" });
    expect(getSessionTabState(metadataState, "session-metadata")?.pageDetail)
      .toMatchObject({ requestId: "detail-during-pages", loading: true });
  });

  test("dismisses Physical entries without changing its Page route or Preview", () => {
    const route = {
      root: "file" as const,
      file: parquetRoute({
        page: "page",
        rowGroup: 0,
        column: 1,
        parquetPage: 1,
      }),
    };
    const scope = {
      kind: "page" as const,
      rowGroup: 0,
      column: 1,
      page: 1,
    };
    let state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-a", "2026-08-01T10:00:00Z", { route })),
      {
        type: "preview/started",
        sessionId: "session-a",
        tabId: "session-a",
        requestId: "preview-one",
        scope,
        scopeKey: inspectionPreviewScopeKey(scope),
        offset: 0,
        limit: 50,
      },
      {
        type: "page-detail/started",
        sessionId: "session-a",
        tabId: "session-a",
        requestId: "detail-one",
        subjectKey: "session",
        rowGroup: 0,
        column: 1,
        page: 1,
      },
    );
    const before = getTabState(state, "session-a");
    if (before?.kind !== "file") throw new Error("Expected a File Tab");

    state = reduce(state, {
      type: "page-detail/dismissed",
      sessionId: "session-a",
      tabId: "session-a",
    });
    const after = getTabState(state, "session-a");
    if (after?.kind !== "file") throw new Error("Expected a File Tab");
    expect(after.route).toBe(before.route);
    expect(after.preview).toBe(before.preview);
    expect(after.pageDetail).toBeNull();

    state = reduce(state, {
      type: "page-detail/loaded",
      sessionId: "session-a",
      tabId: "session-a",
      requestId: "detail-one",
      subjectKey: "session",
      rowGroup: 0,
      column: 1,
      page: 1,
      data: makeMockParquetPageDetail(0, 1, 1),
    });
    expect(getSessionTabState(state, "session-a")?.pageDetail).toBeNull();
  });

  test("starts Page Detail only on the exact physical Page Route", () => {
    const pageRoute = {
      root: "file" as const,
      file: parquetRoute({ page: "page", rowGroup: 0, column: 1, parquetPage: 2 }),
    };
    const storedPayloadRoute = {
      root: "file" as const,
      file: parquetRoute({
        page: "page-stored-payload",
        rowGroup: 0,
        column: 1,
        parquetPage: 2,
      }),
    };
    const request = {
      type: "page-detail/started" as const,
      sessionId: "session-a",
      tabId: "session-a",
      requestId: "detail-two",
      subjectKey: "session",
      rowGroup: 0,
      column: 1,
      page: 2,
    };
    let state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-a", "2026-08-01T10:00:00Z", { route: pageRoute })),
      request,
    );
    expect(getSessionTabState(state, "session-a")?.pageDetail).toMatchObject({
      requestId: "detail-two",
      loading: true,
    });

    const storedPayloadOnlyState = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-bytes", "2026-08-01T10:00:00Z", {
        route: storedPayloadRoute,
      })),
      { ...request, sessionId: "session-bytes", tabId: "session-bytes" },
    );
    expect(getSessionTabState(storedPayloadOnlyState, "session-bytes")?.pageDetail)
      .toBeNull();

    state = reduce(state, {
      type: "page-detail/loaded",
      sessionId: "session-a",
      tabId: "session-a",
      requestId: "detail-two",
      subjectKey: "session",
      rowGroup: 0,
      column: 1,
      page: 2,
      data: makeMockParquetPageDetail(0, 1, 2),
    });
    expect(getSessionTabState(state, "session-a")?.pageDetail?.data).toMatchObject({
      page: 2,
    });
    state = reduce(state, {
      type: "tab/navigate",
      sourceTabId: "session-a",
      route: storedPayloadRoute,
    });
    expect(getSessionTabState(state, "session-a")?.pageDetail?.data).toMatchObject({
      page: 2,
    });
  });

  test("keeps Page metadata windows reachable through Stored payload", () => {
    const items = makeMockParquetPages(0, 1);
    const pageRoute = {
      root: "file" as const,
      file: parquetRoute({
        page: "page",
        rowGroup: 0,
        column: 1,
        parquetPage: items[0].ordinal,
      }),
    };
    let state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-a", "2026-08-01T10:00:00Z", {
        route: pageRoute,
      })),
      {
        type: "metadata/pages-started",
        sessionId: "session-a",
        route: pageRoute,
        requestId: "pages-for-physical-page",
        rowGroup: 0,
        column: 1,
        offset: 0,
        limit: 100,
      },
      {
        type: "metadata/pages-loaded",
        sessionId: "session-a",
        route: pageRoute,
        requestId: "pages-for-physical-page",
        page: {
          status: "available",
          rowGroup: 0,
          column: 1,
          offset: 0,
          limit: 100,
          total: items.length,
          items,
          warnings: [],
        },
      },
    );
    expect(getSessionState(state, "session-a")?.metadata.pages["0:1"]?.items)
      .toEqual(items);

    state = reduce(state, {
      type: "tab/navigate",
      sourceTabId: "session-a",
      route: {
        root: "file",
        file: parquetRoute({
          page: "page-stored-payload",
          rowGroup: 0,
          column: 1,
          parquetPage: items[0].ordinal,
        }),
      },
    });
    expect(getSessionState(state, "session-a")?.metadata.pages["0:1"]?.items)
      .toEqual(items);
  });

  test("loads Outline Page windows without occupying route metadata state", () => {
    const outlineItems = makeMockParquetPages(0, 0);
    const routeItems = makeMockParquetPages(0, 1);
    const outlinePage: ParquetPagePage = {
      status: "available",
      rowGroup: 0,
      column: 0,
      offset: 0,
      limit: 100,
      total: outlineItems.length,
      items: outlineItems,
      warnings: [],
    };
    const routePage: ParquetPagePage = {
      status: "available",
      rowGroup: 0,
      column: 1,
      offset: 0,
      limit: 100,
      total: routeItems.length,
      items: routeItems,
      warnings: [],
    };
    const route: InspectionRoute = {
      root: "file",
      file: parquetRoute({ page: "column-chunk", rowGroup: 0, column: 1 }),
    };
    let state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-a", "2026-08-01T10:00:00Z")),
      { type: "tab/navigate", sourceTabId: "session-a", route },
      {
        type: "metadata/outline-pages-started",
        sessionId: "session-a",
        requestId: "outline-pages",
        subjectKey: "session",
        rowGroup: 0,
        column: 0,
        offset: 0,
        limit: 100,
      },
    );

    expect(getSessionState(state, "session-a")?.pendingOutlinePage)
      .toMatchObject({ requestId: "outline-pages", rowGroup: 0, column: 0 });
    expect(getSessionState(state, "session-a")?.pendingMetadata).toBeNull();
    expect(projectSessionState(state, "session-a")?.ui.busy).toBe("outline-pages");
    expect(projectSessionState(state, "session-a")?.outline?.pendingPage)
      .toEqual({ rowGroup: 0, column: 0, offset: 0 });

    state = reduce(state, {
      type: "metadata/pages-started",
      sessionId: "session-a",
      route,
      requestId: "route-pages",
      rowGroup: 0,
      column: 1,
      offset: 0,
      limit: 100,
    });
    expect(getSessionState(state, "session-a")?.pendingMetadata?.requestId)
      .toBe("route-pages");
    expect(getSessionState(state, "session-a")?.pendingOutlinePage?.requestId)
      .toBe("outline-pages");

    state = reduce(state, {
      type: "metadata/outline-pages-loaded",
      sessionId: "session-a",
      requestId: "outline-pages",
      subjectKey: "session",
      page: outlinePage,
    });
    expect(getSessionState(state, "session-a")?.pendingOutlinePage).toBeNull();
    expect(getSessionState(state, "session-a")?.pendingMetadata?.requestId)
      .toBe("route-pages");
    expect(getSessionState(state, "session-a")?.metadata.outlinePages[
      parquetPageCollectionKey(0, 0)
    ]).toEqual(outlinePage);
    expect(getSessionTabState(state, "session-a")?.route).toEqual(route);

    state = reduce(state, {
      type: "metadata/pages-loaded",
      sessionId: "session-a",
      requestId: "route-pages",
      route,
      page: routePage,
    });
    expect(getSessionState(state, "session-a")?.metadata.pages[
      parquetPageCollectionKey(0, 1)
    ]).toEqual(routePage);
    expect(getSessionState(state, "session-a")?.metadata.outlinePages[
      parquetPageCollectionKey(0, 0)
    ]).toEqual(outlinePage);
  });

  test("bounds Outline Page windows and rejects completion after a subject refresh", () => {
    let state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-a", "2026-08-01T10:00:00Z")),
    );
    for (let column = 0; column < 5; column += 1) {
      const items = makeMockParquetPages(0, column);
      const requestId = `outline-${column}`;
      state = reduce(
        state,
        {
          type: "metadata/outline-pages-started",
          sessionId: "session-a",
          requestId,
          subjectKey: "session",
          rowGroup: 0,
          column,
          offset: 0,
          limit: 100,
        },
        {
          type: "metadata/outline-pages-loaded",
          sessionId: "session-a",
          requestId,
          subjectKey: "session",
          page: {
            status: "available",
            rowGroup: 0,
            column,
            offset: 0,
            limit: 100,
            total: items.length,
            items,
            warnings: [],
          },
        },
      );
    }
    expect(Object.keys(
      getSessionState(state, "session-a")?.metadata.outlinePages ?? {},
    )).toEqual([
      parquetPageCollectionKey(0, 1),
      parquetPageCollectionKey(0, 2),
      parquetPageCollectionKey(0, 3),
      parquetPageCollectionKey(0, 4),
    ]);

    state = reduce(state, {
      type: "metadata/outline-pages-started",
      sessionId: "session-a",
      requestId: "outline-stale-subject",
      subjectKey: "session",
      rowGroup: 1,
      column: 0,
      offset: 0,
      limit: 100,
    });
    expect(inspectorWorkspaceReducer(state, {
      type: "run/started",
      sessionId: "session-a",
      tabId: "session-a",
    })).toBe(state);

    const refreshedRows = {
      items: mockRowGroups.slice(0, 1),
      offset: 0,
      limit: 100,
      total: 1,
    };
    state = reduce(
      state,
      {
        type: "metadata/row-groups-started",
        sessionId: "session-a",
        requestId: "rows-new-subject",
        subjectKey: "file:replacement",
        offset: 0,
        limit: 100,
      },
      {
        type: "metadata/row-groups-loaded",
        sessionId: "session-a",
        requestId: "rows-new-subject",
        subjectKey: "file:replacement",
        page: refreshedRows,
      },
    );
    expect(getSessionState(state, "session-a")?.pendingOutlinePage).toBeNull();
    expect(getSessionState(state, "session-a")?.metadata.outlinePages).toEqual({});

    const staleItems = makeMockParquetPages(1, 0);
    state = reduce(state, {
      type: "metadata/outline-pages-loaded",
      sessionId: "session-a",
      requestId: "outline-stale-subject",
      subjectKey: "session",
      page: {
        status: "available",
        rowGroup: 1,
        column: 0,
        offset: 0,
        limit: 100,
        total: staleItems.length,
        items: staleItems,
        warnings: [],
      },
    });
    expect(getSessionState(state, "session-a")?.metadata.outlinePages).toEqual({});
  });

  test("drops Page request evidence after the File Tab navigates away", () => {
    const items = makeMockParquetPages(0, 0);
    const page: ParquetPagePage = {
      status: "available",
      rowGroup: 0,
      column: 0,
      offset: 0,
      limit: 100,
      total: items.length,
      items,
      warnings: [],
    };
    let state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-a", "2026-08-01T10:00:00Z")),
      {
        type: "tab/navigate",
        sourceTabId: "session-a",
        route: {
          root: "file",
          file: parquetRoute({ page: "column-chunk", rowGroup: 0, column: 0 }),
        },
      },
      {
        type: "metadata/pages-started",
        sessionId: "session-a",
        route: {
          root: "file",
          file: parquetRoute({ page: "column-chunk", rowGroup: 0, column: 0 }),
        },
        requestId: "pages-late",
        rowGroup: 0,
        column: 0,
        offset: 0,
        limit: 100,
      },
      {
        type: "tab/navigate",
        sourceTabId: "session-a",
        route: { root: "file", file: parquetRoute({ page: "schema" }) },
      },
      {
        type: "metadata/pages-loaded",
        sessionId: "session-a",
        requestId: "pages-late",
        route: {
          root: "file",
          file: parquetRoute({ page: "column-chunk", rowGroup: 0, column: 0 }),
        },
        page,
      },
    );

    expect(getSessionState(state, "session-a")?.pendingMetadata).toBeNull();
    expect(getSessionState(state, "session-a")?.metadata.pages[
      parquetPageCollectionKey(0, 0)
    ]).toBeUndefined();
  });

  test("keeps only the newest Page request completion for a Session", () => {
    const oldItems = makeMockParquetPages(0, 0);
    const newItems = makeMockParquetPages(0, 1);
    const oldPage: ParquetPagePage = {
      status: "available",
      rowGroup: 0,
      column: 0,
      offset: 0,
      limit: 100,
      total: oldItems.length,
      items: oldItems,
      warnings: [],
    };
    const newPage: ParquetPagePage = {
      status: "available",
      rowGroup: 0,
      column: 1,
      offset: 0,
      limit: 100,
      total: newItems.length,
      items: newItems,
      warnings: [],
    };
    let state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-a", "2026-08-01T10:00:00Z")),
      {
        type: "tab/navigate",
        sourceTabId: "session-a",
        route: {
          root: "file",
          file: parquetRoute({ page: "column-chunk", rowGroup: 0, column: 1 }),
        },
      },
      {
        type: "metadata/pages-started",
        sessionId: "session-a",
        route: {
          root: "file",
          file: parquetRoute({ page: "column-chunk", rowGroup: 0, column: 0 }),
        },
        requestId: "pages-old",
        rowGroup: 0,
        column: 0,
        offset: 0,
        limit: 100,
      },
      {
        type: "metadata/pages-started",
        sessionId: "session-a",
        route: {
          root: "file",
          file: parquetRoute({ page: "column-chunk", rowGroup: 0, column: 1 }),
        },
        requestId: "pages-new",
        rowGroup: 0,
        column: 1,
        offset: 0,
        limit: 100,
      },
      {
        type: "metadata/pages-loaded",
        sessionId: "session-a",
        requestId: "pages-old",
        route: {
          root: "file",
          file: parquetRoute({ page: "column-chunk", rowGroup: 0, column: 0 }),
        },
        page: oldPage,
      },
    );

    expect(projectSessionState(state, "session-a")?.ui.busy).toBe("pages");
    expect(getSessionState(state, "session-a")?.pendingMetadata?.requestId)
      .toBe("pages-new");
    expect(getSessionState(state, "session-a")?.metadata.pages).toEqual({});

    state = reduce(state, {
      type: "metadata/pages-loaded",
      sessionId: "session-a",
      requestId: "pages-new",
      route: {
        root: "file",
        file: parquetRoute({ page: "column-chunk", rowGroup: 0, column: 1 }),
      },
      page: newPage,
    });
    expect(projectSessionState(state, "session-a")?.ui.busy).toBeNull();
    expect(getSessionState(state, "session-a")?.metadata.pages[
      parquetPageCollectionKey(0, 1)
    ]).toEqual(newPage);
  });

  test("an old Page failure cannot release a superseding request", () => {
    let state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-a", "2026-08-01T10:00:00Z")),
      {
        type: "tab/navigate",
        sourceTabId: "session-a",
        route: {
          root: "file",
          file: parquetRoute({ page: "column-chunk", rowGroup: 0, column: 1 }),
        },
      },
      {
        type: "metadata/pages-started",
        sessionId: "session-a",
        route: {
          root: "file",
          file: parquetRoute({ page: "column-chunk", rowGroup: 0, column: 0 }),
        },
        requestId: "pages-old",
        rowGroup: 0,
        column: 0,
        offset: 0,
        limit: 100,
      },
      {
        type: "metadata/pages-started",
        sessionId: "session-a",
        route: {
          root: "file",
          file: parquetRoute({ page: "column-chunk", rowGroup: 0, column: 1 }),
        },
        requestId: "pages-new",
        rowGroup: 0,
        column: 1,
        offset: 0,
        limit: 100,
      },
      {
        type: "metadata/pages-failed",
        sessionId: "session-a",
        requestId: "pages-old",
        route: {
          root: "file",
          file: parquetRoute({ page: "column-chunk", rowGroup: 0, column: 0 }),
        },
        rowGroup: 0,
        column: 0,
        offset: 0,
        limit: 100,
        error: "old failure",
      },
    );

    expect(projectSessionState(state, "session-a")?.ui.busy).toBe("pages");
    expect(getSessionState(state, "session-a")?.error).toBeNull();

    state = reduce(state, {
      type: "metadata/pages-failed",
      sessionId: "session-a",
      requestId: "pages-new",
      route: {
        root: "file",
        file: parquetRoute({ page: "column-chunk", rowGroup: 0, column: 1 }),
      },
      rowGroup: 0,
      column: 1,
      offset: 0,
      limit: 100,
      error: "current failure",
    });
    expect(projectSessionState(state, "session-a")?.ui.busy).toBeNull();
    expect(getSessionState(state, "session-a")?.error).toBe("current failure");
  });

  test("clears route-local preview and ignores its late completion after navigation", () => {
    const scope = { kind: "file" as const };
    const scopeKey = inspectionPreviewScopeKey(scope);
    const requestId = "preview-late";
    const latePreview = {
      kind: "unavailable" as const,
      evidenceOrigin: "native" as const,
      code: "late",
      message: "late completion",
      warnings: [],
    };
    let state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-a", "2026-08-01T10:00:00Z")),
      {
        type: "preview/started",
        sessionId: "session-a",
        tabId: "session-a",
        requestId,
        scope,
        scopeKey,
        offset: 0,
        limit: 50,
      },
      {
        type: "tab/navigate",
        sourceTabId: "session-a",
        route: { root: "file", file: parquetRoute({ page: "row-group", rowGroup: 0 }) },
      },
      {
        type: "preview/loaded",
        sessionId: "session-a",
        tabId: "session-a",
        requestId,
        scope,
        scopeKey,
        offset: 0,
        limit: 50,
        data: latePreview,
      },
    );

    expect(getSessionTabState(state, "session-a")?.route).toEqual({
      root: "file",
      file: parquetRoute({ page: "row-group", rowGroup: 0 }),
    });
    expect(getSessionTabState(state, "session-a")?.preview).toBeNull();
    expect(projectSessionState(state, "session-a")?.ui.busy).toBeNull();
  });

  test("admits Preview paging in the File Tab and ignores stale terminals", () => {
    const scope = { kind: "file" as const };
    const scopeKey = inspectionPreviewScopeKey(scope);
    const staleData = {
      kind: "unavailable" as const,
      evidenceOrigin: "native" as const,
      code: "stale",
      message: "stale preview",
      warnings: [],
    };
    let state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-a", "2026-08-01T10:00:00Z")),
      {
        type: "preview/started",
        sessionId: "session-a",
        tabId: "session-a",
        requestId: "preview-old",
        scope,
        scopeKey,
        offset: 0,
        limit: 50,
      },
    );
    const duplicate = inspectorWorkspaceReducer(state, {
      type: "preview/started",
      sessionId: "session-a",
      tabId: "session-a",
      requestId: "preview-duplicate",
      scope,
      scopeKey,
      offset: 0,
      limit: 50,
    });
    expect(duplicate).toBe(state);

    state = reduce(
      state,
      {
        type: "preview/started",
        sessionId: "session-a",
        tabId: "session-a",
        requestId: "preview-new",
        scope,
        scopeKey,
        offset: 50,
        limit: 50,
      },
      {
        type: "preview/loaded",
        sessionId: "session-a",
        tabId: "session-a",
        requestId: "preview-old",
        scope,
        scopeKey,
        offset: 0,
        limit: 50,
        data: staleData,
      },
    );
    expect(getSessionTabState(state, "session-a")?.preview?.requestId)
      .toBe("preview-new");
    expect(getSessionTabState(state, "session-a")?.preview?.data).toBeNull();
    expect(projectSessionState(state, "session-a")?.ui.busy).toBe("preview");

    state = reduce(state, {
      type: "preview/failed",
      sessionId: "session-a",
      tabId: "session-a",
      requestId: "preview-new",
      scope,
      scopeKey,
      offset: 50,
      limit: 50,
      error: "current failure",
    });
    expect(getSessionTabState(state, "session-a")?.preview?.error)
      .toBe("current failure");
    expect(projectSessionState(state, "session-a")?.ui.busy).toBeNull();
  });

  test("inline preview never replaces the Session's Latest Run", () => {
    const scope = { kind: "file" as const };
    const scopeKey = inspectionPreviewScopeKey(scope);
    const latestRun = run("run-before-preview");
    const preview = {
      kind: "rows" as const,
      evidenceOrigin: "native" as const,
      semantics: "logicalRows" as const,
      offset: 0,
      limit: 50,
      total: 1,
      columns: [{ name: "id", type: "Int64", typeFamily: "number" as const }],
      rows: [[1]],
      positions: {
        kind: "parquet" as const,
        rowGroupOrdinals: [0],
        pageOrdinals: [null],
        pageRowOffsets: [null],
      },
      capturedColumns: 1,
      totalColumns: 1,
      byteLimited: false,
      warnings: [],
    };
    const state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-a", "2026-08-01T10:00:00Z", { latestRun })),
      {
        type: "preview/started",
        sessionId: "session-a",
        tabId: "session-a",
        requestId: "preview-current",
        scope,
        scopeKey,
        offset: 0,
        limit: 50,
      },
      {
        type: "preview/loaded",
        sessionId: "session-a",
        tabId: "session-a",
        requestId: "preview-current",
        scope,
        scopeKey,
        offset: 0,
        limit: 50,
        data: preview,
      },
    );

    expect(getSessionState(state, "session-a")?.latestRun).toBe(latestRun);
    expect(getSessionTabState(state, "session-a")?.route).toEqual({
      root: "file",
      file: parquetRoute({ page: "overview" }),
    });
  });

  test("replaces only the initiating Session latest Run and preserves it on failure", () => {
    let state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-a", "2026-08-01T10:00:00Z", {
        latestRun: run("run-a-old"),
      })),
      opened(seed("session-b", "2026-08-01T10:01:00Z", {
        latestRun: run("run-b"),
      })),
      {
        type: "tab/navigate",
        sourceTabId: "session-a",
        route: { root: "query" },
      },
      { type: "run/started", sessionId: "session-a", tabId: "session-a" },
      {
        type: "run/succeeded",
        sessionId: "session-a",
        tabId: "session-a",
        query: run("run-a-new"),
      },
    );

    expect(getSessionState(state, "session-a")?.latestRun?.runId).toBe("run-a-new");
    expect(getSessionTabState(state, "session-a")?.route).toEqual({ root: "query" });
    expect(getSessionTabState(state, "run-tab-1")?.route).toEqual({
      root: "run",
      page: "summary",
    });
    expect(getTabState(state, "run-tab-1")?.kind).toBe("run");
    expect(projectSessionState(state, "run-tab-1")?.data.query?.runId).toBe(
      "run-a-new",
    );
    expect(getSessionState(state, "session-b")?.latestRun?.runId).toBe("run-b");
    expect(state.runningSessionIds).toEqual([]);

    state = reduce(
      state,
      {
        type: "tab/navigate",
        sourceTabId: "session-a",
        route: { root: "query" },
      },
      { type: "run/started", sessionId: "session-a", tabId: "session-a" },
      {
        type: "run/succeeded",
        sessionId: "session-a",
        tabId: "session-a",
        query: run("run-a-without-summary"),
      },
    );
    expect(getSessionState(state, "session-a")?.latestRun?.runId).toBe(
      "run-a-without-summary",
    );
    expect(getPaneState(state, "pane-1")?.activeTabId).toBe("run-tab-2");
    expect(getPaneState(state, "pane-1")?.tabIds).toEqual([
      "session-a",
      "session-b",
      "run-tab-1",
      "run-tab-2",
    ]);
    expect(projectSessionState(state, "run-tab-1")?.data.query?.runId).toBe(
      "run-a-new",
    );
    expect(projectSessionState(state, "run-tab-2")?.data.query?.runId).toBe(
      "run-a-without-summary",
    );

    state = reduce(
      state,
      {
        type: "tab/navigate",
        sourceTabId: "run-tab-1",
        route: { root: "run", page: "plans" },
      },
      {
        type: "tab/navigate",
        sourceTabId: "session-a",
        route: { root: "run", page: "results" },
      },
    );
    expect(getSessionTabState(state, "run-tab-1")?.route).toEqual({
      root: "run",
      page: "plans",
    });
    expect(getSessionTabState(state, "run-tab-2")?.route).toEqual({
      root: "run",
      page: "summary",
    });
    expect(getPaneState(state, "pane-1")?.tabIds).toHaveLength(4);
    expect(getPaneState(state, "pane-1")?.activeTabId).toBe("run-tab-1");

    state = reduce(
      state,
      { type: "run/started", sessionId: "session-a", tabId: "session-a" },
      {
        type: "run/failed",
        sessionId: "session-a",
        tabId: "session-a",
        error: "SQL planning failed",
      },
    );
    expect(getSessionState(state, "session-a")?.latestRun?.runId).toBe(
      "run-a-without-summary",
    );
    expect(getSessionState(state, "session-a")?.error).toBe("SQL planning failed");
    expect(getSessionState(state, "session-a")?.errorCategory).toBe("query");
    expect(projectSessionState(state, "session-a")?.tab.hasError).toBe(true);

    state = reduce(state, {
      type: "session/dismiss-error",
      sessionId: "session-a",
    });
    expect(getSessionState(state, "session-a")?.error).toBeNull();
    expect(getSessionState(state, "session-a")?.errorCategory).toBeNull();
    expect(projectSessionState(state, "session-a")?.tab.hasError).toBe(false);
  });

  test("a completed Run Tab freezes its producing Worker epoch", () => {
    const producer = {
      workerGroupId: "prisena.plugin.parquet.v1",
      entryReference: "entry-a",
      epochReference: "entry-a:1",
    };
    const state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-a", "2026-08-01T10:00:00Z", {
        overview: { worker: producer },
      })),
      { type: "tab/navigate", sourceTabId: "session-a", route: { root: "query" } },
      { type: "run/started", sessionId: "session-a", tabId: "session-a" },
      { type: "run/succeeded", sessionId: "session-a", tabId: "session-a",
        query: mockParquetPluginRun("run-a") },
    );
    const tab = getSessionTabState(state, "run-tab-1");
    expect(tab?.kind).toBe("run");
    if (tab?.kind === "run") {
      expect(tab.producer).toEqual(producer);
      expect(tab.producer).not.toBe(producer);
      expect(Object.isFrozen(tab.producer)).toBe(true);
      producer.epochReference = "entry-a:2";
      expect(tab.producer?.epochReference).toBe("entry-a:1");
    }
  });

  test("keeps a running Session open until its query reaches a terminal state", () => {
    let state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-a", "2026-08-01T10:00:00Z")),
      { type: "run/started", sessionId: "session-a", tabId: "session-a" },
      { type: "tab/close", tabId: "session-a" },
    );

    expect(getSessionState(state, "session-a")).not.toBeNull();
    expect(state.runningSessionIds).toEqual(["session-a"]);

    state = reduce(
      state,
      {
        type: "run/succeeded",
        sessionId: "session-a",
        tabId: "session-a",
        query: run("run-a"),
      },
      { type: "tab/close", tabId: "session-a" },
    );
    expect(getSessionState(state, "session-a")).not.toBeNull();
    expect(getSessionTabState(state, "run-tab-1")?.route).toEqual({
      root: "run",
      page: "summary",
    });

    state = reduce(state, ...closeFinal("session-a", "run-tab-1", "close-run-a"));
    expect(getSessionState(state, "session-a")).toBeNull();
    expect(state.runningSessionIds).toEqual([]);
  });

  test("moves one existing Tab without cloning or changing Session-owned state", () => {
    let state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-a", "2026-08-01T10:00:00Z")),
      opened(seed("session-b", "2026-08-01T10:01:00Z", {
        latestRun: run("run-b"),
      })),
      {
        type: "tab/split",
        tabId: "session-b",
        targetPaneId: "pane-1",
        direction: "right",
      },
    );
    const before = getSessionState(state, "session-b");
    const targetPaneId = findSessionPaneId(state, "session-b");
    expect(targetPaneId).toBe("pane-2");
    expect(Object.keys(state.sessions)).toHaveLength(2);

    state = reduce(state, {
      type: "tab/move",
      tabId: "session-b",
      targetPaneId: "pane-1",
      targetIndex: 0,
    });

    expect(getSessionState(state, "session-b")).toBe(before);
    expect(getPaneState(state, "pane-1")?.tabIds).toEqual(["session-b", "session-a"]);
    expect(getPaneState(state, "pane-2")).toBeNull();
    expect(state.layout).toEqual({ kind: "pane", paneId: "pane-1" });
  });

  test("moves every Tab of a Pane in one group transition", () => {
    let state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-a", "2026-08-01T10:00:00Z")),
      opened(seed("session-b", "2026-08-01T10:01:00Z")),
      opened(seed("session-c", "2026-08-01T10:02:00Z")),
      {
        type: "tab/split",
        tabId: "session-b",
        targetPaneId: "pane-1",
        direction: "right",
      },
      { type: "tab/move", tabId: "session-c", targetPaneId: "pane-2" },
      { type: "tab/activate", paneId: "pane-2", tabId: "session-b" },
    );
    expect(getPaneState(state, "pane-2")?.tabIds)
      .toEqual(["session-b", "session-c"]);

    state = reduce(state, {
      type: "pane/move",
      sourcePaneId: "pane-2",
      targetPaneId: "pane-1",
    });

    expect(getPaneState(state, "pane-1")?.tabIds)
      .toEqual(["session-a", "session-b", "session-c"]);
    // The Tab the user was looking at stays active, not the last appended one.
    expect(getPaneState(state, "pane-1")?.activeTabId).toBe("session-b");
    expect(getPaneState(state, "pane-2")).toBeNull();
    expect(state.layout).toEqual({ kind: "pane", paneId: "pane-1" });
    expect(state.activePaneId).toBe("pane-1");
    expect(Object.keys(state.sessions)).toHaveLength(3);
  });

  test("splits a whole group into a fresh Pane beside its target", () => {
    let state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-a", "2026-08-01T10:00:00Z")),
      opened(seed("session-b", "2026-08-01T10:01:00Z")),
      opened(seed("session-c", "2026-08-01T10:02:00Z")),
      {
        type: "tab/split",
        tabId: "session-b",
        targetPaneId: "pane-1",
        direction: "right",
      },
      { type: "tab/move", tabId: "session-c", targetPaneId: "pane-2" },
      {
        type: "pane/split",
        sourcePaneId: "pane-2",
        targetPaneId: "pane-1",
        direction: "down",
      },
    );

    // pane-2 emptied and contracted, leaving pane-1 stacked above pane-3.
    expect(getPaneState(state, "pane-2")).toBeNull();
    expect(getPaneState(state, "pane-3")?.tabIds)
      .toEqual(["session-b", "session-c"]);
    expect(getLeafPaneIds(state.layout)).toEqual(["pane-1", "pane-3"]);
    expect(state.layout).toMatchObject({
      kind: "split",
      orientation: "horizontal",
      first: { kind: "pane", paneId: "pane-1" },
      second: { kind: "pane", paneId: "pane-3" },
    });
  });

  test("refuses a group transition that would rebuild the same Pane", () => {
    const state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-a", "2026-08-01T10:00:00Z")),
    );
    expect(reduce(state, {
      type: "pane/move",
      sourcePaneId: "pane-1",
      targetPaneId: "pane-1",
    })).toBe(state);
    expect(reduce(state, {
      type: "pane/split",
      sourcePaneId: "pane-1",
      targetPaneId: "pane-1",
      direction: "right",
    })).toBe(state);
    expect(reduce(state, {
      type: "pane/move",
      sourcePaneId: "pane-9",
      targetPaneId: "pane-1",
    })).toBe(state);
  });

  test("contracts either empty side and retains one empty root Pane", () => {
    let state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-a", "2026-08-01T10:00:00Z")),
      opened(seed("session-b", "2026-08-01T10:01:00Z")),
      {
        type: "tab/split",
        tabId: "session-b",
        targetPaneId: "pane-1",
        direction: "right",
      },
      ...closeFinal("session-a", "session-a", "close-session-a"),
    );
    expect(state.layout).toEqual({ kind: "pane", paneId: "pane-2" });
    expect(Object.keys(state.panes)).toEqual(["pane-2"]);

    state = reduce(state, ...closeFinal("session-b", "session-b", "close-session-b"));
    expect(state.layout).toEqual({ kind: "pane", paneId: "pane-2" });
    expect(getPaneState(state, "pane-2")?.tabIds).toEqual([]);
    expect(getPaneState(state, "pane-2")?.activeTabId).toBeNull();
  });

  test("creates recursive directional splits without a two-Pane cap", () => {
    let state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-a", "2026-08-01T10:00:00Z")),
      opened(seed("session-b", "2026-08-01T10:01:00Z")),
      opened(seed("session-c", "2026-08-01T10:02:00Z")),
      {
        type: "tab/split",
        tabId: "session-b",
        targetPaneId: "pane-1",
        direction: "right",
      },
      {
        type: "tab/split",
        tabId: "session-c",
        targetPaneId: "pane-1",
        direction: "down",
      },
    );
    expect(getLeafPaneIds(state.layout)).toEqual(["pane-1", "pane-3", "pane-2"]);
    expect(findSessionPaneId(state, "session-c")).toBe("pane-3");

    const first: WorkspaceSplitNode = {
      kind: "split",
      id: "split-a",
      orientation: "vertical",
      ratio: 50,
      first: { kind: "pane", paneId: "a" },
      second: { kind: "pane", paneId: "b" },
    };
    const nested = splitPaneNode(first, "b", "c", "split-b", "down", 60);
    expect(getLeafPaneIds(nested)).toEqual(["a", "b", "c"]);
    expect(nested.kind === "split" && nested.second.kind === "split"
      ? nested.second.orientation
      : null).toBe("horizontal");
  });

  test("resizes a nested split by id without changing unrelated branches", () => {
    let state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-a", "2026-08-01T10:00:00Z")),
      opened(seed("session-b", "2026-08-01T10:01:00Z")),
      {
        type: "tab/split",
        tabId: "session-b",
        targetPaneId: "pane-1",
        direction: "right",
      },
    );
    const splitId = state.layout.kind === "split" ? state.layout.id : "missing";
    state = reduce(
      state,
      { type: "layout/set-split-ratio", splitId, ratio: 95 },
    );
    expect(state.layout.kind === "split" ? state.layout.ratio : null).toBe(90);
  });

  test("projects legacy render data from one active Session without leaking another", () => {
    let state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-a", "2026-08-01T10:00:00Z", {
        metadata: metadata(),
        latestRun: run("run-a"),
      })),
      opened(seed("session-b", "2026-08-01T10:01:00Z")),
    );
    const projectedA = projectSessionState(state, "session-a");
    const projectedB = projectSessionState(state, "session-b");

    expect(projectedA?.data.overview?.sessionId).toBe("session-a");
    expect(projectedA?.tab.fileSize).toBe(mockOverview.fileSize);
    expect(projectedA?.data.query).toBeNull();
    expect(retainedRowGroups(projectedA)).toHaveLength(mockRowGroups.slice(0, 100).length);
    expect(projectedB?.data.overview?.sessionId).toBe("session-b");
    expect(projectedB?.data.query).toBeNull();
    expect(retainedRowGroups(projectedB)).toEqual([]);
  });

  test("keeps the admitted Workspace entry request completion", () => {
    let state = reduce(
      createInspectorWorkspaceState(),
      { type: "workspace-root/added", root: workspaceRoot },
      entryLoadStarted("request-old"),
      entryLoadStarted("request-new"),
      entryLoadSucceeded(
        "request-old",
        workspacePage(1, [{
          entryId: "stale-entry",
          structuralKind: "file",
          recognition: { status: "candidate", targetKind: "parquet" },
          name: "stale.parquet",
          relativeDisplayPath: "stale.parquet",
        }]),
      ),
    );

    expect(projectWorkspaceRootBinding(state)?.entries.status).toBe("loaded");
    expect(projectWorkspaceRootBinding(state)?.entries.items[0]?.entryId)
      .toBe("stale-entry");

    state = reduce(state, entryLoadSucceeded(
      "request-new",
      workspacePage(2, [{
        entryId: "current-entry",
        structuralKind: "file",
        recognition: { status: "candidate", targetKind: "parquet" },
        name: "current.parquet",
        relativeDisplayPath: "current.parquet",
      }]),
    ));
    const entries = projectWorkspaceRootBinding(state)?.entries;
    expect(entries?.status).toBe("loaded");
    expect(entries?.items.map((entry) => entry.entryId)).toEqual(["stale-entry"]);
  });

  test("appends an opaque cursor page without duplicating entries", () => {
    const firstEntry = {
      entryId: "entry-a",
      structuralKind: "file" as const,
      recognition: { status: "candidate" as const, targetKind: "parquet" as const },
      name: "a.parquet",
      relativeDisplayPath: "a.parquet",
    };
    const secondEntry = {
      entryId: "entry-b",
      structuralKind: "file" as const,
      recognition: { status: "candidate" as const, targetKind: "parquet" as const },
      name: "b.parquet",
      relativeDisplayPath: "b.parquet",
    };
    let state = reduce(
      createInspectorWorkspaceState(),
      { type: "workspace-root/added", root: workspaceRoot },
      entryLoadStarted("page-1"),
      entryLoadSucceeded("page-1", {
        ...workspacePage(1, [firstEntry]),
        nextCursor: "opaque-cursor",
      }),
      entryLoadStarted("page-2", undefined, "opaque-cursor"),
      entryLoadSucceeded(
        "page-2",
        workspacePage(1, [firstEntry, secondEntry]),
        undefined,
        "opaque-cursor",
      ),
    );

    const entries = projectWorkspaceRootBinding(state)?.entries;
    expect(entries?.items.map((entry) => entry.entryId)).toEqual([
      "entry-a",
      "entry-b",
    ]);
    expect(entries?.nextCursor).toBeUndefined();
  });

  test("rejects a duplicate Load more request while its cursor is in flight", () => {
    const firstEntry = {
      entryId: "entry-a",
      structuralKind: "file" as const,
      recognition: { status: "candidate" as const, targetKind: "parquet" as const },
      name: "a.parquet",
      relativeDisplayPath: "a.parquet",
    };
    const ready = reduce(
      createInspectorWorkspaceState(),
      { type: "workspace-root/added", root: workspaceRoot },
      entryLoadStarted("page-1"),
      entryLoadSucceeded("page-1", {
        ...workspacePage(1, [firstEntry]),
        nextCursor: "opaque-cursor",
      }),
    );
    const loading = inspectorWorkspaceReducer(
      ready,
      entryLoadStarted("page-2", undefined, "opaque-cursor"),
    );
    const duplicate = inspectorWorkspaceReducer(
      loading,
      entryLoadStarted("page-3", undefined, "opaque-cursor"),
    );

    expect(duplicate).toBe(loading);
    expect(projectWorkspaceRootBinding(duplicate)?.entries.status).toBe("loading");
  });

  test("opening a folder replaces the Workspace Root without closing open Tabs", () => {
    const otherRoot: WorkspaceRoot = {
      kind: "localDirectory",
      rootId: "root-b",
      displayName: "Archive",
      displayPath: "/Archive",
    };
    let state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-a", "2026-08-01T10:00:00Z")),
      { type: "workspace-root/added", root: workspaceRoot },
      entryLoadStarted("request-a"),
      entryLoadSucceeded("request-a", workspacePage(1, [{
        entryId: "entry-a",
        structuralKind: "file",
        recognition: { status: "candidate", targetKind: "parquet" },
        name: "a.parquet",
        relativeDisplayPath: "a.parquet",
      }])),
    );

    expect(projectWorkspaceRootBinding(state)?.entries.items).toHaveLength(1);

    state = reduce(state, { type: "workspace-root/added", root: otherRoot });

    // The new Root supersedes the old one outright: its tree is gone, not
    // merged, and the Tabs opened from it stay open because a Tab owns its
    // own Revision rather than borrowing the Root's.
    expect(projectWorkspaceRootBinding(state)?.rootId).toBe("root-b");
    expect(projectWorkspaceRootBinding(state)?.entries.items).toEqual([]);
    expect(getSessionState(state, "session-a")).not.toBeNull();
    expect(getPaneState(state, "pane-1")?.tabIds).toEqual(["session-a"]);
  });

  test("re-opening the Root already open keeps the tree it already listed", () => {
    let state = reduce(
      createInspectorWorkspaceState(),
      { type: "workspace-root/added", root: workspaceRoot },
      entryLoadStarted("request-a"),
      entryLoadSucceeded("request-a", workspacePage(1, [{
        entryId: "entry-a",
        structuralKind: "file",
        recognition: { status: "candidate", targetKind: "parquet" },
        name: "a.parquet",
        relativeDisplayPath: "a.parquet",
      }])),
    );

    state = reduce(state, { type: "workspace-root/added", root: workspaceRoot });

    expect(projectWorkspaceRootBinding(state)?.entries.items).toHaveLength(1);
  });

  test("removing a Workspace Root rejects late pages without closing open Tabs", () => {
    let state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-a", "2026-08-01T10:00:00Z")),
      { type: "workspace-root/added", root: workspaceRoot },
      entryLoadStarted("request-late"),
      {
        type: "workspace-root/removal-started",
        rootId: workspaceRoot.rootId,
        requestId: "remove-root",
      },
      entryLoadSucceeded("request-late", workspacePage(1, [])),
    );

    expect(projectWorkspaceRootBinding(state)?.removing).toBe(true);
    expect(projectWorkspaceRootBinding(state)?.entries.status).toBe("idle");
    expect(inspectorWorkspaceReducer(state, {
      type: "workspace-root/removal-started",
      rootId: workspaceRoot.rootId,
      requestId: "remove-duplicate",
    })).toBe(state);

    state = reduce(state, {
      type: "workspace-root/removal-succeeded",
      rootId: workspaceRoot.rootId,
      requestId: "remove-root",
    });

    expect(projectWorkspaceRootBinding(state)).toBeNull();
    expect(getSessionState(state, "session-a")).not.toBeNull();
    expect(getPaneState(state, "pane-1")?.tabIds).toEqual(["session-a"]);
  });

  test("native Root reconciliation unbinds stale discovery without closing open Tabs", () => {
    const state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-a", "2026-08-01T10:00:00Z")),
      { type: "workspace-root/added", root: workspaceRoot },
      entryLoadStarted("request-late"),
    );

    const synchronized = reduce(state, {
      type: "workspace-root/native-synchronized",
      root: null,
    });

    expect(projectWorkspaceRootBinding(synchronized)).toBeNull();
    expect(getSessionState(synchronized, "session-a")).not.toBeNull();
    expect(getPaneState(synchronized, "pane-1")?.tabIds).toEqual(["session-a"]);
    expect(inspectorWorkspaceReducer(synchronized, entryLoadSucceeded(
      "request-late",
      workspacePage(1, []),
    ))).toBe(synchronized);
  });

  test("restores a Workspace Root after matching removal failure", () => {
    let state = reduce(
      createInspectorWorkspaceState(),
      { type: "workspace-root/added", root: workspaceRoot },
      {
        type: "workspace-root/removal-started",
        rootId: workspaceRoot.rootId,
        requestId: "remove-root",
      },
      {
        type: "workspace-root/removal-failed",
        rootId: workspaceRoot.rootId,
        requestId: "remove-stale",
        error: "stale failure",
      },
    );
    expect(projectWorkspaceRootBinding(state)?.removing).toBe(true);
    expect(state.error).toBeNull();

    state = reduce(state, {
      type: "workspace-root/removal-failed",
      rootId: workspaceRoot.rootId,
      requestId: "remove-root",
      error: "native removal failed",
    });
    expect(projectWorkspaceRootBinding(state)?.removing).toBe(false);
    expect(state.error).toBe("native removal failed");
    expect(state.errorCategory).toBe("workspaceDiscovery");
  });

  test("a re-listed entry keeps the recognition its path already had", () => {
    const table = {
      entryId: "table-1",
      structuralKind: "directory" as const,
      recognition: { status: "candidate" as const, targetKind: "paimon" as const },
      name: "orders",
      relativeDisplayPath: "warehouse/orders",
    };
    let state = reduce(
      createInspectorWorkspaceState(),
      { type: "workspace-root/added", root: workspaceRoot },
      entryLoadStarted("root-1"),
      entryLoadSucceeded("root-1", workspacePage(1, [table])),
    );

    // The refresh re-lists the same path under a fresh Entry reference, and
    // recognition has not run again yet.
    state = reduce(
      state,
      entryLoadStarted("root-2"),
      entryLoadSucceeded("root-2", workspacePage(2, [{
        ...table,
        entryId: "table-2",
        recognition: { status: "checking" },
      }])),
    );

    // Without the carry-over the table row would spend the whole recognition
    // round trip as a plain directory: no badge, and a click that discloses
    // instead of opening it.
    const projected = projectWorkspaceRootBinding(state)?.entries.items[0];
    expect(projected?.entryId).toBe("table-2");
    expect(projected?.recognition).toEqual({
      status: "candidate",
      targetKind: "paimon",
    });
  });

  test("a re-listed path whose structural kind changed is recognized afresh", () => {
    const asDirectory = {
      entryId: "entry-1",
      structuralKind: "directory" as const,
      recognition: { status: "candidate" as const, targetKind: "paimon" as const },
      name: "orders",
      relativeDisplayPath: "warehouse/orders",
    };
    let state = reduce(
      createInspectorWorkspaceState(),
      { type: "workspace-root/added", root: workspaceRoot },
      entryLoadStarted("root-1"),
      entryLoadSucceeded("root-1", workspacePage(1, [asDirectory])),
    );

    state = reduce(
      state,
      entryLoadStarted("root-2"),
      entryLoadSucceeded("root-2", workspacePage(2, [{
        ...asDirectory,
        entryId: "entry-2",
        structuralKind: "file",
        recognition: { status: "checking" },
      }])),
    );

    // Same path, different thing: the previous answer says nothing about it.
    expect(projectWorkspaceRootBinding(state)?.entries.items[0]?.recognition)
      .toEqual({ status: "checking" });
  });

  test("a root refresh keeps the loaded tree visible until it replaces it", () => {
    const directory = {
      entryId: "directory-a",
      structuralKind: "directory" as const,
      recognition: { status: "notTarget" as const },
      name: "nested",
      relativeDisplayPath: "nested",
    };
    let state = reduce(
      createInspectorWorkspaceState(),
      { type: "workspace-root/added", root: workspaceRoot },
      entryLoadStarted("root-1"),
      entryLoadSucceeded("root-1", workspacePage(1, [directory])),
      entryLoadStarted("child-1", directory.entryId),
      entryLoadSucceeded(
        "child-1",
        workspacePage(1, [{
          entryId: "nested-file",
          parentEntryId: directory.entryId,
          structuralKind: "file",
          recognition: { status: "candidate", targetKind: "parquet" },
          name: "nested.parquet",
          relativeDisplayPath: "nested/nested.parquet",
        }], directory.entryId),
        directory.entryId,
      ),
    );
    expect(
      projectWorkspaceRootBinding(state)
        ?.entries.items[0]?.children?.items[0]?.entryId,
    ).toBe("nested-file");

    state = reduce(
      state,
      entryLoadStarted("root-2"),
    );
    // The refresh runs in place: the tree the user can read stays on screen,
    // and only the Generation is released so the mismatch check stands down.
    const refreshing = projectWorkspaceRootBinding(state)?.entries;
    expect(refreshing?.status).toBe("loading");
    expect(refreshing?.items.map((entry) => entry.entryId)).toEqual([directory.entryId]);
    expect(refreshing?.items[0]?.children?.items[0]?.entryId).toBe("nested-file");
    expect(state.workspaceRoot?.generation).toBeNull();
    expect(Object.keys(state.workspaceRoot?.collections ?? {}).sort())
      .toEqual(["@entry:directory-a", "@root"]);

    state = reduce(
      state,
      entryLoadSucceeded("root-2", workspacePage(2, [{
        entryId: "replacement",
        structuralKind: "file",
        recognition: { status: "candidate", targetKind: "parquet" },
        name: "replacement.parquet",
        relativeDisplayPath: "replacement.parquet",
      }])),
    );
    const projected = projectWorkspaceRootBinding(state)?.entries;
    expect(projected?.items.map((entry) => entry.entryId)).toEqual(["replacement"]);
    expect(state.workspaceRoot?.collections)
      .toHaveProperty("@root");
    expect(Object.keys(
      state.workspaceRoot?.collections ?? {},
    )).toEqual(["@root"]);
  });

  test("a failed refresh leaves the previously loaded tree on screen", () => {
    let state = reduce(
      createInspectorWorkspaceState(),
      { type: "workspace-root/added", root: workspaceRoot },
      entryLoadStarted("root-1"),
      entryLoadSucceeded("root-1", workspacePage(1, [{
        entryId: "entry-a",
        structuralKind: "file",
        recognition: { status: "candidate", targetKind: "parquet" },
        name: "a.parquet",
        relativeDisplayPath: "a.parquet",
      }])),
      entryLoadStarted("root-2"),
      entryLoadFailed("root-2", "native listing failed"),
    );

    const entries = projectWorkspaceRootBinding(state)?.entries;
    expect(entries?.status).toBe("error");
    expect(entries?.error).toBe("native listing failed");
    expect(entries?.items.map((entry) => entry.entryId)).toEqual(["entry-a"]);
  });

  test("a partial cursor-less child re-listing merges instead of restarting", () => {
    const directory = {
      entryId: "directory-a",
      structuralKind: "directory" as const,
      recognition: { status: "notTarget" as const },
      name: "nested",
      relativeDisplayPath: "nested",
    };
    const first = {
      entryId: "nested-a",
      parentEntryId: directory.entryId,
      structuralKind: "file" as const,
      recognition: { status: "candidate" as const, targetKind: "parquet" as const },
      name: "a.parquet",
      relativeDisplayPath: "nested/a.parquet",
    };
    const second = { ...first, entryId: "nested-b", name: "b.parquet" };
    let state = reduce(
      createInspectorWorkspaceState(),
      { type: "workspace-root/added", root: workspaceRoot },
      entryLoadStarted("root-1"),
      entryLoadSucceeded("root-1", workspacePage(1, [directory])),
      entryLoadStarted("child-1", directory.entryId),
      entryLoadSucceeded(
        "child-1",
        {
          ...workspacePage(1, [first], directory.entryId),
          nextCursor: "opaque-cursor",
        },
        directory.entryId,
      ),
      entryLoadStarted("child-2", directory.entryId, "opaque-cursor"),
      entryLoadSucceeded(
        "child-2",
        workspacePage(1, [second], directory.entryId),
        directory.entryId,
        "opaque-cursor",
      ),
    );
    expect(
      projectWorkspaceRootBinding(state)
        ?.entries.items[0]?.children?.items.map((entry) => entry.entryId),
    ).toEqual(["nested-a", "nested-b"]);

    // Re-listing the same directory serves the cached first page again. It is
    // a re-alignment, not a restart, so the second page stays loaded.
    state = reduce(
      state,
      entryLoadStarted("child-3", directory.entryId),
      entryLoadSucceeded(
        "child-3",
        {
          ...workspacePage(1, [first], directory.entryId),
          nextCursor: "opaque-cursor",
        },
        directory.entryId,
      ),
    );

    const children = projectWorkspaceRootBinding(state)
      ?.entries.items[0]?.children;
    expect(children?.status).toBe("loaded");
    expect(children?.items.map((entry) => entry.entryId))
      .toEqual(["nested-a", "nested-b"]);
  });

  test("a complete cursor-less child re-listing replaces what it listed before", () => {
    const directory = {
      entryId: "directory-a",
      structuralKind: "directory" as const,
      recognition: { status: "notTarget" as const },
      name: "nested",
      relativeDisplayPath: "nested",
    };
    const stale = {
      entryId: "nested-stale",
      parentEntryId: directory.entryId,
      structuralKind: "file" as const,
      recognition: { status: "candidate" as const, targetKind: "parquet" as const },
      name: "stale.parquet",
      relativeDisplayPath: "nested/stale.parquet",
    };
    const fresh = { ...stale, entryId: "nested-fresh", name: "fresh.parquet" };
    const state = reduce(
      createInspectorWorkspaceState(),
      { type: "workspace-root/added", root: workspaceRoot },
      entryLoadStarted("root-1"),
      entryLoadSucceeded("root-1", workspacePage(1, [directory])),
      entryLoadStarted("child-1", directory.entryId),
      entryLoadSucceeded(
        "child-1",
        workspacePage(1, [stale], directory.entryId),
        directory.entryId,
      ),
      entryLoadStarted("child-2", directory.entryId),
      entryLoadSucceeded(
        "child-2",
        workspacePage(1, [fresh], directory.entryId),
        directory.entryId,
      ),
    );

    expect(
      projectWorkspaceRootBinding(state)
        ?.entries.items[0]?.children?.items.map((entry) => entry.entryId),
    ).toEqual(["nested-fresh"]);
  });

  test("a re-listing prunes only the sub-trees of entries it dropped", () => {
    const parent = {
      entryId: "parent",
      structuralKind: "directory" as const,
      recognition: { status: "notTarget" as const },
      name: "parent",
      relativeDisplayPath: "parent",
    };
    const kept = {
      entryId: "kept",
      parentEntryId: parent.entryId,
      structuralKind: "directory" as const,
      recognition: { status: "notTarget" as const },
      name: "kept",
      relativeDisplayPath: "parent/kept",
    };
    const dropped = { ...kept, entryId: "dropped", name: "dropped" };
    let state = reduce(
      createInspectorWorkspaceState(),
      { type: "workspace-root/added", root: workspaceRoot },
      entryLoadStarted("root-1"),
      entryLoadSucceeded("root-1", workspacePage(1, [parent])),
      entryLoadStarted("parent-1", parent.entryId),
      entryLoadSucceeded(
        "parent-1",
        workspacePage(1, [kept, dropped], parent.entryId),
        parent.entryId,
      ),
      entryLoadStarted("kept-1", kept.entryId),
      entryLoadSucceeded(
        "kept-1",
        workspacePage(1, [{
          entryId: "kept-file",
          parentEntryId: kept.entryId,
          structuralKind: "file",
          recognition: { status: "candidate", targetKind: "parquet" },
          name: "kept.parquet",
          relativeDisplayPath: "parent/kept/kept.parquet",
        }], kept.entryId),
        kept.entryId,
      ),
      entryLoadStarted("dropped-1", dropped.entryId),
      entryLoadSucceeded(
        "dropped-1",
        workspacePage(1, [{
          entryId: "dropped-file",
          parentEntryId: dropped.entryId,
          structuralKind: "file",
          recognition: { status: "candidate", targetKind: "parquet" },
          name: "dropped.parquet",
          relativeDisplayPath: "parent/dropped/dropped.parquet",
        }], dropped.entryId),
        dropped.entryId,
      ),
    );
    expect(Object.keys(state.workspaceRoot?.collections ?? {}).sort()).toEqual([
      "@entry:dropped",
      "@entry:kept",
      "@entry:parent",
      "@root",
    ]);

    state = reduce(
      state,
      entryLoadStarted("parent-2", parent.entryId),
      entryLoadSucceeded(
        "parent-2",
        workspacePage(1, [kept], parent.entryId),
        parent.entryId,
      ),
    );

    expect(Object.keys(state.workspaceRoot?.collections ?? {}).sort()).toEqual([
      "@entry:kept",
      "@entry:parent",
      "@root",
    ]);
    const keptChildren = projectWorkspaceRootBinding(state)
      ?.entries.items[0]?.children?.items[0]?.children;
    expect(keptChildren?.items.map((entry) => entry.entryId)).toEqual(["kept-file"]);
  });

  test("a child listing can refine its remote parent into a Paimon target", () => {
    const directory = {
      entryId: "remote-table",
      structuralKind: "directory" as const,
      recognition: { status: "checking" as const },
      name: "orders",
      relativeDisplayPath: "orders",
    };
    const state = reduce(
      createInspectorWorkspaceState(),
      { type: "workspace-root/added", root: { ...workspaceRoot, kind: "objectStore" } },
      entryLoadStarted("root"),
      entryLoadSucceeded("root", workspacePage(1, [directory])),
      entryLoadStarted("child", directory.entryId),
      entryLoadSucceeded("child", workspacePage(1, [{
        entryId: "manifest-child",
        parentEntryId: directory.entryId,
        structuralKind: "file",
        recognition: { status: "notTarget" },
        name: "manifest-list-1",
        relativeDisplayPath: "orders/manifest-list-1",
      }], directory.entryId), directory.entryId),
      {
        type: "workspace-entry/recognition-succeeded",
        batch: {
          rootId: workspaceRoot.rootId,
          generation: 1,
          items: [{
            ...directory,
            recognition: { status: "candidate", targetKind: "paimon" },
          }],
          remaining: 0,
        },
      },
    );

    expect(
      projectWorkspaceRootBinding(state)?.entries.items[0]?.recognition,
    ).toEqual({ status: "candidate", targetKind: "paimon" });
    expect(
      projectWorkspaceRootBinding(state)?.entries.items[0]?.children?.items[0]?.entryId,
    ).toBe("manifest-child");
  });

  test("focusOrOpen prefers the requested Pane then stable Split and Tab order", () => {
    let state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-a", "2026-08-01T10:00:00Z")),
      opened(seed("session-b", "2026-08-01T10:01:00Z")),
      opened(seed("session-c", "2026-08-01T10:02:00Z")),
      {
        type: "tab/split",
        tabId: "session-b",
        targetPaneId: "pane-1",
        direction: "right",
      },
    );
    const revision = mockOverview.sourceRevision;

    expect(findWorkspaceActivationSession(
      state,
      ["session-c", "session-b", "session-a"],
      revision,
      "pane-2",
    )).toEqual({
      paneId: "pane-2",
      tabId: "session-b",
      sessionId: "session-b",
    });
    expect(findWorkspaceActivationSession(
      state,
      ["session-c", "session-b", "session-a"],
      revision,
      "pane-2",
      new Set(["session-b"]),
    )).toEqual({
      paneId: "pane-1",
      tabId: "session-a",
      sessionId: "session-a",
    });
    expect(findWorkspaceActivationSession(
      state,
      ["session-b"],
      revision,
      "pane-2",
      new Set(["session-b"]),
    )).toBeNull();

    // The shape Explorer activation actually dispatches since ADR-0116: it
    // resolves the existing Tab itself and activates it, because the Opening
    // Tab this attempt placed is the active Tab by the time the answer lands.
    const existing = findWorkspaceActivationSession(
      state,
      ["session-c", "session-a"],
      revision,
      "missing-pane",
    );
    expect(existing).not.toBeNull();
    state = reduce(state, {
      type: "tab/activate",
      paneId: findTabPaneId(state, existing!.tabId)!,
      tabId: existing!.tabId,
    });
    expect(state.activePaneId).toBe("pane-1");
    expect(getPaneState(state, "pane-1")?.activeTabId).toBe("session-a");
  });

  test("an explicit async placement does not drift with active Pane changes", () => {
    let state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-a", "2026-08-01T10:00:00Z")),
      opened(seed("session-b", "2026-08-01T10:01:00Z")),
      {
        type: "tab/split",
        tabId: "session-b",
        targetPaneId: "pane-1",
        direction: "right",
      },
      { type: "pane/activate", paneId: "pane-2" },
      opened(
        seed("session-c", "2026-08-01T10:02:00Z"),
        { kind: "pane", paneId: "pane-1" },
      ),
    );

    expect(findSessionPaneId(state, "session-c")).toBe("pane-1");
    expect(state.activePaneId).toBe("pane-1");

    state = reduce(
      state,
      ...closeFinal("session-b", "session-b", "close-session-b"),
      opened(
        seed("session-d", "2026-08-01T10:03:00Z"),
        { kind: "pane", paneId: "pane-2" },
      ),
    );
    expect(findSessionPaneId(state, "session-d")).toBe("pane-1");
  });

  test("open-to-side contracts to the current Pane when the Workspace is empty", () => {
    const empty = createInspectorWorkspaceState();
    expect(resolveWorkspaceEntryPlacement(empty, "pane-1", true)).toEqual({
      targetPaneId: "pane-1",
      placement: { kind: "pane", paneId: "pane-1" },
    });

    const occupied = reduce(
      empty,
      opened(seed("session-a", "2026-08-01T10:00:00Z")),
    );
    expect(resolveWorkspaceEntryPlacement(occupied, "pane-1", true)).toEqual({
      targetPaneId: "pane-1",
      placement: { kind: "other-column", originPaneId: "pane-1" },
    });
  });
});

function opened(
  session: InspectionSessionSeed,
  // The whole placement vocabulary, so a caller that wants a specific Pane can
  // say so rather than spreading the action and overriding a field the other
  // hundred action shapes do not have.
  placement: SessionOpenPlacement = "current",
  copyFromSessionId?: string,
): InspectorWorkspaceAction {
  return {
    type: "session/opened",
    session,
    placement,
    copyFromSessionId,
  };
}

function closeFinal(
  sessionId: string,
  tabId: string,
  requestId: string,
): [InspectorWorkspaceAction, InspectorWorkspaceAction] {
  return [
    { type: "session/close-started", sessionId, tabId, requestId },
    { type: "session/close-succeeded", sessionId, tabId, requestId },
  ];
}

function seed(
  sessionId: string,
  openedAt: string,
  overrides: {
    overview?: SeedOverview;
    metadata?: InspectionSessionSeed["metadata"];
    latestRun?: QueryResult | null;
    route?: InspectionRoute;
    queryDraft?: string;
  } = {},
): InspectionSessionSeed {
  return {
    overview: overviewFor(sessionId, overrides.overview),
    openedAt,
    metadata: overrides.metadata,
    latestRun: overrides.latestRun,
    route: overrides.route,
    queryDraft: overrides.queryDraft,
  };
}

/**
 * The Parquet Row Group window a projection retained.
 *
 * `data` is a union across every target kind, so reaching straight for
 * `rowGroups` asserts a member the projection may not be. Naming the narrowing
 * once keeps the assertions short and keeps the mistake impossible.
 */
function retainedRowGroups(
  projected: ReturnType<typeof projectSessionState>,
): RowGroup[] | undefined {
  return projected?.data.targetKind === "parquetFile"
    ? projected.data.rowGroups
    : undefined;
}

/** The nested Parquet window a Paimon projection reached through a data file. */
function nestedRowGroups(state: InspectorWorkspaceState): RowGroup[] | undefined {
  const projected = projectSessionState(state, "session-a");
  return projected?.data.targetKind === "paimonTable"
    ? projected.data.nested?.rowGroups
    : undefined;
}

/**
 * A seed overview.
 *
 * The base is Parquet, so a partial override is a partial *Parquet* overview:
 * spreading an arbitrary `Partial<FileOverview>` over it can build a shape no
 * member of the union describes — half a Paimon table over a whole Parquet
 * file. A seed for another target kind hands over a complete overview instead,
 * which is what every such caller already does.
 */
function overviewFor(sessionId: string, overrides: SeedOverview = {}): FileOverview {
  return isCompleteOverview(overrides)
    ? { ...overrides, sessionId }
    : { ...mockOverview, ...overrides, sessionId };
}

type SeedOverview = Partial<ParquetFileOverview> | FileOverview;

function isCompleteOverview(overview: SeedOverview): overview is FileOverview {
  return "sourceRevision" in overview && overview.sourceRevision !== undefined;
}

function metadata(): NonNullable<InspectionSessionSeed["metadata"]> {
  return {
    ...emptyMetadata(),
    parquetSubjectKey: "session",
    rowGroups: mockRowGroups.slice(0, 100),
    rowGroupOffset: 0,
    rowGroupLimit: 100,
    rowGroupTotal: mockRowGroups.length,
    columnPaths: Object.fromEntries(firstChunks.map((column) => [
      column.ordinal,
      column.path,
    ])),
    columnChunks: { 0: firstColumnPage },
    pages: {},
    outlinePages: {},
  };
}

function run(runId: string): QueryResult {
  return { ...mockQueryResult, runId };
}

const workspaceRoot: WorkspaceRoot = {
  kind: "localDirectory",
  rootId: "root-a",
  displayName: "Data",
  displayPath: "/Data",
};

function workspacePage(
  generation: number,
  items: WorkspaceEntryPage["items"],
  parentEntryId?: string,
): WorkspaceEntryPage {
  return {
    rootId: workspaceRoot.rootId,
    parentEntryId,
    generation,
    items,
    truncated: false,
  };
}

function entryLoadStarted(
  requestId: string,
  parentEntryId?: string,
  cursor?: string,
): InspectorWorkspaceAction {
  return {
    type: "workspace-entry/load-started",
    rootId: workspaceRoot.rootId,
    parentEntryId,
    cursor,
    requestId,
  };
}

function entryLoadSucceeded(
  requestId: string,
  page: WorkspaceEntryPage,
  parentEntryId?: string,
  cursor?: string,
): InspectorWorkspaceAction {
  return {
    type: "workspace-entry/load-succeeded",
    rootId: workspaceRoot.rootId,
    parentEntryId,
    cursor,
    requestId,
    page,
  };
}

function entryLoadFailed(
  requestId: string,
  error: string,
  parentEntryId?: string,
): InspectorWorkspaceAction {
  return {
    type: "workspace-entry/load-failed",
    rootId: workspaceRoot.rootId,
    parentEntryId,
    requestId,
    error,
  };
}

function reduce(
  state: InspectorWorkspaceState,
  ...actions: InspectorWorkspaceAction[]
) {
  return actions.reduce(inspectorWorkspaceReducer, state);
}
