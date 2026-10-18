import { describe, expect, test } from "bun:test";
import { PlanMapView } from "../src/components/plan/PlanMapView";
import type { ObservedValue, PlanProjection } from "../src/types";
import { runMetricsIndex, type RunMetricsIndex } from "../src/workbench/runMetrics";
import {
  planChainProjection,
  planEdge as edge,
  planNode as node,
  planObservation,
  planOperator,
  planProjection as projection,
  planSummary,
} from "./planEvidenceFixtures";
import { englishMarkup, openingTag } from "./markupQueries";

describe("PlanMapView", () => {
  test("renders captured tree input edges and highlights only the selected path", () => {
    const markup = renderMap(projection(
      [node("root"), node("branch"), node("leaf"), node("sibling")],
      [edge("root", "branch"), edge("branch", "leaf"), edge("root", "sibling")],
      ["root"],
    ), "leaf");

    expect(markup).toContain('data-plan-edge="root-&gt;branch"');
    expect(markup).toContain('data-plan-edge="branch-&gt;leaf"');
    expect(markup).toContain('data-plan-edge="root-&gt;sibling"');
    expect(markup.match(/plan-map-connector is-selected-path/g)).toHaveLength(2);
    expect(markup.match(/plan-map-node[^"<]*is-selected-path/g)).toHaveLength(3);
    expect(markup).toContain('data-plan-map-path="capturedPath"');
    expect(markup).toContain('data-plan-path-node="root"');
    expect(markup).toContain('data-plan-path-node="branch"');
    expect(markup).toContain('data-plan-path-node="leaf"');
    expect(markup).toContain('data-plan-path-current="true"');
    expect(markup).toContain("Captured Projection path");
  });

  test("does not draw an arbitrary connector tree for a multi-parent graph", () => {
    const markup = renderMap(projection(
      [node("left"), node("right"), node("shared")],
      [edge("left", "shared"), edge("right", "shared")],
      ["left", "right"],
    ), "shared");

    expect(markup).not.toContain("data-plan-edge");
    expect(markup).toContain('role="listbox"');
    expect(markup).toContain('data-plan-map-path="unavailable"');
    expect(markup.toLowerCase()).toContain("unavailable");
    expect(markup).not.toContain("data-plan-path-node");
    const selectedOption = openingTag(markup, "aria-selected", "true");
    expect(selectedOption).toContain('role="option"');
    expect(selectedOption).not.toContain("aria-level");
  });

  test("renders a bounded captured path and reports omitted operators", () => {
    const markup = renderMap(
      planChainProjection(8, { completeness: "truncated" }),
      "node-7",
    );

    expect(markup.match(/data-plan-path-node=/g)).toHaveLength(5);
    expect(markup).toContain('data-plan-path-node="node-0"');
    expect(markup).toContain('data-plan-path-gap="3"');
    expect(markup).toContain('data-plan-path-node="node-4"');
    expect(markup).toContain('data-plan-path-node="node-7"');
    expect(markup).toContain('data-plan-path-current="true"');
    expect(markup.toLowerCase()).toContain("truncated");
  });

  test("renders a bounded visible-order overview without topology semantics", () => {
    const markup = renderMap(planChainProjection(2_048), "node-2047");

    expect(markup).toContain('data-plan-overview-bins="64"');
    expect(markup).toContain('data-plan-overview="visible-order"');
    expect(markup).toContain('role="scrollbar"');
    expect(markup).toContain('aria-orientation="vertical"');
    expect(markup).toContain('aria-valuemin="0"');
    expect(markup).toContain('aria-valuenow="0"');
    expect(markup).toContain('data-plan-overview-selected="2047"');
    expect(markup).toContain("this ruler does not represent Plan topology");
    expect(markup).not.toContain("data-plan-overview-match-bin");
    const selectedNode = openingTag(markup, "data-plan-node-index", "2047");
    expect(selectedNode).toContain('aria-selected="true"');
    expect(selectedNode).toContain('data-plan-node-index="2047"');
  });

  test("renders an Executed operator's engine summaries without losing exact values", () => {
    const observation = (position: number, name: string, value: ObservedValue) =>
      planObservation({ instance: 0, position, name, value });
    const observations = [
      observation(0, "ratio", { variant: "ratio", part: "1", total: "8", mergeStrategy: "addPartAddTotal", displayRawValues: false }),
      observation(1, "spill_count", { variant: "spillCount", count: "2" }),
      observation(2, "engine_state", { variant: "custom" }),
      observation(3, "output_rows", { variant: "outputRows", count: "9007199254740993" }),
      observation(4, "elapsed_compute", { variant: "elapsedCompute", nanos: "12400000" }),
      observation(5, "elapsed_compute", { variant: "elapsedCompute", nanos: "0" }),
    ];
    // The Worker's summaries: one per name and variant, Custom never summarized.
    const summaries = [
      planSummary(observations[0]!, [observations[0]!]),
      planSummary(observations[1]!, [observations[1]!]),
      planSummary(observations[3]!, [observations[3]!]),
      { ...planSummary(observations[4]!, [observations[4]!, observations[5]!], { variant: "elapsedCompute", nanos: "12400001" }), recorded: 1 },
    ];
    const metrics = runMetricsIndex({
      operators: [planOperator({ instance: 0, observations: observations.length })], observations, summaries,
    });
    const markup = renderMap(projection([node("root", "root", 0)], [], ["root"]), "root", metrics);

    expect(markup).toContain('data-plan-metric-preview="summary"');
    expect(markup).toContain('data-plan-metric-value="12400001"');
    expect(markup).toContain('data-plan-metric-variant="elapsedCompute"');
    expect(markup).toContain('data-plan-metric-rule="sum"');
    expect(markup).toContain('data-plan-metric-summary-index="3"');
    expect(markup).toContain('data-plan-metric-summary-count="4"');
    expect(markup).toContain('data-plan-metric-observation-count="6"');
    expect(markup).toContain('data-plan-output-rows-value="9007199254740993"');
    expect(markup).toContain(">12.400001<");
    expect(markup).toContain(">ms<");
    expect(markup).toContain("9,007,199,254,740,993");
    expect(markup).toContain("Engine summary 4 of 4: elapsed_compute; exact value 12400001");
    expect(markup).toContain("Σ of 2 observations; 6 observations on this operator.");
    expect(markup).toContain("Engine summary 3 of 4: output_rows; exact value 9007199254740993");
    expect(markup).toContain("+2 more");
    expect(markup).toContain("output_rows: 9007199254740993");
    expect(markup).not.toContain("9007199254740992");
  });

  test("a phase that reads no metrics draws no metric, and a silent instance says it reported none", () => {
    const plan = projection([node("root", "root", 0)], [], ["root"]);
    expect(renderMap(plan, "root")).not.toContain("plan-map-node__metric");
    const silent = runMetricsIndex({ operators: [planOperator({ instance: 0 })], observations: [], summaries: [] });
    expect(renderMap(plan, "root", silent)).toContain("No metrics");
  });

  test("a time summary none of whose sources recorded one reads as not recorded and keeps its exact value", () => {
    const zero = planObservation({ instance: 0, position: 0, name: "elapsed_compute", value: { variant: "elapsedCompute", nanos: "0" } });
    const metrics = runMetricsIndex({
      operators: [planOperator({ instance: 0, observations: 1 })], observations: [zero], summaries: [planSummary(zero, [zero])],
    });
    const markup = renderMap(projection([node("root", "root", 0)], [], ["root"]), "root", metrics);
    expect(markup).toContain("not recorded");
    expect(markup).toContain('data-plan-metric-value="0"');
  });
});

function renderMap(plan: PlanProjection, selectedNodeId: string, metrics: RunMetricsIndex | null = null) {
  return englishMarkup(
    <PlanMapView
      projection={plan}
      metrics={metrics}
      selectedNodeId={selectedNodeId}
      onSelectNode={() => {}}
    />,
  );
}
