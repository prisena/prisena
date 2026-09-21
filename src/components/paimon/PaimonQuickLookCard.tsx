import { BUILD_FORMAT_PAIMON } from "../../buildSelection";
import { useMemo, useState } from "react";
import type { Formatters } from "../../format";
import { useI18n } from "../../i18n";
import type {
  PaimonAccountPage,
  PaimonAccountPageRequest,
  PaimonBucketCoordinateReference,
  QuickLookAccount,
  QuickLookIdentity,
  QuickLookSubject,
} from "../../types";
import { AccountCard } from "../primitives/AccountCard";
import type { AccountCoverage } from "../primitives/accountEvidence";
import { Spinner } from "../primitives/Spinner";
import {
  QuickLookCard,
  cardCoverage,
  drawnQuickLookState,
  type QuickLookCardProps,
} from "../quicklook/QuickLookCard";
import { QuickLookInfo } from "../quicklook/QuickLookInfo";
import {
  quickLookInfoParagraphs,
  type QuickLookMetric,
  type QuickLookSpan,
  type QuickLookTranslate,
} from "../quicklook/quickLookModel";
import { createTipStore } from "../quicklook/quickLookPointer";
import { PaimonBucketLsm } from "./PaimonBucketLsm";
import { PaimonBucketMatrix, PaimonPartitionFilter } from "./PaimonBucketMatrix";
import { paimonBucketFileWindow } from "./paimonLsmModel";
import { PaimonRevisionMap } from "./PaimonRevisionMap";

/**
 * The pointer store a lineage drawn WITHOUT a picture subscribes to.
 *
 * One shared store that nothing ever writes: the revision map takes a pointer
 * because it follows the matrix's own, and a card with no matrix has no pointer
 * to follow — so the map reads a store that is permanently idle rather than the
 * component taking a second, optional shape for the one case that has none.
 */
const IDLE_POINTER = createTipStore();

export interface PaimonQuickLookCardProps extends Omit<QuickLookCardProps, "onDrill"> {
  subject: QuickLookSubject;
  onDrill(identity: QuickLookIdentity, partitionLabel?: string): void;
  /**
   * What the reader typed into the partition filter, and where a keystroke
   * goes (ADR-0087, Phase 13).
   *
   * The text is the Tab's and the account is the Session's: the input draws
   * from this at once, and the narrowed SUBJECT it names is what the host asks
   * for. Absent on a bucket's card, which has no rows to narrow.
   */
  rowFilter?: string;
  onRowFilter?(text: string): void;
  /** Clickable nodes and optional collection-navigation labels. */
  metadataDestinations?: ReadonlyMap<string, string | null>;
  metadataPending?: boolean;
  onOpenMetadata?(nodeKey: string): boolean;
  filePage: PaimonAccountPage | null;
  /**
   * The page request in flight in the page's one Current Revision slot, or
   * `null`. The REQUEST rather than a boolean, because the slot is shared: a
   * page loading its own data-file ledger was making every bucket picture claim
   * its file window was arriving, and a claim of `pending` that no window
   * answers is a spinner that never stops (ADR-0128, Phase 12).
   */
  pendingFilePage: PaimonAccountPageRequest | null;
  filesError: string | null;
  onFilePage?(offset: number): void;
}

/** Paimon's selected matrix → bucket LSM presentation, over retained accounts. */
export function PaimonQuickLookCard(props: PaimonQuickLookCardProps) {
  const { t, formats } = useI18n();
  const state = drawnQuickLookState(props);
  const account = state?.data ?? null;
  const bucket = props.subject.kind === "paimonBucket";
  // The two controls above the picture, owned here rather than by it: the ⓘ in
  // the card's header states what 1× is for the choice on screen, and it can
  // only state that choice if the choice sits above both of them (Phase 11).
  const [metric, setMetric] = useState<QuickLookMetric>("bytes");
  const [span, setSpan] = useState<QuickLookSpan>("4x");
  const baseCoverage = cardCoverage(state, t, formats);
  const drawable = account?.coverage.kind === "complete";
  // A narrowed account with NO rows still crosses: the columns the filter keeps
  // are an axis, and the picture draws the controls row, the head row, the
  // no-match line where the rows would be and the column totals — so the filter
  // input is one element across the match / no-match / cleared transitions
  // rather than a control that remounts under the reader's caret (Phase 13,
  // F2). An unfiltered subject with no rows has nothing to cross at all and
  // keeps its own sentence.
  const crossable = drawable
    && account !== null
    && account.columns.length > 0
    && (account.rows.length > 0 || account.rowFilter !== undefined);
  // The target's own lineage, which is a reading even when the matrix is not:
  // an account the Open budget cut retains its ribbon natively, and a card that
  // gated the whole body on a complete crossing never drew it (Phase 13, V7).
  const lineage = bucket ? null : account?.ribbon ?? null;
  const body = account !== null && (drawable || (lineage !== null && lineage.length > 0));
  const window = account && bucket ? paimonBucketFileWindow(account, props.filePage) : null;
  // The more detailed reading owns coverage: complete level totals must not
  // make a partial, absent or still-loading file window claim complete detail.
  const coverage: AccountCoverage = bucket && crossable
    ? bucketCoverage({
        pendingHere: props.subject.kind === "paimonBucket"
          && windowIsThisBucket(props.pendingFilePage, props.subject.bucketCoordinateReference),
        error: props.filesError,
        window,
        settled: baseCoverage,
        notLoaded: t("paimon.picture.windowNotLoaded"),
      })
    : baseCoverage;
  const folded = account !== null
    && [...account.rows, ...account.columns].some((head) => head.folded !== null);
  const expansionFailure = props.all?.error
    ?? (props.all?.data?.coverage.kind === "notRetained"
      ? t("quickLook.reasonNotRetained", {
          axis: props.all.data.coverage.axis,
          attempted: formats.number(props.all.data.coverage.attempted),
          limit: formats.number(props.all.data.coverage.limit),
        })
      : null);
  // How to read the picture, one gesture away from it (Phase 11). Both pictures
  // now lead with the shared guide — a bucket's level margin is drawn on the
  // same even share and the same ramp, so what 1× is has to be stated there
  // too (Phase 13) — and each appends what only it states: the matrix its
  // account-wide scale and its uncoloured level count, a bucket the basis of
  // its file bars. Neither spends scarce vertical space ahead of the first cell
  // or file card.
  const info = useMemo(
    () => (crossable && account !== null
      ? paimonPictureInfo(account, metric, span, t, formats)
      : null),
    [crossable, account, metric, span, t, formats],
  );

  return (
    <AccountCard
      id="quick-look"
      icon="evidence"
      tone="data"
      wide
      bodyKind="picture"
      title={t(bucket ? "paimon.picture.lsm" : "paimon.picture.revisionStructure")}
      // A card with no picture answers a different question, exactly as the
      // shared card does (Phase 13, V7): "why is there no picture" is what a
      // reader in front of a stated reason is actually asking. A read still in
      // flight keeps the picture's own question, so the footer does not flicker
      // between the two while the account lands.
      question={t(crossable || coverage.kind === "pending"
        ? (bucket ? "paimon.picture.lsmQuestion" : "paimon.picture.question")
        : "quickLook.questionAbsent")}
      coverage={coverage}
      provenance="accountDerived"
      actions={info === null && !props.metadataPending ? undefined : <>
        {props.metadataPending && <span className="loading-label" role="status">
          <Spinner />{t("paimon.picture.openingMetadata")}
        </span>}
        {info !== null && <QuickLookInfo paragraphs={info} />}
      </>}
    >
      {body && account && (
        <div className="paimon-picture">
          {!crossable
            ? (
              // The lineage above the stated reason, and the filter beside it:
              // a card that holds a revision's metadata but no crossing still
              // says what it holds, and a reader who narrowed a picture the
              // arena could not draw can still widen it again (Phase 13, V5 and
              // V7). The reason itself is the coverage chip in the header for a
              // refused or unavailable account, and this line for a complete
              // one with nothing to cross at all — a revision with no active
              // data file. A narrowed account that matched nothing is NOT here:
              // it draws the picture, and its own sentence sits where the rows
              // would be.
              <PaimonRevisionMap
                ribbon={lineage}
                hoverKey={props.hoverKey}
                pinnedKey={null}
                pointer={IDLE_POINTER}
                total={null}
                metadataDestinations={props.metadataDestinations}
                onOpenMetadata={props.onOpenMetadata}
              >
                {props.onRowFilter !== undefined && (
                  <div className="quick-look-controls">
                    <PaimonPartitionFilter
                      value={props.rowFilter ?? ""}
                      onChange={props.onRowFilter}
                    />
                  </div>
                )}
                {drawable && (
                  <p className="paimon-picture-empty" role="status">
                    {t("paimon.picture.empty")}
                  </p>
                )}
              </PaimonRevisionMap>
            )
            : bucket
              ? (
                <PaimonBucketLsm
                  account={account}
                  filePage={props.filePage}
                  filesPending={props.subject.kind === "paimonBucket"
                    && windowIsThisBucket(
                      props.pendingFilePage,
                      props.subject.bucketCoordinateReference,
                    )}
                  filesError={props.filesError}
                  hoverKey={props.hoverKey}
                  metric={metric}
                  onMetric={setMetric}
                  span={span}
                  onSpan={setSpan}
                  onFilePage={props.onFilePage}
                  onDrill={props.onDrill}
                  canDrill={props.canDrill}
                  onHover={props.onHover}
                />
              )
              : (
                <PaimonBucketMatrix
                  account={account}
                  rowFilter={props.rowFilter}
                  onRowFilter={props.onRowFilter}
                  // The two accounts themselves rather than a `revealsAll`
                  // boolean: the shared picture reads the fold off them, and a
                  // second answer computed here is a second answer to drift
                  // from (Phase 13).
                  folded={props.folded?.data ?? null}
                  all={props.all}
                  expanded={props.expanded}
                  ribbon={account.ribbon}
                  metric={metric}
                  onMetric={setMetric}
                  span={span}
                  onSpan={setSpan}
                  hoverKey={props.hoverKey}
                  onHover={props.onHover}
                  onDrill={props.onDrill}
                  canDrill={props.canDrill}
                  metadataDestinations={props.metadataDestinations}
                  onOpenMetadata={props.onOpenMetadata}
                  identityLabel={props.identityLabel}
                  onExpand={props.onExpand}
                />
              )}
          {folded && (
            <div className="paimon-picture-expand">
              <span>{t("paimon.picture.folded")}</span>
              <button type="button" disabled={props.all?.loading} onClick={props.onExpand}>
                {props.all?.loading && <Spinner />}
                {t(bucket ? "paimon.picture.showAllLevels" : "paimon.picture.showAll")}
              </button>
            </div>
          )}
          {expansionFailure && (
            <p className="paimon-picture-empty" role="status">{expansionFailure}</p>
          )}
          {account.notes.length > 0 && (
            <p className="paimon-picture-notes">{account.notes.join(" ")}</p>
          )}
        </div>
      )}
    </AccountCard>
  );
}
if (BUILD_FORMAT_PAIMON) PaimonQuickLookCard.accountBody = QuickLookCard.accountBody;

/**
 * How to read the picture on screen, as the card's ⓘ states it.
 *
 * Pure and exported for the same reason `quickLookInfoParagraphs` is: the
 * popover renders nothing until it is opened, so the only way to check what a
 * card says about itself is to compose the sentences the same way it does.
 *
 * Both pictures lead with the shared guide. A bucket's level margin is drawn on
 * the same even share, the same ramp and the same two controls as the matrix,
 * so what 1× is has to be stated for it too (Phase 13); each then appends what
 * only it states — the matrix that its scale spans the whole account and that
 * its level count is never coloured, a bucket what its file bars are shares of.
 */
export function paimonPictureInfo(
  account: QuickLookAccount,
  metric: QuickLookMetric,
  span: QuickLookSpan,
  t: QuickLookTranslate,
  formats: Formatters,
): string[] {
  const shared = quickLookInfoParagraphs(account, metric, span, t, formats);
  if (account.subject.kind === "paimonBucket") return [...shared, t("paimon.picture.lsmBasis")];
  return [
    ...shared,
    // Paimon's own sentence for the one scale, EXCEPT on a narrowed subject:
    // the shared guide states it there against the target the scale is of, and
    // two sentences saying one thing is how a reader learns to skip both
    // (Phase 13, V3).
    ...(account.scale === undefined ? [t("paimon.picture.scale")] : []),
    t("paimon.picture.levelsNotColoured"),
  ];
}

/** Whether a page request in flight is THIS bucket's own file window. */
function windowIsThisBucket(
  request: PaimonAccountPageRequest | null,
  reference: PaimonBucketCoordinateReference,
): boolean {
  return request !== null
    && request.kind === "dataFileIdentities"
    && request.parent?.kind === "bucketCoordinate"
    && request.parent.bucketCoordinateReference === reference;
}

/**
 * What the card may declare about a bucket whose levels are complete and whose
 * files are a window.
 *
 * The order is the order the reader needs: a read in flight, then a read that
 * failed, then the honest answer when the page's one slot holds someone else's
 * window — which is `unavailable` and not `pending`, because nothing is coming.
 */
function bucketCoverage({
  pendingHere,
  error,
  window,
  settled,
  notLoaded,
}: {
  pendingHere: boolean;
  error: string | null;
  window: ReturnType<typeof paimonBucketFileWindow>;
  settled: AccountCoverage;
  notLoaded: string;
}): AccountCoverage {
  if (pendingHere) return { kind: "pending" };
  if (error) return { kind: "unavailable", reason: error };
  if (window === null) return { kind: "unavailable", reason: notLoaded };
  return window.offset > 0 || window.items.length < window.total
    ? { kind: "window", offset: window.offset, limit: window.limit, total: window.total }
    : settled;
}
