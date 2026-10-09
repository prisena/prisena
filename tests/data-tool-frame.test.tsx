import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { PreviewContextRail, PreviewPager } from "../src/components/workbench/PreviewToolView";
import type { ActivePreviewContext } from "../src/components/workbench/activeTabTools";
import * as dataToolFrameModule from "../src/components/workbench/DataToolFrame";
import {
  FileDataToolFrame,
  FileDataToolPresentationProvider,
  scheduleFileDataToolFocus,
} from "../src/components/workbench/FileDataToolPresentation";
import { createPresentationMemory } from "../src/shared/presentationMemory";
import { ToolPage } from "../src/components/workbench/ToolPage";
import { PARQUET_PAGES, parquetDocument, recordedRows } from "./documentFixtures";
import { englishMarkup } from "./markupQueries";
import { stylesheet } from "./stylesheet";

const { DataToolFrame } = dataToolFrameModule;
const dataToolFrameSource = await Bun.file(
  new URL("../src/components/workbench/DataToolFrame.tsx", import.meta.url),
).text();

describe("DataToolFrame", () => {
  test("keeps its resize policy behind the component interface", () => {
    expect(Object.keys(dataToolFrameModule)).toEqual(["DataToolFrame"]);
  });

  test("keeps one ResizeObserver while a controlled rail width changes", () => {
    expect(dataToolFrameSource).toContain(
      "const railWidthIsControlled = requestedRailWidth !== undefined;",
    );
    expect(dataToolFrameSource).toContain(
      "if (!railWidthIsControlled) {",
    );
    expect(dataToolFrameSource).toContain(
      "}, [railWidthIsControlled]);",
    );
    expect(dataToolFrameSource).not.toContain("}, [requestedRailWidth]);");
  });

  test("exposes one accessible adjustable rail without learning Tool ownership", () => {
    const markup = renderToStaticMarkup(
      <DataToolFrame
        resizeLabel="Resize preview context"
        rail={<aside>Preview-owned context</aside>}
      >
        <section>Preview-owned rows</section>
      </DataToolFrame>,
    );

    expect(markup).toContain('data-rail-width="280"');
    expect(markup).toContain('role="separator"');
    expect(markup).toContain('aria-label="Resize preview context"');
    expect(markup).toContain('aria-orientation="vertical"');
    expect(markup).toContain('aria-valuemin="220"');
    // No fixed ceiling (ADR-0174): until the frame is measured the rail's
    // own width is as far as it is known to go.
    expect(markup).toContain('aria-valuemax="280"');
    expect(markup).toContain('aria-valuenow="280"');
    expect(markup).toContain("Preview-owned context");
    expect(markup).toContain("Preview-owned rows");
  });

  test("removes the metadata rail and separator when a controlled File view hides it", () => {
    const markup = renderToStaticMarkup(
      <DataToolFrame
        resizeLabel="Resize preview context"
        rail={<aside>Preview-owned context</aside>}
        railVisible={false}
        requestedRailWidth={318}
        onRailWidthChange={() => {}}
      >
        <section>Preview-owned rows</section>
      </DataToolFrame>,
    );

    expect(markup).toContain('data-rail-width="318"');
    expect(markup).toContain('data-rail-visible="false"');
    expect(markup).not.toContain("Preview-owned context");
    expect(markup).not.toContain('role="separator"');
    expect(markup).toContain("Preview-owned rows");
  });

  test("keeps configuration reachable in a compact left strip while metadata is hidden", () => {
    const markup = renderToStaticMarkup(
      <DataToolFrame resizeLabel="Resize context" railVisible={false}
        railHeader={<header><button type="button">Restore metadata</button></header>}
        rail={<aside>Scope and bounds</aside>}>
        <section>Retained rows</section>
      </DataToolFrame>,
    );
    expect(markup).toContain('class="data-tool-frame__controls"');
    expect(markup).toContain("Restore metadata");
    expect(markup).not.toContain("Scope and bounds");
    expect(markup).not.toContain('role="separator"');
    expect(markup).toContain("Retained rows");
  });
});

describe("Preview context rail", () => {
  test("owns a fixed header dismiss action and a separate Preview navigation row", () => {
    const data = { ...recordedRows(parquetDocument, PARQUET_PAGES.filePreview, 0, 50), evidenceOrigin: "browserMock" as const };
    const slot = {
      pageId: "overview",
      title: "Logical rows of the file",
      operation: PARQUET_PAGES.filePreview,
      rows: { requestId: "preview-1", offset: 0, limit: 50, loading: false, data, error: null },
    };
    const context: ActivePreviewContext = {
      kind: "filePreview",
      sessionId: "session-preview",
      tabId: "tab-preview",
      pageId: "overview",
      pageTitle: "Overview",
      subjectName: "events.parquet",
      blocks: [],
      slot,
    };
    const markup = englishMarkup(
      <PreviewContextRail
        context={context}
        slot={slot}
        pager={<PreviewPager slot={slot} onPageChange={() => {}} />}
      />,
    );

    // The Tool page's header names the subject; the rail draws no heading of
    // its own. The window's scope is its own title: what the rows are of is
    // the page the Tool names and the breadcrumb above it (ADR-0175).
    expect(markup).not.toContain("<header");
    expect(markup).not.toContain('aria-label="Close preview"');
    expect(markup).toContain('<dd title="Logical rows of the file">Logical rows of the file</dd>');
    expect(markup).not.toContain("preview-scope-trail");
    // An exact window is the Pager's to state, and the Revision the Properties Tool's.
    expect(markup).not.toContain(">Window<");
    expect(markup).not.toContain(">Target Revision<");
    expect(markup).toContain("Browser mock");
    expect(markup).toContain('aria-label="Next window of Data preview"');
    // The plugin's own notes about its rows are stated, never rewritten.
    for (const note of data.notes) expect(markup).toContain(note);
    expect(markup).not.toContain("data-tool-view__context-actions");
  });
});

describe("Preview context rail's scope and range", () => {
  const data = { ...recordedRows(parquetDocument, PARQUET_PAGES.rowGroupPreview, 0, 50), evidenceOrigin: "browserMock" as const };
  const context = (blocks: ActivePreviewContext["blocks"], slot: ActivePreviewContext["slot"]): ActivePreviewContext => ({
    kind: "filePreview", sessionId: "s", tabId: "t", pageId: "column-chunk:0:0", pageTitle: "vendor_id",
    subjectName: "vendor_id", blocks, slot,
  });
  const linkSlot = {
    pageId: "column-chunk:0:0",
    title: "Preview rows",
    operation: PARQUET_PAGES.rowGroupPreview,
    rows: { requestId: "r", offset: 0, limit: 50, loading: false, data: { ...data, scope: [
      { label: "Row Group #0", icon: "rowGroup" }, { label: "vendor_id", icon: "columnChunk" }, { label: "Page #1", icon: "page" },
    ] }, error: null },
  };

  test("names a link read's rows by their scope trail, cut in its middle", () => {
    // ADR-0175: a link to another subject (a Page's rows from its Column
    // Chunk's listing) is named by what the window says it read, not by the
    // link's label.
    const markup = englishMarkup(<PreviewContextRail context={context([], linkSlot)} slot={linkSlot} pager={null} />);
    expect(markup).toContain('title="Row Group #0 / vendor_id / Page #1"');
    expect(markup).toContain('<span class="path-text__tail"> / Page #1</span>');
    expect(markup).not.toContain(">Preview rows<");
    // No Pager states the range, so the rail does.
    expect(markup).toContain(">Window<");
  });

  test("names a read of the page's own rows by that block, and leaves the range to the Pager", () => {
    const block = { type: "rows" as const, title: "Logical rows of this Row Group", operation: PARQUET_PAGES.rowGroupPreview };
    const ownSlot = { ...linkSlot, title: "Preview data" };
    const markup = englishMarkup(
      <PreviewContextRail context={context([{ index: 3, block }], ownSlot)} slot={ownSlot}
        pager={<PreviewPager slot={ownSlot} onPageChange={() => {}} />} />,
    );
    expect(markup).toContain('<dd title="Logical rows of this Row Group">Logical rows of this Row Group</dd>');
    expect(markup).not.toContain(">Window<");
  });
});

describe("File data Tool presentation", () => {
  const initial = {
    metadataVisible: true,
    metadataColumnsVisible: true,
    metadataWidth: 318,
  } as const;

  test("keeps Preview and Physical metadata visible at one shared default width", () => {
    const markup = englishMarkup(
      <FileDataToolPresentationProvider memory={createPresentationMemory()}>
        <FileDataToolFrame view="preview" kind="Data preview" title="Overview" rail={<aside>Preview metadata</aside>}>
          <section>Preview rows</section>
        </FileDataToolFrame>
        <FileDataToolFrame view="physicalEntries" kind="Physical entries" title="Page #1" rail={<aside>Physical metadata</aside>}>
          <section>Physical entries</section>
        </FileDataToolFrame>
      </FileDataToolPresentationProvider>,
    );

    // One name per toggle; its state is aria-pressed, its action the tooltip.
    expect(markup.match(/aria-label="Metadata" aria-pressed="true" title="Hide metadata"/g)).toHaveLength(2);
    expect(markup).toContain('aria-pressed="true" aria-label="Metadata columns" title="Hide metadata columns"');
    expect(markup).not.toContain('aria-label="Hide metadata"');
    expect(markup).not.toContain('aria-label="Show metadata"');
    expect(markup.match(/data-rail-visible="true"/g)).toHaveLength(2);
    expect(markup.match(/data-rail-width="280"/g)).toHaveLength(2);
    expect(markup).toContain('id="file-data-tool-metadata-columns-preview"');
    expect(markup).toContain('id="file-data-tool-metadata-toggle-preview"');
    expect(markup).not.toContain(
      'id="file-data-tool-metadata-columns-physicalEntries"',
    );
    expect(markup).toContain(
      'id="file-data-tool-metadata-toggle-physicalEntries"',
    );
    expect(markup).toContain("Preview metadata");
    expect(markup).toContain("Physical metadata");
  });

  test("names its subject in the Document's identity grammar at the top of the rail", () => {
    const markup = englishMarkup(
      <FileDataToolPresentationProvider memory={createPresentationMemory()}>
        <FileDataToolFrame view="preview" kind="Data preview" title="Page #1"
          dismiss={<button type="button" aria-label="Close preview">x</button>}
          rail={<aside>Scope and bounds</aside>}>
          <section>Retained rows</section>
        </FileDataToolFrame>
      </FileDataToolPresentationProvider>,
    );
    const header = markup.match(/<header class="tool-page__header">[\s\S]*?<\/header>/)?.[0] ?? "";
    // Emblem in the Tool's tone, the kind as an eyebrow, the subject as a heading.
    expect(header).toContain('class="tool-page__subject is-data"');
    expect(header).toContain('class="tool-page__emblem" aria-hidden="true"');
    expect(header).toContain('<span class="eyebrow">Data preview</span>');
    expect(header).toContain('<h2 title="Page #1">Page #1</h2>');
    // The rail's scope trail states the source, so the header does not.
    expect(header).not.toContain("tool-page__source");
    expect(header).toContain('aria-label="Close preview"');
    // The metadata choices are the shared segmented strip, a group named
    // apart from the toggles it holds.
    expect(header).toContain('class="segmented-control" role="group" aria-label="Metadata display"');
    expect(header).toContain('aria-label="Metadata columns"');
    expect(header).not.toContain("Scope and bounds");
    expect(markup.indexOf("data-tool-frame__rail")).toBeLessThan(markup.indexOf("tool-page__header"));
    expect(markup.indexOf("tool-page__header")).toBeLessThan(markup.indexOf("data-tool-frame__rail-body"));
    expect(markup.indexOf("data-tool-frame__rail-body")).toBeLessThan(markup.indexOf("data-tool-frame__content"));
    expect(markup).toContain("Scope and bounds");
    expect(markup).toContain("Retained rows");
  });

  test("keeps the subject and the same toggle in the compact strip while metadata is hidden", () => {
    const markup = englishMarkup(
      <FileDataToolPresentationProvider memory={createPresentationMemory()}
        initial={{ ...initial, metadataVisible: false }}>
        <FileDataToolFrame view="preview" kind="Data preview" title="Page #1" rail={<aside>Scope and bounds</aside>}>
          <section>Retained rows</section>
        </FileDataToolFrame>
      </FileDataToolPresentationProvider>,
    );
    const strip = markup.match(/<div class="data-tool-frame__controls">[\s\S]*?<\/header><\/div>/)?.[0] ?? "";

    expect(markup).toContain('data-rail-visible="false"');
    expect(markup).toContain("has-rail-header is-rail-hidden");
    expect(strip).toContain('<h2 title="Page #1">Page #1</h2>');
    // The toggle keeps its id and name across the move, so focus follows it.
    expect(strip).toContain('id="file-data-tool-metadata-toggle-preview"');
    expect(strip).toContain('aria-label="Metadata" aria-pressed="false" title="Show metadata"');
    expect(strip).toContain('aria-label="Metadata columns"');
    expect(markup).not.toContain("Scope and bounds");
    expect(markup).not.toContain('role="separator"');
    expect(markup).toContain("Retained rows");
  });

  /** Both Tools under one provider, as the Workbench draws them. */
  function bothTools(memory: ReturnType<typeof createPresentationMemory>) {
    return englishMarkup(
      <FileDataToolPresentationProvider memory={memory} initial={initial}>
        <FileDataToolFrame view="preview" kind="Data preview" title="Overview" rail={<aside>Preview metadata</aside>}>
          <section>Preview rows</section>
        </FileDataToolFrame>
        <FileDataToolFrame view="physicalEntries" kind="Physical entries" title="Page #1" rail={<aside>Physical metadata</aside>}>
          <section>Physical entries</section>
        </FileDataToolFrame>
      </FileDataToolPresentationProvider>,
    );
  }

  test("remembers visibility and the requested width apart, so a hidden rail returns at its width", () => {
    const memory = createPresentationMemory();
    memory.remember("data-tool.metadata", "off");
    memory.remember("data-tool.metadata-width", "356");
    const hidden = bothTools(memory);
    expect(hidden.match(/data-rail-visible="false"/g)).toHaveLength(2);
    expect(hidden.match(/aria-label="Metadata" aria-pressed="false"/g)).toHaveLength(2);

    memory.remember("data-tool.metadata", "on");
    const restored = bothTools(memory);
    expect(restored.match(/data-rail-visible="true"/g)).toHaveLength(2);
    expect(restored.match(/data-rail-width="356"/g)).toHaveLength(2);
  });

  test("remembers table metadata-column visibility independently of the rail", () => {
    const memory = createPresentationMemory({ "data-tool.metadata-columns": "off" });
    const markup = bothTools(memory);
    expect(markup).toContain('aria-pressed="false" aria-label="Metadata columns" title="Show metadata columns"');
    expect(markup.match(/data-rail-visible="true"/g)).toHaveLength(2);
    expect(markup.match(/data-rail-width="318"/g)).toHaveLength(2);
  });

  test("reads a remembered choice it does not know as its default", () => {
    const memory = createPresentationMemory({
      "data-tool.metadata": "sometimes",
      "data-tool.metadata-width": "wide",
    });
    const markup = bothTools(memory);
    expect(markup.match(/data-rail-visible="true"/g)).toHaveLength(2);
    expect(markup.match(/data-rail-width="318"/g)).toHaveLength(2);
  });

  test("hands focus back to the moved toggle after a visibility transition", () => {
    const focused: string[] = [];
    const scheduled: Array<() => void> = [];
    scheduleFileDataToolFocus(
      "file-data-tool-metadata-toggle-preview",
      (callback) => scheduled.push(callback),
      (id) => ({ focus: () => focused.push(id) }),
    );

    expect(focused).toEqual([]);
    expect(scheduled).toHaveLength(1);
    scheduled[0]();
    expect(focused).toEqual(["file-data-tool-metadata-toggle-preview"]);
  });
});

describe("Tool page", () => {
  test("states the kind once, and the source only where it is given", () => {
    const empty = englishMarkup(
      <ToolPage icon="results" kind="Run Result" title="Run Result"><p>Nothing yet</p></ToolPage>,
    );
    expect(empty).not.toContain('class="eyebrow"');
    expect(empty).toContain('<h2 title="Run Result">Run Result</h2>');
    expect(empty).not.toContain("tool-page__source");

    const run = englishMarkup(
      <ToolPage icon="results" kind="Run Result" title="mock-run-seeded" source="events.parquet">
        <p>Rows</p>
      </ToolPage>,
    );
    expect(run).toContain('<span class="eyebrow">Run Result</span>');
    expect(run).toContain('<h2 title="mock-run-seeded">mock-run-seeded</h2>');
    expect(run).toContain('<span class="tool-page__source" title="events.parquet">events.parquet</span>');
    // A page without a rail keeps its full-width header above its content.
    expect(run.indexOf("tool-page__header")).toBeLessThan(run.indexOf("tool-page__content"));
  });
});

describe("Tool page stylesheet", () => {
  const rule = (selector: string) => {
    const escaped = selector.replace(/[.*+?^${}()|[\]\\:>]/g, "\\$&");
    return stylesheet.match(new RegExp(`(?:^|\\n)\\s*${escaped} \\{([^}]*)\\}`))?.[1] ?? "";
  };

  test("physical accounts scroll inside the work area, so every row stays reachable", () => {
    const blocks = rule(".data-tool-view__blocks");
    expect(blocks).toContain("height: 100%");
    expect(blocks).toContain("min-height: 0");
    expect(blocks).toContain("overflow: auto");
  });

  test("a rail fact is one line, its reading ending in an ellipsis as the Document's fact values do", () => {
    // ADR-0175: the words are the fact's tooltip (ContextRail).
    for (const part of ["dt", "dd"]) {
      const declarations = rule(`.data-tool-view__context ${part}`);
      expect(declarations).toContain("white-space: nowrap");
      expect(declarations).toContain("text-overflow: ellipsis");
      expect(declarations).not.toContain("overflow-wrap: anywhere");
    }
    expect(rule(".data-tool-view__context dt")).toContain("color: var(--text-muted)");
    // Notes and caveats are prose and wrap; the statement wraps in full.
    expect(rule(".data-tool-view__context dd :is(.document-rows__notes, .evidence-warnings)")).toContain("white-space: normal");
    expect(rule(".data-tool-view__sql-scroll")).toContain("white-space: pre-wrap");
  });

  test("only an Arrow window's toned columns are filled; physical listings keep the Document's", () => {
    expect(stylesheet).toContain(".data-tool-view__grid .virtual-table .virtual-table__cell[data-column-tone] { background:");
    expect(stylesheet).not.toContain(".data-tool-view .virtual-table .virtual-table__cell[data-column-tone]");
  });

  test("a narrow stack is its context plus a work area of at least 260px, and the page scrolls past that", () => {
    const narrow = stylesheet.match(/@container data-tool \(max-width: 460px\) \{([\s\S]*?)\n\}/)?.[1] ?? "";
    expect(narrow).toContain("grid-template-rows: auto minmax(260px, 1fr)");
    // Not stretched to the page, so a short Dock scrolls the page instead of
    // drawing the context over the work area.
    expect(narrow).toContain("align-self: start");
    expect(narrow).toContain("min-height: 100%");
    expect(narrow).toContain("contain: size");
    expect(narrow).not.toContain(".38fr");
  });
});
