import { describe, expect, test } from "bun:test";
import { deltaSections, mockDeltaOverviewWire, mockDeltaPageWire, mockDeltaRetainedRawWire, mockDeltaRootWire } from "../src/api/deltaBrowserFixtures";
import { deltaPageKindForParent, normalizeDeltaArenaRoot, normalizeDeltaPage, normalizeDeltaRetainedRawWindow } from "../src/api/deltaDecode";
import { normalizeOverview } from "../src/api/decode";
import type { DeltaPageKind } from "../src/types";

function remoteReadSummary() {
  return {
    policyVersion: 2,
    operation: "deltaOpen",
    outcome: "succeeded",
    logicalRequests: 4,
    httpAttempts: 4,
    retries: 0,
    throttlingRetries: 0,
    admittedSourceBytes: 2048,
    wireBodyBytes: 2048,
    coalescingOverreadBytes: 0,
    discardedLateBodyBytes: 0,
    listPages: 1,
    listItems: 4,
    uniqueObjects: 4,
    cacheHitRequests: 0,
    cacheHitBytes: 0,
    cacheMissRequests: 4,
    cacheJoins: 0,
    cacheInsertions: 4,
    cacheEvictions: 0,
    cacheBypasses: 0,
    byteLimited: false,
    warnings: [],
    omittedWarningCount: 0,
  };
}

function remoteSourceAccess(
  guardStrength: "versionQualified" | "etagConditioned" = "versionQualified",
) {
  const prefix = guardStrength === "versionQualified" ? "version" : "etag";
  return {
    kind: "remote",
    connectionId: "connection-1",
    connectionName: "Warehouse",
    connectionRevision: "revision-1",
    transport: "httpsSystemTrust",
    guardStrength,
    revisionFingerprint: `${prefix}·${"a".repeat(12)}`,
    httpWarning: false,
    targetRevisionId: "target-revision-1",
  };
}

describe("Delta native evidence normalization", () => {
  test("keeps Version and every retained resource reading lossless", () => {
    const root = normalizeDeltaArenaRoot(mockDeltaRootWire());
    expect(root.boundVersion.version).toBe("9007199254740993");
    expect(root.protocol.minReaderVersion).toBe("3");
    expect(root.audit.providerInventoryBytes).toBe("3072");
    expect(root.actionCoverage.status).toBe("checkpointOccurrencesUnavailable");
    expect(root.actionCoverage.reason).toContain("terminal artifact");
  });

  test("routes the flattened Delta Overview through the production boundary", () => {
    const overview = normalizeOverview(mockDeltaOverviewWire());
    expect(overview).toMatchObject({ targetKind: "deltaTable", boundVersion: { version: "9007199254740993" }, capabilities: { query: "available" } });
    expect(() => normalizeOverview({ ...mockDeltaOverviewWire(), invented: true })).toThrow("unknown field");
    const { sourceAccess: _sourceAccess, ...missingAccess } = mockDeltaOverviewWire();
    expect(() => normalizeOverview(missingAccess)).toThrow("access kind");
  });

  test("admits only an exact remote Delta Open envelope", () => {
    const local = mockDeltaOverviewWire();
    expect("remoteReadSummary" in local).toBe(false);

    for (const guard of ["versionQualified", "etagConditioned"] as const) {
      const remote = normalizeOverview({
        ...local,
        sourceAccess: remoteSourceAccess(guard),
        remoteReadSummary: remoteReadSummary(),
      });
      expect(remote?.sourceAccess).toMatchObject({ kind: "remote", guardStrength: guard });
      expect(remote?.remoteReadSummary).toMatchObject({ operation: "deltaOpen" });
    }

    expect(() => normalizeOverview({
      ...local,
      remoteReadSummary: remoteReadSummary(),
    })).toThrow("Local Delta Overview must omit");
    // A Worker-owned remote Session keeps its read ledger in the Worker, so
    // remote source access without a summary is admitted as is.
    expect(normalizeOverview({
      ...local,
      sourceAccess: remoteSourceAccess(),
    })?.remoteReadSummary).toBeUndefined();
    expect(() => normalizeOverview({
      ...local,
      sourceAccess: { ...remoteSourceAccess(), extra: true },
      remoteReadSummary: remoteReadSummary(),
    })).toThrow("sourceAccess has unknown or missing field");
    expect(() => normalizeOverview({
      ...local,
      sourceAccess: { ...remoteSourceAccess(), revisionFingerprint: `etag·${"a".repeat(12)}` },
      remoteReadSummary: remoteReadSummary(),
    })).toThrow("invalid revision fingerprint");
    expect(() => normalizeOverview({
      ...local,
      sourceAccess: remoteSourceAccess(),
      remoteReadSummary: { ...remoteReadSummary(), extra: true },
    })).toThrow("remoteReadSummary has unknown or missing field");
    expect(() => normalizeOverview({
      ...local,
      sourceAccess: remoteSourceAccess(),
      remoteReadSummary: { ...remoteReadSummary(), operation: "icebergOpen" },
    })).toThrow("requires a deltaOpen");
    expect(() => normalizeOverview({
      ...local,
      sourceAccess: remoteSourceAccess(),
      remoteReadSummary: { ...remoteReadSummary(), uniqueObjects: -1 },
    })).toThrow("malformed evidence");
  });

  test("decodes every tagged page only beneath its exact opaque section", () => {
    const root = normalizeDeltaArenaRoot(mockDeltaRootWire());
    for (const kind of Object.keys(deltaSections) as DeltaPageKind[]) {
      const request = { parentRef: deltaSections[kind], cursor: null, limit: 100 };
      expect(deltaPageKindForParent(root, request.parentRef)).toBe(kind);
      const page = normalizeDeltaPage(mockDeltaPageWire(request, kind), request, kind);
      expect(page.kind).toBe(kind);
      expect(page.items.length).toBeGreaterThan(0);
    }
    const request = { parentRef: deltaSections.activeFiles, cursor: null, limit: 100 };
    expect(() => normalizeDeltaPage(
      mockDeltaPageWire(request, "tombstones"),
      request,
      "activeFiles",
    )).toThrow("page kind");
  });

  test("decodes log compaction, CDF inventory, and exact remote object guards", () => {
    const logRequest = { parentRef: deltaSections.logArtifacts, cursor: null, limit: 100 };
    const logPage = mockDeltaPageWire(logRequest, "logArtifacts");
    const firstLog = logPage.items[0] as { kind: string; value: Record<string, unknown> };
    const compacted = normalizeDeltaPage({
      ...logPage,
      items: [{
        ...firstLog,
        value: {
          ...firstLog.value,
          path: "_delta_log/00000000000000000000.00000000000000000002.compacted.json",
          kind: "logCompaction",
          version: "2",
        },
      }],
      totalItems: "1",
    }, logRequest, "logArtifacts");
    expect(compacted.items[0]).toMatchObject({ kind: "logArtifact", value: { kind: "logCompaction", version: "2", rawEncoding: "utf8" } });

    const inventoryRequest = { parentRef: deltaSections.providerInventory, cursor: null, limit: 100 };
    const inventoryPage = mockDeltaPageWire(inventoryRequest, "providerInventory");
    const firstInventory = inventoryPage.items[0] as { kind: string; value: Record<string, unknown> };
    const cdf = normalizeDeltaPage({
      ...inventoryPage,
      items: [{
        ...firstInventory,
        value: {
          ...firstInventory.value,
          path: "_change_data/cdc-000.parquet",
          role: "changeDataFeed",
          revision: { kind: "objectMeta", eTag: "etag-1", version: null, contentSha256: null },
        },
      }],
      totalItems: "1",
    }, inventoryRequest, "providerInventory");
    expect(cdf.items[0]).toMatchObject({ kind: "providerInventory", value: { role: "changeDataFeed", revision: { kind: "objectMeta", eTag: "etag-1" } } });

    const remoteLog = normalizeDeltaPage({
      ...inventoryPage,
      items: [{
        ...firstInventory,
        value: {
          ...firstInventory.value,
          revision: { kind: "objectMeta", eTag: null, version: null, contentSha256: "a".repeat(64) },
        },
      }],
      totalItems: "1",
    }, inventoryRequest, "providerInventory");
    expect(remoteLog.items[0]).toMatchObject({ kind: "providerInventory", value: { role: "log", revision: { kind: "objectMeta", contentSha256: "a".repeat(64) } } });
  });

  test("rejects unknown fields, lossy evidence, forged references and inconsistent coverage", () => {
    const malformed = [
      { ...mockDeltaRootWire(), extra: true },
      { ...mockDeltaRootWire(), boundVersion: { ...mockDeltaRootWire().boundVersion, version: 9_007_199_254_740_992 } },
      { ...mockDeltaRootWire(), protocol: { ...mockDeltaRootWire().protocol, minReaderVersion: 3 } },
      { ...mockDeltaRootWire(), actionCoverage: { ...mockDeltaRootWire().actionCoverage, status: "jsonComplete" } },
      { ...mockDeltaRootWire(), capabilities: { ...mockDeltaRootWire().capabilities, query: "maybe" } },
      { ...mockDeltaRootWire(), sections: { ...mockDeltaRootWire().sections, activeFiles: "../../data" } },
    ];
    for (const wire of malformed) expect(() => normalizeDeltaArenaRoot(wire)).toThrow();
    expect(normalizeDeltaArenaRoot({
      ...mockDeltaRootWire(),
      actionCoverage: {
        ...mockDeltaRootWire().actionCoverage,
        status: "logCompactionOccurrencesUnavailable",
        reason: "Compacted JSON covers original commits that are no longer retained.",
      },
    }).actionCoverage.status).toBe("logCompactionOccurrencesUnavailable");

    const request = { parentRef: deltaSections.activeFiles, cursor: null, limit: 100 };
    const page = mockDeltaPageWire(request, "activeFiles");
    const item = page.items[0] as { kind: string; value: Record<string, unknown> };
    expect(() => normalizeDeltaPage({
      ...page,
      items: [{ ...item, value: { ...item.value, fileReference: "delta-file-forged" } }],
    }, request, "activeFiles")).toThrow("reference namespace");
    expect(() => normalizeDeltaPage({
      ...page,
      items: [{ ...item, value: { ...item.value, declaredBytes: 1024 } }],
    }, request, "activeFiles")).toThrow("string");
    const logRequest = { parentRef: deltaSections.logArtifacts, cursor: null, limit: 100 };
    const logPage = mockDeltaPageWire(logRequest, "logArtifacts");
    const rawRequest = { artifactRef: "delta-artifact-0123456789abcdef0123-1", offset: 0, length: 64 };
    expect(() => normalizeDeltaRetainedRawWindow({ ...mockDeltaRetainedRawWire(rawRequest), dataBase64: "***" }, rawRequest)).toThrow("base64");
    expect(() => normalizeDeltaRetainedRawWindow({ ...mockDeltaRetainedRawWire(rawRequest), length: "3" }, rawRequest)).toThrow("length disagrees");
    const beyond = { ...rawRequest, offset: 1_000 };
    expect(normalizeDeltaRetainedRawWindow(mockDeltaRetainedRawWire(beyond), beyond).length).toBe("0");
    const singleRequest = { ...logRequest, limit: 1 };
    expect(() => normalizeDeltaPage({ ...logPage, totalItems: "2" }, singleRequest, "logArtifacts")).toThrow("request or total");
    expect(() => normalizeDeltaPage({ ...logPage, items: [logPage.items[0]], totalItems: "2", nextCursor: "bad/cursor" }, singleRequest, "logArtifacts")).toThrow("cursor");

    const inventoryRequest = { parentRef: deltaSections.providerInventory, cursor: null, limit: 100 };
    const inventoryPage = mockDeltaPageWire(inventoryRequest, "providerInventory");
    const inventoryItem = inventoryPage.items[0] as { kind: string; value: Record<string, unknown> };
    for (const revision of [
      { kind: "objectMeta", eTag: null, version: null, contentSha256: null },
      { kind: "objectMeta", eTag: "etag-1", version: null, contentSha256: null },
    ]) {
      expect(() => normalizeDeltaPage({
        ...inventoryPage,
        items: [{ ...inventoryItem, value: { ...inventoryItem.value, revision } }],
        totalItems: "1",
      }, inventoryRequest, "providerInventory")).toThrow();
    }
    expect(() => normalizeDeltaPage({
      ...inventoryPage,
      items: [{
        ...inventoryItem,
        value: {
          ...inventoryItem.value,
          role: "changeDataFeed",
          revision: { kind: "contentSha256", sha256: "a".repeat(64) },
        },
      }],
      totalItems: "1",
    }, inventoryRequest, "providerInventory")).toThrow("role and revision guard");
  });
});
