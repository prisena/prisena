import { useState } from "react";
import { useI18n, type MessageKey } from "../../i18n";
import type { PlanArtifact, PlanProjection, PlanProjectionNode } from "../../types";
import { Pager } from "../table/Pager";
import { orderPlanNodes } from "./planModel";
import { groupPlanWarnings, shortfallHeadlines, type PlanWarningScope } from "./planShortfalls";

const scopes = { run: "plan.warningRunScope", artifact: "plan.warningArtifactScope", projection: "plan.warningProjectionScope" } as const satisfies Record<PlanWarningScope, MessageKey>;
const OPERATOR_LINKS_PER_PAGE = 8;

export function PlanCaptureWarnings({ runWarnings, artifact, projection, onSelectNode }: {
  runWarnings: readonly string[]; artifact: PlanArtifact; projection: PlanProjection | null;
  onSelectNode(nodeId: string): void;
}) {
  const { t, formats } = useI18n();
  const groups = groupPlanWarnings(runWarnings, artifact, projection);
  if (groups.length === 0) return null;
  const positions = new Map((projection ? orderPlanNodes(projection) : []).map(({ node, order }) => [node.id, order + 1]));
  const count = groups.reduce((total, group) => total + group.occurrences, 0);
  return <div className="plan-pane__warnings" role="region"
    aria-label={t("plan.captureWarnings", { count: formats.number(count) })} tabIndex={0}>
    <strong>{t("plan.captureWarnings", { count: formats.number(count) })}</strong>
    <ul>
      {groups.map(group => <li key={group.warning}>
        <details>
          <summary>
            <span>{group.kinds.length > 0 ? group.kinds.map(kind => t(shortfallHeadlines[kind])).join(" · ") : group.warning}</span>
            <small>{t(group.occurrences === 1 ? "plan.warningOccurrence" : "plan.warningOccurrences", { count: formats.number(group.occurrences), scopes: group.scopes.map(scope => t(scopes[scope])).join(", ") })}</small>
            {group.nodes.length > 0 && <small>{t("plan.warningOperatorCount", { count: formats.number(group.nodes.length) })}</small>}
          </summary>
          <p className="plan-warning-original">{group.warning}</p>
        </details>
        {group.nodes.length > 0 && <WarningOperatorLinks key={artifact.artifactId} nodes={group.nodes} positions={positions} onSelectNode={onSelectNode} />}
      </li>)}
    </ul>
  </div>;
}

function WarningOperatorLinks({ nodes, positions, onSelectNode }: {
  nodes: readonly PlanProjectionNode[]; positions: ReadonlyMap<string, number>;
  onSelectNode(nodeId: string): void;
}) {
  const { t, formats } = useI18n();
  const [requestedOffset, setOffset] = useState(0);
  const offset = Math.min(requestedOffset, Math.floor((nodes.length - 1) / OPERATOR_LINKS_PER_PAGE) * OPERATOR_LINKS_PER_PAGE);
  const visible = nodes.slice(offset, offset + OPERATOR_LINKS_PER_PAGE);
  return <div className="plan-warning-operator-list">
    <div className="plan-warning-operators">
      {visible.map(node => <button type="button" key={node.id} title={`${node.id}\n${node.nativeLabel}`} onClick={() => onSelectNode(node.id)}>
        <code>{formats.number(positions.get(node.id)!)}</code> {node.nativeKind}
      </button>)}
    </div>
    {nodes.length > OPERATOR_LINKS_PER_PAGE && <Pager offset={offset} limit={OPERATOR_LINKS_PER_PAGE} total={nodes.length} itemCount={visible.length}
      subject={t("plan.warningOperators")} compact onPageChange={setOffset} />}
  </div>;
}
