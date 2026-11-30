import { createNavigationController, navigationChoiceLabel, nextNavigationChoice } from "./workbench/navigationController";
import { createNavigationScrollMemory } from "./workbench/navigationScroll";
import type { WorkbenchNavigation } from "./types";
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { isTauri, nativeWindowLabel, type BrowserMockSeed } from "./api";
import { createNativeWorkspaceWindowPlatform } from "./api/workspaceWindowPlatform";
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
  type FormatId,
} from "./formats/frontend";
import { opensLocalFile, presentedPluginManifests } from "./formats/frontend/targetPresentation";
import { useGenerator } from "./generator/useGenerator";
import { useI18n } from "./i18n";
import { connectNativeFileMenu } from "./nativeFileMenu";
import { createFinderOpenReceiver } from "./nativeFinderOpen";
import { connectNativeQueryMenu, deliverQueryMenuCommand, nativeQueryMenuState } from "./nativeQueryMenu";
import type { QueryMenuCommand } from "./generated/wire/types";
import { errorMessage } from "./shared/errors";
import type {
  GenerationSnapshot,
  InspectionRoute,
  InspectorWorkspaceActions,
  SessionActions,
  WorkbenchProps,
} from "./types";
import { editorTabPlacement, projectEditorWindowState } from "./workbench/editorWindowState";
import { closeEditorWindowTabs } from "./workbench/closeEditorWindow";
import { closeRunTabsInTurn } from "./workbench/closeRunTabs";
import { createNativeWorkspaceTabDrag } from "./workbench/nativeWorkspaceTabDrag";
import { cancelSessionQuery, executeSessionQuery } from "./workbench/queryExecution";
import { queryMenuEnabled, workspaceQueryCommandSubject } from "./workbench/queryCommands";
import { presentQueryTab } from "./workbench/queryPresentation";
import { runViewsSelectable } from "./workbench/runPages";
import { focusSqlEditor, notePriorSqlDraft } from "./components/sql-editor/LazyCodeMirrorEditor";
import { takePriorSqlDraft } from "./components/sql-editor/sqlDraftHistory";
import { useInspectionSessionIO } from "./workbench/useInspectionSessionIO";
import { useWorkspaceReducer } from "./workbench/useWorkspaceReducer";
import { useWorkspaceSources } from "./workbench/useWorkspaceSources";
import { createWorkspacePaneBindingsProjector } from "./workbench/workspaceBindings";
import {
  editorSessionFor,
  findTabPaneId,
  getSessionState,
  getTabState,
  projectWorkspaceRootBinding,
  sessionTabRoute,
  workspaceHasOpenCapacity,
} from "./workbench/workspaceSelectors";
import type { InspectorWorkspaceState } from "./workbench/workspaceState";
import { rememberedWorkbenchLayout } from "./workbenchState";
import { BUILD_REMOTE_SOURCES, PLUGIN_SELECTED_PARQUET } from "./buildSelection";

const browser = !isTauri();
const opensLocalParquet = presentedPluginManifests().some(
  (manifest) => manifest.formatId === "parquet" && opensLocalFile(manifest),
);
const NO_QUERY_MENU_ENTRIES: readonly QueryMenuCommand[] = Object.freeze([]);

/**
 * The Workspace owner. `seed` is the Browser Mock's one recorded Session and
 * its recorded Runs, loaded by bootstrap before the Workbench mounts; native
 * Windows start empty.
 */
export function App({ seed = null }: { seed?: BrowserMockSeed | null } = {}) {
  const { t, formats } = useI18n();
  const formatCapabilities = useFormatCapabilities();
  const [initial] = useState(() => seed);
  const { workspace, workspaceRef, dispatch, lifetimes } = useWorkspaceReducer(
    initial?.overview ?? null,
    initial?.run,
    initial?.furtherRuns,
  );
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
          epochReference: worker.entry.epochReference ?? null,
          status: worker.entry.status,
          lastMemoryLimit: worker.entry.lastMemoryLimit,
        })),
      });
    };
    sync();
    return capabilityStore.subscribe(sync);
  }, [capabilityStore, dispatch]);
  const reportWindowError = useRef(() => {});
  reportWindowError.current = () => { dispatch({ type: "workspace/set-error", error: t("workspace.editorWindowUnavailable") }); };
  // Bound below, once the Workspace's own Tab close exists (ADR-0172).
  const closeEditorWindow = useRef((_windowId: string): Promise<void> => Promise.resolve());
  const nativeTabDrag = useMemo(() => createNativeWorkspaceTabDrag((source) => {
    const state = workspaceRef.current;
    const tab = state.tabs[source.tabId];
    return Boolean(tab && state.panes[source.paneId]?.tabIds.includes(source.tabId)
      && (!(tab.kind === "file" || tab.kind === "run") || !state.sessions[tab.sessionId]?.closeRequest));
  }), [workspaceRef]);
  const editorWindows = useMemo(() => createEditorWindowHost({
    detach: (tabId, windowId) => dispatch({ type: "editor-window/detach", tabId, windowId }),
    restore: (windowId) => { dispatch({ type: "editor-window/return", windowId }); },
    closeTabs: (windowId) => { void closeEditorWindow.current(windowId); },
    moveTab: (tabId, windowId) => { dispatch({ type: "editor-window/move-tab", tabId, windowId }); },
    // The window adapter filters explicitly tagged programmatic focus. Every
    // remaining report is an actual user/legacy focus, even if its destination
    // happens to match a pending replay; never guess origin from current state.
    focus: (windowId) => { dispatch({ type: "editor-window/focus", windowId }); },
    reportError: () => reportWindowError.current(),
    source: (tabId) => editorTabPlacement(workspaceRef.current, tabId),
    // An Editor Window starts from the layout this window requests now.
    workbenchLayout: rememberedWorkbenchLayout,
    takePriorSqlDraft,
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
  const io = useInspectionSessionIO({
    workspaceRef,
    dispatch,
    formatFunctions: formatCapabilities,
    lifetimes,
  });
  const initializeSession = io.initializeSession;
  const capabilitiesRef = useRef(formatCapabilities);
  capabilitiesRef.current = formatCapabilities;
  const ioRef = useRef(io);
  ioRef.current = io;
  const [navigationFocus, setNavigationFocus] = useState<WorkbenchNavigation["focus"]>(null);
  const navigationController = useMemo(() => createNavigationController({
    getState: () => workspaceRef.current,
    getCapabilities: () => capabilitiesRef.current,
    dispatch,
    focusWindow: (id, current) => editorWindows.focusWindow(id, current),
    ensureRouteData: (sessionId, route) => ioRef.current.ensureRouteData(sessionId, route),
    committed: (target, intent, source) => setNavigationFocus(source === "keyboard" ? { tabId: target.tabId, intent } : null),
    failed: () => { dispatch({ type: "workspace/set-error", error: t("navigation.failed") }); },
  }), [dispatch, editorWindows, t, workspaceRef]);
  const scrollMemory = useMemo(() => createNavigationScrollMemory(
    () => workspaceRef.current.navigation.history.entries,
    () => workspaceRef.current.navigation.intentVersion,
  ), [workspaceRef]);
  useEffect(() => { scrollMemory.intentVersion(); }, [scrollMemory, workspace.navigation.history]);
  const navigationForWindow = useCallback((windowId: string | null): WorkbenchNavigation => ({
    backLabel: navigationChoiceLabel(workspace, nextNavigationChoice(workspace, "back", formatCapabilities), t),
    forwardLabel: navigationChoiceLabel(workspace, nextNavigationChoice(workspace, "forward", formatCapabilities), t),
    navigate: (direction, source) => { void navigationController(direction, source, windowId); },
    currentIntent: () => workspaceRef.current.navigation.intentVersion,
    focus: navigationFocus,
  }), [formatCapabilities, navigationController, navigationFocus, t, workspace, workspaceRef]);

  const {
    pickWorkspaceRoot,
    openMountedWorkspaceRoot,
    cancelCurrentOpenAttempt,
    removeWorkspaceRoot,
    activateBrowserSelection,
    openFormat,
    openFile,
    openFinderFile,
    openLoopback,
    openGeneratedTarget,
    openLatestRevision,
    retryFailedOpen,
    reopenLostSession,
    closeTab,
    closeRunningRunTab,
  } = useWorkspaceSources({
    workspaceRef,
    dispatch,
    initializeSession,
  });
  const finderOpenPresentation = {
    open: openFinderFile,
    reportDropped: (count: number) => {
      dispatch({
        type: "workspace/set-error",
        error: t("workspace.finderOpenOverflow", { count: formats.number(count) }),
        category: "sourceOpen",
      });
    },
    reportError: (error: unknown) => {
      dispatch({ type: "workspace/set-error", error: errorMessage(error), category: "sourceOpen" });
    },
  };
  const finderOpenActions = useRef(finderOpenPresentation);
  finderOpenActions.current = finderOpenPresentation;
  const finderOpenReceiver = useMemo(() => {
    if (browser || !opensLocalParquet) return null;
    const owner = nativeWindowLabel();
    if (owner === null) return null;
    return createFinderOpenReceiver({
      owner,
      isReady: () => capabilityStore.getSnapshot().phase !== "syncing" && workspaceHasOpenCapacity(workspaceRef.current),
      subscribeToReadiness(wake) {
        let phase = capabilityStore.getSnapshot().phase;
        return capabilityStore.subscribe(() => {
          const next = capabilityStore.getSnapshot().phase;
          if (phase === next) return;
          phase = next;
          wake();
        });
      },
      open: (intentId) => finderOpenActions.current.open(intentId),
      reportDropped: (count) => finderOpenActions.current.reportDropped(count),
      reportError: (error) => finderOpenActions.current.reportError(error),
    });
  }, [capabilityStore, workspaceRef]);
  useEffect(() => finderOpenReceiver?.connect(), [finderOpenReceiver]);
  useEffect(() => finderOpenReceiver?.resume(), [finderOpenReceiver, workspace.openAttempts]);
  const closeRunTabs = useCallback((tabIds: readonly string[]) => closeRunTabsInTurn(tabIds, {
    read: () => workspaceRef.current,
    closeTab,
  }), [closeTab, workspaceRef]);
  closeEditorWindow.current = (windowId) => closeEditorWindowTabs(windowId, {
    read: () => workspaceRef.current,
    closeTab,
    returnRemaining: (id) => { dispatch({ type: "editor-window/return", windowId: id }); },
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
        ...(BUILD_REMOTE_SOURCES && PLUGIN_SELECTED_PARQUET ? {
          openLoopback: async (presentingWindow?: string) => {
            if (presentingWindow && !editorWindows.activate(presentingWindow)) return;
            await openLoopback({ presentingWindow });
          },
        } : {}),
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
  }, [editorWindows, openFile, openLoopback, pickWorkspaceRoot]);
  // A Query menu item reaches the window the shell found frontmost; that
  // window's Workbench decides it as it decides the item's key (#658 D1, D3).
  useEffect(() => {
    if (browser) return;
    let disposed = false;
    let disconnect: (() => void) | null = null;
    void connectNativeQueryMenu((command, presentingWindow) => {
      if (presentingWindow === null) deliverQueryMenuCommand(command);
      else if (editorWindows.activate(presentingWindow)) editorWindows.queryMenuCommand(presentingWindow, command);
    }, undefined, nativeWindowLabel() ?? undefined).then((registeredDisconnect) => {
      if (disposed) registeredDisconnect();
      else disconnect = registeredDisconnect;
    }).catch((error) => {
      if (!disposed) dispatch({ type: "workspace/set-error", error: errorMessage(error) });
    });
    return () => {
      disposed = true;
      disconnect?.();
    };
  }, [editorWindows]);
  // The Query menu greys what the focused window's active Tab does not offer
  // (D2); the client sends a report only when it changes. The Browser Mock has
  // no native menu to report to.
  const queryMenu = useMemo(
    () => browser ? NO_QUERY_MENU_ENTRIES
      : queryMenuEnabled(workspaceQueryCommandSubject(workspace), formatCapabilities),
    [formatCapabilities, workspace],
  );
  useEffect(() => {
    if (!browser) nativeQueryMenuState.update(queryMenu);
  }, [queryMenu]);

  const navigate = useCallback((tabId: string, route: InspectionRoute) => {
    io.navigate(tabId, route);
  }, [io]);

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

  const presentQuery = useCallback((tabId: string, documentId?: string) => {
    void presentQueryTab(tabId, documentId, {
      read: () => workspaceRef.current,
      focusWindow: (windowId, current) => editorWindows.focusWindow(windowId, current),
      focusSqlEditor: (windowId, target) => {
        if (windowId === null) focusSqlEditor(target);
        else editorWindows.focusSqlEditor(windowId, target);
      },
      failed: () => reportWindowError.current(),
    });
  }, [editorWindows, workspaceRef]);

  // One Tab's actions over its Session's Inspection Document. Every plugin's
  // Tab gets the same actions: the Workbench knows Sessions, Tabs, Runs,
  // Documents and Arrow tables, and no format's own vocabulary.
  const makeSessionActions = useCallback((
    sessionId: string,
    tabId: string,
  ): SessionActions => ({
    updateQueryDraft(sql) {
      dispatch({ type: "session/set-query-draft", sessionId, sql });
    },
    runQuery(sql) {
      return runQuery(sessionId, tabId, sql);
    },
    cancelQuery() {
      return cancelSessionQuery(workspaceRef, dispatch, sessionId, tabId);
    },
    setRuntimeMetrics(runtimeMetrics) {
      dispatch({ type: "session/set-runtime-metrics", sessionId, runtimeMetrics });
    },
    editSql() {
      if (!dispatch({ type: "session/editor-requested", sourceTabId: tabId })) {
        // Already on the editor page: Edit SQL still puts the cursor there.
      }
      const editor = editorSessionFor(workspaceRef.current, sessionId);
      if (editor) presentQuery(editor, editor);
    },
    useRunSql(runId, options) {
      const session = workspaceRef.current.sessions[sessionId];
      const record = session?.currentRun?.runId === runId ? session.currentRun
        : session?.runs.find((run) => run.runId === runId);
      if (!record) return;
      const target = editorSessionFor(workspaceRef.current, sessionId);
      const previous = target ? workspaceRef.current.sessions[target]?.queryDraft : undefined;
      if (target && previous !== undefined) notePriorSqlDraft(target, previous);
      dispatch({
        type: "session/editor-requested", sourceTabId: tabId, sql: record.input.sql,
        ...(options?.collectMetrics ? { collectMetrics: true } : {}),
      });
      const editor = editorSessionFor(workspaceRef.current, sessionId);
      if (editor) presentQuery(editor, editor);
    },
    goToRun(runId) {
      const state = workspaceRef.current;
      const runTabId = state.sessions[sessionId]?.runs.find((run) => run.runId === runId)?.tabId;
      const paneId = runTabId ? findTabPaneId(state, runTabId) : null;
      if (runTabId && paneId && dispatch({ type: "tab/activate", paneId, tabId: runTabId })) presentQuery(runTabId);
    },
    loadDocumentPage(pageId, paging) {
      return io.loadDocumentPage(sessionId, pageId, paging);
    },
    readPageDetail(pageId) {
      return io.readPageDetail(sessionId, pageId);
    },
    openDocumentLink(fromPageId, target, label) {
      io.openDocumentLink(sessionId, tabId, fromPageId, target, label);
    },
    loadDocumentRows(pageId, blockIndex, offset) {
      return io.loadDocumentRows(sessionId, tabId, pageId, blockIndex, offset);
    },
    readPreview(pageId, source, offset) {
      return io.readPreview(sessionId, tabId, pageId, source, offset);
    },
    ensurePreview() {
      return io.ensurePreview(sessionId, tabId);
    },
    loadOutlineChildren(nodeId) {
      return io.loadOutlineChildren(sessionId, nodeId);
    },
    projectDocument(operation) {
      return io.projectDocument(sessionId, operation);
    },
    readDocumentRows(operation, offset, limit) {
      return io.readDocumentRows(sessionId, tabId, operation, offset, limit);
    },
    readDocumentBytes(view, window) {
      return io.readDocumentBytes(sessionId, tabId, view, window);
    },
  }), [dispatch, io, presentQuery, runQuery, workspaceRef]);

  const projectPaneBindings = useMemo(
    () => createWorkspacePaneBindingsProjector(makeSessionActions),
    [makeSessionActions],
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
    openMountedWorkspaceRoot,
    activateBrowserSelection,
    removeWorkspaceRoot,
    cancelOpenAttempt: cancelCurrentOpenAttempt,
    retryFailedOpen,
    activatePane(paneId) {
      dispatch({ type: "pane/activate", paneId });
    },
    activateTab(paneId, tabId) {
      dispatch({ type: "tab/activate", paneId, tabId });
    },
    closeTab,
    closeRunningRunTab,
    closeRunTabs,
    setRunTabPinned(tabId, pinned) {
      dispatch({ type: "tab/set-run-pinned", tabId, pinned });
    },
    setRunProfileDisclosure(tabId, disclosure) {
      dispatch({ type: "run/profile-disclosure", tabId, disclosure });
    },
    useRunSql(tabId) {
      const tab = getTabState(workspaceRef.current, tabId);
      if (tab?.kind === "run") makeSessionActions(tab.sessionId, tabId).useRunSql?.(tab.execution.runId);
    },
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
    selectRunView(tabId, view) {
      dispatch({ type: "run/view-selected", tabId, view });
      // Shown now, or already: a Run Tab with evidence standing at that view.
      const tab = workspaceRef.current.tabs[tabId];
      return tab?.kind === "run" && runViewsSelectable(tab.run, tab.evidence) && tab.route.view === view;
    },
    setSplitRatio(splitId, ratio) {
      dispatch({ type: "layout/set-split-ratio", splitId, ratio });
    },
  }), [
    editorWindows,
    nativeTabDrag,
    activateBrowserSelection,
    cancelCurrentOpenAttempt,
    closeTab,
    closeRunningRunTab,
    closeRunTabs,
    makeSessionActions,
    navigate,
    openFormat,
    openFile,
    openGeneratedTarget,
    openLatestRevision,
    openMountedWorkspaceRoot,
    pickWorkspaceRoot,
    removeWorkspaceRoot,
    reopenLostSession,
    showGenerationTab,
  ]);

  const workbenchProps = useMemo<WorkbenchProps>(() => ({
    browserPreview: browser,
    navigation: navigationForWindow(null),
    scrollMemory,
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
    navigationForWindow,
    scrollMemory,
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
        navigation: navigationForWindow(id),
        workspaceRoot: null,
        panes: held.project(view),
        layout: view.layout,
        activePaneId: view.activePaneId,
        workspaceActions: held.actions,
      };
    });
  }, [editorWindows, makeSessionActions, navigationForWindow, workbenchProps, workspace, workspaceActions]);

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
