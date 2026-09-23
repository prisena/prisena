import { expect, test } from "bun:test";
import { createNativeInspectorApi } from "../src/api/nativeInspectorApi";
import { pluginPerformanceLog } from "../src/api/pluginPerformance";
import type { FormatOperationTransport } from "../src/api/formatOperation";
import { completeNativeCapabilities, createFakeHost, parquetOpenResult } from "./nativeHostFake";

test("real native Open and Parquet Preview paths export correlated, data-free stages", async () => {
  const snapshots: Array<{ records: Array<Record<string, unknown>> }> = [];
  const host = createFakeHost({
    command(command) {
      if (command === "pick_local_open_source") {
        return { kind: "accepted", formatId: "parquet", displayName: "private_secret.parquet" };
      }
      throw new Error(`Unexpected command ${command}`);
    },
    job({ operationKey }) {
      if (operationKey === "parquet.open.v1") {
        return { privatePayload: parquetOpenResult() };
      }
      if (operationKey === "parquet.preview.v1") {
        return { privatePayload: {
          kind: "rows", evidenceOrigin: "native", semantics: "logicalRows",
          offset: 0, limit: 2, total: 2,
          columns: [{ name: "id", dataType: "Int64", typeFamily: "integer" }],
          rows: [[1], [2]], rowGroupOrdinals: [0, 0], pageOrdinals: [null, null],
          pageRowOffsets: [null, null], capturedLeafColumns: 1, totalLeafColumns: 1,
          byteLimited: false, warnings: [],
        } };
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
    wait: async () => {},
  });
  pluginPerformanceLog.setEnabled(true);
  try {
    const picked = await native.pickSource("open-perf-1", "file", ["parquet"]);
    if (!picked.file) throw new Error("Expected Parquet Session");
    const preview = await native.previewParquetData(picked.file.sessionId, { kind: "file" }, 0, 2,
      undefined, "preview-ui-42");
    expect(preview.kind).toBe("rows");
    expect(snapshots).toHaveLength(2);
    for (const [index, operation] of ["open", "dataPreview"].entries()) {
      const records = snapshots[index]?.records ?? [];
      expect(new Set(records.map(record => record.operation))).toEqual(new Set([operation]));
      expect(new Set(records.map(record => record.stage))).toEqual(new Set([
        "dispatch", "jobRead", "firstJobReading", "terminalObserved",
        "resultBridge", "jsonDecode", "pluginDecode", "ack",
      ]));
      expect(new Set(records.map(record => record.jobId).filter(Boolean)).size).toBe(1);
    }
    expect(snapshots[0]?.records[0]?.attemptId).toBe("open-perf-1");
    expect(snapshots[1]?.records[0]?.attemptId).toBe("preview-ui-42");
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
        return { kind: "accepted", formatId: "parquet", displayName: "fixture.parquet" };
      }
      throw new Error(`Unexpected command ${command}`);
    },
    job({ operationKey }) {
      if (operationKey === "parquet.open.v1") return { privatePayload: parquetOpenResult() };
      if (operationKey === "parquet.preview.v1") {
        return { privatePayload: {
          sql: "SELECT private_secret FROM data",
          sourcePath: "/private/secret.parquet",
          value: "private_secret",
        } };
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
    wait: async () => {},
  });
  pluginPerformanceLog.setEnabled(true);
  try {
    const picked = await native.pickSource("open-perf-failure", "file", ["parquet"]);
    if (!picked.file) throw new Error("Expected Parquet Session");
    await expect(native.previewParquetData(picked.file.sessionId, { kind: "file" }, 0, 2,
      undefined, "/private/secret"))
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
