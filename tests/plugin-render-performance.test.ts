import { expect, test } from "bun:test";
import {
  PLUGIN_PERFORMANCE_SCHEMA,
  PluginPerformanceLog,
  observePluginPerformance,
  developmentPluginPerformanceContext,
  enabledPluginPerformanceContext,
  pluginPerformanceLog,
  type PluginPerformanceContext,
} from "../src/api/pluginPerformance";
import {
  armPluginGridPerformance,
  pluginGridRenderKey,
  PluginRenderPerformance,
} from "../src/api/pluginRenderPerformance";
import { queryPerformanceContext } from "./pluginFixtures";

function fixture(visible = true, log = new PluginPerformanceLog()) {
  log.clear();
  log.setEnabled(true);
  let clock = 0;
  let nextHandle = 0;
  let flushes = 0;
  const frames = new Map<number, FrameRequestCallback>();
  const timers = new Map<number, () => void>();
  const context = queryPerformanceContext(log, () => ++clock);
  const probe = new PluginRenderPerformance({
    requestFrame(callback) {
      const id = ++nextHandle;
      frames.set(id, callback);
      return id;
    },
    cancelFrame(handle) { frames.delete(handle); },
    setTimer(callback) {
      const id = ++nextHandle;
      timers.set(id, callback);
      return id;
    },
    clearTimer(handle) { timers.delete(handle); },
    visible: () => visible,
    flush: () => { flushes += 1; },
  });
  const nextFrame = () => {
    const entry = frames.entries().next().value;
    if (!entry) throw new Error("No pending frame");
    const [id, callback] = entry;
    frames.delete(id);
    callback(0);
  };
  const nextTimeout = () => {
    const callback = timers.values().next().value;
    if (!callback) throw new Error("No pending timeout");
    callback();
  };
  return { probe, log, context, frames, timers, nextFrame, nextTimeout,
    stages: () => log.snapshot().records.map(record => record.stage),
    get flushes() { return flushes; }, get clockReads() { return clock; } };
}

test("published Run commit and first frame opportunity are correlated without double-counting StrictMode", () => {
  const f = fixture();
  f.probe.arm(f.context, { key: "job-1", jobId: "job-1" }, 0);
  observePluginPerformance(f.context, "statePublish", 0, { jobId: "job-1" });
  const strictCleanup = f.probe.committed("job-1");
  strictCleanup?.();
  const finalCleanup = f.probe.committed("job-1");
  expect(f.stages()).toEqual(["statePublish", "renderCommit"]);
  f.nextFrame();
  expect(f.stages()).not.toContain("firstFrameOpportunity");
  f.nextFrame();
  finalCleanup?.();
  expect(f.stages()).toEqual(["statePublish", "renderCommit", "firstFrameOpportunity"]);
  expect(f.log.snapshot().records.every(record => record.jobId === "job-1"
    && record.schemaVersion === PLUGIN_PERFORMANCE_SCHEMA)).toBe(true);
  expect(f.flushes).toBe(1);
  expect(f.timers.size).toBe(0);
  expect(f.frames.size).toBe(0);
});

test("closed or never presented Run expires without inventing a first frame", () => {
  const f = fixture();
  f.probe.arm(f.context, { key: "job-closed", jobId: "job-closed" }, 0);
  const cleanup = f.probe.committed("job-closed");
  cleanup?.();
  f.nextFrame();
  f.nextFrame();
  expect(f.stages()).toEqual(["renderCommit", "renderProbeExpired"]);
  expect(f.log.snapshot().records.at(-1)).toMatchObject({
    safeCode: "routeChanged", outcome: "canceled",
  });
  f.probe.arm(f.context, { key: "job-never-mounted", jobId: "job-never-mounted" }, 0);
  f.nextTimeout();
  expect(f.log.snapshot().records.at(-1)).toMatchObject({
    stage: "renderProbeExpired", safeCode: "notObserved", outcome: "failed",
  });
  expect(f.flushes).toBe(2);
  expect(f.timers.size).toBe(0);
});

test("disabled context and unsafe Job identities never allocate a render probe", () => {
  const f = fixture();
  f.probe.arm(undefined, { key: "job-1", jobId: "job-1" }, 0);
  f.probe.arm(f.context, { key: "/private/secret.parquet", jobId: "job-2" }, 0);
  expect(f.timers.size).toBe(0);
  expect(f.frames.size).toBe(0);
  expect(f.log.snapshot().records).toEqual([]);
});

test("grid clock failures cannot escape replacement, capacity, commit or expiry", () => {
  const f = fixture();
  const broken: PluginPerformanceContext = {
    ...f.context, now() { throw new Error("broken diagnostic clock"); },
  };
  const arm = (key: string) => f.probe.arm(broken, { key, jobId: key, kind: "grid" }, 0);
  arm("job-grid");
  expect(() => arm("job-grid")).not.toThrow();
  expect(f.timers.size).toBe(1);
  expect(() => f.probe.committed("job-grid", "grid")).not.toThrow();
  expect(f.probe.hasPendingGrid("job-grid")).toBe(false);
  expect(f.timers.size).toBe(0);
  expect(f.frames.size).toBe(0);
  arm("job-expired");
  expect(() => f.nextTimeout()).not.toThrow();
  expect(f.probe.hasPendingGrid("job-expired")).toBe(false);
  expect(f.timers.size).toBe(0);
  for (let index = 0; index < 9; index += 1) {
    expect(() => arm(`job-grid-${index}`)).not.toThrow();
  }
  expect(f.probe.hasPendingGrid("job-grid-0")).toBe(false);
  expect(f.timers.size).toBe(8);
  for (let index = 1; index < 9; index += 1) {
    expect(() => f.probe.expire(`job-grid-${index}`, "closed", "canceled", "grid")).not.toThrow();
  }
  expect(f.timers.size).toBe(0);
  expect(f.log.snapshot().records).toHaveLength(0);
});

test("capacity and hidden pages expire without publishing invented paint evidence", () => {
  const f = fixture(false);
  for (let index = 0; index < 9; index += 1) {
    f.probe.arm(f.context, { key: `job-${index}`, jobId: `job-${index}` }, 0);
  }
  expect(f.timers.size).toBe(8);
  expect(f.log.snapshot().records[0]).toMatchObject({
    stage: "renderProbeExpired", jobId: "job-0", safeCode: "capacity",
  });
  f.probe.committed("job-8");
  f.nextFrame();
  f.nextFrame();
  expect(f.log.snapshot().records.at(-1)).toMatchObject({
    stage: "renderProbeExpired", jobId: "job-8", safeCode: "notVisible",
  });
  expect(f.stages()).not.toContain("firstFrameOpportunity");
});

for (const [name, operation, attemptId, key] of [
  ["File publication correlates through the Open attempt without mislabelling a Session as a Job",
    "open", "open-attempt-1", "session-1"],
  ["Preview publication retains its one request correlation through the visible data frame",
    "dataPreview", "preview-42", "preview-42"],
] as const) {
  test(name, () => {
    const f = fixture();
    const context: PluginPerformanceContext = {
      ...f.context,
      operation,
      attemptId,
    };
    f.probe.arm(context, { key }, 0);
    observePluginPerformance(context, "statePublish", 0);
    const cleanup = f.probe.committed(key);
    f.nextFrame();
    f.nextFrame();
    cleanup?.();
    expect(f.stages()).toEqual(["statePublish", "renderCommit", "firstFrameOpportunity"]);
    expect(f.log.snapshot().records.every(record => record.operation === operation
      && record.attemptId === attemptId && record.jobId === undefined)).toBe(true);
    expect(f.flushes).toBe(1);
  });
}

for (const [name, key, kind, stages] of [
  ["pending Query feedback uses its own commit and frame stages before the Run result",
    "feedback:query-attempt-1", "feedback", ["feedbackCommit", "firstFeedbackFrame"]],
  ["cancel-requested UI uses a distinct feedback stage pair",
    "cancel-feedback:query-attempt-1", "cancelFeedback", ["cancelFeedbackCommit", "firstCancelFeedbackFrame"]],
] as const) {
  test(name, () => {
    const f = fixture();
    f.probe.arm(f.context, { key, kind }, 0);
    const cleanup = f.probe.committed(key);
    f.nextFrame();
    f.nextFrame();
    cleanup?.();
    expect(f.stages()).toEqual([...stages]);
    expect(f.log.snapshot().records.every(record => record.attemptId === "query-attempt-1"
      && record.jobId === undefined)).toBe(true);
  });
}

test("a fast result may supersede feedback without inventing a visible loading frame", () => {
  const f = fixture();
  f.probe.arm(f.context,
    { key: "feedback:query-attempt-1", kind: "feedback" }, 0);
  f.probe.committed("feedback:query-attempt-1");
  f.probe.expire("feedback:query-attempt-1", "feedbackSuperseded", "canceled");
  expect(f.stages()).toEqual(["feedbackCommit", "renderProbeExpired"]);
  expect(f.log.snapshot().records.at(-1)).toMatchObject({
    safeCode: "feedbackSuperseded", outcome: "canceled",
  });
  expect(f.frames.size).toBe(0);
});

test("old owner cleanup cannot publish into a fresh Worker epoch probe", () => {
  const f = fixture();
  const next: PluginPerformanceContext = {
    ...f.context,
    attemptId: "query-attempt-2",
    epochReference: "plugin-parquet:epoch-2",
  };
  f.probe.arm(f.context, { key: "job-old", jobId: "job-old" }, 0);
  f.probe.committed("job-old")?.();
  f.probe.arm(next, { key: "job-new", jobId: "job-new" }, 0);
  f.probe.committed("job-new");
  f.nextFrame();
  f.nextFrame();
  f.nextFrame();
  f.nextFrame();
  const old = f.log.snapshot().records.filter(record => record.jobId === "job-old");
  const fresh = f.log.snapshot().records.filter(record => record.jobId === "job-new");
  expect(old.map(record => record.stage)).toEqual(["renderCommit", "renderProbeExpired"]);
  expect(old.every(record => record.epochReference === "plugin-parquet:epoch-1")).toBe(true);
  expect(fresh.map(record => record.stage)).toEqual(["renderCommit", "firstFrameOpportunity"]);
  expect(fresh.every(record => record.epochReference === "plugin-parquet:epoch-2")).toBe(true);
  expect(f.frames.size).toBe(0);
});

test("a real grid viewport commits once from its Job start without claiming a paint opportunity", () => {
  const f = fixture();
  f.probe.arm(f.context, { key: "job-grid", jobId: "job-grid", kind: "grid" }, 0);
  expect(f.probe.hasPendingGrid("job-grid")).toBe(true);
  const cleanup = f.probe.committed("job-grid", "grid");
  cleanup?.();
  f.probe.committed("job-grid", "grid");
  expect(f.log.snapshot().records).toEqual([
    expect.objectContaining({ stage: "gridFirstVisible", durationMs: 1, jobId: "job-grid" }),
  ]);
  expect(f.frames.size).toBe(0);
  expect(f.timers.size).toBe(0);
  expect(f.flushes).toBe(1);
  expect(f.probe.hasPendingGrid("job-grid")).toBe(false);
});

test("the Run page and its Rows commit independently for the same Query Job", () => {
  const f = fixture();
  f.probe.arm(f.context, { key: "job-query", jobId: "job-query" }, 0);
  f.probe.arm(f.context, { key: "job-query", jobId: "job-query", kind: "grid" }, 0);
  const pageCleanup = f.probe.committed("job-query");
  expect(f.stages()).toEqual(["renderCommit"]);
  expect(f.timers.size).toBe(2);
  f.probe.committed("job-query", "grid");
  expect(f.stages()).toEqual(["renderCommit", "gridFirstVisible"]);
  f.nextFrame();
  f.nextFrame();
  pageCleanup?.();
  expect(f.stages()).toEqual(["renderCommit", "gridFirstVisible", "firstFrameOpportunity"]);
  expect(f.flushes).toBe(2);
});

test("a Run page on another view than its Rows and an empty grid expire without claiming visible rows", () => {
  const f = fixture();
  // Neither route calls committed(kind=grid): only a real nonempty viewport can.
  for (const key of ["job-plan-view", "job-empty"]) {
    f.probe.arm(f.context, { key, jobId: key, kind: "grid" }, 0);
    f.nextTimeout();
    f.probe.committed(key, "grid");
  }
  expect(f.stages()).toEqual(["renderProbeExpired", "renderProbeExpired"]);
  expect(f.log.snapshot().records.every((record) => record.safeCode === "notObserved"
    && record.outcome === "failed")).toBe(true);
  expect(f.frames.size).toBe(0);
  expect(f.timers.size).toBe(0);
});

test("grid expiry cannot consume a pending page commit and hidden grids never claim visibility", () => {
  const f = fixture(false);
  f.probe.arm(f.context, { key: "job-grid", jobId: "job-grid" }, 0);
  f.probe.arm(f.context, { key: "job-grid", jobId: "job-grid", kind: "grid" }, 0);
  f.probe.committed("job-grid", "grid");
  expect(f.log.snapshot().records.at(-1)).toMatchObject({
    stage: "renderProbeExpired", safeCode: "notVisible", outcome: "failed",
  });
  expect(f.timers.size).toBe(1);
  f.probe.committed("job-grid");
  expect(f.stages()).toEqual(["renderProbeExpired", "renderCommit"]);
  f.probe.expire("job-grid", "routeChanged", "canceled");
  expect(f.timers.size).toBe(0);
  expect(f.frames.size).toBe(0);
});

test("disabled grid diagnostics do not create weak correlations, take clocks or schedule work", () => {
  const f = fixture();
  const table = {};
  armPluginGridPerformance(undefined, { key: "job-disabled", jobId: "job-disabled" }, 0, table);
  f.probe.arm(undefined, { key: "job-disabled", kind: "grid" }, 0);
  f.probe.committed("job-disabled", "grid");
  expect(f.probe.hasPendingGrid("job-disabled")).toBe(false);
  expect(pluginGridRenderKey(table)).toBeUndefined();
  expect(f.clockReads).toBe(0);
  expect(f.frames.size).toBe(0);
  expect(f.timers.size).toBe(0);
});

test("capture Off retires grid geometry probes while development result observations remain", () => {
 const f=fixture();let live=true;const opt={...f.context,samplerLive:()=>live};f.probe.arm(opt,{key:"grid",kind:"grid"},0);live=false;
 expect(f.probe.hasPendingGrid("grid")).toBe(false);expect(f.clockReads).toBe(0);expect(f.timers.size).toBe(0);
 const log=new PluginPerformanceLog();const observed:string[]=[];const dev={...developmentPluginPerformanceContext(log,{observe:(_attempt,r)=>observed.push(r.stage),workerTiming:()=>undefined},"query"),now:()=>1};
 f.probe.arm(dev,{key:"dev"},0);f.probe.committed("dev");f.nextFrame();f.nextFrame();expect(observed).toEqual(["renderCommit","firstFrameOpportunity"]);expect(log.snapshot().records).toHaveLength(0);
});

for (const mode of ["ordinary", "development"] as const) {
  test(`${mode} runtime Off cancels all render probes immediately and stale expiry cannot consume a new probe`, () => {
    const f = fixture(true, mode === "ordinary" ? pluginPerformanceLog : new PluginPerformanceLog());
    const observed: string[] = [];
    const context = () => {
      const current = mode === "ordinary" ? enabledPluginPerformanceContext("query")
        : developmentPluginPerformanceContext(f.log, {
          observe: (_attempt, record) => { observed.push(record.stage); },
          workerTiming: () => undefined,
        }, "query");
      return current ? { ...current, now: f.context.now } : undefined;
    };
    try {
      const old = context();
      for (const kind of ["result", "feedback", "cancelFeedback", "grid"] as const) {
        f.probe.arm(old, { key: kind, kind }, 0);
        if (kind !== "grid") f.probe.committed(kind, kind);
      }
      const staleTimers = [...f.timers.values()];
      const staleFrames = [...f.frames.values()];
      expect(f.timers.size).toBe(4);
      expect(f.frames.size).toBe(3);
      const reads = f.clockReads;
      const before = [...observed];
      f.log.setEnabled(false);
      expect(f.frames.size).toBe(0);
      expect(f.timers.size).toBe(0);
      expect(f.clockReads).toBe(reads);
      expect(f.flushes).toBe(0);
      expect(f.probe.hasPendingGrid("grid")).toBe(false);
      expect(observed).toEqual(before);
      f.log.setEnabled(true);
      f.probe.arm(context(), { key: "result", kind: "result" }, 0);
      for (const callback of staleTimers) callback();
      for (const callback of staleFrames) callback(0);
      expect(f.timers.size).toBe(1);
      expect(f.clockReads).toBe(reads);
      expect(f.flushes).toBe(0);
      expect(observed).toEqual(before);
      expect(f.probe.committed("result", "result")).toBeDefined();
      f.nextFrame();
      f.nextFrame();
      expect(f.stages()).toEqual(["renderCommit", "firstFrameOpportunity"]);
      expect(f.timers.size).toBe(0);
      expect(f.frames.size).toBe(0);
    } finally { f.log.setEnabled(false); }
  });
}

test("capture generation replacement synchronously cancels grid and second render frame", () => {
  const f = fixture();
  const context = { ...f.context, lifetimeSignal: f.log.lifetimeSignal };
  f.probe.arm(context, { key: "result" }, 0);
  f.probe.committed("result");
  f.nextFrame();
  f.probe.arm(context, { key: "grid", kind: "grid" }, 0);
  const reads = f.clockReads;
  f.log.setCaptureScope(100);
  expect(f.frames.size).toBe(0);
  expect(f.timers.size).toBe(0);
  expect(f.clockReads).toBe(reads);
  expect(f.flushes).toBe(0);
  expect(f.probe.hasPendingGrid("grid")).toBe(false);
});
