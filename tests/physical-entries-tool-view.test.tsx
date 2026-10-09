import { describe, expect, test } from "bun:test";
import {
  FormatFrontendProvider,
  createCompleteFormatFrontendsForTest,
  createFixedFormatCapabilityStore,
} from "../src/formats/frontend";
import type { InspectionSessionBinding, WorkspacePaneBinding } from "../src/types";
import { WorkbenchProjectionProvider } from "../src/components/workbench/WorkbenchProjectionContext";
import { FileDataToolPresentationProvider } from "../src/components/workbench/FileDataToolPresentation";
import { PhysicalEntriesToolView } from "../src/components/workbench/PhysicalEntriesToolView";
import { PARQUET_PAGES, parquetDocument, recordedPage } from "./documentFixtures";
import { englishMarkup } from "./markupQueries";
import { noopWorkspaceActions, sessionBinding } from "./sessionFixtures";

const fixedCapabilityStore = createFixedFormatCapabilityStore(createCompleteFormatFrontendsForTest());
// Page #1 as its detail read (ADR-0160) completes it.
const detail = recordedPage(parquetDocument, PARQUET_PAGES.page001Detail, "page:0:0:1");
const descriptor = { id: detail.id, title: detail.title, breadcrumbs: detail.breadcrumbs, load: PARQUET_PAGES.page001 };
const detailRoute = { root: "file" as const, file: { kind: "parquetFile" as const, page: { page: "document" as const, pageId: detail.id } } };

function renderPhysicalEntries(session: InspectionSessionBinding): string {
  const pane: WorkspacePaneBinding = {
    id: "pane-physical",
    tabs: [session.tab],
    activeTabId: session.tab.tabId,
    activeSession: session,
    activeGeneration: null,
  };
  return englishMarkup(
    <FormatFrontendProvider store={fixedCapabilityStore}>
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
    </FormatFrontendProvider>,
  );
}

describe("PhysicalEntriesToolView", () => {
  test("draws the page's physical blocks under the page's name, with no rail beside them", () => {
    const markup = renderPhysicalEntries(sessionBinding({
      route: detailRoute,
      document: { descriptors: { [detail.id]: descriptor }, pages: { [detail.id]: { status: "loaded", page: detail } } },
    }));
    // The subject in the Document's grammar, in the Page level's tone: the
    // Tool's kind over the page's own name.
    expect(markup).toContain('class="tool-page__subject is-page"');
    expect(markup).toContain('<span class="eyebrow">Physical entries</span>');
    expect(markup).toContain('<h2 title="Page #1">Page #1</h2>');
    expect(markup).toContain('role="region" aria-label="Physical entries of this page"');
    // Where the page sits is the breadcrumb's and its Revision the Properties
    // Tool's, so there is no context rail to state them again (ADR-0175).
    expect(markup).not.toContain("data-tool-frame__rail");
    expect(markup).not.toContain("preview-scope-trail");
    expect(markup).not.toContain("Target Revision");
    // The recorded decoded entries, verbatim, and nothing the page itself shows.
    const content = markup.slice(markup.indexOf('class="tool-page__content"'));
    expect(content).toContain("Decoded physical entries");
    expect(content).toContain("Physical value ordinal");
    expect(content).toContain("Decoded physical value");
    expect(content).not.toContain("On-disk Page payload");
    expect(content).not.toContain("Stored payload");
  });

  test("draws nothing on a page with no physical blocks, or before the page is read", () => {
    expect(renderPhysicalEntries(sessionBinding())).toBe("");
    expect(renderPhysicalEntries(sessionBinding({
      route: detailRoute,
      document: { descriptors: { [detail.id]: descriptor } },
    }))).toBe("");
  });
});
