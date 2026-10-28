import { describe, expect, test } from "bun:test";
import type { ReactNode } from "react";
import { AccountAction } from "../src/components/primitives/AccountAction";
import {
  AccountCard,
  CoverageChip,
} from "../src/components/primitives/AccountCard";
import { AccountGridPage } from "../src/components/primitives/AccountGridPage";
import type { AccountBodyKind } from "../src/components/primitives/accountEvidence";
import { DrillLink } from "../src/components/primitives/DrillLink";
import { Spinner } from "../src/components/primitives/Spinner";
import { Tag } from "../src/components/primitives/Tag";
import { PlanEvidenceBadge } from "../src/components/plan/PlanEvidenceBadge";
import { cx } from "../src/shared/classNames";
import { englishMarkup as shell } from "./markupQueries";
import { stylesheet } from "./stylesheet";

const card = (id: string, bodyKind: AccountBodyKind, body?: ReactNode) => (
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

describe("presentation primitives", () => {
  test("cx joins only present class names", () => {
    expect(cx("base", false, undefined, "active", null)).toBe("base active");
  });

  test("static primitives preserve semantic markup and existing chrome", () => {
    const markup = shell(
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
    const markup = shell(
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
      shell(<AccountAction kind={kind} label={label} onInvoke={() => {}} />);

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
    const markup = shell(
      <AccountAction kind="reveal" label="Raw value" pressed onInvoke={() => {}} />,
    );

    expect(markup).toContain('aria-pressed="true"');
  });
});

describe("the Account Grid's descent", () => {
  const idsInOrder = (markup: string) =>
    [...markup.matchAll(/aria-label="([a-z-]+)"/g)].map((match) => match[1]);

  const page = (children: ReactNode) => shell(<AccountGridPage>{children}</AccountGridPage>);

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
});

describe("the identity bar's actions", () => {
  const bar = (markup: string) =>
    markup.slice(
      markup.indexOf('class="account-page__identity"'),
      markup.indexOf('class="account-page__grid"'),
    );
  test("puts a page's own actions in the bar rather than a strip of its own", () => {
    const markup = shell(
      <AccountGridPage
        identity={<h1>subject</h1>}
        actions={<button type="button" id="page-action">Cancel</button>}
      >
        {card("facts", "facts", "terms")}
      </AccountGridPage>,
    );
    const identity = bar(markup);

    expect(identity).toContain('id="page-action"');
    expect(identity.match(/class="account-page__actions"/g)).toHaveLength(1);
    expect(markup.match(/id="page-action"/g)).toHaveLength(1);
  });

  test("opens a bar for actions on a page that declares no identity, and none without actions", () => {
    const withActions = shell(
      <AccountGridPage actions={<button type="button" id="page-action">Cancel</button>}>
        {card("facts", "facts", "terms")}
      </AccountGridPage>,
    );
    expect(bar(withActions)).toContain('id="page-action"');
    const bare = shell(<AccountGridPage>{card("facts", "facts", "terms")}</AccountGridPage>);
    expect(bare).not.toContain("account-page__identity");
    expect(bare).not.toContain("account-page__actions");
  });

  test("wraps a page's reads under its subject rather than squeezing the name", () => {
    // Native acceptance of #525 found a narrow editor drawing the subject as
    // one letter beside its reads: the subject's flex basis is zero, so a bar
    // that only wrapped below a pane width never wrapped at all. The subject
    // now keeps a floor, which is what makes the bar wrap.
    const rule = (selector: string) => stylesheet.match(new RegExp(`\\n${selector.replace(".", "\\.")} \\{([^}]*)\\}`))?.[1] ?? "";
    expect(rule(".account-page__identity")).toContain("flex-wrap: wrap;");
    expect(rule(".account-subject")).toContain("min-width: min(100%, 11rem);");
  });

  test("starts wrapped actions on the page's text edge", () => {
    // A bar too narrow for the name and the page's actions wraps them under
    // the name. Pushed to the end of their own line they hung off the right,
    // on no edge anything else keeps; beside a subject they take no margin,
    // so they start under the emblem, on the figures' edge.
    const block = (selector: string) =>
      stylesheet.match(new RegExp(`\\n${selector.replace(/[.+]/g, "\\$&")} \\{([^}]*)\\}`))?.[1] ?? "";
    expect(block(".account-page__actions")).toContain("margin-inline-start: auto;");
    expect(block(".account-subject + .account-page__actions")).toContain("margin-inline-start: 0;");
  });

  test("shrinks a page's reads to the bar rather than running them past the pane", () => {
    // A Paimon data file's four reads, each as wide as "Captured original
    // manifest OCF", ran past a 510px pane: wrapped under the name, the row
    // kept every label whole and never shrank. It now shrinks to the bar,
    // still one row of one width, and a label that does not fit elides.
    // Every rule of exactly this selector: an action's tone has its own.
    const block = (selector: string) =>
      [...stylesheet.matchAll(new RegExp(`\\n${selector.replace(/[.()]/g, "\\$&")} \\{([^}]*)\\}`, "g"))]
        .map((rule) => rule[1]).join("");
    const actions = block(".account-page__actions:has(> .document-page-actions)");
    expect(actions).toContain("flex-shrink: 1;");
    expect(actions).toContain("min-width: 0;");
    expect(block(".document-page-actions")).toContain("grid-auto-columns: minmax(0, 1fr);");
    expect(block(".document-page-action")).toContain("min-width: 0;");
    expect(block(".document-page-action__label")).toContain("text-overflow: ellipsis;");
  });

  test("wraps a long coverage inside a spec line's label column", () => {
    // A canceled batch's `not applicable · No output batch was published.`
    // ran past the line's 236px label column into its facts: native
    // acceptance first saw it once #532 let the canceled page draw.
    const rule = stylesheet.match(
      /\.account-card:is\(\.is-body-facts, \.is-body-fields\) \.account-card__disclose > \.account-chip--coverage \{([^}]*)\}/,
    )?.[1] ?? "";
    expect(rule).toContain("white-space: normal;");
    expect(rule).toContain("max-width: 100%;");
  });

  test("a waiting chip states the wait as a sentence, never a control", () => {
    const chip = shell(<CoverageChip coverage={{ kind: "onDemand", reason: "admitted by Page Introspect" }} />);
    expect(chip).toContain("admitted by Page Introspect");
    expect(chip).not.toContain("<button");
  });

  test("states coverage only where it falls short (ADR-0157)", () => {
    // Complete is what an account is unless it says otherwise, so a complete
    // account draws no chip — on a card or anywhere else the chip is used.
    expect(shell(<CoverageChip coverage={{ kind: "complete", retained: 888 }} />)).toBe("");
    expect(shell(card("whole", "facts", <p>facts</p>))).not.toContain("account-chip--coverage");
    // Every shortfall still states itself, and so does a complete account
    // drawn from a larger population: it keeps less than exists.
    expect(shell(<CoverageChip coverage={{ kind: "complete", retained: 12, of: 20 }} />))
      .toContain("12 of 20 retained");
    expect(shell(<CoverageChip coverage={{ kind: "window", offset: 0, limit: 50, total: 2048 }} />))
      .toContain("account-chip--coverage");
    expect(shell(<CoverageChip coverage={{ kind: "loaded", loadedBytes: 16_384, totalBytes: 1_048_576 }} />))
      .toContain("16.0 KiB of 1.00 MiB loaded");
    expect(shell(<CoverageChip coverage={{ kind: "notApplicable", reason: "flat" }} />)).toContain("flat");
    expect(shell(<CoverageChip coverage={{ kind: "pending" }} />)).toContain("account-chip--coverage");
  });
});
