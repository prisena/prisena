import { useI18n } from "../../i18n";
import type { InspectionTabBinding } from "../../types";

type Translate = ReturnType<typeof useI18n>["t"];

export function workbenchTabTitle(
  tab: InspectionTabBinding,
  t: Translate,
): string {
  return tab.kind === "file"
    ? tab.sourceName
    : t("workspace.runTabTitle", { runId: runDisplayId(tab.runId) });
}

function runDisplayId(runId: string): string {
  return runId.replace(/^run\s*[·:#-]?\s*/i, "") || runId;
}
