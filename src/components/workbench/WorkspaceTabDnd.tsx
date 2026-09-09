import {
  DragDropProvider,
  DragOverlay,
  PointerSensor,
  useDragOperation,
  useDraggable,
  useDroppable,
  type DragEndEvent,
  type DragOverEvent,
  type DragStartEvent,
} from "@dnd-kit/react";
import { PointerActivationConstraints } from "@dnd-kit/dom";
import { useSortable } from "@dnd-kit/react/sortable";
import { useRef, type ReactNode } from "react";
import type { PaneId, WorkspaceSplitDirection } from "../../types";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";

const TAB_DRAG_TYPE = "workspace-tab";
const GROUP_DRAG_TYPE = "workspace-group";
const DRAG_TYPES = [TAB_DRAG_TYPE, GROUP_DRAG_TYPE];
/** Upstream's DRAG_OVER_OPEN_TAB_THRESHOLD. */
const SPRING_LOAD_DELAY_MS = 1500;
/** The split direction offered when the toggle modifier forces a split. */
const TOGGLE_SPLIT_DIRECTION: WorkspaceSplitDirection = "right";
const POINTER_SENSORS = [PointerSensor.configure({
  activationConstraints: [
    new PointerActivationConstraints.Distance({ value: 5 }),
  ],
})];

type WorkspaceTabDndData = (
  | {
      kind: "tab";
      tabId: string;
      paneId: PaneId;
      index: number;
      title: string;
    }
  | {
      kind: "group";
      paneId: PaneId;
      title: string;
      count: number;
    }
  | {
      kind: "pane";
      paneId: PaneId;
      index: number;
    }
  | {
      kind: "split";
      paneId: PaneId;
      direction: WorkspaceSplitDirection;
    }
) & Record<string, unknown>;

/** What the Editor is currently dragging: one Tab, or a whole Pane group. */
export type WorkspaceDragState =
  | { kind: "tab"; tabId: string; paneId: PaneId; title: string }
  | { kind: "group"; paneId: PaneId };

/**
 * Read what is being dragged straight from the live drag operation rather than
 * from a callback-populated copy, so drop affordances stay in step with the
 * operation even when a gesture starts and ends inside one frame.
 */
export function useWorkspaceDrag(): WorkspaceDragState | null {
  const { source } = useDragOperation();
  const data = source?.data as WorkspaceTabDndData | undefined;
  if (!data) return null;
  if (data.kind === "group") return { kind: "group", paneId: data.paneId };
  if (data.kind === "tab") {
    return {
      kind: "tab",
      tabId: data.tabId,
      paneId: data.paneId,
      title: data.title,
    };
  }
  return null;
}

interface WorkspaceTabDndProps {
  onMoveToNewWindow?(tabId: string, position?: { x: number; y: number }): void;
  children(): ReactNode;
  onActivate(paneId: PaneId, tabId: string): void;
  onMove(tabId: string, paneId: PaneId, index: number): void;
  onSplit(
    tabId: string,
    paneId: PaneId,
    direction: WorkspaceSplitDirection,
  ): void;
  onMoveGroup(sourcePaneId: PaneId, targetPaneId: PaneId): void;
  onSplitGroup(
    sourcePaneId: PaneId,
    targetPaneId: PaneId,
    direction: WorkspaceSplitDirection,
  ): void;
}

export function WorkspaceTabDnd({
  children,
  onActivate,
  onMove,
  onSplit,
  onMoveGroup,
  onSplitGroup,
  onMoveToNewWindow,
}: WorkspaceTabDndProps) {
  const springLoad = useRef<{ tabId: string; timer: number } | null>(null);
  const clearSpringLoad = () => {
    if (springLoad.current === null) return;
    window.clearTimeout(springLoad.current.timer);
    springLoad.current = null;
  };

  const handleDragStart = ({ operation }: DragStartEvent) => {
    const source = operation.source?.data as WorkspaceTabDndData | undefined;
    if (source?.kind !== "tab") return;
    onActivate(source.paneId, source.tabId);
  };

  /**
   * Resting over another Tab reveals it, the way hovering a folder in a file
   * manager springs it open. Upstream waits 1.5s before doing the same, long
   * enough that passing over a Tab on the way somewhere else never triggers it.
   */
  const handleDragOver = ({ operation }: DragOverEvent) => {
    const source = operation.source?.data as WorkspaceTabDndData | undefined;
    const over = operation.target?.data as WorkspaceTabDndData | undefined;
    if (source?.kind !== "tab" || over?.kind !== "tab" || over.tabId === source.tabId) {
      clearSpringLoad();
      return;
    }
    if (springLoad.current?.tabId === over.tabId) return;
    clearSpringLoad();
    const { tabId, paneId } = over;
    springLoad.current = {
      tabId,
      timer: window.setTimeout(() => {
        springLoad.current = null;
        onActivate(paneId, tabId);
      }, SPRING_LOAD_DELAY_MS),
    };
  };

  const handleDragEnd = ({ canceled, nativeEvent, operation }: DragEndEvent) => {
    clearSpringLoad();
    const source = operation.source?.data as WorkspaceTabDndData | undefined;
    const reportedTarget = operation.target?.data as WorkspaceTabDndData | undefined;
    if (canceled || !source) return;
    if (source.kind !== "tab" && source.kind !== "group") return;
    const finalPosition = nativeEvent instanceof MouseEvent
      ? { x: nativeEvent.clientX, y: nativeEvent.clientY }
      : operation.position.current;
    const groupDrag = source.kind === "group";
    if (!groupDrag && onMoveToNewWindow && (
      finalPosition.x < 0 || finalPosition.y < 0
      || finalPosition.x > window.innerWidth || finalPosition.y > window.innerHeight
    )) {
      onMoveToNewWindow(source.tabId, nativeEvent instanceof MouseEvent
        ? { x: nativeEvent.screenX - 80, y: nativeEvent.screenY - 24 }
        : { x: window.screenX + finalPosition.x - 80, y: window.screenY + finalPosition.y - 24 });
      return;
    }
    const resolved = inferDropTarget(
      finalPosition,
      groupDrag ? null : source.tabId,
      groupDrag ? source.paneId : null,
    ) ?? reportedTarget;
    if (!resolved || resolved.kind === "group") return;
    const target = applySplitToggle(
      resolved,
      nativeEvent instanceof MouseEvent && isSplitToggleModifier(nativeEvent),
    );

    if (groupDrag) {
      // A group landing on its own Pane, or on a split edge of its own Pane,
      // is a no-op rather than a self-referential split.
      if (target.paneId === source.paneId) return;
      if (target.kind === "split") {
        onSplitGroup(source.paneId, target.paneId, target.direction);
        return;
      }
      onMoveGroup(source.paneId, target.paneId);
      return;
    }

    if (target.kind === "split") {
      onSplit(source.tabId, target.paneId, target.direction);
      return;
    }
    if (target.kind === "group") return;
    onMove(source.tabId, target.paneId, target.index);
  };

  return (
    <DragDropProvider<WorkspaceTabDndData>
      sensors={POINTER_SENSORS}
      onDragStart={handleDragStart}
      onDragOver={handleDragOver}
      onDragEnd={handleDragEnd}
    >
      {children()}
      <DragOverlay dropAnimation={{ duration: 140, easing: "ease-out" }}>
        {(source) => {
          const data = source.data as WorkspaceTabDndData;
          if (data.kind === "tab") {
            return <div className="workspace-tab-drag-overlay"><WorkbenchIcon name="move" />{data.title}</div>;
          }
          if (data.kind === "group") {
            return (
              <div className="workspace-tab-drag-overlay is-group">
                <WorkbenchIcon name="tabGroup" />
                {data.count > 1 ? `${data.title} +${data.count - 1}` : data.title}
              </div>
            );
          }
          return null;
        }}
      </DragOverlay>
    </DragDropProvider>
  );
}

/**
 * The Pane's Tab strip background doubles as the group drag handle, mirroring
 * how Code-OSS lets an editor group be dragged by its empty title-bar space.
 */
export function DraggableWorkspaceGroup({
  paneId,
  title,
  count,
  children,
}: {
  paneId: PaneId;
  title: string;
  count: number;
  children(bindings: {
    ref(element: Element | null): void;
    dragging: boolean;
  }): ReactNode;
}) {
  const { ref, isDragging } = useDraggable<WorkspaceTabDndData>({
    id: `workspace-group:${paneId}`,
    type: GROUP_DRAG_TYPE,
    data: { kind: "group", paneId, title, count },
  });
  return children({ ref, dragging: isDragging });
}

interface SortableWorkspaceTabProps {
  tabId: string;
  paneId: PaneId;
  index: number;
  title: string;
  children(bindings: {
    ref(element: Element | null): void;
    handleRef(element: Element | null): void;
    dragging: boolean;
    dropTarget: boolean;
  }): ReactNode;
}

export function SortableWorkspaceTab({
  tabId,
  paneId,
  index,
  title,
  children,
}: SortableWorkspaceTabProps) {
  const { ref, handleRef, isDragging, isDropTarget } = useSortable<WorkspaceTabDndData>({
    id: `workspace-tab:${tabId}`,
    type: TAB_DRAG_TYPE,
    accept: TAB_DRAG_TYPE,
    collisionPriority: 0,
    group: paneId,
    index,
    data: { kind: "tab", tabId, paneId, index, title },
  });
  return children({ ref, handleRef, dragging: isDragging, dropTarget: isDropTarget });
}

interface WorkspacePaneDropSurfaceProps {
  paneId: PaneId;
  index: number;
  children(bindings: {
    ref(element: Element | null): void;
    dropTarget: boolean;
  }): ReactNode;
}

export function WorkspacePaneDropSurface({
  paneId,
  index,
  children,
}: WorkspacePaneDropSurfaceProps) {
  const { ref, isDropTarget } = useDroppable<WorkspaceTabDndData>({
    id: `workspace-pane:${paneId}`,
    type: "workspace-pane",
    accept: DRAG_TYPES,
    collisionPriority: 50,
    data: { kind: "pane", paneId, index },
  });
  return children({ ref, dropTarget: isDropTarget });
}

export function WorkspacePaneSplitDrop({
  paneId,
  direction,
  children,
}: {
  paneId: PaneId;
  direction: WorkspaceSplitDirection;
  children(dropTarget: boolean, ref: (element: Element | null) => void): ReactNode;
}) {
  const { ref, isDropTarget } = useDroppable<WorkspaceTabDndData>({
    id: `workspace-split:${paneId}:${direction}`,
    type: "workspace-split",
    accept: DRAG_TYPES,
    collisionPriority: 100,
    data: { kind: "split", paneId, direction },
  });
  return children(isDropTarget, ref);
}

/**
 * Alt on Windows and Linux, Shift on macOS — the upstream chord for "do the
 * other thing with this drop". Held down, a drop that would have merged splits
 * instead, and a drop on a split edge merges instead.
 */
export function isSplitToggleModifier(
  event: { altKey: boolean; shiftKey: boolean },
  platform: string = typeof navigator === "undefined" ? "" : navigator.platform,
): boolean {
  return /mac/i.test(platform) ? event.shiftKey : event.altKey;
}

export function applySplitToggle(
  target: WorkspaceTabDndData,
  toggled: boolean,
): WorkspaceTabDndData {
  if (!toggled) return target;
  if (target.kind === "split") {
    return { kind: "pane", paneId: target.paneId, index: Number.MAX_SAFE_INTEGER };
  }
  if (target.kind === "pane" || target.kind === "tab") {
    return {
      kind: "split",
      paneId: target.paneId,
      direction: TOGGLE_SPLIT_DIRECTION,
    };
  }
  return target;
}

function inferDropTarget(
  position: { x: number; y: number },
  sourceTabId: string | null,
  sourcePaneId: PaneId | null,
): WorkspaceTabDndData | undefined {
  const split = findContainingElement(
    document.querySelectorAll<HTMLElement>("[data-workspace-split-drop]"),
    position,
  );
  const splitPaneId = split?.dataset.workspaceSplitPane;
  const splitDirection = split?.dataset.workspaceSplitDirection;
  if (splitPaneId && isWorkspaceSplitDirection(splitDirection)) {
    return { kind: "split", paneId: splitPaneId, direction: splitDirection };
  }

  // A group drag has no single Tab under the pointer to insert beside, so it
  // skips Tab-level hit testing and resolves straight to a Pane.
  if (sourcePaneId !== null) {
    const pane = findContainingElement(
      document.querySelectorAll<HTMLElement>("[data-workspace-pane-drop]"),
      position,
    );
    const paneId = pane?.dataset.workspacePaneDrop;
    const paneIndex = Number(pane?.dataset.workspacePaneIndex);
    return paneId && Number.isInteger(paneIndex)
      ? { kind: "pane", paneId, index: paneIndex }
      : undefined;
  }

  const tabs = Array.from(
    document.querySelectorAll<HTMLElement>("[data-workspace-tab]"),
  ).filter((element) => element.dataset.workspaceTab !== sourceTabId);
  const tab = findContainingElement(tabs, position);
  const targetTabId = tab?.dataset.workspaceTab;
  const tabPaneId = tab?.dataset.workspaceTabPane;
  const tabIndex = Number(tab?.dataset.workspaceTabIndex);
  if (targetTabId && tabPaneId && Number.isInteger(tabIndex)) {
    return {
      kind: "tab",
      tabId: targetTabId,
      paneId: tabPaneId,
      index: tabIndex,
      title: tab?.dataset.workspaceTabTitle ?? targetTabId,
    };
  }

  const pane = findContainingElement(
    document.querySelectorAll<HTMLElement>("[data-workspace-pane-drop]"),
    position,
  );
  const paneId = pane?.dataset.workspacePaneDrop;
  const paneIndex = Number(pane?.dataset.workspacePaneIndex);
  return paneId && Number.isInteger(paneIndex)
    ? { kind: "pane", paneId, index: paneIndex }
    : undefined;
}

function isWorkspaceSplitDirection(
  value: string | undefined,
): value is WorkspaceSplitDirection {
  return value === "up"
    || value === "down"
    || value === "left"
    || value === "right";
}

function findContainingElement(
  elements: Iterable<HTMLElement>,
  position: { x: number; y: number },
): HTMLElement | undefined {
  return Array.from(elements).find((element) => {
    const rect = element.getBoundingClientRect();
    return position.x >= rect.left
      && position.x <= rect.right
      && position.y >= rect.top
      && position.y <= rect.bottom;
  });
}
