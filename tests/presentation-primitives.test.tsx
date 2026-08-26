import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { AccountAction } from "../src/components/primitives/AccountAction";
import { DrillLink } from "../src/components/primitives/DrillLink";
import { Spinner } from "../src/components/primitives/Spinner";
import { Tag } from "../src/components/primitives/Tag";
import { PlanEvidenceBadge } from "../src/components/plan/PlanEvidenceBadge";
import { I18nProvider } from "../src/i18n";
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
        <DrillLink aria-label="Open row group"><code>#4</code></DrillLink>
      </>,
    );

    expect(markup).toContain('class="tag tag--warning"');
    expect(markup).toContain('class="spinner" aria-hidden="true"');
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

  test("a card control names its kind, and only a retry may spend accent", () => {
    const render = (kind: Parameters<typeof AccountAction>[0]["kind"], label: string) =>
      renderToStaticMarkup(
        <I18nProvider>
          <AccountAction kind={kind} label={label} onInvoke={() => {}} />
        </I18nProvider>,
      );

    // The kind is what the reader is being offered, so it is in the markup
    // rather than only in the caller's wording.
    expect(render("retry", "Retry this read")).toContain('data-account-action="retry"');
    expect(render("back", "Back to Stream")).toContain('data-account-action="back"');
    expect(render("reveal", "Raw value")).toContain('data-account-action="reveal"');
    expect(render("openTab", "Open in a new Tab"))
      .toContain('data-account-action="openTab"');

    // Accent belongs to focus, selection, the primary action and drag feedback.
    // Only a retry is ever the primary action — it sits on a card whose reading
    // failed, where re-asking is the one thing the reader came to do.
    expect(render("retry", "Retry this read")).toContain("is-primary");
    for (const [kind, label] of [
      ["back", "Back to Stream"],
      ["reveal", "Raw value"],
      ["openTab", "Open in a new Tab"],
    ] as const) {
      expect(render(kind, label)).not.toContain("is-primary");
    }

    // A card too narrow to spell the label drops it, so the name has to be
    // carried by the control itself rather than by its text.
    const back = render("back", "Back to Stream");
    expect(back).toContain('aria-label="Back to Stream"');
    expect(back).toContain('title="Back to Stream"');
    expect(back).toContain("Back");
  });

  test("a card control that toggles the page says whether it is on", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider>
        <AccountAction kind="reveal" label="Raw value" pressed onInvoke={() => {}} />
      </I18nProvider>,
    );

    expect(markup).toContain('aria-pressed="true"');
  });
});
