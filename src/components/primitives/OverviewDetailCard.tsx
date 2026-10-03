import type { ReactNode } from "react";
import {
  WorkbenchIcon,
  type WorkbenchIconName,
} from "./WorkbenchIcon";
import { cx } from "../../shared/classNames";
import type { LevelTone } from "./levelTone";

export type OverviewDetailTone =
  | "data"
  | "file"
  | "manifest"
  | "page"
  | "schema"
  | "snapshot"
  | LevelTone;

/**
 * Shared semantic detail card used by format Overview and native structure
 * levels. Callers own the evidence; this primitive owns the icon/header/card
 * contract so Row Group, Column Chunk, and Page views cannot drift apart.
 */
export function OverviewDetailCard({
  icon,
  tone,
  title,
  subtitle,
  action,
  children,
  className = "",
}: {
  icon: WorkbenchIconName;
  tone: OverviewDetailTone;
  title: string;
  subtitle: string;
  action?: { label: string; onActivate(): void };
  children: ReactNode;
  className?: string;
}) {
  return (
    <section
      className={cx("overview-detail-card", `is-${tone}`, className)}
    >
      <header>
        <span aria-hidden="true"><WorkbenchIcon name={icon} /></span>
        <div>
          <h3>{title}</h3>
          <small title={subtitle}>{subtitle}</small>
        </div>
        {action && (
          <button
            type="button"
            className="overview-detail-card__open"
            aria-label={action.label}
            onClick={action.onActivate}
          >
            <WorkbenchIcon name="chevron" />
          </button>
        )}
      </header>
      {children}
    </section>
  );
}
