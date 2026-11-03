import {
  observePluginPerformance,
  safePluginPerformanceId,
  subscribePluginPerformanceInvalidation,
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
  /** Feedback/content use fixed stage pairs; a grid records its DOM commit only. */
  readonly kind?: "feedback" | "cancelFeedback" | "result" | "grid";
}

interface PendingSurface {
  readonly context: PluginPerformanceContext;
  readonly jobId?: string;
  readonly commitStage: "feedbackCommit" | "cancelFeedbackCommit" | "renderCommit" | "gridFirstVisible";
  readonly frameStage: "firstFeedbackFrame" | "firstCancelFeedbackFrame" | "firstFrameOpportunity";
  readonly startedAt: number;
  timer?: number;
  unsubscribeLifetime?: () => void;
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

  hasPendingGrid(key: string): boolean {
    const pendingKey = this.pendingKey(key, "grid");
    const pending = this.#pending.get(pendingKey);
    if (pending && !this.isLive(pending)) { this.finish(pendingKey, pending, false); return false; }
    return pending !== undefined;
  }

  arm(context: PluginPerformanceContext | undefined, correlation: RenderCorrelation, startedAt: number): boolean {
    const { key, jobId } = correlation;
    if (!context || context.lifetimeSignal?.aborted || (correlation.kind === "grid" ? context.samplerLive?.() : (context.presentationLive?.() ?? context.samplerLive?.())) === false || !safePluginPerformanceId(key)
      || (jobId !== undefined && !safePluginPerformanceId(jobId))) return false;
    const pendingKey = this.pendingKey(key, correlation.kind);
    this.expirePending(pendingKey, "replaced", "canceled");
    if (this.#pending.size === MAX_PENDING_SURFACES) {
      const oldest = this.#pending.keys().next().value;
      if (oldest) this.expirePending(oldest, "capacity", "failed");
    }
    const pending: PendingSurface = {
      context, jobId, startedAt, mounts: 0, committed: false,
      commitStage: correlation.kind === "feedback" ? "feedbackCommit"
        : correlation.kind === "cancelFeedback" ? "cancelFeedbackCommit"
          : correlation.kind === "grid" ? "gridFirstVisible" : "renderCommit",
      frameStage: correlation.kind === "feedback" ? "firstFeedbackFrame"
        : correlation.kind === "cancelFeedback" ? "firstCancelFeedbackFrame" : "firstFrameOpportunity",
    };
    this.#pending.set(pendingKey, pending);
    pending.unsubscribeLifetime = subscribePluginPerformanceInvalidation(context,
      () => this.finish(pendingKey, pending, false));
    if (this.#pending.get(pendingKey) !== pending) return false;
    try {
      const timer = this.#ports.setTimer(() => {
        // A canceled callback already queued by the browser cannot expire a replacement.
        if (this.#pending.get(pendingKey) === pending) {
          this.expirePending(pendingKey, "notObserved", "failed");
        }
      }, RENDER_TIMEOUT_MS);
      if (this.#pending.get(pendingKey) === pending) pending.timer = timer;
      else this.#ports.clearTimer(timer);
    } catch {
      this.finish(pendingKey, pending, false);
      // A broken diagnostic scheduler must not affect File or Run publication.
    }
    return this.#pending.get(pendingKey) === pending;
  }

  /** Called from the actual File, Run or visible nonempty grid after React commits it. */
  committed(key: string, kind?: RenderCorrelation["kind"]): (() => void) | undefined {
    const pendingKey = this.pendingKey(key, kind);
    const pending = this.#pending.get(pendingKey);
    if (!pending) return undefined;
    if (!this.isLive(pending)) { this.finish(pendingKey, pending, false); return undefined; }
    if (pending.commitStage === "gridFirstVisible") {
      // The grid calls only after a real, nonempty viewport commits. This is
      // DOM evidence, so it does not claim the result surface's frame stages.
      try {
        if (!this.#ports.visible()) {
          this.expirePending(pendingKey, "notVisible", "failed");
          return undefined;
        }
      } catch {
        this.expirePending(pendingKey, "notVisible", "failed");
        return undefined;
      }
      try {
        observePluginPerformance(pending.context, "gridFirstVisible", pending.startedAt,
          pending.jobId ? { jobId: pending.jobId } : {});
      } catch { /* a diagnostic clock cannot refuse a committed grid */ }
      finally { this.finish(pendingKey, pending); }
      return undefined;
    }
    pending.mounts += 1;
    if (!pending.committed) {
      pending.committed = true;
      observePluginPerformance(pending.context, pending.commitStage, pending.startedAt,
        pending.jobId ? { jobId: pending.jobId } : {});
      try {
        pending.firstFrame = this.#ports.requestFrame(() => {
          pending.firstFrame = undefined;
          if (this.#pending.get(pendingKey) !== pending) return;
          if (!this.isLive(pending)) { this.finish(pendingKey, pending, false); return; }
          try {
            pending.secondFrame = this.#ports.requestFrame(() => {
              pending.secondFrame = undefined;
              if (this.#pending.get(pendingKey) !== pending) return;
              if (!this.isLive(pending)) { this.finish(pendingKey, pending, false); return; }
              if (pending.mounts === 0) {
                this.expirePending(pendingKey, "routeChanged", "canceled");
              } else if (!this.#ports.visible()) {
                this.expirePending(pendingKey, "notVisible", "failed");
              } else {
                observePluginPerformance(pending.context, pending.frameStage, pending.startedAt,
                  pending.jobId ? { jobId: pending.jobId } : {});
                this.finish(pendingKey, pending);
              }
            });
          } catch {
            this.expirePending(pendingKey, "frameUnavailable", "failed");
          }
        });
      } catch {
        this.expirePending(pendingKey, "frameUnavailable", "failed");
      }
    }
    // React StrictMode may immediately run a setup/cleanup/setup pair. The
    // second setup restores mounted before the first paint opportunity.
    return () => { pending.mounts = Math.max(0, pending.mounts - 1); };
  }

  expire(key: string, safeCode: string, outcome: PluginPerformanceOutcome,
    kind?: RenderCorrelation["kind"]): void {
    this.expirePending(this.pendingKey(key, kind), safeCode, outcome);
  }

  private pendingKey(key: string, kind?: RenderCorrelation["kind"]): string {
    // NUL is outside the safe identity vocabulary. A prefixed Job identity
    // cannot alias a different surface, and Summary never consumes grid timing.
    return `${kind === "grid" ? "grid" : "surface"}\0${key}`;
  }

  private expirePending(key: string, safeCode: string, outcome: PluginPerformanceOutcome): void {
    const pending = this.#pending.get(key);
    if (!pending) return;
    if (!this.isLive(pending)) { this.finish(key, pending, false); return; }
    try {
      observePluginPerformance(pending.context, "renderProbeExpired", pending.startedAt,
        { ...(pending.jobId ? { jobId: pending.jobId } : {}), safeCode, outcome });
    } catch { /* diagnostic expiry cannot refuse a publication or retain a slot */ }
    finally { this.finish(key, pending); }
  }

  private isLive(pending: PendingSurface): boolean {
    return !pending.context.lifetimeSignal?.aborted && (pending.commitStage === "gridFirstVisible"
      ? pending.context.samplerLive?.()
      : (pending.context.presentationLive?.() ?? pending.context.samplerLive?.())) !== false;
  }

  private finish(key: string, pending: PendingSurface, flush = true): void {
    if (this.#pending.get(key) !== pending) return;
    this.#pending.delete(key);
    pending.unsubscribeLifetime?.();
    if (pending.timer !== undefined) {
      try { this.#ports.clearTimer(pending.timer); } catch { /* diagnostics only */ }
    }
    if (pending.firstFrame !== undefined) {
      try { this.#ports.cancelFrame(pending.firstFrame); } catch { /* diagnostics only */ }
    }
    if (pending.secondFrame !== undefined) {
      try { this.#ports.cancelFrame(pending.secondFrame); } catch { /* diagnostics only */ }
    }
    if (flush) { try { this.#ports.flush(); } catch { /* diagnostics only */ } }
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

/** Weak keys never retain a Run or a rows payload solely for diagnostics. */
const gridRenderKeys = new WeakMap<object, string>();

export function armPluginGridPerformance(
  context: PluginPerformanceContext | undefined,
  correlation: Omit<RenderCorrelation, "kind">,
  startedAt: number,
  table: object,
): void {
  if (!context || context.sampleJobFrames === false || !safePluginPerformanceId(correlation.key)
    || (correlation.jobId !== undefined && !safePluginPerformanceId(correlation.jobId))) return;
  gridRenderKeys.set(table, correlation.key);
  pluginRenderPerformance.arm(context, { ...correlation, kind: "grid" }, startedAt);
}

export function pluginGridRenderKey(table: object): string | undefined {
  return gridRenderKeys.get(table);
}
