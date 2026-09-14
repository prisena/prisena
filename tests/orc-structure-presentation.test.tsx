import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import {
  OrcFileAccounts,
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
  quickLook: {},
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
      { columnId: 0, kind: "STRUCT", typeFamily: "nested", children: [1, 2] },
      { columnId: 1, fieldName: "id", kind: "INT", typeFamily: "number", children: [] },
      { columnId: 2, fieldName: "name", kind: "STRING", typeFamily: "text", children: [] },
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
  read?: Parameters<typeof OrcStructureView>[0]["read"],
  hostClaims?: Parameters<typeof OrcStructureView>[0]["hostClaims"],
  streamIntrospectAvailable = true,
) {
  return renderToStaticMarkup(
    <I18nProvider>
      <OrcStructureView
        data={{ ...data, ...override }}
        actions={actions}
        route={route}
        read={read}
        hostClaims={hostClaims}
        streamIntrospectAvailable={streamIntrospectAvailable}
        onOpenSchema={() => {}}
        onOpenStripes={() => {}}
        onOpenStoredPayload={() => {}}
        onOpenStripeStreams={() => {}}
        onOpenStreamEntries={() => {}}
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

function countOf(markup: string, pattern: RegExp) {
  return markup.match(pattern)?.length ?? 0;
}

/** One account card's markup, so an assertion cannot pass on a neighbour. */
function card(markup: string, title: string) {
  const found = markup.match(
    new RegExp(`<article[^>]*aria-label="${title}"[\\s\\S]*?</article>`),
  )?.[0];
  expect(found).toBeString();
  return found!;
}

/** One Stream Introspect result whose shared window has been moved forward. */
const movedWindow: OrcStreamDetail = {
  ...detail,
  storageEntries: {
    offset: 100,
    limit: 1,
    total: 220,
    items: [{
      ordinal: 100,
      kind: "compressedChunk",
      streamRelativeOffset: 900,
      fileOffset: 903,
      headerBytes: 3,
      payloadBytes: 8,
      storedBytes: 11,
    }],
  },
  // The same request offset paged past this family's only entry: the postings
  // still exist, they are simply not in the window the reader moved to.
  rowIndexEntries: { offset: 100, limit: 100, total: 1, items: [] },
  bloomEntries: { offset: 100, limit: 100, total: 0, items: [] },
};

describe("ORC structure presentation", () => {
  test("composes the Overview as one Account Grid page", () => {
    const markup = render({ page: "overview" });

    expect(markup).toContain("account-page orc-overview-page");
    // The Overview's subject is the target, so identity stays TargetHeader and
    // readiness plus the bound revision survive the shell.
    expect(markup).toContain("source-heading is-orcFile");
    // Silence is the ready state: a published page already says its snapshot
    // was admitted, so no positive readiness tag restates it (2026-09-06).
    expect(markup).not.toContain("Metadata ready");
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
    expect(schema).toContain("account-card is-schema is-body-collection is-wide");
    // A child page names its own subject; its ancestry is the Breadcrumb's, so
    // the file is not restated here.
    expect(schema).toContain("account-subject");
    expect(schema).toContain("ORC Schema");
    expect(schema).not.toContain("sample.orc");
    expect(schema).toContain("virtual-table");
    // Three nodes out of three: the coverage chip says `complete`, so there is
    // no other window to reach and no control offering to reach one. The strip
    // keeps the slot and CSS collapses it, since the host holds the element
    // and only the element knows whether it has anywhere to go (ADR-0079).
    expect(schema).toContain("virtual-table__window-controls");
    expect(schema).not.toContain('class="pager"');
    expect(schema).toContain("complete · 3");
    expect(schema).not.toContain('class="panel');

    expect(stripes).toContain("account-page orc-stripes-page");
    expect(stripes).toContain("account-card is-row-group is-body-collection is-wide");
    expect(stripes).toContain("Open Stripe 0");
    expect(stripes).toContain("complete · 1");
    expect(stripes).not.toContain('class="panel');
  });

  test("draws one file's decoder accounts wherever that file is being read", () => {
    // The four accounts a standalone ORC Target states are the same four a
    // Paimon-owned child states — one postscript, decoded once — so they are a
    // component rather than a page. What differs is the frame around them: a
    // Target has an identity and an Open Attempt, a nested file has neither.
    const markup = renderToStaticMarkup(
      <I18nProvider>
        <OrcFileAccounts
          evidence={{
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
          }}
        />
      </I18nProvider>,
    );

    for (const card of ["ORC container", "Native structure", "Index coverage", "Retained evidence"]) {
      expect(markup).toContain(card);
    }
    expect(markup).toContain("ZSTD");
    expect(markup).toContain("0.12");
    // No page shell of its own: whoever is reading the file owns the frame.
    expect(markup).not.toContain("account-page");
    expect(markup).not.toContain("source-heading");
  });

  test("leaves a nested file's Overview to whoever holds the file", () => {
    // A Paimon data file's page IS that file's page. The format view draws the
    // listings inside a file; an Overview Route here would be a second page
    // about a file the reader is already standing on.
    expect(render({ page: "overview" }, { overview: null })).toBe("");
  });

  test("lets whatever holds a file supply the totals the file itself has none of", () => {
    // A data file inside a Paimon table is not a Target, so it carries no ORC
    // overview and its listings had no whole to state their rows against. The
    // claims band is the one part of the page that was simply missing, not
    // rendered differently — so this checks it is gone without a host and back
    // with one, on both listings rather than the one that was reported.
    const nested = { overview: null } satisfies Partial<OrcInspectorData>;
    const claims = [
      {
        id: "paimon-file-records",
        icon: "results",
        tone: "data",
        label: "Physical records",
        value: "2",
        of: "2 declared by this Revision",
      },
    ] as const;

    for (const route of [{ page: "stripes" }, { page: "schema" }] as const) {
      const orphaned = render(route, nested);
      const hosted = render(route, nested, undefined, claims);

      expect(orphaned).not.toContain("account-page__claims");
      expect(hosted).toContain("account-page__claims");
      expect(hosted).toContain("Physical records");
      // The band says where the number came from. A Manifest total and a
      // decoder's own count disagreeing is a finding this product exists to
      // show, and a claim that hid its side would make that unreadable.
      expect(hosted).toContain("2 declared by this Revision");
      // The band is the page's, never a second copy inside the card.
      expect(hosted.indexOf("account-page__claims"))
        .toBeLessThan(hosted.indexOf("account-page__grid"));
    }

    // A file that IS a Target keeps its own overview's claims; a host's totals
    // are the fallback, not an override.
    const standalone = render({ page: "stripes" }, {}, undefined, claims);
    expect(standalone).not.toContain("declared by this Revision");
    expect(standalone).toContain("account-page__claims");
  });

  test("gives a Stripe one most-detailed account and sends its Streams to a Route", () => {
    const markup = render({ page: "stripe", stripe: 0 });

    expect(markup).toContain("account-page orc-stripe-page");
    expect(markup).toContain("Stripe 0");
    expect(markup).toContain("Stripe identity");
    expect(markup).toContain("Stored layout");
    expect(markup).toContain("ORC Columns");
    expect(markup).toContain("ORC Streams");
    expect(cardCount(markup)).toBe(4);
    // Both listings still denominate against the Stripe Footer's declared
    // counts rather than against their own window, so the identity card and the
    // listing cards never print two different numbers for one thing.
    expect(markup).toContain("complete · 3");
    expect(markup).toContain("2 of 6 retained");

    // Columns are this page's one most-detailed account, so they are the only
    // table on it; Streams keep their coverage and become a way in (ADR-0077).
    expect(card(markup, "ORC Columns")).toContain("virtual-table");
    const streams = card(markup, "ORC Streams");
    expect(streams).not.toContain("virtual-table");
    expect(streams).toContain("Open the Streams in this Stripe");
    expect(markup).not.toContain("is-dual-table-stack");
    expect(markup).not.toContain("native-detail-page");
  });

  test("counts the Streams a Stripe read never reached on the Route that lists them", () => {
    // The count did not disappear with the table: it moved to the account that
    // renders the rows it is a remainder of.
    const listing = render({ page: "stripe-streams", stripe: 0 });

    expect(listing).toContain("account-page orc-stripe-streams-page");
    expect(listing).toContain("ORC Streams");
    expect(listing).toContain("2 of 6 retained");
    expect(listing).toContain("2 on this card · 4 more are not");
    expect(listing).toContain("virtual-table");
    expect(cardCount(listing)).toBe(1);
  });

  test("keeps the Stripe Footer's own declared child counts on the page", () => {
    const identity = card(render({ page: "stripe", stripe: 0 }), "Stripe identity");

    // The declared counts are the whole the two child listings are a part of;
    // without them a bounded window has no denominator on the page at all.
    expect(identity).toContain("Columns");
    expect(identity).toContain("Streams");
    expect(identity).toContain("complete · 5");
  });

  test("states a Stripe listing no action can page as complete of the declared whole", () => {
    const markup = render({ page: "stripe", stripe: 0 }, {
      columns: {
        0: {
          offset: 0,
          limit: 2,
          total: 5,
          items: [
            { columnReference: "orc-column-0", stripeOrdinal: 0, columnId: 0, encoding: "DIRECT" },
            { columnReference: "orc-column-1", stripeOrdinal: 0, columnId: 1, encoding: "DIRECT_V2" },
          ],
        },
      },
    });
    const columns = card(markup, "ORC Columns");

    // ORC exposes no action that moves this window, so declaring one would
    // promise a movement under a permanently disabled Pager. Every retained
    // Column is on screen; the declared population is the whole it came from.
    expect(columns).toContain("2 of 3 retained");
    expect(columns).not.toContain("window 0–1 of 5");
    // The retained window's own total is a property of the read, not of the
    // Stripe, so it is never the denominator on screen.
    expect(columns).not.toContain("of 5 retained");
    // And the Column the read did not reach is a number on the card, not the
    // difference between two figures the reader has to subtract.
    expect(columns).toContain("2 on this card · 1 more are not");
  });

  test("counts the rows it renders when a Stripe Footer undercounts its children", () => {
    const markup = render({ page: "stripe", stripe: 0 }, {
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
          // Fewer than the read returned: the two disagree, and the rows are
          // the ones on screen.
          streamCount: 1,
        }],
      },
    });
    const streams = card(markup, "ORC Streams");

    expect(streams).toContain("complete · 2");
    expect(streams).not.toContain("complete · 1");
    expect(streams).not.toContain("on this card");
  });

  test("counts, and does not advertise, the remainder a Stripe read never reached", () => {
    // The audited case: a Stripe Footer declaring 160 Streams whose read
    // returned the first 100.
    const streamsOverride: Partial<OrcInspectorData> = {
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
          streamCount: 160,
        }],
      },
      streams: {
        "0:all": {
          offset: 0,
          limit: 100,
          total: 160,
          items: Array.from({ length: 100 }, (_, index) => ({
            ...dataStream,
            streamReference: `orc-stream-${index}`,
            streamOrdinal: index,
          })),
        },
      },
    };
    const markup = render({ page: "stripe", stripe: 0 }, streamsOverride);
    // The entry card on the Stripe page states the bound; the Route that
    // renders the rows states the remainder, because a remainder is a statement
    // about rows on screen and the entry card has none.
    expect(card(markup, "ORC Streams")).toContain("100 of 160 retained");

    const listing = render({ page: "stripe-streams", stripe: 0 }, streamsOverride);
    const streams = card(listing, "ORC Streams");

    expect(streams).toContain("100 of 160 retained");
    // The 60 Streams outside the read are the whole point: a settled chip over
    // an uncounted remainder is the card's own header contradicting its body.
    expect(streams).toContain("100 on this card · 60 more are not");
    // No typed action moves this window, so there is no page 2 to offer. A
    // Pager here would advertise a next page and then refuse to go there.
    expect(streams).not.toContain("virtual-table__window-controls");
    expect(streams).not.toContain("Next ORC Stream page");
    expect(streams).toContain("virtual-table");
  });

  test("stops saying it is reading once the Stripe read has stopped", () => {
    const failed = render(
      { page: "stripe", stripe: 0 },
      { columns: {}, streams: {} },
      { kind: "failed", error: "The Stripe Columns could not be decoded." },
    );
    const columns = card(failed, "ORC Columns");

    // A read that stopped must not tell the reader to keep waiting, and a
    // failure is the one absence that warns.
    expect(columns).toContain("The Stripe Columns could not be decoded.");
    expect(columns).toContain("account-chip--coverage is-warning");
    expect(columns).not.toContain("reading…");

    const unread = render({ page: "stripe", stripe: 0 }, { columns: {}, streams: {} });
    const unreadColumns = card(unread, "ORC Columns");
    expect(unreadColumns).toContain("account-chip--coverage is-declared");
    expect(unreadColumns).not.toContain("reading…");
  });

  test("holds a Stripe listing at pending only while its route read is in flight", () => {
    const markup = render(
      { page: "stripe", stripe: 0 },
      { columns: {}, streams: {} },
      { kind: "reading" },
    );
    const columns = card(markup, "ORC Columns");

    // Selecting a Stripe is what reads both listings, so before they land the
    // page is genuinely hydrating — the one place `pending` is honest. Saying
    // "none retained" here would report an empty Stripe rather than an
    // unfinished read.
    expect(columns).toContain("reading…");
    expect(columns).toContain("account-chip--coverage is-pending");
    expect(columns).not.toContain("retained none");
    // Nothing has been read, so there is no body, no window to page, and no
    // origin to credit.
    expect(columns).not.toContain("virtual-table");
    expect(columns).not.toContain("virtual-table__window-controls");
    expect(columns).not.toContain("account-chip--provenance");
  });

  test("names the Stripe's summed extent as its own derivation", () => {
    const layout = card(render({ page: "stripe", stripe: 0 }), "Stored layout");

    // The extent is added up here, not read from the Stripe Footer, so the
    // decoder is not credited with it — and a value that is its own whole
    // denominates nothing.
    expect(layout).toContain("account derived");
    expect(layout).not.toContain("decoder native");
    expect(layout).not.toContain("is-basis");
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

  test("never lets a narrowed listing borrow the Stripe's total as its own", () => {
    const markup = render({ page: "column", stripe: 0, column: 2 }, {
      streams: {
        "0:all": { offset: 0, limit: 1, total: 5, items: [dataStream] },
      },
    });
    const streams = card(markup, "ORC Streams");

    // A Column is not the Stripe: those five Streams belong to every Column in
    // it, so denominating this Column against them states a whole the Column
    // never declared — and under a Pager that cannot move, it pointed the
    // reader at four Streams that were never this account's to reach.
    expect(streams).not.toContain("window 0–0 of 5");
    expect(streams).not.toContain("of 5 retained");
    expect(streams).not.toContain("virtual-table__window-controls");
    // What the narrowing can account for is itself, and the question names the
    // window it was drawn from so its scope is not read as the Column's own.
    expect(streams).toContain("complete · 1");
    expect(streams).toContain("narrowed from the 1 of 5 Streams this Stripe&#x27;s window held");
    expect(streams).toContain("account derived");
  });

  test("does not call a Column absent from a partial Stripe window Stream-less", () => {
    const partial = render({ page: "column", stripe: 0, column: 2 }, {
      columns: {
        0: {
          offset: 0,
          limit: 100,
          total: 3,
          items: [
            { columnReference: "orc-column-2", stripeOrdinal: 0, columnId: 2, encoding: "DIRECT_V2" },
          ],
        },
      },
      streams: {
        "0:all": { offset: 0, limit: 1, total: 5, items: [rowIndexStream] },
      },
    });

    // The Stripe's window held one Stream, and it belongs to another Column.
    // That is a bound the read hit, not a discovery about this Column's type —
    // "not applicable" would report the ORC file as flatter than it is.
    expect(card(partial, "ORC Streams"))
      .toContain("not retained · the Stripe&#x27;s retained Stream window holds none for this Column");
    expect(card(partial, "ORC Streams")).not.toContain("carries no Streams in this Stripe");

    const whole = render({ page: "column", stripe: 0, column: 2 }, {
      columns: {
        0: {
          offset: 0,
          limit: 100,
          total: 3,
          items: [
            { columnReference: "orc-column-2", stripeOrdinal: 0, columnId: 2, encoding: "DIRECT_V2" },
          ],
        },
      },
      streams: {
        "0:all": { offset: 0, limit: 100, total: 1, items: [rowIndexStream] },
      },
    });

    // Out of a window that held the whole Stripe, the same emptiness is a
    // statement about the Column's type after all.
    expect(card(whole, "ORC Streams")).toContain("carries no Streams in this Stripe");
  });

  test("counts the remainder of a Column's own retained Stream window", () => {
    const markup = render({ page: "column", stripe: 0, column: 1 }, {
      streams: {
        "0:1": { offset: 0, limit: 1, total: 4, items: [rowIndexStream] },
      },
    });
    const streams = card(markup, "ORC Streams");

    // A Column declares no Stream count of its own, so the read's total is the
    // only population there is — and the three it did not return are counted
    // rather than implied.
    expect(streams).toContain("1 of 4 retained");
    expect(streams).toContain("1 on this card · 3 more are not");
    expect(streams).not.toContain("virtual-table__window-controls");
    expect(streams).toContain("decoder native");
  });

  test("keeps Introspect-gated Stream detail unrendered until it is admitted", () => {
    const markup = unadmitted(1);

    expect(markup).toContain("account-page orc-stream-page");
    expect(markup).toContain("Stream descriptor");
    // Nothing the Detail operation would produce is on screen, and each
    // account says how it is admitted rather than showing an empty table. The
    // operation it names is the way to invoke it, so the sentence is split
    // around a control rather than being one flat string.
    expect(markup).toContain("admitted by Stream <button");
    expect(markup).toContain('class="account-chip__admit">Introspect</button>');
    expect(markup).toContain('data-data-action="introspect"');
    expect(markup).not.toContain("virtual-table");
    expect(markup).not.toContain('aria-label="ORC Stream stored framing inventory"');
    expect(markup).not.toContain('aria-label="ORC Row Index entries"');
    expect(markup).not.toContain("Inspect bytes");
    // An unadmitted account is the system working: neutral, never a warning.
    expect(markup).toContain("account-chip--coverage is-declared");
    expect(markup).not.toContain("account-chip--coverage is-warning");
  });

  test("omits every Stream Introspect account when the Paimon child function is not selected", () => {
    const before = render(
      { page: "stream", stripe: 0, stream: 1 },
      { streamDetails: {}, streamDetail: null },
      undefined,
      undefined,
      false,
    );
    expect(before).toContain("Stream descriptor");
    expect(before).not.toContain('data-data-action="introspect"');
    expect(before).not.toContain("account-chip__admit");
    expect(before).not.toContain('aria-label="Stored payload"');
    expect(before).not.toContain('aria-label="Stored framing inventory"');
    expect(before).not.toContain('aria-label="Row Index entries"');
    expect(before).not.toContain('aria-label="Bloom entries"');
    expect(before).not.toContain("this Stream&#x27;s Introspect");

    const retained = render(
      { page: "stream", stripe: 0, stream: 0 },
      {},
      undefined,
      undefined,
      false,
    );
    expect(retained).toContain("Stream descriptor");
    expect(retained).not.toContain("3.00 B sampled of 11.0 B");
    expect(retained).not.toContain("Inspect bytes");
  });

  test("names no origin for a reading Introspect has not made", () => {
    const before = unadmitted(1);

    // A provenance chip says where a reading came from. Before Introspect runs
    // there is no reading, so the chip would credit a decoder that was never
    // asked — and after the read failed, one that answered nothing.
    for (const title of ["Stored payload", "Stored framing inventory"]) {
      expect(card(before, title)).not.toContain("account-chip--provenance");
    }
    // The same holds for an account the Stream's kind rules out. The kind IS a
    // decoder-native reading, but it is stated in the coverage chip, which sits
    // in the header; the provenance chip sits in the footer under the body and
    // names where THAT came from. With no body it names the origin of nothing.
    // AccountCard enforces this rather than each format remembering it.
    expect(card(before, "Row Index entries")).not.toContain("account-chip--provenance");
    expect(card(before, "Row Index entries")).toContain("only a Row Index Stream");

    const failed = render(
      { page: "stream", stripe: 0, stream: 1 },
      {
        streamDetails: {},
        streamDetail: {
          requestId: "orc-detail-4",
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
    expect(card(failed, "Stored payload")).not.toContain("account-chip--provenance");

    // Admission is what earns the chip, and it arrives with the evidence.
    const after = render({ page: "stream", stripe: 0, stream: 0 });
    expect(card(after, "Stored payload")).toContain("source artifact");
    expect(card(after, "Stored framing inventory")).toContain("decoder native");
  });

  test("admits Stream detail as one table and two ways in once Introspect has run", () => {
    const markup = render({ page: "stream", stripe: 0, stream: 0 });

    expect(markup).toContain("Identity and storage evidence for Stream 0");
    expect(markup).toContain("Row Index");
    // The plane a Stream was written on is the reading ORC is here for.
    expect(markup).toContain("Index");
    expect(markup).toContain("Stored payload");
    expect(markup).toContain("3.00 B sampled of 11.0 B");
    expect(markup).toContain("source artifact");
    expect(markup).toContain("Inspect bytes");
    // Admitted evidence no longer offers the way in it already took.
    expect(markup).not.toContain('data-data-action="introspect"');

    // Stored framing is this page's one most-detailed account, so it is the
    // only table here; the posting families keep their coverage and become
    // Routes (ADR-0077).
    expect(markup).toContain("Stored framing inventory");
    expect(markup).toContain('aria-label="ORC Stream stored framing inventory"');
    expect(markup).toContain("Compressed chunk");
    expect(markup).not.toContain('aria-label="ORC Row Index entries"');
    expect(card(markup, "Row Index entries"))
      .toContain("Open the Row Index entries for this Stream");
  });

  test("gives each posting family its own Route with the table the Stream page sent away", () => {
    const postings = render({
      page: "stream-entries",
      stripe: 0,
      stream: 0,
      family: "rowIndex",
    });

    expect(postings).toContain("account-page orc-stream-entries-page");
    expect(postings).toContain("Row Index entries");
    expect(postings).toContain('aria-label="ORC Row Index entries"');
    expect(cardCount(postings)).toBe(1);
    // Both windows came from the same Introspect, so the Route that shows one
    // of them accounts to that same operation.
    expect(postings).toContain("Introspect");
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

  test("warns, and announces, when the Introspect read failed", () => {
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
    // A coverage chip is a passive label. The failure itself is announced, not
    // filed inside the boundary's collapsed caveat list where a reader who
    // looked away would never meet it.
    expect(markup).toContain('role="alert"');
    expect(markup).toContain("The Stream extent exceeded this Session&#x27;s decode budget.");
    expect(markup).not.toContain("caveat(s) on this reading");
  });

  test("keeps the decoder's own caveats as the operation's boundary", () => {
    const markup = render(
      { page: "stream", stripe: 0, stream: 0 },
      {
        streamDetails: {
          "0:0": { ...detail, warnings: ["One chunk header declared a reserved bit."] },
        },
      },
    );

    expect(markup).toContain("Boundary account");
    expect(markup).toContain("this Stream&#x27;s Introspect");
    expect(markup).toContain("One chunk header declared a reserved bit.");
    // Nothing failed, so nothing is announced.
    expect(markup).not.toContain('role="alert"');
  });

  test("keeps one Introspect control, in the bar, and names it where it is awaited", () => {
    const markup = unadmitted(1);

    // Four accounts wait on the same request; four identically-named buttons
    // would present one operation as four.
    expect(countOf(markup, /data-data-action="introspect"/g)).toBe(1);
    // It sits in the identity bar, which is the strip this shell keeps for
    // frame rather than evidence — the same slot Preview uses everywhere else.
    // On a card it had to share one header row with the title and the coverage
    // chip, and it read as belonging to that one account rather than to the
    // page whose whole evidence the read produces.
    const bar = markup.slice(
      markup.indexOf("account-page__actions"),
      markup.indexOf("account-page__grid"),
    );
    expect(bar).toContain('data-data-action="introspect"');
    // No card grows a button of its own; the accounts that wait say so in
    // their coverage, and the operation they name is the way to run it.
    for (const title of [
      "Stored payload",
      "Stored framing inventory",
      "Row Index entries",
      "Bloom entries",
    ]) {
      expect(card(markup, title)).not.toContain("data-action-button");
    }
    // Only the two that are actually waiting carry the control: a Stream of
    // the wrong family yields no postings, so it is never offered a way in
    // that could produce nothing.
    expect(countOf(markup, /class="account-chip__admit"/g)).toBe(2);
    expect(card(markup, "Row Index entries")).not.toContain("account-chip__admit");
  });

  test("keeps the way back in after a re-page over admitted detail fails", () => {
    const markup = render(
      { page: "stream", stripe: 0, stream: 0 },
      {
        streamDetail: {
          requestId: "orc-detail-3",
          subjectKey: "session",
          stripe: 0,
          stream: 0,
          offset: 100,
          limit: 100,
          data: null,
          loading: false,
          error: "The Stream extent exceeded this Session's decode budget.",
        },
      },
    );

    // Admission must not remove the control: the reader who moved the window
    // and lost the read has nothing else to retry with.
    expect(countOf(markup, /data-data-action="introspect"/g)).toBe(1);
    expect(markup).toContain('role="alert"');
    // And what is still on screen is named as the window that survived, not
    // presented as the one just requested.
    expect(markup).toContain("last Introspect window that succeeded");
  });

  test("reads a family emptied by the shared window as a window, not as a bound", () => {
    const markup = render(
      { page: "stream-entries", stripe: 0, stream: 0, family: "rowIndex" },
      { streamDetails: { "0:0": movedWindow } },
    );
    const postings = card(markup, "Row Index entries");

    // One request offset moves all three families together, so a family this
    // window skipped has not been withheld — saying "not retained" would blame
    // the evidence for a movement the reader made.
    expect(postings).toContain("empty window of 1");
    expect(postings).toContain("account-chip--coverage is-bounded");
    expect(postings).not.toContain("this Introspect decoded no Row Index postings");
    // The body survives, because its Pager is the only way back to the entries
    // the shared window moved past.
    expect(postings).toContain('aria-label="ORC Row Index entries"');
    expect(postings).toContain("This Introspect window holds none of the retained Row Index postings.");
    // The shared window's own position is stated where the request is owned —
    // the Stream page — since one offset produced every family's window.
    expect(render(
      { page: "stream", stripe: 0, stream: 0 },
      { streamDetails: { "0:0": movedWindow } },
    )).toContain("window 100–100 of 220");

    // A family the Stream cannot carry at all is still not applicable, and a
    // decode that genuinely yielded nothing is still a retention statement.
    expect(card(
      render({ page: "stream-entries", stripe: 0, stream: 0, family: "bloom" }, {
        streamDetails: { "0:0": movedWindow },
      }),
      "Bloom entries",
    )).toContain("only a Bloom Filter Stream");
    const decodedNothing = render(
      { page: "stream-entries", stripe: 0, stream: 0, family: "rowIndex" },
      {
        streamDetails: {
          "0:0": {
            ...detail,
            rowIndexEntries: { offset: 0, limit: 100, total: 0, items: [] },
          },
        },
      },
    );
    expect(card(decodedNothing, "Row Index entries"))
      .toContain("not retained · this Introspect decoded no Row Index postings");
  });

  test("names the middle-page framing account apart from the Physical entries Tool", () => {
    const markup = render({ page: "stream", stripe: 0, stream: 0 });

    // The Tool's table can be open beside this card, and two tables that share
    // one accessible name are indistinguishable to a screen reader.
    expect(markup).not.toContain('aria-label="ORC Stream storage framing"');
    expect(markup).not.toContain('aria-label="ORC Stream storage framing entries"');
    expect(markup).toContain('aria-label="Stored framing inventory"');
    expect(markup).toContain('aria-label="ORC Stream stored framing inventory"');
  });

  test("gives each Stripe child listing its own question", () => {
    const markup = render({ page: "stripe", stripe: 0 });

    // One subtitle on two cards made the Columns account answer the Streams
    // account's question and the other way round.
    expect(card(markup, "ORC Columns")).toContain("Stripe 0 · 3 declared Columns");
    // "Declared" means the Stripe Footer declared it — 6 — not the 2 this read
    // happened to retain.
    expect(card(markup, "ORC Streams")).toContain("Stripe 0 · 6 declared Streams");
    expect(markup).not.toContain("Physical Columns and ordered Streams");
  });

  test("asks no posting question of a Stream that carries no postings", () => {
    const dataStreamPage = unadmitted(1);
    const rowIndexPage = render({ page: "stream", stripe: 0, stream: 0 });

    // The question promises what Introspect would decode; on a Data Stream it
    // contradicts the coverage standing right above it.
    expect(card(dataStreamPage, "Row Index entries"))
      .not.toContain("Postings decoded only after explicit Stream Introspect");
    expect(card(rowIndexPage, "Row Index entries"))
      .toContain("Postings decoded only after explicit Stream Introspect");
  });

  test("states a subject outside the retained window as a reason, not an absence", () => {
    const markup = render({ page: "stripe", stripe: 9 });

    expect(markup).toContain("Stripe unavailable");
    expect(markup).toContain("not retained · the retained Stripe window does not contain it");
    expect(markup).toContain("account-chip--coverage is-declared");
    expect(markup).not.toContain("account-chip--coverage is-warning");
    // A reason is the whole account, so the card renders no body at all.
    expect(markup).not.toContain("account-card__body");
    // It reports nothing, so it names no origin: a provenance chip on an
    // absence credits a decoder with evidence it never gave.
    expect(markup).not.toContain("account-chip--provenance");
  });

  test("blames a failed read for the absence rather than the window", () => {
    // "The retained window does not contain it" is a claim about a read that
    // finished. Made about one that failed, it is both wrong and actionable in
    // the wrong direction — it sends the reader to page a window that was
    // never built.
    for (const route of [
      { page: "stripe" as const, stripe: 9 },
      { page: "column" as const, stripe: 0, column: 99 },
      { page: "stream" as const, stripe: 0, stream: 99 },
    ]) {
      const markup = render(
        route,
        { streamDetails: {}, streamDetail: null },
        { kind: "failed", error: "the ORC footer refused the walk" },
      );

      expect(markup).toContain("unavailable · the ORC footer refused the walk");
      expect(markup).toContain("account-chip--coverage is-warning");
      expect(markup).not.toContain("account-chip--coverage is-declared");
      expect(markup).not.toContain("does not contain it");
      expect(markup).toContain("This structural read failed.");
      expect(markup).toContain('role="alert"');
    }
  });

  test("re-presents the retained Stream sample as one bytes account", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider>
        <OrcStoredPayloadView data={data} stripe={0} stream={0} />
      </I18nProvider>,
    );

    expect(markup).toContain("account-page orc-stored-payload-page");
    expect(markup).toContain("account-card is-data is-body-bytes is-wide");
    expect(markup).toContain("Byte sample viewer: ORC ROW_INDEX Stream");
    // The way back is the breadcrumb and the Outline, not a control the card
    // grows for itself.
    expect(markup).not.toContain("Back to Stream");
    expect(markup).toContain(">4F<");
    expect(markup).toContain(">52<");
    expect(markup).toContain(">43<");
    expect(markup).toContain("3.00 B sampled of 11.0 B");
    expect(markup).toContain("source artifact");
    // The page has one account, so it takes the pane's height itself.
    expect(markup).toContain("account-chip--coverage is-settled");
    expect(markup).toContain("account-card is-data is-body-bytes is-wide");

    const unread = renderToStaticMarkup(
      <I18nProvider>
        <OrcStoredPayloadView
          data={{ ...data, streamDetails: {}, streamDetail: null }}
          stripe={0}
          stream={0}
        />
      </I18nProvider>,
    );
    expect(unread).toContain("Introspect the parent Stream before opening its retained byte sample.");
    expect(unread).toContain("account-chip--coverage is-declared");
    expect(unread).not.toContain("Back to Stream");
    expect(unread).not.toContain("byte-sample-view");
  });
});
