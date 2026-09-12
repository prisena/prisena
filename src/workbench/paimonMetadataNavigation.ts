import type {
  FileTabRoute,
  PaimonAccountPage,
  PaimonAccountPageRequest,
  PaimonMetadataNavigationTarget,
} from "../types";
import {
  routeForPaimonIndexEntry,
  routeForPaimonManifestOccurrence,
} from "./inspectionRoute";
import { PAIMON_ACCOUNT_PAGE_MAX_LIMIT } from "./paimonCurrentRevisionState";

export interface PaimonMetadataDestination {
  route: FileTabRoute;
  page: PaimonAccountPage;
  request: PaimonAccountPageRequest;
}

function destinationInPage(
  page: PaimonAccountPage,
  target: PaimonMetadataNavigationTarget,
): PaimonMetadataDestination | null {
  if (page.parent !== null || page.status !== "available") return null;
  let route: FileTabRoute;
  if (page.kind === "manifestOccurrences" && target.kind === "manifestOccurrence") {
    const item = page.items.find((item) => (
      item.manifestOccurrenceReference === target.reference
      && target.headKey === `manifestList:${item.declaringManifestList}`
    ));
    if (!item) return null;
    route = routeForPaimonManifestOccurrence(item);
  } else if (page.kind === "indexEntries" && target.kind === "indexEntry") {
    const item = page.items.find((item) => (
      item.indexEntryReference === target.reference
      && target.headKey === `indexManifest:${item.indexManifestFileName}`
    ));
    if (!item) return null;
    route = routeForPaimonIndexEntry(item);
  } else return null;
  return {
    route,
    page,
    request: { kind: page.kind, parent: null, offset: page.offset, limit: page.limit },
  };
}

/**
 * An explicit lineage activation resolves through bounded retained-arena pages.
 * Display names and reference encodings never supply a route or an ordinal.
 * Only the matching window is returned for retention, keeping the search's
 * memory bounded independently of the collection's size.
 */
export async function resolvePaimonMetadataDestination({
  target,
  cachedPages,
  knownTotal,
  readPage,
  canContinue,
}: {
  target: PaimonMetadataNavigationTarget;
  cachedPages: readonly (PaimonAccountPage | null)[];
  knownTotal?: number;
  readPage(request: PaimonAccountPageRequest): Promise<PaimonAccountPage>;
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
  }

  let total = knownTotal ?? cached.find((page) => page.status === "available")?.total;
  let offset = 0;
  while ((total === undefined || offset < total) && canContinue()) {
    const request: PaimonAccountPageRequest = {
      kind,
      parent: null,
      offset,
      limit: PAIMON_ACCOUNT_PAGE_MAX_LIMIT,
    };
    let page: PaimonAccountPage;
    try {
      page = cached.find((page) => (
        page.offset === offset && page.limit === request.limit
      )) ?? await readPage(request);
    } catch {
      if (!canContinue()) return null;
      throw new Error("Current Revision metadata page could not be loaded.");
    }
    if (!canContinue()) return null;
    if (
      page.kind !== kind || page.parent !== null || page.offset !== offset
      || !Number.isSafeInteger(page.limit) || page.limit <= 0 || page.limit > request.limit
      || !Number.isSafeInteger(page.total) || page.total < 0
      || (total !== undefined && page.total !== total)
      || page.items.length > page.limit
    ) throw new Error("Current Revision metadata page does not match the retained collection.");
    if (page.status !== "available") return null;
    const found = destinationInPage(page, target);
    if (found) return found;
    total = page.total;
    // A short final window is ordinary; an empty non-final window cannot
    // justify another read in this immutable collection.
    if (page.items.length === 0) return null;
    offset += page.limit;
  }
  return null;
}
