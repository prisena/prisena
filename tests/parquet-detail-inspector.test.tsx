import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import {
  ParquetDetailInspector,
  ParquetPageDecodedEntriesView,
  ParquetPageDetailEvidence,
  ParquetPageDetails,
  ParquetPhysicalValueProvenance,
  matchingParquetPageDetailState,
  parquetPageDetailIdentity,
} from "../src/components/parquet/ParquetDetailInspector";
import { ByteSampleView } from "../src/components/parquet/ByteSampleView";
import { ParquetPageTable } from "../src/components/parquet/ParquetPageViews";
import { I18nProvider } from "../src/i18n";
import {
  makeMockColumnChunks,
  makeMockParquetPageDetail,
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
  dismissPageDetail() {},
  async loadPreview() {},
  dismissPreview() {},
  updateQueryDraft() {},
  async runQuery() {},
  async loadQuickLook() {},
  expandQuickLook() {},
  setQuickLookHover() {},
  setQuickLookRowFilter() {},
};

const chunks = makeMockColumnChunks(0);
const data: ParquetInspectorData = {
  quickLook: {},
  targetKind: "parquetFile",
  overview: mockOverview,
  rowGroups: [mockRowGroups[0]],
  rowGroupOffset: 0,
  rowGroupLimit: 100,
  rowGroupTotal: mockRowGroups.length,
  columnPaths: {},
  columnChunks: {
    0: {
      status: "available",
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
  test("presents one bounded byte sample as selectable Hex and ASCII evidence", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <ByteSampleView
          evidence={{
            subject: "On-disk Page payload",
            hex: "50 72 69 73 65 6e 61 00 20 64 61 74 61 20 70 61 67 65",
            retainedBytes: 18,
            codec: "ZSTD",
          }}
        />
      </I18nProvider>,
    );

    expect(markup).toContain('aria-label="Byte sample viewer: On-disk Page payload"');
    expect(markup.match(/aria-label="Select byte \+[0-9A-F]+:/g)).toHaveLength(18);
    expect(markup).toContain("+0000");
    expect(markup).toContain("+0010");
    expect(markup).toContain("Prisena. data pa");
    expect(markup).toContain("<dd><code>0x50</code></dd>");
    expect(markup).toContain("<dd>80</dd>");
    expect(markup).toContain("<dd><code>01010000</code></dd>");
    // The codec is the one reading here that the card above cannot state, so it
    // is all the legend carries — and it wears storage semantics rather than
    // borrowing the shape of the badges it used to sit among.
    expect(markup).toContain(
      // One namespace class, no family class: ADR-0093. The mark is an <svg>
      // from the registry rather than a per-codec colour on the text.
      'class="storage-codec-tag storage-mark--compression-codec"',
    );
    expect(markup).not.toContain('<span class="tag tag--neutral">ZSTD</span>');
  });

  test("leaves the card and the shell to say what they have already said", () => {
    // Everything below was on screen twice. The subject and the retained count
    // are the card's title and coverage chip; the representation and the row
    // width are the columns the reader is looking at; the truncation is in the
    // same coverage chip with a figure attached; and the way back is the
    // breadcrumb and the Outline, both of which outlive any card.
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <ByteSampleView
          evidence={{
            subject: "On-disk Page payload",
            hex: "50 72 69 73 65 6e 61",
            retainedBytes: 7,
            codec: "ZSTD",
          }}
        />
      </I18nProvider>,
    );

    expect(markup).not.toContain(">On-disk Page payload<");
    expect(markup).not.toContain("retained of");
    expect(markup).not.toContain("HEX + ASCII");
    expect(markup).not.toContain("16 bytes / row");
    expect(markup).not.toContain("Bounded prefix only");
    expect(markup).not.toContain("Back to Page");
    expect(markup).not.toContain("autofocus");
    // The badge row is gone rather than emptied, so no `Tag` survives it.
    expect(markup).not.toContain('class="tag');
  });

  test("keeps the legend to readings a card can hold, so a codecless sample has none", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <ByteSampleView
          evidence={{
            subject: "Encoded value stream",
            hex: "50 72 69 73",
            retainedBytes: 4,
          }}
        />
      </I18nProvider>,
    );

    expect(markup).not.toContain("byte-sample-view__legend");
    expect(markup).toContain("byte-sample-view__table");
  });

  test("keeps duplicate evidence surfaces local to their full Page owner", () => {
    const page = makeMockParquetPages(0, 6)[1];
    const detail: ParquetPageDetail = {
      evidenceOrigin: "native",
      rowGroup: page.rowGroup,
      column: page.column,
      page: page.ordinal,
      columnPath: chunks[6].path,
      physicalType: "INT64",
      physicalTypeFamily: "number",
      maxDefinitionLevel: 0,
      maxRepetitionLevel: 0,
      header: {
        kind: "dataPageV1",
        fileOffset: 4096,
        headerBytes: 42,
        compressedBytes: 4,
        uncompressedBytes: 4,
      },
      storage: {
        codec: "UNCOMPRESSED",
        compressionApplied: false,
        onDiskPrefixHex: "01020304",
        sampledBytes: 4,
        sampleTruncated: false,
      },
      layout: { sections: [] },
      decodedEntries: {
        status: "available",
        total: 0,
        items: [],
        truncated: false,
        byteLimited: false,
      },
      warnings: [],
    };
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <ParquetPageDetailEvidence
          ownerKey="file-tab-a"
          subjectKey="file:walk-a"
          detail={detail}
          page={page}
          onInspectStoredBytes={() => {}}
          embedded
        />
      </I18nProvider>,
    );

    expect(parquetPageDetailIdentity("file-tab-a", "file:walk-a", page)).not.toBe(
      parquetPageDetailIdentity("file-tab-b", "file:walk-b", page),
    );
    expect(markup.match(/>Inspect bytes</g)).toHaveLength(1);
  });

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
    expect(markup.match(/structure-ledger__group is-/g)).toHaveLength(3);
    expect(markup).toContain("structure-ledger__group is-row-group");
    expect(markup).toContain("workbench-icon--rowGroup");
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
    expect(markup).toContain("parquet-detail-surface is-tone-column");
    expect(markup).toContain("parquet-detail-header is-tone-column");
    expect(markup.match(/structure-ledger__group is-/g)).toHaveLength(4);
    expect(markup).toContain("structure-ledger__group is-column");
    expect(markup).toContain("structure-ledger__group is-data");
    expect(markup).toContain("structure-ledger__group is-file");
    expect(markup).toContain("structure-ledger__group is-schema");
    expect(markup).toContain("Statistics");
    expect(markup).toContain("Minimum");
    expect(markup).toContain("Maximum");
    expect(markup).toContain("Auxiliary structures");
    expect(markup).toContain("Column index");
    expect(markup).toContain("Offset index");
    expect(markup).toContain("Bloom filter");
    // Availability is evidence about what the writer wrote and what this
    // Session has read, not a health check: a structure that was never written
    // reads as an absent value, and a bound this Session has not crossed reads
    // as plain text. Neither borrows a warning.
    expect(markup.match(/Not loaded/g)).toHaveLength(2);
    expect(markup).toContain('<span class="structure-ledger__missing">Not present</span>');
    expect(markup).not.toContain("availability--");
    expect(markup).not.toContain("tag--warning");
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
    expect(markup).not.toContain("Open Physical entries to load bounded Page detail.");
    expect(markup).toContain("parquet-detail-surface is-tone-page is-page");
    expect(markup).toContain("parquet-detail-header is-tone-page");
    expect(markup.match(/structure-ledger__group is-/g)).toHaveLength(4);
    expect(markup).toContain("structure-ledger__group is-page");
    expect(markup).toContain("Physical ordinal");
    expect(markup).toContain("Data Page ordinal");
    expect(markup).toContain("evidence-kind-badge is-dataPageV1");
    expect(markup).toContain("workbench-icon--dataFile");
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
    expect(matchingParquetPageDetailState(retainedA, page, subjectB)).toBeNull();
  });

  test("keeps equal standalone Page coordinates local to their owning File Tab", () => {
    const page = makeMockParquetPages(0, 6)[1];

    expect(parquetPageDetailIdentity("file-tab-a", "session", page)).not.toBe(
      parquetPageDetailIdentity("file-tab-b", "session", page),
    );
  });

  test("shows an explicit empty row range without inventing first–first", () => {
    const page = {
      ...makeMockParquetPages(0, 6)[1],
      firstRowIndex: 100,
      rowCount: 0,
    };
    const ui: InspectorUiState = {
      quickLookExpanded: [],
      quickLookHover: null,
      quickLookRowFilter: {},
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
            status: "available",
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
      physicalTypeFamily: "binary",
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
            physicalValueOrdinal: 0,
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
          embedded
        />
      </I18nProvider>,
    );
    const introspectMarkup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <ParquetPageDetailEvidence
          ownerKey="file-tab-a"
          subjectKey="session"
          page={page}
          detail={detail}
          onInspectStoredBytes={() => {}}
          embedded
        />
      </I18nProvider>,
    );
    const decodedMarkup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <ParquetPageDecodedEntriesView detail={detail} />
      </I18nProvider>,
    );
    const provenanceMarkup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <ParquetPhysicalValueProvenance detail={detail} compact />
      </I18nProvider>,
    );

    expect(overviewMarkup).not.toContain("On-disk Page payload");
    expect(overviewMarkup).not.toContain("Decoded physical entries");
    expect(introspectMarkup).toContain("On-disk Page payload");
    expect(introspectMarkup).toContain("not decoded values");
    expect(introspectMarkup).toContain("Codec-decoded Page payload layout");
    expect(introspectMarkup).toContain("Definition-level stream");
    expect(introspectMarkup).toContain("Encoded value stream");
    expect(introspectMarkup).toContain("28 b5 2f fd 00 58");
    expect(introspectMarkup).toContain("Inspect bytes");
    expect(introspectMarkup.match(/>Inspect bytes</g)).toHaveLength(1);
    expect(introspectMarkup).not.toContain("Inspect bytes: Definition-level stream");
    expect(introspectMarkup).not.toContain("parquet-page-detail__hex-inline-action");
    expect(introspectMarkup).toContain('data-payload-section="compressed"');
    expect(introspectMarkup).toContain("ZSTD-compressed bytes");
    expect(introspectMarkup).toContain("section boundaries appear only after codec decoding");
    expect(introspectMarkup).toContain("BYTE_ARRAY");
    expect(introspectMarkup).toContain("ZSTD");
    expect(introspectMarkup).toContain("Decoded physical entries");
    expect(decodedMarkup).toContain("Decoded physical entries");
    expect(decodedMarkup).toContain("Decoded physical value");
    expect(decodedMarkup).not.toContain("Physical value provenance");
    expect(decodedMarkup).not.toContain("Definition levels decide whether an entry consumes a physical value.");
    expect(decodedMarkup).not.toContain("Page value stream");
    expect(provenanceMarkup).toContain("Physical value provenance");
    expect(provenanceMarkup).toContain("Definition levels decide whether an entry consumes a physical value.");
    expect(provenanceMarkup).toContain("Page value stream");
    expect(provenanceMarkup).toContain("Defined entries consume the next value from this Page&#x27;s single encoded value stream");
    expect(provenanceMarkup).toContain("is-context-rail");
    expect(decodedMarkup).not.toContain("Shared value stream");
    expect(decodedMarkup).toContain("yellow");
    expect(decodedMarkup).toContain("No physical value at this definition level");
    expect(decodedMarkup).toContain('data-column-tone="page"');
    expect(decodedMarkup).toContain('data-column-tone="metadata"');
    expect(decodedMarkup).not.toContain('data-column-tone="encoded"');
    expect(decodedMarkup).toContain("Physical value ordinal");
    expect(decodedMarkup).toContain("Page-local ordinal among present decoded physical values");
    expect(decodedMarkup).toContain("not a Dictionary index or byte offset");
    expect(decodedMarkup).toContain("exact encoded bytes are not mapped");
    expect(decodedMarkup).toContain('title="Physical value ordinal #0 · RLE_DICTIONARY · Page-local ordinal among present decoded physical values; not a Dictionary index or byte offset; exact encoded bytes are not mapped."');
    expect(decodedMarkup).toContain('aria-label="Physical value ordinal #0 · RLE_DICTIONARY · Page-local ordinal among present decoded physical values; not a Dictionary index or byte offset; exact encoded bytes are not mapped."');
    expect(decodedMarkup).toContain('tabindex="0"');
    expect(decodedMarkup).not.toContain("<small>Shared Page stream");
    expect(decodedMarkup).toContain("No physical value ordinal");
    expect(decodedMarkup).toContain(">#0</strong>");
    expect(decodedMarkup).not.toContain("Value #0");
    expect(decodedMarkup).not.toContain("Encoded source");
    expect(decodedMarkup).toContain('data-column-tone="derived"');
    expect(decodedMarkup).not.toContain("Sort current window by Repetition level");
    expect(decodedMarkup).toContain("Sort current window by Definition level");
    expect(decodedMarkup).not.toContain("Raw values");

    const nestedDetail: ParquetPageDetail = {
      ...detail,
      maxRepetitionLevel: 1,
    };
    const nestedMarkup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <ParquetPageDecodedEntriesView detail={nestedDetail} />
      </I18nProvider>,
    );
    const nestedProvenanceMarkup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <ParquetPhysicalValueProvenance detail={nestedDetail} compact />
      </I18nProvider>,
    );
    expect(nestedMarkup).not.toContain("Repetition-level stream");
    expect(nestedProvenanceMarkup).toContain("Repetition-level stream");
    expect(nestedProvenanceMarkup).toContain("Definition-level stream");
    expect(nestedProvenanceMarkup.match(/>RLE<\/span>/g)).toHaveLength(2);

    const flatMarkup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <ParquetPageDecodedEntriesView
          detail={{
            ...detail,
            maxDefinitionLevel: 0,
            // Only an available reading holds entries, so the flattening is
            // narrowed rather than spread across a union whose other member has
            // no `items` at all.
            decodedEntries: detail.decodedEntries.status === "available"
              ? {
                  ...detail.decodedEntries,
                  items: detail.decodedEntries.items.map((entry) => ({
                    ...entry,
                    definitionLevel: undefined,
                    repetitionLevel: undefined,
                    physicalValuePresent: true,
                  })),
                }
              : detail.decodedEntries,
          }}
        />
      </I18nProvider>,
    );
    expect(flatMarkup).not.toContain("Sort current window by Repetition level");
    expect(flatMarkup).not.toContain("Sort current window by Definition level");
    expect(flatMarkup).not.toContain("Not applicable");

    const uncompressedMarkup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <ParquetPageDetailEvidence
          ownerKey="file-tab-a"
          subjectKey="session"
          page={page}
          detail={{
            ...detail,
            storage: {
              ...detail.storage,
              codec: "UNCOMPRESSED",
              compressionApplied: false,
              onDiskPrefixHex: "02010000aabb",
            },
          }}
          onInspectStoredBytes={() => {}}
          embedded
        />
      </I18nProvider>,
    );
    expect(uncompressedMarkup).toContain('data-payload-section="definitionLevels"');
    expect(uncompressedMarkup).toContain('data-payload-section="encodedValues"');
    expect(uncompressedMarkup).toContain("Colors map stored bytes");
  });

  test("labels Page-local physical value ordinals without inventing Dictionary indices", () => {
    const base = makeMockParquetPageDetail(6, 0, 1);
    const decodedEntries: ParquetPageDetail["decodedEntries"] = {
      status: "available",
      total: 4,
      items: [
        {
          position: 0,
          physicalValueOrdinal: 0,
          physicalValuePresent: true,
          decodedPhysicalValue: "same-value",
          displayTruncated: false,
        },
        {
          position: 1,
          physicalValueOrdinal: 1,
          physicalValuePresent: true,
          decodedPhysicalValue: "same-value",
          displayTruncated: false,
        },
        {
          position: 2,
          physicalValuePresent: true,
          decodedPhysicalValue: "ordinal-not-reported",
          displayTruncated: false,
        },
        {
          position: 3,
          physicalValuePresent: false,
          displayTruncated: false,
        },
      ],
      truncated: false,
      byteLimited: false,
    };

    for (const encoding of ["PLAIN", "RLE_DICTIONARY"]) {
      const markup = renderToStaticMarkup(
        <I18nProvider locale="en">
          <ParquetPageDecodedEntriesView
            detail={{
              ...base,
              maxDefinitionLevel: 1,
              header: { ...base.header, valueEncoding: encoding },
              decodedEntries,
            }}
          />
        </I18nProvider>,
      );

      expect(markup).toContain("Physical value ordinal");
      expect(markup).toContain(">#0</strong>");
      expect(markup).toContain(">#1</strong>");
      expect(markup.match(/>same-value<\/code>/g)).toHaveLength(2);
      expect(markup).toContain(
        `title="Physical value ordinal #0 · ${encoding} · Page-local ordinal among present decoded physical values; not a Dictionary index or byte offset; exact encoded bytes are not mapped."`,
      );
      expect(markup).toContain(
        `aria-label="Physical value ordinal #1 · ${encoding} · Page-local ordinal among present decoded physical values; not a Dictionary index or byte offset; exact encoded bytes are not mapped."`,
      );
      expect(markup).toContain(
        `title="Physical value ordinal Not reported · ${encoding} · Page-local ordinal among present decoded physical values; not a Dictionary index or byte offset; exact encoded bytes are not mapped."`,
      );
      expect(markup).toContain(">No physical value ordinal</strong>");
      expect(markup).not.toContain("Value #0");
      expect(markup).not.toContain("storage-encoding-tag");
    }
  });
});

function renderInspector(
  overrides: Pick<
    InspectorUiState,
    "activeSection" | "selectedRowGroup" | "selectedColumn"
  >,
) {
  const ui: InspectorUiState = {
    quickLookExpanded: [],
    quickLookHover: null,
    quickLookRowFilter: {},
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
