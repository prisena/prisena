import { useI18n, type MessageKey } from "../../i18n";
import type { PlanArtifact, PlanProjection } from "../../types";
import { orderPlanNodes } from "./planModel";
import { groupPlanWarnings, shortfallHeadlines, type PlanWarningScope } from "./planShortfalls";

const scopes = { run: "plan.warningRunScope", artifact: "plan.warningArtifactScope", projection: "plan.warningProjectionScope" } as const satisfies Record<PlanWarningScope, MessageKey>;

export function PlanCaptureWarnings({ runWarnings, artifact, projection, onSelectNode }: {
  runWarnings: readonly string[]; artifact: PlanArtifact; projection: PlanProjection | null;
  onSelectNode(nodeId: string): void;
}) {
  const { t, formats } = useI18n();
  const groups = groupPlanWarnings(runWarnings, artifact, projection);
  if (groups.length === 0) return null;
  const positions = new Map((projection ? orderPlanNodes(projection) : []).map(({ node, order }) => [node.id, order + 1]));
  const count = groups.reduce((total, group) => total + group.occurrences, 0);
  return <div className="plan-pane__warnings">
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
        {group.nodes.length > 0 && <div className="plan-warning-operators">
          {group.nodes.map(node => <button type="button" key={node.id} title={`${node.id}\n${node.nativeLabel}`} onClick={() => onSelectNode(node.id)}>
            <code>{formats.number(positions.get(node.id)!)}</code> {node.nativeKind}
          </button>)}
        </div>}
      </li>)}
    </ul>
  </div>;
}
