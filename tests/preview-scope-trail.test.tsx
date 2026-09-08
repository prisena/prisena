import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { PreviewScopeTrail } from "../src/components/workbench/PreviewScopeTrail";
import { I18nProvider } from "../src/i18n";
import { stylesheet as styles } from "./stylesheet";
import { fixtureReference } from "./paimonFixtureReferences";


describe("PreviewScopeTrail", () => {
  test("uses the registered partition and bucket marks beside the containing Paimon target", () => {
    const partition = renderToStaticMarkup(<I18nProvider><PreviewScopeTrail scope={{ kind: "paimon", scope: {
      kind: "partition", partitionReference: fixtureReference("paimon-partition-test-0"),
    } }} scopeLabel="east" /></I18nProvider>);
    const bucket = renderToStaticMarkup(<I18nProvider><PreviewScopeTrail scope={{ kind: "paimon", scope: {
      kind: "bucket", bucketReference: fixtureReference("paimon-bucket-coordinate-test-0"),
    } }} scopeLabel="east · #3" /></I18nProvider>);
    expect(partition).toContain('workbench-icon--partition');
    expect(bucket).toContain("codicon-package");
    expect(bucket).toContain("east · #3");
  });
  test("names a file scope without changing its structural kind", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <PreviewScopeTrail scope={{ kind: "file" }} fileName="trips & fares.parquet" />
      </I18nProvider>,
    );
    expect(markup).toContain('class="preview-scope-trail__segment is-file"');
    expect(markup).toContain('title="File · trips &amp; fares.parquet"');
    expect(markup).toContain('<span>File · trips &amp; fares.parquet</span>');
  });

  test("preserves each structural level as an ordered scope row", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <PreviewScopeTrail scope={{
          kind: "page",
          rowGroup: 7,
          column: 3,
          page: 2,
        }} />
      </I18nProvider>,
    );

    expect(markup).toContain('<ol class="preview-scope-trail__list">');
    expect(markup.match(/class="preview-scope-trail__part"/g)).toHaveLength(3);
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
      /\.preview-scope-trail \{[^}]*container-name: structural-scope;[^}]*container-type: inline-size;/,
    );
    expect(styles).toMatch(
      /@container structural-scope \(max-width: 220px\) \{[\s\S]*?\.preview-scope-trail__list \{[^}]*display: grid;/,
    );
    expect(styles).toContain(
      '.preview-scope-trail__part[data-scope-depth="1"] { padding-inline-start: 8px; }',
    );
    expect(styles).toContain(
      '.preview-scope-trail__part[data-scope-depth="2"] { padding-inline-start: 16px; }',
    );
  });
});
