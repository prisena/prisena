import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { DefinitionRows } from "../src/components/primitives/DefinitionRows";
import { DrillLink } from "../src/components/primitives/DrillLink";
import { Spinner } from "../src/components/primitives/Spinner";
import { Tag } from "../src/components/primitives/Tag";
import { PlanEvidenceBadge } from "../src/components/plan/PlanEvidenceBadge";
import { cx } from "../src/shared/classNames";
import { nextHorizontalIndex } from "../src/shared/keyboard";

describe("presentation primitives", () => {
  test("cx joins only present class names", () => {
    expect(cx("base", false, undefined, "active", null)).toBe("base active");
  });

  test("horizontal keyboard movement clamps to the collection", () => {
    expect(nextHorizontalIndex(1, "ArrowLeft", 3)).toBe(0);
    expect(nextHorizontalIndex(1, "ArrowRight", 3)).toBe(2);
    expect(nextHorizontalIndex(1, "Home", 3)).toBe(0);
    expect(nextHorizontalIndex(1, "End", 3)).toBe(2);
    expect(nextHorizontalIndex(0, "ArrowLeft", 3)).toBe(0);
    expect(nextHorizontalIndex(2, "ArrowRight", 3)).toBe(2);
    expect(nextHorizontalIndex(1, "Enter", 3)).toBeNull();
    expect(nextHorizontalIndex(0, "ArrowRight", 0)).toBeNull();
  });

  test("static primitives preserve semantic markup and existing chrome", () => {
    const markup = renderToStaticMarkup(
      <>
        <Tag tone="warning">Limited</Tag>
        <Spinner />
        <DefinitionRows rows={[["Rows", "42"]]} />
        <DrillLink aria-label="Open row group"><code>#4</code></DrillLink>
      </>,
    );

    expect(markup).toContain('class="tag tag--warning"');
    expect(markup).toContain('class="spinner" aria-hidden="true"');
    expect(markup).toContain('<dl class="definition-rows"><dt>Rows</dt><dd>42</dd></dl>');
    expect(markup).toContain('class="table-drill-link"');
    expect(markup).toContain('aria-label="Open row group"');
    expect(markup).toContain('<i aria-hidden="true">›</i>');
  });

  test("Plan evidence badge owns provenance and completeness classes", () => {
    const markup = renderToStaticMarkup(
      <PlanEvidenceBadge provenance="derived" completeness="truncated">
        Projection
      </PlanEvidenceBadge>,
    );

    expect(markup).toContain("plan-evidence-badge--derived");
    expect(markup).toContain("plan-evidence-badge--truncated");
    expect(markup).toContain("<i></i>Projection");
  });
});
