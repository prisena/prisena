import type { PerformanceEditorProjectionV1 } from "../generated/wire/types";
import { validatePerformanceEditorProjectionV1 } from "../generated/wire/validators";
import { enabledPluginPerformanceContext, pluginPerformanceLog, pluginPerformanceNow, recordPluginPerformanceDuration, subscribePluginPerformanceInvalidation, type PluginPerformanceContext } from "../api/pluginPerformance";

export interface ProjectionPorts {
  context(): PluginPerformanceContext | undefined;
  generation(): number | undefined;
  timer(run: () => void, delay: number): number;
  cancel(handle: number): void;
}
const defaultPorts: ProjectionPorts = {
  context: () => enabledPluginPerformanceContext("job"), generation: () => pluginPerformanceLog.captureGeneration,
  timer: (run,delay) => window.setTimeout(run,delay), cancel: handle => window.clearTimeout(handle),
};
function live(context: PluginPerformanceContext): boolean { try { return context.samplerLive?.() !== false && !context.lifetimeSignal?.aborted; } catch { return false; } }
function now(context: PluginPerformanceContext): number | undefined {
  if (!live(context)) return undefined;
  try { const at = pluginPerformanceNow(context); return Number.isFinite(at) && at >= 0 ? at : undefined; } catch { return undefined; }
}
function key(token: PerformanceEditorProjectionV1): string { return `projection:${token.connection}:${token.sequence}`; }
interface Build { context: PluginPerformanceContext; token: PerformanceEditorProjectionV1; start: number }
interface Pending { token: PerformanceEditorProjectionV1; snapshot: WeakRef<object>; context: PluginPerformanceContext; unsubscribe: () => void; timer?: number }

/** Owner retains at most eight diagnostic correlations, never an extra payload reference. */
export class EditorProjectionOwner {
  #connection = 0;
  #sequence = 0;
  #pending = new Map<object, Pending>();
  private readonly ports: ProjectionPorts;
  constructor(overrides: Partial<ProjectionPorts> = {}) { this.ports = { ...defaultPorts, ...overrides }; }
  connection(entry: object): number { this.cancel(entry); return this.#connection = this.#connection % 0xffff_fffe + 1; }
  begin(connection: number): Build | undefined {
    try {
      const context = this.ports.context(), generation = this.ports.generation();
      if (!context || !generation || connection < 1) return undefined;
      const start = now(context); if (start === undefined) return undefined;
      const token = { captureGeneration: generation, connection, sequence: this.#sequence = this.#sequence % 0xffff_fffe + 1 };
      return { token, context: { ...context, attemptId: key(token) }, start };
    } catch { return undefined; }
  }
  built(build: Build | undefined): void {
    if (!build) return;
    try {
      const end = now(build.context); if (end === undefined) return;
      recordPluginPerformanceDuration(build.context, "editorProjectionBuild", end - build.start, { outcome: "observed" }, end);
    } catch { /* diagnostics cannot change construction */ }
  }
  send(entry: object, snapshot: object, build: Build | undefined, deliver: (token?: PerformanceEditorProjectionV1) => void): void {
    let token: PerformanceEditorProjectionV1 | undefined;
    let start: number | undefined;
    try {
      this.cancel(entry);
      if (build && live(build.context) && build.token.captureGeneration === this.ports.generation()) {
        start = now(build.context);
        if (start !== undefined) {
          if (this.#pending.size >= 8) {
            const first = this.#pending.keys().next().value;
            if (first) this.expire(first, "capacity");
          }
          const pending: Pending = { token: build.token, snapshot: new WeakRef(snapshot), context: build.context, unsubscribe: () => {} };
          this.#pending.set(entry,pending);
          pending.unsubscribe = subscribePluginPerformanceInvalidation(build.context, () => this.cancel(entry,pending));
          const timer = this.ports.timer(() => { if (this.#pending.get(entry) === pending) this.expire(entry,"notObserved"); }, 10_000);
          if (this.#pending.get(entry) === pending) { pending.timer = timer; token = build.token; }
          else this.ports.cancel(timer);
        }
      }
    } catch { this.cancel(entry); }
    // Read the send start after diagnostic setup, immediately before delivery.
    try { start = build ? now(build.context) : undefined; } catch { start = undefined; }
    // Exactly one actual delivery, irrespective of diagnostic availability.
    try { deliver(token); }
    finally {
      try {
        const end = build && now(build.context);
        if (build && start !== undefined && end !== undefined) recordPluginPerformanceDuration(build.context,"editorProjectionSend",end-start,{ outcome: "observed" },end);
      } catch { /* diagnostics cannot change projection delivery */ }
    }
  }
  committed(entry: object, snapshot: object, token: PerformanceEditorProjectionV1): void {
    const pending = this.#pending.get(entry);
    try {
      if (!pending || !validatePerformanceEditorProjectionV1(token) || pending.snapshot.deref() !== snapshot || token.captureGeneration !== this.ports.generation()
        || token.captureGeneration !== pending.token.captureGeneration || token.connection !== pending.token.connection || token.sequence !== pending.token.sequence) return;
      this.cancel(entry,pending);
    } catch { if (pending) this.cancel(entry,pending); }
  }
  cancel(entry: object, expected?: Pending): void {
    const pending = this.#pending.get(entry);
    if (!pending || (expected && pending !== expected)) return;
    this.#pending.delete(entry); try { pending.unsubscribe(); } catch { /* diagnostic only */ }
    if (pending.timer !== undefined) { try { this.ports.cancel(pending.timer); } catch { /* diagnostic only */ } }
  }
  private expire(entry: object, reason: "capacity" | "notObserved"): void {
    const pending = this.#pending.get(entry); if (!pending) return;
    const at = now(pending.context);
    if (at !== undefined) recordPluginPerformanceDuration(pending.context,"editorProjectionExpired",0,{ outcome: "failed", safeCode: reason },at);
    this.cancel(entry,pending);
  }
}
/** Child's start is its own receipt. Never subtract clocks from different realms. */
export class EditorProjectionReceiver {
  #pending: (Pending & { start: number }) | undefined;
  #last = { generation: 0, connection: 0, sequence: 0 };
  constructor(private readonly ports: ProjectionPorts = defaultPorts) {}
  receive(snapshot: object | null, token?: PerformanceEditorProjectionV1): void {
    if (!snapshot) { this.cancel(); return; }
    try {
      if (!token || !validatePerformanceEditorProjectionV1(token) || token.captureGeneration !== this.ports.generation()) return;
      const context = this.ports.context(); if (!context) return;
      const start = now(context); if (start === undefined) return;
      if (this.#last.generation === token.captureGeneration && (token.connection < this.#last.connection || (token.connection === this.#last.connection && token.sequence <= this.#last.sequence))) return;
      this.cancel();
      this.#last = { generation: token.captureGeneration, connection: token.connection, sequence: token.sequence };
      const pending = { token, snapshot: new WeakRef(snapshot), context: { ...context, attemptId: key(token) }, start, unsubscribe: () => {}, timer: undefined as number | undefined };
      this.#pending = pending;
      pending.unsubscribe = subscribePluginPerformanceInvalidation(context, () => this.cancel(pending));
      recordPluginPerformanceDuration(pending.context,"editorProjectionReceived",0,{ outcome: "observed" },start);
      const timer = this.ports.timer(() => { if (this.#pending === pending) this.cancel(pending); },10_000);
      if (this.#pending === pending) pending.timer = timer; else this.ports.cancel(timer);
    } catch { this.cancel(); }
  }
  committed(snapshot: object): PerformanceEditorProjectionV1 | undefined {
    const pending = this.#pending;
    try {
      if (!pending || pending.snapshot.deref() !== snapshot) return undefined;
      const end = now(pending.context);
      this.cancel(pending);
      if (end === undefined || end < pending.start || end-pending.start > 10_000 || pending.token.captureGeneration !== this.ports.generation()) return undefined;
      recordPluginPerformanceDuration(pending.context,"editorProjectionCommit",end-pending.start,{ outcome: "observed" },end);
      return pending.token;
    } catch { if (pending) this.cancel(pending); return undefined; }
  }
  cancel(expected?: Pending): void {
    const pending = this.#pending; if (!pending || (expected && pending !== expected)) return;
    this.#pending = undefined; try { pending.unsubscribe(); } catch { /* diagnostic only */ }
    if (pending.timer !== undefined) { try { this.ports.cancel(pending.timer); } catch { /* diagnostic only */ } }
  }
}
