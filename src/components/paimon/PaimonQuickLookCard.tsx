import { useMemo, useState } from "react";
import { useI18n } from "../../i18n";
import type {
  PaimonAccountPage,
  PaimonAccountPageRequest,
  PaimonBucketCoordinateReference,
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
} from "../quicklook/quickLookModel";
import { PaimonBucketLsm } from "./PaimonBucketLsm";
import { PaimonBucketMatrix } from "./PaimonBucketMatrix";
import { paimonBucketFileWindow } from "./paimonLsmModel";

export interface PaimonQuickLookCardProps extends Omit<QuickLookCardProps, "onDrill"> {
  subject: QuickLookSubject;
  onDrill(identity: QuickLookIdentity, partitionLabel?: string): void;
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
  onFilePage(offset: number): void;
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
  const crossable = drawable
    && account !== null
    && account.rows.length > 0
    && account.columns.length > 0;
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
  // A folded node's click asks for the whole layer — but never after the whole
  // layer was refused by its own bounds: the strip says so, and a click could
  // not do better.
  const revealsAll = folded
    && account?.detail === "folded"
    && props.all?.data?.coverage.kind !== "notRetained";
  const expansionFailure = props.all?.error
    ?? (props.all?.data?.coverage.kind === "notRetained"
      ? t("quickLook.reasonNotRetained", {
          axis: props.all.data.coverage.axis,
          attempted: formats.number(props.all.data.coverage.attempted),
          limit: formats.number(props.all.data.coverage.limit),
        })
      : null);
  // How to read the picture, one gesture away from it (Phase 11). The matrix
  // appends the two Paimon-specific readings to the shared guide; a Bucket has
  // its own short guide to the Level-relative bars. Neither spends scarce
  // vertical space ahead of the first cell or file card.
  const info = useMemo(
    () => (crossable && account !== null
      ? bucket
        ? [t("paimon.picture.lsmBasis")]
        : [
          ...quickLookInfoParagraphs(account, metric, span, t, formats),
          t("paimon.picture.scale"),
          t("paimon.picture.levelsNotColoured"),
        ]
      : null),
    [crossable, account, bucket, metric, span, t, formats],
  );

  return (
    <AccountCard
      id="quick-look"
      icon="evidence"
      tone="data"
      wide
      bodyKind="picture"
      title={t(bucket ? "paimon.picture.lsm" : "paimon.picture.revisionStructure")}
      question={t(bucket ? "paimon.picture.lsmQuestion" : "paimon.picture.question")}
      coverage={coverage}
      provenance="accountDerived"
      actions={info === null && !props.metadataPending ? undefined : <>
        {props.metadataPending && <span className="loading-label" role="status">
          <Spinner />{t("paimon.picture.openingMetadata")}
        </span>}
        {info !== null && <QuickLookInfo paragraphs={info} />}
      </>}
    >
      {drawable && account && (
        <div className="paimon-picture">
          {!crossable
            ? <p className="paimon-picture-empty">{t("paimon.picture.empty")}</p>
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
                  onFilePage={props.onFilePage}
                  onDrill={props.onDrill}
                  onHover={props.onHover}
                />
              )
              : (
                <PaimonBucketMatrix
                  account={account}
                  ribbon={account.ribbon}
                  metric={metric}
                  onMetric={setMetric}
                  span={span}
                  onSpan={setSpan}
                  hoverKey={props.hoverKey}
                  onHover={props.onHover}
                  onDrill={props.onDrill}
                  metadataDestinations={props.metadataDestinations}
                  onOpenMetadata={props.onOpenMetadata}
                  identityLabel={props.identityLabel}
                  revealsAll={Boolean(revealsAll)}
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
PaimonQuickLookCard.accountBody = QuickLookCard.accountBody;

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
