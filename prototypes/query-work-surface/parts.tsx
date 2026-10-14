// PROTOTYPE / THROWAWAY (issue #651). The leaf pieces the four variants
// compose: the production SQL editor, Arrow grid, Plan Map / Raw and Metric
// Profile, plus small status and control pieces. Layout lives in each variant,
// never here.
import {
  createContext,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent as ReactKeyboardEvent,
  type RefObject,
  type ReactNode,
} from "react";
import { useI18n } from "../../src/i18n";
import type { PlanArtifact, QueryRun } from "../../src/types";
import { SqlEditor, SqlHighlightedCode } from "../../src/components/sql-editor/SqlEditor";
import type { SqlCompletionSchema } from "../../src/components/sql-editor/sqlCompletionModel";
import { ArrowGrid } from "../../src/components/table/ArrowGrid";
import { PlanMapView } from "../../src/components/plan/PlanMapView";
import { PlanRawView } from "../../src/components/plan/PlanRawView";
import { MetricProfileView } from "../../src/components/plan/MetricProfileView";
import { PlanCaptureWarnings } from "../../src/components/plan/PlanCaptureWarnings";
import { PlanEvidenceBadge } from "../../src/components/plan/PlanEvidenceBadge";
import { operatorProjection } from "../../src/components/plan/planModel";
import { QueryFailureAlert } from "../../src/components/query/QueryFailureAlert";
import { WorkbenchIcon } from "../../src/components/primitives/WorkbenchIcon";
import { Spinner } from "../../src/components/primitives/Spinner";
import { cx } from "../../src/shared/classNames";
import {
  evidenceOf,
  firstLine,
  isPending,
  metricCount,
  pendingRun,
  previousSuccess,
  runDuration,
  runName,
  sampleFailure,
  shownRun,
  sqlDiffers,
  SAMPLE_PROVENANCE,
  type ProtoRun,
  type ReviewOptions,
  type SurfaceAction,
  type SurfaceState,
} from "./model";

export type EvidenceView = "results" | "plan" | "profile";

export interface PlanSelection {
  readonly artifactId: string | null;
  readonly nodeId: string | null;
}

export interface SurfaceContextValue {
  readonly state: SurfaceState;
  readonly dispatch: (action: SurfaceAction) => void;
  readonly review: ReviewOptions;
  readonly recorded: QueryRun;
  readonly sourceName: string;
  readonly completion: SqlCompletionSchema;
  readonly selection: PlanSelection;
  readonly select: (selection: PlanSelection) => void;
  run(): void;
  cancel(): void;
}

export const SurfaceContext = createContext<SurfaceContextValue | null>(null);

/** The Window clock, ticking only while a Run is pending; kept apart so only status text re-renders. */
export const ClockContext = createContext<number>(0);
export function useNow(): number {
  return useContext(ClockContext) || Date.now();
}

export function useSurface(): SurfaceContextValue {
  const value = useContext(SurfaceContext);
  if (value === null) throw new Error("useSurface outside the prototype surface");
  return value;
}

/** The evidence a succeeded Run draws, or null. */
export function useEvidence(run: ProtoRun | null): QueryRun | null {
  const { recorded } = useSurface();
  return useMemo(() => (run !== null && run.state === "succeeded" ? evidenceOf(run, recorded) : null), [recorded, run]);
}

export function focusEditor(): void {
  document.querySelector<HTMLElement>(".qws-sql .cm-content")?.focus();
}

/**
 * ⌘↩ runs, ⌘. cancels and ⌘1/⌘2/⌘3 (or ⌃1–3) pick Results, Plan or
 * Profile, wherever focus is in the surface, the SQL editor included.
 * Captured above CodeMirror, whose own Mod-Enter would insert a blank line.
 */
export function SurfaceKeys({ onView, runs = true, children, className }: {
  onView?: (view: EvidenceView) => void;
  /** Whether ⌘↩ runs the editor's SQL from here; E's Run pages leave it to the editor. */
  runs?: boolean;
  children: ReactNode;
  className?: string;
}) {
  const { run, cancel } = useSurface();
  const onKeyDownCapture = (event: ReactKeyboardEvent<HTMLDivElement>) => {
    const mod = event.metaKey || event.ctrlKey;
    if (!mod || event.altKey) return;
    if (event.key === "Enter" && runs) {
      event.preventDefault();
      event.stopPropagation();
      run();
      return;
    }
    if (event.key === ".") {
      event.preventDefault();
      event.stopPropagation();
      cancel();
      return;
    }
    const views: Record<string, EvidenceView> = { "1": "results", "2": "plan", "3": "profile" };
    const view = views[event.key];
    if (view && onView && !event.shiftKey) {
      event.preventDefault();
      event.stopPropagation();
      onView(view);
    }
  };
  return <div className={cx("qws-keys", className)} onKeyDownCapture={onKeyDownCapture}>{children}</div>;
}

// ---------------------------------------------------------------------------
// Review-only marks (drawn in the harness's colours, never the product's).

const TICKETS = {
  652: "Query draft, current execution and historical Run identity",
  653: "Optional metrics collection: completion, failure and cancel semantics",
  654: "Saving, reading and releasing complete metrics",
  655: "Reading and locating the complete Plan and metrics",
} as const;

export function PendingMark({ ticket, children }: { ticket: keyof typeof TICKETS; children: ReactNode }) {
  const { review } = useSurface();
  if (!review.pendingMarks) return null;
  return (
    <span className="qws-pending" title={`Placeholder, not decided here. Owned by #${ticket}: ${TICKETS[ticket]}.`}>
      <span className="qws-pending__ticket">#{ticket}</span>
      <span className="qws-pending__text">{children}</span>
    </span>
  );
}

export function SampleMark({ run }: { run: ProtoRun }) {
  if (run.evidence === "recorded") return null;
  return <span className="qws-sample" title={SAMPLE_PROVENANCE}>Sample rows · DuckDB</span>;
}

// ---------------------------------------------------------------------------
// Controls.

export function RunButton({ label = "Run" }: { label?: string }) {
  const { state, run } = useSurface();
  const pending = pendingRun(state);
  const disabled = pending !== null || !state.draft.trim();
  return (
    <button
      type="button"
      className="data-action-button is-run"
      data-data-action="run"
      aria-busy={pending !== null}
      aria-keyshortcuts="Meta+Enter"
      disabled={disabled}
      title={pending ? `${runName(pending)} has not finished` : "Run (⌘↩)"}
      onClick={run}
    >
      {pending ? <Spinner /> : <WorkbenchIcon name="run" />}
      <span>{label}</span>
    </button>
  );
}

export function CancelButton({ label = "Cancel" }: { label?: string }) {
  const { state, cancel } = useSurface();
  const pending = pendingRun(state);
  if (pending === null) return null;
  return (
    <button type="button" className="qws-cancel" aria-keyshortcuts="Meta+." title="Cancel (⌘.)"
      disabled={pending.state === "canceling"} onClick={cancel}>
      <WorkbenchIcon name="close" />
      <span>{pending.state === "canceling" ? "Canceling…" : label}</span>
    </button>
  );
}

/** A: a labelled checkbox beside Run. */
export function MetricsCheckbox() {
  const { state, dispatch } = useSurface();
  return (
    <label className="qws-metrics-check" title="Collect the engine's metrics during the next Run. Turned off, the Run still returns Results and a Plan without runtime metrics.">
      <input type="checkbox" checked={state.metrics} onChange={(event) => dispatch({ type: "metrics", on: event.target.checked })} />
      <span>Collect metrics</span>
    </label>
  );
}

/** B: a two-state segmented control. */
export function MetricsSegmented() {
  const { state, dispatch } = useSurface();
  return (
    <span className="qws-metrics-segmented">
      <span className="qws-metrics-segmented__label" id="qws-metrics-label">Metrics</span>
      <span className="segmented-control" role="radiogroup" aria-labelledby="qws-metrics-label">
        <button type="button" role="radio" aria-checked={state.metrics} className={state.metrics ? "is-active" : ""}
          onClick={() => dispatch({ type: "metrics", on: true })}>On</button>
        <button type="button" role="radio" aria-checked={!state.metrics} className={!state.metrics ? "is-active" : ""}
          onClick={() => dispatch({ type: "metrics", on: false })}>Off</button>
      </span>
    </span>
  );
}

/** C: a pressed toggle button sharing Run's row. */
export function MetricsToggleButton() {
  const { state, dispatch } = useSurface();
  return (
    <button type="button" className="qws-metrics-toggle" aria-pressed={state.metrics}
      title={state.metrics ? "The next Run collects metrics. Press to run without them." : "The next Run collects no metrics. Press to collect them."}
      onClick={() => dispatch({ type: "metrics", on: !state.metrics })}>
      <span className={cx("codicon", state.metrics ? "codicon-pulse" : "codicon-circle-slash")} aria-hidden="true" />
      <span>{state.metrics ? "Metrics on" : "Metrics off"}</span>
    </button>
  );
}

/** D: a status-line item under the editor, as an editor's status bar holds its modes. */
export function MetricsStatusItem() {
  const { state, dispatch } = useSurface();
  return (
    <button type="button" className={cx("qws-status-item", !state.metrics && "is-off")} aria-pressed={state.metrics}
      title="Whether the next Run collects metrics. Click to switch."
      onClick={() => dispatch({ type: "metrics", on: !state.metrics })}>
      <span className={cx("codicon", state.metrics ? "codicon-pulse" : "codicon-circle-slash")} aria-hidden="true" />
      <span>Metrics: {state.metrics ? "On" : "Off"}</span>
    </button>
  );
}

// ---------------------------------------------------------------------------
// SQL.

export function SqlPane({ className }: { className?: string }) {
  const { state, dispatch, completion } = useSurface();
  return (
    <div className={cx("qws-sql", className)}>
      <SqlEditor documentId="qws-draft" ariaLabel="SQL query" value={state.draft} completion={completion}
        onChange={(sql) => dispatch({ type: "draft", sql })} />
    </div>
  );
}

export function BindingNote() {
  const { sourceName, completion } = useSurface();
  return (
    <div className="qws-binding" role="note" aria-label={`Table data represents the current file ${sourceName}`}>
      <code>data</code>
      <span className="qws-binding__arrow" aria-hidden="true"><WorkbenchIcon name="flow" /></span>
      <strong title={sourceName}>{sourceName}</strong>
      {completion.tables.length > 0 && (
        <span className="qws-binding__tables" title="Metadata tables: reading them reads nothing from the file">
          {completion.tables.map((table) => <code key={table.name}>{table.name}</code>)}
        </span>
      )}
    </div>
  );
}

/**
 * The frozen SQL of one Run, with the one explicit way to reuse it. E's Run
 * pages fold it to its first line, since the editor beside them usually holds
 * the same statement; Show SQL unfolds it.
 */
export function RunInput({ run, onClose, folded = false }: { run: ProtoRun; onClose?: () => void; folded?: boolean }) {
  const { state, dispatch } = useSurface();
  const [open, setOpen] = useState(!folded);
  const differs = sqlDiffers(state.draft, run);
  return (
    <div className={cx("qws-run-input", !open && "is-folded")} role="group" aria-label={`${runName(run)} SQL`}>
      <div className="qws-run-input__head">
        <span className="qws-run-input__title"><strong>{runName(run)}</strong> ran this SQL{run.metrics ? "" : " without metrics"}</span>
        {!open && <code className="qws-run-input__line" title={run.sql}>{firstLine(run.sql)}</code>}
        <span className="qws-run-input__actions">
          {folded && (
            <button type="button" className="control-button" aria-expanded={open} onClick={() => setOpen((value) => !value)}>
              {open ? "Hide SQL" : "Show SQL"}
            </button>
          )}
          <button type="button" className="control-button" disabled={!differs}
            title={differs ? "Replace the editor's SQL with this Run's" : "The editor already holds this SQL"}
            onClick={() => dispatch({ type: "useSql", runId: run.id })}>Use this SQL</button>
          {onClose && <button type="button" className="control-button" onClick={onClose} aria-label="Close"><WorkbenchIcon name="close" /></button>}
        </span>
      </div>
      {open && <SqlHighlightedCode className="qws-run-input__code" value={run.sql} />}
    </div>
  );
}

export function DraftChanged({ run }: { run: ProtoRun | null }) {
  const { state } = useSurface();
  const [open, setOpen] = useState(false);
  if (run === null || !sqlDiffers(state.draft, run)) return null;
  return (
    <span className="qws-draft-changed">
      <button type="button" className="qws-chip-button" aria-expanded={open} onClick={() => setOpen((value) => !value)}
        title={`The editor's SQL differs from ${runName(run)}'s. Press to see what ${runName(run)} ran.`}>
        <span className="codicon codicon-diff-modified" aria-hidden="true" />
        SQL changed since {runName(run)}
      </button>
      {open && (
        <span className="qws-popover"><RunInput run={run} onClose={() => setOpen(false)} /></span>
      )}
    </span>
  );
}

// ---------------------------------------------------------------------------
// Status.

export function useClock(active: boolean): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (!active) return undefined;
    setNow(Date.now());
    const timer = window.setInterval(() => setNow(Date.now()), 200);
    return () => window.clearInterval(timer);
  }, [active]);
  return now;
}

export function stateWords(run: ProtoRun): string {
  switch (run.state) {
    case "queued": return "Queued for worker capacity…";
    case "running": return "Running…";
    case "canceling": return "Canceling…";
    case "succeeded": return "Succeeded";
    case "failed": return "Failed";
    case "canceled": return "Canceled";
  }
}

export function StatusLight({ run }: { run: ProtoRun }) {
  if (isPending(run)) return <Spinner />;
  return <span className={cx("qws-light", `is-${run.state}`)} aria-hidden="true" />;
}

/** One Run's state on one line: what it is, how long, how much, and whether it measured. */
export function RunStatus({ run, detail = true, showSql = false, named = true }: {
  run: ProtoRun;
  detail?: boolean;
  showSql?: boolean;
  /** Whether to repeat the Run's name; a page already headed with it does not. */
  named?: boolean;
}) {
  const { formats } = useI18n();
  const { recorded } = useSurface();
  const now = useNow();
  const evidence = run.state === "succeeded" ? evidenceOf(run, recorded) : null;
  const duration = runDuration(run, now);
  return (
    <span className={cx("qws-run-status", `is-${run.state}`)} role="status" aria-live="polite">
      <StatusLight run={run} />
      {named && <strong>{runName(run)}</strong>}
      <span className="qws-run-status__state">{stateWords(run)}</span>
      <span className="qws-run-status__fact">{formats.duration(duration)}</span>
      {detail && evidence && <span className="qws-run-status__fact">{formats.number(evidence.totalRows)} rows</span>}
      {detail && run.state === "succeeded" && (
        <span className={cx("qws-run-status__fact", !run.metrics && "is-off")}>
          {run.metrics ? `${formats.number(metricCount(evidence!))} metrics` : "metrics not collected"}
        </span>
      )}
      {showSql && <code className="qws-run-status__sql" title={run.sql}>{firstLine(run.sql)}</code>}
    </span>
  );
}

/** A pending Run over the evidence of the shown one. */
export function PendingStrip({ shown }: { shown: ProtoRun | null }) {
  const { state } = useSurface();
  const pending = pendingRun(state);
  if (pending === null) return null;
  return (
    <div className="qws-pending-strip" role="status">
      <RunStatus run={pending} detail={false} />
      <span className="qws-pending-strip__note">
        {shown ? `Showing ${runName(shown)} until it finishes` : "Its Results, Plan and Profile appear here"}
      </span>
      <PendingMark ticket={652}>keeps the shown Run while a new one waits</PendingMark>
      <CancelButton />
    </div>
  );
}

export function CanceledNote() {
  const { state, dispatch } = useSurface();
  if (state.note === null) return null;
  const run = state.runs.find((item) => item.id === state.note!.runId);
  if (!run) return null;
  const shown = shownRun(state);
  return (
    <div className="qws-note" role="status">
      <span className="qws-light is-canceled" aria-hidden="true" />
      <span><strong>{runName(run)}</strong> was canceled; it kept no Results. {shown ? `Showing ${runName(shown)}.` : ""}</span>
      <PendingMark ticket={652}>a cancel leaves the shown Run</PendingMark>
      <button type="button" className="control-button" onClick={() => dispatch({ type: "dismissNote" })}>Dismiss</button>
    </div>
  );
}

// ---------------------------------------------------------------------------
// History.

export function HistoryMenu({ label = "Runs", onShow, pages = false }: {
  label?: string;
  /** Where picking a row goes; A–D make it the shown Run. */
  onShow?: (run: ProtoRun) => void;
  /** E: every Run has its own page, which picking its row opens. */
  pages?: boolean;
}) {
  const { state, dispatch } = useSurface();
  const openTab = (target: ProtoRun) => dispatch({ type: "openTab", runId: target.id });
  const show = pages ? openTab : onShow ?? ((target: ProtoRun) => dispatch({ type: "show", runId: target.id }));
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLSpanElement>(null);
  useEffect(() => {
    if (!open) return undefined;
    const close = (event: MouseEvent) => {
      if (!ref.current?.contains(event.target as Node)) setOpen(false);
    };
    window.addEventListener("mousedown", close);
    return () => window.removeEventListener("mousedown", close);
  }, [open]);
  if (state.runs.length === 0) return null;
  return (
    <span className="qws-history" ref={ref}>
      <button type="button" className="control-button" aria-expanded={open} aria-haspopup="menu" onClick={() => setOpen((value) => !value)}>
        <span className="codicon codicon-history" aria-hidden="true" />
        <span>{label} ({state.runs.length})</span>
        <WorkbenchIcon name="chevronDown" />
      </button>
      {open && (
        <span className="qws-history__menu" role="menu" onKeyDown={(event) => { if (event.key === "Escape") setOpen(false); }}>
          <span className="qws-history__caption">
            This Session's Runs, newest first
            <PendingMark ticket={652}>how many stay, and for how long</PendingMark>
          </span>
          {state.runs.map((run) => (
            <span key={run.id} className={cx("qws-history__row", run.id === (pages ? state.activeTab : state.shownRunId) && "is-shown")}>
              <button type="button" role="menuitem" className="qws-history__show"
                title={pages ? `Go to ${runName(run)}'s page` : undefined}
                onClick={() => { show(run); setOpen(false); }}>
                <RunStatus run={run} detail={false} showSql />
              </button>
              {!pages && (
                <button type="button" className="control-button" title={`Open ${runName(run)} in its own Run Tab`}
                  disabled={run.state !== "succeeded"}
                  onClick={() => { openTab(run); setOpen(false); }}>Open in Tab</button>
              )}
            </span>
          ))}
        </span>
      )}
    </span>
  );
}

// ---------------------------------------------------------------------------
// Evidence.

export function ResultsView({ query, run }: { query: QueryRun; run: ProtoRun }) {
  const { formats } = useI18n();
  return (
    <div className="qws-results">
      <div className="qws-results__grid">
        <ArrowGrid key={`${run.id}:${run.evidence}`} ariaLabel={`${runName(run)} Results`} table={query.table}
          columns={query.columns} cellCharacterLimit={query.coverage.cellCharacterLimit} height="fill" gridRenderKey={run.id} />
      </div>
      <div className="qws-results__foot">
        <span>{formats.number(query.coverage.retainedRows)} of {formats.number(query.totalRows)} rows · {formats.number(query.columns.length)} columns</span>
        <SampleMark run={run} />
      </div>
    </div>
  );
}

/**
 * The production capture-warnings band, folded to one line until asked for:
 * at a third of a pane's height it would decide every layout by itself. The
 * limits behind these warnings (64 metrics a node, 2048 nodes) are #654's.
 */
function CaptureWarnings({ query, artifact, onSelectNode }: { query: QueryRun; artifact: PlanArtifact; onSelectNode(nodeId: string): void }) {
  const [open, setOpen] = useState(false);
  const projection = operatorProjection(artifact);
  const shortfalls = projection?.nodes.reduce((sum, node) => sum + (node.shortfalls?.length ?? 0), 0) ?? 0;
  const count = query.planEvidence.warnings.length + artifact.warnings.length + (projection?.warnings.length ?? 0);
  if (count === 0 && shortfalls === 0) return null;
  return (
    <div className="qws-warnings">
      <button type="button" className="qws-warnings__toggle" aria-expanded={open} onClick={() => setOpen((value) => !value)}>
        <span className="codicon codicon-warning" aria-hidden="true" />
        <span>Capture warnings{shortfalls > 0 ? ` · ${shortfalls} operators hit a capture limit` : ""}</span>
        <WorkbenchIcon name={open ? "chevronDown" : "chevron"} />
      </button>
      <PendingMark ticket={654}>today's per-node capture limits</PendingMark>
      {open && (
        <div className="qws-warnings__band">
          <PlanCaptureWarnings runWarnings={query.planEvidence.warnings} artifact={artifact} projection={projection} onSelectNode={onSelectNode} />
        </div>
      )}
    </div>
  );
}

const SHORT_PHASE: Record<string, string> = {
  "logical.unoptimized": "Logical",
  "logical.optimized": "Optimized",
  "physical.planned": "Physical",
  "physical.executed": "Executed",
};

function executedArtifact(query: QueryRun): PlanArtifact | null {
  return query.planEvidence.artifacts.find((artifact) => artifact.phase.nativeId === "physical.executed") ?? null;
}

function sortedArtifacts(query: QueryRun): PlanArtifact[] {
  return [...query.planEvidence.artifacts].sort((left, right) => left.phase.order - right.phase.order);
}

/** Plan: its phases as Tabs, each as a Map or its Raw text. No metrics reading here; that is Profile. */
export function PlanView({ query, compact = false }: { query: QueryRun; compact?: boolean }) {
  const { selection, select } = useSurface();
  const artifacts = useMemo(() => sortedArtifacts(query), [query]);
  const preferred = executedArtifact(query) ?? artifacts.at(-1) ?? null;
  const [artifactId, setArtifactId] = useState<string | null>(null);
  const [view, setView] = useState<"map" | "raw">("map");
  const artifact = artifacts.find((item) => item.artifactId === artifactId) ?? preferred;
  if (artifact === null) return <div className="qws-empty"><p>This Run kept no plan.</p></div>;
  const projection = operatorProjection(artifact);
  const nodeId = selection.artifactId === artifact.artifactId ? selection.nodeId : null;
  const choose = (id: string) => select({ artifactId: artifact.artifactId, nodeId: id });
  return (
    <section className="panel plan-pane is-fill qws-plan" style={{ "--plan-pane-height": "100%" } as CSSProperties}>
      <div className="plan-pane__body">
        <div className="plan-pane__toolbar">
          <div className="plan-phase-tabs segmented-control" role="tablist" aria-label="Plan phase">
            {artifacts.map((item) => (
              <button key={item.artifactId} type="button" role="tab" aria-selected={item.artifactId === artifact.artifactId}
                className={item.artifactId === artifact.artifactId ? "is-active" : ""} onClick={() => setArtifactId(item.artifactId)}>
                <span title={item.phase.nativeName}>{compact ? SHORT_PHASE[item.phase.nativeId] ?? item.phase.nativeName : item.phase.nativeName}</span>
                {!compact && <small>{item.phase.nativeId}</small>}
              </button>
            ))}
          </div>
          <div className="plan-pane__view-controls">
            <div className="plan-view-tabs segmented-control" role="toolbar" aria-label="Plan view">
              <button type="button" aria-pressed={view === "map"} className={view === "map" ? "is-active" : ""}
                disabled={!projection} onClick={() => setView("map")}>Map</button>
              <button type="button" aria-pressed={view === "raw"} className={view === "raw" ? "is-active" : ""}
                onClick={() => setView("raw")}>Raw</button>
            </div>
            <PlanEvidenceBadge provenance="mock">Browser mock</PlanEvidenceBadge>
          </div>
        </div>
        <div className="plan-pane__artifact" role="tabpanel">
          <CaptureWarnings query={query} artifact={artifact} onSelectNode={(id) => { choose(id); setView("map"); }} />
          <div className="plan-pane__surface">
            {view === "raw" || !projection
              ? <PlanRawView artifact={artifact} height="fill" />
              : (
                <div className="plan-structured-view" role="region" aria-label="Map">
                  <div className="plan-structured-view__primary">
                    <PlanMapView projection={projection} selectedNodeId={nodeId} onSelectNode={choose} />
                  </div>
                </div>
              )}
          </div>
        </div>
      </div>
    </section>
  );
}

/** Profile: the executed plan's metrics by operator, or why there are none. */
export function ProfileView({ query, run }: { query: QueryRun; run: ProtoRun }) {
  const { selection, select, dispatch, run: runDraft } = useSurface();
  const artifact = executedArtifact(query);
  if (!run.metrics || artifact === null) {
    return (
      <div className="qws-empty qws-not-collected">
        <span className="codicon codicon-circle-slash" aria-hidden="true" />
        <strong>{runName(run)} collected no metrics</strong>
        <p>Collection was off when it ran. Its Results and its plan phases without runtime metrics are kept.</p>
        <PendingMark ticket={653}>what a Run without collection keeps</PendingMark>
        <button type="button" className="control-button" onClick={() => {
          // Three steps, in order: this Run's SQL, collection on, a new Run.
          dispatch({ type: "useSql", runId: run.id });
          dispatch({ type: "metrics", on: true });
          runDraft();
        }}>
          <WorkbenchIcon name="run" /> Run again with metrics
        </button>
      </div>
    );
  }
  const projection = operatorProjection(artifact);
  if (!projection) return <div className="qws-empty"><p>No operator projection.</p></div>;
  const nodeId = selection.artifactId === artifact.artifactId ? selection.nodeId : null;
  return (
    <section className="panel plan-pane is-fill qws-profile" style={{ "--plan-pane-height": "100%" } as CSSProperties}>
      <div className="plan-pane__body qws-profile__body">
        <div className="qws-profile__head">
          <span>Executed Physical Plan · {projection.nodes.length} operators</span>
          <PendingMark ticket={655}>deep metric reading and search</PendingMark>
          <PlanEvidenceBadge provenance="mock">Browser mock</PlanEvidenceBadge>
        </div>
        <CaptureWarnings query={query} artifact={artifact} onSelectNode={(id) => select({ artifactId: artifact.artifactId, nodeId: id })} />
        <div className="qws-profile__surface">
          <MetricProfileView projection={projection} selectedNodeId={nodeId}
            onSelectNode={(id) => select({ artifactId: artifact.artifactId, nodeId: id })}
            durationMs={query.durationMs} totalRows={query.totalRows} totalBatches={query.totalBatches} />
        </div>
      </div>
    </section>
  );
}

export function FailureView({ run, onShow, onEdit = focusEditor, mark, input = true }: {
  run: ProtoRun;
  /** Where "Show Run K's Results" goes; A–D make Run K the shown Run. */
  onShow?: (run: ProtoRun) => void;
  /** Where Edit SQL goes, or null when the page already carries it (E). */
  onEdit?: (() => void) | null;
  mark?: ReactNode;
  /** Whether to repeat the Run's SQL; a Run page already heads with it. */
  input?: boolean;
}) {
  const { state, dispatch } = useSurface();
  const back = previousSuccess(state, run);
  const show = onShow ?? ((target: ProtoRun) => dispatch({ type: "show", runId: target.id }));
  return (
    <div className="qws-failure">
      <QueryFailureAlert failure={sampleFailure(run)} tables={["data", "row_groups", "column_chunks", "pages"]} />
      <div className="qws-failure__actions">
        {onEdit !== null && <button type="button" className="control-button" onClick={onEdit}>Edit SQL</button>}
        {back && (
          <button type="button" className="control-button" onClick={() => show(back)}>
            Show {runName(back)}'s Results
          </button>
        )}
        <span className="qws-sample" title="The failure text is written for the prototype">Sample failure</span>
        {mark ?? <PendingMark ticket={652}>a failed Run becomes the shown Run</PendingMark>}
      </div>
      {input && <RunInput run={run} />}
    </div>
  );
}

export function CanceledView({ run, onShow }: { run: ProtoRun; onShow?: (run: ProtoRun) => void }) {
  const { state, dispatch } = useSurface();
  const now = useNow();
  const { formats } = useI18n();
  const back = previousSuccess(state, run);
  const show = onShow ?? ((target: ProtoRun) => dispatch({ type: "show", runId: target.id }));
  return (
    <div className="qws-empty">
      <span className="qws-light is-canceled" aria-hidden="true" />
      <strong>{runName(run)} was canceled after {formats.duration(runDuration(run, now))}</strong>
      <p>A canceled Run keeps no Results, Plan or Profile.</p>
      <PendingMark ticket={653}>what a canceled Run may keep</PendingMark>
      {back && <button type="button" className="control-button" onClick={() => show(back)}>Show {runName(back)}</button>}
    </div>
  );
}

export function EmptyView() {
  return (
    <div className="qws-empty">
      <WorkbenchIcon name="query" />
      <strong>No Run yet</strong>
      <p>Run the SQL (<kbd>⌘</kbd><kbd>↩</kbd>) to see its Results, Plan and Profile here.</p>
    </div>
  );
}

/** The counts each entry point carries, from the shown Run's evidence. */
export function entryCounts(query: QueryRun | null, run: ProtoRun | null): Record<EvidenceView, string | null> {
  if (query === null || run === null) return { results: null, plan: null, profile: null };
  return {
    results: String(query.totalRows),
    plan: `${query.planEvidence.artifacts.length} phases`,
    profile: run.metrics ? String(metricCount(query)) : "off",
  };
}

// ---------------------------------------------------------------------------
// Layout plumbing: a sash and an element's size.

export function useElementSize<T extends HTMLElement>(): [RefObject<T | null>, { width: number; height: number }] {
  const ref = useRef<T>(null);
  const [size, setSize] = useState({ width: 0, height: 0 });
  useEffect(() => {
    const element = ref.current;
    if (element === null) return undefined;
    const update = () => {
      const bounds = element.getBoundingClientRect();
      setSize((current) => (current.width === bounds.width && current.height === bounds.height ? current : { width: bounds.width, height: bounds.height }));
    };
    update();
    const observer = new ResizeObserver(update);
    observer.observe(element);
    return () => observer.disconnect();
  }, []);
  return [ref, size];
}

/** A sash: drag, or focus it and use the arrow keys; double-click resets. */
export function Sash({ orientation, label, onDrag, onReset }: {
  orientation: "horizontal" | "vertical";
  label: string;
  onDrag(delta: number): void;
  onReset?(): void;
}) {
  const last = useRef<number | null>(null);
  const horizontal = orientation === "horizontal";
  return (
    <div
      className={cx("qws-sash", horizontal ? "is-horizontal" : "is-vertical")}
      role="separator"
      aria-orientation={horizontal ? "horizontal" : "vertical"}
      aria-label={label}
      tabIndex={0}
      onPointerDown={(event) => {
        event.currentTarget.setPointerCapture(event.pointerId);
        last.current = horizontal ? event.clientY : event.clientX;
      }}
      onPointerMove={(event) => {
        if (last.current === null) return;
        const position = horizontal ? event.clientY : event.clientX;
        onDrag(position - last.current);
        last.current = position;
      }}
      onPointerUp={() => { last.current = null; }}
      onPointerCancel={() => { last.current = null; }}
      onDoubleClick={onReset}
      onKeyDown={(event) => {
        const step = event.shiftKey ? 64 : 16;
        if ((horizontal && event.key === "ArrowUp") || (!horizontal && event.key === "ArrowLeft")) { event.preventDefault(); onDrag(-step); }
        if ((horizontal && event.key === "ArrowDown") || (!horizontal && event.key === "ArrowRight")) { event.preventDefault(); onDrag(step); }
        if (event.key === "Enter" && onReset) { event.preventDefault(); onReset(); }
      }}
    />
  );
}

export const clamp = (value: number, min: number, max: number) => Math.min(Math.max(value, min), Math.max(min, max));
