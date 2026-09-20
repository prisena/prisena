import type {
  IcebergPage,
  IcebergPageRequest,
  IcebergQueryAvailability,
  IcebergRetainedValueRequest,
  IcebergRetainedValueWindow,
  IcebergRevisionRoot,
  IcebergTableOverview,
} from "../types";
import {
  normalizeIcebergPage,
  normalizeIcebergRetainedValueWindow,
  normalizeIcebergRevisionRoot,
} from "./icebergDecode";
import { normalizeOverview } from "./decode";

const NAMESPACE = "iceberg-0123456789abcdef01234567";
export const mockIcebergManifestRef = `${NAMESPACE}:manifest:0`;
export const mockIcebergParquetFileRef = `${NAMESPACE}:identity:0:file`;
export const mockIcebergOrcFileRef = `${NAMESPACE}:identity:1:file`;
export const mockIcebergAvroFileRef = `${NAMESPACE}:identity:2:file`;

const query: IcebergQueryAvailability = {
  status: "disabled",
  code: "icebergNonParquetQueryUnsupported",
  reason: "This illustrative Snapshot has active ORC and Avro members, so whole-table Query is unavailable.",
};

const availableQuery: IcebergQueryAvailability = {
  status: "available",
  providerRevision: "1203f2c43166fbc3c0b28114aaec8a927e2a706e",
  workspaceDatafusion: "54.1.0",
  exactSnapshot: true,
  positionDeletes: true,
  equalityDeletes: true,
} as const;

const boundSnapshot = {
  metadataSha256: "a".repeat(64),
  tableUuid: "2fca6d88-3f5c-4c6e-93f7-57fa7f26ba93",
  reference: "main",
  snapshotId: "9007199254740993",
  parentSnapshotId: null,
  sequenceNumber: "9007199254740995",
  timestampMs: "1720000000000",
  schemaId: 7,
  manifestListLocation: "/Users/you/Data/warehouse/analytics.db/orders_iceberg/metadata/snapshot.avro",
  operation: "append",
  summaryEntries: "2",
};

export function mockIcebergOverviewWire(sessionId = "mock-iceberg-session") {
  return {
    targetKind: "icebergTable",
    sessionId,
    sourceName: "orders_iceberg",
    sourcePath: "/Users/you/Data/warehouse/analytics.db/orders_iceberg/metadata/00001.metadata.json",
    sourceRevision: "iceberg·aaaaaaaaaaaa·snapshot·9007199254740993",
    fileSize: 4096,
    modifiedAt: "2026-08-30T00:00:00.000Z",
    warnings: ["Browser Mock: illustrative Iceberg evidence only."],
    sourceAccess: { kind: "local" },
    formatVersion: 2,
    metadataLocation: "/Users/you/Data/warehouse/analytics.db/orders_iceberg/metadata/00001.metadata.json",
    tableLocation: "/Users/you/Data/warehouse/analytics.db/orders_iceberg",
    boundSnapshot,
    manifestOccurrences: "1",
    manifestArtifacts: "1",
    manifestEntries: "3",
    fileIdentities: "3",
    activeDataFiles: "2",
    activeDeleteFiles: "1",
    query,
  };
}

export function mockIcebergOverview(sessionId?: string): IcebergTableOverview {
  const overview = normalizeOverview(mockIcebergOverviewWire(sessionId));
  if (overview?.targetKind !== "icebergTable") {
    throw new Error("Browser Mock Iceberg Overview did not pass the production decoder");
  }
  return overview;
}

/** An explicit all-Parquet Browser variant for exercising the available Query contract. */
export function mockQueryableIcebergOverview(
  sessionId = "mock-queryable-iceberg-session",
): IcebergTableOverview {
  const overview = normalizeOverview({
    ...mockIcebergOverviewWire(sessionId),
    sourceName: "orders_iceberg_all_parquet",
    sourcePath: "/Users/you/Data/warehouse/analytics.db/orders_iceberg_all_parquet/metadata/00001.metadata.json",
    metadataLocation: "/Users/you/Data/warehouse/analytics.db/orders_iceberg_all_parquet/metadata/00001.metadata.json",
    tableLocation: "/Users/you/Data/warehouse/analytics.db/orders_iceberg_all_parquet",
    manifestEntries: "1",
    fileIdentities: "1",
    activeDataFiles: "1",
    activeDeleteFiles: "0",
    query: availableQuery,
  });
  if (overview?.targetKind !== "icebergTable" || overview.query.status !== "available") {
    throw new Error("Browser Mock queryable Iceberg Overview did not pass the production decoder");
  }
  return overview;
}

export function mockIcebergRootWire(
  queryAvailability: IcebergQueryAvailability = query,
  allParquet = false,
) {
  const counts = {
    snapshotSummary: "2",
    schemaFields: "2",
    partitionSpecs: "1",
    sortOrders: "1",
    manifestOccurrences: "1",
    manifestArtifacts: "1",
    manifestEntries: allParquet ? "1" : "3",
    fileIdentities: allParquet ? "1" : "3",
    retainedValues: "3",
  } as const;
  return {
    boundSnapshot,
    selectedSchema: { schemaId: 7, fieldCount: "2", identifierFieldCount: "1" },
    partitionSpecCount: "1",
    sortOrderCount: "1",
    sections: Object.entries(counts).map(([kind, count]) => ({ kind, count })),
    retainedValueCount: "3",
    query: queryAvailability,
  };
}

export function mockIcebergRoot(
  queryAvailability: IcebergQueryAvailability = query,
  allParquet = false,
): IcebergRevisionRoot {
  return normalizeIcebergRevisionRoot(mockIcebergRootWire(queryAvailability, allParquet));
}

function makeRawItems() {
  return {
  snapshotSummary: [
    { kind: "snapshotSummary", key: "operation", value: "append" },
    { kind: "snapshotSummary", key: "added-data-files", value: "2" },
  ],
  schemaFields: [
    {
      kind: "schemaField",
      fieldId: 1,
      name: "id",
      required: true,
      fieldType: "long",
      doc: null,
      identifier: true,
    },
    {
      kind: "schemaField",
      fieldId: 2,
      name: "region",
      required: false,
      fieldType: "string",
      doc: null,
      identifier: false,
    },
  ],
  partitionSpecs: [{
    kind: "partitionSpec",
    specId: 5,
    isDefault: true,
    fields: [{ sourceId: 2, fieldId: 1000, name: "region", transform: "identity" }],
  }],
  sortOrders: [{
    kind: "sortOrder",
    orderId: "3",
    isDefault: true,
    fields: [{
      sourceId: 1,
      transform: "identity",
      direction: "asc",
      nullOrder: "nulls-first",
    }],
  }],
  manifestOccurrences: [{
    kind: "manifestOccurrence",
    occurrenceRef: `${NAMESPACE}:manifest-occurrence:0`,
    ordinal: "0",
    manifestRef: mockIcebergManifestRef,
    manifestLocation: "/Users/you/Data/warehouse/analytics.db/orders_iceberg/metadata/data-manifest.avro",
    manifestLength: "512",
    partitionSpecId: 5,
    content: "data",
    sequenceNumber: "9007199254740995",
    minSequenceNumber: "9007199254740995",
    addedSnapshotId: "9007199254740993",
    addedFilesCount: "3",
    existingFilesCount: "0",
    deletedFilesCount: "0",
    addedRowsCount: "8",
    existingRowsCount: "0",
    deletedRowsCount: "0",
    partitions: [],
  }],
  manifestArtifacts: [{
    kind: "manifestArtifact",
    manifestRef: mockIcebergManifestRef,
    manifestLocation: "/Users/you/Data/warehouse/analytics.db/orders_iceberg/metadata/data-manifest.avro",
    sha256: "b".repeat(64),
    byteLength: "512",
    schemaId: 7,
    partitionSpecId: 5,
    content: "data",
    entryCount: "3",
    retainedValueRef: `${NAMESPACE}:retained-value:2`,
  }],
  manifestEntries: [
    manifestEntry(0, "data", "parquet", `${NAMESPACE}:identity:0`),
    manifestEntry(1, "equalityDeletes", "orc", `${NAMESPACE}:identity:1`),
    manifestEntry(2, "data", "avro", `${NAMESPACE}:identity:2`),
  ],
  fileIdentities: [
    fileIdentity(0, "data", "parquet", mockIcebergParquetFileRef),
    fileIdentity(1, "equalityDeletes", "orc", mockIcebergOrcFileRef),
    fileIdentity(2, "data", "avro", mockIcebergAvroFileRef),
  ],
  retainedValues: [0, 1, 2].map((ordinal) => ({
    kind: "retainedValue",
    valueRef: `${NAMESPACE}:retained-value:${ordinal}`,
    label: ["metadata JSON", "manifest list Avro", "Manifest 0 Avro"][ordinal],
    mediaType: ordinal === 0 ? "application/json" : "application/avro",
    byteLength: String(128 + ordinal),
    sha256: String.fromCharCode(99 + ordinal).repeat(64),
  })),
  } satisfies Record<IcebergPageRequest["kind"], unknown[]>;
}

let cachedRawItems: ReturnType<typeof makeRawItems> | null = null;
const rawItems = (): ReturnType<typeof makeRawItems> => cachedRawItems ??= makeRawItems();

function manifestEntry(
  ordinal: number,
  content: "data" | "equalityDeletes",
  fileFormat: "parquet" | "orc" | "avro",
  fileIdentityRef: string,
) {
  return {
    kind: "manifestEntry",
    entryRef: `${NAMESPACE}:entry:${ordinal}`,
    manifestRef: mockIcebergManifestRef,
    ordinal: String(ordinal),
    status: "added",
    snapshotId: boundSnapshot.snapshotId,
    sequenceNumber: boundSnapshot.sequenceNumber,
    fileSequenceNumber: boundSnapshot.sequenceNumber,
    fileIdentityRef,
    content,
    fileFormat,
    recordCount: "3",
    fileSizeInBytes: "1024",
    partition: [{ fieldId: 1000, name: "region", value: { kind: "text", value: "west" } }],
    metrics: {
      columnSizes: [],
      valueCounts: [],
      nullValueCounts: [],
      nanValueCounts: [],
      lowerBounds: [],
      upperBounds: [],
      splitOffsets: [],
      equalityIds: content === "equalityDeletes" ? [1] : [],
      sortOrderId: 3,
    },
  };
}

function fileIdentity(
  ordinal: number,
  content: "data" | "equalityDeletes",
  fileFormat: "parquet" | "orc" | "avro",
  fileRef: string,
) {
  return {
    kind: "fileIdentity",
    fileIdentityRef: `${NAMESPACE}:identity:${ordinal}`,
    fileRef,
    location: `/Users/you/Data/warehouse/analytics.db/orders_iceberg/data/member-${ordinal}.${fileFormat}`,
    content,
    fileFormat,
    membership: "active",
    liveOccurrences: "1",
    deletedOccurrences: "0",
    recordCount: "3",
    fileSizeInBytes: "1024",
    referencedDataFile: null,
    contentOffset: null,
    contentSizeInBytes: null,
  };
}

export function mockIcebergPageWire(request: IcebergPageRequest, allParquet = false) {
  const all = request.kind === "manifestEntries" && request.parentRef !== mockIcebergManifestRef
    ? []
    : queryVariantItems(request.kind, allParquet);
  const start = Math.min(request.offset, all.length);
  const items = all.slice(start, start + request.limit);
  const next = start + items.length;
  return {
    kind: request.kind,
    parentRef: request.parentRef,
    offset: String(start),
    nextOffset: next < all.length ? String(next) : null,
    total: String(all.length),
    items,
  };
}

export function mockIcebergPage(request: IcebergPageRequest, allParquet = false): IcebergPage {
  return normalizeIcebergPage(mockIcebergPageWire(request, allParquet), request);
}

function queryVariantItems(
  kind: IcebergPageRequest["kind"],
  allParquet: boolean,
): unknown[] {
  const items = rawItems()[kind];
  if (!allParquet) return items;
  if (kind === "manifestEntries" || kind === "fileIdentities") return items.slice(0, 1);
  if (kind === "manifestArtifacts") {
    return items.map((item) => ({ ...item, entryCount: "1" }));
  }
  if (kind === "manifestOccurrences") {
    return items.map((item) => ({
      ...item,
      addedFilesCount: "1",
      addedRowsCount: "3",
    }));
  }
  if (kind === "snapshotSummary") {
    return items.map((item) => (
      (item as { key?: string }).key === "added-data-files"
        ? { ...item, value: "1" }
        : item
    ));
  }
  return items;
}

export function mockIcebergRetainedValueWire(request: IcebergRetainedValueRequest) {
  const bytes = new TextEncoder().encode(
    request.valueRef.endsWith(":0") ? JSON.stringify(mockIcebergOverviewWire()) : "Obj\u0001mock",
  );
  const start = Math.min(request.offset, bytes.length);
  const end = Math.min(bytes.length, start + request.length);
  return {
    valueRef: request.valueRef,
    label: request.valueRef.endsWith(":0") ? "metadata JSON" : "retained Avro",
    mediaType: request.valueRef.endsWith(":0") ? "application/json" : "application/avro",
    offset: String(start),
    nextOffset: end < bytes.length ? String(end) : null,
    totalBytes: String(bytes.length),
    bytesBase64: encodeBase64(bytes.slice(start, end)),
  };
}

export function mockIcebergRetainedValue(
  request: IcebergRetainedValueRequest,
): IcebergRetainedValueWindow {
  return normalizeIcebergRetainedValueWindow(mockIcebergRetainedValueWire(request), request);
}

/** The member this reference names, for a stand-in tab that says so. */
export function browserIcebergMemberIdentity(
  fileRef: string,
): { relativePath: string; format: string } | null {
  const ordinal = [
    mockIcebergParquetFileRef,
    mockIcebergOrcFileRef,
    mockIcebergAvroFileRef,
  ].indexOf(fileRef);
  if (ordinal < 0) return null;
  const format = ["parquet", "orc", "avro"][ordinal]!;
  return { relativePath: `data/member-${ordinal}.${format}`, format };
}

export function browserIcebergOwnsFileReference(reference: string): boolean {
  return [
    mockIcebergParquetFileRef,
    mockIcebergOrcFileRef,
    mockIcebergAvroFileRef,
  ].includes(reference);
}

function encodeBase64(bytes: Uint8Array): string {
  let binary = "";
  for (const byte of bytes) binary += String.fromCharCode(byte);
  return btoa(binary);
}
