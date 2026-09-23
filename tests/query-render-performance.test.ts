import { expect, test } from "bun:test";
import {
  PLUGIN_PERFORMANCE_SCHEMA,
  PluginPerformanceLog,
  observePluginPerformance,
  type PluginPerformanceContext,
} from "../src/api/pluginPerformance";
import { QueryRenderPerformance } from "../src/api/queryRenderPerformance";

function fixture(visible = true) {
  const log = new PluginPerformanceLog();
  log.setEnabled(true);
  let clock = 0;
  let nextHandle = 0;
  let flushes = 0;
  const frames = new Map<number, FrameRequestCallback>();
  const timers = new Map<number, () => void>();
  const context: PluginPerformanceContext = {
    log,
    operation: "query",
    attemptId: "query-attempt-1",
    providerId: "prisena.plugin.parquet.v1",
    now: () => ++clock,
  };
  const probe = new QueryRenderPerformance({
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
    get flushes() { return flushes; } };
}

test("published Run commit and first frame opportunity are correlated without double-counting StrictMode", () => {
  const f = fixture();
  f.probe.arm(f.context, "job-1", 0);
  observePluginPerformance(f.context, "statePublish", 0, { jobId: "job-1" });
  const strictCleanup = f.probe.committed("job-1");
  strictCleanup?.();
  const finalCleanup = f.probe.committed("job-1");
  expect(f.log.snapshot().records.map(record => record.stage))
    .toEqual(["statePublish", "renderCommit"]);
  f.nextFrame();
  expect(f.log.snapshot().records.some(record => record.stage === "firstFrameOpportunity")).toBe(false);
  f.nextFrame();
  finalCleanup?.();
  expect(f.log.snapshot().records.map(record => record.stage))
    .toEqual(["statePublish", "renderCommit", "firstFrameOpportunity"]);
  expect(f.log.snapshot().records.every(record => record.jobId === "job-1"
    && record.schemaVersion === PLUGIN_PERFORMANCE_SCHEMA)).toBe(true);
  expect(f.flushes).toBe(1);
  expect(f.timers.size).toBe(0);
  expect(f.frames.size).toBe(0);
});

test("closed or never presented Run expires without inventing a first frame", () => {
  const f = fixture();
  f.probe.arm(f.context, "job-closed", 0);
  const cleanup = f.probe.committed("job-closed");
  cleanup?.();
  f.nextFrame();
  f.nextFrame();
  expect(f.log.snapshot().records.map(record => record.stage))
    .toEqual(["renderCommit", "renderProbeExpired"]);
  expect(f.log.snapshot().records.at(-1)).toMatchObject({
    safeCode: "routeChanged", outcome: "canceled",
  });
  f.probe.arm(f.context, "job-never-mounted", 0);
  f.nextTimeout();
  expect(f.log.snapshot().records.at(-1)).toMatchObject({
    stage: "renderProbeExpired", safeCode: "notObserved", outcome: "failed",
  });
  expect(f.flushes).toBe(2);
  expect(f.timers.size).toBe(0);
});

test("disabled context and unsafe Job identities never allocate a render probe", () => {
  const f = fixture();
  f.probe.arm(undefined, "job-1", 0);
  f.probe.arm(f.context, "/private/secret.parquet", 0);
  expect(f.timers.size).toBe(0);
  expect(f.frames.size).toBe(0);
  expect(f.log.snapshot().records).toEqual([]);
});

test("capacity and hidden pages expire without publishing invented paint evidence", () => {
  const f = fixture(false);
  for (let index = 0; index < 9; index += 1) {
    f.probe.arm(f.context, `job-${index}`, 0);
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
  expect(f.log.snapshot().records.some(record => record.stage === "firstFrameOpportunity")).toBe(false);
});
