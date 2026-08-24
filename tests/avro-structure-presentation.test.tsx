import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import {
  AvroStoredPayloadView,
  AvroStructureView,
} from "../src/components/avro/AvroStructureViews";
import { I18nProvider } from "../src/i18n";
import type {
  AvroInspectorActions,
  AvroInspectorData,
} from "../src/types";

const block = {
  blockReference: "avro-block-0",
  ordinal: 0,
  framingOffset: 240,
  payloadOffset: 242,
  storedBytes: 14,
  objectCount: 1,
  syncOffset: 256,
};

const detail = {
  block,
  storedSampleBase64: "QVZSTw==",
  sampledBytes: 4,
  sampleTruncated: true,
};

const data: AvroInspectorData = {
  targetKind: "avroFile",
  overview: {
    targetKind: "avroFile",
    sessionId: "session-avro",
    sourceName: "sample.avro",
    sourcePath: "/tmp/sample.avro",
    sourceRevision: "file:287:1",
    fileSize: 287,
    modifiedAt: "2026-08-24T00:00:00.000Z",
    sourceAccess: { kind: "local" },
    headerBytes: 240,
    codec: "zstandard",
    metadataEntryCount: 2,
    schemaNodeCount: 3,
    blockCount: 1,
    objectCount: 1,
    ownedStringBytes: 96,
  },
  header: {
    writerSchemaJson: '{"type":"record","name":"Row","fields":[{"name":"id","type":"int"}]}',
  },
  schema: {
    offset: 0,
    limit: 100,
    total: 3,
    items: [
      { pointer: "", kind: "record", name: "Row" },
      { pointer: "/fields/0", kind: "field", name: "id" },
      { pointer: "/fields/0/type", kind: "int" },
    ],
  },
  blocks: {
    offset: 0,
    limit: 100,
    total: 1,
    items: [block],
  },
  blockDetails: { 0: detail },
  blockDetail: {
    requestId: "avro-detail-1",
    subjectKey: "session",
    block: 0,
    data: detail,
    loading: false,
    error: null,
  },
  preview: null,
  pageDetail: null,
  query: null,
};

const actions = {
  targetKind: "avroFile",
  selectAvroBlock() {},
  async introspectAvroBlock() {},
} as unknown as AvroInspectorActions;

function render(
  route: Parameters<typeof AvroStructureView>[0]["route"],
  options: Partial<Parameters<typeof AvroStructureView>[0]> = {},
) {
  return renderToStaticMarkup(
    <I18nProvider>
      <AvroStructureView
        data={data}
        actions={actions}
        route={route}
        onOpenSchema={() => {}}
        onOpenBlocks={() => {}}
        onOpenStoredPayload={() => {}}
        onSchemaPageChange={() => {}}
        onBlockPageChange={() => {}}
        {...options}
      />
    </I18nProvider>,
  );
}

describe("Avro structure presentation", () => {
  test("uses the same Overview metric and evidence grammar as Parquet", () => {
    const markup = render({ page: "overview" });
    expect(markup).toContain("overview-metric-strip");
    expect(markup).toContain("structure-ledger");
    expect(markup).toContain("Object Container File");
    expect(markup).toContain("Writer Schema");
    expect(markup).toContain("Data Block directory");
    expect(markup).toContain("Open 1 Avro Data Blocks");
    expect(markup).not.toContain("definition-grid");
  });

  test("presents Header and Writer Schema as rich native evidence", () => {
    const header = render({ page: "header" });
    const schema = render({ page: "schema" });
    expect(header).toContain("Avro Header");
    expect(header).toContain("Writer Schema binding");
    expect(header).toContain("raw-evidence-block");
    expect(schema).toContain("virtual-table");
    expect(schema).toContain("Avro Writer Schema nodes");
    expect(schema).toContain("pager");
    expect(schema).not.toContain("data-table");
  });

  test("uses a paged virtual Data Block directory with an explicit drill affordance", () => {
    const markup = render({ page: "blocks" });
    expect(markup).toContain("Avro Data Blocks");
    expect(markup).toContain("virtual-table");
    expect(markup).toContain("pager");
    expect(markup).toContain("Open Avro Data Block 0");
    expect(markup).toContain("table-drill-link");
    expect(markup).not.toContain("table-link");
  });

  test("keeps Block Introspect structural and exposes only a Stored payload child", () => {
    const markup = render({ page: "block", block: 0 });
    expect(markup).toContain("Native OCF count and framing identity");
    expect(markup).not.toContain('data-data-action="introspect"');
    expect(markup).toContain("Bounded stored sample");
    expect(markup).toContain("On-disk prefix, not decoded objects");
    expect(markup).toContain("Inspect stored payload");
    expect(markup).not.toContain("Physical entries");
    expect(markup).not.toContain("definition-grid");
  });

  test("re-presents the retained Block sample without another read", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider>
        <AvroStoredPayloadView data={data} block={0} onBack={() => {}} />
      </I18nProvider>,
    );
    expect(markup).toContain("Byte sample viewer: Avro Data Block 0 stored payload");
    expect(markup).toContain("Back to Data Block");
    expect(markup).toContain(">41<");
    expect(markup).toContain(">56<");
    expect(markup).toContain(">52<");
    expect(markup).toContain(">4F<");
  });
});
