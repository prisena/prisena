import { describe, expect, test } from "bun:test";
import {
  FormatFrontendProvider,
  createCompleteFormatFrontendsForTest,
  createFixedFormatCapabilityStore,
} from "../src/formats/frontend";
import { en } from "../src/i18n/en";
import type { DocumentPreviewSlot, InspectionSessionBinding, SessionBusy, WorkspacePaneBinding } from "../src/types";
import { FileDataToolPresentationProvider } from "../src/components/workbench/FileDataToolPresentation";
import { PreviewToolView } from "../src/components/workbench/PreviewToolView";
import { WorkbenchProjectionProvider } from "../src/components/workbench/WorkbenchProjectionContext";
import { PARQUET_PAGES, mockOverview, parquetDocument, recordedRows } from "./documentFixtures";
import { englishMarkup } from "./markupQueries";
import { noopWorkspaceActions, sessionBinding } from "./sessionFixtures";

/*
 * The Preview Tool while the Session's own Query holds its Worker lane: every
 * Preview read is a live read, so it waits, and says so; a read refused
 * meanwhile says it was refused, and reading again is offered once the Query
 * ends. Browser-Mock presentation only.
 */

const fixedCapabilityStore = createFixedFormatCapabilityStore(createCompleteFormatFrontendsForTest());
const escaped = (text: string) => text.replaceAll("&", "&amp;").replaceAll("'", "&#x27;").replaceAll('"', "&quot;");

function renderPreview(session: InspectionSessionBinding): string {
  const pane: WorkspacePaneBinding = {
    id: "pane-preview",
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
        runningSessionIds={session.ui.busy === "query" ? [session.tab.sessionId] : []}
        scrollMemory={{ read: () => 0, write() {} }}
        actions={noopWorkspaceActions()}
      >
        <FileDataToolPresentationProvider>
          <PreviewToolView />
        </FileDataToolPresentationProvider>
      </WorkbenchProjectionProvider>
    </FormatFrontendProvider>,
  );
}

function landing(busy: SessionBusy, preview: DocumentPreviewSlot | null = null): InspectionSessionBinding {
  return sessionBinding({ ui: { busy }, document: { preview } });
}

function slot(rows: Partial<DocumentPreviewSlot["rows"]>): DocumentPreviewSlot {
  return {
    pageId: mockOverview.document.pages[0]!.id,
    title: "Logical rows of the file",
    operation: PARQUET_PAGES.filePreview,
    rows: { requestId: "preview-1", offset: 0, limit: 50, loading: false, data: null, error: null, ...rows },
  };
}

const buttonNamed = (html: string, label: string) => html.match(new RegExp(`<button[^>]*>(?:<span[^>]*workbench-icon[^>]*></span>|<svg[^>]*workbench-icon[\\s\\S]*?</svg>)?${label}(?:<span class="document-link__drill"[^>]*><span[^>]*></span></span>)?</button>`))?.[0] ?? "";

describe("the Preview Tool while the Session's Query runs", () => {
  test("offers the page's read disabled with the reason, and enabled once the Query ends", () => {
    const readLabel = en["preview.readBlock"].replace("{title}", "Logical rows of the file");
    const held = renderPreview(landing("query"));
    expect(held).toContain(escaped(en["document.readWaits"]));
    expect(buttonNamed(held, readLabel)).toContain('disabled=""');
    expect(buttonNamed(held, readLabel)).toContain(`title="${escaped(en["document.readWaits"])}"`);
    const free = renderPreview(landing(null));
    expect(free).not.toContain(escaped(en["document.readWaits"]));
    expect(buttonNamed(free, readLabel)).not.toContain("disabled");
  });

  test("says a refused read was refused, and offers reading again once the Query ends", () => {
    const refused = slot({ error: "This read waits for the running Query on this Session", refusal: "queryRunning" });
    const held = renderPreview(landing("query", refused));
    expect(held).toContain(escaped(en["document.readRefused"]));
    expect(held).not.toContain('role="alert"');
    expect(held).not.toContain(en["preview.failed"]);
    expect(buttonNamed(held, en["document.previewReadAgain"])).toContain('disabled=""');
    const after = renderPreview(landing(null, refused));
    expect(after).not.toContain(escaped(en["document.readRefused"]));
    expect(after).toContain(escaped(en["preview.toolReadyMessage"]));
    expect(buttonNamed(after, en["document.previewReadAgain"])).not.toContain("disabled");
  });

  test("keeps a delivered window readable and states that its next window waits", () => {
    const data = recordedRows(parquetDocument, PARQUET_PAGES.filePreview, 0, 50);
    const held = renderPreview(landing("query", slot({ data })));
    expect(held).toContain("preview-tool-surface is-waiting");
    expect(held).toContain(escaped(en["document.readWaits"]));
    const free = renderPreview(landing(null, slot({ data })));
    expect(free).not.toContain("is-waiting");
    expect(free).not.toContain(escaped(en["document.readWaits"]));
  });
});

describe("the Preview Tool's window account", () => {
  const data = recordedRows(parquetDocument, PARQUET_PAGES.filePreview, 0, 50);

  test("names the Row Groups its rows fall in, each a way into that Row Group's page", () => {
    const html = renderPreview(landing(null, slot({ data })));
    expect(html).toContain(escaped(en["preview.inWindow"].replace("{label}", "Row Group")));
    const target = html.match(/<button[^>]*aria-label="Open Row Group #0"[^>]*>/)?.[0] ?? "";
    expect(target).not.toBe("");
    expect(target).not.toContain("disabled");
  });

  test("states the byte bound as a tag and its warnings behind their own disclosure", () => {
    const bounded = { ...data, byteLimited: true, warnings: ["A Page's row range was read from the footer."] };
    const html = renderPreview(landing(null, slot({ data: bounded })));
    expect(html).toContain(en["preview.capture"]);
    expect(html).toContain(`>${en["preview.byteLimited"]}<`);
    expect(html).toContain('<details class="evidence-warnings');
    expect(html).toContain(escaped("A Page's row range was read from the footer."));
    // Neither is restated among the window's notes.
    expect(html).not.toContain(en["document.rowsByteLimited"]);
  });

  test("draws a scope that cannot be read as rows as its reason under its code", () => {
    const unavailable = {
      ...data,
      annotations: [],
      unavailable: { code: "pageNotData", message: "Dictionary Pages hold no rows." },
    };
    const html = renderPreview(landing(null, slot({ data: unavailable })));
    const tile = html.match(/<div class="document-rows-unavailable" role="status">[\s\S]*?<\/code><\/div><\/div>/)?.[0] ?? "";
    expect(tile).toContain(en["document.rowsUnavailableTitle"]);
    expect(tile).toContain("Dictionary Pages hold no rows.");
    expect(tile).toContain("<code>pageNotData</code>");
  });
});
