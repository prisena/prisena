/**
 * Range selection in one Storage Browser listing (complete design §4,
 * ADR-0235 decision 5). An ordered source selects an anchor and a key
 * interval: membership is decided by the source's own byte comparator, so a
 * row listed later inside the interval is selected and the range survives its
 * ends leaving the window. An unordered window can only select the rows still
 * resident between two resident rows. A range never pins the rows it covers.
 */
import type {
  BrowserComparator,
  BrowserDisplayId,
  BrowserEntry,
  BrowserFacet,
  BrowserRangeSelection,
} from "../generated/wire/types";
import type { BrowserCommittedView } from "./workspaceBrowserReducer";

/** One end of a range selection, as the key a comparator orders. */
export interface StorageBrowserRangeEndpoint {
  readonly displayId: BrowserDisplayId;
  readonly rawHex: string;
  readonly facet: BrowserFacet;
}

export type StorageBrowserRange =
  | {
      readonly kind: "orderedKeys";
      readonly comparator: Exclude<BrowserComparator, "noGlobalOrder">;
      readonly anchor: StorageBrowserRangeEndpoint;
      readonly focus: StorageBrowserRangeEndpoint;
    }
  | {
      readonly kind: "residentRows";
      readonly anchor: BrowserDisplayId;
      readonly focus: BrowserDisplayId;
    };

/** Each retained row's place in its window, computed once per listing rather than once per row. */
export function windowPositions(order: readonly BrowserDisplayId[]): ReadonlyMap<BrowserDisplayId, number> {
  return new Map(order.map((id, index) => [id, index]));
}

/**
 * The range between two resident rows. An ordered source with native anchors
 * on both rows selects their key interval; anything else selects the resident
 * rows between them.
 */
export function rangeBetween(
  view: BrowserCommittedView,
  comparator: BrowserComparator,
  anchorId: BrowserDisplayId,
  focusId: BrowserDisplayId,
): StorageBrowserRange {
  const anchor = view.entries.get(anchorId)!;
  const focus = view.entries.get(focusId)!;
  if (comparator !== "noGlobalOrder" && anchor.projectionAnchor && focus.projectionAnchor) {
    return { kind: "orderedKeys", comparator, anchor: endpointOf(anchor), focus: endpointOf(focus) };
  }
  return { kind: "residentRows", anchor: anchorId, focus: focusId };
}

function endpointOf(entry: BrowserEntry): StorageBrowserRangeEndpoint {
  return { displayId: entry.displayId, rawHex: entry.name.rawHex, facet: entry.facet };
}

/**
 * Whether a row lies in a range. An ordered range compares raw names with
 * the source's own comparator (HDFS orders bytes as Java signed bytes, S3
 * general buckets as unsigned UTF-8): rows strictly between the two keys, and
 * the two end keys themselves. A row sharing an end's name under another
 * facet is not implied — an object's coverage never covers its same-name
 * prefix. A resident range covers rows between its ends in window order.
 */
export function rangeCovers(
  range: StorageBrowserRange,
  entry: BrowserEntry,
  positions: ReadonlyMap<BrowserDisplayId, number>,
): boolean {
  if (range.kind === "residentRows") {
    const first = positions.get(range.anchor);
    const last = positions.get(range.focus);
    const index = positions.get(entry.displayId);
    if (first === undefined || last === undefined || index === undefined) return false;
    return index >= Math.min(first, last) && index <= Math.max(first, last);
  }
  const [low, high] = compareRawHex(range.comparator, range.anchor.rawHex, range.focus.rawHex) <= 0
    ? [range.anchor, range.focus]
    : [range.focus, range.anchor];
  const sameKey = (end: StorageBrowserRangeEndpoint) => end.rawHex === entry.name.rawHex && end.facet === entry.facet;
  if (sameKey(low) || sameKey(high)) return true;
  return compareRawHex(range.comparator, low.rawHex, entry.name.rawHex) < 0
    && compareRawHex(range.comparator, entry.name.rawHex, high.rawHex) < 0;
}

/**
 * Compare two complete raw names, given as lowercase continuous hex, in a
 * source's byte order. Unsigned order is the hex text's own order (two
 * fixed-width digits a byte); Java signed order flips each byte's top bit
 * first, so 0x80–0xff sort before ASCII as Hadoop's comparator has them.
 */
export function compareRawHex(
  comparator: Exclude<BrowserComparator, "noGlobalOrder">,
  left: string,
  right: string,
): number {
  if (comparator === "utf8UnsignedBytes") return left < right ? -1 : left > right ? 1 : 0;
  const length = Math.min(left.length, right.length);
  for (let index = 0; index < length; index += 2) {
    const a = Number.parseInt(left.slice(index, index + 2), 16) ^ 0x80;
    const b = Number.parseInt(right.slice(index, index + 2), 16) ^ 0x80;
    if (a !== b) return a < b ? -1 : 1;
  }
  return left.length === right.length ? 0 : left.length < right.length ? -1 : 1;
}

/**
 * A range in wire form for the lease's current view, or `null` when it
 * cannot be named there: an ordered range needs both end keys resident with
 * native anchors (it stays selected locally either way).
 */
export function wireRange(range: StorageBrowserRange, view: BrowserCommittedView): BrowserRangeSelection | null {
  const viewEpoch = view.version.epoch;
  if (range.kind === "residentRows") {
    const first = view.order.indexOf(range.anchor);
    const last = view.order.indexOf(range.focus);
    if (first < 0 || last < 0) return null;
    return {
      kind: "residentRows",
      viewEpoch,
      first: first <= last ? range.anchor : range.focus,
      last: first <= last ? range.focus : range.anchor,
    };
  }
  const anchorOf = (end: StorageBrowserRangeEndpoint) => {
    const byId = view.entries.get(end.displayId);
    const entry = byId && byId.name.rawHex === end.rawHex && byId.facet === end.facet
      ? byId
      : [...view.entries.values()].find((item) => item.name.rawHex === end.rawHex && item.facet === end.facet);
    return entry?.projectionAnchor ?? null;
  };
  const anchor = anchorOf(range.anchor);
  const focus = anchorOf(range.focus);
  return anchor && focus ? { kind: "orderedKeys", viewEpoch, anchor, focus } : null;
}
