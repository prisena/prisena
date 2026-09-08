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
    } }} scopeDisplay={{ partitionLabel: "east" }} /></I18nProvider>);
    const bucket = renderToStaticMarkup(<I18nProvider><PreviewScopeTrail scope={{ kind: "paimon", scope: {
      kind: "bucket", bucketReference: fixtureReference("paimon-bucket-coordinate-test-0"),
    } }} scopeDisplay={{ partitionLabel: "east", bucketId: 3 }} /></I18nProvider>);
    expect(partition).toContain('workbench-icon--partition');
    expect(bucket).toContain("codicon-package");
    expect(partition).toContain("Partition · east");
    expect(bucket).toContain("Partition · east");
    expect(bucket).toContain("Bucket #3");
    expect(bucket.match(/class="preview-scope-trail__part"/g)).toHaveLength(3);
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

  test("keeps coordinate kinds explicit without parsing partition display text", () => {
    const markup = renderToStaticMarkup(<I18nProvider><PreviewScopeTrail
      scope={{ kind: "paimon", scope: {
        kind: "bucket", bucketReference: fixtureReference("paimon-bucket-coordinate-test-0"),
      } }}
      scopeDisplay={{ partitionLabel: "east · #3 / Bucket #99", bucketId: 0 }}
    /></I18nProvider>);
    expect(markup).toContain("Partition · east · #3 / Bucket #99");
    expect(markup).toContain("Bucket #0");
    expect(markup.match(/class="preview-scope-trail__part"/g)).toHaveLength(3);
  });

  test("names the selected Bucket without inventing absent partition ancestry", () => {
    const markup = renderToStaticMarkup(<I18nProvider><PreviewScopeTrail
      scope={{ kind: "paimon", scope: {
        kind: "bucket", bucketReference: fixtureReference("paimon-bucket-coordinate-test-0"),
      } }}
    /></I18nProvider>);
    expect(markup).toContain("Bound Paimon table");
    expect(markup).toContain("Selected Bucket");
    expect(markup).not.toContain("Partition");
    expect(markup).not.toContain("#0");
  });

  test("keeps the addressed file beside its complete physical ancestry", () => {
    const markup = renderToStaticMarkup(<I18nProvider><PreviewScopeTrail
      fileName="data.parquet"
      scope={{ kind: "page", rowGroup: 7, column: 3, page: 2 }}
    /></I18nProvider>);
    expect(markup.match(/class="preview-scope-trail__part"/g)).toHaveLength(4);
    expect(markup.indexOf("File · data.parquet")).toBeLessThan(markup.indexOf("Row Group #7"));
    expect(markup.indexOf("Row Group #7")).toBeLessThan(markup.indexOf("Column Chunk #3"));
    expect(markup.indexOf("Column Chunk #3")).toBeLessThan(markup.indexOf("Page #2"));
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

  test("retains complete long values in tooltips and marks only value-bearing parts for truncation", () => {
    const fileName = `${"very-long-path/".repeat(30)}data.parquet`;
    const fieldPath = "field.".repeat(683).slice(0, 4096);
    const markup = renderToStaticMarkup(<I18nProvider><PreviewScopeTrail
      fileName={fileName}
      scope={{ kind: "schemaField", fieldPath }}
    /></I18nProvider>);
    expect(markup).toContain(`title="File · ${fileName}"`);
    expect(markup).toContain(`title="${fieldPath}"`);
    expect(markup).toContain('data-scope-kind="file"');
    expect(markup).toContain('data-scope-kind="schema"');
    expect(markup).toContain('data-scope-kind="field"');
    const bucket = renderToStaticMarkup(<I18nProvider><PreviewScopeTrail
      scope={{ kind: "paimon", scope: {
        kind: "bucket", bucketReference: fixtureReference("paimon-bucket-coordinate-test-0"),
      } }}
      scopeDisplay={{ partitionLabel: fieldPath, bucketId: 4095 }}
    /></I18nProvider>);
    expect(bucket).toContain(`title="Partition · ${fieldPath}"`);
    expect(bucket).toContain('data-scope-kind="partition"');
    expect(bucket).toContain('data-scope-kind="bucket"');
    expect(bucket).toContain("Bucket #4,095");
    expect(styles).toMatch(/\.preview-tool-scope \.preview-scope-trail__list \{[^}]*flex-wrap: nowrap;/);
    expect(styles).toMatch(/\.preview-tool-scope \.preview-scope-trail__segment > span:last-child \{[^}]*overflow: hidden;[^}]*text-overflow: ellipsis;[^}]*white-space: nowrap;/);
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
