import { describe, expect, test } from "bun:test";
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import {
  Decimal,
  DurationNanosecond,
  Field,
  Float64,
  Int32,
  Int64,
  List,
  Struct,
  Table,
  TimeMicrosecond,
  TimestampMicrosecond,
  TimestampNanosecond,
  Utf8,
  makeData,
  makeVector,
  tableFromIPC,
  tableToIPC,
  vectorFromArray,
} from "apache-arrow";
import { I18nProvider } from "../src/i18n";
import { ArrowGrid } from "../src/components/table/ArrowGrid";
import { arrowColumnReaders, formatDecimal, formatTimestamp } from "../src/components/table/arrowCells";
import { decodeTabularFrame } from "../src/api/tabularPayload";
import { orderVirtualRows } from "../src/components/table/virtualTableModel";
import { recordedQueryBytes, recordedQueryRun } from "./tabularFixtures";

const markup = (node: ReactNode) => renderToStaticMarkup(<I18nProvider locale="en">{node}</I18nProvider>);
const english = { wholeNumber: (value: number | bigint) => new Intl.NumberFormat("en").format(value) };
const escaped = (text: string) => text.replaceAll("&", "&amp;").replaceAll("<", "&lt;")
  .replaceAll(">", "&gt;").replaceAll('"', "&quot;");

/** Cell texts of the rendered grid body, row by row. */
function renderedRows(html: string): string[][] {
  return html.split(/<div id="[^"]*-row-\d+"[^>]*role="row"[^>]*>/).slice(1)
    .map((row) => [...row.matchAll(/role="gridcell">([\s\S]*?)<\/div>/g)].map(([, cell]) => cell!));
}

function typedTable(): Table {
  const micros = makeVector(makeData({
    type: new TimestampMicrosecond("UTC"), length: 2, nullCount: 0,
    data: BigInt64Array.from([1_735_689_600_123_456n, -1n]),
  }));
  const nanos = makeVector(makeData({
    type: new TimestampNanosecond(), length: 2, nullCount: 0,
    data: BigInt64Array.from([1_735_689_600_000_000_001n, 0n]),
  }));
  const decimal = makeVector(makeData({
    type: new Decimal(2, 10, 128), length: 2, nullCount: 0,
    // Little-endian two's-complement words: 12345 and -5.
    data: Uint32Array.from([12_345, 0, 0, 0, 0xffff_fffb, 0xffff_ffff, 0xffff_ffff, 0xffff_ffff]),
  }));
  const time = makeVector(makeData({
    type: new TimeMicrosecond(), length: 2, nullCount: 0,
    data: BigInt64Array.from([3_723_000_004n, 0n]),
  }));
  const duration = makeVector(makeData({
    type: new DurationNanosecond(), length: 2, nullCount: 0,
    data: BigInt64Array.from([1_500_000_000n, -2n]),
  }));
  return new Table({
    big: vectorFromArray([9_007_199_254_740_993n, -42n], new Int64()),
    ratio: vectorFromArray([0.1, Number.NaN], new Float64()),
    amount: decimal,
    at: micros,
    local: nanos,
    clock: time,
    elapsed: duration,
    label: vectorFromArray(["Manhattan", null], new Utf8()),
    items: vectorFromArray([[1, 2], []], new List(new Field("item", new Int32(), true))),
    pair: vectorFromArray([{ id: 7, name: "x" }, { id: 8, name: null }], new Struct([
      new Field("id", new Int32(), true), new Field("name", new Utf8(), true),
    ])),
  });
}

describe("the shared Arrow grid", () => {
  test("renders a recorded Worker IPC frame with its schema, rows and ARIA grid metadata", () => {
    // The frame the real Worker encoded for the Browser Mock's Run, decoded
    // by the same decoder as a native result.
    const frame = decodeTabularFrame(recordedQueryBytes());
    const table = recordedQueryRun.table;
    expect(table.numRows).toBe(frame.table.numRows);
    expect(table.numRows).toBeGreaterThan(0);
    const html = markup(<ArrowGrid table={table} columns={recordedQueryRun.columns}
      ariaLabel="Run result rows" height={200} />);
    expect(html).toContain('role="grid"');
    expect(html).toContain('aria-label="Run result rows"');
    expect(html).toContain(`aria-colcount="${table.numCols}"`);
    expect(html).toContain(`aria-rowcount="${table.numRows + 1}"`);
    for (const field of table.schema.fields) expect(html).toContain(`<span>${escaped(field.name)}</span>`);
    for (const column of recordedQueryRun.columns) {
      expect(html).toContain(`title="${escaped(column.type)}"`);
      expect(html).toContain(`data-mark="storage.data-type.${column.typeFamily}"`);
    }
    // The grid is keyboard reachable and its first row carries the focus.
    expect(html).toContain('tabindex="0"');
    expect(html).toMatch(/aria-activedescendant="[^"]*-row-0"/);
    // Virtualized: a 200px viewport renders a window, not all 25 rows.
    const rows = renderedRows(html);
    expect(rows.length).toBeGreaterThan(0);
    expect(rows.length).toBeLessThan(table.numRows);
    const readers = arrowColumnReaders(table, english);
    // One line a cell: a value wider than its column ends in an ellipsis,
    // its whole text its tooltip (ADR-0175).
    expect(rows[0]).toEqual(readers.map((reader) => {
      if (reader.isNull(0)) return '<span class="null-value">NULL</span>';
      const text = escaped(reader.text(0, 4_096).text);
      return `<span class="arrow-cell" title="${text}">${text}</span>`;
    }));
    // Engine output renders as delivered: 64-bit integers exactly, zoned
    // microsecond timestamps in ISO form, and nested lists structurally.
    const byName = new Map(readers.map((reader) => [reader.name, reader]));
    expect(byName.get("first_trip")!.text(0, 4_096).text).toMatch(/^\d{2},\d{3},\d{3}$/);
    expect(byName.get("pickup_day")!.text(0, 4_096).text).toMatch(/^2025-01-\d{2}T00:00:00Z$/);
    expect(byName.get("payment_types")!.text(0, 4_096).text).toMatch(/^\[.*\]$/);
  });

  test("renders every type from its Arrow value without rounding", () => {
    const table = typedTable();
    const readers = arrowColumnReaders(table, english);
    const cell = (column: number, row: number) => readers[column]!.text(row, 4_096).text;
    expect(cell(0, 0)).toBe("9,007,199,254,740,993");
    expect(cell(0, 1)).toBe("-42");
    expect(cell(1, 0)).toBe("0.1");
    expect(cell(1, 1)).toBe("NaN");
    expect(cell(2, 0)).toBe("123.45");
    expect(cell(2, 1)).toBe("-0.05");
    expect(cell(3, 0)).toBe("2025-01-01T00:00:00.123456Z");
    expect(cell(3, 1)).toBe("1969-12-31T23:59:59.999999Z");
    expect(cell(4, 0)).toBe("2025-01-01T00:00:00.000000001");
    expect(cell(4, 1)).toBe("1970-01-01T00:00:00");
    expect(cell(5, 0)).toBe("01:02:03.000004");
    expect(cell(6, 0)).toBe("PT1.500S");
    expect(cell(6, 1)).toBe("-PT0.000000002S");
    expect(cell(7, 0)).toBe("Manhattan");
    expect(readers[7]!.isNull(1)).toBe(true);
    expect(cell(8, 0)).toBe("[1, 2]");
    expect(cell(8, 1)).toBe("[]");
    expect(cell(9, 0)).toBe("{id: 7, name: x}");
    expect(cell(9, 1)).toBe("{id: 8, name: null}");
    expect(readers.map((reader) => reader.numeric)).toEqual([
      true, true, true, false, false, false, false, false, false, false,
    ]);
    // Sorting reads exact temporal buffers rather than rounded milliseconds.
    expect(readers[3]!.sortValue(1)).toBeLessThan(readers[3]!.sortValue(0) as number);
    expect(formatDecimal(-5n, 0)).toBe("-5");
    expect(formatDecimal(5n, -2)).toBe("500");
    expect(formatTimestamp(0n, 0, false)).toBe("1970-01-01T00:00:00");
  });

  test("keeps negative zero and nonfinite float text after IPC decoding", () => {
    const source = new Table({ value: vectorFromArray([-0, 0, NaN, Infinity, -Infinity], new Float64()) });
    const table = tableFromIPC(tableToIPC(source, "stream"));
    expect(Object.is(table.getChildAt(0)!.get(0), -0)).toBe(true);
    const reader = arrowColumnReaders(table, english)[0]!;
    expect([0, 1, 2, 3, 4].map((row) => reader.text(row, 4096).text))
      .toEqual(["-0", "0", "NaN", "inf", "-inf"]);
    expect(markup(<ArrowGrid table={table} ariaLabel="Float values" height={200} />))
      .toContain('title="-0">-0</span>');
  });

  test("sorts decoded adjacent large signed integers exactly within the current window", () => {
    const values = [
      9_007_199_254_740_993n, 9_007_199_254_740_992n, 9_007_199_254_740_994n,
      -9_223_372_036_854_775_808n, 9_223_372_036_854_775_807n,
      -9_007_199_254_740_992n, -9_007_199_254_740_993n, null, 9_007_199_254_740_993n,
    ];
    const table = tableFromIPC(tableToIPC(new Table({ value: vectorFromArray(values, new Int64()) }), "stream"));
    const reader = arrowColumnReaders(table, english)[0]!;
    expect(reader.sortValue(0)).toBe(9_007_199_254_740_993n);
    expect(reader.text(0, 4096).text).toBe("9,007,199,254,740,993");
    const rows = values.map((_, index) => index);
    const ordered = (direction: "ascending" | "descending") => orderVirtualRows({
      rows, rowKey: (row) => row, sortValue: (row) => reader.sortValue(row), direction,
    }).map(({ row }) => row);
    expect(ordered("ascending")).toEqual([3, 6, 5, 1, 0, 8, 2, 4, 7]);
    expect(ordered("descending")).toEqual([4, 2, 0, 8, 1, 5, 6, 3, 7]);
  });

  test("survives an IPC round trip and bounds a long cell at its character limit", () => {
    const long = "x".repeat(50);
    const source = new Table({ note: vectorFromArray([long, null], new Utf8()) });
    // Arrow's own stream writer, as the Worker's StreamWriter encodes a Run.
    const table = tableFromIPC(tableToIPC(source, "stream"));
    const html = markup(<ArrowGrid table={table} ariaLabel="Preview rows" cellCharacterLimit={8} />);
    expect(html).toContain(`${"x".repeat(8)}…`);
    expect(html).not.toContain("x".repeat(9));
    expect(html).toContain('title="Shown to its first 8 characters"');
    expect(html).toContain('<span class="null-value">NULL</span>');
    const empty = markup(<ArrowGrid table={source.slice(0, 0)} ariaLabel="No rows" emptyLabel="Nothing retained" />);
    expect(empty).toContain("Nothing retained");
  });
});
