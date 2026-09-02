import { describe, expect, test } from "bun:test";
import type {
  PlanMetricLabel,
  PlanMetricUnit,
  PlanProjection,
  PlanProjectionNode,
  RunMetric,
} from "../src/types";
import {
  createMetricProfileModel,
} from "../src/components/plan/metricProfileModel";

describe("Metric Profile model", () => {
  test("keeps an empty Projection empty", () => {
    const model = createMetricProfileModel(projection([node("root")]));

    expect(model.summary).toEqual({
      capturedNodeCount: 1,
      observationCount: 0,
      metricKeyCount: 0,
    });
    expect(model.metricKeys).toEqual([]);
    expect(model.frame(frameRequest())).toMatchObject({
      metric: null,
      rows: [],
      observationCount: 0,
      selectedIndex: -1,
      totalHeight: 0,
      clampedScrollTop: 0,
    });
  });

  test("groups only exact qualified native metric keys", () => {
    const labels: PlanMetricLabel[] = [{ name: "stage", value: "input" }];
    const root = node("root", [
      metric("output_rows", "1", "rows"),
      metric("output_rows", "2", "rows"),
      metric("output_rows", "3", "bytes"),
      metric("output_rows", "4", "rows", { scope: "operatorPartition", partition: 0 }),
      metric("output_rows", "5", "rows", { scope: "operatorPartition", partition: 1 }),
      metric("output_rows", "6", "rows", { labels }),
    ]);
    const child = node("child", [metric("output_rows", "7", "rows")]);
    const model = createMetricProfileModel(projection(
      [root, child],
      [{ source: "root", target: "child", kind: "input" }],
    ));

    expect(model.summary).toEqual({
      capturedNodeCount: 2,
      observationCount: 7,
      metricKeyCount: 5,
    });
    expect(model.metricKeys.map((group) => ({
      name: group.name,
      unit: group.unit,
      scope: group.scope,
      partition: group.partition,
      labels: group.labels,
      observations: group.observationCount,
      nodes: group.reportedNodeCount,
    }))).toEqual([
      { name: "output_rows", unit: "rows", scope: "operator", partition: undefined, labels: [], observations: 3, nodes: 2 },
      { name: "output_rows", unit: "bytes", scope: "operator", partition: undefined, labels: [], observations: 1, nodes: 1 },
      { name: "output_rows", unit: "rows", scope: "operatorPartition", partition: 0, labels: [], observations: 1, nodes: 1 },
      { name: "output_rows", unit: "rows", scope: "operatorPartition", partition: 1, labels: [], observations: 1, nodes: 1 },
      { name: "output_rows", unit: "rows", scope: "operator", partition: undefined, labels, observations: 1, nodes: 1 },
    ]);

    const firstFrame = model.frame(frameRequest({ metricId: model.metricKeys[0].id }));
    expect(firstFrame.rows.map((row) => row.observation.metric.value)).toEqual(["1", "2", "7"]);
    expect(new Set(firstFrame.rows.map((row) => row.observation.id)).size).toBe(3);
  });

  test("preserves first-captured key order and delimiter-like native names", () => {
    const model = createMetricProfileModel(projection([node("root", [
      metric("native_first", "opaque", "native"),
      metric("elapsed\u0000compute", "12", "nanoseconds"),
      metric("rows_last", "20", "rows"),
    ])]));

    expect(model.metricKeys.map((group) => group.name)).toEqual([
      "native_first",
      "elapsed\u0000compute",
      "rows_last",
    ]);
    expect(model.metricKeys[1].unit).toBe("nanoseconds");
    expect(model.findMetricIds("elapsed")).toEqual([model.metricKeys[1].id]);
    expect(model.findMetricIds(" OPERATOR ")).toHaveLength(3);
    expect(model.findMetricIds("missing")).toEqual([]);
  });

  test("preserves label order in identity and emits stable opaque references", () => {
    const forward = [
      { name: "left", value: "1" },
      { name: "right", value: "2" },
    ];
    const reverse = [...forward].reverse();
    const input = projection([node("root", [
      metric("labeled", "1", "count", { labels: forward }),
      metric("labeled", "2", "count", { labels: reverse }),
    ])]);
    const first = createMetricProfileModel(input);
    const second = createMetricProfileModel(input);

    expect(first.metricKeys).toHaveLength(2);
    expect(first.metricKeys.map((group) => group.labels)).toEqual([forward, reverse]);
    expect(first.metricKeys.map((group) => group.id)).toEqual(["metric:0", "metric:1"]);
    expect(first.metricKeys.map((group) => group.id)).toEqual(
      second.metricKeys.map((group) => group.id),
    );
    expect(first.metricKeys.map((group) => (
      first.frame(frameRequest({ metricId: group.id })).rows[0].observation.id
    ))).toEqual(["observation:0", "observation:1"]);
  });

  test("defaults to Plan order and applies explicit lossless integer sorting", () => {
    const values = [
      "9007199254740992",
      "9007199254740993",
      "0",
      "-1",
      "9007199254740993",
    ];
    const nodes = values.map((value, index) => node(`node-${index}`, [
      metric("rows", value, "rows"),
    ]));
    const model = createMetricProfileModel(projection(nodes));
    const metricId = model.metricKeys[0].id;
    const planFrame = model.frame(frameRequest({ metricId, sort: "planOrder" }));
    const valueFrame = model.frame(frameRequest({ metricId, sort: "valueDescending" }));

    expect(planFrame.rows.map((row) => row.observation.metric.value)).toEqual(values);
    expect(valueFrame.canSortByValue).toBe(true);
    expect(valueFrame.rows.map((row) => row.observation.metric.value)).toEqual([
      "9007199254740993",
      "9007199254740993",
      "9007199254740992",
      "0",
      "-1",
    ]);
    expect(valueFrame.rows.slice(0, 2).map((row) => row.observation.node.id)).toEqual([
      "node-1",
      "node-4",
    ]);
    expect(nodes.map((item) => item.metrics[0].value)).toEqual(values);
  });

  test("uses exact zero fractions and withholds ambiguous relative scales", () => {
    const positive = modelForValues(["10", "5", "0"]);
    const positiveFrame = positive.frame(frameRequest({ metricId: positive.metricKeys[0].id }));
    expect(positiveFrame.scale).toMatchObject({
      kind: "relativeMaximum",
      maximumRaw: "10",
      comparableObservationCount: 3,
    });
    expect(positiveFrame.rows.map((row) => row.relativeFraction)).toEqual([1, 0.5, 0]);

    const zero = modelForValues(["0", "000"]);
    const zeroFrame = zero.frame(frameRequest({
      metricId: zero.metricKeys[0].id,
      sort: "valueDescending",
    }));
    expect(zeroFrame.scale).toEqual({
      kind: "allZero",
      comparableObservationCount: 2,
    });
    expect(zeroFrame).toMatchObject({ canSortByValue: true, sort: "valueDescending" });
    expect(zeroFrame.rows.map((row) => ({
      fraction: row.relativeFraction,
      belowResolution: row.belowResolution,
    }))).toEqual([
      { fraction: 0, belowResolution: false },
      { fraction: 0, belowResolution: false },
    ]);

    const wideRange = modelForValues(["1000000000000", "1"]);
    expect(wideRange.frame(frameRequest({ metricId: wideRange.metricKeys[0].id })).rows.map((row) => ({
      fraction: row.relativeFraction,
      belowResolution: row.belowResolution,
    }))).toEqual([
      { fraction: 1, belowResolution: false },
      { fraction: 0, belowResolution: true },
    ]);

    const negative = modelForValues(["10", "-1"]);
    const negativeFrame = negative.frame(frameRequest({
      metricId: negative.metricKeys[0].id,
      sort: "valueDescending",
    }));
    expect(negativeFrame.scale).toEqual({
      kind: "unavailable",
      reason: "negativeValues",
    });
    expect(negativeFrame).toMatchObject({ canSortByValue: true, sort: "valueDescending" });

    const nonNumeric = modelForValues(["10", "12ms"]);
    const nonNumericFrame = nonNumeric.frame(frameRequest({
      metricId: nonNumeric.metricKeys[0].id,
      sort: "valueDescending",
    }));
    expect(nonNumericFrame.scale).toEqual({ kind: "unavailable", reason: "nonNumericValues" });
    expect(nonNumericFrame.canSortByValue).toBe(false);
    expect(nonNumericFrame.sort).toBe("planOrder");
    expect(nonNumericFrame.rows[1].observation.metric.value).toBe("12ms");
  });

  test("does not scale non-quantitative, single, or incomplete evidence", () => {
    for (const unit of ["ratio", "timestamp", "native"] as const) {
      const model = createMetricProfileModel(projection([
        node("one", [metric("value", "1", unit)]),
        node("two", [metric("value", "2", unit)]),
      ]));
      expect(model.frame(frameRequest({ metricId: model.metricKeys[0].id })).scale).toEqual({
        kind: "unavailable",
        reason: "nonQuantitativeUnit",
      });
      expect(model.frame(frameRequest({
        metricId: model.metricKeys[0].id,
        sort: "valueDescending",
      }))).toMatchObject({
        canSortByValue: false,
        sort: "planOrder",
      });
    }

    const single = modelForValues(["1"]);
    const singleFrame = single.frame(frameRequest({
      metricId: single.metricKeys[0].id,
      sort: "valueDescending",
    }));
    expect(singleFrame.scale).toEqual({
      kind: "unavailable",
      reason: "insufficientObservations",
    });
    expect(singleFrame.canSortByValue).toBe(false);
    expect(singleFrame.sort).toBe("planOrder");

    const incomplete = createMetricProfileModel(projection([
      node("one", [metric("rows", "1", "rows")]),
      node("two", [metric("rows", "2", "rows")]),
    ], [], "truncated"));
    const incompleteFrame = incomplete.frame(frameRequest({
      metricId: incomplete.metricKeys[0].id,
      sort: "valueDescending",
    }));
    expect(incompleteFrame.scale).toEqual({
      kind: "unavailable",
      reason: "incompleteProjection",
    });
    expect(incompleteFrame.canSortByValue).toBe(false);
    expect(incompleteFrame.sort).toBe("planOrder");
  });

  test("counts missing operators without synthesizing zero observations", () => {
    const model = createMetricProfileModel(projection([
      node("reported-1", [metric("rows", "8", "rows")]),
      node("missing"),
      node("reported-2", [metric("rows", "3", "rows")]),
    ]));
    const frame = model.frame(frameRequest({ metricId: model.metricKeys[0].id }));

    expect(model.summary.capturedNodeCount).toBe(3);
    expect(frame.observationCount).toBe(2);
    expect(frame.metric?.reportedNodeCount).toBe(2);
    expect(frame.rows.map((row) => row.observation.node.id)).toEqual([
      "reported-1",
      "reported-2",
    ]);
    expect(frame.rows.map((row) => row.observation.metric.value)).toEqual(["8", "3"]);
  });

  test("keeps an out-of-sequence selected node unselected until explicit navigation", () => {
    const model = createMetricProfileModel(projection([
      node("reported-1", [metric("rows", "8", "rows")]),
      node("not-reported", [metric("bytes", "16", "bytes")]),
      node("reported-2", [metric("rows", "3", "rows")]),
    ]));
    const rowsMetricId = model.metricKeys.find((metricKey) => metricKey.name === "rows")?.id;
    const frame = model.frame(frameRequest({
      metricId: rowsMetricId,
      selectedNodeId: "not-reported",
    }));

    expect(frame.selectedIndex).toBe(-1);
    expect(frame.selectedObservationId).toBeNull();
    expect(frame.activeIndex).toBe(-1);
    expect(frame.activeObservationId).toBeNull();
    expect(frame.navigation.current).toBeNull();
    expect(frame.navigation.first).toMatchObject({ index: 0, nodeId: "reported-1" });
    expect(frame.navigation.next).toMatchObject({ index: 0, nodeId: "reported-1" });
    expect(frame.navigation.previous).toMatchObject({ index: 1, nodeId: "reported-2" });

    const cursorFrame = model.frame(frameRequest({
      metricId: rowsMetricId,
      selectedNodeId: "not-reported",
      activeObservationId: frame.navigation.first?.id ?? null,
    }));
    expect(cursorFrame.selectedIndex).toBe(-1);
    expect(cursorFrame.selectedObservationId).toBeNull();
    expect(cursorFrame.activeIndex).toBe(0);
    expect(cursorFrame.activeObservationId).toBe(frame.navigation.first?.id ?? null);
    expect(cursorFrame.navigation.current).toMatchObject({ index: 0, nodeId: "reported-1" });
    expect(cursorFrame.navigation.next).toMatchObject({ index: 1, nodeId: "reported-2" });
  });

  test("keeps selection, windowing, and navigation in value order", () => {
    const nodes = Array.from({ length: 100 }, (_, index) => node(`node-${index}`, [
      metric("rows", String(index), "rows"),
    ]));
    const model = createMetricProfileModel(projection(nodes));
    const frame = model.frame(frameRequest({
      metricId: model.metricKeys[0].id,
      sort: "valueDescending",
      selectedNodeId: "node-0",
      viewportHeight: 48,
    }));

    expect(frame.sort).toBe("valueDescending");
    expect(frame.selectedIndex).toBe(99);
    expect(frame.rows).toHaveLength(8);
    expect(frame.rows.at(-1)?.observation.node.id).toBe("node-0");
    expect(frame.navigation).toMatchObject({
      current: { index: 99, nodeId: "node-0" },
      previous: { index: 98, nodeId: "node-1" },
      next: { index: 99, nodeId: "node-0" },
      pageUp: { index: 98, nodeId: "node-1" },
      pageDown: { index: 99, nodeId: "node-0" },
    });
  });

  test("keeps a selected observation mounted outside the dynamic window", () => {
    const nodes = Array.from({ length: 2_048 }, (_, index) => node(`node-${index}`, [
      metric("rows", String(index), "rows"),
    ]));
    const model = createMetricProfileModel(projection(nodes));
    const metricId = model.metricKeys[0].id;
    const selectedNodeId = "node-2047";
    const frame = model.frame(frameRequest({
      metricId,
      selectedNodeId,
      viewportHeight: 96,
    }));

    expect(frame.totalHeight).toBe(98_304);
    expect(frame.rows).toHaveLength(9);
    expect(frame.rows.slice(0, 8).map((row) => row.index)).toEqual([0, 1, 2, 3, 4, 5, 6, 7]);
    expect(frame.rows.at(-1)?.index).toBe(2_047);
    expect(frame.selectedIndex).toBe(2_047);
    expect(frame.rows.at(-1)?.observation.node.id).toBe(selectedNodeId);
  });

  test("clamps stale scrolling and returns deterministic navigation", () => {
    const model = modelForValues(["1", "2", "3", "4"]);
    const metricId = model.metricKeys[0].id;
    const stale = model.frame(frameRequest({
      metricId,
      scrollTop: 50_000,
      viewportHeight: 96,
    }));
    expect(stale.clampedScrollTop).toBe(96);
    expect(stale.maxScrollTop).toBe(96);

    const selected = model.frame(frameRequest({
      metricId,
      selectedNodeId: "node-1",
      viewportHeight: 48,
    }));
    expect(selected.selectedIndex).toBe(1);
    expect(selected.navigation).toMatchObject({
      current: { index: 1 },
      first: { index: 0 },
      previous: { index: 0 },
      next: { index: 2 },
      last: { index: 3 },
      pageUp: { index: 0 },
      pageDown: { index: 2 },
    });
  });
});

function modelForValues(values: string[]) {
  return createMetricProfileModel(projection(
    values.map((value, index) => node(`node-${index}`, [metric("value", value, "rows")])),
  ));
}

function frameRequest(overrides: Partial<{
  metricId: string | null;
  sort: "planOrder" | "valueDescending";
  selectedObservationId: string | null;
  selectedNodeId: string | null;
  activeObservationId: string | null;
  scrollTop: number;
  viewportHeight: number;
}> = {}) {
  return {
    metricId: null,
    sort: "planOrder" as const,
    selectedObservationId: null,
    selectedNodeId: null,
    activeObservationId: null,
    scrollTop: 0,
    viewportHeight: 480,
    ...overrides,
  };
}

function projection(
  nodes: PlanProjectionNode[],
  edges: PlanProjection["edges"] = [],
  completeness: PlanProjection["completeness"] = "complete",
): PlanProjection {
  const targets = new Set(edges.map((edge) => edge.target));
  return {
    schema: { name: "prisena.operator-graph", version: 1 },
    derivedFrom: "artifact:test",
    completeness,
    roots: nodes.filter((item) => !targets.has(item.id)).map((item) => item.id),
    nodes,
    edges,
    warnings: [],
  };
}

function node(id: string, metrics: RunMetric[] = []): PlanProjectionNode {
  return {
    id,
    nativeKind: `Operator-${id}`,
    nativeLabel: `Native label ${id}`,
    attributes: [],
    metrics,
  };
}

function metric(
  name: string,
  value: string,
  unit: PlanMetricUnit,
  overrides: Partial<Pick<RunMetric, "scope" | "partition" | "labels">> = {},
): RunMetric {
  return {
    name,
    value,
    unit,
    mode: "actual",
    scope: overrides.scope ?? "operator",
    aggregation: "engineDefined",
    ...(overrides.partition === undefined ? {} : { partition: overrides.partition }),
    labels: overrides.labels ?? [],
  };
}
