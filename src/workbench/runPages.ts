import type { QueryRun, RunRoutePage, TargetKind, WorkerPresentationBinding } from "../types";
import { BUNDLED_PLUGINS } from "../formats/frontend/plugins.generated";
import type { CompiledPlugin } from "../formats/frontend/pluginCapabilities";

const OUTCOME_ONLY: readonly RunRoutePage[] = Object.freeze<RunRoutePage[]>(["summary"]);

/**
 * The Run pages one Run offers, from its own evidence: its Summary always,
 * its Plans when it retained plan artifacts and its Arrow account when it
 * retained batch summaries. A Run with no delivered evidence yet — queued,
 * running, failed or canceled — has its Summary only, which states its
 * outcome. Every plugin's Run uses these pages.
 */
export function offeredRunPages(run: QueryRun | null): readonly RunRoutePage[] {
  if (run === null) return OUTCOME_ONLY;
  // One stable list per immutable Run, so projections stay referentially equal.
  const cached = offeredPagesByRun.get(run);
  if (cached) return cached;
  const pages = Object.freeze<RunRoutePage[]>([
    "summary",
    ...(run.planEvidence.artifacts.length > 0 ? ["plans" as const] : []),
    ...(run.batches.length > 0 ? ["arrow" as const] : []),
  ]);
  offeredPagesByRun.set(run, pages);
  return pages;
}

const offeredPagesByRun = new WeakMap<QueryRun, readonly RunRoutePage[]>();

/** Whether a Run route addresses a page this Run offers; a delivered Run's Results always opens its Tool. */
export function runRouteIsOffered(run: QueryRun | null, page: RunRoutePage): boolean {
  return (run !== null && page === "results") || offeredRunPages(run).includes(page);
}

/**
 * Whether one delivered Run may enter the Workspace. A Run belongs to the
 * Session's frozen producer; a producer-less Session (a Browser Mock before
 * its mock Worker has an epoch, or a test seed) keeps producer-less Runs. A
 * compiled producer must declare Query for its own target kind.
 */
export function admitRunPublication(
  producer: WorkerPresentationBinding | null,
  run: QueryRun,
  targetKind: TargetKind,
  plugins: readonly CompiledPlugin[] = BUNDLED_PLUGINS,
): boolean {
  if (run.providerId !== (producer?.workerGroupId ?? null)) return false;
  if (!producer) return true;
  const plugin = plugins.find(item => item.declaration.providerId === producer.workerGroupId
    && item.declaration.targetKind === targetKind);
  return plugin?.declaration.capabilities.includes("query") === true;
}
