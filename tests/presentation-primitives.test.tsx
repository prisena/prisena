import { describe, expect, test } from "bun:test";
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { AccountAction } from "../src/components/primitives/AccountAction";
import {
  AccountCard,
  CoverageChip,
} from "../src/components/primitives/AccountCard";
import {
  AccountGridPage,
  RouteActionScope,
} from "../src/components/primitives/AccountGridPage";
import type { AccountBodyKind } from "../src/components/primitives/accountEvidence";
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
    // The mark is a component, not a character. It is the one place the
    // destination promise is drawn, so it is pinned by name.
    expect(markup).toContain('class="workbench-icon codicon codicon-chevron-right"');
    expect(markup).not.toContain("›");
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
    expect(render("reveal", "Raw value")).toContain('data-account-action="reveal"');
    expect(render("openTab", "Open in a new Tab"))
      .toContain('data-account-action="openTab"');

    // Accent belongs to focus, selection, the primary action and drag feedback.
    // Only a retry is ever the primary action — it sits on a card whose reading
    // failed, where re-asking is the one thing the reader came to do.
    expect(render("retry", "Retry this read")).toContain("is-primary");
    for (const [kind, label] of [
      ["reveal", "Raw value"],
      ["openTab", "Open in a new Tab"],
    ] as const) {
      expect(render(kind, label)).not.toContain("is-primary");
    }

    // A card too narrow to spell the label drops it, so the name has to be
    // carried by the control itself rather than by its text.
    const reveal = render("reveal", "Raw value");
    expect(reveal).toContain('aria-label="Raw value"');
    expect(reveal).toContain('title="Raw value"');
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

describe("the Account Grid's descent", () => {
  const card = (id: string, bodyKind: AccountBodyKind, body?: string) => (
    <AccountCard
      key={id}
      id={id}
      icon="evidence"
      tone="file"
      title={id}
      bodyKind={bodyKind}
      coverage={{ kind: "complete", retained: 1 }}
    >
      {body}
    </AccountCard>
  );

  const idsInOrder = (markup: string) =>
    [...markup.matchAll(/aria-label="([a-z-]+)"/g)].map((match) => match[1]);

  const page = (children: ReactNode) =>
    renderToStaticMarkup(<I18nProvider><AccountGridPage>{children}</AccountGridPage></I18nProvider>);

  test("orders accounts by how deep into the evidence their body reaches", () => {
    // Authored in the worst order a page could pick: the rawest evidence first
    // and the conclusions last.
    const markup = page([
      card("raw", "raw", "{}"),
      card("bytes", "bytes", "00"),
      card("collection", "collection", "rows"),
      card("fields", "fields", "links"),
      card("facts", "facts", "terms"),
    ]);

    expect(idsInOrder(markup)).toEqual([
      "facts",
      "fields",
      "collection",
      "bytes",
      "raw",
    ]);
  });

  test("keeps a picture at the shallow end, where the page put it", () => {
    // ADR-0087. A picture ties with `facts` because it reaches the same
    // distance into the evidence — both state conclusions about a whole — so
    // the sort's stability is what places it, and the page authoring it first
    // is what makes it first. Giving it a depth of its own would have made the
    // grammar decide an editorial question.
    const markup = page([
      card("collection", "collection", "rows"),
      card("picture", "picture", "matrix"),
      card("facts", "facts", "terms"),
    ]);

    expect(idsInOrder(markup)).toEqual(["picture", "facts", "collection"]);
    // Authored the other way round, the page's own order still stands.
    expect(idsInOrder(page([
      card("facts", "facts", "terms"),
      card("picture", "picture", "matrix"),
    ]))).toEqual(["facts", "picture"]);
    expect(markup).toContain("is-body-picture");
  });

  test("sorts a card that states a reason to the page's foot, whatever kind it declared", () => {
    // The card declares `collection` — it would render one if it had rows — but
    // it passed no children, so it states a reason instead and is a footnote.
    const markup = page([
      card("reason", "collection"),
      card("facts", "facts", "terms"),
    ]);

    expect(idsInOrder(markup)).toEqual(["facts", "reason"]);
    expect(markup).toContain("is-body-none");
    expect(markup).not.toContain("is-body-collection");
  });

  test("keeps the order a page authored between accounts of equal depth", () => {
    // Depth places the bands; within a band the page's own judgement stands.
    const markup = page([
      card("first", "facts", "terms"),
      card("second", "facts", "terms"),
      card("third", "facts", "terms"),
    ]);

    expect(idsInOrder(markup)).toEqual(["first", "second", "third"]);
  });

  test("reorders the DOM itself, never with CSS order", () => {
    // The shell claims reading order as the thing it owns. `order` would move a
    // card for the eye while leaving it where it was for a screen reader and
    // for the Tab key, so the sort has to reach the markup.
    const markup = page([
      card("collection", "collection", "rows"),
      card("facts", "facts", "terms"),
    ]);

    expect(markup.indexOf('aria-label="facts"')).toBeLessThan(
      markup.indexOf('aria-label="collection"'),
    );
    expect(markup).not.toContain("order:");
  });
});

describe("the identity bar's actions", () => {
  const card = (id: string) => (
    <AccountCard
      key={id}
      id={id}
      icon="evidence"
      tone="file"
      title={id}
      bodyKind="facts"
      coverage={{ kind: "complete", retained: 1 }}
    >
      terms
    </AccountCard>
  );

  const shell = (node: ReactNode) =>
    renderToStaticMarkup(<I18nProvider>{node}</I18nProvider>);

  const bar = (markup: string) =>
    markup.slice(
      markup.indexOf('class="account-page__identity"'),
      markup.indexOf('class="account-page__grid"'),
    );

  test("puts a route's actions in the bar rather than a strip of its own", () => {
    // The route knows which actions this page offers; only the shell knows
    // where they go. Before this the route drew a strip above the page, which
    // spent a band on one right-aligned button directly over the bar's own
    // right-aligned tags.
    const markup = shell(
      <RouteActionScope actions={<button type="button" id="route-action">Preview</button>}>
        <AccountGridPage identity={<h1>subject</h1>}>{card("facts")}</AccountGridPage>
      </RouteActionScope>,
    );

    expect(bar(markup)).toContain('id="route-action"');
    expect(markup.match(/id="route-action"/g)).toHaveLength(1);
  });

  test("seats a page's own action beside the route's, the route's leading", () => {
    // A Preview reads the whole subject the bar names; a page's own action is
    // always narrower than that, so it follows.
    const markup = shell(
      <RouteActionScope actions={<button type="button" id="route-action">Preview</button>}>
        <AccountGridPage
          identity={<h1>subject</h1>}
          actions={<button type="button" id="page-action">Introspect</button>}
        >
          {card("facts")}
        </AccountGridPage>
      </RouteActionScope>,
    );
    const identity = bar(markup);

    expect(identity).toContain('id="route-action"');
    expect(identity).toContain('id="page-action"');
    expect(identity.match(/class="account-page__actions"/g)).toHaveLength(1);
    expect(identity.indexOf('id="route-action"'))
      .toBeLessThan(identity.indexOf('id="page-action"'));
  });

  test("opens a bar for actions on a page that declares no identity", () => {
    const markup = shell(
      <RouteActionScope actions={<button type="button" id="route-action">Preview</button>}>
        <AccountGridPage>{card("facts")}</AccountGridPage>
      </RouteActionScope>,
    );

    expect(markup).toContain('class="account-page__identity"');
    expect(bar(markup)).toContain('id="route-action"');
  });

  test("does not repeat the route's actions in a shell nested inside a card", () => {
    // A format view can compose a second Account Grid inside a card. Both would
    // read the same context, and the reader would meet one Preview twice.
    const markup = shell(
      <RouteActionScope actions={<button type="button" id="route-action">Preview</button>}>
        <AccountGridPage identity={<h1>outer</h1>}>
          <AccountCard
            id="nested"
            icon="evidence"
            tone="file"
            title="nested"
            bodyKind="facts"
            coverage={{ kind: "complete", retained: 1 }}
          >
            <AccountGridPage identity={<h1>inner</h1>}>{card("inner-facts")}</AccountGridPage>
          </AccountCard>
        </AccountGridPage>
      </RouteActionScope>,
    );

    expect(markup.match(/id="route-action"/g)).toHaveLength(1);
    expect(bar(markup)).toContain('id="route-action"');
  });

  test("makes a chip's named operation the way to invoke it", () => {
    const invoked: string[] = [];
    const chip = (admit?: { operation: string; onActivate(): void }) => renderToStaticMarkup(
      <I18nProvider>
        <CoverageChip
          coverage={{ kind: "onDemand", reason: "admitted by Stream Introspect", admit }}
        />
      </I18nProvider>,
    );

    // Without an action the chip is a sentence, exactly as before.
    expect(chip()).toContain("admitted by Stream Introspect");
    expect(chip()).not.toContain("account-chip__admit");

    // With one, the operation it names becomes that operation — the page's own
    // control is still the primary offer; this is the same offer where the wait
    // is stated.
    const live = chip({ operation: "Introspect", onActivate: () => invoked.push("run") });
    expect(live).toContain("admitted by Stream <button");
    expect(live).toContain('class="account-chip__admit">Introspect</button>');
    // One inline context, because the chip is `inline-flex`: bare siblings
    // become flex items and the space between them is dropped.
    expect(live).toContain("account-chip__sentence");

    // A reason that does not contain the operation keeps its sentence rather
    // than losing it to a split that found nothing.
    const mismatched = renderToStaticMarkup(
      <I18nProvider>
        <CoverageChip
          coverage={{
            kind: "onDemand",
            reason: "admitted by a later read",
            admit: { operation: "Introspect", onActivate: () => {} },
          }}
        />
      </I18nProvider>,
    );
    expect(mismatched).toContain("admitted by a later read");
    expect(mismatched).not.toContain("account-chip__admit");
  });
});
