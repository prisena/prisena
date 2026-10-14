// PROTOTYPE / THROWAWAY (issue #651). Variant B — Results beside Plan and
// Profile. Nothing to switch: all three are open at once, Results on the
// left, Plan over Profile on the right, each behind a sash and each able to
// take the whole evidence area (⌘1/⌘2/⌘3, again to restore). Selecting an
// operator in the Plan scrolls the Profile to it. Below 640px of width the
// three stack in one column.
import { useState, type ReactNode } from "react";
import { WorkbenchIcon } from "../../src/components/primitives/WorkbenchIcon";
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
  MetricsSegmented,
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

const TITLES: Record<EvidenceView, string> = { results: "Results", plan: "Plan", profile: "Profile" };

function Pane({ id, count, maximized, onMaximize, children }: {
  id: EvidenceView;
  count: string | null;
  maximized: boolean;
  onMaximize(): void;
  children: ReactNode;
}) {
  return (
    <section className={cx("qws-pane", `is-${id}`)} aria-label={TITLES[id]}>
      <header className="qws-pane__head">
        <strong>{TITLES[id]}</strong>
        {count !== null && <span className={cx("qws-count", count === "off" && "is-off")}>{count}</span>}
        <span className="qws-pane__spacer" />
        <button type="button" className="qws-icon-button" onClick={onMaximize}
          title={`${maximized ? "Restore" : "Maximize"} ${TITLES[id]} (⌘${id === "results" ? 1 : id === "plan" ? 2 : 3})`}
          aria-label={`${maximized ? "Restore" : "Maximize"} ${TITLES[id]}`} aria-pressed={maximized}>
          <WorkbenchIcon name={maximized ? "restore" : "maximize"} />
        </button>
      </header>
      <div className="qws-pane__body">{children}</div>
    </section>
  );
}

export function EvidenceB({ run, maximized, onMaximize }: {
  run: ProtoRun | null;
  maximized: EvidenceView | null;
  onMaximize(view: EvidenceView): void;
}) {
  // The frame is always drawn, so its size is measured from the first frame.
  const [ref, size] = useElementSize<HTMLDivElement>();
  return (
    <div className="qws-b__frame" ref={ref}>
      <EvidenceBContent run={run} maximized={maximized} onMaximize={onMaximize} size={size} />
    </div>
  );
}

function EvidenceBContent({ run, maximized, onMaximize, size }: {
  run: ProtoRun | null;
  maximized: EvidenceView | null;
  onMaximize(view: EvidenceView): void;
  size: { width: number; height: number };
}) {
  const query = useEvidence(run);
  const [split, setSplit] = useState<number | null>(null);
  const [stack, setStack] = useState<number | null>(null);
  if (run === null) return <EmptyView />;
  if (run.state === "failed") return <FailureView run={run} />;
  if (run.state === "canceled") return <CanceledView run={run} />;
  if (query === null) return null;
  const counts = entryCounts(query, run);
  const narrow = size.width > 0 && size.width < 640;
  const left = clamp(split ?? Math.round(size.width * 0.5), 220, size.width - 260);
  const top = clamp(stack ?? Math.round(size.height * 0.5), 120, size.height - 120);
  const pane = (id: EvidenceView, body: ReactNode) => (
    <Pane id={id} count={counts[id]} maximized={maximized === id} onMaximize={() => onMaximize(id)}>{body}</Pane>
  );
  const results = pane("results", <ResultsView query={query} run={run} />);
  const plan = pane("plan", <PlanView query={query} compact />);
  const profile = pane("profile", <ProfileView query={query} run={run} />);
  if (maximized !== null) {
    return <div className="qws-b__grid is-maximized">{maximized === "results" ? results : maximized === "plan" ? plan : profile}</div>;
  }
  if (narrow) {
    return <div className="qws-b__grid is-narrow">{results}{plan}{profile}</div>;
  }
  return (
    <div className="qws-b__grid" style={{ gridTemplateColumns: `${left}px 5px minmax(0, 1fr)` }}>
      {results}
      <Sash orientation="vertical" label="Resize Results against Plan and Profile" onDrag={(delta) => setSplit(left + delta)} onReset={() => setSplit(null)} />
      <div className="qws-b__right" style={{ gridTemplateRows: `${top}px 5px minmax(0, 1fr)` }}>
        {plan}
        <Sash orientation="horizontal" label="Resize Plan against Profile" onDrag={(delta) => setStack(top + delta)} onReset={() => setStack(null)} />
        {profile}
      </div>
    </div>
  );
}

export function VariantB() {
  const { state } = useSurface();
  const [maximized, setMaximized] = useState<EvidenceView | null>(null);
  const [ref, size] = useElementSize<HTMLDivElement>();
  const [editor, setEditor] = useState<number | null>(null);
  const pending = pendingRun(state);
  const shown = shownRun(state);
  const available = Math.max(0, size.height - 80);
  const editorHeight = clamp(editor ?? Math.round(available * 0.3), 58, available - 180);
  const toggle = (view: EvidenceView) => setMaximized((current) => (current === view ? null : view));
  return (
    <SurfaceKeys onView={toggle} className="qws-variant qws-b">
      <header className="qws-head">
        <h2>Query</h2>
        <BindingNote />
        <span className="qws-head__actions">
          <MetricsSegmented />
          <span className="control-row"><RunButton /></span>
        </span>
      </header>
      <div className="qws-b__body" ref={ref}>
        <div className="qws-b__editor" style={{ height: editorHeight }}><SqlPane /></div>
        <Sash orientation="horizontal" label="Resize the SQL editor" onDrag={(delta) => setEditor(clamp(editorHeight + delta, 58, available - 180))}
          onReset={() => setEditor(editor === 58 ? null : 58)} />
        <div className="qws-runbar">
          {pending ? <><RunStatus run={pending} detail={false} /><CancelButton /></>
            : shown ? <RunStatus run={shown} /> : <span className="qws-runbar__idle">No Run yet · ⌘↩ runs the SQL</span>}
          <DraftChanged run={shown} />
          <span className="qws-runbar__spacer" />
          <HistoryMenu />
        </div>
        <div className={cx("qws-evidence", pending && shown && "is-stale")}>
          {pending && shown && (
            <div className="qws-stale-caption">
              Showing {runName(shown)} until {runName(pending)} finishes
              <PendingMark ticket={652}>which Run the page shows while another runs</PendingMark>
            </div>
          )}
          <CanceledNote />
          <div className="qws-evidence__body"><EvidenceB run={shown} maximized={maximized} onMaximize={toggle} /></div>
        </div>
      </div>
    </SurfaceKeys>
  );
}

export function RunTabB({ run }: { run: ProtoRun }) {
  const [maximized, setMaximized] = useState<EvidenceView | null>(null);
  const toggle = (view: EvidenceView) => setMaximized((current) => (current === view ? null : view));
  return (
    <SurfaceKeys onView={toggle} className="qws-variant qws-b qws-runtab">
      <header className="qws-head">
        <h2>{runName(run)}</h2>
        <RunStatus run={run} />
        <PendingMark ticket={652}>what a separately opened Run Tab holds</PendingMark>
      </header>
      <RunInput run={run} />
      <div className="qws-evidence"><div className="qws-evidence__body"><EvidenceB run={run} maximized={maximized} onMaximize={toggle} /></div></div>
    </SurfaceKeys>
  );
}
