// PROTOTYPE / THROWAWAY (issue #651). The in-memory Run simulator every
// variant shares, so the variants differ only in how they lay the same states
// out. Nothing here calls a Worker: a Run's Results, Plan and Profile replay
// the one recorded Browser Mock Run (`job-37`, DataFusion 55.1.0), or the
// labelled DuckDB sample rows for the wide and long statements. The rules
// marked PENDING are placeholders for "Query draft, current execution and
// historical Run identity" (#652) and must not be read as decided.
import {
  Bool,
  Field,
  Float64,
  Int16,
  Int32,
  Int64,
  List,
  Table,
  TimestampMicrosecond,
  Uint64,
  Utf8,
  vectorFromArray,
  type DataType,
  type Vector,
} from "apache-arrow";
import { MAX_NAVIGATION_LOCATIONS } from "../../src/workbench/navigationHistory";
import type { QueryFailure, QueryRun, ResultColumn } from "../../src/types";
import samples from "./sampleResults.json";

export const RECORDED_SQL = "SELECT pickup_location.borough AS borough, date_trunc('day', pickup_at) AS pickup_day, count(*) AS trips, round(avg(trip_distance), 2) AS avg_distance, max(fare_amount) AS max_fare, array_agg(DISTINCT payment['type']) AS payment_types, min(trip_id) AS first_trip FROM data GROUP BY 1, 2 ORDER BY trips DESC, borough, pickup_day";
export const EDITED_SQL = RECORDED_SQL.replace(" FROM data GROUP BY", " FROM data WHERE is_airport GROUP BY");
export const FAILING_SQL = RECORDED_SQL.replace("max(fare_amount)", "max(fare_amout)");
export const WIDE_SQL = samples.wide.sql;
export const LONG_SQL = samples.long.sql;
export const SAMPLE_PROVENANCE = samples.provenance;
/** The typo that makes an interactive Run fail, as the README says. */
export const FAILING_TOKEN = "fare_amout";

export type EvidenceKind = "recorded" | "wide" | "long";
export type RunState = "queued" | "running" | "canceling" | "succeeded" | "failed" | "canceled";

export interface ProtoRun {
  readonly id: string;
  readonly ordinal: number;
  /** Run Input: frozen at submit, never the draft. */
  readonly sql: string;
  /** Run Input: the collection choice frozen at submit. */
  readonly metrics: boolean;
  readonly state: RunState;
  readonly submittedAt: number;
  readonly startedAt: number | null;
  readonly endedAt: number | null;
  readonly evidence: EvidenceKind;
  readonly outcome: "succeed" | "fail";
  readonly slow: boolean;
  readonly queueFirst: boolean;
  /** A preset holds its pending Run until Advance; a live Run never pauses. */
  readonly paused: boolean;
}

export interface SurfaceState {
  readonly draft: string;
  /** The collection choice for the next Run. Default on. Its memory scope is PENDING (#652). */
  readonly metrics: boolean;
  /** Newest first. */
  readonly runs: readonly ProtoRun[];
  /** The one Run whose evidence the surface draws. PENDING (#652): which Run that is after each outcome. */
  readonly shownRunId: string | null;
  readonly nextOrdinal: number;
  /** Run Tabs opened beside the File Tab, by Run id. */
  readonly runTabs: readonly string[];
  /** "query" for the File Tab's Query page, or an open Run Tab's Run id: the focused Tab. */
  readonly activeTab: string;
  /** The Tabs shown, for Back (⌃-) and Forward (⌃⇧-); `entries[cursor]` is `activeTab`. */
  readonly history: TabHistory;
  /** A transient note the surface may show once, e.g. a cancel. */
  readonly note: { readonly runId: string; readonly kind: "canceled" } | null;
}

export interface ReviewOptions {
  readonly workerBusy: boolean;
  readonly nextOutcome: "succeed" | "fail";
  readonly slow: boolean;
  /** Today's behaviour: every success also opens a Run Tab (not activated). A–D only. */
  readonly runTabOnSuccess: boolean;
  readonly pendingMarks: boolean;
}

export const DEFAULT_REVIEW: ReviewOptions = {
  workerBusy: false,
  nextOutcome: "succeed",
  slow: false,
  runTabOnSuccess: false,
  pendingMarks: true,
};

/**
 * Back and Forward over the Tabs shown, as ⌃- and ⌃⇧- move between pages
 * today: a visit drops the forward branch, closing a Tab drops its entries,
 * and the length is bounded as `navigationHistory.ts` bounds it.
 */
export interface TabHistory {
  readonly entries: readonly string[];
  readonly cursor: number;
}

/** Which Runs open a Run Tab by themselves, and whether the view jumps to it. */
export interface RunTabPolicy {
  readonly open: "off" | "submit" | "success";
  readonly focus: boolean;
}

export type SurfaceAction =
  | { type: "draft"; sql: string }
  | { type: "metrics"; on: boolean }
  | { type: "submit"; review: ReviewOptions; tabs: RunTabPolicy; now: number }
  | { type: "start"; runId: string; now: number }
  | { type: "finish"; runId: string; now: number; tabs: RunTabPolicy }
  | { type: "cancel"; runId: string }
  | { type: "canceled"; runId: string; now: number }
  | { type: "advance"; now: number }
  | { type: "show"; runId: string }
  | { type: "useSql"; runId: string }
  | { type: "openTab"; runId: string }
  | { type: "closeTab"; runId: string }
  | { type: "activateTab"; tab: string }
  | { type: "navigate"; direction: "back" | "forward" }
  | { type: "seedTabs"; tabs: RunTabPolicy }
  | { type: "dismissNote" }
  | { type: "load"; state: SurfaceState };

export const isPending = (run: ProtoRun) => run.state === "queued" || run.state === "running" || run.state === "canceling";

export function pendingRun(state: SurfaceState): ProtoRun | null {
  return state.runs.find(isPending) ?? null;
}

export function shownRun(state: SurfaceState): ProtoRun | null {
  return state.runs.find((run) => run.id === state.shownRunId) ?? null;
}

/** The newest succeeded Run before `run`, for "back to Run K". */
export function previousSuccess(state: SurfaceState, run: ProtoRun | null): ProtoRun | null {
  const from = run === null ? 0 : state.runs.indexOf(run) + 1;
  return state.runs.slice(from).find((item) => item.state === "succeeded") ?? null;
}

export function runName(run: ProtoRun): string {
  return `Run ${run.ordinal}`;
}

const normal = (sql: string) => sql.replace(/\s+/g, " ").trim();
export function sqlDiffers(draft: string, run: ProtoRun | null): boolean {
  return run !== null && normal(draft) !== normal(run.sql);
}

export function firstLine(sql: string): string {
  const line = sql.split("\n").map((text) => text.trim()).find((text) => text.length > 0 && !text.startsWith("--"));
  return line ?? sql.trim();
}

export function evidenceFor(sql: string): EvidenceKind {
  const text = normal(sql);
  if (text === normal(WIDE_SQL)) return "wide";
  if (text === normal(LONG_SQL)) return "long";
  return "recorded";
}

/** The Run's duration in ms: the recorded Run's own, or the simulated time. */
export function runDuration(run: ProtoRun, now: number): number {
  if (run.state === "succeeded" && run.evidence === "recorded" && !run.slow) return 1_842;
  const start = run.startedAt ?? run.submittedAt;
  return Math.max(0, (run.endedAt ?? now) - start);
}

function freshRun(state: SurfaceState, review: ReviewOptions, now: number, sql = state.draft, metrics = state.metrics): ProtoRun {
  const outcome = review.nextOutcome === "fail" || sql.includes(FAILING_TOKEN) ? "fail" : "succeed";
  return {
    id: `proto-run-${state.nextOrdinal}`,
    ordinal: state.nextOrdinal,
    sql,
    metrics,
    state: review.workerBusy ? "queued" : "running",
    submittedAt: now,
    startedAt: review.workerBusy ? null : now,
    endedAt: null,
    evidence: evidenceFor(sql),
    outcome,
    slow: review.slow,
    queueFirst: review.workerBusy,
    paused: false,
  };
}

function replace(state: SurfaceState, runId: string, update: (run: ProtoRun) => ProtoRun): SurfaceState {
  return { ...state, runs: state.runs.map((run) => (run.id === runId ? update(run) : run)) };
}

/** Show one Tab; showing another than the current one is a visit Back returns from. */
function showTab(state: SurfaceState, tab: string): SurfaceState {
  if (state.activeTab === tab) return state;
  const entries = [...state.history.entries.slice(0, state.history.cursor + 1), tab].slice(-MAX_NAVIGATION_LOCATIONS);
  return { ...state, activeTab: tab, history: { entries, cursor: entries.length - 1 } };
}

/** Open one Run's Tab after the others, and jump to it when asked. */
function openRunTab(state: SurfaceState, runId: string, focus: boolean): SurfaceState {
  const runTabs = state.runTabs.includes(runId) ? state.runTabs : [...state.runTabs, runId];
  const opened = { ...state, runTabs };
  return focus ? showTab(opened, runId) : opened;
}

/**
 * After a close: the closed Tab's entries go, the current entry becomes the
 * Tab now shown without counting as a visit, and neighbours that became the
 * same Tab merge.
 */
function pruneHistory(history: TabHistory, open: (tab: string) => boolean, current: string): TabHistory {
  const entries: string[] = [];
  let cursor = 0;
  history.entries.forEach((tab, index) => {
    const kept = index === history.cursor ? current : open(tab) ? tab : null;
    if (kept !== null && entries[entries.length - 1] !== kept) entries.push(kept);
    if (index === history.cursor) cursor = entries.length - 1;
  });
  return { entries, cursor };
}

/** Which Runs would have opened a Tab by themselves under `tabs`. */
function opensTab(run: ProtoRun, tabs: RunTabPolicy): boolean {
  if (tabs.open === "submit") return true;
  if (tabs.open === "success") return run.state === "succeeded";
  return false;
}

/**
 * The Run Tabs a Session would hold had every Run so far opened under
 * `tabs`: each qualifying Run's Tab, oldest first. When the policy jumps to
 * new Tabs, the last ⌘↩ left the reader on the newest Run's page, or back in
 * the editor if the SQL changed since; Back retraces that.
 */
export function seedRunTabs(state: SurfaceState, tabs: RunTabPolicy): SurfaceState {
  const runTabs = [...state.runs].reverse().filter((run) => opensTab(run, tabs)).map((run) => run.id);
  const newest = runTabs[runTabs.length - 1] ?? null;
  const entries = !tabs.focus || newest === null ? ["query"]
    : sqlDiffers(state.draft, state.runs.find((run) => run.id === newest) ?? null) ? ["query", newest, "query"]
    : ["query", newest];
  return { ...state, runTabs, activeTab: entries[entries.length - 1], history: { entries, cursor: entries.length - 1 } };
}

export function reduceSurface(state: SurfaceState, action: SurfaceAction): SurfaceState {
  switch (action.type) {
    case "draft":
      return { ...state, draft: action.sql };
    case "metrics":
      return { ...state, metrics: action.on };
    case "submit": {
      if (pendingRun(state) !== null || !state.draft.trim()) return state;
      const run = freshRun(state, action.review, action.now);
      // PENDING (#652): the surface keeps drawing the Run it showed while the new one waits and runs.
      const next = showTab({ ...state, runs: [run, ...state.runs], nextOrdinal: state.nextOrdinal + 1, note: null }, "query");
      // E: the new Run's page opens at once, the view jumps to it, and it fills in when the Run ends.
      return action.tabs.open === "submit" ? openRunTab(next, run.id, action.tabs.focus) : next;
    }
    case "start":
      return replace(state, action.runId, (run) => (run.state === "queued" ? { ...run, state: "running", startedAt: action.now } : run));
    case "finish": {
      const run = state.runs.find((item) => item.id === action.runId);
      if (!run || run.state !== "running") return state;
      const ended: ProtoRun = { ...run, state: run.outcome === "fail" ? "failed" : "succeeded", endedAt: action.now };
      const next = replace(state, run.id, () => ended);
      // PENDING (#652): a finished Run, success or failure, becomes the shown Run.
      const shown: SurfaceState = { ...next, shownRunId: ended.id };
      return action.tabs.open === "success" && ended.state === "succeeded"
        ? openRunTab(shown, ended.id, action.tabs.focus)
        : shown;
    }
    case "cancel":
      // A held preset Run cancels like a live one.
      return replace(state, action.runId, (run) => (run.state === "queued" || run.state === "running" ? { ...run, state: "canceling", paused: false } : run));
    case "canceled": {
      const next = replace(state, action.runId, (run) => (run.state === "canceling" ? { ...run, state: "canceled", endedAt: action.now } : run));
      // PENDING (#652): a cancel leaves the shown Run where it was.
      return { ...next, note: { runId: action.runId, kind: "canceled" } };
    }
    case "advance":
      // One step per press: a held queued Run starts (still held), a held running Run is let go to finish.
      return {
        ...state,
        runs: state.runs.map((run) => {
          if (!run.paused) return run;
          if (run.state === "queued") return { ...run, state: "running", startedAt: action.now };
          return { ...run, paused: false };
        }),
      };
    case "show":
      return showTab({ ...state, shownRunId: action.runId, note: null }, "query");
    case "useSql": {
      const run = state.runs.find((item) => item.id === action.runId);
      // Explicit only: picking a Run never rewrites the draft on its own.
      return run ? showTab({ ...state, draft: run.sql }, "query") : state;
    }
    case "openTab":
      return openRunTab(state, action.runId, true);
    case "closeTab": {
      const runTabs = state.runTabs.filter((id) => id !== action.runId);
      const activeTab = state.activeTab === action.runId ? "query" : state.activeTab;
      const history = pruneHistory(state.history, (tab) => tab === "query" || runTabs.includes(tab), activeTab);
      return { ...state, runTabs, activeTab, history };
    }
    case "activateTab":
      return showTab(state, action.tab);
    case "navigate": {
      const cursor = state.history.cursor + (action.direction === "back" ? -1 : 1);
      const tab = state.history.entries[cursor];
      return tab === undefined ? state : { ...state, activeTab: tab, history: { ...state.history, cursor } };
    }
    case "seedTabs":
      return seedRunTabs(state, action.tabs);
    case "dismissNote":
      return { ...state, note: null };
    case "load":
      return action.state;
  }
}

// ---------------------------------------------------------------------------
// Scenario presets: the same states for every variant.

export type ScenarioKey =
  | "fresh"
  | "succeeded"
  | "edited"
  | "queued"
  | "running"
  | "failed"
  | "canceled"
  | "metricsOff"
  | "longSql"
  | "wide"
  | "history";

export const SCENARIOS: ReadonlyArray<{ key: ScenarioKey; label: string; hint: string }> = [
  { key: "fresh", label: "No Run yet", hint: "A Session whose Query has not run" },
  { key: "succeeded", label: "Succeeded", hint: "Run 1 succeeded with metrics (recorded evidence)" },
  { key: "edited", label: "SQL edited after the Run", hint: "The draft now differs from Run 1's frozen SQL" },
  { key: "queued", label: "Queued", hint: "Run 2 waits for Worker capacity; held until Advance" },
  { key: "running", label: "Running", hint: "Run 2 executes; held until Advance — try Cancel" },
  { key: "failed", label: "Failed", hint: "Run 2 could not be planned (sample failure)" },
  { key: "canceled", label: "Canceled", hint: "Run 2 was canceled; Run 1 stays shown" },
  { key: "metricsOff", label: "Metrics off", hint: "Run 2 ran with collection turned off" },
  { key: "longSql", label: "Long SQL", hint: "A 41-line statement (sample rows)" },
  { key: "wide", label: "Wide result", hint: "13 columns, 200 rows (sample rows)" },
  { key: "history", label: "Several Runs", hint: "Five Runs in this Session, every outcome" },
];

const BASE: SurfaceState = {
  draft: RECORDED_SQL,
  metrics: true,
  runs: [],
  shownRunId: null,
  nextOrdinal: 1,
  runTabs: [],
  activeTab: "query",
  history: { entries: ["query"], cursor: 0 },
  note: null,
};

function done(ordinal: number, sql: string, ago: number, now: number, extra: Partial<ProtoRun> = {}): ProtoRun {
  const startedAt = now - ago;
  return {
    id: `proto-run-${ordinal}`,
    ordinal,
    sql,
    metrics: true,
    state: "succeeded",
    submittedAt: startedAt,
    startedAt,
    endedAt: startedAt + 1_842,
    evidence: evidenceFor(sql),
    outcome: "succeed",
    slow: false,
    queueFirst: false,
    paused: false,
    ...extra,
  };
}

export function scenarioState(key: ScenarioKey, now: number): SurfaceState {
  const run1 = done(1, RECORDED_SQL, 95_000, now);
  const after = (runs: ProtoRun[], shown: ProtoRun, patch: Partial<SurfaceState> = {}): SurfaceState => ({
    ...BASE,
    runs,
    shownRunId: shown.id,
    nextOrdinal: runs.length + 1,
    ...patch,
  });
  switch (key) {
    case "fresh":
      return BASE;
    case "succeeded":
      return after([run1], run1);
    case "edited":
      return after([run1], run1, { draft: EDITED_SQL });
    case "queued": {
      const run2: ProtoRun = { ...done(2, EDITED_SQL, 4_000, now), state: "queued", startedAt: null, endedAt: null, queueFirst: true, paused: true };
      return after([run2, run1], run1, { draft: EDITED_SQL });
    }
    case "running": {
      const run2: ProtoRun = { ...done(2, EDITED_SQL, 3_200, now), state: "running", endedAt: null, paused: true };
      return after([run2, run1], run1, { draft: EDITED_SQL });
    }
    case "failed": {
      const run2: ProtoRun = { ...done(2, FAILING_SQL, 6_000, now), state: "failed", endedAt: now - 5_640, outcome: "fail" };
      return after([run2, run1], run2, { draft: FAILING_SQL });
    }
    case "canceled": {
      const run2: ProtoRun = { ...done(2, EDITED_SQL, 9_000, now), state: "canceled", endedAt: now - 4_880 };
      return after([run2, run1], run1, { draft: EDITED_SQL, note: { runId: run2.id, kind: "canceled" } });
    }
    case "metricsOff": {
      const run2 = done(2, EDITED_SQL, 20_000, now, { metrics: false });
      return after([run2, run1], run2, { draft: EDITED_SQL, metrics: false });
    }
    case "longSql": {
      const run = done(1, LONG_SQL, 40_000, now);
      return after([run], run, { draft: LONG_SQL });
    }
    case "wide": {
      const run = done(1, WIDE_SQL, 40_000, now);
      return after([run], run, { draft: WIDE_SQL });
    }
    case "history": {
      const r1 = done(1, WIDE_SQL, 600_000, now);
      const r2 = done(2, RECORDED_SQL, 420_000, now, { metrics: false });
      const r3: ProtoRun = { ...done(3, FAILING_SQL, 300_000, now), state: "failed", endedAt: now - 299_640, outcome: "fail" };
      const r4: ProtoRun = { ...done(4, LONG_SQL, 180_000, now), state: "canceled", endedAt: now - 171_500 };
      const r5 = done(5, EDITED_SQL, 30_000, now);
      return after([r5, r4, r3, r2, r1], r5, { draft: EDITED_SQL });
    }
  }
}

// ---------------------------------------------------------------------------
// Evidence: a QueryRun the production components can draw, per Run.

const ARROW_TYPES: Record<string, () => DataType> = {
  uint64: () => new Uint64(),
  int64: () => new Int64(),
  int32: () => new Int32(),
  int16: () => new Int16(),
  float64: () => new Float64(),
  utf8: () => new Utf8(),
  bool: () => new Bool(),
  timestampUs: () => new TimestampMicrosecond("UTC"),
  listUtf8: () => new List(new Field("item", new Utf8(), true)),
};

interface SampleSet {
  readonly sql: string;
  readonly columns: ReadonlyArray<{ name: string; type: string; typeFamily: string; arrow: string }>;
  readonly rows: ReadonlyArray<ReadonlyArray<unknown>>;
}

function sampleTable(sample: SampleSet): Table {
  const vectors: Record<string, Vector> = {};
  sample.columns.forEach((column, index) => {
    const values = sample.rows.map((row) => {
      const value = row[index];
      if (value === null || value === undefined) return null;
      if (column.arrow === "uint64" || column.arrow === "int64") return BigInt(value as string);
      // apache-arrow's Timestamp setter takes milliseconds.
      if (column.arrow === "timestampUs") return (value as number) / 1_000;
      return value;
    });
    vectors[column.name] = vectorFromArray(values, ARROW_TYPES[column.arrow]()) as Vector;
  });
  return new Table(vectors);
}

const tables = new Map<EvidenceKind, Table>();
function rowsOf(kind: Exclude<EvidenceKind, "recorded">): { table: Table; columns: ResultColumn[] } {
  const sample = samples[kind] as SampleSet;
  let table = tables.get(kind);
  if (!table) {
    table = sampleTable(sample);
    tables.set(kind, table);
  }
  return {
    table,
    columns: sample.columns.map((column) => ({ name: column.name, type: column.type, typeFamily: column.typeFamily }) as ResultColumn),
  };
}

const evidenceCache = new Map<string, QueryRun>();

/**
 * The QueryRun one succeeded prototype Run draws. Collection off keeps the
 * plan-only phases and drops the executed artifact that carries the metrics;
 * PENDING (#653): what a Run without collection actually keeps.
 */
export function evidenceOf(run: ProtoRun, recorded: QueryRun): QueryRun {
  const key = `${run.id}:${run.sql.length}:${run.metrics}:${run.evidence}`;
  const known = evidenceCache.get(key);
  if (known) return known;
  const planEvidence = run.metrics
    ? recorded.planEvidence
    : {
        ...recorded.planEvidence,
        artifacts: recorded.planEvidence.artifacts.filter((artifact) => artifact.phase.nativeId !== "physical.executed"),
        warnings: [],
      };
  let rows: Pick<QueryRun, "table" | "columns" | "totalRows" | "coverage" | "batches" | "totalBatches"> = recorded;
  if (run.evidence !== "recorded") {
    const sample = rowsOf(run.evidence);
    rows = {
      table: sample.table,
      columns: sample.columns,
      totalRows: sample.table.numRows,
      totalBatches: 1,
      batches: [],
      coverage: { ...recorded.coverage, totalRows: sample.table.numRows, retainedRows: sample.table.numRows, retainedBatchSummaries: 0 },
    };
  }
  const evidence: QueryRun = {
    ...recorded,
    ...rows,
    runId: run.id,
    displayOrdinal: run.ordinal,
    sql: run.sql,
    durationMs: runDuration(run, run.endedAt ?? run.submittedAt),
    planEvidence,
  };
  evidenceCache.set(key, evidence);
  return evidence;
}

export function sampleFailure(run: ProtoRun): QueryFailure {
  const typo = run.sql.includes(FAILING_TOKEN);
  return {
    message: "This SQL could not be planned.",
    code: "queryPlanningFailed",
    subject: null,
    diagnostic: {
      message: typo
        ? "Schema error: No field named fare_amout. Valid fields are data.vendor_id, data.pickup_at, data.dropoff_at, data.passenger_count, data.trip_distance, data.fare_amount, data.fare_decimal, data.payment, data.pickup_location, data.route_segments, data.trip_id, data.is_airport, data.note."
        : "Execution error: prototype failure requested by the review chrome (Next run: fail).",
      stage: "planning",
      truncated: false,
    },
    detailOmitted: false,
  };
}

/** Metric observations one Run carries, for the counts on entry points. */
export function metricCount(query: QueryRun): number {
  return query.planEvidence.artifacts.reduce(
    (sum, artifact) => sum + artifact.projections.reduce((inner, projection) => inner + projection.nodes.reduce((n, node) => n + node.metrics.length, 0), 0),
    0,
  );
}
