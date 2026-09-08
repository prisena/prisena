/**
 * How a sequence too long to show at once is broken into reachable pieces.
 *
 * Two surfaces do this, and they used to do it separately. A table shows one
 * window and a pager steps between them; the Outline shows a tree of ranges and
 * expands into them. They are the same problem — a bound, and a way to reach
 * past it — so the arithmetic lives here once rather than in each surface's own
 * model file, where it had drifted into two versions of `boundedRangeSpan` and
 * six hand-written copies of the same `floor(x / size) * size`.
 */

/**
 * The start of the window that contains an ordinal.
 *
 * `base` is the start of the enclosing scope, for the range tree, where a
 * window's offsets are counted from its parent range rather than from zero.
 * Callers that page a whole sequence leave it at zero.
 */
export function windowOffsetFor(
  ordinal: number,
  windowRows: number,
  base = 0,
): number {
  if (!Number.isFinite(windowRows) || windowRows <= 0) return base;
  return base + Math.floor((ordinal - base) / windowRows) * windowRows;
}

/**
 * How many children a range node may list before it splits into further
 * ranges, and the width the first split uses.
 *
 * These are fan-out, not evidence. A range node holds no reading — it is a
 * place to press — so its width answers "how long a list can a reader scan"
 * and never "how much did we read". The Outline conflated the two for as long
 * as both happened to be 100; they are separate names now because the Evidence
 * window became configurable and the two answers came apart.
 */
export const OUTLINE_DIRECT_CHILD_LIMIT = 500;
export const OUTLINE_RANGE_FANOUT = 100;

/**
 * The width of one range node, which must stay at or below the limit on how
 * many children a node may show.
 *
 * The base is `min(fanout, directChildLimit)` rather than the fan-out alone,
 * and that `min` is what makes the recursion terminate: a caller recurses into
 * a range with `count = span`, so a span above the limit produces a child no
 * smaller than its parent and the walk never bottoms out. That was unreachable
 * while every limit happened to be at least the fan-out; a Column limit that
 * follows the Evidence window can be smaller.
 */
export function boundedRangeSpan(
  count: number,
  directChildLimit = OUTLINE_DIRECT_CHILD_LIMIT,
): number {
  const base = Math.max(2, Math.min(OUTLINE_RANGE_FANOUT, directChildLimit));
  let span = base;
  while (
    Math.ceil(count / span) > directChildLimit
    && span <= Number.MAX_SAFE_INTEGER / base
  ) {
    span *= base;
  }
  return span;
}

export interface PageWindow {
  /** First ordinal on screen, counted the way the rows themselves are. */
  first: number;
  /** Last ordinal on screen, inclusive. Equals `first` when the window is empty. */
  last: number;
  /** No rows on screen. `first`/`last` name no range and must not be printed. */
  isEmpty: boolean;
  page: number;
  pageCount: number;
  previousOffset: number;
  nextOffset: number;
  hasPrevious: boolean;
  hasNext: boolean;
}

/**
 * Where a bounded window sits in the sequence it is a part of.
 *
 * `first` and `last` are **zero-based and inclusive**, because that is how the
 * rows are labelled (`#0`, `#1`) and how a card's coverage chip states the same
 * window: `window 0–49 of 320`. They used to be one-based here, so the chip and
 * the pager described one window with two numberings and disagreed by one.
 */
export function pageWindow({
  offset,
  limit,
  total,
  itemCount,
  previousOffset = Math.max(0, offset - Math.max(1, limit)),
  nextOffset = offset + limit,
}: {
  offset: number;
  limit: number;
  total: number;
  itemCount: number;
  /** Explicit previous visit for variable-sized windows; null disables backtracking. */
  previousOffset?: number | null;
  /** null explicitly closes navigation even when more rows are known to exist. */
  nextOffset?: number | null;
}): PageWindow {
  const safeLimit = Math.max(1, limit);
  const safeOffset = Math.max(0, offset);
  const safeTotal = Math.max(0, total);
  // What is actually on screen, not what the limit allowed: a settled window
  // shorter than its limit is the sequence ending, and naming the limit's last
  // ordinal would point past the final row.
  const shown = Math.max(0, Math.min(Math.max(0, itemCount), safeTotal - safeOffset));
  return {
    first: safeOffset,
    last: shown === 0 ? safeOffset : safeOffset + shown - 1,
    isEmpty: shown === 0,
    page: Math.floor(safeOffset / safeLimit) + 1,
    pageCount: Math.max(1, Math.ceil(safeTotal / safeLimit)),
    previousOffset: Math.max(0, previousOffset ?? safeOffset),
    nextOffset: Math.max(safeOffset, nextOffset ?? safeOffset),
    hasPrevious: previousOffset !== null && previousOffset !== safeOffset,
    hasNext: nextOffset !== null && shown > 0 && safeOffset + shown < safeTotal,
  };
}

/**
 * Which windows a pager offers directly, and where it admits it is skipping
 * some.
 *
 * A reader who can only step one window at a time cannot reach the far end of a
 * long sequence, and a control that lists every window would be wider than the
 * table it sits under. The ends are always offered because they are the two
 * destinations a reader asks for by name; the rest of the budget goes around
 * where they are now.
 *
 * `"gap"` is a statement, not a destination — the windows between two marks are
 * reachable, just not from here in one press.
 */
export function pageMarks(
  page: number,
  pageCount: number,
  max = 7,
): Array<number | "gap"> {
  const count = Math.max(1, pageCount);
  const current = Math.min(Math.max(1, page), count);
  if (count <= max) {
    return Array.from({ length: count }, (_, index) => index + 1);
  }

  // Two of the slots are spent on the gaps themselves in the worst case.
  const budget = max - 2;
  const chosen = new Set([1, count, current]);
  for (let radius = 1; chosen.size < budget && radius < count; radius += 1) {
    if (current - radius >= 1) chosen.add(current - radius);
    if (chosen.size < budget && current + radius <= count) chosen.add(current + radius);
  }

  const sorted = [...chosen].sort((left, right) => left - right);
  const marks: Array<number | "gap"> = [];
  for (const [index, mark] of sorted.entries()) {
    if (index > 0 && mark - sorted[index - 1] > 1) marks.push("gap");
    marks.push(mark);
  }
  return marks;
}
