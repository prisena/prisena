import { expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { GeneratorFrozenOptions } from "../src/components/generator/GeneratorFormatOptions";
import { createDefaultGenerationFormatOptions } from "../src/generator/formatOptions";
import { I18nProvider } from "../src/i18n";

test("frozen writer configuration preserves accepted Bloom precision and localized row counts", () => {
  const options = createDefaultGenerationFormatOptions();
  options.parquet.bloomColumns = "keys";
  options.parquet.bloomFpp = 0.00010001;
  options.orc.bloomColumns = "keys";
  options.orc.bloomFpp = 0.09999999999999998;

  const markup = renderToStaticMarkup(
    <I18nProvider>
      <GeneratorFrozenOptions options={options} formats={["parquet", "orc"]} />
    </I18nProvider>,
  );

  expect(markup).toContain("<dd>0.00010001</dd>");
  expect(markup).toContain("<dd>0.09999999999999998</dd>");
  expect(markup).toContain("<dd>65,536</dd>");
  expect(markup).not.toContain("<dd>0.0001</dd>");
  expect(markup).not.toContain("<input");
});
