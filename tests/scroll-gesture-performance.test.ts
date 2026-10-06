import { expect, test } from "bun:test";
import {
  PluginPerformanceLog, PluginPerformanceContextCache, developmentPluginPerformanceContext,
  enabledPluginPerformanceContext, pluginPerformanceLog,
} from "../src/api/pluginPerformance";
import {
  MAX_SCROLL_FRAME_CALLBACKS,
  ScrollGesturePerformance,
  type ScrollGesturePorts,
} from "../src/components/table/scrollGesturePerformance";
import { DevStatusStore } from "../src/diagnostics/devStatusStore";
import { queryPerformanceContext } from "./pluginFixtures";

function fixture({ frame = true, visible = true, log = new PluginPerformanceLog() } = {}) {
  log.clear();
  log.setEnabled(true);
  const frames = new Map<number, FrameRequestCallback>();
  const timers = new Map<number, { at: number; callback: () => void }>();
  let handle = 0;
  let clock = 0;
  let reads = 0;
  let isVisible = visible;
  const context = queryPerformanceContext(log, () => { reads += 1; return clock; });
  const ports: ScrollGesturePorts = {
    supportsFrame: () => frame,
    visible: () => isVisible,
    requestFrame(callback) {
      const id = ++handle;
      frames.set(id, callback);
      return id;
    },
    cancelFrame(id) { frames.delete(id); },
    setTimer(callback, delay) {
      const id = ++handle;
      timers.set(id, { at: clock + delay, callback });
      return id;
    },
    clearTimer(id) { timers.delete(id); },
  };
  const probe = new ScrollGesturePerformance(ports);
  const frameAt = (at: number) => {
    clock = at;
    const first = frames.entries().next().value;
    if (!first) throw new Error("No pending frame");
    const [id, callback] = first;
    frames.delete(id);
    callback(at);
  };
  const advance = (at: number) => {
    for (;;) {
      const next = [...timers.entries()].sort((a, b) => a[1].at - b[1].at)[0];
      if (!next || next[1].at > at) break;
      const [id, timer] = next;
      clock = timer.at;
      timers.delete(id);
      timer.callback();
    }
    clock = at;
  };
  return {
    log, probe, ports, context, frames, timers, frameAt, advance,
    setClock(at: number) { clock = at; },
    hide() { isVisible = false; },
    get reads() { return reads; },
  };
}

test("scroll gesture records once after 150 ms quiet and counts viewport updates and rAF callbacks", () => {
  const f = fixture();
  const key = {};
  f.probe.processedScroll(key, f.context, "runResult", "job-scroll-1");
  f.frameAt(16);
  f.frameAt(32);
  f.advance(100);
  f.probe.processedScroll(key, f.context, "runResult", "job-scroll-1");
  f.frameAt(120);
  f.advance(249);
  expect(f.log.snapshot().records).toHaveLength(0);
  f.advance(250);
  expect(f.log.snapshot().records).toMatchObject([
    { stage: "scrollGesture", durationMs: 250, calls: 2, safeCode: "runResult",
      outcome: "observed", jobId: "job-scroll-1" },
    { stage: "scrollGestureFrameGapMax", durationMs: 88, calls: 3,
      outcome: "observed", jobId: "job-scroll-1" },
  ]);
  f.advance(5_000);
  f.probe.dispose(key);
  expect(f.log.snapshot().records).toHaveLength(2);
  expect(f.frames.size).toBe(0);
  expect(f.timers.size).toBe(0);
});

test("continued scrolling closes at five seconds even while quiet timers keep resetting", () => {
  const f = fixture();
  const key = {};
  f.probe.processedScroll(key, f.context, "preview");
  for (let at = 100; at < 5_000; at += 100) {
    f.advance(at);
    f.probe.processedScroll(key, f.context, "preview");
  }
  f.advance(5_000);
  expect(f.log.snapshot().records).toMatchObject([
    { stage: "scrollGesture", durationMs: 5_000, calls: 50, safeCode: "preview", outcome: "observed" },
    { stage: "scrollGestureFrameGapMax", durationMs: 0, calls: 0, safeCode: "noFrames", outcome: "failed" },
  ]);
  expect(f.frames.size).toBe(0);
  expect(f.timers.size).toBe(0);
  f.advance(5_001);
  f.probe.processedScroll(key, f.context, "preview");
  f.advance(5_151);
  expect(f.log.snapshot().records).toHaveLength(4);
});

test("only four concurrent grid instances sample; a fifth does not even read a clock", () => {
  const f = fixture();
  const keys = Array.from({ length: 5 }, () => ({}));
  for (const key of keys.slice(0, 4)) f.probe.processedScroll(key, f.context, "document");
  const before = f.reads;
  f.probe.processedScroll(keys[4], f.context, "runResult");
  expect(f.reads).toBe(before);
  expect(f.frames.size).toBe(4);
  expect(f.timers.size).toBe(8);
  f.probe.dispose(keys[0]);
  f.probe.processedScroll(keys[4], f.context, "runResult");
  expect(f.frames.size).toBe(4);
  f.advance(150);
  expect(f.log.snapshot().records).toHaveLength(10);
  expect(f.frames.size).toBe(0);
  expect(f.timers.size).toBe(0);
});

test("disabled diagnostics do not call any port or read clocks", () => {
  let calls = 0;
  const unavailable = () => { calls += 1; throw new Error("Disabled diagnostics touched a port"); };
  const probe = new ScrollGesturePerformance({
    supportsFrame: unavailable, visible: unavailable,
    requestFrame: unavailable, cancelFrame: unavailable,
    setTimer: unavailable, clearTimer: unavailable,
  });
  const key = {};
  probe.processedScroll(key, undefined, "runResult");
  probe.dispose(key);
  expect(calls).toBe(0);
});

test("unsupported, hidden and empty frame samples are explicit failures", () => {
  for (const [options, reason] of [
    [{ frame: false }, "frameUnavailable"],
    [{ visible: false }, "notVisible"],
    [{}, "noFrames"],
  ] as const) {
    const f = fixture(options);
    f.probe.processedScroll({}, f.context, "document");
    f.advance(150);
    expect(f.log.snapshot().records).toMatchObject([
      { stage: "scrollGesture", durationMs: 150, calls: 1, safeCode: "document", outcome: "observed" },
      { stage: "scrollGestureFrameGapMax", durationMs: 0, calls: 0, safeCode: reason, outcome: "failed" },
    ]);
  }
});

test("visibility loss during a gesture invalidates smoothness even after valid frames", () => {
  const f = fixture();
  f.probe.processedScroll({}, f.context, "runResult");
  f.frameAt(16);
  f.hide();
  f.frameAt(32);
  f.advance(150);
  expect(f.log.snapshot().records[1]).toMatchObject({
    stage: "scrollGestureFrameGapMax", durationMs: 0, calls: 2,
    outcome: "failed", safeCode: "notVisible",
  });
  expect(f.frames.size).toBe(0);
});

test("unmount cancels a partial gesture once and a StrictMode remount can start a fresh gesture", () => {
  const f = fixture();
  const key = {};
  f.probe.processedScroll(key, f.context, "preview");
  f.frameAt(16);
  f.probe.dispose(key);
  f.probe.dispose(key);
  expect(f.log.snapshot().records).toMatchObject([
    { stage: "scrollGesture", durationMs: 16, calls: 1, safeCode: "preview", outcome: "canceled" },
    { stage: "scrollGestureFrameGapMax", durationMs: 16, calls: 1, outcome: "canceled" },
  ]);
  expect(f.timers.size).toBe(0);
  expect(f.frames.size).toBe(0);
  f.probe.processedScroll(key, f.context, "preview");
  f.advance(166);
  expect(f.log.snapshot().records).toHaveLength(4);
});

test("new Job identity cancels the old instance gesture instead of mixing Jobs", () => {
  const f = fixture();
  const key = {};
  f.probe.processedScroll(key, f.context, "runResult", "job-first");
  f.advance(30);
  f.probe.processedScroll(key, f.context, "runResult", "job-next");
  f.advance(180);
  expect(f.log.snapshot().records.filter(record => record.stage === "scrollGesture")).toMatchObject([
    { jobId: "job-first", durationMs: 30, calls: 1, outcome: "canceled" },
    { jobId: "job-next", durationMs: 150, calls: 1, outcome: "observed" },
  ]);
});

test("clock exceptions and backwards frame clocks are contained and never reported as successful zero delay", () => {
  const f = fixture();
  const broken = { ...f.context, now: () => { throw new Error("Clock failed"); } };
  expect(() => f.probe.processedScroll({}, broken, "runResult")).not.toThrow();
  expect(f.log.snapshot().records).toMatchObject([
    { stage: "scrollGesture", durationMs: 0, outcome: "failed" },
    { stage: "scrollGestureFrameGapMax", durationMs: 0, safeCode: "invalidClock", outcome: "failed" },
  ]);
  expect(f.frames.size).toBe(0);
  expect(f.timers.size).toBe(0);

  const backward = fixture();
  backward.setClock(100);
  backward.probe.processedScroll({}, backward.context, "preview");
  backward.frameAt(90);
  backward.advance(250);
  expect(backward.log.snapshot().records[1]).toMatchObject({
    durationMs: 0, calls: 1, safeCode: "invalidClock", outcome: "failed",
  });
});

test("backwards event or finish clocks mark both records failed even when after the gesture start", () => {
  const f = fixture();
  const key = {};
  f.probe.processedScroll(key, f.context, "runResult");
  f.setClock(100);
  f.probe.processedScroll(key, f.context, "runResult");
  f.setClock(90);
  f.probe.processedScroll(key, f.context, "runResult");
  expect(f.log.snapshot().records).toMatchObject([
    { stage: "scrollGesture", durationMs: 0, calls: 2, outcome: "failed" },
    { stage: "scrollGestureFrameGapMax", durationMs: 0, safeCode: "invalidClock", outcome: "failed" },
  ]);
  expect(f.frames.size).toBe(0);
  expect(f.timers.size).toBe(0);

  const finish = fixture();
  const finishKey = {};
  finish.probe.processedScroll(finishKey, finish.context, "preview");
  finish.frameAt(100);
  finish.setClock(90);
  finish.probe.dispose(finishKey);
  expect(finish.log.snapshot().records.every(record => record.outcome === "failed")).toBe(true);
});

test("late deadline handling still caps recorded gesture duration to five seconds", () => {
  const f = fixture();
  f.probe.processedScroll({}, f.context, "document");
  f.frameAt(16);
  const deadline = [...f.timers.values()].find(timer => timer.at === 5_000);
  f.setClock(20_000);
  deadline?.callback();
  expect(f.log.snapshot().records[0]).toMatchObject({ durationMs: 5_000, outcome: "observed" });
  expect(f.frames.size).toBe(0);
});

test("malformed frame scheduler is bounded even with thousands of zero-duration callbacks", () => {
  const f = fixture();
  f.probe.processedScroll({}, f.context, "runResult");
  for (let n = 0; n < MAX_SCROLL_FRAME_CALLBACKS; n += 1) f.frameAt(0);
  expect(f.frames.size).toBe(0);
  f.advance(150);
  expect(f.log.snapshot().records[1]).toMatchObject({
    durationMs: 0, calls: MAX_SCROLL_FRAME_CALLBACKS, outcome: "failed", safeCode: "frameLimit",
  });
});

test("synchronous rAF callbacks cannot recurse into an unbounded sampler", () => {
  const f = fixture();
  let requests = 0;
  const probe = new ScrollGesturePerformance({ ...f.ports, requestFrame(callback) {
    requests += 1;
    callback(0);
    return 1;
  } });
  expect(() => probe.processedScroll({}, f.context, "runResult")).not.toThrow();
  expect(requests).toBe(1);
  f.advance(150);
  expect(f.log.snapshot().records[1]).toMatchObject({
    calls: 1, durationMs: 0, outcome: "failed", safeCode: "frameUnavailable",
  });
});

test("timer failures cancel and release the active slot, even if cleanup and recording fail", () => {
  const f = fixture();
  const probe = new ScrollGesturePerformance({ ...f.ports,
    setTimer() { throw new Error("Timer unavailable"); },
    cancelFrame() { throw new Error("Cleanup unavailable"); },
  });
  const context = { ...f.context, log: { record() { throw new Error("Log failed"); } } };
  for (let n = 0; n < 5; n += 1) {
    expect(() => probe.processedScroll({}, context, "document")).not.toThrow();
  }
  // Each attempt can start; no failed timer retains one of the four slots.
  expect(f.frames.size).toBe(5);
  expect(f.timers.size).toBe(0);
  for (const callback of f.frames.values()) expect(() => callback(16)).not.toThrow();
});

test("gesture records contain closed kinds and Job correlation, never instance data or offsets", () => {
  const f = fixture();
  const key = { sourcePath: "/private/customer.parquet", scrollTop: 987 };
  f.probe.processedScroll(key, f.context, "document", "job-grid-1");
  f.advance(150);
  const snapshot = JSON.stringify(f.log.snapshot());
  expect(snapshot).not.toContain("customer");
  expect(snapshot).not.toContain("scrollTop");
  expect(snapshot).not.toContain("987");
  expect(f.log.snapshot().records[0]).toMatchObject({ safeCode: "document", jobId: "job-grid-1" });
});

test("actual development contexts aggregate scrolls throughout one enabled period", () => {
  const f = fixture();
  const store = new DevStatusStore();
  const cache = new PluginPerformanceContextCache(operation => ({
    ...developmentPluginPerformanceContext(f.log, store, operation), now: f.context.now,
  }), () => f.log.enabledEpoch);
  const key = {};
  f.probe.processedScroll(key, cache.get("query"), "runResult");
  f.advance(20);
  f.probe.processedScroll(key, cache.get("query"), "runResult");
  expect(f.log.snapshot().records).toHaveLength(0);
  f.advance(170);
  expect(f.log.snapshot().records.filter(record => record.stage === "scrollGesture"))
    .toMatchObject([{ calls: 2, outcome: "observed", durationMs: 170 }]);
  const original = cache.get("query");
  f.log.setEnabled(false);
  f.log.setEnabled(true);
  expect(cache.get("query")).not.toBe(original);
});

test("switching capture Off stops a running gesture before another clock or frame", () => {
 const f=fixture();let live=true;const context={...f.context,samplerLive:()=>live};f.probe.processedScroll({},context,"runResult");const reads=f.reads;live=false;f.frameAt(20);expect(f.reads).toBe(reads);expect(f.frames.size).toBe(0);expect(f.timers.size).toBe(0);expect(f.log.snapshot().records).toHaveLength(0);
});

for (const mode of ["ordinary", "development"] as const) {
  test(`${mode} runtime Off immediately cancels a gesture; On never joins the old interval`, () => {
    const f = fixture({ log: mode === "ordinary" ? pluginPerformanceLog : new PluginPerformanceLog() });
    const observed: string[] = [];
    const cache = new PluginPerformanceContextCache(operation => {
      const context = mode === "ordinary" ? enabledPluginPerformanceContext(operation)
        : developmentPluginPerformanceContext(f.log, {
          observe: (_attempt, record) => { observed.push(record.stage); },
          workerTiming: () => undefined,
        }, operation);
      return context ? { ...context, now: f.context.now } : undefined;
    }, () => f.log.enabledEpoch);
    const key = {};
    try {
      const first = cache.get("query");
      f.probe.processedScroll(key, first, "runResult");
      const staleFrames = [...f.frames.values()];
      const staleTimers = [...f.timers.values()];
      f.setClock(20);
      const reads = f.reads;
      f.log.setEnabled(false);
      // No next scroll, timer or rAF callback is needed to release any work.
      expect(f.frames.size).toBe(0);
      expect(f.timers.size).toBe(0);
      expect(f.reads).toBe(reads);
      expect(observed).toEqual([]);
      f.setClock(40);
      f.log.setEnabled(true);
      const second = cache.get("query");
      expect(second?.lifetimeSignal).not.toBe(first?.lifetimeSignal);
      f.probe.processedScroll(key, second, "runResult");
      const newReads = f.reads;
      for (const callback of staleFrames) callback(40);
      for (const timer of staleTimers) timer.callback();
      expect(f.reads).toBe(newReads);
      expect(f.frames.size).toBe(1);
      expect(f.timers.size).toBe(2);
      f.advance(190);
      expect(f.log.snapshot().records.filter(record => record.stage === "scrollGesture"))
        .toMatchObject([{ calls: 1, durationMs: 150, outcome: "observed" }]);
      expect(f.frames.size).toBe(0);
      expect(f.timers.size).toBe(0);
    } finally { f.log.setEnabled(false); }
  });

  test(`${mode} repeated enabled state and unchanged generation preserve a gesture`, () => {
    const f = fixture({ log: mode === "ordinary" ? pluginPerformanceLog : new PluginPerformanceLog() });
    f.log.setCaptureScope(321);
    const cache = new PluginPerformanceContextCache(operation => {
      const context = mode === "ordinary" ? enabledPluginPerformanceContext(operation)
        : developmentPluginPerformanceContext(f.log, new DevStatusStore(), operation);
      return context ? { ...context, now: f.context.now } : undefined;
    }, () => f.log.enabledEpoch);
    const key = {};
    try {
      const context = cache.get("query");
      f.probe.processedScroll(key, context, "runResult");
      f.advance(20);
      f.log.setEnabled(true);
      f.log.setCaptureScope(321);
      expect(cache.get("query")).toBe(context);
      expect(context?.lifetimeSignal?.aborted).toBe(false);
      f.probe.processedScroll(key, cache.get("query"), "runResult");
      f.advance(170);
      expect(f.log.snapshot().records.filter(record => record.stage === "scrollGesture"))
        .toMatchObject([{ calls: 2, durationMs: 170, outcome: "observed" }]);
    } finally { f.log.setEnabled(false); }
  });
}

test("generation replacement cancels scroll sampling even when the enabled gate stays on", () => {
  const f = fixture();
  const context = { ...f.context, lifetimeSignal: f.log.lifetimeSignal };
  f.probe.processedScroll({}, context, "runResult");
  const reads = f.reads;
  f.log.setCaptureScope(1);
  expect(f.frames.size).toBe(0);
  expect(f.timers.size).toBe(0);
  expect(f.reads).toBe(reads);
  expect(f.log.snapshot().records).toHaveLength(0);
});

test("an undefined scroll context releases previous diagnostic work without clocks or records", () => {
  const f = fixture();
  const key = {};
  f.probe.processedScroll(key, f.context, "runResult");
  const reads = f.reads;
  f.probe.processedScroll(key, undefined, "runResult");
  expect(f.frames.size).toBe(0);
  expect(f.timers.size).toBe(0);
  expect(f.reads).toBe(reads);
  expect(f.log.snapshot().records).toHaveLength(0);
});
