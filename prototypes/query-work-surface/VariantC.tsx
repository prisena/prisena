// PROTOTYPE / THROWAWAY (issue #651). Variant C — Evidence in the Panel.
// The Query page keeps the editor to itself (as today) and the shown Run's
// Results, Plan and Profile become three Tool Views of the Workbench's own
// dock, starting as Tabs of the bottom Panel. Every arrangement is the
// reader's: drag Plan to a side bar to read it beside Results, maximize the
// Panel, move it right. The Tools follow the File Tab's shown Run.
import { useEffect, useRef, useState, type ReactNode } from "react";
import { DataToolFrame } from "../../src/components/workbench/DataToolFrame";
import { ToolPage } from "../../src/components/workbench/ToolPage";
import { RunResultContextRail } from "../../src/components/run/RunResultContextRail";
import { ArrowGrid } from "../../src/components/table/ArrowGrid";
import { WorkbenchIcon } from "../../src/components/primitives/WorkbenchIcon";
import type { WorkbenchLayoutState, WorkbenchLayoutTransition, WorkbenchViewId } from "../../src/workbenchLayout";
import { createWorkbenchLayout } from "../../src/workbenchLayout";
import { pendingRun, runName, shownRun, type ProtoRun } from "./model";
import {
  BindingNote,
  CanceledNote,
  CanceledView,
  CancelButton,
  DraftChanged,
  EmptyView,
  FailureView,
  HistoryMenu,
  MetricsToggleButton,
  PendingMark,
  PlanView,
  ProfileView,
  RunButton,
  RunInput,
  RunStatus,
  SampleMark,
  SqlPane,
  SurfaceKeys,
  useEvidence,
  useSurface,
  type EvidenceView,
} from "./parts";
import { BASE_VIEWS } from "./shell";

/** The dock slots this variant borrows, relabelled in main.tsx. */
export const C_VIEW: Record<EvidenceView, WorkbenchViewId> = {
  results: "runResult",
  plan: "physicalEntries",
  profile: "selectedBytes",
};
export const C_VIEWS: readonly WorkbenchViewId[] = [...BASE_VIEWS, "runResult", "physicalEntries", "selectedBytes"];

export function dockC(): WorkbenchLayoutState {
  const base = createWorkbenchLayout();
  return {
    ...base,
    regions: {
      ...base.regions,
      bottomPanel: {
        ...base.regions.bottomPanel,
        views: ["runResult", "physicalEntries", "selectedBytes", "preview"],
        activeViewId: "runResult",
        requestedSize: 390,
      },
    },
  };
}

export function VariantC({ dock, onDock }: { dock: WorkbenchLayoutState; onDock(transition: WorkbenchLayoutTransition): void }) {
  const { state } = useSurface();
  const pending = pendingRun(state);
  const shown = shownRun(state);
  // When a Run ends, bring its evidence forward unless the Panel already shows one of its Tools.
  const finished = state.runs.find((run) => run.state === "succeeded" || run.state === "failed")?.id ?? null;
  const seen = useRef(finished);
  useEffect(() => {
    if (finished === null || finished === seen.current) return;
    seen.current = finished;
    const panel = dock.regions.bottomPanel;
    const showing = panel.visible && Object.values(C_VIEW).includes(panel.activeViewId as WorkbenchViewId);
    if (!showing) onDock({ type: "view.reveal", view: "runResult" });
  }, [dock.regions.bottomPanel, finished, onDock]);
  const reveal = (view: EvidenceView) => onDock({ type: "view.reveal", view: C_VIEW[view] });
  return (
    <SurfaceKeys onView={reveal} className="qws-variant qws-c">
      <header className="qws-head">
        <h2>Query</h2>
        <BindingNote />
        <span className="qws-head__actions">
          <span className="control-row"><MetricsToggleButton /><RunButton /></span>
        </span>
      </header>
      <div className="qws-c__editor"><SqlPane /></div>
      <div className="qws-runbar">
        {pending ? <><RunStatus run={pending} detail={false} /><CancelButton /></>
          : shown ? <RunStatus run={shown} /> : <span className="qws-runbar__idle">No Run yet · ⌘↩ runs the SQL</span>}
        <DraftChanged run={shown} />
        <span className="qws-runbar__spacer" />
        <span className="qws-c__reveal" role="group" aria-label="Show a Tool">
          {(["results", "plan", "profile"] as const).map((view, index) => (
            <button key={view} type="button" className="qws-link-button" title={`Show the ${view} Tool (⌘${index + 1})`} onClick={() => reveal(view)}>
              {view === "results" ? "Results" : view === "plan" ? "Plan" : "Profile"}
            </button>
          ))}
        </span>
        <HistoryMenu />
      </div>
    </SurfaceKeys>
  );
}

function ToolState({ run, children }: { run: ProtoRun | null; children: ReactNode }) {
  const { state } = useSurface();
  const pending = pendingRun(state);
  return (
    <div className="qws-c-tool">
      {pending && run && (
        <div className="qws-stale-caption">
          {runName(pending)} is {pending.state === "queued" ? "queued" : "running"} · showing {runName(run)}
          <PendingMark ticket={652}>Tools follow the File Tab's shown Run</PendingMark>
        </div>
      )}
      <CanceledNote />
      <div className={pending && run ? "qws-c-tool__body is-stale" : "qws-c-tool__body"}>{children}</div>
    </div>
  );
}

function useToolRun(): ProtoRun | null {
  const { state } = useSurface();
  if (state.activeTab !== "query") return state.runs.find((run) => run.id === state.activeTab) ?? null;
  return shownRun(state);
}

function ResultsTool() {
  const run = useToolRun();
  const query = useEvidence(run);
  const [rail, setRail] = useState(true);
  if (run === null) return <ToolPage icon="results" title="Results"><EmptyView /></ToolPage>;
  return (
    <div className="data-tool-view qws-c-results" role="region" aria-label="Results">
      <ToolPage icon="results" kind="Results" title={runName(run)} titleHint={run.id} source="prisena-demo.parquet"
        actions={<span className="qws-c-tool__actions"><SampleMark run={run} /><span className="segmented-control"><button type="button" aria-expanded={rail}
          onClick={() => setRail((value) => !value)}><WorkbenchIcon name="primarySidebar" /><span>{rail ? "Hide context" : "Show context"}</span></button></span></span>}>
        {(header) => (
          <ToolState run={run}>
            {run.state === "failed" ? <FailureView run={run} />
              : run.state === "canceled" ? <CanceledView run={run} />
                : query === null ? null
                  : (
                    <DataToolFrame railHeader={header} railVisible={rail} resizeLabel="Resize the Run context" rail={<RunResultContextRail query={query} />}>
                      <div className="data-tool-view__grid">
                        <ArrowGrid key={`${run.id}:${run.evidence}`} ariaLabel={`${runName(run)} Results`} table={query.table}
                          columns={query.columns} cellCharacterLimit={query.coverage.cellCharacterLimit} height="fill" gridRenderKey={run.id} />
                      </div>
                    </DataToolFrame>
                  )}
          </ToolState>
        )}
      </ToolPage>
    </div>
  );
}

function EvidenceTool({ view }: { view: "plan" | "profile" }) {
  const run = useToolRun();
  const query = useEvidence(run);
  const title = view === "plan" ? "Plan" : "Profile";
  if (run === null) return <ToolPage icon="plan" title={title}><EmptyView /></ToolPage>;
  return (
    <div className="data-tool-view" role="region" aria-label={title}>
      <ToolPage icon="plan" kind={title} title={runName(run)} titleHint={run.id}>
        <ToolState run={run}>
          {run.state === "failed" ? <p className="qws-c-tool__none">{runName(run)} failed before it had a {title.toLowerCase()}; see Results.</p>
            : run.state === "canceled" ? <p className="qws-c-tool__none">{runName(run)} was canceled and kept no {title.toLowerCase()}.</p>
              : query === null ? null
                : view === "plan" ? <PlanView query={query} compact /> : <ProfileView query={query} run={run} />}
        </ToolState>
      </ToolPage>
    </div>
  );
}

export function renderViewC(view: WorkbenchViewId): ReactNode | undefined {
  if (view === "runResult") return <ResultsTool />;
  if (view === "physicalEntries") return <EvidenceTool view="plan" />;
  if (view === "selectedBytes") return <EvidenceTool view="profile" />;
  return undefined;
}

export function RunTabC({ run }: { run: ProtoRun }) {
  return (
    <SurfaceKeys className="qws-variant qws-c qws-runtab">
      <header className="qws-head">
        <h2>{runName(run)}</h2>
        <RunStatus run={run} />
      </header>
      <RunInput run={run} />
      <p className="qws-c__runtab-note">
        Its Results, Plan and Profile are the Panel's Tools, which follow this Tab while it is active, as the Run Result Tool does today.
        <PendingMark ticket={652}>what a separately opened Run Tab holds</PendingMark>
      </p>
    </SurfaceKeys>
  );
}
