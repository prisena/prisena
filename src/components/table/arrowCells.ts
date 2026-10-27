import { DateUnit, TimeUnit, Type } from "apache-arrow";
import type { DataType, Field, Table } from "apache-arrow";
import type { VirtualSortValue } from "./virtualTableModel";

/**
 * Readers that turn one Arrow column into grid cells.
 *
 * Values are rendered as their canonical text, never re-rounded: integers
 * (including 64-bit ones) go through the locale's exact integer formatter,
 * floats keep their shortest round-trip form, decimals apply their scale to
 * the exact unscaled integer, and temporal values are read from the raw
 * column buffers so microsecond and nanosecond precision survive. Nested
 * values render structurally (`{field: value}`, `[a, b]`) from their child
 * types.
 *
 * A Table may come from another realm (an Editor Window renders its owner's
 * Run), so nothing here uses `instanceof` on Arrow objects: types are read by
 * `typeId`, buffers through `ArrayBuffer.isView`.
 */

/** The locale formatter integers are rendered through. */
export interface ArrowValueFormat {
  wholeNumber(value: number | bigint): string;
}

export interface ArrowCellText {
  readonly text: string;
  /** The rendering stopped at the character bound. */
  readonly truncated: boolean;
}

export interface ArrowColumnReader {
  readonly name: string;
  readonly type: DataType;
  /** End-aligned measured values: integers, floats and decimals. */
  readonly numeric: boolean;
  isNull(row: number): boolean;
  /** The cell's text, bounded to `limit` characters; call only for a non-null cell. */
  text(row: number, limit: number): ArrowCellText;
  sortValue(row: number): VirtualSortValue;
}

interface DataChunk {
  readonly length: number;
  readonly offset: number;
  readonly stride: number;
  readonly values: ArrayLike<number | bigint> & ArrayBufferView;
}

interface VectorLike {
  readonly length: number;
  readonly data: readonly DataChunk[];
  get(index: number): unknown;
  isValid(index: number): boolean;
}

/** A bounded text accumulator; stops accepting once its limit is reached. */
class TextSink {
  private readonly parts: string[] = [];
  private used = 0;
  truncated = false;

  constructor(private readonly limit: number) {}

  get full(): boolean {
    return this.truncated;
  }

  push(value: string): boolean {
    if (this.truncated) return false;
    const room = this.limit - this.used;
    if (value.length <= room) {
      this.parts.push(value);
      this.used += value.length;
      return true;
    }
    let cut = Math.max(0, room);
    const code = value.charCodeAt(cut - 1);
    if (cut > 0 && code >= 0xd800 && code <= 0xdbff) cut -= 1;
    this.parts.push(value.slice(0, cut));
    this.used = this.limit;
    this.truncated = true;
    return false;
  }

  finish(): ArrowCellText {
    return { text: this.parts.join(""), truncated: this.truncated };
  }
}

const HEX = Array.from({ length: 256 }, (_, byte) => byte.toString(16).padStart(2, "0"));

function isWordArray(value: unknown): value is ArrayLike<number> {
  return ArrayBuffer.isView(value)
    && (value as unknown as { BYTES_PER_ELEMENT?: number }).BYTES_PER_ELEMENT === 4;
}

function isByteArray(value: unknown): value is Uint8Array {
  return ArrayBuffer.isView(value)
    && (value as unknown as { BYTES_PER_ELEMENT?: number }).BYTES_PER_ELEMENT === 1;
}

/** Little-endian 32-bit words of a two's-complement decimal as a BigInt. */
function wordsToBigInt(words: ArrayLike<number>, start: number, count: number): bigint {
  let value = 0n;
  for (let index = count - 1; index >= 0; index -= 1) {
    value = (value << 32n) | BigInt((words[start + index] ?? 0) >>> 0);
  }
  const bits = BigInt(count * 32);
  return value >= 1n << (bits - 1n) ? value - (1n << bits) : value;
}

/** An exact decimal string of `unscaled × 10^-scale`. */
export function formatDecimal(unscaled: bigint, scale: number): string {
  const negative = unscaled < 0n;
  const digits = (negative ? -unscaled : unscaled).toString();
  if (scale <= 0) return `${negative ? "-" : ""}${digits}${"0".repeat(-scale)}`;
  const padded = digits.padStart(scale + 1, "0");
  const whole = padded.slice(0, padded.length - scale);
  return `${negative ? "-" : ""}${whole}.${padded.slice(padded.length - scale)}`;
}

function formatFloat(value: number): string {
  if (Number.isNaN(value)) return "NaN";
  if (value === Infinity) return "inf";
  if (value === -Infinity) return "-inf";
  if (Object.is(value, -0)) return "-0";
  return String(value);
}

const UNIT_NANOS: Record<number, bigint> = {
  [TimeUnit.SECOND]: 1_000_000_000n,
  [TimeUnit.MILLISECOND]: 1_000_000n,
  [TimeUnit.MICROSECOND]: 1_000n,
  [TimeUnit.NANOSECOND]: 1n,
};

function fraction(nanos: bigint): string {
  if (nanos === 0n) return "";
  const text = nanos.toString().padStart(9, "0");
  if (nanos % 1_000_000n === 0n) return `.${text.slice(0, 3)}`;
  if (nanos % 1_000n === 0n) return `.${text.slice(0, 6)}`;
  return `.${text}`;
}

function pad(value: number, width = 2): string {
  return String(value).padStart(width, "0");
}

function civilDate(days: number): string {
  const date = new Date(days * 86_400_000);
  const year = date.getUTCFullYear();
  const yearText = year < 0 ? `-${pad(-year, 4)}` : pad(year, 4);
  return `${yearText}-${pad(date.getUTCMonth() + 1)}-${pad(date.getUTCDate())}`;
}

/** ISO-8601 of an epoch offset in `unit`; `Z` marks a zone-aware instant. */
export function formatTimestamp(raw: bigint, unit: number, zoned: boolean): string {
  const nanos = raw * (UNIT_NANOS[unit] ?? 1n);
  const day = 86_400n * 1_000_000_000n;
  let days = nanos / day;
  let within = nanos % day;
  if (within < 0n) {
    within += day;
    days -= 1n;
  }
  const seconds = Number(within / 1_000_000_000n);
  const clock = `${pad(Math.floor(seconds / 3600))}:${pad(Math.floor(seconds / 60) % 60)}:${pad(seconds % 60)}`;
  return `${civilDate(Number(days))}T${clock}${fraction(within % 1_000_000_000n)}${zoned ? "Z" : ""}`;
}

export function formatTime(raw: bigint, unit: number): string {
  const nanos = raw * (UNIT_NANOS[unit] ?? 1n);
  const seconds = Number(nanos / 1_000_000_000n);
  return `${pad(Math.floor(seconds / 3600))}:${pad(Math.floor(seconds / 60) % 60)}:${pad(seconds % 60)}${fraction(nanos % 1_000_000_000n)}`;
}

function formatDuration(raw: bigint, unit: number): string {
  const nanos = raw * (UNIT_NANOS[unit] ?? 1n);
  const negative = nanos < 0n;
  const magnitude = negative ? -nanos : nanos;
  return `${negative ? "-" : ""}PT${magnitude / 1_000_000_000n}${fraction(magnitude % 1_000_000_000n)}S`;
}

function toBigInt(value: unknown): bigint | null {
  if (typeof value === "bigint") return value;
  if (typeof value === "number" && Number.isFinite(value)) return BigInt(Math.trunc(value));
  return null;
}

/** Write one value of `type` into `sink`. Nested values recurse by child type. */
function writeValue(value: unknown, type: DataType, format: ArrowValueFormat, sink: TextSink): void {
  if (value === null || value === undefined) {
    sink.push("null");
    return;
  }
  switch (type.typeId) {
    case Type.Bool:
      sink.push(value ? "true" : "false");
      return;
    case Type.Int:
      sink.push(typeof value === "bigint" || typeof value === "number"
        ? format.wholeNumber(value) : String(value));
      return;
    case Type.Float:
      sink.push(typeof value === "number" ? formatFloat(value) : String(value));
      return;
    case Type.Decimal: {
      const scale = (type as unknown as { scale: number }).scale;
      const bitWidth = (type as unknown as { bitWidth?: number }).bitWidth ?? 128;
      if (isWordArray(value)) sink.push(formatDecimal(wordsToBigInt(value, 0, bitWidth / 32), scale));
      else if (typeof value === "bigint" || typeof value === "number") {
        sink.push(formatDecimal(BigInt(value), scale));
      } else {
        const text = String(value);
        sink.push(/^-?\d+$/.test(text) ? formatDecimal(BigInt(text), scale) : text);
      }
      return;
    }
    case Type.Utf8:
    case Type.LargeUtf8:
    case Type.Utf8View:
      sink.push(String(value));
      return;
    case Type.Binary:
    case Type.LargeBinary:
    case Type.BinaryView:
    case Type.FixedSizeBinary:
      if (isByteArray(value)) {
        for (const byte of value) if (!sink.push(HEX[byte]!)) return;
      } else sink.push(String(value));
      return;
    case Type.Date: {
      const unit = (type as unknown as { unit: number }).unit;
      const millis = typeof value === "number" ? value
        : typeof (value as { getTime?: unknown }).getTime === "function"
          ? (value as { getTime(): number }).getTime() : Number(value);
      if (unit === DateUnit.DAY || millis % 86_400_000 === 0) {
        sink.push(civilDate(Math.floor(millis / 86_400_000)));
      } else {
        sink.push(formatTimestamp(BigInt(Math.trunc(millis)), TimeUnit.MILLISECOND, false));
      }
      return;
    }
    case Type.Timestamp: {
      // A nested timestamp arrives as epoch milliseconds from `get`.
      const raw = toBigInt(value);
      const zoned = Boolean((type as unknown as { timezone?: string | null }).timezone);
      sink.push(raw === null ? String(value) : formatTimestamp(raw, TimeUnit.MILLISECOND, zoned));
      return;
    }
    case Type.Time: {
      const raw = toBigInt(value);
      sink.push(raw === null ? String(value) : formatTime(raw, TimeUnit.MILLISECOND));
      return;
    }
    case Type.Duration: {
      const raw = toBigInt(value);
      const unit = (type as unknown as { unit: number }).unit;
      sink.push(raw === null ? String(value) : formatDuration(raw, unit));
      return;
    }
    case Type.List:
    case Type.LargeList:
    case Type.FixedSizeList: {
      const child = type.children?.[0]?.type;
      const items = value as { length: number; get(index: number): unknown };
      if (!child || typeof items.get !== "function") {
        sink.push(String(value));
        return;
      }
      sink.push("[");
      for (let index = 0; index < items.length && !sink.full; index += 1) {
        if (index > 0) sink.push(", ");
        writeValue(items.get(index), child, format, sink);
      }
      sink.push("]");
      return;
    }
    case Type.Struct: {
      const fields = (type.children ?? []) as readonly Field[];
      const row = value as Record<string, unknown>;
      sink.push("{");
      fields.forEach((field, index) => {
        if (sink.full) return;
        if (index > 0) sink.push(", ");
        sink.push(`${field.name}: `);
        writeValue(row[field.name], field.type, format, sink);
      });
      sink.push("}");
      return;
    }
    case Type.Map: {
      const entry = type.children?.[0]?.type;
      const [keyField, valueField] = (entry?.children ?? []) as readonly Field[];
      const entries = value as Iterable<[unknown, unknown]>;
      if (!keyField || !valueField || typeof entries[Symbol.iterator] !== "function") {
        sink.push(String(value));
        return;
      }
      sink.push("{");
      let first = true;
      for (const [key, item] of entries) {
        if (sink.full) break;
        if (!first) sink.push(", ");
        first = false;
        writeValue(key, keyField.type, format, sink);
        sink.push(": ");
        writeValue(item, valueField.type, format, sink);
      }
      sink.push("}");
      return;
    }
    case Type.Dictionary: {
      const dictionary = (type as unknown as { dictionary?: DataType }).dictionary;
      if (dictionary) writeValue(value, dictionary, format, sink);
      else sink.push(String(value));
      return;
    }
    default:
      if (typeof value === "bigint" || typeof value === "number") sink.push(String(value));
      else {
        try {
          sink.push(JSON.stringify(value, (_key, item: unknown) => (
            typeof item === "bigint" ? item.toString() : item
          )) ?? String(value));
        } catch {
          sink.push(String(value));
        }
      }
  }
}

/** Locate `row` in a chunked column: the chunk and the row inside it. */
function chunkLocator(vector: VectorLike): (row: number) => [DataChunk, number] | null {
  const starts: number[] = [];
  let total = 0;
  for (const chunk of vector.data) {
    starts.push(total);
    total += chunk.length;
  }
  return (row) => {
    let low = 0;
    let high = starts.length - 1;
    while (low <= high) {
      const middle = (low + high) >> 1;
      const start = starts[middle]!;
      const chunk = vector.data[middle]!;
      if (row < start) high = middle - 1;
      else if (row >= start + chunk.length) low = middle + 1;
      else return [chunk, row - start];
    }
    return null;
  };
}

/** The exact stored 64/32-bit integer of a temporal cell, from its buffer. */
function rawTemporal(locate: (row: number) => [DataChunk, number] | null, row: number): bigint | null {
  const located = locate(row);
  if (!located) return null;
  const [chunk, index] = located;
  const values = chunk.values;
  const stride = chunk.stride || 1;
  const position = (chunk.offset + index) * stride;
  const bytes = (values as unknown as { BYTES_PER_ELEMENT?: number }).BYTES_PER_ELEMENT;
  if (bytes === 8) return toBigInt(values[position]);
  if (bytes === 4 && stride === 2) {
    const low = BigInt((values[position] as number) >>> 0);
    const high = BigInt(values[position + 1] as number);
    return (high << 32n) | low;
  }
  return toBigInt(values[position]);
}

function numericType(type: DataType): boolean {
  return type.typeId === Type.Int || type.typeId === Type.Float || type.typeId === Type.Decimal;
}

function sortable(value: unknown, type: DataType, text: () => string): VirtualSortValue {
  if (value === null || value === undefined) return null;
  switch (type.typeId) {
    case Type.Bool:
      return Boolean(value);
    case Type.Int:
    case Type.Float:
      return typeof value === "bigint" || typeof value === "number" ? value : String(value);
    case Type.Decimal: {
      const exact = text();
      const approximate = Number(exact);
      return Number.isNaN(approximate) ? exact : approximate;
    }
    case Type.Utf8:
    case Type.LargeUtf8:
    case Type.Utf8View:
      return String(value);
    default:
      return text();
  }
}

const SORT_TEXT_LIMIT = 256;

/** One reader per column of `table`, in schema order. */
export function arrowColumnReaders(table: Table, format: ArrowValueFormat): ArrowColumnReader[] {
  const fields = table.schema.fields as readonly Field[];
  return fields.map((field, columnIndex) => {
    const vector = table.getChildAt(columnIndex) as unknown as VectorLike | null;
    const type = field.type;
    const locate = vector ? chunkLocator(vector) : () => null;
    const temporalUnit = (type as unknown as { unit?: number }).unit ?? TimeUnit.MILLISECOND;
    const zoned = Boolean((type as unknown as { timezone?: string | null }).timezone);
    const isNull = (row: number) => !vector || type.typeId === Type.Null || !vector.isValid(row);
    const text = (row: number, limit: number): ArrowCellText => {
      const sink = new TextSink(Math.max(1, limit));
      if (!vector) return sink.finish();
      if (type.typeId === Type.Timestamp || type.typeId === Type.Time || type.typeId === Type.Duration) {
        const raw = rawTemporal(locate, row);
        if (raw !== null) {
          sink.push(type.typeId === Type.Timestamp ? formatTimestamp(raw, temporalUnit, zoned)
            : type.typeId === Type.Time ? formatTime(raw, temporalUnit)
              : formatDuration(raw, temporalUnit));
          return sink.finish();
        }
      }
      writeValue(vector.get(row), type, format, sink);
      return sink.finish();
    };
    let sortCache: VirtualSortValue[] | null = null;
    const sortValue = (row: number): VirtualSortValue => {
      if (!vector) return null;
      if (sortCache === null) {
        const cache: VirtualSortValue[] = new Array(vector.length);
        for (let index = 0; index < vector.length; index += 1) {
          cache[index] = isNull(index) ? null
            : type.typeId === Type.Timestamp || type.typeId === Type.Time || type.typeId === Type.Duration
              ? Number(rawTemporal(locate, index) ?? 0)
              : sortable(vector.get(index), type, () => text(index, SORT_TEXT_LIMIT).text);
        }
        sortCache = cache;
      }
      return sortCache[row] ?? null;
    };
    return {
      name: field.name,
      type,
      numeric: numericType(type),
      isNull,
      text,
      sortValue,
    };
  });
}
