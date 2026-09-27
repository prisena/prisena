import { readFileSync, realpathSync } from "node:fs";
import { dirname, extname, relative, resolve } from "node:path";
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
    if (manifest.frontend === null || manifest.frontendCapabilities === null) return [];
    const selected = selection.plugins.includes(manifest.id);
    return [manifest.frontend, manifest.frontendCapabilities].map((item) => ({
      selected,
      specifier: registrySpecifier(item.entry),
      exportName: item.moduleExport,
    }));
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

export default defineConfig({
  plugins: [omitUnselectedPluginImports(), react()],
  define: frontendDefines(selection, PLUGIN_MANIFESTS),
  optimizeDeps: {
    // The application has one HTML entry. Experiments may retain upstream
    // template HTML under spikes/; those are not runnable frontend entries.
    entries: ["index.html"],
  },
  resolve: {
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
