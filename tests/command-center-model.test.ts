import { describe, expect, test } from "bun:test";
import {
  commandRouteLabel,
  isCommandCenterShortcut,
  nextCommandCenterIndex,
} from "../src/components/workbench/CommandCenter";
import { nextStructuralNavigationIndex } from "../src/components/workbench/StructuralQuickNavigation";

describe("bounded Command Center keyboard model", () => {
  test("labels every shared Run page by its own page", () => {
    const t = ((key: string) => key) as Parameters<typeof commandRouteLabel>[1];
    expect(commandRouteLabel({ root: "run", page: "summary" }, t)).toBe("workspace.outlineRunSummary");
    expect(commandRouteLabel({ root: "run", page: "plans" }, t)).toBe("nav.plans");
    expect(commandRouteLabel({ root: "run", page: "results" }, t)).toBe("nav.results");
    expect(commandRouteLabel({ root: "run", page: "arrow" }, t)).toBe("nav.arrow");
  });

  test("admits exactly the fixed macOS Quick Access shortcut", () => {
    expect(isCommandCenterShortcut({
      key: "p",
      metaKey: true,
      shiftKey: false,
      altKey: false,
    })).toBe(true);
    expect(isCommandCenterShortcut({
      key: "P",
      metaKey: true,
      shiftKey: false,
      altKey: false,
    })).toBe(true);
    expect(isCommandCenterShortcut({
      key: "p",
      metaKey: true,
      shiftKey: true,
      altKey: false,
    })).toBe(false);
    expect(isCommandCenterShortcut({
      key: "p",
      metaKey: false,
      shiftKey: false,
      altKey: false,
    })).toBe(false);
  });

  test("wraps arrows and clamps Home and End to the bounded list", () => {
    expect(nextCommandCenterIndex("ArrowDown", 2, 3)).toBe(0);
    expect(nextCommandCenterIndex("ArrowUp", 0, 3)).toBe(2);
    expect(nextCommandCenterIndex("Home", 2, 3)).toBe(0);
    expect(nextCommandCenterIndex("End", 0, 3)).toBe(2);
    expect(nextCommandCenterIndex("Enter", 1, 3)).toBeNull();
    expect(nextCommandCenterIndex("ArrowDown", 0, 0)).toBeNull();
  });
});

describe("Pane structural quick navigation keyboard model", () => {
  test("keeps input focus while arrows wrap through a bounded route list", () => {
    expect(nextStructuralNavigationIndex("ArrowDown", 3, 4)).toBe(0);
    expect(nextStructuralNavigationIndex("ArrowUp", 0, 4)).toBe(3);
    expect(nextStructuralNavigationIndex("Home", 2, 4)).toBe(0);
    expect(nextStructuralNavigationIndex("End", 1, 4)).toBe(3);
    expect(nextStructuralNavigationIndex("Enter", 1, 4)).toBeNull();
    expect(nextStructuralNavigationIndex("ArrowDown", 0, 0)).toBeNull();
  });
});
