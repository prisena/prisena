import {
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent as ReactKeyboardEvent,
  type ReactNode,
} from "react";
import { useI18n } from "../../i18n";
import { artifactMetrics, projectionNodesByInstance } from "../../workbench/runMetrics";
import { TABLE_HEIGHT } from "../table/tableGeometry";
import type { ViewportHeight } from "../table/VirtualTable";
import type {
  PlanArtifact,
  PlanPhaseNotKept,
  RunEvidence,
} from "../../types";
import { PlanCaptureWarnings } from "./PlanCaptureWarnings";
import { PlanMapView } from "./PlanMapView";
import { PlanComparePane } from "./PlanComparePane";
import { PlanEvidenceBadge } from "./PlanEvidenceBadge";
import { PlanNodeInspector } from "./PlanNodeInspector";
import { PlanRawView } from "./PlanRawView";
import {
  EMPTY_PLAN_PRESENTATION,
  PLAN_REPRESENTATIONS,
  operatorProjection,
  rawCutOperator,
  rememberPlanRepresentation,
  rememberPlanProjectionNode,
  resolvePlanRepresentation,
  selectedPlanRepresentation,
  selectedPlanProjectionNode,
  type PlanPresentationState,
  type PlanRepresentation,
} from "./planModel";
import { usePresentationChoice } from "../../shared/presentationMemory";
import { WORKBENCH_PRESENTATION } from "../../workbenchState";
import { cx } from "../../shared/classNames";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";
import { RunToolPortal, useRunToolDock, useRunToolPresence } from "../workbench/RunToolDock";

/**
 * Each plan phase the Run's Worker could not keep, said once with the bound
 * it did not fit (acceptance findings 1 and 2): the plan phases' own, or the
 * Worker's staged evidence. The phase keeps its engine-native name.
 */
export function PlanPhasesNotKept({ phases }: { phases: readonly PlanPhaseNotKept[] }) {
  const { t, formats } = useI18n();
  return (
    <ul className="plan-pane__not-kept-list">
      {phases.map(({ phase, budget, budgetMib }) => (
        <li key={phase.nativeId} data-plan-phase={phase.nativeId}>
          {t(budget === "planPhases" ? "plan.phaseNotKeptPlanPhases" : "plan.phaseNotKeptStaged", {
            phase: phase.nativeName,
            budget: formats.number(budgetMib),
          })}
        </li>
      ))}
    </ul>
  );
}

/** The way from Plan to Profile: one Executed operator's Operator Instance, or Profile itself. */
export interface PlanProfileLink {
  /** The phase whose nodes Profile's Operator Instances draw: the Executed phase. */
  readonly artifactId: string;
  /** Show the instance this node draws in Profile, selected there. */
  show(nodeId: string): void;
  /** Show one Operator Instance in Profile, selected there, whether or not the Map draws it. */
  showInstance(instance: number): void;
  /** Show Profile, where every observation is (ADR-0180 decision 14). */
  showProfile(): void;
}

/**
 * A Run page's Plan view (ADR-0182): one delivered plan phase at a time, the
 * phase its address names, drawn as its Map or its authoritative Raw text —
 * a presentation choice, not an address — with the selected operator's quick
 * look in the Workbench Tool Dock. The phases are the Run Evidence segment's (ADR-0181
 * decision 3); a phase that did not arrive is unavailable and the view says
 * so, `3 of 4` (#656 scenario 15), and a phase its Worker could not keep is
 * named with the bound it did not fit, once. Metrics are read from the Run's
 * metrics index, only for the Executed phase.
 */
export function PlanPane({
  runId,
  displayName,
  evidence,
  height = TABLE_HEIGHT.plan,
  phase,
  onSelectPhase,
  presentation,
  onPresentationChange,
  onShowInProfile,
  undrawnInstance,
  toolTabId,
}: {
  runId: string;
  /** The producing Run Tab; its operator quick look follows the active Tab's Tool Dock. */
  toolTabId?: string;
  /** The Run's name, for the Phase Pair. */
  displayName?: string;
  /** The Run's evidence; `null` when it delivered none. */
  evidence: RunEvidence | null;
  height?: ViewportHeight;
  /**
   * The phase the Run page's address names, by the engine's phase id; the
   * Run's preferred phase where it names none or one this Run did not retain.
   * Omitted, the pane keeps its own choice.
   */
  phase?: string | null;
  /** Choosing a phase is a navigation to its address. */
  onSelectPhase?(phase: string): void;
  /** The page's presentation of this Run's phases; omitted, the pane keeps its own. */
  presentation?: PlanPresentationState;
  onPresentationChange?(next: PlanPresentationState): void;
  /** The way to the Run's Profile; omitted where Profile reads none of this Run's metrics. */
  onShowInProfile?: PlanProfileLink | null;
  /**
   * An Operator Instance Profile asked Plan to show that the Executed Map
   * does not draw (#655 Q3): Plan says so and leads back.
   */
  undrawnInstance?: number | null;
}) {
  const { t } = useI18n();
  if (!evidence) {
    return (
      <div className="plan-pane plan-pane--unavailable" role="status">
        <div className="plan-pane__unavailable">
          <WorkbenchIcon name="unavailable" />
          <p>{t("plan.unavailableMessage")}</p>
        </div>
      </div>
    );
  }
  return (
    <PopulatedPlanPane
      key={runId}
      runId={runId}
      displayName={displayName}
      evidence={evidence}
      height={height}
      phase={phase}
      onSelectPhase={onSelectPhase}
      presentation={presentation}
      onPresentationChange={onPresentationChange}
      onShowInProfile={onShowInProfile ?? null}
      undrawnInstance={undrawnInstance ?? null}
      toolTabId={toolTabId}
    />
  );
}

function PopulatedPlanPane({
  runId,
  displayName,
  evidence,
  height,
  phase,
  onSelectPhase,
  presentation: controlledPresentation,
  onPresentationChange,
  onShowInProfile,
  undrawnInstance,
  toolTabId,
}: {
  runId: string;
  toolTabId?: string;
  displayName?: string;
  evidence: RunEvidence;
  height: ViewportHeight;
  phase: string | null | undefined;
  onSelectPhase?(phase: string): void;
  presentation?: PlanPresentationState;
  onPresentationChange?(next: PlanPresentationState): void;
  onShowInProfile: PlanProfileLink | null;
  undrawnInstance: number | null;
}) {
  const { t, formats } = useI18n();
  const toolDock = useRunToolDock();
  const dockedInspector = toolDock !== null && toolTabId !== undefined;
  const paneId = useId().replaceAll(":", "");
  const selectedPhaseRef = useRef<HTMLButtonElement | null>(null);
  const compareButtonRef = useRef<HTMLButtonElement | null>(null);
  const [mode, setMode] = useState<"inspect" | "phasePair">("inspect");
  const [localPresentation, setLocalPresentation] = useState<PlanPresentationState>(EMPTY_PLAN_PRESENTATION);
  const presentation = controlledPresentation ?? localPresentation;
  const present = (next: PlanPresentationState) => {
    if (onPresentationChange) onPresentationChange(next);
    else setLocalPresentation(next);
  };
  const [localPhase, setLocalPhase] = useState<string | null>(null);
  const plan = evidence.plan;
  const artifacts = useMemo(
    () => [...plan.artifacts].sort((left, right) => left.phase.order - right.phase.order),
    [plan.artifacts],
  );
  // The phases the segment holds that did not arrive whole (ADR-0181
  // decision 5); those its Worker could not keep are named apart.
  const undelivered = Math.max(0, plan.expectedPhases - artifacts.length - plan.notKept.length);
  const shownPhase = phase === undefined ? localPhase : phase;
  const artifact = artifacts.find((item) => item.phase.nativeId === shownPhase)
    ?? preferredArtifact(artifacts)
    ?? null;
  const projection = artifact ? operatorProjection(artifact) : null;
  // Only the Executed phase reads the Run's metrics (ADR-0180 decision 12).
  const metrics = artifact ? artifactMetrics(evidence, artifact) : null;
  // The representation the reader last chose for any Plan, kept across Runs
  // and restarts (ADR-0173): Map or Raw.
  const [preferredView, setPreferredView] = usePresentationChoice(
    WORKBENCH_PRESENTATION,
    "plan.representation",
    PLAN_REPRESENTATIONS,
    "map",
  );
  const activeView = artifact
    ? selectedPlanRepresentation(artifact, presentation.representations, preferredView)
    : "raw";
  const selectedNode = artifact
    ? selectedPlanProjectionNode(artifact, presentation.selections)
    : null;

  useEffect(() => {
    if (artifact) {
      selectedPhaseRef.current?.scrollIntoView?.({ block: "nearest", inline: "nearest" });
    }
  }, [artifact?.artifactId]);

  if (!artifact) {
    return (
      <div className="plan-pane plan-pane--unavailable" role="status">
        <div className="plan-pane__unavailable">
          {plan.notKept.length > 0 ? (
            <>
              <PlanPhasesNotKept phases={plan.notKept} />
              {undelivered > 0 && (
                <p>{undelivered === 1
                  ? t("plan.otherPhaseNotDelivered")
                  : t("plan.otherPhasesNotDelivered", { count: formats.number(undelivered) })}</p>
              )}
            </>
          ) : (
            <p>{undelivered > 0
              ? t("plan.phasesNotDelivered", { count: formats.number(undelivered) })
              : t("plan.noArtifacts")}</p>
          )}
        </div>
      </div>
    );
  }

  if (mode === "phasePair") {
    return (
      <PlanComparePane
        runId={runId}
        displayName={displayName}
        evidence={evidence}
        height={height}
        onShowInProfile={onShowInProfile}
        onClose={() => {
          setMode("inspect");
          window.requestAnimationFrame(() => compareButtonRef.current?.focus());
        }}
      />
    );
  }

  const selectArtifact = (nextArtifact: PlanArtifact) => {
    if (onSelectPhase) onSelectPhase(nextArtifact.phase.nativeId);
    else setLocalPhase(nextArtifact.phase.nativeId);
  };
  const selectView = (nextView: PlanRepresentation) => {
    present({
      ...presentation,
      representations: rememberPlanRepresentation(presentation.representations, artifact, nextView),
    });
    if (resolvePlanRepresentation(artifact, nextView) === nextView) setPreferredView(nextView);
  };
  const selectNode = (nodeId: string) => {
    if (toolDock && toolDock.activeTabId === toolTabId) toolDock.reveal("planOperator");
    // Another operator ends the Raw line the quick look asked for.
    const rawFocus = new Map(presentation.rawFocus);
    rawFocus.delete(artifact.artifactId);
    present({
      ...presentation,
      selections: rememberPlanProjectionNode(presentation.selections, artifact, nodeId),
      rawFocus: rawFocus.size === presentation.rawFocus.size ? presentation.rawFocus : rawFocus,
    });
  };
  const showInRaw = (nodeId: string) => {
    const rawFocus = new Map(presentation.rawFocus);
    rawFocus.set(artifact.artifactId, nodeId);
    present({
      selections: rememberPlanProjectionNode(presentation.selections, artifact, nodeId),
      representations: rememberPlanRepresentation(presentation.representations, artifact, "raw"),
      rawFocus,
    });
  };
  const completeness = activeView === "raw"
    ? artifact.raw.completeness
    : projection?.completeness ?? artifact.raw.completeness;
  const viewOptions: Array<{
    id: PlanRepresentation;
    label: string;
    enabled: boolean;
  }> = [
    { id: "map", label: t("plan.map"), enabled: Boolean(projection?.nodes.length) },
    { id: "raw", label: t("plan.raw"), enabled: true },
  ];
  const activePhaseIndex = artifacts.findIndex((item) => item.artifactId === artifact.artifactId);
  const profileLink = onShowInProfile !== null && onShowInProfile.artifactId === artifact.artifactId
    ? onShowInProfile : null;
  const origin = plan.origin === "browserMock" ? t("plan.browserMock") : t("plan.nativeEvidence");
  const producer = t("plan.producedBy", {
    producer: plan.producer?.namespace ?? t("plan.producerUnknown"),
    version: plan.producer?.engineVersion ?? "",
  });
  // The Executed phase against the Run's Operator Instances (#655 Q3): how
  // many the Map did not draw, and where a cut Raw text stopped.
  const operators = metrics !== null ? metrics.evidence.operators : null;
  const drawnInstances = operators !== null && projection ? projectionNodesByInstance(projection).size : null;
  const notDrawn = operators !== null && drawnInstances !== null ? Math.max(0, operators.length - drawnInstances) : 0;
  const rawCut = operators !== null ? rawCutOperator(artifact, operators) : null;
  const undrawn = undrawnInstance !== null && operators !== null && profileLink !== null
    ? operators[undrawnInstance] ?? null : null;

  return (
    <section
      className={cx("plan-pane", height === "fill" && "is-fill")}
      aria-label={t("plan.title")}
      style={{
        "--plan-pane-height": height === "fill" ? "100%" : `${height}px`,
      } as CSSProperties}
    >
      <div className="plan-pane__toolbar">
        <div
          className="plan-phase-tabs segmented-control"
          role="tablist"
          aria-label={t("plan.phaseSelectorAria")}
        >
          {artifacts.map((item, index) => (
            <button
              ref={item.artifactId === artifact.artifactId ? selectedPhaseRef : undefined}
              id={`${paneId}-phase-${index}`}
              type="button"
              role="tab"
              aria-controls={`${paneId}-artifact`}
              aria-selected={item.artifactId === artifact.artifactId}
              tabIndex={item.artifactId === artifact.artifactId ? 0 : -1}
              className={item.artifactId === artifact.artifactId ? "is-active" : ""}
              key={item.artifactId}
              // A narrow strip ellipsizes the phase's names; hover keeps them whole.
              title={t("plan.phaseTitle", { name: item.phase.nativeName, id: item.phase.nativeId })}
              onClick={() => selectArtifact(item)}
              onKeyDown={(event) => handleTabKey(
                event,
                artifacts,
                index,
                selectArtifact,
              )}
            >
              <span>{item.phase.nativeName}</span>
              <small>{item.phase.nativeId}</small>
            </button>
          ))}
        </div>
        <div className="plan-pane__view-controls">
          <div
            className="plan-view-tabs segmented-control"
            role="toolbar"
            aria-label={t("plan.viewSelectorAria")}
          >
            {viewOptions.map((item) => (
              <button
                type="button"
                aria-pressed={item.id === activeView}
                aria-disabled={!item.enabled}
                disabled={!item.enabled}
                className={item.id === activeView ? "is-active" : ""}
                key={item.id}
                title={!item.enabled ? t("plan.viewUnavailable") : undefined}
                onClick={() => selectView(item.id)}
              >
                {item.label}
              </button>
            ))}
          </div>
          <button
            ref={compareButtonRef}
            type="button"
            className="plan-pane__phase-pair-button control-button"
            disabled={artifacts.length < 2}
            title={artifacts.length < 2 ? t("plan.compareUnavailable") : undefined}
            onClick={() => setMode("phasePair")}
          >
            {t("plan.comparePhases")}
          </button>
          {/* A narrow Pane draws the origin as its dot; its words stay the
            * badge's and lead the hover (#659 D2). */}
          <span className="plan-pane__origin" title={`${origin} · ${producer} · ${runId}`}>
            <PlanEvidenceBadge provenance={plan.origin === "browserMock" ? "mock" : "native"}>
              <span className="plan-pane__origin-label">{origin}</span>
            </PlanEvidenceBadge>
            <span className="plan-pane__producer">{producer}</span>
          </span>
        </div>
      </div>

      <div
        id={`${paneId}-artifact`}
        className="plan-pane__artifact"
        role="tabpanel"
        aria-labelledby={`${paneId}-phase-${Math.max(0, activePhaseIndex)}`}
        tabIndex={0}
      >
      {/* What the artifact lacks, and only that (ADR-0157, ADR-0175): a
        * complete artifact of the executed instance, read from the engine's
        * own capture, every phase delivered, is the rest state and says
        * nothing. A phase that did not arrive is said once (#656 scenario 15). */}
      {(completeness !== "complete" || artifact.executionBinding !== "sameExecutionInstance" || undelivered > 0) && (
        <div className="plan-pane__evidence-bar">
          {completeness !== "complete" && (
            <PlanEvidenceBadge completeness={completeness}>{t("plan.truncated")}</PlanEvidenceBadge>
          )}
          {artifact.executionBinding !== "sameExecutionInstance" && (
            <PlanEvidenceBadge>{t("plan.planOnly")}</PlanEvidenceBadge>
          )}
          {undelivered > 0 && (
            <PlanEvidenceBadge completeness="truncated">
              {t("plan.phasesDelivered", {
                // Of the phases the segment holds: a phase its Worker could
                // not keep is named apart, never counted as delivered.
                count: formats.number(artifacts.length),
                total: formats.number(plan.expectedPhases - plan.notKept.length),
              })}
            </PlanEvidenceBadge>
          )}
        </div>
      )}

      {plan.notKept.length > 0 && (
        <div className="plan-pane__not-kept" role="note">
          <WorkbenchIcon name="unavailable" />
          <PlanPhasesNotKept phases={plan.notKept} />
        </div>
      )}

      <PlanCaptureWarnings runWarnings={plan.warnings} artifact={artifact}
        projection={projection} onSelectNode={nodeId => { selectNode(nodeId); if (activeView === "raw") selectView("map"); }} />

      {activeView === "map" && projection && profileLink !== null && (undrawn !== null || notDrawn > 0) && (
        <div className="plan-pane__map-limit" role="note">
          <WorkbenchIcon name="unavailable" />
          <span>
            {undrawn !== null
              ? t("plan.operatorNotDrawn", { operator: undrawn.nativeKind, instance: formats.number(undrawn.instance) })
              : t(notDrawn === 1 ? "plan.mapNotDrawnOne" : "plan.mapNotDrawn", {
                  count: formats.number(notDrawn),
                  drawn: formats.number(drawnInstances ?? 0),
                  total: formats.number(operators?.length ?? 0),
                })}
          </span>
          <button
            type="button"
            className="control-button"
            onClick={() => (undrawn !== null ? profileLink.showInstance(undrawn.instance) : profileLink.showProfile())}
          >
            {t("plan.showInProfile")}
          </button>
        </div>
      )}

      <div className="plan-pane__surface">
        {activeView === "raw" ? (
          <PlanRawView
            artifact={artifact}
            height={height}
            markedNodeId={presentation.rawFocus.get(artifact.artifactId) ?? null}
            onShowProfile={profileLink ? () => profileLink.showProfile() : null}
            limitBytes={plan.limits?.maxRawBytes ?? null}
            cut={rawCut === null || operators === null ? null : {
              operator: operators[rawCut.instance]?.nativeKind ?? "",
              instance: rawCut.instance,
              partway: rawCut.partway,
            }}
          />
        ) : projection ? (
          <div
            className={cx("plan-structured-view", !dockedInspector && "has-quick-look")}
            role="region"
            aria-label={t("plan.map")}
          >
            <div className="plan-structured-view__primary">
              <PlanMapView
                projection={projection}
                metrics={metrics}
                selectedNodeId={selectedNode?.id ?? null}
                onSelectNode={selectNode}
              />
            </div>
            <PlanOperatorQuickLook toolTabId={dockedInspector ? toolTabId : undefined}>
              <PlanNodeInspector
                artifact={artifact}
                node={selectedNode}
                metrics={metrics}
                tabIndex={0}
                onShowInProfile={profileLink && selectedNode ? () => profileLink.show(selectedNode.id) : null}
                onShowInRaw={selectedNode ? () => showInRaw(selectedNode.id) : null}
              />
            </PlanOperatorQuickLook>
          </div>
        ) : null}
      </div>
      </div>
    </section>
  );
}

/** Keep the quick look's evidence owned by its Plan while the Dock owns its placement. */
function PlanOperatorQuickLook({ toolTabId, children }: { toolTabId?: string; children: ReactNode }) {
  const toolDock = useRunToolDock();
  useRunToolPresence("planOperator", toolTabId, toolTabId !== undefined);
  const reveal = useRef(toolDock?.reveal);
  reveal.current = toolDock?.reveal;
  const active = toolTabId !== undefined && toolDock?.activeTabId === toolTabId;
  // Opening a Map or activating its Tab reveals the inspector once. Its own
  // collapse remains respected through subsequent layout and evidence renders.
  useEffect(() => {
    if (active) reveal.current?.("planOperator");
  }, [active]);
  return toolTabId !== undefined ? (
    <RunToolPortal view="planOperator" tabId={toolTabId}>{children}</RunToolPortal>
  ) : <div className="plan-structured-view__quick-look">{children}</div>;
}

function preferredArtifact(artifacts: readonly PlanArtifact[]) {
  return artifacts.find((artifact) => artifact.phase.nativeId === "physical.executed")
    ?? [...artifacts].reverse().find((artifact) => artifact.executionBinding === "sameExecutionInstance")
    ?? artifacts.at(-1)
    ?? null;
}

function handleTabKey<T>(
  event: ReactKeyboardEvent<HTMLButtonElement>,
  items: readonly T[],
  currentIndex: number,
  onChange: (item: T) => void,
) {
  if (items.length === 0 || currentIndex < 0) return;
  let nextIndex: number | null = null;
  if (event.key === "ArrowLeft") nextIndex = (currentIndex - 1 + items.length) % items.length;
  if (event.key === "ArrowRight") nextIndex = (currentIndex + 1) % items.length;
  if (event.key === "Home") nextIndex = 0;
  if (event.key === "End") nextIndex = items.length - 1;
  if (nextIndex === null || nextIndex === currentIndex) return;
  event.preventDefault();
  const tabList = event.currentTarget.parentElement;
  onChange(items[nextIndex]);
  window.requestAnimationFrame(() => {
    tabList?.querySelectorAll<HTMLButtonElement>("button:not(:disabled)")[nextIndex!]?.focus();
  });
}
