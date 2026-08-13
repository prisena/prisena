import { describe, expect, test } from "bun:test";
import { inspectorApi } from "../src/api";
import {
  makeMockParquetPageDetail,
  makeMockParquetPreview,
  mockOverview,
  mockRowGroups,
} from "../src/mockData";
import type {
  ParquetDataPreview,
  ParquetPreviewScope,
} from "../src/types";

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
    expect(preview.pageOrdinals).toEqual(Array.from({ length: 25 }, () => null));
    expect(preview.pageRowOffsets).toEqual(Array.from({ length: 25 }, () => null));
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
    expect(preview.pageOrdinals).toEqual([]);
    expect(preview.pageRowOffsets).toEqual([]);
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
    expect(preview.pageOrdinals).toEqual([null, null, null, null]);
    expect(preview.pageRowOffsets).toEqual([null, null, null, null]);
  });

  test("maps Column Chunk values and Page rows only to evidenced physical Pages", async () => {
    const column = await inspectorApi.previewParquetData(
      sessionId,
      { kind: "columnChunk", rowGroup: 0, column: 1 },
      63_999,
      3,
    );
    expect(column.kind).toBe("rows");
    if (column.kind !== "rows") throw new Error("Expected column preview");
    expect(column.pageOrdinals).toEqual([0, 1, 1]);
    expect(column.pageRowOffsets).toEqual([63_999, 0, 1]);

    const page = await inspectorApi.previewParquetData(
      sessionId,
      { kind: "page", rowGroup: 0, column: 1, page: 1 },
      1,
      3,
    );
    expect(page.kind).toBe("rows");
    if (page.kind !== "rows") throw new Error("Expected Page preview");
    expect(page.pageOrdinals).toEqual([1, 1, 1]);
    expect(page.pageRowOffsets).toEqual([1, 2, 3]);
  });

  test("rejects native preview rows whose semantics or ownership do not match the requested scope", async () => {
    const pageScope = {
      kind: "page",
      rowGroup: 0,
      column: 1,
      page: 1,
    } as const satisfies ParquetPreviewScope;
    const page = nativeRowsPreview(pageScope, 1, 3);
    const column = nativeRowsPreview({
      kind: "columnChunk",
      rowGroup: 0,
      column: 1,
    }, 0, 3);
    const logical = nativeRowsPreview({ kind: "file" }, 0, 3);
    const { rowRangeSource: _rowRangeSource, ...pageWithoutRange } = page;

    await expect(withNativeResponse(
      { ...pageWithoutRange, semantics: "columnValues" },
      () => inspectorApi.previewParquetData(sessionId, pageScope, 1, 3),
    )).rejects.toThrow("requested preview scope");
    await expect(withNativeResponse(
      {
        ...page,
        pageOrdinals: page.pageOrdinals.map(() => pageScope.page + 1),
      },
      () => inspectorApi.previewParquetData(sessionId, pageScope, 1, 3),
    )).rejects.toThrow("requested physical Page");
    await expect(withNativeResponse(
      {
        ...page,
        pageRowOffsets: page.pageRowOffsets.map((offset, index) => (
          index === 0 && offset !== null ? offset + 1 : offset
        )),
      },
      () => inspectorApi.previewParquetData(sessionId, pageScope, 1, 3),
    )).rejects.toThrow("Page-local row offset");
    await expect(withNativeResponse(
      {
        ...column,
        pageOrdinals: column.pageOrdinals.map((ordinal, index) => (
          index === 0 ? ordinal ?? 0 : ordinal
        )),
        pageRowOffsets: column.pageRowOffsets.map((offset, index) => (
          index === 0 ? null : offset
        )),
      },
      () => inspectorApi.previewParquetData(
        sessionId,
        { kind: "columnChunk", rowGroup: 0, column: 1 },
        0,
        3,
      ),
    )).rejects.toThrow("Page ownership");
    await expect(withNativeResponse(
      {
        ...column,
        pageRowOffsets: column.pageRowOffsets.map((offset, index) => (
          index === 1 && offset !== null ? offset + 10 : offset
        )),
      },
      () => inspectorApi.previewParquetData(
        sessionId,
        { kind: "columnChunk", rowGroup: 0, column: 1 },
        0,
        3,
      ),
    )).rejects.toThrow("non-contiguous Page-local row offsets");
    await expect(withNativeResponse(
      {
        ...logical,
        rowGroupOrdinals: logical.rowGroupOrdinals.map(() => 0),
      },
      () => inspectorApi.previewParquetData(
        sessionId,
        { kind: "rowGroup", rowGroup: 1 },
        0,
        3,
      ),
    )).rejects.toThrow("requested Row Group");
  });

  test("admits native Physical File Rows returned through a Paimon File Reference", async () => {
    const physicalFileRows = {
      ...nativeRowsPreview({ kind: "file" }, 0, 3),
      semantics: "physicalFileRows" as const,
    };

    const preview = await withNativeResponse(
      physicalFileRows,
      () => inspectorApi.previewPaimonFileRows(
        sessionId,
        "walk-file-reference",
        0,
        3,
      ),
    );

    expect(preview).toMatchObject({
      kind: "rows",
      evidenceOrigin: "native",
      semantics: "physicalFileRows",
    });
  });

  test("loads one bounded physical Page Detail without accepting offsets", async () => {
    const detail = await inspectorApi.getParquetPageDetail(
      sessionId,
      0,
      6,
      1,
    );

    expect(detail).toMatchObject({
      evidenceOrigin: "browserMock",
      rowGroup: 0,
      column: 6,
      page: 1,
    });
    expect(detail.layout.sections.length).toBeLessThanOrEqual(3);
    expect(detail.storage.sampledBytes).toBeLessThanOrEqual(64);
    expect(detail.storage.onDiskPrefixHex).toHaveLength(
      detail.storage.sampledBytes * 2,
    );
    if (detail.decodedEntries.status === "available") {
      expect(detail.decodedEntries.items.length).toBeLessThanOrEqual(100);
      expect(detail.decodedEntries.total).toBeLessThanOrEqual(100_000);
      const physicalValues = detail.decodedEntries.items
        .filter((item) => item.physicalValuePresent);
      expect(physicalValues.map((item) => item.physicalValueOrdinal)).toEqual(
        physicalValues.map((_, ordinal) => ordinal),
      );
    }
  });

  test("accepts bounded Dictionary Page layout above the decoded-position limit", async () => {
    const payloadBytes = 421_888;
    const detail = await withNativeResponse({
      evidenceOrigin: "native",
      rowGroup: 0,
      column: 6,
      page: 0,
      columnPath: "payment.type",
      physicalType: "BYTE_ARRAY",
      maxDefinitionLevel: 1,
      maxRepetitionLevel: 0,
      header: {
        kind: "dictionary",
        fileOffset: 4,
        headerBytes: 20,
        compressedBytes: payloadBytes,
        uncompressedBytes: payloadBytes,
        valueEncoding: "PLAIN",
        numValues: 105_472,
        dictionarySorted: false,
      },
      storage: {
        codec: "UNCOMPRESSED",
        compressionApplied: false,
        compressionRatio: 1,
        onDiskPrefixHex: "",
        sampledBytes: 0,
        sampleTruncated: true,
      },
      layout: {
        sections: [{
          kind: "dictionaryValues",
          encoding: "PLAIN",
          decompressedOffset: 0,
          byteLength: payloadBytes,
          encodedPrefixHex: "",
          sampledBytes: 0,
          sampleTruncated: true,
        }],
      },
      decodedEntries: {
        status: "unavailable",
        code: "pageKindHasNoLevelEntries",
        message: "Dictionary Pages expose layout rather than row positions.",
      },
      warnings: [],
    }, () => inspectorApi.getParquetPageDetail(sessionId, 0, 6, 0));

    expect(detail.header.numValues).toBe(105_472);
    expect(detail.layout.sections).toEqual([
      expect.objectContaining({ kind: "dictionaryValues", byteLength: payloadBytes }),
    ]);
    expect(detail.decodedEntries.status).toBe("unavailable");
  });

  test("rejects a non-empty Page Detail layout that does not cover the payload continuously", async () => {
    const detail = makeMockParquetPageDetail(0, 6, 0);
    const section = detail.layout.sections[0];
    if (!section || section.byteLength < 2) {
      throw new Error("Expected a non-empty mock dictionary layout");
    }
    const invalidLayouts = [
      [{
        ...section,
        decompressedOffset: 1,
        byteLength: section.byteLength - 1,
      }],
      [{ ...section, byteLength: section.byteLength - 1 }],
    ];

    for (const sections of invalidLayouts) {
      await expect(withNativeResponse(
        {
          ...detail,
          evidenceOrigin: "native",
          layout: { sections },
        },
        () => inspectorApi.getParquetPageDetail(sessionId, 0, 6, 0),
      )).rejects.toThrow("complete decompressed layout");
    }
  });

  test("rejects a native Page Detail decoded position outside its declared total", async () => {
    const detail = makeMockParquetPageDetail(0, 6, 1);
    if (detail.decodedEntries.status !== "available") {
      throw new Error("Expected available mock Page Detail entries");
    }
    const items = detail.decodedEntries.items.map((item, index, all) => (
      index === all.length - 1
        ? { ...item, position: detail.decodedEntries.status === "available"
            ? detail.decodedEntries.total
            : item.position }
        : item
    ));
    const response = {
      ...detail,
      evidenceOrigin: "native",
      decodedEntries: { ...detail.decodedEntries, items },
    };

    await expect(withNativeResponse(
      response,
      () => inspectorApi.getParquetPageDetail(sessionId, 0, 6, 1),
    )).rejects.toThrow("outside its declared total");
  });

  test("requires Page Detail truncated to exactly match omitted decoded positions", async () => {
    const detail = makeMockParquetPageDetail(0, 6, 1);
    if (detail.decodedEntries.status !== "available") {
      throw new Error("Expected available mock Page Detail entries");
    }
    const response = {
      ...detail,
      header: {
        ...detail.header,
        numValues: detail.decodedEntries.items.length,
      },
      evidenceOrigin: "native",
      decodedEntries: {
        ...detail.decodedEntries,
        total: detail.decodedEntries.items.length,
        truncated: true,
      },
    };

    await expect(withNativeResponse(
      response,
      () => inspectorApi.getParquetPageDetail(sessionId, 0, 6, 1),
    )).rejects.toThrow("inconsistent decoded truncation");
  });

  test("rejects decoded Page Detail evidence with an inconsistent physical-value ordinal", async () => {
    const detail = makeMockParquetPageDetail(0, 6, 1);
    if (detail.decodedEntries.status !== "available") {
      throw new Error("Expected available mock Page Detail entries");
    }
    const physicalIndex = detail.decodedEntries.items.findIndex(
      (item) => item.physicalValuePresent,
    );
    if (physicalIndex < 0) {
      throw new Error("Expected a retained physical value");
    }
    const items = detail.decodedEntries.items.map((item, index) => (
      index === physicalIndex
        ? { ...item, physicalValueOrdinal: (item.physicalValueOrdinal ?? 0) + 1 }
        : item
    ));

    await expect(withNativeResponse(
      {
        ...detail,
        evidenceOrigin: "native",
        decodedEntries: { ...detail.decodedEntries, items },
      },
      () => inspectorApi.getParquetPageDetail(sessionId, 0, 6, 1),
    )).rejects.toThrow("physical-value ordinals");
  });

  test("rejects Page Detail layout and decoded evidence that contradict the physical Page kind", async () => {
    const data = makeMockParquetPageDetail(0, 6, 1);
    const dictionary = makeMockParquetPageDetail(0, 6, 0);
    const dictionarySection = dictionary.layout.sections[0];
    const dataSection = data.layout.sections[0];
    if (!dictionarySection || !dataSection) {
      throw new Error("Expected mock Page Details with payload layout");
    }
    const invalidResponses = [
      {
        ...data,
        header: { ...data.header, kind: "index" as const },
      },
      {
        ...dictionary,
        layout: {
          sections: [{ ...dictionarySection, kind: "encodedValues" as const }],
        },
      },
      {
        ...data,
        layout: {
          sections: [{ ...dataSection, kind: "dictionaryValues" as const }],
        },
      },
    ];

    for (const response of invalidResponses) {
      await expect(withNativeResponse(
        { ...response, evidenceOrigin: "native" },
        () => inspectorApi.getParquetPageDetail(sessionId, 0, 6, response.page),
      )).rejects.toThrow("physical Page kind");
    }
  });

  test("rejects decoded Page Detail evidence that contradicts header and schema levels", async () => {
    const detail = makeMockParquetPageDetail(0, 6, 1);
    if (detail.decodedEntries.status !== "available") {
      throw new Error("Expected available mock Page Detail entries");
    }
    const shiftedPositions = detail.decodedEntries.items.map((item) => ({
      ...item,
      position: item.position + 1,
    }));
    const missingDefinitionLevels = {
      ...detail,
      maxDefinitionLevel: 1,
    };
    const wrongDefinitionPresence = {
      ...detail,
      maxDefinitionLevel: 1,
      layout: {
        sections: [{
          ...detail.layout.sections[0],
          kind: "definitionLevels" as const,
          encoding: "RLE",
          byteLength: 1,
          sampledBytes: 0,
          encodedPrefixHex: "",
          sampleTruncated: true,
        }, {
          ...detail.layout.sections[0],
          decompressedOffset: 1,
          byteLength: detail.header.uncompressedBytes - 1,
        }],
      },
      decodedEntries: {
        ...detail.decodedEntries,
        items: detail.decodedEntries.items.map((item) => ({
          ...item,
          definitionLevel: 0,
        })),
      },
    };
    const invalidResponses: Array<[unknown, string]> = [
      [{
        ...detail,
        decodedEntries: {
          ...detail.decodedEntries,
          total: (detail.header.numValues ?? detail.decodedEntries.total) - 1,
        },
      }, "Page header"],
      [{
        ...detail,
        decodedEntries: { ...detail.decodedEntries, items: shiftedPositions },
      }, "retained prefix"],
      [missingDefinitionLevels, "schema levels"],
      [wrongDefinitionPresence, "definition level"],
    ];

    for (const [response, message] of invalidResponses) {
      await expect(withNativeResponse(
        { ...(response as object), evidenceOrigin: "native" },
        () => inspectorApi.getParquetPageDetail(sessionId, 0, 6, 1),
      )).rejects.toThrow(message);
    }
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
    await expect(inspectorApi.getParquetPageDetail(
      sessionId,
      0,
      0,
      0,
      "forged-file-reference",
    )).rejects.toThrow("file reference");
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

function nativeRowsPreview(
  scope: ParquetPreviewScope,
  offset: number,
  limit: number,
): Extract<ParquetDataPreview, { kind: "rows" }> {
  const preview = makeMockParquetPreview(scope, offset, limit, mockOverview);
  if (preview.kind !== "rows") throw new Error("Expected mock row preview");
  return { ...preview, evidenceOrigin: "native" };
}

async function withNativeResponse<T>(
  response: unknown,
  operation: () => Promise<T>,
): Promise<T> {
  const previous = Object.getOwnPropertyDescriptor(globalThis, "window");
  Object.defineProperty(globalThis, "window", {
    configurable: true,
    value: {
      __TAURI_INTERNALS__: {
        invoke: async () => response,
      },
    },
  });
  try {
    return await operation();
  } finally {
    if (previous) Object.defineProperty(globalThis, "window", previous);
    else Reflect.deleteProperty(globalThis, "window");
  }
}
