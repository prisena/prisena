/**
 * The arithmetic behind Paimon's matrix, with no DOM and no React
 * (ADR-0128, Phase 12).
 *
 * The readings live here because each of them was a literal somewhere else
 * before: the row pitch the virtualizer counts in and the sheet draws in, the
 * measured page size keyboard travel uses, the width at which a column track
 * can carry a second line of text, and where a level's files are when none of
 * them is in the window on screen. A number that
 * two files each spell out is a number they eventually disagree about — the
 * landed matrix scrolled by `66` and drew rows at `66px`, with the sticky head
 * separately worth `34` in one of them and nothing in the other.
 */
import {
  QUICK_LOOK_COLUMN_FLOOR,
  QUICK_LOOK_MARGIN_TRACK,
  QUICK_LOOK_ROW_HEAD_TRACK,
} from "../quicklook/quickLookModel";

/**
 * The pitch of one grid row — the cell's own height plus the gap beneath it —
 * and the head row's pitch too, so that the scroll offset of body row `i` is
 * exactly `(i + 1)` of them and no second constant describes the head.
 *
 * The grid publishes it to the sheet as `--paimon-matrix-row` out of this
 * constant rather than the sheet declaring one of its own, which is what makes
 * this the only place the number exists.
 */
export const PAIMON_MATRIX_ROW = 28;

/** The gap between two fills, which is the whole separation between them. */
export const PAIMON_MATRIX_GAP = 2;

/**
 * How many body rows the scroll box shows at its own maximum height, and how
 * many are drawn beyond each end of it.
 *
 * The viewport is `max-height: min(560px, 68vh)` and the head row costs one
 * pitch, so nineteen pitches is the tallest the body can be; the overscan is
 * what keeps a wheel gesture from ever showing a spacer.
 */
export const PAIMON_MATRIX_VISIBLE = 19;
export const PAIMON_MATRIX_OVERSCAN = 4;

/**
 * How many complete body rows fit below the matrix's measured sticky head.
 *
 * The CSS maximum happens to admit nineteen rows, but a shorter Workbench,
 * wrapped column head or resized card may admit fewer. Page travel and reveal
 * therefore consume the live viewport rather than treating that maximum as
 * the viewport the reader actually has.
 */
export function paimonMatrixPageRows(
  viewportHeight: number,
  stickyPitch: number,
): number {
  const height = Number.isFinite(viewportHeight) ? Math.max(0, viewportHeight) : 0;
  const sticky = Number.isFinite(stickyPitch)
    ? Math.max(0, Math.min(height, stickyPitch))
    : 0;
  return Math.max(1, Math.floor((height - sticky) / PAIMON_MATRIX_ROW));
}

/**
 * The track width at which a cell prints its second line.
 *
 * Below it the cell prints the chosen metric's value alone and the other two
 * readings are in the tip, the pinned strip and the cell's own `aria-label`;
 * a narrower track would print two ellipses instead of two readings.
 */
export const PAIMON_MATRIX_WIDE_TRACK = 96;

export type PaimonMatrixDensity = "compact" | "wide";

/**
 * What one column track measures at this card width, in the template's own
 * terms: the two named tracks take their maxima before any `1fr` is handed
 * out, the gaps are spent, and what is left is shared by the cells down to
 * their floor — past which the picture scrolls sideways instead of narrowing.
 */
export function paimonMatrixTrack(width: number, columns: number): number {
  if (columns <= 0) return 0;
  const gaps = PAIMON_MATRIX_GAP * (columns + 1);
  const free = width
    - QUICK_LOOK_ROW_HEAD_TRACK.max
    - QUICK_LOOK_MARGIN_TRACK.max
    - gaps;
  return Math.max(QUICK_LOOK_COLUMN_FLOOR, free / columns);
}

export function paimonMatrixDensity(width: number, columns: number): PaimonMatrixDensity {
  return paimonMatrixTrack(width, columns) >= PAIMON_MATRIX_WIDE_TRACK ? "wide" : "compact";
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
export interface PaimonMatrixWindow {
  from: number;
  to: number;
  leading: number;
  trailing: number;
}

export function paimonMatrixWindow(
  rowCount: number,
  scrollTop: number,
  focus: number | null,
): PaimonMatrixWindow {
  const span = Math.min(rowCount, PAIMON_MATRIX_VISIBLE + PAIMON_MATRIX_OVERSCAN * 2);
  const first = Math.floor(
    Math.max(0, scrollTop - PAIMON_MATRIX_ROW) / PAIMON_MATRIX_ROW,
  );
  let from = Math.max(
    0,
    Math.min(Math.max(0, rowCount - span), first - PAIMON_MATRIX_OVERSCAN),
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
    leading: from * PAIMON_MATRIX_ROW,
    trailing: (rowCount - to) * PAIMON_MATRIX_ROW,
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
export function paimonMatrixReveal(
  scrollTop: number,
  row: number,
  viewportHeight = (PAIMON_MATRIX_VISIBLE + 1) * PAIMON_MATRIX_ROW,
  stickyPitch = PAIMON_MATRIX_ROW,
): number {
  // The head row is the one row that is always in view; reaching it is the top.
  if (row < 0) return 0;
  const height = Number.isFinite(viewportHeight) && viewportHeight > 0
    ? viewportHeight
    : (PAIMON_MATRIX_VISIBLE + 1) * PAIMON_MATRIX_ROW;
  const sticky = Number.isFinite(stickyPitch)
    ? Math.max(0, Math.min(height, stickyPitch))
    : PAIMON_MATRIX_ROW;
  const top = sticky + row * PAIMON_MATRIX_ROW;
  const above = scrollTop + sticky;
  const below = scrollTop + height;
  if (top < above) return Math.max(0, top - sticky);
  if (top + PAIMON_MATRIX_ROW > below) {
    return top + PAIMON_MATRIX_ROW - height;
  }
  return scrollTop;
}

/**
 * Where a level's files are, when the window on screen holds none of them.
 *
 * Only answerable when the window's items are level-monotonic: a page whose
 * levels rise as its items do puts every file of a lower level before it and
 * every file of a higher level after it, so "earlier" and "later" are facts
 * about the sequence rather than guesses about it. A window in any other order
 * says nothing, and the caller states the generic sentence instead — as does a
 * window at the sequence's own end, where there is no earlier or later page to
 * send a reader to.
 */
export type PaimonLevelDirection = "earlier" | "later" | null;

export function paimonLevelWindowDirection(
  items: readonly { level: number }[],
  level: number,
  window: { offset: number; total: number },
): PaimonLevelDirection {
  if (items.length === 0) return null;
  for (let index = 1; index < items.length; index += 1) {
    if (items[index].level < items[index - 1].level) return null;
  }
  const first = items[0].level;
  const last = items[items.length - 1].level;
  if (level < first) return window.offset > 0 ? "earlier" : null;
  if (level > last) {
    return window.offset + items.length < window.total ? "later" : null;
  }
  return null;
}
