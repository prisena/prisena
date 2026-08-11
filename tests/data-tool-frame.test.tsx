import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { I18nProvider } from "../src/i18n";
import { makeMockParquetPreview } from "../src/mockData";
import { ActivePreviewContextRail } from "../src/components/workbench/ActiveDataContextRail";
import type { ActivePreviewContext } from "../src/components/workbench/activeTabTools";
import * as dataToolFrameModule from "../src/components/workbench/DataToolFrame";

const { DataToolFrame } = dataToolFrameModule;

describe("DataToolFrame", () => {
  test("keeps its resize policy behind the component interface", () => {
    expect(Object.keys(dataToolFrameModule)).toEqual(["DataToolFrame"]);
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
});

describe("ActivePreviewContextRail", () => {
  test("owns a fixed header dismiss action and a separate Preview navigation row", () => {
    const data = makeMockParquetPreview({ kind: "file" }, 0, 50);
    const context: ActivePreviewContext = {
      kind: "filePreview",
      sessionId: "session-preview",
      tabId: "tab-preview",
      sourceName: "events.parquet",
      sourceRevision: "rev-preview",
      preview: {
        requestId: "preview-1",
        scope: { kind: "file" },
        scopeKey: "file",
        offset: 0,
        limit: 50,
        data,
        loading: false,
        error: null,
      },
      showRowGroupColumn: false,
    };
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <ActivePreviewContextRail
          context={context}
          onPageChange={() => {}}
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
    expect(markup).toContain('aria-label="Next preview page"');
    expect(markup).not.toContain("data-tool-view__context-actions");
    expect(markup).not.toContain("parquet-inline-preview__close");
  });
});
