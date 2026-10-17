import { describe, expect, test } from "bun:test";
import {
  commandRouteLabel,
  isCommandCenterShortcut,
  nextCommandCenterIndex,
} from "../src/components/workbench/CommandCenter";
import { nextStructuralNavigationIndex } from "../src/components/workbench/StructuralQuickNavigation";
import { interpolate, messages, type MessageKey } from "../src/i18n";

const interpolatingT = (key: MessageKey, values?: Record<string, string | number>) => interpolate(messages[key], values);

describe("bounded Command Center keyboard model", () => {
  test("labels every Run page address by its view and second view (ADR-0182)", () => {
    const t = interpolatingT as Parameters<typeof commandRouteLabel>[1];
    expect(commandRouteLabel({ root: "run", view: "results", part: "rows" }, t)).toBe("Results › Rows");
    expect(commandRouteLabel({ root: "run", view: "results", part: "batches" }, t)).toBe("Results › Batches");
    expect(commandRouteLabel({ root: "run", view: "plan", phase: "physical.executed" }, t)).toBe("Plan › physical.executed");
    expect(commandRouteLabel({ root: "run", view: "plan", phase: null }, t)).toBe("Plan");
    expect(commandRouteLabel({ root: "run", view: "profile", part: "operators" }, t)).toBe("Profile › Operators");
    expect(commandRouteLabel({ root: "run", view: "profile", part: "observations" }, t)).toBe("Profile › Observations");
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
