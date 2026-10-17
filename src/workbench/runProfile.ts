import type {
  PlanArtifact,
  PlanProjection,
  QueryRun,
  QueryRunExecution,
} from "../types";

/**
 * What a Run's Profile view reads (ADR-0182 decision 2), behind this one
 * boundary.
 *
 * Interim: the complete metric evidence of ADR-0181 is not yet delivered to
 * the WebView, so Profile reads the bounded capture the Run's Results header
 * already carries — the metrics each operator of the executed plan phase
 * reported, at most 64 an operator, and every shortfall located on the
 * operator it cut. These are the captured observations, never a complete
 * account: nothing here counts what was not captured. When the Run Evidence
 * segment is delivered, this module and the Profile view change and nothing
 * else does.
 */
export type RunProfileReading =
  | { readonly status: "available"; readonly source: RunProfileSource }
  /** The Run was made with metrics off: it kept no runtime metrics. */
  | { readonly status: "off" }
  /** Metrics were collected, but no operator of a retained phase reported one. */
  | { readonly status: "none" }
  /** The Run delivered no evidence: it is queued, running, failed or canceled. */
  | { readonly status: "notDelivered" };

/** The interim source: one plan phase's operators and the metrics they carried. */
export interface RunProfileSource {
  readonly kind: "boundedPlanMetrics";
  /** The phase whose operators reported the metrics: the executed plan. */
  readonly artifact: PlanArtifact;
  readonly projection: PlanProjection;
  /** Operators the projection drew. */
  readonly operatorCount: number;
  /** Captured metric observations across them, as delivered. */
  readonly observationCount: number;
}

/** The Profile one Run offers: what its view reads, or why it has nothing to read. */
export function runProfileReading(
  execution: Pick<QueryRunExecution, "input">,
  run: QueryRun | null,
): RunProfileReading {
  if (run === null) return NOT_DELIVERED;
  const source = runProfileSource(run);
  if (source !== null) return availableReading(source);
  return execution.input.captureProfile.runtimeMetrics === "off" ? OFF : NONE;
}

/**
 * The metrics one delivered Run's Profile reads, or `null` when no operator
 * reported one. One source per immutable Run, so a Tab's counts and its view
 * agree and projections stay referentially equal.
 */
export function runProfileSource(run: QueryRun): RunProfileSource | null {
  if (sources.has(run)) return sources.get(run) ?? null;
  const source = readSource(run);
  sources.set(run, source);
  return source;
}

const sources = new WeakMap<QueryRun, RunProfileSource | null>();
const availableReadings = new WeakMap<RunProfileSource, RunProfileReading>();
const NOT_DELIVERED: RunProfileReading = Object.freeze({ status: "notDelivered" });
const OFF: RunProfileReading = Object.freeze({ status: "off" });
const NONE: RunProfileReading = Object.freeze({ status: "none" });

function availableReading(source: RunProfileSource): RunProfileReading {
  let reading = availableReadings.get(source);
  if (!reading) availableReadings.set(source, reading = Object.freeze({ status: "available", source }));
  return reading;
}

function readSource(run: QueryRun): RunProfileSource | null {
  const candidates = [...run.planEvidence.artifacts]
    .sort((left, right) => right.phase.order - left.phase.order)
    .flatMap((artifact) => {
      const projection = operatorGraph(artifact);
      return projection ? [{ artifact, projection }] : [];
    })
    .filter(({ projection }) => projection.nodes.some((node) => node.metrics.length > 0));
  // The phase that ran reports the runtime metrics; any other phase with
  // metrics stands in only where the engine named no executed phase.
  const chosen = candidates.find(({ artifact }) => artifact.phase.nativeId === "physical.executed")
    ?? candidates.find(({ artifact }) => artifact.executionBinding === "sameExecutionInstance")
    ?? candidates[0];
  if (!chosen) return null;
  return Object.freeze({
    kind: "boundedPlanMetrics",
    artifact: chosen.artifact,
    projection: chosen.projection,
    operatorCount: chosen.projection.nodes.length,
    observationCount: chosen.projection.nodes.reduce((total, node) => total + node.metrics.length, 0),
  });
}

/** The artifact's own operator graph, as the Plan views read it. */
function operatorGraph(artifact: PlanArtifact): PlanProjection | null {
  return artifact.projections.find((projection) => projection.schema.name === "prisena.operator-graph"
    && projection.schema.version === 1 && projection.derivedFrom === artifact.artifactId) ?? null;
}
