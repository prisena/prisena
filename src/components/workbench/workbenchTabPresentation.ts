import { useI18n } from "../../i18n";
import { openingTargetLabel } from "../../workbench/openAttemptPresentation";
import type { WorkspaceTabBinding } from "../../types";

type Translate = ReturnType<typeof useI18n>["t"];

/**
 * A generation Tab is titled by the folder it creates: that name is the one
 * thing the reader chose, and it is what they will look for in Finder.
 */
export function workbenchTabTitle(
  tab: WorkspaceTabBinding,
  t: Translate,
): string {
  if (tab.kind === "opening") return tab.target.sourceName ?? t(openingTargetLabel(tab.target));
  if (tab.kind === "generation") return tab.snapshot.directoryName;
  return tab.kind === "file"
    ? tab.sourceName
    : t("workspace.runTabTitle", { runId: runDisplayId(tab.runId) });
}

function runDisplayId(runId: string): string {
  return runId.replace(/^run\s*[·:#-]?\s*/i, "") || runId;
}
