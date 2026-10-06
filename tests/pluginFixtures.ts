import type { FormatOperationTransport } from "../src/api/formatOperation";
import { createNativeInspectorApi } from "../src/api/nativeInspectorApi";
import {
  pluginPerformanceLog,
  type PluginPerformanceContext,
  type PluginPerformanceLog,
} from "../src/api/pluginPerformance";
import { acceptedLocalSource, completeNativeCapabilities, createFakeHost, type FakeHostScript } from "./nativeHostFake";

/** A Host `command` that answers only the local file picker, which accepts `displayName`. */
export function pickerCommand(displayName: string): NonNullable<FakeHostScript["command"]> {
  return (command) => {
    if (command === "pick_local_open_source") return acceptedLocalSource("parquet", displayName);
    throw new Error(`Unexpected command ${command}`);
  };
}

/** One performance snapshot the native API submitted. */
export interface SubmittedPerformanceSnapshot {
  readonly records: ReadonlyArray<Record<string, unknown>>;
}

/**
 * The complete native API over a fake Host whose picker accepts
 * `displayName` and whose Jobs end as `job` says. Every performance snapshot
 * the API submits is kept in `uploads`, as the JSON text it sent.
 */
export function performanceNative(displayName: string, job: FakeHostScript["job"]) {
  const uploads: string[] = [];
  const host = createFakeHost({ command: pickerCommand(displayName), job });
  const transport: FormatOperationTransport = async <T,>(command: string, args?: Record<string, unknown>) => {
    return host.transport<T>(command, args);
  };
  const native = createNativeInspectorApi({
    capabilities: completeNativeCapabilities,
    transport,
    channel: host.channel,
    // Decoder fixture observes the local ring, not a native transport acceptance.
    flushPerformance: async () => { uploads.push(JSON.stringify(pluginPerformanceLog.snapshot())); pluginPerformanceLog.clear(); },
  });
  const snapshots = () => uploads.map((upload): SubmittedPerformanceSnapshot => JSON.parse(upload));
  return { host, native, uploads, snapshots };
}

/** Runs `body` with the application's opt-in performance log enabled. */
export async function withPluginPerformance(body: () => unknown): Promise<void> {
  pluginPerformanceLog.setEnabled(true);
  try {
    await body();
  } finally {
    pluginPerformanceLog.setEnabled(false);
  }
}

/** One Query attempt of the default plugin, as a probe or a Job primitive records it. */
export function queryPerformanceContext(log: PluginPerformanceLog, now: () => number): PluginPerformanceContext {
  return {
    log,
    operation: "query",
    attemptId: "query-attempt-1",
    providerId: "prisena.plugin.parquet.v1",
    epochReference: "plugin-parquet:epoch-1",
    now,
  };
}
