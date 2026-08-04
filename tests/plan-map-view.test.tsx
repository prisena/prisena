import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { PlanMapView } from "../src/components/plan/PlanMapView";
import { I18nProvider } from "../src/i18n";
import type {
  PlanProjection,
  PlanProjectionEdge,
  PlanProjectionNode,
  RunMetric,
} from "../src/types";

describe("PlanMapView", () => {
  test("renders captured tree input edges and highlights only the selected path", () => {
    const markup = renderMap(projection(
      [node("root"), node("branch"), node("leaf"), node("sibling")],
      [edge("root", "branch"), edge("branch", "leaf"), edge("root", "sibling")],
      ["root"],
    ), "leaf");

    expect(markup).toContain('class="plan-map-connectors"');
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

    expect(markup).not.toContain("plan-map-connectors");
    expect(markup).not.toContain("data-plan-edge");
    expect(markup).toContain('role="listbox"');
    expect(markup).toContain('data-plan-map-path="unavailable"');
    expect(markup.toLowerCase()).toContain("unavailable");
    expect(markup).not.toContain("data-plan-path-node");
    const selectedOption = selectedPlanNodeTag(markup);
    expect(selectedOption).toContain('role="option"');
    expect(selectedOption).toContain('aria-selected="true"');
    expect(selectedOption).toContain('style="--plan-indent:0px;');
    expect(selectedOption).not.toContain("aria-level");
  });

  test("renders a bounded captured path and reports omitted operators", () => {
    const nodes = Array.from({ length: 8 }, (_, index) => node(`node-${index}`));
    const edges = Array.from(
      { length: nodes.length - 1 },
      (_, index) => edge(`node-${index}`, `node-${index + 1}`),
    );
    const markup = renderMap(projection(
      nodes,
      edges,
      ["node-0"],
      { completeness: "truncated" },
    ), "node-7");

    expect(markup.match(/data-plan-path-node=/g)).toHaveLength(5);
    expect(markup).toContain('data-plan-path-node="node-0"');
    expect(markup).toContain('data-plan-path-gap="3"');
    expect(markup).toContain('data-plan-path-node="node-4"');
    expect(markup).toContain('data-plan-path-node="node-7"');
    expect(markup).toContain('data-plan-path-current="true"');
    expect(markup.toLowerCase()).toContain("truncated");
  });

  test("renders a bounded visible-order overview without topology semantics", () => {
    const nodes = Array.from({ length: 2_048 }, (_, index) => node(`node-${index}`));
    const edges = Array.from(
      { length: nodes.length - 1 },
      (_, index) => edge(`node-${index}`, `node-${index + 1}`),
    );
    const markup = renderMap(projection(nodes, edges, ["node-0"]), "node-2047");

    expect(markup).toContain('data-plan-overview-bins="64"');
    expect(markup).toContain('data-plan-overview="visible-order"');
    expect(markup).toContain('role="scrollbar"');
    expect(markup).toContain('aria-orientation="vertical"');
    expect(markup).toContain('aria-valuemin="0"');
    expect(markup).toContain('aria-valuenow="0"');
    expect(markup).toContain('data-plan-overview-selected="2047"');
    expect(markup).toContain("this ruler does not represent Plan topology");
    expect(markup).not.toContain("data-plan-overview-match-bin");
    const selectedNode = planNodeTag(markup, 2_047);
    expect(selectedNode).toContain('aria-selected="true"');
    expect(selectedNode).toContain('data-plan-node-index="2047"');
  });

  test("renders native time and output-row observations without losing exact values", () => {
    const markup = renderMap(projection(
      [node("root", [
        metric({ name: "ratio", value: "0.125", unit: "ratio" }),
        metric({ name: "spill_count", value: "2", unit: "count" }),
        metric({ name: "engine_state", value: "ready", unit: "native" }),
        metric({
          name: "output_rows",
          value: "9007199254740993",
          unit: "rows",
        }),
        metric({
          name: "elapsed_compute",
          value: "12400000",
          unit: "nanoseconds",
          scope: "operatorPartition",
          partition: 0,
          labels: [{ name: "stage", value: "input" }],
        }),
      ])],
      [],
      ["root"],
    ), "root");

    expect(markup).toContain('data-plan-metric-preview="captured-observation"');
    expect(markup).toContain('data-plan-metric-value="12400000"');
    expect(markup).toContain('data-plan-metric-unit="nanoseconds"');
    expect(markup).toContain('data-plan-metric-mode="actual"');
    expect(markup).toContain('data-plan-metric-scope="operatorPartition"');
    expect(markup).toContain('data-plan-metric-aggregation="engineDefined"');
    expect(markup).toContain('data-plan-metric-partition="0"');
    expect(markup).toContain('data-plan-metric-labels="stage=input"');
    expect(markup).toContain('data-plan-metric-observation-index="4"');
    expect(markup).toContain('data-plan-metric-observation-count="5"');
    expect(markup).toContain('data-plan-output-rows-value="9007199254740993"');
    expect(markup).toContain('data-plan-output-rows-unit="rows"');
    expect(markup).toContain('data-plan-output-rows-observation-index="3"');
    expect(markup).toContain("12,400,000");
    expect(markup).toContain("9,007,199,254,740,993");
    expect(markup).toContain("Captured metric observation preview 5 of 5");
    expect(markup).toContain("Captured metric observation preview 4 of 5");
    expect(markup).toContain("Captured metric observation 5 of 5");
    expect(markup).toContain("Captured metric observation 4 of 5");
    expect(markup).toContain("scope operatorPartition · partition 0");
    expect(markup).toContain("aggregation engineDefined");
    expect(markup).toContain("labels stage=input");
    expect(markup).toContain("+3 captured");
    expect(markup).toContain("output_rows: 9007199254740993 rows");
    expect(markup).not.toContain("12.4 milliseconds");
    expect(markup).not.toContain("9007199254740992");
  });
});

function renderMap(plan: PlanProjection, selectedNodeId: string) {
  return renderToStaticMarkup(
    <I18nProvider locale="en">
      <PlanMapView
        projection={plan}
        selectedNodeId={selectedNodeId}
        onSelectNode={() => {}}
      />
    </I18nProvider>,
  );
}

function selectedPlanNodeTag(markup: string) {
  return markup.match(
    /<div[^>]*class="plan-map-node[^>]*aria-selected="true"[^>]*>/,
  )?.[0] ?? "";
}

function planNodeTag(markup: string, index: number) {
  return markup.match(
    new RegExp(`<div[^>]*data-plan-node-index="${index}"[^>]*>`),
  )?.[0] ?? "";
}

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

function node(id: string, metrics: RunMetric[] = []): PlanProjectionNode {
  return {
    id,
    nativeKind: id === "leaf" ? "FilterExec" : "ProjectionExec",
    nativeLabel: id,
    attributes: [],
    metrics,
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
