import { describe, expect, test } from "bun:test";
import type {
  WorkspaceSplitDirection,
  WorkspaceSplitNode,
} from "../src/types";
import {
  EDITOR_GROUP_MINIMUM_SIZE,
  getLeafPaneIds,
  minimumSplitExtent,
  splitPaneNode,
  splitRatioBounds,
} from "../src/workbench/layoutTree";

describe("recursive Workspace Split Tree", () => {
  const cases: Array<{
    direction: WorkspaceSplitDirection;
    orientation: "horizontal" | "vertical";
    leaves: string[];
  }> = [
    { direction: "left", orientation: "vertical", leaves: ["new", "origin"] },
    { direction: "right", orientation: "vertical", leaves: ["origin", "new"] },
    { direction: "up", orientation: "horizontal", leaves: ["new", "origin"] },
    { direction: "down", orientation: "horizontal", leaves: ["origin", "new"] },
  ];

  for (const { direction, orientation, leaves } of cases) {
    test(`inserts a ${direction} group with stable visual order`, () => {
      const result = splitPaneNode(
        { kind: "pane", paneId: "origin" },
        "origin",
        "new",
        "split-1",
        direction,
      );
      expect(result.kind === "split" ? result.orientation : null).toBe(orientation);
      expect(getLeafPaneIds(result)).toEqual(leaves);
    });
  }

  test("changes only the targeted leaf in an existing nested layout", () => {
    const existing: WorkspaceSplitNode = {
      kind: "split",
      id: "root",
      orientation: "vertical",
      ratio: 55,
      first: { kind: "pane", paneId: "left" },
      second: { kind: "pane", paneId: "right" },
    };
    const result = splitPaneNode(
      existing,
      "right",
      "bottom-right",
      "nested",
      "down",
    );
    expect(getLeafPaneIds(result)).toEqual(["left", "right", "bottom-right"]);
    expect(result.kind === "split" ? result.first : null).toBe(existing.first);
    expect(result.kind === "split" && result.second.kind === "split" ? result.second.orientation : null)
      .toBe("horizontal");
  });
});

describe("Editor Split divider bounds (ADR-0174)", () => {
  const pane = (paneId: string): WorkspaceSplitNode => ({ kind: "pane", paneId });
  const split = (
    orientation: "horizontal" | "vertical",
    first: WorkspaceSplitNode,
    second: WorkspaceSplitNode,
  ): Extract<WorkspaceSplitNode, { kind: "split" }> => ({
    kind: "split", id: "split", orientation, ratio: 50, first, second,
  });

  test("measures a subtree's least room from Code-OSS's Editor Group minimum", () => {
    expect(EDITOR_GROUP_MINIMUM_SIZE).toEqual({ width: 220, height: 90 });
    // Side by side they add up with the 8px gutter; stacked they take the
    // largest of them.
    const columns = split("vertical", pane("a"), split("vertical", pane("b"), pane("c")));
    expect(minimumSplitExtent(columns, "width")).toBe(220 * 3 + 8 * 2);
    expect(minimumSplitExtent(columns, "height")).toBe(90);
    const rows = split("horizontal", pane("a"), split("vertical", pane("b"), pane("c")));
    expect(minimumSplitExtent(rows, "width")).toBe(448);
    expect(minimumSplitExtent(rows, "height")).toBe(188);
  });

  test("lets the divider go anywhere that leaves each side its minimum", () => {
    // 1008px across leaves 1000px beside the gutter: 22% to 78%.
    expect(splitRatioBounds(split("vertical", pane("a"), pane("b")), 1008)).toEqual({
      minimum: 22,
      maximum: 78,
    });
    // The second side holds two Groups side by side, so it needs 448px.
    const nested = splitRatioBounds(
      split("vertical", pane("a"), split("vertical", pane("b"), pane("c"))),
      1008,
    );
    expect(nested?.minimum).toBe(22);
    expect(nested?.maximum).toBeCloseTo(55.2, 10);
    // Too small for both minimums, the divider stays where it is.
    expect(splitRatioBounds(split("vertical", pane("a"), pane("b")), 447)).toBeNull();
    expect(splitRatioBounds(split("horizontal", pane("a"), pane("b")), 188)).toEqual({
      minimum: 50,
      maximum: 50,
    });
  });
});
