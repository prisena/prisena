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

export interface RenderCorrelation {
  /** Diagnostic lookup only; never serialized as a Job or source authority. */
  readonly key: string;
  readonly jobId?: string;
  /** Pending feedback and settled content use distinct fixed stage pairs. */
  readonly kind?: "feedback" | "cancelFeedback" | "result";
}

interface PendingSurface {
  readonly context: PluginPerformanceContext;
  readonly jobId?: string;
  readonly commitStage: "feedbackCommit" | "cancelFeedbackCommit" | "renderCommit";
  readonly frameStage: "firstFeedbackFrame" | "firstCancelFeedbackFrame" | "firstFrameOpportunity";
  readonly startedAt: number;
  readonly timer: number;
  mounts: number;
  committed: boolean;
  firstFrame?: number;
  secondFrame?: number;
}

const MAX_PENDING_SURFACES = 8;
const RENDER_TIMEOUT_MS = 10_000;

/** Only diagnostic identities live here; no Session, Run payload or source authority. */
export class PluginRenderPerformance {
  readonly #ports: ProbePorts;
  readonly #pending = new Map<string, PendingSurface>();

  constructor(ports: ProbePorts) {
    this.#ports = ports;
  }

  arm(context: PluginPerformanceContext | undefined, correlation: RenderCorrelation, startedAt: number): void {
    const { key, jobId } = correlation;
    if (!context || !safePluginPerformanceId(key)
      || (jobId !== undefined && !safePluginPerformanceId(jobId))) return;
    this.expire(key, "replaced", "canceled");
    if (this.#pending.size === MAX_PENDING_SURFACES) {
      const oldest = this.#pending.keys().next().value;
      if (oldest) this.expire(oldest, "capacity", "failed");
    }
    try {
      const timer = this.#ports.setTimer(
        () => this.expire(key, "notObserved", "failed"), RENDER_TIMEOUT_MS,
      );
      this.#pending.set(key, {
        context, jobId, startedAt, timer, mounts: 0, committed: false,
        commitStage: correlation.kind === "feedback" ? "feedbackCommit"
          : correlation.kind === "cancelFeedback" ? "cancelFeedbackCommit" : "renderCommit",
        frameStage: correlation.kind === "feedback" ? "firstFeedbackFrame"
          : correlation.kind === "cancelFeedback" ? "firstCancelFeedbackFrame" : "firstFrameOpportunity",
      });
    } catch {
      // A broken diagnostic scheduler must not affect File or Run publication.
    }
  }

  /** Called from the actual File or Run content after React commits it. */
  committed(key: string): (() => void) | undefined {
    const pending = this.#pending.get(key);
    if (!pending) return undefined;
    pending.mounts += 1;
    if (!pending.committed) {
      pending.committed = true;
      observePluginPerformance(pending.context, pending.commitStage, pending.startedAt,
        pending.jobId ? { jobId: pending.jobId } : {});
      try {
        pending.firstFrame = this.#ports.requestFrame(() => {
          pending.firstFrame = undefined;
          if (this.#pending.get(key) !== pending) return;
          try {
            pending.secondFrame = this.#ports.requestFrame(() => {
              pending.secondFrame = undefined;
              if (this.#pending.get(key) !== pending) return;
              if (pending.mounts === 0) {
                this.expire(key, "routeChanged", "canceled");
              } else if (!this.#ports.visible()) {
                this.expire(key, "notVisible", "failed");
              } else {
                observePluginPerformance(pending.context, pending.frameStage, pending.startedAt,
                  pending.jobId ? { jobId: pending.jobId } : {});
                this.finish(key, pending);
              }
            });
          } catch {
            this.expire(key, "frameUnavailable", "failed");
          }
        });
      } catch {
        this.expire(key, "frameUnavailable", "failed");
      }
    }
    // React StrictMode may immediately run a setup/cleanup/setup pair. The
    // second setup restores mounted before the first paint opportunity.
    return () => { pending.mounts = Math.max(0, pending.mounts - 1); };
  }

  expire(key: string, safeCode: string, outcome: PluginPerformanceOutcome): void {
    const pending = this.#pending.get(key);
    if (!pending) return;
    observePluginPerformance(pending.context, "renderProbeExpired", pending.startedAt,
      { ...(pending.jobId ? { jobId: pending.jobId } : {}), safeCode, outcome });
    this.finish(key, pending);
  }

  private finish(key: string, pending: PendingSurface): void {
    if (this.#pending.get(key) !== pending) return;
    this.#pending.delete(key);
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

export const pluginRenderPerformance = new PluginRenderPerformance({
  requestFrame: (callback) => window.requestAnimationFrame(callback),
  cancelFrame: (handle) => window.cancelAnimationFrame(handle),
  setTimer: (callback, delayMs) => window.setTimeout(callback, delayMs),
  clearTimer: (handle) => window.clearTimeout(handle),
  visible: () => document.visibilityState === "visible",
  flush: () => { void flushNativePluginPerformance(); },
});
