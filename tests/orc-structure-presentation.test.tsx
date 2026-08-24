import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import {
  OrcStoredPayloadView,
  OrcStructureView,
} from "../src/components/orc/OrcStructureViews";
import { I18nProvider } from "../src/i18n";
import type {
  OrcInspectorActions,
  OrcInspectorData,
  OrcStreamDetail,
} from "../src/types";

const detail: OrcStreamDetail = {
  stream: {
    streamReference: "orc-stream-0",
    stripeOrdinal: 0,
    streamOrdinal: 0,
    columnId: 1,
    kind: "ROW_INDEX",
    offset: 3,
    length: 11,
    section: "index",
    retainedEntryCount: 1,
  },
  storedSampleBase64: "T1JD",
  sampledBytes: 3,
  sampleTruncated: false,
  storageEntries: {
    offset: 0,
    limit: 100,
    total: 1,
    items: [{
      ordinal: 0,
      kind: "compressedChunk",
      streamRelativeOffset: 0,
      fileOffset: 3,
      headerBytes: 3,
      payloadBytes: 8,
      storedBytes: 11,
    }],
  },
  rowIndexEntries: {
    offset: 0,
    limit: 100,
    total: 1,
    items: [{ ordinal: 0, positions: [0, 4], valueCount: 2, hasNull: false }],
  },
  bloomEntries: { offset: 0, limit: 100, total: 0, items: [] },
  warnings: [],
};

const data: OrcInspectorData = {
  targetKind: "orcFile",
  overview: {
    targetKind: "orcFile",
    sessionId: "session-orc",
    sourceName: "sample.orc",
    sourcePath: "/tmp/sample.orc",
    sourceRevision: "file:345:1",
    fileSize: 345,
    modifiedAt: "2026-08-24T00:00:00.000Z",
    sourceAccess: { kind: "local" },
    rowCount: 2,
    compression: "ZSTD",
    compressionBlockSize: 262_144,
    typeCount: 3,
    stripeCount: 1,
    streamCount: 6,
    rowIndexStreams: 3,
    bloomStreams: 0,
    statisticRecords: 4,
    rowIndexCoverageRecords: 3,
    bloomCoverageRecords: 0,
    normalizedRecords: 20,
    userMetadataEntries: 0,
    ownedStringBytes: 24,
    formatVersion: [0, 12],
  },
  schema: {
    offset: 0,
    limit: 100,
    total: 3,
    items: [
      { columnId: 0, kind: "STRUCT", children: [1, 2] },
      { columnId: 1, fieldName: "id", kind: "INT", children: [] },
      { columnId: 2, fieldName: "name", kind: "STRING", children: [] },
    ],
  },
  stripes: {
    offset: 0,
    limit: 100,
    total: 1,
    items: [{
      stripeReference: "orc-stripe-0",
      ordinal: 0,
      offset: 3,
      indexBytes: 63,
      dataBytes: 17,
      footerBytes: 63,
      rows: 2,
      columnCount: 3,
      streamCount: 6,
    }],
  },
  columns: {
    0: {
      offset: 0,
      limit: 100,
      total: 3,
      items: [
        { columnReference: "orc-column-0", stripeOrdinal: 0, columnId: 0, encoding: "DIRECT" },
        { columnReference: "orc-column-1", stripeOrdinal: 0, columnId: 1, encoding: "DIRECT_V2" },
        { columnReference: "orc-column-2", stripeOrdinal: 0, columnId: 2, encoding: "DIRECT_V2" },
      ],
    },
  },
  streams: {
    "0:all": {
      offset: 0,
      limit: 100,
      total: 2,
      items: [
        detail.stream,
        {
          streamReference: "orc-stream-1",
          stripeOrdinal: 0,
          streamOrdinal: 1,
          columnId: 2,
          kind: "DATA",
          offset: 14,
          length: 17,
          section: "data",
        },
      ],
    },
    "0:1": {
      offset: 0,
      limit: 100,
      total: 1,
      items: [detail.stream],
    },
  },
  streamDetails: { "0:0": detail },
  streamDetail: {
    requestId: "orc-detail-1",
    subjectKey: "session",
    stripe: 0,
    stream: 0,
    offset: 0,
    limit: 100,
    data: detail,
    loading: false,
    error: null,
  },
  preview: null,
  pageDetail: null,
  query: null,
};

const actions = {
  targetKind: "orcFile",
  async loadSchemaPage() {},
  async loadStripePage() {},
  async selectStripe() {},
  async selectOrcColumn() {},
  selectOrcStream() {},
  async introspectOrcStream() {},
} as unknown as OrcInspectorActions;

function render(route: Parameters<typeof OrcStructureView>[0]["route"]) {
  return renderToStaticMarkup(
    <I18nProvider>
      <OrcStructureView data={data} actions={actions} route={route} />
    </I18nProvider>,
  );
}

describe("ORC structure presentation", () => {
  test("uses the same Overview metric and evidence grammar as Parquet", () => {
    const markup = render({ page: "overview" });
    expect(markup).toContain("overview-metric-strip");
    expect(markup).toContain("structure-ledger");
    expect(markup).toContain("Rows");
    expect(markup).toContain("Stripes");
    expect(markup).toContain("Types");
    expect(markup).not.toContain("Row groups");
  });

  test("uses virtualized, paged native collections with explicit drill affordances", () => {
    const schema = render({ page: "schema" });
    const stripes = render({ page: "stripes" });
    expect(schema).toContain("virtual-table");
    expect(schema).toContain("ORC Schema");
    expect(stripes).toContain("virtual-table");
    expect(stripes).toContain("Open Stripe 0");
  });

  test("gives Stripe, Column, and Stream their own evidence hierarchy", () => {
    const stripe = render({ page: "stripe", stripe: 0 });
    const column = render({ page: "column", stripe: 0, column: 1 });
    const stream = render({ page: "stream", stripe: 0, stream: 0 });
    expect(stripe).toContain("Stripe identity");
    expect(stripe).toContain("ORC Columns");
    expect(stripe).toContain("ORC Streams");
    expect(column).toContain("Column 1");
    expect(column).not.toContain("Column 2");
    expect(stream).toContain("Row Index entries");
    expect(stream).toContain("Stored payload");
    expect(stream).not.toContain('aria-label="ORC Row Index entries"');
    expect(stream).not.toContain('aria-label="ORC Bloom entries"');
    for (const orphan of ["definition-grid", "data-table", "table-link", "table-scroll"]) {
      expect(`${stripe}${column}${stream}`).not.toContain(orphan);
    }
  });

  test("re-presents the retained Stream sample without another read", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider>
        <OrcStoredPayloadView data={data} stripe={0} stream={0} onBack={() => {}} />
      </I18nProvider>,
    );
    expect(markup).toContain("Byte sample viewer: ORC ROW_INDEX Stream");
    expect(markup).toContain("Back to Stream");
    expect(markup).toContain(">4F<");
    expect(markup).toContain(">52<");
    expect(markup).toContain(">43<");
  });
});
