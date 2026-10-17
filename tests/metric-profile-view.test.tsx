import { describe, expect, test } from "bun:test";
import { MetricProfileView as OperatorReading } from "../src/components/plan/MetricProfileView";
import { MetricProfileSequenceView as MetricProfileView } from "../src/components/plan/MetricProfileSequenceView";
import type { RunMetricsEvidence } from "../src/types";
import { mockRunMetrics, planObservation, planOperator } from "./planEvidenceFixtures";
import { englishMarkup, openingTag } from "./markupQueries";

describe("MetricProfileView accessibility contract", () => {
  test("renders a focusable labeled listbox with option semantics", () => {
    const markup = renderProfile(0);
    const list = openingTag(markup, "role", "listbox");

    expect(list).toContain('tabindex="0"');
    expect(list).toContain('aria-label="Operator observations for elapsed_compute');
    expect(list).toContain("aria-describedby=");
    expect(markup.match(/role="option"/g)?.length ?? 0).toBeGreaterThan(0);
    expect(markup).toContain('aria-posinset="1"');
    expect(markup).toContain('aria-setsize=');
    expect(markup).toContain('aria-selected="true"');
  });

  test("does not invent a selected option for an instance missing from the sequence", () => {
    // Instance 5, the RepartitionExec, times its work as `repartition_time`.
    expect(mockRunMetrics.operators[5]?.nativeKind).toBe("RepartitionExec");
    const markup = renderProfile(5);
    expect(markup.match(/role="option"[^>]*aria-selected="true"/g) ?? []).toHaveLength(0);
    expect(markup).toContain("8 observations reported by 8 of 9 operators");
  });

  test("a failed or canceled Run's Profile has no Results to total", () => {
    const markup = englishMarkup(<MetricProfileView metrics={mockRunMetrics} comparable={false} selectedInstance={null}
      onSelectInstance={() => {}} durationMs={null} totalRows={null} totalBatches={null} />);
    expect(markup).toContain("<strong>—</strong><span>result rows</span><small>no Results</small>");
    expect(markup).not.toContain("1,200");
    // Not complete: exact values only, in plan order.
    expect(markup).toContain("The capture is not complete, so relative ordering and bars are withheld.");
  });
});

function renderProfile(selectedInstance: number | null) {
  return englishMarkup(
    <MetricProfileView
      metrics={mockRunMetrics}
      comparable
      selectedInstance={selectedInstance}
      onSelectInstance={() => {}}
      durationMs={1_840}
      totalRows={1_200}
      totalBatches={12}
    />,
  );
}

describe("the operator reading's metric lists", () => {
  /** One instance: a time never recorded, two repeats of a partition's rows, and a Custom metric. */
  const metrics: RunMetricsEvidence = {
    operators: [planOperator({ instance: 0, observations: 4, implicit: true, nativeKind: "CoalescePartitionsExec" })],
    observations: [
      planObservation({ instance: 0, position: 0, name: "elapsed_compute", value: { variant: "elapsedCompute", nanos: "0" } }),
      planObservation({ instance: 0, position: 1, name: "output_rows", partition: 2, value: { variant: "outputRows", count: "7" } }),
      planObservation({ instance: 0, position: 2, name: "output_rows", partition: 2, value: { variant: "outputRows", count: "7" } }),
      planObservation({ instance: 0, position: 3, name: "engine_state", value: { variant: "custom" }, nativeDisplay: "ready/unknown" }),
    ],
    summaries: [],
  };

  test("each observation keeps its row, its partition and its exact value", () => {
    const markup = englishMarkup(<OperatorReading metrics={metrics} comparable selectedInstance={null}
      onSelectInstance={() => {}} durationMs={1} totalRows={1} totalBatches={1} part="operators" />);
    // The repeats are two rows, not one merged figure.
    expect(markup.match(/partition 2/g)).toHaveLength(2);
    // A time the engine did not record says so and keeps its exact 0.
    expect(markup).toContain('<em class="plan-metric-value plan-metric-not-recorded" title="0 · NOT RECORDED">not recorded</em>');
    // A Custom metric reads only as the engine displayed it.
    expect(markup).toContain("<code>ready/unknown</code>");
    expect(markup).toContain("all partitions");
    // An implicit wrapper is named as one.
    expect(markup).toContain("Prisena placed this wrapper exactly where the engine builds one.");
  });
});
