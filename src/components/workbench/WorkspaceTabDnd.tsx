import {
  DragDropProvider,
  DragOverlay,
  PointerSensor,
  useDragOperation,
  useDraggable,
  useDroppable,
  type DragEndEvent,
} from "@dnd-kit/react";
import { PointerActivationConstraints } from "@dnd-kit/dom";
import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
  type DragEvent as ReactDragEvent,
  type ReactNode,
} from "react";
import type { PaneId, WorkspaceSplitDirection } from "../../types";
import {
  activeNativeWorkspaceTabDrag,
  beginNativeWorkspaceTabDrag,
  consumeNativeWorkspaceTabDrop,
  createNativeWorkspaceTabDrag,
  finishNativeWorkspaceTabDrag,
  type NativeWorkspaceTabDrag,
  type NativeWorkspaceTabDragEnd,
  type NativeWorkspaceTabDragSession,
  type NativeWorkspaceTabGrab,
} from "../../workbench/nativeWorkspaceTabDrag";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";

const GROUP_DRAG_TYPE = "workspace-group";
const DRAG_TYPES = [GROUP_DRAG_TYPE];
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

interface NativeTabDragContextValue {
  controller: NativeWorkspaceTabDrag;
  session: NativeWorkspaceTabDragSession | null;
  target: WorkspaceTabDndData | null;
  activate(paneId: PaneId, tabId: string): void;
  finish(token: string, event: NativeWorkspaceTabDragEnd): void;
}

const NativeTabDragContext = createContext<NativeTabDragContextValue | null>(null);
const noNativeDrag = () => null;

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
  const native = useContext(NativeTabDragContext)?.session;
  const { source } = useDragOperation();
  if (native) return { kind: "tab", ...native.source };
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
  /** The same owner-held gesture lease is used by every Window of a Workspace. */
  nativeTabDrag?: NativeWorkspaceTabDrag;
  /**
   * A Tab released outside this window. The drag layer reports where the
   * pointer was in screen coordinates and stops there: whether that point is
   * another window of this Workspace, and where a new window would open, is
   * the Editor Window host's to decide (ADR-0121).
  */
  onMoveToNewWindow?(tabId: string, pointer: { screenX: number; screenY: number }): void;
  /**
   * Resolve an unconsumed native gesture using the host's actual pointer. The
   * grab offset is where the ghost hung from that pointer, so a new window can
   * put its first Tab where the ghost vanished (ADR-0125).
   */
  onNativeDragEnd?(tabId: string, grab?: NativeWorkspaceTabGrab): void;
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
  onNativeDragEnd,
  nativeTabDrag,
}: WorkspaceTabDndProps) {
  // Standalone presentations can omit the owner; the application passes its
  // one controller to both the main document and every Editor Window.
  const localNativeDrag = useMemo(() => createNativeWorkspaceTabDrag(), []);
  const controller = nativeTabDrag ?? localNativeDrag;
  const subscribe = useCallback((listener: () => void) => {
    const unsubscribe = controller.subscribe(listener);
    // A native child can be destroyed without React unmounting. Do not leave
    // its UI callback retained in the owner's gesture controller afterward.
    window.addEventListener("pagehide", unsubscribe, { once: true });
    return () => {
      unsubscribe();
      window.removeEventListener("pagehide", unsubscribe);
    };
  }, [controller]);
  const nativeSession = useSyncExternalStore(subscribe, controller.current, noNativeDrag);
  const [nativeTarget, setNativeTarget] = useState<WorkspaceTabDndData | null>(null);
  const springLoad = useRef<{ tabId: string; timer: number } | null>(null);
  const clearSpringLoad = useCallback(() => {
    if (springLoad.current === null) return;
    window.clearTimeout(springLoad.current.timer);
    springLoad.current = null;
  }, []);

  /**
   * Resting over another Tab reveals it, the way hovering a folder in a file
   * manager springs it open. Upstream waits 1.5s before doing the same, long
   * enough that passing over a Tab on the way somewhere else never triggers it.
   */
  useEffect(() => {
    const clearTarget = () => {
      clearSpringLoad();
      setNativeTarget(null);
    };
    const over = (event: DragEvent) => {
      const active = activeNativeWorkspaceTabDrag(controller, event.dataTransfer);
      if (!active) return;
      const target = inferDropTarget({ x: event.clientX, y: event.clientY }, active.source.tabId, null);
      if (!target) { clearTarget(); return; }
      event.preventDefault();
      if (event.dataTransfer) event.dataTransfer.dropEffect = "move";
      const projected = applySplitToggle(target, isSplitToggleModifier(event));
      setNativeTarget((previous) => sameDropTarget(previous, projected) ? previous : projected);
      if (target.kind !== "tab" || target.tabId === active.source.tabId) {
        clearSpringLoad();
      } else if (springLoad.current?.tabId !== target.tabId) {
        clearSpringLoad();
        const { paneId, tabId } = target;
        springLoad.current = {
          tabId,
          timer: window.setTimeout(() => {
            springLoad.current = null;
            onActivate(paneId, tabId);
          }, SPRING_LOAD_DELAY_MS),
        };
      }
    };
    const drop = (event: DragEvent) => {
      if (dropNativeWorkspaceTab(controller, event, { onMove, onSplit })) clearTarget();
    };
    const leave = (event: DragEvent) => {
      if (event.relatedTarget === null) clearTarget();
    };
    const cancel = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      const active = controller.current();
      if (active) controller.cancel(active.token);
      clearTarget();
    };
    // Accept each newly entered descendant before the browser decides whether
    // to keep the drop operation alive. A fast drag can reach its final child
    // and release before that child receives another dragover.
    document.addEventListener("dragenter", over, true);
    document.addEventListener("dragover", over, true);
    document.addEventListener("drop", drop, true);
    document.addEventListener("dragleave", leave, true);
    document.addEventListener("keydown", cancel, true);
    document.addEventListener("keyup", cancel, true);
    return () => {
      clearSpringLoad();
      document.removeEventListener("dragenter", over, true);
      document.removeEventListener("dragover", over, true);
      document.removeEventListener("drop", drop, true);
      document.removeEventListener("dragleave", leave, true);
      document.removeEventListener("keydown", cancel, true);
      document.removeEventListener("keyup", cancel, true);
    };
  }, [clearSpringLoad, controller, onActivate, onMove, onSplit]);

  useEffect(() => {
    if (nativeSession) return;
    clearSpringLoad();
    setNativeTarget(null);
  }, [clearSpringLoad, nativeSession]);

  const nativeContext = useMemo<NativeTabDragContextValue>(() => ({
    controller,
    session: nativeSession,
    target: nativeTarget,
    activate: onActivate,
    finish(token, event) {
      clearSpringLoad();
      // Let an Escape key-up delivered when the browser releases its native
      // drag loop revoke the gesture before an unhandled outside release.
      window.setTimeout(() => {
        finishNativeWorkspaceTabDrag(controller, token, event, window, onMoveToNewWindow, onNativeDragEnd);
      }, 0);
    },
  }), [clearSpringLoad, controller, nativeSession, nativeTarget, onActivate, onMoveToNewWindow, onNativeDragEnd]);

  const handleDragEnd = ({ canceled, nativeEvent, operation }: DragEndEvent) => {
    clearSpringLoad();
    const source = operation.source?.data as WorkspaceTabDndData | undefined;
    const reportedTarget = operation.target?.data as WorkspaceTabDndData | undefined;
    if (canceled || !source) return;
    if (source.kind !== "group") return;
    const finalPosition = nativeEvent instanceof MouseEvent
      ? { x: nativeEvent.clientX, y: nativeEvent.clientY }
      : operation.position.current;
    const resolved = inferDropTarget(
      finalPosition,
      null,
      source.paneId,
    ) ?? reportedTarget;
    if (!resolved || resolved.kind === "group") return;
    const target = applySplitToggle(
      resolved,
      nativeEvent instanceof MouseEvent && isSplitToggleModifier(nativeEvent),
    );

    // A group landing on its own Pane, including its edges, cannot split itself.
    if (target.paneId === source.paneId) return;
    if (target.kind === "split") {
      onSplitGroup(source.paneId, target.paneId, target.direction);
      return;
    }
    onMoveGroup(source.paneId, target.paneId);
  };

  return (
    <DragDropProvider<WorkspaceTabDndData>
      sensors={POINTER_SENSORS}
      onDragEnd={handleDragEnd}
    >
      <NativeTabDragContext.Provider value={nativeContext}>{children()}</NativeTabDragContext.Provider>
      <DragOverlay dropAnimation={{ duration: 140, easing: "ease-out" }}>
        {(source) => {
          const data = source.data as WorkspaceTabDndData;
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
    dragHandleProps: {
      draggable: true;
      onDragStart(event: ReactDragEvent<HTMLButtonElement>): void;
      onDragEnd(event: ReactDragEvent<HTMLButtonElement>): void;
    };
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
  const native = useContext(NativeTabDragContext);
  const element = useRef<HTMLElement | null>(null);
  const token = useRef<string | null>(null);
  const controller = native?.controller;
  useEffect(() => {
    const cancel = () => {
      if (token.current) controller?.cancel(token.current);
      token.current = null;
    };
    window.addEventListener("pagehide", cancel, { once: true });
    return () => {
      cancel();
      window.removeEventListener("pagehide", cancel);
    };
  }, [controller]);
  const ref = useCallback((node: Element | null) => { element.current = node as HTMLElement | null; }, []);
  const handleRef = useCallback(() => {}, []);
  return children({
    ref,
    handleRef,
    dragging: native?.session?.source.tabId === tabId,
    dropTarget: native?.target?.kind === "tab" && native.target.tabId === tabId,
    dragHandleProps: {
      draggable: true,
      onDragStart(event) {
        if (!native || !element.current) { event.preventDefault(); return; }
        token.current = beginNativeWorkspaceTabDrag(
          native.controller,
          { tabId, paneId, title },
          event,
          element.current,
        );
        if (token.current) native.activate(paneId, tabId);
        event.stopPropagation();
      },
      onDragEnd(event) {
        const endedToken = token.current;
        token.current = null;
        if (!native || !endedToken) return;
        native.finish(endedToken, {
          clientX: event.clientX,
          clientY: event.clientY,
          screenX: event.screenX,
          screenY: event.screenY,
          buttons: event.buttons,
          dropEffect: event.dataTransfer.dropEffect,
        });
        event.stopPropagation();
      },
    },
  });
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
  const target = useContext(NativeTabDragContext)?.target;
  const { ref, isDropTarget } = useDroppable<WorkspaceTabDndData>({
    id: `workspace-pane:${paneId}`,
    type: "workspace-pane",
    accept: DRAG_TYPES,
    collisionPriority: 50,
    data: { kind: "pane", paneId, index },
  });
  return children({ ref, dropTarget: isDropTarget || (target?.kind === "pane" && target.paneId === paneId) });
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
  const target = useContext(NativeTabDragContext)?.target;
  const { ref, isDropTarget } = useDroppable<WorkspaceTabDndData>({
    id: `workspace-split:${paneId}:${direction}`,
    type: "workspace-split",
    accept: DRAG_TYPES,
    collisionPriority: 100,
    data: { kind: "split", paneId, direction },
  });
  return children(isDropTarget || (target?.kind === "split" && target.paneId === paneId && target.direction === direction), ref);
}

function sameDropTarget(left: WorkspaceTabDndData | null, right: WorkspaceTabDndData): boolean {
  return left?.kind === right.kind && left.paneId === right.paneId
    && (left.kind !== "tab" || (right.kind === "tab" && left.tabId === right.tabId))
    && (left.kind !== "split" || (right.kind === "split" && left.direction === right.direction));
}

/** The real document drop path, also exercised with separate document surfaces. */
export function dropNativeWorkspaceTab(
  controller: NativeWorkspaceTabDrag,
  event: Pick<DragEvent, "dataTransfer" | "clientX" | "clientY" | "shiftKey" | "altKey" | "preventDefault" | "stopPropagation">,
  actions: Pick<WorkspaceTabDndProps, "onMove" | "onSplit">,
  surface: Pick<Document, "querySelectorAll"> = document,
  platform?: string,
): boolean {
  const active = activeNativeWorkspaceTabDrag(controller, event.dataTransfer);
  if (!active) return false;
  const target = inferDropTarget({ x: event.clientX, y: event.clientY }, active.source.tabId, null, surface);
  if (!target) return false;
  const source = consumeNativeWorkspaceTabDrop(controller, event.dataTransfer);
  if (!source) return false;
  event.preventDefault();
  event.stopPropagation();
  if (event.dataTransfer) event.dataTransfer.dropEffect = "move";
  const resolved = applySplitToggle(target, isSplitToggleModifier(event, platform));
  if (resolved.kind === "split") actions.onSplit(source.tabId, resolved.paneId, resolved.direction);
  else if (resolved.kind !== "group") actions.onMove(source.tabId, resolved.paneId, resolved.index);
  return true;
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
  surface: Pick<Document, "querySelectorAll"> = document,
): WorkspaceTabDndData | undefined {
  // The strip is an insertion target even where a Pane's upper split edge
  // overlaps it. Hitting an actual Tab must therefore win over that edge.
  if (sourcePaneId === null) {
    const tabs = Array.from(
      surface.querySelectorAll<HTMLElement>("[data-workspace-tab]"),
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
  }

  const split = findContainingElement(
    surface.querySelectorAll<HTMLElement>("[data-workspace-split-drop]"),
    position,
  );
  const splitPaneId = split?.dataset.workspaceSplitPane;
  const splitDirection = split?.dataset.workspaceSplitDirection;
  if (splitPaneId && isWorkspaceSplitDirection(splitDirection)) {
    return { kind: "split", paneId: splitPaneId, direction: splitDirection };
  }

  const pane = findContainingElement(
    surface.querySelectorAll<HTMLElement>("[data-workspace-pane-drop]"),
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
