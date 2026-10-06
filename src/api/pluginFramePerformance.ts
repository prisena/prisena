import {
  pluginPerformanceNow,
  recordPluginPerformanceDuration,
  subscribePluginPerformanceInvalidation,
  type PluginPerformanceContext,
} from "./pluginPerformance";

export interface PluginFramePorts {
  supportsFrame(): boolean;
  supportsLongTask(): boolean;
  visible(): boolean;
  requestFrame(callback: FrameRequestCallback): number;
  cancelFrame(handle: number): void;
}

export interface PluginFrameSample {
  /** Emits one bounded result, including a reason if no valid frame was seen. */
  finish(): void;
}

/** Samples the WebView event loop only while one opt-in Worker Job runs. */
export class PluginFramePerformance {
  readonly #ports: PluginFramePorts;

  constructor(ports: PluginFramePorts) {
    this.#ports = ports;
  }

  begin(context: PluginPerformanceContext | undefined): PluginFrameSample | undefined {
    if (!context || context.samplerLive?.() === false || context.lifetimeSignal?.aborted) return undefined;
    let hasFrame = false;
    let hasLongTask = false;
    try {
      hasFrame = this.#ports.supportsFrame();
      hasLongTask = this.#ports.supportsLongTask();
    } catch {
      // Treat an API probe failure as unavailable, never as zero delay.
    }
    recordPluginPerformanceDuration(context, "frameApiSupport", 0, {
      safeCode: `raf${hasFrame ? "Yes" : "No"}LongTask${hasLongTask ? "Yes" : "No"}`,
    });

    let finished = false;
    let frameHandle: number | undefined;
    let unsubscribeLifetime: (() => void) | undefined;
    const cancel = () => {
      if (finished) return;
      finished = true;
      unsubscribeLifetime?.();
      if (frameHandle !== undefined) {
        try { this.#ports.cancelFrame(frameHandle); } catch { /* diagnostic only */ }
        frameHandle = undefined;
      }
    };
    let frameCount = 0;
    let maxGapMs = 0;
    let failure: "frameUnavailable" | "notVisible" | "invalidClock" | "noFrames" | undefined;
    let lastAt = pluginPerformanceNow(context);
    if (!hasFrame) failure = "frameUnavailable";
    else if (!this.#visible()) failure = "notVisible";

    const tick: FrameRequestCallback = () => {
      frameHandle = undefined;
      if (finished || failure) return;
      if (context.samplerLive?.() === false || context.lifetimeSignal?.aborted) { cancel(); return; }
      if (!this.#visible()) {
        failure = "notVisible";
        return;
      }
      const current = pluginPerformanceNow(context);
      const gap = current - lastAt;
      if (!Number.isFinite(gap) || gap < 0) {
        failure = "invalidClock";
        return;
      }
      maxGapMs = Math.max(maxGapMs, gap);
      frameCount += 1;
      lastAt = current;
      try {
        frameHandle = this.#ports.requestFrame(tick);
      } catch {
        failure = "frameUnavailable";
      }
    };
    unsubscribeLifetime = subscribePluginPerformanceInvalidation(context, cancel);
    if (!failure && !finished) {
      try {
        frameHandle = this.#ports.requestFrame(tick);
      } catch {
        failure = "frameUnavailable";
      }
    }

    return {
      finish: () => {
        if (finished) return;
        cancel();
        if (context.samplerLive?.() === false || context.lifetimeSignal?.aborted) return;
        if (!failure && !this.#visible()) failure = "notVisible";
        if (!failure && frameCount === 0) failure = "noFrames";
        recordPluginPerformanceDuration(context, "frameGapMax", failure ? 0 : maxGapMs, {
          calls: frameCount,
          outcome: failure ? "failed" : "observed",
          ...(failure ? { safeCode: failure } : {}),
        });
      },
    };
  }

  #visible(): boolean {
    try { return this.#ports.visible(); } catch { return false; }
  }
}

export const pluginFramePerformance = new PluginFramePerformance({
  supportsFrame: () => typeof window.requestAnimationFrame === "function",
  supportsLongTask: () => typeof PerformanceObserver !== "undefined"
    && PerformanceObserver.supportedEntryTypes?.includes("longtask") === true,
  visible: () => document.visibilityState === "visible",
  requestFrame: (callback) => window.requestAnimationFrame(callback),
  cancelFrame: (handle) => window.cancelAnimationFrame(handle),
});

/** Browser mocks and tests never start a native performance sample. */
export function beginNativePluginFramePerformance(
  context: PluginPerformanceContext | undefined,
): PluginFrameSample | undefined {
  if (!context || typeof window === "undefined" || !window.__TAURI_INTERNALS__) return undefined;
  try { return pluginFramePerformance.begin(context); } catch { return undefined; }
}
