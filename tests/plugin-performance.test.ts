import { describe, expect, test } from "bun:test";
import {
  cancelFormatJob,
  claimFormatJobResult,
  runFormatJob,
  type FormatOperationTransport,
} from "../src/api/formatOperation";
import {
  PLUGIN_PERFORMANCE_SCHEMA,
  PluginPerformanceLog,
  enabledPluginPerformanceContext,
  pluginPerformanceLog,
  safePluginPerformanceCode,
  type PluginPerformanceContext,
} from "../src/api/pluginPerformance";

function context(log: PluginPerformanceLog): PluginPerformanceContext {
  let tick = 0;
  return {
    log,
    operation: "query",
    providerId: "prisena.plugin.parquet.v1",
    epochReference: "plugin-parquet:epoch-1",
    attemptId: "query-attempt-1",
    now: () => ++tick,
  };
}

describe("opt-in plugin performance evidence", () => {
  test("the real Query path receives no context until diagnostics are enabled", () => {
    pluginPerformanceLog.setEnabled(false);
    expect(enabledPluginPerformanceContext("query", "prisena.plugin.parquet.v1")).toBeUndefined();
    try {
      pluginPerformanceLog.setEnabled(true);
      expect(enabledPluginPerformanceContext("query", "prisena.plugin.parquet.v1",
        "query-attempt-1", "plugin-parquet:epoch-1"))
        .toMatchObject({ operation: "query", providerId: "prisena.plugin.parquet.v1",
          epochReference: "plugin-parquet:epoch-1" });
    } finally {
      pluginPerformanceLog.setEnabled(false);
    }
  });

  test("rejects sensitive fields and invalid values, then clears on disable", () => {
    const log = new PluginPerformanceLog(2);
    const valid = {
      schemaVersion: PLUGIN_PERFORMANCE_SCHEMA,
      realm: "webview",
      operation: "query",
      stage: "dispatch",
      providerId: "prisena.plugin.parquet.v1",
      epochReference: "plugin-parquet:epoch-1",
      durationMs: 3,
      calls: 1,
    };
    expect(log.record(valid)).toBe(false);
    log.setEnabled(true);
    for (const value of [
      { ...valid, sql: "SELECT secret FROM data" },
      { ...valid, sourcePath: "/private/secret.parquet" },
      { ...valid, providerId: "secret/path" },
      { ...valid, epochReference: "/private/secret" },
      { ...valid, durationMs: Number.NaN },
      { ...valid, bytes: 2 ** 40 },
      { ...valid, stage: "source-payload" },
      { ...valid, safeCode: "path/to/secret" },
    ]) expect(log.record(value)).toBe(false);
    expect(log.record(valid)).toBe(true);
    expect(log.record({ ...valid, stage: "jobRead" })).toBe(true);
    expect(log.record({ ...valid, stage: "terminalObserved" })).toBe(true);
    expect(log.snapshot().records.map(item => item.stage)).toEqual(["jobRead", "terminalObserved"]);
    expect(log.snapshot().dropped).toBe(1);
    expect(Object.isFrozen(log.snapshot().records)).toBe(true);
    expect(log.snapshot().records[0]?.epochReference).toBe("plugin-parquet:epoch-1");
    expect(JSON.stringify(log.snapshot())).not.toContain("secret");
    expect(safePluginPerformanceCode("sourceChanged")).toBe("sourceChanged");
    expect(safePluginPerformanceCode("source/secret")).toBeUndefined();
    log.setEnabled(false);
    expect(log.snapshot()).toEqual({ schemaVersion: PLUGIN_PERFORMANCE_SCHEMA, dropped: 0, records: [] });
  });

  test("records observed Query stages without changing result claim or exposing private data", async () => {
    const log = new PluginPerformanceLog();
    log.setEnabled(true);
    const diagnostics = context(log);
    const commands: string[] = [];
    let polls = 0;
    const transport: FormatOperationTransport = async <T,>(command: string): Promise<T> => {
      commands.push(command);
      if (command === "poll_format_job") {
        polls += 1;
        return (polls === 1
          ? { jobId: "job-1", state: "running", phase: "execute", resultDisposition: "unavailable",
            generationOutputDisposition: "unavailable", resultAvailable: false }
          : { jobId: "job-1", state: "succeeded", resultDisposition: "available",
            generationOutputDisposition: "unavailable", resultAvailable: true }) as T;
      }
      if (command === "fetch_format_job_result") return {
        workerJobId: "worker-job-1",
        privatePayloadJson: '{"sql":"SELECT private_secret","path":"/private/secret.parquet"}',
        publishesSession: false,
      } as T;
      if (command === "acknowledge_format_job_result") return { disposition: "claimed" } as T;
      throw new Error(`unexpected command ${command}`);
    };
    const result = await runFormatJob(
      async () => ({ disposition: "accepted", submissionSequence: 1, jobId: "job-1" }),
      { transport, wait: async () => {}, performance: diagnostics },
    );
    const claimed = await claimFormatJobResult(result.jobId, payload => payload,
      transport, diagnostics);
    expect(claimed.value).toEqual({ sql: "SELECT private_secret", path: "/private/secret.parquet" });
    expect(claimed.receipt.disposition).toBe("claimed");
    expect(commands).toEqual([
      "poll_format_job", "poll_format_job", "fetch_format_job_result", "acknowledge_format_job_result",
    ]);
    const records = log.snapshot().records;
    expect(records.map(item => item.stage)).toEqual([
      "dispatch", "jobRead", "firstJobReading", "jobRead", "terminalObserved",
      "resultBridge", "jsonDecode", "pluginDecode", "ack",
    ]);
    expect(records.find(item => item.stage === "jsonDecode")?.bytes).toBeGreaterThan(0);
    expect(records.every(item => item.durationMs >= 0)).toBe(true);
    const safe = JSON.stringify(log.snapshot());
    expect(safe).not.toContain("private_secret");
    expect(safe).not.toContain("secret.parquet");
  });

  test("a rejected private decoder retains the existing discard behavior without logging its error", async () => {
    const log = new PluginPerformanceLog();
    log.setEnabled(true);
    const commands: string[] = [];
    const transport: FormatOperationTransport = async <T,>(command: string): Promise<T> => {
      commands.push(command);
      if (command === "fetch_format_job_result") return {
        workerJobId: "worker-job-1", privatePayloadJson: "{}", publishesSession: true,
      } as T;
      if (command === "discard_format_job_result") return { disposition: "discarded" } as T;
      throw new Error(`unexpected command ${command}`);
    };
    await expect(claimFormatJobResult("job-1", () => {
      throw new Error("decoder rejected path /private/secret.parquet");
    }, transport, context(log))).rejects.toThrow("decoder rejected");
    expect(commands).toEqual(["fetch_format_job_result", "discard_format_job_result"]);
    expect(log.snapshot().records.find(item => item.stage === "pluginDecode")?.outcome).toBe("failed");
    expect(JSON.stringify(log.snapshot())).not.toContain("secret.parquet");
  });

  test("a failed Job records only its fixed safe code", async () => {
    const log = new PluginPerformanceLog();
    log.setEnabled(true);
    const transport: FormatOperationTransport = async <T,>(command: string): Promise<T> => {
      if (command !== "poll_format_job") throw new Error("unexpected call");
      return {
        jobId: "job-1", state: "failed", failureCode: "sourceChanged",
        resultDisposition: "unavailable", generationOutputDisposition: "unavailable",
        resultAvailable: false,
      } as T;
    };
    await expect(runFormatJob(
      async () => ({ disposition: "accepted", submissionSequence: 1, jobId: "job-1" }),
      { transport, performance: context(log) },
    )).rejects.toThrow("sourceChanged");
    const terminal = log.snapshot().records.find(item => item.stage === "terminalObserved");
    expect(terminal).toMatchObject({ outcome: "failed", safeCode: "sourceChanged" });
    expect(JSON.stringify(log.snapshot())).not.toContain("/private/");
  });

  test("cancellation records its own control round trip", async () => {
    const log = new PluginPerformanceLog();
    log.setEnabled(true);
    const transport: FormatOperationTransport = async <T,>(command: string): Promise<T> => {
      if (command !== "cancel_format_job") throw new Error("unexpected call");
      return { disposition: "accepted" } as T;
    };
    expect(await cancelFormatJob("job-1", transport, context(log))).toBe("accepted");
    expect(log.snapshot().records).toMatchObject([
      { stage: "cancel", jobId: "job-1", calls: 1 },
    ]);
  });

  test("a broken diagnostic sink cannot change a successful Job", async () => {
    const transport: FormatOperationTransport = async <T,>(command: string): Promise<T> => {
      if (command !== "poll_format_job") throw new Error("unexpected call");
      return { jobId: "job-1", state: "succeeded", resultDisposition: "available",
        generationOutputDisposition: "unavailable", resultAvailable: true } as T;
    };
    const result = await runFormatJob(
      async () => ({ disposition: "accepted", submissionSequence: 1, jobId: "job-1" }),
      { transport, performance: {
        operation: "query", log: { record() { throw new Error("sink failed"); } },
        now: () => 1,
      } },
    );
    expect(result.snapshot.state).toBe("succeeded");
  });
});
