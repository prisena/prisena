import { expect, test } from "bun:test";
import { createNativeInspectorApi } from "../src/api/nativeInspectorApi";
import { pluginPerformanceLog } from "../src/api/pluginPerformance";
import type { FormatOperationTransport } from "../src/api/formatOperation";
import { completeNativeCapabilities, createFakeHost, parquetOpenResult } from "./nativeHostFake";

test("accepted Query cancel separates control acknowledgement from terminal drain", async () => {
  let releaseWait!: () => void;
  let enteredWait!: () => void;
  const waitGate = new Promise<void>(resolve => { releaseWait = resolve; });
  const waitEntered = new Promise<void>(resolve => { enteredWait = resolve; });
  let hold = false;
  const uploads: Array<{ records: Array<Record<string, unknown>> }> = [];
  const host = createFakeHost({
    command(command) {
      if (command === "pick_local_open_source") {
        return { kind: "accepted", formatId: "parquet", displayName: "private_secret.parquet" };
      }
      throw new Error(`Unexpected command ${command}`);
    },
    job({ command }) {
      return command === "dispatch_format_operation"
        ? { privatePayload: parquetOpenResult() }
        : { progress: [{ state: "running", phase: "execute" }] };
    },
  });
  const transport: FormatOperationTransport = async <T,>(command: string, args?: Record<string, unknown>) => {
    if (command === "submit_plugin_performance_snapshot") {
      uploads.push(JSON.parse(String(args?.snapshotJson)));
      return undefined as T;
    }
    return host.transport<T>(command, args);
  };
  const native = createNativeInspectorApi({
    capabilities: completeNativeCapabilities,
    transport,
    wait: async () => { if (hold) { enteredWait(); await waitGate; } },
  });
  pluginPerformanceLog.setEnabled(true);
  try {
    const picked = await native.pickSource("open-cancel-metrics", "file", ["parquet"]);
    if (!picked.file) throw new Error("Expected Parquet Session");
    const fetchedBefore = host.commands().filter(command => command === "fetch_format_job_result").length;
    uploads.length = 0;
    hold = true;
    const running = native.runQuery(picked.file.sessionId,
      "SELECT private_secret FROM data", undefined, undefined, undefined,
      { attemptId: "cancel-attempt-1", onProgress() {} });
    await waitEntered;
    expect(await native.cancelQuery(picked.file.sessionId, "cancel-attempt-1")).toBe("accepted");
    releaseWait();
    await expect(running).rejects.toThrow("canceled");
    const records = uploads.flatMap(batch => batch.records)
      .filter(record => record.operation === "query");
    expect(records.filter(record => record.stage === "cancelControl")).toEqual([
      expect.objectContaining({ attemptId: "cancel-attempt-1", outcome: "observed", calls: 1 }),
    ]);
    expect(records.filter(record => record.stage === "cancelDrain")).toEqual([
      expect.objectContaining({ attemptId: "cancel-attempt-1", outcome: "canceled" }),
    ]);
    expect(JSON.stringify(uploads)).not.toContain("private_secret");
    expect(JSON.stringify(uploads)).not.toContain("/private/");
    expect(host.commands().filter(command => command === "fetch_format_job_result"))
      .toHaveLength(fetchedBefore);
  } finally {
    pluginPerformanceLog.setEnabled(false);
  }
});
