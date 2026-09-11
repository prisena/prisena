import type { PaneId } from "../types";

/** This carries only a one-gesture token, never a Session, path or Tab payload. */
export const WORKSPACE_TAB_DRAG_TYPE = "application/x-prisena-workspace-tab";

export interface NativeWorkspaceTabDragSource {
  tabId: string;
  paneId: PaneId;
  title: string;
}

/**
 * Where inside the Tab the reader took hold of it, in CSS pixels right and
 * down from the Tab element's top-left corner at `dragstart`, and how big that
 * element measured. The drag image hangs from the offset, so a torn-off window
 * can put its first Tab exactly where the ghost was; the size is the band that
 * window grows out of (ADR-0125).
 */
export interface NativeWorkspaceTabGrab {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface NativeWorkspaceTabDragSession {
  token: string;
  source: NativeWorkspaceTabDragSource;
  grab?: NativeWorkspaceTabGrab;
}

/** One controller is held by the Workspace owner and shared with its children. */
export interface NativeWorkspaceTabDrag {
  begin(source: NativeWorkspaceTabDragSource, grab?: NativeWorkspaceTabGrab): string | null;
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
    begin(source, grab) {
      if (!canBegin(source)) return null;
      // getRandomValues is available to the native custom-scheme origin too;
      // randomUUID requires a browser-recognized secure context.
      const token = Array.from(crypto.getRandomValues(new Uint32Array(4)),
        (word) => word.toString(16).padStart(8, "0")).join("");
      active = { token, source: { ...source }, grab: grab && { ...grab } };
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
  if (!transfer) {
    event.preventDefault();
    return null;
  }
  let token: string | null = null;
  try {
    // One measurement serves both the drag image and the lease: the window a
    // release opens must land its Tab exactly where this ghost hangs, and grow
    // out of exactly the band this element occupies.
    const rect = image.getBoundingClientRect();
    const grab = {
      x: Math.max(0, Math.min(rect.width, event.clientX - rect.left)),
      y: Math.max(0, Math.min(rect.height, event.clientY - rect.top)),
      width: rect.width,
      height: rect.height,
    };
    token = controller.begin(source, grab);
    if (token === null) {
      event.preventDefault();
      return null;
    }
    transfer.effectAllowed = "move";
    transfer.setData(WORKSPACE_TAB_DRAG_TYPE, token);
    transfer.setDragImage(image, grab.x, grab.y);
    return token;
  } catch {
    if (token !== null) controller.cancel(token);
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
  onNativeDragEnd?: (tabId: string, grab?: NativeWorkspaceTabGrab) => void,
): void {
  if (onNativeDragEnd) {
    // WebKit's final DOM coordinates, buttons and dropEffect do not describe
    // an unhandled native release reliably. The owner-held lease proves this
    // drag has not already moved; the native host decides from AppKit's actual
    // pointer, buttons and window rectangles whether and where it may move.
    const grab = controller.current()?.token === token ? controller.current()?.grab : undefined;
    const source = controller.consume(token);
    if (source) onNativeDragEnd(source.tabId, grab);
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
