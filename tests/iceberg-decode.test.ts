import { describe, expect, test } from "bun:test";
import {
  normalizeIcebergPage,
  normalizeIcebergRetainedValueWindow,
  normalizeIcebergRevisionRoot,
} from "../src/api/icebergDecode";
import { normalizeOverview } from "../src/api/decode";
import { normalizeQuery } from "../src/api/decode";
import { mockIcebergOverviewWire } from "../src/api/icebergBrowserFixtures";
import { mockQueryResult } from "../src/mockData";

const namespace = "iceberg-0123456789abcdef01234567";

function queryGate() {
  return {
    status: "disabled",
    code: "icebergNonParquetQueryUnsupported",
    reason: "This Snapshot has an active ORC member.",
  } as const;
}

function queryAvailable() {
  return {
    status: "available",
    providerRevision: "1203f2c43166fbc3c0b28114aaec8a927e2a706e",
    workspaceDatafusion: "54.1.0",
    exactSnapshot: true,
    positionDeletes: true,
    equalityDeletes: true,
  } as const;
}

function boundSnapshot() {
  return {
    metadataSha256: "a".repeat(64),
    tableUuid: "2fca6d88-3f5c-4c6e-93f7-57fa7f26ba93",
    reference: "main",
    snapshotId: "9007199254740993",
    parentSnapshotId: "9007199254740991",
    sequenceNumber: "9007199254740995",
    timestampMs: "1777777777777",
    schemaId: 7,
    manifestListLocation: "/authorized/metadata/snap-1.avro",
    operation: "append",
    summaryEntries: "1",
  };
}

const pageKinds = [
  "snapshotSummary",
  "schemaFields",
  "partitionSpecs",
  "sortOrders",
  "manifestOccurrences",
  "manifestArtifacts",
  "manifestEntries",
  "fileIdentities",
  "retainedValues",
] as const;

function remoteReadSummary() {
  return {
    policyVersion: 2,
    operation: "icebergOpen",
    outcome: "succeeded",
    logicalRequests: 5,
    httpAttempts: 5,
    retries: 0,
    throttlingRetries: 0,
    admittedSourceBytes: 4096,
    wireBodyBytes: 4096,
    coalescingOverreadBytes: 0,
    discardedLateBodyBytes: 0,
    listPages: 1,
    listItems: 5,
    uniqueObjects: 5,
    cacheHitRequests: 0,
    cacheHitBytes: 0,
    cacheMissRequests: 5,
    cacheJoins: 0,
    cacheInsertions: 5,
    cacheEvictions: 0,
    cacheBypasses: 0,
    byteLimited: false,
    warnings: [],
    omittedWarningCount: 0,
  };
}

function remoteSourceAccess() {
  return {
    kind: "remote",
    connectionId: "connection-iceberg",
    connectionName: "Warehouse",
    connectionRevision: "revision-iceberg",
    transport: "httpsSystemTrust",
    guardStrength: "versionQualified",
    revisionFingerprint: `version·${"b".repeat(12)}`,
    httpWarning: false,
    targetRevisionId: "target-iceberg",
  };
}

function rootLiteral() {
  return {
    boundSnapshot: boundSnapshot(),
    selectedSchema: {
      schemaId: 7,
      fieldCount: "2",
      identifierFieldCount: "1",
    },
    partitionSpecCount: "1",
    sortOrderCount: "1",
    sections: pageKinds.map((kind) => ({
      kind,
      count: kind === "schemaFields" ? "2" : kind === "retainedValues" ? "3" : "1",
    })),
    retainedValueCount: "3",
    query: queryGate(),
  };
}

function occurrencePageLiteral() {
  return {
    kind: "manifestOccurrences",
    parentRef: null,
    offset: "0",
    nextOffset: null,
    total: "1",
    items: [{
      kind: "manifestOccurrence",
      occurrenceRef: `${namespace}:manifest-occurrence:0`,
      ordinal: "0",
      manifestRef: `${namespace}:manifest:0`,
      manifestLocation: "/authorized/metadata/manifest-1.avro",
      manifestLength: "9007199254740997",
      partitionSpecId: 0,
      content: "data",
      sequenceNumber: "9007199254740995",
      minSequenceNumber: "9007199254740995",
      addedSnapshotId: "9007199254740993",
      addedFilesCount: "1",
      existingFilesCount: "0",
      deletedFilesCount: "0",
      addedRowsCount: "9007199254740999",
      existingRowsCount: "0",
      deletedRowsCount: "0",
      partitions: [{
        ordinal: "0",
        containsNull: false,
        containsNan: null,
        lowerBoundBase64: "AA==",
        upperBoundBase64: "AQ==",
      }],
    }],
  };
}

describe("Iceberg native evidence normalization", () => {
  test("keeps the Bound Snapshot and every 64-bit reading lossless", () => {
    const root = normalizeIcebergRevisionRoot(rootLiteral());
    expect(root.boundSnapshot.snapshotId).toBe("9007199254740993");
    expect(root.boundSnapshot.sequenceNumber).toBe("9007199254740995");
    expect(root.sections.map((section) => section.kind)).toEqual([...pageKinds]);
    expect(root.query).toEqual(queryGate());
  });

  test("normalizes only the page kind, parent and reference namespaces requested", () => {
    const request = {
      kind: "manifestOccurrences" as const,
      parentRef: null,
      offset: 0,
      limit: 100,
    };
    const page = normalizeIcebergPage(occurrencePageLiteral(), request);
    expect(page.total).toBe("1");
    expect(page.items[0]).toMatchObject({
      kind: "manifestOccurrence",
      occurrenceRef: `${namespace}:manifest-occurrence:0`,
      manifestLength: "9007199254740997",
    });

    expect(() => normalizeIcebergPage(
      { ...occurrencePageLiteral(), kind: "manifestArtifacts" },
      request,
    )).toThrow("request kind");
    expect(() => normalizeIcebergPage(
      {
        ...occurrencePageLiteral(),
        items: [{
          ...occurrencePageLiteral().items[0],
          occurrenceRef: `${namespace}:identity:0`,
        }],
      },
      request,
    )).toThrow("manifest-occurrence reference");
  });

  test("rejects lossy numbers, incomplete section sets and malformed evidence", () => {
    const lossy = rootLiteral();
    (lossy.boundSnapshot as Record<string, unknown>).snapshotId = 9_007_199_254_740_992;
    expect(() => normalizeIcebergRevisionRoot(lossy)).toThrow("snapshotId");

    const incomplete = rootLiteral();
    incomplete.sections.pop();
    expect(() => normalizeIcebergRevisionRoot(incomplete)).toThrow("sections");

    const malformedHash = rootLiteral();
    malformedHash.boundSnapshot.metadataSha256 = "not-a-sha";
    expect(() => normalizeIcebergRevisionRoot(malformedHash)).toThrow("SHA-256");
    expect(() => normalizeIcebergRevisionRoot({ ...rootLiteral(), invented: true })).toThrow("unknown");
    expect(() => normalizeIcebergRevisionRoot({ ...rootLiteral(), boundSnapshot: { ...boundSnapshot(), invented: true } })).toThrow("unknown");

    const malformedAvailability = [
      { ...queryAvailable(), providerRevision: "main" },
      { ...queryAvailable(), workspaceDatafusion: "53.1.0" },
      { ...queryAvailable(), exactSnapshot: false },
      { ...queryAvailable(), positionDeletes: 1 },
      { ...queryAvailable(), equalityDeletes: false },
      { ...queryAvailable(), extra: true },
      { ...queryGate(), code: "icebergDatafusionDependencyMismatch" },
      { ...queryGate(), reason: "" },
      { ...queryGate(), workspaceDatafusion: "54.1.0" },
      { status: "unknown" },
    ];
    for (const query of malformedAvailability) {
      expect(() => normalizeIcebergRevisionRoot({ ...rootLiteral(), query })).toThrow();
    }
  });

  test("binds retained byte windows to the exact request", () => {
    const request = {
      valueRef: `${namespace}:retained-value:0`,
      offset: 0,
      length: 2,
    };
    const wire = {
      valueRef: request.valueRef,
      label: "metadata JSON",
      mediaType: "application/json",
      offset: "0",
      nextOffset: "2",
      totalBytes: "4",
      bytesBase64: "e30=",
    };
    expect(normalizeIcebergRetainedValueWindow(wire, request)).toMatchObject({
      offset: "0",
      totalBytes: "4",
      bytesBase64: "e30=",
    });
    expect(() => normalizeIcebergRetainedValueWindow(
      { ...wire, valueRef: `${namespace}:retained-value:1` },
      request,
    )).toThrow("request reference");
    expect(() => normalizeIcebergRetainedValueWindow(
      { ...wire, bytesBase64: "***" },
      request,
    )).toThrow("base64");
    expect(() => normalizeIcebergRetainedValueWindow(
      { ...wire, invented: true },
      request,
    )).toThrow("unknown");
  });

  test("normalizes every bounded account item through its native page kind", () => {
    const cases = [
      ["snapshotSummary", null, { kind: "snapshotSummary", key: "total-records", value: "42" }],
      ["schemaFields", null, {
        kind: "schemaField",
        fieldId: 1,
        name: "id",
        required: true,
        fieldType: { type: "long" },
        doc: null,
        identifier: true,
      }],
      ["partitionSpecs", null, {
        kind: "partitionSpec",
        specId: 2,
        isDefault: true,
        fields: [{ sourceId: 1, fieldId: 1000, name: "id", transform: "identity" }],
      }],
      ["sortOrders", null, {
        kind: "sortOrder",
        orderId: "3",
        isDefault: true,
        fields: [{ sourceId: 1, transform: "identity", direction: "asc", nullOrder: "nulls-first" }],
      }],
      ["manifestArtifacts", null, {
        kind: "manifestArtifact",
        manifestRef: `${namespace}:manifest:0`,
        manifestLocation: "/authorized/metadata/manifest-1.avro",
        sha256: "b".repeat(64),
        byteLength: "100",
        schemaId: 7,
        partitionSpecId: 2,
        content: "data",
        entryCount: "1",
        retainedValueRef: `${namespace}:retained-value:2`,
      }],
      ["manifestEntries", `${namespace}:manifest:0`, {
        kind: "manifestEntry",
        entryRef: `${namespace}:entry:0`,
        manifestRef: `${namespace}:manifest:0`,
        ordinal: "0",
        status: "added",
        snapshotId: "9007199254740993",
        sequenceNumber: "9007199254740995",
        fileSequenceNumber: "9007199254740995",
        fileIdentityRef: `${namespace}:identity:0`,
        content: "data",
        fileFormat: "parquet",
        recordCount: "42",
        fileSizeInBytes: "100",
        partition: [{
          fieldId: 1000,
          name: "id",
          value: { kind: "decimal", value: "42" },
        }],
        metrics: {
          columnSizes: [{ fieldId: 1, count: "100" }],
          valueCounts: [{ fieldId: 1, count: "42" }],
          nullValueCounts: [{ fieldId: 1, count: "0" }],
          nanValueCounts: [],
          lowerBounds: [{ fieldId: 1, bytesBase64: "AA==" }],
          upperBounds: [{ fieldId: 1, bytesBase64: "AQ==" }],
          splitOffsets: ["4"],
          equalityIds: [],
          sortOrderId: 3,
        },
      }],
      ["fileIdentities", null, {
        kind: "fileIdentity",
        fileIdentityRef: `${namespace}:identity:0`,
        fileRef: `${namespace}:identity:0:file`,
        location: "/authorized/data/data.parquet",
        content: "data",
        fileFormat: "parquet",
        membership: "active",
        liveOccurrences: "1",
        deletedOccurrences: "0",
        recordCount: "42",
        fileSizeInBytes: "100",
        referencedDataFile: null,
        contentOffset: null,
        contentSizeInBytes: null,
      }],
      ["retainedValues", null, {
        kind: "retainedValue",
        valueRef: `${namespace}:retained-value:0`,
        label: "metadata JSON",
        mediaType: "application/json",
        byteLength: "100",
        sha256: "c".repeat(64),
      }],
    ] as const;

    for (const [kind, parentRef, item] of cases) {
      const page = normalizeIcebergPage({
        kind,
        parentRef,
        offset: "0",
        nextOffset: null,
        total: "1",
        items: [item],
      }, { kind, parentRef, offset: 0, limit: 100 });
      expect(page.items[0]?.kind).toBe(item.kind);
    }

    expect(() => normalizeIcebergPage({
      kind: "snapshotSummary",
      parentRef: null,
      offset: "0",
      nextOffset: null,
      total: "1",
      items: [{ kind: "schemaField" }],
    }, { kind: "snapshotSummary", parentRef: null, offset: 0, limit: 100 }))
      .toThrow("Snapshot summary item");
    expect(() => normalizeIcebergPage({
      kind: "snapshotSummary",
      parentRef: null,
      offset: "0",
      nextOffset: null,
      total: "1",
      items: [{ kind: "snapshotSummary", key: "total-records", value: "42", invented: true }],
    }, { kind: "snapshotSummary", parentRef: null, offset: 0, limit: 100 })).toThrow("unknown");
    expect(() => normalizeIcebergPage({
      kind: "snapshotSummary",
      parentRef: null,
      offset: "0",
      nextOffset: null,
      total: "0",
      items: [],
      invented: true,
    }, { kind: "snapshotSummary", parentRef: null, offset: 0, limit: 100 })).toThrow("unknown");
  });

  test("routes the native Iceberg Overview without narrowing its dependency gate", () => {
    const overview = normalizeOverview({
      targetKind: "icebergTable",
      sessionId: "session-iceberg-1",
      sourceName: "orders",
      sourcePath: "/authorized/metadata/v2.metadata.json",
      sourceRevision: "iceberg·0123456789ab·snapshot·9007199254740993",
      fileSize: 4096,
      modifiedAt: "2026-08-30T00:00:00.000Z",
      sourceAccess: { kind: "local" },
      formatVersion: 2,
      metadataLocation: "/authorized/metadata/v2.metadata.json",
      tableLocation: "/authorized",
      boundSnapshot: boundSnapshot(),
      manifestOccurrences: "1",
      manifestArtifacts: "1",
      manifestEntries: "1",
      fileIdentities: "1",
      activeDataFiles: "1",
      activeDeleteFiles: "0",
      query: queryGate(),
    });
    expect(overview).toMatchObject({
      targetKind: "icebergTable",
      manifestEntries: "1",
      activeDataFiles: "1",
      query: queryGate(),
      sourceAccess: { kind: "local" },
    });
    expect(() => normalizeOverview({
      ...({
        targetKind: "icebergTable",
        sessionId: "session-iceberg-extra",
        sourceName: "orders",
        sourcePath: "/authorized/metadata/v2.metadata.json",
        sourceRevision: "iceberg·0123456789ab·snapshot·9007199254740993",
        fileSize: 4096,
        modifiedAt: "2026-08-30T00:00:00.000Z",
        sourceAccess: { kind: "local" },
        formatVersion: 2,
        metadataLocation: "/authorized/metadata/v2.metadata.json",
        tableLocation: "/authorized",
        boundSnapshot: boundSnapshot(), manifestOccurrences: "1", manifestArtifacts: "1", manifestEntries: "1", fileIdentities: "1", activeDataFiles: "1", activeDeleteFiles: "0", query: queryGate(),
      }),
      invented: true,
    })).toThrow("unknown field");
  });

  test("admits only the exact remote Iceberg Open envelope", () => {
    const local = mockIcebergOverviewWire("iceberg-remote-contract");
    expect("remoteReadSummary" in local).toBe(false);

    const remote = normalizeOverview({
      ...local,
      sourceAccess: remoteSourceAccess(),
      remoteReadSummary: remoteReadSummary(),
    });
    expect(remote?.sourceAccess).toMatchObject({
      kind: "remote",
      guardStrength: "versionQualified",
      revisionFingerprint: `version·${"b".repeat(12)}`,
    });
    expect(remote?.remoteReadSummary).toMatchObject({
      operation: "icebergOpen",
      admittedSourceBytes: 4096,
    });

    // A Worker-owned remote Session keeps its read ledger in the Worker, so
    // remote source access without a summary is admitted as is.
    expect(normalizeOverview({
      ...local,
      sourceAccess: remoteSourceAccess(),
    })?.remoteReadSummary).toBeUndefined();

    const malformed = [
      {
        ...local,
        remoteReadSummary: remoteReadSummary(),
      },
      {
        ...local,
        sourceAccess: {...remoteSourceAccess(), extra: true},
        remoteReadSummary: remoteReadSummary(),
      },
      {
        ...local,
        sourceAccess: {
          ...remoteSourceAccess(),
          revisionFingerprint: `etag·${"b".repeat(12)}`,
        },
        remoteReadSummary: remoteReadSummary(),
      },
      {
        ...local,
        sourceAccess: remoteSourceAccess(),
        remoteReadSummary: {...remoteReadSummary(), extra: true},
      },
      {
        ...local,
        sourceAccess: remoteSourceAccess(),
        remoteReadSummary: {...remoteReadSummary(), operation: "hudiOpen"},
      },
      {
        ...local,
        sourceAccess: remoteSourceAccess(),
        remoteReadSummary: {...remoteReadSummary(), uniqueObjects: -1},
      },
    ];
    for (const value of malformed) {
      expect(() => normalizeOverview(value)).toThrow();
    }
  });

  test("admits only the exact all-Parquet provider contract", () => {
    const root = normalizeIcebergRevisionRoot({ ...rootLiteral(), query: queryAvailable() });
    expect(root.query).toEqual(queryAvailable());
  });

  test("keeps the immutable Run binding lossless and rejects weaker Snapshot identities", () => {
    const targetBinding = {
      targetKind: "icebergTable",
      sourceName: "orders",
      sourceRevision: "iceberg·0123456789ab·snapshot·9007199254740993",
      metadataSha256: "a".repeat(64),
      reference: "main",
      snapshotId: "9007199254740993",
      sequenceNumber: "9007199254740995",
      schemaId: 7,
      sourceAccess: { kind: "local" },
    } as const;
    const wire = { ...mockQueryResult, targetBinding };
    expect(normalizeQuery(wire, mockQueryResult.sql).targetBinding).toEqual(targetBinding);
    for (const malformed of [
      { ...targetBinding, snapshotId: 9_007_199_254_740_992 },
      { ...targetBinding, sequenceNumber: "01" },
      { ...targetBinding, metadataSha256: "not-a-digest" },
      { ...targetBinding, reference: "tag" },
    ]) {
      expect(() => normalizeQuery(
        { ...mockQueryResult, targetBinding: malformed },
        mockQueryResult.sql,
      )).toThrow();
    }
  });
});
