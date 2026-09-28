/**
 * The page the reader points at in one Tab, shared by the surfaces that name
 * pages: a custom block's picture (the Parquet Quick Look) and the Outline.
 * A pointer resting on a picture node that opens a page rings that page's
 * Outline row, and a pointer on an Outline row lights the node that opens
 * its page, so the two surfaces light one page rather than each its own idea
 * of what is under the pointer.
 *
 * Presentation only: it is not Workspace state, it is never persisted and it
 * performs no read. Only its subscribers re-render when it moves, so a
 * pointer crossing the picture does not re-render the Workbench.
 */
export interface DocumentPagePointer {
  /** The page pointed at now, or `null`. */
  current(): string | null;
  subscribe(listener: () => void): () => void;
  /** Point at a page, or at none. */
  point(pageId: string | null): void;
}

const pointers = new Map<string, DocumentPagePointer>();

/**
 * The one pointer of a Tab. A pointer that points at nothing once its last
 * subscriber leaves is forgotten, so the map holds only Tabs on screen.
 */
export function documentPagePointer(tabId: string): DocumentPagePointer {
  const known = pointers.get(tabId);
  if (known !== undefined) return known;
  let current: string | null = null;
  const listeners = new Set<() => void>();
  const forgetIfIdle = () => {
    if (current === null && listeners.size === 0 && pointers.get(tabId) === pointer) pointers.delete(tabId);
  };
  const pointer: DocumentPagePointer = Object.freeze({
    current: () => current,
    subscribe(listener: () => void) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
        forgetIfIdle();
      };
    },
    point(pageId: string | null) {
      if (pageId === current) return;
      current = pageId;
      for (const listener of [...listeners]) listener();
      forgetIfIdle();
    },
  });
  pointers.set(tabId, pointer);
  return pointer;
}

/** A pointer no surface shares, for a renderer drawn outside a Tab. */
export const DETACHED_PAGE_POINTER: DocumentPagePointer = Object.freeze({
  current: () => null,
  subscribe: () => () => {},
  point: () => {},
});
