import { describe, expect, test } from "bun:test";
import { acceptCompletion, CompletionContext, completionStatus, startCompletion, type CompletionResult } from "@codemirror/autocomplete";
import { sql, StandardSQL } from "@codemirror/lang-sql";
import { EditorState, type Transaction } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { act } from "react";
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
import { mountReactDom } from "./reactDomFixture";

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

/**
 * The completion list on a word typed out in full (the owner's decision of
 * 2026-10-18 on #658), in the real editor: a finished word keeps no list of
 * its own, but never at the cost of a name it must be written otherwise, or
 * of a quoted name that goes on from it, and Ctrl-Space keeps every option.
 */
describe("the completion list on a finished word", () => {
  // Columns as OHLC- or CSV-derived Parquet names them: keyword names in mixed case.
  const completion: SqlCompletionSchema = {
    fields: ["Open", "Close", "Count", "count_total", "discount", "Fare", "Fare_Amount", "vendor_id"],
    tables: [],
  };
  const until = async (done: () => boolean) => {
    for (let wait = 0; wait < 80 && !done(); wait += 1) await new Promise((resolve) => setTimeout(resolve, 25));
  };

  async function editorWith(draft: string) {
    await preloadSqlEditor();
    const dom = await mountReactDom(
      <SqlEditor documentId="finished-word" ariaLabel="SQL query" value={draft} completion={completion} onChange={() => {}} />,
    );
    const view = EditorView.findFromDOM(dom.container.querySelector<HTMLElement>(".cm-content")!)!;
    view.focus();
    const options = () => [...dom.container.querySelectorAll(".cm-completionLabel")].map((label) => label.textContent);
    /** Puts the caret at `caret` (the end by default) and types there as a reader does. */
    const type = async (text: string, caret = view.state.doc.length) => {
      await act(async () => { view.dispatch({ selection: { anchor: caret } }); });
      for (const character of text) {
        await act(async () => {
          const at = view.state.selection.main.head;
          view.dispatch({ changes: { from: at, insert: character }, selection: { anchor: at + 1 }, userEvent: "input.type" });
        });
      }
      await act(async () => { await until(() => completionStatus(view.state) !== "pending"); });
    };
    /** Asks for completions at the end of the draft, as Ctrl-Space does. */
    const askExplicitly = async () => {
      await act(async () => {
        view.dispatch({ selection: { anchor: view.state.doc.length } });
        startCompletion(view);
        await until(() => completionStatus(view.state) === "active");
      });
    };
    return { dom, view, options, type, askExplicitly };
  }

  test("a keyword-named column typed out in full still offers the quoting its name needs", async () => {
    const editor = await editorWith("SELECT Ope");
    try {
      await editor.type("n");
      // Unquoted, `Open` is read as `open`: the list keeps the column, written `"Open"`.
      expect(completionStatus(editor.view.state)).toBe("active");
      expect(editor.options()).toEqual(["Open"]);
      // CodeMirror takes no acceptance in a just-opened list's first 75 ms.
      await act(async () => {
        await new Promise((resolve) => setTimeout(resolve, 100));
        expect(acceptCompletion(editor.view)).toBe(true);
      });
      expect(editor.view.state.doc.toString()).toBe('SELECT "Open"');
    } finally { await editor.dom.dispose(); }
  });

  test("Ctrl-Space on a finished word keeps every option but the word as typed", async () => {
    const editor = await editorWith("SELECT * FROM data WHERE count");
    try {
      await editor.askExplicitly();
      const options = editor.options();
      expect(options).toContain("Count");
      expect(options).toContain("count_total");
      expect(options).toContain("discount");
      expect(options).not.toContain("COUNT");
    } finally { await editor.dom.dispose(); }
    // Typed, rather than asked for, the same word offers what goes on from it and the column it
    // names otherwise, but not a name that merely holds its letters.
    const typed = await editorWith("SELECT * FROM data WHERE coun");
    try {
      await typed.type("t");
      expect(typed.options()).toEqual(expect.arrayContaining(["Count", "count_total"]));
      expect(typed.options()).not.toContain("discount");
      expect(typed.options()).not.toContain("COUNT");
    } finally { await typed.dom.dispose(); }
  });

  test("a quoted name typed out in full still offers the quoted names that go on from it", async () => {
    // The closing quote is already there, as closeBrackets puts it, after the caret.
    const editor = await editorWith('SELECT "Far"');
    try {
      await editor.type("e", 'SELECT "Far'.length);
      expect(editor.view.state.doc.toString()).toBe('SELECT "Fare"');
      expect(completionStatus(editor.view.state)).toBe("active");
      expect(editor.options()).toEqual(['"Fare_Amount"']);
      await editor.askExplicitly();
      expect(editor.options()).toContain('"Fare_Amount"');
    } finally { await editor.dom.dispose(); }
  });

  test("a finished word with nothing to go on to or rewrite still leaves no list open", async () => {
    const editor = await editorWith("SELECT * FROM dat");
    try {
      await editor.type("a");
      expect(completionStatus(editor.view.state)).toBeNull();
      // `close` is a keyword and `Close` a column: typed so, it is offered as `"Close"`, and only that.
      await editor.type(" ORDER BY Clos");
      expect(editor.options()).toContain("Close");
      await editor.type("e");
      expect(editor.options()).toEqual(["Close"]);
      // Typed as the column is read unquoted, there is nothing left to offer.
      await act(async () => { editor.view.dispatch({ changes: { from: 0, to: editor.view.state.doc.length, insert: "SELECT * FROM data ORDER BY vendor_i" } }); });
      await editor.type("d");
      expect(completionStatus(editor.view.state)).toBeNull();
    } finally { await editor.dom.dispose(); }
  });
});
