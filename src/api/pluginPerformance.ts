import type { DevelopmentPerformanceAttempt, TimedPluginPerformanceEntry } from "../types";
import type {
  FormatJobWorkerTiming,
  PluginPerformanceOperation,
  PluginPerformanceOutcome,
  PluginPerformanceRealm,
  PluginPerformanceRecord,
  PluginPerformanceSnapshot,
  PluginPerformanceStage,
  PluginPerformanceCode,
} from "../generated/wire/types";
import { validatePluginPerformanceCode } from "../generated/wire/validators";
import { everyMember } from "../shared/everyMember";
import { DEV_DIAGNOSTICS } from "../diagnostics/devDiagnostics";
import { devStatusStore } from "../diagnostics/devStatusStore";

/**
 * Opt-in, bounded, data-free plugin timings. Each realm records only its own
 * monotonic durations; a later report correlates identities without comparing
 * absolute clocks between the WebView, native Host and Worker.
 *
 * A record is the Rust `PluginPerformanceRecord` (`prisena-core` `host_api`),
 * whose closed vocabulary is generated here; the bounds below are the ones
 * its schema states, checked before a record is kept.
 */
export type {
  PluginPerformanceOperation,
  PluginPerformanceOutcome,
  PluginPerformanceRealm,
  PluginPerformanceRecord,
  PluginPerformanceSnapshot,
  PluginPerformanceStage,
  PluginPerformanceCode,
};

export const PLUGIN_PERFORMANCE_SCHEMA: PluginPerformanceRecord["schemaVersion"] = "prisena-plugin-performance-v1";
export const MAX_PLUGIN_PERFORMANCE_RECORDS = 2048;
const MAX_DURATION_MS = 60 * 60 * 1000;
const MAX_OBSERVED_BYTES = 1024 * 1024 * 1024;
const MAX_OBSERVED_CALLS = 1_000_000;
const ID = /^[A-Za-z][A-Za-z0-9._:-]{0,95}$/;

const allowedFields = new Set([
  "schemaVersion", "realm", "operation", "stage", "providerId", "attemptId",
  "jobId", "epochReference", "durationMs", "bytes", "calls", "outcome", "safeCode",
]);

const realms: ReadonlySet<string> = new Set(everyMember<PluginPerformanceRealm>()([
  "webview", "nativeHost", "worker",
]));
const operations: ReadonlySet<string> = new Set(everyMember<PluginPerformanceOperation>()([
  "storageBrowse", "job", "open", "metadataPreview", "dataPreview", "query", "generate",
]));
const stages: ReadonlySet<string> = new Set(everyMember<PluginPerformanceStage>()([
  "dispatch", "jobEvents", "firstJobReading", "terminalObserved",
  "resultBridge", "envelopeParse", "envelopeValidate", "jsonDecode", "pluginDecode",
  "pluginValidate", "pluginModel", "tabularDecode", "gridFirstVisible",
  "scrollGesture", "scrollGestureFrameGapMax", "ack", "cancel",
  "eventTimingSupport", "eventTimingDuration", "eventTimingInputDelay", "inputHandlerDelay", "actionHandler",
  "mainThreadDelayLowerBound", "heartbeatGapDiscarded", "windowResize", "windowFocus", "windowVisibility",
  "windowOcclusionSupport", "refreshInterval", "refreshIntervalSupport", "reactRenderSupport",
  "reactRenderActual", "reactRenderBase", "editorProjectionBuild", "editorProjectionSend",
  "editorProjectionReceived", "editorProjectionCommit", "editorProjectionExpired",
  "cancelControl", "cancelDrain",
  "statePublish", "renderCommit", "firstFrameOpportunity", "renderProbeExpired",
  "feedbackCommit", "firstFeedbackFrame",
  "cancelFeedbackCommit", "firstCancelFeedbackFrame",
  "frameApiSupport", "frameGapMax",
  "nativeDispatch", "nativeWatch", "nativeFetch", "nativeCancel", "vaultWait", "truncated",
  "nativePosixSpawn", "nativeLaneConnect", "workerSandboxInit", "workerHello", "workerLaneConnect",
  "workerPhaseExecute", "workerPhaseFinalize", "workerPhaseOpenSource", "workerPhaseOpenCapture", "workerPhaseOpenDocument",
  "workerPhaseQueryPlan", "workerPhaseQueryExecute", "workerPhaseQueryEncode", "workerPhaseQueryMetrics",
  "workerQueueInterval", "workerQueueReasons", "queryReservationPeak", "workerCohortReservationPeak", "querySpill", "querySpilledRows", "workerDiagnosticUnavailable",
  "workerExecute", "workerFinalize",
  "workerOpenSource", "workerOpenRead", "workerOpenDecode", "workerOpenCapture", "workerOpenDocument",
  "workerQueryQueueWait", "workerQueryPlan", "workerQueryExecute", "workerQueryEncode", "workerQueryMetrics",
  "retainedSessions", "retainedLiveSessions", "retainedFileTabs", "retainedRunTabs", "retainedLatestReferences", "retainedLogicalRuns", "retainedRunObjects", "retainedPayloadObjects", "retainedEncodedBytes", "retainedUnknownBytes", "retainedLiveLeases",
  "controlReadTotal", "controlWrittenTotal", "bulkReadTotal", "bulkWrittenTotal",
]));
const outcomes: ReadonlySet<string> = new Set(everyMember<PluginPerformanceOutcome>()([
  "observed", "failed", "canceled",
]));

function optionalId(value: unknown): value is string | undefined {
  return value === undefined || (typeof value === "string" && ID.test(value));
}

export function safePluginPerformanceId(value: unknown): string | undefined {
  return typeof value === "string" && ID.test(value) ? value : undefined;
}

function boundedNumber(value: unknown, maximum: number): value is number {
  return typeof value === "number" && Number.isFinite(value)
    && value >= 0 && value <= maximum;
}

function validRecord(value: unknown): value is PluginPerformanceRecord {
  if (typeof value !== "object" || value === null || Array.isArray(value)) return false;
  const record = value as Record<string, unknown>;
  return Object.keys(record).every(key => allowedFields.has(key))
    && record.schemaVersion === PLUGIN_PERFORMANCE_SCHEMA
    && typeof record.realm === "string" && realms.has(record.realm)
    && typeof record.operation === "string" && operations.has(record.operation)
    && typeof record.stage === "string" && stages.has(record.stage)
    && boundedNumber(record.durationMs, MAX_DURATION_MS)
    && optionalId(record.providerId)
    && optionalId(record.epochReference)
    && optionalId(record.attemptId)
    && optionalId(record.jobId)
    && (record.bytes === undefined || (boundedNumber(record.bytes, MAX_OBSERVED_BYTES)
      && Number.isSafeInteger(record.bytes)))
    && (record.calls === undefined || (boundedNumber(record.calls, MAX_OBSERVED_CALLS)
      && Number.isSafeInteger(record.calls)))
    && (record.outcome === undefined
      || (typeof record.outcome === "string" && outcomes.has(record.outcome)))
    && (record.safeCode === undefined
      || validatePluginPerformanceCode(record.safeCode));
}

/** No source path, SQL text, payload, raw error or arbitrary label is accepted. */
export class PluginPerformanceLog {
  readonly #capacity: number;
  #enabled = false;
  #enabledEpoch = 0;
  #enabledSinceMs: number | undefined;
  #lifetime = new AbortController();
  #records: PluginPerformanceRecord[] = [];
  #recordedAtMs: number[] = [];
  #scope: number | undefined;
  #listeners = new Set<() => void>();
  #dropped = 0;
  #skippedEntries = 0;
  #skippedEntriesSaturated = false;

  constructor(capacity = 1024) {
    if (!Number.isSafeInteger(capacity) || capacity < 1
      || capacity > MAX_PLUGIN_PERFORMANCE_RECORDS) {
      throw new Error("Plugin performance capacity is invalid");
    }
    this.#capacity = capacity;
  }

  get enabled(): boolean { return this.#enabled; }
  get skippedEntries(): number { return this.#skippedEntries; }
  get skippedEntriesSaturated(): boolean { return this.#skippedEntriesSaturated; }
  /** Changes on each real off/on transition, including ones between scroll events. */
  get enabledEpoch(): number { return this.#enabledEpoch; }
  get captureGeneration(): number | undefined { return this.#scope; }
  get enabledSinceMs(): number | undefined { return this.#enabledSinceMs; }
  /** One non-reusable token per capture period; invalidation cancels live probes synchronously. */
  get lifetimeSignal(): AbortSignal { return this.#lifetime.signal; }

  setEnabled(enabled: boolean): void {
    const changed = enabled !== this.#enabled;
    if (changed) this.#enabledEpoch += 1;
    this.#enabled = enabled;
    if (!enabled) { this.clear(); this.#enabledSinceMs = undefined; }
    else if (changed) this.startEnabledClock();
    if (changed) this.invalidateLifetime();
  }

  setCaptureScope(generation: number): void {
    if (generation === this.#scope) return;
    this.#scope = generation;
    this.#enabledEpoch += 1;
    this.clear();
    if (this.#enabled) this.startEnabledClock();
    this.invalidateLifetime();
  }

  private startEnabledClock(): void {
    try { const at = performance.now(); this.#enabledSinceMs = Number.isFinite(at) && at >= 0 ? at : undefined; }
    catch { this.#enabledSinceMs = undefined; }
  }

  private invalidateLifetime(): void {
    const previous = this.#lifetime;
    this.#lifetime = new AbortController();
    previous.abort();
  }

  subscribeRecorded(listener: () => void): () => void {
    if (this.#listeners.size >= 4) return () => undefined;
    this.#listeners.add(listener);
    return () => { this.#listeners.delete(listener); };
  }

  timedSnapshot(): ReadonlyArray<TimedPluginPerformanceEntry> {
    return this.#records.map((record, index) => ({ record, recordedAtMs: this.#recordedAtMs[index] ?? 0 }));
  }

  record(value: unknown, observedAtMs?: number): boolean {
    if (!this.#enabled || !validRecord(value)) return false;
    let recordedAtMs: number;
    try { recordedAtMs = observedAtMs ?? performance.now(); } catch { return false; }
    if (!Number.isFinite(recordedAtMs) || recordedAtMs < 0 || recordedAtMs > 9_000_000_000_000) return false;
    // Copy only validated fields so a caller cannot mutate the retained event.
    const source = value as PluginPerformanceRecord;
    const retained = Object.freeze({
      schemaVersion: source.schemaVersion,
      realm: source.realm,
      operation: source.operation,
      stage: source.stage,
      durationMs: source.durationMs,
      ...(source.providerId === undefined ? {} : { providerId: source.providerId }),
      ...(source.epochReference === undefined ? {} : { epochReference: source.epochReference }),
      ...(source.attemptId === undefined ? {} : { attemptId: source.attemptId }),
      ...(source.jobId === undefined ? {} : { jobId: source.jobId }),
      ...(source.bytes === undefined ? {} : { bytes: source.bytes }),
      ...(source.calls === undefined ? {} : { calls: source.calls }),
      ...(source.outcome === undefined ? {} : { outcome: source.outcome }),
      ...(source.safeCode === undefined ? {} : { safeCode: source.safeCode }),
    });
    if (this.#records.length === this.#capacity) {
      this.#records.shift();
      this.#recordedAtMs.shift();
      this.#dropped += 1;
    }
    this.#records.push(retained);
    this.#recordedAtMs.push(recordedAtMs);
    for (const listener of this.#listeners) { try { listener(); } catch { /* diagnostic listener only */ } }
    return true;
  }

  snapshot(): PluginPerformanceSnapshot {
    return Object.freeze({
      schemaVersion: PLUGIN_PERFORMANCE_SCHEMA,
      dropped: this.#dropped,
      records: Object.freeze([...this.#records]),
    });
  }

  clear(): void {
    this.#records = [];
    this.#recordedAtMs = [];
    this.#dropped = 0;
    this.#skippedEntries = 0;
    this.#skippedEntriesSaturated = false;
  }

  dropRecords(count: number): void {
    if (this.#enabled && Number.isSafeInteger(count) && count > 0) {
      this.#dropped = Math.min(1_000_000, this.#dropped + count);
      this.notifyRecorded();
    }
  }
  /** Uninspected observer entries have unknown eligibility and record count. */
  skipEntries(count: number): void {
    if (!this.#enabled || !Number.isSafeInteger(count) || count <= 0) return;
    const total = this.#skippedEntries + count;
    this.#skippedEntriesSaturated ||= total > Number.MAX_SAFE_INTEGER;
    this.#skippedEntries = Math.min(Number.MAX_SAFE_INTEGER, total);
    this.notifyRecorded();
  }
  private notifyRecorded(): void {
    for (const listener of this.#listeners) { try { listener(); } catch { /* diagnostic listener only */ } }
  }
}

export interface PluginPerformanceContext {
  readonly log: Pick<PluginPerformanceLog, "record"> & Partial<Pick<PluginPerformanceLog, "dropRecords" | "skipEntries">>;
  readonly operation: PluginPerformanceOperation;
  readonly providerId?: string;
  readonly epochReference?: string;
  readonly attemptId?: string;
  readonly now?: () => number;
  /** Development diagnostics only: the Worker timing a terminal Job event forwarded. */
  readonly workerTiming?: (timing: FormatJobWorkerTiming) => void;
  /** False when only development diagnostics observe: the opt-in Job frame sampler stays off. */
  readonly sampleJobFrames?: boolean;
  readonly samplerLive?: () => boolean;
  readonly presentationLive?: () => boolean;
  /** Frontend-only lifetime/identity, never serialized or used as Job authority. */
  readonly lifetimeSignal?: AbortSignal;
  readonly captureStartedAtMs?: number;
}

/** Listeners exist only for active bounded probes and are removed on their completion. */
export function subscribePluginPerformanceInvalidation(
  context: PluginPerformanceContext, invalidate: () => void,
): () => void {
  const signal = context.lifetimeSignal;
  if (!signal) return () => undefined;
  const listener = () => { try { invalidate(); } catch { /* diagnostic cleanup only */ } };
  if (signal.aborted) { listener(); return () => undefined; }
  signal.addEventListener("abort", listener, { once: true });
  return () => signal.removeEventListener("abort", listener);
}

/** A payload decoder's diagnostic correlation, separate from its evidence. */
export interface PluginPayloadPerformance {
  readonly context: PluginPerformanceContext;
  readonly jobId?: string;
  /** One decoder may build its model in several non-overlapping scopes. */
  readonly model?: PluginModelPerformance;
}

interface PluginModelPerformance {
  measure<T>(work: () => T): T;
}

export interface PluginPerformanceValues {
  readonly jobId?: string;
  readonly bytes?: number;
  readonly calls?: number;
  readonly outcome?: PluginPerformanceOutcome;
  readonly safeCode?: string;
}

/** Observe one synchronous boundary without changing its value or refusal. */
export function measurePluginPerformance<T>(
  sample: PluginPayloadPerformance | undefined,
  stage: PluginPerformanceStage,
  work: () => T,
  values: PluginPerformanceValues | ((value: T) => PluginPerformanceValues) = {},
): T {
  if (!sample) return work();
  if (stage === "pluginModel" && sample.model) return sample.model.measure(work);
  let startedAt: number | undefined;
  try { startedAt = pluginPerformanceNow(sample.context); } catch { /* diagnostics only */ }
  let failed = true;
  let result: T | undefined;
  try {
    result = work();
    failed = false;
    return result;
  } finally {
    if (startedAt !== undefined) {
      try {
        const observed = typeof values === "function"
          ? failed ? {} : values(result as T)
          : values;
        observePluginPerformance(sample.context, stage, startedAt, {
          ...observed,
          ...(sample.jobId === undefined ? {} : { jobId: sample.jobId }),
          ...(failed ? { outcome: "failed" } : {}),
        });
      } catch {
        // A clock, observer or diagnostic scheduler cannot refuse a payload.
      }
    }
  }
}

/** Sum actual model scopes and emit once, including native Run decoration. */
export function withPluginPayloadPerformance<T>(
  sample: PluginPayloadPerformance | undefined,
  work: (sample: PluginPayloadPerformance | undefined) => T,
): T {
  if (!sample || sample.model) return work(sample);
  const scope = openPluginPayloadPerformance(sample);
  try { return work(scope.sample); } finally { scope.close(); }
}

/**
 * A payload scope that spans awaits, such as a Query Run's claim and the
 * Run built from it: its model measures sum into one `pluginModel` record,
 * emitted once on `close`. Inside another scope, it is that scope.
 */
export function openPluginPayloadPerformance(
  sample: PluginPayloadPerformance | undefined,
): { readonly sample: PluginPayloadPerformance | undefined; close(): void } {
  if (!sample || sample.model) return { sample, close() {} };
  let observed = false;
  let failed = false;
  let invalidClock = false;
  let durationMs = 0;
  let closed = false;
  const scoped: PluginPayloadPerformance = {
    ...sample,
    model: {
      measure: <Value>(build: () => Value): Value => {
        observed = true;
        let startedAt: number | undefined;
        try { startedAt = pluginPerformanceNow(sample.context); } catch { invalidClock = true; }
        try { return build(); } catch (error) { failed = true; throw error; } finally {
          if (startedAt !== undefined) {
            try {
              const elapsed = pluginPerformanceNow(sample.context) - startedAt;
              if (Number.isFinite(elapsed) && elapsed >= 0) durationMs += elapsed;
              else invalidClock = true;
            } catch { invalidClock = true; }
          }
        }
      },
    },
  };
  return {
    sample: scoped,
    close() {
      if (closed || !observed) return;
      closed = true;
      recordPluginPerformanceDuration(sample.context, "pluginModel", invalidClock ? 0 : durationMs, {
        ...(sample.jobId === undefined ? {} : { jobId: sample.jobId }),
        outcome: failed || invalidClock ? "failed" : "observed",
        ...(invalidClock ? { safeCode: "invalidClock" } : {}),
      });
    },
  };
}

/** Host capture state owns the default-off runtime gate. */
export const pluginPerformanceLog = new PluginPerformanceLog();

export function pluginPerformanceNow(context?: PluginPerformanceContext): number {
  return context ? context.now?.() ?? performance.now() : 0;
}

export function safePluginPerformanceCode(value: unknown): PluginPerformanceCode | undefined {
  if (value === undefined || typeof value !== "string" || !/^[A-Za-z][A-Za-z0-9._:-]{0,63}$/.test(value)) return undefined;
  return validatePluginPerformanceCode(value) ? value : "otherFailure";
}

export function enabledPluginPerformanceContext(
  operation: PluginPerformanceOperation,
  providerId?: string,
  attemptId?: string,
  epochReference?: string,
): PluginPerformanceContext | undefined {
  if (DEV_DIAGNOSTICS) {
    return developmentPluginPerformanceContext(pluginPerformanceLog, devStatusStore,
      operation, providerId, attemptId, epochReference);
  }
  if (!pluginPerformanceLog.enabled) return undefined;
  const epoch = pluginPerformanceLog.enabledEpoch;
  const live = () => pluginPerformanceLog.enabled && pluginPerformanceLog.enabledEpoch === epoch;
  return {
    log: {
      record: (value, at) => live() && pluginPerformanceLog.record(value, at),
      dropRecords(count: number): void { if (live()) pluginPerformanceLog.dropRecords(count); },
      skipEntries(count: number): void { if (live()) pluginPerformanceLog.skipEntries(count); },
    },
    operation, providerId, attemptId, epochReference, samplerLive: live,
    lifetimeSignal: pluginPerformanceLog.lifetimeSignal, captureStartedAtMs: pluginPerformanceLog.enabledSinceMs,
  };
}

/** What development diagnostics receive besides the V1 log; never a Job's state. */
export interface PluginPerformanceDevelopmentSink {
  observe(attempt: DevelopmentPerformanceAttempt, record: PluginPerformanceRecord): void;
  workerTiming(attempt: DevelopmentPerformanceAttempt, operation: PluginPerformanceOperation, timing: FormatJobWorkerTiming): void;
}

let developmentContexts = 0;

/**
 * A development build's context: every observation goes to the V1 log, which
 * keeps it only while explicitly enabled and exactly as it would otherwise,
 * and to `sink`, which receives it whether or not the log is enabled.
 * Contexts of one attempt share its attempt identity; one without an attempt
 * identity is its own attempt.
 */
export function developmentPluginPerformanceContext(
  log: PluginPerformanceLog,
  sink: PluginPerformanceDevelopmentSink,
  operation: PluginPerformanceOperation,
  providerId?: string,
  attemptId?: string,
  epochReference?: string,
): PluginPerformanceContext {
  const epoch = log.enabledEpoch;
  const live = () => log.enabled && log.enabledEpoch === epoch;
  const sequence = ++developmentContexts;
  const attempt = Object.freeze({ key: attemptId ?? `context.${sequence}`, sequence });
  return {
    log: {
      dropRecords(count: number): void { if (live()) log.dropRecords(count); },
      skipEntries(count: number): void { if (live()) log.skipEntries(count); },
      record(value: unknown, at?: number): boolean {
        const kept = live() && log.record(value, at);
        try {
          if (validRecord(value)) sink.observe(attempt, value);
        } catch {
          // Development diagnostics cannot change the V1 log or the Job.
        }
        return kept;
      },
    },
    operation,
    providerId,
    attemptId,
    epochReference,
    workerTiming(timing: FormatJobWorkerTiming): void {
      try { sink.workerTiming(attempt, operation, timing); } catch { /* diagnostics only */ }
    },
    sampleJobFrames: log.enabled, samplerLive: live, presentationLive: () => true,
    lifetimeSignal: log.lifetimeSignal, captureStartedAtMs: log.enabledSinceMs,
  };
}

export function observePluginPerformance(
  context: PluginPerformanceContext | undefined,
  stage: PluginPerformanceStage,
  startedAt: number,
  values: { readonly jobId?: string; readonly bytes?: number; readonly calls?: number;
    readonly outcome?: PluginPerformanceOutcome; readonly safeCode?: string } = {},
): void {
  if (!context) return;
  const endedAt = pluginPerformanceNow(context);
  recordPluginPerformanceDuration(context, stage, endedAt - startedAt, values, endedAt);
}

/** Accepts only the same bounded allowlist as ordinary elapsed-time records. */
export function recordPluginPerformanceDuration(
  context: PluginPerformanceContext | undefined,
  stage: PluginPerformanceStage,
  durationMs: number,
  values: { readonly jobId?: string; readonly bytes?: number; readonly calls?: number;
    readonly outcome?: PluginPerformanceOutcome; readonly safeCode?: string } = {},
  observedAtMs?: number,
): void {
  if (!context) return;
  try {
    context.log.record({
      schemaVersion: PLUGIN_PERFORMANCE_SCHEMA,
      realm: "webview",
      operation: context.operation,
      stage,
      durationMs,
      ...(context.providerId === undefined ? {} : { providerId: context.providerId }),
      ...(context.epochReference === undefined ? {} : { epochReference: context.epochReference }),
      ...(context.attemptId === undefined ? {} : { attemptId: context.attemptId }),
      ...values,
    }, observedAtMs);
  } catch {
    // Diagnostics cannot change a Job's result or publication disposition.
  }
}

/** One mounted consumer shares its context throughout an enabled period. */
export class PluginPerformanceContextCache {
  #context: PluginPerformanceContext | undefined;
  #operation: PluginPerformanceOperation | undefined;
  #epoch: number | undefined;

  constructor(
    private readonly resolve: (operation: PluginPerformanceOperation) => PluginPerformanceContext | undefined
      = enabledPluginPerformanceContext,
    private readonly epoch: () => number = () => pluginPerformanceLog.enabledEpoch,
  ) {}

  get(operation: PluginPerformanceOperation): PluginPerformanceContext | undefined {
    const epoch = this.epoch();
    if (epoch !== this.#epoch || operation !== this.#operation) {
      this.#epoch = epoch;
      this.#operation = operation;
      this.#context = this.resolve(operation);
    }
    return this.#context;
  }
}
