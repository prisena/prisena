import type {
  MetricLabel,
  RunEvidenceObservation,
  RunEvidenceOperator,
  RunEvidenceSummary,
  RunMetricsEvidence,
} from "../../../types";
import {
  metricExactText,
  metricQuantity,
  metricQuantityKind,
  metricRecorded,
  runMetricsIndex,
  type MetricValue,
  type RunMetricsIndex,
} from "../../../workbench/runMetrics";

/**
 * How a Run's Profile reads its metrics (#655): the Operators tree with each
 * operator's share of the Run's summed engine `elapsed_compute` summaries,
 * the inspector's lines, partition strips and heat cells, and one table of
 * every observation with its search, facets, toggles and orders. Pure,
 * React-free, and built once per delivered metrics, so a closed Run Tab's
 * model is released with its evidence.
 *
 * It holds only two kinds of numbers (#655 Q2, D2): the Worker's engine
 * summaries and the real observations. Nothing here merges observations;
 * the share is the one figure the owner asked for over the summaries, and a
 * strip's or heat cell's strength only shades a real observation. An
 * observation is named by its position in the Run's observation list (the
 * segment's order: by instance, then MetricsSet), a key inside this page.
 */

/** One row of the Operators tree: an instance under one parent edge. */
export interface ProfileTreeRow {
  readonly instance: number;
  readonly depth: number;
  /** A later appearance of an instance with several parents: listed under each, read once. */
  readonly repeat: boolean;
}

/** One metric of one operator: an engine summary, or a Custom metric the engine only displays. */
export type ProfileMetric =
  | {
      readonly kind: "summary";
      readonly id: number;
      readonly instance: number;
      readonly name: string;
      readonly summary: RunEvidenceSummary;
      /** The observations it merged, by Run position, ascending. */
      readonly sources: Int32Array;
    }
  | {
      readonly kind: "native";
      readonly id: number;
      readonly instance: number;
      readonly name: string;
      /** The Custom observations of this name, in MetricsSet order; never summed. */
      readonly sources: Int32Array;
    };

/** What the three toggles of the table keep (#655 Q4). */
export type ProfileFlag = "notRecorded" | "repeated" | "native";

const FLAG_BITS: Record<ProfileFlag, number> = { notRecorded: 1, repeated: 2, native: 4 };

/** The orders of the table: plan order, or by value, metric or partition. */
export type ProfileSortKey = "plan" | "value" | "metric" | "partition";

export interface ProfileSort {
  readonly key: ProfileSortKey;
  readonly descending: boolean;
}

export const PLAN_ORDER: ProfileSort = Object.freeze({ key: "plan", descending: false });

export interface RunProfileModel {
  readonly metrics: RunMetricsEvidence;
  readonly index: RunMetricsIndex;
  readonly operatorCount: number;
  readonly observationCount: number;
  /** Plan-tree order: every instance under each of its parents, children by input. */
  readonly tree: readonly ProfileTreeRow[];
  /** Each instance once, by its share of time, the highest first; instances without one last, in plan order. */
  readonly timeOrder: readonly number[];
  /** The instance with the highest engine Σ `elapsed_compute`, the first in plan order on a tie. */
  readonly hottest: number | null;
  /** The Run's summed engine `elapsed_compute` summaries, in nanoseconds. */
  readonly totalElapsed: bigint;
  operator(instance: number): RunEvidenceOperator | undefined;
  /** An instance's engine `elapsed_compute` summary, when it has one. */
  elapsed(instance: number): RunEvidenceSummary | null;
  /** An instance's engine `output_rows` summary, when it has one. */
  outputRows(instance: number): RunEvidenceSummary | null;
  /** Its share of `totalElapsed`, 0–1; `null` without an `elapsed_compute` summary or any time at all. */
  share(instance: number): number | null;
  /** An instance's observations, by Run position. */
  operatorObservations(instance: number): Int32Array;
  /** An instance's metric lines: its engine summaries in segment order, then its Custom metrics. */
  operatorMetrics(instance: number): readonly ProfileMetric[];
  /** How many of an instance's observations repeat an earlier identity; how many are Custom. */
  operatorRepeats(instance: number): number;
  operatorNatives(instance: number): number;
  readonly metricList: readonly ProfileMetric[];
  /** The metric an observation belongs to; `null` only for a source no summary named. */
  metricOf(observation: number): ProfileMetric | null;
  observation(position: number): RunEvidenceObservation;
  /** The Run position of an instance's observation at MetricsSet `position`. */
  positionOf(observation: RunEvidenceObservation): number;
  /** Which of the observations with its name, partition and labels it is, and how many there are. */
  repeat(observation: number): { readonly rank: number; readonly count: number };
  readonly names: readonly string[];
  readonly partitions: readonly (number | null)[];
  /**
   * Every label the observations carry, as `name=value`, by facet id. A label
   * is its name and value apart: two labels whose texts read alike
   * (`a=b`=`c`, `a`=`b=c`) are two ids.
   */
  readonly labels: readonly string[];
  readonly flagCounts: Readonly<Record<ProfileFlag, number>>;
  /** @internal per-observation columns read by the functions below. */
  readonly columns: ProfileColumns;
}

/** Per-observation columns, by Run position. */
export interface ProfileColumns {
  readonly instance: Int32Array;
  readonly metric: Int32Array;
  readonly name: Int32Array;
  readonly partition: Int32Array;
  readonly labelTuple: Int32Array;
  readonly flags: Uint8Array;
  readonly repeatRank: Int32Array;
  readonly repeatGroup: Int32Array;
  readonly repeatCount: Int32Array;
  readonly sortClass: Uint8Array;
  readonly sortKey: Float64Array;
  readonly display: readonly string[];
  readonly nameRank: Int32Array;
  /** Each label list's text, `name=value, …`, as searched. */
  readonly labelTupleText: readonly string[];
  /** Each label list's labels by facet id, each once however often the list repeats it. */
  readonly labelTupleItems: readonly Int32Array[];
  /** Each label list's labels as the engine ordered them, for what reads names and values apart. */
  readonly labelTupleLabels: readonly (readonly MetricLabel[])[];
  readonly operatorText: readonly string[];
  readonly metricRank: Int32Array;
  readonly metricSortClass: Uint8Array;
  readonly metricSortKey: Float64Array;
}

const models = new WeakMap<RunMetricsEvidence, RunProfileModel>();
const EMPTY_POSITIONS = new Int32Array(0);

/** The Profile model of one Run's metrics, built once per evidence. */
export function runProfileModel(metrics: RunMetricsEvidence): RunProfileModel {
  const cached = models.get(metrics);
  if (cached) return cached;
  const model = buildModel(metrics);
  models.set(metrics, model);
  return model;
}

/** Value orders: quantities, then timestamps, ratios and pruning parts; what has no order last. */
const UNORDERED = 4;

function valueOrder(value: MetricValue): [number, number] {
  if ("count" in value) return [0, Number(value.count)];
  if ("gauge" in value) return [0, Number(value.gauge)];
  if ("nanos" in value) return [0, Number(value.nanos)];
  switch (value.variant) {
    case "startTimestamp":
    case "endTimestamp": {
      if (value.timestamp === null) return [UNORDERED, 0];
      // Date reads milliseconds; equal milliseconds fall back to the exact text.
      const millis = Date.parse(value.timestamp.replace(/(\.\d{3})\d+/u, "$1"));
      return Number.isNaN(millis) ? [UNORDERED, 0] : [1, millis];
    }
    case "ratio":
      return value.total === "0" ? [UNORDERED, 0] : [2, Number(value.part) / Number(value.total)];
    case "pruningMetrics":
      return [3, Number(value.matched)];
    default:
      return [UNORDERED, 0];
  }
}

/** Exact order of two values whose keys tied: decimal digits by length then text, timestamps by text. */
function exactTie(left: MetricValue, right: MetricValue): number {
  const a = metricExactText(left);
  const b = metricExactText(right);
  if (a === null || b === null || a === b) return 0;
  if ("count" in left || "gauge" in left || "nanos" in left) {
    if (a.length !== b.length) return a.length - b.length;
  }
  return a < b ? -1 : 1;
}

/**
 * Several ordered labels as one identity: the JSON of their [name, value]
 * pairs. JSON quotes and escapes every name and value whole, so no text in
 * one — ", ", "=", a quote, a control character, nothing at all — can make
 * two different lists read alike. One label, the common case, is told apart
 * by its name and value without any text (`LabelIds`).
 */
function labelListKey(labels: readonly MetricLabel[]): string {
  return JSON.stringify(labels.map((label) => [label.name, label.value]));
}

/** A label as the Profile shows and searches it: `name=value`. Display only: identity is the name and value apart. */
function labelText(label: MetricLabel): string {
  return `${label.name}=${label.value}`;
}

/** The labels as the Profile shows and searches them: `name=value`, in the engine's order. */
function labelListText(labels: readonly MetricLabel[]): string {
  return labels.map(labelText).join(", ");
}

/** Ids by a label's name, then its value: an exact identity, no text joined. */
class LabelIds {
  private readonly byName = new Map<string, Map<string, number>>();

  get(label: MetricLabel): number | undefined {
    return this.byName.get(label.name)?.get(label.value);
  }

  set(label: MetricLabel, id: number): void {
    const values = this.byName.get(label.name);
    if (values) values.set(label.value, id);
    else this.byName.set(label.name, new Map([[label.value, id]]));
  }
}

function buildModel(metrics: RunMetricsEvidence): RunProfileModel {
  const index = runMetricsIndex(metrics);
  const operators = metrics.operators;
  const observations = metrics.observations;
  const summaries = metrics.summaries;
  const operatorCount = operators.length;
  const count = observations.length;

  // Each instance's observations by Run position, in MetricsSet order.
  const perInstance: number[][] = operators.map(() => []);
  for (let position = 0; position < count; position += 1) {
    perInstance[observations[position]!.instance]?.push(position);
  }
  const instancePositions = perInstance.map((list) => Int32Array.from(list));

  const instance = new Int32Array(count);
  const name = new Int32Array(count);
  const partition = new Int32Array(count);
  const labelTuple = new Int32Array(count);
  const flags = new Uint8Array(count);
  const sortClass = new Uint8Array(count);
  const sortKey = new Float64Array(count);
  const display: string[] = new Array(count);
  const names: string[] = [];
  const nameIds = new Map<string, number>();
  const partitionIds = new Map<number, number>();
  const partitionValues: (number | null)[] = [];
  // Labels (the facet's values) and label lists (an observation's labels in
  // order), each numbered by an exact identity: names and values apart, never
  // their display text. No label is list 0.
  const labelItems: string[] = [];
  const labelItemIds = new LabelIds();
  const labelTupleText: string[] = [""];
  const labelTupleItems: Int32Array[] = [EMPTY_POSITIONS];
  const labelTupleLabels: (readonly MetricLabel[])[] = [[]];
  const singleLabelTuples = new LabelIds();
  const labelListTuples = new Map<string, number>();
  const labelItem = (label: MetricLabel) => {
    let itemId = labelItemIds.get(label);
    if (itemId === undefined) {
      itemId = labelItems.length;
      labelItems.push(labelText(label));
      labelItemIds.set(label, itemId);
    }
    return itemId;
  };

  for (let position = 0; position < count; position += 1) {
    const observation = observations[position]!;
    instance[position] = observation.instance;
    let nameId = nameIds.get(observation.name);
    if (nameId === undefined) {
      nameId = names.length;
      names.push(observation.name);
      nameIds.set(observation.name, nameId);
    }
    name[position] = nameId;
    const partitionKey = observation.partition ?? -1;
    let partitionId = partitionIds.get(partitionKey);
    if (partitionId === undefined) {
      partitionId = partitionValues.length;
      partitionValues.push(observation.partition ?? null);
      partitionIds.set(partitionKey, partitionId);
    }
    partition[position] = partitionId;
    // One label, the common case, is found by its name and value; several by
    // the JSON of their pairs (`labelListKey`).
    const labels = observation.labels;
    const single = labels.length === 1 ? labels[0]! : null;
    const listKey = labels.length > 1 ? labelListKey(labels) : "";
    let tupleId = labels.length === 0 ? 0 : single !== null ? singleLabelTuples.get(single) : labelListTuples.get(listKey);
    if (tupleId === undefined) {
      tupleId = labelTupleText.length;
      labelTupleText.push(labelListText(labels));
      labelTupleLabels.push(labels);
      if (single !== null) singleLabelTuples.set(single, tupleId);
      else labelListTuples.set(listKey, tupleId);
      // A facet counts an observation once per label, however often it carries that label.
      labelTupleItems.push(Int32Array.from(new Set(labels.map(labelItem))));
    }
    labelTuple[position] = tupleId;
    const value = observation.value;
    flags[position] = (metricRecorded(value) ? 0 : FLAG_BITS.notRecorded)
      | (value.variant === "custom" ? FLAG_BITS.native : 0);
    const [order, key] = valueOrder(value);
    sortClass[position] = order;
    sortKey[position] = key;
    display[position] = observation.nativeDisplay.toLowerCase();
  }

  // Partitions in the engine's numbering, all of an operator's partitions first.
  const partitionOrder = partitionValues.map((_, id) => id).sort((left, right) => {
    const a = partitionValues[left] ?? null;
    const b = partitionValues[right] ?? null;
    if (a === null || b === null) return a === null ? (b === null ? 0 : -1) : 1;
    return a - b;
  });
  const partitionRank = new Int32Array(partitionValues.length);
  partitionOrder.forEach((id, rank) => { partitionRank[id] = rank; });
  for (let position = 0; position < count; position += 1) partition[position] = partitionRank[partition[position]!]!;
  const partitions = partitionOrder.map((id) => partitionValues[id] ?? null);

  // Repeats: observations of one instance with the same name, partition and labels (#654 Q6).
  const repeatRank = new Int32Array(count);
  const repeatGroup = new Int32Array(count);
  const groupSizes: number[] = [];
  // One number per identity inside an instance, where the three counts allow it exactly.
  const partitionSpan = partitionValues.length;
  const tupleSpan = labelTupleText.length;
  const numericKeys = names.length * partitionSpan * tupleSpan < Number.MAX_SAFE_INTEGER;
  for (const positions of instancePositions) {
    const groups = new Map<number | string, number>();
    for (const position of positions) {
      const key = numericKeys
        ? (name[position]! * partitionSpan + partition[position]!) * tupleSpan + labelTuple[position]!
        : `${name[position]}|${partition[position]}|${labelTuple[position]}`;
      let group = groups.get(key);
      if (group === undefined) {
        group = groupSizes.length;
        groupSizes.push(0);
        groups.set(key, group);
      }
      groupSizes[group] = groupSizes[group]! + 1;
      repeatRank[position] = groupSizes[group]!;
      repeatGroup[position] = group;
    }
  }
  const repeatCount = new Int32Array(count);
  const repeats = new Int32Array(operatorCount);
  for (let position = 0; position < count; position += 1) {
    const size = groupSizes[repeatGroup[position]!]!;
    repeatCount[position] = size;
    if (size > 1) flags[position] = flags[position]! | FLAG_BITS.repeated;
    if (repeatRank[position]! > 1) repeats[instance[position]!] = repeats[instance[position]!]! + 1;
  }

  // Metrics: each engine summary, then each instance's Custom metrics by name.
  const metric = new Int32Array(count).fill(-1);
  const metricList: ProfileMetric[] = [];
  const summariesOf: number[][] = operators.map(() => []);
  summaries.forEach((summary, summaryIndex) => summariesOf[summary.instance]?.push(summaryIndex));
  const operatorMetricLists: ProfileMetric[][] = operators.map(() => []);
  const natives = new Int32Array(operatorCount);
  for (let item = 0; item < operatorCount; item += 1) {
    const positions = instancePositions[item]!;
    for (const summaryIndex of summariesOf[item]!) {
      const summary = summaries[summaryIndex]!;
      const sources = Int32Array.from(summary.sources.flatMap((source) => {
        const position = positions[source];
        return position === undefined ? [] : [position];
      }));
      const entry: ProfileMetric = Object.freeze({
        kind: "summary", id: metricList.length, instance: item, name: summary.name, summary, sources,
      });
      for (const position of sources) metric[position] = entry.id;
      metricList.push(entry);
      operatorMetricLists[item]!.push(entry);
    }
    const customs = new Map<string, number[]>();
    for (const position of positions) {
      if ((flags[position]! & FLAG_BITS.native) === 0) continue;
      const key = names[name[position]!]!;
      const list = customs.get(key);
      if (list) list.push(position);
      else customs.set(key, [position]);
      natives[item] = natives[item]! + 1;
    }
    for (const [customName, list] of customs) {
      const entry: ProfileMetric = Object.freeze({
        kind: "native", id: metricList.length, instance: item, name: customName, sources: Int32Array.from(list),
      });
      for (const position of list) metric[position] = entry.id;
      metricList.push(entry);
      operatorMetricLists[item]!.push(entry);
    }
  }
  const metricRank = new Int32Array(metricList.length);
  metricList.forEach((entry, rank) => { metricRank[entry.id] = rank; });
  const metricSortClass = new Uint8Array(metricList.length);
  const metricSortKey = new Float64Array(metricList.length);
  for (const entry of metricList) {
    const [order, key] = entry.kind === "summary" ? valueOrder(entry.summary.value) : [UNORDERED, 0];
    metricSortClass[entry.id] = order;
    metricSortKey[entry.id] = key;
  }

  // Each instance's time and rows, as the engine summed them.
  const elapsedOf: (RunEvidenceSummary | null)[] = operators.map((operator) => (
    index.summaries(operator.instance).find((summary) => summary.name === "elapsed_compute"
      && summary.value.variant === "elapsedCompute") ?? null
  ));
  const rowsOf: (RunEvidenceSummary | null)[] = operators.map((operator) => (
    index.summaries(operator.instance).find((summary) => summary.name === "output_rows"
      && summary.value.variant === "outputRows") ?? null
  ));
  const elapsedNanos = elapsedOf.map((summary) => (summary ? metricQuantity(summary.value) : null));
  let totalElapsed = 0n;
  let hottest: number | null = null;
  let hottestNanos = -1n;
  for (let item = 0; item < operatorCount; item += 1) {
    const nanos = elapsedNanos[item];
    if (nanos === null || nanos === undefined) continue;
    totalElapsed += nanos;
    if (nanos > hottestNanos) {
      hottest = item;
      hottestNanos = nanos;
    }
  }
  const timeOrder = operators.map((_, item) => item).sort((left, right) => {
    const a = elapsedNanos[left]!;
    const b = elapsedNanos[right]!;
    if (a === null || b === null) return a === null ? (b === null ? left - right : 1) : -1;
    return a === b ? left - right : a > b ? -1 : 1;
  });

  const nameOrder = names.map((_, id) => id).sort((left, right) => (
    names[left]!.localeCompare(names[right]!) || left - right
  ));
  const nameRank = new Int32Array(names.length);
  nameOrder.forEach((id, rank) => { nameRank[id] = rank; });

  const flagCounts = { notRecorded: 0, repeated: 0, native: 0 };
  for (let position = 0; position < count; position += 1) {
    const bits = flags[position]!;
    if (bits & FLAG_BITS.notRecorded) flagCounts.notRecorded += 1;
    if (bits & FLAG_BITS.repeated) flagCounts.repeated += 1;
    if (bits & FLAG_BITS.native) flagCounts.native += 1;
  }

  const columns: ProfileColumns = {
    instance, metric, name, partition, labelTuple, flags, repeatRank, repeatGroup, repeatCount,
    sortClass, sortKey, display, nameRank, labelTupleText, labelTupleItems, labelTupleLabels,
    operatorText: operators.map((operator) => `#${operator.instance} ${operator.nativeKind} ${operator.nativeLabel}`.toLowerCase()),
    metricRank, metricSortClass, metricSortKey,
  };

  return Object.freeze({
    metrics,
    index,
    operatorCount,
    observationCount: count,
    tree: Object.freeze(planTree(operators)),
    timeOrder: Object.freeze(timeOrder),
    hottest,
    totalElapsed,
    operator: (item: number) => operators[item],
    elapsed: (item: number) => elapsedOf[item] ?? null,
    outputRows: (item: number) => rowsOf[item] ?? null,
    share(item: number) {
      const nanos = elapsedNanos[item];
      if (nanos === null || nanos === undefined || totalElapsed === 0n) return null;
      return Number(nanos) / Number(totalElapsed);
    },
    operatorObservations: (item: number) => instancePositions[item] ?? EMPTY_POSITIONS,
    operatorMetrics: (item: number) => operatorMetricLists[item] ?? [],
    operatorRepeats: (item: number) => repeats[item] ?? 0,
    operatorNatives: (item: number) => natives[item] ?? 0,
    metricList: Object.freeze(metricList),
    metricOf: (position: number) => metricList[metric[position] ?? -1] ?? null,
    observation: (position: number) => observations[position]!,
    positionOf: (observation: RunEvidenceObservation) => instancePositions[observation.instance]?.[observation.position] ?? -1,
    repeat: (position: number) => ({ rank: repeatRank[position] ?? 1, count: repeatCount[position] ?? 1 }),
    names: Object.freeze(names),
    partitions: Object.freeze(partitions),
    labels: Object.freeze(labelItems),
    flagCounts: Object.freeze(flagCounts),
    columns,
  });
}

/**
 * The executed graph in plan order: depth-first from each root (an instance
 * with no parent, by number), children in input order. An instance with
 * several parents is listed under each and read once; any instance no root
 * reaches is listed as a root, so every one of them appears.
 */
function planTree(operators: readonly RunEvidenceOperator[]): ProfileTreeRow[] {
  const children: { child: number; input: number }[][] = operators.map(() => []);
  for (const operator of operators) {
    for (const edge of operator.parents) children[edge.parent]?.push({ child: operator.instance, input: edge.input });
  }
  for (const list of children) list.sort((left, right) => left.input - right.input || left.child - right.child);
  const rows: ProfileTreeRow[] = [];
  const seen = new Uint8Array(operators.length);
  const visit = (root: number) => {
    const stack: { instance: number; depth: number }[] = [{ instance: root, depth: 0 }];
    while (stack.length > 0) {
      const { instance, depth } = stack.pop()!;
      const repeat = seen[instance] === 1;
      rows.push(Object.freeze({ instance, depth, repeat }));
      if (repeat) continue;
      seen[instance] = 1;
      const list = children[instance] ?? [];
      for (let item = list.length - 1; item >= 0; item -= 1) stack.push({ instance: list[item]!.child, depth: depth + 1 });
    }
  };
  for (const operator of operators) if (operator.parents.length === 0) visit(operator.instance);
  for (const operator of operators) if (seen[operator.instance] === 0) visit(operator.instance);
  return rows;
}

// ---------------------------------------------------------------------------
// Search
// ---------------------------------------------------------------------------

/** One search over the Run: the observations it matches and the operators that hold one. */
export interface ProfileSearch {
  readonly term: string;
  /** 1 where an observation matches, by Run position. */
  readonly observations: Uint8Array;
  /** 1 where an operator matches, or holds a matching observation. */
  readonly operators: Uint8Array;
  readonly operatorMatches: number;
}

/**
 * Search the Run (#655 Q4): an observation matches when its operator (its
 * number, kind or label), its metric name, its labels or the engine's own
 * display of its value contains the text, case aside. `null` for no text.
 */
export function profileSearch(model: RunProfileModel, query: string): ProfileSearch | null {
  const term = query.trim().toLowerCase();
  if (term === "") return null;
  const { columns } = model;
  const operatorHit = new Uint8Array(model.operatorCount);
  for (let item = 0; item < model.operatorCount; item += 1) {
    if (columns.operatorText[item]!.includes(term)) operatorHit[item] = 1;
  }
  const nameHit = Uint8Array.from(model.names, (text) => (text.toLowerCase().includes(term) ? 1 : 0));
  const labelHit = Uint8Array.from(columns.labelTupleText, (text) => (text !== "" && text.toLowerCase().includes(term) ? 1 : 0));
  const observations = new Uint8Array(model.observationCount);
  const operators = Uint8Array.from(operatorHit);
  const { instance, name, labelTuple, display } = columns;
  for (let position = 0; position < model.observationCount; position += 1) {
    const owner = instance[position]!;
    if (operatorHit[owner] || nameHit[name[position]!] || labelHit[labelTuple[position]!]
      || display[position]!.includes(term)) {
      observations[position] = 1;
      operators[owner] = 1;
    }
  }
  let operatorMatches = 0;
  for (const hit of operators) operatorMatches += hit;
  return Object.freeze({ term, observations, operators, operatorMatches });
}

// ---------------------------------------------------------------------------
// Listing: search, toggles, facets and a chosen metric
// ---------------------------------------------------------------------------

export interface ProfileFilter {
  readonly search: ProfileSearch | null;
  readonly flags: ReadonlySet<ProfileFlag>;
  /** Facets, each by the model's own numbering: instance, name, partition and label positions. */
  readonly operators: ReadonlySet<number>;
  readonly names: ReadonlySet<number>;
  readonly partitions: ReadonlySet<number>;
  readonly labels: ReadonlySet<number>;
  /** The one metric chosen from a row (#655 D1); `null` for every metric. */
  readonly metric: number | null;
}

export const NO_FILTER: ProfileFilter = Object.freeze({
  search: null,
  flags: new Set<ProfileFlag>(),
  operators: new Set<number>(),
  names: new Set<number>(),
  partitions: new Set<number>(),
  labels: new Set<number>(),
  metric: null,
});

export interface ProfileListing {
  /** The observations the search and toggles admit: what the facets count. */
  readonly admitted: number;
  /** The observations listed, in plan order. */
  readonly listed: Int32Array;
  /** Facet counts over the admitted observations. */
  readonly operatorCounts: Int32Array;
  readonly nameCounts: Int32Array;
  readonly partitionCounts: Int32Array;
  readonly labelCounts: Int32Array;
  /** How many of each metric's observations are listed; a filter never changes what it covers. */
  readonly metricListed: Int32Array;
}

function membership(size: number, chosen: ReadonlySet<number>): Uint8Array | null {
  if (chosen.size === 0) return null;
  const mask = new Uint8Array(size);
  for (const id of chosen) if (id >= 0 && id < size) mask[id] = 1;
  return mask;
}

/**
 * What the table lists under one filter (#655 Q4): the search and the three
 * toggles admit observations, which the facets count; the facet choices and a
 * chosen metric then narrow what is listed. Every count is of real
 * observations; no summary is recomputed for what is listed.
 */
export function profileListing(model: RunProfileModel, filter: ProfileFilter): ProfileListing {
  const { columns } = model;
  const count = model.observationCount;
  const search = filter.search?.observations ?? null;
  let required = 0;
  for (const flag of filter.flags) required |= FLAG_BITS[flag];
  const operatorCounts = new Int32Array(model.operatorCount);
  const nameCounts = new Int32Array(model.names.length);
  const partitionCounts = new Int32Array(model.partitions.length);
  const labelCounts = new Int32Array(model.labels.length);
  const metricListed = new Int32Array(model.metricList.length);
  const operatorMask = membership(model.operatorCount, filter.operators);
  const nameMask = membership(model.names.length, filter.names);
  const partitionMask = membership(model.partitions.length, filter.partitions);
  const labelMask = membership(model.labels.length, filter.labels);
  const chosenMetric = filter.metric;
  const listed = new Int32Array(count);
  let listedCount = 0;
  let admitted = 0;
  const { instance, name, partition, labelTuple, flags, metric, labelTupleItems } = columns;
  for (let position = 0; position < count; position += 1) {
    if (search !== null && search[position] === 0) continue;
    if (required !== 0 && (flags[position]! & required) !== required) continue;
    admitted += 1;
    const owner = instance[position]!;
    const nameId = name[position]!;
    const partitionId = partition[position]!;
    const items = labelTupleItems[labelTuple[position]!]!;
    operatorCounts[owner] = operatorCounts[owner]! + 1;
    nameCounts[nameId] = nameCounts[nameId]! + 1;
    partitionCounts[partitionId] = partitionCounts[partitionId]! + 1;
    let labelChosen = labelMask === null;
    for (let item = 0; item < items.length; item += 1) {
      const label = items[item]!;
      labelCounts[label] = labelCounts[label]! + 1;
      if (labelMask !== null && labelMask[label] === 1) labelChosen = true;
    }
    if (operatorMask !== null && operatorMask[owner] === 0) continue;
    if (nameMask !== null && nameMask[nameId] === 0) continue;
    if (partitionMask !== null && partitionMask[partitionId] === 0) continue;
    if (!labelChosen) continue;
    const metricId = metric[position]!;
    if (chosenMetric !== null && metricId !== chosenMetric) continue;
    if (metricId >= 0) metricListed[metricId] = metricListed[metricId]! + 1;
    listed[listedCount] = position;
    listedCount += 1;
  }
  return Object.freeze({
    admitted,
    listed: listed.slice(0, listedCount),
    operatorCounts,
    nameCounts,
    partitionCounts,
    labelCounts,
    metricListed,
  });
}

// ---------------------------------------------------------------------------
// Orders
// ---------------------------------------------------------------------------

/**
 * Observations in one order (#655 Q4): plan order (by Run position, or its
 * reverse), by value — quantities, then timestamps, ratios and pruning
 * parts, each exactly, what has no order last whichever way — by metric name
 * or by partition; ties keep plan order. Returns a new array.
 */
export function sortObservations(model: RunProfileModel, positions: Int32Array, sort: ProfileSort): Int32Array {
  const ordered = positions.slice();
  if (sort.key === "plan") return sort.descending ? ordered.reverse() : ordered;
  const sign = sort.descending ? -1 : 1;
  const { sortClass, sortKey, nameRank, name, partition } = model.columns;
  const values = model.metrics.observations;
  let compare: (left: number, right: number) => number;
  if (sort.key === "value") {
    compare = (left, right) => {
      const order = sortClass[left]! - sortClass[right]!;
      if (order !== 0) return order;
      const a = sortKey[left]!;
      const b = sortKey[right]!;
      if (a !== b) return a < b ? -sign : sign;
      if (a >= 9007199254740992 || sortClass[left] === 1) {
        const tie = exactTie(values[left]!.value, values[right]!.value);
        if (tie !== 0) return tie * sign;
      }
      return left - right;
    };
  } else if (sort.key === "metric") {
    compare = (left, right) => (nameRank[name[left]!]! - nameRank[name[right]!]!) * sign || left - right;
  } else {
    compare = (left, right) => (partition[left]! - partition[right]!) * sign || left - right;
  }
  return ordered.sort(compare);
}

/**
 * The metric rows of the table (#655 Q4, "one row per metric"): every metric
 * with a listed observation, in plan order (or its reverse), by its engine
 * summary's value or by name. A Custom metric has no summary and keeps its
 * place in value order after every summary. A metric has no partition: the
 * observation table's partition order reads here as plan order, ascending
 * (`metricTableSort`).
 */
export function metricRows(model: RunProfileModel, listing: ProfileListing, sort: ProfileSort): Int32Array {
  const rows: number[] = [];
  for (const entry of model.metricList) if (listing.metricListed[entry.id]! > 0) rows.push(entry.id);
  const { metricSortClass, metricSortKey, metricRank, nameRank } = model.columns;
  const sign = sort.descending ? -1 : 1;
  const nameIndex = new Map(model.names.map((text, id) => [text, id]));
  const rankOf = (id: number) => nameRank[nameIndex.get(model.metricList[id]!.name) ?? 0]!;
  if (sort.key === "value") {
    rows.sort((left, right) => {
      const order = metricSortClass[left]! - metricSortClass[right]!;
      if (order !== 0) return order;
      const a = metricSortKey[left]!;
      const b = metricSortKey[right]!;
      if (a !== b) return a < b ? -sign : sign;
      const leftMetric = model.metricList[left]!;
      const rightMetric = model.metricList[right]!;
      if (leftMetric.kind === "summary" && rightMetric.kind === "summary") {
        const tie = exactTie(leftMetric.summary.value, rightMetric.summary.value);
        if (tie !== 0) return tie * sign;
      }
      return metricRank[left]! - metricRank[right]!;
    });
  } else if (sort.key === "metric") {
    rows.sort((left, right) => (rankOf(left) - rankOf(right)) * sign || metricRank[left]! - metricRank[right]!);
  } else if (sort.key === "plan" && sort.descending) {
    rows.reverse();
  }
  return Int32Array.from(rows);
}

/** The order the metric table states for one table order: its own, or plan order for a partition order it cannot apply. */
export function metricTableSort(sort: ProfileSort): ProfileSort {
  return sort.key === "partition" ? PLAN_ORDER : sort;
}

// ---------------------------------------------------------------------------
// The inspector: one operator's metric lines, strips and heat cells
// ---------------------------------------------------------------------------

/** Whether a metric's values are quantities whose cells can be shaded by size. */
export function metricIsQuantity(metric: ProfileMetric): boolean {
  if (metric.kind === "native" || metric.sources.length === 0) return false;
  return metricQuantityKind(metric.summary.value) !== null;
}

/** One cell of a partition strip: one real observation of one partition. */
export interface ProfileStripCell {
  readonly partition: number | null;
  readonly observation: number;
  readonly recorded: boolean;
  /** Its shade, 0–1, against the strip's highest; a shade, never a figure. */
  readonly strength: number;
}

export interface ProfileStrip {
  readonly cells: readonly ProfileStripCell[];
  /** The highest observation of the metric, marked on its cell; `null` when every value is 0 or not recorded. */
  readonly highest: number | null;
  /** Several label values share a partition: each cell is that partition's highest observation. */
  readonly labelled: boolean;
  /** How many label values the metric's observations carry. */
  readonly labelValues: number;
  /** Every partition reported a recorded 0. */
  readonly allZero: boolean;
}

/** How a metric's observations are labelled: whether label values share a partition, and how many there are. */
export interface ProfileLabelling {
  /** Some partition holds observations of more than one label value: the metric reads as heat cells. */
  readonly labelled: boolean;
  /** How many label values the metric's observations carry. */
  readonly labelValues: number;
}

const labellings = new WeakMap<ProfileMetric, ProfileLabelling>();

/**
 * Whether one metric is labelled (#655 D3, prototype A's rule): some
 * partition holds observations of more than one label value — `send_time`
 * by `outputPartition`, on one partition or many. Repeats of one label value
 * do not make a metric labelled.
 */
export function metricLabelling(model: RunProfileModel, metric: ProfileMetric): ProfileLabelling {
  const cached = labellings.get(metric);
  if (cached) return cached;
  const { partition, labelTuple } = model.columns;
  const tuplesByPartition = new Map<number, Set<number>>();
  const tuples = new Set<number>();
  let labelled = false;
  for (const position of metric.sources) {
    const tuple = labelTuple[position]!;
    if (tuple !== 0) tuples.add(tuple);
    const seen = tuplesByPartition.get(partition[position]!) ?? new Set<number>();
    seen.add(tuple);
    tuplesByPartition.set(partition[position]!, seen);
    if (seen.size > 1) labelled = true;
  }
  const labelling = Object.freeze({ labelled, labelValues: tuples.size });
  labellings.set(metric, labelling);
  return labelling;
}

/** `left` reads higher than `right`: a recorded value over one not recorded, then the larger, then the earlier. */
function higher(model: RunProfileModel, left: number, right: number): boolean {
  const a = model.observation(left).value;
  const b = model.observation(right).value;
  const recordedA = metricRecorded(a);
  const recordedB = metricRecorded(b);
  if (recordedA !== recordedB) return recordedA;
  const qa = metricQuantity(a) ?? 0n;
  const qb = metricQuantity(b) ?? 0n;
  return qa === qb ? left < right : qa > qb;
}

function strength(value: bigint, maximum: bigint): number {
  if (maximum <= 0n || value <= 0n) return 0;
  return Math.max(0.08, Math.min(1, Number(value) / Number(maximum)));
}

const strips = new WeakMap<ProfileMetric, ProfileStrip | null>();

/**
 * One metric's partition strip (#655 Q2): one cell per partition its
 * observations name, each a real observation — for a labelled metric, that
 * partition's highest — with the metric's highest observation marked. Only a
 * count, gauge or time spread over more than one partition draws one.
 */
export function partitionStrip(model: RunProfileModel, metric: ProfileMetric): ProfileStrip | null {
  if (strips.has(metric)) return strips.get(metric) ?? null;
  const strip = buildStrip(model, metric);
  strips.set(metric, strip);
  return strip;
}

function buildStrip(model: RunProfileModel, metric: ProfileMetric): ProfileStrip | null {
  if (!metricIsQuantity(metric)) return null;
  const { partition } = model.columns;
  const best = new Map<number, number>();
  for (const position of metric.sources) {
    const key = partition[position]!;
    const current = best.get(key);
    if (current === undefined || higher(model, position, current)) best.set(key, position);
  }
  // One partition is one cell: nothing to compare along a strip. A labelled
  // metric there still reads as heat cells (`heatGrid`).
  if (best.size < 2) return null;
  const { labelled, labelValues } = metricLabelling(model, metric);
  const ordered = [...best.entries()].sort((left, right) => left[0] - right[0]);
  let maximum = 0n;
  let highest: number | null = null;
  let allZero = true;
  for (const [, position] of ordered) {
    const value = model.observation(position).value;
    const quantity = metricQuantity(value) ?? 0n;
    if (!metricRecorded(value) || quantity !== 0n) allZero = false;
    if (metricRecorded(value) && quantity > maximum) {
      maximum = quantity;
      highest = position;
    }
  }
  const cells = ordered.map(([key, position]) => {
    const value = model.observation(position).value;
    const recorded = metricRecorded(value);
    return Object.freeze({
      partition: model.partitions[key] ?? null,
      observation: position,
      recorded,
      strength: recorded ? strength(metricQuantity(value) ?? 0n, maximum) : 0,
    });
  });
  return Object.freeze({ cells: Object.freeze(cells), highest, labelled, labelValues, allZero });
}

/**
 * A labelled metric's heat cells (#655 D3): partitions down, label values
 * across. It lays out rows × columns cells but keeps only those that hold an
 * observation — never more than the metric's own observations — so a wide,
 * sparse metric (thousands of label values over 64 partitions) costs what it
 * observed, not what it lays out.
 */
export interface ProfileHeatGrid {
  readonly rows: readonly (number | null)[];
  /**
   * Each column's label values as the engine wrote them, ", " between a list
   * of several, in the engine's order of first appearance: read from the
   * labels themselves, never cut out of their text.
   */
  readonly columns: readonly string[];
  /** Each column's labels whole, as the engine writes them: `outputPartition=3`; empty for none. */
  readonly columnLabels: readonly string[];
  /** How many cells hold an observation. */
  readonly filled: number;
  /** One cell's observation — that partition's and label value's, its highest if repeated — or -1 for none. */
  cell(row: number, column: number): number;
  /** How many observations one cell holds: more than one only for repeats. */
  count(row: number, column: number): number;
  /** One cell's shade, 0–1, against the grid's highest: a shade, never a figure; 0 for none or not recorded. */
  strength(row: number, column: number): number;
  readonly highest: number | null;
  /** The highest's cell, row-major (`row × columns + column`); -1 without a highest. */
  readonly highestCell: number;
}

const grids = new WeakMap<ProfileMetric, ProfileHeatGrid | null>();

/**
 * The heat cells of one labelled count, gauge or time (#655 D3): each cell
 * one real observation of a partition and a label value, shaded against the
 * grid's highest — one row for a metric of one partition; `null` for a
 * metric that is not labelled that way.
 */
export function heatGrid(model: RunProfileModel, metric: ProfileMetric): ProfileHeatGrid | null {
  if (grids.has(metric)) return grids.get(metric) ?? null;
  const grid = metricIsQuantity(metric) && metricLabelling(model, metric).labelled ? buildGrid(model, metric) : null;
  grids.set(metric, grid);
  return grid;
}

function buildGrid(model: RunProfileModel, metric: ProfileMetric): ProfileHeatGrid {
  const { partition, labelTuple, labelTupleText, labelTupleLabels } = model.columns;
  const rowIds: number[] = [];
  const rowIndex = new Map<number, number>();
  const columnIds: number[] = [];
  const columnIndex = new Map<number, number>();
  for (const position of metric.sources) {
    const row = partition[position]!;
    if (!rowIndex.has(row)) { rowIndex.set(row, -1); rowIds.push(row); }
    const column = labelTuple[position]!;
    if (!columnIndex.has(column)) { columnIndex.set(column, columnIds.length); columnIds.push(column); }
  }
  rowIds.sort((left, right) => left - right).forEach((row, at) => rowIndex.set(row, at));
  const height = rowIds.length;
  const width = columnIds.length;
  // The filled cells only, each by its row-major index.
  const slots = new Map<number, number>();
  const slotPosition: number[] = [];
  const slotCount: number[] = [];
  for (const position of metric.sources) {
    const cell = rowIndex.get(partition[position]!)! * width + columnIndex.get(labelTuple[position]!)!;
    const slot = slots.get(cell);
    if (slot === undefined) {
      slots.set(cell, slotPosition.length);
      slotPosition.push(position);
      slotCount.push(1);
    } else {
      slotCount[slot] = slotCount[slot]! + 1;
      if (higher(model, position, slotPosition[slot]!)) slotPosition[slot] = position;
    }
  }
  // The highest is a real observation; on a tie, the first cell row by row.
  let maximum = 0n;
  let highest: number | null = null;
  let highestCell = -1;
  for (const [cell, slot] of slots) {
    const value = model.observation(slotPosition[slot]!).value;
    const quantity = metricQuantity(value) ?? 0n;
    if (!metricRecorded(value) || quantity <= 0n) continue;
    if (quantity > maximum || (quantity === maximum && cell < highestCell)) {
      maximum = quantity;
      highest = slotPosition[slot]!;
      highestCell = cell;
    }
  }
  const slotStrength = Float32Array.from(slotPosition, (position) => {
    const value = model.observation(position).value;
    return metricRecorded(value) ? strength(metricQuantity(value) ?? 0n, maximum) : 0;
  });
  const slotOf = (row: number, column: number) => (
    row >= 0 && row < height && column >= 0 && column < width ? slots.get(row * width + column) : undefined
  );
  return Object.freeze({
    rows: Object.freeze(rowIds.map((row) => model.partitions[row] ?? null)),
    columns: Object.freeze(columnIds.map((column) => labelTupleLabels[column]!.map((label) => label.value).join(", "))),
    columnLabels: Object.freeze(columnIds.map((column) => labelTupleText[column]!)),
    filled: slotPosition.length,
    cell(row: number, column: number) {
      const slot = slotOf(row, column);
      return slot === undefined ? -1 : slotPosition[slot]!;
    },
    count(row: number, column: number) {
      const slot = slotOf(row, column);
      return slot === undefined ? 0 : slotCount[slot]!;
    },
    strength(row: number, column: number) {
      const slot = slotOf(row, column);
      return slot === undefined ? 0 : slotStrength[slot]!;
    },
    highest,
    highestCell,
  });
}

/** The label names a labelled metric's columns read, in order: `outputPartition`. */
export function metricLabelNames(model: RunProfileModel, metric: ProfileMetric): string {
  const first = metric.sources.length > 0 ? model.observation(metric.sources[0]!) : null;
  return first?.labels.map((label) => label.name).join(", ") ?? "";
}

/**
 * The inspector's "All" list of one operator (#655 D1): every observation,
 * or every observation of one chosen metric, in MetricsSet order or by value.
 */
export function inspectorObservations(
  model: RunProfileModel,
  instance: number,
  metric: ProfileMetric | null,
  byValue: boolean,
): Int32Array {
  const positions = metric !== null && metric.instance === instance ? metric.sources : model.operatorObservations(instance);
  return byValue ? sortObservations(model, positions, { key: "value", descending: true }) : positions;
}

/** Whether the engine recorded no value for an observation: a Time of zero or a `null` timestamp. */
export function observationNotRecorded(model: RunProfileModel, position: number): boolean {
  return ((model.columns.flags[position] ?? 0) & FLAG_BITS.notRecorded) !== 0;
}

/** Whether the search matched the operator, for the tree's marks; every operator without a search. */
export function operatorMatches(search: ProfileSearch | null, instance: number): boolean {
  return search === null || search.operators[instance] === 1;
}
