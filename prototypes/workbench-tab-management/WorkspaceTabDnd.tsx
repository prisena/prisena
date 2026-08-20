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
import type { PrototypePaneId } from "./pageTabPrototypeState";

const PAGE_TAB_DRAG_TYPE = "prototype-page-tab";
const POINTER_SENSORS = [PointerSensor.configure({
  activationConstraints: [
    new PointerActivationConstraints.Distance({ value: 5 }),
  ],
})];

type WorkspaceDndData = (
  | {
      kind: "page-tab";
      pageId: string;
      paneId: PrototypePaneId;
      index: number;
      title: string;
    }
  | {
      kind: "pane";
      paneId: PrototypePaneId;
      index: number;
    }
  | {
      kind: "new-pane-edge";
      edge: "left" | "right";
    }
) & Record<string, unknown>;

interface WorkspaceTabDndProps {
  children(state: {
    dragging: boolean;
    draggedTitle: string | null;
  }): ReactNode;
  onActivate(pageId: string): void;
  onMove(pageId: string, paneId: PrototypePaneId, index: number): void;
  onMoveToNewPane(pageId: string, edge: "left" | "right"): void;
}

export function WorkspaceTabDnd({
  children,
  onActivate,
  onMove,
  onMoveToNewPane,
}: WorkspaceTabDndProps) {
  const [draggedTitle, setDraggedTitle] = useState<string | null>(null);

  const handleDragStart = ({ operation }: DragStartEvent) => {
    const source = operation.source?.data as WorkspaceDndData | undefined;
    if (!source || source.kind !== "page-tab") return;
    setDraggedTitle(source.title);
    onActivate(source.pageId);
  };

  const handleDragEnd = ({ canceled, nativeEvent, operation }: DragEndEvent) => {
    const source = operation.source?.data as WorkspaceDndData | undefined;
    const reportedTarget = operation.target?.data as WorkspaceDndData | undefined;
    setDraggedTitle(null);
    if (canceled || !source || source.kind !== "page-tab") return;
    const finalPosition = nativeEvent instanceof MouseEvent
      ? { x: nativeEvent.clientX, y: nativeEvent.clientY }
      : operation.position.current;
    const target = inferDropTarget(finalPosition, source.pageId) ?? reportedTarget;
    if (!target) return;
    if (target.kind === "new-pane-edge") {
      onMoveToNewPane(source.pageId, target.edge);
      return;
    }
    onMove(source.pageId, target.paneId, target.index);
  };

  return (
    <DragDropProvider<WorkspaceDndData>
      sensors={POINTER_SENSORS}
      onDragStart={handleDragStart}
      onDragEnd={handleDragEnd}
    >
      {children({ dragging: draggedTitle !== null, draggedTitle })}
      <DragOverlay dropAnimation={{ duration: 140, easing: "ease-out" }}>
        {(source) => {
          const data = source.data as WorkspaceDndData;
          return data.kind === "page-tab"
            ? <div className="tpm-drag-overlay"><span>↔</span>{data.title}</div>
            : null;
        }}
      </DragOverlay>
    </DragDropProvider>
  );
}

interface SortablePageTabProps {
  pageId: string;
  paneId: PrototypePaneId;
  index: number;
  title: string;
  children(bindings: {
    ref(element: Element | null): void;
    handleRef(element: Element | null): void;
    dragging: boolean;
    dropTarget: boolean;
  }): ReactNode;
}

export function SortablePageTab({
  pageId,
  paneId,
  index,
  title,
  children,
}: SortablePageTabProps) {
  const { ref, handleRef, isDragging, isDropTarget } = useSortable<WorkspaceDndData>({
    id: `page-tab:${pageId}`,
    type: PAGE_TAB_DRAG_TYPE,
    accept: PAGE_TAB_DRAG_TYPE,
    collisionPriority: 0,
    group: paneId,
    index,
    data: { kind: "page-tab", pageId, paneId, index, title },
  });
  return children({ ref, handleRef, dragging: isDragging, dropTarget: isDropTarget });
}

interface PaneDropSurfaceProps {
  paneId: PrototypePaneId;
  index: number;
  disabled?: boolean;
  children(bindings: {
    ref(element: Element | null): void;
    dropTarget: boolean;
  }): ReactNode;
}

export function PaneDropSurface({ paneId, index, disabled = false, children }: PaneDropSurfaceProps) {
  const { ref, isDropTarget } = useDroppable<WorkspaceDndData>({
    id: `pane:${paneId}`,
    type: "prototype-pane",
    accept: PAGE_TAB_DRAG_TYPE,
    collisionPriority: 50,
    disabled,
    data: { kind: "pane", paneId, index },
  });
  return children({ ref, dropTarget: isDropTarget });
}

export function NewPaneEdgeDrop({
  edge,
}: {
  edge: "left" | "right";
}) {
  const { ref, isDropTarget } = useDroppable<WorkspaceDndData>({
    id: `new-pane-edge:${edge}`,
    type: "prototype-new-pane-edge",
    accept: PAGE_TAB_DRAG_TYPE,
    collisionPriority: 100,
    data: { kind: "new-pane-edge", edge },
  });
  return (
    <div
      ref={ref}
      data-workspace-new-pane-edge={edge}
      className={`tpm-new-pane-drop is-${edge} ${isDropTarget ? "is-target" : ""}`}
      aria-label={`Move page to a new ${edge} pane`}
    >
      <span>{edge === "left" ? "←" : "→"}</span>
      New pane
    </div>
  );
}

function inferDropTarget(
  position: { x: number; y: number },
  sourcePageId: string,
): WorkspaceDndData | undefined {
  const edge = findContainingElement(
    document.querySelectorAll<HTMLElement>("[data-workspace-new-pane-edge]"),
    position,
  );
  const edgeValue = edge?.dataset.workspaceNewPaneEdge;
  if (edgeValue === "left" || edgeValue === "right") {
    return { kind: "new-pane-edge", edge: edgeValue };
  }

  const pane = findContainingElement(
    document.querySelectorAll<HTMLElement>("[data-workspace-pane-drop]"),
    position,
  );
  const paneId = readPaneId(pane?.dataset.workspacePaneDrop);
  const paneIndex = Number(pane?.dataset.workspacePaneIndex);
  if (paneId && Number.isInteger(paneIndex)) {
    return { kind: "pane", paneId, index: paneIndex };
  }

  const tabs = Array.from(
    document.querySelectorAll<HTMLElement>("[data-workspace-tab-page]"),
  ).filter((element) => element.dataset.workspaceTabPage !== sourcePageId);
  const tab = findContainingElement(tabs, position);
  const tabPageId = tab?.dataset.workspaceTabPage;
  const tabPaneId = readPaneId(tab?.dataset.workspaceTabPane);
  const tabIndex = Number(tab?.dataset.workspaceTabIndex);
  if (tabPageId && tabPaneId && Number.isInteger(tabIndex)) {
    return {
      kind: "page-tab",
      pageId: tabPageId,
      paneId: tabPaneId,
      index: tabIndex,
      title: tab?.dataset.workspaceTabTitle ?? tabPageId,
    };
  }
  return undefined;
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

function readPaneId(value: string | undefined): PrototypePaneId | undefined {
  return value === "pane-1" || value === "pane-2" ? value : undefined;
}
