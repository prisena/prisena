/**
 * One sash drag, the way Code-OSS's `Sash` runs it (ADR-0174). The pointer is
 * followed on the window rather than on the narrow sash, because embedded
 * browser surfaces do not reliably keep pointer capture once the cursor
 * leaves it; the whole document shows the drag's cursor while the drag lasts,
 * so the cursor never flickers back to whatever passes under it; and no text
 * is selected along the way. The sash keeps its highlight until release,
 * marked by an attribute React does not render, so a re-render mid-drag
 * cannot take it away.
 */
export type SashDragCursor =
  | "col-resize" | "row-resize"
  | "e-resize" | "w-resize" | "n-resize" | "s-resize"
  | "nwse-resize" | "nesw-resize" | "grabbing";

export interface PointerDragOptions {
  readonly pointerId: number;
  /** Where the pointer went down. */
  readonly startX: number;
  readonly startY: number;
  /** The cursor the whole document shows until release. */
  readonly cursor: SashDragCursor;
  /** The handle, marked active until the drag ends; it may unmount meanwhile. */
  readonly sash?: Element | null;
  /** The pointer's travel since it went down, on every move. */
  onMove(deltaX: number, deltaY: number): void;
  onEnd?(): void;
}

export interface SashDragOptions {
  readonly pointerId: number;
  /** Where the pointer went down, along `axis`. */
  readonly start: number;
  readonly axis: "x" | "y";
  readonly sash?: Element | null;
  /** The pointer's travel along `axis` since `start`, on every move. */
  onMove(delta: number): void;
  onEnd?(): void;
}

const DRAGGING = "is-sash-dragging";
const CURSOR = "--sash-drag-cursor";
const ACTIVE = "data-sash-active";

/**
 * Change the cursor the document shows for the drag in progress: a sash at
 * the end of its travel shows the one direction left (`sash.ts` `updateStyle`).
 */
export function setSashDragCursor(cursor: SashDragCursor): void {
  const root = document.documentElement;
  if (root.classList.contains(DRAGGING)) root.style.setProperty(CURSOR, cursor);
}

/**
 * Show one cursor over the whole document and select no text until the
 * returned release runs; a View dragged by its header holds it the way a
 * sash drag does.
 */
export function holdDocumentDragCursor(cursor: SashDragCursor): () => void {
  const root = document.documentElement;
  root.classList.add(DRAGGING);
  root.style.setProperty(CURSOR, cursor);
  return () => {
    root.classList.remove(DRAGGING);
    root.style.removeProperty(CURSOR);
  };
}

/** Follow one drag in two dimensions; the returned cleanup is idempotent. */
export function beginPointerDrag({
  pointerId,
  startX,
  startY,
  cursor,
  sash,
  onMove,
  onEnd,
}: PointerDragOptions): () => void {
  const release = holdDocumentDragCursor(cursor);
  sash?.setAttribute(ACTIVE, "");
  let active = true;
  const move = (event: PointerEvent) => {
    if (event.pointerId !== pointerId) return;
    onMove(event.clientX - startX, event.clientY - startY);
  };
  const up = (event: PointerEvent) => {
    if (event.pointerId === pointerId) cleanup();
  };
  const cleanup = () => {
    if (!active) return;
    active = false;
    window.removeEventListener("pointermove", move);
    window.removeEventListener("pointerup", up);
    window.removeEventListener("pointercancel", up);
    window.removeEventListener("blur", cleanup);
    release();
    sash?.removeAttribute(ACTIVE);
    onEnd?.();
  };
  window.addEventListener("pointermove", move);
  window.addEventListener("pointerup", up);
  window.addEventListener("pointercancel", up);
  window.addEventListener("blur", cleanup);
  return cleanup;
}

/** Follow one sash along its axis; the returned cleanup is idempotent. */
export function beginSashDrag({
  pointerId,
  start,
  axis,
  sash,
  onMove,
  onEnd,
}: SashDragOptions): () => void {
  return beginPointerDrag({
    pointerId,
    startX: start,
    startY: start,
    cursor: axis === "x" ? "col-resize" : "row-resize",
    sash,
    onMove: (deltaX, deltaY) => onMove(axis === "x" ? deltaX : deltaY),
    onEnd,
  });
}
