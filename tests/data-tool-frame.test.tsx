import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { I18nProvider } from "../src/i18n";
import { PreviewContextRail, PreviewPager } from "../src/components/workbench/PreviewToolView";
import type { ActivePreviewContext } from "../src/components/workbench/activeTabTools";
import * as dataToolFrameModule from "../src/components/workbench/DataToolFrame";
import {
  FileDataToolFrame,
  FileDataToolMetadataToggle,
  FileDataToolPresentationProvider,
  scheduleFileDataToolFocus,
  transitionFileDataToolPresentation,
} from "../src/components/workbench/FileDataToolPresentation";
import { PARQUET_PAGES, parquetDocument, recordedRows } from "./documentFixtures";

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

    expect(markup).toContain(
      'class="data-tool-view__frame data-tool-frame"',
    );
    expect(markup).toContain('data-rail-width="280"');
    expect(markup).toContain('--data-tool-rail-width:280px');
    expect(markup).toContain('class="data-tool-frame__rail"');
    expect(markup).toContain('class="data-tool-frame__content"');
    expect(markup).toContain('class="data-tool-frame__separator"');
    expect(markup).toContain('role="separator"');
    expect(markup).toContain('aria-label="Resize preview context"');
    expect(markup).toContain('aria-orientation="vertical"');
    expect(markup).toContain('aria-valuemin="220"');
    expect(markup).toContain('aria-valuemax="420"');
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

    expect(markup).toContain(
      'class="data-tool-view__frame data-tool-frame is-rail-hidden"',
    );
    expect(markup).toContain('data-rail-width="318"');
    expect(markup).toContain('data-rail-visible="false"');
    expect(markup).not.toContain("Preview-owned context");
    expect(markup).not.toContain('role="separator"');
    expect(markup).toContain("Preview-owned rows");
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
      sourceName: "events.parquet",
      sourceRevision: "rev-preview",
      pageId: "overview",
      pageTitle: "Overview",
      blocks: [],
      slot,
    };
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <PreviewContextRail
          context={context}
          slot={slot}
          pager={<PreviewPager slot={slot} onPageChange={() => {}} />}
          onDismiss={() => {}}
        />
      </I18nProvider>,
    );
    const header = markup.match(/<header>[\s\S]*?<\/header>/)?.[0] ?? "";

    expect(header).toContain('class="data-tool-view__context-dismiss"');
    expect(header).toContain('aria-label="Close preview"');
    expect(header).toContain('class="workbench-icon codicon codicon-close"');
    expect(markup).toContain(
      'class="data-tool-view__context-navigation"',
    );
    expect(markup).toContain("Browser mock");
    expect(markup).toContain('aria-label="Next window of Data preview"');
    // The plugin's own notes about its rows are stated, never rewritten.
    for (const note of data.notes) expect(markup).toContain(note);
    expect(markup).not.toContain("data-tool-view__context-actions");
    expect(markup).not.toContain("data-inline-preview__close");
  });
});

describe("File data Tool presentation", () => {
  test("keeps Preview and Physical metadata visible at one shared default width", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <FileDataToolPresentationProvider>
          <FileDataToolMetadataToggle view="preview" />
          <FileDataToolFrame view="preview" rail={<aside>Preview metadata</aside>}>
            <section>Preview rows</section>
          </FileDataToolFrame>
          <FileDataToolFrame view="physicalEntries" rail={<aside>Physical metadata</aside>}>
            <section>Physical entries</section>
          </FileDataToolFrame>
        </FileDataToolPresentationProvider>
      </I18nProvider>,
    );

    expect(markup).toContain('aria-label="Hide metadata"');
    expect(markup).toContain('aria-label="Metadata columns"');
    expect(markup).toContain('aria-pressed="true"');
    expect(markup.match(/data-rail-visible="true"/g)).toHaveLength(2);
    expect(markup.match(/data-rail-width="280"/g)).toHaveLength(2);
    expect(markup.match(/class="file-data-tool-metadata-toggle is-rail"/g))
      .toHaveLength(2);
    expect(markup).toContain('id="file-data-tool-metadata-columns-preview"');
    expect(markup).toContain('id="file-data-tool-metadata-hide-preview"');
    expect(markup).toContain(
      'id="file-data-tool-metadata-columns-physicalEntries"',
    );
    expect(markup).toContain(
      'id="file-data-tool-metadata-hide-physicalEntries"',
    );
    expect(markup).toContain("Metadata");
    expect(markup).toContain("Preview metadata");
    expect(markup).toContain("Physical metadata");
    expect(markup).not.toContain("is-restore");
  });

  test("shares visibility while preserving the requested width across hide and restore", () => {
    const initial = {
      metadataVisible: true,
      metadataColumnsVisible: true,
      metadataWidth: 318,
    } as const;
    const hidden = transitionFileDataToolPresentation(initial, {
      type: "metadata.visibility.set",
      visible: false,
    });
    const resizedWhileHidden = transitionFileDataToolPresentation(hidden, {
      type: "metadata.width.set",
      width: 356,
    });
    const restored = transitionFileDataToolPresentation(resizedWhileHidden, {
      type: "metadata.visibility.set",
      visible: true,
    });

    expect(hidden).toEqual({
      metadataVisible: false,
      metadataColumnsVisible: true,
      metadataWidth: 318,
    });
    expect(restored).toEqual({
      metadataVisible: true,
      metadataColumnsVisible: true,
      metadataWidth: 356,
    });
  });

  test("shares table metadata-column visibility independently of the rail", () => {
    const state = {
      metadataVisible: true,
      metadataColumnsVisible: true,
      metadataWidth: 318,
    } as const;
    const hidden = transitionFileDataToolPresentation(state, {
      type: "metadata-columns.visibility.set",
      visible: false,
    });

    expect(hidden).toEqual({
      metadataVisible: true,
      metadataColumnsVisible: false,
      metadataWidth: 318,
    });
  });

  test("hands focus to the replacement control after a visibility transition", () => {
    const focused: string[] = [];
    const scheduled: Array<() => void> = [];
    scheduleFileDataToolFocus(
      "file-data-tool-metadata-restore-preview",
      (callback) => scheduled.push(callback),
      (id) => ({ focus: () => focused.push(id) }),
    );

    expect(focused).toEqual([]);
    expect(scheduled).toHaveLength(1);
    scheduled[0]();
    expect(focused).toEqual(["file-data-tool-metadata-restore-preview"]);
  });
});
