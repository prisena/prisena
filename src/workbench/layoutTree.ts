import type { PaneId, WorkspaceSplitNode } from "../types";

/** Generic tree helper; the reducer separately enforces its current two-leaf cap. */
export function splitPaneNode(
  node: WorkspaceSplitNode,
  targetPaneId: PaneId,
  newPaneId: PaneId,
  splitId: string,
  orientation: "horizontal" | "vertical" = "vertical",
  ratio = 50,
): WorkspaceSplitNode {
  if (node.kind === "pane") {
    if (node.paneId !== targetPaneId) return node;
    return {
      kind: "split",
      id: splitId,
      orientation,
      ratio: clampSplitRatio(ratio),
      first: node,
      second: { kind: "pane", paneId: newPaneId },
    };
  }
  return {
    ...node,
    first: splitPaneNode(
      node.first,
      targetPaneId,
      newPaneId,
      splitId,
      orientation,
      ratio,
    ),
    second: splitPaneNode(
      node.second,
      targetPaneId,
      newPaneId,
      splitId,
      orientation,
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
  return Math.min(70, Math.max(30, Math.round(ratio)));
}
