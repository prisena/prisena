/**
 * The arithmetic and the colour behind one Quick Look picture (ADR-0087).
 *
 * Everything here is pure and React-free, for the reason the Account Grid's
 * other readings are: a picture is a claim about evidence, and a claim that can
 * only be checked by rendering it is a claim nobody checks. The card owns the
 * DOM, the pointer and the two segmented controls; this module owns what a
 * margin totals, what a cell's colour means, and where the ramp's ends are.
 *
 * The one thing it deliberately does not own is a colour value. The five ramp
 * stops and the two inks are tokens, read from the document by the card and
 * passed in as strings, so the palette stays a theme decision and this module
 * stays a function of it.
 */
import { quickLookKey } from "../../api/quickLookDecode";
import type { Formatters } from "../../format";
import type { MessageKey } from "../../i18n";
import type {
  QuickLookAccount,
  QuickLookAxisKind,
  QuickLookCell,
  QuickLookDetail,
  QuickLookFlag,
  QuickLookHead,
  QuickLookLeafKind,
  QuickLookLoad,
  QuickLookRecordWord,
  QuickLookRequest,
  QuickLookRibbonHead,
  QuickLookRibbonMember,
  QuickLookRowFilter,
  QuickLookState,
  QuickLookSubject,
} from "../../types";

/**
 * The catalog lookup, as a function rather than as the hook that owns it.
 *
 * The same shape `coverageLabel` in `AccountCard.tsx` already takes: a pure
 * helper that has to print a word needs the catalog, and taking it as an
 * argument is what keeps the helper out of React.
 */
export type QuickLookTranslate = (
  key: MessageKey,
  params?: Record<string, string | number>,
) => string;

/**
 * Which load a picture is coloured by. One metric per picture, one scale, and
 * never an area — width is not a reading here, colour is.
 *
 * `deleteRecords` is deliberately not a metric. It is a reading a cell states
 * beside its load, not a load a whole picture can be normalised against: a
 * table whose only deletions sit in one bucket would draw every other cell as
 * the ramp's low end and say nothing at all.
 */
export type QuickLookMetric = "bytes" | "records" | "leaves";

/**
 * How far the ramp reaches on either side of the even share, in doublings:
 * `4x` draws a cell at a quarter of its even share as the ramp's low end and a
 * cell at four times it as the high end. Wider spans keep a heavily skewed
 * picture from clamping every heavy cell to the same red.
 */
export type QuickLookSpan = "2x" | "4x" | "8x";

export const QUICK_LOOK_METRICS: readonly QuickLookMetric[] = ["bytes", "records", "leaves"];
export const QUICK_LOOK_SPANS: readonly QuickLookSpan[] = ["2x", "4x", "8x"];

export function spanDoublings(span: QuickLookSpan): number {
  return span === "2x" ? 1 : span === "4x" ? 2 : 3;
}

export function spanFactor(span: QuickLookSpan): number {
  return 2 ** spanDoublings(span);
}

/**
 * Where the even share sits on the ramp: the yellow stop, a quarter of the way
 * up. Below it the ramp cools to green, above it warms through orange to red,
 * so "about even" reads as neither cool nor hot and the three quarters of the
 * ramp with the most contrast are spent on what is heavier than its share.
 */
export const QUICK_LOOK_EVEN_POSITION = 0.25;

/** How finely the ramp is sampled. Enough steps that a band reads as a ramp. */
export const QUICK_LOOK_LUT_STEPS = 48;

/** The narrowest a column may be: below this a fill stops being a mark to aim at. */
export const QUICK_LOOK_COLUMN_FLOOR = 32;

/**
 * The widest an EXPANDED column head prints before its segments wrap inside it.
 * The number lives here beside the floor and is applied by the sheet
 * (`.quick-look-head.is-expanded`), because one expanded head is the only thing
 * on the picture allowed to spend the card's width on a name.
 */
export const QUICK_LOOK_COLUMN_EXPANDED_CAP = 320;

/**
 * The two tracks that are not cells: the row-head column and the row-margin
 * column, as the `minmax` bounds `quickLookColumnTracks` writes.
 *
 * Named rather than inlined because a second picture has to measure against
 * them: Paimon's matrix decides whether a column track is wide enough to carry
 * a second line of text, and it can only do that from the same two numbers the
 * template spends before the cells get any width at all (ADR-0128, Phase 12).
 */
export const QUICK_LOOK_ROW_HEAD_TRACK = { min: 96, max: 168 } as const;
export const QUICK_LOOK_MARGIN_TRACK = { min: 80, max: 150 } as const;

/**
 * The row-head track as an unvirtualized picture spends it: content-sized
 * between the two bounds, because every row of such a picture is drawn and the
 * widest label can therefore settle the track once.
 *
 * A virtualized picture cannot spend it that way — only the drawn rows have a
 * content width, so the track would resize as the reader scrolls — and passes
 * its own fixed width instead (ADR-0128, Phase 13). Since there is one grid and
 * it is virtualized, no picture spends it this way any more; the default stays
 * as the bound a caller without a window of its own would take, and the two
 * numbers are still what the column-total list's label track is cut to.
 */
const QUICK_LOOK_ROW_HEAD_MINMAX =
  `minmax(${QUICK_LOOK_ROW_HEAD_TRACK.min}px, ${QUICK_LOOK_ROW_HEAD_TRACK.max}px)`;

/**
 * The picture's grid template: the row-head track, one track per column, and
 * the row-margin track.
 *
 * Every column is compact — the 32px cell floor, `1fr` spreading whatever the
 * card has — and prints its trailing name segment ellipsized, because a picture
 * is read across its cells and not across its headings. The one column the
 * reader expanded takes `minmax(auto, 1fr)` instead, so the head's own
 * `max-content` minimum widens THAT track and no other; a picture whose tracks
 * add up to more than the card scrolls sideways inside it, as it already does
 * (ADR-0087, Phase 10).
 *
 * `expanded` holds column NODE keys (`columnNodeKey`), which is what the card's
 * click delegation resolves, so nothing has to translate between the two.
 *
 * `rowHeadTrack` is the first track as CSS spells it, and it exists because a
 * virtualized picture may not leave that track to its content: a track sized
 * by the drawn row heads changes width as different rows are drawn, which moves
 * every column under a reader who is only scrolling. Such a picture states a
 * width; every other caller keeps the content-sized default.
 */
export function quickLookColumnTracks(
  columns: readonly QuickLookHead[],
  expanded: ReadonlySet<string>,
  rowHeadTrack: string = QUICK_LOOK_ROW_HEAD_MINMAX,
): string {
  const compact = `minmax(${QUICK_LOOK_COLUMN_FLOOR}px, 1fr)`;
  const anyExpanded = columns.some((column) => expanded.has(columnNodeKey(column)));
  const body = anyExpanded
    ? columns
        .map((column) => (expanded.has(columnNodeKey(column)) ? "minmax(auto, 1fr)" : compact))
        .join(" ")
    : `repeat(${columns.length}, ${compact})`;
  return `${rowHeadTrack} ${body}`
    + ` minmax(${QUICK_LOOK_MARGIN_TRACK.min}px, ${QUICK_LOOK_MARGIN_TRACK.max}px)`;
}

/**
 * A nested name as the segments an expanded head prints, one per line.
 *
 * The split is on the dot the projections already address leaves by
 * (`payment.tip_amount`, `route_segments.list.element`), and every segment is
 * printed: a head that dropped one would be printing a different address than
 * the one the reader is about to open. A name with no dot is one segment, and
 * a name that is nothing but dots keeps its verbatim self rather than printing
 * as nothing at all.
 */
export function nestedSegments(label: string): string[] {
  const segments = label.split(".").filter((segment) => segment.length > 0);
  return segments.length === 0 ? [label] : segments;
}

/**
 * A load that contributes nothing: the sum of no members.
 *
 * Both record readings are a known zero rather than null, as the native
 * `LoadSum` starts, so a head with no cells weighs zero and only a member that
 * declares no count turns a sum into an unknown.
 */
export const EMPTY_LOAD: QuickLookLoad = { bytes: 0, records: 0, deleteRecords: 0, leaves: 0 };

/**
 * Sum loads by the margins rule the native `LoadSum` follows: one member that
 * declares no count makes the total unknowable rather than smaller, for
 * records and for delete records alike.
 *
 * An ORC Stream declares no record count, so a Column of Streams has none
 * either; and a bucket where one file withheld its delete count has an
 * unknown number of deletes, not a smaller one — publishing the three files
 * that did count as the bucket's deletions would read as the whole. The sum
 * of nothing is a known zero, which is what a head with no cells weighs.
 */
export function sumLoads(loads: Iterable<QuickLookLoad>): QuickLookLoad {
  let bytes = 0;
  let leaves = 0;
  let records: number | null = 0;
  let deleteRecords: number | null = 0;
  for (const load of loads) {
    bytes += load.bytes;
    leaves += load.leaves;
    records = records === null || load.records === null ? null : records + load.records;
    deleteRecords = deleteRecords === null || load.deleteRecords === null
      ? null
      : deleteRecords + load.deleteRecords;
  }
  return { bytes, records, deleteRecords, leaves };
}

/** The one number a cell or a head is drawn by, on the chosen metric. */
export function loadValue(load: QuickLookLoad, metric: QuickLookMetric): number {
  switch (metric) {
    case "bytes":
      return load.bytes;
    case "records":
      return load.records ?? 0;
    case "leaves":
      return load.leaves;
  }
}

/**
 * The key one cell answers to, for hover, pinning and the Outline's ring.
 *
 * Built from the two head keys the account minted rather than from the two
 * indices, so a key survives the reader asking for the whole layer: the same
 * Column Chunk keeps the same key whether it is drawn at row 2 of the folded
 * picture or at row 40 of the un-elided one.
 */
export function cellKey(row: QuickLookHead, column: QuickLookHead): string {
  return `${row.key}|${column.key}`;
}

/**
 * The keys the two axes and the ribbon answer to, in the same namespace as a
 * cell's.
 *
 * Axis-prefixed because nothing stops one account from minting `column:6` on
 * both axes — a Parquet Row Group crosses its Column Chunks with page
 * positions, and a Column Chunk page could as easily cross the reverse. Two
 * nodes sharing a hover key is two marks lighting for one pointer, which reads
 * as the picture having lost track of what is under the cursor.
 */
export function rowNodeKey(head: QuickLookHead): string {
  return `row:${head.key}`;
}

export function columnNodeKey(head: QuickLookHead): string {
  return `column:${head.key}`;
}

export function ribbonNodeKey(head: QuickLookRibbonHead): string {
  return `ribbon:${head.key}`;
}

export function ribbonMemberNodeKey(
  head: QuickLookRibbonHead,
  member: QuickLookRibbonMember,
): string {
  return `ribbon:${head.key}/${member.key}`;
}

/**
 * The active key when it names THIS head or one of its members, and `null`
 * otherwise — the ribbon's `withinRow` (ADR-0087, Phase 13).
 *
 * What it buys is the same thing the matrix's row narrowing buys: a memoised
 * chip handed the whole active key re-renders on every crossing anywhere in the
 * picture, and handed this one it re-renders only when the crossing is its own.
 * A lineage of five heads and thirty members costs two chip renders per
 * crossing instead of thirty-five.
 */
export function withinHead(
  key: string | null,
  head: QuickLookRibbonHead,
): string | null {
  if (key === null) return null;
  return key === ribbonNodeKey(head) || key.startsWith(`${ribbonNodeKey(head)}/`)
    ? key
    : null;
}

/**
 * The request a page still owes its picture once it is on screen, for one state
 * of detail.
 *
 * The Route asks the Session for the `folded` account before the page renders,
 * so this is `null` for every entry the Session already holds, in flight,
 * landed or failed alike: a failure is the reader's to retry, not a mount's.
 * The two cases it answers are a Session that was already open when the
 * workbench mounted, which no Route pass ever saw, and the `all` account of a
 * subject the Tab remembers the reader asked for — the Route never asks for
 * that one, so a page returned to after a move has to ask for it again.
 *
 * Format-free on purpose. Every format's page host asks the same question with
 * the same answer, and the one thing that varies — which subject this Route
 * draws — is what the per-format adapter already decided before calling here.
 */
export function quickLookMountRequest(
  subject: QuickLookSubject | null,
  detail: QuickLookDetail,
  held: QuickLookState | undefined,
): QuickLookRequest | null {
  if (subject === null || held !== undefined) return null;
  return { subject, detail };
}

/**
 * The subject one target's picture is of, given what a Tab is looking for
 * (ADR-0087, Phase 13).
 *
 * A filter names a different SUBJECT and never a state of one, so this is the
 * one place the two are joined: the host asks for it, the Outline ring resolves
 * it, and the key it mints is what the Session's map and the Tab's remembered
 * expansion are held under. The text is trimmed here because the trim decides
 * identity — `east` and `east ` are one subject — and an empty filter is the
 * whole target rather than a subject that narrows nothing.
 */
export function quickLookFilteredSubject(
  subject: QuickLookSubject,
  text: string | undefined,
): QuickLookSubject {
  if (subject.kind !== "target") return subject;
  const trimmed = text?.trim() ?? "";
  return trimmed === "" ? { kind: "target" } : { kind: "target", rowFilter: trimmed };
}

/** Which of a target's subjects a host draws, and the keys it holds them under. */
export interface QuickLookDrawnSubject {
  subject: QuickLookSubject;
  foldedKey: string;
  allKey: string;
  /**
   * Whether the subject drawn is not the one the Tab is looking for — the one
   * frame or two while a narrowed projection is in flight.
   */
  stale: boolean;
}

/**
 * Which subject the card is handed, so a keystroke never blanks the picture
 * (ADR-0087, Phase 13, V4).
 *
 * The subject the Tab is looking for the moment its folded account has settled
 * — landed or failed — and until then the last one that had, falling back to
 * the Route's own unfiltered subject, which is the one account a page is never
 * without. A host that simply drew the narrowed subject would draw a `pending`
 * card between every two keystrokes, and a reader cannot aim at a picture that
 * disappears while they type.
 *
 * Pure, and separate from the host, because this is the whole of the rule: the
 * debounce and the ref that remembers the last drawn subject are plumbing, and
 * what a reader ends up looking at is this function.
 */
export function drawnQuickLookSubject({
  route,
  filter,
  accounts,
  previous = null,
  fileReference,
}: {
  /** The Route's own subject: what the page is a page of. */
  route: QuickLookSubject;
  /** What the Tab is looking for, already debounced by the host. */
  filter: string | undefined;
  accounts: Readonly<Record<string, QuickLookState>>;
  /** The subject drawn on the previous render, or none on the first. */
  previous?: QuickLookSubject | null;
  fileReference?: string;
}): QuickLookDrawnSubject {
  const held = (subject: QuickLookSubject): boolean => {
    const state = accounts[quickLookKey({ subject, detail: "folded" }, fileReference)];
    return state !== undefined && (state.data !== null || state.error !== null);
  };
  const wanted = quickLookFilteredSubject(route, filter);
  const narrowed = wanted.kind === "target" && wanted.rowFilter !== undefined;
  const subject = !narrowed || held(wanted)
    ? wanted
    : previous !== null && previous.kind === "target" && held(previous)
      ? previous
      : route;
  return {
    subject,
    foldedKey: quickLookKey({ subject, detail: "folded" }, fileReference),
    allKey: quickLookKey({ subject, detail: "all" }, fileReference),
    stale: quickLookKey({ subject, detail: "folded" }, fileReference)
      !== quickLookKey({ subject: wanted, detail: "folded" }, fileReference),
  };
}

/** Cells by `row|column` index, so the grid is drawn by lookup rather than scan. */
export function cellIndex(account: QuickLookAccount): Map<string, QuickLookCell> {
  const map = new Map<string, QuickLookCell>();
  for (const cell of account.cells) map.set(`${cell.row}|${cell.column}`, cell);
  return map;
}

export interface QuickLookTotals {
  /** One per row head, in the account's own order. */
  rows: QuickLookLoad[];
  /** One per column head. */
  columns: QuickLookLoad[];
  /** The whole account, summed across its rows. */
  all: QuickLookLoad;
}

/**
 * The margins.
 *
 * A margin reads each head's own declared load rather than summing the cells
 * that cross it, and the difference is not cosmetic: a Parquet Row Group's
 * bytes ARE its Column Chunks' bytes, but its rows are not their values —
 * every chunk holds the same rows — so summing the row would multiply the
 * file's records by its column count. The account declares the head's load
 * because only the format knows which of the two its axis is.
 *
 * The grand total sums the row heads for the same reason: rows are the axis
 * that partitions the subject, so their sum is the subject.
 */
export function quickLookTotals(account: QuickLookAccount): QuickLookTotals {
  const rows = account.rows.map((head) => head.load);
  const columns = account.columns.map((head) => head.load);
  return { rows, columns, all: sumLoads(rows) };
}

export interface QuickLookMaxima {
  /** The largest cell, which is what the ramp's high end stands for. */
  cell: number;
  row: number;
  column: number;
}

export function quickLookMaxima(
  account: QuickLookAccount,
  totals: QuickLookTotals,
  metric: QuickLookMetric,
): QuickLookMaxima {
  const most = (loads: readonly QuickLookLoad[]) =>
    loads.reduce((top, load) => Math.max(top, loadValue(load, metric)), 0);
  return {
    cell: account.cells.reduce((top, cell) => Math.max(top, loadValue(cell.load, metric)), 0),
    row: most(totals.rows),
    column: most(totals.columns),
  };
}

// ---------------------------------------------------------------------------
// The even share
// ---------------------------------------------------------------------------

/**
 * What this load declares on the metric, or `null` where it declares nothing.
 *
 * The difference `loadValue` deliberately flattens to zero so a cell can be
 * drawn: an ORC Stream that has no record count and one that counted none are
 * the same number to a fill and two different facts to a share.
 */
export function declaredValue(load: QuickLookLoad, metric: QuickLookMetric): number | null {
  return metric === "records" ? load.records : loadValue(load, metric);
}

/**
 * How many members of its own axis one drawn head stands for: itself, or the
 * members a folded range covers.
 */
export function headMembers(head: QuickLookHead): number {
  return head.folded ?? 1;
}

/** The index, on the un-elided axis, of the first member the head at `index` stands for. */
export function firstMemberIndex(heads: readonly QuickLookHead[], index: number): number {
  let members = 0;
  for (let position = 0; position < index && position < heads.length; position += 1) {
    members += headMembers(heads[position]);
  }
  return members;
}

/**
 * What a click on a folded node reveals once the whole layer is drawn: the
 * first member row and column it stood for, as indexes on the un-elided axes.
 * `null` for a node that is not folded — such a node opens its own page or
 * pins its reading, and a click on it never asks for more picture.
 */
export interface QuickLookReveal {
  row: number | null;
  column: number | null;
}

export function foldedReveal(account: QuickLookAccount, key: string): QuickLookReveal | null {
  const rowIndex = account.rows.findIndex((head) => rowNodeKey(head) === key);
  if (rowIndex >= 0) {
    return account.rows[rowIndex].folded === null
      ? null
      : { row: firstMemberIndex(account.rows, rowIndex), column: null };
  }
  const columnIndex = account.columns.findIndex((head) => columnNodeKey(head) === key);
  if (columnIndex >= 0) {
    return account.columns[columnIndex].folded === null
      ? null
      : { row: null, column: firstMemberIndex(account.columns, columnIndex) };
  }
  for (let row = 0; row < account.rows.length; row += 1) {
    const rowHead = account.rows[row];
    if (!key.startsWith(`${rowHead.key}|`)) continue;
    const columnKey = key.slice(rowHead.key.length + 1);
    const column = account.columns.findIndex((head) => head.key === columnKey);
    if (column < 0) return null;
    const columnHead = account.columns[column];
    if (rowHead.folded === null && columnHead.folded === null) return null;
    return {
      row: firstMemberIndex(account.rows, row),
      column: firstMemberIndex(account.columns, column),
    };
  }
  return null;
}

/** Every member behind one axis, a range counted by what it folded. */
export function axisMembers(heads: readonly QuickLookHead[]): number {
  return heads.reduce((total, head) => total + headMembers(head), 0);
}

/**
 * How many member crossings one drawn cell stands for.
 *
 * One on an un-elided picture, and the product of its two heads' members on a
 * folded one — which is the whole reason the share is weighted rather than
 * counted per cell. A fold's ranges are uneven (13 and 14 Row Groups in a
 * 320-row file), so an even share per *cell* would draw the 14-member range
 * warmer than the 13-member one on a perfectly even file: a skew the fold
 * invented and the reader would read as the file's.
 */
export function cellCrossings(row: QuickLookHead, column: QuickLookHead): number {
  return headMembers(row) * headMembers(column);
}

/**
 * How many member crossings one drawn head stands for: its own members times
 * every member of the other axis, so a head and its cells read on one scale.
 *
 * Exact where a head's load is the sum of the cells that cross it (bytes,
 * leaves). Where the axis repeats a reading instead — a Parquet Row Group's
 * records are its rows, not the sum of its Column Chunks' values — a head's
 * ratio is a reading of the same layer on a different denominator, which is
 * the margins rule (`quickLookTotals`) showing through and not a second scale.
 */
export function headCrossings(head: QuickLookHead, acrossMembers: number): number {
  return headMembers(head) * acrossMembers;
}

/**
 * The even share: what ONE member crossing would carry if the account's load on
 * this metric were spread evenly over the crossings that declare it.
 *
 * Colour is a reading of each cell against this, not against the heaviest
 * cell: a picture whose cells all weigh the same is an evenly spread layer,
 * and drawing it as the ramp's high end everywhere would say "every cell is
 * the heaviest", which is true and useless. Per crossing rather than per cell
 * so that the same file reads the same in both states of detail. `null` when
 * no cell declares the metric or the declared load is nothing.
 *
 * The one scale the whole card reads: colours, the legend's 1× and the column
 * lines' ratios all come from here, which is why a narrowed subject's scale is
 * applied in this one function rather than in each of them.
 */
export function evenShare(account: QuickLookAccount, metric: QuickLookMetric): number | null {
  // A narrowed subject is read against the WHOLE one (the owner's decision of
  // 2026-09-12): the account publishes the table's load and the crossings it
  // is spread over, so a coordinate keeps its colour as the list beside it
  // shortens. Only a filtered account carries it, so every other picture is
  // read exactly as it always was.
  if (account.scale !== undefined) {
    const declared = declaredValue(account.scale.load, metric);
    if (declared === null || !(declared > 0) || account.scale.crossings === 0) return null;
    return declared / account.scale.crossings;
  }
  let total = 0;
  let crossings = 0;
  for (const cell of account.cells) {
    const row = account.rows[cell.row];
    const column = account.columns[cell.column];
    if (row === undefined || column === undefined) continue;
    const declared = declaredValue(cell.load, metric);
    if (declared === null) continue;
    total += declared;
    crossings += cellCrossings(row, column);
  }
  return crossings === 0 || !(total > 0) ? null : total / crossings;
}

/**
 * What one node would carry if the layer were even: the even share times the
 * crossings it stands for, or `null` when there is no share to expect from.
 */
export function expectedLoad(even: number | null, crossings: number): number | null {
  if (even === null || !(even > 0) || !(crossings > 0)) return null;
  return even * crossings;
}

/**
 * How many times its expected load a node actually carries — the number the tip
 * and the pinned strip state — or `null` when there is nothing to read against.
 *
 * A declared zero is `0×` and not nothing: an empty bucket in a layer with an
 * even share is a reading, and the strongest one on the page.
 */
export function shareRatio(value: number, expected: number | null): number | null {
  if (expected === null || !(expected > 0)) return null;
  return Math.max(0, value) / expected;
}

/**
 * Where a value sits on the ramp against what it was expected to carry, or
 * `null` when it sits nowhere.
 *
 * The ratio is read in doublings (log₂) and clamped to the span: a node at its
 * expected load sits at `QUICK_LOOK_EVEN_POSITION`, one at 1/4× of it (span 4×)
 * at the low end, one at 4× or more at the high end. The same colour therefore
 * means the same skew in every picture, whatever its absolute numbers.
 *
 * The second argument is the node's EXPECTED load — the even share times the
 * crossings it stands for — and not the bare even share, which is the same
 * number only for a cell that stands for one crossing.
 *
 * Zero load is not the ramp's low end. A cell with no bytes and a cell with a
 * quarter of its share are different readings, and painting both green is how
 * an empty bucket came to look like a healthy one — so a null here is drawn
 * as `--quick-look-empty` instead.
 */
export function sharePosition(
  value: number,
  expected: number | null,
  span: QuickLookSpan,
): number | null {
  if (!(value > 0) || expected === null || !(expected > 0)) return null;
  const reach = spanDoublings(span);
  const doublings = Math.max(-reach, Math.min(reach, Math.log2(value / expected)));
  return doublings <= 0
    ? QUICK_LOOK_EVEN_POSITION * (1 + doublings / reach)
    : QUICK_LOOK_EVEN_POSITION + (1 - QUICK_LOOK_EVEN_POSITION) * (doublings / reach);
}

/** A part of a whole, clamped to 0…1. A zero whole has no shares, not equal ones. */
export function share(value: number, total: number): number {
  if (!(total > 0)) return 0;
  return Math.min(1, Math.max(0, value / total));
}

/** A share as a CSS length. Not copy: this is the geometry of a bar. */
export function barWidth(value: number, total: number): string {
  return `${(share(value, total) * 100).toFixed(2)}%`;
}

// ---------------------------------------------------------------------------
// The ramp
// ---------------------------------------------------------------------------

/** The five stops and the two inks, as the tokens declared them. */
export interface QuickLookRamp {
  stops: readonly string[];
  /** Ink for a fill light enough to carry dark text. */
  inkOnLight: string;
  /** Ink for a fill dark enough to carry light text. */
  inkOnDark: string;
}

export interface QuickLookFill {
  background: string;
  ink: string;
  /** Relative luminance of the fill, which is what chose the ink. */
  luminance: number;
}

/** The custom properties a theme declares the ramp and its two inks in. */
export const QUICK_LOOK_RAMP_PROPERTIES = [
  "--quick-look-ramp-0",
  "--quick-look-ramp-1",
  "--quick-look-ramp-2",
  "--quick-look-ramp-3",
  "--quick-look-ramp-4",
] as const;

export const QUICK_LOOK_INK_ON_LIGHT_PROPERTY = "--quick-look-ink-on-light";
export const QUICK_LOOK_INK_ON_DARK_PROPERTY = "--quick-look-ink-on-dark";

/**
 * The ramp as `tokens.css` declares it on `:root`, for a caller with no
 * document to ask.
 *
 * These are the dark theme's values because `:root` IS the dark theme here —
 * `[data-theme="light"]` overrides it — so a picture rendered with no document
 * draws the same ramp the application draws before a theme is applied. It is a
 * duplicate of the tokens, and deliberately: the alternative is a picture that
 * silently loses its colours in every environment without a style engine, which
 * is where the tests read it.
 */
export const QUICK_LOOK_FALLBACK_RAMP: QuickLookRamp = {
  stops: ["#2e9848", "#d9bd1c", "#f88b00", "#f53e36", "#d0183a"],
  inkOnLight: "#1f1f1f",
  inkOnDark: "#ffffff",
};

/**
 * The theme's own ramp, read from the document once.
 *
 * The one place this module touches anything outside its arguments, and it is
 * here rather than in the card because the fallback belongs beside the values
 * it stands in for. A property a style engine has not resolved comes back empty
 * or as an unsubstituted `var()` chain; both are "this theme has no ramp yet",
 * and `buildQuickLookLut` answers an unreadable stop with no fills rather than
 * with invented ones.
 */
export function readQuickLookRamp(): QuickLookRamp {
  if (typeof document === "undefined" || typeof getComputedStyle !== "function") {
    return QUICK_LOOK_FALLBACK_RAMP;
  }
  const computed = getComputedStyle(document.documentElement);
  const read = (property: string, fallback: string): string => {
    const value = computed.getPropertyValue(property).trim();
    return value.length > 0 ? value : fallback;
  };
  return {
    stops: QUICK_LOOK_RAMP_PROPERTIES.map(
      (property, index) => read(property, QUICK_LOOK_FALLBACK_RAMP.stops[index]),
    ),
    inkOnLight: read(
      QUICK_LOOK_INK_ON_LIGHT_PROPERTY,
      QUICK_LOOK_FALLBACK_RAMP.inkOnLight,
    ),
    inkOnDark: read(
      QUICK_LOOK_INK_ON_DARK_PROPERTY,
      QUICK_LOOK_FALLBACK_RAMP.inkOnDark,
    ),
  };
}

/** One string the whole ramp is identified by, for a memo's dependency list. */
export function rampSignature(ramp: QuickLookRamp): string {
  return [...ramp.stops, ramp.inkOnLight, ramp.inkOnDark].join("|");
}

type Oklab = readonly [number, number, number];
type Rgb = readonly [number, number, number];

const HEX = /^#?([0-9a-f]{3}|[0-9a-f]{6})$/i;
const RGB = /^rgba?\(\s*([\d.]+)[\s,]+([\d.]+)[\s,]+([\d.]+)/i;

/**
 * A token's value as three 0…1 channels, or `null` when it is not a colour.
 *
 * Both notations are accepted because a custom property is returned as it was
 * declared: a stop written as a hex arrives as one, and a stop a theme chose to
 * write as `rgb()` would arrive as that. A value this cannot read — a `var()`
 * chain, an empty string on a document that has not applied its tokens — is a
 * ramp that does not exist yet, and a picture without one draws no fills rather
 * than inventing them.
 */
function parseColor(value: string): Rgb | null {
  const text = value.trim();
  const hex = HEX.exec(text);
  if (hex) {
    const digits = hex[1];
    const wide = digits.length === 6
      ? digits
      : digits.split("").map((digit) => `${digit}${digit}`).join("");
    const bytes = [0, 2, 4].map((at) => Number.parseInt(wide.slice(at, at + 2), 16));
    return [bytes[0] / 255, bytes[1] / 255, bytes[2] / 255] as const;
  }
  const rgb = RGB.exec(text);
  if (rgb) {
    const channels = [rgb[1], rgb[2], rgb[3]].map((part) => Number(part) / 255);
    if (channels.some((channel) => !Number.isFinite(channel))) return null;
    return [channels[0], channels[1], channels[2]] as const;
  }
  return null;
}

function toLinear(channel: number): number {
  return channel <= 0.04045 ? channel / 12.92 : ((channel + 0.055) / 1.055) ** 2.4;
}

function toGamma(channel: number): number {
  const c = Math.min(1, Math.max(0, channel));
  return c <= 0.0031308 ? 12.92 * c : 1.055 * c ** (1 / 2.4) - 0.055;
}

function rgbToOklab(rgb: Rgb): Oklab {
  const r = toLinear(rgb[0]);
  const g = toLinear(rgb[1]);
  const b = toLinear(rgb[2]);
  const l = Math.cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
  const m = Math.cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
  const s = Math.cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
  return [
    0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
    1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
    0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s,
  ] as const;
}

function oklabToLinear([L, a, b]: Oklab): Rgb {
  const l = (L + 0.3963377774 * a + 0.2158037573 * b) ** 3;
  const m = (L - 0.1055613458 * a - 0.0638541728 * b) ** 3;
  const s = (L - 0.0894841775 * a - 1.2914855480 * b) ** 3;
  return [
    4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
    -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
    -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s,
  ] as const;
}

function inGamut(rgb: Rgb): boolean {
  return rgb.every((channel) => channel >= -0.0005 && channel <= 1.0005);
}

/** OKLab back to a hex fill, pulling chroma in until the colour is displayable. */
function toFill(lab: Oklab, ramp: QuickLookRamp): QuickLookFill {
  let [L, a, b] = lab;
  let linear = oklabToLinear([L, a, b]);
  for (let attempt = 0; attempt < 40 && !inGamut(linear); attempt += 1) {
    a *= 0.92;
    b *= 0.92;
    linear = oklabToLinear([L, a, b]);
  }
  const [r, g, blue] = linear.map((channel) => Math.min(1, Math.max(0, channel)));
  const luminance = 0.2126 * r + 0.7152 * g + 0.0722 * blue;
  const background = `#${[r, g, blue]
    .map((channel) => Math.round(toGamma(channel) * 255).toString(16).padStart(2, "0"))
    .join("")}`;
  return {
    background,
    // Text drawn INSIDE a fill takes its ink from the fill, never from a text
    // token: the one exception the colour rules make, because the fill is the
    // background and no token knows which one a cell drew.
    ink: luminance > 0.28 ? ramp.inkOnLight : ramp.inkOnDark,
    luminance,
  };
}

/**
 * The ramp sampled at `steps` points, low first, interpolated in OKLab.
 *
 * OKLab rather than sRGB because a green-to-red ramp interpolated in sRGB
 * passes through a muddy band that reads as its own category; and a lookup
 * table rather than a per-cell conversion because an un-elided account is up to
 * 32,768 cells and none of them needs its own cube root.
 *
 * The ends are exact. `lut[0]` is the first token and `lut[steps - 1]` is the
 * last, so the legend's gradient and the tokens a theme declares cannot drift.
 */
export function buildQuickLookLut(
  ramp: QuickLookRamp,
  steps: number = QUICK_LOOK_LUT_STEPS,
): QuickLookFill[] {
  const parsed = ramp.stops.map(parseColor);
  if (parsed.length < 2 || parsed.some((stop) => stop === null)) return [];
  const stops = (parsed as Rgb[]).map(rgbToOklab);
  const segments = stops.length - 1;
  return Array.from({ length: steps }, (_, index) => {
    const t = steps === 1 ? 0 : index / (steps - 1);
    const position = t >= 1 ? segments : t * segments;
    const segment = Math.min(segments - 1, Math.floor(position));
    const local = position - segment;
    const from = stops[segment];
    const to = stops[segment + 1];
    return toFill(
      [
        from[0] + (to[0] - from[0]) * local,
        from[1] + (to[1] - from[1]) * local,
        from[2] + (to[2] - from[2]) * local,
      ],
      ramp,
    );
  });
}

/** The fill for a normalised position, or `null` when there is no ramp to read. */
export function fillAt(
  lut: readonly QuickLookFill[],
  t: number,
): QuickLookFill | null {
  if (lut.length === 0) return null;
  const clamped = Math.min(1, Math.max(0, t));
  return lut[Math.round(clamped * (lut.length - 1))] ?? null;
}

/** The legend's bar: the same table, as a CSS gradient. */
export function lutGradient(lut: readonly QuickLookFill[]): string | undefined {
  if (lut.length === 0) return undefined;
  const sampled = lut.filter((_, index) => index % 4 === 0 || index === lut.length - 1);
  const stops = sampled.map(
    (fill, index) => `${fill.background} ${((index / (sampled.length - 1)) * 100).toFixed(1)}%`,
  );
  return `linear-gradient(to right, ${stops.join(", ")})`;
}

// ---------------------------------------------------------------------------
// The fold and the twin
// ---------------------------------------------------------------------------

/** What one axis of a folded account stands for, as the strip states it. */
export interface QuickLookAxisFold {
  /** Ranges and unfolded heads alike: what the picture actually draws. */
  drawn: number;
  /** Every member behind them, which is what "load all" would draw. */
  members: number;
  /** Whether any head on this axis stands for more than itself. */
  folded: boolean;
}

export interface QuickLookFold {
  rows: QuickLookAxisFold;
  columns: QuickLookAxisFold;
  /** Whether either axis was elided, which is the only reason a strip exists. */
  folded: boolean;
}

/**
 * What the folded picture elided, on each axis.
 *
 * The member counts are read off the heads rather than off a note, because the
 * strip's offer is the one sentence a reader decides with: "Load all 320 × 12"
 * on an account that folded 320 Row Groups into 24 ranges has to say 320 and
 * not 24. A head that stands only for itself counts one; a range counts what it
 * folded.
 */
export function quickLookFold(account: QuickLookAccount): QuickLookFold {
  const rows = axisFold(account.rows);
  const columns = axisFold(account.columns);
  return { rows, columns, folded: rows.folded || columns.folded };
}

function axisFold(heads: readonly QuickLookHead[]): QuickLookAxisFold {
  return {
    drawn: heads.length,
    members: axisMembers(heads),
    folded: heads.some((head) => head.folded !== null),
  };
}

export interface QuickLookTwinRow {
  key: string;
  head: QuickLookHead;
  /** One per column head; `null` where the account crossed nothing. */
  values: (number | null)[];
  /** The row's own declared total on this metric. */
  total: number;
}

/**
 * The same account as values, for the reader the palette fails.
 *
 * Every row the account carries, folded or not: the twin is a reading of the
 * account it was handed, so a folded picture's twin prints the ranges and an
 * un-elided one's prints every member.
 */
export function twinRows(
  account: QuickLookAccount,
  metric: QuickLookMetric,
): QuickLookTwinRow[] {
  const cells = cellIndex(account);
  return account.rows.map((head, row) => ({
    key: head.key,
    head,
    values: account.columns.map((_, column) => {
      const cell = cells.get(`${row}|${column}`);
      return cell ? loadValue(cell.load, metric) : null;
    }),
    total: loadValue(head.load, metric),
  }));
}

// ---------------------------------------------------------------------------
// The format's own words
// ---------------------------------------------------------------------------

const AXIS_KEY: Record<QuickLookAxisKind, MessageKey> = {
  rowGroup: "quickLook.axis.rowGroup",
  column: "quickLook.axis.column",
  page: "quickLook.axis.page",
  pagePosition: "quickLook.axis.pagePosition",
  stripe: "quickLook.axis.stripe",
  streamKind: "quickLook.axis.streamKind",
  blockRange: "quickLook.axis.blockRange",
  sizeBand: "quickLook.axis.sizeBand",
  partition: "quickLook.axis.partition",
  bucket: "quickLook.axis.bucket",
  level: "quickLook.axis.level",
  fileClass: "quickLook.axis.fileClass",
  fileRole: "quickLook.axis.fileRole",
};

const AXIS_PLURAL_KEY: Record<QuickLookAxisKind, MessageKey> = {
  rowGroup: "quickLook.axisPlural.rowGroup",
  column: "quickLook.axisPlural.column",
  page: "quickLook.axisPlural.page",
  pagePosition: "quickLook.axisPlural.pagePosition",
  stripe: "quickLook.axisPlural.stripe",
  streamKind: "quickLook.axisPlural.streamKind",
  blockRange: "quickLook.axisPlural.blockRange",
  sizeBand: "quickLook.axisPlural.sizeBand",
  partition: "quickLook.axisPlural.partition",
  bucket: "quickLook.axisPlural.bucket",
  level: "quickLook.axisPlural.level",
  fileClass: "quickLook.axisPlural.fileClass",
  fileRole: "quickLook.axisPlural.fileRole",
};

const LEAF_KEY: Record<QuickLookLeafKind, MessageKey> = {
  dataFile: "quickLook.leaf.dataFile",
  page: "quickLook.leaf.page",
  stream: "quickLook.leaf.stream",
  block: "quickLook.leaf.block",
  file: "quickLook.leaf.file",
};

const LEAF_PLURAL_KEY: Record<QuickLookLeafKind, MessageKey> = {
  dataFile: "quickLook.leafPlural.dataFile",
  page: "quickLook.leafPlural.page",
  stream: "quickLook.leafPlural.stream",
  block: "quickLook.leafPlural.block",
  file: "quickLook.leafPlural.file",
};

/**
 * The leaf word as a control's label rather than as a word inside a sentence.
 *
 * A separate key rather than a capitalisation applied here, because which words
 * a language capitalises in a label is the language's decision and not this
 * module's.
 */
const LEAF_TITLE_KEY: Record<QuickLookLeafKind, MessageKey> = {
  dataFile: "quickLook.leafTitle.dataFile",
  page: "quickLook.leafTitle.page",
  stream: "quickLook.leafTitle.stream",
  block: "quickLook.leafTitle.block",
  file: "quickLook.leafTitle.file",
};

const RECORD_KEY: Record<QuickLookRecordWord, MessageKey> = {
  physicalRecords: "quickLook.record.physicalRecords",
  rows: "quickLook.record.rows",
  values: "quickLook.record.values",
  objects: "quickLook.record.objects",
};

const RECORD_TITLE_KEY: Record<QuickLookRecordWord, MessageKey> = {
  physicalRecords: "quickLook.recordTitle.physicalRecords",
  rows: "quickLook.recordTitle.rows",
  values: "quickLook.recordTitle.values",
  objects: "quickLook.recordTitle.objects",
};

const FLAG_KEY: Record<QuickLookFlag, MessageKey> = {
  deletionVector: "quickLook.flag.deletionVector",
  deleteFile: "quickLook.flag.deleteFile",
  pendingClean: "quickLook.flag.pendingClean",
  dictionary: "quickLook.flag.dictionary",
};

const RIBBON_HEAD_KEY: Record<QuickLookRibbonHead["kind"], MessageKey> = {
  snapshot: "quickLook.ribbonHead.snapshot",
  schema: "quickLook.ribbonHead.schema",
  manifestList: "quickLook.ribbonHead.manifestList",
  indexManifest: "quickLook.ribbonHead.indexManifest",
  footer: "quickLook.ribbonHead.footer",
  columnIndex: "quickLook.ribbonHead.columnIndex",
  offsetIndex: "quickLook.ribbonHead.offsetIndex",
  bloomFilters: "quickLook.ribbonHead.bloomFilters",
  postscript: "quickLook.ribbonHead.postscript",
  fileFooter: "quickLook.ribbonHead.fileFooter",
  stripeStatistics: "quickLook.ribbonHead.stripeStatistics",
  stripeFooters: "quickLook.ribbonHead.stripeFooters",
  header: "quickLook.ribbonHead.header",
  writerSchema: "quickLook.ribbonHead.writerSchema",
  tableMetadata: "quickLook.ribbonHead.tableMetadata",
  manifestGroup: "quickLook.ribbonHead.manifestGroup",
  pointer: "quickLook.ribbonHead.pointer",
  checkpointGroup: "quickLook.ribbonHead.checkpointGroup",
  commitGroup: "quickLook.ribbonHead.commitGroup",
  properties: "quickLook.ribbonHead.properties",
  timeline: "quickLook.ribbonHead.timeline",
  metadataTable: "quickLook.ribbonHead.metadataTable",
};

export function axisKey(kind: QuickLookAxisKind): MessageKey {
  return AXIS_KEY[kind];
}

export function axisPluralKey(kind: QuickLookAxisKind): MessageKey {
  return AXIS_PLURAL_KEY[kind];
}

export function leafKey(kind: QuickLookLeafKind): MessageKey {
  return LEAF_KEY[kind];
}

export function leafPluralKey(kind: QuickLookLeafKind): MessageKey {
  return LEAF_PLURAL_KEY[kind];
}

export function leafTitleKey(kind: QuickLookLeafKind): MessageKey {
  return LEAF_TITLE_KEY[kind];
}

/**
 * Whether one cell of this account is one leaf, or a sum of leaves.
 *
 * The contract names the leaf the loads count (`leafKind`) and never the
 * cell, because a cell is the crossing of two axes and its noun differs by
 * format and page. What the card can state for every format is which of the
 * two a cell is: a Page on a Column Chunk's picture is a leaf; a Column Chunk
 * on the file's picture is a sum of its Pages, and a folded range more so.
 */
export function cellsAreLeaves(account: QuickLookAccount): boolean {
  return account.cells.every((cell) => cell.load.leaves <= 1);
}

export function recordKey(word: QuickLookRecordWord): MessageKey {
  return RECORD_KEY[word];
}

export function recordTitleKey(word: QuickLookRecordWord): MessageKey {
  return RECORD_TITLE_KEY[word];
}

export function flagKey(flag: QuickLookFlag): MessageKey {
  return FLAG_KEY[flag];
}

export function ribbonHeadKey(kind: QuickLookRibbonHead["kind"]): MessageKey {
  return RIBBON_HEAD_KEY[kind];
}

/** A metric as a control's label, in the account's own words. */
export function metricLabel(
  metric: QuickLookMetric,
  account: QuickLookAccount,
  t: QuickLookTranslate,
): string {
  switch (metric) {
    case "bytes":
      return t("quickLook.metric.bytes");
    case "records":
      return t(recordTitleKey(account.recordWord));
    case "leaves":
      return t(leafTitleKey(account.leafKind));
  }
}

/** The same metric inside a sentence, where a language lowercases it. */
export function metricWord(
  metric: QuickLookMetric,
  account: QuickLookAccount,
  t: QuickLookTranslate,
): string {
  switch (metric) {
    case "bytes":
      return t("quickLook.metric.bytes");
    case "records":
      return t(recordKey(account.recordWord));
    case "leaves":
      return t(leafPluralKey(account.leafKind));
  }
}

/** A load value in its own unit: bytes read as bytes, counts as counts. */
export function formatMetric(
  formats: Formatters,
  metric: QuickLookMetric,
  value: number,
): string {
  return metric === "bytes" ? formats.bytes(value) : formats.number(value);
}

/** The same value where the column is one margin wide. */
export function formatMetricCompact(
  formats: Formatters,
  metric: QuickLookMetric,
  value: number,
): string {
  return metric === "bytes" ? formats.bytes(value) : formats.compact(value);
}

/**
 * Which node of the retained structure this picture was drawn for.
 *
 * Only the words the subject itself carries: a Paimon partition is addressed
 * by an opaque reference, so the picture says "partition" and lets the head
 * labels — which are the partition's own values — say which one.
 */
export function subjectLabel(
  subject: QuickLookSubject,
  t: QuickLookTranslate,
  formats: Formatters,
  /**
   * What the subject's filter kept, where the account states it. The subject
   * alone carries the text and not the counts, and "the rows matching east" is
   * only a subject a reader can check once it says how many of how many.
   */
  filter?: { rowFilter?: QuickLookRowFilter; rowKind: QuickLookAxisKind },
): string {
  switch (subject.kind) {
    case "target":
      return filter?.rowFilter === undefined
        ? t("quickLook.subject.target")
        : t("quickLook.filteredSubject", {
            matched: formats.number(filter.rowFilter.matched),
            of: formats.number(filter.rowFilter.of),
            rows: t(axisPluralKey(filter.rowKind)).toLocaleLowerCase(),
            text: filter.rowFilter.text,
          });
    case "parquetRowGroup":
      return t("quickLook.subject.parquetRowGroup", {
        rowGroup: formats.number(subject.rowGroup),
      });
    case "parquetColumnChunk":
      return t("quickLook.subject.parquetColumnChunk", {
        rowGroup: formats.number(subject.rowGroup),
        column: formats.number(subject.column),
      });
    case "orcStripe":
      return t("quickLook.subject.orcStripe", { stripe: formats.number(subject.stripe) });
    case "orcColumn":
      return t("quickLook.subject.orcColumn", {
        stripe: formats.number(subject.stripe),
        column: formats.number(subject.column),
      });
    case "paimonPartition":
      return t("quickLook.subject.paimonPartition");
    case "paimonBucket":
      return t("quickLook.subject.paimonBucket");
  }
}

export interface QuickLookReadingLine {
  term: string;
  value: string;
}

/**
 * Every reading a load carries, as terms the catalog names and numbers the
 * formatters render.
 *
 * A null reading is omitted rather than printed as zero, which is the whole
 * reason the contract admits null: an ORC Stream that has no record count and
 * one that counted none are different facts.
 */
export function loadLines(
  load: QuickLookLoad,
  account: QuickLookAccount,
  t: QuickLookTranslate,
  formats: Formatters,
): QuickLookReadingLine[] {
  const lines: QuickLookReadingLine[] = [
    { term: t("quickLook.metric.bytes"), value: formats.bytes(load.bytes) },
  ];
  if (load.records !== null) {
    lines.push({
      term: t(recordTitleKey(account.recordWord)),
      value: formats.number(load.records),
    });
  }
  if (load.deleteRecords !== null) {
    lines.push({
      term: t("quickLook.metric.deleteRecords"),
      value: formats.number(load.deleteRecords),
    });
  }
  lines.push({
    term: t(leafTitleKey(account.leafKind)),
    value: formats.number(load.leaves),
  });
  return lines;
}

/**
 * The one reading the tip and the pinned strip add for the metric on screen:
 * how many times its even share this node carries.
 *
 * It is a line rather than a colour because a fill can only say "heavier than
 * even" and the reader's next question is always "by how much". A node that
 * declares nothing on this metric, or one in a layer with no even share at all,
 * says so instead of printing a ratio against a denominator nobody has.
 */
export function shareLine(
  load: QuickLookLoad,
  crossings: number,
  even: number | null,
  metric: QuickLookMetric,
  t: QuickLookTranslate,
  formats: Formatters,
): QuickLookReadingLine {
  const declared = declaredValue(load, metric);
  const ratio = declared === null
    ? null
    : shareRatio(declared, expectedLoad(even, crossings));
  return {
    term: t("quickLook.evenShareTerm"),
    value: ratio === null
      ? t("quickLook.evenShareAbsent")
      : t("quickLook.evenShareRatio", { ratio: formats.decimal(ratio, 1) }),
  };
}

/**
 * Whether this account's cells declare the chosen metric at all.
 *
 * A layer that declares no reading keeps the null, and colouring a picture by
 * one of those draws every cell as empty. That is the honest result — an ORC
 * Stream states bytes and never a record count — but a matrix of nothing looks
 * like a matrix that failed to load, so the card says whose reading is missing.
 */
export function declaresMetric(
  account: QuickLookAccount,
  metric: QuickLookMetric,
): boolean {
  if (metric !== "records") return true;
  return account.cells.some((cell) => cell.load.records !== null)
    || account.rows.some((row) => row.load.records !== null);
}

/**
 * Every hint the picture used to print around itself, as paragraphs
 * (ADR-0087, Phase 11).
 *
 * The owner's reading of a 480px card was that 180px of preamble stood between
 * the controls and the matrix, and that most of it was instruction rather than
 * evidence: how to read the axes, what the ramp means, which palette fails
 * whom, that an axis is a reading, and how to pin one. None of those is a state
 * of THIS account — they are the same words on every picture — so they moved
 * behind the card's ⓘ and the flow kept only what changes: the absent metric,
 * the fold, the notes, the totals and the pinned reading.
 *
 * Pure, and here rather than in the popover, because the same five sentences
 * are what a printed or exported picture would have to carry: a host that had
 * to reassemble them out of six catalog keys would assemble a different guide
 * than the one on screen.
 *
 * The order is the order a reader meets the picture in: what a cell is, what
 * its colour is measured against, who the colour fails, whether an axis is an
 * address at all, and what a click does.
 */
export function quickLookInfoParagraphs(
  account: QuickLookAccount,
  metric: QuickLookMetric,
  span: QuickLookSpan,
  t: QuickLookTranslate,
  formats: Formatters,
): string[] {
  const rows = t(axisPluralKey(account.rowKind));
  const columns = t(axisPluralKey(account.columnKind));
  const even = evenShare(account, metric);
  // The axes say where a cell is; the second sentence says what its colour
  // means. One paragraph, because a reader who has to look elsewhere for the
  // second one reads the picture wrong.
  const guide = cellsAreLeaves(account)
    ? t("quickLook.captionAxes", { rows, columns, leaf: t(leafKey(account.leafKind)) })
    : t("quickLook.captionAxesSummed", {
        rows,
        columns,
        leaves: t(leafPluralKey(account.leafKind)),
      });
  const paragraphs = [
    `${guide} ${t("quickLook.captionColour")}`,
    // What 1× stands for and where the ramp's ends are, in one sentence: the
    // legend beside the controls is now the ramp and its two marks alone, and
    // the marks are only readable against the share they are a share OF.
    even === null
      ? t("quickLook.infoLegendAbsent", { metric: metricWord(metric, account, t) })
      : t("quickLook.infoLegend", {
          even: formatMetric(formats, metric, even),
          row: t(axisKey(account.rowKind)),
          column: t(axisKey(account.columnKind)),
          factor: formats.number(spanFactor(span)),
        }),
    // A narrowed subject is coloured on the whole one, which is the one thing
    // a reader cannot see from the picture: the cells in front of them are a
    // part and the scale is the table's (the owner's decision of 2026-09-12).
    // Right after what 1× is, because it is what 1× is a share OF.
    ...(account.scale === undefined
      ? []
      : [t("quickLook.infoFilteredScale", { rows: rows.toLocaleLowerCase() })]),
    t("quickLook.colourCaveat"),
  ];
  // A classified axis is a reading the account computed, not a layer the source
  // wrote — so it is stated only where it is true, and the picture keeps its
  // own mark on the heads themselves.
  if (!account.columnsNative) {
    paragraphs.push(t("quickLook.classified", {
      kind: columns,
      leaves: t(leafPluralKey(account.leafKind)),
    }));
  }
  paragraphs.push(t("quickLook.selectionEmpty"));
  return paragraphs;
}
