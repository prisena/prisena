import { memo, type CSSProperties, type MouseEvent } from "react";
import { PlanNodeShortfalls } from "./PlanNodeShortfalls";
import { describePlanShortfall } from "./planShortfalls";
import { useI18n } from "../../i18n";
import type { PlanCompleteness } from "../../types";
import {
  describeCollapsedPlanMapBranch,
  describeHiddenPlanMapMatches,
  describePlanMapMetricPreview,
  PlanMapMetricObservation,
  summarizePlanMapMetricPreview,
} from "./PlanMapEvidence";
import { OperatorGlyph, SearchGlyph } from "../primitives/Glyphs";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";
import {
  PLAN_MAP_CARD_WIDTH,
  PLAN_MAP_INDENT,
  planMapMetricPreview,
  type CompiledPlanMapItem,
} from "./planMapModel";
import { nodeDomId } from "./planMapViewGeometry";
import { dataFusionPresentationTone } from "./planModel";
import { cx } from "../../shared/classNames";

export interface PlanMapNodeProps {
  mapId: string;
  item: CompiledPlanMapItem;
  index: number;
  completeness: PlanCompleteness;
  foldable: boolean;
  selected: boolean;
  selectedPath: boolean;
  searchResult: boolean;
  currentSearchResult: boolean;
  collapsed: boolean;
  hiddenCapturedMatchCount: number;
  scale: number;
  rowHeight: number;
  nodeHeight: number;
  onClick(event: MouseEvent<HTMLDivElement>, item: CompiledPlanMapItem): void;
}

export const PlanMapNode = memo(function PlanMapNode({
  mapId,
  item,
  index,
  completeness,
  foldable,
  selected,
  selectedPath,
  searchResult,
  currentSearchResult,
  collapsed,
  hiddenCapturedMatchCount,
  scale,
  rowHeight,
  nodeHeight,
  onClick,
}: PlanMapNodeProps) {
  const { formats, t } = useI18n();
  const hasChildren = foldable && item.childIds.length > 0;
  const collapsedBranchDescription = collapsed
    ? describeCollapsedPlanMapBranch(
        item.descendantCount,
        hiddenCapturedMatchCount,
        completeness,
        t,
        formats,
      )
    : null;
  const hiddenMatchDescription = hiddenCapturedMatchCount > 0
    ? describeHiddenPlanMapMatches(
        hiddenCapturedMatchCount,
        completeness,
        t,
        formats,
      )
    : null;
  const shortfalls = item.node.shortfalls?.map(fact => describePlanShortfall(fact, t, formats.number)).join(". ") ?? "";
  const metricPreview = planMapMetricPreview(item.node);
  const metricSummary = summarizePlanMapMetricPreview(metricPreview, t, formats);
  const metricDescription = describePlanMapMetricPreview(metricPreview, t, formats);

  return (
    <div
      id={nodeDomId(mapId, index)}
      className={cx(
        "plan-map-node",
        `plan-node-tone--${dataFusionPresentationTone(item.node.nativeKind)}`,
        selected && "is-selected",
        selectedPath && "is-selected-path",
        searchResult && "is-search-result",
        currentSearchResult && "is-current-search-result",
      )}
      role={foldable ? "treeitem" : "option"}
      aria-selected={selected}
      aria-level={foldable ? item.depth + 1 : undefined}
      aria-posinset={foldable ? item.positionInSet : undefined}
      aria-setsize={foldable ? item.setSize : undefined}
      aria-expanded={hasChildren ? !collapsed : undefined}
      aria-label={`${item.node.nativeKind} · ${item.node.nativeLabel}. ${metricSummary}${metricSummary.endsWith(".") ? "" : "."}${collapsedBranchDescription ? ` ${collapsedBranchDescription}` : ""}${shortfalls ? ` ${shortfalls}` : ""}`}
      data-plan-node-index={index}
      data-plan-collapsed-descendants={collapsed ? item.descendantCount : undefined}
      data-plan-collapsed-matches={hiddenCapturedMatchCount || undefined}
      onClick={(event) => onClick(event, item)}
      style={{
        "--plan-indent": `${foldable ? Math.round(item.depth * PLAN_MAP_INDENT * scale) : 0}px`,
        "--plan-node-max-width": `${Math.round(PLAN_MAP_CARD_WIDTH * scale)}px`,
        height: nodeHeight,
        transform: `translateY(${index * rowHeight}px)`,
      } as CSSProperties}
    >
      <span className="plan-map-node__rail" aria-hidden="true"><i /></span>
      <span
        className={cx("plan-map-node__disclosure", hasChildren ? "is-branch" : "is-leaf")}
        data-plan-collapse={hasChildren ? "true" : undefined}
        title={hasChildren
          ? collapsed
            ? `${t("plan.mapExpandNode", { operator: item.node.nativeKind })} ${collapsedBranchDescription}`
            : t("plan.mapCollapseNode", { operator: item.node.nativeKind })
          : undefined}
        aria-hidden="true"
      >
        {hasChildren
          ? <WorkbenchIcon name={collapsed ? "chevron" : "chevronDown"} />
          : "·"}
        {collapsed && <small>+{formats.number(item.descendantCount)}</small>}
      </span>
      {hiddenCapturedMatchCount > 0 && (
        <span
          className="plan-map-node__hidden-match-leading"
          title={hiddenMatchDescription ?? undefined}
          aria-hidden="true"
        >
          <SearchGlyph />
          {formats.number(hiddenCapturedMatchCount)}
        </span>
      )}
      <span className="plan-node-symbol"><OperatorGlyph /></span>
      <span className="plan-map-node__copy">
        <strong>{item.node.nativeKind}</strong>
        <span className="plan-map-node__subtitle">
          {item.node.shortfalls?.length
            ? <PlanNodeShortfalls node={item.node} compact />
            : <small title={item.node.nativeLabel}>{item.node.nativeLabel}</small>}
          {hiddenCapturedMatchCount > 0 && (
            <em title={hiddenMatchDescription ?? undefined} aria-hidden="true">
              {t(
                completeness === "truncated"
                  ? hiddenCapturedMatchCount === 1
                    ? "plan.mapSingleRetainedMatchInsideShort"
                    : "plan.mapRetainedMatchesInsideShort"
                  : hiddenCapturedMatchCount === 1
                    ? "plan.mapSingleMatchInsideShort"
                    : "plan.mapMatchesInsideShort",
                { count: formats.number(hiddenCapturedMatchCount) },
              )}
            </em>
          )}
        </span>
      </span>
      <PlanMapMetricObservation
        preview={metricPreview}
        description={metricDescription}
      />
      {searchResult && <span className="plan-map-node__search-marker" aria-hidden="true" />}
    </div>
  );
});
