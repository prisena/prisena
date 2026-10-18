import type {
  PlanArtifact,
  PlanProjection,
  PlanProjectionNode,
} from "../../types";

/**
 * How a Plan phase is drawn: its Map or its authoritative Raw text. A
 * presentation choice, never an address; Profile is the Run page's own view
 * (ADR-0182), so it is no longer a Plan representation.
 */
export type PlanRepresentation = "map" | "raw";

export const PLAN_REPRESENTATIONS: readonly PlanRepresentation[] = ["map", "raw"];

/**
 * How a Run page presents its Plan phases, kept while the page is shown so a
 * view chosen away and back finds them as the reader left them: the operator
 * selected on each phase's Map (Profile selects in its own phase's), Map or
 * Raw for each phase, and the operator whose Raw line the reader asked for.
 * Presentation only, keyed by artifact; it owns no evidence.
 */
export interface PlanPresentationState {
  readonly selections: ReadonlyMap<string, string>;
  readonly representations: ReadonlyMap<string, PlanRepresentation>;
  readonly rawFocus: ReadonlyMap<string, string>;
}

export const EMPTY_PLAN_PRESENTATION: PlanPresentationState = Object.freeze({
  selections: new Map(),
  representations: new Map(),
  rawFocus: new Map(),
});

export interface OrderedPlanNode {
  node: PlanProjectionNode;
  depth: number;
  order: number;
  parentId: string | null;
  childIds: string[];
}

/** A phase's operator graph (version 2: nodes carry no metrics; Executed nodes name their instances). */
export function operatorProjection(artifact: PlanArtifact): PlanProjection | null {
  return artifact.projections.find(
    (projection) =>
      projection.schema.name === "prisena.operator-graph" &&
      projection.schema.version === 2 &&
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

  if (requested === "raw") return "raw";
  return hasMap ? "map" : "raw";
}

/**
 * The line of the artifact's Raw text that states one operator, or `null`
 * when the text does not name it unambiguously. Presentation only: the
 * engine prints each operator of a phase on its own line, in the order its
 * projection lists them, so the first line of the operator's own label —
 * exactly as the engine wrote it, without the line break it ends with —
 * begins its line. A label several operators share is matched by its place
 * among them, and only where the Raw text names that label as many times as
 * the projection does; a projection or Raw text cut at its bound, an embedded
 * subquery or any other disagreement locates nothing. Nothing here derives
 * topology or a value from the Raw text (ADR-0007).
 */
export function rawLineOfNode(artifact: PlanArtifact, nodeId: string): number | null {
  const projection = operatorProjection(artifact);
  const node = projection?.nodes.find((candidate) => candidate.id === nodeId);
  if (!projection || !node) return null;
  const label = rawLabelLine(node.nativeLabel);
  if (label.length === 0) return null;
  const named = projection.nodes.filter((candidate) => rawLabelLine(candidate.nativeLabel) === label);
  const lines: number[] = [];
  artifact.raw.text.split("\n").forEach((line, index) => {
    const text = line.trimStart();
    if (text === label || text.startsWith(`${label}, `) || text.startsWith(`${label} [`)) lines.push(index);
  });
  if (lines.length !== named.length) return null;
  return lines[named.indexOf(node)] ?? null;
}

/** The first line of an operator's native label, as its Raw line begins. */
function rawLabelLine(label: string): string {
  return (label.split("\n", 1)[0] ?? "").trimEnd();
}

/** Where a cut Raw text stopped: partway through one operator's line, or just before one. */
export interface RawCut {
  readonly instance: number;
  readonly partway: boolean;
}

/**
 * Where the Executed phase's cut Raw text stopped, read against the Run's
 * Operator Instances in their pre-order (ADR-0180 decision 14, #655 Q3): the
 * engine prints one line per operator, each beginning with its own label,
 * so the last line names the operator the cut fell in, or that line ended
 * whole — the text ends with its line break, or with no more than the next
 * line's indentation — and the cut fell before the next operator. An
 * implicit wrapper the text does not print is passed over. Presentation
 * only, read from labels the segment carries; `null` for a text that is
 * whole, or when any line disagrees, so nothing is guessed.
 */
export function rawCutOperator(
  artifact: PlanArtifact,
  operators: readonly { readonly instance: number; readonly nativeLabel: string; readonly implicit: boolean }[],
): RawCut | null {
  if (artifact.raw.completeness !== "truncated" || operators.length === 0) return null;
  const lines = artifact.raw.text.split("\n");
  // A last line of nothing but indentation began no operator's label: the
  // line before it ended whole, and the cut fell before the next operator.
  let whole = false;
  while (lines.length > 0 && lines.at(-1)!.trim() === "") {
    lines.pop();
    whole = true;
  }
  if (lines.length === 0) return { instance: operators[0]!.instance, partway: false };
  let next = 0;
  for (let index = 0; index < lines.length; index += 1) {
    const line = lines[index]!.trimStart();
    const last = index === lines.length - 1;
    let matched = false;
    while (next < operators.length) {
      const label = rawLabelLine(operators[next]!.nativeLabel);
      // A line cut short is its operator's from any part of the label on.
      const begins = label.length > 0 && (line === label || line.startsWith(`${label}, `) || line.startsWith(`${label} [`)
        || (last && !whole && (label.startsWith(line) || line.startsWith(label))));
      if (begins) {
        matched = true;
        break;
      }
      if (!operators[next]!.implicit) return null;
      next += 1;
    }
    if (!matched) return null;
    if (last) {
      if (!whole) return { instance: operators[next]!.instance, partway: true };
      const after = operators[next + 1];
      return after ? { instance: after.instance, partway: false } : null;
    }
    next += 1;
  }
  return null;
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
