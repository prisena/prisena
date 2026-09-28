import {
  isRequestableCallability,
  type FormatCapabilities,
} from "../../formats/frontend";
import { documentPageIdOfRoute, landingPageId } from "../../formats/frontend/documentModel";
import type {
  DocumentOutlineNode,
  DocumentPageDescriptor,
  InspectionRoute,
  InspectionSessionBinding,
} from "../../types";
import {
  documentFileRoute,
  inspectionRouteKey,
  overviewFileRoute,
} from "../../workbench/inspectionRoute";
import {
  projectInspectionNavigation,
  type InspectionNavigationLabels,
  type InspectionNavigationNode,
} from "./inspectionNavigationModel";

/** What one Outline row stands for, which decides its mark. */
export type InspectionOutlineRowKind =
  | "target"
  | "page"
  | "revision"
  | "query"
  | "run"
  | "runPage"
  | "status";

export interface InspectionOutlineRow {
  readonly id: string;
  readonly label: string;
  readonly depth: number;
  readonly kind: InspectionOutlineRowKind;
  /** A route the Tab can take without a read: a listed page, the Revision, Query, a Run page. */
  readonly route: InspectionRoute | null;
  /** A page the document does not list; opening it records its descriptor and projects it. */
  readonly deferredPage: DocumentPageDescriptor | null;
  /**
   * The page this row's node opens, listed or not, whether or not the
   * Session can still open it: the page a pointer on the row points at.
   */
  readonly pageId: string | null;
  readonly current: boolean;
  readonly expandable: boolean;
  readonly expanded: boolean;
  /** The outline node whose children this row's disclosure lists, while none are listed. */
  readonly listOnExpand: string | null;
  /** A continuation or retry row: activating it lists more children of this node. */
  readonly listMore: string | null;
  readonly placeholder: boolean;
  /** Its accessible name, when the visible label alone does not say what it does. */
  readonly ariaLabel?: string;
  /**
   * The Workbench icon its document names for it: the node's own, else the
   * icon of the page it opens. The Outline resolves it and falls back to its
   * kind's mark when this build binds no such name.
   */
  readonly icon?: string;
}

/** Row ids are namespaced so a document node id cannot shadow a Workbench row. */
export function outlineRowId(nodeId: string): string {
  return `doc:${nodeId}`;
}

function currentPageId(session: InspectionSessionBinding): string | null {
  if (session.tab.kind !== "file" || session.route.root !== "file") return null;
  const view = session.document;
  return documentPageIdOfRoute(session.route.file, view.overview, view.descriptors);
}

/** The page an outline node opens: listed, or deferred. */
function nodePageId(node: DocumentOutlineNode): string | null {
  return node.pageId ?? node.deferredPage?.id ?? null;
}

/**
 * The visible rows of the shared Outline. The document's own outline gives
 * the tree; a node that lists its children lazily lists them only when the
 * reader opens it, one bounded listing at a time, with a "Load more" row
 * while more remain. The Revision and Query are the Workbench's own leaves.
 */
export function projectInspectionOutline(
  session: InspectionSessionBinding,
  labels: InspectionNavigationLabels,
  expandedIds: ReadonlySet<string>,
  formatCapabilities: FormatCapabilities,
): readonly InspectionOutlineRow[] {
  const rows: InspectionOutlineRow[] = [];
  const currentKey = inspectionRouteKey(session.route);
  if (session.tab.kind === "run") {
    const appendNavigation = (node: InspectionNavigationNode, depth: number) => {
      const expandable = node.children.length > 0;
      rows.push(plainRow(node.id, node.label, depth, node.id === "run" ? "run" : "runPage", node.route,
        node.route !== null && inspectionRouteKey(node.route) === currentKey, expandable,
        expandable && expandedIds.has(node.id)));
      if (expandable && expandedIds.has(node.id)) node.children.forEach((child) => appendNavigation(child, depth + 1));
    };
    projectInspectionNavigation(session, labels, formatCapabilities).forEach((node) => appendNavigation(node, 0));
    return rows;
  }

  const view = session.document;
  const overview = view.overview;
  const kind = overview.targetKind;
  const landing = landingPageId(overview);
  const lost = session.tab.presentation.state === "lost";
  const producer = session.producer ?? overview.worker ?? null;
  const scoped = producer ? formatCapabilities.forProvider(producer) : formatCapabilities;
  const readable = !lost && isRequestableCallability(
    scoped.projectRoute(overviewFileRoute(kind)).required.callability,
  );
  const current = currentPageId(session);
  const listedPages = new Set(overview.document.pages.map((page) => page.id));
  const pageIcons = new Map(overview.document.pages.flatMap((page) => page.icon === undefined ? [] : [[page.id, page.icon] as const]));

  const appendNode = (node: DocumentOutlineNode, depth: number) => {
    const id = outlineRowId(node.id);
    const listing = view.outline[node.id];
    const lazily = node.more !== undefined;
    const expandable = (node.children?.length ?? 0) > 0 || (listing?.nodes.length ?? 0) > 0 || (lazily && readable);
    const expanded = expandable && expandedIds.has(id);
    const pageId = nodePageId(node);
    const label = node.count === undefined ? node.label : labels.counted(node.label, node.count);
    const listedPage = node.pageId !== undefined && listedPages.has(node.pageId);
    const icon = node.icon ?? (node.pageId === undefined ? undefined : pageIcons.get(node.pageId)) ?? node.deferredPage?.icon;
    rows.push({
      id,
      label,
      depth,
      kind: pageId === landing ? "target" : "page",
      route: readable && listedPage && node.pageId !== undefined
        ? { root: "file", file: documentFileRoute(kind, node.pageId, landing) }
        : null,
      deferredPage: readable && !listedPage ? node.deferredPage ?? null : null,
      pageId,
      current: pageId !== null && pageId === current,
      expandable,
      expanded,
      listOnExpand: lazily && readable && listing === undefined ? node.id : null,
      listMore: null,
      placeholder: false,
      ...(icon === undefined ? {} : { icon }),
    });
    if (!expanded) return;
    for (const child of node.children ?? []) appendNode(child, depth + 1);
    for (const child of listing?.nodes ?? []) appendNode(child, depth + 1);
    if (!listing) return;
    const status = (suffix: string, text: string, listMore: string | null = null, ariaLabel?: string) => rows.push({
      ...plainRow(`${id}:${suffix}`, text, depth + 1, "status", null, false, false, false),
      listMore,
      placeholder: listMore === null,
      ...(ariaLabel === undefined ? {} : { ariaLabel }),
    });
    if (listing.status === "loading") status("loading", labels.loading);
    else if (listing.status === "failed") {
      status("failed", labels.listFailed(node.label, listing.error ?? ""), readable ? node.id : null);
    } else if (listing.truncated) status("truncated", labels.truncated);
    else if (listing.more !== null && readable) status("more", labels.loadMore, node.id, labels.loadMoreAria(node.label));
  };
  overview.document.outline.forEach((node) => appendNode(node, 0));

  const roots = projectInspectionNavigation(session, labels, formatCapabilities)
    .filter((node) => node.id === "revision" || node.id === "query");
  for (const node of roots) {
    rows.push(plainRow(node.id, node.label, 0, node.id === "revision" ? "revision" : "query", node.route,
      node.route !== null && inspectionRouteKey(node.route) === currentKey, false, false));
  }
  return rows;
}

function plainRow(
  id: string,
  label: string,
  depth: number,
  kind: InspectionOutlineRowKind,
  route: InspectionRoute | null,
  current: boolean,
  expandable: boolean,
  expanded: boolean,
): InspectionOutlineRow {
  return {
    id,
    label,
    depth,
    kind,
    route,
    deferredPage: null,
    pageId: null,
    current,
    expandable,
    expanded,
    listOnExpand: null,
    listMore: null,
    placeholder: false,
  };
}

/**
 * The rows the current route reveals: the path through the document's
 * outline and the listings already delivered to the node that opens the
 * current page. Revealing lists nothing; an unlisted node stays closed.
 */
export function inspectionOutlineAncestorIds(
  session: InspectionSessionBinding,
): readonly string[] {
  if (session.tab.kind === "run") {
    return session.route.root === "run" ? ["run"] : [];
  }
  const current = currentPageId(session);
  if (current === null) return [];
  const view = session.document;
  const walk = (nodes: readonly DocumentOutlineNode[], trail: readonly string[]): readonly string[] | null => {
    for (const node of nodes) {
      if (nodePageId(node) === current) return trail;
      const here = [...trail, outlineRowId(node.id)];
      const found = walk([...(node.children ?? []), ...(view.outline[node.id]?.nodes ?? [])], here);
      if (found) return found;
    }
    return null;
  };
  return walk(view.overview.document.outline, []) ?? [];
}
