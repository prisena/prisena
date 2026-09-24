export type VirtualRowKey = string | number;
export type VirtualSortValue = string | number | boolean | null | undefined;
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
  if (typeof left === "number" && typeof right === "number") {
    compared = left - right;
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
