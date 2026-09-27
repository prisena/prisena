import type { DocumentOverview, RunTargetBinding } from "../types";

/**
 * The Run Target Binding one Query records for its Session: the exact
 * revision the Overview was opened at. Shared by the native data layer and the
 * Browser Mock so both bind a Run the same way.
 */
export function runTargetBindingForOverview(overview: DocumentOverview): RunTargetBinding {
  return {
    targetKind: overview.targetKind,
    sourceName: overview.sourceName,
    sourceRevision: overview.sourceRevision,
    sourceAccess: overview.sourceAccess,
  };
}
