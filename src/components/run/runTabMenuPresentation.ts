import type { MessageKey } from "../../i18n";
import type { WorkspaceTabBinding } from "../../types";
import { runOrdinalName } from "../../workbench/runDisplayName";
import { runStateIsPending } from "../../workbench/runRecords";

/** The queued, running or pinned Runs a batch action leaves in its scope. */
export function runTabsKeptTitle(
  tabs: readonly WorkspaceTabBinding[],
  t: (key: MessageKey, params?: Record<string, string | number>) => string,
): string | undefined {
  const kept = tabs.flatMap((tab) => tab.kind === "run" && (tab.pinned || runStateIsPending(tab.execution.state))
    ? [runOrdinalName(tab.displayOrdinal, t)] : []);
  return kept.length > 0 ? t("run.bulkCloseKept", { names: kept.join(", ") }) : undefined;
}
