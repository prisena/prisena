export interface PageWindow {
  first: number;
  last: number;
  page: number;
  pageCount: number;
  previousOffset: number;
  nextOffset: number;
  hasPrevious: boolean;
  hasNext: boolean;
}

export function pageWindow({
  offset,
  limit,
  total,
  itemCount,
  nextOffset = offset + limit,
}: {
  offset: number;
  limit: number;
  total: number;
  itemCount: number;
  nextOffset?: number;
}): PageWindow {
  const safeLimit = Math.max(1, limit);
  const safeOffset = Math.max(0, offset);
  const safeTotal = Math.max(0, total);
  const last = Math.min(safeOffset + Math.max(0, itemCount), safeTotal);
  return {
    first: safeTotal === 0 ? 0 : safeOffset + 1,
    last,
    page: Math.floor(safeOffset / safeLimit) + 1,
    pageCount: Math.max(1, Math.ceil(safeTotal / safeLimit)),
    previousOffset: Math.max(0, safeOffset - safeLimit),
    nextOffset: Math.max(safeOffset, nextOffset),
    hasPrevious: safeOffset > 0,
    hasNext: itemCount > 0 && last < safeTotal,
  };
}
