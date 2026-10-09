import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import {
  claimFormatJobResult,
  runFormatJob,
  type FormatDispatchResponse,
  type FormatJobChannel,
  type FormatOperationTransport,
} from "../src/api/formatOperation";
import {
  PLUGIN_PERFORMANCE_SCHEMA,
  PluginPerformanceLog,
  developmentPluginPerformanceContext,
  enabledPluginPerformanceContext,
  pluginPerformanceLog,
  type PluginPerformanceContext,
  type PluginPerformanceDevelopmentSink,
} from "../src/api/pluginPerformance";
import { DEV_DIAGNOSTICS } from "../src/diagnostics/devDiagnostics";
import { DevStatusSegment } from "../src/diagnostics/DevStatusSegment";
import {
  attemptSummary,
  devStatusDetail,
  frameSummary,
  isDevStatusShortcut,
} from "../src/diagnostics/devStatusLine";
import {
  DEV_STATUS_ATTEMPTS_PER_OPERATION,
  DevStatusStore,
  type DevStatusSnapshot,
} from "../src/diagnostics/devStatusStore";
import {
  MAX_FRAME_CALLBACKS_PER_SECOND,
  FrameMonitor,
  FrameSecondAggregator,
  summarizeFrameSecond,
  type FrameSecond,
} from "../src/diagnostics/frameStats";
import { createFormatters } from "../src/format";
import type { FormatJobWorkerTiming, PluginPerformanceRecord } from "../src/generated/wire/types";
import { validateFormatJobEvent } from "../src/generated/wire/validators";
import { I18nProvider, interpolate, messages, type MessageKey } from "../src/i18n";
import { framedResponse } from "./nativeHostFake";
import { queryPerformanceContext } from "./pluginFixtures";

const t = (key: MessageKey, params?: Record<string, string | number>) => interpolate(messages[key] ?? key, params);
const formats = createFormatters("en");
const channel = (): FormatJobChannel => ({ onmessage() {} });
const WORKER_TIMING: FormatJobWorkerTiming = {
  executionMicros: 37_583, finalizationMicros: 812, privateResultBytes: 61,
  openSourceMicros: 1, openReadMicros: 2, openDecodeMicros: 3, openCaptureMicros: 4, openDocumentMicros: 5,
  queryQueueWaitMicros: 6, queryPlanMicros: 7, queryExecuteMicros: 8, queryEncodeMicros: 9, queryMetricsMicros: 10,
};

/** A dispatch whose Job's events the Host pushes after it replies. */
function pushedJob(events: unknown[]) {
  return async (target: FormatJobChannel): Promise<FormatDispatchResponse> => {
    setTimeout(() => {
      for (const event of events) target.onmessage(event);
    }, 0);
    return { jobId: "job-1" };
  };
}

/** One JSON Query result: its framed fetch and its acknowledgement. */
const transport: FormatOperationTransport = async <T,>(command: string): Promise<T> => {
  const payload = new TextEncoder().encode('{"sql":"SELECT private_secret"}');
  if (command === "fetch_format_job_result") return framedResponse({
    workerJobId: "worker-job-1", payloadKind: "json", payloadBytes: payload.byteLength, publishesSession: false,
  }, payload) as T;
  if (command === "acknowledge_format_job_result") return { disposition: "claimed" } as T;
  throw new Error(`unexpected command ${command}`);
};

/** One complete Query Job, its terminal event carrying the Worker's timing. */
async function runQueryJob(context: PluginPerformanceContext): Promise<unknown> {
  const outcome = await runFormatJob(pushedJob([
    { kind: "submitted", jobId: "job-1" },
    { kind: "progress", jobId: "job-1", state: "running", phase: "execute" },
    { kind: "completed", jobId: "job-1", workerTiming: WORKER_TIMING },
  ]), { channel, performance: context });
  return (await claimFormatJobResult(outcome.jobId, (value) => value, transport, context)).value;
}

function ticking(): () => number {
  let tick = 0;
  return () => ++tick;
}

/** A development context on `log` and `sink` with the fixture's deterministic clock. */
function developmentContext(log: PluginPerformanceLog, sink: PluginPerformanceDevelopmentSink): PluginPerformanceContext {
  const fixture = queryPerformanceContext(log, ticking());
  return {
    ...developmentPluginPerformanceContext(log, sink, "query", fixture.providerId, fixture.attemptId,
      fixture.epochReference),
    now: fixture.now,
  };
}

function record(stage: PluginPerformanceRecord["stage"], durationMs: number,
  values: Partial<PluginPerformanceRecord> = {}): PluginPerformanceRecord {
  return { schemaVersion: PLUGIN_PERFORMANCE_SCHEMA, realm: "webview", operation: "query", stage, durationMs, ...values };
}

describe("development diagnostics fan-out", () => {
  test("the generated terminal-event contract admits every phase and refuses text, unknown fields and out-of-bound values", () => {
    for (const terminal of [
      { kind: "completed", jobId: "job-1" },
      { kind: "failed", jobId: "job-1", code: "queryFailed" },
    ]) {
      expect(validateFormatJobEvent({ ...terminal, workerTiming: WORKER_TIMING })).toBe(true);
      for (const field of Object.keys(WORKER_TIMING)) {
        const bound = field === "privateResultBytes" ? 1_073_741_824 : 3_600_000_000;
        expect(validateFormatJobEvent({ ...terminal, workerTiming: { [field]: bound } })).toBe(true);
        for (const value of [bound + 1, -1, 0.5, "private_secret"]) {
          expect(validateFormatJobEvent({ ...terminal, workerTiming: { [field]: value } })).toBe(false);
        }
      }
      expect(validateFormatJobEvent({ ...terminal, workerTiming: { rawError: "private_secret" } })).toBe(false);
    }
    expect(validateFormatJobEvent({ kind: "canceled", jobId: "job-1", workerTiming: WORKER_TIMING })).toBe(false);
  });

  test("is off outside the dev server, so the V1 gate alone decides a context", () => {
    expect(DEV_DIAGNOSTICS).toBe(false);
    pluginPerformanceLog.setEnabled(false);
    expect(enabledPluginPerformanceContext("query", "prisena.plugin.parquet.v1", "query-attempt-1")).toBeUndefined();
  });

  test("leaves an enabled V1 log's records exactly as a plain V1 context makes them", async () => {
    const plain = new PluginPerformanceLog();
    plain.setEnabled(true);
    expect(await runQueryJob(queryPerformanceContext(plain, ticking()))).toEqual({ sql: "SELECT private_secret" });

    const fanned = new PluginPerformanceLog();
    fanned.setEnabled(true);
    const store = new DevStatusStore();
    const context = developmentContext(fanned, store);
    expect(context.sampleJobFrames).toBe(true);
    expect(await runQueryJob(context)).toEqual({ sql: "SELECT private_secret" });

    expect(fanned.snapshot()).toEqual(plain.snapshot());
    expect(store.getSnapshot().latest).toHaveLength(1);
  });

  test("feeds the development line while the V1 log stays off and empty", async () => {
    const log = new PluginPerformanceLog();
    const store = new DevStatusStore();
    const context = developmentContext(log, store);
    // Development diagnostics alone do not start the opt-in Job frame sampler.
    expect(context.sampleJobFrames).toBe(false);
    await runQueryJob(context);
    expect(log.snapshot().records).toEqual([]);
    const [reading] = store.getSnapshot().latest;
    expect(reading).toMatchObject({
      operation: "query", outcome: "observed",
      worker: WORKER_TIMING, resultBytes: 61,
    });
    for (const field of ["terminalMs", "bridgeMs", "parseMs", "decodeMs"] as const) {
      expect(reading?.[field]).toBeGreaterThanOrEqual(0);
    }
    // Nothing of the private payload or its SQL reaches the line.
    expect(JSON.stringify(store.getSnapshot())).not.toContain("private_secret");
  });

  test("a failing development sink changes neither the Job nor the V1 log", async () => {
    const plain = new PluginPerformanceLog();
    plain.setEnabled(true);
    await runQueryJob(queryPerformanceContext(plain, ticking()));
    const log = new PluginPerformanceLog();
    log.setEnabled(true);
    const broken: PluginPerformanceDevelopmentSink = {
      observe() { throw new Error("sink failed"); },
      workerTiming() { throw new Error("sink failed"); },
    };
    expect(await runQueryJob(developmentContext(log, broken))).toEqual({ sql: "SELECT private_secret" });
    expect(log.snapshot()).toEqual(plain.snapshot());
  });
});

describe("development status store", () => {
  test("retired contexts cannot return after any number of later attempts", () => {
    const store = new DevStatusStore();
    for (let sequence = 1; sequence <= 40; sequence += 1) {
      store.observe({ key: `query-${sequence}`, sequence }, record("terminalObserved", sequence));
    }
    const latest = store.getSnapshot();
    store.observe({ key: "query-1", sequence: 1 }, record("jsonDecode", 99));
    store.workerTiming({ key: "query-1", sequence: 1 }, "query", WORKER_TIMING);
    store.observe({ key: "query-1", sequence: 41 }, record("renderCommit", 99));
    expect(store.getSnapshot()).toBe(latest);
    expect(latest.latest[0]).toMatchObject({ sequence: 40, terminalMs: 40 });
  });
  test("joins one attempt's stages across its contexts and keeps the latest per operation", () => {
    const store = new DevStatusStore();
    let notified = 0;
    store.subscribe(() => { notified += 1; });
    store.observe({ key: "query-attempt-1", sequence: 1 }, record("terminalObserved", 164, { outcome: "observed" }));
    store.observe({ key: "query-attempt-1", sequence: 1 }, record("jsonDecode", 2, { bytes: 4_096 }));
    store.workerTiming({ key: "query-attempt-1", sequence: 1 }, "query", WORKER_TIMING);
    store.observe({ key: "open-1", sequence: 2 }, record("terminalObserved", 1_686, { operation: "open" }));
    // A stage the line does not show creates nothing.
    store.observe({ key: "query-attempt-2", sequence: 3 }, record("dispatch", 3));
    // A late publication stage of the first Query still joins it.
    store.observe({ key: "query-attempt-1", sequence: 1 }, record("renderCommit", 178));
    expect(notified).toBe(5);
    const latest = store.getSnapshot().latest;
    expect(latest.map((reading) => reading.operation)).toEqual(["open", "query"]);
    expect(latest[1]).toEqual({
      operation: "query", sequence: 1, outcome: "observed", terminalMs: 164, parseMs: 2,
      worker: WORKER_TIMING, resultBytes: 61, commitMs: 178,
    });
    // The parsed payload's size stands in only where the Worker reported none.
    store.observe({ key: "open-1", sequence: 2 }, record("jsonDecode", 9, { operation: "open", bytes: 512 }));
    expect(store.getSnapshot().latest[0]?.resultBytes).toBe(512);
  });

  test("forgets an operation's oldest attempt past its bound", () => {
    const store = new DevStatusStore();
    for (let attempt = 1; attempt <= DEV_STATUS_ATTEMPTS_PER_OPERATION + 1; attempt += 1) {
      store.observe({ key: `query-attempt-${attempt}`, sequence: attempt }, record("terminalObserved", attempt));
    }
    const latest = store.getSnapshot();
    expect(latest.latest).toEqual([
      { operation: "query", sequence: DEV_STATUS_ATTEMPTS_PER_OPERATION + 1, terminalMs: DEV_STATUS_ATTEMPTS_PER_OPERATION + 1 },
    ]);
    // The first attempt is forgotten: a late stage of it does not return as the newest.
    store.observe({ key: "query-attempt-1", sequence: 1 }, record("renderCommit", 99));
    expect(store.getSnapshot()).toBe(latest);
    // A later attempt still joins the line.
    store.observe({ key: "query-attempt-9", sequence: 9 }, record("terminalObserved", 12));
    expect(store.getSnapshot().latest[0]).toMatchObject({ sequence: 9, terminalMs: 12 });
  });
});

describe("animation-frame seconds", () => {
  test("the first callback after a long stall reports that stall immediately", () => {
    const aggregator = new FrameSecondAggregator();
    for (let timestamp = 0; timestamp <= 992; timestamp += 16) aggregator.frame(timestamp);
    expect(aggregator.frame(3_000)).toEqual({
      callbacks: 1, p95Ms: 2_008, maxMs: 2_008, over16Ms: 1, over33Ms: 1, over50Ms: 1,
      referenceMs: 16, overReference: 1,
    });
  });

  test("callback collection has a cap and an overflowing window is unavailable", () => {
    const aggregator = new FrameSecondAggregator();
    for (let callback = 0; callback <= MAX_FRAME_CALLBACKS_PER_SECOND + 1; callback += 1) {
      aggregator.frame(callback / 2);
    }
    const overflow = aggregator.frame(1_000);
    expect(overflow?.sampleLimitExceeded).toBe(true);
    expect(frameSummary(overflow, t, formats)).toContain("unavailable");
    expect(aggregator.frame(2_001)).toMatchObject({ callbacks: 1, maxMs: 1_001 });
  });
  test("summarize a second's intervals with a nearest-rank p95", () => {
    expect(summarizeFrameSecond([16, 17, 17, 34, 51], 6)).toEqual({
      callbacks: 6, p95Ms: 51, maxMs: 51, over16Ms: 4, over33Ms: 2, over50Ms: 1,
      referenceMs: null, overReference: null,
    });
    expect(summarizeFrameSecond(Array.from({ length: 40 }, (_, index) => index < 38 ? 16 : 40), 41))
      .toMatchObject({ p95Ms: 16, maxMs: 40, over16Ms: 2, over33Ms: 2, over50Ms: 0 });
    expect(summarizeFrameSecond([], 1)).toEqual({
      callbacks: 1, p95Ms: null, maxMs: null, over16Ms: 0, over33Ms: 0, over50Ms: 0,
      referenceMs: null, overReference: null,
    });
  });

  test.each([60, 120, 144, 240])("retains callback precision and a relative reference at %i callbacks/s", (rate) => {
    const aggregator = new FrameSecondAggregator();
    const period = 1_000 / rate;
    let closed: FrameSecond | null = null;
    let timestamp = 0;
    for (let callback = 0; closed === null; callback += 1) {
      timestamp = callback * period;
      closed = aggregator.frame(timestamp);
    }
    expect(closed.callbacks).toBeGreaterThanOrEqual(rate - 1);
    expect(closed.callbacks).toBeLessThanOrEqual(rate + 1);
    expect(closed.referenceMs).toBeCloseTo(period, 8);
    expect(closed.p95Ms).toBeCloseTo(period, 8);
    expect(closed.maxMs).toBeCloseTo(period, 8);
    expect(closed.overReference).toBe(0);

    // A doubled interval is visible relative to the recent callback cadence,
    // including at 144/240 where it is still below the old 16.7 ms threshold.
    timestamp += period * 2;
    closed = aggregator.frame(timestamp);
    while (closed === null) {
      timestamp += period;
      closed = aggregator.frame(timestamp);
    }
    expect(closed.referenceMs).toBeCloseTo(period, 8);
    expect(closed.overReference).toBe(1);
    if (rate >= 144) expect(closed.over16Ms).toBe(0);
  });

  test("a reference needs twenty positive intervals, including after the clock moves backwards", () => {
    const aggregator = new FrameSecondAggregator();
    for (const { start, period } of [{ start: 0, period: 50 }, { start: 100, period: 40 }]) {
      // The second pass reverses the clock after a reference was established;
      // its earlier samples must not make the new reference available sooner.
      expect(aggregator.frame(start)).toBeNull();
      aggregator.frame(start);
      for (let interval = 1; interval <= 18; interval += 1) {
        const timestamp = start + interval * period;
        aggregator.frame(timestamp);
        // Equal timestamps produce callbacks but no positive interval.
        aggregator.frame(timestamp);
      }
      expect(aggregator.frame(start + 1_000)).toMatchObject({ referenceMs: null, overReference: null });
      aggregator.frame(start + 1_000);
      expect(aggregator.frame(start + 2_000)).toMatchObject({ referenceMs: period, overReference: 1 });
    }
  });

  test.each([120, 144, 240])("whole-millisecond timestamps at %i callbacks/s do not report normal jitter as slow", (rate) => {
    for (const quantize of [Math.floor, Math.round]) {
      const aggregator = new FrameSecondAggregator();
      const seconds: FrameSecond[] = [];
      const period = 1_000 / rate;
      for (let callback = 0; callback <= rate * 2; callback += 1) {
        const second = aggregator.frame(quantize(callback * period));
        if (second) seconds.push(second);
      }
      expect(seconds).toHaveLength(2);
      for (const second of seconds) {
        expect(second.callbacks).toBe(rate);
        expect(second.referenceMs).toBeGreaterThanOrEqual(Math.floor(period));
        expect(second.referenceMs).toBeLessThanOrEqual(Math.ceil(period));
        expect(second.p95Ms).toBe(Math.ceil(period));
        expect(second.maxMs).toBe(Math.ceil(period));
        expect(second.overReference).toBe(0);
      }
    }
  });

  for (const stall of [false, true]) test(`240 callbacks/s with short-interval jitter ${stall ? "still exposes one 9 ms stall" : "does not report ordinary 5 ms intervals as slow"}`, () => {
    const aggregator = new FrameSecondAggregator();
    // A synthetic scheduling/quantization pattern, not a recording: six
    // callbacks every 25 ms is 240/s, with both shorter and longer intervals.
    const pattern = [3, 4, 4, 4, 5, 5];
    let timestamp = 0;
    let callback = 0;
    let second: FrameSecond | null = null;
    aggregator.frame(timestamp);
    const advanceUntil = (end: number) => {
      while (timestamp < end) {
        timestamp += pattern[callback % pattern.length]!;
        callback += 1;
        second = aggregator.frame(timestamp) ?? second;
      }
    };
    advanceUntil(11_000);
    if (stall) {
      timestamp += 9;
      aggregator.frame(timestamp);
      advanceUntil(12_000);
    }
    expect(second).toMatchObject({
      referenceMs: 4, p95Ms: 5, maxMs: stall ? 9 : 5, overReference: stall ? 1 : 0,
    });
    if (!stall) expect(second).toMatchObject({ callbacks: 240 });
  });

  test("keeps the recent fast reference through a slow second, then ages out old observations", () => {
    const aggregator = new FrameSecondAggregator();
    for (let timestamp = 0; timestamp <= 1_000; timestamp += 8) aggregator.frame(timestamp);
    let slow: FrameSecond | null = null;
    for (let timestamp = 1_000; timestamp <= 2_000; timestamp += 20) {
      slow = aggregator.frame(timestamp) ?? slow;
    }
    expect(slow).toMatchObject({ referenceMs: 8, overReference: 50 });
    // A long pause drops the earlier reference; the one resumed interval
    // cannot establish an invented normal cadence on its own.
    expect(aggregator.frame(20_000)).toMatchObject({ referenceMs: null, overReference: null, maxMs: 18_000 });
    let changed: FrameSecond | null = null;
    for (let timestamp = 20_020; timestamp <= 21_000; timestamp += 20) {
      changed = aggregator.frame(timestamp) ?? changed;
    }
    expect(changed).toMatchObject({ referenceMs: 20, overReference: 0 });
  });

  test("the reference sample cap follows a sustained new callback cadence", () => {
    const aggregator = new FrameSecondAggregator();
    for (let timestamp = 0; timestamp <= 1_000; timestamp += 2) aggregator.frame(timestamp);
    let changed: FrameSecond | null = null;
    for (let timestamp = 1_004; timestamp <= 6_000; timestamp += 4) {
      changed = aggregator.frame(timestamp) ?? changed;
    }
    expect(changed).toMatchObject({ referenceMs: 4, overReference: 0 });
  });

  test("close each second at its first callback past it, and restart after a reset", () => {
    const aggregator = new FrameSecondAggregator();
    const closed: FrameSecond[] = [];
    for (let frame = 0; frame <= 59; frame += 1) {
      const second = aggregator.frame(frame * 17);
      if (second) closed.push(second);
    }
    // 59 callbacks before 1,000 ms; the 60th, at 1,003 ms, closes the second.
    expect(closed).toEqual([{
      callbacks: 59, p95Ms: 17, maxMs: 17, over16Ms: 59, over33Ms: 0, over50Ms: 0,
      referenceMs: 17, overReference: 0,
    }]);
    // The interval ending at the publishing callback is part of the latest second.
    expect(aggregator.frame(1_263)).toBeNull();
    expect(aggregator.frame(2_010)).toMatchObject({ callbacks: 2, maxMs: 747, over50Ms: 2 });
    aggregator.reset();
    expect(aggregator.frame(5_000)).toBeNull();
    expect(aggregator.frame(6_000)).toMatchObject({ callbacks: 1, p95Ms: 1_000, referenceMs: null, overReference: null });
  });

  test("run the frame loop only while watched and visible", () => {
    let visible = true;
    let pending: FrameRequestCallback | undefined;
    let environmentListener: (() => void) | undefined;
    const canceled: number[] = [];
    let handles = 0;
    const monitor = new FrameMonitor({
      requestFrame: (callback) => { pending = callback; return ++handles; },
      cancelFrame: (handle) => { canceled.push(handle); pending = undefined; },
      visible: () => visible,
      watchEnvironment: (listener) => {
        environmentListener = listener;
        return () => { environmentListener = undefined; };
      },
    });
    const frame = (timestamp: number) => {
      const callback = pending;
      pending = undefined;
      callback?.(timestamp);
    };
    expect(monitor.running).toBe(false);
    let updates = 0;
    const stop = monitor.subscribe(() => { updates += 1; });
    expect(monitor.running).toBe(true);
    for (let timestamp = 0; timestamp <= 1_020; timestamp += 17) frame(timestamp);
    // The callback at 1,003 ms closed the first second's 59 callbacks.
    expect(monitor.getSnapshot()).toMatchObject({ callbacks: 59, maxMs: 17 });
    expect(updates).toBe(1);

    // Hidden: the loop stops and forgets the open second and the last reading.
    visible = false;
    environmentListener?.();
    expect(monitor.running).toBe(false);
    expect(canceled).toHaveLength(1);
    expect(canceled.at(-1)).toBe(handles);
    expect(monitor.getSnapshot()).toBeNull();
    // Visible again: the loop resumes from a fresh second.
    visible = true;
    environmentListener?.();
    expect(monitor.running).toBe(true);
    frame(50_000);
    expect(monitor.getSnapshot()).toBeNull();

    stop();
    expect(monitor.running).toBe(false);
    expect(environmentListener).toBeUndefined();
    // A hidden document starts no loop for a new watcher.
    visible = false;
    const again = monitor.subscribe(() => {});
    expect(monitor.running).toBe(false);
    again();
  });

  test("continuous visible resize keeps publishing callback statistics while relearning the reference", () => {
    let pending: FrameRequestCallback | undefined;
    let environmentListener: (() => void) | undefined;
    let handles = 0;
    const canceled: number[] = [];
    const monitor = new FrameMonitor({
      requestFrame: (callback) => { pending = callback; return ++handles; },
      cancelFrame: (handle) => { canceled.push(handle); pending = undefined; },
      visible: () => true,
      watchEnvironment: (listener) => { environmentListener = listener; return () => {}; },
    });
    const frame = (timestamp: number) => {
      const callback = pending;
      pending = undefined;
      callback?.(timestamp);
    };
    let updates = 0;
    const stop = monitor.subscribe(() => { updates += 1; });
    for (let timestamp = 0; timestamp <= 1_000; timestamp += 4) frame(timestamp);
    expect(monitor.getSnapshot()).toMatchObject({ callbacks: 250, referenceMs: 4, overReference: 0 });

    // Focus/resize invalidates the reference without erasing the latest
    // callback window or notifying React again for repeated invalidations.
    environmentListener?.();
    const invalidated = monitor.getSnapshot();
    expect(invalidated).toMatchObject({ callbacks: 250, p95Ms: 4, referenceMs: null, overReference: null });
    expect(updates).toBe(2);
    environmentListener?.();
    expect(monitor.getSnapshot()).toBe(invalidated);
    expect(updates).toBe(2);

    for (let timestamp = 1_008; timestamp <= 3_000; timestamp += 8) {
      environmentListener?.();
      frame(timestamp);
    }
    expect(monitor.getSnapshot()).toMatchObject({
      callbacks: 125, p95Ms: 8, maxMs: 8, referenceMs: null, overReference: null,
    });
    expect(updates).toBe(4);
    expect(canceled).toEqual([]);
    expect(monitor.running).toBe(true);

    // Once resizing stops, only new samples establish the reference.
    for (let timestamp = 3_008; timestamp <= 4_000; timestamp += 8) frame(timestamp);
    expect(monitor.getSnapshot()).toMatchObject({ callbacks: 125, referenceMs: 8, overReference: 0 });
    expect(updates).toBe(5);
    stop();
    expect(canceled).toEqual([handles]);
  });
});

describe("development status line", () => {
  const reading = {
    operation: "query", sequence: 3, outcome: "observed", terminalMs: 164, bridgeMs: 3.4, parseMs: 1,
    decodeMs: 1, publishMs: 0, commitMs: 178, frameMs: 197, resultBytes: 12_595,
    worker: { executionMicros: 37_583, finalizationMicros: 812, privateResultBytes: 61 },
  } as const;
  const second: FrameSecond = {
    callbacks: 60, p95Ms: 17, maxMs: 52, over16Ms: 21, over33Ms: 1, over50Ms: 1,
    referenceMs: 16.6666667, overReference: 1,
  };

  test("uses whole milliseconds for operation stages and precise callback intervals", () => {
    expect(attemptSummary(reading, t, formats)).toBe(
      "Query 164 ms · worker 38 ms · finalize 1 ms · fetch 3 ms · parse 1 ms · decode 1 ms · publish 0 ms"
      + " · commit 178 ms · frame 197 ms · 12.3 KiB",
    );
    expect(attemptSummary({ operation: "dataPreview", sequence: 1, outcome: "failed", terminalMs: 31 }, t, formats))
      .toBe("Preview failed 31 ms");
    expect(attemptSummary({ operation: "open", sequence: 2, worker: { executionMicros: 1_561_638 } }, t, formats))
      .toBe("Open · worker 1.56 s");
    // The Worker's phases read inside its execution; queue wait comes before it.
    expect(attemptSummary({
      operation: "query", sequence: 4, terminalMs: 164,
      worker: {
        queryQueueWaitMicros: 400, executionMicros: 37_583, finalizationMicros: 812,
        queryPlanMicros: 2_917, queryExecuteMicros: 30_120, queryEncodeMicros: 812, queryMetricsMicros: 1_500,
      },
    }, t, formats)).toBe(
      "Query 164 ms · queue 0 ms · worker 38 ms (plan 3 ms, execute 30 ms, encode 1 ms, metrics 2 ms) · finalize 1 ms",
    );
    expect(attemptSummary({
      operation: "open", sequence: 5,
      worker: { openSourceMicros: 31, openReadMicros: 12_400, openDecodeMicros: 30_000, openCaptureMicros: 1_402_116 },
    }, t, formats)).toBe("Open · source 0 ms · read 12 ms · metadata 30 ms · capture 1.40 s");
    expect(frameSummary(null, t, formats)).toBe("Measuring rAF callbacks…");
    expect(frameSummary(second, t, formats))
      .toBe("60 rAF/s · ref 16.67 ms · >1.5×ref 1 · p95 17.00 ms · max 52.00 ms · >16.7 ms 21 · >33 ms 1 · >50 ms 1");
    const status: DevStatusSnapshot = { latest: [reading, { operation: "open", sequence: 1, terminalMs: 1_686 }] };
    expect(devStatusDetail(status, second, t, formats).split("\n")).toEqual([
      "Development performance",
      attemptSummary(reading, t, formats),
      "Open 1.69 s",
      `Last second: ${frameSummary(second, t, formats)}`,
      messages["devStatus.help"],
    ]);
  });

  test("toggles on ⌥⌘P by its physical key alone", () => {
    const key = (values: Partial<Pick<KeyboardEvent, "altKey" | "code" | "ctrlKey" | "metaKey" | "shiftKey">>) =>
      isDevStatusShortcut({ altKey: false, code: "KeyP", ctrlKey: false, metaKey: false, shiftKey: false, ...values });
    expect(key({ altKey: true, metaKey: true })).toBe(true);
    expect(key({ metaKey: true })).toBe(false);
    expect(key({ altKey: true, metaKey: true, shiftKey: true })).toBe(false);
    expect(key({ altKey: true, metaKey: true, ctrlKey: true })).toBe(false);
    expect(key({ altKey: true, metaKey: true, code: "KeyO" })).toBe(false);
  });

  test("renders one accessible toggle with the latest attempt and the warning tone after a long frame", () => {
    const status: DevStatusSnapshot = { latest: [reading] };
    const store = { subscribe: () => () => {}, getSnapshot: () => status };
    const monitor = { subscribe: () => () => {}, getSnapshot: () => second };
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <DevStatusSegment store={store} monitor={monitor} />
      </I18nProvider>,
    );
    expect(markup).toContain('data-tone="warning"');
    expect(markup).toContain('aria-expanded="true"');
    expect(markup).toContain('aria-keyshortcuts="Alt+Meta+P"');
    expect(markup).toContain('<span class="visually-hidden">Development performance</span>');
    expect(markup).toContain(attemptSummary(reading, t, formats));
    // Markup escapes the summary's `>` signs.
    expect(markup).toContain(frameSummary(second, t, formats).replaceAll(">", "&gt;"));
    const none: DevStatusSnapshot = { latest: [] };
    const empty = renderToStaticMarkup(
      <I18nProvider locale="en">
        <DevStatusSegment
          store={{ subscribe: () => () => {}, getSnapshot: () => none }}
          monitor={{ subscribe: () => () => {}, getSnapshot: () => null }}
        />
      </I18nProvider>,
    );
    expect(empty).not.toContain("data-tone");
    expect(empty).toContain("No Open, Preview or Query yet");
    expect(empty).toContain("Measuring rAF callbacks…");
  });
});
