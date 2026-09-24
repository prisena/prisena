import type { PluginRunSnapshot, QueryResult, RetainedRun } from "../types";
import { BUNDLED_PARQUET_PLUGINS } from "../formats/frontend/plugins.generated";

export function isPluginRunSnapshot(run: RetainedRun): run is PluginRunSnapshot {
  return "kind" in run && run.kind === "plugin";
}

/** Temporary V1 view of one private result; it retains no second result copy. */
export function projectLegacyRunResult(run: RetainedRun | null): QueryResult | null {
  if (!run) return null;
  if (!isPluginRunSnapshot(run)) return run;
  const query = BUNDLED_PARQUET_PLUGINS.find(
    item => item.declaration.providerId === run.providerId,
  )?.contributions.query;
  if (!query) throw new Error("Retained Run has no compiled producing Query plugin");
  const result = query.projectLegacyResult(run.privateResult);
  if (result.runId !== run.runId || result.status !== run.status
    || result.sql !== run.sql || result.durationMs !== run.durationMs) {
    throw new Error("Private Run result disagrees with its immutable envelope");
  }
  return result;
}
