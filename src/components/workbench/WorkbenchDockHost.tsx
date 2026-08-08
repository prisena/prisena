import {
  Fragment,
  useState,
  type PointerEvent as ReactPointerEvent,
  type ReactNode,
} from "react";
import { useI18n, type MessageKey } from "../../i18n";
import {
  WORKBENCH_REGION_SIZE_BOUNDS,
  type WorkbenchLayoutProjection,
  type WorkbenchLayoutState,
  type WorkbenchLayoutTransition,
  type WorkbenchRegionId,
  type WorkbenchViewId,
} from "../../workbenchLayout";
import {
  DropdownMenu,
  DropdownMenuItem,
  DropdownMenuLabel,
} from "../overlays/DropdownMenu";
import { WorkbenchIcon, type WorkbenchIconName } from "../primitives/WorkbenchIcon";

interface WorkbenchDockHostProps {
  state: WorkbenchLayoutState;
  projection: WorkbenchLayoutProjection;
  activity: ReactNode;
  editor: ReactNode;
  renderView(view: WorkbenchViewId): ReactNode;
  renderViewActions?(view: WorkbenchViewId): ReactNode;
  onTransition(transition: WorkbenchLayoutTransition): void;
}

interface ToolViewDropPlacement {
  readonly region: WorkbenchRegionId;
  readonly index: number;
}

const REGION_ORDER = [
  "primarySidebar",
  "secondarySidebar",
  "bottomPanel",
] as const satisfies readonly WorkbenchRegionId[];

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
  evidence: {
    title: "shell.evidenceView",
    hint: "shell.evidenceHint",
    icon: "evidence",
  },
  queryResults: {
    title: "shell.queryResultsView",
    hint: "shell.queryResultsHint",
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
  activity,
  editor,
  renderView,
  renderViewActions,
  onTransition,
}: WorkbenchDockHostProps) {
  const [draggedView, setDraggedView] = useState<WorkbenchViewId | null>(null);
  const [dropPlacement, setDropPlacement] = useState<ToolViewDropPlacement | null>(null);
  const primary = projection.regions.primarySidebar;
  const secondary = projection.regions.secondarySidebar;
  const panel = projection.regions.bottomPanel;

  return (
    <main
      className={`workspace-shell ${draggedView ? "is-dragging-tool-view" : ""}`}
      style={{
        "--dock-primary-size": `${primary.visible ? primary.effectiveSize : 0}px`,
        "--dock-primary-track": primary.visible ? "6px" : "0px",
        "--dock-secondary-size": `${secondary.visible ? secondary.effectiveSize : 0}px`,
        "--dock-secondary-track": secondary.visible ? "6px" : "0px",
        "--dock-panel-size": `${panel.visible ? panel.effectiveSize : 0}px`,
        "--dock-panel-track": panel.visible ? "6px" : "0px",
      } as React.CSSProperties}
    >
      {activity}
      {primary.visible && (
        <DockRegion
          region="primarySidebar"
          state={state}
          projection={projection}
          dropIndex={dropPlacement?.region === "primarySidebar" ? dropPlacement.index : null}
          renderView={renderView}
          renderViewActions={renderViewActions}
          onTransition={onTransition}
          onBeginDrag={(view, event) => beginToolViewPointerDrag(
            event,
            view,
            setDraggedView,
            setDropPlacement,
            (destination) => onTransition({
              type: "view.move",
              view,
              toRegion: destination.region,
              toIndex: destination.index,
            }),
          )}
        />
      )}
      {primary.visible && (
        <DockResizeHandle
          region="primarySidebar"
          value={primary.effectiveSize}
          onTransition={onTransition}
        />
      )}
      <div className="workspace-center-stack">
        <div className="workspace-editor-host">{editor}</div>
        {panel.visible && (
          <DockResizeHandle
            region="bottomPanel"
            value={panel.effectiveSize}
            onTransition={onTransition}
          />
        )}
        {panel.visible && (
          <DockRegion
            region="bottomPanel"
            state={state}
            projection={projection}
            dropIndex={dropPlacement?.region === "bottomPanel" ? dropPlacement.index : null}
            renderView={renderView}
            renderViewActions={renderViewActions}
            onTransition={onTransition}
            onBeginDrag={(view, event) => beginToolViewPointerDrag(
              event,
              view,
              setDraggedView,
              setDropPlacement,
              (destination) => onTransition({
                type: "view.move",
                view,
                toRegion: destination.region,
                toIndex: destination.index,
              }),
            )}
          />
        )}
      </div>
      {secondary.visible && (
        <DockResizeHandle
          region="secondarySidebar"
          value={secondary.effectiveSize}
          onTransition={onTransition}
        />
      )}
      {secondary.visible && (
        <DockRegion
          region="secondarySidebar"
          state={state}
          projection={projection}
          dropIndex={dropPlacement?.region === "secondarySidebar" ? dropPlacement.index : null}
          renderView={renderView}
          renderViewActions={renderViewActions}
          onTransition={onTransition}
          onBeginDrag={(view, event) => beginToolViewPointerDrag(
            event,
            view,
            setDraggedView,
            setDropPlacement,
            (destination) => onTransition({
              type: "view.move",
              view,
              toRegion: destination.region,
              toIndex: destination.index,
            }),
          )}
        />
      )}
      {draggedView && REGION_ORDER.map((region) => (
        projection.regions[region].visible ? null : (
          <div
            key={region}
            className={`workbench-dock-hidden-target is-${region} ${
              dropPlacement?.region === region ? "is-drop-target" : ""
            }`}
            data-workbench-tool-region={region}
            aria-hidden="true"
          >
            <WorkbenchIcon name={regionIcon(region)} />
          </div>
        )
      ))}
    </main>
  );
}

function DockRegion({
  region,
  state,
  projection,
  dropIndex,
  renderView,
  renderViewActions,
  onTransition,
  onBeginDrag,
}: {
  region: WorkbenchRegionId;
  state: WorkbenchLayoutState;
  projection: WorkbenchLayoutProjection;
  dropIndex: number | null;
  renderView(view: WorkbenchViewId): ReactNode;
  renderViewActions?(view: WorkbenchViewId): ReactNode;
  onTransition(transition: WorkbenchLayoutTransition): void;
  onBeginDrag(view: WorkbenchViewId, event: ReactPointerEvent<HTMLElement>): void;
}) {
  const { t } = useI18n();
  const projected = projection.regions[region];
  const regionState = state.regions[region];
  const tabbed = region === "bottomPanel";
  const visibleViews = tabbed
    ? regionState.views.filter((view) => !state.collapsedViews.includes(view))
    : regionState.views;
  const activeView = regionState.activeViewId
    && visibleViews.includes(regionState.activeViewId)
    ? regionState.activeViewId
    : visibleViews[0] ?? null;

  return (
    <section
      className={`workbench-dock-region is-${region} ${tabbed ? "is-tabbed" : "is-stacked"} ${dropIndex !== null ? "is-drop-target" : ""}`}
      aria-label={t(REGION_META[region].label)}
      data-workbench-tool-region={region}
    >
      {tabbed && visibleViews.length > 0 && (
        <div
          className="workbench-dock-tabs"
          role="tablist"
          aria-label={`${t(REGION_META[region].label)} · ${t("shell.toolViews")}`}
        >
          {visibleViews.map((view, index) => (
            <Fragment key={view}>
            {dropIndex === index && (
              <span className="workbench-dock-drop-position" aria-hidden="true" />
            )}
            <button
              id={dockTabId(region, view)}
              type="button"
              role="tab"
              aria-selected={activeView === view}
              aria-controls={dockPanelId(region, view)}
              tabIndex={activeView === view ? 0 : -1}
              className={activeView === view ? "is-active" : ""}
              data-workbench-dock-tab-view={view}
              onClick={() => onTransition({ type: "view.reveal", view })}
              onKeyDown={(event) => {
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
                onTransition({ type: "view.reveal", view: nextView });
                window.requestAnimationFrame(() => {
                  document.getElementById(dockTabId(region, nextView))?.focus();
                });
              }}
            >
              <WorkbenchIcon name={VIEW_META[view].icon} />
              <span>{t(VIEW_META[view].title)}</span>
            </button>
            </Fragment>
          ))}
          {dropIndex === visibleViews.length && (
            <span className="workbench-dock-drop-position" aria-hidden="true" />
          )}
        </div>
      )}
      <div className="workbench-dock-region__body">
        {projected.views.length === 0 ? (
          <div
            className="workbench-dock-empty-region"
            data-workbench-empty-region={region}
            role="note"
            tabIndex={0}
            aria-label={`${t(REGION_META[region].label)}. ${t("shell.emptyRegion")}`}
          >
            <WorkbenchIcon name={regionIcon(region)} />
            <span>{t("shell.emptyRegion")}</span>
          </div>
        ) : (
          projected.views
            .filter(({ collapsed }) => !tabbed || !collapsed)
            .map(({ id: view, collapsed }, index, views) => (
              <DockViewFrame
                key={view}
                view={view}
                region={region}
                orderIndex={index}
                orderLength={views.length}
                collapsed={!tabbed && collapsed}
                hidden={tabbed && activeView !== view}
                actions={renderViewActions?.(view)}
                onTransition={onTransition}
                onBeginDrag={onBeginDrag}
              >
                {renderView(view)}
              </DockViewFrame>
            ))
        )}
      </div>
    </section>
  );
}

function DockViewFrame({
  view,
  region,
  orderIndex,
  orderLength,
  collapsed,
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
  hidden: boolean;
  actions?: ReactNode;
  children: ReactNode;
  onTransition(transition: WorkbenchLayoutTransition): void;
  onBeginDrag(view: WorkbenchViewId, event: ReactPointerEvent<HTMLElement>): void;
}) {
  const { t } = useI18n();
  const meta = VIEW_META[view];
  const bodyId = `workbench-tool-view-${view}`;
  return (
    <article
      className={`workbench-tool-view is-${view} ${collapsed ? "is-collapsed" : ""}`}
      hidden={hidden}
      id={region === "bottomPanel" ? dockPanelId(region, view) : undefined}
      role={region === "bottomPanel" ? "tabpanel" : undefined}
      aria-labelledby={region === "bottomPanel" ? dockTabId(region, view) : undefined}
      data-workbench-tool-view={view}
    >
      <header
        title={t("shell.moveView", { view: t(meta.title) })}
        onPointerDown={(event) => onBeginDrag(view, event)}
      >
        {region !== "bottomPanel" && (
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
        )}
        <strong>
          <WorkbenchIcon name={meta.icon} />
          <span>{t(meta.title)}</span>
        </strong>
        <small>{t(meta.hint)}</small>
        <div className="workbench-tool-view__actions">
          {actions}
          <DropdownMenu
            label={t("shell.moveView", { view: t(meta.title) })}
            contentClassName="workbench-tool-view-menu"
            trigger={(
              <button
                type="button"
                aria-label={t("shell.moveView", { view: t(meta.title) })}
                title={t("shell.moveView", { view: t(meta.title) })}
              >
                <WorkbenchIcon name="more" />
              </button>
            )}
          >
            <DropdownMenuLabel>{t("shell.moveView", { view: t(meta.title) })}</DropdownMenuLabel>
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
            <DropdownMenuItem onSelect={() => onTransition({ type: "reset" })}>
              <WorkbenchIcon name="refresh" />
              <span>{t("shell.resetToolLayout")}</span>
            </DropdownMenuItem>
          </DropdownMenu>
        </div>
      </header>
      <div id={bodyId} className="workbench-tool-view__body" hidden={collapsed}>
        {children}
      </div>
    </article>
  );
}

function DockResizeHandle({
  region,
  value,
  onTransition,
}: {
  region: WorkbenchRegionId;
  value: number;
  onTransition(transition: WorkbenchLayoutTransition): void;
}) {
  const { t } = useI18n();
  const bounds = WORKBENCH_REGION_SIZE_BOUNDS[region];
  const horizontal = region === "bottomPanel";
  const setValue = (next: number) => onTransition({
    type: "region.resize",
    region,
    requestedSize: clamp(Math.round(next), bounds.minimum, bounds.maximum),
  });
  return (
    <div
      className={`workbench-dock-resizer is-${region}`}
      role="separator"
      aria-label={t(REGION_META[region].resize)}
      aria-orientation={horizontal ? "horizontal" : "vertical"}
      aria-valuemin={bounds.minimum}
      aria-valuemax={bounds.maximum}
      aria-valuenow={Math.round(value)}
      tabIndex={0}
      onPointerDown={(event) => {
        if (event.button !== 0) return;
        event.preventDefault();
        const start = horizontal ? event.clientY : event.clientX;
        const startValue = value;
        const direction = region === "primarySidebar" ? 1 : -1;
        const onMove = (move: PointerEvent) => {
          const current = horizontal ? move.clientY : move.clientX;
          setValue(startValue + ((current - start) * direction));
        };
        const cleanup = () => {
          window.removeEventListener("pointermove", onMove);
          window.removeEventListener("pointerup", cleanup);
          window.removeEventListener("pointercancel", cleanup);
        };
        window.addEventListener("pointermove", onMove);
        window.addEventListener("pointerup", cleanup);
        window.addEventListener("pointercancel", cleanup);
      }}
      onKeyDown={(event) => {
        const decrement = horizontal ? "ArrowDown" : "ArrowLeft";
        const increment = horizontal ? "ArrowUp" : "ArrowRight";
        if (event.key === "Home") {
          event.preventDefault();
          setValue(bounds.minimum);
          return;
        }
        if (event.key === "End") {
          event.preventDefault();
          setValue(bounds.maximum);
          return;
        }
        if (event.key !== decrement && event.key !== increment) return;
        event.preventDefault();
        const direction = event.key === increment ? 1 : -1;
        setValue(value + direction * 12 * (region === "secondarySidebar" ? -1 : 1));
      }}
    ><span /></div>
  );
}

function beginToolViewPointerDrag(
  event: ReactPointerEvent<HTMLElement>,
  view: WorkbenchViewId,
  setDraggedView: (view: WorkbenchViewId | null) => void,
  setDropPlacement: (placement: ToolViewDropPlacement | null) => void,
  move: (placement: ToolViewDropPlacement) => void,
) {
  if (event.button !== 0 || (event.target as HTMLElement).closest("button")) return;
  event.preventDefault();
  const pointerId = event.pointerId;
  const captureTarget = event.currentTarget;
  captureTarget.setPointerCapture?.(pointerId);
  const startX = event.clientX;
  const startY = event.clientY;
  let active = false;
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
      return {
        region,
        index: toolViewInsertionIndex(regionElement, region, view, x, y),
      };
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
    if (!regionMounted("bottomPanel") && y >= bounds.bottom - 50) {
      return { region: "bottomPanel", index: 0 };
    }
    if (!regionMounted("primarySidebar") && x <= bounds.left + 92) {
      return { region: "primarySidebar", index: 0 };
    }
    if (!regionMounted("secondarySidebar") && x >= bounds.right - 52) {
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
      setDraggedView(view);
    }
    if (active) setDropPlacement(placementAt(moveEvent.clientX, moveEvent.clientY));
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
    setDraggedView(null);
    setDropPlacement(null);
  };
  const onUp = (up: PointerEvent) => {
    if (up.pointerId !== pointerId) return;
    const destination = active ? placementAt(up.clientX, up.clientY) : null;
    cleanup();
    if (destination) move(destination);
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

function toolViewInsertionIndex(
  regionElement: HTMLElement,
  region: WorkbenchRegionId,
  draggedView: WorkbenchViewId,
  x: number,
  y: number,
): number {
  const selector = region === "bottomPanel"
    ? "[data-workbench-dock-tab-view]"
    : "[data-workbench-tool-view]";
  const items = [...regionElement.querySelectorAll<HTMLElement>(selector)]
    .filter((item) => {
      const itemView = region === "bottomPanel"
        ? item.dataset.workbenchDockTabView
        : item.dataset.workbenchToolView;
      return itemView !== draggedView && !item.hidden;
    });
  const coordinate = region === "bottomPanel" ? x : y;
  return dockInsertionIndex(coordinate, items.map((item) => {
    const bounds = item.getBoundingClientRect();
    return region === "bottomPanel"
      ? bounds.left + bounds.width / 2
      : bounds.top + bounds.height / 2;
  }));
}

export function dockInsertionIndex(
  coordinate: number,
  itemMidpoints: readonly number[],
): number {
  const index = itemMidpoints.findIndex((midpoint) => coordinate < midpoint);
  return index === -1 ? itemMidpoints.length : index;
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
