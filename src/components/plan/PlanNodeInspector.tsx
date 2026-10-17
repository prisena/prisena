import { PlanNodeShortfalls } from "./PlanNodeShortfalls";
import { useI18n } from "../../i18n";
import type { PlanArtifact, PlanProjectionNode } from "../../types";
import { dataFusionPresentationTone } from "./planModel";
import { operatorProfileMetrics, PROFILE_KEY_METRICS } from "./metricProfileModel";
import { ProfileMetricList } from "./ProfileMetricList";
import { OperatorGlyph } from "../primitives/Glyphs";

/**
 * The quick look beside the Plan Map (ADR-0182 decision 4): the selected
 * operator's kind, label and attributes with its output schema, then its key
 * metrics and the ways to the rest — its observations in Profile and its line
 * in Raw. A Plan Phase Pair draws the same quick look on each side.
 *
 * Interim: until the Run Evidence segment is delivered (ADR-0181), the key
 * metrics are the bounded capture's own observations of the summary metrics
 * DataFusion names first, each with its partition, exactly as captured; no
 * figure is merged here. Profile reads every captured one.
 */
export function PlanNodeInspector({
  artifact,
  node,
  tabIndex,
  onShowInProfile = null,
  onShowInRaw = null,
}: {
  artifact: PlanArtifact;
  node: PlanProjectionNode | null;
  tabIndex?: number;
  /** Profile holds this operator's captured metrics; `null` where it holds none of this phase. */
  onShowInProfile?: (() => void) | null;
  /** Show this operator's line in the phase's Raw text. */
  onShowInRaw?: (() => void) | null;
}) {
  const { formats, t } = useI18n();
  if (!node) {
    return (
      <aside
        className="plan-node-inspector plan-node-inspector--empty"
        aria-label={t("plan.nodeInspectorAria", { phase: artifact.phase.nativeName })}
        tabIndex={tabIndex}
      >
        <p>{t("plan.selectNode")}</p>
      </aside>
    );
  }
  const { keyMetrics } = operatorProfileMetrics(node);

  return (
    <aside
      className="plan-node-inspector"
      aria-label={t("plan.nodeInspectorAria", { phase: artifact.phase.nativeName })}
      tabIndex={tabIndex}
    >
      <header>
        <span className={`plan-node-symbol plan-node-tone--${dataFusionPresentationTone(node.nativeKind)}`}>
          <OperatorGlyph />
        </span>
        <div>
          <span>{t("plan.nativeOperator")}</span>
          <h3>{node.nativeKind}</h3>
        </div>
      </header>
      <p className="plan-node-inspector__label">{node.nativeLabel}</p>

      <PlanNodeShortfalls node={node} />

      <section>
        <h4>{t("plan.attributes")}</h4>
        {node.attributes.length > 0 ? (
          <dl className="plan-node-attributes">
            {node.attributes.map((attribute, index) => (
              <div
                className={attribute.name === "outputSchema" ? "is-output-schema" : undefined}
                key={`${attribute.name}-${index}`}
              >
                <dt>{attribute.name}</dt>
                {attribute.name === "outputSchema" ? (
                  <dd title={attribute.value}>
                    <pre>{attribute.value}</pre>
                  </dd>
                ) : (
                  <dd title={attribute.value}>{attribute.value}</dd>
                )}
              </div>
            ))}
          </dl>
        ) : (
          <p className="plan-node-inspector__empty">{t("plan.noAttributes")}</p>
        )}
      </section>

      <section>
        <h4>{t("plan.quickLookKeyMetrics")}</h4>
        {keyMetrics.length > 0 ? (
          <div className="plan-node-inspector__metrics">
            {PROFILE_KEY_METRICS.map((name) => {
              const metrics = keyMetrics.filter((metric) => metric.name === name);
              return metrics.length > 0
                ? <ProfileMetricList key={name} metrics={metrics} limit={4} />
                : null;
            })}
          </div>
        ) : (
          <p className="plan-node-inspector__empty">
            {t(node.metrics.length > 0 ? "plan.profileNoKeyMetrics" : "plan.noMetrics")}
          </p>
        )}
        {(onShowInProfile !== null || onShowInRaw !== null) && (
          <div className="plan-node-inspector__ways control-row">
            {onShowInProfile !== null && node.metrics.length > 0 && (
              <button type="button" className="control-button" onClick={onShowInProfile}>
                {t("plan.showAllInProfile", { count: formats.number(node.metrics.length) })}
              </button>
            )}
            {onShowInRaw !== null && (
              <button type="button" className="control-button" onClick={onShowInRaw}>
                {t("plan.showInRaw")}
              </button>
            )}
          </div>
        )}
      </section>

      <footer>
        <span>{t("plan.nodeReference")}</span>
        <code title={node.id}>{node.id}</code>
        <span>{t("plan.artifactReference")}</span>
        <code title={artifact.artifactId}>{artifact.artifactId}</code>
      </footer>
    </aside>
  );
}
