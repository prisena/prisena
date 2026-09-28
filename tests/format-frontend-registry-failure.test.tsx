import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { FormatFrontendError, FormatFrontendRegistryFailure } from "../src/formats/frontend";
import { I18nProvider } from "../src/i18n";
import { elements, labelled } from "./markupQueries";

function render(error: unknown): string {
  return renderToStaticMarkup(
    <I18nProvider locale="en">
      <FormatFrontendRegistryFailure error={error} />
    </I18nProvider>,
  );
}

describe("format frontend registry failure", () => {
  test("renders the build-defect explanation with the frontend error code", () => {
    const markup = render(new FormatFrontendError("duplicateFunctionOwner", "Function parquet.open has more than one frontend owner"));
    expect(markup).toContain('role="alert"');
    expect(markup).toContain("Format registry is inconsistent");
    expect(markup).toContain("duplicateFunctionOwner");
    expect(markup).toContain("more than one frontend owner");
    expect(markup).toContain("Rebuild Prisena");
  });

  test("names an unexpected throwable without a frontend code as a module defect", () => {
    const markup = render(new Error("catalog import exploded"));
    expect(markup).toContain("invalidModule");
    expect(markup).toContain("catalog import exploded");
    expect(elements(labelled(markup, "Format registry diagnostics"), (tag) => tag.startsWith("<li"))).toHaveLength(1);
  });
});
