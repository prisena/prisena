import { queryFailureFromError } from "../src/workbench/queryFailure";
import { describe, expect, test } from "bun:test";
import { mockParquetPluginRun } from "./pluginRunFixtures";
import type {
  DocumentOperationRef,
  DocumentOverview,
  DocumentPageDescriptor,
  InspectionRoute,
  OpenAttemptSnapshot,
  QueryRun,
  WorkspaceEntry,
  WorkspaceEntryPage,
  WorkspaceRoot,
} from "../src/types";
import {
  createInspectorWorkspaceState,
  inspectorWorkspaceReducer,
  type InspectorWorkspaceAction,
} from "../src/workbench/workspaceReducer";
import {
  inspectionRouteKey,
  normalizeInspectionRoute,
  routeForLatestRevision,
} from "../src/workbench/inspectionRoute";
import { getLeafPaneIds } from "../src/workbench/layoutTree";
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
import { parquetPageRoute } from "./sessionFixtures";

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
  test("admits one Root selection until it reaches a terminal action, and it never gates a source Open", () => {
    const idle = createInspectorWorkspaceState();
    const picking = inspectorWorkspaceReducer(idle, {
      type: "workspace-root/selection-started",
    });

    expect(picking).not.toBe(idle);
    expect(picking.rootSelectionInFlight).toBe(true);
    expect(inspectorWorkspaceReducer(picking, {
      type: "workspace-root/selection-started",
    })).toBe(picking);
    expect(inspectorWorkspaceReducer(picking, {
      type: "workspace-root/selection-cancelled",
    }).rootSelectionInFlight).toBe(false);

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
    const state = openSessions("session-a", "session-b");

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
    let state = reduce(openSessions("session-a"), navigate("session-a", page("schema")));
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
      openSessions("session-a"),
      navigate("session-a", page("schema")),
      navigate("session-a", { root: "query" }),
    );
    expect(getPaneState(state, "pane-1")?.tabIds).toEqual(["session-a"]);
    expect(getSessionTabState(state, "session-a")?.route).toEqual({ root: "query" });

    state = reduce(state, navigate("session-a", page("schema")));
    expect(getPaneState(state, "pane-1")?.activeTabId).toBe("session-a");
    expect(getPaneState(state, "pane-1")?.tabIds).toEqual(["session-a"]);
  });

  test("retains and tombstones the final Tab until native Session close settles", () => {
    let state = reduce(
      openSessions("session-a"),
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
      navigate("session-a", { root: "query" }),
      { type: "run/submitted", sessionId: "session-a", tabId: "session-a", attemptId: "attempt-closing",
        input: { sql: "SELECT 1", captureProfile: { runtimeMetrics: "collect" } }, submittedAtMillis: null },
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
    let state = reduce(openSessions("session-a", "session-b"), ...queried("session-a", run("run-a")));
    const sessionBeforeMove = getSessionState(state, "session-a");
    state = reduce(state, split("run-tab-1", "pane-1", "right"));
    expect(findSessionPaneId(state, "session-a")).toBe("pane-1");
    expect(getPaneState(state, "pane-2")?.tabIds).toEqual(["run-tab-1"]);
    expect(getSessionState(state, "session-a")).toBe(sessionBeforeMove);
    expect(Object.keys(state.sessions)).toHaveLength(2);
  });

  test("opens Latest Revision independently, copying draft and a listed page but not Run or projected pages", () => {
    const state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-old", "2026-08-01T10:00:00Z")),
      ...queried("session-old", run("run-old")),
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
    expect(oldSession?.runs.map((record) => record.runId)).toEqual(["run-old"]);
    expect(newSession?.runs).toEqual([]);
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
    // A page's Bytes page follows its page (ADR-0178).
    const bytes = (pageId: string) => ({ root: "file" as const, file: { ...page(pageId).file, view: "bytes" as const } });
    expect(routeForLatestRevision(bytes("row-groups"), overview)).toEqual(bytes("row-groups"));
    expect(routeForLatestRevision(bytes("page:0:0:1"), overview)).toEqual(page());
    expect(routeForLatestRevision({ root: "query" }, overview)).toEqual({ root: "query" });
    expect(routeForLatestRevision({ root: "revision" }, overview)).toEqual({ root: "revision" });
    // Within a Session, a Run route needs a Run.
    expect(normalizeInspectionRoute({ root: "run", view: "plan", phase: null }, overview, null)).toEqual({ root: "query" });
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
    // A page's Bytes page scrolls as a place of its own (ADR-0178).
    const bytes = { root: "file" as const, file: { ...page("row-groups").file, view: "bytes" as const } };
    state = reduce(state, { type: "session/set-scroll", sessionId: "session-a", route: bytes, top: 12, left: 0 });
    expect(getSessionState(state, "session-a")?.scrollByRoute[inspectionRouteKey(bytes)]).toEqual({ top: 12, left: 0 });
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
      openSessions("session-a"),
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
    let state = reduce(openSessions("session-a"), previewStarted("session-a", "preview-old"));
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

  test("a Preview read never touches the Session's Runs", () => {
    const before = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-a", "2026-08-01T10:00:00Z")),
      ...queried("session-a", run("run-before-preview")),
      { type: "tab/activate", paneId: "pane-1", tabId: "session-a" },
    );
    const state = reduce(
      before,
      previewStarted("session-a", "preview-current"),
      previewLoaded("session-a", "preview-current"),
    );

    expect(getSessionState(state, "session-a")?.runs).toBe(getSessionState(before, "session-a")?.runs);
    expect(getSessionTabState(state, "session-a")?.route).toEqual(page());
    const tab = getSessionTabState(state, "session-a");
    expect(tab?.kind === "file" ? tab.preview?.rows.data?.table.numRows : null).toBe(50);
  });

  test("each accepted Run gets its own Tab; a failed one too, and earlier Runs stay as they ended", () => {
    let state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-a", "2026-08-01T10:00:00Z")),
      opened(seed("session-b", "2026-08-01T10:01:00Z")),
      navigate("session-a", { root: "query" }),
      ...queried("session-a", run("run-a-new")),
    );

    expect(getSessionState(state, "session-a")?.runs.at(-1)?.runId).toBe("run-a-new");
    expect(getSessionTabState(state, "session-a")?.route).toEqual({ root: "query" });
    // A new Run Tab opens on the view last chosen; before any choice, its rows (ADR-0182).
    expect(getSessionTabState(state, "run-tab-1")?.route).toEqual({
      root: "run",
      view: "results",
      part: "rows",
    });
    expect(getTabState(state, "run-tab-1")?.kind).toBe("run");
    expect(projectSessionState(state, "run-tab-1")?.runSnapshot?.runId).toBe(
      "run-a-new",
    );
    expect(getSessionState(state, "session-b")?.runs).toEqual([]);
    expect(state.runningSessionIds).toEqual([]);

    state = reduce(
      state,
      navigate("session-a", { root: "query" }),
      ...queried("session-a", run("run-a-without-summary")),
    );
    expect(getSessionState(state, "session-a")?.runs.at(-1)?.runId).toBe(
      "run-a-without-summary",
    );
    expect(getPaneState(state, "pane-1")?.activeTabId).toBe("run-tab-2");
    expect(getPaneState(state, "pane-1")?.tabIds).toEqual([
      "session-a",
      "run-tab-1",
      "run-tab-2",
      "session-b",
    ]);
    expect(projectSessionState(state, "run-tab-1")?.runSnapshot?.runId).toBe(
      "run-a-new",
    );
    expect(projectSessionState(state, "run-tab-2")?.runSnapshot?.runId).toBe(
      "run-a-without-summary",
    );

    state = reduce(
      state,
      navigate("run-tab-1", { root: "run", view: "plan", phase: "physical.executed" }),
      // A File Tab has no Run view to show.
      navigate("session-a", { root: "run", view: "results", part: "batches" }),
    );
    expect(getSessionTabState(state, "run-tab-1")?.route).toEqual({
      root: "run",
      view: "plan",
      phase: "physical.executed",
    });
    expect(getSessionTabState(state, "run-tab-2")?.route).toEqual({
      root: "run",
      view: "results",
      part: "rows",
    });
    expect(getPaneState(state, "pane-1")?.tabIds).toHaveLength(4);
    expect(getPaneState(state, "pane-1")?.activeTabId).toBe("run-tab-1");

    const earlier = getSessionTabState(state, "run-tab-2");
    state = reduce(
      state,
      { type: "run/submitted", sessionId: "session-a", tabId: "session-a", attemptId: "attempt-failing",
        input: { sql: "SELECT nope", captureProfile: { runtimeMetrics: "collect" } }, submittedAtMillis: null },
      { type: "run/accepted", sessionId: "session-a", attemptId: "attempt-failing", runId: "run-failing", acceptedAtMillis: null },
      {
        type: "run/failed",
        sessionId: "session-a",
        attemptId: "attempt-failing",
        error: queryFailureFromError("SQL planning failed"),
        endedAtMillis: null,
      },
    );
    // The failure is the failed Run's own, on its own Run Tab.
    expect(getSessionState(state, "session-a")?.runs.at(-1)).toMatchObject({ runId: "run-failing", state: "failed" });
    expect(getSessionTabState(state, "run-tab-3")).toMatchObject({
      kind: "run", execution: { state: "failed", failure: { message: "SQL planning failed" } },
    });
    expect(projectSessionState(state, "run-tab-3")?.tab.hasError).toBe(true);
    expect(getSessionTabState(state, "run-tab-2")).toBe(earlier);
    expect(projectSessionState(state, "run-tab-2")?.tab.hasError).toBe(false);
    expect(getSessionState(state, "session-a")?.errorCategory).toBeNull();
    expect(projectSessionState(state, "session-a")?.tab.hasError).toBe(false);
  });

  test("a refused submission marks the editor's File Tab until dismissed", () => {
    let state = reduce(
      openSessions("session-a"),
      navigate("session-a", { root: "query" }),
      { type: "run/submitted", sessionId: "session-a", tabId: "session-a", attemptId: "attempt-refused",
        input: { sql: "SELECT 1", captureProfile: { runtimeMetrics: "collect" } }, submittedAtMillis: null },
      { type: "run/failed", sessionId: "session-a", attemptId: "attempt-refused",
        error: queryFailureFromError("The Worker queue is full"), endedAtMillis: null },
    );
    expect(getSessionState(state, "session-a")?.refusal?.message).toBe("The Worker queue is full");
    expect(projectSessionState(state, "session-a")?.tab.hasError).toBe(true);
    state = reduce(state, { type: "session/dismiss-error", sessionId: "session-a" });
    expect(getSessionState(state, "session-a")?.refusal).toBeNull();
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
      navigate("session-a", { root: "query" }),
      ...queried("session-a", mockParquetPluginRun("run-a")),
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

  test("keeps a running Session until its query ends, and releases it only after its File and Run Tabs close", () => {
    const submitted = reduce(
      openSessions("session-a"),
      { type: "run/submitted", sessionId: "session-a", tabId: "session-a", attemptId: "attempt-a",
        input: { sql: "SELECT 1", captureProfile: { runtimeMetrics: "collect" } }, submittedAtMillis: null },
    );
    // A submission has no Run Tab yet, so its File Tab is the Session's last.
    expect(reduce(submitted, { type: "tab/close", tabId: "session-a" })).toBe(submitted);
    let state = reduce(
      submitted,
      { type: "run/accepted", sessionId: "session-a", attemptId: "attempt-a", runId: "run-a", acceptedAtMillis: null },
      { type: "tab/close", tabId: "session-a" },
    );

    expect(getSessionState(state, "session-a")).not.toBeNull();
    expect(getTabState(state, "session-a")).toBeNull();
    expect(state.runningSessionIds).toEqual(["session-a"]);

    state = reduce(
      state,
      {
        type: "run/succeeded",
        sessionId: "session-a",
        attemptId: "attempt-a",
        query: run("run-a"),
      },
    );
    expect(getSessionState(state, "session-a")).not.toBeNull();
    expect(getSessionTabState(state, "run-tab-1")?.route).toEqual({
      root: "run",
      view: "results",
      part: "rows",
    });

    state = reduce(state, ...closeFinal("session-a", "run-tab-1", "close-run-a"));
    expect(getSessionState(state, "session-a")).toBeNull();
    expect(sessionTabReferenceCount(state, "session-a")).toBe(0);
    expect(state.runningSessionIds).toEqual([]);
  });

  test("moves one existing Tab without cloning or changing Session-owned state", () => {
    let state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-a", "2026-08-01T10:00:00Z")),
      opened(seed("session-b", "2026-08-01T10:01:00Z")),
      split("session-b", "pane-1", "right"),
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
      openSessions("session-a", "session-b", "session-c"),
      split("session-b", "pane-1", "right"),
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
    const state = reduce(
      openSessions("session-a", "session-b", "session-c"),
      split("session-b", "pane-1", "right"),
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
    const state = openSessions("session-a");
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
      openSessions("session-a", "session-b"),
      split("session-b", "pane-1", "right"),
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
    const state = reduce(
      openSessions("session-a", "session-b", "session-c"),
      split("session-b", "pane-1", "right"),
      split("session-c", "pane-1", "down"),
    );
    expect(getLeafPaneIds(state.layout)).toEqual(["pane-1", "pane-3", "pane-2"]);
    expect(findSessionPaneId(state, "session-c")).toBe("pane-3");
  });

  test("resizes a nested split by id without changing unrelated branches", () => {
    const state = reduce(openSessions("session-a", "session-b"), split("session-b", "pane-1", "right"));
    const splitId = state.layout.kind === "split" ? state.layout.id : "missing";
    const ratioAfter = (ratio: number) => {
      const next = reduce(state, { type: "layout/set-split-ratio", splitId, ratio });
      return next.layout.kind === "split" ? next.layout.ratio : null;
    };
    // The divider keeps each side's Editor Group minimum in pixels (ADR-0174);
    // the reducer refuses only a share no layout could draw.
    expect(ratioAfter(95)).toBe(95);
    expect(ratioAfter(37.256)).toBe(37.26);
    expect(ratioAfter(100)).toBe(99);
    expect(ratioAfter(Number.NaN)).toBe(50);
  });

  test("projects one active Session's document without leaking another's", () => {
    const state = reduce(
      createInspectorWorkspaceState(),
      opened(seed("session-a", "2026-08-01T10:00:00Z", {
        route: page("schema"),
      })),
      ...queried("session-a", run("run-a")),
      { type: "tab/activate", paneId: "pane-1", tabId: "session-a" },
      pageStarted("session-a", "schema", "schema-a"),
      pageLoaded("session-a", "schema", "schema-a", PARQUET_PAGES.schema),
      opened(seed("session-b", "2026-08-01T10:01:00Z")),
    );
    const projectedA = projectSessionState(state, "session-a");
    const projectedB = projectSessionState(state, "session-b");

    expect(projectedA?.document.overview.sessionId).toBe("session-a");
    expect(projectedA?.tab.fileSize).toBe(mockOverview.fileSize);
    expect(projectedA?.runSnapshot).toBeNull();
    expect(projectedA?.query.runs.map((record) => record.runId)).toEqual(["run-a"]);
    expect(projectedA?.document.pages.schema?.status).toBe("loaded");
    expect(projectedB?.document.overview.sessionId).toBe("session-b");
    expect(projectedB?.query.runs).toEqual([]);
    expect(projectedB?.document.pages).toEqual({});
  });

  test("keeps the admitted Workspace entry request completion", () => {
    let state = reduce(
      withRoot(),
      entryLoadStarted("request-old"),
      entryLoadStarted("request-new"),
      entryLoadSucceeded("request-old", workspacePage(1, [fileEntry("stale-entry", "stale.parquet")])),
    );

    expect(projectWorkspaceRootBinding(state)?.entries.status).toBe("loaded");
    expect(projectWorkspaceRootBinding(state)?.entries.items[0]?.entryId)
      .toBe("stale-entry");

    state = reduce(state, entryLoadSucceeded(
      "request-new",
      workspacePage(2, [fileEntry("current-entry", "current.parquet")]),
    ));
    const entries = projectWorkspaceRootBinding(state)?.entries;
    expect(entries?.status).toBe("loaded");
    expect(entries?.items.map((entry) => entry.entryId)).toEqual(["stale-entry"]);
  });

  test("appends an opaque cursor page without duplicating entries", () => {
    const firstEntry = fileEntry("entry-a", "a.parquet");
    const secondEntry = fileEntry("entry-b", "b.parquet");
    const state = reduce(
      withRoot(),
      ...listed("page-1", {
        ...workspacePage(1, [firstEntry]),
        nextCursor: "opaque-cursor",
      }),
      ...listed("page-2", workspacePage(1, [firstEntry, secondEntry]), "opaque-cursor"),
    );

    const entries = projectWorkspaceRootBinding(state)?.entries;
    expect(entries?.items.map((entry) => entry.entryId)).toEqual([
      "entry-a",
      "entry-b",
    ]);
    expect(entries?.nextCursor).toBeUndefined();
  });

  test("rejects a duplicate Load more request while its cursor is in flight", () => {
    const ready = reduce(
      withRoot(),
      ...listed("page-1", {
        ...workspacePage(1, [fileEntry("entry-a", "a.parquet")]),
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
      withRoot(openSessions("session-a")),
      ...listed("request-a", workspacePage(1, [fileEntry("entry-a", "a.parquet")])),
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
      withRoot(),
      ...listed("request-a", workspacePage(1, [fileEntry("entry-a", "a.parquet")])),
    );

    state = reduce(state, { type: "workspace-root/added", root: workspaceRoot });

    expect(projectWorkspaceRootBinding(state)?.entries.items).toHaveLength(1);
  });

  test("removing a Workspace Root rejects late pages without closing open Tabs", () => {
    let state = reduce(
      withRoot(openSessions("session-a")),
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
    const state = reduce(withRoot(openSessions("session-a")), entryLoadStarted("request-late"));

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
      withRoot(),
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
    const file = fileEntry("file-1", "orders.parquet", { relativeDisplayPath: "warehouse/orders.parquet" });
    let state = reduce(withRoot(), ...listed("root-1", workspacePage(1, [file])));

    // The refresh re-lists the same path under a fresh Entry reference, and
    // recognition has not run again yet.
    state = reduce(
      state,
      ...listed("root-2", workspacePage(2, [{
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
    const asFile = fileEntry("entry-1", "orders", { relativeDisplayPath: "warehouse/orders" });
    let state = reduce(withRoot(), ...listed("root-1", workspacePage(1, [asFile])));

    state = reduce(
      state,
      ...listed("root-2", workspacePage(2, [{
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
    const directory = directoryEntry("directory-a", "nested");
    let state = reduce(
      withRoot(),
      ...listed("root-1", workspacePage(1, [directory])),
      ...listed("child-1", workspacePage(1, [fileEntry("nested-file", "nested.parquet", {
        parentEntryId: directory.entryId,
        relativeDisplayPath: "nested/nested.parquet",
      })], directory.entryId)),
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
      entryLoadSucceeded("root-2", workspacePage(2, [fileEntry("replacement", "replacement.parquet")])),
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
    const state = reduce(
      withRoot(),
      ...listed("root-1", workspacePage(1, [fileEntry("entry-a", "a.parquet")])),
      entryLoadStarted("root-2"),
      entryLoadFailed("root-2", "native listing failed"),
    );

    const entries = projectWorkspaceRootBinding(state)?.entries;
    expect(entries?.status).toBe("error");
    expect(entries?.error).toBe("native listing failed");
    expect(entries?.items.map((entry) => entry.entryId)).toEqual(["entry-a"]);
  });

  test("a partial cursor-less child re-listing merges instead of restarting", () => {
    const directory = directoryEntry("directory-a", "nested");
    const first = fileEntry("nested-a", "a.parquet", {
      parentEntryId: directory.entryId,
      relativeDisplayPath: "nested/a.parquet",
    });
    const second = { ...first, entryId: "nested-b", name: "b.parquet" };
    let state = reduce(
      withRoot(),
      ...listed("root-1", workspacePage(1, [directory])),
      ...listed("child-1", {
        ...workspacePage(1, [first], directory.entryId),
        nextCursor: "opaque-cursor",
      }),
      ...listed("child-2", workspacePage(1, [second], directory.entryId), "opaque-cursor"),
    );
    expect(
      projectWorkspaceRootBinding(state)
        ?.entries.items[0]?.children?.items.map((entry) => entry.entryId),
    ).toEqual(["nested-a", "nested-b"]);

    // Re-listing the same directory serves the cached first page again. It is
    // a re-alignment, not a restart, so the second page stays loaded.
    state = reduce(
      state,
      ...listed("child-3", {
        ...workspacePage(1, [first], directory.entryId),
        nextCursor: "opaque-cursor",
      }),
    );

    const children = projectWorkspaceRootBinding(state)
      ?.entries.items[0]?.children;
    expect(children?.status).toBe("loaded");
    expect(children?.items.map((entry) => entry.entryId))
      .toEqual(["nested-a", "nested-b"]);
  });

  test("a complete cursor-less child re-listing replaces what it listed before", () => {
    const directory = directoryEntry("directory-a", "nested");
    const stale = fileEntry("nested-stale", "stale.parquet", {
      parentEntryId: directory.entryId,
      relativeDisplayPath: "nested/stale.parquet",
    });
    const fresh = { ...stale, entryId: "nested-fresh", name: "fresh.parquet" };
    const state = reduce(
      withRoot(),
      ...listed("root-1", workspacePage(1, [directory])),
      ...listed("child-1", workspacePage(1, [stale], directory.entryId)),
      ...listed("child-2", workspacePage(1, [fresh], directory.entryId)),
    );

    expect(
      projectWorkspaceRootBinding(state)
        ?.entries.items[0]?.children?.items.map((entry) => entry.entryId),
    ).toEqual(["nested-fresh"]);
  });

  test("a re-listing prunes only the sub-trees of entries it dropped", () => {
    const parent = directoryEntry("parent", "parent");
    const kept = directoryEntry("kept", "kept", {
      parentEntryId: parent.entryId,
      relativeDisplayPath: "parent/kept",
    });
    const dropped = { ...kept, entryId: "dropped", name: "dropped" };
    const childFile = (entryId: string, name: string, parentEntryId: string) => fileEntry(entryId, name, {
      parentEntryId,
      relativeDisplayPath: `parent/${parentEntryId}/${name}`,
    });
    let state = reduce(
      withRoot(),
      ...listed("root-1", workspacePage(1, [parent])),
      ...listed("parent-1", workspacePage(1, [kept, dropped], parent.entryId)),
      ...listed("kept-1", workspacePage(1, [childFile("kept-file", "kept.parquet", kept.entryId)], kept.entryId)),
      ...listed(
        "dropped-1",
        workspacePage(1, [childFile("dropped-file", "dropped.parquet", dropped.entryId)], dropped.entryId),
      ),
    );
    expect(Object.keys(state.workspaceRoot?.collections ?? {}).sort()).toEqual([
      "@entry:dropped",
      "@entry:kept",
      "@entry:parent",
      "@root",
    ]);

    state = reduce(state, ...listed("parent-2", workspacePage(1, [kept], parent.entryId)));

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
      openSessions("session-a", "session-b", "session-c"),
      split("session-b", "pane-1", "right"),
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
      openSessions("session-a", "session-b"),
      split("session-b", "pane-1", "right"),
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

    expect(resolveWorkspaceEntryPlacement(openSessions("session-a"), "pane-1", true)).toEqual({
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

/**
 * A fresh Workspace with these Sessions opened into the current Pane, a
 * minute apart from 10:00, in order.
 */
function openSessions(...sessionIds: string[]): InspectorWorkspaceState {
  return reduce(
    createInspectorWorkspaceState(),
    ...sessionIds.map((sessionId, minute) => opened(seed(sessionId, `2026-08-01T10:0${minute}:00Z`))),
  );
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

/** A Query started from a File Tab that succeeds with `query`. */
/** One Run from the Session's editor: submitted, accepted under the query's id, succeeded. */
function queried(sessionId: string, query: QueryRun): InspectorWorkspaceAction[] {
  const attemptId = `attempt-${query.runId}`;
  return [
    { type: "run/submitted", sessionId, tabId: sessionId, attemptId,
      input: { sql: query.sql, captureProfile: { runtimeMetrics: "collect" } }, submittedAtMillis: null },
    { type: "run/accepted", sessionId, attemptId, runId: query.runId, acceptedAtMillis: null },
    { type: "run/succeeded", sessionId, attemptId, query },
  ];
}

function split(
  tabId: string,
  targetPaneId: string,
  direction: Extract<InspectorWorkspaceAction, { type: "tab/split" }>["direction"],
): InspectorWorkspaceAction {
  return { type: "tab/split", tabId, targetPaneId, direction };
}

function seed(
  sessionId: string,
  openedAt: string,
  overrides: {
    overview?: Partial<DocumentOverview>;
    route?: InspectionRoute;
    queryDraft?: string;
  } = {},
): InspectionSessionSeed {
  return {
    overview: overviewFor(sessionId, overrides.overview),
    openedAt,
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
const page = parquetPageRoute;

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

/** `state` (a fresh Workspace by default) with the test Workspace Root added. */
function withRoot(state: InspectorWorkspaceState = createInspectorWorkspaceState()): InspectorWorkspaceState {
  return reduce(state, { type: "workspace-root/added", root: workspaceRoot });
}

/** A discovered Parquet candidate file whose relative path is its name. */
function fileEntry(entryId: string, name: string, overrides: Partial<WorkspaceEntry> = {}): WorkspaceEntry {
  return {
    entryId,
    structuralKind: "file",
    recognition: { status: "candidate", targetKind: "parquet" },
    name,
    relativeDisplayPath: name,
    ...overrides,
  };
}

/** A discovered directory whose relative path is its name. */
function directoryEntry(entryId: string, name: string, overrides: Partial<WorkspaceEntry> = {}): WorkspaceEntry {
  return {
    entryId,
    structuralKind: "directory",
    recognition: { status: "notTarget" },
    name,
    relativeDisplayPath: name,
    ...overrides,
  };
}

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

/** One listing request of `page`'s parent that starts and then lands `page`. */
function listed(
  requestId: string,
  page: WorkspaceEntryPage,
  cursor?: string,
): [InspectorWorkspaceAction, InspectorWorkspaceAction] {
  return [
    entryLoadStarted(requestId, page.parentEntryId, cursor),
    entryLoadSucceeded(requestId, page, page.parentEntryId, cursor),
  ];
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
