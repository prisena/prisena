export type VirtualRowKey = string | number;
export type VirtualSortValue = string | number | bigint | boolean | null | undefined;
export type VirtualSortDirection = "ascending" | "descending";

export interface VirtualHierarchicalSort<T> {
  /**
   * Identifies the visible parent row. `null` identifies a root. Every non-root
   * parent must be present in the current row window; malformed input fails
   * closed to source order.
   */
  parentKey(item: T): VirtualRowKey | null;
}

export interface IndexedVirtualRow<T> {
  row: T;
  sourceIndex: number;
}

export function nextVirtualRowIndex(
  currentIndex: number,
  key: string,
  itemCount: number,
  pageSize: number,
): number | null {
  if (itemCount <= 0) return null;
  const lastIndex = itemCount - 1;
  const boundedCurrent = Math.max(0, Math.min(lastIndex, currentIndex));
  const boundedPageSize = Math.max(1, pageSize);
  switch (key) {
    case "ArrowUp":
      return Math.max(0, boundedCurrent - 1);
    case "ArrowDown":
      return Math.min(lastIndex, boundedCurrent + 1);
    case "PageUp":
      return Math.max(0, boundedCurrent - boundedPageSize);
    case "PageDown":
      return Math.min(lastIndex, boundedCurrent + boundedPageSize);
    case "Home":
      return 0;
    case "End":
      return lastIndex;
    default:
      return null;
  }
}

/**
 * Orders one already-bounded row window. Hierarchical mode sorts only siblings,
 * then emits every parent immediately before its recursively ordered subtree.
 */
export function orderVirtualRows<T>({
  rows,
  rowKey,
  sortValue,
  direction,
  hierarchy,
}: {
  rows: readonly T[];
  rowKey(item: T, index: number): VirtualRowKey;
  sortValue?(item: T): VirtualSortValue;
  direction: VirtualSortDirection;
  hierarchy?: VirtualHierarchicalSort<T>;
}): IndexedVirtualRow<T>[] {
  const indexed = rows.map((row, sourceIndex) => ({ row, sourceIndex }));
  if (!sortValue) return indexed;
  const compare = (left: IndexedVirtualRow<T>, right: IndexedVirtualRow<T>) => {
    const compared = compareSortValues(
      sortValue(left.row),
      sortValue(right.row),
      direction,
    );
    return compared || left.sourceIndex - right.sourceIndex;
  };
  if (!hierarchy) return indexed.sort(compare);
  return orderHierarchy(indexed, rowKey, hierarchy, compare);
}

function orderHierarchy<T>(
  indexed: IndexedVirtualRow<T>[],
  rowKey: (item: T, index: number) => VirtualRowKey,
  hierarchy: VirtualHierarchicalSort<T>,
  compare: (left: IndexedVirtualRow<T>, right: IndexedVirtualRow<T>) => number,
) {
  interface HierarchyNode {
    indexedRow: IndexedVirtualRow<T>;
    key: VirtualRowKey;
    parentKey: VirtualRowKey | null;
  }

  const nodes: HierarchyNode[] = [];
  const nodesByKey = new Map<VirtualRowKey, HierarchyNode>();
  for (const indexedRow of indexed) {
    const key = rowKey(indexedRow.row, indexedRow.sourceIndex);
    if (nodesByKey.has(key)) return indexed;
    const node = {
      indexedRow,
      key,
      parentKey: hierarchy.parentKey(indexedRow.row),
    };
    nodes.push(node);
    nodesByKey.set(key, node);
  }

  for (const node of nodes) {
    if (node.parentKey === null) continue;
    if (node.parentKey === node.key || !nodesByKey.has(node.parentKey)) return indexed;
    const ancestors = new Set<VirtualRowKey>([node.key]);
    let cursor: HierarchyNode | undefined = node;
    while (cursor.parentKey !== null) {
      if (ancestors.has(cursor.parentKey)) return indexed;
      ancestors.add(cursor.parentKey);
      cursor = nodesByKey.get(cursor.parentKey);
      if (!cursor) return indexed;
    }
  }

  const children = new Map<VirtualRowKey | null, HierarchyNode[]>();
  for (const node of nodes) {
    const siblings = children.get(node.parentKey) ?? [];
    siblings.push(node);
    children.set(node.parentKey, siblings);
  }
  for (const siblings of children.values()) {
    siblings.sort((left, right) => compare(left.indexedRow, right.indexedRow));
  }

  const ordered: IndexedVirtualRow<T>[] = [];
  const append = (node: HierarchyNode) => {
    ordered.push(node.indexedRow);
    for (const child of children.get(node.key) ?? []) append(child);
  };
  for (const root of children.get(null) ?? []) append(root);
  return ordered.length === indexed.length ? ordered : indexed;
}

function compareSortValues(
  left: VirtualSortValue,
  right: VirtualSortValue,
  direction: VirtualSortDirection,
) {
  const leftMissing = left === null || left === undefined;
  const rightMissing = right === null || right === undefined;
  if (leftMissing || rightMissing) {
    if (leftMissing && rightMissing) return 0;
    return leftMissing ? 1 : -1;
  }
  let compared: number;
  if ((typeof left === "number" || typeof left === "bigint")
    && (typeof right === "number" || typeof right === "bigint")) {
    compared = left < right ? -1 : left > right ? 1 : 0;
  } else if (typeof left === "boolean" && typeof right === "boolean") {
    compared = Number(left) - Number(right);
  } else {
    compared = String(left).localeCompare(String(right), undefined, {
      numeric: true,
      sensitivity: "base",
    });
  }
  return direction === "ascending" ? compared : -compared;
}

export interface ColumnWidthInput {
  readonly key: string;
  readonly initial: number;
  readonly min: number;
  readonly max: number;
  readonly grow: number;
  /** A width the reader set by hand; such a column neither grows nor gives way. */
  readonly manual?: number;
}

export interface ResolvedColumnWidth {
  key: string;
  width: number;
}

/**
 * How far past its body a table's columns may run before it scrolls sideways
 * rather than giving the pixels back: about one scrollbar's width. A whole
 * scrollbar for a pixel or two of travel was the one thing on the table that
 * moved nothing.
 */
export const NEAR_FIT_TOLERANCE = 8;

/**
 * Column widths for a body of `availableWidth`. Growing columns share the
 * spare width in whole pixels; a near fit takes its few pixels back from the
 * columns sized automatically, never below their minimum and never from a
 * column the reader sized. Anything wider scrolls.
 */
export function resolveColumnWidths(
  columns: readonly ColumnWidthInput[],
  availableWidth: number,
): { items: ResolvedColumnWidth[]; byKey: Record<string, number>; total: number } {
  const items = columns.map((column) => ({
    key: column.key,
    width: Math.max(column.manual ?? column.initial, column.min),
    min: column.min,
    max: column.max,
    grow: column.manual !== undefined ? 0 : Math.max(0, column.grow),
    manual: column.manual !== undefined,
  }));
  let remaining = Math.max(0, availableWidth - items.reduce((sum, item) => sum + item.width, 0));
  let candidates = items.filter((item) => item.grow > 0 && item.width < item.max);
  while (remaining > 0.5 && candidates.length > 0) {
    const totalWeight = candidates.reduce((sum, item) => sum + item.grow, 0);
    let consumed = 0;
    for (const item of candidates) {
      const addition = Math.min(remaining * (item.grow / totalWeight), item.max - item.width);
      item.width += addition;
      consumed += addition;
    }
    if (consumed < 0.5) break;
    remaining -= consumed;
    candidates = candidates.filter((item) => item.width < item.max - 0.5);
  }
  // Whole pixels: a fractional total rounds the body's scroll width up past
  // its client width.
  for (const item of items) if (item.grow > 0) item.width = Math.floor(item.width);
  let excess = items.reduce((sum, item) => sum + item.width, 0) - availableWidth;
  if (availableWidth > 0 && excess > 0 && excess <= NEAR_FIT_TOLERANCE) {
    const automatic = items.filter((item) => !item.manual);
    const givers = [...automatic.filter((item) => item.grow > 0), ...automatic.filter((item) => item.grow === 0).reverse()];
    for (const item of givers) {
      const give = Math.min(excess, item.width - item.min);
      if (give > 0) {
        item.width -= give;
        excess -= give;
      }
      if (excess <= 0) break;
    }
  }
  const resolved = items.map(({ key, width }) => ({ key, width }));
  return {
    items: resolved,
    byKey: Object.fromEntries(resolved.map((item) => [item.key, item.width])),
    total: resolved.reduce((sum, item) => sum + item.width, 0),
  };
}
