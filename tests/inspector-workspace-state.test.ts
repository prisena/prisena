import { describe, expect, test } from "bun:test";
import { mockParquetPluginRun } from "./pluginRunFixtures";
import type {
  DocumentOperationRef,
  DocumentOverview,
  DocumentPageDescriptor,
  InspectionRoute,
  OpenAttemptSnapshot,
  QueryRun,
  WorkspaceEntryPage,
  WorkspaceRoot,
  WorkspaceSplitNode,
} from "../src/types";
import {
  createInspectorWorkspaceState,
  inspectorWorkspaceReducer,
  type InspectorWorkspaceAction,
} from "../src/workbench/workspaceReducer";
import {
  documentFileRoute,
  inspectionRouteKey,
  normalizeInspectionRoute,
  overviewFileRoute,
  routeForLatestRevision,
} from "../src/workbench/inspectionRoute";
import {
  getLeafPaneIds,
  splitPaneNode,
} from "../src/workbench/layoutTree";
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
import { mockQueryRun } from "./tabularFixtures";
import { PARQUET_PAGES, mockOverview, parquetDocument, recordedPage, recordedRows } from "./documentFixtures";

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

  test("keys File Routes by the page they address", () => {
    expect(inspectionRouteKey(page("row-group:0"))).not.toBe(inspectionRouteKey(page("row-group:1")));
    expect(inspectionRouteKey(page("schema"))).not.toBe(inspectionRouteKey(page()));
    expect(inspectionRouteKey(page("schema"))).not.toBe(inspectionRouteKey({ root: "query" }));
  });

  test("synthesizes a fresh query draft from the producer's top-level fields", () => {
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

  test("navigates every document page depth inside the same File Tab", () => {
    let state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-a", "2026-08-01T10:00:00Z")),
      navigate("session-a", page("schema")),
    );
    expect(getPaneState(state, "pane-1")?.tabIds).toEqual(["session-a"]);
    expect(getSessionTabState(state, "session-a")?.route).toEqual(page("schema"));
    // A link opens each deeper page: the Session records the page it names,
    // and the same File Tab moves to it.
    for (const [pageId, load] of [
      ["row-group:0", PARQUET_PAGES.rowGroup0],
      ["column-chunk:0:0", PARQUET_PAGES.columnChunk00],
      ["page:0:0:1", PARQUET_PAGES.page001],
    ] as const) {
      state = reduce(state, described("session-a", pageId, load), navigate("session-a", page(pageId)));
    }
    expect(getPaneState(state, "pane-1")?.tabIds).toEqual(["session-a"]);
    expect(getSessionTabState(state, "session-a")?.route).toEqual(page("page:0:0:1"));
    expect(Object.keys(getSessionState(state, "session-a")!.document.descriptors))
      .toEqual(["row-group:0", "column-chunk:0:0", "page:0:0:1"]);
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
        route: { root: "file", file: fileRoute("schema") },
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
      route: { root: "file", file: fileRoute("schema") },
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
    let state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-a", "2026-08-01T10:00:00Z")),
      previewStarted("session-a", "preview-before-close"),
      {
        type: "session/close-started",
        sessionId: "session-a",
        tabId: "session-a",
        requestId: "close-a",
      },
    );

    expect(getSessionState(state, "session-a")?.closeRequest?.requestId)
      .toBe("close-a");
    const closingTab = getSessionTabState(state, "session-a");
    expect(closingTab?.kind === "file" ? closingTab.preview : undefined).toBeNull();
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

  test("opens Latest Revision independently, copying draft and a listed page but not Run or projected pages", () => {
    const state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-old", "2026-08-01T10:00:00Z", { latestRun: run("run-old") })),
      navigate("session-old", page("schema")),
      pageStarted("session-old", "schema", "schema-old"),
      pageLoaded("session-old", "schema", "schema-old", PARQUET_PAGES.schema),
      {
        type: "session/set-query-draft",
        sessionId: "session-old",
        sql: "SELECT count(*) FROM data",
      },
      opened(seed("session-new", "2026-08-01T10:05:00Z"), "other-column", "session-old"),
    );

    const oldSession = getSessionState(state, "session-old");
    const newSession = getSessionState(state, "session-new");
    expect(oldSession?.latestRun?.runId).toBe("run-old");
    expect(newSession?.latestRun).toBeNull();
    expect(newSession?.queryDraft).toBe("SELECT count(*) FROM data");
    // A page the new document lists keeps the route intent; nothing the old
    // Session projected is evidence of the new Revision.
    expect(getSessionTabState(state, "session-new")?.route).toEqual(page("schema"));
    expect(oldSession?.document.pages.schema?.status).toBe("loaded");
    expect(newSession?.document.pages).toEqual({});
    expect(newSession?.scrollByRoute).toEqual({});
    expect(findSessionPaneId(state, "session-old")).toBe("pane-1");
    expect(findSessionPaneId(state, "session-new")).toBe("pane-2");
    expect(getLeafPaneIds(state.layout)).toEqual(["pane-1", "pane-2"]);
  });

  test("does not carry a page a link opened into a fresh Revision", () => {
    const overview = overviewFor("fresh-session");
    // A deferred page belonged to the old Session's links.
    expect(routeForLatestRevision(page("page:0:0:1"), overview)).toEqual(page());
    expect(routeForLatestRevision(page("row-group:0"), overview)).toEqual(page());
    // A listed page, Query and the Revision are the document's own.
    expect(routeForLatestRevision(page("row-groups"), overview)).toEqual(page("row-groups"));
    expect(routeForLatestRevision({ root: "query" }, overview)).toEqual({ root: "query" });
    expect(routeForLatestRevision({ root: "revision" }, overview)).toEqual({ root: "revision" });
    // Within a Session, a recorded page resolves; a Run route needs a Run.
    const descriptors: Record<string, DocumentPageDescriptor> = {
      "row-group:0": descriptor("row-group:0", PARQUET_PAGES.rowGroup0),
    };
    expect(normalizeInspectionRoute(page("row-group:0"), overview, null, descriptors)).toEqual(page("row-group:0"));
    expect(normalizeInspectionRoute({ root: "run", page: "plans" }, overview, null)).toEqual({ root: "query" });
    expect(normalizeInspectionRoute({ root: "file", file: { kind: "csvFile", page: { page: "overview" } } },
      overview, null)).toEqual(page());
  });

  test("keeps page projections, busy state, errors and scroll scoped to the Session", () => {
    let state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-a", "2026-08-01T10:00:00Z", { route: page("row-groups") })),
      opened(seed("session-b", "2026-08-01T10:01:00Z", { route: page("schema") })),
      pageStarted("session-a", "row-groups", "rows-a"),
      pageLoaded("session-a", "row-groups", "rows-a", PARQUET_PAGES.rowGroups),
      {
        type: "session/set-scroll",
        sessionId: "session-a",
        route: page("row-groups"),
        top: 240,
        left: 18,
      },
      pageStarted("session-b", "schema", "schema-b"),
      { type: "document/page-failed", sessionId: "session-b", pageId: "schema", requestId: "schema-b",
        error: "Could not project the Schema" },
    );

    expect(getSessionState(state, "session-a")?.document.pages["row-groups"]?.status).toBe("loaded");
    expect(getSessionState(state, "session-b")?.document.pages["row-groups"]).toBeUndefined();
    expect(getSessionState(state, "session-a")?.scrollByRoute[inspectionRouteKey(page("row-groups"))]).toEqual({
      top: 240,
      left: 18,
    });
    // A page's failure is the page's, stated where it is shown.
    expect(getSessionState(state, "session-b")?.document.pages.schema).toMatchObject({
      status: "failed", error: "Could not project the Schema",
    });
    expect(getSessionState(state, "session-a")?.document.pages.schema).toBeUndefined();

    state = reduce(
      state,
      ...closeFinal("session-a", "session-a", "close-session-a"),
      pageLoaded("session-a", "row-groups", "rows-a", PARQUET_PAGES.rowGroups),
    );
    expect(getSessionState(state, "session-a")).toBeNull();
    expect(getPaneState(state, "pane-1")?.tabIds).toEqual(["session-b"]);
  });

  test("projects page busy only while the current Route shows that page", () => {
    let state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-a", "2026-08-01T10:00:00Z", { route: page("row-groups") })),
      pageStarted("session-a", "row-groups", "rows-next"),
    );
    expect(projectSessionState(state, "session-a")?.ui.busy).toBe("page");

    state = reduce(state, navigate("session-a", page()));
    expect(projectSessionState(state, "session-a")?.ui.busy).toBeNull();
    expect(getSessionState(state, "session-a")?.document.pages["row-groups"]).toMatchObject({
      status: "loading", requestId: "rows-next",
    });

    state = reduce(
      state,
      described("session-a", "row-group:0", PARQUET_PAGES.rowGroup0),
      navigate("session-a", page("row-group:0")),
      pageStarted("session-a", "row-group:0", "row-group-current"),
    );
    expect(projectSessionState(state, "session-a")?.ui.busy).toBe("page");

    state = reduce(state, navigate("session-a", page("schema")));
    expect(projectSessionState(state, "session-a")?.ui.busy).toBeNull();
    // Both readings still complete as Session evidence.
    state = reduce(
      state,
      pageLoaded("session-a", "row-group:0", "row-group-current", PARQUET_PAGES.rowGroup0),
      pageLoaded("session-a", "row-groups", "rows-next", PARQUET_PAGES.rowGroups),
    );
    expect(getSessionState(state, "session-a")?.document.pages["row-group:0"]?.status).toBe("loaded");
    expect(getSessionState(state, "session-a")?.document.pages["row-groups"]?.status).toBe("loaded");
  });

  test("keeps only the newest page request completion for a Session", () => {
    const state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-a", "2026-08-01T10:00:00Z", { route: page("row-groups") })),
      pageStarted("session-a", "row-groups", "rows-first"),
      pageLoaded("session-a", "row-groups", "rows-first", PARQUET_PAGES.rowGroups),
      pageStarted("session-a", "row-groups", "rows-second"),
      // A late reply to a request the page no longer waits on changes nothing.
      pageLoaded("session-a", "row-groups", "rows-first", PARQUET_PAGES.rowGroups),
      { type: "document/page-failed", sessionId: "session-a", pageId: "row-groups", requestId: "rows-first",
        error: "stale failure" },
    );
    const held = getSessionState(state, "session-a")?.document.pages["row-groups"];
    expect(held).toMatchObject({ status: "loading", requestId: "rows-second" });
    // The page the reload replaces stays visible while it is read.
    expect(held?.page?.title).toBe("Row Groups");
  });

  test("clears route-local preview and ignores its late completion after navigation", () => {
    const requestId = "preview-late";
    const state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-a", "2026-08-01T10:00:00Z")),
      previewStarted("session-a", requestId),
      described("session-a", "row-group:0", PARQUET_PAGES.rowGroup0),
      navigate("session-a", page("row-group:0")),
      previewLoaded("session-a", requestId),
    );

    expect(getSessionTabState(state, "session-a")?.route).toEqual(page("row-group:0"));
    const tab = getSessionTabState(state, "session-a");
    expect(tab?.kind === "file" ? tab.preview : undefined).toBeNull();
    expect(projectSessionState(state, "session-a")?.ui.busy).toBeNull();
  });

  test("admits Preview paging in the File Tab and ignores stale terminals", () => {
    let state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-a", "2026-08-01T10:00:00Z")),
      previewStarted("session-a", "preview-old"),
    );
    const duplicate = inspectorWorkspaceReducer(state, previewStarted("session-a", "preview-duplicate"));
    expect(duplicate).toBe(state);

    state = reduce(
      state,
      previewStarted("session-a", "preview-new", 50),
      previewLoaded("session-a", "preview-old"),
    );
    const preview = () => {
      const tab = getSessionTabState(state, "session-a");
      return tab?.kind === "file" ? tab.preview : null;
    };
    expect(preview()?.rows.requestId).toBe("preview-new");
    expect(preview()?.rows.offset).toBe(50);
    expect(preview()?.rows.data).toBeNull();
    expect(projectSessionState(state, "session-a")?.ui.busy).toBe("preview");

    state = reduce(state, {
      type: "document/preview-failed",
      sessionId: "session-a",
      tabId: "session-a",
      requestId: "preview-new",
      error: "current failure",
    });
    expect(preview()?.rows.error).toBe("current failure");
    expect(projectSessionState(state, "session-a")?.ui.busy).toBeNull();
  });

  test("a Preview read never replaces the Session's Latest Run", () => {
    const latestRun = run("run-before-preview");
    const state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-a", "2026-08-01T10:00:00Z", { latestRun })),
      previewStarted("session-a", "preview-current"),
      previewLoaded("session-a", "preview-current"),
    );

    expect(getSessionState(state, "session-a")?.latestRun).toBe(latestRun);
    expect(getSessionTabState(state, "session-a")?.route).toEqual(page());
    const tab = getSessionTabState(state, "session-a");
    expect(tab?.kind === "file" ? tab.preview?.rows.data?.table.numRows : null).toBe(50);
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
    expect(projectSessionState(state, "run-tab-1")?.runSnapshot?.runId).toBe(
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
    expect(projectSessionState(state, "run-tab-1")?.runSnapshot?.runId).toBe(
      "run-a-new",
    );
    expect(projectSessionState(state, "run-tab-2")?.runSnapshot?.runId).toBe(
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

  test("projects one active Session's document without leaking another's", () => {
    const state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-a", "2026-08-01T10:00:00Z", {
        latestRun: run("run-a"),
        route: page("schema"),
      })),
      pageStarted("session-a", "schema", "schema-a"),
      pageLoaded("session-a", "schema", "schema-a", PARQUET_PAGES.schema),
      opened(seed("session-b", "2026-08-01T10:01:00Z")),
    );
    const projectedA = projectSessionState(state, "session-a");
    const projectedB = projectSessionState(state, "session-b");

    expect(projectedA?.document.overview.sessionId).toBe("session-a");
    expect(projectedA?.tab.fileSize).toBe(mockOverview.fileSize);
    expect(projectedA?.runSnapshot).toBeNull();
    expect(projectedA?.latestRun?.runId).toBe("run-a");
    expect(projectedA?.document.pages.schema?.status).toBe("loaded");
    expect(projectedB?.document.overview.sessionId).toBe("session-b");
    expect(projectedB?.latestRun).toBeNull();
    expect(projectedB?.document.pages).toEqual({});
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
    const file = {
      entryId: "file-1",
      structuralKind: "file" as const,
      recognition: { status: "candidate" as const, targetKind: "parquet" as const },
      name: "orders.parquet",
      relativeDisplayPath: "warehouse/orders.parquet",
    };
    let state = reduce(
      createInspectorWorkspaceState(),
      { type: "workspace-root/added", root: workspaceRoot },
      entryLoadStarted("root-1"),
      entryLoadSucceeded("root-1", workspacePage(1, [file])),
    );

    // The refresh re-lists the same path under a fresh Entry reference, and
    // recognition has not run again yet.
    state = reduce(
      state,
      entryLoadStarted("root-2"),
      entryLoadSucceeded("root-2", workspacePage(2, [{
        ...file,
        entryId: "file-2",
        recognition: { status: "checking" },
      }])),
    );

    // Without the carry-over the file row would spend the whole recognition
    // round trip as a checking row: no Parquet badge, and nothing to open.
    const projected = projectWorkspaceRootBinding(state)?.entries.items[0];
    expect(projected?.entryId).toBe("file-2");
    expect(projected?.recognition).toEqual({
      status: "candidate",
      targetKind: "parquet",
    });
  });

  test("a re-listed path whose structural kind changed is recognized afresh", () => {
    const asFile = {
      entryId: "entry-1",
      structuralKind: "file" as const,
      recognition: { status: "candidate" as const, targetKind: "parquet" as const },
      name: "orders",
      relativeDisplayPath: "warehouse/orders",
    };
    let state = reduce(
      createInspectorWorkspaceState(),
      { type: "workspace-root/added", root: workspaceRoot },
      entryLoadStarted("root-1"),
      entryLoadSucceeded("root-1", workspacePage(1, [asFile])),
    );

    state = reduce(
      state,
      entryLoadStarted("root-2"),
      entryLoadSucceeded("root-2", workspacePage(2, [{
        ...asFile,
        entryId: "entry-2",
        structuralKind: "directory",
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
    overview?: Partial<DocumentOverview>;
    latestRun?: QueryRun | null;
    route?: InspectionRoute;
    queryDraft?: string;
  } = {},
): InspectionSessionSeed {
  return {
    overview: overviewFor(sessionId, overrides.overview),
    openedAt,
    latestRun: overrides.latestRun,
    route: overrides.route,
    queryDraft: overrides.queryDraft,
  };
}

/** The recorded Parquet Open, as the Session with this id. */
function overviewFor(
  sessionId: string,
  overrides: Partial<DocumentOverview> = {},
): DocumentOverview {
  return { ...mockOverview, ...overrides, sessionId };
}

/** The File Route of one page of the recorded document; `overview` lands. */
function fileRoute(pageId = "overview") {
  return pageId === "overview"
    ? overviewFileRoute("parquetFile")
    : documentFileRoute("parquetFile", pageId, "overview");
}

function page(pageId = "overview"): Extract<InspectionRoute, { root: "file" }> {
  return { root: "file", file: fileRoute(pageId) };
}

function navigate(tabId: string, route: InspectionRoute): InspectorWorkspaceAction {
  return { type: "tab/navigate", sourceTabId: tabId, route };
}

/** The descriptor a recorded page's link carries. */
function descriptor(pageId: string, load: DocumentOperationRef): DocumentPageDescriptor {
  const projected = recordedPage(parquetDocument, load, pageId);
  return { id: pageId, title: projected.title, breadcrumbs: projected.breadcrumbs, load };
}

function described(sessionId: string, pageId: string, load: DocumentOperationRef): InspectorWorkspaceAction {
  return { type: "document/descriptor-recorded", sessionId, descriptor: descriptor(pageId, load) };
}

function pageStarted(sessionId: string, pageId: string, requestId: string): InspectorWorkspaceAction {
  return { type: "document/page-started", sessionId, pageId, requestId };
}

function pageLoaded(
  sessionId: string,
  pageId: string,
  requestId: string,
  load: DocumentOperationRef,
): InspectorWorkspaceAction {
  return {
    type: "document/page-loaded", sessionId, pageId, requestId,
    page: recordedPage(parquetDocument, load, pageId),
  };
}

/** Read the landing page's file-scope rows into the Tab's Preview Tool. */
function previewStarted(sessionId: string, requestId: string, offset = 0): InspectorWorkspaceAction {
  return {
    type: "document/preview-started", sessionId, tabId: sessionId, requestId,
    pageId: "overview", title: "Logical rows of the file", operation: PARQUET_PAGES.filePreview,
    offset, limit: 50,
  };
}

function previewLoaded(sessionId: string, requestId: string): InspectorWorkspaceAction {
  return {
    type: "document/preview-loaded", sessionId, tabId: sessionId, requestId,
    data: recordedRows(parquetDocument, PARQUET_PAGES.filePreview),
  };
}

function run(runId: string): QueryRun {
  return { ...mockQueryRun, runId };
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
