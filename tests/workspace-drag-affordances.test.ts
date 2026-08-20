import { describe, expect, test } from "bun:test";
import {
  applySplitToggle,
  isSplitToggleModifier,
} from "../src/components/workbench/WorkspaceTabDnd";
import {
  dockSashGeometry,
  panelPositionAt,
} from "../src/components/workbench/WorkbenchDockHost";

describe("Editor drag modifiers", () => {
  test("reads the toggle chord per platform", () => {
    const alt = { altKey: true, shiftKey: false };
    const shift = { altKey: false, shiftKey: true };
    expect(isSplitToggleModifier(alt, "Win32")).toBe(true);
    expect(isSplitToggleModifier(shift, "Win32")).toBe(false);
    expect(isSplitToggleModifier(shift, "MacIntel")).toBe(true);
    expect(isSplitToggleModifier(alt, "MacIntel")).toBe(false);
  });

  test("inverts merge and split when the chord is held", () => {
    const pane = { kind: "pane", paneId: "pane-1", index: 2 } as const;
    const split = { kind: "split", paneId: "pane-1", direction: "up" } as const;

    expect(applySplitToggle(pane, false)).toBe(pane);
    expect(applySplitToggle(split, false)).toBe(split);

    // A drop that would have merged splits instead...
    expect(applySplitToggle(pane, true)).toEqual({
      kind: "split",
      paneId: "pane-1",
      direction: "right",
    });
    // ...and a drop on a split edge merges to the end of that Pane instead.
    expect(applySplitToggle(split, true)).toMatchObject({
      kind: "pane",
      paneId: "pane-1",
    });
  });
});

describe("Panel placement geometry", () => {
  const shell = { left: 0, top: 0, width: 1000, height: 800 };

  test("claims each edge and leaves the middle as a dead zone", () => {
    expect(panelPositionAt(shell, 100, 400, "bottom")).toBe("left");
    expect(panelPositionAt(shell, 900, 400, "bottom")).toBe("right");
    expect(panelPositionAt(shell, 500, 780, "left")).toBe("bottom");
    // The centre resolves to wherever the Panel already is, so an aimless drag
    // returns it home rather than moving it somewhere arbitrary.
    expect(panelPositionAt(shell, 500, 400, "right")).toBe("right");
    expect(panelPositionAt(shell, 500, 400, "bottom")).toBe("bottom");
  });

  test("prefers the bottom edge where edges overlap in a corner", () => {
    expect(panelPositionAt(shell, 40, 780, "right")).toBe("bottom");
  });
});

describe("Dock sash geometry", () => {
  test("tracks the axis and grow direction each Region is docked against", () => {
    expect(dockSashGeometry("primarySidebar", "bottom"))
      .toEqual({ axis: "x", grow: 1 });
    expect(dockSashGeometry("secondarySidebar", "bottom"))
      .toEqual({ axis: "x", grow: -1 });
    // The Panel follows its own placement, not a fixed axis.
    expect(dockSashGeometry("bottomPanel", "bottom"))
      .toEqual({ axis: "y", grow: -1 });
    expect(dockSashGeometry("bottomPanel", "left"))
      .toEqual({ axis: "x", grow: 1 });
    expect(dockSashGeometry("bottomPanel", "right"))
      .toEqual({ axis: "x", grow: -1 });
  });
});
