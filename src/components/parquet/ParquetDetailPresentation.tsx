import type { ReactNode } from "react";
import {
  OverviewDetailCard,
  type OverviewDetailTone,
} from "../primitives/OverviewDetailCard";
import {
  WorkbenchIcon,
  type WorkbenchIconName,
} from "../primitives/WorkbenchIcon";

/**
 * Shared shell for every native Parquet structure level. The route modules
 * provide only typed evidence and semantic identity; this primitive keeps the
 * icon, tone, header, card grid, actions, and evidence path aligned.
 */
export function ParquetDetailSurface({
  embedded = false,
  icon,
  tone,
  kicker,
  title,
  semanticLabel,
  cardCount,
  cards,
  details,
  actions,
  evidence,
}: {
  embedded?: boolean;
  icon: WorkbenchIconName;
  tone: OverviewDetailTone;
  kicker: string;
  title: string;
  semanticLabel: string;
  cardCount: 1 | 2 | 3 | 4;
  cards: ReactNode;
  details?: ReactNode;
  actions?: ReactNode;
  evidence?: ReactNode;
}) {
  const Surface = embedded ? "section" : "aside";
  return (
    <Surface
      className={[
        "detail-inspector",
        "parquet-detail-inspector",
        "parquet-detail-surface",
        `is-tone-${tone}`,
        embedded ? "is-page" : "",
      ].filter(Boolean).join(" ")}
    >
      <header className={`inspector-header parquet-detail-header is-tone-${tone}`}>
        <span className="parquet-detail-header__icon" aria-hidden="true">
          <WorkbenchIcon name={icon} />
        </span>
        <div className="inspector-header__copy">
          <span className="inspector-header__kicker">{kicker}</span>
          <h2>{title}</h2>
        </div>
        <span className="panel__semantic-label panel__semantic-label--metadata">
          {semanticLabel}
        </span>
      </header>
      <div
        className="overview-details parquet-detail-cards"
        data-card-count={cardCount}
      >
        {cards}
      </div>
      {details}
      {actions}
      {evidence}
    </Surface>
  );
}

/** A Parquet-named adapter over the same card contract used by Overview. */
export function ParquetDetailCard({
  icon,
  tone,
  title,
  subtitle,
  children,
}: {
  icon: WorkbenchIconName;
  tone: OverviewDetailTone;
  title: string;
  subtitle: string;
  children: ReactNode;
}) {
  return (
    <OverviewDetailCard
      className="parquet-detail-card"
      icon={icon}
      tone={tone}
      title={title}
      subtitle={subtitle}
    >
      {children}
    </OverviewDetailCard>
  );
}
