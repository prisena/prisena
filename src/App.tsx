import { useCallback, useMemo, useReducer, useRef } from "react";
import { inspectorApi, isTauri } from "./api";
import {
  makeMockColumnChunks,
  makeMockParquetPages,
  mockOverview,
  mockQueryResult,
  mockRowGroups,
} from "./mockData";
import type {
  ColumnChunk,
  InspectionRoute,
  InspectorActions,
  InspectorData,
  ParquetPage,
  ParquetPreviewScope,
  SectionKey,
  WorkspaceEntryActivationOptions,
} from "./types";
import { InspectorWorkbench } from "./components/InspectorWorkbench";
import {
  createInspectorWorkspaceState,
  findSessionPaneId,
  findWorkspaceActivationSession,
  getActiveSessionState,
  getLeafPaneIds,
  getSessionState,
  inspectorWorkspaceReducer,
  parquetPageCollectionKey,
  parquetPreviewScopeKey,
  parquetPreviewScopeKeyForRoute,
  projectWorkspacePaneBindings,
  projectWorkspaceRootBindings,
  resolveWorkspaceEntryPlacement,
  routeForLatestRevision,
  type InspectionSessionState,
  type InspectorWorkspaceState,
} from "./workbench/inspectorWorkspaceState";

const PAGE_SIZE = 100;
const COLUMN_PAGE_SIZE = 100;
const PARQUET_PAGE_SIZE = 100;
const PREVIEW_PAGE_SIZE = 50;
const browser = !isTauri();
const initialMockChunks = makeMockColumnChunks(0);
const initialMockPages = makeMockParquetPages(0, 0);

const initialData: InspectorData = {
  overview: browser ? mockOverview : null,
  rowGroups: browser ? mockRowGroups.slice(0, PAGE_SIZE) : [],
  rowGroupOffset: 0,
  rowGroupLimit: PAGE_SIZE,
  rowGroupTotal: browser ? mockRowGroups.length : 0,
  columnChunks: browser
    ? {
        0: {
          offset: 0,
          limit: COLUMN_PAGE_SIZE,
          total: initialMockChunks.length,
          items: initialMockChunks.slice(0, COLUMN_PAGE_SIZE),
        },
      }
    : {},
  pages: browser
    ? {
        [parquetPageCollectionKey(0, 0)]: {
          rowGroup: 0,
          column: 0,
          offset: 0,
          limit: PARQUET_PAGE_SIZE,
          total: initialMockPages.length,
          items: initialMockPages.slice(0, PARQUET_PAGE_SIZE),
          warnings: ["Browser preview uses illustrative Page headers."],
        },
      }
    : {},
  preview: null,
  query: browser ? mockQueryResult : null,
};

export function App() {
  const [workspace, dispatch] = useReducer(
    inspectorWorkspaceReducer,
    initialData,
    createInspectorWorkspaceState,
  );
  const workspaceRef = useRef(workspace);
  workspaceRef.current = workspace;
  const openingGuardRef = useRef(workspace.opening);
  openingGuardRef.current = workspace.opening;
  const runningSessionGuardRef = useRef(workspace.runningSessionId);
  runningSessionGuardRef.current = workspace.runningSessionId;
  const closingSessionIdsRef = useRef(new Set<string>());
  const pageRequestSequenceRef = useRef(0);
  const pageRequestsBySessionRef = useRef(new Map<
    string,
    { requestId: string; targetKey: string }
  >());
  const previewRequestSequenceRef = useRef(0);
  const previewingSessionIdsRef = useRef(new Map<string, string>());
  const removingWorkspaceRootIdsRef = useRef(new Set<string>());
  const workspaceEntryRequestSequenceRef = useRef(0);

  const failSessionRequest = useCallback((
    sessionId: string,
    busy: "row-groups" | "columns",
    error: unknown,
  ) => {
    dispatch({
      type: "session/request-failed",
      sessionId,
      busy,
      error: errorMessage(error),
    });
  }, []);

  const loadRowGroupPage = useCallback(async (
    sessionId: string,
    offset: number,
  ) => {
    dispatch({ type: "metadata/row-groups-started", sessionId });
    try {
      const page = await inspectorApi.getRowGroups(sessionId, offset, PAGE_SIZE);
      dispatch({ type: "metadata/row-groups-loaded", sessionId, page });
    } catch (error) {
      failSessionRequest(sessionId, "row-groups", error);
    }
  }, [failSessionRequest]);

  const loadColumnChunkPage = useCallback(async (
    sessionId: string,
    rowGroup: number,
    offset: number,
  ) => {
    dispatch({ type: "metadata/column-chunks-started", sessionId });
    try {
      const page = await inspectorApi.getColumnChunks(
        sessionId,
        rowGroup,
        offset,
        COLUMN_PAGE_SIZE,
      );
      dispatch({
        type: "metadata/column-chunks-loaded",
        sessionId,
        rowGroup,
        page,
      });
    } catch (error) {
      failSessionRequest(sessionId, "columns", error);
    }
  }, [failSessionRequest]);

  const loadParquetPagePage = useCallback(async (
    sessionId: string,
    rowGroup: number,
    column: number,
    offset: number,
  ) => {
    if (
      !getSessionState(workspaceRef.current, sessionId)
      || closingSessionIdsRef.current.has(sessionId)
    ) return;
    const targetKey = `${rowGroup}:${column}:${offset}`;
    const activeRequest = pageRequestsBySessionRef.current.get(sessionId);
    if (activeRequest?.targetKey === targetKey) return;
    pageRequestSequenceRef.current += 1;
    const requestId = `pages-${pageRequestSequenceRef.current}`;
    pageRequestsBySessionRef.current.set(sessionId, { requestId, targetKey });
    dispatch({
      type: "metadata/pages-started",
      sessionId,
      requestId,
      rowGroup,
      column,
      offset,
    });
    try {
      const page = await inspectorApi.getParquetPages(
        sessionId,
        rowGroup,
        column,
        offset,
        PARQUET_PAGE_SIZE,
      );
      dispatch({
        type: "metadata/pages-loaded",
        sessionId,
        requestId,
        page,
      });
    } catch (error) {
      dispatch({
        type: "metadata/pages-failed",
        sessionId,
        requestId,
        error: errorMessage(error),
      });
    } finally {
      if (
        pageRequestsBySessionRef.current.get(sessionId)?.requestId === requestId
      ) {
        pageRequestsBySessionRef.current.delete(sessionId);
      }
    }
  }, []);

  const loadPreview = useCallback(async (
    sessionId: string,
    scope: ParquetPreviewScope,
    offset: number,
  ) => {
    const session = getSessionState(workspaceRef.current, sessionId);
    const scopeKey = parquetPreviewScopeKey(scope);
    if (
      !session
      || runningSessionGuardRef.current !== null
      || session.busy !== null
      || previewingSessionIdsRef.current.has(sessionId)
      || parquetPreviewScopeKeyForRoute(session.route) !== scopeKey
    ) return;
    previewRequestSequenceRef.current += 1;
    const requestId = `preview-${previewRequestSequenceRef.current}`;
    previewingSessionIdsRef.current.set(sessionId, requestId);
    dispatch({ type: "preview/started", sessionId, requestId, scopeKey });
    try {
      const data = await inspectorApi.previewParquetData(
        sessionId,
        scope,
        offset,
        PREVIEW_PAGE_SIZE,
      );
      dispatch({
        type: "preview/loaded",
        sessionId,
        requestId,
        scopeKey,
        data,
      });
    } catch (error) {
      dispatch({
        type: "preview/failed",
        sessionId,
        requestId,
        scopeKey,
        error: errorMessage(error),
      });
    } finally {
      if (previewingSessionIdsRef.current.get(sessionId) === requestId) {
        previewingSessionIdsRef.current.delete(sessionId);
      }
    }
  }, []);

  const ensureRouteData = useCallback(async (
    sessionId: string,
    route: InspectionRoute,
  ) => {
    if (route.root !== "file") return;
    const fileRoute = route.file;
    if (
      fileRoute.page !== "row-group"
      && fileRoute.page !== "column-chunk"
      && fileRoute.page !== "page"
    ) {
      return;
    }
    let session = getSessionState(workspaceRef.current, sessionId);
    if (!session) return;
    const offset = Math.floor(fileRoute.rowGroup / PAGE_SIZE) * PAGE_SIZE;
    const groupLoaded = session.metadata.rowGroups.some(
      (group) => group.ordinal === fileRoute.rowGroup,
    );
    if (!groupLoaded) {
      await loadRowGroupPage(sessionId, offset);
      session = getSessionState(workspaceRef.current, sessionId);
      if (!session) return;
    }
    if (!session.metadata.columnChunks[fileRoute.rowGroup]) {
      const columnOffset = fileRoute.page === "column-chunk"
        || fileRoute.page === "page"
        ? Math.floor(fileRoute.column / COLUMN_PAGE_SIZE) * COLUMN_PAGE_SIZE
        : 0;
      await loadColumnChunkPage(sessionId, fileRoute.rowGroup, columnOffset);
    }
    if (fileRoute.page === "column-chunk" || fileRoute.page === "page") {
      const pageKey = parquetPageCollectionKey(
        fileRoute.rowGroup,
        fileRoute.column,
      );
      const loaded = getSessionState(workspaceRef.current, sessionId)
        ?.metadata.pages[pageKey];
      const requestedPage = fileRoute.page === "page"
        ? fileRoute.parquetPage
        : 0;
      const inWindow = loaded?.items.some((page) => page.ordinal === requestedPage);
      if (!inWindow) {
        await loadParquetPagePage(
          sessionId,
          fileRoute.rowGroup,
          fileRoute.column,
          Math.floor(requestedPage / PARQUET_PAGE_SIZE) * PARQUET_PAGE_SIZE,
        );
      }
    }
  }, [loadColumnChunkPage, loadParquetPagePage, loadRowGroupPage]);

  const initializeSession = useCallback(async (
    sessionId: string,
    route: InspectionRoute,
  ) => {
    const rowGroup = route.root === "file"
      && (
        route.file.page === "row-group"
        || route.file.page === "column-chunk"
        || route.file.page === "page"
      )
      ? route.file.rowGroup
      : 0;
    const offset = Math.floor(rowGroup / PAGE_SIZE) * PAGE_SIZE;
    await loadRowGroupPage(sessionId, offset);
    if (
      route.root === "file"
      && (
        route.file.page === "row-group"
        || route.file.page === "column-chunk"
        || route.file.page === "page"
      )
    ) {
      const columnOffset = route.file.page === "column-chunk"
        || route.file.page === "page"
        ? Math.floor(route.file.column / COLUMN_PAGE_SIZE) * COLUMN_PAGE_SIZE
        : 0;
      await loadColumnChunkPage(sessionId, route.file.rowGroup, columnOffset);
      if (route.file.page === "column-chunk" || route.file.page === "page") {
        const pageOffset = route.file.page === "page"
          ? Math.floor(route.file.parquetPage / PARQUET_PAGE_SIZE)
            * PARQUET_PAGE_SIZE
          : 0;
        await loadParquetPagePage(
          sessionId,
          route.file.rowGroup,
          route.file.column,
          pageOffset,
        );
      }
    }
  }, [loadColumnChunkPage, loadParquetPagePage, loadRowGroupPage]);

  const loadWorkspaceEntries = useCallback(async (
    rootId: string,
    parentEntryId?: string,
    cursor?: string,
  ) => {
    workspaceEntryRequestSequenceRef.current += 1;
    const requestId = `workspace-entry-${workspaceEntryRequestSequenceRef.current}`;
    dispatch({
      type: "workspace-entry/load-started",
      rootId,
      parentEntryId,
      cursor,
      requestId,
    });
    try {
      const page = await inspectorApi.listWorkspaceEntries(
        rootId,
        parentEntryId,
        cursor,
      );
      dispatch({
        type: "workspace-entry/load-succeeded",
        rootId,
        parentEntryId,
        cursor,
        requestId,
        page,
      });
    } catch (error) {
      dispatch({
        type: "workspace-entry/load-failed",
        rootId,
        parentEntryId,
        requestId,
        error: errorMessage(error),
      });
    }
  }, []);

  const pickWorkspaceRoot = useCallback(async () => {
    if (openingGuardRef.current || runningSessionGuardRef.current) return;
    openingGuardRef.current = true;
    dispatch({ type: "workspace/open-started" });
    try {
      const picked = await inspectorApi.pickWorkspaceRoot();
      if (picked.canceled || !picked.root) {
        dispatch({ type: "workspace/open-cancelled" });
        return;
      }
      dispatch({ type: "workspace-root/added", root: picked.root });
      void loadWorkspaceEntries(picked.root.rootId);
    } catch (error) {
      dispatch({ type: "workspace/open-failed", error: errorMessage(error) });
    } finally {
      openingGuardRef.current = false;
    }
  }, [loadWorkspaceEntries]);

  const removeWorkspaceRoot = useCallback(async (rootId: string) => {
    if (removingWorkspaceRootIdsRef.current.has(rootId)) return false;
    removingWorkspaceRootIdsRef.current.add(rootId);
    try {
      const removed = await inspectorApi.removeWorkspaceRoot(rootId);
      if (!removed) {
        dispatch({
          type: "workspace/set-error",
          error: "Workspace Root was already unavailable",
        });
        return false;
      }
      dispatch({ type: "workspace-root/removed", rootId });
      dispatch({ type: "workspace/set-error", error: null });
      return true;
    } catch (error) {
      dispatch({ type: "workspace/set-error", error: errorMessage(error) });
      return false;
    } finally {
      removingWorkspaceRootIdsRef.current.delete(rootId);
    }
  }, []);

  const activateWorkspaceEntry = useCallback(async (
    rootId: string,
    entryId: string,
    options: WorkspaceEntryActivationOptions,
  ) => {
    if (openingGuardRef.current || runningSessionGuardRef.current) return;
    const snapshot = workspaceRef.current;
    const { targetPaneId, placement } = resolveWorkspaceEntryPlacement(
      snapshot,
      options.targetPaneId,
      Boolean(options.openToSide),
    );
    const requestedMode = options.openToSide ? "fresh" : options.mode;
    openingGuardRef.current = true;
    dispatch({ type: "workspace/open-started" });
    try {
      let activation = await inspectorApi.activateWorkspaceEntry(
        rootId,
        entryId,
        requestedMode,
      );
      if (activation.kind === "existing") {
        if (requestedMode === "fresh") {
          throw new Error("Fresh Workspace activation did not open a Session");
        }
        const target = findWorkspaceActivationSession(
          workspaceRef.current,
          activation.sessionIds,
          activation.sourceRevision,
          targetPaneId,
          closingSessionIdsRef.current,
        );
        if (target) {
          const availableSessionIds = activation.sessionIds.filter(
            (sessionId) => !closingSessionIdsRef.current.has(sessionId),
          );
          dispatch({
            type: "workspace-entry/focus-existing",
            sessionIds: availableSessionIds,
            sourceRevision: activation.sourceRevision,
            preferredPaneId: targetPaneId,
          });
          dispatch({ type: "workspace/open-cancelled" });
          return;
        }
        // A matching native Session may have closed in the frontend meanwhile.
        activation = await inspectorApi.activateWorkspaceEntry(
          rootId,
          entryId,
          "fresh",
        );
      }
      if (activation.kind !== "opened") {
        throw new Error("Fresh Workspace activation did not open a Session");
      }
      const route: InspectionRoute = { root: "file", file: { page: "overview" } };
      dispatch({
        type: "session/opened",
        placement,
        session: {
          overview: activation.overview,
          openedAt: new Date().toISOString(),
          route,
        },
      });
      void initializeSession(activation.overview.sessionId, route);
    } catch (error) {
      dispatch({ type: "workspace/open-failed", error: errorMessage(error) });
    } finally {
      openingGuardRef.current = false;
    }
  }, [initializeSession]);

  const openFile = useCallback(async () => {
    if (openingGuardRef.current || runningSessionGuardRef.current) return;
    const targetPaneId = fixedPaneId(
      workspaceRef.current,
      workspaceRef.current.activePaneId,
    );
    openingGuardRef.current = true;
    dispatch({ type: "workspace/open-started" });
    try {
      const picked = await inspectorApi.pickParquet();
      if (picked.canceled || !picked.file) {
        dispatch({ type: "workspace/open-cancelled" });
        return;
      }
      const route: InspectionRoute = { root: "file", file: { page: "overview" } };
      dispatch({
        type: "session/opened",
        placement: { kind: "pane", paneId: targetPaneId },
        session: {
          overview: picked.file,
          openedAt: new Date().toISOString(),
          route,
        },
      });
      void initializeSession(picked.file.sessionId, route);
    } catch (error) {
      dispatch({ type: "workspace/open-failed", error: errorMessage(error) });
    } finally {
      openingGuardRef.current = false;
    }
  }, [initializeSession]);

  const openLatestRevision = useCallback(async (
    sourceSessionId: string,
    placement: "current" | "other-column",
  ) => {
    const source = getSessionState(workspaceRef.current, sourceSessionId);
    if (
      !source
      || openingGuardRef.current
      || runningSessionGuardRef.current
      || closingSessionIdsRef.current.has(sourceSessionId)
    ) {
      return;
    }
    const originPaneId = fixedPaneId(
      workspaceRef.current,
      findSessionPaneId(workspaceRef.current, sourceSessionId)
        ?? workspaceRef.current.activePaneId,
    );
    const fixedPlacement = placement === "other-column"
      ? { kind: "other-column" as const, originPaneId }
      : { kind: "pane" as const, paneId: originPaneId };
    openingGuardRef.current = true;
    dispatch({ type: "workspace/open-started" });
    try {
      const overview = await inspectorApi.openLatestRevision(sourceSessionId);
      const route = routeForLatestRevision(source.route, overview);
      dispatch({
        type: "session/opened",
        placement: fixedPlacement,
        copyFromSessionId: sourceSessionId,
        session: {
          overview,
          openedAt: new Date().toISOString(),
          route,
          queryDraft: source.queryDraft,
        },
      });
      void initializeSession(overview.sessionId, route);
    } catch (error) {
      dispatch({ type: "workspace/open-failed", error: errorMessage(error) });
    } finally {
      openingGuardRef.current = false;
    }
  }, [initializeSession]);

  const closeTab = useCallback(async (sessionId: string) => {
    if (
      openingGuardRef.current
      || runningSessionGuardRef.current === sessionId
      || closingSessionIdsRef.current.has(sessionId)
      || !getSessionState(workspaceRef.current, sessionId)
    ) return;
    closingSessionIdsRef.current.add(sessionId);
    pageRequestsBySessionRef.current.delete(sessionId);
    previewingSessionIdsRef.current.delete(sessionId);
    try {
      await inspectorApi.closeInspectionSession(sessionId);
      dispatch({ type: "workspace/set-error", error: null });
      dispatch({ type: "tab/close", sessionId });
    } catch (error) {
      dispatch({ type: "workspace/set-error", error: errorMessage(error) });
    } finally {
      closingSessionIdsRef.current.delete(sessionId);
    }
  }, []);

  const navigate = useCallback((sessionId: string, route: InspectionRoute) => {
    if (!getSessionState(workspaceRef.current, sessionId)) return;
    previewingSessionIdsRef.current.delete(sessionId);
    dispatch({ type: "session/navigate", sessionId, route });
    void ensureRouteData(sessionId, route);
  }, [ensureRouteData]);

  const selectRowGroup = useCallback(async (sessionId: string, ordinal: number) => {
    const route: InspectionRoute = {
      root: "file",
      file: { page: "row-group", rowGroup: ordinal },
    };
    navigate(sessionId, route);
  }, [navigate]);

  const selectColumn = useCallback((sessionId: string, column: ColumnChunk) => {
    navigate(sessionId, {
      root: "file",
      file: {
        page: "column-chunk",
        rowGroup: column.rowGroup,
        column: column.ordinal,
      },
    });
  }, [navigate]);

  const selectParquetPage = useCallback((
    sessionId: string,
    page: ParquetPage,
  ) => {
    navigate(sessionId, {
      root: "file",
      file: {
        page: "page",
        rowGroup: page.rowGroup,
        column: page.column,
        parquetPage: page.ordinal,
      },
    });
  }, [navigate]);

  const selectSection = useCallback((sessionId: string, section: SectionKey) => {
    const session = getSessionState(workspaceRef.current, sessionId);
    if (!session) return;
    const route = routeForSection(session, section);
    navigate(sessionId, route);
  }, [navigate]);

  const runQuery = useCallback(async (sessionId: string, sql: string) => {
    const session = getSessionState(workspaceRef.current, sessionId);
    if (
      runningSessionGuardRef.current !== null
      || closingSessionIdsRef.current.has(sessionId)
      || !session
      || session.busy !== null
    ) return;
    runningSessionGuardRef.current = sessionId;
    dispatch({ type: "run/started", sessionId });
    try {
      const query = await inspectorApi.runQuery(sessionId, sql);
      dispatch({ type: "run/succeeded", sessionId, query });
    } catch (error) {
      dispatch({ type: "run/failed", sessionId, error: errorMessage(error) });
    } finally {
      if (runningSessionGuardRef.current === sessionId) {
        runningSessionGuardRef.current = null;
      }
    }
  }, []);

  const makeSessionActions = useCallback((sessionId: string): InspectorActions => ({
    pickFile: openFile,
    selectSection(section) {
      selectSection(sessionId, section);
    },
    loadRowGroupPage(offset) {
      return loadRowGroupPage(sessionId, offset);
    },
    selectRowGroup(ordinal) {
      return selectRowGroup(sessionId, ordinal);
    },
    loadColumnChunkPage(rowGroup, offset) {
      return loadColumnChunkPage(sessionId, rowGroup, offset);
    },
    selectColumn(column) {
      selectColumn(sessionId, column);
    },
    loadParquetPagePage(rowGroup, column, offset) {
      return loadParquetPagePage(sessionId, rowGroup, column, offset);
    },
    selectParquetPage(page) {
      selectParquetPage(sessionId, page);
    },
    loadPreview(scope, offset) {
      return loadPreview(sessionId, scope, offset);
    },
    dismissPreview() {
      previewingSessionIdsRef.current.delete(sessionId);
      dispatch({ type: "preview/dismissed", sessionId });
    },
    updateQueryDraft(sql) {
      dispatch({ type: "session/set-query-draft", sessionId, sql });
    },
    runQuery(sql) {
      return runQuery(sessionId, sql);
    },
  }), [
    loadColumnChunkPage,
    loadParquetPagePage,
    loadPreview,
    loadRowGroupPage,
    openFile,
    runQuery,
    selectColumn,
    selectParquetPage,
    selectRowGroup,
    selectSection,
  ]);

  const panes = useMemo(
    () => projectWorkspacePaneBindings(workspace, makeSessionActions),
    [makeSessionActions, workspace],
  );
  const workspaceRoots = useMemo(
    () => projectWorkspaceRootBindings(workspace),
    [workspace],
  );
  const activeSession = getActiveSessionState(workspace);

  return (
    <div className="prototype-root">
      <InspectorWorkbench
        browserPreview={browser}
        workspaceRoots={workspaceRoots}
        panes={panes}
        layout={workspace.layout}
        activePaneId={workspace.activePaneId}
        opening={workspace.opening}
        runningSessionId={workspace.runningSessionId}
        error={workspace.error ?? activeSession?.error ?? null}
        workspaceActions={{
          openFile,
          pickWorkspaceRoot,
          loadWorkspaceEntries,
          activateWorkspaceEntry,
          removeWorkspaceRoot,
          activatePane(paneId) {
            dispatch({ type: "pane/activate", paneId });
          },
          activateTab(paneId, sessionId) {
            dispatch({ type: "tab/activate", paneId, sessionId });
          },
          closeTab,
          moveTab(sessionId, targetPaneId, targetIndex) {
            dispatch({ type: "tab/move", sessionId, targetPaneId, targetIndex });
          },
          moveTabToNewColumn(sessionId) {
            dispatch({ type: "tab/move-to-new-column", sessionId });
          },
          openLatestRevision,
          navigate,
          setSplitRatio(splitId, ratio) {
            dispatch({ type: "layout/set-split-ratio", splitId, ratio });
          },
        }}
      />
    </div>
  );
}

function routeForSection(
  session: InspectionSessionState,
  section: SectionKey,
): InspectionRoute {
  switch (section) {
    case "overview":
      return { root: "file", file: { page: "overview" } };
    case "schema":
      return { root: "file", file: { page: "schema" } };
    case "row-groups":
      return { root: "file", file: { page: "row-groups" } };
    case "columns": {
      const current = session.route.root === "file"
        && (session.route.file.page === "row-group"
          || session.route.file.page === "column-chunk"
          || session.route.file.page === "page")
        ? session.route.file.rowGroup
        : session.metadata.rowGroups[0]?.ordinal ?? 0;
      return { root: "file", file: { page: "row-group", rowGroup: current } };
    }
    case "query":
      return { root: "query" };
    case "plan":
      return { root: "run", page: "plans" };
    case "results":
      return { root: "run", page: "results" };
    case "arrow":
      return { root: "run", page: "arrow" };
  }
}

function errorMessage(error: unknown) {
  return error instanceof Error ? error.message : String(error);
}

function fixedPaneId(
  workspace: InspectorWorkspaceState,
  preferredPaneId: string,
) {
  return workspace.panes[preferredPaneId]
    ? preferredPaneId
    : getLeafPaneIds(workspace.layout)[0];
}
