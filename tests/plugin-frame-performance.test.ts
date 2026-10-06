import { expect, test } from "bun:test";
import {
  PluginPerformanceLog, developmentPluginPerformanceContext,
  enabledPluginPerformanceContext, pluginPerformanceLog,
} from "../src/api/pluginPerformance";
import { PluginFramePerformance } from "../src/api/pluginFramePerformance";
import { queryPerformanceContext } from "./pluginFixtures";

function fixture({ frame = true, longTask = false, visible = true } = {}) {
  const log = new PluginPerformanceLog();
  log.setEnabled(true);
  const frames = new Map<number, FrameRequestCallback>();
  let nextHandle = 0;
  let clock = 0;
  let isVisible = visible;
  const context = queryPerformanceContext(log, () => clock);
  const probe = new PluginFramePerformance({
    supportsFrame: () => frame,
    supportsLongTask: () => longTask,
    visible: () => isVisible,
    requestFrame(callback) {
      const handle = ++nextHandle;
      frames.set(handle, callback);
      return handle;
    },
    cancelFrame(handle) { frames.delete(handle); },
  });
  const advance = (at: number) => {
    clock = at;
    const entry = frames.entries().next().value;
    if (!entry) throw new Error("No scheduled frame");
    const [handle, callback] = entry;
    frames.delete(handle);
    callback(at);
  };
  return { log, frames, context, probe, advance,
    hide() { isVisible = false; } };
}

test("opt-in frame intervals retain a bounded maximum and observed callback count", () => {
  const f = fixture();
  const sample = f.probe.begin(f.context);
  f.advance(16);
  f.advance(32);
  f.advance(110);
  sample?.finish();
  sample?.finish();
  expect(f.log.snapshot().records).toMatchObject([
    { stage: "frameApiSupport", safeCode: "rafYesLongTaskNo", durationMs: 0 },
    { stage: "frameGapMax", durationMs: 78, calls: 3, outcome: "observed" },
  ]);
  expect(f.frames.size).toBe(0);
  expect(JSON.stringify(f.log.snapshot())).not.toContain("/private/");
});

test("hidden or unsupported frames are explicit failures, never a zero-delay claim", () => {
  const hidden = fixture();
  const hiddenSample = hidden.probe.begin(hidden.context);
  hidden.advance(16);
  hidden.hide();
  hiddenSample?.finish();
  expect(hidden.log.snapshot().records.at(-1)).toMatchObject({
    stage: "frameGapMax", durationMs: 0, calls: 1,
    outcome: "failed", safeCode: "notVisible",
  });

  const unsupported = fixture({ frame: false, longTask: true });
  unsupported.probe.begin(unsupported.context)?.finish();
  expect(unsupported.log.snapshot().records).toMatchObject([
    { stage: "frameApiSupport", safeCode: "rafNoLongTaskYes" },
    { stage: "frameGapMax", durationMs: 0, calls: 0,
      outcome: "failed", safeCode: "frameUnavailable" },
  ]);
});

test("an operation shorter than one frame reports no sample rather than smoothness", () => {
  const f = fixture();
  f.probe.begin(f.context)?.finish();
  expect(f.log.snapshot().records.at(-1)).toMatchObject({
    stage: "frameGapMax", durationMs: 0, calls: 0,
    outcome: "failed", safeCode: "noFrames",
  });
});

test("switching capture Off stops a running Job frame loop without reading its clock", () => {
 const f=fixture();let live=true;let reads=0;const context={...f.context,samplerLive:()=>live,now:()=>{reads++;return 0;}};const sample=f.probe.begin(context);const before=reads;live=false;f.advance(20);sample?.finish();expect(reads).toBe(before);expect(f.frames.size).toBe(0);expect(f.log.snapshot().records.map(r=>r.stage)).toEqual(["frameApiSupport"]);
});

for (const mode of ["ordinary", "development"] as const) {
  test(`${mode} runtime Off immediately cancels Job frames and old callbacks cannot sample a later period`, () => {
    const f = fixture();
    const log = mode === "ordinary" ? pluginPerformanceLog : f.log;
    log.setEnabled(true);
    let reads = 0;
    const observed: string[] = [];
    const context = () => {
      const current = mode === "ordinary" ? enabledPluginPerformanceContext("query")
        : developmentPluginPerformanceContext(log, {
          observe: (_attempt, record) => { observed.push(record.stage); },
          workerTiming: () => undefined,
        }, "query");
      return current ? { ...current, now: () => { reads += 1; return 0; } } : undefined;
    };
    try {
      const sample = f.probe.begin(context());
      const stale = [...f.frames.values()];
      const before = reads;
      const oldObserved = [...observed];
      log.setEnabled(false);
      expect(f.frames.size).toBe(0);
      expect(reads).toBe(before);
      expect(observed).toEqual(oldObserved);
      log.setEnabled(true);
      const fresh = f.probe.begin(context());
      const newReads = reads;
      for (const callback of stale) callback(20);
      sample?.finish();
      expect(reads).toBe(newReads);
      expect(f.frames.size).toBe(1);
      expect(log.snapshot().records.map(record => record.stage)).toEqual(["frameApiSupport"]);
      fresh?.finish();
      expect(f.frames.size).toBe(0);
    } finally { log.setEnabled(false); }
  });
}

test("capture generation changes cancel Job frame handles without waiting for terminal completion", () => {
  const f = fixture();
  const sample = f.probe.begin({ ...f.context, lifetimeSignal: f.log.lifetimeSignal });
  f.log.setCaptureScope(50);
  expect(f.frames.size).toBe(0);
  sample?.finish();
  expect(f.log.snapshot().records).toHaveLength(0);
});
