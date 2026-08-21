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

describe("VirtualTable row ordering", () => {
  test("sorts a flat current window without hierarchy semantics", () => {
    const ordered = orderVirtualRows({
      rows: treeRows,
      rowKey: (row) => row.id,
      sortValue: (row) => row.value,
      direction: "ascending",
    });

    expect(ordered.map(({ row }) => row.id)).toEqual([
      "a-child",
      "z-child-1",
      "z-child-2",
      "root-a",
      "root-z",
    ]);
  });

  test("sorts siblings while keeping every parent subtree contiguous", () => {
    const ordered = orderVirtualRows({
      rows: treeRows,
      rowKey: (row) => row.id,
      sortValue: (row) => row.value,
      direction: "ascending",
      hierarchy: { parentKey: (row) => row.parentId },
    });

    expect(ordered.map(({ row }) => row.id)).toEqual([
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
    const ordered = orderVirtualRows({
      rows: malformed,
      rowKey: (row) => row.id,
      sortValue: (row) => row.value,
      direction: "ascending",
      hierarchy: { parentKey: (row) => row.parentId },
    });

    expect(ordered.map(({ row }) => row.id)).toEqual(["child", "root"]);
  });
});
