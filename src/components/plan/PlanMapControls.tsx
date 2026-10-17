import type { RefObject } from "react";
import { useI18n } from "../../i18n";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";
import {
  CollapseGlyph,
  ExpandGlyph,
  FitGlyph,
  SearchGlyph,
} from "../primitives/Glyphs";
import {
  PLAN_MAP_MAXIMUM_SCALE,
  PLAN_MAP_MINIMUM_SCALE,
  PLAN_MAP_SCALE_STEP,
} from "./planMapViewGeometry";

export interface PlanMapControlsProps {
  treeId: string;
  statusId: string;
  searchRef: RefObject<HTMLInputElement | null>;
  query: string;
  itemCount: number;
  matchCount: number;
  foldable: boolean;
  hasBranches: boolean;
  collapsedCount: number;
  scale: number;
  fitWidth: boolean;
  fitWidthLimited: boolean;
  onQueryChange(query: string): void;
  onMoveToResult(direction: 1 | -1): void;
  onCollapseAll(): void;
  onExpandAll(): void;
  onApplyScale(scale: number): void;
  onToggleFitWidth(): void;
  onFocusTree(): void;
}

export function PlanMapControls({
  treeId,
  statusId,
  searchRef,
  query,
  itemCount,
  matchCount,
  foldable,
  hasBranches,
  collapsedCount,
  scale,
  fitWidth,
  fitWidthLimited,
  onQueryChange,
  onMoveToResult,
  onCollapseAll,
  onExpandAll,
  onApplyScale,
  onToggleFitWidth,
  onFocusTree,
}: PlanMapControlsProps) {
  const { formats, t } = useI18n();
  return (
    <div className="plan-map-controls">
      <div className="plan-map-search" role="search" aria-label={t("plan.mapSearchGroup")}>
        <SearchGlyph />
        <input
          ref={searchRef}
          type="search"
          // The view's own search: ⌘F and / on its Run page focus it (#658 Q4).
          data-run-view-search=""
          value={query}
          placeholder={t("plan.mapSearchPlaceholder")}
          aria-label={t("plan.mapSearchAria")}
          aria-controls={treeId}
          aria-describedby={statusId}
          onChange={(event) => onQueryChange(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "Enter") {
              event.preventDefault();
              onMoveToResult(event.shiftKey ? -1 : 1);
            }
            if (event.key === "Escape") {
              event.preventDefault();
              onQueryChange("");
              onFocusTree();
            }
          }}
        />
        <span className="plan-map-search__count" aria-hidden="true">
          {query.trim() ? matchCount : itemCount}
        </span>
        <button
          type="button"
          disabled={matchCount === 0}
          aria-label={t("plan.mapPreviousSearchResult")}
          title={t("plan.mapPreviousSearchResult")}
          onClick={() => onMoveToResult(-1)}
        ><WorkbenchIcon name="arrowUp" /></button>
        <button
          type="button"
          disabled={matchCount === 0}
          aria-label={t("plan.mapNextSearchResult")}
          title={t("plan.mapNextSearchResult")}
          onClick={() => onMoveToResult(1)}
        ><WorkbenchIcon name="arrowDown" /></button>
      </div>

      <div className="plan-map-control-group segmented-control" role="group" aria-label={t("plan.mapBranchVisibility")}>
        <button
          type="button"
          disabled={!foldable || !hasBranches}
          title={!foldable ? t("plan.mapFoldUnavailable") : t("plan.mapCollapseAll")}
          aria-label={t("plan.mapCollapseAll")}
          onClick={onCollapseAll}
        ><CollapseGlyph /><span>{t("plan.mapCollapseAllShort")}</span></button>
        <button
          type="button"
          disabled={!foldable || collapsedCount === 0}
          title={!foldable ? t("plan.mapFoldUnavailable") : t("plan.mapExpandAll")}
          aria-label={t("plan.mapExpandAll")}
          onClick={onExpandAll}
        ><ExpandGlyph /><span>{t("plan.mapExpandAllShort")}</span></button>
      </div>

      <div className="plan-map-control-group plan-map-scale segmented-control" role="group" aria-label={t("plan.mapScaleGroup")}>
        <button
          type="button"
          disabled={scale <= PLAN_MAP_MINIMUM_SCALE}
          aria-label={t("plan.mapZoomOut")}
          title={t("plan.mapZoomOut")}
          onClick={() => onApplyScale(scale - PLAN_MAP_SCALE_STEP)}
        ><WorkbenchIcon name="zoomOut" /></button>
        <button
          type="button"
          className={!fitWidth && scale === 1 ? "is-active" : ""}
          aria-label={t("plan.mapActualSizeAtScale", {
            scale: formats.number(Math.round(scale * 100)),
          })}
          title={t("plan.mapActualSize")}
          onClick={() => onApplyScale(1)}
        >{formats.number(Math.round(scale * 100))}%</button>
        <button
          type="button"
          disabled={scale >= PLAN_MAP_MAXIMUM_SCALE}
          aria-label={t("plan.mapZoomIn")}
          title={t("plan.mapZoomIn")}
          onClick={() => onApplyScale(scale + PLAN_MAP_SCALE_STEP)}
        ><WorkbenchIcon name="zoomIn" /></button>
        <button
          type="button"
          className={fitWidth ? "is-active" : ""}
          aria-pressed={fitWidth}
          aria-label={fitWidthLimited ? t("plan.mapFitLimitedToggle") : t("plan.mapFitWidth")}
          title={fitWidthLimited ? t("plan.mapFitLimited") : t("plan.mapFitWidth")}
          onClick={onToggleFitWidth}
        ><FitGlyph /><span>{fitWidthLimited ? t("plan.mapFitLimitedButton") : t("plan.mapFit")}</span></button>
      </div>
    </div>
  );
}
