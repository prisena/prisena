import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import {
  PaimonOverviewPanel,
  PaimonSnapshotPanel,
} from "../src/components/paimon/PaimonStructureViews";
import { ParquetStructureView } from "../src/components/parquet/ParquetAccountPages";
import { I18nProvider } from "../src/i18n";
import { mockOverview, mockPaimonOverview } from "../src/mockData";
import { browserPaimonCurrentRevisionRoot } from "../src/api/paimonBrowserFixtures";
import type { ParquetInspectorData } from "../src/types";

/**
 * The Parquet Overview as its route renders it. These checks are about the
 * claims band's shared contracts — the overlay control, the four-metric strip,
 * the identity band every format opens on — so they have to land on the page
 * that ships, not on a component the routes stopped calling.
 */
function ParquetOverview({
  overview = mockOverview,
  onOpenSchema,
  onOpenRowGroups,
}: {
  overview?: ParquetInspectorData["overview"];
  onOpenSchema?(): void;
  onOpenRowGroups?(): void;
}) {
  return (
    <ParquetStructureView
      data={{
        targetKind: "parquetFile",
        quickLook: {},
        overview,
        rowGroups: [],
        rowGroupOffset: 0,
        rowGroupLimit: 100,
        rowGroupTotal: 0,
        columnPaths: {},
        columnChunks: {},
        pages: {},
        pageDetail: null,
        preview: null,
        query: null,
      }}
      route={{ page: "overview" }}
      actions={new Proxy({}, { get: () => () => undefined }) as never}
      ownerKey="tab"
      subjectKey="session"
      onOpenSchema={onOpenSchema}
      onOpenRowGroups={onOpenRowGroups}
    />
  );
}

describe("Paimon overview presentation", () => {
  test("keeps the Browser Mock overview count on the native active-identity axis", () => {
    const root = browserPaimonCurrentRevisionRoot(mockPaimonOverview);
    if (root.sections.activeFiles.status !== "available") {
      throw new Error("active-file fixture section");
    }
    expect(mockPaimonOverview.dataFileCount).toBe(root.sections.activeFiles.total);
  });

  test("routes through typed destinations rather than a directory of raw buttons", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <PaimonOverviewPanel
          overview={mockPaimonOverview}
          currentRevision={browserPaimonCurrentRevisionRoot(mockPaimonOverview)}
          onOpenRevisionDestination={() => undefined}
        />
      </I18nProvider>,
    );

    // The seven-tile grid of bare buttons is gone: each destination is now a
    // typed reading inside one of the two landing cards, and every one of them
    // drills through the shared control.
    expect(markup).not.toContain("overview-destination-directory");
    expect(markup).toContain('class="account-page paimon-overview-page"');
    expect(markup).toContain('class="account-card__title">Current state<');
    expect(markup).toContain('class="account-card__title">Metadata lineage<');
    expect(markup).toContain('aria-label="Open Bound Revision"');
    for (const child of [
      "Snapshot metadata",
      "Bound schema",
      "Manifest occurrences",
      "Data file membership",
      "Physical layout",
      "Changelog artifacts",
      "Table indexes",
    ]) {
      expect(markup).toContain(`aria-label="Open ${child}"`);
    }
    expect(markup.match(/class="table-drill-link"/g)).toHaveLength(7);

    // ADR-0073's landing clause: a card that only routes reports nothing, so
    // it states its coverage and claims no provenance. Section provenance stays
    // on the evidence page each destination opens.
    const lineage = cardMarkup(markup, "Metadata lineage");
    const currentState = cardMarkup(markup, "Current state");
    expect(lineage).toContain("complete · 3");
    expect(currentState).toContain("complete · 4");
    expect(lineage).not.toContain("account-chip--provenance");
    expect(currentState).not.toContain("account-chip--provenance");
  });

  test("keeps Layout's Partition and Bucket Coordinate populations distinct", () => {
    const root = browserPaimonCurrentRevisionRoot(mockPaimonOverview);
    if (root.sections.layout.status !== "available") throw new Error("layout section");
    const divergent = {
      ...root,
      sections: {
        ...root.sections,
        layout: { ...root.sections.layout, total: 4 },
      },
      layoutPopulations: {
        partitionIdentities: 2,
        bucketCoordinates: 4,
      },
    };
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <PaimonOverviewPanel
          overview={mockPaimonOverview}
          currentRevision={divergent}
          onOpenRevisionDestination={() => undefined}
        />
      </I18nProvider>,
    );

    expect(markup).toContain(">Physical layout</th>");
    expect(markup).toContain("2 partition identities · 4 bucket coordinates");
    expect(markup).not.toContain(">Partitions &amp; buckets</th>");
    expect(markup).toContain('aria-label="Open Physical layout"');
  });

  test("states the binding as facts rather than a metric strip nested in a card", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <PaimonOverviewPanel
          overview={mockPaimonOverview}
          currentRevision={browserPaimonCurrentRevisionRoot(mockPaimonOverview)}
          onOpenRevisionDestination={() => undefined}
        />
      </I18nProvider>,
    );
    const binding = cardMarkup(markup, "Bound Revision");

    // The claims band is the page's, not a card's: exactly one strip, outside
    // the grid.
    expect(markup.match(/overview-metric-strip/g)).toHaveLength(1);
    expect(markup.indexOf("account-page__claims"))
      .toBeLessThan(markup.indexOf("account-page__grid"));

    expect(binding).toContain('aria-label="Open Bound Revision"');
    expect(binding).toContain(">Revision</th>");
    expect(binding).toContain(">Branch</th>");
    expect(binding).toContain(">Snapshot ID</th>");
    expect(binding).toContain(">Declared size</th>");
    // Native provider eligibility is a bound-table fact, not proof that this
    // application build includes the public Query feature.
    expect(binding).toContain(">Table Query provider</th>");
    expect(binding).toContain(
      '<span class="tag tag--positive"><span class="tag__label">Eligible</span>',
    );
    expect(binding).toContain("account-chip--provenance");
    expect(markup).not.toContain(">Sections</strong>");
  });

  test("makes exactly four claims, and none of them a share it cannot declare", () => {
    const markup = renderOverview();

    expect(markup).toContain("overview-metric-strip");
    // The namespace class carries no styling of its own; the strip stays the
    // shared four-metric primitive rather than a Paimon-shaped grid.
    expect(markup).toContain("paimon-overview-page");
    expect(markup).not.toContain("paimon-overview-metric-strip");
    expect(markup.match(/overview-metric is-/g)).toHaveLength(4);
    expect(markup.match(/class="kpi__icon"/g)).toHaveLength(4);
    // Snapshot and Physical records are still codicons and the registry says so
    // explicitly, by naming a provider rather than by leaving them out. Active
    // files is the Data File mark, which now has an authored drawing, so the
    // assertion names the mark rather than the font character it used to borrow.
    expect(markup).toContain("codicon-history");
    expect(markup).toContain("codicon-table");
    expect(markup).toContain("workbench-icon--dataFile");

    // Records, snapshot, data files, manifests: the four readings a reader
    // opens a table for. Layout and declared size are readings of the binding,
    // not headlines, so they moved into the cards that own them.
    expect(markup).toContain(">Physical records<");
    expect(markup).toContain(">Snapshot<");
    expect(markup).toContain(">Active files<");
    expect(markup).toContain(">Manifest occurrences<");
    expect(markup).toContain('class="account-card__title">Bound Revision<');
  });

  test("gives the exact table options an account of their own", () => {
    const markup = renderOverview();
    const options = cardMarkup(markup, "Table options");

    // Options are reproduced as the schema wrote them, which is a source
    // reading rather than a decoded one.
    expect(options).toContain("complete · 5");
    expect(options).toContain('class="account-chip account-chip--provenance">source artifact<');
    expect(markup).not.toContain("panel__collapse-title\">Table options");
    expect(options).toContain('<span class="virtual-table__header-label">Option</span>');
    expect(options).toContain('<span class="virtual-table__header-label">Value</span>');
    expect(options).toContain('<span title="bucket">bucket</span>');
    expect(options).toContain('<code title="parquet">parquet</code>');
    expect(options).toContain('<code title="deduplicate">deduplicate</code>');

    // The whole row is the declared kind's, not a per-call-site `wide`: an
    // account with four peers cannot claim to BE the page.
    expect(options).toContain('class="account-card is-file is-body-collection"');
    expect(options).not.toContain("is-wide");
    // The decoder hands over every option at once, so the window is the
    // sequence and there is nowhere for a stepper to go.
    expect(options).not.toContain("pager");
  });

  test("states the options last, because they are the page's deepest account", () => {
    // The promotion has to be structural. While every card declared `facts`,
    // this one was last only because it was written last, and a sixth card
    // appended after it would have silently taken the rank.
    const markup = renderOverview();
    const anchor = markup.indexOf('aria-label="Table options"');

    expect(anchor).toBeGreaterThan(-1);
    expect(markup.lastIndexOf("<article")).toBe(
      markup.lastIndexOf("<article", anchor),
    );
  });

  test("says a table that set no options has no such account, not an empty one", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <PaimonOverviewPanel overview={{ ...mockPaimonOverview, options: [] }} />
      </I18nProvider>,
    );
    const options = cardMarkup(markup, "Table options");

    expect(options).toContain(
      "not applicable · the bound schema declares no table options",
    );
    expect(options).toContain("is-declared");
    expect(options).not.toContain("account-collection");
    // Absence still collapses the card to a reason, whatever kind its body
    // would have been: a one-line footnote at the page's foot.
    expect(options).toContain("is-body-none");
  });

  test("makes every navigating reading open only the account it names", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <PaimonOverviewPanel
          overview={mockPaimonOverview}
          currentRevision={browserPaimonCurrentRevisionRoot(mockPaimonOverview)}
          onOpenRevisionDestination={() => undefined}
        />
      </I18nProvider>,
    );
    // A claim that names a route makes its own way in; Physical records names
    // none, so it stays inert.
    expect(markup.match(/kpi overview-metric is-[a-z-]+ is-actionable/g)).toHaveLength(3);
    expect(markup).toContain('aria-label="Browse snapshot 4"');
    expect(markup).toContain('aria-label="Open Bound Revision"');
    expect(markup).toContain('aria-label="Open Snapshot metadata"');
    expect(markup).toContain('aria-label="Open Bound schema"');
    expect(markup).toContain('aria-label="Open Manifest occurrences"');
    expect(markup).toContain('aria-label="Open Data file membership"');
  });

  test("leaves every destination inert when the route offers nowhere to go", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <PaimonOverviewPanel
          overview={mockPaimonOverview}
          currentRevision={browserPaimonCurrentRevisionRoot(mockPaimonOverview)}
        />
      </I18nProvider>,
    );

    // A drill into nothing is worse than no drill, so a reading with no route
    // behind it stays a plain reading rather than a dead control.
    expect(markup).not.toContain("is-actionable");
    expect(markup).not.toContain("table-drill-link");
    expect(markup).not.toContain('aria-label="Open Bound Revision"');
  });

  test("distinguishes a root read that failed from one still in flight", () => {
    const failed = renderToStaticMarkup(
      <I18nProvider locale="en">
        <PaimonOverviewPanel
          overview={mockPaimonOverview}
          rootError="The Bound Revision root could not be decoded."
          onOpenRevisionDestination={() => undefined}
        />
      </I18nProvider>,
    );
    const lineage = cardMarkup(failed, "Metadata lineage");

    // A read that stopped must not tell the reader to keep waiting.
    expect(lineage).toContain("is-warning");
    expect(lineage).toContain("The Bound Revision root could not be decoded.");
    expect(lineage).not.toContain("reading…");
  });

  test("states an unrequested root as a bound, not as a read in progress", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <PaimonOverviewPanel
          overview={mockPaimonOverview}
          onOpenRevisionDestination={() => undefined}
        />
      </I18nProvider>,
    );
    const lineage = cardMarkup(markup, "Metadata lineage");

    // Nothing in flight and nothing failed: the Route never asked. That is a
    // declared state with a reason, and it is neither pending nor a failure.
    expect(lineage).toContain("is-declared");
    expect(lineage).toContain("has not been read on this route");
    expect(lineage).not.toContain("reading…");
    expect(lineage).not.toContain("is-warning");
  });

  test("states a directory that has not arrived as route hydration, not absence", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <PaimonOverviewPanel
          overview={mockPaimonOverview}
          rootPending
          onOpenRevisionDestination={() => undefined}
        />
      </I18nProvider>,
    );
    const lineage = cardMarkup(markup, "Metadata lineage");

    expect(lineage).toContain("is-pending");
    expect(lineage).toContain("reading…");
    // Nothing is claimed about the destinations until they arrive: an empty
    // table here would report a Revision with no accounts.
    expect(lineage).not.toContain("account-facts");
  });

  test("marks only the numbers that are shares of a declared whole", () => {
    const markup = renderOverview();

    // Validated bytes counts the metadata the walk decoded; the table's
    // declared size is a different total. Scaling one against the other would
    // invent a coverage figure, so the overview marks nothing at all.
    expect(markup).not.toContain("structure-ledger__mark");
  });

  test("gives Snapshot a subject bar and four accounts, with no Panel left", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <PaimonSnapshotPanel overview={mockPaimonOverview} />
      </I18nProvider>,
    );

    expect(markup).not.toContain("overview-metric-strip");
    expect(markup.match(/>Snapshot ID</g)).toHaveLength(1);
    expect(markup.match(/>Commit kind</g)).toHaveLength(1);
    expect(markup).not.toContain("<section class=\"panel");
    // A child page never restates the file: the Structural Breadcrumb carries
    // the ancestry, so the band names the snapshot itself.
    expect(markup).toContain('class="account-page paimon-snapshot-page"');
    expect(markup).toContain('class="eyebrow">Snapshot</span><h1 title="Snapshot 4">Snapshot 4</h1>');
    expect(markup).toContain('title="Branch main"');
    expect(markup).toContain("What snapshot 4 declares");
    expect(markup.match(/class="account-card /g)).toHaveLength(4);
    expect(markup).toContain("readonly-json-viewer");
  });

  test("says a table with no snapshot has none, rather than failing to read one", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <PaimonSnapshotPanel
          overview={{ ...mockPaimonOverview, snapshotId: undefined }}
        />
      </I18nProvider>,
    );

    expect(markup).toContain("not applicable · This table has no snapshot yet");
    expect(markup).toContain("is-declared");
    expect(markup).not.toContain("readonly-json-viewer");
    expect(markup).not.toContain("unavailable ·");
  });

  test("makes a structural count its own way in, and leaves a plain reading alone", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <ParquetOverview
          onOpenSchema={() => undefined}
          onOpenRowGroups={() => undefined}
        />
      </I18nProvider>,
    );

    // Row groups and Leaf columns name a route; Rows and File size do not.
    expect(markup.match(/kpi overview-metric is-[a-z-]+ is-actionable/g)).toHaveLength(2);
    expect(markup).toContain('aria-label="Browse 320 native Row Groups"');
    expect(markup).toContain('aria-label="Browse 12 physical leaf columns"');
    expect(markup).not.toContain('aria-label="Browse 128,420,916');

    // The metric element stays the strip's direct child so the separator rules
    // keyed on `.kpi-strip > .kpi` and `:nth-child` keep matching, and the
    // control is an overlay rather than the cell itself.
    expect(markup.match(/<div class="kpi overview-metric is-[a-z-]+( is-actionable)?" role="listitem">/g))
      .toHaveLength(4);
    expect(markup).toContain('<button type="button" class="overview-metric__open"');
    expect(markup).not.toContain('<button type="button" role="listitem"');
  });

  test("leaves every metric inert when the route offers nowhere to go", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <ParquetOverview />
      </I18nProvider>,
    );

    // Cards still carry their own controls; what must be absent is the metric
    // overlay, because a claim that names no destination offers no way in.
    expect(markup).not.toContain("is-actionable");
    expect(markup).not.toContain("overview-metric__open");
    expect(markup.match(/overview-metric is-/g)).toHaveLength(4);
  });

  test("opens every format on the same identity band", () => {
    const paimon = renderOverview();
    const parquet = renderToStaticMarkup(
      <I18nProvider locale="en">
        <ParquetOverview />
      </I18nProvider>,
    );

    for (const markup of [paimon, parquet]) {
      expect(markup).toContain('class="eyebrow">SOURCE REVISION<');
      expect(markup).toContain("source-heading__status");
    }

    // Same band, different target: the emblem names the format so a table and a
    // file are not mistaken for each other at the top of the route.
    expect(paimon).toContain('class="source-heading is-paimonTable"');
    expect(paimon).toContain("workbench-icon--paimon");
    expect(paimon).toContain(">trips_by_vendor</h1>");
    expect(parquet).toContain('class="source-heading is-parquetFile"');
    expect(parquet).toContain("workbench-icon--parquet");
  });

  test("refuses to call metadata ready when the walk was not clean", () => {
    const rejected = {
      ...mockPaimonOverview,
      containment: {
        ...mockPaimonOverview.containment,
        status: "rejected" as const,
      },
    };
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <PaimonOverviewPanel overview={rejected} />
      </I18nProvider>,
    );

    expect(markup).toContain("Metadata incomplete");
    expect(markup).not.toContain("Metadata ready");
    expect(markup).toContain("tag--warning");
  });

  test("states a refusal as a warning band with the paths beneath it", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <PaimonOverviewPanel overview={{
          ...mockPaimonOverview,
          containment: {
            status: "rejected",
            validatedEntries: 3,
            validatedBytes: 4_096,
            truncatedRejections: false,
            rejections: [
              {
                scope: "table root",
                origin: "manifest-list",
                rejectedPath: "../outside/manifest-9.avro",
                reason: "Resolved outside the table directory.",
              },
            ],
          },
        }} />
      </I18nProvider>,
    );

    // A refusal is a property of the walk that produced every reading on the
    // page, so it closes the page as the Open Attempt's boundary account rather
    // than sitting between the cards as a notice of its own.
    expect(markup).not.toContain('class="notice-row"');
    expect(markup).toContain('class="account-boundary__scope">this Session&#x27;s Open Attempt<');
    expect(markup).toContain("<dt>Validated entries</dt><dd>3</dd>");
    expect(markup).toContain("<dt>Validated bytes</dt><dd>4.00 KiB</dd>");
    expect(markup).toContain("The table Query provider is ineligible");
    // The path stays exactly as the table wrote it; paraphrasing it would hide
    // the evidence the reader came for.
    expect(markup).toContain(
      "../outside/manifest-9.avro refused by table root while reading manifest-list",
    );
    // The header must not claim the metadata is ready when the walk refused an
    // artifact.
    expect(markup).toContain("Metadata incomplete");
  });

  test("shares the metric module with the Parquet overview", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <ParquetOverview />
      </I18nProvider>,
    );

    expect(markup).toContain("overview-metric-strip");
    expect(markup.match(/overview-metric is-/g)).toHaveLength(4);
    expect(markup.match(/class="kpi__icon"/g)).toHaveLength(4);
    expect(markup).toContain('class="compression-ratio-indicator compression-ratio-indicator--elevated"');
    expect(markup).toContain('data-ratio-band="elevated"');
    expect(markup).toContain('class="compression-ratio-indicator__mark"');
    // The denominator is announced in words once and drawn once. Its wording
    // now names the whole the reading is a part of, which is the claim band's
    // own contract: "of 29.3 GiB uncompressed · 3.21×", not a bare ratio.
    expect(markup).toContain(
      '<span class="visually-hidden">of 29.3 GiB uncompressed · 3.21×</span>',
    );
    expect(markup.match(/of 29\.3 GiB uncompressed · 3\.21×/g)).toHaveLength(2);
    expect(markup).toContain('<small><span class="visually-hidden">of 29.3 GiB uncompressed');
    // The drawn form is hidden from the reading and titled with the words, so
    // the band is a picture beside the sentence rather than a second sentence.
    expect(markup).toContain('<span class="overview-metric__compression-detail"><span>Compression ratio</span><span class="compression-ratio-indicator');
    expect(markup).toContain('title="of 29.3 GiB uncompressed · 3.21×"');
    expect(markup).not.toContain('aria-label="Compression ratio 3.21×"');
    expect(markup).toContain('title="3.21×"');
    expect(markup).not.toContain('3.21× compressed');
  });

  test("keeps a cleartext remote Session visibly bound to its safe Connection evidence", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <ParquetOverview overview={{
          ...mockOverview,
          sourceAccess: {
            kind: "remote",
            connectionId: "connection.silo",
            connectionName: "Silo integration",
            connectionRevision: "revision.silo.7",
            transport: "httpCleartext",
            guardStrength: "etagConditioned",
            revisionFingerprint: "etag·0a1b2c3d4e5f",
            httpWarning: true,
            targetRevisionId: "object-revision-opaque",
          },
          remoteReadSummary: {
            policyVersion: 1,
            operation: "parquetOpen",
            outcome: "succeeded",
            logicalRequests: 7,
            httpAttempts: 8,
            retries: 1,
            throttlingRetries: 0,
            admittedSourceBytes: 4096,
            wireBodyBytes: 2048,
            coalescingOverreadBytes: 512,
            discardedLateBodyBytes: 0,
            listPages: 0,
            listItems: 0,
            uniqueObjects: 1,
            cacheHitRequests: 3,
            cacheHitBytes: 1024,
            cacheMissRequests: 4,
            cacheJoins: 0,
            cacheInsertions: 2,
            cacheEvictions: 0,
            cacheBypasses: 0,
            byteLimited: false,
            warnings: [],
            omittedWarningCount: 0,
          },
        }} />
      </I18nProvider>,
    );

    expect(markup).toContain("HTTP cleartext");
    expect(markup).toContain("Silo integration");
    expect(markup).toContain("revision.silo.7");
    expect(markup).toContain("ETag-conditioned");
    expect(markup).toContain("opaque entity tag, not a content digest");
    expect(markup).toContain("Revision fingerprint");
    expect(markup).toContain("etag·0a1b2c3d4e5f");
    // Each transport reading is its own typed row: an untranslatable "a / b"
    // string cannot be marked, and this fixture is exactly why neither pair may
    // claim a whole — 1 KiB of the admitted bytes was served from cache, so
    // admitted (4 KiB) legitimately exceeds what crossed the wire (2 KiB).
    expect(markup).toContain(
      '<th scope="row" class="structure-ledger__term">Logical requests</th><td class="structure-ledger__value">7</td>',
    );
    expect(markup).toContain(
      '<th scope="row" class="structure-ledger__term">HTTP attempts</th><td class="structure-ledger__value">8</td>',
    );
    expect(markup).toContain(
      '<th scope="row" class="structure-ledger__term">Admitted source bytes</th><td class="structure-ledger__value">4.00 KiB</td>',
    );
    expect(markup).toContain(
      '<th scope="row" class="structure-ledger__term">Wire body bytes</th><td class="structure-ledger__value">2.00 KiB</td>',
    );
    // The four exact cells above close at </td> with nothing after the reading,
    // which is what proves no magnitude mark was drawn for an invented whole.
    expect(markup).not.toContain("7 / 8");
    expect(markup).not.toContain("4.00 KiB / 2.00 KiB");
    // Cleartext stays visibly marked, as the Transport Security Policy
    // requires — but as a tag on the identity band and a caveat in the read's
    // own boundary account, not as a loose banner floating above the evidence.
    expect(markup).toContain("Boundary account");
    expect(markup).toContain("caveat(s) on this reading");
    expect(markup).not.toContain("notice-row");
    expect(markup).not.toContain("object-revision-opaque");
    expect(markup).not.toContain("127.0.0.1");
  });
});

function renderOverview() {
  return renderToStaticMarkup(
    <I18nProvider locale="en">
      <PaimonOverviewPanel
        overview={mockPaimonOverview}
        currentRevision={browserPaimonCurrentRevisionRoot(mockPaimonOverview)}
        onOpenRevisionDestination={() => undefined}
      />
    </I18nProvider>,
  );
}

/** One account card's own markup, so a card can be asserted in isolation. */
function cardMarkup(markup: string, title: string) {
  const anchor = markup.indexOf(`aria-label="${title}"`);
  expect(anchor).toBeGreaterThanOrEqual(0);
  const start = markup.lastIndexOf("<article", anchor);
  const end = markup.indexOf("</article>", anchor);
  return markup.slice(start, end);
}
