import type { ColumnChunkPage, ParquetLevels } from "../types";

/**
 * Column paths are structural addresses, so presentation can retain them after
 * the richer route-owned Column Chunk page moves to another bounded window.
 */
export type ParquetColumnPaths = Readonly<Record<number, string>>;

export function mergeParquetColumnPaths(
  current: ParquetColumnPaths,
  page: ColumnChunkPage,
): Record<number, string> {
  const next = { ...current };
  for (const column of page.items) {
    // Every Row Group follows the Parquet file's one leaf-schema order, so a
    // path belongs to the physical Column ordinal rather than one Row Group.
    next[column.ordinal] = column.path;
  }
  return next;
}

export function parquetColumnPath(
  levels: Pick<ParquetLevels, "columnPaths" | "columnChunks">,
  rowGroup: number,
  column: number,
): string | undefined {
  return levels.columnPaths[column]
    ?? levels.columnChunks[rowGroup]?.items.find(
      (item) => item.ordinal === column,
    )?.path;
}

export function hasParquetColumnPathRange(
  levels: Pick<ParquetLevels, "columnPaths" | "columnChunks">,
  rowGroup: number,
  start: number,
  end: number,
): boolean {
  for (let column = start; column < end; column += 1) {
    if (!parquetColumnPath(levels, rowGroup, column)) return false;
  }
  return true;
}
