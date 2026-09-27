import { describe, expect, test } from "bun:test";
import { decodeGenerationFormatOptions } from "../src/api/generatorOptionsDecode";
import { createBrowserGenerator } from "../src/api/generatorBrowserFixtures";
import { BUNDLED_GENERATION_FORMATS, bundledFormatGeneratorContribution } from "../src/formats/generator/registry";
import { acceptGenerationSnapshot, createGenerationDraft, generationRequest } from "../src/generator/generationModel";
import {
  createDefaultGenerationFormatOptions,
  generationFormatLabelKey,
  generationOptionFields,
  generationOptionNoteKey,
  resolveGenerationFormatOptions,
  sameGenerationFormatOptions,
} from "../src/generator/formatOptions";
import type { GenerationFormatOptions, GenerationOptionValues } from "../src/types";

const root = { kind: "localDirectory" as const, rootId: "test-root", displayName: "Test", displayPath: "/Test" };

/** The Parquet writer's entry of an options map; every fixture here carries one. */
function parquet(options: GenerationFormatOptions | undefined): GenerationOptionValues {
  const values = options?.parquet;
  if (!values) throw new Error("The options map has no Parquet entry");
  return values;
}

describe("format-specific Generator options", () => {

  test("reads every option fact from the build-selected Generator contribution", () => {
    expect(BUNDLED_GENERATION_FORMATS).toEqual(["parquet"]);
    const contribution = bundledFormatGeneratorContribution("parquet");
    expect(contribution?.format).toBe("parquet");
    expect(generationOptionFields("parquet")).toBe(contribution!.fields);
    expect(generationFormatLabelKey("parquet")).toBe(contribution!.label);
    expect(generationOptionNoteKey("parquet")).toBe(contribution!.note);
    expect(contribution?.createDefaultOptions()).toEqual(
      parquet(createDefaultGenerationFormatOptions()),
    );
    expect(Object.keys(createDefaultGenerationFormatOptions())).toEqual(["parquet"]);
    expect(contribution?.validate({
      ...parquet(createDefaultGenerationFormatOptions()),
      offsetIndex: false,
    })).toEqual([{
      key: "offsetIndex",
      message: "generator.options.pageRequiresOffsets",
    }]);
  });

  test("retains an invalid raw draft and blocks the request until it is valid", () => {
    const draft = createGenerationDraft();
    expect(draft.format).toBe("parquet");
    draft.optionNumberInputs["parquet.rowGroupRows"] = "unfinished";
    expect(generationRequest(draft, root)).toBeNull();
    expect(draft.optionNumberInputs["parquet.rowGroupRows"]).toBe("unfinished");
    draft.optionNumberInputs["parquet.rowGroupRows"] = "2";
    expect(parquet(generationRequest(draft, root)?.formatOptions).rowGroupRows).toBe(2);
  });

  test("empty, fractional and nonfinite row counts remain invalid instead of becoming defaults", () => {
    for (const input of ["", " ", "1.5", "0", "1048577", "NaN", "Infinity", "1e999", "0x80"]) {
      const resolved = resolveGenerationFormatOptions(createDefaultGenerationFormatOptions(), { "parquet.rowGroupRows": input }, ["parquet"]);
      expect(resolved.problems.some((problem) => problem.key === "rowGroupRows")).toBe(true);
    }
    const resolved = resolveGenerationFormatOptions(createDefaultGenerationFormatOptions(), { "parquet.rowGroupRows": "128", "parquet.pageRows": "32" }, ["parquet"]);
    expect(resolved.problems).toEqual([]);
    expect(parquet(resolved.options).rowGroupRows).toBe(128);
    expect(parquet(resolved.options).pageRows).toBe(32);
  });

  test("rejects unknown keys, missing nested fields, wrong scalar types and unknown enum values", () => {
    const options = createDefaultGenerationFormatOptions();
    expect(decodeGenerationFormatOptions(options)).toEqual(options);
    for (const invalid of [
      { ...options, arbitrary: {} },
      { ...options, parquet: { ...parquet(options), className: "writer" } },
      { ...options, parquet: { ...parquet(options), dictionary: "true" } },
      { ...options, parquet: { ...parquet(options), statistics: "row" } },
      { parquet: { rowGroupRows: 10 } },
      {},
    ]) expect(() => decodeGenerationFormatOptions(invalid)).toThrow();
  });

  test("requires Offset Index for page statistics", () => {
    const options = createDefaultGenerationFormatOptions();
    parquet(options).offsetIndex = false;
    expect(() => decodeGenerationFormatOptions(options)).toThrow();
    parquet(options).statistics = "chunk";
    expect(() => decodeGenerationFormatOptions(options)).not.toThrow();
  });

  test("bounds Bloom probabilities", () => {
    const options = createDefaultGenerationFormatOptions();
    for (const value of [0.0001, 0.1]) {
      parquet(options).bloomFpp = value;
      expect(() => decodeGenerationFormatOptions(options)).not.toThrow();
    }
    for (const value of [0, 0.00001, 0.10001, 1]) {
      parquet(options).bloomFpp = value;
      expect(() => decodeGenerationFormatOptions(options)).toThrow();
    }
    parquet(options).bloomFpp = 0.01;
    expect(() => decodeGenerationFormatOptions(options)).not.toThrow();
  });

  test("accepted options are frozen and nested same-job mutations are rejected", () => {
    let now = 0;
    const browser = createBrowserGenerator({ now: () => now, scenario: () => "completed", workspacePath: () => "/Test" });
    const draft = createGenerationDraft();
    draft.optionNumberInputs["parquet.rowGroupRows"] = "128";
    const request = generationRequest(draft, root)!;
    const initial = browser.start(request);
    parquet(request.formatOptions).rowGroupRows = 4096;
    expect(parquet(initial.formatOptions).rowGroupRows).toBe(128);
    now = 1000;
    const progressing = browser.read()!;
    expect(acceptGenerationSnapshot(initial, progressing)).toBe(true);
    const changed = structuredClone(progressing);
    parquet(changed.formatOptions).pageRows = 32;
    expect(sameGenerationFormatOptions(progressing.formatOptions, changed.formatOptions)).toBe(false);
    expect(acceptGenerationSnapshot(initial, changed)).toBe(false);
    now = 5000;
    expect(parquet(browser.read()!.formatOptions).rowGroupRows).toBe(128);
  });
});
