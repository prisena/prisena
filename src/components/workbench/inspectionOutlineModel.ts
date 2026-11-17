import {
  isRequestableCallability,
  type FormatCapabilities,
} from "../../formats/frontend";
import {
  DOCUMENT_BOUNDS,
  documentPageIdOfRoute,
  landingPageId,
  resolveDocumentPage,
} from "../../formats/frontend/documentModel";
import type {
  DocumentOutlineNode,
  DocumentOperationRef,
  DocumentPageDescriptor,
  InspectionRoute,
  InspectionSessionBinding,
} from "../../types";
import { MAX_SESSION_OUTLINE_NODES } from "../../workbench/documentState";
import {
  documentFileRoute,
  inspectionRouteKey,
  inspectionRoutePage,
  overviewFileRoute,
} from "../../workbench/inspectionRoute";
import {
  projectInspectionNavigation,
  RUN_ROOT_ID,
  runViewNodeId,
  runViewOfNodeId,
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
  /** One view of a Run's page: Results, Plan or Profile (ADR-0182). */
  | "runView"
  /** One address of a Run's page under its view. */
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
  readonly failure?: import("../../types").WorkbenchFailure;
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
  // A view of a page is still that page's row (ADR-0178).
  const currentKey = inspectionRouteKey(inspectionRoutePage(session.route));
  if (session.tab.kind === "run") {
    // The Run, its page's views, then their addresses; the address the page
    // shows is the current row, and activating one shows its view (ADR-0182).
    const route = session.route;
    const appendNavigation = (node: InspectionNavigationNode, depth: number) => {
      const expandable = node.children.length > 0;
      const kind = node.id === RUN_ROOT_ID ? "run" : node.route === null ? "runView" : "runPage";
      // A view with no address of its own to list — the Results of a Run
      // that delivered none — is itself where the page stands.
      const current = node.route !== null
        ? inspectionRouteKey(node.route) === currentKey
        : !expandable && route.root === "run" && runViewOfNodeId(node.id) === route.view;
      rows.push(plainRow(node.id, node.label, depth, kind, node.route, current, expandable,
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
    const status = (suffix: string, text: string, listMore: string | null = null, ariaLabel?: string,
      failure?: InspectionOutlineRow["failure"]) => rows.push({
      ...plainRow(`${id}:${suffix}`, text, depth + 1, "status", null, false, false, false),
      listMore,
      placeholder: listMore === null,
      ...(ariaLabel === undefined ? {} : { ariaLabel }),
      ...(failure === undefined ? {} : { failure }),
    });
    if (listing.status === "loading") status("loading", labels.loading);
    else if (listing.status === "failed") {
      status("failed", labels.listFailed(node.label, listing.error?.message ?? ""), readable ? node.id : null,
        undefined, listing.error ?? undefined);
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

export interface InspectionOutlineReveal {
  readonly ancestorIds: readonly string[];
  /** One existing retained listing needed to reach the current page. */
  readonly listing: {
    readonly nodeId: string;
    readonly operation: DocumentOperationRef;
    readonly retainedNodes: number;
  } | null;
}

/**
 * Follow a real page's breadcrumb trail through the real Outline, one bounded
 * listing at a time. Labels are compared as complete trails, never as a node
 * title or a format-specific id. An ambiguous trail cannot choose a branch.
 */
export function projectInspectionOutlineReveal(
  session: InspectionSessionBinding,
): InspectionOutlineReveal {
  const empty: InspectionOutlineReveal = { ancestorIds: [], listing: null };
  if (session.tab.kind === "run") {
    // The path to the address the page shows: the Run, then its view.
    if (session.route.root !== "run") return empty;
    return {
      ...empty,
      ancestorIds: session.runAddresses?.delivered
        ? [RUN_ROOT_ID, runViewNodeId(session.route.view)]
        : [RUN_ROOT_ID],
    };
  }
  const current = currentPageId(session);
  if (current === null) return empty;
  const view = session.document;
  const page = resolveDocumentPage(view, current);
  const targetTrail = page?.breadcrumbs.map((crumb) => crumb.label) ?? [];
  type Candidate = { node: DocumentOutlineNode; ancestors: readonly string[]; depth: number };
  let exact: readonly string[] | null = null;
  const candidates: Candidate[] = [];
  const visited = new Set<string>();
  const walk = (nodes: readonly DocumentOutlineNode[], ancestors: readonly string[]) => {
    for (const node of nodes) {
      // Retained listings are separately validated. A repeated id across
      // them must not turn a presentation walk into a cycle.
      if (visited.has(node.id)) continue;
      if (visited.size >= MAX_SESSION_OUTLINE_NODES + DOCUMENT_BOUNDS.outlineNodes) return;
      visited.add(node.id);
      const id = nodePageId(node);
      if (id === current) exact ??= ancestors;
      const here = [...ancestors, outlineRowId(node.id)];
      // A link's opening descriptor may use a placeholder ancestor title.
      // Prefer a delivered page, then the document/listing's actual trail.
      const trail = id === null ? undefined : (view.pages[id]?.page?.breadcrumbs
        ?? view.overview.document.pages.find((listed) => listed.id === id)?.breadcrumbs
        ?? node.deferredPage?.breadcrumbs
        ?? view.descriptors[id]?.breadcrumbs);
      // Empty trails name no structural level. The landing row is still
      // included through each matching branch's actual Outline ancestors.
      if (trail && trail.length > 0 && trail.length < targetTrail.length
        && trail.every((crumb, index) => crumb.label === targetTrail[index])) {
        candidates.push({ node, ancestors: here, depth: trail.length });
      }
      walk([...(node.children ?? []), ...(view.outline[node.id]?.nodes ?? [])], here);
    }
  };
  walk(view.overview.document.outline, []);
  if (exact !== null) return { ...empty, ancestorIds: exact };
  const deepest = Math.max(0, ...candidates.map((candidate) => candidate.depth));
  const matches = candidates.filter((candidate) => candidate.depth === deepest);
  if (matches.length !== 1) return empty;
  const { node, ancestors } = matches[0]!;
  const held = view.outline[node.id];
  const retainedNodes = Object.values(view.outline).reduce((sum, listing) => sum + listing.nodes.length, 0);
  const operation = held === undefined ? node.more : held.more;
  const mayList = session.tab.presentation.state !== "lost" && !session.tab.closing
    && retainedNodes < MAX_SESSION_OUTLINE_NODES
    && (held === undefined || (held.status === "loaded" && !held.truncated));
  return {
    ancestorIds: ancestors,
    listing: mayList && operation ? { nodeId: node.id, operation, retainedNodes } : null,
  };
}

/** The already known path, including a branch whose children must be listed. */
export function inspectionOutlineAncestorIds(session: InspectionSessionBinding): readonly string[] {
  return projectInspectionOutlineReveal(session).ancestorIds;
}
