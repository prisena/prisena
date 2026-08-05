import { useI18n } from "../../i18n";
import type { PlanCompleteness } from "../../types";
import {
  formatPlanMetricDisplayValue,
  formatPlanMetricExactValue,
  type PlanMapMetricPreview,
} from "./planMapModel";

export function PlanMapMetricObservation({
  preview,
  description,
}: {
  preview: PlanMapMetricPreview;
  description: string;
}) {
  const { formats, t } = useI18n();
  if (preview.kind === "none") {
    return (
      <span className="plan-map-node__metric" aria-hidden="true">
        <small className="plan-map-node__metric-empty">{t("plan.noNodeMetrics")}</small>
      </span>
    );
  }

  const { metric } = preview;
  const partitionEvidence = metric.partition === undefined
    ? null
    : t("plan.partition", { partition: metric.partition });
  const scopeEvidence = partitionEvidence
    ? `${metric.scope} · ${partitionEvidence}`
    : metric.scope;
  const additionalObservationCount = preview.observationCount - 1 - (preview.outputRows ? 1 : 0);
  const labels = metric.labels.map((label) => `${label.name}=${label.value}`).join(" · ");
  const outputRowsMetric = preview.outputRows?.metric ?? null;
  const displayMetric = formatPlanMetricDisplayValue(metric);

  return (
    <span
      className="plan-map-node__metric"
      aria-hidden="true"
      title={description}
      data-plan-metric-preview="captured-observation"
      data-plan-metric-value={metric.value}
      data-plan-metric-unit={metric.unit}
      data-plan-metric-mode={metric.mode}
      data-plan-metric-scope={metric.scope}
      data-plan-metric-aggregation={metric.aggregation}
      data-plan-metric-partition={metric.partition}
      data-plan-metric-labels={labels || undefined}
      data-plan-metric-observation-index={preview.observationIndex}
      data-plan-metric-observation-count={preview.observationCount}
      data-plan-output-rows-value={outputRowsMetric?.value}
      data-plan-output-rows-unit={outputRowsMetric?.unit}
      data-plan-output-rows-observation-index={preview.outputRows?.observationIndex}
    >
      <strong className="plan-map-node__metric-value">
        <code title={`${metric.value} ${metric.unit}`}>{displayMetric.value}</code>
        <small>{displayMetric.unit}</small>
      </strong>
      <span className="plan-map-node__metric-context">
        <small>{metric.name}</small>
        <code>{scopeEvidence}</code>
        {outputRowsMetric && (
          <strong className="plan-map-node__output-rows" title={`${outputRowsMetric.name}: ${outputRowsMetric.value} ${outputRowsMetric.unit}`}>
            <small>{outputRowsMetric.name}</small>
            <code>{formatPlanMetricExactValue(outputRowsMetric.value)}</code>
            <small>{outputRowsMetric.unit}</small>
          </strong>
        )}
        {additionalObservationCount > 0 && (
          <em>{t("plan.mapMetricAdditionalShort", {
            count: formats.number(additionalObservationCount),
          })}</em>
        )}
      </span>
    </span>
  );
}

export function describePlanMapMetricPreview(
  preview: PlanMapMetricPreview,
  t: ReturnType<typeof useI18n>["t"],
  formats: ReturnType<typeof useI18n>["formats"],
) {
  if (preview.kind === "none") return t("plan.noNodeMetrics");
  const primary = describePlanMapMetricObservation(
    preview.metric,
    preview.observationIndex,
    preview.observationCount,
    t,
    formats,
  );
  if (!preview.outputRows) return primary;
  return `${primary} ${describePlanMapMetricObservation(
    preview.outputRows.metric,
    preview.outputRows.observationIndex,
    preview.observationCount,
    t,
    formats,
  )}`;
}

function describePlanMapMetricObservation(
  metric: Extract<PlanMapMetricPreview, { kind: "capturedObservation" }>["metric"],
  observationIndex: number,
  observationCount: number,
  t: ReturnType<typeof useI18n>["t"],
  formats: ReturnType<typeof useI18n>["formats"],
) {
  const partitionEvidence = metric.partition === undefined
    ? null
    : t("plan.partition", { partition: metric.partition });
  const scopeEvidence = partitionEvidence
    ? `${metric.scope} · ${partitionEvidence}`
    : metric.scope;
  const labels = metric.labels.map((label) => `${label.name}=${label.value}`).join(" · ");
  return t("plan.mapMetricPreviewTitle", {
    current: formats.number(observationIndex + 1),
    total: formats.number(observationCount),
    metric: metric.name,
    value: metric.value,
    unit: metric.unit,
    mode: metric.mode,
    scope: scopeEvidence,
    aggregation: metric.aggregation,
    labels: labels || t("plan.profileNoLabels"),
  });
}

export function summarizePlanMapMetricPreview(
  preview: PlanMapMetricPreview,
  t: ReturnType<typeof useI18n>["t"],
  formats: ReturnType<typeof useI18n>["formats"],
) {
  if (preview.kind === "none") return t("plan.noNodeMetrics");
  const primary = summarizePlanMapMetricObservation(
    preview.metric,
    preview.observationIndex,
    preview.observationCount,
    t,
    formats,
  );
  if (!preview.outputRows) return primary;
  return `${primary} ${summarizePlanMapMetricObservation(
    preview.outputRows.metric,
    preview.outputRows.observationIndex,
    preview.observationCount,
    t,
    formats,
  )}`;
}

function summarizePlanMapMetricObservation(
  metric: Extract<PlanMapMetricPreview, { kind: "capturedObservation" }>["metric"],
  observationIndex: number,
  observationCount: number,
  t: ReturnType<typeof useI18n>["t"],
  formats: ReturnType<typeof useI18n>["formats"],
) {
  const partitionEvidence = metric.partition === undefined
    ? null
    : t("plan.partition", { partition: metric.partition });
  const scopeEvidence = partitionEvidence
    ? `${metric.scope} · ${partitionEvidence}`
    : metric.scope;
  return t("plan.mapMetricPreviewAria", {
    current: formats.number(observationIndex + 1),
    total: formats.number(observationCount),
    metric: metric.name,
    value: metric.value,
    unit: metric.unit,
    scope: scopeEvidence,
  });
}

export function describeCollapsedPlanMapBranch(
  descendantCount: number,
  hiddenCapturedMatchCount: number,
  completeness: PlanCompleteness,
  t: ReturnType<typeof useI18n>["t"],
  formats: ReturnType<typeof useI18n>["formats"],
) {
  const branchDescription = t(
    completeness === "truncated"
      ? "plan.mapCollapsedBranchTruncated"
      : "plan.mapCollapsedBranchComplete",
    { count: formats.number(descendantCount) },
  );
  if (hiddenCapturedMatchCount === 0) return branchDescription;
  return `${branchDescription} ${t("plan.mapHiddenMatchesInsideBranch", {
    count: formats.number(hiddenCapturedMatchCount),
  })}`;
}

export function describeHiddenPlanMapMatches(
  hiddenCapturedMatchCount: number,
  completeness: PlanCompleteness,
  t: ReturnType<typeof useI18n>["t"],
  formats: ReturnType<typeof useI18n>["formats"],
) {
  return t(
    completeness === "truncated"
      ? "plan.mapHiddenMatchesInTruncatedBranch"
      : "plan.mapHiddenMatchesInCompleteBranch",
    { count: formats.number(hiddenCapturedMatchCount) },
  );
}
