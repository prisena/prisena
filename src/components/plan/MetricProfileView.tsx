import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { useI18n } from "../../i18n";
import type { RunProfilePart } from "../../types";
import { runMetricsIndex } from "../../workbench/runMetrics";
import { createMetricProfileModel, operatorProfileObservations, PROFILE_KEY_METRICS } from "./metricProfileModel";
import { MetricProfileSequenceView, type MetricProfileViewProps } from "./MetricProfileSequenceView";
import { ProfileMetricList } from "./ProfileMetricList";
import { Pager } from "../table/Pager";

const OPERATORS_PER_PAGE = 8;

/**
 * The interim Profile reading (ADR-0182; the full #655 Profile replaces it):
 * Operators reads every Operator Instance of the Run's executed graph, in
 * its pre-order, with its key metrics and every other observation a window
 * at a time; Observations the virtual explorer of every metric sequence.
 * Which one is the Run page's address, chosen outside. Every observation the
 * Run Evidence segment delivered is reachable, whatever a projection drew.
 */
export function MetricProfileView(props: MetricProfileViewProps & {
  part: RunProfilePart;
  /** Show this instance on the Executed phase's Map, selected there; `null` without a Map. */
  onShowInPlan?: ((instance: number) => void) | null;
  /** Whether the Executed phase's Map draws this instance. */
  drawnInstance?(instance: number): boolean;
}) {
  const { metrics, comparable, selectedInstance, onSelectInstance, part, onShowInPlan = null, drawnInstance } = props;
  const { t, formats } = useI18n();
  const operatorsRef = useRef(new Map<number, HTMLElement>());
  const viewportRef = useRef<HTMLDivElement>(null);
  const pageChangedRef = useRef(false);
  const [offset, setOffset] = useState(0);
  const index = runMetricsIndex(metrics);
  const model = useMemo(() => createMetricProfileModel(metrics, comparable), [metrics, comparable]);
  useEffect(() => {
    if (selectedInstance !== null && selectedInstance < metrics.operators.length) {
      setOffset(Math.floor(selectedInstance / OPERATORS_PER_PAGE) * OPERATORS_PER_PAGE);
    }
  }, [metrics, selectedInstance]);
  useLayoutEffect(() => {
    if (pageChangedRef.current) {
      if (viewportRef.current) viewportRef.current.scrollTop = 0;
      pageChangedRef.current = false;
    } else if (part === "operators" && selectedInstance !== null) {
      operatorsRef.current.get(selectedInstance)?.scrollIntoView?.({ block: "nearest" });
    }
  }, [offset, part, selectedInstance]);
  if (part === "observations") {
    return <div className="plan-profile-reading">
      <div className="plan-profile-reading__body"><MetricProfileSequenceView {...props} profile={model} /></div>
    </div>;
  }
  const visible = metrics.operators.slice(offset, offset + OPERATORS_PER_PAGE);
  return <div className="plan-profile-reading">
    <div className="plan-profile-reading__header">
      <div><strong>{t("plan.profileKeyMetrics")}</strong></div>
    </div>
    <div className="plan-profile-reading__body">
      <div ref={viewportRef} className="plan-profile-operators" role="region" aria-label={t("plan.profileOperatorMetrics")}>
        {visible.map((operator) => {
          const observations = index.observations(operator.instance);
          const { keyMetrics, otherMetrics } = operatorProfileObservations(observations);
          const selected = operator.instance === selectedInstance;
          return <article
            ref={element => { if (element) operatorsRef.current.set(operator.instance, element); else operatorsRef.current.delete(operator.instance); }}
            key={operator.instance}
            className={`plan-profile-operator${selected ? " is-selected" : ""}`}
            aria-label={t("plan.profileOperatorAria", { position: formats.number(operator.instance), operator: operator.nativeKind })}
            data-operator-instance={operator.instance}
          >
            <header><button type="button" aria-pressed={selected} onClick={() => onSelectInstance(operator.instance)}
              title={t("plan.profileOperatorInstance", { instance: formats.number(operator.instance) })}>
              <small>{formats.number(operator.instance)}</small> {operator.nativeKind}
            </button><code title={operator.nativeLabel}>{operator.nativeLabel}</code>
            {onShowInPlan && drawnInstance?.(operator.instance) && <button type="button" className="control-button plan-profile-operator__plan"
              onClick={() => onShowInPlan(operator.instance)}>{t("plan.showInPlan")}</button>}
            </header>
            {operator.implicit && <p className="plan-profile-operator__implicit">{t("plan.profileImplicitOperator")}</p>}
            {keyMetrics.length === 0 ? (observations.length > 0 && <p>{t("plan.profileNoKeyMetrics")}</p>) : <div className="plan-profile-key-metrics">
              {PROFILE_KEY_METRICS.map(name => {
                const named = keyMetrics.filter(observation => observation.name === name);
                return named.length > 0 ? <section key={name}><h4>{name}</h4><ProfileMetricList observations={named} limit={4} /></section> : null;
              })}
            </div>}
            {otherMetrics.length > 0 && <details className="plan-profile-other-metrics">
              <summary>{t("plan.profileOtherMetrics", { count: formats.number(otherMetrics.length) })}</summary>
              <ProfileMetricList observations={otherMetrics} limit={8} />
            </details>}
            {observations.length === 0 && <p>{t(operator.metrics === "notExposed" ? "plan.profileMetricsNotExposed" : "plan.noMetrics")}</p>}
          </article>;
        })}
      </div>
      <Pager offset={offset} limit={OPERATORS_PER_PAGE} total={metrics.operators.length} itemCount={visible.length}
        subject={t("plan.operators")} compact onPageChange={nextOffset => { pageChangedRef.current = true; setOffset(nextOffset); }} />
    </div>
  </div>;
}
