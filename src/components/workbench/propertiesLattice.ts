/**
 * The Properties Tool's balanced list (ADR-0158): every group's head and
 * facts are one list of rows, read down and then across, packed into as many
 * columns as fit so that the columns end within a row or two of one another.
 *
 * A group that does not fit what is left of a column carries on at the top of
 * the next under its head again, marked continued, but only where breaking it
 * leaves enough of it on both sides — a typesetter's widow and orphan rule. A
 * head never ends a column, and a group of two facts or fewer never breaks.
 *
 * Pure, so the packing is decided and tested without a browser; the Tool View
 * measures its width and draws the columns this returns.
 */

/** A group as the packing sees it: a head, then its facts in order. */
export interface LatticeGroup<F> {
  readonly facts: readonly F[];
}

/** One stretch of a group within one column: its head, then some of its facts. */
export interface LatticeSegment<G extends LatticeGroup<unknown>> {
  readonly group: G;
  /** The group began in an earlier column; its head is drawn again. */
  readonly continued: boolean;
  /** The row of the list its head sits on, from 0. */
  readonly row: number;
  /** Its facts here, each with its position in the group. */
  readonly facts: readonly { readonly fact: G["facts"][number]; readonly index: number }[];
}

/** One column of the list: its segments, top to bottom. */
export type LatticeColumn<G extends LatticeGroup<unknown>> = readonly LatticeSegment<G>[];

/**
 * How many columns of at least `minimum` pixels, `gap` pixels apart, fit in
 * `width`; one when nothing has been measured yet.
 */
export function latticeColumnCount(width: number, minimum: number, gap: number): number {
  if (!(width > 0)) return 1;
  return Math.max(1, Math.floor((width + gap) / (minimum + gap)));
}

/**
 * How a group may break across columns. Where it does not fit what is left
 * of a column, it breaks there only under a rule that allows it (`atFoot`),
 * and only if it has more than `keepWhole` facts and the break leaves at
 * least `minBefore` of them above it and `minAfter` below it; otherwise it
 * starts the next column. A group taller than a whole column carries on
 * under any rule, unless it is short enough never to break.
 */
interface BreakRule {
  readonly atFoot: boolean;
  readonly keepWhole: number;
  readonly minBefore: number;
  readonly minAfter: number;
}

/** A group of this many facts or fewer never breaks. */
const SHORT_GROUP = 2;

const BREAK_RULES: readonly BreakRule[] = [
  { atFoot: false, keepWhole: SHORT_GROUP, minBefore: 2, minAfter: 2 },
  { atFoot: true, keepWhole: 3, minBefore: 2, minAfter: 2 },
  { atFoot: true, keepWhole: SHORT_GROUP, minBefore: 2, minAfter: 1 },
];

/** How many rows a candidate may add over the shortest it could be. */
const TALLER_BY = 5;

interface Slot<G> {
  readonly group: G;
  /** A fact's position in its group; `null` for a head. */
  readonly index: number | null;
  readonly continued: boolean;
}

/**
 * Fill columns of `rows` rows in reading order under `rule`; `null` when that
 * takes more than `columns` columns or would break a group the rule keeps
 * whole.
 */
function fill<G extends LatticeGroup<unknown>>(
  groups: readonly G[],
  rows: number,
  columns: number,
  rule: BreakRule,
): Slot<G>[][] | null {
  const packed: Slot<G>[][] = [[]];
  const column = () => packed[packed.length - 1]!;
  for (const group of groups) {
    const facts = group.facts.length;
    const room = rows - column().length;
    // Whole where it fits. Where it does not, it breaks here only if the rule
    // allows it; otherwise it starts the next column.
    if (1 + facts > room && column().length > 0) {
      const before = room - 1;
      const breakable = rule.atFoot && facts > rule.keepWhole && before >= rule.minBefore && facts - before >= rule.minAfter;
      if (!breakable) packed.push([]);
    }
    column().push({ group, index: null, continued: false });
    for (let index = 0; index < facts; index += 1) {
      if (column().length >= rows) {
        // A group taller than a whole column must carry on, unless it is
        // short enough never to break: then this height does not work at all.
        if (facts <= SHORT_GROUP) return null;
        // Only a group's own remainder opens a column under a continued head,
        // so a head never ends one.
        packed.push([{ group, index: null, continued: true }]);
      }
      column().push({ group, index, continued: false });
    }
    if (packed.length > columns) return null;
  }
  return packed;
}

/** Runs of a single fact on either side of a break: the fragments a reader trips on. */
function fragments<G extends LatticeGroup<unknown>>(packed: readonly Slot<G>[][]): number {
  let count = 0;
  for (const column of packed) {
    const first = column[0];
    if (first !== undefined && first.continued) {
      const run = column.filter((slot) => slot.group === first.group && slot.index !== null).length;
      if (run === 1) count += 1;
    }
    const last = column[column.length - 1];
    if (last !== undefined && last.index !== null) {
      const run = column.filter((slot) => slot.group === last.group && slot.index !== null).length;
      if (run === 1 && last.group.facts.length > 1) count += 1;
    }
  }
  return count;
}

/**
 * How badly a packing reads: its height weighs, how far its columns' feet
 * disagree weighs most — uneven heights are what the list exists to avoid —
 * and every break, every single-fact fragment and every column left unused
 * cost something.
 */
function cost<G extends LatticeGroup<unknown>>(packed: readonly Slot<G>[][], columns: number): number {
  const feet = packed.map((column) => column.length);
  const height = Math.max(...feet);
  const spread = height - Math.min(...feet);
  const breaks = packed.filter((column) => column[0]?.continued === true).length;
  return height * 3 + spread * 5 + breaks * 6 + fragments(packed) * 20 + (columns - packed.length) * 2;
}

function segments<G extends LatticeGroup<unknown>>(column: readonly Slot<G>[]): LatticeSegment<G>[] {
  const result: { group: G; continued: boolean; row: number; facts: { fact: G["facts"][number]; index: number }[] }[] = [];
  column.forEach((slot, row) => {
    if (slot.index === null) {
      result.push({ group: slot.group, continued: slot.continued, row, facts: [] });
      return;
    }
    result[result.length - 1]!.facts.push({ fact: slot.group.facts[slot.index] as G["facts"][number], index: slot.index });
  });
  return result;
}

/**
 * The packing of `groups` into at most `columns` columns that reads best.
 *
 * Every candidate — each column count up to `columns`, each height from the
 * shortest that count allows up a few rows, each break rule — is filled and
 * costed, and the cheapest wins; one column always fits, so there is always
 * an answer. Groups keep their order.
 */
export function balanceLattice<G extends LatticeGroup<unknown>>(
  groups: readonly G[],
  columns: number,
): LatticeColumn<G>[] {
  if (groups.length === 0) return [];
  const most = Math.max(1, Math.floor(columns));
  const total = groups.reduce((sum, group) => sum + 1 + group.facts.length, 0);
  let best: { readonly packed: Slot<G>[][]; readonly cost: number } | null = null;
  for (let count = 1; count <= most; count += 1) {
    const shortest = Math.max(2, Math.ceil(total / count));
    for (let rows = shortest; rows <= shortest + TALLER_BY; rows += 1) {
      for (const rule of BREAK_RULES) {
        const packed = fill(groups, rows, count, rule);
        if (packed === null) continue;
        const candidate = cost(packed, most);
        if (best === null || candidate < best.cost) best = { packed, cost: candidate };
      }
    }
  }
  // One column as tall as the list holds every group whole.
  const packed = best?.packed ?? fill(groups, total, 1, BREAK_RULES[0]!) ?? [];
  return packed.map(segments);
}
