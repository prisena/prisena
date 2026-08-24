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
  PaimonManifestEntry,
  ParquetFileRoute,
  ParquetPage,
  ParquetPreviewScope,
  SectionKey,
  TargetKind,
} from "./types";
import { InspectorWorkbench } from "./components/workbench/InspectorWorkbench";
import {
  preloadSqlEditor,
  releaseSqlEditorDocument,
} from "./components/sql-editor/LazyCodeMirrorEditor";
import {
  addressedFileReference,
  addressedParquetPage,
  inspectionRouteKey,
  paimonRoute,
  parquetRoute,
  routeToParquetLevel,
} from "./workbench/inspectionRoute";
import { parquetPageCollectionKey } from "./workbench/previewScope";
import {
  getTabState,
  getSessionState,
  projectWorkspaceRootBinding,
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
import { connectNativeFileMenu } from "./nativeFileMenu";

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
  columnPaths: browser
    ? Object.fromEntries(initialMockChunks.map((column) => [
        column.ordinal,
        column.path,
      ]))
    : {},
  columnChunks: browser
    ? {
        0: {
          status: "available" as const,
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
          status: "available" as const,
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
  pageDetail: null,
  query: browser ? mockQueryResult : null,
};

export function App() {
  const { workspace, workspaceRef, dispatch } = useWorkspaceReducer(initialData);
  const retainedSqlSessionIdsRef = useRef(new Set(Object.keys(workspace.sessions)));
  const paimonRevealSequenceRef = useRef(0);
  const paimonRevealByTabRef = useRef(new Map<string, string>());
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
    loadParquetPageDetail,
    loadManifestPage,
    loadManifestEntryPage,
    loadPaimonCurrentRevisionRoot,
    loadPaimonAccountPage,
    findPaimonDataFileIdentityPage,
    loadPaimonCurrentRevisionRawValue,
    loadPaimonCurrentRevisionText,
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
    openMountedRoot,
    cancelCurrentOpenAttempt,
    removeWorkspaceRoot,
    activateWorkspaceEntry,
    openFile,
    openPaimonTable,
    openDataFileAsTarget,
    openLatestRevision,
    closeTab,
  } = useWorkspaceSources({
    workspaceRef,
    dispatch,
    initializeSession,
  });
  useEffect(() => {
    if (browser) return;
    let disposed = false;
    let disconnect: (() => void) | null = null;
    void connectNativeFileMenu(
      {
        openFile,
        openFolder: pickWorkspaceRoot,
      },
    ).then((registeredDisconnect) => {
      if (disposed) registeredDisconnect();
      else disconnect = registeredDisconnect;
    }).catch((error) => {
      if (!disposed) {
        dispatch({ type: "workspace/set-error", error: errorMessage(error) });
      }
    });
    return () => {
      disposed = true;
      disconnect?.();
    };
  }, [openFile, pickWorkspaceRoot]);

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

  const navigateToLevel = useCallback((
    tabId: string,
    page: ParquetFileRoute,
  ) => {
    const current = getTabState(workspaceRef.current, tabId)?.route;
    if (!current) return;
    navigate(tabId, routeToParquetLevel(current, page));
  }, [navigate]);

  const selectRowGroup = useCallback(async (tabId: string, ordinal: number) => {
    navigateToLevel(tabId, { page: "row-group", rowGroup: ordinal });
  }, [navigateToLevel]);

  const selectColumn = useCallback((tabId: string, column: ColumnChunk) => {
    navigateToLevel(tabId, {
      page: "column-chunk",
      rowGroup: column.rowGroup,
      column: column.ordinal,
    });
  }, [navigateToLevel]);

  const selectParquetPage = useCallback((
    tabId: string,
    page: ParquetPage,
  ) => {
    navigateToLevel(tabId, {
      page: "page",
      rowGroup: page.rowGroup,
      column: page.column,
      parquetPage: page.ordinal,
    });
  }, [navigateToLevel]);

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
    targetKind: TargetKind,
  ): InspectorActions => {
    const routeOf = () => getTabState(workspaceRef.current, tabId)?.route;
    // A Paimon Session reads its Parquet levels through the data file its Route
    // addresses; a Parquet Session reads its own file, and passes no reference.
    const reference = () => {
      const route = routeOf();
      return route ? addressedFileReference(route) : undefined;
    };
    const shared = {
    selectSection(section: SectionKey) {
      selectSection(tabId, section);
    },
    loadRowGroupPage(offset: number) {
      return loadRowGroupPage(sessionId, offset, reference());
    },
    selectRowGroup(ordinal: number) {
      return selectRowGroup(tabId, ordinal);
    },
    loadColumnChunkPage(
      rowGroup: number,
      offset: number,
      owner: "route" | "outline" = "route",
    ) {
      return loadColumnChunkPage(
        sessionId,
        rowGroup,
        offset,
        reference(),
        owner,
      );
    },
    selectColumn(column: ColumnChunk) {
      selectColumn(tabId, column);
    },
    loadParquetPagePage(
      rowGroup: number,
      column: number,
      offset: number,
      owner: "route" | "outline" = "route",
    ) {
      const route = routeOf();
      return route
        ? loadParquetPagePage(
            sessionId,
            route,
            rowGroup,
            column,
            offset,
            owner,
          )
        : Promise.resolve();
    },
    selectParquetPage(page: ParquetPage) {
      selectParquetPage(tabId, page);
    },
    loadParquetPageDetail(rowGroup: number, column: number, page: number) {
      return loadParquetPageDetail(
        sessionId,
        tabId,
        rowGroup,
        column,
        page,
      );
    },
    loadPreview(scope: ParquetPreviewScope, offset: number) {
      return loadPreview(sessionId, tabId, scope, offset);
    },
    dismissPreview() {
      dispatch({ type: "preview/dismissed", sessionId, tabId });
    },
    dismissPageDetail() {
      dispatch({ type: "page-detail/dismissed", sessionId, tabId });
    },
    updateQueryDraft(sql: string) {
      dispatch({ type: "session/set-query-draft", sessionId, sql });
    },
    runQuery(sql: string) {
      return runQuery(sessionId, tabId, sql);
    },
    };

    if (targetKind === "parquetFile") {
      return { targetKind, pickFile: openFile, ...shared };
    }
    return {
      targetKind,
      ...shared,
      loadCurrentRevisionRoot() {
        return loadPaimonCurrentRevisionRoot(sessionId);
      },
      loadCurrentRevisionPage(request, owner = "route") {
        return loadPaimonAccountPage(sessionId, request, owner);
      },
      async revealDataFileIdentity(dataFileIdentityReference) {
        const sourceTab = getTabState(workspaceRef.current, tabId);
        if (sourceTab?.kind !== "file" || sourceTab.sessionId !== sessionId) return;
        const sourceRouteKey = inspectionRouteKey(sourceTab.route);
        paimonRevealSequenceRef.current += 1;
        const requestId = `paimon-source-reveal-${paimonRevealSequenceRef.current}`;
        paimonRevealByTabRef.current.set(tabId, requestId);
        const isCurrent = () => {
          const tab = getTabState(workspaceRef.current, tabId);
          const session = getSessionState(workspaceRef.current, sessionId);
          return paimonRevealByTabRef.current.get(tabId) === requestId
            && tab?.kind === "file"
            && tab.sessionId === sessionId
            && inspectionRouteKey(tab.route) === sourceRouteKey
            && session?.closeRequest === null;
        };
        try {
          const found = await findPaimonDataFileIdentityPage(
            sessionId,
            dataFileIdentityReference,
            isCurrent,
          );
          if (!found || !isCurrent()) return;
          const route: InspectionRoute = {
            root: "file",
            file: paimonRoute({
              page: "data-file",
              dataFileIdentityReference,
              fileReference: found.item.fileReference,
              within: null,
              accountRequest: found.request,
            }),
          };
          navigate(tabId, route);
          if (found.item.fileReference) {
            await loadRowGroupPage(sessionId, 0, found.item.fileReference);
          }
        } finally {
          if (paimonRevealByTabRef.current.get(tabId) === requestId) {
            paimonRevealByTabRef.current.delete(tabId);
          }
        }
      },
      loadCurrentRevisionText(kind) {
        return loadPaimonCurrentRevisionText(sessionId, kind);
      },
      loadCurrentRevisionRawValue(retainedValueReference) {
        return loadPaimonCurrentRevisionRawValue(sessionId, retainedValueReference);
      },
      loadManifestPage(offset: number) {
        return loadManifestPage(sessionId, offset);
      },
      async selectManifest(manifest: string) {
        navigate(tabId, {
          root: "file",
          file: paimonRoute({ page: "manifests" }),
        });
        await loadManifestEntryPage(sessionId, manifest, 0);
      },
      loadManifestEntryPage(manifest: string, offset: number) {
        return loadManifestEntryPage(sessionId, manifest, offset);
      },
      async selectDataFile(manifest: string, entry: PaimonManifestEntry) {
        // Only a walk-minted reference reaches the Route, so a rejected or
        // not-implemented entry opens its metadata and nothing more.
        const fileReference = entry.drillIn.status === "available"
          ? entry.drillIn.fileReference
          : null;
        void manifest;
        void entry;
        navigate(tabId, {
          root: "file",
          file: paimonRoute({ page: "current-revision" }),
        });
        if (fileReference) await loadRowGroupPage(sessionId, 0, fileReference);
      },
      openDataFileAsTarget(entry: PaimonManifestEntry) {
        return entry.drillIn.status === "available"
          ? openDataFileAsTarget(sessionId, entry.drillIn.fileReference)
          : Promise.resolve();
      },
      openDataFileReferenceAsTarget(fileReference: string) {
        return openDataFileAsTarget(sessionId, fileReference);
      },
    };
  }, [
    loadColumnChunkPage,
    loadManifestEntryPage,
    loadManifestPage,
    loadPaimonAccountPage,
    findPaimonDataFileIdentityPage,
    loadPaimonCurrentRevisionRoot,
    loadPaimonCurrentRevisionText,
    loadPaimonCurrentRevisionRawValue,
    loadParquetPagePage,
    loadParquetPageDetail,
    loadPreview,
    loadRowGroupPage,
    navigate,
    openDataFileAsTarget,
    openFile,
    runQuery,
    selectColumn,
    selectParquetPage,
    selectRowGroup,
    selectSection,
    workspaceRef,
  ]);

  const projectPaneBindings = useMemo(
    () => createWorkspacePaneBindingsProjector(makeSessionActions),
    [makeSessionActions],
  );
  const panes = useMemo(
    () => projectPaneBindings(workspace),
    [projectPaneBindings, workspace],
  );
  const workspaceRoot = useMemo(
    () => projectWorkspaceRootBinding(workspace),
    [workspace],
  );
  const workspaceActions = useMemo<InspectorWorkspaceActions>(() => ({
    openFile,
    openPaimonTable,
    pickWorkspaceRoot,
    loadWorkspaceEntries,
    activateWorkspaceEntry,
    removeWorkspaceRoot,
    openMountedRoot,
    cancelOpenAttempt: cancelCurrentOpenAttempt,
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
    splitTab(tabId, targetPaneId, direction) {
      if (workspaceRef.current.opening) return;
      dispatch({ type: "tab/split", tabId, targetPaneId, direction });
    },
    movePaneGroup(sourcePaneId, targetPaneId) {
      if (workspaceRef.current.opening) return;
      dispatch({ type: "pane/move", sourcePaneId, targetPaneId });
    },
    splitPaneGroup(sourcePaneId, targetPaneId, direction) {
      if (workspaceRef.current.opening) return;
      dispatch({ type: "pane/split", sourcePaneId, targetPaneId, direction });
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
    cancelCurrentOpenAttempt,
    closeTab,
    loadWorkspaceEntries,
    navigate,
    openFile,
    openPaimonTable,
    openLatestRevision,
    openMountedRoot,
    pickWorkspaceRoot,
    removeWorkspaceRoot,
  ]);

  return (
    <div className="prototype-root">
      <InspectorWorkbench
        browserPreview={browser}
        workspaceRoot={workspaceRoot}
        panes={panes}
        layout={workspace.layout}
        activePaneId={workspace.activePaneId}
        opening={workspace.opening}
        openAttempt={workspace.openAttempt}
        runningSessionId={workspace.runningSessionId}
        error={workspace.error}
        errorCategory={workspace.errorCategory}
        workspaceActions={workspaceActions}
      />
    </div>
  );
}

/** The Paimon destination a section names, staying inside the open table. */
function paimonRouteForSection(section: SectionKey): InspectionRoute {
  switch (section) {
    case "snapshot":
      return { root: "file", file: paimonRoute({ page: "snapshot" }) };
    case "schema":
      return { root: "file", file: paimonRoute({ page: "schema" }) };
    case "manifests":
    case "row-groups":
    case "columns":
      return { root: "file", file: paimonRoute({ page: "manifests" }) };
    default:
      return { root: "file", file: paimonRoute({ page: "overview" }) };
  }
}

function routeForSection(
  session: InspectionSessionState,
  route: InspectionRoute,
  section: SectionKey,
): InspectionRoute {
  if (section === "query") return { root: "query" };
  // A section is a destination inside the target that is open. Building a
  // Parquet Route here for a Paimon Session would navigate it out of its own
  // target, which is the failure this whole seam exists to prevent.
  if (session.overview.targetKind === "paimonTable") {
    return paimonRouteForSection(section);
  }
  switch (section) {
    case "overview":
    case "snapshot":
    case "manifests":
      return { root: "file", file: parquetRoute({ page: "overview" }) };
    case "schema":
      return { root: "file", file: parquetRoute({ page: "schema" }) };
    case "row-groups":
      return { root: "file", file: parquetRoute({ page: "row-groups" }) };
    case "columns": {
      const filePage = addressedParquetPage(route);
      const current = filePage
        && (filePage.page === "row-group"
          || filePage.page === "column-chunk"
          || filePage.page === "page"
          || filePage.page === "page-stored-payload")
        ? filePage.rowGroup
        : session.metadata.rowGroups[0]?.ordinal ?? 0;
      return {
        root: "file",
        file: parquetRoute({ page: "row-group", rowGroup: current }),
      };
    }
    case "plan":
      return { root: "run", page: "plans" };
    case "results":
      return { root: "run", page: "results" };
    case "arrow":
      return { root: "run", page: "arrow" };
  }
}
