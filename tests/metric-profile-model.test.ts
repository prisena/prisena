import { describe, expect, test } from "bun:test";
import type { MetricLabel, ObservedValue, RunMetricsEvidence } from "../src/types";
import {
  createMetricProfileModel,
  operatorProfileObservations,
  type MetricProfileModel,
} from "../src/components/plan/metricProfileModel";
import { runMetricsIndex } from "../src/workbench/runMetrics";
import { planObservation, planOperator } from "./planEvidenceFixtures";

/**
 * The interim Profile's model over a Run Evidence segment's Operator
 * Instances (ADR-0181 decision 6): every observation of every instance is a
 * row of its qualified metric sequence, repeats kept; relative marks and value
 * order only for a complete capture; values compared exactly as BigInts.
 */

interface ObservationSpec {
  name: string;
  value: ObservedValue;
  partition?: number;
  labels?: MetricLabel[];
}

/** One Run's metrics: instance `n` states `perInstance[n]`, in MetricsSet order. */
function metricsOf(perInstance: readonly (readonly ObservationSpec[])[]): RunMetricsEvidence {
  return {
    operators: perInstance.map((specs, instance) => planOperator({
      instance, observations: specs.length, metrics: specs.length === 0 ? "notExposed" : "exposed",
    })),
    observations: perInstance.flatMap((specs, instance) => specs.map((spec, position) => planObservation({
      instance, position, name: spec.name, value: spec.value, labels: spec.labels ?? [],
      ...(spec.partition === undefined ? {} : { partition: spec.partition }),
    }))),
    summaries: [],
  };
}

const rows = (count: string): ObservedValue => ({ variant: "outputRows", count });
const time = (nanos: string): ObservedValue => ({ variant: "time", nanos });

/** One observation of `name` per instance, each with its own value. */
function modelForValues(values: readonly string[], comparable = true) {
  return createMetricProfileModel(metricsOf(values.map((count) => [{ name: "value", value: rows(count) }])), comparable);
}

/** A frame of the model's first metric key; the rest of the request keeps its resting values. */
function firstKeyFrame(model: MetricProfileModel, overrides: Parameters<typeof frameRequest>[0] = {}) {
  return model.frame(frameRequest({ metricId: model.metricKeys[0].id, ...overrides }));
}

function frameRequest(overrides: Partial<Parameters<MetricProfileModel["frame"]>[0]> = {}) {
  return {
    metricId: null,
    sort: "planOrder" as const,
    selectedObservationId: null,
    selectedInstance: null,
    activeObservationId: null,
    scrollTop: 0,
    viewportHeight: 480,
    ...overrides,
  };
}

/** The exact digits a row's observation carries. */
function digits(value: ObservedValue): string {
  if ("count" in value) return value.count;
  if ("gauge" in value) return value.gauge;
  if ("nanos" in value) return value.nanos;
  throw new Error(`no digits in ${value.variant}`);
}

describe("Metric Profile model", () => {
  test("keeps a Run whose instances observed nothing empty", () => {
    const model = createMetricProfileModel(metricsOf([[]]), true);

    expect(model.summary).toEqual({ operatorCount: 1, observationCount: 0, metricKeyCount: 0 });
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

  test("groups only exact qualified native metric keys and keeps every repeat", () => {
    const labels: MetricLabel[] = [{ name: "stage", value: "input" }];
    const model = createMetricProfileModel(metricsOf([
      [
        { name: "output_rows", value: rows("1") },
        { name: "output_rows", value: rows("2") },
        { name: "output_rows", value: { variant: "count", count: "3" } },
        { name: "output_rows", value: rows("4"), partition: 0 },
        { name: "output_rows", value: rows("5"), partition: 1 },
        { name: "output_rows", value: rows("6"), labels },
      ],
      [{ name: "output_rows", value: rows("7") }],
    ]), true);

    expect(model.summary).toEqual({ operatorCount: 2, observationCount: 7, metricKeyCount: 5 });
    expect(model.metricKeys.map((group) => ({
      name: group.name,
      variant: group.variant,
      unit: group.unit,
      partition: group.partition,
      labels: group.labels,
      observations: group.observationCount,
      operators: group.reportedOperatorCount,
    }))).toEqual([
      { name: "output_rows", variant: "outputRows", unit: "rows", partition: null, labels: [], observations: 3, operators: 2 },
      { name: "output_rows", variant: "count", unit: "count", partition: null, labels: [], observations: 1, operators: 1 },
      { name: "output_rows", variant: "outputRows", unit: "rows", partition: 0, labels: [], observations: 1, operators: 1 },
      { name: "output_rows", variant: "outputRows", unit: "rows", partition: 1, labels: [], observations: 1, operators: 1 },
      { name: "output_rows", variant: "outputRows", unit: "rows", partition: null, labels, observations: 1, operators: 1 },
    ]);

    const frame = firstKeyFrame(model);
    // The two repeats on instance 0 stay two rows, each its own observation.
    expect(frame.rows.map((row) => digits(row.observation.observation.value))).toEqual(["1", "2", "7"]);
    expect(frame.rows.map((row) => row.observation.id)).toEqual(["obs:0:0", "obs:0:1", "obs:1:0"]);
    expect(frame.rows.map((row) => row.observation.operator.instance)).toEqual([0, 0, 1]);
  });

  test("preserves first-delivered key order and delimiter-like native names", () => {
    const model = createMetricProfileModel(metricsOf([[
      { name: "native_first", value: { variant: "custom" } },
      { name: "elapsed\u0000compute", value: time("12") },
      { name: "rows_last", value: rows("20") },
    ]]), true);

    expect(model.metricKeys.map((group) => group.name)).toEqual(["native_first", "elapsed\u0000compute", "rows_last"]);
    expect(model.metricKeys.map((group) => group.unit)).toEqual(["native", "nanoseconds", "rows"]);
    expect(model.findMetricIds("elapsed")).toEqual([model.metricKeys[1].id]);
    expect(model.findMetricIds(" ROWS ")).toEqual([model.metricKeys[2].id]);
    expect(model.findMetricIds("")).toHaveLength(3);
    expect(model.findMetricIds("missing")).toEqual([]);
  });

  test("preserves label order in identity and is built once per evidence and comparability", () => {
    const forward = [{ name: "left", value: "1" }, { name: "right", value: "2" }];
    const reverse = [...forward].reverse();
    const metrics = metricsOf([[
      { name: "labeled", value: rows("1"), labels: forward },
      { name: "labeled", value: rows("2"), labels: reverse },
    ]]);
    const first = createMetricProfileModel(metrics, true);

    expect(first.metricKeys.map((group) => group.labels)).toEqual([forward, reverse]);
    expect(first.metricKeys.map((group) => group.id)).toEqual(["metric:0", "metric:1"]);
    expect(createMetricProfileModel(metrics, true)).toBe(first);
    expect(createMetricProfileModel(metrics, false)).not.toBe(first);
    expect(first.metricKeys.map((group) => (
      first.frame(frameRequest({ metricId: group.id })).rows[0].observation.id
    ))).toEqual(["obs:0:0", "obs:0:1"]);
  });

  test("defaults to plan order and sorts values beyond 2^53 exactly", () => {
    const values = ["9007199254740992", "9007199254740993", "0", "9007199254740993"];
    const model = modelForValues(values);
    const planFrame = firstKeyFrame(model, { sort: "planOrder" });
    const valueFrame = firstKeyFrame(model, { sort: "valueDescending" });

    expect(planFrame.rows.map((row) => digits(row.observation.observation.value))).toEqual(values);
    expect(valueFrame.canSortByValue).toBe(true);
    expect(valueFrame.rows.map((row) => digits(row.observation.observation.value))).toEqual([
      "9007199254740993", "9007199254740993", "9007199254740992", "0",
    ]);
    // A tie keeps plan order.
    expect(valueFrame.rows.slice(0, 2).map((row) => row.observation.operator.instance)).toEqual([1, 3]);
    expect(valueFrame.scale).toMatchObject({ kind: "relativeMaximum", maximumRaw: "9007199254740993" });
    expect(valueFrame.rows.map((row) => row.observation.quantitativeValue)).toEqual([
      9007199254740993n, 9007199254740993n, 9007199254740992n, 0n,
    ]);
  });

  test("uses exact zero fractions and marks positive values below resolution", () => {
    const positiveFrame = firstKeyFrame(modelForValues(["10", "5", "0"]));
    expect(positiveFrame.scale).toMatchObject({ kind: "relativeMaximum", maximumRaw: "10", comparableObservationCount: 3 });
    expect(positiveFrame.rows.map((row) => row.relativeFraction)).toEqual([1, 0.5, 0]);

    const zeroFrame = firstKeyFrame(modelForValues(["0", "0"]), { sort: "valueDescending" });
    expect(zeroFrame.scale).toEqual({ kind: "allZero", comparableObservationCount: 2 });
    expect(zeroFrame).toMatchObject({ canSortByValue: true, sort: "valueDescending" });
    expect(zeroFrame.rows.map((row) => [row.relativeFraction, row.belowResolution])).toEqual([[0, false], [0, false]]);

    const wideFrame = firstKeyFrame(modelForValues(["1000000000000", "1"]));
    expect(wideFrame.rows.map((row) => [row.relativeFraction, row.belowResolution])).toEqual([[1, false], [0, true]]);
  });

  test("a time the engine did not record stays its exact zero", () => {
    const model = createMetricProfileModel(metricsOf([
      [{ name: "elapsed_compute", value: time("0") }],
      [{ name: "elapsed_compute", value: time("5") }],
    ]), true);
    const frame = firstKeyFrame(model);
    expect(frame.rows.map((row) => digits(row.observation.observation.value))).toEqual(["0", "5"]);
    expect(frame.rows.map((row) => row.relativeFraction)).toEqual([0, 1]);
  });

  test("does not scale non-quantitative, single, or not-complete evidence", () => {
    const values: ObservedValue[][] = [
      [{ variant: "startTimestamp", timestamp: "2026-10-18T00:00:00.000000000Z" }, { variant: "startTimestamp", timestamp: null }],
      [{ variant: "ratio", part: "1", total: "2", mergeStrategy: "addPartAddTotal", displayRawValues: false },
        { variant: "ratio", part: "3", total: "4", mergeStrategy: "addPartAddTotal", displayRawValues: false }],
      [{ variant: "pruningMetrics", pruned: "1", matched: "2", fullyMatched: "0" },
        { variant: "pruningMetrics", pruned: "0", matched: "1", fullyMatched: "1" }],
      [{ variant: "custom" }, { variant: "custom" }],
    ];
    for (const [left, right] of values) {
      const model = createMetricProfileModel(metricsOf([[{ name: "value", value: left }], [{ name: "value", value: right }]]), true);
      expect(firstKeyFrame(model).scale).toEqual({ kind: "unavailable", reason: "nonQuantitativeUnit" });
      expect(firstKeyFrame(model, { sort: "valueDescending" })).toMatchObject({ canSortByValue: false, sort: "planOrder" });
    }

    const singleFrame = firstKeyFrame(modelForValues(["1"]), { sort: "valueDescending" });
    expect(singleFrame.scale).toEqual({ kind: "unavailable", reason: "insufficientObservations" });
    expect(singleFrame).toMatchObject({ canSortByValue: false, sort: "planOrder" });

    // A partial or incomplete capture keeps every exact value and withholds order and bars.
    const notComplete = firstKeyFrame(modelForValues(["2", "1"], false), { sort: "valueDescending" });
    expect(notComplete.scale).toEqual({ kind: "unavailable", reason: "incompleteCapture" });
    expect(notComplete).toMatchObject({ canSortByValue: false, sort: "planOrder" });
    expect(notComplete.rows.map((row) => [digits(row.observation.observation.value), row.relativeFraction])).toEqual([["2", null], ["1", null]]);
  });

  test("counts instances that did not report a metric without synthesizing zeros", () => {
    const model = createMetricProfileModel(metricsOf([
      [{ name: "rows", value: rows("8") }],
      [],
      [{ name: "rows", value: rows("3") }],
    ]), true);
    const frame = firstKeyFrame(model);

    expect(model.summary.operatorCount).toBe(3);
    expect(frame.observationCount).toBe(2);
    expect(frame.metric?.reportedOperatorCount).toBe(2);
    expect(frame.rows.map((row) => row.observation.operator.instance)).toEqual([0, 2]);
    expect(frame.rows.map((row) => digits(row.observation.observation.value))).toEqual(["8", "3"]);
  });

  test("selecting an instance selects its first observation of the sequence", () => {
    const model = createMetricProfileModel(metricsOf([
      [{ name: "rows", value: rows("1") }],
      [{ name: "rows", value: rows("2") }, { name: "rows", value: rows("3") }],
    ]), true);
    const frame = firstKeyFrame(model, { selectedInstance: 1 });
    expect(frame.selectedObservationId).toBe("obs:1:0");
    expect(frame.selectedIndex).toBe(1);
    expect(firstKeyFrame(model, { selectedInstance: 1, selectedObservationId: "obs:1:1" }).selectedIndex).toBe(2);
  });

  test("keeps an out-of-sequence selected instance unselected until explicit navigation", () => {
    const model = createMetricProfileModel(metricsOf([
      [{ name: "rows", value: rows("8") }],
      [{ name: "bytes", value: { variant: "outputBytes", count: "16" } }],
      [{ name: "rows", value: rows("3") }],
    ]), true);
    const rowsMetricId = model.metricKeys.find((metricKey) => metricKey.name === "rows")?.id ?? null;
    const frame = model.frame(frameRequest({ metricId: rowsMetricId, selectedInstance: 1 }));

    expect(frame.selectedIndex).toBe(-1);
    expect(frame.selectedObservationId).toBeNull();
    expect(frame.activeIndex).toBe(-1);
    expect(frame.activeObservationId).toBeNull();
    expect(frame.navigation.current).toBeNull();
    expect(frame.navigation.first).toMatchObject({ index: 0, instance: 0 });
    expect(frame.navigation.next).toMatchObject({ index: 0, instance: 0 });
    expect(frame.navigation.previous).toMatchObject({ index: 1, instance: 2 });

    const cursorFrame = model.frame(frameRequest({
      metricId: rowsMetricId,
      selectedInstance: 1,
      activeObservationId: frame.navigation.first?.id ?? null,
    }));
    expect(cursorFrame.selectedIndex).toBe(-1);
    expect(cursorFrame.selectedObservationId).toBeNull();
    expect(cursorFrame.activeIndex).toBe(0);
    expect(cursorFrame.activeObservationId).toBe(frame.navigation.first?.id ?? null);
    expect(cursorFrame.navigation.current).toMatchObject({ index: 0, instance: 0 });
    expect(cursorFrame.navigation.next).toMatchObject({ index: 1, instance: 2 });
  });

  test("keeps selection, windowing, and navigation in value order", () => {
    const model = modelForValues(Array.from({ length: 100 }, (_, index) => String(index)));
    const frame = firstKeyFrame(model, { sort: "valueDescending", selectedInstance: 0, viewportHeight: 48 });

    expect(frame.sort).toBe("valueDescending");
    expect(frame.selectedIndex).toBe(99);
    expect(frame.rows).toHaveLength(8);
    expect(frame.rows.at(-1)?.observation.operator.instance).toBe(0);
    expect(frame.navigation).toMatchObject({
      current: { index: 99, instance: 0 },
      previous: { index: 98, instance: 1 },
      next: { index: 99, instance: 0 },
      pageUp: { index: 98, instance: 1 },
      pageDown: { index: 99, instance: 0 },
    });
  });

  test("keeps a selected observation mounted outside the dynamic window", () => {
    const model = modelForValues(Array.from({ length: 2_048 }, (_, index) => String(index)));
    const frame = firstKeyFrame(model, { selectedInstance: 2_047, viewportHeight: 96 });

    expect(frame.totalHeight).toBe(98_304);
    expect(frame.rows).toHaveLength(9);
    expect(frame.rows.slice(0, 8).map((row) => row.index)).toEqual([0, 1, 2, 3, 4, 5, 6, 7]);
    expect(frame.rows.at(-1)?.index).toBe(2_047);
    expect(frame.selectedIndex).toBe(2_047);
    expect(frame.rows.at(-1)?.observation.operator.instance).toBe(2_047);
  });

  test("clamps stale scrolling and returns deterministic navigation", () => {
    const model = modelForValues(["1", "2", "3", "4"]);
    const stale = firstKeyFrame(model, { scrollTop: 50_000, viewportHeight: 96 });
    expect(stale.clampedScrollTop).toBe(96);
    expect(stale.maxScrollTop).toBe(96);

    const selected = firstKeyFrame(model, { selectedInstance: 1, viewportHeight: 48 });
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

describe("one instance's key metrics", () => {
  test("reads the key names in their order, repeats kept, then every other observation", () => {
    const metrics = metricsOf([[
      { name: "spill_count", value: { variant: "spillCount", count: "0" } },
      { name: "custom_metric", value: { variant: "custom" } },
      { name: "output_rows", value: rows("1") },
      { name: "output_rows", value: rows("1") },
      { name: "elapsed_compute", value: { variant: "elapsedCompute", nanos: "0" } },
    ]]);
    const { keyMetrics, otherMetrics } = operatorProfileObservations(runMetricsIndex(metrics).observations(0));
    expect(keyMetrics.map((observation) => [observation.name, observation.position])).toEqual([
      ["output_rows", 2], ["output_rows", 3], ["elapsed_compute", 4], ["spill_count", 0],
    ]);
    expect(otherMetrics.map((observation) => observation.name)).toEqual(["custom_metric"]);
  });
});
