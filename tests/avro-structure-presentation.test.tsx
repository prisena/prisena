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
    expect(header).toContain("readonly-json-viewer");
    expect(header).not.toContain("raw-evidence-block");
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
    expect(markup).toContain("Bounded stored sample");
    expect(markup).toContain("On-disk prefix, not decoded objects");
    // The Block page offers no inline Introspect: the sample is already
    // retained, so its only affordance re-presents those bytes rather than
    // reading again. Same control and same wording as the Parquet byte viewer
    // and the ORC Stream page, so one affordance does not read three ways.
    expect(markup).not.toContain("data-data-action");
    expect(markup).toContain("ghost-button");
    expect(markup).toContain("Inspect bytes");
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

  // An OCF header always declares its codec, entry count, and writer schema,
  // so a projection that did not read the overview must not report their
  // absence as the source staying silent. Under a Paimon table the nested Avro
  // arena carries no overview at all, which is where this used to read
  // "Not reported" — an assertion about the file that was simply false.
  test("says where an overview-only reading is taken rather than claiming the source withheld it", () => {
    const nested = { ...data, overview: null };

    const header = render({ page: "header" }, { data: nested });
    expect(header).toContain("Read on the Avro file");
    expect(header).not.toContain("Not reported");

    const blockPage = render({ page: "block", block: 0 }, { data: nested });
    expect(blockPage).toContain("Read on the Avro file");
    expect(blockPage).not.toContain("Not reported");

    // The standalone target still states the readings themselves.
    expect(render({ page: "header" })).toContain("zstandard");
    expect(render({ page: "header" })).not.toContain("Read on the Avro file");
  });
});
