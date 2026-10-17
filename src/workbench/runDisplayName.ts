import type { MessageKey } from "../i18n";
import { createFormatters } from "../format";

type Translate = (key: MessageKey, values?: Record<string, string | number>) => string;
const SQL_EXCERPT_LIMIT = 64;
// English is the application's sole catalog locale, also for pure navigation projections.
const formats = createFormatters("en");

/** A Run Tab's name, from the Run its Tab holds. */
export function runExecutionDisplayName(
  execution: { readonly runId: string; readonly displayOrdinal: number; readonly input: { readonly sql: string } },
  t: Translate,
): string {
  return runDisplayName({ runId: execution.runId, displayOrdinal: execution.displayOrdinal, sql: execution.input.sql }, t);
}

/** The short name a Run goes by beside its number alone: "Run 3". */
export function runOrdinalName(displayOrdinal: number, t: Translate): string {
  return t("run.ordinalName", { ordinal: formats.number(displayOrdinal) });
}

/** Display only: the retained SQL and opaque Run identity are never rewritten. */
export function runDisplayName(run: { runId: string; sql?: string; displayOrdinal?: number }, t: Translate): string {
  // Producer-only fixtures may not have passed through Workspace admission.
  if (run.displayOrdinal === undefined) return t("workspace.runTabTitle", {
    runId: run.runId.replace(/^run\s*[·:#-]?\s*/i, "") || run.runId,
  });
  const sql = (run.sql ?? "").replace(/\s+/gu, " ").trim();
  const points = Array.from(sql);
  const excerpt = points.length > SQL_EXCERPT_LIMIT
    ? `${points.slice(0, SQL_EXCERPT_LIMIT - 1).join("")}…` : sql;
  return t("run.displayName", { ordinal: formats.number(run.displayOrdinal), sql: excerpt });
}
