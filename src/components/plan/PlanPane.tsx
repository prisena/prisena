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
import { runDisplayName } from "../../workbench/runDisplayName";
import { TABLE_HEIGHT } from "../table/tableGeometry";
import {
  CollapsiblePanelHeader,
  usePanelDisclosure,
} from "../primitives/Panel";
import type { ViewportHeight } from "../table/VirtualTable";
import type {
  PlanArtifact,
  PlanEvidenceDiagnostic,
  QueryRun,
} from "../../types";
import { PlanCaptureWarnings } from "./PlanCaptureWarnings";
import { MetricProfileView } from "./MetricProfileView";
import { PlanMapView } from "./PlanMapView";
import { PlanComparePane } from "./PlanComparePane";
import { PlanEvidenceBadge } from "./PlanEvidenceBadge";
import { PlanRawView } from "./PlanRawView";
import { usePlanInspectorPublisher } from "./PlanInspectorProjectionContext";
import {
  PLAN_REPRESENTATIONS,
  operatorProjection,
  rememberPlanRepresentation,
  rememberPlanProjectionNode,
  resolvePlanRepresentation,
  selectedPlanRepresentation,
  selectedPlanProjectionNode,
  type PlanRepresentation,
} from "./planModel";
import { usePresentationChoice } from "../../shared/presentationMemory";
import { WORKBENCH_PRESENTATION } from "../../workbenchState";
import { cx } from "../../shared/classNames";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";

export function PlanPane({
  query,
  height = TABLE_HEIGHT.plan,
  tabId,
}: {
  query: QueryRun | null;
  height?: ViewportHeight;
  tabId?: string;
}) {
  const { t } = useI18n();
  if (!query) {
    return (
      <UnavailablePlanPanel title={t("plan.unavailableTitle")}>
        <div className="plan-pane__unavailable">
          <WorkbenchIcon name="unavailable" />
          <p>{t("plan.unavailableMessage")}</p>
        </div>
      </UnavailablePlanPanel>
    );
  }
  return <PopulatedPlanPane key={query.runId} query={query} height={height} tabId={tabId} />;
}

function PopulatedPlanPane({
  query,
  height,
  tabId,
}: {
  query: QueryRun;
  height: ViewportHeight;
  tabId?: string;
}) {
  const { t } = useI18n();
  const paneId = useId().replaceAll(":", "");
  const selectedPhaseRef = useRef<HTMLButtonElement | null>(null);
  const compareButtonRef = useRef<HTMLButtonElement | null>(null);
  const [mode, setMode] = useState<"inspect" | "phasePair">("inspect");
  const panelDisclosure = usePanelDisclosure();
  const publishInspector = usePlanInspectorPublisher();
  const artifacts = useMemo(
    () => [...query.planEvidence.artifacts].sort((left, right) => left.phase.order - right.phase.order),
    [query.planEvidence.artifacts],
  );
  const initialArtifact = preferredArtifact(artifacts);
  const [artifactId, setArtifactId] = useState(initialArtifact?.artifactId ?? "");
  const artifact = artifacts.find((item) => item.artifactId === artifactId)
    ?? initialArtifact
    ?? null;
  const projection = artifact ? operatorProjection(artifact) : null;
  const [representations, setRepresentations] = useState<ReadonlyMap<
    string,
    PlanRepresentation
  >>(() => new Map());
  // The representation the reader last chose for any Plan, kept across Runs
  // and restarts (ADR-0173). "profile" resolves exactly as no choice does.
  const [preferredView, setPreferredView] = usePresentationChoice(
    WORKBENCH_PRESENTATION,
    "plan.representation",
    PLAN_REPRESENTATIONS,
    "profile",
  );
  const activeView = artifact
    ? selectedPlanRepresentation(artifact, representations, preferredView)
    : "raw";
  const [selectedNodeIds, setSelectedNodeIds] = useState<ReadonlyMap<string, string>>(
    () => new Map(),
  );
  const selectedNode = artifact
    ? selectedPlanProjectionNode(artifact, selectedNodeIds)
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
      selectedPhaseRef.current?.scrollIntoView({ block: "nearest", inline: "nearest" });
    }
  }, [artifact?.artifactId]);

  useEffect(() => {
    if (!publishInspector || !tabId) return;
    publishInspector(tabId, {
      runId: query.runId,
      mode,
      artifactId: artifact?.artifactId ?? null,
      nodeId: selectedNode?.id ?? null,
      representation: activeView,
    });
  }, [
    activeView,
    artifact?.artifactId,
    mode,
    publishInspector,
    query.runId,
    selectedNode?.id,
    tabId,
  ]);

  useEffect(() => () => {
    if (publishInspector && tabId) publishInspector(tabId, null);
  }, [publishInspector, tabId]);

  if (!artifact) {
    return (
      <UnavailablePlanPanel title={t("plan.title")}>
        <div className="plan-pane__unavailable">
          <p>{t("plan.noArtifacts")}</p>
          {visibleNormalizationDiagnostics.length > 0 && (
            <NormalizationNotice messages={visibleNormalizationDiagnostics} />
          )}
        </div>
      </UnavailablePlanPanel>
    );
  }

  if (mode === "phasePair") {
    return (
      <PlanComparePane
        runId={query.runId}
        displayName={runDisplayName(query, t)}
        evidence={query.planEvidence}
        height={height}
        onClose={() => {
          setMode("inspect");
          window.requestAnimationFrame(() => compareButtonRef.current?.focus());
        }}
      />
    );
  }

  const selectArtifact = (nextArtifact: PlanArtifact) => {
    setArtifactId(nextArtifact.artifactId);
  };
  const selectView = (nextView: PlanRepresentation) => {
    setRepresentations((current) => (
      rememberPlanRepresentation(current, artifact, nextView)
    ));
    if (resolvePlanRepresentation(artifact, nextView) === nextView) setPreferredView(nextView);
  };
  const selectNode = (nodeId: string) => {
    setSelectedNodeIds((current) => (
      rememberPlanProjectionNode(current, artifact, nodeId)
    ));
  };
  const completeness = activeView === "raw"
    ? artifact.raw.completeness
    : projection?.completeness ?? artifact.raw.completeness;
  const hasMetrics = Boolean(projection?.nodes.some((node) => node.metrics.length > 0));
  const viewOptions: Array<{
    id: PlanRepresentation;
    label: string;
    enabled: boolean;
  }> = [
    { id: "map", label: t("plan.map"), enabled: Boolean(projection?.nodes.length) },
    { id: "profile", label: t("plan.profile"), enabled: hasMetrics },
    { id: "raw", label: t("plan.raw"), enabled: true },
  ];
  const activePhaseIndex = artifacts.findIndex((item) => item.artifactId === artifact.artifactId);

  return (
    <section
      className={cx(
        "panel",
        "plan-pane",
        height === "fill" && "is-fill",
        !panelDisclosure.expanded && "is-collapsed",
      )}
      style={{
        "--plan-pane-height": height === "fill" ? "100%" : `${height}px`,
      } as CSSProperties}
    >
      <CollapsiblePanelHeader
        className="plan-pane__header"
        title={t("plan.title")}
        subtitle={<span title={query.runId}>{t("plan.producer", {
          producer: query.planEvidence.producer.namespace,
          version: query.planEvidence.producer.engineVersion,
          runName: runDisplayName(query, t),
        })}</span>}
        bodyId={panelDisclosure.bodyId}
        expanded={panelDisclosure.expanded}
        onToggle={panelDisclosure.toggle}
        actionsClassName="plan-pane__origin"
        actions={(
          <>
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
          <PlanEvidenceBadge provenance={query.planEvidence.origin === "browserMock" ? "mock" : "native"}>
            {query.planEvidence.origin === "browserMock"
              ? t("plan.browserMock")
              : t("plan.nativeEvidence")}
          </PlanEvidenceBadge>
          </>
        )}
      />

      <div
        id={panelDisclosure.bodyId}
        className="panel__collapsible-body plan-pane__body"
        hidden={!panelDisclosure.expanded}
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
        </div>
      </div>

      <div
        id={`${paneId}-artifact`}
        className="plan-pane__artifact"
        role="tabpanel"
        aria-labelledby={`${paneId}-phase-${Math.max(0, activePhaseIndex)}`}
        tabIndex={0}
      >
      <div className="plan-pane__evidence-bar">
        <PlanEvidenceBadge provenance="authoritative">{t("plan.rawAuthoritative")}</PlanEvidenceBadge>
        {activeView !== "raw" && (
          <PlanEvidenceBadge provenance="derived">{t("plan.derivedProjection")}</PlanEvidenceBadge>
        )}
        <PlanEvidenceBadge completeness={completeness}>
          {completeness === "complete" ? t("plan.complete") : t("plan.truncated")}
        </PlanEvidenceBadge>
        <PlanEvidenceBadge>
          {artifact.executionBinding === "sameExecutionInstance"
            ? t("plan.sameExecutionInstance")
            : t("plan.planOnly")}
        </PlanEvidenceBadge>
        {query.planEvidence.contract === "legacyText" && (
          <PlanEvidenceBadge provenance="legacy">{t("plan.legacyFallback")}</PlanEvidenceBadge>
        )}
        <span className="plan-pane__view-description">
          {activeView === "raw" ? t("plan.rawDescription") : t("plan.projectionDescription")}
        </span>
      </div>

      <PlanCaptureWarnings runWarnings={query.planEvidence.warnings} artifact={artifact}
        projection={projection} onSelectNode={nodeId => { selectNode(nodeId); if (activeView === "raw") selectView("map"); }} />

      {visibleNormalizationDiagnostics.length > 0 && (
        <NormalizationNotice messages={visibleNormalizationDiagnostics} />
      )}

      <div className="plan-pane__surface">
        {activeView === "raw" ? (
          <PlanRawView artifact={artifact} height={height} />
        ) : projection ? (
          <div
            className="plan-structured-view"
            role="region"
            aria-label={activeView === "map" ? t("plan.map") : t("plan.profile")}
          >
            <div className="plan-structured-view__primary">
              {activeView === "map" ? (
                <PlanMapView
                  projection={projection}
                  selectedNodeId={selectedNode?.id ?? null}
                  onSelectNode={selectNode}
                />
              ) : (
                <MetricProfileView
                  key={artifact.artifactId}
                  projection={projection}
                  selectedNodeId={selectedNode?.id ?? null}
                  onSelectNode={selectNode}
                  durationMs={query.durationMs}
                  totalRows={query.totalRows}
                  totalBatches={query.totalBatches}
                />
              )}
            </div>
          </div>
        ) : null}
      </div>
      </div>
      </div>
    </section>
  );
}

function UnavailablePlanPanel({
  title,
  children,
}: {
  title: string;
  children: ReactNode;
}) {
  const disclosure = usePanelDisclosure();
  return (
    <section className={cx("panel", "plan-pane", !disclosure.expanded && "is-collapsed")}>
      <CollapsiblePanelHeader
        title={title}
        bodyId={disclosure.bodyId}
        expanded={disclosure.expanded}
        onToggle={disclosure.toggle}
      />
      <div
        id={disclosure.bodyId}
        className="panel__collapsible-body plan-pane__body plan-pane__body--unavailable"
        hidden={!disclosure.expanded}
      >
        {children}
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
