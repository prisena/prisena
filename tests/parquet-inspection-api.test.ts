import { describe, expect, test } from "bun:test";
import { inspectorApi } from "../src/api";
import { mockOverview, mockRowGroups } from "../src/mockData";

const sessionId = mockOverview.sessionId;

describe("Parquet inspection browser adapter", () => {
  test("keeps physical Page identity distinct from Data Page identity", async () => {
    const window = await inspectorApi.getParquetPages(
      sessionId,
      0,
      6,
      0,
      100,
    );

    expect(window.rowGroup).toBe(0);
    expect(window.column).toBe(6);
    expect(window.items.length).toBeGreaterThan(1);
    expect(window.items[0]).toMatchObject({
      ordinal: 0,
      kind: "dictionary",
      previewAvailable: false,
    });
    expect(window.items[0]?.dataPageOrdinal).toBeUndefined();
    expect(window.items[1]).toMatchObject({
      ordinal: 1,
      dataPageOrdinal: 0,
      previewAvailable: true,
    });
  });

  test("returns bounded inline data without Run semantics", async () => {
    const preview = await inspectorApi.previewParquetData(
      sessionId,
      { kind: "schemaField", fieldPath: "payment" },
      50,
      25,
    );

    expect(preview.kind).toBe("rows");
    if (preview.kind !== "rows") throw new Error("Expected row preview");
    expect(preview.evidenceOrigin).toBe("browserMock");
    expect(preview.offset).toBe(50);
    expect(preview.limit).toBe(25);
    expect(preview.rows).toHaveLength(25);
    expect(preview.rowGroupOrdinals).toHaveLength(25);
    expect(preview.rowGroupOrdinals.every((ordinal) => ordinal === 0)).toBe(true);
    expect(preview.columns.map((column) => column.name)).toEqual([
      "payment.type",
      "payment.tip_amount",
    ]);
    expect("runId" in preview).toBe(false);
    expect("planEvidence" in preview).toBe(false);
  });

  test("does not present a Dictionary Page as logical rows", async () => {
    const preview = await inspectorApi.previewParquetData(
      sessionId,
      { kind: "page", rowGroup: 0, column: 6, page: 0 },
      0,
      50,
    );

    expect(preview).toMatchObject({
      kind: "unavailable",
      evidenceOrigin: "browserMock",
      code: "pageHasNoLogicalRows",
    });
  });

  test("matches native Page and preview pagination bounds", async () => {
    const allPages = await inspectorApi.getParquetPages(
      sessionId,
      0,
      6,
      10_000,
      0,
    );
    expect(allPages.offset).toBe(allPages.total);
    expect(allPages.limit).toBe(100);
    expect(allPages.items).toEqual([]);

    const preview = await inspectorApi.previewParquetData(
      sessionId,
      { kind: "file" },
      mockOverview.rowCount + 10,
      1_000,
    );
    expect(preview.kind).toBe("rows");
    if (preview.kind !== "rows") throw new Error("Expected row preview");
    expect(preview.offset).toBe(mockOverview.rowCount);
    expect(preview.limit).toBe(100);
    expect(preview.rows).toEqual([]);
    expect(preview.rowGroupOrdinals).toEqual([]);
  });

  test("identifies every preview row's native Row Group across a boundary", async () => {
    const boundary = mockRowGroups[0]?.rows ?? 0;
    const preview = await inspectorApi.previewParquetData(
      sessionId,
      { kind: "file" },
      boundary - 2,
      4,
    );

    expect(preview.kind).toBe("rows");
    if (preview.kind !== "rows") throw new Error("Expected row preview");
    expect(preview.rowGroupOrdinals).toEqual([0, 0, 1, 1]);
  });

  test("rejects unknown Sessions and invalid structural coordinates", async () => {
    await expect(inspectorApi.getParquetPages(
      "missing-session",
      0,
      0,
    )).rejects.toThrow("Session");
    await expect(inspectorApi.getParquetPages(
      sessionId,
      mockOverview.rowGroupCount,
      0,
    )).rejects.toThrow("row group");
    await expect(inspectorApi.previewParquetData(
      sessionId,
      { kind: "schemaField", fieldPath: "missing.field" },
    )).rejects.toThrow("schema field path");
    await expect(inspectorApi.previewParquetData(
      sessionId,
      { kind: "page", rowGroup: 0, column: 0, page: 100_000 },
    )).rejects.toThrow("physical Page");
  });
});
