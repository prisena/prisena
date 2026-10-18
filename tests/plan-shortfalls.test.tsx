import { describe, expect, test } from "bun:test";
import { PlanCaptureWarnings } from "../src/components/plan/PlanCaptureWarnings";
import { PlanNodeInspector } from "../src/components/plan/PlanNodeInspector";
import { PlanMapView } from "../src/components/plan/PlanMapView";
import { MetricProfileView } from "../src/components/plan/MetricProfileView";
import { groupPlanWarnings } from "../src/components/plan/planShortfalls";
import { createMetricProfileModel, PROFILE_KEY_METRICS } from "../src/components/plan/metricProfileModel";
import { I18nProvider } from "../src/i18n";
import type { ObservedValue, PlanArtifact, PlanNodeShortfall, PlanProjection, RunMetricsEvidence } from "../src/types";
import {
  mockPlanArtifactFor, mockRunMetrics, planObservation, planOperator, requiredOperatorProjection,
} from "./planEvidenceFixtures";
import { englishMarkup } from "./markupQueries";
import { mountReactDom, buttonNamed } from "./reactDomFixture";

const warning = "Plan attribute value was truncated from 4137 to 4096 UTF-8 bytes.";
const fact: PlanNodeShortfall = { kind: "attributeValueBytes", limit: 4096, omitted: 41, atLeast: false, warningIndices: [0] };
function evidence() {
  const source = mockPlanArtifactFor("physical.executed");
  const original = requiredOperatorProjection(source);
  const projection: PlanProjection = { ...original, completeness: "truncated", warnings: [warning],
    nodes: original.nodes.map((node, index) => ({ ...node, shortfalls: index < 2 ? [fact] : [] })) };
  const artifact: PlanArtifact = { ...source, projections: [projection], warnings: [warning] };
  return { artifact, projection };
}
function manyOperators(count: number) {
  const { artifact, projection } = evidence();
  const nodes = Array.from({ length: count }, (_, i) => ({ ...projection.nodes[0],
    id: `${artifact.artifactId}/node/reading-${i}`, nativeKind: `Operator_${i}`, shortfalls: [fact],
  }));
  const expanded: PlanProjection = { ...projection, nodes, edges: [], roots: nodes.map(node => node.id) };
  const expandedArtifact: PlanArtifact = { ...artifact, projections: [expanded] };
  return { artifact: expandedArtifact, projection: expanded };
}
/** `count` instances, `Operator_n` each, observing one row count per instance. */
function manyInstances(count: number): RunMetricsEvidence {
  return {
    operators: Array.from({ length: count }, (_, instance) => planOperator({
      instance, nativeKind: `Operator_${instance}`, nativeLabel: `Operator_${instance}`, observations: 1,
    })),
    observations: Array.from({ length: count }, (_, instance) => planObservation({
      instance, position: 0, name: "output_rows", value: { variant: "outputRows", count: String(instance) },
    })),
    summaries: [],
  };
}
/** One instance observing `values`, in order. */
function oneInstance(values: readonly { name: string; value: ObservedValue; partition?: number; labels?: { name: string; value: string }[] }[]): RunMetricsEvidence {
  return {
    operators: [planOperator({ instance: 0, observations: values.length })],
    observations: values.map((value, position) => planObservation({
      instance: 0, position, name: value.name, value: value.value, labels: value.labels ?? [],
      ...(value.partition === undefined ? {} : { partition: value.partition }),
    })),
    summaries: [],
  };
}
const props = (metrics: RunMetricsEvidence, part: "operators" | "observations" = "operators", comparable = true) => ({
  metrics, comparable, selectedInstance: 0, onSelectInstance: () => {}, durationMs: 20, totalRows: 1, totalBatches: 1, part,
});

describe("located plan shortfalls", () => {
  test("merges exact warnings across all three scopes without losing occurrence counts or references", () => {
    const { artifact, projection } = evidence();
    const groups = groupPlanWarnings([warning, "native\nother"], artifact, projection);
    expect(groups).toHaveLength(2);
    expect(groups[0].occurrences).toBe(3);
    expect(groups[0].scopes).toEqual(["run", "artifact", "projection"]);
    expect(groups[0].nodes.map(node => node.id)).toEqual(projection.nodes.slice(0, 2).map(node => node.id));
    expect(groups[0].kinds).toEqual(["attributeValueBytes"]);
    expect(groups[1]).toMatchObject({ occurrences: 1, nodes: [], kinds: [] });
    expect(groups.reduce((total, group) => total + group.occurrences, 0)).toBe(4);
  });
  test("a warning is one summary row with original evidence available in a disclosure", () => {
    const { artifact, projection } = evidence();
    const markup = englishMarkup(<PlanCaptureWarnings runWarnings={[]} artifact={artifact} projection={projection} onSelectNode={() => {}} />);
    expect(markup.match(/<details>/g)).toHaveLength(1);
    expect(markup).toContain("2 capture warnings");
    expect(markup).toContain("2 occurrences · Artifact, Projection");
    expect(markup).toContain("2 affected operators");
    expect(markup.match(new RegExp(warning.replaceAll(".", "\\."), "g"))).toHaveLength(1);
    expect(markup).not.toContain('role="alert"');
    expect(markup).toContain(projection.nodes[1].id);
  });
  test("unknown and legacy warning text stays verbatim without guessed operators", () => {
    const { artifact } = evidence();
    const group = groupPlanWarnings([warning], { ...artifact, warnings: [] }, null)[0];
    expect(group.nodes).toEqual([]);
    expect(group.kinds).toEqual([]);
    expect(group.warning).toBe(warning);
  });
  test("Map and Inspector display measured omissions on the real node; Profile has none to show", () => {
    const { artifact, projection } = evidence();
    for (const node of [
      <PlanNodeInspector artifact={artifact} node={projection.nodes[0]} />,
      <PlanMapView projection={projection} selectedNodeId={projection.nodes[0].id} onSelectNode={() => {}} />,
    ]) expect(englishMarkup(node)).toContain("41 UTF-8 bytes omitted from attribute values (limit 4,096 per value)");
    // A projection's cut never reaches the Run's metrics (ADR-0180 decision 14).
    expect(englishMarkup(<MetricProfileView {...props(mockRunMetrics)} />)).not.toContain("omitted");
  });
  test("lower-bound topology omissions say at least, rather than an exact subtree count", () => {
    const { artifact, projection } = evidence();
    const markup = englishMarkup(<PlanNodeInspector artifact={artifact} node={{ ...projection.nodes[0], shortfalls: [{
      ...fact, kind: "nodes", limit: 2048, omitted: 1, atLeast: true,
    }] }} />);
    expect(markup).toContain("at least 1 input roots omitted");
    expect(markup).toContain("descendants not counted");
  });
  test("operator links select the referenced node and Observations retains incomplete scaling", async () => {
    const { artifact, projection } = evidence();
    let selected = "";
    const dom = await mountReactDom(<I18nProvider><PlanCaptureWarnings runWarnings={[]} artifact={artifact} projection={projection} onSelectNode={id => { selected = id; }} /><MetricProfileView {...props(mockRunMetrics, "observations", false)} /></I18nProvider>);
    try {
      const link = dom.container.querySelector<HTMLButtonElement>(".plan-warning-operators button")!;
      await dom.click(link);
      expect(selected).toBe(projection.nodes[0].id);
      // Observations is Profile's second view, chosen by the Run page (ADR-0182).
      expect(createMetricProfileModel(mockRunMetrics, false).summary.metricKeyCount).toBeGreaterThan(0);
      expect(dom.container.querySelector('[role="listbox"]')).not.toBeNull();
      expect(dom.container.querySelectorAll(".plan-profile-observation__bar:not(.is-unavailable)")).toHaveLength(0);
      expect(dom.container.querySelector(".plan-profile-operators")).toBeNull();
    } finally { await dom.dispose(); }
    const operators = englishMarkup(<MetricProfileView {...props(mockRunMetrics, "operators")} />);
    expect(operators).toContain('class="plan-profile-operators"');
    expect(operators).not.toContain('role="listbox"');
  });
  test("the full 2,048 affected operators remain reachable through bounded link windows", async () => {
    const { artifact, projection } = manyOperators(2048);
    let selected = "";
    const view = () => <I18nProvider><PlanCaptureWarnings runWarnings={[]} artifact={artifact} projection={projection} onSelectNode={id => { selected = id; }} /></I18nProvider>;
    const dom = await mountReactDom(view());
    try {
      expect(dom.container.textContent).toContain("2,048 affected operators");
      expect(dom.container.querySelectorAll(".plan-warning-operators button")).toHaveLength(8);
      expect(dom.container.querySelectorAll("button")).toHaveLength(10);
      await dom.click(buttonNamed(dom.container, "Next window of affected operators"));
      const first = dom.container.querySelector<HTMLButtonElement>(".plan-warning-operators button")!;
      expect(first.textContent).toContain("Operator_8");
      await dom.click(first);
      expect(selected).toBe(projection.nodes[8].id);
      await dom.update(view());
      expect(dom.container.querySelector(".plan-warning-operators button")!.textContent).toContain("Operator_8");
      await dom.click(buttonNamed(dom.container, "Previous window of affected operators"));
      expect(dom.container.querySelector(".plan-warning-operators button")!.textContent).toContain("Operator_0");
    } finally { await dom.dispose(); }
  });
});

describe("key native metrics first", () => {
  test("fixed reading order uses only delivered names and preserves qualified observations", () => {
    const metrics = oneInstance([
      { name: "opaque_engine_metric", value: { variant: "custom" } },
      { name: "bytes_scanned", value: { variant: "count", count: "123" } },
      { name: "output_rows", value: { variant: "outputRows", count: "9" }, partition: 3, labels: [{ name: "native", value: "raw" }] },
      { name: "elapsed_compute", value: { variant: "elapsedCompute", nanos: "89" } },
    ]);
    expect(PROFILE_KEY_METRICS).toEqual(["output_rows", "elapsed_compute", "bytes_scanned", "output_bytes", "peak_mem_used", "spill_count", "spilled_bytes"]);
    const markup = englishMarkup(<MetricProfileView {...props(metrics)} />);
    expect(markup.indexOf("output_rows")).toBeLessThan(markup.indexOf("elapsed_compute"));
    expect(markup.indexOf("elapsed_compute")).toBeLessThan(markup.indexOf("bytes_scanned"));
    expect(markup).toContain("Other metrics (1)</summary>");
    expect(markup).toContain("native=raw");
    expect(markup).toContain("partition 3");
    expect(markup).not.toContain("spilled_bytes");
  });
  test("absent key metrics remain absent and large native lists are paged", () => {
    const metrics = oneInstance(Array.from({ length: 64 }, (_, i) => ({ name: `native_${i}`, value: { variant: "count", count: String(i) } })));
    const markup = englishMarkup(<MetricProfileView {...props(metrics)} />);
    expect(markup).toContain("No key metrics for this operator.");
    expect(markup).toContain("Other metrics (64)");
    expect(markup).toContain("native_7");
    expect(markup).not.toContain("native_8");
    expect(markup).not.toContain("output_rows");
  });
  test("moving between operator windows starts at the first newly visible operator", async () => {
    const dom = await mountReactDom(<I18nProvider><MetricProfileView {...props(manyInstances(17))} selectedInstance={null} /></I18nProvider>);
    try {
      const viewport = dom.container.querySelector<HTMLDivElement>(".plan-profile-operators")!;
      expect(viewport.querySelectorAll("article")).toHaveLength(8);
      viewport.scrollTop = 700;
      await dom.click(buttonNamed(dom.container, "Next window of operators"));
      expect(viewport.scrollTop).toBe(0);
      expect(viewport.querySelector("article")!.textContent).toContain("Operator_8");
      expect(viewport.querySelectorAll("article")).toHaveLength(8);
      viewport.scrollTop = 600;
      await dom.click(buttonNamed(dom.container, "Next window of operators"));
      expect(viewport.scrollTop).toBe(0);
      expect(viewport.querySelector("article")!.textContent).toContain("Operator_16");
      expect(viewport.querySelectorAll("article")).toHaveLength(1);
      viewport.scrollTop = 200;
      await dom.click(buttonNamed(dom.container, "Previous window of operators"));
      expect(viewport.scrollTop).toBe(0);
      expect(viewport.querySelector("article")!.textContent).toContain("Operator_8");
    } finally { await dom.dispose(); }
  });
});
