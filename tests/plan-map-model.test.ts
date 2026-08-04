import { describe, expect, test } from "bun:test";
import type {
  PlanProjection,
  PlanProjectionEdge,
  PlanProjectionNode,
  RunMetric,
} from "../src/types";
import {
  calculateFitWidthScale,
  calculatePlanMapWindow,
  centerPlanMapScroll,
  compilePlanMap,
  derivePlanMap,
  derivePlanMapOverview,
  formatPlanMetricDisplayValue,
  formatPlanMetricExactValue,
  planMapAncestorIds,
  planMapMetricPreview,
  planMapSelectedPath,
  revealPlanMapNodeScrollLeft,
} from "../src/components/plan/planMapModel";

describe("Plan Map model", () => {
  test("does not invent a metric preview when no observation was captured", () => {
    expect(planMapMetricPreview(node("empty"))).toEqual({
      kind: "none",
      observationCount: 0,
    });
  });

  test("preserves exact metric evidence beyond JavaScript's safe integer range", () => {
    const captured = metric({
      name: "output_rows",
      value: "9007199254740993",
      unit: "rows",
      scope: "operatorPartition",
      partition: 0,
      labels: [
        { name: "stage", value: "input" },
        { name: "stage", value: "output" },
      ],
    });
    const preview = planMapMetricPreview({ metrics: [captured] });

    expect(preview.kind).toBe("capturedObservation");
    if (preview.kind !== "capturedObservation") {
      throw new Error("expected a captured metric observation");
    }
    expect(preview.metric).toBe(captured);
    expect(preview.metric).toMatchObject({
      value: "9007199254740993",
      scope: "operatorPartition",
      partition: 0,
      labels: [
        { name: "stage", value: "input" },
        { name: "stage", value: "output" },
      ],
    });
    expect(preview).toMatchObject({ observationIndex: 0, observationCount: 1 });
    expect(formatPlanMetricExactValue(captured.value)).toBe("9,007,199,254,740,993");
    expect(formatPlanMetricExactValue("-12400000.50")).toBe("-12,400,000.50");
    expect(formatPlanMetricExactValue("native:ready/unknown")).toBe("native:ready/unknown");
    expect(formatPlanMetricDisplayValue({ value: "3800000", unit: "nanoseconds" })).toEqual({ value: "3.8", unit: "ms" });
    expect(formatPlanMetricDisplayValue({ value: "42", unit: "nanoseconds" })).toEqual({ value: "0.000042", unit: "ms" });
    expect(formatPlanMetricDisplayValue({ value: "not-reported", unit: "nanoseconds" })).toEqual({ value: "not-reported", unit: "nanoseconds" });
  });

  test("keeps the existing unit preference and capture-order tie break", () => {
    const metrics = [
      metric({ name: "ratio", value: "0.125", unit: "ratio" }),
      metric({ name: "output_rows", value: "8", unit: "rows" }),
      metric({ name: "bytes", value: "16", unit: "bytes" }),
      metric({ name: "elapsed", value: "not-reported", unit: "nanoseconds" }),
      metric({ name: "elapsed", value: "42", unit: "nanoseconds" }),
    ];

    const preview = planMapMetricPreview({ metrics });
    expect(preview).toMatchObject({
      kind: "capturedObservation",
      metric: metrics[3],
      observationIndex: 3,
      observationCount: 5,
      outputRows: { metric: metrics[1], observationIndex: 1 },
    });
    expect(planMapMetricPreview({ metrics: metrics.slice(0, 3) })).toMatchObject({
      metric: metrics[2],
      observationIndex: 2,
      outputRows: { metric: metrics[1], observationIndex: 1 },
    });
    expect(planMapMetricPreview({ metrics: metrics.slice(0, 2) })).toMatchObject({
      metric: metrics[1],
      observationIndex: 1,
      outputRows: null,
    });
  });

  test("does not merge same-name observations with different qualifiers", () => {
    const first = metric({
      name: "output_rows",
      value: "3",
      unit: "rows",
      scope: "operatorPartition",
      partition: 3,
      labels: [{ name: "stage", value: "left" }],
    });
    const second = metric({
      name: "output_rows",
      value: "7",
      unit: "rows",
      scope: "operatorPartition",
      partition: 7,
      labels: [{ name: "stage", value: "right" }],
    });

    const preview = planMapMetricPreview({ metrics: [first, second] });
    expect(preview).toMatchObject({
      kind: "capturedObservation",
      metric: first,
      observationIndex: 0,
      observationCount: 2,
    });
  });

  test("falls back to the first captured native observation without parsing it", () => {
    const first = metric({
      name: "engine_state",
      value: "native:ready/unknown",
      unit: "native",
    });
    const preview = planMapMetricPreview({
      metrics: [
        first,
        metric({ name: "ratio", value: "1.25e-3", unit: "ratio" }),
        metric({ name: "count", value: "12", unit: "count" }),
      ],
    });

    expect(preview).toMatchObject({
      kind: "capturedObservation",
      metric: first,
      observationIndex: 0,
      observationCount: 3,
    });
  });

  test("compiles tree ancestry, sibling metadata, and descendant counts", () => {
    const map = compilePlanMap(projection(
      [node("root"), node("left"), node("leaf"), node("right")],
      [edge("root", "left"), edge("root", "right"), edge("left", "leaf")],
      ["root"],
    ));

    expect(map).toMatchObject({
      artifactId: "artifact:test",
      completeness: "complete",
    });
    expect(map.foldable).toBe(true);
    expect(map.items.map((item) => item.node.id)).toEqual(["root", "left", "leaf", "right"]);
    expect(map.byId.get("root")?.childIds).toEqual(["left", "right"]);
    expect(planMapAncestorIds(map, "left")).toEqual(["root"]);
    expect(planMapAncestorIds(map, "leaf")).toEqual(["root", "left"]);
    expect(map.byId.get("root")?.descendantCount).toBe(3);
    expect(map.byId.get("left")?.descendantCount).toBe(1);
    expect(map.byId.get("left")?.positionInSet).toBe(1);
    expect(map.byId.get("right")?.positionInSet).toBe(2);
    expect(map.byId.get("right")?.setSize).toBe(2);
    expect(derivePlanMap(map, new Set(), "").connectors.map((connector) => (
      `${connector.sourceId}->${connector.targetId}`
    ))).toEqual(["root->left", "left->leaf", "root->right"]);
  });

  test("derives the selected path only inside its captured Artifact", () => {
    const map = compilePlanMap(projection(
      [node("root"), node("left"), node("leaf"), node("right")],
      [edge("root", "left"), edge("root", "right"), edge("left", "leaf")],
      ["root"],
      { artifactId: "artifact:logical", completeness: "truncated" },
    ));

    const path = planMapSelectedPath(map, {
      artifactId: "artifact:logical",
      nodeId: "leaf",
    });

    expect(path.kind).toBe("capturedPath");
    if (path.kind !== "capturedPath") throw new Error("expected a captured path");
    expect(path).toMatchObject({
      nodeIds: ["root", "left", "leaf"],
      totalCount: 3,
      completeness: "truncated",
    });
    expect(path.tokens.map(pathTokenSummary)).toEqual(["root", "left", "leaf"]);
    expect(path.tokens[0]).toMatchObject({
      kind: "node",
      nodeId: "root",
      nativeKind: "ProjectionExec",
      nativeLabel: "root",
      current: false,
    });
    expect(path.tokens[2]).toMatchObject({
      kind: "node",
      nodeId: "leaf",
      nativeKind: "FilterExec",
      nativeLabel: "leaf",
      current: true,
    });
  });

  test("keeps a selected path within the selected tree of a forest", () => {
    const map = compilePlanMap(projection(
      [node("root-a"), node("child-a"), node("root-b"), node("child-b")],
      [edge("root-a", "child-a"), edge("root-b", "child-b")],
      ["root-a", "root-b"],
    ));

    const path = planMapSelectedPath(map, {
      artifactId: map.artifactId,
      nodeId: "child-b",
    });

    expect(path).toMatchObject({
      kind: "capturedPath",
      nodeIds: ["root-b", "child-b"],
      totalCount: 2,
    });
  });

  test("folding hides descendants while search retains native topology", () => {
    const leaf = node("leaf", "FilterExec: keep=true");
    const map = compilePlanMap(projection(
      [node("root"), node("branch"), leaf, node("sibling")],
      [edge("root", "branch"), edge("branch", "leaf"), edge("root", "sibling")],
      ["root"],
    ));

    const derived = derivePlanMap(map, new Set(["branch"]), "  KEEP=TRUE  ");

    expect(derived.visibleItems.map((item) => item.node.id)).toEqual([
      "root",
      "branch",
      "sibling",
    ]);
    expect(derived.matchIds).toEqual(["leaf"]);
    expect(derived.hiddenCount).toBe(1);
    expect(derived.hiddenCapturedMatchCount).toBe(1);
    expect([...derived.hiddenCapturedMatchCountByCollapsedNodeId]).toEqual([
      ["branch", 1],
    ]);
    expect(derived.connectors.map((connector) => (
      `${connector.sourceId}->${connector.targetId}`
    ))).toEqual(["root->branch", "root->sibling"]);
  });

  test("assigns hidden matches to the nearest visible collapsed ancestor", () => {
    const map = compilePlanMap(projection(
      [
        node("root"),
        node("outer"),
        node("inner"),
        node("leaf", "FilterExec: hidden_target"),
      ],
      [
        edge("root", "outer"),
        edge("outer", "inner"),
        edge("inner", "leaf"),
      ],
      ["root"],
    ));

    const hiddenByOuter = derivePlanMap(
      map,
      new Set(["outer", "inner"]),
      "hidden_target",
    );
    expect(hiddenByOuter.visibleItems.map((item) => item.node.id)).toEqual([
      "root",
      "outer",
    ]);
    expect(hiddenByOuter.hiddenCapturedMatchCount).toBe(1);
    expect([...hiddenByOuter.hiddenCapturedMatchCountByCollapsedNodeId]).toEqual([
      ["outer", 1],
    ]);

    const hiddenByInner = derivePlanMap(
      map,
      new Set(["inner"]),
      "hidden_target",
    );
    expect(hiddenByInner.visibleItems.map((item) => item.node.id)).toEqual([
      "root",
      "outer",
      "inner",
    ]);
    expect(hiddenByInner.hiddenCapturedMatchCount).toBe(1);
    expect([...hiddenByInner.hiddenCapturedMatchCountByCollapsedNodeId]).toEqual([
      ["inner", 1],
    ]);
  });

  test("keeps a matching collapsed node direct instead of counting it inside itself", () => {
    const map = compilePlanMap(projection(
      [node("root"), node("branch", "ProjectionExec: direct_target"), node("leaf")],
      [edge("root", "branch"), edge("branch", "leaf")],
      ["root"],
    ));

    const derived = derivePlanMap(map, new Set(["branch"]), "direct_target");

    expect(derived.matchIds).toEqual(["branch"]);
    expect(derived.visibleItems.map((item) => item.node.id)).toEqual(["root", "branch"]);
    expect(derived.hiddenCapturedMatchCount).toBe(0);
    expect([...derived.hiddenCapturedMatchCountByCollapsedNodeId]).toEqual([]);
  });

  test("keeps hidden captured match summaries independent across a forest", () => {
    const map = compilePlanMap(projection(
      [
        node("root-a"),
        node("branch-a"),
        node("leaf-a", "FilterExec: forest_target"),
        node("root-b"),
        node("branch-b"),
        node("leaf-b", "FilterExec: forest_target"),
      ],
      [
        edge("root-a", "branch-a"),
        edge("branch-a", "leaf-a"),
        edge("root-b", "branch-b"),
        edge("branch-b", "leaf-b"),
      ],
      ["root-a", "root-b"],
    ));

    const derived = derivePlanMap(
      map,
      new Set(["branch-a", "branch-b"]),
      "forest_target",
    );

    expect(derived.matchIds).toEqual(["leaf-a", "leaf-b"]);
    expect(derived.hiddenCapturedMatchCount).toBe(2);
    expect([...derived.hiddenCapturedMatchCountByCollapsedNodeId]).toEqual([
      ["branch-a", 1],
      ["branch-b", 1],
    ]);
  });

  test("fails closed for hidden-match attribution in a general graph", () => {
    const map = compilePlanMap(projection(
      [
        node("left"),
        node("right"),
        node("shared", "FilterExec: shared_target"),
      ],
      [edge("left", "shared"), edge("right", "shared")],
      ["left", "right"],
    ));

    expect(map.foldable).toBe(false);
    const derived = derivePlanMap(
      map,
      new Set(["left", "right"]),
      "shared_target",
    );
    expect(derived.matchIds).toEqual(["shared"]);
    expect(derived.hiddenCapturedMatchCount).toBe(0);
    expect([...derived.hiddenCapturedMatchCountByCollapsedNodeId]).toEqual([]);
  });

  test("does not attribute hidden matches for blank or non-searchable evidence fields", () => {
    const hiddenEvidenceNode: PlanProjectionNode = {
      ...node("leaf"),
      nativeLabel: "FilterExec: visible_label",
      attributes: [{ name: "predicate", value: "attribute_only_target" }],
      metrics: [metric({
        name: "metric_only_target",
        value: "metric_value_only_target",
      })],
    };
    const map = compilePlanMap(projection(
      [node("root"), node("branch"), hiddenEvidenceNode],
      [edge("root", "branch"), edge("branch", "leaf")],
      ["root"],
    ));

    for (const query of ["   ", "attribute_only_target", "metric_only_target"]) {
      const derived = derivePlanMap(map, new Set(["branch"]), query);
      expect(derived.matchIds).toEqual([]);
      expect(derived.hiddenCapturedMatchCount).toBe(0);
      expect([...derived.hiddenCapturedMatchCountByCollapsedNodeId]).toEqual([]);
    }
  });

  test("counts only matching nodes retained in a truncated Projection", () => {
    const map = compilePlanMap(projection(
      [
        node("root"),
        node("branch"),
        node("captured-match", "FilterExec: retained_target"),
        node("captured-other", "ProjectionExec: retained_target"),
      ],
      [
        edge("root", "branch"),
        edge("branch", "captured-match"),
        edge("branch", "captured-other"),
      ],
      ["root"],
      { completeness: "truncated" },
    ));

    const derived = derivePlanMap(map, new Set(["branch"]), "retained_target");

    expect(map.completeness).toBe("truncated");
    expect(map.byId.get("branch")?.descendantCount).toBe(2);
    expect(derived.matchIds).toEqual(["captured-match", "captured-other"]);
    expect(derived.hiddenCapturedMatchCount).toBe(2);
    expect([...derived.hiddenCapturedMatchCountByCollapsedNodeId]).toEqual([
      ["branch", 2],
    ]);
  });

  test("preserves input edges when roots are missing or declared out of order", () => {
    for (const roots of [["child", "parent"], []]) {
      const map = compilePlanMap(projection(
        [node("child"), node("parent")],
        [edge("parent", "child")],
        roots,
      ));

      expect(map.foldable).toBe(true);
      expect(map.byId.get("child")?.parentId).toBe("parent");
      expect(map.byId.get("parent")?.childIds).toEqual(["child"]);
      expect(map.items.map((item) => item.node.id)).toEqual(["parent", "child"]);
      expect(planMapSelectedPath(map, {
        artifactId: map.artifactId,
        nodeId: "child",
      })).toMatchObject({
        kind: "capturedPath",
        nodeIds: ["parent", "child"],
      });
    }
  });

  test("bounds path tokens for the maximum-depth chain", () => {
    const nodes = Array.from({ length: 2_048 }, (_, index) => node(`node-${index}`));
    const edges = Array.from(
      { length: nodes.length - 1 },
      (_, index) => edge(`node-${index}`, `node-${index + 1}`),
    );
    const map = compilePlanMap(projection(nodes, edges, ["node-0"]));

    expect(map.items).toHaveLength(2_048);
    expect(map.byId.get("node-0")?.descendantCount).toBe(2_047);
    expect(map.byId.get("node-2047")?.parentId).toBe("node-2046");
    expect(planMapAncestorIds(map, "node-2047")).toHaveLength(2_047);

    const path = planMapSelectedPath(map, {
      artifactId: map.artifactId,
      nodeId: "node-2047",
    });
    expect(path.kind).toBe("capturedPath");
    if (path.kind !== "capturedPath") throw new Error("expected a captured path");
    expect(path.nodeIds).toHaveLength(2_048);
    expect(path.tokens).toHaveLength(6);
    expect(path.tokens.map(pathTokenSummary)).toEqual([
      "node-0",
      "gap:2043",
      "node-2044",
      "node-2045",
      "node-2046",
      "node-2047",
    ]);
    expect(path.tokens.filter((token) => token.kind === "node")).toHaveLength(5);
    expect(path.tokens.at(-1)).toMatchObject({
      kind: "node",
      nodeId: "node-2047",
      current: true,
    });

    const collapsed = derivePlanMap(map, new Set(["node-0"]), "node-2047");
    expect(collapsed.visibleItems.map((item) => item.node.id)).toEqual(["node-0"]);
    expect(collapsed.hiddenCount).toBe(2_047);
    expect(collapsed.matchIds).toEqual(["node-2047"]);
    expect(collapsed.hiddenCapturedMatchCount).toBe(1);
    expect([...collapsed.hiddenCapturedMatchCountByCollapsedNodeId]).toEqual([
      ["node-0", 1],
    ]);
  });

  test("bounds overview markers to 64 bins for 2,048 visible operators", () => {
    const overview = derivePlanMapOverview({
      itemCount: 2_048,
      matchIndexes: Array.from({ length: 2_048 }, (_, index) => index),
      selectedIndex: 2_047,
    });

    expect(overview.binCount).toBe(64);
    expect(overview.matchBins).toHaveLength(64);
    expect(overview.matchBins.every((bin) => bin.matchCount === 32)).toBe(true);
    expect(overview.matchBins[0]).toEqual({
      binIndex: 0,
      matchCount: 32,
      startRatio: 0,
      endRatio: 1 / 64,
    });
    expect(overview.matchBins.at(-1)).toEqual({
      binIndex: 63,
      matchCount: 32,
      startRatio: 63 / 64,
      endRatio: 1,
    });
    expect(overview.selectedRatio).toBe(1);
  });

  test("aggregates unique overview matches into stable ordered bins", () => {
    const overview = derivePlanMapOverview({
      itemCount: 10,
      matchIndexes: [9, 2, 1, 0, 5, 2, 8],
      selectedIndex: 5,
      maxBins: 4,
    });

    expect(overview).toEqual({
      binCount: 4,
      matchBins: [
        { binIndex: 0, matchCount: 3, startRatio: 0, endRatio: 0.25 },
        { binIndex: 2, matchCount: 1, startRatio: 0.5, endRatio: 0.75 },
        { binIndex: 3, matchCount: 2, startRatio: 0.75, endRatio: 1 },
      ],
      selectedRatio: 5 / 9,
    });
  });

  test("clamps overview sizes and filters invalid positions", () => {
    expect(derivePlanMapOverview({
      itemCount: -4,
      matchIndexes: [0],
      selectedIndex: 0,
      maxBins: 0,
    })).toEqual({ binCount: 0, matchBins: [], selectedRatio: null });

    expect(derivePlanMapOverview({
      itemCount: 5.9,
      matchIndexes: [-1, 5, Number.NaN, Number.POSITIVE_INFINITY, 1.5, 2, 2],
      selectedIndex: Number.NaN,
      maxBins: 0,
    })).toEqual({
      binCount: 1,
      matchBins: [
        { binIndex: 0, matchCount: 1, startRatio: 0, endRatio: 1 },
      ],
      selectedRatio: null,
    });

    expect(derivePlanMapOverview({
      itemCount: Number.NaN,
      matchIndexes: [0],
      selectedIndex: 0,
      maxBins: Number.NaN,
    })).toEqual({ binCount: 0, matchBins: [], selectedRatio: null });

    expect(derivePlanMapOverview({
      itemCount: 100,
      matchIndexes: [],
      selectedIndex: null,
      maxBins: Number.POSITIVE_INFINITY,
    })).toEqual({ binCount: 64, matchBins: [], selectedRatio: null });
  });

  test("maps valid selected positions to inclusive overview boundaries", () => {
    const selectedRatio = (selectedIndex: number | null, itemCount = 5) => (
      derivePlanMapOverview({
        itemCount,
        matchIndexes: [],
        selectedIndex,
      }).selectedRatio
    );

    expect(selectedRatio(0)).toBe(0);
    expect(selectedRatio(2)).toBe(0.5);
    expect(selectedRatio(4)).toBe(1);
    expect(selectedRatio(0, 1)).toBe(0);
    expect(selectedRatio(-1)).toBeNull();
    expect(selectedRatio(5)).toBeNull();
    expect(selectedRatio(1.25)).toBeNull();
    expect(selectedRatio(Number.POSITIVE_INFINITY)).toBeNull();
  });

  test("returns no path for absent, unknown, or differently scoped selections", () => {
    const map = compilePlanMap(projection(
      [node("root"), node("leaf")],
      [edge("root", "leaf")],
      ["root"],
      { artifactId: "artifact:a" },
    ));

    expect(planMapSelectedPath(map, null)).toMatchObject({ kind: "none" });
    expect(planMapSelectedPath(map, {
      artifactId: "artifact:a",
      nodeId: "missing",
    })).toMatchObject({ kind: "none" });
    expect(planMapSelectedPath(map, {
      artifactId: "artifact:b",
      nodeId: "leaf",
    })).toMatchObject({ kind: "none" });
  });

  test("recomputes content width from the branches that remain visible", () => {
    const map = compilePlanMap(projection(
      [node("root"), node("one"), node("two"), node("three")],
      [edge("root", "one"), edge("one", "two"), edge("two", "three")],
      ["root"],
    ));
    const expanded = derivePlanMap(map, new Set(), "");
    const collapsed = derivePlanMap(map, new Set(["root"]), "");

    expect(expanded.contentWidth).toBe(634);
    expect(collapsed.contentWidth).toBe(568);
    expect(calculateFitWidthScale({
      contentWidth: expanded.contentWidth,
      viewportWidth: 600,
      padding: 16,
      minimum: 0.8,
      maximum: 1,
    })).toBeCloseTo(584 / 634);
    expect(calculateFitWidthScale({
      contentWidth: collapsed.contentWidth,
      viewportWidth: 600,
      padding: 16,
      minimum: 0.8,
      maximum: 1,
    })).toBe(1);
  });

  test("disables branch folding for multi-parent and cyclic graphs", () => {
    const sharedChild = compilePlanMap(projection(
      [node("a"), node("b"), node("shared")],
      [edge("a", "shared"), edge("b", "shared")],
      ["a", "b"],
    ));
    const cycle = compilePlanMap(projection(
      [node("a"), node("b")],
      [edge("a", "b"), edge("b", "a")],
      ["a"],
    ));
    const forest = compilePlanMap(projection(
      [node("a"), node("b")],
      [],
      ["a", "b"],
    ));

    expect(sharedChild.foldable).toBe(false);
    expect(planMapAncestorIds(sharedChild, "shared")).toEqual([]);
    expect(planMapSelectedPath(sharedChild, {
      artifactId: sharedChild.artifactId,
      nodeId: "shared",
    })).toMatchObject({
      kind: "unavailable",
      reason: "generalGraph",
    });
    expect(sharedChild.contentWidth).toBe(568);
    expect(derivePlanMap(sharedChild, new Set(), "")).toMatchObject({
      contentWidth: 568,
      connectors: [],
    });
    expect(cycle.foldable).toBe(false);
    expect(planMapAncestorIds(cycle, "b")).toEqual([]);
    expect(planMapSelectedPath(cycle, {
      artifactId: cycle.artifactId,
      nodeId: "b",
    })).toMatchObject({
      kind: "unavailable",
      reason: "generalGraph",
    });
    expect(derivePlanMap(cycle, new Set(), "").connectors).toEqual([]);
    expect(forest.foldable).toBe(true);
    expect(derivePlanMap(forest, new Set(), "").connectors).toEqual([]);
  });

  test("sizes the virtual window from viewport height instead of a fixed slice", () => {
    const initial = calculatePlanMapWindow({
      itemCount: 2_048,
      scrollTop: 0,
      viewportHeight: 440,
      rowHeight: 55,
      overscan: 8,
    });
    const middle = calculatePlanMapWindow({
      itemCount: 2_048,
      scrollTop: 550,
      viewportHeight: 440,
      rowHeight: 55,
      overscan: 8,
    });
    const end = calculatePlanMapWindow({
      itemCount: 2_048,
      scrollTop: 999_999,
      viewportHeight: 440,
      rowHeight: 55,
      overscan: 8,
    });

    expect(initial).toMatchObject({ start: 0, end: 16, totalHeight: 112_640 });
    expect(middle).toMatchObject({ start: 2, end: 26 });
    expect(middle.end - middle.start).toBeLessThanOrEqual(24);
    expect(end).toMatchObject({ start: 2_032, end: 2_048, clampedScrollTop: 112_200 });
  });

  test("clamps fit-width scale and selected-node centering", () => {
    expect(calculateFitWidthScale({
      contentWidth: 1_000,
      viewportWidth: 500,
      padding: 20,
      minimum: 0.8,
      maximum: 1,
    })).toBe(0.8);
    expect(calculateFitWidthScale({
      contentWidth: 500,
      viewportWidth: 470,
      padding: 20,
      minimum: 0.8,
      maximum: 1,
    })).toBe(0.9);
    expect(centerPlanMapScroll({
      index: 50,
      itemCount: 100,
      rowHeight: 50,
      viewportHeight: 500,
    })).toBe(2_275);
    expect(centerPlanMapScroll({
      index: 99,
      itemCount: 100,
      rowHeight: 50,
      viewportHeight: 500,
    })).toBe(4_500);
  });

  test("reveals a fitting Map card with only the required horizontal movement", () => {
    expect(revealPlanMapNodeScrollLeft({
      scrollLeft: 120,
      viewportWidth: 600,
      contentWidth: 1_200,
      nodeLeft: 150,
      nodeWidth: 400,
      padding: 14,
    })).toBe(120);
    expect(revealPlanMapNodeScrollLeft({
      scrollLeft: 0,
      viewportWidth: 600,
      contentWidth: 1_200,
      nodeLeft: 300,
      nodeWidth: 540,
      padding: 14,
    })).toBe(254);
    expect(revealPlanMapNodeScrollLeft({
      scrollLeft: 300,
      viewportWidth: 600,
      contentWidth: 1_200,
      nodeLeft: 200,
      nodeWidth: 200,
      padding: 14,
    })).toBe(186);
  });

  test("anchors the operator edge when a scaled card is wider than the viewport", () => {
    expect(revealPlanMapNodeScrollLeft({
      scrollLeft: 0,
      viewportWidth: 431,
      contentWidth: 900,
      nodeLeft: 190,
      nodeWidth: 540,
      padding: 14,
    })).toBe(176);
    expect(revealPlanMapNodeScrollLeft({
      scrollLeft: 300,
      viewportWidth: 431,
      contentWidth: 900,
      nodeLeft: 14,
      nodeWidth: 540,
      padding: 14,
    })).toBe(0);
    expect(revealPlanMapNodeScrollLeft({
      scrollLeft: 0,
      viewportWidth: 595,
      contentWidth: 1_300,
      nodeLeft: 234,
      nodeWidth: 648,
      padding: 14,
    })).toBe(220);
  });

  test("reveals the maximum-depth operator at each supported Map scale", () => {
    const depth = 2_047;
    const cases = [
      {
        scale: 0.8,
        contentWidth: 36_482,
        nodeLeft: 36_041,
        nodeWidth: 427,
        expectedScrollLeft: 36_027,
      },
      {
        scale: 1,
        contentWidth: 45_602,
        nodeLeft: 45_048,
        nodeWidth: 540,
        expectedScrollLeft: 45_034,
      },
      {
        scale: 1.2,
        contentWidth: 54_722,
        nodeLeft: 54_055,
        nodeWidth: 648,
        expectedScrollLeft: 54_041,
      },
    ];

    for (const {
      scale,
      contentWidth,
      nodeLeft,
      nodeWidth,
      expectedScrollLeft,
    } of cases) {
      const scaledIndent = Math.round(depth * 22 * scale);
      const cssAvailableWidth = contentWidth - 28 - scaledIndent;
      expect(nodeLeft).toBe(14 + scaledIndent);
      expect(nodeWidth).toBe(Math.min(Math.round(540 * scale), cssAvailableWidth));
      const scrollLeft = revealPlanMapNodeScrollLeft({
        scrollLeft: 0,
        viewportWidth: 431,
        contentWidth,
        nodeLeft,
        nodeWidth,
        padding: 14,
      });

      expect(Number.isFinite(scrollLeft)).toBe(true);
      expect(scrollLeft).toBe(expectedScrollLeft);
    }
  });

  test("clamps stale or unavailable horizontal geometry", () => {
    expect(revealPlanMapNodeScrollLeft({
      scrollLeft: 9_999,
      viewportWidth: 600,
      contentWidth: 1_000,
      nodeLeft: 900,
      nodeWidth: 200,
    })).toBe(400);
    expect(revealPlanMapNodeScrollLeft({
      scrollLeft: 300,
      viewportWidth: 0,
      contentWidth: 1_000,
      nodeLeft: 900,
      nodeWidth: 200,
    })).toBe(300);
    expect(revealPlanMapNodeScrollLeft({
      scrollLeft: Number.NaN,
      viewportWidth: Number.NaN,
      contentWidth: Number.NaN,
      nodeLeft: Number.POSITIVE_INFINITY,
      nodeWidth: Number.NEGATIVE_INFINITY,
    })).toBe(0);
  });

  test("clamps empty and stale-scroll window inputs", () => {
    expect(calculatePlanMapWindow({
      itemCount: 0,
      scrollTop: 5_000,
      viewportHeight: 440,
      rowHeight: 55,
      overscan: 8,
    })).toEqual({
      start: 0,
      end: 0,
      totalHeight: 0,
      clampedScrollTop: 0,
      maxScrollTop: 0,
    });
    expect(calculatePlanMapWindow({
      itemCount: 1,
      scrollTop: 5_000,
      viewportHeight: 440,
      rowHeight: 55,
      overscan: 8,
    }).clampedScrollTop).toBe(0);
    expect(calculateFitWidthScale({
      contentWidth: 500,
      viewportWidth: 1_000,
      padding: 20,
      minimum: 0.8,
      maximum: 1,
    })).toBe(1);
    expect(calculateFitWidthScale({
      contentWidth: 0,
      viewportWidth: 0,
      padding: 20,
      minimum: 0.8,
      maximum: 1,
    })).toBe(1);
    expect(centerPlanMapScroll({
      index: 50,
      itemCount: 0,
      rowHeight: 50,
      viewportHeight: 500,
    })).toBe(0);
  });

  test("uses locale-independent operator search and ignores blank queries", () => {
    const map = compilePlanMap(projection(
      [node("input", "INPUTEXEC")],
      [],
      ["input"],
    ));

    expect(derivePlanMap(map, new Set(), "inputexec").matchIds).toEqual(["input"]);
    expect(derivePlanMap(map, new Set(), "   ").matchIds).toEqual([]);
  });
});

function projection(
  nodes: PlanProjectionNode[],
  edges: PlanProjectionEdge[],
  roots: string[],
  options: {
    artifactId?: string;
    completeness?: PlanProjection["completeness"];
  } = {},
): PlanProjection {
  return {
    schema: { name: "prisena.operator-graph", version: 1 },
    derivedFrom: options.artifactId ?? "artifact:test",
    completeness: options.completeness ?? "complete",
    roots,
    nodes,
    edges,
    warnings: [],
  };
}

function node(id: string, nativeLabel = id): PlanProjectionNode {
  return {
    id,
    nativeKind: id === "leaf" ? "FilterExec" : "ProjectionExec",
    nativeLabel,
    attributes: [],
    metrics: [],
  };
}

function edge(source: string, target: string): PlanProjectionEdge {
  return { source, target, kind: "input" };
}

function metric(overrides: Partial<RunMetric> = {}): RunMetric {
  return {
    name: "metric",
    value: "1",
    unit: "count",
    mode: "actual",
    scope: "operator",
    aggregation: "engineDefined",
    labels: [],
    ...overrides,
  };
}

function pathTokenSummary(token: {
  kind: "node";
  nodeId: string;
} | {
  kind: "gap";
  omittedCount: number;
}) {
  return token.kind === "node" ? token.nodeId : `gap:${token.omittedCount}`;
}
