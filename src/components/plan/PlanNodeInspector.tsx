import { PlanNodeShortfalls } from "./PlanNodeShortfalls";
import { useI18n } from "../../i18n";
import type { PlanArtifact, PlanProjectionNode } from "../../types";
import { nodeObservations, nodeSummaries, type RunMetricsIndex } from "../../workbench/runMetrics";
import { dataFusionPresentationTone } from "./planModel";
import { RecordedNote, SummaryValueText } from "../run/profile/ProfileParts";
import { OperatorGlyph } from "../primitives/Glyphs";

/**
 * The quick look beside the Plan Map (ADR-0182 decision 4, #655 Q3): the
 * selected operator's kind, label and attributes with its output schema,
 * then only its `summary`-type Metric Summaries — the Worker's merges by the
 * engine's own rule, each naming it — and the ways to the rest: all its
 * observations in Profile and its line in Raw. A Plan Phase Pair draws the
 * same quick look on each side. Metrics are read only on the Executed
 * phase, through the Run's metrics index; no figure is merged here.
 */
export function PlanNodeInspector({
  artifact,
  node,
  metrics = null,
  tabIndex,
  onShowInProfile = null,
  onShowInRaw = null,
}: {
  artifact: PlanArtifact;
  node: PlanProjectionNode | null;
  /** The Run's metrics this phase reads; `null` for a phase that reads none. */
  metrics?: RunMetricsIndex | null;
  tabIndex?: number;
  /** Profile holds this operator's observations; `null` where it holds none of this phase. */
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
  const observations = nodeObservations(metrics, node);
  const summaries = nodeSummaries(metrics, node).filter((summary) => summary.metricType === "summary");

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
          <h3 title={node.nativeKind}>{node.nativeKind}</h3>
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
                <dt title={attribute.name}>{attribute.name}</dt>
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
        {summaries.length > 0 ? (
          <ul className="plan-node-inspector__metrics">
            {summaries.map((summary) => (
              <li key={`${summary.name}\u0000${summary.value.variant}`}>
                <code>{summary.name}</code>
                <span><SummaryValueText summary={summary} /><RecordedNote summary={summary} /></span>
              </li>
            ))}
          </ul>
        ) : (
          <p className="plan-node-inspector__empty">
            {t(metrics === null ? "plan.quickLookNoPhaseMetrics"
              : observations.length > 0 ? "plan.profileNoKeyMetrics" : "plan.noMetrics")}
          </p>
        )}
        {(onShowInProfile !== null || onShowInRaw !== null) && (
          <div className="plan-node-inspector__ways control-row">
            {onShowInProfile !== null && observations.length > 0 && (
              <button type="button" className="control-button" onClick={onShowInProfile}>
                {t("plan.showAllInProfile", { count: formats.number(observations.length) })}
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
