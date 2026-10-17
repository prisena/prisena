import { useState } from "react";
import { useI18n } from "../../i18n";
import type { RunMetric } from "../../types";
import { Pager } from "../table/Pager";

/**
 * Captured metric observations as one short list, a window at a time: each
 * the engine's own name, exact value and unit, with its partition and ordered
 * labels. A qualifier every observation of the list shares is stated once,
 * above it, rather than on every row (ADR-0175); rows that differ keep their
 * own. Nothing is combined or renamed.
 */
export function ProfileMetricList({ metrics, limit }: { metrics: readonly RunMetric[]; limit: number }) {
  const { t, formats } = useI18n();
  const [offset, setOffset] = useState(0);
  const visible = metrics.slice(offset, offset + limit);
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
