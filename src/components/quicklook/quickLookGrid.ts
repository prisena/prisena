/**
 * The arithmetic of one Quick Look picture's grid: its virtual window, its
 * roving stop, its pitch and its density (ADR-0087, Phase 13).
 *
 * Every reading here was a literal somewhere else before. The row pitch the
 * virtualizer counts in and the sheet draws in, the measured page size keyboard
 * travel uses, and the width at which a column track can carry a second line of
 * text each existed twice — and a number that two files spell out is a number
 * they eventually disagree about: the first virtualized matrix scrolled by `66`
 * while its sheet drew rows at `66px`, with the sticky head separately worth
 * `34` in one of them and nothing in the other.
 *
 * It was Paimon's (`paimonMatrixModel.ts`, ADR-0128) until the review of
 * 2026-09-12 found the format-neutral picture to be the less scalable of the
 * two grids — it drew every row of an un-elided account and had no keyboard at
 * all, and Parquet's 2,048 Row Groups × 256 Columns reach that bound more often
 * than Paimon's partitions do. There is one grid now, so its arithmetic lives
 * beside the rest of the shared picture's and carries no format's name.
 *
 * Pure and React-free, like `quickLookModel`, and for the same reason: a
 * picture is a claim about evidence, and a claim that can only be checked by
 * rendering it is a claim nobody checks.
 */
import {
  QUICK_LOOK_COLUMN_EXPANDED_CAP,
  QUICK_LOOK_COLUMN_FLOOR,
  QUICK_LOOK_MARGIN_TRACK,
  QUICK_LOOK_ROW_HEAD_TRACK,
} from "./quickLookModel";

/**
 * The pitch of one grid row — the cell's own height plus the gap beneath it —
 * and the head row's pitch too, so that the scroll offset of body row `i` is
 * exactly `(i + 1)` of them and no second constant describes the head.
 *
 * The grid publishes it to the sheet as `--quick-look-row` out of this constant
 * rather than the sheet declaring one of its own, which is what makes this the
 * only place the number exists.
 */
export const QUICK_LOOK_ROW = 28;

/** The gap between two fills, which is the whole separation between them. */
export const QUICK_LOOK_ROW_GAP = 2;

/**
 * How many body rows the scroll box shows at its own maximum height, and how
 * many are drawn beyond each end of it.
 *
 * The un-elided viewport is `max-height: min(560px, 68vh)` and the head row costs one
 * pitch, so nineteen pitches is the tallest the body can be; the overscan is
 * what keeps a wheel gesture from ever showing a spacer.
 */
export const QUICK_LOOK_VISIBLE_ROWS = 19;
export const QUICK_LOOK_ROW_OVERSCAN = 4;

/**
 * How many complete body rows fit below the grid's measured sticky head.
 *
 * The CSS maximum happens to admit nineteen rows, but a shorter Workbench, a
 * wrapped column head or a resized card may admit fewer. Page travel and reveal
 * therefore consume the live viewport rather than treating that maximum as the
 * viewport the reader actually has.
 */
export function quickLookPageRows(
  viewportHeight: number,
  stickyPitch: number,
): number {
  const height = Number.isFinite(viewportHeight) ? Math.max(0, viewportHeight) : 0;
  const sticky = Number.isFinite(stickyPitch)
    ? Math.max(0, Math.min(height, stickyPitch))
    : 0;
  return Math.max(1, Math.floor((height - sticky) / QUICK_LOOK_ROW));
}

/**
 * The track width at which a cell prints its second register.
 *
 * Below it the cell prints the chosen metric's value alone and every other
 * reading is in the tip, the pinned strip and the cell's own `aria-label`; a
 * narrower track would print two ellipses instead of two readings.
 */
export const QUICK_LOOK_WIDE_TRACK = 96;

/**
 * The track width at which a cell prints its leading reading at all.
 *
 * `80.3 KiB` in the 11px mono face is about 52px of glyphs inside 8px of
 * padding, so a track under this floor cannot print even the first register
 * whole. Below it the colour is the whole of the cell and the readings are in
 * the tip, the pinned strip, the accessible name and the table twin — which is
 * what an un-elided Parquet picture at its 32px cell floor needs, where a
 * value per cell would be 256 columns of ellipsis (Phase 13).
 */
export const QUICK_LOOK_LEAD_TRACK = 64;

export type QuickLookDensity = "bare" | "compact" | "wide";

/**
 * How wide the row-head track is, in the two states the corner cell offers.
 *
 * A fixed number in both, because the rows are virtualized: a content-sized
 * track reads only the row heads that happen to be drawn, so scrolling a
 * 2,048-row account would resize the whole template under a reader who asked
 * for nothing but to move down the list (Phase 13). Opened out, it takes the
 * same width the picture allows an expanded column head to print inside,
 * because both are the one place a picture may spend on a name.
 */
export function quickLookRowHeadTrack(openedOut: boolean): number {
  return openedOut ? QUICK_LOOK_COLUMN_EXPANDED_CAP : QUICK_LOOK_ROW_HEAD_TRACK.max;
}

/**
 * What one column track measures at this card width, in the template's own
 * terms: the two named tracks take their widths before any `1fr` is handed
 * out, the gaps are spent, and what is left is shared by the cells down to
 * their floor — past which the picture scrolls sideways instead of narrowing.
 *
 * `rowHeadWidth` is passed in rather than read from the shared maximum: the
 * row-head track has two widths since the corner cell began opening it out,
 * and a density computed against the narrow one would print a second register
 * in cells that no longer have the width for it.
 */
export function quickLookCellTrack(
  width: number,
  columns: number,
  rowHeadWidth: number,
): number {
  if (columns <= 0) return 0;
  const gaps = QUICK_LOOK_ROW_GAP * (columns + 1);
  const free = width
    - rowHeadWidth
    - QUICK_LOOK_MARGIN_TRACK.max
    - gaps;
  return Math.max(QUICK_LOOK_COLUMN_FLOOR, free / columns);
}

/**
 * How much text one cell of this picture can carry: both registers, the leading
 * one alone, or none at all.
 *
 * An unmeasured picture is `bare`, which is the form that reads at every width:
 * a card states its width in a resize observation, and a cell that printed a
 * value before it was measured would print one into a track that may be 32px.
 */
export function quickLookDensity(
  width: number,
  columns: number,
  rowHeadWidth: number,
): QuickLookDensity {
  const track = quickLookCellTrack(width, columns, rowHeadWidth);
  if (track >= QUICK_LOOK_WIDE_TRACK) return "wide";
  return track >= QUICK_LOOK_LEAD_TRACK ? "compact" : "bare";
}

/** Where the roving tab stop is: `-1` on either axis names that axis's head. */
export interface QuickLookGridFocus {
  row: number;
  column: number;
}

/**
 * The roving stop, kept inside the picture it is a stop in.
 *
 * `-1` on the row axis is the head row and `-1` on the column axis is the row
 * head, which is what lets one pair of numbers walk the whole grid. (−1, −1) is
 * the corner, and it is a stop like any other since the corner became the
 * control that opens the row-head track out (Phase 13): a cell that can be
 * clicked has to be reachable by the keyboard that reaches every other cell.
 */
export function quickLookGridFocus(
  focus: QuickLookGridFocus,
  rowCount: number,
  columnCount: number,
): QuickLookGridFocus {
  return {
    row: Math.max(-1, Math.min(rowCount - 1, focus.row)),
    column: Math.max(-1, Math.min(columnCount - 1, focus.column)),
  };
}

/**
 * Which body rows are drawn, and how tall the two spacers that stand for the
 * rest are.
 *
 * `focus` is the roving tab stop's row. It widens the window rather than
 * replacing it, because the one element the keyboard is about to move onto has
 * to exist before it can be focused — a focused row that the scroll position
 * had elided would drop the picture's single tab stop out of the document.
 */
export interface QuickLookRowWindow {
  from: number;
  to: number;
  leading: number;
  trailing: number;
}

export function quickLookRowWindow(
  rowCount: number,
  scrollTop: number,
  focus: number | null,
): QuickLookRowWindow {
  const span = Math.min(rowCount, QUICK_LOOK_VISIBLE_ROWS + QUICK_LOOK_ROW_OVERSCAN * 2);
  const first = Math.floor(
    Math.max(0, scrollTop - QUICK_LOOK_ROW) / QUICK_LOOK_ROW,
  );
  let from = Math.max(
    0,
    Math.min(Math.max(0, rowCount - span), first - QUICK_LOOK_ROW_OVERSCAN),
  );
  let to = Math.min(rowCount, from + span);
  if (focus !== null && focus >= 0 && focus < rowCount) {
    if (focus < from) {
      from = focus;
      to = Math.min(rowCount, from + span);
    } else if (focus >= to) {
      to = focus + 1;
      from = Math.max(0, to - span);
    }
  }
  return {
    from,
    to,
    leading: from * QUICK_LOOK_ROW,
    trailing: (rowCount - to) * QUICK_LOOK_ROW,
  };
}

/**
 * The scroll position that brings one row inside the visible band, or the one
 * it is already at.
 *
 * What "the virtualizer scrolls it into view" is, as arithmetic: an arrow key
 * moves the roving stop and the window follows it, rather than the stop moving
 * to a row the reader cannot see. The head row is sticky over the first pitch,
 * so a row scrolled to the very top would sit underneath it.
 */
export function quickLookRowReveal(
  scrollTop: number,
  row: number,
  viewportHeight = (QUICK_LOOK_VISIBLE_ROWS + 1) * QUICK_LOOK_ROW,
  stickyPitch = QUICK_LOOK_ROW,
): number {
  // The head row is the one row that is always in view; reaching it is the top.
  if (row < 0) return 0;
  const height = Number.isFinite(viewportHeight) && viewportHeight > 0
    ? viewportHeight
    : (QUICK_LOOK_VISIBLE_ROWS + 1) * QUICK_LOOK_ROW;
  const sticky = Number.isFinite(stickyPitch)
    ? Math.max(0, Math.min(height, stickyPitch))
    : QUICK_LOOK_ROW;
  const top = sticky + row * QUICK_LOOK_ROW;
  const above = scrollTop + sticky;
  const below = scrollTop + height;
  if (top < above) return Math.max(0, top - sticky);
  if (top + QUICK_LOOK_ROW > below) {
    return top + QUICK_LOOK_ROW - height;
  }
  return scrollTop;
}
