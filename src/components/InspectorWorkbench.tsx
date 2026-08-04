import {
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent as ReactKeyboardEvent,
  type PointerEvent as ReactPointerEvent,
} from "react";
import { useI18n } from "../i18n";
import type {
  InspectionRoute,
  InspectionSessionBinding,
  InspectionTabBinding,
  PaneId,
  ParquetPreviewScope,
  QueryResult,
  SchemaField,
  WorkbenchProps,
  WorkspacePaneBinding,
  WorkspaceSplitNode,
} from "../types";
import {
  beginDocumentTabDrag,
  DocumentTabDropTarget,
  type DocumentTabDragPayload,
  type WorkspaceEntryDragPayload,
} from "./DocumentTabSplitDrag";
import { InspectionSessionOutline } from "./InspectionSessionOutline";
import { WorkspaceExplorer } from "./WorkspaceExplorer";
import {
  AppChrome,
  ArrowPanel,
  ColumnChunkTable,
  DefinitionRows,
  ErrorBanner,
  FolderGlyph,
  OverviewPanel,
  Panel,
  PlayGlyph,
  QueryEditor,
  ResultTable,
  RowGroupTable,
  SchemaTree,
  SectionTitle,
  Tag,
} from "./InspectorViews";
import { SqlHighlightedCode } from "./SqlEditor";
import {
  ColumnChunkDetails,
  ParquetPageDetails,
  parquetPageKindLabel,
  RowGroupDetails,
} from "./parquet/ParquetDetailInspector";
import {
  ParquetInlinePreview,
  ParquetPageTable,
} from "./parquet/ParquetPageViews";
import { PlanPane } from "./plan/PlanPane";
import { StorageTypeTag } from "./StorageSemantics";
import { parquetPageCollectionKey } from "../workbench/inspectorWorkspaceState";

interface ScrollMemory {
  read(key: string): number;
  write(key: string, value: number): void;
}

export function InspectorWorkbench({
  workspaceRoots,
  panes,
  layout,
  activePaneId,
  opening,
  runningSessionId,
  error,
  browserPreview = false,
  workspaceActions,
}: WorkbenchProps) {
  const { t } = useI18n();
  const [dragging, setDragging] = useState<DocumentTabDragPayload | null>(null);
  const [draggingWorkspaceEntry, setDraggingWorkspaceEntry] = useState<
    WorkspaceEntryDragPayload | null
  >(null);
  const [dropTarget, setDropTarget] = useState<string | null>(null);
  const scrollPositions = useRef(new Map<string, number>());
  const scrollMemory = useMemo<ScrollMemory>(() => ({
    read: (key) => scrollPositions.current.get(key) ?? 0,
    write: (key, value) => scrollPositions.current.set(key, value),
  }), []);
  const paneMap = useMemo(
    () => new Map(panes.map((pane) => [pane.id, pane])),
    [panes],
  );
  const activePane = paneMap.get(activePaneId) ?? panes[0] ?? null;
  const activeSession = activePane?.activeSession ?? null;
  const sourcePane = dragging ? paneMap.get(dragging.sourcePaneId) : null;
  const canMoveToNewColumn = Boolean(
    dragging && panes.length === 1 && (sourcePane?.tabs.length ?? 0) > 1,
  );
  const canOpenWorkspaceEntryToNewColumn = Boolean(
    draggingWorkspaceEntry && panes.length === 1,
  );
  const showNewColumnDrop = canMoveToNewColumn || canOpenWorkspaceEntryToNewColumn;
  const sourceOpenBlocked = opening || runningSessionId !== null;

  return (
    <div className="inspector-workbench">
      <AppChrome
        overview={activeSession?.data.overview ?? null}
        busy={opening}
        browserPreview={browserPreview}
        disabled={sourceOpenBlocked}
        onOpen={() => void workspaceActions.openFile()}
      />
      <main className="workspace-shell">
        <WorkspaceExplorer
          roots={workspaceRoots}
          activePaneId={activePaneId}
          opening={sourceOpenBlocked}
          onAddRoot={workspaceActions.pickWorkspaceRoot}
          onLoadEntries={workspaceActions.loadWorkspaceEntries}
          onActivateEntry={workspaceActions.activateWorkspaceEntry}
          onRemoveRoot={workspaceActions.removeWorkspaceRoot}
          onEntryDragStart={(payload) => {
            setDragging(null);
            setDraggingWorkspaceEntry(payload);
          }}
          onEntryDragEnd={() => {
            setDraggingWorkspaceEntry(null);
            setDropTarget(null);
          }}
        />
        <div className="workspace-split-host">
          <SplitNodeView
            node={layout}
            paneMap={paneMap}
            paneCount={panes.length}
            activePaneId={activePaneId}
            opening={opening}
            runningSessionId={runningSessionId}
            workspaceEntryDragging={Boolean(draggingWorkspaceEntry)}
            dropTarget={dropTarget}
            scrollMemory={scrollMemory}
            onActivatePane={workspaceActions.activatePane}
            onActivateTab={workspaceActions.activateTab}
            onCloseTab={(sessionId) => void workspaceActions.closeTab(sessionId)}
            onMoveTab={workspaceActions.moveTab}
            onMoveTabToNewColumn={workspaceActions.moveTabToNewColumn}
            onOpenWorkspaceEntry={(rootId, entryId, targetPaneId) => {
              setDraggingWorkspaceEntry(null);
              void workspaceActions.activateWorkspaceEntry(rootId, entryId, {
                mode: "fresh",
                targetPaneId,
              });
            }}
            onOpenLatest={(sessionId, target) => {
              void workspaceActions.openLatestRevision(sessionId, target);
            }}
            onNavigate={workspaceActions.navigate}
            onResize={workspaceActions.setSplitRatio}
            onDragStart={(payload) => {
              setDraggingWorkspaceEntry(null);
              setDragging(payload);
            }}
            onDragEnd={() => {
              setDragging(null);
              setDropTarget(null);
            }}
            onDropTargetChange={setDropTarget}
            onOpenFile={() => void workspaceActions.openFile()}
          />
          {showNewColumnDrop && (
            <div className="new-column-drop-layer" aria-hidden="true">
              <div className="new-column-drop-layer__existing" />
              <DocumentTabDropTarget
                label={draggingWorkspaceEntry
                  ? t("explorer.openFreshNewColumn")
                  : t("workspace.moveToNewColumn")}
                active={dropTarget === "new-column"}
                onActiveChange={(active) => setDropTarget(active ? "new-column" : null)}
                onDropTab={(payload) => {
                  workspaceActions.moveTabToNewColumn(payload.sessionId);
                  setDragging(null);
                }}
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
                  setDraggingWorkspaceEntry(null);
                }}
              >
                <div className="new-column-drop-card">
                  <span aria-hidden="true">Ⅱ</span>
                  <strong>{draggingWorkspaceEntry
                    ? t("explorer.openFreshNewColumn")
                    : t("workspace.moveToNewColumn")}</strong>
                  <small>{draggingWorkspaceEntry
                    ? t("explorer.openFreshNewColumnHelp")
                    : t("workspace.moveKeepsRevision")}</small>
                </div>
              </DocumentTabDropTarget>
            </div>
          )}
        </div>
      </main>
      <ErrorBanner error={error} />
    </div>
  );
}

interface SplitNodeViewProps {
  node: WorkspaceSplitNode;
  paneMap: ReadonlyMap<PaneId, WorkspacePaneBinding>;
  paneCount: number;
  activePaneId: PaneId;
  opening: boolean;
  runningSessionId: string | null;
  workspaceEntryDragging: boolean;
  dropTarget: string | null;
  scrollMemory: ScrollMemory;
  onActivatePane(paneId: PaneId): void;
  onActivateTab(paneId: PaneId, sessionId: string): void;
  onCloseTab(sessionId: string): void;
  onMoveTab(sessionId: string, targetPaneId: PaneId, targetIndex?: number): void;
  onMoveTabToNewColumn(sessionId: string): void;
  onOpenWorkspaceEntry(rootId: string, entryId: string, targetPaneId: PaneId): void;
  onOpenLatest(sessionId: string, target: "current" | "other-column"): void;
  onNavigate(sessionId: string, route: InspectionRoute): void;
  onResize(splitId: string, ratio: number): void;
  onDragStart(payload: DocumentTabDragPayload): void;
  onDragEnd(): void;
  onDropTargetChange(target: string | null): void;
  onOpenFile(): void;
}

function SplitNodeView(props: SplitNodeViewProps) {
  const { node } = props;
  if (node.kind === "pane") {
    const pane = props.paneMap.get(node.paneId);
    if (!pane) return null;
    return <WorkspacePane pane={pane} {...props} />;
  }
  return <WorkspaceSplit {...props} />;
}

function WorkspaceSplit({
  node,
  onResize,
  ...props
}: SplitNodeViewProps) {
  if (node.kind !== "split") return null;
  const containerRef = useRef<HTMLDivElement>(null);
  return (
    <div
      ref={containerRef}
      className={`workspace-split is-${node.orientation}`}
      style={{ "--split-first": `${node.ratio}fr`, "--split-second": `${100 - node.ratio}fr` } as CSSProperties}
    >
      <SplitNodeView node={node.first} onResize={onResize} {...props} />
      <WorkspaceDivider
        orientation={node.orientation}
        ratio={node.ratio}
        containerRef={containerRef}
        onChange={(ratio) => onResize(node.id, ratio)}
      />
      <SplitNodeView node={node.second} onResize={onResize} {...props} />
    </div>
  );
}

function WorkspacePane({
  pane,
  paneMap,
  paneCount,
  activePaneId,
  opening,
  runningSessionId,
  workspaceEntryDragging,
  dropTarget,
  scrollMemory,
  onActivatePane,
  onActivateTab,
  onCloseTab,
  onMoveTab,
  onMoveTabToNewColumn,
  onOpenWorkspaceEntry,
  onOpenLatest,
  onNavigate,
  onDragStart,
  onDragEnd,
  onDropTargetChange,
  onOpenFile,
}: SplitNodeViewProps & { pane: WorkspacePaneBinding }) {
  const { t } = useI18n();
  const [outlineOpen, setOutlineOpen] = useState(false);
  const outlineToggleRef = useRef<HTMLButtonElement>(null);
  const paneIds = [...paneMap.keys()];
  const paneIndex = paneIds.indexOf(pane.id);
  const active = activePaneId === pane.id;
  const session = pane.activeSession;
  const otherPane = paneIds.find((paneId) => paneId !== pane.id) ?? null;
  const targetKey = `pane:${pane.id}`;
  const outlineElementId = `inspection-outline-${pane.id}`;
  const activeRouteKey = session ? routeKey(session.route) : null;
  const navigationIdentity = `${session?.tab.sessionId ?? "empty"}:${activeRouteKey ?? "none"}`;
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

  const toggleOutline = () => {
    setOutlineOpen((current) => !current);
  };

  const navigateFromOutline = (route: InspectionRoute) => {
    if (!session) return;
    setOutlineOpen(false);
    onNavigate(session.tab.sessionId, route);
    window.requestAnimationFrame(() => {
      const toggle = outlineToggleRef.current;
      if (toggle && toggle.getClientRects().length > 0) toggle.focus();
    });
  };

  return (
    <section
      className={`workspace-column ${active ? "is-active" : ""}`}
      role="region"
      aria-label={t("workspace.columnAria", { column: paneIndex + 1 })}
      data-pane-id={pane.id}
      onMouseDown={() => onActivatePane(pane.id)}
      onFocusCapture={() => onActivatePane(pane.id)}
      onKeyDownCapture={(event) => {
        if (!outlineOpen || event.key !== "Escape") return;
        event.preventDefault();
        setOutlineOpen(false);
        outlineToggleRef.current?.focus();
      }}
    >
      <DocumentTabDropTarget
        label={t("workspace.dropTabInColumn", { column: paneIndex + 1 })}
        active={dropTarget === targetKey}
        onActiveChange={(next) => onDropTargetChange(next ? targetKey : null)}
        onDropTab={(payload) => onMoveTab(payload.sessionId, pane.id)}
        onDropWorkspaceEntry={(payload) => (
          onOpenWorkspaceEntry(payload.rootId, payload.entryId, pane.id)
        )}
      >
        <div className="pane-tab-bar">
          <div
            className="pane-local-tabs"
            role="tablist"
            aria-label={t("workspace.columnTabsAria", { column: paneIndex + 1 })}
          >
            {pane.tabs.map((tab, index) => {
              const activate = () => onActivateTab(pane.id, tab.sessionId);
              return (
                <FileTab
                  key={tab.sessionId}
                  tab={tab}
                  active={tab.sessionId === pane.activeTabId}
                  closeDisabled={opening || tab.sessionId === runningSessionId}
                  paneId={pane.id}
                  onActivate={activate}
                  onKeyDown={(event) => {
                    const nextIndex = nextFileTabIndex(
                      event.key,
                      index,
                      pane.tabs.length,
                    );
                    if (nextIndex === null) return;
                    event.preventDefault();
                    const nextTab = pane.tabs[nextIndex];
                    onActivateTab(pane.id, nextTab.sessionId);
                    document.getElementById(tabId(nextTab.sessionId))?.focus();
                  }}
                  onClose={() => onCloseTab(tab.sessionId)}
                  onDragStart={onDragStart}
                  onDragEnd={onDragEnd}
                />
              );
            })}
          </div>
          {session && (
            <div className="pane-tab-bar__actions">
              {paneCount === 1 && pane.tabs.length > 1 ? (
                <button
                  type="button"
                  title={t("workspace.moveToNewColumn")}
                  onClick={() => onMoveTabToNewColumn(session.tab.sessionId)}
                >
                  Ⅱ
                </button>
              ) : otherPane ? (
                <button
                  type="button"
                  title={t("workspace.moveToOtherColumn")}
                  onClick={() => onMoveTab(session.tab.sessionId, otherPane)}
                >
                  ⇥
                </button>
              ) : null}
            </div>
          )}
        </div>
      </DocumentTabDropTarget>
      {workspaceEntryDragging && (
        <div className="workspace-entry-pane-drop-layer" aria-hidden="true">
          <DocumentTabDropTarget
            label={t("explorer.dropInColumn", { column: paneIndex + 1 })}
            active={dropTarget === targetKey}
            onActiveChange={(next) => onDropTargetChange(next ? targetKey : null)}
            onDropWorkspaceEntry={(payload) => (
              onOpenWorkspaceEntry(payload.rootId, payload.entryId, pane.id)
            )}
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
          id={panelId(session.tab.sessionId)}
          role="tabpanel"
          aria-labelledby={tabId(session.tab.sessionId)}
        >
          <div className="inspection-session-workarea">
            <InspectionSessionOutline
              id={outlineElementId}
              session={session}
              labels={{
                ariaLabel: t("workspace.outlineAria", { name: session.tab.sourceName }),
                fileOverview: t("workspace.rootFile"),
                schema: t("nav.schema"),
                rowGroups: t("nav.rowGroups"),
                query: t("workspace.rootQuery"),
                latestRun: t("workspace.rootLatestRun"),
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
              }}
              onFocusLeave={() => setOutlineOpen(false)}
              onNavigate={navigateFromOutline}
            />
            <SessionNavigation
              session={session}
              opening={opening}
              runningSessionId={runningSessionId}
              outlineId={outlineElementId}
              outlineOpen={outlineOpen}
              outlineToggleRef={outlineToggleRef}
              onToggleOutline={toggleOutline}
              onNavigate={(route) => {
                setOutlineOpen(false);
                onNavigate(session.tab.sessionId, route);
              }}
              onOpenLatest={(target) => onOpenLatest(session.tab.sessionId, target)}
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
            <SessionPage
              session={session}
              scrollMemory={scrollMemory}
              runningSessionId={runningSessionId}
              onNavigate={(route) => onNavigate(session.tab.sessionId, route)}
            />
          </div>
        </div>
      ) : (
        <EmptyColumn
          busy={opening || runningSessionId !== null}
          onOpen={onOpenFile}
        />
      )}
    </section>
  );
}

function FileTab({
  tab,
  active,
  closeDisabled,
  paneId,
  onActivate,
  onKeyDown,
  onClose,
  onDragStart,
  onDragEnd,
}: {
  tab: InspectionTabBinding;
  active: boolean;
  closeDisabled: boolean;
  paneId: PaneId;
  onActivate(): void;
  onKeyDown(event: ReactKeyboardEvent<HTMLButtonElement>): void;
  onClose(): void;
  onDragStart(payload: DocumentTabDragPayload): void;
  onDragEnd(): void;
}) {
  const { formats, t } = useI18n();
  const revisionTime = formats.sourceTime(tab.modifiedAt);
  const tooltip = [
    tab.sourcePath,
    `${t("workspace.targetRevision")}: ${tab.sourceRevision}`,
    `${t("overview.fileSize")}: ${formats.bytes(tab.fileSize)}`,
    `${t("workspace.modifiedAt")}: ${formats.sourceDateTime(tab.modifiedAt)}`,
    `${t("workspace.openedAt")}: ${formats.sourceDateTime(tab.openedAt)}`,
  ].join("\n");
  return (
    <div
      className={`pane-file-tab ${active ? "is-active" : ""}`}
      draggable
      onDragStart={(event) => {
        const payload = { sessionId: tab.sessionId, sourcePaneId: paneId };
        beginDocumentTabDrag(event, payload);
        onDragStart(payload);
      }}
      onDragEnd={onDragEnd}
    >
      <button
        type="button"
        role="tab"
        id={tabId(tab.sessionId)}
        aria-controls={panelId(tab.sessionId)}
        aria-selected={active}
        aria-keyshortcuts="ArrowLeft ArrowRight Home End"
        tabIndex={active ? 0 : -1}
        title={tooltip}
        onClick={onActivate}
        onKeyDown={onKeyDown}
      >
        <span className="document-icon" aria-hidden="true">P</span>
        <span className="pane-file-tab__name">{tab.sourceName}</span>
        <span className="pane-file-tab__revision">{revisionTime}</span>
        {tab.duplicateOrdinal > 1 && (
          <span className="pane-file-tab__duplicate">#{tab.duplicateOrdinal}</span>
        )}
      </button>
      <button
        type="button"
        className="pane-file-tab__close"
        aria-label={t("workspace.closeTab", { name: tab.sourceName })}
        disabled={closeDisabled}
        title={closeDisabled ? t("workspace.closeBusy") : undefined}
        onClick={(event) => {
          event.stopPropagation();
          onClose();
        }}
      >
        ×
      </button>
    </div>
  );
}

export function nextFileTabIndex(
  key: string,
  currentIndex: number,
  tabCount: number,
): number | null {
  if (tabCount <= 0 || currentIndex < 0 || currentIndex >= tabCount) return null;
  switch (key) {
    case "ArrowLeft":
      return (currentIndex - 1 + tabCount) % tabCount;
    case "ArrowRight":
      return (currentIndex + 1) % tabCount;
    case "Home":
      return 0;
    case "End":
      return tabCount - 1;
    default:
      return null;
  }
}

function SessionNavigation({
  session,
  opening,
  runningSessionId,
  outlineId,
  outlineOpen,
  outlineToggleRef,
  onToggleOutline,
  onNavigate,
  onOpenLatest,
}: {
  session: InspectionSessionBinding;
  opening: boolean;
  runningSessionId: string | null;
  outlineId: string;
  outlineOpen: boolean;
  outlineToggleRef: React.RefObject<HTMLButtonElement | null>;
  onToggleOutline(): void;
  onNavigate(route: InspectionRoute): void;
  onOpenLatest(target: "current" | "other-column"): void;
}) {
  const { formats, t } = useI18n();
  const blocked = opening || runningSessionId !== null;
  return (
    <div className="session-navigation">
      <div className="session-route-bar">
        <button
          ref={outlineToggleRef}
          type="button"
          className="inspection-session-outline__toggle"
          aria-controls={outlineId}
          aria-expanded={outlineOpen}
          onClick={onToggleOutline}
        >
          <span aria-hidden="true">☷</span>
          <span>{t("workspace.openOutline")}</span>
        </button>
        <Breadcrumbs session={session} onNavigate={onNavigate} />
        <div className="session-root-bar__context">
          <span
            className="session-revision-badge"
            title={session.tab.sourceRevision}
          >
            {t("workspace.revisionAt", { time: formats.sourceTime(session.tab.modifiedAt) })}
          </span>
          <button
            type="button"
            disabled={blocked}
            title={t("workspace.openLatestCurrentHelp")}
            onClick={() => onOpenLatest("current")}
          >
            ↻ <span>{t("workspace.openLatest")}</span>
          </button>
          <button
            type="button"
            disabled={blocked}
            title={t("workspace.openLatestOtherHelp")}
            onClick={() => onOpenLatest("other-column")}
          >
            Ⅱ＋ <span>{t("workspace.openLatestOther")}</span>
          </button>
        </div>
      </div>
    </div>
  );
}

interface BreadcrumbItem {
  key: string;
  label: string;
  tone: "file" | "schema" | "row-group" | "column-chunk" | "page" | "query" | "run";
  route?: InspectionRoute;
}

function Breadcrumbs({
  session,
  onNavigate,
}: {
  session: InspectionSessionBinding;
  onNavigate(route: InspectionRoute): void;
}) {
  const { t } = useI18n();
  const items = breadcrumbItems(session, t);
  return (
    <nav className="structural-breadcrumbs" aria-label={t("workspace.breadcrumbAria")}>
      <ol>
        {items.map((item, index) => {
          const current = index === items.length - 1;
          return (
            <li key={item.key}>
              {index > 0 && <span aria-hidden="true">›</span>}
              {current || !item.route ? (
                <span
                  className={`is-tone-${item.tone}`}
                  aria-current={current ? "page" : undefined}
                >
                  {item.label}
                </span>
              ) : (
                <button
                  type="button"
                  className={`is-tone-${item.tone}`}
                  onClick={() => onNavigate(item.route!)}
                >
                  {item.label}
                </button>
              )}
            </li>
          );
        })}
      </ol>
    </nav>
  );
}

function SessionPage({
  session,
  scrollMemory,
  runningSessionId,
  onNavigate,
}: {
  session: InspectionSessionBinding;
  scrollMemory: ScrollMemory;
  runningSessionId?: string | null;
  onNavigate(route: InspectionRoute): void;
}) {
  const key = `${session.tab.sessionId}:${routeKey(session.route)}:page`;
  const heightMode = routeHeightMode(session.route, Boolean(session.data.preview));
  return (
    <ScrollablePage memory={scrollMemory} memoryKey={key} heightMode={heightMode}>
      <SessionRouteView
        session={session}
        scrollMemory={scrollMemory}
        queryBlocked={Boolean(runningSessionId && runningSessionId !== session.tab.sessionId)}
        onNavigate={onNavigate}
      />
    </ScrollablePage>
  );
}

function ScrollablePage({
  memory,
  memoryKey,
  heightMode,
  children,
}: {
  memory: ScrollMemory;
  memoryKey: string;
  heightMode: RouteHeightMode;
  children: React.ReactNode;
}) {
  const ref = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    if (ref.current) ref.current.scrollTop = memory.read(memoryKey);
  }, [memory, memoryKey]);
  return (
    <div
      ref={ref}
      className={`session-page-scroll is-${heightMode}`}
      onScroll={(event) => memory.write(memoryKey, event.currentTarget.scrollTop)}
    >
      <div className={`session-page-content is-${heightMode}`}>{children}</div>
    </div>
  );
}

type RouteHeightMode = "flow" | "fill" | "stack-fill";

function routeHeightMode(
  route: InspectionRoute,
  previewOpen = false,
): RouteHeightMode {
  if (previewOpen && route.root === "file") return "flow";
  if (route.root === "query") return "fill";
  if (route.root === "run") return route.page === "summary" ? "flow" : "fill";
  if (route.file.page === "schema" || route.file.page === "row-groups") return "fill";
  if (route.file.page === "row-group" || route.file.page === "column-chunk") {
    return "stack-fill";
  }
  return "flow";
}

function SessionRouteView({
  session,
  scrollMemory,
  queryBlocked = false,
  onNavigate,
}: {
  session: InspectionSessionBinding;
  scrollMemory: ScrollMemory;
  queryBlocked?: boolean;
  onNavigate(route: InspectionRoute): void;
}) {
  const { t } = useI18n();
  const { route, data, ui, actions, tab } = session;
  const tableKey = `${tab.sessionId}:${routeKey(route)}:table`;
  const tableScroll = scrollMemory.read(tableKey);
  const rememberTableScroll = (value: number) => scrollMemory.write(tableKey, value);
  if (route.root === "query") {
    return (
      <QueryEditor
        query={data.query}
        sql={ui.queryDraft}
        busy={ui.busy === "query" || queryBlocked}
        sourceName={tab.sourceName}
        error={ui.error}
        onSqlChange={actions.updateQueryDraft}
        onRun={actions.runQuery}
      />
    );
  }
  if (route.root === "run") {
    if (route.page === "summary") {
      return <RunSummary query={data.query} onNavigate={onNavigate} />;
    }
    if (route.page === "plans") return <PlanPane query={data.query} height="fill" />;
    if (route.page === "results") return <ResultTable query={data.query} height="fill" />;
    return <ArrowPanel query={data.query} height="fill" />;
  }

  const page = route.file;
  const overview = data.overview;
  if (!overview) return null;
  const previewOpen = data.preview !== null;
  const tableHeight = previewOpen ? 320 : "fill";
  const previewScope = parquetPreviewScopeForRoute(page);
  let routeContent: React.ReactNode;
  if (page.page === "overview") {
    routeContent = (
      <div className="file-overview-page">
        <StructureEntrypoints overview={overview} onNavigate={onNavigate} />
        <OverviewPanel overview={overview} />
      </div>
    );
  } else if (page.page === "schema") {
    routeContent = (
      <SchemaTree
        schema={overview.schema}
        height={tableHeight}
        scrollTop={tableScroll}
        onScrollTopChange={rememberTableScroll}
        onOpenField={(field) => onNavigate({
          root: "file",
          file: { page: "schema-field", fieldId: field.id },
        })}
      />
    );
  } else if (page.page === "schema-field") {
    const trace = findSchemaTrace(overview.schema, page.fieldId);
    routeContent = trace
      ? <SchemaFieldPage trace={trace} onNavigate={onNavigate} />
      : <MissingRoute message={t("route.fieldMissing")} />;
  } else if (page.page === "row-groups") {
    routeContent = (
      <RowGroupTable
        data={data}
        ui={ui}
        actions={actions}
        height={tableHeight}
        scrollTop={tableScroll}
        onScrollTopChange={rememberTableScroll}
      />
    );
  } else {
    const group = data.rowGroups.find((item) => item.ordinal === page.rowGroup);
    if (!group) {
      routeContent = <MissingRoute message={t("route.readingRowGroup")} />;
    } else if (page.page === "row-group") {
      routeContent = (
        <div className="native-detail-page is-table-stack">
          <RowGroupDetails
            group={group}
            showColumnsAction={false}
            actions={actions}
            embedded
          />
          <ColumnChunkTable
            data={data}
            ui={ui}
            actions={actions}
            height={tableHeight}
            scrollTop={tableScroll}
            onScrollTopChange={rememberTableScroll}
          />
        </div>
      );
    } else {
      const column = data.columnChunks[page.rowGroup]?.items.find(
        (item) => item.ordinal === page.column,
      );
      if (!column) {
        routeContent = <MissingRoute message={t("route.readingColumnChunk")} />;
      } else {
        const pages = data.pages[parquetPageCollectionKey(page.rowGroup, page.column)];
        if (page.page === "column-chunk") {
          routeContent = (
            <div className="native-detail-page is-column-page-stack">
              <ColumnChunkDetails chunk={column} embedded />
              <ParquetPageTable
                page={pages}
                ui={ui}
                actions={actions}
                height={tableHeight}
                scrollTop={tableScroll}
                onScrollTopChange={rememberTableScroll}
              />
            </div>
          );
        } else {
          const parquetPage = pages?.items.find(
            (item) => item.ordinal === page.parquetPage,
          );
          routeContent = parquetPage
            ? (
                <div className="native-detail-page">
                  <ParquetPageDetails
                    page={parquetPage}
                    columnPath={column.path}
                    embedded
                  />
                </div>
              )
            : <MissingRoute message={t("route.readingPage")} />;
        }
      }
    }
  }

  return (
    <ParquetRoutePage
      sessionId={tab.sessionId}
      scope={previewScope}
      preview={data.preview}
      ui={ui}
      actions={actions}
      showRowGroupColumn={page.page === "row-groups"}
    >
      {routeContent}
    </ParquetRoutePage>
  );
}

function ParquetRoutePage({
  sessionId,
  scope,
  preview,
  ui,
  actions,
  showRowGroupColumn,
  children,
}: {
  sessionId: string;
  scope: ParquetPreviewScope | null;
  preview: InspectionSessionBinding["data"]["preview"];
  ui: InspectionSessionBinding["ui"];
  actions: InspectionSessionBinding["actions"];
  showRowGroupColumn: boolean;
  children: React.ReactNode;
}) {
  const { t } = useI18n();
  const previewId = `parquet-inline-preview-${sessionId}`;
  const loading = ui.busy === "preview";
  return (
    <div className={`parquet-route-page ${preview ? "has-inline-preview" : ""}`}>
      <div className="parquet-route-page__toolbar">
        <div>
          <span className="eyebrow">{t("preview.routeKicker")}</span>
          <p>{t("preview.routeHelp")}</p>
        </div>
        <button
          type="button"
          className="parquet-preview-button"
          aria-controls={preview ? previewId : undefined}
          aria-expanded={Boolean(preview)}
          disabled={!scope || ui.busy !== null}
          onClick={() => {
            if (scope) void actions.loadPreview(scope, 0);
          }}
        >
          {loading ? <span className="spinner" aria-hidden="true" /> : <PlayGlyph />}
          {loading ? t("preview.querying") : t("preview.queryCurrentData")}
        </button>
      </div>
      <div className="parquet-route-page__content">{children}</div>
      {preview && scope && (
        <div id={previewId} className="parquet-route-page__preview">
          <ParquetInlinePreview
            state={preview}
            scope={scope}
            actions={actions}
            height={300}
            showRowGroupColumn={showRowGroupColumn}
          />
        </div>
      )}
    </div>
  );
}

function parquetPreviewScopeForRoute(
  route: Extract<InspectionRoute, { root: "file" }>["file"],
): ParquetPreviewScope | null {
  switch (route.page) {
    case "overview":
    case "schema":
    case "row-groups":
      return { kind: "file" };
    case "schema-field":
      return { kind: "schemaField", fieldPath: route.fieldId };
    case "row-group":
      return { kind: "rowGroup", rowGroup: route.rowGroup };
    case "column-chunk":
      return {
        kind: "columnChunk",
        rowGroup: route.rowGroup,
        column: route.column,
      };
    case "page":
      return {
        kind: "page",
        rowGroup: route.rowGroup,
        column: route.column,
        page: route.parquetPage,
      };
  }
}

function StructureEntrypoints({
  overview,
  onNavigate,
}: {
  overview: NonNullable<InspectionSessionBinding["data"]["overview"]>;
  onNavigate(route: InspectionRoute): void;
}) {
  const { formats, t } = useI18n();
  return (
    <section className="structure-entrypoints" aria-labelledby="structure-entrypoints-title">
      <div>
        <span className="eyebrow">{t("file.nativeStructure")}</span>
        <h2 id="structure-entrypoints-title">{t("file.browseStructure")}</h2>
      </div>
      <div className="structure-entrypoints__grid">
        <button
          type="button"
          onClick={() => onNavigate({ root: "file", file: { page: "schema" } })}
        >
          <span aria-hidden="true">⌘</span>
          <strong>{t("nav.schema")}</strong>
          <small>{t("file.schemaSummary", { count: formats.number(overview.leafColumnCount) })}</small>
          <i aria-hidden="true">›</i>
        </button>
        <button
          type="button"
          onClick={() => onNavigate({ root: "file", file: { page: "row-groups" } })}
        >
          <span aria-hidden="true">▤</span>
          <strong>{t("nav.rowGroups")}</strong>
          <small>{t("file.rowGroupSummary", { count: formats.number(overview.rowGroupCount) })}</small>
          <i aria-hidden="true">›</i>
        </button>
      </div>
    </section>
  );
}

function SchemaFieldPage({
  trace,
  onNavigate,
}: {
  trace: SchemaField[];
  onNavigate(route: InspectionRoute): void;
}) {
  const { t } = useI18n();
  const field = trace.at(-1)!;
  return (
    <div className="native-detail-page">
      <Panel
        title={field.name}
        subtitle={t("file.schemaFieldNative")}
        surface="metadata"
        actions={<Tag tone="accent">{field.repetition}</Tag>}
      >
        <DefinitionRows rows={[
          [t("schema.fieldPath"), trace.map((item) => item.name).join(".")],
          [t("schema.logicalType"), <StorageTypeTag value={field.logicalType} layer="logical" />],
          [t("schema.physicalType"), <StorageTypeTag value={field.physicalType} layer="physical" />],
          [t("schema.repetition"), field.repetition],
          [t("schema.fieldId"), field.fieldId ?? "—"],
        ]} />
      </Panel>
      {Boolean(field.children?.length) && (
        <Panel
          title={t("file.childFields")}
          subtitle={t("file.childFieldsSummary", { count: field.children?.length ?? 0 })}
          surface="metadata"
        >
          <div className="child-field-list">
            {field.children?.map((child) => (
              <button
                type="button"
                key={child.id}
                onClick={() => onNavigate({
                  root: "file",
                  file: { page: "schema-field", fieldId: child.id },
                })}
              >
                <span>{child.name}</span>
                <StorageTypeTag value={child.logicalType} layer="logical" />
                <i aria-hidden="true">›</i>
              </button>
            ))}
          </div>
        </Panel>
      )}
    </div>
  );
}

function RunSummary({
  query,
  onNavigate,
}: {
  query: QueryResult | null;
  onNavigate(route: InspectionRoute): void;
}) {
  const { formats, t } = useI18n();
  if (!query) {
    return (
      <Panel title={t("run.emptyTitle")}>
        <div className="run-empty-state">
          <span aria-hidden="true">▷</span>
          <p>{t("run.emptyMessage")}</p>
          <button type="button" onClick={() => onNavigate({ root: "query" })}>
            {t("run.openQuery")}
          </button>
        </div>
      </Panel>
    );
  }
  const destinations: Array<{
    page: "plans" | "results" | "arrow";
    label: string;
    detail: string;
    glyph: string;
  }> = [
    {
      page: "plans",
      label: t("nav.plans"),
      detail: t("run.planSummary", { count: query.planEvidence.artifacts.length }),
      glyph: "⌘",
    },
    {
      page: "results",
      label: t("nav.results"),
      detail: t("run.resultSummary", { captured: query.rows.length, total: query.totalRows }),
      glyph: "▦",
    },
    {
      page: "arrow",
      label: t("nav.arrow"),
      detail: t("run.arrowSummary", { captured: query.batches.length, total: query.totalBatches }),
      glyph: "→",
    },
  ];
  return (
    <div className="run-overview-page">
      <Panel
        title={t("run.summaryTitle")}
        subtitle={query.runId}
        actions={<Tag tone="positive">{t("nav.completed", { duration: formats.duration(query.durationMs) })}</Tag>}
      >
        <div className="run-kpi-strip">
          <RunKpi label={t("run.duration")} value={formats.duration(query.durationMs)} />
          <RunKpi label={t("run.rows")} value={formats.number(query.totalRows)} />
          <RunKpi label={t("run.batches")} value={formats.number(query.totalBatches)} />
          <RunKpi label={t("run.artifacts")} value={formats.number(query.planEvidence.artifacts.length)} />
        </div>
        <SqlHighlightedCode className="run-sql-evidence" value={query.sql} />
      </Panel>
      <div className="run-destination-grid">
        {destinations.map((item) => (
          <button
            type="button"
            key={item.page}
            onClick={() => onNavigate({ root: "run", page: item.page })}
          >
            <span aria-hidden="true">{item.glyph}</span>
            <strong>{item.label}</strong>
            <small>{item.detail}</small>
            <i aria-hidden="true">›</i>
          </button>
        ))}
      </div>
    </div>
  );
}

function RunKpi({ label, value }: { label: string; value: string }) {
  return <div><span>{label}</span><strong>{value}</strong></div>;
}

function inspectionLevelClass(route: InspectionRoute) {
  if (route.root !== "file") return `is-level-${route.root}`;
  switch (route.file.page) {
    case "overview": return "is-level-file";
    case "schema":
    case "schema-field": return "is-level-schema";
    case "row-groups":
    case "row-group": return "is-level-row-group";
    case "column-chunk": return "is-level-column-chunk";
    case "page": return "is-level-page";
  }
}

function MissingRoute({ message }: { message: string }) {
  const { t } = useI18n();
  return <Panel title={t("file.nativeStructure")}><div className="route-loading">{message}</div></Panel>;
}

function EmptyColumn({ busy, onOpen }: { busy: boolean; onOpen(): void }) {
  const { t } = useI18n();
  return (
    <div className="workspace-empty-column">
      <span className="document-icon" aria-hidden="true">P</span>
      <h1>{t("workspace.emptyTitle")}</h1>
      <p>{t("workspace.emptyMessage")}</p>
      <button className="primary-button" type="button" disabled={busy} onClick={onOpen}>
        <FolderGlyph /> {t("source.chooseParquet")}
      </button>
    </div>
  );
}

function WorkspaceDivider({
  orientation,
  ratio,
  containerRef,
  onChange,
}: {
  orientation: "horizontal" | "vertical";
  ratio: number;
  containerRef: React.RefObject<HTMLDivElement | null>;
  onChange(ratio: number): void;
}) {
  const { t } = useI18n();
  const onPointerDown = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;
    const pointerId = event.pointerId;
    const handleMove = (pointerEvent: PointerEvent) => {
      if (pointerEvent.pointerId !== pointerId || !containerRef.current) return;
      const bounds = containerRef.current.getBoundingClientRect();
      const raw = orientation === "vertical"
        ? ((pointerEvent.clientX - bounds.left) / bounds.width) * 100
        : ((pointerEvent.clientY - bounds.top) / bounds.height) * 100;
      onChange(raw);
    };
    const cleanup = () => {
      window.removeEventListener("pointermove", handleMove);
      window.removeEventListener("pointerup", cleanup);
      window.removeEventListener("pointercancel", cleanup);
    };
    window.addEventListener("pointermove", handleMove);
    window.addEventListener("pointerup", cleanup);
    window.addEventListener("pointercancel", cleanup);
  };
  return (
    <div
      className={`workspace-split-divider is-${orientation}`}
      role="separator"
      aria-label={t("workspace.resizePanes")}
      aria-orientation={orientation === "vertical" ? "vertical" : "horizontal"}
      aria-valuemin={30}
      aria-valuemax={70}
      aria-valuenow={ratio}
      tabIndex={0}
      onPointerDown={onPointerDown}
      onKeyDown={(event) => {
        const decrement = orientation === "vertical" ? "ArrowLeft" : "ArrowUp";
        const increment = orientation === "vertical" ? "ArrowRight" : "ArrowDown";
        if (event.key !== decrement && event.key !== increment) return;
        event.preventDefault();
        onChange(ratio + (event.key === increment ? 5 : -5));
      }}
    >
      <span />
    </div>
  );
}

function breadcrumbItems(
  session: InspectionSessionBinding,
  t: ReturnType<typeof useI18n>["t"],
): BreadcrumbItem[] {
  const fileRoot: InspectionRoute = { root: "file", file: { page: "overview" } };
  const items: BreadcrumbItem[] = [
    { key: "source", label: session.tab.sourceName, tone: "file", route: fileRoot },
  ];
  const route = session.route;
  if (route.root === "query") {
    return [...items, { key: "query", label: t("workspace.rootQuery"), tone: "query" }];
  }
  if (route.root === "run") {
    const runRoot: InspectionRoute = { root: "run", page: "summary" };
    items.push({ key: "run", label: t("workspace.rootLatestRun"), tone: "run", route: runRoot });
    if (route.page !== "summary") {
      const labels = {
        plans: t("nav.plans"),
        results: t("nav.results"),
        arrow: t("nav.arrow"),
      };
      items.push({ key: route.page, label: labels[route.page], tone: "run" });
    }
    return items;
  }
  const file = route.file;
  if (file.page === "overview") {
    items.push({ key: "overview", label: t("nav.overview"), tone: "file" });
    return items;
  }
  if (file.page === "schema" || file.page === "schema-field") {
    const schemaRoute: InspectionRoute = { root: "file", file: { page: "schema" } };
    items.push({ key: "schema", label: t("nav.schema"), tone: "schema", route: schemaRoute });
    if (file.page === "schema-field") {
      const trace = findSchemaTrace(session.data.overview?.schema ?? [], file.fieldId) ?? [];
      trace.forEach((field) => items.push({
        key: `field:${field.id}`,
        label: field.name,
        tone: "schema",
        route: { root: "file", file: { page: "schema-field", fieldId: field.id } },
      }));
    }
    return items;
  }
  const groupsRoute: InspectionRoute = { root: "file", file: { page: "row-groups" } };
  items.push({ key: "row-groups", label: t("nav.rowGroups"), tone: "row-group", route: groupsRoute });
  if (
    file.page === "row-group"
    || file.page === "column-chunk"
    || file.page === "page"
  ) {
    const groupRoute: InspectionRoute = {
      root: "file",
      file: { page: "row-group", rowGroup: file.rowGroup },
    };
    items.push({
      key: `rg:${file.rowGroup}`,
      label: t("inspector.rowGroup", { rowGroup: file.rowGroup }),
      tone: "row-group",
      route: groupRoute,
    });
    if (file.page === "column-chunk" || file.page === "page") {
      const column = session.data.columnChunks[file.rowGroup]?.items.find(
        (item) => item.ordinal === file.column,
      );
      const columnRoute: InspectionRoute = {
        root: "file",
        file: {
          page: "column-chunk",
          rowGroup: file.rowGroup,
          column: file.column,
        },
      };
      items.push({
        key: `column:${file.column}`,
        label: column?.path ?? t("pages.columnOrdinal", { column: file.column }),
        tone: "column-chunk",
        route: columnRoute,
      });
      if (file.page === "page") {
        const parquetPage = session.data.pages[
          parquetPageCollectionKey(file.rowGroup, file.column)
        ]?.items.find((item) => item.ordinal === file.parquetPage);
        items.push({
          key: `page:${file.parquetPage}`,
          tone: "page",
          label: parquetPage
            ? t("pages.pageBreadcrumb", {
                ordinal: file.parquetPage,
                kind: parquetPageKindLabel(parquetPage.kind, t),
              })
            : t("workspace.outlinePage", { ordinal: file.parquetPage }),
        });
      }
    }
  }
  return items;
}

function findSchemaTrace(schema: SchemaField[], id: string): SchemaField[] | null {
  for (const field of schema) {
    if (field.id === id) return [field];
    const child = findSchemaTrace(field.children ?? [], id);
    if (child) return [field, ...child];
  }
  return null;
}

function routeKey(route: InspectionRoute) {
  if (route.root !== "file") return route.root === "query" ? "query" : `run:${route.page}`;
  const page = route.file;
  if (page.page === "schema-field") return `file:schema:${page.fieldId}`;
  if (page.page === "row-group") return `file:row-group:${page.rowGroup}`;
  if (page.page === "column-chunk") {
    return `file:column:${page.rowGroup}:${page.column}`;
  }
  if (page.page === "page") {
    return `file:page:${page.rowGroup}:${page.column}:${page.parquetPage}`;
  }
  return `file:${page.page}`;
}

function tabId(sessionId: string) {
  return `inspection-tab-${sessionId}`;
}

function panelId(sessionId: string) {
  return `inspection-panel-${sessionId}`;
}
