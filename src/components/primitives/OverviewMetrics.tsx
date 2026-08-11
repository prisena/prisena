import type { ReactElement } from "react";
import {
  WorkbenchIcon,
  type WorkbenchIconName,
} from "./WorkbenchIcon";

export type OverviewMetricTone =
  | "data"
  | "data-file"
  | "file"
  | "manifest"
  | "row-group"
  | "schema"
  | "snapshot";

export interface OverviewMetricDescriptor {
  id: string;
  icon: WorkbenchIconName;
  tone: OverviewMetricTone;
  label: string;
  value: string;
  detail: string;
  detailContent?: ReactElement;
}

/**
 * The shared Overview summary interface. Callers provide evidence and its
 * semantic category; this module owns the icon, value, and supporting-detail
 * layout so format views cannot drift away from the CSS contract.
 */
export function OverviewMetricStrip({
  metrics,
  className = "",
}: {
  metrics: readonly OverviewMetricDescriptor[];
  className?: string;
}) {
  return (
    <div
      className={["kpi-strip", "overview-metric-strip", className]
        .filter(Boolean)
        .join(" ")}
      role="list"
    >
      {metrics.map((metric) => (
        <OverviewMetric key={metric.id} {...metric} />
      ))}
    </div>
  );
}

function OverviewMetric({
  icon,
  tone,
  label,
  value,
  detail,
  detailContent,
}: OverviewMetricDescriptor) {
  return (
    <div className={`kpi overview-metric is-${tone}`} role="listitem">
      <span className="kpi__icon" aria-hidden="true">
        <WorkbenchIcon name={icon} />
      </span>
      <span className="kpi__label">{label}</span>
      <strong title={value}>{value}</strong>
      <small title={detailContent ? undefined : detail}>
        {detailContent ? (
          <>
            <span className="visually-hidden">{detail}</span>
            <span aria-hidden="true" title={detail}>{detailContent}</span>
          </>
        ) : detail}
      </small>
    </div>
  );
}
