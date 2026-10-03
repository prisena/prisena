import { describe, expect, test } from "bun:test";
import { acceptCompletion, CompletionContext, type CompletionResult } from "@codemirror/autocomplete";
import { sql, StandardSQL } from "@codemirror/lang-sql";
import { EditorState, type Transaction } from "@codemirror/state";
import type { EditorView } from "@codemirror/view";
import { renderToStaticMarkup } from "react-dom/server";
import {
  SqlEditor,
  SqlEditorLoadingShell,
  tokenizeSql,
} from "../src/components/sql-editor/SqlEditor";
import { preloadSqlEditor } from "../src/components/sql-editor/LazyCodeMirrorEditor";
import {
  sqlCompletionAcceptanceKeymap,
  sqlEditorConfigurationIdentity,
  sqlSchemaCompletionSource,
} from "../src/components/sql-editor/SessionCodeMirrorEditor";
import {
  sqlDefaultTable,
  sqlDocumentCompletions,
  sqlSchemaNames,
  type SqlCompletionSchema,
} from "../src/components/sql-editor/sqlCompletionModel";
import viteConfig from "../vite.config";

describe("SQL editor", () => {
  test("tokenizes SQL for presentation without changing the submitted draft", () => {
    const source = [
      "-- daily report",
      "SELECT \"trip id\", fare_amount + 2.5e1 AS total",
      "FROM data",
      "WHERE borough = 'O''Hare' AND note = $tag$drop <b>$tag$;",
    ].join("\n");
    const tokens = tokenizeSql(source);

    expect(tokens.map((token) => token.value).join("")).toBe(source);
    expect(tokens).toContainEqual({ kind: "comment", value: "-- daily report" });
    expect(tokens).toContainEqual({ kind: "keyword", value: "SELECT" });
    expect(tokens).toContainEqual({ kind: "identifier", value: '"trip id"' });
    expect(tokens).toContainEqual({ kind: "identifier", value: "fare_amount" });
    expect(tokens).toContainEqual({ kind: "number", value: "2.5e1" });
    expect(tokens).toContainEqual({ kind: "string", value: "'O''Hare'" });
    expect(tokens).toContainEqual({ kind: "string", value: "$tag$drop <b>$tag$" });
  });

  test("keeps CodeMirror geometry without flashing the legacy editor while the chunk loads", () => {
    const markup = renderToStaticMarkup(
      <SqlEditorLoadingShell
        ariaLabel="SQL query"
        value={"SELECT '<script>'\nFROM data\n-- bounded"}
      />,
    );

    expect(markup).toContain('class="sql-editor sql-editor--codemirror sql-editor--loading"');
    expect(markup).toContain('aria-label="SQL query"');
    expect(markup).toContain('aria-busy="true"');
    expect(markup).not.toContain("<textarea");
    expect(markup).not.toContain("sql-editor__highlight");
    expect(markup.match(/<span>[123]<\/span>/g)).toHaveLength(3);
  });

  test("renders the final editor synchronously after Workbench preloading", async () => {
    await preloadSqlEditor();
    const markup = renderToStaticMarkup(
      <SqlEditor
        documentId="session-a"
        ariaLabel="SQL query"
        value="SELECT * FROM data"
        completion={{ fields: ["vendor_id"], tables: [] }}
        onChange={() => {}}
      />,
    );

    expect(markup).toContain('data-sql-document="session-a"');
    expect(markup).not.toContain("sql-editor--loading");
  });

  test("offers bounded identifiers from the current SQL document", () => {
    expect(sqlDocumentCompletions(
      'SELECT "vendor_id" AS vendor, fare_amount FROM data WHERE ven',
      ["vendor_id", "fare_amount", "pickup_location.borough"],
    )).toEqual([
      { label: "data", type: "variable" },
      { label: "ven", type: "variable" },
      { label: "vendor", type: "variable" },
    ]);
  });

  test("keeps ordinary Tab and Shift-Tab inside the SQL editor", () => {
    expect(sqlCompletionAcceptanceKeymap).toHaveLength(2);
    expect(sqlCompletionAcceptanceKeymap[0]?.run).toBe(acceptCompletion);
    expect(sqlCompletionAcceptanceKeymap[1]?.key).toBe("Tab");

    let state = EditorState.create({ doc: "SELECT * FROM data" });
    const view = {
      get state() {
        return state;
      },
      // `dispatch` also accepts specs and arrays; this stub only ever receives
      // the single Transaction a completion binding commits.
      dispatch(transaction: Transaction) {
        state = transaction.state;
      },
    } as unknown as EditorView;

    const tabHandled = sqlCompletionAcceptanceKeymap.some((binding) => (
      binding.run?.(view) ?? false
    ));
    expect(tabHandled).toBe(true);
    expect(state.doc.toString()).toBe("  SELECT * FROM data");

    const shiftTabHandled = sqlCompletionAcceptanceKeymap.some((binding) => (
      binding.shift?.(view) ?? false
    ));
    expect(shiftTabHandled).toBe(true);
    expect(state.doc.toString()).toBe("SELECT * FROM data");
  });

  test("treats an equivalent completion projection as one configuration", () => {
    const first = sqlEditorConfigurationIdentity("SQL query", { fields: ["vendor_id"], tables: [] });
    const reprojected = sqlEditorConfigurationIdentity("SQL query", { fields: ["vendor_id"], tables: [] });

    expect(reprojected).toBe(first);
    expect(sqlEditorConfigurationIdentity("SQL query", { fields: ["trip_id"], tables: [] }))
      .not.toBe(first);
    expect(sqlEditorConfigurationIdentity("SQL query", {
      fields: ["vendor_id"],
      tables: [{ name: "row_groups", columns: ["num_rows"] }],
    })).not.toBe(first);
  });

  const metadata: SqlCompletionSchema = {
    fields: ["vendor_id", "pickup.borough"],
    tables: [
      { name: "row_groups", columns: ["row_group", "num_rows"] },
      { name: "pages", columns: ["page", "page_type"] },
    ],
  };

  test("completes unqualified columns from the one Session table the draft reads", () => {
    const tables = ["row_groups", "pages"];
    expect(sqlDefaultTable("SELECT num FROM row_groups", tables)).toBe("row_groups");
    expect(sqlDefaultTable('select * from "pages" where', tables)).toBe("pages");
    expect(sqlDefaultTable("SELECT * FROM data JOIN row_groups ON true", tables)).toBe("data");
    expect(sqlDefaultTable("SELECT 1 -- FROM row_groups", tables)).toBe("data");
    expect(sqlDefaultTable("SELECT 'FROM pages'", tables)).toBe("data");
    expect(sqlDefaultTable("SELECT * FROM elsewhere", tables)).toBe("data");

    const source = sqlSchemaCompletionSource(metadata);
    const labels = (draft: string, at: number) => {
      const state = EditorState.create({ doc: draft, extensions: [sql({ dialect: StandardSQL })] });
      const result = source(new CompletionContext(state, at, true)) as CompletionResult | null;
      return result?.options.map((option) => option.label) ?? [];
    };
    const fromRowGroups = labels("SELECT num FROM row_groups", "SELECT num".length);
    expect(fromRowGroups).toContain("num_rows");
    expect(fromRowGroups).toContain("pages");
    expect(fromRowGroups).not.toContain("vendor_id");
    const fromData = labels("SELECT ven FROM data", "SELECT ven".length);
    expect(fromData).toContain("vendor_id");
    expect(fromData).not.toContain("num_rows");
    expect(labels("SELECT pages. FROM pages", "SELECT pages.".length)).toEqual(["page", "page_type"]);
  });

  test("leaves every schema name, tables included, to the schema completions", () => {
    expect(sqlSchemaNames(metadata)).toEqual([
      "data", "vendor_id", "pickup.borough",
      "row_groups", "row_group", "num_rows", "pages", "page", "page_type",
    ]);
    expect(sqlDocumentCompletions(
      "SELECT num_rows AS per_group, page FROM row_groups JOIN pages ON true WHERE alias",
      sqlSchemaNames(metadata),
    )).toEqual([
      { label: "alias", type: "variable" },
      { label: "per_group", type: "variable" },
    ]);
  });

  test("keeps CodeMirror extension owners singleton across linked worktree resolution", () => {
    expect(viteConfig.resolve?.dedupe).toEqual([
      "@codemirror/language",
      "@codemirror/state",
      "@codemirror/view",
    ]);
  });
});
