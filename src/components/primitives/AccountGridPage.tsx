import { Children, createContext, isValidElement, useContext, type ReactNode } from "react";
import { useI18n } from "../../i18n";
import { WorkbenchIcon } from "./WorkbenchIcon";
import { OverviewMetricStrip } from "./OverviewMetrics";
import { EvidenceValueView, FactsLayoutScope } from "./StructureLedger";
import { AccountPageScope, resolvedBodyKind } from "./AccountCard";
import { cx } from "../../shared/classNames";
import {
  accountBodyDepth,
  declaredAccountBody,
  type AccountBodyKind,
  type AccountClaim,
} from "./accountEvidence";
import type { EvidenceRow } from "./structureEvidence";

/**
 * Where the identity bar's Revision hash leads (ADR-0109).
 *
 * A context because the page renderers sit between the route that owns
 * navigation and the `TargetHeader` that prints the hash, and none of them has
 * any business carrying a destination through. Absence is meaningful — outside
 * a host that provides this scope the hash stays a plain span, which is what
 * keeps the header renderable in a test and in any surface with nowhere to
 * navigate to.
 */
const RevisionLinkContext = createContext<(() => void) | null>(null);

export function RevisionLinkScope({
  onOpen,
  children,
}: {
  onOpen(): void;
  children: ReactNode;
}) {
  return (
    <RevisionLinkContext.Provider value={onOpen}>
      {children}
    </RevisionLinkContext.Provider>
  );
}

export function useRevisionLink(): (() => void) | null {
  return useContext(RevisionLinkContext);
}

/**
 * The one middle-page shell (ADR-0075, drawn as a spec sheet by ADR-0156).
 *
 * Identity bar, then the claims as figures, then the page's accounts in one
 * column, then an optional boundary account. A facts account is one spec line
 * — its title and coverage, its facts across the width, its provenance at the
 * end — and a picture, listing or byte sample takes the width under a slim
 * head; one rule starts each section and bands alternate inside a run of
 * lines. Claims stay out of the account column: a figure is a reading of the
 * whole subject, not an account of one part of it.
 *
 * The shell owns no evidence and no route. It owns the reading order, which
 * survives as DOM and traversal order.
 */
export function AccountGridPage({
  identity,
  claims,
  actions,
  boundary,
  className = "",
  children,
}: {
  /** The identity band, normally a `TargetHeader`. */
  identity?: ReactNode;
  claims?: readonly AccountClaim[];
  /**
   * Page-scoped affordances (a Run's own controls). Actions are frame, not
   * evidence, so they sit in the identity bar rather than inside a card.
   */
  actions?: ReactNode;
  boundary?: ReactNode;
  className?: string;
  children: ReactNode;
}) {
  const accounts = Children.toArray(children);
  // A page whose whole evidence is one account gives that account the pane's
  // height. Only the page can see that, so it is the page that says it.
  const soleAccount = accounts.length === 1;
  const ordered = orderByDepth(accounts);
  const bar = actions ? <div className="account-page__actions">{actions}</div> : null;
  return (
    <AccountPageScope soleAccount={soleAccount} deepestId={deepestAccountId(ordered)}>
      <div className={cx("account-page", className)}>
        {(identity || bar) && (
          <div className="account-page__identity">
            {identity}
            {bar}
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
        <FactsLayoutScope layout="line">
          <div className="account-page__grid">{ordered}</div>
        </FactsLayoutScope>
        {boundary}
      </div>
    </AccountPageScope>
  );
}

/**
 * The page's descent: conclusions, then the listings behind them, then the
 * bytes behind those, then what could not be read.
 *
 * Sorted here rather than left to each call site because that is the whole
 * difference between a convention and a grammar — six formats each had to
 * remember the order, and the order they remembered was not the same one. The
 * sort is stable, so accounts of equal depth keep the sequence their page
 * authored, which is where editorial judgement still lives.
 *
 * Reordering the array rather than setting CSS `order` is not incidental. This
 * shell claims reading order as the thing it owns, and `order` would move a
 * card visually while leaving it where it was for a screen reader and for the
 * Tab key.
 */
function orderByDepth(accounts: ReactNode[]): ReactNode[] {
  return [...accounts].sort((a, b) => depthOf(a) - depthOf(b));
}

/**
 * The page's most-detailed account — the one thing ADR-0077 lets a page have
 * one of, sitting last because ADR-0076 sorts on depth.
 *
 * It is the last account with a body, not simply the last child: a page whose
 * final cards state reasons ends in footnotes, and a footnote is not what the
 * reader came down the page to reach.
 */
function deepestAccountId(ordered: ReactNode[]): string | null {
  for (let index = ordered.length - 1; index >= 0; index -= 1) {
    const account = ordered[index];
    if (!isValidElement<{ id?: string; bodyKind?: AccountBodyKind; children?: ReactNode }>(account)) {
      continue;
    }
    const { id, bodyKind, children } = account.props;
    // A component that owns its whole account declares its body on itself,
    // exactly as `depthOf` reads it.
    const kind = declaredAccountBody(account.type, account.props)
      ?? resolvedBodyKind(bodyKind ?? "none", children);
    if (kind === "none") continue;
    return id ?? null;
  }
  return null;
}

function depthOf(account: ReactNode): number {
  if (!isValidElement<{ bodyKind?: AccountBodyKind; children?: ReactNode }>(account)) {
    return 0;
  }
  // A component that owns its whole account declares its body once, on itself.
  // Read before the props because such a component takes no `bodyKind`: its
  // element carries the account's inputs, and the card is inside it.
  const declared = declaredAccountBody(account.type, account.props);
  if (declared !== null) return accountBodyDepth(declared);
  const { bodyKind, children } = account.props;
  return accountBodyDepth(resolvedBodyKind(bodyKind ?? "none", children));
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
  badges,
  tags,
}: {
  icon: Parameters<typeof WorkbenchIcon>[0]["name"];
  tone: string;
  /**
   * What kind of thing this is, e.g. "Row group". Omitted when the name
   * already says it: a listing page called "Schema" under a "Schema" eyebrow
   * states one word twice.
   */
  kind?: string;
  name: string;
  /** Where it sits, e.g. "ordinal 0 · offset 0x0004". */
  address?: string;
  /**
   * Facts about the subject itself, drawn on the name's line — a physical
   * Page's kind after its mark. They qualify the name, so they sit with it
   * rather than among the bar's controls.
   */
  badges?: ReactNode;
  tags?: ReactNode;
}) {
  return (
    <div className={cx("account-subject", `is-${tone}`)}>
      <span className="account-subject__emblem" aria-hidden="true">
        <WorkbenchIcon name={icon} />
      </span>
      <span className="account-subject__copy">
        {kind && <span className="eyebrow">{kind}</span>}
        <span className="account-subject__name">
          {/* The heading is `nowrap` with an ellipsis, and a long source name
            * is the common case, not the edge one — without this the only way
            * to read a truncated subject was to widen the Pane. */}
          <h1 title={name}>{name}</h1>
          {badges && <span className="account-subject__badges">{badges}</span>}
        </span>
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
          <summary>
            {warnings.length === 1
              ? t("account.boundaryWarningsOne")
              : t("account.boundaryWarnings", { count: String(warnings.length) })}
          </summary>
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
