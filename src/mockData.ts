import type {
  ArrowBatchSummary,
  ColumnChunk,
  FileOverview,
  PaimonDataFileFormat,
  PaimonManifest,
  PaimonManifestEntry,
  PaimonResourceVector,
  PaimonTableOverview,
  ParquetFileOverview,
  PlanArtifact,
  PlanEvidence,
  PlanProjectionNode,
  InspectionDataPreview,
  ParquetPage,
  ParquetPageDetail,
  ParquetPreviewScope,
  QueryResult,
  RowGroup,
  SchemaField,
  WorkspaceEntry,
  WorkspaceRoot,
  DataTypeFamily,
} from "./types";
import { defaultQueryForSchema } from "./queryDraftBase";
import { BUILD_FORMAT_DELTA, BUILD_FORMAT_HUDI, BUILD_FORMAT_ICEBERG } from "./buildSelection";
import { mockIcebergOverview } from "./api/icebergBrowserFixtures";
import { mockDeltaOverview } from "./api/deltaBrowserFixtures";
import { mockHudiOverview } from "./api/hudiBrowserFixtures";
import {
  mockAvroOverview,
  mockCsvOverview,
  mockOrcOverview,
  mockPaimonOrcFileReference,
} from "./api/formatBrowserFixtures";

export function makeMockPaimonResourceVector(
  overrides: Partial<PaimonResourceVector> = {},
): PaimonResourceVector {
  return {
    currentRevisionRetainedBytes: 0,
    dataFileIdentityReferences: 0,
    partitionIdentities: 0,
    bucketCoordinates: 0,
    indexEntryOccurrences: 0,
    deletionVectorDeclarations: 0,
    artifactReferences: 0,
    historyRetainedBytes: 0,
    historyRawRootBytes: 0,
    historyBranches: 0,
    historySnapshots: 0,
    historySchemas: 0,
    historyTags: 0,
    historyGapIntervals: 0,
    historySelectorReferences: 0,
    remoteClosureRetainedBytes: 0,
    positiveObjectRevisions: 0,
    negativeObservations: 0,
    closureMembers: 0,
    physicalStructureRetainedBytes: 0,
    orcNormalizedRecords: 0,
    avroBlocks: 0,
    ...overrides,
  };
}

/** One browser-only Paimon Parquet child, shared by identity and structure fixtures. */
export const mockPaimonParquetIdentity = {
  fileName: "region=east/bucket-0/data-browser-east-0.parquet",
  fileSize: 81_920,
  physicalRecords: 1_420,
} as const;

const schema: SchemaField[] = [
  {
    id: "vendor_id",
    name: "vendor_id",
    logicalType: "Int32",
    logicalTypeFamily: "number",
    physicalType: "INT32",
    physicalTypeFamily: "number",
    repetition: "REQUIRED",
    fieldId: 1,
  },
  {
    id: "pickup_at",
    name: "pickup_at",
    logicalType: "Timestamp(Microsecond, UTC)",
    logicalTypeFamily: "temporal",
    physicalType: "INT64",
    physicalTypeFamily: "number",
    repetition: "REQUIRED",
    fieldId: 2,
  },
  {
    id: "dropoff_at",
    name: "dropoff_at",
    logicalType: "Timestamp(Microsecond, UTC)",
    logicalTypeFamily: "temporal",
    physicalType: "INT64",
    physicalTypeFamily: "number",
    repetition: "OPTIONAL",
    fieldId: 3,
  },
  {
    id: "passenger_count",
    name: "passenger_count",
    logicalType: "Int32",
    logicalTypeFamily: "number",
    physicalType: "INT32",
    physicalTypeFamily: "number",
    repetition: "OPTIONAL",
    fieldId: 4,
  },
  {
    id: "trip_distance",
    name: "trip_distance",
    logicalType: "Float64",
    logicalTypeFamily: "number",
    physicalType: "DOUBLE",
    physicalTypeFamily: "number",
    repetition: "REQUIRED",
    fieldId: 5,
  },
  {
    id: "fare_amount",
    name: "fare_amount",
    logicalType: "Decimal128(12, 2)",
    logicalTypeFamily: "number",
    physicalType: "FIXED_LEN_BYTE_ARRAY(6)",
    physicalTypeFamily: "binary",
    repetition: "REQUIRED",
    fieldId: 6,
  },
  {
    id: "payment",
    name: "payment",
    logicalType: "Struct",
    logicalTypeFamily: "nested",
    physicalType: "GROUP",
    physicalTypeFamily: "nested",
    repetition: "OPTIONAL",
    fieldId: 7,
    children: [
      {
        id: "payment.type",
        name: "type",
        logicalType: "Dictionary(Int8, Utf8)",
        logicalTypeFamily: "text",
        physicalType: "BYTE_ARRAY",
        physicalTypeFamily: "binary",
        repetition: "REQUIRED",
        fieldId: 8,
      },
      {
        id: "payment.tip_amount",
        name: "tip_amount",
        logicalType: "Decimal128(10, 2)",
        logicalTypeFamily: "number",
        physicalType: "FIXED_LEN_BYTE_ARRAY(5)",
        physicalTypeFamily: "binary",
        repetition: "OPTIONAL",
        fieldId: 9,
      },
    ],
  },
  {
    id: "pickup_location",
    name: "pickup_location",
    logicalType: "Struct",
    logicalTypeFamily: "nested",
    physicalType: "GROUP",
    physicalTypeFamily: "nested",
    repetition: "REQUIRED",
    fieldId: 10,
    children: [
      {
        id: "pickup_location.zone_id",
        name: "zone_id",
        logicalType: "Int16",
        logicalTypeFamily: "number",
        physicalType: "INT32",
        physicalTypeFamily: "number",
        repetition: "REQUIRED",
        fieldId: 11,
      },
      {
        id: "pickup_location.borough",
        name: "borough",
        logicalType: "Utf8",
        logicalTypeFamily: "text",
        physicalType: "BYTE_ARRAY",
        physicalTypeFamily: "binary",
        repetition: "OPTIONAL",
        fieldId: 12,
      },
    ],
  },
  {
    id: "route_segments",
    name: "route_segments",
    logicalType: "List<Utf8>",
    logicalTypeFamily: "nested",
    physicalType: "GROUP",
    physicalTypeFamily: "nested",
    repetition: "OPTIONAL",
    fieldId: 13,
    children: [
      {
        id: "route_segments.list.element",
        name: "element",
        logicalType: "Utf8",
        logicalTypeFamily: "text",
        physicalType: "BYTE_ARRAY",
        physicalTypeFamily: "binary",
        repetition: "REPEATED",
        fieldId: 14,
      },
    ],
  },
  {
    id: "trip_id",
    name: "trip_id",
    logicalType: "UInt64",
    logicalTypeFamily: "number",
    physicalType: "INT64",
    physicalTypeFamily: "number",
    repetition: "REQUIRED",
    fieldId: 15,
  },
];

const paimonParquetSchema: SchemaField[] = [
  {
    id: "vendor_id",
    name: "vendor_id",
    logicalType: "Int32",
    logicalTypeFamily: "number",
    physicalType: "INT32",
    physicalTypeFamily: "number",
    repetition: "REQUIRED",
    fieldId: 0,
  },
  {
    id: "trip_id",
    name: "trip_id",
    logicalType: "UInt64",
    logicalTypeFamily: "number",
    physicalType: "INT64",
    physicalTypeFamily: "number",
    repetition: "REQUIRED",
    fieldId: 1,
  },
  {
    id: "pickup_at",
    name: "pickup_at",
    logicalType: "Timestamp(Microsecond)",
    logicalTypeFamily: "temporal",
    physicalType: "INT64",
    physicalTypeFamily: "number",
    repetition: "OPTIONAL",
    fieldId: 2,
  },
  {
    id: "passengers",
    name: "passengers",
    logicalType: "Int32",
    logicalTypeFamily: "number",
    physicalType: "INT32",
    physicalTypeFamily: "number",
    repetition: "OPTIONAL",
    fieldId: 3,
  },
  {
    id: "fare_amount",
    name: "fare_amount",
    logicalType: "Decimal128(10, 2)",
    logicalTypeFamily: "number",
    physicalType: "FIXED_LEN_BYTE_ARRAY(5)",
    physicalTypeFamily: "binary",
    repetition: "OPTIONAL",
    fieldId: 4,
  },
  {
    id: "payment_type",
    name: "payment_type",
    logicalType: "Utf8",
    logicalTypeFamily: "text",
    physicalType: "BYTE_ARRAY",
    physicalTypeFamily: "binary",
    repetition: "OPTIONAL",
    fieldId: 5,
  },
];

export const mockOverview: ParquetFileOverview = {
  targetKind: "parquetFile",
  sessionId: "session_local_01",
  sourceName: "yellow_tripdata_2025-01.parquet",
  sourcePath: "/Users/you/Data/yellow_tripdata_2025-01.parquet",
  sourceRevision: "rev · 8f2a:35c1",
  sourceAccess: { kind: "local" },
  fileSize: 9_842_319_221,
  parquetVersion: "2.6",
  createdBy: "parquet-rs 57.0.0",
  rowCount: 128_420_916,
  rowGroupCount: 320,
  leafColumnCount: 12,
  compressedBytes: 9_812_007_381,
  uncompressedBytes: 31_486_003_120,
  footerBytes: 482_116,
  modifiedAt: "2026-07-28 18:42:11",
  codecSummary: ["ZSTD", "RLE_DICTIONARY"],
  hasColumnIndex: true,
  hasOffsetIndex: true,
  hasBloomFilter: false,
  schema,
  warnings: ["Bloom filters are not present in 12/12 leaf columns"],
};

export const mockPaimonParquetOverview: ParquetFileOverview = {
  targetKind: "parquetFile",
  sessionId: "session_paimon_data_file_01",
  sourceName: mockPaimonParquetIdentity.fileName,
  sourcePath: `/Users/you/Data/warehouse/analytics.db/trips_by_vendor/${mockPaimonParquetIdentity.fileName}`,
  sourceRevision: "paimon-data-file-identity-browser-0",
  sourceAccess: { kind: "local" },
  fileSize: mockPaimonParquetIdentity.fileSize,
  parquetVersion: "2.6",
  createdBy: "paimon-browser-fixture",
  rowCount: mockPaimonParquetIdentity.physicalRecords,
  rowGroupCount: 1,
  leafColumnCount: 6,
  compressedBytes: 69_632,
  uncompressedBytes: 183_296,
  footerBytes: 2_048,
  modifiedAt: "2026-08-05 09:41:22",
  codecSummary: ["ZSTD", "PLAIN", "RLE"],
  hasColumnIndex: true,
  hasOffsetIndex: true,
  hasBloomFilter: false,
  schema: paimonParquetSchema,
  warnings: ["Browser preview uses one coherent illustrative Paimon Parquet child."],
};

export const mockRemoteOverview: ParquetFileOverview = {
  ...mockOverview,
  sessionId: "session_remote_01",
  sourceName: "remote_orders.parquet",
  sourcePath: "s3://mock/mount.mock.warehouse/remote_orders.parquet",
  sourceRevision: "remote · version-mock-01",
  sourceAccess: {
    kind: "remote",
    connectionId: "connection.mock",
    connectionName: "Mock S3",
    connectionRevision: "revision.mock.1",
    transport: "httpsSystemTrust",
    guardStrength: "versionQualified",
    revisionFingerprint: "mock-revision-fingerprint",
    httpWarning: false,
    targetRevisionId: "version-mock-01",
  },
};

/** Browser-only discovery fixture. IDs are intentionally unrelated to paths. */
// ---------------------------------------------------------------------------
// Paimon Table Format Target
//
// The browser preview has no filesystem, so this stands in for one small
// primary-key table. It is illustrative, and every payload it produces carries
// the same `browserMock` evidence origin the Parquet mock uses, so no reader
// can mistake it for something a native read produced.
// ---------------------------------------------------------------------------

export const mockPaimonOverview: PaimonTableOverview = {
  targetKind: "paimonTable",
  sessionId: "session_paimon_01",
  sourceName: "trips_by_vendor",
  sourcePath: "/Users/you/Data/warehouse/analytics.db/trips_by_vendor",
  sourceRevision: "main@snapshot-4·schema-1",
  fileSize: 5_242_880,
  modifiedAt: "2026-08-05T09:41:22.000Z",
  warnings: [
    "Browser preview shows an illustrative Paimon table. The bound snapshot is immutable, so a concurrent writer committing a new snapshot does not invalidate this session; expiring the bound snapshot does.",
  ],
  branch: "main",
  snapshotId: 4,
  schemaId: 1,
  snapshotVersion: 3,
  commitKind: "COMPACT",
  commitUser: "89e9b073-73b7-499b-84ee-44ef34b261cf",
  commitIdentifier: 9_223_372_036_854_775_807,
  totalRecordCount: 148_320,
  deltaRecordCount: 2_140,
  changelogRecordCount: 0,
  manifestCount: 3,
  manifestEntryCount: 9,
  // The native overview reports the merged active-identity count, not Manifest
  // entry occurrences or every retained inactive/conflicting identity.
  dataFileCount: 2,
  primaryKeys: ["vendor_id", "trip_id"],
  partitionKeys: [],
  fields: [
    { id: 0, name: "vendor_id", dataType: "INT NOT NULL", typeFamily: "number", nullable: false, primaryKey: true, partitionKey: false },
    { id: 1, name: "trip_id", dataType: "BIGINT NOT NULL", typeFamily: "number", nullable: false, primaryKey: true, partitionKey: false },
    { id: 2, name: "pickup_at", dataType: "TIMESTAMP(6)", typeFamily: "temporal", nullable: true, primaryKey: false, partitionKey: false },
    { id: 3, name: "passengers", dataType: "INT", typeFamily: "number", nullable: true, primaryKey: false, partitionKey: false },
    { id: 4, name: "fare_amount", dataType: "DECIMAL(10, 2)", typeFamily: "number", nullable: true, primaryKey: false, partitionKey: false },
    { id: 5, name: "payment_type", dataType: "STRING", typeFamily: "text", nullable: true, description: "Added by ALTER TABLE", primaryKey: false, partitionKey: false },
  ],
  options: [
    { key: "bucket", value: "4" },
    { key: "changelog-producer", value: "none" },
    { key: "deletion-vectors.enabled", value: "true" },
    { key: "file.format", value: "parquet" },
    { key: "merge-engine", value: "deduplicate" },
  ],
  snapshotJson: `{
  "version" : 3,
  "id" : 4,
  "schemaId" : 1,
  "baseManifestList" : "manifest-list-6f1c2a44-9d13-4f0a-8a9e-7c2f1b3d5e60-0",
  "baseManifestListSize" : 1284,
  "deltaManifestList" : "manifest-list-6f1c2a44-9d13-4f0a-8a9e-7c2f1b3d5e60-1",
  "deltaManifestListSize" : 986,
  "changelogManifestList" : null,
  "indexManifest" : "index-manifest-3b7e8c10-52a4-4d99-b6f1-0e8a4c9d2371-0",
  "commitUser" : "89e9b073-73b7-499b-84ee-44ef34b261cf",
  "commitIdentifier" : 9223372036854775807,
  "commitKind" : "COMPACT",
  "timeMillis" : 1785922882000,
  "logOffsets" : { },
  "totalRecordCount" : 148320,
  "deltaRecordCount" : 2140,
  "changelogRecordCount" : 0,
  "nextRowId" : 0
}`,
  schemaJson: `{
  "id" : 1,
  "fields" : [ {
    "id" : 0,
    "name" : "vendor_id",
    "type" : "INT NOT NULL"
  }, {
    "id" : 1,
    "name" : "trip_id",
    "type" : "BIGINT NOT NULL"
  }, {
    "id" : 2,
    "name" : "pickup_at",
    "type" : "TIMESTAMP(6)"
  }, {
    "id" : 3,
    "name" : "passengers",
    "type" : "INT"
  }, {
    "id" : 4,
    "name" : "fare_amount",
    "type" : "DECIMAL(10, 2)"
  }, {
    "id" : 5,
    "name" : "payment_type",
    "type" : "STRING"
  } ],
  "partitionKeys" : [ ],
  "primaryKeys" : [ "vendor_id", "trip_id" ],
  "options" : {
    "bucket" : "4",
    "deletion-vectors.enabled" : "true"
  }
}`,
  containment: {
    status: "clean",
    validatedEntries: 9,
    validatedBytes: 5_296,
    truncatedRejections: false,
    rejections: [],
  },
  query: { status: "enabled" },
};

export const mockPaimonManifests: PaimonManifest[] = [
  {
    reference: "mf-0",
    fileName: "manifest-ba2b3a73-84c8-4278-9683-4e9e80182636-0",
    role: "base",
    declaredFileSize: 2_128,
    observedFileSize: 2_128,
    numAddedFiles: 5,
    numDeletedFiles: 0,
    schemaId: 1,
    version: 2,
    minBucket: 0,
    maxBucket: 3,
    minLevel: 0,
    maxLevel: 5,
    entryCount: 5,
    entries: { status: "decoded" },
  },
  {
    reference: "mf-1",
    fileName: "manifest-de46fe8a-4e6b-4fbf-ad37-b542c2d09212-0",
    role: "delta",
    declaredFileSize: 1_064,
    observedFileSize: 1_064,
    numAddedFiles: 2,
    numDeletedFiles: 2,
    schemaId: 1,
    version: 2,
    minBucket: 0,
    maxBucket: 1,
    minLevel: 0,
    maxLevel: 0,
    entryCount: 4,
    entries: { status: "decoded" },
  },
  {
    reference: "mf-2",
    fileName: "index-manifest-3b7e8c10-52a4-4d99-b6f1-0e8a4c9d2371-0",
    role: "index",
    observedFileSize: 512,
    entryCount: 2,
    entries: { status: "decoded" },
  },
];

const MOCK_PAIMON_ENTRIES: Record<string, PaimonManifestEntry[]> = {
  "mf-0": [
    mockPaimonEntry(0, { bucket: 0, level: 5, rowCount: 96_400, fileSize: 3_145_728 }),
    mockPaimonEntry(1, { bucket: 1, level: 5, rowCount: 31_780, fileSize: 1_048_576 }),
    mockPaimonEntry(2, { bucket: 2, level: 0, rowCount: 12_060, fileSize: 655_360, deleteRowCount: 340 }),
    mockPaimonEntry(3, { bucket: 3, level: 0, rowCount: 6_080, fileSize: 327_680 }),
    // The visual-development adapter does not fabricate native ORC bytes or
    // structure evidence. Real local and contained-remote Sessions do expose
    // this child through their walk-minted File Reference.
    mockPaimonEntry(4, {
      bucket: 3,
      level: 0,
      rowCount: 2_000,
      fileSize: 65_536,
      format: "orc",
    }),
  ],
  "mf-1": [
    mockPaimonEntry(0, { bucket: 0, level: 0, rowCount: 1_420, fileSize: 81_920 }),
    mockPaimonEntry(1, { bucket: 1, level: 0, rowCount: 720, fileSize: 40_960 }),
    mockPaimonEntry(2, { bucket: 0, level: 0, rowCount: 980, fileSize: 57_344, kind: "delete" }),
    mockPaimonEntry(3, { bucket: 1, level: 0, rowCount: 460, fileSize: 32_768, kind: "delete" }),
  ],
  "mf-2": [],
};

function mockPaimonEntry(
  ordinal: number,
  overrides: {
    bucket: number;
    level: number;
    rowCount: number;
    fileSize: number;
    deleteRowCount?: number;
    kind?: string;
    format?: PaimonDataFileFormat;
  },
): PaimonManifestEntry {
  const format = overrides.format ?? "parquet";
  const suffix = `${ordinal}${overrides.bucket}`.padStart(4, "0");
  return {
    ordinal,
    kind: overrides.kind ?? "add",
    bucket: overrides.bucket,
    totalBuckets: 4,
    level: overrides.level,
    fileName: `data-7c1e9a${suffix}-4b2d-4e77-9f31-2a6c8d40b1${suffix}-0.${format}`,
    fileFormat: format,
    fileSize: overrides.fileSize,
    rowCount: overrides.rowCount,
    deleteRowCount: overrides.deleteRowCount,
    minSequenceNumber: ordinal * 1_000,
    maxSequenceNumber: ordinal * 1_000 + 999,
    schemaId: 1,
    creationTime: "2026-08-05T09:41:22.000Z",
    embeddedIndexBytes: format === "parquet" ? 96 : undefined,
    extraFiles: [],
    partitionBinaryRow: "",
    partitionBytes: 0,
    minKeyBytes: 16,
    maxKeyBytes: 16,
    retainedValueReference: `rv-${ordinal}${overrides.bucket}`,
    nativeEntryBytes: 384,
    nativeEntryPreviewHex: "7b225f4b494e44223a307d",
    nativeEntryPreviewTruncated: true,
    drillIn: format === "parquet"
      ? { status: "available", fileReference: `df-${ordinal}${overrides.bucket}` }
      : {
          status: "notImplemented",
          reason: "Browser preview does not fabricate native ORC structure evidence; use a native Session.",
        },
  };
}

export function makeMockPaimonEntries(manifest: string): PaimonManifestEntry[] {
  return MOCK_PAIMON_ENTRIES[manifest] ?? [];
}

/** Every File Reference the mock walk minted, so a forged one still fails. */
export const mockPaimonFileReferences: ReadonlySet<string> = new Set(
  [
    ...Object.values(MOCK_PAIMON_ENTRIES)
      .flat()
      .flatMap((entry) => (
        entry.drillIn.status === "available" ? [entry.drillIn.fileReference] : []
      )),
    mockPaimonOrcFileReference,
  ],
);

export const mockWorkspaceRoot: WorkspaceRoot = {
  kind: "localDirectory",
  rootId: "mock-root-7dd4",
  displayName: "Data",
  displayPath: "/Users/you/Data",
};

// Derived rather than restated, so an Explorer entry's relative path can never
// drift from the absolute sourcePath a Session opened from it reports — the
// same invariant the native layer holds by construction.
const relativeToRoot = (sourcePath: string): string => sourcePath.slice(
  mockWorkspaceRoot.displayPath.length + 1,
);
const mockPaimonRelativePath = relativeToRoot(mockPaimonOverview.sourcePath);
const mockIcebergOverviewTemplate = BUILD_FORMAT_ICEBERG ? mockIcebergOverview() : null;
const mockDeltaOverviewTemplate = BUILD_FORMAT_DELTA ? mockDeltaOverview() : null;
const mockHudiOverviewTemplate = BUILD_FORMAT_HUDI ? mockHudiOverview() : null;
const mockIcebergRelativePath = mockIcebergOverviewTemplate === null ? "" : relativeToRoot(mockIcebergOverviewTemplate.sourcePath);
const mockDeltaRelativePath = mockDeltaOverviewTemplate === null ? "" : relativeToRoot(mockDeltaOverviewTemplate.sourcePath);
const mockHudiRelativePath = mockHudiOverviewTemplate === null ? "" : relativeToRoot(mockHudiOverviewTemplate.sourcePath);

export const mockWorkspaceRootEntries: WorkspaceEntry[] = [
  {
    entryId: "mock-entry-candidate-a19f",
    structuralKind: "file",
    recognition: { status: "candidate", targetKind: "parquet" },
    name: mockOverview.sourceName,
    relativeDisplayPath: mockOverview.sourceName,
  },
  {
    entryId: "mock-entry-paimon-4d71",
    structuralKind: "directory",
    recognition: { status: "candidate", targetKind: "paimon" },
    name: mockPaimonOverview.sourceName,
    relativeDisplayPath: mockPaimonRelativePath,
  },
  {
    entryId: "mock-entry-directory-18b2",
    structuralKind: "directory",
    recognition: { status: "notTarget" },
    name: "reference",
    relativeDisplayPath: "reference",
  },
  // Iceberg is opened through an explicit metadata location rather than a
  // directory, because ADR-0082 forbids guessing the newest metadata file.
  ...(mockIcebergOverviewTemplate === null ? [] : [{
    entryId: "mock-entry-iceberg-5c02",
    structuralKind: "file",
    recognition: { status: "candidate", targetKind: "iceberg" },
    name: mockIcebergOverviewTemplate.sourceName,
    relativeDisplayPath: mockIcebergRelativePath,
  } satisfies WorkspaceEntry]),
  ...(mockDeltaOverviewTemplate === null ? [] : [{
    entryId: "mock-entry-delta-5c03",
    structuralKind: "directory",
    recognition: { status: "candidate", targetKind: "delta" },
    name: mockDeltaOverviewTemplate.sourceName,
    relativeDisplayPath: mockDeltaRelativePath,
  } satisfies WorkspaceEntry]),
  ...(mockHudiOverviewTemplate === null ? [] : [{
    entryId: "mock-entry-hudi-5c04",
    structuralKind: "directory",
    recognition: { status: "candidate", targetKind: "hudi" },
    name: mockHudiOverviewTemplate.sourceName,
    relativeDisplayPath: mockHudiRelativePath,
  } satisfies WorkspaceEntry]),
  {
    entryId: "mock-entry-orc-7a10",
    structuralKind: "file",
    recognition: { status: "candidate", targetKind: "orc" },
    name: mockOrcOverview.sourceName,
    relativeDisplayPath: mockOrcOverview.sourceName,
  },
  {
    entryId: "mock-entry-avro-7a11",
    structuralKind: "file",
    recognition: { status: "candidate", targetKind: "avro" },
    name: mockAvroOverview.sourceName,
    relativeDisplayPath: mockAvroOverview.sourceName,
  },
  {
    entryId: "mock-entry-csv-7a12",
    structuralKind: "file",
    recognition: { status: "candidate", targetKind: "csv" },
    name: mockCsvOverview.sourceName,
    relativeDisplayPath: mockCsvOverview.sourceName,
  },
  {
    entryId: "mock-entry-directory-83ea",
    structuralKind: "directory",
    recognition: { status: "notTarget" },
    name: "archive",
    relativeDisplayPath: "archive",
  },
];

export const mockRemoteWorkspaceEntries: WorkspaceEntry[] = [
  {
    entryId: "mock-remote-entry-parquet-01",
    structuralKind: "file",
    recognition: { status: "candidate", targetKind: "parquet" },
    name: mockRemoteOverview.sourceName,
    relativeDisplayPath: mockRemoteOverview.sourceName,
  },
];

export const mockWorkspaceEntriesByParent: Record<string, WorkspaceEntry[]> = {
  // A table directory expands to its own on-disk layout, the same way any
  // other directory does.
  ...(BUILD_FORMAT_DELTA ? { "mock-entry-delta-5c03": [
    {
      entryId: "mock-entry-delta-log",
      parentEntryId: "mock-entry-delta-5c03",
      structuralKind: "directory",
      recognition: { status: "notTarget" },
      name: "_delta_log",
      relativeDisplayPath: `${mockDeltaRelativePath}/_delta_log`,
    },
    {
      entryId: "mock-entry-delta-change-data",
      parentEntryId: "mock-entry-delta-5c03",
      structuralKind: "directory",
      recognition: { status: "notTarget" },
      name: "_change_data",
      relativeDisplayPath: `${mockDeltaRelativePath}/_change_data`,
    },
    {
      entryId: "mock-entry-delta-part-000",
      parentEntryId: "mock-entry-delta-5c03",
      structuralKind: "file",
      recognition: { status: "candidate", targetKind: "parquet" },
      name: "part-000.parquet",
      relativeDisplayPath: `${mockDeltaRelativePath}/part-000.parquet`,
    },
  ] } : {}),
  ...(BUILD_FORMAT_HUDI ? { "mock-entry-hudi-5c04": [
    {
      entryId: "mock-entry-hudi-hoodie",
      parentEntryId: "mock-entry-hudi-5c04",
      structuralKind: "directory",
      recognition: { status: "notTarget" },
      name: ".hoodie",
      relativeDisplayPath: `${mockHudiRelativePath}/.hoodie`,
    },
    {
      entryId: "mock-entry-hudi-region-west",
      parentEntryId: "mock-entry-hudi-5c04",
      structuralKind: "directory",
      recognition: { status: "notTarget" },
      name: "region=west",
      relativeDisplayPath: `${mockHudiRelativePath}/region=west`,
    },
  ] } : {}),
  "mock-entry-paimon-4d71": [
    {
      entryId: "mock-entry-paimon-bucket-0",
      parentEntryId: "mock-entry-paimon-4d71",
      structuralKind: "directory",
      recognition: { status: "notTarget" },
      name: "bucket-0",
      relativeDisplayPath: `${mockPaimonRelativePath}/bucket-0`,
    },
    {
      entryId: "mock-entry-paimon-index",
      parentEntryId: "mock-entry-paimon-4d71",
      structuralKind: "directory",
      recognition: { status: "notTarget" },
      name: "index",
      relativeDisplayPath: `${mockPaimonRelativePath}/index`,
    },
    {
      entryId: "mock-entry-paimon-manifest",
      parentEntryId: "mock-entry-paimon-4d71",
      structuralKind: "directory",
      recognition: { status: "notTarget" },
      name: "manifest",
      relativeDisplayPath: `${mockPaimonRelativePath}/manifest`,
    },
    {
      entryId: "mock-entry-paimon-schema",
      parentEntryId: "mock-entry-paimon-4d71",
      structuralKind: "directory",
      recognition: { status: "notTarget" },
      name: "schema",
      relativeDisplayPath: `${mockPaimonRelativePath}/schema`,
    },
    {
      entryId: "mock-entry-paimon-snapshot",
      parentEntryId: "mock-entry-paimon-4d71",
      structuralKind: "directory",
      recognition: { status: "notTarget" },
      name: "snapshot",
      relativeDisplayPath: `${mockPaimonRelativePath}/snapshot`,
    },
  ],
  // The data files beneath a bucket are ordinary Parquet candidates: opening
  // one is a different Inspection Target from the table that contains it.
  "mock-entry-paimon-bucket-0": makeMockPaimonEntries("mf-0")
    .filter((entry) => entry.fileFormat === "parquet")
    .map((entry) => ({
      entryId: `mock-entry-paimon-data-${entry.ordinal}`,
      parentEntryId: "mock-entry-paimon-bucket-0",
      structuralKind: "file" as const,
      recognition: { status: "candidate" as const, targetKind: "parquet" as const },
      name: entry.fileName,
      relativeDisplayPath: `${mockPaimonRelativePath}/bucket-0/${entry.fileName}`,
    })),

  "mock-entry-directory-18b2": [
    {
      entryId: "mock-entry-candidate-b460",
      parentEntryId: "mock-entry-directory-18b2",
      structuralKind: "file",
      recognition: { status: "candidate", targetKind: "parquet" },
      name: "taxi_zone_lookup.parquet",
      relativeDisplayPath: "reference/taxi_zone_lookup.parquet",
    },
  ],
  "mock-entry-directory-83ea": [
    {
      entryId: "mock-entry-directory-c048",
      parentEntryId: "mock-entry-directory-83ea",
      structuralKind: "directory",
      recognition: { status: "notTarget" },
      name: "2025",
      relativeDisplayPath: "archive/2025",
    },
  ],
  "mock-entry-directory-c048": [
    {
      entryId: "mock-entry-candidate-fb31",
      parentEntryId: "mock-entry-directory-c048",
      structuralKind: "file",
      recognition: { status: "candidate", targetKind: "parquet" },
      name: "green_tripdata_2025-12.parquet",
      relativeDisplayPath: "archive/2025/green_tripdata_2025-12.parquet",
    },
  ],
};

export const mockWorkspaceOverviewByEntry: Record<string, FileOverview> = {
  "mock-entry-candidate-a19f": mockOverview,
  "mock-entry-paimon-4d71": mockPaimonOverview,
  "mock-entry-orc-7a10": mockOrcOverview,
  "mock-entry-avro-7a11": mockAvroOverview,
  "mock-entry-csv-7a12": mockCsvOverview,
  ...(mockIcebergOverviewTemplate === null ? {} : { "mock-entry-iceberg-5c02": mockIcebergOverviewTemplate }),
  ...(mockDeltaOverviewTemplate === null ? {} : { "mock-entry-delta-5c03": mockDeltaOverviewTemplate }),
  ...(mockHudiOverviewTemplate === null ? {} : { "mock-entry-hudi-5c04": mockHudiOverviewTemplate }),
  "mock-remote-entry-parquet-01": mockRemoteOverview,
  // Opened from the Explorer, a data file is a standalone Parquet target with
  // no asserted relationship to the table it happens to sit inside.
  ...Object.fromEntries(
    (mockWorkspaceEntriesByParent["mock-entry-paimon-bucket-0"] ?? []).map(
      (entry) => [
        entry.entryId,
        {
          ...mockOverview,
          sessionId: `mock-template-${entry.entryId}`,
          sourceName: entry.name,
          sourcePath: `${mockPaimonOverview.sourcePath}/bucket-0/${entry.name}`,
          sourceRevision: `rev · ${entry.entryId.slice(-4)}:paimon`,
        } satisfies ParquetFileOverview,
      ],
    ),
  ),
  "mock-entry-candidate-b460": {
    ...mockOverview,
    sessionId: "mock-template-zones",
    sourceName: "taxi_zone_lookup.parquet",
    sourcePath: "/Users/you/Data/reference/taxi_zone_lookup.parquet",
    sourceRevision: "rev · zones:11a2",
    fileSize: 54_812,
    rowCount: 265,
    rowGroupCount: 1,
    compressedBytes: 48_107,
    uncompressedBytes: 61_842,
    footerBytes: 2_804,
    modifiedAt: "2026-07-27 09:15:32",
    warnings: [],
  },
  "mock-entry-candidate-fb31": {
    ...mockOverview,
    sessionId: "mock-template-green",
    sourceName: "green_tripdata_2025-12.parquet",
    sourcePath: "/Users/you/Data/archive/2025/green_tripdata_2025-12.parquet",
    sourceRevision: "rev · green:91e0",
    fileSize: 1_842_117_902,
    rowCount: 24_810_712,
    rowGroupCount: 64,
    compressedBytes: 1_831_482_210,
    uncompressedBytes: 5_902_116_003,
    footerBytes: 116_420,
    modifiedAt: "2026-07-20 12:04:18",
    warnings: ["Bloom filters are not present in 12/12 leaf columns"],
  },
};

function wave(index: number, base: number, spread: number) {
  return Math.round(base + Math.sin(index * 0.73) * spread + (index % 7) * spread * 0.11);
}

export const mockRowGroups: RowGroup[] = Array.from({ length: 320 }, (_, ordinal) => {
  const rows = wave(ordinal, 401_315, 21_800);
  const compressedBytes = wave(ordinal, 30_580_000, 2_900_000);
  const uncompressedBytes = wave(ordinal, 98_200_000, 8_700_000);
  return {
    ordinal,
    rows,
    columns: 12,
    compressedBytes,
    uncompressedBytes,
    offset: 4 + ordinal * 30_650_000,
    totalByteSize: compressedBytes + 8_192,
    indexCoverage: ordinal % 17 === 0 ? 0.92 : 1,
    bloomCoverage: 0,
    sortKey: ordinal % 4 === 0
      ? "pickup_at ASC NULLS LAST"
      : ordinal % 4 === 1
        ? "pickup_at DESC NULLS FIRST"
        : ordinal % 4 === 2
          ? "pickup_at ASC NULLS FIRST"
          : "pickup_at DESC NULLS LAST",
  };
});

export const mockPaimonParquetRowGroups: RowGroup[] = [{
  ordinal: 0,
  rows: mockPaimonParquetIdentity.physicalRecords,
  columns: mockPaimonParquetOverview.leafColumnCount,
  compressedBytes: mockPaimonParquetOverview.compressedBytes,
  uncompressedBytes: mockPaimonParquetOverview.uncompressedBytes,
  offset: 4,
  totalByteSize: mockPaimonParquetOverview.compressedBytes + 1_024,
  indexCoverage: 1,
  bloomCoverage: 0,
  sortKey: "vendor_id ASC NULLS LAST, trip_id ASC NULLS LAST",
}];

type MockLeafField = readonly [path: string, physicalType: string, physicalTypeFamily: DataTypeFamily, logicalType: string, logicalTypeFamily: DataTypeFamily];

const leafFields: readonly MockLeafField[] = [
  ["vendor_id", "INT32", "number", "Int32", "number"],
  ["pickup_at", "INT64", "number", "Timestamp(μs, UTC)", "temporal"],
  ["dropoff_at", "INT64", "number", "Timestamp(μs, UTC)", "temporal"],
  ["passenger_count", "INT32", "number", "Int32", "number"],
  ["trip_distance", "DOUBLE", "number", "Float64", "number"],
  ["fare_amount", "FIXED_LEN_BYTE_ARRAY", "binary", "Decimal128(12,2)", "number"],
  ["payment.type", "BYTE_ARRAY", "binary", "Dictionary(Int8, Utf8)", "text"],
  ["payment.tip_amount", "FIXED_LEN_BYTE_ARRAY", "binary", "Decimal128(10,2)", "number"],
  ["pickup_location.zone_id", "INT32", "number", "Int16", "number"],
  ["pickup_location.borough", "BYTE_ARRAY", "binary", "Utf8", "text"],
  ["route_segments.list.element", "BYTE_ARRAY", "binary", "Utf8", "text"],
  ["trip_id", "INT64", "number", "UInt64", "number"],
] as const;

const paimonParquetLeafFields: readonly MockLeafField[] = [
  ["vendor_id", "INT32", "number", "Int32", "number"],
  ["trip_id", "INT64", "number", "UInt64", "number"],
  ["pickup_at", "INT64", "number", "Timestamp(Microsecond)", "temporal"],
  ["passengers", "INT32", "number", "Int32", "number"],
  ["fare_amount", "FIXED_LEN_BYTE_ARRAY", "binary", "Decimal128(10, 2)", "number"],
  ["payment_type", "BYTE_ARRAY", "binary", "Utf8", "text"],
] as const;

export interface MockParquetStructureFixture {
  overview: ParquetFileOverview;
  rowGroups: readonly RowGroup[];
  leafFields: readonly MockLeafField[];
  schema: readonly SchemaField[];
}

export const mockParquetStructureFixture: MockParquetStructureFixture = {
  overview: mockOverview,
  rowGroups: mockRowGroups,
  leafFields,
  schema,
};

export const mockPaimonParquetStructureFixture: MockParquetStructureFixture = {
  overview: mockPaimonParquetOverview,
  rowGroups: mockPaimonParquetRowGroups,
  leafFields: paimonParquetLeafFields,
  schema: paimonParquetSchema,
};

export function makeMockColumnChunks(
  rowGroup: number,
  fixture: MockParquetStructureFixture = mockParquetStructureFixture,
): ColumnChunk[] {
  const group = fixture.rowGroups[rowGroup] ?? fixture.rowGroups[0];
  if (!group) throw new Error("Mock Parquet fixture has no Row Groups");
  return fixture.leafFields.map(([path, physicalType, physicalTypeFamily, logicalType, logicalTypeFamily], ordinal) => {
    const share = 0.035 + ((ordinal * 13) % 17) * 0.006;
    const compressedBytes = Math.round(group.compressedBytes * share);
    const uncompressedBytes = Math.round(compressedBytes * (2.3 + (ordinal % 4) * 0.43));
    const isText = physicalType === "BYTE_ARRAY";
    return {
      rowGroup,
      ordinal,
      path,
      physicalType,
      physicalTypeFamily,
      logicalType,
      logicalTypeFamily,
      codec: "ZSTD",
      encodings: isText ? ["RLE", "RLE_DICTIONARY"] : ["RLE", "PLAIN"],
      values: group.rows + (path.includes("route") ? Math.round(group.rows * 0.84) : 0),
      nullCount: ordinal % 4 === 2 ? Math.round(group.rows * 0.013) : 0,
      compressedBytes,
      uncompressedBytes,
      dataOffset: group.offset + ordinal * Math.floor(group.compressedBytes / 12),
      min: minFor(path, rowGroup),
      max: maxFor(path, rowGroup),
      columnIndex: rowGroup % 17 === 0 && ordinal === 10 ? "NotPresent" : "NotLoaded",
      offsetIndex: "NotLoaded",
      bloomFilter: "NotPresent",
    };
  });
}

export function makeMockParquetPages(
  rowGroup: number,
  column: number,
  fixture: MockParquetStructureFixture = mockParquetStructureFixture,
): ParquetPage[] {
  const chunks = makeMockColumnChunks(rowGroup, fixture);
  const chunk = chunks[column] ?? chunks[0];
  const group = fixture.rowGroups[rowGroup] ?? fixture.rowGroups[0];
  if (!chunk || !group) throw new Error("Mock Parquet fixture has no physical structure");
  const rowsPerPage = 64_000;
  const dataPages = Math.max(1, Math.ceil(group.rows / rowsPerPage));
  const dictionaryBytes = chunk.encodings.includes("RLE_DICTIONARY") ? 5_120 : 0;
  const dictionary: ParquetPage[] = dictionaryBytes > 0
    ? [{
        rowGroup,
        column,
        ordinal: 0,
        kind: "dictionary",
        encoding: "PLAIN",
        offset: Math.max(0, chunk.dataOffset - dictionaryBytes - 38),
        headerBytes: 38,
        compressedBytes: dictionaryBytes,
        uncompressedBytes: dictionaryBytes * 2,
        numValues: 4,
        rowRangeSource: "unknown",
        previewAvailable: false,
        previewUnavailableReason: "A Dictionary Page stores encoding entries, not source rows.",
      }]
    : [];
  const compressedPerPage = Math.max(1, Math.floor(chunk.compressedBytes / dataPages));
  const uncompressedPerPage = Math.max(1, Math.floor(chunk.uncompressedBytes / dataPages));
  return [
    ...dictionary,
    ...Array.from({ length: dataPages }, (_, dataPageOrdinal) => {
      const firstRowIndex = dataPageOrdinal * rowsPerPage;
      const rowCount = Math.min(rowsPerPage, group.rows - firstRowIndex);
      const ordinal = dictionary.length + dataPageOrdinal;
      return {
        rowGroup,
        column,
        ordinal,
        dataPageOrdinal,
        kind: dataPageOrdinal % 3 === 2 ? "dataPageV2" as const : "dataPageV1" as const,
        encoding: chunk.encodings.includes("RLE_DICTIONARY")
          ? "RLE_DICTIONARY"
          : "PLAIN",
        offset: chunk.dataOffset + dataPageOrdinal * (compressedPerPage + 42),
        headerBytes: 42,
        compressedBytes: compressedPerPage,
        uncompressedBytes: uncompressedPerPage,
        numValues: rowCount + (chunk.path.includes("route") ? Math.floor(rowCount * 0.7) : 0),
        numRows: dataPageOrdinal % 3 === 2 ? rowCount : undefined,
        numNulls: chunk.nullCount
          ? Math.floor(chunk.nullCount / dataPages)
          : 0,
        firstRowIndex,
        rowCount,
        rowRangeSource: "offsetIndex" as const,
        previewAvailable: true,
      };
    }),
  ];
}

export function makeMockParquetPageDetail(
  rowGroup: number,
  column: number,
  pageOrdinal: number,
  fixture: MockParquetStructureFixture = mockParquetStructureFixture,
): ParquetPageDetail {
  const chunks = makeMockColumnChunks(rowGroup, fixture);
  const chunk = chunks[column] ?? chunks[0];
  if (!chunk) throw new Error("Mock Parquet fixture has no Column Chunks");
  const page = makeMockParquetPages(rowGroup, column, fixture)
    .find((candidate) => candidate.ordinal === pageOrdinal);
  if (!page) {
    throw new Error(
      `Mock physical Page ${pageOrdinal} does not exist in row group ${rowGroup}, column ${column}`,
    );
  }
  const leaves = flattenMockSchema([...fixture.schema]);
  const leaf = leaves[column] ?? leaves[0];
  const maxDefinitionLevel = leaf?.field.repetition === "REQUIRED" ? 0 : 1;
  const maxRepetitionLevel = leaf?.field.repetition === "REPEATED" ? 1 : 0;
  const valueEncoding = page.encoding;
  const prefixBytes = Math.min(page.compressedBytes, 32);
  const onDiskPrefixHex = mockHexPrefix(prefixBytes, page.ordinal * 17 + column);
  const decodedTotal = page.numValues ?? 0;
  const retained = Math.min(decodedTotal, 64);
  const levelBytes = maxDefinitionLevel + maxRepetitionLevel > 0
    ? Math.min(page.uncompressedBytes, Math.max(1, Math.ceil(retained / 4)))
    : 0;
  const sections: ParquetPageDetail["layout"]["sections"] = page.kind === "dictionary"
    ? [{
        kind: "dictionaryValues",
        encoding: valueEncoding,
        decompressedOffset: 0,
        byteLength: page.uncompressedBytes,
        encodedPrefixHex: mockHexPrefix(
          Math.min(page.uncompressedBytes, 32),
          page.ordinal + 31,
        ),
        sampledBytes: Math.min(page.uncompressedBytes, 32),
        sampleTruncated: page.uncompressedBytes > 32,
      }]
    : [
        ...(maxRepetitionLevel > 0
          ? [{
              kind: "repetitionLevels" as const,
              encoding: "RLE",
              decompressedOffset: 0,
              byteLength: Math.floor(levelBytes / 2),
              encodedPrefixHex: mockHexPrefix(Math.min(Math.floor(levelBytes / 2), 32), 41),
              sampledBytes: Math.min(Math.floor(levelBytes / 2), 32),
              sampleTruncated: Math.floor(levelBytes / 2) > 32,
            }]
          : []),
        ...(maxDefinitionLevel > 0
          ? [{
              kind: "definitionLevels" as const,
              encoding: "RLE",
              decompressedOffset: maxRepetitionLevel > 0 ? Math.floor(levelBytes / 2) : 0,
              byteLength: maxRepetitionLevel > 0 ? levelBytes - Math.floor(levelBytes / 2) : levelBytes,
              encodedPrefixHex: mockHexPrefix(Math.min(levelBytes, 32), 53),
              sampledBytes: Math.min(levelBytes, 32),
              sampleTruncated: levelBytes > 32,
            }]
          : []),
        {
          kind: "encodedValues",
          encoding: valueEncoding,
          decompressedOffset: levelBytes,
          byteLength: Math.max(0, page.uncompressedBytes - levelBytes),
          encodedPrefixHex: mockHexPrefix(
            Math.min(Math.max(0, page.uncompressedBytes - levelBytes), 32),
            page.ordinal * 13 + 67,
          ),
          sampledBytes: Math.min(Math.max(0, page.uncompressedBytes - levelBytes), 32),
          sampleTruncated: Math.max(0, page.uncompressedBytes - levelBytes) > 32,
        },
      ];
  let nextPhysicalValueOrdinal = 0;

  return {
    evidenceOrigin: "browserMock",
    rowGroup,
    column,
    page: pageOrdinal,
    columnPath: chunk.path,
    physicalType: chunk.physicalType,
    physicalTypeFamily: chunk.physicalTypeFamily,
    maxDefinitionLevel,
    maxRepetitionLevel,
    header: {
      kind: page.kind,
      fileOffset: page.offset,
      headerBytes: page.headerBytes,
      compressedBytes: page.compressedBytes,
      uncompressedBytes: page.uncompressedBytes,
      valueEncoding,
      definitionLevelEncoding: maxDefinitionLevel > 0 ? "RLE" : undefined,
      repetitionLevelEncoding: maxRepetitionLevel > 0 ? "RLE" : undefined,
      numValues: page.numValues,
      numRows: page.numRows,
      numNulls: page.numNulls,
      dictionarySorted: page.kind === "dictionary" ? false : undefined,
      v2ValuesCompressed: page.kind === "dataPageV2" ? true : undefined,
    },
    storage: {
      codec: chunk.codec,
      compressionApplied: page.compressedBytes < page.uncompressedBytes,
      compressionRatio: page.compressedBytes > 0
        ? page.uncompressedBytes / page.compressedBytes
        : undefined,
      onDiskPrefixHex,
      sampledBytes: prefixBytes,
      sampleTruncated: prefixBytes < page.compressedBytes,
    },
    layout: { sections },
    decodedEntries: page.kind === "index" || page.kind === "unknown"
      ? {
          status: "unavailable",
          code: "unsupportedPageKind",
          message: "The Browser mock does not decode this physical Page kind.",
        }
      : {
          status: "available",
          total: decodedTotal,
          items: Array.from({ length: retained }, (_, position) => {
            const physicalValuePresent = maxDefinitionLevel === 0 || position % 9 !== 0;
            const physicalValueOrdinal = physicalValuePresent
              ? nextPhysicalValueOrdinal++
              : undefined;
            return {
              position,
              repetitionLevel: maxRepetitionLevel > 0 ? position % 2 : undefined,
              definitionLevel: maxDefinitionLevel > 0
                ? (position % 9 === 0 ? 0 : maxDefinitionLevel)
                : undefined,
              physicalValueOrdinal,
              physicalValuePresent,
              decodedPhysicalValue: physicalValuePresent
                ? String(mockPreviewValue(chunk.path, position))
                : undefined,
              displayTruncated: false,
            };
          }),
          truncated: retained < decodedTotal,
          byteLimited: false,
        },
    warnings: ["Browser Page Detail is illustrative and is not native Parquet evidence."],
  };
}

function mockHexPrefix(bytes: number, seed: number): string {
  return Array.from({ length: bytes }, (_, index) => (
    (seed + index * 29) & 0xff
  ).toString(16).padStart(2, "0")).join("");
}

export function makeMockParquetPreview(
  scope: ParquetPreviewScope,
  offset: number,
  limit: number,
  overview: ParquetFileOverview = mockOverview,
  fixture: MockParquetStructureFixture = mockParquetStructureFixture,
): InspectionDataPreview {
  if (scope.kind === "page") {
    const page = makeMockParquetPages(scope.rowGroup, scope.column, fixture)
      .find((item) => item.ordinal === scope.page);
    if (!page?.previewAvailable || page.rowCount === undefined) {
      return {
        kind: "unavailable",
        evidenceOrigin: "browserMock",
        code: "pageHasNoLogicalRows",
        message: page?.previewUnavailableReason
          ?? "This mock Page cannot be mapped to logical rows.",
        warnings: ["Browser preview uses illustrative Page evidence."],
      };
    }
  }

  const group = scope.kind === "rowGroup"
    || scope.kind === "columnChunk"
    || scope.kind === "page"
    ? fixture.rowGroups[scope.rowGroup] ?? fixture.rowGroups[0]
    : null;
  const page = scope.kind === "page"
    ? makeMockParquetPages(scope.rowGroup, scope.column, fixture)
      .find((item) => item.ordinal === scope.page)
    : null;
  const total = page?.rowCount ?? group?.rows ?? overview.rowCount;
  const start = Math.min(Math.max(0, offset), total);
  const end = Math.min(total, start + Math.max(1, limit));
  const allLeaves = flattenMockSchema([...fixture.schema]);
  const selectedLeaves = scope.kind === "schemaField"
    ? allLeaves.filter((leaf) => (
        leaf.path === scope.fieldPath
        || leaf.path.startsWith(`${scope.fieldPath}.`)
      ))
    : scope.kind === "columnChunk" || scope.kind === "page"
      ? [allLeaves[scope.column] ?? allLeaves[0]]
      : allLeaves.slice(0, 64);
  if (selectedLeaves.length === 0) {
    throw new Error(`Mock schema field path \`${scope.kind === "schemaField" ? scope.fieldPath : ""}\` does not exist`);
  }
  const columns = selectedLeaves.map((leaf) => ({
    name: leaf.path,
    type: leaf.field.logicalType,
    typeFamily: leaf.field.logicalTypeFamily,
  }));
  const baseRow = page?.firstRowIndex ?? 0;
  const groupBase = scope.kind === "rowGroup"
    || scope.kind === "columnChunk"
    || scope.kind === "page"
    ? fixture.rowGroups
      .slice(0, scope.rowGroup)
      .reduce((total, rowGroup) => total + rowGroup.rows, 0)
    : 0;
  const rows = Array.from({ length: end - start }, (_, relative) => {
    const row = groupBase + baseRow + start + relative;
    return selectedLeaves.map((leaf) => mockPreviewValue(leaf.path, row));
  });
  const rowGroupOrdinals = scope.kind === "file" || scope.kind === "schemaField"
    ? mockPreviewRowGroupOrdinals(start, rows.length, overview.rowGroupCount, fixture)
    : Array.from({ length: rows.length }, () => scope.rowGroup);
  const pageOrdinals = mockPreviewPageOrdinals(scope, start, rows.length, fixture);
  const pageRowOffsets = mockPreviewPageRowOffsets(scope, start, rows.length, fixture);
  const semantics = scope.kind === "columnChunk"
    ? "columnValues" as const
    : scope.kind === "page"
      ? "pageRows" as const
      : "logicalRows" as const;
  return {
    kind: "rows",
    evidenceOrigin: "browserMock",
    semantics,
    offset: start,
    limit: Math.max(1, limit),
    total,
    columns,
    rows,
    positions: {
      kind: "parquet",
      rowGroupOrdinals,
      pageOrdinals,
      pageRowOffsets,
      rowRangeSource: page?.rowRangeSource,
    },
    capturedColumns: selectedLeaves.length,
    totalColumns: scope.kind === "file" || scope.kind === "rowGroup"
      ? allLeaves.length
      : selectedLeaves.length,
    byteLimited: false,
    warnings: ["Browser preview uses illustrative values, not a local Parquet read."],
  };
}

function mockPreviewPageRowOffsets(
  scope: ParquetPreviewScope,
  start: number,
  count: number,
  fixture: MockParquetStructureFixture,
): Array<number | null> {
  if (scope.kind === "page") {
    return Array.from({ length: count }, (_, relative) => start + relative);
  }
  if (scope.kind !== "columnChunk") {
    return Array.from({ length: count }, () => null);
  }
  const pages = makeMockParquetPages(scope.rowGroup, scope.column, fixture);
  return Array.from({ length: count }, (_, relative) => {
    const rowIndex = start + relative;
    const matching = pages.filter((page) => (
      page.previewAvailable
      && page.firstRowIndex !== undefined
      && page.rowCount !== undefined
      && page.firstRowIndex <= rowIndex
      && rowIndex < page.firstRowIndex + page.rowCount
    ));
    return matching.length === 1 && matching[0]?.firstRowIndex !== undefined
      ? rowIndex - matching[0].firstRowIndex
      : null;
  });
}

function mockPreviewPageOrdinals(
  scope: ParquetPreviewScope,
  start: number,
  count: number,
  fixture: MockParquetStructureFixture,
): Array<number | null> {
  if (scope.kind === "page") {
    return Array.from({ length: count }, () => scope.page);
  }
  if (scope.kind !== "columnChunk") {
    return Array.from({ length: count }, () => null);
  }

  const pages = makeMockParquetPages(scope.rowGroup, scope.column, fixture);
  return Array.from({ length: count }, (_, relative) => {
    const rowIndex = start + relative;
    const matching = pages.filter((page) => (
      page.previewAvailable
      && page.firstRowIndex !== undefined
      && page.rowCount !== undefined
      && page.firstRowIndex <= rowIndex
      && rowIndex < page.firstRowIndex + page.rowCount
    ));
    return matching.length === 1 ? matching[0]?.ordinal ?? null : null;
  });
}

function mockPreviewRowGroupOrdinals(
  start: number,
  count: number,
  rowGroupCount: number,
  fixture: MockParquetStructureFixture,
): number[] {
  const end = start + count;
  let cursor = 0;
  const ordinals: number[] = [];
  for (const group of fixture.rowGroups.slice(0, rowGroupCount)) {
    const groupEnd = cursor + group.rows;
    const overlap = Math.max(0, Math.min(end, groupEnd) - Math.max(start, cursor));
    for (let index = 0; index < overlap; index += 1) ordinals.push(group.ordinal);
    cursor = groupEnd;
    if (cursor >= end) break;
  }
  if (ordinals.length !== count) {
    throw new Error("Browser mock could not map preview rows to Row Groups");
  }
  return ordinals;
}

function flattenMockSchema(fields: SchemaField[], prefix = "") {
  const leaves: Array<{ field: SchemaField; path: string }> = [];
  for (const field of fields) {
    const path = prefix ? `${prefix}.${field.name}` : field.name;
    if (field.children?.length) {
      leaves.push(...flattenMockSchema(field.children, path));
    } else {
      leaves.push({ field, path });
    }
  }
  return leaves;
}

function mockPreviewValue(path: string, row: number): string | number | boolean | null {
  if (path.includes("pickup_at") || path.includes("dropoff_at")) {
    return `2025-01-${String(1 + (row % 28)).padStart(2, "0")}T${String(row % 24).padStart(2, "0")}:00:00Z`;
  }
  if (path.includes("borough")) return boroughs[row % boroughs.length];
  if (path.includes("payment.type")) return ["card", "cash", "wallet", "corporate"][row % 4];
  if (path.includes("route")) return `[local, ${row % 3 === 0 ? "express" : "bridge"}]`;
  if (path.includes("distance")) return (0.4 + (row % 900) / 10).toFixed(1);
  if (path.includes("amount") || path.includes("tip")) return (3.5 + (row % 500) / 8).toFixed(2);
  if (path.includes("airport")) return row % 7 === 0;
  if (path.includes("note") && row % 11 === 0) return null;
  return row % 10_000;
}

function minFor(path: string, group: number) {
  if (path.includes("pickup_at")) return `2025-01-${String(1 + (group % 28)).padStart(2, "0")} 00:00:02Z`;
  if (path.includes("distance")) return "0.0";
  if (path.includes("amount")) return "0.00";
  if (path.includes("borough")) return "Bronx";
  return String(group % 5);
}

function maxFor(path: string, group: number) {
  if (path.includes("pickup_at")) return `2025-01-${String(1 + (group % 28)).padStart(2, "0")} 01:08:41Z`;
  if (path.includes("distance")) return "83.42";
  if (path.includes("amount")) return "684.25";
  if (path.includes("borough")) return "Queens";
  return String(99 + (group % 19));
}

const boroughs = ["Manhattan", "Queens", "Brooklyn", "Bronx", "Staten Island"];

const resultRows = Array.from({ length: 1_200 }, (_, index) => {
  const borough = boroughs[index % boroughs.length];
  const trips = 2_814_332 - index * 1_173;
  const distance = (3.1 + (index % 29) * 0.071).toFixed(2);
  const p95 = (26.72 + (index % 31) * 0.14).toFixed(2);
  return [borough, `2025-01-${String(1 + (index % 28)).padStart(2, "0")}`, trips, distance, p95];
});

const batches: ArrowBatchSummary[] = Array.from({ length: 12 }, (_, index) => ({
  id: `batch-p${index % 4}-${String(index).padStart(3, "0")}`,
  partition: index % 4,
  sequence: Math.floor(index / 4),
  rows: index === 11 ? 80 : 128,
  columns: 5,
  logicalBytes: 10_448 + index * 192,
  allocationBytes: 12_288 + (index % 3) * 2_048,
  nullCount: index % 5,
  schemaFingerprint: "a19f·7c02·b911",
  layoutSignature: index % 5 === 0 ? "layout·dict-v2" : "layout·plain-v1",
}));

export const defaultSql = defaultQueryForSchema(mockOverview.schema);

const mockExecutedSql = `SELECT
  pickup_location.borough AS borough,
  date_trunc('day', pickup_at) AS pickup_day,
  count(*) AS trips,
  avg(trip_distance) AS avg_distance,
  approx_percentile_cont(fare_amount, 0.95) AS fare_p95
FROM data
WHERE pickup_at >= timestamp '2025-01-01'
  AND pickup_at < timestamp '2025-02-01'
GROUP BY 1, 2
ORDER BY trips DESC`;

const mockUnoptimizedLogicalPlan = `Sort: count(*) DESC NULLS FIRST
  Aggregate: groupBy=[[pickup_location.borough, date_trunc(Utf8("day"), pickup_at)]], aggr=[[count(*), avg(trip_distance), approx_percentile_cont(fare_amount, Float64(0.95))]]
    Filter: pickup_at >= TimestampMicrosecond(1735689600000000, Some("UTC")) AND pickup_at < TimestampMicrosecond(1738368000000000, Some("UTC"))
      TableScan: data`;

const mockLogicalPlan = `Sort: count(*) DESC NULLS FIRST
  Projection: pickup_location.borough AS borough, date_trunc(Utf8("day"), pickup_at) AS pickup_day, count(*) AS trips, avg(trip_distance) AS avg_distance, approx_percentile_cont(fare_amount, Float64(0.95)) AS fare_p95
    Aggregate: groupBy=[[pickup_location.borough, date_trunc(Utf8("day"), pickup_at)]], aggr=[[count(*), avg(trip_distance), approx_percentile_cont(fare_amount, Float64(0.95))]]
      Filter: pickup_at >= TimestampMicrosecond(1735689600000000, Some("UTC")) AND pickup_at < TimestampMicrosecond(1738368000000000, Some("UTC"))
        TableScan: data projection=[pickup_at, trip_distance, fare_amount, pickup_location.borough]`;

const mockPhysicalPlan = `SortPreservingMergeExec: [trips@3 DESC], fetch=None
  SortExec: expr=[trips@3 DESC], preserve_partitioning=true
    ProjectionExec: expr=[borough@0, pickup_day@1, count(*)@2 AS trips, avg(trip_distance)@3 AS avg_distance, approx_percentile_cont(fare_amount)@4 AS fare_p95]
      AggregateExec: mode=FinalPartitioned, gby=[borough@0, pickup_day@1]
        CoalesceBatchesExec: target_batch_size=8192
          RepartitionExec: partitioning=Hash([borough@0, pickup_day@1], 8), input_partitions=8
            AggregateExec: mode=Partial, gby=[borough@3, date_trunc(day, pickup_at@0)]
              FilterExec: pickup_at@0 >= 1735689600000000 AND pickup_at@0 < 1738368000000000
                DataSourceExec: file_groups={8 groups: 320 files}, projection=[pickup_at, trip_distance, fare_amount, pickup_location.borough], file_type=parquet`;

const mockMetricsPlan = `SortPreservingMergeExec  output_rows=1,200  elapsed_compute=3.8ms
  SortExec                 output_rows=1,200  spill_count=0  elapsed_compute=12.4ms
    ProjectionExec         output_rows=1,200  elapsed_compute=0.6ms
      AggregateExec        output_rows=1,200  peak_mem=6.4MiB  elapsed_compute=89.2ms
        CoalesceBatchesExec output_rows=38,104  elapsed_compute=5.2ms
          RepartitionExec  output_rows=38,104  send_time=18.7ms
            AggregateExec  output_rows=38,104  peak_mem=42.8MiB  elapsed_compute=228.1ms
              FilterExec   input_rows=128,420,916  output_rows=128,420,916  elapsed_compute=76.3ms
                DataSourceExec output_rows=128,420,916  bytes_scanned=9.14GiB  row_groups_pruned=0/320  elapsed_compute=1.37s`;

type MockPlanNode = Omit<PlanProjectionNode, "id">;

const logicalNodes: MockPlanNode[] = [
  { nativeKind: "Sort", nativeLabel: "Sort · count(*) DESC", attributes: [{ name: "nulls", value: "FIRST" }], metrics: [] },
  { nativeKind: "Projection", nativeLabel: "Projection · five result expressions", attributes: [{ name: "expressions", value: "5" }], metrics: [] },
  { nativeKind: "Aggregate", nativeLabel: "Aggregate · borough, pickup_day", attributes: [{ name: "groups", value: "2" }], metrics: [] },
  { nativeKind: "Filter", nativeLabel: "Filter · January 2025", attributes: [{ name: "predicate", value: "pickup_at >= 2025-01-01 AND pickup_at < 2025-02-01" }], metrics: [] },
  { nativeKind: "TableScan", nativeLabel: "TableScan · data", attributes: [{ name: "projection", value: "pickup_at, trip_distance, fare_amount, pickup_location.borough" }], metrics: [] },
];

const physicalNodeKinds = [
  "SortPreservingMergeExec",
  "SortExec",
  "ProjectionExec",
  "AggregateExec",
  "CoalesceBatchesExec",
  "RepartitionExec",
  "AggregateExec",
  "FilterExec",
  "DataSourceExec",
] as const;

const elapsedNanoseconds = [3_800_000, 12_400_000, 600_000, 89_200_000, 5_200_000, 18_700_000, 228_100_000, 76_300_000, 1_370_000_000];
const outputRows = [1_200, 1_200, 1_200, 1_200, 38_104, 38_104, 38_104, 128_420_916, 128_420_916];
const mockOutputSchema = `root
 |-- borough: utf8 (nullable = true)
 |-- pickup_day: timestamp[μs, tz=UTC] (nullable = true)
 |-- trips: int64 (nullable = false)
 |-- avg_distance: float64 (nullable = true)
 |-- fare_p95: float64 (nullable = true)`;

function physicalNodes(withMetrics: boolean): MockPlanNode[] {
  return physicalNodeKinds.map((nativeKind, index) => ({
    nativeKind,
    nativeLabel: index === 8 ? `${nativeKind} · data` : nativeKind,
    attributes: [
      { name: "inputCount", value: index === 8 ? "0" : "1" },
      { name: "outputFieldCount", value: "5" },
      { name: "outputSchema", value: mockOutputSchema },
      ...(index === 8
        ? [{ name: "file_type", value: "parquet" }, { name: "file_groups", value: "8 groups · 320 files" }]
        : []),
    ],
    metrics: withMetrics
      ? [
          { name: index === 5 ? "repartition_time" : "elapsed_compute", value: String(elapsedNanoseconds[index]), unit: "nanoseconds", mode: "actual", scope: "operator", aggregation: "engineDefined", labels: [] },
          { name: "output_rows", value: String(outputRows[index]), unit: "rows", mode: "actual", scope: "operator", aggregation: "engineDefined", labels: [] },
          ...(index === 8
            ? [{ name: "bytes_scanned", value: "9814000000", unit: "bytes" as const, mode: "actual" as const, scope: "operator" as const, aggregation: "engineDefined" as const, labels: [] }]
            : []),
        ]
      : [],
  }));
}

function mockPlanArtifact({
  artifactId,
  nativeId,
  nativeName,
  order,
  family,
  raw,
  nodes,
  executionBinding = "planOnly",
}: {
  artifactId: string;
  nativeId: string;
  nativeName: string;
  order: number;
  family: "logical" | "physical" | "runtime";
  raw: string;
  nodes: MockPlanNode[];
  executionBinding?: "planOnly" | "sameExecutionInstance";
}): PlanArtifact {
  const projectedNodes = nodes.map((node, index) => ({ ...node, id: `${artifactId}/node/${index}` }));
  const bytes = new TextEncoder().encode(raw).byteLength;
  return {
    artifactId,
    phase: { nativeId, nativeName, order, family },
    executionBinding,
    availability: "available",
    raw: {
      mediaType: "text/plain",
      text: raw,
      authoritative: true,
      completeness: "complete",
      originalBytes: bytes,
      capturedBytes: bytes,
    },
    projections: [{
      schema: { name: "prisena.operator-graph", version: 1 },
      derivedFrom: artifactId,
      completeness: "complete",
      roots: projectedNodes.length > 0 ? [projectedNodes[0].id] : [],
      nodes: projectedNodes,
      edges: projectedNodes.slice(1).map((node, index) => ({
        source: projectedNodes[index].id,
        target: node.id,
        kind: "input",
      })),
      warnings: [],
    }],
    warnings: [],
  };
}

const mockPlanEvidence: PlanEvidence = {
  schemaVersion: 1,
  origin: "browserMock",
  contract: "structured",
  producer: { namespace: "datafusion", engineVersion: "54.1.0" },
  limits: {
    maxArtifacts: 4,
    maxRawBytes: 1_048_576,
    maxNodes: 2_048,
    maxEdges: 4_096,
    maxNodeKindBytes: 256,
    maxNodeLabelBytes: 4_096,
    maxAttributesPerNode: 16,
    maxAttributeNameBytes: 128,
    maxAttributeValueBytes: 4_096,
    maxMetricsPerNode: 64,
    maxMetricNameBytes: 256,
    maxMetricValueBytes: 512,
    maxMetricLabels: 16,
    maxMetricLabelNameBytes: 128,
    maxMetricLabelValueBytes: 512,
    maxWarningsPerScope: 16,
  },
  artifacts: [
    mockPlanArtifact({ artifactId: "mock.logical.unoptimized", nativeId: "logical.unoptimized", nativeName: "Unoptimized logical", order: 0, family: "logical", raw: mockUnoptimizedLogicalPlan, nodes: logicalNodes.filter((node) => node.nativeKind !== "Projection") }),
    mockPlanArtifact({ artifactId: "mock.logical.optimized", nativeId: "logical.optimized", nativeName: "Optimized logical", order: 1, family: "logical", raw: mockLogicalPlan, nodes: logicalNodes }),
    mockPlanArtifact({ artifactId: "mock.physical.planned", nativeId: "physical.planned", nativeName: "Physical planned", order: 2, family: "physical", raw: mockPhysicalPlan, nodes: physicalNodes(false) }),
    mockPlanArtifact({ artifactId: "mock.physical.executed", nativeId: "physical.executed", nativeName: "Physical executed", order: 3, family: "runtime", raw: mockMetricsPlan, nodes: physicalNodes(true), executionBinding: "sameExecutionInstance" }),
  ],
  warnings: [],
};

export const mockQueryResult: QueryResult = {
  runId: "run · 01JQ4Q7B",
  status: "completed",
  durationMs: 1_842,
  sql: mockExecutedSql,
  targetBinding: {
    targetKind: "parquetFile",
    sourceName: mockOverview.sourceName,
    sourceRevision: mockOverview.sourceRevision,
    sourceAccess: { kind: "local" },
  },
  planEvidence: mockPlanEvidence,
  columns: [
    { name: "borough", type: "Utf8", typeFamily: "text" },
    { name: "pickup_day", type: "Timestamp(μs, UTC)", typeFamily: "temporal" },
    { name: "trips", type: "Int64", typeFamily: "number" },
    { name: "avg_distance", type: "Float64", typeFamily: "number" },
    { name: "fare_p95", type: "Decimal128(12, 2)", typeFamily: "number" },
  ],
  rows: resultRows,
  totalRows: resultRows.length,
  totalBatches: batches.length,
  batches,
  queryScanAccountAvailability: { status: "noPaimonScan" },
};

export function mockDelay<T>(value: T, milliseconds = 220): Promise<T> {
  return new Promise((resolve) => globalThis.setTimeout(
    () => resolve(value),
    milliseconds,
  ));
}
