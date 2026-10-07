import { useI18n } from "../../i18n";
import type { PlanProjectionNode } from "../../types";
import { describePlanShortfall } from "./planShortfalls";

export function PlanNodeShortfalls({ node, compact = false }: { node: PlanProjectionNode; compact?: boolean }) {
  const { t, formats } = useI18n();
  const descriptions = node.shortfalls?.map(fact => describePlanShortfall(fact, t, formats.number)) ?? [];
  if (descriptions.length === 0) return null;
  if (compact) return <small className="plan-node-shortfalls" title={[node.nativeLabel, ...descriptions].join("\n")}>{descriptions.join(" · ")}</small>;
  return <ul className="plan-node-shortfalls" aria-label={t("plan.nodeShortfalls")}>
    {descriptions.map((description, index) => <li key={index}>{description}</li>)}
  </ul>;
}
