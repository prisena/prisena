/**
 * Where a scroll box rests after revealing one item: unchanged while the item
 * is already wholly in view, otherwise with the item in the middle of the box,
 * which is Code-OSS's `reveal(element, 0.5)` for a tree row that is not fully
 * visible. Offsets are in the box's own scroll coordinates.
 */
export function centredRevealScrollTop(
  item: { readonly top: number; readonly height: number },
  box: { readonly scrollTop: number; readonly height: number },
): number | null {
  if (item.top >= box.scrollTop && item.top + item.height <= box.scrollTop + box.height) return null;
  return Math.max(0, Math.round(item.top - (box.height - item.height) / 2));
}
