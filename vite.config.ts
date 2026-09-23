import { readFileSync, realpathSync } from "node:fs";
import { basename, extname, resolve } from "node:path";
import { defineConfig, type Plugin } from "vite";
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
  const v2 = raw.schemaVersion === "prisena-build-selection-v2";
  if (Object.keys(raw).sort().join() !== (v2 ? "formats,generate,plugins,query,schemaVersion" : "formats,generate,query,schemaVersion")
    || (!v2 && raw.schemaVersion !== "prisena-build-selection-v1") || typeof raw.query !== "boolean") {
    throw new Error("Invalid PRISENA_BUILD_CONFIG schema");
  }
  const formats = selectedIds(raw.formats, formatIds, "formats");
  if (v2 && formats.includes("parquet")) throw new Error("Parquet must be selected by plugin identity in V2");
  const plugins = v2 ? selectedIds(raw.plugins, COMPLETE_PLUGIN_SOURCE_CATALOG.map(plugin => plugin.pluginId), "plugins")
    : COMPLETE_PLUGIN_SOURCE_CATALOG.filter(plugin => plugin.legacyDefault && formats.includes(plugin.formatId)).map(plugin => plugin.pluginId);
  const writers = v2 ? [
    ...generateIds.filter(id => id !== "parquet"),
    ...COMPLETE_PLUGIN_SOURCE_CATALOG.filter(plugin => (plugin.capabilities as readonly string[]).includes("generate")).map(plugin => plugin.pluginId),
  ] : generateIds;
  const generate = selectedIds(raw.generate, writers, "generate");
  if ((formats.length === 0 && plugins.length === 0)
    || generate.some(id => !formats.includes(id) && !plugins.includes(id))) {
    throw new Error("Generate contributions must belong to a nonempty selected composition");
  }
  return { formats, plugins, query: raw.query, generate };
}

const selection = buildSelection();
const selectedPlugins = COMPLETE_PLUGIN_SOURCE_CATALOG.filter(plugin => selection.plugins.includes(plugin.pluginId));

/**
 * An unselected compiled plugin must not import its CSS or static resources.
 * Vite's dead-code pass removes its contribution value, but an eager import
 * still executes a stylesheet import and emits `new URL(...)` assets. Resolve
 * only the generated registry's unselected contribution imports to pure stubs;
 * ordinary shared-library imports keep their normal meaning. The source
 * manifests remain the one authoring inventory when another plugin is added.
 */
function omitUnselectedPluginImports(): Plugin {
  const registry = resolve(repositoryRoot, "src/formats/frontend/plugins.generated.ts");
  const selectedEntries = new Set<string>();
  const entries = COMPLETE_PLUGIN_SOURCE_CATALOG.map(plugin => {
    const raw = JSON.parse(readFileSync(resolve(repositoryRoot,
      `plugins/formats/${plugin.pluginId}/plugin.json`), "utf8")) as {
      id: string;
      frontend: { entry: string; moduleExport: string };
      frontendCapabilities: { entry: string; moduleExport: string };
    };
    if (raw.id !== plugin.pluginId || !raw.frontendCapabilities) {
      throw new Error(`Plugin ${plugin.pluginId} source disagrees with its generated catalog`);
    }
    const imports = [raw.frontend, raw.frontendCapabilities].map(item => {
      if (!item.entry.startsWith("src/formats/frontend/")
        || !/^[A-Za-z_$][A-Za-z0-9_$]*$/.test(item.moduleExport)) {
        throw new Error(`Plugin ${plugin.pluginId} has an invalid frontend entry`);
      }
      return { specifier: `./${basename(item.entry, extname(item.entry))}`,
        exportName: item.moduleExport };
    });
    if (selection.plugins.includes(plugin.pluginId)) {
      for (const item of imports) selectedEntries.add(item.specifier);
    }
    return { selected: selection.plugins.includes(plugin.pluginId), imports };
  });
  const omitted = new Map<string, string>();
  for (const plugin of entries) {
    if (plugin.selected) continue;
    for (const item of plugin.imports) {
      if (!selectedEntries.has(item.specifier)) omitted.set(item.specifier, item.exportName);
    }
  }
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
const selectedFormats = new Set([...selection.formats, ...selectedPlugins.map(plugin => plugin.formatId)]);
const selectedGenerate = new Set(selection.generate.filter(id => (generateIds as readonly string[]).includes(id)));
for (const plugin of selectedPlugins) {
  if (selection.generate.includes(plugin.pluginId)) selectedGenerate.add(plugin.formatId);
}
const buildConstants: Record<string, string> = {
  __PRISENA_QUERY__: JSON.stringify(selection.query && (
    selection.formats.some(id => id !== "parquet")
    || selectedPlugins.some(plugin => (plugin.capabilities as readonly string[]).includes("query"))
  )),
};
for (const format of formatIds) {
  buildConstants[`__PRISENA_FORMAT_${format.toUpperCase()}__`] = JSON.stringify(selectedFormats.has(format));
  buildConstants[`__PRISENA_GENERATE_${format.toUpperCase()}__`] = JSON.stringify(selectedGenerate.has(format));
}
for (const plugin of COMPLETE_PLUGIN_SOURCE_CATALOG) {
  const suffix = plugin.pluginId.toUpperCase().replaceAll("-", "_");
  const selected = selection.plugins.includes(plugin.pluginId);
  buildConstants[`__PRISENA_PLUGIN_SELECTED_${suffix}__`] = JSON.stringify(selected);
  buildConstants[`__PRISENA_PLUGIN_QUERY_${suffix}__`] = JSON.stringify(selected && selection.query
    && (plugin.capabilities as readonly string[]).includes("query"));
  buildConstants[`__PRISENA_PLUGIN_GENERATE_${suffix}__`] = JSON.stringify(selected && selection.generate.includes(plugin.pluginId));
}

export default defineConfig({
  plugins: [omitUnselectedPluginImports(), react()],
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
