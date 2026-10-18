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
} from "react";
import { useI18n } from "../../i18n";
import { clamp } from "../../shared/math";
import type { PlanProjection } from "../../types";
import type { RunMetricsIndex } from "../../workbench/runMetrics";
import { ArtifactNodePath } from "./ArtifactNodePath";
import { PlanMapConnectors } from "./PlanMapConnectors";
import { PlanMapControls } from "./PlanMapControls";
import { PlanMapNode } from "./PlanMapNode";
import { PlanMapOverviewRail } from "./PlanMapOverviewRail";
import {
  compilePlanMap,
  derivePlanMap,
  planMapAncestorIds,
  planMapSelectedPath,
  type CompiledPlanMapItem,
} from "./planMapModel";
import {
  nodeDomId,
  planMapViewportRange,
} from "./planMapViewGeometry";
import { usePlanMapViewport } from "./usePlanMapViewport";

interface PlanMapViewProps {
  projection: PlanProjection;
  /** The Run's metrics its Operator Instances' cards read; `null` for a phase that reads none. */
  metrics?: RunMetricsIndex | null;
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
  metrics = null,
  selectedNodeId,
  onSelectNode,
}: PlanMapViewProps) {
  const { formats, t } = useI18n();
  const mapId = useId().replaceAll(":", "");
  const treeId = `${mapId}-tree`;
  const statusId = `${mapId}-status`;
  const helpId = `${mapId}-help`;
  const compiled = useMemo(() => compilePlanMap(projection, metrics), [projection, metrics]);
  const [query, setQuery] = useState("");
  const [collapsedNodeIds, setCollapsedNodeIds] = useState<Set<string>>(() => new Set());
  const [activeResultIndex, setActiveResultIndex] = useState(-1);
  const searchRef = useRef<HTMLInputElement | null>(null);
  const selectedNodeIdRef = useRef(selectedNodeId);
  selectedNodeIdRef.current = selectedNodeId;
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
  const selectedVisibleIndex = derived.visibleItems.findIndex(
    (item) => item.node.id === selectedNodeId,
  );
  const selectedVisibleDepth = selectedVisibleIndex >= 0
    ? derived.visibleItems[selectedVisibleIndex]?.depth ?? -1
    : -1;
  const {
    treeRef,
    scale,
    fitWidth,
    fitWidthLimited,
    viewport,
    rowHeight,
    nodeHeight,
    virtualWindow,
    applyScale,
    toggleFitWidth,
    queueScrollTop,
    scrollMapTo,
    revealSelectedNodeInViewport,
  } = usePlanMapViewport({
    contentWidth: derived.contentWidth,
    itemCount: derived.visibleItems.length,
    selectedNodeId,
    selectedIndex: selectedVisibleIndex,
    selectedDepth: selectedVisibleDepth,
    foldable: compiled.foldable,
  });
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

  const toggleNode = useCallback((item: CompiledPlanMapItem, force?: boolean) => {
    if (!compiled.foldable || item.childIds.length === 0) return;
    const shouldCollapse = force ?? !collapsedNodeIds.has(item.node.id);
    const currentSelectedNodeId = selectedNodeIdRef.current;
    if (
      shouldCollapse
      && currentSelectedNodeId
      && planMapAncestorIds(compiled, currentSelectedNodeId).includes(item.node.id)
    ) {
      onSelectNode(item.node.id);
    }
    setCollapsedNodeIds((current) => {
      const next = new Set(current);
      if (shouldCollapse) next.add(item.node.id);
      else next.delete(item.node.id);
      return next;
    });
  }, [collapsedNodeIds, compiled, onSelectNode]);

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

  const selectVisibleIndex = (index: number) => {
    const item = derived.visibleItems[clamp(index, 0, derived.visibleItems.length - 1)];
    if (item) onSelectNode(item.node.id);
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

  const handleNodeClick = useCallback((
    event: ReactMouseEvent<HTMLDivElement>,
    item: CompiledPlanMapItem,
  ) => {
    const collapseTarget = (event.target as HTMLElement).closest("[data-plan-collapse]");
    if (collapseTarget) toggleNode(item);
    else onSelectNode(item.node.id);
    treeRef.current?.focus();
  }, [onSelectNode, toggleNode]);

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
      <PlanMapControls
        treeId={treeId}
        statusId={statusId}
        searchRef={searchRef}
        query={query}
        itemCount={compiled.items.length}
        matchCount={derived.matchIds.length}
        foldable={compiled.foldable}
        hasBranches={compiled.items.some((item) => item.childIds.length > 0)}
        collapsedCount={collapsedNodeIds.size}
        scale={scale}
        fitWidth={fitWidth}
        fitWidthLimited={fitWidthLimited}
        onQueryChange={(nextQuery) => {
          setQuery(nextQuery);
          setActiveResultIndex(-1);
        }}
        onMoveToResult={moveToResult}
        onCollapseAll={collapseAll}
        onExpandAll={() => setCollapsedNodeIds(new Set())}
        onApplyScale={applyScale}
        onToggleFitWidth={toggleFitWidth}
        onFocusTree={() => treeRef.current?.focus()}
      />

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
            {compiled.foldable && (
              <PlanMapConnectors
                connectors={renderedConnectors}
                selectedPathNodeIds={selectedPathIdSet}
                scale={scale}
                rowHeight={rowHeight}
                nodeHeight={nodeHeight}
                totalHeight={virtualWindow.totalHeight}
              />
            )}
            {renderedEntries.map(({ item, index }) => {
              const selected = item.node.id === selectedNodeId;
              const selectedPath = selectedPathIdSet.has(item.node.id);
              const searchResult = matchIdSet.has(item.node.id);
              const currentSearchResult = item.node.id === activeResultId;
              const collapsed = collapsedNodeIds.has(item.node.id);
              const hiddenCapturedMatchCount = collapsed
                ? derived.hiddenCapturedMatchCountByCollapsedNodeId.get(item.node.id) ?? 0
                : 0;
              return (
                <PlanMapNode
                  key={item.node.id}
                  mapId={mapId}
                  item={item}
                  index={index}
                  completeness={compiled.completeness}
                  foldable={compiled.foldable}
                  selected={selected}
                  selectedPath={selectedPath}
                  searchResult={searchResult}
                  currentSearchResult={currentSearchResult}
                  collapsed={collapsed}
                  hiddenCapturedMatchCount={hiddenCapturedMatchCount}
                  scale={scale}
                  rowHeight={rowHeight}
                  nodeHeight={nodeHeight}
                  onClick={handleNodeClick}
                />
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

      {/* A narrow Map ellipsizes the summary; its hover keeps the whole. */}
      <output id={statusId} className="plan-map-status" aria-live="polite" aria-atomic="true"
        title={viewportSummary ? `${statusSummary} · ${viewportSummary}` : statusSummary}>
        <span>{statusSummary}</span>
        {viewportSummary && <span aria-hidden="true"> · {viewportSummary}</span>}
      </output>
      <span id={helpId} className="visually-hidden">
        {t(compiled.foldable ? "plan.mapKeyboardHelp" : "plan.mapListKeyboardHelp")}
      </span>
    </section>
  );
}
