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
import { useI18n } from "../i18n";
import type {
  InspectionRoute,
  WorkbenchProps,
  WorkspaceSplitDirection,
  WorkspaceSplitNode,
} from "../types";
import {
  addressedParquetPage,
} from "../workbench/inspectionRoute";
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
} from "../workbenchLayout";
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
} from "./WorkspaceExplorer";
import {
  AppChrome,
  OpenSourceMenu,
} from "./InspectorViews";
import { WorkbenchIcon } from "./primitives/WorkbenchIcon";
import { AppearanceMenu } from "./AppearanceMenu";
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
} from "./workbench/PaneNavigation";
import { SessionRoute } from "./workbench/SessionRoute";
import { ErrorBanner } from "./workbench/ErrorBanner";
import { WorkspaceDivider } from "./workbench/WorkspaceDivider";
import { ActivityBar } from "./workbench/ActivityBar";
import { StatusBar } from "./workbench/StatusBar";
import { CommandCenter } from "./workbench/CommandCenter";
import { SharedTabOutline } from "./workbench/SharedTabOutline";
import { ActiveEvidenceView } from "./workbench/ActiveEvidenceView";
import { ActiveResultsView } from "./workbench/ActiveResultsView";
import { WorkbenchDockHost } from "./workbench/WorkbenchDockHost";
import { WorkbenchLoadingState } from "./workbench/WorkbenchLoadingState";
import { PlanInspectorProjectionProvider } from "./plan/PlanInspectorProjectionContext";

const DEFAULT_WORKBENCH_VIEWPORT = { width: 1440, height: 920 };
const MINIMUM_WORKBENCH_VIEWPORT = { width: 576, height: 422 };
const WORKBENCH_REGION_CONTROLS = [
  {
    region: "primarySidebar",
    label: "shell.togglePrimarySidebar",
    icon: "primarySidebar",
  },
  {
    region: "secondarySidebar",
    label: "shell.toggleSecondarySidebar",
    icon: "secondarySidebar",
  },
  {
    region: "bottomPanel",
    label: "shell.toggleBottomPanel",
    icon: "bottomPanel",
  },
] as const;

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

function useWorkspaceEntryDrag(): WorkspaceEntryDragProjection {
  const value = useContext(WorkspaceEntryDragContext);
  if (!value) throw new Error("Workspace entry drag projection is unavailable");
  return value;
}

export function InspectorWorkbench({
  workspaceRoot,
  panes,
  layout,
  activePaneId,
  opening,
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
      runningSessionId={runningSessionId}
      scrollMemory={scrollMemory}
      actions={workspaceActions}
    >
      <InspectorWorkbenchLayout
        workspaceRoot={workspaceRoot}
        layout={layout}
        error={error}
        errorCategory={errorCategory}
        browserPreview={browserPreview}
      />
    </WorkbenchProjectionProvider>
  );
}

function InspectorWorkbenchLayout({
  workspaceRoot,
  layout,
  error,
  errorCategory,
  browserPreview,
}: Pick<
  WorkbenchProps,
  "workspaceRoot" | "layout" | "error" | "browserPreview"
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
  const [draggingWorkspaceEntry, setDraggingWorkspaceEntry] = useState<
    WorkspaceEntryDragPayload | null
  >(null);
  const [dropTarget, setDropTarget] = useState<string | null>(null);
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
    () => projectWorkbenchLayoutOrMinimum(dockLayout, workbenchViewport),
    [dockLayout, workbenchViewport],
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
    () => visibleWorkbenchViews(dockLayout, dockProjection),
    [dockLayout, dockProjection],
  );
  const explorerVisible = activeDockViews.has("workspaceExplorer");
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
      for (const tab of pane.tabs) paths.add(tab.sourcePath);
    }
    return paths;
  }, [paneMap]);
  const activeSourcePaths = useMemo(() => {
    const paths = new Set<string>();
    for (const pane of paneMap.values()) {
      const active = pane.tabs.find((tab) => tab.tabId === pane.activeTabId);
      if (active) paths.add(active.sourcePath);
    }
    return paths;
  }, [paneMap]);
  const activePane = paneMap.get(activePaneId) ?? paneMap.values().next().value
    ?? null;
  const activeSession = activePane?.activeSession ?? null;
  const ownedError = error ?? activeSession?.ui.error ?? null;
  const ownedErrorCategory = error
    ? errorCategory
    : activeSession?.ui.errorCategory ?? null;
  const sourceOpenBlocked = opening || runningSessionId !== null;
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
  const activeTab = activeSession?.tab ?? null;
  const otherPaneId = [...paneMap.keys()].find((paneId) => paneId !== activePaneId)
    ?? null;
  const canSplitActiveTab = !opening
    && Boolean(activePane && activeTab && !activeTab.closing && activePane.tabs.length > 1);
  const canMoveToOtherColumn = paneCount > 1
    && !opening
    && Boolean(activeTab && !activeTab.closing && otherPaneId);
  const previousRunningSessionId = useRef(runningSessionId);
  useEffect(() => {
    const previous = previousRunningSessionId.current;
    previousRunningSessionId.current = runningSessionId;
    if (
      previous === null
      || runningSessionId !== null
      || activeSession?.tab.kind !== "run"
      || activeSession.data.query === null
    ) return;
    applyDockTransition({ type: "view.reveal", view: "queryResults" });
  }, [activeSession, applyDockTransition, runningSessionId]);
  const resultsRouteActive = activeSession?.route.root === "run"
    && activeSession.route.page === "results";
  useEffect(() => {
    if (!resultsRouteActive) return;
    applyDockTransition({ type: "view.reveal", view: "queryResults" });
  }, [activeSession?.tab.tabId, applyDockTransition, resultsRouteActive]);
  const completedPreviewKey = activeSession?.tab.kind === "file"
    && activeSession.data.preview
    && !activeSession.data.preview.loading
      ? `${activeSession.tab.tabId}:${activeSession.data.preview.requestId}`
      : null;
  const previousCompletedPreviewKey = useRef<string | null>(null);
  useEffect(() => {
    if (completedPreviewKey === null) return;
    if (previousCompletedPreviewKey.current === completedPreviewKey) return;
    previousCompletedPreviewKey.current = completedPreviewKey;
    applyDockTransition({ type: "view.reveal", view: "queryResults" });
  }, [applyDockTransition, completedPreviewKey]);

  return (
    <PlanInspectorProjectionProvider>
    <div ref={workbenchRef} className="inspector-workbench">
      <AppChrome
        center={(
          <CommandCenter
            workspaceRoot={workspaceRoot}
            layout={layout}
            explorerVisible={explorerVisible}
            sourceOpenBlocked={sourceOpenBlocked}
            onToggleExplorer={toggleExplorer}
          />
        )}
        actions={(
          <>
            {WORKBENCH_REGION_CONTROLS.map(({ region, label, icon }) => (
              <button
                key={region}
                type="button"
                aria-label={t(label)}
                aria-pressed={dockProjection.regions[region].requestedVisible}
                title={t(label)}
                onClick={() => applyDockTransition({ type: "region.toggle", region })}
              >
                <WorkbenchIcon name={icon} />
              </button>
            ))}
            {canSplitActiveTab && activeTab ? (
              <button
                type="button"
                aria-label={t("workspace.splitRight")}
                title={t("workspace.splitRight")}
                onClick={() => workspaceActions.splitTab(
                  activeTab.tabId,
                  activePaneId,
                  "right",
                )}
              >
                <WorkbenchIcon name="split" />
              </button>
            ) : canMoveToOtherColumn && activeTab && otherPaneId ? (
              <button
                type="button"
                aria-label={t("workspace.moveToOtherColumn")}
                title={t("workspace.moveToOtherColumn")}
                onClick={() => workspaceActions.moveTab(activeTab.tabId, otherPaneId)}
              >
                <WorkbenchIcon name="move" />
              </button>
            ) : null}
            <AppearanceMenu />
          </>
        )}
      />
      <WorkspaceEntryDragContext.Provider value={dragProjection}>
        <WorkbenchDockHost
          state={dockLayout}
          projection={dockProjection}
          onTransition={applyDockTransition}
          activity={(
            <ActivityBar
              explorerActive={explorerVisible}
              onToggleExplorer={toggleExplorer}
              openFolderDisabled={sourceOpenBlocked}
              onOpenFolder={() => void workspaceActions.pickWorkspaceRoot()}
            />
          )}
          renderView={(view) => {
            if (view === "workspaceExplorer") {
              return (
                <WorkspaceExplorer
                  contentOnly
                  presentation={explorerPresentation}
                  root={workspaceRoot}
                  activePaneId={activePaneId}
                  opening={sourceOpenBlocked}
                  openSourcePaths={openSourcePaths}
                  activeSourcePaths={activeSourcePaths}
                  onAddRoot={workspaceActions.pickWorkspaceRoot}
                  onLoadEntries={workspaceActions.loadWorkspaceEntries}
                  onActivateEntry={workspaceActions.activateWorkspaceEntry}
                  onRemoveRoot={workspaceActions.removeWorkspaceRoot}
                  onEntryDragStart={dragProjection.start}
                  onEntryDragEnd={dragProjection.finish}
                />
              );
            }
            if (view === "activeTabOutline") {
              return <SharedTabOutline showHeader={false} expanded />;
            }
            if (view === "evidence") return <ActiveEvidenceView />;
            if (view === "queryResults") return <ActiveResultsView />;
            return assertNeverWorkbenchView(view);
          }}
          renderViewActions={(view) => view === "workspaceExplorer" ? (
            <button
              id="workspace-open-folder-button"
              type="button"
              aria-label={t("explorer.openFolder")}
              title={workspaceRoot
                ? t("explorer.replaceFolderHelp")
                : t("explorer.openFolder")}
              disabled={sourceOpenBlocked}
              onClick={() => void workspaceActions.pickWorkspaceRoot()}
            >
              <WorkbenchIcon name="root" />
            </button>
          ) : null}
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
        browserPreview={browserPreview ?? false}
      />
    </div>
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
    runningSessionId,
  } = useWorkbenchPane();
  const workspaceActions = useWorkbenchActions();
  const workspaceEntryDrag = useWorkspaceEntryDrag();
  const drag = useWorkspaceDrag();
  const session = pane.activeSession;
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
          className={`workspace-column ${session ? inspectionLevelClass(session.route) : "is-welcome"} ${active ? "is-active" : ""} ${tabDropTarget ? "is-tab-drop-target" : ""}`}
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
              className={`workspace-pane-split-drop-layer ${
                drag?.kind === "group" ? "is-group-drag" : ""
              }`}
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
                      className={`workspace-pane-split-drop is-${direction} ${
                        splitDropTarget ? "is-active" : ""
                      }`}
                      data-workspace-split-drop
                      data-workspace-split-pane={pane.id}
                      data-workspace-split-direction={direction}
                    />
                  )}
                </WorkspacePaneSplitDrop>
              ))}
            </div>
          )}
          {session && <DocumentTabDropTarget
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
          {opening && active ? (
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
          aria-labelledby={inspectionTabId(session.tab.tabId)}
        >
          <div className="inspection-session-workarea">
            <SessionRoute session={session} />
          </div>
        </div>
      ) : (
        <EmptyColumn
          busy={runningSessionId !== null}
          onOpen={() => void workspaceActions.openFile()}
          onOpenPaimonTable={() => void workspaceActions.openPaimonTable()}
          onOpenWorkspaceRoot={() => void workspaceActions.pickWorkspaceRoot()}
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
): WorkbenchLayoutProjection {
  const projected = projectWorkbenchLayout(state, viewport);
  if (projected.ok) return projected.projection;
  const boundedViewport = {
    width: Math.max(MINIMUM_WORKBENCH_VIEWPORT.width, viewport.width),
    height: Math.max(MINIMUM_WORKBENCH_VIEWPORT.height, viewport.height),
  };
  const bounded = projectWorkbenchLayout(state, boundedViewport);
  if (bounded.ok) return bounded.projection;
  const fallback = projectWorkbenchLayout(
    createWorkbenchLayout(),
    MINIMUM_WORKBENCH_VIEWPORT,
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
  state: WorkbenchLayoutState,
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
    const region = state.regions[regionId];
    if (regionId === "bottomPanel") {
      if (region.activeViewId) visible.add(region.activeViewId);
      continue;
    }
    for (const view of region.views) {
      if (!state.collapsedViews.includes(view)) visible.add(view);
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
  }
}

function EmptyColumn({
  busy,
  onOpen,
  onOpenPaimonTable,
  onOpenWorkspaceRoot,
}: {
  busy: boolean;
  onOpen(): void;
  onOpenPaimonTable(): void;
  onOpenWorkspaceRoot(): void;
}) {
  const { t } = useI18n();
  return (
    <div className="workspace-empty-column">
      <div className="workspace-welcome__hero">
        <span className="workspace-welcome__mark" aria-hidden="true">
          <WorkbenchIcon name="parquet" />
        </span>
        <div>
          <span className="eyebrow">{t("workspace.welcomeKicker")}</span>
          <h1>{t("workspace.welcomeTitle")}</h1>
          <p>{t("workspace.welcomeMessage")}</p>
        </div>
      </div>
      <section className="workspace-welcome__start" aria-label={t("workspace.welcomeStart")}>
        <h2>{t("workspace.welcomeStart")}</h2>
        <div className="workspace-empty-column__actions">
          <article className="workspace-welcome__action-card">
            <span aria-hidden="true"><WorkbenchIcon name="parquet" /></span>
            <div>
              <strong>{t("workspace.welcomeTargetTitle")}</strong>
              <small>{t("workspace.welcomeTargetHelp")}</small>
            </div>
            <OpenSourceMenu
              busy={busy}
              triggerLabel="workspace.openFile"
              onOpen={onOpen}
              onOpenPaimonTable={onOpenPaimonTable}
            />
          </article>
          <article className="workspace-welcome__action-card">
            <span aria-hidden="true"><WorkbenchIcon name="folderOpen" /></span>
            <div>
              <strong>{t("workspace.welcomeFolderTitle")}</strong>
              <small>{t("workspace.welcomeFolderHelp")}</small>
            </div>
            <button
              className="ghost-button workspace-open-folder-button"
              type="button"
              disabled={busy}
              onClick={onOpenWorkspaceRoot}
            >
              <WorkbenchIcon name="folderOpen" /> {t("workspace.openFolder")}
            </button>
          </article>
        </div>
      </section>
      <p className="workspace-welcome__footnote">{t("workspace.welcomeFootnote")}</p>
    </div>
  );
}
