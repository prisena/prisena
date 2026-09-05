/**
 * Whether a wheel gesture over the Pane's Tab strip should scroll it sideways,
 * and by how much. This is upstream's `scrollYToX` (`multiEditorTabsControl.ts`
 * passes it to the strip's `ScrollableElement`): the strip has nowhere to go
 * vertically, so a vertical wheel over it moves it horizontally instead.
 *
 * The mapping is deliberately narrow, because a wheel the strip does not use
 * belongs to the page. A strip that fits keeps no gesture at all, a wheel that
 * is already horizontal is the strip's own axis and needs no translation, and
 * a tie — including a wheel with no delta — is not read as vertical.
 */
export function tabStripWheelDelta({
  deltaX,
  deltaY,
  overflowing,
}: {
  deltaX: number;
  deltaY: number;
  overflowing: boolean;
}): number | null {
  if (!overflowing) return null;
  if (Math.abs(deltaY) <= Math.abs(deltaX)) return null;
  return deltaY;
}
