import { describe, expect, test } from "bun:test";
import { orderVirtualRows } from "../src/components/table/virtualTableModel";

interface TreeRow {
  id: string;
  parentId: string | null;
  value: string;
}

const treeRows: TreeRow[] = [
  { id: "root-z", parentId: null, value: "z" },
  { id: "z-child-2", parentId: "root-z", value: "2" },
  { id: "z-child-1", parentId: "root-z", value: "1" },
  { id: "root-a", parentId: null, value: "a" },
  { id: "a-child", parentId: "root-a", value: "0" },
];

/** The ids of `rows` sorted ascending by value, optionally as a hierarchy. */
function orderedIds(rows: TreeRow[], hierarchical: boolean) {
  return orderVirtualRows({
    rows,
    rowKey: (row) => row.id,
    sortValue: (row) => row.value,
    direction: "ascending",
    hierarchy: hierarchical ? { parentKey: (row) => row.parentId } : undefined,
  }).map(({ row }) => row.id);
}

describe("VirtualTable row ordering", () => {
  test("sorts a flat current window without hierarchy semantics", () => {
    expect(orderedIds(treeRows, false)).toEqual([
      "a-child",
      "z-child-1",
      "z-child-2",
      "root-a",
      "root-z",
    ]);
  });

  test("compares mixed numeric keys without rounding large integers or moving missing values first", () => {
    const rows = [
      9_007_199_254_740_993n, 9_007_199_254_740_992,
      -9_007_199_254_740_993n, -9_007_199_254_740_992,
      1n, 1, 1.5, null, undefined,
    ].map((value, id) => ({ id, value }));
    const ordered = (direction: "ascending" | "descending") => orderVirtualRows({
      rows, rowKey: (row) => row.id, sortValue: (row) => row.value, direction,
    }).map(({ row }) => row.id);
    expect(ordered("ascending")).toEqual([2, 3, 4, 5, 6, 1, 0, 7, 8]);
    expect(ordered("descending")).toEqual([0, 1, 6, 4, 5, 3, 2, 7, 8]);
  });

  test("sorts siblings while keeping every parent subtree contiguous", () => {
    expect(orderedIds(treeRows, true)).toEqual([
      "root-a",
      "a-child",
      "root-z",
      "z-child-1",
      "z-child-2",
    ]);
  });

  test("fails malformed hierarchy references closed to source order", () => {
    const malformed = [
      { id: "child", parentId: "missing", value: "a" },
      { id: "root", parentId: null, value: "z" },
    ];

    expect(orderedIds(malformed, true)).toEqual(["child", "root"]);
  });
});
