import { describe, expect, test } from "bun:test";
import type { MetricValue } from "../src/workbench/runMetrics";
import {
  artifactMetrics,
  metricExact,
  metricExactText,
  metricNativeOnly,
  metricQuantity,
  metricQuantityKind,
  metricRecorded,
  metricUnit,
  nodeInstance,
  nodeObservations,
  nodeSummaries,
  observationPartition,
  projectionNodesByInstance,
  runMetricsIndex,
} from "../src/workbench/runMetrics";
import { runProfileReading, runProfileSource } from "../src/workbench/runProfile";
import type { RunMetricsEvidence } from "../src/types";
import {
  mockPlanArtifactFor,
  mockRunEvidence,
  mockRunMetrics,
  planNode,
  planObservation,
  planOperator,
  planProjection,
  planSummary,
  requiredOperatorProjection,
  runEvidenceFor,
  mockPlanEvidence,
} from "./planEvidenceFixtures";

/**
 * The Profile's data layer (ADR-0181 decisions 6–8): one index per Run's
 * metrics and the readers of one value — pure, cached by the immutable
 * evidence, and exact.
 */

describe("a Run's metrics index", () => {
  test("groups the segment's records by Operator Instance, in their order, once per evidence", () => {
    const index = runMetricsIndex(mockRunMetrics);
    expect(runMetricsIndex(mockRunMetrics)).toBe(index);
    expect([index.operatorCount, index.observationCount, index.summaryCount])
      .toEqual([mockRunMetrics.operators.length, mockRunMetrics.observations.length, mockRunMetrics.summaries.length]);
    expect(index.operator(8)?.nativeKind).toBe("DataSourceExec");
    expect(index.operator(9)).toBeUndefined();
    expect(index.observations(8).map((observation) => observation.name)).toEqual(["elapsed_compute", "output_rows", "bytes_scanned"]);
    expect(index.observations(42)).toEqual([]);
    expect(index.summaries(8)).toHaveLength(3);
    expect(Object.isFrozen(index.observations(8))).toBe(true);
  });

  test("leads from an observation to the summary it merged into, and back to every source", () => {
    const sources = [0, 1, 2].map((position) => planObservation({
      instance: 0, position, name: "output_rows", partition: position, value: { variant: "outputRows", count: String(position + 1) },
    }));
    const custom = planObservation({ instance: 0, position: 3, name: "state", value: { variant: "custom" } });
    const summary = planSummary(sources[0]!, sources, { variant: "outputRows", count: "6" });
    const metrics: RunMetricsEvidence = {
      operators: [planOperator({ instance: 0, observations: 4 })], observations: [...sources, custom], summaries: [summary],
    };
    const index = runMetricsIndex(metrics);
    for (const source of sources) expect(index.summaryOf(source)).toBe(summary);
    // Custom values are never summarized.
    expect(index.summaryOf(custom)).toBeNull();
    expect(index.sourcesOf(summary)).toEqual(sources);
  });

  test("only the Executed phase of a Run that kept its metrics reads them", () => {
    const executed = mockPlanArtifactFor("physical.executed");
    expect(artifactMetrics(mockRunEvidence, executed)).toBe(runMetricsIndex(mockRunMetrics));
    for (const phase of ["logical.unoptimized", "logical.optimized", "physical.planned"]) {
      expect(artifactMetrics(mockRunEvidence, mockPlanArtifactFor(phase))).toBeNull();
    }
    expect(artifactMetrics(runEvidenceFor(mockPlanEvidence, null), executed)).toBeNull();
    expect(artifactMetrics(null, executed)).toBeNull();
    // A phase bound to no execution instance reads none, whatever its name.
    expect(artifactMetrics(mockRunEvidence, { ...executed, executionBinding: "planOnly" })).toBeNull();
  });

  test("an Executed node reads its own instance; a shared instance is drawn under each parent", () => {
    const projection = requiredOperatorProjection(mockPlanArtifactFor("physical.executed"));
    const index = runMetricsIndex(mockRunMetrics);
    const scan = projection.nodes[8]!;
    expect(nodeInstance(scan)).toBe(8);
    expect(nodeObservations(index, scan)).toBe(index.observations(8));
    expect(nodeSummaries(index, scan)).toBe(index.summaries(8));
    expect(nodeObservations(null, scan)).toEqual([]);
    expect(nodeObservations(index, planNode("unlinked"))).toEqual([]);

    const shared = planProjection([
      planNode("join", "HashJoinExec", 0), planNode("left", "RepartitionExec", 1),
      planNode("right", "RepartitionExec", 2), planNode("left-scan", "DataSourceExec", 3), planNode("right-scan", "DataSourceExec", 3),
    ], [], ["join"]);
    const byInstance = projectionNodesByInstance(shared);
    expect(projectionNodesByInstance(shared)).toBe(byInstance);
    expect(byInstance.get(3)).toEqual(["left-scan", "right-scan"]);
    expect(byInstance.get(4)).toBeUndefined();
  });
});

describe("the readers of one value", () => {
  const values: Array<[MetricValue, { unit: string; exact: string | null; quantity: bigint | null; recorded: boolean }]> = [
    [{ variant: "outputRows", count: "18446744073709551615" }, { unit: "rows", exact: "18446744073709551615", quantity: 18446744073709551615n, recorded: true }],
    [{ variant: "spilledBytes", count: "0" }, { unit: "bytes", exact: "0", quantity: 0n, recorded: true }],
    [{ variant: "outputBatches", count: "3" }, { unit: "count", exact: "3", quantity: 3n, recorded: true }],
    [{ variant: "peakMemoryUsage", gauge: "9007199254740993" }, { unit: "bytes", exact: "9007199254740993", quantity: 9007199254740993n, recorded: true }],
    [{ variant: "gauge", gauge: "7" }, { unit: "gauge", exact: "7", quantity: 7n, recorded: true }],
    [{ variant: "elapsedCompute", nanos: "0" }, { unit: "nanoseconds", exact: "0", quantity: 0n, recorded: false }],
    [{ variant: "time", nanos: "12400000" }, { unit: "nanoseconds", exact: "12400000", quantity: 12400000n, recorded: true }],
    [{ variant: "startTimestamp", timestamp: null }, { unit: "timestamp", exact: null, quantity: null, recorded: false }],
    [{ variant: "endTimestamp", timestamp: "2026-10-18T01:02:03.000000004Z" },
      { unit: "timestamp", exact: "2026-10-18T01:02:03.000000004Z", quantity: null, recorded: true }],
    [{ variant: "pruningMetrics", pruned: "2", matched: "5", fullyMatched: "1" }, { unit: "pruning", exact: "2/5/1", quantity: null, recorded: true }],
    [{ variant: "ratio", part: "1", total: "3", mergeStrategy: "addPartSetTotal", displayRawValues: true },
      { unit: "ratio", exact: "1/3", quantity: null, recorded: true }],
    [{ variant: "custom" }, { unit: "native", exact: null, quantity: null, recorded: true }],
  ];

  test.each(values)("%o reads its unit, exact text, quantity and whether it was recorded", (value, expected) => {
    expect(metricUnit(value)).toBe(expected.unit as ReturnType<typeof metricUnit>);
    expect(metricExactText(value)).toBe(expected.exact);
    expect(metricQuantity(value)).toBe(expected.quantity);
    expect(metricQuantityKind(value) !== null).toBe(expected.quantity !== null);
    expect(metricRecorded(value)).toBe(expected.recorded);
    expect(metricNativeOnly(value)).toBe(value.variant === "custom");
  });

  test("a ratio keeps the engine's merge strategy and display choice", () => {
    expect(metricExact({ variant: "ratio", part: "1", total: "3", mergeStrategy: "setPartAddTotal", displayRawValues: false }))
      .toEqual({ kind: "ratio", part: "1", total: "3", mergeStrategy: "setPartAddTotal", displayRawValues: false });
  });

  test("an observation without a partition reads as all of its operator's partitions", () => {
    expect(observationPartition(planObservation({ instance: 0, position: 0 }))).toBeNull();
    expect(observationPartition(planObservation({ instance: 0, position: 0, partition: 0 }))).toBe(0);
  });
});

describe("what Profile reads", () => {
  test("is one reading per evidence: available, off, not kept with its interruption, or nothing delivered", () => {
    const available = runProfileReading(mockRunEvidence);
    expect(runProfileReading(mockRunEvidence)).toBe(available);
    expect(available).toMatchObject({ status: "available", source: {
      kind: "runEvidence", metrics: mockRunMetrics, capture: { outcome: "complete" },
      operatorCount: mockRunMetrics.operators.length, observationCount: mockRunMetrics.observations.length,
    } });
    expect(runProfileSource(mockRunEvidence)).toBe(available.status === "available" ? available.source : null);
    expect(runProfileReading(runEvidenceFor(mockPlanEvidence, null))).toEqual({ status: "off" });
    const interrupted = { ...runEvidenceFor(mockPlanEvidence, null, { outcome: "notKept", reason: "deliveryInterrupted" }),
      interruption: "workerStopped" as const };
    expect(runProfileReading(interrupted)).toEqual({
      status: "notKept", capture: { outcome: "notKept", reason: "deliveryInterrupted" }, interruption: "workerStopped",
    });
    expect(runProfileReading(null)).toEqual({ status: "notDelivered" });
    expect(runProfileSource(null)).toBeNull();
  });
});
