import { realpathSync } from "node:fs";
import { describe, expect, test } from "bun:test";
import type { ConfigEnv, Plugin, UserConfig } from "vite";
import viteConfig from "../vite.config";
import { PLUGIN_MANIFESTS } from "../src/formats/frontend/manifests.generated";

describe("Vite development boundary", () => {
  test("uses the default product selection for ordinary frontend builds and previews", () => {
    expect(viteConfig.define?.__PRISENA_QUERY__).toBe("true");
    expect(viteConfig.define?.__PRISENA_GENERATE__).toBe("true");
    expect(viteConfig.define?.__PRISENA_REMOTE_SOURCES__).toBe("false");
    // One selection constant per declared plugin, and only the default plugin selected.
    const pluginDefines = PLUGIN_MANIFESTS.map((manifest) => (
      `__PRISENA_PLUGIN_SELECTED_${manifest.id.toUpperCase().replaceAll("-", "_")}__`
    ));
    PLUGIN_MANIFESTS.forEach((manifest, index) => {
      expect(viteConfig.define?.[pluginDefines[index]!]).toBe(String(manifest.id === "parquet"));
    });
    // Nothing else: the retired per-format and per-plugin Query/Generate constants are gone.
    expect(Object.keys(viteConfig.define ?? {}).sort())
      .toEqual([
        "__PRISENA_GENERATE__", "__PRISENA_QUERY__", "__PRISENA_REACT_PROFILING__",
        "__PRISENA_REMOTE_SOURCES__", ...pluginDefines,
      ].sort());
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

// The Browser Mock's recordings are development evidence (ADR-0155 P6): the
// dev server serves them under `/__prisena-mock/`, and a build defines the
// loader's guard false so `dist` carries none (`scripts/check-dist-assets.ts`).
describe("Browser Mock recordings", () => {
  type ConfigHook = (config: UserConfig, env: ConfigEnv) => UserConfig;
  type Middleware = (
    request: { url?: string },
    response: { statusCode: number; setHeader(name: string, value: string): void; end(body?: unknown): void },
    next: () => void,
  ) => void;

  const plugin = (viteConfig.plugins ?? []).flat().find((candidate): candidate is Plugin => (
    typeof candidate === "object" && candidate !== null && "name" in candidate
      && candidate.name === "prisena-browser-mock-recordings"
  ));

  test("are served only by the dev server", () => {
    if (!plugin) throw new Error("vite.config.ts registers no recordings plugin");
    const config = plugin.config as ConfigHook;
    expect(config({}, { command: "build", mode: "production" }).define)
      .toEqual({ __PRISENA_BROWSER_MOCK__: "false" });
    expect(config({}, { command: "serve", mode: "development" }).define)
      .toEqual({ __PRISENA_BROWSER_MOCK__: "true" });
  });

  test("serve a recording and refuse any other path below their prefix", async () => {
    if (!plugin) throw new Error("vite.config.ts registers no recordings plugin");
    let middleware: Middleware | undefined;
    const configureServer = plugin.configureServer as (server: { middlewares: { use(handler: Middleware): void } }) => void;
    configureServer({ middlewares: { use: (handler) => { middleware = handler; } } });
    const serve = (url: string) => new Promise<number | "next">((resolve) => {
      const response = {
        statusCode: 200,
        setHeader: () => {},
        end() { resolve(this.statusCode); },
      };
      middleware?.({ url }, response, () => resolve("next"));
    });
    expect(await serve("/__prisena-mock/documents/csv/index.json")).toBe(200);
    expect(await serve("/__prisena-mock/documents/csv/query-run.bin?cache=1")).toBe(200);
    expect(await serve("/__prisena-mock/documents/../../package.json")).toBe(404);
    expect(await serve("/__prisena-mock/documents/%2e%2e/%2e%2e/package.json")).toBe(404);
    expect(await serve("/__prisena-mock/documents/csv/..%2fopen.json")).toBe(404);
    expect(await serve("/__prisena-mock/documents/csv")).toBe(404);
    expect(await serve("/__prisena-mock/documents/csv/missing.json")).toBe(404);
    expect(await serve("/src/main.tsx")).toBe("next");
  });
});

// The Status Bar's development performance line (`src/diagnostics/`): the dev
// server shows it unless `PRISENA_DEV_STATUS=0` asks for a clean frontend, and
// every build removes it (`scripts/check-selected-frontend-bundle.ts`).
describe("Development diagnostics", () => {
  type ConfigHook = (config: UserConfig, env: ConfigEnv) => UserConfig;
  const plugin = (viteConfig.plugins ?? []).flat().find((candidate): candidate is Plugin => (
    typeof candidate === "object" && candidate !== null && "name" in candidate
      && candidate.name === "prisena-development-diagnostics"
  ));

  test("are defined only for the dev server, which PRISENA_DEV_STATUS=0 turns off", () => {
    if (!plugin) throw new Error("vite.config.ts registers no development diagnostics plugin");
    const config = plugin.config as ConfigHook;
    const previous = process.env.PRISENA_DEV_STATUS;
    try {
      delete process.env.PRISENA_DEV_STATUS;
      expect(config({}, { command: "build", mode: "production" }).define)
        .toEqual({ __PRISENA_DIAGNOSTICS__: "false" });
      expect(config({}, { command: "serve", mode: "development" }).define)
        .toEqual({ __PRISENA_DIAGNOSTICS__: "true" });
      process.env.PRISENA_DEV_STATUS = "0";
      expect(config({}, { command: "serve", mode: "development" }).define)
        .toEqual({ __PRISENA_DIAGNOSTICS__: "false" });
      process.env.PRISENA_DEV_STATUS = "1";
      expect(config({}, { command: "serve", mode: "development" }).define)
        .toEqual({ __PRISENA_DIAGNOSTICS__: "true" });
    } finally {
      if (previous === undefined) delete process.env.PRISENA_DEV_STATUS;
      else process.env.PRISENA_DEV_STATUS = previous;
    }
  });
});
