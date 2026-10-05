import { describe, expect, test } from "bun:test";
import { tableFromArrays, type Table } from "apache-arrow";
import {
  MAX_TABULAR_HEADER_BYTES,
  QUERY_RUN_RESULT_SCHEMA,
  decodeDocumentRowsPayload,
  decodeQueryRunPayload,
  decodeTabularFrame,
  queryRunFromPayload,
} from "../src/api/tabularPayload";
import { documentRowsFrame, recordedQueryBytes, tabularFrame } from "./tabularFixtures";
import { PARQUET_PAGES, parquetDocument } from "./documentFixtures";

const ids = () => tableFromArrays({ id: Int32Array.from([1, 2]) });

function queryHeader(patch: Record<string, unknown> = {}) {
  const recorded = recordedQueryBytes();
  const length = new DataView(recorded.buffer, recorded.byteOffset).getUint32(0, false);
  const header = JSON.parse(new TextDecoder().decode(recorded.subarray(4, 4 + length))) as Record<string, unknown>;
  return {
    ...header,
    columns: [{ name: "id", type: "Int32", typeFamily: "number" }],
    batches: [],
    coverage: {
      totalRows: 2, retainedRows: 2, totalBatches: 1, retainedBatchSummaries: 0, rowLimit: 500,
      cellCharacterLimit: 4_096, truncatedCells: 0, payloadLimitBytes: 8 * 1024 * 1024,
      rowLimited: false, byteLimited: false,
    },
    ...patch,
  };
}

describe("tabular frame decoding", () => {
  test("splits a big-endian header length, JSON header and Arrow IPC stream", () => {
    const frame = decodeTabularFrame(tabularFrame({ schemaVersion: "x" }, ids()));
    expect(frame.header).toEqual({ schemaVersion: "x" });
    expect(frame.table.numRows).toBe(2);
    expect(frame.table.getChild("id")?.get(1)).toBe(2);
  });

  test("refuses frames that break the length, UTF-8, JSON or Arrow framing", () => {
    const good = tabularFrame({ a: 1 }, ids());
    expect(() => decodeTabularFrame(good.subarray(0, 3))).toThrow("header length");
    const lying = good.slice();
    new DataView(lying.buffer).setUint32(0, good.byteLength, false);
    expect(() => decodeTabularFrame(lying)).toThrow("outside its bounds");
    const oversized = good.slice();
    new DataView(oversized.buffer).setUint32(0, MAX_TABULAR_HEADER_BYTES + 1, false);
    expect(() => decodeTabularFrame(oversized)).toThrow("outside its bounds");
    const invalidUtf8 = good.slice();
    invalidUtf8[4] = 0xff;
    expect(() => decodeTabularFrame(invalidUtf8)).toThrow("UTF-8 JSON");
    const headerOnly = good.subarray(0, 4 + new DataView(good.buffer).getUint32(0, false));
    expect(() => decodeTabularFrame(headerOnly)).toThrow("no Arrow IPC stream");
    const garbage = new Uint8Array([...headerOnly, 1, 2, 3, 4]);
    expect(() => decodeTabularFrame(garbage)).toThrow("not an Arrow IPC stream");
    expect(() => decodeTabularFrame(good, good.byteLength - 1)).toThrow("payload bound");
  });
});

describe("Query Run payloads", () => {
  test("the recorded Worker Query frame decodes into the shared Run", () => {
    const decoded = decodeQueryRunPayload(recordedQueryBytes(), null);
    expect(decoded.header.coverage.retainedRows).toBe(decoded.table.numRows);
    expect(decoded.header.columns.map(column => column.name))
      .toEqual(decoded.table.schema.fields.map(field => field.name));
    expect(decoded.header.planEvidence.artifacts.length).toBe(4);
    const run = queryRunFromPayload(decoded, {
      runId: "job-1", durationMs: 3, sql: decoded.header.sql, targetBinding: null, providerId: "prisena.plugin.parquet.v1",
    });
    expect(run.table).toBe(decoded.table);
    expect(run.totalRows).toBe(decoded.header.coverage.totalRows);
    expect(run.encodedPayloadBytes).toBe(recordedQueryBytes().byteLength);
    expect(Object.isFrozen(run)).toBe(true);
  });

  test("a Run freezes resource evidence independently of later readings or configuration", () => {
    const decoded = decodeQueryRunPayload(recordedQueryBytes(), null);
    const resources = { cohortId: "query-cohort-7", policyRevision: "settings-12", queryMemoryMib: 256, queryExecutionUnits: 4, executionWeight: 2 };
    const run = queryRunFromPayload(decoded, { runId: "job-1", durationMs: 3, sql: decoded.header.sql, targetBinding: null, providerId: "prisena.plugin.parquet.v1", resources });
    resources.queryExecutionUnits = 1;
    resources.cohortId = "query-cohort-8";
    expect(run.resources?.queryExecutionUnits).toBe(4);
    expect(run.resources?.cohortId).toBe("query-cohort-7");
    expect(Object.isFrozen(run.resources)).toBe(true);
  });

  test("refuses another Job, statement or Revision before it becomes a Run", () => {
    const bytes = recordedQueryBytes();
    const { header } = decodeQueryRunPayload(bytes, null);
    const expected = { runId: header.runId, sql: header.sql, targetRevision: header.targetRevision };
    expect(decodeQueryRunPayload(bytes, expected).header.runId).toBe(header.runId);
    for (const patch of [{ runId: "other" }, { sql: "SELECT 2" }, { targetRevision: "rev-other" }]) {
      expect(() => decodeQueryRunPayload(bytes, { ...expected, ...patch })).toThrow("accepted Run binding");
    }
  });

  test("keeps the header closed and consistent with its rows", () => {
    const frame = (patch: Record<string, unknown>) => tabularFrame(queryHeader(patch), ids());
    expect(decodeQueryRunPayload(frame({}), null).table.numRows).toBe(2);
    expect(() => decodeQueryRunPayload(frame({ extra: true }), null)).toThrow("has the undeclared field extra");
    expect(() => decodeQueryRunPayload(frame({ schemaVersion: "prisena-query-run-result-v1" }), null))
      .toThrow('must be "prisena-query-run-result-v2" at /schemaVersion');
    expect(() => decodeQueryRunPayload(frame({ columns: [{ name: "other", type: "Int32", typeFamily: "number" }] }), null))
      .toThrow("Arrow schema");
    const coverage = queryHeader().coverage as Record<string, unknown>;
    expect(() => decodeQueryRunPayload(frame({ coverage: { ...coverage, retainedRows: 3 } }), null))
      .toThrow("coverage");
    expect(() => decodeQueryRunPayload(frame({ coverage: { ...coverage, totalRows: 9 } }), null))
      .toThrow("coverage");
    expect(decodeQueryRunPayload(frame({ coverage: { ...coverage, totalRows: 9, rowLimited: true } }), null)
      .header.coverage.totalRows).toBe(9);
    expect(() => decodeQueryRunPayload(frame({ observedEngineOptions: Array.from({ length: 1_025 },
      (_, index) => ({ key: `k${index}`, value: null, description: "" })) }), null))
      .toThrow("exceeds its bound of 1024 items at /observedEngineOptions");
    expect(QUERY_RUN_RESULT_SCHEMA).toBe("prisena-query-run-result-v2");
  });
});

describe("Inspection Document rows payloads", () => {
  const frame = (patch: Parameters<typeof documentRowsFrame>[0]) => documentRowsFrame(patch);

  test("decode a window, its engine columns, its per-row facts and its notes", () => {
    const decoded = decodeDocumentRowsPayload(frame({
      offset: 0, limit: 2, total: 2, table: ids(),
      scope: [{ label: "Row Group #0", icon: "rowGroup" }],
      annotations: [{ id: "rowGroup", label: "Row Group", icon: "rowGroup", values: [0, null] }],
      notes: ["Rows are logical rows of this scope, in file order."],
    }), { offset: 0, limit: 2 });
    expect(decoded.table.numRows).toBe(2);
    expect(decoded.columns).toEqual([{ name: "id", type: "Int32", typeFamily: "number" }]);
    expect(decoded.scope).toEqual([{ label: "Row Group #0", icon: "rowGroup" }]);
    expect(decoded.annotations).toEqual([{ id: "rowGroup", label: "Row Group", icon: "rowGroup", values: [0, null] }]);
    expect(decoded.notes).toEqual(["Rows are logical rows of this scope, in file order."]);
    // A population whose length the plugin cannot state stays unknown.
    expect(decodeDocumentRowsPayload(frame({ offset: 0, limit: 2, total: null, table: ids() }),
      { offset: 0, limit: 2 }).total).toBeNull();
  });

  test("the recorded Worker Page window states its rows' own provenance", () => {
    const page = parquetDocument.rowsFrame({ functionId: "parquet.preview",
      request: { scope: { column: 0, kind: "page", page: 1, rowGroup: 0 } } });
    const decoded = decodeDocumentRowsPayload(page, { offset: 0, limit: 50 });
    expect(decoded.notes).toContain("Page-to-row mapping from the Parquet Offset Index.");
    expect(decoded.annotations.map((annotation) => [annotation.label, annotation.icon])).toEqual([["Page row", "range"]]);
    // What the rows are rows of, each level under its own icon.
    expect(decoded.scope.map((segment) => segment.icon)).toEqual(["rowGroup", "columnChunk", "page"]);
    expect(decoded.scope.at(-1)?.label).toBe("Page #1");
    const file = decodeDocumentRowsPayload(parquetDocument.rowsFrame(PARQUET_PAGES.filePreview), { offset: 0, limit: 50 });
    expect(file.annotations[0]?.values).toHaveLength(file.table.numRows);
  });

  test("refuses a window that disagrees with its request, rows or closed shape", () => {
    const decode = (patch: Partial<Parameters<typeof documentRowsFrame>[0]>, expected = { offset: 0, limit: 2 }) =>
      decodeDocumentRowsPayload(frame({ offset: 0, limit: 2, total: 2, table: ids(), ...patch }), expected);
    expect(() => decode({ offset: 1 })).toThrow("does not match its rows window");
    expect(() => decode({ limit: 3 })).toThrow("does not match its rows window");
    expect(() => decode({ total: 1 })).toThrow("does not match its rows window");
    expect(() => decode({ annotations: [{ id: "rowGroup", label: "Row Group", values: [0] }] }))
      .toThrow("annotation does not match its rows");
    expect(() => decode({ annotations: [
      { id: "rowGroup", label: "Row Group", values: [0, 0] },
      { id: "rowGroup", label: "Again", values: [0, 0] },
    ] })).toThrow("repeats or misnames an annotation");
    expect(() => decode({ annotations: Array.from({ length: 9 }, (_, index) => ({
      id: `a${index}`, label: `A${index}`, values: [0, 0],
    })) })).toThrow();
    expect(() => decode({ notes: [""] })).toThrow();
    const wide = tableFromArrays({ id: Int32Array.from([1, 2]), extra: Int32Array.from([3, 4]) });
    expect(decode({ table: wide }).columns).toHaveLength(2);
    expect(() => decodeDocumentRowsPayload(tabularFrame({ schemaVersion: "prisena-preview-rows-v2" }, ids()),
      { offset: 0, limit: 2 })).toThrow();
  });
});
