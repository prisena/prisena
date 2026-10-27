import { tableFromIPC, type Table } from "apache-arrow";
import type { DocumentRowsHeaderV1, QueryRunResultHeaderV3, QuerySettingsSnapshotV1, QueryResourceSnapshotV1 } from "../generated/wire/types";
import {
  validateDocumentRowsHeaderV1,
  validateQueryRunResultHeaderV3,
} from "../generated/wire/validators";
import type {
  ArrowBatchSummary,
  DocumentRowsWindow,
  ObservedEngineOption,
  QueryRun,
  QueryRunCoverage,
  ResultColumn,
  RunEvidence,
  RunTargetBinding,
  RemoteReadSummary,
} from "../types";
import { checkDocumentPageDescriptor, DOCUMENT_BOUNDS } from "../formats/frontend/documentModel";
import { freezeWire, utf8ByteLength, validateWire } from "./wire";
import { QUERY_RELATION_LABEL_MAX_BYTES } from "../queryCatalog";
import {
  measurePluginPerformance,
  pluginPerformanceNow,
  recordPluginPerformanceDuration,
  withPluginPayloadPerformance,
  type PluginPayloadPerformance,
} from "./pluginPerformance";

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
 * `QueryRunResultHeaderV3` or `DocumentRowsHeaderV1`) generated its validator;
 * this module adds only what the header's schema cannot state: agreement with
 * the Arrow body and with the request it answers. The body is decoded once
 * with `tableFromIPC` and kept as the immutable Arrow table the grid reads.
 * There is no per-format decoder. A Query Run's header describes its Results
 * alone; its plan phases and metrics arrive in its Run Evidence segment
 * (`./runEvidence`, ADR-0181).
 */

export const QUERY_RUN_RESULT_SCHEMA = "prisena-query-run-result-v3";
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

/** One record for phases whose existing refusal order makes them disjoint. */
class TabularDecodeTiming {
  #durationMs = 0;
  #measured = false;
  #failed = false;
  #available = true;
  bytes?: number;
  calls?: number;

  constructor(readonly performance: PluginPayloadPerformance) {}

  #now(): number | undefined {
    try {
      const now = pluginPerformanceNow(this.performance.context);
      return Number.isFinite(now) ? now : undefined;
    } catch {
      // A failing diagnostics clock must not refuse a valid result.
      return undefined;
    }
  }

  measure<T>(work: () => T): T {
    const start = this.#now();
    this.#measured = true;
    try {
      return work();
    } catch (error) {
      this.#failed = true;
      throw error;
    } finally {
      const end = this.#now();
      if (start === undefined || end === undefined || end < start) this.#available = false;
      else this.#durationMs += end - start;
    }
  }

  finish(): void {
    if (!this.#measured || !this.#available) return;
    recordPluginPerformanceDuration(this.performance.context, "tabularDecode", this.#durationMs, {
      jobId: this.performance.jobId,
      ...(this.bytes === undefined ? {} : { bytes: this.bytes }),
      ...(this.calls === undefined ? {} : { calls: this.calls }),
      outcome: this.#failed ? "failed" : "observed",
    });
  }
}

function measurePhase<T>(timing: TabularDecodeTiming | undefined, work: () => T): T {
  return timing ? timing.measure(work) : work();
}

/** Split and decode one frame without interpreting its header. */
export function decodeTabularFrame(
  payload: ArrayBuffer | Uint8Array,
  maximumBytes = MAX_TABULAR_PAYLOAD_BYTES,
  performance?: PluginPayloadPerformance,
): TabularResult<unknown> {
  const tabularTiming = performance && new TabularDecodeTiming(performance);
  try {
    return decodeTabularFrameWithTiming(payload, maximumBytes, performance, tabularTiming);
  } finally {
    tabularTiming?.finish();
  }
}

function decodeTabularFrameWithTiming(
  payload: ArrayBuffer | Uint8Array,
  maximumBytes: number,
  performance: PluginPayloadPerformance | undefined,
  tabularTiming: TabularDecodeTiming | undefined,
): TabularResult<unknown> {
  const bytes = bytesOf(payload);
  if (tabularTiming) tabularTiming.bytes = bytes.byteLength;
  if (bytes.byteLength > maximumBytes) fail("exceeds its payload bound");
  if (bytes.byteLength < 4) fail("has no header length");
  const headerLength = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength).getUint32(0, false);
  if (headerLength < 2 || headerLength > MAX_TABULAR_HEADER_BYTES || headerLength > bytes.byteLength - 4) {
    fail("header length is outside its bounds");
  }
  let header: unknown;
  try {
    header = measurePluginPerformance(performance, "jsonDecode", () =>
      JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(bytes.subarray(4, 4 + headerLength))));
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
    // Arrow's FlatBuffer/vector typed arrays require 8-byte-aligned backing
    // offsets. The variable-length frame header can leave this view unaligned.
    // Copy only then, after the frame/header/body bounds above have passed.
    table = measurePhase(tabularTiming, () => tableFromIPC(
      body.byteOffset % 8 === 0 ? body : new Uint8Array(body),
    ));
  } catch {
    fail("body is not an Arrow IPC stream");
  }
  if (tabularTiming) tabularTiming.calls = table.batches.length;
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
  performance?: PluginPayloadPerformance,
): TabularResult<QueryRunHeader> {
  return withPluginPayloadPerformance(performance, (sample) => decodeQueryRunWithTiming(payload, expected, sample));
}

function decodeQueryRunWithTiming(
  payload: ArrayBuffer | Uint8Array,
  expected: QueryRunExpectation | null,
  performance: PluginPayloadPerformance | undefined,
): TabularResult<QueryRunHeader> {
  const tabularTiming = performance && new TabularDecodeTiming(performance);
  try {
    const frame = decodeTabularFrameWithTiming(payload, MAX_TABULAR_PAYLOAD_BYTES, performance, tabularTiming);
    const raw: QueryRunResultHeaderV3 = validateWire(frame.header, validateQueryRunResultHeaderV3,
      "Tabular result Query header", {}, performance && { ...performance, stage: "pluginValidate" });
    measurePhase(tabularTiming, () => {
      checkColumns(raw.columns, frame.table);
      checkQueryCoverage(raw.coverage, frame.table);
    });
    return measurePluginPerformance(performance, "pluginModel", () => {
      if (raw.batches.length !== raw.coverage.retainedBatchSummaries) {
        fail("batch summaries disagree with their coverage");
      }
      if (new Set(raw.tables).size !== raw.tables.length) fail("names a table twice");
      if (raw.tables.some((label) => utf8ByteLength(label) > QUERY_RELATION_LABEL_MAX_BYTES)) fail("table label exceeds its UTF-8 byte bound");
      if (expected && (raw.runId !== expected.runId || raw.sql !== expected.sql
        || raw.targetRevision !== expected.targetRevision)) {
        fail("disagrees with its accepted Run binding");
      }
      const header: QueryRunHeader = freezeWire({
        runId: raw.runId,
        sql: raw.sql,
        targetRevision: raw.targetRevision,
        tables: raw.tables,
        engineVersion: raw.engineVersion,
        columns: raw.columns,
        batches: raw.batches,
        observedEngineOptions: raw.observedEngineOptions,
        coverage: raw.coverage,
      });
      return Object.freeze({ header, table: frame.table, payloadBytes: frame.payloadBytes });
    });
  } finally {
    tabularTiming?.finish();
  }
}

/** The Workbench's own facts of one delivered Run, and the Run Evidence delivered beside its Results. */
export interface QueryRunEnvelope {
  readonly runId: string;
  readonly durationMs: number;
  readonly sql: string;
  readonly targetBinding: RunTargetBinding | null;
  readonly providerId: string | null;
  readonly remoteReadSummary?: RemoteReadSummary;
  readonly settings?: QuerySettingsSnapshotV1;
  readonly resources?: QueryResourceSnapshotV1;
  readonly evidence: RunEvidence;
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
    evidence: envelope.evidence,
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
  performance?: PluginPayloadPerformance,
): DocumentRowsWindow {
  return withPluginPayloadPerformance(performance, (sample) => decodeDocumentRowsWithTiming(payload, expected, origin, sample));
}

function decodeDocumentRowsWithTiming(
  payload: ArrayBuffer | Uint8Array,
  expected: DocumentRowsExpectation,
  origin: "native" | "browserMock",
  performance: PluginPayloadPerformance | undefined,
): DocumentRowsWindow {
  const tabularTiming = performance && new TabularDecodeTiming(performance);
  try {
    const frame = decodeTabularFrameWithTiming(payload, MAX_TABULAR_PAYLOAD_BYTES, performance, tabularTiming);
    const table = frame.table;
    const raw: DocumentRowsHeaderV1 = validateWire(frame.header, validateDocumentRowsHeaderV1,
      "Tabular result rows header", {}, performance && { ...performance, stage: "pluginValidate" });
    measurePluginPerformance(performance, "pluginModel", () => {
      const clampedOffset = raw.total === null ? expected.offset : Math.min(expected.offset, raw.total);
      if (raw.limit !== expected.limit || raw.offset !== clampedOffset) {
        fail("does not match its rows window");
      }
    });
    measurePhase(tabularTiming, () => {
      if (raw.retainedRows !== table.numRows || raw.retainedRows > raw.limit
        || (raw.total !== null && raw.offset + raw.retainedRows > raw.total)) {
        fail("does not match its rows window");
      }
      checkColumns(raw.columns, table);
    });
    return measurePluginPerformance(performance, "pluginModel", () => {
      if (raw.capturedColumns !== raw.columns.length || raw.capturedColumns > raw.totalColumns) {
        fail("returned inconsistent column counts");
      }
      const ids = new Set<string>();
      for (const annotation of raw.annotations) {
        if (ids.has(annotation.id)) fail("repeats or misnames an annotation");
        ids.add(annotation.id);
        if (annotation.values.length !== raw.retainedRows) fail("annotation does not match its rows");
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
      if (raw.unavailable !== undefined && raw.retainedRows !== 0) fail("states an unavailable scope beside rows");
      // A scope segment is a label, bounded in UTF-8 bytes as the Worker counts them.
      for (const segment of raw.scope) {
        if (utf8ByteLength(segment.label) > DOCUMENT_BOUNDS.labelBytes) fail("names a scope segment beyond its bound");
      }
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
    });
  } finally {
    tabularTiming?.finish();
  }
}
