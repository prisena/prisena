import { expect, spyOn, test } from "bun:test";
import { tableFromArrays } from "apache-arrow";
import { completeNativeCapabilities, createFakeHost, parquetOpenResult, queryRunEnvelope } from "./nativeHostFake";
import { performanceNative, pickerCommand, withPluginPerformance } from "./pluginFixtures";
import { documentRowsFrame, queryFrame, tabularFrame } from "./tabularFixtures";
import { pluginGridRenderKey } from "../src/api/pluginRenderPerformance";
import { pluginPerformanceLog } from "../src/api/pluginPerformance";
import { createNativeInspectorApi } from "../src/api/nativeInspectorApi";
import type { FormatOperationTransport } from "../src/api/formatOperation";
import { runInput } from "./runFixtures";

/** The file-scope rows read the recorded Parquet document names. */
const FILE_ROWS = { functionId: "parquet.preview", request: { scope: { kind: "file" } } };

test("real native Open and document rows paths export correlated, data-free stages", async () => {
  const { native, snapshots } = performanceNative("private_secret.parquet", ({ operationKey }) => {
    if (operationKey === "parquet.open.v1") {
      return { privatePayload: parquetOpenResult() };
    }
    if (operationKey === "parquet.preview.v1") {
      return { privatePayloadBytes: documentRowsFrame({ offset: 0, limit: 2, total: 2,
        table: tableFromArrays({ id: BigInt64Array.from([1n, 2n]) }) }) };
    }
    throw new Error(`Unexpected operation ${operationKey}`);
  });
  await withPluginPerformance(async () => {
    const picked = await native.pickSource("open-perf-1", "file", ["parquet"]);
    if (!picked.file) throw new Error("Expected Parquet Session");
    const preview = await native.readDocumentRows(picked.file.sessionId, FILE_ROWS, 0, 2);
    expect(preview.table.numRows).toBe(2);
    const uploaded = snapshots();
    expect(uploaded).toHaveLength(2);
    // Both follow pushed Job events and fetch one framed result. Open's
    // payload is JSON; a Preview's is one binary tabular frame. Both decode
    // the outer envelope and validate/project the inner header once.
    const stages = {
      open: ["dispatch", "jobEvents", "firstJobReading", "terminalObserved",
        "resultBridge", "envelopeParse", "envelopeValidate", "jsonDecode",
        "pluginValidate", "pluginModel", "pluginDecode", "ack"],
      dataPreview: ["dispatch", "jobEvents", "firstJobReading", "terminalObserved",
        "resultBridge", "envelopeParse", "envelopeValidate", "jsonDecode",
        "pluginValidate", "pluginModel", "tabularDecode", "pluginDecode", "ack"],
    };
    for (const [index, operation] of (["open", "dataPreview"] as const).entries()) {
      const records = uploaded[index]?.records ?? [];
      expect(new Set(records.map(record => record.operation))).toEqual(new Set([operation]));
      expect(new Set(records.map(record => record.stage))).toEqual(new Set(stages[operation]));
      for (const stage of stages[operation]) expect(records.filter(record => record.stage === stage)).toHaveLength(1);
      expect(new Set(records.map(record => record.jobId).filter(Boolean)).size).toBe(1);
    }
    expect(uploaded[0]?.records[0]?.attemptId).toBe("open-perf-1");
    expect(uploaded[1]?.records[0]?.attemptId).toMatch(/^preview-read-/);
    expect(uploaded[1]?.records.find(record => record.stage === "pluginDecode")?.jobId).toBe(pluginGridRenderKey(preview.table));
    expect(uploaded.flatMap(snapshot => snapshot.records).some(record => record.stage === "gridFirstVisible")).toBe(false);
    expect(JSON.stringify(uploaded)).not.toContain("private_secret");
    expect(JSON.stringify(uploaded)).not.toContain("/private/");
  });
});

test("rejected private Preview data flushes failure stages without its secret text", async () => {
  const { host, native, uploads, snapshots } = performanceNative("fixture.parquet", ({ operationKey }) => {
    if (operationKey === "parquet.open.v1") return { privatePayload: parquetOpenResult() };
    if (operationKey === "parquet.preview.v1") {
      return { privatePayloadBytes: tabularFrame({
        sql: "SELECT private_secret FROM data",
        sourcePath: "/private/secret.parquet",
        value: "private_secret",
      }, tableFromArrays({ private_secret: BigInt64Array.from([1n]) })) };
    }
    throw new Error(`Unexpected operation ${operationKey}`);
  });
  await withPluginPerformance(async () => {
    const picked = await native.pickSource("open-perf-failure", "file", ["parquet"]);
    if (!picked.file) throw new Error("Expected Parquet Session");
    await expect(native.readDocumentRows(picked.file.sessionId, FILE_ROWS, 0, 2))
      .rejects.toThrow();
    expect(uploads).toHaveLength(2);
    const preview = snapshots()[1];
    expect(preview?.records).toContainEqual(expect.objectContaining({
      operation: "dataPreview", stage: "pluginDecode", outcome: "failed",
    }));
    expect(preview?.records).toContainEqual(expect.objectContaining({
      operation: "dataPreview", stage: "pluginValidate", outcome: "failed",
    }));
    expect(preview?.records.filter(record => record.stage === "pluginModel")).toHaveLength(0);
    expect(preview?.records.filter(record => record.stage === "tabularDecode")).toHaveLength(1);
    expect(uploads[1]).not.toContain("private_secret");
    expect(uploads[1]).not.toContain("/private/");
    expect(preview?.records[0]?.attemptId).toMatch(/^preview-read-/);
    expect(host.commands()).toContain("discard_format_job_result");
  });
});

test("Query model timing includes header projection and final immutable Run construction once", async () => {
  const sql = "SELECT private_secret FROM data";
  const { native, uploads, snapshots } = performanceNative("private_secret.parquet", ({ command }) => {
    if (command === "dispatch_format_operation") return { privatePayload: parquetOpenResult() };
    return { privatePayloadBytes: queryFrame({ runId: "job-2", sql, targetRevision: "mtime·1",
      table: tableFromArrays({ private_secret: BigInt64Array.from([42n]) }) }), queryRun: queryRunEnvelope("job-2") };
  });
  await withPluginPerformance(async () => {
    let clocks = 0;
    const clock = spyOn(globalThis.performance, "now").mockImplementation(() => ++clocks);
    try {
      const picked = await native.pickSource("open-for-query-perf", "file", ["parquet"]);
      if (!picked.file) throw new Error("Expected Parquet Session");
      const openModel = snapshots()[0]?.records.filter(record => record.stage === "pluginModel");
      expect(openModel).toHaveLength(1);
      expect(openModel?.[0]?.durationMs).toBe(2);
      uploads.length = 0;
      const run = await native.runQuery(picked.file.sessionId, runInput(sql),
        { attemptId: "query-perf-1", onProgress() {} });
      expect(Object.isFrozen(run)).toBe(true);
      expect(Object.isFrozen(run.settings?.values)).toBe(true);
      expect(run.table.getChild("private_secret")?.get(0)).toBe(42n);
      const records = snapshots().flatMap(snapshot => snapshot.records);
      for (const stage of ["envelopeParse", "envelopeValidate", "jsonDecode", "pluginDecode",
        "pluginValidate", "pluginModel", "tabularDecode"]) {
        expect(records.filter(record => record.stage === stage)).toHaveLength(1);
      }
      expect(records.find(record => record.stage === "pluginModel"))
        .toMatchObject({ jobId: run.runId, attemptId: "query-perf-1", operation: "query", durationMs: 2 });
      expect(records.find(record => record.stage === "pluginValidate")?.durationMs).toBe(1);
      expect(records.find(record => record.stage === "tabularDecode"))
        .toMatchObject({ operation: "query", calls: 1, durationMs: 2 });
      expect(records.some(record => record.stage === "gridFirstVisible")).toBe(false);
      expect(JSON.stringify(snapshots())).not.toContain("private_secret");
      expect(JSON.stringify(snapshots())).not.toContain(sql);
    } finally {
      clock.mockRestore();
    }
  });
});

test("disabled diagnostics add no clock reads to native Open, Preview or Query", async () => {
  pluginPerformanceLog.setEnabled(false);
  const sql = "select 1";
  const host = createFakeHost({ command: pickerCommand("fixture.parquet"), job: ({ command, operationKey }) => {
    if (command === "dispatch_format_query") return {
      privatePayloadBytes: queryFrame({ runId: "job-3", sql, targetRevision: "mtime·1",
        table: tableFromArrays({ one: BigInt64Array.from([1n]) }) }), queryRun: queryRunEnvelope("job-3"),
    };
    if (operationKey === "parquet.open.v1") return { privatePayload: parquetOpenResult() };
    return { privatePayloadBytes: documentRowsFrame({ offset: 0, limit: 2, total: 2,
      table: tableFromArrays({ id: BigInt64Array.from([1n, 2n]) }) }) };
  } });
  const transport: FormatOperationTransport = async <T,>(command: string, args?: Record<string, unknown>) => {
    if (command === "submit_plugin_performance_snapshot") return undefined as T;
    return host.transport<T>(command, args);
  };
  let businessClock = 0;
  const native = createNativeInspectorApi({ capabilities: completeNativeCapabilities,
    transport, channel: host.channel, now: () => ++businessClock });
  const clock = spyOn(globalThis.performance, "now").mockImplementation(() => { throw new Error("unexpected diagnostics clock"); });
  try {
    const picked = await native.pickSource("open-with-diagnostics-off", "file", ["parquet"]);
    if (!picked.file) throw new Error("Expected Parquet Session");
    expect((await native.readDocumentRows(picked.file.sessionId, FILE_ROWS, 0, 2)).table.numRows).toBe(2);
    expect((await native.runQuery(picked.file.sessionId, runInput(sql))).table.numRows).toBe(1);
    expect(clock).not.toHaveBeenCalled();
    expect(businessClock).toBeGreaterThan(0);
    expect(pluginPerformanceLog.snapshot().records).toHaveLength(0);
  } finally {
    clock.mockRestore();
  }
});

test("a refused Open model records one failed model stage and keeps secret source facts out", async () => {
  const original = structuredClone(parquetOpenResult());
  const invalid = { ...original, overview: { ...original.overview, queryColumns: ["private_secret", "private_secret"] } };
  const { native, host, uploads, snapshots } = performanceNative("private_secret.parquet",
    () => ({ privatePayload: invalid }));
  await withPluginPerformance(async () => {
    await expect(native.pickSource("open-model-refused", "file", ["parquet"])).rejects.toThrow("repeats the query column");
    const records = snapshots().flatMap(snapshot => snapshot.records);
    expect(records.filter(record => record.stage === "pluginModel")).toEqual([
      expect.objectContaining({ operation: "open", outcome: "failed" }),
    ]);
    expect(records.filter(record => record.stage === "pluginValidate")).toHaveLength(1);
    expect(host.commands()).toContain("discard_format_job_result");
    expect(JSON.stringify(uploads)).not.toContain("private_secret");
  });
});
