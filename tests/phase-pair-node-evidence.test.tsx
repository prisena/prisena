import { describe, expect, spyOn, test } from "bun:test";
import * as React from "react";
import {
  PhasePairNodeEvidence,
  PlanComparePane,
} from "../src/components/plan/PlanComparePane";
import type {
  PlanArtifact,
  PlanEvidence,
  PlanProjection,
  PlanProjectionNode,
} from "../src/types";
import { planArtifact, planMetric, planNode, planProjection } from "./planEvidenceFixtures";
import { attributeOf, englishMarkup as render, escapeRegExp, openingTag } from "./markupQueries";

describe("PhasePairNodeEvidence", () => {
  test("keeps colliding node references scoped to their own Artifact evidence", () => {
    const leftNode = node({
      label: "A predicate · pickup_at",
      attributeValue: "A-only-predicate",
      metricValue: "9007199254740993",
      metricLabel: "side=A",
      partition: 3,
    });
    const rightNode = node({
      label: "B predicate · fare_amount",
      attributeValue: "B-only-predicate",
      metricValue: "42",
      metricLabel: "side=B",
      partition: 7,
    });
    const leftArtifact = artifact("artifact:logical-A", "Logical A", "complete", leftNode);
    const rightArtifact = artifact("artifact:logical-B", "Logical B", "truncated", rightNode);

    const leftMarkup = renderEvidence("A", leftArtifact, leftNode);
    const rightMarkup = renderEvidence("B", rightArtifact, rightNode);

    expect(leftMarkup).toContain("A predicate · pickup_at");
    expect(leftMarkup).toContain("A-only-predicate");
    expect(leftMarkup).toContain("9007199254740993");
    expect(leftMarkup).toContain("operatorPartition");
    expect(leftMarkup).toContain("engineDefined");
    expect(leftMarkup).toContain("actual");
    expect(leftMarkup).toContain("side=A");
    expect(leftMarkup).toContain("artifact:logical-A");
    expect(leftMarkup).toContain("node-1");
    expect(leftMarkup).not.toContain("B-only-predicate");
    expect(leftMarkup).not.toContain("side=B");
    expect(leftMarkup).not.toContain("artifact:logical-B");

    expect(rightMarkup).toContain("B predicate · fare_amount");
    expect(rightMarkup).toContain("B-only-predicate");
    expect(rightMarkup).toContain(">42<");
    expect(rightMarkup).toContain("side=B");
    expect(rightMarkup).toContain("artifact:logical-B");
    expect(rightMarkup).toContain("node-1");
    expect(rightMarkup).toContain("Truncated");
    expect(rightMarkup).not.toContain("A-only-predicate");
    expect(rightMarkup).not.toContain("side=A");
    expect(rightMarkup).not.toContain("artifact:logical-A");

    for (const markup of [leftMarkup, rightMarkup]) {
      const lower = markup.toLowerCase();
      expect(lower).not.toContain("matched");
      expect(lower).not.toContain("aligned");
      expect(lower).not.toContain("delta");
      expect(lower).not.toContain("difference");
    }
  });

  test("renders two independently controlled collapsed trays with named evidence regions", () => {
    const { leftNode, rightNode } = pairNodes();
    const leftArtifact = artifact("artifact:A", "Phase A", "complete", leftNode);
    const rightArtifact = artifact("artifact:B", "Phase B", "complete", rightNode);
    const markup = render(
      <div>
        <PhasePairNodeEvidence side="A" artifact={leftArtifact} projection={leftArtifact.projections[0]} node={leftNode} />
        <PhasePairNodeEvidence side="B" artifact={rightArtifact} projection={rightArtifact.projections[0]} node={rightNode} />
      </div>,
    );
    const controlIds = [...markup.matchAll(/aria-controls="([^"]+)"/g)].map((match) => match[1]);

    expect(markup).toContain('data-phase-pair-side="A"');
    expect(markup).toContain('data-phase-pair-side="B"');
    expect(markup).toContain("Show or hide Artifact A selected operator evidence");
    expect(markup).toContain("Show or hide Artifact B selected operator evidence");
    expect(markup).toContain("Artifact A selected operator evidence · Phase A");
    expect(markup).toContain("Artifact B selected operator evidence · Phase B");
    expect(controlIds).toHaveLength(2);
    expect(new Set(controlIds).size).toBe(2);
    for (const id of controlIds) expect(markup).toContain(`id="${id}"`);
    expect(markup).not.toContain("<details open");
  });

  test("reports uncaptured metrics without inventing a zero observation", () => {
    const emptyNode = planNode("node-0", "TableScan · data");
    const currentArtifact = artifact("artifact:empty", "Logical", "complete", emptyNode);
    const markup = renderEvidence("A", currentArtifact, emptyNode);

    expect(markup).toContain("No metrics were captured for this operator in this phase.");
    expect(markup).not.toContain("Exact value");
  });
});

describe("Phase Pair view-scoped completeness", () => {
  test("reports Raw and Projection completeness independently in Evidence Overview", () => {
    const { evidence, leftArtifact } = mismatchedEvidence();
    const markup = renderCompare(evidence);
    const row = overviewRow(markup, leftArtifact.artifactId);
    const cells = tableCells(row);

    expect(cells).toHaveLength(5);
    expect(cells[0]).toContain("Complete");
    expect(cells[1]).toContain("Truncated");
  });

  test("labels a Map panel from its truncated Projection rather than its complete Raw capture", () => {
    const { evidence } = mismatchedEvidence();
    const markup = renderTwinCanvas(evidence, "map");
    const panel = artifactPanel(markup, "A");
    const picker = artifactPicker(panel);
    const surface = openingTag(panel, "role", "region");
    const surfaceLabel = attributeOf(surface, "aria-label");

    expect(picker).toContain("Projection");
    expect(picker).toContain("Truncated");
    expect(picker).not.toContain(">Complete<");
    expect(surfaceLabel).toContain("Map");
    expect(surfaceLabel).toContain("Projection");
    expect(surfaceLabel).toContain("Truncated");
  });

  test("fails a requested Map closed to explicitly complete Raw evidence when one Projection is absent", () => {
    const { evidence, leftArtifact } = mismatchedEvidence();
    const withoutProjection: PlanArtifact = {
      ...leftArtifact,
      projections: [],
    };
    const markup = renderTwinCanvas({
      ...evidence,
      artifacts: [withoutProjection, evidence.artifacts[1]],
    }, "map");
    const panel = artifactPanel(markup, "A");
    const picker = artifactPicker(panel);
    const surface = openingTag(panel, "role", "region");
    const surfaceLabel = attributeOf(surface, "aria-label");

    expect(markup).not.toContain('aria-label="Operator map from typed Plan projection"');
    expect(markup.match(/role="region" aria-label="Raw Plan artifact for /g)).toHaveLength(2);
    expect(picker).toContain("Raw");
    expect(picker).toContain("Complete");
    expect(surfaceLabel).toContain("Raw");
    expect(surfaceLabel).toContain("Complete");
  });
});

function renderEvidence(
  side: "A" | "B",
  currentArtifact: PlanArtifact,
  currentNode: PlanProjectionNode,
) {
  return render(
    <PhasePairNodeEvidence
      side={side}
      artifact={currentArtifact}
      projection={currentArtifact.projections[0]}
      node={currentNode}
    />,
  );
}

function renderCompare(evidence: PlanEvidence) {
  return render(
    <PlanComparePane
      runId="run:phase-pair-completeness"
      evidence={evidence}
      height={420}
      onClose={() => {}}
    />,
  );
}

/**
 * Phase Pair intentionally opens on Evidence Overview. Override only its two
 * root presentation-state initializers so the same production component can
 * be exercised through pure SSR without adding a test-only production prop.
 */
function renderTwinCanvas(evidence: PlanEvidence, requestedView: "map" | "raw") {
  const originalUseState = React.useState;
  let stageOverridden = false;
  let viewOverridden = false;
  const useStateSpy = spyOn(React, "useState").mockImplementation(((initialState: unknown) => {
    if (!stageOverridden && initialState === "overview") {
      stageOverridden = true;
      return ["sideBySide", () => {}];
    }
    if (stageOverridden && !viewOverridden && typeof initialState === "function") {
      viewOverridden = true;
      return [requestedView, () => {}];
    }
    return originalUseState(initialState as never);
    // The stub answers only the two initializers this render reaches, so it is
    // deliberately not `useState`'s full generic surface.
  }) as unknown as typeof React.useState);

  try {
    const markup = renderCompare(evidence);
    if (!stageOverridden || !viewOverridden) {
      throw new Error("Phase Pair SSR state override did not reach Twin Canvas");
    }
    return markup;
  } finally {
    useStateSpy.mockRestore();
  }
}

function mismatchedEvidence() {
  const { leftNode, rightNode } = pairNodes();
  const leftArtifact = artifact("artifact:A", "Logical A", "truncated", leftNode);
  const rightArtifact = artifact("artifact:B", "Logical B", "truncated", rightNode);
  const evidence: PlanEvidence = {
    schemaVersion: 1,
    origin: "native",
    contract: "structured",
    producer: { namespace: "datafusion", engineVersion: "test" },
    limits: null,
    artifacts: [leftArtifact, rightArtifact],
    warnings: [],
  };
  return { evidence, leftArtifact };
}

/** One distinct operator selection for each side of the pair. */
function pairNodes() {
  return {
    leftNode: node({
      label: "A node",
      attributeValue: "left",
      metricValue: "1",
      metricLabel: "side=A",
      partition: 0,
    }),
    rightNode: node({
      label: "B node",
      attributeValue: "right",
      metricValue: "2",
      metricLabel: "side=B",
      partition: 1,
    }),
  };
}

function overviewRow(markup: string, artifactId: string) {
  return markup.match(new RegExp(
    `<tr[^>]*>[\\s\\S]*?<code>${escapeRegExp(artifactId)}</code>[\\s\\S]*?</tr>`,
  ))?.[0] ?? "";
}

function tableCells(row: string) {
  return [...row.matchAll(/<td[^>]*>([\s\S]*?)<\/td>/g)].map((match) => match[1]);
}

function artifactPanel(markup: string, side: "A" | "B") {
  return markup.match(new RegExp(
    `<article[^>]*aria-label="Artifact ${side}[^\"]*"[^>]*>[\\s\\S]*?</article>`,
  ))?.[0] ?? "";
}

function artifactPicker(panel: string) {
  return panel.match(
    /<label[^>]*>[\s\S]*?<\/label>/,
  )?.[0] ?? "";
}

function node({
  label,
  attributeValue,
  metricValue,
  metricLabel,
  partition,
}: {
  label: string;
  attributeValue: string;
  metricValue: string;
  metricLabel: string;
  partition: number;
}): PlanProjectionNode {
  const [labelName, labelValue] = metricLabel.split("=");
  return {
    id: "node-1",
    nativeKind: "FilterExec",
    nativeLabel: label,
    attributes: [{ name: "predicate", value: attributeValue }],
    metrics: [planMetric({
      name: "output_rows",
      value: metricValue,
      unit: "rows",
      scope: "operatorPartition",
      partition,
      labels: [{ name: labelName, value: labelValue }],
    })],
  };
}

function artifact(
  artifactId: string,
  nativeName: string,
  completeness: PlanProjection["completeness"],
  currentNode: PlanProjectionNode,
): PlanArtifact {
  return planArtifact({
    artifactId,
    nativeName,
    order: artifactId.endsWith("B") ? 1 : 0,
    projection: planProjection([currentNode], [], [currentNode.id], {
      artifactId,
      completeness,
    }),
  });
}
