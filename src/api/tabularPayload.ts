import { tableFromIPC, type Table } from "apache-arrow";
import type { DocumentRowsHeaderV1, QueryRunResultHeaderV2, QuerySettingsSnapshotV1, QueryResourceSnapshotV1 } from "../generated/wire/types";
import {
  validateDocumentRowsHeaderV1,
  validateQueryRunResultHeaderV2,
} from "../generated/wire/validators";
import type {
  ArrowBatchSummary,
  DocumentRowsWindow,
  ObservedEngineOption,
  PlanEvidence,
  QueryRun,
  QueryRunCoverage,
  ResultColumn,
  RunTargetBinding,
  RemoteReadSummary,
} from "../types";
import { presentPlanEvidence } from "./planEvidence";
import { checkDocumentPageDescriptor, DOCUMENT_BOUNDS } from "../formats/frontend/documentModel";
import { freezeWire, utf8ByteLength, validateWire } from "./wire";

/**
 * The one decoder of binary tabular results (ADR-0155, P4).
 *
 * A Query Run and an Inspection Document `rows` window arrive as one frame:
 *
 * ```text
 * [u32 big-endian header length][UTF-8 JSON header][Arrow IPC stream]
 * ```
 *
 * The header is one closed JSON object whose Rust type (`prisena-model`'s
 * `QueryRunResultHeaderV2` or `DocumentRowsHeaderV1`) generated its validator;
 * this module adds only what the header's schema cannot state: agreement with
 * the Arrow body and with the request it answers. The body is decoded once
 * with `tableFromIPC` and kept as the immutable Arrow table the grid reads.
 * There is no per-format decoder.
 */

export const QUERY_RUN_RESULT_SCHEMA = "prisena-query-run-result-v2";
export const DOCUMENT_ROWS_SCHEMA = "prisena-document-rows-v1";
/** The host bound of one private result. */
export const MAX_TABULAR_PAYLOAD_BYTES = 64 * 1024 * 1024;
/** The Worker's fixed ceiling of one frame header. */
export const MAX_TABULAR_HEADER_BYTES = 16 * 1024 * 1024;

/** One decoded frame: its header and its Arrow rows. */
export interface TabularResult<Header> {
  readonly header: Header;
  readonly table: Table;
  /** Exact encoded frame size. */
  readonly payloadBytes: number;
}

function fail(message: string): never {
  throw new Error(`Tabular result ${message}`);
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
): TabularResult<unknown> {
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
  return Object.freeze({ header, table, payloadBytes: bytes.byteLength });
}

/** The header's columns must name the Arrow schema's fields, in order. */
function checkColumns(columns: readonly ResultColumn[], table: Table): void {
  const fields = table.schema.fields;
  if (fields.length !== columns.length || fields.some((field, index) => field.name !== columns[index]?.name)) {
    fail("columns disagree with the Arrow schema");
  }
}

function checkQueryCoverage(coverage: QueryRunCoverage, table: Table): void {
  if (coverage.retainedRows !== table.numRows
    || coverage.retainedRows > coverage.totalRows
    || coverage.retainedRows > coverage.rowLimit
    || coverage.retainedBatchSummaries > coverage.totalBatches
    || (coverage.retainedRows < coverage.totalRows && !coverage.rowLimited && !coverage.byteLimited)) {
    fail("coverage is inconsistent with its rows");
  }
}

export interface QueryRunHeader {
  readonly runId: string;
  readonly sql: string;
  readonly targetRevision: string;
  readonly tables: readonly string[];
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
  const raw: QueryRunResultHeaderV2 = validateWire(frame.header, validateQueryRunResultHeaderV2, "Tabular result Query header", {
    check: (header) => {
      checkColumns(header.columns, frame.table);
      checkQueryCoverage(header.coverage, frame.table);
      if (header.batches.length !== header.coverage.retainedBatchSummaries) {
        fail("batch summaries disagree with their coverage");
      }
      if (new Set(header.tables).size !== header.tables.length) fail("names a table twice");
      if (expected && (header.runId !== expected.runId || header.sql !== expected.sql
        || header.targetRevision !== expected.targetRevision)) {
        fail("disagrees with its accepted Run binding");
      }
    },
  });
  const header: QueryRunHeader = freezeWire({
    runId: raw.runId,
    sql: raw.sql,
    targetRevision: raw.targetRevision,
    tables: raw.tables,
    engineVersion: raw.engineVersion,
    planEvidence: presentPlanEvidence(raw.planEvidence, origin),
    columns: raw.columns,
    batches: raw.batches,
    observedEngineOptions: raw.observedEngineOptions,
    coverage: raw.coverage,
  });
  return Object.freeze({ header, table: frame.table, payloadBytes: frame.payloadBytes });
}

/** The Workbench's own facts of one delivered Run. */
export interface QueryRunEnvelope {
  readonly runId: string;
  readonly durationMs: number;
  readonly sql: string;
  readonly targetBinding: RunTargetBinding | null;
  readonly providerId: string | null;
  readonly remoteReadSummary?: RemoteReadSummary;
  readonly settings?: QuerySettingsSnapshotV1;
  readonly resources?: QueryResourceSnapshotV1;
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
    tables: header.tables,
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
    ...(envelope.resources ? { resources: freezeWire(structuredClone(envelope.resources)) } : {}),
    ...(envelope.settings ? { settings: freezeWire(structuredClone(envelope.settings)) } : {}),
    table: result.table,
    ...(encodedPayloadBytes === undefined ? {} : { encodedPayloadBytes }),
    ...(envelope.remoteReadSummary ? { remoteReadSummary: envelope.remoteReadSummary } : {}),
  });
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
  const table = frame.table;
  const raw: DocumentRowsHeaderV1 = validateWire(frame.header, validateDocumentRowsHeaderV1, "Tabular result rows header", {
    check: (header) => {
      const clampedOffset = header.total === null ? expected.offset : Math.min(expected.offset, header.total);
      if (header.limit !== expected.limit || header.offset !== clampedOffset
        || header.retainedRows !== table.numRows || header.retainedRows > header.limit
        || (header.total !== null && header.offset + header.retainedRows > header.total)) {
        fail("does not match its rows window");
      }
      checkColumns(header.columns, table);
      if (header.capturedColumns !== header.columns.length || header.capturedColumns > header.totalColumns) {
        fail("returned inconsistent column counts");
      }
      const ids = new Set<string>();
      for (const annotation of header.annotations) {
        if (ids.has(annotation.id)) fail("repeats or misnames an annotation");
        ids.add(annotation.id);
        if (annotation.values.length !== header.retainedRows) fail("annotation does not match its rows");
        // The pages an annotation's values open: one per value, each held
        // to the document's descriptor rules.
        const targeted = new Set<number>();
        for (const target of annotation.targets ?? []) {
          if (targeted.has(target.value)) fail("repeats an annotation target");
          targeted.add(target.value);
          checkDocumentPageDescriptor(target.page);
        }
      }
      // A scope that cannot be read as rows retains none.
      if (header.unavailable !== undefined && header.retainedRows !== 0) fail("states an unavailable scope beside rows");
      // A scope segment is a label, bounded in UTF-8 bytes as the Worker counts them.
      for (const segment of header.scope) {
        if (utf8ByteLength(segment.label) > DOCUMENT_BOUNDS.labelBytes) fail("names a scope segment beyond its bound");
      }
    },
  });
  // The header's evidence is frozen; the Arrow table is immutable by use.
  return Object.freeze({
    evidenceOrigin: origin,
    offset: raw.offset,
    limit: raw.limit,
    total: raw.total,
    columns: freezeWire(raw.columns),
    table,
    capturedColumns: raw.capturedColumns,
    totalColumns: raw.totalColumns,
    byteLimited: raw.byteLimited,
    cellCharacterLimit: raw.cellCharacterLimit,
    truncatedCells: raw.truncatedCells,
    annotations: freezeWire(raw.annotations),
    scope: freezeWire(raw.scope),
    ...(raw.unavailable === undefined ? {} : { unavailable: freezeWire(raw.unavailable) }),
    notes: freezeWire(raw.notes),
    warnings: freezeWire(raw.warnings),
  });
}
