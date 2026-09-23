import { realpathSync } from "node:fs";
import { describe, expect, test } from "bun:test";
import viteConfig from "../vite.config";
import { FORMAT_PLUGIN_SOURCE_CATALOG } from "../src-tauri/resources/format-plugins/formatPluginStartup.generated";

describe("Vite development boundary", () => {
  test("uses the Parquet product selection for ordinary frontend builds and previews", () => {
    expect(viteConfig.define?.__PRISENA_FORMAT_PARQUET__).toBe("true");
    expect(viteConfig.define?.__PRISENA_PLUGIN_SELECTED_PARQUET__).toBe("true");
    expect(viteConfig.define?.__PRISENA_QUERY__).toBe("true");
    expect(viteConfig.define?.__PRISENA_GENERATE_PARQUET__).toBe("true");
    for (const { formatId } of FORMAT_PLUGIN_SOURCE_CATALOG.filter(({ formatId }) => formatId !== "parquet")) {
      expect(viteConfig.define?.[`__PRISENA_FORMAT_${formatId.toUpperCase()}__`]).toBe("false");
    }
    for (const { formatId } of FORMAT_PLUGIN_SOURCE_CATALOG.filter(({ generateFeature, formatId }) => (
      generateFeature !== null && formatId !== "parquet"
    ))) {
      expect(viteConfig.define?.[`__PRISENA_GENERATE_${formatId.toUpperCase()}__`]).toBe("false");
    }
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
