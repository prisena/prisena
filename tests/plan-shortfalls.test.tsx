import { describe, expect, test } from "bun:test";
import { PlanCaptureWarnings } from "../src/components/plan/PlanCaptureWarnings";
import { PlanNodeInspector } from "../src/components/plan/PlanNodeInspector";
import { PlanMapView } from "../src/components/plan/PlanMapView";
import { groupPlanWarnings } from "../src/components/plan/planShortfalls";
import { RunProfileView } from "../src/components/run/profile/RunProfileView";
import { FOLDED_PROFILE, INITIAL_PROFILE_PAGE } from "../src/components/run/profile/profileState";
import { I18nProvider } from "../src/i18n";
import type { PlanArtifact, PlanNodeShortfall, PlanProjection, RunMetricsEvidence, RunProfilePart } from "../src/types";
import { mockPlanArtifactFor, mockRunMetrics, requiredOperatorProjection } from "./planEvidenceFixtures";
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
/** The Run page's Profile over `metrics`, as it reads before the reader chooses anything. */
function Profile({ metrics, part = "operators" }: { metrics: RunMetricsEvidence; part?: RunProfilePart }) {
  return <RunProfileView metrics={metrics} part={part} selectedInstance={0} onSelectInstance={() => {}} onShowInPlan={null}
    drawnInstance={() => true} disclosure={FOLDED_PROFILE} onDisclosure={() => {}} page={INITIAL_PROFILE_PAGE} onPage={() => {}} />;
}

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
    expect(englishMarkup(<Profile metrics={mockRunMetrics} />)).not.toContain("omitted");
  });
  test("lower-bound topology omissions say at least, rather than an exact subtree count", () => {
    const { artifact, projection } = evidence();
    const markup = englishMarkup(<PlanNodeInspector artifact={artifact} node={{ ...projection.nodes[0], shortfalls: [{
      ...fact, kind: "nodes", limit: 2048, omitted: 1, atLeast: true,
    }] }} />);
    expect(markup).toContain("at least 1 input roots omitted");
    expect(markup).toContain("descendants not counted");
  });
  test("operator links select the referenced node; Profile reads every observation whatever the projection drew", async () => {
    const { artifact, projection } = evidence();
    let selected = "";
    const dom = await mountReactDom(<I18nProvider><PlanCaptureWarnings runWarnings={[]} artifact={artifact} projection={projection} onSelectNode={id => { selected = id; }} /><Profile metrics={mockRunMetrics} part="observations" /></I18nProvider>);
    try {
      const link = dom.container.querySelector<HTMLButtonElement>(".plan-warning-operators button")!;
      await dom.click(link);
      expect(selected).toBe(projection.nodes[0].id);
      // Observations is Profile's second view, chosen by the Run page (ADR-0182).
      expect(dom.container.querySelector('[role="grid"][aria-label="Metrics"]')).not.toBeNull();
      expect(dom.container.querySelector(".profile-operators")).toBeNull();
      expect(dom.container.querySelector(".profile-toolbar__count")?.textContent)
        .toContain(`${mockRunMetrics.observations.length} of ${mockRunMetrics.observations.length} observations`);
    } finally { await dom.dispose(); }
    const operators = englishMarkup(<Profile metrics={mockRunMetrics} />);
    expect(operators).toContain('class="profile-operators"');
    expect(operators).not.toContain('aria-label="Metrics"');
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
