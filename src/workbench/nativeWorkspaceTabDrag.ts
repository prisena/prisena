import type { PaneId } from "../types";

/** This carries only a one-gesture token, never a Session, path or Tab payload. */
export const WORKSPACE_TAB_DRAG_TYPE = "application/x-prisena-workspace-tab";

export interface NativeWorkspaceTabDragSource {
  tabId: string;
  paneId: PaneId;
  title: string;
}

export interface NativeWorkspaceTabDragSession {
  token: string;
  source: NativeWorkspaceTabDragSource;
}

/** One controller is held by the Workspace owner and shared with its children. */
export interface NativeWorkspaceTabDrag {
  begin(source: NativeWorkspaceTabDragSource): string | null;
  current(): NativeWorkspaceTabDragSession | null;
  consume(token: string): NativeWorkspaceTabDragSource | null;
  cancel(token: string): void;
  subscribe(listener: () => void): () => void;
}

export function createNativeWorkspaceTabDrag(
  canBegin: (source: NativeWorkspaceTabDragSource) => boolean = () => true,
): NativeWorkspaceTabDrag {
  let active: NativeWorkspaceTabDragSession | null = null;
  const listeners = new Set<() => void>();
  const publish = () => { for (const listener of listeners) listener(); };
  return {
    begin(source) {
      if (!canBegin(source)) return null;
      // getRandomValues is available to the native custom-scheme origin too;
      // randomUUID requires a browser-recognized secure context.
      const token = Array.from(crypto.getRandomValues(new Uint32Array(4)),
        (word) => word.toString(16).padStart(8, "0")).join("");
      active = { token, source: { ...source } };
      publish();
      return token;
    },
    current: () => active,
    consume(token) {
      if (active?.token !== token) return null;
      const source = active.source;
      active = null;
      publish();
      // A Session can have closed while the native drag was in progress.
      return canBegin(source) ? source : null;
    },
    cancel(token) {
      if (active?.token !== token) return;
      active = null;
      publish();
    },
    subscribe(listener) {
      listeners.add(listener);
      return () => { listeners.delete(listener); };
    },
  };
}

/** Drag-over data is protected, so only the owner-held active lease is read. */
export function activeNativeWorkspaceTabDrag(
  controller: NativeWorkspaceTabDrag,
  transfer: Pick<DataTransfer, "types"> | null,
): NativeWorkspaceTabDragSession | null {
  return transfer?.types.includes(WORKSPACE_TAB_DRAG_TYPE) ? controller.current() : null;
}

/** The drop phase can read the token and must match it before moving anything. */
export function consumeNativeWorkspaceTabDrop(
  controller: NativeWorkspaceTabDrag,
  transfer: Pick<DataTransfer, "types" | "getData"> | null,
): NativeWorkspaceTabDragSource | null {
  const active = activeNativeWorkspaceTabDrag(controller, transfer);
  if (!active || transfer?.getData(WORKSPACE_TAB_DRAG_TYPE) !== active.token) return null;
  return controller.consume(active.token);
}

export function beginNativeWorkspaceTabDrag(
  controller: NativeWorkspaceTabDrag,
  source: NativeWorkspaceTabDragSource,
  event: Pick<DragEvent, "dataTransfer" | "clientX" | "clientY" | "preventDefault">,
  image: HTMLElement,
): string | null {
  const transfer = event.dataTransfer;
  const token = transfer ? controller.begin(source) : null;
  if (!transfer || token === null) {
    event.preventDefault();
    return null;
  }
  try {
    transfer.effectAllowed = "move";
    transfer.setData(WORKSPACE_TAB_DRAG_TYPE, token);
    const rect = image.getBoundingClientRect();
    transfer.setDragImage(
      image,
      Math.max(0, Math.min(rect.width, event.clientX - rect.left)),
      Math.max(0, Math.min(rect.height, event.clientY - rect.top)),
    );
    return token;
  } catch {
    controller.cancel(token);
    event.preventDefault();
    return null;
  }
}

export interface NativeWorkspaceTabDragEnd {
  clientX: number;
  clientY: number;
  screenX: number;
  screenY: number;
  buttons: number;
  dropEffect: string;
}

/** A successful drop already consumed its lease; a later dragend cannot move it. */
export function finishNativeWorkspaceTabDrag(
  controller: NativeWorkspaceTabDrag,
  token: string,
  event: NativeWorkspaceTabDragEnd,
  viewport: { innerWidth: number; innerHeight: number },
  tearOff?: (tabId: string, pointer: { screenX: number; screenY: number }) => void,
  onNativeDragEnd?: (tabId: string) => void,
): void {
  if (onNativeDragEnd) {
    // WebKit's final DOM coordinates, buttons and dropEffect do not describe
    // an unhandled native release reliably. The owner-held lease proves this
    // drag has not already moved; the native host decides from AppKit's actual
    // pointer, buttons and window rectangles whether and where it may move.
    const source = controller.consume(token);
    if (source) onNativeDragEnd(source.tabId);
    return;
  }
  const outside = event.clientX < 0 || event.clientY < 0
    || event.clientX > viewport.innerWidth || event.clientY > viewport.innerHeight;
  const validPoint = Number.isFinite(event.screenX) && Number.isFinite(event.screenY)
    && (event.screenX !== 0 || event.screenY !== 0);
  if (!tearOff || event.dropEffect !== "none" || (event.buttons & 1) !== 0 || !outside || !validPoint) {
    controller.cancel(token);
    return;
  }
  const source = controller.consume(token);
  if (source) tearOff(source.tabId, { screenX: event.screenX, screenY: event.screenY });
}
