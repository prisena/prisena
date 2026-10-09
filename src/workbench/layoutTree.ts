import type {
  PaneId,
  WorkspaceSplitDirection,
  WorkspaceSplitNode,
} from "../types";

/** Insert one Pane beside a leaf while preserving the rest of the recursive tree. */
export function splitPaneNode(
  node: WorkspaceSplitNode,
  targetPaneId: PaneId,
  newPaneId: PaneId,
  splitId: string,
  direction: WorkspaceSplitDirection = "right",
  ratio = 50,
): WorkspaceSplitNode {
  if (node.kind === "pane") {
    if (node.paneId !== targetPaneId) return node;
    const newPane: WorkspaceSplitNode = { kind: "pane", paneId: newPaneId };
    const insertBefore = direction === "left" || direction === "up";
    return {
      kind: "split",
      id: splitId,
      orientation: direction === "left" || direction === "right"
        ? "vertical"
        : "horizontal",
      ratio: clampSplitRatio(ratio),
      first: insertBefore ? newPane : node,
      second: insertBefore ? node : newPane,
    };
  }
  return {
    ...node,
    first: splitPaneNode(
      node.first,
      targetPaneId,
      newPaneId,
      splitId,
      direction,
      ratio,
    ),
    second: splitPaneNode(
      node.second,
      targetPaneId,
      newPaneId,
      splitId,
      direction,
      ratio,
    ),
  };
}

export function removePaneNode(
  node: WorkspaceSplitNode,
  paneId: PaneId,
): WorkspaceSplitNode | null {
  if (node.kind === "pane") return node.paneId === paneId ? null : node;
  const first = removePaneNode(node.first, paneId);
  const second = removePaneNode(node.second, paneId);
  if (!first) return second;
  if (!second) return first;
  return { ...node, first, second };
}

export function getLeafPaneIds(node: WorkspaceSplitNode): PaneId[] {
  return node.kind === "pane"
    ? [node.paneId]
    : [...getLeafPaneIds(node.first), ...getLeafPaneIds(node.second)];
}

export function setSplitRatio(
  node: WorkspaceSplitNode,
  splitId: string,
  ratio: number,
): WorkspaceSplitNode {
  if (node.kind === "pane") return node;
  if (node.id === splitId) return { ...node, ratio: clampSplitRatio(ratio) };
  return {
    ...node,
    first: setSplitRatio(node.first, splitId, ratio),
    second: setSplitRatio(node.second, splitId, ratio),
  };
}

/**
 * A Split's share for its first side, in percent: any finite share strictly
 * inside the Split, to a hundredth. Where the divider may actually go is
 * measured in pixels — each side keeps its Editor Groups' minimum
 * (`splitRatioBounds`, ADR-0174) — so this only refuses a share no layout
 * could draw.
 */
function clampSplitRatio(ratio: number): number {
  if (!Number.isFinite(ratio)) return 50;
  return Math.min(99, Math.max(1, Math.round(ratio * 100) / 100));
}

/**
 * The smallest Editor Group a divider leaves: Code-OSS's
 * `DEFAULT_EDITOR_MIN_DIMENSIONS` width, and a height that keeps Prisena's
 * 54px Tab band with a little of its page under it.
 */
export const EDITOR_GROUP_MINIMUM_SIZE = { width: 220, height: 90 } as const;
/** The Split track between two sides (`--shell-gutter`). */
export const SPLIT_GUTTER = 8;

/**
 * The least room a subtree takes along one axis without any Group falling
 * below its minimum. Across the axis that is the largest side's. Along it a
 * nested Split keeps its own share as its room grows or shrinks — the
 * divider above it does not rebalance it — so it needs enough room for the
 * side its share squeezes most.
 */
export function minimumSplitExtent(
  node: WorkspaceSplitNode,
  axis: "width" | "height",
): number {
  if (node.kind === "pane") return EDITOR_GROUP_MINIMUM_SIZE[axis];
  const first = minimumSplitExtent(node.first, axis);
  const second = minimumSplitExtent(node.second, axis);
  if ((node.orientation === "vertical") !== (axis === "width")) return Math.max(first, second);
  const share = node.ratio / 100;
  return SPLIT_GUTTER + Math.max(first / share, second / (1 - share));
}

/**
 * Where a Split's divider may stand in a container `extent` pixels long, as a
 * share of the room beside the gutter: never past where a side would fall
 * below its minimum. A side the window already squeezed below it may still
 * grow — the divider only refuses to squeeze it further — so a cramped Split
 * never freezes. `null` when the container has no room at all.
 */
export function splitRatioBounds(
  node: Extract<WorkspaceSplitNode, { kind: "split" }>,
  extent: number,
): { readonly minimum: number; readonly maximum: number } | null {
  const axis = node.orientation === "vertical" ? "width" : "height";
  const room = extent - SPLIT_GUTTER;
  if (!Number.isFinite(room) || room <= 0) return null;
  const first = (minimumSplitExtent(node.first, axis) / room) * 100;
  const second = 100 - (minimumSplitExtent(node.second, axis) / room) * 100;
  return { minimum: Math.min(node.ratio, first), maximum: Math.max(node.ratio, second) };
}
