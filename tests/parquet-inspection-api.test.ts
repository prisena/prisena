import { describe, expect, test } from "bun:test";
import { inspectorApi, RemoteSessionCommandError } from "../src/api";
import {
  normalizeOpenAttempt,
  normalizeOverview,
  normalizeParquetPageDetail,
  normalizeRemoteOperationError,
} from "../src/api/decode";
import {
  makeMockParquetPageDetail,
  mockOverview,
} from "../src/mockData";

const sessionId = mockOverview.sessionId;

describe("Parquet inspection browser adapter", () => {
  test("normalizes version-qualified remote Parquet Open evidence", async () => {
    const opened = await decoded(() => decodedPick({
      canceled: false,
      file: {
        ...mockOverview,
        sourcePath: "s3://warehouse/tables/orders.parquet",
        sourceAccess: {
          kind: "remote",
          connectionId: "connection.warehouse",
          connectionName: "Warehouse objects",
          connectionRevision: "revision.warehouse.1",
          transport: "httpsSystemTrust",
          guardStrength: "versionQualified",
          revisionFingerprint: "version·0a1b2c3d4e5f",
          httpWarning: false,
          targetRevisionId: "remote-object-version",
        },
        remoteReadSummary: nativeRemoteReadSummary("parquetOpen"),
      },
    }));

    expect(opened.file).toMatchObject({
      targetKind: "parquetFile",
      sourcePath: "s3://warehouse/tables/orders.parquet",
      sourceAccess: {
        kind: "remote",
        connectionId: "connection.warehouse",
        guardStrength: "versionQualified",
        revisionFingerprint: "version·0a1b2c3d4e5f",
      },
      remoteReadSummary: {
        operation: "parquetOpen",
        outcome: "succeeded",
      },
    });
  });

  test("normalizes bounded remote counters beside Open capture progress", async () => {
    const snapshot = await decoded(() => normalizeOpenAttempt({
      openRequestId: "open.remote-progress",
      status: "running",
      progress: {
        phase: "capturingMetadata",
        completedUnits: 1,
        cancelRequested: false,
        deadlineExceeded: false,
        sealed: false,
        elapsedMillis: 375,
        retainedBytes: 0,
        reservedRetainedBytes: 0,
        workingBytes: 4096,
        accountedHighWaterBytes: 4096,
        metadataSourceReadBytes: 2048,
        witnessedSubjects: 1,
        providerPaths: 1,
        opaqueHandles: 0,
        inFlightBlockingTasks: 0,
        openSubjects: 1,
        outstandingReservations: 1,
      },
      remoteReadProgress: {
        policyVersion: 1,
        operation: "parquetOpen",
        logicalRequests: { completed: 3, limit: 8192 },
        httpAttempts: { completed: 4, limit: 12288 },
        admittedSourceBytes: { completed: 2048, limit: 512 * 1024 * 1024 },
        wireBodyBytes: { completed: 1536, limit: 768 * 1024 * 1024 },
        objectsObserved: { completed: 1, limit: 2048 },
        listPages: { completed: 0, limit: 64 },
        listItems: { completed: 0, limit: 32768 },
        retries: 1,
        cacheHitRequests: 1,
        cacheHitBytes: 512,
        elapsedMillis: 320,
        deadlineMillis: 60000,
      },
    }, "open.remote-progress"));

    expect(snapshot.remoteReadProgress).toEqual({
      policyVersion: 1,
      operation: "parquetOpen",
      logicalRequests: { completed: 3, limit: 8192 },
      httpAttempts: { completed: 4, limit: 12288 },
      admittedSourceBytes: { completed: 2048, limit: 512 * 1024 * 1024 },
      wireBodyBytes: { completed: 1536, limit: 768 * 1024 * 1024 },
      objectsObserved: { completed: 1, limit: 2048 },
      listPages: { completed: 0, limit: 64 },
      listItems: { completed: 0, limit: 32768 },
      retries: 1,
      cacheHitRequests: 1,
      cacheHitBytes: 512,
      elapsedMillis: 320,
      deadlineMillis: 60000,
    });
    expect(snapshot.progress).toMatchObject({
      phase: "capturingMetadata",
      metadataSourceReadBytes: 2048,
      outstandingReservations: 1,
    });
  });

  test("normalizes safe remote source and bounded read evidence", async () => {
    const opened = await decoded(() => decodedPick({
      canceled: false,
      file: {
        ...mockOverview,
        sourceAccess: {
          kind: "remote",
          connectionId: "connection.silo",
          connectionName: "Silo integration",
          connectionRevision: "revision.silo.7",
          transport: "httpCleartext",
          guardStrength: "etagConditioned",
          revisionFingerprint: "etag·0a1b2c3d4e5f",
          httpWarning: true,
          targetRevisionId: "object-revision-opaque",
        },
        remoteReadSummary: nativeRemoteReadSummary("parquetOpen"),
        endpoint: "http://127.0.0.1:8333",
        accessKeyId: "must-not-project",
        secretAccessKey: "must-not-project",
      },
    }));

    expect(opened.canceled).toBe(false);
    expect(opened.file?.sourceAccess).toEqual({
      kind: "remote",
      connectionId: "connection.silo",
      connectionName: "Silo integration",
      connectionRevision: "revision.silo.7",
      transport: "httpCleartext",
      guardStrength: "etagConditioned",
      revisionFingerprint: "etag·0a1b2c3d4e5f",
      httpWarning: true,
      targetRevisionId: "object-revision-opaque",
    });
    expect(opened.file?.remoteReadSummary).toMatchObject({
      operation: "parquetOpen",
      outcome: "succeeded",
      logicalRequests: 7,
      httpAttempts: 8,
      retries: 1,
      throttlingRetries: 1,
      admittedSourceBytes: 4096,
      wireBodyBytes: 2048,
      coalescingOverreadBytes: 512,
      discardedLateBodyBytes: 0,
      listPages: 2,
      listItems: 9,
    });
    expect(opened.file).not.toHaveProperty("endpoint");
    expect(opened.file).not.toHaveProperty("accessKeyId");
    expect(opened.file).not.toHaveProperty("secretAccessKey");
  });

  test("rejects unbounded or guard-mismatched Revision fingerprints", async () => {
    for (const revisionFingerprint of [
      "etag·0a1b2c3d4e5f00",
      "version·0a1b2c3d4e5f",
      "etag·RAW-REVISION",
    ]) {
      await expect(decoded(() => decodedPick({
        canceled: false,
        file: {
          ...mockOverview,
          sourceAccess: {
            kind: "remote",
            connectionId: "connection.silo",
            connectionName: "Silo integration",
            connectionRevision: "revision.silo.7",
            transport: "httpCleartext",
            guardStrength: "etagConditioned",
            revisionFingerprint,
            httpWarning: true,
            targetRevisionId: "object-revision-opaque",
          },
        },
      })))
        .rejects.toThrow("invalid revision fingerprint");
    }
  });

  test("retains the exact remote summary with Page Detail evidence", async () => {
    const remoteReadSummary = nativeRemoteReadSummary("liveRead");
    const detail = await decoded(() => normalizeParquetPageDetail({
      ...makeMockParquetPageDetail(0, 6, 1),
      evidenceOrigin: "native",
      remoteReadSummary,
    }, 0, 6, 1));

    expect(detail.remoteReadSummary).toMatchObject({
      operation: "liveRead",
      logicalRequests: 7,
      httpAttempts: 8,
    });
  });

  test("keeps the typed remote failure envelope decodable for Connection commands", () => {
    const safeMessage = "This Session's Connection Revision was revoked.";
    const envelope = normalizeRemoteOperationError({
      code: "revoked",
      operation: "preview",
      scope: sessionId,
      availabilityEffect: "sessionLiveReadsUnavailable",
      nextAction: "reopenFromCurrentRoot",
      remoteReadSummary: {
        ...nativeRemoteReadSummary("liveRead"),
        outcome: "failed",
        limitingAxis: "rangeBytes",
      },
      safeMessage,
      endpoint: "http://127.0.0.1:8333",
      secretAccessKey: "must-not-project",
    });
    expect(envelope).not.toBeNull();
    const typed = new RemoteSessionCommandError(envelope!);
    expect(typed.message).toBe(safeMessage);
    expect(typed.envelope).toMatchObject({
      code: "revoked",
      operation: "preview",
      availabilityEffect: "sessionLiveReadsUnavailable",
      nextAction: "reopenFromCurrentRoot",
      remoteReadSummary: { outcome: "failed", logicalRequests: 7, httpAttempts: 8, limitingAxis: "rangeBytes" },
    });
    expect(JSON.stringify(typed.envelope)).not.toContain("endpoint");
    expect(JSON.stringify(typed.envelope)).not.toContain("secret");
  });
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

  test("replays the recorded Worker window as bounded inline data without Run semantics", async () => {
    const preview = await inspectorApi.previewParquetData(
      sessionId,
      { kind: "schemaField", fieldPath: "payment" },
      50,
      25,
    );

    expect(preview.kind).toBe("rows");
    if (preview.kind !== "rows") throw new Error("Expected row preview");
    if (preview.positions.kind !== "parquet") throw new Error("Expected Parquet positions");
    expect(preview.evidenceOrigin).toBe("browserMock");
    expect(preview.offset).toBe(50);
    expect(preview.limit).toBe(25);
    expect(preview.table.numRows).toBe(25);
    expect(preview.positions.rowGroupOrdinals).toHaveLength(25);
    expect(preview.positions.pageOrdinals).toEqual(Array.from({ length: 25 }, () => null));
    expect(preview.columns.map((column) => column.name))
      .toEqual(preview.table.schema.fields.map((field) => field.name));
    expect(preview.warnings.at(-1)).toContain("Browser Mock replays");
    expect("runId" in preview).toBe(false);
    expect("planEvidence" in preview).toBe(false);
  });

  test("replays the recorded unavailable window for a Page without logical rows", async () => {
    const preview = await inspectorApi.previewParquetData(
      sessionId,
      { kind: "page", rowGroup: 0, column: 6, page: 0 },
      0,
      50,
    );

    expect(preview).toMatchObject({
      kind: "unavailable",
      evidenceOrigin: "browserMock",
      code: "pageNotData",
    });
  });

  test("keeps recorded Page ownership and clamps offsets past the recorded window", async () => {
    const page = await inspectorApi.previewParquetData(
      sessionId,
      { kind: "page", rowGroup: 0, column: 6, page: 1 },
      1,
      3,
    );
    expect(page.kind).toBe("rows");
    if (page.kind !== "rows" || page.positions.kind !== "parquet") throw new Error("Expected Page rows");
    expect(page.semantics).toBe("pageRows");
    expect(page.positions.pageRowOffsets).toEqual([1, 2, 3]);

    const beyond = await inspectorApi.previewParquetData(
      sessionId,
      { kind: "file" },
      mockOverview.rowCount + 10,
      1_000,
    );
    expect(beyond.kind).toBe("rows");
    if (beyond.kind !== "rows" || beyond.positions.kind !== "parquet") throw new Error("Expected row preview");
    expect(beyond.offset).toBe(beyond.total);
    expect(beyond.limit).toBe(100);
    expect(beyond.table.numRows).toBe(0);
    expect(beyond.positions.rowGroupOrdinals).toEqual([]);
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
    const detail = await decoded(() => normalizeParquetPageDetail({
      evidenceOrigin: "native",
      rowGroup: 0,
      column: 6,
      page: 0,
      columnPath: "payment.type",
      physicalType: "BYTE_ARRAY",
      physicalTypeFamily: "binary",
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
    }, 0, 6, 0));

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
      await expect(decoded(() => normalizeParquetPageDetail({
          ...detail,
          evidenceOrigin: "native",
          layout: { sections },
        }, 0, 6, 0))).rejects.toThrow("complete decompressed layout");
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

    await expect(decoded(() => normalizeParquetPageDetail(response, 0, 6, 1))).rejects.toThrow("outside its declared total");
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

    await expect(decoded(() => normalizeParquetPageDetail(response, 0, 6, 1))).rejects.toThrow("inconsistent decoded truncation");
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

    await expect(decoded(() => normalizeParquetPageDetail({
        ...detail,
        evidenceOrigin: "native",
        decodedEntries: { ...detail.decodedEntries, items },
      }, 0, 6, 1))).rejects.toThrow("physical-value ordinals");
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
      await expect(decoded(() => normalizeParquetPageDetail({ ...response, evidenceOrigin: "native" }, 0, 6, response.page))).rejects.toThrow("physical Page kind");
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
      await expect(decoded(() => normalizeParquetPageDetail({ ...(response as object), evidenceOrigin: "native" }, 0, 6, 1))).rejects.toThrow(message);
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

/** Run one production decoder the way the native data layer does, as a settled promise. */
async function decoded<T>(decode: () => T): Promise<T> {
  return decode();
}
/** A picker result decoded through the Overview decoder, in the picker's own shape. */
function decodedPick(value: unknown) {
  const file = normalizeOverview(value);
  if (file === null) throw new Error("Expected a decoded Overview");
  return { canceled: false, file };
}
function nativeRemoteReadSummary(
  operation: "parquetOpen" | "liveRead" | "query",
) {
  return {
    policyVersion: 1,
    operation,
    outcome: "succeeded",
    logicalRequests: 7,
    httpAttempts: 8,
    retries: 1,
    throttlingRetries: 1,
    admittedSourceBytes: 4096,
    wireBodyBytes: 2048,
    coalescingOverreadBytes: 512,
    discardedLateBodyBytes: 0,
    listPages: 2,
    listItems: 9,
    uniqueObjects: 1,
    cacheHitRequests: 3,
    cacheHitBytes: 1024,
    cacheMissRequests: 4,
    cacheJoins: 0,
    cacheInsertions: 2,
    cacheEvictions: 0,
    cacheBypasses: 0,
    byteLimited: false,
    warnings: ["bounded warning"],
    omittedWarningCount: 0,
  };
}

