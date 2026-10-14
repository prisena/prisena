// PROTOTYPE / THROWAWAY (issue #651). The Workbench window around the
// variants: the production title bar, Activity Bar, Tool Dock (drag, resize,
// collapse, maximize and move every Tool as in the app) and Status Bar. The
// editor column holds the File Tab on its Query page and the Run Tabs; what
// the pages draw is the variant's. Back and Forward retrace the Tabs shown,
// with the application's own controls, ⌃- and ⌃⇧- and the side buttons.
import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { AppearanceMenu } from "../../src/components/overlays/AppearanceMenu";
import { WorkbenchIcon } from "../../src/components/primitives/WorkbenchIcon";
import { ActivityBar } from "../../src/components/workbench/ActivityBar";
import { AppChrome } from "../../src/components/workbench/AppChrome";
import { NavigationControls } from "../../src/components/workbench/NavigationControls";
import { StatusBar } from "../../src/components/workbench/StatusBar";
import { WorkbenchDockHost } from "../../src/components/workbench/WorkbenchDockHost";
import { WorkbenchLayoutControls } from "../../src/components/workbench/WorkbenchLayoutControls";
import { RunResultContextRail } from "../../src/components/run/RunResultContextRail";
import { PlanNodeInspector } from "../../src/components/plan/PlanNodeInspector";
import { operatorProjection } from "../../src/components/plan/planModel";
import {
  WORKBENCH_VIEW_IDS,
  createWorkbenchLayout,
  projectWorkbenchLayout,
  transitionWorkbenchLayout,
  type WorkbenchLayoutProjection,
  type WorkbenchLayoutState,
  type WorkbenchLayoutTransition,
  type WorkbenchViewId,
} from "../../src/workbenchLayout";
import { cx } from "../../src/shared/classNames";
import { firstLine, pendingRun, runName, shownRun, type ProtoRun } from "./model";
import { useEvidence, useSurface, StatusLight } from "./parts";

const MINIMUM_VIEWPORT = { width: 400, height: 270 };

export function reduceDock(state: WorkbenchLayoutState, transition: WorkbenchLayoutTransition): WorkbenchLayoutState {
  const outcome = transitionWorkbenchLayout(state, transition);
  return outcome.ok ? outcome.state : state;
}

function project(state: WorkbenchLayoutState, viewport: { width: number; height: number }, available: readonly WorkbenchViewId[]): WorkbenchLayoutProjection {
  const first = projectWorkbenchLayout(state, { ...viewport, activityBarVisible: true }, available, WORKBENCH_VIEW_IDS);
  if (first.ok) return first.projection;
  const bounded = projectWorkbenchLayout(state, {
    activityBarVisible: true,
    width: Math.max(MINIMUM_VIEWPORT.width, viewport.width),
    height: Math.max(MINIMUM_VIEWPORT.height, viewport.height),
  }, available, WORKBENCH_VIEW_IDS);
  if (bounded.ok) return bounded.projection;
  const fallback = projectWorkbenchLayout(createWorkbenchLayout(), MINIMUM_VIEWPORT, available, WORKBENCH_VIEW_IDS);
  if (fallback.ok) return fallback.projection;
  throw new Error("The default Workbench Layout could not be projected");
}

export const BASE_VIEWS: readonly WorkbenchViewId[] = ["workspaceExplorer", "activeTabOutline", "properties", "preview"];

export interface ShellProps {
  readonly dock: WorkbenchLayoutState;
  readonly onDock: (transition: WorkbenchLayoutTransition) => void;
  readonly available?: readonly WorkbenchViewId[];
  readonly variantLabel: string;
  /** The File Tab's Query page. */
  readonly query?: ReactNode;
  /** One Run Tab's page. */
  readonly runTab?: (run: ProtoRun) => ReactNode;
  /** A Run Tab's icon; the Run mark by default. */
  readonly runTabIcon?: (run: ProtoRun) => ReactNode;
  /** A variant's own Tool Views (C), before the shared ones. */
  readonly renderView?: (view: WorkbenchViewId) => ReactNode | undefined;
}

export function PrototypeShell({ dock, onDock, available = BASE_VIEWS, variantLabel, query, runTab, runTabIcon, renderView }: ShellProps) {
  const { state, dispatch } = useSurface();
  const rootRef = useRef<HTMLDivElement>(null);
  // Start from the real window, so the first projection does not squeeze the
  // editor area to nothing at a small window before the shell measures itself.
  const [viewport, setViewport] = useState(() => ({ width: window.innerWidth, height: window.innerHeight }));
  useEffect(() => {
    const element = rootRef.current;
    if (element === null) return undefined;
    const update = () => {
      const bounds = element.getBoundingClientRect();
      if (bounds.width > 0 && bounds.height > 0) setViewport({ width: bounds.width, height: bounds.height });
    };
    update();
    const observer = new ResizeObserver(update);
    observer.observe(element);
    return () => observer.disconnect();
  }, []);
  const projection = useMemo(() => project(dock, viewport, available), [available, dock, viewport]);
  const explorerVisible = projection.regions.primarySidebar.visible;
  const activeRun = state.activeTab === "query" ? null : state.runs.find((run) => run.id === state.activeTab) ?? null;
  const tabLabel = (tab: string | undefined): string | null => {
    if (tab === undefined) return null;
    if (tab === "query") return "Query";
    const run = state.runs.find((item) => item.id === tab);
    return run ? runName(run) : null;
  };

  const sharedView = (view: WorkbenchViewId): ReactNode => {
    switch (view) {
      case "workspaceExplorer":
        return (
          <div className="qws-placeholder">
            <strong>No Folder Opened</strong>
            <p>As today. Every Tool here can be dragged to another region.</p>
          </div>
        );
      case "activeTabOutline":
        return <PrototypeOutline run={activeRun} />;
      case "properties":
        return <RunProperties run={activeRun} />;
      case "preview":
        return (
          <div className="qws-placeholder">
            <strong>Preview</strong>
            <p>As today: a bounded rows window of the file. Not part of this prototype.</p>
          </div>
        );
      default:
        return null;
    }
  };

  return (
    <div className="app-root qws-root">
      <div ref={rootRef} className="inspector-workbench qws-workbench">
        <AppChrome
          center={
            <>
              <NavigationControls backLabel={tabLabel(state.history.entries[state.history.cursor - 1])}
                forwardLabel={tabLabel(state.history.entries[state.history.cursor + 1])}
                onNavigate={(direction) => dispatch({ type: "navigate", direction })} />
              <div className="qws-command-center" role="status">
                <WorkbenchIcon name="query" />
                <strong>Query work surface</strong>
                <span>{variantLabel}</span>
              </div>
            </>
          }
          actions={
            <>
              <WorkbenchLayoutControls projection={projection} onTransition={onDock} />
              <AppearanceMenu />
            </>
          }
        />
        <WorkbenchDockHost
          state={dock}
          projection={projection}
          onTransition={onDock}
          activity={
            <ActivityBar
              activeActivity="explorer"
              explorerVisible={explorerVisible}
              primarySidebarVisible={projection.regions.primarySidebar.requestedVisible}
              onSelectActivity={() => undefined}
              onToggleExplorer={() => onDock(explorerVisible
                ? { type: "region.toggle", region: "primarySidebar" }
                : { type: "view.reveal", view: "workspaceExplorer" })}
              onTogglePrimarySidebar={() => onDock({ type: "region.toggle", region: "primarySidebar" })}
              onOpenSettings={() => undefined}
            />
          }
          editor={
            <div className="workspace-split-host">
              <section className={cx("workspace-column", "is-active", activeRun ? "is-level-run" : "is-level-query")} role="region" aria-label="Editor">
                <div className="document-tab-drop-target">
                  <div className="pane-managed-navigation">
                    <div className="pane-tab-bar">
                      <div className="pane-local-tabs" role="tablist" aria-label="File and Run tabs">
                        <EditorTab active={activeRun === null} icon={<WorkbenchIcon name="parquet" />} title="prisena-demo.parquet"
                          onActivate={() => dispatch({ type: "activateTab", tab: "query" })} />
                        {state.runTabs.map((id) => {
                          const run = state.runs.find((item) => item.id === id);
                          if (!run) return null;
                          return (
                            <EditorTab key={id} run active={state.activeTab === id} icon={runTabIcon?.(run) ?? <WorkbenchIcon name="run" />}
                              title={`${runName(run)} · ${firstLine(run.sql)}`} tooltip={`${runName(run)}\n${run.sql}`}
                              onActivate={() => dispatch({ type: "activateTab", tab: id })}
                              onClose={() => dispatch({ type: "closeTab", runId: id })} />
                          );
                        })}
                      </div>
                      <div className="pane-tab-bar__actions" />
                    </div>
                    <div className="session-navigation">
                      <div className="session-route-bar">
                        <nav className="structural-breadcrumbs" aria-label="Structural path">
                          <ol>
                            {activeRun === null ? (
                              <>
                                <Crumb icon="parquet" label="prisena-demo.parquet" />
                                <Crumb icon="query" label="Query" current />
                              </>
                            ) : (
                              <Crumb icon="run" tone="run" label={`${runName(activeRun)} · ${firstLine(activeRun.sql)}`} current />
                            )}
                          </ol>
                        </nav>
                      </div>
                    </div>
                  </div>
                </div>
                <div className={cx("inspection-session-surface", activeRun ? "is-level-run" : "is-level-query")} role="tabpanel">
                  <div className="inspection-session-workarea">
                    <div className="session-page-scroll is-fill">
                      <div className="session-page-content is-fill qws-page">
                        {activeRun === null ? query : runTab?.(activeRun)}
                      </div>
                    </div>
                  </div>
                </div>
              </section>
            </div>
          }
          renderView={(view) => renderView?.(view) ?? sharedView(view)}
        />
        <StatusBar queryRunning={pendingRun(state) !== null} browserPreview />
      </div>
    </div>
  );
}

export function EditorTab({ active, icon, title, tooltip = title, run = false, onActivate, onClose }: {
  active: boolean;
  icon: ReactNode;
  title: string;
  /** The hover text; a Run Tab's holds its whole SQL. */
  tooltip?: string;
  run?: boolean;
  onActivate(): void;
  onClose?(): void;
}) {
  // A strip of many Run Tabs scrolls; the active one is brought into view, as an editor does.
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (active) ref.current?.scrollIntoView({ block: "nearest", inline: "nearest" });
  }, [active]);
  return (
    <div ref={ref} className={cx("workbench-tab", run && "is-run", active && "is-active")}>
      <button type="button" role="tab" aria-selected={active} tabIndex={active ? 0 : -1} title={tooltip} onClick={onActivate}>
        <span className="workbench-tab__icon" aria-hidden="true">{icon}</span>
        <span className="workbench-tab__name">{title}</span>
      </button>
      {onClose && (
        <button type="button" className="workbench-tab__close" aria-label={`Close ${title}`} onClick={onClose}>
          <WorkbenchIcon name="close" />
        </button>
      )}
    </div>
  );
}

export function Crumb({ icon, label, current = false, tone }: { icon: "parquet" | "query" | "run"; label: string; current?: boolean; tone?: "run" }) {
  return (
    <li>
      <span className={cx("structural-breadcrumbs__item", tone && `is-tone-${tone}`)} aria-current={current ? "page" : undefined}>
        <span className="structural-breadcrumbs__item-icon"><WorkbenchIcon name={icon} /></span>
        <span className="structural-breadcrumbs__item-label" title={label}>{label}</span>
      </span>
      {!current && (
        <span className="structural-breadcrumbs__separator" aria-hidden="true"><WorkbenchIcon name="chevron" /></span>
      )}
    </li>
  );
}

/** The Outline as today: the File Tab's roots, then the selected operator's inspector. */
function PrototypeOutline({ run }: { run: ProtoRun | null }) {
  const { state, selection, recorded } = useSurface();
  const shown = run ?? shownRun(state);
  const evidence = useEvidence(shown);
  const artifact = evidence?.planEvidence.artifacts.find((item) => item.artifactId === selection.artifactId) ?? null;
  const node = artifact ? operatorProjection(artifact)?.nodes.find((item) => item.id === selection.nodeId) ?? null : null;
  void recorded;
  return (
    <div className="qws-outline">
      <ul className="qws-outline__tree" role="tree" aria-label="Outline">
        {run === null ? (
          <>
            <li role="treeitem" aria-selected={false}><WorkbenchIcon name="parquet" /> File</li>
            <li role="treeitem" aria-selected={false}><span className="codicon codicon-git-commit" aria-hidden="true" /> Revision</li>
            <li role="treeitem" aria-selected className="is-selected"><WorkbenchIcon name="query" /> Query</li>
          </>
        ) : (
          <li role="treeitem" aria-selected className="is-selected"><WorkbenchIcon name="run" /> {runName(run)}</li>
        )}
      </ul>
      {artifact && node && (
        <div className="qws-outline__inspector">
          <PlanNodeInspector artifact={artifact} node={node} />
        </div>
      )}
    </div>
  );
}

/**
 * Properties follows the page (ADR-0158): on the Query page it states the
 * shown Run's facts, which today sit on the Run Summary page and the Run
 * Result Tool's rail.
 */
function RunProperties({ run }: { run: ProtoRun | null }) {
  const { state } = useSurface();
  const shown = run ?? shownRun(state);
  const evidence = useEvidence(shown);
  if (shown === null) {
    return <div className="qws-placeholder"><strong>Properties</strong><p>The Query page has no Run yet.</p></div>;
  }
  return (
    <div className="qws-properties">
      <div className="qws-properties__head">
        <StatusLight run={shown} />
        <strong>{runName(shown)}</strong>
        <span>{shown.state}</span>
      </div>
      {evidence
        ? <RunResultContextRail query={evidence} />
        : <p className="qws-properties__none">This Run kept no Results.</p>}
    </div>
  );
}
