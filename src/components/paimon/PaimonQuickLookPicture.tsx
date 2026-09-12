import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { quickLookKey } from "../../api/quickLookDecode";
import { useI18n } from "../../i18n";
import type {
  InspectionRoute,
  InspectorUiState,
  PaimonInspectorActions,
  PaimonInspectorData,
} from "../../types";
import { drawnQuickLookState, QuickLookCard } from "../quicklook/QuickLookCard";
import { PaimonQuickLookCard } from "./PaimonQuickLookCard";
import { quickLookMountRequest } from "../quicklook/quickLookModel";
import {
  paimonIdentityLabel,
  paimonQuickLookDestination,
  paimonQuickLookMetadataLinks,
  paimonQuickLookSubject,
  type PaimonQuickLookMetadataLink,
} from "./quickLookPaimon";
import { paimonAccountPageFailureForCollection } from "../../workbench/paimonCurrentRevisionState";
import { inspectionRouteKey, paimonAccountRequestForRoute } from "../../workbench/inspectionRoute";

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
  const [openingMetadata, setOpeningMetadata] = useState<string | null>(null);
  const metadataRequestId = useRef(0);
  const routeKey = inspectionRouteKey(route);
  useEffect(() => {
    setOpeningMetadata(null);
    return () => { metadataRequestId.current += 1; };
  }, [routeKey]);

  const asked = route.root === "file" && route.file.kind === "paimonTable"
    ? paimonQuickLookSubject(route.file.page)
    : null;
  // A member data file's picture is Parquet's, and the Parquet host that draws
  // the member's levels already composes it under the member's own key.
  const subject = asked === null || asked.fileReference !== undefined
    ? null
    : asked.subject;
  // The folded account's key is the subject's key: it is what the Route asks
  // for, what the Tab remembers a choice against, and what every page looks up.
  const foldedKey = subject === null ? null : quickLookKey({ subject, detail: "folded" });
  const allKey = subject === null ? null : quickLookKey({ subject, detail: "all" });
  const expanded = foldedKey !== null && ui.quickLookExpanded.includes(foldedKey);
  // The one Route the Session IO never saw is the Route a Session was already
  // open on when this workbench mounted, so an entry that is still absent once
  // the page is on screen is asked for here. The `all` account is asked for on
  // the same terms and for a second reason: the Route never asks for it at all,
  // so a page returned to with the Tab's choice still remembered has to. Asking
  // is idempotent for the Session's life, which is what lets a page ask on
  // mount without ever asking twice.
  const owedFolded = foldedKey === null
    ? null
    : quickLookMountRequest(subject, "folded", data.quickLook[foldedKey]);
  const owedAll = allKey === null || !expanded
    ? null
    : quickLookMountRequest(subject, "all", data.quickLook[allKey]);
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
  const metadataDestinations = useMemo(() => new Map(
    [...metadataLinks]
      .filter(([, link]) => link.route !== null || link.reveal !== undefined)
      .map(([key, link]): [string, string | null] => [key,
        link.collection === undefined ? null : t("paimon.picture.browseMetadata", {
          collection: t(link.collection === "manifestOccurrences"
            ? "paimon.manifestOccurrencesTitle" : "paimon.tableIndexesTitle"),
        }),
      ]),
  ), [metadataLinks, t]);

  if (subject === null || foldedKey === null || allKey === null) return null;
  const props = {
    folded,
    all,
    expanded,
    onExpand: () => {
      actions.expandQuickLook(foldedKey);
      void actions.loadQuickLook({ subject, detail: "all" });
    },
    hoverKey: ui.quickLookHover,
    onHover: actions.setQuickLookHover,
    onDrill: (identity: Parameters<typeof paimonQuickLookDestination>[0], partitionLabel?: string) => {
      const destination = paimonQuickLookDestination(identity, route, partitionLabel);
      if (destination === null) return;
      if (destination.kind === "route") onNavigate(destination.route);
      else void actions.revealDataFileIdentity(destination.dataFileIdentityReference, destination.revealPath);
    },
    identityLabel: (identity: Parameters<typeof paimonIdentityLabel>[0]) => paimonIdentityLabel(identity, t, formats),
  };
  if (subject.kind === "target" || subject.kind === "paimonBucket") {
    const filesError = subject.kind === "paimonBucket"
      ? paimonAccountPageFailureForCollection(
          data.sessionProjection.currentRevisionPageError,
          paimonAccountRequestForRoute(route),
        )
      : null;
    return <PaimonQuickLookCard {...props} subject={subject}
      metadataDestinations={metadataDestinations}
      metadataPending={openingMetadata !== null}
      onOpenMetadata={(key) => {
        const link = metadataLinks.get(key);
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
      onFilePage={(offset) => {
        if (subject.kind !== "paimonBucket" || page?.kind !== "dataFileIdentities"
          || page.parent?.kind !== "bucketCoordinate"
          || page.parent.bucketCoordinateReference !== subject.bucketCoordinateReference) return;
        void actions.loadCurrentRevisionPage({ kind: page.kind, parent: page.parent, offset, limit: page.limit });
      }} />;
  }
  return <QuickLookCard {...props} />;
}
