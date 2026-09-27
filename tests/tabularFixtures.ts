import { readFileSync } from "node:fs";
import { tableToIPC, type Table } from "apache-arrow";
import {
  browserMockPreview,
  decodeBrowserMockPayloads,
  type BrowserMockPayloads,
} from "../src/api/browserMockPayloads";
import { queryRunFromPayload } from "../src/api/tabularPayload";
import { mockOverview } from "../src/mockData";
import type { InspectionDataPreview, ParquetPreviewScope, QueryRun } from "../src/types";
import { mockExecutedSql, mockPlanEvidence } from "./planEvidenceFixtures";

/**
 * Tabular fixtures for frontend tests. Rows always come from the frames the
 * real Parquet Worker recorded under `test-data/mock/` (decoded by the same
 * decoder as native results); only plan-presentation tests substitute the
 * illustrative plan evidence of `planEvidenceFixtures.ts`.
 */

const RECORDED = new URL("../test-data/mock/", import.meta.url);

export function recordedPayloadBytes(name: string): Uint8Array {
  return new Uint8Array(readFileSync(new URL(name, RECORDED)));
}

export const recordedPayloads: BrowserMockPayloads = decodeBrowserMockPayloads({
  query: recordedPayloadBytes("query-run.bin"),
  file: recordedPayloadBytes("preview-file.bin"),
  schemaField: recordedPayloadBytes("preview-schema-field.bin"),
  rowGroup: recordedPayloadBytes("preview-row-group.bin"),
  columnChunk: recordedPayloadBytes("preview-column-chunk.bin"),
  page: recordedPayloadBytes("preview-page.bin"),
  pageUnavailable: recordedPayloadBytes("preview-page-unavailable.bin"),
});

/** The recorded Run exactly as its frame decoded, with a producer-less envelope. */
export const recordedQueryRun: QueryRun = queryRunFromPayload(recordedPayloads.query, {
  runId: "run · 01JQ4Q7B",
  durationMs: 1_842,
  sql: recordedPayloads.query.header.sql,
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

/** One Preview window replayed from the recorded frame of the scope's kind. */
export function recordedPreview(
  scope: ParquetPreviewScope,
  offset: number,
  limit: number,
): InspectionDataPreview {
  return browserMockPreview(recordedPayloads, scope, offset, limit);
}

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

function recordedHeader(name: string): Record<string, unknown> {
  const bytes = recordedPayloadBytes(name);
  const length = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength).getUint32(0, false);
  return JSON.parse(new TextDecoder().decode(bytes.subarray(4, 4 + length))) as Record<string, unknown>;
}

function familyOf(table: Table, index: number): string {
  const type = String(table.schema.fields[index]?.type ?? "");
  return /Int|Float|Decimal/.test(type) ? "number" : /Utf8/.test(type) ? "text" : "other";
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
    ...recordedHeader("query-run.bin"),
    runId,
    sql,
    targetRevision,
    columns: table.schema.fields.map((field, index) => ({
      name: field.name, type: String(field.type), typeFamily: familyOf(table, index),
    })),
    batches: [],
    coverage: {
      totalRows: table.numRows, retainedRows: table.numRows, totalBatches: 1, retainedBatchSummaries: 0,
      rowLimit: 500, cellCharacterLimit: 4_096, truncatedCells: 0, payloadLimitBytes: 8 * 1024 * 1024,
      rowLimited: false, byteLimited: false,
    },
  }, table);
}

/** A logical-rows Preview frame of the file scope over `table`. */
export function filePreviewFrame({ offset, limit, total, table }: {
  offset: number;
  limit: number;
  total: number;
  table: Table;
}): Uint8Array {
  const rows = table.numRows;
  return tabularFrame({
    schemaVersion: "prisena-preview-rows-v2",
    scope: { kind: "file" },
    kind: "rows",
    evidenceOrigin: "native",
    semantics: "logicalRows",
    offset,
    limit,
    total,
    columns: table.schema.fields.map((field, index) => ({
      name: field.name, type: String(field.type), typeFamily: familyOf(table, index),
    })),
    positions: {
      rowGroupOrdinals: Array.from({ length: rows }, () => 0),
      pageOrdinals: Array.from({ length: rows }, () => null),
      pageRowOffsets: Array.from({ length: rows }, () => null),
    },
    capturedLeafColumns: table.numCols,
    totalLeafColumns: table.numCols,
    retainedRows: rows,
    byteLimited: false,
    cellCharacterLimit: 4_096,
    truncatedCells: 0,
    warnings: [],
  }, table);
}
