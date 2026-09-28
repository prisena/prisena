import { describe, expect, test } from "bun:test";
import type {
  WorkspaceSplitDirection,
  WorkspaceSplitNode,
} from "../src/types";
import {
  getLeafPaneIds,
  splitPaneNode,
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
