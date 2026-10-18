import type { MessageKey } from "../../i18n";
import type { PlanArtifact, PlanNodeShortfall, PlanNodeShortfallKind, PlanProjection, PlanProjectionNode } from "../../types";

/** A projection cuts only its own graph; a Run's metrics are never cut (ADR-0180 decision 14). */
export const shortfallMessages = {
  nodes: "plan.shortfallNodes", edges: "plan.shortfallEdges",
  attributes: "plan.shortfallAttributes", nodeKindBytes: "plan.shortfallNodeKindBytes",
  nodeLabelBytes: "plan.shortfallNodeLabelBytes", attributeNameBytes: "plan.shortfallAttributeNameBytes",
  attributeValueBytes: "plan.shortfallAttributeValueBytes", embeddedSubqueries: "plan.shortfallEmbeddedSubqueries",
} as const satisfies Record<PlanNodeShortfallKind, MessageKey>;

export const shortfallHeadlines = {
  nodes: "plan.shortfallNodesTitle", edges: "plan.shortfallEdgesTitle",
  attributes: "plan.shortfallAttributesTitle", nodeKindBytes: "plan.shortfallNodeKindBytesTitle",
  nodeLabelBytes: "plan.shortfallNodeLabelBytesTitle", attributeNameBytes: "plan.shortfallAttributeNameBytesTitle",
  attributeValueBytes: "plan.shortfallAttributeValueBytesTitle", embeddedSubqueries: "plan.shortfallEmbeddedSubqueriesTitle",
} as const satisfies Record<PlanNodeShortfallKind, MessageKey>;

export type PlanWarningScope = "run" | "artifact" | "projection";
export interface PlanWarningGroup {
  warning: string;
  occurrences: number;
  scopes: PlanWarningScope[];
  nodes: PlanProjectionNode[];
  kinds: PlanNodeShortfallKind[];
}

/** Group exact retained text, without parsing engine evidence or inferring node identity. */
export function groupPlanWarnings(runWarnings: readonly string[], artifact: PlanArtifact, projection: PlanProjection | null) {
  const groups = new Map<string, PlanWarningGroup>();
  for (const [scope, warnings] of [
    ["run", runWarnings], ["artifact", artifact.warnings], ["projection", projection?.warnings ?? []],
  ] as const) {
    for (const warning of warnings) {
      const group = groups.get(warning) ?? { warning, occurrences: 0, scopes: [], nodes: [], kinds: [] };
      group.occurrences += 1;
      if (!group.scopes.includes(scope)) group.scopes.push(scope);
      groups.set(warning, group);
    }
  }
  projection?.nodes.forEach(node => node.shortfalls?.forEach(fact => {
    for (const index of fact.warningIndices) {
      const group = groups.get(projection.warnings[index]);
      if (!group) continue;
      if (!group.nodes.includes(node)) group.nodes.push(node);
      if (!group.kinds.includes(fact.kind)) group.kinds.push(fact.kind);
    }
  }));
  return [...groups.values()];
}

export function describePlanShortfall(
  fact: PlanNodeShortfall,
  t: (key: MessageKey, params?: Record<string, string | number>) => string,
  number: (value: number) => string,
): string {
  const count = fact.atLeast ? t("plan.shortfallAtLeast", { count: number(fact.omitted) }) : number(fact.omitted);
  return t(shortfallMessages[fact.kind], { count, limit: number(fact.limit) });
}
