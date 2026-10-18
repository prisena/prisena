import type {
  MetricLabel,
  RunEvidenceObservation,
  RunEvidenceOperator,
  RunMetricsEvidence,
} from "../../types";
import { clamp } from "../../shared/math";
import {
  metricQuantity,
  metricQuantityKind,
  metricUnit,
  type MetricUnit,
  type MetricVariant,
} from "../../workbench/runMetrics";

/**
 * The interim Profile's model (ADR-0182; replaced by the full #655 Profile):
 * a Run's Metric Observations over its Operator Instances, read from its Run
 * Evidence segment (ADR-0181) — every observation of every instance,
 * whatever any projection drew, repeats of a name, partition and labels each
 * kept. Relative magnitudes compare one metric's observations only when the
 * capture was complete; nothing here merges or derives a figure.
 */

/** Exact DataFusion names, in reading order; no inferred aliases or totals. */
export const PROFILE_KEY_METRICS = [
  "output_rows", "elapsed_compute", "bytes_scanned", "output_bytes",
  "peak_mem_used", "spill_count", "spilled_bytes",
] as const;

/** One instance's observations: its key metrics by name, in reading order, then every other one. */
export function operatorProfileObservations(observations: readonly RunEvidenceObservation[]) {
  const keyMetrics = PROFILE_KEY_METRICS.flatMap(name => observations.filter(observation => observation.name === name));
  const names = new Set<string>(PROFILE_KEY_METRICS);
  const otherMetrics = observations.filter(observation => !names.has(observation.name));
  return { keyMetrics, otherMetrics };
}

export type MetricProfileSort = "planOrder" | "valueDescending";

/** One metric sequence: the observations of one name, variant, partition and ordered labels, across instances. */
export interface MetricKeyOption {
  id: string;
  name: string;
  variant: MetricVariant;
  unit: MetricUnit;
  /** The engine's partition; `null` reads as all of an operator's partitions. */
  partition: number | null;
  labels: readonly MetricLabel[];
  observationCount: number;
  reportedOperatorCount: number;
}

export interface MetricProfileObservation {
  /** `obs:{instance}:{position}`: unique within the Run. */
  id: string;
  operator: RunEvidenceOperator;
  observation: RunEvidenceObservation;
  /** The instance's pre-order number. */
  planOrder: number;
  /** Its position in the instance's MetricsSet. */
  metricOrder: number;
  quantitativeValue: bigint | null;
}

export type MetricProfileScale =
  | {
      kind: "relativeMaximum";
      maximumRaw: string;
      maximumObservationId: string;
      comparableObservationCount: number;
    }
  | { kind: "allZero"; comparableObservationCount: number }
  | {
      kind: "unavailable";
      reason:
        | "incompleteCapture"
        | "nonQuantitativeUnit"
        | "insufficientObservations";
    };

export interface MetricProfileRow {
  index: number;
  observation: MetricProfileObservation;
  relativeFraction: number | null;
  belowResolution: boolean;
}

export interface MetricProfileNavigationTarget {
  id: string;
  instance: number;
  index: number;
  centeredScrollTop: number;
}

export interface MetricProfileFrame {
  metric: MetricKeyOption | null;
  scale: MetricProfileScale | null;
  sort: MetricProfileSort;
  canSortByValue: boolean;
  rows: MetricProfileRow[];
  observationCount: number;
  selectedObservationId: string | null;
  selectedIndex: number;
  activeObservationId: string | null;
  activeIndex: number;
  rowHeight: number;
  totalHeight: number;
  clampedScrollTop: number;
  maxScrollTop: number;
  navigation: {
    current: MetricProfileNavigationTarget | null;
    first: MetricProfileNavigationTarget | null;
    previous: MetricProfileNavigationTarget | null;
    next: MetricProfileNavigationTarget | null;
    last: MetricProfileNavigationTarget | null;
    pageUp: MetricProfileNavigationTarget | null;
    pageDown: MetricProfileNavigationTarget | null;
  };
}

export interface MetricProfileModel {
  readonly summary: {
    operatorCount: number;
    observationCount: number;
    metricKeyCount: number;
  };
  readonly metricKeys: readonly MetricKeyOption[];
  findMetricIds(query: string): string[];
  frame(request: {
    metricId: string | null;
    sort: MetricProfileSort;
    selectedObservationId: string | null;
    selectedInstance: number | null;
    activeObservationId: string | null;
    scrollTop: number;
    viewportHeight: number;
  }): MetricProfileFrame;
}

const PROFILE_ROW_HEIGHT = 48;
const PROFILE_OVERSCAN = 6;

interface InternalMetricGroup {
  option: MetricKeyOption;
  observations: MetricProfileObservation[];
  planIndexById: Map<string, number> | null;
  firstObservationIdByInstance: Map<number, string> | null;
  valueOrder: MetricProfileObservation[] | null;
  valueIndexById: Map<string, number> | null;
  scale: MetricProfileScale;
  canSortByValue: boolean;
}

/**
 * Compiles one Run's metrics into a deep, in-process Profile module, once
 * per evidence. Qualified metric identity, comparison safety, cached
 * ordering, navigation and the virtual window stay behind this small
 * interface. `comparable` is whether the capture was complete: a partial or
 * incomplete capture's running totals keep exact values only.
 */
export function createMetricProfileModel(
  metrics: RunMetricsEvidence,
  comparable: boolean,
): MetricProfileModel {
  const cache = comparable ? comparableModels : exactModels;
  const cached = cache.get(metrics);
  if (cached) return cached;
  const model = compileMetricProfileModel(metrics, comparable);
  cache.set(metrics, model);
  return model;
}

const comparableModels = new WeakMap<RunMetricsEvidence, MetricProfileModel>();
const exactModels = new WeakMap<RunMetricsEvidence, MetricProfileModel>();

function compileMetricProfileModel(
  metrics: RunMetricsEvidence,
  comparable: boolean,
): MetricProfileModel {
  const groups: InternalMetricGroup[] = [];
  const groupsByIdentityBucket = new Map<number, InternalMetricGroup[]>();
  const groupsById = new Map<string, InternalMetricGroup>();

  for (const observation of metrics.observations) {
    const operator = metrics.operators[observation.instance]!;
    const identityBucketId = qualifiedMetricBucket(observation);
    const identityBucket = groupsByIdentityBucket.get(identityBucketId) ?? [];
    let group = identityBucket.find((candidate) => (
      isSameQualifiedMetric(candidate.option, observation)
    ));
    if (!group) {
      const metricId = `metric:${groups.length}`;
      group = {
        option: {
          id: metricId,
          name: observation.name,
          variant: observation.value.variant,
          unit: metricUnit(observation.value),
          partition: observation.partition ?? null,
          labels: observation.labels,
          observationCount: 0,
          reportedOperatorCount: 0,
        },
        observations: [],
        planIndexById: null,
        firstObservationIdByInstance: null,
        valueOrder: null,
        valueIndexById: null,
        scale: { kind: "unavailable", reason: "insufficientObservations" },
        canSortByValue: false,
      };
      groups.push(group);
      identityBucket.push(group);
      groupsByIdentityBucket.set(identityBucketId, identityBucket);
      groupsById.set(metricId, group);
    }
    group.observations.push({
      id: `obs:${observation.instance}:${observation.position}`,
      operator,
      observation,
      planOrder: observation.instance,
      metricOrder: observation.position,
      quantitativeValue: metricQuantity(observation.value),
    });
  }

  for (const group of groups) {
    group.option.observationCount = group.observations.length;
    group.option.reportedOperatorCount = group.observations.length === 1
      ? 1
      : new Set(group.observations.map((observation) => observation.operator.instance)).size;
    if (group.observations.length > 1) {
      group.planIndexById = new Map(
        group.observations.map((observation, index) => [observation.id, index]),
      );
      group.firstObservationIdByInstance = new Map();
      for (const observation of group.observations) {
        if (!group.firstObservationIdByInstance.has(observation.operator.instance)) {
          group.firstObservationIdByInstance.set(observation.operator.instance, observation.id);
        }
      }
    }
    const quantitative = group.observations.length > 0 && metricQuantityKind(group.observations[0]!.observation.value) !== null;
    group.scale = metricScale(comparable, quantitative, group.observations);
    group.canSortByValue = comparable && quantitative && group.observations.length >= 2;
  }

  const metricKeys = groups.map((group) => group.option);

  return {
    summary: {
      operatorCount: metrics.operators.length,
      observationCount: metrics.observations.length,
      metricKeyCount: groups.length,
    },
    metricKeys,
    findMetricIds(query) {
      const normalized = query.trim().toLowerCase();
      if (!normalized) return metricKeys.map((metric) => metric.id);
      return metricKeys
        .filter((metric) => metricSearchFields(metric).some((field) => (
          field.toLowerCase().includes(normalized)
        )))
        .map((metric) => metric.id);
    },
    frame(request) {
      const group = groupsById.get(request.metricId ?? "") ?? groups[0] ?? null;
      if (!group) return emptyFrame(request.sort);

      const effectiveSort = request.sort === "valueDescending" && group.canSortByValue
        ? "valueDescending"
        : "planOrder";
      const ordered = effectiveSort === "valueDescending"
        ? valueOrder(group)
        : group.observations;
      const selectedObservationId = resolveSelection(
        group,
        request.selectedObservationId,
        request.selectedInstance,
      );
      const selectedIndex = orderedIndexFor(
        group,
        effectiveSort,
        selectedObservationId,
      );
      const activeObservationId = resolveActiveObservation(
        group,
        request.activeObservationId,
        selectedObservationId,
      );
      const activeIndex = orderedIndexFor(
        group,
        effectiveSort,
        activeObservationId,
      );
      const window = calculateWindow({
        itemCount: ordered.length,
        scrollTop: request.scrollTop,
        viewportHeight: request.viewportHeight,
      });
      const indexes = new Set<number>();
      for (let index = window.start; index < window.end; index += 1) indexes.add(index);
      if (selectedIndex >= 0) indexes.add(selectedIndex);
      if (activeIndex >= 0) indexes.add(activeIndex);

      return {
        metric: group.option,
        scale: group.scale,
        sort: effectiveSort,
        canSortByValue: group.canSortByValue,
        rows: [...indexes]
          .sort((left, right) => left - right)
          .map((index) => ({
            index,
            observation: ordered[index],
            ...relativeMagnitude(ordered[index], group.scale),
          })),
        observationCount: ordered.length,
        selectedObservationId,
        selectedIndex,
        activeObservationId,
        activeIndex,
        rowHeight: PROFILE_ROW_HEIGHT,
        totalHeight: window.totalHeight,
        clampedScrollTop: window.clampedScrollTop,
        maxScrollTop: window.maxScrollTop,
        navigation: navigationFor({
          ordered,
          activeIndex,
          viewportHeight: request.viewportHeight,
        }),
      };
    },
  };
}

function qualifiedMetricBucket(observation: RunEvidenceObservation) {
  let hash = 2_166_136_261;
  const add = (value: string) => {
    for (let index = 0; index < value.length; index += 1) {
      hash ^= value.charCodeAt(index);
      hash = Math.imul(hash, 16_777_619);
    }
    hash ^= 0xff;
    hash = Math.imul(hash, 16_777_619);
  };
  add(observation.name);
  add(observation.value.variant);
  add(observation.partition === undefined ? "partition:all" : `partition:${observation.partition}`);
  for (const label of observation.labels) {
    add(label.name);
    add(label.value);
  }
  return hash >>> 0;
}

function isSameQualifiedMetric(option: MetricKeyOption, observation: RunEvidenceObservation) {
  return option.name === observation.name
    && option.variant === observation.value.variant
    && option.partition === (observation.partition ?? null)
    && option.labels.length === observation.labels.length
    && option.labels.every((label, index) => (
      label.name === observation.labels[index].name && label.value === observation.labels[index].value
    ));
}

function metricSearchFields(metric: MetricKeyOption) {
  return [
    metric.name,
    metric.unit,
    metric.variant,
    metric.partition === null ? "" : String(metric.partition),
    ...metric.labels.flatMap((label) => [label.name, label.value]),
  ];
}

function metricScale(
  comparable: boolean,
  quantitative: boolean,
  observations: MetricProfileObservation[],
): MetricProfileScale {
  if (!comparable) {
    return { kind: "unavailable", reason: "incompleteCapture" };
  }
  if (!quantitative) {
    return { kind: "unavailable", reason: "nonQuantitativeUnit" };
  }
  if (observations.length < 2) {
    return { kind: "unavailable", reason: "insufficientObservations" };
  }
  // A count, gauge or time is a non-negative integer by its wire schema, and
  // one sequence shares one variant: each of these values is a quantity.
  const quantitativeValues = observations.map((observation) => observation.quantitativeValue!);
  const maximum = quantitativeValues.reduce(
    (current, value) => value > current ? value : current,
    0n,
  );
  if (maximum === 0n) {
    return { kind: "allZero", comparableObservationCount: observations.length };
  }
  const maximumIndex = quantitativeValues.findIndex((value) => value === maximum);
  return {
    kind: "relativeMaximum",
    maximumRaw: maximum.toString(),
    maximumObservationId: observations[maximumIndex].id,
    comparableObservationCount: observations.length,
  };
}

function relativeMagnitude(
  observation: MetricProfileObservation,
  scale: MetricProfileScale,
): Pick<MetricProfileRow, "relativeFraction" | "belowResolution"> {
  if (scale.kind === "allZero") {
    return { relativeFraction: 0, belowResolution: false };
  }
  if (scale.kind !== "relativeMaximum" || observation.quantitativeValue === null) {
    return { relativeFraction: null, belowResolution: false };
  }
  const maximum = BigInt(scale.maximumRaw.trim());
  if (observation.quantitativeValue === 0n) {
    return { relativeFraction: 0, belowResolution: false };
  }
  if (observation.quantitativeValue >= maximum) {
    return { relativeFraction: 1, belowResolution: false };
  }
  const precision = 1_000_000n;
  const scaled = (observation.quantitativeValue * precision) / maximum;
  if (scaled === 0n) {
    return { relativeFraction: 0, belowResolution: true };
  }
  return {
    relativeFraction: Number(scaled) / Number(precision),
    belowResolution: false,
  };
}

function valueOrder(group: InternalMetricGroup) {
  if (group.valueOrder && group.valueIndexById) return group.valueOrder;
  group.valueOrder = [...group.observations].sort((left, right) => {
    const leftValue = left.quantitativeValue!;
    const rightValue = right.quantitativeValue!;
    if (leftValue !== rightValue) return leftValue > rightValue ? -1 : 1;
    if (left.planOrder !== right.planOrder) return left.planOrder - right.planOrder;
    return left.metricOrder - right.metricOrder;
  });
  group.valueIndexById = new Map(
    group.valueOrder.map((observation, index) => [observation.id, index]),
  );
  return group.valueOrder;
}

function resolveSelection(
  group: InternalMetricGroup,
  selectedObservationId: string | null,
  selectedInstance: number | null,
) {
  if (selectedObservationId && planIndexFor(group, selectedObservationId) >= 0) {
    return selectedObservationId;
  }
  if (selectedInstance === null) return null;
  if (group.observations.length === 1) {
    return group.observations[0].operator.instance === selectedInstance
      ? group.observations[0].id
      : null;
  }
  return group.firstObservationIdByInstance!.get(selectedInstance) ?? null;
}

function planIndexFor(group: InternalMetricGroup, observationId: string) {
  if (group.observations.length === 1) {
    return group.observations[0].id === observationId ? 0 : -1;
  }
  return group.planIndexById!.get(observationId) ?? -1;
}

function resolveActiveObservation(
  group: InternalMetricGroup,
  activeObservationId: string | null,
  selectedObservationId: string | null,
) {
  if (activeObservationId && planIndexFor(group, activeObservationId) >= 0) {
    return activeObservationId;
  }
  return selectedObservationId;
}

function orderedIndexFor(
  group: InternalMetricGroup,
  sort: MetricProfileSort,
  observationId: string | null,
) {
  if (!observationId) return -1;
  return sort === "valueDescending"
    ? group.valueIndexById!.get(observationId) ?? -1
    : planIndexFor(group, observationId);
}

function calculateWindow({
  itemCount,
  scrollTop,
  viewportHeight,
}: {
  itemCount: number;
  scrollTop: number;
  viewportHeight: number;
}) {
  const safeItemCount = Math.max(0, Math.floor(itemCount));
  const safeViewportHeight = Math.max(0, viewportHeight);
  const totalHeight = safeItemCount * PROFILE_ROW_HEIGHT;
  const maxScrollTop = Math.max(0, totalHeight - safeViewportHeight);
  const clampedScrollTop = clamp(scrollTop, 0, maxScrollTop);
  if (safeItemCount === 0) {
    return { start: 0, end: 0, totalHeight, maxScrollTop, clampedScrollTop: 0 };
  }
  const firstVisible = Math.floor(clampedScrollTop / PROFILE_ROW_HEIGHT);
  const visibleCount = Math.max(1, Math.ceil(safeViewportHeight / PROFILE_ROW_HEIGHT));
  const start = Math.max(0, firstVisible - PROFILE_OVERSCAN);
  const end = Math.min(
    safeItemCount,
    firstVisible + visibleCount + PROFILE_OVERSCAN,
  );
  return { start, end, totalHeight, maxScrollTop, clampedScrollTop };
}

function navigationFor({
  ordered,
  activeIndex,
  viewportHeight,
}: {
  ordered: MetricProfileObservation[];
  activeIndex: number;
  viewportHeight: number;
}): MetricProfileFrame["navigation"] {
  const lastIndex = ordered.length - 1;
  const pageSize = Math.max(1, Math.floor(viewportHeight / PROFILE_ROW_HEIGHT));
  const target = (index: number): MetricProfileNavigationTarget | null => {
    if (index < 0 || index > lastIndex) return null;
    const maxScrollTop = Math.max(0, ordered.length * PROFILE_ROW_HEIGHT - viewportHeight);
    return {
      id: ordered[index].id,
      instance: ordered[index].operator.instance,
      index,
      centeredScrollTop: clamp(
        index * PROFILE_ROW_HEIGHT - (viewportHeight - PROFILE_ROW_HEIGHT) / 2,
        0,
        maxScrollTop,
      ),
    };
  };
  return {
    current: target(activeIndex),
    first: target(0),
    previous: target(activeIndex < 0 ? lastIndex : Math.max(0, activeIndex - 1)),
    next: target(activeIndex < 0 ? 0 : Math.min(lastIndex, activeIndex + 1)),
    last: target(lastIndex),
    pageUp: target(activeIndex < 0 ? 0 : Math.max(0, activeIndex - pageSize)),
    pageDown: target(activeIndex < 0 ? 0 : Math.min(lastIndex, activeIndex + pageSize)),
  };
}

function emptyFrame(sort: MetricProfileSort): MetricProfileFrame {
  return {
    metric: null,
    scale: null,
    sort,
    canSortByValue: false,
    rows: [],
    observationCount: 0,
    selectedObservationId: null,
    selectedIndex: -1,
    activeObservationId: null,
    activeIndex: -1,
    rowHeight: PROFILE_ROW_HEIGHT,
    totalHeight: 0,
    clampedScrollTop: 0,
    maxScrollTop: 0,
    navigation: {
      current: null,
      first: null,
      previous: null,
      next: null,
      last: null,
      pageUp: null,
      pageDown: null,
    },
  };
}
