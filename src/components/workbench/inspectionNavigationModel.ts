import { BUILD_QUERY } from "../../buildSelection";
import {
  isRequestableCallability,
  type FormatCapabilities,
} from "../../formats/frontend";
import type {
  InspectionRoute,
  InspectionSessionBinding,
  TargetKind,
  ParquetPage
} from "../../types";

export interface InspectionNavigationLabels {
  ariaLabel: string;
  fileOverview: string;
  schema: string;
  rowGroups: string;
  /** What the Session is bound to, and how that binding was computed. */
  revision: string;
  query: string;
  run: string;
  runSummary: string;
  plans: string;
  arrow: string;
  rowGroup(ordinal: number): string;
  rowGroupRange(start: number, end: number): string;
  columnChunk(ordinal: number): string;
  columnRange(start: number, end: number): string;
  page(ordinal: number, kind?: ParquetPage["kind"]): string;
  pageRange(start: number, end: number): string;
  storedPayload: string;
  loading: string;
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

/** Quick Access destinations: every navigable node the Session projects. */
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
    return [{
      id: "run",
      label: labels.run,
      route: null,
      children,
    }];
  }

  const producer = session.producer ?? session.data.overview?.worker;
  const scoped = producer ? formatCapabilities.forProvider(producer) : formatCapabilities;
  const formatModule = scoped.frontendModule(session.data.targetKind);
  const moduleNavigation = formatModule.projectNavigation?.(session, labels);
  if (!moduleNavigation) {
    throw new Error(`Selected ${session.data.targetKind} frontend has no navigation projection`);
  }
  const file = moduleNavigation;
  const navigation = [
    file,
    // Beside the file rather than under it: the Revision is a fact about the
    // Session's binding, not a level of the target's structure (ADR-0109).
    leaf("revision", labels.revision, { root: "revision" }),
    ...(BUILD_QUERY ? [leaf("query", labels.query, { root: "query" })] : []),
  ];
  return filterManagedFormatNavigation(
    navigation,
    session.data.targetKind,
    scoped,
    session.tab.presentation.state === "lost",
  );
}

/**
 * Apply the frozen application capability snapshot after each format has
 * projected its own hierarchy. A missing parent route may still carry
 * independently available descendants, so it becomes a presentation-only
 * container instead of deleting the subtree.
 */
function filterManagedFormatNavigation(
  nodes: readonly InspectionNavigationNode[],
  targetKind: TargetKind,
  formatCapabilities: FormatCapabilities,
  lost: boolean,
): InspectionNavigationNode[] {
  return nodes.flatMap((node): InspectionNavigationNode[] => {
    const children = filterManagedFormatNavigation(
      node.children,
      targetKind,
      formatCapabilities,
      lost,
    );
    if (node.route === null) {
      // Keep an original display-only leaf: bounded loading markers
      // intentionally have no Route or children. A grouping node whose
      // selected descendants were all removed may go.
      return node.children.length > 0 && children.length === 0
        ? []
        : [{ ...node, children }];
    }
    if (node.route.root === "revision" || node.route.root === "run") {
      return [{ ...node, children }];
    }
    // A lost Session keeps only its Run Tabs navigable (ADR-0145).
    const available = lost
      ? false
      : node.route.root === "query"
      ? (() => {
          const action = formatCapabilities.projectQuery(targetKind);
          return action.kind === "function" && isRequestableCallability(action.callability);
        })()
      : isRequestableCallability(
          formatCapabilities.projectRoute(node.route.file).required.callability,
        );
    if (available) {
      return [{ ...node, children }];
    }
    return children.length === 0
      ? []
      : [{ ...node, route: null, children }];
  });
}

function leaf(
  id: string,
  label: string,
  route: InspectionRoute,
): InspectionNavigationNode {
  return { id, label, route, children: [] };
}
