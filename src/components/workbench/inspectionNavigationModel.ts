import { BUILD_FORMAT_PAIMON, BUILD_QUERY } from "../../buildSelection";
import {
  isRequestableCallability,
  type FormatCapabilities,
  type ManagedFormatTargetKind,
} from "../../formats/frontend";
import type {
  DeltaPageRequest,
  HudiPageRequest,
  IcebergPageRequest,
  InspectionRoute,
  InspectionSessionBinding,
  PaimonAccountPageRequest,
  PaimonDataFileIdentityItem,
  ParquetPage
} from "../../types";
import {
  inspectionRouteKey
} from "../../workbench/inspectionRoute";
import {
  isStablePaimonNavigationId,
} from "../paimon/paimonInformationArchitecture";

export interface InspectionNavigationLabels {
  ariaLabel: string;
  fileOverview: string;
  schema: string;
  /** A format's own type tree, which is never the Paimon table's bound schema. */
  formatSchema: string;
  rowGroups: string;
  /** What the Session is bound to, and how that binding was computed. */
  revision: string;
  query: string;
  run: string;
  runSummary: string;
  plans: string;
  queryScanAccount: string;
  arrow: string;
  rowGroup(ordinal: number): string;
  rowGroupRange(start: number, end: number): string;
  columnChunk(ordinal: number): string;
  columnRange(start: number, end: number): string;
  page(ordinal: number, kind?: ParquetPage["kind"]): string;
  pageRange(start: number, end: number): string;
  storedPayload: string;
  orcStripes: string;
  orcStripe(ordinal: number): string;
  orcColumn(column: number): string;
  orcStream(stream: number): string;
  loading: string;
  snapshot: string;
  currentRevision: string;
  metadataLineage: string;
  currentState: string;
  capabilities?: string;
  manifests: string;
  manifestList(role: "base" | "delta" | "changelog"): string;
  manifestOccurrence(ordinal: number, manifest: string): string;
  sharedManifestArtifact(manifest: string): string;
  dataFiles: string;
  dataFile: string;
  revealDataFileIdentity(fileName: string): string;
  layout: string;
  partitionIdentity: string;
  unpartitioned: string;
  bucketCoordinate(mode: string, bucket: number): string;
  changelog: string;
  indexes: string;
  deletionVectors: string;
  /**
   * Iceberg's own nouns. Grouped rather than flattened beside Paimon's because
   * a Manifest Occurrence means one thing in each format and the two must not
   * come to share a label by sharing a field name (ADR-0082).
   */
  iceberg: {
    boundSnapshot: string;
    schema: string;
    partitionSpecs: string;
    sortOrders: string;
    manifestOccurrences: string;
    manifestArtifacts: string;
    fileIdentities: string;
    retainedValues: string;
    occurrence(ordinal: string): string;
    entry(ordinal: string): string;
  };
  /** Hudi's own nouns, grouped for the same reason Iceberg's and Delta's are. */
  hudi: {
    boundInstant: string;
    contract: string;
    timeline: string;
    instantMetadata: string;
    partitions: string;
    fileGroups: string;
    fileSlices: string;
    artifacts: string;
    logBlocks: string;
    activeBaseFiles: string;
    operations: string;
    capabilities: string;
    providerInventory: string;
    resourceAccount: string;
    rawValues: string;
  };
  /** Delta's own nouns, grouped for the same reason Iceberg's are. */
  delta: {
    boundVersion: string;
    protocol: string;
    metadata: string;
    capabilities: string;
    logArtifacts: string;
    actionOccurrences: string;
    cdf: string;
    activeFiles: string;
    tombstones: string;
    providerInventory: string;
  };
  avroHeader: string;
  avroBlocks: string;
  avroBlock(ordinal: number): string;
  csvContract: string;
  manifestRange(start: number, end: number): string;
  entryRange(start: number, end: number): string;
}

export interface InspectionNavigationNode {
  id: string;
  label: string;
  route: InspectionRoute | null;
  children: InspectionNavigationNode[];
  /** Closed retained-page request used only when Outline discloses this node. */
  loadRequest?: PaimonAccountPageRequest;
  /** Closed Iceberg account request used only by Outline disclosure. */
  icebergLoadRequest?: IcebergPageRequest;
  deltaLoadRequest?: DeltaPageRequest;
  hudiLoadRequest?:HudiPageRequest;
  /** Format-native child admission carried by a Current Revision identity. */
  dataFileStructure?: {
    format: PaimonDataFileIdentityItem["fileFormat"];
    availability: PaimonDataFileIdentityItem["structureAvailability"];
  };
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

/** Stable destinations plus the exact active evidence route for Paimon. */
export function projectQuickInspectionNavigation(
  session: InspectionSessionBinding,
  labels: InspectionNavigationLabels,
  formatCapabilities: FormatCapabilities,
): InspectionNavigationItem[] {
  const items = flattenInspectionNavigation(projectInspectionNavigation(
    session,
    labels,
    formatCapabilities,
  ));
  if (!BUILD_FORMAT_PAIMON || session.data.targetKind !== "paimonTable") return items;
  const activeRouteKey = inspectionRouteKey(session.route);
  return items.filter((item) => (
    isStablePaimonNavigationId(item.id)
    || inspectionRouteKey(item.route) === activeRouteKey
  ));
}

export function projectInspectionNavigation(
  session: InspectionSessionBinding,
  labels: InspectionNavigationLabels,
  formatCapabilities: FormatCapabilities,
): InspectionNavigationNode[] {
  if (session.tab.kind === "run") {
    const producer = session.tab.producer;
    const scoped = producer ? formatCapabilities.forProvider(producer) : formatCapabilities;
    const module = scoped.frontendModule(session.data.targetKind);
    const plugin = module.pluginContributions;
    const children = plugin && producer
      ? plugin.query
        ? (session.runPages ?? []).flatMap(key => {
            const page = plugin.query?.pages.find(item => item.key === key);
            return page ? [leaf(`run:${key}`, page.label(labels), {
              root: "run", page: "plugin", providerId: producer.workerGroupId, key,
            })] : [];
          })
        : []
      : [
          leaf("run:summary", labels.runSummary, { root: "run", page: "summary" }),
          leaf("run:plans", labels.plans, { root: "run", page: "plans" }),
          leaf("run:query-scan-account", labels.queryScanAccount, {
            root: "run", page: "query-scan-account",
          }),
          leaf("run:arrow", labels.arrow, { root: "run", page: "arrow" }),
        ];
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
  targetKind: ManagedFormatTargetKind,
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
      // Keep an original display-only leaf: shared Manifest-artifact context
      // and bounded loading markers intentionally have no Route or children.
      // A grouping node whose selected descendants were all removed may go.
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
function chain(nodes: InspectionNavigationNode[]): InspectionNavigationNode[] {
  if (nodes.length < 2) return nodes;
  const [first, ...rest] = nodes;
  return [{ ...first, children: chain(rest) }];
}

function leaf(
  id: string,
  label: string,
  route: InspectionRoute,
): InspectionNavigationNode {
  return { id, label, route, children: [] };
}

function unsupportedFormatNavigation(targetKind: string): never {
  throw new Error(`Selected frontend module does not project navigation for ${targetKind}`);
}

function ensureNavigationPath(
  siblings: InspectionNavigationNode[],
  path: readonly InspectionNavigationNode[],
) {
  const [next, ...rest] = path;
  if (!next) return;
  const existing = siblings.find((node) => node.id === next.id);
  if (existing) {
    ensureNavigationPath(existing.children, rest);
    return;
  }
  siblings.push({
    ...next,
    children: [...next.children],
  });
  ensureNavigationPath(siblings.at(-1)!.children, rest);
}
