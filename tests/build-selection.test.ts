import { describe, expect, test } from "bun:test";
import { readdirSync, readFileSync } from "node:fs";
import { frontendDefines, parseBuildSelection, workerFeatures } from "../scripts/build-selection";
import { PLUGIN_MANIFESTS } from "../src/formats/frontend/manifests.generated";

const CONFIGS = new URL("../build-configs/", import.meta.url);

function config(name: string): Record<string, unknown> {
  return JSON.parse(readFileSync(new URL(name, CONFIGS), "utf8")) as Record<string, unknown>;
}

describe("build selection and the Query test controls", () => {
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

  test("a selection names only plugins that plugins/formats declares", () => {
    const raw = config("default.json");
    // `parquet-second` is a synthetic identity with no declaration.
    expect(() => parseBuildSelection({ ...raw, plugins: ["parquet", "parquet-second"] }, PLUGIN_MANIFESTS))
      .toThrow("unknown plugin parquet-second (no plugins/formats/parquet-second/plugin.json)");
    expect(() => parseBuildSelection({ ...raw, generate: ["parquet", "parquet-second"] }, PLUGIN_MANIFESTS))
      .toThrow("generate names unselected plugin parquet-second");
  });

  test("testControls is an optional boolean that changes no frontend constant", () => {
    const raw = config("default.json");
    expect(() => parseBuildSelection({ ...raw, testControls: "yes" }, PLUGIN_MANIFESTS))
      .toThrow("testControls must be a boolean");
    const enabled = parseBuildSelection({ ...raw, testControls: true }, PLUGIN_MANIFESTS);
    expect(workerFeatures(enabled, PLUGIN_MANIFESTS)).toContain("query-test-controls");
    expect(frontendDefines(enabled, PLUGIN_MANIFESTS))
      .toEqual(frontendDefines(parseBuildSelection(raw, PLUGIN_MANIFESTS), PLUGIN_MANIFESTS));
    expect(() => parseBuildSelection({ ...raw, testControl: true }, PLUGIN_MANIFESTS))
      .toThrow("prisena-build-selection-v2");
  });
});
