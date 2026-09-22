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
    // The table's own schema at the bound Revision. Resolved by session kind,
    // which is right for the Paimon node and wrong for anything nested: an ORC
    // file's type tree is not the table's bound schema, and the two wearing one
    // name is why `formatSchema` exists beside this.
    schema: session.data.targetKind === "paimonTable"
      ? t("paimon.boundSchemaTitle")
      : t("nav.schema"),
    /** A format's own type tree, whoever holds the file. */
    formatSchema: t("nav.schema"),
    rowGroups: t("nav.rowGroups"),
    revision: t("workspace.rootRevision"),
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
    snapshot: t("paimon.snapshotMetadataTitle"),
    currentRevision: t("paimon.boundRevisionTitle"),
    metadataLineage: t("paimon.metadataLineageTitle"),
    currentState: t("paimon.currentStateTitle"),
    capabilities: t("paimon.readerSupportTitle"),
    manifests: t("paimon.manifestOccurrencesTitle"),
    manifestList: (role) => t(`paimon.manifestList.${role}` as const),
    manifestOccurrence: (ordinal, manifest) => t("paimon.manifestOccurrenceLabel", {
      ordinal,
      manifest,
    }),
    sharedManifestArtifact: (manifest) => t("paimon.sharedManifestArtifactLabel", {
      manifest,
    }),
    dataFiles: t("paimon.dataFileMembershipTitle"),
    dataFile: t("paimon.dataFileTitle"),
    revealDataFileIdentity: (fileName) => t("paimon.revealDataFileIdentityLabel", {
      fileName,
    }),
    layout: t("paimon.physicalLayoutTitle"),
    partitionIdentity: t("paimon.partitionIdentity"),
    unpartitioned: t("paimon.unpartitioned"),
    bucketCoordinate: (mode, bucket) => t("paimon.bucketCoordinate", { mode, bucket }),
    changelog: t("paimon.changelogArtifactsTitle"),
    indexes: t("paimon.tableIndexesTitle"),
    deletionVectors: t("paimon.deletionVectorsTitle"),
    manifestRange: (start, end) => t("workspace.outlineManifestRange", { start, end }),
    entryRange: (start, end) => t("workspace.outlineEntryRange", { start, end }),
    hudi: {
      boundInstant: t("hudi.boundInstantTitle"),
      contract: t("hudi.contractTitle"),
      timeline: t("hudi.timelineTitle"),
      instantMetadata: t("hudi.instantMetadataTitle"),
      partitions: t("hudi.partitionsTitle"),
      fileGroups: t("hudi.fileGroupsTitle"),
      fileSlices: t("hudi.fileSlicesTitle"),
      artifacts: t("hudi.artifactsTitle"),
      logBlocks: t("hudi.logBlocksTitle"),
      activeBaseFiles: t("hudi.activeBaseFilesTitle"),
      operations: t("hudi.operationsTitle"),
      capabilities: t("hudi.capabilitiesTitle"),
      providerInventory: t("hudi.providerInventoryTitle"),
      resourceAccount: t("hudi.resourceAccountTitle"),
      rawValues: t("hudi.rawValuesTitle"),
    },
    delta: {
      boundVersion: t("delta.boundVersionTitle"),
      protocol: t("delta.protocolTitle"),
      metadata: t("delta.metadataTitle"),
      capabilities: t("delta.capabilitiesTitle"),
      logArtifacts: t("delta.logArtifactsTitle"),
      actionOccurrences: t("delta.actionOccurrencesTitle"),
      cdf: t("delta.cdfTitle"),
      activeFiles: t("delta.activeFilesTitle"),
      tombstones: t("delta.tombstonesTitle"),
      providerInventory: t("delta.providerInventoryTitle"),
    },
    avroHeader: t("avro.header"),
    avroBlocks: t("avro.dataBlocks"),
    avroBlock: (block) => t("avro.blockLabel", { block }),
    csvContract: t("csv.readContract"),
    iceberg: {
      boundSnapshot: t("iceberg.boundSnapshotTitle"),
      schema: t("iceberg.schemaTitle"),
      partitionSpecs: t("iceberg.partitionSpecsTitle"),
      sortOrders: t("iceberg.sortOrdersTitle"),
      manifestOccurrences: t("iceberg.manifestOccurrencesTitle"),
      manifestArtifacts: t("iceberg.manifestArtifactsTitle"),
      fileIdentities: t("iceberg.fileIdentitiesTitle"),
      retainedValues: t("iceberg.retainedValuesTitle"),
      occurrence: (ordinal) => t("iceberg.occurrenceLabel", { ordinal }),
      entry: (ordinal) => t("iceberg.entryLabel", { ordinal }),
    },
  };
}
