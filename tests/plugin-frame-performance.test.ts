import { expect, test } from "bun:test";
import { PluginPerformanceLog } from "../src/api/pluginPerformance";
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
