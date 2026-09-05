/**
 * Explicit browser-only format evidence for visual and interaction testing.
 *
 * Every overview and Preview is labelled browserMock. These fixtures exercise
 * the same frontend interfaces as native data without claiming that a browser
 * decoded a local or remote file.
 */
import type {
  AvroBlock,
  AvroBlockDetail,
  AvroFileEvidence,
  AvroFileOverview,
  AvroHeaderEvidence,
  AvroSchemaNode,
  CsvFileOverview,
  OrcColumn,
  OrcFileEvidence,
  OrcFileOverview,
  BoundedPage,
  OrcSchemaNode,
  OrcStream,
  OrcStreamDetail,
  OrcStripe,
  ParquetDataPreview,
  ResultColumn,
} from "../types";
import type {
  MockAvroStructureFixture,
  MockOrcStructureFixture,
} from "./quickLookBrowserFixtures";

const identity = {
  sourceAccess: { kind: "local" as const },
  modifiedAt: "2026-08-24T00:00:00.000Z",
  warnings: ["Browser Mock fixture: presentation evidence only; no native file was read."],
};

export const mockOrcOverview: OrcFileOverview = {
  ...identity,
  targetKind: "orcFile",
  sessionId: "session_browser_orc",
  sourceName: "browser_sample.orc",
  sourcePath: "browserMock://formats/browser_sample.orc",
  sourceRevision: "browserMock:orc:v1",
  fileSize: 345,
  rowCount: 2,
  compression: "ZSTD",
  compressionBlockSize: 262_144,
  typeCount: 3,
  stripeCount: 1,
  streamCount: 6,
  rowIndexStreams: 3,
  bloomStreams: 0,
  statisticRecords: 4,
  rowIndexCoverageRecords: 3,
  bloomCoverageRecords: 0,
  normalizedRecords: 20,
  userMetadataEntries: 0,
  ownedStringBytes: 24,
  formatVersion: [0, 12],
};

export const mockOrcSchema: OrcSchemaNode[] = [
  { columnId: 0, kind: "STRUCT", typeFamily: "nested", children: [1, 2] },
  { columnId: 1, fieldName: "id", kind: "INT", typeFamily: "number", children: [] },
  { columnId: 2, fieldName: "name", kind: "STRING", typeFamily: "text", children: [] },
];

export const mockOrcStripes: OrcStripe[] = [{
  stripeReference: "orc-stripe-browser-0",
  ordinal: 0,
  offset: 3,
  indexBytes: 63,
  dataBytes: 17,
  footerBytes: 63,
  rows: 2,
  columnCount: 3,
  streamCount: 6,
}];

export const mockOrcColumns: OrcColumn[] = [
  { columnReference: "orc-column-browser-0", stripeOrdinal: 0, columnId: 0, encoding: "DIRECT" },
  { columnReference: "orc-column-browser-1", stripeOrdinal: 0, columnId: 1, encoding: "DIRECT_V2" },
  { columnReference: "orc-column-browser-2", stripeOrdinal: 0, columnId: 2, encoding: "DIRECT_V2" },
];

export const mockOrcStreams: OrcStream[] = [
  stream(0, 0, "ROW_INDEX", "index", 3, 11, 1),
  stream(1, 1, "ROW_INDEX", "index", 14, 24, 1),
  stream(2, 2, "ROW_INDEX", "index", 38, 28, 1),
  stream(3, 1, "DATA", "data", 66, 6),
  stream(4, 2, "DATA", "data", 72, 5),
  stream(5, 2, "LENGTH", "data", 77, 6),
];

export const mockAvroOverview: AvroFileOverview = {
  ...identity,
  targetKind: "avroFile",
  sessionId: "session_browser_avro",
  sourceName: "browser_sample.avro",
  sourcePath: "browserMock://formats/browser_sample.avro",
  sourceRevision: "browserMock:avro:v1",
  fileSize: 287,
  headerBytes: 240,
  codec: "zstandard",
  metadataEntryCount: 2,
  schemaNodeCount: 3,
  blockCount: 1,
  objectCount: 1,
  ownedStringBytes: 128,
};

export const mockAvroHeader: AvroHeaderEvidence = {
  writerSchemaJson: JSON.stringify({
    type: "record",
    name: "BrowserRow",
    fields: [
      { name: "id", type: "int" },
      { name: "name", type: "string" },
    ],
  }, null, 2),
};

export const mockAvroSchema: AvroSchemaNode[] = [
  { pointer: "/", kind: "record", typeFamily: "nested", name: "BrowserRow" },
  { pointer: "/fields/0", kind: "int", typeFamily: "number", name: "id" },
  { pointer: "/fields/1", kind: "string", typeFamily: "text", name: "name" },
];

export const mockAvroBlocks: AvroBlock[] = [{
  blockReference: "avro-block-browser-0",
  ordinal: 0,
  framingOffset: 240,
  payloadOffset: 243,
  storedBytes: 14,
  objectCount: 1,
  syncOffset: 271,
}];

export const mockCsvOverview: CsvFileOverview = {
  ...identity,
  targetKind: "csvFile",
  sessionId: "session_browser_csv",
  sourceName: "browser_sample.csv",
  sourcePath: "browserMock://formats/browser_sample.csv",
  sourceRevision: "browserMock:csv-standard-v1",
  fileSize: 47,
  rowCount: 2,
  columnCount: 3,
  bom: "absent",
  recordEnding: "LF",
  fields: ["id", "name", "note"],
  contract: {
    contractId: "csv-standard-v1",
    encoding: "UTF-8",
    delimiter: ",",
    quote: "double quote",
    escape: "doubled quote",
    header: "required",
    comments: "none",
    emptyField: "empty string",
    schema: "all Utf8",
  },
};

export const mockPaimonOrcFileReference = "paimon-file-format-browser-0";

export function mockOrcSchemaPage(offset: number, limit: number): BoundedPage<OrcSchemaNode> {
  return page(mockOrcSchema, offset, limit);
}

export function mockOrcStripePage(offset: number, limit: number): BoundedPage<OrcStripe> {
  return page(mockOrcStripes, offset, limit);
}

export function mockOrcColumnPage(offset: number, limit: number): BoundedPage<OrcColumn> {
  return page(mockOrcColumns, offset, limit);
}

export function mockOrcStreamPage(
  columnId: number | undefined,
  offset: number,
  limit: number,
): BoundedPage<OrcStream> {
  return page(
    columnId === undefined
      ? mockOrcStreams
      : mockOrcStreams.filter((item) => item.columnId === columnId),
    offset,
    limit,
  );
}

export function mockOrcStreamDetail(
  streamOrdinal: number,
  offset = 0,
  limit = 100,
): OrcStreamDetail {
  const selected = mockOrcStreams.find((item) => item.streamOrdinal === streamOrdinal);
  if (!selected) throw new Error("Browser Mock ORC Stream is unknown");
  const index = selected.kind === "ROW_INDEX";
  const sampledBytes = Math.min(11, selected.length);
  return {
    stream: selected,
    storedSampleBase64: btoa("ORC-browser".slice(0, sampledBytes)),
    sampledBytes,
    sampleTruncated: selected.length > sampledBytes,
    storageEntries: page([{
        ordinal: 0,
        kind: "compressedChunk" as const,
        streamRelativeOffset: 0,
        fileOffset: selected.offset,
        headerBytes: 3,
        payloadBytes: selected.length - 3,
        storedBytes: selected.length,
      }], offset, limit),
    rowIndexEntries: page(index
      ? [{ ordinal: 0, positions: [0, 4], valueCount: 2, hasNull: false }]
      : [], offset, limit),
    bloomEntries: page([], offset, limit),
    warnings: ["Browser Mock Stream detail; native Introspect was not executed."],
  };
}

export function mockAvroSchemaPage(offset: number, limit: number): BoundedPage<AvroSchemaNode> {
  return page(mockAvroSchema, offset, limit);
}

export function mockAvroBlockPage(offset: number, limit: number): BoundedPage<AvroBlock> {
  return page(mockAvroBlocks, offset, limit);
}

export function mockAvroBlockDetail(blockOrdinal: number): AvroBlockDetail {
  const block = mockAvroBlocks.find((item) => item.ordinal === blockOrdinal);
  if (!block) throw new Error("Browser Mock Avro Block is unknown");
  return {
    block,
    storedSampleBase64: "QVZSTw==",
    sampledBytes: 4,
    sampleTruncated: true,
  };
}

export function mockFormatPreview(
  targetKind: "orcFile" | "avroFile" | "csvFile",
  offset: number,
  limit: number,
): ParquetDataPreview {
  const columns: ResultColumn[] = targetKind === "csvFile"
    ? [
        { name: "id", type: "Utf8", typeFamily: "text" },
        { name: "name", type: "Utf8", typeFamily: "text" },
        { name: "note", type: "Utf8", typeFamily: "text" },
      ]
    : [{ name: "id", type: "Int32", typeFamily: "number" }, { name: "name", type: "Utf8", typeFamily: "text" }];
  const allRows = targetKind === "orcFile"
    ? [[2, "b"], [3, "c"]]
    : targetKind === "avroFile"
      ? [[4, "d"]]
      : [["1", "Ada", "first line"], ["2", "", "two\nlines"]];
  const rows = allRows.slice(offset, offset + limit);
  return {
    kind: "rows",
    evidenceOrigin: "browserMock",
    semantics: "logicalRows",
    offset,
    limit,
    total: allRows.length,
    columns,
    rows,
    rowGroupOrdinals: rows.map(() => 0),
    pageOrdinals: rows.map(() => null),
    pageRowOffsets: rows.map(() => null),
    capturedLeafColumns: columns.length,
    totalLeafColumns: columns.length,
    byteLimited: false,
    warnings: ["Browser Mock preview; no native file was read."],
  };
}

function page<T>(items: T[], offset: number, limit: number): BoundedPage<T> {
  const start = Math.min(offset, items.length);
  return {
    offset: start,
    limit,
    total: items.length,
    items: items.slice(start, start + limit),
  };
}

function stream(
  streamOrdinal: number,
  columnId: number,
  kind: string,
  section: "index" | "data",
  offset: number,
  length: number,
  retainedEntryCount?: number,
): OrcStream {
  return {
    streamReference: `orc-stream-browser-${streamOrdinal}`,
    stripeOrdinal: 0,
    streamOrdinal,
    columnId,
    kind,
    section,
    offset,
    length,
    retainedEntryCount,
  };
}

/**
 * The nested reading, taken from the standalone fixture rather than invented.
 *
 * A browser fixture that made up its own numbers would let the two pages
 * disagree about one file, which is the exact failure the shared normalizer
 * exists to prevent on the native path.
 */
export function mockOrcFileEvidence(): OrcFileEvidence {
  const {
    targetKind: _kind, sessionId: _session, sourceName: _name, sourcePath: _path,
    sourceRevision: _revision, fileSize: _size, modifiedAt: _modified,
    warnings: _warnings, sourceAccess: _access, remoteReadSummary: _remote,
    ...evidence
  } = mockOrcOverview;
  return evidence;
}

/**
 * The whole retained ORC and Avro structure a Quick Look account is projected
 * from, gathered once so the picture and the pages beneath it read the same
 * fixture (ADR-0087).
 *
 * A function rather than a constant because the account builder takes the
 * structure as an argument: a test that needs a taller file hands over its own
 * stripes or blocks, and the Browser Mock hands over these.
 */
export function mockOrcStructureFixture(): MockOrcStructureFixture {
  return {
    overview: mockOrcOverview,
    schema: mockOrcSchema,
    stripes: mockOrcStripes,
    columns: mockOrcColumns,
    streams: mockOrcStreams,
  };
}

export function mockAvroStructureFixture(): MockAvroStructureFixture {
  return {
    overview: mockAvroOverview,
    header: mockAvroHeader,
    blocks: mockAvroBlocks,
  };
}

export function mockAvroFileEvidence(): AvroFileEvidence {
  const {
    targetKind: _kind, sessionId: _session, sourceName: _name, sourcePath: _path,
    sourceRevision: _revision, fileSize: _size, modifiedAt: _modified,
    warnings: _warnings, sourceAccess: _access, remoteReadSummary: _remote,
    ...evidence
  } = mockAvroOverview;
  return evidence;
}
