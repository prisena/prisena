import { useEffect, useId, useLayoutEffect, useMemo, useRef, useState } from "react";
import { useI18n } from "../../i18n";
import type { RunMetric } from "../../types";
import { orderPlanNodes } from "./planModel";
import { createMetricProfileModel, operatorProfileMetrics, PROFILE_KEY_METRICS } from "./metricProfileModel";
import { MetricProfileSequenceView, type MetricProfileViewProps } from "./MetricProfileSequenceView";
import { PlanNodeShortfalls } from "./PlanNodeShortfalls";
import { Pager } from "../table/Pager";

const OPERATORS_PER_PAGE = 8;

/** Operator reading first; the existing virtual sequence explorer is a disclosure. */
export function MetricProfileView(props: MetricProfileViewProps) {
  const { projection, selectedNodeId, onSelectNode } = props;
  const { t, formats } = useI18n();
  const id = useId();
  const [sequences, setSequences] = useState(false);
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
    } else if (!sequences && selectedNodeId) nodesRef.current.get(selectedNodeId)?.scrollIntoView?.({ block: "nearest" });
  }, [offset, selectedNodeId, sequences]);
  const visible = operators.slice(offset, offset + OPERATORS_PER_PAGE);
  return <div className="plan-profile-reading">
    <div className="plan-profile-reading__header">
      <div><strong>{t("plan.profileKeyMetrics")}</strong></div>
      <button type="button" className="control-button" aria-expanded={sequences} aria-controls={id} onClick={() => setSequences(value => !value)}>
        {sequences ? t("plan.profileShowOperators") : t("plan.profileExploreSequences", { count: formats.number(model.summary.metricKeyCount) })}
      </button>
    </div>
    <div id={id} className="plan-profile-reading__body">
      {sequences ? <MetricProfileSequenceView {...props} profile={model} /> : <>
        <div ref={viewportRef} className="plan-profile-operators" role="region" aria-label={t("plan.profileOperatorMetrics")}>
          {visible.map(({ node, order }) => {
            const { keyMetrics, otherMetrics } = operatorProfileMetrics(node);
            return <article ref={element => { if (element) nodesRef.current.set(node.id, element); else nodesRef.current.delete(node.id); }} key={node.id} className={`plan-profile-operator${node.id === selectedNodeId ? " is-selected" : ""}`} aria-label={t("plan.profileOperatorAria", { position: formats.number(order + 1), operator: node.nativeKind })}>
              <header><button type="button" aria-pressed={node.id === selectedNodeId} onClick={() => onSelectNode(node.id)} title={node.id}>
                <small>{formats.number(order + 1)}</small> {node.nativeKind}
              </button><code title={node.nativeLabel}>{node.nativeLabel}</code></header>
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
      </>}
    </div>
  </div>;
}

function ProfileMetricList({ metrics, limit }: { metrics: readonly RunMetric[]; limit: number }) {
  const { t, formats } = useI18n();
  const [offset, setOffset] = useState(0);
  const visible = metrics.slice(offset, offset + limit);
  // A qualifier every metric of the list shares is stated once, above it,
  // rather than on every row (ADR-0175); rows that differ keep their own.
  const qualifier = (metric: RunMetric) => `${metric.scope} · ${metric.mode} · ${metric.aggregation}`;
  const first = metrics[0];
  const shared = first !== undefined && metrics.every((metric) => qualifier(metric) === qualifier(first))
    ? qualifier(first)
    : null;
  return <div className="plan-profile-metric-list">
    {shared !== null && <small className="plan-profile-metric-list__qualifier"><code>{shared}</code></small>}
    <ul>{visible.map((metric, index) => <li key={offset + index}>
      <div><code>{metric.name}</code><strong><code>{metric.value}</code></strong><code>{metric.unit}</code></div>
      <small>{shared === null && <code>{qualifier(metric)}</code>}
        {metric.partition !== undefined && <span>{t("plan.partition", { partition: formats.number(metric.partition) })}</span>}
        {metric.labels.map((label, labelIndex) => <code key={labelIndex}>{label.name}={label.value}</code>)}
      </small>
    </li>)}</ul>
    {metrics.length > limit && <Pager offset={offset} limit={limit} total={metrics.length} itemCount={visible.length}
      subject={t("plan.nativeMetrics")} compact onPageChange={setOffset} />}
  </div>;
}
