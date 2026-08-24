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
  test("uses the Parquet Overview grammar for format-native CSV evidence", () => {
    const markup = render({ page: "overview" });

    expect(markup).toContain("overview-panel csv-overview-panel");
    expect(markup).toContain("overview-metric-strip");
    expect(markup.match(/role="listitem"/g)?.length).toBe(4);
    expect(markup).toContain("Rows");
    expect(markup).toContain("Columns");
    expect(markup).toContain("Record ending");
    expect(markup).toContain("File size");
    expect(markup).toContain("structure-ledger");
    expect(markup).toContain("CSV read contract");
    expect(markup).toContain("Logical rows");
    expect(markup).toContain("Text envelope");
    expect(markup).toContain("csv-standard-v1");
    expect(markup).toContain("id");
    expect(markup).toContain("name");
    expect(markup).toContain("note");
    expect(markup).not.toContain("definition-grid");
  });

  test("presents the fixed Read Contract as grouped evidence without inventing physical levels", () => {
    const markup = render({ page: "contract" });

    expect(markup).toContain("native-detail-page csv-contract-page");
    expect(markup).toContain("structure-ledger");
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
