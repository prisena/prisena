import { PerformanceProfiler } from "../../performance/PerformanceProfiler";
import { measureUiAction } from "../../performance/uiActionPerformance";
import {
  Fragment,
  useLayoutEffect,
  useRef,
  useState,
  type CSSProperties,
  type PointerEvent as ReactPointerEvent,
  type ReactNode,
  type RefObject,
} from "react";
import { createPortal } from "react-dom";
import { useI18n, type MessageKey } from "../../i18n";
import {
  defaultWorkbenchRegionSize,
  equalizeWorkbenchViewStack,
  resizeWorkbenchViewStack,
  WORKBENCH_STACKED_VIEW_HEADER_SIZE,
  workbenchRegionDragBounds,
  workbenchRegionSnapSize,
  workbenchStackItems,
  workbenchStackSashMovable,
  type ProjectedWorkbenchView,
  type WorkbenchLayoutProjection,
  type WorkbenchLayoutState,
  type WorkbenchLayoutTransition,
  type WorkbenchPanelPosition,
  type WorkbenchRegionId,
  type WorkbenchSizeBounds,
  type WorkbenchStackItem,
  type WorkbenchViewId,
} from "../../workbenchLayout";
import {
  beginSashDrag,
  holdDocumentDragCursor,
  setSashDragCursor,
  type SashDragCursor,
} from "./sashDrag";
import {
  DropdownMenu,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
} from "../overlays/DropdownMenu";
import { WorkbenchIcon, type WorkbenchIconName } from "../primitives/WorkbenchIcon";
import { cx } from "../../shared/classNames";
import { useContextMenu } from "../overlays/ContextMenu";
import {
  elementContextMenuAnchor,
  isContextMenuKey,
  pointerContextMenuAnchor,
  type ContextMenuAnchor,
} from "../overlays/contextMenuModel";
import { panelContextMenuEntries } from "./workbenchContextMenus";
import type { WorkbenchWindowRole } from "./workbenchWindowRole";
import { WorkbenchSurfaceBoundary } from "./WorkbenchSurfaceBoundary";

interface WorkbenchDockHostProps {
  state: WorkbenchLayoutState;
  projection: WorkbenchLayoutProjection;
  /** Which kind of window this Shell stands in; an Editor Window has no rail. */
  role?: WorkbenchWindowRole;
  activity: ReactNode;
  primaryActivity?: {
    id?: "connections" | "generator";
    active: boolean;
    label: string;
    content: ReactNode;
  };
  editor: ReactNode;
  renderView(view: WorkbenchViewId): ReactNode;
  viewResetKey?(view: WorkbenchViewId): string;
  renderViewActions?(view: WorkbenchViewId): ReactNode;
  onTransition(transition: WorkbenchLayoutTransition): void;
}

interface ToolViewDropPlacement {
  readonly region: WorkbenchRegionId;
  readonly index: number;
  /**
   * Where a Side Bar holding Views shows the drop, as Code-OSS's
   * `ViewPaneDropOverlay` does, instead of lighting the whole Region.
   */
  readonly overlay?: ToolViewDropOverlay;
}

/** A rectangle inside the Region, in CSS pixels from its padding edge. */
interface ToolViewDropOverlay {
  readonly top: number;
  readonly left: number;
  readonly width: number;
  readonly height: number;
  /** The edge a View no taller than its header marks, where the drop lands. */
  readonly edge: "top" | "bottom" | null;
}

/** The View dragged by its header and the width its image keeps. */
interface ToolViewDrag {
  readonly view: WorkbenchViewId;
  readonly width: number;
}

const REGION_ORDER = [
  "primarySidebar",
  "secondarySidebar",
  "bottomPanel",
] as const satisfies readonly WorkbenchRegionId[];

const REGION_HIDE_LABEL: Record<WorkbenchRegionId, MessageKey> = {
  primarySidebar: "shell.hidePrimarySidebar", secondarySidebar: "shell.hideSecondarySidebar", bottomPanel: "shell.hidePanel",
};

const PANEL_POSITIONS = [
  "left",
  "bottom",
  "right",
] as const satisfies readonly WorkbenchPanelPosition[];

const PANEL_POSITION_LABEL: Record<WorkbenchPanelPosition, MessageKey> = {
  left: "shell.movePanelLeft",
  bottom: "shell.movePanelBottom",
  right: "shell.movePanelRight",
};

const VIEW_META: Record<WorkbenchViewId, {
  title: MessageKey;
  hint: MessageKey;
  icon: WorkbenchIconName;
}> = {
  workspaceExplorer: {
    title: "shell.workspaceExplorerView",
    hint: "shell.workspaceExplorerHint",
    icon: "explorer",
  },
  activeTabOutline: {
    title: "shell.activeTabOutlineView",
    hint: "shell.activeTabOutlineHint",
    icon: "outline",
  },
  properties: {
    title: "shell.propertiesView",
    hint: "shell.propertiesHint",
    icon: "properties",
  },
  preview: {
    title: "shell.previewView",
    hint: "shell.previewHint",
    icon: "results",
  },
  physicalEntries: {
    title: "shell.physicalEntriesView",
    hint: "shell.physicalEntriesHint",
    icon: "introspect",
  },
  selectedBytes: {
    title: "shell.selectedBytesView",
    hint: "shell.selectedBytesHint",
    icon: "pageData",
  },
  runResult: {
    title: "shell.runResultView",
    hint: "shell.runResultHint",
    icon: "results",
  },
};

const REGION_META: Record<WorkbenchRegionId, {
  label: MessageKey;
  resize: MessageKey;
}> = {
  primarySidebar: {
    label: "shell.primarySidebar",
    resize: "shell.resizePrimarySidebar",
  },
  secondarySidebar: {
    label: "shell.secondarySidebar",
    resize: "shell.resizeSecondarySidebar",
  },
  bottomPanel: {
    label: "shell.bottomPanel",
    resize: "shell.resizeBottomPanel",
  },
};

/**
 * Concrete React adapter over the pure Workbench Layout Module. It owns only
 * pointer/keyboard mechanics and DOM geometry; Workspace Tabs and native
 * actions remain outside this seam in the Editor and Tool View renderers.
 */
export function WorkbenchDockHost({
  state,
  projection,
  role = "workspace",
  activity,
  primaryActivity,
  editor,
  renderView,
  viewResetKey,
  renderViewActions,
  onTransition,
}: WorkbenchDockHostProps) {
  const [viewDrag, setViewDrag] = useState<ToolViewDrag | null>(null);
  const [dropPlacement, setDropPlacement] = useState<ToolViewDropPlacement | null>(null);
  const [panelDragTarget, setPanelDragTarget] = useState<WorkbenchPanelPosition | null>(null);
  const draggedView = viewDrag?.view ?? null;
  // The dragged header's image follows the pointer outside React, so a move
  // that changes no drop renders nothing.
  const dragImageRef = useRef<HTMLDivElement>(null);
  const dragPointer = useRef({ x: 0, y: 0 });
  const placeDragImage = (x: number, y: number) => {
    dragPointer.current = { x, y };
    dragImageRef.current?.style.setProperty("transform", `translate3d(${x}px, ${y}px, 0)`);
  };
  const primary = projection.regions.primarySidebar;
  const secondary = projection.regions.secondarySidebar;
  const panel = projection.regions.bottomPanel;
  const position = projection.panelPosition;
  const panelIsColumn = position !== "bottom";
  const primaryActivityVisible = Boolean(
    primaryActivity?.active && !projection.panelMaximized,
  );
  const primaryToolVisible = primary.visible && !primaryActivity?.active;
  const primaryColumnVisible = primaryActivityVisible || primaryToolVisible;
  const primaryBounds = workbenchRegionDragBounds(state, projection, "primarySidebar");
  // With the Tool Region closed, the Connections or Generator activity still
  // draws the column at the Region's requested size, which projection does not
  // count; it takes no more than the Editor can spare.
  const primarySize = primary.effectiveSize > 0
    ? primary.effectiveSize
    : Math.min(state.regions.primarySidebar.requestedSize, primaryBounds.maximum);
  const panelSize = panel.visible ? `${panel.effectiveSize}px` : "0px";
  const panelTrack = panel.visible && !projection.panelMaximized ? "4px" : "0px";
  // A closed Region keeps a sash at the edge it opens from, as a Code-OSS
  // Part does: dragged out past half its minimum, the Region opens. A Region
  // the window has no View for, or one the viewport merely cannot fit, has
  // none.
  const revealable = (region: WorkbenchRegionId) => {
    const projected = projection.regions[region];
    return projected.available && !projected.requestedVisible && !projection.panelMaximized;
  };
  const dispatchTransition = (transition: WorkbenchLayoutTransition) => {
    if (transition.type === "view.reorder") {
      onTransition({
        ...transition,
        toIndex: projectedInsertionIndexToStateIndex(
          state,
          projection,
          transition.view,
          findAssignedRegion(state, transition.view),
          transition.toIndex,
        ),
      });
      return;
    }
    if (transition.type === "view.move" && transition.toIndex !== undefined) {
      // A View dropped back into its own slot among the Views the reader sees
      // stays as it was, collapsed or not, as Code-OSS leaves a pane dropped
      // beside itself, even past Views this context does not show.
      const shown = projection.regions[transition.toRegion].views
        .filter(({ collapsed }) => transition.toRegion !== "bottomPanel" || !collapsed)
        .map(({ id }) => id);
      if (shown.indexOf(transition.view) === transition.toIndex) return;
      onTransition({
        ...transition,
        toIndex: projectedInsertionIndexToStateIndex(
          state,
          projection,
          transition.view,
          transition.toRegion,
          transition.toIndex,
        ),
      });
      return;
    }
    onTransition(transition);
  };
  const beginViewDrag = (
    view: WorkbenchViewId,
    event: ReactPointerEvent<HTMLElement>,
    allowInteractiveTarget?: boolean,
  ) => beginToolViewPointerDrag(event, view, {
    start: (width) => setViewDrag({ view, width }),
    follow: placeDragImage,
    place: setDropPlacement,
    end: () => {
      setViewDrag(null);
      setDropPlacement(null);
    },
    drop: (destination) => dispatchTransition({
      type: "view.move",
      view,
      toRegion: destination.region,
      toIndex: destination.index,
    }),
  }, allowInteractiveTarget);

  const panelRegion = panel.visible && (
    <DockRegion
      region="bottomPanel"
      projection={projection}
      toolDragging={draggedView !== null}
      drop={dropPlacement?.region === "bottomPanel" ? dropPlacement : null}
      renderView={renderView}
      viewResetKey={viewResetKey}
      renderViewActions={renderViewActions}
      onTransition={dispatchTransition}
      onBeginPanelDrag={(event) => beginPanelPositionDrag(
        event,
        position,
        setPanelDragTarget,
        (next) => dispatchTransition({ type: "panel.move", position: next }),
      )}
      onBeginDrag={beginViewDrag}
    />
  );
  const panelSash = panel.visible && !projection.panelMaximized && (
    <DockResizeHandle
      region="bottomPanel"
      panelPosition={position}
      bounds={workbenchRegionDragBounds(state, projection, "bottomPanel")}
      value={panel.effectiveSize}
      defaultSize={defaultWorkbenchRegionSize(state, "bottomPanel")}
      onTransition={onTransition}
    />
  );

  return (
    <main
      className={cx(
        "workspace-shell",
        role === "editor" && "is-editor-window",
        `is-panel-${position}`,
        `is-panel-align-${projection.panelAlignment}`,
        projection.panelMaximized && "is-panel-maximized",
        // Presentation only: the Activity rail joins the Primary card into one
        // connected surface, and closes up as a standalone card without it.
        // An Editor Window has no rail, so its Primary card keeps its frame.
        role !== "editor" && primaryColumnVisible && !projection.panelMaximized && "is-rail-joined",
        draggedView && "is-dragging-tool-view",
        panelDragTarget && "is-moving-panel",
      )}
      style={{
        "--dock-primary-size": `${primaryColumnVisible ? primarySize : 0}px`,
        "--dock-primary-track": primaryColumnVisible ? "4px" : "0px",
        "--dock-secondary-size": `${secondary.visible ? secondary.effectiveSize : 0}px`,
        "--dock-secondary-track": secondary.visible ? "4px" : "0px",
        // The Panel occupies a Shell column or a Shell row, never both.
        "--dock-panel-size": panelIsColumn ? panelSize : "0px",
        "--dock-panel-track": panelIsColumn ? panelTrack : "0px",
        "--dock-stack-panel-size": panelIsColumn ? "0px" : panelSize,
        "--dock-stack-panel-track": panelIsColumn ? "0px" : panelTrack,
      } as React.CSSProperties}
    >
      {activity}
      {primaryActivity && (
        <section
          className="workbench-activity-sidebar is-primarySidebar"
          aria-label={primaryActivity.label}
          data-workbench-primary-activity={primaryActivity.id ?? "connections"}
          hidden={!primaryActivityVisible}
        >
          {primaryActivity.content}
        </section>
      )}
      {primaryToolVisible && (
        <DockRegion
          region="primarySidebar"
          projection={projection}
          toolDragging={draggedView !== null}
          drop={dropPlacement?.region === "primarySidebar" ? dropPlacement : null}
          renderView={renderView}
          viewResetKey={viewResetKey}
          renderViewActions={renderViewActions}
          onTransition={dispatchTransition}
          onBeginDrag={beginViewDrag}
        />
      )}
      {primaryColumnVisible && (
        <DockResizeHandle
          region="primarySidebar"
          panelPosition={position}
          bounds={primaryBounds}
          value={primarySize}
          defaultSize={defaultWorkbenchRegionSize(state, "primarySidebar")}
          // The Connections or Generator activity borrows the column; only the
          // Tool Region itself snaps closed.
          snaps={primaryToolVisible}
          onTransition={dispatchTransition}
        />
      )}
      {!primaryColumnVisible && revealable("primarySidebar") && (
        <DockResizeHandle
          region="primarySidebar"
          panelPosition={position}
          bounds={primaryBounds}
          value={0}
          defaultSize={defaultWorkbenchRegionSize(state, "primarySidebar")}
          revealing
          // Beside a standalone rail the sash sits in a real gap between two
          // cards, so it keeps its grip (Code-OSS `sashHandles.css`).
          grip={role !== "editor"}
          onTransition={dispatchTransition}
        />
      )}
      {panelIsColumn && position === "left" && panelRegion}
      {panelIsColumn && position === "left" && panelSash}
      <div className="workspace-center-stack">
        <div className="workspace-editor-host">{editor}</div>
      </div>
      {!panelIsColumn && panelSash}
      {!panelIsColumn && panelRegion}
      {!panelIsColumn && revealable("bottomPanel") && (
        <DockResizeHandle
          region="bottomPanel"
          panelPosition={position}
          bounds={workbenchRegionDragBounds(state, projection, "bottomPanel")}
          value={0}
          defaultSize={defaultWorkbenchRegionSize(state, "bottomPanel")}
          revealing
          onTransition={onTransition}
        />
      )}
      {panelIsColumn && position === "right" && panelSash}
      {panelIsColumn && position === "right" && panelRegion}
      {secondary.visible && (
        <DockResizeHandle
          region="secondarySidebar"
          panelPosition={position}
          bounds={workbenchRegionDragBounds(state, projection, "secondarySidebar")}
          value={secondary.effectiveSize}
          defaultSize={defaultWorkbenchRegionSize(state, "secondarySidebar")}
          onTransition={dispatchTransition}
        />
      )}
      {revealable("secondarySidebar") && (
        <DockResizeHandle
          region="secondarySidebar"
          panelPosition={position}
          bounds={workbenchRegionDragBounds(state, projection, "secondarySidebar")}
          value={0}
          defaultSize={defaultWorkbenchRegionSize(state, "secondarySidebar")}
          revealing
          onTransition={dispatchTransition}
        />
      )}
      {secondary.visible && (
        <DockRegion
          region="secondarySidebar"
          projection={projection}
          toolDragging={draggedView !== null}
          drop={dropPlacement?.region === "secondarySidebar" ? dropPlacement : null}
          renderView={renderView}
          viewResetKey={viewResetKey}
          renderViewActions={renderViewActions}
          onTransition={dispatchTransition}
          onBeginDrag={beginViewDrag}
        />
      )}
      {draggedView && REGION_ORDER.map((region) => (
        projection.regions[region].visible ? null : (
          <div
            key={region}
            className={cx(
              "workbench-dock-hidden-target",
              `is-${region}`,
              (dropPlacement?.region === region) && "is-drop-target",
            )}
            data-workbench-tool-region={region}
            aria-hidden="true"
          >
            <WorkbenchIcon name={regionIcon(region)} />
          </div>
        )
      ))}
      {panelDragTarget && PANEL_POSITIONS.map((candidate) => (
        <div
          key={candidate}
          className={cx(
            "workbench-panel-drop-target",
            `is-${candidate}`,
            panelDragTarget === candidate && "is-drop-target",
          )}
          aria-hidden="true"
        />
      ))}
      {viewDrag && (
        <ToolViewDragImage
          drag={viewDrag}
          imageRef={dragImageRef}
          pointer={dragPointer}
        />
      )}
    </main>
  );
}

/**
 * The dragged header's image, hanging from the pointer by its top-left corner
 * as Code-OSS's view drag image does (`setDragImage(header, 0, 0)`). It lives
 * on the document body so no Shell track or maximized Panel can hide it, and
 * it takes no pointer events, so hit testing still finds the Region beneath.
 */
function ToolViewDragImage({ drag, imageRef, pointer }: {
  drag: ToolViewDrag;
  imageRef: RefObject<HTMLDivElement | null>;
  /** The pointer's latest position, which the drag keeps current. */
  pointer: RefObject<{ x: number; y: number }>;
}) {
  const { t } = useI18n();
  const meta = VIEW_META[drag.view];
  // Placed where the pointer is on mount; the drag moves it from then on.
  useLayoutEffect(() => {
    const { x, y } = pointer.current;
    imageRef.current?.style.setProperty("transform", `translate3d(${x}px, ${y}px, 0)`);
  }, [imageRef, pointer]);
  return createPortal(
    <div
      ref={imageRef}
      className="workbench-tool-view-drag-image"
      style={{ width: drag.width }}
      aria-hidden="true"
    >
      <WorkbenchIcon name={meta.icon} />
      <span>{t(meta.title)}</span>
    </div>,
    document.body,
  );
}

function findAssignedRegion(
  state: WorkbenchLayoutState,
  view: WorkbenchViewId,
): WorkbenchRegionId {
  const region = REGION_ORDER.find((candidate) => (
    state.regions[candidate].views.includes(view)
  ));
  if (region === undefined) {
    throw new Error(`Workbench View ${view} is not assigned to a Region.`);
  }
  return region;
}

/**
 * Dock insertion geometry only sees contextually available View frames. Map
 * that visible slot back into the complete layout order before dispatching a
 * transition, so unavailable Views retain their placement for the context in
 * which they become available again.
 */
export function projectedInsertionIndexToStateIndex(
  state: WorkbenchLayoutState,
  projection: WorkbenchLayoutProjection,
  draggedView: WorkbenchViewId,
  region: WorkbenchRegionId,
  projectedIndex: number,
): number {
  const stateViews = state.regions[region].views.filter(
    (view) => view !== draggedView,
  );
  const projectedViews = projection.regions[region].views
    .filter(({ id, collapsed }) => (
      id !== draggedView && (region !== "bottomPanel" || !collapsed)
    ))
    .map(({ id }) => id);

  if (
    !Number.isInteger(projectedIndex)
    || projectedIndex < 0
    || projectedIndex > projectedViews.length
  ) {
    // Keep malformed UI input malformed so the pure transition layer rejects
    // it instead of accidentally turning it into a valid placement.
    return projectedIndex < 0 ? projectedIndex : stateViews.length + 1;
  }
  if (projectedIndex < projectedViews.length) {
    return stateViews.indexOf(projectedViews[projectedIndex]);
  }
  if (projectedViews.length === 0) return stateViews.length;
  return stateViews.indexOf(projectedViews[projectedViews.length - 1]) + 1;
}

function DockRegion({
  region,
  projection,
  drop,
  toolDragging,
  renderView,
  viewResetKey,
  renderViewActions,
  onTransition,
  onBeginDrag,
  onBeginPanelDrag,
}: {
  region: WorkbenchRegionId;
  projection: WorkbenchLayoutProjection;
  /** Where a dragged View would land in this Region, if here. */
  drop: ToolViewDropPlacement | null;
  toolDragging: boolean;
  renderView(view: WorkbenchViewId): ReactNode;
  viewResetKey?(view: WorkbenchViewId): string;
  renderViewActions?(view: WorkbenchViewId): ReactNode;
  onTransition(transition: WorkbenchLayoutTransition): void;
  onBeginDrag(
    view: WorkbenchViewId,
    event: ReactPointerEvent<HTMLElement>,
    allowInteractiveTarget?: boolean,
  ): void;
  onBeginPanelDrag?(event: ReactPointerEvent<HTMLElement>): void;
}) {
  const { t } = useI18n();
  const projected = projection.regions[region];
  const tabbed = region === "bottomPanel";
  const visibleViews = tabbed
    ? projected.views
        .filter(({ collapsed }) => !collapsed)
        .map(({ id }) => id)
    : projected.views.map(({ id }) => id);
  const activeView = projected.activeViewId;
  const dropIndex = drop?.index ?? null;
  const dropOverlay = drop?.overlay ?? null;
  const contextualEmpty = !toolDragging && (projected.emptyReason === "inapplicable" || projected.emptyReason === "collapsed");
  const emptyMessage: MessageKey = contextualEmpty
    ? projected.emptyReason === "collapsed" ? "shell.regionToolsHidden" : "shell.regionToolsInapplicable"
    : "shell.emptyRegion";
  const showContextMenu = useContextMenu();
  // Upstream's Panel title menu (panelPart.ts): one menu for the strip and its
  // tabs alike, and focus returns to the Panel's selected tab.
  const openPanelContextMenu = (anchor: ContextMenuAnchor, selectFirst = false) => {
    showContextMenu({
      anchor,
      selectFirst,
      label: t("contextMenu.panelAria"),
      returnFocusTo: () => (
        activeView ? document.getElementById(dockTabId(region, activeView)) : null
      ),
      entries: panelContextMenuEntries({
        projection,
        views: projected.views.map(({ id, collapsed }) => ({
          id,
          label: t(VIEW_META[id].title),
          visible: !collapsed,
        })),
        onTransition,
        t,
      }),
    });
  };

  return (
    <section
      className={cx(
        "workbench-dock-region",
        `is-${region}`,
        tabbed ? "is-tabbed" : "is-stacked",
        visibleViews.length === 0 && "is-empty",
        // A Region with Views to drop beside shows the half it lands in; only
        // the Panel's Tab strip and a Region with none light up whole.
        dropIndex !== null && dropOverlay === null && "is-drop-target",
      )}
      aria-label={t(REGION_META[region].label)}
      data-workbench-tool-region={region}
    >
      {tabbed && visibleViews.length > 0 && (
        <div
          className="workbench-dock-tabs"
          title={t("shell.movePanel")}
          onPointerDown={onBeginPanelDrag}
          onContextMenu={(event) => {
            event.preventDefault();
            openPanelContextMenu(pointerContextMenuAnchor(event));
          }}
        >
          <div
            className="workbench-dock-tabs__tablist"
            role="tablist"
            aria-label={`${t(REGION_META[region].label)} · ${t("shell.toolViews")}`}
          >
            {visibleViews.map((view, index) => (
              <Fragment key={view}>
              {dropIndex === index && (
                <span className="workbench-dock-drop-position" aria-hidden="true" />
              )}
              <div
                className={cx("workbench-dock-tab", activeView === view && "is-active")}
                role="presentation"
              >
                <button
                  id={dockTabId(region, view)}
                  type="button"
                  role="tab"
                  aria-selected={activeView === view}
                  aria-controls={dockPanelId(region, view)}
                  tabIndex={activeView === view ? 0 : -1}
                  className={activeView === view ? "is-active" : ""}
                  data-workbench-dock-tab-view={view}
                  title={t("shell.moveView", { view: t(VIEW_META[view].title) })}
                  onPointerDown={(event) => onBeginDrag(view, event, true)}
                  onClick={(event) => measureUiAction("tool",event.nativeEvent,() => onTransition({ type: "view.reveal", view }))}
                  onKeyDown={(event) => {
                    if (isContextMenuKey(event)) {
                      event.preventDefault();
                      openPanelContextMenu(elementContextMenuAnchor(event.currentTarget), true);
                      return;
                    }
                    const last = visibleViews.length - 1;
                    const next = event.key === "Home"
                      ? 0
                      : event.key === "End"
                        ? last
                        : event.key === "ArrowLeft"
                          ? Math.max(0, index - 1)
                          : event.key === "ArrowRight"
                            ? Math.min(last, index + 1)
                            : null;
                    if (next === null || next === index) return;
                    event.preventDefault();
                    const nextView = visibleViews[next];
                    measureUiAction("tool",event.nativeEvent,() => onTransition({ type: "view.reveal", view: nextView }));
                    window.requestAnimationFrame(() => {
                      document.getElementById(dockTabId(region, nextView))?.focus();
                    });
                  }}
                >
                  <WorkbenchIcon name={VIEW_META[view].icon} />
                  <span>{t(VIEW_META[view].title)}</span>
                </button>
              </div>
              </Fragment>
            ))}
            {dropIndex === visibleViews.length && (
              <span className="workbench-dock-drop-position" aria-hidden="true" />
            )}
          </div>
          <div className="workbench-dock-tabs__actions" role="presentation">
            {activeView && renderViewActions?.(activeView)}
            {activeView && (
              <ViewMoveMenu
                view={activeView}
                region={region}
                orderIndex={visibleViews.indexOf(activeView)}
                orderLength={visibleViews.length}
                onTransition={onTransition}
                triggerIcon="move"
              />
            )}
            <DropdownMenu
              label={t("shell.movePanel")}
              contentClassName="workbench-tool-view-menu"
              trigger={(
                <button
                  type="button"
                  aria-label={t("shell.movePanel")}
                  title={t("shell.movePanel")}
                >
                  <WorkbenchIcon name="more" />
                </button>
              )}
            >
              <DropdownMenuLabel>{t("shell.movePanel")}</DropdownMenuLabel>
              {PANEL_POSITIONS.map((candidate) => (
                <DropdownMenuItem
                  key={candidate}
                  disabled={candidate === projection.panelPosition}
                  onSelect={() => onTransition({
                    type: "panel.move",
                    position: candidate,
                  })}
                >
                  <WorkbenchIcon name={candidate === "bottom" ? "bottomPanel" : candidate === "left" ? "primarySidebar" : "secondarySidebar"} />
                  <span>{t(PANEL_POSITION_LABEL[candidate])}</span>
                </DropdownMenuItem>
              ))}
            </DropdownMenu>
            <button
              type="button"
              className={activeView === "runResult" ? "has-label" : undefined}
              aria-label={t(projection.panelMaximized
                ? "shell.restorePanel"
                : "shell.maximizePanel")}
              aria-pressed={projection.panelMaximized}
              title={t(projection.panelMaximized
                ? "shell.restorePanel"
                : "shell.maximizePanel")}
              disabled={!projection.panelCanMaximize}
              onClick={() => onTransition({ type: "panel.toggleMaximized" })}
            >
              <WorkbenchIcon name={projection.panelMaximized ? "restore" : "maximize"} />
              {activeView === "runResult" && <span>{t(projection.panelMaximized ? "shell.restorePanel" : "shell.maximizePanel")}</span>}
            </button>
            <button
              type="button"
              aria-label={t("shell.closePanel")}
              title={t("shell.closePanel")}
              onClick={() => onTransition({
                type: "region.toggle",
                region: "bottomPanel",
              })}
            >
              <WorkbenchIcon name="close" />
            </button>
          </div>
        </div>
      )}
      <div className="workbench-dock-region__body">
        {visibleViews.length === 0 ? (
          <div
            className="workbench-dock-empty-region"
            data-workbench-empty-region={region}
            data-workbench-empty-reason={projected.emptyReason}
            role="note"
            tabIndex={0}
            aria-label={`${t(REGION_META[region].label)}. ${t(emptyMessage)}`}
          >
            <WorkbenchIcon name={regionIcon(region)} />
            <span>{t(emptyMessage)}</span>
            {contextualEmpty && <button type="button" className="workbench-dock-empty-region__hide"
              onClick={() => onTransition({ type: "region.toggle", region })}>
              {t(REGION_HIDE_LABEL[region])}
            </button>}
          </div>
        ) : (
          projected.views
            .filter(({ collapsed }) => !tabbed || !collapsed)
            .map(({ id: view, collapsed, size }, index, views) => (
              <Fragment key={view}>
                {!tabbed && index > 0 && workbenchStackSashMovable(views, index - 1) && (
                  <DockStackSash
                    region={region}
                    sash={index - 1}
                    views={views}
                    onTransition={onTransition}
                  />
                )}
                <DockViewFrame
                  view={view}
                  region={region}
                  orderIndex={index}
                  orderLength={views.length}
                  collapsed={!tabbed && collapsed}
                  size={size}
                  hidden={tabbed && activeView !== view}
                  actions={renderViewActions?.(view)}
                  onTransition={onTransition}
                  onBeginDrag={onBeginDrag}
                >
                  <WorkbenchSurfaceBoundary surface="tool" resetKey={viewResetKey?.(view) ?? view}>
                    <PerformanceProfiler region="Tools"><ToolViewContent view={view} renderView={renderView} /></PerformanceProfiler>
                  </WorkbenchSurfaceBoundary>
                </DockViewFrame>
              </Fragment>
            ))
        )}
      </div>
      {dropOverlay && (
        <div
          className={cx(
            "workbench-dock-drop-overlay",
            dropOverlay.edge && `is-${dropOverlay.edge}-edge`,
          )}
          style={{
            top: dropOverlay.top,
            left: dropOverlay.left,
            width: dropOverlay.width,
            height: dropOverlay.height,
          }}
          aria-hidden="true"
        />
      )}
    </section>
  );
}

/** Invoke the contribution beneath its boundary, including errors before it returns JSX. */
function ToolViewContent({ view, renderView }: {
  view: WorkbenchViewId;
  renderView(view: WorkbenchViewId): ReactNode;
}) {
  return renderView(view);
}

function DockViewFrame({
  view,
  region,
  orderIndex,
  orderLength,
  collapsed,
  size,
  hidden,
  actions,
  children,
  onTransition,
  onBeginDrag,
}: {
  view: WorkbenchViewId;
  region: WorkbenchRegionId;
  orderIndex: number;
  orderLength: number;
  collapsed: boolean;
  /** Its share of a stacked Side Bar's height. */
  size: number;
  hidden: boolean;
  actions?: ReactNode;
  children: ReactNode;
  onTransition(transition: WorkbenchLayoutTransition): void;
  onBeginDrag(view: WorkbenchViewId, event: ReactPointerEvent<HTMLElement>): void;
}) {
  const { t } = useI18n();
  const meta = VIEW_META[view];
  const bodyId = `workbench-tool-view-${view}`;
  const showContextMenu = useContextMenu();
  const openViewContextMenu = (anchor: ContextMenuAnchor, selectFirst: boolean) => {
    showContextMenu({
      anchor, selectFirst,
      label: t("shell.moveView", { view: t(meta.title) }),
      returnFocusTo: () => document.querySelector(`[data-workbench-tool-view="${view}"] .workbench-tool-view__collapse`),
      entries: [
        { kind: "action", id: "view.toggleCollapsed", label: t(collapsed ? "shell.expandView" : "shell.collapseView", { view: t(meta.title) }),
          run: () => onTransition({ type: "view.toggleCollapsed", view }) },
        { kind: "separator" },
        ...REGION_ORDER.map((target) => ({
          kind: "action" as const, id: `view.move.${target}`,
          label: t("shell.moveViewTo", { view: t(meta.title), region: t(REGION_META[target].label) }),
          enabled: target !== region,
          run: () => onTransition({ type: "view.move", view, toRegion: target }),
        })),
        { kind: "separator" },
        { kind: "action", id: "view.reset", label: t("shell.resetToolLayout"), run: () => onTransition({ type: "reset" }) },
      ],
    });
  };
  if (region === "bottomPanel") {
    return (
      <article
        className={`workbench-tool-view is-${view} is-panel-view`}
        hidden={hidden}
        id={dockPanelId(region, view)}
        role="tabpanel"
        aria-labelledby={dockTabId(region, view)}
        data-workbench-tool-view={view}
      >
        <div id={bodyId} className="workbench-tool-view__body">
          {children}
        </div>
      </article>
    );
  }
  return (
    <article
      className={cx("workbench-tool-view", `is-${view}`, collapsed && "is-collapsed")}
      hidden={hidden}
      data-workbench-tool-view={view}
      // An expanded View grows by its share; flex then hands every View its
      // remembered height and scales them together when the Side Bar does.
      style={{ "--workbench-tool-view-size": size } as CSSProperties}
    >
      <header
        title={t("shell.moveView", { view: t(meta.title) })}
        onPointerDown={(event) => onBeginDrag(view, event)}
        onContextMenu={(event) => {
          event.preventDefault();
          event.stopPropagation();
          openViewContextMenu(pointerContextMenuAnchor(event), false);
        }}
        onKeyDown={(event) => {
          if (!isContextMenuKey(event) || !(event.target instanceof Element)) return;
          event.preventDefault();
          event.stopPropagation();
          openViewContextMenu(elementContextMenuAnchor(event.target), true);
        }}
      >
        <button
          type="button"
          className="workbench-tool-view__collapse"
          aria-controls={bodyId}
          aria-expanded={!collapsed}
          aria-label={t(collapsed ? "shell.expandView" : "shell.collapseView", {
            view: t(meta.title),
          })}
          onClick={() => onTransition({ type: "view.toggleCollapsed", view })}
        >
          <span className={!collapsed ? "is-expanded" : ""}>
            <WorkbenchIcon name="chevron" />
          </span>
        </button>
        <strong>
          <WorkbenchIcon name={meta.icon} />
          <span>{t(meta.title)}</span>
        </strong>
        <small>{t(meta.hint)}</small>
        <div className="workbench-tool-view__actions">
          {actions}
          <ViewMoveMenu
            view={view}
            region={region}
            orderIndex={orderIndex}
            orderLength={orderLength}
            onTransition={onTransition}
          />
        </div>
      </header>
      <div id={bodyId} className="workbench-tool-view__body" hidden={collapsed}>
        {children}
      </div>
    </article>
  );
}

function ViewMoveMenu({
  view,
  region,
  orderIndex,
  orderLength,
  onTransition,
  triggerIcon = "more",
}: {
  view: WorkbenchViewId;
  region: WorkbenchRegionId;
  orderIndex: number;
  orderLength: number;
  onTransition(transition: WorkbenchLayoutTransition): void;
  triggerIcon?: WorkbenchIconName;
}) {
  const { t } = useI18n();
  const meta = VIEW_META[view];
  const label = t("shell.moveView", { view: t(meta.title) });
  return (
    <DropdownMenu
      label={label}
      contentClassName="workbench-tool-view-menu"
      trigger={(
        <button type="button" aria-label={label} title={label}>
          <WorkbenchIcon name={triggerIcon} />
        </button>
      )}
    >
      <DropdownMenuLabel>{label}</DropdownMenuLabel>
      <DropdownMenuItem
        disabled={orderIndex === 0}
        onSelect={() => onTransition({
          type: "view.reorder",
          view,
          toIndex: orderIndex - 1,
        })}
      >
        <span className="workbench-tool-view-menu__direction is-up">
          <WorkbenchIcon name="chevron" />
        </span>
        <span>{t("shell.moveViewEarlier", { view: t(meta.title) })}</span>
      </DropdownMenuItem>
      <DropdownMenuItem
        disabled={orderIndex >= orderLength - 1}
        onSelect={() => onTransition({
          type: "view.reorder",
          view,
          toIndex: orderIndex + 1,
        })}
      >
        <span className="workbench-tool-view-menu__direction is-down">
          <WorkbenchIcon name="chevron" />
        </span>
        <span>{t("shell.moveViewLater", { view: t(meta.title) })}</span>
      </DropdownMenuItem>
      <DropdownMenuSeparator className="workbench-tool-view-menu__separator" />
      {REGION_ORDER.map((target) => (
        <DropdownMenuItem
          key={target}
          disabled={target === region}
          onSelect={() => onTransition({
            type: "view.move",
            view,
            toRegion: target,
          })}
        >
          <WorkbenchIcon name={regionIcon(target)} />
          <span>{t("shell.moveViewTo", {
            view: t(meta.title),
            region: t(REGION_META[target].label),
          })}</span>
        </DropdownMenuItem>
      ))}
      <DropdownMenuSeparator className="workbench-tool-view-menu__separator" />
      <DropdownMenuItem onSelect={() => onTransition({ type: "reset" })}>
        <WorkbenchIcon name="refresh" />
        <span>{t("shell.resetToolLayout")}</span>
      </DropdownMenuItem>
    </DropdownMenu>
  );
}

/**
 * Which pointer axis a Region's sash tracks, and whether moving along the
 * positive direction of that axis grows or shrinks the Region. A Panel docked
 * left grows to the right; docked right or bottom it grows the other way.
 */
export function dockSashGeometry(
  region: WorkbenchRegionId,
  panelPosition: WorkbenchPanelPosition,
): { readonly axis: "x" | "y"; readonly grow: 1 | -1 } {
  if (region === "primarySidebar") return { axis: "x", grow: 1 };
  if (region === "secondarySidebar") return { axis: "x", grow: -1 };
  if (panelPosition === "left") return { axis: "x", grow: 1 };
  if (panelPosition === "right") return { axis: "x", grow: -1 };
  return { axis: "y", grow: -1 };
}

function DockResizeHandle({
  region,
  panelPosition,
  bounds,
  value,
  defaultSize,
  revealing = false,
  snaps = true,
  grip = !revealing,
  onTransition,
}: {
  region: WorkbenchRegionId;
  panelPosition: WorkbenchPanelPosition;
  /** The finite range this drag may take the Region through. */
  bounds: WorkbenchSizeBounds;
  value: number;
  /** Where a double-click returns the Region. */
  defaultSize: number;
  /** The Region is closed: dragging out from its edge opens it. */
  revealing?: boolean;
  /** Dragging below half the minimum closes the Region. */
  snaps?: boolean;
  grip?: boolean;
  onTransition(transition: WorkbenchLayoutTransition): void;
}) {
  const { t } = useI18n();
  const { axis, grow } = dockSashGeometry(region, panelPosition);
  const resize = (next: number) => onTransition({
    type: "region.resize",
    region,
    requestedSize: clamp(Math.round(next), bounds.minimum, bounds.maximum),
  });
  // At the end of its travel the sash names the one direction left, as
  // Code-OSS's does (`SashState.AtMinimum/AtMaximum`): a Region at its
  // maximum can only shrink, and one that does not snap closed can only grow
  // from its minimum. `toward` is that direction along the axis, or 0.
  const toward = (size: number) => size >= bounds.maximum
    ? -grow
    : !snaps && size <= bounds.minimum ? grow : 0;
  const axisCursor: SashDragCursor = axis === "y" ? "row-resize" : "col-resize";
  const travelCursor = (size: number): SashDragCursor => {
    const direction = toward(size);
    if (direction === 0) return axisCursor;
    return axis === "y"
      ? direction > 0 ? "s-resize" : "n-resize"
      : direction > 0 ? "e-resize" : "w-resize";
  };
  const stopped = revealing || toward(value) === 0
    ? null
    : toward(value) > 0 ? "is-at-minimum" : "is-at-maximum";
  const className = cx(
    "workbench-dock-resizer",
    `is-${region}`,
    axis === "y" ? "is-horizontal" : "is-vertical",
    revealing && "is-revealing",
    stopped,
  );
  const onPointerDown = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;
    event.preventDefault();
    const closeBelow = snaps || revealing ? workbenchRegionSnapSize(bounds) : Number.NEGATIVE_INFINITY;
    const from = revealing ? 0 : value;
    let open = !revealing;
    beginSashDrag({
      pointerId: event.pointerId,
      start: axis === "y" ? event.clientY : event.clientX,
      axis,
      sash: event.currentTarget,
      onMove: (delta) => {
        const requested = from + delta * grow;
        // Code-OSS snap: past half the minimum the Region closes, and back
        // over it the Region opens again, all within the one drag.
        const opens = requested >= closeBelow;
        if (opens !== open) {
          open = opens;
          onTransition({ type: "region.toggle", region });
        }
        setSashDragCursor(open ? travelCursor(requested) : axisCursor);
        if (open) resize(requested);
      },
    });
    if (!revealing) setSashDragCursor(travelCursor(value));
  };
  if (revealing) {
    // Pointer only: the title bar's layout controls and the View menus open a
    // Region from the keyboard, so a closed edge adds no tab stop.
    return (
      <div className={className} aria-hidden="true" onPointerDown={onPointerDown}>
        {grip && <span />}
      </div>
    );
  }
  return (
    <div
      className={className}
      role="separator"
      aria-label={t(REGION_META[region].resize)}
      aria-orientation={axis === "y" ? "horizontal" : "vertical"}
      aria-valuemin={bounds.minimum}
      aria-valuemax={bounds.maximum}
      aria-valuenow={Math.round(value)}
      tabIndex={0}
      onPointerDown={onPointerDown}
      onDoubleClick={() => resize(defaultSize)}
      onKeyDown={(event) => {
        // Arrow keys read as screen directions: the key that points away from
        // the Region grows it, whichever edge the Region is docked against.
        const positive = axis === "y" ? "ArrowDown" : "ArrowRight";
        const negative = axis === "y" ? "ArrowUp" : "ArrowLeft";
        if (event.key === "Home") {
          event.preventDefault();
          resize(bounds.minimum);
          return;
        }
        if (event.key === "End") {
          event.preventDefault();
          resize(bounds.maximum);
          return;
        }
        if (event.key !== positive && event.key !== negative) return;
        event.preventDefault();
        resize(value + (event.key === positive ? 1 : -1) * 12 * grow);
      }}
    >{grip && <span />}</div>
  );
}

/**
 * The sash between two stacked Views of a Side Bar, as a Code-OSS pane sash
 * behaves (ADR-0174). It measures the stack when a drag starts and moves the
 * boundary through every View in turn (`resizeWorkbenchViewStack`), so a View
 * that reaches its minimum hands the rest of the drag to the next one. A
 * double-click shares the nearest expanded Views' height equally. What it
 * remembers is every expanded View's height, read back as its share.
 */
function DockStackSash({
  region,
  sash,
  views,
  onTransition,
}: {
  region: WorkbenchRegionId;
  /** The sash stands below `views[sash]`. */
  sash: number;
  views: readonly ProjectedWorkbenchView[];
  onTransition(transition: WorkbenchLayoutTransition): void;
}) {
  const { t } = useI18n();
  const above = views[sash]!;
  const below = views[sash + 1]!;
  const expanded = views.filter(({ collapsed }) => !collapsed);
  const share = (stack: readonly ProjectedWorkbenchView[]) => stack
    .reduce((total, view) => total + (view.collapsed ? 0 : view.size), 0);
  const position = Math.round((share(views.slice(0, sash + 1)) / Math.max(1, share(expanded))) * 100);
  const measure = (element: HTMLElement): WorkbenchStackItem[] | null => {
    const frames = [...(element.parentElement?.children ?? [])]
      .filter((child): child is HTMLElement => (
        child instanceof HTMLElement && child.dataset.workbenchToolView !== undefined
      ));
    if (frames.length !== views.length) return null;
    return workbenchStackItems(frames.map((frame, index) => ({
      size: frame.getBoundingClientRect().height,
      collapsed: views[index]!.collapsed,
    })));
  };
  const commit = (sizes: readonly number[]) => {
    const next: Partial<Record<WorkbenchViewId, number>> = {};
    views.forEach((view, index) => {
      if (!view.collapsed) next[view.id] = Math.max(1, Math.round(sizes[index]!));
    });
    onTransition({ type: "region.resizeViews", region, sizes: next });
  };
  const move = (element: HTMLElement, delta: number) => {
    const items = measure(element);
    if (items) commit(resizeWorkbenchViewStack(items, sash, delta));
  };
  return (
    <div
      className="workbench-dock-stack-sash"
      role="separator"
      aria-label={t("shell.resizeStackedViews", {
        above: t(VIEW_META[above.id].title),
        below: t(VIEW_META[below.id].title),
      })}
      aria-orientation="horizontal"
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={position}
      tabIndex={0}
      onPointerDown={(event) => {
        if (event.button !== 0) return;
        event.preventDefault();
        const items = measure(event.currentTarget);
        if (!items) return;
        beginSashDrag({
          pointerId: event.pointerId,
          start: event.clientY,
          axis: "y",
          sash: event.currentTarget,
          onMove: (delta) => commit(resizeWorkbenchViewStack(items, sash, delta)),
        });
      }}
      onDoubleClick={(event) => {
        const items = measure(event.currentTarget);
        if (items) commit(equalizeWorkbenchViewStack(items, sash));
      }}
      onKeyDown={(event) => {
        const delta = event.key === "ArrowDown" ? 12
          : event.key === "ArrowUp" ? -12
            : event.key === "End" ? Number.MAX_SAFE_INTEGER
              : event.key === "Home" ? -Number.MAX_SAFE_INTEGER
                : null;
        if (delta === null) return;
        event.preventDefault();
        move(event.currentTarget, delta);
      }}
    />
  );
}

/**
 * Edge zones that mirror the `.workbench-dock-hidden-target` rectangles in
 * styles.css. They must move together: 4px Shell inset + a 44px Activity rail
 * card (a 36px action column in an 8px lane) ahead of a 44px target, and a 44px
 * target inset by the 4px Shell gutter from the trailing edge or the bottom.
 */
// Shell padding, the rail's column and lane, the 4px gap a closed-up rail
// leaves before the next card (the Primary card is hidden whenever this zone
// is consulted), and the hidden target's own width.
const HIDDEN_TARGET_LEADING_ZONE = 4 + 36 + 8 + 4 + 44;
const HIDDEN_TARGET_TRAILING_ZONE = 4 + 44;
const HIDDEN_TARGET_BOTTOM_ZONE = 4 + 44 + 4;

/**
 * Fraction of the Shell that each edge claims while the Panel is being moved.
 * Matching the upstream editor drop target, the middle is a dead zone that
 * resolves to the Panel's current placement rather than an accidental move.
 */
const PANEL_EDGE_THRESHOLD = 0.28;

/** Resolve a pointer position inside the Shell to a Panel placement. */
export function panelPositionAt(
  bounds: { left: number; top: number; width: number; height: number },
  x: number,
  y: number,
  current: WorkbenchPanelPosition,
): WorkbenchPanelPosition {
  const offsetX = (x - bounds.left) / bounds.width;
  const offsetY = (y - bounds.top) / bounds.height;
  if (offsetY > 1 - PANEL_EDGE_THRESHOLD) return "bottom";
  if (offsetX < PANEL_EDGE_THRESHOLD) return "left";
  if (offsetX > 1 - PANEL_EDGE_THRESHOLD) return "right";
  return current;
}

/**
 * Dragging the Panel's own tab strip repositions the whole Region, which is a
 * different gesture from dragging a Tool View header out of it. Both share the
 * 5px activation threshold so a click on empty strip still does nothing.
 */
function beginPanelPositionDrag(
  event: ReactPointerEvent<HTMLElement>,
  current: WorkbenchPanelPosition,
  setTarget: (position: WorkbenchPanelPosition | null) => void,
  move: (position: WorkbenchPanelPosition) => void,
) {
  if (event.button !== 0) return;
  if ((event.target as HTMLElement).closest("button")) return;
  event.preventDefault();
  const pointerId = event.pointerId;
  const startX = event.clientX;
  const startY = event.clientY;
  let active = false;
  let target: WorkbenchPanelPosition | null = null;
  const resolve = (x: number, y: number): WorkbenchPanelPosition | null => {
    const shell = document.querySelector<HTMLElement>(".workspace-shell");
    if (!shell) return null;
    return panelPositionAt(shell.getBoundingClientRect(), x, y, current);
  };
  const onMove = (moveEvent: PointerEvent) => {
    if (moveEvent.pointerId !== pointerId) return;
    if (!active && Math.hypot(
      moveEvent.clientX - startX,
      moveEvent.clientY - startY,
    ) >= 5) {
      active = true;
    }
    if (!active) return;
    target = resolve(moveEvent.clientX, moveEvent.clientY);
    setTarget(target);
  };
  const cleanup = () => {
    window.removeEventListener("pointermove", onMove);
    window.removeEventListener("pointerup", onUp);
    window.removeEventListener("pointercancel", onCancel);
    window.removeEventListener("blur", cleanup);
    window.removeEventListener("keydown", onKeyDown);
    setTarget(null);
  };
  const onUp = (up: PointerEvent) => {
    if (up.pointerId !== pointerId) return;
    const destination = active ? resolve(up.clientX, up.clientY) : null;
    cleanup();
    if (destination !== null && destination !== current) move(destination);
  };
  const onCancel = (cancel: PointerEvent) => {
    if (cancel.pointerId !== pointerId) return;
    cleanup();
  };
  const onKeyDown = (key: KeyboardEvent) => {
    if (key.key !== "Escape") return;
    key.preventDefault();
    active = false;
    cleanup();
  };
  window.addEventListener("pointermove", onMove);
  window.addEventListener("pointerup", onUp);
  window.addEventListener("pointercancel", onCancel);
  window.addEventListener("blur", cleanup);
  window.addEventListener("keydown", onKeyDown);
}

interface ToolViewDragHandlers {
  /** The pointer passed the drag threshold; the header's image keeps `width`. */
  start(width: number): void;
  /** Where the pointer is, on every move of a started drag. */
  follow(x: number, y: number): void;
  /** Where the View would land now, each time that changes. */
  place(placement: ToolViewDropPlacement | null): void;
  end(): void;
  drop(placement: ToolViewDropPlacement): void;
}

function beginToolViewPointerDrag(
  event: ReactPointerEvent<HTMLElement>,
  view: WorkbenchViewId,
  handlers: ToolViewDragHandlers,
  allowInteractiveTarget = false,
) {
  if (
    event.button !== 0
    || (!allowInteractiveTarget && (event.target as HTMLElement).closest("button"))
  ) return;
  if (!allowInteractiveTarget) event.preventDefault();
  const pointerId = event.pointerId;
  const captureTarget = event.currentTarget;
  captureTarget.setPointerCapture?.(pointerId);
  const startX = event.clientX;
  const startY = event.clientY;
  let active = false;
  let releaseCursor: (() => void) | null = null;
  // Remembered across moves so the sticky band in dockInsertionIndex has a
  // previous slot to hold on to.
  let placement: ToolViewDropPlacement | null = null;
  const placementAt = (x: number, y: number): ToolViewDropPlacement | null => {
    const regionElement = document.elementFromPoint(x, y)
      ?.closest<HTMLElement>("[data-workbench-tool-region]");
    const value = regionElement?.dataset.workbenchToolRegion;
    const region = value === "primarySidebar"
      || value === "secondarySidebar"
      || value === "bottomPanel"
      ? value
      : null;
    if (region !== null && regionElement) {
      const previousIndex = placement?.region === region ? placement.index : null;
      return region === "bottomPanel"
        ? { region, index: dockTabInsertionIndex(regionElement, view, x, previousIndex) }
        : stackedViewDropPlacement(regionElement, region, view, y, previousIndex);
    }

    // React may not have painted the visual empty-Region target before a fast
    // pointer gesture reaches the edge. Keep hit testing deterministic by
    // recognizing the same bounded edge zones directly from Shell geometry.
    const shell = document.querySelector<HTMLElement>(".workspace-shell");
    if (!shell) return null;
    const bounds = shell.getBoundingClientRect();
    const regionMounted = (candidate: WorkbenchRegionId) => document.querySelector(
      `[data-workbench-tool-region="${candidate}"]`,
    ) !== null;
    if (!regionMounted("bottomPanel") && y >= bounds.bottom - HIDDEN_TARGET_BOTTOM_ZONE) {
      return { region: "bottomPanel", index: 0 };
    }
    if (!regionMounted("primarySidebar") && x <= bounds.left + HIDDEN_TARGET_LEADING_ZONE) {
      return { region: "primarySidebar", index: 0 };
    }
    if (!regionMounted("secondarySidebar") && x >= bounds.right - HIDDEN_TARGET_TRAILING_ZONE) {
      return { region: "secondarySidebar", index: 0 };
    }
    return null;
  };
  const onMove = (moveEvent: PointerEvent) => {
    if (moveEvent.pointerId !== pointerId) return;
    if (!active && Math.hypot(
      moveEvent.clientX - startX,
      moveEvent.clientY - startY,
    ) >= 5) {
      active = true;
      // Until release the whole document shows the grabbing hand and selects
      // nothing, as a sash drag holds its cursor.
      releaseCursor = holdDocumentDragCursor("grabbing");
      handlers.start(captureTarget.getBoundingClientRect().width);
    }
    if (!active) return;
    handlers.follow(moveEvent.clientX, moveEvent.clientY);
    const next = placementAt(moveEvent.clientX, moveEvent.clientY);
    if (!sameDropPlacement(next, placement)) handlers.place(next);
    placement = next;
  };
  const cleanup = () => {
    window.removeEventListener("pointermove", onMove);
    window.removeEventListener("pointerup", onUp);
    window.removeEventListener("pointercancel", onCancel);
    window.removeEventListener("blur", cleanup);
    window.removeEventListener("keydown", onKeyDown);
    if (captureTarget.hasPointerCapture?.(pointerId)) {
      captureTarget.releasePointerCapture(pointerId);
    }
    releaseCursor?.();
    releaseCursor = null;
    handlers.end();
  };
  const onUp = (up: PointerEvent) => {
    if (up.pointerId !== pointerId) return;
    const destination = active ? placementAt(up.clientX, up.clientY) : null;
    cleanup();
    if (destination) handlers.drop(destination);
  };
  const onCancel = (cancel: PointerEvent) => {
    if (cancel.pointerId !== pointerId) return;
    cleanup();
  };
  const onKeyDown = (key: KeyboardEvent) => {
    if (key.key !== "Escape") return;
    key.preventDefault();
    cleanup();
  };
  window.addEventListener("pointermove", onMove);
  window.addEventListener("pointerup", onUp);
  window.addEventListener("pointercancel", onCancel);
  window.addEventListener("blur", cleanup);
  window.addEventListener("keydown", onKeyDown);
}

function sameDropPlacement(
  next: ToolViewDropPlacement | null,
  current: ToolViewDropPlacement | null,
): boolean {
  if (next === null || current === null) return next === current;
  const a = next.overlay;
  const b = current.overlay;
  return next.region === current.region
    && next.index === current.index
    && (a === b || (
      a !== undefined && b !== undefined
      && a.top === b.top && a.left === b.left && a.width === b.width
      && a.height === b.height && a.edge === b.edge
    ));
}

/** The slot between the Panel's Tool Tabs nearest the pointer. */
function dockTabInsertionIndex(
  regionElement: HTMLElement,
  draggedView: WorkbenchViewId,
  x: number,
  previousIndex: number | null,
): number {
  const tabs = [...regionElement.querySelectorAll<HTMLElement>("[data-workbench-dock-tab-view]")]
    .filter((tab) => tab.dataset.workbenchDockTabView !== draggedView && !tab.hidden);
  return dockInsertionIndex(x, tabs.map((tab) => {
    const bounds = tab.getBoundingClientRect();
    return { start: bounds.left, end: bounds.right };
  }), previousIndex);
}

/**
 * Where a View dragged over a Side Bar lands, read from the frames of the
 * Views it holds (`dockStackDrop`), with the overlay placed inside the Region.
 * A Region without a View to drop beside takes it whole.
 */
function stackedViewDropPlacement(
  regionElement: HTMLElement,
  region: WorkbenchRegionId,
  draggedView: WorkbenchViewId,
  y: number,
  previousIndex: number | null,
): ToolViewDropPlacement | null {
  const frames = [...regionElement.querySelectorAll<HTMLElement>("[data-workbench-tool-view]")]
    .filter((frame) => !frame.hidden);
  if (frames.length === 0) return { region, index: 0 };
  const boxes = frames.map((frame) => frame.getBoundingClientRect());
  const body = regionElement.querySelector<HTMLElement>(".workbench-dock-region__body");
  const drop = dockStackDrop(
    y,
    frames.map((frame, index) => ({
      view: frame.dataset.workbenchToolView ?? "",
      start: boxes[index]!.top,
      end: boxes[index]!.bottom,
    })),
    draggedView,
    previousIndex,
    (body ?? regionElement).getBoundingClientRect().bottom,
  );
  if (drop === null) return null;
  const regionBox = regionElement.getBoundingClientRect();
  return {
    region,
    index: drop.index,
    overlay: {
      top: drop.start - regionBox.top - regionElement.clientTop,
      left: boxes[0]!.left - regionBox.left - regionElement.clientLeft,
      width: boxes[0]!.width,
      height: drop.end - drop.start,
      edge: drop.edge === "start" ? "top" : drop.edge === "end" ? "bottom" : null,
    },
  };
}

export interface DockStackFrame {
  /** The View the frame draws. */
  readonly view: string;
  readonly start: number;
  readonly end: number;
}

export interface DockStackDrop {
  /** The slot among the other Views, as `view.move` takes it. */
  readonly index: number;
  /** The stretch of the stack that shows the drop. */
  readonly start: number;
  readonly end: number;
  /** The edge a View no taller than its header marks; otherwise none. */
  readonly edge: "start" | "end" | null;
}

/**
 * A View no taller than this (its header and Code-OSS's 3px of slack) cannot
 * show a half, so it is covered whole and the edge the drop takes is marked.
 */
const DOCK_DROP_EDGE_LIMIT = WORKBENCH_STACKED_VIEW_HEADER_SIZE + 3;

/**
 * Where a View dragged along a stack of View frames lands and the stretch
 * that shows it, after Code-OSS's `ViewPaneDropOverlay`: the half of the View
 * under the pointer on the side the dragged View takes; the whole of a View
 * no taller than its header, with that edge marked; or the free space below
 * the last View. The slot itself is `dockInsertionIndex`'s, committing in a
 * neighbour's leading or trailing 40% and holding through its middle
 * (ADR-0037). Over the dragged View's own frame there is no drop at all.
 */
export function dockStackDrop(
  coordinate: number,
  frames: readonly DockStackFrame[],
  draggedView: string,
  previousIndex: number | null,
  stackEnd: number,
): DockStackDrop | null {
  const own = frames.find(({ view }) => view === draggedView);
  if (own && coordinate >= own.start && coordinate < own.end) return null;
  const others = frames.filter(({ view }) => view !== draggedView);
  const index = dockInsertionIndex(coordinate, others, previousIndex);
  const lastEnd = Math.max(...frames.map(({ end }) => end));
  if (index === others.length && coordinate >= lastEnd && stackEnd > lastEnd) {
    return { index, start: lastEnd, end: stackEnd, edge: null };
  }
  const over = others.findIndex(({ start, end }) => coordinate >= start && coordinate < end);
  const beside = over >= 0 ? over : Math.min(index, others.length - 1);
  const frame = others[beside];
  if (frame === undefined) return null;
  const before = index <= beside;
  if (frame.end - frame.start <= DOCK_DROP_EDGE_LIMIT) {
    return { index, start: frame.start, end: frame.end, edge: before ? "start" : "end" };
  }
  const middle = (frame.start + frame.end) / 2;
  return before
    ? { index, start: frame.start, end: middle, edge: null }
    : { index, start: middle, end: frame.end, edge: null };
}

export interface DockItemSpan {
  readonly start: number;
  readonly end: number;
}

/**
 * Fraction of an item that commits the insertion to its leading or trailing
 * side. The middle band between the two is sticky: it keeps whatever slot was
 * already chosen so a pointer resting near a midpoint does not flip the
 * indicator back and forth every frame.
 */
const DOCK_INSERTION_COMMIT = 0.4;

export function dockInsertionIndex(
  coordinate: number,
  items: readonly DockItemSpan[],
  previousIndex: number | null = null,
): number {
  for (let index = 0; index < items.length; index += 1) {
    const { start, end } = items[index];
    const size = end - start;
    if (coordinate >= end) continue;
    if (size <= 0) return index;
    if (coordinate < start) return index;
    if (coordinate < start + size * DOCK_INSERTION_COMMIT) return index;
    if (coordinate > end - size * DOCK_INSERTION_COMMIT) return index + 1;
    // Inside the sticky band: hold the neighbouring slot we already had.
    return previousIndex === index || previousIndex === index + 1
      ? previousIndex
      : coordinate < start + size / 2
        ? index
        : index + 1;
  }
  return items.length;
}

function dockTabId(region: WorkbenchRegionId, view: WorkbenchViewId): string {
  return `workbench-dock-tab-${region}-${view}`;
}

function dockPanelId(region: WorkbenchRegionId, view: WorkbenchViewId): string {
  return `workbench-dock-panel-${region}-${view}`;
}

function regionIcon(region: WorkbenchRegionId): WorkbenchIconName {
  if (region === "primarySidebar") return "primarySidebar";
  if (region === "secondarySidebar") return "secondarySidebar";
  return "bottomPanel";
}

function clamp(value: number, minimum: number, maximum: number): number {
  return Math.min(maximum, Math.max(minimum, value));
}
