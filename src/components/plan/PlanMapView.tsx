import {
  useCallback,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent as ReactKeyboardEvent,
  type MouseEvent as ReactMouseEvent,
  type PointerEvent as ReactPointerEvent,
} from "react";
import { useI18n } from "../../i18n";
import type { PlanCompleteness, PlanProjection } from "../../types";
import {
  calculateFitWidthScale,
  calculatePlanMapWindow,
  centerPlanMapScroll,
  compilePlanMap,
  derivePlanMapOverview,
  derivePlanMap,
  formatPlanMetricDisplayValue,
  formatPlanMetricExactValue,
  planMapAncestorIds,
  planMapMetricPreview,
  planMapSelectedPath,
  revealPlanMapNodeScrollLeft,
  type CompiledPlanMapItem,
  type PlanMapMetricPreview,
  type PlanMapSelectedPath,
} from "./planMapModel";
import { dataFusionPresentationTone } from "./planModel";

const MAP_BASE_ROW_HEIGHT = 55;
const MAP_BASE_NODE_HEIGHT = 48;
const MAP_INDENT = 22;
const MAP_OVERSCAN = 8;
const MAP_MINIMUM_SCALE = 0.8;
const MAP_MAXIMUM_SCALE = 1.2;
const MAP_SCALE_STEP = 0.1;

interface PlanMapViewProps {
  projection: PlanProjection;
  selectedNodeId: string | null;
  onSelectNode(nodeId: string): void;
}

/**
 * The Map module keeps search, folding, scale, viewport, and virtual-window
 * state behind the existing projection/selection interface. A new Artifact
 * identity remounts the implementation so Artifact-local state cannot leak.
 */
export function PlanMapView(props: PlanMapViewProps) {
  return <PlanMapDocument key={props.projection.derivedFrom} {...props} />;
}

function PlanMapDocument({
  projection,
  selectedNodeId,
  onSelectNode,
}: PlanMapViewProps) {
  const { formats, t } = useI18n();
  const mapId = useId().replaceAll(":", "");
  const treeId = `${mapId}-tree`;
  const statusId = `${mapId}-status`;
  const helpId = `${mapId}-help`;
  const compiled = useMemo(() => compilePlanMap(projection), [projection]);
  const [query, setQuery] = useState("");
  const [collapsedNodeIds, setCollapsedNodeIds] = useState<Set<string>>(() => new Set());
  const [activeResultIndex, setActiveResultIndex] = useState(-1);
  const [scale, setScale] = useState(1);
  const [fitWidth, setFitWidth] = useState(false);
  const [scrollTop, setScrollTop] = useState(0);
  const [viewport, setViewport] = useState({ width: 0, height: 0 });
  const treeRef = useRef<HTMLDivElement | null>(null);
  const searchRef = useRef<HTMLInputElement | null>(null);
  const scrollFrameRef = useRef<number | null>(null);
  const pendingScrollTopRef = useRef(0);
  const derived = useMemo(
    () => derivePlanMap(compiled, collapsedNodeIds, query),
    [collapsedNodeIds, compiled, query],
  );
  const matchIdSet = useMemo(() => new Set(derived.matchIds), [derived.matchIds]);
  const selectedPath = useMemo(
    () => planMapSelectedPath(
      compiled,
      selectedNodeId
        ? { artifactId: projection.derivedFrom, nodeId: selectedNodeId }
        : null,
    ),
    [compiled, projection.derivedFrom, selectedNodeId],
  );
  const selectedPathIdSet = useMemo(
    () => new Set(
      selectedPath.kind === "capturedPath" ? selectedPath.nodeIds : [],
    ),
    [selectedPath],
  );
  const activeResultId = activeResultIndex >= 0
    ? derived.matchIds[activeResultIndex] ?? null
    : null;
  const rowHeight = Math.round(MAP_BASE_ROW_HEIGHT * scale);
  const nodeHeight = Math.round(MAP_BASE_NODE_HEIGHT * scale);
  const fitWidthLimited = fitWidth
    && viewport.width > 0
    && Math.round(derived.contentWidth * scale) > Math.max(1, viewport.width - 16);
  const virtualWindow = useMemo(
    () => calculatePlanMapWindow({
      itemCount: derived.visibleItems.length,
      scrollTop,
      viewportHeight: viewport.height,
      rowHeight,
      overscan: MAP_OVERSCAN,
    }),
    [derived.visibleItems.length, rowHeight, scrollTop, viewport.height],
  );
  const selectedVisibleIndex = derived.visibleItems.findIndex(
    (item) => item.node.id === selectedNodeId,
  );
  const selectedVisibleDepth = selectedVisibleIndex >= 0
    ? derived.visibleItems[selectedVisibleIndex]?.depth ?? -1
    : -1;
  const visibleMatchIndexes = useMemo(() => {
    const indexes: number[] = [];
    derived.visibleItems.forEach((item, index) => {
      if (matchIdSet.has(item.node.id)) indexes.push(index);
    });
    return indexes;
  }, [derived.visibleItems, matchIdSet]);
  const renderedEntries = useMemo(() => {
    const indexes = new Set<number>();
    for (let index = virtualWindow.start; index < virtualWindow.end; index += 1) {
      indexes.add(index);
    }
    if (selectedVisibleIndex >= 0) indexes.add(selectedVisibleIndex);
    return [...indexes]
      .sort((left, right) => left - right)
      .map((index) => ({ index, item: derived.visibleItems[index] }))
      .filter((entry): entry is { index: number; item: CompiledPlanMapItem } => Boolean(entry.item));
  }, [derived.visibleItems, selectedVisibleIndex, virtualWindow.end, virtualWindow.start]);
  const renderedIndexSet = useMemo(
    () => new Set(renderedEntries.map((entry) => entry.index)),
    [renderedEntries],
  );
  const renderedConnectors = useMemo(
    () => derived.connectors.filter((connector) => renderedIndexSet.has(connector.targetIndex)),
    [derived.connectors, renderedIndexSet],
  );
  const revealSelectedNodeInViewport = useCallback((centerVertically = false) => {
    const tree = treeRef.current;
    if (!tree || selectedVisibleIndex < 0) return;

    const nodeTop = selectedVisibleIndex * rowHeight;
    const nodeBottom = nodeTop + rowHeight;
    const verticallyVisible = nodeTop >= tree.scrollTop
      && nodeBottom <= tree.scrollTop + tree.clientHeight;
    if (centerVertically || !verticallyVisible) {
      const nextScrollTop = centerPlanMapScroll({
        index: selectedVisibleIndex,
        itemCount: derived.visibleItems.length,
        rowHeight,
        viewportHeight: tree.clientHeight,
      });
      if (Math.abs(nextScrollTop - tree.scrollTop) >= 1) {
        tree.scrollTop = nextScrollTop;
        setScrollTop(nextScrollTop);
      }
    }

    const selectedNode = tree.querySelector<HTMLElement>(
      `[data-plan-node-index="${selectedVisibleIndex}"]`,
    );
    if (!selectedNode) return;
    const treeBounds = tree.getBoundingClientRect();
    const nodeBounds = selectedNode.getBoundingClientRect();
    const nodeLeft = tree.scrollLeft + nodeBounds.left - treeBounds.left;
    const nextScrollLeft = revealPlanMapNodeScrollLeft({
      scrollLeft: tree.scrollLeft,
      viewportWidth: tree.clientWidth,
      contentWidth: tree.scrollWidth,
      nodeLeft,
      nodeWidth: nodeBounds.width,
    });
    if (Math.abs(nextScrollLeft - tree.scrollLeft) >= 1) {
      tree.scrollLeft = nextScrollLeft;
    }
  // Layout inputs deliberately trigger one remeasurement; scroll offsets do not.
  }, [
    compiled.foldable,
    derived.contentWidth,
    derived.visibleItems.length,
    rowHeight,
    scale,
    selectedNodeId,
    selectedVisibleDepth,
    selectedVisibleIndex,
    viewport.height,
    viewport.width,
  ]);

  useEffect(() => {
    const tree = treeRef.current;
    if (!tree) return;
    const updateViewport = () => {
      setViewport({ width: tree.clientWidth, height: tree.clientHeight });
    };
    updateViewport();
    const observer = new ResizeObserver(updateViewport);
    observer.observe(tree);
    return () => observer.disconnect();
  }, []);

  useEffect(() => () => {
    if (scrollFrameRef.current !== null) {
      window.cancelAnimationFrame(scrollFrameRef.current);
    }
  }, []);

  useEffect(() => {
    if (!fitWidth || viewport.width <= 0) return;
    setScale(roundScale(calculateFitWidthScale({
      contentWidth: derived.contentWidth,
      viewportWidth: viewport.width,
      padding: 16,
      minimum: MAP_MINIMUM_SCALE,
      maximum: 1,
    })));
  }, [derived.contentWidth, fitWidth, viewport.width]);

  useEffect(() => {
    setActiveResultIndex((current) => {
      if (derived.matchIds.length === 0) return -1;
      const selectedResultIndex = selectedNodeId
        ? derived.matchIds.indexOf(selectedNodeId)
        : -1;
      if (selectedResultIndex >= 0) return selectedResultIndex;
      return current >= 0 ? Math.min(current, derived.matchIds.length - 1) : -1;
    });
  }, [derived.matchIds, selectedNodeId]);

  useEffect(() => {
    if (!compiled.foldable || !selectedNodeId) return;
    const ancestorIds = planMapAncestorIds(compiled, selectedNodeId);
    if (!ancestorIds.some((ancestorId) => collapsedNodeIds.has(ancestorId))) return;
    setCollapsedNodeIds((current) => {
      const next = new Set(current);
      ancestorIds.forEach((ancestorId) => next.delete(ancestorId));
      return next;
    });
  }, [collapsedNodeIds, compiled, selectedNodeId]);

  useEffect(() => {
    const tree = treeRef.current;
    if (!tree) return;
    if (virtualWindow.clampedScrollTop !== scrollTop) {
      tree.scrollTop = virtualWindow.clampedScrollTop;
      setScrollTop(virtualWindow.clampedScrollTop);
    }
  }, [scrollTop, virtualWindow.clampedScrollTop]);

  useEffect(() => {
    revealSelectedNodeInViewport();
  }, [revealSelectedNodeInViewport]);

  const revealNode = (nodeId: string) => {
    const item = compiled.byId.get(nodeId);
    if (!item) return;
    const ancestorIds = planMapAncestorIds(compiled, nodeId);
    if (compiled.foldable && ancestorIds.length > 0) {
      setCollapsedNodeIds((current) => {
        if (!ancestorIds.some((ancestorId) => current.has(ancestorId))) return current;
        const next = new Set(current);
        ancestorIds.forEach((ancestorId) => next.delete(ancestorId));
        return next;
      });
    }
    onSelectNode(nodeId);
  };

  const navigatePathNode = (nodeId: string) => {
    revealNode(nodeId);
    window.requestAnimationFrame(() => treeRef.current?.focus());
  };

  const moveToResult = (direction: 1 | -1) => {
    if (derived.matchIds.length === 0) return;
    const nextIndex = activeResultIndex < 0
      ? direction > 0 ? 0 : derived.matchIds.length - 1
      : (activeResultIndex + direction + derived.matchIds.length) % derived.matchIds.length;
    const nodeId = derived.matchIds[nextIndex];
    setActiveResultIndex(nextIndex);
    revealNode(nodeId);
  };

  const toggleNode = (item: CompiledPlanMapItem, force?: boolean) => {
    if (!compiled.foldable || item.childIds.length === 0) return;
    const shouldCollapse = force ?? !collapsedNodeIds.has(item.node.id);
    if (
      shouldCollapse
      && selectedNodeId
      && planMapAncestorIds(compiled, selectedNodeId).includes(item.node.id)
    ) {
      onSelectNode(item.node.id);
    }
    setCollapsedNodeIds((current) => {
      const next = new Set(current);
      if (shouldCollapse) next.add(item.node.id);
      else next.delete(item.node.id);
      return next;
    });
  };

  const collapseAll = () => {
    if (!compiled.foldable) return;
    const next = new Set(
      compiled.items.filter((item) => item.childIds.length > 0).map((item) => item.node.id),
    );
    const selectedItem = selectedNodeId ? compiled.byId.get(selectedNodeId) : null;
    const visibleAnchorId = selectedItem
      ? planMapAncestorIds(compiled, selectedItem.node.id)[0] ?? selectedItem.node.id
      : compiled.items[0]?.node.id;
    if (visibleAnchorId) onSelectNode(visibleAnchorId);
    setCollapsedNodeIds(next);
  };

  const applyScale = (nextScale: number) => {
    setFitWidth(false);
    setScale(roundScale(clamp(nextScale, MAP_MINIMUM_SCALE, MAP_MAXIMUM_SCALE)));
  };

  const selectVisibleIndex = (index: number) => {
    const item = derived.visibleItems[clamp(index, 0, derived.visibleItems.length - 1)];
    if (item) onSelectNode(item.node.id);
  };

  const queueScrollTop = (nextScrollTop: number) => {
    pendingScrollTopRef.current = nextScrollTop;
    if (scrollFrameRef.current !== null) return;
    scrollFrameRef.current = window.requestAnimationFrame(() => {
      scrollFrameRef.current = null;
      setScrollTop(pendingScrollTopRef.current);
    });
  };

  const scrollMapTo = (nextScrollTop: number) => {
    const tree = treeRef.current;
    const viewportHeight = tree?.clientHeight ?? viewport.height;
    const maximum = Math.max(
      0,
      derived.visibleItems.length * rowHeight - viewportHeight,
    );
    const next = clamp(nextScrollTop, 0, maximum);
    if (tree) tree.scrollTop = next;
    setScrollTop(next);
  };

  const returnToSelectedNode = () => {
    if (selectedVisibleIndex < 0) return;
    revealSelectedNodeInViewport(true);
    window.requestAnimationFrame(() => treeRef.current?.focus());
  };

  const handleTreeKeyDown = (event: ReactKeyboardEvent<HTMLDivElement>) => {
    if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "f") {
      event.preventDefault();
      searchRef.current?.focus();
      return;
    }
    if (event.key === "/" && !event.metaKey && !event.ctrlKey && !event.altKey) {
      event.preventDefault();
      searchRef.current?.focus();
      return;
    }
    if (derived.visibleItems.length === 0) return;
    const currentIndex = selectedVisibleIndex >= 0 ? selectedVisibleIndex : 0;
    const current = derived.visibleItems[currentIndex];
    let nextIndex: number | null = null;
    if (event.key === "ArrowUp") nextIndex = Math.max(0, currentIndex - 1);
    if (event.key === "ArrowDown") nextIndex = Math.min(derived.visibleItems.length - 1, currentIndex + 1);
    if (event.key === "Home") nextIndex = 0;
    if (event.key === "End") nextIndex = derived.visibleItems.length - 1;
    if (event.key === "PageUp") {
      nextIndex = Math.max(0, currentIndex - Math.max(1, Math.floor(viewport.height / rowHeight)));
    }
    if (event.key === "PageDown") {
      nextIndex = Math.min(
        derived.visibleItems.length - 1,
        currentIndex + Math.max(1, Math.floor(viewport.height / rowHeight)),
      );
    }
    if (event.key === "ArrowRight" && compiled.foldable && current.childIds.length > 0) {
      event.preventDefault();
      if (collapsedNodeIds.has(current.node.id)) toggleNode(current, false);
      else {
        const childIndex = derived.visibleItems.findIndex((item) => item.parentId === current.node.id);
        if (childIndex >= 0) selectVisibleIndex(childIndex);
      }
      return;
    }
    if (event.key === "ArrowLeft" && compiled.foldable) {
      event.preventDefault();
      if (current.childIds.length > 0 && !collapsedNodeIds.has(current.node.id)) {
        toggleNode(current, true);
      } else if (current.parentId) {
        const parentIndex = derived.visibleItems.findIndex((item) => item.node.id === current.parentId);
        if (parentIndex >= 0) selectVisibleIndex(parentIndex);
      }
      return;
    }
    if (event.key === "Enter" || event.key === " ") {
      event.preventDefault();
      onSelectNode(current.node.id);
      return;
    }
    if (nextIndex === null || nextIndex === currentIndex) return;
    event.preventDefault();
    selectVisibleIndex(nextIndex);
  };

  const handleNodeClick = (
    event: ReactMouseEvent<HTMLDivElement>,
    item: CompiledPlanMapItem,
  ) => {
    const collapseTarget = (event.target as HTMLElement).closest("[data-plan-collapse]");
    if (collapseTarget) toggleNode(item);
    else onSelectNode(item.node.id);
    treeRef.current?.focus();
  };

  const resultSummary = query.trim()
    ? derived.matchIds.length === 0
      ? t("plan.mapNoSearchResults")
      : activeResultIndex >= 0
        ? t("plan.mapSearchPosition", {
            current: formats.number(activeResultIndex + 1),
            total: formats.number(derived.matchIds.length),
          })
        : derived.matchIds.length === 1
          ? t("plan.mapSingleSearchResult")
          : t("plan.mapSearchResultCount", { count: formats.number(derived.matchIds.length) })
    : t("plan.mapSearchIdle");
  const visibilitySummary = t("plan.mapVisibilityStatus", {
    visible: formats.number(derived.visibleItems.length),
    total: formats.number(compiled.items.length),
  });
  const scaleSummary = t("plan.mapScaleStatus", {
    scale: formats.number(Math.round(scale * 100)),
  });
  const viewportRange = planMapViewportRange({
    itemCount: derived.visibleItems.length,
    rowHeight,
    scrollTop: virtualWindow.clampedScrollTop,
    viewportHeight: viewport.height,
  });
  const viewportSummary = viewport.height > 0 && viewportRange
    ? t("plan.mapViewportStatus", {
        start: formats.number(viewportRange.start + 1),
        end: formats.number(viewportRange.end),
      })
    : null;
  const statusSummary = [
    resultSummary,
    visibilitySummary,
    scaleSummary,
    fitWidthLimited ? t("plan.mapFitLimited") : null,
    derived.hiddenCount > 0
      ? t("plan.mapHiddenStatus", { count: formats.number(derived.hiddenCount) })
      : null,
    derived.hiddenCapturedMatchCount > 0
      ? t(
          derived.hiddenCapturedMatchCount === 1
            ? "plan.mapSingleHiddenMatchStatus"
            : "plan.mapHiddenMatchStatus",
          { count: formats.number(derived.hiddenCapturedMatchCount) },
        )
      : null,
    !compiled.foldable ? t("plan.mapFoldUnavailable") : null,
  ].filter(Boolean).join(" · ");
  const activeDescendant = selectedVisibleIndex >= 0
    ? nodeDomId(mapId, selectedVisibleIndex)
    : undefined;

  return (
    <section
      className="plan-map-module"
      style={{
        "--plan-map-content-width": `${Math.round(derived.contentWidth * scale)}px`,
      } as CSSProperties}
    >
      <div className="plan-map-controls">
        <div className="plan-map-search" role="search" aria-label={t("plan.mapSearchGroup")}>
          <SearchGlyph />
          <input
            ref={searchRef}
            type="search"
            value={query}
            placeholder={t("plan.mapSearchPlaceholder")}
            aria-label={t("plan.mapSearchAria")}
            aria-controls={treeId}
            aria-describedby={statusId}
            onChange={(event) => {
              setQuery(event.target.value);
              setActiveResultIndex(-1);
            }}
            onKeyDown={(event) => {
              if (event.key === "Enter") {
                event.preventDefault();
                moveToResult(event.shiftKey ? -1 : 1);
              }
              if (event.key === "Escape") {
                event.preventDefault();
                setQuery("");
                setActiveResultIndex(-1);
                treeRef.current?.focus();
              }
            }}
          />
          <span className="plan-map-search__count" aria-hidden="true">
            {query.trim() ? derived.matchIds.length : compiled.items.length}
          </span>
          <button
            type="button"
            disabled={derived.matchIds.length === 0}
            aria-label={t("plan.mapPreviousSearchResult")}
            title={t("plan.mapPreviousSearchResult")}
            onClick={() => moveToResult(-1)}
          >↑</button>
          <button
            type="button"
            disabled={derived.matchIds.length === 0}
            aria-label={t("plan.mapNextSearchResult")}
            title={t("plan.mapNextSearchResult")}
            onClick={() => moveToResult(1)}
          >↓</button>
        </div>

        <div className="plan-map-control-group" role="group" aria-label={t("plan.mapBranchVisibility")}>
          <button
            type="button"
            disabled={!compiled.foldable || compiled.items.every((item) => item.childIds.length === 0)}
            title={!compiled.foldable ? t("plan.mapFoldUnavailable") : t("plan.mapCollapseAll")}
            aria-label={t("plan.mapCollapseAll")}
            onClick={collapseAll}
          ><CollapseGlyph /><span>{t("plan.mapCollapseAllShort")}</span></button>
          <button
            type="button"
            disabled={!compiled.foldable || collapsedNodeIds.size === 0}
            title={!compiled.foldable ? t("plan.mapFoldUnavailable") : t("plan.mapExpandAll")}
            aria-label={t("plan.mapExpandAll")}
            onClick={() => setCollapsedNodeIds(new Set())}
          ><ExpandGlyph /><span>{t("plan.mapExpandAllShort")}</span></button>
        </div>

        <div className="plan-map-control-group plan-map-scale" role="group" aria-label={t("plan.mapScaleGroup")}>
          <button
            type="button"
            disabled={scale <= MAP_MINIMUM_SCALE}
            aria-label={t("plan.mapZoomOut")}
            title={t("plan.mapZoomOut")}
            onClick={() => applyScale(scale - MAP_SCALE_STEP)}
          >−</button>
          <button
            type="button"
            className={!fitWidth && scale === 1 ? "is-active" : ""}
            aria-label={t("plan.mapActualSizeAtScale", {
              scale: formats.number(Math.round(scale * 100)),
            })}
            title={t("plan.mapActualSize")}
            onClick={() => applyScale(1)}
          >{formats.number(Math.round(scale * 100))}%</button>
          <button
            type="button"
            disabled={scale >= MAP_MAXIMUM_SCALE}
            aria-label={t("plan.mapZoomIn")}
            title={t("plan.mapZoomIn")}
            onClick={() => applyScale(scale + MAP_SCALE_STEP)}
          >+</button>
          <button
            type="button"
            className={fitWidth ? "is-active" : ""}
            aria-pressed={fitWidth}
            aria-label={fitWidthLimited ? t("plan.mapFitLimitedToggle") : t("plan.mapFitWidth")}
            title={fitWidthLimited ? t("plan.mapFitLimited") : t("plan.mapFitWidth")}
            onClick={() => setFitWidth((current) => !current)}
          ><FitGlyph /><span>{fitWidthLimited ? t("plan.mapFitLimitedButton") : t("plan.mapFit")}</span></button>
        </div>
      </div>

      <ArtifactNodePath path={selectedPath} onNavigate={navigatePathNode} />

      <div className="plan-map-stage">
        <div
          ref={treeRef}
          id={treeId}
          className="plan-map-view"
          role={compiled.foldable ? "tree" : "listbox"}
          tabIndex={0}
          aria-label={t("plan.operatorMapAria")}
          aria-activedescendant={activeDescendant}
          aria-describedby={helpId}
          onKeyDown={handleTreeKeyDown}
          onScroll={(event) => queueScrollTop(event.currentTarget.scrollTop)}
          onFocus={(event) => {
            if (event.target === event.currentTarget && !selectedNodeId) {
              const firstNodeId = derived.visibleItems[0]?.node.id;
              if (firstNodeId) onSelectNode(firstNodeId);
            }
          }}
        >
          <div className="plan-map-view__grid" aria-hidden="true" />
          <div
            className="plan-map-view__nodes"
            style={{ height: virtualWindow.totalHeight }}
          >
            {compiled.foldable && renderedConnectors.length > 0 && (
              <svg
                className="plan-map-connectors"
                width="100%"
                height={virtualWindow.totalHeight}
                aria-hidden="true"
                style={{ height: virtualWindow.totalHeight }}
              >
                {renderedConnectors.map((connector) => {
                  const sourceX = connectorX(connector.sourceDepth, scale);
                  const targetX = connectorX(connector.targetDepth, scale);
                  const sourceY = connectorY(connector.sourceIndex, rowHeight, nodeHeight);
                  const targetY = connectorY(connector.targetIndex, rowHeight, nodeHeight);
                  return (
                    <path
                      className={`plan-map-connector ${selectedPathIdSet.has(connector.targetId) ? "is-selected-path" : ""}`}
                      d={`M ${sourceX} ${sourceY} V ${targetY} H ${targetX}`}
                      data-plan-edge={`${connector.sourceId}->${connector.targetId}`}
                      key={connector.targetId}
                    />
                  );
                })}
              </svg>
            )}
            {renderedEntries.map(({ item, index }) => {
              const selected = item.node.id === selectedNodeId;
              const selectedPath = selectedPathIdSet.has(item.node.id);
              const searchResult = matchIdSet.has(item.node.id);
              const currentSearchResult = item.node.id === activeResultId;
              const collapsed = collapsedNodeIds.has(item.node.id);
              const hasChildren = compiled.foldable && item.childIds.length > 0;
              const hiddenCapturedMatchCount = collapsed
                ? derived.hiddenCapturedMatchCountByCollapsedNodeId.get(item.node.id) ?? 0
                : 0;
              const collapsedBranchDescription = collapsed
                ? describeCollapsedPlanMapBranch(
                    item.descendantCount,
                    hiddenCapturedMatchCount,
                    compiled.completeness,
                    t,
                    formats,
                  )
                : null;
              const hiddenMatchDescription = hiddenCapturedMatchCount > 0
                ? describeHiddenPlanMapMatches(
                    hiddenCapturedMatchCount,
                    compiled.completeness,
                    t,
                    formats,
                  )
                : null;
              const metricPreview = planMapMetricPreview(item.node);
              const metricSummary = summarizePlanMapMetricPreview(
                metricPreview,
                t,
                formats,
              );
              const metricDescription = describePlanMapMetricPreview(
                metricPreview,
                t,
                formats,
              );
              return (
                <div
                  id={nodeDomId(mapId, index)}
                  className={`plan-map-node plan-node-tone--${dataFusionPresentationTone(item.node.nativeKind)} ${selected ? "is-selected" : ""} ${selectedPath ? "is-selected-path" : ""} ${searchResult ? "is-search-result" : ""} ${currentSearchResult ? "is-current-search-result" : ""}`}
                  role={compiled.foldable ? "treeitem" : "option"}
                  aria-selected={selected}
                  aria-level={compiled.foldable ? item.depth + 1 : undefined}
                  aria-posinset={compiled.foldable ? item.positionInSet : undefined}
                  aria-setsize={compiled.foldable ? item.setSize : undefined}
                  aria-expanded={hasChildren ? !collapsed : undefined}
                  aria-label={`${item.node.nativeKind} · ${item.node.nativeLabel}. ${metricSummary}${metricSummary.endsWith(".") ? "" : "."}${collapsedBranchDescription ? ` ${collapsedBranchDescription}` : ""}`}
                  data-plan-node-index={index}
                  data-plan-collapsed-descendants={collapsed ? item.descendantCount : undefined}
                  data-plan-collapsed-matches={hiddenCapturedMatchCount || undefined}
                  key={item.node.id}
                  onClick={(event) => handleNodeClick(event, item)}
                  style={{
                    "--plan-indent": `${compiled.foldable ? Math.round(item.depth * MAP_INDENT * scale) : 0}px`,
                    "--plan-node-max-width": `${Math.round(540 * scale)}px`,
                    height: nodeHeight,
                    transform: `translateY(${index * rowHeight}px)`,
                  } as CSSProperties}
                >
                  <span className="plan-map-node__rail" aria-hidden="true"><i /></span>
                  <span
                    className={`plan-map-node__disclosure ${hasChildren ? "is-branch" : "is-leaf"}`}
                    data-plan-collapse={hasChildren ? "true" : undefined}
                    title={hasChildren
                      ? collapsed
                        ? `${t("plan.mapExpandNode", { operator: item.node.nativeKind })} ${collapsedBranchDescription}`
                        : t("plan.mapCollapseNode", { operator: item.node.nativeKind })
                      : undefined}
                    aria-hidden="true"
                  >
                    {hasChildren ? collapsed ? "›" : "⌄" : "·"}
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
                      <small title={item.node.nativeLabel}>{item.node.nativeLabel}</small>
                      {hiddenCapturedMatchCount > 0 && (
                        <em
                          title={hiddenMatchDescription ?? undefined}
                          aria-hidden="true"
                        >
                          {t(
                            compiled.completeness === "truncated"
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
            })}
          </div>
        </div>
        <PlanMapOverviewRail
          treeId={treeId}
          itemCount={derived.visibleItems.length}
          matchIndexes={visibleMatchIndexes}
          selectedIndex={selectedVisibleIndex}
          rowHeight={rowHeight}
          viewportHeight={viewport.height}
          scrollTop={virtualWindow.clampedScrollTop}
          onScrollTo={scrollMapTo}
          onReturnToSelection={returnToSelectedNode}
        />
      </div>

      <output id={statusId} className="plan-map-status" aria-live="polite" aria-atomic="true">
        <span>{statusSummary}</span>
        {viewportSummary && <span aria-hidden="true"> · {viewportSummary}</span>}
      </output>
      <span id={helpId} className="visually-hidden">
        {t(compiled.foldable ? "plan.mapKeyboardHelp" : "plan.mapListKeyboardHelp")}
      </span>
    </section>
  );
}

function PlanMapOverviewRail({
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
          {selectedDirection === "above" ? "↑" : "↓"}
        </button>
      )}
    </div>
  );
}

function ArtifactNodePath({
  path,
  onNavigate,
}: {
  path: PlanMapSelectedPath;
  onNavigate(nodeId: string): void;
}) {
  const { formats, t } = useI18n();
  const pathNavigationRef = useRef<HTMLElement | null>(null);
  const currentNodeRef = useRef<HTMLSpanElement | null>(null);

  useEffect(() => {
    if (path.kind !== "capturedPath") return;
    const currentNode = currentNodeRef.current;
    const navigation = pathNavigationRef.current;
    if (!currentNode || !navigation) return;
    const revealCurrentNode = () => currentNode.scrollIntoView({
      block: "nearest",
      inline: "nearest",
    });
    revealCurrentNode();
    const observer = new ResizeObserver(revealCurrentNode);
    observer.observe(navigation);
    return () => observer.disconnect();
  }, [path]);

  if (path.kind === "none") {
    return (
      <div className="plan-map-path" data-plan-map-path="none">
        <span className="plan-map-path__meta">
          <strong className="plan-map-path__title">{t("plan.mapPathTitle")}</strong>
        </span>
        <span className="plan-map-path__message">{t("plan.mapPathNoSelection")}</span>
      </div>
    );
  }

  if (path.kind === "unavailable") {
    return (
      <div className="plan-map-path is-unavailable" data-plan-map-path="unavailable">
        <span className="plan-map-path__meta">
          <strong className="plan-map-path__title">{t("plan.mapPathTitle")}</strong>
        </span>
        <span className="plan-map-path__message">{t("plan.mapPathUnavailable")}</span>
      </div>
    );
  }

  return (
    <div className="plan-map-path" data-plan-map-path="capturedPath">
      <span className="plan-map-path__meta">
        <strong className="plan-map-path__title">{t("plan.mapPathTitle")}</strong>
        <span
          className={`plan-map-path__completeness is-${path.completeness}`}
          data-plan-path-completeness={path.completeness}
          aria-label={path.completeness === "truncated"
            ? t("plan.mapPathTruncated")
            : t("plan.complete")}
          title={path.completeness === "truncated" ? t("plan.mapPathTruncated") : undefined}
        >
          {t(path.completeness === "complete" ? "plan.complete" : "plan.truncated")}
        </span>
      </span>
      <nav
        ref={pathNavigationRef}
        className="plan-map-path__nav"
        aria-label={t("plan.mapPathAria")}
      >
        <ol>
          {path.tokens.map((token, index) => token.kind === "gap" ? (
            <li className="plan-map-path__gap" key={`gap-${index}`}>
              <span
                data-plan-path-gap={token.omittedCount}
                aria-label={t("plan.mapPathOmitted", {
                  count: formats.number(token.omittedCount),
                })}
              >
                … +{formats.number(token.omittedCount)}
              </span>
            </li>
          ) : (
            <li key={token.nodeId}>
              {token.current ? (
                <span
                  ref={currentNodeRef}
                  className="plan-map-path__node is-current"
                  aria-current="location"
                  aria-label={t("plan.mapPathCurrent", {
                    operator: token.nativeKind,
                    label: token.nativeLabel,
                    current: formats.number(token.position),
                    total: formats.number(path.totalCount),
                  })}
                  data-plan-path-node={token.nodeId}
                  data-plan-path-current="true"
                  title={`${token.nativeKind} · ${token.nativeLabel}`}
                >
                  {token.nativeKind}
                </span>
              ) : (
                <button
                  type="button"
                  className="plan-map-path__node"
                  aria-label={t("plan.mapPathNavigate", {
                    operator: token.nativeKind,
                    label: token.nativeLabel,
                    current: formats.number(token.position),
                    total: formats.number(path.totalCount),
                  })}
                  data-plan-path-node={token.nodeId}
                  title={`${token.nativeKind} · ${token.nativeLabel}`}
                  onClick={() => onNavigate(token.nodeId)}
                >
                  {token.nativeKind}
                </button>
              )}
            </li>
          ))}
        </ol>
      </nav>
    </div>
  );
}

function PlanMapMetricObservation({
  preview,
  description,
}: {
  preview: PlanMapMetricPreview;
  description: string;
}) {
  const { formats, t } = useI18n();
  if (preview.kind === "none") {
    return (
      <span className="plan-map-node__metric" aria-hidden="true">
        <small className="plan-map-node__metric-empty">{t("plan.noNodeMetrics")}</small>
      </span>
    );
  }

  const { metric } = preview;
  const partitionEvidence = metric.partition === undefined
    ? null
    : t("plan.partition", { partition: metric.partition });
  const scopeEvidence = partitionEvidence
    ? `${metric.scope} · ${partitionEvidence}`
    : metric.scope;
  const additionalObservationCount = preview.observationCount - 1 - (preview.outputRows ? 1 : 0);
  const labels = metric.labels.map((label) => `${label.name}=${label.value}`).join(" · ");
  const outputRowsMetric = preview.outputRows?.metric ?? null;
  const displayMetric = formatPlanMetricDisplayValue(metric);

  return (
    <span
      className="plan-map-node__metric"
      aria-hidden="true"
      title={description}
      data-plan-metric-preview="captured-observation"
      data-plan-metric-value={metric.value}
      data-plan-metric-unit={metric.unit}
      data-plan-metric-mode={metric.mode}
      data-plan-metric-scope={metric.scope}
      data-plan-metric-aggregation={metric.aggregation}
      data-plan-metric-partition={metric.partition}
      data-plan-metric-labels={labels || undefined}
      data-plan-metric-observation-index={preview.observationIndex}
      data-plan-metric-observation-count={preview.observationCount}
      data-plan-output-rows-value={outputRowsMetric?.value}
      data-plan-output-rows-unit={outputRowsMetric?.unit}
      data-plan-output-rows-observation-index={preview.outputRows?.observationIndex}
    >
      <strong className="plan-map-node__metric-value">
        <code title={`${metric.value} ${metric.unit}`}>{displayMetric.value}</code>
        <small>{displayMetric.unit}</small>
      </strong>
      <span className="plan-map-node__metric-context">
        <small>{metric.name}</small>
        <code>{scopeEvidence}</code>
        {outputRowsMetric && (
          <strong className="plan-map-node__output-rows" title={`${outputRowsMetric.name}: ${outputRowsMetric.value} ${outputRowsMetric.unit}`}>
            <small>{outputRowsMetric.name}</small>
            <code>{formatPlanMetricExactValue(outputRowsMetric.value)}</code>
            <small>{outputRowsMetric.unit}</small>
          </strong>
        )}
        {additionalObservationCount > 0 && (
          <em>{t("plan.mapMetricAdditionalShort", {
            count: formats.number(additionalObservationCount),
          })}</em>
        )}
      </span>
    </span>
  );
}

function describePlanMapMetricPreview(
  preview: PlanMapMetricPreview,
  t: ReturnType<typeof useI18n>["t"],
  formats: ReturnType<typeof useI18n>["formats"],
) {
  if (preview.kind === "none") return t("plan.noNodeMetrics");
  const primary = describePlanMapMetricObservation(
    preview.metric,
    preview.observationIndex,
    preview.observationCount,
    t,
    formats,
  );
  if (!preview.outputRows) return primary;
  return `${primary} ${describePlanMapMetricObservation(
    preview.outputRows.metric,
    preview.outputRows.observationIndex,
    preview.observationCount,
    t,
    formats,
  )}`;
}

function describePlanMapMetricObservation(
  metric: Extract<PlanMapMetricPreview, { kind: "capturedObservation" }>["metric"],
  observationIndex: number,
  observationCount: number,
  t: ReturnType<typeof useI18n>["t"],
  formats: ReturnType<typeof useI18n>["formats"],
) {
  const partitionEvidence = metric.partition === undefined
    ? null
    : t("plan.partition", { partition: metric.partition });
  const scopeEvidence = partitionEvidence
    ? `${metric.scope} · ${partitionEvidence}`
    : metric.scope;
  const labels = metric.labels.map((label) => `${label.name}=${label.value}`).join(" · ");
  return t("plan.mapMetricPreviewTitle", {
    current: formats.number(observationIndex + 1),
    total: formats.number(observationCount),
    metric: metric.name,
    value: metric.value,
    unit: metric.unit,
    mode: metric.mode,
    scope: scopeEvidence,
    aggregation: metric.aggregation,
    labels: labels || t("plan.profileNoLabels"),
  });
}

function summarizePlanMapMetricPreview(
  preview: PlanMapMetricPreview,
  t: ReturnType<typeof useI18n>["t"],
  formats: ReturnType<typeof useI18n>["formats"],
) {
  if (preview.kind === "none") return t("plan.noNodeMetrics");
  const primary = summarizePlanMapMetricObservation(
    preview.metric,
    preview.observationIndex,
    preview.observationCount,
    t,
    formats,
  );
  if (!preview.outputRows) return primary;
  return `${primary} ${summarizePlanMapMetricObservation(
    preview.outputRows.metric,
    preview.outputRows.observationIndex,
    preview.observationCount,
    t,
    formats,
  )}`;
}

function summarizePlanMapMetricObservation(
  metric: Extract<PlanMapMetricPreview, { kind: "capturedObservation" }>["metric"],
  observationIndex: number,
  observationCount: number,
  t: ReturnType<typeof useI18n>["t"],
  formats: ReturnType<typeof useI18n>["formats"],
) {
  const partitionEvidence = metric.partition === undefined
    ? null
    : t("plan.partition", { partition: metric.partition });
  const scopeEvidence = partitionEvidence
    ? `${metric.scope} · ${partitionEvidence}`
    : metric.scope;
  return t("plan.mapMetricPreviewAria", {
    current: formats.number(observationIndex + 1),
    total: formats.number(observationCount),
    metric: metric.name,
    value: metric.value,
    unit: metric.unit,
    scope: scopeEvidence,
  });
}

function describeCollapsedPlanMapBranch(
  descendantCount: number,
  hiddenCapturedMatchCount: number,
  completeness: PlanCompleteness,
  t: ReturnType<typeof useI18n>["t"],
  formats: ReturnType<typeof useI18n>["formats"],
) {
  const branchDescription = t(
    completeness === "truncated"
      ? "plan.mapCollapsedBranchTruncated"
      : "plan.mapCollapsedBranchComplete",
    { count: formats.number(descendantCount) },
  );
  if (hiddenCapturedMatchCount === 0) return branchDescription;
  return `${branchDescription} ${t("plan.mapHiddenMatchesInsideBranch", {
    count: formats.number(hiddenCapturedMatchCount),
  })}`;
}

function describeHiddenPlanMapMatches(
  hiddenCapturedMatchCount: number,
  completeness: PlanCompleteness,
  t: ReturnType<typeof useI18n>["t"],
  formats: ReturnType<typeof useI18n>["formats"],
) {
  return t(
    completeness === "truncated"
      ? "plan.mapHiddenMatchesInTruncatedBranch"
      : "plan.mapHiddenMatchesInCompleteBranch",
    { count: formats.number(hiddenCapturedMatchCount) },
  );
}

function planMapViewportRange({
  itemCount,
  rowHeight,
  scrollTop,
  viewportHeight,
}: {
  itemCount: number;
  rowHeight: number;
  scrollTop: number;
  viewportHeight: number;
}) {
  if (itemCount <= 0) return null;
  const safeRowHeight = Math.max(1, rowHeight);
  const maximumScrollTop = Math.max(0, itemCount * safeRowHeight - viewportHeight);
  const safeScrollTop = clamp(scrollTop, 0, maximumScrollTop);
  const start = clamp(Math.floor(safeScrollTop / safeRowHeight), 0, itemCount - 1);
  const end = clamp(
    Math.max(start + 1, Math.ceil((safeScrollTop + viewportHeight) / safeRowHeight)),
    start + 1,
    itemCount,
  );
  return { start, end };
}

function nodeDomId(mapId: string, index: number) {
  return `${mapId}-node-${index}`;
}

function connectorX(depth: number, scale: number) {
  return 30 + Math.round(depth * MAP_INDENT * scale);
}

function connectorY(index: number, rowHeight: number, nodeHeight: number) {
  return index * rowHeight + 3 + Math.round(nodeHeight / 2);
}

function roundScale(value: number) {
  return Math.round(value * 100) / 100;
}

function clamp(value: number, minimum: number, maximum: number) {
  return Math.min(maximum, Math.max(minimum, value));
}

function SearchGlyph() {
  return <svg viewBox="0 0 16 16" aria-hidden="true"><circle cx="7" cy="7" r="4" /><path d="m10 10 3 3" /></svg>;
}

function CollapseGlyph() {
  return <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M3 5h10M5 8h6M7 11h2" /></svg>;
}

function ExpandGlyph() {
  return <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M7 3h2v10H7zM3 7h10v2H3z" /></svg>;
}

function FitGlyph() {
  return <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M6 3H3v3M10 3h3v3M6 13H3v-3M10 13h3v-3" /></svg>;
}

function OperatorGlyph() {
  return (
    <svg viewBox="0 0 16 16" aria-hidden="true">
      <rect x="2.5" y="3" width="11" height="10" rx="2" />
      <path d="M5 6h6M5 9h4" />
    </svg>
  );
}
