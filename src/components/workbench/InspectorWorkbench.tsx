import {
  createContext,
  memo,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useReducer,
  useRef,
  useState,
  type CSSProperties,
} from "react";
import { useI18n } from "../../i18n";
import type {
  InspectionRoute,
  WorkbenchProps,
  WorkspaceSplitDirection,
  WorkspaceSplitNode,
} from "../../types";
import {
  addressedParquetPage,
} from "../../workbench/inspectionRoute";
import {
  createWorkbenchLayout,
  createWelcomeWorkbenchLayout,
  projectWorkbenchLayout,
  transitionWorkbenchLayout,
  type WorkbenchLayoutProjection,
  type WorkbenchLayoutState,
  type WorkbenchLayoutTransition,
  type WorkbenchRegionId,
  type WorkbenchViewId,
} from "../../workbenchLayout";
import {
  DocumentTabDropTarget,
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
import { AppearanceMenu } from "../overlays/AppearanceMenu";
import { SettingsWindow } from "../settings/SettingsWindow";
import { isSettingsShortcut } from "../settings/settingsShortcut";
import { connectNativeSettingsMenu } from "../../nativeSettingsMenu";
import {
  WorkbenchPaneProjectionProvider,
  WorkbenchProjectionProvider,
  useWorkbenchActions,
  useWorkbenchLayout,
  useWorkbenchPane,
  type WorkbenchScrollMemory,
} from "./WorkbenchProjectionContext";
import {
  inspectionPanelId,
  inspectionTabId,
  PaneNavigation,
} from "./PaneNavigation";
import { SessionRoute } from "./SessionRoute";
import { ErrorBanner } from "./ErrorBanner";
import { WorkspaceDivider } from "./WorkspaceDivider";
import { ActivityBar } from "./ActivityBar";
import type { WorkbenchActivity } from "./ActivityBar";
import { ConnectionsSidebar } from "../connections/ConnectionsSidebar";
import { GeneratorSidebar } from "../generator/GeneratorSidebar";
import { GenerationTabPage } from "../generator/GenerationTabPage";
import { GeneratorControllerProvider, useGeneratorController } from "../generator/generatorContext";
import { useGenerator } from "../../generator/useGenerator";
import { generationIsActive } from "../../generator/generationModel";
import { StatusBar } from "./StatusBar";
import { CommandCenter } from "./CommandCenter";
import { SharedTabOutline } from "./SharedTabOutline";
import { ActiveEvidenceView } from "./ActiveEvidenceView";
import { PreviewToolView } from "./PreviewToolView";
import { PhysicalEntriesToolView } from "./PhysicalEntriesToolView";
import { RunResultToolView } from "./RunResultToolView";
import { projectActiveTabTools } from "./activeTabTools";
import {
  FileDataToolMetadataToggle,
  FileDataToolPresentationProvider,
} from "./FileDataToolPresentation";
import { WorkbenchDockHost } from "./WorkbenchDockHost";
import { WorkbenchLoadingState } from "./WorkbenchLoadingState";
import { OpenAttemptProgress } from "./OpenAttemptProgress";
import { WorkspaceWelcome } from "./WorkspaceWelcome";
import { WorkbenchLayoutControls } from "./WorkbenchLayoutControls";
import { PlanInspectorProjectionProvider } from "../plan/PlanInspectorProjectionContext";
import { cx } from "../../shared/classNames";

const DEFAULT_WORKBENCH_VIEWPORT = { width: 1440, height: 920 };
const MINIMUM_WORKBENCH_VIEWPORT = { width: 576, height: 422 };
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

export function InspectorWorkbench({
  workspaceRoot,
  panes,
  layout,
  activePaneId,
  opening,
  openAttempt,
  runningSessionId,
  error,
  errorCategory,
  browserPreview = false,
  workspaceActions,
}: WorkbenchProps) {
  const scrollPositions = useRef(new Map<string, number>());
  const scrollMemory = useMemo<WorkbenchScrollMemory>(() => ({
    read: (key) => scrollPositions.current.get(key) ?? 0,
    write: (key, value) => scrollPositions.current.set(key, value),
  }), []);

  return (
    <WorkbenchProjectionProvider
      panes={panes}
      activePaneId={activePaneId}
      opening={opening}
      openAttempt={openAttempt}
      runningSessionId={runningSessionId}
      scrollMemory={scrollMemory}
      actions={workspaceActions}
    >
      <FileDataToolPresentationProvider>
        <InspectorWorkbenchLayout
          workspaceRoot={workspaceRoot}
          layout={layout}
          openAttempt={openAttempt}
          error={error}
          errorCategory={errorCategory}
          browserPreview={browserPreview}
        />
      </FileDataToolPresentationProvider>
    </WorkbenchProjectionProvider>
  );
}

function InspectorWorkbenchLayout({
  workspaceRoot,
  layout,
  openAttempt,
  error,
  errorCategory,
  browserPreview,
}: Pick<
  WorkbenchProps,
  "workspaceRoot" | "layout" | "openAttempt" | "error" | "browserPreview"
> & Pick<WorkbenchProps, "errorCategory">) {
  const { t } = useI18n();
  const {
    paneMap,
    paneCount,
    activePaneId,
    opening,
    runningSessionId,
  } = useWorkbenchLayout();
  const workspaceActions = useWorkbenchActions();
  const generator = useGenerator({
    root: workspaceRoot,
    openTarget: workspaceActions.openGeneratedTarget,
    refreshRoot: workspaceActions.loadWorkspaceEntries,
    showJob: workspaceActions.openGenerationTab,
  });
  // Every Tab showing the live job follows it (ADR-0092). The reducer is what
  // decides whether a Tab is still following, so this only forwards.
  const generationSnapshot = generator.snapshot;
  useEffect(() => {
    if (generationSnapshot) workspaceActions.syncGenerationTab(generationSnapshot);
  }, [generationSnapshot, workspaceActions]);
  const generating = generationSnapshot !== null && generationIsActive(generationSnapshot.phase);
  const [draggingWorkspaceEntry, setDraggingWorkspaceEntry] = useState<
    WorkspaceEntryDragPayload | null
  >(null);
  const [dropTarget, setDropTarget] = useState<string | null>(null);
  const [activeActivity, setActiveActivity] = useState<WorkbenchActivity>("explorer");
  const [connectionPickerRequest, setConnectionPickerRequest] = useState(0);
  const workbenchRef = useRef<HTMLDivElement>(null);
  const startsOnWelcome = workspaceRoot === null
    && [...paneMap.values()].every((pane) => pane.tabs.length === 0);
  const [dockLayout, dispatchDockLayout] = useReducer(
    workbenchLayoutReducer,
    startsOnWelcome,
    createInitialWorkbenchLayout,
  );
  const [workbenchViewport, setWorkbenchViewport] = useState(
    DEFAULT_WORKBENCH_VIEWPORT,
  );
  const explorerPresentation = useWorkspaceExplorerPresentation(
    workspaceRoot?.rootId ?? null,
  );
  const activePane = paneMap.get(activePaneId) ?? paneMap.values().next().value
    ?? null;
  const showOpenAttemptBar = Boolean(openAttempt && activePane?.activeSession);
  const activeSession = activePane?.activeSession ?? null;
  const activeTabTools = useMemo(
    () => projectActiveTabTools(activeSession),
    [activeSession],
  );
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
  const dockProjection = useMemo(
    () => projectWorkbenchLayoutOrMinimum(
      dockLayout,
      workbenchViewport,
      activeTabTools.availableViews,
    ),
    [activeTabTools.availableViews, dockLayout, workbenchViewport],
  );
  const applyDockTransition = useCallback((transition: WorkbenchLayoutTransition) => {
    dispatchDockLayout(transition);
  }, []);
  const currentRootId = workspaceRoot?.rootId ?? null;
  const previousRootId = useRef(currentRootId);
  useEffect(() => {
    const previous = previousRootId.current;
    previousRootId.current = currentRootId;
    if (currentRootId === null || currentRootId === previous) return;
    applyDockTransition({ type: "view.reveal", view: "workspaceExplorer" });
  }, [applyDockTransition, currentRootId]);
  const activeDockViews = useMemo(
    () => visibleWorkbenchViews(dockProjection),
    [dockProjection],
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
    } else if (region.views.length === 1) {
      applyDockTransition({ type: "region.toggle", region: regionId });
    } else {
      applyDockTransition({
        type: "view.toggleCollapsed",
        view: "workspaceExplorer",
      });
    }
  }, [applyDockTransition, dockLayout, dockProjection]);
  // Every open Tab's source, and separately the Tab that is active in each
  // Pane — a source can be open without being focused, and the Explorer draws
  // those two facts differently rather than collapsing them into one.
  const openSourcePaths = useMemo(() => {
    const paths = new Set<string>();
    for (const pane of paneMap.values()) {
      for (const tab of pane.tabs) {
        if (tab.kind !== "generation") paths.add(tab.sourcePath);
      }
    }
    return paths;
  }, [paneMap]);
  const activeSourcePaths = useMemo(() => {
    const paths = new Set<string>();
    for (const pane of paneMap.values()) {
      const active = pane.tabs.find((tab) => tab.tabId === pane.activeTabId);
      if (active && active.kind !== "generation") paths.add(active.sourcePath);
    }
    return paths;
  }, [paneMap]);
  const ownedError = error ?? activeSession?.ui.error ?? null;
  const ownedErrorCategory = error
    ? errorCategory
    : activeSession?.ui.errorCategory ?? null;
  // Opening admission is synchronously serialized by the Workspace reducer.
  // Keep already-mounted shell controls visually stable while that request is
  // in flight; an executing query is the state that truly blocks source work.
  const sourceOpenBlocked = runningSessionId !== null;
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
  const activeRunResult = activeTabTools.activeTabKind === "run"
    ? activeTabTools.runResult
    : null;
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
    connectNativeSettingsMenu(() => setSettingsOpen(true))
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
  const previousRunningSessionId = useRef(runningSessionId);
  useEffect(() => {
    const previous = previousRunningSessionId.current;
    previousRunningSessionId.current = runningSessionId;
    if (
      previous === null
      || runningSessionId !== null
      || activeRunResult === null
    ) return;
    applyDockTransition({ type: "view.reveal", view: "runResult" });
  }, [activeRunResult, applyDockTransition, runningSessionId]);
  const resultsRouteActive = activeSession?.route.root === "run"
    && activeSession.route.page === "results";
  useEffect(() => {
    if (!resultsRouteActive) return;
    applyDockTransition({ type: "view.reveal", view: "runResult" });
  }, [activeSession?.tab.tabId, applyDockTransition, resultsRouteActive]);
  const activePreview = activeTabTools.activeTabKind === "file"
    ? activeTabTools.preview
    : null;
  const previewRevealKey = activePreview
      ? `${activePreview.tabId}:${activePreview.preview.requestId}`
      : null;
  const previousPreviewRevealKey = useRef<string | null>(null);
  useEffect(() => {
    if (previewRevealKey === null) return;
    if (previousPreviewRevealKey.current === previewRevealKey) return;
    previousPreviewRevealKey.current = previewRevealKey;
    applyDockTransition({ type: "view.reveal", view: "preview" });
  }, [applyDockTransition, previewRevealKey]);
  const physicalEntries = activeTabTools.activeTabKind === "file"
    ? activeTabTools.physicalEntries
    : null;
  const physicalRevealKey = physicalEntries
    ? `${physicalEntries.tabId}:${physicalEntries.detailState.requestId}`
    : null;
  const previousPhysicalRevealKey = useRef<string | null>(null);
  useEffect(() => {
    if (physicalRevealKey === null) return;
    if (previousPhysicalRevealKey.current === physicalRevealKey) return;
    previousPhysicalRevealKey.current = physicalRevealKey;
    applyDockTransition({ type: "view.reveal", view: "physicalEntries" });
  }, [applyDockTransition, physicalRevealKey]);

  return (
    <PlanInspectorProjectionProvider>
    <GeneratorControllerProvider controller={generator}>
    <div ref={workbenchRef} className="inspector-workbench">
      <AppChrome
        center={(
          <CommandCenter
            workspaceRoot={workspaceRoot}
            layout={layout}
            explorerVisible={explorerVisible}
            sourceOpenBlocked={sourceOpenBlocked}
            connectionPickerRequest={connectionPickerRequest}
            onToggleExplorer={toggleExplorer}
          />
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
          <WorkbenchDockHost
          state={dockLayout}
          projection={dockProjection}
          onTransition={applyDockTransition}
          activity={(
            <ActivityBar
              activeActivity={activeActivity}
              explorerVisible={explorerVisible}
              onSelectActivity={selectActivity}
              onToggleExplorer={toggleExplorer}
              onOpenSettings={() => setSettingsOpen(true)}
            />
          )}
          primaryActivity={{
            id: activeActivity === "generator" ? "generator" : "connections",
            active: activeActivity !== "explorer",
            label: t(activeActivity === "generator" ? "generator.title" : "connections.ariaLabel"),
            content: (
              <>
                <div className="workbench-primary-activity__content" hidden={activeActivity !== "connections"}>
                  <ConnectionsSidebar
                    canBindRootHere={workspaceRoot === null
                      && [...paneMap.values()].every((pane) => pane.tabs.length === 0)
                      && !opening}
                    opening={opening}
                    onOpenMountedRoot={workspaceActions.openMountedRoot}
                  />
                </div>
                <div className="workbench-primary-activity__content" hidden={activeActivity !== "generator"}>
                  <GeneratorSidebar
                    controller={generator}
                    root={workspaceRoot}
                    visible={activeActivity === "generator" && !dockProjection.panelMaximized}
                    browserPreview={browserPreview}
                  />
                </div>
              </>
            ),
          }}
          renderView={(view) => {
            if (view === "workspaceExplorer") {
              return (
                <WorkspaceExplorer
                  contentOnly
                  presentation={explorerPresentation}
                  root={workspaceRoot}
                  activePaneId={activePaneId}
                  // An in-flight source activation must not restyle every
                  // discovered row as disabled. Admission is already owned by
                  // the Workspace reducer; keeping the rows mounted and
                  // enabled avoids a native-button repaint in WKWebView.
                  opening={runningSessionId !== null}
                  openSourcePaths={openSourcePaths}
                  activeSourcePaths={activeSourcePaths}
                  onAddRoot={workspaceActions.pickWorkspaceRoot}
                  onLoadEntries={workspaceActions.loadWorkspaceEntries}
                  onActivateEntry={workspaceActions.activateWorkspaceEntry}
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
            if (view === "evidence") return <ActiveEvidenceView />;
            if (view === "preview") return <PreviewToolView />;
            if (view === "physicalEntries") return <PhysicalEntriesToolView />;
            if (view === "runResult") return <RunResultToolView />;
            return assertNeverWorkbenchView(view);
          }}
          renderViewActions={(view) => {
            return view === "workspaceExplorer" ? (
              <>
                <button
                  id="workspace-open-connection-button"
                  type="button"
                  aria-label={t("explorer.openFromConnection")}
                  title={t("explorer.openFromConnectionHelp")}
                  disabled={sourceOpenBlocked}
                  onClick={openFromConnection}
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
                  disabled={sourceOpenBlocked}
                  onClick={() => void workspaceActions.pickWorkspaceRoot()}
                >
                  <WorkbenchIcon name="root" />
                </button>
              </>
            ) : null;
          }}
          renderPanelLeadingAccessory={(view) => (
            view === "preview" || view === "physicalEntries"
              ? <FileDataToolMetadataToggle view={view} />
              : null
          )}
          renderStackedViewActions={(view) => (
            view === "preview" || view === "physicalEntries"
              ? <FileDataToolMetadataToggle view={view} />
              : null
          )}
          editor={(
            <WorkspaceTabDnd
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
                  <div className={cx("workspace-split-host", showOpenAttemptBar && "has-open-attempt")}>
                    {openAttempt && showOpenAttemptBar ? (
                      <OpenAttemptProgress
                        attempt={openAttempt}
                        variant="bar"
                        onCancel={() => void workspaceActions.cancelOpenAttempt()}
                      />
                    ) : null}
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
                          onDropWorkspaceEntry={(payload) => {
                            void workspaceActions.activateWorkspaceEntry(
                              payload.rootId,
                              payload.entryId,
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
        </WorkspaceEntryDragContext.Provider>
      </OpenConnectionQuickPickContext.Provider>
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
        overview={activeSession?.data.overview ?? null}
        queryRunning={runningSessionId !== null}
        generating={generating}
        browserPreview={browserPreview ?? false}
      />
    </div>
    </GeneratorControllerProvider>
    </PlanInspectorProjectionProvider>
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
  return (
    <div
      ref={containerRef}
      className={`workspace-split is-${node.orientation}`}
      style={{ "--split-first": `${node.ratio}fr`, "--split-second": `${100 - node.ratio}fr` } as CSSProperties}
    >
      <SplitNodeView node={node.first} />
      <WorkspaceDivider
        orientation={node.orientation}
        ratio={node.ratio}
        containerRef={containerRef}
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
    opening,
    openAttempt,
    runningSessionId,
  } = useWorkbenchPane();
  const workspaceActions = useWorkbenchActions();
  const openFromConnection = useOpenConnectionQuickPick();
  const workspaceEntryDrag = useWorkspaceEntryDrag();
  const drag = useWorkspaceDrag();
  const generator = useGeneratorController();
  const session = pane.activeSession;
  const generation = pane.activeGeneration;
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
              : generation ? "is-level-generation" : "is-welcome",
            active && "is-active",
            tabDropTarget && "is-tab-drop-target",
          )}
          role="region"
          aria-label={t("workspace.columnAria", { column: paneIndex + 1 })}
          data-pane-id={pane.id}
          data-workspace-pane-drop={pane.id}
          data-workspace-pane-index={pane.tabs.length}
          onMouseDown={() => workspaceActions.activatePane(pane.id)}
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
          {(session || generation) && <DocumentTabDropTarget
            label={t("workspace.dropTabInColumn", { column: paneIndex + 1 })}
            active={workspaceEntryDrag.dropTarget === targetKey}
            onActiveChange={(next) => (
              workspaceEntryDrag.setDropTarget(next ? targetKey : null)
            )}
            onDropWorkspaceEntry={(payload) => {
              workspaceEntryDrag.finish();
              void workspaceActions.activateWorkspaceEntry(
                payload.rootId,
                payload.entryId,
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
            onDropWorkspaceEntry={(payload) => {
              workspaceEntryDrag.finish();
              void workspaceActions.activateWorkspaceEntry(
                payload.rootId,
                payload.entryId,
                { mode: "fresh", targetPaneId: pane.id },
              );
            }}
          >
            <div className="workspace-entry-pane-drop-card">
              <span aria-hidden="true"><WorkbenchIcon name="parquet" /></span>
              <strong>{t("explorer.dropHere")}</strong>
              <small>{t("explorer.dropHereHelp")}</small>
            </div>
          </DocumentTabDropTarget>
        </div>
      )}
          {opening && active && !session && !generation ? (
        openAttempt ? (
          <OpenAttemptProgress
            attempt={openAttempt}
            variant="card"
            onCancel={() => void workspaceActions.cancelOpenAttempt()}
          />
        ) : (
          <WorkbenchLoadingState
            className="is-opening-local"
            title={t("workspace.openingTitle")}
            message={t("workspace.openingMessage")}
          />
        )
      ) : session ? (
        <div
          className={`inspection-session-surface ${inspectionLevelClass(session.route)}`}
          id={inspectionPanelId(session.tab.tabId)}
          role="tabpanel"
          aria-labelledby={inspectionTabId(session.tab.tabId)}
        >
          <div className="inspection-session-workarea">
            <SessionRoute session={session} />
          </div>
        </div>
      ) : generation ? (
        <div
          className="inspection-session-surface is-level-generation"
          id={inspectionPanelId(generation.tabId)}
          role="tabpanel"
          aria-labelledby={inspectionTabId(generation.tabId)}
        >
          <div className="inspection-session-workarea">
            <div className="session-page-scroll is-flow">
              <div className="session-page-content is-flow">
                <GenerationTabPage
                  tab={generation}
                  controller={generator}
                  opening={opening || runningSessionId !== null}
                />
              </div>
            </div>
          </div>
        </div>
      ) : (
        <WorkspaceWelcome
          busy={runningSessionId !== null}
          onOpenFile={() => void workspaceActions.openFile()}
          onOpenOrc={() => void workspaceActions.openOrc()}
          onOpenAvro={() => void workspaceActions.openAvro()}
          onOpenCsv={() => void workspaceActions.openCsv()}
          onOpenPaimonTable={() => void workspaceActions.openPaimonTable()}
          onOpenIcebergTable={() => void workspaceActions.openIcebergTable()}
          onOpenDeltaTable={() => void workspaceActions.openDeltaTable()}
          onOpenHudiTable={()=>void workspaceActions.openHudiTable()}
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

function workbenchLayoutReducer(
  state: WorkbenchLayoutState,
  transition: WorkbenchLayoutTransition,
): WorkbenchLayoutState {
  const outcome = transitionWorkbenchLayout(state, transition);
  return outcome.ok ? outcome.state : state;
}

function createInitialWorkbenchLayout(
  startsOnWelcome: boolean,
): WorkbenchLayoutState {
  return startsOnWelcome
    ? createWelcomeWorkbenchLayout()
    : createWorkbenchLayout();
}

function projectWorkbenchLayoutOrMinimum(
  state: WorkbenchLayoutState,
  viewport: { width: number; height: number },
  availableViews: readonly WorkbenchViewId[],
): WorkbenchLayoutProjection {
  const projected = projectWorkbenchLayout(state, viewport, availableViews);
  if (projected.ok) return projected.projection;
  const boundedViewport = {
    width: Math.max(MINIMUM_WORKBENCH_VIEWPORT.width, viewport.width),
    height: Math.max(MINIMUM_WORKBENCH_VIEWPORT.height, viewport.height),
  };
  const bounded = projectWorkbenchLayout(state, boundedViewport, availableViews);
  if (bounded.ok) return bounded.projection;
  const fallback = projectWorkbenchLayout(
    createWorkbenchLayout(),
    MINIMUM_WORKBENCH_VIEWPORT,
    availableViews,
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
  if (route.root !== "file") return `is-level-${route.root}`;
  const filePage = addressedParquetPage(route);
  if (!filePage) return "is-level-file";
  switch (filePage.page) {
    case "overview": return "is-level-file";
    case "schema":
    case "schema-field": return "is-level-schema";
    case "row-groups":
    case "row-group": return "is-level-row-group";
    case "column-chunk": return "is-level-column-chunk";
    case "page": return "is-level-page";
    case "page-stored-payload": return "is-level-page-stored-payload";
  }
}
