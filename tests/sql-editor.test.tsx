import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import {
  SqlEditor,
  tokenizeSql,
} from "../src/components/SqlEditor";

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

  test("keeps the textarea as the accessible input and escapes highlighted content", () => {
    const markup = renderToStaticMarkup(
      <SqlEditor
        ariaLabel="SQL query"
        value={"SELECT '<script>'\nFROM data\n-- bounded"}
        onChange={() => {}}
      />,
    );

    expect(markup).toContain("<textarea");
    expect(markup).toContain('aria-label="SQL query"');
    expect(markup).toContain('spellCheck="false"');
    expect(markup).toContain('class="sql-editor__highlight" aria-hidden="true"');
    expect(markup).toContain('class="sql-token sql-token--keyword">SELECT</span>');
    expect(markup).toContain('class="sql-token sql-token--identifier">data</span>');
    expect(markup).toContain('class="sql-token sql-token--comment">-- bounded</span>');
    expect(markup).toContain("&lt;script&gt;");
    expect(markup).not.toContain("<script>");
    expect(markup.match(/<span>[123]<\/span>/g)).toHaveLength(3);
  });
});
