import { useCallback, useEffect, useMemo, useRef } from "react";
import { inspectorApi, isTauri } from "./api";
import {
  makeMockColumnChunks,
  makeMockParquetPages,
  mockOverview,
  mockQueryResult,
  mockRowGroups,
} from "./mockData";
import { errorMessage } from "./shared/errors";
import type {
  ColumnChunk,
  InspectionRoute,
  InspectorActions,
  InspectorData,
  InspectorWorkspaceActions,
  ParquetPage,
  SectionKey,
} from "./types";
import { InspectorWorkbench } from "./components/InspectorWorkbench";
import {
  preloadSqlEditor,
  releaseSqlEditorDocument,
} from "./components/sql-editor/LazyCodeMirrorEditor";
import { parquetRoute, parquetRoutePage } from "./workbench/inspectionRoute";
import { parquetPageCollectionKey } from "./workbench/previewScope";
import {
  getTabState,
  getSessionState,
  projectWorkspaceRootBindings,
} from "./workbench/workspaceSelectors";
import type { InspectionSessionState } from "./workbench/workspaceState";
import { createWorkspacePaneBindingsProjector } from "./workbench/workspaceBindings";
import {
  COLUMN_CHUNK_PAGE_SIZE,
  PARQUET_PAGE_SIZE,
  ROW_GROUP_PAGE_SIZE,
} from "./workbench/inspectionPaging";
import { useInspectionSessionIO } from "./workbench/useInspectionSessionIO";
import { useWorkspaceReducer } from "./workbench/useWorkspaceReducer";
import { useWorkspaceSources } from "./workbench/useWorkspaceSources";

const browser = !isTauri();
const initialMockChunks = makeMockColumnChunks(0);
const initialMockPages = makeMockParquetPages(0, 0);

const initialData: InspectorData = {
  targetKind: "parquetFile",
  overview: browser ? mockOverview : null,
  rowGroups: browser ? mockRowGroups.slice(0, ROW_GROUP_PAGE_SIZE) : [],
  rowGroupOffset: 0,
  rowGroupLimit: ROW_GROUP_PAGE_SIZE,
  rowGroupTotal: browser ? mockRowGroups.length : 0,
  columnChunks: browser
    ? {
        0: {
          offset: 0,
          limit: COLUMN_CHUNK_PAGE_SIZE,
          total: initialMockChunks.length,
          items: initialMockChunks.slice(0, COLUMN_CHUNK_PAGE_SIZE),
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
  const { workspace, workspaceRef, dispatch } = useWorkspaceReducer(initialData);
  const retainedSqlSessionIdsRef = useRef(new Set(Object.keys(workspace.sessions)));
  useEffect(() => {
    preloadSqlEditor();
  }, []);
  useEffect(() => {
    const currentSessionIds = new Set(Object.keys(workspace.sessions));
    for (const sessionId of retainedSqlSessionIdsRef.current) {
      if (!currentSessionIds.has(sessionId)) releaseSqlEditorDocument(sessionId);
    }
    retainedSqlSessionIdsRef.current = currentSessionIds;
  }, [workspace.sessions]);
  const {
    loadRowGroupPage,
    loadColumnChunkPage,
    loadParquetPagePage,
    loadPreview,
    ensureRouteData,
    initializeSession,
  } = useInspectionSessionIO({
    workspaceRef,
    dispatch,
  });
  const {
    loadWorkspaceEntries,
    pickWorkspaceRoot,
    removeWorkspaceRoot,
    activateWorkspaceEntry,
    openFile,
    openPaimonTable,
    openLatestRevision,
    closeTab,
  } = useWorkspaceSources({
    workspaceRef,
    dispatch,
    initializeSession,
  });

  const navigate = useCallback((tabId: string, route: InspectionRoute) => {
    const snapshot = workspaceRef.current;
    if (snapshot.opening) return;
    const tab = getTabState(snapshot, tabId);
    if (!tab) return;
    const sessionId = tab.sessionId;
    if (!getSessionState(snapshot, sessionId)) return;
    dispatch({ type: "tab/navigate", sourceTabId: tabId, route });
    void ensureRouteData(sessionId, route);
  }, [ensureRouteData]);

  const selectRowGroup = useCallback(async (tabId: string, ordinal: number) => {
    const route: InspectionRoute = {
      root: "file",
      file: parquetRoute({ page: "row-group", rowGroup: ordinal }),
    };
    navigate(tabId, route);
  }, [navigate]);

  const selectColumn = useCallback((tabId: string, column: ColumnChunk) => {
    navigate(tabId, {
      root: "file",
      file: parquetRoute({
        page: "column-chunk",
        rowGroup: column.rowGroup,
        column: column.ordinal,
      }),
    });
  }, [navigate]);

  const selectParquetPage = useCallback((
    tabId: string,
    page: ParquetPage,
  ) => {
    navigate(tabId, {
      root: "file",
      file: parquetRoute({
        page: "page",
        rowGroup: page.rowGroup,
        column: page.column,
        parquetPage: page.ordinal,
      }),
    });
  }, [navigate]);

  const selectSection = useCallback((tabId: string, section: SectionKey) => {
    const tab = getTabState(workspaceRef.current, tabId);
    if (!tab) return;
    const sessionId = tab.sessionId;
    const session = getSessionState(workspaceRef.current, sessionId);
    if (!session) return;
    const route = routeForSection(session, tab.route, section);
    navigate(tabId, route);
  }, [navigate]);

  const runQuery = useCallback(async (
    sessionId: string,
    tabId: string,
    sql: string,
  ) => {
    const session = getSessionState(workspaceRef.current, sessionId);
    if (!session || session.closeRequest) return;
    if (!dispatch({ type: "run/started", sessionId, tabId })) return;
    try {
      const query = await inspectorApi.runQuery(sessionId, sql);
      dispatch({
        type: "run/succeeded",
        sessionId,
        tabId,
        query,
      });
    } catch (error) {
      dispatch({
        type: "run/failed",
        sessionId,
        tabId,
        error: errorMessage(error),
      });
    }
  }, []);

  const makeSessionActions = useCallback((
    sessionId: string,
    tabId: string,
  ): InspectorActions => ({
    targetKind: "parquetFile",
    pickFile: openFile,
    selectSection(section) {
      selectSection(tabId, section);
    },
    loadRowGroupPage(offset) {
      return loadRowGroupPage(sessionId, offset);
    },
    selectRowGroup(ordinal) {
      return selectRowGroup(tabId, ordinal);
    },
    loadColumnChunkPage(rowGroup, offset) {
      return loadColumnChunkPage(sessionId, rowGroup, offset);
    },
    selectColumn(column) {
      selectColumn(tabId, column);
    },
    loadParquetPagePage(rowGroup, column, offset) {
      const route = getTabState(workspaceRef.current, tabId)?.route;
      return route
        ? loadParquetPagePage(sessionId, route, rowGroup, column, offset)
        : Promise.resolve();
    },
    selectParquetPage(page) {
      selectParquetPage(tabId, page);
    },
    loadPreview(scope, offset) {
      return loadPreview(sessionId, tabId, scope, offset);
    },
    dismissPreview() {
      dispatch({ type: "preview/dismissed", sessionId, tabId });
    },
    updateQueryDraft(sql) {
      dispatch({ type: "session/set-query-draft", sessionId, sql });
    },
    runQuery(sql) {
      return runQuery(sessionId, tabId, sql);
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

  const projectPaneBindings = useMemo(
    () => createWorkspacePaneBindingsProjector(makeSessionActions),
    [makeSessionActions],
  );
  const panes = useMemo(
    () => projectPaneBindings(workspace),
    [projectPaneBindings, workspace],
  );
  const workspaceRoots = useMemo(
    () => projectWorkspaceRootBindings(workspace),
    [workspace],
  );
  const workspaceActions = useMemo<InspectorWorkspaceActions>(() => ({
    openFile,
    openPaimonTable,
    pickWorkspaceRoot,
    loadWorkspaceEntries,
    activateWorkspaceEntry,
    removeWorkspaceRoot,
    activatePane(paneId) {
      dispatch({ type: "pane/activate", paneId });
    },
    activateTab(paneId, tabId) {
      dispatch({ type: "tab/activate", paneId, tabId });
    },
    closeTab,
    moveTab(tabId, targetPaneId, targetIndex) {
      if (workspaceRef.current.opening) return;
      dispatch({ type: "tab/move", tabId, targetPaneId, targetIndex });
    },
    moveTabToNewColumn(tabId) {
      if (workspaceRef.current.opening) return;
      dispatch({ type: "tab/move-to-new-column", tabId });
    },
    openLatestRevision,
    dismissError(sessionId) {
      dispatch(sessionId
        ? { type: "session/dismiss-error", sessionId }
        : { type: "workspace/set-error", error: null });
    },
    navigate,
    setSplitRatio(splitId, ratio) {
      dispatch({ type: "layout/set-split-ratio", splitId, ratio });
    },
  }), [
    activateWorkspaceEntry,
    closeTab,
    loadWorkspaceEntries,
    navigate,
    openFile,
    openPaimonTable,
    openLatestRevision,
    pickWorkspaceRoot,
    removeWorkspaceRoot,
  ]);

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
        error={workspace.error}
        errorCategory={workspace.errorCategory}
        workspaceActions={workspaceActions}
      />
    </div>
  );
}

function routeForSection(
  session: InspectionSessionState,
  route: InspectionRoute,
  section: SectionKey,
): InspectionRoute {
  switch (section) {
    // "snapshot"/"manifests" have no Nav Button and are not reachable today;
    // they land on the same Overview Route an unrecognized section would.
    case "overview":
    case "snapshot":
    case "manifests":
      return { root: "file", file: parquetRoute({ page: "overview" }) };
    case "schema":
      return { root: "file", file: parquetRoute({ page: "schema" }) };
    case "row-groups":
      return { root: "file", file: parquetRoute({ page: "row-groups" }) };
    case "columns": {
      const filePage = route.root === "file"
        ? parquetRoutePage(route.file)
        : null;
      const current = filePage
        && (filePage.page === "row-group"
          || filePage.page === "column-chunk"
          || filePage.page === "page")
        ? filePage.rowGroup
        : session.metadata.rowGroups[0]?.ordinal ?? 0;
      return {
        root: "file",
        file: parquetRoute({ page: "row-group", rowGroup: current }),
      };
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
