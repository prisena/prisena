import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { browserMockSeededOverview, isTauri, nativeWindowLabel } from "./api";
import { createNativeWorkspaceWindowPlatform } from "./api/workspaceWindowPlatform";
import { BUILD_QUERY } from "./buildSelection";
import {
  preloadSqlEditor,
  releaseSqlEditorDocument,
} from "./components/sql-editor/LazyCodeMirrorEditor";
import { InspectorWorkbench } from "./components/workbench/InspectorWorkbench";
import { preloadDeferredPresentations } from "./components/workbench/deferredPresentations";
import { createEditorWindowHost } from "./editorWindows";
import {
  useFormatCapabilities,
  useFormatCapabilityStore,
  type AdmittedCapabilityDirectory,
  type FormatCapabilities,
  type FormatId,
} from "./formats/frontend";
import { useGenerator } from "./generator/useGenerator";
import { useI18n } from "./i18n";
import { browserMockQueryRun, loadedBrowserMockPayloads } from "./api/browserMockPayloads";
import { mockOverview } from "./mockData";
import { connectNativeFileMenu } from "./nativeFileMenu";
import { errorMessage } from "./shared/errors";
import type {
  ColumnChunk,
  GenerationSnapshot,
  InspectionRoute,
  InspectorActions,
  InspectorData,
  InspectorWorkspaceActions,
  ParquetFileRoute,
  ParquetPage,
  ParquetPreviewScope,
  QuickLookRequest,
  SectionKey,
  TargetKind,
  WorkbenchProps,
} from "./types";
import { editorTabPlacement, projectEditorWindowState } from "./workbench/editorWindowState";
import {
  structureWindowRows
} from "./workbench/inspectionPaging";
import { routeToParquetLevel } from "./workbench/inspectionRoute";
import { createNativeWorkspaceTabDrag } from "./workbench/nativeWorkspaceTabDrag";
import { cancelSessionQuery, executeSessionQuery } from "./workbench/queryExecution";
import { useInspectionSessionIO } from "./workbench/useInspectionSessionIO";
import { readSessionStructure } from "./workbench/pluginSessionSlot";
import { useWorkspaceReducer } from "./workbench/useWorkspaceReducer";
import { useWorkspaceSources } from "./workbench/useWorkspaceSources";
import { createWorkspacePaneBindingsProjector } from "./workbench/workspaceBindings";
import {
  getSessionState,
  getTabState,
  projectWorkspaceRootBinding,
  sessionTabRoute,
} from "./workbench/workspaceSelectors";
import type {
  InspectionSessionState,
  InspectorWorkspaceState,
} from "./workbench/workspaceState";

const browser = !isTauri();
const browserMockSeed = browser ? browserMockSeededOverview : null;

// Browser Mock seeds its one published Session (a Parquet file fixture) when a
// selected plugin publishes that target with structural Open evidence. Its
// producing plugin owns every structural window and loads it through its own
// scoped I/O.
const initialData: InspectorData = {
  targetKind: mockOverview.targetKind,
  overview: browserMockSeed,
  quickLook: {},
  rowGroups: [],
  rowGroupOffset: 0,
  rowGroupLimit: structureWindowRows(),
  rowGroupTotal: 0,
  columnPaths: {},
  columnChunks: {},
  pages: {},
  preview: null,
  pageDetail: null,
  query: null,
};

/**
 * Browser Mock seeds its recorded Run as the Session's producer publishes it,
 * when bootstrap has already loaded the recorded Worker payloads.
 */
function browserMockInitialRun() {
  const payloads = loadedBrowserMockPayloads();
  if (!BUILD_QUERY || !initialData.overview || !payloads) return undefined;
  return browserMockQueryRun(payloads, initialData.overview, {
    runId: "mock-run-seeded",
    sql: payloads.query.header.sql,
    durationMs: 1_842,
  });
}

export function App() {
  const { t } = useI18n();
  const formatCapabilities = useFormatCapabilities();
  const [initialRun] = useState(browserMockInitialRun);
  const { workspace, workspaceRef, dispatch, lifetimes } = useWorkspaceReducer(initialData, initialRun);
  // The Workspace owner alone applies epoch loss (ADR-0145): each valid
  // directory snapshot marks every Session whose exact Worker epoch ended.
  // Editor Windows receive the resulting Tab state through the owner
  // projection and never run a second reducer.
  const capabilityStore = useFormatCapabilityStore();
  useEffect(() => {
    let applied: AdmittedCapabilityDirectory | null = null;
    const sync = () => {
      const { admitted } = capabilityStore.getSnapshot();
      if (admitted === null || admitted === applied) return;
      applied = admitted;
      dispatch({
        type: "workers/directory-applied",
        directoryRevision: admitted.directory.revision,
        workers: admitted.workers.map((worker) => ({
          entryReference: worker.entry.entryReference,
          epochReference: worker.entry.epochReference,
          status: worker.entry.status,
        })),
      });
    };
    sync();
    return capabilityStore.subscribe(sync);
  }, [capabilityStore, dispatch]);
  const reportWindowError = useRef(() => {});
  reportWindowError.current = () => { dispatch({ type: "workspace/set-error", error: t("workspace.editorWindowUnavailable") }); };
  const nativeTabDrag = useMemo(() => createNativeWorkspaceTabDrag((source) => {
    const state = workspaceRef.current;
    const tab = state.tabs[source.tabId];
    return Boolean(tab && state.panes[source.paneId]?.tabIds.includes(source.tabId)
      && (!(tab.kind === "file" || tab.kind === "run") || !state.sessions[tab.sessionId]?.closeRequest));
  }), [workspaceRef]);
  const editorWindows = useMemo(() => createEditorWindowHost({
    detach: (tabId, windowId) => dispatch({ type: "editor-window/detach", tabId, windowId }),
    restore: (windowId) => { dispatch({ type: "editor-window/return", windowId }); },
    moveTab: (tabId, windowId) => { dispatch({ type: "editor-window/move-tab", tabId, windowId }); },
    focus: (windowId) => { dispatch({ type: "editor-window/focus", windowId }); },
    reportError: () => reportWindowError.current(),
    source: (tabId) => editorTabPlacement(workspaceRef.current, tabId),
    nativeWindows: isTauri() ? createNativeWorkspaceWindowPlatform(nativeWindowLabel()!) : undefined,
  }), [dispatch, workspaceRef]);
  useEffect(() => {
    const stop = editorWindows.start();
    return () => { const drag = nativeTabDrag.current(); if (drag) nativeTabDrag.cancel(drag.token); stop(); };
  }, [editorWindows, nativeTabDrag]);
  const retainedSqlSessionIdsRef = useRef(new Set(Object.keys(workspace.sessions)));
  useEffect(() => {
    preloadSqlEditor();
    void preloadDeferredPresentations();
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
    loadPreview,
    ensureRouteData,
    loadQuickLook,
    initializeSession,
    loadDocumentPage,
    loadDocumentRows,
  } = useInspectionSessionIO({
    workspaceRef,
    dispatch,
    formatFunctions: formatCapabilities,
    lifetimes,
  });
  const {
    loadWorkspaceEntries,
    pickWorkspaceRoot,
    openMountedRoot,
    cancelCurrentOpenAttempt,
    removeWorkspaceRoot,
    activateWorkspaceEntry,
    openFormat,
    openFile,
    openGeneratedTarget,
    openLatestRevision,
    retryFailedOpen,
    reopenLostSession,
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
        openFile: async (presentingWindow) => {
          if (presentingWindow && !editorWindows.activate(presentingWindow)) return;
          await openFile({ presentingWindow });
        },
        openFolder: async (presentingWindow) => {
          if (presentingWindow && !editorWindows.activate(presentingWindow)) return;
          await pickWorkspaceRoot();
        },
      },
      undefined,
      nativeWindowLabel() ?? undefined,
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
  }, [editorWindows, openFile, pickWorkspaceRoot]);

  const navigate = useCallback((tabId: string, route: InspectionRoute) => {
    const snapshot = workspaceRef.current;
    const tab = getTabState(snapshot, tabId);
    if (!tab || (tab.kind !== "file" && tab.kind !== "run")) return;
    const sessionId = tab.sessionId;
    if (!getSessionState(snapshot, sessionId)) return;
    dispatch({ type: "tab/navigate", sourceTabId: tabId, route });
    void ensureRouteData(sessionId, route);
  }, [ensureRouteData]);

  const navigateToLevel = useCallback((
    tabId: string,
    page: ParquetFileRoute,
  ) => {
    const tab = getTabState(workspaceRef.current, tabId);
    const session = tab && (tab.kind === "file" || tab.kind === "run")
      ? getSessionState(workspaceRef.current, tab.sessionId) : undefined;
    if (!session) return;
    navigate(tabId, routeToParquetLevel(session.overview.targetKind, page));
  }, [navigate, workspaceRef]);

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
    if (!tab || (tab.kind !== "file" && tab.kind !== "run")) return;
    const sessionId = tab.sessionId;
    const session = getSessionState(workspaceRef.current, sessionId);
    if (!session) return;
    const route = routeForSection(session, tab.route, section, formatCapabilities);
    navigate(tabId, route);
  }, [formatCapabilities, navigate]);

  const runQuery = useCallback(async (
    sessionId: string,
    tabId: string,
    sql: string,
  ) => {
    await executeSessionQuery(
      workspaceRef,
      dispatch,
      sessionId,
      tabId,
      sql,
      formatCapabilities,
    );
  }, [formatCapabilities, dispatch, workspaceRef]);

  const makeSessionActions = useCallback((
    sessionId: string,
    tabId: string,
    targetKind: TargetKind,
  ): InspectorActions => {
    const routeOf = () => sessionTabRoute(getTabState(workspaceRef.current, tabId));
    const shared = {
    selectSection(section: SectionKey) {
      selectSection(tabId, section);
    },
    loadRowGroupPage(offset: number) {
      return loadRowGroupPage(sessionId, offset);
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
    cancelQuery() {
      return cancelSessionQuery(workspaceRef, dispatch, sessionId, tabId);
    },
    // The picture's three intents (ADR-0087). The account is Session state and
    // the two readings are the Tab's, which is why only the first is I/O.
    loadQuickLook(request: QuickLookRequest) {
      return loadQuickLook(sessionId, request);
    },
    expandQuickLook(key: string) {
      dispatch({ type: "quick-look/expand", tabId, key });
    },
    setQuickLookHover(key: string | null) {
      dispatch({ type: "quick-look/hover", tabId, key });
    },
    setQuickLookRowFilter(key: string, text: string) {
      dispatch({ type: "quick-look/row-filter", tabId, key, text });
    },
    // Inspection Document reads (ADR-0155 P5): a deferred page's Retry and
    // one `rows` window, both scoped to this Session's producer.
    loadDocumentPage(pageId: string, blockIndex?: number) {
      return loadDocumentPage(sessionId, pageId, blockIndex);
    },
    loadDocumentRows(pageId: string, blockIndex: number, offset: number) {
      return loadDocumentRows(sessionId, tabId, pageId, blockIndex, offset);
    },
    };
    const owner = getSessionState(workspaceRef.current, sessionId);
    if (!owner) throw new Error("A File action cannot outlive its Session");
    const scoped = owner.overview.worker
      ? formatCapabilities.forProvider(owner.overview.worker) : formatCapabilities;
    const formatModule = scoped
      .frontendModule(targetKind);
    const boundActions = formatModule.bindActions?.({
      targetKind,
      sharedActions: shared,
      parquetLevelActions: shared,
      openTarget: () => openFormat(formatModule.descriptor.formatId),
    });
    if (boundActions) return boundActions;
    throw new Error(`Selected frontend module has no action binding for ${targetKind}`);
  }, [
    loadColumnChunkPage,
    loadDocumentPage,
    loadDocumentRows,
    loadParquetPagePage,
    loadParquetPageDetail,
    loadPreview,
    loadQuickLook,
    loadRowGroupPage,
    openFormat,
    runQuery,
    selectColumn,
    selectParquetPage,
    selectRowGroup,
    selectSection,
    workspaceRef,
    formatCapabilities,
  ]);

  const projectPaneBindings = useMemo(
    () => createWorkspacePaneBindingsProjector(makeSessionActions, formatCapabilities),
    [formatCapabilities, makeSessionActions],
  );
  const panes = useMemo(
    () => projectPaneBindings(projectEditorWindowState(workspace, null)),
    [projectPaneBindings, workspace],
  );
  const workspaceRoot = useMemo(
    () => projectWorkspaceRootBinding(workspace),
    [workspace],
  );
  const showGenerationTab = useCallback((snapshot: GenerationSnapshot) => {
    dispatch({
      type: "generation/tab-opened",
      snapshot,
      paneId: workspaceRef.current.activePaneId,
    });
  }, []);
  // The Workspace owner runs the one generation controller (ADR-0121). Editor
  // Windows present the same Workspace and receive this controller with their
  // snapshot, so no window starts a second poller or claims the live job.
  const generatorController = useGenerator({
    root: workspaceRoot,
    openTarget: openGeneratedTarget,
    refreshRoot: loadWorkspaceEntries,
    showJob: showGenerationTab,
  });
  // Every Tab showing the live job follows it (ADR-0092). The reducer decides
  // whether a Tab is still following, so this only forwards.
  const generationSnapshot = generatorController.snapshot;
  useEffect(() => {
    if (generationSnapshot) dispatch({ type: "generation/tab-synced", snapshot: generationSnapshot });
  }, [generationSnapshot]);
  const workspaceActions = useMemo<InspectorWorkspaceActions>(() => ({
    nativeTabDrag,
    moveTabToNewWindow: editorWindows.open,
    moveTabAtNativePointer: browser ? undefined : editorWindows.moveAtPointer,
    openFormat,
    openFile,
    openGeneratedTarget,
    openGenerationTab: showGenerationTab,
    pickWorkspaceRoot,
    loadWorkspaceEntries,
    activateWorkspaceEntry,
    removeWorkspaceRoot,
    openMountedRoot,
    cancelOpenAttempt: cancelCurrentOpenAttempt,
    retryFailedOpen,
    activatePane(paneId) {
      dispatch({ type: "pane/activate", paneId });
    },
    activateTab(paneId, tabId) {
      dispatch({ type: "tab/activate", paneId, tabId });
    },
    closeTab,
    // Deliberately ungated on `opening`. These four move Tabs between Panes and
    // touch nothing native, and ADR-0116 turns on a publication landing in the
    // slot its Opening Tab was *moved* to. The guards predate that Tab and made
    // the promise unreachable: the strip still offered the drag, showed the drop
    // highlight, and dropped the gesture on release.
    moveTab(tabId, targetPaneId, targetIndex) {
      dispatch({ type: "tab/move", tabId, targetPaneId, targetIndex });
    },
    splitTab(tabId, targetPaneId, direction) {
      dispatch({ type: "tab/split", tabId, targetPaneId, direction });
    },
    movePaneGroup(sourcePaneId, targetPaneId) {
      dispatch({ type: "pane/move", sourcePaneId, targetPaneId });
    },
    splitPaneGroup(sourcePaneId, targetPaneId, direction) {
      dispatch({ type: "pane/split", sourcePaneId, targetPaneId, direction });
    },
    openLatestRevision,
    reopenLostSession,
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
    editorWindows,
    nativeTabDrag,
    activateWorkspaceEntry,
    cancelCurrentOpenAttempt,
    closeTab,
    loadWorkspaceEntries,
    navigate,
    openFormat,
    openFile,
    openGeneratedTarget,
    openLatestRevision,
    openMountedRoot,
    pickWorkspaceRoot,
    removeWorkspaceRoot,
    reopenLostSession,
    showGenerationTab,
  ]);

  const workbenchProps = useMemo<WorkbenchProps>(() => ({
    browserPreview: browser,
    generatorController,
    workspaceRoot,
    panes,
    layout: workspace.layout,
    activePaneId: workspace.mainActivePaneId,
    rootSelectionInFlight: workspace.rootSelectionInFlight,
    runningSessionIds: workspace.runningSessionIds,
    error: workspace.error,
    errorCategory: workspace.errorCategory,
    workspaceActions,
  }), [
    generatorController,
    panes,
    workspace.error,
    workspace.errorCategory,
    workspace.layout,
    workspace.mainActivePaneId,
    workspace.rootSelectionInFlight,
    workspace.runningSessionIds,
    workspaceActions,
    workspaceRoot,
  ]);
  // One projector and one actions object per Editor Window, so a child sees the
  // same identity-preserving Pane bindings the main Window does and a render
  // here does not re-render every `useWorkbenchActions` consumer over there.
  const editorWindowProjections = useRef(new Map<string, {
    factory: typeof makeSessionActions;
    project: (state: InspectorWorkspaceState) => WorkbenchProps["panes"];
    base: InspectorWorkspaceActions;
    actions: InspectorWorkspaceActions;
  }>());
  useLayoutEffect(() => {
    for (const id of editorWindowProjections.current.keys()) {
      if (!workspace.editorWindows[id]) editorWindowProjections.current.delete(id);
    }
    editorWindows.publish((id) => {
      if (!workspace.editorWindows[id]) return null;
      const previous = editorWindowProjections.current.get(id);
      const held = previous?.base === workspaceActions && previous.factory === makeSessionActions
        ? previous
        : {
            factory: makeSessionActions,
            project: previous?.factory === makeSessionActions
              ? previous.project
              : createWorkspacePaneBindingsProjector(makeSessionActions),
            base: workspaceActions,
            actions: {
              ...workspaceActions,
              ...presentingOnEditorWindow(workspaceActions, () => editorWindows.nativeLabel(id)),
              moveTabToMainWindow: (tabId: string) => {
                editorWindows.move(tabId, null);
              },
              returnToMainWindow: () => editorWindows.returnWindow(id),
            },
          };
      if (held !== previous) editorWindowProjections.current.set(id, held);
      const view = projectEditorWindowState(workspace, id);
      return {
        ...workbenchProps,
        workspaceRoot: null,
        panes: held.project(view),
        layout: view.layout,
        activePaneId: view.activePaneId,
        workspaceActions: held.actions,
      };
    });
  }, [editorWindows, makeSessionActions, workbenchProps, workspace, workspaceActions]);

  return (
    <div className="app-root">
      <InspectorWorkbench {...workbenchProps} />
    </div>
  );
}

/**
 * Re-bind the Opens that end in a native picker for one Editor Window, so each
 * names that window when it asks the shell for a picker (ADR-0121). The action
 * still runs in the owner's realm — only the sheet moves — and the label is
 * read when the command runs, not when this object is built, so it is whatever
 * the window reported.
 */
function presentingOnEditorWindow(
  actions: InspectorWorkspaceActions,
  nativeLabel: () => string | null,
): Pick<InspectorWorkspaceActions, "openFile" | "openFormat"> {
  return {
    openFile: () => actions.openFile({ presentingWindow: nativeLabel() ?? undefined }),
    openFormat: (formatId: FormatId) => actions.openFormat(
      formatId,
      { presentingWindow: nativeLabel() ?? undefined },
    ),
  };
}

function routeForSection(
  session: InspectionSessionState,
  route: InspectionRoute,
  section: SectionKey,
  formatCapabilities: FormatCapabilities,
): InspectionRoute {
  if (section === "query") return { root: "query" };
  const scoped = session.overview.worker
    ? formatCapabilities.forProvider(session.overview.worker) : formatCapabilities;
  const moduleRoute = scoped.frontendModule(session.overview.targetKind).projectSectionRoute?.({
    overview: session.overview,
    firstRowGroupOrdinal: readSessionStructure(session).metadata.rowGroups[0]?.ordinal ?? null,
  }, route, section);
  if (moduleRoute) return moduleRoute;
  throw new Error(`Selected ${session.overview.targetKind} frontend has no Section navigation projection`);
}
