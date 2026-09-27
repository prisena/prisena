import { realpathSync } from "node:fs";
import { describe, expect, test } from "bun:test";
import viteConfig from "../vite.config";
import { PLUGIN_MANIFESTS } from "../src/formats/frontend/manifests.generated";

describe("Vite development boundary", () => {
  test("uses the default product selection for ordinary frontend builds and previews", () => {
    expect(viteConfig.define?.__PRISENA_QUERY__).toBe("true");
    expect(viteConfig.define?.__PRISENA_GENERATE__).toBe("true");
    // One selection constant per declared plugin, and only the default plugin selected.
    const pluginDefines = PLUGIN_MANIFESTS.map((manifest) => (
      `__PRISENA_PLUGIN_SELECTED_${manifest.id.toUpperCase().replaceAll("-", "_")}__`
    ));
    PLUGIN_MANIFESTS.forEach((manifest, index) => {
      expect(viteConfig.define?.[pluginDefines[index]!]).toBe(String(manifest.id === "parquet"));
    });
    // Nothing else: the retired per-format and per-plugin Query/Generate constants are gone.
    expect(Object.keys(viteConfig.define ?? {}).sort())
      .toEqual(["__PRISENA_GENERATE__", "__PRISENA_QUERY__", ...pluginDefines].sort());
  });

  test("admits the exact shared dependency root used by a linked worktree", () => {
    const dependencyRoot = realpathSync(new URL("../node_modules", import.meta.url));

    expect(viteConfig.server?.fs?.allow).toContain(dependencyRoot);
    expect(viteConfig.server?.fs?.allow).toHaveLength(2);
  });
});

// SQLCipher's upstream spike contains WASM HTML templates with intentionally
// unresolved demo imports. Only the real application entry may seed scanning.
test("limits development dependency discovery to the application entry", () => {
  expect(viteConfig.optimizeDeps?.entries).toEqual(["index.html"]);
});
