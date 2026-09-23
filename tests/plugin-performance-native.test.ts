import { expect, test } from "bun:test";
import { PLUGIN_PERFORMANCE_SCHEMA, pluginPerformanceLog } from "../src/api/pluginPerformance";
import { flushNativePluginPerformance, startNativePluginPerformance } from "../src/api/pluginPerformanceNative";

test("native opt-in enables only the safe WebView snapshot and flushes it once", async () => {
  pluginPerformanceLog.setEnabled(false);
  const submitted: string[] = [];
  const transport = async <T,>(command: string, args?: Record<string, unknown>): Promise<T> => {
    if (command === "plugin_performance_mode") return true as T;
    if (command === "submit_plugin_performance_snapshot") {
      submitted.push(String(args?.snapshotJson));
      return undefined as T;
    }
    throw new Error("unexpected command");
  };
  try {
    await startNativePluginPerformance(transport);
    expect(pluginPerformanceLog.enabled).toBe(true);
    expect(pluginPerformanceLog.record({
      schemaVersion: PLUGIN_PERFORMANCE_SCHEMA,
      realm: "webview", operation: "query", stage: "jsonDecode",
      durationMs: 2, jobId: "job-1", bytes: 16,
    })).toBe(true);
    expect(pluginPerformanceLog.record({
      schemaVersion: PLUGIN_PERFORMANCE_SCHEMA,
      realm: "webview", operation: "query", stage: "jsonDecode",
      durationMs: 2, sql: "SELECT secret FROM data",
    })).toBe(false);
    await flushNativePluginPerformance(transport);
    await flushNativePluginPerformance(transport);
    expect(submitted).toHaveLength(1);
    expect(JSON.parse(submitted[0] ?? "null")).toMatchObject({
      schemaVersion: PLUGIN_PERFORMANCE_SCHEMA,
      records: [{ realm: "webview", jobId: "job-1", bytes: 16 }],
    });
    expect(submitted[0]).not.toContain("secret");
  } finally {
    pluginPerformanceLog.setEnabled(false);
  }
});

test("native mode and export failures never change Job work or retain records", async () => {
  pluginPerformanceLog.setEnabled(false);
  await startNativePluginPerformance(async () => { throw new Error("unavailable"); });
  expect(pluginPerformanceLog.enabled).toBe(false);
  await flushNativePluginPerformance(async () => { throw new Error("must not be called"); });

  try {
    pluginPerformanceLog.setEnabled(true);
    pluginPerformanceLog.record({
      schemaVersion: PLUGIN_PERFORMANCE_SCHEMA,
      realm: "webview", operation: "query", stage: "ack", durationMs: 1,
    });
    await expect(flushNativePluginPerformance(async () => {
      throw new Error("native export unavailable /private/secret.parquet");
    })).resolves.toBeUndefined();
    expect(pluginPerformanceLog.snapshot().records).toHaveLength(0);
  } finally {
    pluginPerformanceLog.setEnabled(false);
  }
});
