import {
  useId,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent as ReactKeyboardEvent,
} from "react";
import { useI18n } from "../../i18n";
import { clamp } from "../../shared/math";
import {
  CollapsiblePanelHeader,
  usePanelDisclosure,
} from "../primitives/Panel";
import type { ViewportHeight } from "../table/VirtualTable";
import type {
  PlanArtifact,
  PlanProjection,
  PlanProjectionNode,
  RunEvidence,
} from "../../types";
import { artifactMetrics, nodeObservations, type RunMetricsIndex } from "../../workbench/runMetrics";
import { PlanMapView } from "./PlanMapView";
import { PlanEvidenceBadge } from "./PlanEvidenceBadge";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";
import { PlanNodeInspector } from "./PlanNodeInspector";
import { PlanRawView } from "./PlanRawView";
import { operatorProjection } from "./planModel";
import { cx } from "../../shared/classNames";
import { useObservedSize } from "../../shared/useObservedSize";
import { beginSashDrag } from "../workbench/sashDrag";

type PhasePairStage = "overview" | "sideBySide";
type PhasePairView = "map" | "raw";
type PhasePairSide = "A" | "B";

/** Profile reads one artifact's operators; its quick look offers the way there. */
export interface PhasePairProfileLink {
  readonly artifactId: string;
  show(nodeId: string): void;
}

/** What each side's quick look leads to: Profile for its phase, and its line in Raw; and the metrics it reads. */
interface PhasePairWays {
  readonly rawFocus: Readonly<Record<PhasePairSide, string | null>>;
  readonly profileLink: PhasePairProfileLink | null;
  showInRaw(side: PhasePairSide, nodeId: string): void;
  /** The Run's metrics one phase reads: only the Executed phase's. */
  metricsOf(artifact: PlanArtifact): RunMetricsIndex | null;
}

/**
 * Each Artifact keeps at least this much of the canvas beside the 10px
 * splitter; anywhere between, the splitter follows the pointer (ADR-0174).
 */
const PHASE_PAIR_PANEL_MINIMUM = 240;
const PHASE_PAIR_SPLITTER_HALF = 5;

/** The splitter's range in a canvas `width` pixels wide, or `null` when both Artifacts cannot keep their minimum. */
function phasePairSplitBounds(width: number): { minimum: number; maximum: number } | null {
  const edge = PHASE_PAIR_PANEL_MINIMUM + PHASE_PAIR_SPLITTER_HALF;
  if (!(width >= 2 * edge)) return null;
  return { minimum: (edge / width) * 100, maximum: 100 - (edge / width) * 100 };
}

type PhasePairEvidenceState =
  | {
      view: "map";
      provenance: "derived";
      completeness: PlanProjection["completeness"];
      projection: PlanProjection;
    }
  | {
      view: "raw";
      provenance: "authoritative";
      completeness: PlanArtifact["raw"]["completeness"];
      projection: null;
    };

/**
 * Same-Run Plan Phase Pair presentation. The interface deliberately accepts
 * one Run identity plus its immutable Run Evidence and exposes no alignment,
 * persistence, or backend seam; all pair state is ephemeral presentation state.
 */
export function PlanComparePane({
  runId,
  displayName,
  evidence,
  height,
  onClose,
  onShowInProfile = null,
}: {
  runId: string;
  displayName?: string;
  evidence: RunEvidence;
  height: ViewportHeight;
  onClose(): void;
  /** The Run's Profile reads this artifact's operators: show one there. */
  onShowInProfile?: PhasePairProfileLink | null;
}) {
  const { t } = useI18n();
  // The operator each side's quick look asked to see in Raw (ADR-0182).
  const [rawFocus, setRawFocus] = useState<Record<PhasePairSide, string | null>>({ A: null, B: null });
  const plan = evidence.plan;
  const artifacts = useMemo(
    () => [...plan.artifacts].sort((left, right) => left.phase.order - right.phase.order),
    [plan.artifacts],
  );
  const initialPair = useMemo(() => chooseInitialPair(artifacts), [artifacts]);
  const [stage, setStage] = useState<PhasePairStage>("overview");
  const [leftArtifactId, setLeftArtifactId] = useState(initialPair[0]?.artifactId ?? "");
  const [rightArtifactId, setRightArtifactId] = useState(initialPair[1]?.artifactId ?? "");
  const [view, setView] = useState<PhasePairView>(() => pairDefaultView(initialPair));
  const [splitPercent, setSplitPercent] = useState(50);
  const [selectedNodeIds, setSelectedNodeIds] = useState<Record<PhasePairSide, string | null>>({
    A: projectionRoot(initialPair[0] ? operatorProjection(initialPair[0]) : null),
    B: projectionRoot(initialPair[1] ? operatorProjection(initialPair[1]) : null),
  });
  const [selectionAnnouncement, setSelectionAnnouncement] = useState("");
  const panelDisclosure = usePanelDisclosure();

  const leftArtifact = artifacts.find((artifact) => artifact.artifactId === leftArtifactId)
    ?? initialPair[0]
    ?? null;
  const rightArtifact = artifacts.find((artifact) => artifact.artifactId === rightArtifactId)
    ?? initialPair[1]
    ?? null;

  if (!leftArtifact || !rightArtifact || leftArtifact.artifactId === rightArtifact.artifactId) {
    return (
      <section className={cx(
                 "panel",
                 "plan-phase-pair",
                 "plan-phase-pair--unavailable",
                 !panelDisclosure.expanded && "is-collapsed",
               )}>
        <CollapsiblePanelHeader
          title={t("plan.phasePairTitle")}
          actions={<button type="button" className="plan-phase-pair__close control-button" onClick={onClose}>{t("plan.phasePairClose")}</button>}
          bodyId={panelDisclosure.bodyId}
          expanded={panelDisclosure.expanded}
          onToggle={panelDisclosure.toggle}
        />
        <div
          id={panelDisclosure.bodyId}
          className="panel__collapsible-body plan-phase-pair__body plan-phase-pair__body--unavailable"
          hidden={!panelDisclosure.expanded}
        >
          <p>{t("plan.phasePairUnavailable")}</p>
        </div>
      </section>
    );
  }

  const activeView = pairAvailableView(view, leftArtifact, rightArtifact);
  const chooseArtifact = (side: PhasePairSide, artifactId: string) => {
    const nextArtifact = artifacts.find((artifact) => artifact.artifactId === artifactId);
    if (!nextArtifact) return;
    const nextProjection = operatorProjection(nextArtifact);
    const nextNodeId = projectionRoot(nextProjection);
    const nextNode = projectionNode(nextProjection, nextNodeId);
    if (side === "A") {
      if (artifactId === rightArtifact.artifactId) return;
      setLeftArtifactId(artifactId);
      setSelectedNodeIds((current) => ({
        ...current,
        A: nextNodeId,
      }));
      setView((current) => pairAvailableView(current, nextArtifact, rightArtifact));
    } else {
      if (artifactId === leftArtifact.artifactId) return;
      setRightArtifactId(artifactId);
      setSelectedNodeIds((current) => ({
        ...current,
        B: nextNodeId,
      }));
      setView((current) => pairAvailableView(current, leftArtifact, nextArtifact));
    }
    setSelectionAnnouncement(formatSelectionAnnouncement(side, nextArtifact, nextNode, metricsOf(nextArtifact), t));
  };
  const warnings = plan.warnings;
  const metricsOf = (artifact: PlanArtifact) => artifactMetrics(evidence, artifact);

  return (
    <section
      className={cx(
        "panel",
        "plan-phase-pair",
        `plan-phase-pair--${stage}`,
        height === "fill" && "is-fill",
        !panelDisclosure.expanded && "is-collapsed",
      )}
      style={{
        "--plan-phase-pair-height": height === "fill" ? "100%" : `${height}px`,
      } as CSSProperties}
    >
      <CollapsiblePanelHeader
        className="plan-phase-pair__header"
        title={t("plan.phasePairTitle")}
        subtitle={<span title={runId}>{t("plan.phasePairProducer", {
          producer: plan.producer?.namespace ?? t("plan.producerUnknown"),
          version: plan.producer?.engineVersion ?? "",
          runName: displayName ?? runId,
        })}</span>}
        actionsClassName="plan-phase-pair__header-actions"
        actions={(
          <>
          <PlanEvidenceBadge provenance={plan.origin === "browserMock" ? "mock" : "native"}>
            {plan.origin === "browserMock" ? t("plan.browserMock") : t("plan.nativeEvidence")}
          </PlanEvidenceBadge>
          <button type="button" className="plan-phase-pair__close control-button" onClick={onClose}>{t("plan.phasePairClose")}</button>
          </>
        )}
        bodyId={panelDisclosure.bodyId}
        expanded={panelDisclosure.expanded}
        onToggle={panelDisclosure.toggle}
      />

      <div
        id={panelDisclosure.bodyId}
        className="panel__collapsible-body plan-phase-pair__body"
        hidden={!panelDisclosure.expanded}
      >

      <div className="plan-phase-pair__policy" role="note">
        <strong>{t("plan.phasePairPolicyTitle")}</strong>
        <span>{t("plan.phasePairPolicyDetail")}</span>
        <code>A {leftArtifact.phase.nativeId} · B {rightArtifact.phase.nativeId}</code>
      </div>

      {warnings.length > 0 && (
        <div className="plan-pane__warnings" role="status">
          <strong>{t("plan.captureWarnings", { count: warnings.length })}</strong>
          <span title={warnings.join("\n")}>{warnings.join(" · ")}</span>
        </div>
      )}

      {stage === "overview" ? (
        <PhasePairOverview
          artifacts={artifacts}
          metricsOf={metricsOf}
          leftArtifact={leftArtifact}
          rightArtifact={rightArtifact}
          onChooseArtifact={chooseArtifact}
          onOpen={() => setStage("sideBySide")}
        />
      ) : (
        <PhasePairCanvas
          artifacts={artifacts}
          leftArtifact={leftArtifact}
          rightArtifact={rightArtifact}
          view={activeView}
          height={height}
          splitPercent={splitPercent}
          selectedNodeIds={selectedNodeIds}
          selectionAnnouncement={selectionAnnouncement}
          ways={{
            rawFocus,
            profileLink: onShowInProfile,
            showInRaw: (side, nodeId) => {
              setRawFocus((current) => ({ ...current, [side]: nodeId }));
              setView("raw");
            },
            metricsOf,
          }}
          onChooseArtifact={(side, artifactId) => {
            setRawFocus((current) => ({ ...current, [side]: null }));
            chooseArtifact(side, artifactId);
          }}
          onChangeView={setView}
          onChangeSplit={setSplitPercent}
          onSelectNode={(side, nodeId) => {
            setRawFocus((current) => current[side] === null ? current : { ...current, [side]: null });
            setSelectedNodeIds((current) => ({ ...current, [side]: nodeId }));
            const selectedArtifact = side === "A" ? leftArtifact : rightArtifact;
            setSelectionAnnouncement(formatSelectionAnnouncement(
              side,
              selectedArtifact,
              projectionNode(operatorProjection(selectedArtifact), nodeId),
              metricsOf(selectedArtifact),
              t,
            ));
          }}
          onShowOverview={() => setStage("overview")}
          onSwap={() => {
            setLeftArtifactId(rightArtifact.artifactId);
            setRightArtifactId(leftArtifact.artifactId);
            setSelectedNodeIds((current) => ({ A: current.B, B: current.A }));
            setSelectionAnnouncement(t("plan.phasePairSwapAnnouncement", {
              phaseA: rightArtifact.phase.nativeName,
              phaseB: leftArtifact.phase.nativeName,
            }));
          }}
        />
      )}
      </div>
    </section>
  );
}

function PhasePairOverview({
  artifacts,
  metricsOf,
  leftArtifact,
  rightArtifact,
  onChooseArtifact,
  onOpen,
}: {
  artifacts: PlanArtifact[];
  metricsOf(artifact: PlanArtifact): RunMetricsIndex | null;
  leftArtifact: PlanArtifact;
  rightArtifact: PlanArtifact;
  onChooseArtifact(side: PhasePairSide, artifactId: string): void;
  onOpen(): void;
}) {
  const { formats, t } = useI18n();
  return (
    <div className="plan-phase-overview">
      <div className="plan-phase-overview__intro">
        <div><strong>{t("plan.phasePairOverviewTitle")}</strong><span>{t("plan.phasePairOverviewDetail")}</span></div>
        <div className="plan-phase-overview__pair" aria-label={t("plan.phasePairSelectedAria")}>
          <PairChip side="A" artifact={leftArtifact} />
          <WorkbenchIcon name="compare" />
          <PairChip side="B" artifact={rightArtifact} />
        </div>
      </div>
      <div className="plan-phase-overview__table-scroll">
        <table className="plan-phase-overview__table">
          <caption>{t("plan.phasePairOverviewAria")}</caption>
          <thead>
            <tr>
              <th scope="col">{t("plan.phasePairPhase")}</th>
              <th scope="col">{t("plan.phasePairRawCapture")}</th>
              <th scope="col">{t("plan.phasePairProjection")}</th>
              <th scope="col">{t("plan.phasePairMetrics")}</th>
              <th scope="col">{t("plan.phasePairBinding")}</th>
              <th scope="col">{t("plan.phasePairAssign")}</th>
            </tr>
          </thead>
          <tbody>
            {artifacts.map((artifact) => {
              const summary = summarizeArtifact(artifact, metricsOf(artifact));
              const isLeft = artifact.artifactId === leftArtifact.artifactId;
              const isRight = artifact.artifactId === rightArtifact.artifactId;
              return (
                <tr className={isLeft || isRight ? "is-selected" : ""} key={artifact.artifactId}>
                  <th scope="row" className="plan-phase-overview__phase">
                    {(isLeft || isRight) && <i>{isLeft ? "A" : "B"}</i>}
                    <span><strong>{artifact.phase.nativeName}</strong><code>{artifact.phase.nativeId}</code></span>
                  </th>
                  <td>
                    <strong>{formats.bytes(artifact.raw.capturedBytes)}</strong>
                    <small>{formatPhasePairEvidenceState(
                      phasePairEvidenceState(artifact, "raw"),
                      t,
                    )}</small>
                  </td>
                  <td>{summary ? (
                    <>
                      <strong>{t("plan.phasePairProjectionSummary", {
                        nodes: formats.number(summary.nodes),
                        edges: formats.number(summary.edges),
                      })}</strong>
                      <small>{formatPhasePairEvidenceState({
                        view: "map",
                        completeness: summary.completeness,
                      }, t)}</small>
                    </>
                  ) : t("plan.phasePairNotReported")}</td>
                  <td>{summary && summary.metrics > 0
                    ? t("plan.phasePairMetricSummary", { count: formats.number(summary.metrics) })
                    : t("plan.phasePairNotReported")}</td>
                  <td>{formatBinding(artifact, t)}</td>
                  <td className="plan-phase-overview__assign">
                    <button
                      type="button"
                      aria-label={t("plan.phasePairAssignTo", { side: "A", phase: artifact.phase.nativeName })}
                      aria-pressed={isLeft}
                      autoFocus={isLeft}
                      disabled={isRight}
                      onClick={() => onChooseArtifact("A", artifact.artifactId)}
                    >A</button>
                    <button
                      type="button"
                      aria-label={t("plan.phasePairAssignTo", { side: "B", phase: artifact.phase.nativeName })}
                      aria-pressed={isRight}
                      disabled={isLeft}
                      onClick={() => onChooseArtifact("B", artifact.artifactId)}
                    >B</button>
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>
      <div className="plan-phase-overview__footer">
        <div>
          <PlanEvidenceBadge provenance="authoritative">{t("plan.rawAuthoritative")}</PlanEvidenceBadge>
          <PlanEvidenceBadge provenance="derived">{t("plan.derivedProjection")}</PlanEvidenceBadge>
        </div>
        <button type="button" className="primary-button" onClick={onOpen}>{t("plan.phasePairOpen")}</button>
      </div>
    </div>
  );
}

function PhasePairCanvas({
  artifacts,
  leftArtifact,
  rightArtifact,
  view,
  height,
  splitPercent,
  selectedNodeIds,
  selectionAnnouncement,
  ways,
  onChooseArtifact,
  onChangeView,
  onChangeSplit,
  onSelectNode,
  onShowOverview,
  onSwap,
}: {
  artifacts: PlanArtifact[];
  leftArtifact: PlanArtifact;
  rightArtifact: PlanArtifact;
  view: PhasePairView;
  height: ViewportHeight;
  splitPercent: number;
  selectedNodeIds: Record<PhasePairSide, string | null>;
  selectionAnnouncement: string;
  ways: PhasePairWays;
  onChooseArtifact(side: PhasePairSide, artifactId: string): void;
  onChangeView(view: PhasePairView): void;
  onChangeSplit(value: number): void;
  onSelectNode(side: PhasePairSide, nodeId: string | null): void;
  onShowOverview(): void;
  onSwap(): void;
}) {
  const { t } = useI18n();
  const splitRef = useRef<HTMLDivElement | null>(null);
  const mapAvailable = Boolean(
    operatorProjection(leftArtifact)?.nodes.length
    && operatorProjection(rightArtifact)?.nodes.length,
  );
  const { width: observedWidth } = useObservedSize(splitRef);
  const canvasWidth = () => splitRef.current?.getBoundingClientRect().width ?? observedWidth;
  /** Move the splitter within this canvas, never past an Artifact's minimum. */
  const changeSplit = (next: number, width = canvasWidth()) => {
    const bounds = phasePairSplitBounds(width);
    if (bounds) onChangeSplit(clamp(next, bounds.minimum, bounds.maximum));
  };
  const ariaBounds = phasePairSplitBounds(observedWidth);

  const onSeparatorKeyDown = (event: ReactKeyboardEvent<HTMLDivElement>) => {
    if (!["ArrowLeft", "ArrowRight", "Home", "End"].includes(event.key)) return;
    event.preventDefault();
    if (event.key === "Home" || event.key === "End") {
      changeSplit(event.key === "Home" ? 0 : 100);
      return;
    }
    changeSplit(splitPercent + (event.key === "ArrowLeft" ? -3 : 3));
  };

  return (
    <div className="plan-phase-pair__side-by-side">
      <div className="plan-phase-pair__toolbar">
        <button type="button" className="control-button" onClick={onShowOverview}><WorkbenchIcon name="arrowLeft" />{t("plan.phasePairOverview")}</button>
        <button type="button" className="control-button" onClick={onSwap}>{t("plan.phasePairSwap")}</button>
        <div className="plan-phase-pair__view-control segmented-control" role="toolbar" aria-label={t("plan.phasePairViewAria")}>
          <button
            type="button"
            className={view === "map" ? "is-active" : ""}
            aria-pressed={view === "map"}
            disabled={!mapAvailable}
            title={!mapAvailable ? t("plan.viewUnavailable") : undefined}
            onClick={() => onChangeView("map")}
          >{t("plan.map")}</button>
          <button type="button" className={view === "raw" ? "is-active" : ""} aria-pressed={view === "raw"} onClick={() => onChangeView("raw")}>{t("plan.raw")}</button>
        </div>
        <span>{t("plan.phasePairIndependentState")}</span>
      </div>
      <div className="visually-hidden" role="status" aria-live="polite" aria-atomic="true">
        {selectionAnnouncement}
      </div>
      <div
        ref={splitRef}
        className="plan-phase-pair__canvas"
        style={{ "--plan-phase-pair-left": `${splitPercent}%` } as CSSProperties}
      >
        <PhasePairArtifactPanel
          side="A"
          artifacts={artifacts}
          artifact={leftArtifact}
          otherArtifactId={rightArtifact.artifactId}
          view={view}
          height={height}
          selectedNodeId={selectedNodeIds.A}
          ways={ways}
          onSelectNode={(nodeId) => onSelectNode("A", nodeId)}
          onChooseArtifact={(artifactId) => onChooseArtifact("A", artifactId)}
        />
        <div
          className="plan-phase-pair__splitter"
          role="separator"
          aria-label={t("plan.phasePairResize")}
          aria-orientation="vertical"
          aria-valuemin={Math.round(ariaBounds?.minimum ?? splitPercent)}
          aria-valuemax={Math.round(ariaBounds?.maximum ?? splitPercent)}
          aria-valuenow={Math.round(splitPercent)}
          tabIndex={0}
          onKeyDown={onSeparatorKeyDown}
          onDoubleClick={() => changeSplit(50)}
          onPointerDown={(event) => {
            if (event.button !== 0) return;
            event.preventDefault();
            const width = canvasWidth();
            if (width <= 0) return;
            const from = splitPercent;
            beginSashDrag({
              pointerId: event.pointerId,
              start: event.clientX,
              axis: "x",
              sash: event.currentTarget,
              onMove: (delta) => changeSplit(from + (delta / width) * 100, width),
            });
          }}
        ><i /></div>
        <PhasePairArtifactPanel
          side="B"
          artifacts={artifacts}
          artifact={rightArtifact}
          otherArtifactId={leftArtifact.artifactId}
          view={view}
          height={height}
          selectedNodeId={selectedNodeIds.B}
          ways={ways}
          onSelectNode={(nodeId) => onSelectNode("B", nodeId)}
          onChooseArtifact={(artifactId) => onChooseArtifact("B", artifactId)}
        />
      </div>
      <div className="plan-phase-pair__footer">
        <span>{t("plan.phasePairArtifactLocal")}</span>
        <strong>{t("plan.phasePairNoAlignment")}</strong>
        <span>{t("plan.phasePairRawIndependent")}</span>
      </div>
    </div>
  );
}

function PhasePairArtifactPanel({
  side,
  artifacts,
  artifact,
  otherArtifactId,
  view,
  height,
  selectedNodeId,
  ways,
  onSelectNode,
  onChooseArtifact,
}: {
  side: PhasePairSide;
  artifacts: PlanArtifact[];
  artifact: PlanArtifact;
  otherArtifactId: string;
  view: PhasePairView;
  height: ViewportHeight;
  selectedNodeId: string | null;
  ways: PhasePairWays;
  onSelectNode(nodeId: string | null): void;
  onChooseArtifact(artifactId: string): void;
}) {
  const { t } = useI18n();
  const projection = operatorProjection(artifact);
  const evidenceState = phasePairEvidenceState(artifact, view);
  const warningCount = artifact.warnings.length + (projection?.warnings.length ?? 0);
  const evidenceStateLabel = formatPhasePairEvidenceState(evidenceState, t);
  const surfaceStateLabel = formatPhasePairSurfaceState(evidenceState, t);
  return (
    <article
      className="plan-phase-pair__artifact-panel"
      aria-label={t("plan.phasePairArtifactPanelAria", {
        side,
        phase: artifact.phase.nativeName,
      })}
    >
      <label className="plan-phase-pair__artifact-picker">
        <span className={`plan-phase-pair__side-mark plan-phase-pair__side-mark--${side.toLowerCase()}`}>{side}</span>
        <span>
          <strong>{artifact.phase.nativeName}</strong>
          <small>{artifact.phase.nativeId}</small>
          <code title={artifact.artifactId}>{artifact.artifactId}</code>
        </span>
        <select aria-label={t("plan.phasePairArtifactPicker", { side })} value={artifact.artifactId} onChange={(event) => onChooseArtifact(event.target.value)}>
          {artifacts.map((item) => (
            <option key={item.artifactId} value={item.artifactId} disabled={item.artifactId === otherArtifactId}>{item.phase.nativeName}</option>
          ))}
        </select>
        <PlanEvidenceBadge provenance={evidenceState.provenance} completeness={evidenceState.completeness}>
          {evidenceStateLabel}
        </PlanEvidenceBadge>
        <span className="plan-phase-pair__binding">{formatBinding(artifact, t)}</span>
        {warningCount > 0 && <span className="plan-phase-pair__warning-count" title={[...artifact.warnings, ...(projection?.warnings ?? [])].join("\n")}>{t("plan.phasePairWarnings", { count: warningCount })}</span>}
      </label>
      <PhasePairSurface
        side={side}
        artifact={artifact}
        evidenceState={evidenceState}
        surfaceStateLabel={surfaceStateLabel}
        height={height}
        selectedNodeId={selectedNodeId}
        ways={ways}
        onSelectNode={onSelectNode}
      />
    </article>
  );
}

function PhasePairSurface({
  side,
  artifact,
  evidenceState,
  surfaceStateLabel,
  height,
  selectedNodeId,
  ways,
  onSelectNode,
}: {
  side: PhasePairSide;
  artifact: PlanArtifact;
  evidenceState: PhasePairEvidenceState;
  surfaceStateLabel: string;
  height: ViewportHeight;
  selectedNodeId: string | null;
  ways: PhasePairWays;
  onSelectNode(nodeId: string | null): void;
}) {
  const { t } = useI18n();
  if (evidenceState.view === "raw") {
    return (
      <div role="region" aria-label={t("plan.phasePairSurfaceAria", {
        side,
        phase: artifact.phase.nativeName,
        evidence: surfaceStateLabel,
      })}>
        <PlanRawView
          artifact={artifact}
          height={height === "fill" ? "fill" : Math.max(180, height - 78)}
          markedNodeId={ways.rawFocus[side]}
        />
      </div>
    );
  }

  const projection = evidenceState.projection;
  const selectedNode = projection.nodes.find((node) => node.id === selectedNodeId)
    ?? projection.nodes[0]
    ?? null;

  return (
    <div
      className="plan-phase-pair__surface"
      role="region"
      aria-label={t("plan.phasePairSurfaceAria", {
        side,
        phase: artifact.phase.nativeName,
        evidence: surfaceStateLabel,
      })}
    >
      <PlanMapView projection={projection} metrics={ways.metricsOf(artifact)}
        selectedNodeId={selectedNode?.id ?? null} onSelectNode={onSelectNode} />
      <PhasePairNodeEvidence
        side={side}
        artifact={artifact}
        projection={projection}
        node={selectedNode}
        metrics={ways.metricsOf(artifact)}
        onShowInProfile={ways.profileLink?.artifactId === artifact.artifactId && selectedNode
          ? () => ways.profileLink?.show(selectedNode.id) : null}
        onShowInRaw={selectedNode ? () => ways.showInRaw(side, selectedNode.id) : null}
      />
    </div>
  );
}

/**
 * Artifact-local Phase Pair chrome around the same quick look the Plan Map
 * draws beside it (ADR-0182). It exposes captured Projection evidence only;
 * it never aligns or compares the selected node with the other side.
 */
export function PhasePairNodeEvidence({
  side,
  artifact,
  projection,
  node,
  metrics = null,
  onShowInProfile = null,
  onShowInRaw = null,
}: {
  side: PhasePairSide;
  artifact: PlanArtifact;
  projection: PlanProjection;
  node: PlanProjectionNode | null;
  /** The Run's metrics this phase reads; `null` for a phase that reads none. */
  metrics?: RunMetricsIndex | null;
  onShowInProfile?: (() => void) | null;
  onShowInRaw?: (() => void) | null;
}) {
  const { formats, t } = useI18n();
  const bodyId = useId().replaceAll(":", "");
  return (
    <details className="plan-phase-pair__evidence-tray" data-phase-pair-side={side}>
      <summary
        aria-controls={bodyId}
        aria-label={t("plan.phasePairEvidenceToggle", { side })}
      >
        <span className={`plan-phase-pair__side-mark plan-phase-pair__side-mark--${side.toLowerCase()}`}>{side}</span>
        <span className="plan-phase-pair__evidence-copy">
          <small>{t("plan.phasePairEvidenceSummary")}</small>
          <strong>{node?.nativeKind ?? t("plan.phasePairNoSelection")}</strong>
          <code title={node?.id ?? artifact.artifactId}>{node?.id ?? artifact.artifactId}</code>
        </span>
        <span className="plan-phase-pair__evidence-counts">
          {node
            ? t("plan.phasePairEvidenceCounts", {
                attributes: formats.number(node.attributes.length),
                metrics: formats.number(nodeObservations(metrics, node).length),
              })
            : t("plan.phasePairNoSelection")}
        </span>
        <span className="plan-phase-pair__evidence-badges">
          <PlanEvidenceBadge provenance="derived">{t("plan.derivedProjection")}</PlanEvidenceBadge>
          <PlanEvidenceBadge completeness={projection.completeness}>
            {projection.completeness === "complete" ? t("plan.complete") : t("plan.truncated")}
          </PlanEvidenceBadge>
        </span>
        <span className="plan-phase-pair__evidence-chevron">
          <WorkbenchIcon name="chevron" />
        </span>
      </summary>
      <div
        id={bodyId}
        className="plan-phase-pair__evidence-body"
        role="region"
        aria-label={t("plan.phasePairEvidenceRegion", {
          side,
          phase: artifact.phase.nativeName,
        })}
        tabIndex={0}
      >
        <PlanNodeInspector artifact={artifact} node={node} metrics={metrics}
          onShowInProfile={onShowInProfile} onShowInRaw={onShowInRaw} />
      </div>
    </details>
  );
}

function PairChip({ side, artifact }: { side: PhasePairSide; artifact: PlanArtifact }) {
  return (
    <span className="plan-phase-overview__chip">
      <i>{side}</i>
      <span><strong>{artifact.phase.nativeName}</strong><code>{artifact.phase.nativeId}</code></span>
    </span>
  );
}

function chooseInitialPair(artifacts: PlanArtifact[]): [PlanArtifact | null, PlanArtifact | null] {
  const unoptimized = artifacts.find((artifact) => artifact.phase.nativeId === "logical.unoptimized");
  const optimized = artifacts.find((artifact) => artifact.phase.nativeId === "logical.optimized");
  if (unoptimized && optimized) return [unoptimized, optimized];
  const planned = artifacts.find((artifact) => artifact.phase.nativeId === "physical.planned");
  const executed = artifacts.find((artifact) => artifact.phase.nativeId === "physical.executed");
  if (planned && executed) return [planned, executed];
  return [artifacts[0] ?? null, artifacts[1] ?? null];
}

function pairDefaultView(pair: [PlanArtifact | null, PlanArtifact | null]): PhasePairView {
  return pair.every((artifact) => artifact && operatorProjection(artifact)?.nodes.length) ? "map" : "raw";
}

function pairAvailableView(
  requested: PhasePairView,
  left: PlanArtifact | null,
  right: PlanArtifact | null,
): PhasePairView {
  if (
    requested === "map"
    && left
    && right
    && operatorProjection(left)?.nodes.length
    && operatorProjection(right)?.nodes.length
  ) return "map";
  return "raw";
}

/**
 * Resolves the evidence contract for one Twin Canvas surface. Map is a derived
 * Projection and therefore reports Projection completeness; Raw remains the
 * authoritative fallback and reports Raw capture completeness.
 */
function phasePairEvidenceState(
  artifact: PlanArtifact,
  requestedView: PhasePairView,
): PhasePairEvidenceState {
  const projection = operatorProjection(artifact);
  if (requestedView === "map" && projection?.nodes.length) {
    return {
      view: "map",
      provenance: "derived",
      completeness: projection.completeness,
      projection,
    };
  }
  return {
    view: "raw",
    provenance: "authoritative",
    completeness: artifact.raw.completeness,
    projection: null,
  };
}

function formatPhasePairEvidenceState(
  state: Pick<PhasePairEvidenceState, "view" | "completeness">,
  t: ReturnType<typeof useI18n>["t"],
) {
  const completeness = state.completeness === "complete"
    ? t("plan.complete")
    : t("plan.truncated");
  return state.view === "map"
    ? t("plan.phasePairProjectionState", { completeness })
    : t("plan.phasePairRawState", { completeness });
}

function formatPhasePairSurfaceState(
  state: Pick<PhasePairEvidenceState, "view" | "completeness">,
  t: ReturnType<typeof useI18n>["t"],
) {
  const completeness = state.completeness === "complete"
    ? t("plan.complete")
    : t("plan.truncated");
  return state.view === "map"
    ? t("plan.phasePairMapSurfaceState", { completeness })
    : t("plan.phasePairRawSurfaceState", { completeness });
}

function projectionRoot(projection: PlanProjection | null) {
  if (!projection) return null;
  const nodeIds = new Set(projection.nodes.map((node) => node.id));
  return projection.roots.find((root) => nodeIds.has(root)) ?? projection.nodes[0]?.id ?? null;
}

function projectionNode(
  projection: PlanProjection | null,
  nodeId: string | null,
) {
  if (!projection) return null;
  return projection.nodes.find((node) => node.id === nodeId)
    ?? projection.nodes[0]
    ?? null;
}

function formatSelectionAnnouncement(
  side: PhasePairSide,
  artifact: PlanArtifact,
  node: PlanProjectionNode | null,
  metrics: RunMetricsIndex | null,
  t: ReturnType<typeof useI18n>["t"],
) {
  return t("plan.phasePairSelectionAnnouncement", {
    side,
    phase: artifact.phase.nativeName,
    operator: node?.nativeKind ?? t("plan.phasePairNoSelection"),
    attributes: node?.attributes.length ?? 0,
    metrics: node ? nodeObservations(metrics, node).length : 0,
  });
}

/**
 * One phase's row of the overview: its graph's size and, for the phase that
 * reads them, every observation the Run delivered — counted from its
 * Operator Instances, not from the nodes a cut projection drew.
 */
function summarizeArtifact(artifact: PlanArtifact, metrics: RunMetricsIndex | null) {
  const projection = operatorProjection(artifact);
  if (!projection) return null;
  const metricCount = metrics?.observationCount ?? 0;
  return {
    completeness: projection.completeness,
    nodes: projection.nodes.length,
    edges: projection.edges.length,
    metrics: metricCount,
  };
}

function formatBinding(
  artifact: PlanArtifact,
  t: ReturnType<typeof useI18n>["t"],
) {
  return artifact.executionBinding === "sameExecutionInstance"
    ? t("plan.sameExecutionInstance")
    : t("plan.planOnly");
}
