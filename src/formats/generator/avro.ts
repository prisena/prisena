import type { GenerationAvroOptions } from "../../types";
import {
  choiceField,
  numberField,
  type FormatGeneratorContribution,
  type GenerationOptionField,
} from "./types";

const fields = /* @__PURE__ */ Object.freeze([
  /* @__PURE__ */ numberField("blockKiB", "generator.options.blockKiB", 1, 1_024),
  /* @__PURE__ */ choiceField("codec", "generator.options.codec", [
    ["null", "generator.options.uncompressed"],
    ["deflate", "generator.options.deflate"],
    ["snappy", "generator.options.snappy"],
    ["zstandard", "generator.options.zstd"],
  ]),
] satisfies readonly GenerationOptionField[]);

export const avroGeneratorContribution: FormatGeneratorContribution<"avro"> = /* @__PURE__ */ Object.freeze({
  format: "avro",
  label: "generator.formatAvro",
  note: "generator.options.avroNote",
  fields,
  createDefaultOptions(): GenerationAvroOptions {
    return {
      blockKiB: 16,
      codec: "null",
    };
  },
  validate(_options: GenerationAvroOptions) {
    return [];
  },
});
