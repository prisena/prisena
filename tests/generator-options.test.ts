import { describe, expect, test } from "bun:test";
import { decodeGenerationFormatOptions } from "../src/api/generatorOptionsDecode";
import { createBrowserGenerator } from "../src/api/generatorBrowserFixtures";
import { acceptGenerationSnapshot, createGenerationDraft, generationRequest } from "../src/generator/generationModel";
import { createDefaultGenerationFormatOptions, resolveGenerationFormatOptions, sameGenerationFormatOptions } from "../src/generator/formatOptions";

const root = { kind: "localDirectory" as const, rootId: "test-root", displayName: "Test", displayPath: "/Test" };

describe("format-specific Generator options", () => {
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
    draft.optionNumberInputs["orc.stripeMiB"] = "unfinished";
    expect(generationRequest(draft, root)?.formatOptions.orc.stripeMiB).toBe(64);
    expect(draft.optionNumberInputs["orc.stripeMiB"]).toBe("unfinished");
    draft.format = "orc";
    expect(generationRequest(draft, root)).toBeNull();
    draft.optionNumberInputs["orc.stripeMiB"] = "2";
    expect(generationRequest(draft, root)?.formatOptions.orc.stripeMiB).toBe(2);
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
      { ...options, orc: { ...options.orc, compression: "gzip" } },
      { ...options, csv: { ...options.csv, lineEnding: "cr" } },
      { ...options, hudi: { ...options.hudi, indexType: "sql" } },
    ]) expect(() => decodeGenerationFormatOptions(invalid)).toThrow();
  });

  test("requires Offset Index for page statistics and Row Index for ORC Bloom", () => {
    const options = createDefaultGenerationFormatOptions();
    options.parquet.offsetIndex = false;
    expect(() => decodeGenerationFormatOptions(options)).toThrow();
    options.parquet.statistics = "chunk";
    expect(() => decodeGenerationFormatOptions(options)).not.toThrow();
    options.orc.rowIndexStride = 0;
    expect(() => decodeGenerationFormatOptions(options)).not.toThrow();
    options.orc.bloomColumns = "keys";
    expect(() => decodeGenerationFormatOptions(options)).toThrow();
    options.orc.rowIndexStride = 1000;
    expect(() => decodeGenerationFormatOptions(options)).not.toThrow();
  });

  test("bounds Bloom probabilities and the fixed bucket memory product", () => {
    const options = createDefaultGenerationFormatOptions();
    for (const value of [0.0001, 0.1]) {
      options.parquet.bloomFpp = value;
      options.orc.bloomFpp = value;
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

  test("Hudi Row Group target cannot exceed its file target", () => {
    const options = createDefaultGenerationFormatOptions();
    options.hudi.rowGroupMiB = 8;
    options.hudi.maxFileMiB = 4;
    expect(() => decodeGenerationFormatOptions(options)).toThrow();
    options.hudi.rowGroupMiB = 1;
    options.hudi.pageKiB = 4;
    options.hudi.indexType = "bloom";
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
