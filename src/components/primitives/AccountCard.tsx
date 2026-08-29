import {
  createContext,
  useContext,
  useMemo,
  type ReactNode,
} from "react";
import { useI18n, type MessageKey } from "../../i18n";
import { WorkbenchIcon, type WorkbenchIconName } from "./WorkbenchIcon";
import { cx } from "../../shared/classNames";
import {
  coverageDeclaredItems,
  coverageTone,
  type AccountBodyKind,
  type AccountCoverage,
  type AccountProvenance,
} from "./accountEvidence";
import type { OverviewDetailTone } from "./OverviewDetailCard";

/**
 * One account card: the single section shell every middle page is built from
 * (ADR-0075).
 *
 * The header is not decoration. A card that states its coverage is a *declared*
 * evidence scope, which is what earns it a frame at all — the flattening rule
 * this grammar amends bans undeclared route frames, not declared ones. So
 * `coverage` is required and cannot be styled away, while `provenance` is
 * required on evidence but omitted on landing and entry-point cards, whose job
 * is to route rather than to report.
 */

/**
 * Whether a page's whole evidence is one account.
 *
 * The card needs the answer and cannot see it: `wide` says this account has
 * nothing to sit beside, but only the page knows whether anything else is
 * there. It is the one decision a card takes from its page, and it is a
 * layout fact rather than evidence — a route that exists to show one bounded
 * collection wants that collection measured against the pane.
 */
const AccountPageContext = createContext<{
  soleAccount: boolean;
  deepestId: string | null;
}>({ soleAccount: false, deepestId: null });

export function AccountPageScope({
  soleAccount,
  deepestId = null,
  children,
}: {
  soleAccount: boolean;
  /**
   * Which account is the page's most-detailed one. A card cannot see its
   * siblings, and this is the one question whose answer depends on them.
   */
  deepestId?: string | null;
  children: ReactNode;
}) {
  const value = useMemo(
    () => ({ soleAccount, deepestId }),
    [soleAccount, deepestId],
  );
  return (
    <AccountPageContext.Provider value={value}>
      {children}
    </AccountPageContext.Provider>
  );
}

/**
 * Whether the card a body is rendering inside owns the page's height.
 *
 * A collection in a grid cell sizes to a fixed number of whole rows and pages
 * through the rest; the same collection on a page that holds nothing else has
 * a definite track to fill. This is what replaced the per-route height oracle
 * — the answer is local to the card rather than guessed once for the route.
 */
const AccountCardContext = createContext<{
  ownsPage: boolean;
  wholeWindow: boolean;
} | null>(null);

export function useAccountCardOwnsPage(): boolean {
  return useContext(AccountCardContext)?.ownsPage ?? false;
}

/**
 * Whether this card should render its window whole rather than scroll inside a
 * viewport of its own.
 *
 * True for the page's most-detailed account, which ADR-0077 makes the last
 * thing on the page. Nothing follows it, so there is nothing for a tall card to
 * push out of reach — the page simply scrolls, and the reader moves through the
 * window with the same gesture they used to get down to it. A card with peers
 * below it cannot do this, which is why it is the deepest account and not any
 * collection that gets the treatment.
 */
export function useAccountCardRendersWholeWindow(): boolean {
  return useContext(AccountCardContext)?.wholeWindow ?? false;
}

/**
 * What a card's body actually is, as opposed to what its caller builds.
 *
 * A card states a reason instead of a body whenever its caller passed no
 * children — a bound that was hit, a read not yet admitted, a product cut — and
 * that is true however the caller arrived there. So a call site declares the
 * one kind its body would be and absence is resolved here, for the same reason
 * provenance is enforced here: a law every format has to remember is a law four
 * of them will forget.
 */
export function resolvedBodyKind(
  bodyKind: AccountBodyKind,
  children: ReactNode,
): AccountBodyKind {
  return children === undefined ? "none" : bodyKind;
}

export function AccountCard({
  id,
  icon,
  tone,
  title,
  bodyKind,
  question,
  coverage,
  provenance,
  actions,
  drill,
  cut,
  wide = false,
  className = "",
  children,
}: {
  /** Unique within its page. */
  id: string;
  icon: WorkbenchIconName;
  tone: OverviewDetailTone;
  title: string;
  /**
   * What kind of reading this card's body is, which is what places it on its
   * page: the grid orders accounts by how deep into the evidence they reach.
   *
   * Required rather than inferred. The kind used to live only in the root class
   * of `children`, where nothing could read it, and a card that renders no body
   * has no class to read at all — so the one place that always knows is the
   * call site.
   *
   * Declare the kind the body WOULD be. A caller whose children are conditional
   * does not restate the condition here; `resolvedBodyKind` reads the absence.
   */
  bodyKind: AccountBodyKind;
  /** The reader question this account answers. Optional onboarding copy. */
  question?: string;
  coverage: AccountCoverage;
  /** Omitted on landing and entry-point cards, which report nothing. */
  provenance?: AccountProvenance;
  /**
   * Subject-scoped operations on this card's own evidence, e.g. the Introspect
   * that admits it. Not a way out: a destination is `drill`.
   */
  actions?: ReactNode;
  /**
   * Where this account continues. A destination is a chevron, the same mark a
   * ledger row and a claim use, because it is the same promise — and because a
   * header carrying a sentence-long button crowds out the title and the
   * coverage chip, which are the two things a card exists to state.
   */
  drill?: { label: string; onActivate(): void };
  /**
   * The card honesty law: rendered rows are a subset of declared coverage, and
   * the difference is always counted on screen. A silent clamp would make the
   * card's own header a lie.
   */
  cut?: { hidden: number };
  /**
   * This account IS the page — a route exists to show it, and there is nothing
   * for it to sit beside, so it takes the row. When it is also the page's only
   * account it takes the pane's height, which is how a route's own collection
   * gets a definite track to measure against.
   */
  wide?: boolean;
  className?: string;
  children?: ReactNode;
}) {
  const { t } = useI18n();
  const { soleAccount, deepestId } = useContext(AccountPageContext);
  const ownsPage = wide && soleAccount;
  const wholeWindow = deepestId !== null && deepestId === id;
  const declared = coverageDeclaredItems(coverage);
  const resolvedKind = resolvedBodyKind(bodyKind, children);

  const heading = (
    <>
      <span className="account-card__icon" aria-hidden="true">
        <WorkbenchIcon name={icon} />
      </span>
      <span className="account-card__title">{title}</span>
      <CoverageChip coverage={coverage} />
    </>
  );

  return (
    <article
      className={cx(
        "account-card",
        `is-${tone}`,
        `is-body-${resolvedKind}`,
        wide && "is-wide",
        className,
      )}
      aria-label={title}
    >
      <header className="account-card__header">
        <div className="account-card__disclose">{heading}</div>
        {actions && <div className="account-card__actions">{actions}</div>}
        {drill && (
          <button
            type="button"
            className="account-card__drill"
            aria-label={drill.label}
            onClick={drill.onActivate}
          >
            <WorkbenchIcon name="chevron" />
          </button>
        )}
      </header>

      {children !== undefined && (
        <div className="account-card__body">
          <AccountCardContext.Provider value={{ ownsPage, wholeWindow }}>
            {children}
          </AccountCardContext.Provider>
          {/* A statement, not a control. The difference has to be counted —
            * rendered rows are a subset of declared coverage — but the rows it
            * counts were never retained, so no affordance here could reach
            * them and offering one would promise a read that cannot happen. */}
          {cut && cut.hidden > 0 && (
            <p className="account-card__cut">
              {declared !== null
                ? t("account.cutOfDeclared", {
                    hidden: String(cut.hidden),
                    declared: String(declared),
                  })
                : t("account.cut", { hidden: String(cut.hidden) })}
            </p>
          )}
        </div>
      )}

      {/* A card that renders no body reports no reading, so it has no origin to
        * name. Enforcing that here rather than per call site is what keeps it a
        * law: every format had to remember it, and four of them forgot. */}
      {((provenance && children !== undefined) || question) && (
        <footer className="account-card__footer">
          {provenance && children !== undefined && (
            <ProvenanceChip provenance={provenance} />
          )}
          {question && <span className="account-card__question">{question}</span>}
        </footer>
      )}
    </article>
  );
}

export function CoverageChip({ coverage }: { coverage: AccountCoverage }) {
  const { t, formats } = useI18n();
  const label = coverageLabel(coverage, t, formats);
  const admit = coverage.kind === "onDemand" ? coverage.admit : undefined;
  return (
    <span
      className={cx(
        "account-chip",
        "account-chip--coverage",
        `is-${coverageTone(coverage)}`,
      )}
    >
      {admit ? <AdmitLabel label={label} admit={admit} /> : label}
    </span>
  );
}

/**
 * The operation a chip names, as the operation.
 *
 * Split rather than templated because the sentence is one translated string
 * and the operation is another from the same call site: the caller knows both,
 * so the seam needs no placeholder to be found. A translation that renames the
 * operation without renaming it here loses the control, not the sentence —
 * which is the right way round for a chip whose job is to state a coverage.
 */
function AdmitLabel({
  label,
  admit,
}: {
  label: string;
  admit: { operation: string; onActivate(): void };
}) {
  const at = label.lastIndexOf(admit.operation);
  if (at < 0) return <>{label}</>;
  // One span, because the chip is `inline-flex`: left as bare siblings the
  // sentence and its control become flex items and the space between them is
  // dropped, so the chip reads "admitted by StreamIntrospect".
  return (
    <span className="account-chip__sentence">
      {label.slice(0, at)}
      <button
        type="button"
        className="account-chip__admit"
        onClick={admit.onActivate}
      >
        {admit.operation}
      </button>
      {label.slice(at + admit.operation.length)}
    </span>
  );
}

export function ProvenanceChip({
  provenance,
}: {
  provenance: AccountProvenance;
}) {
  const { t } = useI18n();
  return (
    <span className="account-chip account-chip--provenance">
      {t(PROVENANCE_KEY[provenance])}
    </span>
  );
}

const PROVENANCE_KEY: Record<AccountProvenance, MessageKey> = {
  sourceArtifact: "provenance.sourceArtifact",
  decoderNative: "provenance.decoderNative",
  accountDerived: "provenance.accountDerived",
  applicationContract: "provenance.applicationContract",
  observedRead: "provenance.observedRead",
};

export function coverageLabel(
  coverage: AccountCoverage,
  t: ReturnType<typeof useI18n>["t"],
  formats: ReturnType<typeof useI18n>["formats"],
): string {
  switch (coverage.kind) {
    case "complete":
      return coverage.of !== undefined && coverage.of !== coverage.retained
        ? t("coverage.completeOf", {
            retained: formats.number(coverage.retained),
            total: formats.number(coverage.of),
          })
        : t("coverage.complete", { count: formats.number(coverage.retained) });
    case "window": {
      // An empty window has no last ordinal to name, and "0–-1" is not a range.
      const shown = Math.max(0, Math.min(coverage.limit, coverage.total - coverage.offset));
      if (shown === 0) {
        return t("coverage.windowEmpty", { total: formats.number(coverage.total) });
      }
      return t("coverage.window", {
        first: formats.number(coverage.offset),
        last: formats.number(coverage.offset + shown - 1),
        total: formats.number(coverage.total),
      });
    }
    case "sample":
      return t(coverage.truncated ? "coverage.sampleTruncated" : "coverage.sample", {
        sampled: formats.bytes(coverage.sampledBytes),
        total: formats.bytes(coverage.totalBytes),
      });
    case "notRetained":
      return t("coverage.notRetained", { reason: coverage.reason });
    case "notImplemented":
      return t("coverage.notImplemented", { reason: coverage.reason });
    case "notApplicable":
      return t("coverage.notApplicable", { reason: coverage.reason });
    case "rejected":
      return t("coverage.rejected", { reason: coverage.reason });
    case "inactive":
      return t("coverage.inactive", { reason: coverage.reason });
    case "conflict":
      return t("coverage.conflict", { reason: coverage.reason });
    case "unavailable":
      return t("coverage.unavailable", { reason: coverage.reason });
    case "pending":
      return t("coverage.pending");
    case "onDemand":
      return t("coverage.onDemand", { reason: coverage.reason });
  }
}
