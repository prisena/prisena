/**
 * Opt-in, bounded, data-free plugin timings. Each realm records only its own
 * monotonic durations; a later report correlates identities without comparing
 * absolute clocks between the WebView, native Host and Worker.
 */
export const PLUGIN_PERFORMANCE_SCHEMA = "prisena-plugin-performance-v1" as const;
export const MAX_PLUGIN_PERFORMANCE_RECORDS = 2048;
const MAX_DURATION_MS = 60 * 60 * 1000;
const MAX_OBSERVED_BYTES = 1024 * 1024 * 1024;
const MAX_OBSERVED_CALLS = 1_000_000;
const ID = /^[A-Za-z][A-Za-z0-9._:-]{0,95}$/;
const SAFE_CODE = /^[A-Za-z][A-Za-z0-9]{0,63}$/;
const allowedFields = new Set([
  "schemaVersion", "realm", "operation", "stage", "providerId", "attemptId",
  "jobId", "epochReference", "durationMs", "bytes", "calls", "outcome", "safeCode",
]);

export type PluginPerformanceRealm = "webview" | "nativeHost" | "worker";
export type PluginPerformanceOperation =
  | "job" | "open" | "metadataPreview" | "dataPreview" | "query" | "generate";
export type PluginPerformanceStage =
  | "dispatch" | "jobRead" | "firstJobReading" | "terminalObserved"
  | "resultBridge" | "jsonDecode" | "pluginDecode" | "ack" | "cancel"
  | "cancelControl" | "cancelDrain"
  | "statePublish" | "renderCommit" | "firstFrameOpportunity" | "renderProbeExpired"
  | "feedbackCommit" | "firstFeedbackFrame"
  | "cancelFeedbackCommit" | "firstCancelFeedbackFrame"
  | "frameApiSupport" | "frameGapMax"
  | "nativeDispatch" | "nativePoll" | "nativeFetch" | "nativeCancel"
  | "workerExecute" | "workerFinalize" | "truncated"
  | "retainedSessions" | "retainedLiveSessions" | "retainedFileTabs" | "retainedRunTabs" | "retainedLatestReferences" | "retainedLogicalRuns" | "retainedRunObjects" | "retainedPayloadObjects" | "retainedEncodedBytes" | "retainedUnknownBytes" | "retainedLiveLeases"
  | "controlReadTotal" | "controlWrittenTotal" | "bulkReadTotal" | "bulkWrittenTotal";
export type PluginPerformanceOutcome = "observed" | "failed" | "canceled";

export interface PluginPerformanceRecord {
  readonly schemaVersion: typeof PLUGIN_PERFORMANCE_SCHEMA;
  readonly realm: PluginPerformanceRealm;
  readonly operation: PluginPerformanceOperation;
  readonly stage: PluginPerformanceStage;
  readonly durationMs: number;
  readonly providerId?: string;
  readonly epochReference?: string;
  readonly attemptId?: string;
  readonly jobId?: string;
  readonly bytes?: number;
  readonly calls?: number;
  readonly outcome?: PluginPerformanceOutcome;
  readonly safeCode?: string;
}

export interface PluginPerformanceSnapshot {
  readonly schemaVersion: typeof PLUGIN_PERFORMANCE_SCHEMA;
  readonly dropped: number;
  readonly records: readonly PluginPerformanceRecord[];
}

const realms: ReadonlySet<string> = new Set(["webview", "nativeHost", "worker"]);
const operations: ReadonlySet<string> = new Set([
  "job", "open", "metadataPreview", "dataPreview", "query", "generate",
]);
const stages: ReadonlySet<string> = new Set([
  "dispatch", "jobRead", "firstJobReading", "terminalObserved",
  "resultBridge", "jsonDecode", "pluginDecode", "ack", "cancel",
  "cancelControl", "cancelDrain",
  "statePublish", "renderCommit", "firstFrameOpportunity", "renderProbeExpired",
  "feedbackCommit", "firstFeedbackFrame",
  "cancelFeedbackCommit", "firstCancelFeedbackFrame",
  "frameApiSupport", "frameGapMax",
  "nativeDispatch", "nativePoll", "nativeFetch", "nativeCancel", "truncated",
  "workerExecute", "workerFinalize",
  "retainedSessions", "retainedLiveSessions", "retainedFileTabs", "retainedRunTabs", "retainedLatestReferences", "retainedLogicalRuns", "retainedRunObjects", "retainedPayloadObjects", "retainedEncodedBytes", "retainedUnknownBytes", "retainedLiveLeases",
  "controlReadTotal", "controlWrittenTotal", "bulkReadTotal", "bulkWrittenTotal",
]);
const outcomes: ReadonlySet<string> = new Set(["observed", "failed", "canceled"]);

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
      || (typeof record.safeCode === "string" && SAFE_CODE.test(record.safeCode)));
}

/** No source path, SQL text, payload, raw error or arbitrary label is accepted. */
export class PluginPerformanceLog {
  readonly #capacity: number;
  #enabled = false;
  #records: PluginPerformanceRecord[] = [];
  #dropped = 0;

  constructor(capacity = 1024) {
    if (!Number.isSafeInteger(capacity) || capacity < 1
      || capacity > MAX_PLUGIN_PERFORMANCE_RECORDS) {
      throw new Error("Plugin performance capacity is invalid");
    }
    this.#capacity = capacity;
  }

  get enabled(): boolean { return this.#enabled; }

  setEnabled(enabled: boolean): void {
    this.#enabled = enabled;
    if (!enabled) this.clear();
  }

  record(value: unknown): boolean {
    if (!this.#enabled || !validRecord(value)) return false;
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
      this.#dropped += 1;
    }
    this.#records.push(retained);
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
    this.#dropped = 0;
  }
}

export interface PluginPerformanceContext {
  readonly log: Pick<PluginPerformanceLog, "record">;
  readonly operation: PluginPerformanceOperation;
  readonly providerId?: string;
  readonly epochReference?: string;
  readonly attemptId?: string;
  readonly now?: () => number;
}

/** The default is off. P02's native opt-in/collection is a separate slice. */
export const pluginPerformanceLog = new PluginPerformanceLog();

export function pluginPerformanceNow(context?: PluginPerformanceContext): number {
  return context ? context.now?.() ?? performance.now() : 0;
}

export function safePluginPerformanceCode(value: unknown): string | undefined {
  return typeof value === "string" && SAFE_CODE.test(value) ? value : undefined;
}

export function enabledPluginPerformanceContext(
  operation: PluginPerformanceOperation,
  providerId?: string,
  attemptId?: string,
  epochReference?: string,
): PluginPerformanceContext | undefined {
  return pluginPerformanceLog.enabled
    ? { log: pluginPerformanceLog, operation, providerId, attemptId, epochReference }
    : undefined;
}

export function observePluginPerformance(
  context: PluginPerformanceContext | undefined,
  stage: PluginPerformanceStage,
  startedAt: number,
  values: { readonly jobId?: string; readonly bytes?: number; readonly calls?: number;
    readonly outcome?: PluginPerformanceOutcome; readonly safeCode?: string } = {},
): void {
  if (!context) return;
  recordPluginPerformanceDuration(context, stage,
    pluginPerformanceNow(context) - startedAt, values);
}

/** Accepts only the same bounded allowlist as ordinary elapsed-time records. */
export function recordPluginPerformanceDuration(
  context: PluginPerformanceContext | undefined,
  stage: PluginPerformanceStage,
  durationMs: number,
  values: { readonly jobId?: string; readonly bytes?: number; readonly calls?: number;
    readonly outcome?: PluginPerformanceOutcome; readonly safeCode?: string } = {},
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
    });
  } catch {
    // Diagnostics cannot change a Job's result or publication disposition.
  }
}
