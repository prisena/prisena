import { useI18n } from "../../i18n";
import type { PlanArtifact, PlanProjectionNode } from "../../types";
import { dataFusionPresentationTone } from "./planModel";

export function PlanNodeInspector({
  artifact,
  node,
  tabIndex,
}: {
  artifact: PlanArtifact;
  node: PlanProjectionNode | null;
  tabIndex?: number;
}) {
  const { t } = useI18n();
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
        <h4>{t("plan.nativeMetrics")}</h4>
        {node.metrics.length > 0 ? (
          <ul className="plan-node-metrics">
            {node.metrics.map((metric, index) => (
              <li key={`${metric.name}-${metric.partition ?? "all"}-${index}`}>
                <div className="plan-node-metric__header">
                  <strong>{metric.name}</strong>
                  <span>
                    <small>{t("plan.metricExactValue")}</small>
                    <code>{metric.value}</code>
                  </span>
                </div>
                <dl className="plan-node-metric__fields">
                  <div>
                    <dt>{t("plan.metricUnit")}</dt>
                    <dd><code>{metric.unit}</code></dd>
                  </div>
                  <div>
                    <dt>{t("plan.metricScope")}</dt>
                    <dd><code>{metric.scope}</code></dd>
                  </div>
                  <div>
                    <dt>{t("plan.metricMode")}</dt>
                    <dd><code>{metric.mode}</code></dd>
                  </div>
                  <div>
                    <dt>{t("plan.metricAggregation")}</dt>
                    <dd><code>{metric.aggregation}</code></dd>
                  </div>
                  {metric.partition !== undefined && (
                    <div>
                      <dt>{t("plan.metricPartition")}</dt>
                      <dd><code>{metric.partition}</code></dd>
                    </div>
                  )}
                  {metric.labels.length > 0 && (
                    <div>
                      <dt>{t("plan.metricLabels")}</dt>
                      <dd>
                        <code>{metric.labels.map((label) => `${label.name}=${label.value}`).join(" · ")}</code>
                      </dd>
                    </div>
                  )}
                </dl>
              </li>
            ))}
          </ul>
        ) : (
          <p className="plan-node-inspector__empty">{t("plan.noMetrics")}</p>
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

function OperatorGlyph() {
  return (
    <svg viewBox="0 0 16 16" aria-hidden="true">
      <rect x="2.5" y="2.5" width="11" height="4" rx="1" />
      <rect x="2.5" y="9.5" width="11" height="4" rx="1" />
      <path d="M8 6.5v3" />
    </svg>
  );
}
