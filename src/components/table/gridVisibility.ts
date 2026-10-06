export interface GridBounds {
  readonly top: number;
  readonly right: number;
  readonly bottom: number;
  readonly left: number;
}

/** Touching an edge or an overscan-only row does not expose any row content. */
export function gridBoundsOverlap(row: GridBounds, viewport: GridBounds): boolean {
  return Math.max(row.top, viewport.top) < Math.min(row.bottom, viewport.bottom)
    && Math.max(row.left, viewport.left) < Math.min(row.right, viewport.right);
}

export function intersectGridBounds(a: GridBounds, b: GridBounds): GridBounds {
  return {
    top: Math.max(a.top, b.top), right: Math.min(a.right, b.right),
    bottom: Math.min(a.bottom, b.bottom), left: Math.max(a.left, b.left),
  };
}

/** Only diagnostic identities and measured geometry are inspected, never cells. */
export function hasVisibleGridRow(
  viewport: HTMLElement,
  headerHeight: number,
  firstVisible: number,
  afterVisible: number,
  tableId: string,
): boolean {
  const owner = viewport.ownerDocument;
  const view = owner.defaultView;
  if (!view || owner.visibilityState !== "visible" || viewport.clientWidth <= 0
    || viewport.clientHeight <= headerHeight || firstVisible >= afterVisible
    || view.getComputedStyle(viewport).visibility !== "visible") return false;
  const bounds = viewport.getBoundingClientRect();
  let bodyBounds = intersectGridBounds({
    top: bounds.top + viewport.clientTop + headerHeight,
    bottom: bounds.top + viewport.clientTop + viewport.clientHeight,
    left: bounds.left + viewport.clientLeft,
    right: bounds.left + viewport.clientLeft + viewport.clientWidth,
  }, { top: 0, left: 0, right: view.innerWidth, bottom: view.innerHeight });
  // A collapsed ancestor can clip a still-sized viewport. Unusually deep
  // trees conservatively stay unavailable instead of unbounding inspection.
  let parent = viewport.parentElement;
  for (let depth = 0; parent && depth < 64; depth += 1, parent = parent.parentElement) {
    const style = view.getComputedStyle(parent);
    if (style.overflowY === "visible" && style.overflowX === "visible") continue;
    const parentBounds = parent.getBoundingClientRect();
    bodyBounds = intersectGridBounds(bodyBounds, {
      top: style.overflowY === "visible" ? bodyBounds.top : parentBounds.top,
      bottom: style.overflowY === "visible" ? bodyBounds.bottom : parentBounds.bottom,
      left: style.overflowX === "visible" ? bodyBounds.left : parentBounds.left,
      right: style.overflowX === "visible" ? bodyBounds.right : parentBounds.right,
    });
  }
  if (parent || !gridBoundsOverlap(bodyBounds, bodyBounds)) return false;
  // Inspect the calculated visible band only, at most 64 rows, without
  // querying every rendered overscan row or claiming them as visible.
  for (let index = firstVisible; index < Math.min(afterVisible, firstVisible + 64); index += 1) {
    const row = owner.getElementById(`${tableId}-row-${index}`);
    if (row && view.getComputedStyle(row).visibility === "visible"
      && gridBoundsOverlap(row.getBoundingClientRect(), bodyBounds)) return true;
  }
  return false;
}
