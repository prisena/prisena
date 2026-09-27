import { useI18n } from "../../i18n";
import type { InspectionSessionBinding } from "../../types";
import type { InspectionNavigationLabels } from "./inspectionNavigationModel";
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
    run: t("workspace.rootRun"),
    runSummary: t("workspace.outlineRunSummary"),
    plans: t("nav.plans"),
    arrow: t("nav.arrow"),
    loading: t("document.outlineLoading"),
    loadMore: t("document.outlineMore"),
    loadMoreAria: (label) => t("document.outlineMoreAria", { label }),
    listFailed: (label, error) => t("document.outlineFailed", { label, error }),
    truncated: t("document.outlineTruncated"),
    counted: (label, count) => t("workspace.outlineCounted", { label, count }),
  };
}
