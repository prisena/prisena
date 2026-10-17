import { useI18n } from "../../i18n";
import type { PlanCompleteness, RunEvidenceSummary } from "../../types";
import { metricExactText } from "../../workbench/runMetrics";
import {
  formatPlanMetricDisplayValue,
  formatPlanMetricExactValue,
  type PlanMapMetricPreview,
} from "./planMapModel";

type Translate = ReturnType<typeof useI18n>["t"];
type Formats = ReturnType<typeof useI18n>["formats"];

/**
 * A Map card's metric reading (ADR-0182 decision 4): one engine Metric
 * Summary of its Operator Instance, by the rule it names, beside its first
 * `output_rows`, or that the instance reported none. A phase that reads no
 * metrics draws nothing here. A Time of zero reads as not recorded and keeps
 * its exact 0 in the card's title.
 */
export function PlanMapMetricObservation({
  preview,
  description,
}: {
  preview: PlanMapMetricPreview;
  description: string;
}) {
  const { formats, t } = useI18n();
  if (preview.kind === "absent") return null;
  if (preview.kind === "none") {
    return (
      <span className="plan-map-node__metric" aria-hidden="true">
        <small className="plan-map-node__metric-empty">{t("plan.noNodeMetrics")}</small>
      </span>
    );
  }

  const { summary } = preview;
  const additional = preview.summaryCount - 1 - (preview.outputRows ? 1 : 0);
  const outputRows = preview.outputRows?.summary ?? null;
  const display = formatPlanMetricDisplayValue(summary.value);
  const exact = metricExactText(summary.value) ?? summary.nativeDisplay;
  const outputRowsExact = outputRows ? metricExactText(outputRows.value) ?? outputRows.nativeDisplay : undefined;

  return (
    <span
      className="plan-map-node__metric"
      aria-hidden="true"
      title={description}
      data-plan-metric-preview="summary"
      data-plan-metric-value={exact}
      data-plan-metric-variant={summary.value.variant}
      data-plan-metric-rule={summary.rule}
      data-plan-metric-summary-index={preview.summaryIndex}
      data-plan-metric-summary-count={preview.summaryCount}
      data-plan-metric-observation-count={preview.observationCount}
      data-plan-output-rows-value={outputRowsExact}
    >
      <strong className="plan-map-node__metric-value">
        {display === null
          ? <em className="plan-metric-not-recorded" title={exact}>{t("plan.metricNotRecorded")}</em>
          : <><code title={exact}>{display.value}</code><small>{display.unit}</small></>}
      </strong>
      <span className="plan-map-node__metric-context">
        <small>{summary.name}</small>
        <code>{t(RULE_LABELS[summary.rule])}</code>
        {outputRows && outputRowsExact !== undefined && (
          <strong className="plan-map-node__output-rows" title={`${outputRows.name}: ${outputRowsExact}`}>
            <small>{outputRows.name}</small>
            <code>{formatPlanMetricExactValue(outputRowsExact)}</code>
          </strong>
        )}
        {additional > 0 && (
          <em>{t("plan.mapMetricAdditionalShort", {
            count: formats.number(additional),
          })}</em>
        )}
      </span>
    </span>
  );
}

/** The engine rule a summary names (ADR-0181 decision 8), as Profile also states it. */
export const RULE_LABELS = {
  sum: "plan.metricRuleSum",
  earliest: "plan.metricRuleEarliest",
  latest: "plan.metricRuleLatest",
  pruningSum: "plan.metricRulePruningSum",
  ratio: "plan.metricRuleRatio",
} as const satisfies Record<RunEvidenceSummary["rule"], Parameters<Translate>[0]>;

export function describePlanMapMetricPreview(
  preview: PlanMapMetricPreview,
  t: Translate,
  formats: Formats,
) {
  if (preview.kind === "absent") return "";
  if (preview.kind === "none") return t("plan.noNodeMetrics");
  const primary = describeSummary(preview.summary, preview.summaryIndex, preview, t, formats);
  if (!preview.outputRows) return primary;
  return `${primary} ${describeSummary(preview.outputRows.summary, preview.outputRows.summaryIndex, preview, t, formats)}`;
}

function describeSummary(
  summary: RunEvidenceSummary,
  index: number,
  preview: Extract<PlanMapMetricPreview, { kind: "summary" }>,
  t: Translate,
  formats: Formats,
) {
  const exact = metricExactText(summary.value);
  return t("plan.mapMetricPreviewTitle", {
    current: formats.number(index + 1),
    total: formats.number(preview.summaryCount),
    metric: summary.name,
    value: exact ?? summary.nativeDisplay,
    display: summary.nativeDisplay,
    rule: t(RULE_LABELS[summary.rule]),
    sources: formats.number(summary.sources.length),
    observations: formats.number(preview.observationCount),
  });
}

export function summarizePlanMapMetricPreview(
  preview: PlanMapMetricPreview,
  t: Translate,
  formats: Formats,
) {
  if (preview.kind === "absent") return "";
  if (preview.kind === "none") return t("plan.noNodeMetrics");
  const summarize = (summary: RunEvidenceSummary) => t("plan.mapMetricPreviewAria", {
    metric: summary.name,
    display: summary.nativeDisplay,
    rule: t(RULE_LABELS[summary.rule]),
  });
  return preview.outputRows
    ? `${summarize(preview.summary)} ${summarize(preview.outputRows.summary)}`
    : summarize(preview.summary);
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
