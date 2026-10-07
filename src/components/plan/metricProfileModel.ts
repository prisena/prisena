import type {
  PlanMetricLabel,
  PlanMetricUnit,
  PlanProjection,
  PlanProjectionNode,
  RunMetric,
} from "../../types";
import { clamp } from "../../shared/math";
import { orderPlanNodes } from "./planModel";

/** Exact DataFusion names, in reading order; no inferred aliases or totals. */
export const PROFILE_KEY_METRICS = [
  "output_rows", "elapsed_compute", "bytes_scanned", "output_bytes",
  "peak_mem_used", "spill_count", "spilled_bytes",
] as const;

export function operatorProfileMetrics(node: PlanProjectionNode) {
  const keyMetrics = PROFILE_KEY_METRICS.flatMap(name => node.metrics.filter(metric => metric.name === name));
  const names = new Set<string>(PROFILE_KEY_METRICS);
  const otherMetrics = node.metrics.filter(metric => !names.has(metric.name));
  return { keyMetrics, otherMetrics };
}

export type MetricProfileSort = "planOrder" | "valueDescending";

export interface MetricKeyOption {
  id: string;
  name: string;
  unit: PlanMetricUnit;
  mode: RunMetric["mode"];
  scope: RunMetric["scope"];
  aggregation: RunMetric["aggregation"];
  partition?: number;
  labels: readonly PlanMetricLabel[];
  observationCount: number;
  reportedNodeCount: number;
}

export interface MetricProfileObservation {
  id: string;
  node: PlanProjectionNode;
  metric: RunMetric;
  planOrder: number;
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
        | "incompleteProjection"
        | "nonQuantitativeUnit"
        | "insufficientObservations"
        | "nonNumericValues"
        | "negativeValues";
    };

export interface MetricProfileRow {
  index: number;
  observation: MetricProfileObservation;
  relativeFraction: number | null;
  belowResolution: boolean;
}

export interface MetricProfileNavigationTarget {
  id: string;
  nodeId: string;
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
    capturedNodeCount: number;
    observationCount: number;
    metricKeyCount: number;
  };
  readonly metricKeys: readonly MetricKeyOption[];
  findMetricIds(query: string): string[];
  frame(request: {
    metricId: string | null;
    sort: MetricProfileSort;
    selectedObservationId: string | null;
    selectedNodeId: string | null;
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
  firstObservationIdByNodeId: Map<string, string> | null;
  valueOrder: MetricProfileObservation[] | null;
  valueIndexById: Map<string, number> | null;
  scale: MetricProfileScale;
  canSortByValue: boolean;
}

/**
 * Compiles one immutable Projection into a deep, in-process Profile module.
 * Qualified metric identity, comparison safety, cached ordering, navigation,
 * and the virtual window stay behind this small interface.
 */
export function createMetricProfileModel(
  projection: PlanProjection,
): MetricProfileModel {
  const groups: InternalMetricGroup[] = [];
  const groupsByIdentityBucket = new Map<number, InternalMetricGroup[]>();
  const groupsById = new Map<string, InternalMetricGroup>();
  let observationCount = 0;

  for (const { node, order: planOrder } of orderPlanNodes(projection)) {
    node.metrics.forEach((metric, metricOrder) => {
      const identityBucketId = qualifiedMetricBucket(metric);
      const identityBucket = groupsByIdentityBucket.get(identityBucketId) ?? [];
      let group = identityBucket.find((candidate) => (
        isSameQualifiedMetric(candidate.option, metric)
      ));
      if (!group) {
        const metricId = `metric:${groups.length}`;
        group = {
          option: {
            id: metricId,
            name: metric.name,
            unit: metric.unit,
            mode: metric.mode,
            scope: metric.scope,
            aggregation: metric.aggregation,
            ...(metric.partition === undefined ? {} : { partition: metric.partition }),
            labels: metric.labels,
            observationCount: 0,
            reportedNodeCount: 0,
          },
          observations: [],
          planIndexById: null,
          firstObservationIdByNodeId: null,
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

      const observation: MetricProfileObservation = {
        id: `observation:${observationCount}`,
        node,
        metric,
        planOrder,
        metricOrder,
        quantitativeValue: quantitativeMetricValue(metric),
      };
      group.observations.push(observation);
      observationCount += 1;
    });
  }

  for (const group of groups) {
    group.option.observationCount = group.observations.length;
    group.option.reportedNodeCount = group.observations.length === 1
      ? 1
      : new Set(group.observations.map((observation) => observation.node.id)).size;
    if (group.observations.length > 1) {
      group.planIndexById = new Map(
        group.observations.map((observation, index) => [observation.id, index]),
      );
      group.firstObservationIdByNodeId = new Map();
      for (const observation of group.observations) {
        if (!group.firstObservationIdByNodeId.has(observation.node.id)) {
          group.firstObservationIdByNodeId.set(observation.node.id, observation.id);
        }
      }
    }
    group.scale = metricScale(projection, group.option.unit, group.observations);
    group.canSortByValue = projection.completeness === "complete"
      && group.observations.length >= 2
      && isQuantitativeUnit(group.option.unit)
      && group.observations.every((observation) => observation.quantitativeValue !== null);
  }

  const metricKeys = groups.map((group) => group.option);

  return {
    summary: {
      capturedNodeCount: projection.nodes.length,
      observationCount,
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
        request.selectedNodeId,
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

function qualifiedMetricBucket(metric: RunMetric) {
  let hash = 2_166_136_261;
  const add = (value: string) => {
    for (let index = 0; index < value.length; index += 1) {
      hash ^= value.charCodeAt(index);
      hash = Math.imul(hash, 16_777_619);
    }
    hash ^= 0xff;
    hash = Math.imul(hash, 16_777_619);
  };
  add(metric.name);
  add(metric.unit);
  add(metric.mode);
  add(metric.scope);
  add(metric.aggregation);
  add(metric.partition === undefined ? "partition:absent" : `partition:${metric.partition}`);
  for (const label of metric.labels) {
    add(label.name);
    add(label.value);
  }
  return hash >>> 0;
}

function isSameQualifiedMetric(option: MetricKeyOption, metric: RunMetric) {
  return option.name === metric.name
    && option.unit === metric.unit
    && option.mode === metric.mode
    && option.scope === metric.scope
    && option.aggregation === metric.aggregation
    && option.partition === metric.partition
    && option.labels.length === metric.labels.length
    && option.labels.every((label, index) => (
      label.name === metric.labels[index].name && label.value === metric.labels[index].value
    ));
}

function metricSearchFields(metric: MetricKeyOption) {
  return [
    metric.name,
    metric.unit,
    metric.mode,
    metric.scope,
    metric.aggregation,
    metric.partition === undefined ? "" : String(metric.partition),
  ];
}

function quantitativeMetricValue(metric: RunMetric): bigint | null {
  if (!isQuantitativeUnit(metric.unit)) return null;
  const value = metric.value.trim();
  if (!/^-?\d+$/.test(value)) return null;
  try {
    return BigInt(value);
  } catch {
    return null;
  }
}

function isQuantitativeUnit(unit: PlanMetricUnit) {
  return unit === "rows"
    || unit === "bytes"
    || unit === "nanoseconds"
    || unit === "count";
}

function metricScale(
  projection: PlanProjection,
  unit: PlanMetricUnit,
  observations: MetricProfileObservation[],
): MetricProfileScale {
  if (projection.completeness !== "complete") {
    return { kind: "unavailable", reason: "incompleteProjection" };
  }
  if (!isQuantitativeUnit(unit)) {
    return { kind: "unavailable", reason: "nonQuantitativeUnit" };
  }
  if (observations.length < 2) {
    return { kind: "unavailable", reason: "insufficientObservations" };
  }
  const values = observations.map((observation) => observation.quantitativeValue);
  if (values.some((value) => value === null)) {
    return { kind: "unavailable", reason: "nonNumericValues" };
  }
  const quantitativeValues = values as bigint[];
  if (quantitativeValues.some((value) => value < 0n)) {
    return { kind: "unavailable", reason: "negativeValues" };
  }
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
    maximumRaw: observations[maximumIndex].metric.value,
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
  if (maximum <= 0n || observation.quantitativeValue < 0n) {
    return { relativeFraction: null, belowResolution: false };
  }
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
  selectedNodeId: string | null,
) {
  if (selectedObservationId && planIndexFor(group, selectedObservationId) >= 0) {
    return selectedObservationId;
  }
  if (!selectedNodeId) return null;
  if (group.observations.length === 1) {
    return group.observations[0].node.id === selectedNodeId
      ? group.observations[0].id
      : null;
  }
  return group.firstObservationIdByNodeId!.get(selectedNodeId) ?? null;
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
      nodeId: ordered[index].node.id,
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
