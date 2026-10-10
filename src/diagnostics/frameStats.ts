/**
 * Animation-frame intervals summarized per second for the development line.
 * Keep the precision supplied by the browser; absolute thresholds are not
 * refresh-rate budgets. A callback interval is a scheduling opportunity,
 * not a compositor or pixel timestamp.
 */

import type { FrameSecond } from "../types";
import { refreshPolicyChanges } from "../refreshPolicy";
export type { FrameSecond } from "../types";

const SECOND_MS = 1_000;
/** At most this many callbacks are retained for a one-second window. */
export const MAX_FRAME_CALLBACKS_PER_SECOND = 1_024;
/** The reference uses at most ten seconds and 1,024 positive intervals. */
const REFERENCE_WINDOW_MS = 10_000;
const MIN_REFERENCE_INTERVALS = 20;
const MAX_REFERENCE_INTERVALS = 1_024;

/** Summarize one second's callback intervals. */
export function summarizeFrameSecond(
  intervals: readonly number[], callbacks: number, referenceMs: number | null = null,
): FrameSecond {
  const sorted = [...intervals].sort((left, right) => left - right);
  const p95 = sorted.length === 0 ? null : sorted[Math.ceil(sorted.length * 0.95) - 1];
  const max = sorted.length === 0 ? null : sorted[sorted.length - 1];
  return Object.freeze({
    callbacks,
    p95Ms: p95,
    maxMs: max,
    referenceMs,
    overReference: referenceMs === null ? null : intervals.filter((interval) => interval > referenceMs * 1.5).length,
    over16Ms: intervals.filter((interval) => interval > 16.7).length,
    over33Ms: intervals.filter((interval) => interval > 33).length,
    over50Ms: intervals.filter((interval) => interval > 50).length,
  });
}

/**
 * Publish the latest one-second window once per second, including the interval
 * ending at the publishing callback. A long stall is visible on its first
 * resumed callback. At most 1,024 callbacks are retained; a window containing
 * any dropped callback is reported as unavailable rather than as a sample.
 */
export class FrameSecondAggregator {
  #publishedAt: number | null = null;
  #previous: number | null = null;
  #frames: { timestamp: number; interval: number | null }[] = [];
  #referenceIntervals: { timestamp: number; interval: number }[] = [];
  #overflowUntil = 0;

  frame(timestamp: number): FrameSecond | null {
    if (!Number.isFinite(timestamp)) return null;
    if (this.#publishedAt === null || this.#previous === null || timestamp < this.#previous) {
      this.reset();
      this.#publishedAt = timestamp;
      this.#previous = timestamp;
      this.#frames = [{ timestamp, interval: null }];
      return null;
    }
    const interval = timestamp - this.#previous;
    this.#previous = timestamp;
    if (interval > 0) {
      if (this.#referenceIntervals.length === MAX_REFERENCE_INTERVALS) this.#referenceIntervals.shift();
      this.#referenceIntervals.push({ timestamp, interval });
    }
    this.#frames = this.#frames.filter((frame) => frame.timestamp > timestamp - SECOND_MS);
    if (this.#frames.length === MAX_FRAME_CALLBACKS_PER_SECOND) {
      const dropped = this.#frames.shift()!;
      this.#overflowUntil = dropped.timestamp + SECOND_MS;
    }
    this.#frames.push({ timestamp, interval });
    if (timestamp - this.#publishedAt < SECOND_MS) return null;
    this.#publishedAt = timestamp;
    if (timestamp < this.#overflowUntil) return Object.freeze({
      sampleLimitExceeded: true, callbacks: 0, p95Ms: null, maxMs: null,
      referenceMs: null, overReference: null,
      over16Ms: 0, over33Ms: 0, over50Ms: 0,
    });
    // A recent median resists both short-interval jitter and isolated stalls,
    // without claiming to know the display's target.
    // The interval must start inside the window, so a long pause cannot
    // become the only "normal" interval after the history expires.
    this.#referenceIntervals = this.#referenceIntervals.filter((frame) =>
      frame.timestamp - frame.interval >= timestamp - REFERENCE_WINDOW_MS);
    const recent = this.#referenceIntervals.map((frame) => frame.interval).sort((left, right) => left - right);
    const referenceMs = recent.length < MIN_REFERENCE_INTERVALS ? null
      : (recent[Math.floor((recent.length - 1) / 2)] + recent[Math.floor(recent.length / 2)]) / 2;
    return summarizeFrameSecond(this.#frames.flatMap((frame) => frame.interval === null ? [] : [frame.interval]),
      this.#frames.length, referenceMs);
  }

  /** Forget the current window, as when the document stops being visible. */
  reset(): void {
    this.#publishedAt = null;
    this.#previous = null;
    this.#frames = [];
    this.#referenceIntervals = [];
    this.#overflowUntil = 0;
  }

  /** Relearn the reference while continuing to observe the current second. */
  resetReference(): void {
    this.#referenceIntervals = [];
  }
}

export interface FrameMonitorPorts {
  requestFrame(callback: FrameRequestCallback): number;
  cancelFrame(handle: number): void;
  visible(): boolean;
  /** Visibility, focus and resize changes invalidate the observed cadence. */
  watchEnvironment(listener: () => void): () => void;
}

/**
 * Runs an animation-frame loop only while someone watches and the document
 * is visible, and publishes each completed second. Hiding the document, or
 * the last watcher leaving, stops the loop and forgets the open second.
 */
export class FrameMonitor {
  readonly #ports: FrameMonitorPorts;
  readonly #aggregator = new FrameSecondAggregator();
  readonly #listeners = new Set<() => void>();
  #handle: number | undefined;
  #stopWatchingEnvironment: (() => void) | undefined;
  #latest: FrameSecond | null = null;

  constructor(ports: FrameMonitorPorts) {
    this.#ports = ports;
  }

  /** The last completed second, while the loop runs. */
  readonly getSnapshot = (): FrameSecond | null => this.#latest;

  readonly subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener);
    if (this.#listeners.size === 1) {
      try {
        this.#stopWatchingEnvironment = this.#ports.watchEnvironment(() => this.#environmentChanged());
      } catch {
        this.#stopWatchingEnvironment = undefined;
      }
      this.#followVisibility();
    }
    return () => {
      if (!this.#listeners.delete(listener) || this.#listeners.size > 0) return;
      this.#stopWatchingEnvironment?.();
      this.#stopWatchingEnvironment = undefined;
      this.#stop();
    };
  };

  /** Whether an animation frame is requested. */
  get running(): boolean {
    return this.#handle !== undefined;
  }

  #visible(): boolean {
    try { return this.#ports.visible(); } catch { return false; }
  }

  #followVisibility(): void {
    if (this.#listeners.size > 0 && this.#visible()) this.#start();
    else this.#stop();
  }

  #environmentChanged(): void {
    if (this.#listeners.size === 0 || !this.#visible()) {
      this.#stop();
      return;
    }
    // Live window resizing must remain measurable. Only the reference is
    // invalidated; repeated events do not republish an already empty one.
    this.#aggregator.resetReference();
    if (this.#latest !== null && (this.#latest.referenceMs !== null || this.#latest.overReference !== null)) {
      this.#publish(Object.freeze({ ...this.#latest, referenceMs: null, overReference: null }));
    }
    this.#start();
  }

  #start(): void {
    if (this.#handle !== undefined) return;
    this.#request();
  }

  #request(): void {
    try {
      this.#handle = this.#ports.requestFrame(this.#tick);
    } catch {
      this.#handle = undefined;
    }
  }

  readonly #tick: FrameRequestCallback = (timestamp) => {
    this.#handle = undefined;
    if (this.#listeners.size === 0 || !this.#visible()) {
      this.#stop();
      return;
    }
    const closed = this.#aggregator.frame(timestamp);
    if (closed) this.#publish(closed);
    this.#request();
  };

  #stop(): void {
    if (this.#handle !== undefined) {
      try { this.#ports.cancelFrame(this.#handle); } catch { /* diagnostics only */ }
      this.#handle = undefined;
    }
    this.#aggregator.reset();
    if (this.#latest !== null) this.#publish(null);
  }

  #publish(second: FrameSecond | null): void {
    this.#latest = second;
    for (const listener of [...this.#listeners]) {
      try { listener(); } catch { /* diagnostics only */ }
    }
  }
}

/** This realm's monitor of its own document's animation frames. */
export const frameMonitor = /* @__PURE__ */ new FrameMonitor({
  requestFrame: (callback) => window.requestAnimationFrame(callback),
  cancelFrame: (handle) => window.cancelAnimationFrame(handle),
  visible: () => document.visibilityState === "visible",
  watchEnvironment: (listener) => {
    const stopPolicy = refreshPolicyChanges.subscribe(listener);
    document.addEventListener("visibilitychange", listener);
    window.addEventListener("focus", listener);
    window.addEventListener("resize", listener);
    return () => {
      stopPolicy();
      document.removeEventListener("visibilitychange", listener);
      window.removeEventListener("focus", listener);
      window.removeEventListener("resize", listener);
    };
  },
});
