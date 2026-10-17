import type { WorkspaceTabBinding } from "../types";
import { runStateIsPending } from "./runRecords";

export type RunTabBinding = Extract<WorkspaceTabBinding, { kind: "run" }>;

/** The same eligibility for the strip's bulk Close actions and Run-only actions (#657). */
export function canBulkCloseRunTab(
  tab: Pick<RunTabBinding, "pinned" | "execution" | "closing" | "closeHeld">,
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

/**
 * A menu's snapshot, in strip order. A context menu supplies its one Pane's
 * Tabs; a Session menu supplies that Session's Tabs across Panes and windows.
 * The owner rechecks eligibility when closing each returned Tab.
 */
export function runTabCloseTargets(
  tabs: readonly WorkspaceTabBinding[],
  selection: RunTabCloseSelection,
): readonly RunTabBinding[] {
  let sessionId: string;
  let candidates = tabs;
  if (selection.kind === "other" || selection.kind === "right") {
    const index = tabs.findIndex((tab) => tab.tabId === selection.tabId);
    const anchor = tabs[index];
    if (anchor?.kind !== "run") return [];
    sessionId = anchor.sessionId;
    candidates = selection.kind === "right"
      ? tabs.slice(index + 1)
      : tabs.filter((tab) => tab.tabId !== anchor.tabId);
  } else {
    sessionId = selection.sessionId;
  }
  return candidates.filter((tab): tab is RunTabBinding => (
    tab.kind === "run" && tab.sessionId === sessionId && canBulkCloseRunTab(tab)
    && (selection.kind !== "failedCanceled" || tab.execution.state === "failed" || tab.execution.state === "canceled")
  ));
}
