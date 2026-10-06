import type {
  FormatJobWorkerTiming,
  PluginPerformanceOperation,
  PluginPerformanceRecord,
  PluginPerformanceStage,
} from "../generated/wire/types";
import type { DevelopmentPerformanceAttempt, DevAttemptReading, DevStatusSnapshot } from "../types";
export type { DevAttemptReading, DevStatusSnapshot } from "../types";
import type { PluginPerformanceDevelopmentSink } from "../api/pluginPerformance";

/** Attempts kept per operation; an older one is forgotten. */
export const DEV_STATUS_ATTEMPTS_PER_OPERATION = 4;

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
  #snapshot: DevStatusSnapshot = EMPTY;
  readonly #listeners = new Set<() => void>();

  observe(attempt: DevelopmentPerformanceAttempt, record: PluginPerformanceRecord): void {
    const field = STAGE_FIELDS[record.stage];
    if (field === undefined) return;
    this.#update(record.operation, attempt, field !== "publishMs" && field !== "commitMs" && field !== "frameMs", (reading) => ({
      ...reading,
      [field]: record.durationMs,
      ...(field === "terminalMs" && record.outcome !== undefined ? { outcome: record.outcome } : {}),
      ...(field === "parseMs" && record.bytes !== undefined && reading.resultBytes === undefined
        ? { resultBytes: record.bytes } : {}),
    }));
  }

  workerTiming(attempt: DevelopmentPerformanceAttempt, operation: PluginPerformanceOperation, timing: FormatJobWorkerTiming): void {
    this.#update(operation, attempt, true, (reading) => ({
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
    attempt: DevelopmentPerformanceAttempt,
    mayCreate: boolean,
    change: (reading: DevAttemptReading) => DevAttemptReading,
  ): void {
    const { key, sequence } = attempt;
    const retained = this.#attempts.find((attempt) => attempt.reading.operation === operation && attempt.key === key);
    if (retained) {
      retained.reading = Object.freeze(change(retained.reading));
    } else {
      const sameOperation = this.#attempts.filter((attempt) => attempt.reading.operation === operation);
      // A late publication context cannot resurrect a retired attempt. The
      // original Job context keeps its ordering token even after retirement.
      if (!mayCreate || (sameOperation.length >= DEV_STATUS_ATTEMPTS_PER_OPERATION
        && sequence <= Math.min(...sameOperation.map((entry) => entry.reading.sequence)))) return;
      this.#attempts.push({ key, reading: Object.freeze(change({ operation, sequence })) });
      sameOperation.push(this.#attempts[this.#attempts.length - 1]!);
      if (sameOperation.length > DEV_STATUS_ATTEMPTS_PER_OPERATION) {
        const oldest = sameOperation.reduce((first, attempt) =>
          attempt.reading.sequence < first.reading.sequence ? attempt : first);
        this.#attempts = this.#attempts.filter((attempt) => attempt !== oldest);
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

/** This realm's development line store. */
export const devStatusStore = /* @__PURE__ */ new DevStatusStore();
