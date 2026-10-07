import type {
  PlanArtifact,
  PlanEvidence as WirePlanEvidence,
  PlanEvidenceLimits,
  PlanProjection,
  PlanProjectionNode,
  PlanNodeShortfallKind,
  RunMetric,
} from "../generated/wire/types";
import type { PlanEvidence, PlanEvidenceDiagnostic } from "../types";
import { utf8ByteLength } from "./wire";

/**
 * The plan evidence one Run presents, held to the limits the evidence itself
 * states.
 *
 * The Query header's generated validator has already proven the evidence's
 * shape. What a schema cannot state is checked here: every text against the
 * byte limit the evidence declares, identities that must prefix or reference
 * one another, and native text whose captured length must equal what it
 * claims. An item that breaks one of these rules is dropped and the loss is
 * recorded as a diagnostic, so evidence that cannot be read stays explicitly
 * unavailable or truncated rather than being guessed.
 */

interface Kept<T> {
  value: T | null;
  lossy: boolean;
}

interface KeptList<T> {
  items: T[];
  lossy: boolean;
}

function bounded<T>(items: readonly T[], maximum: number): KeptList<T> {
  return items.length <= maximum
    ? { items: [...items], lossy: false }
    : { items: items.slice(0, maximum), lossy: true };
}

function namedValues(
  items: readonly { name: string; value: string }[],
  maximum: number,
  maxNameBytes: number,
  maxValueBytes: number,
): KeptList<{ name: string; value: string }> {
  const kept = bounded(items, maximum);
  const valid = kept.items.filter((item) => (
    utf8ByteLength(item.name) <= maxNameBytes && utf8ByteLength(item.value) <= maxValueBytes
  ));
  return { items: valid, lossy: kept.lossy || valid.length !== kept.items.length };
}

function metric(value: RunMetric, limits: PlanEvidenceLimits): Kept<RunMetric> {
  if (
    utf8ByteLength(value.name) > limits.maxMetricNameBytes
    || utf8ByteLength(value.value) > limits.maxMetricValueBytes
    || (value.scope === "operatorPartition") !== (value.partition !== undefined)
  ) {
    return { value: null, lossy: true };
  }
  const labels = namedValues(
    value.labels,
    limits.maxMetricLabels,
    limits.maxMetricLabelNameBytes,
    limits.maxMetricLabelValueBytes,
  );
  return { value: { ...value, labels: labels.items }, lossy: labels.lossy };
}

function shortfallLimit(kind: PlanNodeShortfallKind, limits: PlanEvidenceLimits): number {
  const values = {
    nodes: limits.maxNodes, edges: limits.maxEdges,
    attributes: limits.maxAttributesPerNode, metrics: limits.maxMetricsPerNode, metricLabels: limits.maxMetricLabels,
    nodeKindBytes: limits.maxNodeKindBytes, nodeLabelBytes: limits.maxNodeLabelBytes,
    attributeNameBytes: limits.maxAttributeNameBytes, attributeValueBytes: limits.maxAttributeValueBytes,
    metricNameBytes: limits.maxMetricNameBytes, metricValueBytes: limits.maxMetricValueBytes,
    metricLabelNameBytes: limits.maxMetricLabelNameBytes, metricLabelValueBytes: limits.maxMetricLabelValueBytes,
    embeddedSubqueries: 0,
  } satisfies Record<PlanNodeShortfallKind, number>;
  return values[kind];
}

function node(value: PlanProjectionNode, artifactId: string, limits: PlanEvidenceLimits, warningCount: number): Kept<PlanProjectionNode> {
  const prefix = `${artifactId}/node/`;
  if (
    !value.id.startsWith(prefix)
    || value.id.length === prefix.length
    || utf8ByteLength(value.nativeKind) > limits.maxNodeKindBytes
    || utf8ByteLength(value.nativeLabel) > limits.maxNodeLabelBytes
  ) {
    return { value: null, lossy: true };
  }
  const attributes = namedValues(
    value.attributes,
    limits.maxAttributesPerNode,
    limits.maxAttributeNameBytes,
    limits.maxAttributeValueBytes,
  );
  const candidates = bounded(value.metrics, limits.maxMetricsPerNode);
  let lossy = attributes.lossy || candidates.lossy;
  const metrics: RunMetric[] = [];
  for (const candidate of candidates.items) {
    const kept = metric(candidate, limits);
    if (kept.value) metrics.push(kept.value);
    lossy ||= kept.lossy;
  }
  const kinds = new Set<PlanNodeShortfallKind>();
  const shortfalls = value.shortfalls?.filter(fact => {
    const valid = !kinds.has(fact.kind)
      && fact.limit === shortfallLimit(fact.kind, limits)
      && (fact.kind !== "nodes" || fact.atLeast)
      && Number.isSafeInteger(fact.omitted) && fact.omitted > 0
      && fact.warningIndices.length <= limits.maxWarningsPerScope
      && new Set(fact.warningIndices).size === fact.warningIndices.length
      && fact.warningIndices.every(index => index < warningCount);
    kinds.add(fact.kind);
    if (!valid) lossy = true;
    return valid;
  });
  return { value: { ...value, attributes: attributes.items, metrics, ...(shortfalls ? { shortfalls } : {}) }, lossy };

}

function projection(value: PlanProjection, artifactId: string, limits: PlanEvidenceLimits): Kept<PlanProjection> {
  if (value.derivedFrom !== artifactId) return { value: null, lossy: true };
  const warnings = bounded(value.warnings, limits.maxWarningsPerScope);
  const candidates = bounded(value.nodes, limits.maxNodes);
  const seen = new Set<string>();
  const nodes: PlanProjectionNode[] = [];
  let lossy = candidates.lossy || warnings.lossy;
  for (const candidate of candidates.items) {
    const kept = node(candidate, artifactId, limits, warnings.items.length);
    if (!kept.value || seen.has(kept.value.id)) {
      lossy = true;
      continue;
    }
    nodes.push(kept.value);
    seen.add(kept.value.id);
    lossy ||= kept.lossy;
  }
  const rootCandidates = bounded(value.roots, limits.maxNodes);
  const roots: string[] = [];
  lossy ||= rootCandidates.lossy;
  for (const root of rootCandidates.items) {
    if (seen.has(root) && !roots.includes(root)) roots.push(root);
    else lossy = true;
  }
  const edgeCandidates = bounded(value.edges, limits.maxEdges);
  const edges = edgeCandidates.items.filter((edge) => seen.has(edge.source) && seen.has(edge.target));
  lossy ||= edgeCandidates.lossy || edges.length !== edgeCandidates.items.length;
  if (value.completeness === "complete" && nodes.some(node => node.shortfalls?.length)) lossy = true;
  return {
    value: {
      ...value,
      completeness: value.completeness === "complete" && !lossy ? "complete" : "truncated",
      roots,
      nodes,
      edges,
      warnings: warnings.items,
    },
    lossy,
  };
}

interface KeptArtifact {
  value: PlanArtifact | null;
  lossy: boolean;
  projectionDiagnostics: { code: "droppedProjection" | "lossyProjection"; projectionIndex: number }[];
}

function artifact(value: PlanArtifact, limits: PlanEvidenceLimits): KeptArtifact {
  const raw = value.raw;
  if (
    raw.capturedBytes !== utf8ByteLength(raw.text)
    || raw.capturedBytes > raw.originalBytes
    || raw.capturedBytes > limits.maxRawBytes
    || (raw.completeness === "complete" && raw.capturedBytes !== raw.originalBytes)
  ) {
    return { value: null, lossy: true, projectionDiagnostics: [] };
  }
  const projections: PlanProjection[] = [];
  const projectionDiagnostics: KeptArtifact["projectionDiagnostics"] = [];
  value.projections.forEach((candidate, projectionIndex) => {
    const kept = projection(candidate, value.artifactId, limits);
    if (!kept.value) {
      projectionDiagnostics.push({ code: "droppedProjection", projectionIndex });
      return;
    }
    projections.push(kept.value);
    if (kept.lossy) projectionDiagnostics.push({ code: "lossyProjection", projectionIndex });
  });
  const warnings = bounded(value.warnings, limits.maxWarningsPerScope);
  return {
    value: { ...value, projections, warnings: warnings.items },
    lossy: warnings.lossy,
    projectionDiagnostics,
  };
}

/** Evidence that says nothing readable, with why. */
export function unavailablePlanEvidence(
  diagnostics: PlanEvidenceDiagnostic[],
  origin: PlanEvidence["origin"] = "native",
): PlanEvidence {
  return {
    schemaVersion: 1,
    origin,
    contract: "unavailable",
    producer: { namespace: "unknown", engineVersion: "unknown" },
    limits: null,
    artifacts: [],
    warnings: [],
    normalizationDiagnostics: diagnostics,
  };
}

/** The plan evidence a validated Query header restates, as a Run presents it. */
export function presentPlanEvidence(
  value: WirePlanEvidence,
  origin: PlanEvidence["origin"] = "native",
): PlanEvidence {
  const limits = value.limits;
  const diagnostics: PlanEvidenceDiagnostic[] = [];
  const candidates = bounded(value.artifacts, limits.maxArtifacts);
  for (let index = candidates.items.length; index < value.artifacts.length; index += 1) {
    diagnostics.push({ code: "droppedArtifact", artifactIndex: index });
  }
  const artifacts: PlanArtifact[] = [];
  const seen = new Set<string>();
  candidates.items.forEach((candidate, artifactIndex) => {
    const kept = artifact(candidate, limits);
    if (!kept.value || seen.has(kept.value.artifactId)) {
      diagnostics.push({ code: "droppedArtifact", artifactIndex });
      return;
    }
    seen.add(kept.value.artifactId);
    artifacts.push(kept.value);
    if (kept.lossy) diagnostics.push({ code: "lossyArtifact", artifactIndex });
    for (const projectionDiagnostic of kept.projectionDiagnostics) {
      diagnostics.push({ ...projectionDiagnostic, artifactIndex });
    }
  });
  const warnings = bounded(value.warnings, limits.maxWarningsPerScope);
  if (candidates.lossy || warnings.lossy) diagnostics.push({ code: "lossyStructuredEnvelope" });
  if (artifacts.length === 0) {
    return unavailablePlanEvidence([...diagnostics, { code: "noReadablePlanEvidence" }], origin);
  }
  artifacts.sort((left, right) => left.phase.order - right.phase.order);
  return {
    schemaVersion: 1,
    origin,
    contract: "structured",
    producer: value.producer,
    limits,
    artifacts,
    warnings: warnings.items,
    normalizationDiagnostics: diagnostics,
  };
}
