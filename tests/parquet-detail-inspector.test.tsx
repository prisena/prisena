import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import {
  ParquetDetailInspector,
  ParquetPageDecodedEntriesView,
  ParquetPageDetails,
  matchingParquetPageDetailState,
  normalizeParquetPageDetailRequestIdentity,
  parquetPageDetailIdentity,
  shouldRequestParquetPageDetail,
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
  ParquetPageDetail,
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
  async loadParquetPageDetail() {},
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
  pageDetail: null,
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
          ownerKey="file-tab-a"
          subjectKey="session"
          page={page}
          columnPath={chunks[6].path}
          embedded
        />
      </I18nProvider>,
    );

    expect(markup).toContain("Physical order includes Dictionary and Index Pages");
    expect(markup).not.toContain('role="tablist" aria-label="Physical Page views"');
    expect(markup).not.toContain(">Page Detail</button>");
    expect(markup).toContain("Reading bounded Page Detail evidence…");
    expect(markup).toContain("parquet-detail-surface is-tone-page is-page");
    expect(markup).toContain("parquet-detail-header is-tone-page");
    expect(markup).toContain('data-card-count="4"');
    expect(markup).toContain("is-page parquet-detail-card");
    expect(markup).toContain("Physical ordinal");
    expect(markup).toContain("Data Page ordinal");
    expect(markup).toContain("parquet-page-kind-badge is-dataPageV1");
    expect(markup).toContain("codicon-file-binary");
    expect(markup).toContain("compression-ratio-indicator");
    expect(markup).toContain("Parquet Offset Index");
    expect(markup).toContain("Bounded rows for this physical Page");
    expect(markup).toContain("Physical Page #1 header");
  });

  test("hides retained Detail state when the Page address changes", () => {
    const page = makeMockParquetPages(0, 6)[1];
    expect(matchingParquetPageDetailState({
      requestId: "old-page",
      subjectKey: "page:0:6:0",
      rowGroup: page.rowGroup,
      column: page.column,
      page: 0,
      data: null,
      loading: false,
      error: null,
    }, page, "session")).toBeNull();
  });

  test("treats the same physical ordinal in two Paimon data files as different Page Detail subjects", () => {
    const page = makeMockParquetPages(0, 6)[1];
    const subjectA = "file:walk-file-a";
    const subjectB = "file:walk-file-b";
    const ownerKey = "file-tab-a";
    const pageA = `${ownerKey}:${subjectA}:${page.rowGroup}:${page.column}:${page.ordinal}`;
    const pageB = `${ownerKey}:${subjectB}:${page.rowGroup}:${page.column}:${page.ordinal}`;
    const retainedA = {
      requestId: "page-detail-a",
      subjectKey: subjectA,
      rowGroup: page.rowGroup,
      column: page.column,
      page: page.ordinal,
      data: null,
      loading: true,
      error: null,
    };

    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <ParquetPageDetails
          ownerKey={ownerKey}
          subjectKey={subjectB}
          page={page}
          columnPath={chunks[6].path}
          embedded
        />
      </I18nProvider>,
    );

    expect(markup).toContain(`data-page-identity="${pageB}"`);
    expect(shouldRequestParquetPageDetail(null, pageA, pageB)).toBeTrue();
    expect(matchingParquetPageDetailState(retainedA, page, subjectB)).toBeNull();
  });

  test("keeps equal standalone Page coordinates local to their owning File Tab", () => {
    const page = makeMockParquetPages(0, 6)[1];

    expect(parquetPageDetailIdentity("file-tab-a", "session", page)).not.toBe(
      parquetPageDetailIdentity("file-tab-b", "session", page),
    );
  });

  test("coalesces a Page Detail selection until its lazy request settles", () => {
    const pageIdentity = "0:6:1";
    expect(shouldRequestParquetPageDetail(null, null, pageIdentity)).toBeTrue();
    expect(shouldRequestParquetPageDetail(
      null,
      pageIdentity,
      pageIdentity,
    )).toBeFalse();
    expect(shouldRequestParquetPageDetail({
      requestId: "loading-page-detail",
      subjectKey: "page:0:6:1",
      rowGroup: 0,
      column: 6,
      page: 1,
      data: null,
      loading: true,
      error: null,
    }, null, pageIdentity)).toBeFalse();
    expect(shouldRequestParquetPageDetail({
      requestId: "failed-page-detail",
      subjectKey: "session",
      rowGroup: 0,
      column: 6,
      page: 1,
      data: null,
      loading: false,
      error: "The bounded read failed.",
    }, null, pageIdentity)).toBeFalse();
  });

  test("does not let an orphaned A request suppress Detail after A to B to A navigation", () => {
    const pageA = "file:subject:0:6:1";
    const pageB = "file:subject:0:6:2";
    let renderedPageIdentity = pageA;
    let requestedPageIdentity: string | null = pageA;

    requestedPageIdentity = normalizeParquetPageDetailRequestIdentity(
      requestedPageIdentity,
      renderedPageIdentity,
      pageB,
    );
    renderedPageIdentity = pageB;
    requestedPageIdentity = normalizeParquetPageDetailRequestIdentity(
      requestedPageIdentity,
      renderedPageIdentity,
      pageA,
    );

    expect(requestedPageIdentity).toBeNull();
    expect(shouldRequestParquetPageDetail(
      null,
      requestedPageIdentity,
      pageA,
    )).toBeTrue();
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
        <ParquetPageDetails
          ownerKey="file-tab-a"
          subjectKey="session"
          page={page}
          columnPath={chunks[6].path}
          embedded
        />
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

  test("presents bounded Page payload, level, and decoded physical evidence honestly", () => {
    const page = makeMockParquetPages(0, 6)[1];
    const detail: ParquetPageDetail = {
      evidenceOrigin: "native",
      rowGroup: page.rowGroup,
      column: page.column,
      page: page.ordinal,
      columnPath: chunks[6].path,
      physicalType: "BYTE_ARRAY",
      maxDefinitionLevel: 1,
      maxRepetitionLevel: 0,
      header: {
        kind: "dataPageV1",
        fileOffset: 4096,
        headerBytes: 42,
        compressedBytes: 512,
        uncompressedBytes: 1536,
        valueEncoding: "RLE_DICTIONARY",
        definitionLevelEncoding: "RLE",
        repetitionLevelEncoding: "RLE",
        numValues: 2,
        numRows: 2,
        numNulls: 1,
        crc: 4_294_967_295,
      },
      storage: {
        codec: "ZSTD",
        compressionApplied: true,
        compressionRatio: 3,
        onDiskPrefixHex: "28 b5 2f fd 00 58",
        sampledBytes: 6,
        sampleTruncated: true,
      },
      layout: {
        sections: [
          {
            kind: "definitionLevels",
            encoding: "RLE",
            decompressedOffset: 0,
            byteLength: 4,
            encodedPrefixHex: "02 01",
            sampledBytes: 2,
            sampleTruncated: false,
          },
          {
            kind: "encodedValues",
            encoding: "RLE_DICTIONARY",
            decompressedOffset: 4,
            byteLength: 12,
            encodedPrefixHex: "01 00 01",
            sampledBytes: 3,
            sampleTruncated: true,
          },
        ],
      },
      decodedEntries: {
        status: "available",
        total: 2,
        items: [
          {
            position: 0,
            repetitionLevel: 0,
            definitionLevel: 1,
            physicalValuePresent: true,
            decodedPhysicalValue: "yellow",
            displayTruncated: false,
          },
          {
            position: 1,
            repetitionLevel: 0,
            definitionLevel: 0,
            physicalValuePresent: false,
            displayTruncated: false,
          },
        ],
        truncated: false,
        byteLimited: false,
      },
      warnings: ["The encoded prefix is bounded."],
    };
    const overviewMarkup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <ParquetPageDetails
          ownerKey="file-tab-a"
          subjectKey="session"
          page={page}
          columnPath={chunks[6].path}
          detailState={{
            requestId: "page-detail",
            subjectKey: "session",
            rowGroup: page.rowGroup,
            column: page.column,
            page: page.ordinal,
            data: detail,
            loading: false,
            error: null,
          }}
          embedded
        />
      </I18nProvider>,
    );
    const decodedMarkup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <ParquetPageDecodedEntriesView detail={detail} />
      </I18nProvider>,
    );

    expect(overviewMarkup).toContain("On-disk Page payload");
    expect(overviewMarkup).toContain("not decoded values");
    expect(overviewMarkup).toContain("Codec-decoded Page payload layout");
    expect(overviewMarkup).toContain("Definition-level stream");
    expect(overviewMarkup).toContain("Encoded value stream");
    expect(overviewMarkup).toContain("28 b5 2f fd 00 58");
    expect(overviewMarkup).toContain('data-payload-section="compressed"');
    expect(overviewMarkup).toContain("ZSTD-compressed bytes");
    expect(overviewMarkup).toContain("section boundaries appear only after codec decoding");
    expect(overviewMarkup).toContain("BYTE_ARRAY");
    expect(overviewMarkup).toContain("ZSTD");
    expect(overviewMarkup).not.toContain("Decoded physical entries");
    expect(decodedMarkup).toContain("Decoded physical entries");
    expect(decodedMarkup).toContain("Decoded physical value");
    expect(decodedMarkup).toContain("Encoded source (shared)");
    expect(decodedMarkup).toContain("Shared value stream");
    expect(decodedMarkup).toContain("yellow");
    expect(decodedMarkup).toContain("No physical value at this definition level");
    expect(decodedMarkup).toContain('data-column-tone="page"');
    expect(decodedMarkup).toContain('data-column-tone="metadata"');
    expect(decodedMarkup).toContain('data-column-tone="encoded"');
    expect(decodedMarkup).toContain('data-column-tone="derived"');
    expect(decodedMarkup).not.toContain("Sort current window by Repetition level");
    expect(decodedMarkup).toContain("Sort current window by Definition level");
    expect(decodedMarkup).not.toContain("Raw values");

    const flatMarkup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <ParquetPageDecodedEntriesView
          detail={{
            ...detail,
            maxDefinitionLevel: 0,
            decodedEntries: {
              ...detail.decodedEntries,
              items: detail.decodedEntries.status === "available"
                ? detail.decodedEntries.items.map((entry) => ({
                    ...entry,
                    definitionLevel: undefined,
                    repetitionLevel: undefined,
                    physicalValuePresent: true,
                  }))
                : [],
            },
          }}
        />
      </I18nProvider>,
    );
    expect(flatMarkup).not.toContain("Sort current window by Repetition level");
    expect(flatMarkup).not.toContain("Sort current window by Definition level");
    expect(flatMarkup).not.toContain("Not applicable");

    const uncompressedMarkup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <ParquetPageDetails
          ownerKey="file-tab-a"
          subjectKey="session"
          page={page}
          columnPath={chunks[6].path}
          detailState={{
            requestId: "page-detail",
            subjectKey: "session",
            rowGroup: page.rowGroup,
            column: page.column,
            page: page.ordinal,
            data: {
              ...detail,
              storage: {
                ...detail.storage,
                codec: "UNCOMPRESSED",
                compressionApplied: false,
                onDiskPrefixHex: "02010000aabb",
              },
            },
            loading: false,
            error: null,
          }}
          embedded
        />
      </I18nProvider>,
    );
    expect(uncompressedMarkup).toContain('data-payload-section="definitionLevels"');
    expect(uncompressedMarkup).toContain('data-payload-section="encodedValues"');
    expect(uncompressedMarkup).toContain("Colors map stored bytes");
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
