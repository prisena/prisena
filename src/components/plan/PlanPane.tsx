import {
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent as ReactKeyboardEvent,
} from "react";
import { useI18n } from "../../i18n";
import { runDisplayName } from "../../workbench/runDisplayName";
import { TABLE_HEIGHT } from "../table/tableGeometry";
import type { ViewportHeight } from "../table/VirtualTable";
import type {
  PlanArtifact,
  PlanEvidenceDiagnostic,
  QueryRun,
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

/**
 * A Run page's Plan view (ADR-0182): one retained plan phase at a time, the
 * phase its address names, drawn as its Map or its authoritative Raw text —
 * a presentation choice, not an address — with the selected operator's quick
 * look beside the Map.
 */
export function PlanPane({
  query,
  height = TABLE_HEIGHT.plan,
  phase,
  onSelectPhase,
  presentation,
  onPresentationChange,
  onShowInProfile,
}: {
  query: QueryRun | null;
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
  /**
   * Show an operator's captured metrics in the Run's Profile, which reads the
   * operators of one phase; omitted where Profile has none of this Run's.
   */
  onShowInProfile?: { readonly artifactId: string; show(nodeId: string): void } | null;
}) {
  const { t } = useI18n();
  if (!query) {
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
      key={query.runId}
      query={query}
      height={height}
      phase={phase}
      onSelectPhase={onSelectPhase}
      presentation={presentation}
      onPresentationChange={onPresentationChange}
      onShowInProfile={onShowInProfile ?? null}
    />
  );
}

function PopulatedPlanPane({
  query,
  height,
  phase,
  onSelectPhase,
  presentation: controlledPresentation,
  onPresentationChange,
  onShowInProfile,
}: {
  query: QueryRun;
  height: ViewportHeight;
  phase: string | null | undefined;
  onSelectPhase?(phase: string): void;
  presentation?: PlanPresentationState;
  onPresentationChange?(next: PlanPresentationState): void;
  onShowInProfile: { readonly artifactId: string; show(nodeId: string): void } | null;
}) {
  const { t } = useI18n();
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
  const artifacts = useMemo(
    () => [...query.planEvidence.artifacts].sort((left, right) => left.phase.order - right.phase.order),
    [query.planEvidence.artifacts],
  );
  const shownPhase = phase === undefined ? localPhase : phase;
  const artifact = artifacts.find((item) => item.phase.nativeId === shownPhase)
    ?? preferredArtifact(artifacts)
    ?? null;
  const projection = artifact ? operatorProjection(artifact) : null;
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
  const normalizationDiagnostics = query.planEvidence.normalizationDiagnostics ?? [];
  const visibleNormalizationDiagnostics = normalizationDiagnostics
    .slice(0, 8)
    .map((diagnostic) => formatNormalizationDiagnostic(diagnostic, t));
  if (normalizationDiagnostics.length > visibleNormalizationDiagnostics.length) {
    visibleNormalizationDiagnostics.push(t("plan.normalizationMore", {
      count: normalizationDiagnostics.length - visibleNormalizationDiagnostics.length,
    }));
  }

  useEffect(() => {
    if (artifact) {
      selectedPhaseRef.current?.scrollIntoView?.({ block: "nearest", inline: "nearest" });
    }
  }, [artifact?.artifactId]);

  if (!artifact) {
    return (
      <div className="plan-pane plan-pane--unavailable" role="status">
        <div className="plan-pane__unavailable">
          <p>{t("plan.noArtifacts")}</p>
          {visibleNormalizationDiagnostics.length > 0 && (
            <NormalizationNotice messages={visibleNormalizationDiagnostics} />
          )}
        </div>
      </div>
    );
  }

  if (mode === "phasePair") {
    return (
      <PlanComparePane
        runId={query.runId}
        displayName={runDisplayName(query, t)}
        evidence={query.planEvidence}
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
  const producer = t("plan.producedBy", {
    producer: query.planEvidence.producer.namespace,
    version: query.planEvidence.producer.engineVersion,
  });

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
          <span className="plan-pane__origin" title={`${producer} · ${query.runId}`}>
            <PlanEvidenceBadge provenance={query.planEvidence.origin === "browserMock" ? "mock" : "native"}>
              {query.planEvidence.origin === "browserMock"
                ? t("plan.browserMock")
                : t("plan.nativeEvidence")}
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
        * own capture, is the rest state and says nothing. */}
      {(completeness !== "complete" || artifact.executionBinding !== "sameExecutionInstance"
        || query.planEvidence.contract === "legacyText") && (
        <div className="plan-pane__evidence-bar">
          {completeness !== "complete" && (
            <PlanEvidenceBadge completeness={completeness}>{t("plan.truncated")}</PlanEvidenceBadge>
          )}
          {artifact.executionBinding !== "sameExecutionInstance" && (
            <PlanEvidenceBadge>{t("plan.planOnly")}</PlanEvidenceBadge>
          )}
          {query.planEvidence.contract === "legacyText" && (
            <PlanEvidenceBadge provenance="legacy">{t("plan.legacyFallback")}</PlanEvidenceBadge>
          )}
        </div>
      )}

      <PlanCaptureWarnings runWarnings={query.planEvidence.warnings} artifact={artifact}
        projection={projection} onSelectNode={nodeId => { selectNode(nodeId); if (activeView === "raw") selectView("map"); }} />

      {visibleNormalizationDiagnostics.length > 0 && (
        <NormalizationNotice messages={visibleNormalizationDiagnostics} />
      )}

      <div className="plan-pane__surface">
        {activeView === "raw" ? (
          <PlanRawView
            artifact={artifact}
            height={height}
            markedNodeId={presentation.rawFocus.get(artifact.artifactId) ?? null}
          />
        ) : projection ? (
          <div
            className="plan-structured-view has-quick-look"
            role="region"
            aria-label={t("plan.map")}
          >
            <div className="plan-structured-view__primary">
              <PlanMapView
                projection={projection}
                selectedNodeId={selectedNode?.id ?? null}
                onSelectNode={selectNode}
              />
            </div>
            <div className="plan-structured-view__quick-look">
              <PlanNodeInspector
                artifact={artifact}
                node={selectedNode}
                tabIndex={0}
                onShowInProfile={profileLink && selectedNode ? () => profileLink.show(selectedNode.id) : null}
                onShowInRaw={selectedNode ? () => showInRaw(selectedNode.id) : null}
              />
            </div>
          </div>
        ) : null}
      </div>
      </div>
    </section>
  );
}

function NormalizationNotice({ messages }: { messages: string[] }) {
  const { t } = useI18n();
  return (
    <div className="plan-pane__normalization" role="status">
      <strong>{t("plan.normalizationTitle")}</strong>
      <span title={messages.join("\n")}>{messages.join(" · ")}</span>
    </div>
  );
}

function formatNormalizationDiagnostic(
  diagnostic: PlanEvidenceDiagnostic,
  t: ReturnType<typeof useI18n>["t"],
) {
  switch (diagnostic.code) {
    case "invalidStructuredEnvelope":
      return t("plan.normalizationInvalidEnvelope");
    case "invalidPlanLimits":
      return t("plan.normalizationInvalidLimits");
    case "lossyStructuredEnvelope":
      return t("plan.normalizationLossyEnvelope");
    case "droppedArtifact":
      return t("plan.normalizationDroppedArtifact", {
        artifact: diagnostic.artifactIndex + 1,
      });
    case "lossyArtifact":
      return t("plan.normalizationLossyArtifact", {
        artifact: diagnostic.artifactIndex + 1,
      });
    case "droppedProjection":
      return t("plan.normalizationDroppedProjection", {
        artifact: diagnostic.artifactIndex + 1,
        projection: diagnostic.projectionIndex + 1,
      });
    case "lossyProjection":
      return t("plan.normalizationLossyProjection", {
        artifact: diagnostic.artifactIndex + 1,
        projection: diagnostic.projectionIndex + 1,
      });
    case "noReadablePlanEvidence":
      return t("plan.normalizationNoEvidence");
  }
}

function preferredArtifact(artifacts: PlanArtifact[]) {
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
