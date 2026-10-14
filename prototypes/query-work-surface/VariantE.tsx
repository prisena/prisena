// PROTOTYPE / THROWAWAY (issue #651). Variant E — every Run its own page.
// The owner's direction of 2026-10-13, settled over three rounds: each ⌘↩
// opens a new Run Tab after the File Tab, in the editor's own Pane, and jumps
// to it at once. The page shows the Run queued or running with Cancel, then
// its own outcome, and stays as it ended; Run Tabs stack up, one per Run.
// Every Run page carries Edit SQL, beside the File Tab and Back (⌃-). A page
// shows Results, Plan or Profile one at a time, and on a short page its
// heading and folded SQL give way to the evidence. The rules marked
// #652–#655 are not decided here.
import { useState, type ReactNode } from "react";
import { WorkbenchIcon } from "../../src/components/primitives/WorkbenchIcon";
import { cx } from "../../src/shared/classNames";
import { isPending, pendingRun, runName, type ProtoRun } from "./model";
import {
  BindingNote,
  CanceledView,
  CancelButton,
  DraftChanged,
  FailureView,
  focusEditor,
  HistoryMenu,
  MetricsCheckbox,
  PendingMark,
  RunButton,
  RunInput,
  RunStatus,
  SqlPane,
  StatusLight,
  stateWords,
  SurfaceKeys,
  useSurface,
  type EvidenceView,
} from "./parts";
import { PrototypeShell, type ShellProps } from "./shell";
import { EvidenceA, EvidenceTabs } from "./VariantA";

export function VariantE({ dock, onDock }: Pick<ShellProps, "dock" | "onDock">) {
  // The evidence a reader picks carries to the next Run's page, so tuning a query keeps Profile in view.
  const [view, setView] = useState<EvidenceView>("results");
  return (
    <PrototypeShell dock={dock} onDock={onDock} variantLabel="E — Every Run its own page"
      query={<EditorPage />}
      runTab={(run) => <RunPage key={run.id} run={run} view={view} onView={setView} />}
      runTabIcon={(run) => <RunTabIcon run={run} />} />
  );
}

/** Back to the editor with the SQL as it stands, ready to type. */
function useEditSql(): () => void {
  const { dispatch } = useSurface();
  return () => {
    dispatch({ type: "activateTab", tab: "query" });
    window.setTimeout(focusEditor, 0);
  };
}

/** The Query page: the SQL keeps the height; the newest Run is one line under it, with the way to its page. */
function EditorPage() {
  const { state, dispatch } = useSurface();
  const latest = state.runs[0] ?? null;
  return (
    <SurfaceKeys className="qws-variant qws-e__page qws-e__editor">
      <header className="qws-head">
        <h2>Query</h2>
        <BindingNote />
        <span className="qws-head__actions">
          <MetricsCheckbox />
          <span className="control-row"><RunButton /></span>
        </span>
      </header>
      <div className="qws-e__sql"><SqlPane /></div>
      <div className="qws-runbar">
        {latest === null ? (
          <span className="qws-runbar__idle">No Run yet · ⌘↩ runs the SQL and opens the Run's own page</span>
        ) : (
          <>
            <RunStatus run={latest} detail={false} />
            {pendingRun(state) !== null && <CancelButton />}
            <button type="button" className="control-button" onClick={() => dispatch({ type: "openTab", runId: latest.id })}>
              {state.runTabs.includes(latest.id) ? `Go to ${runName(latest)}` : `Reopen ${runName(latest)}`}
            </button>
          </>
        )}
        <DraftChanged run={latest} />
        <span className="qws-runbar__spacer" />
        <HistoryMenu pages />
      </div>
    </SurfaceKeys>
  );
}

/**
 * One Run's page: its heading and actions, the frozen Run Input, then its own
 * outcome, kept as it ended. On a short page the heading and the Run Input
 * give way, and the actions move up beside the evidence Tabs (the CSS).
 */
function RunPage({ run, view, onView }: { run: ProtoRun; view: EvidenceView; onView(view: EvidenceView): void }) {
  const { dispatch } = useSurface();
  const editSql = useEditSql();
  const goTo = (target: ProtoRun) => dispatch({ type: "openTab", runId: target.id });
  const evidence = (content: ReactNode) => <div className="qws-evidence"><div className="qws-evidence__body">{content}</div></div>;
  let body: ReactNode;
  if (isPending(run)) {
    body = evidence(<Waiting run={run} />);
  } else if (run.state === "failed") {
    // The page's own Edit SQL serves the failure too.
    body = evidence(
      <FailureView run={run} onShow={goTo} onEdit={null} input={false}
        mark={<PendingMark ticket={652}>a failed Run keeps its own page</PendingMark>} />,
    );
  } else if (run.state === "canceled") {
    body = evidence(<CanceledView run={run} onShow={goTo} />);
  } else {
    body = (
      <>
        <EvidenceTabs run={run} view={view} onView={onView} />
        <div id="qws-a-evidence" role="tabpanel" aria-labelledby={`qws-a-tab-${view}`} className="qws-evidence">
          <div className="qws-evidence__body"><EvidenceA run={run} view={view} /></div>
        </div>
      </>
    );
  }
  return (
    <SurfaceKeys onView={onView} runs={false} className="qws-e__page">
      <div className={cx("qws-runtab", "qws-e__run", run.state === "succeeded" && "has-tabs")}>
        <header className="qws-head">
          <h2>{runName(run)}</h2>
          <RunStatus run={run} named={false} />
        </header>
        <span className="control-row qws-e__actions">
          {isPending(run) && <CancelButton />}
          <button type="button" className="control-button" onClick={editSql}>Edit SQL</button>
        </span>
        <RunInput run={run} folded />
        {body}
      </div>
    </SurfaceKeys>
  );
}

function Waiting({ run }: { run: ProtoRun }) {
  return (
    <div className="qws-empty qws-e__waiting">
      <StatusLight run={run} />
      <strong>{stateWords(run)}</strong>
      <p>{runName(run)}'s Results, Plan and Profile fill this page when it finishes. Its SQL and metrics choice are already frozen.</p>
      <PendingMark ticket={652}>a Run's page from submission, before it has evidence</PendingMark>
    </div>
  );
}

/** A Run Tab's icon: the Run mark once it succeeded, its state light before and otherwise. */
function RunTabIcon({ run }: { run: ProtoRun }) {
  if (run.state === "succeeded") return <WorkbenchIcon name="run" />;
  return <StatusLight run={run} />;
}
