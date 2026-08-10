import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import {
  ParquetDetailInspector,
  ParquetPageDetails,
} from "../src/components/parquet/ParquetDetailInspector";
import {
  ColumnChunkTable,
  RowGroupTable,
} from "../src/components/InspectorViews";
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
  InspectorUiState,
  ParquetInspectorData,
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
const data: ParquetInspectorData = {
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
    expect(markup).toContain("parquet-detail-surface is-tone-row-group");
    expect(markup).toContain("parquet-detail-header is-tone-row-group");
    expect(markup).toContain('data-card-count="3"');
    expect(markup).toContain("is-row-group parquet-detail-card");
    expect(markup).toContain("codicon-table");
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

  test("drills into a Row Group only through its ordinal button", () => {
    const ui: InspectorUiState = {
      activeSection: "row-groups",
      selectedRowGroup: null,
      selectedColumn: null,
      queryDraft: "SELECT * FROM data",
      busy: null,
      error: null,
      errorCategory: null,
    };
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <RowGroupTable data={data} ui={ui} actions={actions} height={96} />
      </I18nProvider>,
    );

    expect(markup).toContain('role="table" aria-label="Parquet row groups"');
    expect(markup).not.toContain('role="grid" aria-label="Parquet row groups"');
    expect(markup).not.toContain("aria-activedescendant");
    expect(markup).not.toContain("aria-selected");
    expect(markup.match(/aria-label="Open Row Group #[0-9]+"/g))
      .toHaveLength(data.rowGroups.length);
    expect(markup).toContain('class="table-drill-link"');
    expect(markup).toContain('aria-label="Sort current window by RG"');
    expect(markup).toContain('aria-label="Resize RG column"');
  });

  test("shows Column Chunk statistics and each auxiliary-structure state", () => {
    const markup = renderInspector({
      activeSection: "columns",
      selectedRowGroup: 0,
      selectedColumn: chunks[0],
    });

    expect(markup).toContain("Native Column Chunk metadata");
    expect(markup).toContain("parquet-detail-surface is-tone-column");
    expect(markup).toContain("parquet-detail-header is-tone-column");
    expect(markup).toContain('data-card-count="4"');
    expect(markup).toContain("is-column parquet-detail-card");
    expect(markup).toContain("is-data parquet-detail-card");
    expect(markup).toContain("is-file parquet-detail-card");
    expect(markup).toContain("is-schema parquet-detail-card");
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
    expect(markup).toContain("parquet-detail-surface is-tone-page is-page");
    expect(markup).toContain("parquet-detail-header is-tone-page");
    expect(markup).toContain('data-card-count="4"');
    expect(markup).toContain("is-page parquet-detail-card");
    expect(markup).toContain("Physical ordinal");
    expect(markup).toContain("Data Page ordinal");
    expect(markup).toContain("Parquet Offset Index");
    expect(markup).toContain("No Run or Plan is created");
    expect(markup).toContain("Physical Page #1 header");
  });

  test("marks full storage type pairs for overflow-aware scrolling in bounded Column cards", () => {
    const ui: InspectorUiState = {
      activeSection: "columns",
      selectedRowGroup: 0,
      selectedColumn: null,
      queryDraft: "SELECT * FROM data",
      busy: null,
      error: null,
      errorCategory: null,
    };
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <ColumnChunkTable data={data} ui={ui} actions={actions} height={220} />
      </I18nProvider>,
    );

    expect(markup).toContain("storage-type-pair is-scrollable");
    expect(markup).not.toContain('role="region"');
    expect(markup).not.toContain('tabindex="0"');
    expect(markup).toContain(
      'aria-label="BYTE_ARRAY → Dictionary(Int8, Utf8)"',
    );
    expect(markup).toContain(">Dictionary(Int8, Utf8)</code>");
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
