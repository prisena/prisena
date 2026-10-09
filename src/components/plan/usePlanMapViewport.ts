import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { clamp } from "../../shared/math";
import {
  usePresentationInteger,
  usePresentationSwitch,
} from "../../shared/presentationMemory";
import { useObservedSize } from "../../shared/useObservedSize";
import { WORKBENCH_PRESENTATION } from "../../workbenchState";
import {
  calculateFitWidthScale,
  calculatePlanMapWindow,
  centerPlanMapScroll,
  revealPlanMapNodeScrollLeft,
} from "./planMapModel";
import {
  PLAN_MAP_BASE_NODE_HEIGHT,
  PLAN_MAP_BASE_ROW_HEIGHT,
  PLAN_MAP_MAXIMUM_SCALE,
  PLAN_MAP_MINIMUM_SCALE,
  PLAN_MAP_OVERSCAN,
  roundScale,
} from "./planMapViewGeometry";

const PLAN_MAP_ZOOM_PERCENT_BOUNDS = {
  minimum: Math.round(PLAN_MAP_MINIMUM_SCALE * 100),
  maximum: Math.round(PLAN_MAP_MAXIMUM_SCALE * 100),
} as const;

export function usePlanMapViewport({
  contentWidth,
  itemCount,
  selectedNodeId,
  selectedIndex,
  selectedDepth,
  foldable,
}: {
  contentWidth: number;
  itemCount: number;
  selectedNodeId: string | null;
  selectedIndex: number;
  selectedDepth: number;
  foldable: boolean;
}) {
  // The reader's zoom and Fit width are remembered across maps and restarts
  // (ADR-0173); the scale Fit width computes is this map's own.
  const [zoomPercent, setZoomPercent] = usePresentationInteger(
    WORKBENCH_PRESENTATION,
    "plan-map.zoom",
    PLAN_MAP_ZOOM_PERCENT_BOUNDS,
    100,
  );
  const [fitWidth, setFitWidth] = usePresentationSwitch(
    WORKBENCH_PRESENTATION,
    "plan-map.fit-width",
    false,
  );
  const [fittedScale, setFittedScale] = useState(1);
  const scale = fitWidth ? fittedScale : zoomPercent / 100;
  const [scrollTop, setScrollTop] = useState(0);
  const treeRef = useRef<HTMLDivElement | null>(null);
  const viewport = useObservedSize(treeRef);
  const scrollFrameRef = useRef<number | null>(null);
  const pendingScrollTopRef = useRef(0);
  const rowHeight = Math.round(PLAN_MAP_BASE_ROW_HEIGHT * scale);
  const nodeHeight = Math.round(PLAN_MAP_BASE_NODE_HEIGHT * scale);
  const fitWidthLimited = fitWidth
    && viewport.width > 0
    && Math.round(contentWidth * scale) > Math.max(1, viewport.width - 16);
  const virtualWindow = useMemo(
    () => calculatePlanMapWindow({
      itemCount,
      scrollTop,
      viewportHeight: viewport.height,
      rowHeight,
      overscan: PLAN_MAP_OVERSCAN,
    }),
    [itemCount, rowHeight, scrollTop, viewport.height],
  );

  const revealSelectedNodeInViewport = useCallback((centerVertically = false) => {
    const tree = treeRef.current;
    if (!tree || selectedIndex < 0) return;

    const nodeTop = selectedIndex * rowHeight;
    const nodeBottom = nodeTop + rowHeight;
    const verticallyVisible = nodeTop >= tree.scrollTop
      && nodeBottom <= tree.scrollTop + tree.clientHeight;
    if (centerVertically || !verticallyVisible) {
      const nextScrollTop = centerPlanMapScroll({
        index: selectedIndex,
        itemCount,
        rowHeight,
        viewportHeight: tree.clientHeight,
      });
      if (Math.abs(nextScrollTop - tree.scrollTop) >= 1) {
        tree.scrollTop = nextScrollTop;
        setScrollTop(nextScrollTop);
      }
    }

    const selectedNode = tree.querySelector<HTMLElement>(
      `[data-plan-node-index="${selectedIndex}"]`,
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
    contentWidth,
    foldable,
    itemCount,
    rowHeight,
    scale,
    selectedDepth,
    selectedIndex,
    selectedNodeId,
    viewport.height,
    viewport.width,
  ]);

  useEffect(() => () => {
    if (scrollFrameRef.current !== null) {
      window.cancelAnimationFrame(scrollFrameRef.current);
    }
  }, []);

  useEffect(() => {
    if (!fitWidth || viewport.width <= 0) return;
    setFittedScale(roundScale(calculateFitWidthScale({
      contentWidth,
      viewportWidth: viewport.width,
      padding: 16,
      minimum: PLAN_MAP_MINIMUM_SCALE,
      maximum: 1,
    })));
  }, [contentWidth, fitWidth, viewport.width]);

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

  const applyScale = useCallback((nextScale: number) => {
    setFitWidth(false);
    setZoomPercent(Math.round(roundScale(clamp(
      nextScale,
      PLAN_MAP_MINIMUM_SCALE,
      PLAN_MAP_MAXIMUM_SCALE,
    )) * 100));
  }, [setFitWidth, setZoomPercent]);

  const toggleFitWidth = useCallback(() => {
    setFitWidth(!fitWidth);
  }, [fitWidth, setFitWidth]);

  const queueScrollTop = useCallback((nextScrollTop: number) => {
    pendingScrollTopRef.current = nextScrollTop;
    if (scrollFrameRef.current !== null) return;
    scrollFrameRef.current = window.requestAnimationFrame(() => {
      scrollFrameRef.current = null;
      setScrollTop(pendingScrollTopRef.current);
    });
  }, []);

  const scrollMapTo = useCallback((nextScrollTop: number) => {
    const tree = treeRef.current;
    const viewportHeight = tree?.clientHeight ?? viewport.height;
    const maximum = Math.max(0, itemCount * rowHeight - viewportHeight);
    const next = clamp(nextScrollTop, 0, maximum);
    if (tree) tree.scrollTop = next;
    setScrollTop(next);
  }, [itemCount, rowHeight, viewport.height]);

  return {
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
  };
}
