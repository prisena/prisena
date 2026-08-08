import {
  DragDropProvider,
  DragOverlay,
  PointerSensor,
  useDroppable,
  type DragEndEvent,
  type DragStartEvent,
} from "@dnd-kit/react";
import { PointerActivationConstraints } from "@dnd-kit/dom";
import { useSortable } from "@dnd-kit/react/sortable";
import { useState, type ReactNode } from "react";
import type { PaneId, WorkspaceSplitDirection } from "../types";

const TAB_DRAG_TYPE = "workspace-tab";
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

export interface DraggedWorkspaceTab {
  tabId: string;
  paneId: PaneId;
  title: string;
}

interface WorkspaceTabDndProps {
  children(draggedTab: DraggedWorkspaceTab | null): ReactNode;
  onActivate(paneId: PaneId, tabId: string): void;
  onMove(tabId: string, paneId: PaneId, index: number): void;
  onSplit(
    tabId: string,
    paneId: PaneId,
    direction: WorkspaceSplitDirection,
  ): void;
}

export function WorkspaceTabDnd({
  children,
  onActivate,
  onMove,
  onSplit,
}: WorkspaceTabDndProps) {
  const [draggedTab, setDraggedTab] = useState<DraggedWorkspaceTab | null>(null);

  const handleDragStart = ({ operation }: DragStartEvent) => {
    const source = operation.source?.data as WorkspaceTabDndData | undefined;
    if (!source || source.kind !== "tab") return;
    setDraggedTab({
      tabId: source.tabId,
      paneId: source.paneId,
      title: source.title,
    });
    onActivate(source.paneId, source.tabId);
  };

  const handleDragEnd = ({ canceled, nativeEvent, operation }: DragEndEvent) => {
    const source = operation.source?.data as WorkspaceTabDndData | undefined;
    const reportedTarget = operation.target?.data as WorkspaceTabDndData | undefined;
    setDraggedTab(null);
    if (canceled || !source || source.kind !== "tab") return;
    const finalPosition = nativeEvent instanceof MouseEvent
      ? { x: nativeEvent.clientX, y: nativeEvent.clientY }
      : operation.position.current;
    const target = inferDropTarget(finalPosition, source.tabId) ?? reportedTarget;
    if (!target) return;
    if (target.kind === "split") {
      onSplit(source.tabId, target.paneId, target.direction);
      return;
    }
    onMove(source.tabId, target.paneId, target.index);
  };

  return (
    <DragDropProvider<WorkspaceTabDndData>
      sensors={POINTER_SENSORS}
      onDragStart={handleDragStart}
      onDragEnd={handleDragEnd}
    >
      {children(draggedTab)}
      <DragOverlay dropAnimation={{ duration: 140, easing: "ease-out" }}>
        {(source) => {
          const data = source.data as WorkspaceTabDndData;
          return data.kind === "tab"
            ? <div className="workspace-tab-drag-overlay"><span aria-hidden="true">↔</span>{data.title}</div>
            : null;
        }}
      </DragOverlay>
    </DragDropProvider>
  );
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
    accept: TAB_DRAG_TYPE,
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
    accept: TAB_DRAG_TYPE,
    collisionPriority: 100,
    data: { kind: "split", paneId, direction },
  });
  return children(isDropTarget, ref);
}

function inferDropTarget(
  position: { x: number; y: number },
  sourceTabId: string,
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
