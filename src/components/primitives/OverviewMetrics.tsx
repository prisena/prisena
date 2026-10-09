import type { ReactElement } from "react";
import {
  WorkbenchIcon,
  type WorkbenchIconName,
} from "./WorkbenchIcon";
import { cx } from "../../shared/classNames";
import type { LevelTone } from "./levelTone";

export type OverviewMetricTone =
  | "data"
  | "data-file"
  | "file"
  | "manifest"
  | "page"
  | "schema"
  | "snapshot"
  | LevelTone;

export interface OverviewMetricDescriptor {
  id: string;
  icon: WorkbenchIconName;
  tone: OverviewMetricTone;
  label: string;
  value: string;
  detail: string;
  detailContent?: ReactElement;
  /**
   * A picture that qualifies the value, drawn after it on its line: a
   * compression ratio's band. `detail` states it in words, so it is hidden
   * from the accessibility tree. A figure too narrow to hold it beside the
   * value draws it at the end of the caption instead, so every figure keeps
   * three lines.
   */
  badge?: ReactElement;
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
  badge,
  action,
}: OverviewMetricDescriptor) {
  const body = (
    <>
      <span className="kpi__icon" aria-hidden="true">
        <WorkbenchIcon name={icon} />
      </span>
      <span className="kpi__label">{label}</span>
      <span className="kpi__reading">
        <strong title={value}>{value}</strong>
        {badge && <span className="kpi__badge" aria-hidden="true">{badge}</span>}
      </span>
      {/* A figure without a caption draws no empty line under its number. */}
      {detail && (
        <small title={detailContent ? undefined : detail}>
          {detailContent ? (
            <>
              <span className="visually-hidden">{detail}</span>
              <span aria-hidden="true" title={detail}>{detailContent}</span>
            </>
          ) : detail}
        </small>
      )}
    </>
  );

  // The metric element stays the strip's direct child whether or not it is
  // actionable. Wrapping it broke every `.kpi-strip > .kpi` and `:nth-child`
  // separator rule — `display: contents` fixes layout but not selector
  // matching — and a `button` element also brought its own font metrics, which
  // made the actionable cells taller than their neighbours.
  //
  // So the control is an overlay: a real button covering the figure, carrying
  // the accessible name. Its visible affordance is the number's underline in
  // the figure's own colour, as every link on the page is drawn (ADR-0156).
  return (
    <div
      className={cx("kpi", "overview-metric", `is-${tone}`, action && "is-actionable", badge && "has-badge")}
      role="listitem"
    >
      {body}
      {action && (
        <button
          type="button"
          className="overview-metric__open"
          aria-label={action.label}
          onClick={action.onActivate}
        />
      )}
    </div>
  );
}
