import { tableToIPC, type Table } from "apache-arrow";
import { decodeQueryRunPayload, queryRunFromPayload } from "../src/api/tabularPayload";
import type { QueryRun } from "../src/types";
import { mockOverview, parquetDocument } from "./documentFixtures";
import { mockExecutedSql, mockPlanEvidence } from "./planEvidenceFixtures";

/**
 * Tabular fixtures for frontend tests. Rows always come from the frames the
 * real Parquet Worker recorded under `test-data/mock/documents/parquet/`
 * (decoded by the same decoder as native results); only plan-presentation
 * tests substitute the illustrative plan evidence of `planEvidenceFixtures.ts`.
 */

/** The recorded Query frame's bytes. */
export function recordedQueryBytes(): Uint8Array {
  return parquetDocument.queryFrame();
}

const recordedQuery = decodeQueryRunPayload(recordedQueryBytes(), null, "native");

/** The recorded Run exactly as its frame decoded, with a producer-less envelope. */
export const recordedQueryRun: QueryRun = queryRunFromPayload(recordedQuery, {
  runId: "run · 01JQ4Q7B",
  durationMs: 1_842,
  sql: recordedQuery.header.sql,
  targetBinding: {
    targetKind: "parquetFile",
    sourceName: mockOverview.sourceName,
    sourceRevision: mockOverview.sourceRevision,
    sourceAccess: { kind: "local" },
  },
  providerId: null,
});

/** A producer-less shared Run: recorded rows and batches, illustrative plan. */
export const mockQueryRun: QueryRun = Object.freeze({
  ...recordedQueryRun,
  sql: mockExecutedSql,
  planEvidence: mockPlanEvidence,
});

/** Frame one header over one Arrow table, as the Worker's framing does. */
export function tabularFrame(header: unknown, table: Table): Uint8Array {
  const json = new TextEncoder().encode(JSON.stringify(header));
  const ipc = tableToIPC(table, "stream");
  const frame = new Uint8Array(4 + json.byteLength + ipc.byteLength);
  new DataView(frame.buffer).setUint32(0, json.byteLength, false);
  frame.set(json, 4);
  frame.set(ipc, 4 + json.byteLength);
  return frame;
}

function recordedQueryHeader(): Record<string, unknown> {
  const bytes = recordedQueryBytes();
  const length = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength).getUint32(0, false);
  return JSON.parse(new TextDecoder().decode(bytes.subarray(4, 4 + length))) as Record<string, unknown>;
}

function familyOf(table: Table, index: number): string {
  const type = String(table.schema.fields[index]?.type ?? "");
  return /Int|Float|Decimal/.test(type) ? "number" : /Utf8/.test(type) ? "text" : "other";
}

function columnsOf(table: Table) {
  return table.schema.fields.map((field, index) => ({
    name: field.name, type: String(field.type), typeFamily: familyOf(table, index),
  }));
}

/**
 * A Query frame for `table` bound to one Job, statement and Revision; its
 * plan evidence and engine options are the recorded Worker's.
 */
export function queryFrame({ runId, sql, targetRevision, table }: {
  runId: string;
  sql: string;
  targetRevision: string;
  table: Table;
}): Uint8Array {
  return tabularFrame({
    ...recordedQueryHeader(),
    runId,
    sql,
    targetRevision,
    columns: columnsOf(table),
    batches: [],
    coverage: {
      totalRows: table.numRows, retainedRows: table.numRows, totalBatches: 1, retainedBatchSummaries: 0,
      rowLimit: 500, cellCharacterLimit: 4_096, truncatedCells: 0, payloadLimitBytes: 8 * 1024 * 1024,
      rowLimited: false, byteLimited: false,
    },
  }, table);
}

/** One Inspection Document rows frame (`prisena-document-rows-v1`) over `table`. */
export function documentRowsFrame({ offset, limit, total, table, scope = [], annotations = [], notes = [], warnings = [] }: {
  offset: number;
  limit: number;
  total: number | null;
  table: Table;
  scope?: readonly { label: string; icon?: string }[];
  annotations?: readonly { id: string; label: string; icon?: string; values: readonly (number | null)[] }[];
  notes?: readonly string[];
  warnings?: readonly string[];
}): Uint8Array {
  return tabularFrame({
    schemaVersion: "prisena-document-rows-v1",
    offset,
    limit,
    total,
    scope,
    columns: columnsOf(table),
    capturedColumns: table.numCols,
    totalColumns: table.numCols,
    retainedRows: table.numRows,
    byteLimited: false,
    cellCharacterLimit: 4_096,
    truncatedCells: 0,
    annotations,
    notes,
    warnings,
  }, table);
}
