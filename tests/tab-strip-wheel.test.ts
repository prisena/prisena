import { describe, expect, test } from "bun:test";
import { tabStripWheelDelta } from "../src/components/workbench/tabStripWheel";

describe("Tab strip wheel mapping", () => {
  test("maps a vertical wheel over an overflowing strip to horizontal scroll", () => {
    expect(tabStripWheelDelta({ deltaX: 0, deltaY: 120, overflowing: true })).toBe(120);
    expect(tabStripWheelDelta({ deltaX: 0, deltaY: -48, overflowing: true })).toBe(-48);
    // A mostly-vertical trackpad swipe still counts as vertical.
    expect(tabStripWheelDelta({ deltaX: 3, deltaY: -40, overflowing: true })).toBe(-40);
  });

  test("leaves a horizontal wheel to the strip's own axis", () => {
    expect(tabStripWheelDelta({ deltaX: 90, deltaY: 0, overflowing: true })).toBeNull();
    expect(tabStripWheelDelta({ deltaX: -90, deltaY: 12, overflowing: true })).toBeNull();
  });

  test("keeps the gesture for the page when the strip does not overflow", () => {
    expect(tabStripWheelDelta({ deltaX: 0, deltaY: 120, overflowing: false })).toBeNull();
    expect(tabStripWheelDelta({ deltaX: 90, deltaY: 0, overflowing: false })).toBeNull();
  });

  test("does not read a tie as vertical", () => {
    expect(tabStripWheelDelta({ deltaX: 40, deltaY: 40, overflowing: true })).toBeNull();
    expect(tabStripWheelDelta({ deltaX: -40, deltaY: 40, overflowing: true })).toBeNull();
    expect(tabStripWheelDelta({ deltaX: 0, deltaY: 0, overflowing: true })).toBeNull();
  });
});
