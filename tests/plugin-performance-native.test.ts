import { expect, test } from "bun:test";
import type { PerformanceCapturePreviewV1, PerformanceCaptureStateView, PerformanceSegmentRequestV1, PluginPerformanceCode } from "../src/generated/wire/types";
import { PerformanceCaptureClient, type PerformanceCapturePorts } from "../src/api/performanceCapture";
import { PLUGIN_PERFORMANCE_SCHEMA, pluginPerformanceLog, enabledPluginPerformanceContext } from "../src/api/pluginPerformance";

const state = (patch: Partial<PerformanceCaptureStateView> = {}): PerformanceCaptureStateView => ({
  stateSequence: 1, captureGeneration: 0, phase: "off", stderrMode: false, recordedHere: false,
  extendUntilJobsSettle: false, recordingAvailable: true, watchingAvailable: true, frozenRecords: 0, ...patch,
});
function fixture(initial = state()) {
  pluginPerformanceLog.setEnabled(false);
  let current = initial, time = performance.now(), ticket = 0;
  const calls: Array<{ command: string; args: unknown }> = [];
  const listeners = new Map<string, (payload: unknown) => void>();
  const timers = new Map<number, { callback: () => void; delay: number }>();
  let timerId = 0;
  let failSubmit = false;
  let deferredProbe: Promise<void> | undefined;
  let releaseProbe: (() => void) | undefined;
  let deferredSubmit: Promise<void> | undefined;
  let releaseSubmit: (() => void) | undefined;
  const ports: PerformanceCapturePorts = {
    async invoke(command, args) {
      const raw: Record<string, unknown> | undefined = args instanceof Uint8Array ? JSON.parse(new TextDecoder().decode(args)) as Record<string, unknown> : args && !Array.isArray(args) && !(args instanceof ArrayBuffer) ? args as Record<string, unknown> : undefined;
      calls.push({ command, args });
      if (command === "performance_capture_state") return current;
      if (command === "control_performance_capture") { current = state({ stateSequence: current.stateSequence + 1, captureGeneration: 2, phase: "recording", recordedHere: true }); return current; }
      if (command === "performance_clock_probe") { const deferred = deferredProbe; deferredProbe = undefined; await deferred; return { captureGeneration: raw?.captureGeneration, ticket: ++ticket, hostReceiveUs: 0, hostSendUs: 0 }; }
      if (command === "submit_performance_segment") {
        const deferred = deferredSubmit; deferredSubmit = undefined;
        await deferred;
        if (failSubmit) throw new Error("/private/secret SELECT value");
        const records = raw?.records;
        return { disposition: "accepted", acceptedRecords: Array.isArray(records) ? records.length : 0, droppedRecords: 0 };
      }
      if (command === "export_performance_capture") return "canceled";
      throw new Error("unexpected command");
    },
    async listen(name, receive) { listeners.set(name, receive); return () => { listeners.delete(name); }; },
    now: () => time,
    timer(callback, delay) { const id = ++timerId; timers.set(id, { callback, delay }); return id as unknown as ReturnType<typeof setTimeout>; },
    cancelTimer(handle) { timers.delete(handle as unknown as number); },
  };
  const client = new PerformanceCaptureClient(ports);
  return { client, calls, timers, listeners, advance(ms: number) { time += ms; }, fail() { failSubmit = true; },
    deferNextProbe() { deferredProbe = new Promise<void>(resolve => { releaseProbe = resolve; }); },
    releaseProbe() { releaseProbe?.(); },
    deferNextSubmit() { deferredSubmit = new Promise<void>(resolve => { releaseSubmit = resolve; }); },
    releaseSubmit() { releaseSubmit?.(); },
    fireTimer(delay: number) { const entry = [...timers].find(([, timer]) => timer.delay === delay); if (!entry) throw new Error("Missing timer"); timers.delete(entry[0]); entry[1].callback(); },
    segments: () => calls.filter(c => c.command === "submit_performance_segment").map(c => JSON.parse(new TextDecoder().decode(c.args as Uint8Array)) as PerformanceSegmentRequestV1) };
}
const record = (wide = false) => pluginPerformanceLog.record({ schemaVersion: PLUGIN_PERFORMANCE_SCHEMA, realm: "webview", operation: "query", stage: "jsonDecode", durationMs: 2,
  ...(wide ? { providerId: `p${"a".repeat(95)}`, epochReference: `e${"a".repeat(95)}`, attemptId: `a${"a".repeat(95)}`, jobId: `j${"a".repeat(95)}` } : { jobId: "job-1", bytes: 16 }) });

test("Off has no clock, timer, probe or segment work; other owners remain disabled", async () => {
  const f = fixture(); await f.client.start(); await f.client.flush();
  expect(pluginPerformanceLog.enabled).toBe(false); expect(f.timers.size).toBe(0);
  expect(f.calls.map(c => c.command)).toEqual(["performance_capture_state"]);
  f.client.apply(state({ stateSequence: 2, phase: "recording", captureGeneration: 1, recordedHere: false }));
  expect(pluginPerformanceLog.enabled).toBe(false); f.client.dispose();
});
test("capture uses four timestamp probes and one generated raw segment, no repeated payload", async () => {
  const f = fixture(state({ phase: "recording", captureGeneration: 1, recordedHere: true }));
  try { await f.client.start(); expect(record()).toBe(true); await f.client.flush(); await f.client.flush();
    expect(f.segments()).toHaveLength(1); const segment = f.segments()[0];
    expect(segment).toMatchObject({ schemaVersion: "prisena-performance-segment-v1", captureGeneration: 1, sequence: 1, presentation: { kind: "owner" }, records: [{ stage: "jsonDecode", jobId: "job-1", bytes: 16 }] });
    expect(segment?.clockProbes).toHaveLength(2); expect(Object.keys(segment?.clockProbes[0] ?? {}).sort()).toEqual(["clientReceiveMs", "clientSendMs", "hostReceiveUs", "hostSendUs", "ticket"]);
    expect(f.calls.find(c => c.command === "submit_performance_segment")?.args).toBeInstanceOf(Uint8Array);
  } finally { f.client.dispose(); }
});
test("generation rejects stale state and stale contexts; Off cancels all timers", async () => {
  const f = fixture(state({ phase: "recording", captureGeneration: 1, recordedHere: true }));
  try { await f.client.start(); const context = enabledPluginPerformanceContext("query");
    f.client.apply(state({ stateSequence: 2, phase: "watching", captureGeneration: 2, recordedHere: true }));
    expect(context?.samplerLive?.()).toBe(false);
    f.client.apply(state({ stateSequence: 1, phase: "recording", captureGeneration: 1, recordedHere: true }));
    expect(f.client.snapshot().captureGeneration).toBe(2);
    f.client.apply(state({ stateSequence: 3 })); expect(f.timers.size).toBe(0); expect(pluginPerformanceLog.enabled).toBe(false);
  } finally { f.client.dispose(); }
});
test("final flush splits widest records by actual bytes and never sends more than four segments", async () => {
  const f = fixture(state({ phase: "recording", captureGeneration: 1, recordedHere: true }));
  try { await f.client.start(); for (let i = 0; i < 1024; i++) record(true);
    await f.client.flush(true); const segments = f.segments(); expect(segments.length).toBeLessThanOrEqual(4); expect(segments.length).toBeGreaterThan(1);
    for (const segment of segments) { expect(segment.records.length).toBeLessThanOrEqual(256); expect(new TextEncoder().encode(JSON.stringify(segment)).length).toBeLessThanOrEqual(64 * 1024); }
    expect(segments.at(-1)?.final).toBe(true); expect(segments.reduce((n,s) => n+s.records.length+s.dropped,0)).toBeGreaterThanOrEqual(1024);
  } finally { f.client.dispose(); }
});
test("transport failures stay diagnostic and become bounded local overflow", async () => {
  const f = fixture(state({ phase: "recording", captureGeneration: 1, recordedHere: true }));
  try { await f.client.start(); record(); f.fail(); await expect(f.client.flush()).resolves.toBeUndefined();
    expect(pluginPerformanceLog.snapshot().records).toHaveLength(0); record(); await f.client.flush(); expect(f.segments()[1]?.dropped).toBe(1);
  } finally { f.client.dispose(); }
});
test("export sends only the token and cancellation preserves active Watching and Frozen", async () => {
  const f = fixture(state({ phase: "watching", captureGeneration: 1, recordedHere: true, captureToken: "a".repeat(32), frozenRecords: 7 }));
  try { await f.client.start(); expect(await f.client.export("a".repeat(32))).toBe("canceled");
    const call = f.calls.find(c => c.command === "export_performance_capture"); expect(JSON.parse(new TextDecoder().decode(call?.args as Uint8Array))).toEqual({ captureToken: "a".repeat(32) });
    expect(f.client.snapshot().phase).toBe("watching"); expect(f.client.snapshot().frozenRecords).toBe(7);
  } finally { f.client.dispose(); }
});

const settle = async () => { for (let i = 0; i < 20; i++) await Promise.resolve(); };
test("observations arriving during a pending submission get a coalesced follow-up drain", async () => {
  const f = fixture(state({ phase: "watching", captureGeneration: 1, recordedHere: true }));
  try {
    await f.client.start(); f.deferNextSubmit(); record();
    const first = f.client.flush(); await settle();
    expect(f.segments()).toHaveLength(1);
    record(); await settle();
    f.releaseSubmit(); await first; await settle();
    expect(f.segments()).toHaveLength(2);
    expect(f.segments().map(s => s.records.length)).toEqual([1, 1]);
    expect(pluginPerformanceLog.snapshot().records).toHaveLength(0);
  } finally { f.releaseSubmit(); f.client.dispose(); }
});
test("a queued final flush cannot read or finalize the next capture generation", async () => {
  const f = fixture(state({ phase: "recording", captureGeneration: 1, recordedHere: true }));
  try {
    await f.client.start(); f.deferNextSubmit(); record();
    const first = f.client.flush(); await settle();
    const final = f.client.flush(true); await settle();
    f.client.apply(state({ stateSequence: 2 }));
    f.client.apply(state({ stateSequence: 3, phase: "recording", captureGeneration: 2, recordedHere: true }));
    record(); await settle();
    f.releaseSubmit(); await Promise.all([first, final]); await settle();
    expect(pluginPerformanceLog.snapshot().records).toHaveLength(0);
    expect(f.segments()).toHaveLength(2);
    await f.client.flush();
    expect(f.segments()[1]).toMatchObject({ captureGeneration: 2, sequence: 1, final: false, records: [{ stage: "jsonDecode" }] });
  } finally { f.releaseSubmit(); f.client.dispose(); }
});

test("high-volume observations share one pending drain instead of accumulating promises", async () => {
  const f = fixture(state({ phase: "watching", captureGeneration: 1, recordedHere: true }));
  try {
    await f.client.start(); f.deferNextSubmit(); record();
    const pending = f.client.flush(); await settle();
    for (let i = 0; i < 5000; i++) { record(); expect(f.client.flush()).toBe(pending); }
    expect(pluginPerformanceLog.snapshot().records.length).toBeLessThanOrEqual(1024);
    expect(f.segments()).toHaveLength(1);
    f.releaseSubmit(); await pending;
    expect(f.segments().length).toBeLessThanOrEqual(4);
    expect(f.timers.size).toBeLessThanOrEqual(2);
  } finally { f.releaseSubmit(); f.client.dispose(); }
});

test("automatic drains stay coalesced while initial calibration is pending", async () => {
  const f = fixture(state({ phase: "watching", captureGeneration: 1, recordedHere: true }));
  try {
    f.deferNextProbe(); await f.client.start(); record();
    const pending = f.client.flush();
    for (let i = 0; i < 5000; i++) { record(); expect(f.client.flush()).toBe(pending); }
    expect(f.segments()).toHaveLength(0);
    expect(f.calls.filter(c => c.command === "performance_clock_probe")).toHaveLength(1);
    f.releaseProbe(); await pending;
    expect(f.segments().length).toBeLessThanOrEqual(4);
    expect(f.timers.size).toBeLessThanOrEqual(2);
  } finally { f.releaseProbe(); f.client.dispose(); }
});


test("a full coded preview crosses 128 KiB safely and retains all report and summary limits", async () => {
  const codes: readonly PluginPerformanceCode[] = [
    "profilerWorkbenchMount", "profilerWorkbenchUpdate", "profilerWorkbenchNestedUpdate",
    "profilerDocumentMount", "profilerDocumentUpdate", "profilerDocumentNestedUpdate",
    "profilerResultGridMount", "profilerResultGridUpdate", "profilerResultGridNestedUpdate",
    "profilerToolsMount", "profilerToolsUpdate", "profilerToolsNestedUpdate",
    "profilerEditorProjectionMount", "profilerEditorProjectionUpdate", "profilerEditorProjectionNestedUpdate",
  ];
  const preview: PerformanceCapturePreviewV1 = {
    recordCount: 11264, unplacedCount: 0, unalignedCount: 0, beforeCaptureCount: 0,
    coverage: { afterCutoff: 0, closedRealms: 0, duplicate: 0, exportOmitted: 0, identityOverflow: 0,
      invalid: 0, localOverflow: 0, missingFinal: 0, missingSegments: 0, otherOwnerRecords: 0,
      outsideWindow: 0, projectionOmitted: 0, quotaExceeded: 0, rateLimited: 0, unalignedWindow: 0 },
    summary: "x".repeat(16384), definitions: ["reactActualAndBaseRenderElapsed"],
    unavailable: ["physicalWebContentMemory", "windowOcclusion"],
    report: Array.from({ length: 512 }, (_, i) => ({ realm: "webview", operation: "metadataPreview",
      stage: "reactRenderActual", code: codes[i % codes.length], variant: "ordinary", count: 22,
      failed: 0, canceled: 0, medianUs: 3600000000, p95Us: 3600000000, maxUs: 3600000000 })),
  };
  let reply: PerformanceCapturePreviewV1 = preview;
  const client = new PerformanceCaptureClient({
    async invoke(command) { expect(command).toBe("preview_performance_capture"); return reply; },
    async listen() { return () => undefined; }, now: () => 0,
    timer: setTimeout, cancelTimer: clearTimeout,
  });
  const size = new TextEncoder().encode(JSON.stringify(preview)).byteLength;
  expect(size).toBeGreaterThan(128 * 1024);
  expect(size).toBeLessThanOrEqual(256 * 1024);
  const decoded = await client.preview("a".repeat(32));
  expect(decoded.report).toHaveLength(512);
  expect(new TextEncoder().encode(decoded.summary).byteLength).toBe(16384);
  reply = { ...preview, report: [...preview.report, preview.report[0]!] };
  await expect(client.preview("a".repeat(32))).rejects.toThrow("512");
  reply = { ...preview, summary: "😀".repeat(8192) };
  await expect(client.preview("a".repeat(32))).rejects.toThrow("Invalid summary bound");
  reply = { ...preview, summary: "x".repeat(256 * 1024) };
  await expect(client.preview("a".repeat(32))).rejects.toThrow();
});
