import { describe, expect, test } from "bun:test";
import { decodeGenerationFormatOptions } from "../src/api/generatorOptionsDecode";
import { createBrowserGenerator } from "../src/api/generatorBrowserFixtures";
import { bundledFormatGeneratorContribution } from "../src/formats/generator/registry";
import { acceptGenerationSnapshot, createGenerationDraft, generationRequest } from "../src/generator/generationModel";
import {
  createDefaultGenerationFormatOptions,
  GENERATION_FORMAT_LABELS,
  GENERATION_OPTION_FIELDS,
  GENERATION_OPTION_NOTES,
  resolveGenerationFormatOptions,
  sameGenerationFormatOptions,
} from "../src/generator/formatOptions";

const root = { kind: "localDirectory" as const, rootId: "test-root", displayName: "Test", displayPath: "/Test" };

describe("format-specific Generator options", () => {
  test("uses the selected Paimon contribution and keeps the native bucket-buffer bound", () => {
    const contribution = bundledFormatGeneratorContribution("paimon");
    if (!contribution) throw new Error("Expected selected Paimon Generator");
    expect(contribution.fields).toBe(GENERATION_OPTION_FIELDS.paimon);
    expect(contribution.label).toBe(GENERATION_FORMAT_LABELS.paimon);
    expect(contribution.note).toBe(GENERATION_OPTION_NOTES.paimon);
    expect(contribution.createDefaultOptions()).toEqual(createDefaultGenerationFormatOptions().paimon);
    const options = createDefaultGenerationFormatOptions();
    options.paimon.bucketCount = 16;
    expect(resolveGenerationFormatOptions(options, {}, ["paimon"]).problems).toEqual([]);
    options.paimon.bucketCount = 17;
    expect(resolveGenerationFormatOptions(options, {}, ["paimon"]).problems).toEqual([{
      format: "paimon", key: "parquetBufferMiB", message: "generator.options.bucketBufferLimit",
    }]);
    options.paimon.bucketCount = -1;
    options.paimon.parquetBufferMiB = 128;
    expect(resolveGenerationFormatOptions(options, {}, ["paimon"]).problems).toEqual([]);
    expect(resolveGenerationFormatOptions(options, { "paimon.bucketCount": "0" }, ["paimon"]).problems)
      .toMatchObject([{ format: "paimon", key: "bucketCount", message: "generator.options.specialRange" }]);
    expect(contribution.createDefaultOptions().bucketCount).toBe(-1);
  });

  test("freezes selected Paimon options in the accepted generation request", () => {
    const draft = createGenerationDraft();
    draft.format = "paimon";
    draft.optionNumberInputs["paimon.bucketCount"] = "4";
    draft.optionNumberInputs["paimon.parquetBufferMiB"] = "64";
    draft.formatOptions.paimon.compression = "lz4";
    const request = generationRequest(draft, root)!;
    expect(request.formatOptions.paimon).toMatchObject({ bucketCount: 4, parquetBufferMiB: 64, compression: "lz4" });
    const browser = createBrowserGenerator({ now: () => 0, scenario: () => "completed", workspacePath: () => "/Test" });
    const accepted = browser.start(request);
    request.formatOptions.paimon.parquetBufferMiB = 1;
    expect(accepted.formatOptions.paimon.parquetBufferMiB).toBe(64);
    const changed = structuredClone(accepted);
    changed.formatOptions.paimon.compression = "zstd";
    expect(acceptGenerationSnapshot(accepted, changed)).toBe(false);
  });

  test("uses the build-selected Parquet Generator contribution", () => {
    const contribution = bundledFormatGeneratorContribution("parquet");
    expect(contribution?.format).toBe("parquet");
    expect(contribution?.fields).toBe(GENERATION_OPTION_FIELDS.parquet);
    expect(contribution?.label).toBe(GENERATION_FORMAT_LABELS.parquet);
    expect(contribution?.note).toBe(GENERATION_OPTION_NOTES.parquet);
    expect(contribution?.createDefaultOptions()).toEqual(
      createDefaultGenerationFormatOptions().parquet,
    );
    expect(contribution?.validate({
      ...createDefaultGenerationFormatOptions().parquet,
      offsetIndex: false,
    })).toEqual([{
      key: "offsetIndex",
      message: "generator.options.pageRequiresOffsets",
    }]);
  });

  test("uses the build-selected Avro Generator contribution", () => {
    const contribution = bundledFormatGeneratorContribution("avro");
    expect(contribution?.format).toBe("avro");
    expect(contribution?.fields).toBe(GENERATION_OPTION_FIELDS.avro);
    expect(contribution?.label).toBe(GENERATION_FORMAT_LABELS.avro);
    expect(contribution?.note).toBe(GENERATION_OPTION_NOTES.avro);
    expect(contribution?.createDefaultOptions()).toEqual(
      createDefaultGenerationFormatOptions().avro,
    );
    expect(contribution?.validate({ blockKiB: 16, codec: "zstandard" }))
      .toEqual([]);
  });

  test("uses the build-selected CSV Generator contribution", () => {
    const contribution = bundledFormatGeneratorContribution("csv");
    expect(contribution?.format).toBe("csv");
    expect(contribution?.fields).toBe(GENERATION_OPTION_FIELDS.csv);
    expect(contribution?.label).toBe(GENERATION_FORMAT_LABELS.csv);
    expect(contribution?.note).toBe(GENERATION_OPTION_NOTES.csv);
    expect(contribution?.createDefaultOptions()).toEqual(
      createDefaultGenerationFormatOptions().csv,
    );
    expect(contribution?.validate({ lineEnding: "lf", quoteStyle: "always" }))
      .toEqual([]);
  });

  test("uses the build-selected Iceberg Generator and its private Parquet writer", () => {
    const contribution = bundledFormatGeneratorContribution("iceberg");
    expect(contribution?.format).toBe("iceberg");
    expect(contribution?.fields).toBe(GENERATION_OPTION_FIELDS.iceberg);
    expect(contribution?.label).toBe(GENERATION_FORMAT_LABELS.iceberg);
    expect(contribution?.note).toBe(GENERATION_OPTION_NOTES.iceberg);
    expect(contribution?.createDefaultOptions()).toEqual(
      createDefaultGenerationFormatOptions().iceberg,
    );
    const invalid = createDefaultGenerationFormatOptions().iceberg;
    invalid.parquet.offsetIndex = false;
    expect(contribution?.validate(invalid)).toEqual([{
      key: "parquet.offsetIndex",
      message: "generator.options.pageRequiresOffsets",
    }]);
  });

  test("uses the build-selected Delta Generator and its private Parquet writer", () => {
    const contribution = bundledFormatGeneratorContribution("delta");
    expect(contribution?.format).toBe("delta");
    expect(contribution?.fields).toBe(GENERATION_OPTION_FIELDS.delta);
    expect(contribution?.label).toBe(GENERATION_FORMAT_LABELS.delta);
    expect(contribution?.note).toBe(GENERATION_OPTION_NOTES.delta);
    expect(contribution?.createDefaultOptions()).toEqual(
      createDefaultGenerationFormatOptions().delta,
    );
    const invalid = createDefaultGenerationFormatOptions().delta;
    invalid.parquet.offsetIndex = false;
    expect(contribution?.validate(invalid)).toEqual([{
      key: "parquet.offsetIndex",
      message: "generator.options.pageRequiresOffsets",
    }]);
  });

  test("standalone, Iceberg and Delta Parquet options are independent objects", () => {
    const options = createDefaultGenerationFormatOptions();
    options.iceberg.parquet.rowGroupRows = 128;
    options.delta.parquet.pageRows = 32;
    expect(options.parquet.rowGroupRows).toBe(65536);
    expect(options.parquet.pageRows).toBe(20000);
    expect(options.delta.parquet.rowGroupRows).toBe(65536);
    expect(options.iceberg.parquet.pageRows).toBe(20000);
  });

  test("retains invalid raw drafts but only blocks selected formats", () => {
    const draft = createGenerationDraft();
    draft.optionNumberInputs["avro.blockKiB"] = "unfinished";
    expect(generationRequest(draft, root)?.formatOptions.avro.blockKiB).toBe(16);
    expect(draft.optionNumberInputs["avro.blockKiB"]).toBe("unfinished");
    draft.format = "avro";
    expect(generationRequest(draft, root)).toBeNull();
    draft.optionNumberInputs["avro.blockKiB"] = "2";
    expect(generationRequest(draft, root)?.formatOptions.avro.blockKiB).toBe(2);
  });

  test("empty, fractional and nonfinite row counts remain invalid instead of becoming defaults", () => {
    for (const input of ["", " ", "1.5", "0", "1048577", "NaN", "Infinity", "1e999", "0x80"]) {
      const resolved = resolveGenerationFormatOptions(createDefaultGenerationFormatOptions(), { "parquet.rowGroupRows": input }, ["parquet"]);
      expect(resolved.problems.some((problem) => problem.key === "rowGroupRows")).toBe(true);
    }
    const resolved = resolveGenerationFormatOptions(createDefaultGenerationFormatOptions(), { "parquet.rowGroupRows": "128", "parquet.pageRows": "32" }, ["parquet"]);
    expect(resolved.problems).toEqual([]);
    expect(resolved.options.parquet.rowGroupRows).toBe(128);
    expect(resolved.options.parquet.pageRows).toBe(32);
  });

  test("rejects unknown keys, missing nested fields, wrong scalar types and unknown enum values", () => {
    const options = createDefaultGenerationFormatOptions();
    expect(decodeGenerationFormatOptions(options)).toEqual(options);
    for (const invalid of [
      { ...options, arbitrary: {} },
      { ...options, parquet: { ...options.parquet, className: "writer" } },
      { ...options, iceberg: { dataFileRows: 10 } },
      { ...options, parquet: { ...options.parquet, dictionary: "true" } },
      { ...options, orc: { compression: "gzip" } },
      { ...options, csv: { ...options.csv, lineEnding: "cr" } },
      { ...options, hudi: { indexType: "sql" } },
    ]) expect(() => decodeGenerationFormatOptions(invalid)).toThrow();
  });

  test("requires Offset Index for page statistics", () => {
    const options = createDefaultGenerationFormatOptions();
    options.parquet.offsetIndex = false;
    expect(() => decodeGenerationFormatOptions(options)).toThrow();
    options.parquet.statistics = "chunk";
    expect(() => decodeGenerationFormatOptions(options)).not.toThrow();
  });

  test("bounds Bloom probabilities and the fixed bucket memory product", () => {
    const options = createDefaultGenerationFormatOptions();
    for (const value of [0.0001, 0.1]) {
      options.parquet.bloomFpp = value;
      expect(() => decodeGenerationFormatOptions(options)).not.toThrow();
    }
    for (const value of [0, 0.00001, 0.10001, 1]) {
      options.parquet.bloomFpp = value;
      expect(() => decodeGenerationFormatOptions(options)).toThrow();
    }
    options.parquet.bloomFpp = 0.01;
    options.paimon.bucketCount = 16;
    options.paimon.parquetBufferMiB = 16;
    expect(() => decodeGenerationFormatOptions(options)).not.toThrow();
    options.paimon.bucketCount = 17;
    expect(() => decodeGenerationFormatOptions(options)).toThrow();
    options.paimon.bucketCount = 0;
    expect(() => decodeGenerationFormatOptions(options)).toThrow();
    options.paimon.bucketCount = -1;
    expect(() => decodeGenerationFormatOptions(options)).not.toThrow();
  });

  test("accepted options are frozen and nested same-job mutations are rejected", () => {
    let now = 0;
    const browser = createBrowserGenerator({ now: () => now, scenario: () => "completed", workspacePath: () => "/Test" });
    const draft = createGenerationDraft();
    draft.format = "parquet";
    draft.optionNumberInputs["parquet.rowGroupRows"] = "128";
    const request = generationRequest(draft, root)!;
    const initial = browser.start(request);
    request.formatOptions.parquet.rowGroupRows = 4096;
    expect(initial.formatOptions.parquet.rowGroupRows).toBe(128);
    now = 1000;
    const progressing = browser.read()!;
    expect(acceptGenerationSnapshot(initial, progressing)).toBe(true);
    const changed = structuredClone(progressing);
    changed.formatOptions.parquet.pageRows = 32;
    expect(sameGenerationFormatOptions(progressing.formatOptions, changed.formatOptions)).toBe(false);
    expect(acceptGenerationSnapshot(initial, changed)).toBe(false);
    now = 5000;
    expect(browser.read()!.formatOptions.parquet.rowGroupRows).toBe(128);
  });
});
