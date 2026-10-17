import { useI18n } from "../../i18n";
import type { InspectionSessionBinding } from "../../types";
import type { InspectionNavigationLabels } from "./inspectionNavigationModel";
import { RUN_PART_LABELS, RUN_VIEW_LABELS, runOrdinalName } from "../../workbench/runDisplayName";
import { workbenchTabTitle } from "./workbenchTabPresentation";

type Translate = ReturnType<typeof useI18n>["t"];

export function inspectionNavigationLabels(
  session: InspectionSessionBinding,
  t: Translate,
): InspectionNavigationLabels {
  return {
    ariaLabel: t("workspace.outlineAria", {
      name: workbenchTabTitle(session.tab, t),
    }),
    revision: t("workspace.rootRevision"),
    query: t("workspace.rootQuery"),
    // The Run as its page names it: its number, not its SQL.
    run: session.tab.kind === "run"
      ? runOrdinalName(session.tab.displayOrdinal, t)
      : t("workspace.rootRun"),
    runResults: t(RUN_VIEW_LABELS.results),
    runRows: t(RUN_PART_LABELS.rows),
    runBatches: t(RUN_PART_LABELS.batches),
    runPlan: t(RUN_VIEW_LABELS.plan),
    runProfile: t(RUN_VIEW_LABELS.profile),
    runOperators: t(RUN_PART_LABELS.operators),
    runObservations: t(RUN_PART_LABELS.observations),
    loading: t("document.outlineLoading"),
    loadMore: t("document.outlineMore"),
    loadMoreAria: (label) => t("document.outlineMoreAria", { label }),
    listFailed: (label, error) => t("document.outlineFailed", { label, error }),
    truncated: t("document.outlineTruncated"),
    counted: (label, count) => t("workspace.outlineCounted", { label, count }),
  };
}
