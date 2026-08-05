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
import { TABLE_HEIGHT } from "../tableGeometry";
import {
  CollapsiblePanelHeader,
  usePanelDisclosure,
} from "../Panel";
import type { ViewportHeight } from "../VirtualTable";
import type {
  PlanArtifact,
  PlanEvidenceDiagnostic,
  QueryResult,
} from "../../types";
import { MetricProfileView } from "./MetricProfileView";
import { PlanMapView } from "./PlanMapView";
import { PlanComparePane } from "./PlanComparePane";
import { PlanNodeInspector } from "./PlanNodeInspector";
import { PlanRawView } from "./PlanRawView";
import {
  operatorProjection,
  rememberPlanRepresentation,
  rememberPlanProjectionNode,
  selectedPlanRepresentation,
  selectedPlanProjectionNode,
  type PlanRepresentation,
} from "./planModel";

export function PlanPane({
  query,
  height = TABLE_HEIGHT.plan,
}: {
  query: QueryResult | null;
  height?: ViewportHeight;
}) {
  const { t } = useI18n();
  if (!query) {
    return (
      <UnavailablePlanPanel title={t("plan.unavailableTitle")}>
        <div className="plan-pane__unavailable">
          <span aria-hidden="true">∅</span>
          <p>{t("plan.unavailableMessage")}</p>
        </div>
      </UnavailablePlanPanel>
    );
  }
  return <PopulatedPlanPane key={query.runId} query={query} height={height} />;
}

function PopulatedPlanPane({
  query,
  height,
}: {
  query: QueryResult;
  height: ViewportHeight;
}) {
  const { t } = useI18n();
  const paneId = useId().replaceAll(":", "");
  const selectedPhaseRef = useRef<HTMLButtonElement | null>(null);
  const compareButtonRef = useRef<HTMLButtonElement | null>(null);
  const [mode, setMode] = useState<"inspect" | "phasePair">("inspect");
  const [inspectorExpanded, setInspectorExpanded] = useState(true);
  const panelDisclosure = usePanelDisclosure();
  const inspectorId = `${paneId}-node-inspector`;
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
  const activeView = artifact
    ? selectedPlanRepresentation(artifact, representations)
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
  };
  const selectNode = (nodeId: string) => {
    setSelectedNodeIds((current) => (
      rememberPlanProjectionNode(current, artifact, nodeId)
    ));
  };
  const warnings = [
    ...query.planEvidence.warnings,
    ...artifact.warnings,
    ...(projection?.warnings ?? []),
  ];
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
      className={`panel plan-pane${height === "fill" ? " is-fill" : ""}${panelDisclosure.expanded ? "" : " is-collapsed"}`}
      style={{
        "--plan-pane-height": height === "fill" ? "100%" : `${height}px`,
      } as CSSProperties}
    >
      <CollapsiblePanelHeader
        className="plan-pane__header"
        title={t("plan.title")}
        subtitle={t("plan.producer", {
          producer: query.planEvidence.producer.namespace,
          version: query.planEvidence.producer.engineVersion,
          runId: query.runId,
        })}
        bodyId={panelDisclosure.bodyId}
        expanded={panelDisclosure.expanded}
        onToggle={panelDisclosure.toggle}
        actionsClassName="plan-pane__origin"
        actions={(
          <>
          <button
            ref={compareButtonRef}
            type="button"
            className="plan-pane__phase-pair-button"
            disabled={artifacts.length < 2}
            title={artifacts.length < 2 ? t("plan.compareUnavailable") : undefined}
            onClick={() => setMode("phasePair")}
          >
            {t("plan.comparePhases")}
          </button>
          <span className={`plan-evidence-badge ${query.planEvidence.origin === "browserMock" ? "plan-evidence-badge--mock" : "plan-evidence-badge--native"}`}>
            <i />
            {query.planEvidence.origin === "browserMock"
              ? t("plan.browserMock")
              : t("plan.nativeEvidence")}
          </span>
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
          className="plan-phase-tabs"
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
            className="plan-view-tabs"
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
          {activeView !== "raw" && projection && (
            <button
              type="button"
              className={`plan-pane__inspector-toggle${inspectorExpanded ? " is-expanded" : ""}`}
              data-plan-inspector-toggle="true"
              aria-expanded={inspectorExpanded}
              aria-controls={inspectorId}
              aria-label={t(inspectorExpanded
                ? "plan.hideSelectedInspector"
                : "plan.showSelectedInspector")}
              title={t(inspectorExpanded
                ? "plan.hideSelectedInspector"
                : "plan.showSelectedInspector")}
              onClick={() => setInspectorExpanded((current) => !current)}
            >
              <InspectorPanelGlyph />
              <span>{t("plan.inspector")}</span>
            </button>
          )}
        </div>
      </div>

      <div
        id={`${paneId}-artifact`}
        className="plan-pane__artifact"
        role="tabpanel"
        aria-labelledby={`${paneId}-phase-${Math.max(0, activePhaseIndex)}`}
      >
      <div className="plan-pane__evidence-bar">
        <span className="plan-evidence-badge plan-evidence-badge--authoritative">
          <i />{t("plan.rawAuthoritative")}
        </span>
        {activeView !== "raw" && (
          <span className="plan-evidence-badge plan-evidence-badge--derived">
            <i />{t("plan.derivedProjection")}
          </span>
        )}
        <span className={`plan-evidence-badge ${completeness === "complete" ? "plan-evidence-badge--complete" : "plan-evidence-badge--truncated"}`}>
          <i />{completeness === "complete" ? t("plan.complete") : t("plan.truncated")}
        </span>
        <span className="plan-evidence-badge">
          <i />
          {artifact.executionBinding === "sameExecutionInstance"
            ? t("plan.sameExecutionInstance")
            : t("plan.planOnly")}
        </span>
        {query.planEvidence.contract === "legacyText" && (
          <span className="plan-evidence-badge plan-evidence-badge--legacy">
            <i />{t("plan.legacyFallback")}
          </span>
        )}
        <span className="plan-pane__view-description">
          {activeView === "raw" ? t("plan.rawDescription") : t("plan.projectionDescription")}
        </span>
      </div>

      {warnings.length > 0 && (
        <div className="plan-pane__warnings" role="status">
          <strong>{t("plan.captureWarnings", { count: warnings.length })}</strong>
          <span title={warnings.join("\n")}>{warnings.join(" · ")}</span>
        </div>
      )}

      {visibleNormalizationDiagnostics.length > 0 && (
        <NormalizationNotice messages={visibleNormalizationDiagnostics} />
      )}

      <div className="plan-pane__surface">
        {activeView === "raw" ? (
          <PlanRawView artifact={artifact} height={height} />
        ) : projection ? (
          <div
            className={`plan-structured-view${inspectorExpanded ? "" : " is-inspector-collapsed"}`}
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
            <div
              id={inspectorId}
              className="plan-structured-view__inspector"
              data-plan-inspector-panel="true"
              hidden={!inspectorExpanded}
            >
              <PlanNodeInspector artifact={artifact} node={selectedNode} tabIndex={0} />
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
    <section className={`panel plan-pane${disclosure.expanded ? "" : " is-collapsed"}`}>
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

function InspectorPanelGlyph() {
  return (
    <svg viewBox="0 0 20 20" aria-hidden="true">
      <rect x="2.5" y="3" width="15" height="14" rx="2" />
      <path d="M12.5 3v14" />
      <path d="M14.5 6.5h1" />
      <path d="M14.5 9.5h1" />
      <path d="M14.5 12.5h1" />
    </svg>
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
