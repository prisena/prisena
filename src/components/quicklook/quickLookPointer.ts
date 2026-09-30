/**
 * The pointer machinery a Quick Look picture is drawn with (ADR-0087, Phase 7).
 *
 * The rules it carries are the ones the owner's "hover 会卡" review fixed, and
 * they only hold if the picture obeys all of them:
 *
 *  1. No React state per pointer move. The node under the pointer lives in a
 *     tiny external store that only the tip subscribes to, so a crossed cell
 *     re-renders the tip and nothing else.
 *  2. Nothing in the grid changes on a pointer move. A class, an `opacity` or a
 *     `z-index` change on one of thousands of cells repaints the whole picture,
 *     so the live ring is overlays moved by `transform` on their own layer.
 *  3. The Tab is told where the pointer RESTED, not every cell it crossed: a
 *     Tab re-render is the whole workbench.
 *
 * Deliberately free of React and of the account's shape: it knows only the
 * `data-node` key grammar `quickLookModel` mints.
 */

/** How long the pointer rests on a node before the Tab is told about it. */
export const QUICK_LOOK_HOVER_REST_MS = 80;

/**
 * A position as a compositor transform: a fixed, own-layer element moved this
 * way costs no layout and no repaint of the picture beneath it, where a `left`
 * / `top` write per pointer move laid the element out on every frame.
 */
export function tipTransform(x: number, y: number): string {
  return `translate3d(${x}px, ${y}px, 0)`;
}

/** A DOM hover stays above content and flips at the browser viewport edge. */
export function hoverPosition(x: number, y: number, width: number, height: number, viewportWidth: number, viewportHeight: number) {
  const left = x + 14 + width > viewportWidth - 8 ? x - width - 14 : x + 14;
  const top = y + 16 + height > viewportHeight - 8 ? y - height - 16 : y + 16;
  return {
    x: Math.max(8, Math.min(left, viewportWidth - width - 8)),
    y: Math.max(8, Math.min(top, viewportHeight - height - 8)),
  };
}

/**
 * The node under the pointer, kept outside React's tree so that only the tip
 * subscribes to it: a pointer crossing a cell re-renders the tip and nothing
 * else.
 */
export interface TipStore {
  get(): string | null;
  set(key: string | null): void;
  subscribe(listener: () => void): () => void;
}

export function createTipStore(): TipStore {
  let key: string | null = null;
  const listeners = new Set<() => void>();
  return {
    get: () => key,
    set(next) {
      if (next === key) return;
      key = next;
      for (const listener of listeners) listener();
    },
    subscribe(listener) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
  };
}

/** The row and column heads a cell key names; nothing for a head or a node of the file's layout. */
export function headsOf(key: string): string[] {
  if (key.startsWith("row:") || key.startsWith("column:") || key.startsWith("layout")) return [];
  const bar = key.indexOf("|");
  if (bar < 0) return [];
  return [`row:${key.slice(0, bar)}`, `column:${key.slice(bar + 1)}`];
}

export function escapeAttribute(value: string): string {
  return typeof CSS !== "undefined" && typeof CSS.escape === "function"
    ? CSS.escape(value)
    : value.replace(/["\\]/g, "\\$&");
}

/**
 * Move the three live-hover overlays onto the node under the pointer, its row
 * head and its column head — or hide them when there is nothing under it.
 *
 * The rings are positioned against the scrolling wrapper's own box plus its
 * scroll offsets, so a picture that scrolls in either axis keeps its ring on
 * the node rather than on the pixels the node used to occupy.
 */
export function placeQuickLookRings(
  wrap: HTMLElement | null,
  rings: readonly (HTMLElement | null)[],
  key: string | null,
): void {
  const targets = key === null || wrap === null ? [] : [key, ...headsOf(key)];
  const frame = wrap === null || targets.length === 0 ? null : wrap.getBoundingClientRect();
  rings.forEach((ring, index) => {
    if (ring === null) return;
    const node = targets[index];
    const element = node === undefined || wrap === null || frame === null
      ? null
      : wrap.querySelector<HTMLElement>(`[data-node="${escapeAttribute(node)}"]`);
    if (element === null || wrap === null || frame === null) {
      ring.style.visibility = "hidden";
      return;
    }
    const box = element.getBoundingClientRect();
    ring.style.width = `${box.width}px`;
    ring.style.height = `${box.height}px`;
    ring.style.transform = tipTransform(
      box.left - frame.left + wrap.scrollLeft,
      box.top - frame.top + wrap.scrollTop,
    );
    ring.style.visibility = "visible";
  });
}
