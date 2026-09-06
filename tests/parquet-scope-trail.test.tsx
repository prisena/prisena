import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { ParquetScopeTrail } from "../src/components/workbench/ParquetScopeTrail";
import { I18nProvider } from "../src/i18n";
import { stylesheet as styles } from "./stylesheet";


describe("ParquetScopeTrail", () => {
  test("names a file scope without changing its structural kind", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <ParquetScopeTrail scope={{ kind: "file" }} fileName="trips & fares.parquet" />
      </I18nProvider>,
    );
    expect(markup).toContain('class="parquet-scope-trail__segment is-file"');
    expect(markup).toContain('title="File · trips &amp; fares.parquet"');
    expect(markup).toContain('<span>File · trips &amp; fares.parquet</span>');
  });

  test("preserves each structural level as an ordered scope row", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <ParquetScopeTrail scope={{
          kind: "page",
          rowGroup: 7,
          column: 3,
          page: 2,
        }} />
      </I18nProvider>,
    );

    expect(markup).toContain('<ol class="parquet-scope-trail__list">');
    expect(markup.match(/class="parquet-scope-trail__part"/g)).toHaveLength(3);
    expect(markup).toContain('data-scope-depth="0"');
    expect(markup).toContain('data-scope-depth="1"');
    expect(markup).toContain('data-scope-depth="2"');
    expect(markup.indexOf("Row Group #7")).toBeLessThan(
      markup.indexOf("Column Chunk #3"),
    );
    expect(markup.indexOf("Column Chunk #3")).toBeLessThan(
      markup.indexOf("Page #2"),
    );
  });

  test("stacks and indents the shared structural scope when its rail is narrow", () => {
    expect(styles).toMatch(
      /\.parquet-scope-trail \{[^}]*container-name: structural-scope;[^}]*container-type: inline-size;/,
    );
    expect(styles).toMatch(
      /@container structural-scope \(max-width: 220px\) \{[\s\S]*?\.parquet-scope-trail__list \{[^}]*display: grid;/,
    );
    expect(styles).toContain(
      '.parquet-scope-trail__part[data-scope-depth="1"] { padding-inline-start: 8px; }',
    );
    expect(styles).toContain(
      '.parquet-scope-trail__part[data-scope-depth="2"] { padding-inline-start: 16px; }',
    );
  });
});
