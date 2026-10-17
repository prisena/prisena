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
  RunAddresses,
  RunView,
} from "../../types";
import { documentFileRoute, overviewFileRoute } from "../../workbench/inspectionRoute";

export interface InspectionNavigationLabels {
  ariaLabel: string;
  /** What the Session is bound to, and how that binding was computed. */
  revision: string;
  query: string;
  /** A Run Tab's Run, named as its page names it. */
  run: string;
  /** A Run page's three views and their second views (ADR-0182). */
  runResults: string;
  runRows: string;
  runBatches: string;
  runPlan: string;
  runProfile: string;
  runOperators: string;
  runObservations: string;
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
 * and Query. A Run Tab offers its page's addresses.
 */
export function projectInspectionNavigation(
  session: InspectionSessionBinding,
  labels: InspectionNavigationLabels,
  formatCapabilities: FormatCapabilities,
): InspectionNavigationNode[] {
  if (session.tab.kind === "run") {
    return [{ id: RUN_ROOT_ID, label: labels.run, route: null, children: runAddressNodes(session.runAddresses ?? null, labels) }];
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

/** The Outline row of a Run Tab's Run, whose rows are its page's addresses. */
export const RUN_ROOT_ID = "run";

/** The Outline row of one view of a Run's page. */
export function runViewNodeId(view: RunView): string {
  return `run:${view}`;
}

const RUN_VIEW_NODE_IDS: ReadonlyMap<string, RunView> = new Map(
  (["results", "plan", "profile"] as const).map((view) => [runViewNodeId(view), view]),
);

/** The view a Run page's view row names; `null` for every other row. */
export function runViewOfNodeId(id: string): RunView | null {
  return RUN_VIEW_NODE_IDS.get(id) ?? null;
}

/**
 * A Run page's addresses as the Outline lists them (ADR-0182 decision 5):
 * Results with its Rows when it delivered Results and, when it retained
 * batch summaries, Batches; Plan with each phase the Run delivered, in the
 * engine's names; Profile with its Operators and Observations when the Run
 * kept metrics. A view is a group, its second views the rows that show it.
 * Only what the Run has is listed, so a Run that delivered nothing — queued,
 * running, or failed or canceled without evidence — lists nothing, and a
 * failed or canceled Run that left evidence lists Results without Rows: its
 * view says it has none (#656 scenario 10). Operator Instances are the page's
 * content, never rows here. A view's row has no address of its own:
 * activating it chooses the view, as its evidence Tab does, at the address
 * last chosen in it.
 */
function runAddressNodes(addresses: RunAddresses | null, labels: InspectionNavigationLabels): InspectionNavigationNode[] {
  if (!addresses?.delivered) return [];
  const group = (view: RunView, label: string, children: InspectionNavigationNode[]): InspectionNavigationNode => ({
    id: runViewNodeId(view), label, route: null, children,
  });
  return [
    group("results", labels.runResults, addresses.results ? [
      leaf("run:results:rows", labels.runRows, { root: "run", view: "results", part: "rows" }),
      ...(addresses.batches
        ? [leaf("run:results:batches", labels.runBatches, { root: "run", view: "results", part: "batches" })]
        : []),
    ] : []),
    ...(addresses.phases.length > 0 ? [group("plan", labels.runPlan, addresses.phases.map((phase) => leaf(
      `run:plan:${phase.id}`, phase.name, { root: "run", view: "plan", phase: phase.id },
    )))] : []),
    ...(addresses.profile ? [group("profile", labels.runProfile, [
      leaf("run:profile:operators", labels.runOperators, { root: "run", view: "profile", part: "operators" }),
      leaf("run:profile:observations", labels.runObservations, { root: "run", view: "profile", part: "observations" }),
    ])] : []),
  ];
}
