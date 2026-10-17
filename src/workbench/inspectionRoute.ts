import type {
  DocumentOverview,
  DocumentPageDescriptor,
  FileRoute,
  FileRouteView,
  FileTabRoute,
  InspectionRoute,
  QueryRun,
  RunRoute,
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

/**
 * The Bytes page of one document page (ADR-0178): the page's address with
 * one level more, so history, scroll and the breadcrumb treat it as a place
 * of its own while everything that follows the page still follows it.
 */
export function documentBytesRoute(kind: TargetKind, pageId: string, landingPageId: string): FileRoute {
  return { ...documentFileRoute(kind, pageId, landingPageId), view: "bytes" };
}

/** The view of its page a File Route shows, or `null` for the page itself. */
export function fileRouteView(route: FileRoute): FileRouteView | null {
  return route.view ?? null;
}

/** The page a Route shows or shows a view of: a File Route without its view. */
export function inspectionRoutePage(route: InspectionRoute): InspectionRoute {
  if (route.root !== "file" || route.file.view === undefined) return route;
  const { view: _view, ...page } = route.file;
  return { root: "file", file: page };
}

/**
 * A Run page address's key (ADR-0182): one per view and second view, the
 * plan phase by its engine id, so history, scroll and the Outline's current
 * row tell `Results › Batches` from `Results › Rows`.
 */
export function runRouteKey(route: RunRoute): string {
  if (route.view === "plan") {
    return route.phase === null ? "run/plan" : `run/plan/${encodeURIComponent(route.phase)}`;
  }
  return `run/${route.view}/${route.part}`;
}

export function inspectionRouteKey(route: InspectionRoute): string {
  if (route.root === "query") return "query";
  // One page per Session, addressed by nothing: the Revision is the Session's
  // whole subject here, so the key carries no coordinate to scope scroll or
  // busy state by (ADR-0109).
  if (route.root === "revision") return "revision";
  if (route.root === "run") return runRouteKey(route);
  const page = route.file.page;
  const key = page.page === "document" ? `file/document/${encodeURIComponent(page.pageId)}` : "file/overview";
  return route.file.view === undefined ? key : `${key}/${route.file.view}`;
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
