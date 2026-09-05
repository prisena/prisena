import {
  useMemo,
  useRef,
  type KeyboardEvent as ReactKeyboardEvent,
  type PointerEvent as ReactPointerEvent,
} from "react";
import { useI18n } from "../../i18n";
import { clamp } from "../../shared/math";
import { derivePlanMapOverview } from "./planMapModel";
import { planMapViewportRange } from "./planMapViewGeometry";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";

export function PlanMapOverviewRail({
  treeId,
  itemCount,
  matchIndexes,
  selectedIndex,
  rowHeight,
  viewportHeight,
  scrollTop,
  onScrollTo,
  onReturnToSelection,
}: {
  treeId: string;
  itemCount: number;
  matchIndexes: readonly number[];
  selectedIndex: number;
  rowHeight: number;
  viewportHeight: number;
  scrollTop: number;
  onScrollTo(scrollTop: number): void;
  onReturnToSelection(): void;
}) {
  const { formats, t } = useI18n();
  const descriptionId = `${treeId}-overview-description`;
  const trackRef = useRef<HTMLDivElement | null>(null);
  const overview = useMemo(
    () => derivePlanMapOverview({
      itemCount,
      matchIndexes,
      selectedIndex,
    }),
    [itemCount, matchIndexes, selectedIndex],
  );
  const totalHeight = itemCount * rowHeight;
  const maximumScrollTop = Math.max(0, totalHeight - viewportHeight);
  const safeScrollTop = clamp(scrollTop, 0, maximumScrollTop);
  const trackHeight = Math.max(0, viewportHeight - 12);
  const proportionalHandleHeight = totalHeight > 0
    ? trackHeight * Math.min(1, viewportHeight / totalHeight)
    : trackHeight;
  const handleHeight = trackHeight > 0
    ? Math.min(trackHeight, Math.max(8, proportionalHandleHeight))
    : 0;
  const handleTop = maximumScrollTop > 0
    ? (trackHeight - handleHeight) * (safeScrollTop / maximumScrollTop)
    : 0;
  const viewportRange = planMapViewportRange({
    itemCount,
    rowHeight,
    scrollTop: safeScrollTop,
    viewportHeight,
  });
  const selectedDirection = selectedIndex < 0 || viewportHeight <= 0
    ? null
    : (selectedIndex + 1) * rowHeight <= safeScrollTop
      ? "above"
      : selectedIndex * rowHeight >= safeScrollTop + viewportHeight
        ? "below"
        : null;
  const valueText = viewportRange
    ? t("plan.mapOverviewValue", {
        start: formats.number(viewportRange.start + 1),
        end: formats.number(viewportRange.end),
        total: formats.number(itemCount),
      })
    : t("plan.mapOverviewValue", { start: 0, end: 0, total: 0 });

  const scrollFromPointer = (event: ReactPointerEvent<HTMLDivElement>) => {
    const track = trackRef.current;
    if (!track || maximumScrollTop <= 0) return;
    const bounds = track.getBoundingClientRect();
    if (bounds.height <= 0) return;
    const ratio = clamp((event.clientY - bounds.top) / bounds.height, 0, 1);
    onScrollTo(ratio * totalHeight - viewportHeight / 2);
  };

  const handleKeyDown = (event: ReactKeyboardEvent<HTMLDivElement>) => {
    let nextScrollTop: number | null = null;
    if (event.key === "ArrowUp") nextScrollTop = safeScrollTop - rowHeight;
    if (event.key === "ArrowDown") nextScrollTop = safeScrollTop + rowHeight;
    if (event.key === "PageUp") {
      nextScrollTop = safeScrollTop - Math.max(rowHeight, viewportHeight - rowHeight);
    }
    if (event.key === "PageDown") {
      nextScrollTop = safeScrollTop + Math.max(rowHeight, viewportHeight - rowHeight);
    }
    if (event.key === "Home") nextScrollTop = 0;
    if (event.key === "End") nextScrollTop = maximumScrollTop;
    if (nextScrollTop === null) return;
    event.preventDefault();
    onScrollTo(nextScrollTop);
  };

  return (
    <div
      className="plan-map-overview"
      data-plan-overview-bins={overview.binCount}
      title={t("plan.mapOverviewDescription")}
    >
      <span id={descriptionId} className="visually-hidden">
        {t("plan.mapOverviewDescription")}
      </span>
      <div
        ref={trackRef}
        className="plan-map-overview__track"
        role="scrollbar"
        tabIndex={maximumScrollTop > 0 ? 0 : -1}
        aria-label={t("plan.mapOverviewAria")}
        aria-describedby={descriptionId}
        aria-controls={treeId}
        aria-orientation="vertical"
        aria-disabled={maximumScrollTop <= 0}
        aria-valuemin={0}
        aria-valuemax={Math.round(maximumScrollTop)}
        aria-valuenow={Math.round(safeScrollTop)}
        aria-valuetext={valueText}
        data-plan-overview="visible-order"
        onKeyDown={handleKeyDown}
        onPointerDown={(event) => {
          event.currentTarget.focus();
          event.preventDefault();
          event.currentTarget.setPointerCapture(event.pointerId);
          scrollFromPointer(event);
        }}
        onPointerMove={(event) => {
          if (event.currentTarget.hasPointerCapture(event.pointerId)) {
            scrollFromPointer(event);
          }
        }}
        onPointerUp={(event) => {
          if (event.currentTarget.hasPointerCapture(event.pointerId)) {
            event.currentTarget.releasePointerCapture(event.pointerId);
          }
        }}
        onPointerCancel={(event) => {
          if (event.currentTarget.hasPointerCapture(event.pointerId)) {
            event.currentTarget.releasePointerCapture(event.pointerId);
          }
        }}
      >
        {overview.matchBins.map((bin) => (
          <span
            className="plan-map-overview__match"
            aria-hidden="true"
            data-plan-overview-match-bin={bin.binIndex}
            data-plan-overview-match-count={bin.matchCount}
            key={bin.binIndex}
            style={{
              top: `${bin.startRatio * 100}%`,
              height: `${(bin.endRatio - bin.startRatio) * 100}%`,
            }}
          />
        ))}
        <span
          className="plan-map-overview__viewport"
          aria-hidden="true"
          data-plan-overview-viewport={viewportRange
            ? `${viewportRange.start}:${viewportRange.end}`
            : "empty"}
          style={{ top: handleTop, height: handleHeight }}
        />
        {overview.selectedRatio !== null && (
          <span
            className="plan-map-overview__selected"
            aria-hidden="true"
            data-plan-overview-selected={selectedIndex}
            style={{ top: `${overview.selectedRatio * 100}%` }}
          />
        )}
      </div>
      {selectedDirection && (
        <button
          type="button"
          className={`plan-map-overview__return is-${selectedDirection}`}
          aria-label={t(selectedDirection === "above"
            ? "plan.mapOverviewReturnAbove"
            : "plan.mapOverviewReturnBelow")}
          title={t(selectedDirection === "above"
            ? "plan.mapOverviewReturnAbove"
            : "plan.mapOverviewReturnBelow")}
          data-plan-overview-return={selectedDirection}
          onClick={onReturnToSelection}
        >
          <WorkbenchIcon name={selectedDirection === "above" ? "arrowUp" : "arrowDown"} />
        </button>
      )}
    </div>
  );
}
