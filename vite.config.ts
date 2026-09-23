import { readFileSync, realpathSync } from "node:fs";
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import { COMPLETE_PLUGIN_SOURCE_CATALOG, FORMAT_PLUGIN_SOURCE_CATALOG } from "./src-tauri/resources/format-plugins/formatPluginStartup.generated";

const repositoryRoot = realpathSync(".");
const dependencyRoot = realpathSync("node_modules");

const formatIds = FORMAT_PLUGIN_SOURCE_CATALOG.map(({ formatId }) => formatId);
const generateIds = FORMAT_PLUGIN_SOURCE_CATALOG
  .filter(({ generateFeature }) => generateFeature !== null)
  .map(({ formatId }) => formatId);

function selectedIds(value: unknown, allowed: readonly string[], field: string): string[] {
  if (!Array.isArray(value) || value.some((id) => typeof id !== "string" || !allowed.includes(id))) {
    throw new Error(`Invalid ${field} in PRISENA_BUILD_CONFIG`);
  }
  const ids = value as string[];
  if (new Set(ids).size !== ids.length) throw new Error(`Duplicate ${field} in PRISENA_BUILD_CONFIG`);
  return ids;
}

function buildSelection() {
  const path = process.env.PRISENA_BUILD_CONFIG ?? `${repositoryRoot}/build-configs/default.json`;
  const value: unknown = JSON.parse(readFileSync(path, "utf8"));
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    throw new Error("Invalid PRISENA_BUILD_CONFIG document");
  }
  const raw = value as Record<string, unknown>;
  if (Object.keys(raw).sort().join() !== "formats,generate,query,schemaVersion"
    || raw.schemaVersion !== "prisena-build-selection-v1" || typeof raw.query !== "boolean") {
    throw new Error("Invalid PRISENA_BUILD_CONFIG schema");
  }
  const formats = selectedIds(raw.formats, formatIds, "formats");
  const generate = selectedIds(raw.generate, generateIds, "generate");
  if (formats.length === 0 || generate.some((id) => !formats.includes(id))) {
    throw new Error("Generate formats must be a subset of nonempty inspection formats");
  }
  return { formats, query: raw.query, generate };
}

const selection = buildSelection();
const selectedFormats = new Set(selection.formats);
const selectedGenerate = new Set(selection.generate);
const buildConstants: Record<string, string> = {
  __PRISENA_QUERY__: JSON.stringify(selection.query),
};
for (const format of formatIds) {
  buildConstants[`__PRISENA_FORMAT_${format.toUpperCase()}__`] = JSON.stringify(selectedFormats.has(format));
}
for (const format of generateIds) {
  buildConstants[`__PRISENA_GENERATE_${format.toUpperCase()}__`] = JSON.stringify(selectedGenerate.has(format));
}
// The V1 format selection has one explicit same-named plugin mapping. Other
// generated contributions stay compiled out until plugin selection admits them.
for (const plugin of COMPLETE_PLUGIN_SOURCE_CATALOG) {
  const suffix = plugin.pluginId.toUpperCase().replaceAll("-", "_");
  buildConstants[`__PRISENA_PLUGIN_${suffix}__`] = JSON.stringify(plugin.legacyDefault && selectedFormats.has(plugin.formatId));
}

export default defineConfig({
  plugins: [react()],
  define: buildConstants,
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
