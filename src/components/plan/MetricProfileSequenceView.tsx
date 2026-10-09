import {
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent as ReactKeyboardEvent,
} from "react";
import { describePlanShortfall } from "./planShortfalls";
import { PlanNodeShortfalls } from "./PlanNodeShortfalls";
import { useI18n } from "../../i18n";
import { usePresentationChoice } from "../../shared/presentationMemory";
import { useObservedSize } from "../../shared/useObservedSize";
import type { PlanProjection } from "../../types";
import { WORKBENCH_PRESENTATION } from "../../workbenchState";
import {
  createMetricProfileModel,
  type MetricProfileModel,
  type MetricProfileNavigationTarget,
  type MetricProfileScale,
  type MetricProfileSort,
} from "./metricProfileModel";
import { dataFusionPresentationTone } from "./planModel";
import { cx } from "../../shared/classNames";
import { SearchGlyph } from "../primitives/Glyphs";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";

const METRIC_PROFILE_SORTS: readonly MetricProfileSort[] = ["planOrder", "valueDescending"];

export interface MetricProfileViewProps {
  projection: PlanProjection;
  selectedNodeId: string | null;
  onSelectNode(nodeId: string): void;
  durationMs: number;
  totalRows: number;
  totalBatches: number;
}

/**
 * React adapter for the compiled Metric Profile module. Run-level values are
 * context only; native metric identity, ordering, scale, and window semantics
 * remain inside metricProfileModel.
 */
export function MetricProfileSequenceView({
  projection,
  selectedNodeId,
  onSelectNode,
  durationMs,
  totalRows,
  totalBatches,
  profile: compiledProfile,
}: MetricProfileViewProps & { profile?: MetricProfileModel }) {
  const { formats, t } = useI18n();
  const profileId = useId().replaceAll(":", "");
  const profile = useMemo(() => compiledProfile ?? createMetricProfileModel(projection), [compiledProfile, projection]);
  const [metricId, setMetricId] = useState(profile.metricKeys[0]?.id ?? "");
  const [metricQuery, setMetricQuery] = useState("");
  // The order the reader reads every profile in, kept across Runs and restarts (ADR-0173).
  const [sort, setSort] = usePresentationChoice<MetricProfileSort>(
    WORKBENCH_PRESENTATION,
    "metric-profile.sort",
    METRIC_PROFILE_SORTS,
    "planOrder",
  );
  const [selectedObservation, setSelectedObservation] = useState<{
    id: string;
    nodeId: string;
  } | null>(null);
  const [activeObservationId, setActiveObservationId] = useState<string | null>(null);
  const [scrollTop, setScrollTop] = useState(0);
  const metricSearchRef = useRef<HTMLInputElement | null>(null);
  const observationListRef = useRef<HTMLDivElement | null>(null);
  const viewportHeight = useObservedSize(observationListRef, {
    fallback: { width: 0, height: 240 },
  }).height;
  const scrollFrameRef = useRef<number | null>(null);
  const pendingScrollTopRef = useRef(0);
  const revealSelectionKeyRef = useRef("");

  useEffect(() => {
    if (!profile.metricKeys.some((metric) => metric.id === metricId)) {
      setMetricId(profile.metricKeys[0]?.id ?? "");
    }
  }, [metricId, profile]);

  useEffect(() => () => {
    if (scrollFrameRef.current !== null) cancelAnimationFrame(scrollFrameRef.current);
  }, []);

  const matchingMetricIds = useMemo(
    () => profile.findMetricIds(metricQuery),
    [metricQuery, profile],
  );
  const metricMatchIndex = matchingMetricIds.indexOf(metricId);
  const frame = profile.frame({
    metricId,
    sort,
    selectedObservationId:
      selectedObservation?.nodeId === selectedNodeId ? selectedObservation.id : null,
    selectedNodeId,
    activeObservationId,
    scrollTop,
    viewportHeight,
  });

  useEffect(() => {
    const list = observationListRef.current;
    if (!list || Math.abs(list.scrollTop - frame.clampedScrollTop) < 1) return;
    list.scrollTop = frame.clampedScrollTop;
    setScrollTop(frame.clampedScrollTop);
  }, [frame.clampedScrollTop]);

  const revealSelectionKey = `${metricId}\u0000${frame.sort}\u0000${selectedNodeId ?? ""}\u0000${viewportHeight}`;
  useLayoutEffect(() => {
    if (revealSelectionKeyRef.current === revealSelectionKey) return;
    revealSelectionKeyRef.current = revealSelectionKey;
    const target = frame.navigation.current;
    const list = observationListRef.current;
    if (!target || !list) return;
    const rowTop = target.index * frame.rowHeight;
    const rowBottom = rowTop + frame.rowHeight;
    const viewportBottom = list.scrollTop + list.clientHeight;
    if (rowTop >= list.scrollTop && rowBottom <= viewportBottom) return;
    list.scrollTop = target.centeredScrollTop;
    setScrollTop(target.centeredScrollTop);
  }, [frame.navigation.current, frame.rowHeight, revealSelectionKey]);

  // The remembered order carries to the next metric; one that cannot be read
  // by value falls back to plan order in the frame, without forgetting it.
  const selectMetric = (nextMetricId: string) => {
    setMetricId(nextMetricId);
    setSelectedObservation(null);
    setActiveObservationId(null);
    setScrollTop(0);
    if (observationListRef.current) observationListRef.current.scrollTop = 0;
  };

  const moveMetric = (offset: -1 | 1) => {
    if (matchingMetricIds.length === 0) return;
    const nextIndex = metricMatchIndex < 0
      ? offset > 0 ? 0 : matchingMetricIds.length - 1
      : (metricMatchIndex + offset + matchingMetricIds.length) % matchingMetricIds.length;
    selectMetric(matchingMetricIds[nextIndex]);
  };

  const selectObservationTarget = (target: MetricProfileNavigationTarget | null) => {
    if (!target) return;
    setActiveObservationId(target.id);
    setSelectedObservation({ id: target.id, nodeId: target.nodeId });
    onSelectNode(target.nodeId);
    const list = observationListRef.current;
    if (list) list.scrollTop = target.centeredScrollTop;
    setScrollTop(target.centeredScrollTop);
  };

  const onObservationKeyDown = (event: ReactKeyboardEvent<HTMLDivElement>) => {
    let target: MetricProfileNavigationTarget | null = null;
    if (event.key === "ArrowUp") target = frame.navigation.previous;
    if (event.key === "ArrowDown") target = frame.navigation.next;
    if (event.key === "Home") target = frame.navigation.first;
    if (event.key === "End") target = frame.navigation.last;
    if (event.key === "PageUp") target = frame.navigation.pageUp;
    if (event.key === "PageDown") target = frame.navigation.pageDown;
    if (event.key === "Enter" || event.key === " ") {
      event.preventDefault();
      selectObservationTarget(frame.navigation.current ?? frame.navigation.first);
      return;
    }
    if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "f") {
      event.preventDefault();
      metricSearchRef.current?.focus();
      metricSearchRef.current?.select();
      return;
    }
    if (event.key === "/" && !event.metaKey && !event.ctrlKey && !event.altKey) {
      event.preventDefault();
      metricSearchRef.current?.focus();
      return;
    }
    if (!target) return;
    event.preventDefault();
    selectObservationTarget(target);
  };

  const queueScrollTop = (nextScrollTop: number) => {
    pendingScrollTopRef.current = nextScrollTop;
    if (scrollFrameRef.current !== null) return;
    scrollFrameRef.current = requestAnimationFrame(() => {
      scrollFrameRef.current = null;
      setScrollTop(pendingScrollTopRef.current);
    });
  };

  if (!frame.metric) {
    return (
      <div className="plan-profile-view plan-profile-view--empty">
        <div className="plan-profile-summary">
          <Summary value={formats.number(profile.summary.capturedNodeCount)} label={t("plan.operators")} />
          <Summary value="0" label={t("plan.metricObservations")} />
          <Summary value={formats.duration(durationMs)} label={t("plan.runDuration")} />
          <Summary value={formats.number(totalRows)} label={t("plan.resultRows")} detail={t("plan.resultBatches", { batches: formats.number(totalBatches) })} />
        </div>
        <div className="plan-profile-empty">
          <strong>{t("plan.noProfileMetrics")}</strong>
          <p>{t("plan.noProfileMetricsDetail")}</p>
        </div>
      </div>
    );
  }

  const metricPosition = profile.metricKeys.findIndex((metric) => metric.id === frame.metric!.id);
  const status = t("plan.profileVisibility", {
    observations: formats.number(frame.observationCount),
    nodes: formats.number(frame.metric.reportedNodeCount),
    totalNodes: formats.number(profile.summary.capturedNodeCount),
  });
  const scaleDescription = describeScale(frame.scale, t);
  const labels = frame.metric.labels.map((label) => `${label.name}=${label.value}`).join(" · ");
  const partitionEvidence = frame.metric.partition === undefined
    ? null
    : t("plan.partition", { partition: frame.metric.partition });
  const sequenceScope = partitionEvidence
    ? `${frame.metric.scope} · ${partitionEvidence}`
    : frame.metric.scope;
  const metricPositionText = t("plan.profileMetricPosition", {
    current: formats.number(metricPosition + 1),
    total: formats.number(profile.metricKeys.length),
  });
  const sequenceAnnouncement = t("plan.profileSequenceAnnouncement", {
    position: metricPositionText,
    metric: frame.metric.name,
    unit: frame.metric.unit,
    scope: sequenceScope,
    labels: labels || t("plan.profileNoLabels"),
    visibility: status,
  });

  return (
    <div className="plan-profile-view">
      <div className="plan-profile-summary">
        <Summary value={formats.number(profile.summary.capturedNodeCount)} label={t("plan.operators")} />
        <Summary value={formats.number(profile.summary.observationCount)} label={t("plan.metricObservations")} detail={t("plan.profileMetricSequences", { count: formats.number(profile.summary.metricKeyCount) })} />
        <Summary value={formats.duration(durationMs)} label={t("plan.runDuration")} detail={t("plan.profileRunContext")} />
        <Summary value={formats.number(totalRows)} label={t("plan.resultRows")} detail={t("plan.resultBatches", { batches: formats.number(totalBatches) })} />
      </div>

      <div className="plan-profile-metric-nav">
        <div className="plan-profile-metric-nav__title">
          <strong>{t("plan.profileMetricSequence")}</strong>
          <span>{t("plan.profileMetricSequenceDetail")}</span>
        </div>
        <div
          className="plan-profile-metric-search"
          role="search"
          aria-label={t("plan.profileMetricSearchAria")}
        >
          <label className="visually-hidden" htmlFor={`${profileId}-metric-search`}>
            {t("plan.profileMetricSearchAria")}
          </label>
          <SearchGlyph />
          <input
            id={`${profileId}-metric-search`}
            ref={metricSearchRef}
            type="search"
            value={metricQuery}
            placeholder={t("plan.profileMetricSearchPlaceholder")}
            onChange={(event) => setMetricQuery(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === "Enter") {
                event.preventDefault();
                moveMetric(event.shiftKey ? -1 : 1);
              }
              if (event.key === "Escape") {
                event.preventDefault();
                setMetricQuery("");
                observationListRef.current?.focus();
              }
            }}
          />
          <span aria-live="polite" aria-atomic="true">{matchingMetricIds.length === 0 ? "0 / 0" : `${metricMatchIndex < 0 ? 0 : metricMatchIndex + 1} / ${matchingMetricIds.length}`}</span>
          <button
            type="button"
            aria-label={t("plan.profilePreviousMetric")}
            disabled={matchingMetricIds.length === 0}
            onClick={() => moveMetric(-1)}
          ><WorkbenchIcon name="chevronLeft" /></button>
          <button
            type="button"
            aria-label={t("plan.profileNextMetric")}
            disabled={matchingMetricIds.length === 0}
            onClick={() => moveMetric(1)}
          ><WorkbenchIcon name="chevron" /></button>
        </div>
      </div>

      <div className="plan-profile-metric-context">
        <div className="plan-profile-metric-context__identity">
          <strong title={frame.metric.name}>{frame.metric.name}</strong>
          <span>
            <code>{frame.metric.unit}</code>
            <code>{frame.metric.scope}</code>
            {partitionEvidence && <code>{partitionEvidence}</code>}
            <code>{frame.metric.mode}</code>
            <code>{frame.metric.aggregation}</code>
          </span>
          {labels && <small title={labels}>{labels}</small>}
        </div>
        <div className="plan-profile-scale-note" id={`${profileId}-scale-note`}>
          <strong>{scaleHeadline(frame.scale, t)}</strong>
          <span>{scaleDescription}</span>
        </div>
        <div className="plan-profile-sort segmented-control" role="group" aria-label={t("plan.profileSortAria")}>
          <button
            type="button"
            className={frame.sort === "planOrder" ? "is-active" : ""}
            aria-pressed={frame.sort === "planOrder"}
            onClick={() => setSort("planOrder")}
          >{t("plan.profilePlanOrder")}</button>
          <button
            type="button"
            className={frame.sort === "valueDescending" ? "is-active" : ""}
            aria-pressed={frame.sort === "valueDescending"}
            disabled={!frame.canSortByValue}
            title={!frame.canSortByValue
              ? t("plan.profileValueSortUnavailable")
              : t("plan.profileValueSortTieBreak")}
            onClick={() => setSort("valueDescending")}
          >{t("plan.profileValueDescending")}</button>
        </div>
      </div>

      <div className="plan-profile-columns" aria-hidden="true">
        <span>{frame.sort === "valueDescending" ? t("plan.profileRank") : t("plan.profilePlanPosition")}</span>
        <span>{t("plan.profileOperator")}</span>
        <span>{t("plan.profileRelativeMagnitude")}</span>
        <span>{t("plan.profileActualValue")}</span>
      </div>

      <div
        ref={observationListRef}
        className="plan-profile-observations"
        role="listbox"
        tabIndex={0}
        aria-label={t("plan.profileObservationListAria", {
          metric: frame.metric.name,
          unit: frame.metric.unit,
          scope: sequenceScope,
          mode: frame.metric.mode,
          aggregation: frame.metric.aggregation,
          labels: labels || t("plan.profileNoLabels"),
        })}
        aria-activedescendant={frame.activeIndex >= 0 ? `${profileId}-observation-${frame.activeIndex}` : undefined}
        aria-describedby={`${profileId}-scale-note ${profileId}-keyboard-help`}
        onKeyDown={onObservationKeyDown}
        onScroll={(event) => queueScrollTop(event.currentTarget.scrollTop)}
        onFocus={(event) => {
          if (event.target === event.currentTarget && frame.activeIndex < 0) {
            const first = frame.navigation.first;
            if (first) {
              setActiveObservationId(first.id);
              event.currentTarget.scrollTop = first.centeredScrollTop;
              setScrollTop(first.centeredScrollTop);
            }
          }
        }}
      >
        <div className="plan-profile-observations__spacer" style={{ height: frame.totalHeight }}>
          {frame.rows.map((row) => {
            const observation = row.observation;
            const selected = observation.id === frame.selectedObservationId;
            const active = observation.id === frame.activeObservationId;
            const partition = observation.metric.partition === undefined
              ? null
              : t("plan.partition", { partition: observation.metric.partition });
            const scopeEvidence = partition
              ? `${observation.metric.scope} · ${partition}`
              : observation.metric.scope;
            return (
              <div
                id={`${profileId}-observation-${row.index}`}
                className={cx(
                  "plan-profile-observation",
                  `plan-node-tone--${dataFusionPresentationTone(observation.node.nativeKind)}`,
                  selected && "is-selected",
                  active && "is-active",
                )}
                role="option"
                aria-selected={selected}
                aria-posinset={row.index + 1}
                aria-setsize={frame.observationCount}
                aria-label={t("plan.profileObservationAria", {
                  operator: observation.node.nativeKind,
                  label: observation.node.nativeLabel,
                  metric: observation.metric.name,
                  value: observation.metric.value,
                  unit: observation.metric.unit,
                  scope: scopeEvidence,
                }) + (observation.node.shortfalls?.length ? ` · ${observation.node.shortfalls.map(fact => describePlanShortfall(fact, t, formats.number)).join(" · ")}` : "")}
                key={observation.id}
                style={{
                  height: frame.rowHeight,
                  transform: `translateY(${row.index * frame.rowHeight}px)`,
                }}
                onClick={() => {
                  const list = observationListRef.current;
                  const pointerScrollTop = list?.scrollTop ?? 0;
                  list?.focus();
                  if (list) list.scrollTop = pointerScrollTop;
                  setScrollTop(pointerScrollTop);
                  setActiveObservationId(observation.id);
                  setSelectedObservation({ id: observation.id, nodeId: observation.node.id });
                  onSelectNode(observation.node.id);
                }}
              >
                <span className="plan-profile-observation__position">
                  {String(frame.sort === "valueDescending" ? row.index + 1 : observation.planOrder + 1).padStart(2, "0")}
                </span>
                <span className="plan-profile-observation__operator">
                  <i />
                  <span>
                    <strong>{observation.node.nativeKind}</strong>
                    {observation.node.shortfalls?.length
                      ? <PlanNodeShortfalls node={observation.node} compact />
                      : <small title={observation.node.nativeLabel}>{observation.node.nativeLabel}</small>}
                  </span>
                </span>
                <span
                  className={cx(
                    "plan-profile-observation__bar",
                    row.relativeFraction === null && "is-unavailable",
                    row.belowResolution && "is-below-resolution",
                  )}
                  aria-hidden="true"
                >
                  {row.relativeFraction === null
                    ? <small>—</small>
                    : <i style={{ width: `${row.relativeFraction * 100}%` }} />}
                </span>
                <span className="plan-profile-observation__value">
                  <strong title={`${observation.metric.value} ${observation.metric.unit}`}>
                    <code>{observation.metric.value}</code>
                  </strong>
                  <small>{observation.metric.unit} · {scopeEvidence}</small>
                </span>
              </div>
            );
          })}
        </div>
      </div>

      <div className="plan-profile-status">
        <span role="status" aria-live="polite" aria-atomic="true">{sequenceAnnouncement}</span>
        <span>{metricPositionText}</span>
        <span id={`${profileId}-keyboard-help`}>{t("plan.profileKeyboardHelp")}</span>
      </div>
    </div>
  );
}

function Summary({
  value,
  label,
  detail,
}: {
  value: string;
  label: string;
  detail?: string;
}) {
  return (
    <div className="plan-profile-summary__item">
      <strong>{value}</strong>
      <span>{label}</span>
      {detail && <small>{detail}</small>}
    </div>
  );
}

function scaleHeadline(
  scale: MetricProfileScale | null,
  t: ReturnType<typeof useI18n>["t"],
) {
  if (!scale) return t("plan.profileExactOnly");
  if (scale.kind === "relativeMaximum") {
    return t("plan.profileLargestObserved", { value: scale.maximumRaw });
  }
  if (scale.kind === "allZero") return t("plan.profileAllZero");
  return t("plan.profileExactOnly");
}

function describeScale(
  scale: MetricProfileScale | null,
  t: ReturnType<typeof useI18n>["t"],
) {
  if (!scale) return t("plan.profileScaleExact");
  if (scale.kind === "relativeMaximum") return t("plan.profileScaleRelative");
  if (scale.kind === "allZero") return t("plan.profileScaleZero");
  switch (scale.reason) {
    case "incompleteProjection":
      return t("plan.profileScaleIncomplete");
    case "nonQuantitativeUnit":
      return t("plan.profileScaleNative");
    case "insufficientObservations":
      return t("plan.profileScaleSingle");
    case "nonNumericValues":
      return t("plan.profileScaleNonNumeric");
    case "negativeValues":
      return t("plan.profileScaleNegative");
  }
}
