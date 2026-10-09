/**
 * Where the Settings window stands once the reader has moved or resized it,
 * as Code-OSS's modal editor keeps itself (ADR-0174): any edge or corner
 * resizes it down to 400×300 and up to the area below the title bar, and its
 * header moves it within that area, settling back into the centre within
 * 20px of it. Until then — and after a double-clicked edge — the window keeps
 * the stylesheet's centred default geometry.
 */
export interface SettingsWindowGeometry {
  readonly width: number;
  readonly height: number;
  /** `null` while the window stays centred. */
  readonly position: { readonly left: number; readonly top: number } | null;
}

export interface SettingsWindowFrame {
  readonly left: number;
  readonly top: number;
  readonly width: number;
  readonly height: number;
}

/** The viewport, and the title bar the window stays below. */
export interface SettingsWindowArea {
  readonly width: number;
  readonly height: number;
  readonly top: number;
}

export interface SettingsWindowEdges {
  readonly north?: boolean;
  readonly east?: boolean;
  readonly south?: boolean;
  readonly west?: boolean;
}

/** Code-OSS's `MODAL_MIN_WIDTH` and `MODAL_MIN_HEIGHT`. */
export const SETTINGS_WINDOW_MINIMUM_SIZE = { width: 400, height: 300 } as const;
/** Code-OSS's `MODAL_SNAP_THRESHOLD`. */
const CENTRE_SNAP = 20;

/** The frame a geometry takes in this area: its size, centred or at its own place. */
export function settingsWindowFrame(
  geometry: SettingsWindowGeometry,
  area: SettingsWindowArea,
): SettingsWindowFrame {
  const room = Math.max(area.height - area.top, 0);
  const width = Math.min(geometry.width, area.width);
  const height = Math.min(geometry.height, room);
  if (geometry.position === null) return centred(area, width, height);
  return {
    width,
    height,
    left: clamp(geometry.position.left, 0, Math.max(0, area.width - width)),
    top: clamp(geometry.position.top, area.top, area.top + Math.max(0, room - height)),
  };
}

/**
 * Drag the given edges by the pointer's travel: the opposite edges stay put,
 * the window keeps its minimum, and no edge leaves the area (Code-OSS's
 * `onDidResize` clamp).
 */
export function resizeSettingsWindow(
  start: SettingsWindowFrame,
  edges: SettingsWindowEdges,
  deltaX: number,
  deltaY: number,
  area: SettingsWindowArea,
): SettingsWindowGeometry {
  const minimum = SETTINGS_WINDOW_MINIMUM_SIZE;
  let width = Math.max(minimum.width, start.width + (edges.east ? deltaX : edges.west ? -deltaX : 0));
  let height = Math.max(minimum.height, start.height + (edges.south ? deltaY : edges.north ? -deltaY : 0));
  let left = edges.west ? start.left + start.width - width : start.left;
  let top = edges.north ? start.top + start.height - height : start.top;
  if (left < 0) {
    width += left;
    left = 0;
  }
  if (top < area.top) {
    height += top - area.top;
    top = area.top;
  }
  width = Math.min(width, area.width - left);
  height = Math.min(height, area.height - top);
  return { width, height, position: { left, top } };
}

/**
 * Move the window by the pointer's travel, inside the area; within 20px of
 * the centre on both axes it settles there and stays centred from then on.
 */
export function moveSettingsWindow(
  start: SettingsWindowFrame,
  deltaX: number,
  deltaY: number,
  area: SettingsWindowArea,
): SettingsWindowGeometry {
  const left = clamp(start.left + deltaX, 0, Math.max(0, area.width - start.width));
  const top = clamp(start.top + deltaY, area.top, Math.max(area.top, area.height - start.height));
  const centre = centred(area, start.width, start.height);
  const settles = Math.abs(left - centre.left) < CENTRE_SNAP && Math.abs(top - centre.top) < CENTRE_SNAP;
  return {
    width: start.width,
    height: start.height,
    position: settles ? null : { left, top },
  };
}

/**
 * Centred in the area below the title bar, where the stylesheet centres the
 * default window, so settling into the centre never moves it from there.
 */
function centred(area: SettingsWindowArea, width: number, height: number): SettingsWindowFrame {
  return {
    width,
    height,
    left: (area.width - width) / 2,
    top: area.top + Math.max(0, (area.height - area.top - height) / 2),
  };
}

function clamp(value: number, minimum: number, maximum: number): number {
  return Math.min(maximum, Math.max(minimum, value));
}
