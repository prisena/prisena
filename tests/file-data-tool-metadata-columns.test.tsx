import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { ParquetPageDecodedEntriesView } from "../src/components/parquet/ParquetDetailInspector";
import { DataInlinePreview, openPreviewRowGroup } from "../src/components/parquet/ParquetPageViews";
import { ActivePreviewContextRail } from "../src/components/workbench/ActiveDataContextRail";
import type { ActivePreviewContext } from "../src/components/workbench/activeTabTools";
import { I18nProvider } from "../src/i18n";
import {
  makeMockColumnChunks,
  makeMockParquetPageDetail,
  makeMockParquetPreview,
} from "../src/mockData";
import type { InspectionPreviewState, InspectorActions } from "../src/types";

const actions = {} as InspectorActions;

describe("File data Tool metadata columns", () => {
  test("physical file rows explain the containing table format without offering unsupported navigation", () => {
    const data = makeMockParquetPreview({ kind: "file" }, 0, 1);
    if (data.kind !== "rows") throw new Error("fixture must contain rows");
    const state: InspectionPreviewState = {
      requestId: "physical-file-rows",
      navigationOffsets: [0],
      scope: { kind: "file" },
      scopeKey: "file",
      offset: 0,
      limit: 1,
      data: { ...data, semantics: "physicalFileRows" },
      loading: false,
      error: null,
    };
    for (const targetKind of ["paimonTable", "icebergTable", "deltaTable", "hudiTable"] as const) {
      const markup = renderToStaticMarkup(
        <I18nProvider locale="en">
          <DataInlinePreview state={state} actions={actions} targetKind={targetKind} />
        </I18nProvider>,
      );
      expect(markup).toContain("Physical File Rows");
      if (targetKind === "paimonTable") {
        expect(markup).toContain("Paimon system columns");
        expect(markup).toContain("Use table-level Preview for logical rows");
      } else {
        expect(markup).toContain("Rows read directly from this data file");
        expect(markup).not.toContain("Paimon system columns");
        expect(markup).not.toContain("table-level Preview");
        expect(markup).not.toContain("Query for a full scan");
      }
    }
  });

  test("file Preview exposes exact row ownership in its table and distinct rail links", () => {
    const data = makeMockParquetPreview({ kind: "file" }, 0, 3);
    if (data.kind !== "rows" || data.positions.kind !== "parquet") throw new Error("fixture must contain Parquet rows");
    data.positions.rowGroupOrdinals = [6, 7, 7];
    const context: ActivePreviewContext = {
      kind: "filePreview", sessionId: "session", tabId: "file", sourceName: "test.parquet", sourceRevision: "rev",
      fileName: "test.parquet",
      showRowGroupColumn: true,
      preview: { requestId: "preview", navigationOffsets: [0], scope: { kind: "file" }, scopeKey: "file", offset: 0, limit: 3, data, loading: false, error: null },
    };
    const markup = renderToStaticMarkup(<I18nProvider locale="en"><>
      <ActivePreviewContextRail context={context} onPageChange={() => {}} onDismiss={() => {}} onOpenRowGroup={() => {}} />
      <DataInlinePreview state={context.preview} actions={actions} targetKind="parquetFile" showRowGroupColumn />
    </></I18nProvider>);
    expect(markup).toContain("Row Groups in this window");
    expect(markup.match(/aria-label="Open Row Group #6 metadata"/g)).toHaveLength(2);
    expect(markup.match(/aria-label="Open Row Group #7 metadata"/g)).toHaveLength(3);
    expect(markup).toContain('aria-label="Sort current window by Row Group"');
    expect(markup.match(/data-column-tone="row-group"/g)).toHaveLength(4);
    // Scope is part of Metadata; the filename is stated once by its header,
    // while the scope trail and Row Group links retain structural identity.
    expect(markup).toContain('<span>test.parquet</span>');
    expect(markup).toContain('class="preview-scope-trail"');
    expect(markup).not.toContain("File · test.parquet");
    expect(markup).toContain("<span>Row Group #6</span>");
    expect(markup).toContain("<span>Row Group #7</span>");
    const invoked: string[] = [];
    openPreviewRowGroup(7, {
      dismissPreview: () => invoked.push("dismiss"),
      selectRowGroup: async (rowGroup: number) => { invoked.push(`row-group:${rowGroup}`); },
    } as unknown as InspectorActions);
    expect(invoked).toEqual(["dismiss", "row-group:7"]);
  });
  test("Preview can hide structural ownership columns without hiding data columns", () => {
    const data = makeMockParquetPreview(
      { kind: "columnChunk", rowGroup: 6, column: 0 },
      0,
      2,
    );
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <DataInlinePreview
          state={{
            requestId: "preview-columns",
            navigationOffsets: [0],
            scope: { kind: "columnChunk", rowGroup: 6, column: 0 },
            scopeKey: "columnChunk:6:0",
            offset: 0,
            limit: 2,
            data,
            loading: false,
            error: null,
          }}
          actions={actions}
          targetKind="parquetFile"
          showMetadataColumns={false}
        />
      </I18nProvider>,
    );

    expect(markup).toContain("vendor_id");
    expect(markup).not.toContain("Physical Page");
    expect(markup).not.toContain("Column Chunk row offset");
    expect(markup).not.toContain("Page row offset");
  });

  test("Physical entries can hide provenance columns without hiding decoded values", () => {
    const detail = makeMockParquetPageDetail(6, 0, 1);
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <ParquetPageDecodedEntriesView
          detail={detail}
          showMetadataColumns={false}
        />
      </I18nProvider>,
    );

    expect(markup).toContain("Decoded physical value");
    expect(markup).not.toContain("Entry position");
    expect(markup).not.toContain("Repetition level");
    expect(markup).not.toContain("Definition level");
    expect(markup).not.toContain("Physical value ordinal");
  });
});
