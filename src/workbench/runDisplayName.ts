import type { WorkbenchIconName } from "../components/primitives/WorkbenchIcon";
import type { MessageKey } from "../i18n";
import { createFormatters } from "../format";
import type { RunEvidence, RunProfilePart, RunResultsPart, RunRoute, RunView } from "../types";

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

export const RUN_VIEW_LABELS: Readonly<Record<RunView, MessageKey>> = Object.freeze({
  results: "run.viewResults",
  plan: "run.viewPlan",
  profile: "run.viewProfile",
});

/**
 * The mark each view of a Run's page draws — on its evidence Tab, its
 * breadcrumb and its Outline row (ADR-0182). Batches, the Arrow batch
 * summaries, draws the Arrow mark where it is named on its own.
 */
export const RUN_VIEW_ICONS: Readonly<Record<RunView, WorkbenchIconName>> = Object.freeze({
  results: "results",
  plan: "plan",
  profile: "profile",
});

export const RUN_PART_LABELS: Readonly<Record<RunResultsPart | RunProfilePart, MessageKey>> = Object.freeze({
  rows: "run.partRows",
  batches: "run.partBatches",
  operators: "run.partOperators",
  observations: "run.partObservations",
});

/**
 * The name of a Run page address, as the Outline and breadcrumbs name it: a
 * view, then its Rows or Batches, its phase in the engine's own name, or its
 * Operators or Observations — `Plan › Physical executed`.
 */
export function runRouteLabel(route: RunRoute, evidence: RunEvidence | null, t: Translate): string {
  const view = t(RUN_VIEW_LABELS[route.view]);
  if (route.view === "plan") {
    if (route.phase === null) return view;
    const phase = evidence?.plan.artifacts.find((artifact) => artifact.phase.nativeId === route.phase)
      ?.phase.nativeName ?? route.phase;
    return t("run.addressLabel", { view, part: phase });
  }
  return t("run.addressLabel", { view, part: t(RUN_PART_LABELS[route.part]) });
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
