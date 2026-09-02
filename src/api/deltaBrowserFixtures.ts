import type { DeltaArenaRoot, DeltaPage, DeltaPageKind, DeltaPageRequest, DeltaTableOverview } from "../types";
import { normalizeDeltaArenaRoot, normalizeDeltaPage } from "./deltaDecode";
import { normalizeOverview } from "./decode";

const NS = "0123456789abcdef0123";
export const deltaSections = {
  logArtifacts: `delta-log-${NS}`,
  actionOccurrences: `delta-actions-${NS}`,
  activeFiles: `delta-active-${NS}`,
  tombstones: `delta-tombstones-${NS}`,
  providerInventory: `delta-inventory-${NS}`,
} as const;
export const mockDeltaFileReference = `delta-file-${NS}-0`;
export const mockDeltaCdfFileReference = `delta-cdf-${NS}-0`;
export function browserDeltaOwnsFileReference(value: string): boolean { return value === mockDeltaFileReference || value === mockDeltaCdfFileReference; }

/** The member this reference names, for a stand-in tab that says so. */
export function browserDeltaMemberIdentity(
  fileReference: string,
): { relativePath: string; format: string } | null {
  if (fileReference === mockDeltaFileReference) {
    return { relativePath: "part-000.parquet", format: "parquet" };
  }
  if (fileReference === mockDeltaCdfFileReference) {
    return { relativePath: "_change_data/cdc-000.parquet", format: "parquet" };
  }
  return null;
}

export function mockDeltaRootWire() {
  return {
    boundVersion: { version: "9007199254740993", logFingerprint: `sha256:${"a".repeat(64)}`, tableId: "table-id", tableName: "orders_delta", createdTimeMs: "1720000000000" },
    protocol: { minReaderVersion: "3", minWriterVersion: "7", readerFeatures: ["deletionVectors"], writerFeatures: ["deletionVectors", "changeDataFeed"], raw: { minReaderVersion: 3 } },
    metadata: { description: "Orders", partitionColumns: ["region"], configuration: [{ key: "delta.enableChangeDataFeed", value: "true" }], schema: { type: "struct", fields: [{ name: "id", dataType: "long", nullable: false, metadata: {} }, { name: "region", dataType: "string", nullable: false, metadata: {} }, { name: "amount", dataType: "decimal(12,2)", nullable: true, metadata: {} }] }, raw: { id: "table-id" } },
    capabilities: { query: "available", deletionVectors: "available", columnMapping: "notPresent", changeDataFeed: "available", catalogManaged: "notPresent" },
    actionCoverage: { status: "checkpointOccurrencesUnavailable", jsonVersions: "2", checkpointArtifacts: "1", reason: "Checkpoint rows are retained as a terminal artifact, not invented as JSON occurrences." },
    sections: deltaSections,
    audit: { retainedBytes: "4096", logArtifacts: "2", actionOccurrences: "2", activeFiles: "1", tombstones: "1", deletionVectors: "1", providerInventoryEntries: "3", providerInventoryBytes: "3072", readOperations: "3", distinctReadPaths: "3", observedReadBytes: "3072", deniedMutations: "0", deniedUnadmittedReads: "0", deniedRevisionDrifts: "0" },
  };
}
export function mockDeltaRoot(): DeltaArenaRoot { return normalizeDeltaArenaRoot(mockDeltaRootWire()); }
export function mockDeltaOverviewWire(sessionId = "mock-delta-session") {
  return { targetKind: "deltaTable", sessionId, sourceName: "orders_delta", sourcePath: "/Users/you/Data/warehouse/analytics.db/orders_delta", sourceRevision: "delta·aaaaaaaaaaaa·version·9007199254740993", fileSize: 4096, modifiedAt: "2026-08-30T00:00:00.000Z", warnings: ["Browser Mock: illustrative Delta evidence only."], sourceAccess: { kind: "local" }, ...mockDeltaRootWire() };
}
export function mockDeltaOverview(sessionId?: string): DeltaTableOverview {
  const overview = normalizeOverview(mockDeltaOverviewWire(sessionId));
  if (overview?.targetKind !== "deltaTable") throw new Error("Browser Mock Delta Overview did not pass production decoder");
  return overview;
}

const ITEMS: Record<DeltaPageKind, unknown[]> = {
  logArtifacts: [{ kind: "logArtifact", value: { reference: `delta-artifact-${NS}-0`, path: "_delta_log/00000000000000000001.json", kind: "jsonCommit", version: "1", observedBytes: "256", sha256: "b".repeat(64), rawEncoding: "utf8" } }, { kind: "logArtifact", value: { reference: `delta-artifact-${NS}-1`, path: "_delta_log/00000000000000000001.checkpoint.parquet", kind: "checkpoint", version: "1", observedBytes: "512", sha256: "c".repeat(64), rawEncoding: "base64" } }],
  actionOccurrences: [{ kind: "actionOccurrence", value: { reference: `delta-action-${NS}-1-0`, version: "1", ordinal: "0", kind: "add", path: "part-000.parquet", logicalFileReference: mockDeltaFileReference, raw: { add: { path: "part-000.parquet" } } } }, { kind: "actionOccurrence", value: { reference: `delta-action-${NS}-1-1`, version: "1", ordinal: "1", kind: "addCdcFile", path: "_change_data/cdc-000.parquet", logicalFileReference: mockDeltaCdfFileReference, raw: { cdc: {} } } }],
  activeFiles: [{ kind: "activeFile", value: { fileReference: mockDeltaFileReference, path: "part-000.parquet", declaredBytes: "1024", modificationTimeMs: "1720000000000", numRecords: "3", partitionValues: { region: "west" }, statistics: { numRecords: 3 }, deletionVector: { storageType: "p", pathOrInlineDv: "dv.bin", offset: "4", sizeInBytes: "64", cardinality: "1", inventoryPath: "dv.bin" } } }],
  tombstones: [{ kind: "tombstone", value: { reference: `delta-tombstone-${NS}-0`, path: "old.parquet", deletionTimestampMs: "1720000000100", dataChange: true, declaredBytes: "800" } }],
  providerInventory: [{ kind: "providerInventory", value: { reference: `delta-inventory-${NS}-0`, path: "_delta_log/00000000000000000001.json", role: "log", observedBytes: "256", revision: { kind: "contentSha256", sha256: "b".repeat(64) } } }, { kind: "providerInventory", value: { reference: `delta-inventory-${NS}-1`, path: "part-000.parquet", role: "data", observedBytes: "1024", revision: { kind: "localFileStamp", modifiedNanos: "1720000000000000000" } } }, { kind: "providerInventory", value: { reference: `delta-inventory-${NS}-2`, path: "dv.bin", role: "deletionVector", observedBytes: "64", revision: { kind: "contentSha256", sha256: "e".repeat(64) } } }],
};

export function mockDeltaPageWire(request: DeltaPageRequest, kind: DeltaPageKind) {
  const all = ITEMS[kind];
  // The Browser stand-in answers an offset the same way the arena does, so a
  // Pager exercised here is the Pager the native seam will serve.
  const start = request.cursor ? all.length : Math.min(request.offset ?? 0, all.length);
  const items = all.slice(start, start + request.limit);
  const next = start + items.length;
  return {
    kind,
    items,
    offset: String(start),
    nextCursor: next < all.length ? `delta-cursor-${NS}-${kind}-${next}` : null,
    totalItems: String(all.length),
  };
}
export function mockDeltaPage(request: DeltaPageRequest, kind: DeltaPageKind): DeltaPage {
  return normalizeDeltaPage(mockDeltaPageWire(request, kind), request, kind);
}
export function mockDeltaRetainedRawWire(request: import("../types").DeltaRetainedRawRequest) { const source = request.artifactRef.endsWith("-0") ? new TextEncoder().encode('{"add":{}}') : Uint8Array.from([80,65,82,49]); const offset = Math.min(request.offset, source.length); const bytes = source.slice(offset, offset + request.length); let binary = ""; for (const byte of bytes) binary += String.fromCharCode(byte); return { artifactReference: request.artifactRef, sourceEncoding: request.artifactRef.endsWith("-0") ? "utf8" : "base64", offset: String(offset), length: String(bytes.length), totalBytes: String(source.length), dataBase64: btoa(binary) }; }
