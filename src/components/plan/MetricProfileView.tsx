import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { useI18n } from "../../i18n";
import type { RunProfilePart } from "../../types";
import { orderPlanNodes } from "./planModel";
import { createMetricProfileModel, operatorProfileMetrics, PROFILE_KEY_METRICS } from "./metricProfileModel";
import { MetricProfileSequenceView, type MetricProfileViewProps } from "./MetricProfileSequenceView";
import { PlanNodeShortfalls } from "./PlanNodeShortfalls";
import { ProfileMetricList } from "./ProfileMetricList";
import { Pager } from "../table/Pager";

const OPERATORS_PER_PAGE = 8;

/**
 * The interim Profile reading (ADR-0182): Operators reads each operator's
 * captured key metrics, Observations the virtual explorer of every captured
 * metric sequence. Which one is the Run page's address, chosen outside.
 */
export function MetricProfileView(props: MetricProfileViewProps & {
  part: RunProfilePart;
  /** Show this operator on its Plan phase's Map, selected there. */
  onShowInPlan?(nodeId: string): void;
}) {
  const { projection, selectedNodeId, onSelectNode, part, onShowInPlan } = props;
  const { t, formats } = useI18n();
  const nodesRef = useRef(new Map<string, HTMLElement>());
  const viewportRef = useRef<HTMLDivElement>(null);
  const pageChangedRef = useRef(false);
  const [offset, setOffset] = useState(0);
  const operators = useMemo(() => orderPlanNodes(projection), [projection]);
  const model = useMemo(() => createMetricProfileModel(projection), [projection]);
  useEffect(() => {
    const index = operators.findIndex(({ node }) => node.id === selectedNodeId);
    if (index >= 0) setOffset(Math.floor(index / OPERATORS_PER_PAGE) * OPERATORS_PER_PAGE);
  }, [operators, selectedNodeId]);
  useLayoutEffect(() => {
    if (pageChangedRef.current) {
      if (viewportRef.current) viewportRef.current.scrollTop = 0;
      pageChangedRef.current = false;
    } else if (part === "operators" && selectedNodeId) nodesRef.current.get(selectedNodeId)?.scrollIntoView?.({ block: "nearest" });
  }, [offset, part, selectedNodeId]);
  if (part === "observations") {
    return <div className="plan-profile-reading">
      <div className="plan-profile-reading__body"><MetricProfileSequenceView {...props} profile={model} /></div>
    </div>;
  }
  const visible = operators.slice(offset, offset + OPERATORS_PER_PAGE);
  return <div className="plan-profile-reading">
    <div className="plan-profile-reading__header">
      <div><strong>{t("plan.profileKeyMetrics")}</strong></div>
    </div>
    <div className="plan-profile-reading__body">
      <div ref={viewportRef} className="plan-profile-operators" role="region" aria-label={t("plan.profileOperatorMetrics")}>
        {visible.map(({ node, order }) => {
          const { keyMetrics, otherMetrics } = operatorProfileMetrics(node);
          return <article ref={element => { if (element) nodesRef.current.set(node.id, element); else nodesRef.current.delete(node.id); }} key={node.id} className={`plan-profile-operator${node.id === selectedNodeId ? " is-selected" : ""}`} aria-label={t("plan.profileOperatorAria", { position: formats.number(order + 1), operator: node.nativeKind })}>
            <header><button type="button" aria-pressed={node.id === selectedNodeId} onClick={() => onSelectNode(node.id)} title={node.id}>
              <small>{formats.number(order + 1)}</small> {node.nativeKind}
            </button><code title={node.nativeLabel}>{node.nativeLabel}</code>
            {onShowInPlan && <button type="button" className="control-button plan-profile-operator__plan"
              onClick={() => onShowInPlan(node.id)}>{t("plan.showInPlan")}</button>}
            </header>
            <PlanNodeShortfalls node={node} />
            {keyMetrics.length === 0 ? <p>{t("plan.profileNoKeyMetrics")}</p> : <div className="plan-profile-key-metrics">
              {PROFILE_KEY_METRICS.map(name => {
                const metrics = keyMetrics.filter(metric => metric.name === name);
                return metrics.length > 0 ? <section key={name}><h4>{name}</h4><ProfileMetricList metrics={metrics} limit={4} /></section> : null;
              })}
            </div>}
            {otherMetrics.length > 0 && <details className="plan-profile-other-metrics">
              <summary>{t("plan.profileOtherMetrics", { count: formats.number(otherMetrics.length) })}</summary>
              <ProfileMetricList metrics={otherMetrics} limit={8} />
            </details>}
            {node.metrics.length === 0 && <p>{t("plan.noMetrics")}</p>}
          </article>;
        })}
      </div>
      <Pager offset={offset} limit={OPERATORS_PER_PAGE} total={operators.length} itemCount={visible.length}
        subject={t("plan.operators")} compact onPageChange={nextOffset => { pageChangedRef.current = true; setOffset(nextOffset); }} />
    </div>
  </div>;
}
