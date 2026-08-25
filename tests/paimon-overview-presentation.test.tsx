import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import {
  PaimonOverviewPanel,
  PaimonSnapshotPanel,
} from "../src/components/paimon/PaimonStructureViews";
import { OverviewPanel } from "../src/components/parquet/ParquetStructureViews";
import { I18nProvider } from "../src/i18n";
import { mockOverview, mockPaimonOverview } from "../src/mockData";
import { browserPaimonCurrentRevisionRoot } from "../src/api/paimonBrowserFixtures";

describe("Paimon overview presentation", () => {
  test("uses the shared icon metric contract for every overview KPI", () => {
    const markup = renderOverview();

    expect(markup).toContain("overview-metric-strip");
    // The namespace class carries no styling of its own; the strip stays the
    // shared four-metric primitive rather than a Paimon-shaped grid.
    expect(markup).toContain("paimon-overview-panel");
    expect(markup).not.toContain("paimon-overview-metric-strip");
    expect(markup.match(/overview-metric is-/g)).toHaveLength(4);
    expect(markup.match(/class="kpi__icon"/g)).toHaveLength(4);
    expect(markup).toContain("codicon-history");
    expect(markup).toContain("codicon-table");
    expect(markup).toContain("codicon-file-binary");
    expect(markup).toContain("is-snapshot");
    expect(markup).toContain("is-data-file");
    expect(markup).toContain("is-file");

    // The four headline readings state a compact value and the exact one
    // beside it; the sections they used to crowd out moved into the ledger.
    expect(markup).toContain(">Snapshot<");
    expect(markup).toContain(">Records<");
    expect(markup).toContain(">Data files<");
    expect(markup).toContain(">Declared size<");
  });

  test("reaches every Account section from a ledger row rather than a metric", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <PaimonOverviewPanel
          overview={mockPaimonOverview}
          currentRevision={browserPaimonCurrentRevisionRoot(mockPaimonOverview)}
          onOpenManifests={() => undefined}
          onOpenLayout={() => undefined}
          onOpenChangelog={() => undefined}
          onOpenIndexes={() => undefined}
        />
      </I18nProvider>,
    );
    const sections = markup.slice(markup.indexOf(">Sections</strong>"));

    for (const section of [
      "Manifests",
      "Partitions &amp; buckets",
      "Changelog",
      "Indexes",
      "Deletion vectors",
    ]) {
      expect(sections).toContain(`aria-label="Open ${section}"`);
    }
    // Manifest entries name no route of their own, so the row is a reading
    // rather than a way in — better than two rows sharing one destination.
    expect(sections).toContain(">Manifest entries</th><td class=\"structure-ledger__value\">");
  });

  test("places exact table options beside the other overview facts", () => {
    const markup = renderOverview();
    const ledgerStart = markup.indexOf("structure-ledger");
    const optionsStart = markup.indexOf(">Table options</strong>");

    expect(ledgerStart).toBeGreaterThanOrEqual(0);
    expect(optionsStart).toBeGreaterThan(ledgerStart);
    // Binding, Table shape, Validated walk, Table options — the same four
    // groupings the cards carried, now as row groups in one aligned ledger,
    // plus the Sections group the metric strip handed down.
    expect(markup.match(/structure-ledger__group is-/g)).toHaveLength(5);
    expect(markup).not.toContain("panel__collapse-title\">Table options");
    expect(markup).toContain(
      '<th scope="row" class="structure-ledger__term">bucket</th><td class="structure-ledger__value"><code>4</code></td>',
    );
    expect(markup).toContain(">file.format</th><td class=\"structure-ledger__value\"><code>parquet</code>");
    expect(markup).toContain(">merge-engine</th><td class=\"structure-ledger__value\"><code>deduplicate</code>");
  });

  test("makes every navigating reading open only the account it names", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <PaimonOverviewPanel
          overview={mockPaimonOverview}
          currentRevision={browserPaimonCurrentRevisionRoot(mockPaimonOverview)}
          onOpenSnapshot={() => undefined}
          onOpenManifests={() => undefined}
          onOpenDataFiles={() => undefined}
          onOpenLayout={() => undefined}
          onOpenChangelog={() => undefined}
          onOpenIndexes={() => undefined}
        />
      </I18nProvider>,
    );
    // Snapshot and Data files are headline readings that also name a route;
    // Records and Declared size name none, so they stay inert.
    expect(markup.match(/overview-metric is-[a-z-]+ is-actionable/g)).toHaveLength(2);
    expect(markup).toContain('aria-label="Browse snapshot 4"');
    expect(markup).toContain('aria-label="Open Data files"');
    expect(markup).toContain('aria-label="Open Indexes"');
    expect(markup).toContain('aria-label="Open Deletion vectors"');
    expect(markup).toContain('aria-label="Open Partitions &amp; buckets"');
    expect(markup).toContain('aria-label="Open Changelog"');
  });

  test("says a section was not retained rather than calling it empty", () => {
    const root = browserPaimonCurrentRevisionRoot(mockPaimonOverview);
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <PaimonOverviewPanel
          overview={mockPaimonOverview}
          currentRevision={{
            ...root,
            sections: {
              ...root.sections,
              changelog: {
                status: "notRetained",
                coverage: { kind: "notRetained", reason: "Bounded out of this walk" },
                provenance: root.sections.changelog.provenance,
              },
            },
          }}
          onOpenChangelog={() => undefined}
        />
      </I18nProvider>,
    );
    const changelog = markup.slice(markup.indexOf(">Changelog</th>"));

    expect(changelog.slice(0, 160)).toContain("structure-ledger__missing");
    expect(changelog.slice(0, 160)).toContain("Not retained");
    expect(markup).not.toContain('aria-label="Open Changelog"');
  });

  test("marks only the numbers that are shares of a declared whole", () => {
    const markup = renderOverview();

    // Validated bytes counts the metadata the walk decoded; the table's
    // declared size is a different total. Scaling one against the other would
    // invent a coverage figure, so the overview marks nothing at all.
    expect(markup).not.toContain("structure-ledger__mark");
  });

  test("keeps Snapshot focused on its detailed ledger without duplicate metrics", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <PaimonSnapshotPanel overview={mockPaimonOverview} />
      </I18nProvider>,
    );

    expect(markup).not.toContain("overview-metric-strip");
    expect(markup.match(/>Snapshot ID</g)).toHaveLength(1);
    expect(markup.match(/>Commit kind</g)).toHaveLength(1);
    // A detail page frames its evidence with the ledger itself, so the only
    // Panel left is the raw-text tool below it.
    expect(markup).toContain('class="native-detail-page paimon-snapshot-page"');
    expect(markup).toContain("What snapshot 4 declares");
    expect(markup.match(/<section class="panel/g)).toHaveLength(1);
    expect(markup).toContain("readonly-json-viewer");
  });

  test("makes a structural count its own way in, and leaves a plain reading alone", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <OverviewPanel
          overview={mockOverview}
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
        <OverviewPanel overview={mockOverview} />
      </I18nProvider>,
    );

    expect(markup).not.toContain("is-actionable");
    expect(markup).not.toContain("<button");
    expect(markup.match(/overview-metric is-/g)).toHaveLength(4);
  });

  test("opens every format on the same identity band", () => {
    const paimon = renderOverview();
    const parquet = renderToStaticMarkup(
      <I18nProvider locale="en">
        <OverviewPanel overview={mockOverview} />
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
    expect(parquet).toContain("codicon-file-binary");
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

    // A warning carries its glyph, not only a tone: the band is the shared
    // overview notice, and the per-path evidence sits open beneath it.
    expect(markup).toContain('class="notice-row"');
    expect(markup).toContain('<svg viewBox="0 0 16 16" aria-hidden="true">');
    expect(markup).toContain("Paths outside this table were refused");
    // Standalone: it sits in the overview grid with nothing above to seam
    // against, so it closes into a card rather than drawing a lone top edge.
    // Open on arrival: the band above says only that something was refused, so
    // a reader who never clicks never learns which artifact — which is the one
    // fact that makes the warning actionable.
    expect(markup).toContain(
      '<details class="evidence-warnings is-standalone" open="">',
    );
    expect(markup).toContain("<summary>Refused paths (1)</summary>");
    // The path stays exactly as the table wrote it; paraphrasing it would hide
    // the evidence the reader came for.
    expect(markup).toContain("<code>../outside/manifest-9.avro</code>");
    expect(markup).toContain("refused by table root while reading manifest-list");
  });

  test("shares the metric module with the Parquet overview", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <OverviewPanel overview={mockOverview} />
      </I18nProvider>,
    );

    expect(markup).toContain("overview-metric-strip");
    expect(markup.match(/overview-metric is-/g)).toHaveLength(4);
    expect(markup.match(/class="kpi__icon"/g)).toHaveLength(4);
    expect(markup).toContain('class="compression-ratio-indicator compression-ratio-indicator--elevated"');
    expect(markup).toContain('data-ratio-band="elevated"');
    expect(markup).toContain('class="compression-ratio-indicator__mark"');
    expect(markup.match(/<span class="visually-hidden">Compression ratio 3\.21×<\/span>/g)).toHaveLength(1);
    expect(markup.match(/Compression ratio 3\.21×/g)).toHaveLength(2);
    expect(markup).toContain('<small><span class="visually-hidden">Compression ratio 3.21×</span>');
    expect(markup).toContain('<span aria-hidden="true" title="Compression ratio 3.21×"><span class="overview-metric__compression-detail"><span>Compression ratio</span><span class="compression-ratio-indicator');
    expect(markup).not.toContain('aria-label="Compression ratio 3.21×"');
    expect(markup).toContain('title="3.21×"');
    expect(markup).not.toContain('3.21× compressed');
  });

  test("keeps a cleartext remote Session visibly bound to its safe Connection evidence", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <OverviewPanel overview={{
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
    expect(markup).toContain('data-remote-http-warning="true"');
    expect(markup).toContain("Cleartext HTTP is active");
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
      />
    </I18nProvider>,
  );
}
