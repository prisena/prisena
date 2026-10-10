import type { PerformanceWebviewEnvironmentV1, PluginPerformanceCode, PluginPerformanceStage } from "../generated/wire/types";
import { recordPluginPerformanceDuration, subscribePluginPerformanceInvalidation, type PluginPerformanceContext } from "../api/pluginPerformance";
import { REACT_PROFILING } from "./build";
import { refreshPolicyChanges } from "../refreshPolicy";

export interface WebviewPerformancePorts {
  available(): boolean;
  now(): number;
  visible(): boolean;
  focused(): boolean;
  timer(callback: () => void, delay: number): number;
  cancelTimer(handle: number): void;
  frame(callback: FrameRequestCallback): number;
  cancelFrame(handle: number): void;
  observeEvents(receive: (entries: readonly PerformanceEntry[]) => void): (() => void) | undefined;
  listen(name: "resize" | "focus" | "blur" | "visibilitychange" | "pagehide" | "pageshow", callback: () => void): () => void;
}

/** One bounded collector per document. Off has no observers, listeners, frames or timers. */
export class WebviewPerformance {
  #context: PluginPerformanceContext | undefined;
  #unlisten: Array<() => void> = [];
  #observer: (() => void) | undefined;
  #timer: number | undefined;
  #frame: number | undefined;
  #refreshTimer: number | undefined;
  #refreshEpoch = 0;
  #unsubscribe: (() => void) | undefined;
  #expected = 0;
  #foregroundEpoch = 0;
  #captureStartedAt = 0;
  #refreshFrames = 0;
  #refreshPrevious: number | undefined;
  #refreshIntervals: number[] = [];
  #eventBudget = { at: 0, count: 0 };
  #windowBudget = { at: 0, count: 0 };
  #environment: PerformanceWebviewEnvironmentV1 = { build: REACT_PROFILING ? "profiling" : "normal", eventTiming: "unavailable", occlusion: "unavailable" };

  constructor(private readonly ports: WebviewPerformancePorts) {}
  environment = (): PerformanceWebviewEnvironmentV1 => this.#environment;
  update(context: PluginPerformanceContext | undefined): void {
    if (context?.lifetimeSignal === this.#context?.lifetimeSignal && this.#context) return;
    this.stop();
    if (!context || context.samplerLive?.() === false || context.lifetimeSignal?.aborted || !this.ports.available()) return;
    this.#context = context;
    this.#eventBudget = { at: 0, count: 0 };
    this.#windowBudget = { at: 0, count: 0 };
    this.#environment = { build: REACT_PROFILING ? "profiling" : "normal", eventTiming: "unavailable", occlusion: "unavailable" };
    this.#unsubscribe = subscribePluginPerformanceInvalidation(context, () => this.stop());
    this.#unlisten.push(refreshPolicyChanges.subscribe(() => this.guard(() => {
      if (this.live()) this.resized();
    })));
    for (const name of ["resize", "focus", "blur", "visibilitychange", "pagehide", "pageshow"] as const) {
      this.#unlisten.push(this.ports.listen(name, () => this.guard(() => this.changed(name))));
    }
    const at = this.now();
    if (at === undefined) { this.stop(); return; }
    this.#captureStartedAt = at;
    this.record("windowOcclusionSupport", 0, "unavailable", at);
    this.record("reactRenderSupport", 0, REACT_PROFILING ? "profilingBuild" : "normalBuild", at);
    this.record("refreshIntervalSupport", 0, "unavailable", at);
    this.resume();
  }
  stop(): void {
    this.#context = undefined;
    this.pause(false);
    this.#unsubscribe?.(); this.#unsubscribe = undefined;
    for (const unlisten of this.#unlisten) { try { unlisten(); } catch { /* diagnostic only */ } }
    this.#unlisten = [];
  }
  private live(): boolean { return this.#context !== undefined && this.#context.samplerLive?.() !== false && !this.#context.lifetimeSignal?.aborted; }
  private foreground(): boolean { return this.live() && this.ports.visible() && this.ports.focused(); }
  private now(): number | undefined {
    if (!this.live()) return undefined;
    try { const at = this.ports.now(); return Number.isFinite(at) && at >= 0 ? at : undefined; } catch { return undefined; }
  }
  private record(stage: PluginPerformanceStage, duration: number, code: PluginPerformanceCode | undefined, at: number, calls?: number): void {
    if (!this.live()) return;
    recordPluginPerformanceDuration(this.#context, stage, duration, { outcome: "observed", ...(code ? { safeCode: code } : {}), ...(calls === undefined ? {} : { calls }) }, at);
  }
  private pause(invalidateEstimate = true): void {
    this.#foregroundEpoch += 1;
    if (this.#timer !== undefined) { try { this.ports.cancelTimer(this.#timer); } catch { /* diagnostic only */ } }
    try { this.#observer?.(); } catch { /* diagnostic only */ }
    this.#timer = undefined; this.#observer = undefined;
    this.clearRefresh(invalidateEstimate);
  }
  private clearRefresh(invalidateEstimate = true): void {
    this.#refreshEpoch += 1;
    if (this.#frame !== undefined) { try { this.ports.cancelFrame(this.#frame); } catch { /* diagnostic only */ } }
    if (this.#refreshTimer !== undefined) { try { this.ports.cancelTimer(this.#refreshTimer); } catch { /* diagnostic only */ } }
    this.#frame = this.#refreshTimer = undefined;
    this.#refreshFrames = 0;
    this.#refreshPrevious = undefined;
    this.#refreshIntervals = [];
    if (invalidateEstimate) {
      const environment = { ...this.#environment };
      delete environment.refreshIntervalUs;
      this.#environment = environment;
    }
  }
  private beginRefresh(): void {
    if (!this.foreground()) return;
    this.scheduleRefresh();
  }
  private resized(): void {
    // Resize may move the document to another display. Never export an old
    // interval while waiting for a stable window, or mix the two samples.
    this.clearRefresh();
    if (!this.foreground()) return;
    const context = this.#context, epoch = this.#refreshEpoch;
    this.#refreshTimer = this.ports.timer(() => {
      if (this.#context !== context || this.#refreshEpoch !== epoch) return;
      this.#refreshTimer = undefined;
      this.guard(() => this.beginRefresh());
    }, 250);
  }
  private resume(): void {
    this.pause();
    if (!this.foreground()) return;
    const at = this.now(); if (at === undefined) return;
    const context = this.#context, epoch = this.#foregroundEpoch;
    const current = () => this.#context === context && this.#foregroundEpoch === epoch;
    try {
      this.#observer = this.ports.observeEvents(entries => { if (current()) this.guard(() => this.events(entries)); });
    } catch { this.#observer = undefined; }
    this.#environment = { ...this.#environment, eventTiming: this.#observer ? "available" : "unavailable" };
    this.record("eventTimingSupport", 0, this.#observer ? "available" : "unavailable", at);
    this.#expected = at + 100;
    this.scheduleHeartbeat();
    this.beginRefresh();
  }
  private changed(name: "resize" | "focus" | "blur" | "visibilitychange" | "pagehide" | "pageshow"): void {
    if (!this.live()) return;
    // Cancel first, even before clocks or instant records; no gap survives a resume.
    if (name === "resize") this.resized(); else this.pause();
    const at = this.now(); if (at === undefined) return;
    if (this.take(this.#windowBudget, at, 8)) {
      this.record(name === "resize" ? "windowResize" : name === "focus" || name === "blur" ? "windowFocus" : "windowVisibility", 0,
        name === "resize" ? "windowChanged" : name === "focus" ? "focused" : name === "blur" ? "unfocused" : this.ports.visible() && name !== "pagehide" ? "visible" : "hidden", at);
    }
    if (name !== "resize" && name !== "pagehide") this.resume();
  }
  private heartbeat(): void {
    this.#timer = undefined;
    if (!this.foreground()) { this.pause(); return; }
    const at = this.now(); if (at === undefined) { this.pause(); return; }
    const delay = at - this.#expected;
    if (delay >= 0 && delay < 1000) this.record("mainThreadDelayLowerBound", delay, undefined, at);
    else this.record("heartbeatGapDiscarded", 0, "suspendedGap", at);
    this.#expected = at + 100;
    this.scheduleHeartbeat();
  }
  private guard(work: () => void): void {
    try { work(); } catch { this.stop(); }
  }
  private scheduleHeartbeat(): void {
    const context = this.#context, epoch = this.#foregroundEpoch;
    this.guard(() => {
      this.#timer = this.ports.timer(() => {
        if (this.#context === context && this.#foregroundEpoch === epoch) this.guard(() => this.heartbeat());
      }, 100);
    });
  }
  private scheduleRefresh(): void {
    const context = this.#context, epoch = this.#refreshEpoch;
    this.guard(() => {
      this.#frame = this.ports.frame(at => {
        if (this.#context === context && this.#refreshEpoch === epoch) this.guard(() => this.refresh(at));
      });
    });
  }
  private refresh(frameAt: number): void {
    this.#frame = undefined;
    if (!this.foreground()) return;
    this.#refreshFrames += 1;
    if (this.#refreshFrames > 64) return;
    if (!Number.isFinite(frameAt) || frameAt < 0) {
      this.#refreshPrevious = undefined;
      this.#refreshIntervals = [];
    } else {
      if (this.#refreshPrevious !== undefined) {
        const interval = frameAt - this.#refreshPrevious;
        if (interval >= 1 && interval <= 100) this.#refreshIntervals.push(interval);
        else this.#refreshIntervals = [];
      }
      this.#refreshPrevious = frameAt;
    }
    if (this.#refreshIntervals.length >= 16) {
      const at = this.now(); if (at === undefined) return;
      const sorted = [...this.#refreshIntervals].sort((a,b) => a-b);
      const interval = (sorted[7]! + sorted[8]!) / 2;
      this.#environment = { ...this.#environment, refreshIntervalUs: Math.round(interval * 1000) };
      this.record("refreshIntervalSupport", 0, "available", at);
      this.record("refreshInterval", interval, undefined, at, 16);
    } else this.scheduleRefresh();
  }
  private take(bucket: {at: number; count: number}, at: number, limit: number): boolean {
    if (at < bucket.at || at - bucket.at >= 1000) { bucket.at = at; bucket.count = 0; }
    if (bucket.count >= limit) return false;
    bucket.count += 1; return true;
  }
  private events(entries: readonly PerformanceEntry[]): void {
    if (!this.foreground()) return;
    const at = this.now(); if (at === undefined) return;
    const codes: Readonly<Record<string, PluginPerformanceCode>> = { click: "pointerInput", pointerdown: "pointerInput", pointerup: "pointerInput", mousedown: "pointerInput", mouseup: "pointerInput", keydown: "keyboardInput", keyup: "keyboardInput", input: "otherInput", beforeinput: "otherInput" };
    const skipped = Math.max(0, entries.length - 64);
    let dropped = 0;
    for (let i=0; i<Math.min(entries.length,64); i+=1) {
      const entry = entries[i]!;
      const code = Object.hasOwn(codes,entry.name) ? codes[entry.name] : undefined;
      if (!code || entry.entryType !== "event" || !("processingStart" in entry) || typeof entry.processingStart !== "number") continue;
      const start = entry.startTime, process = entry.processingStart, duration = entry.duration;
      if (!Number.isFinite(start) || !Number.isFinite(process) || !Number.isFinite(duration) || start < this.#captureStartedAt || process < start || process > at || duration < 16 || duration > 3600000 || duration % 8 !== 0 || process - start > duration + 8) continue;
      if (!this.take(this.#eventBudget, at, 16)) { dropped += 2; continue; }
      // Event Timing is quantized total latency, anchored at observer receipt as a summary.
      this.record("eventTimingDuration", duration, code, at);
      this.record("eventTimingInputDelay", process - start, code, process);
    }
    this.#context?.log.dropRecords?.(dropped);
    this.#context?.log.skipEntries?.(skipped);
  }
}

export const webviewPerformance = new WebviewPerformance({
  available: () => typeof window !== "undefined" && typeof document !== "undefined",
  now: () => performance.now(), visible: () => document.visibilityState === "visible", focused: () => document.hasFocus(),
  timer: (callback,delay) => window.setTimeout(callback,delay), cancelTimer: handle => window.clearTimeout(handle),
  frame: callback => window.requestAnimationFrame(callback), cancelFrame: handle => window.cancelAnimationFrame(handle),
  observeEvents(receive) {
    if (typeof PerformanceObserver === "undefined" || !PerformanceObserver.supportedEntryTypes?.includes("event")) return undefined;
    const observer = new PerformanceObserver(list => receive(list.getEntries()));
    observer.observe({ type: "event", durationThreshold: 16 } as PerformanceObserverInit & { durationThreshold: number });
    return () => observer.disconnect();
  },
  listen(name,callback) {
    const target = name === "visibilitychange" ? document : window;
    target.addEventListener(name,callback); return () => target.removeEventListener(name,callback);
  },
});
