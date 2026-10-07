import { DEFAULT_SETTINGS_VIEW, decodeApplicationSettingsView } from "../src/applicationSettings";
import { editableCopy } from "../src/shared/editable";

/** Illustrative resource ACKs for presentation tests; never native evidence. */
export function resourceSettings(scenario: "ready" | "noWorker" | "unknown" | "draining" | "overcommitted" = "ready", sequence = 41) {
  const view = editableCopy(DEFAULT_SETTINGS_VIEW);
  view.documentRevision = 7;
  view.workerJobs.application.appliedDocumentRevision = 7;
  view.workerJobs.queryMemoryMib.value = 512;
  view.workerJobs.queryMemoryMib.modified = true;
  view.workerJobs.queryExecutionUnits.value = 4;
  view.workerJobs.queryExecutionUnits.modified = true;
  if (scenario !== "noWorker") view.workerJobs.queryResources = [{
    worker: { workerGroupId: "prisena.plugin.parquet.v1", entryReference: "entry-reference-exact-complete-0123456789abcdef", epochReference: "epoch-reference-exact-complete-0123456789abcdef:9" },
    readDocumentRevision: scenario === "unknown" ? null : 7,
    status: scenario === "unknown" ? null : {
      cohortId: "query-cohort-exact-complete-0123456789abcdef",
      targetRevision: "settings-7", effectiveRevision: scenario === "draining" ? "settings-6" : "settings-7",
      targetMemoryMib: 512, effectiveMemoryMib: scenario === "draining" ? 1024 : 512,
      targetExecutionUnits: 4, effectiveExecutionUnits: scenario === "draining" ? 8 : 4,
      drainingQueries: scenario === "draining" ? 2 : 0, executionUnitsInUse: 2,
      memoryReservedBytes: (scenario === "overcommitted" ? 600 : 128) * 1024 * 1024,
      memoryPeakBytes: (scenario === "overcommitted" ? 700 : 256) * 1024 * 1024,
      overcommitted: scenario === "overcommitted", accountingFault: false, readingSequence: sequence,
    },
  }];
  return decodeApplicationSettingsView(view);
}
