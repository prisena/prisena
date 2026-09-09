import { useEffect } from "react";

/**
 * Marks a Shell region that takes no text selection.
 *
 * The CSS uses `user-select: none`, also prefixed for WKWebView. That is
 * enough for a drag: nothing in the region highlights. It is not enough for
 * a repeat click. Faced with a point it may not select, the engine looks past the
 * region for the nearest selectable text and selects a word there, so
 * double-clicking a breadcrumb highlights a word in the page beneath it.
 * Upstream never meets this, because its whole workbench refuses selection and
 * there is no nearby text to reach; Prisena's evidence has to stay selectable,
 * so only these strips opt out and the reach has somewhere to land.
 *
 * One attribute carries both halves — the CSS rule in the baseline and the
 * guard below — so a region cannot end up with one and not the other.
 */
export const NO_TEXT_SELECTION_ATTRIBUTE = "data-no-text-selection";

interface RegionBox {
  readonly left: number;
  readonly right: number;
  readonly top: number;
  readonly bottom: number;
}

interface RepeatClick {
  readonly detail: number;
  readonly clientX: number;
  readonly clientY: number;
}

/**
 * Whether this press is a repeat click over a region that takes no selection —
 * the press whose default action would reach past that region.
 *
 * Keyed on the pointer rather than on the event's target, because by the time
 * the press is delivered the engine has already retargeted it away from the
 * region: a listener on the strip itself never sees it, which is why this is a
 * Window-level rule and not the strip's own handler.
 */
export function repeatClickReachesPastRegion(
  event: RepeatClick,
  regions: readonly RegionBox[],
): boolean {
  if (event.detail < 2) return false;
  return regions.some((region) => (
    event.clientX >= region.left
    && event.clientX <= region.right
    && event.clientY >= region.top
    && event.clientY <= region.bottom
  ));
}

/**
 * Installs that rule for the Window. Only the repeat press is stopped, so the
 * first one still focuses and activates whatever is under it.
 */
export function useNoTextSelectionGuard(): void {
  useEffect(() => {
    if (typeof document === "undefined") return;
    const guard = (event: MouseEvent) => {
      if (event.detail < 2) return;
      const regions = [...document.querySelectorAll(`[${NO_TEXT_SELECTION_ATTRIBUTE}]`)]
        .map((region) => region.getBoundingClientRect());
      if (repeatClickReachesPastRegion(event, regions)) event.preventDefault();
    };
    document.addEventListener("mousedown", guard, true);
    return () => document.removeEventListener("mousedown", guard, true);
  }, []);
}
