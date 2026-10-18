import type { ObservedValue, RunEvidenceObservation, RunMetricsEvidence, SummaryValue } from "../src/types";
import { planObservation, planOperator, planSummary } from "./planEvidenceFixtures";

/**
 * An illustrative Run's metrics for the Profile suites (#655): a join of two
 * inputs over one shared scan, its records shaped as a Run Evidence segment
 * delivers them. Test data only — every summary is stated as the Worker
 * would state it, and nothing in the Profile merges observations.
 */

type Spec = { name: string; value: ObservedValue; partition?: number; labels?: [string, string][]; nativeDisplay?: string };

function observations(instance: number, specs: readonly Spec[]): RunEvidenceObservation[] {
  return specs.map((spec, position) => planObservation({
    instance, position, name: spec.name, value: spec.value,
    labels: (spec.labels ?? []).map(([name, value]) => ({ name, value })),
    ...(spec.partition === undefined ? {} : { partition: spec.partition }),
    ...(spec.nativeDisplay === undefined ? {} : { nativeDisplay: spec.nativeDisplay }),
  }));
}

const time = (nanos: string): ObservedValue => ({ variant: "time", nanos });
const elapsed = (nanos: string): ObservedValue => ({ variant: "elapsedCompute", nanos });
const rows = (count: string): ObservedValue => ({ variant: "outputRows", count });

/**
 * A join of two inputs over one shared scan: HashJoinExec #0 over
 * RepartitionExec #1 and FilterExec #2, both reading DataSourceExec #3.
 */
export const join = observations(0, [
  { name: "elapsed_compute", value: elapsed("300"), partition: 0 },
  { name: "elapsed_compute", value: elapsed("700"), partition: 1 },
  { name: "output_rows", value: rows("5"), partition: 0 },
  { name: "output_rows", value: rows("7"), partition: 1 },
  { name: "join_state", value: { variant: "custom" }, partition: 0, nativeDisplay: "Ready(probe)" },
]);
export const repartition = observations(1, [
  { name: "elapsed_compute", value: elapsed("0"), partition: 0 },
  { name: "elapsed_compute", value: elapsed("100"), partition: 1 },
  { name: "send_time", value: time("10"), partition: 0, labels: [["outputPartition", "0"]] },
  { name: "send_time", value: time("20"), partition: 0, labels: [["outputPartition", "1"]] },
  { name: "send_time", value: time("30"), partition: 1, labels: [["outputPartition", "0"]] },
  { name: "send_time", value: time("0"), partition: 1, labels: [["outputPartition", "1"]] },
  { name: "output_rows", value: rows("4"), partition: 0 },
  { name: "output_rows", value: rows("4"), partition: 0 },
  { name: "output_rows", value: rows("6"), partition: 1 },
]);
export const filter = observations(2, [
  { name: "elapsed_compute", value: elapsed("9007199254740993") },
  { name: "output_rows", value: rows("18446744073709551615"), partition: 0 },
  { name: "output_rows", value: rows("18446744073709551614"), partition: 1 },
  { name: "spill_count", value: { variant: "spillCount", count: "0" }, partition: 0 },
  { name: "spill_count", value: { variant: "spillCount", count: "0" }, partition: 1 },
]);
export const scan = observations(3, [
  { name: "start_timestamp", value: { variant: "startTimestamp", timestamp: "2026-10-18T01:02:03.000000004Z" }, partition: 0 },
  { name: "start_timestamp", value: { variant: "startTimestamp", timestamp: null }, partition: 1 },
  { name: "scan_efficiency_ratio", value: { variant: "ratio", part: "1", total: "3", mergeStrategy: "addPartAddTotal", displayRawValues: true },
    labels: [["filename", "a.parquet"]] },
  { name: "row_groups_pruned", value: { variant: "pruningMetrics", pruned: "2", matched: "10", fullyMatched: "0" },
    labels: [["filename", "a.parquet"]] },
]);

function summary(source: readonly RunEvidenceObservation[], positions: number[], value: SummaryValue) {
  return planSummary(source[positions[0]!]!, positions.map((position) => source[position]!), value);
}

export const metrics: RunMetricsEvidence = Object.freeze({
  operators: [
    planOperator({ instance: 0, nativeKind: "HashJoinExec", nativeLabel: "HashJoinExec: mode=Partitioned\n", outputPartitions: "2",
      observations: join.length, parents: [] }),
    planOperator({ instance: 1, nativeKind: "RepartitionExec", nativeLabel: "RepartitionExec: partitioning=Hash([a@0], 2)\n",
      outputPartitions: "2", observations: repartition.length, parents: [{ parent: 0, input: 0 }] }),
    planOperator({ instance: 2, nativeKind: "FilterExec", nativeLabel: "FilterExec: a@0 > 1\n", outputPartitions: "2",
      observations: filter.length, parents: [{ parent: 0, input: 1 }] }),
    planOperator({ instance: 3, nativeKind: "DataSourceExec", nativeLabel: "DataSourceExec: file_groups={2 groups}\n",
      outputPartitions: "2", observations: scan.length, parents: [{ parent: 1, input: 0 }, { parent: 2, input: 0 }] }),
  ],
  observations: [...join, ...repartition, ...filter, ...scan],
  summaries: [
    summary(join, [0, 1], { variant: "elapsedCompute", nanos: "1000" }),
    summary(join, [2, 3], { variant: "outputRows", count: "12" }),
    // The engine adds at least one nanosecond per source: [0, 100] is 101.
    summary(repartition, [0, 1], { variant: "elapsedCompute", nanos: "101" }),
    summary(repartition, [2, 3, 4, 5], { variant: "time", nanos: "61" }),
    summary(repartition, [6, 7, 8], { variant: "outputRows", count: "14" }),
    summary(filter, [0], { variant: "elapsedCompute", nanos: "9007199254740993" }),
    summary(filter, [1, 2], { variant: "outputRows", count: "36893488147419103229" }),
    summary(filter, [3, 4], { variant: "spillCount", count: "0" }),
    summary(scan, [0, 1], { variant: "startTimestamp", timestamp: "2026-10-18T01:02:03.000000004Z" }),
    summary(scan, [2], { variant: "ratio", part: "1", total: "3", mergeStrategy: "addPartAddTotal", displayRawValues: true }),
    summary(scan, [3], { variant: "pruningMetrics", pruned: "2", matched: "10", fullyMatched: "0" }),
  ],
});


/**
 * A Run whose exchange reads one input partition (#655 D3): its `send_time`
 * is labelled by `outputPartition` on that one partition — heat cells of one
 * row, no strip — and its repeated `output_rows` labels nothing. The scan's
 * `scan_efficiency_ratio` merges as DataFusion 55.1.0's Parquet scan declares
 * it, parts summed and the total set: 2/8 and 3/10 read 5/10.
 */
export const exchange = observations(0, [
  { name: "elapsed_compute", value: elapsed("500"), partition: 0 },
  { name: "send_time", value: time("40"), partition: 0, labels: [["outputPartition", "0"]] },
  { name: "send_time", value: time("25"), partition: 0, labels: [["outputPartition", "1"]] },
  { name: "send_time", value: time("70"), partition: 0, labels: [["outputPartition", "2"]] },
  { name: "output_rows", value: rows("3"), partition: 0 },
  { name: "output_rows", value: rows("3"), partition: 0 },
]);
export const exchangeScan = observations(1, [
  { name: "scan_efficiency_ratio", value: { variant: "ratio", part: "2", total: "8", mergeStrategy: "addPartSetTotal", displayRawValues: true },
    partition: 0, labels: [["filename", "a.parquet"]], nativeDisplay: "25% (2/8)" },
  { name: "scan_efficiency_ratio", value: { variant: "ratio", part: "3", total: "10", mergeStrategy: "addPartSetTotal", displayRawValues: true },
    partition: 0, labels: [["filename", "b.parquet"]], nativeDisplay: "30% (3/10)" },
]);

export const onePartitionMetrics: RunMetricsEvidence = Object.freeze({
  operators: [
    planOperator({ instance: 0, nativeKind: "RepartitionExec", nativeLabel: "RepartitionExec: partitioning=Hash([a@0], 3), input_partitions=1\n",
      outputPartitions: "3", observations: exchange.length, parents: [] }),
    planOperator({ instance: 1, nativeKind: "DataSourceExec", nativeLabel: "DataSourceExec: file_groups={1 group}\n",
      outputPartitions: "1", observations: exchangeScan.length, parents: [{ parent: 0, input: 0 }] }),
  ],
  observations: [...exchange, ...exchangeScan],
  summaries: [
    summary(exchange, [0], { variant: "elapsedCompute", nanos: "500" }),
    summary(exchange, [1, 2, 3], { variant: "time", nanos: "135" }),
    summary(exchange, [4, 5], { variant: "outputRows", count: "6" }),
    summary(exchangeScan, [0, 1], { variant: "ratio", part: "5", total: "10", mergeStrategy: "addPartSetTotal", displayRawValues: true }),
  ],
});

/** One `send_time` observation of a synthetic exchange: its partition, its ordered labels, its time. */
export interface SendTimeSpec {
  readonly partition?: number;
  readonly labels: readonly (readonly [string, string])[];
  readonly nanos?: string;
}

/**
 * A synthetic exchange whose `send_time` observations are the ones a test
 * states — adversarial label names and values included — with the Worker's
 * one summary over all of them. Test data only: an example, not evidence.
 */
export function sendTimeRun(specs: readonly SendTimeSpec[]): RunMetricsEvidence {
  const own = observations(0, specs.map((spec, position) => ({
    name: "send_time",
    value: time(spec.nanos ?? String(position + 1)),
    labels: spec.labels.map(([name, value]) => [name, value] as [string, string]),
    ...(spec.partition === undefined ? {} : { partition: spec.partition }),
  })));
  const total = own.reduce((sum, observation) => sum + BigInt("nanos" in observation.value ? observation.value.nanos : "0"), 0n);
  const partitions = 1 + Math.max(0, ...specs.map((spec) => spec.partition ?? 0));
  return Object.freeze({
    operators: [planOperator({ instance: 0, nativeKind: "RepartitionExec", nativeLabel: "RepartitionExec: synthetic\n",
      outputPartitions: String(partitions), observations: own.length, parents: [] })],
    observations: own,
    summaries: [summary(own, own.map((_, position) => position), { variant: "time", nanos: String(total) })],
  });
}

/**
 * A wide, sparse labelled metric (#655 D3): `count` observations of
 * `send_time` over `partitions` partitions, each its own label value, so its
 * heat cells lay out `partitions` × `count` cells, nearly all of them empty;
 * the observation at `highest` is the highest. Synthetic, not evidence.
 */
export function wideSendTimeRun(count: number, partitions: number, highest: number): RunMetricsEvidence {
  return sendTimeRun(Array.from({ length: count }, (_, position) => ({
    partition: position % partitions,
    labels: [["outputPartition", String(position)]] as const,
    nanos: position === highest ? "90000000" : String(1 + (position % 97)),
  })));
}
