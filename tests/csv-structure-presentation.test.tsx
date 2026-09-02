import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { CsvStructureView } from "../src/components/csv/CsvStructureViews";
import { I18nProvider } from "../src/i18n";
import type { CsvFileRoute, CsvInspectorData } from "../src/types";

const data: CsvInspectorData = {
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
    expect(markup).toContain("Metadata ready");
    expect(markup).toContain("file:47:1");

    expect(markup).toContain("account-page__claims");
    expect(markup).toContain("overview-metric-strip");
    expect(markup.match(/role="listitem"/g)?.length).toBe(4);
    expect(markup).toContain("Rows");
    expect(markup).toContain("Columns");
    expect(markup).toContain("Record ending");
    expect(markup).toContain("File size");

    expect(markup).toContain("CSV read contract");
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
