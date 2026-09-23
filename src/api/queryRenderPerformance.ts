import {
  observePluginPerformance,
  pluginPerformanceNow,
  safePluginPerformanceId,
  type PluginPerformanceContext,
  type PluginPerformanceOutcome,
} from "./pluginPerformance";
import { flushNativePluginPerformance } from "./pluginPerformanceNative";

interface ProbePorts {
  requestFrame(callback: FrameRequestCallback): number;
  cancelFrame(handle: number): void;
  setTimer(callback: () => void, delayMs: number): number;
  clearTimer(handle: number): void;
  visible(): boolean;
  flush(): void;
}

interface PendingRun {
  readonly context: PluginPerformanceContext;
  readonly startedAt: number;
  readonly timer: number;
  mounts: number;
  committed: boolean;
  firstFrame?: number;
  secondFrame?: number;
}

const MAX_PENDING_RUNS = 8;
const RENDER_TIMEOUT_MS = 10_000;

/** Only diagnostic identities live here; no Session, Run payload or source authority. */
export class QueryRenderPerformance {
  readonly #ports: ProbePorts;
  readonly #pending = new Map<string, PendingRun>();

  constructor(ports: ProbePorts) {
    this.#ports = ports;
  }

  arm(context: PluginPerformanceContext | undefined, jobId: string, startedAt: number): void {
    if (!context || !safePluginPerformanceId(jobId)) return;
    this.expire(jobId, "replaced", "canceled");
    if (this.#pending.size === MAX_PENDING_RUNS) {
      const oldest = this.#pending.keys().next().value;
      if (oldest) this.expire(oldest, "capacity", "failed");
    }
    try {
      const timer = this.#ports.setTimer(
        () => this.expire(jobId, "notObserved", "failed"), RENDER_TIMEOUT_MS,
      );
      this.#pending.set(jobId, {
        context, startedAt, timer, mounts: 0, committed: false,
      });
    } catch {
      // A broken diagnostic scheduler must not affect Run publication.
    }
  }

  /** Called from the actual Run Summary layout effect, after React commits it. */
  committed(jobId: string): (() => void) | undefined {
    const pending = this.#pending.get(jobId);
    if (!pending) return undefined;
    pending.mounts += 1;
    if (!pending.committed) {
      pending.committed = true;
      observePluginPerformance(pending.context, "renderCommit", pending.startedAt, { jobId });
      try {
        pending.firstFrame = this.#ports.requestFrame(() => {
          pending.firstFrame = undefined;
          if (this.#pending.get(jobId) !== pending) return;
          try {
            pending.secondFrame = this.#ports.requestFrame(() => {
              pending.secondFrame = undefined;
              if (this.#pending.get(jobId) !== pending) return;
              if (pending.mounts === 0) {
                this.expire(jobId, "routeChanged", "canceled");
              } else if (!this.#ports.visible()) {
                this.expire(jobId, "notVisible", "failed");
              } else {
                observePluginPerformance(pending.context, "firstFrameOpportunity", pending.startedAt, { jobId });
                this.finish(jobId, pending);
              }
            });
          } catch {
            this.expire(jobId, "frameUnavailable", "failed");
          }
        });
      } catch {
        this.expire(jobId, "frameUnavailable", "failed");
      }
    }
    // React StrictMode may immediately run a setup/cleanup/setup pair. The
    // second setup restores mounted before the first paint opportunity.
    return () => { pending.mounts = Math.max(0, pending.mounts - 1); };
  }

  expire(jobId: string, safeCode: string, outcome: PluginPerformanceOutcome): void {
    const pending = this.#pending.get(jobId);
    if (!pending) return;
    observePluginPerformance(pending.context, "renderProbeExpired", pending.startedAt,
      { jobId, safeCode, outcome });
    this.finish(jobId, pending);
  }

  private finish(jobId: string, pending: PendingRun): void {
    if (this.#pending.get(jobId) !== pending) return;
    this.#pending.delete(jobId);
    try { this.#ports.clearTimer(pending.timer); } catch { /* diagnostics only */ }
    if (pending.firstFrame !== undefined) {
      try { this.#ports.cancelFrame(pending.firstFrame); } catch { /* diagnostics only */ }
    }
    if (pending.secondFrame !== undefined) {
      try { this.#ports.cancelFrame(pending.secondFrame); } catch { /* diagnostics only */ }
    }
    try { this.#ports.flush(); } catch { /* diagnostics only */ }
  }
}

export const queryRenderPerformance = new QueryRenderPerformance({
  requestFrame: (callback) => window.requestAnimationFrame(callback),
  cancelFrame: (handle) => window.cancelAnimationFrame(handle),
  setTimer: (callback, delayMs) => window.setTimeout(callback, delayMs),
  clearTimer: (handle) => window.clearTimeout(handle),
  visible: () => document.visibilityState === "visible",
  flush: () => { void flushNativePluginPerformance(); },
});
