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

function clampSplitRatio(ratio: number): number {
  if (!Number.isFinite(ratio)) return 50;
  return Math.min(90, Math.max(10, Math.round(ratio)));
}
