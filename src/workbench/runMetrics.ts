import type {
  ObservedValue,
  PlanArtifact,
  PlanProjection,
  PlanProjectionNode,
  RatioMergeStrategy,
  RunEvidence,
  RunEvidenceObservation,
  RunEvidenceOperator,
  RunEvidenceSummary,
  RunMetricsEvidence,
  SummaryValue,
} from "../types";

/**
 * How a Run's pages read its metrics (ADR-0181 decisions 6–8): one index per
 * delivered Run Evidence, and the readers of one value. Pure, React-free and
 * cached by the immutable evidence it reads, so a closed Run Tab's evidence
 * is released with it.
 *
 * The index groups the segment's records as the Worker wrote them: every
 * Operator Instance of the executed graph (pre-order, `operators[n].instance
 * === n`), its Metric Observations in MetricsSet order — repeats of a name,
 * partition and labels each kept — and its Metric Summaries, merged by the
 * Worker with the engine's own rule. Nothing here merges, ranks or derives a
 * figure; a quantity is read only from a count, gauge or time, as a BigInt.
 */

/** A metrics value of either record: an observation's, or a summary's. */
export type MetricValue = ObservedValue | SummaryValue;
export type MetricVariant = ObservedValue["variant"];

/** One Run's metrics, indexed by Operator Instance. */
export interface RunMetricsIndex {
  readonly evidence: RunMetricsEvidence;
  readonly operatorCount: number;
  readonly observationCount: number;
  readonly summaryCount: number;
  /** The instance numbered `instance`, when the segment holds one. */
  operator(instance: number): RunEvidenceOperator | undefined;
  /** Its observations, in its MetricsSet's order. */
  observations(instance: number): readonly RunEvidenceObservation[];
  /** Its engine summaries, in the segment's order. */
  summaries(instance: number): readonly RunEvidenceSummary[];
  /** The summary an observation's name and variant merged into; `null` for Custom. */
  summaryOf(observation: RunEvidenceObservation): RunEvidenceSummary | null;
  /** The observations one summary merged, by position, ascending. */
  sourcesOf(summary: RunEvidenceSummary): readonly RunEvidenceObservation[];
}

const EMPTY: readonly never[] = Object.freeze([]);
const indexes = new WeakMap<RunMetricsEvidence, RunMetricsIndex>();

function summaryKey(instance: number, name: string, variant: string): string {
  return JSON.stringify([instance, name, variant]);
}

/** The index of one Run's metrics, built once per evidence. */
export function runMetricsIndex(evidence: RunMetricsEvidence): RunMetricsIndex {
  const cached = indexes.get(evidence);
  if (cached) return cached;
  const byInstance = evidence.operators.map(() => [] as RunEvidenceObservation[]);
  for (const observation of evidence.observations) byInstance[observation.instance]?.push(observation);
  const summariesByInstance = evidence.operators.map(() => [] as RunEvidenceSummary[]);
  const summaryByKey = new Map<string, RunEvidenceSummary>();
  for (const summary of evidence.summaries) {
    summariesByInstance[summary.instance]?.push(summary);
    summaryByKey.set(summaryKey(summary.instance, summary.name, summary.value.variant), summary);
  }
  for (const list of [...byInstance, ...summariesByInstance]) Object.freeze(list);
  const index: RunMetricsIndex = Object.freeze({
    evidence,
    operatorCount: evidence.operators.length,
    observationCount: evidence.observations.length,
    summaryCount: evidence.summaries.length,
    operator: (instance: number) => evidence.operators[instance],
    observations: (instance: number) => byInstance[instance] ?? EMPTY,
    summaries: (instance: number) => summariesByInstance[instance] ?? EMPTY,
    summaryOf: (observation: RunEvidenceObservation) => observation.value.variant === "custom" ? null
      : summaryByKey.get(summaryKey(observation.instance, observation.name, observation.value.variant)) ?? null,
    sourcesOf: (summary: RunEvidenceSummary) => {
      const observations = byInstance[summary.instance] ?? EMPTY;
      return summary.sources.flatMap((position) => observations[position] ?? []);
    },
  });
  indexes.set(evidence, index);
  return index;
}

/**
 * The metrics one plan phase's nodes read: only the Executed phase, drawn by
 * the instance that ran, of a Run whose capture kept its metrics (ADR-0180
 * decision 12). Every other phase, and a Run without kept metrics, reads none.
 */
export function artifactMetrics(evidence: RunEvidence | null, artifact: PlanArtifact): RunMetricsIndex | null {
  if (evidence?.metrics == null || artifact.executionBinding !== "sameExecutionInstance"
    || artifact.phase.nativeId !== "physical.executed") return null;
  return runMetricsIndex(evidence.metrics);
}

/** The Operator Instance an Executed projection node draws; `null` for any other node. */
export function nodeInstance(node: PlanProjectionNode): number | null {
  return node.operatorInstanceId ?? null;
}

export function nodeObservations(index: RunMetricsIndex | null, node: PlanProjectionNode): readonly RunEvidenceObservation[] {
  const instance = nodeInstance(node);
  return index === null || instance === null ? EMPTY : index.observations(instance);
}

export function nodeSummaries(index: RunMetricsIndex | null, node: PlanProjectionNode): readonly RunEvidenceSummary[] {
  const instance = nodeInstance(node);
  return index === null || instance === null ? EMPTY : index.summaries(instance);
}

const nodesByInstance = new WeakMap<PlanProjection, ReadonlyMap<number, readonly string[]>>();

/**
 * Every node of an Executed projection by the instance it draws, in plan
 * order: a shared instance is drawn once under each parent edge, and an
 * instance a cut projection did not draw has none.
 */
export function projectionNodesByInstance(projection: PlanProjection): ReadonlyMap<number, readonly string[]> {
  const cached = nodesByInstance.get(projection);
  if (cached) return cached;
  const map = new Map<number, string[]>();
  for (const node of projection.nodes) {
    const instance = nodeInstance(node);
    if (instance === null) continue;
    const nodes = map.get(instance);
    if (nodes) nodes.push(node.id);
    else map.set(instance, [node.id]);
  }
  for (const nodes of map.values()) Object.freeze(nodes);
  nodesByInstance.set(projection, map);
  return map;
}

/**
 * The unit a value's variant states (DataFusion 55.1.0 `MetricValue`): rows,
 * bytes, a count, a dimensionless gauge, nanoseconds, a timestamp, the three
 * pruning parts, a ratio, or the native display of a Custom metric.
 */
export type MetricUnit = "rows" | "bytes" | "count" | "gauge" | "nanoseconds" | "timestamp" | "pruning" | "ratio" | "native";

const UNITS = {
  outputRows: "rows",
  spillCount: "count",
  spilledBytes: "bytes",
  outputBytes: "bytes",
  outputBatches: "count",
  spilledRows: "rows",
  count: "count",
  currentMemoryUsage: "bytes",
  gauge: "gauge",
  peakMemoryUsage: "bytes",
  elapsedCompute: "nanoseconds",
  time: "nanoseconds",
  startTimestamp: "timestamp",
  endTimestamp: "timestamp",
  pruningMetrics: "pruning",
  ratio: "ratio",
  custom: "native",
} as const satisfies Record<MetricVariant, MetricUnit>;

export function metricUnit(value: MetricValue): MetricUnit {
  return UNITS[value.variant];
}

/** A value read as a quantity: a count, a gauge, or a time in nanoseconds. */
export type MetricQuantityKind = "count" | "gauge" | "time";

export function metricQuantityKind(value: MetricValue): MetricQuantityKind | null {
  if ("count" in value) return "count";
  if ("gauge" in value) return "gauge";
  if ("nanos" in value) return "time";
  return null;
}

/** A value's exact decimal digits when it is a count, gauge or time; never through a JavaScript number. */
function quantityDigits(value: MetricValue): string | null {
  if ("count" in value) return value.count;
  if ("gauge" in value) return value.gauge;
  if ("nanos" in value) return value.nanos;
  return null;
}

/**
 * The exact quantity of a count, gauge or time (nanoseconds), as a BigInt
 * for display arithmetic such as sums; `null` for every other variant. A
 * Time of zero stays a comparable 0 though it reads as not recorded.
 */
export function metricQuantity(value: MetricValue): bigint | null {
  const digits = quantityDigits(value);
  return digits === null ? null : BigInt(digits);
}

/**
 * Whether the engine recorded the value (ADR-0180 decision 13): a Time of
 * zero and a timestamp of `null` read as not recorded and keep their exact
 * value. Every other value is recorded, a Custom metric's display included.
 */
export function metricRecorded(value: MetricValue): boolean {
  if (value.variant === "time" || value.variant === "elapsedCompute") return value.nanos !== "0";
  if (value.variant === "startTimestamp" || value.variant === "endTimestamp") return value.timestamp !== null;
  return true;
}

/**
 * A value's exact form as the segment carries it: the decimal digits of a
 * count, gauge or time; a timestamp's RFC 3339 text (`null` when none was
 * recorded); a ratio's part and total; the three pruning parts; or nothing
 * for a Custom metric, whose native display is all the engine exposed.
 */
export type MetricExact =
  | { readonly kind: "decimal"; readonly digits: string }
  | { readonly kind: "timestamp"; readonly rfc3339: string | null }
  | {
      readonly kind: "ratio";
      readonly part: string;
      readonly total: string;
      readonly mergeStrategy: RatioMergeStrategy;
      readonly displayRawValues: boolean;
    }
  | { readonly kind: "pruning"; readonly pruned: string; readonly matched: string; readonly fullyMatched: string }
  | { readonly kind: "native" };

export function metricExact(value: MetricValue): MetricExact {
  const digits = quantityDigits(value);
  if (digits !== null) return { kind: "decimal", digits };
  switch (value.variant) {
    case "startTimestamp":
    case "endTimestamp":
      return { kind: "timestamp", rfc3339: value.timestamp };
    case "ratio":
      return {
        kind: "ratio", part: value.part, total: value.total,
        mergeStrategy: value.mergeStrategy, displayRawValues: value.displayRawValues,
      };
    case "pruningMetrics":
      return { kind: "pruning", pruned: value.pruned, matched: value.matched, fullyMatched: value.fullyMatched };
    default:
      return { kind: "native" };
  }
}

/**
 * One line of exact text for a value, language-neutral: the digits, the RFC
 * 3339 timestamp, `part/total`, or the pruning parts as `pruned/matched/
 * fullyMatched`; `null` for a timestamp never recorded and for Custom.
 */
export function metricExactText(value: MetricValue): string | null {
  const exact = metricExact(value);
  switch (exact.kind) {
    case "decimal": return exact.digits;
    case "timestamp": return exact.rfc3339;
    case "ratio": return `${exact.part}/${exact.total}`;
    case "pruning": return `${exact.pruned}/${exact.matched}/${exact.fullyMatched}`;
    case "native": return null;
  }
}

/** Whether only the engine's native display reads the value: a Custom metric, never summed. */
export function metricNativeOnly(value: MetricValue): boolean {
  return value.variant === "custom";
}

/** An observation's partition as the engine numbered it; `null` reads as all of its operator's partitions. */
export function observationPartition(observation: RunEvidenceObservation): number | null {
  return observation.partition ?? null;
}
