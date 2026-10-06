import type {
  FormatJobWorkerTiming,
  PluginPerformanceOperation,
  PluginPerformanceOutcome,
  PluginPerformanceRecord,
  PluginPerformanceStage,
} from "../generated/wire/types";
import type { PluginPerformanceDevelopmentSink } from "../api/pluginPerformance";

/** Attempts kept per operation; an older one is forgotten. */
export const DEV_STATUS_ATTEMPTS_PER_OPERATION = 4;
/** Forgotten attempts remembered, so a late stage of one cannot return as the newest. */
const FORGOTTEN_ATTEMPTS = 32;

/**
 * What one attempt's existing stages measured, each on its own realm's clock
 * and with the V1 meaning of its stage. An absent field was not measured.
 */
export interface DevAttemptReading {
  readonly operation: PluginPerformanceOperation;
  /** When the attempt was first measured, in order across operations. */
  readonly sequence: number;
  /** How the Job ended, as the WebView observed it. */
  readonly outcome?: PluginPerformanceOutcome;
  /** `terminalObserved`: WebView dispatch to the terminal Job reading. */
  readonly terminalMs?: number;
  /** `resultBridge`: the result fetch round trip. */
  readonly bridgeMs?: number;
  /** `jsonDecode`: parsing a JSON result payload. */
  readonly parseMs?: number;
  /** `pluginDecode`: the producing plugin's decoder, validation included. */
  readonly decodeMs?: number;
  /** `statePublish`: the reducer's synchronous admission. */
  readonly publishMs?: number;
  /** `renderCommit`: to the real content's React commit (from Query start, or from publication). */
  readonly commitMs?: number;
  /** `firstFrameOpportunity`: to the second visible animation frame after that commit. */
  readonly frameMs?: number;
  /** The private result's size: the Worker's count, else the parsed payload's. */
  readonly resultBytes?: number;
  /** The Worker's own timing, forwarded on the terminal Job event. */
  readonly worker?: FormatJobWorkerTiming;
}

type MeasuredField = "terminalMs" | "bridgeMs" | "parseMs" | "decodeMs" | "publishMs" | "commitMs" | "frameMs";

const STAGE_FIELDS: Partial<Record<PluginPerformanceStage, MeasuredField>> = {
  terminalObserved: "terminalMs",
  resultBridge: "bridgeMs",
  jsonDecode: "parseMs",
  pluginDecode: "decodeMs",
  statePublish: "publishMs",
  renderCommit: "commitMs",
  firstFrameOpportunity: "frameMs",
};

export interface DevStatusSnapshot {
  /** Each operation's latest attempt, the most recently measured first. */
  readonly latest: readonly DevAttemptReading[];
}

interface RetainedAttempt {
  readonly key: string;
  reading: DevAttemptReading;
}

const EMPTY: DevStatusSnapshot = Object.freeze({ latest: Object.freeze([]) });

/**
 * The development line's memory: per operation, the last few attempts' stage
 * durations and Worker timing, keyed by the attempt their contexts share.
 * It holds numbers only — no identity leaves it, and nothing is persisted.
 */
export class DevStatusStore implements PluginPerformanceDevelopmentSink {
  #attempts: RetainedAttempt[] = [];
  #forgotten: string[] = [];
  #sequence = 0;
  #snapshot: DevStatusSnapshot = EMPTY;
  readonly #listeners = new Set<() => void>();

  observe(attemptKey: string, record: PluginPerformanceRecord): void {
    const field = STAGE_FIELDS[record.stage];
    if (field === undefined) return;
    this.#update(record.operation, attemptKey, (reading) => ({
      ...reading,
      [field]: record.durationMs,
      ...(field === "terminalMs" && record.outcome !== undefined ? { outcome: record.outcome } : {}),
      ...(field === "parseMs" && record.bytes !== undefined && reading.resultBytes === undefined
        ? { resultBytes: record.bytes } : {}),
    }));
  }

  workerTiming(attemptKey: string, operation: PluginPerformanceOperation, timing: FormatJobWorkerTiming): void {
    this.#update(operation, attemptKey, (reading) => ({
      ...reading,
      worker: Object.freeze({ ...timing }),
      ...(timing.privateResultBytes === undefined ? {} : { resultBytes: timing.privateResultBytes }),
    }));
  }

  readonly subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener);
    return () => { this.#listeners.delete(listener); };
  };

  readonly getSnapshot = (): DevStatusSnapshot => this.#snapshot;

  #update(
    operation: PluginPerformanceOperation,
    key: string,
    change: (reading: DevAttemptReading) => DevAttemptReading,
  ): void {
    const retained = this.#attempts.find((attempt) => attempt.reading.operation === operation && attempt.key === key);
    if (retained) {
      retained.reading = Object.freeze(change(retained.reading));
    } else {
      if (this.#forgotten.includes(forgottenKey(operation, key))) return;
      this.#attempts.push({ key, reading: Object.freeze(change({ operation, sequence: ++this.#sequence })) });
      const sameOperation = this.#attempts.filter((attempt) => attempt.reading.operation === operation);
      if (sameOperation.length > DEV_STATUS_ATTEMPTS_PER_OPERATION) {
        const oldest = sameOperation.reduce((first, attempt) =>
          attempt.reading.sequence < first.reading.sequence ? attempt : first);
        this.#attempts = this.#attempts.filter((attempt) => attempt !== oldest);
        this.#forgotten = [...this.#forgotten, forgottenKey(operation, oldest.key)].slice(-FORGOTTEN_ATTEMPTS);
      }
    }
    const latest = new Map<PluginPerformanceOperation, DevAttemptReading>();
    for (const { reading } of this.#attempts) {
      const current = latest.get(reading.operation);
      if (!current || reading.sequence > current.sequence) latest.set(reading.operation, reading);
    }
    this.#snapshot = Object.freeze({
      latest: Object.freeze([...latest.values()].sort((left, right) => right.sequence - left.sequence)),
    });
    for (const listener of [...this.#listeners]) {
      try { listener(); } catch { /* A failed subscriber cannot affect the measured work. */ }
    }
  }
}

function forgottenKey(operation: PluginPerformanceOperation, key: string): string {
  return `${operation}\u0000${key}`;
}

/** This realm's development line store. */
export const devStatusStore = /* @__PURE__ */ new DevStatusStore();
