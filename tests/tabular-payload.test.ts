import { describe, expect, spyOn, test } from "bun:test";
import { tableFromArrays, tableToIPC, type Table } from "apache-arrow";
import {
  MAX_TABULAR_HEADER_BYTES,
  QUERY_RUN_RESULT_SCHEMA,
  decodeDocumentRowsPayload,
  decodeQueryRunPayload,
  decodeTabularFrame,
  queryRunFromPayload,
} from "../src/api/tabularPayload";
import { documentRowsFrame, recordedQueryBytes, recordedRunEvidence, tabularFrame } from "./tabularFixtures";
import { PARQUET_PAGES, parquetDocument } from "./documentFixtures";
import { PluginPerformanceLog, type PluginPayloadPerformance } from "../src/api/pluginPerformance";
import { WireValidationError } from "../src/api/wire";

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
  test("keeps schema-qualified table labels opaque with independent count and UTF-8 bounds", () => {
    const exact = `"${'"'.repeat(2_048)}"."${'"'.repeat(2_048)}"`;
    expect(exact.length).toBe(4_101);
    const frame = (tables: string[]) => tabularFrame(queryHeader({ tables }), ids());
    const labels = Array.from({ length: 256 }, (_, index) => `"schema.${index}"."data"`);
    labels[0] = exact;
    expect(decodeQueryRunPayload(frame(labels), null).header.tables).toEqual(labels);
    expect(() => decodeQueryRunPayload(frame([...labels, '"extra"."table"']), null)).toThrow();
    expect(() => decodeQueryRunPayload(frame(["界".repeat(1_367) + "x"]), null)).toThrow("UTF-8 byte bound");
  });

  test("the recorded Worker Query frame decodes into the shared Run, its evidence beside it", () => {
    const decoded = decodeQueryRunPayload(recordedQueryBytes(), null);
    expect(decoded.header.coverage.retainedRows).toBe(decoded.table.numRows);
    expect(decoded.header.columns.map(column => column.name))
      .toEqual(decoded.table.schema.fields.map(field => field.name));
    // The v3 header describes the Results alone (#656 scenario 30).
    expect("planEvidence" in decoded.header).toBe(false);
    const evidence = recordedRunEvidence();
    const run = queryRunFromPayload(decoded, {
      runId: "job-1", durationMs: 3, sql: decoded.header.sql, targetBinding: null, providerId: "prisena.plugin.parquet.v1",
      evidence,
    });
    expect(run.evidence).toBe(evidence);
    expect(run.evidence.plan.artifacts).toHaveLength(4);
    expect(run.table).toBe(decoded.table);
    expect(run.totalRows).toBe(decoded.header.coverage.totalRows);
    expect(run.encodedPayloadBytes).toBe(recordedQueryBytes().byteLength);
    expect(Object.isFrozen(run)).toBe(true);
  });

  test("a Run freezes resource evidence independently of later readings or configuration", () => {
    const decoded = decodeQueryRunPayload(recordedQueryBytes(), null);
    const resources = { cohortId: "query-cohort-7", policyRevision: "settings-12", queryMemoryMib: 256, queryExecutionUnits: 4, executionWeight: 2 };
    const run = queryRunFromPayload(decoded, { runId: "job-1", durationMs: 3, sql: decoded.header.sql, targetBinding: null, providerId: "prisena.plugin.parquet.v1", resources, evidence: recordedRunEvidence() });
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
    expect(() => decodeQueryRunPayload(frame({ schemaVersion: "prisena-query-run-result-v2" }), null))
      .toThrow('must be "prisena-query-run-result-v3" at /schemaVersion');
    // The retired V2 header's plan evidence is an undeclared field now.
    expect(() => decodeQueryRunPayload(frame({ planEvidence: {} }), null)).toThrow("has the undeclared field planEvidence");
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
    expect(QUERY_RUN_RESULT_SCHEMA).toBe("prisena-query-run-result-v3");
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

describe("opt-in tabular decode timings", () => {
  function timings() {
    const log = new PluginPerformanceLog();
    log.setEnabled(true);
    let clocks = 0;
    const performance: PluginPayloadPerformance = {
      context: { log, operation: "query", attemptId: "query-attempt-1", now: () => ++clocks },
      jobId: "job-query-1",
    };
    return { log, performance, clocks: () => clocks };
  }

  test("a Query reports each phase once and sums only Arrow decode and Arrow/header checks", () => {
    const { log, performance, clocks } = timings();
    const payload = recordedQueryBytes();
    const observed = decodeQueryRunPayload(payload, null, performance);
    const plain = decodeQueryRunPayload(payload, null);
    expect(observed.header).toEqual(plain.header);
    expect(tableToIPC(observed.table, "stream")).toEqual(tableToIPC(plain.table, "stream"));
    expect(Object.isFrozen(observed)).toBe(true);
    expect(Object.isFrozen(observed.header)).toBe(true);
    const records = log.snapshot().records;
    expect(records.map(record => record.stage).sort())
      .toEqual(["jsonDecode", "pluginModel", "pluginValidate", "tabularDecode"]);
    for (const record of records) {
      expect(record.jobId).toBe("job-query-1");
      expect(record.attemptId).toBe("query-attempt-1");
      expect(record.outcome ?? "observed").toBe("observed");
    }
    expect(records.find(record => record.stage === "pluginValidate")?.durationMs).toBe(1);
    expect(records.find(record => record.stage === "pluginModel")?.durationMs).toBe(1);
    expect(records.find(record => record.stage === "tabularDecode"))
      .toMatchObject({ durationMs: 2, bytes: payload.byteLength, calls: observed.table.batches.length });
    expect(clocks()).toBe(10);
    const serialized = JSON.stringify(records);
    expect(serialized).not.toContain(observed.header.sql);
    expect(serialized).not.toContain(observed.header.targetRevision);
  });

  test("a rows window sums separate request and model scopes without duplicate records", () => {
    const { log, performance, clocks } = timings();
    const payload = documentRowsFrame({ offset: 0, limit: 2, total: 2, table: ids() });
    const observed = decodeDocumentRowsPayload(payload, { offset: 0, limit: 2 }, "native", performance);
    const plain = decodeDocumentRowsPayload(payload, { offset: 0, limit: 2 });
    expect(observed.columns).toEqual(plain.columns);
    expect(observed.table.toArray()).toEqual(plain.table.toArray());
    const records = log.snapshot().records;
    expect(records.map(record => record.stage).sort())
      .toEqual(["jsonDecode", "pluginModel", "pluginValidate", "tabularDecode"]);
    expect(records.find(record => record.stage === "pluginModel")?.durationMs).toBe(2);
    expect(records.find(record => record.stage === "tabularDecode"))
      .toMatchObject({ durationMs: 2, bytes: payload.byteLength, calls: observed.table.batches.length });
    expect(clocks()).toBe(12);
  });

  test("a generated schema refusal remains a WireValidationError and does not start model construction", () => {
    const { log, performance } = timings();
    const payload = tabularFrame(queryHeader({ extra: true }), ids());
    expect(() => decodeQueryRunPayload(payload, null, performance)).toThrow(WireValidationError);
    const records = log.snapshot().records;
    expect(records.map(record => record.stage).sort()).toEqual(["jsonDecode", "pluginValidate", "tabularDecode"]);
    expect(records.find(record => record.stage === "pluginValidate")?.outcome).toBe("failed");
    expect(records.find(record => record.stage === "tabularDecode"))
      .toMatchObject({ durationMs: 1, outcome: "observed", bytes: payload.byteLength, calls: 1 });
  });

  test("a mismatch with Arrow is attributed to tabularDecode, preserving refusal order", () => {
    const { log, performance } = timings();
    const payload = tabularFrame(queryHeader({
      columns: [{ name: "other", type: "Int32", typeFamily: "number" }],
      tables: ["repeated", "repeated"],
    }), ids());
    expect(() => decodeQueryRunPayload(payload, null, performance)).toThrow("columns disagree with the Arrow schema");
    const records = log.snapshot().records;
    expect(records.map(record => record.stage).sort()).toEqual(["jsonDecode", "pluginValidate", "tabularDecode"]);
    expect(records.find(record => record.stage === "pluginValidate")?.outcome ?? "observed").toBe("observed");
    expect(records.find(record => record.stage === "tabularDecode"))
      .toMatchObject({ durationMs: 2, outcome: "failed", calls: 1 });
  });

  test("request and annotation refusals are model failures, with no payload or raw error in records", () => {
    for (const mismatch of ["request", "annotation"] as const) {
      const { log, performance } = timings();
      const payload = documentRowsFrame({ offset: 0, limit: 2, total: 2, table: ids(),
        ...(mismatch === "annotation" ? { annotations: [{ id: "rowGroup", label: "secret-label", values: [0] }] } : {}) });
      expect(() => decodeDocumentRowsPayload(payload,
        { offset: mismatch === "request" ? 1 : 0, limit: 2 }, "native", performance))
        .toThrow(mismatch === "request" ? "does not match its rows window" : "annotation does not match its rows");
      const records = log.snapshot().records;
      expect(records.find(record => record.stage === "pluginModel")?.outcome).toBe("failed");
      expect(records.find(record => record.stage === "tabularDecode")?.outcome).toBe("observed");
      expect(records.filter(record => record.stage === "pluginModel")).toHaveLength(1);
      expect(JSON.stringify(records)).not.toContain("secret-label");
      expect(JSON.stringify(records)).not.toContain("does not match its rows window");
    }
  });

  test("the frame decoder records only reached phases when UTF-8 JSON or Arrow decoding fails", () => {
    const payload = tabularFrame({ schemaVersion: "x" }, ids());
    const invalidJson = payload.slice();
    invalidJson[4] = 0xff;
    const jsonTimings = timings();
    expect(() => decodeTabularFrame(invalidJson, undefined, jsonTimings.performance)).toThrow("header is not UTF-8 JSON");
    expect(jsonTimings.log.snapshot().records).toHaveLength(1);
    expect(jsonTimings.log.snapshot().records[0]).toMatchObject({ stage: "jsonDecode", outcome: "failed" });

    const headerLength = new DataView(payload.buffer).getUint32(0, false);
    const invalidArrow = payload.slice(0, 4 + headerLength + 16);
    new DataView(invalidArrow.buffer).setUint32(4 + headerLength + 4, 0x7fffffff, true);
    const arrowTimings = timings();
    expect(() => decodeTabularFrame(invalidArrow, undefined, arrowTimings.performance)).toThrow("body is not an Arrow IPC stream");
    expect(arrowTimings.log.snapshot().records.map(record => record.stage)).toEqual(["jsonDecode", "tabularDecode"]);
    expect(arrowTimings.log.snapshot().records[1])
      .toMatchObject({ stage: "tabularDecode", outcome: "failed", bytes: invalidArrow.byteLength });
    expect(arrowTimings.log.snapshot().records[1]?.calls).toBeUndefined();
  });

  test("without a diagnostics context all tabular entry points read no clock", () => {
    const queryPayload = recordedQueryBytes();
    const rowsPayload = documentRowsFrame({ offset: 0, limit: 2, total: 2, table: ids() });
    const clock = spyOn(globalThis.performance, "now").mockImplementation(() => { throw new Error("unexpected clock read"); });
    try {
      expect(decodeTabularFrame(queryPayload).table.numRows).toBeGreaterThan(0);
      expect(decodeQueryRunPayload(queryPayload, null).table.numRows).toBeGreaterThan(0);
      expect(decodeDocumentRowsPayload(rowsPayload, { offset: 0, limit: 2 }).table.numRows).toBe(2);
      expect(clock).not.toHaveBeenCalled();
    } finally {
      clock.mockRestore();
    }
  });

  test("a diagnostics sink or clock failure cannot change a decoded result", () => {
    const payload = recordedQueryBytes();
    let clocks = 0;
    const brokenSink: PluginPayloadPerformance = {
      context: { operation: "query", log: { record: () => { throw new Error("unavailable"); } }, now: () => ++clocks },
    };
    const observed = decodeQueryRunPayload(payload, null, brokenSink);
    expect(observed.header).toEqual(decodeQueryRunPayload(payload, null).header);
    const brokenClock: PluginPayloadPerformance = {
      context: { operation: "query", log: { record: () => true }, now: () => { throw new Error("unavailable"); } },
    };
    expect(decodeQueryRunPayload(payload, null, brokenClock).header).toEqual(observed.header);
  });
});
