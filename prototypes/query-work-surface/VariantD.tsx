// PROTOTYPE / THROWAWAY (issue #651). Variant D — Run log under the editor.
// Repeated querying is the organising idea: every Run of this Session is one
// line under the editor, newest first, with its own frozen SQL and outcome.
// One line is open at a time and fills the space below the editor with that
// Run's Results, Plan and Profile; a new Run joins the top while the open one
// stays readable. The collection mode sits in the editor's status line.
import { useState } from "react";
import { useI18n } from "../../src/i18n";
import { WorkbenchIcon } from "../../src/components/primitives/WorkbenchIcon";
import { cx } from "../../src/shared/classNames";
import { firstLine, isPending, runDuration, runName, sqlDiffers, type ProtoRun } from "./model";
import {
  BindingNote,
  CanceledView,
  CancelButton,
  clamp,
  EmptyView,
  entryCounts,
  FailureView,
  MetricsStatusItem,
  PendingMark,
  PlanView,
  ProfileView,
  ResultsView,
  RunButton,
  RunInput,
  RunStatus,
  Sash,
  SqlPane,
  StatusLight,
  stateWords,
  SurfaceKeys,
  useElementSize,
  useEvidence,
  useNow,
  useSurface,
  type EvidenceView,
} from "./parts";

const VIEWS: ReadonlyArray<{ id: EvidenceView; label: string }> = [
  { id: "results", label: "Results" },
  { id: "plan", label: "Plan" },
  { id: "profile", label: "Profile" },
];

function EntryBody({ run, view, onView, sqlToggle = true }: { run: ProtoRun; view: EvidenceView; onView(view: EvidenceView): void; sqlToggle?: boolean }) {
  const query = useEvidence(run);
  const [sql, setSql] = useState(false);
  if (isPending(run)) {
    return (
      <div className="qws-entry__waiting">
        <p>{stateWords(run)} Its Results, Plan and Profile open here when it finishes.</p>
        <PendingMark ticket={652}>the new line opens when its Run finishes</PendingMark>
      </div>
    );
  }
  if (run.state === "failed") return <div className="qws-entry__scroll"><FailureView run={run} /></div>;
  if (run.state === "canceled") return <CanceledView run={run} />;
  if (query === null) return null;
  const counts = entryCounts(query, run);
  return (
    <div className="qws-entry__evidence">
      <div className="qws-entry__tabs">
        <div className="qws-tabs is-compact" role="tablist" aria-label={`${runName(run)} evidence`}>
          {VIEWS.map((item, index) => (
            <button key={item.id} type="button" role="tab" aria-selected={view === item.id} title={`${item.label} (⌘${index + 1})`}
              className={cx("qws-tabs__tab", view === item.id && "is-active")} onClick={() => onView(item.id)}>
              <span>{item.label}</span>
              <span className={cx("qws-count", counts[item.id] === "off" && "is-off")}>{counts[item.id]}</span>
            </button>
          ))}
        </div>
        {sqlToggle && (
          <button type="button" className="qws-link-button" aria-expanded={sql} onClick={() => setSql((value) => !value)}>
            {sql ? "Hide SQL" : "Show SQL"}
          </button>
        )}
      </div>
      {sql && <RunInput run={run} />}
      <div className="qws-entry__view">
        {view === "results" ? <ResultsView query={query} run={run} />
          : view === "plan" ? <PlanView query={query} compact /> : <ProfileView query={query} run={run} />}
      </div>
    </div>
  );
}

function Entry({ run, open, view, onView, onToggle }: {
  run: ProtoRun;
  open: boolean;
  view: EvidenceView;
  onView(view: EvidenceView): void;
  onToggle(): void;
}) {
  const { formats } = useI18n();
  const { state, dispatch } = useSurface();
  const now = useNow();
  const query = useEvidence(run);
  const differs = sqlDiffers(state.draft, run);
  return (
    <section className={cx("qws-entry", open && "is-open", `is-${run.state}`)} role="listitem" aria-label={runName(run)}>
      <header className="qws-entry__head">
        <button type="button" className="qws-entry__toggle" aria-expanded={open} onClick={onToggle}>
          <WorkbenchIcon name={open ? "chevronDown" : "chevron"} />
          <StatusLight run={run} />
          <strong>{runName(run)}</strong>
          <code className="qws-entry__sql" title={run.sql}>{firstLine(run.sql)}</code>
        </button>
        <span className="qws-entry__facts">
          <span className={cx("qws-entry__state", `is-${run.state}`)}>{stateWords(run)}</span>
          <span>{formats.duration(runDuration(run, now))}</span>
          {query && <span>{formats.number(query.totalRows)} rows</span>}
          <span className={cx(!run.metrics && "is-off")}>{run.metrics ? "metrics" : "no metrics"}</span>
        </span>
        <span className="qws-entry__actions">
          {isPending(run) ? <CancelButton /> : (
            <>
              <button type="button" className="control-button" disabled={!differs}
                title={differs ? "Replace the editor's SQL with this Run's" : "The editor holds this SQL"}
                onClick={() => dispatch({ type: "useSql", runId: run.id })}>Use SQL</button>
              <button type="button" className="control-button" disabled={run.state !== "succeeded"}
                title={`Open ${runName(run)} in its own Run Tab`} onClick={() => dispatch({ type: "openTab", runId: run.id })}>Open in Tab</button>
            </>
          )}
        </span>
      </header>
      {open && <div className="qws-entry__body"><EntryBody run={run} view={view} onView={onView} /></div>}
    </section>
  );
}

export function VariantD() {
  const { state, dispatch } = useSurface();
  const [view, setView] = useState<EvidenceView>("results");
  const [ref, size] = useElementSize<HTMLDivElement>();
  const [editor, setEditor] = useState<number | null>(null);
  const available = Math.max(0, size.height);
  const editorHeight = clamp(editor ?? Math.round(available * 0.34), 58, available - 200);
  return (
    <SurfaceKeys onView={setView} className="qws-variant qws-d">
      <header className="qws-head">
        <h2>Query</h2>
        <BindingNote />
        <span className="qws-head__actions"><span className="control-row"><RunButton /></span></span>
      </header>
      <div className="qws-d__body" ref={ref}>
        <div className="qws-d__editor" style={{ height: editorHeight }}>
          <SqlPane />
          <div className="qws-d__status" role="group" aria-label="Editor status">
            <MetricsStatusItem />
            <span className="qws-d__status-hint">⌘↩ Run · ⌘. Cancel</span>
          </div>
        </div>
        <Sash orientation="horizontal" label="Resize the SQL editor" onDrag={(delta) => setEditor(clamp(editorHeight + delta, 58, available - 200))}
          onReset={() => setEditor(editor === 58 ? null : 58)} />
        <div className="qws-d__log" role="list" aria-label="This Session's Runs">
          {state.runs.length === 0 && <EmptyView />}
          {state.runs.length > 0 && (
            <div className="qws-d__caption">
              Runs of this Session, newest first
              <PendingMark ticket={652}>how many stay, and which one opens</PendingMark>
            </div>
          )}
          {state.runs.map((run) => (
            <Entry key={run.id} run={run} open={run.id === state.shownRunId} view={view} onView={setView}
              onToggle={() => dispatch({ type: "show", runId: run.id })} />
          ))}
        </div>
      </div>
    </SurfaceKeys>
  );
}

export function RunTabD({ run }: { run: ProtoRun }) {
  const [view, setView] = useState<EvidenceView>("results");
  return (
    <SurfaceKeys onView={setView} className="qws-variant qws-d qws-runtab">
      <header className="qws-head">
        <h2>{runName(run)}</h2>
        <RunStatus run={run} />
        <PendingMark ticket={652}>what a separately opened Run Tab holds</PendingMark>
      </header>
      <RunInput run={run} />
      <div className="qws-entry is-open qws-d__single"><div className="qws-entry__body"><EntryBody run={run} view={view} onView={setView} sqlToggle={false} /></div></div>
    </SurfaceKeys>
  );
}
