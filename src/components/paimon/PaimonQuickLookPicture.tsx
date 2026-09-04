import { useEffect, type ReactNode } from "react";
import { quickLookKey } from "../../api/quickLookDecode";
import { useI18n } from "../../i18n";
import type {
  InspectionRoute,
  InspectorUiState,
  PaimonInspectorActions,
  PaimonInspectorData,
} from "../../types";
import { QuickLookCard } from "../quicklook/QuickLookCard";
import { quickLookMountRequest } from "../quicklook/quickLookModel";
import {
  paimonIdentityLabel,
  paimonQuickLookDestination,
  paimonQuickLookSubject,
} from "./quickLookPaimon";

/**
 * The Paimon page host for one Quick Look picture (ADR-0087).
 *
 * A hook rather than a component because of where a Paimon page is composed:
 * the Route view decides which of a dozen pages to render and returns early
 * from several of them, so a picture built inside those branches would be a
 * hook called conditionally. Built once at the top, it is handed to whichever
 * page places it — and the pages that place none simply drop it.
 *
 * It owns exactly one thing the adapter cannot: the two asks. The Route asks
 * the Session for the `folded` account; this host asks for whatever that pass
 * never saw, and for the `all` account of a subject the Tab remembers the
 * reader asked to see in full.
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
    // Where a data file cell goes. A reveal rather than a Route because only
    // the Session's bounded pages hold the File Reference that authorizes
    // reading the file, and a picture carries identities and never authority.
    | "revealDataFileIdentity"
  >;
  ui: InspectorUiState;
  onNavigate(route: InspectionRoute): void;
}): ReactNode {
  const { formats, t } = useI18n();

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

  if (subject === null || foldedKey === null || allKey === null) return null;
  return (
    <QuickLookCard
      folded={data.quickLook[foldedKey] ?? null}
      all={data.quickLook[allKey] ?? null}
      expanded={expanded}
      onExpand={() => {
        actions.expandQuickLook(foldedKey);
        void actions.loadQuickLook({ subject, detail: "all" });
      }}
      hoverKey={ui.quickLookHover}
      onHover={actions.setQuickLookHover}
      onDrill={(identity) => {
        const destination = paimonQuickLookDestination(identity, route);
        if (destination === null) return;
        if (destination.kind === "route") {
          onNavigate(destination.route);
          return;
        }
        void actions.revealDataFileIdentity(
          destination.dataFileIdentityReference,
          destination.revealPath,
        );
      }}
      identityLabel={(identity) => paimonIdentityLabel(identity, t, formats)}
    />
  );
}
