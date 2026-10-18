import { useState } from "react";
import { useI18n } from "../../i18n";
import type { RunEvidenceObservation, RunEvidenceSummary } from "../../types";
import { metricExactText, metricNativeOnly, observationPartition } from "../../workbench/runMetrics";
import { Pager } from "../table/Pager";
import { formatPlanMetricDisplayValue } from "./planMapModel";
import { RULE_LABELS } from "./PlanMapEvidence";

/**
 * One metric value as a Run's pages read it (ADR-0180 decision 13, #655 Q5):
 * its readable form, with the exact value and the engine's own display in its
 * title. A value the engine did not record reads as not recorded and keeps
 * its exact value; a Custom metric shows the engine's native display only.
 */
export function MetricValueText({ value, nativeDisplay }: {
  value: RunEvidenceObservation["value"] | RunEvidenceSummary["value"];
  nativeDisplay: string;
}) {
  const { t } = useI18n();
  if (metricNativeOnly(value)) {
    return <span className="plan-metric-value is-native" title={t("plan.metricNativeOnly")}>
      <code>{nativeDisplay}</code>
    </span>;
  }
  const exact = metricExactText(value);
  const display = formatPlanMetricDisplayValue(value);
  const title = `${exact ?? t("plan.metricNoValue")} · ${nativeDisplay}`;
  if (display === null) {
    return <em className="plan-metric-value plan-metric-not-recorded" title={title}>{t("plan.metricNotRecorded")}</em>;
  }
  return <span className="plan-metric-value" title={title}>
    <strong><code>{display.value}</code></strong> <code>{display.unit}</code>
  </span>;
}

/**
 * An Operator Instance's Metric Summaries, a window at a time: each the
 * engine's name, its value by the rule it names, and for a time how many of
 * its sources recorded one. Nothing is merged or renamed here.
 */
export function MetricSummaryList({ summaries, limit }: { summaries: readonly RunEvidenceSummary[]; limit: number }) {
  const { t, formats } = useI18n();
  const [offset, setOffset] = useState(0);
  const visible = summaries.slice(offset, offset + limit);
  return <div className="plan-profile-metric-list">
    <ul>{visible.map((summary) => <li key={`${summary.name}\u0000${summary.value.variant}`}>
      <div><code>{summary.name}</code><MetricValueText value={summary.value} nativeDisplay={summary.nativeDisplay} /></div>
      <small>
        <code>{t(RULE_LABELS[summary.rule])}</code>
        <span>{summary.recorded === undefined
          ? summary.sources.length === 1 ? t("plan.metricSourcesOne")
            : t("plan.metricSources", { count: formats.number(summary.sources.length) })
          : t("plan.metricRecordedSources", {
              recorded: formats.number(summary.recorded),
              count: formats.number(summary.sources.length),
            })}</span>
      </small>
    </li>)}</ul>
    {summaries.length > limit && <Pager offset={offset} limit={limit} total={summaries.length} itemCount={visible.length}
      subject={t("plan.metricSummaries")} compact onPageChange={setOffset} />}
  </div>;
}

/**
 * Metric Observations as one short list, a window at a time: each the
 * engine's own name and value, with its partition (or all of its operator's
 * partitions) and ordered labels. Repeats of a name, partition and labels
 * each keep their row. Nothing is combined or renamed.
 */
export function ProfileMetricList({ observations, limit }: { observations: readonly RunEvidenceObservation[]; limit: number }) {
  const { t, formats } = useI18n();
  const [offset, setOffset] = useState(0);
  const visible = observations.slice(offset, offset + limit);
  return <div className="plan-profile-metric-list">
    <ul>{visible.map((observation) => {
      const partition = observationPartition(observation);
      return <li key={`${observation.instance}:${observation.position}`}>
        <div><code>{observation.name}</code><MetricValueText value={observation.value} nativeDisplay={observation.nativeDisplay} /></div>
        <small>
          <span>{partition === null ? t("plan.metricAllPartitions") : t("plan.partition", { partition: formats.number(partition) })}</span>
          {observation.labels.map((label, labelIndex) => <code key={labelIndex}>{label.name}={label.value}</code>)}
        </small>
      </li>;
    })}</ul>
    {observations.length > limit && <Pager offset={offset} limit={limit} total={observations.length} itemCount={visible.length}
      subject={t("plan.nativeMetrics")} compact onPageChange={setOffset} />}
  </div>;
}
