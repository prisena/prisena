import type {
  QueryCaptureOutcomeV1,
  RunEvidence,
  RunEvidenceInterruption,
  RunMetricsEvidence,
} from "../types";

/**
 * What a Run's Profile view reads (ADR-0182 decision 2), behind this one
 * boundary: the metrics its Run Evidence segment delivered (ADR-0181) —
 * every Operator Instance of the executed graph, every Metric Observation
 * the engine exposed and the engine's Metric Summaries — and what became of
 * its capture. A complete capture is the rest state; an incomplete or
 * partial one is read with its reason; a capture not kept, or metrics off,
 * leaves nothing to read and says why.
 */
export type RunProfileReading =
  | { readonly status: "available"; readonly source: RunProfileSource }
  /** The Run was made with metrics off: it kept no runtime metrics. */
  | { readonly status: "off" }
  /**
   * The capture was collected but not kept: it exceeded a budget, failed to
   * freeze, the reader canceled it, or its delivery was interrupted.
   */
  | { readonly status: "notKept"; readonly capture: Extract<QueryCaptureOutcomeV1, { outcome: "notKept" }>;
      readonly interruption: RunEvidenceInterruption | null }
  /** The Run delivered no evidence: it is queued or running, or it left none. */
  | { readonly status: "notDelivered" };

/** What Profile reads of one Run: its metrics, and how they were captured. */
export interface RunProfileSource {
  readonly kind: "runEvidence";
  readonly metrics: RunMetricsEvidence;
  /** Complete, or incomplete or partial with its reason. */
  readonly capture: Extract<QueryCaptureOutcomeV1, { outcome: "complete" | "incomplete" | "partial" }>;
  readonly operatorCount: number;
  readonly observationCount: number;
}

/**
 * The Profile one Run offers: what its view reads, or why it has nothing to
 * read. One reading per immutable evidence, so a Tab's counts and its view
 * agree and projections stay referentially equal.
 */
export function runProfileReading(evidence: RunEvidence | null): RunProfileReading {
  if (evidence === null) return NOT_DELIVERED;
  let reading = readings.get(evidence);
  if (!reading) {
    reading = readingOf(evidence);
    readings.set(evidence, reading);
  }
  return reading;
}

/** The metrics one Run's Profile reads, or `null` when it kept none. */
export function runProfileSource(evidence: RunEvidence | null): RunProfileSource | null {
  const reading = runProfileReading(evidence);
  return reading.status === "available" ? reading.source : null;
}

const readings = new WeakMap<RunEvidence, RunProfileReading>();
const NOT_DELIVERED: RunProfileReading = Object.freeze({ status: "notDelivered" });
const OFF: RunProfileReading = Object.freeze({ status: "off" });

function readingOf(evidence: RunEvidence): RunProfileReading {
  const capture = evidence.capture;
  switch (capture.outcome) {
    case "notCollected":
      return OFF;
    case "notKept":
      return Object.freeze({ status: "notKept", capture, interruption: evidence.interruption });
    default: {
      const metrics = evidence.metrics;
      // The reader delivers a kept capture's records whole or states notKept.
      if (metrics === null) return NOT_DELIVERED;
      return Object.freeze({
        status: "available",
        source: Object.freeze({
          kind: "runEvidence",
          metrics,
          capture,
          operatorCount: metrics.operators.length,
          observationCount: metrics.observations.length,
        }),
      });
    }
  }
}
