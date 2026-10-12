/**
 * The bytes the reader selected on a page's Bytes page, shared with the
 * Selected bytes Tool (ADR-0178). The page publishes where its selection is
 * and its first bytes, as many as the Tool reads; the Tool states them
 * against the page's own `bytes` block. The Tool's way back is one request —
 * select these bytes — which the page carries out as the reader's own
 * selection would be, so the page stays the one owner of its selection.
 *
 * Presentation only: it is not Workspace state, it is never persisted and it
 * performs no read. It holds only bytes the page already holds, and only its
 * subscribers re-render when the selection moves, so arrowing through the
 * grid re-renders the Tool rather than the Workbench.
 */
export interface DocumentBytesSelection {
  readonly sessionId: string;
  readonly pageId: string;
  /** The view the page shows, by its index in the block. */
  readonly view: number;
  /** The first selected byte, at that view's offset. */
  readonly start: number;
  /** The last selected byte, at or after `start`. */
  readonly end: number;
  /**
   * The selected bytes from the first, in order, at most
   * `MAX_SELECTION_BYTES`; `null` for a byte whose window the page has not
   * read yet.
   */
  readonly bytes: readonly (number | null)[];
}

/** One Tab's selection, as the Tool reads it. */
export interface DocumentBytesSelectionChannel {
  /** The selection the Tab's Bytes page shows now, or `null`. */
  current(): DocumentBytesSelection | null;
  subscribe(listener: () => void): () => void;
  /** Ask the page to select bytes `start` through `end` of the view it shows. */
  select(start: number, end: number): void;
}

/** One page's end of its Tab's selection. */
export interface DocumentBytesSelectionPort {
  /** State where the page's selection is, or that it shows none. */
  publish(selection: Omit<DocumentBytesSelection, "sessionId" | "pageId"> | null): void;
  /** Carry out the Tool's requests while the page is shown; returns how to stop. */
  handle(handler: (start: number, end: number) => void): () => void;
}

interface TabSelection {
  current: DocumentBytesSelection | null;
  handler: ((start: number, end: number) => void) | null;
  readonly listeners: Set<() => void>;
}

const tabs = new Map<string, TabSelection>();

function sameSelection(left: DocumentBytesSelection | null, right: DocumentBytesSelection | null): boolean {
  if (left === right) return true;
  if (left === null || right === null) return false;
  return left.sessionId === right.sessionId && left.pageId === right.pageId && left.view === right.view
    && left.start === right.start && left.end === right.end && left.bytes.length === right.bytes.length
    && left.bytes.every((byte, index) => byte === right.bytes[index]);
}

/** The live selection of a Tab, made when something first needs it. */
function tabSelection(tabId: string): TabSelection {
  let entry = tabs.get(tabId);
  if (entry === undefined) {
    entry = { current: null, handler: null, listeners: new Set() };
    tabs.set(tabId, entry);
  }
  return entry;
}

/**
 * A selection nothing shows, hears or carries out is forgotten, so the map
 * holds only Tabs on screen. A subscriber always joins the live entry, so a
 * forgotten one is never heard from again.
 */
function forgetIfIdle(tabId: string, entry: TabSelection): void {
  if (entry.current === null && entry.handler === null && entry.listeners.size === 0 && tabs.get(tabId) === entry) {
    tabs.delete(tabId);
  }
}

function announce(entry: TabSelection, next: DocumentBytesSelection | null): void {
  if (sameSelection(entry.current, next)) return;
  entry.current = next;
  for (const listener of [...entry.listeners]) listener();
}

/**
 * The selection of one Tab, as the Selected bytes Tool reads it. The channel
 * holds nothing itself, so one made per render reads the same selection; a
 * caller keeps one per Tab to subscribe once.
 */
export function documentBytesSelection(tabId: string): DocumentBytesSelectionChannel {
  return Object.freeze({
    current: () => tabs.get(tabId)?.current ?? null,
    subscribe(listener: () => void) {
      const entry = tabSelection(tabId);
      entry.listeners.add(listener);
      return () => {
        entry.listeners.delete(listener);
        forgetIfIdle(tabId, entry);
      };
    },
    select(start: number, end: number) {
      const offset = (value: number) => Number.isSafeInteger(value) && value >= 0;
      if (offset(start) && offset(end) && start <= end) tabs.get(tabId)?.handler?.(start, end);
    },
  });
}

/**
 * One page's end of its Tab's selection. A page clears only its own: a page
 * leaving never clears the selection of the page that replaced it.
 */
export function documentBytesSelectionPort(tabId: string, sessionId: string, pageId: string): DocumentBytesSelectionPort {
  const owns = (selection: DocumentBytesSelection | null) => selection !== null
    && selection.sessionId === sessionId && selection.pageId === pageId;
  return {
    publish(selection) {
      const entry = tabSelection(tabId);
      if (selection !== null) {
        announce(entry, {
          sessionId, pageId, view: selection.view, start: selection.start, end: selection.end, bytes: [...selection.bytes],
        });
      } else if (owns(entry.current)) {
        announce(entry, null);
      }
      forgetIfIdle(tabId, entry);
    },
    handle(handler) {
      const entry = tabSelection(tabId);
      entry.handler = handler;
      return () => {
        if (entry.handler === handler) entry.handler = null;
        forgetIfIdle(tabId, entry);
      };
    },
  };
}

/** A port no Tool hears, for a Bytes page drawn outside a Tab. */
export const DETACHED_BYTES_SELECTION: DocumentBytesSelectionPort = Object.freeze({
  publish: () => {},
  handle: () => () => {},
});

/** Forget every Tab's selection: for tests. */
export function forgetDocumentBytesSelections(): void {
  tabs.clear();
}
