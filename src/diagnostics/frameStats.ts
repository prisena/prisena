/**
 * Animation-frame intervals summarized per second for the development line.
 * WebKit's clock reads whole milliseconds here, so a 60 Hz frame reads 16 or
 * 17 ms: the `> 16.7 ms` count includes that jitter, while `> 33 ms` means at
 * least one frame was missed. A callback interval is a scheduling
 * opportunity, not a compositor or pixel timestamp.
 */

/** One completed second of animation-frame callbacks. */
export interface FrameSecond {
  /** Callbacks in the second. */
  readonly callbacks: number;
  /** Nearest-rank 95th percentile of the second's intervals, whole ms; null without one. */
  readonly p95Ms: number | null;
  /** The longest interval, whole ms; null without one. */
  readonly maxMs: number | null;
  readonly over16Ms: number;
  readonly over33Ms: number;
  readonly over50Ms: number;
}

const SECOND_MS = 1_000;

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
 * Callback timestamps grouped into consecutive one-second windows, the first
 * starting at the first callback. An interval belongs to the window of the
 * callback that ends it; a window closes at the first callback past it.
 */
export class FrameSecondAggregator {
  #windowStart: number | null = null;
  #previous: number | null = null;
  #intervals: number[] = [];
  #callbacks = 0;

  /** One callback's timestamp; the window it closed, if any. */
  frame(timestamp: number): FrameSecond | null {
    if (!Number.isFinite(timestamp)) return null;
    if (this.#windowStart === null || this.#previous === null || timestamp < this.#previous) {
      this.reset();
      this.#windowStart = timestamp;
      this.#previous = timestamp;
      this.#callbacks = 1;
      return null;
    }
    const interval = timestamp - this.#previous;
    this.#previous = timestamp;
    if (timestamp - this.#windowStart < SECOND_MS) {
      this.#intervals.push(interval);
      this.#callbacks += 1;
      return null;
    }
    const closed = summarizeFrameSecond(this.#intervals, this.#callbacks);
    this.#windowStart = timestamp;
    this.#intervals = [interval];
    this.#callbacks = 1;
    return closed;
  }

  /** Forget the open window, as when the document stops being visible. */
  reset(): void {
    this.#windowStart = null;
    this.#previous = null;
    this.#intervals = [];
    this.#callbacks = 0;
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
