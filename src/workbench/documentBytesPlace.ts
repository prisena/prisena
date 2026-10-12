/**
 * Where the reader was on a page's Bytes page (ADR-0178): the view, the
 * selection and the top row in sight, so returning to the view — by Back,
 * Forward or the page's preview — lands where the reader left it.
 *
 * Presentation only: a place holds no bytes and reads nothing. The windows in
 * sight are read again on return. Places are kept for the most recent pages
 * only, over every Tab, and a new Session of the same source starts afresh.
 */
export interface DocumentBytesPlace {
  /** The view the reader was on, by its index in the block. */
  readonly view: number;
  /** The byte the selection was started from, at that view's offset. */
  readonly anchor: number;
  /** The byte the reader is at, the selection's other end. */
  readonly focus: number;
  /** The first byte of the top row in sight; `null` to bring the reader's byte to the middle. */
  readonly top: number | null;
}

/** One page's place, as its Bytes page and its preview reach it. */
export interface DocumentBytesPlaces {
  read(): DocumentBytesPlace | null;
  remember(place: DocumentBytesPlace): void;
}

/** The most pages whose place is kept. */
export const MAX_BYTES_PLACES = 64;

const places = new Map<string, DocumentBytesPlace>();

function placeKey(tabId: string, sessionId: string, pageId: string): string {
  return JSON.stringify([tabId, sessionId, pageId]);
}

function validPlace(place: DocumentBytesPlace): boolean {
  const offset = (value: number) => Number.isSafeInteger(value) && value >= 0;
  return offset(place.view) && offset(place.anchor) && offset(place.focus) && (place.top === null || offset(place.top));
}

/** The place of one page of one Session in one Tab. */
export function documentBytesPlaces(tabId: string, sessionId: string, pageId: string): DocumentBytesPlaces {
  const key = placeKey(tabId, sessionId, pageId);
  return {
    read: () => places.get(key) ?? null,
    remember(place) {
      if (!validPlace(place)) return;
      // Most recent last, so the oldest go first.
      places.delete(key);
      places.set(key, place);
      for (const candidate of places.keys()) {
        if (places.size <= MAX_BYTES_PLACES) break;
        places.delete(candidate);
      }
    },
  };
}

/** Forget every place: for tests. */
export function forgetDocumentBytesPlaces(): void {
  places.clear();
}
