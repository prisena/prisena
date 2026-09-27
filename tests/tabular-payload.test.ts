import { describe, expect, test } from "bun:test";
import { tableFromArrays, type Table } from "apache-arrow";
import {
  MAX_TABULAR_HEADER_BYTES,
  PREVIEW_ROWS_SCHEMA,
  QUERY_RUN_RESULT_SCHEMA,
  decodePreviewPayload,
  decodeQueryRunPayload,
  decodeTabularFrame,
  queryRunFromPayload,
} from "../src/api/tabularPayload";
import { recordedPayloadBytes, recordedPayloads, tabularFrame } from "./tabularFixtures";

const ids = () => tableFromArrays({ id: Int32Array.from([1, 2]) });

function previewHeader(patch: Record<string, unknown> = {}) {
  return {
    schemaVersion: PREVIEW_ROWS_SCHEMA,
    scope: { kind: "file" },
    kind: "rows",
    evidenceOrigin: "native",
    semantics: "logicalRows",
    offset: 0,
    limit: 2,
    total: 2,
    columns: [{ name: "id", type: "Int32", typeFamily: "number" }],
    positions: { rowGroupOrdinals: [0, 0], pageOrdinals: [null, null], pageRowOffsets: [null, null] },
    capturedLeafColumns: 1,
    totalLeafColumns: 1,
    retainedRows: 2,
    byteLimited: false,
    cellCharacterLimit: 4_096,
    truncatedCells: 0,
    warnings: [],
    ...patch,
  };
}

function queryHeader(patch: Record<string, unknown> = {}) {
  const recorded = recordedPayloadBytes("query-run.bin");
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
    const decoded = recordedPayloads.query;
    expect(decoded.header.coverage.retainedRows).toBe(decoded.table.numRows);
    expect(decoded.header.columns.map(column => column.name))
      .toEqual(decoded.table.schema.fields.map(field => field.name));
    expect(decoded.header.planEvidence.artifacts.length).toBe(4);
    const run = queryRunFromPayload(decoded, {
      runId: "job-1", durationMs: 3, sql: decoded.header.sql, targetBinding: null, providerId: "prisena.plugin.parquet.v1",
    });
    expect(run.table).toBe(decoded.table);
    expect(run.totalRows).toBe(decoded.header.coverage.totalRows);
    expect(run.encodedPayloadBytes).toBe(recordedPayloadBytes("query-run.bin").byteLength);
    expect(Object.isFrozen(run)).toBe(true);
  });

  test("refuses another Job, statement or Revision before it becomes a Run", () => {
    const bytes = recordedPayloadBytes("query-run.bin");
    const { header } = recordedPayloads.query;
    const expected = { runId: header.runId, sql: header.sql, targetRevision: header.targetRevision };
    expect(decodeQueryRunPayload(bytes, expected).header.runId).toBe(header.runId);
    for (const patch of [{ runId: "other" }, { sql: "SELECT 2" }, { targetRevision: "rev-other" }]) {
      expect(() => decodeQueryRunPayload(bytes, { ...expected, ...patch })).toThrow("accepted Run binding");
    }
  });

  test("keeps the header closed and consistent with its rows", () => {
    const frame = (patch: Record<string, unknown>) => tabularFrame(queryHeader(patch), ids());
    expect(decodeQueryRunPayload(frame({}), null).table.numRows).toBe(2);
    expect(() => decodeQueryRunPayload(frame({ extra: true }), null)).toThrow("undeclared fields");
    expect(() => decodeQueryRunPayload(frame({ schemaVersion: "prisena-query-run-result-v1" }), null))
      .toThrow("unsupported Query schema");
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
      (_, index) => ({ key: `k${index}`, value: null, description: "" })) }), null)).toThrow("bounded list");
    expect(QUERY_RUN_RESULT_SCHEMA).toBe("prisena-query-run-result-v2");
  });
});

describe("Preview payloads", () => {
  test("decode a window, its engine columns and its row positions", () => {
    const decoded = decodePreviewPayload(tabularFrame(previewHeader(), ids()), {
      scope: { kind: "file" }, offset: 0, limit: 2,
    });
    expect(decoded.kind).toBe("rows");
    if (decoded.kind !== "rows") return;
    expect(decoded.table.numRows).toBe(2);
    expect(decoded.positions).toEqual({
      kind: "parquet", rowGroupOrdinals: [0, 0], pageOrdinals: [null, null], pageRowOffsets: [null, null],
    });
    expect(decoded.columns).toEqual([{ name: "id", type: "Int32", typeFamily: "number" }]);
  });

  test("the recorded Worker Page window keeps Page range provenance", () => {
    const page = recordedPayloads.previews.page;
    expect(page.kind).toBe("rows");
    if (page.kind !== "rows") return;
    expect(page.semantics).toBe("pageRows");
    expect(page.positions.kind === "parquet" && page.positions.rowRangeSource).toBeTruthy();
    expect(recordedPayloads.pageUnavailable.kind).toBe("unavailable");
  });

  test("refuses a window that disagrees with its request, rows or closed shape", () => {
    const request = { scope: { kind: "file" as const }, offset: 0, limit: 2 };
    const decode = (patch: Record<string, unknown>, table: Table = ids()) =>
      decodePreviewPayload(tabularFrame(previewHeader(patch), table), request);
    expect(() => decode({ extra: 1 })).toThrow("undeclared fields");
    expect(() => decode({ scope: { kind: "rowGroup", rowGroup: 0 } })).toThrow("Preview request");
    expect(() => decode({ offset: 1 })).toThrow("pagination bounds");
    expect(() => decode({ limit: 3 })).toThrow("pagination bounds");
    expect(() => decode({ retainedRows: 1 })).toThrow("pagination bounds");
    expect(() => decode({ semantics: "pageRows" })).toThrow("requested preview scope");
    expect(() => decode({ positions: { rowGroupOrdinals: [0], pageOrdinals: [null, null], pageRowOffsets: [null, null] } }))
      .toThrow("row positions");
    expect(() => decode({ positions: { rowGroupOrdinals: [0, 0], pageOrdinals: [1, 1], pageRowOffsets: [0, 1] } }))
      .toThrow("outside a Page-addressable scope");
    expect(() => decode({ capturedLeafColumns: 65, totalLeafColumns: 65 })).toThrow("leaf-column counts");
    expect(() => decode({ cellCharacterLimit: 0 })).toThrow("cell bound");
    const wide = tableFromArrays({ id: Int32Array.from([1, 2]), extra: Int32Array.from([3, 4]) });
    expect(() => decode({}, wide)).toThrow("Arrow schema");
  });

  test("refuses row positions outside the requested Row Group, Page or Page-local window", () => {
    const pageScope = { kind: "page" as const, rowGroup: 0, column: 1, page: 1 };
    const pageHeader = (positions: Record<string, unknown>, patch: Record<string, unknown> = {}) => previewHeader({
      scope: pageScope, semantics: "pageRows", offset: 1, limit: 3, total: 10, retainedRows: 2,
      positions: { rowRangeSource: "offsetIndex", ...positions }, ...patch,
    });
    const page = (positions: Record<string, unknown>) => decodePreviewPayload(
      tabularFrame(pageHeader(positions), ids()), { scope: pageScope, offset: 1, limit: 3 });
    expect(page({ rowGroupOrdinals: [0, 0], pageOrdinals: [1, 1], pageRowOffsets: [1, 2] }).kind).toBe("rows");
    expect(() => page({ rowGroupOrdinals: [0, 0], pageOrdinals: [2, 2], pageRowOffsets: [1, 2] }))
      .toThrow("requested physical Page window");
    expect(() => page({ rowGroupOrdinals: [0, 0], pageOrdinals: [1, 1], pageRowOffsets: [2, 3] }))
      .toThrow("requested physical Page window");
    expect(() => page({ rowGroupOrdinals: [1, 1], pageOrdinals: [1, 1], pageRowOffsets: [1, 2] }))
      .toThrow("requested Row Group");
    expect(() => decodePreviewPayload(tabularFrame(pageHeader({
      rowGroupOrdinals: [0, 0], pageOrdinals: [1, 1], pageRowOffsets: [1, 2], rowRangeSource: undefined,
    }), ids()), { scope: pageScope, offset: 1, limit: 3 })).toThrow("inconsistent Page row evidence");

    const columnScope = { kind: "columnChunk" as const, rowGroup: 0, column: 1 };
    const column = (positions: Record<string, unknown>) => decodePreviewPayload(tabularFrame(previewHeader({
      scope: columnScope, semantics: "columnValues", total: 10, positions,
    }), ids()), { scope: columnScope, offset: 0, limit: 2 });
    expect(column({ rowGroupOrdinals: [0, 0], pageOrdinals: [0, 1], pageRowOffsets: [9, 0] }).kind).toBe("rows");
    expect(() => column({ rowGroupOrdinals: [0, 0], pageOrdinals: [0, 0], pageRowOffsets: [1, 5] }))
      .toThrow("non-contiguous");
    expect(() => column({ rowGroupOrdinals: [0, 0], pageOrdinals: [0, 0], pageRowOffsets: [null, 1] }))
      .toThrow("inconsistent Page ownership");
  });

  test("an unavailable window carries no rows", () => {
    const unavailable = {
      schemaVersion: PREVIEW_ROWS_SCHEMA, scope: { kind: "file" }, kind: "unavailable",
      evidenceOrigin: "native", code: "pageNotData", message: "No logical rows", warnings: [],
    };
    const request = { scope: { kind: "file" as const }, offset: 0, limit: 2 };
    const empty = tableFromArrays({});
    const decoded = decodePreviewPayload(tabularFrame(unavailable, empty), request);
    expect(decoded).toMatchObject({ kind: "unavailable", code: "pageNotData" });
    expect(() => decodePreviewPayload(tabularFrame(unavailable, ids()), request)).toThrow("carries rows");
  });
});
