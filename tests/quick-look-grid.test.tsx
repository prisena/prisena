import { describe, expect, test } from "bun:test";
import {
  QUICK_LOOK_LEAD_TRACK,
  QUICK_LOOK_ROW,
  QUICK_LOOK_ROW_OVERSCAN,
  QUICK_LOOK_VISIBLE_ROWS,
  quickLookCellTrack,
  quickLookDensity,
  quickLookGridFocus,
  quickLookPageRows,
  quickLookRowHeadTrack,
  quickLookRowReveal,
  quickLookRowWindow,
} from "../plugins/formats/parquet/frontend/quicklook/quickLookGrid";
import {
  QUICK_LOOK_COLUMN_EXPANDED_CAP,
  QUICK_LOOK_COLUMN_FLOOR,
  QUICK_LOOK_ROW_HEAD_TRACK,
  quickLookColumnTracks,
} from "../plugins/formats/parquet/frontend/quicklook/quickLookModel";
import { head, load } from "./quickLookFixtures";

/**
 * The grid's own arithmetic (ADR-0087, Phase 13).
 *
 * The review of 2026-09-12 gave the shared picture its scroll box, virtual
 * window and roving keyboard; the assertions are that phase's.
 */

const SPAN = QUICK_LOOK_VISIBLE_ROWS + QUICK_LOOK_ROW_OVERSCAN * 2;

describe("the picture's virtual window", () => {
  test("draws one window and states the rest as two spacer heights", () => {
    const view = quickLookRowWindow(2048, 0, 0);
    expect(view.from).toBe(0);
    expect(view.to).toBe(SPAN);
    expect(view.leading).toBe(0);
    // Every row the window does not draw is still counted, so the scroll box
    // measures the whole account rather than the part of it on screen.
    expect(view.trailing).toBe((2048 - SPAN) * QUICK_LOOK_ROW);
    expect(view.to - view.from + (view.leading + view.trailing) / QUICK_LOOK_ROW).toBe(2048);
  });

  test("counts the head row as one pitch and keeps the overscan behind the pointer", () => {
    // Row 40's own top, so the first drawn row is 40 less the overscan.
    const view = quickLookRowWindow(2048, QUICK_LOOK_ROW * 41, null);
    expect(view.from).toBe(40 - QUICK_LOOK_ROW_OVERSCAN);
    expect(view.leading).toBe((40 - QUICK_LOOK_ROW_OVERSCAN) * QUICK_LOOK_ROW);
  });

  test("never asks for a window past the account's own end", () => {
    const view = quickLookRowWindow(30, QUICK_LOOK_ROW * 4000, null);
    expect(view.to).toBe(30);
    expect(view.from).toBe(30 - SPAN);
    expect(view.trailing).toBe(0);
  });

  test("a shorter account than the window is drawn whole", () => {
    const view = quickLookRowWindow(4, 0, 0);
    expect(view).toEqual({ from: 0, to: 4, leading: 0, trailing: 0 });
  });

  test("an arrow key carries the window with the stop rather than past it", () => {
    // "The virtualizer scrolls it into view", as arithmetic: a row already in
    // the band moves nothing, and one past either end brings the band to it.
    const settled = QUICK_LOOK_ROW * 41;
    expect(quickLookRowReveal(settled, 41)).toBe(settled);
    expect(quickLookRowReveal(settled, 3)).toBe(QUICK_LOOK_ROW * 3);
    expect(quickLookRowReveal(settled, 900))
      .toBe(QUICK_LOOK_ROW * (901 - QUICK_LOOK_VISIBLE_ROWS));
    // The head row is the one row always in view, so reaching it is the top.
    expect(quickLookRowReveal(settled, -1)).toBe(0);
    expect(quickLookRowReveal(0, 0)).toBe(0);
  });

  test("reveals against the measured viewport instead of a nineteen-row assumption", () => {
    const viewport = QUICK_LOOK_ROW * 6;
    const stickyPitch = QUICK_LOOK_ROW;
    // Five body rows fit below the sticky head. The sixth therefore advances
    // the real scroll position by one pitch rather than remaining covered at
    // the bottom of this shorter viewport.
    expect(quickLookPageRows(viewport, stickyPitch)).toBe(5);
    expect(quickLookRowReveal(0, 5, viewport, stickyPitch)).toBe(QUICK_LOOK_ROW);
    // Moving back up must put the row below the sticky head, rather than merely
    // asking native scrollIntoView for the nearest edge behind that overlay.
    expect(quickLookRowReveal(QUICK_LOOK_ROW, 0, viewport, stickyPitch)).toBe(0);

    // A wrapped head spends two pitches and leaves four full body rows. Row 4
    // starts after that measured head, so revealing it advances one pitch.
    const wrappedHead = QUICK_LOOK_ROW * 2;
    expect(quickLookPageRows(viewport, wrappedHead)).toBe(4);
    expect(quickLookRowReveal(0, 4, viewport, wrappedHead)).toBe(QUICK_LOOK_ROW);
  });

  test("the focused row is always drawn, wherever the scroll position is", () => {
    // The roving tab stop is the picture's ONE tab stop: a focused row the
    // scroll position had elided would drop it out of the document entirely.
    const far = quickLookRowWindow(2048, 0, 900);
    expect(far.from).toBeLessThanOrEqual(900);
    expect(far.to).toBeGreaterThan(900);
    const back = quickLookRowWindow(2048, QUICK_LOOK_ROW * 901, 3);
    expect(back.from).toBe(3);
    expect(back.to).toBeGreaterThan(3);
  });
});

describe("the density a column track earns", () => {
  const narrow = quickLookRowHeadTrack(false);

  test("a track prints two registers, one, or none at all", () => {
    expect(quickLookDensity(1200, 4, narrow)).toBe("wide");
    // Twelve columns at a 1,200px card carry their value but not a second
    // reading; 48 of them carry neither, and the colour is the whole cell.
    expect(quickLookDensity(1200, 12, narrow)).toBe("compact");
    expect(quickLookDensity(1200, 48, narrow)).toBe("bare");
    expect(quickLookDensity(420, 4, narrow)).toBe("bare");
    // Nothing is measured before the card is: an unmeasured picture is bare,
    // which is the form that reads at every width.
    expect(quickLookDensity(0, 12, narrow)).toBe("bare");
  });

  test("a track never narrows past the floor a fill needs to be a mark", () => {
    expect(quickLookCellTrack(300, 48, narrow)).toBe(QUICK_LOOK_COLUMN_FLOOR);
    expect(quickLookCellTrack(1200, 0, narrow)).toBe(0);
  });

  test("asking for numbers raises every column to the width a number needs", () => {
    // Forty-eight columns at a 1,200px card are bare, and a card that has not
    // been measured is bare too. With numbers asked for, the template's floor
    // is the lead track, so every cell carries its value and the picture
    // scrolls sideways instead of printing an ellipsis per cell.
    expect(quickLookCellTrack(300, 48, narrow, QUICK_LOOK_LEAD_TRACK)).toBe(QUICK_LOOK_LEAD_TRACK);
    expect(quickLookDensity(1200, 48, narrow, QUICK_LOOK_LEAD_TRACK)).toBe("compact");
    expect(quickLookDensity(0, 12, narrow, QUICK_LOOK_LEAD_TRACK)).toBe("compact");
    // A card wide enough for the second register still earns it.
    expect(quickLookDensity(1200, 4, narrow, QUICK_LOOK_LEAD_TRACK)).toBe("wide");
    const columns = [head("a", "a", load(1, 1, 1)), head("b", "b", load(1, 1, 1))];
    expect(quickLookColumnTracks(columns, new Set(), "120px", QUICK_LOOK_LEAD_TRACK))
      .toContain(`repeat(2, minmax(${QUICK_LOOK_LEAD_TRACK}px, 1fr))`);
    expect(quickLookColumnTracks(columns, new Set(), "120px"))
      .toContain(`repeat(2, minmax(${QUICK_LOOK_COLUMN_FLOOR}px, 1fr))`);
  });

  test("the density is measured against the row-head track the reader chose", () => {
    // The 152px the corner spends on wider row heads comes out of the cells:
    // a card that printed a second in-cell line before the toggle must stop
    // printing one after it, rather than printing two ellipses (Phase 13).
    const opened = quickLookRowHeadTrack(true);
    expect(opened).toBe(QUICK_LOOK_COLUMN_EXPANDED_CAP);
    expect(narrow).toBe(QUICK_LOOK_ROW_HEAD_TRACK.max);
    expect(quickLookCellTrack(900, 6, opened))
      .toBeLessThan(quickLookCellTrack(900, 6, narrow));
    expect(quickLookDensity(950, 6, narrow)).toBe("wide");
    expect(quickLookDensity(950, 6, opened)).toBe("compact");
  });
});

describe("the roving stop the picture keeps", () => {
  test("the corner is a stop like any other, so the keyboard can reach it", () => {
    // It became the control that opens the row-head track out (Phase 13), and a
    // cell a pointer can click is a cell a keyboard has to reach.
    expect(quickLookGridFocus({ row: -1, column: -1 }, 4, 2)).toEqual({ row: -1, column: -1 });
    // Home on the head row, and ArrowLeft from the first column head, are the
    // two ways in: both ask for column −1 of row −1.
    expect(quickLookGridFocus({ row: -1, column: -2 }, 4, 2)).toEqual({ row: -1, column: -1 });
  });

  test("keeps every stop inside the picture it is a stop in", () => {
    expect(quickLookGridFocus({ row: 9, column: 9 }, 4, 2)).toEqual({ row: 3, column: 1 });
    expect(quickLookGridFocus({ row: -4, column: 0 }, 4, 2)).toEqual({ row: -1, column: 0 });
    // An account a filter emptied still has its head row and its corner.
    expect(quickLookGridFocus({ row: 0, column: 0 }, 0, 0)).toEqual({ row: -1, column: -1 });
  });
});
