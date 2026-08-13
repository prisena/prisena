import { useI18n } from "../../i18n";
import { parquetPageKindLabel } from "../parquet/ParquetDetailInspector";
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
    fileOverview: t("workspace.rootFile"),
    schema: t("nav.schema"),
    rowGroups: t("nav.rowGroups"),
    query: t("workspace.rootQuery"),
    run: t("workspace.rootRun"),
    runSummary: t("workspace.outlineRunSummary"),
    plans: t("nav.plans"),
    arrow: t("nav.arrow"),
    rowGroup: (rowGroup) => t("inspector.rowGroup", { rowGroup }),
    rowGroupRange: (start, end) => t("workspace.outlineRowGroupRange", { start, end }),
    columnChunk: (column) => t("workspace.outlineColumnChunk", { column }),
    columnRange: (start, end) => t("workspace.outlineColumnRange", { start, end }),
    page: (ordinal, kind) => kind
      ? t("workspace.outlineTypedPage", {
          ordinal,
          kind: parquetPageKindLabel(kind, t),
        })
      : t("workspace.outlinePage", { ordinal }),
    pageRange: (start, end) => t("workspace.outlinePageRange", { start, end }),
    storedPayload: t("pages.byteViewerStoredLayer"),
    loading: t("workspace.outlineLoading"),
    snapshot: t("paimon.snapshotTitle"),
    manifests: t("paimon.manifestsTitle"),
    dataFile: t("paimon.dataFileTitle"),
    manifestRange: (start, end) => t("workspace.outlineManifestRange", { start, end }),
    entryRange: (start, end) => t("workspace.outlineEntryRange", { start, end }),
  };
}
