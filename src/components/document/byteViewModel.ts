import { DOCUMENT_BOUNDS, byteWindowCount, hexBytes } from "../../formats/frontend/documentModel";
import type { DocumentByteField, DocumentByteSegment, DocumentByteView } from "../../types";

/**
 * The pure rules of a `bytes` block's views (ADR-0178): how many bytes a row
 * holds at a width, which rows and windows a scroll position shows, which
 * windows a view holds and which it may let go, where a key moves the
 * reader's place, which byte a sweep reaches and how fast it scrolls, what an
 * offset the reader types means, which ranges and decoded fields a selection
 * is in, and what the selected bytes read as. The view's offsets are its
 * own; a file offset is the view's first byte's plus the view offset, and
 * only a view the source stores in order states one.
 */

/** How a byte is drawn: two hexadecimal digits, or eight bits. */
export type ByteDisplay = "hex" | "binary";

/**
 * The bytes a row may hold, widest first: each divides a window, so every
 * window is whole rows whichever a width allows.
 */
export const BYTES_PER_ROW_CHOICES: Readonly<Record<ByteDisplay, readonly number[]>> = {
  hex: [16, 8, 4],
  binary: [8, 4],
};

/**
 * A row's widths in character cells of the grid's monospace face. The room
 * before the offsets, which puts them on the page's text edge, is in pixels
 * and not counted here.
 */
export const BYTE_ROW_CELLS = {
  /** One offset column's room after its digits. */
  offsetPadding: 1,
  /** One section's inline padding, either side. */
  sectionPadding: 1,
  /** A byte drawn as hexadecimal, its tint running on to the next byte's. */
  hex: 2.9,
  /** A byte drawn as bits, its tint running on to the next byte's. */
  binary: 9.4,
  /** The space between groups: eight bytes of hexadecimal, four of bits. */
  group: 1,
  /** One printable ASCII character. */
  ascii: 1.15,
} as const;

/** How many bytes of one display a group gathers. */
export function bytesPerGroup(display: ByteDisplay): number {
  return display === "hex" ? 8 : 4;
}

/** How many character cells one row of `perRow` bytes takes. */
export function byteRowCells(display: ByteDisplay, perRow: number, offsetDigits: number): number {
  const cells = BYTE_ROW_CELLS;
  const groups = Math.ceil(perRow / bytesPerGroup(display));
  return offsetDigits + cells.offsetPadding
    + 2 * cells.sectionPadding + perRow * cells[display] + (groups - 1) * cells.group
    + 2 * cells.sectionPadding + perRow * cells.ascii;
}

/**
 * The most bytes a row of one display holds within `cells` character cells,
 * never fewer than its narrowest choice; the widest when the width is not
 * known yet.
 */
export function fitBytesPerRow(display: ByteDisplay, cells: number, offsetDigits: number): number {
  const choices = BYTES_PER_ROW_CHOICES[display];
  if (!(cells > 0)) return choices[0]!;
  return choices.find((perRow) => byteRowCells(display, perRow, offsetDigits) <= cells) ?? choices.at(-1)!;
}

/** Windows one block holds at once, over all its views: 512 KiB. */
export const MAX_HELD_WINDOWS = 32;

export function byteRowCount(length: number, perRow: number): number {
  return Math.ceil(length / perRow);
}

/** The window that holds one byte of a view. */
export function windowOfByte(offset: number): number {
  return Math.floor(offset / DOCUMENT_BOUNDS.byteWindowBytes);
}

/** The windows rows `first`..`last` of a view show, in order. */
export function windowsOfRows(first: number, last: number, length: number, perRow: number): number[] {
  if (length === 0 || last < first) return [];
  const from = windowOfByte(first * perRow);
  const to = Math.min(byteWindowCount(length) - 1, windowOfByte(Math.min(length - 1, last * perRow + perRow - 1)));
  const windows: number[] = [];
  for (let window = from; window <= to; window += 1) windows.push(window);
  return windows;
}

/**
 * The windows one block holds: each view's by its ordinal, the most
 * recently read last. A view's first window, which its page carried, is
 * held like any other.
 */
export interface HeldWindows {
  readonly windows: ReadonlyMap<string, Uint8Array>;
}

function key(view: number, window: number): string {
  return `${view}:${window}`;
}

/** The windows the page delivered with the block: each view's first. */
export function heldFirstWindows(views: readonly DocumentByteView[]): HeldWindows {
  const windows = new Map<string, Uint8Array>();
  views.forEach((view, index) => {
    if (view.firstWindow !== undefined && view.length > 0) windows.set(key(index, 0), hexBytes(view.firstWindow));
  });
  return { windows };
}

export function heldWindow(held: HeldWindows, view: number, window: number): Uint8Array | undefined {
  return held.windows.get(key(view, window));
}

/**
 * Hold one more window, letting go of the least recently used windows the
 * reader is not looking at once the block holds more than its bound.
 */
export function holdWindow(
  held: HeldWindows,
  view: number,
  window: number,
  bytes: Uint8Array,
  inView: ReadonlySet<string> = new Set(),
): HeldWindows {
  const windows = new Map(held.windows);
  windows.delete(key(view, window));
  windows.set(key(view, window), bytes);
  for (const candidate of windows.keys()) {
    if (windows.size <= MAX_HELD_WINDOWS) break;
    if (candidate !== key(view, window) && !inView.has(candidate)) windows.delete(candidate);
  }
  return { windows };
}

/** The keys of the windows a view shows, for `holdWindow`. */
export function windowKeys(view: number, windows: readonly number[]): ReadonlySet<string> {
  return new Set(windows.map((window) => key(view, window)));
}

/** How many of a view's bytes the block holds now. */
export function heldBytes(held: HeldWindows, view: number): number {
  let total = 0;
  for (const [candidate, bytes] of held.windows) {
    if (candidate.startsWith(`${view}:`)) total += bytes.length;
  }
  return total;
}

/** One byte of a view, or `undefined` while its window is not held. */
export function byteAt(held: HeldWindows, view: number, offset: number): number | undefined {
  const window = windowOfByte(offset);
  return heldWindow(held, view, window)?.[offset - window * DOCUMENT_BOUNDS.byteWindowBytes];
}

/** The named range one byte of a view is in, if any; ranges are in order. */
export function rangeAt(ranges: readonly DocumentByteSegment[], offset: number): DocumentByteSegment | undefined {
  let low = 0;
  let high = ranges.length - 1;
  while (low <= high) {
    const middle = (low + high) >> 1;
    const range = ranges[middle]!;
    if (offset < range.offset) high = middle - 1;
    else if (offset >= range.offset + range.length) low = middle + 1;
    else return range;
  }
  return undefined;
}

/**
 * The bytes the reader selected in one view: the byte the selection was
 * started from and the byte the reader is at now, which keys move and the
 * grid keeps in sight. One byte is a selection whose two are the same.
 */
export interface ByteSelection {
  readonly anchor: number;
  readonly focus: number;
}

/** The first and the last byte a selection holds. */
export function selectionExtent(selection: ByteSelection): { readonly start: number; readonly end: number } {
  return selection.anchor <= selection.focus
    ? { start: selection.anchor, end: selection.focus }
    : { start: selection.focus, end: selection.anchor };
}

/** A selection kept inside a view `length` bytes long. */
export function clampSelection(selection: ByteSelection, length: number): ByteSelection {
  const last = Math.max(0, length - 1);
  return { anchor: Math.min(selection.anchor, last), focus: Math.min(selection.focus, last) };
}

/** The named ranges a stretch of a view's bytes reaches, in order. */
export function rangesIn(ranges: readonly DocumentByteSegment[], start: number, end: number): DocumentByteSegment[] {
  return ranges.filter((range) => range.offset <= end && range.offset + range.length > start);
}

/**
 * How far a pressed pointer travels, in pixels, before it sweeps bytes: the
 * tremor of a click, on a trackpad above all, leaves it on the byte pressed.
 */
export const SWEEP_THRESHOLD = 5;

/** One cell's extent across its row, in the client's pixels. */
export interface CellExtent {
  readonly left: number;
  readonly right: number;
}

/**
 * The cell of a row nearest a pointer across it: the one it is over, the
 * nearer of two it is between, the first before them all and the last after
 * them. `cells` are in order.
 */
export function nearestCell(x: number, cells: readonly CellExtent[]): number {
  let nearest = 0;
  let distance = Infinity;
  cells.forEach((cell, index) => {
    const away = x < cell.left ? cell.left - x : x > cell.right ? x - cell.right : 0;
    if (away < distance) {
      nearest = index;
      distance = away;
    }
  });
  return nearest;
}

/** How fast a sweep held past the grid's top or bottom scrolls it, in rows a second. */
export const SWEEP_SCROLL = {
  /** Just past the edge. */
  slowest: 6,
  /** More for each pixel farther past it. */
  perPixel: 0.6,
  /** Fast enough to cross a window, slow enough to stop on a row. */
  fastest: 90,
} as const;

/**
 * Rows a second a sweep scrolls the grid by, `beyond` pixels past its top or
 * bottom: none inside them, a crawl just past, faster the farther past.
 */
export function sweepScrollRate(beyond: number): number {
  if (!(beyond > 0)) return 0;
  return Math.min(SWEEP_SCROLL.fastest, SWEEP_SCROLL.slowest + beyond * SWEEP_SCROLL.perPixel);
}

/** The decoded field one byte of a view is in, by its index; fields are in order. */
export function fieldIndexAt(fields: readonly DocumentByteField[], offset: number): number | null {
  let low = 0;
  let high = fields.length - 1;
  while (low <= high) {
    const middle = (low + high) >> 1;
    const field = fields[middle]!;
    if (offset < field.offset) high = middle - 1;
    else if (offset >= field.offset + field.length) low = middle + 1;
    else return middle;
  }
  return null;
}

/** The decoded field that holds every byte of a stretch, by its index. */
export function fieldIndexHolding(fields: readonly DocumentByteField[], start: number, end: number): number | null {
  const index = fieldIndexAt(fields, start);
  return index !== null && end < fields[index]!.offset + fields[index]!.length ? index : null;
}

/** Whether a stretch of a view's bytes reaches any decoded field. */
export function reachesFields(fields: readonly DocumentByteField[], start: number, end: number): boolean {
  return fields.some((field) => field.offset <= end && field.offset + field.length > start);
}

/**
 * A field and the fields it sits in, outermost first: each the last field
 * before it one level up, as a decoder lists a structure's fields after it.
 */
export function fieldPath(fields: readonly DocumentByteField[], index: number): DocumentByteField[] {
  const field = fields[index];
  if (field === undefined) return [];
  const path = [field];
  let depth = field.depth;
  for (let candidate = index - 1; candidate >= 0 && depth > 1; candidate -= 1) {
    const before = fields[candidate]!;
    if (before.depth === depth - 1) {
      path.unshift(before);
      depth -= 1;
    }
  }
  return path;
}

/**
 * Where a key moves the reader's place in a view `rows` rows tall on screen,
 * `perRow` bytes a row: a byte, a row, a screen, a row's ends, or the view's
 * ends with the platform's modifier. `null` for any other key.
 */
export function nextByte(
  key: string,
  current: number,
  length: number,
  screenRows: number,
  toEnd: boolean,
  perRow: number,
): number | null {
  if (length === 0) return null;
  const last = length - 1;
  const rowStart = current - (current % perRow);
  switch (key) {
    case "ArrowLeft": return Math.max(0, current - 1);
    case "ArrowRight": return Math.min(last, current + 1);
    case "ArrowUp": return current >= perRow ? current - perRow : current;
    case "ArrowDown": return current + perRow <= last ? current + perRow : current;
    case "PageUp": return Math.max(current % perRow, current - screenRows * perRow);
    case "PageDown": {
      const target = current + screenRows * perRow;
      if (target <= last) return target;
      // The last row, in the same column where it reaches that far.
      const lastRowStart = last - (last % perRow);
      return Math.min(last, lastRowStart + (current % perRow));
    }
    case "Home": return toEnd ? 0 : rowStart;
    case "End": return toEnd ? last : Math.min(last, rowStart + perRow - 1);
    default: return null;
  }
}

/** Why an offset the reader typed names no byte of the view. */
export type OffsetRefusal = "notANumber" | "outside";

/**
 * The byte of a view an offset the reader typed names: decimal digits, or
 * hexadecimal after `0x`; counted as the view's own offsets or, with
 * `inFile`, as file offsets of a view the source stores in order.
 */
export function parseOffset(
  input: string,
  view: DocumentByteView,
  inFile: boolean,
): { readonly byte: number } | { readonly refusal: OffsetRefusal } {
  const text = input.trim().replaceAll("_", "").replaceAll(",", "");
  const hex = /^0x[0-9a-f]+$/i.test(text);
  if (!hex && !/^[0-9]+$/.test(text)) return { refusal: "notANumber" };
  const value = hex ? Number.parseInt(text.slice(2), 16) : Number.parseInt(text, 10);
  if (!Number.isSafeInteger(value)) return { refusal: "outside" };
  const byte = inFile ? value - (view.fileOffset ?? 0) : value;
  return byte >= 0 && byte < view.length ? { byte } : { refusal: "outside" };
}

/** Uppercase hexadecimal digits of an offset, at least `digits` wide. */
export function hexOffset(value: number, digits: number): string {
  return value.toString(16).toUpperCase().padStart(digits, "0");
}

/** How many hexadecimal digits every offset up to `last` needs: at least four. */
export function offsetDigits(last: number): number {
  return Math.max(4, Math.max(0, last).toString(16).length);
}

export function byteHex(value: number): string {
  return value.toString(16).padStart(2, "0").toUpperCase();
}

/** A byte's eight bits, most significant first. */
export function byteBits(value: number): string {
  return value.toString(2).padStart(8, "0");
}

export function printableAscii(byte: number): string {
  return byte >= 0x20 && byte <= 0x7e ? String.fromCharCode(byte) : ".";
}

/**
 * The rows a scroll position shows. A view whose rows would make the
 * scrolled body taller than browsers draw is scrolled on a scale instead:
 * the body is `MAX_SCROLL_HEIGHT` tall and each scroll position stands for
 * the share of rows it is of the whole, so every row stays reachable.
 */
export const MAX_SCROLL_HEIGHT = 4_000_000;

export interface ByteScroll {
  /** The height of the scrolled body below the head. */
  readonly bodyHeight: number;
  /** Whether a scroll position stands for a share of the rows. */
  readonly scaled: boolean;
  /** The first row a scroll position shows. */
  firstRow(scrollTop: number): number;
  /** The scroll position that shows `row` first. */
  scrollTopOf(row: number): number;
}

export function byteScroll(rowCount: number, screenRows: number, rowHeight: number): ByteScroll {
  const natural = rowCount * rowHeight;
  const maxFirst = Math.max(0, rowCount - screenRows);
  if (natural <= MAX_SCROLL_HEIGHT) {
    return {
      bodyHeight: natural,
      scaled: false,
      firstRow: (scrollTop) => Math.min(maxFirst, Math.max(0, Math.floor(scrollTop / rowHeight))),
      scrollTopOf: (row) => Math.min(maxFirst, Math.max(0, row)) * rowHeight,
    };
  }
  const travel = MAX_SCROLL_HEIGHT - screenRows * rowHeight;
  return {
    bodyHeight: MAX_SCROLL_HEIGHT,
    scaled: true,
    firstRow: (scrollTop) => Math.min(maxFirst, Math.max(0, Math.round((scrollTop / travel) * maxFirst))),
    scrollTopOf: (row) => Math.round((Math.min(maxFirst, Math.max(0, row)) / maxFirst) * travel),
  };
}

/** The numbers the selected bytes are read as, as the reader's own readings. */
export type ByteReadingKind =
  | "int8" | "uint8" | "int16" | "uint16" | "float16" | "int32" | "uint32" | "float32"
  | "int64" | "uint64" | "float64" | "uleb128" | "zigzag";

export type ByteReading =
  /** An integer, exact at any width. */
  | { readonly kind: ByteReadingKind; readonly integer: bigint }
  | { readonly kind: ByteReadingKind; readonly float: number }
  /** A number the selection's length holds, of bytes not all read yet. */
  | { readonly kind: ByteReadingKind; readonly unread: true };

/** The most bytes a ULEB128 varint of 64 bits takes. */
export const MAX_VARINT_BYTES = 10;

/**
 * The most bytes of a selection the page states to the Selected bytes Tool,
 * from its first: enough for every number, its hexadecimal and a short text.
 */
export const MAX_SELECTION_BYTES = 64;

type Fixed = readonly [ByteReadingKind, (view: DataView) => bigint | number];

/** The numbers each length holds, little-endian: integers signed and unsigned, then the float. */
const FIXED_READINGS: Readonly<Record<number, readonly Fixed[]>> = {
  1: [["int8", (view) => BigInt(view.getInt8(0))], ["uint8", (view) => BigInt(view.getUint8(0))]],
  2: [
    ["int16", (view) => BigInt(view.getInt16(0, true))],
    ["uint16", (view) => BigInt(view.getUint16(0, true))],
    ["float16", (view) => float16(view.getUint16(0, true))],
  ],
  4: [
    ["int32", (view) => BigInt(view.getInt32(0, true))],
    ["uint32", (view) => BigInt(view.getUint32(0, true))],
    ["float32", (view) => view.getFloat32(0, true)],
  ],
  8: [
    ["int64", (view) => view.getBigInt64(0, true)],
    ["uint64", (view) => view.getBigUint64(0, true)],
    ["float64", (view) => view.getFloat64(0, true)],
  ],
};

/** An IEEE 754 half-precision float from its sixteen bits. */
function float16(bits: number): number {
  const sign = bits & 0x8000 ? -1 : 1;
  const exponent = (bits >> 10) & 0x1f;
  const fraction = bits & 0x3ff;
  if (exponent === 0) return sign * 2 ** -14 * (fraction / 1024);
  if (exponent === 0x1f) return fraction === 0 ? sign * Infinity : Number.NaN;
  return sign * 2 ** (exponent - 15) * (1 + fraction / 1024);
}

/**
 * The selected bytes read as each number exactly their length holds,
 * little-endian: one byte as int8 and uint8, two as int16, uint16 and
 * float16, four as int32, uint32 and float32, eight as int64, uint64 and
 * float64. Bytes that are exactly one unsigned LEB128 varint — every byte
 * but the last with its high bit set — also read as that varint and its
 * zigzag decoding. A length no number has reads as none; a number of bytes
 * not all read yet says so, and never assumes a byte.
 */
export function readSelectionAs(bytes: readonly (number | null)[]): ByteReading[] {
  const complete = bytes.every((byte) => byte !== null);
  const fixed = FIXED_READINGS[bytes.length] ?? [];
  const view = complete ? new DataView(Uint8Array.from(bytes as readonly number[]).buffer) : null;
  const readings: ByteReading[] = fixed.map(([kind, read]) => {
    if (view === null) return { kind, unread: true };
    const value = read(view);
    return typeof value === "bigint" ? { kind, integer: value } : { kind, float: value };
  });
  // A varint is known only once every byte is read: its high bits say where it ends.
  const read = bytes as readonly number[];
  const varint = complete && read.length > 0 && read.length <= MAX_VARINT_BYTES
    && read.every((byte, index) => ((byte & 0x80) !== 0) === (index < read.length - 1));
  if (!varint) return readings;
  let value = 0n;
  for (let index = read.length - 1; index >= 0; index -= 1) value = (value << 7n) | BigInt(read[index]! & 0x7f);
  // Ten bytes hold seventy bits; a 64-bit varint keeps the low sixty-four.
  value = BigInt.asUintN(64, value);
  const zigzag = BigInt.asIntN(64, (value >> 1n) ^ -(value & 1n));
  readings.push({ kind: "uleb128", integer: value }, { kind: "zigzag", integer: zigzag });
  return readings;
}
