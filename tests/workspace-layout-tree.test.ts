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
    ratio = 50,
  ): Extract<WorkspaceSplitNode, { kind: "split" }> => ({
    kind: "split", id: "split", orientation, ratio, first, second,
  });

  test("measures a subtree's least room from Code-OSS's Editor Group minimum", () => {
    expect(EDITOR_GROUP_MINIMUM_SIZE).toEqual({ width: 220, height: 90 });
    // Two Groups side by side at an even share need both minimums and the
    // gutter; stacked across the axis they need only the largest.
    const pair = split("vertical", pane("b"), pane("c"));
    expect(minimumSplitExtent(pair, "width")).toBe(220 + 8 + 220);
    expect(minimumSplitExtent(pair, "height")).toBe(90);
    // A nested Split keeps its share when its room changes, so an uneven one
    // needs room for the side its share squeezes.
    const uneven = split("vertical", pane("b"), pane("c"), 62.6);
    expect(minimumSplitExtent(uneven, "width")).toBeCloseTo(8 + 220 / 0.374, 6);
    const rows = split("horizontal", pane("a"), pair);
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
    // Nested unevenly, its narrow side still keeps 220px at the stop: at
    // 1200px the outer divider stops where C, at 37.4% of its side, has 220.
    const uneven = split("vertical", pane("a"), split("vertical", pane("b"), pane("c"), 62.6), 30);
    const stop = splitRatioBounds(uneven, 1200)!.maximum;
    expect(stop).toBeLessThan(50);
    const nestedRoom = (1192 * (100 - stop)) / 100 - 8;
    expect(nestedRoom * 0.374).toBeCloseTo(220, 6);
  });

  test("lets a side the window squeezed below its minimum grow again", () => {
    // Too small for both minimums, the divider stays where it is.
    expect(splitRatioBounds(split("vertical", pane("a"), pane("b")), 447)).toEqual({
      minimum: 50,
      maximum: 50,
    });
    // A first side at 10% of 1000px is below 220px: the divider may move
    // right to give it room, never further left.
    expect(splitRatioBounds(split("vertical", pane("a"), pane("b"), 10), 1008)).toEqual({
      minimum: 10,
      maximum: 78,
    });
    expect(splitRatioBounds(split("vertical", pane("a"), pane("b")), 8)).toBeNull();
  });
});
