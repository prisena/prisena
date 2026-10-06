import {
  pluginPerformanceNow,
  recordPluginPerformanceDuration,
  subscribePluginPerformanceInvalidation,
  type PluginPerformanceContext,
} from "../../api/pluginPerformance";

export type ScrollGridKind = "runResult" | "preview" | "document";

export const SCROLL_GESTURE_QUIET_MS = 150;
export const SCROLL_GESTURE_MAX_MS = 5_000;
export const MAX_CONCURRENT_SCROLL_GESTURES = 4;
/** Well above a five-second, 240 Hz gesture, including its last callback. */
export const MAX_SCROLL_FRAME_CALLBACKS = 4_096;
const MAX_VIEWPORT_UPDATES = 1_000_000;

export interface ScrollGesturePorts {
  supportsFrame(): boolean;
  visible(): boolean;
  requestFrame(callback: FrameRequestCallback): number;
  cancelFrame(handle: number): void;
  setTimer(callback: () => void, delayMs: number): number;
  clearTimer(handle: number): void;
}

type FrameFailure = "frameUnavailable" | "notVisible" | "invalidClock" | "noFrames" | "frameLimit";

interface Gesture {
  readonly key: object;
  readonly context: PluginPerformanceContext;
  readonly kind: ScrollGridKind;
  readonly jobId?: string;
  readonly startedAt: number;
  active: boolean;
  calls: number;
  quietTimer?: number;
  deadlineTimer?: number;
  frameHandle?: number;
  frameCount: number;
  lastEventAt: number;
  lastFrameAt: number;
  maxGapMs: number;
  frameFailure?: FrameFailure;
  schedulingFrame: boolean;
  unsubscribeLifetime?: () => void;
}

/**
 * One data-free aggregate per processed scroll gesture. The instance key only
 * owns cleanup; it is never recorded. A realm shares the bounded singleton.
 */
export class ScrollGesturePerformance {
  readonly #ports: ScrollGesturePorts;
  readonly #active = new Map<object, Gesture>();

  constructor(ports: ScrollGesturePorts) {
    this.#ports = ports;
  }

  /** Call only when the table processes an event into a viewport update. */
  processedScroll(
    instanceKey: object,
    context: PluginPerformanceContext | undefined,
    kind: ScrollGridKind,
    jobId?: string,
  ): void {
    if (!context || context.samplerLive?.() === false || context.lifetimeSignal?.aborted) {
      const previous = this.#active.get(instanceKey);
      if (previous) this.#release(previous);
      return;
    }
    try {
      const previous = this.#active.get(instanceKey);
      if (previous && (previous.kind !== kind || previous.jobId !== jobId
        || previous.context.attemptId !== context.attemptId
        || previous.context.operation !== context.operation
        || previous.context.providerId !== context.providerId
        || previous.context.epochReference !== context.epochReference
        || previous.context.log !== context.log
        || previous.context.lifetimeSignal !== context.lifetimeSignal)) {
        this.#finish(previous, true);
      }
      let gesture = this.#active.get(instanceKey);
      // The fifth grid does not probe the clock or start a timer/frame sampler.
      if (!gesture && this.#active.size >= MAX_CONCURRENT_SCROLL_GESTURES) return;
      const at = this.#now(context);
      if (at === undefined) {
        if (gesture) this.#finish(gesture, false, true);
        else this.#failedClock(context, kind, jobId);
        return;
      }
      if (gesture && at < Math.max(gesture.lastEventAt, gesture.lastFrameAt)) {
        this.#finish(gesture, false, true);
        return;
      }
      if (gesture && at - gesture.startedAt >= SCROLL_GESTURE_MAX_MS) {
        this.#finish(gesture);
        gesture = undefined;
      }
      const existing = gesture !== undefined;
      if (!gesture) {
        gesture = {
          key: instanceKey, context, kind, jobId, startedAt: at, active: true,
          calls: 1, frameCount: 0, lastFrameAt: at, maxGapMs: 0,
          lastEventAt: at, schedulingFrame: false,
        };
        this.#active.set(instanceKey, gesture);
        const started = gesture;
        gesture.unsubscribeLifetime = subscribePluginPerformanceInvalidation(context,
          () => this.#release(started));
        if (!gesture.active) return;
        this.#startFrames(gesture);
        this.#setTimer(gesture, "deadlineTimer", SCROLL_GESTURE_MAX_MS);
      }
      if (!gesture.active) return;
      gesture.lastEventAt = at;
      if (existing) gesture.calls = Math.min(MAX_VIEWPORT_UPDATES, gesture.calls + 1);
      this.#clearTimer(gesture.quietTimer);
      gesture.quietTimer = undefined;
      this.#setTimer(gesture, "quietTimer", SCROLL_GESTURE_QUIET_MS);
    } catch {
      // Diagnostic bookkeeping must not interrupt the table's scroll handler.
      const gesture = this.#active.get(instanceKey);
      if (gesture) this.#finish(gesture, true);
    }
  }

  /** Unmount/route replacement ends the partial gesture as canceled. */
  dispose(instanceKey: object): void {
    const gesture = this.#active.get(instanceKey);
    if (gesture) this.#finish(gesture, true);
  }

  #now(context: PluginPerformanceContext): number | undefined {
    try {
      const at = pluginPerformanceNow(context);
      return Number.isFinite(at) && at >= 0 ? at : undefined;
    } catch { return undefined; }
  }

  #visible(): boolean {
    try { return this.#ports.visible(); } catch { return false; }
  }

  #startFrames(gesture: Gesture): void {
    try {
      if (!this.#ports.supportsFrame()) gesture.frameFailure = "frameUnavailable";
      else if (!this.#visible()) gesture.frameFailure = "notVisible";
    } catch { gesture.frameFailure = "frameUnavailable"; }
    if (!gesture.frameFailure) this.#scheduleFrame(gesture);
  }

  #scheduleFrame(gesture: Gesture): void {
    if (!gesture.active || gesture.frameFailure) return;
    gesture.schedulingFrame = true;
    try {
      const handle = this.#ports.requestFrame(() => {
        gesture.frameHandle = undefined;
        if (!gesture.active || gesture.frameFailure) return;
        if (gesture.context.samplerLive?.() === false) { this.#finish(gesture); return; }
        gesture.frameCount += 1;
        // Native rAF is asynchronous. A broken injected scheduler must not
        // recurse indefinitely or turn its synchronous calls into frames.
        if (gesture.schedulingFrame) {
          gesture.frameFailure = "frameUnavailable";
          return;
        }
        if (!this.#visible()) {
          gesture.frameFailure = "notVisible";
          return;
        }
        const at = this.#now(gesture.context);
        if (at === undefined || at < gesture.lastFrameAt) {
          gesture.frameFailure = "invalidClock";
          return;
        }
        gesture.maxGapMs = Math.max(gesture.maxGapMs, at - gesture.lastFrameAt);
        gesture.lastFrameAt = at;
        if (gesture.frameCount >= MAX_SCROLL_FRAME_CALLBACKS) {
          // The bounded sampler cannot observe the rest of this gesture.
          gesture.frameFailure = "frameLimit";
          return;
        }
        this.#scheduleFrame(gesture);
      });
      if (gesture.active && !gesture.frameFailure) gesture.frameHandle = handle;
      else this.#cancelFrame(handle);
    } catch { gesture.frameFailure = "frameUnavailable"; }
    finally { gesture.schedulingFrame = false; }
  }

  #setTimer(gesture: Gesture, slot: "quietTimer" | "deadlineTimer", delayMs: number): void {
    try {
      const handle = this.#ports.setTimer(() => {
        gesture[slot] = undefined;
        this.#finish(gesture);
      }, delayMs);
      if (gesture.active) gesture[slot] = handle;
      else this.#clearTimer(handle);
    } catch {
      // Without a deadline/quiet timer there is no bounded complete sample.
      this.#finish(gesture, true);
    }
  }

  #clearTimer(handle: number | undefined): void {
    if (handle === undefined) return;
    try { this.#ports.clearTimer(handle); } catch { /* diagnostic only */ }
  }

  #cancelFrame(handle: number | undefined): void {
    if (handle === undefined) return;
    try { this.#ports.cancelFrame(handle); } catch { /* diagnostic only */ }
  }

  #release(gesture: Gesture): boolean {
    if (!gesture.active) return false;
    gesture.active = false;
    this.#active.delete(gesture.key);
    gesture.unsubscribeLifetime?.();
    this.#clearTimer(gesture.quietTimer);
    this.#clearTimer(gesture.deadlineTimer);
    this.#cancelFrame(gesture.frameHandle);
    return true;
  }

  #finish(gesture: Gesture, canceled = false, invalidClock = false): void {
    if (!this.#release(gesture)) return;
    if (gesture.context.samplerLive?.() === false || gesture.context.lifetimeSignal?.aborted) return;
    const at = this.#now(gesture.context);
    const clockFailed = invalidClock || at === undefined
      || at < Math.max(gesture.lastEventAt, gesture.lastFrameAt);
    const durationMs = clockFailed ? 0
      : Math.min(SCROLL_GESTURE_MAX_MS, at - gesture.startedAt);
    recordPluginPerformanceDuration(gesture.context, "scrollGesture", durationMs, {
      calls: gesture.calls, safeCode: gesture.kind, jobId: gesture.jobId,
      outcome: clockFailed ? "failed" : canceled ? "canceled" : "observed",
    });
    if (clockFailed) gesture.frameFailure = "invalidClock";
    if (!gesture.frameFailure && !this.#visible()) gesture.frameFailure = "notVisible";
    if (!gesture.frameFailure && gesture.frameCount === 0) gesture.frameFailure = "noFrames";
    const failure = gesture.frameFailure;
    recordPluginPerformanceDuration(gesture.context, "scrollGestureFrameGapMax",
      failure ? 0 : Math.min(SCROLL_GESTURE_MAX_MS, gesture.maxGapMs), {
        calls: gesture.frameCount, jobId: gesture.jobId,
        outcome: failure ? "failed" : canceled ? "canceled" : "observed",
        ...(failure ? { safeCode: failure } : {}),
      });
  }

  #failedClock(context: PluginPerformanceContext, kind: ScrollGridKind, jobId?: string): void {
    recordPluginPerformanceDuration(context, "scrollGesture", 0, {
      calls: 1, safeCode: kind, outcome: "failed", jobId,
    });
    recordPluginPerformanceDuration(context, "scrollGestureFrameGapMax", 0, {
      calls: 0, safeCode: "invalidClock", outcome: "failed", jobId,
    });
  }
}

export const scrollGesturePerformance = new ScrollGesturePerformance({
  supportsFrame: () => typeof window !== "undefined"
    && typeof window.requestAnimationFrame === "function",
  visible: () => typeof document !== "undefined" && document.visibilityState === "visible",
  requestFrame: (callback) => window.requestAnimationFrame(callback),
  cancelFrame: (handle) => window.cancelAnimationFrame(handle),
  setTimer: (callback, delayMs) => window.setTimeout(callback, delayMs),
  clearTimer: (handle) => window.clearTimeout(handle),
});
