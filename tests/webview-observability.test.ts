import { describe, expect, test } from "bun:test";
import { PluginPerformanceLog, developmentPluginPerformanceContext, safePluginPerformanceId, type PluginPerformanceContext } from "../src/api/pluginPerformance";
import { WebviewPerformance, type WebviewPerformancePorts } from "../src/performance/webviewPerformance";
import { UiActionPerformance } from "../src/performance/uiActionPerformance";
import { ReactRenderObservation } from "../src/performance/PerformanceProfiler";
import { EditorProjectionOwner, EditorProjectionReceiver, type ProjectionPorts } from "../src/performance/editorProjectionPerformance";
import type { PerformanceEditorProjectionV1 } from "../src/generated/wire/types";
import { refreshPolicyChanges } from "../src/refreshPolicy";
import { DEFAULT_SETTINGS_VIEW } from "../src/applicationSettings";

function capture(dev = false) {
  const log = new PluginPerformanceLog(2048);
  let at = 10, reads = 0;
  log.setCaptureScope(1); log.setEnabled(true);
  const context = (): PluginPerformanceContext => {
    const epoch = log.enabledEpoch;
    const base = dev ? developmentPluginPerformanceContext(log, { observe() {}, workerTiming() {} }, "job")
      : { log, operation: "job" as const, lifetimeSignal: log.lifetimeSignal, samplerLive: () => log.enabled && log.enabledEpoch === epoch };
    return { ...base, now: () => { reads++; return at; } };
  };
  return { log, context, set at(value: number) { at = value; }, get at() { return at; }, get reads() { return reads; }, resetReads() { reads = 0; } };
}
function scheduler() {
  let next = 0;
  const timers = new Map<number, () => void>(), delays = new Map<number, number>(), frames = new Map<number, FrameRequestCallback>();
  return { timers, frames,
    timer: (run: () => void, delay: number) => { timers.set(++next,run); delays.set(next,delay); return next; }, cancel: (id: number) => { timers.delete(id); delays.delete(id); },
    frame: (run: FrameRequestCallback) => { frames.set(++next,run); return next; }, cancelFrame: (id: number) => { frames.delete(id); },
    tick(delay?: number) { const entry = [...timers].find(([id]) => delay === undefined || delays.get(id) === delay); if (entry) { timers.delete(entry[0]); delays.delete(entry[0]); entry[1](); } },
    paint(at: number) { const entry = frames.entries().next().value; if (entry) { frames.delete(entry[0]); entry[1](at); } },
  };
}
function collector(dev = false, supported = true) {
  const c = capture(dev), s = scheduler();
  let visible = true, focused = true, observe: ((entries: readonly PerformanceEntry[]) => void) | undefined, clockReads = 0;
  const listeners = new Map<string, () => void>();
  const ports: WebviewPerformancePorts = { available: () => true, now: () => { clockReads++; return c.at; }, visible: () => visible, focused: () => focused,
    timer: s.timer, cancelTimer: s.cancel, frame: s.frame, cancelFrame: s.cancelFrame,
    observeEvents: receive => { if (!supported) return undefined; observe = receive; return () => { observe = undefined; }; },
    listen: (name,run) => { listeners.set(name,run); return () => { listeners.delete(name); }; },
  };
  const runtime = new WebviewPerformance(ports);
  return { c,s,runtime,listeners,ports, get clockReads() { return clockReads; }, get observe() { return observe; },
    visible(value: boolean) { visible = value; listeners.get("visibilitychange")?.(); }, focus(value: boolean) { focused = value; listeners.get(value ? "focus" : "blur")?.(); } };
}
function event(name: string, start = 11, processingStart = 13, duration = 24): PerformanceEntry & { processingStart: number } {
  return { name, entryType: "event", startTime: start, processingStart, duration, toJSON() { return {}; } };
}

describe("foreground WebView observations", () => {
  test("startup-policy retry resamples, while saved next-launch edits leave cadence and heartbeat unchanged", () => {
    refreshPolicyChanges.reset();
    const f = collector(); f.runtime.update(f.c.context());
    for (let i = 0; i < 17; i += 1) { f.c.at = 20 + i * 16; f.s.paint(f.c.at); }
    expect(f.runtime.environment().refreshIntervalUs).toBe(16000);
    const failed = { ...DEFAULT_SETTINGS_VIEW, appearance: { ...DEFAULT_SETTINGS_VIEW.appearance,
      highRefreshRateApplication: "failed" as const, highRefreshRateApplicationSequence: 1,
    } };
    refreshPolicyChanges.observe(failed);
    expect(f.runtime.environment().refreshIntervalUs).toBeUndefined();
    expect(f.s.timers.size).toBe(2);
    f.s.tick(250);
    const obsolete = f.s.frames.values().next().value!;
    const applied = { ...failed, appearance: { ...failed.appearance,
      highRefreshRateApplication: "applied" as const, highRefreshRateApplicationSequence: 2,
    } };
    refreshPolicyChanges.observe(applied);
    const reads = f.clockReads; obsolete(300);
    expect(f.clockReads).toBe(reads);
    expect(f.s.frames.size).toBe(0);
    f.s.tick(250);
    for (let i = 0; i < 17; i += 1) { f.c.at = 600 + i * 1000 / 120; f.s.paint(f.c.at); }
    expect(f.runtime.environment().refreshIntervalUs).toBe(8333);
    refreshPolicyChanges.observe(applied);
    expect(f.s.timers.size).toBe(1); expect(f.s.frames.size).toBe(0);
    const restart = { ...applied, documentRevision: 1, appearance: { ...applied.appearance,
      highRefreshRate: { value: true, default: false, modified: true },
      highRefreshRateApplication: "restartRequired" as const, highRefreshRateApplicationSequence: 3,
    } };
    refreshPolicyChanges.observe(restart);
    const undone = { ...applied, documentRevision: 2, appearance: { ...applied.appearance,
      highRefreshRateApplicationSequence: 4,
    } };
    refreshPolicyChanges.observe(undone);
    expect(f.runtime.environment().refreshIntervalUs).toBe(8333);
    expect(f.s.timers.size).toBe(1); expect(f.s.frames.size).toBe(0);
    const retry = { ...undone, appearance: { ...undone.appearance,
      highRefreshRateApplication: "failed" as const, highRefreshRateApplicationSequence: 5,
    } };
    refreshPolicyChanges.observe(retry);
    const recovered = { ...undone, appearance: { ...undone.appearance, highRefreshRateApplicationSequence: 6 } };
    refreshPolicyChanges.observe(recovered);
    expect(f.runtime.environment().refreshIntervalUs).toBeUndefined();
    expect(f.s.timers.size).toBe(2);
    f.s.tick(250);
    for (let i = 0; i < 17; i += 1) { f.c.at = 1000 + i * 1000 / 240; f.s.paint(f.c.at); }
    expect(f.runtime.environment().refreshIntervalUs).toBe(4167);
    refreshPolicyChanges.observe(retry); // Old failed snapshot cannot regress the policy.
    refreshPolicyChanges.observe(recovered);
    expect(f.s.timers.size).toBe(1); expect(f.s.frames.size).toBe(0);
    f.runtime.stop();
    refreshPolicyChanges.observe({ ...DEFAULT_SETTINGS_VIEW, documentRevision: 3 });
    expect(f.s.frames.size).toBe(0); expect(f.s.timers.size).toBe(0);
    refreshPolicyChanges.reset();
  });
  test("one hundred valid entries separate inspected record loss from unknown skipped entries", () => {
    const f = collector(); f.runtime.update(f.c.context()); f.c.at = 100;
    f.observe!(Array.from({length:100}, () => event("click")));
    expect(f.c.log.snapshot().records.filter(r => r.stage === "eventTimingDuration" || r.stage === "eventTimingInputDelay")).toHaveLength(32);
    expect(f.c.log.snapshot().dropped).toBe(96);
    expect(f.c.log.skippedEntries).toBe(36);
    f.runtime.stop();
  });
  for(const dev of [false,true]) test(`mixed entries keep record loss exact and never inspect skipped tail (${dev?"DEV":"ordinary"})`, () => {
    const f = collector(dev); f.runtime.update(f.c.context()); f.c.at = 100;
    const tail = Array.from({length:36},()=>new Proxy(event("click"),{get(){throw Error("uninspected tail");}}));
    f.observe!([...Array.from({length:40},()=>event("click")), ...Array.from({length:12},()=>event("constructor")), ...Array.from({length:12},()=>event("click",11,13,17)), ...tail]);
    expect(f.c.log.snapshot().records.filter(r=>r.stage==="eventTimingDuration"||r.stage==="eventTimingInputDelay")).toHaveLength(32);
    expect(f.c.log.snapshot().dropped).toBe(48);
    expect(f.c.log.skippedEntries).toBe(36);
    expect(f.observe).toBeDefined(); f.runtime.stop();
  });
  for (const dev of [false,true]) test(`Off cancels all resources without a new event (${dev ? "DEV" : "ordinary"}) and queued callbacks cannot revive`, () => {
    const f = collector(dev); f.runtime.update(f.c.context());
    const timer = f.s.timers.values().next().value!, frame = f.s.frames.values().next().value!, events = f.observe!;
    f.c.log.setEnabled(false);
    expect(f.s.timers.size).toBe(0); expect(f.s.frames.size).toBe(0); expect(f.listeners.size).toBe(0); expect(f.observe).toBeUndefined();
    const reads = f.clockReads; timer(); frame(20); events([event("click")]); expect(f.clockReads).toBe(reads);
    f.c.log.setEnabled(true); f.runtime.update(f.c.context()); const count = f.c.log.snapshot().records.length;
    timer(); frame(20); events([event("click")]); expect(f.c.log.snapshot().records.length).toBe(count);
    expect(f.s.timers.size).toBe(1); expect(f.s.frames.size).toBe(1); f.runtime.stop();
  });
  test("only visible focused foreground heartbeats; suspension gaps are excluded and resume re-primes", () => {
    const f = collector(); f.runtime.update(f.c.context()); f.c.at = 120; f.s.tick();
    expect(f.c.log.snapshot().records.filter(r => r.stage === "mainThreadDelayLowerBound").map(r => r.durationMs)).toEqual([10]);
    f.visible(false); expect(f.s.timers.size).toBe(0); expect(f.s.frames.size).toBe(0); expect(f.observe).toBeUndefined();
    f.c.at = 10000; f.visible(true); f.focus(false); expect(f.s.timers.size).toBe(0); f.focus(true); f.c.at = 10100; f.s.tick();
    f.c.at = 20000; f.s.tick();
    expect(f.c.log.snapshot().records.filter(r => r.stage === "mainThreadDelayLowerBound").map(r => r.durationMs)).toEqual([10,0]);
    expect(f.c.log.snapshot().records.some(r => r.stage === "heartbeatGapDiscarded" && r.safeCode === "suspendedGap")).toBe(true); f.runtime.stop();
  });
  test("Event Timing filters to closed categories, threshold16/quantum8 and bounded per-second records", () => {
    const f = collector(); f.runtime.update(f.c.context()); f.c.at = 100;
    const e = event("keydown"); Object.defineProperty(e,"target",{get() { throw Error("must not read target"); }});
    f.observe!([e,event("click",11,13,15),event("input",11,13,17),event("/private/secret"),event("click",9),event("click",11,1000)]);
    expect(f.c.log.snapshot().records.filter(r => r.stage === "eventTimingDuration").map(r => [r.durationMs,r.safeCode])).toEqual([[24,"keyboardInput"]]);
    f.observe!(Array.from({length:1000},() => event("click")));
    expect(f.c.log.snapshot().records.filter(r => r.stage === "eventTimingDuration").length).toBe(16);
    expect(f.c.log.snapshot().records.filter(r => r.stage === "eventTimingInputDelay").length).toBe(16); f.runtime.stop();
  });
  test("unsupported Event Timing and occlusion stay unavailable; refresh uses sixteen observed intervals", () => {
    const f = collector(false,false); f.runtime.update(f.c.context());
    expect(f.runtime.environment().eventTiming).toBe("unavailable"); expect(f.runtime.environment().occlusion).toBe("unavailable");
    for (let i=0;i<17;i++) { f.c.at = 20+i*16; f.s.paint(f.c.at); }
    expect(f.runtime.environment().refreshIntervalUs).toBe(16000); expect(f.s.frames.size).toBe(0); f.runtime.stop();
  });
  test("refresh estimates frame timestamps rather than callback execution delays", () => {
    const f = collector(); f.runtime.update(f.c.context());
    for (let i=0;i<17;i++) { const frameAt = 20+i*1000/120; f.c.at = frameAt+(i%2)*4; f.s.paint(frameAt); }
    expect(f.runtime.environment().refreshIntervalUs).toBe(8333);
    const record = f.c.log.timedSnapshot().find(entry => entry.record.stage === "refreshInterval")!;
    expect(record.record.durationMs).toBeCloseTo(1000/120); expect(record.recordedAtMs).toBe(f.c.at);
    f.runtime.stop();
    // Final capture submission may read the completed environment after Off.
    expect(f.runtime.environment().refreshIntervalUs).toBe(8333);
  });
  for (const completed of [false,true]) test(`foreground resume discards ${completed ? "completed" : "partial"} old-display samples and late frames`, () => {
    const f = collector(); f.runtime.update(f.c.context());
    for (let i=0;i<(completed ? 17 : 10);i++) { f.c.at = 20+i*1000/60; f.s.paint(f.c.at); }
    const oldFrame = f.s.frames.values().next().value;
    f.focus(false); expect(f.runtime.environment().refreshIntervalUs).toBeUndefined();
    f.c.at = 1000; f.focus(true);
    const count = f.c.log.snapshot().records.length, reads = f.clockReads;
    oldFrame?.(500); expect(f.clockReads).toBe(reads); expect(f.c.log.snapshot().records.length).toBe(count);
    expect(f.s.frames.size).toBe(1);
    for (let i=0;i<16;i++) { f.c.at = 1020+i*1000/144; f.s.paint(f.c.at); }
    expect(f.runtime.environment().refreshIntervalUs).toBeUndefined();
    f.c.at = 1020+16*1000/144; f.s.paint(f.c.at);
    expect(f.runtime.environment().refreshIntervalUs).toBe(6944); expect(f.s.frames.size).toBe(0); f.runtime.stop();
  });
  test("resize bursts invalidate the estimate, debounce one sample and preserve heartbeat deadlines", () => {
    const f = collector(); f.runtime.update(f.c.context());
    for (let i=0;i<17;i++) { f.c.at = 20+i*16; f.s.paint(f.c.at); }
    f.listeners.get("resize")!(); const oldResize = [...f.s.timers.values()].at(-1)!;
    for (let i=0;i<1000;i++) f.listeners.get("resize")!();
    expect(f.runtime.environment().refreshIntervalUs).toBeUndefined();
    expect(f.s.timers.size).toBe(2); expect(f.s.frames.size).toBe(0);
    const reads = f.clockReads; oldResize(); expect(f.clockReads).toBe(reads); expect(f.s.frames.size).toBe(0);
    f.c.at = 300; f.s.tick(100);
    expect(f.c.log.snapshot().records.find(r => r.stage === "mainThreadDelayLowerBound")?.durationMs).toBe(190);
    expect(f.s.timers.size).toBe(2); f.s.tick(250);
    expect(f.s.timers.size).toBe(1); expect(f.s.frames.size).toBe(1);
    for (let i=0;i<17;i++) { f.c.at = 600+i*1000/120; f.s.paint(f.c.at); }
    expect(f.runtime.environment().refreshIntervalUs).toBe(8333); expect(f.s.frames.size).toBe(0); f.runtime.stop();
  });
  test("visibility and Off cancel pending resize work; stale timers cannot revive a replacement capture", () => {
    const f = collector(); f.runtime.update(f.c.context()); f.listeners.get("resize")!();
    const hiddenTimer = [...f.s.timers.values()].at(-1)!;
    f.visible(false); expect(f.s.timers.size).toBe(0); hiddenTimer(); expect(f.s.frames.size).toBe(0);
    f.visible(true); f.listeners.get("resize")!(); const oldTimer = [...f.s.timers.values()].at(-1)!;
    f.c.log.setEnabled(false); expect(f.s.timers.size).toBe(0); expect(f.s.frames.size).toBe(0);
    f.c.log.setEnabled(true); f.runtime.update(f.c.context());
    const reads = f.clockReads; oldTimer(); hiddenTimer(); expect(f.clockReads).toBe(reads);
    expect(f.s.timers.size).toBe(1); expect(f.s.frames.size).toBe(1); f.runtime.stop();
  });
  test("invalid frame timestamps cannot create an estimate and a foreground epoch gets a fresh callback budget", () => {
    const f = collector(); f.runtime.update(f.c.context());
    for (let i=0;i<80;i++) f.s.paint([NaN,Infinity,-1][i%3]!);
    expect(f.runtime.environment().refreshIntervalUs).toBeUndefined(); expect(f.s.frames.size).toBe(0);
    f.visible(false); f.visible(true);
    for (let i=0;i<17;i++) { f.c.at = 20+i*1000/240; f.s.paint(f.c.at); }
    expect(f.runtime.environment().refreshIntervalUs).toBe(4167); expect(f.s.frames.size).toBe(0); f.runtime.stop();
  });
  test("late observer or scheduler failures retire diagnostic resources without escaping callbacks", () => {
    for (const source of ["observer", "timer", "frame", "focus"] as const) {
      const f = collector(); f.runtime.update(f.c.context());
      if (source === "observer") {
        const bad = event("click"); Object.defineProperty(bad, "name", { get() { throw Error("diagnostic"); } });
        expect(() => f.observe!([bad])).not.toThrow();
      } else if (source === "timer") {
        f.ports.timer = () => { throw Error("diagnostic"); };
        f.c.at += 100; expect(() => f.s.tick()).not.toThrow();
      } else if (source === "frame") {
        f.ports.frame = () => { throw Error("diagnostic"); };
        expect(() => f.s.paint(f.c.at)).not.toThrow();
      } else {
        f.ports.focused = () => { throw Error("diagnostic"); };
        expect(() => f.listeners.get("focus")?.()).not.toThrow();
      }
      expect(f.s.timers.size).toBe(0); expect(f.s.frames.size).toBe(0);
      expect(f.listeners.size).toBe(0); expect(f.observe).toBeUndefined();
    }
  });
  test("unusable refresh intervals stop after at most65 callbacks", () => {
    const f = collector(); f.runtime.update(f.c.context());
    for (let i=0;i<80;i++) { f.c.at += 200; f.s.paint(f.c.at); }
    expect(f.s.frames.size).toBe(0); expect(f.runtime.environment().refreshIntervalUs).toBeUndefined(); f.runtime.stop();
  });
});

function input(stamp: number) { const e = new Event("click"); Object.defineProperty(e,"timeStamp",{value:stamp}); return e; }
describe("registered action and genuine React observations", () => {
  test("two WebViews and a reload give independent first actions distinct safe attempt identities", () => {
    const ids: string[] = [];
    for (let i=0;i<3;i++) {
      const c = capture(); c.at = 100;
      const actions = new UiActionPerformance({context:c.context,sameRealm:()=>true,arm:context=>{ids.push(context.attemptId!);},commit:()=>undefined,expire(){}});
      actions.measure("tab",input(80),()=>42);
      expect(c.log.snapshot().records.every(r=>r.attemptId===ids[i])).toBe(true);
    }
    expect(new Set(ids).size).toBe(3);
    expect(ids.every(id=>safePluginPerformanceId(id))).toBe(true);
  });
  test("action incarnation is lazy, persists across On periods and random failure preserves work", () => {
    const c=capture(); let randomCalls=0;
    const ids:string[]=[];
    const actions=new UiActionPerformance({context:()=>c.log.enabled?c.context():undefined,sameRealm:()=>true,arm:context=>{ids.push(context.attemptId!);},commit:()=>undefined,expire(){},random(){randomCalls++;return new Uint8Array(16).fill(7);}});
    c.log.setEnabled(false); expect(actions.measure("tab",input(5),()=>42)).toBe(42);expect(randomCalls).toBe(0);
    c.log.setEnabled(true);actions.measure("tab",input(5),()=>42);
    c.log.setEnabled(false);c.log.setEnabled(true);actions.measure("tab",input(5),()=>42);
    expect(randomCalls).toBe(1);expect(ids[0]).not.toBe(ids[1]);expect(ids.map(id=>id.split(":")[1])).toEqual(["07".repeat(16),"07".repeat(16)]);
    const bad=new UiActionPerformance({context:c.context,sameRealm:()=>true,arm(){throw Error("must not arm");},commit:()=>undefined,expire(){},random(){throw Error("entropy unavailable");}});
    const error=Error("handler failure");expect(bad.measure("tab",input(5),()=>42)).toBe(42);expect(()=>bad.measure("tab",input(5),()=>{throw error;})).toThrow(error);
  });
  test("timestamp fallback rejects foreign clocks/epoch/zero/future and keeps handler results/errors", () => {
    const c = capture(); let local = true, arms = 0;
    const actions = new UiActionPerformance({ context:c.context, sameRealm:() => local, arm:() => { arms++; },commit:() => undefined,expire() {} });
    c.at = 100;
    expect(actions.measure("tab",input(80),() => { c.at=107; return "same"; })).toBe("same");
    for (const stamp of [0,200,1700000000000]) actions.measure("document",input(stamp),() => 1);
    local=false; actions.measure("open",input(80),() => 1);
    expect(c.log.snapshot().records.filter(r => r.stage === "inputHandlerDelay").map(r => r.durationMs)).toEqual([20]);
    const error = Error("never exported raw error"); expect(() => actions.measure("execute",input(80),() => { throw error; })).toThrow(error);
    expect(c.log.snapshot().records.find(r => r.stage === "actionHandler")?.durationMs).toBe(7); expect(arms).toBe(6);
    c.log.setEnabled(false); c.resetReads(); actions.measure("cancel",input(80),() => "result"); expect(c.reads).toBe(0);
    expect(JSON.stringify(c.log.snapshot())).not.toContain("raw error");
  });
  test("action budget is20/sec and resets on an enabled epoch; failing diagnostic ports cannot change work", () => {
    const c = capture(); let arms=0;
    const actions = new UiActionPerformance({ context:c.context,sameRealm:() => true,arm:() => { arms++; },commit:() => undefined,expire() {} });
    for (let i=0;i<40;i++) actions.measure("tool",input(5),() => 1);
    expect(arms).toBe(20); c.log.setEnabled(false); c.log.setEnabled(true); actions.measure("tool",input(5),() => 1); expect(arms).toBe(21);
    const bad = new UiActionPerformance({context:() => { throw Error("observer"); },sameRealm:() => true,arm() {},commit() { throw Error("observer"); },expire() {}});
    expect(bad.measure("execute",input(5),() => 42)).toBe(42); expect(bad.committed()).toBeUndefined();
  });
  test("React callback retains actual/base separately, fixed region/phase, genuine anchor and per-instance dedup", () => {
    const c = capture(); c.at=100; const observer = new ReactRenderObservation(), context=c.context();
    observer.observe(context,"EditorProjection","mount",4,9,80,95); observer.observe(context,"EditorProjection","mount",4,9,80,95);
    observer.observe(context,"Workbench","update",4,9,110,100); observer.observe(context,"Tools","update",4,9,80,200);
    expect(c.log.snapshot().records.map(r => [r.stage,r.safeCode,r.durationMs])).toEqual([["reactRenderActual","profilerEditorProjectionMount",4],["reactRenderBase","profilerEditorProjectionMount",9]]);
    expect(c.log.timedSnapshot().map(e => e.recordedAtMs)).toEqual([95,95]);
    observer.observe({...context,captureStartedAtMs:96},"Tools","update",1,2,90,99);
    expect(c.log.snapshot().records.length).toBe(2);
    c.log.setEnabled(false); c.log.setEnabled(true); c.resetReads(); observer.observe(context,"Tools","update",1,1,80,95); expect(c.reads).toBe(0);
  });
});

function projection(dev = false) { const c=capture(dev), s=scheduler(); const ports:ProjectionPorts={context:c.context,generation:() => c.log.captureGeneration,timer:s.timer,cancel:s.cancel}; return {c,s,ports}; }
describe("owner projections and actual child commits", () => {
  test("separate realm-local starts; duplicate/stale receive and StrictMode commits preserve exactly one actual commit", () => {
    const owner=projection(), child=projection(), sender=new EditorProjectionOwner(owner.ports), receiver=new EditorProjectionReceiver(child.ports);
    const entry={}, snapshot={}; const connection=sender.connection(entry), build=sender.begin(connection)!;
    owner.c.at=14; sender.built(build); owner.c.at=20; child.c.at=1000;
    let token:PerformanceEditorProjectionV1|undefined;
    sender.send(entry,snapshot,build,t => { token=t; receiver.receive(snapshot,t); owner.c.at=23; });
    receiver.receive(snapshot,token); receiver.receive(snapshot,{...token!,sequence:0});
    child.c.at=1025; const committed=receiver.committed(snapshot)!; sender.committed(entry,snapshot,committed);
    expect(receiver.committed(snapshot)).toBeUndefined(); expect(owner.s.timers.size).toBe(0); expect(child.s.timers.size).toBe(0);
    expect(owner.c.log.snapshot().records.map(r => [r.stage,r.durationMs])).toEqual([["editorProjectionBuild",4],["editorProjectionSend",3]]);
    expect(child.c.log.snapshot().records.map(r => [r.stage,r.durationMs])).toEqual([["editorProjectionReceived",0],["editorProjectionCommit",25]]);
    expect(owner.c.log.snapshot().records[0]?.attemptId).toBe(child.c.log.snapshot().records[0]?.attemptId);
  });
  for(const dev of [false,true]) test(`Off/close/timeout cancel pending resources (${dev?"DEV":"ordinary"}); queued expiry cannot touch replacement`, () => {
    const f=projection(dev), sender=new EditorProjectionOwner(f.ports), receiver=new EditorProjectionReceiver(f.ports), entry={}, snapshot={};
    const connection=sender.connection(entry), build=sender.begin(connection)!; let token:PerformanceEditorProjectionV1|undefined;
    sender.send(entry,snapshot,build,t => { token=t; receiver.receive(snapshot,t); });
    const queued=[...f.s.timers.values()]; f.c.log.setEnabled(false); expect(f.s.timers.size).toBe(0); f.c.log.setEnabled(true); f.c.resetReads();
    for(const run of queued) run(); expect(f.c.reads).toBe(0); expect(receiver.committed(snapshot)).toBeUndefined();
    sender.send(entry,snapshot,sender.begin(connection),() => {}); sender.cancel(entry); expect(f.s.timers.size).toBe(0);
    sender.send(entry,snapshot,sender.begin(connection),() => {}); f.s.tick(); expect(f.s.timers.size).toBe(0); expect(f.c.log.snapshot().records.some(r => r.stage === "editorProjectionExpired")).toBe(true);
  });
  test("throwing diagnostic generation/validation cannot escape commit or retain a pending timer", () => {
    const f=projection(), snapshot={}, token={captureGeneration:1,connection:1,sequence:1}; let fail=false;
    const receiver=new EditorProjectionReceiver({...f.ports,generation:()=>{if(fail)throw Error("diagnostic");return 1;}});
    receiver.receive(snapshot,token);fail=true;expect(receiver.committed(snapshot)).toBeUndefined();expect(f.s.timers.size).toBe(0);
    const sender=new EditorProjectionOwner(f.ports),entry={};sender.send(entry,snapshot,sender.begin(1),()=>{});
    const bad=new Proxy(token,{get(){throw Error("diagnostic getter");}});
    expect(()=>sender.committed(entry,snapshot,bad)).not.toThrow();expect(f.s.timers.size).toBe(0);
  });
  test("directory incarnation/snapshot/generation matching and eight-owner cap; diagnostic scheduling failure still delivers once", () => {
    const f=projection(), sender=new EditorProjectionOwner(f.ports); const entries=Array.from({length:9},() => ({}));
    for(const entry of entries) sender.send(entry,{},sender.begin(sender.connection(entry)),() => {});
    expect(f.s.timers.size).toBe(8); expect(f.c.log.snapshot().records.some(r => r.safeCode === "capacity")).toBe(true);
    const entry=entries[8]!, snapshot={}; let token:PerformanceEditorProjectionV1|undefined; sender.send(entry,snapshot,sender.begin(sender.connection(entry)),t => {token=t;});
    sender.committed(entry,{},token!); expect(f.s.timers.size).toBe(8); sender.committed(entry,snapshot,{...token!,captureGeneration:2}); expect(f.s.timers.size).toBe(8);
    sender.committed(entry,snapshot,token!); expect(f.s.timers.size).toBe(7);
    const broken=new EditorProjectionOwner({...f.ports,timer() {throw Error("timer");}}); let delivered=0;
    broken.send({},snapshot,broken.begin(1),() => {delivered++;}); expect(delivered).toBe(1);
    const receiver=new EditorProjectionReceiver(f.ports); receiver.receive(snapshot,{...token!,captureGeneration:2}); expect(receiver.committed(snapshot)).toBeUndefined();
  });
});
