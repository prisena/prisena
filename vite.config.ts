import { readFileSync, realpathSync, statSync } from "node:fs";
import { dirname, extname, relative, resolve, sep } from "node:path";
import { defineConfig, type Plugin } from "vite";
import react from "@vitejs/plugin-react";
import { frontendDefines, parseBuildSelection } from "./scripts/build-selection";
import { PLUGIN_MANIFESTS } from "./src/formats/frontend/manifests.generated";

const repositoryRoot = realpathSync(".");
const dependencyRoot = realpathSync("node_modules");
const PLUGIN_REGISTRY = "src/formats/frontend/plugins.generated.ts";

/** The one build configuration both halves of a build read (ADR-0155). */
function buildSelection() {
  const path = process.env.PRISENA_BUILD_CONFIG ?? `${repositoryRoot}/build-configs/default.json`;
  return parseBuildSelection(JSON.parse(readFileSync(path, "utf8")), PLUGIN_MANIFESTS);
}

const selection = buildSelection();
const profilingSetting = process.env.PRISENA_REACT_PROFILING ?? "0";
if (profilingSetting !== "0" && profilingSetting !== "1") throw new Error("PRISENA_REACT_PROFILING must be 0 or 1");
const reactProfiling = profilingSetting === "1";
const readerAcceptanceSetting = process.env.PRISENA_HDFS_READER_ACCEPTANCE ?? "0";
if (readerAcceptanceSetting !== "0" && readerAcceptanceSetting !== "1") throw new Error("PRISENA_HDFS_READER_ACCEPTANCE must be 0 or 1");
const readerAcceptance = readerAcceptanceSetting === "1";
if (readerAcceptance && (selection.plugins.length !== 1 || selection.plugins[0] !== "parquet"
  || !selection.query || selection.generate.length !== 1 || selection.generate[0] !== "parquet"
  || !selection.testControls || !selection.hdfsFundedCapture)) {
  throw new Error("Reader acceptance UI requires the sole-Parquet HDFS development selection");
}

/** The specifier the generated registration uses for one frontend entry. */
function registrySpecifier(entry: string): string {
  const path = relative(dirname(PLUGIN_REGISTRY), entry).slice(0, -extname(entry).length);
  return path.startsWith(".") ? path : `./${path}`;
}

/**
 * An unselected compiled plugin must not import its CSS or static resources.
 * Vite's dead-code pass removes its contribution value, but an eager import
 * still executes a stylesheet import and emits `new URL(...)` assets. Resolve
 * only the generated registry's unselected contribution imports to pure stubs;
 * ordinary shared-library imports keep their normal meaning. The plugin
 * manifests remain the one authoring inventory when another plugin is added;
 * a plugin without a frontend has nothing to omit.
 */
function omitUnselectedPluginImports(): Plugin {
  const registry = resolve(repositoryRoot, PLUGIN_REGISTRY);
  const entries = PLUGIN_MANIFESTS.flatMap((manifest) => {
    const selected = selection.plugins.includes(manifest.id);
    return [manifest.frontend, manifest.generator].flatMap((item) => item === null ? [] : [{
      selected,
      specifier: registrySpecifier(item.entry),
      exportName: item.moduleExport,
    }]);
  });
  const selectedSpecifiers = new Set(entries.filter((item) => item.selected).map((item) => item.specifier));
  const omitted = new Map(entries
    .filter((item) => !item.selected && !selectedSpecifiers.has(item.specifier))
    .map((item) => [item.specifier, item.exportName] as const));
  const prefix = "\0prisena-omitted-plugin:";
  return {
    name: "prisena-omit-unselected-plugin-assets",
    enforce: "pre",
    resolveId(source, importer) {
      if (importer?.split("?")[0] !== registry || !omitted.has(source)) return null;
      return `${prefix}${source}`;
    },
    load(id) {
      if (!id.startsWith(prefix)) return null;
      const exportName = omitted.get(id.slice(prefix.length));
      if (!exportName) throw new Error("Unknown omitted plugin contribution");
      return { code: `export const ${exportName} = undefined;`, moduleSideEffects: false };
    },
  };
}

/** Where the dev server serves `test-data/mock/`; the loader fetches it. */
const BROWSER_MOCK_RECORDINGS_PATH = "/__prisena-mock/";
/** One path segment of a recording, as the recording index names it. */
const RECORDING_SEGMENT = /^(?!.*\.\.)[A-Za-z0-9][A-Za-z0-9._-]{0,127}$/;

/**
 * The Browser Mock's recordings (`test-data/mock/`) are development evidence,
 * never product assets. The dev server (`bun run dev:browser`, the native
 * development frontend, `dev-smoke`) serves them read-only under
 * `/__prisena-mock/`; a request for anything else below that path, such as a
 * traversal or a directory, is refused rather than falling through to the
 * application's HTML. `__PRISENA_BROWSER_MOCK__` tells the loader whether its
 * realm serves them: `true` for the dev server and `false` for every build
 * (`bun run build`, `app:build`), whose loader is then removed and whose
 * `dist` holds no recording.
 */
function serveBrowserMockRecordings(): Plugin {
  const root = realpathSync(resolve(repositoryRoot, "test-data/mock"));
  return {
    name: "prisena-browser-mock-recordings",
    config(_, { command }) {
      return { define: { __PRISENA_BROWSER_MOCK__: JSON.stringify(command === "serve") } };
    },
    configureServer(server) {
      server.middlewares.use((request, response, next) => {
        const path = request.url?.split("?")[0] ?? "";
        if (!path.startsWith(BROWSER_MOCK_RECORDINGS_PATH)) {
          next();
          return;
        }
        const refuse = () => {
          response.statusCode = 404;
          response.end();
        };
        let segments: string[];
        try {
          segments = decodeURIComponent(path.slice(BROWSER_MOCK_RECORDINGS_PATH.length)).split("/");
        } catch {
          refuse();
          return;
        }
        if (segments.length > 8 || !segments.every((segment) => RECORDING_SEGMENT.test(segment))) {
          refuse();
          return;
        }
        let file: string;
        try {
          file = realpathSync(resolve(root, ...segments));
        } catch {
          refuse();
          return;
        }
        if (!file.startsWith(`${root}${sep}`) || !statSync(file).isFile()) {
          refuse();
          return;
        }
        response.setHeader("Content-Type", file.endsWith(".json") ? "application/json" : "application/octet-stream");
        response.setHeader("Cache-Control", "no-store");
        response.end(readFileSync(file));
      });
    },
  };
}

/**
 * Development diagnostics (`src/diagnostics/`): the dev server defines
 * `__PRISENA_DIAGNOSTICS__` true, so `bun run dev` and `bun run dev:browser`
 * show the Status Bar's performance line, unless `PRISENA_DEV_STATUS=0` asks
 * for a clean development frontend (native acceptance and baselines). Every
 * build defines it false, which removes that code from the bundle.
 */
function defineDevelopmentDiagnostics(): Plugin {
  return {
    name: "prisena-development-diagnostics",
    config(_, { command }) {
      const enabled = command === "serve" && process.env.PRISENA_DEV_STATUS !== "0";
      return { define: { __PRISENA_DIAGNOSTICS__: JSON.stringify(enabled) } };
    },
  };
}

export default defineConfig({
  plugins: [omitUnselectedPluginImports(), serveBrowserMockRecordings(), defineDevelopmentDiagnostics(), react()],
  define: { ...frontendDefines(selection, PLUGIN_MANIFESTS), __PRISENA_REACT_PROFILING__: JSON.stringify(reactProfiling), __PRISENA_HDFS_READER_ACCEPTANCE__: JSON.stringify(readerAcceptance) },
  optimizeDeps: {
    // The application has one HTML entry. Experiments may retain upstream
    // template HTML under spikes/; those are not runnable frontend entries.
    entries: ["index.html"],
  },
  resolve: {
    // Only the explicit flavor replaces the renderer. Keep react-dom's shared
    // internals (including flushSync) on the existing locked package.
    alias: reactProfiling ? [{ find: /^react-dom\/client$/, replacement: resolve(dependencyRoot, "react-dom/profiling.js") }] : [],
    dedupe: [
      "@codemirror/language",
      "@codemirror/state",
      "@codemirror/view",
    ],
  },
  clearScreen: false,
  server: {
    host: "0.0.0.0",
    allowedHosts: ["macm2.sgponte"],
    fs: {
      // Linked worktrees share the owner's dependency tree. Keep the browser
      // fixture server confined to this repository and that exact real path.
      allow: [repositoryRoot, dependencyRoot],
    },
    port: 1420,
    strictPort: true,
    watch: {
      ignored: ["**/src-tauri/**"],
    },
  },
});
