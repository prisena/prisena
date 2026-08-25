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

const rowIndexStream = {
  streamReference: "orc-stream-0",
  stripeOrdinal: 0,
  streamOrdinal: 0,
  columnId: 1,
  kind: "ROW_INDEX",
  offset: 3,
  length: 11,
  section: "index" as const,
  retainedEntryCount: 1,
};

const dataStream = {
  streamReference: "orc-stream-1",
  stripeOrdinal: 0,
  streamOrdinal: 1,
  columnId: 2,
  kind: "DATA",
  offset: 14,
  length: 17,
  section: "data" as const,
};

const detail: OrcStreamDetail = {
  stream: rowIndexStream,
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
    warnings: ["One Stripe Footer declared padding this reader ignored."],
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
      items: [rowIndexStream, dataStream],
    },
    "0:1": {
      offset: 0,
      limit: 100,
      total: 1,
      items: [rowIndexStream],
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

function render(
  route: Parameters<typeof OrcStructureView>[0]["route"],
  override: Partial<OrcInspectorData> = {},
) {
  return renderToStaticMarkup(
    <I18nProvider>
      <OrcStructureView
        data={{ ...data, ...override }}
        actions={actions}
        route={route}
        onOpenSchema={() => {}}
        onOpenStripes={() => {}}
        onOpenStoredPayload={() => {}}
      />
    </I18nProvider>,
  );
}

/** The Stream page as it reads before anyone has invoked Introspect. */
function unadmitted(stream: number) {
  return render(
    { page: "stream", stripe: 0, stream },
    { streamDetails: {}, streamDetail: null },
  );
}

function cardCount(markup: string) {
  return markup.match(/class="account-card /g)?.length ?? 0;
}

function coverageChipCount(markup: string) {
  return markup.match(/account-chip--coverage/g)?.length ?? 0;
}

describe("ORC structure presentation", () => {
  test("composes the Overview as one Account Grid page", () => {
    const markup = render({ page: "overview" });

    expect(markup).toContain("account-page orc-overview-page");
    // The Overview's subject is the target, so identity stays TargetHeader and
    // readiness plus the bound revision survive the shell.
    expect(markup).toContain("source-heading is-orcFile");
    expect(markup).toContain("Metadata ready");
    expect(markup).toContain("file:345:1");

    expect(markup).toContain("account-page__claims");
    expect(markup.match(/role="listitem"/g)?.length).toBe(4);
    expect(markup).toContain("Rows");
    expect(markup).toContain("Stripes");
    expect(markup).toContain("Types");
    expect(markup).toContain("File size");
    expect(markup).not.toContain("Row groups");
    // Both drills stay reachable from the readings that name their routes.
    expect(markup).toContain("Browse 1 native Stripes");
    expect(markup).toContain("Browse 3 ORC type nodes");

    expect(markup).toContain("ORC container");
    expect(markup).toContain("Native structure");
    expect(markup).toContain("Index coverage");
    expect(markup).toContain("Retained evidence");
    expect(markup).toContain("0.12");
    expect(markup).toContain("ZSTD");
    // The card header is the group, so the ledger's group column is gone.
    expect(markup).toContain("account-facts");
    expect(markup).not.toContain('scope="rowgroup"');

    // The Open Attempt is a typed read owner, so its caveats close the page.
    expect(markup).toContain("Boundary account");
    expect(markup).toContain("One Stripe Footer declared padding this reader ignored.");
  });

  test("every account card declares coverage, and evidence cards declare provenance", () => {
    const markup = render({ page: "overview" });

    expect(cardCount(markup)).toBe(4);
    // The coverage chip is what makes a card a declared evidence scope, so it
    // is not optional: one per card, always.
    expect(coverageChipCount(markup)).toBe(cardCount(markup));
    expect(markup).toContain("decoder native");

    for (const route of [
      { page: "schema" as const },
      { page: "stripes" as const },
      { page: "stripe" as const, stripe: 0 },
      { page: "column" as const, stripe: 0, column: 1 },
      { page: "stream" as const, stripe: 0, stream: 0 },
    ]) {
      const page = render(route);
      expect(cardCount(page)).toBeGreaterThan(0);
      expect(coverageChipCount(page)).toBe(cardCount(page));
    }
  });

  test("gives Schema and Stripes one full-width collection card each", () => {
    const schema = render({ page: "schema" });
    const stripes = render({ page: "stripes" });

    expect(schema).toContain("account-page orc-schema-page");
    // The account IS the page, declared on the card rather than by a page class.
    expect(schema).toContain("account-card is-schema is-wide");
    // A child page names its own subject; its ancestry is the Breadcrumb's, so
    // the file is not restated here.
    expect(schema).toContain("account-subject");
    expect(schema).toContain("ORC Schema");
    expect(schema).not.toContain("sample.orc");
    expect(schema).toContain("virtual-table");
    // Rendered rows are the window the coverage declares, and the window can
    // still be moved, so the Pager survives the loss of its Panel.
    expect(schema).toContain("account-collection__pager");
    expect(schema).toContain("complete · 3");
    expect(schema).not.toContain('class="panel');

    expect(stripes).toContain("account-page orc-stripes-page");
    expect(stripes).toContain("account-card is-row-group is-wide");
    expect(stripes).toContain("Open Stripe 0");
    expect(stripes).toContain("complete · 1");
    expect(stripes).not.toContain('class="panel');
  });

  test("splits a Stripe into its own evidence, its Columns, and its Streams", () => {
    const markup = render({ page: "stripe", stripe: 0 });

    expect(markup).toContain("account-page orc-stripe-page");
    expect(markup).toContain("Stripe 0");
    expect(markup).toContain("Stripe identity");
    expect(markup).toContain("Stored layout");
    expect(markup).toContain("ORC Columns");
    expect(markup).toContain("ORC Streams");
    expect(cardCount(markup)).toBe(4);
    // Each collection states its own bound rather than sharing one route
    // height with the ledger stacked above it.
    expect(markup).toContain("complete · 3");
    expect(markup).toContain("complete · 2");
    expect(markup).not.toContain("is-dual-table-stack");
    expect(markup).not.toContain("native-detail-page");
  });

  test("names the origin of a Column's Stream listing", () => {
    const exact = render({ page: "column", stripe: 0, column: 1 });
    const derived = render({ page: "column", stripe: 0, column: 2 });

    expect(exact).toContain("Column 1");
    expect(exact).not.toContain("Column 2");
    expect(exact).toContain("DIRECT_V2");
    // Column 1 has its own retained Stream window; Column 2's listing is
    // narrowed from the Stripe's window, which is a different reading with a
    // different origin and says so.
    expect(exact).toContain("decoder native");
    expect(exact).not.toContain("account derived");
    expect(derived).toContain("account derived");
  });

  test("keeps Introspect-gated Stream detail unrendered until it is admitted", () => {
    const markup = unadmitted(1);

    expect(markup).toContain("account-page orc-stream-page");
    expect(markup).toContain("Stream descriptor");
    // Nothing the Detail operation would produce is on screen, and each
    // account says how it is admitted rather than showing an empty table.
    expect(markup).toContain("admitted by Stream Introspect");
    expect(markup).toContain('data-data-action="introspect"');
    expect(markup).not.toContain("virtual-table");
    expect(markup).not.toContain('aria-label="ORC Stream storage framing entries"');
    expect(markup).not.toContain('aria-label="ORC Row Index entries"');
    expect(markup).not.toContain("Inspect bytes");
    // An unadmitted account is the system working: neutral, never a warning.
    expect(markup).toContain("account-chip--coverage is-declared");
    expect(markup).not.toContain("account-chip--coverage is-warning");
  });

  test("admits Stream detail as collection cards once Introspect has run", () => {
    const markup = render({ page: "stream", stripe: 0, stream: 0 });

    expect(markup).toContain("Identity and storage evidence for Stream 0");
    expect(markup).toContain("Row Index");
    // The plane a Stream was written on is the reading ORC is here for.
    expect(markup).toContain("Index");
    expect(markup).toContain("ORC Stream storage framing");
    expect(markup).toContain('aria-label="ORC Stream storage framing entries"');
    expect(markup).toContain("Compressed chunk");
    expect(markup).toContain('aria-label="ORC Row Index entries"');
    expect(markup).toContain("Stored payload");
    expect(markup).toContain("3.00 B sampled of 11.0 B");
    expect(markup).toContain("source artifact");
    expect(markup).toContain("Inspect bytes");
    // Admitted evidence no longer offers the way in it already took.
    expect(markup).not.toContain('data-data-action="introspect"');
  });

  test("states why a posting family has nothing rather than showing an empty table", () => {
    const rowIndexOnly = render({ page: "stream", stripe: 0, stream: 0 });
    const dataStreamPage = unadmitted(1);

    // A Row Index Stream is the only Stream that carries positional postings,
    // so a Data Stream is not missing them — it has no such account at all.
    expect(rowIndexOnly).toContain("only a Bloom Filter Stream carries Bloom postings");
    expect(rowIndexOnly).not.toContain('aria-label="ORC Bloom entries"');
    expect(dataStreamPage).toContain("only a Row Index Stream carries positional postings");
    expect(dataStreamPage).toContain("only a Bloom Filter Stream carries Bloom postings");
    expect(rowIndexOnly).toContain("account-chip--coverage is-declared");
    expect(rowIndexOnly).not.toContain("account-chip--coverage is-warning");

    const emptyPostings = render(
      { page: "stream", stripe: 0, stream: 0 },
      {
        streamDetails: {
          "0:0": {
            ...detail,
            rowIndexEntries: { offset: 0, limit: 100, total: 0, items: [] },
          },
        },
      },
    );
    // A decode that yielded nothing is a retention statement, not a zero-row
    // window and not a failed read.
    expect(emptyPostings).toContain("not retained · this Introspect decoded no Row Index postings");
    expect(emptyPostings).not.toContain('aria-label="ORC Row Index entries"');
    expect(emptyPostings).not.toContain("account-chip--coverage is-warning");
  });

  test("warns, and keeps its caveats, only when the Introspect read failed", () => {
    const markup = render(
      { page: "stream", stripe: 0, stream: 1 },
      {
        streamDetails: {},
        streamDetail: {
          requestId: "orc-detail-2",
          subjectKey: "session",
          stripe: 0,
          stream: 1,
          offset: 0,
          limit: 100,
          data: null,
          loading: false,
          error: "The Stream extent exceeded this Session's decode budget.",
        },
      },
    );

    expect(markup).toContain("unavailable · Could not read ORC Stream detail");
    expect(markup).toContain("account-chip--coverage is-warning");
    // The failure itself is a caveat on one typed read, so it closes the page
    // as that operation's boundary rather than floating above the cards.
    expect(markup).toContain("Boundary account");
    expect(markup).toContain("this Stream&#x27;s Introspect");
    expect(markup).toContain("The Stream extent exceeded this Session&#x27;s decode budget.");
  });

  test("states a subject outside the retained window as a reason, not an absence", () => {
    const markup = render({ page: "stripe", stripe: 9 });

    expect(markup).toContain("Stripe unavailable");
    expect(markup).toContain("not retained · the retained Stripe window does not contain it");
    expect(markup).toContain("account-chip--coverage is-declared");
    expect(markup).not.toContain("account-chip--coverage is-warning");
    // With no body there is nothing to give the viewport, so the card offers
    // no focus affordance it cannot honour.
    expect(markup).not.toContain("account-card__focus-mark");
  });

  test("re-presents the retained Stream sample as one bytes account", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider>
        <OrcStoredPayloadView data={data} stripe={0} stream={0} onBack={() => {}} />
      </I18nProvider>,
    );

    expect(markup).toContain("account-page orc-stored-payload-page");
    expect(markup).toContain("account-card is-data is-wide");
    expect(markup).toContain("Byte sample viewer: ORC ROW_INDEX Stream");
    expect(markup).toContain("Back to Stream");
    expect(markup).toContain(">4F<");
    expect(markup).toContain(">52<");
    expect(markup).toContain(">43<");
    expect(markup).toContain("3.00 B sampled of 11.0 B");
    expect(markup).toContain("source artifact");
    // The page has one account, so no card competes for the viewport.
    expect(markup).toContain("account-chip--coverage is-settled");
    expect(markup).not.toContain("account-card__focus-mark");

    const unread = renderToStaticMarkup(
      <I18nProvider>
        <OrcStoredPayloadView
          data={{ ...data, streamDetails: {}, streamDetail: null }}
          stripe={0}
          stream={0}
          onBack={() => {}}
        />
      </I18nProvider>,
    );
    expect(unread).toContain("Introspect the parent Stream before opening its retained byte sample.");
    expect(unread).toContain("account-chip--coverage is-declared");
    expect(unread).toContain("Back to Stream");
    expect(unread).not.toContain("byte-sample-view");
  });
});
