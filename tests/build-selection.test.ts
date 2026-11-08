import { describe, expect, test } from "bun:test";
import { readdirSync, readFileSync } from "node:fs";
import { frontendDefines, parseBuildSelection, workerFeatures } from "../scripts/build-selection";
import { PLUGIN_MANIFESTS } from "../src/formats/frontend/manifests.generated";

const CONFIGS = new URL("../build-configs/", import.meta.url);

function config(name: string): Record<string, unknown> {
  return JSON.parse(readFileSync(new URL(name, CONFIGS), "utf8")) as Record<string, unknown>;
}

describe("build selection and the Query test controls", () => {
  test("DuckDB Preview and Query require an explicit development selection without a DuckDB writer", () => {
    const selection = parseBuildSelection(config("duckdb-development.json"), PLUGIN_MANIFESTS);
    expect(selection.plugins).toEqual(["parquet", "duckdb"]);
    expect(workerFeatures(selection, PLUGIN_MANIFESTS))
      .toEqual(["generate", "plugin-duckdb", "plugin-parquet", "query", "query-test-controls"]);
    const duckdb = PLUGIN_MANIFESTS.find((plugin) => plugin.id === "duckdb");
    expect(duckdb?.capabilities).toEqual(["open", "metadataPreview", "dataPreview", "query"]);
    expect(duckdb?.functions).toEqual(["duckdb.catalog", "duckdb.open", "duckdb.preview", "duckdb.query", "duckdb.recognize"]);
    expect(duckdb?.sources).toEqual(["localFile"]);
    expect(duckdb?.generator).toBeNull();
    const onlyDuckdb = parseBuildSelection({ ...config("duckdb-development.json"), plugins: ["duckdb"], generate: [] }, PLUGIN_MANIFESTS);
    expect(workerFeatures(onlyDuckdb, PLUGIN_MANIFESTS)).toEqual(["plugin-duckdb", "query", "query-test-controls"]);
    expect(frontendDefines(onlyDuckdb, PLUGIN_MANIFESTS).__PRISENA_QUERY__).toBe("true");
    expect(frontendDefines(onlyDuckdb, PLUGIN_MANIFESTS).__PRISENA_GENERATE__).toBe("false");
    const noQuery = { ...onlyDuckdb, query: false };
    expect(workerFeatures(noQuery, PLUGIN_MANIFESTS)).toEqual(["plugin-duckdb"]);
    expect(frontendDefines(noQuery, PLUGIN_MANIFESTS).__PRISENA_QUERY__).toBe("false");
    expect(() => parseBuildSelection({ ...config("duckdb-development.json"), generate: ["duckdb"] }, PLUGIN_MANIFESTS))
      .toThrow("plugin duckdb declares no generate capability");
    expect(parseBuildSelection(config("default.json"), PLUGIN_MANIFESTS).plugins).toEqual(["parquet"]);
  });
  test("the default build never compiles the hold/fail controls", () => {
    const raw = config("default.json");
    expect("testControls" in raw).toBe(false);
    const selection = parseBuildSelection(raw, PLUGIN_MANIFESTS);
    expect(selection.testControls).toBe(false);
    expect(workerFeatures(selection, PLUGIN_MANIFESTS)).toEqual(["generate", "plugin-parquet", "query"]);
  });

  test("only development configurations ask for them, and only a Query build compiles them", () => {
    for (const name of readdirSync(CONFIGS).filter((file) => file.endsWith(".json"))) {
      const raw = config(name);
      const selection = parseBuildSelection(raw, PLUGIN_MANIFESTS);
      if (!name.endsWith("-development.json")) expect(selection.testControls).toBe(false);
      const features = workerFeatures(selection, PLUGIN_MANIFESTS);
      expect(features.includes("query-test-controls"))
        .toBe(selection.testControls && features.includes("query"));
    }
    const noQuery = parseBuildSelection(config("parquet-preview-no-query-development.json"), PLUGIN_MANIFESTS);
    expect(noQuery.testControls).toBe(true);
    expect(workerFeatures(noQuery, PLUGIN_MANIFESTS)).not.toContain("query-test-controls");
  });

  test("the Parquet development configuration is the default selection plus the test controls", () => {
    const { testControls, ...selection } = config("parquet-development.json");
    expect(testControls).toBe(true);
    expect(selection).toEqual(config("default.json"));
    const parsed = parseBuildSelection(config("parquet-development.json"), PLUGIN_MANIFESTS);
    expect(workerFeatures(parsed, PLUGIN_MANIFESTS))
      .toEqual(["generate", "plugin-parquet", "query", "query-test-controls"]);
    expect(frontendDefines(parsed, PLUGIN_MANIFESTS))
      .toEqual(frontendDefines(parseBuildSelection(config("default.json"), PLUGIN_MANIFESTS), PLUGIN_MANIFESTS));
  });

  test("Avro is an explicit development selection using the shared Query and Parquet Generator", () => {
    const selection = parseBuildSelection(config("avro-development.json"), PLUGIN_MANIFESTS);
    expect(selection.plugins).toEqual(["parquet", "avro"]);
    expect(workerFeatures(selection, PLUGIN_MANIFESTS))
      .toEqual(["generate", "plugin-avro", "plugin-parquet", "query", "query-test-controls"]);
    const defaults = parseBuildSelection(config("default.json"), PLUGIN_MANIFESTS);
    expect(defaults.plugins).toEqual(["parquet"]);
    expect(workerFeatures(defaults, PLUGIN_MANIFESTS)).not.toContain("plugin-avro");
  });

  test("Delta ordinary rows remain an explicit development selection with Parquet retaining Generate", () => {
    const selection = parseBuildSelection(config("delta-development.json"), PLUGIN_MANIFESTS);
    expect(selection.plugins).toEqual(["parquet", "delta"]);
    expect(workerFeatures(selection, PLUGIN_MANIFESTS))
      .toEqual(["generate", "plugin-delta", "plugin-parquet", "query", "query-test-controls"]);
    expect(selection.generate).toEqual(["parquet"]);
    const delta = PLUGIN_MANIFESTS.find((plugin) => plugin.id === "delta");
    expect(delta?.capabilities).toEqual(["open", "metadataPreview", "dataPreview", "query"]);
    expect(delta?.functions).toContain("delta.actions");
    expect(delta?.functions).toContain("delta.cdf");
    expect(delta?.functions).toContain("delta.preview");
    expect(delta?.functions).toContain("delta.query");
    expect(parseBuildSelection(config("default.json"), PLUGIN_MANIFESTS).plugins).toEqual(["parquet"]);
  });

  test("Iceberg candidate selects one explicit metadata picker with normal readonly Rows and Query", () => {
    const selection = parseBuildSelection(config("iceberg-development.json"), PLUGIN_MANIFESTS);
    expect(selection.plugins).toEqual(["parquet", "iceberg"]);
    expect(workerFeatures(selection, PLUGIN_MANIFESTS))
      .toEqual(["generate", "plugin-iceberg", "plugin-parquet", "query", "query-test-controls"]);
    expect(selection.generate).toEqual(["parquet"]);
    const iceberg = PLUGIN_MANIFESTS.find((plugin) => plugin.id === "iceberg");
    expect(iceberg?.capabilities).toEqual(["open", "metadataPreview", "dataPreview", "query"]);
    expect(iceberg?.open.picker).toBe("tableWithMetadata");
    expect(iceberg?.functions).toContain("iceberg.query");
    expect(iceberg?.functions).toContain("iceberg.preview");
    expect(iceberg?.functions).not.toContain("iceberg.generate");
    expect(parseBuildSelection(config("default.json"), PLUGIN_MANIFESTS).plugins).toEqual(["parquet"]);
  });

  test("Hudi Preview, Query and held footer pages follow the selected engine feature; Generate stays Parquet-only", () => {
    const selection = parseBuildSelection(config("hudi-development.json"), PLUGIN_MANIFESTS);
    expect(selection.plugins).toEqual(["parquet", "hudi"]);
    expect(workerFeatures(selection, PLUGIN_MANIFESTS))
      .toEqual(["generate", "plugin-hudi", "plugin-parquet", "query", "query-test-controls"]);
    const hudi = PLUGIN_MANIFESTS.find((plugin) => plugin.id === "hudi");
    expect(hudi?.capabilities).toEqual(["open", "metadataPreview", "dataPreview", "query"]);
    expect(hudi?.open.picker).toBe("directory");
    expect(hudi?.functions).toEqual(["hudi.open", "hudi.physical", "hudi.preview", "hudi.query", "hudi.recognize"]);
    const onlyHudi = parseBuildSelection({
      ...config("hudi-development.json"), plugins: ["hudi"], generate: [],
    }, PLUGIN_MANIFESTS);
    expect(workerFeatures(onlyHudi, PLUGIN_MANIFESTS))
      .toEqual(["plugin-hudi", "query", "query-test-controls"]);
    expect(frontendDefines(onlyHudi, PLUGIN_MANIFESTS).__PRISENA_QUERY__).toBe("true");
    const previewOnly = parseBuildSelection({
      ...config("hudi-development.json"), plugins: ["hudi"], query: false, generate: [],
    }, PLUGIN_MANIFESTS);
    expect(workerFeatures(previewOnly, PLUGIN_MANIFESTS)).toEqual(["plugin-hudi"]);
    expect(frontendDefines(previewOnly, PLUGIN_MANIFESTS).__PRISENA_QUERY__).toBe("false");
    expect(PLUGIN_MANIFESTS.find((plugin) => plugin.id === "hudi")?.functions).toContain("hudi.preview");
    expect(frontendDefines(onlyHudi, PLUGIN_MANIFESTS).__PRISENA_GENERATE__).toBe("false");
    expect(parseBuildSelection(config("default.json"), PLUGIN_MANIFESTS).plugins).toEqual(["parquet"]);
  });

  test("the combined format development build compiles both readers through one shared Worker surface", () => {
    const selection = parseBuildSelection(config("format-development.json"), PLUGIN_MANIFESTS);
    expect(selection.plugins).toEqual(["parquet", "orc", "avro"]);
    expect(workerFeatures(selection, PLUGIN_MANIFESTS))
      .toEqual(["generate", "plugin-avro", "plugin-orc", "plugin-parquet", "query", "query-test-controls"]);
    expect(selection.generate).toEqual(["parquet"]);
  });

  test("Paimon declares finite Preview, Query and held footer pages with a directory picker and no Generate", () => {
    const selection = parseBuildSelection(config("paimon-development.json"), PLUGIN_MANIFESTS);
    expect(workerFeatures(selection, PLUGIN_MANIFESTS))
      .toEqual(["generate", "plugin-paimon", "plugin-parquet", "query", "query-test-controls"]);
    const paimon = PLUGIN_MANIFESTS.find((plugin) => plugin.id === "paimon");
    expect(paimon?.capabilities).toEqual(["open", "metadataPreview", "dataPreview", "query"]);
    expect(paimon?.open.picker).toBe("directory");
    expect(paimon?.functions).toEqual([
      "paimon.open", "paimon.page", "paimon.physical", "paimon.preview", "paimon.query", "paimon.recognize",
    ]);
    expect(paimon?.functions.some((id) => /\.generate$/.test(id))).toBe(false);
    const alone = parseBuildSelection({ ...config("paimon-development.json"), plugins: ["paimon"], generate: [] }, PLUGIN_MANIFESTS);
    expect(workerFeatures(alone, PLUGIN_MANIFESTS)).toEqual(["plugin-paimon", "query", "query-test-controls"]);
    expect(frontendDefines(alone, PLUGIN_MANIFESTS).__PRISENA_QUERY__).toBe("true");
    expect(frontendDefines(alone, PLUGIN_MANIFESTS).__PRISENA_GENERATE__).toBe("false");
    expect(parseBuildSelection(config("default.json"), PLUGIN_MANIFESTS).plugins).toEqual(["parquet"]);
  });

  test("a selection names only plugins that plugins/formats declares", () => {
    const raw = config("default.json");
    // `parquet-second` is a synthetic identity with no declaration.
    expect(() => parseBuildSelection({ ...raw, plugins: ["parquet", "parquet-second"] }, PLUGIN_MANIFESTS))
      .toThrow("unknown plugin parquet-second (no plugins/formats/parquet-second/plugin.json)");
    expect(() => parseBuildSelection({ ...raw, generate: ["parquet", "parquet-second"] }, PLUGIN_MANIFESTS))
      .toThrow("generate names unselected plugin parquet-second");
  });

  test("testControls is a boolean under its exact key", () => {
    const raw = config("default.json");
    expect(() => parseBuildSelection({ ...raw, testControls: "yes" }, PLUGIN_MANIFESTS))
      .toThrow("testControls must be a boolean");
    expect(() => parseBuildSelection({ ...raw, testControl: true }, PLUGIN_MANIFESTS))
      .toThrow("prisena-build-selection-v2");
  });
});

test("HDFS funded capture stays explicit and uses the normal Worker feature path", () => {
  const ordinary = parseBuildSelection(config("default.json"), PLUGIN_MANIFESTS);
  const hdfs = parseBuildSelection(config("hdfs-development.json"), PLUGIN_MANIFESTS);
  expect(workerFeatures(ordinary, PLUGIN_MANIFESTS)).not.toContain("hdfs-funded-capture");
  expect(workerFeatures(hdfs, PLUGIN_MANIFESTS)).toEqual(["generate", "hdfs-funded-capture", "plugin-parquet", "query", "query-test-controls"]);
  expect(frontendDefines(hdfs, PLUGIN_MANIFESTS)).toEqual(frontendDefines(ordinary, PLUGIN_MANIFESTS));
  expect(() => parseBuildSelection({ ...config("hdfs-development.json"), plugins: ["csv"], generate: [] }, PLUGIN_MANIFESTS)).toThrow("requires the selected parquet plugin");
  expect(() => parseBuildSelection({ ...config("default.json"), hdfsFundedCapture: 1 }, PLUGIN_MANIFESTS)).toThrow("must be a boolean");
});
