/** Executed only after the regression test bundles this file with Query disabled. */
import assert from "node:assert/strict";
import { renderToStaticMarkup } from "react-dom/server";
import type { ReactNode } from "react";
import { BUILD_GENERATOR, BUILD_QUERY, BUILT_FORMAT_IDS } from "../../src/buildSelection";
import { I18nProvider, useI18n } from "../../src/i18n";
import { en } from "../../src/i18n/en";
import { WorkspaceWelcome } from "../../src/components/workbench/WorkspaceWelcome";
import { PreviewContextRail, PreviewPager } from "../../src/components/workbench/PreviewToolView";
import { revisionGuardRows } from "../../src/components/revision/revisionRows";
import { SETTINGS_CATALOG, SETTINGS_DOMAINS } from "../../src/components/settings/settingsCatalog";
import type { DocumentPreviewSlot } from "../../src/types";
import { tableFromArrays } from "apache-arrow";

const render = (child: ReactNode) => renderToStaticMarkup(<I18nProvider>{child}</I18nProvider>);
const noop = () => {};

assert.equal(BUILD_QUERY, false);
assert.equal(BUILD_GENERATOR, false);
assert.deepEqual(BUILT_FORMAT_IDS, ["parquet"]);

const welcome = render(<WorkspaceWelcome busy={false}
  onOpenFormat={noop} onOpenWorkspaceRoot={noop} onOpenConnection={noop}
/>);
assert.match(welcome, /Open a supported file to inspect its structure and data/);
assert.match(welcome, /Parquet file/);

// SettingsWindow renders its categories and controls from these two selected
// registries. SSR before the async Settings document loads would show no
// controls in either build, so inspect the actual selected registries here.
const settingIds = SETTINGS_CATALOG.map((setting) => setting.id);
assert(!SETTINGS_DOMAINS.some((domain) => domain.id === "queryEngine"));
assert(!settingIds.some((id) => id.startsWith("queryEngine.")));
for (const id of [
  "workerJobs.queryConcurrency", "workerJobs.queryExecutionSeconds",
  "workerJobs.queryExecutionUnits", "workerJobs.queryMemoryMib",
  "workerJobs.resultBatchSummaries", "workerJobs.resultCellCharacters",
  "workerJobs.resultRows", "workerJobs.generateConcurrency",
  "workerJobs.generateExecutionSeconds",
]) assert(!settingIds.includes(id), `${id} must not offer an omitted Job control`);
assert(settingIds.includes("workerJobs.openConcurrency"));
assert.doesNotMatch(en["settings.appearance.codeThemeDescription"], /SQL editor/);

// A rows window of unknown length: its Pager steps on without offering the
// omitted public Query as the way to continue.
const operation = { functionId: "parquet.preview", request: { scope: { kind: "file" } } };
const slot: DocumentPreviewSlot = {
  pageId: "overview",
  title: "Logical rows of the file",
  operation,
  rows: {
    requestId: "query-off-preview", offset: 500, limit: 50, loading: false, error: null,
    data: {
      evidenceOrigin: "native", offset: 500, limit: 50, total: null,
      columns: [{ name: "id", type: "Int32", typeFamily: "number" }],
      table: tableFromArrays({ id: Int32Array.from({ length: 50 }, (_, index) => index) }),
      capturedColumns: 1, totalColumns: 1, byteLimited: false,
      cellCharacterLimit: 4_096, truncatedCells: 0, annotations: [], scope: [], notes: [], warnings: [],
    },
  },
};
const contextRail = render(<PreviewContextRail
  context={{ kind: "filePreview", sessionId: "session", tabId: "tab",
    sourceName: "events.parquet", sourceRevision: "revision-1",
    pageId: "overview", pageTitle: "Overview", subjectName: "events.parquet", pageCrumbs: [], blocks: [], slot }}
  slot={slot}
  pager={<PreviewPager slot={slot} onPageChange={noop} />}
/>);
assert.match(contextRail, /more rows may follow/);
assert.doesNotMatch(contextRail, /Use Query to continue|Query for a full scan/);

function GuardRows() {
  const { t } = useI18n();
  return <pre>{JSON.stringify(revisionGuardRows(t))}</pre>;
}
const revisionGuard = render(<GuardRows />);
assert.match(revisionGuard, /Preview and detail reads where supported/);
assert.doesNotMatch(revisionGuard, /Query|every Run/);
