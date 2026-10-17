import type {
  QueryRun,
  RunAddresses,
  RunEvidence,
  RunProfilePart,
  RunResultsPart,
  RunRoute,
  RunView,
  TargetKind,
  WorkerPresentationBinding,
} from "../types";
import { BUNDLED_PLUGINS } from "../formats/frontend/plugins.generated";
import type { CompiledPlugin } from "../formats/frontend/pluginCapabilities";
import { runRouteKey } from "./inspectionRoute";
import { runProfileSource } from "./runProfile";

/**
 * A Run page's addresses (ADR-0182): which of its three views and their
 * second views one Run's own evidence offers, the address a view takes, and
 * the choice that carries from one Run's page to the next. Every plugin's
 * Run uses these addresses; nothing here imports a plan module, so the
 * Workbench reads them before the plan views load.
 */

/** The three views, in the order the page's evidence Tabs and ⌘1–⌘3 give them. */
export const RUN_VIEWS: readonly RunView[] = Object.freeze(["results", "plan", "profile"]);

/**
 * The address the reader last chose in each view, and the view they last
 * chose (ADR-0182 decision 2): a new Run Tab opens on that view, and
 * choosing a view returns to the address last chosen in it. Workspace-wide
 * presentation, never persisted (ADR-0019) and never part of Run identity.
 */
export interface RunPageChoice {
  readonly view: RunView;
  readonly results: RunResultsPart;
  /** The plan phase last chosen, by the engine's phase id; `null` for the Run's preferred phase. */
  readonly phase: string | null;
  readonly profile: RunProfilePart;
}

/** Before any choice: a Run's page opens on its rows. */
export const DEFAULT_RUN_PAGE_CHOICE: RunPageChoice = Object.freeze({
  view: "results",
  results: "rows",
  phase: null,
  profile: "operators",
});

const NO_ADDRESSES: RunAddresses = Object.freeze({
  delivered: false,
  results: false,
  batches: false,
  phases: Object.freeze([]),
  profile: false,
});

/**
 * The addresses one Run's own evidence offers: Results' Rows when it
 * delivered Results and their Batches when it retained batch summaries,
 * every plan phase its Run Evidence delivered, and Profile when its capture
 * kept metrics. A succeeded Run delivers Results and evidence; a failed or
 * canceled one may deliver evidence alone (ADR-0181 decision 3). A Run that
 * delivered nothing — queued, running, or ended without evidence — has
 * none. One frozen object per immutable Run, so projections stay
 * referentially equal.
 */
export function offeredRunAddresses(run: QueryRun | null, evidence: RunEvidence | null): RunAddresses {
  if (run === null && evidence === null) return NO_ADDRESSES;
  let byRun = addressesByEvidence.get(evidence ?? NO_EVIDENCE);
  if (!byRun) addressesByEvidence.set(evidence ?? NO_EVIDENCE, byRun = new WeakMap());
  const cached = byRun.get(run ?? NO_RESULTS);
  if (cached) return cached;
  const addresses: RunAddresses = Object.freeze({
    delivered: true,
    results: run !== null,
    batches: run !== null && run.batches.length > 0,
    phases: Object.freeze(retainedPhases(evidence)),
    profile: runProfileSource(evidence) !== null,
  });
  byRun.set(run ?? NO_RESULTS, addresses);
  return addresses;
}

const NO_EVIDENCE = Object.freeze({});
const NO_RESULTS = Object.freeze({});
const addressesByEvidence = new WeakMap<object, WeakMap<object, RunAddresses>>();

/**
 * The Run's plan phases in the engine's order, once each: a phase is addressed
 * by its engine id, which names the same phase on every Run.
 */
function retainedPhases(evidence: RunEvidence | null): { readonly id: string; readonly name: string }[] {
  const seen = new Set<string>();
  return [...evidence?.plan.artifacts ?? []]
    .sort((left, right) => left.phase.order - right.phase.order)
    .flatMap((artifact) => {
      if (seen.has(artifact.phase.nativeId)) return [];
      seen.add(artifact.phase.nativeId);
      return [Object.freeze({ id: artifact.phase.nativeId, name: artifact.phase.nativeName })];
    });
}

/**
 * The phase a Plan address shows when it names none: the executed plan, the
 * phase that ran, else the last phase of the same execution instance, else
 * the last one the Run delivered.
 */
export function preferredRunPhase(evidence: RunEvidence | null): string | null {
  const artifacts = [...evidence?.plan.artifacts ?? []].sort((left, right) => left.phase.order - right.phase.order);
  return (artifacts.find((artifact) => artifact.phase.nativeId === "physical.executed")
    ?? [...artifacts].reverse().find((artifact) => artifact.executionBinding === "sameExecutionInstance")
    ?? artifacts.at(-1))?.phase.nativeId ?? null;
}

/** The address `view` takes under `choice`, before any Run's evidence is known. */
export function runViewRoute(choice: RunPageChoice, view: RunView): RunRoute {
  switch (view) {
    case "results": return { root: "run", view, part: choice.results };
    case "plan": return { root: "run", view, phase: choice.phase };
    case "profile": return { root: "run", view, part: choice.profile };
  }
}

/** The address a new Run Tab opens on: the view the reader last chose. */
export function initialRunRoute(choice: RunPageChoice): RunRoute {
  return runViewRoute(choice, choice.view);
}

/**
 * The address one Run's page shows for `route`: the route itself where the
 * Run has it, else the nearest address it does have — its Rows for Batches it
 * did not retain, its preferred phase for a phase it did not deliver. A Run
 * that delivered nothing keeps the route until it does. The chosen view
 * always stays: every view states what it has, or why it has nothing.
 */
export function resolveRunRoute(run: QueryRun | null, evidence: RunEvidence | null, route: RunRoute): RunRoute {
  if (run === null && evidence === null) return route;
  if (route.view === "results") {
    return route.part === "batches" && !(run !== null && run.batches.length > 0)
      ? { root: "run", view: "results", part: "rows" }
      : route;
  }
  if (route.view === "plan") {
    const phases = offeredRunAddresses(run, evidence).phases;
    if (route.phase !== null && phases.some((phase) => phase.id === route.phase)) return route;
    const preferred = preferredRunPhase(evidence);
    return preferred === route.phase ? route : { root: "run", view: "plan", phase: preferred };
  }
  return route;
}

/**
 * Whether a Run Tab may stand at `route`. A Run that delivered nothing
 * stands at whichever view was chosen when it was accepted and states its
 * outcome there; a delivered Run stands only at an address its evidence has.
 * A route of any other shape — a retired Summary or Arrow page, a plugin's
 * private page — is no address at all.
 */
export function runRouteIsOffered(run: QueryRun | null, evidence: RunEvidence | null, route: RunRoute): boolean {
  if (!isRunRoute(route)) return false;
  if (run === null && evidence === null) return true;
  const resolved = resolveRunRoute(run, evidence, route);
  return sameRunRoute(resolved, route);
}

const RESULTS_PARTS: readonly string[] = ["rows", "batches"];
const PROFILE_PARTS: readonly string[] = ["operators", "observations"];

/** Whether a value is exactly one Run page address, whatever reached the Workbench with it. */
export function isRunRoute(value: unknown): value is RunRoute {
  if (typeof value !== "object" || value === null) return false;
  const route = value as Record<string, unknown>;
  if (route.root !== "run") return false;
  const keys = Object.keys(route).sort().join(",");
  switch (route.view) {
    case "results": return keys === "part,root,view" && RESULTS_PARTS.includes(route.part as string);
    case "plan": return keys === "phase,root,view"
      && (route.phase === null || (typeof route.phase === "string" && route.phase.length > 0));
    case "profile": return keys === "part,root,view" && PROFILE_PARTS.includes(route.part as string);
    default: return false;
  }
}

/**
 * Whether the reader can choose a view of this Run now: only a Run that
 * delivered Results or Run Evidence has views; a failed or canceled Run's
 * evidence offers Plan and Profile, and its Results say why it has no rows.
 */
export function runViewsSelectable(run: QueryRun | null, evidence: RunEvidence | null): boolean {
  return run !== null || evidence !== null;
}

/**
 * The address choosing `view` on one Run's page goes to: the Tab's own
 * address when it already shows that view, else the address last chosen in
 * it, as far as this Run has it (ADR-0182 decision 2).
 */
export function runViewRouteFor(
  run: QueryRun | null,
  evidence: RunEvidence | null,
  current: RunRoute,
  choice: RunPageChoice,
  view: RunView,
): RunRoute {
  if (current.view === view) return current;
  return resolveRunRoute(run, evidence, runViewRoute(choice, view));
}

/** The choice once the reader chose `route`: its view, and its address in that view. */
export function chooseRunRoute(choice: RunPageChoice, route: RunRoute): RunPageChoice {
  const next: RunPageChoice = route.view === "results"
    ? { ...choice, view: route.view, results: route.part }
    : route.view === "plan"
      ? { ...choice, view: route.view, phase: route.phase }
      : { ...choice, view: route.view, profile: route.part };
  return next.view === choice.view && next.results === choice.results
    && next.phase === choice.phase && next.profile === choice.profile ? choice : Object.freeze(next);
}

export function sameRunRoute(left: RunRoute, right: RunRoute): boolean {
  return runRouteKey(left) === runRouteKey(right);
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
