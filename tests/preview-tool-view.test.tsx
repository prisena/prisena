import { operationFailureFromError } from "../src/api/operationFailure";
import { describe, expect, test } from "bun:test";
import { act } from "react";
import {
  FormatFrontendProvider,
  createCompleteFormatFrontendsForTest,
  createFixedFormatCapabilityStore,
} from "../src/formats/frontend";
import { I18nProvider } from "../src/i18n";
import { en } from "../src/i18n/en";
import type {
  DocumentOverview,
  DocumentPreviewSlot,
  InspectionSessionBinding,
  SessionBusy,
  WorkspacePaneBinding,
} from "../src/types";
import { FileDataToolPresentationProvider } from "../src/components/workbench/FileDataToolPresentation";
import { PreviewToolView } from "../src/components/workbench/PreviewToolView";
import { WorkbenchProjectionProvider } from "../src/components/workbench/WorkbenchProjectionContext";
import { PARQUET_PAGES, mockOverview, mockRemoteOverview, parquetDocument, recordedRows } from "./documentFixtures";
import { englishMarkup } from "./markupQueries";
import { mountReactDom } from "./reactDomFixture";
import { noopWorkspaceActions, sessionBinding } from "./sessionFixtures";

/*
 * The Preview Tool while the Session's own Query holds its Worker lane: every
 * Preview read is a live read, so it waits, and says so. On a local source the
 * Tool then reads on its own (ADR-0179), a read refused meanwhile included; on
 * a remote one it offers the read, and a refused read says it was refused and
 * offers reading again once the Query ends. Browser-Mock presentation only.
 */

const fixedCapabilityStore = createFixedFormatCapabilityStore(createCompleteFormatFrontendsForTest());
const escaped = (text: string) => text.replaceAll("&", "&amp;").replaceAll("'", "&#x27;").replaceAll('"', "&quot;");

function previewTool(session: InspectionSessionBinding, shown: boolean) {
  const pane: WorkspacePaneBinding = {
    id: "pane-preview",
    tabs: [session.tab],
    activeTabId: session.tab.tabId,
    activeSession: session,
    activeGeneration: null,
  };
  return (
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
          <PreviewToolView shown={shown} />
        </FileDataToolPresentationProvider>
      </WorkbenchProjectionProvider>
    </FormatFrontendProvider>
  );
}

function renderPreview(session: InspectionSessionBinding, shown = true): string {
  return englishMarkup(previewTool(session, shown));
}

function landing(
  busy: SessionBusy,
  preview: DocumentPreviewSlot | null = null,
  overview: DocumentOverview = mockOverview,
): InspectionSessionBinding {
  return sessionBinding({ overview, ui: { busy }, document: { preview } });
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

const readLabel = en["preview.readBlock"].replace("{title}", "Logical rows of the file");
const refusedSlot = () => slot({ error: operationFailureFromError("This read waits for the running Query on this Session"), refusal: "queryRunning" });

describe("the Preview Tool while the Session's Query runs", () => {
  test("on a local source, says its read waits and offers nothing to press; once the Query ends it reads", () => {
    const held = renderPreview(landing("query"));
    expect(held).toContain(escaped(en["document.readWaits"]));
    expect(held).not.toContain(escaped(en["preview.loading"]));
    expect(buttonNamed(held, readLabel)).toBe("");
    // Shown or not, a page whose rows the Tool owes says it is reading them.
    for (const shown of [true, false]) {
      const free = renderPreview(landing(null), shown);
      expect(free).not.toContain(escaped(en["document.readWaits"]));
      expect(free).toContain(escaped(en["preview.loading"]));
      expect(buttonNamed(free, readLabel)).toBe("");
    }
  });

  test("on a remote source, offers the page's read disabled with the reason, and enabled once the Query ends", () => {
    const held = renderPreview(landing("query", null, mockRemoteOverview));
    expect(held).toContain(escaped(en["document.readWaits"]));
    expect(buttonNamed(held, readLabel)).toContain('disabled=""');
    expect(buttonNamed(held, readLabel)).toContain(`title="${escaped(en["document.readWaits"])}"`);
    const free = renderPreview(landing(null, null, mockRemoteOverview));
    expect(free).not.toContain(escaped(en["document.readWaits"]));
    expect(free).not.toContain(escaped(en["preview.loading"]));
    expect(buttonNamed(free, readLabel)).not.toContain("disabled");
  });

  test("on a local source, a refused read waits like an unread one and reads again once the Query ends", () => {
    const held = renderPreview(landing("query", refusedSlot()));
    expect(held).toContain(escaped(en["document.readWaits"]));
    expect(held).not.toContain(escaped(en["document.readRefused"]));
    expect(held).not.toContain('role="alert"');
    expect(buttonNamed(held, en["document.previewReadAgain"])).toBe("");
    const after = renderPreview(landing(null, refusedSlot()));
    expect(after).toContain(escaped(en["preview.loading"]));
    expect(buttonNamed(after, en["document.previewReadAgain"])).toBe("");
  });

  test("on a remote source, says a refused read was refused, and offers reading again once the Query ends", () => {
    const refused = { ...refusedSlot(), pageId: mockRemoteOverview.document.pages[0]!.id };
    const held = renderPreview(landing("query", refused, mockRemoteOverview));
    expect(held).toContain(escaped(en["document.readRefused"]));
    expect(held).not.toContain('role="alert"');
    expect(held).not.toContain(en["preview.failed"]);
    expect(buttonNamed(held, en["document.previewReadAgain"])).toContain('disabled=""');
    const after = renderPreview(landing(null, refused, mockRemoteOverview));
    expect(after).not.toContain(escaped(en["document.readRefused"]));
    expect(after).not.toContain(escaped(en["preview.loading"]));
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

describe("the read the Preview Tool asks for while the reader sees it (ADR-0179)", () => {
  /** A Session whose Tool records each time it asks the Session I/O for its read. */
  function asking(
    busy: SessionBusy,
    preview: DocumentPreviewSlot | null = null,
    overview: DocumentOverview = mockOverview,
  ) {
    const asks: string[] = [];
    const session = sessionBinding({
      overview, ui: { busy }, document: { preview },
      actions: { ensurePreview: async () => { asks.push(session.tab.tabId); } },
    });
    return { session, asks };
  }
  const mount = (session: InspectionSessionBinding, shown: boolean) => (
    mountReactDom(<I18nProvider locale="en">{previewTool(session, shown)}</I18nProvider>)
  );
  /** The ask waits one task, so the Workbench's leases are open when it lands. */
  const settle = () => act(async () => { await new Promise((resolve) => setTimeout(resolve, 10)); });

  test("asks once the reader sees the Tool, and not while it is hidden", async () => {
    const { session, asks } = asking(null);
    const dom = await mount(session, false);
    try {
      await settle();
      expect(asks).toEqual([]);
      await dom.update(<I18nProvider locale="en">{previewTool(session, true)}</I18nProvider>);
      await settle();
      expect(asks).toEqual([session.tab.tabId]);
      // Drawn again over the same page, it asks nothing more.
      await dom.update(<I18nProvider locale="en">{previewTool(session, true)}</I18nProvider>);
      await settle();
      expect(asks).toHaveLength(1);
    } finally { await dom.dispose(); }
  });

  test("asks nothing while the Session's Query runs, and asks once it ends", async () => {
    const held = asking("query");
    const dom = await mount(held.session, true);
    try {
      await settle();
      expect(held.asks).toEqual([]);
      const free = asking(null);
      await dom.update(<I18nProvider locale="en">{previewTool(free.session, true)}</I18nProvider>);
      await settle();
      expect(free.asks).toHaveLength(1);
    } finally { await dom.dispose(); }
  });

  test("asks nothing of a remote source, which reads on the Tool's Read", async () => {
    const { session, asks } = asking(null, null, mockRemoteOverview);
    const dom = await mount(session, true);
    try {
      await settle();
      expect(asks).toEqual([]);
      expect(dom.container.textContent).toContain(readLabel);
    } finally { await dom.dispose(); }
  });

  test("asks again for a window the Query refused, never for one delivered or failed", async () => {
    const data = recordedRows(parquetDocument, PARQUET_PAGES.filePreview, 0, 50);
    for (const [rows, expected] of [
      [{ error: operationFailureFromError("This read waits for the running Query on this Session"), refusal: "queryRunning" as const }, 1],
      [{ data }, 0],
      [{ error: operationFailureFromError("The source changed") }, 0],
      [{ loading: true }, 0],
    ] as const) {
      const { session, asks } = asking(null, slot(rows));
      const dom = await mount(session, true);
      try {
        await settle();
        expect(asks).toHaveLength(expected);
      } finally { await dom.dispose(); }
    }
  });
});
