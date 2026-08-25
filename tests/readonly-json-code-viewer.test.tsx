import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import {
  formatJsonLosslessly,
  ReadonlyJsonCodeViewer,
} from "../src/components/code/ReadonlyJsonCodeViewer";
import { I18nProvider } from "../src/i18n";
import { readonlyJsonExtensions } from "../src/components/code/ReadonlyJsonCodeMirror";
import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";

describe("read-only JSON code viewer", () => {
  test("formats structure without rewriting 64-bit numbers or source tokens", () => {
    const source = '{"commitIdentifier":9223372036854775807,"escaped":"\\u0041","nested":{"items":[true,null]}}';
    const formatted = formatJsonLosslessly(source);
    expect(formatted).not.toBeNull();
    expect(formatted).toContain("9223372036854775807");
    expect(formatted).toContain('"escaped": "\\u0041"');
    expect(formatted).toContain('\n  "nested": {\n');
    expect(formatted).not.toContain("9223372036854776000");
  });

  test("keeps an incomplete bounded window in exact Source mode", () => {
    expect(formatJsonLosslessly('{"id":4')).toBeNull();
  });

  test("renders a formatted, source-switchable, explicitly read-only shell", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider>
        <ReadonlyJsonCodeViewer
          value={'{"id":4,"active":true}'}
          ariaLabel="Snapshot JSON"
        />
      </I18nProvider>,
    );
    expect(markup).toContain("readonly-json-viewer");
    expect(markup).toContain("Read only");
    expect(markup).toContain("Formatted");
    expect(markup).toContain("Source");
    expect(markup).toContain('aria-readonly="true"');
    expect(markup).toContain('&quot;active&quot;: true');
    expect(markup).not.toContain("textarea");
    expect(markup).not.toContain("contenteditable");
  });

  test("locks both the document facet and the browser editing surface", () => {
    const state = EditorState.create({
      doc: '{"id":4}',
      extensions: readonlyJsonExtensions("Snapshot JSON"),
    });
    expect(state.facet(EditorState.readOnly)).toBe(true);
    expect(state.facet(EditorView.editable)).toBe(false);
  });
});
