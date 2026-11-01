import { PerformanceProfiler } from "../../performance/PerformanceProfiler";
import { measureUiAction, uiActionPerformance } from "../../performance/uiActionPerformance";
import { NavigationControls } from "./NavigationControls";
import { useNavigationScroll } from "./useNavigationScroll";
import { navigationScrollKey } from "../../workbench/navigationScroll";
import type { WorkbenchNavigation } from "../../types";
import { FormatProviderScope } from "../../formats/frontend/context";
import {
  createContext,
  memo,
  useCallback,
  useContext,
  useEffect,
  useLayoutEffect,
  useMemo,
  useReducer,
  useRef,
  useState,
  type CSSProperties,
  type ReactNode,
} from "react";
import { useI18n } from "../../i18n";
import { nativeWindowLabel } from "../../api";
import type {
  InspectionRoute,
  PaneId,
  WorkbenchProps,
  WorkspacePaneBinding,
  WorkspaceSplitDirection,
  WorkspaceSplitNode,
} from "../../types";
import { workbenchTabTitle } from "./workbenchTabPresentation";
import {
  createWorkbenchLayout,
  maskWorkbenchLayout,
  projectWorkbenchLayout,
  minimumWorkbenchViewport,
  restoreWorkbenchLayout,
  transitionMaskedWorkbenchLayout,
  WORKBENCH_VIEW_IDS,
  WORKBENCH_WELCOME_MASK,
  type MaskedWorkbenchLayout,
  type WorkbenchLayoutProjection,
  type WorkbenchLayoutState,
  type WorkbenchLayoutTransition,
  type WorkbenchRegionId,
  type WorkbenchViewId,
} from "../../workbenchLayout";
import {
  rememberWorkbenchLayout,
  rememberedWorkbenchLayout,
} from "../../workbenchState";
import {
  DocumentTabDropTarget,
  openDroppedWorkspaceEntry,
  type WorkspaceEntryDragPayload,
} from "./DocumentTabSplitDrag";
import {
  WorkspacePaneDropSurface,
  WorkspacePaneSplitDrop,
  WorkspaceTabDnd,
  useWorkspaceDrag,
} from "./WorkspaceTabDnd";
import {
  WorkspaceExplorer,
  useWorkspaceExplorerPresentation,
} from "../explorer/WorkspaceExplorer";
import { AppChrome } from "./AppChrome";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";
import { RunToolDockScope, RunToolTarget, type RunToolViewId } from "./RunToolDock";
import { AppearanceMenu } from "../overlays/AppearanceMenu";
import { SettingsWindow } from "../settings/SettingsWindow";
import { isSettingsShortcut } from "../settings/settingsShortcut";
import { connectNativeSettingsMenu } from "../../nativeSettingsMenu";
import {
  WorkbenchPaneProjectionProvider,
  WorkbenchProjectionProvider,
  useOpenReadersBusy,
  useWorkbenchActions,
  useWorkbenchLayout,
  useWorkbenchPane,
  WorkbenchToolRevealScope,
  type WorkbenchScrollMemory,
} from "./WorkbenchProjectionContext";
import { useQueryCommandInput } from "./queryCommandInput";
import {
  inspectionPanelId,
  inspectionTabId,
  PaneNavigation,
} from "./PaneNavigation";
import { SessionRoute } from "./SessionRoute";
import { sessionPresentationResetKey, WorkbenchSurfaceBoundary } from "./WorkbenchSurfaceBoundary";
import { ErrorBanner } from "./ErrorBanner";
import { WorkspaceDivider } from "./WorkspaceDivider";
import { ActivityBar } from "./ActivityBar";
import type { WorkbenchActivity } from "./ActivityBar";
import { ConnectionsSidebar } from "../connections/ConnectionsSidebar";
import { GeneratorSidebar } from "../generator/GeneratorSidebar";
import { BUILD_GENERATOR } from "../../buildSelection";
import { GenerationPluginPage } from "./GenerationPluginPage";
import { GeneratorControllerProvider, useGeneratorController } from "../generator/generatorContext";
import { generationIsActive } from "../../generator/generationModel";
import {
  windowCapabilities,
  type WorkbenchWindowCapabilities,
} from "./workbenchWindowRole";
import { StatusBar } from "./StatusBar";
import { CommandCenter } from "./CommandCenter";
import { SharedTabOutline } from "./SharedTabOutline";
import { PropertiesToolView } from "./PropertiesToolView";
import { PreviewToolView } from "./PreviewToolView";
import { PhysicalEntriesToolView } from "./PhysicalEntriesToolView";
import { SelectedBytesToolView } from "./SelectedBytesToolView";
import { projectActiveTabTools } from "./activeTabTools";
import {
  FileDataToolPresentationProvider,
} from "./FileDataToolPresentation";
import { WorkbenchDockHost } from "./WorkbenchDockHost";
import { ContextMenuProvider } from "../overlays/ContextMenu";
import { WorkerAvailabilityPanelProvider } from "./workerAvailabilityPanel";
import { useNoTextSelectionGuard } from "../../shared/textSelection";
import { useObservedSize } from "../../shared/useObservedSize";
import { useFormatCapabilities } from "../../formats/frontend";
import { WorkbenchLoadingState } from "./WorkbenchLoadingState";
import { OpenPluginProgress } from "./OpenPluginProgress";
import { WorkspaceWelcome } from "./WorkspaceWelcome";
import { WorkbenchLayoutControls } from "./WorkbenchLayoutControls";
import { cx } from "../../shared/classNames";

const DEFAULT_WORKBENCH_VIEWPORT = { width: 1440, height: 920 };
interface WorkspaceEntryDragProjection {
  entry: WorkspaceEntryDragPayload | null;
  dropTarget: string | null;
  start(payload: WorkspaceEntryDragPayload): void;
  finish(): void;
  setDropTarget(target: string | null): void;
}

const WorkspaceEntryDragContext = createContext<
  WorkspaceEntryDragProjection | null
>(null);
const OpenConnectionQuickPickContext = createContext<(() => void) | null>(null);

function useWorkspaceEntryDrag(): WorkspaceEntryDragProjection {
  const value = useContext(WorkspaceEntryDragContext);
  if (!value) throw new Error("Workspace entry drag projection is unavailable");
  return value;
}

function useOpenConnectionQuickPick(): () => void {
  const value = useContext(OpenConnectionQuickPickContext);
  if (!value) throw new Error("Connection Quick Pick is unavailable");
  return value;
}

const NavigationPresentationContext = createContext<WorkbenchNavigation | null>(null);
const EMPTY_SCROLL_MEMORY: WorkbenchScrollMemory = { read: () => 0, write() {} };

export function InspectorWorkbench(props: Parameters<typeof InspectorWorkbenchContent>[0]) {
  return <PerformanceProfiler region="Workbench"><InspectorWorkbenchContent {...props} /></PerformanceProfiler>;
}

function InspectorWorkbenchContent({
  navigation,
  scrollMemory = EMPTY_SCROLL_MEMORY,
  auxiliaryWindow = false,
  generatorController,
  workspaceRoot,
  panes,
  layout,
  activePaneId,
  rootSelectionInFlight,
  runningSessionIds,
  error,
  errorCategory,
  browserPreview = false,
  workspaceActions,
}: WorkbenchProps) {
  useNoTextSelectionGuard();
  // The one place the public `auxiliaryWindow` input becomes a described role;
  // everything below reads the capabilities rather than the flag.
  const capabilities = useMemo(
    () => windowCapabilities(auxiliaryWindow ? "editor" : "workspace"),
    [auxiliaryWindow],
  );

  return (
    <NavigationPresentationContext.Provider value={navigation ?? null}>
    <WorkbenchProjectionProvider
      panes={panes}
      activePaneId={activePaneId}
      rootSelectionInFlight={rootSelectionInFlight}
      runningSessionIds={runningSessionIds}
      scrollMemory={scrollMemory}
      actions={workspaceActions}
    >
      <ContextMenuProvider>
        <WorkerAvailabilityPanelProvider>
        <FileDataToolPresentationProvider>
          <InspectorWorkbenchLayout
            capabilities={capabilities}
            generatorController={generatorController}
            workspaceRoot={workspaceRoot}
            layout={layout}
            error={error}
            errorCategory={errorCategory}
            browserPreview={browserPreview}
          />
        </FileDataToolPresentationProvider>
        </WorkerAvailabilityPanelProvider>
      </ContextMenuProvider>
    </WorkbenchProjectionProvider>
    </NavigationPresentationContext.Provider>
  );
}

function InspectorWorkbenchLayout({
  capabilities,
  generatorController: generator,
  workspaceRoot,
  layout,
  error,
  errorCategory,
  browserPreview,
}: Pick<
  WorkbenchProps,
  "workspaceRoot" | "layout" | "error" | "browserPreview" | "generatorController"
> & Pick<WorkbenchProps, "errorCategory"> & {
  capabilities: WorkbenchWindowCapabilities;
}) {
  useLayoutEffect(() => uiActionPerformance.committed());
  const { t } = useI18n();
  const formatCapabilities = useFormatCapabilities();
  const {
    paneMap,
    paneCount,
    activePaneId,
    rootSelectionInFlight,
    runningSessionIds,
  } = useWorkbenchLayout();
  const workspaceActions = useWorkbenchActions();
  const navigation = useContext(NavigationPresentationContext);
  // ADR-0121: the Workspace owner runs the one generation controller and every
  // window it presents follows it, so no window has to ask whether it may.
  const generationSnapshot = generator.snapshot;
  const generating = generationSnapshot !== null && generationIsActive(generationSnapshot.phase);
  const [draggingWorkspaceEntry, setDraggingWorkspaceEntry] = useState<
    WorkspaceEntryDragPayload | null
  >(null);
  const [dropTarget, setDropTarget] = useState<string | null>(null);
  const [activeActivity, setActiveActivity] = useState<WorkbenchActivity>("explorer");
  const [connectionPickerRequest, setConnectionPickerRequest] = useState(0);
  const workbenchRef = useRef<HTMLDivElement>(null);
  const hasTabs = [...paneMap.values()].some((pane) => pane.tabs.length > 0);
  const startsOnWelcome = workspaceRoot === null && !hasTabs;
  const [dock, dispatchDock] = useReducer(
    workbenchDockReducer,
    startsOnWelcome,
    createInitialWorkbenchDock,
  );
  // The first Tab ends the startup Welcome: every Region the reader has not
  // opened meanwhile takes its requested visibility. Adjusted while rendering,
  // so the Tab never draws a frame without its Tools.
  if (hasTabs && dock.mask.length > 0) dispatchDock({ type: "welcome.end" });
  const dockLayout = useMemo(() => maskWorkbenchLayout(dock.state, dock.mask), [dock]);
  // A Workspace window keeps what it requests, never the Welcome's mask; the
  // layout it started from is already what is remembered.
  const startingDockState = useRef(dock.state);
  useEffect(() => {
    if (!capabilities.keepsLayout || dock.state === startingDockState.current) return;
    rememberWorkbenchLayout(dock.state);
  }, [capabilities.keepsLayout, dock.state]);
  const [workbenchViewport, setWorkbenchViewport] = useState(
    DEFAULT_WORKBENCH_VIEWPORT,
  );
  const explorerPresentation = useWorkspaceExplorerPresentation(
    workspaceRoot?.rootId ?? null,
  );
  const activePane = paneMap.get(activePaneId) ?? paneMap.values().next().value
    ?? null;
  const activeSession = activePane?.activeSession ?? null;
  const [runToolPresence, setRunToolPresence] = useState<ReadonlyMap<string, ReadonlySet<RunToolViewId>>>(new Map());
  const setToolPresence = useCallback((view: RunToolViewId, tabId: string, present: boolean) => {
    setRunToolPresence((current) => {
      const own = current.get(tabId) ?? new Set<RunToolViewId>();
      if (own.has(view) === present) return current;
      const next = new Map(current);
      const views = new Set(own);
      if (present) views.add(view); else views.delete(view);
      if (views.size) next.set(tabId, views); else next.delete(tabId);
      return next;
    });
  }, []);
  const [runToolTargets, setRunToolTargets] = useState<Partial<Record<RunToolViewId, HTMLElement>>>({});
  const attachRunTool = useCallback((view: RunToolViewId, target: HTMLDivElement | null) => {
    setRunToolTargets((current) => {
      if (current[view] === (target ?? undefined)) return current;
      const next = { ...current };
      if (target) next[view] = target; else delete next[view];
      return next;
    });
  }, []);
  const activeOpeningTab = activePane?.tabs.find((tab) => tab.tabId === activePane.activeTabId && tab.kind === "opening");
  const activeTabTools = useMemo(
    () => projectActiveTabTools(activeSession, formatCapabilities),
    [activeSession, formatCapabilities],
  );
  const availableToolViews = useMemo(() => activeTabTools.availableViews.filter((view) => (
    view !== "planOperator" || runToolPresence.get(activeSession?.tab.tabId ?? "")?.has("planOperator")
  )), [activeTabTools.availableViews, activeSession?.tab.tabId, runToolPresence]);
  useEffect(() => {
    const element = workbenchRef.current;
    if (!element) return;
    const update = () => {
      const bounds = element.getBoundingClientRect();
      if (bounds.width > 0 && bounds.height > 0) {
        setWorkbenchViewport({ width: bounds.width, height: bounds.height });
      }
    };
    update();
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(update);
    observer.observe(element);
    return () => observer.disconnect();
  }, []);
  // The Views this window has at all, as opposed to the ones the active Tab
  // currently offers. An Editor Window presents someone else's Root, so it
  // never has the Explorer and its Primary Side Bar can never be opened.
  const windowViews = useMemo(
    () => capabilities.explorer
      ? WORKBENCH_VIEW_IDS
      : WORKBENCH_VIEW_IDS.filter((view) => view !== "workspaceExplorer"),
    [capabilities.explorer],
  );
  const dockProjection = useMemo(
    () => projectWorkbenchLayoutOrMinimum(
      dockLayout,
      { ...workbenchViewport, activityBarVisible: capabilities.activityBar },
      availableToolViews,
      windowViews,
    ),
    [
      availableToolViews,
      capabilities.activityBar,
      dockLayout,
      windowViews,
      workbenchViewport,
    ],
  );
  const applyDockTransition = useCallback((transition: WorkbenchLayoutTransition) => {
    dispatchDock({ type: "transition", transition });
  }, []);
  // A page's Properties read shows the Properties Tool through the Dock's own intent.
  const revealTool = useCallback((view: WorkbenchViewId) => {
    applyDockTransition({ type: "view.reveal", view });
    if (capabilities.activityBar && findWorkbenchViewRegion(dockLayout, view) === "primarySidebar") {
      setActiveActivity("explorer");
    }
  }, [applyDockTransition, capabilities.activityBar, dockLayout]);
  const currentRootId = workspaceRoot?.rootId ?? null;
  const previousRootId = useRef(currentRootId);
  useEffect(() => {
    const previous = previousRootId.current;
    previousRootId.current = currentRootId;
    if (currentRootId === null || currentRootId === previous) return;
    applyDockTransition({ type: "view.reveal", view: "workspaceExplorer" });
  }, [applyDockTransition, currentRootId]);
  const activeDockViews = useMemo(
    () => {
      const shown = new Set(visibleWorkbenchViews(dockProjection));
      // Connections and Generator replace the Primary Tool stack.
      if (capabilities.activityBar && activeActivity !== "explorer") {
        for (const view of dockProjection.regions.primarySidebar.views) shown.delete(view.id);
      }
      return shown;
    },
    [dockProjection, capabilities.activityBar, activeActivity],
  );
  const explorerVisible = activeDockViews.has("workspaceExplorer");
  const selectActivity = useCallback((activity: WorkbenchActivity) => {
    setActiveActivity(activity);
    if (activity === "explorer" && !explorerVisible) {
      applyDockTransition({ type: "view.reveal", view: "workspaceExplorer" });
    }
  }, [applyDockTransition, explorerVisible]);
  const openFromConnection = useCallback(() => {
    setConnectionPickerRequest((current) => current + 1);
  }, []);
  // A Storage Browser fact that a locked vault stops shows Connections, where
  // the vault is unlocked; a Window without the Activity Bar has no such view.
  const showConnections = useCallback(() => selectActivity("connections"), [selectActivity]);
  const toggleExplorer = useCallback(() => {
    const regionId = findWorkbenchViewRegion(dockLayout, "workspaceExplorer");
    if (!regionId) return;
    const region = dockLayout.regions[regionId];
    const collapsed = dockLayout.collapsedViews.includes("workspaceExplorer");
    const explorerIsActive = region.activeViewId === "workspaceExplorer";
    if (
      collapsed
      || !dockProjection.regions[regionId].visible
      || (regionId === "bottomPanel" && !explorerIsActive)
    ) {
      applyDockTransition({ type: "view.reveal", view: "workspaceExplorer" });
    } else if (region.views.length === 1 || regionId !== "bottomPanel") {
      // Code-OSS: the active Explorer item closes the Side Bar the Explorer
      // stands in, with the Outline stacked under it, rather than folding the
      // Explorer away inside it.
      applyDockTransition({ type: "region.toggle", region: regionId });
    } else {
      // Among the Panel's tabs only the Explorer itself is hidden.
      applyDockTransition({
        type: "view.toggleCollapsed",
        view: "workspaceExplorer",
      });
    }
  }, [applyDockTransition, dockLayout, dockProjection]);
  const togglePrimarySidebar = useCallback(() => {
    applyDockTransition({ type: "region.toggle", region: "primarySidebar" });
  }, [applyDockTransition]);
  // Every open Tab's source, and separately the active Pane's active Tab — a
  // source can be open without being focused, and the Explorer draws those two
  // facts differently rather than collapsing them into one. Only the active
  // editor is selected, so the selection moves with the Pane the reader is in.
  const openSourcePaths = useMemo(() => {
    const paths = new Set<string>();
    for (const pane of paneMap.values()) {
      for (const tab of pane.tabs) {
        if (tab.kind === "file" || tab.kind === "run") paths.add(tab.sourcePath);
      }
    }
    return paths;
  }, [paneMap]);
  const activeTab = activePane?.tabs.find((tab) => tab.tabId === activePane.activeTabId) ?? null;
  const activeSourcePath = activeTab?.kind === "file" || activeTab?.kind === "run"
    ? activeTab.sourcePath
    : null;
  const activeSourceRevealKey = activePane && activeTab
    ? `${activePane.id}\u0000${activeTab.tabId}`
    : null;
  const explorerActiveSource = useMemo(
    () => activeSourcePath === null || activeSourceRevealKey === null
      ? null
      : { path: activeSourcePath, revealKey: activeSourceRevealKey },
    [activeSourcePath, activeSourceRevealKey],
  );
  const ownedError = error ?? activeSession?.ui.error ?? null;
  const ownedErrorCategory = error
    ? errorCategory
    : activeSession?.ui.errorCategory ?? null;
  const openFile = useCallback(() => {
    void workspaceActions.openFile();
  }, [workspaceActions]);
  const finishWorkspaceEntryDrag = useCallback(() => {
    setDraggingWorkspaceEntry(null);
    setDropTarget(null);
  }, []);
  const dragProjection = useMemo<WorkspaceEntryDragProjection>(() => ({
    entry: draggingWorkspaceEntry,
    dropTarget,
    start: setDraggingWorkspaceEntry,
    finish: finishWorkspaceEntryDrag,
    setDropTarget,
  }), [draggingWorkspaceEntry, dropTarget, finishWorkspaceEntryDrag]);
  // ⌘↩, ⌘., ⌘1–⌘3, ⌘F and / act on this window's active Tab, and the native
  // Query menu reaches the same commands through this window (#658, D3).
  const openReadersBusy = useOpenReadersBusy();
  useQueryCommandInput({
    session: activeSession,
    openReadersBusy,
    formatCapabilities,
    selectRunView: (tabId, view) => {
      const selected = workspaceActions.selectRunView(tabId, view);
      if (selected && view === "results") revealTool("runResults");
      return selected;
    },
  });
  const [settingsOpen, setSettingsOpen] = useState(false);
  useEffect(() => {
    const onKeyDown = (event: globalThis.KeyboardEvent) => {
      if (!isSettingsShortcut(event)) return;
      event.preventDefault();
      setSettingsOpen(true);
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let active = true;
    connectNativeSettingsMenu(() => setSettingsOpen(true), undefined, nativeWindowLabel() ?? undefined)
      .then((dispose) => {
        if (active) unlisten = dispose;
        else dispose();
      })
      .catch(() => undefined);
    return () => {
      active = false;
      unlisten?.();
    };
  }, []);
  // A Tab that lands on a page's Bytes page shows its Selected bytes Tool
  // (ADR-0178): the byte the page selects is read there.
  const bytesPageKey = activeTabTools.activeTabKind === "file" && activeTabTools.selectedBytes !== null
    ? `${activeTabTools.selectedBytes.tabId}\u0000${activeTabTools.selectedBytes.pageId}`
    : null;
  useEffect(() => {
    if (bytesPageKey === null) return;
    applyDockTransition({ type: "view.reveal", view: "selectedBytes" });
  }, [applyDockTransition, bytesPageKey]);
  const activePreview = activeTabTools.activeTabKind === "file"
    ? activeTabTools.preview
    : null;
  // Every read into the Tab's Preview window reveals the Tool.
  const previewRevealKey = activePreview?.slot
      ? `${activePreview.tabId}:${activePreview.slot.rows.requestId}`
      : null;
  const previousPreviewRevealKey = useRef<string | null>(null);
  useEffect(() => {
    if (previewRevealKey === null) return;
    if (previousPreviewRevealKey.current === previewRevealKey) return;
    previousPreviewRevealKey.current = previewRevealKey;
    applyDockTransition({ type: "view.reveal", view: "preview" });
  }, [applyDockTransition, previewRevealKey]);
  // A page that hands blocks to the Physical entries Tool offers it without
  // revealing it: a Page reads its detail as it is shown (ADR-0160), and
  // showing a page is no reader's intent to switch Tools.

  return (
    <GeneratorControllerProvider controller={generator}>
    <div ref={workbenchRef} className="inspector-workbench">
      <AppChrome
        center={(
          <>
          <NavigationControls backLabel={navigation?.backLabel ?? null} forwardLabel={navigation?.forwardLabel ?? null}
            onNavigate={(direction, source) => navigation?.navigate(direction, source)} />
          <CommandCenter
            capabilities={capabilities}
            workspaceRoot={workspaceRoot}
            layout={layout}
            explorerVisible={explorerVisible}
            connectionPickerRequest={connectionPickerRequest}
            onToggleExplorer={toggleExplorer}
          />
          </>
        )}
        actions={(
          <>
            <WorkbenchLayoutControls
              projection={dockProjection}
              onTransition={applyDockTransition}
            />
            <AppearanceMenu onOpenSettings={() => setSettingsOpen(true)} />
          </>
        )}
      />
      {settingsOpen ? (
        <SettingsWindow onClose={() => setSettingsOpen(false)} />
      ) : null}
      <OpenConnectionQuickPickContext.Provider value={openFromConnection}>
        <WorkspaceEntryDragContext.Provider value={dragProjection}>
        <WorkbenchToolRevealScope reveal={revealTool}>
        <RunToolDockScope value={{
          activeTabId: activeSession?.tab.tabId ?? null,
          shown: activeDockViews,
          targets: runToolTargets,
          reveal: revealTool,
          setPresence: setToolPresence,
        }}>
          <WorkbenchDockHost
          state={dockLayout}
          projection={dockProjection}
          onTransition={applyDockTransition}
          role={capabilities.role}
          activity={!capabilities.activityBar ? null : (
            <ActivityBar
              activeActivity={activeActivity}
              explorerVisible={explorerVisible}
              primarySidebarVisible={dockProjection.regions.primarySidebar.requestedVisible}
              onSelectActivity={selectActivity}
              onToggleExplorer={toggleExplorer}
              onTogglePrimarySidebar={togglePrimarySidebar}
              onOpenSettings={() => setSettingsOpen(true)}
            />
          )}
          primaryActivity={!capabilities.activityBar ? undefined : {
            id: activeActivity === "generator" ? "generator" : "connections",
            active: activeActivity !== "explorer",
            label: t(activeActivity === "generator" ? "generator.title" : "connections.ariaLabel"),
            content: (
              <>
                <div className="workbench-primary-activity__content" hidden={activeActivity !== "connections"}>
                  <ConnectionsSidebar
                    canBindRootHere={workspaceRoot === null
                      && [...paneMap.values()].every((pane) => pane.tabs.length === 0)
                      && !rootSelectionInFlight}
                    rootSelectionInFlight={rootSelectionInFlight}
                    onOpenMountedRoot={workspaceActions.openMountedRoot}
                  />
                </div>
                {BUILD_GENERATOR && <div className="workbench-primary-activity__content" hidden={activeActivity !== "generator"}>
                  <GeneratorSidebar
                    controller={generator}
                    root={workspaceRoot}
                    visible={activeActivity === "generator" && !dockProjection.panelMaximized}
                    browserPreview={browserPreview}
                  />
                </div>}
              </>
            ),
          }}
          viewResetKey={(view) => view === "workspaceExplorer"
            ? workspaceRoot?.rootId ?? "no-root"
            : sessionPresentationResetKey(activeSession)}
          renderView={(view) => (
            <FormatProviderScope provider={view === "workspaceExplorer"
              ? null : activeSession?.producer ?? activeSession?.document.overview.worker}>
            {(() => {
            if (view === "workspaceExplorer") {
              return (
                <WorkspaceExplorer
                  contentOnly
                  presentation={explorerPresentation}
                  root={workspaceRoot}
                  activePaneId={activePaneId}
                  // This was hardcoded `false` because an in-flight *source*
                  // Open must not restyle every discovered row as disabled —
                  // admission is the Workspace reducer's, and every accepted
                  // request gets its own Tab (ADR-0117). Source Opens no longer
                  // reach this flag at all; what does is a Root being picked or
                  // mounted, which is the one operation that replaces the tree
                  // these rows come from. Passing the real value is also what
                  // makes this Explorer's Open Folder button agree with the
                  // Shell's own copy of it above.
                  rootSelectionInFlight={rootSelectionInFlight}
                  queryBusy={[...paneMap.values()].some((pane) => (
                    pane.tabs.some((tab) => tab.kind === "opening" && tab.failure === null)
                  ))}
                  openSourcePaths={openSourcePaths}
                  activeSource={explorerActiveSource}
                  onAddRoot={workspaceActions.pickWorkspaceRoot}
                  onLoadEntries={workspaceActions.loadWorkspaceEntries}
                  onActivateEntry={workspaceActions.activateWorkspaceEntry}
                  onOpenStorageSelection={workspaceActions.activateBrowserSelection}
                  onShowConnections={capabilities.activityBar ? showConnections : undefined}
                  onRemoveRoot={workspaceActions.removeWorkspaceRoot}
                  onEntryDragStart={dragProjection.start}
                  onEntryDragEnd={dragProjection.finish}
                  // The welcome pane's second action issues the Explorer
                  // heading's own Connection command, not a second one.
                  onOpenConnection={openFromConnection}
                />
              );
            }
            if (view === "activeTabOutline") {
              return <SharedTabOutline showHeader={false} expanded />;
            }
            if (view === "properties") return <PropertiesToolView />;
            // The Preview Tool reads its page's rows while the reader sees it (ADR-0179).
            if (view === "preview") return <PreviewToolView shown={activeDockViews.has("preview")} />;
            if (view === "physicalEntries") return <PhysicalEntriesToolView />;
            if (view === "selectedBytes") return <SelectedBytesToolView />;
            if (view === "runResults" || view === "planOperator") return <RunToolTarget view={view} attach={attachRunTool} />;
            return assertNeverWorkbenchView(view);
            })()}
            </FormatProviderScope>
          )}
          renderViewActions={(view) => {
            return view === "workspaceExplorer" ? (
              <>
                <button
                  id="workspace-open-connection-button"
                  type="button"
                  aria-label={t("explorer.openFromConnection")}
                  title={t("explorer.openFromConnectionHelp")}
                  disabled={rootSelectionInFlight}
                  onClick={(event) => measureUiAction("open", event.nativeEvent, openFromConnection)}
                >
                  <WorkbenchIcon name="connections" />
                </button>
                <button
                  id="workspace-open-folder-button"
                  type="button"
                  aria-label={t("explorer.openFolder")}
                  title={workspaceRoot
                    ? t("explorer.openAnotherFolderHelp")
                    : t("explorer.openFolder")}
                  disabled={rootSelectionInFlight}
                  onClick={(event) => measureUiAction("open", event.nativeEvent, () => void workspaceActions.pickWorkspaceRoot())}
                >
                  <WorkbenchIcon name="root" />
                </button>
              </>
            ) : null;
          }}
          editor={(
            <WorkspaceTabDnd
              nativeTabDrag={workspaceActions.nativeTabDrag}
              onMoveToNewWindow={workspaceActions.moveTabToNewWindow}
              onNativeDragEnd={workspaceActions.moveTabAtNativePointer}
              onActivate={workspaceActions.activateTab}
              onMove={workspaceActions.moveTab}
              onSplit={workspaceActions.splitTab}
              onMoveGroup={workspaceActions.movePaneGroup}
              onSplitGroup={workspaceActions.splitPaneGroup}
            >
              {() => {
                const canOpenWorkspaceEntryToNewColumn = Boolean(
                  draggingWorkspaceEntry && paneCount === 1,
                );
                return (
                  <div className="workspace-split-host">
                    <SplitNodeView node={layout} />
                    {canOpenWorkspaceEntryToNewColumn && (
                      <div className="new-column-drop-layer" aria-hidden="true">
                        <div className="new-column-drop-layer__existing" />
                        <DocumentTabDropTarget
                          label={t("explorer.openFreshNewColumn")}
                          active={dropTarget === "new-column"}
                          onActiveChange={(active) => (
                            setDropTarget(active ? "new-column" : null)
                          )}
                          draggingEntry={draggingWorkspaceEntry}
                          onDropWorkspaceEntry={(payload) => {
                            void openDroppedWorkspaceEntry(
                              payload,
                              workspaceActions,
                              {
                                mode: "fresh",
                                targetPaneId: activePaneId,
                                openToSide: true,
                              },
                            );
                            finishWorkspaceEntryDrag();
                          }}
                        >
                          <div className="new-column-drop-card">
                            <span aria-hidden="true"><WorkbenchIcon name="split" /></span>
                            <strong>{t("explorer.openFreshNewColumn")}</strong>
                            <small>{t("explorer.openFreshNewColumnHelp")}</small>
                          </div>
                        </DocumentTabDropTarget>
                      </div>
                    )}
                  </div>
                );
              }}
            </WorkspaceTabDnd>
          )}
          />
        </RunToolDockScope>
        </WorkbenchToolRevealScope>
        </WorkspaceEntryDragContext.Provider>
      </OpenConnectionQuickPickContext.Provider>
      <OpenFailureAlert paneMap={paneMap} />
      <ErrorBanner
        error={ownedError}
        category={ownedErrorCategory}
        onDismiss={ownedError
          ? () => workspaceActions.dismissError(
              error ? undefined : activeSession?.tab.sessionId,
            )
          : undefined}
      />
      <StatusBar
        openingTab={activeOpeningTab?.kind === "opening" ? activeOpeningTab : null}
        queryRunning={runningSessionIds.length > 0}
        generating={generating}
        browserPreview={browserPreview ?? false}
      />
    </div>
    </GeneratorControllerProvider>
  );
}

/**
 * The one place a failed Open is announced.
 *
 * ADR-0116 moved a source Open's error off the shell's `role="alert"` banner and
 * onto the Tab that asked for it — but that page renders only while its Tab is
 * the active one, and its own copy invites the reader to switch Tabs while it
 * opens. So the reason has to be announced from the shell even though it is
 * *stated* on the Tab. Kept `visually-hidden` for exactly that reason: the
 * visible account of the failure is the page's, and a banner would be a second
 * one. Panes are scanned in order, so the first failure holds the region until
 * its Tab is closed or retried and the next one takes it.
 */
function OpenFailureAlert({
  paneMap,
}: {
  paneMap: ReadonlyMap<PaneId, WorkspacePaneBinding>;
}) {
  const { t } = useI18n();
  const failed = [...paneMap.values()]
    .flatMap((pane) => pane.tabs)
    .find((tab) => tab.kind === "opening" && tab.failure !== null);
  return (
    <div className="visually-hidden" role="alert">
      {failed?.kind === "opening" && failed.failure !== null
        ? t("workspace.openFailedAnnouncement", {
            name: workbenchTabTitle(failed, t),
            reason: failed.failure,
          })
        : ""}
    </div>
  );
}

function assertNeverWorkbenchView(view: never): never {
  throw new Error(`Unhandled Workbench Tool View: ${view}`);
}

function SplitNodeView({ node }: { node: WorkspaceSplitNode }) {
  if (node.kind === "pane") {
    return (
      <WorkbenchPaneProjectionProvider paneId={node.paneId}>
        <WorkspacePane />
      </WorkbenchPaneProjectionProvider>
    );
  }
  return <WorkspaceSplit node={node} />;
}

function WorkspaceSplit({ node }: { node: WorkspaceSplitNode }) {
  if (node.kind !== "split") return null;
  const workspaceActions = useWorkbenchActions();
  const containerRef = useRef<HTMLDivElement>(null);
  // Measured here, where the container's ref is attached before the effect
  // runs; the divider's own effects would run before it.
  const size = useObservedSize(containerRef);
  return (
    <div
      ref={containerRef}
      className={`workspace-split is-${node.orientation}`}
      style={{ "--split-first": `${node.ratio}fr`, "--split-second": `${100 - node.ratio}fr` } as CSSProperties}
    >
      <SplitNodeView node={node.first} />
      <WorkspaceDivider
        node={node}
        containerRef={containerRef}
        extent={node.orientation === "vertical" ? size.width : size.height}
        onChange={(ratio) => workspaceActions.setSplitRatio(node.id, ratio)}
      />
      <SplitNodeView node={node.second} />
    </div>
  );
}

const WorkspacePane = memo(function WorkspacePane() {
  const { t } = useI18n();
  const {
    pane,
    paneIndex,
    active,
    rootSelectionInFlight,
  } = useWorkbenchPane();
  const workspaceActions = useWorkbenchActions();
  const openFromConnection = useOpenConnectionQuickPick();
  const workspaceEntryDrag = useWorkspaceEntryDrag();
  const drag = useWorkspaceDrag();
  const generator = useGeneratorController();
  const session = pane.activeSession;
  const generation = pane.activeGeneration;
  const openingTab = pane.tabs.find((tab) => tab.tabId === pane.activeTabId && tab.kind === "opening");
  const navigation = useContext(NavigationPresentationContext);
  const focusedIntent = useRef<number | null>(null);
  useLayoutEffect(() => {
    const request = navigation?.focus;
    if (!request || request.tabId !== pane.activeTabId || focusedIntent.current === request.intent
      || navigation.currentIntent() !== request.intent) return;
    const panel = document.getElementById(inspectionPanelId(request.tabId));
    if (!panel) return;
    focusedIntent.current = request.intent;
    panel.focus({ preventScroll: true });
  }, [navigation, pane.activeTabId]);
  const targetKey = `pane:${pane.id}`;
  // A Tab may split away from its own Pane once that Pane holds more than one;
  // a whole group can only split against a *different* Pane, since splitting a
  // group off itself would rebuild the same Pane.
  const canSplitDrag = drag !== null && (
    drag.kind === "group"
      ? drag.paneId !== pane.id
      : drag.paneId !== pane.id || pane.tabs.length > 1
  );
  const navigateFromNavigation = useCallback((route: InspectionRoute) => {
    if (!session) return;
    workspaceActions.navigate(session.tab.tabId, route);
  }, [session, workspaceActions]);

  return (
    <WorkspacePaneDropSurface paneId={pane.id} index={pane.tabs.length}>
      {({ ref, dropTarget: tabDropTarget }) => (
        <section
          ref={ref}
          className={cx(
            "workspace-column",
            session
              ? inspectionLevelClass(session.route)
              : generation ? "is-level-generation" : openingTab ? "is-level-file" : "is-welcome",
            active && "is-active",
            tabDropTarget && "is-tab-drop-target",
          )}
          role="region"
          aria-label={t("workspace.columnAria", { column: paneIndex + 1 })}
          data-pane-id={pane.id}
          data-workspace-pane-drop={pane.id}
          data-workspace-pane-index={pane.tabs.length}
          onMouseDown={(event) => {
            if (event.button === 0 && !event.ctrlKey && !event.defaultPrevented) {
              workspaceActions.activatePane(pane.id);
            }
          }}
          onFocusCapture={() => workspaceActions.activatePane(pane.id)}
        >
          {canSplitDrag && (
            <div
              className={cx(
                "workspace-pane-split-drop-layer",
                (drag?.kind === "group") && "is-group-drag",
              )}
              aria-hidden="true"
            >
              {SPLIT_DIRECTIONS.map((direction) => (
                <WorkspacePaneSplitDrop
                  key={direction}
                  paneId={pane.id}
                  direction={direction}
                >
                  {(splitDropTarget, splitRef) => (
                    <div
                      ref={splitRef}
                      className={cx(
                        "workspace-pane-split-drop",
                        `is-${direction}`,
                        splitDropTarget && "is-active",
                      )}
                      data-workspace-split-drop
                      data-workspace-split-pane={pane.id}
                      data-workspace-split-direction={direction}
                    />
                  )}
                </WorkspacePaneSplitDrop>
              ))}
            </div>
          )}
          {pane.tabs.length > 0 && <DocumentTabDropTarget
            label={t("workspace.dropTabInColumn", { column: paneIndex + 1 })}
            active={workspaceEntryDrag.dropTarget === targetKey}
            onActiveChange={(next) => (
              workspaceEntryDrag.setDropTarget(next ? targetKey : null)
            )}
            draggingEntry={workspaceEntryDrag.entry}
            onDropWorkspaceEntry={(payload) => {
              workspaceEntryDrag.finish();
              void openDroppedWorkspaceEntry(
                payload,
                workspaceActions,
                { mode: "fresh", targetPaneId: pane.id },
              );
            }}
          >
            <PaneNavigation
              onNavigate={navigateFromNavigation}
            />
          </DocumentTabDropTarget>}
          {workspaceEntryDrag.entry && (
        <div className="workspace-entry-pane-drop-layer" aria-hidden="true">
          <DocumentTabDropTarget
            label={t("explorer.dropInColumn", { column: paneIndex + 1 })}
            active={workspaceEntryDrag.dropTarget === targetKey}
            onActiveChange={(next) => (
              workspaceEntryDrag.setDropTarget(next ? targetKey : null)
            )}
            draggingEntry={workspaceEntryDrag.entry}
            onDropWorkspaceEntry={(payload) => {
              workspaceEntryDrag.finish();
              void openDroppedWorkspaceEntry(
                payload,
                workspaceActions,
                { mode: "fresh", targetPaneId: pane.id },
              );
            }}
          >
            <div className="workspace-entry-pane-drop-card">
              <span aria-hidden="true"><WorkbenchIcon name="dataFile" /></span>
              <strong>{t("explorer.dropHere")}</strong>
              <small>{t("explorer.dropHereHelp")}</small>
            </div>
          </DocumentTabDropTarget>
        </div>
      )}
          {openingTab?.kind === "opening" ? (
        <div
          className="inspection-session-surface is-level-file"
          id={inspectionPanelId(openingTab.tabId)}
          role="tabpanel"
          tabIndex={-1}
          aria-labelledby={inspectionTabId(openingTab.tabId)}
          aria-busy={openingTab.failure === null}
        >
          <OpenPluginProgress
            tab={openingTab}
            onCancel={() => void workspaceActions.cancelOpenAttempt(openingTab.openRequestId)}
            onClose={() => void workspaceActions.closeTab(openingTab.tabId)}
            onRetry={() => void workspaceActions.retryFailedOpen(openingTab.tabId)}
          />
        </div>
      ) : rootSelectionInFlight && active && !session && !generation ? (
        <WorkbenchLoadingState
          className="is-opening-local"
          title={t("workspace.openingTitle")}
          message={t("workspace.openingMessage")}
        />
      ) : session ? (
        <div
          className={`inspection-session-surface ${inspectionLevelClass(session.route)}`}
          id={inspectionPanelId(session.tab.tabId)}
          role="tabpanel"
          tabIndex={-1}
          aria-labelledby={inspectionTabId(session.tab.tabId)}
        >
          <div className="inspection-session-workarea">
            <SessionRoute session={session} />
          </div>
        </div>
      ) : BUILD_GENERATOR && generation ? (
        <div
          className="inspection-session-surface is-level-generation"
          id={inspectionPanelId(generation.tabId)}
          role="tabpanel"
          tabIndex={-1}
          aria-labelledby={inspectionTabId(generation.tabId)}
        >
          <div className="inspection-session-workarea">
            <GenerationScrollPage tab={generation}>
                <WorkbenchSurfaceBoundary surface="generation" resetKey={generation.tabId}>
                  <GenerationPluginPage
                    tab={generation}
                    controller={generator}
                    rootSelectionInFlight={rootSelectionInFlight}
                  />
                </WorkbenchSurfaceBoundary>
            </GenerationScrollPage>
          </div>
        </div>
      ) : (
        <WorkspaceWelcome
          busy={rootSelectionInFlight}
          onOpenFormat={(formatId) => void workspaceActions.openFormat(formatId)}
          onOpenWorkspaceRoot={() => void workspaceActions.pickWorkspaceRoot()}
          onOpenConnection={openFromConnection}
        />
          )}
        </section>
      )}
    </WorkspacePaneDropSurface>
  );
});

const SPLIT_DIRECTIONS: readonly WorkspaceSplitDirection[] = [
  "left",
  "right",
  "up",
  "down",
];

type WorkbenchDockAction =
  | { readonly type: "transition"; readonly transition: WorkbenchLayoutTransition }
  | { readonly type: "welcome.end" };

function workbenchDockReducer(
  dock: MaskedWorkbenchLayout,
  action: WorkbenchDockAction,
): MaskedWorkbenchLayout {
  if (action.type === "welcome.end") {
    return dock.mask.length === 0 ? dock : { state: dock.state, mask: [] };
  }
  return transitionMaskedWorkbenchLayout(dock, action.transition);
}

/**
 * The remembered layout (ADR-0173), else the default. An empty startup
 * Workbench draws the Welcome over it with every Region closed.
 */
function createInitialWorkbenchDock(startsOnWelcome: boolean): MaskedWorkbenchLayout {
  return {
    state: restoreWorkbenchLayout(rememberedWorkbenchLayout()) ?? createWorkbenchLayout(),
    mask: startsOnWelcome ? WORKBENCH_WELCOME_MASK : [],
  };
}

function projectWorkbenchLayoutOrMinimum(
  state: WorkbenchLayoutState,
  viewport: { width: number; height: number; activityBarVisible?: boolean },
  availableViews: readonly WorkbenchViewId[],
  windowViews: readonly WorkbenchViewId[],
): WorkbenchLayoutProjection {
  const projected = projectWorkbenchLayout(state, viewport, availableViews, windowViews);
  if (projected.ok) return projected.projection;
  // A native tear-off briefly measures only its Tab band. The Dock owns the
  // current chrome/minimum arithmetic; a second copy here can become invalid
  // after a Shell change and turn that transient measurement into a root crash.
  const minimumViewport = minimumWorkbenchViewport(viewport.activityBarVisible);
  const boundedViewport = {
    activityBarVisible: viewport.activityBarVisible,
    width: Math.max(minimumViewport.width, viewport.width),
    height: Math.max(minimumViewport.height, viewport.height),
  };
  const bounded = projectWorkbenchLayout(state, boundedViewport, availableViews, windowViews);
  if (bounded.ok) return bounded.projection;
  const fallback = projectWorkbenchLayout(
    createWorkbenchLayout(),
    { ...minimumViewport, activityBarVisible: viewport.activityBarVisible },
    availableViews,
    windowViews,
  );
  if (fallback.ok) return fallback.projection;
  throw new Error("The default Workbench Layout could not be projected");
}

function findWorkbenchViewRegion(
  state: WorkbenchLayoutState,
  view: WorkbenchViewId,
): WorkbenchRegionId | null {
  const regions: readonly WorkbenchRegionId[] = [
    "primarySidebar",
    "secondarySidebar",
    "bottomPanel",
  ];
  return regions.find((region) => state.regions[region].views.includes(view))
    ?? null;
}

function visibleWorkbenchViews(
  projection: WorkbenchLayoutProjection,
): ReadonlySet<WorkbenchViewId> {
  const visible = new Set<WorkbenchViewId>();
  const regions: readonly WorkbenchRegionId[] = [
    "primarySidebar",
    "secondarySidebar",
    "bottomPanel",
  ];
  for (const regionId of regions) {
    if (!projection.regions[regionId].visible) continue;
    const region = projection.regions[regionId];
    if (regionId === "bottomPanel") {
      if (region.activeViewId) visible.add(region.activeViewId);
      continue;
    }
    for (const view of region.views) {
      if (!view.collapsed) visible.add(view.id);
    }
  }
  return visible;
}

function inspectionLevelClass(route: InspectionRoute) {
  // Every File Route is a page of one Inspection Document.
  return route.root === "file" ? "is-level-file" : `is-level-${route.root}`;
}

function GenerationScrollPage({ tab, children }: {
  tab: NonNullable<WorkbenchProps["panes"][number]["activeGeneration"]>;
  children: ReactNode;
}) {
  const { scrollMemory } = useWorkbenchPane();
  const ref = useRef<HTMLDivElement | null>(null);
  useNavigationScroll(ref, scrollMemory, navigationScrollKey(tab));
  return <div ref={ref} className="session-page-scroll is-flow"><div className="session-page-content is-flow">{children}</div></div>;
}
