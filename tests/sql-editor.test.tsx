import { describe, expect, test } from "bun:test";
import { acceptCompletion } from "@codemirror/autocomplete";
import { EditorState, type Transaction } from "@codemirror/state";
import type { EditorView } from "@codemirror/view";
import { renderToStaticMarkup } from "react-dom/server";
import {
  SqlEditor,
  SqlEditorLoadingShell,
  sqlCompletionFields,
  tokenizeSql,
} from "../src/components/sql-editor/SqlEditor";
import { preloadSqlEditor } from "../src/components/sql-editor/LazyCodeMirrorEditor";
import {
  sqlCompletionAcceptanceKeymap,
  sqlEditorConfigurationIdentity,
} from "../src/components/sql-editor/SessionCodeMirrorEditor";
import { sqlDocumentCompletions } from "../src/components/sql-editor/sqlCompletionModel";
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
        completionFields={["vendor_id"]}
        onChange={() => {}}
      />,
    );

    expect(markup).toContain('data-sql-document="session-a"');
    expect(markup).not.toContain("sql-editor--loading");
  });

  test("projects only leaf Schema paths into completion", () => {
    expect(sqlCompletionFields([
      {
        id: "group",
        name: "trip",
        logicalType: "STRUCT",
        logicalTypeFamily: "nested",
        physicalType: "GROUP",
        physicalTypeFamily: "nested",
        repetition: "REQUIRED",
        children: [{
          id: "fare",
          name: "fare_amount",
          logicalType: "DOUBLE",
          logicalTypeFamily: "number",
          physicalType: "DOUBLE",
          physicalTypeFamily: "number",
          repetition: "OPTIONAL",
        }],
      },
      {
        id: "vendor",
        name: "vendor_id",
        logicalType: "INT64",
        logicalTypeFamily: "number",
        physicalType: "INT64",
        physicalTypeFamily: "number",
        repetition: "REQUIRED",
      },
    ])).toEqual(["trip.fare_amount", "vendor_id"]);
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
    const first = sqlEditorConfigurationIdentity("SQL query", ["vendor_id"]);
    const reprojected = sqlEditorConfigurationIdentity("SQL query", ["vendor_id"]);

    expect(reprojected).toBe(first);
    expect(sqlEditorConfigurationIdentity("SQL query", ["trip_id"]))
      .not.toBe(first);
  });

  test("keeps CodeMirror extension owners singleton across linked worktree resolution", () => {
    expect(viteConfig.resolve?.dedupe).toEqual([
      "@codemirror/language",
      "@codemirror/state",
      "@codemirror/view",
    ]);
  });
});
