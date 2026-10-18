/**
 * Where the rows of one of Profile's long lists sit (#655 Q4: no paging, no
 * cap). Engines stop laying out an element at about 33.5 million CSS pixels
 * (Chrome clamps `scrollHeight` there, WebKit's layout units end there), so
 * 26-pixel rows would leave every row past about 1.29 million out of reach.
 * Rows are laid out in at most `MAX_SCROLL_HEIGHT` pixels instead: up to it a
 * scroll position is the rows' own offset; past it each scroll pixel stands
 * for `scale` pixels of rows, so the first scroll position shows the first
 * row and the last shows the last, and the rows in view — the "a–b of N" a
 * list states — are always exact. Pure; the views supply what they measure.
 */

/** The tallest the rows are laid out, well inside every engine's limit. */
export const MAX_SCROLL_HEIGHT = 15_000_000;

export interface VirtualGeometry {
  readonly count: number;
  readonly rowHeight: number;
  /** The height the rows are seen in: the scroller's less any sticky header. */
  readonly viewport: number;
  /** The height the rows are laid out in: their own, or the most that is laid out. */
  readonly bodyHeight: number;
  /** Row pixels per scroll pixel: 1 until the rows outgrow `MAX_SCROLL_HEIGHT`. */
  readonly scale: number;
}

export function virtualGeometry(count: number, rowHeight: number, viewport: number, cap = MAX_SCROLL_HEIGHT): VirtualGeometry {
  const rows = Math.max(0, count) * rowHeight;
  const bodyHeight = Math.min(rows, cap);
  const rowsReach = Math.max(0, rows - viewport);
  const scrollReach = Math.max(0, bodyHeight - viewport);
  const scale = scrollReach > 0 && rowsReach > scrollReach ? rowsReach / scrollReach : 1;
  return { count: Math.max(0, count), rowHeight, viewport, bodyHeight, scale };
}

/** The farthest a scroll position can go. */
export function scrollReach(geometry: VirtualGeometry): number {
  return Math.max(0, geometry.bodyHeight - geometry.viewport);
}

/** How far into the rows a scroll position shows, in row pixels. */
export function rowsOffset(geometry: VirtualGeometry, scrollTop: number): number {
  const reach = Math.max(0, geometry.count * geometry.rowHeight - geometry.viewport);
  return Math.min(reach, Math.max(0, scrollTop * geometry.scale));
}

/** The rows one scroll position shows (1-based, inclusive) and the window drawn around them (0-based, end exclusive). */
export function virtualRows(geometry: VirtualGeometry, scrollTop: number, overscan: number) {
  const { count, rowHeight, viewport } = geometry;
  const offset = rowsOffset(geometry, scrollTop);
  const first = Math.min(count, Math.max(0, Math.floor(offset / rowHeight)));
  const visibleEnd = Math.min(count, Math.ceil((offset + viewport) / rowHeight));
  return {
    offset,
    start: Math.max(0, first - overscan),
    end: Math.min(count, visibleEnd + overscan),
    first: count === 0 ? 0 : first + 1,
    last: count === 0 ? 0 : Math.max(first + 1, visibleEnd),
  };
}

/** Where row `index` is laid out in the rows' body at one scroll position. */
export function rowTop(geometry: VirtualGeometry, scrollTop: number, index: number): number {
  if (geometry.scale === 1) return index * geometry.rowHeight;
  // Past the cap the rows in view are laid out where the scroll position puts them.
  return scrollTop + index * geometry.rowHeight - rowsOffset(geometry, scrollTop);
}

/**
 * The scroll position that brings row `index` wholly into view with the
 * least movement, or `scrollTop` when it is in view. Past the cap a scroll
 * position may land a pixel off, which moves the rows by up to `scale`
 * pixels: that much margin keeps the row whole.
 */
export function revealScrollTop(geometry: VirtualGeometry, scrollTop: number, index: number): number {
  const { rowHeight, viewport, scale } = geometry;
  const offset = rowsOffset(geometry, scrollTop);
  const top = index * rowHeight;
  const bottom = top + rowHeight;
  const margin = scale === 1 ? 0 : Math.ceil(scale);
  let target: number | null = null;
  if (top < offset + margin) target = top - margin;
  else if (bottom > offset + viewport - margin) target = bottom - viewport + margin;
  if (target === null) return scrollTop;
  return Math.min(scrollReach(geometry), Math.max(0, target / scale));
}

/**
 * One axis of a window over cells that scroll both ways (#655 D3, the heat
 * cells): `count` cells `pitch` pixels apart after a `lead` that sticky heads
 * cover, seen in `size` pixels of the scroller — or in `fallback` cells
 * before anything is laid out. Each axis is laid out as a list's rows are,
 * past `MAX_SCROLL_HEIGHT` too, so `virtualRows`, `rowTop` and
 * `revealScrollTop` read it as they read a list.
 */
export function axisGeometry(count: number, pitch: number, lead: number, size: number, fallback: number): VirtualGeometry {
  const seen = size > 0 ? size - lead : fallback * pitch;
  return virtualGeometry(count, pitch, Math.max(pitch, seen));
}
