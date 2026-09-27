import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { InspectorWorkbench } from "../src/components/workbench/InspectorWorkbench";
import {
  createFixedFormatCapabilityStore,
  createReducedFormatFrontendsForTest,
  FormatFrontendProvider,
  type FormatCapabilities,
} from "../src/formats/frontend";
import { I18nProvider } from "../src/i18n";
import { mockOverview } from "../src/mockData";
import { ThemeProvider } from "../src/theme";
import type {
  InspectionSessionBinding,
  InspectorActions,
  InspectorWorkspaceActions,
  SessionPresentationState,
  WorkspacePaneBinding,
} from "../src/types";
import { idleGeneratorController } from "./generationFixtures";

// The theme reads the system appearance while the Shell renders on the server.
Object.defineProperty(globalThis, "window", {
  configurable: true,
  value: {
    matchMedia: () => ({ matches: true, addEventListener() {}, removeEventListener() {} }),
  },
});

const workspaceActions: InspectorWorkspaceActions = {
  async openFormat() {},
  async openFile() {},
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

const PARQUET_FUNCTIONS = [
  "parquet.recognize",
  "parquet.open",
  "parquet.schema",
  "parquet.row-groups",
  "parquet.column-chunks",
  "parquet.pages",
  "parquet.quick-look",
  "parquet.preview",
  "parquet.page-introspect",
  "parquet.query",
  "parquet.generate",
];

function session(presentation: SessionPresentationState): InspectionSessionBinding {
  const route = { root: "file", file: { kind: "parquetFile", page: { page: "overview" } } } as const;
  return {
    tab: {
      sessionId: "session-1",
      targetKind: "parquetFile",
      sourceName: mockOverview.sourceName,
      sourcePath: mockOverview.sourcePath,
      sourceRevision: mockOverview.sourceRevision,
      fileSize: mockOverview.fileSize,
      modifiedAt: mockOverview.modifiedAt,
      openedAt: mockOverview.modifiedAt,
      duplicateOrdinal: 1,
      presentation,
      resourceReport: presentation.state === "lost" ? "lastReported" : "notReported",
      hasError: false,
      closing: false,
      tabId: "tab-1",
      kind: "file",
      route,
      producer: null,
    },
    route,
    data: {
      targetKind: "parquetFile",
      overview: mockOverview,
      quickLook: {},
      rowGroups: [],
      rowGroupOffset: 0,
      rowGroupLimit: 100,
      rowGroupTotal: mockOverview.rowGroupCount,
      columnPaths: {},
      columnChunks: {},
      pages: {},
      preview: null,
      pageDetail: null,
      query: null,
    },
    latestRun: null,
    ui: {
      activeSection: "overview",
      selectedRowGroup: null,
      selectedColumn: null,
      queryDraft: "SELECT * FROM data",
      busy: null,
      error: null,
      errorCategory: null,
      quickLookExpanded: [],
      quickLookHover: null,
      quickLookRowFilter: {},
    },
    actions: { targetKind: "parquetFile" } as unknown as InspectorActions,
  };
}

function render(current: InspectionSessionBinding, capabilities: FormatCapabilities): string {
  const pane: WorkspacePaneBinding = {
    id: "pane-1",
    tabs: [current.tab],
    activeTabId: current.tab.tabId,
    activeSession: current,
    activeGeneration: null,
  };
  return renderToStaticMarkup(
    <I18nProvider locale="en">
      <FormatFrontendProvider store={createFixedFormatCapabilityStore(capabilities)}>
        <ThemeProvider>
          <InspectorWorkbench
            generatorController={idleGeneratorController()}
            workspaceRoot={null}
            panes={[pane]}
            layout={{ kind: "pane", paneId: "pane-1" }}
            activePaneId="pane-1"
            rootSelectionInFlight={false}
            runningSessionIds={[]}
            error={null}
            errorCategory={null}
            browserPreview={false}
            workspaceActions={workspaceActions}
          />
        </ThemeProvider>
      </FormatFrontendProvider>
    </I18nProvider>,
  );
}

const LOST: SessionPresentationState = {
  state: "lost",
  entryReference: "worker-entry-test",
  epochReference: "worker-entry-test:1",
  directoryRevision: "4",
};

describe("lost Session presentation", () => {
  test("keeps last delivered evidence visible and inert with a Reopen that waits on the Worker", () => {
    const failed = createReducedFormatFrontendsForTest({ declared: PARQUET_FUNCTIONS, workerStatus: "failed" });
    const markup = render(session(LOST), failed);
    expect(markup).toContain("Worker connection lost");
    expect(markup).toContain('data-entry-reference="worker-entry-test"');
    expect(markup).toContain('data-epoch-reference="worker-entry-test:1"');
    expect(markup).toContain('class="session-lost__evidence" aria-disabled="true"');
    expect(markup).toContain("Last reported");
    expect(markup).toContain('data-reopen="blocked"');
    expect(markup).toContain("Retry the Worker from Worker status before reopening.");
    expect(markup).toContain("Show Worker status");
    // The Overview evidence below the banner is still rendered.
    expect(markup).toContain(mockOverview.sourceName);

    const starting = createReducedFormatFrontendsForTest({ declared: PARQUET_FUNCTIONS, workerStatus: "starting" });
    const waiting = render(session(LOST), starting);
    expect(waiting).toContain('data-reopen="waits"');
    expect(waiting).toContain("waits for the Worker to start");

    const ready = createReducedFormatFrontendsForTest({ declared: PARQUET_FUNCTIONS });
    const reopenable = render(session(LOST), ready);
    expect(reopenable).toContain('data-reopen="ready"');
    expect(reopenable).not.toContain('class="session-lost__reopen" aria-disabled');
  });

  test("a live Session draws no banner and no inert wrapper", () => {
    const ready = createReducedFormatFrontendsForTest({ declared: PARQUET_FUNCTIONS });
    const markup = render(session({ state: "live" }), ready);
    expect(markup).not.toContain("Worker connection lost");
    expect(markup).not.toContain("session-lost__evidence");
    expect(markup).toContain(mockOverview.sourceName);
  });

  test("an unavailable route explains its Callability and links Worker status instead of dispatching", () => {
    const failed = createReducedFormatFrontendsForTest({ declared: PARQUET_FUNCTIONS, workerStatus: "failed" });
    const markup = render(session({ state: "live" }), failed);
    expect(markup).toContain('data-format-function-id="parquet.open"');
    expect(markup).toContain('data-callability="workerFailed"');
    expect(markup).toContain("Open Worker status for the explanation and retry");
    const lazy = createReducedFormatFrontendsForTest({ declared: PARQUET_FUNCTIONS, workerStatus: "notStarted" });
    expect(render(session({ state: "live" }), lazy)).not.toContain("data-callability=");
  });
});
