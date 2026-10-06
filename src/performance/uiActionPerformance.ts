import { enabledPluginPerformanceContext, pluginPerformanceNow, recordPluginPerformanceDuration, subscribePluginPerformanceInvalidation, type PluginPerformanceContext } from "../api/pluginPerformance";
import { pluginRenderPerformance } from "../api/pluginRenderPerformance";
import type { PluginPerformanceCode } from "../generated/wire/types";

export type UiAction = "tab" | "tool" | "document" | "execute" | "cancel" | "open";
const actionCodes: Record<UiAction, PluginPerformanceCode> = { tab: "actionTab", tool: "actionTool", document: "actionDocument", execute: "actionExecute", cancel: "actionCancel", open: "actionOpen" };
export interface UiActionPorts {
  context(): PluginPerformanceContext | undefined;
  sameRealm(event: Event): boolean;
  arm(context: PluginPerformanceContext, key: string, at: number): void;
  commit(key: string): (() => void) | undefined;
  expire(key: string): void;
  random?(): Uint8Array;
}
/** Registered handlers only. No global event listener, event key, target or text is read. */
export class UiActionPerformance {
  #sequence = 0;
  #incarnation: string | undefined;
  #bucket = { at: 0, count: 0 };
  #bucketSignal: AbortSignal | undefined;
  #pending: { key: string; unsubscribe: () => void } | undefined;
  constructor(private readonly ports: UiActionPorts) {}
  measure<T>(action: UiAction, event: Event, work: () => T): T {
    let context: PluginPerformanceContext | undefined, at: number | undefined;
    try {
      context = this.ports.context();
      if (context?.samplerLive?.() === false || context?.lifetimeSignal?.aborted) context = undefined;
      if (context) {
        if (this.#bucketSignal !== context.lifetimeSignal) { this.#bucketSignal = context.lifetimeSignal; this.#bucket = { at: 0, count: 0 }; }
        at = pluginPerformanceNow(context);
        if (!Number.isFinite(at) || at < 0) context = undefined;
        else {
          if (at < this.#bucket.at || at - this.#bucket.at >= 1000) this.#bucket = { at, count: 0 };
          if (++this.#bucket.count > 20) context = undefined;
        }
      }
      if (context && at !== undefined) {
        if (!this.#incarnation || this.#sequence === Number.MAX_SAFE_INTEGER) {
          const random = this.ports.random?.() ?? crypto.getRandomValues(new Uint8Array(16));
          if (random.length !== 16) throw new Error("Invalid diagnostic incarnation");
          this.#incarnation = Array.from(random, n => n.toString(16).padStart(2,"0")).join("");
          this.#sequence = 0;
        }
        const key = `ui:${this.#incarnation}:${++this.#sequence}`;
        context = { ...context, attemptId: key };
        const stamp = event.timeStamp;
        // Same-realm Event plus a timestamp inside the current monotonic clock's
        // recent range excludes epoch timestamps and foreign-realm clocks.
        if (this.ports.sameRealm(event) && Number.isFinite(stamp) && stamp > 0 && stamp <= at && at - stamp <= 60_000) {
          recordPluginPerformanceDuration(context, "inputHandlerDelay", at - stamp, { safeCode: actionCodes[action], outcome: "observed" }, at);
        }
        if (this.#pending) { this.ports.expire(this.#pending.key); this.#pending.unsubscribe(); }
        const pending = { key, unsubscribe: () => {} };
        this.#pending = pending;
        pending.unsubscribe = subscribePluginPerformanceInvalidation(context, () => {
          if (this.#pending === pending) this.#pending = undefined;
        });
        this.ports.arm(context, key, at);
      }
    } catch { context = undefined; }
    let failed = true;
    try { const result = work(); failed = false; return result; }
    finally {
      try {
        if (context && at !== undefined && context.samplerLive?.() !== false && !context.lifetimeSignal?.aborted) {
          const end = pluginPerformanceNow(context);
          recordPluginPerformanceDuration(context, "actionHandler", end - at, { safeCode: actionCodes[action], outcome: failed ? "failed" : "observed" }, end);
        }
      } catch { /* diagnostics cannot change handler results */ }
    }
  }
  committed(): (() => void) | undefined {
    try { return this.#pending ? this.ports.commit(this.#pending.key) : undefined; } catch { return undefined; }
  }
}
export const uiActionPerformance = new UiActionPerformance({
  context: () => enabledPluginPerformanceContext("job"),
  sameRealm: event => typeof window !== "undefined" && event instanceof window.Event && (!(event instanceof window.UIEvent) || event.view === null || event.view === window),
  arm: (context,key,at) => pluginRenderPerformance.arm(context, { key, kind: "feedback" }, at),
  commit: key => pluginRenderPerformance.committed(key, "feedback"),
  expire: key => pluginRenderPerformance.expire(key, "replaced", "canceled", "feedback"),
});
export const measureUiAction = <T,>(action: UiAction, event: Event, work: () => T): T => uiActionPerformance.measure(action,event,work);
