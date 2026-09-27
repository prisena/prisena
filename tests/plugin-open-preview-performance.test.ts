import { expect, test } from "bun:test";
import { createNativeInspectorApi } from "../src/api/nativeInspectorApi";
import { pluginPerformanceLog } from "../src/api/pluginPerformance";
import type { FormatOperationTransport } from "../src/api/formatOperation";
import { tableFromArrays } from "apache-arrow";
import { acceptedLocalSource, completeNativeCapabilities, createFakeHost, parquetOpenResult } from "./nativeHostFake";
import { documentRowsFrame, tabularFrame } from "./tabularFixtures";

/** The file-scope rows read the recorded Parquet document names. */
const FILE_ROWS = { functionId: "parquet.preview", request: { scope: { kind: "file" } } };

test("real native Open and document rows paths export correlated, data-free stages", async () => {
  const snapshots: Array<{ records: Array<Record<string, unknown>> }> = [];
  const host = createFakeHost({
    command(command) {
      if (command === "pick_local_open_source") {
        return acceptedLocalSource("parquet", "private_secret.parquet");
      }
      throw new Error(`Unexpected command ${command}`);
    },
    job({ operationKey }) {
      if (operationKey === "parquet.open.v1") {
        return { privatePayload: parquetOpenResult() };
      }
      if (operationKey === "parquet.preview.v1") {
        return { privatePayloadBytes: documentRowsFrame({ offset: 0, limit: 2, total: 2,
          table: tableFromArrays({ id: BigInt64Array.from([1n, 2n]) }) }) };
      }
      throw new Error(`Unexpected operation ${operationKey}`);
    },
  });
  const transport: FormatOperationTransport = async <T,>(command: string, args?: Record<string, unknown>) => {
    if (command === "submit_plugin_performance_snapshot") {
      snapshots.push(JSON.parse(String(args?.snapshotJson)));
      return undefined as T;
    }
    return host.transport<T>(command, args);
  };
  const native = createNativeInspectorApi({
    capabilities: completeNativeCapabilities,
    transport,
    channel: host.channel,
  });
  pluginPerformanceLog.setEnabled(true);
  try {
    const picked = await native.pickSource("open-perf-1", "file", ["parquet"]);
    if (!picked.file) throw new Error("Expected Parquet Session");
    const preview = await native.readDocumentRows(picked.file.sessionId, FILE_ROWS, 0, 2);
    expect(preview.table.numRows).toBe(2);
    expect(snapshots).toHaveLength(2);
    // Both follow pushed Job events and fetch one framed result. Open's
    // payload is JSON; a Preview's is one binary tabular frame whose header
    // and Arrow rows are decoded together in the decode stage.
    const stages = {
      open: ["dispatch", "jobEvents", "firstJobReading", "terminalObserved",
        "resultBridge", "jsonDecode", "pluginDecode", "ack"],
      dataPreview: ["dispatch", "jobEvents", "firstJobReading", "terminalObserved",
        "resultBridge", "pluginDecode", "ack"],
    };
    for (const [index, operation] of (["open", "dataPreview"] as const).entries()) {
      const records = snapshots[index]?.records ?? [];
      expect(new Set(records.map(record => record.operation))).toEqual(new Set([operation]));
      expect(new Set(records.map(record => record.stage))).toEqual(new Set(stages[operation]));
      expect(new Set(records.map(record => record.jobId).filter(Boolean)).size).toBe(1);
    }
    expect(snapshots[0]?.records[0]?.attemptId).toBe("open-perf-1");
    expect(snapshots[1]?.records[0]?.attemptId).toMatch(/^preview-read-/);
    expect(JSON.stringify(snapshots)).not.toContain("private_secret");
    expect(JSON.stringify(snapshots)).not.toContain("/private/");
  } finally {
    pluginPerformanceLog.setEnabled(false);
  }
});

test("rejected private Preview data flushes failure stages without its secret text", async () => {
  const uploads: string[] = [];
  const host = createFakeHost({
    command(command) {
      if (command === "pick_local_open_source") {
        return acceptedLocalSource("parquet", "fixture.parquet");
      }
      throw new Error(`Unexpected command ${command}`);
    },
    job({ operationKey }) {
      if (operationKey === "parquet.open.v1") return { privatePayload: parquetOpenResult() };
      if (operationKey === "parquet.preview.v1") {
        return { privatePayloadBytes: tabularFrame({
          sql: "SELECT private_secret FROM data",
          sourcePath: "/private/secret.parquet",
          value: "private_secret",
        }, tableFromArrays({ private_secret: BigInt64Array.from([1n]) })) };
      }
      throw new Error(`Unexpected operation ${operationKey}`);
    },
  });
  const transport: FormatOperationTransport = async <T,>(command: string, args?: Record<string, unknown>) => {
    if (command === "submit_plugin_performance_snapshot") {
      uploads.push(String(args?.snapshotJson));
      return undefined as T;
    }
    return host.transport<T>(command, args);
  };
  const native = createNativeInspectorApi({
    capabilities: completeNativeCapabilities,
    transport,
    channel: host.channel,
  });
  pluginPerformanceLog.setEnabled(true);
  try {
    const picked = await native.pickSource("open-perf-failure", "file", ["parquet"]);
    if (!picked.file) throw new Error("Expected Parquet Session");
    await expect(native.readDocumentRows(picked.file.sessionId, FILE_ROWS, 0, 2))
      .rejects.toThrow();
    expect(uploads).toHaveLength(2);
    const preview = JSON.parse(uploads[1] ?? "null");
    expect(preview.records).toContainEqual(expect.objectContaining({
      operation: "dataPreview", stage: "pluginDecode", outcome: "failed",
    }));
    expect(uploads[1]).not.toContain("private_secret");
    expect(uploads[1]).not.toContain("/private/");
    expect(preview.records[0].attemptId).toMatch(/^preview-read-/);
    expect(host.commands()).toContain("discard_format_job_result");
  } finally {
    pluginPerformanceLog.setEnabled(false);
  }
});
