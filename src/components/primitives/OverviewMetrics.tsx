import type { ReactElement } from "react";
import {
  WorkbenchIcon,
  type WorkbenchIconName,
} from "./WorkbenchIcon";
import { cx } from "../../shared/classNames";

export type OverviewMetricTone =
  | "column"
  | "data"
  | "data-file"
  | "file"
  | "manifest"
  | "page"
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
  /**
   * Makes the reading its own way in, for the metrics that already name a route.
   * A separate row of entry cards restating `320 native Row Groups` beside a
   * `Row groups 320` metric prints the same number twice and asks the reader to
   * notice they are the same thing.
   *
   * `label` is the accessible name, and must name the destination — the visible
   * text says what the number is, not where it goes.
   */
  action?: { label: string; onActivate(): void };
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
      className={cx("kpi-strip", "overview-metric-strip", className)}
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
  action,
}: OverviewMetricDescriptor) {
  const body = (
    <>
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
    </>
  );

  // The metric element stays the strip's direct child whether or not it is
  // actionable. Wrapping it broke every `.kpi-strip > .kpi` and `:nth-child`
  // separator rule — `display: contents` fixes layout but not selector
  // matching — and a `button` element also brought its own font metrics, which
  // made the actionable cells taller than their neighbours.
  //
  // So the control is an overlay: a real button covering the cell, carrying the
  // accessible name and the only visible affordance.
  return (
    <div
      className={cx("kpi", "overview-metric", `is-${tone}`, action && "is-actionable")}
      role="listitem"
    >
      {body}
      {action && (
        <button
          type="button"
          className="overview-metric__open"
          aria-label={action.label}
          onClick={action.onActivate}
        >
          <span className="overview-metric__chevron" aria-hidden="true">
            <WorkbenchIcon name="chevron" />
          </span>
        </button>
      )}
    </div>
  );
}
