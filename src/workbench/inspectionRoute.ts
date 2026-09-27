import type {
  DocumentOverview,
  DocumentPageDescriptor,
  FileRoute,
  FileTabRoute,
  InspectionRoute,
  QueryRun,
  TargetKind,
} from "../types";

/**
 * One page of a Session's Inspection Document. The landing page is the
 * target's `overview`, so every document page has exactly one address.
 */
export function documentFileRoute(kind: TargetKind, pageId: string, landingPageId: string): FileRoute {
  return pageId === landingPageId
    ? overviewFileRoute(kind)
    : { kind, page: { page: "document", pageId } };
}

/** The landing Route of any Session target; every document has a landing page. */
export function overviewFileRoute(kind: TargetKind): FileRoute {
  return { kind, page: { page: "overview" } };
}

export function inspectionRouteKey(route: InspectionRoute): string {
  if (route.root === "query") return "query";
  // One page per Session, addressed by nothing: the Revision is the Session's
  // whole subject here, so the key carries no coordinate to scope scroll or
  // busy state by (ADR-0109).
  if (route.root === "revision") return "revision";
  if (route.root === "run") return `run/${route.page}`;
  const page = route.file.page;
  return page.page === "document" ? `file/document/${encodeURIComponent(page.pageId)}` : "file/overview";
}

/**
 * A Route this Session can show: its own target, and a page its document
 * lists or a link opened; anything else lands on the landing page.
 */
export function normalizeInspectionRoute(
  route: InspectionRoute,
  overview: DocumentOverview,
  latestRun: QueryRun | null,
  descriptors: Readonly<Record<string, DocumentPageDescriptor>> = {},
): InspectionRoute {
  if (route.root === "query") return route;
  // Nothing to validate: the Revision page addresses no ordinal and no
  // artifact, so no reading of the overview can invalidate it (ADR-0109).
  if (route.root === "revision") return route;
  if (route.root === "run") return latestRun ? route : { root: "query" };
  const kind = overview.targetKind;
  const landing: InspectionRoute = { root: "file", file: overviewFileRoute(kind) };
  if (route.file.kind !== kind) return landing;
  const page = route.file.page;
  if (page.page === "overview") return route;
  const landingId = overview.document.pages[0]?.id;
  const known = overview.document.pages.some((candidate) => candidate.id === page.pageId)
    || descriptors[page.pageId] !== undefined;
  return page.pageId !== landingId && known ? route : landing;
}

export function normalizeFileTabRoute(
  route: InspectionRoute,
  overview: DocumentOverview,
  descriptors: Readonly<Record<string, DocumentPageDescriptor>> = {},
): FileTabRoute {
  const normalized = normalizeInspectionRoute(route, overview, null, descriptors);
  return normalized.root === "run" ? { root: "query" } : normalized;
}

/**
 * A fresh Session of the same source keeps only the route intent its own
 * document can show: a page it lists, Query or the Revision. A deferred page
 * belonged to the old Session's links and is not carried over.
 */
export function routeForLatestRevision(
  sourceRoute: InspectionRoute,
  overview: DocumentOverview,
): InspectionRoute {
  return normalizeInspectionRoute(sourceRoute, overview, null);
}
