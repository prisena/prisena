import { useEffect, type ReactNode } from "react";
import { quickLookKey } from "../../api/quickLookDecode";
import type {
  QuickLookIdentity,
  QuickLookState,
  QuickLookSubject,
  SharedInspectorActions,
} from "../../types";
import { QuickLookCard } from "./QuickLookCard";
import { quickLookMountRequest } from "./quickLookModel";

/**
 * The page host for one Quick Look picture, for every format that has no
 * per-format host of its own (ADR-0087).
 *
 * A hook rather than a component because of where these pages are composed: a
 * Route view decides which of a dozen pages to render and returns early from
 * several of them, so a picture built inside those branches would be a hook
 * called conditionally. Built once at the top, it is handed to whichever page
 * places it — and the pages that place none simply drop it.
 *
 * Format-free on purpose. `usePaimonQuickLookPicture` exists beside this
 * because a data file reveals rather than navigates and its subject carries a
 * File Reference; everything else about the two is the same pair of keys, so
 * ORC, Avro and CSV share one host and the per-format knowledge stays where it
 * belongs — in the adapter that named the subject and the identity.
 *
 * It owns exactly one thing an adapter cannot: the two asks. The Route asks the
 * Session for the `folded` account; this host asks for whatever that pass never
 * saw, and for the `all` account of a subject the Tab remembers the reader
 * asked to see in full.
 */
export function useQuickLookPicture({
  subject,
  fileReference,
  quickLook,
  actions,
  expanded,
  hoverKey,
  onDrill,
  identityLabel,
}: {
  /** Which node this Route draws for, as the format's own adapter named it. */
  subject: QuickLookSubject | null;
  /**
   * The member file this Route addresses, when it addresses one. It is half of
   * every Quick Look key, so a file inside a table and a standalone file at the
   * same coordinates keep separate pictures.
   */
  fileReference?: string;
  /** The Session's accounts, keyed by `quickLookKey(request, fileReference)`. */
  quickLook: Record<string, QuickLookState>;
  actions: Pick<
    SharedInspectorActions,
    "loadQuickLook" | "expandQuickLook" | "setQuickLookHover"
  >;
  /** The Tab's picture subjects read in full, and its one hovered node. */
  expanded: readonly string[];
  hoverKey: string | null;
  /** Where a picture node goes; absent where the format opens nothing. */
  onDrill?(identity: QuickLookIdentity): void;
  identityLabel?(identity: QuickLookIdentity): string;
}): ReactNode {
  // The folded account's key is the subject's key: it is what the Route asks
  // for, what the Tab remembers a choice against, and what every page looks up.
  const foldedKey = subject === null
    ? null
    : quickLookKey({ subject, detail: "folded" }, fileReference);
  const allKey = subject === null
    ? null
    : quickLookKey({ subject, detail: "all" }, fileReference);
  const expandedHere = foldedKey !== null && expanded.includes(foldedKey);

  // The one Route the Session IO never saw is the Route a Session was already
  // open on when this workbench mounted, so an entry that is still absent once
  // the page is on screen is asked for here. The `all` account is asked for on
  // the same terms and for a second reason: the Route never asks for it at all,
  // so a page returned to with the Tab's choice still remembered has to. Asking
  // is idempotent for the Session's life, which is what lets a page ask on
  // mount without ever asking twice.
  const owedFolded = foldedKey === null
    ? null
    : quickLookMountRequest(subject, "folded", quickLook[foldedKey]);
  const owedAll = allKey === null || !expandedHere
    ? null
    : quickLookMountRequest(subject, "all", quickLook[allKey]);
  useEffect(() => {
    if (owedFolded !== null) void actions.loadQuickLook(owedFolded);
    if (owedAll !== null) void actions.loadQuickLook(owedAll);
  }, [actions, owedFolded, owedAll]);

  if (subject === null || foldedKey === null || allKey === null) return null;
  // The card itself, never wrapped: the Account Grid sorts on the body kind the
  // element declares (`QuickLookCard.accountBody`), and a card behind a wrapper
  // declares nothing — which sorts to the top of no rank and quietly lands
  // below the ledgers the picture is a reading of.
  return (
    <QuickLookCard
      folded={quickLook[foldedKey] ?? null}
      all={quickLook[allKey] ?? null}
      expanded={expandedHere}
      onExpand={() => {
        actions.expandQuickLook(foldedKey);
        void actions.loadQuickLook({ subject, detail: "all" });
      }}
      hoverKey={hoverKey}
      onHover={actions.setQuickLookHover}
      onDrill={onDrill}
      identityLabel={identityLabel}
    />
  );
}
