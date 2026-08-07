import {
  createContext,
  memo,
  useCallback,
  useContext,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
} from "react";
import { useI18n } from "../i18n";
import type {
  InspectionRoute,
  WorkbenchProps,
  WorkspaceSplitNode,
} from "../types";
import {
  addressedParquetPage,
  inspectionRouteKey,
} from "../workbench/inspectionRoute";
import {
  DocumentTabDropTarget,
  type WorkspaceEntryDragPayload,
} from "./DocumentTabSplitDrag";
import {
  NewColumnTabDrop,
  WorkspaceTabDnd,
  WorkspacePaneDropSurface,
} from "./WorkspaceTabDnd";
import { InspectionSessionOutline } from "./InspectionSessionOutline";
import { WorkspaceExplorer } from "./WorkspaceExplorer";
import {
  AppChrome,
} from "./InspectorViews";
import { FolderGlyph } from "./primitives/FolderGlyph";
import {
  parquetPageKindLabel,
} from "./parquet/ParquetDetailInspector";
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
  workbenchTabTitle,
} from "./workbench/PaneNavigation";
import { SessionRoute } from "./workbench/SessionRoute";
import { ErrorBanner } from "./workbench/ErrorBanner";
import { WorkspaceDivider } from "./workbench/WorkspaceDivider";
import { ActivityBar } from "./workbench/ActivityBar";
import { StatusBar } from "./workbench/StatusBar";

/** Explorer sidebar geometry; the Shell owns these bounds explicitly. */
const EXPLORER_MIN_WIDTH = 170;
const EXPLORER_MAX_WIDTH = 560;
const EXPLORER_DEFAULT_WIDTH = 300;
const EXPLORER_KEYBOARD_STEP = 16;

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
  // Sidebar visibility and width are Shell presentation state, not Workspace
  // domain state; the reducer never learns about them.
  const [explorerVisible, setExplorerVisible] = useState(true);
  const [explorerWidth, setExplorerWidth] = useState(EXPLORER_DEFAULT_WIDTH);
  const toggleExplorer = useCallback(
    () => setExplorerVisible((visible) => !visible),
    [],
  );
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

  return (
    <div className="inspector-workbench">
      <AppChrome />
      <WorkspaceEntryDragContext.Provider value={dragProjection}>
        <main
          className={`workspace-shell ${
            explorerVisible ? "" : "is-explorer-hidden"
          }`}
        >
          <ActivityBar
            explorerVisible={explorerVisible}
            onToggleExplorer={toggleExplorer}
            busy={opening}
            disabled={sourceOpenBlocked}
            onOpen={openFile}
            onOpenPaimonTable={() => void workspaceActions.openPaimonTable()}
          />
          {explorerVisible && (
            <div
              className="explorer-host"
              style={{ width: `${explorerWidth}px` }}
            >
              <WorkspaceExplorer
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
              <ExplorerResizeHandle
                width={explorerWidth}
                onResize={setExplorerWidth}
              />
            </div>
          )}
          <WorkspaceTabDnd
            onActivate={workspaceActions.activateTab}
            onMove={workspaceActions.moveTab}
            onMoveToNewColumn={workspaceActions.moveTabToNewColumn}
          >
            {(draggedTab) => {
              const sourcePane = draggedTab
                ? paneMap.get(draggedTab.paneId)
                : null;
              const canMoveToNewColumn = Boolean(
                draggedTab
                && paneCount === 1
                && (sourcePane?.tabs.length ?? 0) > 1,
              );
              const canOpenWorkspaceEntryToNewColumn = Boolean(
                draggingWorkspaceEntry && paneCount === 1,
              );
              return (
                <div className="workspace-split-host">
                  <SplitNodeView node={layout} />
                  {canMoveToNewColumn && (
                    <div className="new-column-drop-layer" aria-hidden="true">
                      <div className="new-column-drop-layer__existing" />
                      <NewColumnTabDrop>
                        {(active, ref) => (
                          <div
                            ref={ref}
                            data-workspace-new-column-drop
                            className={`document-tab-drop-target ${active ? "is-active" : ""}`}
                          >
                            <div className="new-column-drop-card">
                              <span aria-hidden="true">Ⅱ</span>
                              <strong>{t("workspace.moveToNewColumn")}</strong>
                              <small>{t("workspace.moveKeepsRevision")}</small>
                            </div>
                          </div>
                        )}
                      </NewColumnTabDrop>
                    </div>
                  )}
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
                          <span aria-hidden="true">Ⅱ</span>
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
        </main>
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
  );
}

function ExplorerResizeHandle({
  width,
  onResize,
}: {
  width: number;
  onResize(next: number): void;
}) {
  const { t } = useI18n();
  const clamp = (value: number) =>
    Math.min(EXPLORER_MAX_WIDTH, Math.max(EXPLORER_MIN_WIDTH, value));
  return (
    <div
      className="explorer-resize-handle"
      role="separator"
      aria-orientation="vertical"
      aria-label={t("shell.resizeExplorer")}
      aria-valuemin={EXPLORER_MIN_WIDTH}
      aria-valuemax={EXPLORER_MAX_WIDTH}
      aria-valuenow={Math.round(width)}
      tabIndex={0}
      onPointerDown={(event) => {
        event.preventDefault();
        const startX = event.clientX;
        const startWidth = width;
        const handle = event.currentTarget;
        handle.setPointerCapture(event.pointerId);
        const onMove = (move: PointerEvent) =>
          onResize(clamp(startWidth + (move.clientX - startX)));
        const onUp = () => {
          handle.removeEventListener("pointermove", onMove);
          handle.removeEventListener("pointerup", onUp);
        };
        handle.addEventListener("pointermove", onMove);
        handle.addEventListener("pointerup", onUp);
      }}
      onKeyDown={(event) => {
        if (event.key === "ArrowLeft") {
          event.preventDefault();
          onResize(clamp(width - EXPLORER_KEYBOARD_STEP));
        } else if (event.key === "ArrowRight") {
          event.preventDefault();
          onResize(clamp(width + EXPLORER_KEYBOARD_STEP));
        } else if (event.key === "Home") {
          event.preventDefault();
          onResize(EXPLORER_MIN_WIDTH);
        } else if (event.key === "End") {
          event.preventDefault();
          onResize(EXPLORER_MAX_WIDTH);
        }
      }}
    />
  );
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
  const [outlineOpen, setOutlineOpen] = useState(false);
  const outlineToggleRef = useRef<HTMLButtonElement>(null);
  const session = pane.activeSession;
  const targetKey = `pane:${pane.id}`;
  const outlineElementId = `inspection-outline-${pane.id}`;
  const activeRouteKey = session ? inspectionRouteKey(session.route) : null;
  const navigationIdentity = `${session?.tab.tabId ?? "empty"}:${activeRouteKey ?? "none"}`;
  const previousNavigationIdentity = useRef(navigationIdentity);

  useLayoutEffect(() => {
    if (previousNavigationIdentity.current === navigationIdentity) return;
    previousNavigationIdentity.current = navigationIdentity;
    const outline = document.getElementById(outlineElementId);
    const focusWasInsideOutline = Boolean(
      outline && outline.contains(document.activeElement),
    );
    setOutlineOpen(false);
    if (focusWasInsideOutline) {
      const toggle = outlineToggleRef.current;
      if (toggle && toggle.getClientRects().length > 0) toggle.focus();
    }
  }, [navigationIdentity, outlineElementId]);

  useLayoutEffect(() => {
    if (!outlineOpen) return;
    const outline = document.getElementById(outlineElementId);
    const target = outline?.querySelector<HTMLButtonElement>(
      '[aria-current="location"]',
    ) ?? outline?.querySelector<HTMLButtonElement>(
      ".inspection-session-outline__route",
    );
    target?.focus();
  }, [outlineElementId, outlineOpen]);

  const toggleOutline = useCallback(() => {
    setOutlineOpen((current) => !current);
  }, []);

  const navigateFromOutline = useCallback((route: InspectionRoute) => {
    if (!session) return;
    setOutlineOpen(false);
    workspaceActions.navigate(session.tab.tabId, route);
    window.requestAnimationFrame(() => {
      const toggle = outlineToggleRef.current;
      if (toggle && toggle.getClientRects().length > 0) toggle.focus();
    });
  }, [session, workspaceActions]);
  const navigateFromNavigation = useCallback((route: InspectionRoute) => {
    if (!session) return;
    setOutlineOpen(false);
    workspaceActions.navigate(session.tab.tabId, route);
  }, [session, workspaceActions]);

  return (
    <WorkspacePaneDropSurface paneId={pane.id} index={pane.tabs.length}>
      {({ ref, dropTarget: tabDropTarget }) => (
        <section
          ref={ref}
          className={`workspace-column ${session ? inspectionLevelClass(session.route) : ""} ${active ? "is-active" : ""} ${tabDropTarget ? "is-tab-drop-target" : ""}`}
          role="region"
          aria-label={t("workspace.columnAria", { column: paneIndex + 1 })}
          data-pane-id={pane.id}
          data-workspace-pane-drop={pane.id}
          data-workspace-pane-index={pane.tabs.length}
          onMouseDown={() => workspaceActions.activatePane(pane.id)}
          onFocusCapture={() => workspaceActions.activatePane(pane.id)}
          onKeyDownCapture={(event) => {
            if (!outlineOpen || event.key !== "Escape") return;
            event.preventDefault();
            setOutlineOpen(false);
            outlineToggleRef.current?.focus();
          }}
        >
          <DocumentTabDropTarget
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
              outlineId={outlineElementId}
              outlineOpen={outlineOpen}
              outlineToggleRef={outlineToggleRef}
              onToggleOutline={toggleOutline}
              onNavigate={navigateFromNavigation}
            />
          </DocumentTabDropTarget>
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
              <span aria-hidden="true">P</span>
              <strong>{t("explorer.dropHere")}</strong>
              <small>{t("explorer.dropHereHelp")}</small>
            </div>
          </DocumentTabDropTarget>
        </div>
      )}
          {session ? (
        <div
          className={`inspection-session-surface ${inspectionLevelClass(session.route)} ${outlineOpen ? "is-outline-open" : ""}`}
          id={inspectionPanelId(session.tab.tabId)}
          role="tabpanel"
          aria-labelledby={inspectionTabId(session.tab.tabId)}
        >
          <div className="inspection-session-workarea">
            <InspectionSessionOutline
              id={outlineElementId}
              session={session}
              labels={{
                ariaLabel: t("workspace.outlineAria", {
                  name: workbenchTabTitle(session.tab, t),
                }),
                fileOverview: t("workspace.rootFile"),
                schema: t("nav.schema"),
                rowGroups: t("nav.rowGroups"),
                query: t("workspace.rootQuery"),
                run: t("workspace.rootRun"),
                runSummary: t("workspace.outlineRunSummary"),
                plans: t("nav.plans"),
                results: t("nav.results"),
                arrow: t("nav.arrow"),
                rowGroup: (rowGroup) => t("inspector.rowGroup", { rowGroup }),
                columnChunk: (column) => t("workspace.outlineColumnChunk", { column }),
                page: (ordinal, kind) => kind
                  ? t("workspace.outlineTypedPage", {
                      ordinal,
                      kind: parquetPageKindLabel(kind, t),
                    })
                  : t("workspace.outlinePage", { ordinal }),
                snapshot: t("paimon.snapshotTitle"),
                manifests: t("paimon.manifestsTitle"),
                dataFile: t("paimon.dataFileTitle"),
              }}
              onFocusLeave={() => setOutlineOpen(false)}
              onNavigate={navigateFromOutline}
            />
            <button
              type="button"
              className="inspection-session-outline__scrim"
              aria-label={t("workspace.closeOutline")}
              tabIndex={-1}
              onClick={() => {
                setOutlineOpen(false);
                outlineToggleRef.current?.focus();
              }}
            />
            <SessionRoute session={session} />
          </div>
        </div>
      ) : (
        <EmptyColumn
          busy={opening || runningSessionId !== null}
          onOpen={() => void workspaceActions.openFile()}
          onOpenPaimonTable={() => void workspaceActions.openPaimonTable()}
        />
          )}
        </section>
      )}
    </WorkspacePaneDropSurface>
  );
});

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
}: {
  busy: boolean;
  onOpen(): void;
  onOpenPaimonTable(): void;
}) {
  const { t } = useI18n();
  return (
    <div className="workspace-empty-column">
      <span className="document-icon" aria-hidden="true">P</span>
      <h1>{t("workspace.emptyTitle")}</h1>
      <p>{t("workspace.emptyMessage")}</p>
      {/* The same source types the title-bar Open menu offers; an empty
          workspace is the one place a reader most needs the full choice. */}
      <div className="workspace-empty-column__actions">
        <button className="primary-button" type="button" disabled={busy} onClick={onOpen}>
          <FolderGlyph /> {t("source.chooseParquet")}
        </button>
        <button
          className="ghost-button"
          type="button"
          disabled={busy}
          onClick={onOpenPaimonTable}
        >
          <FolderGlyph /> {t("source.choosePaimonTable")}
        </button>
      </div>
    </div>
  );
}
