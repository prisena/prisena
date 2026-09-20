import { describe, expect, test } from "bun:test";
import { inspectorApi } from "../src/api";
import {
  mockIcebergManifestRef,
  mockIcebergOverview,
  mockIcebergOverviewWire,
  mockIcebergPageWire,
  mockIcebergRetainedValueWire,
  mockIcebergRootWire,
  mockQueryableIcebergOverview,
} from "../src/api/icebergBrowserFixtures";
import { browserSessions } from "../src/api/browserFixtures";
import type {
  IcebergPageRequest,
  IcebergRetainedValueRequest,
  RunTargetBinding,
} from "../src/types";
import { mockQueryResult } from "../src/mockData";
import { normalizeOverview } from "../src/api/decode";
import { openNativeSession, tableOpenResult } from "./nativeHostFake";

const identitiesRequest: IcebergPageRequest = {
  kind: "fileIdentities",
  parentRef: null,
  offset: 0,
  limit: 100,
};

function remoteIcebergOverviewWire(operation = "icebergOpen") {
  return {
    ...mockIcebergOverviewWire("native-remote-iceberg"),
    sourceAccess: {
      kind: "remote",
      connectionId: "connection-iceberg",
      connectionName: "Warehouse",
      connectionRevision: "revision-iceberg",
      transport: "httpsSystemTrust",
      guardStrength: "etagConditioned",
      revisionFingerprint: `etag·${"c".repeat(12)}`,
      httpWarning: false,
      targetRevisionId: "target-iceberg",
    },
    remoteReadSummary: {
      policyVersion: 2,
      operation,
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
    },
  };
}

describe("Iceberg inspector API", () => {
  test("runs Browser Mock evidence through the production decoder and keeps Query gated", async () => {
    const picked = await inspectorApi.pickIcebergTable("open-iceberg-browser");
    if (picked.file?.targetKind !== "icebergTable") throw new Error("expected Iceberg");
    expect(picked.file.boundSnapshot.snapshotId).toBe("9007199254740993");
    const root = await inspectorApi.getIcebergRevisionAccount(picked.file.sessionId);
    expect(root.selectedSchema.schemaId).toBe(7);
    const identities = await inspectorApi.getIcebergAccountPage(
      picked.file.sessionId,
      identitiesRequest,
    );
    expect(identities.kind).toBe("fileIdentities");
    const parquet = identities.items.find((item) => (
      item.kind === "fileIdentity" && item.fileFormat === "parquet"
    ));
    if (!parquet || parquet.kind !== "fileIdentity" || !parquet.fileRef) {
      throw new Error("browser Iceberg Parquet member");
    }
    const opened = await inspectorApi.openTableMemberAsTarget(
      picked.file.sessionId,
      parquet.fileRef,
      "open-iceberg-member",
    );
    expect(opened.targetKind).toBe("parquetFile");
    expect((await inspectorApi.getParquetPageDetail(
      picked.file.sessionId,
      0,
      0,
      0,
      parquet.fileRef,
    )).evidenceOrigin).toBe("browserMock");
    await expect(inspectorApi.runQuery(
      picked.file.sessionId,
      "SELECT * FROM data",
    )).rejects.toThrow("active ORC and Avro members");
  });

  test("runs an all-Parquet Browser Snapshot with an exact immutable Iceberg binding", async () => {
    const overview = mockQueryableIcebergOverview("queryable-iceberg");
    browserSessions.set(overview.sessionId, { entryId: null, overview });
    const root = await inspectorApi.getIcebergRevisionAccount(overview.sessionId);
    expect(root.sections.find((section) => section.kind === "fileIdentities")?.count).toBe("1");
    const identities = await inspectorApi.getIcebergAccountPage(
      overview.sessionId,
      identitiesRequest,
    );
    expect(identities.items.map((item) => (
      item.kind === "fileIdentity" ? item.fileFormat : null
    ))).toEqual(["parquet"]);
    const result = await inspectorApi.runQuery(
      overview.sessionId,
      "SELECT * FROM data",
      overview.query,
    );
    expect(result.targetBinding).toEqual({
      targetKind: "icebergTable",
      sourceName: overview.sourceName,
      sourceRevision: overview.sourceRevision,
      metadataSha256: "a".repeat(64),
      reference: "main",
      snapshotId: "9007199254740993",
      sequenceNumber: "9007199254740995",
      schemaId: 7,
      sourceAccess: { kind: "local" },
    });
  });

  test("rejects a disabled native Iceberg Query before invoking run_query", async () => {
    const previous = Object.getOwnPropertyDescriptor(globalThis, "window");
    const calls: string[] = [];
    Object.defineProperty(globalThis, "window", {
      configurable: true,
      value: {
        __TAURI_INTERNALS__: {
          invoke: async (command: string) => {
            calls.push(command);
            throw new Error("must not invoke");
          },
        },
      },
    });
    const disabled = mockIcebergOverview().query;
    try {
      await expect(inspectorApi.runQuery(
        "native-disabled-iceberg",
        "SELECT * FROM data",
        disabled,
      )).rejects.toThrow(disabled.status === "disabled" ? disabled.reason : "disabled");
      expect(calls).toEqual([]);
    } finally {
      if (previous) Object.defineProperty(globalThis, "window", previous);
      else Reflect.deleteProperty(globalThis, "window");
    }
  });

  test("runs the ordinary native immutable Run path for an available Snapshot", async () => {
    const wire = mockIcebergOverviewWire("native-queryable-iceberg") as Record<string, unknown>;
    const queryable = mockQueryableIcebergOverview("native-queryable-iceberg");
    const dispatched: Array<{ functionId?: string; sessionHandle?: string; payload: unknown }> = [];
    const opened = await openNativeSession({
      format: "iceberg",
      openResult: tableOpenResult("iceberg", { ...wire, query: queryable.query }),
      job: ({ functionId, sessionHandle, payload }) => {
        dispatched.push({ functionId, sessionHandle, payload });
        return {
          privatePayload: {
            schemaVersion: "prisena-datafusion-query-result-v1",
            runId: "job-2",
            sql: "SELECT * FROM data",
            targetRevision: queryable.sourceRevision,
            engineVersion: "test",
            output: {
              execution: {
                planEvidence: mockQueryResult.planEvidence,
                columns: mockQueryResult.columns,
                rows: mockQueryResult.rows,
                totalRows: mockQueryResult.totalRows,
                totalBatches: mockQueryResult.totalBatches,
                batches: mockQueryResult.batches,
              },
              observedEngineOptions: [],
            },
          },
          queryRun: { runId: "job-2" },
        };
      },
    });
    const overview = opened.overview;
    if (overview.targetKind !== "icebergTable") throw new Error("expected an Iceberg Session");
    const result = await opened.native.runQuery(opened.sessionId, "SELECT * FROM data", overview.query);
    expect(dispatched).toEqual([{
      functionId: "iceberg.query",
      sessionHandle: opened.sessionId,
      payload: { sql: "SELECT * FROM data" },
    }]);
    expect(result.runId).toBe("job-2");
    expect(result.targetBinding).toEqual({
      targetKind: "icebergTable",
      sourceName: overview.sourceName,
      sourceRevision: overview.sourceRevision,
      metadataSha256: overview.boundSnapshot.metadataSha256,
      reference: "main",
      snapshotId: overview.boundSnapshot.snapshotId,
      sequenceNumber: overview.boundSnapshot.sequenceNumber,
      schemaId: overview.boundSnapshot.schemaId,
      sourceAccess: overview.sourceAccess,
    } satisfies RunTargetBinding);
  });
  test("reads Iceberg evidence through closed Worker projections with no path authority", async () => {
    const projections: Array<{ operationKey: string; payload: unknown }> = [];
    const entriesRequest: IcebergPageRequest = {
      kind: "manifestEntries",
      parentRef: mockIcebergManifestRef,
      offset: 0,
      limit: 50,
    };
    const retainedRequest: IcebergRetainedValueRequest = {
      valueRef: "iceberg-0123456789abcdef01234567:retained-value:0",
      offset: 0,
      length: 64,
    };
    const opened = await openNativeSession({
      format: "iceberg",
      openResult: tableOpenResult("iceberg", mockIcebergOverviewWire("native-iceberg") as Record<string, unknown>),
      projection: (operationKey, _sessionHandle, payload) => {
        projections.push({ operationKey, payload });
        if (operationKey === "iceberg.snapshot.v1") return { overview: {}, currentRevision: mockIcebergRootWire() };
        if (operationKey === "iceberg.manifests.v1") return mockIcebergPageWire(entriesRequest);
        if (operationKey === "iceberg.retained-values.v1") return mockIcebergRetainedValueWire(retainedRequest);
        throw new Error(`unexpected ${operationKey}`);
      },
    });
    expect(opened.overview.targetKind).toBe("icebergTable");
    await opened.native.getIcebergRevisionAccount(opened.sessionId);
    await opened.native.getIcebergAccountPage(opened.sessionId, entriesRequest);
    await opened.native.getIcebergRetainedValue(opened.sessionId, retainedRequest);
    expect(projections).toEqual([
      { operationKey: "iceberg.snapshot.v1", payload: {} },
      { operationKey: "iceberg.manifests.v1", payload: { view: "entries", manifestReference: mockIcebergManifestRef, offset: 0, limit: 50 } },
      { operationKey: "iceberg.retained-values.v1", payload: { view: "value", valueReference: retainedRequest.valueRef, offset: 0, length: 64 } },
    ]);
    const wire = JSON.stringify(opened.since());
    expect(wire).not.toContain("authorizedRoot");
    expect(wire).not.toContain("metadataJson");
    expect(wire).not.toContain("snapshotId");
  });
  test("normalizes only an exact remote icebergOpen Overview", () => {
    const opened = normalizeOverview({ canceled: false, overview: remoteIcebergOverviewWire("icebergOpen") });
    expect(opened?.remoteReadSummary).toMatchObject({
      operation: "icebergOpen",
      admittedSourceBytes: 4096,
    });
    expect(opened?.sourceAccess).toMatchObject({
      kind: "remote",
      guardStrength: "etagConditioned",
      revisionFingerprint: `etag·${"c".repeat(12)}`,
    });
    expect(() => normalizeOverview({ canceled: false, overview: remoteIcebergOverviewWire("hudiOpen") }))
      .toThrow("requires an icebergOpen read summary");
  });
  test("rejects malformed requests before native dispatch", async () => {
    await expect(inspectorApi.getIcebergAccountPage("session", {
      ...identitiesRequest,
      limit: 257,
    })).rejects.toThrow("limit");
    await expect(inspectorApi.getIcebergAccountPage("session", {
      ...identitiesRequest,
      parentRef: mockIcebergManifestRef,
    })).rejects.toThrow("parent");
    await expect(inspectorApi.getIcebergRetainedValue("session", {
      valueRef: "../../not-a-reference",
      offset: 0,
      length: 64,
    })).rejects.toThrow("reference");
  });
});
