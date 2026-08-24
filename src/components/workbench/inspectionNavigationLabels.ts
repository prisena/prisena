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
    queryScanAccount: t("nav.queryScanAccount"),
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
    orcStripes: t("orc.stripes"),
    orcStripe: (ordinal) => t("orc.stripeLabel", { stripe: ordinal }),
    orcColumn: (column) => t("orc.columnLabel", { column }),
    orcStream: (stream) => t("orc.streamLabel", { stream }),
    loading: t("workspace.outlineLoading"),
    snapshot: t("paimon.snapshotTitle"),
    currentRevision: t("paimon.currentRevisionTitle"),
    manifests: t("paimon.manifestsTitle"),
    dataFiles: t("paimon.dataFiles"),
    dataFile: t("paimon.dataFileTitle"),
    layout: t("paimon.layoutTitle"),
    partitionIdentity: t("paimon.partitionIdentity"),
    bucketCoordinate: (mode, bucket) => t("paimon.bucketCoordinate", { mode, bucket }),
    changelog: t("paimon.changelogTitle"),
    indexes: t("paimon.indexesTitle"),
    deletionVectors: t("paimon.deletionVectorsTitle"),
    manifestRange: (start, end) => t("workspace.outlineManifestRange", { start, end }),
    entryRange: (start, end) => t("workspace.outlineEntryRange", { start, end }),
  };
}
