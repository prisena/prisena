import type {
  PlanCompleteness,
  PlanProjection,
  PlanProjectionNode,
  RunEvidenceSummary,
} from "../../types";
import { clamp } from "../../shared/math";
import {
  metricExactText,
  metricRecorded,
  metricUnit,
  nodeObservations,
  nodeSummaries,
  type MetricUnit,
  type MetricValue,
  type RunMetricsIndex,
} from "../../workbench/runMetrics";
import { orderPlanNodes, type OrderedPlanNode } from "./planModel";

export const PLAN_MAP_CARD_WIDTH = 540;
export const PLAN_MAP_INDENT = 22;
const PLAN_MAP_HORIZONTAL_PADDING = 28;
const PLAN_MAP_PATH_NODE_LIMIT = 5;
const PLAN_MAP_OVERVIEW_BIN_LIMIT = 64;

export interface CompiledPlanMapItem extends OrderedPlanNode {
  descendantCount: number;
  positionInSet: number;
  setSize: number;
  searchText: string;
  /** The card's metric reading, computed once when the Map compiles. */
  metricPreview: PlanMapMetricPreview;
}

export interface CompiledPlanMap {
  artifactId: string;
  completeness: PlanCompleteness;
  items: CompiledPlanMapItem[];
  byId: ReadonlyMap<string, CompiledPlanMapItem>;
  contentWidth: number;
  foldable: boolean;
}

export interface PlanMapNodeReference {
  artifactId: string;
  nodeId: string;
}

export interface PlanMapPathNodeToken {
  kind: "node";
  nodeId: string;
  nativeKind: string;
  nativeLabel: string;
  position: number;
  current: boolean;
}

export interface PlanMapPathGapToken {
  kind: "gap";
  omittedCount: number;
}

export type PlanMapPathToken = PlanMapPathNodeToken | PlanMapPathGapToken;

export type PlanMapSelectedPath =
  | {
      kind: "capturedPath";
      nodeIds: string[];
      tokens: PlanMapPathToken[];
      totalCount: number;
      completeness: PlanCompleteness;
    }
  | {
      kind: "none";
      nodeIds: [];
      tokens: [];
    }
  | {
      kind: "unavailable";
      reason: "generalGraph";
      nodeIds: [];
      tokens: [];
    };

export interface PlanMapOverviewMatchBin {
  binIndex: number;
  matchCount: number;
  startRatio: number;
  endRatio: number;
}

export interface PlanMapOverview {
  binCount: number;
  matchBins: PlanMapOverviewMatchBin[];
  selectedRatio: number | null;
}

/**
 * What a Map card states of its operator's metrics: nothing where its phase
 * reads none (every phase but the Executed one, and a Run that kept no
 * metrics), that its Operator Instance reported none, or one engine Metric
 * Summary of it (ADR-0182 decision 4) with its first `output_rows`.
 */
export type PlanMapMetricPreview =
  | { kind: "absent" }
  | { kind: "none"; observationCount: number }
  | {
      kind: "summary";
      summary: RunEvidenceSummary;
      summaryIndex: number;
      summaryCount: number;
      observationCount: number;
      outputRows: { summary: RunEvidenceSummary; summaryIndex: number } | null;
    };

const ABSENT_PREVIEW: PlanMapMetricPreview = Object.freeze({ kind: "absent" });

export interface DerivedPlanMap {
  visibleItems: CompiledPlanMapItem[];
  connectors: PlanMapConnector[];
  matchIds: string[];
  hiddenCapturedMatchCount: number;
  hiddenCapturedMatchCountByCollapsedNodeId: ReadonlyMap<string, number>;
  hiddenCount: number;
  contentWidth: number;
}

/**
 * One captured input edge in the currently visible tree/forest projection.
 * General graphs deliberately expose no tree connector: choosing one parent
 * there would turn an arbitrary traversal into invented topology.
 */
export interface PlanMapConnector {
  sourceId: string;
  targetId: string;
  sourceIndex: number;
  targetIndex: number;
  sourceDepth: number;
  targetDepth: number;
}

export interface PlanMapWindow {
  start: number;
  end: number;
  totalHeight: number;
  clampedScrollTop: number;
  maxScrollTop: number;
}

export function compilePlanMap(projection: PlanProjection, metrics: RunMetricsIndex | null = null): CompiledPlanMap {
  const ordered = orderPlanNodes(projection);
  const siblingGroups = new Map<string, OrderedPlanNode[]>();

  for (const item of ordered) {
    const key = item.parentId ?? "\u0000root";
    const siblings = siblingGroups.get(key) ?? [];
    siblings.push(item);
    siblingGroups.set(key, siblings);
  }
  const siblingPositions = new Map<string, { positionInSet: number; setSize: number }>();
  for (const siblings of siblingGroups.values()) {
    siblings.forEach((sibling, index) => {
      siblingPositions.set(sibling.node.id, {
        positionInSet: index + 1,
        setSize: siblings.length,
      });
    });
  }

  const descendantCounts = calculateDescendantCounts(ordered);
  const items = ordered.map((item, index) => {
    const siblingPosition = siblingPositions.get(item.node.id) ?? {
      positionInSet: 1,
      setSize: 1,
    };
    return {
      ...item,
      descendantCount: descendantCounts[index] ?? 0,
      ...siblingPosition,
      searchText: planNodeSearchText(item.node),
      metricPreview: metrics === null ? ABSENT_PREVIEW
        : planMapMetricPreview(nodeSummaries(metrics, item.node), nodeObservations(metrics, item.node).length),
    };
  });
  const foldable = isFoldableTreeProjection(projection);

  return {
    artifactId: projection.derivedFrom,
    completeness: projection.completeness,
    items,
    byId: new Map(items.map((item) => [item.node.id, item])),
    contentWidth: foldable ? contentWidthFor(items) : contentWidthFor([]),
    foldable,
  };
}

export function derivePlanMap(
  map: CompiledPlanMap,
  collapsedNodeIds: ReadonlySet<string>,
  query: string,
): DerivedPlanMap {
  const normalizedQuery = normalizeSearchQuery(query);
  const hiddenOwnerById = new Map<string, string | null>();
  const hiddenCapturedMatchCountByCollapsedNodeId = new Map<string, number>();
  const visibleItems: CompiledPlanMapItem[] = [];
  const matchIds: string[] = [];
  let hiddenCapturedMatchCount = 0;
  let hiddenCount = 0;

  for (const item of map.items) {
    const matched = Boolean(
      normalizedQuery && item.searchText.includes(normalizedQuery),
    );
    if (matched) matchIds.push(item.node.id);

    const inheritedHiddenOwner = map.foldable && item.parentId
      ? hiddenOwnerById.get(item.parentId) ?? null
      : null;
    const hiddenOwnerId = map.foldable && item.parentId
      ? inheritedHiddenOwner
        ?? (collapsedNodeIds.has(item.parentId) ? item.parentId : null)
      : null;
    hiddenOwnerById.set(item.node.id, hiddenOwnerId);

    if (!hiddenOwnerId) {
      visibleItems.push(item);
      continue;
    }

    hiddenCount += 1;
    if (!matched) continue;
    hiddenCapturedMatchCount += 1;
    hiddenCapturedMatchCountByCollapsedNodeId.set(
      hiddenOwnerId,
      (hiddenCapturedMatchCountByCollapsedNodeId.get(hiddenOwnerId) ?? 0) + 1,
    );
  }

  const visibleIndexById = new Map(
    visibleItems.map((item, index) => [item.node.id, index]),
  );
  const connectors = map.foldable
    ? visibleItems.flatMap((item, targetIndex): PlanMapConnector[] => {
      if (!item.parentId) return [];
      const sourceIndex = visibleIndexById.get(item.parentId);
      if (sourceIndex === undefined) return [];
      const source = visibleItems[sourceIndex];
      if (!source) return [];
      return [{
        sourceId: source.node.id,
        targetId: item.node.id,
        sourceIndex,
        targetIndex,
        sourceDepth: source.depth,
        targetDepth: item.depth,
      }];
    })
    : [];

  return {
    visibleItems,
    connectors,
    matchIds,
    hiddenCapturedMatchCount,
    hiddenCapturedMatchCountByCollapsedNodeId,
    hiddenCount,
    contentWidth: map.foldable ? contentWidthFor(visibleItems) : contentWidthFor([]),
  };
}

export function planMapAncestorIds(map: CompiledPlanMap, nodeId: string) {
  if (!map.foldable || !map.byId.has(nodeId)) return [];
  const ancestors: string[] = [];
  const visited = new Set<string>();
  let parentId = map.byId.get(nodeId)?.parentId ?? null;
  while (parentId && !visited.has(parentId)) {
    visited.add(parentId);
    ancestors.unshift(parentId);
    parentId = map.byId.get(parentId)?.parentId ?? null;
  }
  return ancestors;
}

/**
 * Resolve one Artifact-local path from captured input edges.
 *
 * Only a tree or forest has a unique parent chain. Traversal parents in a
 * general graph are implementation details, so this interface fails closed
 * instead of turning one arbitrary traversal into Plan evidence.
 */
export function planMapSelectedPath(
  map: CompiledPlanMap,
  reference: PlanMapNodeReference | null,
): PlanMapSelectedPath {
  if (
    !reference
    || reference.artifactId !== map.artifactId
    || !map.byId.has(reference.nodeId)
  ) {
    return { kind: "none", nodeIds: [], tokens: [] };
  }
  if (!map.foldable) {
    return {
      kind: "unavailable",
      reason: "generalGraph",
      nodeIds: [],
      tokens: [],
    };
  }

  const nodeIds = [
    ...planMapAncestorIds(map, reference.nodeId),
    reference.nodeId,
  ];
  const visibleIndexes = boundedPathIndexes(nodeIds.length);
  const tokens: PlanMapPathToken[] = [];
  let previousIndex = -1;

  for (const index of visibleIndexes) {
    const omittedCount = index - previousIndex - 1;
    if (omittedCount > 0) tokens.push({ kind: "gap", omittedCount });
    const item = map.byId.get(nodeIds[index]);
    if (item) {
      tokens.push({
        kind: "node",
        nodeId: item.node.id,
        nativeKind: item.node.nativeKind,
        nativeLabel: item.node.nativeLabel,
        position: index + 1,
        current: index === nodeIds.length - 1,
      });
    }
    previousIndex = index;
  }

  return {
    kind: "capturedPath",
    nodeIds,
    tokens,
    totalCount: nodeIds.length,
    completeness: map.completeness,
  };
}

/**
 * Reduce positions in the current visible Map order to bounded navigation
 * markers. This intentionally carries no edge, depth, or topology semantics.
 */
export function derivePlanMapOverview({
  itemCount,
  matchIndexes,
  selectedIndex,
  maxBins = PLAN_MAP_OVERVIEW_BIN_LIMIT,
}: {
  itemCount: number;
  matchIndexes: readonly number[];
  selectedIndex: number | null;
  maxBins?: number;
}): PlanMapOverview {
  const safeItemCount = safeNonNegativeInteger(itemCount, 0);
  const safeMaxBins = Math.max(
    1,
    safeNonNegativeInteger(maxBins, PLAN_MAP_OVERVIEW_BIN_LIMIT),
  );
  const binCount = Math.min(safeItemCount, safeMaxBins);

  if (binCount === 0) {
    return { binCount: 0, matchBins: [], selectedRatio: null };
  }

  const seenMatchIndexes = new Set<number>();
  const matchCountByBin = new Map<number, number>();
  for (const matchIndex of matchIndexes) {
    if (
      !isValidOverviewIndex(matchIndex, safeItemCount)
      || seenMatchIndexes.has(matchIndex)
    ) continue;
    seenMatchIndexes.add(matchIndex);
    const binIndex = overviewBinIndex(matchIndex, safeItemCount, binCount);
    matchCountByBin.set(binIndex, (matchCountByBin.get(binIndex) ?? 0) + 1);
  }

  const matchBins = [...matchCountByBin.entries()]
    .sort(([left], [right]) => left - right)
    .map(([binIndex, matchCount]): PlanMapOverviewMatchBin => ({
      binIndex,
      matchCount,
      startRatio: binIndex / binCount,
      endRatio: (binIndex + 1) / binCount,
    }));
  const selectedRatio = isValidOverviewIndex(selectedIndex, safeItemCount)
    ? safeItemCount === 1 ? 0 : selectedIndex / (safeItemCount - 1)
    : null;

  return { binCount, matchBins, selectedRatio };
}

/**
 * Select one engine Metric Summary for a compact Map-card preview: among the
 * summary-type metrics (the developer ones only when there are none), the
 * first in nanoseconds, else bytes, else rows, else the first at all, the
 * segment's order breaking ties; and beside it the first `output_rows`
 * summary. Nothing is merged, ranked by value or derived here; the summaries
 * are the Worker's, by the engine's own rule.
 */
export function planMapMetricPreview(
  summaries: readonly RunEvidenceSummary[],
  observationCount: number,
): PlanMapMetricPreview {
  if (summaries.length === 0) return { kind: "none", observationCount };
  const preferredUnits: MetricUnit[] = ["nanoseconds", "bytes", "rows"];
  const summaryType = summaries.filter((summary) => summary.metricType === "summary");
  const pool = summaryType.length > 0 ? summaryType : summaries;
  const chosen = preferredUnits.map((unit) => pool.find((summary) => metricUnit(summary.value) === unit))
    .find((summary) => summary !== undefined) ?? pool[0]!;
  const summaryIndex = summaries.indexOf(chosen);
  const outputRowsIndex = summaries.findIndex((summary) => summary.name === "output_rows");
  return {
    kind: "summary",
    summary: chosen,
    summaryIndex,
    summaryCount: summaries.length,
    observationCount,
    outputRows: outputRowsIndex >= 0 && outputRowsIndex !== summaryIndex
      ? { summary: summaries[outputRowsIndex]!, summaryIndex: outputRowsIndex }
      : null,
  };
}

/**
 * Add visual digit grouping without coercing authoritative metric text through
 * Number. The original string remains the evidence and is kept in data/title
 * attributes; non-decimal native values are returned unchanged.
 */
export function formatPlanMetricExactValue(value: string) {
  const match = /^([+-]?)(\d+)(\.\d+)?([eE][+-]?\d+)?$/.exec(value);
  if (!match) return value;
  const [, sign, integer, fraction = "", exponent = ""] = match;
  return `${sign}${integer.replace(/\B(?=(\d{3})+(?!\d))/g, ",")}${fraction}${exponent}`;
}

/**
 * A value's compact display: nanoseconds in milliseconds and other decimals
 * grouped, each from its exact digits without a JavaScript number, or `null`
 * where the value reads as not recorded (ADR-0180 decision 13) and its exact
 * value stays the evidence. A ratio, pruning parts and timestamps keep their
 * exact text; Custom has none of its own.
 */
export function formatPlanMetricDisplayValue(
  value: MetricValue,
): { value: string; unit: string } | null {
  if (!metricRecorded(value)) return null;
  const unit = metricUnit(value);
  const exact = metricExactText(value) ?? "";
  if (unit !== "nanoseconds") {
    return { value: unit === "timestamp" ? exact : formatPlanMetricExactValue(exact), unit };
  }
  const match = /^([+-]?)(\d+)$/.exec(exact);
  if (!match) return { value: exact, unit };
  const [, sign, digits] = match;
  const padded = digits.padStart(7, "0");
  const integer = padded.slice(0, -6).replace(/^0+(?=\d)/, "");
  const fraction = padded.slice(-6).replace(/0+$/, "");
  return {
    value: `${sign}${integer}${fraction ? `.${fraction}` : ""}`,
    unit: "ms",
  };
}

export function calculatePlanMapWindow({
  itemCount,
  scrollTop,
  viewportHeight,
  rowHeight,
  overscan,
}: {
  itemCount: number;
  scrollTop: number;
  viewportHeight: number;
  rowHeight: number;
  overscan: number;
}): PlanMapWindow {
  const safeItemCount = Math.max(0, Math.floor(itemCount));
  const safeRowHeight = positiveOr(rowHeight, 1);
  const safeViewportHeight = Math.max(0, finiteOr(viewportHeight, 0));
  const safeOverscan = Math.max(0, Math.floor(overscan));
  const totalHeight = safeItemCount * safeRowHeight;
  const maxScrollTop = Math.max(0, totalHeight - safeViewportHeight);
  const clampedScrollTop = clamp(finiteOr(scrollTop, 0), 0, maxScrollTop);
  const firstVisible = Math.floor(clampedScrollTop / safeRowHeight);
  const visibleCount = Math.max(1, Math.ceil(safeViewportHeight / safeRowHeight));
  const start = Math.max(0, firstVisible - safeOverscan);
  const end = Math.min(safeItemCount, firstVisible + visibleCount + safeOverscan);

  return { start, end, totalHeight, clampedScrollTop, maxScrollTop };
}

export function calculateFitWidthScale({
  contentWidth,
  viewportWidth,
  padding,
  minimum,
  maximum,
}: {
  contentWidth: number;
  viewportWidth: number;
  padding: number;
  minimum: number;
  maximum: number;
}) {
  const safeMinimum = positiveOr(minimum, 0.7);
  const safeMaximum = Math.max(safeMinimum, positiveOr(maximum, 1));
  const availableWidth = Math.max(1, finiteOr(viewportWidth, 0) - Math.max(0, padding));
  const safeContentWidth = positiveOr(contentWidth, availableWidth);
  return clamp(availableWidth / safeContentWidth, safeMinimum, safeMaximum);
}

/**
 * Reveal one selected Map card with the smallest horizontal movement.
 *
 * Cards that fit are brought fully inside the padded viewport. When a card is
 * wider than that viewport, its leading operator-identity edge is anchored at
 * the padding instead; forcing the trailing edge into view would hide the
 * native operator the selection refers to.
 */
export function revealPlanMapNodeScrollLeft({
  scrollLeft,
  viewportWidth,
  contentWidth,
  nodeLeft,
  nodeWidth,
  padding = 14,
}: {
  scrollLeft: number;
  viewportWidth: number;
  contentWidth: number;
  nodeLeft: number;
  nodeWidth: number;
  padding?: number;
}) {
  const safeViewportWidth = Math.max(0, finiteOr(viewportWidth, 0));
  const safeContentWidth = Math.max(0, finiteOr(contentWidth, 0));
  const maximum = Math.max(0, safeContentWidth - safeViewportWidth);
  const current = clamp(finiteOr(scrollLeft, 0), 0, maximum);
  const safeNodeLeft = clamp(finiteOr(nodeLeft, 0), 0, safeContentWidth);
  const safeNodeWidth = Math.max(0, finiteOr(nodeWidth, 0));
  if (safeViewportWidth <= 0 || safeNodeWidth <= 0) return current;

  const safePadding = Math.min(
    safeViewportWidth / 2,
    Math.max(0, finiteOr(padding, 14)),
  );
  const availableWidth = Math.max(0, safeViewportWidth - safePadding * 2);
  if (safeNodeWidth > availableWidth) {
    return clamp(safeNodeLeft - safePadding, 0, maximum);
  }

  const visibleLeft = current + safePadding;
  const visibleRight = current + safeViewportWidth - safePadding;
  const nodeRight = safeNodeLeft + safeNodeWidth;
  if (safeNodeLeft < visibleLeft) {
    return clamp(safeNodeLeft - safePadding, 0, maximum);
  }
  if (nodeRight > visibleRight) {
    return clamp(nodeRight - safeViewportWidth + safePadding, 0, maximum);
  }
  return current;
}

export function centerPlanMapScroll({
  index,
  itemCount,
  rowHeight,
  viewportHeight,
}: {
  index: number;
  itemCount: number;
  rowHeight: number;
  viewportHeight: number;
}) {
  const safeRowHeight = positiveOr(rowHeight, 1);
  const safeViewportHeight = Math.max(0, finiteOr(viewportHeight, 0));
  const totalHeight = Math.max(0, itemCount) * safeRowHeight;
  const maximum = Math.max(0, totalHeight - safeViewportHeight);
  const centered = index * safeRowHeight - (safeViewportHeight - safeRowHeight) / 2;
  return clamp(centered, 0, maximum);
}

function planNodeSearchText(node: PlanProjectionNode) {
  return normalizeSearchQuery([
    node.nativeKind,
    node.nativeLabel,
  ].join(" "));
}

function boundedPathIndexes(length: number) {
  if (length <= PLAN_MAP_PATH_NODE_LIMIT) {
    return Array.from({ length }, (_, index) => index);
  }
  return [
    0,
    ...Array.from(
      { length: PLAN_MAP_PATH_NODE_LIMIT - 1 },
      (_, index) => length - PLAN_MAP_PATH_NODE_LIMIT + index + 1,
    ),
  ];
}

function normalizeSearchQuery(value: string) {
  return value.trim().toLowerCase();
}

function safeNonNegativeInteger(value: number, fallback: number) {
  if (!Number.isFinite(value)) return fallback;
  return Math.min(Number.MAX_SAFE_INTEGER, Math.max(0, Math.floor(value)));
}

function isValidOverviewIndex(
  value: number | null,
  itemCount: number,
): value is number {
  return value !== null
    && Number.isSafeInteger(value)
    && value >= 0
    && value < itemCount;
}

function overviewBinIndex(index: number, itemCount: number, binCount: number) {
  return Math.min(binCount - 1, Math.floor((index / itemCount) * binCount));
}

function calculateDescendantCounts(items: OrderedPlanNode[]) {
  const counts = new Array<number>(items.length).fill(0);
  const ancestors: number[] = [];
  for (let index = 0; index < items.length; index += 1) {
    while (
      ancestors.length > 0
      && items[ancestors[ancestors.length - 1]].depth >= items[index].depth
    ) {
      const ancestorIndex = ancestors.pop()!;
      counts[ancestorIndex] = index - ancestorIndex - 1;
    }
    ancestors.push(index);
  }
  while (ancestors.length > 0) {
    const ancestorIndex = ancestors.pop()!;
    counts[ancestorIndex] = items.length - ancestorIndex - 1;
  }
  return counts;
}

function contentWidthFor(items: ReadonlyArray<Pick<OrderedPlanNode, "depth">>) {
  return PLAN_MAP_HORIZONTAL_PADDING
    + PLAN_MAP_CARD_WIDTH
    + Math.max(0, ...items.map((item) => item.depth)) * PLAN_MAP_INDENT;
}

function isFoldableTreeProjection(projection: PlanProjection) {
  const nodeIds = new Set(projection.nodes.map((node) => node.id));
  const indegree = new Map<string, number>();
  const children = new Map<string, string[]>();

  for (const edge of projection.edges) {
    if (!nodeIds.has(edge.source) || !nodeIds.has(edge.target)) continue;
    const nextIndegree = (indegree.get(edge.target) ?? 0) + 1;
    if (nextIndegree > 1) return false;
    indegree.set(edge.target, nextIndegree);
    const nextChildren = children.get(edge.source) ?? [];
    nextChildren.push(edge.target);
    children.set(edge.source, nextChildren);
  }

  const visiting = new Set<string>();
  const visited = new Set<string>();
  const visit = (nodeId: string): boolean => {
    if (visiting.has(nodeId)) return false;
    if (visited.has(nodeId)) return true;
    visiting.add(nodeId);
    for (const childId of children.get(nodeId) ?? []) {
      if (!visit(childId)) return false;
    }
    visiting.delete(nodeId);
    visited.add(nodeId);
    return true;
  };

  return projection.nodes.every((node) => visit(node.id));
}

function finiteOr(value: number, fallback: number) {
  return Number.isFinite(value) ? value : fallback;
}

function positiveOr(value: number, fallback: number) {
  return Number.isFinite(value) && value > 0 ? value : fallback;
}
