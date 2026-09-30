/**
 * The Properties Tool's balanced list (ADR-0158): the groups, each its own
 * listing — a head, then its facts, one row each — read down and then across,
 * packed into as many columns as fit so that the columns end within a row or
 * two of one another. In a column, a gap sets each group apart from the one
 * above it.
 *
 * A group that does not fit what is left of a column carries on at the top of
 * the next under its head again, marked continued, but only where breaking it
 * leaves enough of it on both sides — a typesetter's widow and orphan rule. A
 * head never ends a column, and a group of two facts or fewer never breaks.
 *
 * Pure, so the packing is decided and tested without a browser; the Tool View
 * measures its width and draws the columns this returns.
 */

/** A row's height, a head's or a fact's: the sheet's `--properties-slot`. */
export const LATTICE_ROW = 22;
/** The gap between two groups of a column: the sheet's `--properties-group-gap`. */
export const LATTICE_GAP = 12;
/** The narrowest a column may be; it is never wider than 1.6 times that. */
export const LATTICE_COLUMN_MINIMUM = 280;
/** The gap between two columns: the sheet's `--properties-column-gap`. */
export const LATTICE_COLUMN_GAP = 16;

/** A group as the packing sees it: a head, then its facts in order. */
export interface LatticeGroup<F> {
  readonly facts: readonly F[];
}

/** One stretch of a group within one column: its head, then some of its facts. */
export interface LatticeSegment<G extends LatticeGroup<unknown>> {
  readonly group: G;
  /** The group began in an earlier column; its head is drawn again. */
  readonly continued: boolean;
  /** Its facts here, each with its position in the group. */
  readonly facts: readonly { readonly fact: G["facts"][number]; readonly index: number }[];
}

/** One column of the list: its segments, top to bottom. */
export type LatticeColumn<G extends LatticeGroup<unknown>> = readonly LatticeSegment<G>[];

/**
 * How many columns of at least `minimum` pixels, `gap` pixels apart, fit in
 * `width`; one when nothing has been measured yet.
 */
export function latticeColumnCount(
  width: number,
  minimum = LATTICE_COLUMN_MINIMUM,
  gap = LATTICE_COLUMN_GAP,
): number {
  if (!(width > 0)) return 1;
  return Math.max(1, Math.floor((width + gap) / (minimum + gap)));
}

/** A column's height as drawn: its rows, and a gap between each two of its segments. */
export function latticeColumnHeight<G extends LatticeGroup<unknown>>(column: LatticeColumn<G>): number {
  return column.reduce(
    (height, segment, index) => height + (index === 0 ? 0 : LATTICE_GAP) + LATTICE_ROW * (1 + segment.facts.length),
    0,
  );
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

/** How many rows, beyond the shortest a column count allows, a candidate may add. */
const TALLER_BY = 6;

interface Slot<G> {
  readonly group: G;
  /** A fact's position in its group; `null` for a head. */
  readonly index: number | null;
  readonly continued: boolean;
}

interface Filled<G> {
  readonly slots: Slot<G>[];
  height: number;
}

/**
 * Fill columns at most `capacity` pixels tall in reading order under `rule`;
 * `null` when that takes more than `columns` columns or would break a group
 * the rule keeps whole.
 */
function fill<G extends LatticeGroup<unknown>>(
  groups: readonly G[],
  capacity: number,
  columns: number,
  rule: BreakRule,
): Filled<G>[] | null {
  const packed: Filled<G>[] = [{ slots: [], height: 0 }];
  const column = () => packed[packed.length - 1]!;
  for (const group of groups) {
    const facts = group.facts.length;
    // A group below another in its column sits a gap under it.
    const gap = column().slots.length === 0 ? 0 : LATTICE_GAP;
    const room = capacity - column().height;
    // Whole where it fits. Where it does not, it breaks here only if the rule
    // allows it; otherwise it starts the next column.
    if (gap + LATTICE_ROW * (1 + facts) > room && column().slots.length > 0) {
      const before = Math.floor((room - gap - LATTICE_ROW) / LATTICE_ROW);
      const breakable = rule.atFoot && facts > rule.keepWhole && before >= rule.minBefore && facts - before >= rule.minAfter;
      if (!breakable) packed.push({ slots: [], height: 0 });
    }
    column().height += (column().slots.length === 0 ? 0 : LATTICE_GAP) + LATTICE_ROW;
    column().slots.push({ group, index: null, continued: false });
    for (let index = 0; index < facts; index += 1) {
      if (column().height + LATTICE_ROW > capacity) {
        // A group taller than a whole column must carry on, unless it is
        // short enough never to break: then this height does not work at all.
        if (facts <= SHORT_GROUP) return null;
        // Only a group's own remainder opens a column under a continued head,
        // so a head never ends one.
        packed.push({ slots: [{ group, index: null, continued: true }], height: LATTICE_ROW });
      }
      column().slots.push({ group, index, continued: false });
      column().height += LATTICE_ROW;
    }
    if (packed.length > columns) return null;
  }
  return packed;
}

/** Runs of a single fact on either side of a break: the fragments a reader trips on. */
function fragments<G extends LatticeGroup<unknown>>(packed: readonly Filled<G>[]): number {
  let count = 0;
  for (const { slots } of packed) {
    const first = slots[0];
    if (first !== undefined && first.continued) {
      const run = slots.filter((slot) => slot.group === first.group && slot.index !== null).length;
      if (run === 1) count += 1;
    }
    const last = slots[slots.length - 1];
    if (last !== undefined && last.index !== null) {
      const run = slots.filter((slot) => slot.group === last.group && slot.index !== null).length;
      if (run === 1 && last.group.facts.length > 1) count += 1;
    }
  }
  return count;
}

/**
 * How badly a packing reads, in rows. Its height weighs: a Panel is short.
 * Uneven feet — what the list exists to avoid — weigh most, measured as the
 * blank under every column that ends short of the tallest, and more once the
 * shortest ends over two rows short. Every break, and every column left
 * unused, costs something. A fact stranded alone by a break, or a group
 * broken twice across three columns, costs most of all: neither reads as
 * part of its listing.
 */
function cost<G extends LatticeGroup<unknown>>(packed: readonly Filled<G>[], columns: number): number {
  const feet = packed.map((column) => column.height);
  const tallest = Math.max(...feet);
  const height = tallest / LATTICE_ROW;
  const spread = (tallest - Math.min(...feet)) / LATTICE_ROW;
  const blank = feet.reduce((sum, foot) => sum + (tallest - foot) / LATTICE_ROW, 0);
  const ragged = blank * 4 + Math.max(0, spread - 2) * 8;
  const continued = packed.flatMap((column) => column.slots[0]?.continued === true ? [column.slots[0].group] : []);
  const rebroken = continued.length - new Set(continued).size;
  return height * 3 + ragged + continued.length * 6 + (fragments(packed) + rebroken) * 30
    + (columns - packed.length) * 2;
}

function segments<G extends LatticeGroup<unknown>>({ slots }: Filled<G>): LatticeSegment<G>[] {
  const result: { group: G; continued: boolean; facts: { fact: G["facts"][number]; index: number }[] }[] = [];
  for (const slot of slots) {
    if (slot.index === null) {
      result.push({ group: slot.group, continued: slot.continued, facts: [] });
    } else {
      result[result.length - 1]!.facts.push({ fact: slot.group.facts[slot.index] as G["facts"][number], index: slot.index });
    }
  }
  return result;
}

/**
 * The packing of `groups` into at most `columns` columns that reads best.
 *
 * Every candidate — each column count up to `columns`, each column height
 * from the shortest that count allows up a few rows, each break rule — is
 * filled and costed, and the cheapest wins; one column always fits, so there
 * is always an answer. Groups keep their order.
 */
export function balanceLattice<G extends LatticeGroup<unknown>>(
  groups: readonly G[],
  columns: number,
): LatticeColumn<G>[] {
  if (groups.length === 0) return [];
  const most = Math.max(1, Math.floor(columns));
  const rows = groups.reduce((sum, group) => sum + 1 + group.facts.length, 0);
  // One column holds every group whole: its rows and a gap between each two.
  const whole = LATTICE_ROW * rows + LATTICE_GAP * (groups.length - 1);
  let best: { readonly packed: Filled<G>[]; readonly cost: number } | null = null;
  for (let count = 1; count <= most; count += 1) {
    const shortest = Math.max(2 * LATTICE_ROW, Math.ceil((LATTICE_ROW * rows) / count));
    const tallest = Math.min(whole, shortest + LATTICE_ROW * TALLER_BY + LATTICE_GAP * groups.length);
    // Every height a column can end at is even, because a row and a gap both
    // are, so stepping by two tries every distinct packing.
    for (let capacity = shortest + (shortest % 2); capacity <= tallest; capacity += 2) {
      for (const rule of BREAK_RULES) {
        const packed = fill(groups, capacity, count, rule);
        if (packed === null) continue;
        const candidate = cost(packed, most);
        if (best === null || candidate < best.cost) best = { packed, cost: candidate };
      }
    }
  }
  const packed = best?.packed ?? fill(groups, whole, 1, BREAK_RULES[0]!) ?? [];
  return packed.map(segments);
}
