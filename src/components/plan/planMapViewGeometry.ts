import { clamp } from "../../shared/math";
import { PLAN_MAP_INDENT } from "./planMapModel";

export const PLAN_MAP_BASE_ROW_HEIGHT = 55;
export const PLAN_MAP_BASE_NODE_HEIGHT = 48;
export const PLAN_MAP_OVERSCAN = 8;
export const PLAN_MAP_MINIMUM_SCALE = 0.8;
export const PLAN_MAP_MAXIMUM_SCALE = 1.2;
export const PLAN_MAP_SCALE_STEP = 0.1;

export function planMapViewportRange({
  itemCount,
  rowHeight,
  scrollTop,
  viewportHeight,
}: {
  itemCount: number;
  rowHeight: number;
  scrollTop: number;
  viewportHeight: number;
}) {
  if (itemCount <= 0) return null;
  const safeRowHeight = Math.max(1, rowHeight);
  const maximumScrollTop = Math.max(0, itemCount * safeRowHeight - viewportHeight);
  const safeScrollTop = clamp(scrollTop, 0, maximumScrollTop);
  const start = clamp(Math.floor(safeScrollTop / safeRowHeight), 0, itemCount - 1);
  const end = clamp(
    Math.max(start + 1, Math.ceil((safeScrollTop + viewportHeight) / safeRowHeight)),
    start + 1,
    itemCount,
  );
  return { start, end };
}

export function nodeDomId(mapId: string, index: number) {
  return `${mapId}-node-${index}`;
}

export function connectorX(depth: number, scale: number) {
  return 30 + Math.round(depth * PLAN_MAP_INDENT * scale);
}

export function connectorY(index: number, rowHeight: number, nodeHeight: number) {
  return index * rowHeight + 3 + Math.round(nodeHeight / 2);
}

export function roundScale(value: number) {
  return Math.round(value * 100) / 100;
}
