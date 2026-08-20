import type { ReactNode } from "react";
import {
  OverviewDetailCard,
  type OverviewDetailTone,
} from "../primitives/OverviewDetailCard";
import { StructureLedger } from "../primitives/StructureLedger";
import type { EvidenceGroup } from "../primitives/structureEvidence";
import {
  WorkbenchIcon,
  type WorkbenchIconName,
} from "../primitives/WorkbenchIcon";
import { cx } from "../../shared/classNames";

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
  ledgerLabel,
  groups,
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
  /** Accessible name for the ledger. */
  ledgerLabel: string;
  groups: readonly EvidenceGroup[];
  /**
   * Evidence that is not term/value at all — the Page Detail's stored-payload
   * hex viewer is the one case. It keeps its own card below the ledger rather
   * than being forced into rows it does not have.
   */
  cards?: ReactNode;
  details?: ReactNode;
  actions?: ReactNode;
  evidence?: ReactNode;
}) {
  const Surface = embedded ? "section" : "aside";
  return (
    <Surface
      className={cx(
        "detail-inspector",
        "parquet-detail-inspector",
        "parquet-detail-surface",
        `is-tone-${tone}`,
        embedded && "is-page",
      )}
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
      <StructureLedger label={ledgerLabel} groups={groups} />
      {cards && <div className="parquet-detail-extra">{cards}</div>}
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
