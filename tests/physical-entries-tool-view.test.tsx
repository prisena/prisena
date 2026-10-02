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
  test("draws the page's physical blocks with the page as its scope", () => {
    const markup = renderPhysicalEntries(sessionBinding({
      route: detailRoute,
      document: { descriptors: { [detail.id]: descriptor }, pages: { [detail.id]: { status: "loaded", page: detail } } },
    }));
    const railStart = markup.indexOf('class="data-tool-frame__rail"');
    const contentStart = markup.indexOf('class="data-tool-frame__content"');
    const rail = markup.slice(railStart, contentStart);
    const content = markup.slice(contentStart);
    // The subject in the Document's grammar, in the Page level's tone: the
    // Tool's kind over the page's own name.
    expect(rail).toContain('class="tool-page__subject is-page"');
    expect(rail).toContain('<span class="eyebrow">Physical entries</span>');
    expect(rail).toContain('<h2 title="Page #1">Page #1</h2>');
    // One toggle needs no group around it; the rail names itself apart from the region.
    expect(rail).not.toContain('role="group"');
    expect(rail).toContain('aria-label="Physical entries context"');
    expect(markup).toContain('role="region" aria-label="Physical entries of this page"');
    // The page is the scope, named by its trail, each level under its own icon.
    const trail = rail.slice(rail.indexOf('class="preview-scope-trail"'));
    for (const crumb of detail.breadcrumbs) expect(trail).toContain(`title="${crumb.label}"`);
    expect(trail).toContain('class="preview-scope-trail__segment is-row-group"');
    expect(trail).toContain('class="preview-scope-trail__segment is-column-chunk"');
    expect(trail).toContain('class="preview-scope-trail__segment is-page"');
    expect(detail.breadcrumbs.at(-1)).toEqual({ label: "Page #1 · Data Page V2", icon: "page" });
    // The recorded decoded entries, verbatim, and nothing the page itself shows.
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
