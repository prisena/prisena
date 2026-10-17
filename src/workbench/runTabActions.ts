import type { RunTabCloseCandidate, WorkspaceTabBinding } from "../types";
import { runStateIsPending } from "./runRecords";

/**
 * The one set of batch-close rules for Run Tabs (#657): which Run Tabs an
 * action addresses, which of them it may close, and which it leaves open.
 * A Run Tab's context menu applies them to its Pane's Tab bindings and the
 * editor's Runs menu to its Session's `openRunTabs`; the owner rechecks each
 * chosen Tab against the live Workspace when it closes it.
 */

export type RunTabBinding = Extract<WorkspaceTabBinding, { kind: "run" }>;

/** The same eligibility for the strip's bulk Close actions and Run-only actions (#657). */
export function canBulkCloseRunTab(
  tab: Pick<RunTabCloseCandidate, "pinned" | "execution" | "closing" | "closeHeld">,
): boolean {
  return !tab.closing && !tab.closeHeld && !tab.pinned && !runStateIsPending(tab.execution.state);
}

/** A Tab's own Close may ask to cancel a Run; a bulk Close always leaves it and pinned Runs. */
export function canBulkCloseTab(tab: WorkspaceTabBinding): boolean {
  if (tab.kind === "run") return canBulkCloseRunTab(tab);
  if (tab.closing) return false;
  if (tab.kind === "file") return !tab.closeHeld;
  if (tab.kind === "opening") return tab.failure !== null || tab.cancellable;
  return true;
}

export type RunTabCloseSelection =
  | { readonly kind: "other"; readonly tabId: string }
  | { readonly kind: "right"; readonly tabId: string }
  | { readonly kind: "failedCanceled"; readonly sessionId: string }
  | { readonly kind: "all"; readonly sessionId: string };

function isRunTab<T extends { readonly kind: string }>(tab: T): tab is T & RunTabCloseCandidate {
  return tab.kind === "run";
}

/**
 * The Run Tabs one batch action addresses, in the order given, whether or not
 * it may close them now: the anchor's Session's other Run Tabs, or those to
 * its right, for a Run Tab's menu over its one Pane; the Session's failed and
 * canceled, or all, Run Tabs for the Session's Runs menu across its Panes and
 * Editor Windows. Another Session's Run Tabs are never in scope.
 */
export function runTabCloseScope<T extends { readonly kind: string; readonly tabId: string }>(
  tabs: readonly T[],
  selection: RunTabCloseSelection,
): readonly (T & RunTabCloseCandidate)[] {
  let sessionId: string;
  let candidates = tabs;
  if (selection.kind === "other" || selection.kind === "right") {
    const index = tabs.findIndex((tab) => tab.tabId === selection.tabId);
    const anchor = tabs[index];
    if (anchor === undefined || !isRunTab(anchor)) return [];
    sessionId = anchor.sessionId;
    candidates = selection.kind === "right"
      ? tabs.slice(index + 1)
      : tabs.filter((tab) => tab.tabId !== anchor.tabId);
  } else {
    sessionId = selection.sessionId;
  }
  return candidates.filter((tab): tab is T & RunTabCloseCandidate => (
    isRunTab(tab) && tab.sessionId === sessionId
    && (selection.kind !== "failedCanceled" || tab.execution.state === "failed" || tab.execution.state === "canceled")
  ));
}

/**
 * A menu's snapshot of what one batch action closes, in strip order: its
 * scope less the Runs a batch close leaves. The owner rechecks eligibility
 * when closing each returned Tab (`closeRunTabsInTurn`).
 */
export function runTabCloseTargets<T extends { readonly kind: string; readonly tabId: string }>(
  tabs: readonly T[],
  selection: RunTabCloseSelection,
): readonly (T & RunTabCloseCandidate)[] {
  return runTabCloseScope(tabs, selection).filter(canBulkCloseRunTab);
}

/**
 * The Run Tabs among `tabs` that a batch close leaves open (#657 D2): queued,
 * running and pinned ones, and one held while its Session's last Query
 * settles. A Tab whose Session is already closing is not left open, so it is
 * not named. Every batch action's hover and description name exactly these,
 * from its own scope — a Run Tab's menu and the Runs menu alike.
 */
export function runTabsLeftOpen<T extends { readonly kind: string }>(
  tabs: readonly T[],
): readonly (T & RunTabCloseCandidate)[] {
  return tabs.filter((tab): tab is T & RunTabCloseCandidate => (
    isRunTab(tab) && !tab.closing && !canBulkCloseRunTab(tab)
  ));
}
