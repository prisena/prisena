import {
  createContext,
  useContext,
  useMemo,
  useState,
  type ReactNode,
} from "react";
import { useI18n, type MessageKey } from "../../i18n";
import { WorkbenchIcon, type WorkbenchIconName } from "./WorkbenchIcon";
import { cx } from "../../shared/classNames";
import {
  coverageDeclaredItems,
  coverageTone,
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

interface AccountFocusValue {
  focusedId: string | null;
  soleAccount: boolean;
  toggle(id: string): void;
}

const AccountFocusContext = createContext<AccountFocusValue | null>(null);

/**
 * Focus is per-page presentation state, never Route identity and never
 * evidence. It is held here rather than by each card so a page can only ever
 * have one card holding the viewport, and it is reset by remounting on
 * `pageKey` so a section id reused on another page cannot inherit focus.
 */
export function AccountFocusScope({
  pageKey,
  soleAccount = false,
  children,
}: {
  pageKey: string;
  soleAccount?: boolean;
  children: ReactNode;
}) {
  return (
    <FocusState key={pageKey} soleAccount={soleAccount}>{children}</FocusState>
  );
}

function FocusState({
  soleAccount,
  children,
}: {
  soleAccount: boolean;
  children: ReactNode;
}) {
  const [focusedId, setFocusedId] = useState<string | null>(null);
  const value = useMemo<AccountFocusValue>(() => ({
    focusedId,
    soleAccount,
    toggle(id) {
      setFocusedId((current) => (current === id ? null : id));
    },
  }), [focusedId, soleAccount]);
  return (
    <AccountFocusContext.Provider value={value}>
      {children}
    </AccountFocusContext.Provider>
  );
}

export function useAccountFocus(id: string): {
  focused: boolean;
  soleAccount: boolean;
  toggle(): void;
} | null {
  const context = useContext(AccountFocusContext);
  if (!context) return null;
  return {
    focused: context.focusedId === id,
    soleAccount: context.soleAccount,
    toggle: () => context.toggle(id),
  };
}

/**
 * Whether the card a body is rendering inside currently owns the page.
 *
 * A body needs this because focus is a height decision as much as a width
 * one: a collection in a grid cell has to size to a fixed number of whole
 * rows, and the same collection given the page has a definite track to fill.
 * This is what replaces the per-route height oracle — the answer is local to
 * the card rather than guessed once for the whole route.
 */
const AccountCardContext = createContext<{ focused: boolean } | null>(null);

export function useAccountCardFocused(): boolean {
  return useContext(AccountCardContext)?.focused ?? false;
}

export function AccountCard({
  id,
  icon,
  tone,
  title,
  question,
  coverage,
  provenance,
  actions,
  drill,
  cut,
  wide = false,
  focusable = true,
  className = "",
  children,
}: {
  /** Unique within its page; also the focus key. */
  id: string;
  icon: WorkbenchIconName;
  tone: OverviewDetailTone;
  title: string;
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
   * the difference is always counted on screen. A card that shows fewer items
   * than its coverage declares must say how many it withheld and offer the way
   * to reach them — a silent clamp would make the card's own header a lie.
   */
  cut?: { hidden: number };
  /**
   * This account IS the page — a route exists to show it, and there is nothing
   * for it to sit beside, so it takes the row. A statement about the evidence
   * rather than a focus state, which is why the caller declares it; the reader
   * can still promote it to the viewport if other accounts share its page.
   */
  wide?: boolean;
  focusable?: boolean;
  className?: string;
  children?: ReactNode;
}) {
  const { t } = useI18n();
  const focus = useAccountFocus(id);
  // Focus gives a card the page — its height as much as its width — so a wide
  // card still has somewhere to go, and a narrow pane is exactly where a reader
  // most wants to promote one account. The two cases with nowhere to go are a
  // card with no body, and a card that is already its page's only account.
  const soleAccount = Boolean(focus?.soleAccount);
  const canFocus = focusable && children !== undefined && !(wide && soleAccount);
  const focused = canFocus ? Boolean(focus?.focused) : false;
  const toggle = canFocus ? focus?.toggle : undefined;
  // The one condition a body cares about: does this card have the page's height
  // to measure a filling collection against? A wide card among peers keeps the
  // shared rhythm, so its collection sizes to whole rows like any other.
  const ownsPage = focused || (wide && soleAccount);
  const declared = coverageDeclaredItems(coverage);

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
        focused && "is-focused",
        wide && "is-wide",
        className,
      )}
      aria-label={title}
    >
      <header className="account-card__header">
        {toggle ? (
          <button
            type="button"
            className="account-card__disclose"
            aria-pressed={focused}
            aria-label={t(focused ? "account.restore" : "account.focus", { title })}
            onClick={toggle}
          >
            {heading}
            <span className="account-card__focus-mark" aria-hidden="true">
              <WorkbenchIcon name={focused ? "restore" : "maximize"} />
            </span>
          </button>
        ) : (
          <div className="account-card__disclose is-static">{heading}</div>
        )}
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
          <AccountCardContext.Provider value={{ focused: ownsPage }}>
            {children}
          </AccountCardContext.Provider>
          {cut && cut.hidden > 0 && (
            <button
              type="button"
              className="account-card__cut"
              onClick={toggle}
              disabled={!toggle}
            >
              {declared !== null
                ? t("account.cutOfDeclared", {
                    hidden: String(cut.hidden),
                    declared: String(declared),
                  })
                : t("account.cut", { hidden: String(cut.hidden) })}
            </button>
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
  return (
    <span
      className={cx(
        "account-chip",
        "account-chip--coverage",
        `is-${coverageTone(coverage)}`,
      )}
    >
      {coverageLabel(coverage, t, formats)}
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
