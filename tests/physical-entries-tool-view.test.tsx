import { describe, expect, test } from "bun:test";
import {
  FormatFrontendProvider,
  createCompleteFormatFrontendsForTest,
  createFixedFormatCapabilityStore,
} from "../src/formats/frontend";

const fixedCapabilityStore = createFixedFormatCapabilityStore(createCompleteFormatFrontendsForTest());
import { renderToStaticMarkup } from "react-dom/server";
import { I18nProvider } from "../src/i18n";
import {
  makeMockParquetPageDetail,
  makeMockParquetPages,
  mockOverview,
} from "../src/mockData";
import type {
  InspectionPageDetailState,
  InspectionSessionBinding,
  InspectorActions,
  InspectorWorkspaceActions,
  WorkspacePaneBinding,
} from "../src/types";
import { WorkbenchProjectionProvider } from "../src/components/workbench/WorkbenchProjectionContext";
import {
  FileDataToolPresentationProvider,
} from "../src/components/workbench/FileDataToolPresentation";
import { PhysicalEntriesToolView } from "../src/components/workbench/PhysicalEntriesToolView";
import { parquetRoute } from "../src/workbench/inspectionRoute";

const inspectorActions: InspectorActions = {
  targetKind: "parquetFile",
  async pickFile() {},
  selectSection() {},
  async loadRowGroupPage() {},
  async selectRowGroup() {},
  async loadColumnChunkPage() {},
  selectColumn() {},
  async loadParquetPagePage() {},
  selectParquetPage() {},
  async loadParquetPageDetail() {},
  dismissPageDetail() {},
  async loadPreview() {},
  dismissPreview() {},
  updateQueryDraft() {},
  async runQuery() {},
  async loadQuickLook() {},
  expandQuickLook() {},
  setQuickLookHover() {},
  setQuickLookRowFilter() {},
};

const workspaceActions: InspectorWorkspaceActions = {
  async openFormat() {},
  async openFile() {},
  async openOrc() {},
  async openAvro() {},
  async openCsv() {},
  async openPaimonTable() {},
  async openIcebergTable() {},
  async openDeltaTable() {},
  async openHudiTable(){},
  async openGeneratedTarget() {},
  openGenerationTab() {},
  async pickWorkspaceRoot() {},
  async loadWorkspaceEntries() {},
  async activateWorkspaceEntry() {},
  async removeWorkspaceRoot() { return true; },
  async openMountedRoot() {},
  async cancelOpenAttempt() {},
  async retryFailedOpen() {},
  async reopenLostSession() {},
  activatePane() {},
  activateTab() {},
  async closeTab() {},
  moveTab() {},
  splitTab() {},
  movePaneGroup() {},
  splitPaneGroup() {},
  async openLatestRevision() {},
  dismissError() {},
  navigate() {},
  setSplitRatio() {},
};

describe("PhysicalEntriesToolView", () => {
  test("shows the shared animated loading surface while bounded detail is loading", () => {
    const markup = renderPhysicalEntries({
      requestId: "detail-loading",
      subjectKey: "session",
      rowGroup: 0,
      column: 6,
      page: 1,
      data: null,
      loading: true,
      error: null,
    });

    expect(markup).toContain(
      'class="workbench-loading-state is-physical-entries"',
    );
    expect(markup).toContain('role="status"');
    expect(markup).toContain('aria-live="polite"');
    expect(markup).toContain('aria-busy="true"');
    expect(markup).toContain('class="workbench-loading-state__spinner"');
    expect(markup).toContain('class="spinner"');
    expect(markup).toContain('class="workbench-loading-state__skeleton"');
    expect(markup).toContain("Loading Page introspection");
    expect(markup).toContain("Reading bounded Page Detail evidence…");
  });

  test("keeps Page-level provenance in the metadata rail and row details in tooltips", () => {
    const detail = makeMockParquetPageDetail(0, 6, 1);
    const markup = renderPhysicalEntries({
      requestId: "detail-ready",
      subjectKey: "session",
      rowGroup: 0,
      column: 6,
      page: 1,
      data: detail,
      loading: false,
      error: null,
    });
    const railStart = markup.indexOf('class="data-tool-frame__rail"');
    const separatorStart = markup.indexOf('class="data-tool-frame__separator"');
    const contentStart = markup.indexOf('class="data-tool-frame__content"');
    const rail = markup.slice(railStart, separatorStart);
    const content = markup.slice(contentStart);

    expect(rail).toContain('aria-label="Physical value provenance"');
    expect(rail).toContain("Page value stream");
    expect(rail).toContain("is-context-rail");
    expect(content).not.toContain("Physical value provenance");
    expect(content).not.toContain("Page value stream");
    expect(content).toContain("Decoded physical entries");
    expect(content).toContain("parquet-page-detail__encoded-source");
    expect(content).toContain("Physical value ordinal");
    expect(content).toContain("Page-local ordinal among present decoded physical values");
    expect(content).toContain("not a Dictionary index or byte offset");
    expect(content).toContain("exact encoded bytes are not mapped");
    expect(content).toContain('tabindex="0"');
    expect(content).not.toContain("Value #0");
  });

  test("offers the same fixed header close affordance as Preview", () => {
    const detail = makeMockParquetPageDetail(0, 6, 1);
    const markup = renderPhysicalEntries({
      requestId: "detail-ready",
      subjectKey: "session",
      rowGroup: 0,
      column: 6,
      page: 1,
      data: detail,
      loading: false,
      error: null,
    });
    const header = markup.match(/<header>[\s\S]*?<\/header>/)?.[0] ?? "";

    expect(header).toContain('class="data-tool-view__context-dismiss"');
    expect(header).toContain('aria-label="Close Physical entries"');
    expect(header).toContain('class="workbench-icon codicon codicon-close"');
  });
});

function renderPhysicalEntries(
  pageDetail: InspectionPageDetailState,
): string {
  const route = {
    root: "file" as const,
    file: parquetRoute({
      page: "page",
      rowGroup: 0,
      column: 6,
      parquetPage: 1,
    }),
  };
  const tab = {
    sessionId: "session-physical",
    tabId: "tab-physical",
    kind: "file" as const,
    targetKind: "parquetFile" as const,
    sourceName: mockOverview.sourceName,
    sourcePath: mockOverview.sourcePath,
    sourceRevision: mockOverview.sourceRevision,
    fileSize: mockOverview.fileSize,
    modifiedAt: mockOverview.modifiedAt,
    openedAt: mockOverview.modifiedAt,
    duplicateOrdinal: 1,
    presentation: { state: "live" as const },
    resourceReport: "notReported" as const,
    hasError: false,
    closing: false,
    route,
  };
  const pages = makeMockParquetPages(0, 6);
  const session: InspectionSessionBinding = {
    tab,
    route,
    data: {
      quickLook: {},
      targetKind: "parquetFile",
      overview: mockOverview,
      rowGroups: [],
      rowGroupOffset: 0,
      rowGroupLimit: 100,
      rowGroupTotal: mockOverview.rowGroupCount,
      columnPaths: {},
      columnChunks: {},
      pages: {
        "0:6": {
          status: "available",
          rowGroup: 0,
          column: 6,
          offset: 0,
          limit: 100,
          total: pages.length,
          items: pages,
          warnings: [],
        },
      },
      preview: null,
      pageDetail,
      query: null,
    },
    latestRun: null,
    ui: {
      quickLookExpanded: [],
      quickLookHover: null,
      quickLookRowFilter: {},
      activeSection: "row-groups",
      selectedRowGroup: 0,
      selectedColumn: null,
      queryDraft: "SELECT * FROM data",
      busy: null,
      error: null,
      errorCategory: null,
    },
    actions: inspectorActions,
  };
  const pane: WorkspacePaneBinding = {
    id: "pane-physical",
    tabs: [tab],
    activeTabId: tab.tabId,
    activeSession: session,
    activeGeneration: null,
  };

  return renderToStaticMarkup(
    <FormatFrontendProvider store={fixedCapabilityStore}>
    <I18nProvider locale="en">
      <WorkbenchProjectionProvider
        panes={[pane]}
        activePaneId={pane.id}
        rootSelectionInFlight={false}
        runningSessionId={null}
        scrollMemory={{ read: () => 0, write() {} }}
        actions={workspaceActions}
      >
        <FileDataToolPresentationProvider>
          <PhysicalEntriesToolView />
        </FileDataToolPresentationProvider>
      </WorkbenchProjectionProvider>
    </I18nProvider>
  </FormatFrontendProvider>,
  );
}
