import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { quickLookKey } from "../../api/quickLookDecode";
import { useI18n } from "../../i18n";
import type {
  InspectionRoute,
  InspectorUiState,
  PaimonInspectorActions,
  PaimonInspectorData,
  QuickLookSubject,
} from "../../types";
import { drawnQuickLookState, QuickLookCard } from "../quicklook/QuickLookCard";
import { PaimonQuickLookCard } from "./PaimonQuickLookCard";
import {
  drawnQuickLookSubject,
  quickLookFilteredSubject,
  quickLookMountRequest,
} from "../quicklook/quickLookModel";
import {
  paimonIdentityLabel,
  paimonQuickLookDestination,
  paimonQuickLookMetadataLinks,
  paimonQuickLookSubject,
  type PaimonQuickLookMetadataLink,
} from "./quickLookPaimon";
import { paimonAccountPageFailureForCollection } from "../../workbench/paimonCurrentRevisionState";
import { inspectionRouteKey, paimonAccountRequestForRoute } from "../../workbench/inspectionRoute";
import {
  formatFileRouteIsAvailable,
  projectPaimonQuickLook,
  useAdmittedFormatFunctions,
} from "../../formats/frontend";

/**
 * How long the reader has to stop typing before the Session is asked for the
 * narrowed subject (Phase 13, V4).
 *
 * Long enough that a word typed at speed mints one projection rather than one
 * per letter, short enough that it reads as the picture answering rather than
 * as a page loading. A projection is zero-I/O, so the cost being spent here is
 * one IPC round trip and one account in the Session's capped map.
 */
const QUICK_LOOK_ROW_FILTER_DEBOUNCE_MS = 150;

/**
 * The Paimon page host for one Quick Look picture (ADR-0087).
 *
 * A hook rather than a component because of where a Paimon page is composed:
 * the Route view decides which of a dozen pages to render and returns early
 * from several of them, so a picture built inside those branches would be a
 * hook called conditionally. Built once at the top, it is handed to whichever
 * page places it — and the pages that place none simply drop it.
 *
 * The Route asks for the folded account; this host supplies a missing mount
 * request and the Tab's remembered all-account request. It also composes
 * Paimon's matrix or LSM with the same retained file window used by the page,
 * and keeps every drill on the existing route/reveal seam.
 */
export function usePaimonQuickLookPicture({
  route,
  data,
  actions,
  ui,
  onNavigate,
}: {
  route: InspectionRoute;
  data: PaimonInspectorData;
  actions: Pick<
    PaimonInspectorActions,
    | "loadQuickLook"
    | "expandQuickLook"
    | "setQuickLookHover"
    | "setQuickLookRowFilter"
    | "loadCurrentRevisionPage"
    // Where a data file cell goes. A reveal rather than a Route because only
    // the Session's bounded pages hold the File Reference that authorizes
    // reading the file, and a picture carries identities and never authority.
    | "revealDataFileIdentity"
    | "revealMetadata"
  >;
  ui: InspectorUiState;
  onNavigate(route: InspectionRoute): void;
}): ReactNode {
  const { formats, t } = useI18n();
  const admittedFormatFunctions = useAdmittedFormatFunctions();
  const [openingMetadata, setOpeningMetadata] = useState<string | null>(null);
  const metadataRequestId = useRef(0);
  const routeKey = inspectionRouteKey(route);
  useEffect(() => {
    setOpeningMetadata(null);
    return () => { metadataRequestId.current += 1; };
  }, [routeKey]);

  const paimonPage = route.root === "file" && route.file.kind === "paimonTable"
    ? route.file.page
    : null;
  const quickLookProjection = paimonPage === null
    ? null
    : projectPaimonQuickLook(admittedFormatFunctions, paimonPage);
  const quickLookAvailable = quickLookProjection?.kind === "function"
    && quickLookProjection.decision === "available";
  const routeSubject = quickLookAvailable && paimonPage !== null
    ? paimonQuickLookSubject(paimonPage)
    : null;
  // A member data file's picture is Parquet's, and the Parquet host that draws
  // the member's levels already composes it under the member's own key.
  const subject = routeSubject === null || routeSubject.fileReference !== undefined
    ? null
    : routeSubject.subject;
  // The Route's own folded key: what the Route asks for, what a filter is
  // remembered against, and what every page looks up.
  const routeKeyOfSubject = subject === null
    ? null
    : quickLookKey({ subject, detail: "folded" });
  // What the reader typed, straight from the Tab, so the input never lags a
  // keystroke — and what the Session is asked for, which is the same text once
  // the reader has stopped typing. A projection per keystroke would spend one
  // IPC call per character on an account nobody will look at.
  const filterText = routeKeyOfSubject === null
    ? ""
    : ui.quickLookRowFilter[routeKeyOfSubject] ?? "";
  const [asked, setAsked] = useState<{ key: string | null; text: string }>(
    { key: routeKeyOfSubject, text: filterText },
  );
  // A Route change is not typing: the filter a Tab already remembers for the
  // page being opened is asked for at once, and only a change to the text of
  // the page on screen waits.
  const askedFilter = asked.key === routeKeyOfSubject ? asked.text : filterText;
  useEffect(() => {
    if (askedFilter === filterText) return;
    const timer = setTimeout(
      () => setAsked({ key: routeKeyOfSubject, text: filterText }),
      QUICK_LOOK_ROW_FILTER_DEBOUNCE_MS,
    );
    return () => clearTimeout(timer);
  }, [askedFilter, filterText, routeKeyOfSubject]);

  // Which of the target's subjects is asked for, and which one is DRAWN: they
  // differ for the frame or two a narrowed projection is in flight, and the
  // rule is pure so it can be read without a DOM (Phase 13, V4).
  const wanted = subject === null
    ? null
    : quickLookFilteredSubject(subject, askedFilter);
  const drawnBefore = useRef<QuickLookSubject | null>(null);
  const drawn = subject === null
    ? null
    : drawnQuickLookSubject({
        route: subject,
        filter: askedFilter,
        accounts: data.quickLook,
        previous: drawnBefore.current,
      });
  drawnBefore.current = drawn?.subject ?? null;
  const foldedKey = drawn?.foldedKey ?? null;
  const allKey = drawn?.allKey ?? null;
  const expanded = foldedKey !== null && ui.quickLookExpanded.includes(foldedKey);
  // The one Route the Session IO never saw is the Route a Session was already
  // open on when this workbench mounted, so an entry that is still absent once
  // the page is on screen is asked for here. A narrowed subject is asked for
  // here too and only here: the Route knows nothing about it. The `all` account
  // is asked for on the same terms and for a second reason: the Route never
  // asks for it at all, so a page returned to with the Tab's choice still
  // remembered has to. Asking is idempotent for the Session's life, which is
  // what lets a page ask on mount without ever asking twice.
  const askedFoldedKey = wanted === null
    ? null
    : quickLookKey({ subject: wanted, detail: "folded" });
  const askedAllKey = wanted === null
    ? null
    : quickLookKey({ subject: wanted, detail: "all" });
  const owedFolded = wanted === null || askedFoldedKey === null
    ? null
    : quickLookMountRequest(wanted, "folded", data.quickLook[askedFoldedKey]);
  // The `all` state of whichever subject the reader asked for in full. A
  // narrowed subject has its own remembered ask, so the two never borrow each
  // other's (ADR-0087's two-state rule, per subject).
  const owedAll = wanted === null
    || askedAllKey === null
    || askedFoldedKey === null
    || !ui.quickLookExpanded.includes(askedFoldedKey)
    ? null
    : quickLookMountRequest(wanted, "all", data.quickLook[askedAllKey]);
  useEffect(() => {
    if (owedFolded !== null) void actions.loadQuickLook(owedFolded);
    if (owedAll !== null) void actions.loadQuickLook(owedAll);
  }, [actions, owedFolded, owedAll]);

  const folded = foldedKey === null ? null : data.quickLook[foldedKey] ?? null;
  const all = allKey === null ? null : data.quickLook[allKey] ?? null;
  const drawnAccount = drawnQuickLookState({ folded, all, expanded })?.data ?? null;
  const page = data.sessionProjection.currentRevisionPage;
  const outlinePages = data.sessionProjection.outlineAccountPages;
  const metadataLinks = useMemo(() => drawnAccount === null
    ? new Map<string, PaimonQuickLookMetadataLink>()
    : paimonQuickLookMetadataLinks(drawnAccount, [
      ...(page === null ? [] : [page]),
      ...Object.values(outlinePages ?? {}),
    ]), [drawnAccount, page, outlinePages]);
  const membershipAvailable = admittedFormatFunctions
    .decision("paimon.membership").decision === "available";
  const availableMetadataLinks = useMemo(() => new Map(
    [...metadataLinks].filter(([, link]) => {
      if (link.route?.root === "file") {
        return formatFileRouteIsAvailable(admittedFormatFunctions, link.route.file);
      }
      if (link.reveal?.kind === "manifestOccurrence") {
        return admittedFormatFunctions
          .decision("paimon.manifests").decision === "available";
      }
      if (link.reveal?.kind === "indexEntry") {
        return admittedFormatFunctions
          .decision("paimon.indexes").decision === "available";
      }
      return false;
    }),
  ), [admittedFormatFunctions, metadataLinks]);
  const metadataDestinations = useMemo(() => new Map(
    [...availableMetadataLinks]
      .filter(([, link]) => link.route !== null || link.reveal !== undefined)
      .map(([key, link]): [string, string | null] => [key,
        link.collection === undefined ? null : t("paimon.picture.browseMetadata", {
          collection: t(link.collection === "manifestOccurrences"
            ? "paimon.manifestOccurrencesTitle" : "paimon.tableIndexesTitle"),
        }),
      ]),
  ), [availableMetadataLinks, t]);

  if (
    subject === null
    || drawn === null
    || foldedKey === null
    || allKey === null
    || routeKeyOfSubject === null
  ) return null;
  // Every gesture acts on the subject DRAWN, not on the Route's: a reader who
  // asks a narrowed picture for the whole of it gets all the rows that matched,
  // and the Tab remembers that ask under that subject's own key.
  const drawnSubject = drawn.subject;
  const canOpenIdentity = (
    identity: Parameters<typeof paimonQuickLookDestination>[0],
  ): boolean => {
    const destination = paimonQuickLookDestination(identity, route);
    if (destination === null) return false;
    if (destination.kind === "reveal") return membershipAvailable;
    return destination.route.root !== "file"
      || formatFileRouteIsAvailable(admittedFormatFunctions, destination.route.file);
  };
  const props = {
    folded,
    all,
    expanded,
    onExpand: () => {
      actions.expandQuickLook(foldedKey);
      void actions.loadQuickLook({ subject: drawnSubject, detail: "all" });
    },
    hoverKey: ui.quickLookHover,
    onHover: actions.setQuickLookHover,
    onDrill: (identity: Parameters<typeof paimonQuickLookDestination>[0], partitionLabel?: string) => {
      const destination = paimonQuickLookDestination(identity, route, partitionLabel);
      if (destination === null) return;
      if (destination.kind === "route") {
        if (
          destination.route.root !== "file"
          || formatFileRouteIsAvailable(admittedFormatFunctions, destination.route.file)
        ) onNavigate(destination.route);
      } else if (membershipAvailable) {
        void actions.revealDataFileIdentity(
          destination.dataFileIdentityReference,
          destination.revealPath,
        );
      }
    },
    canDrill: canOpenIdentity,
    identityLabel: (identity: Parameters<typeof paimonIdentityLabel>[0]) => paimonIdentityLabel(identity, t, formats),
  };
  if (subject.kind === "target" || subject.kind === "paimonBucket") {
    const filesError = subject.kind === "paimonBucket"
      ? paimonAccountPageFailureForCollection(
          data.sessionProjection.currentRevisionPageError,
          paimonAccountRequestForRoute(route),
        )
      : null;
    return <PaimonQuickLookCard {...props} subject={drawnSubject}
      // The input draws from the Tab at once and the Session is asked for the
      // subject it names once the reader stops typing (Phase 13, V4). Only a
      // target has rows to narrow; a bucket's card is handed neither.
      rowFilter={subject.kind === "target" ? filterText : undefined}
      onRowFilter={subject.kind === "target"
        ? (text) => actions.setQuickLookRowFilter(routeKeyOfSubject, text)
        : undefined}
      metadataDestinations={metadataDestinations}
      metadataPending={openingMetadata !== null}
      onOpenMetadata={(key) => {
        const link = availableMetadataLinks.get(key);
        if (!link) return false;
        if (link.route) {
          onNavigate(link.route);
          return true;
        }
        if (!link.reveal) return false;
        if (openingMetadata === key) return true;
        const requestId = ++metadataRequestId.current;
        setOpeningMetadata(key);
        const settled = () => {
          if (metadataRequestId.current === requestId) setOpeningMetadata(null);
        };
        // The action owns stale navigation and safe errors. This local reading
        // only indicates that the explicit click is resolving its destination.
        void actions.revealMetadata(link.reveal).then(settled, settled);
        return true;
      }}
      filePage={page}
      // The REQUEST, not a boolean. The Current Revision slot is one per
      // Session and every collection on the page moves it, so "something is in
      // flight" told a bucket picture nothing about its own window — and a
      // picture that claimed `pending` for a read that was never for it showed
      // a coverage chip no window would ever answer (ADR-0128, Phase 12).
      pendingFilePage={data.sessionProjection.currentRevisionPagePending?.request ?? null}
      filesError={filesError}
      onFilePage={membershipAvailable ? (offset) => {
        if (subject.kind !== "paimonBucket" || page?.kind !== "dataFileIdentities"
          || page.parent?.kind !== "bucketCoordinate"
          || page.parent.bucketCoordinateReference !== subject.bucketCoordinateReference) return;
        void actions.loadCurrentRevisionPage({ kind: page.kind, parent: page.parent, offset, limit: page.limit });
      } : undefined} />;
  }
  return <QuickLookCard {...props} />;
}
