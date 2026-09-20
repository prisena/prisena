import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { inspectorApi } from "../src/api";
import { freshMockOverview } from "../src/api/browserFixtures";
import { mockCsvOverview } from "../src/api/formatBrowserFixtures";
import {
  normalizeQuickLookAccount,
  quickLookKey,
} from "../src/api/quickLookDecode";
import { browserCsvQuickLookAccount } from "../src/api/quickLookBrowserFixtures";
import { CsvStructureView } from "../src/components/csv/CsvStructureViews";
import { csvQuickLookSubject } from "../src/components/csv/quickLookCsv";
import { useQuickLookPicture } from "../src/components/quicklook/useQuickLookPicture";
import { I18nProvider } from "../src/i18n";
import type {
  CsvFileRoute,
  CsvInspectorActions,
  CsvInspectorData,
  QuickLookRequest,
} from "../src/types";

const data: CsvInspectorData = {
  quickLook: {},
  targetKind: "csvFile",
  overview: {
    targetKind: "csvFile",
    sessionId: "session-csv",
    sourceName: "sample.csv",
    sourcePath: "/tmp/sample.csv",
    sourceRevision: "file:47:1",
    fileSize: 47,
    modifiedAt: "2026-08-24T00:00:00.000Z",
    sourceAccess: { kind: "local" },
    warnings: [],
    rowCount: 2,
    columnCount: 3,
    bom: "absent",
    recordEnding: "LF",
    fields: ["id", "name", "note"],
    contract: {
      contractId: "csv-standard-v1",
      encoding: "UTF-8",
      delimiter: ",",
      quote: "double quote",
      escape: "doubled quote",
      header: "required",
      comments: "none",
      emptyField: "empty string",
      schema: "all Utf8",
    },
  },
  preview: null,
  pageDetail: null,
  query: null,
};

function render(route: CsvFileRoute) {
  return renderToStaticMarkup(
    <I18nProvider>
      <CsvStructureView data={data} route={route} />
    </I18nProvider>,
  );
}

describe("CSV structure presentation", () => {
  test("composes the Overview as one Account Grid page", () => {
    const markup = render({ page: "overview" });

    expect(markup).toContain("account-page csv-overview-page");
    // Identity stays TargetHeader, so readiness and revision survive the shell.
    expect(markup).toContain("source-heading is-csvFile");
    // Silence is the ready state: a published page already says its snapshot
    // was admitted, so no positive readiness tag restates it (2026-09-06).
    expect(markup).not.toContain("Metadata ready");
    expect(markup).toContain("file:47:1");

    expect(markup).toContain("account-page__claims");
    expect(markup).toContain("overview-metric-strip");
    expect(markup.match(/role="listitem"/g)?.length).toBe(4);
    expect(markup).toContain("Rows");
    expect(markup).toContain("Columns");
    expect(markup).toContain("Record ending");
    expect(markup).toContain("File size");

    expect(markup).toContain("CSV read contract");
    expect(markup).toContain("One fixed interpretation shared by Preview and Query");
    expect(markup).toContain("Logical rows");
    expect(markup).toContain("Text envelope");
    expect(markup).toContain("csv-standard-v1");
    expect(markup).toContain("id");
    expect(markup).toContain("name");
    expect(markup).toContain("note");
    expect(markup).not.toContain("definition-grid");
  });

  test("every account card declares coverage, and evidence cards declare provenance", () => {
    const markup = render({ page: "overview" });

    const cards = markup.match(/class="account-card /g)?.length ?? 0;
    const coverageChips = markup.match(/account-chip--coverage/g)?.length ?? 0;
    expect(cards).toBe(4);
    // The coverage chip is what makes a card a declared evidence scope, so it
    // is not optional: one per card, always.
    expect(coverageChips).toBe(cards);

    // The Read Contract is neither decoder-native nor account-derived — it is
    // the versioned interpretation Prisena fixes.
    expect(markup).toContain("application contract");
    expect(markup).toContain("decoder native");
  });

  test("states that CSV has no substructure rather than showing an empty collection", () => {
    const markup = render({ page: "overview" });

    expect(markup).toContain("Physical structure");
    expect(markup).toContain("not applicable");
    expect(markup).toContain("CSV declares no substructure");
    // A format that is flat is not a format that failed: the reason reads
    // as declared, never as a warning or a zero.
    expect(markup).toContain("account-chip--coverage is-declared");
    expect(markup).not.toContain("is-warning");
    // A reason is the whole account, so the card renders no body at all —
    // an empty one would restate the absence its coverage already explained.
    const physical = markup.slice(markup.indexOf('aria-label="Physical structure"'));
    expect(physical).not.toContain("account-card__body");
  });

  test("presents the fixed Read Contract on its own subject page", () => {
    const markup = render({ page: "contract" });

    expect(markup).toContain("account-page csv-contract-page");
    // A child route's subject names itself; its ancestry is the Breadcrumb's.
    expect(markup).toContain("account-subject");
    expect(markup).toContain("csv-standard-v1");
    expect(markup).toContain("Contract identity");
    expect(markup).toContain("CSV syntax");
    expect(markup).toContain("Logical interpretation");
    expect(markup).toContain("UTF-8");
    expect(markup).toContain("double quote");
    expect(markup).toContain("doubled quote");
    expect(markup).toContain("empty string");
    expect(markup).toContain("all Utf8");
    expect(markup).not.toContain("definition-grid");
    expect(markup).not.toContain("Blocks");
    expect(markup).not.toContain("Pages");
    expect(markup).not.toContain("Introspect");
  });
});

/**
 * CSV's half of the Quick Look wiring (ADR-0087).
 *
 * CSV is the format whose picture is an absence with a reason, and the reason
 * is the format's rather than the reader's: `csv-standard-v1` declares rows and
 * columns and no physical layer beneath them, so there is nothing to cross. The
 * card is still the page's first account, because "there is no picture here,
 * and this is why" answers the same question every other format's matrix
 * answers.
 */

const targetRequest: QuickLookRequest = { subject: { kind: "target" }, detail: "folded" };
const csvAccount = browserCsvQuickLookAccount(targetRequest);

const quickLookActions = new Proxy({}, {
  get: () => () => undefined,
}) as CsvInspectorActions;

function renderWithPicture(route: CsvFileRoute): string {
  function Page() {
    const picture = useQuickLookPicture({
      subject: csvQuickLookSubject(route),
      quickLook: {
        [quickLookKey(targetRequest)]: {
          requestId: "quick-look-fixture",
          request: targetRequest,
          data: csvAccount,
          loading: false,
          error: null,
        },
      },
      actions: quickLookActions,
      expanded: [],
      hoverKey: null,
    });
    return <CsvStructureView data={data} route={route} picture={picture} />;
  }
  return renderToStaticMarkup(<I18nProvider locale="en"><Page /></I18nProvider>);
}

describe("CSV under the Quick Look picture", () => {
  test("draws the target's account on both of its pages", () => {
    // Both pages are readings of the same whole, and there is no second node to
    // address, so both ask for the same account.
    for (const page of ["overview", "contract"] as const) {
      expect(csvQuickLookSubject({ page })).toEqual({ kind: "target" });
    }
  });

  test("answers `notApplicable` with the format's own reason", () => {
    expect(csvAccount.coverage).toEqual({
      kind: "notApplicable",
      reason: "CSV declares no physical substructure",
    });
    expect(csvAccount.rows).toEqual([]);
    expect(csvAccount.columns).toEqual([]);
    expect(csvAccount.cells).toEqual([]);
    expect(csvAccount.ribbon).toBeNull();
    // It still decodes through the strict decoder the native payload uses.
    expect(normalizeQuickLookAccount(JSON.parse(JSON.stringify(csvAccount))).coverage)
      .toEqual(csvAccount.coverage);
  });

  test("rejects a subject a CSV file never declares", () => {
    for (const detail of ["folded", "all"] as const) {
      expect(() => browserCsvQuickLookAccount({
        subject: { kind: "orcStripe", stripe: 0 },
        detail,
      })).toThrow();
    }
  });

  test("echoes the detail it was asked for and acts on neither", () => {
    // There is nothing to elide and nothing to un-elide, so both states of a
    // CSV target are the same reason.
    const whole = browserCsvQuickLookAccount({ ...targetRequest, detail: "all" });

    expect(csvAccount.detail).toBe("folded");
    expect(whole.detail).toBe("all");
    expect(whole.coverage).toEqual(csvAccount.coverage);
  });

  test("answers the CSV Session through the same seam a native read would", async () => {
    const overview = freshMockOverview(mockCsvOverview);
    const answered = await inspectorApi.getQuickLookAccount(
      overview.sessionId,
      targetRequest,
    );

    expect(answered.coverage).toEqual({
      kind: "notApplicable",
      reason: "CSV declares no physical substructure",
    });
  });

  test("opens the Overview with the card, and renders it with no body", () => {
    const markup = renderWithPicture({ page: "overview" });
    const cards = [...markup.matchAll(
      /<article class="account-card ([^"]*)" aria-label="([^"]*)"/g,
    )].map(([, classes, title]) => ({ title, footnote: classes.includes("is-body-none") }));
    const titles = cards.map((card) => card.title);

    // A reason with no picture is a footnote: it sorts after every account
    // that has a body, rather than leading a page it has nothing to show.
    const quickLook = titles.indexOf("Quick look");
    expect(quickLook).toBeGreaterThan(titles.indexOf("CSV read contract"));
    expect(cards.slice(0, quickLook).some((card) => card.footnote)).toBe(false);
    expect(titles.filter((title) => title === "Quick look")).toHaveLength(1);
    // A reason is the whole account, so the card renders no body at all.
    const card = markup.slice(markup.indexOf('aria-label="Quick look"'));
    expect(card.slice(0, card.indexOf("</article>"))).not.toContain("quick-look-grid");
    expect(markup).toContain("CSV declares no physical substructure");
  });
});
