import { useEffect, useId, useLayoutEffect, useRef, useState, type KeyboardEvent as ReactKeyboardEvent } from "react";
import { pluginRenderPerformance } from "../../api/pluginRenderPerformance";
import { useI18n, type MessageKey } from "../../i18n";
import type {
  InspectionRoute,
  InspectionSessionBinding,
  QueryRun,
  QueryRunExecution,
  RunEvidence as RunEvidenceRecord,
  RunProfileDisclosure,
  RunProfilePart,
  RunResultsPart,
  RunRoute,
  RunView,
} from "../../types";
import { RUN_VIEWS, offeredRunAddresses, preferredRunPhase } from "../../workbench/runPages";
import { RUN_VIEW_ICONS, RUN_VIEW_LABELS, runOrdinalName } from "../../workbench/runDisplayName";
import { projectionNodesByInstance } from "../../workbench/runMetrics";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";
import { titleWithShortcut } from "../primitives/controlShortcut";
import { queryControlShortcut } from "../query/queryShortcuts";
import { runProfileReading, type RunProfileReading } from "../../workbench/runProfile";
import { cx } from "../../shared/classNames";
import { DeferredPlanPane } from "../plan/DeferredPlanPane";
import { operatorProjection, type PlanPresentationState } from "../plan/planModel";
import { DeferredRunProfileView } from "./profile/DeferredRunProfileView";
import { FOLDED_PROFILE, INITIAL_PROFILE_PAGE, type ProfilePageState } from "./profile/profileState";
import { RunResultsView } from "./RunResultsView";
import { RunViewToggle, RunViewToolbar } from "./RunViewToolbar";
import { RunToolPortal, useRunToolDock, useRunToolPresence } from "../workbench/RunToolDock";

type Translate = ReturnType<typeof useI18n>["t"];
type Formats = ReturnType<typeof useI18n>["formats"];

const NO_PLAN_PRESENTATION: PlanPresentationState = Object.freeze({
  selections: new Map(),
  representations: new Map(),
  rawFocus: new Map(),
});

/**
 * A Run's evidence: Results in its Tool, with one Plan phase or Profile in
 * the Editor. A view is chosen by its
 * evidence Tab or the Outline (`selectRunView`, also ⌘1–⌘3's entry), its second view by
 * its toggle; every choice is a navigation, so Back returns to the view
 * before. The selected operator is read in its Tool, and Plan and
 * Profile lead to each other with the same Operator Instance selected.
 *
 * A succeeded Run reads its Results and its Run Evidence; a failed or
 * canceled Run that left evidence reads its Plan and Profile, and its
 * Results say it has no rows (#656 scenario 10, #653 D1).
 *
 * Its two children — the Tabs and the view — are the Run page's own rows, so
 * the page can lay its actions beside the Tabs when it is short.
 */
export function RunEvidence({ session, execution, run, evidence, route, onNavigate, onSelectView, onProfileDisclosure }: {
  session: InspectionSessionBinding;
  execution: QueryRunExecution;
  /** The Run's delivered Results; `null` for a failed or canceled Run. */
  run: QueryRun | null;
  /** The Run Evidence its segment delivered; `null` when it left none. */
  evidence: RunEvidenceRecord | null;
  route: RunRoute;
  onNavigate(route: InspectionRoute): void;
  onSelectView(view: RunView): void;
  /**
   * Keep how the Run Tab's Profile lists fold, as the Tab's own state (#655
   * D1); absent, the page keeps it while it is shown.
   */
  onProfileDisclosure?(disclosure: RunProfileDisclosure): void;
}) {
  const id = useId().replaceAll(":", "");
  const { t } = useI18n();
  const name = runOrdinalName(execution.displayOrdinal, t);
  const dock = useRunToolDock();
  const tabId = session.tab.tabId;
  const docked = dock !== null;
  const active = dock?.activeTabId === tabId;
  useRunToolPresence("runResults", tabId, docked);
  // Results has an address for navigation, while Plan/Profile keep the Editor.
  const primary = useRef<Exclude<RunRoute, { view: "results" }>>(
    preferredRunPhase(evidence) !== null
      ? { root: "run", view: "plan", phase: preferredRunPhase(evidence) }
      : { root: "run", view: "profile", part: "operators" },
  );
  if (route.view !== "results") primary.current = route;
  const remembered = session.tab.kind === "run" ? session.tab.evidenceViews : undefined;
  const shownRoute = docked && route.view === "results" ? remembered?.editor ?? primary.current : route;
  const resultsPart = useRef<RunResultsPart>("rows");
  if (route.view === "results") resultsPart.current = route.part;
  else if (remembered) resultsPart.current = remembered.results;
  const reveal = useRef(dock?.reveal);
  reveal.current = dock?.reveal;
  const resultAddress = route.view === "results" ? route.part : null;
  useEffect(() => {
    if (active && resultAddress !== null) reveal.current?.("runResults");
  }, [active, execution.runId, resultAddress]);
  // The Run's delivered evidence is on its page: the Query's render commit
  // (a development performance probe; a no-op when none is armed). Its grid
  // reports its own first visible rows, when its Rows are the view shown.
  const runId = execution.runId;
  useLayoutEffect(() => pluginRenderPerformance.committed(runId), [runId]);
  // How this page presents its phases while it is shown (presentation only).
  const [plan, setPlan] = useState<PlanPresentationState>(NO_PLAN_PRESENTATION);
  // The Operator Instance Profile reads; Plan's Executed phase selects its node.
  const [profileInstance, setProfileInstance] = useState<number | null>(null);
  // How this page presents its Profile while it is shown (presentation only).
  const [profilePage, setProfilePage] = useState<ProfilePageState>(INITIAL_PROFILE_PAGE);
  // How its two lists fold: the Run Tab's own state, or the page's without one.
  const [localDisclosure, setLocalDisclosure] = useState<RunProfileDisclosure>(FOLDED_PROFILE);
  const disclosure = onProfileDisclosure
    ? (session.tab.kind === "run" ? session.tab.profileDisclosure : undefined) ?? FOLDED_PROFILE
    : localDisclosure;
  // An Operator Instance Profile asked Plan to show that the Map does not draw.
  const [undrawnInstance, setUndrawnInstance] = useState<number | null>(null);
  const scrollTops = useRef<Record<RunResultsPart, number>>({ rows: 0, batches: 0 });
  const profile = runProfileReading(evidence);
  const executed = evidence?.plan.artifacts.find((artifact) => artifact.phase.nativeId === "physical.executed") ?? null;
  const executedProjection = executed ? operatorProjection(executed) : null;
  const selectNode = (artifactId: string, nodeId: string): PlanPresentationState => {
    const selections = new Map(plan.selections);
    selections.set(artifactId, nodeId);
    return { ...plan, selections };
  };
  // The node an Operator Instance is drawn by first on the Executed Map.
  const nodeOf = (instance: number) => executedProjection
    ? projectionNodesByInstance(executedProjection).get(instance)?.[0] ?? null : null;
  const selectedInstance = profileInstance
    ?? instanceOfNode(executedProjection, executed ? plan.selections.get(executed.artifactId) ?? null : null);
  const showInProfile = profile.status === "available" && executed ? {
    artifactId: executed.artifactId,
    show(nodeId: string) {
      setPlan(selectNode(executed.artifactId, nodeId));
      setUndrawnInstance(null);
      setProfileInstance(instanceOfNode(executedProjection, nodeId));
      onNavigate({ root: "run", view: "profile", part: "operators" });
    },
    showInstance(instance: number) {
      setProfileInstance(instance);
      onNavigate({ root: "run", view: "profile", part: "operators" });
    },
    showProfile() { onNavigate({ root: "run", view: "profile", part: "operators" }); },
  } : null;
  // Choosing another operator on the Map ends what Plan said of one it does not draw.
  const presentPlan = (next: PlanPresentationState) => {
    if (next.selections !== plan.selections) setUndrawnInstance(null);
    setPlan(next);
  };
  const selectInstance = (instance: number) => {
    setProfileInstance(instance);
    // Another operator ends what Plan said of one its Map does not draw.
    setUndrawnInstance((current) => (current === instance ? current : null));
    const nodeId = nodeOf(instance);
    if (executed && nodeId !== null) setPlan(selectNode(executed.artifactId, nodeId));
  };
  // Profile's operator in Plan (#655 Q3): the node that draws the same
  // instance selected on the Map, or, past the Map's node limit, Plan saying
  // that it does not draw it.
  const showInPlan = (instance: number) => {
    if (!executed) return;
    const nodeId = nodeOf(instance);
    const next = nodeId === null ? plan : selectNode(executed.artifactId, nodeId);
    const representations = new Map(next.representations);
    representations.set(executed.artifactId, "map");
    setPlan({ ...next, representations });
    setUndrawnInstance(nodeId === null ? instance : null);
    setProfileInstance(instance);
    onNavigate({ root: "run", view: "plan", phase: executed.phase.nativeId });
  };

  const results = run !== null ? (
    <RunResultsView
      run={run}
      part={resultsPart.current}
      scrollTop={scrollTops.current[resultsPart.current]}
      onScrollTopChange={(part, top) => { scrollTops.current[part] = top; }}
      onSelectPart={(part) => onNavigate({ root: "run", view: "results", part })}
    />
  ) : (
    <div className="run-view run-view--empty" role="status">
      <p>{t(execution.state === "canceled" ? "run.resultsNoneCanceled" : "run.resultsNoneFailed", { name })}</p>
    </div>
  );
  const selectView = (view: RunView) => {
    if (view === "results" && active) dock?.reveal("runResults");
    onSelectView(view);
  };
  return (
    <>
      {docked && <RunToolPortal view="runResults" tabId={tabId}>{results}</RunToolPortal>}
      <RunEvidenceTabs
        id={id}
        view={shownRoute.view}
        resultsShown={docked ? active && dock.shown.has("runResults") : undefined}
        run={run}
        evidence={evidence}
        profile={profile}
        onSelect={selectView}
      />
      <div
        id={`${id}-view`}
        className={cx("run-page__view", `is-${shownRoute.view}`)}
        role={docked ? "region" : "tabpanel"}
        aria-labelledby={`${id}-tab-${shownRoute.view}`}
      >
        {shownRoute.view === "results" ? results : shownRoute.view === "plan" ? (
          <DeferredPlanPane
            runId={execution.runId}
            displayName={name}
            evidence={evidence}
            height="fill"
            phase={shownRoute.phase}
            toolTabId={docked ? tabId : undefined}
            onSelectPhase={(phase) => onNavigate({ root: "run", view: "plan", phase })}
            presentation={plan}
            onPresentationChange={presentPlan}
            onShowInProfile={showInProfile}
            undrawnInstance={undrawnInstance}
          />
        ) : (
          <RunProfile
            session={session}
            execution={execution}
            reading={profile}
            part={shownRoute.part}
            selectedInstance={selectedInstance}
            onSelectInstance={selectInstance}
            onShowInPlan={executedProjection ? showInPlan : null}
            drawnInstance={(instance) => nodeOf(instance) !== null}
            onSelectPart={(part) => onNavigate({ root: "run", view: "profile", part })}
            disclosure={disclosure}
            onDisclosure={onProfileDisclosure ?? setLocalDisclosure}
            page={profilePage}
            onPage={setProfilePage}
          />
        )}
      </div>
    </>
  );
}

/** The instance an Executed node draws; `null` for no node or no link. */
function instanceOfNode(projection: ReturnType<typeof operatorProjection>, nodeId: string | null): number | null {
  if (!projection || nodeId === null) return null;
  return projection.nodes.find((node) => node.id === nodeId)?.operatorInstanceId ?? null;
}

/** The count a Profile Tab reads (#655 Q6): its observations, or what became of its capture. */
function profileCount(profile: RunProfileReading, formats: Formats, t: Translate): {
  readonly text: string | null;
  readonly label: string;
  readonly quiet: boolean;
} {
  switch (profile.status) {
    case "available": {
      const count = profile.source.observationCount;
      const capture = profile.source.capture;
      if (capture.outcome === "partial") {
        return {
          text: t("run.tabProfilePartial", { count: formats.compact(count) }),
          label: t("run.tabProfilePartialLabel", { count: formats.number(count) }),
          quiet: true,
        };
      }
      return {
        text: formats.compact(count),
        label: t(capture.outcome === "incomplete" ? "run.tabProfileIncompleteLabel" : "run.tabProfileLabel",
          { count: formats.number(count) }),
        quiet: false,
      };
    }
    case "notKept":
      return { text: t("run.tabProfileNotKept"), label: t("run.tabProfileNotKeptLabel"), quiet: true };
    case "off":
      return { text: t("run.tabProfileOff"), label: t("run.tabProfileOffLabel"), quiet: true };
    case "notDelivered":
      return { text: null, label: t(RUN_VIEW_LABELS.profile), quiet: false };
  }
}

/**
 * The page's three evidence Tabs, each with the count it reads: the rows the
 * Run produced, the plan phases it delivered (`3 of 4` when one did not
 * arrive), the metric observations its Profile reads or what became of its
 * capture. Arrow keys move between them, and every choice is the same
 * `selectRunView` the Outline's view rows use. ⌘1–⌘3 choose them too (#658
 * Q3), so each names its key at every width.
 */
function RunEvidenceTabs({ id, view, resultsShown, run, evidence, profile, onSelect }: {
  id: string;
  view: RunView;
  /** In the Workbench Results reveals a Tool independently of the Editor view. */
  resultsShown?: boolean;
  run: QueryRun | null;
  evidence: RunEvidenceRecord | null;
  profile: RunProfileReading;
  onSelect(view: RunView): void;
}) {
  const { formats, t } = useI18n();
  const phases = offeredRunAddresses(run, evidence).phases.length;
  // The phases the segment holds, as the Plan view counts them: a phase its
  // Worker could not keep is named there, never counted as undelivered.
  const expected = evidence ? evidence.plan.expectedPhases - evidence.plan.notKept.length : phases;
  const profileTab = profileCount(profile, formats, t);
  const counts: Record<RunView, { readonly text: string | null; readonly label: string; readonly quiet: boolean }> = {
    results: run !== null
      ? {
          text: formats.compact(run.totalRows),
          label: t("run.tabResultsLabel", { count: formats.number(run.totalRows) }),
          quiet: false,
        }
      : { text: null, label: t("run.tabResultsNoneLabel"), quiet: false },
    plan: phases < expected
      ? {
          text: t("run.tabPlanPartial", { count: formats.number(phases), total: formats.number(expected) }),
          label: t("run.tabPlanPartialLabel", { count: formats.number(phases), total: formats.number(expected) }),
          quiet: true,
        }
      : {
          text: formats.compact(phases),
          label: t("run.tabPlanLabel", { count: formats.number(phases) }),
          quiet: false,
        },
    profile: profileTab,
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
    <div className="run-page__tabs" role={resultsShown === undefined ? "tablist" : "group"} aria-label={t("run.viewsAria")}>
      {RUN_VIEWS.map((item, index) => (
        <button
          key={item}
          id={`${id}-tab-${item}`}
          type="button"
          role={resultsShown === undefined ? "tab" : undefined}
          aria-selected={resultsShown === undefined ? item === view : undefined}
          aria-pressed={resultsShown === undefined ? undefined : item === "results" ? resultsShown : item === view}
          aria-expanded={resultsShown !== undefined && item === "results" ? resultsShown : undefined}
          aria-controls={resultsShown !== undefined && item === "results" ? "run-tool-runResults" : `${id}-view`}
          aria-label={counts[item].label}
          aria-keyshortcuts={queryControlShortcut(item, t).ariaKeyShortcuts}
          title={titleWithShortcut(counts[item].label, queryControlShortcut(item, t), t)}
          tabIndex={resultsShown !== undefined || item === view ? 0 : -1}
          className={cx("run-page__tab", (item === "results" && resultsShown !== undefined ? resultsShown : item === view) && "is-active")}
          data-run-view={item}
          onClick={() => { if (item !== view || resultsShown !== undefined) onSelect(item); }}
          onKeyDown={(event) => onKeyDown(event, index)}
        >
          <WorkbenchIcon name={RUN_VIEW_ICONS[item]} />
          <span className="run-page__tab-label">{t(RUN_VIEW_LABELS[item])}</span>
          {counts[item].text !== null && (
            <span className={cx("run-page__tab-count", counts[item].quiet && "is-off")}
              aria-hidden="true">{counts[item].text}</span>
          )}
        </button>
      ))}
    </div>
  );
}

/**
 * Why a capture was not kept, once, as Profile says it (#655 Q6): the budget
 * and at least how many observations it held, a freeze that failed, the
 * reader's cancel, or the delivery that stopped and why.
 */
export function notKeptReason(
  reading: Extract<RunProfileReading, { status: "notKept" }>,
  name: string,
  formats: Formats,
  t: Translate,
): { readonly text: string; readonly remedy: MessageKey | null } {
  const { capture, interruption } = reading;
  switch (capture.reason) {
    case "exceedsBudget":
      return capture.budget === "stagedEvidence"
        ? {
            text: t("run.profileNotKeptStaged", {
              name, budget: formats.number(capture.budgetMib ?? 0),
              count: formats.number(capture.atLeastObservations ?? 0),
            }),
            remedy: "run.profileNotKeptStagedRemedy",
          }
        : {
            text: t("run.profileNotKeptBudget", {
              name, budget: formats.number(capture.budgetMib ?? 0),
              count: formats.number(capture.atLeastObservations ?? 0),
            }),
            remedy: "run.profileNotKeptBudgetRemedy",
          };
    case "freezeFailed":
      return { text: t("run.profileNotKeptFreeze", { name }), remedy: null };
    case "canceledWhileKeeping":
      return { text: t("run.profileNotKeptCanceled", { name }), remedy: null };
    case "deliveryInterrupted":
      return {
        text: t(interruption === "workerStopped" ? "run.profileNotKeptWorkerStopped"
          : interruption === "chunkInvalid" ? "run.profileNotKeptChunkInvalid" : "run.profileNotKeptChunkUnavailable",
        { name }),
        remedy: null,
      };
  }
}

/**
 * The reason an incomplete or partial capture is read with, said once on top
 * of its Profile (#655 Q6): its observations stay readable.
 */
function captureNote(
  capture: Extract<RunProfileReading, { status: "available" }>["source"]["capture"],
  execution: QueryRunExecution,
  t: Translate,
): string | null {
  if (capture.outcome === "partial") {
    return t(execution.state === "canceled" ? "run.profilePartialCanceled" : "run.profilePartialFailed");
  }
  if (capture.outcome === "incomplete") {
    return t(capture.reason === "producerTrackingUnavailable"
      ? "run.profileIncompleteUntracked" : "run.profileIncompleteRunning");
  }
  return null;
}

/**
 * The Profile view (#655, ADR-0182): its Operators or Observations over the
 * Run's Run Evidence (`runProfileReading`), an incomplete or partial
 * capture's reason said once on top, or why it has nothing — a Run made
 * with metrics off offers its SQL back with metrics on, a capture not kept
 * says why and what to do (#655 Q6).
 */
function RunProfile({
  session, execution, reading, part, selectedInstance, onSelectInstance, onShowInPlan, drawnInstance, onSelectPart,
  disclosure, onDisclosure, page, onPage,
}: {
  session: InspectionSessionBinding;
  execution: QueryRunExecution;
  reading: RunProfileReading;
  part: RunProfilePart;
  selectedInstance: number | null;
  onSelectInstance(instance: number): void;
  onShowInPlan: ((instance: number) => void) | null;
  drawnInstance(instance: number): boolean;
  onSelectPart(part: RunProfilePart): void;
  disclosure: RunProfileDisclosure;
  onDisclosure(next: RunProfileDisclosure): void;
  page: ProfilePageState;
  onPage(next: (current: ProfilePageState) => ProfilePageState): void;
}) {
  const { formats, t } = useI18n();
  const name = runOrdinalName(execution.displayOrdinal, t);
  if (reading.status !== "available") {
    const notKept = reading.status === "notKept" ? notKeptReason(reading, name, formats, t) : null;
    return (
      <div className="run-view run-view--empty" role="status" data-profile-status={reading.status}>
        <p>{notKept?.text ?? t(reading.status === "off" ? "run.profileOff" : "run.profileNone", { name })}</p>
        {notKept?.remedy && <p>{t(notKept.remedy)}</p>}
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
  const note = captureNote(source.capture, execution, t);
  const coverage = t("run.profileCoverage", {
    observations: formats.number(source.observationCount),
    operators: formats.number(source.operatorCount),
  });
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
        {/* A narrow view ellipsizes it, and its hover keeps it whole. */}
        <span className="run-view__coverage" title={coverage}>{coverage}</span>
      </RunViewToolbar>
      {note !== null && <p className="run-view__note" role="note" data-capture-outcome={source.capture.outcome}>{note}</p>}
      <div className="run-view__surface">
        <DeferredRunProfileView
          key={execution.runId}
          metrics={source.metrics}
          part={part}
          selectedInstance={selectedInstance}
          onSelectInstance={onSelectInstance}
          onShowInPlan={onShowInPlan}
          drawnInstance={drawnInstance}
          disclosure={disclosure}
          onDisclosure={onDisclosure}
          page={page}
          onPage={onPage}
        />
      </div>
    </div>
  );
}
