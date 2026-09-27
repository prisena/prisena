import type {
  ColumnChunk,
  FileOverview,
  ParquetFileOverview,
  ParquetPage,
  ParquetPageDetail,
  RowGroup,
  SchemaField,
  WorkspaceEntry,
  WorkspaceRoot,
  DataTypeFamily,
} from "./types";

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
export const mockWorkspaceRoot: WorkspaceRoot = {
  kind: "localDirectory",
  rootId: "mock-root-7dd4",
  displayName: "Data",
  displayPath: "/Users/you/Data",
};

export const mockWorkspaceRootEntries: WorkspaceEntry[] = [
  {
    entryId: "mock-entry-candidate-a19f",
    structuralKind: "file",
    recognition: { status: "candidate", targetKind: "parquet" },
    name: mockOverview.sourceName,
    relativeDisplayPath: mockOverview.sourceName,
  },
  {
    entryId: "mock-entry-directory-18b2",
    structuralKind: "directory",
    recognition: { status: "notTarget" },
    name: "reference",
    relativeDisplayPath: "reference",
  },
  {
    entryId: "mock-entry-directory-83ea",
    structuralKind: "directory",
    recognition: { status: "notTarget" },
    name: "archive",
    relativeDisplayPath: "archive",
  },
  // A fourth entry keeps the root listing longer than one mock page, so the
  // Explorer's continuation row stays demonstrable in the Browser Mock.
  {
    entryId: "mock-entry-candidate-d7c5",
    structuralKind: "file",
    recognition: { status: "candidate", targetKind: "parquet" },
    name: "fhv_tripdata_2025-12.parquet",
    relativeDisplayPath: "fhv_tripdata_2025-12.parquet",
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
  "mock-entry-candidate-d7c5": {
    ...mockOverview,
    sessionId: "mock-template-fhv",
    sourceName: "fhv_tripdata_2025-12.parquet",
    sourcePath: "/Users/you/Data/fhv_tripdata_2025-12.parquet",
    sourceRevision: "rev · fhv:3b07",
    fileSize: 412_336_580,
    rowCount: 18_204_331,
    rowGroupCount: 18,
    compressedBytes: 409_871_204,
    uncompressedBytes: 1_122_904_317,
    footerBytes: 38_912,
    modifiedAt: "2026-07-24 17:42:05",
    warnings: [],
  },
  "mock-remote-entry-parquet-01": mockRemoteOverview,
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
                ? String(mockPageValue(chunk.path, position))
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

const boroughs = ["Manhattan", "Queens", "Brooklyn", "Bronx", "Staten Island"];

/** An illustrative decoded value for the mock Page Detail entries. */
function mockPageValue(path: string, row: number): string | number | boolean | null {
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


export function mockDelay<T>(value: T, milliseconds = 220): Promise<T> {
  return new Promise((resolve) => globalThis.setTimeout(
    () => resolve(value),
    milliseconds,
  ));
}
