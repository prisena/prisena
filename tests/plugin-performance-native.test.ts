import { expect, test } from "bun:test";
import type { PerformanceCapturePreviewV1, PerformanceCaptureStateView, PerformanceSegmentRequestV1, PluginPerformanceCode } from "../src/generated/wire/types";
import { PerformanceCaptureClient, nativePerformanceCapturePorts, type PerformanceCapturePorts } from "../src/api/performanceCapture";
import { PLUGIN_PERFORMANCE_SCHEMA, pluginPerformanceLog, enabledPluginPerformanceContext, developmentPluginPerformanceContext } from "../src/api/pluginPerformance";
import { WebviewPerformance, type WebviewPerformancePorts } from "../src/performance/webviewPerformance";

const state = (patch: Partial<PerformanceCaptureStateView> = {}): PerformanceCaptureStateView => ({
  stateSequence: 1, captureGeneration: 0, phase: "off", stderrMode: false, recordedHere: false,
  extendUntilJobsSettle: false, recordingAvailable: true, watchingAvailable: true, frozenRecords: 0,
  ...(patch.captureToken ? { endReason: "manual" as const } : {}), ...patch,
});
test("frozen state rejects an end reason without its token and a token without its reason", () => {
  const client = fixture().client;
  try {
    expect(() => client.apply(state({ stateSequence: 2, endReason: "deadline" }))).toThrow("Invalid frozen capture facts");
    expect(() => client.apply({ ...state({ stateSequence: 2 }), captureToken: "a".repeat(32) })).toThrow("Invalid frozen capture facts");
    expect(client.snapshot().captureToken).toBeUndefined();
  } finally { client.dispose(); }
});
function fixture(initial = state()) {
  pluginPerformanceLog.setEnabled(false);
  let current = initial, time = performance.now(), ticket = 0;
  const calls: Array<{ command: string; args: unknown }> = [];
  const listeners = new Map<string, (payload: unknown) => void>();
  const timers = new Map<number, { callback: () => void; delay: number }>();
  let timerId = 0;
  let failSubmit = false;
  let rejected = 0;
  let rejectionDisposition = "accepted";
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
        return { disposition: rejectionDisposition, acceptedRecords: Array.isArray(records) ? Math.max(0, records.length-rejected) : 0, droppedRecords: Array.isArray(records) ? Math.min(records.length,rejected) : 0 };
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
  return { client, calls, timers, listeners, advance(ms: number) { time += ms; }, fail() { failSubmit = true; }, recover() { failSubmit = false; }, reject(count: number, disposition = "accepted") { rejected = count; rejectionDisposition = disposition; },
    deferNextProbe() { deferredProbe = new Promise<void>(resolve => { releaseProbe = resolve; }); },
    releaseProbe() { releaseProbe?.(); },
    deferNextSubmit() { deferredSubmit = new Promise<void>(resolve => { releaseSubmit = resolve; }); },
    releaseSubmit() { releaseSubmit?.(); },
    fireTimer(delay: number) { const entry = [...timers].find(([, timer]) => timer.delay === delay); if (!entry) throw new Error("Missing timer"); timers.delete(entry[0]); entry[1].callback(); },
    segments: () => calls.filter(c => c.command === "submit_performance_segment").map(c => JSON.parse(new TextDecoder().decode(c.args as Uint8Array)) as PerformanceSegmentRequestV1) };
}
const record = (wide = false) => pluginPerformanceLog.record({ schemaVersion: PLUGIN_PERFORMANCE_SCHEMA, realm: "webview", operation: "query", stage: "jsonDecode", durationMs: 2,
  ...(wide ? { providerId: `p${"a".repeat(95)}`, epochReference: `e${"a".repeat(95)}`, attemptId: `a${"a".repeat(95)}`, jobId: `j${"a".repeat(95)}` } : { jobId: "job-1", bytes: 16 }) });

for (const dev of [false, true]) test(`actual ${dev ? "DEV" : "ordinary"} context forwards Event Timing losses and rejects stale Off/On callbacks`, async () => {
  const f = fixture(state({phase:"recording", captureGeneration:1, recordedHere:true}));
  let at = 0, receive: ((entries: readonly PerformanceEntry[]) => void) | undefined;
  const ports: WebviewPerformancePorts = {
    available: () => true, now: () => at, visible: () => true, focused: () => true,
    timer: () => 1, cancelTimer() {}, frame: () => 2, cancelFrame() {}, listen: () => () => {},
    observeEvents(callback) { receive = callback; return () => { receive = undefined; }; },
  };
  const runtime = new WebviewPerformance(ports);
  const context = () => dev
    ? developmentPluginPerformanceContext(pluginPerformanceLog, {observe() {}, workerTiming() {}}, "job")
    : enabledPluginPerformanceContext("job")!;
  try {
    await f.client.start(); at = performance.now() + 1;
    const old = context(); runtime.update(old);
    const entries: PerformanceEntry[] = Array.from({length:100}, () => ({
      name:"click", entryType:"event", startTime:at+1, processingStart:at+2, duration:24, toJSON: () => ({}),
    }));
    at += 100; const oldCallback = receive!; oldCallback(entries);
    await f.client.flush();
    expect(f.segments().at(-1)).toMatchObject({dropped:96, skippedEntries:36});
    expect(f.segments().at(-1)?.records.filter(r => r.stage === "eventTimingDuration" || r.stage === "eventTimingInputDelay")).toHaveLength(32);
    f.client.apply(state({stateSequence:2})); expect(receive).toBeUndefined();
    f.client.apply(state({stateSequence:3, phase:"recording", captureGeneration:2, recordedHere:true}));
    runtime.update(context());
    old.log.dropRecords?.(99); old.log.skipEntries?.(99); oldCallback(entries);
    expect(pluginPerformanceLog.snapshot().dropped).toBe(0); expect(pluginPerformanceLog.skippedEntries).toBe(0);
    const current = context(); current.log.dropRecords?.(2); current.log.skipEntries?.(3);
    await f.client.flush(); expect(f.segments().at(-1)).toMatchObject({captureGeneration:2, dropped:2, skippedEntries:3});
  } finally {runtime.stop(); f.client.dispose();}
});

test("loss-only skipped entries send cumulative totals across failed receipts without mixing record units", async () => {
  const f=fixture(state({phase:"recording",captureGeneration:1,recordedHere:true}));
  try {
    await f.client.start();pluginPerformanceLog.skipEntries(36);f.fail();await f.client.flush();
    f.recover();f.advance(1000);await f.client.flush();
    expect(f.segments().map(s=>[s.records.length,s.dropped,s.skippedEntries])).toEqual([[0,0,36],[0,0,36]]);
    pluginPerformanceLog.skipEntries(7);f.advance(1000);await f.client.flush();expect(f.segments().at(-1)?.skippedEntries).toBe(43);
    f.client.apply(state({stateSequence:2,phase:"recording",captureGeneration:2,recordedHere:true}));
    pluginPerformanceLog.skipEntries(2);await f.client.flush();expect(f.segments().at(-1)?.skippedEntries).toBe(2);
  } finally {f.client.dispose();}
});
test("entry counter saturation is explicit and an empty record segment remains schema bounded", async () => {
  const f=fixture(state({phase:"recording",captureGeneration:1,recordedHere:true}));
  try {await f.client.start();pluginPerformanceLog.skipEntries(Number.MAX_SAFE_INTEGER);pluginPerformanceLog.skipEntries(1);await f.client.flush();
    expect(f.segments().at(-1)).toMatchObject({skippedEntries:Number.MAX_SAFE_INTEGER,skippedEntriesSaturated:true,records:[],dropped:0});
  } finally {f.client.dispose();}
});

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
    coverage: { workerTailUnavailable: 0, skippedEntries: 0, skippedEntriesSaturated: false, reportOmittedRows: 0, summaryOmittedRows: 0, afterCutoff: 0, closedRealms: 0, duplicate: 0, exportOmitted: 0, identityOverflow: 0,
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

test("trusted Host partial/rate rejection is not recounted as client local overflow", async () => {
  for (const rejected of [1,2]) {
    const f = fixture(state({ phase: "watching", captureGeneration: 1, recordedHere: true }));
    try {
      await f.client.start(); record(); record(); f.reject(rejected, rejected === 2 ? "rateLimited" : "accepted"); await f.client.flush();
      f.advance(1000); await f.client.flush();
      expect(f.segments()).toHaveLength(1);
      record(); await f.client.flush();
      expect(f.segments()[1]?.dropped).toBe(0);
    } finally { f.client.dispose(); }
  }
});


test("Host snapshot flush waits for in-flight data and finalizes an empty realm with the unique ID", async () => {
  const f = fixture(state({ phase: "watching", captureGeneration: 1, recordedHere: true }));
  try {
    await f.client.start(); record(); f.deferNextSubmit();
    const pending = f.client.flush(); await settle();
    expect(f.segments()).toHaveLength(1);
    f.listeners.get("prisena://performance-capture/flush")!({ captureGeneration: 1, snapshotSequence: 7 });
    await settle(); expect(f.segments()).toHaveLength(1);
    f.releaseSubmit(); await pending; await settle();
    expect(f.segments()).toHaveLength(2);
    expect(f.segments()[1]).toMatchObject({ final: true, records: [], snapshotSequence: 7 });
    expect(f.client.snapshot().phase).toBe("watching");
    record(); await f.client.flush(); expect(f.segments()[2]?.snapshotSequence).toBeUndefined();
    expect(f.segments()[2]?.final).toBe(false);
  } finally { f.releaseSubmit(); f.client.dispose(); }
});

test("disposed startup cannot install old listeners or apply stale state across a restart", async () => {
  pluginPerformanceLog.setEnabled(false);
  let release: ((unlisten: () => void) => void) | undefined;
  const waiting = new Promise<() => void>(resolve => { release = resolve; });
  let first = true, removed = 0;
  const oldCallbacks: Array<(payload: unknown) => void> = [];
  const client = new PerformanceCaptureClient({
    async listen(_name, receive) { oldCallbacks.push(receive); if (first) { first = false; return waiting; } return () => { removed++; }; },
    async invoke() { return state(); }, now: () => 0, timer: setTimeout, cancelTimer: clearTimeout,
  });
  const old = client.start(); await settle(); client.dispose(); await client.start();
  release!(() => { removed++; }); await old;
  oldCallbacks[0]!(state({ stateSequence: 999, phase: "recording", captureGeneration: 9, recordedHere: true }));
  expect(client.snapshot().phase).toBe("off"); expect(pluginPerformanceLog.enabled).toBe(false);
  client.dispose(); expect(removed).toBe(3);
});


test("untrusted transport failure preserves previously declared real client losses", async () => {
  const f = fixture(state({ phase: "watching", captureGeneration: 1, recordedHere: true }));
  try {
    await f.client.start(); f.fail(); record(); await f.client.flush();
    record(); await f.client.flush();
    expect(f.segments()[1]?.dropped).toBe(1);
    f.recover(); record(); await f.client.flush();
    expect(f.segments()[2]?.dropped).toBe(2);
    record(); await f.client.flush();
    expect(f.segments()[3]?.dropped).toBe(0);
  } finally { f.client.dispose(); }
});


test("authenticated startup seed observes immediately with a prepared stable nonce and retains records after same-generation native state", async () => {
  const active = state({ stateSequence: 7, phase: "recording", captureGeneration: 1, recordedHere: true });
  const f = fixture(active);
  try {
    const startup = f.client.start(active);
    expect(pluginPerformanceLog.enabled).toBe(true);
    record(); expect(f.timers.size).toBeGreaterThan(0);
    const probeBefore = f.calls.find(c => c.command === "performance_clock_probe")!;
    const firstRealm = JSON.parse(new TextDecoder().decode(probeBefore.args as Uint8Array)).realmInstance as string;
    expect(firstRealm).toMatch(/^[0-9a-f]{16}$/);
    await startup; await f.client.flush();
    expect(f.segments()[0]?.realmInstance).toBe(firstRealm);
    expect(f.segments()[0]?.records.some(r => r.stage === "jsonDecode")).toBe(true);
    expect(f.segments()[0]?.sequence).toBe(1);
    f.client.dispose(); await f.client.start(active); record(); await f.client.flush();
    expect(f.segments().at(-1)?.realmInstance).not.toBe(firstRealm);
    expect(f.segments().at(-1)?.sequence).toBe(1);
  } finally { f.client.dispose(); }
});

// WebKit throws "Can only call Window.clearTimeout on instances of Window" when a
// Window timer runs with another receiver; Bun's timers do not check it.
const windowReceiverOnly = <A extends unknown[], R>(fn: (...args: A) => R) => function (this: unknown, ...args: A): R {
  if (this !== undefined && this !== globalThis) throw new TypeError("Window method called with a foreign receiver");
  return fn(...args);
};
async function withWebKitTimerReceivers(run: () => Promise<void>): Promise<void> {
  const original = { setTimeout: globalThis.setTimeout, clearTimeout: globalThis.clearTimeout };
  globalThis.setTimeout = windowReceiverOnly(original.setTimeout) as unknown as typeof setTimeout;
  globalThis.clearTimeout = windowReceiverOnly(original.clearTimeout) as unknown as typeof clearTimeout;
  try { await run(); } finally { globalThis.setTimeout = original.setTimeout; globalThis.clearTimeout = original.clearTimeout; }
}
const frozenToken = "0123456789abcdef0123456789abcdef";
function hostEvents(ports: Partial<PerformanceCapturePorts> = {}) {
  const listeners = new Map<string, (payload: unknown) => void>();
  const client = new PerformanceCaptureClient({
    ...nativePerformanceCapturePorts(),
    async invoke(command) {
      if (command === "performance_capture_state") return state({ phase: "recording", captureGeneration: 1, recordedHere: true });
      if (command === "performance_clock_probe") return { captureGeneration: 1, ticket: 1, hostReceiveUs: 0, hostSendUs: 0 };
      if (command === "submit_performance_segment") return { disposition: "accepted", acceptedRecords: 1, droppedRecords: 0 };
      throw new Error(`unexpected ${command}`);
    },
    async listen(name, receive) { listeners.set(name, receive); return () => { listeners.delete(name); }; },
    ...ports,
  });
  return { client, changed: (view: PerformanceCaptureStateView) => listeners.get("prisena://performance-capture/changed")!(view) };
}

test("WebView timer ports call the browser timers without a foreign receiver", () => withWebKitTimerReceivers(async () => {
  const ports = nativePerformanceCapturePorts();
  const handle = ports.timer(() => { throw new Error("a cancelled timer ran"); }, 60_000);
  expect(() => ports.cancelTimer(handle)).not.toThrow();
  expect(Number.isFinite(ports.now())).toBe(true);
}));

test("a capture frozen after Stop notifies its owner and turns collection Off under WebKit timer rules", () => withWebKitTimerReceivers(async () => {
  pluginPerformanceLog.setEnabled(false);
  const { client, changed } = hostEvents();
  try {
    await client.start();
    // The 30-second calibration timer and the one-second drain timer are both pending.
    expect(record()).toBe(true);
    let notified = 0; client.subscribe(() => { notified += 1; });
    changed(state({ stateSequence: 2, phase: "stopping", captureGeneration: 1, recordedHere: true }));
    changed(state({ stateSequence: 3, frozenRecords: 1, captureToken: frozenToken }));
    expect(notified).toBe(2);
    expect(client.snapshot()).toMatchObject({ phase: "off", captureToken: frozenToken });
    expect(pluginPerformanceLog.enabled).toBe(false);
  } finally { client.dispose(); }
}));

test("Off holds and the Host event does not throw when a timer port fails", async () => {
  pluginPerformanceLog.setEnabled(false);
  const { client, changed } = hostEvents({ timer: () => 1 as unknown as ReturnType<typeof setTimeout>, cancelTimer: () => { throw new TypeError("foreign receiver"); } });
  try {
    await client.start();
    expect(record()).toBe(true);
    expect(() => changed(state({ stateSequence: 2, frozenRecords: 1, captureToken: frozenToken }))).not.toThrow();
    expect(pluginPerformanceLog.enabled).toBe(false);
  } finally { client.dispose(); }
});
