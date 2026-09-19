import type { FileOverview, RunTargetBinding } from "../types";

/**
 * The Run Target Binding one Query records for its Session: the exact
 * revision the Overview was opened at, in the format's own terms. Shared by
 * the native data layer and the Browser Mock so both bind a Run the same way.
 */
export function runTargetBindingForOverview(overview: FileOverview): RunTargetBinding {
  switch (overview.targetKind) {
    case "paimonTable": {
      const snapshotId = overview.snapshotId;
      if (snapshotId === undefined) {
        throw new Error("This Paimon table has no bound Snapshot to query");
      }
      return {
        targetKind: "paimonTable",
        sourceName: overview.sourceName,
        sourceRevision: overview.sourceRevision,
        branch: overview.branch,
        snapshotId,
        schemaId: overview.schemaId,
        sourceAccess: overview.sourceAccess,
      };
    }
    case "icebergTable":
      if (overview.query.status === "disabled") throw new Error(overview.query.reason);
      return {
        targetKind: "icebergTable",
        sourceName: overview.sourceName,
        sourceRevision: overview.sourceRevision,
        metadataSha256: overview.boundSnapshot.metadataSha256,
        reference: overview.boundSnapshot.reference,
        snapshotId: overview.boundSnapshot.snapshotId,
        sequenceNumber: overview.boundSnapshot.sequenceNumber,
        schemaId: overview.boundSnapshot.schemaId,
        sourceAccess: overview.sourceAccess,
      };
    case "deltaTable":
      if (overview.capabilities.query !== "available") {
        throw new Error(`Delta Query is ${overview.capabilities.query}.`);
      }
      return {
        targetKind: "deltaTable",
        sourceName: overview.sourceName,
        sourceRevision: overview.sourceRevision,
        version: overview.boundVersion.version,
        logFingerprint: overview.boundVersion.logFingerprint,
        tableId: overview.boundVersion.tableId,
        sourceAccess: overview.sourceAccess,
      };
    case "hudiTable":
      if (overview.query.status !== "available") throw new Error(overview.query.reason);
      return {
        targetKind: "hudiTable",
        sourceName: overview.sourceName,
        sourceRevision: overview.sourceRevision,
        requestedTime: overview.boundInstant.requestedTime,
        completionTime: overview.boundInstant.completionTime,
        action: overview.boundInstant.action,
        tableType: overview.tableContract.tableType,
        tableVersion: overview.tableContract.tableVersion,
        timelineLayoutVersion: overview.tableContract.timelineLayoutVersion,
        closureSha256: overview.fingerprints.closureSha256,
        providerRevision: overview.query.providerRevision,
        sourceAccess: overview.sourceAccess,
      };
    case "orcFile":
    case "avroFile":
    case "csvFile":
    case "parquetFile":
      return {
        targetKind: overview.targetKind,
        sourceName: overview.sourceName,
        sourceRevision: overview.sourceRevision,
        sourceAccess: overview.sourceAccess,
      };
  }
}
