import { describe, expect, test } from "bun:test";
import { inspectorApi, RemoteSessionCommandError } from "../src/api";
import {
  makeMockParquetPageDetail,
  makeMockParquetPreview,
  makeMockPaimonResourceVector,
  mockOverview,
  mockPaimonOverview,
  mockRowGroups,
} from "../src/mockData";
import type {
  ParquetPreviewScope,
} from "../src/types";

const sessionId = mockOverview.sessionId;

describe("Parquet inspection browser adapter", () => {
  test("normalizes guarded remote Paimon Open evidence", async () => {
    const opened = await withNativeResponse({
      canceled: false,
      file: {
        ...mockPaimonOverview,
        sourcePath: "s3://warehouse/tables/orders",
        sourceAccess: {
          kind: "remote",
          connectionId: "connection.paimon",
          connectionName: "Paimon objects",
          connectionRevision: "revision.paimon.1",
          transport: "httpsSystemTrust",
          guardStrength: "versionQualified",
          revisionFingerprint: "version·0a1b2c3d4e5f",
          httpWarning: false,
          targetRevisionId: "remote-paimon-revision",
        },
        remoteReadSummary: nativeRemoteReadSummary("paimonOpen"),
      },
    }, () => inspectorApi.pickPaimonTable("open.remote-paimon"));

    expect(opened.file).toMatchObject({
      targetKind: "paimonTable",
      sourcePath: "s3://warehouse/tables/orders",
      sourceAccess: {
        kind: "remote",
        connectionId: "connection.paimon",
      },
      remoteReadSummary: {
        operation: "paimonOpen",
        outcome: "succeeded",
      },
    });
  });

  test("normalizes bounded remote counters beside Open capture progress", async () => {
    const snapshot = await withNativeResponse({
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
        paimonRetained: makeMockPaimonResourceVector(),
        paimonReserved: makeMockPaimonResourceVector(),
        paimonPhysicalWorkingBytes: 0,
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
    }, () => inspectorApi.getOpenAttempt("open.remote-progress"));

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
    expect(snapshot.progress!.paimonRetained).toEqual(
      makeMockPaimonResourceVector(),
    );
    expect(snapshot.progress!.paimonReserved).toEqual(
      makeMockPaimonResourceVector(),
    );
    expect(snapshot.progress!.paimonPhysicalWorkingBytes).toBe(0);
  });

  test("normalizes safe remote source and bounded read evidence", async () => {
    const opened = await withNativeResponse({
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
    }, () => inspectorApi.pickParquet("open.remote-safe-evidence"));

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

  test("a picker presents on the window that asked, and says nothing when none did", async () => {
    const calls = await withRecordedInvocations(
      { canceled: true },
      async () => {
        await inspectorApi.pickParquet("open.editor", "prisena-editor-3");
        await inspectorApi.pickParquet("open.owner");
      },
    );

    expect(calls).toEqual([
      ["pick_parquet", { openRequestId: "open.editor", presentingWindow: "prisena-editor-3" }],
      ["pick_parquet", { openRequestId: "open.owner" }],
    ]);
    // The owner's own Open sends no key at all, rather than an empty one the
    // shell would have to interpret.
    expect(calls[1][1]).not.toHaveProperty("presentingWindow");
  });

  test("rejects unbounded or guard-mismatched Revision fingerprints", async () => {
    for (const revisionFingerprint of [
      "etag·0a1b2c3d4e5f00",
      "version·0a1b2c3d4e5f",
      "etag·RAW-REVISION",
    ]) {
      await expect(withNativeResponse({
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
      }, () => inspectorApi.pickParquet(`open.invalid-fingerprint.${revisionFingerprint}`)))
        .rejects.toThrow("invalid revision fingerprint");
    }
  });

  test("retains the exact remote summary with Preview and Page Detail evidence", async () => {
    const remoteReadSummary = nativeRemoteReadSummary("liveRead");
    const preview = await withNativeResponse({
      ...nativeRowsPreview({ kind: "file" }, 0, 3),
      remoteReadSummary,
    }, () => inspectorApi.previewParquetData(sessionId, { kind: "file" }, 0, 3));
    const detail = await withNativeResponse({
      ...makeMockParquetPageDetail(0, 6, 1),
      evidenceOrigin: "native",
      remoteReadSummary,
    }, () => inspectorApi.getParquetPageDetail(sessionId, 0, 6, 1));

    expect(preview.remoteReadSummary).toMatchObject({
      operation: "liveRead",
      logicalRequests: 7,
      httpAttempts: 8,
    });
    expect(detail.remoteReadSummary).toEqual(preview.remoteReadSummary);
  });

  test("Paimon logical Preview retains remote read evidence and typed failures", async () => {
    const preview = await withNativeResponse({
      evidenceOrigin: "native", offset: 0, limit: 2, total: 2,
      totalIsExact: true, totalColumns: 1, byteLimited: false,
      columns: [{ name: "id", type: "Int32", typeFamily: "number" }],
      rows: [["1"], ["2"]], remoteReadSummary: nativeRemoteReadSummary("liveRead"),
    }, () => inspectorApi.previewPaimonRows(sessionId, { kind: "table" }, 0, 2));
    expect(preview).toMatchObject({
      kind: "rows", semantics: "paimonLogicalRows", positions: { kind: "none" },
      rows: [["1"], ["2"]], remoteReadSummary: { operation: "liveRead", outcome: "succeeded" },
    });
    await expect(withNativeRejection({
      code: "objectChanged", operation: "preview", scope: sessionId,
      availabilityEffect: "sessionLiveReadsUnavailable", nextAction: "openLatestRevision",
      safeMessage: "The remote object changed. Open Latest Revision to continue.",
    }, () => inspectorApi.previewPaimonRows(sessionId, { kind: "table" }, 0, 2)))
      .rejects.toMatchObject({ name: "RemoteSessionCommandError", envelope: {
        code: "objectChanged", operation: "preview", nextAction: "openLatestRevision",
      } });
  });

  test("preserves a bounded typed remote failure without exposing transport detail", async () => {
    const safeMessage = "This Session's Connection Revision was revoked.";
    let failure: unknown;
    try {
      await withNativeRejection({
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
      }, () => inspectorApi.previewParquetData(sessionId, { kind: "file" }, 0, 3));
    } catch (error) {
      failure = error;
    }

    expect(failure).toBeInstanceOf(RemoteSessionCommandError);
    const typed = failure as RemoteSessionCommandError;
    expect(typed.message).toBe(safeMessage);
    expect(typed.envelope).toMatchObject({
      code: "revoked",
      operation: "preview",
      availabilityEffect: "sessionLiveReadsUnavailable",
      nextAction: "reopenFromCurrentRoot",
      remoteReadSummary: {
        outcome: "failed",
        logicalRequests: 7,
        httpAttempts: 8,
        limitingAxis: "rangeBytes",
      },
    });
    expect(JSON.stringify(typed.envelope)).not.toContain("endpoint");
    expect(JSON.stringify(typed.envelope)).not.toContain("secret");

    await expect(withNativeRejection({
      ...typed.envelope,
      operation: "query",
      nextAction: "reopenFromCurrentRoot",
    }, () => inspectorApi.runQuery(sessionId, "SELECT * FROM data")))
      .rejects.toMatchObject({
        name: "RemoteSessionCommandError",
        message: safeMessage,
        envelope: { operation: "query", code: "revoked" },
      });
  });

  test("preserves the typed remote Open failure from Workspace activation", async () => {
    const budgetMessage = "The remote operation exceeded capture budget MetadataSourceReadBytes: attempted 977488538, limit 536870912. No new evidence was published.";
    await expect(withNativeRejection({
      code: "admissionFailed", operation: "open", scope: "entry-opaque-7",
      availabilityEffect: "none", nextAction: "none", safeMessage: budgetMessage,
    }, () => inspectorApi.activateWorkspaceEntry(
      "root-opaque-4", "entry-opaque-7", "fresh", "open.request-9",
    ))).rejects.toMatchObject({
      name: "RemoteSessionCommandError", message: budgetMessage,
      envelope: { code: "admissionFailed", safeMessage: budgetMessage },
    });

    await expect(withNativeRejection({
      code: "formatFailure",
      operation: "open",
      scope: "entry-opaque-7",
      availabilityEffect: "none",
      nextAction: "none",
      remoteReadSummary: {
        ...nativeRemoteReadSummary("parquetOpen"),
        outcome: "failed",
      },
      safeMessage: "The remote object is not a supported Parquet file.",
    }, () => inspectorApi.activateWorkspaceEntry(
      "root-opaque-4",
      "entry-opaque-7",
      "fresh",
      "open.request-9",
    ))).rejects.toMatchObject({
      name: "RemoteSessionCommandError",
      message: "The remote object is not a supported Parquet file.",
      envelope: {
        code: "formatFailure",
        operation: "open",
        scope: "entry-opaque-7",
        remoteReadSummary: { outcome: "failed" },
      },
    });

    await expect(withNativeRejection({
      code: "credentialUnavailable",
      operation: "open",
      scope: sessionId,
      availabilityEffect: "none",
      nextAction: "retrySameRevision",
      safeMessage: "The Session credential is unavailable.",
    }, () => inspectorApi.openLatestRevision(
      sessionId,
      "open.latest-request-3",
    ))).rejects.toMatchObject({
      name: "RemoteSessionCommandError",
      envelope: {
        code: "credentialUnavailable",
        operation: "open",
        nextAction: "retrySameRevision",
      },
    });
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

  test("returns bounded inline data without Run semantics", async () => {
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
    expect(preview.rows).toHaveLength(25);
    expect(preview.positions.rowGroupOrdinals).toHaveLength(25);
    expect(preview.positions.rowGroupOrdinals.every((ordinal) => ordinal === 0)).toBe(true);
    expect(preview.positions.pageOrdinals).toEqual(Array.from({ length: 25 }, () => null));
    expect(preview.positions.pageRowOffsets).toEqual(Array.from({ length: 25 }, () => null));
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
    if (preview.positions.kind !== "parquet") throw new Error("Expected Parquet positions");
    expect(preview.offset).toBe(mockOverview.rowCount);
    expect(preview.limit).toBe(100);
    expect(preview.rows).toEqual([]);
    expect(preview.positions.rowGroupOrdinals).toEqual([]);
    expect(preview.positions.pageOrdinals).toEqual([]);
    expect(preview.positions.pageRowOffsets).toEqual([]);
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
    if (preview.positions.kind !== "parquet") throw new Error("Expected Parquet positions");
    expect(preview.positions.rowGroupOrdinals).toEqual([0, 0, 1, 1]);
    expect(preview.positions.pageOrdinals).toEqual([null, null, null, null]);
    expect(preview.positions.pageRowOffsets).toEqual([null, null, null, null]);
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
    if (column.positions.kind !== "parquet") throw new Error("Expected Parquet positions");
    expect(column.positions.pageOrdinals).toEqual([0, 1, 1]);
    expect(column.positions.pageRowOffsets).toEqual([63_999, 0, 1]);

    const page = await inspectorApi.previewParquetData(
      sessionId,
      { kind: "page", rowGroup: 0, column: 1, page: 1 },
      1,
      3,
    );
    expect(page.kind).toBe("rows");
    if (page.kind !== "rows") throw new Error("Expected Page preview");
    if (page.positions.kind !== "parquet") throw new Error("Expected Parquet positions");
    expect(page.positions.pageOrdinals).toEqual([1, 1, 1]);
    expect(page.positions.pageRowOffsets).toEqual([1, 2, 3]);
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
) {
  const preview = makeMockParquetPreview(scope, offset, limit, mockOverview);
  if (preview.kind !== "rows") throw new Error("Expected mock row preview");
  if (preview.positions.kind !== "parquet") throw new Error("Expected Parquet positions");
  const { capturedColumns, totalColumns, positions, ...rows } = preview;
  const { kind: _kind, ...nativePositions } = positions;
  return {
    ...rows,
    ...nativePositions,
    evidenceOrigin: "native",
    capturedLeafColumns: capturedColumns,
    totalLeafColumns: totalColumns,
  };
}

function nativeRemoteReadSummary(
  operation: "parquetOpen" | "paimonOpen" | "liveRead" | "query",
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

/** Every native command one operation issued, in order, with its arguments. */
async function withRecordedInvocations(
  response: unknown,
  operation: () => Promise<unknown>,
): Promise<Array<[string, Record<string, unknown>]>> {
  const calls: Array<[string, Record<string, unknown>]> = [];
  const previous = Object.getOwnPropertyDescriptor(globalThis, "window");
  Object.defineProperty(globalThis, "window", {
    configurable: true,
    value: {
      __TAURI_INTERNALS__: {
        invoke: async (command: string, args: Record<string, unknown>) => {
          calls.push([command, args]);
          return response;
        },
      },
    },
  });
  try {
    await operation();
    return calls;
  } finally {
    if (previous) Object.defineProperty(globalThis, "window", previous);
    else Reflect.deleteProperty(globalThis, "window");
  }
}

async function withNativeRejection<T>(
  response: unknown,
  operation: () => Promise<T>,
): Promise<T> {
  const previous = Object.getOwnPropertyDescriptor(globalThis, "window");
  Object.defineProperty(globalThis, "window", {
    configurable: true,
    value: {
      __TAURI_INTERNALS__: {
        invoke: async () => {
          throw response;
        },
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
