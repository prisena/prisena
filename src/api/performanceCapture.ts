import { invoke, isTauri, type InvokeArgs } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { listen } from "@tauri-apps/api/event";
import type {
  PerformanceCaptureControlRequestV1, PerformanceCapturePreviewV1, PerformanceCaptureStateView,
  PerformancePresentationV1, PerformanceClockProbeV1, PerformanceExportOutcomeV1, PerformanceSegmentRecordV1, PerformanceSegmentRequestV1,
} from "../generated/wire/types";
import {
  validatePerformanceCaptureStateView, validatePerformanceClockProbeReplyV1,
  validatePerformanceCaptureFlushV1, validatePerformanceSegmentReceiptV1,
  validatePerformanceCapturePreviewV1, validatePerformanceExportOutcomeV1,
} from "../generated/wire/validators";
import { validateWire } from "./wire";
import { pluginPerformanceLog, safePluginPerformanceCode, enabledPluginPerformanceContext } from "./pluginPerformance";

import { webviewPerformance } from "../performance/webviewPerformance";
import { editorWindowId, parentEditorWindowHost, type PerformanceCaptureEventName } from "../editorWindows";

export interface PerformanceCapturePorts {
  invoke(command: string, args?: InvokeArgs): Promise<unknown>;
  listen(name: string, receive: (payload: unknown) => void): Promise<() => void>;
  presentation?(): PerformancePresentationV1;
  now(): number;
  timer(callback: () => void, delay: number): ReturnType<typeof setTimeout>;
  cancelTimer(handle: ReturnType<typeof setTimeout>): void;
}
const inactive: PerformanceCaptureStateView = Object.freeze({
  stateSequence: 0, captureGeneration: 0, phase: "off", stderrMode: false, recordedHere: false,
  extendUntilJobsSettle: false, recordingAvailable: false, watchingAvailable: false, frozenRecords: 0,
});
const bytes = (value: unknown) => new TextEncoder().encode(JSON.stringify(value));
const MAX_SEGMENT_BYTES = 64 * 1024;

/** One document realm. Host state owns enablement, generation and export authority. */
export class PerformanceCaptureClient {
  #view = inactive;
  #listeners = new Set<() => void>();
  #unlisten: Array<() => void> = [];
  #realm = "";
  #origin = 0;
  #sequence = 0;
  #dropped = 0;
  #skippedEntries = 0;
  #skippedEntriesSaturated = false;
  #skippedPending = false;
  #probes: PerformanceClockProbeV1[] = [];
  #timer: ReturnType<typeof setTimeout> | undefined;
  #flushRequest: Promise<void> | undefined;
  #scope = 0;
  #pendingFlush: { scope: number; final: boolean; snapshotSequence?: number } | undefined;
  #tokens = 4;
  #refilledAt = 0;
  #started = false;
  #startup = 0;
  #calibration: Promise<void> | undefined;
  #calibrateTimer: ReturnType<typeof setTimeout> | undefined;

  constructor(private readonly ports: PerformanceCapturePorts) {}
  snapshot = (): PerformanceCaptureStateView => this.#view;
  subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener);
    return () => { this.#listeners.delete(listener); };
  };

  async start(initialState?: PerformanceCaptureStateView): Promise<void> {
    if (this.#started) return;
    this.#started = true;
    const startup = ++this.#startup;
    const attach = async (name: string, receive: (payload: unknown) => void) => {
      const unlisten = await this.ports.listen(name, receive);
      if (startup !== this.#startup) { unlisten(); return false; }
      this.#unlisten.push(unlisten); return true;
    };
    try {
      const random = crypto.getRandomValues(new Uint8Array(8));
      this.#realm = Array.from(random, n => n.toString(16).padStart(2, "0")).join("");
      this.#unlisten.push(pluginPerformanceLog.subscribeRecorded(() => this.schedule()));
      // The nonce and recording subscription exist before a synchronous owner seed
      // can calibrate or observe the child's genuine first projection.
      if (initialState) this.apply(initialState);
      if (!await attach("prisena://performance-capture/changed", value => {
        try { if (startup === this.#startup) this.apply(value); } catch { this.disable(); }
      })) return;
      if (!await attach("prisena://performance-capture/flush", value => {
        if (startup !== this.#startup) return;
        try {
          const request = validateWire(value, validatePerformanceCaptureFlushV1, "Performance flush");
          if (request.captureGeneration === this.#view.captureGeneration) void this.flush(true, request.snapshotSequence);
        } catch { this.disable(); }
      })) return;
      const initial = await this.ports.invoke("performance_capture_state");
      if (startup === this.#startup) this.apply(initial);
    } catch { if (startup === this.#startup) this.disable(); }
  }

  apply(value: unknown): void {
    const view = validateWire(value, validatePerformanceCaptureStateView, "Performance capture state");
    if ((view.captureToken !== undefined) !== (view.endReason !== undefined)) throw new Error("Invalid frozen capture facts");
    if (view.stateSequence <= this.#view.stateSequence) return;
    const enabled = view.stderrMode || (view.recordedHere && view.phase !== "off");
    const generation = view.recordedHere && view.phase !== "off" ? view.captureGeneration : 0;
    const previousGeneration = this.#view.recordedHere && this.#view.phase !== "off" ? this.#view.captureGeneration : 0;
    const reset = generation !== previousGeneration || enabled !== pluginPerformanceLog.enabled;
    const stopping = view.phase === "stopping" && this.#view.phase !== "stopping";
    this.#view = Object.freeze(view);
    if (reset) {
      this.#scope += 1;
      this.#pendingFlush = undefined;
      this.cancelScheduled();
      if (this.#calibrateTimer !== undefined) this.ports.cancelTimer(this.#calibrateTimer);
      this.#calibrateTimer = undefined;
      pluginPerformanceLog.setCaptureScope(generation);
      pluginPerformanceLog.clear();
      this.#sequence = this.#dropped = 0;
      this.#skippedEntries = 0;
      this.#skippedEntriesSaturated = this.#skippedPending = false;
      this.#probes = [];
      this.#tokens = 4;
      if (enabled) { this.#origin = this.ports.now(); this.#refilledAt = this.#origin; }
    }
    if (stopping) { this.#tokens = 4; this.#refilledAt = this.ports.now(); }
    pluginPerformanceLog.setEnabled(enabled);
    try { webviewPerformance.update(enabled ? enabledPluginPerformanceContext("job") : undefined); } catch { webviewPerformance.stop(); }
    if (!enabled) this.disable();
    for (const listener of this.#listeners) listener();
    if (reset && enabled) { this.#calibration = this.calibrate(generation); this.scheduleCalibration(); }
  }

  /** Resample after returning from a hidden/suspended document. */
  async calibrate(generation = this.#view.recordedHere ? this.#view.captureGeneration : 0): Promise<void> {
    const scope = this.#scope;
    for (let i = 0; i < 2; i += 1) {
      const currentGeneration = this.#view.recordedHere && this.#view.phase !== "off" ? this.#view.captureGeneration : 0;
      if (!pluginPerformanceLog.enabled || scope !== this.#scope || generation !== currentGeneration) return;
      const clientSendMs = this.ports.now() - this.#origin;
      try {
        const reply = validateWire(await this.ports.invoke("performance_clock_probe", bytes({
          captureGeneration: generation, realmInstance: this.#realm, presentation: this.ports.presentation?.() ?? { kind: "owner" },
        })), validatePerformanceClockProbeReplyV1, "Performance clock probe");
        if (!pluginPerformanceLog.enabled || scope !== this.#scope || reply.captureGeneration !== generation || (this.#view.recordedHere ? this.#view.captureGeneration : 0) !== generation) return;
        const clientReceiveMs = this.ports.now() - this.#origin;
        this.#probes.push({ ticket: reply.ticket, clientSendMs, hostReceiveUs: reply.hostReceiveUs,
          hostSendUs: reply.hostSendUs, clientReceiveMs });
        if (this.#probes.length > 8) this.#probes.shift();
      } catch { /* Unaligned observations remain honest evidence. */ }
    }
  }

  private scheduleCalibration(): void {
    if (!pluginPerformanceLog.enabled || this.#calibrateTimer !== undefined) return;
    this.#calibrateTimer = this.ports.timer(() => { this.#calibrateTimer = undefined; this.#calibration = this.calibrate(); this.scheduleCalibration(); }, 30_000);
  }
  private schedule(delayed = false): void {
    if (!pluginPerformanceLog.enabled || this.#timer !== undefined) return;
    if (!delayed && this.#flushRequest) { void this.flush(); return; }
    if (!delayed && pluginPerformanceLog.snapshot().records.length >= 256) { void this.flush(); return; }
    this.#timer = this.ports.timer(() => { this.#timer = undefined; void this.flush(); }, 1000);
  }
  private cancelScheduled(): void {
    if (this.#timer !== undefined) this.ports.cancelTimer(this.#timer);
    this.#timer = undefined;
  }
  /** Off holds even when a cleanup step throws: collection stops before timers are cancelled. */
  private disable(): void {
    this.#scope += 1; this.#pendingFlush = undefined;
    const timers = [this.#timer, this.#calibrateTimer];
    this.#timer = this.#calibrateTimer = undefined;
    pluginPerformanceLog.setEnabled(false);
    try { webviewPerformance.stop(); } catch { /* diagnostics only */ }
    for (const handle of timers) if (handle !== undefined) { try { this.ports.cancelTimer(handle); } catch { /* diagnostics only */ } }
  }

  /** Concurrent callers share one bounded drain, including during calibration. */
  flush(final = false, snapshotSequence?: number): Promise<void> {
    if (!pluginPerformanceLog.enabled) return Promise.resolve();
    const scope = this.#scope;
    this.#pendingFlush = { scope, final: final || (this.#pendingFlush?.scope === scope && this.#pendingFlush.final), snapshotSequence: snapshotSequence ?? (this.#pendingFlush?.scope === scope ? this.#pendingFlush.snapshotSequence : undefined) };
    if (this.#flushRequest) return this.#flushRequest;
    this.#flushRequest = this.drainFlushes().finally(() => {
      this.#flushRequest = undefined;
      if (pluginPerformanceLog.enabled && (pluginPerformanceLog.timedSnapshot().length > 0 || this.#dropped > 0 || this.#skippedPending || pluginPerformanceLog.skippedEntries > 0)) this.schedule(true);
    });
    return this.#flushRequest;
  }
  private async drainFlushes(): Promise<void> {
    while (this.#pendingFlush) {
      const pending = this.#pendingFlush;
      this.#pendingFlush = undefined;
      await this.flushOnce(pending.final, pending.scope, pending.snapshotSequence);
    }
  }
  private async flushOnce(final: boolean, scope: number, snapshotSequence?: number): Promise<void> {
    await this.#calibration;
    if (!pluginPerformanceLog.enabled || scope !== this.#scope) return;
    this.cancelScheduled();
    const now = this.ports.now();
    this.#tokens = Math.min(4, this.#tokens + Math.max(0, now - this.#refilledAt) / 1000);
    this.#refilledAt = now;
    if (!final && this.#tokens < 1) { this.schedule(true); return; }
    const snapshot = pluginPerformanceLog.snapshot();
    const pending = pluginPerformanceLog.timedSnapshot();
    const skipped = pluginPerformanceLog.skippedEntries;
    if (!final && pending.length === 0 && snapshot.dropped === 0 && this.#dropped === 0 && skipped === 0 && !this.#skippedPending) return;
    const totalSkipped = this.#skippedEntries + skipped;
    this.#skippedEntriesSaturated ||= pluginPerformanceLog.skippedEntriesSaturated || totalSkipped > Number.MAX_SAFE_INTEGER;
    this.#skippedEntries = Math.min(Number.MAX_SAFE_INTEGER,totalSkipped);
    this.#skippedPending ||= skipped > 0 || this.#skippedEntriesSaturated;
    pluginPerformanceLog.clear();
    const generation = this.#view.recordedHere && this.#view.phase !== "off" ? this.#view.captureGeneration : 0;
    const records: PerformanceSegmentRecordV1[] = pending.filter(entry => entry.record.realm === "webview").map(({ record, recordedAtMs }) => ({
      operation: record.operation, stage: record.stage, endOffsetMs: recordedAtMs - this.#origin,
      durationMs: record.durationMs,
      ...(record.providerId === undefined ? {} : { providerId: record.providerId }),
      ...(record.epochReference === undefined ? {} : { epochReference: record.epochReference }),
      ...(record.attemptId === undefined ? {} : { attemptId: record.attemptId }),
      ...(record.jobId === undefined ? {} : { jobId: record.jobId }),
      ...(record.bytes === undefined ? {} : { bytes: record.bytes }),
      ...(record.calls === undefined ? {} : { calls: record.calls }),
      ...(record.outcome === undefined ? {} : { outcome: record.outcome }),
      ...(record.safeCode === undefined ? {} : { safeCode: safePluginPerformanceCode(record.safeCode) }),
    }));
    let dropped = Math.min(1_000_000, snapshot.dropped + this.#dropped);
    this.#dropped = 0;
    await (async () => {
      let offset = 0;
      let sent = 0;
      do {
        const currentGeneration = this.#view.recordedHere && this.#view.phase !== "off" ? this.#view.captureGeneration : 0;
        if (!pluginPerformanceLog.enabled || scope !== this.#scope || generation !== currentGeneration) break;
        const available = final ? 4 - sent : Math.floor(this.#tokens);
        if (available < 1 || this.#sequence === 0xffff_ffff) { this.#dropped = Math.min(1_000_000, this.#dropped + dropped + records.length - offset); break; }
        let chunk = records.slice(offset, offset + 256);
        let request: PerformanceSegmentRequestV1 = {
          schemaVersion: "prisena-performance-segment-v1", captureGeneration: generation,
          realmInstance: this.#realm, sequence: ++this.#sequence, presentation: this.ports.presentation?.() ?? { kind: "owner" },
          final: false, ...(snapshotSequence === undefined ? {} : { snapshotSequence }), dropped, skippedEntries: this.#skippedEntries, skippedEntriesSaturated: this.#skippedEntriesSaturated, clockProbes: this.#probes, records: chunk, environment: webviewPerformance.environment(),
        };
        while (bytes(request).byteLength > MAX_SEGMENT_BYTES && chunk.length > 0) {
          chunk = chunk.slice(0, -1); request = { ...request, records: chunk };
        }
        if (chunk.length === 0 && offset < records.length) { this.#dropped = Math.min(1_000_000, this.#dropped + dropped + records.length - offset); break; }
        offset += chunk.length;
        sent += 1;
        if (final && sent === 4 && offset < records.length) {
          request = { ...request, dropped: Math.min(1_000_000, request.dropped + records.length - offset) };
          offset = records.length;
        }
        request = { ...request, final: final && offset === records.length };
        dropped = 0;
        this.#tokens -= 1;
        try {
          const receipt = validateWire(await this.ports.invoke("submit_performance_segment", bytes(request)), validatePerformanceSegmentReceiptV1, "Performance segment receipt");
          if (receipt.acceptedRecords + receipt.droppedRecords !== chunk.length) throw new Error("Invalid receipt counts");
          if (scope === this.#scope && generation === (this.#view.recordedHere ? this.#view.captureGeneration : 0)) this.#skippedPending = false;
          // A trusted Host refusal is already counted in Host coverage. Only
          // unsent records or a transport without a trustworthy receipt are local loss.
        } catch { if (scope === this.#scope && generation === (this.#view.recordedHere ? this.#view.captureGeneration : 0)) this.#dropped = Math.min(1_000_000, this.#dropped + request.dropped + chunk.length); }
      } while (offset < records.length);
    })();
  }

  async control(request: PerformanceCaptureControlRequestV1): Promise<void> {
    this.apply(await this.ports.invoke("control_performance_capture", bytes(request)));
  }
  async preview(token: string): Promise<PerformanceCapturePreviewV1> {
    const preview = validateWire(await this.ports.invoke("preview_performance_capture", bytes({ captureToken: token })), validatePerformanceCapturePreviewV1, "Performance capture preview", { maxBytes: 256 * 1024 });
    if (new TextEncoder().encode(preview.summary).byteLength > 16384) throw new Error("Invalid summary bound");
    return preview;
  }
  async export(token: string): Promise<PerformanceExportOutcomeV1> {
    return validateWire(await this.ports.invoke("export_performance_capture", bytes({ captureToken: token })), validatePerformanceExportOutcomeV1, "Performance export outcome");
  }
  dispose(): void {
    this.#startup += 1; this.#started = false; this.disable();
    for (const unlisten of this.#unlisten) { try { unlisten(); } catch { /* diagnostics only */ } }
    this.#unlisten = []; this.#view = inactive;
  }
}

export function listenPerformanceCaptureEvent(name: PerformanceCaptureEventName, receive: (payload: unknown) => void, documentWindow: Window = window): Promise<() => void> {
  const id = editorWindowId(documentWindow.location.hash);
  if (id) {
    const host = parentEditorWindowHost(documentWindow);
    if (!host) return Promise.reject(new Error("performanceCaptureUnavailable"));
    return host.listenPerformance(id, documentWindow, name, receive);
  }
  return listen(name, event => receive(event.payload), { target: { kind: "WebviewWindow", label: getCurrentWindow().label } });
}
/**
 * The WebView's ports. The client calls them as methods, so each browser
 * function is called inside a wrapper: WebKit rejects `clearTimeout` and
 * other Window methods invoked with the ports object as their receiver.
 */
export function nativePerformanceCapturePorts(): PerformanceCapturePorts {
  return {
    invoke: (command, args) => invoke(command, args),
    listen: (name, receive) => {
      if (name !== "prisena://performance-capture/changed" && name !== "prisena://performance-capture/flush") return Promise.reject(new Error("performanceCaptureUnavailable"));
      return listenPerformanceCaptureEvent(name, receive);
    },
    presentation: () => { const label = isTauri() ? getCurrentWindow().label : ""; return label.startsWith("prisena-editor-") ? { kind: "editor", nativeLabel: label } : { kind: "owner" }; },
    now: () => performance.now(), timer: (callback, delay) => setTimeout(callback, delay), cancelTimer: handle => clearTimeout(handle),
  };
}
export const performanceCaptureClient = new PerformanceCaptureClient(nativePerformanceCapturePorts());
if (isTauri()) document.addEventListener("visibilitychange", () => {
  if (document.visibilityState === "visible" && pluginPerformanceLog.enabled) void performanceCaptureClient.calibrate();
});
