import { describe, expect, test } from "bun:test";
import { PluginPerformanceLog, type PluginPerformanceContext } from "../src/api/pluginPerformance";
import { PluginRenderPerformance } from "../src/api/pluginRenderPerformance";
import { StorageBrowserFirstWindowPerformance } from "../src/performance/storageBrowserPerformance";
import { createStorageBrowserController, STORAGE_BROWSER_ROOT } from "../src/workbench/useStorageBrowser";
import { complete, entry, event, patch, segmented, status, statusEvent } from "./workspace-browser-fixtures";
import { scriptedPort, settle } from "./workspace-browser-port";

function fixture() {
  const log = new PluginPerformanceLog();
  log.setEnabled(true);
  let clock = 100, sequence = 0, foreground = true, invalidClock = false;
  const frames = new Map<number, FrameRequestCallback>();
  const timers = new Map<number, () => void>();
  const hidden = new Set<() => void>();
  const render = new PluginRenderPerformance({
    requestFrame(callback) { const id = ++sequence; frames.set(id, callback); return id; },
    cancelFrame(id) { frames.delete(id); },
    setTimer(callback) { const id = ++sequence; timers.set(id, callback); return id; },
    clearTimer(id) { timers.delete(id); },
    visible: () => foreground, flush() {},
  });
  const context = (): PluginPerformanceContext => ({
    log, operation: "storageBrowse", now: () => invalidClock ? NaN : clock,
    samplerLive: () => log.enabled, lifetimeSignal: log.lifetimeSignal,
  });
  const ports = {
    context, foreground: () => foreground,
    hidden(cancel: () => void) { hidden.add(cancel); return () => { hidden.delete(cancel); }; },
    random: () => new Uint8Array(16).fill(9), render,
  };
  const performance = new StorageBrowserFirstWindowPerformance(ports);
  const frame = () => {
    const first = frames.entries().next().value;
    if (!first) throw Error("No frame");
    const [id, callback] = first; frames.delete(id); callback(clock);
  };
  return {
    log, performance, ports, frames, timers, hidden, frame,
    at(value: number) { clock = value; },
    invalidClock() { invalidClock = true; },
    hide() { foreground = false; for (const cancel of [...hidden]) cancel(); },
    show() { foreground = true; },
    records: () => log.snapshot().records,
    stages: () => log.snapshot().records.map(record => record.stage),
  };
}

function inactive() {
  return status({ root: { kind: "notActivated" }, freshness: {
    state: { kind: "unobserved" }, calibrationMode: "explicitAndManualOnly", leaseAcquisition: "noCredential",
  } });
}
async function controller(f = fixture()) {
  const native = scriptedPort();
  // The explicit-activation cases start Capture after the inactive Root is
  // presented. Dedicated tests below retain the initial candidate's outcome.
  f.log.setEnabled(false);
  const browser = createStorageBrowserController({ port: native.port, rootId: "root-1", windowRows: 50, firstWindowPerformance: f.performance });
  browser.start(); await settle();
  native.emit(event("lease-1", 1, 1, complete([], inactive()))); await settle();
  f.log.setEnabled(true);
  return { f, native, browser };
}

describe("Storage Browser first-window diagnostics", () => {
  test("native mounted Open close/reopen keeps preserveActivation while each fresh Root yields one first window", async () => {
    const f = fixture(), native = scriptedPort();
    // Native proof (integrated 5854d0a5): ApplicationBrowser::command_inner,
    // application.rs:1172-1180, promotes only original Open/continued scopes to
    // ForegroundDirect. browser.rs:1415-1418 excludes those from NotActivated.
    // The frontend must retain preserveActivation; these are controlled native
    // replies to that path, not a claim of native protocol/acquisition sampling.
    for (let index = 1; index <= 2; index += 1) {
      const start = index * 100;
      f.at(start);
      const browser = createStorageBrowserController({ port: native.port, rootId: `root-${index}`, windowRows: 50, firstWindowPerformance: f.performance });
      browser.start(); await settle();
      expect(native.of("observe").at(-1)!.request.activation).toBe("preserveActivation");
      f.at(start + 20);
      native.emit(event(`lease-${index}`, 1, 1, complete([entry(`file-${index}`)])));
      await settle();
      const view = browser.getSnapshot().directories.get(STORAGE_BROWSER_ROOT)!.projection!.view!;
      f.at(start + 30); f.performance.committed(view, true);
      f.at(start + 40); f.frame(); f.at(start + 60); f.frame();
      expect(f.records().filter(record => record.stage === "firstFrameOpportunity")).toHaveLength(index);
      browser.dispose(); await settle();
    }
    expect(native.of("observe")).toHaveLength(2);
    expect(f.records().filter(record => record.stage === "statePublish")).toHaveLength(2);
    expect(f.records().filter(record => record.stage === "renderProbeExpired")).toHaveLength(0);
    expect(f.timers.size).toBe(0);
  });

  test("an initial notActivated reply cancels its candidate; an explicit Connect starts a distinct bounded attempt", async () => {
    const f = fixture(), native = scriptedPort();
    const browser = createStorageBrowserController({ port: native.port, rootId: "root-1", windowRows: 50, firstWindowPerformance: f.performance });
    browser.start(); await settle();
    const initialTimeout = f.timers.values().next().value!;
    expect(native.of("observe")[0].request.activation).toBe("preserveActivation");
    f.at(110); native.emit(event("lease-1", 1, 1, complete([], inactive()))); await settle();
    expect(f.records()).toMatchObject([{ stage: "renderProbeExpired", safeCode: "admissionRejected", outcome: "canceled", durationMs: 10 }]);
    expect(f.timers.size).toBe(0);
    f.at(200); browser.reconnect(); await settle();
    expect(native.of("observe").at(-1)!.request.activation).toBe("activateForBrowsing");
    initialTimeout(); // A queued timeout cannot shorten or renew the new attempt.
    expect(f.timers.size).toBe(1);
    f.at(230); native.emit(event("lease-1", 1, 2, patch(1, { upserts: [entry("a")], order: ["a"] }))); await settle();
    const view = browser.getSnapshot().directories.get(STORAGE_BROWSER_ROOT)!.projection!.view!;
    f.at(240); f.performance.committed(view, true); f.at(250); f.frame(); f.at(270); f.frame();
    expect(f.records().map(record => [record.stage, record.durationMs])).toEqual([
      ["renderProbeExpired", 10], ["statePublish", 30], ["renderCommit", 40], ["firstFrameOpportunity", 70],
    ]);
    expect(f.records()[0].attemptId).not.toBe(f.records()[1].attemptId);
    expect(f.timers.size).toBe(0); browser.dispose();
  });

  test("an accepted first activation measures one same-view commit and two frame opportunities", async () => {
    const { f, native, browser } = await controller();
    expect(f.stages()).toEqual([]);
    browser.refresh(STORAGE_BROWSER_ROOT); await settle();
    expect(native.of("observe")).toHaveLength(2);
    f.at(130);
    native.emit(event("lease-1", 1, 2, patch(1, { upserts: [entry("a")], order: ["a"] })));
    await settle();
    const view = browser.getSnapshot().directories.get(STORAGE_BROWSER_ROOT)!.projection!.view!;
    expect(f.stages()).toEqual(["statePublish"]);
    expect(f.performance.committed({}, true)).toBeUndefined();
    expect(f.performance.committed(view, false)).toBeUndefined();
    f.at(140);
    const strictCleanup = f.performance.committed(view, true); strictCleanup?.();
    const cleanup = f.performance.committed(view, true);
    f.at(150); f.frame();
    expect(f.stages()).toEqual(["statePublish", "renderCommit"]);
    f.at(170); f.frame(); cleanup?.();
    expect(f.records().map(record => record.durationMs)).toEqual([30, 40, 70]);
    expect(f.records().every(record => record.operation === "storageBrowse" && record.attemptId?.startsWith("browse:") && !record.jobId && !record.providerId)).toBe(true);
    expect(f.hidden.size).toBe(0); expect(f.timers.size).toBe(0); expect(f.frames.size).toBe(0);
    browser.refresh(STORAGE_BROWSER_ROOT); await settle();
    native.emit(event("lease-1", 1, 3, patch(2, { upserts: [entry("b")], order: ["a", "b"] })));
    await settle();
    expect(f.stages()).toEqual(["statePublish", "renderCommit", "firstFrameOpportunity"]);
    browser.dispose();
  });

  test("an already observed empty Root cannot turn an ordinary Refresh into a first activation", async () => {
    const f = fixture(), native = scriptedPort();
    const browser = createStorageBrowserController({ port: native.port, rootId: "root-1", windowRows: 50, firstWindowPerformance: f.performance });
    browser.start(); await settle();
    native.emit(event("lease-1", 1, 1, complete([]))); await settle();
    browser.refresh(STORAGE_BROWSER_ROOT); await settle();
    native.emit(event("lease-1", 1, 2, patch(1, { upserts: [entry("a")], order: ["a"] })));
    await settle();
    expect(native.of("observe")).toHaveLength(2);
    expect(browser.getSnapshot().directories.get(STORAGE_BROWSER_ROOT)!.projection!.view!.order).toEqual(["a"]);
    expect(native.of("acknowledge").at(-1)!.request.sequence).toBe(2);
    expect(f.records()).toMatchObject([{ stage: "renderProbeExpired", safeCode: "publicationRejected", outcome: "canceled" }]);
    expect(f.stages()).not.toContain("statePublish"); expect(f.timers.size).toBe(0);
    browser.dispose();
  });

  test("two accepted views coalesced before React migrate to the latest view and publish once", async () => {
    const { f, native, browser } = await controller();
    browser.refresh(STORAGE_BROWSER_ROOT); await settle();
    f.at(120);
    native.emit(event("lease-1", 1, 2, patch(1, { upserts: [entry("a")], order: ["a"] })));
    const first = browser.getSnapshot().directories.get(STORAGE_BROWSER_ROOT)!.projection!.view!;
    f.at(130);
    native.emit(event("lease-1", 1, 3, patch(2, { upserts: [entry("b")], order: ["a", "b"] })));
    const latest = browser.getSnapshot().directories.get(STORAGE_BROWSER_ROOT)!.projection!.view!;
    expect(latest).not.toBe(first);
    expect(f.performance.committed(first, true)).toBeUndefined();
    f.at(140); f.performance.committed(latest, true);
    f.at(150); f.frame(); f.at(170); f.frame();
    expect(f.records().map(record => [record.stage, record.durationMs])).toEqual([
      ["statePublish", 20], ["renderCommit", 40], ["firstFrameOpportunity", 70],
    ]);
    await settle(); browser.dispose();
  });

  test("a changed accepted view after commit cancels the old frame proof without renewing its timer", () => {
    const f = fixture(), token = f.performance.begin()!, first = {}, latest = {};
    f.performance.accepted(token, first); const cleanup = f.performance.committed(first, true);
    const oldFrame = f.frames.values().next().value!;
    f.performance.accepted(token, first); // Same-view status and StrictMode do not supersede it.
    expect(f.frames.size).toBe(1);
    f.performance.accepted(token, latest);
    expect(f.records().at(-1)).toMatchObject({ stage: "renderProbeExpired", safeCode: "replaced", outcome: "canceled" });
    expect(f.performance.committed(latest, true)).toBeUndefined();
    oldFrame(1); cleanup?.();
    expect(f.stages()).not.toContain("firstFrameOpportunity");
    expect(f.frames.size).toBe(0); expect(f.timers.size).toBe(0); expect(f.hidden.size).toBe(0);
  });

  test("prototype-backed diagnostic sinks keep explicit drop and skipped-entry forwarding", () => {
    const f = fixture();
    let captured: PluginPerformanceContext | undefined;
    const performance = new StorageBrowserFirstWindowPerformance({ ...f.ports, render: {
      arm(context, correlation, at) { captured = context; return f.ports.render.arm(context, correlation, at); },
      committed: (key, kind) => f.ports.render.committed(key, kind),
      expire: (key, code, outcome, kind) => f.ports.render.expire(key, code, outcome, kind),
    } });
    const token = performance.begin()!;
    captured!.log.dropRecords?.(2); captured!.log.skipEntries?.(3);
    expect(f.log.snapshot().dropped).toBe(2); expect(f.log.skippedEntries).toBe(3);
    performance.cancel(token);
  });

  test("empty status shells, staged chunks and rejected events cannot publish; a genuine End can", async () => {
    const { f, native, browser } = await controller();
    browser.refresh(STORAGE_BROWSER_ROOT); await settle();
    native.emit(event("lease-1", 1, 2, statusEvent({ epoch: 1, sequence: 1 }, inactive())));
    native.emit(event("lease-1", 1, 1, complete([entry("stale")])));
    await settle();
    expect(f.stages()).toEqual([]);
    const events = segmented("lease-1", 1, 3, "snapshot-1", [[entry("a")], [entry("b")]]);
    native.emit(...events.slice(0, -1)); await settle();
    expect(f.stages()).toEqual([]);
    native.emit(events.at(-1)!); await settle();
    expect(f.stages()).toEqual(["statePublish"]);
    native.emit(events.at(-1)!); await settle();
    expect(f.stages()).toEqual(["statePublish"]);
    browser.dispose();
    expect(f.stages()).toEqual(["statePublish", "renderProbeExpired"]);
    expect(f.timers.size).toBe(0);
  });

  test("a same-view status losing observed/active qualification cancels its unfinished frame proof", async () => {
    const { f, native, browser } = await controller();
    browser.refresh(STORAGE_BROWSER_ROOT); await settle();
    native.emit(event("lease-1", 1, 2, patch(1, { upserts: [entry("a")], order: ["a"] })));
    const view = browser.getSnapshot().directories.get(STORAGE_BROWSER_ROOT)!.projection!.view!;
    f.performance.committed(view, true);
    const queuedFrame = f.frames.values().next().value!;
    native.emit(event("lease-1", 1, 3, statusEvent({ epoch: 1, sequence: 2 }, status({ root: { kind: "activating" } }))));
    native.emit(event("lease-1", 1, 4, statusEvent({ epoch: 1, sequence: 2 })));
    queuedFrame(1);
    expect(f.records().at(-1)).toMatchObject({ stage: "renderProbeExpired", safeCode: "publicationRejected", outcome: "canceled" });
    expect(f.stages()).not.toContain("firstFrameOpportunity");
    expect(f.performance.committed(view, true)).toBeUndefined();
    await settle(); browser.dispose();
  });

  test("the observed status may qualify an already accepted data view, without timing an empty shell", async () => {
    const { f, native, browser } = await controller();
    browser.refresh(STORAGE_BROWSER_ROOT); await settle();
    const catchingUp = status({ freshness: { ...status().freshness, state: { kind: "catchingUp" } } });
    native.emit(event("lease-1", 1, 2, patch(1, { upserts: [entry("a")], order: ["a"] }, catchingUp)));
    await settle(); expect(f.stages()).toEqual([]);
    native.emit(event("lease-1", 1, 3, statusEvent({ epoch: 1, sequence: 2 })));
    await settle(); expect(f.stages()).toEqual(["statePublish"]);
    browser.dispose();
  });

  test("a refused activation cannot be revived by later rows or a retry", async () => {
    const { f, native, browser } = await controller();
    native.script("observe", call => native.sequenced(call.request.requestSequence, { kind: "refused", refusal: { kind: "expiredLease" } }));
    browser.refresh(STORAGE_BROWSER_ROOT); await settle();
    expect(f.records().at(-1)).toMatchObject({ stage: "renderProbeExpired", outcome: "failed", safeCode: "requestFailed" });
    native.emit(event("lease-1", 1, 2, complete([entry("late")]))); await settle();
    expect(f.stages()).not.toContain("statePublish");
    browser.dispose(); expect(f.hidden.size).toBe(0); expect(f.timers.size).toBe(0);
  });

  test("Off, aborted captures and hidden periods cancel probes and queued old frames", () => {
    const f = fixture();
    f.log.setEnabled(false); expect(f.performance.begin()).toBeUndefined();
    expect(f.timers.size).toBe(0); expect(f.hidden.size).toBe(0);
    f.log.setEnabled(true);
    const first = f.performance.begin()!, firstView = {};
    f.performance.accepted(first, firstView); f.performance.committed(firstView, true);
    const oldFrame = f.frames.values().next().value!;
    f.log.setCaptureScope(2);
    expect(f.timers.size).toBe(0); expect(f.frames.size).toBe(0); expect(f.hidden.size).toBe(0);
    const second = f.performance.begin()!, secondView = {};
    f.performance.accepted(second, secondView); f.performance.committed(secondView, true);
    oldFrame(1);
    expect(f.frames.size).toBe(1);
    f.hide(); f.show();
    expect(f.frames.size).toBe(0); expect(f.timers.size).toBe(0); expect(f.hidden.size).toBe(0);
    expect(f.stages()).not.toContain("firstFrameOpportunity");
    expect(f.records().at(-1)).toMatchObject({ stage: "renderProbeExpired", safeCode: "notVisible", outcome: "failed" });
    expect(f.performance.committed(secondView, true)).toBeUndefined();
  });

  test("timeouts, capacity and invalid clocks retain no payload and do not invent a frame", () => {
    const f = fixture();
    const tokens = Array.from({ length: 9 }, () => f.performance.begin()!);
    expect(f.timers.size).toBe(8); expect(f.hidden.size).toBe(8);
    expect(f.records().at(-1)).toMatchObject({ stage: "renderProbeExpired", safeCode: "capacity", outcome: "failed" });
    const timeout = f.timers.values().next().value!; timeout();
    expect(f.timers.size).toBe(7); expect(f.hidden.size).toBe(7);
    for (const token of tokens) f.performance.cancel(token);
    expect(f.timers.size).toBe(0); expect(f.hidden.size).toBe(0);
    f.invalidClock(); expect(f.performance.begin()).toBeUndefined();
    expect(f.stages()).not.toContain("firstFrameOpportunity");
  });

  test("diagnostic failures preserve the exact observe, delivered rows and acknowledgement", async () => {
    const native = scriptedPort();
    const browser = createStorageBrowserController({ port: native.port, rootId: "root-1", windowRows: 50, firstWindowPerformance: {
      begin() { return { key: "browse:test" }; }, accepted() { throw Error("observer unavailable"); }, cancel() { throw Error("cleanup unavailable"); },
    } });
    browser.start(); await settle();
    native.emit(event("lease-1", 1, 1, complete([], inactive()))); await settle();
    browser.refresh(STORAGE_BROWSER_ROOT); await settle();
    native.emit(event("lease-1", 1, 2, patch(1, { upserts: [entry("a")], order: ["a"] })));
    await settle();
    expect(native.of("observe")).toHaveLength(2);
    expect(browser.getSnapshot().directories.get(STORAGE_BROWSER_ROOT)!.projection!.view!.order).toEqual(["a"]);
    expect(native.of("acknowledge").at(-1)!.request.sequence).toBe(2);
    expect(() => browser.dispose()).not.toThrow();
  });

  test("an unavailable diagnostic scheduler leaves no listener or live correlation", () => {
    const f = fixture();
    const performance = new StorageBrowserFirstWindowPerformance({ ...f.ports, render: new PluginRenderPerformance({
      requestFrame() { throw Error("frame unavailable"); }, cancelFrame() {}, setTimer() { throw Error("timer unavailable"); }, clearTimer() {}, visible: () => true, flush() {},
    }) });
    expect(performance.begin()).toBeUndefined();
    expect(f.hidden.size).toBe(0);
  });
});
