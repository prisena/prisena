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

  test("invokes the ordinary native immutable Run path for an available Snapshot", async () => {
    const previous = Object.getOwnPropertyDescriptor(globalThis, "window");
    const calls: Array<{ command: string; args: unknown }> = [];
    const overview = mockQueryableIcebergOverview("native-queryable-iceberg");
    const targetBinding = {
      targetKind: "icebergTable",
      sourceName: overview.sourceName,
      sourceRevision: overview.sourceRevision,
      metadataSha256: overview.boundSnapshot.metadataSha256,
      reference: "main",
      snapshotId: overview.boundSnapshot.snapshotId,
      sequenceNumber: overview.boundSnapshot.sequenceNumber,
      schemaId: overview.boundSnapshot.schemaId,
      sourceAccess: overview.sourceAccess,
    } satisfies RunTargetBinding;
    Object.defineProperty(globalThis, "window", {
      configurable: true,
      value: {
        __TAURI_INTERNALS__: {
          invoke: async (command: string, args: unknown) => {
            calls.push({ command, args });
            return { ...mockQueryResult, targetBinding };
          },
        },
      },
    });
    try {
      const result = await inspectorApi.runQuery(
        overview.sessionId,
        "SELECT * FROM data",
        overview.query,
      );
      expect(calls).toEqual([{
        command: "run_query",
        args: {
          sessionId: overview.sessionId,
          sql: "SELECT * FROM data",
          previewRows: 500,
        },
      }]);
      expect(result.targetBinding).toEqual(targetBinding);
    } finally {
      if (previous) Object.defineProperty(globalThis, "window", previous);
      else Reflect.deleteProperty(globalThis, "window");
    }
  });

  test("invokes native commands with closed requests and no path authority", async () => {
    const previous = Object.getOwnPropertyDescriptor(globalThis, "window");
    const calls: Array<{ command: string; args: unknown }> = [];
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
    Object.defineProperty(globalThis, "window", {
      configurable: true,
      value: {
        __TAURI_INTERNALS__: {
          invoke: async (command: string, args: unknown) => {
            calls.push({ command, args });
            if (command === "pick_iceberg_metadata_json") {
              return { canceled: false, overview: mockIcebergOverviewWire("native-iceberg") };
            }
            if (command === "get_iceberg_revision_account") return mockIcebergRootWire();
            if (command === "get_iceberg_account_page") return mockIcebergPageWire(entriesRequest);
            if (command === "get_iceberg_retained_value") {
              return mockIcebergRetainedValueWire(retainedRequest);
            }
            throw new Error(`unexpected ${command}`);
          },
        },
      },
    });
    try {
      const picked = await inspectorApi.pickIcebergTable("open-native-iceberg");
      expect(picked.file?.targetKind).toBe("icebergTable");
      await inspectorApi.getIcebergRevisionAccount("native-iceberg");
      await inspectorApi.getIcebergAccountPage("native-iceberg", entriesRequest);
      await inspectorApi.getIcebergRetainedValue("native-iceberg", retainedRequest);
      expect(calls).toEqual([{
        command: "pick_iceberg_metadata_json",
        args: { openRequestId: "open-native-iceberg" },
      }, {
        command: "get_iceberg_revision_account",
        args: { sessionId: "native-iceberg" },
      }, {
        command: "get_iceberg_account_page",
        args: { sessionId: "native-iceberg", request: entriesRequest },
      }, {
        command: "get_iceberg_retained_value",
        args: { sessionId: "native-iceberg", ...retainedRequest },
      }]);
      expect(JSON.stringify(calls)).not.toContain("authorizedRoot");
      expect(JSON.stringify(calls)).not.toContain("metadataJson");
      expect(JSON.stringify(calls)).not.toContain("snapshotId");
    } finally {
      if (previous) Object.defineProperty(globalThis, "window", previous);
      else Reflect.deleteProperty(globalThis, "window");
    }
  });

  test("normalizes only an exact remote icebergOpen picker result", async () => {
    const previous = Object.getOwnPropertyDescriptor(globalThis, "window");
    Object.defineProperty(globalThis, "window", {
      configurable: true,
      value: {
        __TAURI_INTERNALS__: {
          invoke: async (_command: string, args: { openRequestId?: string }) => ({
            canceled: false,
            overview: remoteIcebergOverviewWire(
              args.openRequestId === "wrong-operation" ? "hudiOpen" : "icebergOpen",
            ),
          }),
        },
      },
    });
    try {
      const opened = await inspectorApi.pickIcebergTable("remote-iceberg");
      expect(opened.file?.remoteReadSummary).toMatchObject({
        operation: "icebergOpen",
        admittedSourceBytes: 4096,
      });
      expect(opened.file?.sourceAccess).toMatchObject({
        kind: "remote",
        guardStrength: "etagConditioned",
        revisionFingerprint: `etag·${"c".repeat(12)}`,
      });
      await expect(
        inspectorApi.pickIcebergTable("wrong-operation"),
      ).rejects.toThrow("requires an icebergOpen read summary");
    } finally {
      if (previous) Object.defineProperty(globalThis, "window", previous);
      else Reflect.deleteProperty(globalThis, "window");
    }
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
