import { describe, expect, test } from "bun:test";
import {
  cancelFormatJob,
  claimFormatJobResult,
  runFormatJob,
  type FormatDispatchResponse,
  type FormatJobChannel,
  type FormatOperationTransport,
} from "../src/api/formatOperation";
import { framedResponse } from "./nativeHostFake";
import { queryPerformanceContext, withPluginPerformance } from "./pluginFixtures";
import {
  PLUGIN_PERFORMANCE_SCHEMA,
  PluginPerformanceLog,
  enabledPluginPerformanceContext,
  pluginPerformanceLog,
  safePluginPerformanceCode,
  type PluginPerformanceContext,
} from "../src/api/pluginPerformance";

/** A plain dispatch Channel; the dispatch below pushes its events. */
const channel = (): FormatJobChannel => ({ onmessage() {} });

/** A dispatch whose Job's events the Host pushes after it replies. */
function pushedJob(events: unknown[]) {
  return async (target: FormatJobChannel): Promise<FormatDispatchResponse> => {
    setTimeout(() => {
      for (const event of events) target.onmessage(event);
    }, 0);
    return { jobId: "job-1" };
  };
}

function context(log: PluginPerformanceLog): PluginPerformanceContext {
  let tick = 0;
  return queryPerformanceContext(log, () => ++tick);
}

describe("opt-in plugin performance evidence", () => {
  test("the real Query path receives no context until diagnostics are enabled", async () => {
    pluginPerformanceLog.setEnabled(false);
    expect(enabledPluginPerformanceContext("query", "prisena.plugin.parquet.v1")).toBeUndefined();
    await withPluginPerformance(() => {
      expect(enabledPluginPerformanceContext("query", "prisena.plugin.parquet.v1",
        "query-attempt-1", "plugin-parquet:epoch-1"))
        .toMatchObject({ operation: "query", providerId: "prisena.plugin.parquet.v1",
          epochReference: "plugin-parquet:epoch-1" });
    });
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
    expect(log.record({ ...valid, stage: "jobRead" })).toBe(false);
    expect(log.record({ ...valid, stage: "jobEvents" })).toBe(true);
    expect(log.record({ ...valid, stage: "terminalObserved" })).toBe(true);
    expect(log.snapshot().records.map(item => item.stage)).toEqual(["jobEvents", "terminalObserved"]);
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
    const payload = new TextEncoder().encode('{"sql":"SELECT private_secret","path":"/private/secret.parquet"}');
    const transport: FormatOperationTransport = async <T,>(command: string): Promise<T> => {
      commands.push(command);
      if (command === "fetch_format_job_result") return framedResponse({
        workerJobId: "worker-job-1", payloadKind: "json", payloadBytes: payload.byteLength, publishesSession: false,
      }, payload) as T;
      if (command === "acknowledge_format_job_result") return { disposition: "claimed" } as T;
      throw new Error(`unexpected command ${command}`);
    };
    const result = await runFormatJob(pushedJob([
      { kind: "submitted", jobId: "job-1" },
      { kind: "progress", jobId: "job-1", state: "running", phase: "execute" },
      { kind: "completed", jobId: "job-1" },
    ]), { channel, performance: diagnostics });
    const claimed = await claimFormatJobResult(result.jobId, value => value,
      transport, diagnostics);
    expect(claimed.value).toEqual({ sql: "SELECT private_secret", path: "/private/secret.parquet" });
    expect(claimed.receipt.disposition).toBe("claimed");
    expect(commands).toEqual(["fetch_format_job_result", "acknowledge_format_job_result"]);
    const records = log.snapshot().records;
    expect(records.map(item => item.stage)).toEqual([
      "dispatch", "firstJobReading", "jobEvents", "terminalObserved",
      "resultBridge", "envelopeParse", "envelopeValidate", "jsonDecode", "pluginDecode", "ack",
    ]);
    // The event count, not a poll count, is what the Job's reads cost.
    expect(records.find(item => item.stage === "jobEvents")).toMatchObject({ jobId: "job-1", calls: 3 });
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
      if (command === "fetch_format_job_result") return framedResponse({
        workerJobId: "worker-job-1", payloadKind: "json", payloadBytes: 2, publishesSession: true,
      }, new TextEncoder().encode("{}")) as T;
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

  test.each(["parse", "validate"] as const)("a refused envelope records its %s boundary before claiming", async (boundary) => {
    const log = new PluginPerformanceLog();
    log.setEnabled(true);
    const commands: string[] = [];
    let decoded = false;
    const envelope = boundary === "parse" ? "{private_secret" : JSON.stringify({
      workerJobId: "worker-job-1", payloadKind: "json", payloadBytes: 2,
      publishesSession: false, private_secret: "/private/secret.parquet",
    });
    const encoded = new TextEncoder().encode(envelope);
    const frame = new Uint8Array(4 + encoded.byteLength + 2);
    new DataView(frame.buffer).setUint32(0, encoded.byteLength, false);
    frame.set(encoded, 4);
    frame.set(new TextEncoder().encode("{}"), 4 + encoded.byteLength);
    const transport: FormatOperationTransport = async <T,>(command: string): Promise<T> => {
      commands.push(command);
      if (command === "fetch_format_job_result") return frame as T;
      throw new Error(`Unexpected command ${command}`);
    };
    await expect(claimFormatJobResult("job-1", () => { decoded = true; },
      transport, context(log))).rejects.toThrow("Job result");
    expect(decoded).toBe(false);
    expect(commands).toEqual(["fetch_format_job_result"]);
    expect(log.snapshot().records.map(record => record.stage)).toEqual(boundary === "parse"
      ? ["resultBridge", "envelopeParse"]
      : ["resultBridge", "envelopeParse", "envelopeValidate"]);
    expect(log.snapshot().records.at(-1)?.outcome).toBe("failed");
    expect(JSON.stringify(log.snapshot())).not.toContain("private_secret");
    expect(JSON.stringify(log.snapshot())).not.toContain("secret.parquet");
  });

  test("a failed Job records only its fixed safe code", async () => {
    const log = new PluginPerformanceLog();
    log.setEnabled(true);
    await expect(runFormatJob(pushedJob([
      { kind: "submitted", jobId: "job-1" },
      { kind: "failed", jobId: "job-1", code: "sourceChanged", subject: "/private/secret.parquet" },
    ]), { channel, performance: context(log) })).rejects.toThrow("sourceChanged");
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
    const result = await runFormatJob(pushedJob([
      { kind: "submitted", jobId: "job-1" },
      { kind: "completed", jobId: "job-1" },
    ]), { channel, performance: {
      operation: "query", log: { record() { throw new Error("sink failed"); } },
      now: () => 1,
    } });
    expect(result.reading.state).toBe("succeeded");
  });
});
