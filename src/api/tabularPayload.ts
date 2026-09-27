import { tableFromIPC, type Table } from "apache-arrow";
import type {
  ArrowBatchSummary,
  DataTypeFamily,
  DocumentRowsWindow,
  InspectionDataPreview,
  InspectionPreviewSemantics,
  ObservedEngineOption,
  ParquetPageRowRangeSource,
  ParquetPreviewScope,
  PlanEvidence,
  QueryRun,
  QueryRunCoverage,
  ResultColumn,
  RunTargetBinding,
  RemoteReadSummary,
} from "../types";
import { MAX_INSPECTION_PREVIEW_COLUMNS, MAX_INSPECTION_PREVIEW_LIMIT } from "../shared/previewPolicy";
import { normalizeStructuredPlanEvidence } from "./decode";

/**
 * The one decoder of binary tabular results (ADR-0155, P4).
 *
 * A Query Run, a Data Preview window and an Inspection Document `rows`
 * window arrive as one frame:
 *
 * ```text
 * [u32 big-endian header length][UTF-8 JSON header][Arrow IPC stream]
 * ```
 *
 * The header is a closed, bounded JSON object named by its `schemaVersion`;
 * the body is decoded once with `tableFromIPC` and kept as the immutable
 * Arrow table the grid reads. There is no per-format decoder.
 */

export const QUERY_RUN_RESULT_SCHEMA = "prisena-query-run-result-v2";
export const PREVIEW_ROWS_SCHEMA = "prisena-preview-rows-v2";
export const DOCUMENT_ROWS_SCHEMA = "prisena-document-rows-v1";
/** The host bound of one private result. */
export const MAX_TABULAR_PAYLOAD_BYTES = 64 * 1024 * 1024;
/** The Worker's fixed ceiling of one frame header. */
export const MAX_TABULAR_HEADER_BYTES = 16 * 1024 * 1024;

const MAX_RESULT_COLUMNS = 4_096;
const MAX_BATCH_SUMMARIES = 4_096;
const MAX_OBSERVED_OPTIONS = 1_024;
const MAX_IDENTITY_CHARS = 256;
const MAX_TEXT_CHARS = 1024 * 1024;
const MAX_PREVIEW_ROWS = MAX_INSPECTION_PREVIEW_LIMIT;
const MAX_PREVIEW_COLUMNS = MAX_INSPECTION_PREVIEW_COLUMNS;
const MAX_PREVIEW_WARNINGS = 16;
const MAX_RETAINED_ROWS = 100_000;
const MAX_CELL_CHARACTERS = 65_536;
/** The model's `rows` window bounds (`prisena-model` `document.rs`). */
const MAX_DOCUMENT_ROWS_WINDOW = 100;
const MAX_DOCUMENT_ROWS_COLUMNS = 1_024;
const MAX_DOCUMENT_ROWS_WARNINGS = 64;

const DATA_TYPE_FAMILIES: readonly DataTypeFamily[] = [
  "number", "text", "temporal", "boolean", "nested", "binary", "other",
];
const PREVIEW_SEMANTICS: readonly InspectionPreviewSemantics[] = [
  "logicalRows", "columnValues", "pageRows",
];
const ROW_RANGE_SOURCES: readonly ParquetPageRowRangeSource[] = [
  "offsetIndex", "pageHeader", "flatValueCount", "unknown",
];

/** One decoded frame: its validated header and its Arrow rows. */
export interface TabularResult<Header> {
  readonly header: Header;
  readonly table: Table;
  /** Exact encoded frame size. */
  readonly payloadBytes: number;
}

function fail(message: string): never {
  throw new Error(`Tabular result ${message}`);
}

function record(value: unknown, subject: string): Record<string, unknown> {
  if (typeof value !== "object" || value === null || Array.isArray(value)) fail(`${subject} is not an object`);
  return value as Record<string, unknown>;
}

/** Exactly `fields`, of which only `optional` may be absent. */
function closed(value: unknown, subject: string, fields: readonly string[],
  optional: readonly string[] = []): Record<string, unknown> {
  const raw = record(value, subject);
  const allowed = new Set(fields);
  if (Object.keys(raw).some((key) => !allowed.has(key))) fail(`${subject} has undeclared fields`);
  if (fields.some((field) => !optional.includes(field) && !(field in raw))) fail(`${subject} is incomplete`);
  return raw;
}

function text(value: unknown, subject: string, maximum = MAX_IDENTITY_CHARS): string {
  if (typeof value !== "string" || value.length > maximum) fail(`${subject} is not bounded text`);
  return value;
}

function nonEmpty(value: unknown, subject: string, maximum = MAX_IDENTITY_CHARS): string {
  const valueText = text(value, subject, maximum);
  if (valueText.length === 0) fail(`${subject} is empty`);
  return valueText;
}

function count(value: unknown, subject: string): number {
  if (!Number.isSafeInteger(value) || (value as number) < 0) fail(`${subject} is not a count`);
  return value as number;
}

function flag(value: unknown, subject: string): boolean {
  if (typeof value !== "boolean") fail(`${subject} is not a boolean`);
  return value;
}

function list(value: unknown, subject: string, maximum: number): unknown[] {
  if (!Array.isArray(value) || value.length > maximum) fail(`${subject} is not a bounded list`);
  return value;
}

function oneOf<T extends string>(value: unknown, values: readonly T[], subject: string): T {
  if (typeof value !== "string" || !values.includes(value as T)) fail(`${subject} is not supported`);
  return value as T;
}

function bytesOf(payload: ArrayBuffer | Uint8Array): Uint8Array {
  if (payload instanceof Uint8Array) return payload;
  if (ArrayBuffer.isView(payload)) {
    const view = payload as ArrayBufferView;
    return new Uint8Array(view.buffer, view.byteOffset, view.byteLength);
  }
  if (Object.prototype.toString.call(payload) === "[object ArrayBuffer]") return new Uint8Array(payload);
  return fail("payload is not binary");
}

/** Split and decode one frame without interpreting its header. */
export function decodeTabularFrame(
  payload: ArrayBuffer | Uint8Array,
  maximumBytes = MAX_TABULAR_PAYLOAD_BYTES,
): TabularResult<Record<string, unknown>> {
  const bytes = bytesOf(payload);
  if (bytes.byteLength > maximumBytes) fail("exceeds its payload bound");
  if (bytes.byteLength < 4) fail("has no header length");
  const headerLength = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength).getUint32(0, false);
  if (headerLength < 2 || headerLength > MAX_TABULAR_HEADER_BYTES || headerLength > bytes.byteLength - 4) {
    fail("header length is outside its bounds");
  }
  let header: unknown;
  try {
    header = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(bytes.subarray(4, 4 + headerLength)));
  } catch {
    fail("header is not UTF-8 JSON");
  }
  const body = bytes.subarray(4 + headerLength);
  if (body.byteLength === 0) fail("carries no Arrow IPC stream");
  // An IPC stream message opens with the 0xFFFFFFFF continuation marker; the
  // Worker never writes the legacy prefix or the Arrow file format.
  if (body.byteLength < 8 || body[0] !== 0xff || body[1] !== 0xff || body[2] !== 0xff || body[3] !== 0xff) {
    fail("body is not an Arrow IPC stream");
  }
  let table: Table;
  try {
    table = tableFromIPC(body);
  } catch {
    fail("body is not an Arrow IPC stream");
  }
  return Object.freeze({ header: record(header, "header"), table, payloadBytes: bytes.byteLength });
}

function resultColumns(value: unknown, table: Table, maximum: number): ResultColumn[] {
  const columns = list(value, "columns", maximum).map((candidate, index) => {
    const column = closed(candidate, `column ${index}`, ["name", "type", "typeFamily"]);
    return Object.freeze({
      name: text(column.name, "column name"),
      type: nonEmpty(column.type, "column type", 4_096),
      typeFamily: oneOf(column.typeFamily, DATA_TYPE_FAMILIES, "column family"),
    });
  });
  const fields = table.schema.fields;
  if (fields.length !== columns.length || fields.some((field, index) => field.name !== columns[index]?.name)) {
    fail("columns disagree with the Arrow schema");
  }
  return columns;
}

function batchSummaries(value: unknown): ArrowBatchSummary[] {
  return list(value, "batches", MAX_BATCH_SUMMARIES).map((candidate, index) => {
    const batch = closed(candidate, `batch ${index}`, [
      "id", "partition", "sequence", "rows", "columns", "logicalBytes", "allocationBytes",
      "nullCount", "schemaFingerprint", "layoutSignature",
    ]);
    return Object.freeze({
      id: nonEmpty(batch.id, "batch id"),
      partition: count(batch.partition, "batch partition"),
      sequence: count(batch.sequence, "batch sequence"),
      rows: count(batch.rows, "batch rows"),
      columns: count(batch.columns, "batch columns"),
      logicalBytes: count(batch.logicalBytes, "batch logical bytes"),
      allocationBytes: count(batch.allocationBytes, "batch allocation bytes"),
      nullCount: count(batch.nullCount, "batch null count"),
      schemaFingerprint: nonEmpty(batch.schemaFingerprint, "batch schema fingerprint"),
      layoutSignature: nonEmpty(batch.layoutSignature, "batch layout signature"),
    });
  });
}

function observedOptions(value: unknown): ObservedEngineOption[] {
  return list(value, "observed engine options", MAX_OBSERVED_OPTIONS).map((candidate, index) => {
    const option = closed(candidate, `engine option ${index}`, ["key", "value", "description"]);
    return Object.freeze({
      key: nonEmpty(option.key, "engine option key"),
      value: option.value === null ? null : text(option.value, "engine option value", 4_096),
      description: text(option.description, "engine option description", 4_096),
    });
  });
}

function queryCoverage(value: unknown, table: Table): QueryRunCoverage {
  const raw = closed(value, "coverage", [
    "totalRows", "retainedRows", "totalBatches", "retainedBatchSummaries", "rowLimit",
    "cellCharacterLimit", "truncatedCells", "payloadLimitBytes", "rowLimited", "byteLimited",
  ]);
  const coverage: QueryRunCoverage = {
    totalRows: count(raw.totalRows, "total rows"),
    retainedRows: count(raw.retainedRows, "retained rows"),
    totalBatches: count(raw.totalBatches, "total batches"),
    retainedBatchSummaries: count(raw.retainedBatchSummaries, "retained batch summaries"),
    rowLimit: count(raw.rowLimit, "row limit"),
    cellCharacterLimit: count(raw.cellCharacterLimit, "cell character limit"),
    truncatedCells: count(raw.truncatedCells, "truncated cells"),
    payloadLimitBytes: count(raw.payloadLimitBytes, "payload limit"),
    rowLimited: flag(raw.rowLimited, "row limited"),
    byteLimited: flag(raw.byteLimited, "byte limited"),
  };
  if (coverage.retainedRows !== table.numRows
    || coverage.retainedRows > coverage.totalRows
    || coverage.retainedRows > Math.min(coverage.rowLimit, MAX_RETAINED_ROWS)
    || coverage.retainedBatchSummaries > coverage.totalBatches
    || coverage.cellCharacterLimit === 0 || coverage.cellCharacterLimit > MAX_CELL_CHARACTERS
    || coverage.payloadLimitBytes === 0 || coverage.payloadLimitBytes > MAX_TABULAR_PAYLOAD_BYTES
    || (coverage.retainedRows < coverage.totalRows && !coverage.rowLimited && !coverage.byteLimited)) {
    fail("coverage is inconsistent with its rows");
  }
  return Object.freeze(coverage);
}

export interface QueryRunHeader {
  readonly runId: string;
  readonly sql: string;
  readonly targetRevision: string;
  readonly engineVersion: string;
  readonly planEvidence: PlanEvidence;
  readonly columns: readonly ResultColumn[];
  readonly batches: readonly ArrowBatchSummary[];
  readonly observedEngineOptions: readonly ObservedEngineOption[];
  readonly coverage: QueryRunCoverage;
}

/** What an accepted Query binds its result to. */
export interface QueryRunExpectation {
  /** The Worker-local Job identity the Run envelope names. */
  readonly runId: string;
  readonly sql: string;
  readonly targetRevision: string;
}

/**
 * Decode one Query Run frame. With an expectation, a result for another Job,
 * statement or source Revision is refused before it becomes a Run.
 */
export function decodeQueryRunPayload(
  payload: ArrayBuffer | Uint8Array,
  expected: QueryRunExpectation | null,
  origin: PlanEvidence["origin"] = "native",
): TabularResult<QueryRunHeader> {
  const frame = decodeTabularFrame(payload);
  const raw = closed(frame.header, "Query header", [
    "schemaVersion", "runId", "sql", "targetRevision", "engineVersion", "planEvidence",
    "columns", "batches", "observedEngineOptions", "coverage",
  ]);
  if (raw.schemaVersion !== QUERY_RUN_RESULT_SCHEMA) fail("names an unsupported Query schema");
  const header: QueryRunHeader = {
    runId: nonEmpty(raw.runId, "run id"),
    sql: text(raw.sql, "sql", MAX_TEXT_CHARS),
    targetRevision: nonEmpty(raw.targetRevision, "target revision"),
    engineVersion: nonEmpty(raw.engineVersion, "engine version", 96),
    planEvidence: { ...normalizeStructuredPlanEvidence(raw.planEvidence), origin },
    columns: Object.freeze(resultColumns(raw.columns, frame.table, MAX_RESULT_COLUMNS)),
    batches: Object.freeze(batchSummaries(raw.batches)),
    observedEngineOptions: Object.freeze(observedOptions(raw.observedEngineOptions)),
    coverage: queryCoverage(raw.coverage, frame.table),
  };
  if (header.batches.length !== header.coverage.retainedBatchSummaries) {
    fail("batch summaries disagree with their coverage");
  }
  if (expected && (header.runId !== expected.runId || header.sql !== expected.sql
    || header.targetRevision !== expected.targetRevision)) {
    fail("disagrees with its accepted Run binding");
  }
  return Object.freeze({ header: Object.freeze(header), table: frame.table, payloadBytes: frame.payloadBytes });
}

/** The Workbench's own facts of one delivered Run. */
export interface QueryRunEnvelope {
  readonly runId: string;
  readonly durationMs: number;
  readonly sql: string;
  readonly targetBinding: RunTargetBinding | null;
  readonly providerId: string | null;
  readonly remoteReadSummary?: RemoteReadSummary;
}

/** One immutable shared Run from a decoded Query frame. */
export function queryRunFromPayload(
  result: TabularResult<QueryRunHeader>,
  envelope: QueryRunEnvelope,
  encodedPayloadBytes: number | undefined = result.payloadBytes,
): QueryRun {
  const { header } = result;
  return Object.freeze({
    runId: envelope.runId,
    status: "completed",
    durationMs: envelope.durationMs,
    sql: envelope.sql,
    targetBinding: envelope.targetBinding,
    providerId: envelope.providerId,
    engineVersion: header.engineVersion,
    planEvidence: header.planEvidence,
    columns: header.columns,
    batches: header.batches,
    totalRows: header.coverage.totalRows,
    totalBatches: header.coverage.totalBatches,
    coverage: header.coverage,
    observedEngineOptions: header.observedEngineOptions,
    table: result.table,
    ...(encodedPayloadBytes === undefined ? {} : { encodedPayloadBytes }),
    ...(envelope.remoteReadSummary ? { remoteReadSummary: envelope.remoteReadSummary } : {}),
  });
}

function scopesEqual(left: ParquetPreviewScope, right: unknown): boolean {
  const raw = record(right, "scope");
  switch (left.kind) {
    case "file":
      return Object.keys(raw).length === 1 && raw.kind === "file";
    case "schemaField":
      return Object.keys(raw).length === 2 && raw.kind === "schemaField" && raw.fieldPath === left.fieldPath;
    case "rowGroup":
      return Object.keys(raw).length === 2 && raw.kind === "rowGroup" && raw.rowGroup === left.rowGroup;
    case "columnChunk":
      return Object.keys(raw).length === 3 && raw.kind === "columnChunk"
        && raw.rowGroup === left.rowGroup && raw.column === left.column;
    case "page":
      return Object.keys(raw).length === 4 && raw.kind === "page" && raw.rowGroup === left.rowGroup
        && raw.column === left.column && raw.page === left.page;
  }
}

function semanticsForScope(scope: ParquetPreviewScope): InspectionPreviewSemantics {
  if (scope.kind === "columnChunk") return "columnValues";
  if (scope.kind === "page") return "pageRows";
  return "logicalRows";
}

/** What an accepted Preview request binds its window to. */
export interface PreviewExpectation {
  readonly scope: ParquetPreviewScope;
  readonly offset: number;
  /** The effective requested window limit. */
  readonly limit: number;
}

function warnings(value: unknown): string[] {
  return list(value, "warnings", MAX_PREVIEW_WARNINGS).map((warning) => nonEmpty(warning, "warning", 4_096));
}

/**
 * Decode one Preview frame into its Workbench window. The echoed scope,
 * window and row positions must match the request and the Arrow rows.
 */
export function decodePreviewPayload(
  payload: ArrayBuffer | Uint8Array,
  expected: PreviewExpectation,
  origin: "native" | "browserMock" = "native",
): InspectionDataPreview {
  const frame = decodeTabularFrame(payload);
  const header = record(frame.header, "Preview header");
  if (header.kind === "unavailable") {
    const raw = closed(header, "Preview header", [
      "schemaVersion", "scope", "kind", "evidenceOrigin", "code", "message", "warnings",
    ]);
    if (raw.schemaVersion !== PREVIEW_ROWS_SCHEMA) fail("names an unsupported Preview schema");
    if (raw.evidenceOrigin !== "native" || !scopesEqual(expected.scope, raw.scope)) {
      fail("disagrees with its Preview request");
    }
    if (frame.table.numRows !== 0) fail("unavailable Preview carries rows");
    return Object.freeze({
      kind: "unavailable",
      evidenceOrigin: origin,
      code: nonEmpty(raw.code, "unavailable code", 96),
      message: nonEmpty(raw.message, "unavailable message", 4_096),
      warnings: warnings(raw.warnings),
    });
  }
  const raw = closed(header, "Preview header", [
    "schemaVersion", "scope", "kind", "evidenceOrigin", "semantics", "offset", "limit", "total",
    "columns", "positions", "capturedLeafColumns", "totalLeafColumns", "retainedRows",
    "byteLimited", "cellCharacterLimit", "truncatedCells", "warnings",
  ]);
  if (raw.schemaVersion !== PREVIEW_ROWS_SCHEMA || raw.kind !== "rows") fail("names an unsupported Preview schema");
  if (raw.evidenceOrigin !== "native" || !scopesEqual(expected.scope, raw.scope)) {
    fail("disagrees with its Preview request");
  }
  const table = frame.table;
  const total = count(raw.total, "Preview total");
  const offset = count(raw.offset, "Preview offset");
  const limit = count(raw.limit, "Preview limit");
  const retainedRows = count(raw.retainedRows, "Preview retained rows");
  if (offset !== Math.min(expected.offset, total) || limit !== expected.limit || limit > MAX_PREVIEW_ROWS
    || retainedRows !== table.numRows || retainedRows > limit || offset + retainedRows > total) {
    fail("does not match its pagination bounds");
  }
  const columns = resultColumns(raw.columns, table, MAX_PREVIEW_COLUMNS);
  const semantics = oneOf(raw.semantics, PREVIEW_SEMANTICS, "Preview semantics");
  if (semantics !== semanticsForScope(expected.scope)) fail("semantics do not match the requested preview scope");
  const positions = closed(raw.positions, "Preview positions",
    ["rowGroupOrdinals", "pageOrdinals", "pageRowOffsets", "rowRangeSource"], ["rowRangeSource"]);
  const rowGroupOrdinals = list(positions.rowGroupOrdinals, "Row Group ordinals", MAX_PREVIEW_ROWS)
    .map((ordinal) => count(ordinal, "Row Group ordinal"));
  const pageOrdinals = list(positions.pageOrdinals, "Page ordinals", MAX_PREVIEW_ROWS)
    .map((ordinal) => ordinal === null ? null : count(ordinal, "Page ordinal"));
  const pageRowOffsets = list(positions.pageRowOffsets, "Page row offsets", MAX_PREVIEW_ROWS)
    .map((pageOffset) => pageOffset === null ? null : count(pageOffset, "Page row offset"));
  if (rowGroupOrdinals.length !== retainedRows || pageOrdinals.length !== retainedRows
    || pageRowOffsets.length !== retainedRows) {
    fail("row positions do not match its rows");
  }
  const rowRangeSource = positions.rowRangeSource === undefined
    ? undefined : oneOf(positions.rowRangeSource, ROW_RANGE_SOURCES, "row range source");
  if ((semantics === "pageRows") !== (rowRangeSource !== undefined)) fail("returned inconsistent Page row evidence");
  const scope = expected.scope;
  for (let index = 0; index < retainedRows; index += 1) {
    const pageOrdinal = pageOrdinals[index]!;
    const pageRowOffset = pageRowOffsets[index]!;
    if ((pageOrdinal === null) !== (pageRowOffset === null)) fail("returned inconsistent Page ownership");
    if (scope.kind === "columnChunk" && index > 0 && pageOrdinal !== null && pageRowOffset !== null
      && pageOrdinals[index - 1] === pageOrdinal && pageRowOffsets[index - 1] !== null
      && pageRowOffset !== pageRowOffsets[index - 1]! + 1) {
      fail("returned non-contiguous Page-local row offsets");
    }
    if ((scope.kind === "rowGroup" || scope.kind === "columnChunk" || scope.kind === "page")
      && rowGroupOrdinals[index] !== scope.rowGroup) {
      fail("row does not belong to the requested Row Group");
    }
    if (scope.kind === "page") {
      if (pageOrdinal !== scope.page || pageRowOffset !== offset + index) {
        fail("row does not belong to the requested physical Page window");
      }
    } else if (scope.kind !== "columnChunk" && (pageOrdinal !== null || pageRowOffset !== null)) {
      fail("returned Page ownership outside a Page-addressable scope");
    }
  }
  const capturedColumns = count(raw.capturedLeafColumns, "captured leaf columns");
  const totalColumns = count(raw.totalLeafColumns, "total leaf columns");
  if (capturedColumns > totalColumns || capturedColumns > MAX_PREVIEW_COLUMNS) {
    fail("returned invalid leaf-column counts");
  }
  const cellCharacterLimit = count(raw.cellCharacterLimit, "cell character limit");
  if (cellCharacterLimit === 0 || cellCharacterLimit > MAX_CELL_CHARACTERS) fail("returned an invalid cell bound");
  const window = {
    kind: "rows" as const,
    evidenceOrigin: origin,
    offset,
    limit,
    total,
    columns,
    table,
    capturedColumns,
    totalColumns,
    byteLimited: flag(raw.byteLimited, "byte limited"),
    cellCharacterLimit,
    truncatedCells: count(raw.truncatedCells, "truncated cells"),
    warnings: warnings(raw.warnings),
  };
  const parquetPositions = Object.freeze({
    kind: "parquet" as const,
    rowGroupOrdinals,
    pageOrdinals,
    pageRowOffsets,
    ...(rowRangeSource === undefined ? {} : { rowRangeSource }),
  });
  return Object.freeze(semantics === "logicalRows"
    ? { ...window, semantics, positions: parquetPositions }
    : { ...window, semantics, positions: parquetPositions });
}

/** What a requested `rows` window binds its frame to. */
export interface DocumentRowsExpectation {
  readonly offset: number;
  readonly limit: number;
}

/**
 * Decode one Inspection Document `rows` window. The echoed window must match
 * the request, the columns the Arrow schema, and the counts the rows.
 */
export function decodeDocumentRowsPayload(
  payload: ArrayBuffer | Uint8Array,
  expected: DocumentRowsExpectation,
  origin: "native" | "browserMock" = "native",
): DocumentRowsWindow {
  const frame = decodeTabularFrame(payload);
  const raw = closed(frame.header, "rows header", [
    "schemaVersion", "offset", "limit", "total", "columns", "capturedColumns", "totalColumns",
    "retainedRows", "byteLimited", "cellCharacterLimit", "truncatedCells", "warnings",
  ]);
  if (raw.schemaVersion !== DOCUMENT_ROWS_SCHEMA) fail("names an unsupported rows schema");
  const table = frame.table;
  const offset = count(raw.offset, "rows offset");
  const limit = count(raw.limit, "rows limit");
  const total = raw.total === null ? null : count(raw.total, "rows total");
  const retainedRows = count(raw.retainedRows, "retained rows");
  const clampedOffset = total === null ? expected.offset : Math.min(expected.offset, total);
  if (limit !== expected.limit || limit === 0 || limit > MAX_DOCUMENT_ROWS_WINDOW
    || offset !== clampedOffset || retainedRows !== table.numRows || retainedRows > limit
    || (total !== null && offset + retainedRows > total)) {
    fail("does not match its rows window");
  }
  const columns = resultColumns(raw.columns, table, MAX_DOCUMENT_ROWS_COLUMNS);
  const capturedColumns = count(raw.capturedColumns, "captured columns");
  const totalColumns = count(raw.totalColumns, "total columns");
  if (capturedColumns !== columns.length || capturedColumns > totalColumns) {
    fail("returned inconsistent column counts");
  }
  const cellCharacterLimit = count(raw.cellCharacterLimit, "cell character limit");
  if (cellCharacterLimit === 0 || cellCharacterLimit > MAX_CELL_CHARACTERS) fail("returned an invalid cell bound");
  return Object.freeze({
    evidenceOrigin: origin,
    offset,
    limit,
    total,
    columns: Object.freeze(columns),
    table,
    capturedColumns,
    totalColumns,
    byteLimited: flag(raw.byteLimited, "byte limited"),
    cellCharacterLimit,
    truncatedCells: count(raw.truncatedCells, "truncated cells"),
    warnings: Object.freeze(list(raw.warnings, "warnings", MAX_DOCUMENT_ROWS_WARNINGS)
      .map((warning) => nonEmpty(warning, "warning", 4_096))),
  });
}
