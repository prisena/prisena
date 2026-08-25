import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import {
  ColumnChunkTable,
  OverviewPanel,
  SchemaTree,
} from "../src/components/parquet/ParquetStructureViews";
import { ParquetPageTable } from "../src/components/parquet/ParquetPageViews";
import { I18nProvider } from "../src/i18n";
import { mockOverview } from "../src/mockData";
import type {
  InspectorUiState,
  ParquetInspectorActions,
  ParquetInspectorData,
} from "../src/types";

const idleUi: InspectorUiState = {
  busy: null,
  selectedRowGroup: null,
  selectedColumn: null,
  selectedParquetPage: null,
};

const actions = new Proxy({}, {
  get: () => () => undefined,
}) as ParquetInspectorActions;

describe("Parquet structure presentation", () => {
  test("gives every reported structure notice a home, not just the first", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <OverviewPanel overview={{
          ...mockOverview,
          warnings: [
            "Bloom filters are not present in 12/12 leaf columns",
            "Offset Index is absent for column trip_distance",
            "Column Index page bounds are unordered in Row Group 7",
          ],
        }} />
      </I18nProvider>,
    );

    expect(markup).toContain("3 structure notices");
    expect(markup).toContain('<details class="evidence-warnings is-standalone"');
    expect(markup).toContain("<summary>All 3 structure notices</summary>");
    for (const warning of [
      "Bloom filters are not present in 12/12 leaf columns",
      "Offset Index is absent for column trip_distance",
      "Column Index page bounds are unordered in Row Group 7",
    ]) {
      expect(markup).toContain(warning);
    }
    expect(markup.match(/<li>/g)).toHaveLength(3);
  });

  test("keeps a single notice in its headline without a list that repeats it", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <OverviewPanel overview={mockOverview} />
      </I18nProvider>,
    );

    expect(markup).toContain("1 structure notice");
    expect(markup).toContain("Bloom filters are not present in 12/12 leaf columns");
    expect(markup).not.toContain("evidence-warnings");
  });

  test("reads field repetition as the declared property it is, not a judgement", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <SchemaTree schema={mockOverview.schema} />
      </I18nProvider>,
    );

    expect(markup).toContain("REQUIRED");
    expect(markup).toContain("OPTIONAL");
    // Raw Tag is reserved for status and judgement. A tone toned off the value
    // said REQUIRED and OPTIONAL differ in standing rather than in declaration.
    expect(markup).not.toContain('<span class="tag tag--accent">OPTIONAL</span>');
    expect(markup).not.toContain('<span class="tag tag--neutral">REQUIRED</span>');
    expect(markup).not.toContain('class="tag');
    // The two type layers keep their storage semantics.
    expect(markup).toContain("storage-type-tag");
  });

  test("announces every in-place table replacement as a live status", () => {
    const busyColumns = renderToStaticMarkup(
      <I18nProvider locale="en">
        <ColumnChunkTable
          data={{ rowGroups: [], columnChunks: {} } as unknown as ParquetInspectorData}
          ui={{ ...idleUi, busy: "columns" }}
          actions={actions}
        />
      </I18nProvider>,
    );
    const busyPages = renderToStaticMarkup(
      <I18nProvider locale="en">
        <ParquetPageTable
          page={undefined}
          ui={{ ...idleUi, busy: "pages" }}
          actions={actions}
        />
      </I18nProvider>,
    );

    expect(busyColumns).toContain('<span class="loading-label" role="status">');
    expect(busyPages).toContain('<span class="loading-label" role="status">');
  });
});
