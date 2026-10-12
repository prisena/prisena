import type { ReactElement } from "react";
import type { WorkbenchIconName } from "./WorkbenchIcon";
import type { OverviewMetricTone } from "./OverviewMetrics";

/**
 * The Account Grid vocabulary (ADR-0075).
 *
 * Every middle page is a grid of account cards, and every account card
 * declares two things its body cannot: how much of the subject is on screen,
 * and where the reading came from. Those two declarations are what make a card
 * an *account* rather than a panel, so they are types rather than copy.
 *
 * `AccountCoverage` mirrors the glossary's Structure Availability vocabulary
 * rather than inventing a parallel one, and adds only the two bounding states
 * presentation genuinely owns (a paged window, a byte sample) plus the two
 * lifecycle states a page can be in before evidence exists (`pending`,
 * `onDemand`). Widening it is a domain decision: a new state means the product
 * admitted a new way for evidence to be incomplete.
 */
export type AccountCoverage =
  /**
   * Every retained item is on screen. `of` names the population this account
   * was drawn from when that population is larger than what the account keeps
   * — a merged active set out of a full audit set, say. Omitting it says the
   * retained count *is* the whole.
   */
  | { kind: "complete"; retained: number; of?: number }
  /**
   * One bounded window of a larger retained population.
   *
   * Deliberately derived from `limit` rather than from what arrived. A window
   * that declares four rows and holds two is the case the card honesty law
   * exists for: the chip states the bound, and the `cut` line counts the
   * difference. Reporting what arrived would erase the very difference the cut
   * is there to state.
   */
  | { kind: "window"; offset: number; limit: number; total: number }
  /**
   * Part of a byte extent the reader browses whole (ADR-0178): the bytes
   * loaded now of all of them, the rest read as the reader reaches them.
   */
  | { kind: "loaded"; loadedBytes: number; totalBytes: number }
  /**
   * The first bytes of a byte extent, previewed where the whole is browsed on
   * a page of its own (ADR-0178): a sample by position, never a window the
   * reader pages through here.
   */
  | { kind: "prefix"; shownBytes: number; totalBytes: number }
  /** Optional evidence deliberately omitted, with the reason it was omitted. */
  | { kind: "notRetained"; reason: string }
  /** A deliberate product cut, not a failure. */
  | { kind: "notImplemented"; reason: string }
  /**
   * The subject has no such account to give. Distinct from every other state:
   * nothing was omitted, refused, or lost — a flat subject simply declares no
   * substructure. Reading this as a failure would teach that the format is
   * broken rather than that it is flat.
   */
  | { kind: "notApplicable"; reason: string }
  /** A containment or authorization refusal. */
  | { kind: "rejected"; reason: string }
  /** Retained and readable, but not part of the current state. */
  | { kind: "inactive"; reason: string }
  /** Two retained sources disagree, and neither wins by default. */
  | { kind: "conflict"; reason: string }
  /** The source did not report this, or the read that would have failed. */
  | { kind: "unavailable"; reason: string }
  /**
   * In-flight route hydration or a Live operation. Never an open-time subject:
   * open-time evidence either exists in the Session or has a typed reason it
   * does not, and "still reading" is not one of them.
   */
  | { kind: "pending" }
  /**
   * Admitted only by an explicit action, which has not been invoked. The
   * card's own control is the way to invoke it; the chip only states the wait.
   */
  | { kind: "onDemand"; reason: string };

/**
 * How a coverage state reads, which is not the same as which state it is.
 *
 * `declared` is the load-bearing one: a bound that was deliberately not
 * crossed is the system working, so painting `notRetained` or a product cut in
 * warning colour trains a reader to see policy as damage. Only a refusal or a
 * failed read warns, and only a disagreement between sources is dangerous.
 */
export type CoverageTone =
  | "settled"
  | "bounded"
  | "declared"
  | "pending"
  | "warning"
  | "danger";

/**
 * Whether a coverage state is stated on screen (ADR-0157).
 *
 * A state that falls short of the whole — a window, a sample, a reason, a
 * wait — always states itself, which is what the card honesty law needs. A
 * complete account states nothing: complete is what an account is unless it
 * says otherwise, and `complete · 888` on every section was a count a reader
 * could do nothing with. A complete account drawn from a larger population
 * still states it, because it keeps less than exists.
 */
export function coverageStated(coverage: AccountCoverage): boolean {
  return coverage.kind !== "complete"
    || (coverage.of !== undefined && coverage.of !== coverage.retained);
}

export function coverageTone(coverage: AccountCoverage): CoverageTone {
  switch (coverage.kind) {
    case "complete":
      // `complete` says every retained item is on screen, which is settled only
      // when the retention IS the whole. A reading drawn from a larger declared
      // population is bounded however completely it was rendered, and painting
      // it settled is how "100 of 160 retained" came to look like good news.
      return coverage.of !== undefined && coverage.of > coverage.retained
        ? "bounded"
        : "settled";
    case "window":
      return "bounded";
    case "loaded":
      return coverage.loadedBytes < coverage.totalBytes ? "bounded" : "settled";
    case "prefix":
      return "bounded";
    case "notRetained":
    case "notImplemented":
    case "notApplicable":
    case "inactive":
    case "onDemand":
      return "declared";
    case "pending":
      return "pending";
    case "rejected":
    case "unavailable":
      return "warning";
    case "conflict":
      return "danger";
  }
}

/**
 * Whether an account holds evidence a reader can act on. A card whose coverage
 * is anything else states a reason instead of a body, so callers can skip
 * building evidence that will not be shown.
 */
export function coverageHasEvidence(coverage: AccountCoverage): boolean {
  switch (coverage.kind) {
    case "complete":
    case "window":
    case "loaded":
    case "prefix":
    case "inactive":
    case "conflict":
      return true;
    case "notRetained":
    case "notImplemented":
    case "notApplicable":
    case "rejected":
    case "unavailable":
    case "pending":
    case "onDemand":
      return false;
  }
}

/**
 * What kind of reading a card's body is.
 *
 * ADR-0075 named five body kinds but left the kind expressed only as the root
 * class of whatever a caller passed as `children`, which is why nothing could
 * order a page by it. Declaring it makes the detail ladder data.
 *
 * `none` is not a sixth kind of body; it is the absence of one. A card that
 * renders no body states a reason instead — a bound that was hit, a product
 * cut, a read that has not been admitted — and that is a footnote to a page,
 * never its opening.
 */
export type AccountBodyKind =
  | "facts"
  /**
   * A reading drawn as a matrix rather than listed: two axes the subject's own
   * structure declares, and their crossed cells coloured by one load (ADR-0087).
   *
   * It ties with `facts` because it reaches the same distance into the
   * evidence — both state conclusions about a whole rather than enumerating its
   * members — and a page places it first, because the picture is what the rest
   * of the page is a reading of. A page admits exactly one. An account that
   * settled `notApplicable` has no picture to lead with, so its card declares
   * `none` and sorts last with the other reasons.
   */
  | "picture"
  | "fields"
  | "collection"
  | "bytes"
  | "raw"
  | "none";

/**
 * How deep into the evidence a body reaches, and so where it sits on its page.
 *
 * The page reads as a descent: conclusions, then the listings behind them, then
 * the bytes behind those, then whatever could not be read at all. A reader
 * scanning from the top meets the most summarised account first and the least
 * summarised last, and the order is a property of what each account IS rather
 * than of what its author thought was interesting.
 *
 * This resolves the detail-above-collection ambiguity ADR-0075 recorded as
 * unresolved when it rejected the Evidence Spine.
 */
const ACCOUNT_BODY_DEPTH: Record<AccountBodyKind, number> = {
  facts: 1,
  // Ties with `facts`, so the sort's stability decides between them and the
  // page's own order stands. A page that wants the picture first authors it
  // first; nothing here can make a picture outrank a conclusion or the reverse.
  picture: 1,
  fields: 2,
  collection: 3,
  bytes: 4,
  raw: 5,
  none: 6,
};

export function accountBodyDepth(kind: AccountBodyKind): number {
  return ACCOUNT_BODY_DEPTH[kind];
}

/**
 * How a component that renders one whole account tells the page grid what its
 * body is.
 *
 * The grid places a child by reading `bodyKind` off the element the page
 * authored, which works for every page that writes `<AccountCard>` itself. One
 * account is not written that way: the Quick Look picture is a standard
 * component with its own state and its own card inside it (ADR-0087), so from
 * the outside its element carries picture props and no body kind at all — and
 * a body the grid cannot read is a body it sorts as absent, which puts the one
 * account the page is supposed to open with at the bottom of it.
 *
 * A static declaration on the component is the smallest honest fix: what
 * `QuickLookCard` renders is a property of the component, not of any one call,
 * so it says so once instead of every page repeating it in a prop that the
 * component itself would ignore.
 */
export interface AccountBodyComponent {
  /**
   * The body this component's account has — a constant when the component
   * always draws the same kind, or a function of the element's props when the
   * account itself can settle to no body at all (a Quick Look whose subject
   * declares nothing to cross answers `notApplicable`, and a reason with no
   * picture is a footnote that sorts as `none`, not a picture that leads).
   */
  accountBody?: AccountBodyKind | ((props: unknown) => AccountBodyKind);
}

export function declaredAccountBody(type: unknown, props?: unknown): AccountBodyKind | null {
  if (typeof type !== "function" && typeof type !== "object") return null;
  const declared = (type as AccountBodyComponent | null)?.accountBody;
  if (declared === undefined) return null;
  return typeof declared === "function" ? declared(props) : declared;
}

/**
 * How many items a windowed account declares are on screen. The card honesty
 * law — rendered rows are a subset of declared coverage, and the difference is
 * always counted on screen — needs this number to compute the difference, so
 * it is derived here rather than restated by each caller.
 */
export function coverageDeclaredItems(coverage: AccountCoverage): number | null {
  switch (coverage.kind) {
    case "complete":
      return coverage.retained;
    case "window":
      return Math.max(0, Math.min(coverage.limit, coverage.total - coverage.offset));
    default:
      return null;
  }
}

/**
 * Where a reading came from.
 *
 * The classes apply to every format, and `applicationContract` covers the one
 * case neither the source nor a decoder can claim: a versioned interpretation
 * Prisena itself fixes, like the Source Revision recipe. Browser Mock is
 * deliberately absent — an illustrative origin is a property of the build, not
 * of the evidence, and giving it a provenance value would let a mock reading
 * claim a source it never had.
 */
export type AccountProvenance =
  | "sourceArtifact"
  | "decoderNative"
  | "accountDerived"
  | "applicationContract"
  | "observedRead";

/**
 * One headline reading on a page, with the whole it is a part of.
 *
 * The tone union is the metric strip's, not the card's: a claim *is* a metric,
 * and the claims band is that strip. The two unions have drifted apart
 * (`data-file` on one side, `column`/`page` on the other); reconciling them is
 * its own change and must not ride along with a page-composition migration.
 */
export interface AccountClaim {
  id: string;
  icon: WorkbenchIconName;
  tone: OverviewMetricTone;
  label: string;
  value: string;
  /**
   * The supporting caption: the reading's scope, meaning, range or stated
   * whole. Page producers supply an actual caption for every figure; a total
   * needs a scope description rather than an invented denominator.
   */
  of?: string;
  /**
   * A rendered form of `of`, for denominators that carry a reading of their
   * own — a compression band, a coverage mark. `of` stays the words, so the
   * accessible name and any non-visual rendering keep something to read; this
   * is only ever the picture beside them.
   */
  ofContent?: ReactElement;
  /**
   * A reading that qualifies the value, drawn at the caption's end: a
   * compression ratio's band that closes `of`. `of` still states it in words,
   * so the badge is only the picture.
   */
  badge?: ReactElement;
  action?: { label: string; onActivate(): void };
}
