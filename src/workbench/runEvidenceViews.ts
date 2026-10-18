import type { InspectionSessionBinding, RunView } from "../types";
import { RUN_VIEWS } from "./runPages";

/**
 * A Run page's three evidence views (ADR-0182 decision 2), as ⌘1, ⌘2 and ⌘3
 * and the Query menu's Results, Plan and Profile name them (#658 Q3).
 */
export type RunEvidenceView = RunView;

export const RUN_EVIDENCE_VIEWS: readonly RunEvidenceView[] = RUN_VIEWS;

/** What a view reads of its Run Tab: the whole binding but its actions. */
export type RunEvidenceViewSession = Omit<InspectionSessionBinding, "actions">;

/**
 * The one place a key or menu entry meets a Run page's views: the keys and
 * the Query menu ask only `runEvidenceViewAvailable` and carry a choice out
 * through `selectRunEvidenceView`, the page's evidence Tabs and the Outline's
 * view rows take the same `selectRunView`.
 *
 * A Run page whose Run delivered Results or Run Evidence offers all three
 * views, each stating what it has or why it has nothing (ADR-0182 decision
 * 5): a failed or canceled Run that left evidence offers its Plan and
 * Profile, and its Results say it has no rows (#656 scenario 10). A queued
 * or running Run's page, and one that left nothing, offer none.
 */
export function runEvidenceViewAvailable(session: RunEvidenceViewSession, _view: RunEvidenceView): boolean {
  if (session.tab.kind !== "run" || session.route.root !== "run") return false;
  return session.runAddresses?.delivered === true;
}

/** Show one view on its Run page, as choosing its evidence Tab does; `false` when the page has none. */
export function selectRunEvidenceView(
  session: RunEvidenceViewSession,
  view: RunEvidenceView,
  selectRunView: (tabId: string, view: RunView) => boolean,
): boolean {
  if (!runEvidenceViewAvailable(session, view)) return false;
  return selectRunView(session.tab.tabId, view);
}
