import { expect, test } from "bun:test";
import { gridBoundsOverlap, hasVisibleGridRow, intersectGridBounds } from "../src/components/table/gridVisibility";

const viewport = { top: 44, bottom: 180, left: 0, right: 480 };

test("grid visibility requires positive row content in both viewport axes", () => {
  expect(gridBoundsOverlap({ top: 40, bottom: 60, left: 0, right: 100 }, viewport)).toBe(true);
  expect(gridBoundsOverlap({ top: 0, bottom: 44, left: 0, right: 100 }, viewport)).toBe(false);
  expect(gridBoundsOverlap({ top: 180, bottom: 212, left: 0, right: 100 }, viewport)).toBe(false);
  expect(gridBoundsOverlap({ top: 60, bottom: 92, left: 480, right: 600 }, viewport)).toBe(false);
  expect(gridBoundsOverlap({ top: 60, bottom: 92, left: 0, right: 0 }, viewport)).toBe(false);
});

test("an ancestor or window clip cannot turn overscan into visible content", () => {
  const clipped = intersectGridBounds(viewport, { top: 0, bottom: 100, left: 0, right: 480 });
  expect(gridBoundsOverlap({ top: 100, bottom: 132, left: 0, right: 100 }, clipped)).toBe(false);
  expect(gridBoundsOverlap({ top: 90, bottom: 122, left: 0, right: 100 }, clipped)).toBe(true);
  const collapsed = intersectGridBounds(viewport, { top: 0, bottom: 0, left: 0, right: 480 });
  expect(gridBoundsOverlap({ top: 60, bottom: 92, left: 0, right: 100 }, collapsed)).toBe(false);
});

function diagnosticDom({ ancestors = 0, visibleRow = 0, ownerVisible = true } = {}) {
  let reads = 0;
  const node = () => ({
    parentElement: null as object | null,
    visibility: "visible",
    getBoundingClientRect: () => ({ top: 60, bottom: 92, left: 0, right: 100 }),
  });
  const row = node();
  const owner = {
    visibilityState: ownerVisible ? "visible" : "hidden",
    defaultView: {
      innerWidth: 480, innerHeight: 200,
      getComputedStyle: (element: { visibility: string }) => ({
        visibility: element.visibility, overflowX: "visible", overflowY: "visible",
      }),
    },
    getElementById(id: string) {
      reads += 1;
      row.visibility = id === `grid-row-${visibleRow}` ? "visible" : "hidden";
      return row;
    },
  };
  const viewport = {
    ...node(), ownerDocument: owner, clientWidth: 480, clientHeight: 180,
    clientTop: 0, clientLeft: 0,
    getBoundingClientRect: () => ({ top: 0, bottom: 180, left: 0, right: 480 }),
  };
  for (let index = 0; index < ancestors; index += 1) {
    const parent = node();
    parent.parentElement = viewport.parentElement;
    viewport.parentElement = parent;
  }
  return { viewport: viewport as unknown as HTMLElement, get reads() { return reads; } };
}

test("visible-row DOM inspection is capped at 64 candidate rows and ancestors", () => {
  const last = diagnosticDom({ ancestors: 64, visibleRow: 63 });
  expect(hasVisibleGridRow(last.viewport, 44, 0, 100, "grid")).toBe(true);
  expect(last.reads).toBe(64);
  const beyond = diagnosticDom({ visibleRow: 64 });
  expect(hasVisibleGridRow(beyond.viewport, 44, 0, 100, "grid")).toBe(false);
  expect(beyond.reads).toBe(64);
  const deep = diagnosticDom({ ancestors: 65 });
  expect(hasVisibleGridRow(deep.viewport, 44, 0, 100, "grid")).toBe(false);
  expect(deep.reads).toBe(0);
});

test("the viewport owner document decides visibility before any row inspection", () => {
  const hiddenOwner = diagnosticDom({ ownerVisible: false });
  expect(hasVisibleGridRow(hiddenOwner.viewport, 44, 0, 1, "grid")).toBe(false);
  expect(hiddenOwner.reads).toBe(0);
});
