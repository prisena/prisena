import { Children, type ReactNode } from "react";
import { useI18n } from "../../i18n";
import { WorkbenchIcon } from "./WorkbenchIcon";
import { OverviewMetricStrip } from "./OverviewMetrics";
import { EvidenceValueView } from "./StructureLedger";
import { AccountFocusScope } from "./AccountCard";
import { cx } from "../../shared/classNames";
import type { AccountClaim } from "./accountEvidence";
import type { EvidenceRow } from "./structureEvidence";

/**
 * The one middle-page shell (ADR-0075).
 *
 * Identity bar, then a full-width claims band, then a grid of account cards,
 * then an optional boundary account. Claims live in their own band rather than
 * as grid-track peers of the cards because a grid row is as tall as its
 * tallest member: a four-line claim sharing a track with a twenty-row
 * collection would be mostly dead space.
 *
 * The shell owns no evidence and no route. It owns the reading order — which
 * survives as DOM and traversal order even though the grid presents no
 * prescribed one — and the single-focus rule.
 */
export function AccountGridPage({
  pageKey,
  identity,
  claims,
  actions,
  boundary,
  className = "",
  children,
}: {
  /** Resets card focus when the page changes. Usually the route key. */
  pageKey: string;
  /** The identity band, normally a `TargetHeader`. */
  identity?: ReactNode;
  claims?: readonly AccountClaim[];
  /**
   * Page-scoped affordances (Preview). Actions are frame, not evidence, so
   * they sit outside the card grammar rather than inside a card.
   */
  actions?: ReactNode;
  boundary?: ReactNode;
  className?: string;
  children: ReactNode;
}) {
  // A page whose whole evidence is one account already gives that account the
  // page, so promoting it would change nothing — and a control that changes
  // nothing is worse than no control.
  const soleAccount = Children.toArray(children).length === 1;
  return (
    <AccountFocusScope pageKey={pageKey} soleAccount={soleAccount}>
      <div className={cx("account-page", className)}>
        {(identity || actions) && (
          <div className="account-page__identity">
            {identity}
            {actions && <div className="account-page__actions">{actions}</div>}
          </div>
        )}
        {claims && claims.length > 0 && (
          <div className="account-page__claims">
            <OverviewMetricStrip
              metrics={claims.map((claim) => ({
                id: claim.id,
                icon: claim.icon,
                tone: claim.tone,
                label: claim.label,
                value: claim.value,
                // A denominator-free claim is the common case: a row count is
                // a total, not a share. The strip's supporting line simply
                // stays empty rather than printing an invented whole.
                detail: claim.of ?? "",
                detailContent: claim.ofContent,
                action: claim.action,
              }))}
            />
          </div>
        )}
        <div className="account-page__grid">{children}</div>
        {boundary}
      </div>
    </AccountFocusScope>
  );
}

/**
 * The identity band for a page whose subject is not the target itself — a row
 * group, a stream, a read contract.
 *
 * `TargetHeader` answers "which file, which revision" and stays the band for
 * routes whose subject *is* the target. A child route's subject has its own
 * name and address, and its ancestry is already carried by the Structural
 * Breadcrumb, so restating the file here would spend the band on the one thing
 * the reader can already see.
 */
export function AccountSubjectBar({
  icon,
  tone,
  kind,
  name,
  address,
  tags,
}: {
  icon: Parameters<typeof WorkbenchIcon>[0]["name"];
  tone: string;
  /** What kind of thing this is, e.g. "Row group". */
  kind: string;
  name: string;
  /** Where it sits, e.g. "ordinal 0 · offset 0x0004". */
  address?: string;
  tags?: ReactNode;
}) {
  return (
    <div className={cx("account-subject", `is-${tone}`)}>
      <span className="account-subject__emblem" aria-hidden="true">
        <WorkbenchIcon name={icon} />
      </span>
      <span className="account-subject__copy">
        <span className="eyebrow">{kind}</span>
        <h1>{name}</h1>
      </span>
      {address && (
        <span className="account-subject__address" title={address}>{address}</span>
      )}
      {tags}
    </div>
  );
}

/**
 * What was read to produce this page, and what that read could not settle.
 *
 * Conditional by design: most pages project evidence the Session already
 * retained and performed no read of their own, and a boundary account with no
 * typed owner would be telemetry rather than evidence. `scope` names whose
 * account this is — one Open Attempt, one Detail operation, one Run — because
 * "this page" is never the answer.
 */
export function AccountBoundary({
  scope,
  reads,
  warnings = [],
  warningsOpen = false,
}: {
  scope: string;
  reads?: readonly EvidenceRow[];
  warnings?: readonly string[];
  /**
   * Whether the caveats open with the page.
   *
   * Collapsed is right for a read that succeeded with qualifications — the
   * reader asks for them when a number looks wrong. It is wrong for a walk
   * that was refused: the page's evidence is incomplete *because* of what is
   * inside, so a reader who never opens the disclosure reads a partial account
   * as a whole one.
   */
  warningsOpen?: boolean;
}) {
  const { t } = useI18n();
  if ((!reads || reads.length === 0) && warnings.length === 0) return null;
  return (
    <footer className="account-boundary" aria-label={t("account.boundary")}>
      <div className="account-boundary__title">
        <span aria-hidden="true"><WorkbenchIcon name="evidence" /></span>
        <strong>{t("account.boundary")}</strong>
        <span className="account-boundary__scope">{scope}</span>
      </div>
      {reads && reads.length > 0 && (
        <dl className="account-boundary__reads">
          {reads.map((row) => (
            <div key={row.term} className={`is-rank-${row.rank ?? "support"}`}>
              <dt>{row.term}</dt>
              <dd><EvidenceValueView value={row.value} /></dd>
            </div>
          ))}
        </dl>
      )}
      {warnings.length > 0 && (
        <details className="evidence-warnings is-standalone" open={warningsOpen}>
          <summary>{t("account.boundaryWarnings", { count: String(warnings.length) })}</summary>
          <ul>
            {warnings.map((warning) => (
              <li key={warning}>{warning}</li>
            ))}
          </ul>
        </details>
      )}
    </footer>
  );
}
