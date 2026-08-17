import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import {
  PaimonOverviewPanel,
  PaimonSnapshotPanel,
} from "../src/components/paimon/PaimonStructureViews";
import { OverviewPanel } from "../src/components/InspectorViews";
import { I18nProvider } from "../src/i18n";
import { mockOverview, mockPaimonOverview } from "../src/mockData";

describe("Paimon overview presentation", () => {
  test("uses the shared icon metric contract for every overview KPI", () => {
    const markup = renderOverview();

    expect(markup).toContain("overview-metric-strip");
    expect(markup.match(/overview-metric is-/g)).toHaveLength(4);
    expect(markup.match(/class="kpi__icon"/g)).toHaveLength(4);
    expect(markup).toContain("codicon-history");
    expect(markup).toContain("codicon-table");
    expect(markup).toContain("codicon-file-binary");
    expect(markup).toContain("codicon-list-unordered");
    expect(markup).toContain("is-snapshot");
    expect(markup).toContain("is-data-file");
    expect(markup).toContain("is-manifest");
  });

  test("places exact table options beside the other overview fact cards", () => {
    const markup = renderOverview();
    const detailsStart = markup.indexOf("paimon-overview-details");
    const optionsStart = markup.indexOf(">Table options<");

    expect(detailsStart).toBeGreaterThanOrEqual(0);
    expect(optionsStart).toBeGreaterThan(detailsStart);
    expect(markup.match(/overview-detail-card is-/g)).toHaveLength(4);
    expect(markup).not.toContain("panel__collapse-title\">Table options");
    expect(markup).toContain(">bucket</dt><dd><code>4</code>");
    expect(markup).toContain(">file.format</dt><dd><code>parquet</code>");
    expect(markup).toContain(">merge-engine</dt><dd><code>deduplicate</code>");
  });

  test("keeps Snapshot metrics on the same icon-backed contract", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <PaimonSnapshotPanel overview={mockPaimonOverview} />
      </I18nProvider>,
    );

    expect(markup.match(/overview-metric is-/g)).toHaveLength(4);
    expect(markup.match(/class="kpi__icon"/g)).toHaveLength(4);
    expect(markup).toContain("codicon-history");
    expect(markup).toContain("codicon-output");
    expect(markup).toContain("codicon-table");
    expect(markup).toContain("codicon-list-unordered");
    expect(markup).toContain(">Manifests<");
    expect(markup).toContain(">3</strong>");
    expect(markup).toContain("7 data files declared");
    expect(markup).not.toContain("Across 7 manifests");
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
    expect(markup).toContain("7 / 8");
    expect(markup).toContain("4.00 KiB / 2.00 KiB");
    expect(markup).toContain('data-remote-http-warning="true"');
    expect(markup).toContain("Cleartext HTTP is active");
    expect(markup).not.toContain("object-revision-opaque");
    expect(markup).not.toContain("127.0.0.1");
  });
});

function renderOverview() {
  return renderToStaticMarkup(
    <I18nProvider locale="en">
      <PaimonOverviewPanel overview={mockPaimonOverview} />
    </I18nProvider>,
  );
}
