/**
 * Animation-frame intervals summarized per second for the development line.
 * WebKit's clock reads whole milliseconds here, so a 60 Hz frame reads 16 or
 * 17 ms: the `> 16.7 ms` count includes that jitter, while `> 33 ms` means at
 * least one frame was missed. A callback interval is a scheduling
 * opportunity, not a compositor or pixel timestamp.
 */

import type { FrameSecond } from "../types";
export type { FrameSecond } from "../types";

const SECOND_MS = 1_000;
/** At most this many callbacks are retained for a one-second window. */
export const MAX_FRAME_CALLBACKS_PER_SECOND = 1_024;

/** Summarize one second's callback intervals. */
export function summarizeFrameSecond(intervals: readonly number[], callbacks: number): FrameSecond {
  const sorted = [...intervals].sort((left, right) => left - right);
  const p95 = sorted.length === 0 ? null : sorted[Math.ceil(sorted.length * 0.95) - 1];
  const max = sorted.length === 0 ? null : sorted[sorted.length - 1];
  return Object.freeze({
    callbacks,
    p95Ms: p95 === null ? null : Math.round(p95),
    maxMs: max === null ? null : Math.round(max),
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
      over16Ms: 0, over33Ms: 0, over50Ms: 0,
    });
    return summarizeFrameSecond(this.#frames.flatMap((frame) => frame.interval === null ? [] : [frame.interval]),
      this.#frames.length);
  }

  /** Forget the current window, as when the document stops being visible. */
  reset(): void {
    this.#publishedAt = null;
    this.#previous = null;
    this.#frames = [];
    this.#overflowUntil = 0;
  }
}

export interface FrameMonitorPorts {
  requestFrame(callback: FrameRequestCallback): number;
  cancelFrame(handle: number): void;
  visible(): boolean;
  /** Calls `listener` when the document's visibility changes; returns its removal. */
  watchVisibility(listener: () => void): () => void;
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
  #stopWatchingVisibility: (() => void) | undefined;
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
        this.#stopWatchingVisibility = this.#ports.watchVisibility(() => this.#followVisibility());
      } catch {
        this.#stopWatchingVisibility = undefined;
      }
      this.#followVisibility();
    }
    return () => {
      if (!this.#listeners.delete(listener) || this.#listeners.size > 0) return;
      this.#stopWatchingVisibility?.();
      this.#stopWatchingVisibility = undefined;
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
  watchVisibility: (listener) => {
    document.addEventListener("visibilitychange", listener);
    return () => document.removeEventListener("visibilitychange", listener);
  },
});
