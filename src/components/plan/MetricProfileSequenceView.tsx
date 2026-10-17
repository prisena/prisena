import {
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent as ReactKeyboardEvent,
} from "react";
import { useI18n } from "../../i18n";
import { usePresentationChoice } from "../../shared/presentationMemory";
import { useObservedSize } from "../../shared/useObservedSize";
import type { RunMetricsEvidence } from "../../types";
import { metricExactText } from "../../workbench/runMetrics";
import { WORKBENCH_PRESENTATION } from "../../workbenchState";
import { MetricValueText } from "./ProfileMetricList";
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
  /** The Run's metrics, as its Run Evidence segment delivered them. */
  metrics: RunMetricsEvidence;
  /** Whether the capture was complete: only then do observations compare by value. */
  comparable: boolean;
  selectedInstance: number | null;
  onSelectInstance(instance: number): void;
  durationMs: number | null;
  /** The Run's totals; `null` for a failed or canceled Run, which has no Results. */
  totalRows: number | null;
  totalBatches: number | null;
}

/**
 * React adapter for the compiled Metric Profile module. Run-level values are
 * context only; native metric identity, ordering, scale, and window semantics
 * remain inside metricProfileModel.
 */
export function MetricProfileSequenceView({
  metrics,
  comparable,
  selectedInstance,
  onSelectInstance,
  durationMs,
  totalRows,
  totalBatches,
  profile: compiledProfile,
}: MetricProfileViewProps & { profile?: MetricProfileModel }) {
  const { formats, t } = useI18n();
  const profileId = useId().replaceAll(":", "");
  const profile = useMemo(() => compiledProfile ?? createMetricProfileModel(metrics, comparable),
    [compiledProfile, metrics, comparable]);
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
    instance: number;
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
      selectedObservation?.instance === selectedInstance ? selectedObservation.id : null,
    selectedInstance,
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

  const revealSelectionKey = `${metricId}\u0000${frame.sort}\u0000${selectedInstance ?? ""}\u0000${viewportHeight}`;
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
    setSelectedObservation({ id: target.id, instance: target.instance });
    onSelectInstance(target.instance);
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

  const durationText = durationMs === null ? "—" : formats.duration(durationMs);
  // A failed or canceled Run has no Results to total (#656 scenario 10).
  const rowsSummary = totalRows === null || totalBatches === null
    ? <Summary value="—" label={t("plan.resultRows")} detail={t("plan.resultRowsUnavailable")} />
    : <Summary value={formats.number(totalRows)} label={t("plan.resultRows")} detail={t("plan.resultBatches", { batches: formats.number(totalBatches) })} />;
  if (!frame.metric) {
    return (
      <div className="plan-profile-view plan-profile-view--empty">
        <div className="plan-profile-summary">
          <Summary value={formats.number(profile.summary.operatorCount)} label={t("plan.operators")} />
          <Summary value="0" label={t("plan.metricObservations")} />
          <Summary value={durationText} label={t("plan.runDuration")} />
          {rowsSummary}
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
    nodes: formats.number(frame.metric.reportedOperatorCount),
    totalNodes: formats.number(profile.summary.operatorCount),
  });
  const scaleDescription = describeScale(frame.scale, t);
  const labels = frame.metric.labels.map((label) => `${label.name}=${label.value}`).join(" · ");
  const partitionEvidence = frame.metric.partition === null
    ? t("plan.metricAllPartitions")
    : t("plan.partition", { partition: formats.number(frame.metric.partition) });
  const sequenceScope = `${frame.metric.variant} · ${partitionEvidence}`;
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
        <Summary value={formats.number(profile.summary.operatorCount)} label={t("plan.operators")} />
        <Summary value={formats.number(profile.summary.observationCount)} label={t("plan.metricObservations")} detail={t("plan.profileMetricSequences", { count: formats.number(profile.summary.metricKeyCount) })} />
        <Summary value={durationText} label={t("plan.runDuration")} detail={t("plan.profileRunContext")} />
        {rowsSummary}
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
            <code>{frame.metric.variant}</code>
            <code>{partitionEvidence}</code>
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
            const entry = row.observation;
            const { operator, observation } = entry;
            const selected = entry.id === frame.selectedObservationId;
            const active = entry.id === frame.activeObservationId;
            const partition = observation.partition === undefined
              ? t("plan.metricAllPartitions")
              : t("plan.partition", { partition: formats.number(observation.partition) });
            return (
              <div
                id={`${profileId}-observation-${row.index}`}
                className={cx(
                  "plan-profile-observation",
                  `plan-node-tone--${dataFusionPresentationTone(operator.nativeKind)}`,
                  selected && "is-selected",
                  active && "is-active",
                )}
                role="option"
                aria-selected={selected}
                aria-posinset={row.index + 1}
                aria-setsize={frame.observationCount}
                aria-label={t("plan.profileObservationAria", {
                  operator: operator.nativeKind,
                  label: operator.nativeLabel,
                  metric: observation.name,
                  value: metricExactText(observation.value) ?? observation.nativeDisplay,
                  unit: frame.metric!.unit,
                  scope: partition,
                })}
                key={entry.id}
                data-observation={entry.id}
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
                  setActiveObservationId(entry.id);
                  setSelectedObservation({ id: entry.id, instance: operator.instance });
                  onSelectInstance(operator.instance);
                }}
              >
                <span className="plan-profile-observation__position">
                  {String(frame.sort === "valueDescending" ? row.index + 1 : entry.planOrder).padStart(2, "0")}
                </span>
                <span className="plan-profile-observation__operator">
                  <i />
                  <span>
                    <strong>{operator.nativeKind}</strong>
                    <small title={operator.nativeLabel}>{operator.nativeLabel}</small>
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
                  <MetricValueText value={observation.value} nativeDisplay={observation.nativeDisplay} />
                  <small>{partition}{observation.labels.length > 0
                    ? ` · ${observation.labels.map((label) => `${label.name}=${label.value}`).join(" · ")}` : ""}</small>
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
    case "incompleteCapture":
      return t("plan.profileScaleIncomplete");
    case "nonQuantitativeUnit":
      return t("plan.profileScaleNative");
    case "insufficientObservations":
      return t("plan.profileScaleSingle");
  }
}
