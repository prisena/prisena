import type { GenerationCsvOptions } from "../../types";
import {
  choiceField,
  type FormatGeneratorContribution,
  type GenerationOptionField,
} from "./types";

const fields = /* @__PURE__ */ Object.freeze([
  /* @__PURE__ */ choiceField("lineEnding", "generator.options.lineEnding", [
    ["lf", "generator.options.lf"],
    ["crlf", "generator.options.crlf"],
  ]),
  /* @__PURE__ */ choiceField("quoteStyle", "generator.options.quoteStyle", [
    ["necessary", "generator.options.quoteNecessary"],
    ["always", "generator.options.quoteAlways"],
  ]),
] satisfies readonly GenerationOptionField[]);

export const csvGeneratorContribution: FormatGeneratorContribution<"csv"> = /* @__PURE__ */ Object.freeze({
  format: "csv",
  label: "generator.formatCsv",
  note: "generator.options.csvNote",
  fields,
  createDefaultOptions(): GenerationCsvOptions {
    return {
      lineEnding: "crlf",
      quoteStyle: "necessary",
    };
  },
  validate(_options: GenerationCsvOptions) {
    return [];
  },
});
