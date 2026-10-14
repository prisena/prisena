// PROTOTYPE / THROWAWAY (issue #651). Variant A — Tabs under the editor.
// The SQL IDE shape: the editor on top, one Run line, then Results, Plan and
// Profile as three equal Tabs over one evidence area. One is visible at a
// time; switching costs one click or ⌘1/⌘2/⌘3, and the choice is kept across
// Runs, so a reader tuning a query stays on Profile while re-running it.
import { useState } from "react";
import { cx } from "../../src/shared/classNames";
import { pendingRun, runName, shownRun, type ProtoRun } from "./model";
import {
  BindingNote,
  CanceledNote,
  CanceledView,
  CancelButton,
  clamp,
  DraftChanged,
  EmptyView,
  entryCounts,
  FailureView,
  HistoryMenu,
  MetricsCheckbox,
  PendingMark,
  PlanView,
  ProfileView,
  ResultsView,
  RunButton,
  RunInput,
  RunStatus,
  Sash,
  SqlPane,
  SurfaceKeys,
  useElementSize,
  useEvidence,
  useSurface,
  type EvidenceView,
} from "./parts";

const VIEWS: ReadonlyArray<{ id: EvidenceView; label: string; key: string }> = [
  { id: "results", label: "Results", key: "⌘1" },
  { id: "plan", label: "Plan", key: "⌘2" },
  { id: "profile", label: "Profile", key: "⌘3" },
];

export function EvidenceTabs({ run, view, onView }: { run: ProtoRun | null; view: EvidenceView; onView(view: EvidenceView): void }) {
  const query = useEvidence(run);
  const counts = entryCounts(query, run);
  return (
    <div className="qws-tabs" role="tablist" aria-label="Run evidence">
      {VIEWS.map((item) => (
        <button key={item.id} type="button" role="tab" id={`qws-a-tab-${item.id}`} aria-selected={view === item.id}
          aria-controls="qws-a-evidence" aria-keyshortcuts={`Meta+${item.key.slice(1)}`}
          className={cx("qws-tabs__tab", view === item.id && "is-active")} title={`${item.label} (${item.key})`}
          onClick={() => onView(item.id)}
          onKeyDown={(event) => {
            const index = VIEWS.findIndex((entry) => entry.id === item.id);
            if (event.key === "ArrowRight") onView(VIEWS[(index + 1) % VIEWS.length].id);
            if (event.key === "ArrowLeft") onView(VIEWS[(index + VIEWS.length - 1) % VIEWS.length].id);
          }}>
          <span>{item.label}</span>
          {counts[item.id] !== null && <span className={cx("qws-count", counts[item.id] === "off" && "is-off")}>{counts[item.id]}</span>}
        </button>
      ))}
    </div>
  );
}

export function EvidenceA({ run, view }: { run: ProtoRun | null; view: EvidenceView }) {
  const query = useEvidence(run);
  if (run === null) return <EmptyView />;
  if (run.state === "failed") return <FailureView run={run} />;
  if (run.state === "canceled") return <CanceledView run={run} />;
  if (query === null) return null;
  if (view === "results") return <ResultsView query={query} run={run} />;
  if (view === "plan") return <PlanView query={query} />;
  return <ProfileView query={query} run={run} />;
}

export function VariantA() {
  const { state } = useSurface();
  const [view, setView] = useState<EvidenceView>("results");
  const [ref, size] = useElementSize<HTMLDivElement>();
  const [editor, setEditor] = useState<number | null>(null);
  const pending = pendingRun(state);
  const shown = shownRun(state);
  const available = Math.max(0, size.height - 112);
  const editorHeight = clamp(editor ?? Math.round(available * 0.38), 58, available - 140);
  return (
    <SurfaceKeys onView={setView} className="qws-variant qws-a">
      <header className="qws-head">
        <h2>Query</h2>
        <BindingNote />
        <span className="qws-head__actions">
          <MetricsCheckbox />
          <span className="control-row"><RunButton /></span>
        </span>
      </header>
      <div className="qws-a__body" ref={ref}>
        <div className="qws-a__editor" style={{ height: editorHeight }}>
          <SqlPane />
        </div>
        <Sash orientation="horizontal" label="Resize the SQL editor" onDrag={(delta) => setEditor(clamp(editorHeight + delta, 58, available - 140))}
          onReset={() => setEditor(editor === 58 ? null : 58)} />
        <div className="qws-runbar">
          {pending ? <><RunStatus run={pending} detail={false} /><CancelButton /></>
            : shown ? <RunStatus run={shown} /> : <span className="qws-runbar__idle">No Run yet · ⌘↩ runs the SQL</span>}
          <DraftChanged run={shown} />
          <span className="qws-runbar__spacer" />
          <HistoryMenu />
        </div>
        <EvidenceTabs run={shown} view={view} onView={setView} />
        <div id="qws-a-evidence" role="tabpanel" aria-labelledby={`qws-a-tab-${view}`}
          className={cx("qws-evidence", pending && shown && "is-stale")}>
          {pending && shown && (
            <div className="qws-stale-caption">
              Showing {runName(shown)} until {runName(pending)} finishes
              <PendingMark ticket={652}>which Run the page shows while another runs</PendingMark>
            </div>
          )}
          <CanceledNote />
          <div className="qws-evidence__body"><EvidenceA run={shown} view={view} /></div>
        </div>
      </div>
    </SurfaceKeys>
  );
}

/** A Run Tab opened from history: the frozen SQL, then the same Tabs. */
export function RunTabA({ run }: { run: ProtoRun }) {
  const [view, setView] = useState<EvidenceView>("results");
  return (
    <SurfaceKeys onView={setView} className="qws-variant qws-a qws-runtab">
      <header className="qws-head">
        <h2>{runName(run)}</h2>
        <RunStatus run={run} />
        <PendingMark ticket={652}>what a separately opened Run Tab holds</PendingMark>
      </header>
      <RunInput run={run} />
      <EvidenceTabs run={run} view={view} onView={setView} />
      <div className="qws-evidence"><div className="qws-evidence__body"><EvidenceA run={run} view={view} /></div></div>
    </SurfaceKeys>
  );
}
