/** Executed only after the regression test bundles this file with Query disabled. */
import assert from "node:assert/strict";
import { renderToStaticMarkup } from "react-dom/server";
import type { ReactNode } from "react";
import {
  BUILD_FORMAT_CSV, BUILD_FORMAT_DELTA, BUILD_FORMAT_HUDI, BUILD_FORMAT_ICEBERG,
  BUILD_GENERATOR, BUILD_QUERY, BUILT_INSPECTION_FORMATS,
} from "../../src/buildSelection";
import { I18nProvider, useI18n } from "../../src/i18n";
import { en } from "../../src/i18n/en";
import { WorkspaceWelcome } from "../../src/components/workbench/WorkspaceWelcome";
import { PaimonOverviewPanel } from "../../src/components/paimon/PaimonStructureViews";
import { PaimonCurrentRevisionView } from "../../src/components/paimon/PaimonCurrentRevisionViews";
import { DataInlinePreview } from "../../src/components/parquet/ParquetPageViews";
import { ActivePreviewContextRail } from "../../src/components/workbench/ActiveDataContextRail";
import { revisionGuardRows } from "../../src/components/revision/revisionRows";
import { SETTINGS_CATALOG, SETTINGS_DOMAINS } from "../../src/components/settings/settingsCatalog";
import { IcebergOverviewPage } from "../../src/components/iceberg/IcebergStructureViews";
import { DeltaOverviewPage } from "../../src/components/delta/DeltaStructureViews";
import { HudiOverviewPage } from "../../src/components/hudi/HudiStructureViews";
import { CsvStructureView } from "../../src/components/csv/CsvStructureViews";
import { browserPaimonCurrentRevisionRoot } from "../../src/api/paimonBrowserFixtures";
import { mockPaimonOverview } from "../../src/mockData";
import { mockIcebergOverview } from "../../src/api/icebergBrowserFixtures";
import { mockDeltaOverview } from "../../src/api/deltaBrowserFixtures";
import { mockHudiOverview } from "../../src/api/hudiBrowserFixtures";
import { mockCsvOverview } from "../../src/api/formatBrowserFixtures";
import type { InspectionPreviewState } from "../../src/types";

const render = (child: ReactNode) => renderToStaticMarkup(<I18nProvider>{child}</I18nProvider>);
const noop = () => {};

assert.equal(BUILD_QUERY, false);
assert.equal(BUILD_GENERATOR, false);
const paimonOnly = BUILT_INSPECTION_FORMATS.length === 1;
if (paimonOnly) assert.deepEqual(BUILT_INSPECTION_FORMATS, ["paimon"]);

const welcome = render(<WorkspaceWelcome busy={false}
  onOpenFile={noop} onOpenOrc={noop} onOpenAvro={noop} onOpenCsv={noop}
  onOpenPaimonTable={noop} onOpenIcebergTable={noop} onOpenDeltaTable={noop}
  onOpenHudiTable={noop} onOpenWorkspaceRoot={noop} onOpenConnection={noop}
/>);
assert.match(welcome, /Open a supported file to inspect its structure and data/);
assert.match(welcome, /Paimon table/);
if (paimonOnly) {
  assert.doesNotMatch(welcome, /Parquet file|Iceberg table|Delta Lake table|Apache Hudi table/);
}

const currentRevision = browserPaimonCurrentRevisionRoot(mockPaimonOverview);
const overview = render(<PaimonOverviewPanel overview={mockPaimonOverview}
  currentRevision={currentRevision} onOpenRevisionDestination={noop} />);
assert.match(overview, /Table Query provider/);
assert.match(overview, /Eligible/);
assert.match(overview, /Public Query/);
assert.match(overview, /Omitted from this build/);

const revision = render(<PaimonCurrentRevisionView
  data={{ targetKind: "paimonTable", overview: mockPaimonOverview,
    sessionProjection: { currentRevision } } as never}
  actions={{} as never} onOpenManifests={noop} onOpenDataFiles={noop}
  onOpenLayout={noop} onOpenChangelog={noop} onOpenIndexes={noop}
/>);
assert.match(revision, /Table Query eligible/);
assert.match(revision, /Public Query omitted from this build/);

// SettingsWindow renders its categories and controls from these two selected
// registries. SSR before the async Settings document loads would show no
// controls in either build, so inspect the actual selected registries here.
const settingIds = SETTINGS_CATALOG.map((setting) => setting.id);
assert(!SETTINGS_DOMAINS.some((domain) => domain.id === "queryEngine"));
assert(!settingIds.some((id) => id.startsWith("queryEngine.")));
for (const id of [
  "workerJobs.queryConcurrency", "workerJobs.queryExecutionSeconds",
  "workerJobs.resultBatchSummaries", "workerJobs.resultCellCharacters",
  "workerJobs.resultRows", "workerJobs.generateConcurrency",
  "workerJobs.generateExecutionSeconds",
]) assert(!settingIds.includes(id), `${id} must not offer an omitted Job control`);
assert(settingIds.includes("workerJobs.openConcurrency"));
assert.doesNotMatch(en["settings.appearance.codeThemeDescription"], /SQL editor/);

const preview: InspectionPreviewState = {
  requestId: "query-off-preview",
  scope: { kind: "file" },
  scopeKey: "file", offset: 500, limit: 50,
  navigationOffsets: [0, 50, 100, 150, 200, 250, 300, 350, 400, 450, 500],
  loading: false, error: null,
  data: {
    kind: "rows", evidenceOrigin: "native", semantics: "physicalFileRows",
    offset: 500, limit: 50, total: 551, totalIsExact: false,
    columns: [{ name: "id", type: "Int32", typeFamily: "number" }],
    rows: Array.from({ length: 50 }, (_, index) => [String(index)]),
    capturedColumns: 1, totalColumns: 1, byteLimited: false, warnings: [],
    positions: { kind: "none" },
  },
};
const inlinePreview = render(<DataInlinePreview state={preview} actions={{} as never}
  targetKind="paimonTable"
  onPageChange={noop} />);
assert.match(inlinePreview, /Physical File Rows/);
assert.match(inlinePreview, /Use table-level Preview for logical rows/);
assert.doesNotMatch(inlinePreview, /Query for a full scan|Use Query to continue/);

const physicalData = preview.data;
assert(physicalData?.kind === "rows");
const tablePreview: InspectionPreviewState = {
  ...preview,
  scope: { kind: "paimon", scope: { kind: "table" } },
  scopeKey: "table",
  data: { ...physicalData, semantics: "paimonLogicalRows", positions: { kind: "none" } },
};
const inlineTablePreview = render(<DataInlinePreview state={tablePreview}
  actions={{} as never} targetKind="paimonTable" onPageChange={noop} />);
assert.match(inlineTablePreview, /Preview limit reached/);
assert.doesNotMatch(inlineTablePreview, /Use Query to continue/);

const contextRail = render(<ActivePreviewContextRail
  context={{ kind: "filePreview", sessionId: "session", tabId: "tab",
    sourceName: "child.parquet", sourceRevision: "snapshot-1",
    fileName: null, preview: tablePreview, showRowGroupColumn: false }}
  onPageChange={noop} onDismiss={noop}
/>);
assert.match(contextRail, /Preview limit reached/);
assert.doesNotMatch(contextRail, /Use Query to continue/);

function GuardRows() {
  const { t } = useI18n();
  return <pre>{JSON.stringify(revisionGuardRows(t))}</pre>;
}
const revisionGuard = render(<GuardRows />);
assert.match(revisionGuard, /Preview and detail reads where supported/);
assert.doesNotMatch(revisionGuard, /Query|every Run/);

// These sibling adapters can be selected in other Query-off builds. Their
// native provider decision must remain distinct from public Query selection.
if (BUILD_FORMAT_ICEBERG && BUILD_FORMAT_DELTA && BUILD_FORMAT_HUDI) {
  for (const [name, markup] of [
    ["Iceberg", render(<IcebergOverviewPage data={{ targetKind: "icebergTable",
      overview: mockIcebergOverview(), revisionRoot: null } as never} onNavigate={noop} />)],
    ["Delta", render(<DeltaOverviewPage data={{ targetKind: "deltaTable",
      overview: mockDeltaOverview(), revisionRoot: null } as never} onNavigate={noop} />)],
    ["Hudi", render(<HudiOverviewPage data={{ targetKind: "hudiTable",
      overview: mockHudiOverview(), revisionRoot: null } as never} onNavigate={noop} />)],
  ] as const) {
    assert.match(markup, /Table Query provider/, `${name} table provider`);
    assert.match(markup, /Public Query/, `${name} public selection`);
    assert.match(markup, /Omitted from this build/, `${name} omitted selection`);
  }
}
if (BUILD_FORMAT_CSV) {
  const csv = render(<CsvStructureView data={{ targetKind: "csvFile",
    overview: mockCsvOverview } as never} route={{ page: "overview" }} />);
  assert.match(csv, /One fixed interpretation used by Preview/);
  assert.doesNotMatch(csv, /shared by Preview and Query/);
}
