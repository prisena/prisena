import type {
  FileTabRoute,
  PaimonAccountItemLocationRequest,
  PaimonAccountPage,
  PaimonAccountPageRequest,
  PaimonIndexEntryItem,
  PaimonManifestOccurrenceItem,
  PaimonMetadataNavigationTarget,
} from "../types";
import {
  routeForPaimonIndexEntry,
  routeForPaimonManifestOccurrence,
} from "./inspectionRoute";
import {
  PAIMON_ACCOUNT_PAGE_MAX_LIMIT,
  paimonIndexManifestHeadKey,
  paimonManifestListHeadKey,
} from "./paimonCurrentRevisionState";

export interface PaimonMetadataDestination {
  route: FileTabRoute;
  page: PaimonAccountPage;
  request: PaimonAccountPageRequest;
}

type RetainedMember =
  | { kind: "manifestOccurrence"; item: PaimonManifestOccurrenceItem }
  | { kind: "indexEntry"; item: PaimonIndexEntryItem };

/**
 * The retained typed item one target names in this window, whatever head
 * declares it.
 *
 * Held apart from the route below because "this window holds the member" and
 * "this head declares it" are two different answers: the first one ends the
 * search, and only the second one opens a destination.
 */
function memberInPage(
  page: PaimonAccountPage,
  target: PaimonMetadataNavigationTarget,
): RetainedMember | null {
  if (page.parent !== null || page.status !== "available") return null;
  if (page.kind === "manifestOccurrences" && target.kind === "manifestOccurrence") {
    const item = page.items.find(
      (item) => item.manifestOccurrenceReference === target.reference,
    );
    return item ? { kind: "manifestOccurrence", item } : null;
  }
  if (page.kind === "indexEntries" && target.kind === "indexEntry") {
    const item = page.items.find((item) => item.indexEntryReference === target.reference);
    return item ? { kind: "indexEntry", item } : null;
  }
  return null;
}

function destinationInPage(
  page: PaimonAccountPage,
  target: PaimonMetadataNavigationTarget,
): PaimonMetadataDestination | null {
  const member = memberInPage(page, target);
  if (member === null) return null;
  let route: FileTabRoute;
  if (member.kind === "manifestOccurrence") {
    if (target.headKey !== paimonManifestListHeadKey(member.item.declaringManifestList)) {
      return null;
    }
    route = routeForPaimonManifestOccurrence(member.item);
  } else {
    if (target.headKey !== paimonIndexManifestHeadKey(member.item.indexManifestFileName)) {
      return null;
    }
    route = routeForPaimonIndexEntry(member.item);
  }
  return {
    route,
    page,
    request: { kind: page.kind, parent: null, offset: page.offset, limit: page.limit },
  };
}

/**
 * An explicit lineage activation resolves through the one retained window that
 * holds its reference. Display names and reference encodings never supply a
 * route or an ordinal.
 *
 * A cached window is read first, because a collection the reader has already
 * paged through needs no request at all. Otherwise the arena is asked which of
 * its windows holds the reference (ADR-0130, Phase 13): it already keys every
 * item, so one request replaces the window-by-window walk that cost one
 * request per 500 items. The returned window is validated the way a paged one
 * is — its collection, its window length, its total against the known one, and
 * that it holds the target under the head that declares it — and only the
 * matching window is returned for retention, so this stays bounded
 * independently of the collection's size.
 */
export async function resolvePaimonMetadataDestination({
  target,
  cachedPages,
  knownTotal,
  locateItem,
  canContinue,
}: {
  target: PaimonMetadataNavigationTarget;
  cachedPages: readonly (PaimonAccountPage | null)[];
  knownTotal?: number;
  locateItem(request: PaimonAccountItemLocationRequest): Promise<PaimonAccountPage>;
  canContinue(): boolean;
}): Promise<PaimonMetadataDestination | null> {
  if (!canContinue()) return null;
  const kind = target.kind === "manifestOccurrence" ? "manifestOccurrences" : "indexEntries";
  const cached = cachedPages.filter((page): page is PaimonAccountPage => (
    page?.kind === kind && page.parent === null
  ));
  for (const page of cached) {
    const found = destinationInPage(page, target);
    if (found) return found;
    // A cached window that already holds this exact reference has answered:
    // the head the reader activated is not the head the retained item names,
    // and an immutable Revision cannot answer that twice differently.
    if (memberInPage(page, target)) return null;
  }

  const total = knownTotal ?? cached.find((page) => page.status === "available")?.total;
  const request: PaimonAccountItemLocationRequest = {
    kind,
    parent: null,
    reference: target.reference,
    limit: PAIMON_ACCOUNT_PAGE_MAX_LIMIT,
  };
  let page: PaimonAccountPage;
  try {
    page = await locateItem(request);
  } catch {
    if (!canContinue()) return null;
    throw new Error("Current Revision metadata page could not be loaded.");
  }
  if (!canContinue()) return null;
  if (
    page.kind !== kind || page.parent !== null
    || !Number.isSafeInteger(page.limit) || page.limit <= 0 || page.limit > request.limit
    || !Number.isSafeInteger(page.total) || page.total < 0
    || (total !== undefined && page.total !== total)
    || page.items.length > page.limit
    // The offset is the one thing the caller did not choose, so it is checked
    // rather than echoed: a located window starts on a multiple of its own
    // length and ends inside its collection, or it is no window of it. The
    // Outline keys its retained window by this offset.
    || !Number.isSafeInteger(page.offset) || page.offset % page.limit !== 0
    || page.offset + page.items.length > page.total
  ) throw new Error("Current Revision metadata page does not match the retained collection.");
  if (page.status !== "available") return null;
  // A window that answered for this reference and does not hold it under its
  // declaring head is not this collection's window, whatever it says it is.
  return destinationInPage(page, target);
}
