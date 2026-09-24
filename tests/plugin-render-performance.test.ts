import { expect, test } from "bun:test";
import {
  PLUGIN_PERFORMANCE_SCHEMA,
  PluginPerformanceLog,
  observePluginPerformance,
  type PluginPerformanceContext,
} from "../src/api/pluginPerformance";
import { PluginRenderPerformance } from "../src/api/pluginRenderPerformance";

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
    epochReference: "plugin-parquet:epoch-1",
    now: () => ++clock,
  };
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
    get flushes() { return flushes; } };
}

test("published Run commit and first frame opportunity are correlated without double-counting StrictMode", () => {
  const f = fixture();
  f.probe.arm(f.context, { key: "job-1", jobId: "job-1" }, 0);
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
  f.probe.arm(f.context, { key: "job-closed", jobId: "job-closed" }, 0);
  const cleanup = f.probe.committed("job-closed");
  cleanup?.();
  f.nextFrame();
  f.nextFrame();
  expect(f.log.snapshot().records.map(record => record.stage))
    .toEqual(["renderCommit", "renderProbeExpired"]);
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
  expect(f.log.snapshot().records.some(record => record.stage === "firstFrameOpportunity")).toBe(false);
});

test("File publication correlates through the Open attempt without mislabelling a Session as a Job", () => {
  const f = fixture();
  const open: PluginPerformanceContext = {
    ...f.context,
    operation: "open",
    attemptId: "open-attempt-1",
  };
  f.probe.arm(open, { key: "session-1" }, 0);
  observePluginPerformance(open, "statePublish", 0);
  const cleanup = f.probe.committed("session-1");
  f.nextFrame();
  f.nextFrame();
  cleanup?.();
  expect(f.log.snapshot().records.map(record => record.stage))
    .toEqual(["statePublish", "renderCommit", "firstFrameOpportunity"]);
  expect(f.log.snapshot().records.every(record => record.operation === "open"
    && record.attemptId === "open-attempt-1" && record.jobId === undefined)).toBe(true);
  expect(f.flushes).toBe(1);
});

test("Preview publication retains its one request correlation through the visible data frame", () => {
  const f = fixture();
  const preview: PluginPerformanceContext = {
    ...f.context,
    operation: "dataPreview",
    attemptId: "preview-42",
  };
  f.probe.arm(preview, { key: "preview-42" }, 0);
  observePluginPerformance(preview, "statePublish", 0);
  f.probe.committed("preview-42");
  f.nextFrame();
  f.nextFrame();
  expect(f.log.snapshot().records.map(record => record.stage))
    .toEqual(["statePublish", "renderCommit", "firstFrameOpportunity"]);
  expect(f.log.snapshot().records.every(record => record.operation === "dataPreview"
    && record.attemptId === "preview-42" && record.jobId === undefined)).toBe(true);
});

test("pending Query feedback uses its own commit and frame stages before the Run result", () => {
  const f = fixture();
  f.probe.arm(f.context,
    { key: "feedback:query-attempt-1", kind: "feedback" }, 0);
  const cleanup = f.probe.committed("feedback:query-attempt-1");
  f.nextFrame();
  f.nextFrame();
  cleanup?.();
  expect(f.log.snapshot().records.map(record => record.stage))
    .toEqual(["feedbackCommit", "firstFeedbackFrame"]);
  expect(f.log.snapshot().records.every(record => record.attemptId === "query-attempt-1"
    && record.jobId === undefined)).toBe(true);
});

test("a fast result may supersede feedback without inventing a visible loading frame", () => {
  const f = fixture();
  f.probe.arm(f.context,
    { key: "feedback:query-attempt-1", kind: "feedback" }, 0);
  f.probe.committed("feedback:query-attempt-1");
  f.probe.expire("feedback:query-attempt-1", "feedbackSuperseded", "canceled");
  expect(f.log.snapshot().records.map(record => record.stage))
    .toEqual(["feedbackCommit", "renderProbeExpired"]);
  expect(f.log.snapshot().records.at(-1)).toMatchObject({
    safeCode: "feedbackSuperseded", outcome: "canceled",
  });
  expect(f.frames.size).toBe(0);
});

test("cancel-requested UI uses a distinct feedback stage pair", () => {
  const f = fixture();
  f.probe.arm(f.context,
    { key: "cancel-feedback:query-attempt-1", kind: "cancelFeedback" }, 0);
  f.probe.committed("cancel-feedback:query-attempt-1");
  f.nextFrame();
  f.nextFrame();
  expect(f.log.snapshot().records.map(record => record.stage))
    .toEqual(["cancelFeedbackCommit", "firstCancelFeedbackFrame"]);
  expect(f.log.snapshot().records.every(record => record.attemptId === "query-attempt-1"
    && record.jobId === undefined)).toBe(true);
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
