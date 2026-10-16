// PROTOTYPE / THROWAWAY (issue #655). The complete metric evidence of one Run
// as the decisions of #653 and #654 describe it: operator instances of the
// executed graph, every observation in the engine's own order with its typed
// exact value, and the engine-defined summaries derived from them. Nothing
// here is product code; the shapes stand in for the wire types #656 writes.

export type MetricVariant =
  | "OutputRows" | "ElapsedCompute" | "SpillCount" | "SpilledBytes" | "SpilledRows"
  | "CurrentMemoryUsage" | "PeakMemoryUsage" | "Count" | "Gauge" | "Time"
  | "StartTimestamp" | "EndTimestamp" | "OutputBytes" | "OutputBatches"
  | "PruningMetrics" | "Ratio" | "Custom";

export type MetricType = "summary" | "dev";
export type MetricCategory = "rows" | "bytes" | "timing";
export type Label = readonly [name: string, value: string];

/** One value as the engine holds it; integers stay exact (`bigint`), never JS numbers. */
export type ObservationValue =
  | { kind: "count"; raw: bigint }
  | { kind: "gauge"; raw: bigint }
  | { kind: "time"; ns: bigint }
  | { kind: "timestamp"; iso: string | null }
  | { kind: "pruning"; pruned: bigint; matched: bigint; fully: bigint }
  | { kind: "ratio"; part: bigint; total: bigint }
  | { kind: "custom"; native: string };

export interface Observation {
  /** Position in the Run's observation list: a key inside this page only. */
  index: number;
  /** The operator instance of the executed graph (#654 Q6). */
  instance: number;
  /** Position in that instance's own MetricsSet. */
  ordinal: number;
  name: string;
  variant: MetricVariant;
  type: MetricType;
  category: MetricCategory | null;
  /** `null`: the operator's metric for all of its partitions. */
  partition: number | null;
  labels: readonly Label[];
  value: ObservationValue;
  /** The engine's own display of the value, as the Raw plan shows it. */
  display: string;
  /** Sample only: whether the digits are exact or rebuilt from the display. */
  exact: boolean;
  /** How many observations of this operator share this identity, and which one this is. */
  twins: number;
  twinRank: number;
}

export interface OperatorInstance {
  id: number;
  kind: string;
  detail: string;
  /** Depth under the first parent, for drawing. */
  depth: number;
  parents: number[];
  children: number[];
  partitions: number;
  observations: number[];
}

/** How the engine merges observations of one name (DataFusion's `MetricValue::aggregate`). */
export type MergeRule = "sum" | "earliest" | "latest" | "sumEach" | "ratio";

export interface Summary {
  key: string;
  instance: number;
  name: string;
  variant: MetricVariant;
  type: MetricType;
  rule: MergeRule;
  value: ObservationValue;
  observations: number[];
  /** Time-like summaries: observations with a recorded (non-zero) value. */
  recorded: number;
}

export interface RunFacts {
  number: number;
  sql: string;
  durationMs: number;
  rows: number;
  partitions: number;
}

export interface Results {
  columns: string[];
  types: string[];
  rows: string[][];
}

export interface RunEvidence {
  key: "small" | "large";
  /** What the sample is, in a line the page shows beside it. */
  sample: string;
  run: RunFacts;
  instances: OperatorInstance[];
  observations: Observation[];
  summaries: Summary[];
  summariesByInstance: Map<number, Summary[]>;
  /** Custom metrics of an instance: native display only, never summed (#653 Q3). */
  nativeOnly: Map<number, number[]>;
  /** Instances in drawing order; a shared instance appears once per parent edge. */
  tree: TreeRow[];
  raw: { text: string; originalBytes: number; truncated: boolean };
  results: Results | null;
  /** Lowercased text a search matches, one per observation. */
  haystacks: string[];
  /** Total of every operator's summed elapsed_compute: the scale of the hot spots. */
  totalElapsed: bigint;
}

export interface TreeRow {
  instance: number;
  depth: number;
  /** A second or later appearance of a shared instance: counted once, listed under each parent. */
  repeat: boolean;
  parent: number | null;
}

// ---------------------------------------------------------------------------
// Building one Run's evidence
// ---------------------------------------------------------------------------

export interface RawObservation {
  instance: number;
  ordinal: number;
  name: string;
  variant: MetricVariant;
  type: MetricType;
  category: MetricCategory | null;
  partition: number | null;
  labels: readonly Label[];
  value: ObservationValue;
  display: string;
  exact: boolean;
}

export interface RawInstance {
  id: number;
  kind: string;
  detail: string;
  parents: number[];
  partitions: number;
}

export function buildEvidence(input: {
  key: RunEvidence["key"];
  sample: string;
  run: RunFacts;
  instances: RawInstance[];
  observations: RawObservation[];
  raw: RunEvidence["raw"];
  results: Results | null;
}): RunEvidence {
  const instances: OperatorInstance[] = input.instances.map((item) => ({
    id: item.id, kind: item.kind, detail: item.detail, depth: 0, parents: item.parents,
    children: [], partitions: item.partitions, observations: [],
  }));
  const byId = new Map(instances.map((item) => [item.id, item]));
  for (const item of instances) {
    for (const parent of item.parents) byId.get(parent)?.children.push(item.id);
  }

  const identityCount = new Map<string, number>();
  const observations: Observation[] = input.observations.map((raw, index) => {
    const identity = identityKey(raw);
    const rank = (identityCount.get(identity) ?? 0) + 1;
    identityCount.set(identity, rank);
    byId.get(raw.instance)?.observations.push(index);
    return { ...raw, index, twins: 1, twinRank: rank };
  });
  for (const observation of observations) observation.twins = identityCount.get(identityKey(observation)) ?? 1;

  const summaries: Summary[] = [];
  const summariesByInstance = new Map<number, Summary[]>();
  const nativeOnly = new Map<number, number[]>();
  for (const instance of instances) {
    const groups = new Map<string, number[]>();
    for (const index of instance.observations) {
      const observation = observations[index];
      if (observation.variant === "Custom") {
        const list = nativeOnly.get(instance.id) ?? [];
        list.push(index);
        nativeOnly.set(instance.id, list);
        continue;
      }
      // Grouped by name AND variant: the engine's own merge panics on a name shared by two types.
      const key = `${observation.name}\u0000${observation.variant}`;
      const group = groups.get(key) ?? [];
      group.push(index);
      groups.set(key, group);
    }
    const list: Summary[] = [];
    for (const [key, members] of groups) {
      const first = observations[members[0]];
      const values = members.map((index) => observations[index].value);
      const timeLike = first.value.kind === "time";
      list.push({
        key: `${instance.id}:${key}`,
        instance: instance.id,
        name: first.name,
        variant: first.variant,
        type: first.type,
        rule: mergeRule(first.variant),
        value: merge(values, mergeRule(first.variant)),
        observations: members,
        recorded: timeLike ? values.filter((value) => value.kind === "time" && value.ns > 0n).length : members.length,
      });
    }
    summaries.push(...list);
    summariesByInstance.set(instance.id, list);
  }

  const tree: TreeRow[] = [];
  const seen = new Set<number>();
  const roots = instances.filter((item) => item.parents.length === 0);
  const visit = (id: number, depth: number, parent: number | null) => {
    const repeat = seen.has(id);
    tree.push({ instance: id, depth, repeat, parent });
    const item = byId.get(id);
    if (item && !repeat) {
      if (!seen.has(id)) item.depth = depth;
      seen.add(id);
      for (const child of item.children) visit(child, depth + 1, id);
    }
  };
  for (const root of roots) visit(root.id, 0, null);

  const haystacks = observations.map((observation) => {
    const instance = byId.get(observation.instance);
    return [
      `#${observation.instance}`, instance?.kind, instance?.detail, observation.name, observation.variant,
      ...observation.labels.map(([name, value]) => `${name}=${value}`), observation.display,
    ].join(" ").toLowerCase();
  });

  let totalElapsed = 0n;
  for (const summary of summaries) {
    if (summary.name === "elapsed_compute" && summary.value.kind === "time") totalElapsed += summary.value.ns;
  }

  return {
    key: input.key, sample: input.sample, run: input.run, instances, observations, summaries,
    summariesByInstance, nativeOnly, tree, raw: input.raw, results: input.results, haystacks, totalElapsed,
  };
}

function identityKey(observation: Pick<RawObservation, "instance" | "name" | "partition" | "labels">): string {
  return [observation.instance, observation.name, observation.partition ?? "all",
    ...observation.labels.map(([name, value]) => `${name}=${value}`)].join("\u0000");
}

export function mergeRule(variant: MetricVariant): MergeRule {
  switch (variant) {
    case "StartTimestamp": return "earliest";
    case "EndTimestamp": return "latest";
    case "PruningMetrics": return "sumEach";
    case "Ratio": return "ratio";
    default: return "sum";
  }
}

/** DataFusion 55.1.0 `MetricValue::aggregate`, for values of one variant. */
function merge(values: ObservationValue[], rule: MergeRule): ObservationValue {
  const first = values[0];
  switch (first.kind) {
    case "count":
    case "gauge":
      return { kind: first.kind, raw: values.reduce((sum, value) => sum + ("raw" in value ? value.raw : 0n), 0n) };
    case "time":
      return { kind: "time", ns: values.reduce((sum, value) => sum + (value.kind === "time" ? value.ns : 0n), 0n) };
    case "timestamp": {
      // A missing timestamp leaves the other side as it is (update_to_min / update_to_max).
      const known = values.flatMap((value) => (value.kind === "timestamp" && value.iso !== null ? [value.iso] : [])).sort();
      return { kind: "timestamp", iso: (rule === "latest" ? known.at(-1) : known[0]) ?? null };
    }
    case "pruning":
      return values.reduce<ObservationValue>((sum, value) => (sum.kind === "pruning" && value.kind === "pruning"
        ? { kind: "pruning", pruned: sum.pruned + value.pruned, matched: sum.matched + value.matched, fully: sum.fully + value.fully }
        : sum), { kind: "pruning", pruned: 0n, matched: 0n, fully: 0n });
    case "ratio":
      return values.reduce<ObservationValue>((sum, value) => (sum.kind === "ratio" && value.kind === "ratio"
        ? { kind: "ratio", part: sum.part + value.part, total: sum.total + value.total }
        : sum), { kind: "ratio", part: 0n, total: 0n });
    case "custom":
      return first;
  }
}

// ---------------------------------------------------------------------------
// Reading values
// ---------------------------------------------------------------------------

export type ValueUnit = "rows" | "bytes" | "ns" | "count" | "timestamp" | "ratio" | "pruning" | "native";

export function unitOf(variant: MetricVariant, category: MetricCategory | null, name: string): ValueUnit {
  switch (variant) {
    case "OutputRows":
    case "SpilledRows":
      return "rows";
    case "OutputBytes":
    case "SpilledBytes":
    case "CurrentMemoryUsage":
    case "PeakMemoryUsage":
      return "bytes";
    case "ElapsedCompute":
    case "Time":
      return "ns";
    case "StartTimestamp":
    case "EndTimestamp":
      return "timestamp";
    case "Ratio":
      return "ratio";
    case "PruningMetrics":
      return "pruning";
    case "Custom":
      return "native";
    case "Gauge":
      // An arbitrary gauge keeps its native unit; only a byte category says bytes.
      return category === "bytes" || name.endsWith("_mem_used") ? "bytes" : "count";
    default:
      return category === "bytes" ? "bytes" : category === "rows" ? "rows" : "count";
  }
}

/** A time value of zero: the engine's own "NOT RECORDED" (#653 Q2). */
export function isNotRecorded(value: ObservationValue): boolean {
  return (value.kind === "time" && value.ns === 0n) || (value.kind === "timestamp" && value.iso === null);
}

const grouping = new Intl.NumberFormat("en-US");

export function groupDigits(value: bigint): string {
  return grouping.format(value);
}

export function formatDuration(ns: bigint): string {
  if (ns < 1_000n) return `${ns} ns`;
  const value = Number(ns);
  if (ns < 1_000_000n) return `${(value / 1e3).toFixed(2)} µs`;
  if (ns < 1_000_000_000n) return `${(value / 1e6).toFixed(2)} ms`;
  return `${(value / 1e9).toFixed(2)} s`;
}

export function formatBytes(bytes: bigint): string {
  if (bytes < 1024n) return `${bytes} B`;
  const units = ["KiB", "MiB", "GiB", "TiB"];
  let value = Number(bytes) / 1024;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return `${value.toFixed(value < 10 ? 2 : 1)} ${units[unit]}`;
}

/** The reading: units chosen for people, never instead of the exact value. */
export function formatValue(value: ObservationValue, unit: ValueUnit): string {
  switch (value.kind) {
    case "time":
      return value.ns === 0n ? "not recorded" : formatDuration(value.ns);
    case "count":
    case "gauge":
      return unit === "bytes" ? formatBytes(value.raw) : groupDigits(value.raw);
    case "timestamp":
      return value.iso === null ? "not recorded" : value.iso.slice(11, value.iso.length - 1);
    case "pruning":
      return `${groupDigits(value.matched + value.pruned)} → ${groupDigits(value.matched)} matched`;
    case "ratio":
      if (value.total === 0n) return `n/a (${value.part}/${value.total})`;
      return `${((Number(value.part) / Number(value.total)) * 100).toFixed(2)}% (${groupDigits(value.part)}/${groupDigits(value.total)})`;
    case "custom":
      return value.native;
  }
}

/** The exact value, digits and all, as the wire's decimal strings carry it (#654 Q7). */
export function exactValue(value: ObservationValue, unit: ValueUnit): string {
  switch (value.kind) {
    case "time":
      return `${value.ns} ns`;
    case "count":
    case "gauge":
      return unit === "bytes" ? `${value.raw} B` : `${value.raw}`;
    case "timestamp":
      return value.iso ?? "None";
    case "pruning":
      return `pruned ${value.pruned} · matched ${value.matched} · fully matched ${value.fully}`;
    case "ratio":
      return `${value.part} / ${value.total}`;
    case "custom":
      return "—";
  }
}

/** A number for sorting by value; ties and kinds that cannot order fall back to plan order. */
export function sortKey(value: ObservationValue): number {
  switch (value.kind) {
    case "time": return Number(value.ns);
    case "count":
    case "gauge": return Number(value.raw);
    case "timestamp": return value.iso === null ? -1 : Date.parse(value.iso);
    case "pruning": return Number(value.matched);
    case "ratio": return value.total === 0n ? -1 : Number(value.part) / Number(value.total);
    case "custom": return -1;
  }
}

export const RULE_WORDS: Record<MergeRule, { mark: string; words: string }> = {
  sum: { mark: "Σ", words: "summed by the engine" },
  earliest: { mark: "min", words: "the earliest start" },
  latest: { mark: "max", words: "the latest end" },
  sumEach: { mark: "Σ each", words: "pruned, matched and fully matched summed separately" },
  ratio: { mark: "Σ/Σ", words: "parts and totals summed, then divided" },
};

export function labelText(labels: readonly Label[]): string {
  return labels.map(([name, value]) => `${name}=${value}`).join(", ");
}

export function partitionText(partition: number | null): string {
  return partition === null ? "all" : String(partition);
}
