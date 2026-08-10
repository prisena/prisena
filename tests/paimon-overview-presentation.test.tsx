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
  });
});

function renderOverview() {
  return renderToStaticMarkup(
    <I18nProvider locale="en">
      <PaimonOverviewPanel overview={mockPaimonOverview} />
    </I18nProvider>,
  );
}
