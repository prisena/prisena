import { useId, useLayoutEffect, useRef, useState, type KeyboardEvent as ReactKeyboardEvent } from "react";
import { pluginRenderPerformance } from "../../api/pluginRenderPerformance";
import { useI18n } from "../../i18n";
import type {
  InspectionRoute,
  InspectionSessionBinding,
  QueryRun,
  QueryRunExecution,
  RunProfilePart,
  RunResultsPart,
  RunRoute,
  RunView,
} from "../../types";
import { RUN_VIEWS, offeredRunAddresses } from "../../workbench/runPages";
import { RUN_VIEW_ICONS, RUN_VIEW_LABELS, runOrdinalName } from "../../workbench/runDisplayName";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";
import { titleWithShortcut } from "../primitives/controlShortcut";
import { queryControlShortcut } from "../query/queryShortcuts";
import { runProfileReading, type RunProfileReading } from "../../workbench/runProfile";
import { cx } from "../../shared/classNames";
import { DeferredPlanPane } from "../plan/DeferredPlanPane";
import { DeferredMetricProfileView } from "../plan/DeferredMetricProfileView";
import type { PlanPresentationState } from "../plan/planModel";
import { RunResultsView } from "./RunResultsView";
import { RunViewToggle, RunViewToolbar } from "./RunViewToolbar";

const NO_PLAN_PRESENTATION: PlanPresentationState = Object.freeze({
  selections: new Map(),
  representations: new Map(),
  rawFocus: new Map(),
});

/**
 * A Run's evidence on its page (ADR-0182 decisions 2 and 4): its Results,
 * one Plan phase or its Profile, one view at a time. A view is chosen by its
 * evidence Tab or the Outline (`selectRunView`, also ⌘1–⌘3's entry), its second view by
 * its toggle; every choice is a navigation, so Back returns to the view
 * before. The selected operator is read beside the Plan Map, and Plan and
 * Profile lead to each other with the same operator selected.
 *
 * Its two children — the Tabs and the view — are the Run page's own rows, so
 * the page can lay its actions beside the Tabs when it is short.
 */
export function RunEvidence({ session, execution, run, route, onNavigate, onSelectView }: {
  session: InspectionSessionBinding;
  execution: QueryRunExecution;
  run: QueryRun;
  route: RunRoute;
  onNavigate(route: InspectionRoute): void;
  onSelectView(view: RunView): void;
}) {
  const id = useId().replaceAll(":", "");
  // The Run's delivered evidence is on its page: the Query's render commit
  // (a development performance probe; a no-op when none is armed). Its grid
  // reports its own first visible rows, when its Rows are the view shown.
  const runId = run.runId;
  useLayoutEffect(() => pluginRenderPerformance.committed(runId), [runId]);
  // How this page presents its phases while it is shown (presentation only).
  const [plan, setPlan] = useState<PlanPresentationState>(NO_PLAN_PRESENTATION);
  const scrollTops = useRef<Record<RunResultsPart, number>>({ rows: 0, batches: 0 });
  const profile = runProfileReading(execution, run);
  const profileSource = profile.status === "available" ? profile.source : null;
  const selectOperator = (artifactId: string, nodeId: string): PlanPresentationState => {
    const selections = new Map(plan.selections);
    selections.set(artifactId, nodeId);
    return { ...plan, selections };
  };
  const showInProfile = profileSource ? {
    artifactId: profileSource.artifact.artifactId,
    show(nodeId: string) {
      setPlan(selectOperator(profileSource.artifact.artifactId, nodeId));
      onNavigate({ root: "run", view: "profile", part: "operators" });
    },
  } : null;
  const showInPlan = (nodeId: string) => {
    if (!profileSource) return;
    const artifact = profileSource.artifact;
    const next = selectOperator(artifact.artifactId, nodeId);
    const representations = new Map(next.representations);
    representations.set(artifact.artifactId, "map");
    setPlan({ ...next, representations });
    onNavigate({ root: "run", view: "plan", phase: artifact.phase.nativeId });
  };

  return (
    <>
      <RunEvidenceTabs
        id={id}
        view={route.view}
        run={run}
        profile={profile}
        onSelect={onSelectView}
      />
      <div
        id={`${id}-view`}
        className={cx("run-page__view", `is-${route.view}`)}
        role="tabpanel"
        aria-labelledby={`${id}-tab-${route.view}`}
      >
        {route.view === "results" ? (
          <RunResultsView
            run={run}
            part={route.part}
            scrollTop={scrollTops.current[route.part]}
            onScrollTopChange={(part, top) => { scrollTops.current[part] = top; }}
            onSelectPart={(part) => onNavigate({ root: "run", view: "results", part })}
          />
        ) : route.view === "plan" ? (
          <DeferredPlanPane
            query={run}
            height="fill"
            phase={route.phase}
            onSelectPhase={(phase) => onNavigate({ root: "run", view: "plan", phase })}
            presentation={plan}
            onPresentationChange={setPlan}
            onShowInProfile={showInProfile}
          />
        ) : (
          <RunProfile
            session={session}
            execution={execution}
            run={run}
            reading={profile}
            part={route.part}
            selectedNodeId={profileSource ? plan.selections.get(profileSource.artifact.artifactId) ?? null : null}
            onSelectNode={(nodeId) => { if (profileSource) setPlan(selectOperator(profileSource.artifact.artifactId, nodeId)); }}
            onShowInPlan={showInPlan}
            onSelectPart={(part) => onNavigate({ root: "run", view: "profile", part })}
          />
        )}
      </div>
    </>
  );
}

/**
 * The page's three evidence Tabs, each with the count it reads: the rows the
 * Run produced, the plan phases it retained, the metric observations its
 * Profile reads, or that metrics were off. Arrow keys move between them, and
 * every choice is the same `selectRunView` the Outline's view rows use. ⌘1–⌘3
 * choose them too (#658 Q3), so each names its key at every width.
 */
function RunEvidenceTabs({ id, view, run, profile, onSelect }: {
  id: string;
  view: RunView;
  run: QueryRun;
  profile: RunProfileReading;
  onSelect(view: RunView): void;
}) {
  const { formats, t } = useI18n();
  const phases = offeredRunAddresses(run).phases.length;
  const counts: Record<RunView, { readonly text: string | null; readonly label: string }> = {
    results: {
      text: formats.compact(run.totalRows),
      label: t("run.tabResultsLabel", { count: formats.number(run.totalRows) }),
    },
    plan: {
      text: formats.compact(phases),
      label: t("run.tabPlanLabel", { count: formats.number(phases) }),
    },
    profile: profile.status === "available"
      ? {
          text: formats.compact(profile.source.observationCount),
          label: t("run.tabProfileLabel", { count: formats.number(profile.source.observationCount) }),
        }
      : profile.status === "off"
        ? { text: t("run.tabProfileOff"), label: t("run.tabProfileOffLabel") }
        : { text: null, label: t(RUN_VIEW_LABELS.profile) },
  };
  const onKeyDown = (event: ReactKeyboardEvent<HTMLButtonElement>, index: number) => {
    let next: number | null = null;
    if (event.key === "ArrowRight") next = (index + 1) % RUN_VIEWS.length;
    if (event.key === "ArrowLeft") next = (index - 1 + RUN_VIEWS.length) % RUN_VIEWS.length;
    if (event.key === "Home") next = 0;
    if (event.key === "End") next = RUN_VIEWS.length - 1;
    if (next === null) return;
    event.preventDefault();
    const target = RUN_VIEWS[next]!;
    onSelect(target);
    window.requestAnimationFrame(() => document.getElementById(`${id}-tab-${target}`)?.focus());
  };
  return (
    <div className="run-page__tabs" role="tablist" aria-label={t("run.viewsAria")}>
      {RUN_VIEWS.map((item, index) => (
        <button
          key={item}
          id={`${id}-tab-${item}`}
          type="button"
          role="tab"
          aria-selected={item === view}
          aria-controls={`${id}-view`}
          aria-label={counts[item].label}
          aria-keyshortcuts={queryControlShortcut(item, t).ariaKeyShortcuts}
          title={titleWithShortcut(counts[item].label, queryControlShortcut(item, t), t)}
          tabIndex={item === view ? 0 : -1}
          className={cx("run-page__tab", item === view && "is-active")}
          data-run-view={item}
          onClick={() => { if (item !== view) onSelect(item); }}
          onKeyDown={(event) => onKeyDown(event, index)}
        >
          <WorkbenchIcon name={RUN_VIEW_ICONS[item]} />
          <span className="run-page__tab-label">{t(RUN_VIEW_LABELS[item])}</span>
          {counts[item].text !== null && (
            <span className={cx("run-page__tab-count", item === "profile" && profile.status === "off" && "is-off")}
              aria-hidden="true">{counts[item].text}</span>
          )}
        </button>
      ))}
    </div>
  );
}

/**
 * The Profile view (interim, ADR-0182): its Operators or Observations over
 * the bounded capture `runProfileReading` names, or why it has nothing — a
 * Run made with metrics off offers its SQL back with metrics on.
 */
function RunProfile({ session, execution, run, reading, part, selectedNodeId, onSelectNode, onShowInPlan, onSelectPart }: {
  session: InspectionSessionBinding;
  execution: QueryRunExecution;
  run: QueryRun;
  reading: RunProfileReading;
  part: RunProfilePart;
  selectedNodeId: string | null;
  onSelectNode(nodeId: string): void;
  onShowInPlan(nodeId: string): void;
  onSelectPart(part: RunProfilePart): void;
}) {
  const { formats, t } = useI18n();
  if (reading.status !== "available") {
    const name = runOrdinalName(execution.displayOrdinal, t);
    return (
      <div className="run-view run-view--empty" role="status">
        <p>{t(reading.status === "off" ? "run.profileOff" : "run.profileNone", { name })}</p>
        {reading.status === "off" && session.actions.useRunSql && (
          <button type="button" className="control-button"
            title={t("run.useThisSqlWithMetricsHint")}
            onClick={() => session.actions.useRunSql?.(execution.runId, { collectMetrics: true })}>
            {t("run.useThisSqlWithMetrics")}
          </button>
        )}
      </div>
    );
  }
  const { source } = reading;
  return (
    <div className="run-view run-profile-view">
      <RunViewToolbar>
        <RunViewToggle
          label={t("run.profilePartAria")}
          value={part}
          options={[
            { id: "operators", label: t("run.partOperators") },
            { id: "observations", label: t("run.partObservations") },
          ]}
          onSelect={onSelectPart}
        />
        {/* The bounded capture says what it is: captured observations on the
          * operators of one phase, never a complete count. */}
        <span className="run-view__coverage">
          {t("run.profileCaptured", {
            observations: formats.number(source.observationCount),
            operators: formats.number(source.operatorCount),
            phase: source.artifact.phase.nativeName,
          })}
        </span>
      </RunViewToolbar>
      <div className="run-view__surface">
        <DeferredMetricProfileView
          key={source.artifact.artifactId}
          projection={source.projection}
          part={part}
          selectedNodeId={selectedNodeId}
          onSelectNode={onSelectNode}
          onShowInPlan={onShowInPlan}
          durationMs={run.durationMs}
          totalRows={run.totalRows}
          totalBatches={run.totalBatches}
        />
      </div>
    </div>
  );
}
