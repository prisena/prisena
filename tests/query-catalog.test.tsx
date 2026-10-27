import { describe, expect, test } from "bun:test";
import { CompletionContext, type CompletionResult } from "@codemirror/autocomplete";
import { sql, StandardSQL } from "@codemirror/lang-sql";
import { EditorState } from "@codemirror/state";
import { renderToStaticMarkup } from "react-dom/server";
import { I18nProvider } from "../src/i18n";
import type { DocumentQueryCatalogV1 } from "../src/generated/wire/types";
import { defaultQueryForOverview } from "../src/queryDraft";
import { quoteQueryIdentifier, quoteQueryRelation, documentQueryTableLabels } from "../src/queryCatalog";
import { decodeOpenDocument } from "../src/formats/frontend/documentModel";
import { QueryEditor } from "../src/components/query/QueryViews";
import { sqlBindingLabels, sqlSchemaNames, type SqlCompletionSchema } from "../src/components/sql-editor/sqlCompletionModel";
import { sqlEditorConfigurationIdentity, sqlSchemaCompletionSource } from "../src/components/sql-editor/SessionCodeMirrorEditor";
import { mockOverview, parquetDocument } from "./documentFixtures";
import { buttonNamed, mountReactDom } from "./reactDomFixture";
import { sessionQuery } from "./sessionFixtures";

const catalog: DocumentQueryCatalogV1 = {
  tables: [{
    relation: { schema: '模式.a"', table: 'data."' },
    columns: [{ segments: ["a.b"] }, { segments: ["a"] }, { segments: ["a", 'member"x'] }],
  }, { relation: { schema: "other", table: 'data."' }, columns: [{ segments: ["other_column"] }] }],
};
const completion = (value: DocumentQueryCatalogV1): SqlCompletionSchema => ({ fields: [], tables: [], catalog: value });

function decoded(value: unknown, legacy: Record<string, unknown> = {}) {
  const open = parquetDocument.open as { overview: Record<string, unknown> };
  return decodeOpenDocument({ ...open, overview: {
    ...open.overview, queryColumns: [], queryTables: [], queryCatalog: value, ...legacy,
  } }, { targetKind: "parquetFile" });
}

function completed(draft: string, hints = catalog): CompletionResult | null {
  const state = EditorState.create({ doc: draft, extensions: [sql({ dialect: StandardSQL })] });
  return sqlSchemaCompletionSource(completion(hints))(new CompletionContext(state, draft.length, true)) as CompletionResult | null;
}

describe("database Query catalog", () => {
  test("preserves raw dotted paths, Unicode, quoted components and an explicit default", () => {
    expect(decoded(catalog).queryCatalog).toEqual(catalog);
    const relation = catalog.tables[0]!.relation;
    expect(quoteQueryRelation(relation)).toBe('"模式.a"""."data."""');
    expect(defaultQueryForOverview({ ...mockOverview, queryColumns: [], queryTables: [], queryCatalog: {
      ...catalog, defaultTable: relation,
    } })).toBe(`SELECT * FROM ${quoteQueryRelation(relation)} LIMIT 100`);
    expect(documentQueryTableLabels(decoded(catalog))).toEqual(catalog.tables.map((table) => quoteQueryRelation(table.relation)));
  });

  test("an empty or default-free catalog never fabricates data", () => {
    for (const value of [{ tables: [] }, catalog]) {
      const overview = decoded(value);
      expect(defaultQueryForOverview(overview)).toBe("SELECT 1");
    }
    expect(documentQueryTableLabels(decoded({ tables: [] }))).toEqual([]);
    expect(sqlBindingLabels(completion({ tables: [] }))).toEqual([]);
    expect(sqlSchemaNames(completion({ tables: [] }))).toEqual([]);
    expect(sqlEditorConfigurationIdentity("SQL", completion({ tables: [] })))
      .not.toBe(sqlEditorConfigurationIdentity("SQL", { fields: [], tables: [] }));
    expect(sqlEditorConfigurationIdentity("SQL", completion(catalog))).toBe(sqlEditorConfigurationIdentity("SQL", completion({
      tables: catalog.tables.map((table) => ({ columns: table.columns, relation: { table: table.relation.table, schema: table.relation.schema } })),
    })));
  });

  test("refuses mixed hints, duplicate relations/paths and an unknown default", () => {
    expect(() => decoded(catalog, { queryColumns: ["id"] })).toThrow("mixes database catalog");
    expect(() => decoded({ tables: [catalog.tables[0], catalog.tables[0]] })).toThrow("repeats a Query relation");
    expect(() => decoded({ tables: [{ ...catalog.tables[0], columns: [{ segments: ["a"] }, { segments: ["a"] }] }] }))
      .toThrow("repeats a Query column path");
    expect(() => decoded({ ...catalog, defaultTable: { schema: "missing", table: "data" } }))
      .toThrow("unknown relation");
    expect(() => decoded({ tables: [], defaultTable: catalog.tables[0]!.relation })).toThrow("unknown relation");
  });

  test("enforces UTF-8, table/count/depth and encoded hint bounds independently", () => {
    const table = { relation: { schema: "s", table: "t" }, columns: [] };
    expect(() => decoded({ tables: [{ ...table, relation: { schema: "界".repeat(342), table: "t" } }] }))
      .toThrow("1024 UTF-8 bytes");
    expect(() => decoded({ tables: Array.from({ length: 257 }, (_, index) => ({ ...table, relation: { schema: "s", table: `t${index}` } })) })).toThrow();
    expect(() => decoded({ tables: [{ ...table, columns: [{ segments: Array(17).fill("x") }] }] })).toThrow();
    expect(() => decoded({ tables: [{ ...table, relation: { schema: "s\0", table: "t" } }] })).toThrow();
    const columns = (start: number, count: number) => Array.from({ length: count }, (_, index) => ({ segments: [`c${start + index}`] }));
    expect(() => decoded({ tables: [
      { ...table, columns: columns(0, 2_048) },
      { relation: { schema: "s", table: "u" }, columns: columns(2_048, 2_049) },
    ] })).toThrow("aggregate column hint bound");
    expect(() => decoded({ tables: [{ ...table, columns: Array.from({ length: 1_100 }, (_, index) => ({
      segments: [`${index}${'"'.repeat(500)}`],
    })) }] })).toThrow("encoded hint byte bound");
  });

  test("completes qualified components with exact quote escaping and field paths", () => {
    const schema = catalog.tables[0]!.relation.schema;
    const relation = quoteQueryRelation(catalog.tables[0]!.relation);
    expect(completed("SELECT ")?.options.map((option) => option.label)).toEqual([schema, "other"]);
    const table = completed(`SELECT ${quoteQueryIdentifier(schema)}.`)!;
    expect(table.options).toEqual([{ label: 'data."', type: "variable", apply: quoteQueryIdentifier('data."') }]);
    expect(completed(`SELECT ${relation}.`)?.options.map((option) => option.label)).toEqual(["a.b", "a"]);
    expect(completed(`SELECT ${relation}."a".`)?.options).toEqual([
      { label: 'member"x', type: "variable", apply: '"member""x"' },
    ]);
    expect(completed(`SELECT ${relation}."a.b".`)?.options).toEqual([]);
    expect(completed(`SELECT "other".${quoteQueryIdentifier('data."')}.`)?.options.map((option) => option.label))
      .toEqual(["other_column"]);
  });

  test("does not guess a source table from aliases, CTEs or an implicit data name", () => {
    const relation = quoteQueryRelation(catalog.tables[0]!.relation);
    const draft = `SELECT alias. FROM ${relation} AS alias`;
    const at = "SELECT alias.".length;
    const state = EditorState.create({ doc: draft, extensions: [sql({ dialect: StandardSQL })] });
    expect(sqlSchemaCompletionSource(completion(catalog))(new CompletionContext(state, at, true))).toBeNull();
    expect(completed('WITH other AS (SELECT 1) SELECT "other".')).toBeNull();
    expect(completed("SELECT data.")).toBeNull();
    expect(completed("SELECT ", { tables: [] })?.options).toEqual([]);
  });

  test("data and information_schema are ordinary explicit source components", () => {
    const sourceNames: DocumentQueryCatalogV1 = { tables: [
      { relation: { schema: "data", table: "data" }, columns: [{ segments: ["source_data"] }] },
      { relation: { schema: "information_schema", table: "tables" }, columns: [{ segments: ["source_catalog"] }] },
    ] };
    expect(completed("SELECT data.data.", sourceNames)?.options.map((option) => option.label)).toEqual(["source_data"]);
    expect(completed('SELECT "information_schema"."tables".', sourceNames)?.options.map((option) => option.label))
      .toEqual(["source_catalog"]);
  });

  test("empty-catalog failure guidance states zero tables and no data binding", () => {
    const markup = renderToStaticMarkup(<I18nProvider><QueryEditor
      sessionId="empty-database" sourceName="empty.duckdb" sql="SELECT missing"
      query={sessionQuery({ refusal: { code: "queryPlanningFailed", subject: "sql", detailOmitted: false, message: "failure" } })}
      completion={completion({ tables: [] })} onSqlChange={() => {}} onRun={async () => {}}
    /></I18nProvider>);
    expect(markup).toContain("Tables (0)");
    expect(markup).toContain("No tables in this Query catalog");
    expect(markup).not.toContain("<code>data</code>");
  });

  test("binding help pages the real catalog rather than rendering all names", async () => {
    const wide = { tables: Array.from({ length: 65 }, (_, index) => ({
      relation: { schema: "s", table: `t${index}` }, columns: [],
    })) };
    const dom = await mountReactDom(<I18nProvider><QueryEditor sessionId="wide-database" sourceName="wide.duckdb"
      sql="SELECT 1" query={sessionQuery()} completion={completion(wide)} onSqlChange={() => {}} onRun={async () => {}}
    /></I18nProvider>);
    try {
      await dom.click(buttonNamed(dom.container, "Query table bindings"));
      const dialog = document.querySelector('[role="dialog"][aria-label="Query table bindings"]')!;
      expect(dialog.querySelectorAll(".query-source-binding__tables > code")).toHaveLength(32);
      expect(dialog.textContent).toContain("Tables 1–32 of 65");
      await dom.click(buttonNamed(dialog, "Next tables"));
      expect(dialog.textContent).toContain("Tables 33–64 of 65");
      await dom.click(buttonNamed(dialog, "Next tables"));
      expect(dialog.querySelectorAll(".query-source-binding__tables > code")).toHaveLength(1);
      expect(dialog.textContent).toContain('"s"."t64"');
    } finally { await dom.dispose(); }
  });
});
