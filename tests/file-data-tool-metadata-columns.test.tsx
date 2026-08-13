import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { ParquetPageDecodedEntriesView } from "../src/components/parquet/ParquetDetailInspector";
import { ParquetInlinePreview } from "../src/components/parquet/ParquetPageViews";
import { I18nProvider } from "../src/i18n";
import {
  makeMockColumnChunks,
  makeMockParquetPageDetail,
  makeMockParquetPreview,
} from "../src/mockData";
import type { InspectorActions } from "../src/types";

const actions = {} as InspectorActions;

describe("File data Tool metadata columns", () => {
  test("Preview can hide structural ownership columns without hiding data columns", () => {
    const data = makeMockParquetPreview(
      { kind: "columnChunk", rowGroup: 6, column: 0 },
      0,
      2,
    );
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <ParquetInlinePreview
          state={{
            requestId: "preview-columns",
            scope: { kind: "columnChunk", rowGroup: 6, column: 0 },
            scopeKey: "columnChunk:6:0",
            offset: 0,
            limit: 2,
            data,
            loading: false,
            error: null,
          }}
          actions={actions}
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
