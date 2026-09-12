import { describe, expect, test } from "bun:test";
import {
  PAIMON_MATRIX_OVERSCAN,
  PAIMON_MATRIX_ROW,
  PAIMON_MATRIX_VISIBLE,
  paimonLevelWindowDirection,
  paimonMatrixDensity,
  paimonMatrixPageRows,
  paimonMatrixReveal,
  paimonMatrixTrack,
  paimonMatrixWindow,
} from "../src/components/paimon/paimonMatrixModel";
import { QUICK_LOOK_COLUMN_FLOOR } from "../src/components/quicklook/quickLookModel";

const SPAN = PAIMON_MATRIX_VISIBLE + PAIMON_MATRIX_OVERSCAN * 2;

describe("the Paimon matrix's virtual window", () => {
  test("draws one window and states the rest as two spacer heights", () => {
    const view = paimonMatrixWindow(2048, 0, 0);
    expect(view.from).toBe(0);
    expect(view.to).toBe(SPAN);
    expect(view.leading).toBe(0);
    // Every row the window does not draw is still counted, so the scroll box
    // measures the whole account rather than the part of it on screen.
    expect(view.trailing).toBe((2048 - SPAN) * PAIMON_MATRIX_ROW);
    expect(view.to - view.from + (view.leading + view.trailing) / PAIMON_MATRIX_ROW).toBe(2048);
  });

  test("counts the head row as one pitch and keeps the overscan behind the pointer", () => {
    // Row 40's own top, so the first drawn row is 40 less the overscan.
    const view = paimonMatrixWindow(2048, PAIMON_MATRIX_ROW * 41, null);
    expect(view.from).toBe(40 - PAIMON_MATRIX_OVERSCAN);
    expect(view.leading).toBe((40 - PAIMON_MATRIX_OVERSCAN) * PAIMON_MATRIX_ROW);
  });

  test("never asks for a window past the account's own end", () => {
    const view = paimonMatrixWindow(30, PAIMON_MATRIX_ROW * 4000, null);
    expect(view.to).toBe(30);
    expect(view.from).toBe(30 - SPAN);
    expect(view.trailing).toBe(0);
  });

  test("a shorter account than the window is drawn whole", () => {
    const view = paimonMatrixWindow(4, 0, 0);
    expect(view).toEqual({ from: 0, to: 4, leading: 0, trailing: 0 });
  });

  test("an arrow key carries the window with the stop rather than past it", () => {
    // "The virtualizer scrolls it into view", as arithmetic: a row already in
    // the band moves nothing, and one past either end brings the band to it.
    const settled = PAIMON_MATRIX_ROW * 41;
    expect(paimonMatrixReveal(settled, 41)).toBe(settled);
    expect(paimonMatrixReveal(settled, 3)).toBe(PAIMON_MATRIX_ROW * 3);
    expect(paimonMatrixReveal(settled, 900))
      .toBe(PAIMON_MATRIX_ROW * (901 - PAIMON_MATRIX_VISIBLE));
    // The head row is the one row always in view, so reaching it is the top.
    expect(paimonMatrixReveal(settled, -1)).toBe(0);
    expect(paimonMatrixReveal(0, 0)).toBe(0);
  });

  test("reveals against the measured viewport instead of a nineteen-row assumption", () => {
    const viewport = PAIMON_MATRIX_ROW * 6;
    const stickyPitch = PAIMON_MATRIX_ROW;
    // Five body rows fit below the sticky head. The sixth therefore advances
    // the real scroll position by one pitch rather than remaining covered at
    // the bottom of this shorter viewport.
    expect(paimonMatrixPageRows(viewport, stickyPitch)).toBe(5);
    expect(paimonMatrixReveal(0, 5, viewport, stickyPitch)).toBe(PAIMON_MATRIX_ROW);
    // Moving back up must put the row below the sticky head, rather than merely
    // asking native scrollIntoView for the nearest edge behind that overlay.
    expect(paimonMatrixReveal(PAIMON_MATRIX_ROW, 0, viewport, stickyPitch)).toBe(0);

    // A wrapped head spends two pitches and leaves four full body rows. Row 4
    // starts after that measured head, so revealing it advances one pitch.
    const wrappedHead = PAIMON_MATRIX_ROW * 2;
    expect(paimonMatrixPageRows(viewport, wrappedHead)).toBe(4);
    expect(paimonMatrixReveal(0, 4, viewport, wrappedHead)).toBe(PAIMON_MATRIX_ROW);
  });

  test("the focused row is always drawn, wherever the scroll position is", () => {
    // The roving tab stop is the picture's ONE tab stop: a focused row the
    // scroll position had elided would drop it out of the document entirely.
    const far = paimonMatrixWindow(2048, 0, 900);
    expect(far.from).toBeLessThanOrEqual(900);
    expect(far.to).toBeGreaterThan(900);
    const back = paimonMatrixWindow(2048, PAIMON_MATRIX_ROW * 901, 3);
    expect(back.from).toBe(3);
    expect(back.to).toBeGreaterThan(3);
  });
});

describe("the density a column track earns", () => {
  test("a wide card prints the second in-cell line, a narrow one does not", () => {
    expect(paimonMatrixDensity(1200, 4)).toBe("wide");
    expect(paimonMatrixDensity(1200, 48)).toBe("compact");
    expect(paimonMatrixDensity(420, 4)).toBe("compact");
    // Nothing is measured before the card is: an unmeasured picture is compact,
    // which is the form that reads at every width.
    expect(paimonMatrixDensity(0, 12)).toBe("compact");
  });

  test("a track never narrows past the floor a fill needs to be a mark", () => {
    expect(paimonMatrixTrack(300, 48)).toBe(QUICK_LOOK_COLUMN_FLOOR);
    expect(paimonMatrixTrack(1200, 0)).toBe(0);
  });
});

describe("where a level's files are when none of them is in the window", () => {
  const levels = (...values: number[]) => values.map((level) => ({ level }));

  test("a level-ordered window says which side of it the level lies on", () => {
    const items = levels(3, 3, 4);
    expect(paimonLevelWindowDirection(items, 0, { offset: 10, total: 40 })).toBe("earlier");
    expect(paimonLevelWindowDirection(items, 6, { offset: 10, total: 40 })).toBe("later");
  });

  test("it says nothing when the sequence has no such side", () => {
    const items = levels(0, 1, 2);
    // Nothing precedes the first window, and nothing follows the last one.
    expect(paimonLevelWindowDirection(items, -1, { offset: 0, total: 3 })).toBeNull();
    expect(paimonLevelWindowDirection(items, 5, { offset: 0, total: 3 })).toBeNull();
  });

  test("a level between two the window holds is not a direction", () => {
    expect(paimonLevelWindowDirection(levels(0, 5), 3, { offset: 4, total: 40 })).toBeNull();
  });

  test("an unordered or empty window states nothing at all", () => {
    // Package B orders a bucket's file window by level; until every window a
    // picture can be handed is ordered, an unordered one earns the generic
    // sentence rather than a guess dressed as a fact.
    expect(paimonLevelWindowDirection(levels(4, 0, 2), 9, { offset: 4, total: 40 })).toBeNull();
    expect(paimonLevelWindowDirection([], 1, { offset: 0, total: 0 })).toBeNull();
  });
});
