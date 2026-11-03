import {
  enabledPluginPerformanceContext,
  pluginPerformanceNow,
  recordPluginPerformanceDuration,
  subscribePluginPerformanceInvalidation,
  type PluginPerformanceContext,
  type PluginPerformanceOutcome,
  type PluginPerformanceCode,
} from "../api/pluginPerformance";
import { pluginRenderPerformance, type PluginRenderPerformance } from "../api/pluginRenderPerformance";

/** Frontend diagnostic identity only; never a Browser request or source grant. */
export interface StorageBrowserFirstWindowToken { readonly key: string }
export interface StorageBrowserFirstWindowDiagnostics {
  begin(): StorageBrowserFirstWindowToken | undefined;
  accepted(token: StorageBrowserFirstWindowToken, view: object): void;
  cancel(token: StorageBrowserFirstWindowToken, code?: PluginPerformanceCode, outcome?: PluginPerformanceOutcome): void;
}
interface Ports {
  context(): PluginPerformanceContext | undefined;
  foreground(): boolean;
  hidden(cancel: () => void): () => void;
  random(): Uint8Array;
  render: Pick<PluginRenderPerformance, "arm" | "committed" | "expire">;
}
interface Pending {
  readonly token: StorageBrowserFirstWindowToken;
  readonly context: PluginPerformanceContext;
  readonly startedAt: number;
  view?: WeakRef<object>;
  published?: boolean;
  committed?: boolean;
  unsubscribe?: () => void;
  unlisten?: () => void;
}

/** First activation only. At most eight data-free correlations; payloads are weak. */
export class StorageBrowserFirstWindowPerformance implements StorageBrowserFirstWindowDiagnostics {
  readonly #pending = new Map<string, Pending>();
  readonly #views = new WeakMap<object, StorageBrowserFirstWindowToken>();
  #incarnation: string | undefined;
  #sequence = 0;
  constructor(private readonly ports: Ports) {}

  begin(): StorageBrowserFirstWindowToken | undefined {
    let token: StorageBrowserFirstWindowToken | undefined;
    try {
      const source = this.ports.context();
      // Development presentation contexts also exist while Capture is Off.
      if (!source || source.samplerLive?.() === false || source.lifetimeSignal?.aborted || !this.ports.foreground()) return;
      const startedAt = pluginPerformanceNow(source);
      if (!Number.isFinite(startedAt) || startedAt < 0) return;
      if (!this.#incarnation || this.#sequence === Number.MAX_SAFE_INTEGER) {
        const bytes = this.ports.random();
        if (bytes.length !== 16) return;
        this.#incarnation = Array.from(bytes, value => value.toString(16).padStart(2, "0")).join("");
        this.#sequence = 0;
      }
      token = Object.freeze({ key: `browse:${this.#incarnation}:${++this.#sequence}` });
      if (this.#pending.size >= 8) {
        const oldest = this.#pending.values().next().value;
        if (oldest) this.cancel(oldest.token, "capacity", "failed");
      }
      const currentToken = token;
      const context: PluginPerformanceContext = {
        ...source, attemptId: token.key,
        presentationLive: () => source.samplerLive?.() !== false && !source.lifetimeSignal?.aborted && this.ports.foreground(),
        log: {
          ...(source.log.dropRecords ? { dropRecords: (count: number) => source.log.dropRecords?.(count) } : {}),
          ...(source.log.skipEntries ? { skipEntries: (count: number) => source.log.skipEntries?.(count) } : {}),
          record: (value, at) => {
            try { return source.log.record(value, at); }
            finally {
              if (typeof value === "object" && value !== null && "stage" in value
                && (value.stage === "firstFrameOpportunity" || value.stage === "renderProbeExpired")) this.finish(currentToken);
            }
          },
        },
      };
      const pending: Pending = { token, context, startedAt };
      this.#pending.set(token.key, pending);
      pending.unsubscribe = subscribePluginPerformanceInvalidation(source, () => this.cancel(currentToken));
      if (this.#pending.get(token.key) !== pending) return;
      pending.unlisten = this.ports.hidden(() => this.cancel(currentToken, "notVisible", "failed"));
      if (this.#pending.get(token.key) !== pending) { pending.unlisten(); return; }
      if (!this.ports.render.arm(context, { key: token.key, kind: "result" }, startedAt)) { this.finish(token); return; }
      return token;
    } catch { if (token) this.cancel(token); return; }
  }

  /** Called only after the reducer accepted the first successful data view. */
  accepted(token: StorageBrowserFirstWindowToken, view: object): void {
    try {
      const pending = this.current(token);
      if (!pending || pending.view?.deref() === view) return;
      // Notifications coalesce: React may only commit the latest accepted view.
      // Once committed, a changed view invalidates that view's frame proof.
      if (pending.committed) { this.cancel(token, "replaced"); return; }
      const previous = pending.view?.deref();
      if (previous) this.#views.delete(previous);
      pending.view = new WeakRef(view);
      this.#views.set(view, token);
      if (pending.published) return;
      const at = pluginPerformanceNow(pending.context);
      if (!Number.isFinite(at) || at < pending.startedAt) { this.cancel(token, "invalidClock", "failed"); return; }
      pending.published = true;
      recordPluginPerformanceDuration(pending.context, "statePublish", at - pending.startedAt, { outcome: "observed" }, at);
    } catch { this.cancel(token); }
  }

  /** Actual layout commit with a nonempty on-screen row, never an inferred paint. */
  committed(view: object, visibleRows: boolean): (() => void) | undefined {
    try {
      const token = this.#views.get(view);
      if (!token || !visibleRows) return;
      const pending = this.current(token);
      if (pending?.view?.deref() !== view) return;
      pending.committed = true;
      return this.ports.render.committed(token.key, "result");
    } catch { const token = this.#views.get(view); if (token) this.cancel(token); return; }
  }

  cancel(token: StorageBrowserFirstWindowToken, code: PluginPerformanceCode = "requestCanceled", outcome: PluginPerformanceOutcome = "canceled"): void {
    const pending = this.#pending.get(token.key);
    if (!pending || pending.token !== token) return;
    try {
      // Hidden capture cancellation remains a failed/canceled attempt; it must
      // not vanish merely because the renderer's presentation gate is closed.
      if (pending.context.samplerLive?.() !== false && !pending.context.lifetimeSignal?.aborted && !this.ports.foreground()) {
        const at = pluginPerformanceNow(pending.context);
        if (Number.isFinite(at) && at >= pending.startedAt) recordPluginPerformanceDuration(pending.context,
          "renderProbeExpired", at - pending.startedAt, { safeCode: code, outcome }, at);
      }
      this.ports.render.expire(token.key, code, outcome, "result");
    }
    catch { /* Diagnostics cannot alter a command or a React commit. */ }
    finally { this.finish(token); }
  }
  private current(token: StorageBrowserFirstWindowToken): Pending | undefined {
    const pending = this.#pending.get(token.key);
    if (!pending || pending.token !== token) return;
    if (pending.context.samplerLive?.() === false || pending.context.lifetimeSignal?.aborted || !this.ports.foreground()) {
      this.cancel(token, "notVisible", "failed"); return;
    }
    return pending;
  }
  private finish(token: StorageBrowserFirstWindowToken): void {
    const pending = this.#pending.get(token.key);
    if (!pending || pending.token !== token) return;
    this.#pending.delete(token.key);
    const view = pending.view?.deref();
    if (view) this.#views.delete(view);
    try { pending.unsubscribe?.(); } catch { /* Diagnostic cleanup only. */ }
    try { pending.unlisten?.(); } catch { /* Diagnostic cleanup only. */ }
  }
}

export const storageBrowserFirstWindowPerformance = new StorageBrowserFirstWindowPerformance({
  context: () => enabledPluginPerformanceContext("storageBrowse"),
  foreground: () => typeof document !== "undefined" && document.visibilityState === "visible" && document.hasFocus(),
  hidden(cancel) {
    const changed = () => { if (document.visibilityState !== "visible" || !document.hasFocus()) cancel(); };
    document.addEventListener("visibilitychange", changed);
    window.addEventListener("blur", cancel);
    window.addEventListener("pagehide", cancel);
    return () => {
      document.removeEventListener("visibilitychange", changed);
      window.removeEventListener("blur", cancel);
      window.removeEventListener("pagehide", cancel);
    };
  },
  random: () => crypto.getRandomValues(new Uint8Array(16)),
  render: pluginRenderPerformance,
});
