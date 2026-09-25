import { normalizeQuery } from "../../api/decode";
import type { QueryResult } from "../../types";
import type { PluginQueryDecodeContext } from "./pluginCapabilities";

function record(value: unknown, label: string): Record<string, unknown> {
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    throw new Error(`${label} is not an object`);
  }
  return value as Record<string, unknown>;
}

/** The Parquet plugin owns its private DataFusion result profile. */
export function decodeParquetQueryResult(
  value: unknown,
  context: PluginQueryDecodeContext,
): QueryResult {
  const raw = record(value, "Parquet Query result");
  if (raw.schemaVersion !== "prisena-datafusion-query-result-v1") {
    throw new Error("Query returned an unsupported private result");
  }
  if (raw.runId !== context.workerJobId) {
    throw new Error("Query Run envelope does not name this Job");
  }
  // The Worker restates the accepted statement and Session Revision; a result
  // computed for another statement or Revision is never this Run's evidence.
  if (raw.sql !== context.sql || raw.targetRevision !== context.targetBinding.sourceRevision) {
    throw new Error("Query result disagrees with its accepted Run binding");
  }
  const output = record(raw.output, "Parquet Query output");
  const execution = record(output.execution, "Parquet Query execution");
  return normalizeQuery({
    runId: context.runId,
    status: "completed",
    durationMs: context.durationMs,
    sql: context.sql,
    targetBinding: context.targetBinding,
    planEvidence: execution.planEvidence,
    columns: execution.columns,
    rows: execution.rows,
    totalRows: execution.totalRows,
    totalBatches: execution.totalBatches,
    batches: execution.batches,
    queryScanAccountAvailability: { status: "noPaimonScan" },
  }, context.sql);
}
