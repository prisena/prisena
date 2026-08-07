import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import {
  ParquetDetailInspector,
  ParquetPageDetails,
} from "../src/components/parquet/ParquetDetailInspector";
import { ParquetPageTable } from "../src/components/parquet/ParquetPageViews";
import { I18nProvider } from "../src/i18n";
import {
  makeMockColumnChunks,
  makeMockParquetPages,
  mockOverview,
  mockRowGroups,
} from "../src/mockData";
import type {
  InspectorActions,
  InspectorData,
  InspectorUiState,
} from "../src/types";

const actions: InspectorActions = {
  targetKind: "parquetFile",
  async pickFile() {},
  selectSection() {},
  async loadRowGroupPage() {},
  async selectRowGroup() {},
  async loadColumnChunkPage() {},
  selectColumn() {},
  async loadParquetPagePage() {},
  selectParquetPage() {},
  async loadPreview() {},
  dismissPreview() {},
  updateQueryDraft() {},
  async runQuery() {},
};

const chunks = makeMockColumnChunks(0);
const data: InspectorData = {
  targetKind: "parquetFile",
  overview: mockOverview,
  rowGroups: [mockRowGroups[0]],
  rowGroupOffset: 0,
  rowGroupLimit: 100,
  rowGroupTotal: mockRowGroups.length,
  columnChunks: {
    0: {
      offset: 0,
      limit: 100,
      total: chunks.length,
      items: chunks,
    },
  },
  pages: {},
  preview: null,
  query: null,
};

describe("ParquetDetailInspector", () => {
  test("keeps Overview anchored to the Document instead of a latent Row Group", () => {
    const markup = renderInspector({
      activeSection: "overview",
      selectedRowGroup: 0,
      selectedColumn: null,
    });

    expect(markup).toContain("Target identity");
    expect(markup).toContain("panel__semantic-label--metadata");
    expect(markup).toContain("Source Revision");
    expect(markup).toContain("Parquet footer");
    expect(markup).not.toContain("Manifest object");
    expect(markup).not.toContain("Object #0");
    expect(evidencePath(markup)).not.toContain("<button");
  });

  test("renders native Row Group structure and a real drill-down action", () => {
    const markup = renderInspector({
      activeSection: "row-groups",
      selectedRowGroup: 0,
      selectedColumn: null,
    });

    expect(markup).toContain("Native Row Group metadata");
    expect(markup).toContain("Total byte size");
    expect(markup).toContain("Index coverage");
    expect(markup).toContain("Bloom coverage");
    expect(markup).toContain("pickup_at ASC NULLS LAST");
    expect(markup).toContain("sorting-direction-label__direction is-asc");
    expect(markup).toContain("sorting-direction-label__nulls is-last");
    expect(markup).toContain(">Inspect column chunks</button>");
    expect(markup).not.toContain("More inspector actions");
    expect(evidencePath(markup)).not.toContain("<button");
  });

  test("shows Column Chunk statistics and each auxiliary-structure state", () => {
    const markup = renderInspector({
      activeSection: "columns",
      selectedRowGroup: 0,
      selectedColumn: chunks[0],
    });

    expect(markup).toContain("Native Column Chunk metadata");
    expect(markup).toContain("Statistics");
    expect(markup).toContain("Minimum");
    expect(markup).toContain("Maximum");
    expect(markup).toContain("Auxiliary structures");
    expect(markup).toContain("Column index");
    expect(markup).toContain("Offset index");
    expect(markup).toContain("Bloom filter");
    expect(markup.match(/availability--notloaded/g)).toHaveLength(2);
    expect(markup.match(/availability--notpresent/g)).toHaveLength(1);
    expect(markup).toContain("compression-ratio-indicator");
    expect(markup).not.toContain("Back to Row Group");
    expect(evidencePath(markup)).not.toContain("<button");
  });

  test("labels absent statistics without inventing a typed value", () => {
    const markup = renderInspector({
      activeSection: "columns",
      selectedRowGroup: 0,
      selectedColumn: { ...chunks[0], min: "", max: "—", nullCount: null },
    });

    expect(markup.match(/Not reported/g)).toHaveLength(3);
  });

  test("distinguishes a physical Page ordinal from its Data Page ordinal", () => {
    const page = makeMockParquetPages(0, 6)[1];
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <ParquetPageDetails
          page={page}
          columnPath={chunks[6].path}
          embedded
        />
      </I18nProvider>,
    );

    expect(markup).toContain("Physical order includes Dictionary and Index Pages");
    expect(markup).toContain("Physical ordinal");
    expect(markup).toContain("Data Page ordinal");
    expect(markup).toContain("Parquet Offset Index");
    expect(markup).toContain("No Run or Plan is created");
    expect(markup).toContain("Physical Page #1 header");
  });

  test("shows an explicit empty row range without inventing first–first", () => {
    const page = {
      ...makeMockParquetPages(0, 6)[1],
      firstRowIndex: 100,
      rowCount: 0,
    };
    const ui: InspectorUiState = {
      activeSection: "columns",
      selectedRowGroup: 0,
      selectedColumn: chunks[6],
      queryDraft: "SELECT * FROM data",
      busy: null,
      error: null,
      errorCategory: null,
    };
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <ParquetPageDetails page={page} columnPath={chunks[6].path} embedded />
        <ParquetPageTable
          page={{
            rowGroup: 0,
            column: 6,
            offset: 0,
            limit: 100,
            total: 1,
            items: [page],
            warnings: [],
          }}
          ui={ui}
          actions={actions}
        />
      </I18nProvider>,
    );

    expect(markup.match(/0 rows/g)).toHaveLength(2);
    expect(markup).not.toContain("100–100");
  });
});

function renderInspector(
  overrides: Pick<
    InspectorUiState,
    "activeSection" | "selectedRowGroup" | "selectedColumn"
  >,
) {
  const ui: InspectorUiState = {
    ...overrides,
    queryDraft: "SELECT * FROM data",
    busy: null,
    error: null,
    errorCategory: null,
  };
  return renderToStaticMarkup(
    <I18nProvider locale="en">
      <ParquetDetailInspector data={data} ui={ui} actions={actions} />
    </I18nProvider>,
  );
}

function evidencePath(markup: string) {
  return markup.match(/<div class="evidence-path">[\s\S]*?<\/div>/)?.[0] ?? "";
}
