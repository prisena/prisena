import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import {
  FormatFrontendProvider,
  createCompleteFormatFrontendsForTest,
  createFixedFormatCapabilityStore,
} from "../src/formats/frontend";
import { I18nProvider } from "../src/i18n";
import type { InspectionSessionBinding, WorkspacePaneBinding } from "../src/types";
import { WorkbenchProjectionProvider } from "../src/components/workbench/WorkbenchProjectionContext";
import { FileDataToolPresentationProvider } from "../src/components/workbench/FileDataToolPresentation";
import { PhysicalEntriesToolView } from "../src/components/workbench/PhysicalEntriesToolView";
import { PARQUET_PAGES, parquetDocument, recordedPage } from "./documentFixtures";
import { noopWorkspaceActions, sessionBinding } from "./sessionFixtures";

const fixedCapabilityStore = createFixedFormatCapabilityStore(createCompleteFormatFrontendsForTest());
const detail = recordedPage(parquetDocument, PARQUET_PAGES.pageDetail001, "page-detail:0:0:1");
const descriptor = { id: detail.id, title: detail.title, breadcrumbs: detail.breadcrumbs, load: PARQUET_PAGES.pageDetail001 };
const detailRoute = { root: "file" as const, file: { kind: "parquetFile" as const, page: { page: "document" as const, pageId: detail.id } } };

function renderPhysicalEntries(session: InspectionSessionBinding): string {
  const pane: WorkspacePaneBinding = {
    id: "pane-physical",
    tabs: [session.tab],
    activeTabId: session.tab.tabId,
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
          runningSessionIds={[]}
          scrollMemory={{ read: () => 0, write() {} }}
          actions={noopWorkspaceActions()}
        >
          <FileDataToolPresentationProvider>
            <PhysicalEntriesToolView />
          </FileDataToolPresentationProvider>
        </WorkbenchProjectionProvider>
      </I18nProvider>
    </FormatFrontendProvider>,
  );
}

describe("PhysicalEntriesToolView", () => {
  test("draws the page's physical blocks with the page as its scope", () => {
    const markup = renderPhysicalEntries(sessionBinding({
      route: detailRoute,
      document: { descriptors: { [detail.id]: descriptor }, pages: { [detail.id]: { status: "loaded", page: detail } } },
    }));
    const railStart = markup.indexOf('class="data-tool-frame__rail"');
    const contentStart = markup.indexOf('class="data-tool-frame__content"');
    const rail = markup.slice(railStart, contentStart);
    const content = markup.slice(contentStart);
    expect(rail).toContain("Physical entries");
    expect(rail).toContain(detail.title);
    // The recorded decoded entries, verbatim, and nothing the page itself shows.
    expect(content).toContain("Decoded physical entries");
    expect(content).toContain("Physical value ordinal");
    expect(content).toContain("Decoded physical value");
    expect(content).not.toContain("Page header");
  });

  test("draws nothing on a page with no physical blocks, or before the page is read", () => {
    expect(renderPhysicalEntries(sessionBinding())).toBe("");
    expect(renderPhysicalEntries(sessionBinding({
      route: detailRoute,
      document: { descriptors: { [detail.id]: descriptor } },
    }))).toBe("");
  });
});
