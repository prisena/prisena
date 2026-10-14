// PROTOTYPE / THROWAWAY (issue #651). Five Query work surfaces over one
// simulated Session, switchable through ?variant=A|B|C|D|E, with the Run state
// set by ?scenario= or driven live (⌘↩). See README.md for the question, the
// variants, what is real and what is sample, and what stays pending.
import { use, useCallback, useEffect, useMemo, useReducer, useRef, useState } from "react";
import { loadBrowserMockSeed } from "../../src/api";
import type { QueryRun } from "../../src/types";
import type { SqlCompletionTable } from "../../src/components/sql-editor/sqlCompletionModel";
import { createWorkbenchLayout, type WorkbenchLayoutState, type WorkbenchLayoutTransition } from "../../src/workbenchLayout";
import type { PrototypeVariant } from "../PrototypeSwitcher";
import { useAutoTitles } from "../harness/useAutoTitles";
import { useVariantRoute } from "../harness/useVariantRoute";
import {
  DEFAULT_REVIEW,
  pendingRun,
  reduceSurface,
  scenarioState,
  seedRunTabs,
  SCENARIOS,
  type ReviewOptions,
  type RunTabPolicy,
  type ScenarioKey,
} from "./model";
import { ClockContext, SurfaceContext, useClock, type PlanSelection, type SurfaceContextValue } from "./parts";
import { PrototypeShell, reduceDock } from "./shell";
import { ReviewChrome } from "./ReviewChrome";
import { RunTabA, VariantA } from "./VariantA";
import { RunTabB, VariantB } from "./VariantB";
import { C_VIEWS, dockC, renderViewC, RunTabC, VariantC } from "./VariantC";
import { RunTabD, VariantD } from "./VariantD";
import { VariantE } from "./VariantE";

export type VariantKey = "A" | "B" | "C" | "D" | "E";

export const VARIANTS: ReadonlyArray<PrototypeVariant<VariantKey>> = [
  { key: "A", name: "Tabs under the editor", stance: "Results · Plan · Profile as equal Tabs, one at a time, kept across Runs" },
  { key: "B", name: "Results beside Plan and Profile", stance: "All three open at once, each can take the whole area" },
  { key: "C", name: "Evidence in the Panel", stance: "The editor keeps the page; the three are dockable Tools" },
  { key: "D", name: "Run log under the editor", stance: "Every Run a line, newest first; one open at a time" },
  { key: "E", name: "Every Run its own page", stance: "Each ⌘↩ opens a new Run Tab and jumps to it; Tabs stack up (owner's direction, 2026-10-13)" },
];

/**
 * Which Runs open a Run Tab by themselves. In E every Run does, at
 * submission, and the view jumps to it; A–D open one only with the Compare
 * switch that mimics today, which leaves the view where it was.
 */
function tabPolicy(variant: VariantKey, review: ReviewOptions): RunTabPolicy {
  if (variant === "E") return { open: "submit", focus: true };
  return { open: review.runTabOnSuccess ? "success" : "off", focus: false };
}

const seed = loadBrowserMockSeed();

function readScenario(): ScenarioKey {
  const value = new URLSearchParams(window.location.search).get("scenario");
  return SCENARIOS.find((item) => item.key === value)?.key ?? "succeeded";
}

function writeScenario(key: ScenarioKey): void {
  const url = new URL(window.location.href);
  url.searchParams.set("scenario", key);
  window.history.replaceState(null, "", url);
}

type Docks = Record<VariantKey, WorkbenchLayoutState>;

/**
 * A, B and D keep their evidence on the page, so they start with the bottom
 * Panel closed (it would only hold Preview); the title bar reopens it. C's
 * evidence is the Panel, so it starts open and taller.
 */
function pageDock(): WorkbenchLayoutState {
  const base = createWorkbenchLayout();
  return { ...base, regions: { ...base.regions, bottomPanel: { ...base.regions.bottomPanel, visible: false } } };
}

function initialDocks(): Docks {
  return { A: pageDock(), B: pageDock(), C: dockC(), D: pageDock(), E: pageDock() };
}

function reduceDocks(docks: Docks, action: { variant: VariantKey; transition: WorkbenchLayoutTransition | "reset" }): Docks {
  if (action.transition === "reset") return { ...docks, [action.variant]: initialDocks()[action.variant] };
  return { ...docks, [action.variant]: reduceDock(docks[action.variant], action.transition) };
}

export function QueryWorkSurfacePrototype() {
  const loaded = use(seed);
  if (loaded === null || loaded.run === undefined) {
    return (
      <div className="qws-notice" role="alert">
        <strong>The Browser Mock recording could not be loaded.</strong>
        <p>Open this page through the development server (<code>bun run dev:browser</code> or <code>bun run prototype:query-work-surface</code>).</p>
      </div>
    );
  }
  return <Prototype recorded={loaded.run} tables={loaded.overview.queryTables ?? []} />;
}

function Prototype({ recorded, tables }: { recorded: QueryRun; tables: readonly SqlCompletionTable[] }) {
  useAutoTitles();
  const route = useVariantRoute(VARIANTS);
  const [scenario, setScenario] = useState<ScenarioKey>(readScenario);
  const [review, setReview] = useState<ReviewOptions>(DEFAULT_REVIEW);
  const [state, dispatch] = useReducer(reduceSurface, scenario,
    (key) => seedRunTabs(scenarioState(key, Date.now()), tabPolicy(route.variant, DEFAULT_REVIEW)));
  const [docks, dispatchDock] = useReducer(reduceDocks, undefined, initialDocks);
  const [selection, select] = useState<PlanSelection>({ artifactId: null, nodeId: null });
  const pending = pendingRun(state);
  const now = useClock(pending !== null);
  // Timers and callbacks read the layout and options of the moment they fire.
  const latest = useRef({ variant: route.variant, review });
  latest.current = { variant: route.variant, review };
  const policy = () => tabPolicy(latest.current.variant, latest.current.review);

  // Entering or leaving E lays the Session's Run Tabs out as that layout would have opened them.
  const previousVariant = useRef(route.variant);
  useEffect(() => {
    const before = previousVariant.current;
    previousVariant.current = route.variant;
    if (before !== route.variant && (before === "E" || route.variant === "E")) dispatch({ type: "seedTabs", tabs: policy() });
  }, [route.variant]); // eslint-disable-line react-hooks/exhaustive-deps

  // The simulator: a live pending Run moves on by itself; a preset's waits for Advance.
  useEffect(() => {
    if (pending === null || pending.paused) return undefined;
    let timer = 0;
    if (pending.state === "queued") {
      timer = window.setTimeout(() => dispatch({ type: "start", runId: pending.id, now: Date.now() }), 2_200);
    } else if (pending.state === "running") {
      // A planning failure ends early, as the Failed preset's 360 ms does.
      const total = pending.outcome === "fail" ? 360 : pending.slow ? 15_000 : 1_842;
      const elapsed = Date.now() - (pending.startedAt ?? Date.now());
      timer = window.setTimeout(() => dispatch({ type: "finish", runId: pending.id, now: Date.now(), tabs: policy() }), Math.max(0, total - elapsed));
    } else if (pending.state === "canceling") {
      timer = window.setTimeout(() => dispatch({ type: "canceled", runId: pending.id, now: Date.now() }), 700);
    }
    return () => window.clearTimeout(timer);
  }, [pending?.id, pending?.state, pending?.paused]); // eslint-disable-line react-hooks/exhaustive-deps

  const loadScenario = useCallback((key: ScenarioKey) => {
    setScenario(key);
    writeScenario(key);
    select({ artifactId: null, nodeId: null });
    dispatch({ type: "load", state: seedRunTabs(scenarioState(key, Date.now()), policy()) });
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  const value = useMemo((): SurfaceContextValue => ({
    state,
    dispatch,
    review,
    recorded,
    sourceName: "prisena-demo.parquet",
    completion: completionOf(tables),
    selection,
    select,
    run: () => dispatch({ type: "submit", review, tabs: tabPolicy(route.variant, review), now: Date.now() }),
    cancel: () => {
      const run = pendingRun(state);
      if (run) dispatch({ type: "cancel", runId: run.id });
    },
  }), [recorded, review, route.variant, selection, state, tables]);

  const variant = route.variant;
  const onDock = useCallback((transition: WorkbenchLayoutTransition) => dispatchDock({ variant, transition }), [variant]);
  const shell = (() => {
    switch (variant) {
      case "A":
        return <PrototypeShell key="A" dock={docks.A} onDock={onDock} variantLabel="A — Tabs under the editor" query={<VariantA />} runTab={(run) => <RunTabA run={run} />} />;
      case "B":
        return <PrototypeShell key="B" dock={docks.B} onDock={onDock} variantLabel="B — Results beside Plan and Profile" query={<VariantB />} runTab={(run) => <RunTabB run={run} />} />;
      case "C":
        return <PrototypeShell key="C" dock={docks.C} onDock={onDock} available={C_VIEWS} variantLabel="C — Evidence in the Panel"
          query={<VariantC dock={docks.C} onDock={onDock} />} runTab={(run) => <RunTabC run={run} />} renderView={renderViewC} />;
      case "D":
        return <PrototypeShell key="D" dock={docks.D} onDock={onDock} variantLabel="D — Run log under the editor" query={<VariantD />} runTab={(run) => <RunTabD run={run} />} />;
      case "E":
        return <VariantE key="E" dock={docks.E} onDock={onDock} />;
    }
  })();

  return (
    <SurfaceContext.Provider value={value}>
      <ClockContext.Provider value={now}>
        {shell}
        {import.meta.env.DEV && (
          <ReviewChrome
            variants={VARIANTS}
            current={route.selected}
            onCycle={route.cycle}
            onSelect={route.select}
            scenario={scenario}
            onScenario={loadScenario}
            review={review}
            onReview={setReview}
            canAdvance={state.runs.some((run) => run.paused)}
            onAdvance={() => dispatch({ type: "advance", now: Date.now() })}
            onResetDock={() => dispatchDock({ variant, transition: "reset" })}
          />
        )}
      </ClockContext.Provider>
    </SurfaceContext.Provider>
  );
}

const COMPLETION_FIELDS = [
  "vendor_id", "pickup_at", "dropoff_at", "passenger_count", "trip_distance", "fare_amount", "fare_decimal",
  "payment", "payment.type", "payment.tip_amount", "pickup_location", "pickup_location.zone_id", "pickup_location.borough",
  "route_segments", "trip_id", "is_airport", "note",
];

const completions = new WeakMap<object, SurfaceContextValue["completion"]>();
function completionOf(tables: readonly SqlCompletionTable[]): SurfaceContextValue["completion"] {
  let known = completions.get(tables);
  if (!known) {
    known = { fields: COMPLETION_FIELDS, tables };
    completions.set(tables, known);
  }
  return known;
}
