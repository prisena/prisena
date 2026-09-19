import { describe, expect, test } from "bun:test";
import {
  FormatFrontendProvider,
  createCompleteFormatFrontendsForTest,
  createFixedFormatCapabilityStore,
} from "../src/formats/frontend";

const fixedCapabilityStore = createFixedFormatCapabilityStore(createCompleteFormatFrontendsForTest());
import { renderToStaticMarkup } from "react-dom/server";
import {
  mockOrcOverview,
  mockOrcStreamDetail,
  mockOrcStreamPage,
} from "../src/api/formatBrowserFixtures";
import { PhysicalEntriesToolView } from "../src/components/workbench/PhysicalEntriesToolView";
import {
  FileDataToolPresentationProvider,
} from "../src/components/workbench/FileDataToolPresentation";
import { WorkbenchProjectionProvider } from "../src/components/workbench/WorkbenchProjectionContext";
import { I18nProvider } from "../src/i18n";
import type {
  InspectionSessionBinding,
  InspectorWorkspaceActions,
  WorkspacePaneBinding,
} from "../src/types";

const workspaceActions = {} as InspectorWorkspaceActions;

describe("ORC Physical entries Tool", () => {
  test("projects exact Stream storage framing in the Bottom Tool", () => {
    const detail = mockOrcStreamDetail(0);
    const route = {
      root: "file" as const,
      file: {
        kind: "orcFile" as const,
        page: { page: "stream" as const, stripe: 0, stream: 0 },
      },
    };
    const tab = {
      sessionId: "session-orc-physical",
      tabId: "tab-orc-physical",
      kind: "file" as const,
      targetKind: "orcFile" as const,
      sourceName: mockOrcOverview.sourceName,
      sourcePath: mockOrcOverview.sourcePath,
      sourceRevision: mockOrcOverview.sourceRevision,
      fileSize: mockOrcOverview.fileSize,
      modifiedAt: mockOrcOverview.modifiedAt,
      openedAt: mockOrcOverview.modifiedAt,
      duplicateOrdinal: 1,
      presentation: { state: "live" as const },
      resourceReport: "notReported" as const,
      hasError: false,
      closing: false,
      route,
    };
    const session: InspectionSessionBinding = {
      tab,
      route,
      data: {
        quickLook: {},
        targetKind: "orcFile",
        overview: mockOrcOverview,
        schema: null,
        stripes: null,
        columns: {},
        streams: { "0:all": mockOrcStreamPage(undefined, 0, 100) },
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
      },
      latestRun: null,
      ui: {
        quickLookExpanded: [],
        quickLookHover: null,
        quickLookRowFilter: {},
        activeSection: "overview",
        selectedRowGroup: null,
        selectedColumn: null,
        queryDraft: "SELECT * FROM data",
        busy: null,
        error: null,
        errorCategory: null,
      },
      actions: {} as InspectionSessionBinding["actions"],
    };
    const pane: WorkspacePaneBinding = {
      id: "pane-orc-physical",
      tabs: [tab],
      activeTabId: tab.tabId,
      activeSession: session,
      activeGeneration: null,
    };

    const markup = renderToStaticMarkup(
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

    expect(markup).toContain('aria-label="ORC physical Stream entries"');
    expect(markup).toContain("Stream 0");
    // The rail states the Stream kind in the reader's language, not the raw
    // proto spelling the file carries — but the spelling stays recoverable,
    // because `orc-tools meta` and the ORC spec both print the enum token and
    // a reader cross-referencing them has nothing else to match on.
    expect(markup).toContain("Row Index");
    expect(markup).not.toContain(">ROW_INDEX<");
    expect(markup).toContain('title="ROW_INDEX"');
    expect(markup).toContain('aria-label="ORC Stream storage framing entries"');
    // Framing is a format token, so it wears the kind-badge grammar its
    // neighbouring Stream-kind cell uses. A `Tag` would band it as a
    // judgement — compressed reading as good news against a neutral rest.
    expect(markup).toContain("Compressed chunk");
    expect(markup).toContain('title="compressedChunk"');
    expect(markup).not.toMatch(/class="tag tag--\w+">Compressed chunk/);
    expect(markup).toContain("Header bytes");
    expect(markup).toContain("Payload bytes");
    expect(markup).toContain('class="pager"');
    expect(markup).toContain('aria-label="Close Physical entries"');
    expect(markup).not.toContain("Positions");
    expect(markup).not.toContain("Bitset words");
    expect(markup).not.toContain("Decoded physical Page entries");
  });
});
