import type {
  PlanArtifact,
  PlanProjection,
  PlanProjectionNode,
} from "../../types";

export type PlanRepresentation = "map" | "profile" | "raw";

export const PLAN_REPRESENTATIONS: readonly PlanRepresentation[] = ["map", "profile", "raw"];

export interface OrderedPlanNode {
  node: PlanProjectionNode;
  depth: number;
  order: number;
  parentId: string | null;
  childIds: string[];
}

export function operatorProjection(artifact: PlanArtifact): PlanProjection | null {
  return artifact.projections.find(
    (projection) =>
      projection.schema.name === "prisena.operator-graph" &&
      projection.schema.version === 1 &&
      projection.derivedFrom === artifact.artifactId,
  ) ?? null;
}

export function selectedPlanProjectionNode(
  artifact: PlanArtifact,
  selections: ReadonlyMap<string, string>,
): PlanProjectionNode | null {
  const projection = operatorProjection(artifact);
  if (!projection) return null;

  const rememberedNodeId = selections.get(artifact.artifactId);
  const rememberedNode = rememberedNodeId
    ? projection.nodes.find((node) => node.id === rememberedNodeId)
    : null;
  if (rememberedNode) return rememberedNode;

  const nodeIds = new Set(projection.nodes.map((node) => node.id));
  const rootId = projection.roots.find((candidate) => nodeIds.has(candidate));
  return projection.nodes.find((node) => node.id === rootId)
    ?? projection.nodes[0]
    ?? null;
}

export function rememberPlanProjectionNode(
  selections: ReadonlyMap<string, string>,
  artifact: PlanArtifact,
  nodeId: string,
): ReadonlyMap<string, string> {
  const projection = operatorProjection(artifact);
  if (!projection?.nodes.some((node) => node.id === nodeId)) return selections;
  if (selections.get(artifact.artifactId) === nodeId) return selections;

  const nextSelections = new Map(selections);
  nextSelections.set(artifact.artifactId, nodeId);
  return nextSelections;
}

export function resolvePlanRepresentation(
  artifact: PlanArtifact | null,
  requested?: PlanRepresentation,
): PlanRepresentation {
  if (!artifact) return "raw";
  const projection = operatorProjection(artifact);
  const hasMap = Boolean(projection?.nodes.length);
  const hasProfile = Boolean(projection?.nodes.some((node) => node.metrics.length > 0));

  if (requested === "profile" && hasProfile) return "profile";
  if (requested === "map" && hasMap) return "map";
  if (requested === "raw") return "raw";
  if (hasProfile) return "profile";
  if (hasMap) return "map";
  return "raw";
}

/**
 * What one artifact shows: the representation chosen for it in this pane,
 * else the one the reader last chose for any Plan (`preferred`, ADR-0173),
 * else its own default — each only where the artifact can draw it.
 */
export function selectedPlanRepresentation(
  artifact: PlanArtifact,
  representations: ReadonlyMap<string, PlanRepresentation>,
  preferred?: PlanRepresentation,
): PlanRepresentation {
  return resolvePlanRepresentation(
    artifact,
    representations.get(artifact.artifactId) ?? preferred,
  );
}

export function rememberPlanRepresentation(
  representations: ReadonlyMap<string, PlanRepresentation>,
  artifact: PlanArtifact,
  requested: PlanRepresentation,
): ReadonlyMap<string, PlanRepresentation> {
  if (resolvePlanRepresentation(artifact, requested) !== requested) {
    return representations;
  }
  if (representations.get(artifact.artifactId) === requested) {
    return representations;
  }

  const nextRepresentations = new Map(representations);
  nextRepresentations.set(artifact.artifactId, requested);
  return nextRepresentations;
}

export function orderPlanNodes(projection: PlanProjection): OrderedPlanNode[] {
  const byId = new Map(projection.nodes.map((node) => [node.id, node]));
  const children = new Map<string, string[]>();
  const indegree = new Map(projection.nodes.map((node) => [node.id, 0]));
  for (const edge of projection.edges) {
    if (!byId.has(edge.source) || !byId.has(edge.target)) continue;
    const current = children.get(edge.source) ?? [];
    current.push(edge.target);
    children.set(edge.source, current);
    indegree.set(edge.target, (indegree.get(edge.target) ?? 0) + 1);
  }

  const ordered: OrderedPlanNode[] = [];
  const visited = new Set<string>();
  const visit = (id: string, depth: number, parentId: string | null): boolean => {
    if (visited.has(id)) return false;
    const node = byId.get(id);
    if (!node) return false;
    visited.add(id);
    const item: OrderedPlanNode = {
      node,
      depth,
      order: ordered.length,
      parentId,
      childIds: [],
    };
    ordered.push(item);
    for (const child of children.get(id) ?? []) {
      if (visit(child, depth + 1, id)) item.childIds.push(child);
    }
    return true;
  };

  // Projection roots are presentation hints, but valid input edges remain the
  // topology authority. Visit declared zero-indegree roots first, then any
  // omitted zero-indegree roots. The final passes safely cover cycles and
  // malformed root lists without discarding reachable edges.
  for (const root of projection.roots) {
    if ((indegree.get(root) ?? -1) === 0) visit(root, 0, null);
  }
  for (const node of projection.nodes) {
    if ((indegree.get(node.id) ?? -1) === 0) visit(node.id, 0, null);
  }
  for (const root of projection.roots) visit(root, 0, null);
  for (const node of projection.nodes) visit(node.id, 0, null);
  return ordered;
}

/** DataFusion-only decoration; this is never exposed as semantic Plan evidence. */
export function dataFusionPresentationTone(nativeKind: string) {
  const value = nativeKind.toLowerCase();
  if (value.includes("scan") || value.includes("source")) return "scan";
  if (value.includes("filter")) return "filter";
  if (value.includes("aggregate") || value.includes("group")) return "aggregate";
  if (value.includes("repartition") || value.includes("exchange")) return "exchange";
  if (value.includes("projection") || value.includes("project")) return "project";
  if (value.includes("sort")) return "sort";
  if (value.includes("join")) return "join";
  return "neutral";
}
