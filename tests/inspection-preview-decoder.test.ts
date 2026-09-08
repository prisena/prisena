import { describe, expect, test } from "bun:test";
import {
  normalizeFormatPreview,
  normalizePaimonRowsPreview,
  normalizeParquetPreview,
} from "../src/api/decode";
import { mockFormatPreview } from "../src/api/formatBrowserFixtures";

const sharedWire = {
  offset: 0,
  limit: 2,
  columns: [{ name: "id", type: "Int32", typeFamily: "number" }],
  rows: [[1], [2]],
};
const parquetWire = {
  ...sharedWire,
  kind: "rows",
  evidenceOrigin: "native",
  semantics: "logicalRows",
  total: 2,
  capturedLeafColumns: 1,
  totalLeafColumns: 1,
  rowGroupOrdinals: [0, 0],
  pageOrdinals: [null, null],
  pageRowOffsets: [null, null],
  byteLimited: false,
  warnings: [],
};
const paimonWire = {
  ...sharedWire,
  evidenceOrigin: "native",
  total: 2,
  totalIsExact: true,
  totalColumns: 1,
  byteLimited: false,
};
const formatWire = { ...sharedWire, totalRows: 2, warnings: [] };

describe("Inspection Preview decoder contracts", () => {
  test("moves native Parquet ownership into positions without changing the native wire", () => {
    const decoded = normalizeParquetPreview(parquetWire, 0, 2, { kind: "file" });
    expect(decoded).toMatchObject({
      kind: "rows",
      semantics: "logicalRows",
      positions: {
        kind: "parquet",
        rowGroupOrdinals: [0, 0],
        pageOrdinals: [null, null],
        pageRowOffsets: [null, null],
      },
      capturedColumns: 1,
      totalColumns: 1,
    });
    for (const field of ["rowGroupOrdinals", "pageOrdinals", "pageRowOffsets", "rowRangeSource", "capturedLeafColumns", "totalLeafColumns"]) {
      expect(field in decoded).toBe(false);
    }
    expect(() => normalizeParquetPreview(decoded, 0, 2, { kind: "file" }))
      .toThrow("Row Group ordinals");
  });

  test("keeps Page range provenance inside Parquet positions", () => {
    const decoded = normalizeParquetPreview({
      ...parquetWire,
      semantics: "pageRows",
      pageOrdinals: [3, 3],
      pageRowOffsets: [0, 1],
      rowRangeSource: "offsetIndex",
    }, 0, 2, { kind: "page", rowGroup: 0, column: 0, page: 3 });
    expect(decoded).toMatchObject({
      semantics: "pageRows",
      positions: { kind: "parquet", rowRangeSource: "offsetIndex" },
    });
    expect("rowRangeSource" in decoded).toBe(false);
  });

  test("Paimon and other format rows carry no invented Parquet evidence", () => {
    for (const decoded of [
      normalizePaimonRowsPreview(paimonWire, 0, 2),
      normalizeFormatPreview(formatWire, 0, 2),
    ]) {
      expect(decoded).toMatchObject({
        kind: "rows",
        rows: [[1], [2]],
        positions: { kind: "none" },
      });
      for (const field of ["rowGroupOrdinals", "pageOrdinals", "pageRowOffsets", "rowRangeSource"]) {
        expect(field in decoded).toBe(false);
      }
    }
  });

  test("ORC, Avro and CSV Browser Mock rows use the same absent-position contract", () => {
    for (const targetKind of ["orcFile", "avroFile", "csvFile"] as const) {
      const decoded = mockFormatPreview(targetKind, 0, 2);
      expect(decoded).toMatchObject({
        kind: "rows",
        evidenceOrigin: "browserMock",
        semantics: "logicalRows",
        positions: { kind: "none" },
      });
      expect("rowGroupOrdinals" in decoded).toBe(false);
    }
  });

  const adapters = [
    { name: "Parquet", decode: (patch: Record<string, unknown>) =>
      normalizeParquetPreview({ ...parquetWire, ...patch }, 0, 2, { kind: "file" }) },
    { name: "Paimon", decode: (patch: Record<string, unknown>) =>
      normalizePaimonRowsPreview({ ...paimonWire, ...patch }, 0, 2) },
    { name: "ORC/Avro/CSV", decode: (patch: Record<string, unknown>) =>
      normalizeFormatPreview({ ...formatWire, ...patch }, 0, 2) },
  ];
  for (const { name, decode } of adapters) {
    test(`${name} validates the shared row, column and window bounds`, () => {
      expect(() => decode({ columns: Array.from({ length: 65 }, () => sharedWire.columns[0]) })).toThrow("column limit");
      expect(() => decode({ rows: [[1, 2]] })).toThrow("row width");
      expect(() => decode({ columns: [], rows: [null] })).toThrow();
      expect(() => decode({ rows: [["x".repeat(4097)]] })).toThrow("invalid cell");
      expect(() => decode({ rows: [[Number.POSITIVE_INFINITY]] })).toThrow("invalid cell");
      expect(() => decode({ rows: [[{ value: 1 }]] })).toThrow("invalid cell");
      expect(() => decode({ rows: [[1], [2], [3]] })).toThrow("pagination bounds");
      expect(() => decode({ offset: 1 })).toThrow("pagination bounds");
      expect(() => decode({ limit: 3 })).toThrow("pagination bounds");
    });
  }
});
