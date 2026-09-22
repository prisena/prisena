import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import {
  AvroStoredPayloadView,
  AvroStructureView,
} from "../src/components/avro/AvroStructureViews";
import { I18nProvider } from "../src/i18n";
import type {
  AvroFileRoute,
  AvroInspectorActions,
  AvroInspectorData,
  InspectionSessionBinding,
} from "../src/types";
import {
  avroFrontendModule,
  createCompleteFormatFrontendsForTest,
  createReducedFormatFrontendsForTest,
  type FormatCapabilities,
} from "../src/formats/frontend";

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
  quickLook: {},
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
    warnings: ["The final Data Block ends without a trailing sync marker."],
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
      { pointer: "", kind: "record", typeFamily: "nested", name: "Row" },
      { pointer: "/fields/0", kind: "field", typeFamily: "other", name: "id" },
      { pointer: "/fields/0/type", kind: "int", typeFamily: "number" },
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

/** The same Session before anyone has invoked Introspect on Data Block 0. */
const unadmitted: AvroInspectorData = {
  ...data,
  blockDetails: {},
  blockDetail: null,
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

function storedPayload(source: AvroInspectorData = data, ordinal = 0) {
  return renderToStaticMarkup(
    <I18nProvider>
      <AvroStoredPayloadView data={source} block={ordinal} />
    </I18nProvider>,
  );
}

/** One account card's markup, so an assertion cannot pass on a neighbour. */
function card(markup: string, title: string) {
  const found = markup.match(
    new RegExp(`<article[^>]*aria-label="${title}"[\\s\\S]*?</article>`),
  )?.[0];
  expect(found).toBeString();
  return found!;
}

function countOf(markup: string, pattern: RegExp) {
  return markup.match(pattern)?.length ?? 0;
}

function renderModule(page: AvroFileRoute, capabilities: FormatCapabilities): string {
  const route = { root: "file" as const, file: { kind: "avroFile" as const, page } };
  const session = {
    tab: {
      tabId: "tab-avro",
      kind: "file",
      route,
      sessionId: "session-avro",
      targetKind: "avroFile",
      sourceName: "sample.avro",
      sourcePath: "/tmp/sample.avro",
      sourceRevision: "file:287:1",
      fileSize: 287,
      modifiedAt: "2026-08-24T00:00:00.000Z",
      openedAt: "2026-08-24T00:00:00.000Z",
      duplicateOrdinal: 1,
      presentation: { state: "live" },
      resourceReport: "notReported",
      hasError: false,
      closing: false,
    },
    route,
    data: unadmitted,
    latestRun: null,
    ui: {
      quickLookExpanded: [],
      quickLookHover: null,
      quickLookRowFilter: {},
      activeSection: "overview",
      selectedRowGroup: null,
      selectedColumn: null,
      busy: null,
      error: null,
      errorCategory: null,
      queryDraft: "SELECT * FROM data",
    },
    actions,
  } as InspectionSessionBinding;
  const presentation = avroFrontendModule.renderFile?.({
    session,
    route: route.file,
    capabilities,
    tableScroll: 0,
    rememberTableScroll: () => undefined,
    onNavigate: () => undefined,
  });
  if (presentation === undefined) throw new Error("Avro module renderer missing");
  return renderToStaticMarkup(<I18nProvider>{presentation}</I18nProvider>);
}

describe("Avro structure presentation", () => {
  test("the module gates standalone Preview and Block Detail from one capability snapshot", () => {
    const complete = renderModule(
      { page: "block", block: 0 },
      createCompleteFormatFrontendsForTest(),
    );
    expect(complete).toContain('data-data-action="preview"');
    expect(complete).toContain('data-data-action="introspect"');

    const reduced = renderModule(
      { page: "block", block: 0 },
      createReducedFormatFrontendsForTest({
        declared: ["avro.recognize", "avro.open", "avro.blocks"],
      }),
    );
    expect(reduced).not.toContain('data-data-action="preview"');
    expect(reduced).not.toContain('data-data-action="introspect"');
    expect(reduced).not.toContain("Bounded decoded sample");
  });

  test("composes the Overview as one Account Grid page over the Open Attempt", () => {
    const markup = render({ page: "overview" });

    expect(markup).toContain("account-page avro-overview-page");
    // The Overview's subject is the target, so identity stays TargetHeader and
    // readiness and revision survive the shell.
    expect(markup).toContain("source-heading is-avroFile");
    // Silence is the ready state: a published page already says its snapshot
    // was admitted, so no positive readiness tag restates it (2026-09-06).
    expect(markup).not.toContain("Metadata ready");
    expect(markup).toContain("file:287:1");
    expect(markup).not.toContain("account-subject");

    expect(markup).toContain("account-page__claims");
    expect(countOf(markup, /role="listitem"/g)).toBe(4);
    expect(markup).toContain("Objects");
    expect(markup).toContain("Data Blocks");
    expect(markup).toContain("Schema nodes");
    expect(markup).toContain("File size");
    expect(markup).toContain("Open 1 Avro Data Blocks");
    expect(markup).toContain("Open 3 Writer Schema nodes");

    // The three Open-time evidence groups survive as three accounts.
    expect(markup).toContain("Object Container File");
    expect(markup).toContain("Writer Schema");
    expect(markup).toContain("Data Block directory");
    expect(markup).toContain("zstandard");
    expect(markup).not.toContain("definition-grid");

    // Only the Open Attempt owns a typed read summary here, and its caveats
    // belong to that scope rather than to "this page".
    expect(markup).toContain("account-boundary");
    expect(markup).toContain("this Session&#x27;s Open Attempt");
    expect(markup).toContain("without a trailing sync marker");
  });

  test("every account card declares coverage, and evidence cards declare provenance", () => {
    for (const markup of [
      render({ page: "overview" }),
      render({ page: "header" }),
      render({ page: "schema" }),
      render({ page: "blocks" }),
      render({ page: "block", block: 0 }),
      storedPayload(),
    ]) {
      const cards = countOf(markup, /class="account-card /g);
      expect(cards).toBeGreaterThan(0);
      // The coverage chip is what makes a card a declared evidence scope, so
      // it is not optional: one per card, always.
      expect(countOf(markup, /account-chip--coverage/g)).toBe(cards);
      // Avro states no landing accounts, so every card is evidence and every
      // card names where its reading came from.
      expect(countOf(markup, /account-chip--provenance/g)).toBe(cards);
    }

    expect(render({ page: "overview" })).toContain("decoder native");
    expect(render({ page: "header" })).toContain("source artifact");
    expect(render({ page: "block", block: 0 })).toContain("observed read");
  });

  test("names each child page's own subject and leaves ancestry to the Breadcrumb", () => {
    const header = render({ page: "header" });
    expect(header).toContain("account-page avro-header-page");
    expect(header).toContain("account-subject");
    expect(header).toContain("File header");
    expect(header).toContain("240 B of Header before the first Data Block");
    expect(header).not.toContain("source-heading");
    expect(header).not.toContain("/tmp/sample.avro");

    const blockPage = render({ page: "block", block: 0 });
    expect(blockPage).toContain("Data Block 0");
    expect(blockPage).toContain("ordinal 0 · framing offset 240 B");
    expect(blockPage).not.toContain("source-heading");
  });

  test("holds the Writer Schema as one opaque source document with its read state as coverage", () => {
    const markup = render({ page: "header" });
    expect(markup).toContain("Avro Header");
    expect(markup).toContain("Writer Schema binding");
    expect(markup).toContain("Writer Schema JSON");
    expect(markup).toContain("readonly-json-viewer");
    expect(markup).not.toContain("raw-evidence-block");

    // A Header still in flight is route hydration, not an open-time absence,
    // so the card says so in its coverage instead of parking a spinner inside
    // a body that claims to hold the schema.
    const hydrating = render({ page: "header" }, {
      data: { ...data, header: null },
      read: { kind: "reading" },
    });
    const jsonCard = card(hydrating, "Writer Schema JSON");
    expect(jsonCard).toContain("reading…");
    expect(jsonCard).not.toContain("readonly-json-viewer");
    expect(hydrating).not.toContain("Loading Header…");
    expect(hydrating).not.toContain("loading-label");
  });


  test("stops saying it is reading once the read has stopped", () => {
    // Absence used to mean "still reading" by default, so a structure read that
    // failed told a reader to keep waiting for something that had stopped, and
    // a route that never asked said the same. Both now say what happened.
    const failed = render({ page: "header" }, {
      data: { ...data, header: null },
      read: { kind: "failed", error: "The Avro header could not be decoded." },
    });
    const failedCard = card(failed, "Writer Schema JSON");
    expect(failedCard).toContain("The Avro header could not be decoded.");
    expect(failedCard).toContain("account-chip--coverage is-warning");
    expect(failedCard).not.toContain("reading…");

    const unread = render({ page: "header" }, { data: { ...data, header: null } });
    const unreadCard = card(unread, "Writer Schema JSON");
    expect(unreadCard).toContain("has not been read on this route");
    expect(unreadCard).toContain("account-chip--coverage is-declared");
    expect(unreadCard).not.toContain("reading…");
  });

  // An OCF Header always declares its codec, entry count, and writer schema, so
  // a projection that did not read the Overview must not report their absence
  // as the source staying silent. Under a Paimon table the nested Avro arena
  // carries no Overview at all.
  test("says where an overview-only reading is taken rather than claiming the source withheld it", () => {
    const nested = { ...data, overview: null };

    const header = render({ page: "header" }, { data: nested });
    const framing = card(header, "Avro Header");
    expect(framing).toContain("not retained · Read on the Avro file");
    // Declining to read is the system working, so the reason reads neutral.
    expect(framing).toContain("account-chip--coverage is-declared");
    expect(framing).not.toContain("is-warning");
    // No body at all: a card that states a reason must not also imply evidence.
    expect(framing).not.toContain("account-card__body");
    expect(header).not.toContain("Not reported");

    const blockPage = render({ page: "block", block: 0 }, { data: nested });
    expect(blockPage).toContain("Read on the Avro file");
    expect(blockPage).not.toContain("Not reported");

    // The standalone target still states the readings themselves.
    expect(render({ page: "header" })).toContain("zstandard");
    expect(render({ page: "header" })).not.toContain("Read on the Avro file");
  });

  test("accounts for the Schema-node reading a nested arena cannot take", () => {
    const nested = { ...data, overview: null };
    const binding = card(render({ page: "header" }, { data: nested }), "Writer Schema binding");

    // Dropping the row left the card declaring `complete` over a ledger one
    // reading short: the absence disappeared instead of being accounted for.
    expect(binding).toContain("Schema nodes");
    expect(binding).toContain("Read on the Avro file");
    expect(binding).toContain("complete · 2");
    expect(binding).not.toContain("complete · 1");
    expect(binding).not.toContain("is-warning");

    // On the Avro target the same row carries the count it was always for.
    const standalone = card(render({ page: "header" }), "Writer Schema binding");
    expect(standalone).toContain("complete · 2");
    expect(standalone).not.toContain("Read on the Avro file");
  });

  test("pages the Writer Schema and the Block directory as one bounded collection each", () => {
    const schema = render({ page: "schema" });
    expect(schema).toContain("account-page avro-schema-page");
    expect(countOf(schema, /class="account-card /g)).toBe(1);
    expect(schema).toContain("Avro Writer Schema nodes");
    expect(schema).toContain("virtual-table");
    // Complete in one window, so nothing to page to (ADR-0079).
    expect(schema).not.toContain('class="pager"');
    // The window is stated once, by the card, rather than again by a Panel
    // subtitle wrapped around the same table.
    expect(schema).toContain("complete · 3");
    expect(schema).not.toContain("panel__subtitle");

    // The account IS the page, which the card declares rather than a class the
    // caller pastes on: `wide` is what gives the collection a track to fill.
    expect(schema).toContain("account-card is-schema is-body-collection is-wide");

    const blocks = render({ page: "blocks" });
    expect(blocks).toContain("account-page avro-blocks-page");
    expect(blocks).toContain("account-card is-row-group is-body-collection is-wide");
    expect(blocks).toContain("Avro Data Blocks");
    expect(blocks).toContain("virtual-table");
    expect(blocks).toContain("Open Avro Data Block 0");
    expect(blocks).toContain("table-drill-link");
    // Avro's framing triple is what its directory exists to state.
    expect(blocks).toContain("Framing offset");
    expect(blocks).toContain("Payload offset");
    expect(blocks).toContain("Sync offset");
  });

  test("a directory still in flight states that, rather than rendering an empty table", () => {
    const hydrating = { ...data, schema: null, blocks: null };

    for (const markup of [
      render({ page: "schema" }, { data: hydrating }),
      render({ page: "blocks" }, { data: hydrating }),
    ]) {
      expect(markup).toContain("reading…");
      expect(markup).not.toContain("virtual-table");
      expect(markup).not.toContain("were retained in this window");
      expect(markup).not.toContain("is-warning");
    }
  });

  test("keeps the Block's own framing evidence beside its identity", () => {
    const markup = render({ page: "block", block: 0 });

    expect(markup).toContain("account-page avro-block-page");
    expect(markup).toContain("Native OCF count and framing identity");
    expect(markup).toContain("Stored framing");
    expect(markup).toContain("Checked source-relative OCF extents");
    expect(markup).toContain("Framing offset");
    expect(markup).toContain("Payload offset");
    expect(markup).toContain("Sync offset");
    expect(markup).not.toContain("definition-grid");
    expect(markup).not.toContain("Physical entries");
  });

  test("does not render Introspect-admitted Block detail before Introspect admits it", () => {
    const markup = render({ page: "block", block: 0 }, { data: unadmitted });
    const sample = card(markup, "Bounded stored sample");

    // Coverage carries what admits the reading, and the action stands beside
    // it — with no body implying the bounded read already happened.
    expect(sample).toContain("Retained only after explicit Block Introspect");
    expect(sample).toContain("account-chip--coverage is-declared");
    expect(sample).toContain('data-data-action="introspect"');
    expect(sample).not.toContain("account-card__body");
    expect(markup).not.toContain("Sampled bytes");
    expect(markup).not.toContain("On-disk prefix, not decoded objects");
    expect(markup).not.toContain("Inspect bytes");
    // Nothing is loading and nothing failed, so nothing warns.
    expect(sample).not.toContain("is-warning");
    expect(sample).not.toContain("reading…");
  });

  test("omits the Block Detail account when the Paimon child function is not selected", () => {
    const before = render(
      { page: "block", block: 0 },
      { data: unadmitted, blockDetailAvailable: false },
    );
    expect(before).toContain("Native OCF count and framing identity");
    expect(before).toContain("Stored framing");
    expect(before).not.toContain('aria-label="Bounded stored sample"');
    expect(before).not.toContain('data-data-action="introspect"');

    const retained = render(
      { page: "block", block: 0 },
      { blockDetailAvailable: false },
    );
    expect(retained).not.toContain('aria-label="Bounded stored sample"');
    expect(retained).not.toContain("4.00 B sampled of 14.0 B");
    expect(retained).not.toContain("Inspect bytes");
  });

  test("admits the bounded sample only after Introspect, and counts what it kept", () => {
    const markup = render({ page: "block", block: 0 });
    const sample = card(markup, "Bounded stored sample");

    expect(sample).toContain("4.00 B sampled of 14.0 B · truncated");
    expect(sample).toContain("Sampled bytes");
    expect(sample).toContain("On-disk prefix, not decoded objects");
    // The sample is already retained, so the only affordance left re-presents
    // those bytes rather than reading again.
    expect(sample).not.toContain('data-data-action="introspect"');
    // Re-presenting retained bytes is a typed child route, so it reads as the
    // same chevron a ledger row and a claim use rather than as another read.
    expect(sample).not.toContain("ghost-button");
    expect(sample).toContain("account-card__drill");
    expect(sample).toContain('aria-label="Inspect bytes"');
  });

  test("reads a Block Introspect in flight as pending and a failed one as a warning", () => {
    const inFlight = render({ page: "block", block: 0 }, {
      data: {
        ...unadmitted,
        blockDetail: {
          requestId: "avro-detail-2",
          subjectKey: "session",
          block: 0,
          data: null,
          loading: true,
          error: null,
        },
      },
    });
    const pending = card(inFlight, "Bounded stored sample");
    expect(pending).toContain("account-chip--coverage is-pending");
    expect(pending).toContain("reading…");
    expect(pending).toContain('aria-busy="true"');
    expect(pending).not.toContain("account-card__body");

    const failed = render({ page: "block", block: 0 }, {
      data: {
        ...unadmitted,
        blockDetail: {
          requestId: "avro-detail-3",
          subjectKey: "session",
          block: 0,
          data: null,
          loading: false,
          error: "The bounded read was refused by the containment guard.",
        },
      },
    });
    const refused = card(failed, "Bounded stored sample");
    // A read that failed is the one Block state that warns.
    expect(refused).toContain("account-chip--coverage is-warning");
    expect(refused).toContain("unavailable · The bounded read was refused");
    expect(refused).not.toContain("account-card__body");

    // A coverage chip is a passive label inside a card header: it is never
    // announced. The read state keeps its own live regions beside the chip.
    expect(inFlight).toContain('role="status"');
    expect(inFlight).toContain('aria-busy="true"');
    expect(inFlight).toContain("Reading one bounded stored payload sample…");
    expect(inFlight).not.toContain('role="alert"');
    expect(failed).toContain('role="alert"');
    expect(failed).toContain("Could not read Avro Data Block detail");
    expect(failed).toContain("The bounded read was refused by the containment guard.");

    // Nothing is in flight and nothing failed, so nothing is announced.
    const settled = render({ page: "block", block: 0 });
    expect(settled).not.toContain('role="alert"');
    expect(settled).not.toContain('role="status"');
  });

  test("states why an addressed Block is not on screen instead of showing an empty one", () => {
    const outOfWindow = render({ page: "block", block: 7 });
    expect(outOfWindow).toContain("Data Block 7");
    expect(outOfWindow).toContain("not retained · Load the Data Block directory");
    expect(outOfWindow).toContain("account-chip--coverage is-declared");
    expect(outOfWindow).not.toContain("is-warning");
    expect(outOfWindow).not.toContain("Stored framing");

    // Before the directory lands there is nothing to be out of: that is route
    // hydration, not an absence the Session has decided.
    const hydrating = render({ page: "block", block: 7 }, {
      data: { ...data, blocks: null },
      read: { kind: "reading" },
    });
    expect(hydrating).toContain("reading…");
    expect(hydrating).not.toContain("Load the Data Block directory");
  });

  test("re-presents the retained Block sample as one bytes account", () => {
    const markup = storedPayload();

    expect(markup).toContain("account-page avro-stored-payload-page");
    expect(markup).toContain("account-subject");
    expect(markup).toContain("Stored payload");
    expect(markup).toContain("Data Block 0");
    expect(markup).toContain("payload offset 242 B");
    // The bytes are the artifact's own, and the card counts what it kept of
    // the whole stored extent.
    expect(markup).toContain("4.00 B sampled of 14.0 B · truncated");
    expect(markup).toContain("source artifact");

    expect(markup).toContain("Byte sample viewer: Avro Data Block 0 stored payload");
    // The breadcrumb and the Outline both hold the Block, so the card grows
    // no control of its own that says the same thing.
    expect(markup).not.toContain("Back to Data Block");
    expect(markup).toContain(">41<");
    expect(markup).toContain(">56<");
    expect(markup).toContain(">52<");
    expect(markup).toContain(">4F<");
  });

  test("a stored payload with no retained sample states the reason and nothing else", () => {
    const markup = storedPayload(unadmitted);

    // Not "unavailable": nothing failed and nothing was withheld by the
    // source — the reading is admitted by an action nobody has invoked. The
    // reason names the Block page, because this route carries no Introspect of
    // its own and pointing at one it cannot offer strands the reader.
    expect(markup).toContain("Introspect the parent Data Block");
    expect(markup).toContain("account-chip--coverage is-declared");
    expect(markup).not.toContain("is-warning");
    expect(markup).not.toContain("byte-sample-view");
    // The breadcrumb and the Outline both hold the Block, so the card grows
    // no control of its own that says the same thing.
    expect(markup).not.toContain("Back to Data Block");
    expect(markup).not.toContain('data-data-action="introspect"');
  });

  test("renders no byte viewer for a bounded read that kept no bytes", () => {
    const markup = storedPayload({
      ...data,
      blockDetails: { 0: { ...detail, sampledBytes: 0, storedSampleBase64: "" } },
    });

    // The coverage and the body answer the same question, so they cannot
    // disagree: a header stating nothing was retained above a hex grid is the
    // card contradicting itself.
    expect(markup).toContain("not retained · The bounded read retained no bytes");
    expect(markup).not.toContain("byte-sample-view");
    expect(markup).not.toContain("account-card__body");
    // With no viewer there is no way back inside it, so the card holds one.
    // The breadcrumb and the Outline both hold the Block, so the card grows
    // no control of its own that says the same thing.
    expect(markup).not.toContain("Back to Data Block");
  });
});
