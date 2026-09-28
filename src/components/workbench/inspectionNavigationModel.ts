import { BUILD_QUERY } from "../../buildSelection";
import {
  isRequestableCallability,
  type FormatCapabilities,
} from "../../formats/frontend";
import { landingPageId } from "../../formats/frontend/documentModel";
import type {
  DocumentPageDescriptor,
  InspectionRoute,
  InspectionSessionBinding,
} from "../../types";
import { documentFileRoute, overviewFileRoute } from "../../workbench/inspectionRoute";

export interface InspectionNavigationLabels {
  ariaLabel: string;
  /** What the Session is bound to, and how that binding was computed. */
  revision: string;
  query: string;
  run: string;
  runSummary: string;
  plans: string;
  arrow: string;
  /** An Outline node whose children are being listed. */
  loading: string;
  loadMore: string;
  loadMoreAria(label: string): string;
  listFailed(label: string, error: string): string;
  /** The Session's Outline listing bound stopped a node's listing. */
  truncated: string;
  /** A node label with the member count its producer stated. */
  counted(label: string, count: number): string;
}

export interface InspectionNavigationNode {
  id: string;
  label: string;
  route: InspectionRoute | null;
  children: InspectionNavigationNode[];
}

export interface InspectionNavigationItem {
  id: string;
  label: string;
  route: InspectionRoute;
  path: string;
}

export function flattenInspectionNavigation(
  nodes: readonly InspectionNavigationNode[],
): InspectionNavigationItem[] {
  const result: InspectionNavigationItem[] = [];
  const visit = (node: InspectionNavigationNode, ancestors: readonly string[]) => {
    const path = [...ancestors, node.label];
    if (node.route) {
      result.push({ id: node.id, label: node.label, route: node.route, path: path.join(" › ") });
    }
    for (const child of node.children) visit(child, path);
  };
  for (const node of nodes) visit(node, []);
  return result;
}

/** Quick Access destinations: every page the Session can open now, and its roots. */
export function projectQuickInspectionNavigation(
  session: InspectionSessionBinding,
  labels: InspectionNavigationLabels,
  formatCapabilities: FormatCapabilities,
): InspectionNavigationItem[] {
  return flattenInspectionNavigation(projectInspectionNavigation(
    session,
    labels,
    formatCapabilities,
  ));
}

/** A deferred page is named by its trail, so two `Page #0` of two chunks stay apart. */
function descriptorLabel(descriptor: DocumentPageDescriptor): string {
  return descriptor.breadcrumbs.length > 1
    ? descriptor.breadcrumbs.map((crumb) => crumb.label).join(" › ")
    : descriptor.title;
}

/**
 * The routes a Tab can take without a read: its document's landing page and
 * listed pages, the deferred pages the Session already opened, the Revision
 * and Query. A Run Tab offers the pages its own evidence supports.
 */
export function projectInspectionNavigation(
  session: InspectionSessionBinding,
  labels: InspectionNavigationLabels,
  formatCapabilities: FormatCapabilities,
): InspectionNavigationNode[] {
  if (session.tab.kind === "run") {
    // Every Run offers the pages its own evidence supports (ADR-0155).
    const pageLabels = { summary: labels.runSummary, plans: labels.plans, arrow: labels.arrow };
    const children = (session.runPages ?? ["summary"]).flatMap((page) => (
      page === "results" ? [] : [leaf(`run:${page}`, pageLabels[page], { root: "run", page })]
    ));
    return [{ id: "run", label: labels.run, route: null, children }];
  }
  const view = session.document;
  const overview = view.overview;
  const kind = overview.targetKind;
  const landing = landingPageId(overview);
  const lost = session.tab.presentation.state === "lost";
  const producer = session.producer ?? overview.worker ?? null;
  const scoped = producer ? formatCapabilities.forProvider(producer) : formatCapabilities;
  const fileAvailable = !lost
    && isRequestableCallability(scoped.projectRoute(overviewFileRoute(kind)).required.callability);
  const pages: InspectionNavigationNode[] = fileAvailable
    ? [
        ...overview.document.pages.slice(1).map((page) => leaf(
          `page:${page.id}`, page.title, { root: "file", file: documentFileRoute(kind, page.id, landing) },
        )),
        ...Object.values(view.descriptors).map((descriptor) => leaf(
          `page:${descriptor.id}`,
          descriptorLabel(descriptor),
          { root: "file", file: documentFileRoute(kind, descriptor.id, landing) },
        )),
      ]
    : [];
  const query = BUILD_QUERY && !lost && (() => {
    const action = scoped.projectQuery(kind);
    return action.kind === "function" && isRequestableCallability(action.callability);
  })();
  return [
    {
      id: "file",
      label: overview.document.title,
      route: fileAvailable ? { root: "file", file: overviewFileRoute(kind) } : null,
      children: pages,
    },
    // Beside the file rather than under it: the Revision is a fact about the
    // Session's binding, not a level of the target's structure (ADR-0109).
    leaf("revision", labels.revision, { root: "revision" }),
    ...(query ? [leaf("query", labels.query, { root: "query" })] : []),
  ];
}

function leaf(
  id: string,
  label: string,
  route: InspectionRoute,
): InspectionNavigationNode {
  return { id, label, route, children: [] };
}
